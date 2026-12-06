//! Every binding writes what every binding reads: the JSON format, HTTP binary and
//! structured mode, Kafka binary and structured mode, and transcoding between them.
//!
//! Written header values are visible ASCII; transcoding keeps the data bytes and the
//! `time` text.
#![cfg(feature = "json")]

use cloudevents_kit::{Data, Event, Timestamp, Value, http, json, kafka};

/// Every way out and back in.
fn all_trips(e: &Event) -> Vec<(&'static str, Event)> {
    let m = http::binary(e);
    let s = http::structured(e);
    let kb = kafka::binary(e, kafka::Key::None).unwrap();
    let ks = kafka::structured(e, kafka::Key::None).unwrap();
    vec![
        ("json", json::from_slice(&json::to_vec(e)).unwrap()),
        ("http binary", http::read(&m.headers, &m.body).unwrap()),
        ("http structured", http::read(&s.headers, &s.body).unwrap()),
        (
            "http batch",
            http::read_batch(
                &http::batch(core::slice::from_ref(e)).headers,
                &http::batch(core::slice::from_ref(e)).body,
            )
            .unwrap()
            .remove(0),
        ),
        ("kafka binary", kafka::read(&kb.headers, kb.value.as_deref()).unwrap()),
        ("kafka structured", kafka::read(&ks.headers, ks.value.as_deref()).unwrap()),
    ]
}

fn assert_trips(e: &Event) {
    for (how, back) in all_trips(e) {
        assert_eq!(&back, e, "{how}");
        assert_eq!(back.data().map(Data::as_bytes), e.data().map(Data::as_bytes), "{how}: data bytes");
        assert_eq!(back.time().map(Timestamp::as_str), e.time().map(Timestamp::as_str), "{how}: time text");
    }
}

#[test]
fn every_data_kind() {
    let b = || Event::builder("1", "/s", "t");
    assert_trips(&b().build().unwrap());
    assert_trips(&b().data(Data::json(&serde_json::json!({"a": [1, 2.5, null]})).unwrap()).build().unwrap());
    assert_trips(
        &b().datacontenttype("application/json").data(Data::json_text(" [1] ").unwrap()).build().unwrap(),
    );
    assert_trips(
        &b().datacontenttype("text/plain; charset=utf-8").data(Data::text("héllo\n")).build().unwrap(),
    );
    assert_trips(
        &b().datacontenttype("application/octet-stream")
            .data(Data::binary(vec![0, 159, 255]))
            .build()
            .unwrap(),
    );
    // Bytes that happen to be JSON, declared as JSON, are embedded and come back equal.
    assert_trips(
        &b().datacontenttype("application/cloudevents-like+json")
            .data(Data::binary(&b"{\"x\":1}"[..]))
            .build()
            .unwrap(),
    );
    // Bytes declared as JSON that are not JSON go as data_base64.
    assert_trips(&b().datacontenttype("application/json").data(Data::binary(&b"{oops"[..])).build().unwrap());
}

#[test]
fn every_attribute_type() {
    let e = Event::builder("A-1", "https://example.com/a?b=c", "com.example.t")
        .subject("a/b c")
        .dataschema("urn:example:schema")
        .time("2026-12-06T10:00:00.120+01:00")
        .extension("flag", true)
        .extension("count", -7)
        .extension("blob", Value::Binary(vec![1, 2, 3].into()))
        .extension("link", Value::uri("https://example.com/x").unwrap())
        .extension("rel", Value::uri_ref("../x").unwrap())
        .extension("when", Value::Timestamp(Timestamp::parse("1985-04-12T23:20:50.52Z").unwrap()))
        .extension("text", "Euro €😀 \"quoted\" 100%")
        .build()
        .unwrap();
    assert_trips(&e);
}

#[test]
fn time_text_is_kept() {
    for t in [
        "2026-12-06T10:00:00+01:00",
        "2026-12-06T09:00:00.000Z",
        "2026-12-06t09:00:00z",
        "2016-12-31T23:59:60Z",
    ] {
        let e = Event::builder("1", "/s", "t").time(t).build().unwrap();
        assert_eq!(e.time().unwrap().as_str(), t);
        assert_trips(&e);
    }
    let a = Event::builder("1", "/s", "t").time("2026-12-06T10:00:00+01:00").build().unwrap();
    let b = Event::builder("1", "/s", "t").time("2026-12-06T09:00:00.000Z").build().unwrap();
    assert_eq!(a, b, "the same instant");
}

#[test]
fn header_values_are_visible_ascii() {
    let e = Event::builder("id with space", "/s?q=%22x%22", "t")
        .subject("Euro €😀 \"quoted\" 100% \u{2028}")
        .extension("text", "tab-free but ä ö ü")
        .build()
        .unwrap();
    let m = http::binary(&e);
    for (name, value) in &m.headers {
        if name.starts_with("ce-") {
            assert!(value.bytes().all(|b| (0x21..=0x7E).contains(&b)), "{name}: {value:?}");
            assert!(!value.contains('"'), "{name}: {value:?}");
        }
    }
    assert_eq!(http::read(&m.headers, &m.body).unwrap(), e);
}

#[test]
fn control_characters_never_reach_a_header() {
    for bad in ["a\rb", "a\nb", "a\0b", "a\u{7f}b", "a\u{85}b"] {
        assert!(Event::builder("1", "/s", "t").subject(bad).build().is_err(), "{bad:?}");
    }
}

#[test]
fn kafka_keys() {
    let e = Event::builder("1", "/s", "t").partitionkey("p-1").build().unwrap();
    assert_eq!(kafka::binary(&e, kafka::Key::PartitionKey).unwrap().key.as_deref(), Some(&b"p-1"[..]));
    assert_eq!(kafka::structured(&e, kafka::Key::Given(b"k")).unwrap().key.as_deref(), Some(&b"k"[..]));
    assert_eq!(kafka::binary(&e, kafka::Key::None).unwrap().key, None);
    let none = Event::builder("1", "/s", "t").build().unwrap();
    let r = kafka::binary(&none, kafka::Key::PartitionKey).unwrap_err();
    assert_eq!((r.code(), r.attribute()), ("missing-attribute", Some("partitionkey")));
    // Kafka header values are raw UTF-8, not percent-encoded [KAFKA §3.2.3].
    let u = Event::builder("1", "/s", "t").subject("ä b").build().unwrap();
    let r = kafka::binary(&u, kafka::Key::None).unwrap();
    assert!(r.headers.iter().any(|(n, v)| n == "ce_subject" && v == "ä b".as_bytes()));
}

#[test]
fn transcoding_keeps_data_and_time() {
    let headers = [
        ("ce-specversion", "1.0"),
        ("ce-id", "1"),
        ("ce-source", "/s"),
        ("ce-type", "t"),
        ("ce-time", "2026-12-06T10:00:00.5+01:00"),
        ("content-type", "application/xml"),
    ];
    let body = b"<a>\xC3\xA4</a>";
    let e = http::read(&headers, body).unwrap();
    let k = kafka::binary(&e, kafka::Key::None).unwrap();
    let e2 = kafka::read(&k.headers, k.value.as_deref()).unwrap();
    let ks = kafka::structured(&e2, kafka::Key::None).unwrap();
    let e3 = kafka::read(&ks.headers, ks.value.as_deref()).unwrap();
    let s = http::structured(&e3);
    let e4 = http::read(&s.headers, &s.body).unwrap();
    assert_eq!(e4, e);
    assert_eq!(e4.data().unwrap().as_bytes(), body);
    assert_eq!(e4.time().unwrap().as_str(), "2026-12-06T10:00:00.5+01:00");
}

#[test]
fn json_data_without_content_type_gets_application_json_in_a_binding() {
    let e = Event::builder("1", "/s", "t").data(Data::json(&[1, 2]).unwrap()).build().unwrap();
    assert_eq!(e.datacontenttype(), None);
    assert_eq!(http::binary(&e).header("content-type"), Some("application/json"));
    assert_trips(&e);
}

#[test]
fn into_builder_keeps_everything() {
    let e = Event::builder("1", "/s", "t")
        .datacontenttype("text/plain")
        .data(Data::text("x"))
        .extension("n", 1)
        .build()
        .unwrap();
    let again = e.clone().into_builder().subject("s").build().unwrap();
    assert_eq!(again.data(), e.data());
    assert_eq!(again.extension("n"), Some(&Value::Integer(1)));
    assert_eq!(again.into_builder().remove("subject").build().unwrap(), e);
}

#[test]
fn empty_data_with_a_content_type() {
    // HTTP binary mode tells empty data from no data by the content type.
    let e =
        Event::builder("1", "/s", "t").datacontenttype("text/plain").data(Data::text("")).build().unwrap();
    assert_trips(&e);
    let none = Event::builder("1", "/s", "t").build().unwrap();
    let m = http::binary(&none);
    assert!(http::read(&m.headers, &m.body).unwrap().data().is_none());
}

/// An `Event` is a field of any `serde_json` document, written and read as the JSON
/// format, and a refusal is the deserializer's error.
#[test]
fn serde_embeds_the_json_format() {
    #[derive(serde::Serialize, serde::Deserialize, PartialEq, Debug)]
    struct Envelope {
        attempt: u32,
        event: Event,
    }
    let event = Event::builder("1", "/meters/7", "com.example.reading")
        .time("2026-12-06T09:30:00.12+01:00")
        .data(Data::json(r#"{"kwh":230.1}"#).unwrap())
        .build()
        .unwrap();
    let text = serde_json::to_string(&Envelope { attempt: 2, event: event.clone() }).unwrap();
    assert!(text.contains(&String::from_utf8(json::to_vec(&event)).unwrap()));
    let back: Envelope = serde_json::from_str(&text).unwrap();
    assert_eq!(back.event, event);
    assert_eq!(back.event.time().unwrap().as_str(), "2026-12-06T09:30:00.12+01:00");

    let bad = r#"{"attempt":1,"event":{"specversion":"1.0","id":"","source":"/s","type":"t"}}"#;
    let e = serde_json::from_str::<Envelope>(bad).unwrap_err().to_string();
    assert!(e.contains("id"), "{e}");
}
