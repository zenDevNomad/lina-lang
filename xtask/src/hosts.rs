//! `xtask hosts`: runs the Lina corpus (`tests/corpus`) through each
//! embedding host and judges every case as `xtask corpus` judges the CLI.
//!
//! A host is a runner in the host's own language under
//! `tests/hosts/runners/`, started once for all cases. The driver writes one
//! JSON request per line to its standard input and reads one JSON response
//! per line from its standard output, a case at a time:
//!
//! ```text
//! {"id": "strings/upper-null", "dir": "/abs/case/dir", "name": "script.lina",
//!  "script": "%lina 0.1 ...", "inputs": [{"name": "payload", "file": "payload.json",
//!  "mime": "application/json"}], "params": [["k", "v"]],
//!  "roots": ["/abs/case/dir", "/abs/case/dir/modules"],
//!  "limits": {"maxCollectionLen": 1000, "timeoutMs": 20}, "stream": false}
//! {"id": "strings/upper-null", "out": "<output bytes in base64>"}
//! {"id": "strings/upper-null", "code": "LR001", "rendered": "error[LR001]: ..."}
//! ```
//!
//! The runner reads the input files (relative to `dir`) itself, gives them
//! the media type the CLI gives them (from the extension), passes the params
//! as the `params` input and `roots` as the module roots, and compiles the
//! script under the name `script.lina`, as `lina run -f script.lina` does. A
//! script given as text has no directory, so the case's directory is the
//! first root, standing in for the script's directory that `lina run` reads
//! quoted imports and schemas from; its `modules` directory, which the CLI
//! gets as `--path modules`, is the second. A matrix case runs with no
//! inputs and no roots in an empty directory. The rendered error is judged
//! by its first `error[CODE]:` line, exactly as the CLI's standard error is.
//!
//! `limits` holds the limits the case's flags set (`--max-items=1000` is
//! `maxCollectionLen`), in the names of [`LIMITS`], which the runner passes
//! through its host's run options; `stream` asks for the host's streaming
//! API, with `payload` read from a stream (`--stream`). The runner shows what
//! the script logs, as `lina run` does, so a logged value is written within
//! the limits as on the command line.
//!
//! A case the host cannot run by design (a time limit on the playground
//! engine, `--stream` on a host without a streaming
//! API) is not applicable. A runner that crashes or gives no result within
//! the time limit fails the case and is started again for the rest. Every
//! applicable case must pass except those listed, with a reason, in
//! `tests/hosts/<host>.txt`; a listed case that passes fails the run too, so
//! the list can only shrink.

use std::collections::BTreeMap;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use base64::Engine as _;
use serde_json::{Value, json};

use crate::corpus::{self, Case, Outcome, Script};

const KNOWN: &str = "tests/hosts";
const RUNNERS: &str = "tests/hosts/runners";
/// The environment of every runner, as `xtask corpus` pins it for the CLI.
const PINNED_ENV: [(&str, &str); 3] = [
    ("LANG", "en_US.UTF-8"),
    ("LC_ALL", "en_US.UTF-8"),
    ("TZ", "UTC"),
];
/// A runner that crashes this often is broken, not the cases.
const MAX_RESTARTS: usize = 200;

struct Host {
    name: &'static str,
    about: &'static str,
    /// The time a case may take before the runner is stopped.
    timeout: Duration,
    /// Whether the host has a clock, so a run can have a time limit.
    clock: bool,
    /// Whether the host has a streaming API (`--stream`).
    stream: bool,
}

/// The limit flags of `lina run` and the names under which a request
/// passes them; a size or duration flag is passed in bytes or
/// milliseconds.
const LIMITS: [(&str, &str); 8] = [
    ("--max-depth=", "maxCallDepth"),
    ("--max-steps=", "maxSteps"),
    ("--max-string-size=", "maxStringBytes"),
    ("--max-items=", "maxCollectionLen"),
    ("--max-output-size=", "maxOutputBytes"),
    ("--max-json-depth=", "maxJsonDepth"),
    ("--max-memory=", "maxMemoryBytes"),
    ("--timeout=", "timeoutMs"),
];

const HOSTS: [Host; 5] = [
    Host {
        name: "node",
        about: "the Node.js binding (bindings/node)",
        timeout: Duration::from_secs(30),
        clock: true,
        stream: false,
    },
    Host {
        name: "python",
        about: "the Python binding (bindings/python)",
        timeout: Duration::from_secs(30),
        clock: true,
        stream: false,
    },
    Host {
        name: "wasm",
        about: "the playground's WebAssembly engine (crates/lina-wasm) in Node.js",
        timeout: Duration::from_secs(60),
        clock: false,
        stream: false,
    },
    Host {
        name: "java",
        about: "lina-java on its FFM backend (bindings/java)",
        timeout: Duration::from_secs(30),
        clock: true,
        stream: true,
    },
    Host {
        name: "java-wasm",
        about: "lina-java on its WebAssembly backend (bindings/java-wasm)",
        timeout: Duration::from_secs(120),
        clock: true,
        stream: true,
    },
];

struct Options {
    hosts: Vec<String>,
    areas: Vec<String>,
    filters: Vec<String>,
    messages: bool,
    verbose: bool,
}

/// What a host did with a case.
enum Verdict {
    Pass,
    NotApplicable,
    Fail(String, Vec<String>),
}

pub fn hosts(mut args: impl Iterator<Item = String>) -> Result<()> {
    let mut options = Options {
        hosts: Vec::new(),
        areas: Vec::new(),
        filters: Vec::new(),
        messages: true,
        verbose: false,
    };
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--host" => options
                .hosts
                .push(args.next().context("--host needs a value")?),
            "--area" => options
                .areas
                .push(args.next().context("--area needs a value")?),
            "--case" => options
                .filters
                .push(args.next().context("--case needs a value")?),
            "--no-messages" => options.messages = false,
            "--verbose" | "-v" => options.verbose = true,
            other => bail!("unknown option `{other}`"),
        }
    }
    for name in &options.hosts {
        if !HOSTS.iter().any(|host| host.name == name) {
            let names: Vec<_> = HOSTS.iter().map(|host| host.name).collect();
            bail!("unknown host `{name}`; the hosts are {}", names.join(", "));
        }
    }
    let root = crate::repo_root();
    let all = corpus::discover(&root.join(corpus::CORPUS))?;
    let selected: Vec<&Case> = all
        .iter()
        .filter(|case| {
            (options.areas.is_empty() || options.areas.contains(&case.area))
                && (options.filters.is_empty()
                    || options
                        .filters
                        .iter()
                        .any(|text| case.id.contains(text.as_str())))
        })
        .collect();
    if selected.is_empty() {
        bail!("no corpus cases selected");
    }
    let scratch = std::env::temp_dir().join(format!("lina-hosts-{}", std::process::id()));
    fs::create_dir_all(scratch.join("matrix"))?;
    let requests = selected
        .iter()
        .map(|case| request(case, &scratch.join("matrix")))
        .collect::<Result<Vec<_>>>()?;

    let mut rows = Vec::new();
    let mut broken = 0;
    for host in HOSTS.iter() {
        let named = options.hosts.iter().any(|name| name == host.name);
        if !options.hosts.is_empty() && !named {
            continue;
        }
        let Some(command) = prepare(host, named, &scratch)? else {
            continue;
        };
        let known = known_differences(host, &all)?;
        eprintln!(
            "xtask> running {} corpus cases through {}",
            selected.len(),
            host.about
        );
        let verdicts = run_host(host, command, &selected, &requests, &scratch, &options)?;

        let mut tally = [0usize; 4];
        let mut new = Vec::new();
        let mut fixed = Vec::new();
        for (case, verdict) in selected.iter().zip(&verdicts) {
            match verdict {
                Verdict::NotApplicable => tally[2] += 1,
                Verdict::Pass => {
                    tally[0] += 1;
                    tally[1] += 1;
                    if let Some(reason) = known.get(&case.id) {
                        fixed.push((&case.id, reason));
                    }
                }
                Verdict::Fail(detail, diff) => {
                    tally[0] += 1;
                    tally[3] += 1;
                    match known.get(&case.id) {
                        None => new.push((&case.id, detail, diff)),
                        Some(reason) if options.verbose => {
                            println!("  known {}: {detail} ({reason})", case.id)
                        }
                        Some(_) => {}
                    }
                }
            }
        }
        for (id, detail, diff) in &new {
            println!("  FAIL {id}: {detail}");
            if options.verbose {
                for line in diff.iter() {
                    println!("      {line}");
                }
            }
        }
        for (id, reason) in &fixed {
            println!(
                "  PASS {id}: listed as differing ({reason}); remove it from {KNOWN}/{}.txt",
                host.name
            );
        }
        broken += new.len() + fixed.len();
        rows.push((host.name, tally, new.len()));
    }
    let _ = fs::remove_dir_all(&scratch);
    if rows.is_empty() {
        bail!("no host could run");
    }
    println!(
        "{:<10} {:>7} {:>7} {:>7} {:>7} {:>7}",
        "host", "run", "pass", "n/a", "known", "new"
    );
    for (name, [run, pass, na, fail], new) in &rows {
        println!(
            "{name:<10} {run:>7} {pass:>7} {na:>7} {:>7} {new:>7}",
            fail - new
        );
    }
    if broken > 0 {
        bail!("{broken} host results differ from {KNOWN}/");
    }
    eprintln!("xtask> hosts: every host gives the CLI's results, apart from the known differences");
    Ok(())
}

/// The request line for a case; matrix cases run in `matrix`, an empty
/// directory.
fn request(case: &Case, matrix: &Path) -> Result<String> {
    let value = match &case.script {
        Script::Dir {
            dir,
            inputs,
            params,
            flags,
            modules,
        } => {
            let script = fs::read_to_string(dir.join(corpus::SCRIPT))
                .with_context(|| format!("reading {}", dir.display()))?;
            let inputs: Vec<Value> = inputs
                .iter()
                .map(|(name, file)| {
                    let mime = Path::new(file)
                        .extension()
                        .and_then(|extension| extension.to_str())
                        .and_then(lina::mime_for_extension);
                    json!({"name": name, "file": file, "mime": mime})
                })
                .collect();
            let mut roots = vec![dir.clone()];
            if *modules {
                roots.push(dir.join(corpus::MODULES));
            }
            json!({
                "id": case.id,
                "dir": dir,
                "name": corpus::SCRIPT,
                "script": script,
                "inputs": inputs,
                "params": params,
                "roots": roots,
                "limits": limits(flags).with_context(|| format!("{}: flags", case.id))?,
                "stream": flags.iter().any(|flag| flag == "--stream"),
            })
        }
        Script::Text(script) => json!({
            "id": case.id,
            "dir": matrix,
            "name": corpus::SCRIPT,
            "script": script,
            "inputs": [],
            "params": [],
            "roots": [],
            "limits": {},
            "stream": false,
        }),
    };
    Ok(ascii(&value.to_string()))
}

/// The limits a case's flags set, by their names in [`LIMITS`].
pub(crate) fn limits(flags: &[String]) -> Result<serde_json::Map<String, Value>> {
    let mut limits = serde_json::Map::new();
    for flag in flags {
        let Some((value, name)) = LIMITS
            .iter()
            .find_map(|(prefix, name)| Some((flag.strip_prefix(prefix)?, *name)))
        else {
            continue;
        };
        let number = match name {
            "maxStringBytes" | "maxOutputBytes" | "maxMemoryBytes" => size(value)?,
            "timeoutMs" => milliseconds(value)?,
            _ => value
                .parse()
                .with_context(|| format!("`{flag}` is not a whole number"))?,
        };
        limits.insert(name.to_owned(), json!(number));
    }
    Ok(limits)
}

/// A size as `lina run` reads it: bytes, or with a `K`, `M` or `G` suffix.
fn size(text: &str) -> Result<u64> {
    let split = text
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(text.len());
    let (number, unit) = text.split_at(split);
    let number: u64 = number
        .parse()
        .with_context(|| format!("the size `{text}`"))?;
    let factor: u64 = match unit.to_ascii_uppercase().as_str() {
        "" | "B" => 1,
        "K" | "KB" | "KIB" => 1 << 10,
        "M" | "MB" | "MIB" => 1 << 20,
        "G" | "GB" | "GIB" => 1 << 30,
        _ => bail!("the size `{text}` has an unknown unit"),
    };
    number
        .checked_mul(factor)
        .with_context(|| format!("the size `{text}` is too large"))
}

/// A duration as `lina run` reads it (`500ms`, `10s`, `2m`, or seconds), in
/// whole milliseconds, at least 1.
fn milliseconds(text: &str) -> Result<u64> {
    let split = text
        .find(|c: char| !c.is_ascii_digit() && c != '.')
        .unwrap_or(text.len());
    let (number, unit) = text.split_at(split);
    let number: f64 = number
        .parse()
        .with_context(|| format!("the duration `{text}`"))?;
    let factor = match unit {
        "ms" => 1.0,
        "" | "s" => 1e3,
        "m" | "min" => 60e3,
        "h" => 3600e3,
        _ => bail!("the duration `{text}` has an unknown unit"),
    };
    Ok(((number * factor).ceil() as u64).max(1))
}

/// JSON text with every character outside ASCII escaped, so that no runner
/// splits a request at a character its line reader takes for a line break
/// (Node's `readline` breaks at U+2028).
fn ascii(json: &str) -> String {
    let mut out = String::with_capacity(json.len());
    for c in json.chars() {
        if c.is_ascii() {
            out.push(c);
        } else {
            let mut units = [0u16; 2];
            for unit in c.encode_utf16(&mut units) {
                out.push_str(&format!("\\u{unit:04x}"));
            }
        }
    }
    out
}

/// Builds what the host needs and returns the command that starts its
/// runner, or `None` when the host's tools are missing and it was not asked
/// for by name.
fn prepare(host: &Host, named: bool, scratch: &Path) -> Result<Option<Command>> {
    let root = crate::repo_root();
    let runners = root.join(RUNNERS);
    let missing = |tool: &str| -> Result<Option<Command>> {
        if named {
            bail!("the {} host needs `{tool}`", host.name);
        }
        crate::skip_check(
            &format!("the {} host", host.name),
            &format!("`{tool}` is not installed"),
        )?;
        Ok(None)
    };
    let command = match host.name {
        "node" => {
            if !crate::tool_available("node", "--version") {
                return missing("node");
            }
            let binding = root.join("bindings/node");
            crate::run(&binding, "node", &["scripts/build.js"])?;
            let mut command = Command::new("node");
            command.arg(runners.join("node.js")).arg(binding);
            command
        }
        "python" => {
            if !crate::tool_available("python3", "--version") {
                return missing("python3");
            }
            let package = build_python(scratch)?;
            let mut command = Command::new("python3");
            command.arg(runners.join("python.py")).arg(package);
            command
        }
        "wasm" => {
            if !crate::tool_available("node", "--version") {
                return missing("node");
            }
            let module = crate::playground::build_engine()?;
            let mut command = Command::new("node");
            command.arg(runners.join("wasm.mjs")).arg(module);
            command
        }
        "java" | "java-wasm" => {
            if !crate::tool_available("mvn", "-v") {
                return missing("mvn");
            }
            let jdk = crate::java::find_jdk()?;
            let classpath = build_java(&jdk, scratch)?;
            let mut command = Command::new(jdk.home.join("bin").join("java"));
            if host.name == "java" {
                command.arg("--enable-native-access=ALL-UNNAMED");
            } else {
                // One instance: the runner runs a case at a time.
                command.arg("-Dlina.wasm.instances=1");
            }
            command
                .arg("-cp")
                .arg(classpath)
                .arg(runners.join("Runner.java"))
                .arg(if host.name == "java" { "ffm" } else { "wasm" });
            command
        }
        other => bail!("no runner for the host `{other}`"),
    };
    Ok(Some(command))
}

/// Builds the Python extension with cargo and puts it next to the `lina`
/// package's Python files in a directory of its own, which it returns.
pub(crate) fn build_python(scratch: &Path) -> Result<PathBuf> {
    let root = crate::repo_root();
    crate::run(
        root,
        "cargo",
        &[
            "build",
            "-q",
            "--release",
            "--locked",
            "--manifest-path",
            "bindings/python/Cargo.toml",
        ],
    )?;
    let target = match std::env::var_os("CARGO_TARGET_DIR") {
        Some(dir) => root.join(dir),
        None => root.join("bindings/python/target"),
    };
    let library = if cfg!(target_os = "macos") {
        "lib_lina.dylib"
    } else if cfg!(windows) {
        "_lina.dll"
    } else {
        "lib_lina.so"
    };
    let package = scratch.join("python");
    let lina = package.join("lina");
    fs::create_dir_all(&lina)?;
    for entry in fs::read_dir(root.join("bindings/python/python/lina"))? {
        let path = entry?.path();
        if path.is_file() {
            fs::copy(&path, lina.join(path.file_name().context("a file name")?))?;
        }
    }
    let extension = if cfg!(windows) { "pyd" } else { "abi3.so" };
    fs::copy(
        target.join("release").join(library),
        lina.join(format!("_lina.{extension}")),
    )
    .context("copying the Python extension")?;
    Ok(package)
}

/// Installs lina-java and lina-java-wasm without their tests and returns
/// the class path of both backends.
fn build_java(jdk: &crate::java::Jdk, scratch: &Path) -> Result<String> {
    crate::java::java(
        ["build", "--only", "lina-java-wasm", "--no-spring"]
            .into_iter()
            .map(str::to_owned),
    )?;
    let file = scratch.join("java.classpath");
    let output = format!("-Dmdep.outputFile={}", file.display());
    let args: Vec<String> = [
        "-B",
        "-q",
        "-f",
        "bindings/java-wasm/pom.xml",
        "dependency:build-classpath",
        "-Dmdep.includeScope=runtime",
        output.as_str(),
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    crate::java::run_maven(jdk, &args, cfg!(unix))?;
    let bindings = crate::repo_root().join("bindings");
    let version = crate::java::bindings_version(&bindings.join("pom.xml"))?;
    let jar = bindings.join(format!("java-wasm/target/lina-java-wasm-{version}.jar"));
    let dependencies = fs::read_to_string(&file).context("reading the class path")?;
    let separator = if cfg!(windows) { ";" } else { ":" };
    Ok(format!(
        "{}{separator}{}",
        jar.display(),
        dependencies.trim()
    ))
}

/// A runner process and the lines it writes.
struct Runner {
    child: Child,
    stdin: ChildStdin,
    lines: Receiver<String>,
}

impl Runner {
    fn start(command: &mut Command, log: &Path) -> Result<Runner> {
        let stderr = fs::OpenOptions::new().create(true).append(true).open(log)?;
        let mut child = command
            .current_dir(crate::repo_root())
            .envs(PINNED_ENV)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(stderr)
            .spawn()
            .with_context(|| format!("starting {command:?}"))?;
        let stdin = child.stdin.take().context("no stdin")?;
        let stdout = child.stdout.take().context("no stdout")?;
        let (sender, lines) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if sender.send(line).is_err() {
                    break;
                }
            }
        });
        Ok(Runner {
            child,
            stdin,
            lines,
        })
    }

    fn stop(mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Runs every case through one runner, starting it again after a crash or
/// a case that ran past the time limit.
fn run_host(
    host: &Host,
    mut command: Command,
    cases: &[&Case],
    requests: &[String],
    scratch: &Path,
    options: &Options,
) -> Result<Vec<Verdict>> {
    let log = scratch.join(format!("{}.stderr", host.name));
    let mut runner = Some(Runner::start(&mut command, &log)?);
    let mut restarts = 0;
    let mut verdicts = Vec::with_capacity(cases.len());
    for (index, (case, request)) in cases.iter().zip(requests).enumerate() {
        if index > 0 && index % 5000 == 0 {
            eprintln!("xtask> {}: {index} of {} cases", host.name, cases.len());
        }
        if let Script::Dir { flags, .. } = &case.script {
            let timed = flags.iter().any(|flag| flag.starts_with("--timeout="));
            let streamed = flags.iter().any(|flag| flag == "--stream");
            if (timed && !host.clock) || (streamed && !host.stream) {
                verdicts.push(Verdict::NotApplicable);
                continue;
            }
        }
        let current = match runner.as_mut() {
            Some(current) => current,
            None => {
                restarts += 1;
                if restarts > MAX_RESTARTS {
                    bail!(
                        "the {} runner stopped {MAX_RESTARTS} times; see {}",
                        host.name,
                        log.display()
                    );
                }
                runner.insert(Runner::start(&mut command, &log)?)
            }
        };
        let logged = fs::metadata(&log).map_or(0, |metadata| metadata.len() as usize);
        let sent = writeln!(current.stdin, "{request}").and_then(|()| current.stdin.flush());
        let reply = match sent {
            Ok(()) => current.lines.recv_timeout(host.timeout),
            Err(_) => Err(RecvTimeoutError::Disconnected),
        };
        let verdict = match reply {
            Ok(line) => judge(case, &line, options.messages)?,
            Err(RecvTimeoutError::Timeout) => {
                if let Some(stale) = runner.take() {
                    stale.stop();
                }
                Verdict::Fail(
                    format!("no result after {}s", host.timeout.as_secs()),
                    Vec::new(),
                )
            }
            Err(RecvTimeoutError::Disconnected) => {
                let status = runner
                    .take()
                    .map(|mut stale| stale.child.wait().ok())
                    .unwrap_or_default();
                // The new lines of the log are this crash's.
                let text = fs::read_to_string(&log).unwrap_or_default();
                let tail: Vec<String> = text[logged.min(text.len())..]
                    .lines()
                    .filter(|line| !line.trim().is_empty())
                    .map(str::to_owned)
                    .collect();
                let first = tail.first().cloned().unwrap_or_default();
                Verdict::Fail(
                    format!(
                        "the runner crashed ({}): {first}",
                        status.map_or_else(|| "no status".to_owned(), |status| status.to_string())
                    ),
                    tail.into_iter().take(14).collect(),
                )
            }
        };
        verdicts.push(verdict);
    }
    if let Some(runner) = runner {
        drop(runner.stdin);
        let mut child = runner.child;
        let _ = child.wait();
    }
    Ok(verdicts)
}

/// Judges a response line by the rules of `xtask corpus`.
fn judge(case: &Case, line: &str, messages: bool) -> Result<Verdict> {
    let response: Value = serde_json::from_str(line)
        .with_context(|| format!("{}: the runner wrote `{line}`", case.id))?;
    if response.get("id").and_then(Value::as_str) != Some(case.id.as_str()) {
        bail!("{}: the runner answered `{line}`", case.id);
    }
    let run = if let Some(out) = response.get("out").and_then(Value::as_str) {
        corpus::Run {
            status: Some(0),
            stdout: base64::engine::general_purpose::STANDARD
                .decode(out)
                .with_context(|| format!("{}: the output is not base64", case.id))?,
            stderr: Vec::new(),
        }
    } else {
        let code = response.get("code").and_then(Value::as_str).unwrap_or("?");
        let rendered = response
            .get("rendered")
            .and_then(Value::as_str)
            .unwrap_or_default();
        // A host error without Lina's rendering is judged by its code and
        // message alone.
        let stderr = if rendered.contains("error[") {
            rendered.to_owned()
        } else {
            format!("error[{code}]: {rendered}")
        };
        corpus::Run {
            status: Some(1),
            stdout: Vec::new(),
            stderr: stderr.into_bytes(),
        }
    };
    let Outcome {
        pass, detail, diff, ..
    } = corpus::judge(&case.expected, &run, messages);
    Ok(if pass {
        Verdict::Pass
    } else {
        Verdict::Fail(detail, diff)
    })
}

/// `tests/hosts/<host>.txt`: one `<case id> <reason>` per line; blank lines
/// and lines starting with `#` are skipped.
fn known_differences(host: &Host, cases: &[Case]) -> Result<BTreeMap<String, String>> {
    let path = crate::repo_root()
        .join(KNOWN)
        .join(format!("{}.txt", host.name));
    let mut known = BTreeMap::new();
    let Ok(text) = fs::read_to_string(&path) else {
        return Ok(known);
    };
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (id, reason) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        let reason = reason.trim();
        if reason.is_empty() {
            bail!("{}: `{id}` needs a reason", path.display());
        }
        if !cases.iter().any(|case| case.id == id) {
            bail!("{}: `{id}` is not a corpus case", path.display());
        }
        if known.insert(id.to_owned(), reason.to_owned()).is_some() {
            bail!("{}: `{id}` is listed twice", path.display());
        }
    }
    Ok(known)
}
