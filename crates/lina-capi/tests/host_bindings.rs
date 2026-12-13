//! Host bindings through the C ABI: native values in and out, properties
//! for `prop()`, and inputs given as native values.

use std::ffi::{CStr, CString, c_char, c_void};
use std::ptr;

use lina::native::{decode, encode};
use lina::{Key, Number, Object, Value};
use lina_capi::*;

fn text(pointer: *const c_char) -> String {
    assert!(!pointer.is_null());
    // SAFETY: the library returns NUL-terminated strings owned by a live handle.
    unsafe { CStr::from_ptr(pointer) }
        .to_string_lossy()
        .into_owned()
}

#[derive(Debug)]
struct Failure {
    code: String,
    message: String,
}

fn failure(error: *mut LinaError) -> Failure {
    assert!(!error.is_null());
    // SAFETY: a live error, freed once.
    unsafe {
        let failure = Failure {
            code: text(lina_error_code(error)),
            message: text(lina_error_message(error)),
        };
        lina_error_free(error);
        failure
    }
}

struct Engine(*mut LinaEngine);

impl Engine {
    fn new() -> Engine {
        let mut error = ptr::null_mut();
        // SAFETY: no roots; `error` is writable.
        let engine = unsafe { lina_engine_new(ptr::null(), 0, &mut error) };
        assert!(error.is_null() && !engine.is_null());
        Engine(engine)
    }

    fn compile(&self, source: &str) -> Script {
        let mut error = ptr::null_mut();
        // SAFETY: a live engine and a valid source buffer.
        let script = unsafe {
            lina_engine_compile(
                self.0,
                source.as_ptr(),
                source.len(),
                ptr::null(),
                std::ptr::null(),
                &mut error,
            )
        };
        assert!(!script.is_null(), "{:?}", failure(error));
        Script(script)
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        // SAFETY: freed once.
        unsafe { lina_engine_free(self.0) };
    }
}

struct Script(*mut LinaScript);

impl Drop for Script {
    fn drop(&mut self) {
        // SAFETY: freed once.
        unsafe { lina_script_free(self.0) };
    }
}

/// An input: a name, bytes and a media type.
struct Input(CString, Vec<u8>, CString);

fn native(name: &str, value: &Value) -> Input {
    Input(
        CString::new(name).unwrap(),
        encode(value).unwrap(),
        CString::new(LINA_VALUE_MEDIA_TYPE).unwrap(),
    )
}

fn json(name: &str, text: &str) -> Input {
    Input(
        CString::new(name).unwrap(),
        text.as_bytes().to_vec(),
        c"application/json".to_owned(),
    )
}

type RunFn = unsafe extern "C" fn(
    *const LinaScript,
    *const LinaInput,
    usize,
    *const LinaRunOptions,
    *mut *mut LinaError,
) -> *mut LinaResult;

fn call(
    run: RunFn,
    script: &Script,
    inputs: &[Input],
    options: Option<&LinaRunOptions>,
) -> Result<(Vec<u8>, String), Failure> {
    let raw: Vec<LinaInput> = inputs
        .iter()
        .map(|Input(name, bytes, mime)| LinaInput {
            name: name.as_ptr(),
            bytes: bytes.as_ptr(),
            len: bytes.len(),
            mime: mime.as_ptr(),
        })
        .collect();
    let mut error = ptr::null_mut();
    // SAFETY: a live script, valid inputs and options.
    let result = unsafe {
        run(
            script.0,
            raw.as_ptr(),
            raw.len(),
            options.map_or(ptr::null(), |options| options as *const _),
            &mut error,
        )
    };
    if result.is_null() {
        return Err(failure(error));
    }
    // SAFETY: a live result, freed once.
    unsafe {
        let len = lina_result_len(result);
        let bytes = if len == 0 {
            Vec::new()
        } else {
            std::slice::from_raw_parts(lina_result_bytes(result), len).to_vec()
        };
        let mime = text(lina_result_media_type(result));
        lina_result_free(result);
        Ok((bytes, mime))
    }
}

fn run(
    script: &Script,
    inputs: &[Input],
    options: Option<&LinaRunOptions>,
) -> Result<String, Failure> {
    call(lina_script_run, script, inputs, options)
        .map(|(bytes, _)| String::from_utf8(bytes).unwrap())
}

fn run_value(script: &Script, inputs: &[Input]) -> Result<Value, Failure> {
    let (bytes, mime) = call(lina_script_run_value, script, inputs, None)?;
    assert_eq!(mime, LINA_VALUE_MEDIA_TYPE);
    Ok(decode(&bytes).unwrap())
}

fn options() -> LinaRunOptions {
    let mut options = std::mem::MaybeUninit::<LinaRunOptions>::uninit();
    // SAFETY: `init` writes every field.
    unsafe {
        lina_run_options_init(options.as_mut_ptr());
        options.assume_init()
    }
}

fn object(entries: Vec<(&str, Value)>) -> Value {
    Value::Object(Object::from_entries(
        entries
            .into_iter()
            .map(|(key, value)| (Key::new(key), value))
            .collect(),
    ))
}

fn int(value: i64) -> Value {
    Value::Number(Number::from_i64(value))
}

#[test]
fn native_inputs_are_values() {
    let engine = Engine::new();
    let script = engine.compile(
        "%lina 0.1\noutput application/json indent=false\n---\n\
         { id: payload.id, kind: typeOf(payload.when) as String, bytes: sizeOf(payload.raw), \
           next: payload.when + |P1D|, attr: attributes.headers.trace, total: vars.qty * 2 }",
    );
    let when = Value::Date(lina_value::Date::new(2026, 10, 20).unwrap());
    let payload = object(vec![
        ("id", int(7)),
        ("when", when),
        ("raw", Value::binary(vec![1u8, 2, 3])),
    ]);
    let attributes = object(vec![(
        "headers",
        object(vec![("trace", Value::string("abc"))]),
    )]);
    let output = run(
        &script,
        &[
            native("payload", &payload),
            native("attributes", &attributes),
            json("vars", r#"{"qty": 21}"#),
        ],
        None,
    )
    .unwrap();
    assert_eq!(
        output,
        r#"{"id":7,"kind":"Date","bytes":3,"next":"2026-10-21","attr":"abc","total":42}"#
    );
}

#[test]
fn a_declared_input_format_does_not_apply_to_native_values() {
    let engine = Engine::new();
    let script = engine.compile(
        "%lina 0.1\ninput payload application/xml\noutput application/json\n---\npayload.a",
    );
    let output = run(
        &script,
        &[native("payload", &object(vec![("a", Value::Bool(true))]))],
        None,
    )
    .unwrap();
    assert_eq!(output.trim(), "true");
}

#[test]
fn java_output_returns_a_native_value() {
    let engine = Engine::new();
    let script = engine.compile(
        "%lina 0.1\noutput application/java\n---\n\
         { n: 1, d: 1.50, f: 0.1 as Number { class: \"java.lang.Double\" }, s: \"x\", l: [true, null], \
           t: |2026-10-20T10:15:00+02:00|, b: \"hi\" as Binary }",
    );
    // SAFETY: a live script.
    assert_eq!(
        text(unsafe { lina_script_output_media_type(script.0) }),
        "application/java"
    );
    let (bytes, mime) = call(lina_script_run, &script, &[], None).unwrap();
    assert_eq!(mime, LINA_VALUE_MEDIA_TYPE);
    let value = decode(&bytes).unwrap();
    let fields = value.as_object().unwrap();
    assert_eq!(fields.get("n"), Some(&int(1)));
    assert_eq!(
        fields
            .get("d")
            .and_then(Value::as_number)
            .map(|number| number.to_decimal().to_string()),
        Some("1.50".to_owned())
    );
    assert_eq!(fields.get("s").and_then(Value::as_str), Some("x"));
    assert!(matches!(fields.get("t"), Some(Value::DateTime(_))));
    assert!(matches!(fields.get("b"), Some(Value::Binary(_))));
}

#[test]
fn run_value_ignores_the_output_directive() {
    let engine = Engine::new();
    let script = engine.compile("%lina 0.1\noutput application/json\n---\n{ a: [1, 2] }");
    let value = run_value(&script, &[]).unwrap();
    assert_eq!(
        value,
        object(vec![("a", Value::array(vec![int(1), int(2)]))])
    );
}

#[test]
fn functions_have_no_native_form() {
    let engine = Engine::new();
    let script = engine.compile("%lina 0.1\n---\n(x) -> x");
    let error = run_value(&script, &[]).unwrap_err();
    assert_eq!(error.code, "LR007", "{error:?}");
    assert!(error.message.contains("native value"), "{error:?}");
}

#[test]
fn damaged_native_inputs_are_format_errors() {
    let engine = Engine::new();
    let script = engine.compile("%lina 0.1\n---\npayload");
    let input = Input(
        c"payload".to_owned(),
        vec![99],
        CString::new(LINA_VALUE_MEDIA_TYPE).unwrap(),
    );
    let error = run(&script, &[input], None).unwrap_err();
    assert_eq!(error.code, "LR007", "{error:?}");
    assert!(error.message.contains("`payload`"), "{error:?}");
}

#[test]
fn an_object_input_is_a_native_value() {
    let engine = Engine::new();
    let script = engine.compile(
        "%lina 0.1\noutput application/json indent=false\n---\n\
         { message: error.description, kind: error.errorType.namespace ++ \":\" ++ error.errorType.identifier }",
    );
    let error = object(vec![
        ("description", Value::string("boom")),
        (
            "errorType",
            object(vec![
                ("namespace", Value::string("HTTP")),
                ("identifier", Value::string("NOT_FOUND")),
            ]),
        ),
    ]);
    let output = run(&script, &[native("error", &error)], None).unwrap();
    assert_eq!(output, r#"{"message":"boom","kind":"HTTP:NOT_FOUND"}"#);
}

unsafe extern "C" fn lookup(user: *mut c_void, name: *const c_char) -> *const c_char {
    // SAFETY: the test passes a `CString` as the user data.
    let known = unsafe { &*(user as *const CString) };
    // SAFETY: Lina passes a NUL-terminated name.
    let name = unsafe { CStr::from_ptr(name) };
    if name.to_bytes() == b"db.url" {
        known.as_ptr()
    } else {
        ptr::null()
    }
}

#[test]
fn properties_answer_prop() {
    let engine = Engine::new();
    let script = engine.compile(
        "%lina 0.1\noutput application/json indent=false\n---\n\
         [lina::Runtime::prop('host'), lina::Runtime::prop('db.url'), lina::Runtime::prop('missing'), lina::Runtime::props()]",
    );
    let names = [c"host".to_owned(), c"port".to_owned()];
    let values = [c"example.org".to_owned(), c"8080".to_owned()];
    let properties: Vec<LinaProperty> = names
        .iter()
        .zip(&values)
        .map(|(name, value)| LinaProperty {
            name: name.as_ptr(),
            value: value.as_ptr(),
        })
        .collect();
    let url = c"jdbc:h2:mem".to_owned();
    let mut options = options();
    options.properties = properties.as_ptr();
    options.property_count = properties.len();
    options.property = Some(lookup);
    options.property_user_data = &url as *const CString as *mut c_void;
    let output = run(&script, &[], Some(&options)).unwrap();
    assert_eq!(
        output,
        r#"["example.org","jdbc:h2:mem",null,{"host":"example.org","port":"8080"}]"#
    );
}

/// A script that `eval` starts has the capabilities of its caller: the
/// property callback answers it too.
#[test]
fn scripts_that_eval_starts_ask_the_property_callback() {
    let engine = Engine::new();
    let script = engine.compile(
        "%lina 0.1\noutput application/json indent=false\nimport Runtime from \"lina::Runtime\"\n---\n\
         Runtime.eval(\"main.lina\", {\"main.lina\": \"%lina 0.1\\n---\\n[lina::Runtime::prop('host'), lina::Runtime::prop('db.url')]\"}).result.value",
    );
    let name = c"host".to_owned();
    let value = c"example.org".to_owned();
    let property = LinaProperty {
        name: name.as_ptr(),
        value: value.as_ptr(),
    };
    let url = c"jdbc:h2:mem".to_owned();
    let mut options = options();
    options.properties = &property;
    options.property_count = 1;
    options.property = Some(lookup);
    options.property_user_data = &url as *const CString as *mut c_void;
    let output = run(&script, &[], Some(&options)).unwrap();
    assert_eq!(output, r#"["example.org","jdbc:h2:mem"]"#);
}

#[test]
fn invalid_layout_is_rejected_before_reading_any_pointers() {
    let engine = Engine::new();
    let script = engine.compile("%lina 0.1\noutput application/json\n---\n1 + 1");
    let mut options = options();
    // A size ending at the property fields is invalid. No pointers in
    // that struct may be followed.
    options.size = std::mem::offset_of!(LinaRunOptions, properties) as u32;
    options.properties = ptr::dangling::<LinaProperty>();
    options.property_count = 5;
    assert_eq!(run(&script, &[], Some(&options)).unwrap_err().code, "LI091");
    options.size = 8;
    assert_eq!(run(&script, &[], Some(&options)).unwrap_err().code, "LI091");
}

unsafe extern "C" fn collect(user: *mut c_void, bytes: *const u8, len: usize) -> i32 {
    // SAFETY: the test passes a `Vec<u8>` as the user data, and `bytes`
    // holds `len` bytes.
    unsafe { (*(user as *mut Vec<u8>)).extend_from_slice(std::slice::from_raw_parts(bytes, len)) };
    0
}

#[test]
fn streamed_runs_write_java_output_as_a_native_value() {
    let engine = Engine::new();
    let script = engine.compile("%lina 0.1\noutput application/java\n---\npayload map ($ * 2)");
    let payload = native("payload", &Value::array(vec![int(1), int(2)]));
    let input = LinaInput {
        name: payload.0.as_ptr(),
        bytes: payload.1.as_ptr(),
        len: payload.1.len(),
        mime: payload.2.as_ptr(),
    };
    let mut out = Vec::<u8>::new();
    let mut error = ptr::null_mut();
    // SAFETY: a live script, one valid input, a write callback over `out`.
    let route = unsafe {
        lina_script_run_stream(
            script.0,
            &input,
            1,
            ptr::null(),
            0,
            Some(collect),
            &mut out as *mut Vec<u8> as *mut c_void,
            ptr::null(),
            &mut error,
        )
    };
    assert_eq!(
        route,
        LINA_RUN_MATERIALIZED,
        "{:?}",
        (!error.is_null()).then(|| failure(error))
    );
    assert_eq!(decode(&out).unwrap(), Value::array(vec![int(2), int(4)]));
}
