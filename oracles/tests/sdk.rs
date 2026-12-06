//! Differential test against cloudevents-sdk 0.9 (Apache-2.0), the official Rust SDK:
//! its serde JSON format reader against `json::from_slice` on a corpus of valid,
//! edge-case and invalid events.
//!
//! We are stricter, so disagreements exist. Every one is listed in `EXPECTED` below and
//! explained, with the side that follows the specification, in `oracles/expected.md`.
//! A new disagreement (or one that went away) fails the test.

use cloudevents::AttributesReader;
use cloudevents::event::ExtensionValue;
use cloudevents_kit::{DataKind, Event, Value, json};

/// How the two readers disagree on one input.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Disagreement {
    /// cloudevents-kit refuses, cloudevents-sdk accepts.
    OnlySdkAccepts,
    /// cloudevents-sdk refuses, cloudevents-kit accepts.
    OnlyKitAccepts,
    /// Both accept, but this attribute (or `data`) differs.
    Differs(&'static str),
}

use Disagreement::{Differs, OnlyKitAccepts, OnlySdkAccepts};

/// Mirrors the table in `oracles/expected.md`.
const EXPECTED: &[(&str, Disagreement)] = &[
    ("specversion-0.3", OnlySdkAccepts),
    ("id-empty", OnlySdkAccepts),
    ("id-control-char", OnlySdkAccepts),
    ("source-empty", OnlySdkAccepts),
    ("source-space", OnlySdkAccepts),
    ("source-non-ascii", OnlySdkAccepts),
    ("type-empty", OnlySdkAccepts),
    ("subject-empty", OnlySdkAccepts),
    ("subject-noncharacter", OnlySdkAccepts),
    ("datacontenttype-not-media-type", OnlySdkAccepts),
    ("datacontenttype-upper-case-json", OnlyKitAccepts),
    ("datacontenttype-json-suffix-with-parameter", OnlyKitAccepts),
    ("datacontenttype-jsonp-prefix", Differs("data")),
    ("dataschema-fragment", OnlySdkAccepts),
    ("dataschema-space", OnlySdkAccepts),
    ("dataschema-normalised", Differs("dataschema")),
    ("time-space-separator", OnlySdkAccepts),
    ("extension-upper-case-name", OnlySdkAccepts),
    ("extension-underscore-name", OnlySdkAccepts),
    ("extension-int-above-i32", OnlySdkAccepts),
    ("extension-int-below-i32", OnlySdkAccepts),
    ("extension-control-char", OnlySdkAccepts),
    ("duplicate-id", OnlySdkAccepts),
    ("duplicate-extension", OnlySdkAccepts),
];

const MIN: &str = r#""specversion":"1.0","id":"1","source":"/s","type":"t""#;

/// A minimal valid event plus `extra` members (each starting with a comma).
fn ev(extra: &str) -> String {
    format!("{{{MIN}{extra}}}")
}

fn corpus() -> Vec<(&'static str, String)> {
    let raw = |s: &str| s.to_owned();
    vec![
        // Specification examples [JSON §3.2].
        (
            "spec-example-xml",
            raw(
                r#"{"specversion":"1.0","type":"com.example.someevent","source":"/mycontext","id":"A234-1234-1234","time":"2018-04-05T17:31:00Z","comexampleextension1":"value","comexampleothervalue":5,"datacontenttype":"text/xml","data":"<much wow=\"xml\"/>"}"#,
            ),
        ),
        (
            "spec-example-base64",
            raw(
                r#"{"specversion":"1.0","type":"com.example.someevent","source":"/mycontext","id":"A234-1234-1234","time":"2018-04-05T17:31:00Z","comexampleextension1":"value","comexampleothervalue":5,"datacontenttype":"application/vnd.apache.thrift.binary","data_base64":"Zm9vYg=="}"#,
            ),
        ),
        (
            "spec-example-json",
            raw(
                r#"{"specversion":"1.0","type":"com.example.someevent","source":"/mycontext","subject":null,"id":"C234-1234-1234","time":"2018-04-05T17:31:00Z","comexampleextension1":"value","comexampleothervalue":5,"comexampleextension2":{"otherValue":5}}"#,
            ),
        ),
        (
            "spec-example-json-data",
            raw(
                r#"{"specversion":"1.0","type":"com.example.someevent","source":"/mycontext","id":"B234-1234-1234","time":"2018-04-05T17:31:00Z","comexampleextension1":"value","comexampleothervalue":5,"datacontenttype":"application/json","data":{"appinfoA":"abc","appinfoB":123,"appinfoC":true}}"#,
            ),
        ),
        ("minimal", ev("")),
        // Sources from the specification's examples [CE §source].
        (
            "source-https",
            raw(r#"{"specversion":"1.0","id":"1","source":"https://github.com/cloudevents","type":"t"}"#),
        ),
        (
            "source-mailto",
            raw(
                r#"{"specversion":"1.0","id":"1","source":"mailto:cncf-wg-serverless@lists.cncf.io","type":"t"}"#,
            ),
        ),
        (
            "source-urn",
            raw(
                r#"{"specversion":"1.0","id":"1","source":"urn:uuid:6e8bc430-9c3a-11d9-9669-0800200c9a66","type":"t"}"#,
            ),
        ),
        ("source-phone", raw(r#"{"specversion":"1.0","id":"1","source":"1-555-123-4567","type":"t"}"#)),
        ("source-fragment-only", raw(r##"{"specversion":"1.0","id":"1","source":"#frag","type":"t"}"##)),
        // Optional attributes, set, null and absent.
        (
            "all-optional",
            ev(
                r#","datacontenttype":"text/plain","dataschema":"https://example.com/s.json","subject":"x","time":"2018-04-05T17:31:00Z","data":"hi""#,
            ),
        ),
        (
            "optional-null",
            ev(r#","datacontenttype":null,"dataschema":null,"subject":null,"time":null,"x":null"#),
        ),
        ("dataschema-urn", ev(r#","dataschema":"urn:example:schema""#)),
        ("dataschema-relative", ev(r#","dataschema":"/schema.json""#)),
        ("dataschema-empty", ev(r#","dataschema":"""#)),
        ("dataschema-fragment", ev(r##","dataschema":"https://example.com/s.json#/defs/a""##)),
        ("dataschema-space", ev(r#","dataschema":"https://example.com/a b""#)),
        ("dataschema-normalised", ev(r#","dataschema":"HTTPS://Example.COM""#)),
        // Data forms [JSON §3.1].
        ("data-json-no-ct", ev(r#","data":{"a":[1,2,{"b":null}]}"#)),
        ("data-null", ev(r#","data":null"#)),
        ("data-number", ev(r#","data":5"#)),
        ("data-string-json-ct", ev(r#","datacontenttype":"application/json","data":"{}""#)),
        ("data-text-ct-non-string", ev(r#","datacontenttype":"text/plain","data":5"#)),
        ("data-text-json", ev(r#","datacontenttype":"text/json","data":[1]"#)),
        ("data-suffix-json", ev(r#","datacontenttype":"application/cloudevents+json","data":{"a":1}"#)),
        ("data-base64-empty", ev(r#","data_base64":"""#)),
        ("data-base64-json-content", ev(r#","data_base64":"eyJhIjoxfQ==""#)),
        ("data-base64-binary-no-ct", ev(r#","data_base64":"AP8=""#)),
        ("data-base64-unpadded", ev(r#","data_base64":"Zm9vYg""#)),
        ("data-base64-noncanonical", ev(r#","data_base64":"Zm9vYh==""#)),
        ("data-base64-invalid-char", ev(r#","data_base64":"Zm9v*g==""#)),
        ("data-base64-whitespace", ev(r#","data_base64":"Zm9v Yg==""#)),
        ("data-base64-non-string", ev(r#","data_base64":5"#)),
        ("data-and-data-base64", ev(r#","data":1,"data_base64":"AQ==""#)),
        ("datacontenttype-upper-case-json", ev(r#","datacontenttype":"APPLICATION/JSON","data":{"a":1}"#)),
        (
            "datacontenttype-json-suffix-with-parameter",
            ev(r#","datacontenttype":"application/vnd.example+json; charset=utf-8","data":{"a":1}"#),
        ),
        ("datacontenttype-jsonp-prefix", ev(r#","datacontenttype":"application/jsonp","data":"x""#)),
        ("datacontenttype-not-media-type", ev(r#","datacontenttype":"json""#)),
        ("datacontenttype-non-string", ev(r#","datacontenttype":5"#)),
        // Time [RFC 3339 §5.6].
        ("time-offset", ev(r#","time":"2018-04-05T19:31:00+02:00""#)),
        ("time-negative-offset", ev(r#","time":"2018-04-05T12:31:00.5-05:00""#)),
        ("time-nanos", ev(r#","time":"2018-04-05T17:31:00.123456789Z""#)),
        ("time-lower-case", ev(r#","time":"2018-04-05t17:31:00z""#)),
        ("time-leap-second", ev(r#","time":"2016-12-31T23:59:60Z""#)),
        ("time-year-zero", ev(r#","time":"0000-01-01T00:00:00Z""#)),
        ("time-no-offset", ev(r#","time":"2018-04-05T17:31:00""#)),
        ("time-invalid-day", ev(r#","time":"2018-02-30T00:00:00Z""#)),
        ("time-word", ev(r#","time":"yesterday""#)),
        ("time-space-separator", ev(r#","time":"2018-04-05 17:31:00Z""#)),
        ("time-non-string", ev(r#","time":1522949460"#)),
        // Extensions of each JSON type [JSON §2.2].
        ("extension-string", ev(r#","ext":"v""#)),
        ("extension-empty-string", ev(r#","ext":"""#)),
        ("extension-bool", ev(r#","ext":true"#)),
        ("extension-int", ev(r#","ext":-42"#)),
        ("extension-int-max", ev(r#","ext":2147483647,"ext2":-2147483648"#)),
        ("extension-int-above-i32", ev(r#","ext":2147483648"#)),
        ("extension-int-below-i32", ev(r#","ext":-2147483649"#)),
        ("extension-fraction", ev(r#","ext":1.5"#)),
        ("extension-exponent", ev(r#","ext":1e2"#)),
        ("extension-object", ev(r#","ext":{"a":1}"#)),
        ("extension-array", ev(r#","ext":[1]"#)),
        ("extension-long-name", ev(r#","averyveryverylongextensionname":"v""#)),
        ("extension-upper-case-name", ev(r#","Ext":"v""#)),
        ("extension-underscore-name", ev(r#","my_ext":"v""#)),
        ("extension-control-char", ev(r#","ext":"a\u0007b""#)),
        // Required attributes and specversion [CE §REQUIRED Attributes].
        ("specversion-missing", raw(r#"{"id":"1","source":"/s","type":"t"}"#)),
        ("specversion-0.3", raw(r#"{"specversion":"0.3","id":"1","source":"/s","type":"t"}"#)),
        ("specversion-2.0", raw(r#"{"specversion":"2.0","id":"1","source":"/s","type":"t"}"#)),
        ("specversion-number", raw(r#"{"specversion":1.0,"id":"1","source":"/s","type":"t"}"#)),
        ("id-missing", raw(r#"{"specversion":"1.0","source":"/s","type":"t"}"#)),
        ("id-null", raw(r#"{"specversion":"1.0","id":null,"source":"/s","type":"t"}"#)),
        ("id-number", raw(r#"{"specversion":"1.0","id":1,"source":"/s","type":"t"}"#)),
        ("id-empty", raw(r#"{"specversion":"1.0","id":"","source":"/s","type":"t"}"#)),
        ("id-control-char", raw(r#"{"specversion":"1.0","id":"a\nb","source":"/s","type":"t"}"#)),
        ("source-missing", raw(r#"{"specversion":"1.0","id":"1","type":"t"}"#)),
        ("source-empty", raw(r#"{"specversion":"1.0","id":"1","source":"","type":"t"}"#)),
        ("source-space", raw(r#"{"specversion":"1.0","id":"1","source":"not a uri","type":"t"}"#)),
        ("source-non-ascii", raw(r#"{"specversion":"1.0","id":"1","source":"/säo","type":"t"}"#)),
        ("type-missing", raw(r#"{"specversion":"1.0","id":"1","source":"/s"}"#)),
        ("type-empty", raw(r#"{"specversion":"1.0","id":"1","source":"/s","type":""}"#)),
        ("subject-empty", ev(r#","subject":"""#)),
        ("subject-noncharacter", ev(r#","subject":"a￾b""#)),
        ("subject-unicode", ev(r#","subject":"Euro € 😀""#)),
        ("subject-surrogate-pair", ev(r#","subject":"😀""#)),
        ("subject-lone-surrogate", ev(r#","subject":"\uD800""#)),
        // JSON structure.
        ("duplicate-id", ev(r#","id":"2""#)),
        ("duplicate-extension", ev(r#","ext":1,"ext":2"#)),
        ("not-an-object", raw("[1]")),
        ("trailing-garbage", format!("{} x", ev(""))),
        ("truncated", raw(r#"{"specversion":"1.0","id":"1""#)),
    ]
}

/// cloudevents-sdk's extension value as the CloudEvents canonical string.
fn sdk_ext(v: &ExtensionValue) -> String {
    v.to_string()
}

/// The first attribute that differs between two accepted events, if any.
fn first_difference(ours: &Event, theirs: &cloudevents::Event) -> Option<&'static str> {
    if ours.id() != theirs.id() {
        return Some("id");
    }
    if ours.source() != theirs.source() {
        return Some("source");
    }
    if ours.ty() != theirs.ty() {
        return Some("type");
    }
    if ours.datacontenttype() != theirs.datacontenttype() {
        return Some("datacontenttype");
    }
    if ours.dataschema() != theirs.dataschema().map(|u| u.as_str()) {
        return Some("dataschema");
    }
    if ours.subject() != theirs.subject() {
        return Some("subject");
    }
    // chrono keeps a leap second as nanoseconds >= 1e9 of the previous second.
    let instant = |secs: i64, nanos: u32| i128::from(secs) * 1_000_000_000 + i128::from(nanos);
    let ours_time = ours.time().map(|t| instant(t.unix_seconds(), t.subsec_nanos()));
    let theirs_time = theirs.time().map(|t| instant(t.timestamp(), t.timestamp_subsec_nanos()));
    if ours_time != theirs_time {
        return Some("time");
    }
    let mut ours_ext: Vec<(String, String)> =
        ours.extensions().map(|(n, v)| (n.to_owned(), v.to_string())).collect();
    let mut theirs_ext: Vec<(String, String)> =
        theirs.iter_extensions().map(|(n, v)| (n.to_owned(), sdk_ext(v))).collect();
    ours_ext.sort();
    theirs_ext.sort();
    if ours_ext != theirs_ext {
        return Some("extensions");
    }
    let data_same = match (ours.data(), theirs.data()) {
        (None, None) => true,
        // JSON is compared as a value: the SDK re-serialises it.
        (Some(d), Some(cloudevents::Data::Json(v))) => {
            serde_json::from_slice::<serde_json::Value>(d.as_bytes()).ok().as_ref() == Some(v)
                && (d.kind() == DataKind::Json || d.kind() == DataKind::Binary)
        }
        (Some(d), Some(cloudevents::Data::String(s))) => d.as_bytes() == s.as_bytes(),
        (Some(d), Some(cloudevents::Data::Binary(b))) => d.as_bytes() == b.as_slice(),
        _ => false,
    };
    (!data_same).then_some("data")
}

fn compare(input: &str) -> Option<Disagreement> {
    let ours = json::from_slice(input.as_bytes());
    let theirs = serde_json::from_str::<cloudevents::Event>(input);
    match (ours, theirs) {
        (Ok(o), Ok(t)) => first_difference(&o, &t).map(Differs),
        (Err(_), Err(_)) => None,
        (Err(_), Ok(_)) => Some(OnlySdkAccepts),
        (Ok(_), Err(_)) => Some(OnlyKitAccepts),
    }
}

#[test]
fn corpus_names_are_unique() {
    let mut names: Vec<_> = corpus().into_iter().map(|(n, _)| n).collect();
    names.sort_unstable();
    let before = names.len();
    names.dedup();
    assert_eq!(names.len(), before);
}

#[test]
fn disagreements_with_cloudevents_sdk_are_exactly_the_expected_ones() {
    let found: Vec<(&str, Disagreement)> =
        corpus().into_iter().filter_map(|(name, input)| compare(&input).map(|d| (name, d))).collect();
    let mut report = String::new();
    for (name, d) in &found {
        if !EXPECTED.contains(&(name, *d)) {
            report.push_str(&format!("new disagreement: {name}: {d:?}\n"));
        }
    }
    for (name, d) in EXPECTED {
        if !found.contains(&(name, *d)) {
            report.push_str(&format!("expected disagreement gone: {name}: {d:?}\n"));
        }
    }
    assert!(report.is_empty(), "update oracles/expected.md and EXPECTED:\n{report}");
}

#[test]
fn every_expected_case_is_in_the_corpus() {
    let corpus = corpus();
    for (name, _) in EXPECTED {
        assert!(corpus.iter().any(|(n, _)| n == name), "{name}");
    }
}

/// Events we write are read by the SDK as the same event (the interoperability that
/// matters most: our producer, their consumer).
#[test]
fn sdk_reads_what_we_write() {
    for (name, input) in corpus() {
        let Ok(ours) = json::from_slice(input.as_bytes()) else { continue };
        let written = json::to_vec(&ours);
        match serde_json::from_slice::<cloudevents::Event>(&written) {
            Ok(theirs) => {
                let d = first_difference(&ours, &theirs);
                let expected = EXPECTED.iter().any(|(n, e)| *n == name && Some(*e) == d.map(Differs));
                assert!(d.is_none() || expected, "{name}: {d:?}");
            }
            Err(e) => {
                let expected = EXPECTED.iter().any(|(n, e)| *n == name && *e == OnlyKitAccepts);
                assert!(expected, "{name}: the SDK refuses our output: {e}");
            }
        }
    }
}

#[test]
fn values_are_typed_as_json_delivered_them() {
    let e = json::from_slice(ev(r#","b":true,"i":5,"s":"5""#).as_bytes()).unwrap();
    assert_eq!(e.extension("b"), Some(&Value::Boolean(true)));
    assert_eq!(e.extension("i"), Some(&Value::Integer(5)));
    assert_eq!(e.extension("s"), Some(&Value::String("5".into())));
}

// Claims of the README's "Compared with cloudevents-sdk" table.

/// (a) The SDK keeps `time` as a `DateTime<Utc>`, so a round trip rewrites the text:
/// the offset becomes `Z`, and the fraction is padded to 3, 6 or 9 digits. A fraction
/// already of that length (`.120Z`) survives. kit writes the text it read.
#[test]
fn readme_sdk_reformats_time() {
    for (time, sdk_writes) in [
        ("2018-04-05T17:31:00+01:00", "2018-04-05T16:31:00Z"),
        ("2018-04-05T17:31:00.12Z", "2018-04-05T17:31:00.120Z"),
        ("2018-04-05T17:31:00.1234Z", "2018-04-05T17:31:00.123400Z"),
        ("2018-04-05T17:31:00.120Z", "2018-04-05T17:31:00.120Z"),
    ] {
        let input = ev(&format!(r#","time":"{time}""#));
        let theirs: cloudevents::Event = serde_json::from_str(&input).unwrap();
        let written = serde_json::to_value(&theirs).unwrap();
        assert_eq!(written["time"].as_str(), Some(sdk_writes), "{time}");
        let ours = json::from_slice(input.as_bytes()).unwrap();
        let written: serde_json::Value = serde_json::from_slice(&json::to_vec(&ours)).unwrap();
        assert_eq!(written["time"].as_str(), Some(time));
    }
}

fn header_map(pairs: &[(&'static str, &'static str)]) -> http::HeaderMap {
    pairs.iter().map(|(n, v)| (http::HeaderName::from_static(n), http::HeaderValue::from_static(v))).collect()
}

const BINARY: [(&str, &str); 4] =
    [("ce-specversion", "1.0"), ("ce-id", "1"), ("ce-source", "/s"), ("ce-type", "t")];

/// (b) The SDK's HTTP binary reader takes `ce-data` as an extension named `data`, a
/// reserved name [CE §Extension Context Attributes, JSON §3.1]; kit refuses it.
#[test]
fn readme_sdk_takes_ce_data_header_as_extension() {
    let mut pairs = BINARY.to_vec();
    pairs.push(("ce-data", "x"));
    let theirs = cloudevents::binding::http::to_event(&header_map(&pairs), Vec::new()).unwrap();
    assert_eq!(theirs.extension("data"), Some(&ExtensionValue::String("x".into())));
    let ours = cloudevents_kit::http::read(&pairs, b"").unwrap_err();
    assert_eq!(ours.code(), "invalid-name");
}

/// Not in the README: the SDK's HTTP binary reader does not percent-decode header values
/// [HTTP §3.1.3.2: "any HTTP header value MUST first be unescaped …"].
#[test]
fn sdk_http_binary_does_not_percent_decode() {
    let mut pairs = BINARY.to_vec();
    pairs.push(("ce-subject", "Euro%20%E2%82%AC"));
    let theirs = cloudevents::binding::http::to_event(&header_map(&pairs), Vec::new()).unwrap();
    assert_eq!(theirs.subject(), Some("Euro%20%E2%82%AC"));
    assert_eq!(cloudevents_kit::http::read(&pairs, b"").unwrap().subject(), Some("Euro €"));
}

/// (c) Duplicate members: the SDK keeps the last value, kit refuses.
#[test]
fn readme_sdk_keeps_last_duplicate() {
    let input = ev(r#","id":"2","ext":1,"ext":2"#);
    let theirs: cloudevents::Event = serde_json::from_str(&input).unwrap();
    assert_eq!(theirs.id(), "2");
    assert_eq!(theirs.extension("ext"), Some(&ExtensionValue::Integer(2)));
    assert_eq!(json::from_slice(input.as_bytes()).unwrap_err().code(), "duplicate-attribute");
}

/// (d) No check of extension names, the Integer range, or URI attributes (`source`
/// URI-reference, `dataschema` fragment) in the SDK; kit refuses each.
#[test]
fn readme_sdk_does_not_validate_names_integers_or_uris() {
    for extra in [
        r#","Ext":"v""#,
        r#","my_ext":"v""#,
        r#","ext":2147483648"#,
        r##","dataschema":"https://example.com/s.json#a""##,
        r#","source":"not a uri""#,
    ] {
        let input = if extra.contains("source") {
            format!(r#"{{"specversion":"1.0","id":"1","type":"t"{extra}}}"#)
        } else {
            ev(extra)
        };
        assert!(serde_json::from_str::<cloudevents::Event>(&input).is_ok(), "{input}");
        assert!(json::from_slice(input.as_bytes()).is_err(), "{input}");
    }
}
