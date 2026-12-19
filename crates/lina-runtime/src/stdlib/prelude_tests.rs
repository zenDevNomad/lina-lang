//! Tests of Lina's prelude, `lina::Prelude`.

use std::collections::HashMap;

use crate::{CompileOptions, NoModules, RunOptions, compile, run};

fn eval(parsed: lina_tree::Parsed) -> Result<String, String> {
    assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
    let program = compile(&parsed.module, &NoModules, &CompileOptions::default())
        .map_err(|errors| errors[0].message.clone())?;
    run(&program, &HashMap::new(), &RunOptions::default())
        .map(|value| format!("{value:?}"))
        .map_err(|error| error.message)
}

fn lina(body: &str) -> String {
    eval(lina_lower::parse(&format!("%lina 0.1\n---\n{body}")))
        .unwrap_or_else(|error| panic!("{body}: {error}"))
}

#[test]
fn helpers_have_their_documented_meaning() {
    assert_eq!(
        lina("deepMerge({ a: { x: 1, y: 2 }, b: 1 }, { a: { y: 3 }, c: 4 })"),
        "{\"b\": 1, \"a\": {\"x\": 1, \"y\": 3}, \"c\": 4}"
    );
    assert_eq!(lina("distinct([1, 2, 1, \"1\"])"), "[1, 2, \"1\"]");
    assert_eq!(
        lina("fromEntries([{ key: \"a\", value: 1 }])"),
        "{\"a\": 1}"
    );
    assert_eq!(
        lina("indexBy([{ id: 1, v: \"a\" }, { id: 1, v: \"b\" }], (item) -> item.id as String)"),
        "{\"1\": {\"id\": 1, \"v\": \"b\"}}"
    );
    assert_eq!(lina("pick({ a: 1, b: 2 }, [\"b\"])"), "{\"b\": 2}");
    assert_eq!(lina("omit({ a: 1, b: 2 }, [\"b\"])"), "{\"a\": 1}");
    assert_eq!(
        lina("mapValues({ a: 1 }, (value, key, index) -> value + index)"),
        "{\"a\": 1}"
    );
    assert_eq!(lina("formatNumber(19.995, 2)"), "\"20.00\"");
    assert_eq!(lina("withScale(2.345, 2, \"halfEven\")"), "2.34");
    assert_eq!(lina("scaleOf(toNumber(\"1.2300\"))"), "4");
    assert_eq!(lina("base64Decode(base64Encode(\"é\"))"), "\"é\"");
    assert_eq!(
        lina("formatDate(toDate(\"2020-03-05\"), \"dd.MM.yyyy\")"),
        "\"05.03.2020\""
    );
    assert_eq!(lina("addDays(toDate(\"2020-02-28\"), 2)"), "|2020-03-01|");
    assert_eq!(lina("quarter(toDate(\"2020-08-01\"))"), "3");
    assert_eq!(lina("dayOfWeek(toDate(\"2026-03-15\"))"), "7");
    assert_eq!(lina("atEndOfWeek(toDate(\"2026-03-15\"))"), "|2026-03-21|");
}

#[test]
fn shared_names_dispatch_on_the_argument() {
    assert_eq!(lina("divideBy([1, 2, 3], 2)"), "[[1, 2], [3]]");
    assert_eq!(
        lina("divideBy({ a: 1, b: 2 }, 1)"),
        "[{\"a\": 1}, {\"b\": 2}]"
    );
    assert_eq!(lina("toBinary(5)"), "\"101\"");
}

#[test]
fn helpers_reject_out_of_range_amounts() {
    let error = eval(lina_lower::parse(
        "%lina 0.1\n---\naddHours(toDateTime(\"2020-01-01T00:00:00Z\"), 9000000000000000)",
    ))
    .unwrap_err();
    assert!(error.contains("out of range"), "{error}");
}

/// Functions that rebuild a date-time from its wall clock keep the
/// instant's own offset in the hour that repeats when clocks go back, and
/// move forward over the hour that is skipped when they go forward.
#[test]
fn wall_clock_functions_keep_the_offset_in_daylight_saving_changes() {
    let at = |call: &str, text: &str| {
        lina(&format!(
            "{call}(\"{text}[Europe/Berlin]\" as DateTime) as String"
        ))
    };
    // Clocks go back on 2024-10-27: 02:00 to 02:59 happens at +02:00, then
    // again at +01:00.
    let second = "2024-10-27T02:30:00+01:00";
    let first = "2024-10-27T02:30:00+02:00";
    assert_eq!(
        at("atBeginningOfHour", second),
        "\"2024-10-27T02:00:00+01:00\""
    );
    assert_eq!(at("atEndOfHour", second), "\"2024-10-27T02:59:59+01:00\"");
    assert_eq!(
        at("atBeginningOfHour", first),
        "\"2024-10-27T02:00:00+02:00\""
    );
    assert_eq!(at("atEndOfHour", first), "\"2024-10-27T02:59:59+02:00\"");
    // Moving to another day takes the offset the zone has there.
    assert_eq!(
        at("atBeginningOfDay", second),
        "\"2024-10-27T00:00:00+02:00\""
    );
    assert_eq!(at("atEndOfDay", second), "\"2024-10-27T23:59:59+01:00\"");
    assert_eq!(
        at("atBeginningOfWeek", second),
        "\"2024-10-27T00:00:00+02:00\""
    );
    assert_eq!(at("atEndOfWeek", second), "\"2024-11-02T23:59:59+01:00\"");
    assert_eq!(
        at("atBeginningOfMonth", second),
        "\"2024-10-01T00:00:00+02:00\""
    );
    assert_eq!(at("atEndOfMonth", second), "\"2024-10-31T23:59:59+01:00\"");
    assert_eq!(
        at("atBeginningOfYear", second),
        "\"2024-01-01T00:00:00+01:00\""
    );
    assert_eq!(at("atEndOfYear", second), "\"2024-12-31T23:59:59+01:00\"");
    // Clocks go forward on 2024-03-31: 02:00 to 02:59 does not exist.
    let after = "2024-03-31T03:30:00+02:00";
    assert_eq!(
        at("atBeginningOfHour", after),
        "\"2024-03-31T03:00:00+02:00\""
    );
    assert_eq!(at("atEndOfHour", after), "\"2024-03-31T03:59:59+02:00\"");
    let before = "2024-03-31T01:30:00+01:00";
    assert_eq!(
        at("atBeginningOfHour", before),
        "\"2024-03-31T01:00:00+01:00\""
    );
    assert_eq!(at("atEndOfHour", before), "\"2024-03-31T01:59:59+01:00\"");
    assert_eq!(
        at("atBeginningOfDay", after),
        "\"2024-03-31T00:00:00+01:00\""
    );
    assert_eq!(at("atEndOfDay", before), "\"2024-03-31T23:59:59+02:00\"");
    // A date period landing in the repeated hour takes the earlier offset,
    // from either side.
    assert_eq!(
        lina("((\"2024-10-26T02:30:00+02:00[Europe/Berlin]\" as DateTime) + |P1D|) as String"),
        "\"2024-10-27T02:30:00+02:00\""
    );
    assert_eq!(
        lina("((\"2024-10-28T02:30:00+01:00[Europe/Berlin]\" as DateTime) - |P1D|) as String"),
        "\"2024-10-27T02:30:00+02:00\""
    );
}

#[test]
fn ordinals_are_exact_for_any_whole_number() {
    assert_eq!(lina("ordinalize(2147483648)"), "\"2147483648th\"");
    assert_eq!(lina("ordinalize(4294967297)"), "\"4294967297th\"");
    assert_eq!(lina("ordinalize(1e21)"), "\"1000000000000000000000th\"");
    assert_eq!(lina("ordinalize(-111)"), "\"-111th\"");
    assert_eq!(lina("ordinalize(-22)"), "\"-22nd\"");
    assert_eq!(lina("ordinalize(3.0)"), "\"3rd\"");
    let error = eval(lina_lower::parse("%lina 0.1\n---\nordinalize(1.5)")).unwrap_err();
    assert_eq!(error, "`ordinalize` takes a whole number, got 1.5");
}

#[test]
fn date_factories_take_whole_fields_and_keep_fractional_seconds() {
    assert_eq!(
        lina("localTime({ hour: 9, minutes: 30, seconds: 14.49 }) as String"),
        "\"09:30:14.49\""
    );
    assert_eq!(
        lina(
            "dateTime({ year: 2024, month: 3, day: 15, hour: 9, minutes: 30, seconds: 12.5, timeZone: |Z| }) as String"
        ),
        "\"2024-03-15T09:30:12.5Z\""
    );
    let error =
        |body: &str| eval(lina_lower::parse(&format!("%lina 0.1\n---\n{body}"))).unwrap_err();
    assert_eq!(
        error("date({ year: 2024, month: 1, day: 15.7 })"),
        "the day must be a whole number, got 15.7"
    );
    assert_eq!(
        error("localTime({ hour: 1.5, minutes: 0, seconds: 0 })"),
        "the hour must be a whole number, got 1.5"
    );
    assert_eq!(
        error("localTime({ hour: 1, minutes: 0, seconds: 59.9999999999 })"),
        "the second 59.9999999999 is finer than a nanosecond"
    );
    assert_eq!(
        error("localTime({ hour: 1, minutes: 0, seconds: 60 })"),
        "the second 60 is out of range (0 to 59)"
    );
}

#[test]
fn character_callbacks_may_leave_out_the_index() {
    assert_eq!(lina("mapString(\"ab\", (c) -> upper(c))"), "\"AB\"");
    assert_eq!(
        lina("lina::core::Strings::substringBy(\"a1b\", (c) -> c == \"1\")"),
        "[\"a\", \"b\"]"
    );
    assert_eq!(lina("mapString(\"ab\", (c, i) -> \"$(i)\")"), "\"01\"");
}

#[test]
fn factories_reject_unknown_fields() {
    let error =
        |body: &str| eval(lina_lower::parse(&format!("%lina 0.1\n---\n{body}"))).unwrap_err();
    assert_eq!(
        error("lina::core::Periods::duration({ minute: 5 })"),
        "a duration has no field `minute`"
    );
    assert_eq!(
        error("lina::core::Periods::period({ weeks: 1 })"),
        "a period has no field `weeks`"
    );
    assert_eq!(
        error("localTime({ hour: 9, minute: 30, seconds: 0 })"),
        "a LocalTime has no part `minute`"
    );
    assert_eq!(
        lina("lina::core::Periods::duration({ minutes: 5 })"),
        "|PT5M|"
    );
}

#[test]
fn options_and_formatters_are_checked() {
    let error =
        |body: &str| eval(lina_lower::parse(&format!("%lina 0.1\n---\n{body}"))).unwrap_err();
    assert_eq!(
        error("1234.5 as String { format: \"#,##0.00\", locale: 5 }"),
        "the option `locale` of `as` must be a String, got Number `5`"
    );
    assert_eq!(
        error("lina::util::Coercions::toDateOrNull(\"2024-01-01\", [{ nope: 1 }])"),
        "a formatter has no field `nope`"
    );
    // A pattern that is not valid fails rather than make every result null.
    assert_eq!(
        error(
            "lina::util::Coercions::toDateOrNull(\"2024-01-01\", [{ format: \"yyyy-MM-dd\" }, { format: \"Bx\" }])"
        ),
        "`Bx` is not a valid pattern: `B` is not a date pattern letter"
    );
    assert_eq!(
        error("lina::util::Coercions::toNumberOrNull(\"1.5\", [{ format: \"0.0.0\" }])"),
        "`0.0.0` is not a valid pattern: the number pattern has more than one `.`"
    );
    // A Binary converts to a Number only when it is one byte.
    assert_eq!(
        lina("lina::core::Binaries::fromHex(\"ff10\")[0] as Number"),
        "255"
    );
    assert!(
        error("lina::core::Binaries::fromHex(\"ff10\") as Number")
            .ends_with("only a Binary of one byte converts to a Number")
    );
}

#[test]
fn square_roots_beyond_the_double_range_overflow() {
    let fails =
        |body: &str| eval(lina_lower::parse(&format!("%lina 0.1\n---\n{body}"))).expect_err(body);
    assert_eq!(fails("sqrt(1e400)"), "numeric overflow");
    assert_eq!(fails("sqrt(4e-400)"), "numeric overflow");
    assert_eq!(lina("sqrt(9)"), "3");
    assert_eq!(lina("sqrt(0)"), "0");
    assert_eq!(lina("sqrt(1e300) == 1e150"), "true");
}

#[test]
fn the_prelude_module_is_named_lina_prelude() {
    let run = |src: &str| eval(lina_lower::parse(src));
    assert_eq!(
        run("%lina 0.1\nimport lina::Prelude as P\n---\nP::pick({ a: 1, b: 2 }, [\"b\"])"),
        Ok("{\"b\": 2}".to_string())
    );
    // The module has one name; there is no alias for an earlier one.
    let old = ["lina::", "Com", "pat"].concat();
    let error = run(&format!("%lina 0.1\nimport * from {old}\n---\n1")).unwrap_err();
    assert!(error.contains("no module"), "{error}");
}

#[test]
fn base64_decode_reports_invalid_encoding() {
    let kind = |text: &str| {
        crate::stdlib::util::call_builtin(
            "lina::Prelude",
            "base64Decode",
            &[lina_value::Value::string(text)],
            &RunOptions::default(),
        )
        .map_err(|error| (error.code(), error.kind_name()))
        .err()
    };
    assert_eq!(kind("QQ!"), Some(("LR002", "InvalidEncoding")));
    assert_eq!(kind("QUFBA"), Some(("LR002", "InvalidEncoding")));
    assert_eq!(kind("/w=="), Some(("LR002", "CoercionFailed")));
    assert_eq!(kind("QQ=="), None);
}

#[test]
fn tier_one_object_array_string_number_date_helpers() {
    // Objects
    assert_eq!(
        lina(r#"renameKeys({first_name: "Ada", age: 36}, {first_name: "firstName"})"#),
        r#"{"firstName": "Ada", "age": 36}"#
    );
    assert_eq!(
        lina(r#"mapKeysDeep({user_id: 1, ship_to: [{zip_code: "1010"}]}, (k) -> camelize(k))"#),
        r#"{"userId": 1, "shipTo": [{"zipCode": "1010"}]}"#
    );
    assert_eq!(
        lina(r#"removeNulls({a: 1, b: null, c: {d: null, e: 2}}, true)"#),
        r#"{"a": 1, "c": {"e": 2}}"#
    );
    assert_eq!(
        lina(r#"removeEmpty({a: 1, b: "  ", c: [], d: {e: ""}}, true)"#),
        r#"{"a": 1}"#
    );
    assert_eq!(
        lina(r#"flattenObject({user: {name: "Ada", addr: {city: "Graz"}}, ok: true})"#),
        r#"{"user.name": "Ada", "user.addr.city": "Graz", "ok": true}"#
    );
    assert_eq!(
        lina(r#"getPath({user: {tags: ["vip", "eu"]}}, "user.tags.1")"#),
        r#""eu""#
    );
    assert_eq!(
        lina(r#"hasPath({user: {note: null}}, "user.note")"#),
        "true"
    );
    assert_eq!(lina(r#"hasPath({user: {}}, "user.note")"#), "false");
    assert_eq!(
        lina(r#"invert({DE: "Germany", AT: "Austria"})"#),
        r#"{"Germany": "DE", "Austria": "AT"}"#
    );

    // Arrays & sets
    assert_eq!(lina(r#"ensureArray(null)"#), "[]");
    assert_eq!(lina(r#"ensureArray(42)"#), "[42]");
    assert_eq!(lina(r#"ensureArray([1, 2])"#), "[1, 2]");
    assert_eq!(lina(r#"compact([1, null, 2, null, 3])"#), "[1, 2, 3]");
    assert_eq!(
        lina(r#"flattenDeep([1, [2, [3, [4]]], 5])"#),
        "[1, 2, 3, 4, 5]"
    );
    assert_eq!(
        lina(r#"frequencies(["EUR", "USD", "EUR"])"#),
        r#"{"EUR": 2, "USD": 1}"#
    );
    assert_eq!(lina(r#"difference([1, 2, 3, 2], [2, 4])"#), "[1, 3]");
    assert_eq!(lina(r#"intersection([1, 2, 3, 2], [2, 3, 4])"#), "[2, 3]");
    assert_eq!(lina(r#"union([1, 2], [2, 3])"#), "[1, 2, 3]");
    assert_eq!(
        lina(r#"zipToObject(["sku", "qty"], ["A1", 3])"#),
        r#"{"sku": "A1", "qty": 3}"#
    );
    assert_eq!(
        lina(r#"avgBy([{p: 10}, {p: 20}, {p: 30}], (x) -> x.p)"#),
        "20"
    );

    // Strings
    assert_eq!(lina(r#"defaultIfBlank("  ", "N/A")"#), r#""N/A""#);
    assert_eq!(lina(r#"defaultIfBlank(null, "N/A")"#), r#""N/A""#);
    assert_eq!(lina(r#"defaultIfBlank("ok", "N/A")"#), r#""ok""#);
    assert_eq!(lina(r#"normalizeWhitespace("  a\t\n  b  ")"#), r#""a b""#);
    assert_eq!(lina(r#"slugify("Über Order #42!")"#), r#""uber-order-42""#);
    assert_eq!(
        lina(r#"truncate("Hello, Lina runtime", 12)"#),
        r#""Hello, Li...""#
    );
    assert_eq!(lina(r#"equalsIgnoreCase("Order", "ORDER")"#), "true");
    assert_eq!(
        lina(r#"containsIgnoreCase("Lina Engine", "engine")"#),
        "true"
    );
    assert_eq!(lina(r#"toPascalCase("order_line-id")"#), r#""OrderLineId""#);
    assert_eq!(
        lina(r#"toConstantCase("orderLineId")"#),
        r#""ORDER_LINE_ID""#
    );
    assert_eq!(
        lina(r#"toTitleCase("order_line-summary")"#),
        r#""Order Line Summary""#
    );

    // Numbers
    assert_eq!(lina(r#"clamp(150, 0, 100)"#), "100");
    assert_eq!(lina(r#"clamp(-5, 0, 100)"#), "0");
    assert_eq!(lina(r#"roundTo(3.14159, 2)"#), "3.14");
    assert_eq!(lina(r#"safeDivide(100, 0, -1)"#), "-1");
    assert_eq!(lina(r#"safeDivide(10, 4)"#), "2.5");
    assert_eq!(lina(r#"median([10, 2, 8, 4])"#), "6");
    assert_eq!(lina(r#"median([10, 2, 8])"#), "8");

    // Dates & business days
    assert_eq!(
        lina(r#"toEpochMillis("2026-01-01T00:00:00Z" as DateTime)"#),
        "1767225600000"
    );
    assert_eq!(
        lina(r#"fromEpochMillis(1767225600000)"#),
        "|2026-01-01T00:00:00Z|"
    );
    assert_eq!(
        lina(r#"toUtc("2026-06-01T14:00:00+02:00" as DateTime)"#),
        "|2026-06-01T12:00:00Z|"
    );
    assert_eq!(
        lina(r#"inTimeZone("2026-06-01T12:00:00Z" as DateTime, "+02:00")"#),
        "|2026-06-01T14:00:00+02:00|"
    );
    assert_eq!(lina(r#"isWeekend(|2026-06-06|)"#), "true");
    assert_eq!(lina(r#"isBusinessDay(|2026-06-08|)"#), "true");
    assert_eq!(lina(r#"addBusinessDays(|2026-06-05|, 1)"#), "|2026-06-08|");
    assert_eq!(lina(r#"addBusinessDays(|2026-06-06|, 5)"#), "|2026-06-12|");
    assert_eq!(lina(r#"addBusinessDays(|2026-06-08|, -1)"#), "|2026-06-05|");
    assert_eq!(
        lina(r#"businessDaysBetween(|2026-06-05|, |2026-06-09|)"#),
        "2"
    );
    assert_eq!(
        lina(r#"businessDaysBetween(|2026-06-09|, |2026-06-05|)"#),
        "-2"
    );
}

#[test]
fn url_masking_and_validate_modules() {
    let run = |src: &str| eval(lina_lower::parse(src)).unwrap();
    assert_eq!(
        run(r#"%lina 0.1
import * from lina::core::URL
---
toQueryString({q: "blue mug", page: 2, tag: ["sale", "new"], empty: null})"#),
        r#""q=blue%20mug&page=2&tag=sale&tag=new""#
    );
    assert_eq!(
        run(r#"%lina 0.1
import * from lina::core::URL
---
parseQueryString("?q=blue%20mug&page=2")"#),
        r#"{"q": "blue mug", "page": "2"}"#
    );
    assert_eq!(
        run(r#"%lina 0.1
import * from lina::util::Values
---
[maskFirst("secret123", 2), maskLast("4111111111114242", 4), maskMiddle("ada@example.com", 2, 4)]"#),
        r#"["se*******", "************4242", "ad*********.com"]"#
    );
    assert_eq!(
        run(r#"%lina 0.1
import * from lina::util::Values
---
maskFields({user: "Ada", auth: {password: "s3cr3t", card: "4111111111114242"}}, ["password", "card"], (v) -> maskLast(v, 4))"#),
        r#"{"user": "Ada", "auth": {"password": "**cr3t", "card": "************4242"}}"#
    );
    assert_eq!(
        run(r#"%lina 0.1
import * from lina::util::Validate
---
{
  emailOk: isEmail("ada@example.org"),
  emailBad: isEmail("not-an-email"),
  uuidOk: isUuid("550e8400-e29b-41d4-a716-446655440000"),
  urlOk: isUrl("https://lina.example/orders?page=1"),
  urlBad: isUrl("ftp://lina.example"),
  ipOk: isIpv4("192.168.1.42"),
  ipBad: isIpv4("192.168.01.1"),
  phoneOk: isPhoneE164("+4315550199"),
  luhnOk: isLuhn("4532 0151 1283 0366"),
  luhnBad: isLuhn("4532 0151 1283 0367"),
  jsonOk: isJson("{\"id\":1}"),
  jsonBad: isJson("{bad}"),
  missing: missingFields({id: "A1", email: null}, ["id", "email", "total"])
}"#),
        r#"{"emailOk": true, "emailBad": false, "uuidOk": true, "urlOk": true, "urlBad": false, "ipOk": true, "ipBad": false, "phoneOk": true, "luhnOk": true, "luhnBad": false, "jsonOk": true, "jsonBad": false, "missing": ["email", "total"]}"#
    );
}

#[test]
fn dotted_paths_preserve_object_keys_and_index_only_arrays() {
    assert_eq!(
        lina(r#"getPath({"001":"right","1":"wrong"},"001")"#),
        r#""right""#
    );
    assert_eq!(lina(r#"hasPath({"1":true},"01")"#), "false");
    assert_eq!(lina(r#"getPath({"0":[1,2]}, "0.-1")"#), "2");
    assert_eq!(
        lina(r#"flattenObject({"":{"id":1},"id":2})"#),
        r#"{".id": 1, "id": 2}"#
    );
}

#[test]
fn business_days_respect_endpoints_and_reject_out_of_range_spans() {
    assert_eq!(lina("businessDaysBetween(|2026-06-08|, |2026-06-07|)"), "0");
    assert_eq!(
        lina("businessDaysBetween(|2026-06-07|, |2026-06-05|)"),
        "-1"
    );
    assert_eq!(
        lina("businessDaysBetween(|2026-06-08|, |2026-05-30|)"),
        "-5"
    );
    for days in ["99999999", "-99999999", "9223372036854775807"] {
        let source = format!("---\naddBusinessDays(|2026-02-01|, {days})");
        assert!(
            eval(lina_lower::parse(&source))
                .unwrap_err()
                .contains("out of range")
        );
    }
}

#[test]
fn array_helpers_use_lina_equality_and_honor_limits() {
    assert_eq!(
        lina(r#"union([{a: 1}, "1"], [{a: 1.0}, "1", 1])"#),
        r#"[{"a": 1}, "1", 1]"#
    );
    assert_eq!(lina("intersection([3,3,1,1,2],[1,3])"), "[3, 1]");
    assert_eq!(lina("difference([3,2,2,3,1],[3])"), "[2, 1]");
    assert!(eval(lina_lower::parse("---\nfrequencies([{},null])")).is_err());
    let limited = |body: &str, steps: u64, depth: usize| {
        let parsed = lina_lower::parse(&format!("---\n{body}"));
        let program = compile(&parsed.module, &NoModules, &CompileOptions::default()).unwrap();
        let mut options = RunOptions::default();
        options.limits.max_steps = steps;
        options.limits.max_call_depth = depth;
        let error = run(&program, &HashMap::new(), &options).unwrap_err();
        assert_eq!(error.code(), "LR010", "{body}: {error:?}");
    };
    for name in ["union", "intersection", "difference"] {
        limited(
            &format!("{name}([1,2,3,4,5,6,7,8,9,10,11,12], [2])"),
            10,
            100,
        );
    }
    for name in ["compact", "flattenDeep", "frequencies", "median"] {
        limited(&format!("{name}([1,2,3,4,5,6,7,8,9,10,11,12])"), 10, 100);
    }
    limited("flattenDeep([[[[[1]]]]])", 100, 3);
    limited("removeNulls([[[[[1]]]]], true)", 100, 3);
}

#[test]
fn masking_uses_characters_and_checks_the_final_byte_length() {
    let header = "%lina 0.1\nimport * from lina::util::Values\n---\n";
    assert_eq!(
        eval(lina_lower::parse(&format!(
            "{}{}",
            header, r#"maskMiddle("ä🎂03Ω", 1, 1, "•")"#
        )))
        .unwrap(),
        r#""ä•••Ω""#
    );
    let parsed = lina_lower::parse(&format!("{}{}", header, r#"maskLast("123456789", 1, "•")"#));
    let program = compile(&parsed.module, &NoModules, &CompileOptions::default()).unwrap();
    let mut options = RunOptions::default();
    options.limits.max_string_bytes = 24;
    let error = run(&program, &HashMap::new(), &options).unwrap_err();
    assert_eq!(error.code(), "LR010");
}

#[test]
fn json_validation_accepts_one_complete_document_and_large_numbers() {
    let header = "%lina 0.1\nimport isJson from lina::util::Validate\n---\n";
    for (input, valid) in [
        ("1e9999", true),
        ("[1,]", false),
        (r#"{"a":1} []"#, false),
        ("0001", false),
        (r#""\u00ZZ""#, false),
        (r#"{"quoted": "\""}"#, true),
    ] {
        let quoted = serde_json::to_string(input).unwrap();
        let body = format!("{header}isJson({quoted})");
        assert_eq!(
            eval(lina_lower::parse(&body)).unwrap(),
            valid.to_string(),
            "{input}"
        );
    }
}

#[test]
fn query_helpers_observe_collection_and_string_limits() {
    for body in [
        r#"toQueryString({longKey: [1,2,3]})"#,
        r#"parseQueryString("a=1&b=2&c=3&d=4")"#,
    ] {
        let parsed = lina_lower::parse(&format!(
            "%lina 0.1\nimport * from lina::core::URL\n---\n{body}"
        ));
        let program = compile(&parsed.module, &NoModules, &CompileOptions::default()).unwrap();
        let mut options = RunOptions::default();
        options.limits.max_string_bytes = 16;
        options.limits.max_collection_len = 3;
        let error = run(&program, &HashMap::new(), &options).unwrap_err();
        assert_eq!(error.code(), "LR010", "{body}");
    }
}
