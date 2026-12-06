//! The codecs, through the public API, against independent crates: Base64 against
//! `base64`, URI and URI-reference checks against `fluent-uri`, header percent-encoding
//! against `percent-encoding`. Each disagreement by design is filtered with a reason.

mod common;

use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;
use cloudevents_kit::{Data, Event, http, json};
use fluent_uri::{Uri, UriRef};
use percent_encoding::{AsciiSet, CONTROLS, percent_decode, utf8_percent_encode};
use proptest::prelude::*;

/// The CloudEvents 1.0.2 header set [HTTP §3.1.3.2]: controls (and, implicitly, every
/// non-ASCII byte), space, `"` and `%`.
const HEADER: &AsciiSet = &CONTROLS.add(b' ').add(b'"').add(b'%');

fn data_base64(text: &str) -> Option<Vec<u8>> {
    let input =
        format!(r#"{{"specversion":"1.0","id":"1","source":"/s","type":"t","data_base64":"{text}"}}"#);
    json::from_slice(input.as_bytes()).ok().map(|e| e.into_data().unwrap().into_bytes())
}

fn builds_with_source(s: &str) -> bool {
    Event::builder("1", s, "t").build().is_ok()
}

fn builds_with_dataschema(s: &str) -> bool {
    Event::builder("1", "/s", "t").dataschema(s).build().is_ok()
}

/// Text made mostly of URI characters, so most inputs come close to valid.
fn uri_ish() -> impl Strategy<Value = String> {
    prop_oneof![
        "[a-zA-Z0-9:/?#\\[\\]@!$&'()*+,;=%._~-]{0,24}",
        "[a-z][a-z0-9+.-]{0,4}:(//([a-z0-9.%:@-]{0,8}|\\[[0-9a-fA-F:.v]{0,20}\\])(:[0-9a-z]{0,5})?)?[a-z0-9/%:@.]{0,10}(\\?[a-z0-9/?=%]{0,6})?(#[a-z0-9/?#%]{0,6})?",
        "(//)?[a-z0-9.:@\\[\\]-]{0,12}(/[a-z0-9%:]{0,6}){0,3}",
        "[a-z0-9 \"<>\\\\^`{|}\u{e4}%]{0,8}",
        common::uri_reference(),
        common::absolute_uri(),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 2048, failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn base64_encoding_matches(bytes in proptest::collection::vec(any::<u8>(), 0..64)) {
        // No datacontenttype, so the bytes are always written as `data_base64`.
        let e = Event::builder("1", "/s", "t").data(Data::binary(bytes.clone())).build().unwrap();
        let written: serde_json::Value = serde_json::from_slice(&json::to_vec(&e)).unwrap();
        let expected = BASE64_STANDARD.encode(&bytes);
        prop_assert_eq!(written["data_base64"].as_str(), Some(expected.as_str()));
    }

    /// Padded, canonical Base64 [JSON §2.2, RFC 4648 §4]: both refuse non-zero pad bits
    /// (RFC 4648 §3.5) and missing padding, so `BASE64_STANDARD` needs no adjustment.
    #[test]
    fn base64_decoding_matches(text in prop_oneof![
        "[A-Za-z0-9+/=]{0,16}",
        "[A-Za-z0-9+/]{0,12}={0,3}",
        proptest::collection::vec(any::<u8>(), 0..16).prop_map(|b| BASE64_STANDARD.encode(b)),
        "[A-Za-z0-9+/= _.\\-]{0,12}",
    ]) {
        prop_assert_eq!(data_base64(&text), BASE64_STANDARD.decode(&text).ok(), "{:?}", text);
    }

    #[test]
    fn uri_reference_matches(
        // [CE §source]: "MUST be a non-empty URI-reference"; "" is a URI-reference.
        s in uri_ish().prop_filter("CE source is non-empty", |s| !s.is_empty())
    ) {
        prop_assert_eq!(builds_with_source(&s), UriRef::parse(s.as_str()).is_ok(), "{:?}", s);
    }

    #[test]
    fn absolute_uri_matches(s in uri_ish()) {
        // CloudEvents `URI` is RFC 3986 §4.3 absolute-URI, which has no fragment;
        // fluent-uri's `Uri` is §3 `URI`, which may have one.
        let oracle = Uri::parse(s.as_str()).is_ok_and(|u| !u.has_fragment());
        prop_assert_eq!(builds_with_dataschema(&s), oracle, "{:?}", s);
    }

    #[test]
    fn percent_encoding_matches(subject in common::ce_string(1, 24)) {
        let e = Event::builder("1", "/s", "t").subject(subject.as_str()).build().unwrap();
        let m = http::binary(&e);
        let header = m.header("ce-subject").unwrap();
        prop_assert_eq!(header, utf8_percent_encode(&subject, HEADER).to_string());
        prop_assert_eq!(percent_decode(header.as_bytes()).decode_utf8().unwrap(), subject.as_str());
    }

    #[test]
    fn percent_decoding_matches(raw in prop_oneof![
        // Visible ASCII without `"`: quoting and whitespace trimming [HTTP §3.1.3.2]
        // are steps before percent-decoding that percent-encoding does not do.
        "[!#-~]{1,16}",
        "([a-z]|%[0-9a-fA-F]{2}){1,8}",
        proptest::collection::vec(any::<u8>(), 1..8)
            .prop_map(|b| b.iter().map(|x| format!("%{x:02X}")).collect::<String>()),
    ]) {
        let headers = [
            ("ce-specversion", "1.0"),
            ("ce-id", "1"),
            ("ce-source", "/s"),
            ("ce-type", "t"),
            ("ce-subject", raw.as_str()),
        ];
        let ours = http::read(&headers, b"").ok().map(|e| e.subject().unwrap().to_owned());
        let malformed_triplet = raw.bytes().enumerate().any(|(i, b)| {
            b == b'%' && !(raw.as_bytes().get(i + 1).is_some_and(u8::is_ascii_hexdigit)
                && raw.as_bytes().get(i + 2).is_some_and(u8::is_ascii_hexdigit))
        });
        let oracle = percent_decode(raw.as_bytes()).decode_utf8().ok().map(|s| s.into_owned());
        let expected = if malformed_triplet {
            // percent-encoding passes a lone `%` through; [HTTP §3.1.3.2] has no such
            // byte in an encoded value, and we refuse it.
            None
        } else {
            // The decoded text must still be a non-empty CloudEvents String [CE §subject,
            // §Type System]; percent-encoding knows nothing of that.
            oracle.filter(|s| !s.is_empty() && Event::builder("1", "/s", "t").subject(s.as_str()).build().is_ok())
        };
        prop_assert_eq!(ours, expected, "{:?}", raw);
    }
}

#[test]
fn uri_corpus_matches() {
    for s in [
        "http://[::1]:8080/x",
        "http://[v7.fe80::abcd]/",
        "http://[::ffff:192.0.2.1]/",
        "http://[1:2:3:4:5:6:7:8:9]/",
        "http://[::1::2]/",
        "http://user:pw@example.com:/p%20q",
        "http://host:12a/",
        "http://256.1.1.1/",
        "http://01.1.1.1/",
        "foo://example.com:8042/over/there?name=ferret#nose",
        "./this:that",
        "this:that",
        "1a:b",
        "a#b#c",
        "%zz",
        "%41",
        "?q",
        "#f",
        "//",
        "///",
        "a:",
        "a://",
        "a://@",
        "a://[",
    ] {
        assert_eq!(builds_with_source(s), UriRef::parse(s).is_ok(), "source {s:?}");
        let oracle = Uri::parse(s).is_ok_and(|u| !u.has_fragment());
        assert_eq!(builds_with_dataschema(s), oracle, "dataschema {s:?}");
    }
}
