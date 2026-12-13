//! `lina::Prelude`: the Lina prelude.
//!
//! Modules see, without an import and after `lina::Core`, the functions of
//! this module and then those of the standard library modules in
//! [`PRELUDE`].
//!
//! The functions here are helpers the other standard library modules write
//! another way or not at all, and none of them reuses a name from those
//! modules, so every standard library name keeps one meaning. The
//! exception are the few names two prelude modules both define (see
//! [`SHARED`]): they dispatch to the module function for the argument's
//! type. Like the other standard library helpers, they return `null` for a
//! `null` subject.

// Allowed: calendar arithmetic on dates jiff keeps within its year range, and
// positions found in the same entry list.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing)]

use std::collections::HashMap;
use std::sync::Arc;

use lina_tree::{BinaryOp, Span};
use lina_value::temporal::{self, LocalTime, OffsetTime};
use lina_value::{Date, Key, Number, Object, Period, RoundingMode, Value, Zoned};

use crate::coerce;
use crate::error::{Result, RuntimeError};
use crate::eval::Interp;
use crate::registry::{BuiltinId, CORE, RegistryBuilder, registry};
use crate::stdlib::util::arg_at;
use crate::stdlib::util::{coerced_text, expecting, function, index_value, key_value, no_overload};

pub(crate) const MODULE: &str = "lina::Prelude";

/// The modules a Lina module sees without an import, in lookup
/// order after `lina::Core`. `lina::core::Numbers` comes before
/// `lina::util::Coercions`, so `toBinary` is the number conversion.
pub const PRELUDE: &[&str] = &[
    MODULE,
    "lina::core::Arrays",
    "lina::core::Strings",
    "lina::core::Objects",
    "lina::core::Numbers",
    "lina::core::Dates",
    "lina::util::Coercions",
    "lina::core::Binaries",
];

/// Whether a builtin module is the prelude (`lina::Prelude`) or `lina::Test`.
pub fn is_lina_module(module: &str) -> bool {
    module == MODULE || module == super::lina_test::MODULE
}

/// Looks a name up in the Lina prelude. `lina::Core` comes first and is
/// not part of it.
pub(crate) fn prelude_lookup(name: &str) -> Option<BuiltinId> {
    debug_assert!(!PRELUDE.contains(&CORE));
    PRELUDE
        .iter()
        .find_map(|module| registry().lookup(module, name))
}

/// A name two prelude modules define: `(name, module when the test
/// holds, test, module otherwise)`.
type Shared = (
    &'static str,
    &'static str,
    fn(&[Value]) -> bool,
    &'static str,
);

/// Names that more than one prelude module defines, for different types of
/// arguments. The Lina prelude dispatches on the argument, so each call still means
/// the module function of its overload.
const SHARED: &[Shared] = &[
    (
        "divideBy",
        "lina::core::Objects",
        is_object,
        "lina::core::Arrays",
    ),
    (
        "takeWhile",
        "lina::core::Objects",
        is_object,
        "lina::core::Arrays",
    ),
    (
        "toBinary",
        "lina::util::Coercions",
        is_string,
        "lina::core::Numbers",
    ),
    (
        "toHex",
        "lina::core::Binaries",
        is_binary,
        "lina::core::Numbers",
    ),
];

/// An object, or `null` with a `(value, key)` callback: one that needs
/// both arguments. A `(item) -> …` callback takes `null` as an array does,
/// as `lina::core::Arrays::takeWhile(null, …)` called by name does.
fn is_object(args: &[Value]) -> bool {
    use crate::stdlib::util::accepts_args;
    match args.first().map(Value::plain) {
        Some(Value::Object(_)) => true,
        Some(Value::Null) => args
            .get(1)
            .is_some_and(|callback| accepts_args(callback, 2) && !accepts_args(callback, 1)),
        _ => false,
    }
}

fn is_string(args: &[Value]) -> bool {
    matches!(args.first().map(Value::plain), Some(Value::String(_)))
}

fn is_binary(args: &[Value]) -> bool {
    matches!(args.first().map(Value::plain), Some(Value::Binary(_)))
}

fn dispatch(interp: &mut Interp<'_>, args: &[Value], span: Span, name: &str) -> Result<Value> {
    let Some((_, special, test, general)) = SHARED.iter().find(|shared| shared.0 == name) else {
        return Err(RuntimeError::internal(format!(
            "no shared builtin `{name}`"
        )));
    };
    let module = if test(args) { special } else { general };
    let id = registry()
        .lookup(module, name)
        .ok_or_else(|| RuntimeError::internal(format!("no builtin {module}::{name}")))?;
    interp.call_builtin(id, args, span)
}

pub(crate) fn register(r: &mut RegistryBuilder) {
    // ---- Functions defined in more than one prelude module ----
    r.func(
        MODULE,
        "divideBy",
        2,
        2,
        "divideBy(items: Array<T>, amount: Number): Array<Array<T>>\ndivideBy(items: Object, amount: Number): Array<Object>\ndivideBy(items: Null, amount: Any): Null",
        "`lina::core::Objects::divideBy` for an object, `lina::core::Arrays::divideBy` otherwise.",
        |interp, args, span| dispatch(interp, args, span, "divideBy"),
    ).example(r#"divideBy(["A1", "B2", "C3"], 2)"#, r#"[["A1", "B2"], ["C3"]]"#);
    r.func(
        MODULE,
        "takeWhile",
        2,
        2,
        "takeWhile(items: Array<T>, condition: (item: T) -> Boolean): Array<T>\ntakeWhile(items: Object, condition: (value: Any, key: Key) -> Boolean): Object\ntakeWhile(items: Null, condition: (item: Nothing) -> Any): Null",
        "`lina::core::Objects::takeWhile` for an object, `lina::core::Arrays::takeWhile` otherwise.",
        |interp, args, span| dispatch(interp, args, span, "takeWhile"),
    ).example(r#"takeWhile([2, 4, 5, 6], (n) -> isEven(n))"#, r#"[2, 4]"#);
    r.func(
        MODULE,
        "toBinary",
        1,
        2,
        "toBinary(number: Number): String\ntoBinary(text: String, encoding: String): Binary\ntoBinary(value: Null): Null",
        "`lina::util::Coercions::toBinary` for a String, `lina::core::Numbers::toBinary` otherwise.",
        |interp, args, span| dispatch(interp, args, span, "toBinary"),
    ).example(r#"toBinary(10)"#, r#""1010""#);
    r.func(
        MODULE,
        "toHex",
        1,
        1,
        "toHex(number: Number): String\ntoHex(content: Binary): String\ntoHex(value: Null): Null",
        "`lina::core::Binaries::toHex` for a Binary, `lina::core::Numbers::toHex` otherwise.",
        |interp, args, span| dispatch(interp, args, span, "toHex"),
    )
    .example(r#"toHex(255)"#, r#""ff""#);

    // ---- objects and arrays ----
    r.func(
        MODULE,
        "deepMerge",
        2,
        2,
        "deepMerge(base: Object, override: Object): Object\ndeepMerge(base: Null, override: Object): Object\ndeepMerge(base: Object, override: Null): Object\ndeepMerge(base: Null, override: Null): Null",
        "Merges `override` into `base` recursively. Entries match by local name, namespace URI and occurrence. Unmatched entries of `base` come first, then the entries of `override`. Two objects merge recursively. For other values `override` wins. A `null` side counts as empty.",
        deep_merge,
    ).example(r#"deepMerge({ship: {city: "Graz", zip: "8010"}}, {ship: {zip: "8020"}})"#, r#"{ship: {city: "Graz", zip: "8020"}}"#);
    r.func(
        MODULE,
        "distinct",
        1,
        1,
        "distinct(items: Array<T>): Array<T>\ndistinct(items: Null): Null",
        "The items without repeats, by `==`, in order of first appearance.",
        distinct,
    )
    .example(
        r#"distinct(["A1", "B2", "A1", "C3", "B2"])"#,
        r#"["A1", "B2", "C3"]"#,
    );
    r.func(
        MODULE,
        "fromEntries",
        1,
        1,
        "fromEntries(entries: Array<{ key: String | Key, value: Any }>): Object\nfromEntries(entries: Null): Null",
        "Builds an object from `{key, value}` entries, in order; repeated keys are kept, other fields are ignored, and an entry without a `value` gives `null`.",
        from_entries,
    ).example(r#"fromEntries([{key: "sku", value: "A1"}, {key: "qty", value: 2}])"#, r#"{sku: "A1", qty: 2}"#);
    r.func(
        MODULE,
        "indexBy",
        2,
        2,
        "indexBy(items: Array<T>, key: (item: T, index: Number) -> String): { _?: T }\nindexBy(items: Null, key: Any): Null",
        "An object of the items by `key(item, index)`, which must be text. Keys are in order of first appearance; for a repeated key the last item wins.",
        index_by,
    ).example(r#"indexBy([{id: "A1", qty: 2}, {id: "B2", qty: 5}], (item) -> item.id)"#, r#"{A1: {id: "A1", qty: 2}, B2: {id: "B2", qty: 5}}"#);
    r.func(
        MODULE,
        "mapValues",
        2,
        2,
        "mapValues(object: Object, mapper: (value: Any, key: Key, index: Number) -> Any): Object\nmapValues(object: Null, mapper: Any): Null",
        "The object with each value replaced by `mapper(value, key, index)`; keys stay as they are.",
        map_values,
    ).example(r#"mapValues({net: 10, tax: 2}, (v) -> v * 100)"#, r#"{net: 1000, tax: 200}"#);
    r.func(
        MODULE,
        "omit",
        2,
        2,
        "omit(object: Object, keys: Array<String>): Object\nomit(object: Null, keys: Array<String>): Null",
        "The entries whose key name is not in `keys`, in order.",
        omit,
    ).example(r#"omit({sku: "A1", qty: 2, internal: true}, ["internal"])"#, r#"{sku: "A1", qty: 2}"#);
    r.func(
        MODULE,
        "pick",
        2,
        2,
        "pick(object: Object, keys: Array<String>): Object\npick(object: Null, keys: Array<String>): Null",
        "The entries whose key name is in `keys`, in the object's order.",
        pick,
    ).example(r#"pick({sku: "A1", qty: 2, internal: true}, ["sku", "qty"])"#, r#"{sku: "A1", qty: 2}"#);

    // ---- numbers and text ----
    r.func(
        MODULE,
        "formatNumber",
        2,
        3,
        "formatNumber(value: Number, scale: Number, mode: String = \"halfUp\"): String\nformatNumber(value: Null, scale: Number, mode: String = \"halfUp\"): Null",
        "The number as plain text with exactly `scale` fraction digits, rounded with `mode` (`up`, `down`, `ceiling`, `floor`, `halfUp`, `halfDown` or `halfEven`).",
        format_number,
    ).example(r#"formatNumber(19.5, 2)"#, r#""19.50""#);
    r.func(
        MODULE,
        "scaleOf",
        1,
        1,
        "scaleOf(value: Number): Number\nscaleOf(value: Null): Null",
        "The number of digits after the decimal point, as written or computed: `1.2300` has scale 4, `5` scale 0.",
        scale_of,
    ).example(r#"scaleOf(19.950)"#, r#"3"#);
    r.func(
        MODULE,
        "withScale",
        2,
        3,
        "withScale(value: Number, scale: Number, mode: String = \"halfUp\"): Number\nwithScale(value: Null, scale: Number, mode: String = \"halfUp\"): Null",
        "The number rounded to `scale` fraction digits with `mode`. Trailing zeros are not kept: `withScale(19.995, 2)` is `20`.",
        with_scale,
    ).example(r#"withScale(2.345, 2)"#, r#"2.35"#);
    r.func(
        MODULE,
        "base64Encode",
        1,
        1,
        "base64Encode(text: String): String\nbase64Encode(text: Null): Null",
        "The base64 text of the UTF-8 bytes of `text`.",
        base64_encode,
    )
    .example(r#"base64Encode("Lina")"#, r#""TGluYQ==""#);
    r.func(
        MODULE,
        "base64Decode",
        1,
        1,
        "base64Decode(base64: String): String\nbase64Decode(base64: Null): Null",
        "The UTF-8 text whose base64 form is `base64`, skipping whitespace. Invalid base64 fails with `InvalidEncoding` (`LR002`), bytes that are not UTF-8 with `CoercionFailed` (`LR002`).",
        base64_decode,
    ).example(r#"base64Decode("TGluYQ==")"#, r#""Lina""#);

    r.func(
        MODULE,
        "urlEncode",
        1,
        1,
        "urlEncode(text: String): String",
        "`text` percent-encoded as a URI component, as `lina::core::URL::encodeURIComponent` does.",
        |interp, args, span| url(interp, args, span, "encodeURIComponent"),
    )
    .example(
        r#"urlEncode("blue mug & cup")"#,
        r#""blue%20mug%20%26%20cup""#,
    );
    r.func(
        MODULE,
        "urlDecode",
        1,
        1,
        "urlDecode(text: String): String",
        "Percent-decoded text, as `lina::core::URL::decodeURIComponent` does.",
        |interp, args, span| url(interp, args, span, "decodeURIComponent"),
    )
    .example(r#"urlDecode("blue%20mug%26cup")"#, r#""blue mug&cup""#);

    // ---- dates and times ----
    r.func(
        MODULE,
        "formatDate",
        2,
        2,
        "formatDate(value: Date | DateTime | LocalDateTime, pattern: String): String\nformatDate(value: Null, pattern: String): Null",
        "The date formatted with a date pattern such as `dd.MM.yyyy`, as `value as String {format: pattern}` does. `XXX` writes a zero offset as `Z`; `ww` and `YYYY` count weeks from Sunday, week 1 holding 1 January, not ISO weeks.",
        format_date,
    ).example(r#"formatDate(("2024-03-15" as Date), "dd.MM.yyyy")"#, r#""15.03.2024""#);
    let adds: [(&'static str, Unit, &'static str, &'static str); 4] = [
        (
            "addDays",
            Unit::Days,
            "addDays(value: Date | DateTime | LocalDateTime, amount: Number): Date | DateTime | LocalDateTime\naddDays(value: Null, amount: Any): Null",
            "The date or date-time `amount` calendar days later (earlier when negative).",
        ),
        (
            "addHours",
            Unit::Hours,
            "addHours(value: DateTime | LocalDateTime | Time | LocalTime, amount: Number): DateTime | LocalDateTime | Time | LocalTime\naddHours(value: Null, amount: Any): Null",
            "The date-time or time `amount` hours later (earlier when negative).",
        ),
        (
            "addMinutes",
            Unit::Minutes,
            "addMinutes(value: DateTime | LocalDateTime | Time | LocalTime, amount: Number): DateTime | LocalDateTime | Time | LocalTime\naddMinutes(value: Null, amount: Any): Null",
            "The date-time or time `amount` minutes later (earlier when negative).",
        ),
        (
            "addSeconds",
            Unit::Seconds,
            "addSeconds(value: DateTime | LocalDateTime | Time | LocalTime, amount: Number): DateTime | LocalDateTime | Time | LocalTime\naddSeconds(value: Null, amount: Any): Null",
            "The date-time or time `amount` seconds later (earlier when negative).",
        ),
    ];
    for (name, unit, signature, doc) in adds {
        r.func(MODULE, name, 2, 2, signature, doc, unit.add_fn());
    }
    let betweens: [(&'static str, Unit, &'static str, &'static str); 3] = [
        (
            "hoursBetween",
            Unit::Hours,
            "hoursBetween(from: DateTime | LocalDateTime, to: DateTime | LocalDateTime): Number",
            "Whole hours from `from` to `to`, negative when `to` is earlier. A LocalDateTime counts as UTC.",
        ),
        (
            "minutesBetween",
            Unit::Minutes,
            "minutesBetween(from: DateTime | LocalDateTime, to: DateTime | LocalDateTime): Number",
            "Whole minutes from `from` to `to`, negative when `to` is earlier. A LocalDateTime counts as UTC.",
        ),
        (
            "secondsBetween",
            Unit::Seconds,
            "secondsBetween(from: DateTime | LocalDateTime, to: DateTime | LocalDateTime): Number",
            "Whole seconds from `from` to `to`, negative when `to` is earlier. A LocalDateTime counts as UTC.",
        ),
    ];
    for (name, unit, signature, doc) in betweens {
        r.func(MODULE, name, 2, 2, signature, doc, unit.between_fn());
    }
    let date_parts: [(
        &'static str,
        &'static str,
        &'static str,
        crate::registry::BuiltinFn,
    ); 4] = [
        (
            "dayOfWeek",
            "dayOfWeek(value: Date | DateTime | LocalDateTime): Number",
            "The ISO day of the week: 1 for Monday to 7 for Sunday.",
            day_of_week,
        ),
        (
            "dayOfYear",
            "dayOfYear(value: Date | DateTime | LocalDateTime): Number",
            "The day of the year, from 1.",
            day_of_year,
        ),
        (
            "daysInMonth",
            "daysInMonth(value: Date | DateTime | LocalDateTime): Number",
            "The number of days in the month of the date.",
            days_in_month,
        ),
        (
            "quarter",
            "quarter(value: Date | DateTime | LocalDateTime): Number",
            "The quarter of the year, 1 to 4.",
            quarter,
        ),
    ];
    for (name, signature, doc, imp) in date_parts {
        r.func(MODULE, name, 1, 1, signature, doc, imp);
    }
    r.func(
        MODULE,
        "offsetSeconds",
        1,
        1,
        "offsetSeconds(value: DateTime | Time): Number",
        "The UTC offset of the value in seconds.",
        offset_seconds,
    )
    .example(
        r#"offsetSeconds(("2024-03-15T09:30:00+01:00" as DateTime))"#,
        r#"3600"#,
    );
    r.func(
        MODULE,
        "withOffset",
        2,
        2,
        "withOffset(value: DateTime | LocalDateTime, zone: String | TimeZone): DateTime",
        "The same instant seen in another zone, as `value >> zone` does.",
        with_offset,
    )
    .example(
        r#"withOffset(("2024-03-15T09:30:00Z" as DateTime), "+05:30")"#,
        r#"|2024-03-15T15:00:00+05:30|"#,
    );
    let ends: [(&'static str, &'static str, crate::registry::BuiltinFn); 5] = [
        (
            "atEndOfDay",
            "atEndOfDay(value: DateTime | LocalDateTime): DateTime | LocalDateTime\n\nThe same date at 23:59:59.",
            at_end_of_day,
        ),
        (
            "atEndOfHour",
            "atEndOfHour(value: DateTime | LocalDateTime | Time | LocalTime): DateTime | LocalDateTime | Time | LocalTime\n\nThe same hour at 59 minutes and 59 seconds.",
            at_end_of_hour,
        ),
        (
            "atEndOfMonth",
            "atEndOfMonth(value: Date | DateTime | LocalDateTime): Date | DateTime | LocalDateTime\n\nThe last day of the month; date-times at 23:59:59.",
            at_end_of_month,
        ),
        (
            "atEndOfWeek",
            "atEndOfWeek(value: Date | DateTime | LocalDateTime): Date | DateTime | LocalDateTime\n\nThe Saturday on or after the date, ending the week that `atBeginningOfWeek` starts; date-times at 23:59:59.",
            at_end_of_week,
        ),
        (
            "atEndOfYear",
            "atEndOfYear(value: Date | DateTime | LocalDateTime): Date | DateTime | LocalDateTime\n\nDecember 31st of the year; date-times at 23:59:59.",
            at_end_of_year,
        ),
    ];
    for (name, text, imp) in ends {
        let (signature, doc) = text.split_once("\n\n").unwrap_or((text, ""));
        r.func(MODULE, name, 1, 1, signature, doc, imp);
    }
    // Examples of the builtins registered in the loops above.
    if let Some(builtin) = r.get_mut(r#"lina::Prelude"#, r#"addDays"#) {
        builtin.example(r#"addDays(("2024-03-15" as Date), 20)"#, r#"|2024-04-04|"#);
    }
    if let Some(builtin) = r.get_mut(r#"lina::Prelude"#, r#"addHours"#) {
        builtin.example(
            r#"addHours(("2024-03-15T21:30:00" as LocalDateTime), 5)"#,
            r#"|2024-03-16T02:30:00|"#,
        );
    }
    if let Some(builtin) = r.get_mut(r#"lina::Prelude"#, r#"addMinutes"#) {
        builtin.example(
            r#"addMinutes(("09:30:00" as LocalTime), 45)"#,
            r#"|10:15:00|"#,
        );
    }
    if let Some(builtin) = r.get_mut(r#"lina::Prelude"#, r#"addSeconds"#) {
        builtin.example(
            r#"addSeconds(("2024-03-15T23:59:30" as LocalDateTime), 45)"#,
            r#"|2024-03-16T00:00:15|"#,
        );
    }
    if let Some(builtin) = r.get_mut(r#"lina::Prelude"#, r#"atEndOfDay"#) {
        builtin.example(
            r#"atEndOfDay(("2024-03-15T09:30:00" as LocalDateTime))"#,
            r#"|2024-03-15T23:59:59|"#,
        );
    }
    if let Some(builtin) = r.get_mut(r#"lina::Prelude"#, r#"atEndOfHour"#) {
        builtin.example(r#"atEndOfHour(("09:30:00" as LocalTime))"#, r#"|09:59:59|"#);
    }
    if let Some(builtin) = r.get_mut(r#"lina::Prelude"#, r#"atEndOfMonth"#) {
        builtin.example(r#"atEndOfMonth(("2024-02-10" as Date))"#, r#"|2024-02-29|"#);
    }
    if let Some(builtin) = r.get_mut(r#"lina::Prelude"#, r#"atEndOfWeek"#) {
        builtin.example(r#"atEndOfWeek(("2024-03-13" as Date))"#, r#"|2024-03-16|"#);
    }
    if let Some(builtin) = r.get_mut(r#"lina::Prelude"#, r#"atEndOfYear"#) {
        builtin.example(r#"atEndOfYear(("2024-03-15" as Date))"#, r#"|2024-12-31|"#);
    }
    if let Some(builtin) = r.get_mut(r#"lina::Prelude"#, r#"dayOfWeek"#) {
        builtin.example(r#"dayOfWeek(("2024-03-15" as Date))"#, r#"5"#);
    }
    if let Some(builtin) = r.get_mut(r#"lina::Prelude"#, r#"dayOfYear"#) {
        builtin.example(r#"dayOfYear(("2024-03-15" as Date))"#, r#"75"#);
    }
    if let Some(builtin) = r.get_mut(r#"lina::Prelude"#, r#"daysInMonth"#) {
        builtin.example(r#"daysInMonth(("2024-02-10" as Date))"#, r#"29"#);
    }
    if let Some(builtin) = r.get_mut(r#"lina::Prelude"#, r#"hoursBetween"#) {
        builtin.example(r#"hoursBetween(("2024-03-15T08:00:00" as LocalDateTime), ("2024-03-15T17:30:00" as LocalDateTime))"#, r#"9"#);
    }
    if let Some(builtin) = r.get_mut(r#"lina::Prelude"#, r#"minutesBetween"#) {
        builtin.example(r#"minutesBetween(("2024-03-15T08:00:00" as LocalDateTime), ("2024-03-15T09:45:00" as LocalDateTime))"#, r#"105"#);
    }
    if let Some(builtin) = r.get_mut(r#"lina::Prelude"#, r#"quarter"#) {
        builtin.example(r#"quarter(("2024-08-15" as Date))"#, r#"3"#);
    }
    if let Some(builtin) = r.get_mut(r#"lina::Prelude"#, r#"secondsBetween"#) {
        builtin.example(r#"secondsBetween(("2024-03-15T09:00:00" as LocalDateTime), ("2024-03-15T09:02:30" as LocalDateTime))"#, r#"150"#);
    }
}

// ---- objects and arrays ----

/// The objects merged, field by field. Each entry counts as work, so a
/// merge of objects whose parts are shared, whose result can be
/// exponentially larger than they are, stops at the run's deadline and
/// memory limit.
fn merge_objects(interp: &mut Interp<'_>, base: &Object, override_: &Object) -> Result<Object> {
    if base.is_empty() || override_.is_empty() {
        return Ok(if base.is_empty() { override_ } else { base }.clone());
    }
    // Pair each override with at most one base entry. Walking backwards
    // lets the first occurrence come off the end of its list first.
    let mut positions = HashMap::<_, Vec<usize>>::new();
    for (index, (key, _)) in override_.entries().iter().enumerate().rev() {
        interp.work(1)?;
        positions
            .entry((&*key.name, key.namespace_uri()))
            .or_default()
            .push(index);
    }
    let mut matched = vec![None; override_.len()];
    let mut entries = Vec::new();
    for (key, value) in base.iter() {
        interp.work(1)?;
        if let Some(position) = positions
            .get_mut(&(&*key.name, key.namespace_uri()))
            .and_then(Vec::pop)
        {
            matched[position] = Some(value.plain());
        } else {
            interp.check_len(entries.len().saturating_add(1))?;
            entries.push((key.clone(), value.clone()));
        }
    }
    interp.check_len(entries.len().saturating_add(override_.len()))?;
    for ((key, value), original) in override_.iter().zip(matched) {
        interp.work(1)?;
        let merged = match (original, value.plain()) {
            (Some(Value::Object(left)), Value::Object(right)) => {
                Value::Object(crate::stdlib::util::with_stack(|| {
                    merge_objects(interp, left, right)
                })?)
            }
            _ => value.clone(),
        };
        entries.push((key.clone(), merged));
    }
    Ok(Object::from_entries(entries))
}

fn deep_merge(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    match (arg_at(args, 0).plain(), arg_at(args, 1).plain()) {
        (Value::Null, Value::Null) => Ok(Value::Null),
        (Value::Object(base), Value::Null) => Ok(Value::Object(base.clone())),
        (Value::Null, Value::Object(override_)) => Ok(Value::Object(override_.clone())),
        (Value::Object(base), Value::Object(override_)) => {
            Ok(Value::Object(merge_objects(interp, base, override_)?))
        }
        _ => Err(no_overload("deepMerge", args)),
    }
}

fn distinct(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    if arg_at(args, 0).is_null() {
        return Ok(Value::Null);
    }
    let Some(items) = arg_at(args, 0).items() else {
        return Err(no_overload("distinct", args));
    };
    // By `==`, as `distinctBy $` compares.
    #[allow(clippy::mutable_key_type)]
    let mut seen = std::collections::HashSet::new();
    let mut out = crate::grow::Items::new(interp);
    for item in items.iter() {
        interp.tick(1)?;
        if seen.insert(crate::ops::Equal(item.clone())) {
            out.push(item)?;
        }
    }
    Ok(Value::array(out.into_vec()))
}

fn from_entries(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    if arg_at(args, 0).is_null() {
        return Ok(Value::Null);
    }
    let Value::Array(items) = arg_at(args, 0).plain() else {
        return Err(no_overload("fromEntries", args));
    };
    interp.check_len(items.len())?;
    let mut entries = Vec::with_capacity(items.len().min(1 << 16));
    for entry in items.iter() {
        let Some(object) = entry.as_object() else {
            return Err(expecting("{key: String, value: Any}", entry));
        };
        let key = match object.get("key").map(Value::plain) {
            Some(Value::String(name)) => Key::new(name.clone()),
            Some(Value::Key(key)) => (**key).clone(),
            _ => return Err(expecting("{key: String, value: Any}", entry)),
        };
        let value = object.get("value").cloned().unwrap_or(Value::Null);
        entries.push((key, value));
    }
    Ok(Value::Object(Object::from_entries(entries)))
}

fn map_values(interp: &mut Interp<'_>, args: &[Value], span: Span) -> Result<Value> {
    if arg_at(args, 0).is_null() {
        return Ok(Value::Null);
    }
    let Value::Object(object) = arg_at(args, 0).plain() else {
        return Err(no_overload("mapValues", args));
    };
    let mapper = function(args, 1, "mapValues")?;
    let mut entries = Vec::with_capacity(object.len());
    for (index, (key, value)) in object.iter().enumerate() {
        interp.tick(1)?;
        let mapped = interp.call(
            mapper,
            &[value.clone(), key_value(key), index_value(index)],
            span,
        )?;
        entries.push((key.clone(), mapped));
    }
    Ok(Value::Object(Object::from_entries(entries)))
}

fn index_by(interp: &mut Interp<'_>, args: &[Value], span: Span) -> Result<Value> {
    if arg_at(args, 0).is_null() {
        return Ok(Value::Null);
    }
    let Some(items) = arg_at(args, 0).items() else {
        return Err(no_overload("indexBy", args));
    };
    let criteria = function(args, 1, "indexBy")?;
    let mut entries: Vec<(Key, Value)> = Vec::new();
    let mut positions: HashMap<String, usize> = HashMap::new();
    for (index, item) in items.iter().enumerate() {
        interp.tick(1)?;
        let key = interp.call(criteria, &[item.clone(), index_value(index)], span)?;
        let name = coerced_text(&key).ok_or_else(|| expecting("String", &key))?;
        match positions.get(&name) {
            Some(position) => entries[*position].1 = item.clone(),
            None => {
                positions.insert(name.clone(), entries.len());
                entries.push((Key::new(name), item.clone()));
            }
        }
    }
    Ok(Value::Object(Object::from_entries(entries)))
}

/// The key names of a `keys` argument.
fn key_names(args: &[Value], name: &str) -> Result<Vec<Arc<str>>> {
    let Value::Array(items) = arg_at(args, 1).plain() else {
        return Err(no_overload(name, args));
    };
    items
        .iter()
        .map(|item| match item.plain() {
            Value::String(text) => Ok(Arc::from(&**text)),
            Value::Key(key) => Ok(Arc::from(&*key.name)),
            _ => Err(expecting("String", item)),
        })
        .collect()
}

fn select_keys(args: &[Value], name: &str, keep: bool) -> Result<Value> {
    if arg_at(args, 0).is_null() {
        return Ok(Value::Null);
    }
    let Value::Object(object) = arg_at(args, 0).plain() else {
        return Err(no_overload(name, args));
    };
    let names = key_names(args, name)?;
    let entries = object
        .iter()
        .filter(|(key, _)| names.iter().any(|name| **name == *key.name) == keep)
        .cloned()
        .collect();
    Ok(Value::Object(Object::from_entries(entries)))
}

fn pick(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    select_keys(args, "pick", true)
}

fn omit(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    select_keys(args, "omit", false)
}

// ---- numbers and text ----

/// The largest scale `withScale` and `formatNumber` accept.
const MAX_SCALE: i64 = 1000;

fn rounding_mode(args: &[Value], name: &str) -> Result<RoundingMode> {
    let Some(mode) = args.get(2) else {
        return Ok(RoundingMode::HalfUp);
    };
    let Value::String(text) = mode.plain() else {
        return Err(expecting("String", mode));
    };
    Ok(match &**text {
        "up" => RoundingMode::Up,
        "down" => RoundingMode::Down,
        "ceiling" => RoundingMode::Ceiling,
        "floor" => RoundingMode::Floor,
        "halfUp" => RoundingMode::HalfUp,
        "halfDown" => RoundingMode::HalfDown,
        "halfEven" => RoundingMode::HalfEven,
        other => {
            return Err(RuntimeError::type_error(format!(
                "`{name}` rounding mode `{other}` is not one of up, down, ceiling, floor, halfUp, halfDown or halfEven"
            )));
        }
    })
}

/// The rounded number of `withScale` and `formatNumber` with its scale and
/// rounding mode, or `None` for a null value.
fn rescale(args: &[Value], name: &str) -> Result<Option<(Number, i64, RoundingMode)>> {
    let value = match arg_at(args, 0).plain() {
        Value::Null => return Ok(None),
        Value::Number(number) => number.clone(),
        _ => return Err(no_overload(name, args)),
    };
    let Value::Number(scale) = arg_at(args, 1).plain() else {
        return Err(expecting("Number", arg_at(args, 1)));
    };
    let scale = scale
        .to_i64()
        .filter(|scale| (0..=MAX_SCALE).contains(scale))
        .ok_or_else(|| {
            RuntimeError::type_error(format!(
                "`{name}` scale must be a whole number from 0 to {MAX_SCALE}, got {scale}"
            ))
        })?;
    let mode = rounding_mode(args, name)?;
    Ok(Some((value.round_to_scale(scale, mode), scale, mode)))
}

fn scale_of(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    match arg_at(args, 0).plain() {
        Value::Null => Ok(Value::Null),
        Value::Number(number) => Ok(Value::from(number.scale().max(0))),
        _ => Err(no_overload("scaleOf", args)),
    }
}

fn with_scale(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    Ok(rescale(args, "withScale")?.map_or(Value::Null, |(number, _, _)| Value::Number(number)))
}

fn format_number(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    // The rounded number prints without trailing zeros; keep `scale` digits.
    Ok(
        rescale(args, "formatNumber")?.map_or(Value::Null, |(number, scale, mode)| {
            Value::string(
                number
                    .to_decimal()
                    .with_scale_round(scale, mode)
                    .to_plain_string(),
            )
        }),
    )
}

fn base64_encode(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    match arg_at(args, 0).plain() {
        Value::Null => Ok(Value::Null),
        Value::String(text) => Ok(Value::string(crate::stdlib::binaries::encode_base64(
            text.as_bytes(),
        ))),
        _ => Err(no_overload("base64Encode", args)),
    }
}

fn base64_decode(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let text = match arg_at(args, 0).plain() {
        Value::Null => return Ok(Value::Null),
        Value::String(text) => text,
        _ => return Err(no_overload("base64Decode", args)),
    };
    let bytes = crate::stdlib::binaries::decode_base64(text)
        .map_err(|reason| crate::stdlib::binaries::invalid_base64(text, &reason))?;
    // Bytes that are not UTF-8 are a failed conversion, as in `Binaries::readLinesWith`.
    String::from_utf8(bytes).map(Value::string).map_err(|error| {
        RuntimeError::coercion(format!(
            "the bytes `base64Decode` decodes are not valid UTF-8: byte {} starts a bad sequence",
            error.utf8_error().valid_up_to()
        ))
    })
}

fn url(interp: &mut Interp<'_>, args: &[Value], span: Span, name: &str) -> Result<Value> {
    let id = registry()
        .lookup("lina::core::URL", name)
        .ok_or_else(|| RuntimeError::internal(format!("no builtin lina::core::URL::{name}")))?;
    interp.call_builtin(id, args, span)
}

// ---- dates and times ----

fn format_date(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let value = arg_at(args, 0).plain();
    match value {
        Value::Null => return Ok(Value::Null),
        Value::Date(_) | Value::DateTime(_) | Value::LocalDateTime(_) => {}
        _ => return Err(no_overload("formatDate", args)),
    }
    let Value::String(pattern) = arg_at(args, 1).plain() else {
        return Err(expecting("String", arg_at(args, 1)));
    };
    match temporal::format_with_pattern(value, pattern, None) {
        Some(Ok(text)) => Ok(Value::string(text)),
        Some(Err(reason)) => Err(RuntimeError::type_error(format!(
            "`formatDate` pattern `{pattern}` is invalid: {reason}"
        ))),
        None => Err(no_overload("formatDate", args)),
    }
}

#[derive(Clone, Copy)]
enum Unit {
    Days,
    Hours,
    Minutes,
    Seconds,
}

impl Unit {
    fn name(self) -> &'static str {
        match self {
            Unit::Days => "addDays",
            Unit::Hours => "addHours",
            Unit::Minutes => "addMinutes",
            Unit::Seconds => "addSeconds",
        }
    }

    fn seconds(self) -> i64 {
        match self {
            Unit::Days => 86_400,
            Unit::Hours => 3_600,
            Unit::Minutes => 60,
            Unit::Seconds => 1,
        }
    }

    fn add_fn(self) -> crate::registry::BuiltinFn {
        match self {
            Unit::Days => |interp, args, _| add(interp, args, Unit::Days),
            Unit::Hours => |interp, args, _| add(interp, args, Unit::Hours),
            Unit::Minutes => |interp, args, _| add(interp, args, Unit::Minutes),
            Unit::Seconds => |interp, args, _| add(interp, args, Unit::Seconds),
        }
    }

    fn between_fn(self) -> crate::registry::BuiltinFn {
        match self {
            Unit::Days => |_, args, _| between(args, Unit::Days, "daysBetween"),
            Unit::Hours => |_, args, _| between(args, Unit::Hours, "hoursBetween"),
            Unit::Minutes => |_, args, _| between(args, Unit::Minutes, "minutesBetween"),
            Unit::Seconds => |_, args, _| between(args, Unit::Seconds, "secondsBetween"),
        }
    }
}

/// `value + amount units`, with Lina's `+` on dates and periods.
fn add(interp: &mut Interp<'_>, args: &[Value], unit: Unit) -> Result<Value> {
    let name = unit.name();
    if arg_at(args, 0).is_null() {
        return Ok(Value::Null);
    }
    let Value::Number(amount) = arg_at(args, 1).plain() else {
        return Err(expecting("Number", arg_at(args, 1)));
    };
    let out_of_range =
        || RuntimeError::arithmetic(format!("`{name}` amount {amount} is out of range"));
    if !amount.is_integer() {
        return Err(RuntimeError::type_error(format!(
            "`{name}` amount {amount} is not a whole number"
        )));
    }
    let whole = amount.to_i64().ok_or_else(out_of_range)?;
    let period = match unit {
        Unit::Days => Period::days(i32::try_from(whole).map_err(|_| out_of_range())?),
        _ => Period::seconds(whole.checked_mul(unit.seconds()).ok_or_else(out_of_range)?),
    };
    match arg_at(args, 0).plain() {
        Value::Date(_) if !matches!(unit, Unit::Days) => Err(no_overload(name, args)),
        Value::Date(_)
        | Value::DateTime(_)
        | Value::LocalDateTime(_)
        | Value::Time(_)
        | Value::LocalTime(_) => crate::ops::binary(
            interp,
            BinaryOp::Add,
            arg_at(args, 0),
            &Value::Period(period),
        )
        .map_err(|_| out_of_range()),
        _ => Err(no_overload(name, args)),
    }
}

/// Nanoseconds since the epoch, local date-times taken as UTC.
fn instant_nanos(value: &Value) -> Option<i128> {
    match value.plain() {
        Value::DateTime(zoned) => Some(zoned.timestamp().as_nanosecond()),
        Value::LocalDateTime(local) => lina_value::Offset::UTC
            .to_timestamp(*local)
            .ok()
            .map(|timestamp| timestamp.as_nanosecond()),
        _ => None,
    }
}

fn between(args: &[Value], unit: Unit, name: &str) -> Result<Value> {
    let (Some(from), Some(to)) = (
        instant_nanos(arg_at(args, 0)),
        instant_nanos(arg_at(args, 1)),
    ) else {
        return Err(no_overload(name, args));
    };
    let per = i128::from(unit.seconds()) * 1_000_000_000;
    let whole = (to - from) / per;
    Ok(Value::Number(Number::from_i64(whole as i64)))
}

/// The date of a date or date-time.
fn date_of(args: &[Value], name: &str) -> Result<Date> {
    match arg_at(args, 0).plain() {
        Value::Date(date) => Ok(*date),
        Value::DateTime(zoned) => Ok(zoned.date()),
        Value::LocalDateTime(local) => Ok(local.date()),
        _ => Err(no_overload(name, args)),
    }
}

fn day_of_week(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let date = date_of(args, "dayOfWeek")?;
    Ok(Value::from(i64::from(
        date.weekday().to_monday_one_offset(),
    )))
}

fn day_of_year(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let date = date_of(args, "dayOfYear")?;
    Ok(Value::from(i64::from(date.day_of_year())))
}

fn days_in_month(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let date = date_of(args, "daysInMonth")?;
    Ok(Value::from(i64::from(date.days_in_month())))
}

fn quarter(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let date = date_of(args, "quarter")?;
    Ok(Value::from(i64::from((date.month() - 1) / 3 + 1)))
}

fn offset_seconds(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let seconds = match arg_at(args, 0).plain() {
        Value::DateTime(zoned) => zoned.offset().seconds(),
        Value::Time(time) => time.offset.seconds(),
        _ => return Err(no_overload("offsetSeconds", args)),
    };
    Ok(Value::from(i64::from(seconds)))
}

fn with_offset(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let zone = match arg_at(args, 1).plain() {
        Value::TimeZone(zone) => Some(zone.clone()),
        // Text that names no zone says so, when the value can take one.
        Value::String(text)
            if matches!(
                arg_at(args, 0).plain(),
                Value::DateTime(_) | Value::LocalDateTime(_)
            ) =>
        {
            Some(crate::stdlib::util::zone_from_text(text)?)
        }
        _ => None,
    };
    zone.and_then(|zone| coerce::shift_zone(arg_at(args, 0), &zone))
        .ok_or_else(|| no_overload("withOffset", args))
}

fn out_of_range() -> RuntimeError {
    RuntimeError::arithmetic("the date or time is out of range")
}

fn last_second() -> LocalTime {
    LocalTime::constant(23, 59, 59, 0)
}

fn zoned_at(zoned: &Zoned, date: Date, time: LocalTime) -> Result<Value> {
    crate::coerce::resolve_local(
        date.to_datetime(time),
        zoned.time_zone(),
        Some(zoned.offset()),
    )
    .map(Value::datetime)
    .map_err(|_| out_of_range())
}

/// Moves a date, keeping the kind of value; date-times end at 23:59:59.
fn at_end(args: &[Value], name: &str, adjust: fn(Date) -> Option<Date>) -> Result<Value> {
    match arg_at(args, 0).plain() {
        Value::Date(date) => Ok(Value::Date(adjust(*date).ok_or_else(out_of_range)?)),
        Value::LocalDateTime(local) => Ok(Value::LocalDateTime(
            adjust(local.date())
                .ok_or_else(out_of_range)?
                .to_datetime(last_second()),
        )),
        Value::DateTime(zoned) => {
            let date = adjust(zoned.date()).ok_or_else(out_of_range)?;
            zoned_at(zoned, date, last_second())
        }
        _ => Err(no_overload(name, args)),
    }
}

fn at_end_of_day(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    match arg_at(args, 0).plain() {
        Value::Date(_) => Err(no_overload("atEndOfDay", args)),
        _ => at_end(args, "atEndOfDay", Some),
    }
}

fn at_end_of_month(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    at_end(args, "atEndOfMonth", |date| Some(date.last_of_month()))
}

fn at_end_of_week(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    at_end(args, "atEndOfWeek", |date| {
        let ahead = 6 - i64::from(date.weekday().to_sunday_zero_offset());
        date.checked_add(jiff::Span::new().days(ahead)).ok()
    })
}

fn at_end_of_year(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    at_end(args, "atEndOfYear", |date| {
        Date::new(date.year(), 12, 31).ok()
    })
}

fn hour_end(time: LocalTime) -> LocalTime {
    LocalTime::new(time.hour(), 59, 59, 0).unwrap_or(time)
}

fn at_end_of_hour(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    Ok(match arg_at(args, 0).plain() {
        Value::LocalTime(time) => Value::LocalTime(hour_end(*time)),
        Value::Time(time) => Value::Time(OffsetTime {
            time: hour_end(time.time),
            offset: time.offset,
        }),
        Value::LocalDateTime(local) => {
            Value::LocalDateTime(local.date().to_datetime(hour_end(local.time())))
        }
        Value::DateTime(zoned) => zoned_at(zoned, zoned.date(), hour_end(zoned.time()))?,
        _ => return Err(no_overload("atEndOfHour", args)),
    })
}
