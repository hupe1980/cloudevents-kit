//! CloudEvents SQL expressions fed arbitrary text: parsing and evaluation never panic;
//! an accepted expression's text parses back to an equal expression with the same
//! result.
#![no_main]

use std::sync::LazyLock;

use cloudevents_kit::{Event, Limits, sql::Expression};
use libfuzzer_sys::fuzz_target;

static EVENT: LazyLock<Event> = LazyLock::new(|| {
    Event::builder("A234-1234-1234", "/mycontext/subcontext", "com.example.order.placed")
        .subject("örder/42 😀")
        .time("2026-01-01T01:00:00+01:00")
        .dataschema("https://example.com/schema")
        .extension("count", 7)
        .extension("min", i32::MIN)
        .extension("flag", true)
        .extension("text", "10")
        .extension("blob", &b"\x00\xff"[..])
        .build()
        .unwrap()
});

/// Small limits, so the string cap and the node bound are reached quickly.
const LIMITS: Limits = Limits { attribute_bytes: 4 << 10, ..Limits::DEFAULT };

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else { return };
    let Ok(expr) = Expression::parse_with(&LIMITS, text) else { return };
    let eval = expr.evaluate(&EVENT);
    let _ = expr.matches(&EVENT);
    let written = expr.to_string();
    let again = Expression::parse_with(&LIMITS, &written)
        .unwrap_or_else(|r| panic!("{written:?} does not parse back: {r}"));
    assert_eq!(again, expr, "{written:?}");
    assert_eq!(again.evaluate(&EVENT), eval);
});
