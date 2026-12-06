//! Every event `json::to_vec` writes validates against the official CloudEvents JSON
//! schema [JSON §2.4], with format checks (`uri-reference`, `uri`, `date-time`) on.
//!
//! `oracles/schema/cloudevents.json` is copied unchanged from
//! <https://github.com/cloudevents/spec/blob/main/cloudevents/formats/cloudevents.json>
//! (CloudEvents specification, Apache License 2.0, Copyright The CloudEvents Authors).

mod common;

use std::sync::LazyLock;

use cloudevents_kit::json;
use jsonschema::Validator;
use proptest::prelude::*;

static VALIDATOR: LazyLock<Validator> = LazyLock::new(|| {
    let schema: serde_json::Value = serde_json::from_str(include_str!("../schema/cloudevents.json")).unwrap();
    jsonschema::options().should_validate_formats(true).build(&schema).unwrap()
});

fn check(bytes: &[u8]) -> Result<(), String> {
    let instance: serde_json::Value = serde_json::from_slice(bytes).unwrap();
    let errors: Vec<String> = VALIDATOR.iter_errors(&instance).map(|e| e.to_string()).collect();
    if errors.is_empty() { Ok(()) } else { Err(errors.join("; ")) }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 1024, failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn written_events_satisfy_the_schema(e in common::event()) {
        let bytes = json::to_vec(&e);
        prop_assert!(check(&bytes).is_ok(), "{:?}: {}", String::from_utf8_lossy(&bytes), check(&bytes).unwrap_err());
    }

    #[test]
    fn written_batches_satisfy_the_schema(events in proptest::collection::vec(common::event(), 0..4)) {
        let batch: Vec<serde_json::Value> = serde_json::from_slice(&json::batch_to_vec(&events)).unwrap();
        for event in batch {
            prop_assert!(VALIDATOR.is_valid(&event), "{event}");
        }
    }
}

/// The schema is a real check: it refuses what it should.
#[test]
fn schema_refuses_invalid_events() {
    for bad in [
        r#"{"specversion":"1.0","source":"/s","type":"t"}"#,
        r#"{"specversion":"1.0","id":"","source":"/s","type":"t"}"#,
        r#"{"specversion":"1.0","id":"1","source":"/s","type":"t","time":"yesterday"}"#,
        r#"{"specversion":"1.0","id":"1","source":"/s","type":"t","data":1,"data_base64":"AQ=="}"#,
    ] {
        assert!(check(bad.as_bytes()).is_err(), "{bad}");
    }
}
