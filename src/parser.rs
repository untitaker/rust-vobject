use thiserror::Error;

use crate::component::Component;
use crate::param::Parameters;
use crate::property::Property;

#[derive(Debug, Clone, Error)]
pub enum ParseErrorReason {
    #[error("trailing data: {}", _0)]
    TrailingData(String),
    #[error("expected {}, found EOL", _0)]
    UnexpectedEol(char),
    #[error("expected {}, found {}", _0, _1)]
    UnexpectedChar(char, char),
    #[error("expected EOL")]
    ExpectedEol,
    #[error("no property name found")]
    NoPropertyName,
    #[error("no parameter name found")]
    NoParameterName,
    #[error("expected BEGIN tag")]
    ExpectedBegin,
    #[error("mismatched tags: BEGIN:{} vs END:{}", _0, _1)]
    MismatchedTag(String, String),
}

type ParseResult<T> = Result<T, ParseErrorReason>;

pub struct Parser<'s> {
    pub input: &'s str,
    pub pos: usize,
}

impl<'s> Parser<'s> {
    pub fn new(input: &'s str) -> Self {
        Parser { input, pos: 0 }
    }

    /// look-ahead for next char at given offset from current position
    /// (self.pos), taking [line unfolding]
    /// (https://tools.ietf.org/html/rfc5545#section-3.1) into account,
    /// without actually
    /// consuming it (immutable self).
    ///
    /// Return an option for next char, and needed increment to consume it
    /// from current position.
    /// CR characters get always skipped, resulting in CRLF to be simplified as
    /// LF, which seems to be acceptable because
    /// - the remainders of the lib do accept a lone LF as a line termination
    ///   (a bit laxer than RFC 5545)
    /// - CR alone [is not acceptable content]
    ///   (https://tools.ietf.org/html/rfc5545#section-3.1)
    fn peek_at(&self, at: usize) -> Option<(char, usize)> {
        match self.input[self.pos + at..].chars().next() {
            None => None,
            Some('\r') => self.peek_at(at + 1),
            Some('\n') => match self.peek_at(at + 1) {
                Some((' ', offset)) | Some(('\t', offset)) => self.peek_at(offset),
                _ => Some(('\n', at + 1)),
            },
            Some(x) => Some((x, at + x.len_utf8())),
        }
    }

    #[inline]
    fn peek(&self) -> Option<(char, usize)> {
        self.peek_at(0)
    }

    pub fn eof(&self) -> bool {
        self.pos >= self.input.len()
    }

    fn assert_char(&self, c: char) -> ParseResult<()> {
        let real_c = match self.peek() {
            Some((x, _)) => x,
            None => return Err(ParseErrorReason::UnexpectedEol(c)),
        };

        if real_c != c {
            return Err(ParseErrorReason::UnexpectedChar(c, real_c));
        };

        Ok(())
    }

    pub fn consume_char(&mut self) -> Option<char> {
        match self.peek() {
            Some((c, offset)) => {
                self.pos += offset;
                Some(c)
            }
            None => None,
        }
    }

    /// If next peeked char is the given `c`, consume it and return `true`,
    /// otherwise return `false`.
    pub fn consume_only_char(&mut self, c: char) -> bool {
        match self.peek() {
            Some((d, offset)) if d == c => {
                self.pos += offset;
                true
            }
            _ => false,
        }
    }

    fn consume_eol(&mut self) -> ParseResult<()> {
        let start_pos = self.pos;

        let consumed = match self.consume_char() {
            Some('\n') => true,
            Some('\r') => matches!(self.consume_char(), Some('\n')),
            _ => false,
        };

        if consumed {
            Ok(())
        } else {
            self.pos = start_pos;
            Err(ParseErrorReason::ExpectedEol)
        }
    }

    fn sloppy_terminate_line(&mut self) -> ParseResult<()> {
        if !self.eof() {
            self.consume_eol()?;
            while self.consume_eol().is_ok() {}
        };

        Ok(())
    }

    // GR this used to return just a slice from input, but line unfolding
    // makes it contradictory, unless one'd want to rescan everything.
    // Since actually useful calls used to_owned() on the result, which
    // does copy into a String's buffer, let's create a String right away
    // implementation detail : instead of pushing char after char, we
    // do it by the biggest contiguous slices possible, because I believe it
    // to be more efficient (less checks for reallocation etc).
    pub fn consume_while<F: Fn(char) -> bool>(&mut self, test: F) -> String {
        let mut sl_start_pos = self.pos;
        let mut res = String::new();
        while !self.eof() {
            match self.peek() {
                Some((c, offset)) => {
                    if !test(c) {
                        break;
                    } else {
                        if offset > c.len_utf8() {
                            // we have some skipping and therefore need to flush
                            res.push_str(&self.input[sl_start_pos..self.pos]);
                            res.push(c);
                            sl_start_pos = self.pos + offset;
                        }
                        self.pos += offset;
                    }
                }
                _ => break,
            }
        }
        // Final flush
        if sl_start_pos < self.pos {
            res.push_str(&self.input[sl_start_pos..self.pos])
        }
        res
    }

    pub fn consume_property(&mut self) -> ParseResult<Property> {
        let group = self.consume_property_group().ok();
        let name = self.consume_property_name()?;
        let params = self.consume_params();

        self.assert_char(':')?;
        self.consume_char();

        let value = self.consume_property_value()?;

        Ok(Property {
            name,
            params,
            raw_value: value,
            prop_group: group,
        })
    }

    fn consume_property_name(&mut self) -> ParseResult<String> {
        let rv = self.consume_while(|x| x == '-' || x.is_alphanumeric());
        if rv.is_empty() {
            Err(ParseErrorReason::NoPropertyName)
        } else {
            Ok(rv)
        }
    }

    fn consume_property_group(&mut self) -> ParseResult<String> {
        let start_pos = self.pos;
        let name = self.consume_property_name();

        let e = match name {
            Ok(name) => match self.assert_char('.') {
                Ok(_) => {
                    self.consume_char();
                    return Ok(name);
                }
                Err(e) => Err(e),
            },
            Err(e) => Err(e),
        };

        self.pos = start_pos;
        e
    }

    fn consume_property_value(&mut self) -> ParseResult<String> {
        let rv = self.consume_while(|x| x != '\r' && x != '\n');
        self.sloppy_terminate_line()?;
        Ok(rv)
    }

    fn consume_param_name(&mut self) -> ParseResult<String> {
        self.consume_property_name()
            .map_err(|_| ParseErrorReason::NoParameterName)
    }

    // Decode RFC 6868 sequences.
    fn decode_caret_escaping(input: String) -> String {
        let Some(first) = input.find('^') else {
            return input;
        };

        let mut bytes = input.into_bytes();
        let mut read = first;
        let mut write = first;

        while read < bytes.len() {
            let next = bytes[read];
            let decoded = if next == b'^' {
                match bytes.get(read + 1).copied() {
                    Some(b'^') => Some(b'^'),
                    Some(b'n') => Some(b'\n'),
                    Some(b'\'') => Some(b'"'),
                    _ => None,
                }
            } else {
                None
            };

            let (byte, step) = match decoded {
                Some(replace) => (replace, 2),
                None => (next, 1),
            };

            if read != write || decoded.is_some() {
                bytes[write] = byte;
            }
            write += 1;
            read += step;
        }

        bytes.truncate(write);
        String::from_utf8(bytes).expect("decoding is Unicode-safe")
    }

    fn consume_param_value(&mut self) -> ParseResult<String> {
        let qsafe = |x| x == '\t' || (x != '"' && x != '\u{7F}' && x > '\u{1F}');

        let rv = if self.consume_only_char('"') {
            let rv = self.consume_while(qsafe);
            self.assert_char('"')?;
            self.consume_char();
            rv
        } else {
            self.consume_while(|x| qsafe(x) && x != ';' && x != ':' && x != ',')
        };

        Ok(Self::decode_caret_escaping(rv))
    }

    fn consume_param_values(&mut self) -> ParseResult<Vec<String>> {
        let mut values = vec![self.consume_param_value()?];
        while self.consume_only_char(',') {
            values.push(self.consume_param_value()?);
        }
        Ok(values)
    }

    fn consume_param(&mut self) -> ParseResult<(String, Vec<String>)> {
        let name = self.consume_param_name()?;
        let start_pos = self.pos;
        let value = if self.consume_only_char('=') {
            match self.consume_param_values() {
                Ok(x) => x,
                Err(e) => {
                    self.pos = start_pos;
                    return Err(e);
                }
            }
        } else {
            vec![String::new()]
        };

        Ok((name, value))
    }

    fn consume_params(&mut self) -> Parameters {
        let mut rv = Parameters::new();
        while self.consume_only_char(';') {
            match self.consume_param() {
                Ok((name, value)) => {
                    rv.insert(name, value);
                }
                Err(_) => break,
            }
        }
        rv
    }

    pub fn consume_component(&mut self) -> ParseResult<Component> {
        let start_pos = self.pos;
        let mut property = self.consume_property()?;
        if property.name != "BEGIN" {
            self.pos = start_pos;
            return Err(ParseErrorReason::ExpectedBegin);
        };

        // Create a component with the name of the BEGIN tag's value
        let mut component = Component::new(property.raw_value);

        loop {
            let previous_pos = self.pos;
            property = self.consume_property()?;
            if property.name == "BEGIN" {
                self.pos = previous_pos;
                component.subcomponents.push(self.consume_component()?);
            } else if property.name == "END" {
                if property.raw_value != component.name {
                    self.pos = start_pos;
                    return Err(ParseErrorReason::MismatchedTag(
                        component.name,
                        property.raw_value,
                    ));
                }

                break;
            } else {
                component.push(property);
            }
        }

        Ok(component)
    }
}

#[cfg(test)]
mod tests {
    use super::Parser;

    #[test]
    fn test_unfold1() {
        let mut p = Parser {
            input: "ab\r\n c",
            pos: 2,
        };
        assert_eq!(p.consume_char(), Some('c'));
        assert_eq!(p.pos, 6);
    }

    #[test]
    fn test_unfold2() {
        let mut p = Parser {
            input: "ab\n\tc\nx",
            pos: 2,
        };
        assert_eq!(p.consume_char(), Some('c'));
        assert_eq!(p.consume_char(), Some('\n'));
        assert_eq!(p.consume_char(), Some('x'));
    }

    #[test]
    fn test_consume_while() {
        let mut p = Parser {
            input: "af\n oo:bar",
            pos: 1,
        };
        assert_eq!(p.consume_while(|x| x != ':'), "foo");
        assert_eq!(p.consume_char(), Some(':'));
        assert_eq!(p.consume_while(|x| x != '\n'), "bar");
    }

    #[test]
    fn test_consume_while2() {
        let mut p = Parser {
            input: "af\n oo\n\t:bar",
            pos: 1,
        };
        assert_eq!(p.consume_while(|x| x != ':'), "foo");
        assert_eq!(p.consume_char(), Some(':'));
        assert_eq!(p.consume_while(|x| x != '\n'), "bar");
    }

    #[test]
    fn test_consume_while3() {
        let mut p = Parser {
            input: "af\n oo:\n bar",
            pos: 1,
        };
        assert_eq!(p.consume_while(|x| x != ':'), "foo");
        assert_eq!(p.consume_char(), Some(':'));
        assert_eq!(p.consume_while(|x| x != '\n'), "bar");
    }

    #[test]
    fn test_consume_only_char() {
        let mut p = Parser {
            input: "\n \"bar",
            pos: 0,
        };
        assert!(p.consume_only_char('"'));
        assert_eq!(p.pos, 3);
        assert!(!p.consume_only_char('"'));
        assert_eq!(p.pos, 3);
        assert!(p.consume_only_char('b'));
        assert_eq!(p.pos, 4);
    }

    #[test]
    fn mismatched_begin_end_tags_returns_error() {
        // Test for infinite loops as well
        use super::ParseErrorReason;
        use std::sync::mpsc::{channel, RecvTimeoutError};
        use std::time::Duration;
        let mut p = Parser {
            input: "BEGIN:a\nBEGIN:b\nEND:a",
            pos: 0,
        };

        let (tx, rx) = channel();
        ::std::thread::spawn(move || tx.send(p.consume_component()));

        match rx.recv_timeout(Duration::from_millis(50)) {
            Err(RecvTimeoutError::Timeout) => panic!("unexpected timeout"),
            Ok(Err(e)) => match e {
                ParseErrorReason::MismatchedTag(begin, end) => {
                    assert_eq!(begin, "b");
                    assert_eq!(end, "a");
                }
                r => panic!("unexpected reason: {}", r),
            },
            r => panic!("unexpected error: {:?}", r),
        }
    }

    #[test]
    fn parameter_list_with_unterminated_quote_returns_error() {
        use super::ParseErrorReason;

        let mut parser = Parser::new("X-L=one,\"two");
        let err = parser.consume_param().unwrap_err();
        let ParseErrorReason::UnexpectedEol(expected) = err else {
            panic!("unexpected error: {err:?}");
        };
        assert_eq!(expected, '"');
        assert_eq!(&parser.input[parser.pos..], "=one,\"two");
    }

    #[test]
    fn test_rfc6868_decoding() {
        let cases = [
            ("", "", ""),
            ("plain", "plain", "plain"),
            ("Ops Team", "Ops Team", "Ops Team"),
            ("\t", "\t", "\t"),
            ("Ops: Team", "Ops: Team", "\"Ops: Team\""),
            ("Ops; Team", "Ops; Team", "\"Ops; Team\""),
            ("Ops, Team", "Ops, Team", "\"Ops, Team\""),
            ("^", "^^", "^^"),
            ("\n", "^n", "^n"),
            ("\"", "^'", "^'"),
            ("^^", "^^^^", "^^^^"),
            ("^n", "^^n", "^^n"),
            ("^'", "^^'", "^^'"),
            ("^x", "^^x", "^^x"),
            ("tail^", "tail^^", "tail^^"),
            ("x\n\"^y", "x^n^'^^y", "x^n^'^^y"),
            ("é\n東京", "é^n東京", "é^n東京"),
            (r"ops\team", r"ops\team", r"ops\team"),
            (
                "Ops: \"Team\", West",
                "Ops: ^'Team^', West",
                "\"Ops: ^'Team^', West\"",
            ),
        ];

        for (decoded, encoded, serialized) in cases {
            assert_eq!(
                Parser::decode_caret_escaping(encoded.to_owned()),
                decoded,
                "decoding {encoded:?}",
            );

            let mut parser = Parser::new(serialized);
            assert_eq!(
                decoded,
                parser.consume_param_value().unwrap(),
                "parsing {serialized:?}",
            );
            assert!(parser.eof(), "unconsumed input for {serialized:?}");
        }

        let decode_cases = [
            ("^x", "^x"),
            ("^N", "^N"),
            ("^", "^"),
            ("tail^", "tail^"),
            ("^é", "^é"),
            ("^^n", "^n"),
            ("^^'", "^'"),
            ("^^^n", "^\n"),
            ("^^^^n", "^^n"),
        ];

        for (encoded, decoded) in decode_cases {
            assert_eq!(
                decoded,
                Parser::decode_caret_escaping(encoded.to_owned()),
                "decoding {encoded:?}",
            );
        }
    }

    #[test]
    fn parameter_lists_decode_each_value() {
        let mut parser = Parser::new("X-L=^^n,\"Ops: ^'Team^'\",^n");
        let (name, values) = parser.consume_param().unwrap();
        assert_eq!(name, "X-L");
        assert_eq!(values, ["^n", "Ops: \"Team\"", "\n"]);
        assert!(parser.eof());
    }
}
