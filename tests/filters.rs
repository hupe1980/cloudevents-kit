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
    assert!(matches!(
        Filters::parse(&deep).unwrap_err().cause(),
        Refusal::TooLarge { limit: "filter_depth", .. }
    ));
    let ok = format!("[{}{{\"exact\":{{\"id\":\"1\"}}}}{}]", "{\"not\":".repeat(31), "}".repeat(31));
    assert!(Filters::parse(&ok).is_ok());
    let leaves = vec![r#"{"exact":{"id":"1"}}"#; 1_025].join(",");
    let wide = format!(r#"[{{"any":[{leaves}]}}]"#);
    assert!(matches!(
        Filters::parse(&wide).unwrap_err().cause(),
        Refusal::TooLarge { limit: "filter_nodes", .. }
    ));
}

#[test]
fn other_dialects_are_unsupported() {
    use cloudevents_kit::Refusal;
    let r = Filters::parse(r#"[{"xpath":"/a"}]"#).unwrap_err();
    assert!(matches!(&r, Refusal::InFilter { path, .. } if &**path == "/0"), "{r}");
    assert!(matches!(r.cause(), Refusal::UnsupportedDialect { dialect } if &**dialect == "xpath"), "{r}");
}

fn refusal(json: &str) -> cloudevents_kit::Refusal {
    Filters::parse(json).unwrap_err()
}

fn path(r: &cloudevents_kit::Refusal) -> Option<&str> {
    match r {
        cloudevents_kit::Refusal::InFilter { path, .. } => Some(path),
        _ => None,
    }
}

#[test]
fn every_problem_has_a_code_a_sentence_and_a_place() {
    use cloudevents_kit::{Refusal, filter::FilterProblem as P};
    for (json, problem, at, code) in [
        ("[", P::NotJson, None, "not-json"),
        ("{}", P::NotAList, None, "not-a-list"),
        (r#"["x"]"#, P::NotAnObject, Some("/0"), "not-an-object"),
        (r#"[{"not":[]}]"#, P::NotAnObject, Some("/0/not"), "not-an-object"),
        ("[{}]", P::DialectCount, Some("/0"), "dialect-count"),
        (r#"[{"exact":[]}]"#, P::EntriesNotAnObject, Some("/0/exact"), "entries-not-an-object"),
        (r#"[{"exact":{}}]"#, P::NoEntries, Some("/0/exact"), "no-entries"),
        (r#"[{"exact":{"Type":"x"}}]"#, P::AttributeName, Some("/0/exact/Type"), "attribute-name"),
        (r#"[{"exact":{"type":""}}]"#, P::EmptyValue, Some("/0/exact/type"), "empty-value"),
        (r#"[{"exact":{"n":1}}]"#, P::ValueNotAString, Some("/0/exact/n"), "value-not-a-string"),
        (r#"[{"all":{}}]"#, P::CompositeNotAList, Some("/0/all"), "composite-not-a-list"),
        (r#"[{"any":[]}]"#, P::EmptyComposite, Some("/0/any"), "empty-composite"),
        (r#"[{"sql":true}]"#, P::SqlNotAString, Some("/0/sql"), "sql-not-a-string"),
    ] {
        let r = refusal(json);
        assert_eq!(r.cause(), &Refusal::InvalidFilter { problem }, "{json}");
        assert_eq!(path(&r), at, "{json}");
        assert_eq!((r.code(), problem.code()), ("invalid-filter", code), "{json}");
        let sentence = problem.to_string();
        assert!(sentence.contains("MUST") || problem == P::NotJson, "{sentence}");
        assert!(!sentence.contains("must"), "{sentence}");
    }
}

#[test]
fn the_path_names_the_failing_filter() {
    use cloudevents_kit::Refusal;
    let r = refusal(r#"[{"exact":{"type":"a"}},{"all":[{"prefix":{"type":"b"}},{"not":{"xpath":"/a"}}]}]"#);
    assert_eq!(path(&r), Some("/1/all/1/not"));
    assert_eq!(r.code(), "unsupported-dialect");
    assert_eq!(
        r.to_string(),
        "filter at `/1/all/1/not`: filter dialect `xpath` is not supported; supported: exact, prefix, \
         suffix, all, any, not, sql [SUB §3.2.1]"
    );
    let r = refusal(r#"[{"cesql":"type ="}]"#);
    assert_eq!(path(&r), Some("/0/cesql"));
    assert!(matches!(r.cause(), Refusal::InvalidExpression { position: 6, .. }));
    let deep = format!("[{}{{\"exact\":{{\"a\":\"b\"}}}}{}]", "{\"not\":".repeat(32), "}".repeat(32));
    let r = refusal(&deep);
    assert_eq!(path(&r), Some(&*format!("/0{}", "/not".repeat(32))));
    assert_eq!(r.code(), "too-large");
}

#[test]
fn a_path_is_escaped_for_json_pointer_and_for_logs() {
    let r = refusal(r#"[{"exact":{"a/b~c\n\u001b[2J":"x"}}]"#);
    assert_eq!(path(&r), Some("/0/exact/a~1b~0c\n\u{1b}[2J"));
    let line = r.to_string();
    assert!(line.contains("a~1b~0c\\u{a}\\u{1b}[2J"), "{line}");
    assert!(!line.chars().any(char::is_control), "{line}");
    let long = format!(r#"[{{"exact":{{"{}":"x"}}}}]"#, "A".repeat(10_000));
    assert!(refusal(&long).to_string().len() < 400);
}

#[test]
fn one_filter_parses_alone() {
    use cloudevents_kit::{
        Refusal,
        filter::{Filter, FilterProblem},
    };
    let f = Filter::parse(r#"{"prefix":{"type":"com.example."}}"#).unwrap();
    assert_eq!(f, Filter::prefix("type", "com.example.").unwrap());
    let r = Filter::parse(r#"{"any":[{"exact":{"type":"a"}},{"exact":{"type":""}}]}"#).unwrap_err();
    assert_eq!(path(&r), Some("/any/1/exact/type"));
    assert_eq!(
        Filter::parse("{}").unwrap_err(),
        Refusal::InvalidFilter { problem: FilterProblem::DialectCount }
    );
    let limits = Limits { filter_depth: 1, ..Limits::DEFAULT };
    assert_eq!(
        Filter::parse_with(&limits, r#"{"not":{"exact":{"a":"b"}}}"#).unwrap_err().code(),
        "too-large"
    );
}

/// fieldlink's answer table, written on problem, path and cause: no text matching, no
/// filter parsed alone.
#[test]
fn a_service_maps_refusals_without_reading_text() {
    use cloudevents_kit::{Refusal, filter::FilterProblem as P};
    #[derive(Debug, PartialEq)]
    enum Fault {
        Shape,
        Dialect,
        Empty,
        Value,
        Expression(usize),
        TooLarge,
    }
    let fault = |r: &Refusal| match r.cause() {
        Refusal::UnsupportedDialect { .. } => Fault::Dialect,
        Refusal::InvalidExpression { position, .. } => Fault::Expression(*position),
        Refusal::TooLarge { .. } => Fault::TooLarge,
        Refusal::InvalidFilter { problem: P::EmptyComposite | P::NoEntries } => Fault::Empty,
        Refusal::InvalidFilter { problem: P::EmptyValue | P::AttributeName } => Fault::Value,
        _ => Fault::Shape,
    };
    let list = r#"[{"exact":{"type":"a"}},"x",{},{"exact":{"type":"a"},"prefix":{"type":"b"}},
        {"glob":{"type":"de.*"}},{"any":[]},{"all":[]},{"exact":{"type":""}},
        {"exact":{"data.reason":"x"}},{"sql":"type = "},{"sql":"NOSUCH(type)"}]"#;
    let items: Vec<serde_json::Value> = serde_json::from_str(list).unwrap();
    let expected = [
        None,
        Some(Fault::Shape),
        Some(Fault::Shape),
        Some(Fault::Shape),
        Some(Fault::Dialect),
        Some(Fault::Empty),
        Some(Fault::Empty),
        Some(Fault::Value),
        Some(Fault::Value),
        Some(Fault::Expression(7)),
        Some(Fault::Expression(0)),
    ];
    for (i, want) in expected.into_iter().enumerate() {
        // Each filter after a valid prefix, so the path carries its index.
        let doc = format!("[{},{}]", items[0], items[i]);
        let got = Filters::parse(&doc).err().map(|r| {
            assert!(path(&r).is_some_and(|p| p.starts_with("/1")), "{doc}: {r}");
            fault(&r)
        });
        assert_eq!(got, want, "{doc}");
    }
}
