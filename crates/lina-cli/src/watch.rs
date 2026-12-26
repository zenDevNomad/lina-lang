//! `lina run --watch`: runs the script again whenever a file it depends on
//! changes.
//!
//! Watching polls modification times and sizes every 250 ms, which needs
//! no platform file-event API and works on network drives. A run starts
//! once the files have stopped changing for 100 ms. The watched
//! files are the script, every input file, the `--properties` files, and
//! the `.lina` files in the script's directory and the `--path` roots
//! (recursively, at most
//! [`MAX_MODULE_FILES`]). Each run prints its output or its error; a
//! status line on standard error separates the runs.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crate::cli::RunArgs;
use crate::diagnostics::{Diagnostic, Exit, codes};

const POLL: Duration = Duration::from_millis(250);
/// How long the files must stay unchanged after a change before the next
/// run, so that it does not read a file an editor is still writing.
const SETTLE: Duration = Duration::from_millis(100);
const MAX_MODULE_FILES: usize = 2000;

type Stamp = Vec<(PathBuf, Option<(SystemTime, u64)>)>;

pub fn main(args: RunArgs) -> Exit {
    let format = args.diagnostics.diagnostics;
    if args.file.is_none() {
        // Script text given on the command line has no file to watch.
        let diagnostic = Diagnostic::cli(
            codes::USAGE,
            Exit::Usage,
            "--watch needs the script as a file (-f FILE)",
        );
        diagnostic.eprint(format);
        return diagnostic.exit;
    }
    if args.inputs.iter().any(|(_, file)| file == "-") {
        let diagnostic = Diagnostic::cli(
            codes::USAGE,
            Exit::Usage,
            "--watch cannot read an input from standard input",
        );
        diagnostic.eprint(format);
        return diagnostic.exit;
    }
    let mut runs = 0;
    loop {
        // Stamped before the run, so a change while it runs starts another.
        let files = watched(&args);
        let before = stamp(&files);
        let mut once = args.clone();
        once.watch = false;
        // `--trace` has no effect with `--watch`.
        once.trace = false;
        let exit = crate::run::once(once, false);
        if args
            .output
            .as_deref()
            .is_none_or(|output| output == Path::new("-"))
        {
            // Outputs have no trailing newline; keep runs on separate lines.
            outln!();
        }
        runs += 1;
        if args.watch_runs.is_some_and(|limit| runs >= limit) {
            return exit;
        }
        eprintln!(
            "[watch] run {runs} finished (exit {}); waiting for changes, Ctrl-C stops",
            exit.code()
        );
        let mut last = loop {
            // New module files count as a change too.
            let now_files = watched(&args);
            let now = stamp(&now_files);
            if now_files != files || now != before {
                break now;
            }
            std::thread::sleep(POLL);
        };
        loop {
            std::thread::sleep(SETTLE);
            let now = stamp(&watched(&args));
            if now == last {
                break;
            }
            last = now;
        }
    }
}

fn stamp(files: &[PathBuf]) -> Stamp {
    files
        .iter()
        .map(|path| {
            let meta = std::fs::metadata(path).ok();
            let stamp = meta.and_then(|meta| Some((meta.modified().ok()?, meta.len())));
            (path.clone(), stamp)
        })
        .collect()
}

/// The files a run depends on, sorted.
fn watched(args: &RunArgs) -> Vec<PathBuf> {
    let mut files = Vec::new();
    if let Some(file) = &args.file {
        files.push(file.clone());
    }
    files.extend(
        args.inputs
            .iter()
            .map(|(_, file)| PathBuf::from(file))
            .chain(args.properties.iter().cloned()),
    );
    let mut roots = args.access.module_roots(&args.path);
    if let Some(dir) = args.file.as_deref().and_then(Path::parent) {
        roots.push(if dir.as_os_str().is_empty() {
            PathBuf::from(".")
        } else {
            dir.to_path_buf()
        });
    }
    let mut modules = Vec::new();
    for root in &roots {
        collect_modules(root, 0, &mut modules);
    }
    files.extend(modules);
    files.sort();
    files.dedup();
    files
}

fn collect_modules(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth > 8 || out.len() >= MAX_MODULE_FILES {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = entries.filter_map(Result::ok).map(|e| e.path()).collect();
    entries.sort();
    for path in entries {
        if out.len() >= MAX_MODULE_FILES {
            return;
        }
        let hidden = path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| {
                name.starts_with('.') || name == "target" || name == "node_modules"
            });
        if hidden {
            continue;
        }
        if path.is_dir() {
            collect_modules(&path, depth + 1, out);
        } else if path
            .extension()
            .is_some_and(|extension| extension == "lina")
        {
            out.push(path);
        }
    }
}
