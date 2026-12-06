//! Every parser of a single value, fed arbitrary input: never panics; an accepted value
//! survives the JSON format and the HTTP binding.
//!
//! The first byte picks the parser; the rest is the value.
#![no_main]

use cloudevents_kit::{Event, Limits, Timestamp, Value, http, json};
use libfuzzer_sys::fuzz_target;

const CE: [(&str, &[u8]); 4] =
    [("ce-specversion", b"1.0"), ("ce-id", b"1"), ("ce-source", b"/s"), ("ce-type", b"t")];

/// The builder applies no size limits (they are a reader's policy), so a built event is
/// read back without the ones it can exceed.
const LOOSE: Limits = Limits { id_bytes: usize::MAX, attribute_bytes: usize::MAX, ..Limits::DEFAULT };

/// An accepted event reads back from JSON and from binary-mode HTTP.
fn round_trip(event: &Event) {
    let bytes = json::to_vec(event);
    let back = json::from_slice_with(&LOOSE, &bytes);
    assert_eq!(back.as_ref(), Ok(event), "{}", String::from_utf8_lossy(&bytes));
    let m = http::binary(event);
    assert_eq!(http::read_with(&LOOSE, &m.headers, &m.body).as_ref(), Ok(event), "{m:?}");
}

fn build(b: cloudevents_kit::EventBuilder) {
    if let Ok(event) = b.build() {
        round_trip(&event);
    }
}

fuzz_target!(|data: &[u8]| {
    let Some((&pick, rest)) = data.split_first() else { return };
    let text = String::from_utf8_lossy(rest);
    let s = &*text;
    let base = || Event::builder("1", "/s", "t");
    match pick % 8 {
        // RFC 3339: the text is kept, and the instant survives a trip through Unix time.
        0 => {
            if let Ok(t) = Timestamp::parse(s) {
                assert_eq!(t.as_str(), s);
                assert_eq!(Timestamp::parse(t.as_str()).as_ref(), Ok(&t));
                if let Ok(u) = Timestamp::from_unix(t.unix_seconds(), t.subsec_nanos()) {
                    assert_eq!(u, t);
                    assert_eq!(Timestamp::parse(u.as_str()).as_ref(), Ok(&u));
                }
                build(base().time(s));
            }
        }
        // `source`: a URI-reference.
        1 => build(base().source(s)),
        // `dataschema`: an absolute URI.
        2 => build(base().dataschema(s)),
        // Extension values of every type.
        3 => {
            build(base().extension("ext", s));
            if let Ok(v) = Value::uri(s) {
                build(base().extension("ext", v));
            }
            if let Ok(v) = Value::uri_ref(s) {
                build(base().extension("ext", v));
            }
            build(base().extension("ext", rest));
            build(base().subject(s).id(s).ty(s));
        }
        // Percent decoding of a binary-mode header.
        4 => {
            let headers: Vec<(&str, &[u8])> = CE.into_iter().chain([("ce-subject", rest)]).collect();
            if let Ok(event) = http::read(&headers, b"") {
                round_trip(&event);
            }
        }
        // A media type, in binary mode (the data's) and as the mode selector.
        5 => {
            let headers: Vec<(&str, &[u8])> = CE.into_iter().chain([("content-type", rest)]).collect();
            if let Ok(event) = http::read(&headers, b"{}") {
                round_trip(&event);
            }
            let _ = http::read(
                [("content-type", rest)].as_slice(),
                br#"{"specversion":"1.0","id":"1","source":"/s","type":"t"}"#,
            );
            build(base().datacontenttype(s));
        }
        // Base64 in `data_base64`.
        6 => {
            let doc = format!(
                r#"{{"specversion":"1.0","id":"1","source":"/s","type":"t","data_base64":{}}}"#,
                serde_json::to_string(s).unwrap()
            );
            if let Ok(event) = json::from_slice(doc.as_bytes()) {
                round_trip(&event);
            }
        }
        // An extension in a binary-mode header, any name.
        _ => {
            let (name, value) = rest.split_at(rest.iter().position(|&b| b == b'=').unwrap_or(rest.len()));
            let Ok(name) = std::str::from_utf8(name) else { return };
            let name = format!("ce-{name}");
            let headers: Vec<(&str, &[u8])> = CE.into_iter().chain([(name.as_str(), value)]).collect();
            if let Ok(event) = http::read(&headers, b"") {
                round_trip(&event);
            }
        }
    }
});
