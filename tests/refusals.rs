//! Every MUST a reader enforces, one malformed input each, with the stable code and the
//! attribute the refusal names.
//!
//! Among them: duplicates, `ce-data` headers, structured-mode headers
//! that disagree with the body, binary-mode `ce-datacontenttype`, invalid or overlong
//! UTF-8 in header values.
#![cfg(feature = "json")]

use std::fmt::Write as _;

use cloudevents_kit::{Data, Event, Refusal, http, json, kafka};

const OK: &str = r#""specversion":"1.0","id":"1","source":"/s","type":"t""#;

fn check(label: &str, got: Result<Event, Refusal>, code: &str, attribute: Option<&str>) {
    let r = got.err().unwrap_or_else(|| panic!("{label}: accepted"));
    assert_eq!((r.code(), r.attribute()), (code, attribute), "{label}: {r}");
    // A refusal is one line, whatever the input.
    assert!(!r.to_string().contains('\n'), "{label}: {r}");
}

#[test]
#[allow(clippy::too_many_lines)] // one line per MUST
fn json_format() {
    let cases: &[(&str, String, &str, Option<&str>)] = &[
        ("not an object", "[]".into(), "malformed", None),
        ("trailing bytes", format!("{{{OK}}} x"), "malformed", None),
        (
            "invalid UTF-8",
            format!("{{{OK},\"subject\":\"\u{0}\"}}").replace('\u{0}', "\\u0000"),
            "invalid-attribute",
            Some("subject"),
        ),
        (
            "no specversion",
            r#"{"id":"1","source":"/s","type":"t"}"#.into(),
            "missing-attribute",
            Some("specversion"),
        ),
        (
            "specversion 0.3",
            r#"{"specversion":"0.3","id":"1","source":"/s","type":"t"}"#.into(),
            "unsupported-version",
            Some("specversion"),
        ),
        (
            "specversion a number",
            r#"{"specversion":1.0,"id":"1","source":"/s","type":"t"}"#.into(),
            "invalid-attribute",
            Some("specversion"),
        ),
        (
            "no id",
            r#"{"specversion":"1.0","source":"/s","type":"t"}"#.into(),
            "missing-attribute",
            Some("id"),
        ),
        (
            "null id",
            r#"{"specversion":"1.0","id":null,"source":"/s","type":"t"}"#.into(),
            "missing-attribute",
            Some("id"),
        ),
        (
            "empty id",
            r#"{"specversion":"1.0","id":"","source":"/s","type":"t"}"#.into(),
            "invalid-attribute",
            Some("id"),
        ),
        (
            "numeric id",
            r#"{"specversion":"1.0","id":1,"source":"/s","type":"t"}"#.into(),
            "invalid-attribute",
            Some("id"),
        ),
        (
            "empty source",
            r#"{"specversion":"1.0","id":"1","source":"","type":"t"}"#.into(),
            "invalid-attribute",
            Some("source"),
        ),
        (
            "source not a URI-reference",
            r#"{"specversion":"1.0","id":"1","source":"a b","type":"t"}"#.into(),
            "invalid-attribute",
            Some("source"),
        ),
        (
            "empty type",
            r#"{"specversion":"1.0","id":"1","source":"/s","type":""}"#.into(),
            "invalid-attribute",
            Some("type"),
        ),
        (
            "no type",
            r#"{"specversion":"1.0","id":"1","source":"/s"}"#.into(),
            "missing-attribute",
            Some("type"),
        ),
        ("empty subject", format!(r#"{{{OK},"subject":""}}"#), "invalid-attribute", Some("subject")),
        (
            "relative dataschema",
            format!(r#"{{{OK},"dataschema":"/schema"}}"#),
            "invalid-attribute",
            Some("dataschema"),
        ),
        (
            "dataschema with a fragment",
            format!(r#"{{{OK},"dataschema":"https://x/s#a"}}"#),
            "invalid-attribute",
            Some("dataschema"),
        ),
        (
            "invalid datacontenttype",
            format!(r#"{{{OK},"datacontenttype":"json"}}"#),
            "invalid-attribute",
            Some("datacontenttype"),
        ),
        (
            "time without offset",
            format!(r#"{{{OK},"time":"2026-12-06T09:30:00"}}"#),
            "invalid-attribute",
            Some("time"),
        ),
        (
            "time on February 30",
            format!(r#"{{{OK},"time":"2026-02-30T09:30:00Z"}}"#),
            "invalid-attribute",
            Some("time"),
        ),
        ("time a number", format!(r#"{{{OK},"time":1765013400}}"#), "invalid-attribute", Some("time")),
        ("upper-case extension", format!(r#"{{{OK},"Ext":"x"}}"#), "invalid-name", Some("Ext")),
        ("extension with underscore", format!(r#"{{{OK},"my_ext":"x"}}"#), "invalid-name", Some("my_ext")),
        ("extension an object", format!(r#"{{{OK},"ext":{{}}}}"#), "invalid-attribute", Some("ext")),
        ("extension an array", format!(r#"{{{OK},"ext":[1]}}"#), "invalid-attribute", Some("ext")),
        ("extension a fraction", format!(r#"{{{OK},"ext":1.5}}"#), "invalid-attribute", Some("ext")),
        (
            "extension 1.0 is not an Integer",
            format!(r#"{{{OK},"ext":1.0}}"#),
            "invalid-attribute",
            Some("ext"),
        ),
        (
            "extension 1e2 is not an Integer",
            format!(r#"{{{OK},"ext":1e2}}"#),
            "invalid-attribute",
            Some("ext"),
        ),
        ("extension above i32", format!(r#"{{{OK},"ext":2147483648}}"#), "invalid-attribute", Some("ext")),
        ("extension below i32", format!(r#"{{{OK},"ext":-2147483649}}"#), "invalid-attribute", Some("ext")),
        ("duplicate attribute", format!(r#"{{{OK},"id":"2"}}"#), "duplicate-attribute", Some("id")),
        (
            "duplicate extension",
            format!(r#"{{{OK},"ext":"a","ext":"b"}}"#),
            "duplicate-attribute",
            Some("ext"),
        ),
        (
            "data and data_base64",
            format!(r#"{{{OK},"data":"a","data_base64":"YQ=="}}"#),
            "invalid-attribute",
            Some("data"),
        ),
        (
            "data_base64 not padded",
            format!(r#"{{{OK},"data_base64":"YQ"}}"#),
            "invalid-attribute",
            Some("data_base64"),
        ),
        (
            "data_base64 a number",
            format!(r#"{{{OK},"data_base64":1}}"#),
            "invalid-attribute",
            Some("data_base64"),
        ),
        (
            "JSON data with a non-JSON type",
            format!(r#"{{{OK},"datacontenttype":"text/plain","data":{{"a":1}}}}"#),
            "invalid-attribute",
            Some("data"),
        ),
        (
            "U+2028 is allowed, but not a control",
            format!(r#"{{{OK},"subject":"a\u0007"}}"#),
            "invalid-attribute",
            Some("subject"),
        ),
        ("lone surrogate", format!(r#"{{{OK},"subject":"\ud800"}}"#), "malformed", None),
        ("noncharacter", format!(r#"{{{OK},"subject":"￾"}}"#), "invalid-attribute", Some("subject")),
    ];
    for (label, input, code, attribute) in cases {
        check(label, json::from_slice(input.as_bytes()), code, *attribute);
    }
}

#[test]
fn json_batch() {
    let r = json::batch_from_slice(format!(r#"[{{{OK}}},{{"id":"2"}}]"#).as_bytes()).unwrap_err();
    assert_eq!((r.code(), r.attribute()), ("missing-attribute", Some("specversion")));
    assert!(matches!(r, Refusal::InBatch { index: 1, .. }), "{r}");
    assert_eq!(json::batch_from_slice(format!("{{{OK}}}").as_bytes()).unwrap_err().code(), "malformed");
}

#[test]
fn http_binary_mode() {
    let base = [("ce-specversion", "1.0"), ("ce-id", "1"), ("ce-source", "/s"), ("ce-type", "t")];
    let with = |extra: &[(&'static str, &'static str)]| {
        let mut h = base.to_vec();
        h.extend_from_slice(extra);
        http::read(&h, b"")
    };
    check("no headers", http::read(&[] as &[(&str, &str)], b""), "not-a-cloudevent", None);
    check("ce-data header", with(&[("ce-data", "x")]), "invalid-name", Some("data"));
    check("ce-data_base64 header", with(&[("ce-data_base64", "eA==")]), "invalid-name", Some("data_base64"));
    check(
        "ce-datacontenttype header",
        with(&[("ce-datacontenttype", "text/plain")]),
        "invalid-attribute",
        Some("datacontenttype"),
    );
    check("duplicate header", with(&[("ce-id", "2")]), "duplicate-attribute", Some("id"));
    check("duplicate header, other case", with(&[("CE-ID", "1")]), "duplicate-attribute", Some("id"));
    // HTTP header names are case-insensitive, so `ce-myExt` is `myext` [HTTP §3.1.3].
    assert!(with(&[("ce-myExt", "x")]).unwrap().extension("myext").is_some());
    check("extension with underscore", with(&[("ce-my_ext", "x")]), "invalid-name", Some("my_ext"));
    check("invalid percent-encoding", with(&[("ce-subject", "a%zz")]), "invalid-attribute", Some("subject"));
    check(
        "percent-encoded invalid UTF-8",
        with(&[("ce-subject", "%FF")]),
        "invalid-attribute",
        Some("subject"),
    );
    check(
        "percent-encoded overlong UTF-8",
        with(&[("ce-subject", "%C0%AF")]),
        "invalid-attribute",
        Some("subject"),
    );
    check("percent-encoded CR LF", with(&[("ce-subject", "a%0D%0Ab")]), "invalid-attribute", Some("subject"));
    check(
        "specversion 0.3",
        http::read(&[("ce-specversion", "0.3")], b""),
        "unsupported-version",
        Some("specversion"),
    );
    check(
        "invalid content-type",
        with(&[("content-type", "json")]),
        "invalid-attribute",
        Some("datacontenttype"),
    );

    let raw: [(&str, &[u8]); 5] = [
        ("ce-specversion", b"1.0"),
        ("ce-id", b"1"),
        ("ce-source", b"/s"),
        ("ce-type", b"t"),
        ("ce-subject", b"\xC0\xAF"),
    ];
    check("raw overlong UTF-8", http::read(&raw, b""), "invalid-attribute", Some("subject"));
}

#[test]
fn http_structured_mode() {
    let ct = ("content-type", "application/cloudevents+json");
    let body = format!("{{{OK}}}");
    check(
        "unknown format",
        http::read(&[("content-type", "application/cloudevents+xml")], b"<e/>"),
        "malformed",
        None,
    );
    check(
        "ce- header disagrees with the body",
        http::read(&[ct, ("ce-id", "2")], body.as_bytes()),
        "invalid-attribute",
        Some("id"),
    );
    assert!(http::read(&[ct, ("ce-id", "1")], body.as_bytes()).is_ok(), "an agreeing header is fine");
    check(
        "batch where one event was expected",
        http::read(&[("content-type", "application/cloudevents-batch+json")], b"[]"),
        "unsolicited-batch",
        None,
    );
    // A receiver that asked for batches also takes a single event, as a batch of one.
    assert_eq!(http::read_batch(&[ct], body.as_bytes()).unwrap().len(), 1);
}

#[test]
fn kafka() {
    let base: [(&str, &[u8]); 4] =
        [("ce_specversion", b"1.0"), ("ce_id", b"1"), ("ce_source", b"/s"), ("ce_type", b"t")];
    let with = |name: &'static str, value: &'static [u8]| {
        let mut h = base.to_vec();
        h.push((name, value));
        kafka::read(&h, None)
    };
    check("no headers", kafka::read(&[] as &[(&str, &[u8])], None), "not-a-cloudevent", None);
    check("ce_data header", with("ce_data", b"x"), "invalid-name", Some("data"));
    // Kafka header names are case-sensitive: `CE_ID` is not a CloudEvents header.
    assert_eq!(with("CE_ID", b"2").unwrap().id(), "1");
    check("duplicate header", with("ce_id", b"2"), "duplicate-attribute", Some("id"));
    check("invalid UTF-8", with("ce_subject", b"\xFF"), "invalid-attribute", Some("subject"));
    // Kafka header values are raw UTF-8: `%20` stays `%20` [KAFKA §3.2.3].
    assert_eq!(with("ce_subject", b"a%20b").unwrap().subject(), Some("a%20b"));
}

#[test]
fn builder() {
    let r = |b: cloudevents_kit::EventBuilder| b.build();
    check("empty id", r(Event::builder("", "/s", "t")), "invalid-attribute", Some("id"));
    check(
        "text data with JSON type",
        r(Event::builder("1", "/s", "t").datacontenttype("application/json").data(Data::text("x"))),
        "invalid-attribute",
        Some("data"),
    );
    check(
        "text data without a type",
        r(Event::builder("1", "/s", "t").data(Data::text("x"))),
        "invalid-attribute",
        Some("data"),
    );
    check(
        "JSON data with a non-JSON type",
        r(Event::builder("1", "/s", "t").datacontenttype("text/plain").data(Data::json(&1).unwrap())),
        "invalid-attribute",
        Some("data"),
    );
    check(
        "core name as extension",
        r(Event::builder("1", "/s", "t").extension("id", "x")),
        "invalid-name",
        Some("id"),
    );
    check(
        "data as extension",
        r(Event::builder("1", "/s", "t").extension("data", "x")),
        "invalid-name",
        Some("data"),
    );
    check(
        "invalid time",
        r(Event::builder("1", "/s", "t").time("yesterday")),
        "invalid-attribute",
        Some("time"),
    );
    check(
        "CR LF in a value",
        r(Event::builder("1", "/s", "t").subject("a\r\nb")),
        "invalid-attribute",
        Some("subject"),
    );
    // A typed setter refuses what its accessor would refuse [W3C Trace Context §3.2].
    check(
        "typed traceparent",
        r(Event::builder("1", "/s", "t").traceparent("00-xyz")),
        "invalid-attribute",
        Some("traceparent"),
    );
    check(
        "authid without authtype",
        r(Event::builder("1", "/s", "t").authid("u1")),
        "missing-attribute",
        Some("authtype"),
    );
}

/// Reading never fails on an extension's own rule: the event exists and the typed
/// accessor reports it. A receiver ignores a `traceparent` it cannot parse and starts a
/// new trace [W3C Trace Context §3.2].
#[test]
fn readers_do_not_apply_extension_rules() {
    // (attribute, JSON text, header text)
    let bad = [
        ("traceparent", "00-xyz", "00-xyz"),
        ("authid", "u1", "u1"),
        ("dataregulation", "GD PR", "GD%20PR"),
        ("dataref", "a b", "a%20b"),
    ];
    let mut body = format!(r#"{OK},"dataclassification":"internal""#);
    let names: Vec<String> = bad.iter().map(|(n, ..)| format!("ce-{n}")).collect();
    let mut headers = vec![
        ("ce-specversion", "1.0"),
        ("ce-id", "1"),
        ("ce-source", "/s"),
        ("ce-type", "t"),
        ("ce-dataclassification", "internal"),
    ];
    for ((name, text, header_text), header) in bad.iter().zip(&names) {
        let _ = write!(body, r#","{name}":"{text}""#);
        headers.push((header, header_text));
    }
    let json = json::from_slice(format!("{{{body}}}").as_bytes()).unwrap();
    let binary = http::read(&headers, b"").unwrap();
    for e in [&json, &binary] {
        assert_eq!(e.traceparent(), None);
        assert_eq!(e.extension("traceparent").and_then(|v| v.as_str()), Some("00-xyz"));
        assert_eq!(e.auth().unwrap_err().attribute(), Some("authtype"));
        assert_eq!(e.classification().unwrap_err().attribute(), Some("dataregulation"));
        assert_eq!(e.dataref().unwrap_err().attribute(), Some("dataref"));
        // Read back into a builder, nothing is checked until a typed setter runs.
        assert!(e.clone().into_builder().subject("s").build().is_ok());
    }
    assert_eq!(json, binary);
}
