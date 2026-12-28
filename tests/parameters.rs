use vobject::icalendar::{Event, Summary};
use vobject::param::Parameters;
use vobject::{
    parameters, parse_component, write_component, Component, ICalendar, Property, Vcard,
};

#[test]
fn parameter_lists_round_trip() {
    let cases = [
        ("one,two", vec!["one", "two"], "one,two"),
        ("\"one,two\"", vec!["one,two"], "\"one,two\""),
        ("\"one\",\"two\"", vec!["one", "two"], "one,two"),
        (
            "one,\"two,three\",four",
            vec!["one", "two,three", "four"],
            "one,\"two,three\",four",
        ),
        (
            "\"one:two\",\"three;four\"",
            vec!["one:two", "three;four"],
            "\"one:two\",\"three;four\"",
        ),
        ("", vec![""], ""),
        ("\"\"", vec![""], ""),
        (",", vec!["", ""], ","),
        ("one,,three,", vec!["one", "", "three", ""], "one,,three,"),
        ("é,東京", vec!["é", "東京"], "é,東京"),
        ("one,\r\n two", vec!["one", "two"], "one,two"),
    ];

    for (input, values, canonical) in cases {
        let source = format!("BEGIN:X\r\nX-P;X-L={input};X-N=z:v\r\nEND:X\r\n");
        let component = parse_component(&source).unwrap();
        let prop = component.get_only("X-P").unwrap();
        assert_eq!(prop.params["X-L"], values, "parsing {input:?}");
        assert_eq!(prop.params["X-N"], ["z"]);
        assert_eq!(prop.raw_value, "v");

        let serialized = write_component(&component);
        assert_eq!(
            serialized,
            format!("BEGIN:X\r\nX-P;X-L={canonical};X-N=z:v\r\nEND:X\r\n"),
            "serializing {input:?}",
        );

        let reparsed = parse_component(&serialized).unwrap();
        let reparsed_prop = reparsed.get_only("X-P").unwrap();
        assert_eq!(reparsed_prop.params, prop.params);
        assert_eq!(reparsed_prop.raw_value, prop.raw_value);
    }
}

#[test]
fn constructed_parameter_lists_round_trip() {
    let mut prop = Property::new("X-P", "value");
    prop.params = parameters!(
        "X-L" => ["one", "two,three", "four:five", "six;seven"],
        "X-N" => vec![String::from("last")],
    );
    let expected = prop.params.clone();
    let mut component = Component::new("X");
    component.push(prop);

    let serialized = write_component(&component);
    assert_eq!(
        serialized,
        "BEGIN:X\r\nX-P;X-L=one,\"two,three\",\"four:five\",\"six;seven\";X-N=last:value\r\nEND:X\r\n",
    );
    let reparsed = parse_component(&serialized).unwrap();
    assert_eq!(reparsed.get_only("X-P").unwrap().params, expected);
}

#[test]
fn attendee_common_name_round_trips() {
    let source =
        "BEGIN:VEVENT\r\nATTENDEE;CN=\"Ops: Team\":mailto:ops@example.org\r\nEND:VEVENT\r\n";
    let component = parse_component(source).unwrap();
    let attendee = component.get_only("ATTENDEE").unwrap();
    assert_eq!(attendee.params, parameters!("CN" => ["Ops: Team"]));
    assert_eq!(attendee.raw_value, "mailto:ops@example.org");

    let serialized = write_component(&component);
    assert_eq!(serialized, source);
    let reparsed = parse_component(&serialized).unwrap();
    let reparsed_attendee = reparsed.get_only("ATTENDEE").unwrap();
    assert_eq!(reparsed_attendee.params, attendee.params);
    assert_eq!(reparsed_attendee.raw_value, attendee.raw_value);
}

#[test]
fn bare_parameters_remain_empty_values() {
    let component = parse_component("BEGIN:VCARD\r\nTEL;HOME;VOICE:123\r\nEND:VCARD\r\n").unwrap();
    let prop = component.get_only("TEL").unwrap();
    assert_eq!(prop.params, parameters!("HOME" => [""], "VOICE" => [""]));
}

#[test]
fn parameter_macro_accepts_empty_maps() {
    let params: Parameters = parameters!();
    assert!(params.is_empty());
}

#[test]
fn calendar_builders_accept_parameter_lists() {
    let params = parameters!("X-L" => ["one", "two"]);
    let mut builder = Event::build();
    builder.set_summary(Summary::from_raw("first".into()), Some(params.clone()));
    let calendar = ICalendar::empty().with_event(builder).with_event(
        Event::build().with_summary(Summary::from_raw("second".into()), Some(params.clone())),
    );
    let mut events = calendar.events();
    let first = events.next().unwrap().unwrap();
    assert_eq!(first.summary().unwrap().params(), &params);
    let second = events.next().unwrap().unwrap();
    assert_eq!(second.summary().unwrap().params(), &params);
}

#[test]
fn vcard_builders_accept_parameter_lists() {
    let params = parameters!("TYPE" => ["WORK", "VOICE"]);
    let card = Vcard::builder()
        .with_fullname("Ops Team".into())
        .with_tel(params.clone(), "123".into())
        .build()
        .unwrap();
    assert_eq!(card.tel()[0].params(), &params);
}

#[test]
fn parameter_lists_encode_each_value() {
    let cases = [
        (
            vec!["^n", "Ops: \"Team\"", "\n"],
            "^^n,\"Ops: ^'Team^'\",^n",
        ),
        (
            vec!["one,two", "three;four", "five:six"],
            "\"one,two\",\"three;four\",\"five:six\"",
        ),
        (vec!["\"", "^", "é\n東京"], "^',^^,é^n東京"),
        (vec!["^x", "tail^"], "^^x,tail^^"),
    ];

    for (values, encoded) in cases {
        let mut prop = Property::new("X-P", "v");
        prop.params = parameters!("X-L" => values);
        let expected = prop.params.clone();
        let mut component = Component::new("X");
        component.push(prop);

        let serialized = write_component(&component);
        assert_eq!(
            serialized,
            format!("BEGIN:X\r\nX-P;X-L={encoded}:v\r\nEND:X\r\n"),
        );
        let reparsed = parse_component(&serialized).unwrap();
        assert_eq!(reparsed.get_only("X-P").unwrap().params, expected);
        assert_eq!(write_component(&reparsed), serialized);
    }
}
