//! CloudEvents SQL: the CESQL v1.0 TCK (every file in `tests/vectors/cesql/`), the
//! refusals and the limits.
//!
//! - every TCK case evaluates to the recorded value, with its type, and error kind.
//! - a malformed expression is refused with its byte offset, and so is a call to an
//!   unknown function in a `sql` filter.
//! - nesting, node count and string growth are bounded; integer operators are total.
//! - a filter passes an event only on Boolean `true` without an error.

use cloudevents_kit::{
    Event, Limits, Refusal,
    sql::{Expression, SqlError, SqlValue},
};

fn event() -> Event {
    Event::builder("1", "/shop/eu", "com.example.order.placed").extension("sequence", "10").build().unwrap()
}

#[cfg(feature = "json")]
mod tck {
    use cloudevents_kit::{
        json,
        sql::{Expression, SqlError, SqlValue},
    };
    use serde_json::{Value, json};

    /// The TCK's name for an error kind.
    fn tck_name(e: SqlError) -> &'static str {
        match e {
            SqlError::Math => "math",
            SqlError::Cast => "cast",
            SqlError::MissingAttribute => "missingAttribute",
            SqlError::MissingFunction => "missingFunction",
            SqlError::FunctionEvaluation => "functionEvaluation",
            _ => "generic",
        }
    }

    fn to_json(v: &SqlValue<'_>) -> Value {
        match v {
            SqlValue::Boolean(b) => json!(b),
            SqlValue::Integer(n) => json!(n),
            SqlValue::String(s) => json!(s),
        }
    }

    /// Runs one case; `Err` describes a failure.
    fn run_case(case: &Value) -> Result<(), String> {
        // YAML turned `TRUE`, `0` and `-10` into JSON scalars; their text is the
        // expression (keywords are case-insensitive).
        let text = match &case["expression"] {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        };
        let mut ev = case.get("event").cloned().unwrap_or_else(
            || json!({"specversion": "1.0", "id": "tck-id", "source": "/tck/source", "type": "tck.type"}),
        );
        if let (Some(Value::Object(over)), Value::Object(map)) = (case.get("eventOverrides"), &mut ev) {
            for (k, v) in over {
                map.insert(k.clone(), v.clone());
            }
        }
        let event = json::from_slice(ev.to_string().as_bytes()).map_err(|r| format!("event refused: {r}"))?;
        let want_error = case.get("error").and_then(Value::as_str);
        let expr = match Expression::parse(&text) {
            Err(r) if want_error == Some("parse") => {
                assert_eq!(r.code(), "invalid-expression");
                return Ok(());
            }
            Err(r) => return Err(format!("{text:?} does not parse: {r}")),
            Ok(_) if want_error == Some("parse") => return Err(format!("{text:?} parses")),
            Ok(e) => e,
        };
        assert_eq!(Expression::parse(&expr.to_string()).unwrap(), expr);
        let out = expr.evaluate(&event);
        let got = (to_json(&out.value), out.error.map(tck_name));
        let want = (case.get("result").cloned().unwrap_or(Value::Null), want_error);
        if got == want { Ok(()) } else { Err(format!("{text:?}: expected {want:?}, got {got:?}")) }
    }

    #[test]
    fn every_tck_case_passes() {
        let dir = format!("{}/tests/vectors/cesql", env!("CARGO_MANIFEST_DIR"));
        let mut files: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().path()).collect();
        files.sort();
        let (mut total, mut failures) = (0, Vec::new());
        for path in &files {
            let doc: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
            assert!(doc["source"].as_str().is_some_and(|s| s.contains("TCK")), "{}", path.display());
            for case in doc["tests"].as_array().unwrap() {
                total += 1;
                if let Err(e) = run_case(case) {
                    let file = path.file_name().unwrap().to_string_lossy();
                    failures.push(format!("{file}: {}: {e}", case["name"].as_str().unwrap()));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "{} of {total} TCK cases fail:\n{}",
            failures.len(),
            failures.join("\n")
        );
        assert!(files.len() >= 18 && total >= 275, "{} files, {total} cases", files.len());
    }
}

fn eval(src: &str) -> (SqlValue<'static>, Option<SqlError>) {
    let e = event();
    let x = Expression::parse(src).unwrap_or_else(|r| panic!("{src}: {r}"));
    let out = x.evaluate(&e);
    (out.value.into_owned(), out.error)
}

fn refusal(src: &str) -> Refusal {
    Expression::parse(src).unwrap_err()
}

// Values and errors.
#[test]
fn evaluation_values_and_errors() {
    assert_eq!(eval("INT('ABC')"), (SqlValue::Integer(0), Some(SqlError::Cast)));
    assert_eq!(eval("5 / 0"), (SqlValue::Integer(0), Some(SqlError::Math)));
    assert_eq!(eval("ABS(-2147483648)"), (SqlValue::Integer(i32::MAX), Some(SqlError::Math)));
    assert_eq!(
        eval("SUBSTRING('abc', 5)"),
        (SqlValue::String("".into()), Some(SqlError::FunctionEvaluation))
    );
    assert_eq!(eval("NOPE(1)"), (SqlValue::Boolean(false), Some(SqlError::MissingFunction)));
    assert_eq!(eval("LENGTH('ä')"), (SqlValue::Integer(1), None));
    assert_eq!(eval("EXISTS id"), (SqlValue::Boolean(true), None));
    assert_eq!(eval("false AND missing"), (SqlValue::Boolean(false), None));
}

// A broken expression is refused where it was written.
#[test]
fn parse_refusals_name_the_position() {
    for (src, position) in [
        ("type = 'a' AND", 14),
        ("type LIKE subject", 10),
        ("2147483648 = sequence", 0),
        ("type = 'a", 7),
        ("(type = 'a'", 11),
        ("type = 'a' 'b'", 11),
        ("type ; 1", 5),
        ("a OR b AND c", 7),
        ("(a OR b) XOR c AND d", 15),
    ] {
        let r = refusal(src);
        assert_eq!(r.code(), "invalid-expression", "{src}");
        assert!(matches!(r, Refusal::InvalidExpression { position: p, .. } if p == position), "{src}: {r:?}");
        assert!(r.to_string().contains("[CESQL §"), "{r}");
    }
    assert!(Expression::parse("-2147483648 = sequence").is_ok());
    assert!(refusal("type LIKE subject").to_string().contains("§3.4.3"));
}

#[test]
fn sql_filter_with_unknown_function_is_refused() {
    use cloudevents_kit::filter::Filter;
    for src in ["NOPE(type)", "CONCAT_WS()", "SUBSTRING('a', 1, 2, 3) = 'a'"] {
        let r = Filter::sql(src).unwrap_err();
        assert_eq!(r.code(), "invalid-expression", "{src}");
        assert!(r.to_string().contains("at byte 0"), "{r}");
        // An expression keeps it and evaluates it to false with an error.
        assert_eq!(eval(src).1, Some(SqlError::MissingFunction), "{src}");
    }
    assert_eq!(Filter::sql("type = ").unwrap_err().code(), "invalid-expression");
    assert!(Filter::sql("concat(type) = type").unwrap().matches(&event()));
}

#[cfg(feature = "json")]
#[test]
fn sql_filter_json_refusals() {
    use cloudevents_kit::filter::Filters;
    assert_eq!(Filters::parse(r#"[{"sql": "NOPE(type)"}]"#).unwrap_err().code(), "invalid-expression");
    let r = Filters::parse(r#"[{"cesql": "type = NOPE()"}]"#).unwrap_err();
    assert!(r.to_string().contains("at byte 7"), "{r}");
    assert_eq!(Filters::parse(r#"[{"sql": 1}]"#).unwrap_err().code(), "invalid-filter");
    assert_eq!(Filters::parse(r#"[{"sql": "type = 'a' AND"}]"#).unwrap_err().code(), "invalid-expression");
}

// Nesting and node count are bounded, without a stack overflow.
#[test]
fn nesting_and_node_limits() {
    let deep = format!("{}TRUE{}", "(".repeat(10_000), ")".repeat(10_000));
    assert!(matches!(refusal(&deep), Refusal::TooLarge { limit: "filter_depth", .. }), "{}", refusal(&deep));
    let nots = format!("{}TRUE", "NOT ".repeat(10_000));
    assert!(matches!(refusal(&nots), Refusal::TooLarge { limit: "filter_depth", .. }));
    let negs = format!("{}1", "- ".repeat(10_000));
    assert!(matches!(refusal(&negs), Refusal::TooLarge { limit: "filter_depth", .. }));
    let calls = format!("{}'a'{}", "LOWER(".repeat(10_000), ")".repeat(10_000));
    assert!(matches!(refusal(&calls), Refusal::TooLarge { limit: "filter_depth", .. }));
    let set = vec!["1"; 2_000].join(", ");
    assert!(matches!(refusal(&format!("1 IN ({set})")), Refusal::TooLarge { limit: "filter_nodes", .. }));
    let chain = vec!["id = 'x'"; 1_000].join(" OR ");
    assert!(matches!(refusal(&chain), Refusal::TooLarge { limit: "filter_nodes", .. }));
    // Wide is fine within the node limit: a chain of one level is not deep.
    let chain = vec!["id = 'x'"; 200].join(" OR ");
    assert_eq!(eval(&chain), (SqlValue::Boolean(false), None));
    let limits = Limits { filter_depth: 3, ..Limits::DEFAULT };
    assert!(Expression::parse_with(&limits, "NOT TRUE").is_ok());
    assert!(Expression::parse_with(&limits, "NOT NOT NOT TRUE").is_err());
}

// String growth is bounded by attribute_bytes.
#[test]
fn string_results_are_capped() {
    let kib = "x".repeat(1024);
    let big = Event::builder("1", "/s", "t").extension("big", kib.as_str()).build().unwrap();
    let mut src = String::from("big");
    for _ in 0..8 {
        src = format!("CONCAT({src}, {src})");
    }
    let limits = Limits { attribute_bytes: 64 << 10, filter_nodes: 4_096, ..Limits::DEFAULT };
    let expr = Expression::parse_with(&limits, &src).unwrap();
    let out = expr.evaluate(&big);
    // 2^8 KiB would be 256 KiB; the 128 KiB step is already over 64 KiB.
    assert_eq!((out.value, out.error), (SqlValue::String("".into()), Some(SqlError::FunctionEvaluation)));
    let small = Limits { attribute_bytes: 4, ..Limits::DEFAULT };
    let e = event();
    for (src, value, error) in [
        ("UPPER('abcde')", "", Some(SqlError::FunctionEvaluation)),
        ("UPPER('abcd')", "ABCD", None),
        ("CONCAT_WS('-', 'abc', 'd')", "", Some(SqlError::FunctionEvaluation)),
        ("STRING(sequence)", "10", None),
        ("STRING(type)", "", Some(SqlError::FunctionEvaluation)),
    ] {
        let x = Expression::parse_with(&small, src).unwrap();
        let out = x.evaluate(&e);
        assert_eq!((out.value, out.error), (SqlValue::String(value.into()), error), "{src}");
    }
}

// Total integer arithmetic and character-safe slicing.
#[test]
fn integer_operators_are_total() {
    assert_eq!(eval("-2147483648 / -1"), (SqlValue::Integer(i32::MIN), Some(SqlError::Math)));
    assert_eq!(eval("-2147483648 % -1"), (SqlValue::Integer(0), None));
    assert_eq!(eval("2147483647 + 1"), (SqlValue::Integer(i32::MIN), Some(SqlError::Math)));
    assert_eq!(eval("2147483647 * 2"), (SqlValue::Integer(-2), Some(SqlError::Math)));
    assert_eq!(eval("-2147483648 - 1"), (SqlValue::Integer(i32::MAX), Some(SqlError::Math)));
    assert_eq!(eval("-(-2147483648)"), (SqlValue::Integer(i32::MIN), Some(SqlError::Math)));
    assert_eq!(eval("ABS(-2147483648)"), (SqlValue::Integer(i32::MAX), Some(SqlError::Math)));
    assert_eq!(eval("INT('-2147483648') - 0"), (SqlValue::Integer(i32::MIN), None));
}

#[test]
fn multibyte_slicing_never_panics() {
    let text = "aä€😀b";
    let event = Event::builder("1", "/s", "t").extension("u", text).build().unwrap();
    for p in -8..=8 {
        for n in -2..=8 {
            for src in [
                format!("LEFT(u, {n})"),
                format!("RIGHT(u, {n})"),
                format!("SUBSTRING(u, {p})"),
                format!("SUBSTRING(u, {p}, {n})"),
            ] {
                let x = Expression::parse(&src).unwrap();
                let out = x.evaluate(&event);
                let SqlValue::String(s) = out.value else { panic!("{src}") };
                assert!(text.contains(&*s), "{src}: {s}");
            }
        }
    }
    let x = Expression::parse("SUBSTRING(u, -3, 2)").unwrap();
    assert_eq!(x.evaluate(&event).value, SqlValue::String("€😀".into()));
}

// A filter passes only Boolean true without an error.
#[test]
fn only_true_without_error_matches() {
    let e = event();
    let m = |src: &str| Expression::parse(src).unwrap().matches(&e);
    assert!(m("type LIKE 'com.example.%'"));
    assert!(m("sequence = 10"));
    assert!(!m("missing = 'x'"));
    assert!(!m("NOT (missing = 'x')"));
    assert!(!m("type"));
    assert!(!m("1"));
    assert!(!m("NOT 10"));
    assert!(!m("FALSE OR INT('x') = 0"));
    assert!(m("TRUE OR INT('x') = 0"));
    let other = Event::builder("1", "/s", "org.other").build().unwrap();
    assert!(!Expression::parse("type LIKE 'com.example.%'").unwrap().matches(&other));
}

#[cfg(feature = "json")]
#[test]
fn knative_key_reads_and_writes_as_sql() {
    use cloudevents_kit::filter::Filters;
    let f = Filters::parse(r#"[{"cesql": "EXISTS subject"}]"#).unwrap();
    assert_eq!(f.to_string(), r#"[{"sql":"EXISTS subject"}]"#);
    assert_eq!(Filters::parse(&f.to_string()).unwrap(), f);
    let f = Filters::parse(r#"[{"sql": "type LIKE 'com.example.%'"}]"#).unwrap();
    assert!(f.matches(&event()));
}

#[cfg(feature = "json")]
#[test]
fn sql_counts_toward_the_filter_limits() {
    use cloudevents_kit::filter::Filters;
    let limits = Limits { filter_depth: 4, ..Limits::DEFAULT };
    let ok = r#"[{"not": {"sql": "NOT NOT TRUE"}}]"#;
    assert!(Filters::parse_with(&limits, ok).is_ok());
    let deep = r#"[{"not": {"not": {"sql": "NOT NOT TRUE"}}}]"#;
    assert!(matches!(
        Filters::parse_with(&limits, deep).unwrap_err().cause(),
        Refusal::TooLarge { limit: "filter_depth", .. }
    ));
    let limits = Limits { filter_nodes: 5, ..Limits::DEFAULT };
    let wide = r#"[{"exact": {"id": "1", "type": "t"}}, {"sql": "1 IN (1, 2)"}]"#;
    assert!(matches!(
        Filters::parse_with(&limits, wide).unwrap_err().cause(),
        Refusal::TooLarge { limit: "filter_nodes", .. }
    ));
}
