//! Receiver profiles and the documented extensions: typed accessors, and refusals with
//! the attribute named.
//!
//! A profile with classification refuses an event without `dataclassification` and any
//! value it does not list.
#![cfg(feature = "json")]

use cloudevents_kit::{
    Classifications, Event, Profile, Timestamp,
    ext::{AuthType, CLASSIFICATION_LEVELS},
    json,
};

const KNOWN: Classifications = Classifications {
    levels: CLASSIFICATION_LEVELS,
    regulations: &["GDPR", "HIPAA", "ISO-27001"],
    categories: &["pii", "metering"],
};
const STRICT: Profile =
    Profile::new().require(&["subject"]).allow(&[("type", &["com.example.reading"])]).classification(KNOWN);

fn read(extra: &str) -> Event {
    json::from_slice(
        format!(r#"{{"specversion":"1.0","id":"1","source":"/s","type":"com.example.reading","subject":"m-7"{extra}}}"#)
            .as_bytes(),
    )
    .unwrap()
}

fn refused(p: &Profile, e: &Event) -> (&'static str, Option<String>) {
    let r = p.check(e).unwrap_err();
    (r.code(), r.attribute().map(String::from))
}

#[test]
fn classification_profile() {
    let ok = read(
        r#","dataclassification":"confidential","dataregulation":"GDPR,ISO-27001","datacategory":"pii""#,
    );
    assert_eq!(STRICT.check(&ok), Ok(()));
    let c = ok.classification().unwrap().unwrap();
    assert_eq!(c.level, "confidential");
    assert_eq!(c.regulations().collect::<Vec<_>>(), ["GDPR", "ISO-27001"]);
    assert_eq!(c.category, Some("pii"));

    let s = |a: &str| Some(String::from(a));
    assert_eq!(refused(&STRICT, &read("")), ("missing-attribute", s("dataclassification")));
    assert_eq!(
        refused(&STRICT, &read(r#","dataclassification":"secret""#)),
        ("unknown-value", s("dataclassification"))
    );
    assert_eq!(
        refused(&STRICT, &read(r#","dataclassification":"public","dataregulation":"GDPR,SOX""#)),
        ("unknown-value", s("dataregulation"))
    );
    assert_eq!(
        refused(&STRICT, &read(r#","dataclassification":"public","datacategory":"phi""#)),
        ("unknown-value", s("datacategory"))
    );
    assert_eq!(
        refused(&STRICT, &read(r#","dataclassification":"public","dataregulation":"GDPR,,HIPAA""#)),
        ("invalid-attribute", s("dataregulation"))
    );
    assert_eq!(
        refused(&STRICT, &read(r#","dataclassification":"public","dataregulation":"GDPR, HIPAA X""#)),
        ("invalid-attribute", s("dataregulation"))
    );
    // Surrounding spaces in a list entry are allowed and trimmed.
    let spaced = read(r#","dataclassification":"public","dataregulation":"GDPR, HIPAA""#);
    assert_eq!(
        spaced.classification().unwrap().unwrap().regulations().collect::<Vec<_>>(),
        ["GDPR", "HIPAA"]
    );
    // Classification is case-sensitive: the extension lists lower-case levels.
    assert_eq!(
        refused(&STRICT, &read(r#","dataclassification":"Public""#)),
        ("unknown-value", s("dataclassification"))
    );
}

#[test]
fn unknown_regulation_is_named() {
    const GDPR_ONLY: Profile = Profile::new().classification(Classifications {
        levels: CLASSIFICATION_LEVELS,
        regulations: &["GDPR"],
        categories: &[],
    });
    let e = read(r#","dataclassification":"internal","dataregulation":"GDPR,ISO-27001""#);
    match GDPR_ONLY.check(&e) {
        Err(cloudevents_kit::Refusal::Unknown { attribute, value }) => {
            assert_eq!((&*attribute, &*value), ("dataregulation", "ISO-27001"));
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(refused(&GDPR_ONLY, &read("")), ("missing-attribute", Some("dataclassification".into())));
}

#[test]
fn require_and_allow() {
    let p = Profile::new().require(&["subject", "time", "partitionkey"]);
    let e = read("");
    assert_eq!(refused(&p, &e), ("missing-attribute", Some("time".into())));
    let p = Profile::new().allow(&[("type", &["com.example.other"])]);
    assert_eq!(refused(&p, &e), ("unknown-value", Some("type".into())));
    // An allow rule for an absent attribute is no requirement.
    assert_eq!(Profile::new().allow(&[("authtype", &["user"])]).check(&e), Ok(()));
    assert_eq!(Profile::default().check(&e), Ok(()));
    // Values are compared as canonical strings, so an Integer extension matches "5".
    let n = read(r#","priority":5"#);
    assert_eq!(Profile::new().allow(&[("priority", &["5"])]).check(&n), Ok(()));
}

#[test]
fn classification_extension_needs_its_level() {
    let e = read(r#","dataregulation":"GDPR""#);
    let r = e.classification().unwrap_err();
    assert_eq!((r.code(), r.attribute()), ("missing-attribute", Some("dataclassification")));
}

#[test]
fn authcontext_extension_example() {
    let e = read(r#","authtype":"app_user","authid":"user-1234","authclaims":"{\"role\":\"reader\"}""#);
    let a = e.auth().unwrap().unwrap();
    assert_eq!(a.authtype, AuthType::AppUser);
    assert_eq!(a.authid, Some("user-1234"));
    assert_eq!(read(r#","authtype":"robot""#).auth().unwrap().unwrap().authtype, AuthType::Other("robot"));
    let r = read(r#","authid":"x""#).auth().unwrap_err();
    assert_eq!((r.code(), r.attribute()), ("missing-attribute", Some("authtype")));
}

#[test]
fn correlation_extension_example() {
    let e = read(r#","correlationid":"order-1042","causationid":"evt-7""#);
    let c = e.correlation().unwrap();
    assert_eq!((c.correlationid, c.causationid), (Some("order-1042"), Some("evt-7")));
    assert!(read("").correlation().is_none());
    // caused_by sets causationid to the cause's id and carries its correlationid.
    let next = Event::builder("2", "/s", "t").caused_by(&e).build().unwrap();
    let c = next.correlation().unwrap();
    assert_eq!((c.correlationid, c.causationid), (Some("order-1042"), Some("1")));
}

#[test]
fn deprecation_extension_example() {
    let e = read(
        r#","deprecated":true,"deprecationfrom":"2024-10-11T00:00:00Z","deprecationsunset":"2024-11-12T00:00:00Z","deprecationmigration":"https://example.com/migrate-to-v2""#,
    );
    let d = e.deprecation().unwrap().unwrap();
    assert_eq!(d.from, Some(Timestamp::parse("2024-10-11T00:00:00Z").unwrap()));
    assert_eq!(d.migration, Some("https://example.com/migrate-to-v2"));
    assert!(read("").deprecation().unwrap().is_none());
    let bad = |x: &str| {
        let r = read(x).deprecation().unwrap_err();
        (r.code(), r.attribute().map(String::from))
    };
    let s = |a: &str| Some(String::from(a));
    assert_eq!(bad(r#","deprecated":false"#), ("invalid-attribute", s("deprecated")));
    assert_eq!(bad(r#","deprecationfrom":"2024-10-11T00:00:00Z""#), ("missing-attribute", s("deprecated")));
    assert_eq!(
        bad(
            r#","deprecated":true,"deprecationfrom":"2024-11-12T00:00:00Z","deprecationsunset":"2024-10-11T00:00:00Z""#
        ),
        ("invalid-attribute", s("deprecationsunset"))
    );
    assert_eq!(
        bad(r#","deprecated":true,"deprecationmigration":"/relative""#),
        ("invalid-attribute", s("deprecationmigration"))
    );
    // Over a binding `deprecated` arrives as the string "true".
    let m = cloudevents_kit::http::binary(&e);
    assert!(cloudevents_kit::http::read(&m.headers, &m.body).unwrap().deprecation().unwrap().is_some());
}

#[test]
fn partitioning_sequence_dataref_and_tracing() {
    let e = read(
        r#","partitionkey":"meter-7","sequence":"0042","dataref":"https://store.example.com/blob/1","traceparent":"00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01","tracestate":"rojo=00f067aa0ba902b7""#,
    );
    assert_eq!(e.partitionkey(), Some("meter-7"));
    assert_eq!(e.sequence(), Some("0042"));
    assert_eq!(e.dataref().unwrap(), Some("https://store.example.com/blob/1"));
    assert_eq!(e.tracestate(), Some("rojo=00f067aa0ba902b7"));
    let r = read(r#","dataref":"a b""#).dataref().unwrap_err();
    assert_eq!(r.attribute(), Some("dataref"));
}
