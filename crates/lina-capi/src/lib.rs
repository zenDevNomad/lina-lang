//! A C ABI over the `lina` facade, for hosts that embed Lina through a
//! foreign function interface (Java FFM, C, C++, Go, …).
//!
//! The header `include/lina.h` documents every function and the ownership
//! rules. In short:
//!
//! - Every handle (`LinaEngine`, `LinaScript`, `LinaResult`, `LinaError`,
//!   `LinaCancel`) is created by a `lina_*_new`, `lina_engine_compile` or
//!   `lina_script_run` call and released with its `lina_*_free` function.
//!   Free functions accept null.
//! - Strings and byte buffers returned by accessors are owned by the handle
//!   they come from and stay valid until that handle is freed.
//! - Functions that can fail take a `LinaError **error` out-parameter. On
//!   success they store null there; on failure they return null (or the
//!   documented default) and store a new error the caller must free.
//! - A `LinaScript` is immutable: any number of threads may run it at once.
//! - No call unwinds into the caller. A panic inside Lina becomes an error
//!   with the code `LI099`.

// The facade's error type is large on purpose; the ABI converts it at once.
#![allow(clippy::result_large_err)]

/// Counts each thread's allocations, so that runs can be given a memory
/// limit (`LinaRunOptions.max_memory_bytes`). A host that links the static
/// library or the rlib gets it too: Rust code then allocates through it.
#[global_allocator]
static ALLOCATOR: lina::CountingAllocator = lina::CountingAllocator;

mod host;
#[cfg(target_os = "wasi")]
pub mod wasm;

use lina::native as value;
pub use lina::native::{JAVA_MEDIA_TYPE, VALUE_MEDIA_TYPE as LINA_VALUE_MEDIA_TYPE};

use std::ffi::{CStr, CString, c_char, c_void};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::ptr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

/// The version of this ABI. It changes when a function signature or a
/// struct layout changes incompatibly.
pub const LINA_ABI_VERSION: u32 = 2;

/// `LinaRunOptions.flags`: use `fixed_clock_ms` as the value of `now()`.
pub const LINA_RUN_FIXED_CLOCK: u32 = 1;
/// `LinaRunOptions.flags`: use `random_seed` for `random`, `randomInt` and `uuid`.
pub const LINA_RUN_RANDOM_SEED: u32 = 2;
/// `LinaRunOptions.flags`: grant no host privileges to the script.
pub const LINA_RUN_UNTRUSTED: u32 = 4;

/// `lina_script_run_stream` read the payload record by record.
pub const LINA_RUN_STREAMED: i32 = 1;
/// `lina_script_run_stream` read the whole payload first.
pub const LINA_RUN_MATERIALIZED: i32 = 0;

/// The media type of `lina_script_serialize` results.
pub const LINA_PROGRAM_MEDIA_TYPE: &str = "application/vnd.lina.program";

/// Log levels passed to a [`LinaLogFn`].
pub const LINA_LOG_DEBUG: i32 = 0;
pub const LINA_LOG_INFO: i32 = 1;
pub const LINA_LOG_WARN: i32 = 2;
pub const LINA_LOG_ERROR: i32 = 3;

/// What a [`LinaModuleFn`] returned, written to its `kind` argument: Lina
/// source (the value `kind` holds when the callback is called).
pub const LINA_MODULE_DEFAULT: i32 = 0;
/// Not source but a message that fails the import.
pub const LINA_MODULE_ERROR: i32 = 2;

/// An argument was null, out of range or not valid UTF-8.
pub const CODE_INVALID_ARGUMENT: &str = "LI090";
/// A `LinaRunOptions` field could not be used (unknown time zone, bad size).
pub const CODE_INVALID_OPTION: &str = "LI091";
/// Lina panicked. This is a bug in Lina; the process is still usable.
pub const CODE_PANIC: &str = "LI099";

/// Compiles scripts; holds the module roots imports may read from.
pub struct LinaEngine {
    engine: lina::Engine,
}

/// A compiled script. Immutable and safe to run from many threads at once.
pub struct LinaScript {
    script: lina::Script,
    output_media_type: CString,
    /// The output is `application/java`: runs return a native value.
    native_output: bool,
    inputs: Vec<ScriptInput>,
}

struct ScriptInput {
    name: CString,
    media_type: Option<CString>,
}

/// The output of a run: bytes in the script's output format.
pub struct LinaResult {
    bytes: Vec<u8>,
    media_type: CString,
}

/// An error with a stable code and, when known, a source location.
pub struct LinaError {
    kind: CString,
    code: CString,
    message: CString,
    module: CString,
    help: Option<CString>,
    data_path: Option<CString>,
    rendered: CString,
    line: u32,
    column: u32,
}

/// A cancellation flag a host can raise from any thread while a run is in
/// progress.
pub struct LinaCancel {
    flag: Arc<AtomicBool>,
}

/// One input of a run.
#[repr(C)]
pub struct LinaInput {
    /// The input's name, such as `payload` or `vars`. NUL-terminated UTF-8.
    pub name: *const c_char,
    /// The input's bytes; may be null when `len` is 0.
    pub bytes: *const u8,
    pub len: usize,
    /// The media type, such as `application/json`; null to rely on the
    /// script's `input` directive.
    pub mime: *const c_char,
}

/// Reads up to `capacity` bytes into `buffer`: returns the number of bytes
/// read, 0 at the end of the input, or a negative number on an error.
pub type LinaReadFn =
    Option<unsafe extern "C" fn(user: *mut c_void, buffer: *mut u8, capacity: usize) -> isize>;

/// Writes `len` bytes: returns 0 on success, anything else on an error.
pub type LinaWriteFn =
    Option<unsafe extern "C" fn(user: *mut c_void, bytes: *const u8, len: usize) -> i32>;

/// An input read through a callback.
#[repr(C)]
pub struct LinaReader {
    /// The input's name. NUL-terminated UTF-8.
    pub name: *const c_char,
    pub read: LinaReadFn,
    /// Passed to `read`.
    pub user_data: *mut c_void,
    /// The media type; null to rely on the script's `input` directive.
    pub mime: *const c_char,
}

/// A host's read callback as a [`std::io::Read`].
struct CallbackReader {
    read: unsafe extern "C" fn(*mut c_void, *mut u8, usize) -> isize,
    user: *mut c_void,
}

impl std::io::Read for CallbackReader {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        // SAFETY: the callback follows the `LinaReadFn` contract: it writes
        // at most `buf.len()` bytes into `buf`.
        let read = unsafe { (self.read)(self.user, buf.as_mut_ptr(), buf.len()) };
        match usize::try_from(read) {
            Ok(read) if read <= buf.len() => Ok(read),
            Ok(_) => Err(std::io::Error::other(
                "the host's read callback returned more bytes than asked for",
            )),
            Err(_) => Err(std::io::Error::other("the host's read callback failed")),
        }
    }
}

/// A host's write callback as a [`std::io::Write`].
struct CallbackWriter {
    write: unsafe extern "C" fn(*mut c_void, *const u8, usize) -> i32,
    user: *mut c_void,
}

impl std::io::Write for CallbackWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        // SAFETY: `buf` is readable for its length during the call.
        match unsafe { (self.write)(self.user, buf.as_ptr(), buf.len()) } {
            0 => Ok(buf.len()),
            _ => Err(std::io::Error::other("the host's write callback failed")),
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Receives the script's `log` output: the level (`LINA_LOG_*`), the
/// prefix, the logged value written in the Lina format, and the
/// `log_user_data` pointer.
pub type LinaLogFn = Option<
    unsafe extern "C" fn(level: i32, prefix: *const c_char, text: *const c_char, user: *mut c_void),
>;

/// Options of one run. Zero means "the default" for every limit.
#[repr(C)]
pub struct LinaRunOptions {
    /// `sizeof(LinaRunOptions)`; set by `lina_run_options_init`.
    pub size: u32,
    /// `LINA_RUN_FIXED_CLOCK`, `LINA_RUN_RANDOM_SEED` and `LINA_RUN_UNTRUSTED`.
    pub flags: u32,
    pub max_call_depth: u64,
    pub max_steps: u64,
    pub max_string_bytes: u64,
    pub max_collection_len: u64,
    pub timeout_ms: u64,
    /// Milliseconds since the Unix epoch, used with `LINA_RUN_FIXED_CLOCK`.
    pub fixed_clock_ms: i64,
    /// Used with `LINA_RUN_RANDOM_SEED`.
    pub random_seed: u64,
    /// An IANA zone name, an offset such as `+02:00`, or `system`. Null
    /// means UTC.
    pub time_zone: *const c_char,
    pub log: LinaLogFn,
    pub log_user_data: *mut c_void,
    /// Null when the run cannot be cancelled.
    pub cancel: *const LinaCancel,
    /// `property_count` name and value pairs that `prop(name)` answers
    /// and `props()` lists. Null when the count
    /// is 0.
    pub properties: *const LinaProperty,
    pub property_count: usize,
    /// Asked for a property `properties` does not have; null to ask
    /// nothing. `props()` does not list what it answers.
    pub property: LinaPropertyFn,
    /// Passed to `property`.
    pub property_user_data: *mut c_void,
    /// The most bytes the output may have; 0 means no limit.
    pub max_output_bytes: u64,
    /// The deepest nesting the JSON reader accepts; 0 means 1000.
    pub max_json_depth: u64,
    /// The most heap bytes compilation or a run may hold; 0 means no limit.
    pub max_memory_bytes: u64,
}

/// A property for `prop(name)`: NUL-terminated UTF-8 name and value.
#[repr(C)]
pub struct LinaProperty {
    pub name: *const c_char,
    pub value: *const c_char,
}

/// Looks up a property for `prop(name)`: returns its value as NUL-terminated
/// UTF-8, or null when there is none. The value must stay valid until the
/// run returns; Lina copies it at once.
pub type LinaPropertyFn =
    Option<unsafe extern "C" fn(user: *mut c_void, name: *const c_char) -> *const c_char>;

/// Finds the source of the module `path` (`acme::billing::Fees`) that a
/// script imports: returns NUL-terminated UTF-8 source, or null when the
/// host has no such module. `kind` points to `LINA_MODULE_DEFAULT`; the
/// host may set it to `LINA_MODULE_ERROR` when the text is a message that
/// fails the import. The text must stay valid until the compilation returns;
/// Lina copies it at once. Called on the compiling thread, from any thread
/// that compiles with the engine.
pub type LinaModuleFn = Option<
    unsafe extern "C" fn(user: *mut c_void, path: *const c_char, kind: *mut i32) -> *const c_char,
>;

/// The function type behind [`LinaModuleFn`].
type ModuleFn =
    unsafe extern "C" fn(user: *mut c_void, path: *const c_char, kind: *mut i32) -> *const c_char;

/// A [`LinaModuleFn`] and its user data, as a module resolver.
struct CallbackModules {
    resolve: ModuleFn,
    user: *mut c_void,
}

// SAFETY: the host promises that the callback may be called from any
// thread that compiles with the engine, with the same user data.
unsafe impl Send for CallbackModules {}
// SAFETY: as above.
unsafe impl Sync for CallbackModules {}

impl lina::ModuleResolver for CallbackModules {
    fn resolve(&self, path: &str) -> Result<Option<lina::ResolvedModule>, String> {
        let path = c_string(path);
        let resolve = self.resolve;
        let user = self.user;
        // A panic cannot cross the callback; an unwinding host is a bug
        // the contract rules out.
        let mut kind = LINA_MODULE_DEFAULT;
        // SAFETY: the callback follows the `LinaModuleFn` contract.
        let text = unsafe { resolve(user, path.as_ptr(), &mut kind) };
        if text.is_null() {
            return Ok(None);
        }
        // SAFETY: a NUL-terminated string valid until the call returned.
        let source = unsafe { CStr::from_ptr(text) };
        let Ok(source) = source.to_str() else {
            return Err(format!(
                "the module resolver returned invalid UTF-8 for `{}`",
                path.to_string_lossy()
            ));
        };
        match kind {
            LINA_MODULE_DEFAULT => Ok(Some(lina::ResolvedModule::new(source))),
            LINA_MODULE_ERROR => Err(source.to_owned()),
            other => Err(format!(
                "the module resolver returned the unknown kind {other} for `{}`",
                path.to_string_lossy()
            )),
        }
    }
}

fn c_string(text: impl Into<Vec<u8>>) -> CString {
    let mut bytes = text.into();
    bytes.retain(|byte| *byte != 0);
    CString::new(bytes).unwrap_or_default()
}

impl LinaError {
    fn new(kind: &str, code: &str, message: impl Into<String>) -> LinaError {
        let message = message.into();
        LinaError {
            kind: c_string(kind),
            code: c_string(code),
            rendered: c_string(format!("error[{code}]: {message}\n")),
            message: c_string(message),
            module: CString::default(),
            help: None,
            data_path: None,
            line: 0,
            column: 0,
        }
    }

    fn argument(message: impl Into<String>) -> LinaError {
        LinaError::new("argument", CODE_INVALID_ARGUMENT, message)
    }

    fn option(message: impl Into<String>) -> LinaError {
        LinaError::new("argument", CODE_INVALID_OPTION, message)
    }

    fn from_lina(error: &lina::Error, source: Option<&str>) -> LinaError {
        let kind = match error.kind {
            lina::ErrorClass::Io => "io",
            lina::ErrorClass::Syntax => "syntax",
            lina::ErrorClass::Compile => "compile",
            lina::ErrorClass::Runtime(_) => "runtime",
            lina::ErrorClass::Format => "format",
        };
        let (line, column) = error.location.map_or((0, 0), |location| {
            (
                u32::try_from(location.line).unwrap_or(u32::MAX),
                u32::try_from(location.column).unwrap_or(u32::MAX),
            )
        });
        LinaError {
            kind: c_string(kind),
            code: c_string(error.code),
            message: c_string(error.message.as_str()),
            module: c_string(error.module.as_str()),
            help: error.help.as_deref().map(c_string),
            data_path: error.data_path.as_deref().map(c_string),
            rendered: c_string(lina::render(error, source)),
            line,
            column,
        }
    }

    fn panic(payload: Box<dyn std::any::Any + Send>) -> LinaError {
        let detail = payload
            .downcast_ref::<&str>()
            .map(|text| (*text).to_owned())
            .or_else(|| payload.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "unknown cause".to_owned());
        // Dropping a payload can itself panic; never let that escape.
        let _ = catch_unwind(AssertUnwindSafe(move || drop(payload)));
        LinaError::new(
            "internal",
            CODE_PANIC,
            format!("Lina panicked: {detail}. This is a bug in Lina; please report it"),
        )
    }
}

/// Runs `body`, turning an error or a panic into a `LinaError` stored in
/// `error_out`, and returning `default` in that case.
fn ffi<T>(
    error_out: *mut *mut LinaError,
    default: T,
    body: impl FnOnce() -> Result<T, LinaError>,
) -> T {
    if !error_out.is_null() {
        // SAFETY: the caller passes null or a pointer to writable storage
        // for one `LinaError *`, as every fallible function documents.
        unsafe { error_out.write(ptr::null_mut()) };
    }
    let error = match catch_unwind(AssertUnwindSafe(|| on_own_stack(body))) {
        Ok(Ok(value)) => return value,
        Ok(Err(error)) => error,
        Err(payload) => LinaError::panic(payload),
    };
    if !error_out.is_null() {
        // SAFETY: as above; the error is handed over to the caller, who
        // releases it with `lina_error_free`.
        unsafe { error_out.write(into_raw(error)) };
    }
    default
}

/// Runs an infallible accessor, returning `default` if it panics.
fn guard<T>(default: T, body: impl FnOnce() -> T) -> T {
    catch_unwind(AssertUnwindSafe(|| on_own_stack(body))).unwrap_or(default)
}

/// Runs `body` with compiling kept on the calling thread's own stack, so
/// that the host's module resolvers run there, as a JVM requires. A script
/// too deep for that stack fails to compile with `LR010`.
fn on_own_stack<T>(body: impl FnOnce() -> T) -> T {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            lina::set_pass_stack(self.0);
        }
    }
    let _restore = Restore(lina::set_pass_stack(false));
    body()
}

/// # Safety
/// `pointer` is null or points to a live handle of type `T`.
unsafe fn handle<'a, T>(pointer: *const T, what: &str) -> Result<&'a T, LinaError> {
    // SAFETY: guaranteed by the caller; null is rejected by `as_ref`.
    unsafe { pointer.as_ref() }.ok_or_else(|| LinaError::argument(format!("{what} is null")))
}

/// # Safety
/// `pointer` is null or points to a NUL-terminated string that stays valid
/// for the duration of the call.
unsafe fn optional_str<'a>(
    pointer: *const c_char,
    what: &str,
) -> Result<Option<&'a str>, LinaError> {
    if pointer.is_null() {
        return Ok(None);
    }
    // SAFETY: non-null and NUL-terminated, as guaranteed by the caller.
    let text = unsafe { CStr::from_ptr(pointer) };
    text.to_str()
        .map(Some)
        .map_err(|_| LinaError::argument(format!("{what} is not valid UTF-8")))
}

/// # Safety
/// As for [`optional_str`].
unsafe fn required_str<'a>(pointer: *const c_char, what: &str) -> Result<&'a str, LinaError> {
    // SAFETY: forwarded from the caller.
    unsafe { optional_str(pointer, what) }?
        .ok_or_else(|| LinaError::argument(format!("{what} is null")))
}

/// # Safety
/// `pointer` is null only if `len` is 0, and otherwise points to `len`
/// readable elements that stay valid for the duration of the call.
unsafe fn slice<'a, T>(pointer: *const T, len: usize, what: &str) -> Result<&'a [T], LinaError> {
    if len == 0 {
        return Ok(&[]);
    }
    if pointer.is_null() {
        return Err(LinaError::argument(format!(
            "{what} is null but its length is {len}"
        )));
    }
    // SAFETY: non-null, aligned and valid for `len` elements, as
    // guaranteed by the caller.
    Ok(unsafe { std::slice::from_raw_parts(pointer, len) })
}

/// A type handed to the caller as a handle, with a count of how many are
/// live.
trait Handle {
    fn live() -> &'static AtomicUsize;
}

static LIVE_ENGINES: AtomicUsize = AtomicUsize::new(0);
static LIVE_SCRIPTS: AtomicUsize = AtomicUsize::new(0);
static LIVE_RESULTS: AtomicUsize = AtomicUsize::new(0);
static LIVE_ERRORS: AtomicUsize = AtomicUsize::new(0);
static LIVE_CANCELS: AtomicUsize = AtomicUsize::new(0);

macro_rules! handle_count {
    ($($handle:ty => $count:ident),* $(,)?) => {
        $(impl Handle for $handle {
            fn live() -> &'static AtomicUsize {
                &$count
            }
        })*
    };
}

handle_count! {
    LinaEngine => LIVE_ENGINES,
    LinaScript => LIVE_SCRIPTS,
    LinaResult => LIVE_RESULTS,
    LinaError => LIVE_ERRORS,
    LinaCancel => LIVE_CANCELS,
}

/// How many handles of each kind the process holds: created and not freed
/// yet. Leak tests check that these return to zero.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LiveHandles {
    pub engines: usize,
    pub scripts: usize,
    pub results: usize,
    pub errors: usize,
    pub cancels: usize,
}

/// The handles the process holds now.
pub fn live_handles() -> LiveHandles {
    LiveHandles {
        engines: LIVE_ENGINES.load(Ordering::Relaxed),
        scripts: LIVE_SCRIPTS.load(Ordering::Relaxed),
        results: LIVE_RESULTS.load(Ordering::Relaxed),
        errors: LIVE_ERRORS.load(Ordering::Relaxed),
        cancels: LIVE_CANCELS.load(Ordering::Relaxed),
    }
}

fn into_raw<T: Handle>(value: T) -> *mut T {
    T::live().fetch_add(1, Ordering::Relaxed);
    Box::into_raw(Box::new(value))
}

/// # Safety
/// `pointer` is null or was returned by `into_raw::<T>` and not freed yet.
unsafe fn free<T: Handle>(pointer: *mut T) {
    if pointer.is_null() {
        return;
    }
    // SAFETY: the pointer came from `Box::into_raw` and is freed once.
    let boxed = unsafe { Box::from_raw(pointer) };
    T::live().fetch_sub(1, Ordering::Relaxed);
    let _ = catch_unwind(AssertUnwindSafe(move || drop(boxed)));
}

/// The Lina version, such as `0.1.0`. A static string.
#[unsafe(no_mangle)]
pub extern "C" fn lina_version() -> *const c_char {
    const VERSION: &CStr =
        match CStr::from_bytes_with_nul(concat!(env!("CARGO_PKG_VERSION"), "\0").as_bytes()) {
            Ok(version) => version,
            Err(_) => c"unknown",
        };
    VERSION.as_ptr()
}

/// [`LINA_ABI_VERSION`] of this library.
#[unsafe(no_mangle)]
pub extern "C" fn lina_abi_version() -> u32 {
    LINA_ABI_VERSION
}

/// Fills `options` with defaults: no limits beyond Lina's defaults, the
/// system clock, UTC, no log callback and no cancellation.
///
/// # Safety
/// `options` is null or points to writable storage for a `LinaRunOptions`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lina_run_options_init(options: *mut LinaRunOptions) {
    if options.is_null() {
        return;
    }
    let defaults = LinaRunOptions {
        size: size_of::<LinaRunOptions>() as u32,
        flags: 0,
        max_call_depth: 0,
        max_steps: 0,
        max_string_bytes: 0,
        max_collection_len: 0,
        timeout_ms: 0,
        fixed_clock_ms: 0,
        random_seed: 0,
        time_zone: ptr::null(),
        log: None,
        log_user_data: ptr::null_mut(),
        cancel: ptr::null(),
        properties: ptr::null(),
        property_count: 0,
        property: None,
        property_user_data: ptr::null_mut(),
        max_output_bytes: 0,
        max_json_depth: 0,
        max_memory_bytes: 0,
    };
    // SAFETY: non-null and writable, as guaranteed by the caller.
    unsafe { options.write(defaults) };
}

/// Creates an engine. `module_roots` lists `root_count` directories that
/// scripts may import modules from; with none, scripts can import only
/// the bundled standard library.
///
/// # Safety
/// `module_roots` is null only if `root_count` is 0; otherwise it points to
/// `root_count` NUL-terminated strings. `error` is null or writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lina_engine_new(
    module_roots: *const *const c_char,
    root_count: usize,
    error: *mut *mut LinaError,
) -> *mut LinaEngine {
    ffi(error, ptr::null_mut(), || {
        // SAFETY: forwarded from the caller.
        let pointers = unsafe { slice(module_roots, root_count, "module_roots") }?;
        let mut roots = Vec::with_capacity(pointers.len());
        for pointer in pointers {
            // SAFETY: each entry is a NUL-terminated string (caller contract).
            let root = unsafe { required_str(*pointer, "a module root") }?;
            roots.push(PathBuf::from(root));
        }
        let engine = if roots.is_empty() {
            lina::Engine::new()
        } else {
            lina::Engine::with_module_roots(roots)
        };
        Ok(into_raw(LinaEngine { engine }))
    })
}

/// Adds a host callback that resolves the modules scripts import by name,
/// asked after the bundled standard library and before the module roots;
/// callbacks set earlier are asked first. Returns 0, or -1 with `*error`
/// set.
///
/// # Safety
/// `engine` is a live engine that no other thread is using during this
/// call; `resolve` follows the `LinaModuleFn` contract and, with
/// `user_data`, stays callable for as long as the engine is used to
/// compile; `error` is null or writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lina_engine_add_module_resolver(
    engine: *mut LinaEngine,
    resolve: LinaModuleFn,
    user_data: *mut c_void,
    error: *mut *mut LinaError,
) -> i32 {
    ffi(error, -1, || {
        // SAFETY: forwarded from the caller.
        let engine =
            unsafe { engine.as_mut() }.ok_or_else(|| LinaError::argument("engine is null"))?;
        let resolve = resolve.ok_or_else(|| LinaError::argument("resolve is null"))?;
        let resolver = Arc::new(CallbackModules {
            resolve,
            user: user_data,
        });
        engine.engine = engine.engine.clone().with_resolver(resolver);
        Ok(0)
    })
}

/// Releases an engine. Scripts compiled with it stay valid.
///
/// # Safety
/// `engine` is null or a live engine that no other thread is using.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lina_engine_free(engine: *mut LinaEngine) {
    // SAFETY: forwarded from the caller.
    unsafe { free(engine) }
}

/// Compiles `source_len` bytes of UTF-8 Lina source. `name` (nullable)
/// names the script in errors. Only `timeout_ms`, `max_memory_bytes` and
/// `cancel` of `options` apply. Their budget starts anew on each call.
///
/// # Safety
/// `engine` is a live engine; `source` points to `source_len` readable
/// bytes; `name` is null or NUL-terminated; `options` is null or a valid
/// `LinaRunOptions`; `error` is null or writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lina_engine_compile(
    engine: *const LinaEngine,
    source: *const u8,
    source_len: usize,
    name: *const c_char,
    options: *const LinaRunOptions,
    error: *mut *mut LinaError,
) -> *mut LinaScript {
    ffi(error, ptr::null_mut(), || {
        // SAFETY: forwarded from the caller.
        let engine = unsafe { handle(engine, "engine") }?;
        // SAFETY: forwarded from the caller.
        let source = unsafe { slice(source, source_len, "source") }?;
        let source = std::str::from_utf8(source)
            .map_err(|_| LinaError::argument("the source is not valid UTF-8"))?;
        // SAFETY: forwarded from the caller.
        let name = unsafe { optional_str(name, "name") }?;
        // SAFETY: the options and cancellation token follow the caller's contract.
        let (budget, _) = unsafe { operation_options(options) }?;
        let script = engine
            .engine
            .clone()
            .within_options(&budget)
            .compile_named(source, name.unwrap_or("main"))
            .map_err(|error| LinaError::from_lina(&error, Some(source)))?;
        Ok(into_raw(LinaScript::new(script)))
    })
}

impl LinaScript {
    fn new(script: lina::Script) -> LinaScript {
        let output_media_type = script
            .output()
            .map_or_else(|| lina::DEFAULT_OUTPUT.to_owned(), |output| output.mime);
        let inputs = script
            .inputs()
            .into_iter()
            .map(|input| ScriptInput {
                name: c_string(input.name),
                media_type: input.mime.map(c_string),
            })
            .collect();
        LinaScript {
            script,
            native_output: value::is_native_output(&output_media_type),
            output_media_type: c_string(output_media_type),
            inputs,
        }
    }

    fn error(&self, error: &lina::Error) -> LinaError {
        LinaError::from_lina(error, Some(self.script.source()))
    }

    /// Runs the script and returns its result as a native value.
    fn run_native(
        &self,
        inputs: lina::Inputs<'_>,
        options: &lina::RunOptions,
    ) -> Result<Vec<u8>, LinaError> {
        self.run_native_measured(inputs, options, None)
    }

    /// Runs as `run_native` does; with `stats`, records what the run did.
    fn run_native_measured(
        &self,
        inputs: lina::Inputs<'_>,
        options: &lina::RunOptions,
        stats: Option<&mut lina::RunStats>,
    ) -> Result<Vec<u8>, LinaError> {
        let started = stats.is_some().then(std::time::Instant::now);
        let values = self
            .script
            .read_inputs(inputs, options)
            .map_err(|error| self.error(&error));
        let read = started.map(|started| started.elapsed());
        let result = match stats {
            Some(stats) => {
                stats.read = read.unwrap_or_default();
                let result = values.and_then(|values| {
                    self.script
                        .evaluate_with_stats(&values, options, stats)
                        .map_err(|error| self.error(&error))
                });
                stats.elapsed = started.map(|started| started.elapsed()).unwrap_or_default();
                result
            }
            None => values.and_then(|values| {
                self.script
                    .evaluate(&values, options)
                    .map_err(|error| self.error(&error))
            }),
        }?;
        value::encode(&result).map_err(|message| {
            LinaError::from_lina(
                &lina::Error::format(format!("cannot write the result: {message}")),
                None,
            )
        })
    }
}

/// The inputs given as bytes. An input whose media type is
/// `application/vnd.lina.value` is a native value.
///
/// # Safety
/// Every input follows the `LinaInput` contract and stays valid for `'a`.
unsafe fn byte_inputs<'a>(
    inputs: &'a [LinaInput],
    mut run_inputs: lina::Inputs<'a>,
) -> Result<lina::Inputs<'a>, LinaError> {
    for input in inputs {
        // SAFETY: the fields follow the `LinaInput` contract.
        let name = unsafe { required_str(input.name, "an input name") }?;
        // SAFETY: as above.
        let bytes = unsafe { slice(input.bytes, input.len, "input bytes") }?;
        // SAFETY: as above.
        let mime = unsafe { optional_str(input.mime, "an input media type") }?;
        run_inputs = match mime {
            Some(mime) if value::is_value_media_type(mime) => {
                let decoded = value::decode(bytes).map_err(|message| {
                    LinaError::from_lina(
                        &lina::Error::format(format!("cannot read the input `{name}`: {message}")),
                        None,
                    )
                })?;
                run_inputs.value(name, decoded)
            }
            _ => run_inputs.bytes(name, bytes, mime),
        };
    }
    Ok(run_inputs)
}

/// The media type the script writes, such as `application/json`. Owned by
/// the script. Null if `script` is null.
///
/// # Safety
/// `script` is null or a live script.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lina_script_output_media_type(script: *const LinaScript) -> *const c_char {
    // SAFETY: forwarded from the caller.
    guard(ptr::null(), || match unsafe { script.as_ref() } {
        Some(script) => script.output_media_type.as_ptr(),
        None => ptr::null(),
    })
}

/// The number of inputs the script declares or uses (`payload`, `vars`, …).
///
/// # Safety
/// `script` is null or a live script.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lina_script_input_count(script: *const LinaScript) -> usize {
    // SAFETY: forwarded from the caller.
    guard(0, || {
        unsafe { script.as_ref() }.map_or(0, |script| script.inputs.len())
    })
}

/// The name of input `index`, or null if out of range. Owned by the script.
///
/// # Safety
/// `script` is null or a live script.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lina_script_input_name(
    script: *const LinaScript,
    index: usize,
) -> *const c_char {
    guard(ptr::null(), || {
        // SAFETY: forwarded from the caller.
        unsafe { script.as_ref() }
            .and_then(|script| script.inputs.get(index))
            .map_or(ptr::null(), |input| input.name.as_ptr())
    })
}

/// The media type input `index` declares, or null if it declares none or
/// `index` is out of range. Owned by the script.
///
/// # Safety
/// `script` is null or a live script.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lina_script_input_media_type(
    script: *const LinaScript,
    index: usize,
) -> *const c_char {
    guard(ptr::null(), || {
        // SAFETY: forwarded from the caller.
        unsafe { script.as_ref() }
            .and_then(|script| script.inputs.get(index))
            .and_then(|input| input.media_type.as_ref())
            .map_or(ptr::null(), |mime| mime.as_ptr())
    })
}

/// Runs the script. `inputs` holds `input_count` inputs; `options` may be
/// null for the defaults. Returns the result, or null with `*error` set.
/// Safe to call from many threads at once with the same script.
///
/// # Safety
/// `script` is a live script; `inputs` is null only if `input_count` is 0
/// and otherwise points to `input_count` valid `LinaInput`s; `options` is
/// null or a valid `LinaRunOptions` (see `lina_run_options_init`); `error`
/// is null or writable. All of it must stay valid until the call returns.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lina_script_run(
    script: *const LinaScript,
    inputs: *const LinaInput,
    input_count: usize,
    options: *const LinaRunOptions,
    error: *mut *mut LinaError,
) -> *mut LinaResult {
    ffi(error, ptr::null_mut(), || {
        // SAFETY: forwarded from the caller.
        let script = unsafe { handle(script, "script") }?;
        // SAFETY: forwarded from the caller.
        let inputs = unsafe { slice(inputs, input_count, "inputs") }?;
        // SAFETY: forwarded from the caller.
        let run_inputs = unsafe { byte_inputs(inputs, lina::Inputs::new()) }?;
        // SAFETY: forwarded from the caller.
        let options = unsafe { run_options(options, &script.script) }?;
        if script.native_output {
            return Ok(into_raw(LinaResult {
                bytes: script.run_native(run_inputs, &options)?,
                media_type: c_string(LINA_VALUE_MEDIA_TYPE),
            }));
        }
        let output = script
            .script
            .run(run_inputs, &options)
            .map_err(|error| LinaError::from_lina(&error, Some(script.script.source())))?;
        Ok(into_raw(LinaResult {
            bytes: output.bytes,
            media_type: c_string(output.mime),
        }))
    })
}

/// Runs the script with inputs given as bytes (`inputs`) and through read
/// callbacks (`readers`), and writes the output through `write`. A
/// `payload` reader is read record by record when the script streams (see
/// `lina stream-plan`); the output is then written as it is produced, and
/// an error in a later record leaves the earlier output written. Other
/// readers are read whole first. Returns `LINA_RUN_STREAMED` or
/// `LINA_RUN_MATERIALIZED`, or -1 with `*error` set. The output media type
/// is `lina_script_output_media_type`. The callbacks run on the calling
/// thread before the call returns.
///
/// # Safety
/// As for `lina_script_run`; `readers` is null only if `reader_count` is 0
/// and otherwise points to `reader_count` valid `LinaReader`s whose
/// callbacks follow the `LinaReadFn` contract; `write` follows the
/// `LinaWriteFn` contract.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn lina_script_run_stream(
    script: *const LinaScript,
    inputs: *const LinaInput,
    input_count: usize,
    readers: *const LinaReader,
    reader_count: usize,
    write: LinaWriteFn,
    write_user_data: *mut c_void,
    options: *const LinaRunOptions,
    error: *mut *mut LinaError,
) -> i32 {
    ffi(error, -1, || {
        // SAFETY: forwarded from the caller.
        let script = unsafe { handle(script, "script") }?;
        // SAFETY: forwarded from the caller.
        let inputs = unsafe { slice(inputs, input_count, "inputs") }?;
        // SAFETY: forwarded from the caller.
        let readers = unsafe { slice(readers, reader_count, "readers") }?;
        let write = write.ok_or_else(|| LinaError::argument("write is null"))?;
        // SAFETY: forwarded from the caller.
        let mut run_inputs = unsafe { byte_inputs(inputs, lina::Inputs::new()) }?;
        for reader in readers {
            // SAFETY: the fields follow the `LinaReader` contract.
            let name = unsafe { required_str(reader.name, "a reader name") }?;
            // SAFETY: as above.
            let mime = unsafe { optional_str(reader.mime, "a reader media type") }?;
            let read = reader
                .read
                .ok_or_else(|| LinaError::argument(format!("the reader `{name}` has no read")))?;
            run_inputs = run_inputs.reader(
                name,
                CallbackReader {
                    read,
                    user: reader.user_data,
                },
                mime,
            );
        }
        // SAFETY: forwarded from the caller.
        let options = unsafe { run_options(options, &script.script) }?;
        let mut out = CallbackWriter {
            write,
            user: write_user_data,
        };
        if script.native_output {
            let bytes = script.run_native(run_inputs, &options)?;
            std::io::Write::write_all(&mut out, &bytes).map_err(|error| {
                LinaError::from_lina(&lina::Error::format(error.to_string()), None)
            })?;
            return Ok(LINA_RUN_MATERIALIZED);
        }
        let info = script
            .script
            .run_to(run_inputs, out, &options)
            .map_err(|error| LinaError::from_lina(&error, Some(script.script.source())))?;
        Ok(if info.streamed {
            LINA_RUN_STREAMED
        } else {
            LINA_RUN_MATERIALIZED
        })
    })
}

/// Runs the script as `lina_script_run` does, but returns the result as a
/// native value (media type `application/vnd.lina.value`) whatever the
/// script's `output` directive says, as `application/java` output does.
///
/// # Safety
/// As for `lina_script_run`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lina_script_run_value(
    script: *const LinaScript,
    inputs: *const LinaInput,
    input_count: usize,
    options: *const LinaRunOptions,
    error: *mut *mut LinaError,
) -> *mut LinaResult {
    ffi(error, ptr::null_mut(), || {
        // SAFETY: forwarded from the caller.
        let script = unsafe { handle(script, "script") }?;
        // SAFETY: forwarded from the caller.
        let inputs = unsafe { slice(inputs, input_count, "inputs") }?;
        // SAFETY: forwarded from the caller.
        let run_inputs = unsafe { byte_inputs(inputs, lina::Inputs::new()) }?;
        // SAFETY: forwarded from the caller.
        let options = unsafe { run_options(options, &script.script) }?;
        Ok(into_raw(LinaResult {
            bytes: script.run_native(run_inputs, &options)?,
            media_type: c_string(LINA_VALUE_MEDIA_TYPE),
        }))
    })
}

/// What a run did, filled by `lina_script_run_with_stats`. Times are in
/// microseconds.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LinaRunStats {
    /// `sizeof(LinaRunStats)`; set by `lina_run_stats_init`. Later versions
    /// append fields and fill only those `size` covers.
    pub size: u32,
    /// Evaluation steps: function calls and items processed by builtins
    /// (what `max_steps` bounds).
    pub steps: u64,
    /// The deepest nesting of function calls reached (what
    /// `max_call_depth` bounds).
    pub peak_depth: u64,
    /// Reading the inputs in their formats.
    pub read_us: u64,
    /// Evaluating the script.
    pub eval_us: u64,
    /// Writing the output in its format.
    pub write_us: u64,
    /// The whole run.
    pub elapsed_us: u64,
}

impl LinaRunStats {
    fn from_lina(stats: &lina::RunStats) -> LinaRunStats {
        let micros = |took: Duration| u64::try_from(took.as_micros()).unwrap_or(u64::MAX);
        LinaRunStats {
            size: size_of::<LinaRunStats>() as u32,
            steps: stats.steps,
            peak_depth: stats.peak_depth as u64,
            read_us: micros(stats.read),
            eval_us: micros(stats.eval),
            write_us: micros(stats.write),
            elapsed_us: micros(stats.elapsed),
        }
    }

    /// Copies the fields `out.size` covers to `out`, keeping its `size`.
    ///
    /// # Safety
    /// `out` is null or points to writable storage of `out.size` bytes
    /// (at least the `size` field).
    unsafe fn store(&self, out: *mut LinaRunStats) {
        if out.is_null() {
            return;
        }
        // SAFETY: `out` is readable for its `size` field, as the caller
        // guarantees.
        let size = unsafe { ptr::addr_of!((*out).size).read_unaligned() } as usize;
        let len = size.min(size_of::<LinaRunStats>());
        let skip = size_of::<u32>();
        if len <= skip {
            return;
        }
        // SAFETY: both are valid for `len` bytes; the first `skip` bytes,
        // the size, stay as they are.
        unsafe {
            ptr::copy_nonoverlapping(
                (self as *const LinaRunStats as *const u8).add(skip),
                (out as *mut u8).add(skip),
                len - skip,
            );
        }
    }
}

/// Fills `stats` with zeros and sets `stats->size`.
///
/// # Safety
/// `stats` is null or points to writable storage for a `LinaRunStats`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lina_run_stats_init(stats: *mut LinaRunStats) {
    if stats.is_null() {
        return;
    }
    // SAFETY: non-null and writable, as guaranteed by the caller.
    unsafe {
        stats.write(LinaRunStats {
            size: size_of::<LinaRunStats>() as u32,
            ..LinaRunStats::default()
        })
    };
}

/// Runs the script as `lina_script_run` does and stores what the run did
/// in `*stats` (steps, deepest call nesting, phase times), also when the
/// run fails. `stats` may be null; initialise it with
/// `lina_run_stats_init`.
///
/// # Safety
/// As for `lina_script_run`; `stats` is null or points to writable
/// storage of `stats->size` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lina_script_run_with_stats(
    script: *const LinaScript,
    inputs: *const LinaInput,
    input_count: usize,
    options: *const LinaRunOptions,
    stats: *mut LinaRunStats,
    error: *mut *mut LinaError,
) -> *mut LinaResult {
    ffi(error, ptr::null_mut(), || {
        // SAFETY: forwarded from the caller.
        let script = unsafe { handle(script, "script") }?;
        // SAFETY: forwarded from the caller.
        let inputs = unsafe { slice(inputs, input_count, "inputs") }?;
        // SAFETY: forwarded from the caller.
        let run_inputs = unsafe { byte_inputs(inputs, lina::Inputs::new()) }?;
        // SAFETY: forwarded from the caller.
        let options = unsafe { run_options(options, &script.script) }?;
        let mut measured = lina::RunStats::default();
        let result = if script.native_output {
            script
                .run_native_measured(run_inputs, &options, Some(&mut measured))
                .map(|bytes| LinaResult {
                    bytes,
                    media_type: c_string(LINA_VALUE_MEDIA_TYPE),
                })
        } else {
            script
                .script
                .run_with_stats(run_inputs, &options, &mut measured)
                .map(|output| LinaResult {
                    bytes: output.bytes,
                    media_type: c_string(output.mime),
                })
                .map_err(|error| script.error(&error))
        };
        // SAFETY: forwarded from the caller.
        unsafe { LinaRunStats::from_lina(&measured).store(stats) };
        result.map(into_raw)
    })
}

/// The compiled program in a binary form `lina_engine_load` reads back, so
/// a host can compile scripts ahead of time (at build time) and only load
/// them later. The bytes are the result's bytes; its media type is
/// `application/vnd.lina.program`. They load only into the same Lina
/// version (`lina_version`); anything else fails with `LI093`. A script
/// with a constant that has no binary form fails with `LI094`.
///
/// # Safety
/// `script` is a live script; `error` is null or writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lina_script_serialize(
    script: *const LinaScript,
    error: *mut *mut LinaError,
) -> *mut LinaResult {
    ffi(error, ptr::null_mut(), || {
        // SAFETY: forwarded from the caller.
        let script = unsafe { handle(script, "script") }?;
        let bytes = script
            .script
            .to_bytes()
            .map_err(|error| LinaError::from_lina(&error, None))?;
        Ok(into_raw(LinaResult {
            bytes,
            media_type: c_string(LINA_PROGRAM_MEDIA_TYPE),
        }))
    })
}

/// Loads a program written by `lina_script_serialize`. The engine's module
/// roots are not read: the program holds every module it imports. Returns
/// null with `*error` set (`LI093`) when the bytes come from another Lina
/// version or are damaged. Free the script with `lina_script_free`.
///
/// # Safety
/// `engine` is a live engine; `bytes` points to `len` readable bytes;
/// `error` is null or writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lina_engine_load(
    engine: *const LinaEngine,
    bytes: *const u8,
    len: usize,
    error: *mut *mut LinaError,
) -> *mut LinaScript {
    ffi(error, ptr::null_mut(), || {
        // SAFETY: forwarded from the caller.
        let engine = unsafe { handle(engine, "engine") }?;
        // SAFETY: forwarded from the caller.
        let bytes = unsafe { slice(bytes, len, "bytes") }?;
        let script = engine
            .engine
            .load(bytes)
            .map_err(|error| LinaError::from_lina(&error, None))?;
        Ok(into_raw(LinaScript::new(script)))
    })
}

/// Validates the options layout and sets the budget shared by the two
/// entry points. Compilation never reads runtime callbacks or properties.
///
/// # Safety
/// `options` is null or points to a readable size field and, when its
/// size matches, a valid `LinaRunOptions` for the duration of the call.
unsafe fn operation_options<'a>(
    options: *const LinaRunOptions,
) -> Result<(lina::RunOptions, Option<&'a LinaRunOptions>), LinaError> {
    let mut run = lina::RunOptions::default();
    if options.is_null() {
        return Ok((run, None));
    }
    // SAFETY: the size is the first field and is always readable.
    let size = unsafe { ptr::addr_of!((*options).size).read() } as usize;
    let expected = size_of::<LinaRunOptions>();
    if size != expected {
        return Err(LinaError::option(format!(
            "LinaRunOptions.size is {size}, expected {expected}. Call lina_run_options_init"
        )));
    }
    // SAFETY: after the size check all fields are readable.
    let options = unsafe { &*options };
    if options.timeout_ms != 0 {
        run.limits.timeout = Some(Duration::from_millis(options.timeout_ms));
    }
    if options.max_memory_bytes != 0 {
        run.limits.max_memory_bytes = options.max_memory_bytes;
    }
    if !options.cancel.is_null() {
        // SAFETY: a non-null `cancel` is a live `LinaCancel`.
        let cancel = unsafe { &*options.cancel };
        #[cfg(not(target_os = "wasi"))]
        {
            run.cancel = Some(cancel.flag.clone());
        }
        #[cfg(target_os = "wasi")]
        {
            run.cancel = Some(Arc::new(wasm::HostCancellation(cancel.flag.clone())));
        }
    }
    Ok((run, Some(options)))
}

/// The run options of a run of `script`, whose host reads
/// `readUrl("classpath://…")` from the script's module roots.
///
/// # Safety
/// `options` is null or points to a `LinaRunOptions` whose `size` field
/// tells how many bytes are readable.
unsafe fn run_options(
    options: *const LinaRunOptions,
    script: &lina::Script,
) -> Result<lina::RunOptions, LinaError> {
    // SAFETY: forwarded from the caller.
    let (mut run, options) = unsafe { operation_options(options) }?;
    let mut host = host::CallbackHost::default();
    host.set_classpath_of(script);
    if let Some(options) = options {
        if options.flags & LINA_RUN_UNTRUSTED != 0 {
            host.restrict();
        }
        let limits = &mut run.limits;
        if options.max_call_depth != 0 {
            limits.max_call_depth = saturating_usize(options.max_call_depth);
        }
        if options.max_steps != 0 {
            limits.max_steps = options.max_steps;
        }
        if options.max_string_bytes != 0 {
            limits.max_string_bytes = saturating_usize(options.max_string_bytes);
        }
        if options.max_collection_len != 0 {
            limits.max_collection_len = saturating_usize(options.max_collection_len);
        }
        if options.max_output_bytes != 0 {
            limits.max_output_bytes = options.max_output_bytes;
        }
        if options.max_json_depth != 0 {
            limits.max_json_depth = saturating_usize(options.max_json_depth);
        }
        // SAFETY: `time_zone` follows the `LinaRunOptions` contract.
        if let Some(zone) = unsafe { optional_str(options.time_zone, "time_zone") }? {
            run.time_zone = time_zone(zone)?;
        }
        if options.flags & LINA_RUN_FIXED_CLOCK != 0 {
            let timestamp = jiff::Timestamp::from_millisecond(options.fixed_clock_ms)
                .map_err(|error| LinaError::option(format!("fixed_clock_ms: {error}")))?;
            run.now = Some(timestamp.to_zoned(run.time_zone.clone()));
        }
        if options.flags & LINA_RUN_RANDOM_SEED != 0 {
            run.random_seed = Some(options.random_seed);
        }
        host.set_log(options.log, options.log_user_data);
        // SAFETY: forwarded from the caller.
        let properties = unsafe {
            slice(
                options.properties,
                options.property_count,
                "LinaRunOptions.properties",
            )
        }?;
        for property in properties {
            // SAFETY: the fields follow the `LinaProperty` contract.
            let name = unsafe { required_str(property.name, "a property name") }?;
            // SAFETY: as above.
            let value = unsafe { required_str(property.value, "a property value") }?;
            host.set_property(name, value);
        }
        host.set_property_callback(options.property, options.property_user_data);
    }
    run.host = Arc::new(host);
    Ok(run)
}

fn saturating_usize(value: u64) -> usize {
    usize::try_from(value).unwrap_or(usize::MAX)
}

fn time_zone(name: &str) -> Result<lina_value::TimeZone, LinaError> {
    if name.eq_ignore_ascii_case("system") {
        return Ok(jiff::tz::TimeZone::try_system().unwrap_or(jiff::tz::TimeZone::UTC));
    }
    lina_value::temporal::parse_time_zone(name)
        .ok_or_else(|| LinaError::option(format!("unknown time zone `{name}`")))
}

/// Releases a script. Results of earlier runs stay valid.
///
/// # Safety
/// `script` is null or a live script that no other thread is using.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lina_script_free(script: *mut LinaScript) {
    // SAFETY: forwarded from the caller.
    unsafe { free(script) }
}

/// The output bytes; valid until the result is freed. Null if `result` is
/// null or the output is empty.
///
/// # Safety
/// `result` is null or a live result.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lina_result_bytes(result: *const LinaResult) -> *const u8 {
    guard(ptr::null(), || {
        // SAFETY: forwarded from the caller.
        match unsafe { result.as_ref() } {
            Some(result) if !result.bytes.is_empty() => result.bytes.as_ptr(),
            _ => ptr::null(),
        }
    })
}

/// The number of output bytes.
///
/// # Safety
/// `result` is null or a live result.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lina_result_len(result: *const LinaResult) -> usize {
    // SAFETY: forwarded from the caller.
    guard(0, || {
        unsafe { result.as_ref() }.map_or(0, |result| result.bytes.len())
    })
}

/// The media type of the output, such as `application/json`.
///
/// # Safety
/// `result` is null or a live result.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lina_result_media_type(result: *const LinaResult) -> *const c_char {
    guard(ptr::null(), || {
        // SAFETY: forwarded from the caller.
        unsafe { result.as_ref() }.map_or(ptr::null(), |result| result.media_type.as_ptr())
    })
}

/// Releases a result.
///
/// # Safety
/// `result` is null or a live result that no other thread is using.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lina_result_free(result: *mut LinaResult) {
    // SAFETY: forwarded from the caller.
    unsafe { free(result) }
}

/// Reads a string field of an error.
///
/// # Safety
/// `error` is null or a live error.
unsafe fn error_field(
    error: *const LinaError,
    field: impl FnOnce(&LinaError) -> *const c_char,
) -> *const c_char {
    guard(ptr::null(), || {
        // SAFETY: forwarded from the caller.
        unsafe { error.as_ref() }.map_or(ptr::null(), field)
    })
}

/// The stable error code, such as `LP001` or `LR010`.
///
/// # Safety
/// `error` is null or a live error. The string is owned by the error.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lina_error_code(error: *const LinaError) -> *const c_char {
    // SAFETY: forwarded from the caller.
    unsafe { error_field(error, |error| error.code.as_ptr()) }
}

/// The stage the error comes from: `syntax`, `compile`, `runtime`,
/// `format`, `io`, `argument` or `internal`.
///
/// # Safety
/// `error` is null or a live error. The string is owned by the error.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lina_error_kind(error: *const LinaError) -> *const c_char {
    // SAFETY: forwarded from the caller.
    unsafe { error_field(error, |error| error.kind.as_ptr()) }
}

/// The message, without location.
///
/// # Safety
/// `error` is null or a live error. The string is owned by the error.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lina_error_message(error: *const LinaError) -> *const c_char {
    // SAFETY: forwarded from the caller.
    unsafe { error_field(error, |error| error.message.as_ptr()) }
}

/// The module or script name the error refers to; empty if unknown.
///
/// # Safety
/// `error` is null or a live error. The string is owned by the error.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lina_error_module(error: *const LinaError) -> *const c_char {
    // SAFETY: forwarded from the caller.
    unsafe { error_field(error, |error| error.module.as_ptr()) }
}

/// A hint on how to fix the error, or null.
///
/// # Safety
/// `error` is null or a live error. The string is owned by the error.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lina_error_help(error: *const LinaError) -> *const c_char {
    // SAFETY: forwarded from the caller.
    unsafe {
        error_field(error, |error| {
            error
                .help
                .as_ref()
                .map_or(ptr::null(), |help| help.as_ptr())
        })
    }
}

/// Where in the input or output data the error happened, such as
/// `payload.items[2].price` or `output.rows[0]`, or null when unknown.
///
/// # Safety
/// `error` is null or a live error. The string is owned by the error.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lina_error_data_path(error: *const LinaError) -> *const c_char {
    // SAFETY: forwarded from the caller.
    unsafe {
        error_field(error, |error| {
            error
                .data_path
                .as_ref()
                .map_or(ptr::null(), |path| path.as_ptr())
        })
    }
}

/// The error rendered like a compiler diagnostic, with the source line and
/// a caret when the location is known.
///
/// # Safety
/// `error` is null or a live error. The string is owned by the error.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lina_error_rendered(error: *const LinaError) -> *const c_char {
    // SAFETY: forwarded from the caller.
    unsafe { error_field(error, |error| error.rendered.as_ptr()) }
}

/// The 1-based line of the error, or 0 if unknown.
///
/// # Safety
/// `error` is null or a live error.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lina_error_line(error: *const LinaError) -> u32 {
    // SAFETY: forwarded from the caller.
    guard(0, || {
        unsafe { error.as_ref() }.map_or(0, |error| error.line)
    })
}

/// The 1-based column (in characters) of the error, or 0 if unknown.
///
/// # Safety
/// `error` is null or a live error.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lina_error_column(error: *const LinaError) -> u32 {
    // SAFETY: forwarded from the caller.
    guard(0, || {
        unsafe { error.as_ref() }.map_or(0, |error| error.column)
    })
}

/// Releases an error.
///
/// # Safety
/// `error` is null or a live error that no other thread is using.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lina_error_free(error: *mut LinaError) {
    // SAFETY: forwarded from the caller.
    unsafe { free(error) }
}

/// Creates a cancellation token that is not raised.
#[unsafe(no_mangle)]
pub extern "C" fn lina_cancel_new() -> *mut LinaCancel {
    guard(ptr::null_mut(), || {
        into_raw(LinaCancel {
            flag: Arc::new(AtomicBool::new(false)),
        })
    })
}

/// Raises the token. Runs using it stop soon with the code `LR011`. Safe to
/// call from any thread, also while a run is in progress.
///
/// # Safety
/// `cancel` is null or a live token.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lina_cancel_cancel(cancel: *const LinaCancel) {
    guard((), || {
        // SAFETY: forwarded from the caller.
        if let Some(cancel) = unsafe { cancel.as_ref() } {
            cancel.flag.store(true, Ordering::Relaxed);
        }
    })
}

/// Lowers the token again, so it can be reused for new runs.
///
/// # Safety
/// `cancel` is null or a live token.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lina_cancel_reset(cancel: *const LinaCancel) {
    guard((), || {
        // SAFETY: forwarded from the caller.
        if let Some(cancel) = unsafe { cancel.as_ref() } {
            cancel.flag.store(false, Ordering::Relaxed);
        }
    })
}

/// 1 if the token is raised, else 0.
///
/// # Safety
/// `cancel` is null or a live token.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lina_cancel_is_cancelled(cancel: *const LinaCancel) -> i32 {
    guard(0, || {
        // SAFETY: forwarded from the caller.
        unsafe { cancel.as_ref() }
            .map_or(0, |cancel| i32::from(cancel.flag.load(Ordering::Relaxed)))
    })
}

/// Releases a token. Runs already started with it keep their own reference
/// and are unaffected.
///
/// # Safety
/// `cancel` is null or a live token that no call is currently using.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lina_cancel_free(cancel: *mut LinaCancel) {
    // SAFETY: forwarded from the caller.
    unsafe { free(cancel) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panics_become_li099_errors() {
        let mut error: *mut LinaError = ptr::null_mut();
        let value = ffi(&mut error, 7, || -> Result<i32, LinaError> {
            panic!("boom");
        });
        assert_eq!(value, 7);
        assert!(!error.is_null());
        // SAFETY: `ffi` stored a live error.
        let code = unsafe { CStr::from_ptr(lina_error_code(error)) };
        assert_eq!(code.to_str(), Ok(CODE_PANIC));
        // SAFETY: as above.
        let message = unsafe { CStr::from_ptr(lina_error_message(error)) };
        assert!(message.to_string_lossy().contains("boom"));
        // SAFETY: freed once.
        unsafe { lina_error_free(error) };
    }

    #[test]
    fn panics_in_accessors_return_the_default() {
        let value = guard(3usize, || panic!("accessor"));
        assert_eq!(value, 3);
    }

    #[test]
    fn interior_nuls_are_dropped() {
        assert_eq!(c_string("a\0b").to_bytes(), b"ab");
    }

    #[test]
    #[cfg(target_pointer_width = "64")]
    fn run_options_layout_is_stable() {
        assert_eq!(size_of::<LinaRunOptions>(), 152);
        assert_eq!(size_of::<LinaInput>(), 32);
        assert_eq!(size_of::<LinaProperty>(), 16);
    }
}
