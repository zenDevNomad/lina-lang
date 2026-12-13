//! Command definitions, argument validation and usage diagnostics.

use std::path::PathBuf;
use std::time::Duration;

use clap::{Args, CommandFactory, FromArgMatches, Parser, Subcommand};

use crate::diagnostics::{Diagnostic, DiagnosticFormat, Exit, codes};

const EXIT_CODES: &str = "Exit codes: 0 success, 1 script or test failure, 2 usage error,
3 input or format error, 4 compile error. See docs/cli.md.";

/// Transforms data with Lina scripts.
#[derive(Debug, Parser)]
#[command(
    name = "lina",
    version = env!("LINA_VERSION_LINE"),
    about = "Transforms data with Lina scripts",
    after_help = EXIT_CODES,
    propagate_version = true,
    disable_help_subcommand = false
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

// Parsed once per process; boxing the arguments would gain nothing.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Subcommand)]
pub enum Command {
    /// Run a script
    Run(RunArgs),
    /// Compile scripts without running them and print their diagnostics
    Check(CheckArgs),
    /// Serve compile and run requests over length-prefixed JSON-RPC on stdio (see docs/serve.md)
    Serve(ServeArgs),
    /// Start an interactive session (`:help` lists its commands)
    Repl(crate::repl::ReplArgs),
    /// Run test scripts written with lina::Test (`*.test.lina`), optionally with coverage
    Unit(crate::unit::UnitArgs),
    /// Debug scripts: a Debug Adapter Protocol server on stdio (see docs/cli.md)
    Dap(crate::dap::DapArgs),
    /// Run conformance cases
    Test(crate::conformance::TestArgs),
    /// Fetch dependencies into .lina/deps and write lina.lock
    Fetch(crate::fetch::FetchArgs),
    /// Evaluate a script, streaming the payload file when possible
    Eval(crate::eval_cmd::EvalArgs),
    /// Show how eval would stream a script
    StreamPlan {
        script: PathBuf,
        /// Print the plan as JSON
        #[arg(long)]
        json: bool,
    },
    /// Format a script in place
    #[command(visible_alias = "format")]
    Fmt {
        file: String,
        /// Check formatting without writing. Exit 1 if the file would change.
        #[arg(long)]
        check: bool,
    },
    /// Report type errors and warnings without running a script
    Analyze {
        file: String,
        /// Treat type errors in untyped code as errors
        #[arg(long)]
        strict: bool,
    },
    /// Print the syntax tree
    Parse { file: String },
    /// Print the concrete syntax tree, including whitespace and comments
    ParseCst { file: String },
    /// Print the tree the runtime compiles
    Lower { file: String },
}

/// Execution limits, mapped onto `lina::Limits`.
#[derive(Debug, Clone, Default, Args)]
pub struct LimitArgs {
    /// Wall-clock limit for a run: `500ms`, `10s`, `2m`, or seconds
    #[arg(long, value_name = "DURATION", value_parser = parse_duration)]
    pub timeout: Option<Duration>,
    /// Most evaluation steps (function calls and items processed by builtins)
    #[arg(long, value_name = "N")]
    pub max_steps: Option<u64>,
    /// Deepest nesting of function calls, counting recursion
    #[arg(long, value_name = "N")]
    pub max_depth: Option<usize>,
    /// Longest string a function may build: bytes, or with a `K`, `M`, `G` suffix
    #[arg(long, value_name = "SIZE", value_parser = parse_size)]
    pub max_string_size: Option<usize>,
    /// Most items an array or object may hold
    #[arg(long, value_name = "N")]
    pub max_items: Option<usize>,
    /// Most bytes the output may have: bytes, or with a `K`, `M`, `G` suffix
    #[arg(long, value_name = "SIZE", value_parser = parse_size)]
    pub max_output_size: Option<usize>,
    /// Deepest nesting of arrays and objects the JSON reader accepts (default 1000)
    #[arg(long, value_name = "N")]
    pub max_json_depth: Option<usize>,
    /// Most heap memory a run may hold: bytes, or with a `K`, `M`, `G` suffix
    #[arg(long, value_name = "SIZE", value_parser = parse_size)]
    pub max_memory: Option<usize>,
}

impl LimitArgs {
    pub fn limits(&self) -> lina::Limits {
        let mut limits = lina::Limits::default();
        if let Some(timeout) = self.timeout {
            limits.timeout = Some(timeout);
        }
        if let Some(steps) = self.max_steps {
            limits.max_steps = steps;
        }
        if let Some(depth) = self.max_depth {
            limits.max_call_depth = depth;
        }
        if let Some(size) = self.max_string_size {
            limits.max_string_bytes = size;
        }
        if let Some(items) = self.max_items {
            limits.max_collection_len = items;
        }
        if let Some(size) = self.max_output_size {
            limits.max_output_bytes = u64::try_from(size).unwrap_or(u64::MAX);
        }
        if let Some(depth) = self.max_json_depth {
            limits.max_json_depth = depth;
        }
        if let Some(size) = self.max_memory {
            limits.max_memory_bytes = u64::try_from(size).unwrap_or(u64::MAX);
        }
        limits
    }
}

#[derive(Debug, Clone, Args)]
pub struct DiagnosticArgs {
    /// How errors are printed on stderr: `text`, `json` (one object per line) or `sarif` (a SARIF 2.1.0 log)
    #[arg(long, value_name = "FORMAT", default_value = "text")]
    pub diagnostics: DiagnosticFormat,
}

/// How `lina run` prints what scripts `log`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, clap::ValueEnum)]
pub enum LogFormat {
    /// `prefix - value`, the value as Lina prints it.
    #[default]
    Text,
    /// One JSON object per logged value: `{"event":"log","level":…,"prefix":…,"value":…}`.
    Json,
}

#[derive(Debug, Clone, Args)]
pub struct RunArgs {
    /// The script text, instead of `-f`
    #[arg(
        value_name = "SCRIPT",
        conflicts_with = "file",
        required_unless_present = "file"
    )]
    pub script: Option<String>,
    /// The script file
    #[arg(short = 'f', long = "file", value_name = "FILE")]
    pub file: Option<PathBuf>,
    /// An input read from a file; `-` reads standard input. Repeatable.
    #[arg(short = 'i', long = "input", value_name = "NAME=FILE", value_parser = parse_pair)]
    pub inputs: Vec<(String, String)>,
    /// An input given as JSON text, read as JSON whatever format the
    /// script declares (`-li` also works). Repeatable.
    #[arg(long = "literal-input", value_name = "NAME=CONTENT", value_parser = parse_pair)]
    pub literal_inputs: Vec<(String, String)>,
    /// A parameter, visible to the script as `params.NAME`. Repeatable.
    #[arg(short = 'p', long = "param", value_name = "NAME=VALUE", value_parser = parse_pair)]
    pub params: Vec<(String, String)>,
    /// Write the output to a file instead of stdout (`-` is stdout)
    #[arg(short = 'o', long = "output", value_name = "FILE")]
    pub output: Option<PathBuf>,
    /// Directories modules are imported from, separated by `:` (`;` or `:` on
    /// Windows). Repeatable.
    #[arg(long = "path", value_name = "DIR[:DIR...]")]
    pub path: Vec<String>,
    /// Values for `prop()` and `props()`: a `.properties` or YAML file. Repeatable.
    #[arg(long, value_name = "FILE")]
    pub properties: Vec<PathBuf>,
    /// Media type or extension of standard input when the script declares none (default json)
    #[arg(long, value_name = "FORMAT")]
    pub stdin_format: Option<String>,
    /// Let `readUrl("file:…")` read files under this directory, and no
    /// others (default: `file:` URLs are refused)
    #[arg(long, value_name = "DIR")]
    pub file_root: Option<PathBuf>,
    /// The time zone of `now()` and zone conversions (default: the system's)
    #[arg(long, value_name = "ZONE")]
    pub time_zone: Option<String>,
    #[command(flatten)]
    pub limits: LimitArgs,
    #[command(flatten)]
    pub diagnostics: DiagnosticArgs,
    /// Print phase timings (parse, check, compile, read, eval, write) and
    /// run metrics on stderr, one JSON object per line
    #[arg(long)]
    pub trace: bool,
    /// How `log` prints on stderr: `text` (`prefix - value`), or `json`
    /// (one `{"event":"log",…}` object per line)
    #[arg(long, value_name = "FORMAT", default_value = "text")]
    pub log_format: LogFormat,
    #[command(flatten)]
    pub access: AccessArgs,
    /// Read the payload record by record when the script is a streamable
    /// pipeline (also on when the script declares `streaming=true` on its
    /// payload or `deferred=true` on its output); see `lina stream-plan`
    #[arg(long)]
    pub stream: bool,
    /// Testing aid: serialize the compiled script, load it with a fresh
    /// engine and run the loaded script
    #[arg(long, hide = true)]
    pub via_bytes: bool,
    /// Run again whenever the script, an input, a properties file or a
    /// module in the script's directory or `--path` changes (polls; Ctrl-C stops)
    #[arg(short = 'w', long)]
    pub watch: bool,
    /// Testing aid: stop watching after this many runs
    #[arg(long, hide = true, value_name = "N", requires = "watch")]
    pub watch_runs: Option<usize>,
}

#[derive(Debug, Clone, Args)]
pub struct CheckArgs {
    /// Script files to compile
    #[arg(value_name = "FILE", required = true)]
    pub files: Vec<PathBuf>,
    /// Directories modules are imported from, separated by `:` (`;` or `:` on
    /// Windows). Repeatable.
    #[arg(long = "path", value_name = "DIR[:DIR...]")]
    pub path: Vec<String>,
    #[command(flatten)]
    pub diagnostics: DiagnosticArgs,
    /// Print nothing for files without errors
    #[arg(short = 'q', long)]
    pub quiet: bool,
    /// Also print how each script's work grows with its input size
    /// (`O(1)`, `O(n)`, `O(n^2)`, `unbounded`), estimated without running it
    #[arg(long)]
    pub cost: bool,
}

#[derive(Debug, Clone, Args)]
pub struct AccessArgs {
    /// Deny all host privileges and ignore LINA_PATH. Grant module roots with --path.
    #[arg(long)]
    pub untrusted: bool,
    /// Grant only these privileges, comma-separated: Environment
    /// (`envVar`, `envVars`), Resource (`readUrl`, `evalUrl`, `runUrl`),
    /// Execution (`eval`, `run`, `evalUrl`, `runUrl`), Properties (`prop`,
    /// `props`). Default: Resource, Execution and Properties
    #[arg(long, value_name = "PRIVILEGES")]
    pub privileges: Option<String>,
}

impl AccessArgs {
    pub fn module_roots(&self, paths: &[String]) -> Vec<PathBuf> {
        if self.untrusted {
            collect_roots(paths, None)
        } else {
            module_roots(paths)
        }
    }

    pub fn privileges(&self) -> lina::Privileges {
        match (self.untrusted, &self.privileges) {
            (true, _) => lina::Privileges::none(),
            (false, Some(list)) => lina::Privileges::parse(list),
            (false, None) => lina::Privileges::default(),
        }
    }
}

#[derive(Debug, Clone, Args)]
pub struct ServeArgs {
    /// Directories modules are imported from, separated by `:` (`;` or `:` on
    /// Windows). Repeatable.
    #[arg(long = "path", value_name = "DIR[:DIR...]")]
    pub path: Vec<String>,
    #[command(flatten)]
    pub access: AccessArgs,
    /// Largest request or response frame: bytes, or with a `K`, `M`, `G` suffix
    #[arg(long, value_name = "SIZE", value_parser = parse_size, default_value = "256M")]
    pub max_message_bytes: usize,
    /// Serve on this Unix domain socket instead of stdio, a thread per connection
    #[arg(long, value_name = "PATH")]
    pub socket: Option<PathBuf>,
    /// Values for `prop()` and `props()` in every run: a `.properties` or YAML file. Repeatable.
    #[arg(long, value_name = "FILE")]
    pub properties: Vec<PathBuf>,
    /// The default time zone of runs (default: the system's)
    #[arg(long, value_name = "ZONE")]
    pub time_zone: Option<String>,
    /// Default limits of every run; a request's options override them
    #[command(flatten)]
    pub limits: LimitArgs,
}

pub fn parse_pair(text: &str) -> Result<(String, String), String> {
    text.split_once('=')
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .filter(|(name, _)| !name.is_empty())
        .ok_or_else(|| format!("expected NAME=VALUE, got `{text}`"))
}

pub fn parse_duration(text: &str) -> Result<Duration, String> {
    let text = text.trim();
    let split = text
        .find(|c: char| !c.is_ascii_digit() && c != '.')
        .unwrap_or(text.len());
    let (number, unit) = text.split_at(split);
    let value: f64 = number
        .parse()
        .map_err(|_| format!("expected a duration such as `10s` or `500ms`, got `{text}`"))?;
    let seconds = match unit.trim() {
        "" | "s" => value,
        "ms" => value / 1000.0,
        "m" | "min" => value * 60.0,
        "h" => value * 3600.0,
        other => {
            return Err(format!(
                "unknown duration unit `{other}`; use ms, s, m or h"
            ));
        }
    };
    Duration::try_from_secs_f64(seconds).map_err(|error| error.to_string())
}

pub fn parse_size(text: &str) -> Result<usize, String> {
    let text = text.trim();
    let split = text
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(text.len());
    let (number, unit) = text.split_at(split);
    let value: usize = number
        .parse()
        .map_err(|_| format!("expected a size such as `64M`, got `{text}`"))?;
    let factor: usize = match unit.trim().to_ascii_uppercase().as_str() {
        "" | "B" => 1,
        "K" | "KB" | "KIB" => 1 << 10,
        "M" | "MB" | "MIB" => 1 << 20,
        "G" | "GB" | "GIB" => 1 << 30,
        other => return Err(format!("unknown size unit `{other}`; use K, M or G")),
    };
    value
        .checked_mul(factor)
        .ok_or_else(|| format!("the size `{text}` is too large"))
}

/// Splits `--path` values into directories. The separator is the
/// platform's, as in `PATH`: `:` on Unix, `;` on Windows. Windows also
/// accepts `:`, so values written for Unix work, except right after a
/// drive letter: `C:\lib:D:\mods` is two directories.
///
/// The directories of the `LINA_PATH` environment variable, in the same
/// form, come after those given with `--path`.
pub fn module_roots(paths: &[String]) -> Vec<PathBuf> {
    collect_roots(paths, std::env::var("LINA_PATH").ok().as_deref())
}

fn collect_roots(paths: &[String], from_env: Option<&str>) -> Vec<PathBuf> {
    paths
        .iter()
        .map(String::as_str)
        .chain(from_env)
        .flat_map(|path| split_module_path(path, cfg!(windows)))
        .map(PathBuf::from)
        .collect()
}

/// One `--path` value split into its non-empty directories; `windows`
/// selects the Windows rules of [`module_roots`].
fn split_module_path(value: &str, windows: bool) -> Vec<&str> {
    if !windows {
        return value.split(':').filter(|dir| !dir.is_empty()).collect();
    }
    let mut dirs = Vec::new();
    for part in value.split(';') {
        let bytes = part.as_bytes();
        let mut start = 0;
        for (index, &byte) in bytes.iter().enumerate() {
            let after_drive_letter = index == start + 1 && bytes[start].is_ascii_alphabetic();
            if byte == b':' && !after_drive_letter {
                dirs.push(&part[start..index]);
                start = index + 1;
            }
        }
        dirs.push(&part[start..]);
    }
    dirs.retain(|dir| !dir.is_empty());
    dirs
}

/// `-li` is the short form of `--literal-input`, which clap cannot express
/// as a short flag; rewrite it before parsing.
fn normalize(args: Vec<String>) -> Vec<String> {
    if let [command, flag] = args.as_slice()
        && command == "help"
        && matches!(flag.as_str(), "-h" | "--help")
    {
        return vec!["--help".to_owned()];
    }
    if !args.first().is_some_and(|command| command == "run") {
        return args;
    }
    args.into_iter()
        .map(|arg| {
            if arg == "-li" {
                "--literal-input".to_owned()
            } else if let Some(value) = arg.strip_prefix("-li=") {
                format!("--literal-input={value}")
            } else {
                arg
            }
        })
        .collect()
}

/// The machine-readable diagnostic format the raw arguments ask for, so
/// that usage errors can be reported the same way.
fn wants_json(args: &[String]) -> Option<DiagnosticFormat> {
    args.iter().enumerate().find_map(|(index, arg)| {
        let value = arg.strip_prefix("--diagnostics=").or_else(|| {
            (arg == "--diagnostics")
                .then(|| args.get(index + 1).map(String::as_str))
                .flatten()
        })?;
        match value {
            "json" => Some(DiagnosticFormat::Json),
            "sarif" => Some(DiagnosticFormat::Sarif),
            _ => None,
        }
    })
}

/// Parse the arguments after the program name. Help and version requests
/// print their response here and finish without running a command.
pub fn parse(args: Vec<String>) -> Result<Command, Exit> {
    let args = normalize(args);
    let format = wants_json(&args).unwrap_or_default();
    let mut matches = Cli::command()
        .mut_subcommands(|cmd| {
            cmd.help_template("usage: {usage}\n\n{about}\n\n{all-args}{after-help}")
        })
        .try_get_matches_from(std::iter::once("lina".to_owned()).chain(args))
        .map_err(|error| report(error, format))?;
    let positions = matches
        .subcommand_matches("eval")
        .map(crate::eval_cmd::input_positions);
    let mut cli = Cli::from_arg_matches_mut(&mut matches).map_err(|error| report(error, format))?;
    if let (Command::Eval(args), Some(positions)) = (&mut cli.command, positions) {
        args.input_positions = positions;
    }
    Ok(cli.command)
}

fn report(error: clap::Error, format: DiagnosticFormat) -> Exit {
    use clap::error::{ContextKind, ErrorKind};

    if matches!(
        error.kind(),
        ErrorKind::DisplayHelp | ErrorKind::DisplayVersion
    ) {
        let _ = error.print();
        return Exit::Ok;
    }
    let mut message = match (error.kind(), error.get(ContextKind::InvalidArg)) {
        (ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand, _) => {
            "no command given; `lina --help` lists the commands".to_owned()
        }
        (ErrorKind::UnknownArgument, Some(arg)) if arg.to_string().starts_with('-') => {
            format!("unknown flag `{arg}`")
        }
        _ => error
            .to_string()
            .split("\n\n")
            .next()
            .unwrap_or_default()
            .trim_start_matches("error: ")
            .to_owned(),
    };
    if format == DiagnosticFormat::Text
        && let Some(usage) = error.get(ContextKind::Usage)
    {
        message.push('\n');
        message.push_str(&usage.to_string());
    }
    Diagnostic::cli(codes::USAGE, Exit::Usage, message).eprint(format);
    Exit::Usage
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn definition_is_consistent() {
        Cli::command().debug_assert();
    }

    #[test]
    fn parses_run_flags() {
        let cli = Cli::try_parse_from([
            "lina",
            "run",
            "-f",
            "s.lina",
            "-i",
            "payload=p.json",
            "--literal-input",
            "x={}",
            "-p",
            "k=v",
            "--path",
            "lib:mods",
            "--timeout",
            "2s",
            "--max-steps",
            "10",
        ])
        .unwrap();
        let Command::Run(run) = cli.command else {
            panic!("not run");
        };
        assert_eq!(run.inputs, vec![("payload".into(), "p.json".into())]);
        assert_eq!(run.literal_inputs, vec![("x".into(), "{}".into())]);
        assert_eq!(collect_roots(&run.path, None).len(), 2);
        let limits = run.limits.limits();
        assert_eq!(limits.timeout, Some(Duration::from_secs(2)));
        assert_eq!(limits.max_steps, 10);
    }

    #[test]
    fn module_roots_split_on_the_platform_separator() {
        assert_eq!(split_module_path("lib:mods::", false), ["lib", "mods"]);
        assert_eq!(split_module_path("/a/b:/c", false), ["/a/b", "/c"]);
        assert_eq!(
            split_module_path(r"C:\lib;D:\mods", true),
            [r"C:\lib", r"D:\mods"]
        );
        assert_eq!(
            split_module_path(r"C:\lib:D:/mods:lib", true),
            [r"C:\lib", "D:/mods", "lib"]
        );
        assert_eq!(split_module_path("lib:mods;;", true), ["lib", "mods"]);
        assert_eq!(split_module_path("C:", true), ["C:"]);
        let roots = collect_roots(&["lib:mods".to_owned(), "more".to_owned()], Some("extra"));
        assert_eq!(roots, ["lib", "mods", "more", "extra"].map(PathBuf::from));
    }

    #[test]
    fn rejects_unknown_flags() {
        assert!(Cli::try_parse_from(["lina", "run", "--nope", "1"]).is_err());
        assert!(Cli::try_parse_from(["lina", "check", "--nope", "a.lina"]).is_err());
    }

    #[test]
    fn parses_units() {
        assert_eq!(parse_duration("500ms"), Ok(Duration::from_millis(500)));
        assert_eq!(parse_duration("3"), Ok(Duration::from_secs(3)));
        assert_eq!(parse_duration("1m"), Ok(Duration::from_secs(60)));
        assert!(parse_duration("1y").is_err());
        assert_eq!(parse_size("64K"), Ok(64 * 1024));
        assert_eq!(parse_size("2M"), Ok(2 << 20));
        assert!(parse_size("x").is_err());
    }
}
