//! Implicit lambdas: `payload map $.name` means `payload map ($, $$) -> $.name`.
//!
//! The lowering builds them from this module.
//!
//! Lina builds the lambda for the right operand of an infix call whose
//! parameter at that position has a function type, unless the operand is a
//! lambda already, and gives it that function type's arity: `[1] map $$$`
//! fails because `map`'s function takes two arguments. An operand that
//! does not use `$` and can never be a function, such as `xs map 5`, is an
//! error (`LC024`, with [`constant_operand_help`]): write `xs map (x) -> 5`.
//! A name is passed as the function it holds: `xs map upper` applies
//! `upper` to every item. Prefix calls (`map(xs, $ + 1)`), `++`, `--` and
//! functions with other parameter types never wrap. `with` takes its
//! replacement text as it is: `text replace "-" with "+"`. The parser cannot
//! see types, so it knows the standard library's functions from this table
//! and the module's own `fun` declarations from their parameter types.

use crate::{Expr, ExprKind, Ident, Param, Span};

/// Standard library functions whose second parameter is a function, with
/// that function's arity.
pub fn stdlib_arity(name: &str) -> Option<u8> {
    Some(match name {
        // lina::Core
        "map" | "filter" | "flatMap" | "reduce" | "groupBy" | "orderBy" | "distinctBy" => 2,
        "mapObject" | "filterObject" | "pluck" => 3,
        "onNull" => 0,
        "maxBy" | "minBy" => 2,
        "then" => 1,
        "with" => 2,
        // lina::core::Arrays
        "every" | "some" | "countBy" | "sumBy" | "partition" | "splitWhere" | "indexWhere"
        | "dropWhile" | "takeWhile" => 1,
        "firstWith" => 2,
        // lina::core::Objects
        "everyEntry" | "someEntry" => 2,
        // lina::core::Strings
        "everyCharacter" | "someCharacter" => 1,
        // lina::Runtime
        "failIf" => 1,
        "orElse" | "orElseTry" => 0,
        // lina::util::Tree
        "mapLeafValues" | "filterTree" | "nodeExists" | "filterObjectLeafs"
        | "filterArrayLeafs" => 2,
        _ => return None,
    })
}

/// The help for a value where a transform operator such as `map` needs a
/// function: `value` is the operand as written, when it is short.
pub fn constant_operand_help(function: &str, value: Option<&str>) -> String {
    let value = value.unwrap_or("value");
    if stdlib_arity(function) == Some(0) {
        return format!("write a function without parameters, `x {function} () -> {value}`");
    }
    format!(
        "write a function, `xs {function} (x) -> {value}`, for the same result every time, or use `$`, as in `xs {function} $.name`"
    )
}

/// Wraps `body` in a lambda over `$`, `$$` and `$$$`, as many as `arity`
/// (at most three). A lambda operand is returned unchanged.
pub fn wrap(body: Expr, arity: u8) -> Expr {
    if matches!(body.kind, ExprKind::Lambda { .. }) {
        return body;
    }
    let span = body.span;
    let at = Span::new(span.start as usize, span.start as usize);
    let params = (1..=arity.min(3))
        .map(|count| Param {
            name: Ident::new("$".repeat(count as usize), at),
            annotations: Vec::new(),
            ty: None,
            default: None,
            span: at,
        })
        .collect();
    let kind = ExprKind::Lambda {
        type_params: Vec::new(),
        params,
        ret: None,
        body: Box::new(body),
    };
    Expr::new(kind, span)
}
