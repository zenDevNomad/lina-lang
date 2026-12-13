#![no_main]

//! Parses input as Lina and compiles it, which runs the static
//! type checker. Any panic or stack overflow is a bug.

use libfuzzer_sys::fuzz_target;
use lina_runtime::{CompileOptions, NoModules, compile};

fuzz_target!(|data: &[u8]| {
    let Ok(source) = std::str::from_utf8(data) else {
        return;
    };
    let parsed = lina_lower::parse(source);
    if parsed.errors.is_empty() {
        let _ = compile(&parsed.module, &NoModules, &CompileOptions::default());
    }
});
