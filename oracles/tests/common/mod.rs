//! Proptest strategies shared by the oracle tests.

#![allow(dead_code)]

use cloudevents_kit::{Data, Event, EventBuilder, Timestamp, Value};
use proptest::prelude::*;

/// A CloudEvents String: no control characters, noncharacters or surrogates (`\PC`
/// excludes all of Unicode category C, a superset of those).
pub fn ce_string(min: usize, max: usize) -> impl Strategy<Value = String> {
    proptest::string::string_regex(&format!("\\PC{{{min},{max}}}")).unwrap()
}

/// URI-references, RFC 3986 §4.1, of several shapes.
pub fn uri_reference() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("/sensors/tn-1".to_owned()),
        Just("https://github.com/cloudevents".to_owned()),
        Just("mailto:cncf-wg-serverless@lists.cncf.io".to_owned()),
        Just("urn:uuid:6e8bc430-9c3a-11d9-9669-0800200c9a66".to_owned()),
        Just("1-555-123-4567".to_owned()),
        Just("http://[::1]:8080/a?b#c".to_owned()),
        // A non-empty first segment: `//` would start an authority.
        "/[A-Za-z0-9._~!$&'()*+,;=:@-]{1,6}(/[A-Za-z0-9._~!$&'()*+,;=:@-]{0,6}){0,2}(\\?[a-z=&]{0,6})?",
        "[a-z][a-z0-9+.-]{0,5}://[a-z0-9.-]{1,10}(:[0-9]{1,5})?(/[a-z0-9%]{0,6}){0,2}",
    ]
    .prop_filter("percent triplets", |s| percent_ok(s))
}

/// Absolute URIs without fragment, RFC 3986 §4.3.
pub fn absolute_uri() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("https://example.com/schemas/v1.json".to_owned()),
        Just("urn:example:schema".to_owned()),
        "[a-z][a-z0-9+.-]{0,5}:[a-z0-9/._~-]{0,10}",
        "https://[a-z0-9.-]{1,10}(/[a-z0-9]{0,6}){0,2}(\\?[a-z=]{0,6})?",
    ]
}

fn percent_ok(s: &str) -> bool {
    let b = s.as_bytes();
    b.iter().enumerate().all(|(i, &c)| {
        c != b'%'
            || (b.get(i + 1).is_some_and(u8::is_ascii_hexdigit)
                && b.get(i + 2).is_some_and(u8::is_ascii_hexdigit))
    })
}

/// RFC 3339 timestamps: made from an instant, or text with fractions and offsets.
pub fn timestamp() -> impl Strategy<Value = Timestamp> {
    prop_oneof![
        (-62_167_219_200i64..=253_402_300_799, 0u32..1_000_000_000)
            .prop_map(|(s, n)| Timestamp::from_unix(s, n).unwrap()),
        "[0-9]{4}-(0[1-9]|1[0-2])-(0[1-9]|1[0-9]|2[0-8])T([01][0-9]|2[0-3]):[0-5][0-9]:[0-5][0-9](\\.[0-9]{1,9})?(Z|[+-]([01][0-9]|2[0-3]):[0-5][0-9])"
            .prop_filter_map("in range", |t| Timestamp::parse(&t).ok()),
    ]
}

/// An extension name: valid, not a core attribute, not `data`.
pub fn extension_name() -> impl Strategy<Value = String> {
    "[a-z0-9]{1,12}".prop_filter("not reserved", |n| {
        !matches!(
            n.as_str(),
            "id" | "source"
                | "specversion"
                | "type"
                | "datacontenttype"
                | "dataschema"
                | "subject"
                | "time"
                | "data"
        )
    })
}

pub fn extension_value() -> impl Strategy<Value = Value> {
    prop_oneof![
        any::<bool>().prop_map(Value::Boolean),
        any::<i32>().prop_map(Value::Integer),
        ce_string(0, 12).prop_map(Value::from),
        proptest::collection::vec(any::<u8>(), 0..12).prop_map(Value::from),
        absolute_uri().prop_map(|u| Value::uri(&u).unwrap()),
        uri_reference().prop_map(|u| Value::uri_ref(&u).unwrap()),
        timestamp().prop_map(Value::Timestamp),
    ]
}

/// JSON values for `Data::json`.
pub fn json_value() -> impl Strategy<Value = serde_json::Value> {
    let leaf = prop_oneof![
        Just(serde_json::Value::Null),
        any::<bool>().prop_map(serde_json::Value::from),
        any::<i64>().prop_map(serde_json::Value::from),
        any::<String>().prop_map(serde_json::Value::from),
    ];
    leaf.prop_recursive(3, 16, 4, |inner| {
        prop_oneof![
            proptest::collection::vec(inner.clone(), 0..4).prop_map(serde_json::Value::from),
            proptest::collection::btree_map("[a-z]{0,4}", inner, 0..4)
                .prop_map(|m| serde_json::Value::Object(m.into_iter().collect())),
        ]
    })
}

/// `(datacontenttype, data)` pairs that the builder accepts.
pub fn content() -> impl Strategy<Value = (Option<String>, Option<Data>)> {
    let ct = |s: &str| Some(s.to_owned());
    prop_oneof![
        Just((None, None)),
        (
            prop_oneof![Just(None), Just(ct("application/json")), Just(ct("application/vnd.example+json"))],
            json_value()
        )
            .prop_map(|(c, v)| (c, Some(Data::json(&v).unwrap()))),
        (prop_oneof![Just("text/plain"), Just("text/xml; charset=utf-8")], any::<String>())
            .prop_map(|(c, t)| (Some(c.to_owned()), Some(Data::text(t)))),
        (
            prop_oneof![Just(None), Just(ct("application/octet-stream")), Just(ct("application/json"))],
            prop_oneof![
                proptest::collection::vec(any::<u8>(), 0..48),
                // Bytes that happen to be JSON, which a JSON content type embeds.
                json_value().prop_map(|v| serde_json::to_vec(&v).unwrap()),
            ]
        )
            .prop_map(|(c, b)| (c, Some(Data::binary(b)))),
    ]
}

/// Any event the builder accepts.
pub fn event() -> impl Strategy<Value = Event> {
    (
        ce_string(1, 16),
        uri_reference(),
        ce_string(1, 16),
        content(),
        proptest::option::of(absolute_uri()),
        proptest::option::of(ce_string(1, 16)),
        proptest::option::of(timestamp()),
        proptest::collection::vec((extension_name(), extension_value()), 0..5),
    )
        .prop_map(|(id, source, ty, (ct, data), schema, subject, time, ext)| {
            let dbg = format!("{source:?} {schema:?} {ext:?}");
            let mut b: EventBuilder = Event::builder(id, source, ty);
            if let Some(ct) = ct {
                b = b.datacontenttype(ct);
            }
            if let Some(d) = data {
                b = b.data(d);
            }
            if let Some(s) = schema {
                b = b.dataschema(s);
            }
            if let Some(s) = subject {
                b = b.subject(s);
            }
            if let Some(t) = time {
                b = b.time(t);
            }
            for (n, v) in ext {
                b = b.extension(n, v);
            }
            b.build().unwrap_or_else(|r| panic!("{r}: {dbg}"))
        })
}
