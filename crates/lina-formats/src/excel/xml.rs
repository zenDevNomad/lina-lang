//! A small pull tokenizer for the XML parts of a workbook. It knows
//! elements, attributes, text, CDATA and the predefined and numeric entity
//! references; comments, processing instructions and document type
//! declarations are skipped, and no other entities are ever expanded.

use std::borrow::Cow;

/// One piece of XML.
#[derive(Debug, PartialEq)]
pub(crate) enum Token<'a> {
    /// A start tag: its local name (prefix removed), its attributes and
    /// whether it is empty (`<a/>`).
    Start {
        name: &'a str,
        attributes: Vec<(&'a str, Cow<'a, str>)>,
        empty: bool,
    },
    End {
        name: &'a str,
    },
    Text(Cow<'a, str>),
}

pub(crate) struct Tokens<'a> {
    text: &'a str,
    pos: usize,
}

fn local(name: &str) -> &str {
    name.rsplit_once(':').map_or(name, |(_, local)| local)
}

/// The text with entity references resolved; unknown references stay as
/// they are.
pub(crate) fn unescape(text: &str) -> Cow<'_, str> {
    if !text.contains('&') {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(index) = rest.find('&') {
        out.push_str(&rest[..index]);
        rest = &rest[index..];
        let Some(end) = rest.find(';').filter(|end| *end <= 12) else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let name = &rest[1..end];
        let resolved = match name {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => name
                .strip_prefix("#x")
                .or_else(|| name.strip_prefix("#X"))
                .map(|hex| u32::from_str_radix(hex, 16))
                .or_else(|| name.strip_prefix('#').map(str::parse::<u32>))
                .and_then(Result::ok)
                .and_then(char::from_u32),
        };
        match resolved {
            Some(ch) => {
                out.push(ch);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    Cow::Owned(out)
}

fn attributes(text: &str) -> Vec<(&str, Cow<'_, str>)> {
    let mut out = Vec::new();
    let mut rest = text;
    loop {
        rest = rest.trim_start();
        let Some(equals) = rest.find('=') else {
            return out;
        };
        let name = rest[..equals].trim();
        rest = rest[equals + 1..].trim_start();
        let Some(quote) = rest.chars().next().filter(|ch| *ch == '"' || *ch == '\'') else {
            return out;
        };
        let Some(end) = rest[1..].find(quote) else {
            return out;
        };
        out.push((local(name), unescape(&rest[1..1 + end])));
        rest = &rest[end + 2..];
    }
}

impl<'a> Tokens<'a> {
    pub(crate) fn new(text: &'a str) -> Tokens<'a> {
        Tokens { text, pos: 0 }
    }

    fn skip_to(&mut self, marker: &str) {
        match self.text[self.pos..].find(marker) {
            Some(index) => self.pos += index + marker.len(),
            None => self.pos = self.text.len(),
        }
    }
}

impl<'a> Iterator for Tokens<'a> {
    type Item = Token<'a>;

    fn next(&mut self) -> Option<Token<'a>> {
        loop {
            let rest = &self.text[self.pos..];
            if rest.is_empty() {
                return None;
            }
            if !rest.starts_with('<') {
                let end = rest.find('<').unwrap_or(rest.len());
                self.pos += end;
                return Some(Token::Text(unescape(&rest[..end])));
            }
            if rest.starts_with("<!--") {
                self.skip_to("-->");
                continue;
            }
            if let Some(body) = rest.strip_prefix("<![CDATA[") {
                let end = body.find("]]>").unwrap_or(body.len());
                self.pos += 9 + end + 3.min(body.len() - end);
                return Some(Token::Text(Cow::Borrowed(&body[..end])));
            }
            if rest.starts_with("<?") {
                self.skip_to("?>");
                continue;
            }
            if rest.starts_with("<!") {
                self.skip_to(">");
                continue;
            }
            let end = match rest.find('>') {
                Some(end) => end,
                None => {
                    self.pos = self.text.len();
                    return None;
                }
            };
            self.pos += end + 1;
            let inner = &rest[1..end];
            if let Some(name) = inner.strip_prefix('/') {
                return Some(Token::End {
                    name: local(name.trim()),
                });
            }
            let (inner, empty) = match inner.strip_suffix('/') {
                Some(inner) => (inner, true),
                None => (inner, false),
            };
            let split = inner
                .find(|ch: char| ch.is_whitespace())
                .unwrap_or(inner.len());
            return Some(Token::Start {
                name: local(&inner[..split]),
                attributes: attributes(&inner[split..]),
                empty,
            });
        }
    }
}

/// The value of the attribute `name` (local name).
pub(crate) fn attribute<'t>(attributes: &'t [(&str, Cow<'_, str>)], name: &str) -> Option<&'t str> {
    attributes
        .iter()
        .find(|(key, _)| *key == name)
        .map(|(_, value)| value.as_ref())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokenizes() {
        let tokens: Vec<_> = Tokens::new(
            "<?xml version=\"1.0\"?><!-- x --><a:b c=\"1 &amp; 2\" r:id='x'>t&lt;&#65;&#x42;<![CDATA[<z>]]><e/></a:b>",
        )
        .collect();
        assert_eq!(
            tokens,
            [
                Token::Start {
                    name: "b",
                    attributes: vec![("c", Cow::Borrowed("1 & 2")), ("id", Cow::Borrowed("x"))],
                    empty: false
                },
                Token::Text(Cow::Borrowed("t<AB")),
                Token::Text(Cow::Borrowed("<z>")),
                Token::Start {
                    name: "e",
                    attributes: vec![],
                    empty: true
                },
                Token::End { name: "b" },
            ]
        );
        assert_eq!(unescape("a &bogus; &#xZZ; &"), "a &bogus; &#xZZ; &");
    }
}
