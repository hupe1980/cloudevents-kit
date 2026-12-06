//! Builds an event and writes it in every form the crate supports: the JSON format,
//! HTTP binary and structured mode, and a Kafka record keyed by `partitionkey`.
//!
//! `cargo run --example produce`

use cloudevents_kit::{Data, Event, Refusal, http, json, kafka};
use serde::Serialize;

#[derive(Serialize)]
struct OrderPlaced<'a> {
    order: &'a str,
    total_cents: u64,
}

fn main() -> Result<(), Refusal> {
    let event =
        Event::builder("b0e8b1b2-5f6e-4f3c-9d1e-0c6f6f1a2b3c", "/shop/orders", "com.example.order.placed")
            .subject("order/1042")
            .time("2026-12-06T09:30:00Z")
            .data(Data::json(&OrderPlaced { order: "1042", total_cents: 4_990 })?)
            .partitionkey("customer-7")
            .traceparent("00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01")
            .build()?;

    println!("{event}");
    println!("\nJSON format:\n{}", String::from_utf8_lossy(&json::to_vec(&event)));

    let binary = http::binary(&event);
    println!("\nHTTP binary mode:");
    for (name, value) in &binary.headers {
        println!("  {name}: {value}");
    }
    println!("  body: {}", String::from_utf8_lossy(&binary.body));

    let structured = http::structured(&event);
    println!("\nHTTP structured mode: content-type {}", structured.header("content-type").unwrap_or("?"));

    let record = kafka::binary(&event, kafka::Key::PartitionKey)?;
    println!(
        "\nKafka record: key {:?}, {} headers",
        record.key.as_deref().map(String::from_utf8_lossy),
        record.headers.len()
    );
    Ok(())
}
