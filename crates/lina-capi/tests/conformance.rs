//! The `eval` cases of the conformance suite (`tests/conformance/cli`)
//! through the C ABI, as a foreign host runs them: the engine's module
//! root is the suite's directory, the script is compiled from its text
//! with `lina_engine_compile`, and the inputs are byte buffers with media
//! types. Results are compared as `lina test` compares them: JSON without
//! the whitespace between tokens, text trimmed, errors by substring.

use std::ffi::{CStr, CString, c_char};
use std::fs;
use std::path::{Path, PathBuf};
use std::ptr;

use lina_capi::*;
use serde_json::Value as Json;

fn suite() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/conformance/cli")
}

fn text(pointer: *const c_char) -> String {
    // SAFETY: the library returns NUL-terminated strings owned by a live handle.
    unsafe { CStr::from_ptr(pointer) }
        .to_string_lossy()
        .into_owned()
}

/// JSON text without the whitespace between tokens.
fn compact(json: &str) -> String {
    let mut out = String::with_capacity(json.len());
    let (mut in_string, mut escaped) = (false, false);
    for ch in json.chars() {
        if in_string {
            out.push(ch);
            match ch {
                _ if escaped => escaped = false,
                '\\' => escaped = true,
                '"' => in_string = false,
                _ => {}
            }
        } else if ch == '"' {
            in_string = true;
            out.push(ch);
        } else if !ch.is_whitespace() {
            out.push(ch);
        }
    }
    out
}

/// An input of a case: its bytes and media type.
fn input(source: &Json, dir: &Path) -> (Vec<u8>, String) {
    if let Some(file) = source.get("file").and_then(Json::as_str) {
        let path = dir.join(file);
        let mime = path
            .extension()
            .and_then(|extension| extension.to_str())
            .and_then(lina::mime_for_extension)
            .unwrap_or("application/json");
        return (fs::read(&path).unwrap(), mime.to_owned());
    }
    let json = source.get("json").expect("a `file` or `json` input");
    (
        serde_json::to_vec(json).unwrap(),
        "application/json".to_owned(),
    )
}

/// Compiles and runs a case through the C functions: the output bytes, or
/// the error message.
fn run(
    engine: *mut LinaEngine,
    name: &str,
    source: &str,
    inputs: &[(String, Vec<u8>, String)],
) -> Result<Vec<u8>, String> {
    let name = CString::new(name).unwrap();
    let mut error = ptr::null_mut();
    // SAFETY: a live engine, a valid source buffer and name.
    let script = unsafe {
        lina_engine_compile(
            engine,
            source.as_ptr(),
            source.len(),
            name.as_ptr(),
            std::ptr::null(),
            &mut error,
        )
    };
    if script.is_null() {
        // SAFETY: a failed call sets a live error, freed once.
        let message = unsafe { text(lina_error_message(error)) };
        unsafe { lina_error_free(error) };
        return Err(message);
    }
    let names: Vec<CString> = inputs
        .iter()
        .map(|(name, _, _)| CString::new(name.as_str()).unwrap())
        .collect();
    let mimes: Vec<CString> = inputs
        .iter()
        .map(|(_, _, mime)| CString::new(mime.as_str()).unwrap())
        .collect();
    let c_inputs: Vec<LinaInput> = inputs
        .iter()
        .enumerate()
        .map(|(index, (_, bytes, _))| LinaInput {
            name: names[index].as_ptr(),
            bytes: bytes.as_ptr(),
            len: bytes.len(),
            mime: mimes[index].as_ptr(),
        })
        .collect();
    let mut error = ptr::null_mut();
    // SAFETY: a live script and `c_inputs.len()` valid inputs.
    let result = unsafe {
        lina_script_run(
            script,
            c_inputs.as_ptr(),
            c_inputs.len(),
            ptr::null(),
            &mut error,
        )
    };
    let outcome = if result.is_null() {
        // SAFETY: a failed call sets a live error, freed once.
        let message = unsafe { text(lina_error_message(error)) };
        unsafe { lina_error_free(error) };
        Err(message)
    } else {
        // SAFETY: a live result, freed once.
        let bytes = unsafe {
            let len = lina_result_len(result);
            let bytes = if len == 0 {
                Vec::new()
            } else {
                std::slice::from_raw_parts(lina_result_bytes(result), len).to_vec()
            };
            lina_result_free(result);
            bytes
        };
        Ok(bytes)
    };
    // SAFETY: compiled above, freed once.
    unsafe { lina_script_free(script) };
    outcome
}

#[test]
#[cfg_attr(miri, ignore = "the whole conformance suite takes hours under Miri")]
fn conformance_cases_pass_through_the_c_abi() {
    let dir = suite();
    let root = CString::new(dir.to_string_lossy().as_bytes()).unwrap();
    let roots = [root.as_ptr()];
    let mut error = ptr::null_mut();
    // SAFETY: one valid root; `error` is writable.
    let engine = unsafe { lina_engine_new(roots.as_ptr(), roots.len(), &mut error) };
    assert!(!engine.is_null());

    let mut cases: Vec<PathBuf> = fs::read_dir(&dir)
        .unwrap()
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| path.to_string_lossy().ends_with(".case.yaml"))
        .collect();
    cases.sort();
    let (mut ran, mut failures) = (0, Vec::new());
    for path in &cases {
        let case: Json = serde_saphyr::from_str(&fs::read_to_string(path).unwrap()).unwrap();
        if case["command"] != "eval" || case.get("known_gap").is_some() {
            continue;
        }
        let module = case["module"].as_str().unwrap();
        let source = fs::read_to_string(dir.join(module)).unwrap();
        let mut inputs = Vec::new();
        if let Some(payload) = case.get("payload").filter(|payload| !payload.is_null()) {
            let (bytes, mime) = input(payload, &dir);
            inputs.push(("payload".to_owned(), bytes, mime));
        }
        if let Some(named) = case.get("inputs").and_then(Json::as_object) {
            for (name, source) in named {
                let (bytes, mime) = input(source, &dir);
                inputs.push((name.clone(), bytes, mime));
            }
        }
        ran += 1;
        let outcome = run(engine, module, &source, &inputs);
        let expect = &case["expect"];
        let verdict = if let Some(wanted) = expect.get("error_contains").and_then(Json::as_str) {
            match &outcome {
                Err(message) if message.contains(wanted) => Ok(()),
                other => Err(format!("expected an error with {wanted:?}, got {other:?}")),
            }
        } else {
            match &outcome {
                Err(message) => Err(message.clone()),
                Ok(bytes) => {
                    let actual = String::from_utf8_lossy(bytes).into_owned();
                    if let Some(file) = expect.get("json").and_then(Json::as_str) {
                        let expected = fs::read_to_string(dir.join(file)).unwrap();
                        (compact(&actual) == compact(&expected))
                            .then_some(())
                            .ok_or_else(|| {
                                format!("expected {}, got {}", compact(&expected), compact(&actual))
                            })
                    } else if let Some(file) = expect.get("text").and_then(Json::as_str) {
                        let expected = fs::read_to_string(dir.join(file)).unwrap();
                        (actual.trim() == expected.trim())
                            .then_some(())
                            .ok_or_else(|| {
                                format!("expected {:?}, got {:?}", expected.trim(), actual.trim())
                            })
                    } else {
                        Ok(())
                    }
                }
            }
        };
        if let Err(why) = verdict {
            failures.push(format!(
                "{}: {why}",
                path.file_name().unwrap().to_string_lossy()
            ));
        }
    }
    // SAFETY: created above, freed once.
    unsafe { lina_engine_free(engine) };
    assert!(ran > 140, "only {ran} eval cases found");
    assert!(
        failures.is_empty(),
        "{} of {ran} cases fail through the C ABI:\n{}",
        failures.len(),
        failures.join("\n")
    );
}
