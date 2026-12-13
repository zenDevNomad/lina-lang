//! Character classes of XML 1.0.

/// The namespace URI bound to the `xml` prefix.
pub(crate) const XML_NS: &str = "http://www.w3.org/XML/1998/namespace";
/// The namespace URI bound to the `xmlns` prefix, which no prefix can be
/// bound to.
pub(crate) const XMLNS_NS: &str = "http://www.w3.org/2000/xmlns/";
/// The XML Schema instance namespace (`xsi:nil`, `xsi:type`).
pub(crate) const XSI_NS: &str = "http://www.w3.org/2001/XMLSchema-instance";
/// The XML Schema namespace (`xsd:base64Binary`).
pub(crate) const XSD_NS: &str = "http://www.w3.org/2001/XMLSchema";

/// True for the four characters XML calls white space.
#[inline]
pub(crate) fn is_space(ch: char) -> bool {
    matches!(ch, ' ' | '\t' | '\n' | '\r')
}

/// True when `text` holds only white space (or nothing). Every
/// character up to U+0020 counts; outside XML 1.1 character
/// references only space, tab, newline and carriage return can occur.
pub(crate) fn is_blank(text: &str) -> bool {
    text.bytes().all(|byte| byte <= b' ')
}

/// True when `text` holds only the four XML white space characters.
pub(crate) fn is_xml_whitespace(text: &str) -> bool {
    text.bytes()
        .all(|byte| matches!(byte, b' ' | b'\t' | b'\n' | b'\r'))
}

/// True for characters XML 1.0 allows in a document.
#[inline]
pub(crate) fn is_xml_char(ch: char) -> bool {
    matches!(ch, '\t' | '\n' | '\r' | '\u{20}'..='\u{D7FF}' | '\u{E000}'..='\u{FFFD}' | '\u{10000}'..)
}

pub(crate) fn is_name_start(ch: char) -> bool {
    matches!(ch,
        ':' | 'A'..='Z' | '_' | 'a'..='z'
        | '\u{C0}'..='\u{D6}' | '\u{D8}'..='\u{F6}' | '\u{F8}'..='\u{2FF}'
        | '\u{370}'..='\u{37D}' | '\u{37F}'..='\u{1FFF}' | '\u{200C}'..='\u{200D}'
        | '\u{2070}'..='\u{218F}' | '\u{2C00}'..='\u{2FEF}' | '\u{3001}'..='\u{D7FF}'
        | '\u{F900}'..='\u{FDCF}' | '\u{FDF0}'..='\u{FFFD}' | '\u{10000}'..='\u{EFFFF}')
}

pub(crate) fn is_name_char(ch: char) -> bool {
    is_name_start(ch)
        || matches!(ch, '-' | '.' | '0'..='9' | '\u{B7}' | '\u{300}'..='\u{36F}' | '\u{203F}'..='\u{2040}')
}

/// True when `name` matches XML's `Name` production.
pub(crate) fn is_name(name: &str) -> bool {
    let mut chars = name.chars();
    match chars.next() {
        Some(first) if is_name_start(first) => chars.all(is_name_char),
        _ => false,
    }
}

/// True for a name without colons (an `NCName`).
pub(crate) fn is_ncname(name: &str) -> bool {
    !name.contains(':') && is_name(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_names_and_chars() {
        assert!(is_name("a.b-c_d"));
        assert!(is_name("p:a"));
        assert!(!is_name("1a"));
        assert!(!is_name(""));
        assert!(!is_name("a b"));
        assert!(is_ncname("abc"));
        assert!(!is_ncname("p:a"));
        assert!(is_xml_char('\u{85}'));
        assert!(!is_xml_char('\u{1}'));
        assert!(!is_xml_char('\u{FFFE}'));
        assert!(is_blank(" \t\r\n"));
        assert!(!is_blank("\u{a0}"));
    }
}
