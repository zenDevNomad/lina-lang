//! Command-line diagnostics and exit codes. See `docs/cli.md`.

use clap::ValueEnum;

/// The process exit codes. Stable: scripts and CI pipelines branch on them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Exit {
    Ok = 0,
    /// The script failed at run time, or tests failed.
    Script = 1,
    /// The command line is invalid.
    Usage = 2,
    /// An input, output or properties file could not be read, written or
    /// parsed in its data format.
    Input = 3,
    /// The script has a syntax or compile error.
    Compile = 4,
}

impl Exit {
    pub fn code(self) -> u8 {
        self as u8
    }
}

/// How diagnostics are printed on standard error.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, ValueEnum)]
pub enum DiagnosticFormat {
    /// `error[CODE]: message` with a source excerpt.
    #[default]
    Text,
    /// One JSON object per diagnostic, one per line.
    Json,
    /// A SARIF 2.1.0 log: one JSON document per command (`lina check`
    /// prints it on standard output, with warnings; the other commands on
    /// standard error).
    Sarif,
}

/// The severity in structured diagnostics.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Error,
    Warning,
}

impl Level {
    fn as_str(self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Warning => "warning",
        }
    }
}

/// A SARIF 2.1.0 log of one run of `lina` with `results`. Each code that
/// occurs is a rule whose help points to the error code reference.
pub fn sarif_log(results: Vec<serde_json::Value>) -> serde_json::Value {
    let mut codes: Vec<&str> = results
        .iter()
        .filter_map(|result| result["ruleId"].as_str())
        .collect();
    codes.sort_unstable();
    codes.dedup();
    let rules: Vec<serde_json::Value> = codes
        .iter()
        .map(|code| {
            serde_json::json!({
                "id": code,
                "helpUri": format!("{ERROR_CODES_URI}#{}", code.to_ascii_lowercase()),
            })
        })
        .collect();
    serde_json::json!({
        "$schema": "https://json.schemastore.org/sarif-2.1.0.json",
        "version": "2.1.0",
        "runs": [{
            "tool": { "driver": {
                "name": "lina",
                "version": env!("CARGO_PKG_VERSION"),
                "informationUri": "https://github.com/zenDevNomad/lina-lang",
                "rules": rules,
            }},
            "columnKind": "unicodeCodePoints",
            "results": results,
        }],
    })
}

/// Where the error codes are explained.
const ERROR_CODES_URI: &str =
    "https://github.com/zenDevNomad/lina-lang/blob/main/docs/error-codes.md";

/// Codes for errors the command line itself reports. Engine codes (`LP…`,
/// `LC…`, `LR…`, `LI091`) come from the `lina` crate.
pub mod codes {
    /// A script file could not be read; the engine uses the same code.
    pub const SCRIPT: &str = "LI001";
    /// The command line is invalid: an unknown flag, a missing value.
    pub const USAGE: &str = "LI002";
    /// An input file or standard input could not be read.
    pub const INPUT: &str = "LI003";
    /// The output could not be written.
    pub const OUTPUT: &str = "LI004";
    /// A properties file could not be read or parsed.
    pub const PROPERTIES: &str = "LI005";
}

/// An error ready to print: its code, location and the exit code it maps to.
#[derive(Clone, Debug)]
pub struct Diagnostic {
    pub code: String,
    pub message: String,
    pub file: Option<String>,
    pub line: Option<usize>,
    pub column: Option<usize>,
    pub help: Option<String>,
    /// Where in the input or output data the error happened
    /// (`payload.items[2].price`), when the engine knows it.
    pub data_path: Option<String>,
    pub exit: Exit,
    rendered: String,
}

impl Diagnostic {
    /// An error of the engine. `source` is the script text, for the excerpt.
    pub fn from_error(error: &lina::Error, source: Option<&str>) -> Diagnostic {
        let exit = match error.kind {
            lina::ErrorClass::Syntax | lina::ErrorClass::Compile => Exit::Compile,
            lina::ErrorClass::Runtime(_) => Exit::Script,
            lina::ErrorClass::Io | lina::ErrorClass::Format => Exit::Input,
        };
        Diagnostic {
            code: error.code.to_owned(),
            message: error.message.clone(),
            file: (!error.module.is_empty()).then(|| error.module.clone()),
            line: error.location.map(|location| location.line),
            column: error.location.map(|location| location.column),
            help: error.help.clone(),
            data_path: error.data_path.clone(),
            exit,
            rendered: lina::render(error, source),
        }
    }

    /// An error of the command line, without a source location.
    pub fn cli(code: &str, exit: Exit, message: impl Into<String>) -> Diagnostic {
        let message = message.into();
        Diagnostic {
            rendered: format!("error[{code}]: {message}\n"),
            code: code.to_owned(),
            message,
            file: None,
            line: None,
            column: None,
            help: None,
            data_path: None,
            exit,
        }
    }

    pub fn with_exit(mut self, exit: Exit) -> Diagnostic {
        self.exit = exit;
        self
    }

    pub fn with_file(mut self, file: impl Into<String>) -> Diagnostic {
        let file = file.into();
        if self.line.is_none() && self.file.is_none() {
            self.rendered.push_str(&format!(" --> {file}\n"));
        }
        self.file = Some(file);
        self
    }

    pub fn to_json(&self) -> serde_json::Value {
        self.to_json_at(Level::Error)
    }

    pub fn to_json_at(&self, level: Level) -> serde_json::Value {
        serde_json::json!({
            "severity": level.as_str(),
            "code": self.code,
            "message": self.message,
            "file": self.file,
            "line": self.line,
            "column": self.column,
            "help": self.help,
            "data_path": self.data_path,
        })
    }

    /// The diagnostic as a SARIF result at level `error`.
    pub fn to_sarif(&self) -> serde_json::Value {
        self.to_sarif_at(Level::Error)
    }

    /// The diagnostic as a SARIF result at `level`.
    pub fn to_sarif_at(&self, level: Level) -> serde_json::Value {
        let mut result = serde_json::json!({
            "ruleId": self.code,
            "level": level.as_str(),
            "message": { "text": self.message },
        });
        if let Some(file) = &self.file {
            let mut region = serde_json::Map::new();
            if let Some(line) = self.line {
                region.insert("startLine".to_owned(), line.into());
                if let Some(column) = self.column {
                    region.insert("startColumn".to_owned(), column.into());
                }
            }
            let mut physical = serde_json::json!({
                "artifactLocation": { "uri": file.replace('\\', "/") },
            });
            if !region.is_empty() {
                physical["region"] = serde_json::Value::Object(region);
            }
            result["locations"] = serde_json::json!([{ "physicalLocation": physical }]);
        }
        let mut properties = serde_json::Map::new();
        if let Some(help) = &self.help {
            properties.insert("help".to_owned(), help.clone().into());
        }
        if let Some(path) = &self.data_path {
            properties.insert("dataPath".to_owned(), path.clone().into());
        }
        if !properties.is_empty() {
            result["properties"] = serde_json::Value::Object(properties);
        }
        result
    }

    pub fn render(&self, format: DiagnosticFormat) -> String {
        match format {
            DiagnosticFormat::Text => {
                let mut text = self.rendered.clone();
                if !text.ends_with('\n') {
                    text.push('\n');
                }
                text
            }
            DiagnosticFormat::Json => format!("{}\n", self.to_json()),
            DiagnosticFormat::Sarif => format!("{}\n", sarif_log(vec![self.to_sarif()])),
        }
    }

    pub fn eprint(&self, format: DiagnosticFormat) {
        eprint!("{}", self.render(format));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compile_errors_map_to_exit_4() {
        let error = lina::Engine::new()
            .compile("%lina 0.1\n---\n{a: }")
            .err()
            .unwrap();
        let diagnostic = Diagnostic::from_error(&error, None);
        assert_eq!(diagnostic.exit, Exit::Compile);
        let json = diagnostic.to_json();
        assert_eq!(json["code"], "LP001");
        assert_eq!(json["line"], 3);
        assert_eq!(json["file"], "main");
    }

    #[test]
    fn sarif_logs_name_the_rule_and_the_location() {
        let error = lina::Engine::new()
            .compile("%lina 0.1\n---\n{a: }")
            .err()
            .unwrap();
        let diagnostic = Diagnostic::from_error(&error, None).with_file("orders.lina");
        let log: serde_json::Value =
            serde_json::from_str(&diagnostic.render(DiagnosticFormat::Sarif)).unwrap();
        assert_eq!(log["version"], "2.1.0");
        let run = &log["runs"][0];
        assert_eq!(run["tool"]["driver"]["rules"][0]["id"], "LP001");
        let result = &run["results"][0];
        assert_eq!(result["ruleId"], "LP001");
        assert_eq!(result["level"], "error");
        let location = &result["locations"][0]["physicalLocation"];
        assert_eq!(location["region"]["startLine"], 3);
        assert_eq!(location["region"]["startColumn"], 5);
    }

    #[test]
    fn cli_errors_render_with_code() {
        let diagnostic = Diagnostic::cli(codes::INPUT, Exit::Input, "cannot read x").with_file("x");
        assert_eq!(
            diagnostic.render(DiagnosticFormat::Text),
            "error[LI003]: cannot read x\n --> x\n"
        );
        assert_eq!(diagnostic.to_json()["line"], serde_json::Value::Null);
    }
}
