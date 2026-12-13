//! `lina::Core` operators that are functions: `<<`. (`>>` lives with the
//! date functions in `stdlib/dates.rs`, since it also shifts time zones.)

use lina_tree::Span;
use lina_value::Value;

use crate::error::Result;
use crate::eval::Interp;
use crate::registry::{CORE, RegistryBuilder};
use crate::stdlib::util::arg_at;
use crate::stdlib::util::no_overload;

pub(crate) fn register(r: &mut RegistryBuilder) {
    r.func(
        CORE,
        "<<",
        2,
        2,
        "<<(items: Array<T>, item: E): Array<T | E>",
        "Appends an item to an array.",
        append,
    )
    .example(r#"["A1", "B2"] << "C3""#, r#"["A1", "B2", "C3"]"#);
}

fn append(interp: &mut Interp<'_>, args: &[Value], _: Span) -> Result<Value> {
    match arg_at(args, 0).plain().items() {
        Some(items) => {
            interp.check_len(items.len().saturating_add(1))?;
            let mut result = Vec::with_capacity(items.len().saturating_add(1));
            interp.extend_checked(&mut result, items)?;
            result.push(arg_at(args, 1).clone());
            Ok(Value::array(result))
        }
        None => Err(no_overload("<<", args)),
    }
}
