//! Excel workbooks (`application/xlsx`, id `excel`), Office Open XML
//! spreadsheets. Built with the `xlsx` feature.
//!
//! # Reader
//!
//! A workbook reads as an object with one entry per worksheet, in workbook
//! order, keyed by the sheet name. Each sheet is an array of rows; each row
//! is an object.
//!
//! - The table starts at `tableOffset` (a cell such as `B3`): rows above
//!   it and columns to its left are ignored. Without it the table starts
//!   at the first row and the first column that hold a value.
//! - The table's columns run from its first column to the last column that
//!   holds a value in any of its rows. With `header=true` (the default) the
//!   first row of the table names them; an empty header cell, and a column
//!   to the right of the header, is named by its column letter. With
//!   `header=false` every column is named by its letter (`A`, `B`, …).
//! - Every row has an entry for every column of the table; empty cells are
//!   null.
//! - `ignoreEmptyLine=true` (the default) skips rows without a value;
//!   with `false` they read as rows of nulls.
//! - Text cells are strings, numbers are numbers (integral values without
//!   a fraction), booleans are booleans, error cells are their text
//!   (`#DIV/0!`), formulas are their cached value. A number formatted as a
//!   date (`yyyy-mm-dd`) is a Date, or a LocalDateTime when it has a time
//!   of day; formatted as a date and time it is a LocalDateTime, as a time
//!   (`hh:mm`) a LocalTime (a LocalDateTime from serial 1 on), and as a
//!   duration (`[h]:mm`) a Period. Both the 1900 and the 1904 date systems
//!   are read.
//!
//! The archive is checked before it is parsed: at most [`MAX_ENTRIES`]
//! entries, [`MAX_UNCOMPRESSED`] bytes once inflated, every entry inflating
//! to no more than it declares, and, with `zipBombCheck=true` (the
//! default), no entry above 1 MiB inflating more than 100 times. A
//! workbook reads at most [`MAX_CELLS`] cells.
//!
//! # Writer
//!
//! The value must be an object of sheets (name to array of row objects) or
//! a single array of rows, written as `Sheet1`. A sheet's columns are its
//! rows' keys, in the order they first appear, and every value goes in
//! the column of its key; with `header=true` (the default) the first line
//! names the columns. Strings, numbers and booleans become
//! cells of their type, dates and times become date cells formatted
//! `yyyy-mm-dd`, `yyyy-mm-dd hh:mm:ss` or `hh:mm:ss`, null leaves the cell
//! empty, and other values are an error. `tableOffset` moves the table.
//! The output is deterministic: the same value gives the same bytes.

use std::io::{Cursor, Read, Write};

mod reader;
mod xml;

use lina_value::{Items, Key, ObjectBuilder, Value, temporal};

use crate::error::{FormatError, Result};
use crate::props::{Properties, PropertySpec};

pub(crate) const READER_PROPERTIES: &[PropertySpec] = &[
    PropertySpec::boolean("header"),
    PropertySpec::boolean("ignoreEmptyLine"),
    PropertySpec::string("tableOffset"),
    PropertySpec::boolean("zipBombCheck"),
];

pub(crate) const WRITER_PROPERTIES: &[PropertySpec] = &[
    PropertySpec::boolean("header"),
    PropertySpec::string("tableOffset"),
];

/// The most entries an archive may have.
pub const MAX_ENTRIES: usize = 10_000;
/// The most bytes all entries of an archive may inflate to: 512 MiB.
pub const MAX_UNCOMPRESSED: u64 = 512 * 1024 * 1024;
/// The most cells a workbook may hold.
pub const MAX_CELLS: usize = 10_000_000;
/// Excel's last column (`XFD`), counting from 0.
pub(crate) const MAX_COLUMN: u32 = 16_383;
/// Excel's last row, counting from 0.
pub(crate) const MAX_ROW: u32 = 1_048_575;

pub(crate) fn error(message: impl Into<String>) -> FormatError {
    FormatError::new(message)
}

/// The column letters of a 0-based column: 0 is `A`, 26 is `AA`.
pub(crate) fn column_name(mut column: u32) -> String {
    let mut letters = Vec::new();
    loop {
        letters.push(b'A' + (column % 26) as u8);
        if column < 26 {
            break;
        }
        column = column / 26 - 1;
    }
    letters.reverse();
    String::from_utf8(letters).unwrap_or_default()
}

/// A cell reference such as `B3` as a 0-based `(row, column)`.
fn parse_offset(text: &str) -> Result<(u32, u32)> {
    let invalid = || {
        error(format!(
            "`{text}` is not a valid value for the property `tableOffset`: expected a cell reference such as `B3`"
        ))
    };
    let text = text.trim();
    let split = text
        .find(|ch: char| ch.is_ascii_digit())
        .ok_or_else(invalid)?;
    let (letters, digits) = text.split_at(split);
    if letters.is_empty()
        || letters.len() > 3
        || !letters.chars().all(|ch| ch.is_ascii_alphabetic())
        || digits.is_empty()
        || !digits.chars().all(|ch| ch.is_ascii_digit())
    {
        return Err(invalid());
    }
    let mut column: u32 = 0;
    for ch in letters.bytes() {
        column = column * 26 + u32::from(ch.to_ascii_uppercase() - b'A') + 1;
    }
    let row: u32 = digits.parse().map_err(|_| invalid())?;
    if row == 0 || row - 1 > MAX_ROW || column - 1 > MAX_COLUMN {
        return Err(invalid());
    }
    Ok((row - 1, column - 1))
}

fn table_offset(props: &Properties) -> Result<(u32, u32)> {
    match props.string("tableOffset")? {
        Some(text) => parse_offset(text),
        None => Ok((0, 0)),
    }
}

/// Inflates every entry once, counting bytes, before the workbook is
/// parsed: a hostile archive fails here instead of exhausting memory.
fn check_archive(bytes: &[u8], ratio_check: bool, progress: &crate::watch::Progress) -> Result<()> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes))
        .map_err(|cause| error(format!("the input is not a valid Excel file: {cause}")))?;
    if archive.len() > MAX_ENTRIES {
        return Err(error(format!(
            "the Excel file has more than {MAX_ENTRIES} entries"
        )));
    }
    let mut total: u64 = 0;
    let mut sink = [0u8; 8192];
    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|cause| error(format!("the input is not a valid Excel file: {cause}")))?;
        let declared = entry.size();
        let compressed = entry.compressed_size().max(1);
        if declared > MAX_UNCOMPRESSED.saturating_sub(total) {
            return Err(error(format!(
                "the Excel file inflates to more than {MAX_UNCOMPRESSED} bytes"
            )));
        }
        if ratio_check && declared > 1024 * 1024 && declared / compressed > 100 {
            return Err(error(format!(
                "the entry `{}` inflates {} times, which looks like a zip bomb; set `zipBombCheck` to `false` to read it anyway",
                entry_name(&entry),
                declared / compressed
            )));
        }
        let mut actual: u64 = 0;
        loop {
            let read = entry
                .read(&mut sink)
                .map_err(|cause| error(format!("the input is not a valid Excel file: {cause}")))?;
            if read == 0 {
                break;
            }
            actual += read as u64;
            progress.check((total + actual) as usize)?;
            if actual > declared {
                return Err(error(format!(
                    "the Excel file is corrupt: the entry `{}` inflates to more than its declared size",
                    entry_name(&entry)
                )));
            }
        }
        total += actual;
    }
    Ok(())
}

fn entry_name<R: Read>(entry: &zip::read::ZipFile<'_, R>) -> String {
    entry
        .name()
        .map(|name| name.into_owned())
        .unwrap_or_else(|_| "?".to_owned())
}

/// The cells of one sheet at or after the table offset: rows in order,
/// each with its `(column, value)` cells in column order.
pub(crate) type SheetCells = Vec<(u32, Vec<(u32, Value)>)>;

fn sheet_rows(
    cells: SheetCells,
    offset: (u32, u32),
    header: bool,
    ignore_empty: bool,
    budget: &mut usize,
) -> Result<Vec<Value>> {
    // The table's columns run from the offset to the last column that holds
    // a value in any of its rows, the header included, so every row has the
    // same keys.
    let last = cells
        .iter()
        .filter_map(|(_, cells)| cells.last().map(|(column, _)| *column))
        .max();
    let Some(last) = last else {
        return Ok(Vec::new());
    };
    let mut rows = cells.into_iter().peekable();
    let mut header_cells = Vec::new();
    let mut first_body_row = offset.0;
    if header {
        if let Some((row, _)) = rows.peek()
            && *row == offset.0
            && let Some((_, cells)) = rows.next()
        {
            header_cells = cells;
        }
        first_body_row = offset.0 + 1;
    }
    let names: Vec<Key> = (offset.1..=last)
        .map(|column| {
            let name = header_cells
                .iter()
                .find(|(at, _)| *at == column)
                .and_then(|(_, value)| crate::scalar::scalar_text(value).map(|t| t.into_owned()))
                .unwrap_or_else(|| column_name(column));
            Key::new(name)
        })
        .collect();
    let mut out = Vec::new();
    let mut next_row = first_body_row;
    for (row, cells) in rows {
        if !ignore_empty {
            for _ in next_row..row {
                out.push(table_row(&names, offset, Vec::new(), budget)?);
            }
        }
        next_row = row + 1;
        out.push(table_row(&names, offset, cells, budget)?);
    }
    Ok(out)
}

/// A row object with an entry for every column of the table; empty cells are null.
fn table_row(
    names: &[Key],
    offset: (u32, u32),
    cells: Vec<(u32, Value)>,
    budget: &mut usize,
) -> Result<Value> {
    spend(budget, names.len())?;
    let mut builder = ObjectBuilder::new();
    let mut values = cells.into_iter().peekable();
    for (index, name) in names.iter().enumerate() {
        let column = offset.1 + index as u32;
        let value = match values.peek() {
            Some((at, _)) if *at == column => values.next().map(|(_, value)| value),
            _ => None,
        };
        builder.push(name.clone(), value.unwrap_or(Value::Null));
    }
    Ok(Value::object(builder.build()))
}

fn spend(budget: &mut usize, cells: usize) -> Result<()> {
    if cells > *budget {
        return Err(error(format!(
            "the workbook has more than {MAX_CELLS} cells"
        )));
    }
    *budget -= cells;
    Ok(())
}

pub(crate) fn read(bytes: &[u8], props: &Properties) -> Result<Value> {
    let header = props.bool_or("header", true)?;
    let ignore_empty = props.bool_or("ignoreEmptyLine", true)?;
    let explicit = match props.string("tableOffset")? {
        Some(text) => Some(parse_offset(text)?),
        None => None,
    };
    let progress = props.progress();
    check_archive(bytes, props.bool_or("zipBombCheck", true)?, &progress)?;
    let mut workbook = reader::Workbook::open(bytes, &progress)?;
    let mut cells = 0usize;
    let mut budget = MAX_CELLS;
    let mut sheets = ObjectBuilder::new();
    let sheets_list = std::mem::take(&mut workbook.sheets);
    for (name, path) in sheets_list {
        progress.check(0)?;
        let sheet = workbook.cells(&path, explicit.unwrap_or((0, 0)), &mut cells)?;
        // Without an offset the table starts at the first used row and
        // column.
        let offset = explicit.unwrap_or_else(|| {
            let row = sheet.first().map_or(0, |(row, _)| *row);
            let column = sheet
                .iter()
                .filter_map(|(_, cells)| cells.first().map(|(column, _)| *column))
                .min()
                .unwrap_or(0);
            (row, column)
        });
        let rows = sheet_rows(sheet, offset, header, ignore_empty, &mut budget)?;
        sheets.push(name.as_str(), Value::array(rows));
    }
    Ok(Value::object(sheets.build()))
}

// ---------------------------------------------------------------- writer

/// A cell to write.
enum Cell {
    Text(u32),
    Number(String),
    Bool(bool),
    /// A serial date with a style index.
    Date(String, u32),
}

const STYLE_DATE: u32 = 1;
const STYLE_DATETIME: u32 = 2;
const STYLE_TIME: u32 = 3;

struct SharedStrings {
    index: std::collections::HashMap<String, u32>,
    order: Vec<String>,
    count: usize,
}

impl SharedStrings {
    fn add(&mut self, text: &str) -> u32 {
        self.count += 1;
        if let Some(index) = self.index.get(text) {
            return *index;
        }
        let index = self.order.len() as u32;
        self.index.insert(text.to_owned(), index);
        self.order.push(text.to_owned());
        index
    }
}

/// Days from 1970-01-01 to a civil date (proleptic Gregorian).
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let yoe = year - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The Excel serial day (1900 system) of a date, or `None` before
/// 1900-03-01, where Excel's serials disagree with the calendar.
fn serial_day(date: lina_value::Date) -> Option<i64> {
    let days = days_from_civil(
        i64::from(date.year()),
        i64::from(date.month()),
        i64::from(date.day()),
    );
    // 1899-12-30 is serial 0.
    let serial = days - days_from_civil(1899, 12, 30);
    (serial >= 61).then_some(serial)
}

fn time_fraction(time: lina_value::LocalTime) -> f64 {
    let nanos = temporal::nanos_of_day(time) as f64;
    nanos / 86_400_000_000_000.0
}

fn serial_text(value: f64) -> String {
    let text = format!("{value}");
    text.strip_suffix(".0").map(str::to_owned).unwrap_or(text)
}

fn cell(value: &Value, strings: &mut SharedStrings, path: &str) -> Result<Option<Cell>> {
    let datetime = |date: lina_value::Date, time: lina_value::LocalTime| {
        serial_day(date).map(|day| {
            Cell::Date(
                serial_text(day as f64 + time_fraction(time)),
                STYLE_DATETIME,
            )
        })
    };
    // A cell holds times to the millisecond, as the reader reads them;
    // date-times before 1900-03-01 are written as text.
    let time = match value.plain() {
        Value::LocalDateTime(value) if serial_day(value.date()).is_some() => Some(value.time()),
        Value::LocalTime(time) => Some(*time),
        _ => None,
    };
    if time.is_some_and(|time| temporal::nanos_of_day(time) % 1_000_000 != 0) {
        return Err(FormatError::at_path(
            format!(
                "cannot write {} `{}` to Excel exactly: a cell holds times to the millisecond; round it in the script",
                crate::error::a(value.type_name()),
                crate::scalar::scalar_text(value).unwrap_or_default()
            ),
            path,
        ));
    }
    let cell = match value.plain() {
        Value::Null => return Ok(None),
        Value::String(text) | Value::Uri(text) => Cell::Text(strings.add(text)),
        Value::Binary(bytes) => match crate::scalar::binary_utf8(bytes) {
            Ok(text) => Cell::Text(strings.add(text)),
            Err(error) => return Err(FormatError::at_path(error.message, path)),
        },
        Value::Bool(value) => Cell::Bool(*value),
        Value::Number(number) => {
            let value = number.to_f64();
            if !value.is_finite() {
                return Err(FormatError::at_path(
                    format!(
                        "cannot write the number `{}` to Excel: it is too large for a cell",
                        number.to_canonical_string()
                    ),
                    path,
                ));
            }
            // A cell holds a double: a number with more digits than one
            // keeps would read back as another number.
            let exact = lina_value::Number::parse(&format!("{value:?}"))
                .is_some_and(|back| back.cmp_value(number).is_eq());
            if !exact {
                return Err(FormatError::at_path(
                    format!(
                        "cannot write the number `{}` to Excel exactly: a cell keeps about 15 significant digits; write it as a String to keep every digit",
                        number.to_canonical_string()
                    ),
                    path,
                ));
            }
            Cell::Number(number.canonical().to_plain_string())
        }
        Value::Date(date) => match serial_day(*date) {
            Some(day) => Cell::Date(day.to_string(), STYLE_DATE),
            None => Cell::Text(strings.add(&temporal::format_date(*date))),
        },
        Value::LocalDateTime(value) => match datetime(value.date(), value.time()) {
            Some(cell) => cell,
            None => Cell::Text(strings.add(&temporal::format_local_date_time(*value))),
        },
        Value::DateTime(_) | Value::Time(_) => {
            return Err(FormatError::at_path(
                format!(
                    "cannot write {} with a time zone to Excel: a cell has no time zone; write a LocalDateTime or LocalTime instead",
                    crate::error::a(value.type_name())
                ),
                path,
            ));
        }
        Value::LocalTime(time) => Cell::Date(serial_text(time_fraction(*time)), STYLE_TIME),
        Value::Array(_) | Value::Object(_) | Value::Range(_) | Value::Function(_) => {
            return Err(FormatError::at_path(
                format!(
                    "cannot write {} to an Excel cell: expected a single value",
                    crate::error::a(value.type_name())
                ),
                path,
            ));
        }
        other => match crate::scalar::scalar_text(other) {
            Some(text) => Cell::Text(strings.add(&text)),
            None => return Ok(None),
        },
    };
    Ok(Some(cell))
}

/// Escapes text for an XML attribute or element. The text has no
/// characters XML cannot hold (see [`escape_cell_text`]).
fn escape(text: &str, out: &mut String) {
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            ch => out.push(ch),
        }
    }
}

/// Whether `text` at `index` starts a `_xHHHH_` escape.
pub(crate) fn is_cell_escape(text: &str, index: usize) -> bool {
    let bytes = text.as_bytes();
    bytes.get(index..index + 2) == Some(b"_x")
        && bytes
            .get(index + 2..index + 6)
            .is_some_and(|hex| hex.iter().all(u8::is_ascii_hexdigit))
        && bytes.get(index + 6) == Some(&b'_')
}

/// Escapes the text of a cell. Characters XML cannot hold (controls but
/// tab and line breaks, U+FFFE, U+FFFF) are written as `_xHHHH_`, the
/// spreadsheet escape for them; an underscore that would start such an
/// escape is itself written `_x005F_`, so the text reads back unchanged.
fn escape_cell_text(text: &str, out: &mut String) {
    for (index, ch) in text.char_indices() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            // XML parsers turn a carriage return into a line feed, so it is an escape.
            '\t' | '\n' => out.push(ch),
            '_' if is_cell_escape(text, index) => out.push_str("_x005F_"),
            ch if (ch as u32) < 0x20 || ch == '\u{fffe}' || ch == '\u{ffff}' => {
                out.push_str(&format!("_x{:04X}_", ch as u32));
            }
            ch => out.push(ch),
        }
    }
}

/// Resolves the `_xHHHH_` escapes of cell text (see [`escape_cell_text`]);
/// a pair of surrogate escapes is one character, and an escape that names
/// no character stays as it is.
pub(crate) fn unescape_cell_text(text: &str) -> std::borrow::Cow<'_, str> {
    if !text.contains("_x") {
        return std::borrow::Cow::Borrowed(text);
    }
    let code_at = |index: usize| {
        is_cell_escape(text, index)
            .then(|| u32::from_str_radix(&text[index + 2..index + 6], 16).ok())
            .flatten()
    };
    let mut out = String::with_capacity(text.len());
    let mut index = 0;
    while index < text.len() {
        let decoded = match code_at(index) {
            Some(high @ 0xD800..=0xDBFF) => match code_at(index + 7) {
                Some(low @ 0xDC00..=0xDFFF) => {
                    char::from_u32(0x10000 + ((high - 0xD800) << 10) + (low - 0xDC00))
                        .map(|ch| (ch, 14))
                }
                _ => None,
            },
            Some(code) => char::from_u32(code).map(|ch| (ch, 7)),
            None => None,
        };
        match decoded {
            Some((ch, length)) => {
                out.push(ch);
                index += length;
            }
            None => {
                let ch = text[index..].chars().next().unwrap_or_default();
                out.push(ch);
                index += ch.len_utf8();
            }
        }
    }
    std::borrow::Cow::Owned(out)
}

fn check_sheet_name(name: &str, seen: &mut Vec<String>) -> Result<()> {
    let bad = name.is_empty()
        || name.chars().count() > 31
        || name.chars().any(char::is_control)
        || name.contains(['[', ']', ':', '*', '?', '/', '\\'])
        || name.starts_with('\'')
        || name.ends_with('\'');
    if bad {
        return Err(error(format!(
            "`{name}` is not a valid sheet name: expected 1 to 31 characters, none of `[]:*?/\\` or control characters, and no surrounding quotes"
        )));
    }
    let lower = name.to_lowercase();
    if seen.contains(&lower) {
        return Err(error(format!("duplicate sheet name `{name}`")));
    }
    seen.push(lower);
    Ok(())
}

/// Rows can be sparse. Keep only the column names between passes, then
/// sort and emit the populated cells of one row at a time.
fn sheet_xml(
    rows: Items<'_>,
    sheet: &str,
    header: bool,
    offset: (u32, u32),
    strings: &mut SharedStrings,
    progress: &crate::watch::Progress,
) -> Result<String> {
    let mut columns = Vec::new();
    let mut known = std::collections::HashMap::new();
    let mut width = 0;
    for (index, row) in rows.iter().enumerate() {
        progress.check(0)?;
        let object = match row.plain() {
            Value::Object(object) => object,
            Value::Null => continue,
            other => {
                return Err(FormatError::at_path(
                    format!(
                        "cannot write {} as an Excel row: expected an Object",
                        crate::error::a(other.type_name())
                    ),
                    format!("{sheet}[{index}]"),
                ));
            }
        };
        for (key, value) in object.iter() {
            progress.check(0)?;
            let column = *known.entry(key.name.clone()).or_insert_with(|| {
                columns.push(key.name.clone());
                columns.len() - 1
            });
            if column > MAX_COLUMN as usize {
                return Err(error(format!(
                    "the sheet `{sheet}` has more columns than Excel allows"
                )));
            }
            if header || !value.is_null() {
                width = width.max(column + 1);
            }
        }
    }
    let heading = usize::from(header && !columns.is_empty());
    let row_count = rows.len().saturating_add(heading);
    if row_count > (MAX_ROW + 1 - offset.0) as usize {
        return Err(error(format!(
            "the sheet `{sheet}` has more rows than Excel allows"
        )));
    }
    if width > (MAX_COLUMN + 1 - offset.1) as usize {
        return Err(error(format!(
            "the sheet `{sheet}` has more columns than Excel allows"
        )));
    }
    let last_row = offset.0 as usize + row_count;
    let mut out = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\">",
    );
    if width > 0 && row_count > 0 {
        out.push_str(&format!(
            "<dimension ref=\"{}{}:{}{}\"/>",
            column_name(offset.1),
            offset.0 + 1,
            column_name(offset.1 + width as u32 - 1),
            last_row
        ));
    }
    out.push_str("<sheetData>");
    let mut line = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for index in 0..row_count {
        progress.check(0)?;
        line.clear();
        if index < heading {
            for (column, name) in columns.iter().enumerate() {
                line.push((column, Cell::Text(strings.add(name))));
            }
        } else if let Some(value) = rows.get(index - heading)
            && let Some(object) = value.as_object()
        {
            seen.clear();
            for (key, value) in object.iter() {
                progress.check(0)?;
                let name = &key.name;
                let path = format!("{sheet}[{}].{name}", index - heading);
                let column = known[name];
                if !seen.insert(column) {
                    return Err(FormatError::at_path(
                        format!(
                            "the row has the key `{name}` twice; a row has one cell per column"
                        ),
                        path,
                    ));
                }
                if let Some(cell) = cell(value, strings, &path)? {
                    line.push((column, cell));
                }
            }
            line.sort_unstable_by_key(|(column, _)| *column);
        }
        let row = offset.0 as usize + index + 1;
        out.push_str(&format!("<row r=\"{row}\">"));
        for (column, cell) in &line {
            let reference = format!("{}{row}", column_name(offset.1 + *column as u32));
            match cell {
                Cell::Text(index) => {
                    out.push_str(&format!("<c r=\"{reference}\" t=\"s\"><v>{index}</v></c>"))
                }
                Cell::Number(text) => {
                    out.push_str(&format!("<c r=\"{reference}\"><v>{text}</v></c>"))
                }
                Cell::Bool(value) => out.push_str(&format!(
                    "<c r=\"{reference}\" t=\"b\"><v>{}</v></c>",
                    u8::from(*value)
                )),
                Cell::Date(serial, style) => out.push_str(&format!(
                    "<c r=\"{reference}\" s=\"{style}\"><v>{serial}</v></c>"
                )),
            }
        }
        out.push_str("</row>");
    }
    out.push_str("</sheetData></worksheet>");
    Ok(out)
}

const CONTENT_TYPES_HEAD: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Override PartName=\"/xl/workbook.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml\"/><Override PartName=\"/xl/styles.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml\"/><Override PartName=\"/xl/sharedStrings.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml\"/>";

const ROOT_RELS: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"xl/workbook.xml\"/></Relationships>";

const STYLES: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<styleSheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><numFmts count=\"3\"><numFmt numFmtId=\"164\" formatCode=\"yyyy\\-mm\\-dd\"/><numFmt numFmtId=\"165\" formatCode=\"yyyy\\-mm\\-dd\\ hh:mm:ss\"/><numFmt numFmtId=\"166\" formatCode=\"hh:mm:ss\"/></numFmts><fonts count=\"1\"><font><sz val=\"11\"/><name val=\"Calibri\"/></font></fonts><fills count=\"2\"><fill><patternFill patternType=\"none\"/></fill><fill><patternFill patternType=\"gray125\"/></fill></fills><borders count=\"1\"><border><left/><right/><top/><bottom/><diagonal/></border></borders><cellStyleXfs count=\"1\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\"/></cellStyleXfs><cellXfs count=\"4\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\" xfId=\"0\"/><xf numFmtId=\"164\" fontId=\"0\" fillId=\"0\" borderId=\"0\" xfId=\"0\" applyNumberFormat=\"1\"/><xf numFmtId=\"165\" fontId=\"0\" fillId=\"0\" borderId=\"0\" xfId=\"0\" applyNumberFormat=\"1\"/><xf numFmtId=\"166\" fontId=\"0\" fillId=\"0\" borderId=\"0\" xfId=\"0\" applyNumberFormat=\"1\"/></cellXfs><cellStyles count=\"1\"><cellStyle name=\"Normal\" xfId=\"0\" builtinId=\"0\"/></cellStyles></styleSheet>";

fn sheet_rows_of<'a>(value: &'a Value, name: &str) -> Result<Items<'a>> {
    match value.plain() {
        Value::Null => Ok(Items::Array(&[])),
        Value::Object(_) => Ok(Items::Array(std::slice::from_ref(value))),
        other => other.items().ok_or_else(|| {
            FormatError::at_path(
                format!(
                    "cannot write {} as an Excel sheet: expected an Array of rows",
                    crate::error::a(other.type_name())
                ),
                name,
            )
        }),
    }
}

pub(crate) fn write(value: &Value, props: &Properties) -> Result<Vec<u8>> {
    let header = props.bool_or("header", true)?;
    let offset = table_offset(props)?;
    let progress = props.progress();
    let mut sheets = Vec::new();
    if let Some(object) = value.as_object() {
        for (key, sheet) in object.iter() {
            progress.check(0)?;
            sheets.push((key.name.as_ref(), sheet_rows_of(sheet, &key.name)?));
        }
    } else if let Some(items) = value.items() {
        sheets.push(("Sheet1", items));
    } else {
        return Err(error(format!(
            "cannot write {} as Excel: expected an Object of sheets or an Array of rows",
            crate::error::a(value.type_name())
        )));
    }
    if sheets.is_empty() {
        sheets.push(("Sheet1", Items::Array(&[])));
    }
    let mut seen = Vec::new();
    let mut strings = SharedStrings {
        index: Default::default(),
        order: Vec::new(),
        count: 0,
    };
    let mut parts: Vec<(String, String)> = Vec::new();
    for (index, (name, rows)) in sheets.iter().enumerate() {
        check_sheet_name(name, &mut seen)?;
        let xml = sheet_xml(*rows, name, header, offset, &mut strings, &progress)?;
        parts.push((format!("xl/worksheets/sheet{}.xml", index + 1), xml));
    }

    let mut types = String::from(CONTENT_TYPES_HEAD);
    let mut workbook = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<workbook xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"><sheets>",
    );
    let mut rels = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">",
    );
    for (index, (name, _)) in sheets.iter().enumerate() {
        let number = index + 1;
        types.push_str(&format!("<Override PartName=\"/xl/worksheets/sheet{number}.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml\"/>"));
        workbook.push_str("<sheet name=\"");
        escape(name, &mut workbook);
        workbook.push_str(&format!("\" sheetId=\"{number}\" r:id=\"rId{number}\"/>"));
        rels.push_str(&format!("<Relationship Id=\"rId{number}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet\" Target=\"worksheets/sheet{number}.xml\"/>"));
    }
    let count = sheets.len();
    types.push_str("</Types>");
    workbook.push_str("</sheets></workbook>");
    rels.push_str(&format!("<Relationship Id=\"rId{}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles\" Target=\"styles.xml\"/><Relationship Id=\"rId{}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/sharedStrings\" Target=\"sharedStrings.xml\"/></Relationships>", count + 1, count + 2));
    let mut shared = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<sst xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" count=\"{}\" uniqueCount=\"{}\">",
        strings.count,
        strings.order.len()
    );
    for text in &strings.order {
        progress.check(0)?;
        let keep = text.starts_with(char::is_whitespace) || text.ends_with(char::is_whitespace);
        shared.push_str(if keep {
            "<si><t xml:space=\"preserve\">"
        } else {
            "<si><t>"
        });
        escape_cell_text(text, &mut shared);
        shared.push_str("</t></si>");
    }
    shared.push_str("</sst>");

    let mut files = vec![
        ("[Content_Types].xml".to_owned(), types),
        ("_rels/.rels".to_owned(), ROOT_RELS.to_owned()),
        ("xl/workbook.xml".to_owned(), workbook),
        ("xl/_rels/workbook.xml.rels".to_owned(), rels),
        ("xl/styles.xml".to_owned(), STYLES.to_owned()),
        ("xl/sharedStrings.xml".to_owned(), shared),
    ];
    files.extend(parts);
    zip_files(&files, &progress)
}

fn zip_files(files: &[(String, String)], progress: &crate::watch::Progress) -> Result<Vec<u8>> {
    let failed =
        |cause: &dyn std::fmt::Display| error(format!("cannot write the Excel file: {cause}"));
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .last_modified_time(zip::DateTime::default());
    for (name, text) in files {
        zip.start_file(name.as_str(), options)
            .map_err(|cause| failed(&cause))?;
        for chunk in text.as_bytes().chunks(64 * 1024) {
            progress.checkpoint()?;
            zip.write_all(chunk).map_err(|cause| failed(&cause))?;
        }
    }
    let cursor = zip.finish().map_err(|cause| failed(&cause))?;
    Ok(cursor.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use lina_value::Object;

    fn rows(value: &Value, sheet: &str) -> Vec<Value> {
        value
            .as_object()
            .unwrap()
            .get(sheet)
            .unwrap()
            .as_array()
            .unwrap()
            .to_vec()
    }

    #[test]
    fn column_names_and_offsets() {
        assert_eq!(column_name(0), "A");
        assert_eq!(column_name(25), "Z");
        assert_eq!(column_name(26), "AA");
        assert_eq!(column_name(16_383), "XFD");
        assert_eq!(parse_offset("B3").unwrap(), (2, 1));
        assert_eq!(parse_offset("aa10").unwrap(), (9, 26));
        assert!(parse_offset("3B").is_err());
        assert!(parse_offset("A0").is_err());
        assert!(parse_offset("XFE1").is_err());
    }

    #[test]
    fn round_trips_a_workbook() {
        let text = r#"{"Orders": [{"id": 1, "name": "Ann", "paid": true, "total": 12.5},
                                  {"id": 2, "name": " Bo ", "paid": false, "total": null}],
                       "Empty": []}"#;
        let value = crate::json::read(text.as_bytes(), &Properties::new()).unwrap();
        let bytes = write(&value, &Properties::new()).unwrap();
        assert_eq!(bytes, write(&value, &Properties::new()).unwrap());
        let back = read(&bytes, &Properties::new()).unwrap();
        let json = crate::json::write(&back, &Properties::new().with("indent", false)).unwrap();
        assert_eq!(
            String::from_utf8(json).unwrap(),
            r#"{"Orders":[{"id":1,"name":"Ann","paid":true,"total":12.5},{"id":2,"name":" Bo ","paid":false,"total":null}],"Empty":[]}"#
        );
    }

    #[test]
    fn cell_escapes_round_trip() {
        let texts = [
            "x\u{1}y",
            "_x0041_",
            "a_x000D_b",
            "_x00",
            "\u{ffff}",
            "_x005F_",
            "_xD83D__xDE00_",
        ];
        let rows: Vec<Value> = texts
            .iter()
            .map(|text| {
                Value::Object(lina_value::Object::from_entries(vec![(
                    Key::new("t"),
                    Value::from(*text),
                )]))
            })
            .collect();
        let bytes = write(&Value::array(rows), &Properties::new()).unwrap();
        let back = read(&bytes, &Properties::new()).unwrap();
        let sheet = back
            .as_object()
            .unwrap()
            .get("Sheet1")
            .unwrap()
            .as_array()
            .unwrap();
        let read: Vec<&str> = sheet
            .iter()
            .map(|row| row.as_object().unwrap().get("t").unwrap().as_str().unwrap())
            .collect();
        assert_eq!(read, texts);
        assert_eq!(
            unescape_cell_text("_x0041__xD83D__xDE00_ _xD83D_"),
            "A\u{1F600} _xD83D_"
        );
    }

    #[test]
    fn escapes_carriage_returns() {
        let row = crate::literal::read(br#"[{t: "a\rb"}]"#, &Properties::new()).unwrap();
        let mut escaped = String::new();
        escape_cell_text("a\rb", &mut escaped);
        assert_eq!(escaped, "a_x000D_b");
        let back = read(
            &write(&row, &Properties::new()).unwrap(),
            &Properties::new(),
        )
        .unwrap();
        assert_eq!(
            rows(&back, "Sheet1"),
            rows(
                &crate::literal::read(br#"{Sheet1: [{t: "a\rb"}]}"#, &Properties::new()).unwrap(),
                "Sheet1"
            )
        );
    }

    #[test]
    fn every_row_has_every_column() {
        let cells: SheetCells = vec![
            (0, vec![(0, Value::from("a"))]),
            (1, vec![(0, Value::from(1)), (2, Value::from(2))]),
            (3, vec![(1, Value::from(3))]),
        ];
        let keys = |rows: &[Value]| -> Vec<Vec<String>> {
            rows.iter()
                .map(|row| {
                    row.as_object()
                        .unwrap()
                        .keys()
                        .map(|k| k.name.to_string())
                        .collect()
                })
                .collect()
        };
        let mut budget = MAX_CELLS;
        let headed = sheet_rows(cells.clone(), (0, 0), true, false, &mut budget).unwrap();
        assert_eq!(keys(&headed), vec![vec!["a", "B", "C"]; 3]);
        let plain = sheet_rows(cells, (0, 0), false, true, &mut budget).unwrap();
        assert_eq!(keys(&plain), vec![vec!["A", "B", "C"]; 3]);
        assert!(plain[2].as_object().unwrap().get("C").unwrap().is_null());
    }

    #[test]
    fn rejects_values_a_cell_cannot_hold() {
        let row = |key: &str, value: Value| {
            Value::array(vec![Value::Object(lina_value::Object::from_entries(vec![
                (Key::new("a"), Value::from(1i64)),
                (Key::new(key), value),
            ]))])
        };
        let error = write(&row("a", Value::from(2i64)), &Properties::new()).unwrap_err();
        assert!(error.message.contains("the key `a` twice"), "{error}");
        let big = Value::Number(lina_value::Number::parse("9007199254740993").unwrap());
        let error = write(&row("b", big), &Properties::new()).unwrap_err();
        assert!(error.message.contains("exactly"), "{error}");
        for fine in ["9007199254740992", "0.1", "12.5", "-3e-7", "1e300"] {
            let number = Value::Number(lina_value::Number::parse(fine).unwrap());
            assert!(
                write(&row("b", number), &Properties::new()).is_ok(),
                "{fine}"
            );
        }
        let zoned =
            crate::literal::read(b"|2024-03-05T10:00:00+01:00|", &Properties::new()).unwrap();
        let error = write(&row("b", zoned), &Properties::new()).unwrap_err();
        assert!(error.message.contains("time zone"), "{error}");
    }

    #[test]
    fn reads_without_header_and_with_offset() {
        let text = r#"[{"a": "x", "b": 1}, {"a": "y", "b": 2}]"#;
        let value = crate::json::read(text.as_bytes(), &Properties::new()).unwrap();
        let props = Properties::new().with("tableOffset", "B2");
        let bytes = write(&value, &props).unwrap();
        let plain = read(&bytes, &Properties::new().with("header", false)).unwrap();
        let first = rows(&plain, "Sheet1")[0].clone();
        let keys: Vec<_> = first
            .as_object()
            .unwrap()
            .keys()
            .map(|k| k.name.to_string())
            .collect();
        assert_eq!(keys, ["B", "C"]);
        let offset = read(&bytes, &props).unwrap();
        assert_eq!(rows(&offset, "Sheet1").len(), 2);
    }

    #[test]
    fn writes_dates_as_date_cells() {
        let date = Value::Date(lina_value::Date::new(2024, 3, 5).unwrap());
        let value = Value::array(vec![Value::object(Object::from_entries(vec![(
            "d".into(),
            date,
        )]))]);
        let bytes = write(&value, &Properties::new()).unwrap();
        let back = read(&bytes, &Properties::new()).unwrap();
        let cell = rows(&back, "Sheet1")[0]
            .as_object()
            .unwrap()
            .get("d")
            .unwrap()
            .clone();
        assert_eq!(cell, Value::Date(lina_value::Date::constant(2024, 3, 5)));
    }

    /// A workbook openpyxl wrote (`tests/data/excel`).
    #[test]
    fn reads_a_workbook_from_another_implementation() {
        let bytes = include_bytes!("../../tests/data/excel/people.xlsx");
        let json = |value: &Value| {
            String::from_utf8(
                crate::json::write(value, &Properties::new().with("indent", false)).unwrap(),
            )
            .unwrap()
        };
        let value = read(bytes, &Properties::new()).unwrap();
        assert_eq!(
            json(&value),
            r#"{"People":[{"name":"Ann","age":34,"score":1.5,"member":true,"joined":"2020-05-17","seen":"2024-03-05T10:30:15"},{"name":"Bo","age":null,"score":-2,"member":false,"joined":null,"seen":null},{"name":"Cy","age":7,"score":100000000000000000000,"member":null,"joined":"1999-12-31","seen":"1900-03-01T00:00:00"}],"Offset":[{"code":"x-1","qty":3,"E":null},{"code":"x-2","qty":null,"E":"extra"}],"Blank":[]}"#
        );
        let offset = read(
            bytes,
            &Properties::new()
                .with("tableOffset", "C3")
                .with("ignoreEmptyLine", false),
        )
        .unwrap();
        assert_eq!(
            json(&rows(&offset, "Offset")[1]),
            r#"{"code":"x-2","qty":null,"E":"extra"}"#
        );
        // From C3 on, row 4 is empty.
        let people = rows(&offset, "People");
        assert_eq!(people.len(), 2);
        assert!(people.iter().all(|row| {
            row.as_object()
                .unwrap()
                .keys()
                .all(|key| key.name.as_ref() != "A")
        }));
        let all = read(bytes, &Properties::new().with("ignoreEmptyLine", false)).unwrap();
        assert_eq!(rows(&all, "People").len(), 4);
    }

    #[test]
    fn detects_zip_bombs() {
        let zeros = vec![b'0'; 4 * 1024 * 1024];
        let text = String::from_utf8(zeros).unwrap();
        let bytes = zip_files(
            &[("xl/worksheets/sheet1.xml".to_owned(), text)],
            &Default::default(),
        )
        .unwrap();
        let error = read(&bytes, &Properties::new()).unwrap_err();
        assert!(error.message.contains("zip bomb"), "{error}");
        let error = read(&bytes, &Properties::new().with("zipBombCheck", false)).unwrap_err();
        assert!(!error.message.contains("zip bomb"), "{error}");
    }

    #[test]
    fn rejects_bad_input() {
        assert!(read(b"not a zip", &Properties::new()).is_err());
        let nested = crate::json::read(br#"[{"a": [1]}]"#, &Properties::new()).unwrap();
        assert!(write(&nested, &Properties::new()).is_err());
        let bad_name = crate::json::read(br#"{"a/b": []}"#, &Properties::new()).unwrap();
        assert!(write(&bad_name, &Properties::new()).is_err());
    }
}
