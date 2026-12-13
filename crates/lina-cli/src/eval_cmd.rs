//! `lina eval` and `lina stream-plan`, on the same engine as `lina run`.
//!
//! ```text
//! lina eval <script> [--payload '<json>' | --payload-file <file>]
//!           [--input name=<json>]... [--input-file name=<file>]...
//! lina stream-plan <script> [--json]
//! ```
//!
//! File inputs are read in the format of their extension unless the
//! script declares one. When the script is a `map`/`filter` pipeline over
//! `payload` (see [`lina::StreamPlan`]) and the payload is a JSON array,
//! NDJSON or CSV file, `lina eval` reads and writes it one record at a time,
//! so memory stays flat for any payload size.

// Diagnostics are returned rarely and carry a rendered excerpt; boxing
// them would only add dereferences.
#![allow(clippy::result_large_err)]

use std::fs::File;
use std::io::{BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};

use crate::diagnostics::{Diagnostic, DiagnosticFormat, Exit, codes};
use crate::run::{InputSource, Job, ScriptSource};

#[derive(Debug, clap::Args)]
pub struct EvalArgs {
    script: PathBuf,
    /// Payload as JSON text
    #[arg(
        long,
        value_name = "JSON",
        conflicts_with = "payload_file",
        allow_hyphen_values = true
    )]
    payload: Option<String>,
    /// Read the payload from a file
    #[arg(long, value_name = "FILE")]
    payload_file: Option<PathBuf>,
    /// Named JSON input. Repeatable.
    #[arg(long, value_name = "NAME=JSON", value_parser = named_input)]
    input: Vec<(String, String)>,
    /// Read a named input from a file. Repeatable.
    #[arg(long, value_name = "NAME=FILE", value_parser = named_input)]
    input_file: Vec<(String, String)>,
    #[arg(skip)]
    pub input_positions: Vec<usize>,
}

/// Clap groups values by option. Save their positions before parsing consumes
/// the matches so mixed inputs are read and diagnosed in command-line order.
pub fn input_positions(matches: &clap::ArgMatches) -> Vec<usize> {
    ["input", "input_file"]
        .into_iter()
        .flat_map(|id| matches.indices_of(id).into_iter().flatten())
        .collect()
}

fn named_input(text: &str) -> Result<(String, String), String> {
    let (name, value) = crate::cli::parse_pair(text)?;
    match name.trim() {
        "" => Err("expected an input name".to_owned()),
        "payload" => Err("use --payload or --payload-file for `payload`".to_owned()),
        name => Ok((name.to_owned(), value)),
    }
}

fn ordered_inputs(
    literals: Vec<(String, String)>,
    files: Vec<(String, String)>,
    positions: &[usize],
) -> Vec<(String, InputSource)> {
    let literals = literals
        .into_iter()
        .map(|(name, value)| (name, InputSource::Literal(value)));
    let files = files
        .into_iter()
        .map(|(name, path)| (name, InputSource::File(path.into())));
    // Direct clap callers have no position metadata. A stable sort preserves
    // all their values in clap's order.
    let mut indexed: Vec<_> = literals.chain(files).enumerate().collect();
    indexed.sort_by_key(|(index, _)| positions.get(*index));
    indexed.into_iter().map(|(_, input)| input).collect()
}

pub fn main(args: EvalArgs) -> Exit {
    let payload = args
        .payload
        .map(InputSource::Literal)
        .or_else(|| args.payload_file.map(InputSource::File));
    let inputs = ordered_inputs(args.input, args.input_file, &args.input_positions);
    let mut stdout = BufWriter::new(std::io::stdout().lock());
    let result = eval(args.script, payload, inputs, &mut stdout);
    let flushed = stdout.flush();
    match (result, flushed) {
        (Ok(_), Ok(())) => Exit::Ok,
        (Err(diagnostic), _) => {
            diagnostic.eprint(DiagnosticFormat::Text);
            diagnostic.exit
        }
        (Ok(_), Err(error)) => {
            Diagnostic::cli(
                codes::OUTPUT,
                Exit::Input,
                format!("cannot write the output: {error}"),
            )
            .eprint(DiagnosticFormat::Text);
            Exit::Input
        }
    }
}

/// How `lina eval` ran a script.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Route {
    Streamed,
    Materialized,
}

/// The media type of a payload file from its extension.
fn file_mime(path: &Path) -> Option<&'static str> {
    path.extension()
        .and_then(|extension| extension.to_str())
        .and_then(lina::mime_for_extension)
}

/// The streaming plan to use for a payload file, if it applies. A
/// document without records at the plan's path (a JSON object where an
/// array was expected) is run as a whole by the plan.
fn streaming_plan(script: &lina::Script, payload: &Path) -> Option<lina::StreamPlan> {
    let plan = script.stream_plan().ok()?;
    plan.accepts(file_mime(payload)).then_some(plan)
}

/// Runs `lina eval` with the given output stream and reports the route.
fn eval(
    path: PathBuf,
    payload: Option<InputSource>,
    inputs: Vec<(String, InputSource)>,
    out: &mut impl Write,
) -> Result<Route, Diagnostic> {
    crate::run::check_input_names(&inputs)?;
    let source = ScriptSource::File(path);
    let script = crate::run::compile(&source, &[])?;
    let mut job = Job::new(source);
    job.inputs = inputs;

    if let Some(InputSource::File(path)) = &payload
        && let Some(plan) = streaming_plan(&script, path)
    {
        let payload = File::open(path).map_err(|error| {
            Diagnostic::cli(
                codes::INPUT,
                Exit::Input,
                format!("cannot read {}: {error}", path.display()),
            )
        })?;
        let mime = file_mime(path);
        let (inputs, options) = crate::run::prepare(job)?;
        let values = script
            .read_inputs(inputs, &options)
            .map_err(|error| Diagnostic::from_error(&error, Some(script.source())))?;
        let route = plan
            .run(mime, BufReader::new(payload), &values, out, &options)
            .map_err(|error| Diagnostic::from_error(&error, Some(script.source())))?;
        return Ok(match route {
            lina::Route::Streamed => Route::Streamed,
            lina::Route::Materialized => Route::Materialized,
        });
    }

    if let Some(payload) = payload {
        job.inputs.insert(0, ("payload".to_owned(), payload));
    }
    let (inputs, options) = crate::run::prepare(job)?;
    let output = script
        .run(inputs, &options)
        .map_err(|error| Diagnostic::from_error(&error, Some(script.source())))?;
    out.write_all(&output.bytes).map_err(|error| {
        Diagnostic::cli(
            codes::OUTPUT,
            Exit::Input,
            format!("cannot write the output: {error}"),
        )
    })?;
    Ok(Route::Materialized)
}

/// Runs a script the way `lina eval` does and returns its output bytes and
/// route; for the conformance runner.
pub(crate) fn eval_to_bytes(
    script: &Path,
    payload: Option<InputSource>,
    inputs: Vec<(String, InputSource)>,
) -> Result<(Vec<u8>, Route), (Vec<u8>, Diagnostic)> {
    let mut out = Vec::new();
    match eval(script.to_path_buf(), payload, inputs, &mut out) {
        Ok(route) => Ok((out, route)),
        Err(diagnostic) => Err((out, diagnostic)),
    }
}

/// Runs a script with the whole payload in memory, never streaming.
pub(crate) fn eval_materialized(
    script: &Path,
    payload: Option<InputSource>,
    inputs: Vec<(String, InputSource)>,
) -> Result<Vec<u8>, Diagnostic> {
    let mut job = Job::new(ScriptSource::File(script.to_path_buf()));
    job.inputs = inputs;
    if let Some(payload) = payload {
        job.inputs.insert(0, ("payload".to_owned(), payload));
    }
    crate::run::execute(job).map(|output| output.bytes)
}

/// The streaming report of a script, as `lina stream-plan` prints it.
pub(crate) fn stream_report(path: &Path) -> Result<serde_json::Value, Diagnostic> {
    let script = crate::run::compile(&ScriptSource::File(path.to_path_buf()), &[])?;
    Ok(match script.stream_plan() {
        Ok(plan) => serde_json::json!({
            "streamable": true,
            "reason": null,
            "head": plan.head(),
            "stages": plan.stages(),
            "terminal": plan.terminal().name(),
            "output": plan.output_mime(),
        }),
        Err(reason) => serde_json::json!({
            "streamable": false,
            "reason": reason,
            "head": null,
            "stages": [],
            "terminal": null,
            "output": script.output().map(|output| output.mime),
        }),
    })
}

pub fn stream_plan_main(path: &Path, json: bool) -> Exit {
    let report = match stream_report(path) {
        Ok(report) => report,
        Err(diagnostic) => {
            diagnostic.eprint(DiagnosticFormat::Text);
            return diagnostic.exit;
        }
    };
    if json {
        outln!(
            "{}",
            serde_json::to_string_pretty(&report).unwrap_or_default()
        );
    } else if report["streamable"] == true {
        let stages: Vec<&str> = report["stages"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|stage| stage.as_str())
            .collect();
        outln!("streamable: yes");
        outln!("head: {}", report["head"].as_str().unwrap_or("payload"));
        outln!("stages: {}", stages.join(" -> "));
        outln!(
            "terminal: {}",
            report["terminal"].as_str().unwrap_or("records")
        );
        outln!("output: {}", report["output"].as_str().unwrap_or_default());
        outln!(
            "payload: a JSON array (at the head's path), NDJSON, CSV, flat file or Avro file, or XML elements at the head's `.*name`, stream record by record"
        );
    } else {
        outln!(
            "streamable: no ({})",
            report["reason"].as_str().unwrap_or_default()
        );
    }
    Exit::Ok
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::{Cli, Command};
    use clap::Parser;

    #[test]
    fn direct_clap_parsing_keeps_both_kinds_of_input() {
        let cli = Cli::try_parse_from([
            "lina",
            "eval",
            "main.lina",
            "--input",
            "a=1",
            "--input-file",
            "b=input.json",
        ])
        .unwrap();
        let Command::Eval(args) = cli.command else {
            panic!("expected eval")
        };
        let inputs = ordered_inputs(args.input, args.input_file, &args.input_positions);
        assert!(matches!(inputs.as_slice(), [
            (a, InputSource::Literal(value)), (b, InputSource::File(path))
        ] if a == "a" && value == "1" && b == "b" && path == Path::new("input.json")));
    }
}
