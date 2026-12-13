//! Every handle the C ABI hands out is counted until it is freed, also
//! errors stored by failed calls. One test alone in its binary, so no other
//! test's handles are counted with it.

use std::ptr;

use lina_capi::*;

#[test]
fn live_handle_counts_return_to_zero() {
    assert_eq!(live_handles(), LiveHandles::default());
    let mut error = ptr::null_mut();
    // SAFETY: valid arguments; every handle is freed once below.
    unsafe {
        let engine = lina_engine_new(ptr::null(), 0, &mut error);
        let source = "%lina 0.1\n---\npayload";
        let script = lina_engine_compile(
            engine,
            source.as_ptr(),
            source.len(),
            ptr::null(),
            std::ptr::null(),
            &mut error,
        );
        let input = LinaInput {
            name: c"payload".as_ptr(),
            bytes: b"1".as_ptr(),
            len: 1,
            mime: c"application/json".as_ptr(),
        };
        let result = lina_script_run(script, &input, 1, ptr::null(), &mut error);
        let cancel = lina_cancel_new();
        assert!(error.is_null());
        let failed = lina_script_run(ptr::null(), ptr::null(), 0, ptr::null(), &mut error);
        assert!(failed.is_null() && !error.is_null());
        // A failure whose error is not asked for leaves no handle behind.
        assert!(
            lina_script_run(ptr::null(), ptr::null(), 0, ptr::null(), ptr::null_mut()).is_null()
        );
        assert_eq!(
            live_handles(),
            LiveHandles {
                engines: 1,
                scripts: 1,
                results: 1,
                errors: 1,
                cancels: 1,
            }
        );
        lina_error_free(error);
        lina_cancel_free(cancel);
        lina_result_free(result);
        lina_script_free(script);
        lina_engine_free(engine);
    }
    assert_eq!(live_handles(), LiveHandles::default());
}
