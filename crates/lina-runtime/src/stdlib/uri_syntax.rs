//! The URI syntax `toUri` checks, and the reason it reports for text
//! that is not a URI (`space at position 10 in the authority`).
//! The RFC 2396 grammar, with empty paths and authorities, IPv6 literals
//! and non-ASCII characters allowed where escapes are. Positions in the
//! reasons count characters from 0.

// Allowed: positions into the input, each checked against its length
// before it is read, and ASCII bit positions below 128.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing)]

/// Checks that `input` is a URI, and says why not when it is not: ``a
/// space at position 1 in the path``.
pub(crate) fn check(input: &str) -> Result<(), String> {
    let units: Vec<u16> = input.encode_utf16().collect();
    Parser { s: &units }.parse().map_err(|(reason, index)| {
        let Some(index) = index else { return reason };
        // Positions count characters, as everywhere else in Lina.
        let position = String::from_utf16_lossy(&units[..index.min(units.len())])
            .chars()
            .count();
        // An illegal character is named.
        match reason.strip_prefix("illegal character in ") {
            Some(part) => {
                let found = units
                    .get(index..)
                    .and_then(|rest| char::decode_utf16(rest.iter().copied()).next());
                let shown = match found {
                    Some(Ok(' ')) => "a space".to_owned(),
                    Some(Ok(ch)) if !ch.is_control() => format!("the character `{ch}`"),
                    Some(Ok(ch)) => format!("the character U+{:04X}", u32::from(ch)),
                    _ => "a character".to_owned(),
                };
                format!("{shown} at position {position} in the {part}")
            }
            None => format!("{reason} at position {position}"),
        }
    })
}

/// A reason and the position it applies to, if any.
type Fail = (String, Option<usize>);

/// A character class: ASCII characters, and whether escapes (`%XX`) and
/// non-ASCII characters other than spaces and controls belong to it.
#[derive(Clone, Copy)]
struct Class {
    set: u128,
    escaped: bool,
}

impl Class {
    const fn of(chars: &str) -> Class {
        let bytes = chars.as_bytes();
        let mut set = 0u128;
        let mut index = 0;
        while index < bytes.len() {
            set |= 1 << bytes[index];
            index += 1;
        }
        Class {
            set,
            escaped: false,
        }
    }

    const fn range(low: u8, high: u8) -> Class {
        let mut set = 0u128;
        let mut ch = low;
        while ch <= high {
            set |= 1 << ch;
            ch += 1;
        }
        Class {
            set,
            escaped: false,
        }
    }

    const fn or(self, other: Class) -> Class {
        Class {
            set: self.set | other.set,
            escaped: self.escaped || other.escaped,
        }
    }

    fn matches(self, unit: u16) -> bool {
        unit != 0 && unit < 128 && self.set & (1 << unit) != 0
    }
}

const DIGIT: Class = Class::range(b'0', b'9');
const ALPHA: Class = Class::range(b'a', b'z').or(Class::range(b'A', b'Z'));
const ALPHANUM: Class = ALPHA.or(DIGIT);
const HEX: Class = DIGIT
    .or(Class::range(b'a', b'f'))
    .or(Class::range(b'A', b'F'));
const ESCAPED: Class = Class {
    set: 0,
    escaped: true,
};
const UNRESERVED: Class = ALPHANUM.or(Class::of("-_.!~*'()"));
const URIC: Class = Class::of(";/?:@&=+$,[]").or(UNRESERVED).or(ESCAPED);
const PATH: Class = UNRESERVED
    .or(ESCAPED)
    .or(Class::of(":@&=+$,"))
    .or(Class::of(";/"));
const DASH: Class = Class::of("-");
const USERINFO: Class = UNRESERVED.or(ESCAPED).or(Class::of(";:&=+$,"));
const REG_NAME: Class = UNRESERVED.or(ESCAPED).or(Class::of("$,;:@&=+"));
const SERVER: Class = USERINFO.or(ALPHANUM).or(DASH).or(Class::of(".:@[]"));
const SERVER_PERCENT: Class = SERVER.or(Class::of("%"));
const SCHEME: Class = ALPHA.or(DIGIT).or(Class::of("+-."));
const SCOPE_ID: Class = ALPHANUM.or(Class::of("_."));

fn fail<T>(reason: &str, index: usize) -> Result<T, Fail> {
    Err((reason.to_owned(), Some(index)))
}

fn expecting<T>(what: &str, index: Option<usize>) -> Result<T, Fail> {
    Err((format!("expected {what}"), index))
}

/// Whether a UTF-16 unit is a Unicode space separator (Zs, Zl or Zp).
fn is_space_char(unit: u16) -> bool {
    matches!(
        unit,
        0x20 | 0xA0 | 0x1680 | 0x2000..=0x200A | 0x2028 | 0x2029 | 0x202F | 0x205F | 0x3000
    )
}

struct Parser<'a> {
    s: &'a [u16],
}

impl Parser<'_> {
    fn at(&self, p: usize, n: usize, ch: u8) -> bool {
        p < n && self.s[p] == u16::from(ch)
    }

    /// The index of the first character of `stop`, or `n`; `None` when a
    /// character of `err` comes first.
    fn scan_stop(&self, start: usize, n: usize, err: &str, stop: &str) -> Option<usize> {
        let has = |set: &str, unit: u16| set.bytes().any(|b| u16::from(b) == unit);
        let mut p = start;
        while p < n {
            let unit = self.s[p];
            if has(err, unit) {
                return None;
            }
            if has(stop, unit) {
                break;
            }
            p += 1;
        }
        Some(p)
    }

    /// The index of the first character not in `class`.
    fn scan(&self, start: usize, n: usize, class: Class) -> Result<usize, Fail> {
        let mut p = start;
        while p < n {
            let unit = self.s[p];
            if class.matches(unit) {
                p += 1;
            } else if class.escaped {
                let q = self.scan_escape(p, n, unit)?;
                if q > p {
                    p = q;
                } else {
                    break;
                }
            } else {
                break;
            }
        }
        Ok(p)
    }

    fn scan_escape(&self, p: usize, n: usize, unit: u16) -> Result<usize, Fail> {
        if unit == u16::from(b'%') {
            if p + 3 <= n && HEX.matches(self.s[p + 1]) && HEX.matches(self.s[p + 2]) {
                return Ok(p + 3);
            }
            return fail("invalid escape `%` sequence", p);
        }
        let control = unit <= 0x1F || (0x7F..=0x9F).contains(&unit);
        if unit > 128 && !is_space_char(unit) && !control {
            return Ok(p + 1);
        }
        Ok(p)
    }

    fn check_chars(&self, start: usize, end: usize, class: Class, what: &str) -> Result<(), Fail> {
        let p = self.scan(start, end, class)?;
        if p < end {
            return fail(&format!("illegal character in {what}"), p);
        }
        Ok(())
    }

    fn parse(&self) -> Result<(), Fail> {
        let n = self.s.len();
        let mut p = match self.scan_stop(0, n, "/?#", ":") {
            Some(colon) if self.at(colon, n, b':') => {
                if colon == 0 {
                    return expecting("scheme name", Some(0));
                }
                self.check_chars(0, 1, ALPHA, "scheme name")?;
                self.check_chars(1, colon, SCHEME, "scheme name")?;
                let p = colon + 1;
                if self.at(p, n, b'/') {
                    self.parse_hierarchical(p, n)?
                } else {
                    let q = self.scan_stop(p, n, "", "#").unwrap_or(n);
                    if q <= p {
                        return expecting("scheme-specific part", Some(p));
                    }
                    self.check_chars(p, q, URIC, "opaque part")?;
                    q
                }
            }
            _ => self.parse_hierarchical(0, n)?,
        };
        if self.at(p, n, b'#') {
            self.check_chars(p + 1, n, URIC, "fragment")?;
            p = n;
        }
        if p < n {
            return expecting("end of URI", Some(p));
        }
        Ok(())
    }

    fn parse_hierarchical(&self, start: usize, n: usize) -> Result<usize, Fail> {
        let mut p = start;
        if self.at(p, n, b'/') && self.at(p + 1, n, b'/') {
            p += 2;
            let q = self.scan_stop(p, n, "", "/?#").unwrap_or(n);
            if q > p {
                p = self.parse_authority(p, q)?;
            } else if q >= n {
                return expecting("authority", Some(p));
            }
        }
        let q = self.scan_stop(p, n, "", "?#").unwrap_or(n);
        self.check_chars(p, q, PATH, "path")?;
        p = q;
        if self.at(p, n, b'?') {
            p += 1;
            let q = self.scan_stop(p, n, "", "#").unwrap_or(n);
            self.check_chars(p, q, URIC, "query")?;
            p = q;
        }
        Ok(p)
    }

    fn parse_authority(&self, p: usize, n: usize) -> Result<usize, Fail> {
        let server_chars = if self.scan_stop(p, n, "", "]").unwrap_or(n) > p {
            self.scan(p, n, SERVER_PERCENT)? == n
        } else {
            self.scan(p, n, SERVER)? == n
        };
        let mut q = self.scan(p, n, REG_NAME)?;
        let reg_chars = q == n;
        if reg_chars && !server_chars {
            return Ok(n);
        }
        let mut error = None;
        if server_chars {
            let parsed = self.parse_server(p, n).and_then(|q| {
                if q < n {
                    expecting("end of authority", Some(q))
                } else {
                    Ok(q)
                }
            });
            match parsed {
                Ok(end) => q = end,
                Err(failure) => {
                    error = Some(failure);
                    q = p;
                }
            }
        }
        if q < n && !reg_chars {
            return match error {
                Some(failure) => Err(failure),
                None => fail("illegal character in authority", q),
            };
        }
        Ok(n)
    }

    fn parse_server(&self, start: usize, n: usize) -> Result<usize, Fail> {
        let mut p = start;
        if let Some(q) = self.scan_stop(p, n, "/?#", "@")
            && self.at(q, n, b'@')
        {
            self.check_chars(p, q, USERINFO, "user info")?;
            p = q + 1;
        }
        if self.at(p, n, b'[') {
            p += 1;
            match self.scan_stop(p, n, "/?#", "]") {
                Some(q) if q > p && self.at(q, n, b']') => {
                    let r = self.scan_stop(p, q, "", "%").unwrap_or(q);
                    self.parse_ipv6(p, r)?;
                    if r < q {
                        if r + 1 == q {
                            return Err(("the IPv6 address has no scope id".to_owned(), None));
                        }
                        self.check_chars(r + 1, q, SCOPE_ID, "scope id")?;
                    }
                    p = q + 1;
                }
                q => return expecting("closing bracket for IPv6 address", q),
            }
        } else {
            p = match self.parse_ipv4(p, n) {
                Some(q) => q,
                None => self.parse_hostname(p, n)?,
            };
        }
        if self.at(p, n, b':') {
            p += 1;
            let q = self.scan(p, n, DIGIT)?;
            if q > p {
                let digits = String::from_utf16_lossy(&self.s[p..q]);
                if digits.parse::<i32>().is_err() {
                    return fail("invalid port number", p);
                }
                p = q;
            }
        }
        if p < n {
            return expecting("port number", Some(p));
        }
        Ok(p)
    }

    /// The end of an IPv4 address at `start`, when there is one and only a
    /// `:` follows it.
    fn parse_ipv4(&self, start: usize, n: usize) -> Option<usize> {
        let m = self.scan(start, n, DIGIT.or(Class::of("."))).ok()?;
        if m <= start {
            return None;
        }
        let mut p = start;
        for part in 0..4 {
            if part > 0 {
                if !self.at(p, m, b'.') {
                    return None;
                }
                p += 1;
            }
            let q = self.scan(p, m, DIGIT).ok()?;
            let byte: u32 = String::from_utf16_lossy(&self.s[p..q]).parse().ok()?;
            if q <= p || byte > 255 {
                return None;
            }
            p = q;
        }
        if p < m || (p < n && !self.at(p, n, b':')) {
            return None;
        }
        Some(p)
    }

    fn parse_hostname(&self, start: usize, n: usize) -> Result<usize, Fail> {
        let mut p = start;
        let mut last = None;
        loop {
            let q = self.scan(p, n, ALPHANUM)?;
            if q <= p {
                break;
            }
            last = Some(p);
            p = q;
            let q = self.scan(p, n, ALPHANUM.or(DASH))?;
            if q > p {
                if self.s[q - 1] == u16::from(b'-') {
                    return fail("illegal character in hostname", q - 1);
                }
                p = q;
            }
            if !self.at(p, n, b'.') {
                break;
            }
            p += 1;
            if p >= n {
                break;
            }
        }
        if p < n && !self.at(p, n, b':') {
            return fail("illegal character in hostname", p);
        }
        let Some(last) = last else {
            return expecting("hostname", Some(start));
        };
        if last > start && !ALPHA.matches(self.s[last]) {
            return fail("illegal character in hostname", last);
        }
        Ok(p)
    }

    /// An IPv6 address between the brackets; any failure is reported as
    /// malformed.
    fn parse_ipv6(&self, start: usize, end: usize) -> Result<(), Fail> {
        let text = String::from_utf16_lossy(&self.s[start..end]);
        if text.parse::<std::net::Ipv6Addr>().is_err() {
            return fail("invalid IPv6 address", start);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::check;

    #[test]
    fn messages_name_the_problem() {
        let cases = [
            ("http://example.com/a?b#c", None),
            ("", None),
            ("Straße", None),
            ("mailto:a@b", None),
            ("http://[::1]:8080/x", None),
            (
                "http://[bad",
                Some("expected closing bracket for IPv6 address at position 11"),
            ),
            (
                "http://exa mple.com/a b",
                Some("a space at position 10 in the authority"),
            ),
            ("::", Some("expected scheme name at position 0")),
            ("not a uri", Some("a space at position 3 in the path")),
            ("a?b c", Some("a space at position 3 in the query")),
            (
                "1a:x",
                Some("the character `1` at position 0 in the scheme name"),
            ),
            ("a%zz", Some("invalid escape `%` sequence at position 1")),
        ];
        for (input, want) in cases {
            assert_eq!(check(input).err().as_deref(), want, "{input}");
        }
    }
}
