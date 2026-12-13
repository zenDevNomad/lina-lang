//! `lina::System`: environment variables, through the host.
//!
//! Hosts deny environment access by default ([`crate::Host::env_var`]), so
//! these functions fail unless the host grants it.

use lina_tree::Span;
use lina_value::{Key, Object, Value};

use crate::error::Result;
use crate::eval::Interp;
use crate::registry::Effects;
use crate::registry::RegistryBuilder;
use crate::stdlib::util::text_arg;

pub(crate) const MODULE: &str = "lina::System";

pub(crate) fn register(r: &mut RegistryBuilder) {
    r.func(
        MODULE,
        "envVar",
        1,
        1,
        "envVar(variableName: String): String | Null",
        "An environment variable, or null when it is not set. The host must grant access.",
        env_var,
    )
    .example_call(r#"System::envVar("HOME")"#)
    .effects(Effects::HOST);
    r.func(
        MODULE,
        "envVars",
        0,
        0,
        "envVars(): Object",
        "All environment variables. The host must grant access.",
        env_vars,
    )
    .example_call(r#"sizeOf(System::envVars()) >= 0"#)
    .effects(Effects::HOST);
}

fn env_var(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let name = text_arg(args, 0)?;
    interp
        .options()
        .host
        .check_privilege(crate::Privilege::Environment)?;
    Ok(interp
        .options()
        .host
        .env_var(&name)?
        .map_or(Value::Null, Value::string))
}

fn env_vars(interp: &mut Interp<'_>, _args: &[Value], _span: Span) -> Result<Value> {
    let host = interp.options().host.clone();
    host.check_privilege(crate::Privilege::Environment)?;
    let variables = host.env_vars()?;
    Ok(Value::object(Object::from_entries(
        variables
            .into_iter()
            .map(|(name, value)| (Key::new(name), Value::string(value)))
            .collect(),
    )))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::stdlib::util::call_builtin;
    use crate::{Host, RunOptions};

    struct Environment;

    impl Host for Environment {
        fn env_var(&self, name: &str) -> Result<Option<String>> {
            Ok((name == "STAGE").then(|| "test".to_owned()))
        }
    }

    #[test]
    fn env_vars_are_denied_by_default() {
        let error = call_builtin(MODULE, "envVars", &[], &RunOptions::default()).unwrap_err();
        assert_eq!(error.kind, crate::ErrorKind::Permission);
    }

    #[test]
    fn env_var_is_denied_by_default() {
        let error = call_builtin(
            MODULE,
            "envVar",
            &[Value::string("HOME")],
            &RunOptions::default(),
        )
        .unwrap_err();
        assert_eq!(error.kind, crate::ErrorKind::Permission);
    }

    #[test]
    fn env_var_reads_what_the_host_grants() {
        let options = RunOptions {
            host: Arc::new(Environment),
            ..RunOptions::default()
        };
        let stage = call_builtin(MODULE, "envVar", &[Value::string("STAGE")], &options).unwrap();
        assert_eq!(stage, Value::string("test"));
        let unset = call_builtin(MODULE, "envVar", &[Value::string("NOPE")], &options).unwrap();
        assert!(unset.is_null());
    }
}
