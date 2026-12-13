//! Line coverage of scripts and the modules they import.
//!
//! A [`Coverage`] is a probe: put it in [`RunOptions::probe`] for the runs
//! to measure, after telling it the scripts with [`Coverage::add`]. A line
//! counts as coverable when an expression the probe reports starts on it,
//! and as covered when one of them ran. The bundled standard library
//! (`lina::…`) is left out.
//!
//! [`RunOptions::probe`]: crate::RunOptions::probe

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex, PoisonError};

use lina_runtime::probe::{Probe, ProbePoint};
use lina_tree::Span;

use crate::Script;

/// Counts which expressions ran, per module.
#[derive(Default)]
pub struct Coverage {
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    /// The line of each coverable span, by module.
    points: HashMap<String, HashMap<Span, usize>>,
    /// How often each span ran, by module.
    hits: HashMap<String, HashMap<Span, u64>>,
    /// The name the main module of each added script is reported under.
    names: HashMap<String, String>,
}

/// The coverage of one module.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModuleCoverage {
    /// The module's name (`acme::Fees`), or the script's name for the
    /// script itself.
    pub module: String,
    /// Each coverable line (1-based) and how often an expression starting
    /// on it ran.
    pub lines: BTreeMap<usize, u64>,
}

impl ModuleCoverage {
    pub fn covered(&self) -> usize {
        self.lines.values().filter(|hits| **hits > 0).count()
    }

    pub fn coverable(&self) -> usize {
        self.lines.len()
    }
}

fn is_bundled(module: &str) -> bool {
    module.starts_with("lina::")
}

impl Coverage {
    pub fn new() -> Arc<Coverage> {
        Arc::new(Coverage::default())
    }

    /// Records what `script` and its modules could run. Call it before
    /// running the script with this probe; adding a script twice is
    /// harmless.
    pub fn add(&self, script: &Script) {
        let program = &script.inner.program;
        let main = program.main_module_name().to_owned();
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.names.insert(main, script.inner.name.clone());
        for (module, spans) in program.probe_points() {
            if is_bundled(&module) {
                continue;
            }
            let Some(source) = program.module_source(&module) else {
                continue;
            };
            let points = state.points.entry(module).or_default();
            for span in spans {
                points
                    .entry(span)
                    .or_insert_with(|| source.position(span.start as usize).line);
            }
        }
    }

    /// Coverage per module, sorted by name.
    pub fn report(&self) -> Vec<ModuleCoverage> {
        let state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let mut modules: Vec<ModuleCoverage> = state
            .points
            .iter()
            .map(|(module, points)| {
                let hits = state.hits.get(module);
                let mut lines = BTreeMap::new();
                for (span, line) in points {
                    let count = hits.and_then(|hits| hits.get(span)).copied().unwrap_or(0);
                    *lines.entry(*line).or_insert(0) += count;
                }
                ModuleCoverage {
                    module: state
                        .names
                        .get(module)
                        .cloned()
                        .unwrap_or_else(|| module.clone()),
                    lines,
                }
            })
            .collect();
        modules.sort_by(|a, b| a.module.cmp(&b.module));
        modules
    }
}

impl Probe for Coverage {
    fn enter(&self, point: &ProbePoint<'_>) {
        if is_bundled(point.module) {
            return;
        }
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let count = state
            .hits
            .entry(point.module.to_owned())
            .or_default()
            .entry(point.span)
            .or_insert(0);
        *count = count.saturating_add(1);
    }
}

/// A module a probe can stop in, for debuggers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProbeModule {
    /// The name [`ProbePoint::module`] reports.
    pub name: String,
    /// Whether it is the script itself rather than an imported module.
    pub is_main: bool,
    /// The 1-based lines an expression the probe reports starts on.
    pub lines: std::collections::BTreeSet<usize>,
}

impl Script {
    /// How the script's work grows with the size of its inputs, estimated
    /// without running it (`lina check --cost`); see [`crate::cost`].
    pub fn estimate_cost(&self) -> crate::cost::CostEstimate {
        self.inner.program.estimate_cost()
    }

    /// The 1-based line and column of a span in one of the script's
    /// modules, when its text is known.
    pub fn line_column(&self, module: &str, span: Span) -> Option<(usize, usize)> {
        let position = self
            .inner
            .program
            .module_source(module)?
            .position(span.start as usize);
        Some((position.line, position.column))
    }

    /// The name the script's own module has in probe points and cost
    /// sites.
    pub fn main_module(&self) -> &str {
        self.inner.program.main_module_name()
    }

    /// The script's module and the modules it imports (not the bundled
    /// standard library), with the lines a probe can stop on.
    pub fn probe_modules(&self) -> Vec<ProbeModule> {
        let program = &self.inner.program;
        let main = program.main_module_name();
        program
            .probe_points()
            .into_iter()
            .filter(|(name, _)| !is_bundled(name))
            .filter_map(|(name, spans)| {
                let source = program.module_source(&name)?;
                let lines = spans
                    .iter()
                    .map(|span| source.position(span.start as usize).line)
                    .collect();
                Some(ProbeModule {
                    is_main: name == main,
                    name,
                    lines,
                })
            })
            .collect()
    }
}

/// The coverage in the LCOV tracefile format that editors and CI tools
/// read. `path` gives each module's file (`SF:`); modules it has no file
/// for are left out, and so are those whose file holds a line break, which
/// would end the `SF:` line and start a record line of its own.
pub fn to_lcov(modules: &[ModuleCoverage], path: impl Fn(&str) -> Option<String>) -> String {
    let mut out = String::new();
    for module in modules {
        let Some(file) = path(&module.module).filter(|file| !file.contains(['\n', '\r'])) else {
            continue;
        };
        out.push_str("TN:\n");
        out.push_str(&format!("SF:{file}\n"));
        for (line, hits) in &module.lines {
            out.push_str(&format!("DA:{line},{hits}\n"));
        }
        out.push_str(&format!(
            "LF:{}\nLH:{}\nend_of_record\n",
            module.coverable(),
            module.covered()
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Engine, Inputs, RunOptions};

    #[test]
    fn counts_the_lines_that_ran() {
        let script = Engine::new()
            .compile_named(
                "%lina 0.1\noutput application/json\n---\nif (payload.a > 1)\n  upper(\"big\")\nelse\n  lower(\"SMALL\")\n",
                "branch.lina",
            )
            .unwrap();
        let coverage = Coverage::new();
        coverage.add(&script);
        let options = RunOptions {
            probe: Some(coverage.clone()),
            ..RunOptions::default()
        };
        let inputs = Inputs::new().payload_bytes(br#"{"a": 5}"#, "application/json");
        script.run(inputs, &options).unwrap();
        let report = coverage.report();
        assert_eq!(report.len(), 1, "{report:?}");
        let module = &report[0];
        assert_eq!(module.module, "branch.lina");
        assert!(module.lines[&4] > 0, "{module:?}");
        assert!(module.lines[&5] > 0, "{module:?}");
        assert_eq!(module.lines[&7], 0, "{module:?}");
        let lcov = to_lcov(&report, |name| Some(name.to_owned()));
        assert!(lcov.contains("SF:branch.lina\n"), "{lcov}");
        assert!(lcov.contains("DA:7,0\n"), "{lcov}");
        // A file name with a line break cannot be written.
        for name in ["a\nDA:1,99\nb.lina", "a\rb.lina"] {
            assert_eq!(to_lcov(&report, |_| Some(name.to_owned())), "");
        }
    }
}
