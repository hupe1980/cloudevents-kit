+++
title = "Getting started"
description = "Add cloudevents-kit, receive an event over HTTP, build and send one, and handle refusals."
weight = 10

[extra]
seo_title = "Getting started with CloudEvents in Rust"
+++

New to CloudEvents? [CloudEvents in ten minutes](@/docs/basics.md) covers attributes,
modes and bindings first.

## Add the crate

```toml
[dependencies]
cloudevents-kit = "0.3"
# Take an axum or hyper `&http::HeaderMap` as it is:
# cloudevents-kit = { version = "0.3", features = ["http"] }
# No std, no dependencies (binary mode on HTTP and Kafka only):
# cloudevents-kit = { version = "0.3", default-features = false }
```

| Feature | Default | Adds | Dependencies |
|---|---|---|---|
| `json` | yes | the JSON format, structured and batched mode, `Data::json`, `data_as`, `Filters::parse` | `serde`, `serde_json` |
| `http` | | `&http::HeaderMap` as headers, `Message::header_map` (needs `std`) | `http` |
| `jiff` | | `Timestamp` to and from `jiff::Timestamp` | `jiff` |
| `time` | | `Timestamp` to and from `time::OffsetDateTime` | `time` |

MSRV is Rust 1.85 (1.88 with `time`).

## Receive

{{ <rust_file path="includes/snippet-receive.md" /> }}

`http::read` takes the headers and the body of a request (or a response) and returns an
[`Event`](https://docs.rs/cloudevents-kit/latest/cloudevents_kit/struct.Event.html) or a
`Refusal`. It finds the mode from `Content-Type` and checks every rule before it returns,
so the event in your hand is valid: `event.id()`, `event.source()`, `event.ty()` are
there, `event.time()` is a real timestamp. [Receiving](@/docs/receiving.md) covers
headers from your framework, batches and limits.

With the `json` feature, decode JSON data into your type with serde:

{% <rust> %}
```rust
# #[cfg(feature = "json")] {
use cloudevents_kit::http;
use serde::Deserialize;

#[derive(Deserialize)]
struct Reading { volts: f64 }

let headers = [("ce-specversion", "1.0"), ("ce-id", "1"), ("ce-source", "/meters/7"),
               ("ce-type", "com.example.reading"), ("content-type", "application/json")];
let event = http::read(&headers, br#"{"volts":230.1}"#)?;
let reading: Reading = event.data_as()?;
assert_eq!(reading.volts, 230.1);
# }
# Ok::<(), cloudevents_kit::Refusal>(())
```
{% </rust> %}

`data_as` decodes only when the event says its data is JSON; bytes sent as
`application/octet-stream` are refused rather than guessed at.

## Produce

{{ <rust_file path="includes/snippet-produce.md" /> }}

`Event::builder` takes the three attributes every event needs; setters add the rest, and
`build` checks everything at once. `http::binary` returns a `Message`: header pairs and a
body for whatever HTTP client you use. [Producing](@/docs/producing.md) covers data
kinds, structured mode, batches and Kafka.

## When an event is refused

Every failure is one type,
[`Refusal`](https://docs.rs/cloudevents-kit/latest/cloudevents_kit/enum.Refusal.html),
with a stable code for metrics and dead-letter queues and the attribute it is about:

{% <rust> %}
```rust
use cloudevents_kit::http;

let headers = [("ce-specversion", "1.0"), ("ce-id", "1"), ("ce-source", "/s"),
               ("ce-type", "t"), ("ce-time", "2026-02-30T09:00:00Z")];
let refusal = http::read(&headers, b"").unwrap_err();
assert_eq!(refusal.code(), "invalid-attribute");
assert_eq!(refusal.attribute(), Some("time"));
println!("{refusal}"); // one line, citing the rule; peer text escaped
```
{% </rust> %}

An HTTP receiver answers a refusal with `400 Bad Request`; the code makes a good
problem+json `type`. [Refusals](@/docs/refusals.md) lists every code.

## Try the examples

```sh
cargo run --example produce   # one event as JSON, HTTP binary and structured, Kafka
cargo run --example receive   # an HTTP receiver with a profile, and its refusals
cargo run --example route     # subscriptions with filters, as a broker routes
```
