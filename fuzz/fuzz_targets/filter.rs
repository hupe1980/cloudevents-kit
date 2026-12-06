//! Subscriptions API filters fed arbitrary text: never panics; an accepted filter list
//! evaluates, and its written form parses back to the same list with the same verdict.
#![no_main]

use std::sync::LazyLock;

use cloudevents_kit::{Data, Event, filter::Filters};
use libfuzzer_sys::fuzz_target;

static EVENT: LazyLock<Event> = LazyLock::new(|| {
    Event::builder("A234-1234-1234", "/mycontext/subcontext", "com.example.order.placed")
        .subject("order/42")
        .time("2026-01-01T01:00:00+01:00")
        .dataschema("https://example.com/schema")
        .extension("count", 7)
        .extension("flag", true)
        .extension("blob", &b"\x00\xff"[..])
        .partitionkey("p-1")
        .data(Data::json_text(r#"{"a":1}"#).unwrap())
        .build()
        .unwrap()
});

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else { return };
    let Ok(filters) = Filters::parse(text) else { return };
    let verdict = filters.matches(&EVENT);
    let written = filters.to_string();
    let again = Filters::parse(&written).unwrap_or_else(|r| panic!("{written} does not parse back: {r}"));
    assert_eq!(again, filters, "{written}");
    assert_eq!(again.matches(&EVENT), verdict);
    assert_eq!(again.to_string(), written);
});
