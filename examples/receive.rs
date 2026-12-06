//! Reads events as an HTTP receiver does: whatever mode the sender chose, checked
//! against a receiver profile, and refused with a stable code and a named reason.
//!
//! `cargo run --example receive`

use cloudevents_kit::{Profile, http};
use serde::Deserialize;

/// What this receiver requires of every event.
const PROFILE: Profile = Profile::new()
    .require(&["subject", "time"])
    .allow(&[("type", &["com.example.order.placed", "com.example.order.cancelled"])]);

#[derive(Deserialize)]
struct Order {
    order: String,
}

/// A request as a server sees it: a label for the output, headers and body.
type Request<'a> = (&'a str, &'a [(&'a str, &'a str)], &'a str);

fn main() {
    let requests: [Request<'_>; 4] = [
        (
            "binary mode",
            &[
                ("ce-specversion", "1.0"),
                ("ce-id", "1"),
                ("ce-source", "/shop"),
                ("ce-type", "com.example.order.placed"),
                ("ce-subject", "order/1"),
                ("ce-time", "2026-12-06T09:30:00Z"),
                ("content-type", "application/json"),
            ],
            r#"{"order":"1"}"#,
        ),
        (
            "structured mode",
            &[("content-type", "application/cloudevents+json")],
            r#"{"specversion":"1.0","id":"2","source":"/shop","type":"com.example.order.placed",
               "subject":"order/2","time":"2026-12-06T09:31:00Z","data":{"order":"2"}}"#,
        ),
        (
            "missing what the profile requires",
            &[
                ("ce-specversion", "1.0"),
                ("ce-id", "3"),
                ("ce-source", "/shop"),
                ("ce-type", "com.example.order.placed"),
            ],
            "",
        ),
        ("not a CloudEvent", &[("content-type", "text/plain")], "hello"),
    ];

    for (label, headers, body) in requests {
        let outcome = http::read(headers, body.as_bytes()).and_then(|event| {
            PROFILE.check(&event)?;
            Ok(event)
        });
        match outcome {
            Ok(event) => match event.data_as::<Order>() {
                Ok(order) => println!("{label}: accepted {event}, order {}", order.order),
                Err(refusal) => {
                    println!("{label}: accepted {event}, but its data is not an order: {refusal}");
                }
            },
            Err(refusal) => println!("{label}: refused [{}] {refusal}", refusal.code()),
        }
    }
}
