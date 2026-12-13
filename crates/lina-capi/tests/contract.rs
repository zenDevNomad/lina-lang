//! The C ABI's contract on bad input: every argument `lina.h` documents as
//! checked (null handles, null buffers with a length, invalid UTF-8, a
//! `LinaRunOptions.size` of no version, damaged programs, callbacks that
//! break their contract) is refused with an error, never dereferenced.
//! What the library cannot check, a freed or foreign handle and a buffer
//! shorter than its length, is undefined behaviour the header documents.

use std::ffi::{CStr, c_char, c_void};
use std::ptr;

use lina_capi::*;

const IDENTITY: &str = "%lina 0.1\noutput application/json\n---\npayload";
const BAD_UTF8: &[u8] = b"\xff\xfe\0";

fn text(pointer: *const c_char) -> String {
    assert!(!pointer.is_null());
    // SAFETY: the library returns NUL-terminated strings owned by a live handle.
    unsafe { CStr::from_ptr(pointer) }
        .to_string_lossy()
        .into_owned()
}

fn bad_utf8() -> *const c_char {
    BAD_UTF8.as_ptr().cast()
}

/// The code of the error `call` stores, after checking that the call
/// returned its failure value.
fn code(call: impl FnOnce(*mut *mut LinaError) -> bool) -> String {
    let mut error = ptr::null_mut();
    assert!(call(&mut error), "the call must fail");
    assert!(!error.is_null(), "a failed call must set the error");
    let code = text(unsafe { lina_error_code(error) });
    // SAFETY: a live error, freed once.
    unsafe { lina_error_free(error) };
    code
}

fn engine() -> *mut LinaEngine {
    let mut error = ptr::null_mut();
    // SAFETY: no roots; `error` is writable.
    let engine = unsafe { lina_engine_new(ptr::null(), 0, &mut error) };
    assert!(error.is_null() && !engine.is_null());
    engine
}

fn compile(engine: *const LinaEngine, source: &str) -> *mut LinaScript {
    let mut error = ptr::null_mut();
    // SAFETY: a live engine and a valid source buffer.
    let script = unsafe {
        lina_engine_compile(
            engine,
            source.as_ptr(),
            source.len(),
            ptr::null(),
            std::ptr::null(),
            &mut error,
        )
    };
    assert!(error.is_null() && !script.is_null());
    script
}

fn options() -> LinaRunOptions {
    let mut options = std::mem::MaybeUninit::<LinaRunOptions>::uninit();
    // SAFETY: `init` writes every field.
    unsafe {
        lina_run_options_init(options.as_mut_ptr());
        options.assume_init()
    }
}

fn json(name: &CStr, bytes: &'static [u8]) -> LinaInput {
    LinaInput {
        name: name.as_ptr(),
        bytes: bytes.as_ptr(),
        len: bytes.len(),
        mime: c"application/json".as_ptr(),
    }
}

/// Runs `script` with `inputs` and `options`; the error code on failure.
fn run(
    script: *const LinaScript,
    inputs: &[LinaInput],
    options: *const LinaRunOptions,
) -> Result<Vec<u8>, String> {
    let mut error = ptr::null_mut();
    // SAFETY: a live script; inputs and options valid for the call.
    let result =
        unsafe { lina_script_run(script, inputs.as_ptr(), inputs.len(), options, &mut error) };
    if result.is_null() {
        let code = text(unsafe { lina_error_code(error) });
        // SAFETY: freed once.
        unsafe { lina_error_free(error) };
        return Err(code);
    }
    assert!(error.is_null());
    // SAFETY: a live result, freed once.
    unsafe {
        let len = lina_result_len(result);
        let bytes = if len == 0 {
            Vec::new()
        } else {
            std::slice::from_raw_parts(lina_result_bytes(result), len).to_vec()
        };
        lina_result_free(result);
        Ok(bytes)
    }
}

unsafe extern "C" fn discard(_user: *mut c_void, _bytes: *const u8, _len: usize) -> i32 {
    0
}

unsafe extern "C" fn refuse_write(_user: *mut c_void, _bytes: *const u8, _len: usize) -> i32 {
    1
}

unsafe extern "C" fn empty_read(_user: *mut c_void, _buffer: *mut u8, _capacity: usize) -> isize {
    0
}

unsafe extern "C" fn overlong_read(_user: *mut c_void, _buffer: *mut u8, capacity: usize) -> isize {
    capacity as isize + 1
}

unsafe extern "C" fn failing_read(_user: *mut c_void, _buffer: *mut u8, _capacity: usize) -> isize {
    -5
}

/// Writes `[1]` in pieces of one byte.
unsafe extern "C" fn array_read(user: *mut c_void, buffer: *mut u8, capacity: usize) -> isize {
    // SAFETY: `user` is the position the test passes.
    let at = unsafe { &mut *user.cast::<usize>() };
    let Some(&byte) = b"[1]".get(*at) else {
        return 0;
    };
    assert!(capacity > 0);
    // SAFETY: `capacity` writable bytes.
    unsafe { buffer.write(byte) };
    *at += 1;
    1
}

/// Runs `script` streaming one `payload` reader; the error code on failure.
fn stream(
    script: *const LinaScript,
    reader: &LinaReader,
    write: LinaWriteFn,
    options: *const LinaRunOptions,
) -> Result<i32, String> {
    let mut error = ptr::null_mut();
    // SAFETY: a live script and one reader valid for the call.
    let route = unsafe {
        lina_script_run_stream(
            script,
            ptr::null(),
            0,
            reader,
            1,
            write,
            ptr::null_mut(),
            options,
            &mut error,
        )
    };
    if route < 0 {
        let code = text(unsafe { lina_error_code(error) });
        // SAFETY: freed once.
        unsafe { lina_error_free(error) };
        return Err(code);
    }
    assert!(error.is_null());
    Ok(route)
}

#[test]
fn null_handles_are_refused() {
    let input = json(c"payload", b"1");
    // SAFETY: every handle is null, every other pointer valid.
    unsafe {
        let source = IDENTITY.as_bytes();
        assert_eq!(
            code(|e| lina_engine_compile(
                ptr::null(),
                source.as_ptr(),
                source.len(),
                ptr::null(),
                std::ptr::null(),
                e
            )
            .is_null()),
            "LI090"
        );
        assert_eq!(
            code(|e| lina_engine_load(ptr::null(), source.as_ptr(), source.len(), e).is_null()),
            "LI090"
        );
        assert_eq!(
            code(
                |e| lina_engine_add_module_resolver(ptr::null_mut(), None, ptr::null_mut(), e)
                    == -1
            ),
            "LI090"
        );
        assert_eq!(
            code(|e| lina_script_run(ptr::null(), &input, 1, ptr::null(), e).is_null()),
            "LI090"
        );
        assert_eq!(
            code(|e| lina_script_run_value(ptr::null(), &input, 1, ptr::null(), e).is_null()),
            "LI090"
        );
        assert_eq!(
            code(|e| lina_script_run_with_stats(
                ptr::null(),
                &input,
                1,
                ptr::null(),
                ptr::null_mut(),
                e
            )
            .is_null()),
            "LI090"
        );
        assert_eq!(
            code(|e| lina_script_run_stream(
                ptr::null(),
                &input,
                1,
                ptr::null(),
                0,
                Some(discard),
                ptr::null_mut(),
                ptr::null(),
                e
            ) == -1),
            "LI090"
        );
        assert_eq!(
            code(|e| lina_script_serialize(ptr::null(), e).is_null()),
            "LI090"
        );
        // The accessors answer null or 0.
        assert!(lina_script_input_name(ptr::null(), 0).is_null());
        assert!(lina_script_input_media_type(ptr::null(), 0).is_null());
        for field in [
            lina_error_kind,
            lina_error_message,
            lina_error_module,
            lina_error_help,
            lina_error_data_path,
            lina_error_rendered,
        ] {
            assert!(field(ptr::null()).is_null());
        }
        assert_eq!(lina_error_column(ptr::null()), 0);
        lina_cancel_reset(ptr::null());
        lina_run_stats_init(ptr::null_mut());
    }
}

#[test]
fn null_buffers_with_a_length_are_refused() {
    let engine = engine();
    let script = compile(engine, IDENTITY);
    // SAFETY: each call passes one null buffer with a length, the rest valid.
    unsafe {
        assert_eq!(
            code(
                |e| lina_engine_compile(engine, ptr::null(), 4, ptr::null(), std::ptr::null(), e)
                    .is_null()
            ),
            "LI090"
        );
        assert_eq!(
            code(|e| lina_engine_load(engine, ptr::null(), 4, e).is_null()),
            "LI090"
        );
        let roots = [c"/tmp".as_ptr(), ptr::null()];
        assert_eq!(
            code(|e| lina_engine_new(roots.as_ptr(), 2, e).is_null()),
            "LI090"
        );
        let mut input = json(c"payload", b"1");
        input.bytes = ptr::null();
        assert_eq!(run(script, &[input], ptr::null()), Err("LI090".into()));
        let mut input = json(c"payload", b"1");
        input.name = ptr::null();
        assert_eq!(run(script, &[input], ptr::null()), Err("LI090".into()));
        assert_eq!(
            code(|e| lina_script_run_stream(
                script,
                ptr::null(),
                0,
                ptr::null(),
                2,
                Some(discard),
                ptr::null_mut(),
                ptr::null(),
                e
            ) == -1),
            "LI090"
        );
    }
    let mut options = options();
    options.property_count = 2;
    assert_eq!(
        run(script, &[json(c"payload", b"1")], &options),
        Err("LI090".into())
    );
    let properties = [LinaProperty {
        name: c"a".as_ptr(),
        value: ptr::null(),
    }];
    options.properties = properties.as_ptr();
    options.property_count = 1;
    assert_eq!(
        run(script, &[json(c"payload", b"1")], &options),
        Err("LI090".into())
    );
    let properties = [LinaProperty {
        name: ptr::null(),
        value: c"a".as_ptr(),
    }];
    options.properties = properties.as_ptr();
    assert_eq!(
        run(script, &[json(c"payload", b"1")], &options),
        Err("LI090".into())
    );
    // SAFETY: freed once.
    unsafe {
        lina_script_free(script);
        lina_engine_free(engine);
    }
}

#[test]
fn empty_buffers_may_be_null() {
    let engine = engine();
    let script = compile(engine, IDENTITY);
    let mut input = json(c"payload", b"");
    input.bytes = ptr::null();
    input.mime = c"text/plain".as_ptr();
    assert_eq!(run(script, &[input], ptr::null()), Ok(b"\"\"".to_vec()));
    // An empty source is a script, not an argument error.
    let mut error = ptr::null_mut();
    // SAFETY: a null source of length 0.
    let empty = unsafe {
        lina_engine_compile(
            engine,
            ptr::null(),
            0,
            ptr::null(),
            std::ptr::null(),
            &mut error,
        )
    };
    if empty.is_null() {
        let code = text(unsafe { lina_error_code(error) });
        assert_ne!(code, "LI090");
        // SAFETY: freed once.
        unsafe { lina_error_free(error) };
    }
    // SAFETY: freed once; `empty` may be null.
    unsafe {
        lina_script_free(empty);
        lina_script_free(script);
        lina_engine_free(engine);
    }
}

#[test]
fn invalid_utf8_is_refused() {
    let engine = engine();
    let script = compile(engine, IDENTITY);
    // SAFETY: every string is NUL-terminated, some not UTF-8.
    unsafe {
        let source = IDENTITY.as_bytes();
        assert_eq!(
            code(|e| lina_engine_compile(
                engine,
                source.as_ptr(),
                source.len(),
                bad_utf8(),
                std::ptr::null(),
                e
            )
            .is_null()),
            "LI090"
        );
        assert_eq!(
            code(|e| lina_engine_compile(
                engine,
                BAD_UTF8.as_ptr(),
                2,
                ptr::null(),
                std::ptr::null(),
                e
            )
            .is_null()),
            "LI090"
        );
        let roots = [bad_utf8()];
        assert_eq!(
            code(|e| lina_engine_new(roots.as_ptr(), 1, e).is_null()),
            "LI090"
        );
    }
    let mut input = json(c"payload", b"1");
    input.name = bad_utf8();
    assert_eq!(run(script, &[input], ptr::null()), Err("LI090".into()));
    let mut input = json(c"payload", b"1");
    input.mime = bad_utf8();
    assert_eq!(run(script, &[input], ptr::null()), Err("LI090".into()));
    let mut options = options();
    options.time_zone = bad_utf8();
    assert_eq!(
        run(script, &[json(c"payload", b"1")], &options),
        Err("LI090".into())
    );
    options.time_zone = c"Mars/Olympus_Mons".as_ptr();
    assert_eq!(
        run(script, &[json(c"payload", b"1")], &options),
        Err("LI091".into())
    );
    let mut options = self::options();
    let properties = [LinaProperty {
        name: c"a".as_ptr(),
        value: bad_utf8(),
    }];
    options.properties = properties.as_ptr();
    options.property_count = 1;
    assert_eq!(
        run(script, &[json(c"payload", b"1")], &options),
        Err("LI090".into())
    );
    let mut at = 0usize;
    let reader = LinaReader {
        name: bad_utf8(),
        read: Some(array_read),
        user_data: (&mut at as *mut usize).cast(),
        mime: c"application/json".as_ptr(),
    };
    assert_eq!(
        stream(script, &reader, Some(discard), ptr::null()),
        Err("LI090".into())
    );
    let reader = LinaReader {
        name: c"payload".as_ptr(),
        mime: bad_utf8(),
        ..reader
    };
    assert_eq!(
        stream(script, &reader, Some(discard), ptr::null()),
        Err("LI090".into())
    );
    // SAFETY: freed once.
    unsafe {
        lina_script_free(script);
        lina_engine_free(engine);
    }
}

#[test]
fn run_options_of_no_version_are_refused() {
    let engine = engine();
    let script = compile(engine, IDENTITY);
    let input = [json(c"payload", b"1")];
    let mut options = options();
    for size in [
        0, 4, 95, 96, 97, 100, 120, 127, 128, 129, 136, 143, 144, 145, 148, 151, 153, 200,
    ] {
        options.size = size;
        assert_eq!(
            run(script, &input, &options),
            Err("LI091".into()),
            "size {size}"
        );
    }
    // SAFETY: freed once.
    unsafe {
        lina_script_free(script);
        lina_engine_free(engine);
    }
}

#[test]
fn damaged_programs_are_refused() {
    let engine = engine();
    let script = compile(engine, IDENTITY);
    let mut error = ptr::null_mut();
    // SAFETY: a live script.
    let result = unsafe { lina_script_serialize(script, &mut error) };
    assert!(error.is_null() && !result.is_null());
    // SAFETY: a live result, freed once.
    let bytes = unsafe {
        let bytes =
            std::slice::from_raw_parts(lina_result_bytes(result), lina_result_len(result)).to_vec();
        lina_result_free(result);
        bytes
    };
    let load = |bytes: &[u8]| {
        code(|e| {
            // SAFETY: a live engine and a valid buffer.
            unsafe { lina_engine_load(engine, bytes.as_ptr(), bytes.len(), e) }.is_null()
        })
    };
    // Miri runs a few of the cases.
    let step = if cfg!(miri) { bytes.len() / 4 } else { 1 };
    for len in (0..bytes.len()).step_by(step.max(1)) {
        assert_eq!(load(&bytes[..len]), "LI093", "truncated to {len}");
    }
    for at in (0..bytes.len()).step_by(step.max(1) * 3) {
        let mut damaged = bytes.clone();
        damaged[at] ^= 0x41;
        assert_eq!(load(&damaged), "LI093", "byte {at} changed");
    }
    // SAFETY: freed once.
    unsafe {
        lina_script_free(script);
        lina_engine_free(engine);
    }
}

#[test]
fn callbacks_that_break_their_contract_fail_the_run() {
    let engine = engine();
    let script = compile(engine, IDENTITY);
    let reader = |read: LinaReadFn| LinaReader {
        name: c"payload".as_ptr(),
        read,
        user_data: ptr::null_mut(),
        mime: c"application/json".as_ptr(),
    };
    assert_eq!(
        stream(script, &reader(None), Some(discard), ptr::null()),
        Err("LI090".into())
    );
    assert_eq!(
        stream(script, &reader(Some(empty_read)), None, ptr::null()),
        Err("LI090".into())
    );
    for read in [overlong_read, failing_read] {
        let code = stream(script, &reader(Some(read)), Some(discard), ptr::null()).unwrap_err();
        assert_ne!(code, CODE_PANIC);
    }
    let mut at = 0usize;
    let counted = LinaReader {
        user_data: (&mut at as *mut usize).cast(),
        ..reader(Some(array_read))
    };
    let code = stream(script, &counted, Some(refuse_write), ptr::null()).unwrap_err();
    assert_ne!(code, CODE_PANIC);
    // SAFETY: freed once.
    unsafe {
        lina_script_free(script);
        lina_engine_free(engine);
    }
}

unsafe extern "C" fn odd_modules(
    _user: *mut c_void,
    path: *const c_char,
    kind: *mut i32,
) -> *const c_char {
    // SAFETY: Lina passes a NUL-terminated path and a writable kind.
    unsafe {
        match CStr::from_ptr(path).to_bytes() {
            b"odd::Bytes" => bad_utf8(),
            b"odd::Kind" => {
                *kind = 7;
                c"export var x = 1".as_ptr()
            }
            _ => ptr::null(),
        }
    }
}

#[test]
fn module_resolvers_that_break_their_contract_fail_the_import() {
    let engine = engine();
    let mut error = ptr::null_mut();
    // SAFETY: a live engine and a callback that ignores its user data.
    let added = unsafe {
        lina_engine_add_module_resolver(engine, Some(odd_modules), ptr::null_mut(), &mut error)
    };
    assert_eq!(added, 0);
    for module in ["odd::Bytes", "odd::Kind"] {
        let source = format!("%lina 0.1\nimport * from {module}\n---\n1");
        let code = code(|e| {
            // SAFETY: a live engine and a valid source buffer.
            unsafe {
                lina_engine_compile(
                    engine,
                    source.as_ptr(),
                    source.len(),
                    ptr::null(),
                    std::ptr::null(),
                    e,
                )
            }
            .is_null()
        });
        assert_ne!(code, CODE_PANIC, "{module}");
    }
    // SAFETY: freed once.
    unsafe { lina_engine_free(engine) };
}

#[test]
fn stats_are_written_only_as_far_as_their_size() {
    let engine = engine();
    let script = compile(engine, IDENTITY);
    let input = json(c"payload", b"1");
    for size in [0u32, 4, 12, 20] {
        let mut stats = LinaRunStats {
            size,
            steps: u64::MAX,
            peak_depth: u64::MAX,
            read_us: u64::MAX,
            eval_us: u64::MAX,
            write_us: u64::MAX,
            elapsed_us: u64::MAX,
        };
        let mut error = ptr::null_mut();
        // SAFETY: a live script; `stats` is a whole struct.
        let result = unsafe {
            lina_script_run_with_stats(script, &input, 1, ptr::null(), &mut stats, &mut error)
        };
        assert!(error.is_null() && !result.is_null());
        // SAFETY: freed once.
        unsafe { lina_result_free(result) };
        assert_eq!(stats.size, size);
        // `steps` ends at byte 16 and `peak_depth` starts there.
        assert_eq!(stats.peak_depth == u64::MAX, size <= 16, "size {size}");
        assert_eq!(stats.read_us, u64::MAX, "size {size}");
    }
    // SAFETY: freed once.
    unsafe {
        lina_script_free(script);
        lina_engine_free(engine);
    }
}

#[test]
fn out_of_range_indexes_answer_null() {
    let engine = engine();
    let script = compile(engine, IDENTITY);
    // SAFETY: a live script.
    unsafe {
        assert_eq!(lina_script_input_count(script), 1);
        for index in [1, 2, usize::MAX] {
            assert!(lina_script_input_name(script, index).is_null());
            assert!(lina_script_input_media_type(script, index).is_null());
        }
        lina_script_free(script);
        lina_engine_free(engine);
    }
}
