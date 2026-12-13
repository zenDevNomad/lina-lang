//! Calls the C functions the way a foreign host does: raw pointers, out
//! parameters and explicit frees.

// The failure is a test fixture, returned rarely.
#![allow(clippy::result_large_err)]

use std::ffi::{CStr, CString, c_char, c_void};
use std::ptr;
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};

use lina_capi::*;

const TOTAL: &str =
    "%lina 0.1\noutput application/json\n---\n{ total: sum(payload.items map ((i) -> i.price)) }";
const ITEMS: &[u8] = br#"{"items": [{"price": 1}, {"price": 2.5}]}"#;
const RUNAWAY: &str = "%lina 0.1\nvar f = (n) -> f(n + 1) + 1\n---\nf(1)";
/// About 10^8 calls at depth 40: runs for minutes unless stopped.
const SPIN: &str =
    "%lina 0.1\nvar fib = (n) -> if (n < 2) n else fib(n - 1) + fib(n - 2)\n---\nfib(40)";

fn text(pointer: *const c_char) -> String {
    assert!(!pointer.is_null());
    // SAFETY: the library returns NUL-terminated strings owned by a live handle.
    unsafe { CStr::from_ptr(pointer) }
        .to_string_lossy()
        .into_owned()
}

struct Engine(*mut LinaEngine);

impl Engine {
    fn new() -> Engine {
        let mut error = ptr::null_mut();
        // SAFETY: no roots; `error` is writable.
        let engine = unsafe { lina_engine_new(ptr::null(), 0, &mut error) };
        assert!(error.is_null());
        assert!(!engine.is_null());
        Engine(engine)
    }

    fn compile(&self, source: &str) -> Result<Script, Failure> {
        self.compile_with(source, None)
    }

    fn compile_with(
        &self,
        source: &str,
        options: Option<&LinaRunOptions>,
    ) -> Result<Script, Failure> {
        let mut error = ptr::null_mut();
        // SAFETY: a live engine and a valid source buffer.
        let script = unsafe {
            lina_engine_compile(
                self.0,
                source.as_ptr(),
                source.len(),
                c"test.lina".as_ptr(),
                options.map_or(ptr::null(), ptr::from_ref),
                &mut error,
            )
        };
        if script.is_null() {
            Err(Failure::take(error))
        } else {
            assert!(error.is_null());
            Ok(Script(script))
        }
    }
}

impl Engine {
    fn with_roots(roots: &[&std::path::Path]) -> Engine {
        let roots: Vec<CString> = roots
            .iter()
            .map(|root| CString::new(root.to_str().unwrap()).unwrap())
            .collect();
        let pointers: Vec<*const c_char> = roots.iter().map(|root| root.as_ptr()).collect();
        let mut error = ptr::null_mut();
        // SAFETY: `pointers.len()` NUL-terminated roots; `error` is writable.
        let engine = unsafe { lina_engine_new(pointers.as_ptr(), pointers.len(), &mut error) };
        assert!(error.is_null());
        assert!(!engine.is_null());
        Engine(engine)
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        // SAFETY: created by `lina_engine_new`, freed once.
        unsafe { lina_engine_free(self.0) };
    }
}

struct Script(*mut LinaScript);

// SAFETY: a `LinaScript` is documented as safe to run from many threads.
unsafe impl Send for Script {}
// SAFETY: as above.
unsafe impl Sync for Script {}

impl Script {
    fn run(
        &self,
        payload: Option<(&[u8], &CStr)>,
        options: Option<&LinaRunOptions>,
    ) -> Result<(Vec<u8>, String), Failure> {
        let inputs: Vec<LinaInput> = payload
            .map(|(bytes, mime)| LinaInput {
                name: c"payload".as_ptr(),
                bytes: bytes.as_ptr(),
                len: bytes.len(),
                mime: mime.as_ptr(),
            })
            .into_iter()
            .collect();
        let mut error = ptr::null_mut();
        // SAFETY: a live script, `inputs.len()` valid inputs and options.
        let result = unsafe {
            lina_script_run(
                self.0,
                inputs.as_ptr(),
                inputs.len(),
                options.map_or(ptr::null(), |options| options as *const _),
                &mut error,
            )
        };
        if result.is_null() {
            return Err(Failure::take(error));
        }
        // SAFETY: a live result.
        let bytes = unsafe {
            let data = lina_result_bytes(result);
            let len = lina_result_len(result);
            if len == 0 {
                Vec::new()
            } else {
                std::slice::from_raw_parts(data, len).to_vec()
            }
        };
        // SAFETY: a live result.
        let mime = text(unsafe { lina_result_media_type(result) });
        // SAFETY: freed once.
        unsafe { lina_result_free(result) };
        Ok((bytes, mime))
    }
}

impl Drop for Script {
    fn drop(&mut self) {
        // SAFETY: created by `lina_engine_compile`, freed once.
        unsafe { lina_script_free(self.0) };
    }
}

#[derive(Debug)]
struct Failure {
    code: String,
    kind: String,
    message: String,
    line: u32,
    column: u32,
    rendered: String,
    data_path: Option<String>,
}

impl Failure {
    fn take(error: *mut LinaError) -> Failure {
        assert!(!error.is_null(), "a failed call must set the error");
        // SAFETY: a live error, freed once at the end.
        unsafe {
            let failure = Failure {
                code: text(lina_error_code(error)),
                kind: text(lina_error_kind(error)),
                message: text(lina_error_message(error)),
                line: lina_error_line(error),
                column: lina_error_column(error),
                rendered: text(lina_error_rendered(error)),
                data_path: {
                    let path = lina_error_data_path(error);
                    (!path.is_null()).then(|| text(path))
                },
            };
            let _ = text(lina_error_module(error));
            lina_error_free(error);
            failure
        }
    }
}

fn options() -> LinaRunOptions {
    let mut options = std::mem::MaybeUninit::<LinaRunOptions>::uninit();
    // SAFETY: `init` writes every field.
    unsafe {
        lina_run_options_init(options.as_mut_ptr());
        options.assume_init()
    }
}

unsafe extern "C" fn modules(
    user: *mut c_void,
    path: *const c_char,
    kind: *mut i32,
) -> *const c_char {
    // SAFETY: the test passes a counter as user data.
    let calls = unsafe { &*(user as *const std::sync::atomic::AtomicUsize) };
    calls.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    // SAFETY: Lina passes a NUL-terminated path and a writable kind.
    unsafe {
        assert_eq!(*kind, lina_capi::LINA_MODULE_DEFAULT);
        match CStr::from_ptr(path).to_bytes() {
            b"acme::Fees" => c"%lina 0.1\nexport var fee = (amount) -> amount / 50".as_ptr(),
            b"acme::Tax" => c"export var tax = (amount) -> amount / 10\n---\nnull".as_ptr(),
            b"acme::Broken" => {
                *kind = lina_capi::LINA_MODULE_ERROR;
                c"the module store is offline".as_ptr()
            }
            _ => ptr::null(),
        }
    }
}

#[test]
fn engines_resolve_modules_through_a_callback() {
    let engine = Engine::new();
    let calls = std::sync::atomic::AtomicUsize::new(0);
    let mut error = ptr::null_mut();
    // SAFETY: a live engine used by this thread only; the counter outlives it.
    let status = unsafe {
        lina_engine_add_module_resolver(
            engine.0,
            Some(modules),
            &calls as *const _ as *mut c_void,
            &mut error,
        )
    };
    assert_eq!(status, 0);
    let script = engine
        .compile("%lina 0.1\nimport * from acme::Fees\n---\nfee(100)")
        .unwrap();
    assert_eq!(script.run(None, None).unwrap().0, b"2");
    assert!(calls.load(std::sync::atomic::Ordering::Relaxed) >= 1);
    let failure = engine
        .compile("%lina 0.1\nimport * from acme::Missing\n---\n1")
        .err()
        .unwrap();
    assert!(failure.message.contains("acme::Missing"), "{failure:?}");
    // A module without a header.
    let script = engine
        .compile("%lina 0.1\nimport * from acme::Tax\n---\ntax(100)")
        .unwrap();
    assert_eq!(script.run(None, None).unwrap().0, b"10");
    // A resolver's own error fails the import with its message.
    let failure = engine
        .compile("%lina 0.1\nimport * from acme::Broken\n---\n1")
        .err()
        .unwrap();
    assert!(
        failure.message.contains("the module store is offline"),
        "{failure:?}"
    );

    // SAFETY: a null callback is refused, not called.
    let status =
        unsafe { lina_engine_add_module_resolver(engine.0, None, ptr::null_mut(), &mut error) };
    assert_eq!(status, -1);
    assert_eq!(Failure::take(error).code, "LI090");
}

/// The host grants what the standard host grants: `readUrl` from the
/// module roots, `eval` and `run`, the data format descriptors, and the
/// environment only with its privilege.
#[test]
#[cfg_attr(
    miri,
    ignore = "Miri cannot open directories with O_PATH, as the file sandbox does"
)]
fn the_host_grants_what_the_standard_host_grants() {
    let roots = std::env::temp_dir().join(format!("lina-capi-classpath-{}", std::process::id()));
    std::fs::create_dir_all(roots.join("data")).unwrap();
    std::fs::write(roots.join("data/rates.json"), br#"{"eur": 1.1}"#).unwrap();
    let engine = Engine::with_roots(&[&roots]);
    let run = |source: &str| {
        let script = engine.compile(source).unwrap();
        String::from_utf8(script.run(None, None).unwrap().0).unwrap()
    };
    let script = "%lina 0.1\noutput application/json indent=false\nimport Runtime from \"lina::Runtime\"\n---\n";
    assert_eq!(
        run(&format!(
            "{script}readUrl(\"classpath://data/rates.json\").eur"
        )),
        "1.1"
    );
    assert_eq!(
        run(&format!(
            "{script}Runtime.eval(\"main.lina\", {{\"main.lina\": \"%lina 0.1\\n---\\n1 + 2\"}}).result.value"
        )),
        "3"
    );
    assert_eq!(
        run(&format!(
            "{script}Runtime.dataFormatsDescriptor() map $.name contains \"json\""
        )),
        "true"
    );
    let missing = engine
        .compile(&format!(
            "{script}readUrl(\"classpath://data/missing.json\")"
        ))
        .unwrap()
        .run(None, None)
        .unwrap_err();
    assert_eq!(missing.code, "LR008", "{missing:?}");
    let denied = engine
        .compile("%lina 0.1\nimport System from \"lina::System\"\n---\nSystem.envVar(\"HOME\")")
        .unwrap()
        .run(None, None)
        .unwrap_err();
    assert_eq!(denied.code, "LR009", "{denied:?}");
    assert!(denied.message.contains("Environment"), "{denied:?}");
    std::fs::remove_dir_all(&roots).unwrap();
}

#[test]
fn errors_carry_the_data_path() {
    let engine = Engine::new();
    let script = engine
        .compile("%lina 0.1\noutput application/json\n---\npayload")
        .unwrap();
    let failure = script
        .run(
            Some((br#"[{"a": 1}, {"a": tru}]"#, c"application/json")),
            None,
        )
        .unwrap_err();
    assert_eq!(
        failure.data_path.as_deref(),
        Some("payload[1].a"),
        "{failure:?}"
    );

    let failure = engine.compile("%lina 0.1\n---\n1 +").err().unwrap();
    assert_eq!(failure.data_path, None);
}

#[test]
fn reports_versions() {
    assert_eq!(lina_abi_version(), LINA_ABI_VERSION);
    assert!(!text(lina_version()).is_empty());
}

#[test]
fn compiles_and_runs() {
    let engine = Engine::new();
    let script = engine.compile(TOTAL).unwrap();
    // SAFETY: a live script.
    assert_eq!(
        text(unsafe { lina_script_output_media_type(script.0) }),
        "application/json"
    );
    let (bytes, mime) = script
        .run(Some((ITEMS, c"application/json")), None)
        .unwrap();
    assert_eq!(mime, "application/json");
    let json = String::from_utf8(bytes).unwrap();
    assert_eq!(
        json.split_whitespace().collect::<String>(),
        r#"{"total":3.5}"#
    );
}

#[test]
fn lists_script_inputs() {
    let engine = Engine::new();
    let script = engine
        .compile("%lina 0.1\n---\n{ a: payload.a, b: vars.b }")
        .unwrap();
    // SAFETY: a live script; indexes are checked by the library.
    unsafe {
        let count = lina_script_input_count(script.0);
        let names: Vec<String> = (0..count)
            .map(|i| text(lina_script_input_name(script.0, i)))
            .collect();
        assert!(names.contains(&"payload".to_owned()), "{names:?}");
        assert!(names.contains(&"vars".to_owned()), "{names:?}");
        assert!(lina_script_input_name(script.0, count).is_null());
        assert!(lina_script_input_media_type(script.0, count).is_null());
    }
}

#[test]
fn syntax_errors_have_codes_and_locations() {
    let engine = Engine::new();
    let failure = engine.compile("%lina 0.1\n---\npayload.").err().unwrap();
    assert_eq!(failure.code, "LP001");
    assert_eq!(failure.kind, "syntax");
    assert_eq!((failure.line, failure.column), (3, 9));
    assert!(
        failure.rendered.contains("test.lina:3:9"),
        "{}",
        failure.rendered
    );
}

#[test]
#[cfg_attr(
    miri,
    ignore = "recursion to the default depth limit takes more memory than Miri has"
)]
fn runaway_recursion_hits_the_depth_limit() {
    let engine = Engine::new();
    let script = engine.compile(RUNAWAY).unwrap();
    let mut limits = options();
    limits.max_call_depth = 200;
    let failure = script.run(None, Some(&limits)).unwrap_err();
    assert_eq!(failure.code, "LR010");
    assert_eq!(failure.kind, "runtime");
    assert!(failure.message.contains("200"), "{}", failure.message);
    // The default limit also holds, on a small thread stack.
    let failure = thread::Builder::new()
        .stack_size(512 * 1024)
        .spawn(move || script.run(None, None).unwrap_err())
        .unwrap()
        .join()
        .unwrap();
    assert_eq!(failure.code, "LR010");
}

#[test]
fn step_limits_stop_loops() {
    let engine = Engine::new();
    let script = engine.compile(SPIN).unwrap();
    let mut limits = options();
    limits.max_steps = 10_000;
    assert_eq!(script.run(None, Some(&limits)).unwrap_err().code, "LR010");
}

#[test]
#[cfg_attr(miri, ignore = "its time bounds do not hold at Miri's speed")]
fn timeouts_stop_loops() {
    let engine = Engine::new();
    let script = engine.compile(SPIN).unwrap();
    let mut limits = options();
    limits.timeout_ms = 50;
    let started = Instant::now();
    assert_eq!(script.run(None, Some(&limits)).unwrap_err().code, "LR011");
    assert!(started.elapsed() < Duration::from_secs(10));
}

#[test]
fn collection_limits_hold() {
    let engine = Engine::new();
    let script = engine
        .compile("%lina 0.1\n---\npayload map ((i) -> i * 2)")
        .unwrap();
    let mut limits = options();
    limits.max_collection_len = 2;
    let payload = (b"[1, 2, 3]".as_slice(), c"application/json");
    assert_eq!(
        script.run(Some(payload), Some(&limits)).unwrap_err().code,
        "LR010"
    );
    limits.max_collection_len = 3;
    script.run(Some(payload), Some(&limits)).unwrap();
}

#[test]
#[cfg_attr(miri, ignore = "it allocates more memory than Miri has")]
fn memory_limits_hold() {
    let engine = Engine::new();
    let script = engine
        .compile("%lina 0.1\noutput application/json\n---\nsizeOf((1 to 300000) map ((i) -> { i: i, text: \"item $(i)\" }))")
        .unwrap();
    let mut limits = options();
    limits.max_memory_bytes = 16 << 20;
    let failure = script.run(None, Some(&limits)).unwrap_err();
    assert_eq!(failure.code, "LR010");
    assert!(
        failure.message.contains("memory limit"),
        "{}",
        failure.message
    );
    limits.max_memory_bytes = 4 << 30;
    assert_eq!(script.run(None, Some(&limits)).unwrap().0, b"300000");
}

#[test]
#[cfg_attr(miri, ignore = "its time bounds do not hold at Miri's speed")]
fn cancellation_from_another_thread() {
    let engine = Engine::new();
    let script = engine.compile(SPIN).unwrap();
    let cancel = lina_cancel_new();
    /// The token, sent to the thread as a pointer.
    struct Token(*mut LinaCancel);
    // SAFETY: a token may be raised from any thread.
    unsafe impl Send for Token {}
    let token = Token(cancel);
    let canceller = thread::spawn(move || {
        let token = token;
        thread::sleep(Duration::from_millis(50));
        // SAFETY: the token outlives this thread (joined below).
        unsafe { lina_cancel_cancel(token.0) };
    });
    let mut run = options();
    run.cancel = cancel;
    let failure = script.run(None, Some(&run)).unwrap_err();
    canceller.join().unwrap();
    assert_eq!(failure.code, "LR011");
    // SAFETY: a live token, freed once.
    unsafe {
        assert_eq!(lina_cancel_is_cancelled(cancel), 1);
        lina_cancel_reset(cancel);
        assert_eq!(lina_cancel_is_cancelled(cancel), 0);
        lina_cancel_free(cancel);
    }
}

#[test]
fn concurrent_runs_share_one_script() {
    let engine = Engine::new();
    let script = engine.compile(TOTAL).unwrap();
    thread::scope(|scope| {
        for _ in 0..16 {
            scope.spawn(|| {
                for _ in 0..50 {
                    let (bytes, _) = script
                        .run(Some((ITEMS, c"application/json")), None)
                        .unwrap();
                    assert!(String::from_utf8(bytes).unwrap().contains("3.5"));
                }
            });
        }
    });
}

unsafe extern "C" fn collect(
    level: i32,
    prefix: *const c_char,
    text_ptr: *const c_char,
    user: *mut c_void,
) {
    // SAFETY: `user` is the `Mutex` passed as `log_user_data` below.
    let entries = unsafe { &*(user as *const Mutex<Vec<(i32, String, String)>>) };
    entries
        .lock()
        .unwrap()
        .push((level, text(prefix), text(text_ptr)));
}

#[test]
fn log_output_reaches_the_callback() {
    let engine = Engine::new();
    let script = engine
        .compile("%lina 0.1\n---\nlog(\"seen\", { a: 1 })")
        .unwrap();
    let entries: Mutex<Vec<(i32, String, String)>> = Mutex::new(Vec::new());
    let mut run = options();
    run.log = Some(collect);
    run.log_user_data = &entries as *const _ as *mut c_void;
    script.run(None, Some(&run)).unwrap();
    let entries = entries.into_inner().unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].1, "seen");
    assert_eq!(entries[0].0, LINA_LOG_INFO);
    assert!(entries[0].2.contains("a: 1"), "{:?}", entries[0]);
}

#[test]
#[cfg_attr(miri, ignore = "Miri cannot read the time zone database")]
fn fixed_clock_and_time_zone() {
    let engine = Engine::new();
    let script = engine.compile("%lina 0.1\n---\n{ now: now() }").unwrap();
    let zone = CString::new("Europe/Vienna").unwrap();
    let mut run = options();
    run.flags = LINA_RUN_FIXED_CLOCK;
    run.fixed_clock_ms = 1_700_000_000_000;
    run.time_zone = zone.as_ptr();
    let (bytes, _) = script.run(None, Some(&run)).unwrap();
    let json = String::from_utf8(bytes).unwrap();
    assert!(json.contains("2023-11-14T23:13:20"), "{json}");
    assert!(json.contains("+01:00"), "{json}");

    let bad = CString::new("Mars/Olympus").unwrap();
    run.time_zone = bad.as_ptr();
    assert_eq!(script.run(None, Some(&run)).unwrap_err().code, "LI091");
    run.time_zone = c"system".as_ptr();
    script.run(None, Some(&run)).unwrap();
}

#[test]
fn rejects_options_of_the_wrong_size() {
    let engine = Engine::new();
    let script = engine.compile("%lina 0.1\n---\n1").unwrap();
    let mut run = options();
    run.size = 8;
    assert_eq!(script.run(None, Some(&run)).unwrap_err().code, "LI091");
}

#[test]
fn inputs_need_a_media_type() {
    let engine = Engine::new();
    let script = engine.compile("%lina 0.1\n---\npayload").unwrap();
    let input = LinaInput {
        name: c"payload".as_ptr(),
        bytes: ITEMS.as_ptr(),
        len: ITEMS.len(),
        mime: ptr::null(),
    };
    let mut error = ptr::null_mut();
    // SAFETY: valid arguments.
    let result = unsafe { lina_script_run(script.0, &input, 1, ptr::null(), &mut error) };
    assert!(result.is_null());
    let failure = Failure::take(error);
    assert_eq!(failure.code, "LR007");
    assert_eq!(failure.kind, "format");

    let bad = script
        .run(Some((b"{not json", c"application/json")), None)
        .unwrap_err();
    assert_eq!(bad.code, "LR007");
}

#[test]
fn inputs_are_read_when_the_script_uses_them() {
    let engine = Engine::new();
    let malformed = Some((&b"{not json"[..], c"application/json"));
    let unused = engine
        .compile("%lina 0.1\noutput application/json\n---\n1")
        .unwrap();
    assert_eq!(unused.run(malformed, None).unwrap().0, b"1");
    let metadata = engine
        .compile("%lina 0.1\noutput application/json\n---\npayload.^mediaType")
        .unwrap();
    assert_eq!(
        metadata.run(malformed, None).unwrap().0,
        b"\"application/json\""
    );
    let used = engine
        .compile("%lina 0.1\noutput application/json\n---\npayload.a")
        .unwrap();
    let failure = used.run(malformed, None).unwrap_err();
    assert_eq!(failure.code, "LR007");
    assert_eq!(failure.kind, "format");
}

#[test]
fn null_arguments_are_errors_not_crashes() {
    let mut error = ptr::null_mut();
    // SAFETY: null handles are allowed and reported.
    unsafe {
        assert!(
            lina_engine_compile(
                ptr::null(),
                ptr::null(),
                0,
                ptr::null(),
                std::ptr::null(),
                &mut error
            )
            .is_null()
        );
        assert_eq!(Failure::take(error).code, "LI090");
        assert!(lina_script_run(ptr::null(), ptr::null(), 0, ptr::null(), &mut error).is_null());
        assert_eq!(Failure::take(error).code, "LI090");
        // A null error pointer is fine too.
        assert!(
            lina_script_run(ptr::null(), ptr::null(), 0, ptr::null(), ptr::null_mut()).is_null()
        );
        let input = LinaInput {
            name: ptr::null(),
            bytes: ptr::null(),
            len: 0,
            mime: ptr::null(),
        };
        let engine = Engine::new();
        let script = engine.compile("%lina 0.1\n---\n1").unwrap();
        assert!(lina_script_run(script.0, &input, 1, ptr::null(), &mut error).is_null());
        assert_eq!(Failure::take(error).code, "LI090");
        assert!(lina_script_run(script.0, ptr::null(), 3, ptr::null(), &mut error).is_null());
        assert_eq!(Failure::take(error).code, "LI090");
        assert!(lina_engine_new(ptr::null(), 2, &mut error).is_null());
        assert_eq!(Failure::take(error).code, "LI090");

        assert!(lina_script_output_media_type(ptr::null()).is_null());
        assert_eq!(lina_script_input_count(ptr::null()), 0);
        assert!(lina_result_bytes(ptr::null()).is_null());
        assert_eq!(lina_result_len(ptr::null()), 0);
        assert!(lina_result_media_type(ptr::null()).is_null());
        assert!(lina_error_code(ptr::null()).is_null());
        assert_eq!(lina_error_line(ptr::null()), 0);
        assert_eq!(lina_cancel_is_cancelled(ptr::null()), 0);
        lina_cancel_cancel(ptr::null());
        lina_run_options_init(ptr::null_mut());
        lina_engine_free(ptr::null_mut());
        lina_script_free(ptr::null_mut());
        lina_result_free(ptr::null_mut());
        lina_error_free(ptr::null_mut());
        lina_cancel_free(ptr::null_mut());
    }
}

#[test]
fn invalid_utf8_source_is_an_argument_error() {
    let engine = Engine::new();
    let source = [0xff, 0xfe, 0x00];
    let mut error = ptr::null_mut();
    // SAFETY: valid buffer.
    let script = unsafe {
        lina_engine_compile(
            engine.0,
            source.as_ptr(),
            source.len(),
            ptr::null(),
            std::ptr::null(),
            &mut error,
        )
    };
    assert!(script.is_null());
    assert_eq!(Failure::take(error).code, "LI090");
}

#[test]
fn module_roots_confine_imports() {
    let dir = std::env::temp_dir().join(format!("lina-capi-roots-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let root = CString::new(dir.to_string_lossy().into_owned()).unwrap();
    let roots = [root.as_ptr()];
    let mut error = ptr::null_mut();
    // SAFETY: one valid root.
    let engine = unsafe { lina_engine_new(roots.as_ptr(), 1, &mut error) };
    assert!(!engine.is_null() && error.is_null());
    let engine = Engine(engine);
    assert!(engine.compile("%lina 0.1\n---\n1").is_ok());
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn runs_scripts() {
    let engine = Engine::new();
    let script = engine
        .compile("%lina 0.1\noutput application/json\n---\n{ total: sum(payload.items.price) }")
        .unwrap();
    let (bytes, _) = script
        .run(Some((ITEMS, c"application/json")), None)
        .unwrap();
    assert!(String::from_utf8(bytes).unwrap().contains("3.5"));
}

/// A read callback over a byte slice that hands out a few bytes per call.
struct Source {
    bytes: Vec<u8>,
    at: usize,
}

unsafe extern "C" fn read_source(user: *mut c_void, buffer: *mut u8, capacity: usize) -> isize {
    // SAFETY: `user` is the `Source` passed with the reader.
    let source = unsafe { &mut *user.cast::<Source>() };
    let count = capacity.min(7).min(source.bytes.len() - source.at);
    // SAFETY: the library gives a buffer of `capacity` writable bytes.
    unsafe { ptr::copy_nonoverlapping(source.bytes[source.at..].as_ptr(), buffer, count) };
    source.at += count;
    count as isize
}

unsafe extern "C" fn failing_read(_user: *mut c_void, _buffer: *mut u8, _capacity: usize) -> isize {
    -1
}

unsafe extern "C" fn collect_output(user: *mut c_void, bytes: *const u8, len: usize) -> i32 {
    // SAFETY: `user` is the `Vec<u8>` passed with the writer.
    let out = unsafe { &mut *user.cast::<Vec<u8>>() };
    // SAFETY: the library passes `len` readable bytes.
    out.extend_from_slice(unsafe { std::slice::from_raw_parts(bytes, len) });
    0
}

fn run_stream(
    script: &Script,
    payload: &[u8],
    read: LinaReadFn,
) -> Result<(i32, Vec<u8>), Failure> {
    let mut source = Source {
        bytes: payload.to_vec(),
        at: 0,
    };
    let reader = LinaReader {
        name: c"payload".as_ptr(),
        read,
        user_data: (&mut source as *mut Source).cast(),
        mime: c"application/json".as_ptr(),
    };
    let vars = LinaInput {
        name: c"vars".as_ptr(),
        bytes: br#"{"k": 10}"#.as_ptr(),
        len: 9,
        mime: c"application/json".as_ptr(),
    };
    let mut out = Vec::<u8>::new();
    let mut error = ptr::null_mut();
    // SAFETY: a live script, one input, one reader and a writer whose user
    // data outlive the call.
    let route = unsafe {
        lina_script_run_stream(
            script.0,
            &vars,
            1,
            &reader,
            1,
            Some(collect_output),
            (&mut out as *mut Vec<u8>).cast(),
            ptr::null(),
            &mut error,
        )
    };
    if route < 0 {
        return Err(Failure::take(error));
    }
    assert!(error.is_null());
    Ok((route, out))
}

#[test]
fn streams_payloads_through_callbacks() {
    let engine = Engine::new();
    let payload = br#"[{"n": 1}, {"n": 2}, {"n": 3}]"#;
    let script = engine
        .compile("%lina 0.1\noutput application/json indent=false\n---\npayload filter ($.n > 1) map ($.n + vars.k)")
        .unwrap();
    let (route, out) = run_stream(&script, payload, Some(read_source)).unwrap();
    assert_eq!(
        (route, out.as_slice()),
        (LINA_RUN_STREAMED, &b"[12,13]"[..])
    );

    let ordered = engine
        .compile("%lina 0.1\noutput application/json indent=false\n---\n(payload orderBy -$.n).n")
        .unwrap();
    let (route, out) = run_stream(&ordered, payload, Some(read_source)).unwrap();
    assert_eq!(
        (route, out.as_slice()),
        (LINA_RUN_MATERIALIZED, &b"[3,2,1]"[..])
    );

    let failure = run_stream(&script, payload, Some(failing_read)).unwrap_err();
    assert!(
        failure.message.contains("read callback failed"),
        "{failure:?}"
    );
    let failure = run_stream(&script, payload, None).unwrap_err();
    assert_eq!(failure.code, "LI090");
}

#[test]
fn serialized_scripts_load_and_run() {
    let engine = Engine::new();
    let script = engine.compile(TOTAL).unwrap();
    let mut error = ptr::null_mut();
    // SAFETY: a live script.
    let result = unsafe { lina_script_serialize(script.0, &mut error) };
    assert!(error.is_null() && !result.is_null());
    // SAFETY: a live result, freed once below.
    let bytes = unsafe {
        assert_eq!(
            text(lina_result_media_type(result)),
            "application/vnd.lina.program"
        );
        std::slice::from_raw_parts(lina_result_bytes(result), lina_result_len(result)).to_vec()
    };
    // SAFETY: freed once.
    unsafe { lina_result_free(result) };
    drop(script);

    let fresh = Engine::new();
    // SAFETY: a live engine and a valid buffer.
    let loaded = unsafe { lina_engine_load(fresh.0, bytes.as_ptr(), bytes.len(), &mut error) };
    assert!(error.is_null() && !loaded.is_null());
    let loaded = Script(loaded);
    let (out, mime) = loaded
        .run(Some((ITEMS, c"application/json")), None)
        .unwrap();
    assert_eq!(mime, "application/json");
    assert!(String::from_utf8(out).unwrap().contains("3.5"));

    // SAFETY: a live engine and a valid buffer.
    let damaged = unsafe { lina_engine_load(fresh.0, bytes.as_ptr(), bytes.len() / 2, &mut error) };
    assert!(damaged.is_null());
    assert_eq!(Failure::take(error).code, "LI093");
}

/// Runs `script` with stats; returns whether it succeeded and the stats.
fn run_with_stats(script: &Script, options: Option<&LinaRunOptions>) -> (bool, LinaRunStats) {
    let mut stats = std::mem::MaybeUninit::<LinaRunStats>::uninit();
    // SAFETY: `init` writes every field.
    let mut stats = unsafe {
        lina_run_stats_init(stats.as_mut_ptr());
        stats.assume_init()
    };
    assert_eq!(stats.size as usize, std::mem::size_of::<LinaRunStats>());
    let mut error = ptr::null_mut();
    // SAFETY: a live script, no inputs, valid options and stats.
    let result = unsafe {
        lina_script_run_with_stats(
            script.0,
            ptr::null(),
            0,
            options.map_or(ptr::null(), |options| options as *const _),
            &mut stats,
            &mut error,
        )
    };
    let ok = !result.is_null();
    if ok {
        // SAFETY: a live result, freed once.
        unsafe { lina_result_free(result) };
    } else {
        Failure::take(error);
    }
    (ok, stats)
}

#[test]
fn runs_report_their_stats() {
    let engine = Engine::new();
    let script = engine
        .compile("%lina 0.1\nvar f = (n) -> if (n <= 0) 0 else f(n - 1) + 1\n---\nf(50)")
        .unwrap();
    let (ok, stats) = run_with_stats(&script, None);
    assert!(ok);
    assert!(stats.steps >= 51, "{stats:?}");
    assert!(stats.peak_depth >= 51, "{stats:?}");
    assert!(stats.elapsed_us >= stats.eval_us, "{stats:?}");

    // A failed run still reports how far it got.
    let runaway = engine.compile(RUNAWAY).unwrap();
    let mut limits = options();
    limits.max_call_depth = 100;
    let (ok, stats) = run_with_stats(&runaway, Some(&limits));
    assert!(!ok);
    assert!(stats.peak_depth >= 100, "{stats:?}");

    // Null stats are allowed.
    let mut error = ptr::null_mut();
    // SAFETY: a live script; null stats.
    let result = unsafe {
        lina_script_run_with_stats(
            script.0,
            ptr::null(),
            0,
            ptr::null(),
            ptr::null_mut(),
            &mut error,
        )
    };
    assert!(!result.is_null() && error.is_null());
    // SAFETY: freed once.
    unsafe { lina_result_free(result) };
}

/// Compiling stays on the host's thread, where module resolvers must run
/// for a JVM: a script too deep for a small stack fails with `LR010`
/// instead of overflowing it, and ordinary scripts still compile and run.
#[test]
#[cfg_attr(
    miri,
    ignore = "recursion to the default depth limit takes more memory than Miri has"
)]
fn deep_scripts_fail_cleanly_on_a_small_host_stack() {
    let (deep, small) = thread::Builder::new()
        .stack_size(512 * 1024)
        .spawn(|| {
            let engine = Engine::new();
            let sum = vec!["1"; 1900].join(" + ");
            let deep = engine
                .compile(&format!("%lina 0.1\n---\n{sum}"))
                .err()
                .map(|failure| failure.code);
            let small = engine
                .compile("%lina 0.1\n---\n1 + 2")
                .unwrap()
                .run(None, None)
                .is_ok();
            (deep, small)
        })
        .unwrap()
        .join()
        .unwrap();
    assert_eq!(deep.as_deref(), Some("LR010"));
    assert!(small);
}

#[test]
fn compiler_honors_memory_and_cancellation_without_limiting_later_calls() {
    let engine = Engine::new();
    let mut opts = options();
    opts.max_memory_bytes = 1;
    let source = "var f = (a: Number) -> a + 1\n---\nf(1)";
    let fail = engine.compile_with(source, Some(&opts)).err().unwrap();
    assert_eq!(fail.code, "LR010", "{fail:?}");
    opts.max_memory_bytes = 0;
    let cancel = lina_cancel_new();
    // SAFETY: the token stays alive for the call and is freed once.
    unsafe { lina_cancel_cancel(cancel) };
    opts.cancel = cancel;
    let fail = engine.compile_with(source, Some(&opts)).err().unwrap();
    assert_eq!(fail.code, "LR011", "{fail:?}");
    // SAFETY: no call still uses the token.
    unsafe { lina_cancel_free(cancel) };
    assert!(engine.compile(source).is_ok());
}

#[test]
fn untrusted_runs_have_no_host_privileges() {
    let engine = Engine::new();
    let script = engine
        .compile("import * from lina::Runtime\n---\nsizeOf(props())")
        .unwrap();
    let mut opts = options();
    opts.flags = LINA_RUN_UNTRUSTED;
    let fail = script.run(None, Some(&opts)).unwrap_err();
    assert!(fail.message.contains("Properties"), "{fail:?}");
    assert_eq!(script.run(None, None).unwrap().0, b"0");
}
