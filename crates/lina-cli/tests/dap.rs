//! `lina dap`: a debug session over the Debug Adapter Protocol, driven the
//! way an editor drives it.

use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, Stdio},
    sync::mpsc::{Receiver, channel},
    time::Duration,
};

use serde_json::{Value, json};

struct Session {
    child: Child,
    stdin: ChildStdin,
    messages: Receiver<Value>,
    seq: u64,
}

impl Session {
    fn start() -> Session {
        Session::spawn(&mut Command::new(env!("CARGO_BIN_EXE_lina")))
    }

    fn start_with_env(name: &str, value: &str) -> Session {
        Session::spawn(Command::new(env!("CARGO_BIN_EXE_lina")).env(name, value))
    }

    fn spawn(command: &mut Command) -> Session {
        let mut child = command
            .arg("dap")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let (send, messages) = channel();
        std::thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            loop {
                let mut length = 0;
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 {
                        return;
                    }
                    let line = line.trim_end();
                    if line.is_empty() {
                        break;
                    }
                    if let Some(value) = line.strip_prefix("Content-Length: ") {
                        length = value.parse().unwrap();
                    }
                }
                let mut body = vec![0; length];
                reader.read_exact(&mut body).unwrap();
                if send.send(serde_json::from_slice(&body).unwrap()).is_err() {
                    return;
                }
            }
        });
        Session {
            child,
            stdin,
            messages,
            seq: 0,
        }
    }

    fn send(&mut self, command: &str, arguments: Value) {
        self.seq += 1;
        let text =
            json!({"seq": self.seq, "type": "request", "command": command, "arguments": arguments})
                .to_string();
        write!(self.stdin, "Content-Length: {}\r\n\r\n{text}", text.len()).unwrap();
        self.stdin.flush().unwrap();
    }

    /// The next message matching `wanted`, skipping others.
    fn wait(&mut self, wanted: impl Fn(&Value) -> bool) -> Value {
        loop {
            let message = self
                .messages
                .recv_timeout(Duration::from_secs(20))
                .expect("lina dap answered nothing within 20 s");
            if wanted(&message) {
                return message;
            }
        }
    }

    fn request(&mut self, command: &str, arguments: Value) -> Value {
        self.send(command, arguments);
        let seq = self.seq;
        let response =
            self.wait(|message| message["type"] == "response" && message["request_seq"] == seq);
        assert_eq!(response["success"], true, "{response}");
        response["body"].clone()
    }

    fn event(&mut self, name: &str) -> Value {
        self.wait(|message| message["type"] == "event" && message["event"] == name)["body"].clone()
    }
}

fn scratch(name: &str) -> PathBuf {
    // One directory per process: a second run of this binary at the same
    // time would otherwise remove the files of the first.
    let dir =
        Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("dap-{name}-{}", std::process::id()));
    if dir.exists() {
        fs::remove_dir_all(&dir).unwrap();
    }
    fs::create_dir_all(&dir).unwrap();
    dir
}

const SCRIPT: &str = "%lina 0.1
output application/json indent=false
var double = (n) ->
  n * 2
var base = payload.start
---
{ answer: double(base), more: double(base + 1) }
";

#[test]
fn stops_at_breakpoints_shows_values_and_steps() {
    let dir = scratch("session");
    let script = dir.join("main.lina");
    fs::write(&script, SCRIPT).unwrap();
    fs::write(dir.join("in.json"), r#"{"start": 21}"#).unwrap();

    let mut session = Session::start();
    let capabilities = session.request("initialize", json!({"adapterID": "lina"}));
    assert_eq!(capabilities["supportsConfigurationDoneRequest"], true);
    session.event("initialized");
    session.request(
        "launch",
        json!({"program": script, "inputs": {"payload": dir.join("in.json")}}),
    );
    let set = session.request(
        "setBreakpoints",
        json!({"source": {"path": script}, "breakpoints": [{"line": 4}, {"line": 2}]}),
    );
    assert_eq!(set["breakpoints"][0], json!({"verified": true, "line": 4}));
    assert_eq!(set["breakpoints"][1]["verified"], false, "{set}");
    session.request("configurationDone", json!({}));

    let stopped = session.event("stopped");
    assert_eq!(stopped["reason"], "breakpoint");
    let trace = session.request("stackTrace", json!({"threadId": 1}));
    let frames = trace["stackFrames"].as_array().unwrap();
    assert_eq!(frames[0]["name"], "double", "{trace}");
    assert_eq!(frames[0]["line"], 4);
    assert!(
        frames[0]["source"]["path"]
            .as_str()
            .unwrap()
            .ends_with("main.lina"),
        "{trace}"
    );
    assert_eq!(frames.last().unwrap()["line"], 7, "{trace}");
    let scopes = session.request("scopes", json!({"frameId": 0}));
    let reference = scopes["scopes"][0]["variablesReference"].clone();
    let variables = session.request("variables", json!({"variablesReference": reference}));
    assert_eq!(variables["variables"][0]["name"], "n", "{variables}");
    assert_eq!(variables["variables"][0]["value"], "21", "{variables}");

    // Out of the function, then on to the second call's breakpoint.
    session.request("stepOut", json!({"threadId": 1}));
    assert_eq!(session.event("stopped")["reason"], "step");
    let trace = session.request("stackTrace", json!({"threadId": 1}));
    assert_eq!(trace["stackFrames"][0]["line"], 7, "{trace}");
    session.request("continue", json!({"threadId": 1}));
    assert_eq!(session.event("stopped")["reason"], "breakpoint");
    let variables = session.request("variables", json!({"variablesReference": 1}));
    assert_eq!(variables["variables"][0]["value"], "22", "{variables}");

    session.request("continue", json!({"threadId": 1}));
    let output = session.event("output");
    assert_eq!(
        output["output"], "{\"answer\":42,\"more\":44}\n",
        "{output}"
    );
    session.event("terminated");
    session.request("disconnect", json!({}));
    assert!(session.child.wait().unwrap().success());
}

/// Runs `script` with a breakpoint on `line` and continues until the run
/// ends, collecting the value of the innermost frame's first local at each
/// stop.
fn stops_on_every_hit(name: &str, script_text: &str, line: u64) -> (Vec<String>, String) {
    let dir = scratch(name);
    let script = dir.join("main.lina");
    fs::write(&script, script_text).unwrap();
    fs::write(dir.join("in.json"), r#"{"items": [1, 2, 3]}"#).unwrap();
    let mut session = Session::start();
    session.request("initialize", json!({"adapterID": "lina"}));
    session.request(
        "launch",
        json!({"program": script, "inputs": {"payload": dir.join("in.json")}}),
    );
    let set = session.request(
        "setBreakpoints",
        json!({"source": {"path": script}, "breakpoints": [{"line": line}]}),
    );
    assert_eq!(set["breakpoints"][0]["verified"], true, "{set}");
    session.request("configurationDone", json!({}));
    let mut seen = Vec::new();
    let output = loop {
        let message = session.wait(|message| {
            message["type"] == "event"
                && (message["event"] == "stopped" || message["event"] == "output")
        });
        if message["event"] == "output" {
            break message["body"]["output"].as_str().unwrap().to_owned();
        }
        assert_eq!(message["body"]["reason"], "breakpoint", "{message}");
        let variables = session.request("variables", json!({"variablesReference": 1}));
        seen.push(
            variables["variables"][0]["value"]
                .as_str()
                .unwrap()
                .to_owned(),
        );
        session.request("continue", json!({"threadId": 1}));
    };
    session.event("terminated");
    session.request("disconnect", json!({}));
    assert!(session.child.wait().unwrap().success());
    (seen, output)
}

#[test]
fn breakpoints_stop_on_every_call() {
    // A named function that `map` calls directly, one called through a
    // lambda, and a multi-line lambda: each call is a hit.
    let direct = "%lina 0.1\noutput application/json indent=false\nvar double = (x) ->\n  x * 2\n---\npayload.items map double\n";
    assert_eq!(
        stops_on_every_hit("direct", direct, 4),
        (vec!["1".into(), "2".into(), "3".into()], "[2,4,6]\n".into())
    );
    let through = "%lina 0.1\noutput application/json indent=false\nvar double = (x) ->\n  x * 2\n---\npayload.items map double($)\n";
    assert_eq!(
        stops_on_every_hit("through", through, 4),
        (vec!["1".into(), "2".into(), "3".into()], "[2,4,6]\n".into())
    );
    let lambda = "%lina 0.1\noutput application/json indent=false\n---\npayload.items map (item) ->\n  item + 10\n";
    assert_eq!(
        stops_on_every_hit("lambda", lambda, 5),
        (
            vec!["1".into(), "2".into(), "3".into()],
            "[11,12,13]\n".into()
        )
    );
}

#[test]
fn reports_compile_errors_on_launch() {
    let dir = scratch("broken");
    let script = dir.join("broken.lina");
    fs::write(&script, "%lina 0.1\n---\n{a: }").unwrap();
    let mut session = Session::start();
    session.request("initialize", json!({}));
    session.send("launch", json!({"program": script}));
    let seq = session.seq;
    let response = session.wait(|message| message["request_seq"] == seq);
    assert_eq!(response["success"], false);
    assert!(
        response["message"].as_str().unwrap().contains("LP001"),
        "{response}"
    );
    session.request("disconnect", json!({}));
    assert!(session.child.wait().unwrap().success());
}

#[test]
fn runs_in_the_system_time_zone_with_the_path_as_classpath() {
    let dir = scratch("as-run");
    let script = dir.join("main.lina");
    fs::write(
        &script,
        "%lina 0.1\noutput application/json indent=false\n---\n\
         { zone: now().timezone, rates: readUrl(\"classpath://rates.json\", \"application/json\") }",
    )
    .unwrap();
    fs::create_dir_all(dir.join("lib")).unwrap();
    fs::write(dir.join("lib/rates.json"), r#"{"eur": 1}"#).unwrap();

    let mut session = Session::start_with_env("TZ", "Asia/Tokyo");
    session.request("initialize", json!({"adapterID": "lina"}));
    session.event("initialized");
    session.request(
        "launch",
        json!({"program": script, "path": [dir.join("lib")]}),
    );
    session.request("configurationDone", json!({}));
    let output = session.event("output");
    // `lina run --path lib` gives the same.
    assert_eq!(
        output["output"], "{\"zone\":\"Asia/Tokyo\",\"rates\":{\"eur\":1}}\n",
        "{output}"
    );
    session.event("terminated");
    session.request("disconnect", json!({}));
    assert!(session.child.wait().unwrap().success());
}
