#![no_main]

use libfuzzer_sys::fuzz_target;
use lina_formatter::format_source;
use lina_parser::parse;

/// The shared tree's debug text without its spans (`12..30`), which move
/// when the layout changes.
fn without_spans(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index].is_ascii_digit() {
            let start = index;
            while index < bytes.len() && bytes[index].is_ascii_digit() {
                index += 1;
            }
            if text[index..].starts_with("..")
                && bytes.get(index + 2).is_some_and(u8::is_ascii_digit)
            {
                index += 2;
                while index < bytes.len() && bytes[index].is_ascii_digit() {
                    index += 1;
                }
                out.push('_');
            } else {
                out.push_str(&text[start..index]);
            }
        } else {
            let ch = text[index..].chars().next().unwrap_or(' ');
            out.push(ch);
            index += ch.len_utf8();
        }
    }
    out
}

fuzz_target!(|data: &[u8]| {
    let Ok(input) = std::str::from_utf8(data) else {
        return;
    };

    if let Ok(formatted) = format_source(input) {
        let reparsed = parse(&formatted);
        assert!(
            reparsed.diagnostics.is_empty(),
            "formatter produced unparsable output: {formatted:?} -> {:?}",
            reparsed.diagnostics
        );
        // Formatting must not change the program: both sources lower to
        // the same tree.
        let mut before = lina_lower::parse(input);
        if before.errors.is_empty() {
            // The formatter writes a quoted level (`%lina "0.1"`) unquoted,
            // the replacement its deprecation names: the same level.
            if let Some(version) = &mut before.module.version {
                *version = version.trim_matches('"').to_owned();
            }
            let after = lina_lower::parse(&formatted);
            assert_eq!(
                without_spans(&format!("{:?}", before.module)),
                without_spans(&format!("{:?}", after.module)),
                "formatting changed the program: {input:?} -> {formatted:?}"
            );
        }
    }
});
