//! Reading the parts of a workbook: the sheet list, shared strings, the
//! number formats that make a cell a date, and the cells of each sheet.

use std::collections::{BTreeMap, HashMap};
use std::io::Cursor;

use lina_value::{Date, LocalDateTime, LocalTime, Number, Period, Value, temporal};

use super::xml::{Token, Tokens, attribute};
use super::{MAX_CELLS, MAX_COLUMN, MAX_ROW, SheetCells, error};
use crate::error::Result;

/// What the number format of a cell makes of its number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NumberKind {
    Plain,
    Date,
    DateTime,
    Time,
    Duration,
}

/// The kind of a format code such as `yyyy-mm-dd hh:mm` or `[h]:mm`.
pub(crate) fn format_kind(code: &str) -> NumberKind {
    // Only the first section (positive numbers) matters.
    let mut date = false;
    let mut time = false;
    let mut elapsed = false;
    let mut chars = code.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            ';' => break,
            '"' => {
                for next in chars.by_ref() {
                    if next == '"' {
                        break;
                    }
                }
            }
            '\\' | '_' | '*' => {
                chars.next();
            }
            '[' => {
                let mut inner = String::new();
                for next in chars.by_ref() {
                    if next == ']' {
                        break;
                    }
                    inner.push(next.to_ascii_lowercase());
                }
                if !inner.is_empty() && inner.chars().all(|ch| matches!(ch, 'h' | 'm' | 's')) {
                    elapsed = true;
                }
            }
            'y' | 'Y' | 'd' | 'D' => date = true,
            'h' | 'H' | 's' | 'S' => time = true,
            'm' | 'M' => {}
            'g' | 'G' => {
                // `General`.
                let rest: String = std::iter::once(ch).chain(chars.clone().take(6)).collect();
                if rest.eq_ignore_ascii_case("general") {
                    for _ in 0..6 {
                        chars.next();
                    }
                }
            }
            _ => {}
        }
    }
    if elapsed {
        return NumberKind::Duration;
    }
    match (date, time) {
        (true, true) => NumberKind::DateTime,
        (true, false) => NumberKind::Date,
        (false, true) => NumberKind::Time,
        (false, false) => NumberKind::Plain,
    }
}

/// The kind of a built-in number format.
fn builtin_kind(id: u32) -> NumberKind {
    match id {
        14..=17 | 27..=31 | 34..=36 | 50..=58 => NumberKind::Date,
        18..=21 | 32 | 33 | 45 | 47 => NumberKind::Time,
        22 => NumberKind::DateTime,
        46 => NumberKind::Duration,
        _ => NumberKind::Plain,
    }
}

pub(crate) struct Workbook<'a> {
    archive: zip::ZipArchive<Cursor<&'a [u8]>>,
    progress: &'a crate::watch::Progress,
    /// The sheets in workbook order: name and part path.
    pub sheets: Vec<(String, String)>,
    strings: Vec<String>,
    /// The number kind of each cell style.
    styles: Vec<NumberKind>,
    date1904: bool,
}

/// The text of an XML part: UTF-8, or the UTF-16 or UTF-32 its byte
/// order mark names. Malformed text is an error, never replaced.
fn text_of(path: &str, mut bytes: Vec<u8>) -> Result<String> {
    let charset = crate::encoding::sniff_bom(&bytes)
        .map_or(crate::encoding::Charset::Utf8, |(charset, _)| charset);
    if charset == crate::encoding::Charset::Utf8 {
        if bytes.starts_with(b"\xef\xbb\xbf") {
            bytes.drain(..3);
        }
        return String::from_utf8(bytes).map_err(|cause| {
            error(format!(
                "the input is not a valid Excel file: the part `{path}` is not valid UTF-8 (offset {})",
                cause.utf8_error().valid_up_to()
            ))
        });
    }
    crate::encoding::decode_strict(&bytes, charset)
        .map(|text| text.into_owned())
        .map_err(|cause| {
            let at = match cause.location {
                Some(crate::Location::Offset(offset)) => format!(" (offset {offset})"),
                _ => String::new(),
            };
            error(format!(
                "the input is not a valid Excel file: the part `{path}` is not valid {}{at}",
                charset.name()
            ))
        })
}

fn directory(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(dir, _)| dir)
}

/// A relationship target, relative to the part in `dir`, as a path in the
/// archive.
fn resolve(dir: &str, target: &str) -> String {
    let mut parts: Vec<&str> = if let Some(absolute) = target.strip_prefix('/') {
        return normalize(absolute.split('/').collect());
    } else if dir.is_empty() {
        Vec::new()
    } else {
        dir.split('/').collect()
    };
    parts.extend(target.split('/'));
    normalize(parts)
}

fn normalize(parts: Vec<&str>) -> String {
    let mut out: Vec<&str> = Vec::new();
    for part in parts {
        match part {
            "" | "." => {}
            ".." => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out.join("/")
}

impl<'a> Workbook<'a> {
    pub(crate) fn open(bytes: &'a [u8], progress: &'a crate::watch::Progress) -> Result<Self> {
        let archive = zip::ZipArchive::new(Cursor::new(bytes))
            .map_err(|cause| error(format!("the input is not a valid Excel file: {cause}")))?;
        let mut workbook = Workbook {
            archive,
            progress,
            sheets: Vec::new(),
            strings: Vec::new(),
            styles: Vec::new(),
            date1904: false,
        };
        let main = workbook
            .relationships("_rels/.rels", "")?
            .into_iter()
            .find(|(kind, _, _)| kind.ends_with("/officeDocument"))
            .map(|(_, _, target)| target)
            .unwrap_or_else(|| "xl/workbook.xml".to_owned());
        let dir = directory(&main).to_owned();
        let file = main.rsplit('/').next().unwrap_or("workbook.xml");
        let rels_path = if dir.is_empty() {
            format!("_rels/{file}.rels")
        } else {
            format!("{dir}/_rels/{file}.rels")
        };
        let rels = workbook.relationships(&rels_path, &dir)?;
        let text = workbook
            .part(&main)?
            .ok_or_else(|| error("the Excel file has no workbook part"))?;
        let by_id: HashMap<&str, &str> = rels
            .iter()
            .map(|(_, id, target)| (id.as_str(), target.as_str()))
            .collect();
        for token in Tokens::new(&text) {
            progress.check(0)?;
            if let Token::Start {
                name, attributes, ..
            } = token
            {
                match name {
                    "workbookPr" => {
                        workbook.date1904 =
                            matches!(attribute(&attributes, "date1904"), Some("1" | "true"));
                    }
                    "sheet" => {
                        let sheet = attribute(&attributes, "name")
                            .unwrap_or_default()
                            .to_owned();
                        let Some(target) =
                            attribute(&attributes, "id").and_then(|id| by_id.get(id))
                        else {
                            continue;
                        };
                        workbook.sheets.push((sheet, (*target).to_owned()));
                    }
                    _ => {}
                }
            }
        }
        if let Some((_, _, target)) = rels
            .iter()
            .find(|(kind, _, _)| kind.ends_with("/sharedStrings"))
        {
            let target = target.clone();
            workbook.strings = workbook.shared_strings(&target)?;
        }
        if let Some((_, _, target)) = rels.iter().find(|(kind, _, _)| kind.ends_with("/styles")) {
            let target = target.clone();
            workbook.styles = workbook.styles(&target)?;
        }
        Ok(workbook)
    }

    /// The text of a part, or `None` when the archive has no such entry.
    fn part(&mut self, path: &str) -> Result<Option<String>> {
        let index = match self.archive.index_for_name(path) {
            Some(index) => index,
            None => {
                let lower = path.to_ascii_lowercase();
                let found = (0..self.archive.len()).find(|index| {
                    self.archive.name_for_index(*index).is_some_and(|name| {
                        name.ok()
                            .is_some_and(|name| name.to_ascii_lowercase() == lower)
                    })
                });
                match found {
                    Some(index) => index,
                    None => return Ok(None),
                }
            }
        };
        let entry = self
            .archive
            .by_index(index)
            .map_err(|cause| error(format!("the input is not a valid Excel file: {cause}")))?;
        let mut bytes = Vec::new();
        self.progress.read_into(entry, &mut bytes, |cause| {
            error(format!("the input is not a valid Excel file: {cause}"))
        })?;
        text_of(path, bytes).map(Some)
    }

    /// The relationships of a part: type, id and resolved target.
    fn relationships(&mut self, path: &str, dir: &str) -> Result<Vec<(String, String, String)>> {
        let Some(text) = self.part(path)? else {
            return Ok(Vec::new());
        };
        let mut out = Vec::new();
        for token in Tokens::new(&text) {
            self.progress.check(0)?;
            if let Token::Start {
                name: "Relationship",
                attributes,
                ..
            } = token
            {
                if attribute(&attributes, "TargetMode") == Some("External") {
                    continue;
                }
                let kind = attribute(&attributes, "Type")
                    .unwrap_or_default()
                    .to_owned();
                let id = attribute(&attributes, "Id").unwrap_or_default().to_owned();
                let target = resolve(dir, attribute(&attributes, "Target").unwrap_or_default());
                out.push((kind, id, target));
            }
        }
        Ok(out)
    }

    fn shared_strings(&mut self, path: &str) -> Result<Vec<String>> {
        let Some(text) = self.part(path)? else {
            return Ok(Vec::new());
        };
        let mut out = Vec::new();
        let mut current = String::new();
        let mut run = String::new();
        let mut in_text = false;
        let mut phonetic = 0usize;
        for token in Tokens::new(&text) {
            self.progress.check(0)?;
            match token {
                Token::Start {
                    name: "si", empty, ..
                } => {
                    current.clear();
                    if empty {
                        out.push(String::new());
                    }
                }
                Token::End { name: "si" } => out.push(std::mem::take(&mut current)),
                Token::Start {
                    name: "rPh",
                    empty: false,
                    ..
                } => phonetic += 1,
                Token::End { name: "rPh" } => phonetic = phonetic.saturating_sub(1),
                Token::Start {
                    name: "t",
                    empty: false,
                    ..
                } => in_text = true,
                // Each text element is one escaped string: runs are decoded one by one.
                Token::End { name: "t" } => {
                    in_text = false;
                    current.push_str(&super::unescape_cell_text(&std::mem::take(&mut run)));
                }
                Token::Text(text) if in_text && phonetic == 0 => run.push_str(&text),
                _ => {}
            }
        }
        Ok(out)
    }

    fn styles(&mut self, path: &str) -> Result<Vec<NumberKind>> {
        let Some(text) = self.part(path)? else {
            return Ok(Vec::new());
        };
        let mut formats: HashMap<u32, NumberKind> = HashMap::new();
        let mut styles = Vec::new();
        let mut in_cell_xfs = false;
        for token in Tokens::new(&text) {
            self.progress.check(0)?;
            match token {
                Token::Start {
                    name: "numFmt",
                    attributes,
                    ..
                } => {
                    if let (Some(id), Some(code)) = (
                        attribute(&attributes, "numFmtId").and_then(|id| id.parse().ok()),
                        attribute(&attributes, "formatCode"),
                    ) {
                        formats.insert(id, format_kind(code));
                    }
                }
                Token::Start {
                    name: "cellXfs",
                    empty,
                    ..
                } => in_cell_xfs = !empty,
                Token::End { name: "cellXfs" } => in_cell_xfs = false,
                Token::Start {
                    name: "xf",
                    attributes,
                    ..
                } if in_cell_xfs => {
                    let id: u32 = attribute(&attributes, "numFmtId")
                        .and_then(|id| id.parse().ok())
                        .unwrap_or(0);
                    styles.push(
                        formats
                            .get(&id)
                            .copied()
                            .unwrap_or_else(|| builtin_kind(id)),
                    );
                }
                _ => {}
            }
        }
        Ok(styles)
    }

    /// The cells of a sheet at or after `offset`.
    pub(crate) fn cells(
        &mut self,
        path: &str,
        offset: (u32, u32),
        count: &mut usize,
    ) -> Result<SheetCells> {
        let Some(text) = self.part(path)? else {
            return Err(error(format!("the Excel file has no sheet part `{path}`")));
        };
        let mut rows: BTreeMap<u32, Vec<(u32, Value)>> = BTreeMap::new();
        let mut row: u32 = 0;
        let mut next_row: u32 = 0;
        let mut column: u32 = 0;
        let mut cell: Option<CellState> = None;
        let mut capture: Option<Capture> = None;
        for token in Tokens::new(&text) {
            self.progress.check(0)?;
            match token {
                Token::Start {
                    name: "row",
                    attributes,
                    ..
                } => {
                    row = attribute(&attributes, "r")
                        .and_then(|r| r.parse::<u32>().ok())
                        .and_then(|r| r.checked_sub(1))
                        .unwrap_or(next_row);
                    next_row = row.saturating_add(1);
                    column = 0;
                }
                Token::Start {
                    name: "c",
                    attributes,
                    empty,
                } => {
                    let (at_row, at_column) = match attribute(&attributes, "r").and_then(reference)
                    {
                        Some(position) => position,
                        None => (row, column),
                    };
                    column = at_column.saturating_add(1);
                    if empty {
                        continue;
                    }
                    cell = Some(CellState {
                        row: at_row,
                        column: at_column,
                        kind: attribute(&attributes, "t").unwrap_or("n").to_owned(),
                        style: attribute(&attributes, "s")
                            .and_then(|s| s.parse().ok())
                            .unwrap_or(0),
                        value: String::new(),
                        inline: String::new(),
                        run: String::new(),
                    });
                }
                Token::Start {
                    name: "v",
                    empty: false,
                    ..
                } if cell.is_some() => {
                    capture = Some(Capture::Value);
                }
                Token::Start {
                    name: "t",
                    empty: false,
                    ..
                } if cell.is_some() => {
                    capture = Some(Capture::Inline);
                }
                Token::End { name: "v" } => capture = None,
                Token::End { name: "t" } => {
                    capture = None;
                    if let Some(state) = &mut cell {
                        let run = std::mem::take(&mut state.run);
                        state.inline.push_str(&super::unescape_cell_text(&run));
                    }
                }
                Token::Text(text) => match (&capture, &mut cell) {
                    (Some(Capture::Value), Some(state)) => state.value.push_str(&text),
                    (Some(Capture::Inline), Some(state)) => state.run.push_str(&text),
                    _ => {}
                },
                Token::End { name: "c" } => {
                    let Some(state) = cell.take() else {
                        continue;
                    };
                    capture = None;
                    if state.row < offset.0
                        || state.column < offset.1
                        || state.row > MAX_ROW
                        || state.column > MAX_COLUMN
                    {
                        continue;
                    }
                    let Some(value) = self.value(&state)? else {
                        continue;
                    };
                    *count += 1;
                    if *count > MAX_CELLS {
                        return Err(error(format!(
                            "the workbook has more than {MAX_CELLS} cells"
                        )));
                    }
                    rows.entry(state.row)
                        .or_default()
                        .push((state.column, value));
                }
                _ => {}
            }
        }
        Ok(rows
            .into_iter()
            .map(|(row, mut cells)| {
                cells.sort_by_key(|(column, _)| *column);
                cells.dedup_by(|later, earlier| later.0 == earlier.0);
                (row, cells)
            })
            .collect())
    }

    fn value(&self, state: &CellState) -> Result<Option<Value>> {
        let text = state.value.trim();
        Ok(Some(match state.kind.as_str() {
            "s" => {
                let index: u64 = text.parse().map_err(|_| {
                    error(format!(
                        "the Excel file is corrupt: `{text}` is not a valid shared string index"
                    ))
                })?;
                // Too large for a `usize` (on a 32-bit target) is no string,
                // as on a 64-bit target.
                let string = usize::try_from(index)
                    .ok()
                    .and_then(|index| self.strings.get(index))
                    .ok_or_else(|| {
                        error(format!(
                            "the Excel file is corrupt: there is no shared string {index}"
                        ))
                    })?;
                Value::string(string.as_str())
            }
            "inlineStr" => Value::string(state.inline.as_str()),
            "str" => Value::string(&*super::unescape_cell_text(&state.value)),
            "b" => Value::Bool(matches!(text, "1" | "true")),
            "e" => Value::string(text),
            "d" => {
                if text.is_empty() {
                    return Ok(None);
                }
                temporal::parse_local_date_time(text)
                    .map(Value::LocalDateTime)
                    .or_else(|| temporal::parse_date(text).map(Value::Date))
                    .unwrap_or_else(|| Value::string(text))
            }
            _ => {
                if text.is_empty() {
                    return Ok(None);
                }
                let number: f64 = text.parse().map_err(|_| {
                    error(format!(
                        "the Excel file is corrupt: `{text}` is not a valid number"
                    ))
                })?;
                let kind = self
                    .styles
                    .get(state.style)
                    .copied()
                    .unwrap_or(NumberKind::Plain);
                serial_value(number, kind, self.date1904).unwrap_or_else(|| number_from_f64(number))
            }
        }))
    }
}

enum Capture {
    Value,
    Inline,
}

struct CellState {
    row: u32,
    column: u32,
    kind: String,
    style: usize,
    value: String,
    /// The decoded text of an inline string's runs.
    inline: String,
    /// The raw text of the run being read.
    run: String,
}

/// A cell reference such as `B3` as a 0-based `(row, column)`.
fn reference(text: &str) -> Option<(u32, u32)> {
    let split = text.find(|ch: char| ch.is_ascii_digit())?;
    let (letters, digits) = text.split_at(split);
    if letters.is_empty()
        || letters.len() > 3
        || !letters.bytes().all(|byte| byte.is_ascii_alphabetic())
    {
        return None;
    }
    let mut column: u32 = 0;
    for byte in letters.bytes() {
        column = column * 26 + u32::from(byte.to_ascii_uppercase() - b'A') + 1;
    }
    let row: u32 = digits.parse().ok()?;
    Some((row.checked_sub(1)?, column - 1))
}

pub(crate) fn number_from_f64(value: f64) -> Value {
    if value.fract() == 0.0 && value.abs() < 9_007_199_254_740_992.0 {
        return Value::Number(Number::from_i64(value as i64));
    }
    match Number::from_f64(value).and_then(|_| Number::parse(&format!("{value}"))) {
        Some(number) => Value::Number(number),
        None => Value::Null,
    }
}

/// The date and time an Excel serial stands for: whole days from the
/// epoch and the fraction of a day.
fn serial_parts(serial: f64, date1904: bool) -> Option<(Date, LocalTime)> {
    if !(0.0..2_958_466.0).contains(&serial) {
        return None;
    }
    let mut millis = (serial * 86_400_000.0).round() as i64;
    let mut days = millis.div_euclid(86_400_000);
    millis = millis.rem_euclid(86_400_000);
    let epoch = if date1904 {
        jiff::civil::Date::constant(1904, 1, 1)
    } else {
        // Excel counts 1900-02-29, which did not exist: serials from 61 on
        // are one day ahead of the calendar.
        if days >= 61 {
            days -= 1;
        }
        jiff::civil::Date::constant(1899, 12, 31)
    };
    let date = epoch
        .checked_add(jiff::Span::new().try_days(days).ok()?)
        .ok()?;
    let time = LocalTime::new(
        (millis / 3_600_000) as i8,
        (millis / 60_000 % 60) as i8,
        (millis / 1000 % 60) as i8,
        (millis % 1000) as i32 * 1_000_000,
    )
    .ok()?;
    Some((date, time))
}

fn serial_value(serial: f64, kind: NumberKind, date1904: bool) -> Option<Value> {
    Some(match kind {
        NumberKind::Plain => return None,
        NumberKind::Duration => {
            let millis = (serial * 86_400_000.0).round();
            if !millis.is_finite() || millis.abs() > 1e17 {
                return None;
            }
            Value::Period(Period::from_nanos(millis as i128 * 1_000_000)?)
        }
        NumberKind::Time if (0.0..1.0).contains(&serial) => {
            Value::LocalTime(serial_parts(serial, date1904)?.1)
        }
        NumberKind::Date => {
            let (date, time) = serial_parts(serial, date1904)?;
            if time == LocalTime::midnight() {
                Value::Date(date)
            } else {
                Value::LocalDateTime(LocalDateTime::from_parts(date, time))
            }
        }
        NumberKind::Time | NumberKind::DateTime => {
            let (date, time) = serial_parts(serial, date1904)?;
            Value::LocalDateTime(LocalDateTime::from_parts(date, time))
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_number_formats() {
        assert_eq!(format_kind("yyyy-mm-dd"), NumberKind::Date);
        assert_eq!(
            format_kind("yyyy\\-mm\\-dd\\ hh:mm:ss"),
            NumberKind::DateTime
        );
        assert_eq!(format_kind("hh:mm:ss AM/PM"), NumberKind::Time);
        assert_eq!(format_kind("[h]:mm"), NumberKind::Duration);
        assert_eq!(format_kind("0.00"), NumberKind::Plain);
        assert_eq!(format_kind("General"), NumberKind::Plain);
        assert_eq!(format_kind("\"days\" 0"), NumberKind::Plain);
        assert_eq!(format_kind("[Red]0.00;[Blue]-0.00"), NumberKind::Plain);
        assert_eq!(format_kind("[$-409]d-mmm-yy"), NumberKind::Date);
    }

    #[test]
    fn converts_serials() {
        let date = |serial| serial_value(serial, NumberKind::Date, false);
        assert_eq!(date(1.0), Some(Value::Date(Date::constant(1900, 1, 1))));
        assert_eq!(date(59.0), Some(Value::Date(Date::constant(1900, 2, 28))));
        assert_eq!(date(61.0), Some(Value::Date(Date::constant(1900, 3, 1))));
        assert_eq!(date(45356.0), Some(Value::Date(Date::constant(2024, 3, 5))));
        assert_eq!(
            serial_value(0.0, NumberKind::Date, true),
            Some(Value::Date(Date::constant(1904, 1, 1)))
        );
        assert_eq!(
            serial_value(0.5, NumberKind::Time, false),
            Some(Value::LocalTime(LocalTime::constant(12, 0, 0, 0)))
        );
        assert_eq!(date(-1.0), None);
        assert_eq!(reference("AB12"), Some((11, 27)));
        assert_eq!(resolve("xl", "../docProps/a.xml"), "docProps/a.xml");
        assert_eq!(resolve("xl", "/xl/worksheets/s.xml"), "xl/worksheets/s.xml");
    }
}
