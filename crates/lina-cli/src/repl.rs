//! `lina repl`: an interactive session.
//!
//! Each entry is an expression, which is run and printed, or a header
//! directive (`var`, `import`, `ns`, `type`, `output`, …), which is
//! kept for the following entries. A directive that declares a name
//! replaces an earlier one of the same name. An entry continues on the
//! next line while brackets are open or the line ends with `\`, `->`, `=`
//! or `,`; an empty line ends it.
//!
//! Commands start with `:`; `:help` lists them. With a terminal, lines are
//! edited with rustyline and kept in `~/.lina_history` (`LINA_HISTORY`
//! names another file; an empty value turns history off).

use std::io::{BufRead, IsTerminal, Write};
use std::path::{Path, PathBuf};

use clap::Args;
use lina::{Engine, Inputs, RunOptions};

use crate::diagnostics::{Diagnostic, Exit, codes};

#[derive(Debug, Clone, Args)]
pub struct ReplArgs {
    /// A script to load first, as with `:load`
    #[arg(value_name = "FILE")]
    pub file: Option<PathBuf>,
    /// Directories modules are imported from, separated by `:` (`;` or `:` on
    /// Windows). Repeatable.
    #[arg(long = "path", value_name = "DIR[:DIR...]")]
    pub path: Vec<String>,
}

const HELP: &str = "\
Enter an expression to run it, or a directive (var, import, ns, type, schema,
output, input) to keep it for later entries. Commands:
  :load FILE              Load a script: keep its header, run its body
  :input NAME FILE [MIME] Bind an input; the media type defaults from the extension
  :inputs                 List the inputs
  :type EXPR              Run EXPR and print the type of its value
  :output MIME            Set the output format (default application/lina)
  :show                   Print the script that entries run in
  :reset                  Clear the header and the inputs
  :help                   Show this help
  :quit                   Leave (also Ctrl-D)";

/// A header entry: a directive, or the header of a loaded file.
struct Declaration {
    /// The name it declares, to replace it on redefinition.
    name: Option<String>,
    text: String,
}

struct Input {
    name: String,
    bytes: Vec<u8>,
    mime: String,
}

pub struct Session {
    roots: Vec<PathBuf>,
    header: Vec<Declaration>,
    inputs: Vec<Input>,
    output: String,
}

/// What one entry printed: the result, or an error message.
pub enum Reply {
    Output(String),
    Error(String),
    Quiet,
    Quit,
}

impl Session {
    pub fn new(roots: Vec<PathBuf>) -> Session {
        Session {
            roots,
            header: Vec::new(),
            inputs: Vec::new(),
            output: "application/lina".to_owned(),
        }
    }

    fn engine(&self) -> Engine {
        if self.roots.is_empty() {
            Engine::new()
        } else {
            Engine::with_module_roots(self.roots.clone())
        }
    }

    /// The script an entry runs in, with `body` after `---`.
    fn script(&self, body: &str) -> String {
        let mut text = "%lina 0.1\n".to_owned();
        // A loaded file's header may hold its own `output` line.
        let declares_output = self.header.iter().any(|declaration| {
            declaration.name.as_deref() == Some("output")
                || declaration
                    .text
                    .lines()
                    .any(|line| line.trim_start().starts_with("output "))
        });
        if !declares_output {
            text.push_str(&format!("output {}\n", self.output));
        }
        for declaration in &self.header {
            text.push_str(&declaration.text);
            text.push('\n');
        }
        text.push_str("---\n");
        text.push_str(body);
        text
    }

    fn run(&self, body: &str) -> Result<lina::Output, String> {
        let source = self.script(body);
        let script = self
            .engine()
            .compile_named(&source, "repl")
            .map_err(|error| lina::render(&error, Some(&source)))?;
        script
            .run(self.run_inputs(), &self.options())
            .map_err(|error| lina::render(&error, Some(&source)))
    }

    fn run_inputs(&self) -> Inputs<'_> {
        let mut inputs = Inputs::new();
        for input in &self.inputs {
            inputs = inputs.bytes(
                input.name.clone(),
                input.bytes.as_slice(),
                Some(&input.mime),
            );
        }
        inputs
    }

    fn options(&self) -> RunOptions {
        RunOptions {
            host: std::sync::Arc::new(lina::StandardHost::default()),
            time_zone: lina::system_time_zone(),
            ..RunOptions::default()
        }
    }

    /// Handles one complete entry.
    pub fn entry(&mut self, entry: &str) -> Reply {
        let trimmed = entry.trim();
        if trimmed.is_empty() {
            return Reply::Quiet;
        }
        if let Some(command) = trimmed.strip_prefix(':') {
            return self.command(command);
        }
        if let Some(name) = self.directive_name(trimmed) {
            return self.declare(name, trimmed.to_owned());
        }
        match self.run(trimmed) {
            Ok(output) => Reply::Output(String::from_utf8_lossy(&output.bytes).into_owned()),
            Err(message) => Reply::Error(message),
        }
    }

    /// The name a directive declares (`output` for `output`), or `None`
    /// when the entry is not a directive.
    fn directive_name(&self, entry: &str) -> Option<String> {
        let mut words = entry.split_whitespace();
        let mut first = words.next()?;
        if first == "export" || first == "private" {
            first = words.next()?;
        }
        let keywords: &[&str] = &["var", "import", "ns", "type", "schema", "input", "output"];
        if first.starts_with('@') || !keywords.contains(&first) {
            return None;
        }
        // `var x = …` is a directive; `var` alone is not an expression either.
        let name = match first {
            "output" => "output".to_owned(),
            "import" => format!("import {}", entry.trim()),
            _ => words
                .next()
                .unwrap_or_default()
                .split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '$'))
                .next()
                .unwrap_or_default()
                .to_owned(),
        };
        Some(format!("{first} {name}"))
    }

    fn declare(&mut self, name: String, text: String) -> Reply {
        let key = name
            .strip_prefix("output ")
            .map_or(name.clone(), |_| "output".to_owned());
        let previous: Vec<usize> = self
            .header
            .iter()
            .enumerate()
            .filter(|(_, declaration)| declaration.name.as_deref() == Some(key.as_str()))
            .map(|(index, _)| index)
            .collect();
        let mut candidate: Vec<Declaration> = self
            .header
            .iter()
            .enumerate()
            .filter(|(index, _)| !previous.contains(index))
            .map(|(_, declaration)| Declaration {
                name: declaration.name.clone(),
                text: declaration.text.clone(),
            })
            .collect();
        candidate.push(Declaration {
            name: Some(key),
            text,
        });
        let saved = std::mem::replace(&mut self.header, candidate);
        // A directive is kept only when the header still compiles.
        let source = self.script("null");
        match self.engine().compile_named(&source, "repl") {
            Ok(_) => Reply::Quiet,
            Err(error) => {
                self.header = saved;
                Reply::Error(lina::render(&error, Some(&source)))
            }
        }
    }

    fn command(&mut self, command: &str) -> Reply {
        let (name, rest) = command
            .split_once(char::is_whitespace)
            .map_or((command, ""), |(name, rest)| (name, rest.trim()));
        match name {
            "q" | "quit" | "exit" => Reply::Quit,
            "h" | "help" | "?" => Reply::Output(HELP.to_owned()),
            "load" | "l" => self.load(Path::new(rest)),
            "input" | "i" => self.input(rest),
            "inputs" => Reply::Output(
                self.inputs
                    .iter()
                    .map(|input| {
                        format!(
                            "{} ({}, {} bytes)",
                            input.name,
                            input.mime,
                            input.bytes.len()
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n"),
            ),
            "type" | "t" => match self.run_value(rest) {
                Ok(value) => Reply::Output(lina::value_type(&value)),
                Err(message) => Reply::Error(message),
            },
            "output" | "o" if !rest.is_empty() => {
                self.output = if rest.contains('/') {
                    rest.to_owned()
                } else {
                    match lina::mime_for_extension(rest) {
                        Some(mime) => mime.to_owned(),
                        None => return Reply::Error(format!("unknown format `{rest}`")),
                    }
                };
                Reply::Quiet
            }
            "show" => Reply::Output(self.script("…")),
            "reset" => {
                self.header.clear();
                self.inputs.clear();
                Reply::Quiet
            }
            _ => Reply::Error(format!("unknown command `:{name}`; try :help")),
        }
    }

    /// Runs an expression and returns its value, for `:type`.
    fn run_value(&self, body: &str) -> Result<lina::Value, String> {
        if body.is_empty() {
            return Err(":type needs an expression".to_owned());
        }
        let source = self.script(body);
        let script = self
            .engine()
            .compile_named(&source, "repl")
            .map_err(|error| lina::render(&error, Some(&source)))?;
        let options = self.options();
        let values = script
            .read_inputs(self.run_inputs(), &options)
            .map_err(|error| lina::render(&error, Some(&source)))?;
        script
            .evaluate(&values, &options)
            .map_err(|error| lina::render(&error, Some(&source)))
    }

    fn input(&mut self, rest: &str) -> Reply {
        let Some((name, file)) = rest.split_once(char::is_whitespace) else {
            return Reply::Error("usage: :input NAME FILE [MIME]".to_owned());
        };
        let file = file.trim();
        // Keep backslashes in Windows paths. Quotes separate a path with
        // spaces from its optional media type.
        let (path, mime) = match file.chars().next() {
            Some(quote @ ('"' | '\'')) => {
                let Some((path, rest)) = file[1..].split_once(quote) else {
                    return Reply::Error("unterminated quote in input path".to_owned());
                };
                (path, (!rest.trim().is_empty()).then(|| rest.trim()))
            }
            _ if Path::new(file).is_file() => (file, None),
            _ => file
                .rsplit_once(char::is_whitespace)
                .map_or((file, None), |(path, mime)| (path.trim_end(), Some(mime))),
        };
        let bytes = match std::fs::read(path) {
            Ok(bytes) => bytes,
            Err(error) => return Reply::Error(format!("cannot read {path}: {error}")),
        };
        let mime = match mime {
            Some(mime) if mime.contains('/') => mime.to_owned(),
            Some(extension) => match lina::mime_for_extension(extension.trim_start_matches('.')) {
                Some(mime) => mime.to_owned(),
                None => return Reply::Error(format!("unknown format `{extension}`")),
            },
            None => Path::new(path)
                .extension()
                .and_then(|extension| extension.to_str())
                .and_then(lina::mime_for_extension)
                .unwrap_or("application/json")
                .to_owned(),
        };
        self.inputs.retain(|input| input.name != name);
        self.inputs.push(Input {
            name: name.to_owned(),
            bytes,
            mime,
        });
        Reply::Quiet
    }

    /// `:load FILE`: keeps the file's header and runs its body.
    fn load(&mut self, path: &Path) -> Reply {
        let source = match std::fs::read_to_string(path) {
            Ok(source) => source,
            Err(error) => return Reply::Error(format!("cannot read {}: {error}", path.display())),
        };
        let mut header = String::new();
        let mut body = None;
        let mut lines = source.lines();
        for line in lines.by_ref() {
            if line.trim() == "---" {
                body = Some(lines.by_ref().collect::<Vec<_>>().join("\n"));
                break;
            }
            let directive = line.trim_start();
            if directive.starts_with("%lina") {
                continue;
            }
            header.push_str(line);
            header.push('\n');
        }
        if let Some(dir) = path.parent().filter(|dir| !dir.as_os_str().is_empty())
            && !self.roots.iter().any(|root| root == dir)
        {
            self.roots.push(dir.to_path_buf());
        }
        // The dependencies of the project the file is in, as `lina run`
        // finds them.
        match crate::fetch::with_project_roots(path, &self.roots) {
            Ok(roots) => {
                for root in roots {
                    if !self.roots.contains(&root) {
                        self.roots.push(root);
                    }
                }
            }
            Err(error) => return Reply::Error(error),
        }
        let declares_output = header
            .lines()
            .any(|line| line.trim_start().starts_with("output "));
        self.header.retain(|declaration| {
            !(declares_output && declaration.name.as_deref() == Some("output"))
        });
        if !header.trim().is_empty() {
            match self.declare(
                format!("load {}", path.display()),
                header.trim_end().to_owned(),
            ) {
                Reply::Quiet => {}
                other => return other,
            }
            if declares_output {
                // Mark the loaded header as the output declaration.
                if let Some(last) = self.header.last_mut() {
                    last.name = Some("output".to_owned());
                }
            }
        }
        match body {
            Some(body) if !body.trim().is_empty() => self.entry(&body),
            _ => Reply::Quiet,
        }
    }
}

/// Whether `text` is an incomplete entry: open brackets, or a last line
/// that ends with `\`, `->`, `=` or `,`.
pub fn incomplete(text: &str) -> bool {
    let mut depth: i64 = 0;
    let mut chars = text.chars().peekable();
    let mut quote: Option<char> = None;
    while let Some(c) = chars.next() {
        match quote {
            Some(q) => {
                if c == '\\' {
                    chars.next();
                } else if c == q {
                    quote = None;
                }
            }
            None => match c {
                '"' | '\'' | '`' => quote = Some(c),
                '/' if chars.peek() == Some(&'/') => {
                    // A line comment: skip to the end of the line.
                    for next in chars.by_ref() {
                        if next == '\n' {
                            break;
                        }
                    }
                }
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' => depth -= 1,
                _ => {}
            },
        }
    }
    let last = text.trim_end();
    depth > 0
        || quote.is_some()
        || last.ends_with('\\')
        || last.ends_with("->")
        || last.ends_with('=')
        || last.ends_with(',')
}

pub fn main(args: ReplArgs) -> Exit {
    let mut session = Session::new(crate::cli::module_roots(&args.path));
    let interactive = std::io::stdin().is_terminal();
    // Without a terminal, the session fails (exit 1) when an entry failed,
    // so scripted sessions can be checked.
    let mut failed = false;
    if let Some(file) = &args.file {
        let reply = print_reply(session.entry(&format!(":load {}", file.display())));
        failed |= matches!(reply, Reply::Error(_));
    }
    if interactive {
        outln!(
            "Lina {} REPL; :help for commands, :quit to leave",
            env!("CARGO_PKG_VERSION")
        );
        interactive_loop(&mut session);
        return Exit::Ok;
    }
    let stdin = std::io::stdin();
    let mut lines = stdin.lock().lines();
    // A line that cannot be read (not UTF-8) ends the session as an input
    // error; the entry it was part of does not run.
    let mut unreadable = None;
    loop {
        let entry = read_entry(|_| match lines.next()? {
            Ok(line) => Some(line),
            Err(error) => {
                unreadable = Some(error);
                None
            }
        });
        if let Some(error) = unreadable {
            Diagnostic::cli(
                codes::INPUT,
                Exit::Input,
                format!("cannot read standard input: {error}"),
            )
            .eprint(Default::default());
            return Exit::Input;
        }
        let Some(entry) = entry else { break };
        match print_reply(session.entry(&entry)) {
            Reply::Quit => break,
            Reply::Error(_) => failed = true,
            Reply::Output(_) | Reply::Quiet => {}
        }
    }
    if failed { Exit::Script } else { Exit::Ok }
}

/// Reads lines with `next(prompt)` until the entry is complete.
fn read_entry(mut next: impl FnMut(&str) -> Option<String>) -> Option<String> {
    let mut entry = String::new();
    loop {
        let prompt = if entry.is_empty() { "lina> " } else { "....> " };
        let line = match next(prompt) {
            Some(line) => line,
            None if entry.is_empty() => return None,
            None => return Some(entry),
        };
        if !entry.is_empty() && line.trim().is_empty() {
            return Some(entry);
        }
        let continued = line.trim_end().ends_with('\\');
        let line = line.trim_end().strip_suffix('\\').unwrap_or(&line);
        if !entry.is_empty() {
            entry.push('\n');
        }
        entry.push_str(line);
        if entry.trim_start().starts_with(':') || (!continued && !incomplete(&entry)) {
            return Some(entry);
        }
    }
}

fn history_file() -> Option<PathBuf> {
    match std::env::var_os("LINA_HISTORY") {
        Some(path) if path.is_empty() => None,
        Some(path) => Some(PathBuf::from(path)),
        None => std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".lina_history")),
    }
}

fn interactive_loop(session: &mut Session) {
    let mut editor = match rustyline::DefaultEditor::new() {
        Ok(editor) => editor,
        Err(error) => {
            eprintln!("cannot start the line editor: {error}");
            return;
        }
    };
    let history = history_file();
    if let Some(path) = &history {
        let _ = editor.load_history(path);
    }
    loop {
        let mut interrupted = false;
        let entry = read_entry(|prompt| match editor.readline(prompt) {
            Ok(line) => Some(line),
            Err(rustyline::error::ReadlineError::Interrupted) => {
                interrupted = true;
                None
            }
            Err(_) => None,
        });
        if interrupted {
            // Ctrl-C drops the current entry.
            continue;
        }
        let Some(entry) = entry else { break };
        if !entry.trim().is_empty() {
            let _ = editor.add_history_entry(entry.as_str());
        }
        if matches!(print_reply(session.entry(&entry)), Reply::Quit) {
            break;
        }
    }
    if let Some(path) = &history {
        let _ = editor.save_history(path);
    }
}

fn print_reply(reply: Reply) -> Reply {
    match &reply {
        Reply::Output(text) => {
            let mut out = std::io::stdout().lock();
            let _ = writeln!(out, "{text}");
            let _ = out.flush();
        }
        Reply::Error(message) => eprintln!("{}", message.trim_end()),
        Reply::Quiet | Reply::Quit => {}
    }
    reply
}

#[cfg(test)]
mod tests {
    use super::*;

    fn output(reply: Reply) -> String {
        match reply {
            Reply::Output(text) => text,
            Reply::Error(message) => panic!("error: {message}"),
            Reply::Quiet => "<quiet>".to_owned(),
            Reply::Quit => "<quit>".to_owned(),
        }
    }

    #[test]
    fn keeps_directives_and_runs_expressions() {
        let mut session = Session::new(Vec::new());
        assert_eq!(output(session.entry("var x = 20")), "<quiet>");
        assert_eq!(output(session.entry("var twice = (n) -> n * 2")), "<quiet>");
        assert_eq!(output(session.entry("twice(x) + 2")), "42");
        // A redefinition replaces the earlier `var x`.
        assert_eq!(output(session.entry("var x = 1")), "<quiet>");
        assert_eq!(output(session.entry("twice(x)")), "2");
        assert_eq!(output(session.entry("output application/json")), "<quiet>");
        assert_eq!(output(session.entry("{a: x}")), "{\n  \"a\": 1\n}");
        assert!(matches!(session.entry("var = "), Reply::Error(_)));
        assert!(matches!(session.entry("1 +"), Reply::Error(_)));
    }

    #[test]
    fn types_and_inputs() {
        let dir = std::env::temp_dir().join(format!("lina-repl-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let input = dir.join("customer orders.json");
        std::fs::write(&input, r#"[{"id": 1, "tag": null}]"#).unwrap();
        let mut session = Session::new(Vec::new());
        assert_eq!(
            output(session.entry(&format!(":input payload {}", input.display()))),
            "<quiet>"
        );
        for command in [
            format!(r#":input payload "{}" application/json"#, input.display()),
            format!(":input payload '{}' json", input.display()),
            format!(":input payload {} json", input.display()),
        ] {
            assert_eq!(output(session.entry(&command)), "<quiet>");
        }
        assert!(matches!(
            session.entry(":input payload 'broken"),
            Reply::Error(_)
        ));
        assert_eq!(
            output(session.entry(":type payload")),
            "Array<{id: Number, tag: Null}>"
        );
        assert!(output(session.entry(":inputs")).starts_with("payload (application/json"));
        let script = dir.join("lib.lina");
        std::fs::write(
            &script,
            "%lina 0.1\nvar base = 40\n---\nbase + sizeOf(payload)",
        )
        .unwrap();
        assert_eq!(
            output(session.entry(&format!(":load {}", script.display()))),
            "41"
        );
        assert_eq!(output(session.entry("base + 2")), "42");
        // A loaded file's own `output` line replaces the session's.
        let with_output = dir.join("out.lina");
        std::fs::write(
            &with_output,
            "%lina 0.1\noutput application/json indent=false\nvar more = 1\n---\n[more]",
        )
        .unwrap();
        assert_eq!(
            output(session.entry(&format!(":load {}", with_output.display()))),
            "[1]"
        );
        assert_eq!(output(session.entry("{a: more}")), "{\"a\":1}");
        assert_eq!(output(session.entry(":reset")), "<quiet>");
        assert!(matches!(session.entry("base"), Reply::Error(_)));
        assert!(matches!(session.entry(":nope"), Reply::Error(_)));
        assert!(matches!(session.entry(":quit"), Reply::Quit));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn reads_multi_line_entries() {
        assert!(incomplete("payload map (item) ->"));
        assert!(incomplete("{ a: 1,"));
        assert!(incomplete("var f = (x) ->"));
        assert!(!incomplete("\"(\" ++ \")\""));
        assert!(!incomplete("[1, 2] // (open"));
        let mut lines = vec!["[1,", "2] map ($ + 1)", "next"].into_iter();
        let entry = read_entry(|_| lines.next().map(str::to_owned)).unwrap();
        assert_eq!(entry, "[1,\n2] map ($ + 1)");
        let mut lines = vec!["{ a: 1,", "", "x"].into_iter();
        assert_eq!(
            read_entry(|_| lines.next().map(str::to_owned)).unwrap(),
            "{ a: 1,"
        );
        let mut lines = vec!["1 + \\", "2"].into_iter();
        assert_eq!(
            read_entry(|_| lines.next().map(str::to_owned)).unwrap(),
            "1 + \n2"
        );
    }
}
