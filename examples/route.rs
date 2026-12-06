//! Routes events to subscribers by their Subscriptions API filters, as a broker does.
//! Each subscription's filters come as JSON; an invalid one is refused when it is
//! registered, never matched as "everything".
//!
//! `cargo run --example route`

use cloudevents_kit::{Event, Refusal, filter::Filters};

fn main() -> Result<(), Refusal> {
    let subscriptions = [
        ("billing", r#"[{"exact":{"type":"com.example.order.placed"}}]"#),
        ("audit", r#"[{"prefix":{"type":"com.example."}},{"not":{"exact":{"source":"/test"}}}]"#),
        ("eu-only", r#"[{"any":[{"suffix":{"source":"/eu"}},{"exact":{"dataregulation":"gdpr"}}]}]"#),
        ("large-orders", r#"[{"sql":"type LIKE 'com.example.order.%' AND amount >= 100"}]"#),
    ];
    let routes = subscriptions
        .iter()
        .map(|(name, json)| Ok((*name, Filters::parse(json)?)))
        .collect::<Result<Vec<_>, Refusal>>()?;

    for broken in [r#"[{"exact":{"Type":"x"}}]"#, r#"[{"sql":"type = 'a' OR type = 'b' AND amount > 1"}]"#] {
        let refusal = Filters::parse(broken).err().map(|r| r.to_string()).unwrap_or_default();
        println!("an invalid filter is refused: {refusal}");
    }

    let events = [
        Event::builder("1", "/shop/eu", "com.example.order.placed").extension("amount", 250).build()?,
        Event::builder("2", "/test", "com.example.order.cancelled").build()?,
        Event::builder("3", "/shop/us", "org.other.ping").build()?,
    ];
    for event in &events {
        let to: Vec<&str> = routes.iter().filter(|(_, f)| f.matches(event)).map(|(n, _)| *n).collect();
        println!("{event} -> {to:?}");
    }
    Ok(())
}
