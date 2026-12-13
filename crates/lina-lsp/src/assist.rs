//! Editor help: the call around the cursor for
//! signature help, signatures from the builtin registry, and name
//! suggestions for quick fixes.

use lina_runtime::{Builtin, CORE, LINA_PRELUDE, registry};
use tower_lsp::lsp_types::{
    CompletionItem, CompletionItemKind, Documentation, MarkupContent, MarkupKind,
    ParameterInformation, ParameterLabel, SignatureHelp, SignatureInformation,
};

pub(crate) fn lookup(module: &str, name: &str) -> Option<&'static Builtin> {
    let registry = registry();
    registry.lookup(module, name).map(|id| registry.get(id))
}

/// The builtin a plain name means in a script.
pub(crate) fn lina_builtin(name: &str) -> Option<&'static Builtin> {
    std::iter::once(CORE)
        .chain(LINA_PRELUDE.iter().copied())
        .find_map(|module| lookup(module, name))
}

/// Every builtin a script can call by its plain name, in
/// name order; a name two modules define means the first.
pub(crate) fn lina_builtins() -> Vec<&'static Builtin> {
    let registry = registry();
    let mut names: Vec<&'static str> = std::iter::once(CORE)
        .chain(LINA_PRELUDE.iter().copied())
        .flat_map(|module| registry.module_names(module))
        // Operators such as `++` are not called by name.
        .filter(|name| name.starts_with(|first: char| first.is_alphabetic()))
        .collect();
    names.sort_unstable();
    names.dedup();
    names.into_iter().filter_map(lina_builtin).collect()
}

/// A builtin's hover text, from the registry: its signatures in a code
/// block labelled `fence`, its documentation, its example and its module.
pub(crate) fn builtin_markdown(builtin: &Builtin, fence: &str) -> String {
    let mut value = format!("```{fence}\n{}\n```", builtin.signature.trim());
    if !builtin.doc.trim().is_empty() {
        value.push_str("\n\n");
        value.push_str(builtin.doc.trim());
    }
    if let Some(example) = builtin.example {
        value.push_str(&format!("\n\nExample: `{}`", example.code));
        if let Some(result) = example.result {
            value.push_str(&format!(" gives `{result}`"));
        }
    }
    value.push_str(&format!("\n\n`{}`", builtin.module));
    value
}

/// A completion item for a builtin, documented from the registry.
pub(crate) fn builtin_completion(builtin: &Builtin, fence: &str) -> CompletionItem {
    CompletionItem {
        label: builtin.name.to_owned(),
        kind: Some(CompletionItemKind::FUNCTION),
        detail: Some(
            builtin
                .signature
                .lines()
                .next()
                .unwrap_or(builtin.name)
                .trim()
                .to_owned(),
        ),
        documentation: Some(Documentation::MarkupContent(MarkupContent {
            kind: MarkupKind::Markdown,
            value: builtin_markdown(builtin, fence),
        })),
        ..CompletionItem::default()
    }
}

/// A call whose argument list contains the cursor.
#[derive(Debug, PartialEq)]
pub(crate) struct CallContext {
    /// The callee as written: `sizeOf`, `Strings::camelize`, `util.label`.
    pub callee: Vec<String>,
    /// The argument the cursor is in, from 0.
    pub argument: u32,
}

/// The innermost call around `offset`. Strings and comments are skipped.
pub(crate) fn call_context(text: &str, offset: usize) -> Option<CallContext> {
    #[derive(Clone, Copy, PartialEq)]
    enum State {
        Code,
        LineComment,
        BlockComment,
        String(u8),
    }
    struct Frame {
        callee: Option<Vec<String>>,
        commas: u32,
    }
    let bytes = text.as_bytes();
    let offset = offset.min(bytes.len());
    let mut frames: Vec<Frame> = Vec::new();
    let mut state = State::Code;
    let mut index = 0;
    while index < offset {
        let byte = bytes[index];
        let next = bytes.get(index + 1).copied();
        match state {
            State::Code => match byte {
                b'/' if next == Some(b'/') => {
                    state = State::LineComment;
                    index += 1;
                }
                b'/' if next == Some(b'*') => {
                    state = State::BlockComment;
                    index += 1;
                }
                b'"' | b'\'' | b'`' => state = State::String(byte),
                b'(' => frames.push(Frame {
                    callee: callee_before(text, index),
                    commas: 0,
                }),
                b'[' | b'{' => frames.push(Frame {
                    callee: None,
                    commas: 0,
                }),
                b')' | b']' | b'}' => {
                    frames.pop();
                }
                b',' => {
                    if let Some(frame) = frames.last_mut() {
                        frame.commas += 1;
                    }
                }
                _ => {}
            },
            State::LineComment => {
                if byte == b'\n' {
                    state = State::Code;
                }
            }
            State::BlockComment => {
                if byte == b'*' && next == Some(b'/') {
                    state = State::Code;
                    index += 1;
                }
            }
            State::String(quote) => match byte {
                b'\\' => index += 1,
                _ if byte == quote => state = State::Code,
                _ => {}
            },
        }
        index += 1;
    }
    if state != State::Code {
        return None;
    }
    let frame = frames.last()?;
    Some(CallContext {
        callee: frame.callee.clone()?,
        argument: frame.commas,
    })
}

/// The name path directly before the `(` at `open`, unless it is a keyword
/// or the name of a function being declared.
fn callee_before(text: &str, open: usize) -> Option<Vec<String>> {
    let bytes = text.as_bytes();
    let mut end = open;
    while end > 0 && bytes[end - 1] == b' ' {
        end -= 1;
    }
    let mut segments = Vec::new();
    let mut cursor = end;
    loop {
        let segment_end = cursor;
        while cursor > 0 && is_ident_byte(bytes[cursor - 1]) {
            cursor -= 1;
        }
        if cursor == segment_end {
            break;
        }
        segments.push(text[cursor..segment_end].to_owned());
        if cursor >= 1 && bytes[cursor - 1] == b'.' {
            cursor -= 1;
        } else {
            break;
        }
    }
    segments.reverse();
    let first = segments.first()?;
    if first.as_bytes()[0].is_ascii_digit() || KEYWORDS.contains(&first.as_str()) {
        return None;
    }
    Some(segments)
}

const KEYWORDS: &[&str] = &[
    "if", "else", "match", "do", "var", "type", "import", "input", "output", "is", "as", "default",
    "update", "at",
];

fn is_ident_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'$'
}

/// The signatures of a builtin, one per overload line of its registry
/// signature, with parameter offsets for highlighting.
pub(crate) fn builtin_signatures(builtin: &Builtin) -> Vec<SignatureInformation> {
    let documentation = (!builtin.doc.trim().is_empty()).then(|| {
        Documentation::MarkupContent(MarkupContent {
            kind: MarkupKind::Markdown,
            value: format!("{}\n\n`{}`", builtin.doc.trim(), builtin.module),
        })
    });
    builtin
        .signature
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|line| signature_information(line, documentation.clone()))
        .collect()
}

/// A signature label such as `upper(text: String): String` with the
/// offsets of its parameters.
pub(crate) fn signature_information(
    label: &str,
    documentation: Option<Documentation>,
) -> SignatureInformation {
    let parameters = parameter_ranges(label)
        .into_iter()
        .map(|(start, end)| ParameterInformation {
            label: ParameterLabel::LabelOffsets([
                utf16_len(&label[..start]),
                utf16_len(&label[..end]),
            ]),
            documentation: None,
        })
        .collect();
    SignatureInformation {
        label: label.to_owned(),
        documentation,
        parameters: Some(parameters),
        active_parameter: None,
    }
}

/// The byte ranges of the parameters between the first `(` of `label` and
/// its matching `)`.
fn parameter_ranges(label: &str) -> Vec<(usize, usize)> {
    let Some(open) = label.find('(') else {
        return Vec::new();
    };
    let bytes = label.as_bytes();
    let mut ranges = Vec::new();
    let mut depth = 0usize;
    let mut start = open + 1;
    let push = |start: usize, end: usize, ranges: &mut Vec<(usize, usize)>| {
        let segment = &label[start..end];
        let trimmed = segment.trim();
        if !trimmed.is_empty() {
            let lead = segment.len() - segment.trim_start().len();
            ranges.push((start + lead, start + lead + trimmed.len()));
        }
    };
    for (index, &byte) in bytes.iter().enumerate().skip(open + 1) {
        match byte {
            b'(' | b'<' | b'{' | b'[' => depth += 1,
            b')' if depth == 0 => {
                push(start, index, &mut ranges);
                return ranges;
            }
            b')' | b'}' | b']' => depth = depth.saturating_sub(1),
            // `->` in a function type is not a closing `>`.
            b'>' if index > 0 && bytes[index - 1] != b'-' => depth = depth.saturating_sub(1),
            b',' if depth == 0 => {
                push(start, index, &mut ranges);
                start = index + 1;
            }
            _ => {}
        }
    }
    ranges
}

fn utf16_len(text: &str) -> u32 {
    u32::try_from(text.encode_utf16().count()).unwrap_or(u32::MAX)
}

/// Signature help over `signatures` for the argument `argument`: the first
/// overload with that many parameters is active.
pub(crate) fn signature_help(
    signatures: Vec<SignatureInformation>,
    argument: u32,
) -> Option<SignatureHelp> {
    if signatures.is_empty() {
        return None;
    }
    let active = signatures
        .iter()
        .position(|signature| {
            signature
                .parameters
                .as_ref()
                .is_some_and(|parameters| parameters.len() > argument as usize)
        })
        .unwrap_or(0);
    Some(SignatureHelp {
        signatures,
        active_signature: Some(u32::try_from(active).unwrap_or(0)),
        active_parameter: Some(argument),
    })
}

/// Names among `candidates` close to `name`, best first, at most three.
pub(crate) fn suggestions<'a>(
    name: &str,
    candidates: impl IntoIterator<Item = &'a str>,
) -> Vec<String> {
    let limit = match name.chars().count() {
        0..=2 => 0,
        3..=5 => 1,
        6..=9 => 2,
        _ => 3,
    };
    let lower = name.to_lowercase();
    let mut scored: Vec<(usize, String)> = Vec::new();
    for candidate in candidates {
        if candidate == name || scored.iter().any(|(_, known)| known == candidate) {
            continue;
        }
        let distance = edit_distance(&lower, &candidate.to_lowercase());
        if distance <= limit {
            scored.push((distance, candidate.to_owned()));
        }
    }
    scored.sort();
    scored.into_iter().take(3).map(|(_, name)| name).collect()
}

/// Levenshtein distance, with a swap of two neighbours counting one.
fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut previous2: Vec<usize> = vec![0; b.len() + 1];
    let mut previous: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut current = vec![i; b.len() + 1];
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            current[j] = (previous[j] + 1)
                .min(current[j - 1] + 1)
                .min(previous[j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                current[j] = current[j].min(previous2[j - 2] + 1);
            }
        }
        previous2 = std::mem::replace(&mut previous, current);
    }
    previous[b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_call_around_the_cursor() {
        let text = "%lina 0.1\n---\nStrings.leftPad(\"a, (b\", sizeOf([1, 2]), ";
        let context = call_context(text, text.len()).unwrap();
        assert_eq!(context.callee, ["Strings", "leftPad"]);
        assert_eq!(context.argument, 2);
        // Inside the array argument there is no call to show.
        let inner = text.find("2]").unwrap();
        assert_eq!(call_context(text, inner), None);
        // Not inside the string.
        let in_string = text.find("(b").unwrap() + 1;
        assert_eq!(call_context(text, in_string), None);
        let lina = "util.label(1, ";
        let context = call_context(lina, lina.len()).unwrap();
        assert_eq!(context.callee, ["util", "label"]);
        assert_eq!(context.argument, 1);
    }

    #[test]
    fn splits_signature_parameters() {
        let info = signature_information(
            "f(a: Array<T>, fn: (item: T, index: Number) -> Boolean, c?: { k: String }): T",
            None,
        );
        let ParameterLabel::LabelOffsets(second) = info.parameters.unwrap()[1].label else {
            panic!("offsets");
        };
        assert_eq!(
            &info.label[second[0] as usize..second[1] as usize],
            "fn: (item: T, index: Number) -> Boolean"
        );
    }

    #[test]
    fn suggests_close_names() {
        assert_eq!(
            suggestions("sizeof", ["sizeOf", "sum", "splitBy"]),
            ["sizeOf"]
        );
        assert_eq!(suggestions("totl", ["total", "other"]), ["total"]);
        assert!(suggestions("xy", ["ab"]).is_empty());
    }
}
