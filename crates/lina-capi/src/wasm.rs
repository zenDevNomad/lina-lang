//! The WebAssembly (WASI preview 1) build of the C ABI, for hosts that run
//! Lina in a WebAssembly runtime instead of loading a native library, such
//! as the Chicory backend of `lina-java`.
//!
//! `cargo build -p lina-capi --target wasm32-wasip1 --release` produces
//! `lina_capi.wasm`. It exports every `lina_*` function of `lina.h`, with
//! 32-bit pointers and `size_t`, and the helpers below. The callbacks of
//! `LinaRunOptions` and `LinaReader` are WebAssembly table indices; the
//! functions below return the indices of the host functions the module
//! imports from `lina_host`, so a host implements those five callbacks
//! and passes their indices where `lina.h` expects function pointers. The
//! `user_data` arguments are opaque to Lina and come back unchanged, so a
//! host can use them as its own identifiers.
//!
//! For a run with a cancellation token the module also calls
//! `lina_host.cancelled` on its own thread to poll the host.
//! The module imports nothing else but WASI (`clock_time_get` for `now()`
//! and timeouts, `random_get` for `random` and `uuid`, `fd_write` for
//! panic messages). It reads no files: create engines with
//! [`lina_wasm_engine_new`], which takes the files under the module roots
//! in memory.
//!
//! A panic aborts the instance (`wasm32-wasip1` has no unwinding), so a
//! host must discard an instance whose call trapped.

use std::ffi::{c_char, c_void};
use std::ptr;

use crate::{LinaEngine, LinaError, LinaInput, ffi, into_raw, slice};

#[link(wasm_import_module = "lina_host")]
unsafe extern "C" {
    /// Whether the host cancelled the active run.
    fn cancelled() -> i32;
    /// A `LinaLogFn`.
    fn log(level: i32, prefix: *const c_char, text: *const c_char, user: *mut c_void);
    /// A `LinaPropertyFn`: the host writes the value into memory it
    /// allocates with [`lina_wasm_alloc`] and frees after the run.
    fn property(user: *mut c_void, name: *const c_char) -> *const c_char;
    /// A `LinaReadFn`.
    fn read(user: *mut c_void, buffer: *mut u8, capacity: usize) -> isize;
    /// A `LinaWriteFn`.
    fn write(user: *mut c_void, bytes: *const u8, len: usize) -> i32;
    /// A `LinaModuleFn`: the host writes the source into memory it
    /// allocates with [`lina_wasm_alloc`] and frees after the compilation.
    fn module(user: *mut c_void, path: *const c_char, kind: *mut i32) -> *const c_char;
}

/// The alignment of [`lina_wasm_alloc`] buffers, enough for every ABI
/// struct.
const ALIGN: usize = 8;

/// Allocates `len` bytes (at least 1) aligned to 8, or returns null.
#[unsafe(no_mangle)]
pub extern "C" fn lina_wasm_alloc(len: usize) -> *mut u8 {
    match std::alloc::Layout::from_size_align(len.max(1), ALIGN) {
        // SAFETY: the layout has a non-zero size.
        Ok(layout) => unsafe { std::alloc::alloc(layout) },
        Err(_) => ptr::null_mut(),
    }
}

/// Frees a buffer from [`lina_wasm_alloc`].
///
/// # Safety
/// `pointer` is null or came from `lina_wasm_alloc(len)` and is freed once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lina_wasm_free(pointer: *mut u8, len: usize) {
    if pointer.is_null() {
        return;
    }
    if let Ok(layout) = std::alloc::Layout::from_size_align(len.max(1), ALIGN) {
        // SAFETY: allocated by `lina_wasm_alloc` with this layout.
        unsafe { std::alloc::dealloc(pointer, layout) }
    }
}

/// The table index of the imported `lina_host.log`, for
/// `LinaRunOptions.log`.
#[unsafe(no_mangle)]
pub extern "C" fn lina_wasm_log_fn() -> usize {
    log as unsafe extern "C" fn(i32, *const c_char, *const c_char, *mut c_void) as usize
}

/// The table index of the imported `lina_host.property`, for
/// `LinaRunOptions.property`.
#[unsafe(no_mangle)]
pub extern "C" fn lina_wasm_property_fn() -> usize {
    property as unsafe extern "C" fn(*mut c_void, *const c_char) -> *const c_char as usize
}

/// The table index of the imported `lina_host.read`, for
/// `LinaReader.read`.
#[unsafe(no_mangle)]
pub extern "C" fn lina_wasm_read_fn() -> usize {
    read as unsafe extern "C" fn(*mut c_void, *mut u8, usize) -> isize as usize
}

/// The table index of the imported `lina_host.write`, the write callback
/// of `lina_script_run_stream`.
#[unsafe(no_mangle)]
pub extern "C" fn lina_wasm_write_fn() -> usize {
    write as unsafe extern "C" fn(*mut c_void, *const u8, usize) -> i32 as usize
}

/// The table index of the imported `lina_host.module`, for
/// `lina_engine_add_module_resolver`.
#[unsafe(no_mangle)]
pub extern "C" fn lina_wasm_module_fn() -> usize {
    module as unsafe extern "C" fn(*mut c_void, *const c_char, *mut i32) -> *const c_char as usize
}

/// Poll the host on the instance thread. Other threads cannot safely
/// mutate a byte in the guest's unshared, growable linear memory.
#[derive(Debug)]
pub(crate) struct HostCancellation(pub std::sync::Arc<std::sync::atomic::AtomicBool>);

impl lina::Cancellation for HostCancellation {
    fn is_cancelled(&self) -> bool {
        // SAFETY: the host function takes no arguments and returns a flag.
        self.0.is_cancelled() || unsafe { cancelled() != 0 }
    }
}

/// Creates an engine whose module roots are in memory: each `LinaInput` is
/// one file under them, `name` its path and `bytes` its content; `mime` is
/// ignored. Every file is on the classpath of the engine's scripts
/// (`readUrl("classpath://data/rates.json")` reads `data/rates.json`), and
/// a `.lina` file is also a module (`lib/Fees.lina` for `lib::Fees`),
/// whose source must be UTF-8.
///
/// # Safety
/// `modules` is null only if `count` is 0, and points to `count` inputs
/// whose strings and bytes are valid for the call. `error` is null or
/// writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lina_wasm_engine_new(
    modules: *const LinaInput,
    count: usize,
    error: *mut *mut LinaError,
) -> *mut LinaEngine {
    ffi(error, ptr::null_mut(), || {
        // SAFETY: forwarded from the caller.
        let modules = unsafe { slice(modules, count, "modules") }?;
        let mut files = Vec::with_capacity(modules.len());
        for module in modules {
            // SAFETY: the name is NUL-terminated (caller contract).
            let path = unsafe { crate::required_str(module.name, "a file path") }?;
            // SAFETY: `bytes` points to `len` readable bytes.
            let bytes = unsafe { slice(module.bytes, module.len, "a file's content") }?;
            if path.ends_with(".lina") {
                std::str::from_utf8(bytes).map_err(|_| {
                    LinaError::argument(format!("the module {path} is not valid UTF-8"))
                })?;
            }
            files.push((path.to_owned(), bytes.to_vec()));
        }
        let engine = lina::Engine::with_modules(files);
        Ok(into_raw(LinaEngine { engine }))
    })
}
