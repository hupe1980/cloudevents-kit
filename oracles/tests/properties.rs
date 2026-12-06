//! Properties over generated events: every format and binding round trips with `==`,
//! and a single-byte mutation of a serialised event never panics.

mod common;

use cloudevents_kit::{
    Event, http, json,
    kafka::{self, Key},
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig { cases: 512, failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn json_round_trip(e in common::event()) {
        prop_assert_eq!(json::from_slice(&json::to_vec(&e)).unwrap(), e);
    }

    #[test]
    fn http_structured_round_trip(e in common::event()) {
        let m = http::structured(&e);
        prop_assert_eq!(http::read(&m.headers, &m.body).unwrap(), e);
    }

    #[test]
    fn http_binary_round_trip(e in common::event()) {
        // An empty body without Content-Type is no data: HTTP cannot tell "no data" from
        // empty data of unknown type, so empty data without a content type cannot
        // survive binary mode. Inherent to the binding [HTTP §3.1], not a bug.
        prop_assume!(!(e.datacontenttype().is_none() && e.data().is_some_and(|d| d.is_empty())));
        let m = http::binary(&e);
        prop_assert_eq!(http::read(&m.headers, &m.body).unwrap(), e);
    }

    #[test]
    fn kafka_binary_round_trip(e in common::event()) {
        let r = kafka::binary(&e, Key::None).unwrap();
        prop_assert_eq!(kafka::read(&r.headers, r.value.as_deref()).unwrap(), e);
    }

    #[test]
    fn kafka_structured_round_trip(e in common::event()) {
        let r = kafka::structured(&e, Key::None).unwrap();
        prop_assert_eq!(kafka::read(&r.headers, r.value.as_deref()).unwrap(), e);
    }

    #[test]
    fn json_byte_mutation_never_panics(e in common::event(), at in any::<prop::sample::Index>(), byte in any::<u8>()) {
        let mut bytes = json::to_vec(&e);
        let i = at.index(bytes.len());
        bytes[i] = byte;
        if let Ok(read) = json::from_slice(&bytes) {
            // Whatever is accepted is a checked event: it round trips too.
            prop_assert_eq!(json::from_slice(&json::to_vec(&read)).unwrap(), read);
        }
    }

    #[test]
    fn http_header_byte_mutation_never_panics(
        e in common::event(),
        header in any::<prop::sample::Index>(),
        at in any::<prop::sample::Index>(),
        byte in any::<u8>(),
    ) {
        let m = http::binary(&e);
        let mut headers: Vec<(String, Vec<u8>)> =
            m.headers.into_iter().map(|(n, v)| (n, v.into_bytes())).collect();
        let h = header.index(headers.len());
        let value = &mut headers[h].1;
        if !value.is_empty() {
            let i = at.index(value.len());
            value[i] = byte;
        }
        if let Ok(read) = http::read(&headers, &m.body) {
            let again = http::binary(&read);
            prop_assert_eq!(http::read(&again.headers, &again.body).ok(), Some(read));
        }
    }

    #[test]
    fn kafka_header_byte_mutation_never_panics(
        e in common::event(),
        header in any::<prop::sample::Index>(),
        at in any::<prop::sample::Index>(),
        byte in any::<u8>(),
    ) {
        let mut r = kafka::binary(&e, Key::None).unwrap();
        let h = header.index(r.headers.len());
        let value = &mut r.headers[h].1;
        if !value.is_empty() {
            let i = at.index(value.len());
            value[i] = byte;
        }
        let _ = kafka::read(&r.headers, r.value.as_deref());
    }
}

/// Every byte position and a handful of replacement bytes, on one rich event: a
/// deterministic complement to the random mutations.
#[test]
fn exhaustive_positions_on_one_event() {
    let e = Event::builder("A234-1234-1234", "https://example.com/s?q=1", "com.example.t")
        .datacontenttype("application/json")
        .dataschema("https://example.com/schema.json")
        .subject("Euro € 😀")
        .time("2018-04-05T17:31:00.5+02:00")
        .extension("b", true)
        .extension("i", -7)
        .extension("bin", &[0u8, 255][..])
        .data(cloudevents_kit::Data::json_text(r#"{"a":[1,"x",null]}"#).unwrap())
        .build()
        .unwrap();
    let original = json::to_vec(&e);
    for i in 0..original.len() {
        for byte in [0u8, b'"', b'\\', b'{', b'}', b',', b':', b'0', b'a', b'Z', b' ', 0x7f, 0x80, 0xc3, 0xff]
        {
            let mut bytes = original.clone();
            bytes[i] = byte;
            let _ = json::from_slice(&bytes);
        }
        let mut deleted = original.clone();
        deleted.remove(i);
        let _ = json::from_slice(&deleted);
    }
}
