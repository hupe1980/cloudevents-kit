//! What reaches a log: `Display` and `Debug` of events and refusals.
//!
//! `Display` escapes control and non-ASCII characters and truncates long values.
//! `Debug` never shows data, and no refusal quotes data.
#![cfg(feature = "json")]

use cloudevents_kit::{Data, Event, http, json};

#[test]
fn display_is_one_escaped_line() {
    let e = Event::builder("ä\u{2028}1", "/s", "t").build().unwrap();
    let s = e.to_string();
    assert!(s.is_ascii() && !s.contains('\n'), "{s}");
}

#[test]
fn display_truncates_long_values() {
    let long = "x".repeat(10_000);
    let e = Event::builder(long.as_str(), "/s", "t").build().unwrap();
    assert!(e.to_string().len() < 400, "{}", e.to_string().len());
    let r = Event::builder("1", "/s", "t").extension(long.to_uppercase().as_str(), "x").build().unwrap_err();
    assert!(r.to_string().len() < 400, "{}", r.to_string().len());
}

#[test]
fn refusal_display_escapes_what_the_peer_sent() {
    let headers = [("ce-specversion", "0.3\u{1b}[31m")];
    let r = http::read(&headers, b"").unwrap_err();
    let s = r.to_string();
    assert!(!s.contains('\u{1b}'), "{s}");
}

#[test]
fn debug_never_shows_data() {
    let secret = "card=4111111111111111";
    for e in [
        Event::builder("1", "/s", "t")
            .datacontenttype("text/plain")
            .data(Data::text(secret))
            .build()
            .unwrap(),
        Event::builder("1", "/s", "t").data(Data::json(&secret).unwrap()).build().unwrap(),
        Event::builder("1", "/s", "t")
            .datacontenttype("application/octet-stream")
            .data(Data::binary(secret.as_bytes()))
            .build()
            .unwrap(),
    ] {
        let d = format!("{e:?} {:?} {e:#?}", e.data().unwrap());
        assert!(!d.contains("4111"), "{d}");
    }
}

#[test]
fn refusals_never_quote_data() {
    let secret = "4111111111111111";
    let bodies = [
        format!(
            r#"{{"specversion":"1.0","id":"1","source":"/s","type":"t","datacontenttype":"text/plain","data":{{"card":"{secret}"}}}}"#
        ),
        format!(r#"{{"specversion":"1.0","id":"1","source":"/s","type":"t","data_base64":"{secret}!"}}"#),
        format!(
            r#"{{"specversion":"1.0","id":"1","source":"/s","type":"t","data":"{secret}","data_base64":"AA=="}}"#
        ),
        format!(r#"{{"specversion":"1.0","id":"1","source":"/s","type":"t","data":{{"card":{secret}"#),
    ];
    for b in &bodies {
        let r = json::from_slice(b.as_bytes()).unwrap_err();
        assert!(!r.to_string().contains("4111") && !format!("{r:?}").contains("4111"), "{r}");
    }
    let e = Event::builder("1", "/s", "t").data(Data::json(&[secret]).unwrap()).build().unwrap();
    let r = e.data_as::<u32>().unwrap_err();
    assert!(!r.to_string().contains("4111"), "{r}");
}
