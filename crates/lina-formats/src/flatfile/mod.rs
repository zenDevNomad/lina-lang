//! Flat files (`application/flatfile`): fixed-width records and COBOL
//! copybook records, laid out by a schema that the `schemaPath` property
//! names.
//!
//! # Schemas
//!
//! A schema is a YAML document, or a COBOL copybook when the path ends in
//! `.cpy`, `.cbl`, `.cob` or `.copybook`. Each level-01 record in a
//! copybook defines a segment with the same name. A YAML schema
//! has a `form` (`FIXEDWIDTH`, `FLATFILE` or `COPYBOOK`) and either
//! `values`, the elements of a single record layout, or `segments`, several
//! layouts told apart by a tag at the start of each record:
//!
//! ```yaml
//! form: FIXEDWIDTH
//! tag: { length: 3 }
//! segments:
//!   - id: HDR
//!     tag: HDR
//!     values:
//!       - { name: batch, type: Integer, length: 5 }
//!   - id: ITM
//!     tag: ITM
//!     values:
//!       - { name: sku, length: 8 }
//!       - { name: price, type: Decimal, length: 7, format: { implicit: 2 } }
//! structures:
//!   - id: batch
//!     data:
//!       - { idRef: HDR }
//!       - { idRef: ITM, count: '>1', usage: O }
//! ```
//!
//! An element has a `name` (or is `filler`), a `type` (`String`, the
//! default, `Integer`, `Decimal`, `Boolean`, `Date`, `DateTime`,
//! `LocalDateTime`, `Time`, `LocalTime`, `Zoned`, `Packed`, `Binary` or
//! `Bytes`), a `length`, and optionally `count` (repetitions, read as an
//! array), `dependsOn` (an earlier numeric value holding the actual count),
//! `usage: M` (required), `default`, `values` (making it a group of
//! nested elements) and `format`: `justification` (`LEFT`, `RIGHT`,
//! `NONE`), `fill` (`SPACE`, `ZEROES`, `NONE` or one character), `sign`
//! (`UNSIGNED`, `NEGATIVE_ONLY`, `ALWAYS`, `LEADING`, `TRAILING`,
//! `OVERPUNCH`), `implicit` (implied decimal places), `pattern` (for dates
//! and times), `trueValue`/`falseValue` (for booleans, default `Y`/`N`) and
//! `signed` (for `Binary` and `Packed`).
//!
//! # Reading
//!
//! One layout (schema `values`, a single segment, or `segmentIdent`) reads
//! as an array of record objects. Several segments read as an array of
//! one-entry objects, keyed by segment id. A structure (`structureIdent`,
//! or the only one) reads as an object of its items. Missing values (see
//! `missingValues`) are left out of the records.
//!
//! # Writing
//!
//! The writer takes the same shapes and writes one record per line,
//! terminated by `recordTerminator`.

mod codec;
mod copybook;
mod ebcdic;
mod reader;
mod schema;
mod writer;

use std::io::Read;

use lina_value::Value;

use crate::error::Result;
use crate::props::{Properties, PropertySpec};
use crate::streaming::Records;

const MISSING_VALUES: &[&str] = &["none", "spaces", "zeroes", "nulls"];
const RECORD_PARSING: &[&str] = &["strict", "lenient", "noTerminator", "singleRecord"];
const RECORD_TERMINATORS: &[&str] = &["lf", "cr", "crlf", "none"];

pub(crate) const READER_PROPERTIES: &[PropertySpec] = &[
    PropertySpec::string("schemaPath"),
    PropertySpec::string("structureIdent"),
    PropertySpec::string("segmentIdent"),
    PropertySpec::string("encoding"),
    PropertySpec::choice("missingValues", MISSING_VALUES),
    PropertySpec::choice("recordParsing", RECORD_PARSING),
    PropertySpec::boolean("truncateDependingOn"),
    PropertySpec::boolean("checkRequired"),
    PropertySpec::boolean("keepEmptyStrings"),
    PropertySpec::boolean("streaming"),
];

pub(crate) const WRITER_PROPERTIES: &[PropertySpec] = &[
    PropertySpec::string("schemaPath"),
    PropertySpec::string("structureIdent"),
    PropertySpec::string("segmentIdent"),
    PropertySpec::string("encoding"),
    PropertySpec::choice("missingValues", MISSING_VALUES),
    PropertySpec::choice("recordTerminator", RECORD_TERMINATORS),
    PropertySpec::boolean("trimValues"),
    PropertySpec::boolean("truncateDependingOn"),
    PropertySpec::boolean("checkRequired"),
];

/// What a field holding nothing looks like.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Missing {
    /// Nothing is missing; every field is read.
    None,
    Spaces,
    Zeroes,
    /// NUL characters (bytes 0).
    Nulls,
}

impl Missing {
    fn from_props(props: &Properties, form: schema::Form) -> Result<Missing> {
        Ok(match props.choice("missingValues", MISSING_VALUES)? {
            Some("none") => Missing::None,
            Some("spaces") => Missing::Spaces,
            Some("zeroes") => Missing::Zeroes,
            Some("nulls") => Missing::Nulls,
            _ if form == schema::Form::Copybook => Missing::Nulls,
            _ => Missing::Spaces,
        })
    }

    /// The character that fills a missing field, if any.
    pub(crate) fn char(self) -> Option<char> {
        match self {
            Missing::None => None,
            Missing::Spaces => Some(' '),
            Missing::Zeroes => Some('0'),
            Missing::Nulls => Some('\0'),
        }
    }
}

/// The schema, codec and options of a read or write.
pub(crate) struct Setup {
    pub schema: schema::Schema,
    pub codec: codec::Codec,
    pub missing: Missing,
    pub truncate_depending_on: bool,
    /// `checkRequired`: a required field without a value is an error.
    pub check_required: bool,
    /// The layout chosen by `segmentIdent`.
    pub segment: Option<usize>,
    /// The structure chosen by `structureIdent` (or the only one).
    pub structure: Option<usize>,
}

impl Setup {
    fn new(props: &Properties) -> Result<Setup> {
        let schema = schema::load(props)?;
        let codec = codec::Codec::new(props.string("encoding")?, schema.has_binary())?;
        let missing = Missing::from_props(props, schema.form)?;
        let segment = match props.string("segmentIdent")? {
            Some(id) => Some(schema.segment_index(id).ok_or_else(|| {
                crate::FormatError::new(format!("the schema has no segment `{id}`"))
            })?),
            None => None,
        };
        let structure = match props.string("structureIdent")? {
            Some(id) => Some(
                schema
                    .structures
                    .iter()
                    .position(|structure| structure.id == id)
                    .ok_or_else(|| {
                        crate::FormatError::new(format!("the schema has no structure `{id}`"))
                    })?,
            ),
            None if segment.is_none() && schema.structures.len() == 1 => Some(0),
            None => None,
        };
        if segment.is_none()
            && structure.is_none()
            && schema.segments.len() > 1
            && schema.tag_length == 0
        {
            return Err(crate::FormatError::new(
                "the schema has several record layouts and no tag; choose one with `segmentIdent`",
            ));
        }
        Ok(Setup {
            schema,
            codec,
            missing,
            truncate_depending_on: props.bool_or("truncateDependingOn", false)?,
            check_required: props.bool_or("checkRequired", false)?,
            segment,
            structure,
        })
    }

    /// The only layout records use, when there is one.
    pub(crate) fn single_segment(&self) -> Option<usize> {
        match self.segment {
            Some(index) => Some(index),
            None if self.structure.is_none() && self.schema.segments.len() == 1 => Some(0),
            None => None,
        }
    }
}

pub(crate) fn read(bytes: &[u8], props: &Properties) -> Result<Value> {
    let setup = Setup::new(props)?;
    reader::read(bytes, &setup, props)
}

pub(crate) fn write(value: &Value, props: &Properties) -> Result<Vec<u8>> {
    let setup = Setup::new(props)?;
    writer::write(value, &setup, props)
}

/// The records of a flat file one at a time. A structure cannot be read
/// record by record.
pub(crate) fn records<'a>(reader: Box<dyn Read + 'a>, props: &Properties) -> Result<Records<'a>> {
    let setup = Setup::new(props)?;
    reader::records(reader, setup, props)
}

#[cfg(test)]
mod tests;
