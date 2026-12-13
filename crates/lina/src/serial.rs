//! Compiled scripts in binary form: compile once (at build time, say),
//! store the bytes, and load them later with [`Engine::load`], without the
//! script's source files or the modules it imports.
//!
//! The bytes hold the compiled program (see `lina_runtime::serial` for the
//! layout) plus what a [`Script`] keeps besides it: its source text, name
//! and source identifier. They load only into the same Lina version
//! with the same builtin functions.

use std::sync::Arc;

use lina_runtime::Program;
use lina_runtime::serial::SerialError;

use crate::{Engine, Error, ErrorClass, Script, ScriptInner};

/// The error code of bytes that cannot be loaded: written by another Lina
/// version or another build, truncated, or modified.
pub const CODE_INCOMPATIBLE: &str = "LI093";

/// The error code of a script that has no binary form.
pub const CODE_UNSERIALIZABLE: &str = "LI094";

fn error(code: &'static str, error: &SerialError, module: &str) -> Error {
    Error {
        kind: ErrorClass::Io,
        code,
        message: error.to_string(),
        span: None,
        location: None,
        module: module.to_owned(),
        help: match error {
            SerialError::Incompatible(_) => {
                Some("compile the script again with this version of Lina".to_owned())
            }
            _ => None,
        },
        data_path: None,
        module_text: None,
    }
}

impl Script {
    /// The compiled script in a stable binary form, for [`Engine::load`].
    ///
    /// Fails (with `LI094`) only for a script whose constants hold a value
    /// with no binary form, such as a time zone that has neither a name nor
    /// a fixed offset.
    pub fn to_bytes(&self) -> Result<Vec<u8>, Error> {
        let inner = &self.inner;
        inner
            .program
            .to_bytes(&[&inner.source, &inner.name, &inner.identifier])
            .map_err(|failure| error(CODE_UNSERIALIZABLE, &failure, &inner.name))
    }
}

impl Engine {
    /// Loads a script written by [`Script::to_bytes`]. The script runs
    /// without its source files or imported modules; this engine compiles
    /// its streaming plan, should one be asked for.
    ///
    /// Bytes from another Lina version or build, and truncated or modified
    /// bytes, are refused with `LI093`.
    pub fn load(&self, bytes: &[u8]) -> Result<Script, Error> {
        let (program, extras) =
            Program::from_bytes(bytes).map_err(|failure| error(CODE_INCOMPATIBLE, &failure, ""))?;
        let corrupt = || {
            error(
                CODE_INCOMPATIBLE,
                &SerialError::Corrupt("the script fields are missing".to_owned()),
                "",
            )
        };
        let [source, name, identifier]: [String; 3] = extras.try_into().map_err(|_| corrupt())?;
        Ok(Script {
            inner: Arc::new(ScriptInner {
                plan: std::sync::OnceLock::new(),
                program: Arc::new(program),
                source,
                name,
                identifier,
                engine: self.clone(),
            }),
        })
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::path::PathBuf;

    use crate::{Engine, Inputs, RunOptions};

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("lina-serial-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn loaded_scripts_run_without_their_modules() {
        let dir = temp_dir("modules");
        std::fs::create_dir_all(dir.join("lib")).unwrap();
        std::fs::write(
            dir.join("lib/Fees.lina"),
            "%lina 0.1\nvar rate = 0.5\nexport var fee = (amount) -> amount * rate\n",
        )
        .unwrap();
        let source = "%lina 0.1\nimport fee from lib::Fees\noutput application/json\n---\n\
                      { fee: fee(payload.amount), names: payload.names map upper($) }";
        let script = Engine::with_module_roots(vec![dir.clone()])
            .compile_named(source, "main.lina")
            .unwrap();
        let bytes = script.to_bytes().unwrap();
        std::fs::remove_dir_all(&dir).unwrap();

        let loaded = Engine::new().load(&bytes).unwrap();
        assert_eq!(loaded.source(), source);
        let payload = br#"{"amount": 10, "names": ["ada"]}"#;
        let run = |script: &crate::Script| {
            script
                .run(
                    Inputs::new().payload_bytes(&payload[..], "application/json"),
                    &RunOptions::default(),
                )
                .unwrap()
                .bytes
        };
        assert_eq!(run(&loaded), run(&script));
        assert_eq!(
            String::from_utf8(run(&loaded)).unwrap(),
            "{\n  \"fee\": 5,\n  \"names\": [\n    \"ADA\"\n  ]\n}"
        );
        assert_eq!(loaded.inputs().len(), script.inputs().len());
        assert_eq!(loaded.to_bytes().unwrap(), bytes);
    }

    #[test]
    fn loaded_scripts_keep_their_errors_and_streaming_plans() {
        let source = "%lina 0.1\noutput application/json\n---\npayload map ($.a + 1)";
        let script = Engine::new().compile_named(source, "s.lina").unwrap();
        let loaded = Engine::new().load(&script.to_bytes().unwrap()).unwrap();
        assert_eq!(
            loaded.stream_plan().is_ok(),
            script.stream_plan().is_ok(),
            "{:?}",
            loaded.stream_plan().err()
        );
        let inputs = HashMap::from([(
            "payload".to_owned(),
            crate::Value::array(vec![crate::Value::string("x")]),
        )]);
        let a = script
            .evaluate(&inputs, &RunOptions::default())
            .unwrap_err();
        let b = loaded
            .evaluate(&inputs, &RunOptions::default())
            .unwrap_err();
        assert_eq!((a.code, a.message, a.module), (b.code, b.message, b.module));
        assert_eq!(
            a.location.map(|l| (l.line, l.column)),
            b.location.map(|l| (l.line, l.column))
        );
    }

    #[test]
    fn bad_bytes_are_refused() {
        let bytes = Engine::new()
            .compile("%lina 0.1\n---\n1")
            .unwrap()
            .to_bytes()
            .unwrap();
        for bad in [&b""[..], &b"LINAPROG"[..], &bytes[..bytes.len() - 1]] {
            let error = Engine::new().load(bad).err().unwrap();
            assert_eq!(error.code, "LI093");
        }
        let mut other = bytes.clone();
        other[8] ^= 1;
        let error = Engine::new().load(&other).err().unwrap();
        assert_eq!(error.code, "LI093");
        assert!(
            error.message.contains("format version"),
            "{}",
            error.message
        );
    }
}
