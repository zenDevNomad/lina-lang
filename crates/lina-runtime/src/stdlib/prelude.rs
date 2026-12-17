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

    // ---- object utilities ----
    r.func(
        MODULE,
        "renameKeys",
        2,
        2,
        "renameKeys(object: Object, mapping: Object): Object\nrenameKeys(object: Null, mapping: Object): Null",
        "Renames entries of `object` whose key name appears in `mapping`, keeping entry order and untouched entries.",
        rename_keys,
    )
    .example(
        r#"renameKeys({first_name: "Ada", age: 36}, {first_name: "firstName"})"#,
        r#"{firstName: "Ada", age: 36}"#,
    );
    r.func(
        MODULE,
        "mapKeysDeep",
        2,
        2,
        "mapKeysDeep(value: Any, mapper: (key: Key) -> String | Key): Any",
        "Recursively transforms every object key at any depth (entering objects and arrays) with `mapper(key)`.",
        map_keys_deep,
    )
    .example(
        r#"mapKeysDeep({user_id: 1, ship_to: {zip_code: "1010"}}, (k) -> camelize(k))"#,
        r#"{userId: 1, shipTo: {zipCode: "1010"}}"#,
    );
    r.func(
        MODULE,
        "removeNulls",
        1,
        2,
        "removeNulls(value: Any, deep: Boolean = false): Any",
        "Removes `null` entries from an object and `null` items from an array. When `deep` is `true`, recurses into nested objects and arrays.",
        remove_nulls,
    )
    .example(
        r#"removeNulls({id: 1, note: null, meta: {tag: null, ok: true}}, true)"#,
        r#"{id: 1, meta: {ok: true}}"#,
    );
    r.func(
        MODULE,
        "removeEmpty",
        1,
        2,
        "removeEmpty(value: Any, deep: Boolean = false): Any",
        "Removes entries or items that are `null`, blank strings, empty arrays, or empty objects. When `deep` is `true`, prunes recursively from the leaves up.",
        remove_empty,
    )
    .example(
        r#"removeEmpty({id: 1, name: "  ", tags: [], nested: {x: ""}}, true)"#,
        r#"{id: 1}"#,
    );
    r.func(
        MODULE,
        "flattenObject",
        1,
        2,
        "flattenObject(object: Object, separator: String = \".\"): Object\nflattenObject(object: Null, separator: String = \".\"): Null",
        "Flattens nested objects into a single-level object whose keys are joined by `separator` (default `\".\"`).",
        flatten_object,
    )
    .example(
        r#"flattenObject({user: {name: "Ada", addr: {city: "Graz"}}, active: true})"#,
        r#"{"user.name": "Ada", "user.addr.city": "Graz", active: true}"#,
    );
    r.func(
        MODULE,
        "getPath",
        2,
        2,
        "getPath(value: Any, path: String | Array<String | Number>): Any",
        "Reads a nested value along a dot-separated path string (e.g. `\"user.items.0.sku\"`) or an array of keys and indexes; returns `null` when any step is missing.",
        get_path,
    )
    .nulls(crate::registry::NullPolicy::Propagates)
    .example(
        r#"getPath({user: {tags: ["vip", "eu"]}}, "user.tags.1")"#,
        r#""eu""#,
    );
    r.func(
        MODULE,
        "hasPath",
        2,
        2,
        "hasPath(value: Any, path: String | Array<String | Number>): Boolean",
        "True when every step of `path` exists in `value`, even if the leaf value itself is `null`.",
        has_path,
    )
    .nulls(crate::registry::NullPolicy::Accepts)
    .example(
        r#"hasPath({user: {note: null}}, "user.note")"#,
        r#"true"#,
    );
    r.func(
        MODULE,
        "invert",
        1,
        1,
        "invert(object: Object): Object\ninvert(object: Null): Null",
        "Swaps each entry's key and scalar value (`{a: \"x\"}` becomes `{x: \"a\"}`).",
        invert_object,
    )
    .example(
        r#"invert({DE: "Germany", AT: "Austria"})"#,
        r#"{Germany: "DE", Austria: "AT"}"#,
    );

    // ---- array and set utilities ----
    r.func(
        MODULE,
        "ensureArray",
        1,
        1,
        "ensureArray(value: Any): Array",
        "Returns `[]` for `null`, `value` unchanged when it is already an `Array`, and `[value]` for any other value.",
        ensure_array,
    )
    .nulls(crate::registry::NullPolicy::Accepts)
    .example(r#"ensureArray({sku: "A1"})"#, r#"[{sku: "A1"}]"#);
    r.func(
        MODULE,
        "compact",
        1,
        1,
        "compact(items: Array<T>): Array<T>\ncompact(items: Null): Null",
        "Removes `null` items from an array while keeping order.",
        compact,
    )
    .example(r#"compact([1, null, 2, null, 3])"#, r#"[1, 2, 3]"#);
    r.func(
        MODULE,
        "flattenDeep",
        1,
        1,
        "flattenDeep(items: Array): Array\nflattenDeep(items: Null): Null",
        "Recursively flattens nested arrays of any depth into one flat array.",
        flatten_deep,
    )
    .example(r#"flattenDeep([1, [2, [3, [4]]], 5])"#, r#"[1, 2, 3, 4, 5]"#);
    r.func(
        MODULE,
        "frequencies",
        1,
        1,
        "frequencies(items: Array): Object\nfrequencies(items: Null): Null",
        "Counts how many times each item occurs, returning an object keyed by item text in order of first appearance.",
        frequencies,
    )
    .example(
        r#"frequencies(["EUR", "USD", "EUR", "GBP", "EUR"])"#,
        r#"{EUR: 3, USD: 1, GBP: 1}"#,
    );
    r.func(
        MODULE,
        "difference",
        2,
        2,
        "difference(left: Array<T>, right: Array<T>): Array<T>\ndifference(left: Null, right: Any): Null",
        "Distinct items in `left` that do not appear in `right` (by `==`), in `left`'s order.",
        difference,
    )
    .example(r#"difference([1, 2, 3, 2], [2, 4])"#, r#"[1, 3]"#);
    r.func(
        MODULE,
        "intersection",
        2,
        2,
        "intersection(left: Array<T>, right: Array<T>): Array<T>\nintersection(left: Null, right: Any): Null",
        "Distinct items present in both `left` and `right` (by `==`), in `left`'s order.",
        intersection,
    )
    .example(r#"intersection([1, 2, 3, 2], [2, 3, 4])"#, r#"[2, 3]"#);
    r.func(
        MODULE,
        "union",
        2,
        2,
        "union(left: Array<T>, right: Array<T>): Array<T>",
        "Distinct items from `left` followed by those from `right` (by `==`), in order of first appearance. A `null` side counts as empty.",
        union,
    )
    .nulls(crate::registry::NullPolicy::Accepts)
    .example(r#"union([1, 2], [2, 3, 4])"#, r#"[1, 2, 3, 4]"#);
    r.func(
        MODULE,
        "zipToObject",
        2,
        2,
        "zipToObject(keys: Array<String>, values: Array<T>): Object\nzipToObject(keys: Null, values: Any): Null",
        "Builds an object by pairing each key in `keys` with the item at the same index in `values` (stopping at the shorter array).",
        zip_to_object,
    )
    .example(
        r#"zipToObject(["sku", "qty"], ["A1", 3])"#,
        r#"{sku: "A1", qty: 3}"#,
    );
    r.func(
        MODULE,
        "avgBy",
        2,
        2,
        "avgBy(items: Array<T>, selector: (item: T) -> Number): Number | Null\navgBy(items: Null, selector: Any): Null",
        "The arithmetic mean of `selector(item)` over `items`, or `null` for an empty array or `null`.",
        avg_by,
    )
    .example(
        r#"avgBy([{price: 10}, {price: 20}, {price: 30}], (item) -> item.price)"#,
        r#"20"#,
    );

    // ---- epoch, time zones, and business days ----
    r.func(
        MODULE,
        "toEpochMillis",
        1,
        1,
        "toEpochMillis(value: DateTime): Number\ntoEpochMillis(value: Null): Null",
        "Milliseconds since the Unix epoch (`1970-01-01T00:00:00Z`).",
        to_epoch_millis,
    )
    .example(
        r#"toEpochMillis("2026-01-01T00:00:00Z" as DateTime)"#,
        r#"1767225600000"#,
    );
    r.func(
        MODULE,
        "fromEpochMillis",
        1,
        1,
        "fromEpochMillis(millis: Number): DateTime\nfromEpochMillis(millis: Null): Null",
        "The UTC `DateTime` for a Unix timestamp in milliseconds.",
        from_epoch_millis,
    )
    .example(
        r#"fromEpochMillis(1767225600000)"#,
        r#"|2026-01-01T00:00:00Z|"#,
    );
    r.func(
        MODULE,
        "toUtc",
        1,
        1,
        "toUtc(value: DateTime): DateTime\ntoUtc(value: Null): Null",
        "The same instant expressed in UTC (`Z`).",
        to_utc,
    )
    .example(
        r#"toUtc("2026-06-01T14:00:00+02:00" as DateTime)"#,
        r#"|2026-06-01T12:00:00Z|"#,
    );
    r.func(
        MODULE,
        "inTimeZone",
        2,
        2,
        "inTimeZone(value: DateTime, zone: String | TimeZone): DateTime\ninTimeZone(value: Null, zone: Any): Null",
        "The same instant expressed in `zone` (an IANA zone such as `\"Europe/Vienna\"` or an offset such as `\"+02:00\"`).",
        in_time_zone,
    )
    .example(
        r#"inTimeZone("2026-06-01T12:00:00Z" as DateTime, "+02:00")"#,
        r#"|2026-06-01T14:00:00+02:00|"#,
    );
    r.func(
        MODULE,
        "isWeekend",
        1,
        1,
        "isWeekend(value: Date | DateTime | LocalDateTime): Boolean\nisWeekend(value: Null): Null",
        "True when `value` falls on Saturday or Sunday.",
        is_weekend,
    )
    .example(r#"isWeekend(|2026-06-06|)"#, r#"true"#);
    r.func(
        MODULE,
        "isBusinessDay",
        1,
        1,
        "isBusinessDay(value: Date | DateTime | LocalDateTime): Boolean\nisBusinessDay(value: Null): Null",
        "True when `value` falls on Monday through Friday.",
        is_business_day,
    )
    .example(r#"isBusinessDay(|2026-06-08|)"#, r#"true"#);
    r.func(
        MODULE,
        "addBusinessDays",
        2,
        2,
        "addBusinessDays(value: Date | DateTime | LocalDateTime, days: Number): Date | DateTime | LocalDateTime\naddBusinessDays(value: Null, days: Number): Null",
        "Advances (or moves back when `days` is negative) by `days` Monday–Friday business days, skipping weekends.",
        add_business_days,
    )
    .example(r#"addBusinessDays(|2026-06-05|, 1)"#, r#"|2026-06-08|"#);
    r.func(
        MODULE,
        "businessDaysBetween",
        2,
        2,
        "businessDaysBetween(start: Date | DateTime | LocalDateTime, end: Date | DateTime | LocalDateTime): Number\nbusinessDaysBetween(start: Null, end: Any): Null",
        "The signed count of Monday–Friday business days between `start` (exclusive) and `end` (inclusive).",
        business_days_between,
    )
    .example(r#"businessDaysBetween(|2026-06-05|, |2026-06-09|)"#, r#"2"#);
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

// ---- new object, array, and date utilities ----

fn strict_text_val(value: &Value) -> Result<&str> {
    match value.plain() {
        Value::String(s) => Ok(s),
        Value::Key(k) => Ok(&k.name),
        other => Err(expecting("String", other)),
    }
}

fn rename_keys(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let first = arg_at(args, 0).plain();
    if first.is_null() {
        return Ok(Value::Null);
    }
    let Some(obj) = first.as_object() else {
        return Err(expecting("Object", first));
    };
    let Some(map_obj) = arg_at(args, 1).plain().as_object() else {
        return Err(expecting("Object", arg_at(args, 1).plain()));
    };
    let mut renames = HashMap::with_capacity(map_obj.len());
    for (k, v) in map_obj.entries() {
        let target = strict_text_val(v)?;
        renames.insert(k.name.to_string(), target.to_owned());
    }
    let entries: Vec<(Key, Value)> = obj
        .entries()
        .iter()
        .map(|(k, v)| {
            let next_key = match renames.get(&*k.name) {
                Some(new_name) => Key::from(new_name.as_str()),
                None => k.clone(),
            };
            (next_key, v.clone())
        })
        .collect();
    Ok(Value::Object(Object::from_entries(entries)))
}

fn map_keys_deep(interp: &mut Interp<'_>, args: &[Value], span: Span) -> Result<Value> {
    let mapper_val = function(args, 1, "mapKeysDeep")?;
    let Value::Function(mapper) = mapper_val.plain() else {
        return Err(expecting("Function", mapper_val.plain()));
    };
    map_keys_deep_rec(interp, arg_at(args, 0), mapper, span, 0)
}

fn map_keys_deep_rec(
    interp: &mut Interp<'_>,
    value: &Value,
    mapper: &lina_value::Function,
    span: Span,
    depth: usize,
) -> Result<Value> {
    if depth > 512 {
        return Err(RuntimeError::limit("maximum nesting depth exceeded"));
    }
    match value.plain() {
        Value::Object(obj) => {
            let mut entries = Vec::with_capacity(obj.len());
            for (k, v) in obj.entries() {
                let key_val = key_value(k);
                let mapped_key_val = interp.call_function(mapper, &[key_val], true, span)?;
                let mapped_name = strict_text_val(&mapped_key_val)?.to_owned();
                let mapped_key = Key::from(mapped_name.as_str());
                let mapped_val = map_keys_deep_rec(interp, v, mapper, span, depth + 1)?;
                entries.push((mapped_key, mapped_val));
            }
            Ok(Value::Object(Object::from_entries(entries)))
        }
        Value::Array(items) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items.iter() {
                out.push(map_keys_deep_rec(interp, item, mapper, span, depth + 1)?);
            }
            Ok(Value::array(out))
        }
        _ => Ok(value.clone()),
    }
}

fn bool_opt(args: &[Value], index: usize, _name: &str) -> Result<bool> {
    match args.get(index).map(Value::plain) {
        None | Some(Value::Null) => Ok(false),
        Some(Value::Bool(b)) => Ok(*b),
        Some(other) => Err(expecting("Boolean", other)),
    }
}

fn remove_nulls(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let deep = bool_opt(args, 1, "removeNulls")?;
    prune_value(interp, arg_at(args, 0), false, deep, 0)
}

fn remove_empty(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let deep = bool_opt(args, 1, "removeEmpty")?;
    prune_value(interp, arg_at(args, 0), true, deep, 0)
}

fn is_empty_value(v: &Value) -> bool {
    match v.plain() {
        Value::Null => true,
        Value::String(s) => s.chars().all(char::is_whitespace),
        Value::Array(items) => items.is_empty(),
        Value::Object(obj) => obj.is_empty(),
        _ => false,
    }
}

fn prune_value(
    interp: &mut Interp<'_>,
    value: &Value,
    drop_empty: bool,
    deep: bool,
    depth: usize,
) -> Result<Value> {
    if depth > 512 {
        return Err(RuntimeError::limit("maximum nesting depth exceeded"));
    }
    match value.plain() {
        Value::Object(obj) => {
            let mut entries = Vec::with_capacity(obj.len());
            for (k, v) in obj.entries() {
                let next = if deep {
                    prune_value(interp, v, drop_empty, true, depth + 1)?
                } else {
                    v.clone()
                };
                let skip = if drop_empty {
                    is_empty_value(&next)
                } else {
                    next.plain().is_null()
                };
                if !skip {
                    entries.push((k.clone(), next));
                }
            }
            Ok(Value::Object(Object::from_entries(entries)))
        }
        Value::Array(items) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items.iter() {
                let next = if deep {
                    prune_value(interp, item, drop_empty, true, depth + 1)?
                } else {
                    item.clone()
                };
                let skip = if drop_empty {
                    is_empty_value(&next)
                } else {
                    next.plain().is_null()
                };
                if !skip {
                    out.push(next);
                }
            }
            Ok(Value::array(out))
        }
        _ => Ok(value.clone()),
    }
}

fn flatten_object(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let first = arg_at(args, 0).plain();
    if first.is_null() {
        return Ok(Value::Null);
    }
    let Some(obj) = first.as_object() else {
        return Err(expecting("Object", first));
    };
    let sep = match args.get(1).map(Value::plain) {
        None | Some(Value::Null) => ".".to_owned(),
        Some(other) => strict_text_val(other)?.to_owned(),
    };
    let mut entries = Vec::new();
    flatten_object_rec(interp, obj, "", &sep, &mut entries, 0)?;
    let out = Value::Object(Object::from_entries(entries));
    interp.check_size(&out)?;
    Ok(out)
}

fn flatten_object_rec(
    interp: &mut Interp<'_>,
    obj: &Object,
    prefix: &str,
    sep: &str,
    out: &mut Vec<(Key, Value)>,
    depth: usize,
) -> Result<()> {
    if depth > 512 {
        return Err(RuntimeError::limit("maximum nesting depth exceeded"));
    }
    for (k, v) in obj.entries() {
        let key = if prefix.is_empty() {
            k.name.to_string()
        } else {
            format!("{prefix}{sep}{}", &*k.name)
        };
        match v.plain() {
            Value::Object(nested) if !nested.is_empty() => {
                flatten_object_rec(interp, nested, &key, sep, out, depth + 1)?;
            }
            _ => {
                out.push((Key::from(key.as_str()), v.clone()));
            }
        }
    }
    Ok(())
}

enum PathStep {
    Field(String),
    Index(i64),
}

fn parse_path_steps(value: &Value, name: &str) -> Result<Vec<PathStep>> {
    match value.plain() {
        Value::String(s) => {
            if s.is_empty() {
                return Ok(Vec::new());
            }
            let mut steps = Vec::new();
            for part in s.split('.') {
                if let Ok(idx) = part.parse::<i64>() {
                    steps.push(PathStep::Index(idx));
                } else {
                    steps.push(PathStep::Field(part.to_owned()));
                }
            }
            Ok(steps)
        }
        Value::Array(items) => {
            let mut steps = Vec::with_capacity(items.len());
            for item in items.iter() {
                match item.plain() {
                    Value::String(s) => steps.push(PathStep::Field(s.to_string())),
                    Value::Key(k) => steps.push(PathStep::Field(k.name.to_string())),
                    Value::Number(n) => {
                        let idx = n.to_i64().ok_or_else(|| {
                            RuntimeError::arithmetic(format!(
                                "`{name}` path index must be a whole number, got {}",
                                n.to_canonical_string()
                            ))
                        })?;
                        steps.push(PathStep::Index(idx));
                    }
                    other => return Err(expecting("String or Number", other)),
                }
            }
            Ok(steps)
        }
        other => Err(expecting("String or Array", other)),
    }
}

fn walk_path<'a>(root: &'a Value, steps: &[PathStep]) -> Option<&'a Value> {
    let mut cur = root;
    for step in steps {
        match (cur.plain(), step) {
            (Value::Object(obj), PathStep::Field(name)) => {
                cur = obj.get(name.as_str())?;
            }
            (Value::Object(obj), PathStep::Index(idx)) => {
                let key = idx.to_string();
                cur = obj.get(key.as_str())?;
            }
            (Value::Array(items), PathStep::Index(idx)) => {
                let pos = if *idx < 0 {
                    items.len().checked_sub(idx.unsigned_abs() as usize)?
                } else {
                    usize::try_from(*idx).ok()?
                };
                cur = items.get(pos)?;
            }
            _ => return None,
        }
    }
    Some(cur)
}

fn get_path(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let root = arg_at(args, 0);
    if root.plain().is_null() {
        return Ok(Value::Null);
    }
    let steps = parse_path_steps(arg_at(args, 1), "getPath")?;
    Ok(walk_path(root, &steps).cloned().unwrap_or(Value::Null))
}

fn has_path(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let root = arg_at(args, 0);
    let steps = parse_path_steps(arg_at(args, 1), "hasPath")?;
    if root.plain().is_null() {
        return Ok(Value::Bool(steps.is_empty()));
    }
    Ok(Value::Bool(walk_path(root, &steps).is_some()))
}

fn scalar_key_text(v: &Value) -> Option<String> {
    match v.plain() {
        Value::String(s) => Some(s.to_string()),
        Value::Key(k) => Some(k.name.to_string()),
        Value::Number(n) => Some(n.to_canonical_string()),
        Value::Bool(b) => Some(if *b { "true" } else { "false" }.to_owned()),
        other => coerce::to_string(other, None).ok(),
    }
}

fn invert_object(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let first = arg_at(args, 0).plain();
    if first.is_null() {
        return Ok(Value::Null);
    }
    let Some(obj) = first.as_object() else {
        return Err(expecting("Object", first));
    };
    let mut entries = Vec::with_capacity(obj.len());
    for (k, v) in obj.entries() {
        let new_key = scalar_key_text(v).ok_or_else(|| expecting("String", v.plain()))?;
        entries.push((Key::from(new_key.as_str()), Value::string(&*k.name)));
    }
    Ok(Value::Object(Object::from_entries(entries)))
}

fn ensure_array(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let v = arg_at(args, 0);
    match v.plain() {
        Value::Null => Ok(Value::array(Vec::new())),
        Value::Array(_) => Ok(v.clone()),
        _ => Ok(Value::array(vec![v.clone()])),
    }
}

fn compact(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let first = arg_at(args, 0).plain();
    if first.is_null() {
        return Ok(Value::Null);
    }
    let Some(items) = first.as_array() else {
        return Err(expecting("Array", first));
    };
    Ok(Value::array(
        items
            .iter()
            .filter(|item| !item.plain().is_null())
            .cloned()
            .collect(),
    ))
}

fn flatten_deep(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let first = arg_at(args, 0).plain();
    if first.is_null() {
        return Ok(Value::Null);
    }
    let Some(items) = first.as_array() else {
        return Err(expecting("Array", first));
    };
    let mut out = Vec::new();
    flatten_deep_rec(items, &mut out, 0)?;
    let val = Value::array(out);
    interp.check_size(&val)?;
    Ok(val)
}

fn flatten_deep_rec(items: &[Value], out: &mut Vec<Value>, depth: usize) -> Result<()> {
    if depth > 512 {
        return Err(RuntimeError::limit("maximum nesting depth exceeded"));
    }
    for item in items {
        if let Value::Array(nested) = item.plain() {
            flatten_deep_rec(nested, out, depth + 1)?;
        } else {
            out.push(item.clone());
        }
    }
    Ok(())
}

fn frequencies(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let first = arg_at(args, 0).plain();
    if first.is_null() {
        return Ok(Value::Null);
    }
    let Some(items) = first.as_array() else {
        return Err(expecting("Array", first));
    };
    let mut order: Vec<String> = Vec::new();
    let mut counts: HashMap<String, i64> = HashMap::new();
    for item in items {
        let key = scalar_key_text(item).unwrap_or_else(|| "null".to_owned());
        if let Some(c) = counts.get_mut(&key) {
            *c += 1;
        } else {
            order.push(key.clone());
            counts.insert(key, 1);
        }
    }
    let entries: Vec<(Key, Value)> = order
        .into_iter()
        .map(|k| {
            let count = counts[&k];
            (Key::from(k.as_str()), Value::from(count))
        })
        .collect();
    let val = Value::Object(Object::from_entries(entries));
    interp.check_size(&val)?;
    Ok(val)
}

fn value_contains(haystack: &[Value], needle: &Value) -> bool {
    haystack.iter().any(|item| crate::ops::equals(item, needle))
}

fn difference(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let first = arg_at(args, 0).plain();
    if first.is_null() {
        return Ok(Value::Null);
    }
    let Some(left) = first.as_array() else {
        return Err(expecting("Array", first));
    };
    let right_val = arg_at(args, 1).plain();
    let right: &[Value] = if right_val.is_null() {
        &[]
    } else if let Some(arr) = right_val.as_array() {
        arr
    } else {
        return Err(expecting("Array", right_val));
    };
    let mut out = Vec::new();
    for item in left {
        if !value_contains(right, item) && !value_contains(&out, item) {
            out.push(item.clone());
        }
    }
    let val = Value::array(out);
    interp.check_size(&val)?;
    Ok(val)
}

fn intersection(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let first = arg_at(args, 0).plain();
    if first.is_null() {
        return Ok(Value::Null);
    }
    let Some(left) = first.as_array() else {
        return Err(expecting("Array", first));
    };
    let right_val = arg_at(args, 1).plain();
    if right_val.is_null() {
        return Ok(Value::array(Vec::new()));
    }
    let Some(right) = right_val.as_array() else {
        return Err(expecting("Array", right_val));
    };
    let mut out = Vec::new();
    for item in left {
        if value_contains(right, item) && !value_contains(&out, item) {
            out.push(item.clone());
        }
    }
    let val = Value::array(out);
    interp.check_size(&val)?;
    Ok(val)
}

fn union(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let left_val = arg_at(args, 0).plain();
    let right_val = arg_at(args, 1).plain();
    let left: &[Value] = if left_val.is_null() {
        &[]
    } else if let Some(arr) = left_val.as_array() {
        arr
    } else {
        return Err(expecting("Array", left_val));
    };
    let right: &[Value] = if right_val.is_null() {
        &[]
    } else if let Some(arr) = right_val.as_array() {
        arr
    } else {
        return Err(expecting("Array", right_val));
    };
    let mut out = Vec::new();
    for item in left.iter().chain(right.iter()) {
        if !value_contains(&out, item) {
            out.push(item.clone());
        }
    }
    let val = Value::array(out);
    interp.check_size(&val)?;
    Ok(val)
}

fn zip_to_object(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let keys_val = arg_at(args, 0).plain();
    if keys_val.is_null() {
        return Ok(Value::Null);
    }
    let Some(keys) = keys_val.as_array() else {
        return Err(expecting("Array", keys_val));
    };
    let vals_val = arg_at(args, 1).plain();
    if vals_val.is_null() {
        return Ok(Value::Object(Object::from_entries(Vec::new())));
    }
    let Some(vals) = vals_val.as_array() else {
        return Err(expecting("Array", vals_val));
    };
    let len = keys.len().min(vals.len());
    let mut entries = Vec::with_capacity(len);
    for (k, v) in keys.iter().zip(vals.iter()) {
        let key_name = strict_text_val(k)?;
        entries.push((Key::from(key_name), v.clone()));
    }
    let val = Value::Object(Object::from_entries(entries));
    interp.check_size(&val)?;
    Ok(val)
}

fn avg_by(interp: &mut Interp<'_>, args: &[Value], span: Span) -> Result<Value> {
    let first = arg_at(args, 0).plain();
    if first.is_null() {
        return Ok(Value::Null);
    }
    let Some(items) = first.as_array() else {
        return Err(expecting("Array", first));
    };
    let selector_val = function(args, 1, "avgBy")?;
    let Value::Function(selector) = selector_val.plain() else {
        return Err(expecting("Function", selector_val.plain()));
    };
    if items.is_empty() {
        return Ok(Value::Null);
    }
    let mut sum = Number::from(0i64);
    for (i, item) in items.iter().enumerate() {
        let val = interp.call_function(selector, &[item.clone(), index_value(i)], true, span)?;
        let Some(n) = val.plain().as_number() else {
            return Err(expecting("Number", val.plain()));
        };
        sum = sum
            .add(n)
            .map_err(|_| RuntimeError::arithmetic("numeric overflow"))?;
    }
    let count = Number::from(items.len() as i64);
    let avg = sum
        .div(&count)
        .map_err(|_| RuntimeError::arithmetic("numeric overflow"))?;
    Ok(Value::Number(avg))
}

fn to_epoch_millis(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let first = arg_at(args, 0).plain();
    if first.is_null() {
        return Ok(Value::Null);
    }
    match first {
        Value::DateTime(zoned) => Ok(Value::from(zoned.timestamp().as_millisecond())),
        _ => Err(no_overload("toEpochMillis", args)),
    }
}

fn from_epoch_millis(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let first = arg_at(args, 0).plain();
    if first.is_null() {
        return Ok(Value::Null);
    }
    let Some(n) = first.as_number() else {
        return Err(no_overload("fromEpochMillis", args));
    };
    let Some(ms) = n.to_i64() else {
        return Err(out_of_range());
    };
    let ts = jiff::Timestamp::from_millisecond(ms).map_err(|_| out_of_range())?;
    Ok(Value::datetime(ts.to_zoned(jiff::tz::TimeZone::UTC)))
}

fn to_utc(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let first = arg_at(args, 0).plain();
    if first.is_null() {
        return Ok(Value::Null);
    }
    match first {
        Value::DateTime(zoned) => Ok(Value::datetime(zoned.with_time_zone(jiff::tz::TimeZone::UTC))),
        _ => Err(no_overload("toUtc", args)),
    }
}

fn in_time_zone(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let first = arg_at(args, 0).plain();
    if first.is_null() {
        return Ok(Value::Null);
    }
    let zone = match arg_at(args, 1).plain() {
        Value::TimeZone(z) => z.clone(),
        Value::String(text) => crate::stdlib::util::zone_from_text(text)?,
        _ => return Err(no_overload("inTimeZone", args)),
    };
    match first {
        Value::DateTime(zoned) => Ok(Value::datetime(zoned.with_time_zone(zone))),
        _ => Err(no_overload("inTimeZone", args)),
    }
}

fn is_weekend_date(date: Date) -> bool {
    matches!(date.weekday().to_monday_one_offset(), 6 | 7)
}

fn is_weekend(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    if arg_at(args, 0).plain().is_null() {
        return Ok(Value::Null);
    }
    let date = date_of(args, "isWeekend")?;
    Ok(Value::Bool(is_weekend_date(date)))
}

fn is_business_day(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    if arg_at(args, 0).plain().is_null() {
        return Ok(Value::Null);
    }
    let date = date_of(args, "isBusinessDay")?;
    Ok(Value::Bool(!is_weekend_date(date)))
}

fn step_business_days(mut date: Date, days: i64) -> Result<Date> {
    if days == 0 {
        return Ok(date);
    }
    let step = if days > 0 { 1i64 } else { -1i64 };
    let mut remaining = days.unsigned_abs();
    // Advance onto a weekday first if starting on a weekend.
    while is_weekend_date(date) {
        date = date
            .checked_add(jiff::Span::new().days(step))
            .map_err(|_| out_of_range())?;
        if !is_weekend_date(date) {
            remaining -= 1;
            if remaining == 0 {
                return Ok(date);
            }
        }
    }
    // Fast-forward full 5-business-day weeks (7 calendar days each).
    let full_weeks = remaining / 5;
    if full_weeks > 0 {
        let skip = i64::try_from(full_weeks)
            .ok()
            .and_then(|w| w.checked_mul(7))
            .and_then(|d| d.checked_mul(step))
            .ok_or_else(out_of_range)?;
        date = date
            .checked_add(jiff::Span::new().days(skip))
            .map_err(|_| out_of_range())?;
        remaining %= 5;
    }
    while remaining > 0 {
        date = date
            .checked_add(jiff::Span::new().days(step))
            .map_err(|_| out_of_range())?;
        if !is_weekend_date(date) {
            remaining -= 1;
        }
    }
    Ok(date)
}

fn add_business_days(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let first = arg_at(args, 0).plain();
    if first.is_null() {
        return Ok(Value::Null);
    }
    let Some(n) = arg_at(args, 1).plain().as_number() else {
        return Err(no_overload("addBusinessDays", args));
    };
    let days = crate::stdlib::util::whole_number(n, "days")?;
    match first {
        Value::Date(date) => Ok(Value::Date(step_business_days(*date, days)?)),
        Value::LocalDateTime(local) => {
            let next = step_business_days(local.date(), days)?;
            Ok(Value::LocalDateTime(next.to_datetime(local.time())))
        }
        Value::DateTime(zoned) => {
            let next = step_business_days(zoned.date(), days)?;
            zoned_at(zoned, next, zoned.time())
        }
        _ => Err(no_overload("addBusinessDays", args)),
    }
}

fn business_days_between(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    if arg_at(args, 0).plain().is_null() || arg_at(args, 1).plain().is_null() {
        return Ok(Value::Null);
    }
    let extract = |v: &Value| -> Result<Date> {
        match v.plain() {
            Value::Date(d) => Ok(*d),
            Value::DateTime(z) => Ok(z.date()),
            Value::LocalDateTime(l) => Ok(l.date()),
            _ => Err(no_overload("businessDaysBetween", args)),
        }
    };
    let start = extract(arg_at(args, 0))?;
    let end = extract(arg_at(args, 1))?;
    if start == end {
        return Ok(Value::from(0i64));
    }
    let (lo, hi, sign) = if start < end {
        (start, end, 1i64)
    } else {
        (end, start, -1i64)
    };
    let total_days = lo
        .until(hi)
        .map_err(|_| out_of_range())?
        .get_days();
    let total = i64::from(total_days);
    let full_weeks = total / 7;
    let rem = total % 7;
    let mut count = full_weeks * 5;
    let mut cur = lo
        .checked_add(jiff::Span::new().days(full_weeks * 7))
        .map_err(|_| out_of_range())?;
    for _ in 0..rem {
        cur = cur
            .checked_add(jiff::Span::new().days(1))
            .map_err(|_| out_of_range())?;
        if !is_weekend_date(cur) {
            count += 1;
        }
    }
    Ok(Value::from(count * sign))
}
