//! The document type declaration.
//!
//! The declaration is always checked for well-formedness, its internal
//! subset in full (the grammar of every declaration, names, public ID
//! characters and the rules for parameter entities), and reported as the
//! `docType` metadata of the document (`rootName`, `publicId`, `systemId`
//! and `internalSubset`, the raw text between the brackets when it is not
//! blank). Only with the reader property `supportDtd=true` are the
//! declarations of the internal subset applied:
//!
//! - internal general entities (`<!ENTITY e "...">`), which may contain
//!   markup; the first declaration of a name wins;
//! - internal parameter entities that hold complete declarations (`%p;`
//!   between declarations); a parameter entity reference inside an entity
//!   value is an error;
//! - attribute defaults and `#FIXED` values from `<!ATTLIST ...>`, appended
//!   after the attributes the element has, and the white space
//!   normalization of attributes whose type is not `CDATA`.
//!
//! External entities and external DTD subsets are never fetched: an
//! external DTD with `supportDtd=true` and any reference to an external or
//! unparsed entity are errors.

use std::collections::HashMap;
use std::sync::Arc;

use super::chars::{is_name, is_name_char, is_name_start, is_space, is_xml_char};

/// An error message and the byte offset it refers to.
pub(crate) type DtdError = (String, usize);
type PResult<T> = std::result::Result<T, DtdError>;

/// What the `<!DOCTYPE ...>` declaration says.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct DocType {
    pub root_name: String,
    pub public_id: Option<String>,
    pub system_id: Option<String>,
    pub internal_subset: Option<String>,
}

#[derive(Clone, Debug)]
pub(crate) enum Entity {
    /// The replacement text, with character references already expanded.
    Internal(Arc<String>),
    External,
    Unparsed,
}

#[derive(Clone, Debug)]
pub(crate) struct AttDef {
    pub name: String,
    /// True for every type but `CDATA`: values are trimmed and runs of
    /// spaces collapse to one.
    pub tokenized: bool,
    pub default: Option<String>,
}

/// The declarations of the internal subset that change how the document
/// reads.
#[derive(Clone, Debug, Default)]
pub(crate) struct Dtd {
    pub entities: HashMap<String, Entity>,
    pub attlists: HashMap<String, Vec<AttDef>>,
    /// The general entities an internal subset declares when the DTD is
    /// not applied (`supportDtd=false`), for clearer messages.
    pub ignored: std::collections::HashSet<String>,
}

/// The error for more entity expansions than `maxEntityCount` allows.
pub(crate) fn expansion_limit(limit: i64) -> String {
    format!(
        "the document expands more than {}, the limit set by `maxEntityCount`",
        crate::error::counted(i128::from(limit), "entity reference")
    )
}

/// What the entity expansions of a document may add: at most `maxEntityCount`
/// expansions, nested ones and parameter entities included, and at most
/// `maxEntitySize` bytes of replacement text in all (unlimited when
/// negative). The size bound keeps reading linear: a few thousand
/// references to one large entity would otherwise expand to gigabytes.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Expansions {
    count: i64,
    size: i64,
    max_count: i64,
    max_size: i64,
}

impl Expansions {
    pub(crate) fn new(max_count: i64, max_size: i64) -> Expansions {
        Expansions {
            count: 0,
            size: 0,
            max_count,
            max_size,
        }
    }

    /// Counts one expansion of `replacement`.
    pub(crate) fn add(&mut self, replacement: &str) -> Result<(), String> {
        self.count = self.count.saturating_add(1);
        if self.max_count >= 0 && self.count > self.max_count {
            return Err(expansion_limit(self.max_count));
        }
        let len = i64::try_from(replacement.len()).unwrap_or(i64::MAX);
        self.size = self.size.saturating_add(len);
        if self.max_size >= 0 && self.size > self.max_size {
            return Err(format!(
                "the document's entity expansions add more than {}, the limit set by `maxEntitySize`",
                crate::error::counted(i128::from(self.max_size), "byte")
            ));
        }
        Ok(())
    }
}

/// The message for a reference to `name` when no entity of that name is
/// declared, or one is declared in a DTD that is not applied.
pub(crate) fn undeclared(dtd: &Dtd, name: &str) -> String {
    if dtd.ignored.contains(name) {
        format!(
            "the entity `&{name};` is declared in the DTD, but the DTD is not applied: set `supportDtd=true` to use it"
        )
    } else {
        format!("the entity `&{name};` is not declared")
    }
}

/// The deepest nesting of entity references.
pub(crate) const MAX_ENTITY_DEPTH: usize = 500;

/// Trims and collapses spaces, as for attributes of tokenized types.
pub(crate) fn normalize_tokens(value: &str) -> String {
    value
        .split(' ')
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

struct Cursor<'a> {
    text: &'a str,
    pos: usize,
    /// Added to positions for error offsets.
    base: usize,
    /// Inside the internal subset, where a parameter entity reference
    /// cannot appear within a declaration.
    in_subset: bool,
    /// Inside the replacement text of a parameter entity, whose carriage
    /// returns come from character references and are not line ends.
    nested: bool,
}

impl<'a> Cursor<'a> {
    fn rest(&self) -> &'a str {
        self.text.get(self.pos..).unwrap_or_default()
    }

    fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    fn starts_with(&self, prefix: &str) -> bool {
        self.rest().starts_with(prefix)
    }

    fn bump_str(&mut self, prefix: &str) -> bool {
        if self.starts_with(prefix) {
            self.pos += prefix.len();
            true
        } else {
            false
        }
    }

    fn bump(&mut self) -> Option<char> {
        let ch = self.peek()?;
        self.pos += ch.len_utf8();
        Some(ch)
    }

    fn error(&self, message: impl Into<String>) -> DtdError {
        (message.into(), self.base + self.pos)
    }

    /// ``unexpected character `x` …`` for the character at hand, followed
    /// by `context` (` in …, expected …`).
    fn unexpected(&self, context: &str) -> DtdError {
        if self.in_subset && self.peek() == Some('%') {
            return self.error(
                "a parameter entity reference cannot appear inside a declaration in the internal DTD subset",
            );
        }
        self.error(format!(
            "{}{context}",
            crate::error::unexpected(self.peek())
        ))
    }

    fn skip_space(&mut self) -> bool {
        let start = self.pos;
        while self.peek().is_some_and(is_space) {
            self.pos += 1;
        }
        self.pos > start
    }

    fn require_space(&mut self, context: &str) -> PResult<()> {
        if self.skip_space() {
            Ok(())
        } else {
            Err(self.unexpected(context))
        }
    }

    fn name(&mut self) -> PResult<&'a str> {
        let rest = self.rest();
        let mut end = 0;
        for (index, ch) in rest.char_indices() {
            let ok = if index == 0 {
                is_name_start(ch)
            } else {
                is_name_char(ch)
            };
            if !ok {
                break;
            }
            end = index + ch.len_utf8();
        }
        if end == 0 {
            return Err(self.unexpected(", expected a name"));
        }
        self.pos += end;
        Ok(rest.get(..end).unwrap_or_default())
    }

    /// A name without colons (Namespaces in XML 1.0 §7), for entities,
    /// notations and processing instruction targets: `what` names it in
    /// the error.
    fn ncname(&mut self, what: &str) -> PResult<&'a str> {
        let start = self.pos;
        let name = self.name()?;
        if name.contains(':') {
            return Err((
                format!("the {what} `{name}` cannot contain a colon"),
                self.base + start,
            ));
        }
        Ok(name)
    }

    /// A quoted public identifier, whose characters `PubidChar` limits.
    fn pubid_literal(&mut self, context: &str) -> PResult<&'a str> {
        let value = self.literal(context)?;
        if let Some(bad) = value.chars().find(|ch| !is_pubid_char(*ch)) {
            return Err(self.error(format!(
                "the character `{}` is not allowed in a public identifier",
                bad.escape_debug()
            )));
        }
        Ok(value)
    }

    /// Checks that `text[start..end]` holds only XML characters.
    fn check_chars(&self, start: usize, end: usize, what: &str) -> PResult<()> {
        let value = self.text.get(start..end).unwrap_or_default();
        if let Some(bad) = value.chars().find(|ch| !is_xml_char(*ch)) {
            return Err(self.error(format!(
                "the character U+{:04X} is not allowed in {what}",
                u32::from(bad)
            )));
        }
        Ok(())
    }

    /// A quoted literal without any reference processing.
    fn literal(&mut self, context: &str) -> PResult<&'a str> {
        let quote = match self.peek() {
            Some(quote @ ('"' | '\'')) => quote,
            _ => return Err(self.unexpected(context)),
        };
        self.pos += 1;
        let rest = self.rest();
        let Some(end) = rest.find(quote) else {
            return Err(self.error("unexpected end of the input inside a quoted literal"));
        };
        self.pos += end + 1;
        let value = rest.get(..end).unwrap_or_default();
        if let Some(bad) = value.chars().find(|ch| !is_xml_char(*ch)) {
            return Err(self.error(format!(
                "the character U+{:04X} is not allowed in a literal",
                u32::from(bad)
            )));
        }
        Ok(value)
    }

    fn skip_comment(&mut self) -> PResult<()> {
        self.pos += 4;
        let rest = self.rest();
        let Some(end) = rest.find("--") else {
            return Err(self.error("unexpected end of the input inside a comment"));
        };
        if !rest.get(end + 2..).unwrap_or_default().starts_with('>') {
            return Err(self.error("`--` is not allowed inside a comment"));
        }
        self.check_chars(self.pos, self.pos + end, "a comment")?;
        self.pos += end + 3;
        Ok(())
    }

    fn skip_pi(&mut self) -> PResult<()> {
        self.pos += 2;
        let target = self.ncname("processing instruction target")?;
        if target.eq_ignore_ascii_case("xml") {
            return Err(self.error(format!(
                "`{target}` is reserved and cannot be a processing instruction target"
            )));
        }
        if !self.starts_with("?>") && !self.skip_space() {
            return Err(self.error(format!(
                "{} after the processing instruction target, expected a space or `?>`",
                crate::error::unexpected(self.peek())
            )));
        }
        let rest = self.rest();
        let Some(end) = rest.find("?>") else {
            return Err(self.error("unexpected end of the input inside a processing instruction"));
        };
        self.check_chars(self.pos, self.pos + end, "a processing instruction")?;
        self.pos += end + 2;
        Ok(())
    }

    /// Skips a markup declaration up to its closing `>`, stepping over
    /// quoted literals.
    fn skip_declaration(&mut self) -> PResult<()> {
        loop {
            match self.bump() {
                None => return Err(self.error("unexpected end of the input inside a declaration")),
                Some('>') => return Ok(()),
                Some(quote @ ('"' | '\'')) => {
                    let rest = self.rest();
                    let Some(end) = rest.find(quote) else {
                        return Err(
                            self.error("unexpected end of the input inside a quoted literal")
                        );
                    };
                    self.pos += end + 1;
                }
                Some(_) => {}
            }
        }
    }
}

/// Parses `<!DOCTYPE ...>` at byte `pos` of `text` (which points at `<`).
/// Returns the declaration, the applicable declarations and the position
/// after the closing `>`. Entity expansions in the internal subset count
/// against `expansions`.
pub(crate) fn parse_doctype(
    text: &str,
    pos: usize,
    support_dtd: bool,
    expansions: &mut Expansions,
) -> PResult<(DocType, Dtd, usize)> {
    let mut cursor = Cursor {
        text,
        pos,
        base: 0,
        in_subset: false,
        nested: false,
    };
    cursor.pos += "<!DOCTYPE".len();
    cursor.require_space(" in the DOCTYPE declaration, expected a space")?;
    let mut doctype = DocType {
        root_name: cursor.name()?.to_owned(),
        ..DocType::default()
    };
    let spaced = cursor.skip_space();
    if spaced && cursor.bump_str("SYSTEM") {
        cursor.require_space(" in the DOCTYPE declaration, expected a space")?;
        doctype.system_id = Some(
            cursor
                .literal(" in the DOCTYPE declaration, expected a system identifier")?
                .to_owned(),
        );
    } else if spaced && cursor.bump_str("PUBLIC") {
        cursor.require_space(" in the DOCTYPE declaration, expected a space")?;
        doctype.public_id = Some(
            cursor
                .pubid_literal(" in the DOCTYPE declaration, expected a public identifier")?
                .to_owned(),
        );
        cursor.require_space(
            " in the DOCTYPE declaration, expected a space between public and system identifiers",
        )?;
        doctype.system_id = Some(
            cursor
                .literal(" in the DOCTYPE declaration, expected a system identifier")?
                .to_owned(),
        );
    }
    cursor.skip_space();
    let mut subset = None;
    if cursor.peek() == Some('[') {
        cursor.pos += 1;
        let start = cursor.pos;
        scan_subset(&mut cursor)?;
        let raw = text.get(start..cursor.pos).unwrap_or_default();
        subset = Some((raw, start));
        cursor.pos += 1;
        cursor.skip_space();
    }
    if !cursor.bump_str(">") {
        return Err(cursor.unexpected(" in the DOCTYPE declaration, expected `>`"));
    }
    if support_dtd && doctype.system_id.is_some() {
        return Err((
            "external DTD subsets are not loaded: remove the system identifier or set `supportDtd` to `false`"
                .to_owned(),
            pos,
        ));
    }
    let mut dtd = Dtd::default();
    if let Some((raw, start)) = subset {
        let mut parser = DeclarationParser {
            dtd: &mut dtd,
            params: HashMap::new(),
            apply: support_dtd,
            external: doctype.system_id.is_some(),
            expansions,
        };
        parser.run(raw, start)?;
    }
    if !support_dtd {
        dtd = Dtd {
            ignored: dtd.entities.into_keys().collect(),
            ..Dtd::default()
        };
    }
    if let Some((raw, _)) = subset
        && !super::chars::is_blank(raw)
    {
        doctype.internal_subset = Some(raw.replace("\r\n", "\n").replace('\r', "\n"));
    }
    Ok((doctype, dtd, cursor.pos))
}

/// Finds the `]` that ends the internal subset, checking its outline:
/// declarations, comments, processing instructions and parameter entity
/// references separated by white space.
fn scan_subset(cursor: &mut Cursor<'_>) -> PResult<()> {
    loop {
        cursor.skip_space();
        match cursor.peek() {
            None => {
                return Err(
                    cursor.error("unexpected end of the input inside the internal DTD subset")
                );
            }
            Some(']') => return Ok(()),
            Some('%') => {
                cursor.pos += 1;
                cursor.name()?;
                if !cursor.bump_str(";") {
                    return Err(cursor.unexpected(" in a parameter entity reference, expected `;`"));
                }
            }
            Some('<') if cursor.starts_with("<!--") => cursor.skip_comment()?,
            Some('<') if cursor.starts_with("<?") => cursor.skip_pi()?,
            Some('<')
                if cursor.starts_with("<!")
                    && cursor
                        .rest()
                        .get(2..)
                        .and_then(|rest| rest.chars().next())
                        .is_some_and(|ch| ch.is_ascii_uppercase()) =>
            {
                cursor.pos += 2;
                cursor.skip_declaration()?;
            }
            Some('<') => {
                cursor.pos += 1;
                if cursor.peek() == Some('!') {
                    cursor.pos += 1;
                }
                return Err(
                    cursor.unexpected(" in the internal DTD subset, expected a declaration or `]`")
                );
            }
            Some(_) => {
                return Err(
                    cursor.unexpected(" in the internal DTD subset, expected a declaration or `]`")
                );
            }
        }
    }
}

/// Checks the declarations of an internal subset and records what they
/// declare.
struct DeclarationParser<'d> {
    dtd: &'d mut Dtd,
    /// Parameter entities: the replacement text of internal ones, `None`
    /// for external ones.
    params: HashMap<String, Option<Arc<String>>>,
    /// The DTD is applied (`supportDtd=true`).
    apply: bool,
    /// The DTD has parts that are not read (an external subset or external
    /// parameter entity), which may declare the parameter entities the
    /// internal subset references. Only when the DTD is not applied.
    external: bool,
    expansions: &'d mut Expansions,
}

impl DeclarationParser<'_> {
    /// Checks and records the declarations in `subset`, expanding internal
    /// parameter entities between declarations.
    fn run(&mut self, subset: &str, start: usize) -> PResult<()> {
        // Each frame is a text, a position in it and the parameter entity
        // it expands (none for the subset itself).
        let main: Arc<String> = Arc::new(subset.to_owned());
        let mut frames: Vec<(Arc<String>, usize, Option<String>)> = vec![(main, 0, None)];
        while let Some((text, pos, _)) = frames.last() {
            let text = text.clone();
            // Errors inside parameter entities point into the subset text
            // only approximately.
            let mut cursor = Cursor {
                text: &text,
                pos: *pos,
                base: start,
                in_subset: true,
                nested: frames.len() > 1,
            };
            cursor.skip_space();
            if cursor.peek().is_none() {
                frames.pop();
                continue;
            }
            let mut push = None;
            if cursor.peek() == Some('%') {
                cursor.pos += 1;
                let name = cursor.name()?.to_owned();
                if !cursor.bump_str(";") {
                    return Err(cursor.unexpected(" in a parameter entity reference, expected `;`"));
                }
                match self.params.get(&name) {
                    Some(Some(replacement)) => {
                        if frames
                            .iter()
                            .any(|(_, _, entity)| entity.as_deref() == Some(&name))
                        {
                            return Err(cursor.error(format!(
                                "the parameter entity `%{name};` refers to itself"
                            )));
                        }
                        if frames.len() > MAX_ENTITY_DEPTH {
                            return Err(cursor.error(format!(
                                "entities are nested more than {MAX_ENTITY_DEPTH} levels deep"
                            )));
                        }
                        self.expansions
                            .add(replacement)
                            .map_err(|message| cursor.error(message))?;
                        push = Some((replacement.clone(), name));
                    }
                    Some(None) if self.apply => {
                        return Err(cursor.error(format!(
                            "the parameter entity `%{name};` is external, and external entities are not supported"
                        )));
                    }
                    Some(None) => self.external = true,
                    None if !self.apply && self.external => {}
                    None => {
                        return Err(cursor
                            .error(format!("the parameter entity `%{name};` is not declared")));
                    }
                }
            } else {
                self.declaration(&mut cursor)?;
            }
            if let Some(frame) = frames.last_mut() {
                frame.1 = cursor.pos;
            }
            if let Some((replacement, name)) = push {
                frames.push((replacement, 0, Some(name)));
            }
        }
        Ok(())
    }

    fn declaration(&mut self, cursor: &mut Cursor<'_>) -> PResult<()> {
        if cursor.starts_with("<!--") {
            cursor.skip_comment()
        } else if cursor.starts_with("<?") {
            cursor.skip_pi()
        } else if cursor.bump_str("<!ENTITY") {
            self.entity(cursor)
        } else if cursor.bump_str("<!ATTLIST") {
            self.attlist(cursor)
        } else if cursor.bump_str("<!ELEMENT") {
            element(cursor)
        } else if cursor.bump_str("<!NOTATION") {
            notation(cursor)
        } else {
            Err(cursor.unexpected(" in the internal DTD subset, expected a declaration or `]`"))
        }
    }

    fn entity(&mut self, cursor: &mut Cursor<'_>) -> PResult<()> {
        cursor.require_space(" in the ENTITY declaration, expected a space")?;
        let parameter = cursor.bump_str("%");
        if parameter {
            cursor.require_space(" in the ENTITY declaration, expected a space")?;
        }
        let name = cursor.ncname("entity name")?.to_owned();
        cursor.require_space(" in the ENTITY declaration, expected a space")?;
        let entity = match cursor.peek() {
            Some('"' | '\'') => Entity::Internal(Arc::new(entity_value(cursor)?)),
            _ => {
                external_id(
                    cursor,
                    "ENTITY",
                    " in the ENTITY declaration, expected a quoted value, `SYSTEM` or `PUBLIC`",
                    false,
                )?;
                let spaced = cursor.skip_space();
                if spaced && cursor.bump_str("NDATA") {
                    if parameter {
                        return Err(cursor.error("a parameter entity cannot be unparsed (`NDATA`)"));
                    }
                    cursor.require_space(" in the ENTITY declaration, expected a space")?;
                    cursor.ncname("notation name")?;
                    Entity::Unparsed
                } else {
                    Entity::External
                }
            }
        };
        cursor.skip_space();
        if !cursor.bump_str(">") {
            return Err(cursor.unexpected(" after the ENTITY declaration, expected `>`"));
        }
        if parameter {
            let text = match entity {
                Entity::Internal(text) => Some(text),
                _ => None,
            };
            self.params.entry(name).or_insert(text);
        } else {
            self.dtd.entities.entry(name).or_insert(entity);
        }
        Ok(())
    }

    fn attlist(&mut self, cursor: &mut Cursor<'_>) -> PResult<()> {
        cursor.require_space(" in the ATTLIST declaration, expected a space")?;
        let element = cursor.name()?.to_owned();
        loop {
            let spaced = cursor.skip_space();
            if cursor.bump_str(">") {
                return Ok(());
            }
            if !spaced {
                return Err(cursor.unexpected(" in the ATTLIST declaration, expected a space"));
            }
            let name = cursor.name()?.to_owned();
            cursor.require_space(" in the ATTLIST declaration, expected a space")?;
            let tokenized = if cursor.peek() == Some('(') {
                enumeration(cursor, false)?;
                true
            } else {
                let keyword = cursor.name()?;
                match keyword {
                    "CDATA" => false,
                    "ID" | "IDREF" | "IDREFS" | "ENTITY" | "ENTITIES" | "NMTOKEN" | "NMTOKENS" => {
                        true
                    }
                    "NOTATION" => {
                        cursor.require_space(" in the ATTLIST declaration, expected a space")?;
                        if cursor.peek() != Some('(') {
                            return Err(
                                cursor.unexpected(" in the NOTATION attribute type, expected `(`")
                            );
                        }
                        enumeration(cursor, true)?;
                        true
                    }
                    other => {
                        return Err(cursor.error(format!(
                            "unknown attribute type `{other}` in the ATTLIST declaration"
                        )));
                    }
                }
            };
            cursor.require_space(" in the ATTLIST declaration, expected a space")?;
            let default = if cursor.bump_str("#REQUIRED") || cursor.bump_str("#IMPLIED") {
                None
            } else {
                if cursor.bump_str("#FIXED") {
                    cursor.require_space(" in the ATTLIST declaration, expected a space")?;
                }
                let value = self.attribute_default(cursor)?;
                Some(if tokenized {
                    normalize_tokens(&value)
                } else {
                    value
                })
            };
            let defs = self.dtd.attlists.entry(element.clone()).or_default();
            if !defs.iter().any(|def| def.name == name) {
                defs.push(AttDef {
                    name,
                    tokenized,
                    default,
                });
            }
        }
    }

    fn attribute_default(&mut self, cursor: &mut Cursor<'_>) -> PResult<String> {
        let quote = match cursor.peek() {
            Some(quote @ ('"' | '\'')) => quote,
            _ => {
                return Err(
                    cursor.unexpected(" in the ATTLIST declaration, expected a default value")
                );
            }
        };
        cursor.pos += 1;
        let mut out = String::new();
        loop {
            match cursor.bump() {
                None => {
                    return Err(
                        cursor.error("unexpected end of the input inside an attribute default")
                    );
                }
                Some(ch) if ch == quote => return Ok(out),
                Some('<') => {
                    return Err(cursor.error("unexpected character `<` inside an attribute value"));
                }
                Some('&') => {
                    if cursor.peek() == Some('#') {
                        let ch = char_reference(cursor)?;
                        out.push(ch);
                    } else {
                        let name = cursor.name()?.to_owned();
                        if !cursor.bump_str(";") {
                            return Err(cursor.unexpected(" in an entity reference, expected `;`"));
                        }
                        if let Some(ch) = predefined(&name) {
                            out.push(ch);
                        } else {
                            expand_in_attribute(self.dtd, &name, &mut out, self.expansions)
                                .map_err(|message| cursor.error(message))?;
                        }
                    }
                }
                Some('\r') => {
                    if !cursor.nested {
                        cursor.bump_str("\n");
                    }
                    out.push(' ');
                }
                Some('\t' | '\n') => out.push(' '),
                Some(ch) if !is_xml_char(ch) => {
                    return Err(cursor.error(format!(
                        "the character U+{:04X} is not allowed in an attribute value",
                        u32::from(ch)
                    )));
                }
                Some(ch) => out.push(ch),
            }
        }
    }
}

/// True for the characters a public identifier may hold (`PubidChar`).
fn is_pubid_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || " \r\n-'()+,./:=?;!*#@$_%".contains(ch)
}

/// `SYSTEM` and a system literal, or `PUBLIC` and a public and a system
/// literal. A notation (`public_only`) may leave out the system literal
/// after a public one.
fn external_id(
    cursor: &mut Cursor<'_>,
    declaration: &str,
    expected: &str,
    public_only: bool,
) -> PResult<()> {
    let space = format!(" in the {declaration} declaration, expected a space");
    let system = format!(" in the {declaration} declaration, expected a system identifier");
    if cursor.bump_str("SYSTEM") {
        cursor.require_space(&space)?;
        cursor.literal(&system)?;
    } else if cursor.bump_str("PUBLIC") {
        cursor.require_space(&space)?;
        cursor.pubid_literal(&format!(
            " in the {declaration} declaration, expected a public identifier"
        ))?;
        if public_only {
            let before = cursor.pos;
            if cursor.skip_space() && matches!(cursor.peek(), Some('"' | '\'')) {
                cursor.literal(&system)?;
            } else {
                cursor.pos = before;
            }
        } else {
            cursor.require_space(&space)?;
            cursor.literal(&system)?;
        }
    } else {
        return Err(cursor.unexpected(expected));
    }
    Ok(())
}

/// `<!NOTATION name ...>` after `<!NOTATION`.
fn notation(cursor: &mut Cursor<'_>) -> PResult<()> {
    cursor.require_space(" in the NOTATION declaration, expected a space")?;
    cursor.ncname("notation name")?;
    cursor.require_space(" in the NOTATION declaration, expected a space")?;
    external_id(
        cursor,
        "NOTATION",
        " in the NOTATION declaration, expected `SYSTEM` or `PUBLIC`",
        true,
    )?;
    cursor.skip_space();
    if !cursor.bump_str(">") {
        return Err(cursor.unexpected(" after the NOTATION declaration, expected `>`"));
    }
    Ok(())
}

/// `<!ELEMENT name contentspec>` after `<!ELEMENT`.
fn element(cursor: &mut Cursor<'_>) -> PResult<()> {
    cursor.require_space(" in the ELEMENT declaration, expected a space")?;
    cursor.name()?;
    cursor.require_space(" in the ELEMENT declaration, expected a space")?;
    if cursor.peek() == Some('(') {
        content_model(cursor)?;
    } else if !cursor.bump_str("EMPTY") && !cursor.bump_str("ANY") {
        return Err(
            cursor.unexpected(" in the ELEMENT declaration, expected `EMPTY`, `ANY` or `(`")
        );
    }
    cursor.skip_space();
    if !cursor.bump_str(">") {
        return Err(cursor.unexpected(" after the ELEMENT declaration, expected `>`"));
    }
    Ok(())
}

/// A mixed content model or a content model of child elements, from its
/// `(`. Nested groups are kept on a stack, not by recursion: each entry is
/// the separator of an open group, once known.
fn content_model(cursor: &mut Cursor<'_>) -> PResult<()> {
    cursor.pos += 1;
    cursor.skip_space();
    if cursor.bump_str("#PCDATA") {
        return mixed(cursor);
    }
    let mut groups: Vec<Option<char>> = vec![None];
    loop {
        cursor.skip_space();
        if cursor.bump_str("(") {
            groups.push(None);
            continue;
        }
        if !cursor.peek().is_some_and(is_name_start) {
            return Err(cursor.unexpected(" in a content model, expected a name or `(`"));
        }
        cursor.name()?;
        quantifier(cursor);
        loop {
            cursor.skip_space();
            match cursor.peek() {
                Some(separator @ (',' | '|')) => {
                    if let Some(group) = groups.last_mut() {
                        match *group {
                            None => *group = Some(separator),
                            Some(open) if open == separator => {}
                            Some(open) => {
                                return Err(cursor.error(format!(
                                    "`{separator}` and `{open}` cannot both separate the same group of a content model"
                                )));
                            }
                        }
                    }
                    cursor.pos += 1;
                    break;
                }
                Some(')') => {
                    cursor.pos += 1;
                    groups.pop();
                    quantifier(cursor);
                    if groups.is_empty() {
                        return Ok(());
                    }
                }
                _ => {
                    return Err(cursor.unexpected(" in a content model, expected `,`, `|` or `)`"));
                }
            }
        }
    }
}

/// The rest of a mixed content model after `#PCDATA`.
fn mixed(cursor: &mut Cursor<'_>) -> PResult<()> {
    let mut names = false;
    loop {
        cursor.skip_space();
        match cursor.peek() {
            Some('|') => {
                cursor.pos += 1;
                cursor.skip_space();
                cursor.name()?;
                names = true;
            }
            Some(')') => {
                cursor.pos += 1;
                if !cursor.bump_str("*") && names {
                    return Err(cursor.unexpected(
                        " after a mixed content model with element names, expected `*`",
                    ));
                }
                return Ok(());
            }
            _ => {
                return Err(cursor.unexpected(" in a mixed content model, expected `|` or `)`"));
            }
        }
    }
}

/// An optional `?`, `*` or `+` after a content particle.
fn quantifier(cursor: &mut Cursor<'_>) {
    if matches!(cursor.peek(), Some('?' | '*' | '+')) {
        cursor.pos += 1;
    }
}

/// The `(a | b)` of an enumerated attribute type: name tokens, or names
/// for a `NOTATION` type.
fn enumeration(cursor: &mut Cursor<'_>, names: bool) -> PResult<()> {
    cursor.pos += 1;
    loop {
        cursor.skip_space();
        if names {
            cursor.name()?;
        } else {
            let rest = cursor.rest();
            let end = rest
                .char_indices()
                .find(|(_, ch)| !is_name_char(*ch))
                .map_or(rest.len(), |(index, _)| index);
            if end == 0 {
                return Err(
                    cursor.unexpected(" in an enumerated attribute type, expected a name token")
                );
            }
            cursor.pos += end;
        }
        cursor.skip_space();
        match cursor.peek() {
            Some('|') => cursor.pos += 1,
            Some(')') => {
                cursor.pos += 1;
                return Ok(());
            }
            _ => {
                return Err(
                    cursor.unexpected(" in an enumerated attribute type, expected `|` or `)`")
                );
            }
        }
    }
}

/// An entity value: character references are expanded, general entity
/// references are kept for expansion at use, parameter entity references
/// are an error.
fn entity_value(cursor: &mut Cursor<'_>) -> PResult<String> {
    let quote = cursor.bump().unwrap_or('"');
    let mut out = String::new();
    loop {
        match cursor.bump() {
            None => {
                return Err(cursor.error("unexpected end of the input inside an entity value"));
            }
            Some(ch) if ch == quote => return Ok(out),
            Some('%') => {
                return Err(cursor.error(
                    "a parameter entity reference cannot appear inside a declaration in the internal DTD subset",
                ));
            }
            Some('&') => {
                if cursor.peek() == Some('#') {
                    out.push(char_reference(cursor)?);
                } else {
                    let name = cursor.name()?;
                    if !cursor.bump_str(";") {
                        return Err(cursor.unexpected(" in an entity reference, expected `;`"));
                    }
                    out.push('&');
                    out.push_str(name);
                    out.push(';');
                }
            }
            Some('\r') if !cursor.nested => {
                cursor.bump_str("\n");
                out.push('\n');
            }
            Some(ch) if !is_xml_char(ch) => {
                return Err(cursor.error(format!(
                    "the character U+{:04X} is not allowed in an entity value",
                    u32::from(ch)
                )));
            }
            Some(ch) => out.push(ch),
        }
    }
}

/// Parses a character reference after its `&` (the cursor is at `#`).
fn char_reference(cursor: &mut Cursor<'_>) -> PResult<char> {
    cursor.pos += 1;
    let hex = cursor.bump_str("x");
    let rest = cursor.rest();
    let end = rest.find(';').unwrap_or(rest.len());
    let digits = rest.get(..end).unwrap_or_default();
    let value = parse_char_reference(digits, hex).map_err(|message| cursor.error(message))?;
    cursor.pos += end + 1;
    Ok(value)
}

/// The character of a reference with `digits` (decimal, or hexadecimal
/// when `hex`).
pub(crate) fn parse_char_reference(digits: &str, hex: bool) -> Result<char, String> {
    let radix = if hex { 16 } else { 10 };
    if digits.is_empty() || !digits.chars().all(|ch| ch.is_digit(radix)) {
        return Err(format!(
            "`&#{}{digits};` is not a valid character reference",
            if hex { "x" } else { "" }
        ));
    }
    let code = u32::from_str_radix(digits, radix).unwrap_or(u32::MAX);
    if code == 0 {
        return Err(
            "the character reference refers to U+0000, which is not allowed in XML".to_owned(),
        );
    }
    if code > 0x10FFFF {
        return Err(format!(
            "the character reference `&#{}{digits};` is above U+10FFFF",
            if hex { "x" } else { "" }
        ));
    }
    match char::from_u32(code) {
        Some(ch) if is_xml_char(ch) => Ok(ch),
        _ => Err(format!(
            "the character reference refers to U+{code:04X}, which is not allowed in XML"
        )),
    }
}

/// The character of a predefined entity.
pub(crate) fn predefined(name: &str) -> Option<char> {
    Some(match name {
        "lt" => '<',
        "gt" => '>',
        "amp" => '&',
        "apos" => '\'',
        "quot" => '"',
        _ => return None,
    })
}

/// Appends the expansion of entity `name` inside an attribute value to
/// `out`: white space becomes spaces, markup is an error. Every expanded
/// entity, nested ones included, counts against `expansions`.
pub(crate) fn expand_in_attribute(
    dtd: &Dtd,
    name: &str,
    out: &mut String,
    expansions: &mut Expansions,
) -> Result<(), String> {
    let mut stack: Vec<(Arc<String>, usize, String)> = Vec::new();
    let push = |stack: &mut Vec<(Arc<String>, usize, String)>,
                name: &str,
                expansions: &mut Expansions| match dtd.entities.get(name) {
        None => Err(undeclared(dtd, name)),
        Some(Entity::External) => Err(format!(
            "the entity `&{name};` is external, and external entities are not supported"
        )),
        Some(Entity::Unparsed) => Err(format!(
            "the entity `&{name};` is unparsed and cannot be referenced in an attribute value"
        )),
        Some(Entity::Internal(text)) => {
            if stack.iter().any(|(_, _, open)| open == name) {
                return Err(format!("the entity `&{name};` refers to itself"));
            }
            if stack.len() >= MAX_ENTITY_DEPTH {
                return Err(format!(
                    "entities are nested more than {MAX_ENTITY_DEPTH} levels deep"
                ));
            }
            expansions.add(text)?;
            stack.push((text.clone(), 0, name.to_owned()));
            Ok(())
        }
    };
    push(&mut stack, name, expansions)?;
    while let Some((text, pos, _)) = stack.last_mut() {
        let text = text.clone();
        let rest = text.get(*pos..).unwrap_or_default();
        let Some(ch) = rest.chars().next() else {
            stack.pop();
            continue;
        };
        *pos += ch.len_utf8();
        match ch {
            '<' => return Err("unexpected character `<` inside an attribute value".to_owned()),
            '&' => {
                let after = rest.get(1..).unwrap_or_default();
                let end = after.find(';').ok_or_else(|| {
                    "unexpected end of an entity reference, expected `;`".to_owned()
                })?;
                let reference = after.get(..end).unwrap_or_default();
                *pos += end + 1;
                if let Some(digits) = reference.strip_prefix("#x") {
                    out.push(parse_char_reference(digits, true)?);
                } else if let Some(digits) = reference.strip_prefix('#') {
                    out.push(parse_char_reference(digits, false)?);
                } else if let Some(ch) = predefined(reference) {
                    out.push(ch);
                } else if is_name(reference) {
                    push(&mut stack, reference, expansions)?;
                } else {
                    return Err(format!("`&{reference};` is not a valid entity reference"));
                }
            }
            '\t' | '\n' | '\r' => out.push(' '),
            other => out.push(other),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str, support_dtd: bool) -> PResult<(DocType, Dtd, usize)> {
        parse_doctype(text, 0, support_dtd, &mut Expansions::new(i64::MAX, -1))
    }

    /// The error for `<!DOCTYPE d [subset]>` with and without applying the
    /// DTD, which must be the same.
    fn subset_error(subset: &str) -> String {
        let text = format!("<!DOCTYPE d [{subset}]>");
        let applied = parse(&text, true).map(|_| ()).unwrap_err().0;
        let ignored = parse(&text, false).map(|_| ()).unwrap_err().0;
        assert_eq!(applied, ignored, "{subset}");
        applied
    }

    fn accepts(subset: &str) {
        let text = format!("<!DOCTYPE d [{subset}]>");
        parse(&text, true).unwrap_or_else(|error| panic!("{subset}: {error:?}"));
        parse(&text, false).unwrap_or_else(|error| panic!("{subset}: {error:?}"));
    }

    #[test]
    fn reads_doctype_parts() {
        let text = r#"<!DOCTYPE a PUBLIC "p" "s" [ <!-- x --> ]><a/>"#;
        let (doctype, _, end) = parse(text, false).unwrap();
        assert_eq!(doctype.root_name, "a");
        assert_eq!(doctype.public_id.as_deref(), Some("p"));
        assert_eq!(doctype.system_id.as_deref(), Some("s"));
        assert_eq!(doctype.internal_subset.as_deref(), Some(" <!-- x --> "));
        assert_eq!(&text[end..], "<a/>");
        assert!(parse("<!DOCTYPE a [ junk ]>", false).is_err());
        assert!(parse("<!DOCTYPE a SYSTEM \"x\">", true).is_err());
    }

    #[test]
    fn applies_declarations() {
        let text = r#"<!DOCTYPE a [<!ENTITY e "x&f;"><!ENTITY e "y"><!ENTITY % p "<!ENTITY g 'pe'>"> %p; <!ATTLIST a x NMTOKENS "  p   q " y CDATA #IMPLIED>]>"#;
        let (_, dtd, _) = parse(text, true).unwrap();
        assert!(matches!(dtd.entities.get("e"), Some(Entity::Internal(text)) if &**text == "x&f;"));
        assert!(matches!(dtd.entities.get("g"), Some(Entity::Internal(text)) if &**text == "pe"));
        let defs = &dtd.attlists["a"];
        assert_eq!(defs[0].default.as_deref(), Some("p q"));
        assert!(defs[0].tokenized);
        assert_eq!(defs[1].default, None);
        assert!(parse(r#"<!DOCTYPE a [<!ENTITY e "%p;">]>"#, true).is_err());
        let (_, ignored, _) = parse(text, false).unwrap();
        assert!(ignored.entities.is_empty() && ignored.attlists.is_empty());
        assert!(ignored.ignored.contains("e") && ignored.ignored.contains("g"));
    }

    #[test]
    fn checks_element_declarations() {
        accepts("<!ELEMENT d EMPTY><!ELEMENT e ANY><!ELEMENT f ( a , (b|c)* , d? )+ >");
        accepts("<!ELEMENT d (#PCDATA)><!ELEMENT e (#PCDATA)*><!ELEMENT f ( #PCDATA | a | b )*>");
        accepts("<!ELEMENT d (((a)))><!ELEMENT e (a|b)>");
        for subset in [
            "<!ELEMENT d whatever>",
            "<!ELEMENT d empty>",
            "<!ELEMENT d>",
            "<!ELEMENT d(a)>",
            "<!ELEMENT d (a, b | c)>",
            "<!ELEMENT d ()>",
            "<!ELEMENT d (a,)>",
            "<!ELEMENT d (a b)>",
            "<!ELEMENT d (a) *>",
            "<!ELEMENT d ((a)>",
            "<!ELEMENT d (a|#PCDATA)>",
            "<!ELEMENT d (#PCDATA|a)>",
            "<!ELEMENT d (#PCDATA)+>",
            "<!ELEMENT d (#PCDATA|(a))*>",
            "<!ELEMENT d (#PCDATA) *>",
            "<!ELEMENT d ANY ANY>",
        ] {
            subset_error(subset);
        }
        assert!(subset_error("<!ELEMENT d (a, b | c)>").contains("cannot both separate"));
        let deep = format!(
            "<!ELEMENT d {}a{}>",
            "(".repeat(100_000),
            ")".repeat(100_000)
        );
        accepts(&deep);
    }

    #[test]
    fn checks_notation_declarations() {
        accepts(r#"<!NOTATION n SYSTEM "x"><!NOTATION o PUBLIC "p"><!NOTATION q PUBLIC "p" 's' >"#);
        for subset in [
            "<!NOTATION n>",
            r#"<!NOTATION n "x">"#,
            r#"<!NOTATION n SYSTEM>"#,
            r#"<!NOTATION n system "x">"#,
            r#"<!NOTATION n PUBLIC "p" "s" "t">"#,
            r#"<!NOTATION n PUBLIC "{" >"#,
            r#"<!NOTATION a:b SYSTEM "x">"#,
        ] {
            subset_error(subset);
        }
    }

    #[test]
    fn checks_public_ids() {
        assert!(parse(r#"<!DOCTYPE d PUBLIC "-//A b//EN 'x' (1);" "s">"#, false).is_ok());
        assert!(parse(r#"<!DOCTYPE d PUBLIC "[" "x">"#, false).is_err());
        assert!(parse("<!DOCTYPE d PUBLIC \"a\tb\" \"x\">", false).is_err());
        assert!(parse(r#"<!DOCTYPE d PUBLIC "é" "x">"#, false).is_err());
        let error = subset_error(r#"<!ENTITY e PUBLIC "~" "x">"#);
        assert!(error.contains("public identifier"), "{error}");
    }

    #[test]
    fn checks_processing_instructions() {
        accepts("<?a?><?a b?><?a\n?>");
        subset_error("<?a+?>");
        subset_error("<?a:b x?>");
        subset_error("<?xml x?>");
        subset_error("<?a \u{1}?>");
        subset_error("<!-- \u{1} -->");
    }

    #[test]
    fn refuses_parameter_entities_inside_declarations() {
        let message = "a parameter entity reference cannot appear inside a declaration";
        for subset in [
            r#"<!ENTITY % e "x"><!ELEMENT d (%e;)>"#,
            r#"<!ENTITY % e "cat SYSTEM"><!NOTATION %e; "x">"#,
            r#"<!ENTITY % e "CDATA"><!ATTLIST d a %e; #IMPLIED>"#,
            r#"<!ENTITY % e "x"><!ENTITY f "%e;">"#,
        ] {
            assert!(subset_error(subset).contains(message), "{subset}");
        }
        accepts(r#"<!ENTITY % e "<!ELEMENT d ANY>"> %e;"#);
    }

    #[test]
    fn checks_parameter_entity_references() {
        let undeclared = "<!DOCTYPE d [%p;]>";
        assert!(parse(undeclared, true).is_err());
        assert!(parse(undeclared, false).is_err());
        assert!(parse(r#"<!DOCTYPE d SYSTEM "s" [%p;]>"#, false).is_ok());
        let external = r#"<!DOCTYPE d [<!ENTITY % p SYSTEM "p.ent"> %p; %q;]>"#;
        assert!(parse(external, true).is_err());
        assert!(parse(external, false).is_ok());
        // The expansions of parameter entities count against the limit.
        let doubled =
            r#"<!DOCTYPE d [<!ENTITY % a "<!-- -->"><!ENTITY % b "&#37;a;&#37;a;"> %b;]>"#;
        let expansions = |count: i64| Expansions::new(count, -1);
        assert!(parse_doctype(doubled, 0, true, &mut expansions(3)).is_ok());
        assert!(parse_doctype(doubled, 0, true, &mut expansions(2)).is_err());
    }

    #[test]
    fn checks_notation_attribute_types() {
        accepts("<!ATTLIST d a NOTATION (n|o) #IMPLIED b (1|x.y) '1'>");
        subset_error("<!ATTLIST d a NOTATION (n|0b) #IMPLIED>");
        subset_error("<!ATTLIST d a NOTATION n) #IMPLIED>");
        subset_error("<!ATTLIST d a NOTATION(n) #IMPLIED>");
    }

    #[test]
    fn refuses_colons_in_entity_and_notation_names() {
        assert!(subset_error(r#"<!ENTITY a:b "x">"#).contains("cannot contain a colon"));
        subset_error(r#"<!ENTITY % a:b "x">"#);
        subset_error(r#"<!NOTATION n SYSTEM "x"><!ENTITY e SYSTEM "x" NDATA a:n>"#);
        accepts(r#"<!ELEMENT a:b ANY><!ATTLIST a:b x:y CDATA #IMPLIED>"#);
    }

    #[test]
    fn keeps_carriage_returns_from_references() {
        let text = "<!DOCTYPE d [<!ENTITY e \"x&#13;y\r\nz\"><!ENTITY % p \"<!ENTITY f 'a&#13;b'>\"> %p;]>";
        let (_, dtd, _) = parse(text, true).unwrap();
        assert!(
            matches!(dtd.entities.get("e"), Some(Entity::Internal(text)) if &**text == "x\ry\nz")
        );
        assert!(matches!(dtd.entities.get("f"), Some(Entity::Internal(text)) if &**text == "a\rb"));
    }
}
