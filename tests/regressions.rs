//! One test per conformance bug found in a peer SDK or broker, named by project and
//! issue, so this crate cannot grow the same bug.
//!
//! The bugs cluster around reserved headers, duplicates and header encoding.
#![cfg(feature = "json")]

use cloudevents_kit::{Data, DataKind, Event, Value, filter::Filters, http, json};

const BASE: [(&str, &str); 4] =
    [("ce-specversion", "1.0"), ("ce-id", "1"), ("ce-source", "/s"), ("ce-type", "t")];

fn binary(extra: &[(&'static str, &'static str)], body: &[u8]) -> Result<Event, cloudevents_kit::Refusal> {
    let mut h = BASE.to_vec();
    h.extend_from_slice(extra);
    http::read(&h, body)
}

#[test]
fn sdk_rust_324_ce_data_header_is_refused() {
    for name in ["ce-data", "ce-data_base64"] {
        assert_eq!(binary(&[(name, "x")], b"").unwrap_err().code(), "invalid-name", "{name}");
    }
}

#[test]
fn sdk_rust_317_header_values_are_percent_encoded() {
    let e = Event::builder("1", "/s", "t").subject("Euro €😀").build().unwrap();
    let m = http::binary(&e);
    assert_eq!(m.header("ce-subject"), Some("Euro%20%E2%82%AC%F0%9F%98%80"));
    assert_eq!(http::read(&m.headers, &m.body).unwrap().subject(), Some("Euro €😀"));
}

#[test]
fn sdk_rust_316_batch_content_type_is_not_structured() {
    let one = br#"{"specversion":"1.0","id":"1","source":"/s","type":"t"}"#;
    let batch = [&b"["[..], one, b"]"].concat();
    let r = http::read(&[("content-type", "application/cloudevents-batch+json")], &batch).unwrap_err();
    assert_eq!(r.code(), "unsolicited-batch");
    assert_eq!(
        http::read_batch(&[("content-type", "application/cloudevents-batch+json")], &batch).unwrap().len(),
        1
    );
    assert!(http::read(&[("Content-Type", "APPLICATION/CloudEvents+JSON; charset=utf-8")], one).is_ok());
}

#[test]
fn sdk_rust_291_json_suffix_with_parameters() {
    let e = Event::builder("1", "/s", "t")
        .datacontenttype("application/vnd.x+json; charset=utf-8")
        .data(Data::binary(&br#"{"a":1}"#[..]))
        .build()
        .unwrap();
    let out = String::from_utf8(json::to_vec(&e)).unwrap();
    assert!(out.ends_with(r#""data":{"a":1}}"#), "{out}");
}

#[test]
fn sdk_rust_extension_names_are_validated() {
    for name in ["partition_key", "Id", "data", "id", ""] {
        let r = Event::builder("1", "/s", "t").extension(name, "x").build().unwrap_err();
        assert_eq!(r.code(), "invalid-name", "{name}");
    }
}

#[test]
fn sdk_go_670_long_names_are_accepted() {
    let name = "abcdefghijklmnopqrstuvwxyz0123";
    let body = format!(r#"{{"specversion":"1.0","id":"1","source":"/s","type":"t","{name}":"x"}}"#);
    assert!(json::from_slice(body.as_bytes()).unwrap().extension(name).is_some());
}

#[test]
fn sdk_go_1345_fractional_integer_is_refused() {
    let body = br#"{"specversion":"1.0","id":"1","source":"/s","type":"t","n":1.5}"#;
    let r = json::from_slice(body).unwrap_err();
    assert_eq!((r.code(), r.attribute()), ("invalid-attribute", Some("n")));
}

#[test]
fn sdk_go_1387_null_datacontenttype_is_unset() {
    let body = br#"{"specversion":"1.0","id":"1","source":"/s","type":"t","datacontenttype":null}"#;
    assert_eq!(json::from_slice(body).unwrap().datacontenttype(), None);
}

#[test]
fn sdk_go_760_relative_source_is_validated() {
    assert_eq!(binary(&[], b"").map(|e| e.source().to_owned()).as_deref(), Ok("/s"));
    assert!(Event::builder("1", "/sensors/tn-1", "t").build().is_ok());
    for bad in ["a b", "http://["] {
        let r = Event::builder("1", bad, "t").build().unwrap_err();
        assert_eq!((r.code(), r.attribute()), ("invalid-attribute", Some("source")), "{bad}");
    }
}

#[test]
fn sdk_go_1375_duplicate_header_is_refused() {
    let r = binary(&[("ce-id", "2")], b"").unwrap_err();
    assert_eq!((r.code(), r.attribute()), ("duplicate-attribute", Some("id")));
}

#[test]
fn sdk_js_643_data_base64_is_bytes() {
    let body = br#"{"specversion":"1.0","id":"1","source":"/s","type":"t","data_base64":"AP8="}"#;
    let e = json::from_slice(body).unwrap();
    assert_eq!(e.data().unwrap().as_bytes(), [0x00, 0xFF]);
    assert_eq!(e.data().unwrap().kind(), DataKind::Binary);
}

#[test]
fn knative_invalid_filter_is_not_skipped() {
    let r = Filters::parse(r#"[{"exact":{"type":""}}]"#).unwrap_err();
    assert_eq!(r.code(), "invalid-filter");
}

#[test]
fn knative_time_filter_sees_the_sent_text() {
    let e = Event::builder("1", "/s", "t").time("2026-01-01T00:00:00.000Z").build().unwrap();
    assert!(Filters::parse(r#"[{"exact":{"time":"2026-01-01T00:00:00.000Z"}}]"#).unwrap().matches(&e));
    // The same instant written differently is a different string.
    assert!(!Filters::parse(r#"[{"exact":{"time":"2026-01-01T00:00:00Z"}}]"#).unwrap().matches(&e));
}

#[test]
fn integer_extension_is_typed_on_every_binding() {
    let e = Event::builder("1", "/s", "t").extension("n", 42).build().unwrap();
    let m = http::binary(&e);
    assert_eq!(m.header("ce-n"), Some("42"));
    // A binding carries every attribute as a string; equality is by canonical string.
    let back = http::read(&m.headers, &m.body).unwrap();
    assert_eq!(back.extension("n"), Some(&Value::String("42".into())));
    assert_eq!(back, e);
}

/// `serde_json`'s `RawValue` marker nested past the depth limit [RUSTSEC-2026-0650].
fn rustsec_2026_0650(layers: usize) -> String {
    let mut nested = "1".to_string();
    for _ in 0..layers {
        let text = format!("{}{nested}{}", "[".repeat(120), "]".repeat(120))
            .replace('\\', "\\u005c")
            .replace('"', "\\u0022");
        nested = format!(r#"{{"$serde_json::private::RawValue":"{text}"}}"#);
    }
    nested
}

#[test]
fn rustsec_2026_0650_a_filter_list_cannot_overflow_the_stack() {
    use cloudevents_kit::filter::Filter;
    let payload = rustsec_2026_0650(400);
    assert!(Filters::parse(&format!("[{payload}]")).is_err());
    assert!(Filter::parse(&payload).is_err());
    assert!(serde_json::from_str::<Filters>(&format!("[{payload}]")).is_err());
}

#[test]
fn rustsec_2026_0650_event_data_cannot_overflow_the_stack() {
    let body = format!(
        r#"{{"specversion":"1.0","id":"1","source":"/s","type":"t","data":{}}}"#,
        rustsec_2026_0650(200)
    );
    if let Ok(e) = json::from_slice(body.as_bytes()) {
        assert!(e.data_as::<serde_json::Value>().is_err());
    }
    assert!(serde_json::from_str::<Event>(&body).is_err());
}

#[test]
fn rustsec_2026_0649_raw_value_from_a_map_is_read_again() {
    let smuggled = r#"{"specversion":"1.0","id":"1","source":"/s","type":"t"},"x":1"#;
    let value = serde_json::json!({ "$serde_json::private::RawValue": smuggled });
    assert!(serde_json::from_value::<Event>(value).is_err());
    let value = serde_json::json!({ "specversion": "1.0", "id": "1", "source": "/s", "type": "t" });
    assert_eq!(serde_json::from_value::<Event>(value).unwrap().id(), "1");
}
