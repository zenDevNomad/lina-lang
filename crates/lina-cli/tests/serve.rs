//! `lina serve`: drives the built binary over length-prefixed JSON-RPC, as
//! documented in `docs/serve.md`.

use std::io::{Read, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use serde_json::{Value, json};

fn spawn(args: &[&str]) -> Child {
    worker(args).spawn().unwrap()
}

fn worker(args: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_lina"));
    command
        .arg("serve")
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

fn send(stdin: &mut impl Write, body: &[u8]) {
    stdin
        .write_all(&u32::try_from(body.len()).unwrap().to_be_bytes())
        .unwrap();
    stdin.write_all(body).unwrap();
    stdin.flush().unwrap();
}

fn receive(stdout: &mut impl Read) -> Value {
    let mut header = [0u8; 4];
    stdout.read_exact(&mut header).unwrap();
    let mut body = vec![0u8; u32::from_be_bytes(header) as usize];
    stdout.read_exact(&mut body).unwrap();
    serde_json::from_slice(&body).unwrap()
}

struct Client {
    child: Child,
    stdin: ChildStdin,
    stdout: ChildStdout,
    next_id: u64,
}

impl Client {
    fn start(args: &[&str]) -> Client {
        Self::from_child(spawn(args))
    }

    fn from_child(mut child: Child) -> Self {
        let stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        Client {
            child,
            stdin,
            stdout,
            next_id: 1,
        }
    }

    fn call(&mut self, method: &str, params: Value) -> Value {
        let id = self.next_id;
        self.next_id += 1;
        let request = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        send(&mut self.stdin, request.to_string().as_bytes());
        let response = receive(&mut self.stdout);
        assert_eq!(response["id"], id, "{response}");
        assert_eq!(response["jsonrpc"], "2.0");
        response
    }

    fn compile(&mut self, source: &str) -> Value {
        let response = self.call("compile", json!({"source": source}));
        response["result"]["handle"].clone()
    }

    fn exit_code(mut self) -> i32 {
        drop(self.stdin);
        self.child.wait().unwrap().code().unwrap()
    }
}

fn input(name: &str, data: &str, mime: &str) -> Value {
    json!({"name": name, "data": BASE64.encode(data), "mime": mime})
}

fn output(response: &Value) -> String {
    let encoded = response["result"]["output"]
        .as_str()
        .unwrap_or_else(|| panic!("no output: {response}"));
    String::from_utf8(BASE64.decode(encoded).unwrap()).unwrap()
}

#[test]
fn compiles_and_runs_many_times() {
    let mut client = Client::start(&[]);
    let compiled = client.call(
        "compile",
        json!({"source": "%lina 0.1\ninput payload application/json\noutput application/xml\n---\n{total: payload.a + payload.b}",
               "name": "sum.lina"}),
    );
    let result = &compiled["result"];
    assert_eq!(result["output"]["mime"], "application/xml");
    assert_eq!(
        result["inputs"],
        json!([{"name": "payload", "mime": "application/json"}])
    );
    let handle = result["handle"].clone();
    for (a, b) in [(1, 2), (40, 2)] {
        let ran = client.call(
            "run",
            json!({"handle": handle, "inputs": [input("payload", &format!("{{\"a\": {a}, \"b\": {b}}}"), "application/json")]}),
        );
        assert_eq!(ran["result"]["mime"], "application/xml");
        assert!(
            output(&ran).contains(&format!("<total>{}</total>", a + b)),
            "{ran}"
        );
        assert_eq!(ran["result"]["logs"], json!([]));
    }
    let undeclared = client.compile("payload");
    assert!(!undeclared.is_null());
    let ran = client.call(
        "run",
        json!({"handle": undeclared, "inputs": [input("payload", "a,b\n1,2\n", "application/csv")]}),
    );
    assert_eq!(ran["result"]["mime"], "application/json");
    let value: Value = serde_json::from_str(&output(&ran)).unwrap();
    assert_eq!(value, json!([{"a": "1", "b": "2"}]));

    let version = client.call("version", Value::Null);
    assert_eq!(version["result"]["protocol"], 1);
    assert!(version["result"]["lina"].is_string());

    let released = client.call("release", json!({"handle": handle}));
    assert_eq!(released["result"], json!({"released": true}));
    let gone = client.call("run", json!({"handle": handle}));
    assert_eq!(gone["error"]["code"], -32602);
    assert_eq!(gone["error"]["data"]["code"], "LI092");

    let shutdown = client.call("shutdown", Value::Null);
    assert!(shutdown.get("result").is_some());
    let status = client.child.wait().unwrap();
    assert_eq!(status.code(), Some(0));
}

#[test]
fn collects_logs_and_applies_options() {
    let mut client = Client::start(&[]);
    let handle = client.compile(
        "%lina 0.1\noutput application/json\n---\n{now: now() as String, k: lina::Runtime::prop(\"k\"), x: log(\"seen\", 1)}",
    );
    let ran = client.call(
        "run",
        json!({"handle": handle, "options": {
            "time_zone": "UTC",
            "fixed_clock_ms": 0,
            "random_seed": 7,
            "timeout_ms": 10000,
            "properties": {"k": "v"},
        }}),
    );
    let value: Value = serde_json::from_str(&output(&ran)).unwrap();
    assert_eq!(value["now"], "1970-01-01T00:00:00Z");
    assert_eq!(value["k"], "v");
    assert_eq!(value["x"], 1);
    assert_eq!(
        ran["result"]["logs"],
        json!([{"level": "info", "prefix": "seen", "text": "1"}])
    );

    let bad_zone = client.call(
        "run",
        json!({"handle": handle, "options": {"time_zone": "Nowhere/Land"}}),
    );
    assert_eq!(bad_zone["error"]["code"], -32602);
    assert_eq!(bad_zone["error"]["data"]["code"], "LI091");
    let typo = client.call("run", json!({"handle": handle, "options": {"timeout": 1}}));
    assert_eq!(typo["error"]["code"], -32602);

    let deep =
        client.compile("%lina 0.1\nvar f = (n) -> if (n == 0) 0 else 1 + f(n - 1)\n---\nf(1000)");
    let limited = client.call(
        "run",
        json!({"handle": deep, "options": {"max_call_depth": 10}}),
    );
    assert_eq!(limited["error"]["code"], 1);
    assert_eq!(limited["error"]["data"]["kind"], "runtime");
    assert_eq!(client.exit_code(), 0);
}

#[test]
fn reports_script_and_protocol_errors() {
    let mut client = Client::start(&[]);
    let syntax = client.call("compile", json!({"source": "%lina 0.1\n---\n{a: }"}));
    let error = &syntax["error"];
    assert_eq!(error["code"], 1);
    assert_eq!(error["data"]["code"], "LP001");
    assert_eq!(error["data"]["kind"], "syntax");
    assert_eq!(error["data"]["line"], 3);
    assert!(
        error["data"]["rendered"]
            .as_str()
            .unwrap()
            .contains("LP001")
    );

    let handle = client.compile("%lina 0.1\n---\npayload.a + 1");
    let runtime = client.call(
        "run",
        json!({"handle": handle, "inputs": [input("payload", "{\"a\": \"x\"}", "application/json")]}),
    );
    assert_eq!(runtime["error"]["code"], 1);
    assert_eq!(runtime["error"]["data"]["kind"], "runtime");
    assert!(
        runtime["error"]["data"]["code"]
            .as_str()
            .unwrap()
            .starts_with("LR"),
        "{runtime}"
    );
    let unreadable = client.call(
        "run",
        json!({"handle": handle, "inputs": [input("payload", "{", "application/json")]}),
    );
    assert_eq!(unreadable["error"]["code"], 1);
    assert_eq!(unreadable["error"]["data"]["kind"], "format");
    assert_eq!(
        unreadable["error"]["data"]["module"],
        Value::Null,
        "{unreadable}"
    );
    assert_eq!(syntax["error"]["data"]["module"], "main", "{syntax}");
    let not_base64 = client.call(
        "run",
        json!({"handle": handle, "inputs": [{"name": "payload", "data": "!!", "mime": "application/json"}]}),
    );
    assert_eq!(not_base64["error"]["code"], -32602);

    let unknown = client.call("frobnicate", Value::Null);
    assert_eq!(unknown["error"]["code"], -32601);
    let missing = client.call("release", json!({"handle": "h999"}));
    assert_eq!(missing["error"]["code"], -32602);
    let no_source = client.call("compile", json!({}));
    assert_eq!(no_source["error"]["code"], -32602);

    send(&mut client.stdin, b"{not json");
    let parse = receive(&mut client.stdout);
    assert_eq!(parse["error"]["code"], -32700);
    assert_eq!(parse["id"], Value::Null);
    send(&mut client.stdin, b"{\"id\": 5}");
    let invalid = receive(&mut client.stdout);
    assert_eq!(invalid["error"]["code"], -32600);
    assert_eq!(invalid["id"], 5);

    // The worker still serves after all of these.
    let version = client.call("version", Value::Null);
    assert_eq!(version["result"]["protocol"], 1);
    assert_eq!(client.exit_code(), 0);
}

#[test]
fn eof_exits_cleanly() {
    let client = Client::start(&[]);
    assert_eq!(client.exit_code(), 0);
}

#[test]
fn rejects_oversized_frames() {
    let mut client = Client::start(&["--max-message-bytes", "128"]);
    let small = client.call("version", Value::Null);
    assert_eq!(small["result"]["protocol"], 1);
    // The server rejects the frame from its length and may exit before
    // the body is written, so writing the body may fail.
    client.stdin.write_all(&129u32.to_be_bytes()).unwrap();
    let _ = client
        .stdin
        .write_all(&[b' '; 129])
        .and_then(|()| client.stdin.flush());
    let response = receive(&mut client.stdout);
    assert_eq!(response["id"], Value::Null);
    assert_eq!(response["error"]["code"], -32600);
    assert_ne!(client.exit_code(), 0);
}

#[test]
fn truncated_frames_exit_non_zero() {
    let Client {
        mut child,
        mut stdin,
        mut stdout,
        ..
    } = Client::start(&[]);
    stdin.write_all(&[0, 0, 0, 10, b'{']).unwrap();
    drop(stdin);
    let response = receive(&mut stdout);
    assert_eq!(response["error"]["code"], -32700);
    assert_ne!(child.wait().unwrap().code(), Some(0));
}

#[cfg(unix)]
#[test]
fn serves_a_unix_socket() {
    use std::os::unix::net::UnixStream;
    use std::time::{Duration, Instant};

    // Socket paths are limited to about 100 bytes, so the target
    // directory may be too deep for one.
    let path = std::env::temp_dir().join(format!("lina-serve-{}.sock", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let mut child = spawn(&["--socket", path.to_str().unwrap()]);
    let deadline = Instant::now() + Duration::from_secs(20);
    let connect = || loop {
        match UnixStream::connect(&path) {
            Ok(stream) => return stream,
            Err(_) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(20)),
            Err(error) => panic!("cannot connect: {error}"),
        }
    };
    let call = |stream: &mut UnixStream, id: u64, method: &str, params: Value| {
        let request = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        send(stream, request.to_string().as_bytes());
        receive(stream)
    };

    let mut first = connect();
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(
        std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o600
    );
    // A second worker may remove a stale socket, never a live one.
    let mut other = spawn(&["--socket", path.to_str().unwrap()]);
    assert!(!other.wait().unwrap().success());
    let compiled = call(
        &mut first,
        1,
        "compile",
        json!({"source": "%lina 0.1\noutput application/json\n---\n[1, 2] map $ * 2"}),
    );
    let handle = compiled["result"]["handle"].clone();
    // Handles are shared across connections.
    let mut second = connect();
    let ran = call(&mut second, 1, "run", json!({"handle": handle}));
    let value: Value = serde_json::from_str(&output(&ran)).unwrap();
    assert_eq!(value, json!([2, 4]));
    drop(first);

    let shutdown = call(&mut second, 2, "shutdown", Value::Null);
    assert!(shutdown.get("result").is_some());
    assert_eq!(child.wait().unwrap().code(), Some(0));
    assert!(!path.exists());
}

#[test]
fn serializes_and_loads_programs() {
    let mut client = Client::start(&[]);
    let handle = client.compile("%lina 0.1\noutput application/json\n---\n{n: sizeOf(payload)}");
    let serialized = client.call("serialize", json!({"handle": handle}));
    let program = serialized["result"]["program"].as_str().unwrap().to_owned();
    client.call("release", json!({"handle": handle}));

    // Another worker loads the program without the source.
    let mut other = Client::start(&[]);
    let loaded = other.call("load", json!({"program": program}));
    assert_eq!(loaded["result"]["output"]["mime"], "application/json");
    let ran = other.call(
        "run",
        json!({"handle": loaded["result"]["handle"], "inputs": [input("payload", "[1, 2]", "application/json")]}),
    );
    assert!(output(&ran).contains('2'), "{ran}");

    let damaged = other.call("load", json!({"program": BASE64.encode(b"LINAPROG")}));
    assert_eq!(damaged["error"]["data"]["code"], "LI093");
    let invalid = other.call("load", json!({"program": "%%%"}));
    assert_eq!(invalid["error"]["code"], -32602);
    assert_eq!(client.exit_code(), 0);
    assert_eq!(other.exit_code(), 0);
}

#[test]
fn compile_requests_get_fresh_time_and_memory_limits() {
    let mut client = Client::start(&[]);
    let source = "var f = (a: Number) -> a + 1\n---\nf(1)";
    for (options, expected) in [
        (json!({"timeout_ms": 0}), "LR011"),
        (json!({"max_memory_bytes": 1}), "LR010"),
    ] {
        let failed = client.call("compile", json!({"source": source, "options": options}));
        assert_eq!(failed["error"]["data"]["code"], expected, "{failed}");
        assert!(client.compile(source).is_string());
    }
    assert_eq!(client.exit_code(), 0);

    let mut client = Client::start(&["--max-memory", "1"]);
    let failed = client.call("compile", json!({"source": source}));
    assert_eq!(failed["error"]["data"]["code"], "LR010", "{failed}");
    assert_eq!(client.exit_code(), 0);
}

#[test]
fn oversize_response_does_not_break_the_next_frame() {
    let mut client = Client::start(&["--max-message-bytes", "256"]);
    let handle = client.compile(r#""abc""#);
    let response = client.call("serialize", json!({"handle": handle}));
    assert_eq!(response["error"]["code"], -32603, "{response}");
    let result = client.call("run", json!({"handle": handle}));
    assert!(output(&result).contains("abc"));
    assert_eq!(client.exit_code(), 0);
}

#[test]
fn worker_privileges_apply_to_every_request() {
    let mut client = Client::start(&["--untrusted"]);
    let handle = client.compile("import * from lina::Runtime\n---\nprop(\"name\")");
    let response = client.call(
        "run",
        json!({"handle": handle, "options": { "properties": {"name": "value"} }}),
    );
    assert!(
        response["error"]["message"]
            .as_str()
            .is_some_and(|s| s.contains("Properties")),
        "{response}"
    );
    assert_eq!(client.exit_code(), 0);
}

#[test]
fn untrusted_worker_uses_only_explicit_module_roots() {
    let root = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("serve-roots-{}", std::process::id()));
    std::fs::create_dir_all(root.join("lib")).unwrap();
    std::fs::write(root.join("lib/Greet.lina"), "export var greeting = 42\n").unwrap();
    let source = "import greeting from lib::Greet\n---\ngreeting";
    for (options, allowed) in [
        (vec![], true),
        (vec!["--untrusted"], false),
        (vec!["--untrusted", "--path", root.to_str().unwrap()], true),
    ] {
        let child = worker(&options).env("LINA_PATH", &root).spawn().unwrap();
        let mut client = Client::from_child(child);
        let reply = client.call("compile", json!({"source": source}));
        assert_eq!(reply.get("result").is_some(), allowed, "{reply}");
        assert_eq!(client.exit_code(), 0);
    }
    std::fs::remove_dir_all(root).unwrap();
}
