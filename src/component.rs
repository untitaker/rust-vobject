use std::collections::BTreeMap;
use std::str::FromStr;

use crate::parser::{ParseErrorReason, Parser};
use crate::property::Property;

use crate::error::*;

#[derive(Clone, Debug)]
pub struct Component {
    /// The name of the component, such as `VCARD` or `VEVENT`.
    pub name: String,

    /// The component's properties.
    pub props: BTreeMap<String, Vec<Property>>,

    /// The component's child- or sub-components.
    pub subcomponents: Vec<Component>,
}

impl Component {
    pub fn new<N: Into<String>>(name: N) -> Component {
        Component {
            name: name.into(),
            props: BTreeMap::new(),
            subcomponents: vec![],
        }
    }

    /// Append the given property, preserve other same-named properties.
    pub fn push(&mut self, prop: Property) {
        self.props.entry(prop.name.clone()).or_default().push(prop);
    }

    /// Set the given property, remove other same-named properties.
    pub fn set(&mut self, prop: Property) {
        self.props.insert(prop.name.clone(), vec![prop]);
    }

    /// Retrieve one property by key. Returns `None` if not exactly one property was found.
    pub fn get_only<P: AsRef<str>>(&self, name: P) -> Option<&Property> {
        match self.props.get(name.as_ref()) {
            Some(x) if x.len() == 1 => Some(&x[0]),
            _ => None,
        }
    }

    /// Retrieve properties by key. Returns an empty slice if key doesn't exist.
    pub fn get_all<P: AsRef<str>>(&self, name: P) -> &[Property] {
        static EMPTY: &[Property] = &[];
        match self.props.get(name.as_ref()) {
            Some(values) => &values[..],
            None => EMPTY,
        }
    }

    /// Remove a single property.
    pub fn pop<P: AsRef<str>>(&mut self, name: P) -> Option<Property> {
        match self.props.get_mut(name.as_ref()) {
            Some(values) => values.pop(),
            None => None,
        }
    }

    /// Remove all properties
    pub fn remove<P: AsRef<str>>(&mut self, name: P) -> Option<Vec<Property>> {
        self.props.remove(name.as_ref())
    }
}

impl FromStr for Component {
    type Err = VObjectError;

    /// Same as `vobject::parse_component`
    fn from_str(s: &str) -> VObjectResult<Component> {
        parse_component(s)
    }
}

/// Parse exactly one component. Trailing data generates errors.
pub fn parse_component(s: &str) -> VObjectResult<Component> {
    let (rv, new_s) = read_component(s)?;
    if !new_s.is_empty() {
        return Err(ParseErrorReason::TrailingData(new_s.into()).into());
    }

    Ok(rv)
}

/// Parse one component and return the rest of the string.
pub fn read_component(s: &str) -> VObjectResult<(Component, &str)> {
    let mut parser = Parser::new(s);
    let rv = parser.consume_component()?;
    let new_s = if parser.eof() {
        ""
    } else {
        &parser.input[parser.pos..]
    };
    Ok((rv, new_s))
}

/// Encode a parameter value using RFC 6868 escaping and required quoting.
fn encode_rfc6868(buf: &mut String, input: &str) {
    let needs_quotes = input.bytes().any(|b| b",;:".contains(&b));

    if needs_quotes {
        buf.push('"');
    }

    let mut pos = 0;
    while let Some((offset, byte)) = input[pos..]
        .bytes()
        .enumerate()
        .find(|(_, b)| b"^\n\"".contains(b))
    {
        buf.push_str(&input[pos..][..offset]);
        match byte {
            b'^' => buf.push_str("^^"),
            b'\n' => buf.push_str("^n"),
            b'"' => buf.push_str("^'"),
            _ => unreachable!("not expected by the `find` call above"),
        }

        pos += offset + 1;
    }
    buf.push_str(&input[pos..]);

    if needs_quotes {
        buf.push('"');
    }
}

/// Write a component to a String.
pub fn write_component(c: &Component) -> String {
    fn inner(buf: &mut String, c: &Component) {
        buf.push_str("BEGIN:");
        buf.push_str(&c.name);
        buf.push_str("\r\n");

        for (prop_name, props) in &c.props {
            for prop in props.iter() {
                if let Some(ref x) = prop.prop_group {
                    buf.push_str(x);
                    buf.push('.');
                };
                buf.push_str(prop_name);
                for (param_key, param_values) in &prop.params {
                    buf.push(';');
                    buf.push_str(param_key);
                    buf.push('=');
                    for (index, param_value) in param_values.iter().enumerate() {
                        if index != 0 {
                            buf.push(',');
                        }
                        encode_rfc6868(buf, param_value);
                    }
                }
                buf.push(':');
                buf.push_str(&fold_line(&prop.raw_value));
                buf.push_str("\r\n");
            }
        }

        for subcomponent in &c.subcomponents {
            inner(buf, subcomponent);
        }

        buf.push_str("END:");
        buf.push_str(&c.name);
        buf.push_str("\r\n");
    }

    let mut buf = String::new();
    inner(&mut buf, c);
    buf
}

/// Fold contentline to 75 bytes or less. This function assumes the input
/// to be unfolded, which means no '\n' or '\r' in it.
pub fn fold_line(line: &str) -> String {
    let limit = 75;
    let len = line.len();
    let mut bytes_remaining = len;
    let mut ret = String::with_capacity(len + (len / limit * 3));

    let mut pos = 0;
    let mut next_pos = limit;
    while bytes_remaining > limit {
        while !line.is_char_boundary(next_pos) {
            next_pos -= 1;
        }
        ret.push_str(&line[pos..next_pos]);
        ret.push_str("\r\n ");

        bytes_remaining -= next_pos - pos;
        pos = next_pos;
        next_pos += limit;
    }

    ret.push_str(&line[len - bytes_remaining..]);
    ret
}

#[cfg(test)]
mod tests {
    use crate::component::fold_line;

    #[test]
    fn test_fold() {
        let line = "This should be multiple lines and fold on char boundaries. 毎害止\
                   加食下組多地将写館来局必第。東証細再記得玲祉込吉宣会法授";
        let expected = "This should be multiple lines and fold on char boundaries. 毎害止\
                       加食\r\n 下組多地将写館来局必第。東証細再記得玲祉込吉宣会法\r\n 授";
        assert_eq!(expected, fold_line(line));
        assert_eq!("ab", fold_line("ab"));
    }

    #[test]
    fn test_rfc6868_encoding() {
        let cases = [
            ("", ""),
            ("plain", "plain"),
            ("Ops Team", "Ops Team"),
            ("\t", "\t"),
            ("Ops: Team", "\"Ops: Team\""),
            ("Ops; Team", "\"Ops; Team\""),
            ("Ops, Team", "\"Ops, Team\""),
            ("^", "^^"),
            ("\n", "^n"),
            ("\"", "^'"),
            ("^^", "^^^^"),
            ("^n", "^^n"),
            ("^'", "^^'"),
            ("^x", "^^x"),
            ("tail^", "tail^^"),
            ("x\n\"^y", "x^n^'^^y"),
            ("é\n東京", "é^n東京"),
            (r"ops\team", r"ops\team"),
            ("Ops: \"Team\", West", "\"Ops: ^'Team^', West\""),
        ];

        for (decoded, serialized) in cases {
            let mut actual = String::new();
            super::encode_rfc6868(&mut actual, decoded);
            assert_eq!(serialized, actual, "encoding {decoded:?}");
        }
    }
}
