//! Performance gate: runs the release CLI on generated payloads and checks wall time
//! against a recorded baseline and peak memory against fixed limits.
//!
//! `tests/perf/gates.json` defines the cases and the limits by hand.
//! `tests/perf/baselines.json` holds the fastest wall time per platform and case and is
//! written by `xtask perf-baseline`. The gate compares fastest runs because system noise
//! only ever adds time.

use std::{
    collections::BTreeMap,
    env, fs,
    path::{Path, PathBuf},
    process::{Command, ExitStatus, Stdio},
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail};
use serde::Deserialize;

use crate::{build_release_cli, display_path, perf_dir, repo_root, target_dir};

const MIB: f64 = 1024.0 * 1024.0;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Gates {
    /// Runs per case; the gate uses the fastest wall time and the highest peak RSS.
    runs: usize,
    /// A case fails when its fastest wall time exceeds the baseline by this factor.
    max_time_ratio: f64,
    /// Streaming cases must stay under this peak RSS whatever the payload size.
    streaming_max_rss_mib: f64,
    cases: Vec<GateCase>,
}

#[derive(Debug, Deserialize)]
struct GateCase {
    name: String,
    module: String,
    rows: usize,
    /// The payload's format: customers as a JSON array (the default), a
    /// JSON object holding the array under `customers`, NDJSON, CSV or XML.
    #[serde(default)]
    format: PayloadFormat,
    /// How the CLI runs the case: `lina eval` (the default) or
    /// `lina run --stream`.
    #[serde(default)]
    command: GateCommand,
    #[serde(flatten)]
    memory: MemoryGate,
}

#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum PayloadFormat {
    #[default]
    Json,
    JsonObject,
    Ndjson,
    Csv,
    Xml,
}

impl PayloadFormat {
    fn extension(self) -> &'static str {
        match self {
            PayloadFormat::Json | PayloadFormat::JsonObject => "json",
            PayloadFormat::Ndjson => "ndjson",
            PayloadFormat::Csv => "csv",
            PayloadFormat::Xml => "xml",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum GateCommand {
    #[default]
    Eval,
    RunStream,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
enum MemoryGate {
    Streaming,
    /// Peak RSS may grow with the payload, up to this multiple of its size
    /// above the peak of the same run on an empty payload (the process, the
    /// compiled module and the reader), so that the factor measures memory
    /// per payload byte on every platform.
    Materialized {
        max_rss_factor: f64,
    },
}

/// Fastest wall time in milliseconds per platform and case.
type Baselines = BTreeMap<String, BTreeMap<String, u64>>;

struct Measurement {
    payload_bytes: u64,
    fastest: Duration,
    median: Duration,
    peak_rss_bytes: u64,
    /// The lowest peak RSS of the case on an empty payload, for materialized
    /// cases.
    startup_rss_bytes: Option<u64>,
}

pub fn perf_check() -> Result<()> {
    let gates = load_gates()?;
    let baselines = load_baselines()?;
    let platform_baselines = baselines.get(&platform());
    if platform_baselines.is_none() {
        eprintln!(
            "xtask> perf-check has no time baselines for {}; checking memory only (record them with `cargo run -p xtask -- perf-baseline`)",
            platform()
        );
    }

    let lina = build_release_cli()?;
    let mut failures = Vec::new();
    for case in &gates.cases {
        let measurement = measure_case(&lina, case, gates.runs)?;
        let baseline = platform_baselines.and_then(|cases| cases.get(&case.name).copied());
        failures.extend(check_case(&gates, case, &measurement, baseline));
    }

    if !failures.is_empty() {
        for failure in &failures {
            eprintln!("xtask> perf-check FAIL {failure}");
        }
        bail!("perf-check failed {} gate(s)", failures.len());
    }
    eprintln!("xtask> perf-check passed {} case(s)", gates.cases.len());
    Ok(())
}

pub fn perf_baseline() -> Result<()> {
    let gates = load_gates()?;
    let mut baselines = load_baselines()?;
    let lina = build_release_cli()?;
    let mut recorded = BTreeMap::new();
    for case in &gates.cases {
        let measurement = measure_case(&lina, case, gates.runs)?;
        report_measurement(case, &measurement);
        recorded.insert(case.name.clone(), duration_ms(measurement.fastest));
    }
    baselines.insert(platform(), recorded);
    let path = baselines_path();
    fs::write(&path, serde_json::to_string_pretty(&baselines)? + "\n")?;
    eprintln!(
        "xtask> perf-baseline wrote {} time baseline(s) for {} to {}",
        gates.cases.len(),
        platform(),
        display_path(&path)
    );
    Ok(())
}

fn check_case(
    gates: &Gates,
    case: &GateCase,
    measurement: &Measurement,
    baseline_ms: Option<u64>,
) -> Vec<String> {
    report_measurement(case, measurement);
    let mut failures = Vec::new();

    let peak_mib = measurement.peak_rss_bytes as f64 / MIB;
    let payload_bytes = measurement.payload_bytes as f64;
    let rss_factor = measurement.peak_rss_bytes as f64 / payload_bytes;
    match case.memory {
        MemoryGate::Streaming => {
            eprintln!(
                "xtask> perf   memory: streaming, limit {:.0} MiB",
                gates.streaming_max_rss_mib
            );
            if peak_mib > gates.streaming_max_rss_mib {
                failures.push(format!(
                    "{}: peak RSS {peak_mib:.1} MiB exceeds the streaming limit of {:.0} MiB ({rss_factor:.2}x the payload); the case no longer streams",
                    case.name, gates.streaming_max_rss_mib
                ));
            }
        }
        MemoryGate::Materialized { max_rss_factor } => {
            let startup = measurement.startup_rss_bytes.unwrap_or(0);
            let startup_mib = startup as f64 / MIB;
            let factor = measurement.peak_rss_bytes.saturating_sub(startup) as f64 / payload_bytes;
            eprintln!(
                "xtask> perf   memory: materialized, {factor:.2}x the payload above the {startup_mib:.1} MiB of an empty payload, limit {max_rss_factor:.2}x"
            );
            if factor > max_rss_factor {
                failures.push(format!(
                    "{}: peak RSS {peak_mib:.1} MiB is {factor:.2}x the payload above the {startup_mib:.1} MiB of an empty payload, over the limit of {max_rss_factor:.2}x",
                    case.name
                ));
            }
        }
    }

    let fastest_ms = duration_ms(measurement.fastest);
    match baseline_ms {
        Some(baseline_ms) => {
            let ratio = fastest_ms as f64 / baseline_ms.max(1) as f64;
            eprintln!(
                "xtask> perf   time: fastest {fastest_ms} ms against a baseline of {baseline_ms} ms, {ratio:.2}x, limit {:.2}x",
                gates.max_time_ratio
            );
            if ratio > gates.max_time_ratio {
                failures.push(format!(
                    "{}: fastest run {fastest_ms} ms is {ratio:.2}x the baseline of {baseline_ms} ms, above the limit of {:.2}x",
                    case.name, gates.max_time_ratio
                ));
            }
        }
        None => eprintln!("xtask> perf   time: no baseline for {}", platform()),
    }
    failures
}

fn report_measurement(case: &GateCase, measurement: &Measurement) {
    eprintln!(
        "xtask> perf {}: {} rows, payload {:.1} MiB, fastest {} ms, median {} ms, peak RSS {:.1} MiB",
        case.name,
        case.rows,
        measurement.payload_bytes as f64 / MIB,
        duration_ms(measurement.fastest),
        duration_ms(measurement.median),
        measurement.peak_rss_bytes as f64 / MIB
    );
}

fn measure_case(lina: &Path, case: &GateCase, runs: usize) -> Result<Measurement> {
    // Every payload is streamed to disk: on Linux a child's peak RSS from
    // `wait4` includes its parent's, so xtask must never hold a payload.
    let payload = write_formatted_payload(case.rows, case.format)?;
    let payload_bytes = fs::metadata(&payload)?.len();

    let mut times = Vec::with_capacity(runs);
    let mut peak_rss_bytes = 0;
    for _ in 0..runs {
        let sample = run_case(lina, case, &payload)?;
        times.push(sample.elapsed);
        peak_rss_bytes = peak_rss_bytes.max(sample.peak_rss_bytes);
    }
    times.sort_unstable();

    let startup_rss_bytes = match case.memory {
        MemoryGate::Streaming => None,
        MemoryGate::Materialized { .. } => {
            let empty = write_formatted_payload(0, case.format)?;
            let mut lowest = u64::MAX;
            for _ in 0..runs {
                lowest = lowest.min(run_case(lina, case, &empty)?.peak_rss_bytes);
            }
            Some(lowest)
        }
    };

    Ok(Measurement {
        payload_bytes,
        fastest: times[0],
        median: times[times.len() / 2],
        peak_rss_bytes,
        startup_rss_bytes,
    })
}

fn run_case(lina: &Path, case: &GateCase, payload: &Path) -> Result<Sample> {
    let module = repo_root().join(&case.module);
    let mut command = Command::new(lina);
    match case.command {
        GateCommand::Eval => command
            .arg("eval")
            .arg(&module)
            .arg("--payload-file")
            .arg(payload),
        GateCommand::RunStream => command
            .args(["run", "--stream", "-f"])
            .arg(&module)
            .arg("-i")
            .arg(format!("payload={}", payload.display())),
    };
    command
        .current_dir(repo_root())
        .stdout(Stdio::null())
        .stderr(Stdio::inherit());
    let sample = run_measured(command)
        .with_context(|| format!("failed to run perf case `{}`", case.name))?;
    if !sample.status.success() {
        bail!("perf case `{}` failed with {}", case.name, sample.status);
    }
    Ok(sample)
}

pub(crate) struct Sample {
    pub(crate) status: ExitStatus,
    pub(crate) elapsed: Duration,
    pub(crate) peak_rss_bytes: u64,
}

/// Runs a child process and reads its own peak RSS with `wait4`.
#[cfg(unix)]
pub(crate) fn run_measured(mut command: Command) -> Result<Sample> {
    use std::{io, os::unix::process::ExitStatusExt};

    let start = Instant::now();
    let child = command.spawn()?;
    let pid = libc::pid_t::try_from(child.id())?;
    let mut status = 0;
    // SAFETY: `rusage` is a plain C struct for which all-zero bytes are a valid value.
    let mut usage: libc::rusage = unsafe { std::mem::zeroed() };
    loop {
        // SAFETY: `pid` is our own child, not yet reaped, and both out-pointers refer
        // to live locals of the right types.
        let reaped = unsafe { libc::wait4(pid, &mut status, 0, &mut usage) };
        if reaped == pid {
            break;
        }
        let err = io::Error::last_os_error();
        if err.kind() != io::ErrorKind::Interrupted {
            return Err(err).context("wait4 failed");
        }
    }
    let elapsed = start.elapsed();

    // `ru_maxrss` is in bytes on macOS and in kilobytes on Linux.
    let max_rss = u64::try_from(usage.ru_maxrss).unwrap_or(0);
    let peak_rss_bytes = if cfg!(target_os = "macos") {
        max_rss
    } else {
        max_rss * 1024
    };

    Ok(Sample {
        status: ExitStatus::from_raw(status),
        elapsed,
        peak_rss_bytes,
    })
}

#[cfg(not(unix))]
pub(crate) fn run_measured(_command: Command) -> Result<Sample> {
    bail!("the perf gate reads child peak RSS with wait4 and needs a Unix host")
}

fn duration_ms(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

fn platform() -> String {
    format!("{}-{}", env::consts::OS, env::consts::ARCH)
}

fn gates_path() -> PathBuf {
    perf_dir().join("gates.json")
}

fn baselines_path() -> PathBuf {
    perf_dir().join("baselines.json")
}

fn load_gates() -> Result<Gates> {
    let path = gates_path();
    let gates = serde_json::from_slice::<Gates>(&fs::read(&path)?)
        .with_context(|| format!("failed to parse {}", display_path(&path)))?;
    if gates.cases.is_empty() || gates.runs == 0 {
        bail!(
            "{} needs at least one case and one run",
            display_path(&path)
        );
    }
    Ok(gates)
}

fn load_baselines() -> Result<Baselines> {
    let path = baselines_path();
    serde_json::from_slice(&fs::read(&path)?)
        .with_context(|| format!("failed to parse {}", display_path(&path)))
}

/// Writes `rows` customers in `format` under `target/perf`, unless a file
/// with the same rows and format is there already, and returns its path.
fn write_formatted_payload(rows: usize, format: PayloadFormat) -> Result<PathBuf> {
    use std::io::Write as _;

    let dir = target_dir().join("perf");
    fs::create_dir_all(&dir)?;
    let path = dir.join(format!(
        "customers-{format:?}-{rows}.{}",
        format.extension()
    ));
    if path.exists() {
        return Ok(path);
    }
    let partial = path.with_extension("partial");
    let mut out = std::io::BufWriter::new(fs::File::create(&partial)?);
    let region = |index: usize| ["eu", "us", "apac", "latam"][index % 4];
    let tier = |index: usize| {
        if index.is_multiple_of(5) {
            "vip"
        } else {
            "standard"
        }
    };
    match format {
        PayloadFormat::Json | PayloadFormat::JsonObject => {
            if format == PayloadFormat::JsonObject {
                out.write_all(b"{\"meta\":{\"source\":\"perf\",\"version\":2},\"customers\":")?;
            }
            out.write_all(b"[")?;
            for index in 0..rows {
                if index > 0 {
                    out.write_all(b",")?;
                }
                write!(
                    out,
                    "{{\"id\":{},\"active\":{},\"region\":\"{}\",\"tags\":[\"{}\",\"{}\"],\"meta\":{{\"score\":{}}}}}",
                    index + 1,
                    index % 3 != 0,
                    region(index),
                    tier(index),
                    region(index),
                    rows - index
                )?;
            }
            out.write_all(b"]")?;
            if format == PayloadFormat::JsonObject {
                out.write_all(b"}")?;
            }
        }
        PayloadFormat::Ndjson => {
            for index in 0..rows {
                writeln!(
                    out,
                    "{{\"id\":{},\"active\":{},\"region\":\"{}\",\"tier\":\"{}\",\"score\":{}}}",
                    index + 1,
                    index % 3 != 0,
                    region(index),
                    tier(index),
                    rows - index
                )?;
            }
        }
        PayloadFormat::Csv => {
            writeln!(out, "id,active,region,tier,score")?;
            for index in 0..rows {
                writeln!(
                    out,
                    "{},{},{},{},{}",
                    index + 1,
                    index % 3 != 0,
                    region(index),
                    tier(index),
                    rows - index
                )?;
            }
        }
        PayloadFormat::Xml => {
            writeln!(out, "<?xml version=\"1.0\" encoding=\"UTF-8\"?>")?;
            writeln!(out, "<customers>")?;
            for index in 0..rows {
                writeln!(
                    out,
                    "  <customer id=\"{}\"><active>{}</active><region>{}</region><tier>{}</tier><score>{}</score></customer>",
                    index + 1,
                    index % 3 != 0,
                    region(index),
                    tier(index),
                    rows - index
                )?;
            }
            writeln!(out, "</customers>")?;
        }
    }
    out.flush()?;
    drop(out);
    fs::rename(&partial, &path)?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn perf_gates_are_defined() {
        let gates = load_gates().expect("perf gates should load");
        assert!(gates.runs > 0);
        assert!(gates.max_time_ratio > 1.0);
        assert!(gates.streaming_max_rss_mib > 0.0);
        assert!(
            gates
                .cases
                .iter()
                .any(|case| matches!(case.memory, MemoryGate::Streaming))
        );
        for case in &gates.cases {
            assert!(!case.name.is_empty());
            assert!(case.rows > 0);
            assert!(repo_root().join(&case.module).exists());
            if let MemoryGate::Materialized { max_rss_factor } = case.memory {
                assert!(max_rss_factor > 0.0);
            }
        }
    }

    #[test]
    fn perf_baselines_name_gated_cases() {
        let gates = load_gates().expect("perf gates should load");
        let baselines = load_baselines().expect("perf baselines should load");
        for (platform, cases) in baselines {
            for name in cases.keys() {
                assert!(
                    gates.cases.iter().any(|case| &case.name == name),
                    "baseline for {platform} names unknown case `{name}`"
                );
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn measured_child_reports_peak_rss() {
        let sample = run_measured(Command::new("true")).expect("`true` should run");
        assert!(sample.status.success());
        assert!(sample.peak_rss_bytes > 0);
    }
}
