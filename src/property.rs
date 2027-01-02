use std::collections::BTreeMap;

#[derive(Clone, Debug)]
pub struct Property {
    /// Key in component.
    pub name: String,

    /// Parameters.
    pub params: BTreeMap<String, String>,

    /// Value as unparsed string.
    pub raw_value: String,

    /// Property group. E.g. a contentline like `foo.FN:Markus` would result in the group being
    /// `"foo"`.
    pub prop_group: Option<String>,
}

impl Property {
    /// Create property from unescaped string.
    pub fn new<N, V>(name: N, value: V) -> Property
    where
        N: Into<String>,
        V: AsRef<str>,
    {
        Property {
            name: name.into(),
            params: BTreeMap::new(),
            raw_value: escape_chars(value.as_ref()),
            prop_group: None,
        }
    }

    /// Get value as unescaped string.
    pub fn value_as_string(&self) -> String {
        unescape_chars(&self.raw_value)
    }
}

/// Escape text for a VObject property value.
pub fn escape_chars(s: &str) -> String {
    let mut escaped = String::new();
    let mut pos = 0;

    while let Some((mut offset, byte)) = s[pos..]
        .bytes()
        .enumerate()
        .find(|(_, b)| b"\\;,\r\n".contains(b))
    {
        escaped.push_str(&s[pos..][..offset]);
        match byte {
            b'\\' => escaped.push_str("\\\\"),
            b';' => escaped.push_str("\\;"),
            b',' => escaped.push_str("\\,"),
            b'\r' => {
                if let Some(b'\n') = s.as_bytes().get(pos + offset + 1).copied() {
                    escaped.push_str("\\n");
                    offset += 1;
                } else {
                    escaped.push_str("\\n");
                }
            }
            b'\n' => escaped.push_str("\\n"),
            _ => unreachable!("not expected by the `find` call above"),
        }

        pos += offset + 1;
    }
    escaped.push_str(&s[pos..]);

    escaped
}

/// Unescape text from a VObject property value.
pub fn unescape_chars(s: &str) -> String {
    let mut unescaped = String::with_capacity(s.len());
    let mut pos = 0;

    while let Some(mut offset) = s[pos..].bytes().position(|b| b'\\' == b) {
        unescaped.push_str(&s[pos..][..offset]);
        match s.as_bytes().get(pos + offset + 1).copied() {
            Some(escaped @ (b';' | b',' | b'\\')) => {
                unescaped.push(escaped as char);
                offset += 1;
            }
            Some(b'n' | b'N') => {
                unescaped.push('\n');
                offset += 1;
            }
            _ => {
                unescaped.push('\\');
            }
        }

        pos += offset + 1;
    }
    unescaped.push_str(&s[pos..]);

    unescaped
}

#[cfg(test)]
mod tests {
    use crate::{escape_chars, unescape_chars};

    #[test]
    fn encoding_test_cases() {
        let cases = [
            ("", ""),
            ("plain text", "plain text"),
            ("literal\\N", "literal\\\\N"),
            ("\\", r"\\"),
            (";", r"\;"),
            (",", r"\,"),
            ("\r\n", r"\n"),
            ("\rx", r"\nx"),
            ("\r", r"\n"),
            ("\n", r"\n"),
            (r"\n", r"\\n"),
            ("é;文,fin", r"é\;文\,fin"),
        ];

        for (unescaped, escaped) in cases {
            assert_eq!(escaped, escape_chars(unescaped), "unescaped: {unescaped:?}");
        }
    }

    #[test]
    fn decoding_test_cases() {
        let cases = [
            ("", ""),
            ("plain text", "plain text"),
            ("literal\\\\N", "literal\\N"),
            (r"\;", ";"),
            (r"\,", ","),
            (r"\\", "\\"),
            (r"\n", "\n"),
            (r"\N", "\n"),
            (r"\q", r"\q"),
            ("\\", "\\"),
            (r"\\n", r"\n"),
            (r"\é", r"\é"),
            (r"é\;文\,fin", "é;文,fin"),
        ];

        for (escaped, unescaped) in cases {
            assert_eq!(unescaped, unescape_chars(escaped), "escaped: {escaped:?}");
        }
    }
}
