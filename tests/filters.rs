//! Runs every filter vector in `tests/vectors/filters/`: the Knative Eventing suite, the
//! CESQL TCK's Subscriptions API recreations and this crate's own cases.
//!
//! An invalid filter is refused, never matched as "everything"; nesting depth and node
//! count are bounded by `Limits`.
#![cfg(feature = "json")]

use cloudevents_kit::{Limits, filter::Filters, json};
use serde_json::Value;

fn run(file: &str) -> usize {
    let path = format!("{}/tests/vectors/filters/{file}", env!("CARGO_MANIFEST_DIR"));
    let doc: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let cases = doc["cases"].as_array().unwrap();
    let mut failures = Vec::new();
    for case in cases {
        let name = case["name"].as_str().unwrap();
        let mut limits = Limits::DEFAULT;
        if let Some(l) = case.get("limits") {
            if let Some(d) = l.get("filter_depth") {
                limits.filter_depth = usize::try_from(d.as_u64().unwrap()).unwrap();
            }
            if let Some(n) = l.get("filter_nodes") {
                limits.filter_nodes = usize::try_from(n.as_u64().unwrap()).unwrap();
            }
        }
        let event = json::from_slice(case["event"].to_string().as_bytes())
            .unwrap_or_else(|r| panic!("{file}: {name}: the event is refused: {r}"));
        let got = match Filters::parse_with(&limits, &case["filters"].to_string()) {
            Err(_) => "invalid",
            Ok(filters) => {
                // Display writes JSON that parses back to the same filters.
                let again = Filters::parse_with(&limits, &filters.to_string()).unwrap();
                assert_eq!(again, filters, "{file}: {name}: Display does not round-trip");
                if filters.matches(&event) { "match" } else { "no-match" }
            }
        };
        let want = case["expect"].as_str().unwrap();
        if got != want {
            failures.push(format!("{name}: expected {want}, got {got}"));
        }
    }
    assert!(failures.is_empty(), "{file}:\n{}", failures.join("\n"));
    cases.len()
}

#[test]
fn knative_eventing_suite() {
    assert!(run("knative.json") >= 70);
}

#[test]
fn cesql_tck_subscriptions_api_recreations() {
    assert!(run("cesql-tck.json") >= 25);
}

#[test]
fn cloudevents_kit_semantics() {
    assert!(run("cloudevents-kit.json") >= 35);
}

#[test]
fn default_limits() {
    use cloudevents_kit::Refusal;
    let deep = format!("[{}{{\"exact\":{{\"id\":\"1\"}}}}{}]", "{\"not\":".repeat(32), "}".repeat(32));
    assert!(matches!(Filters::parse(&deep), Err(Refusal::TooLarge { limit: "filter_depth", .. })));
    let ok = format!("[{}{{\"exact\":{{\"id\":\"1\"}}}}{}]", "{\"not\":".repeat(31), "}".repeat(31));
    assert!(Filters::parse(&ok).is_ok());
    let leaves = vec![r#"{"exact":{"id":"1"}}"#; 1_025].join(",");
    let wide = format!(r#"[{{"any":[{leaves}]}}]"#);
    assert!(matches!(Filters::parse(&wide), Err(Refusal::TooLarge { limit: "filter_nodes", .. })));
}

#[test]
fn other_dialects_are_unsupported() {
    use cloudevents_kit::Refusal;
    let r = Filters::parse(r#"[{"xpath":"/a"}]"#).unwrap_err();
    assert!(matches!(&r, Refusal::UnsupportedDialect { dialect } if &**dialect == "xpath"), "{r}");
}
