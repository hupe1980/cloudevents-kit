//! Every limit, on every reader: input beyond it is refused with `too-large` naming the
//! limit, and input at it is read.
//!
//! Limits are checked before values are built.
#![cfg(feature = "json")]

use cloudevents_kit::{Limits, Refusal, http, json, kafka};

fn limit(r: Result<impl Sized, Refusal>) -> &'static str {
    match r {
        Err(Refusal::TooLarge { limit, max, actual }) => {
            assert!(actual > max, "{limit}: {actual} <= {max}");
            limit
        }
        Err(Refusal::InBatch { refusal, .. }) => limit(Err::<(), _>(*refusal)),
        Err(other) => panic!("expected too-large, got {other}"),
        Ok(_) => panic!("expected too-large, got an event"),
    }
}

fn event(extra: &str) -> String {
    format!(r#"{{"specversion":"1.0","id":"1","source":"/s","type":"t"{extra}}}"#)
}

#[test]
fn defaults_are_documented() {
    let d = Limits::default();
    assert_eq!(d, Limits::DEFAULT);
    assert_eq!((d.event_bytes, d.batch_bytes, d.batch_events), (1 << 20, 1 << 20, 1_000));
    assert_eq!((d.attributes, d.attribute_bytes, d.id_bytes), (128, 64 << 10, 256));
    assert_eq!((d.filter_depth, d.filter_nodes), (32, 1_024));
}

#[test]
fn event_bytes() {
    let l = Limits { event_bytes: 100, ..Limits::DEFAULT };
    let big = event(&format!(r#","subject":"{}""#, "x".repeat(100)));
    assert_eq!(limit(json::from_slice_with(&l, big.as_bytes())), "event_bytes");
    assert!(json::from_slice_with(&l, event("").as_bytes()).is_ok());

    let headers = [("ce-specversion", "1.0"), ("ce-id", "1"), ("ce-source", "/s"), ("ce-type", "t")];
    assert_eq!(limit(http::read_with(&l, &headers, &[b'x'; 100])), "event_bytes");
    let ct = [("content-type", "application/cloudevents+json")];
    assert_eq!(limit(http::read_with(&l, &ct, big.as_bytes())), "event_bytes");
    let kh: [(&str, &[u8]); 4] =
        [("ce_specversion", b"1.0"), ("ce_id", b"1"), ("ce_source", b"/s"), ("ce_type", b"t")];
    assert_eq!(limit(kafka::read_with(&l, &kh, Some(&[b'x'; 100]))), "event_bytes");
}

#[test]
fn batch_bytes_and_events() {
    let one = event("");
    let three = format!("[{one},{one},{one}]");
    let l = Limits { batch_events: 2, ..Limits::DEFAULT };
    assert_eq!(limit(json::batch_from_slice_with(&l, three.as_bytes())), "batch_events");
    assert_eq!(json::batch_from_slice_with(&l, format!("[{one},{one}]").as_bytes()).unwrap().len(), 2);
    let l = Limits { batch_bytes: 20, ..Limits::DEFAULT };
    assert_eq!(limit(json::batch_from_slice_with(&l, three.as_bytes())), "batch_bytes");
}

#[test]
fn attributes() {
    let l = Limits { attributes: 6, ..Limits::DEFAULT };
    assert!(json::from_slice_with(&l, event(r#","a":"1","b":"2""#).as_bytes()).is_ok());
    assert_eq!(
        limit(json::from_slice_with(&l, event(r#","a":"1","b":"2","c":"3""#).as_bytes())),
        "attributes"
    );

    let mut headers = vec![("ce-specversion", "1.0"), ("ce-id", "1"), ("ce-source", "/s"), ("ce-type", "t")];
    headers.extend([("ce-a", "1"), ("ce-b", "2")]);
    assert!(http::read_with(&l, &headers, b"").is_ok());
    headers.push(("ce-c", "3"));
    assert_eq!(limit(http::read_with(&l, &headers, b"")), "attributes");
}

#[test]
fn attribute_bytes() {
    let l = Limits { attribute_bytes: 8, ..Limits::DEFAULT };
    assert!(json::from_slice_with(&l, event(r#","subject":"12345678""#).as_bytes()).is_ok());
    assert_eq!(
        limit(json::from_slice_with(&l, event(r#","subject":"123456789""#).as_bytes())),
        "attribute_bytes"
    );
    let headers = [
        ("ce-specversion", "1.0"),
        ("ce-id", "1"),
        ("ce-source", "/s"),
        ("ce-type", "t"),
        ("ce-subject", "123456789"),
    ];
    assert_eq!(limit(http::read_with(&l, &headers, b"")), "attribute_bytes");
}

#[test]
fn id_bytes() {
    let l = Limits { id_bytes: 4, ..Limits::DEFAULT };
    let long = r#"{"specversion":"1.0","id":"12345","source":"/s","type":"t"}"#;
    assert_eq!(limit(json::from_slice_with(&l, long.as_bytes())), "id_bytes");
    let headers = [("ce-specversion", "1.0"), ("ce-id", "12345"), ("ce-source", "/s"), ("ce-type", "t")];
    assert_eq!(limit(http::read_with(&l, &headers, b"")), "id_bytes");
}

#[test]
fn deep_json_data_is_held_as_bytes() {
    // The data is kept as the bytes sent and never recursed into, so depth costs no
    // stack; decoding it is bounded by serde_json's recursion limit.
    let deep = event(&format!(r#","data":{}{}"#, "[".repeat(100_000), "]".repeat(100_000)));
    let e = json::from_slice(deep.as_bytes()).unwrap();
    assert_eq!(e.data().unwrap().len(), 200_000);
    assert_eq!(e.data_as::<serde_json::Value>().unwrap_err().code(), "malformed");
    assert_eq!(json::from_slice(&json::to_vec(&e)).unwrap(), e);
}

#[test]
fn event_bytes_boundary_is_checked_before_parsing() {
    let body = event("");
    let at = Limits { event_bytes: body.len(), ..Limits::DEFAULT };
    assert!(json::from_slice_with(&at, body.as_bytes()).is_ok());
    let below = Limits { event_bytes: body.len() - 1, ..Limits::DEFAULT };
    assert_eq!(limit(json::from_slice_with(&below, body.as_bytes())), "event_bytes");
    // Not even JSON: the size is refused before the parser sees it.
    let junk = vec![b'{'; body.len()];
    assert_eq!(limit(json::from_slice_with(&below, &junk)), "event_bytes");
}
