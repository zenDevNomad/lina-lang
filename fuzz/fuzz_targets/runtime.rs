#![no_main]

//! Compiles and runs Lina scripts on the new runtime under strict
//! limits. Any panic, stack overflow or limit-free blow-up is a bug.

use std::collections::HashMap;
use std::time::Duration;

use libfuzzer_sys::fuzz_target;
use lina_runtime::{CompileOptions, Limits, NoModules, RunOptions, compile, run};

fuzz_target!(|data: &[u8]| {
    let Ok(source) = std::str::from_utf8(data) else {
        return;
    };
    let parsed = lina_lower::parse(source);
    if !parsed.errors.is_empty() {
        return;
    }
    let Ok(program) = compile(&parsed.module, &NoModules, &CompileOptions::default()) else {
        return;
    };
    let options = RunOptions {
        limits: Limits {
            max_call_depth: 200,
            max_steps: 100_000,
            max_string_bytes: 1 << 20,
            max_collection_len: 100_000,
            timeout: Some(Duration::from_secs(1)),
            ..Limits::default()
        },
        random_seed: Some(1),
        ..RunOptions::default()
    };
    let _ = run(&program, &HashMap::new(), &options);
});
