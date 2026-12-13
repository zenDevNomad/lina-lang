//! Request and response tests: a client talks JSON-RPC to the server over an
//! in-memory pipe, as an editor would over stdio.

use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{
    AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader, DuplexStream, ReadHalf, WriteHalf,
};

/// A document containing this text makes analysis panic in test builds.
pub(crate) const PANIC_MARKER: &str = "__lina_lsp_test_panic__";

/// A document containing this text makes analysis run until it is
/// cancelled (at most 10 s) in test builds.
pub(crate) const SPIN_MARKER: &str = "__lina_lsp_test_spin__";

/// Analyses that stopped because they were cancelled.
static STOPPED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Spins until the running analysis is cancelled (at most 10 s), and
/// counts the stop.
pub(crate) fn spin_until_cancelled() {
    let started = std::time::Instant::now();
    while started.elapsed() < Duration::from_secs(10) {
        if crate::cancel::checkpoint() {
            STOPPED.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            return;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}

async fn stopped_reaches(count: usize) {
    tokio::time::timeout(Duration::from_secs(5), async {
        while STOPPED.load(std::sync::atomic::Ordering::SeqCst) < count {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("the analysis did not stop");
}

#[tokio::test(flavor = "multi_thread")]
async fn cancelled_requests_stop_their_running_analysis() {
    let mut client = Client::start().await;
    let uri = "file:///tmp/lina-lsp-tests/spin.lina";
    let text = format!("%lina 0.1\n---\n\"{SPIN_MARKER}\"");
    client.open(uri, "lina", &text).await;
    let before = STOPPED.load(std::sync::atomic::Ordering::SeqCst);
    // A hover whose analysis spins, then its cancellation.
    let id = client.next_id;
    client.next_id += 1;
    client
        .send(Client::message(
            Some(id),
            "textDocument/hover",
            json!({"textDocument": {"uri": uri}, "position": {"line": 2, "character": 2}}),
        ))
        .await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    client.notify("$/cancelRequest", json!({"id": id})).await;
    stopped_reaches(before + 1).await;
    // The diagnostics run for the text stops when the document closes.
    client
        .notify(
            "textDocument/didClose",
            json!({"textDocument": {"uri": uri}}),
        )
        .await;
    stopped_reaches(before + 2).await;
}

const TIMEOUT: Duration = Duration::from_secs(20);

struct Client {
    reader: BufReader<ReadHalf<DuplexStream>>,
    writer: WriteHalf<DuplexStream>,
    next_id: i64,
    /// Notifications received while waiting for something else.
    notifications: Vec<Value>,
    server: tokio::task::JoinHandle<()>,
}

impl Client {
    async fn start() -> Client {
        let (client_end, server_end) = tokio::io::duplex(1 << 16);
        let (server_read, server_write) = tokio::io::split(server_end);
        let server = tokio::spawn(crate::serve(server_read, server_write));
        let (reader, writer) = tokio::io::split(client_end);
        let mut client = Client {
            reader: BufReader::new(reader),
            writer,
            next_id: 1,
            notifications: Vec::new(),
            server,
        };
        let result = client
            .request(
                "initialize",
                json!({ "processId": null, "rootUri": null, "capabilities": {} }),
            )
            .await;
        assert_eq!(result["capabilities"]["positionEncoding"], "utf-16");
        client.notify("initialized", json!({})).await;
        client
    }

    async fn send(&mut self, message: Value) {
        let body = serde_json::to_vec(&message).unwrap();
        let header = format!("Content-Length: {}\r\n\r\n", body.len());
        self.writer.write_all(header.as_bytes()).await.unwrap();
        self.writer.write_all(&body).await.unwrap();
        self.writer.flush().await.unwrap();
    }

    async fn receive(&mut self) -> Value {
        let mut length = None;
        loop {
            let mut line = String::new();
            let read = self.reader.read_line(&mut line).await.unwrap();
            assert!(read > 0, "the server closed the connection");
            let line = line.trim_end();
            if line.is_empty() {
                break;
            }
            if let Some(value) = line.strip_prefix("Content-Length: ") {
                length = Some(value.parse::<usize>().unwrap());
            }
        }
        let mut body = vec![0; length.expect("a Content-Length header")];
        self.reader.read_exact(&mut body).await.unwrap();
        serde_json::from_slice(&body).unwrap()
    }

    /// A message; `null` params are left out, as for `shutdown` and `exit`.
    fn message(id: Option<i64>, method: &str, params: Value) -> Value {
        let mut message = json!({ "jsonrpc": "2.0", "method": method });
        if let Some(id) = id {
            message["id"] = json!(id);
        }
        if !params.is_null() {
            message["params"] = params;
        }
        message
    }

    async fn notify(&mut self, method: &str, params: Value) {
        self.send(Self::message(None, method, params)).await;
    }

    async fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next_id;
        self.next_id += 1;
        self.send(Self::message(Some(id), method, params)).await;
        tokio::time::timeout(TIMEOUT, async {
            loop {
                let message = self.receive().await;
                if message.get("id") == Some(&json!(id)) && message.get("method").is_none() {
                    assert!(message.get("error").is_none(), "{method} failed: {message}");
                    return message["result"].clone();
                }
                self.notifications.push(message);
            }
        })
        .await
        .unwrap_or_else(|_| panic!("no answer to {method}"))
    }

    /// The next `publishDiagnostics` for `uri`, among those already received
    /// or arriving later.
    async fn diagnostics(&mut self, uri: &str) -> Vec<Value> {
        let matches = |message: &Value| {
            message["method"] == "textDocument/publishDiagnostics"
                && message["params"]["uri"] == uri
        };
        if let Some(index) = self.notifications.iter().position(matches) {
            let message = self.notifications.remove(index);
            return message["params"]["diagnostics"].as_array().unwrap().clone();
        }
        tokio::time::timeout(TIMEOUT, async {
            loop {
                let message = self.receive().await;
                if matches(&message) {
                    return message["params"]["diagnostics"].as_array().unwrap().clone();
                }
                self.notifications.push(message);
            }
        })
        .await
        .expect("diagnostics were published")
    }

    async fn open(&mut self, uri: &str, language: &str, text: &str) {
        self.notify(
            "textDocument/didOpen",
            json!({ "textDocument": { "uri": uri, "languageId": language, "version": 1, "text": text } }),
        )
        .await;
    }

    async fn at(&mut self, method: &str, uri: &str, line: u32, character: u32) -> Value {
        self.request(
            method,
            json!({ "textDocument": { "uri": uri }, "position": { "line": line, "character": character } }),
        )
        .await
    }
}

/// The line and UTF-16 column of the first `needle` in `text`, plus `skip`
/// characters.
fn position_of(text: &str, needle: &str, skip: usize) -> (u32, u32) {
    let offset = text.find(needle).expect("needle in text");
    let offset = offset
        + text[offset..]
            .chars()
            .take(skip)
            .map(char::len_utf8)
            .sum::<usize>();
    let position = crate::text::offset_to_position(text, offset);
    (position.line, position.character)
}

fn labels(result: &Value) -> Vec<String> {
    result
        .as_array()
        .expect("a completion list")
        .iter()
        .map(|item| item["label"].as_str().unwrap().to_owned())
        .collect()
}

const URI: &str = "file:///tmp/lina-lsp-tests/orders.lina";

#[tokio::test(flavor = "multi_thread")]
async fn reports_syntax_errors_with_utf16_ranges() {
    let mut client = Client::start().await;
    let text = "%lina 0.1\n---\n{ \"😀\": 1, b: ) }";
    client.open(URI, "lina", text).await;
    let diagnostics = client.diagnostics(URI).await;
    assert!(!diagnostics.is_empty());
    let first = &diagnostics[0];
    assert_eq!(first["code"], "LP001");
    // `)` is after `{ "😀": 1, b: `: 14 UTF-16 units, where bytes would
    // give 16 and characters 13.
    let (line, character) = position_of(text, ")", 0);
    assert_eq!(character, 14);
    assert_eq!(first["range"]["start"]["line"], line);
    assert_eq!(first["range"]["start"]["character"], character);
}

#[tokio::test(flavor = "multi_thread")]
async fn reports_compile_errors_and_clears_them_after_edits() {
    let mut client = Client::start().await;
    let uri = "file:///tmp/lina-lsp-tests/twice.lina";
    client
        .open(uri, "lina", "%lina 0.1\nvar a = 1\nvar a = 2\n---\na")
        .await;
    let diagnostics = client.diagnostics(uri).await;
    assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
    assert_eq!(diagnostics[0]["code"], "LC001");
    assert_eq!(diagnostics[0]["severity"], 1);
    assert_eq!(diagnostics[0]["range"]["start"]["line"], 2);

    // An unknown name is an input, as for the CLI, with a warning.
    let text = "%lina 0.1\noutput application/json\n---\nnoSuchFunction(1)";
    client.open(URI, "lina", text).await;
    let diagnostics = client.diagnostics(URI).await;
    assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
    assert_eq!(diagnostics[0]["code"], "LC003");
    assert_eq!(diagnostics[0]["severity"], 2);
    assert_eq!(diagnostics[0]["range"]["start"]["line"], 3);
    assert_eq!(diagnostics[0]["range"]["end"]["character"], 14);

    // An incremental edit replaces the call with a valid one.
    client
        .notify(
            "textDocument/didChange",
            json!({
                "textDocument": { "uri": URI, "version": 2 },
                "contentChanges": [{
                    "range": { "start": { "line": 3, "character": 0 }, "end": { "line": 3, "character": 14 } },
                    "text": "abs"
                }]
            }),
        )
        .await;
    let diagnostics = client.diagnostics(URI).await;
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn goes_to_definitions_and_lists_symbols() {
    let mut client = Client::start().await;
    let text = "%lina 0.1\nvar s = \"😀\"\nvar rate = 2\nvar twice = (n) -> n * rate\ntype Id = String\n---\ntwice(rate) as Id\n";
    client.open(URI, "lina", text).await;

    let (line, character) = position_of(text, "twice(rate)", 7);
    let definition = client
        .at("textDocument/definition", URI, line, character)
        .await;
    assert_eq!(definition["uri"], URI);
    assert_eq!(definition["range"]["start"]["line"], 2);
    assert_eq!(definition["range"]["start"]["character"], 0);

    let (line, character) = position_of(text, "as Id", 4);
    let definition = client
        .at("textDocument/definition", URI, line, character)
        .await;
    assert_eq!(definition["range"]["start"]["line"], 4);

    let symbols = client
        .request(
            "textDocument/documentSymbol",
            json!({ "textDocument": { "uri": URI } }),
        )
        .await;
    let names: Vec<&str> = symbols
        .as_array()
        .unwrap()
        .iter()
        .map(|symbol| symbol["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Id", "s", "rate", "twice"]);
    // The emoji counts two UTF-16 units in the range of `var s = "😀"`.
    assert_eq!(symbols[1]["range"]["end"]["character"], 12);
    assert_eq!(symbols[1]["selectionRange"]["start"]["character"], 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn positions_after_emoji_use_utf16_units() {
    let mut client = Client::start().await;
    let text = "%lina 0.1\nvar total = 1\n---\n\"😀😀\" ++ total";
    client.open(URI, "lina", text).await;
    // `total` starts at UTF-16 column 10: quote, two emoji of two units, quote, ` ++ `.
    let hover = client.at("textDocument/hover", URI, 3, 11).await;
    assert_eq!(hover["range"]["start"]["character"], 10);
    assert_eq!(hover["range"]["end"]["character"], 15);
    assert!(
        hover["contents"]["value"]
            .as_str()
            .unwrap()
            .contains("total")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn survives_panicking_and_huge_documents() {
    let mut client = Client::start().await;
    let bad = "file:///tmp/lina-lsp-tests/bad.lina";
    client
        .open(bad, "lina", &format!("%lina 0.1\n---\n\"{PANIC_MARKER}\""))
        .await;
    let hover = client.at("textDocument/hover", bad, 2, 2).await;
    assert!(hover.is_null());
    let completion = client.at("textDocument/completion", bad, 2, 0).await;
    assert!(completion.is_null());

    let huge = "file:///tmp/lina-lsp-tests/huge.lina";
    let text = format!("%lina 0.1\n---\n[{}1]", "1, ".repeat(2 * 1024 * 1024));
    client.open(huge, "lina", &text).await;
    let diagnostics = client.diagnostics(huge).await;
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(diagnostics[0]["severity"], 2);

    let deep = "file:///tmp/lina-lsp-tests/deep.lina";
    let text = format!(
        "%lina 0.1\n---\n{}1{}",
        "[".repeat(100_000),
        "]".repeat(100_000)
    );
    client.open(deep, "lina", &text).await;
    let diagnostics = client.diagnostics(deep).await;
    assert!(!diagnostics.is_empty());

    // Long flat chains, just under and far over the depth limit, with
    // every request on them.
    let mut interpolation = "1".to_owned();
    for _ in 0..1990 {
        interpolation = format!("\"$({interpolation})\"");
    }
    let chains = [
        vec!["1"; 1990].join(" + "),
        vec!["1"; 20_000].join(" + "),
        vec!["true"; 1990].join(" && "),
        format!("{{a: 1}}{}", ".a".repeat(1990)),
        format!("((x) -> x){}", "(1)".repeat(1990)),
        format!("[1]{}", " map $".repeat(1990)),
        format!("[1]{}", " map $".repeat(20_000)),
        interpolation,
    ];
    for (index, chain) in chains.iter().enumerate() {
        let uri = format!("file:///tmp/lina-lsp-tests/chain{index}.lina");
        client
            .open(&uri, "lina", &format!("%lina 0.1\n---\n{chain}"))
            .await;
        client.diagnostics(&uri).await;
        client.at("textDocument/hover", &uri, 2, 1).await;
        client.at("textDocument/completion", &uri, 2, 1).await;
        client
            .request(
                "textDocument/formatting",
                json!({
                    "textDocument": { "uri": uri },
                    "options": { "tabSize": 2, "insertSpaces": true },
                }),
            )
            .await;
    }

    // The server still answers.
    let text = "%lina 0.1\n---\nsizeOf([1])";
    client.open(URI, "lina", text).await;
    let hover = client.at("textDocument/hover", URI, 2, 2).await;
    assert!(
        hover["contents"]["value"]
            .as_str()
            .unwrap()
            .contains("sizeOf")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn serves_symbols_definitions_and_diagnostics_with_utf16_positions() {
    let mut client = Client::start().await;
    let uri = "file:///tmp/lina-lsp-tests/main.lina";
    let text = "%lina 0.1\nvar 😀 = 1\nvar total = 1\n---\ntotal";
    client.open(uri, "lina", text).await;
    let symbols = client
        .request(
            "textDocument/documentSymbol",
            json!({ "textDocument": { "uri": uri } }),
        )
        .await;
    assert!(
        symbols
            .as_array()
            .unwrap()
            .iter()
            .any(|symbol| symbol["name"] == "total")
    );
    let definition = client.at("textDocument/definition", uri, 4, 2).await;
    assert_eq!(definition["range"]["start"]["line"], 2);

    // Diagnostics count UTF-16 units too.
    let uri = "file:///tmp/lina-lsp-tests/unknown.lina";
    client
        .open(uri, "lina", "%lina 0.1\n---\n{ \"😀\": totl }")
        .await;
    let diagnostics = client.diagnostics(uri).await;
    assert!(
        diagnostics
            .iter()
            .any(|diagnostic| diagnostic["range"]["start"]["character"] == 8),
        "{diagnostics:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn stops_after_exit_while_the_input_stays_open() {
    let mut client = Client::start().await;
    client.request("shutdown", Value::Null).await;
    client.notify("exit", Value::Null).await;
    tokio::time::timeout(TIMEOUT, &mut client.server)
        .await
        .expect("the server stopped")
        .unwrap();
}

/// The markdown of a hover.
fn hover_text(hover: &Value) -> String {
    hover["contents"]["value"]
        .as_str()
        .unwrap_or_else(|| panic!("a hover: {hover}"))
        .to_owned()
}

/// A fresh directory for module files.
fn scratch_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("lina-lsp-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir.canonicalize().unwrap()
}

fn file_uri(path: &std::path::Path) -> String {
    tower_lsp::lsp_types::Url::from_file_path(path)
        .unwrap()
        .to_string()
}

#[tokio::test(flavor = "multi_thread")]
async fn hovers_inferred_types() {
    let mut client = Client::start().await;
    let uri = "file:///tmp/lina-lsp-tests/typed.lina";
    let text = "%lina 0.1\ninput payload: { id: Number, tags: Array<String> }\nvar total = payload.id + 1\n---\n{ t: payload.tags, n: total }\n";
    client.open(uri, "lina", text).await;
    let (line, character) = position_of(text, "total =", 1);
    let value = hover_text(&client.at("textDocument/hover", uri, line, character).await);
    assert!(value.contains("var total: Number"), "{value}");
    let (line, character) = position_of(text, "tags,", 1);
    let value = hover_text(&client.at("textDocument/hover", uri, line, character).await);
    assert!(value.contains("payload.tags: Array<String>"), "{value}");
    // Builtins the Lina prelude takes from the registry.
    let text = "%lina 0.1\n---\nlevenshteinDistance(\"a\", \"b\")";
    let uri = "file:///tmp/lina-lsp-tests/builtin.lina";
    client.open(uri, "lina", text).await;
    let value = hover_text(&client.at("textDocument/hover", uri, 2, 3).await);
    assert!(value.contains("levenshteinDistance("), "{value}");
}

#[tokio::test(flavor = "multi_thread")]
async fn completes_members_from_declared_types_and_schemas() {
    let mut client = Client::start().await;
    let text = "%lina 0.1\ntype Item = { sku: String, qty: Number }\ninput payload: { items: Array<Item>, \"order id\": String }\n---\npayload.";
    client.open(URI, "lina", text).await;
    let (line, character) = position_of(text, "payload.", 8);
    let result = client
        .at("textDocument/completion", URI, line, character)
        .await;
    let items = labels(&result);
    assert!(items.contains(&"items".to_owned()), "{items:?}");
    assert!(items.contains(&"order id".to_owned()), "{items:?}");
    let quoted = result
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["label"] == "order id")
        .unwrap();
    assert_eq!(quoted["insertText"], "\"order id\"");
    assert_eq!(quoted["detail"], "String");

    // Through an array of a type alias, with a partly typed name.
    let text = "%lina 0.1\ntype Item = { sku: String, qty: Number }\ninput payload: { items: Array<Item> }\n---\npayload.items.sk";
    let uri = "file:///tmp/lina-lsp-tests/items.lina";
    client.open(uri, "lina", text).await;
    let (line, character) = position_of(text, ".sk", 3);
    let items = labels(
        &client
            .at("textDocument/completion", uri, line, character)
            .await,
    );
    assert_eq!(items, ["sku", "qty"]);

    let uri = "file:///tmp/lina-lsp-tests/members.lina";
    let text = "%lina 0.1\nschema Order = { id: Number, customer: { name: String, email?: String } } format application/json\ninput payload: Order\n---\npayload.customer.";
    client.open(uri, "lina", text).await;
    let (line, character) = position_of(text, "customer.", 9);
    let result = client
        .at("textDocument/completion", uri, line, character)
        .await;
    assert_eq!(labels(&result), ["name", "email"]);
    assert_eq!(result[1]["detail"], "(optional) String");
}

#[tokio::test(flavor = "multi_thread")]
async fn signature_help_comes_from_the_registry() {
    let mut client = Client::start().await;
    let text = "%lina 0.1\nimport lina::core::Strings\n// Doubles.\nvar twice = (n: Number): Number -> n * 2\n---\n[Strings::leftPad(\"a\", 3), sizeOf([1]), twice(1)]";
    client.open(URI, "lina", text).await;

    let (line, character) = position_of(text, ", 3)", 2);
    let help = client
        .at("textDocument/signatureHelp", URI, line, character)
        .await;
    let label = help["signatures"][0]["label"].as_str().unwrap();
    assert!(label.starts_with("leftPad("), "{help}");
    assert_eq!(help["activeParameter"], 1);
    let offsets = &help["signatures"][0]["parameters"][1]["label"];
    let (start, end) = (
        offsets[0].as_u64().unwrap() as usize,
        offsets[1].as_u64().unwrap() as usize,
    );
    assert!(label[start..end].starts_with("size"), "{label}");

    let (line, character) = position_of(text, "sizeOf([", 7);
    let help = client
        .at("textDocument/signatureHelp", URI, line, character)
        .await;
    assert!(
        help["signatures"][0]["label"]
            .as_str()
            .unwrap()
            .starts_with("sizeOf("),
        "{help}"
    );

    let uri = "file:///tmp/lina-lsp-tests/signature.lina";
    let text = "%lina 0.1\n---\nleftPad(\"a\", ";
    client.open(uri, "lina", text).await;
    let (line, character) = position_of(text, ", ", 2);
    let help = client
        .at("textDocument/signatureHelp", uri, line, character)
        .await;
    assert!(
        help["signatures"][0]["label"]
            .as_str()
            .unwrap()
            .starts_with("leftPad("),
        "{help}"
    );
    assert_eq!(help["activeParameter"], 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn signature_help_for_user_functions() {
    let mut client = Client::start().await;
    let text = r#"%lina 0.1
// Doubles.
var twice = (n: Number): Number -> n * 2
// Shadows the builtin.
var sizeOf = (items, unit = "x") -> 0
---
do {
  var join = (a: String, b: String) -> a ++ b
  ---
  [twice(1), sizeOf([1], "y"), join("a", "b")]
}"#;
    client.open(URI, "lina", text).await;

    let (line, character) = position_of(text, "twice(1", 6);
    let help = client
        .at("textDocument/signatureHelp", URI, line, character)
        .await;
    assert_eq!(help["signatures"][0]["label"], "twice(n: Number): Number");
    assert_eq!(help["signatures"][0]["documentation"]["value"], "Doubles.");
    assert_eq!(help["activeParameter"], 0);

    let (line, character) = position_of(text, r#", "y""#, 2);
    let help = client
        .at("textDocument/signatureHelp", URI, line, character)
        .await;
    assert_eq!(
        help["signatures"][0]["label"],
        "sizeOf(items, unit = \"x\")"
    );
    assert_eq!(help["activeParameter"], 1);
    let offsets = &help["signatures"][0]["parameters"][1]["label"];
    assert_eq!(offsets, &json!([14, 24]));

    // A function of a `do` block.
    let (line, character) = position_of(text, r#", "b")"#, 2);
    let help = client
        .at("textDocument/signatureHelp", URI, line, character)
        .await;
    assert_eq!(help["signatures"][0]["label"], "join(a: String, b: String)");
    assert_eq!(help["activeParameter"], 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn goes_to_local_definitions() {
    let mut client = Client::start().await;
    let text = "%lina 0.1
var item = 0
---
payload map (item, index) -> do {
  var total = item.price * 2
  ---
  match (total) {
    t: Number -> t + index + item.qty,
    _ -> item
  }
}";
    client.open(URI, "lina", text).await;

    // A lambda parameter, not the header `var` it shadows.
    let (line, character) = position_of(text, "item.qty", 1);
    let definition = client
        .at("textDocument/definition", URI, line, character)
        .await;
    assert_eq!(
        definition["range"]["start"],
        json!({ "line": 3, "character": 13 })
    );
    assert_eq!(
        definition["range"]["end"],
        json!({ "line": 3, "character": 17 })
    );

    let (line, character) = position_of(text, "index + ", 1);
    let definition = client
        .at("textDocument/definition", URI, line, character)
        .await;
    assert_eq!(
        definition["range"]["start"],
        json!({ "line": 3, "character": 19 })
    );

    // A `do` block local and a pattern binding.
    let (line, character) = position_of(text, "total) {", 1);
    let definition = client
        .at("textDocument/definition", URI, line, character)
        .await;
    assert_eq!(
        definition["range"]["start"],
        json!({ "line": 4, "character": 6 })
    );
    let (line, character) = position_of(text, "t + index", 0);
    let definition = client
        .at("textDocument/definition", URI, line, character)
        .await;
    assert_eq!(
        definition["range"]["start"],
        json!({ "line": 7, "character": 4 })
    );

    // A field name is not a use of the parameter.
    let (line, character) = position_of(text, "price", 1);
    let definition = client
        .at("textDocument/definition", URI, line, character)
        .await;
    assert!(definition.is_null(), "{definition}");
}

#[tokio::test(flavor = "multi_thread")]
async fn completes_names_in_scope() {
    let mut client = Client::start().await;
    let text = "%lina 0.1
var rate = 2
---
payload map (order) -> do {
  var subtotal = order.price * rate
  var scale = (x: Number) -> x * 2
  ---
  s
}";
    client.open(URI, "lina", text).await;

    let (line, character) = position_of(
        text, "s
}", 1,
    );
    let result = client
        .at("textDocument/completion", URI, line, character)
        .await;
    let items = result.as_array().unwrap();
    let item = |label: &str| {
        items
            .iter()
            .find(|item| item["label"] == label)
            .unwrap_or_else(|| panic!("no completion {label}: {result}"))
    };
    assert_eq!(item("subtotal")["kind"], 6);
    assert_eq!(item("scale")["kind"], 3);
    assert_eq!(item("scale")["detail"], "scale(x: Number)");

    // Every name in scope without a prefix; nothing from inside the lambda
    // outside it.
    let (line, character) = position_of(
        text, "  s
", 2,
    );
    let result = client
        .at("textDocument/completion", URI, line, character)
        .await;
    let all = labels(&result);
    for name in ["order", "subtotal", "scale", "rate"] {
        assert!(all.iter().any(|label| label == name), "{name} in {all:?}");
    }
    let (line, character) = position_of(text, "payload map", 0);
    let result = client
        .at("textDocument/completion", URI, line, character)
        .await;
    assert!(!labels(&result).iter().any(|label| label == "order"));
}

#[tokio::test(flavor = "multi_thread")]
async fn goes_to_definitions_across_modules() {
    let dir = scratch_dir("definitions");
    std::fs::create_dir_all(dir.join("lib")).unwrap();
    let fees = "%lina 0.1\nvar rate = 3\nvar fee = (n) -> n * rate\n";
    std::fs::write(dir.join("lib").join("Fees.lina"), fees).unwrap();
    let mut client = Client::start().await;
    let fees_uri = file_uri(&dir.join("lib").join("Fees.lina"));

    // An open document wins over the file on disk.
    let helpers = dir.join("lib").join("Helpers.lina");
    let helpers_uri = file_uri(&helpers);
    client
        .open(
            &helpers_uri,
            "lina",
            "%lina 0.1\n\nvar shout = (s) -> upper(s)\n",
        )
        .await;
    let text = "%lina 0.1\nimport h from \"./lib/Helpers.lina\"\n---\nh.shout(\"a\")";
    let other = file_uri(&dir.join("other.lina"));
    client.open(&other, "lina", text).await;
    let definition = client.at("textDocument/definition", &other, 3, 3).await;
    assert_eq!(definition["uri"], helpers_uri);
    assert_eq!(definition["range"]["start"]["line"], 2);

    // A script that imports a module by its quoted path.
    let lina = dir.join("main.lina");
    let lina_uri = file_uri(&lina);
    let text = "%lina 0.1\nimport fees from \"./lib/Fees.lina\"\n---\nfees.fee(1)";
    client.open(&lina_uri, "lina", text).await;
    let (line, character) = position_of(text, "fee(1", 1);
    let definition = client
        .at("textDocument/definition", &lina_uri, line, character)
        .await;
    assert_eq!(definition["uri"], fees_uri);
    assert_eq!(definition["range"]["start"]["line"], 2);
    let _ = std::fs::remove_dir_all(&dir);
}

async fn code_actions(client: &mut Client, uri: &str, diagnostics: Value) -> Vec<Value> {
    let range = diagnostics
        .get(0)
        .map(|diagnostic| diagnostic["range"].clone())
        .unwrap_or_else(|| {
            json!({ "start": { "line": 0, "character": 0 }, "end": { "line": 99, "character": 0 } })
        });
    client
        .request(
            "textDocument/codeAction",
            json!({ "textDocument": { "uri": uri }, "range": range, "context": { "diagnostics": diagnostics } }),
        )
        .await
        .as_array()
        .cloned()
        .unwrap_or_default()
}

fn titles(actions: &[Value]) -> Vec<String> {
    actions
        .iter()
        .map(|action| action["title"].as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn offers_quick_fixes_for_unknown_names_and_missing_imports() {
    let mut client = Client::start().await;
    let uri = "file:///tmp/lina-lsp-tests/fix-typo.lina";
    let text = "%lina 0.1\nvar total = 1\n---\ntotl";
    client.open(uri, "lina", text).await;
    let diagnostics = client.diagnostics(uri).await;
    let actions = code_actions(&mut client, uri, json!(diagnostics)).await;
    assert!(
        titles(&actions).contains(&"Change to `total`".to_owned()),
        "{diagnostics:?} {:?}",
        titles(&actions)
    );

    let dir = scratch_dir("fixes");
    std::fs::write(
        dir.join("util.lina"),
        "%lina 0.1\nvar label = \"x\"\n---\nnull\n",
    )
    .unwrap();
    let uri = file_uri(&dir.join("main.lina"));
    let text = "%lina 0.1\n---\nutil.label";
    client.open(&uri, "lina", text).await;
    let actions = code_actions(&mut client, &uri, json!([])).await;
    let action = actions
        .iter()
        .find(|action| action["title"] == "Import `util` from \"./util.lina\"")
        .unwrap_or_else(|| panic!("{:?}", titles(&actions)));
    let edit = &action["edit"]["changes"][uri.as_str()][0];
    assert_eq!(edit["newText"], "import util from \"./util.lina\"\n");
    assert_eq!(edit["range"]["start"]["line"], 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread")]
async fn shows_inlay_hints_for_untyped_vars() {
    let mut client = Client::start().await;
    let all =
        json!({ "start": { "line": 0, "character": 0 }, "end": { "line": 99, "character": 0 } });
    let text = "%lina 0.1\nvar rate = 2\nvar name: String = \"a\"\nvar tags = [\"a\", \"b\"]\n---\ndo {\n  var n = rate + 1\n  ---\n  n\n}";
    client.open(URI, "lina", text).await;
    let hints = client
        .request(
            "textDocument/inlayHint",
            json!({ "textDocument": { "uri": URI }, "range": all }),
        )
        .await;
    let hints: Vec<(u64, u64, String)> = hints
        .as_array()
        .unwrap()
        .iter()
        .map(|hint| {
            (
                hint["position"]["line"].as_u64().unwrap(),
                hint["position"]["character"].as_u64().unwrap(),
                hint["label"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    assert_eq!(
        hints,
        [
            (1, 8, ": Number".to_owned()),
            (3, 8, ": Array<String>".to_owned()),
            // A `var` of a `do` block.
            (6, 7, ": Number".to_owned()),
        ]
    );

    let uri = "file:///tmp/lina-lsp-tests/hints.lina";
    let text = "%lina 0.1\nvar rate = 2\nvar label: String = \"a\"\n---\nrate";
    client.open(uri, "lina", text).await;
    let hints = client
        .request(
            "textDocument/inlayHint",
            json!({ "textDocument": { "uri": uri }, "range": all }),
        )
        .await;
    let hints = hints.as_array().unwrap();
    assert_eq!(hints.len(), 1, "{hints:?}");
    assert_eq!(hints[0]["position"], json!({ "line": 1, "character": 8 }));
    assert_eq!(hints[0]["label"], ": Number");
    assert_eq!(hints[0]["kind"], 1);
}

#[test]
fn diagnostics_read_modules_from_the_workspace_folders() {
    let folder = scratch_dir("workspace-folder");
    std::fs::create_dir_all(folder.join("acme")).unwrap();
    std::fs::write(
        folder.join("acme/Fees.lina"),
        "%lina 0.1\nexport var fee = (n) -> n / 50\n",
    )
    .unwrap();
    let script = scratch_dir("workspace-script").join("main.lina");
    let source = "%lina 0.1\nimport * from acme::Fees\n---\nfee(vars.amount)";
    let errors = |roots: &[std::path::PathBuf]| {
        crate::document_diagnostics(&script, source, roots)
            .into_iter()
            .filter(|d| d.severity == Some(tower_lsp::lsp_types::DiagnosticSeverity::ERROR))
            .count()
    };
    // As `lina check --path <folder>`: the module resolves, `vars` is an input.
    assert_eq!(errors(std::slice::from_ref(&folder)), 0);
    assert_eq!(errors(&[]), 1);
}

#[test]
fn diagnostics_read_modules_from_the_project_dependencies() {
    let dir = scratch_dir("project");
    std::fs::create_dir_all(dir.join("util/util")).unwrap();
    std::fs::write(
        dir.join("util/util/Twice.lina"),
        "%lina 0.1\nexport var twice = (n) -> n * 2\n",
    )
    .unwrap();
    std::fs::create_dir_all(dir.join("app/src")).unwrap();
    std::fs::write(
        dir.join("app/lina.toml"),
        "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[dependencies]\nutil = { path = \"../util\" }\n",
    )
    .unwrap();
    let script = dir.join("app/src/main.lina");
    let source = "%lina 0.1\nimport twice from util::Twice\n---\ntwice(21)";
    // `lina check app/src/main.lina` compiles it from the dependency.
    let errors: Vec<_> = crate::document_diagnostics(&script, source, &[])
        .into_iter()
        .filter(|d| d.severity == Some(tower_lsp::lsp_types::DiagnosticSeverity::ERROR))
        .collect();
    assert!(errors.is_empty(), "{errors:?}");
}
