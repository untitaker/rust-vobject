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

/// Write a component to a String.
pub fn write_component(c: &Component) -> String {
    fn write_properties<'a>(
        buf: &mut String,
        prop_name: &str,
        props: impl IntoIterator<Item = &'a Property>,
    ) {
        for prop in props {
            if let Some(ref x) = prop.prop_group {
                buf.push_str(x);
                buf.push('.');
            };
            buf.push_str(prop_name);
            for (param_key, param_value) in &prop.params {
                buf.push(';');
                buf.push_str(param_key);
                buf.push('=');
                buf.push_str(param_value);
            }
            buf.push(':');
            buf.push_str(&fold_line(&prop.raw_value));
            buf.push_str("\r\n");
        }
    }

    fn inner(buf: &mut String, c: &Component) {
        buf.push_str("BEGIN:");
        buf.push_str(&c.name);
        buf.push_str("\r\n");

        // RFC 6350 §3.3 requires `VERSION` immediately after `BEGIN:VCARD`.
        // A grouped VERSION property cannot stand in for that line.
        let version_first = c.name == "VCARD";
        if version_first {
            if let Some(props) = c.props.get("VERSION") {
                write_properties(
                    buf,
                    "VERSION",
                    props.iter().filter(|prop| prop.prop_group.is_none()),
                );
            }
        }

        for (prop_name, props) in &c.props {
            let ungrouped_version_emitted = version_first && prop_name == "VERSION";
            write_properties(
                buf,
                prop_name,
                props
                    .iter()
                    .filter(|prop| !ungrouped_version_emitted || prop.prop_group.is_some()),
            );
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
    use crate::component::{fold_line, parse_component, write_component, Component};
    use crate::vcard::Vcard;

    #[test]
    fn test_write_vcard_version_first() {
        for version in ["2.1", "3.0", "4.0"] {
            let input = format!("BEGIN:VCARD\r\nVERSION:{version}\r\nFN:foo\r\nEND:VCARD\r\n");
            let card = Vcard::build(&input).unwrap();
            assert_eq!(write_component(&card), input);
        }
    }

    #[test]
    fn test_write_vcard_without_version_does_not_invent_one() {
        // RFC 6350 sections 3.3 and 6.7.9 require VERSION. This deliberately
        // invalid input checks that serialization does not invent missing data.
        let input = "BEGIN:VCARD\r\nFN:foo\r\nEND:VCARD\r\n";
        let card = Vcard::build(input).unwrap();
        assert_eq!(write_component(&card), input);
    }

    #[test]
    fn test_write_vcard_preserves_properties() {
        let input = "BEGIN:VCARD\r\n\
            VERSION:4.0\r\n\
            FN:foo\r\n\
            item.EMAIL;TYPE=work:first@example.com\r\n\
            EMAIL:second@example.com\r\n\
            END:VCARD\r\n";
        let card = Vcard::build(input).unwrap();
        let expected = "BEGIN:VCARD\r\n\
            VERSION:4.0\r\n\
            item.EMAIL;TYPE=work:first@example.com\r\n\
            EMAIL:second@example.com\r\n\
            FN:foo\r\n\
            END:VCARD\r\n";
        assert_eq!(write_component(&card), expected);
    }

    #[test]
    fn test_write_vcard_with_grouped_version_preserves_data() {
        // RFC 6350 section 3.3 requires an ungrouped VERSION:4.0 line.
        // This grouped property cannot replace that line. Preserve its group
        // and parameters without promoting it ahead of ordinary properties.
        let input = "BEGIN:VCARD\r\n\
            FN:foo\r\n\
            item.VERSION;X-TEST=first:4.0\r\n\
            END:VCARD\r\n";
        let card = Vcard::build(input).unwrap();
        assert_eq!(write_component(&card), input);
    }

    #[test]
    fn test_write_vcard_version_precedes_grouped_version() {
        // Even for nonconforming input with multiple VERSION properties, the
        // grouped property must not displace the required ungrouped version.
        let input = "BEGIN:VCARD\r\n\
            FN:foo\r\n\
            item.VERSION;X-TEST=first:4.0\r\n\
            VERSION:4.0\r\n\
            END:VCARD\r\n";
        let card = Vcard::build(input).unwrap();
        let expected = "BEGIN:VCARD\r\n\
            VERSION:4.0\r\n\
            FN:foo\r\n\
            item.VERSION;X-TEST=first:4.0\r\n\
            END:VCARD\r\n";
        assert_eq!(write_component(&card), expected);
    }

    #[test]
    fn test_write_vcard_with_duplicate_versions_preserves_data() {
        // RFC 6350 section 6.7.9 gives VERSION cardinality 1. This deliberately
        // invalid input checks that serialization does not discard supplied data.
        let input = "BEGIN:VCARD\r\n\
            VERSION:4.0\r\n\
            VERSION:4.0\r\n\
            FN:foo\r\n\
            END:VCARD\r\n";
        let card = Vcard::build(input).unwrap();
        assert_eq!(write_component(&card), input);
    }

    #[test]
    fn test_write_non_vcard_property_order() {
        let component = parse_component(
            "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:example\r\nEND:VCALENDAR\r\n",
        )
        .unwrap();
        let expected = "BEGIN:VCALENDAR\r\nPRODID:example\r\nVERSION:2.0\r\nEND:VCALENDAR\r\n";
        assert_eq!(write_component(&component), expected);
    }

    #[test]
    fn test_write_nested_vcard_version_first() {
        let card = "BEGIN:VCARD\r\nVERSION:4.0\r\nFN:foo\r\nEND:VCARD\r\n";
        let mut parent = Component::new("X-CONTAINER");
        parent.subcomponents.push(parse_component(card).unwrap());
        let expected = format!("BEGIN:X-CONTAINER\r\n{card}END:X-CONTAINER\r\n");
        assert_eq!(write_component(&parent), expected);
    }

    #[test]
    fn test_fold() {
        let line = "This should be multiple lines and fold on char boundaries. 毎害止\
                   加食下組多地将写館来局必第。東証細再記得玲祉込吉宣会法授";
        let expected = "This should be multiple lines and fold on char boundaries. 毎害止\
                       加食\r\n 下組多地将写館来局必第。東証細再記得玲祉込吉宣会法\r\n 授";
        assert_eq!(expected, fold_line(line));
        assert_eq!("ab", fold_line("ab"));
    }
}
