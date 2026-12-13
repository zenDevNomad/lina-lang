//! COBOL copybooks as flat file schemas.
//!
//! Every level-01 record becomes a segment named by it; data items before
//! any 01 form a segment called `record`. Supported clauses: `PIC`/
//! `PICTURE`, `USAGE` (also bare: `DISPLAY`, `COMP`, `COMP-3`, …,
//! inherited from the group), `OCCURS n [TO m] [TIMES] [DEPENDING ON x]`,
//! `SIGN [IS] LEADING|TRAILING [SEPARATE [CHARACTER]]`, `REDEFINES` (the
//! redefining item is skipped: it takes no space of its own) and `FILLER`.
//! `VALUE`, `JUSTIFIED`, `SYNC`, `BLANK WHEN ZERO`, `INDEXED BY` and level
//! 66 and 88 entries are ignored.
//!
//! Pictures map to fields as follows: `X` and `A` are text; `9` with `V`
//! and `S` is a display number (unsigned `Integer`/`Decimal`, signed
//! `Zoned` with the sign overpunched in the last digit, or `SIGN …
//! SEPARATE` as a separate sign character); `COMP`, `COMP-4`, `COMP-5` and
//! `BINARY` are big-endian binary integers of 2, 4, 8 or 16 bytes; `COMP-3` and
//! `PACKED-DECIMAL` are packed decimals; `COMP-1` and `COMP-2` are read as
//! raw bytes (4 and 8); edited pictures (`Z`, `*`, `$`, `,`, `.`, `+`,
//! `-`, `B`, `0`, `/`, `CR`, `DB`) are text. A number has at most 38
//! digits, and a record is at most 16 MiB long.

use crate::error::{FormatError, Result};

use super::schema::{
    Element, ElementKind, Field, FieldType, Form, Justify, MAX_COUNT, MAX_ELEMENTS,
    MAX_RECORD_LENGTH, MAX_SCHEMA_DEPTH, Schema, Segment, Sign,
};

fn error(message: impl Into<String>) -> FormatError {
    FormatError::new(format!("invalid copybook: {}", message.into()))
}

/// The code of a copybook: comments and sequence areas removed.
fn code(text: &str) -> String {
    let mut out = String::new();
    for line in text.lines() {
        let chars: Vec<char> = line.chars().collect();
        let fixed = chars.len() > 6
            && chars[..6]
                .iter()
                .all(|ch| ch.is_ascii_digit() || *ch == ' ');
        let body: String = if fixed {
            if matches!(chars[6], '*' | '/') {
                continue;
            }
            chars[7.min(chars.len())..chars.len().min(72)]
                .iter()
                .collect()
        } else {
            line.to_owned()
        };
        let trimmed = body.trim_start();
        if trimmed.starts_with('*') || trimmed.starts_with("*>") {
            continue;
        }
        let body = match body.find("*>") {
            Some(index) => &body[..index],
            None => &body,
        };
        out.push_str(body);
        out.push('\n');
    }
    out
}

/// Splits the code into statements at periods followed by white space.
fn statements(code: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    let mut chars = code.chars().peekable();
    while let Some(ch) = chars.next() {
        match quote {
            Some(open) => {
                current.push(ch);
                if ch == open {
                    quote = None;
                }
            }
            None if ch == '\'' || ch == '"' => {
                quote = Some(ch);
                current.push(ch);
            }
            None if ch == '.' && chars.peek().is_none_or(|next| next.is_whitespace()) => {
                if !current.trim().is_empty() {
                    out.push(std::mem::take(&mut current));
                }
                current.clear();
            }
            None => current.push(ch),
        }
    }
    if !current.trim().is_empty() {
        out.push(current);
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Usage {
    Display,
    Binary,
    Packed,
    Float(usize),
}

fn usage(word: &str) -> Option<Usage> {
    Some(match word {
        "DISPLAY" => Usage::Display,
        "COMP" | "COMPUTATIONAL" | "COMP-4" | "COMPUTATIONAL-4" | "COMP-5" | "COMPUTATIONAL-5"
        | "BINARY" => Usage::Binary,
        "COMP-3" | "COMPUTATIONAL-3" | "PACKED-DECIMAL" => Usage::Packed,
        "COMP-1" | "COMPUTATIONAL-1" => Usage::Float(4),
        "COMP-2" | "COMPUTATIONAL-2" => Usage::Float(8),
        _ => return None,
    })
}

#[derive(Debug)]
struct Entry {
    level: u32,
    name: Option<String>,
    picture: Option<String>,
    usage: Option<Usage>,
    occurs: Option<(usize, Option<String>)>,
    sign: Option<(bool, bool)>,
    redefines: bool,
}

fn entry(statement: &str) -> Result<Option<Entry>> {
    let tokens: Vec<String> = statement
        .split_whitespace()
        .map(|token| token.to_ascii_uppercase())
        .collect();
    let Some(level) = tokens.first() else {
        return Ok(None);
    };
    let level: u32 = level
        .parse()
        .map_err(|_| error(format!("expected a level number, found `{level}`")))?;
    if level == 66 || level == 88 {
        return Ok(None);
    }
    if !(1..=49).contains(&level) && level != 77 {
        return Err(error(format!("`{level}` is not a valid level number")));
    }
    let mut entry = Entry {
        level: if level == 77 { 1 } else { level },
        name: None,
        picture: None,
        usage: None,
        occurs: None,
        sign: None,
        redefines: false,
    };
    let mut index = 1;
    if let Some(name) = tokens.get(1)
        && !is_keyword(name)
    {
        if name != "FILLER" {
            // The original spelling of the name.
            entry.name = statement.split_whitespace().nth(1).map(str::to_owned);
        }
        index = 2;
    }
    while index < tokens.len() {
        let token = tokens[index].as_str();
        index += 1;
        match token {
            "PIC" | "PICTURE" => {
                if tokens.get(index).map(String::as_str) == Some("IS") {
                    index += 1;
                }
                let picture = tokens
                    .get(index)
                    .ok_or_else(|| error("`PIC` needs a picture"))?;
                entry.picture = Some(picture.clone());
                index += 1;
            }
            "USAGE" => {
                if tokens.get(index).map(String::as_str) == Some("IS") {
                    index += 1;
                }
                let word = tokens
                    .get(index)
                    .ok_or_else(|| error("`USAGE` needs a usage"))?;
                entry.usage =
                    Some(usage(word).ok_or_else(|| error(format!("unknown usage `{word}`")))?);
                index += 1;
            }
            "OCCURS" => {
                let count = |token: Option<&String>| -> Result<usize> {
                    token
                        .and_then(|token| token.parse::<usize>().ok())
                        .filter(|count| (1..=MAX_COUNT).contains(count))
                        .ok_or_else(|| error("`OCCURS` needs a count from 1 to 1000000"))
                };
                let ranged = tokens.get(index + 1).map(String::as_str) == Some("TO");
                let mut max = match tokens.get(index) {
                    Some(min) if ranged && min == "0" => 0,
                    other => count(other)?,
                };
                index += 1;
                if ranged {
                    max = count(tokens.get(index + 1))?;
                    index += 2;
                }
                if tokens.get(index).map(String::as_str) == Some("TIMES") {
                    index += 1;
                }
                let mut depends = None;
                if tokens.get(index).map(String::as_str) == Some("DEPENDING") {
                    index += 1;
                    if tokens.get(index).map(String::as_str) == Some("ON") {
                        index += 1;
                    }
                    let subject = statement
                        .split_whitespace()
                        .nth(index)
                        .ok_or_else(|| error("`DEPENDING ON` needs a name"))?;
                    depends = Some(subject.to_owned());
                    index += 1;
                }
                entry.occurs = Some((max, depends));
            }
            "SIGN" => {
                if tokens.get(index).map(String::as_str) == Some("IS") {
                    index += 1;
                }
                let leading = match tokens.get(index).map(String::as_str) {
                    Some("LEADING") => true,
                    Some("TRAILING") => false,
                    _ => return Err(error("`SIGN` needs `LEADING` or `TRAILING`")),
                };
                index += 1;
                let separate = tokens.get(index).map(String::as_str) == Some("SEPARATE");
                if separate {
                    index += 1;
                    if tokens.get(index).map(String::as_str) == Some("CHARACTER") {
                        index += 1;
                    }
                }
                entry.sign = Some((leading, separate));
            }
            "LEADING" | "TRAILING" => {
                let separate = tokens.get(index).map(String::as_str) == Some("SEPARATE");
                if separate {
                    index += 1;
                    if tokens.get(index).map(String::as_str) == Some("CHARACTER") {
                        index += 1;
                    }
                }
                entry.sign = Some((token == "LEADING", separate));
            }
            "REDEFINES" => {
                entry.redefines = true;
                index += 1;
            }
            "VALUE" | "VALUES" => {
                // The literal runs to the end of the statement or the next
                // clause; nothing after a VALUE is needed.
                break;
            }
            other => {
                if let Some(found) = usage(other) {
                    entry.usage = Some(found);
                }
            }
        }
    }
    Ok(Some(entry))
}

fn is_keyword(token: &str) -> bool {
    matches!(
        token,
        "PIC"
            | "PICTURE"
            | "USAGE"
            | "OCCURS"
            | "REDEFINES"
            | "VALUE"
            | "SIGN"
            | "COMP"
            | "COMP-3"
            | "BINARY"
            | "DISPLAY"
            | "PACKED-DECIMAL"
    )
}

/// The parts of a picture: its class, digits before and after the
/// decimal point and its sign.
struct Picture {
    text: bool,
    edited: bool,
    length: usize,
    integer_digits: usize,
    fraction_digits: usize,
    signed: bool,
}

/// The most digits a numeric picture has, as in the COBOL compilers that
/// allow the most (38, which a 16-byte binary item also holds).
const MAX_DIGITS: usize = 38;

/// The symbols of a picture with their repeat counts: `9(5)V99` is
/// `9` five times, `V` once and `9` twice. The counts are not expanded, so
/// a picture costs its text, not its length.
fn runs(text: &str) -> Result<Vec<(char, usize)>> {
    let mut runs: Vec<(char, usize)> = Vec::new();
    let mut length = 0usize;
    let mut chars = text.chars();
    while let Some(ch) = chars.next() {
        let count = if ch == '(' {
            let mut digits = String::new();
            for next in chars.by_ref() {
                if next == ')' {
                    break;
                }
                digits.push(next);
            }
            let count: usize = digits
                .parse()
                .ok()
                .filter(|count| (1..=MAX_RECORD_LENGTH).contains(count))
                .ok_or_else(|| error(format!("invalid repeat count in the picture `{text}`")))?;
            // `X(3)` repeats its `X` three times: two more than written.
            let last = runs
                .last_mut()
                .ok_or_else(|| error(format!("invalid picture `{text}`")))?;
            last.1 += count - 1;
            count - 1
        } else {
            runs.push((ch.to_ascii_uppercase(), 1));
            1
        };
        length += count;
        if length > MAX_RECORD_LENGTH {
            return Err(error(format!("the picture `{text}` is too long")));
        }
    }
    Ok(runs)
}

fn picture(text: &str) -> Result<Picture> {
    let mut runs = runs(text)?;
    let mut picture = Picture {
        text: false,
        edited: false,
        length: 0,
        integer_digits: 0,
        fraction_digits: 0,
        signed: false,
    };
    let mut after_point = false;
    let mut index = 0;
    while index < runs.len() {
        let (ch, count) = runs[index];
        index += 1;
        match ch {
            'X' | 'A' | 'N' | 'G' => {
                picture.text = true;
                picture.length += count;
            }
            '9' => {
                picture.length += count;
                if after_point {
                    picture.fraction_digits += count;
                } else {
                    picture.integer_digits += count;
                }
            }
            'S' => picture.signed = true,
            'V' => after_point = true,
            'P' => {}
            // `CR` and `DB`: one `C` or `D` and the letter after it.
            'C' | 'D'
                if count == 1
                    && runs
                        .get(index)
                        .is_some_and(|(next, _)| *next == if ch == 'C' { 'R' } else { 'B' }) =>
            {
                runs[index].1 -= 1;
                if runs[index].1 == 0 {
                    index += 1;
                }
                picture.edited = true;
                picture.length += 2;
            }
            'Z' | '*' | '$' | ',' | '.' | '+' | '-' | 'B' | '0' | '/' => {
                picture.edited = true;
                picture.length += count;
            }
            other => {
                return Err(error(format!(
                    "`{other}` is not supported in the picture `{text}`"
                )));
            }
        }
    }
    if picture.length == 0 {
        return Err(error(format!("the picture `{text}` has no positions")));
    }
    if !picture.text
        && !picture.edited
        && picture.integer_digits + picture.fraction_digits > MAX_DIGITS
    {
        return Err(error(format!(
            "the picture `{text}` has more than {MAX_DIGITS} digits, the most a number has"
        )));
    }
    Ok(picture)
}

fn text_field(length: usize) -> Field {
    Field {
        ty: FieldType::String,
        length,
        justify: Justify::Left,
        fill: Some(' '),
        sign: Sign::Unsigned,
        implicit: 0,
        pattern: None,
        true_value: "Y".to_owned(),
        false_value: "N".to_owned(),
        signed: false,
        default: None,
    }
}

fn field(entry: &Entry, usage: Usage) -> Result<Field> {
    let text = entry.picture.as_deref().unwrap_or("");
    if let Usage::Float(length) = usage {
        let mut field = text_field(length);
        field.ty = FieldType::Bytes;
        field.fill = None;
        return Ok(field);
    }
    let picture = picture(text)?;
    if picture.text || picture.edited {
        return Ok(text_field(picture.length));
    }
    let digits = picture.integer_digits + picture.fraction_digits;
    let mut field = text_field(digits);
    field.implicit = picture.fraction_digits as u32;
    field.signed = picture.signed;
    field.justify = Justify::Right;
    field.fill = Some('0');
    match usage {
        Usage::Binary => {
            field.ty = FieldType::Binary;
            field.length = match digits {
                0..=4 => 2,
                5..=9 => 4,
                10..=18 => 8,
                _ => 16,
            };
            field.fill = None;
        }
        Usage::Packed => {
            field.ty = FieldType::Packed;
            field.length = digits / 2 + 1;
            field.fill = None;
        }
        Usage::Display | Usage::Float(_) => {
            let integer = picture.fraction_digits == 0;
            match entry.sign {
                Some((leading, true)) if picture.signed => {
                    field.ty = if integer {
                        FieldType::Integer
                    } else {
                        FieldType::Decimal
                    };
                    field.sign = if leading {
                        Sign::Leading
                    } else {
                        Sign::Trailing
                    };
                    field.length = digits + 1;
                }
                Some((true, false)) if picture.signed => {
                    return Err(error(format!(
                        "`SIGN LEADING` without `SEPARATE` is not supported (`{}`)",
                        entry.name.as_deref().unwrap_or("FILLER")
                    )));
                }
                _ if picture.signed => {
                    field.ty = FieldType::Zoned;
                    field.sign = Sign::Overpunch;
                }
                _ => {
                    field.ty = if integer {
                        FieldType::Integer
                    } else {
                        FieldType::Decimal
                    };
                    field.sign = Sign::Unsigned;
                }
            }
        }
    }
    Ok(field)
}

struct Node {
    entry: Entry,
    usage: Usage,
    children: Vec<Node>,
}

fn element(node: Node, depth: usize) -> Result<Element> {
    if depth > MAX_SCHEMA_DEPTH {
        return Err(error("groups nest too deeply"));
    }
    let (count, depends_on) = match node.entry.occurs.clone() {
        Some((count, depends)) => (count, depends),
        None => (1, None),
    };
    let repeated = node.entry.occurs.is_some();
    let kind = if node.children.is_empty() {
        if node.entry.picture.is_none() && !matches!(node.usage, Usage::Float(_)) {
            return Err(error(format!(
                "`{}` has neither a `PIC` nor items",
                node.entry.name.as_deref().unwrap_or("FILLER")
            )));
        }
        ElementKind::Field(field(&node.entry, node.usage)?)
    } else {
        let children = node
            .children
            .into_iter()
            .map(|child| element(child, depth + 1))
            .collect::<Result<Vec<_>>>()?;
        ElementKind::Group(children)
    };
    let element = Element {
        key: lina_value::Key::new(node.entry.name.as_deref().unwrap_or("FILLER")),
        name: node.entry.name,
        count,
        repeated,
        depends_on,
        required: false,
        kind,
    };
    if element
        .unit_length()
        .checked_mul(count)
        .is_none_or(|length| length > MAX_RECORD_LENGTH)
    {
        return Err(error("a record is longer than 16 MiB"));
    }
    Ok(element)
}

pub(crate) fn parse(bytes: &[u8]) -> Result<Schema> {
    let text = crate::encoding::utf8(bytes).map_err(|cause| {
        error(format!(
            "the copybook is not valid UTF-8 (offset {})",
            cause.valid_up_to()
        ))
    })?;
    let mut entries = Vec::new();
    for statement in statements(&code(text)) {
        if let Some(entry) = entry(&statement)? {
            entries.push(entry);
            if entries.len() > MAX_ELEMENTS {
                return Err(error(format!("more than {MAX_ELEMENTS} entries")));
            }
        }
    }
    if entries.is_empty() {
        return Err(error("no data items"));
    }
    // Build the tree: a stack of open groups, by level.
    let mut roots: Vec<Node> = Vec::new();
    let mut stack: Vec<Node> = Vec::new();
    let mut skip_below: Option<u32> = None;
    for entry in entries {
        if let Some(level) = skip_below {
            if entry.level > level {
                continue;
            }
            skip_below = None;
        }
        if entry.redefines {
            skip_below = Some(entry.level);
            continue;
        }
        while let Some(top) = stack.last() {
            if top.entry.level >= entry.level {
                let done = stack.pop().ok_or_else(|| error("unbalanced levels"))?;
                match stack.last_mut() {
                    Some(parent) => parent.children.push(done),
                    None => roots.push(done),
                }
            } else {
                break;
            }
        }
        if stack.len() > MAX_SCHEMA_DEPTH {
            return Err(error("groups nest too deeply"));
        }
        let inherited = stack.last().map_or(Usage::Display, |parent| parent.usage);
        let usage = entry.usage.unwrap_or(inherited);
        stack.push(Node {
            entry,
            usage,
            children: Vec::new(),
        });
    }
    while let Some(done) = stack.pop() {
        match stack.last_mut() {
            Some(parent) => parent.children.push(done),
            None => roots.push(done),
        }
    }
    let mut segments: Vec<Segment> = Vec::new();
    let mut loose: Vec<Element> = Vec::new();
    for root in roots {
        if root.entry.level == 1 && !root.children.is_empty() {
            let id = root
                .entry
                .name
                .clone()
                .unwrap_or_else(|| "record".to_owned());
            let elements = root
                .children
                .into_iter()
                .map(|child| element(child, 1))
                .collect::<Result<Vec<_>>>()?;
            segments.push(Segment {
                id,
                tag: None,
                elements,
            });
        } else {
            loose.push(element(root, 1)?);
        }
    }
    if !loose.is_empty() {
        segments.insert(
            0,
            Segment {
                id: "record".to_owned(),
                tag: None,
                elements: loose,
            },
        );
    }
    if segments
        .iter()
        .any(|segment| segment.length() > MAX_RECORD_LENGTH)
    {
        return Err(error("a record is longer than 16 MiB"));
    }
    Ok(Schema {
        form: Form::Copybook,
        tag_length: 0,
        segments,
        structures: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_pictures_and_usages() {
        let schema = parse(
            b"      * a comment line\n       01  ACCOUNT-REC.\n           05  ACCT-ID      PIC 9(6).\n           05  ACCT-NAME    PIC X(20).\n           05  BALANCE      PIC S9(7)V99 COMP-3.\n           05  FLAGS        PIC S9(4) COMP.\n           05  ALT REDEFINES FLAGS PIC XX.\n           05  ITEM-COUNT   PIC 99.\n           05  ITEMS OCCURS 1 TO 5 TIMES DEPENDING ON ITEM-COUNT.\n               10 ITEM-CODE PIC X(3).\n               10 FILLER    PIC X.\n           05  DELTA        PIC S9(3)V9 SIGN LEADING SEPARATE.\n           05  ZONED        PIC S999.\n           88  IS-ZERO VALUE 0.\n",
        )
        .unwrap();
        assert_eq!(schema.segments.len(), 1);
        let segment = &schema.segments[0];
        assert_eq!(segment.id, "ACCOUNT-REC");
        let names: Vec<_> = segment
            .elements
            .iter()
            .map(|element| element.name.clone().unwrap_or_default())
            .collect();
        assert_eq!(
            names,
            [
                "ACCT-ID",
                "ACCT-NAME",
                "BALANCE",
                "FLAGS",
                "ITEM-COUNT",
                "ITEMS",
                "DELTA",
                "ZONED"
            ]
        );
        // 6 + 20 + 5 + 2 + 2 + 5 * 4 + 5 + 3
        assert_eq!(segment.length(), 63);
        let ElementKind::Field(balance) = &segment.elements[2].kind else {
            panic!("a field");
        };
        assert_eq!(
            (balance.ty, balance.length, balance.implicit),
            (FieldType::Packed, 5, 2)
        );
        assert_eq!(
            segment.elements[5].depends_on.as_deref(),
            Some("ITEM-COUNT")
        );
    }

    #[test]
    fn rejects_bad_copybooks() {
        assert!(parse(b"01 A.\n 05 B PIC Q(3).\n").is_err());
        assert!(parse(b"").is_err());
        assert!(parse(b"01 A.\n 05 B OCCURS 0 TIMES PIC X.\n").is_err());
    }

    fn length(picture: &str) -> usize {
        let schema = parse(format!("01 A.\n 05 B PIC {picture}.\n").as_bytes()).unwrap();
        schema.segments[0].length()
    }

    #[test]
    fn measures_pictures_without_expanding_them() {
        assert_eq!(length("X(3)"), 3);
        assert_eq!(length("Z(4)9.99"), 8);
        assert_eq!(length("9(3)CR"), 5);
        assert_eq!(length("9(3)DBB"), 6);
        assert_eq!(length("X(16777216)"), 16 * 1024 * 1024);
        assert!(parse(b"01 A.\n 05 B PIC X(16777217).\n").is_err());
        assert!(parse(b"01 A.\n 05 B PIC CCR.\n").is_err());
    }

    #[test]
    fn limits_numbers_to_38_digits() {
        // A 16-byte binary item holds 38 digits.
        assert_eq!(length("S9(20)V9(18) COMP"), 16);
        assert_eq!(length("9(38) COMP-3"), 20);
        let error = parse(b"01 A.\n 05 B PIC S9(229)V9(92002)V9 COMP.\n").unwrap_err();
        assert!(error.to_string().contains("more than 38 digits"), "{error}");
        assert!(parse(b"01 A.\n 05 B PIC 9(39).\n").is_err());
        assert!(parse(b"01 A.\n 05 B PIC 9(20)V9(19) COMP-3.\n").is_err());
    }

    #[test]
    fn limits_records_to_16_mib() {
        // Each item fits, but together they do not: the record is
        // rejected before a reader sizes a buffer for it.
        let items: String = (0..40)
            .map(|index| format!(" 05 B{index} PIC X(16777215).\n"))
            .collect();
        let error = parse(format!("01 A.\n{items}").as_bytes()).unwrap_err();
        assert!(error.to_string().contains("longer than 16 MiB"), "{error}");
        assert!(parse(format!("05 B PIC X(9000000).\n{items}").as_bytes()).is_err());
    }
}
