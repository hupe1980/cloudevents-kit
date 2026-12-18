# cloudevents-kit

**Strict, sans-I/O CloudEvents for Rust: an event that exists is valid, a bad one is
refused with a stable code and a reason that cites the specification, and the core is
`no_std` without a single dependency.**

[![CI](https://github.com/hupe1980/cloudevents-kit/actions/workflows/ci.yml/badge.svg)](https://github.com/hupe1980/cloudevents-kit/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue)](#license)
[![unsafe](https://img.shields.io/badge/unsafe-forbidden-success)](https://github.com/hupe1980/cloudevents-kit/blob/main/src/lib.rs)

**[Documentation](https://hupe1980.github.io/cloudevents-kit/) · [API reference](https://docs.rs/cloudevents-kit)**

> 🚧 **Experimental.** Checked against every example of the CloudEvents 1.0.2 documents,
> the Knative Eventing filter suite, the CESQL TCK, the official JSON Schema, the
> deliveries Azure Event Grid, Google Eventarc, Dapr and Knative document, and the
> `cloudevents-sdk` crate as a peer. The API may still change before 1.0.

Receive an event, whatever mode the sender chose:

```rust
use cloudevents_kit::http;

// Any headers: a `&http::HeaderMap` (feature `http`), a slice of pairs, an iterator.
let headers = [("ce-specversion", "1.0"), ("ce-id", "1"), ("ce-source", "/meters/7"),
               ("ce-type", "com.example.reading"), ("content-type", "text/plain")];
let event = http::read(&headers, b"230.1")?;
assert_eq!(event.ty(), "com.example.reading");
# Ok::<(), cloudevents_kit::Refusal>(())
```

Send one:

```rust
use cloudevents_kit::{Data, Event, http};

let event = Event::builder("1", "/meters/7", "com.example.reading")
    .datacontenttype("text/plain")
    .data(Data::text("230.1"))
    .build()?;
let message = http::binary(&event); // headers and body; send them with any client
assert_eq!(message.header("ce-source"), Some("/meters/7"));
# Ok::<(), cloudevents_kit::Refusal>(())
```

An invalid event cannot be built and is not read. The refusal says which rule it breaks,
with a code that is stable for metrics and dead-letter queues:

```rust
use cloudevents_kit::http;

let headers = [("ce-specversion", "1.0"), ("ce-id", "1"), ("ce-source", "/s"),
               ("ce-type", "t"), ("ce-time", "2026-02-30T09:00:00Z")];
let refusal = http::read(&headers, b"").unwrap_err();
assert_eq!(refusal.code(), "invalid-attribute");
assert_eq!(refusal.attribute(), Some("time"));
```

## What it does

| | |
|---|---|
| **Event** | the eight core attributes, extensions as `Boolean`, `Integer`, `String`, `Binary`, `URI`, `URI-reference` and `Timestamp`; every MUST checked when the event is built or read, so code that holds an `Event` never checks again |
| **Equality** | CloudEvents equality: attributes by canonical string, `time` by instant, data by bytes, so an event equals itself after any trip through a format or binding |
| **JSON format** | single events and batches; JSON data embedded as JSON, other bytes as `data_base64`; duplicate members refused; the `time` text and the data bytes kept exactly |
| **HTTP binding** | binary, structured and batched mode read from any headers; written as a `Message` (headers and body) for any client; the web hook validation handshake Azure Event Grid uses |
| **Kafka binding** | binary and structured mode, the record key from `partitionkey`, tombstones |
| **Extensions** | typed accessors and setters for partitioning, distributed tracing, correlation, sequence, dataref, auth context, data classification and deprecation; a typed setter's value is refused at build when its accessor would refuse it |
| **Profiles** | what a receiver requires, as a `const`: attributes, allowed values, known classification levels and regulations; a missing or unknown one is refused by name |
| **Filters** | the Subscriptions API dialects `exact`, `prefix`, `suffix`, `all`, `any`, `not` and `sql`: CloudEvents SQL v1.0, every TCK case passing, also as `sql::Expression` with the value and the error; an invalid filter is refused, never matched as "everything", with a JSON Pointer to it and a stable problem code |
| **Limits** | event, batch, attribute and filter sizes bounded before anything is built, with documented defaults |
| **Portability** | `no_std` + `alloc`, no dependencies without features; builds for Cortex-M and WebAssembly |

## A receiver

A profile says what this receiver needs; the readers already refused everything the
specification forbids.

```rust
use cloudevents_kit::{Classifications, Profile, ext::CLASSIFICATION_LEVELS, http};

const READINGS: Profile = Profile::new()
    .require(&["subject", "time"])
    .allow(&[("type", &["com.example.reading"])])
    .classification(Classifications {
        levels: CLASSIFICATION_LEVELS,
        regulations: &["GDPR"],
        categories: &[],
    });

let headers = [("ce-specversion", "1.0"), ("ce-id", "1"), ("ce-source", "/meters/7"),
               ("ce-type", "com.example.reading"), ("ce-subject", "meter-7"),
               ("ce-time", "2026-12-06T09:30:00Z"), ("ce-dataclassification", "internal")];
let event = http::read(&headers, b"")?;
READINGS.check(&event)?;
# Ok::<(), cloudevents_kit::Refusal>(())
```

With the `json` feature (on by default), `event.data_as::<T>()` decodes JSON data with
serde, and only when the event says it is JSON.

## A router

```rust
# #[cfg(feature = "json")] {
use cloudevents_kit::{Event, filter::Filters};

let billing = Filters::parse(r#"[{"prefix": {"type": "com.example.order."}},
                                 {"not": {"exact": {"source": "/test"}}}]"#)?;
let large = Filters::parse(r#"[{"sql": "type LIKE 'com.example.order.%' AND amount > 100"}]"#)?;
let event = Event::builder("1", "/shop", "com.example.order.placed").extension("amount", 250).build()?;
assert!(billing.matches(&event) && large.matches(&event));

// Never match-all: an invalid filter is refused, and the refusal says where.
let refusal = Filters::parse(r#"[{"prefix": {"type": "a."}}, {"exact": {"type": ""}}]"#).unwrap_err();
assert_eq!(refusal.to_string(),
    "filter at `/1/exact/type`: invalid filter: a value MUST NOT be empty [SUB §3.2.4]");
# }
# Ok::<(), cloudevents_kit::Refusal>(())
```

## Kafka

```rust
use cloudevents_kit::{Event, kafka::{self, Key}};

let event = Event::builder("1", "/meters/7", "com.example.reading")
    .partitionkey("meter-7")
    .build()?;
let record = kafka::binary(&event, Key::PartitionKey)?; // key, headers, value
assert_eq!(kafka::read(&record.headers, record.value.as_deref())?, event);
# Ok::<(), cloudevents_kit::Refusal>(())
```

## Features

| Feature | Default | Adds | Dependencies |
|---|---|---|---|
| `json` | yes | the JSON format, structured and batched mode, `Data::json`, `data_as`, `Filters::parse`, serde for `Event` | `serde`, `serde_json` |
| `http` | | `&http::HeaderMap` as headers, `Message::header_map` (needs `std`) | `http` |
| `jiff` | | `Timestamp` to and from `jiff::Timestamp` | `jiff` |
| `time` | | `Timestamp` to and from `time::OffsetDateTime` | `time` |

With `default-features = false` the crate has no dependencies and reads and writes binary
mode on HTTP and Kafka. MSRV is Rust 1.85 (1.88 with `time`).

## Compared with `cloudevents-sdk`

The official [`cloudevents-sdk`](https://crates.io/crates/cloudevents-sdk) integrates with
actix, axum, warp, poem, reqwest, rdkafka and NATS. Use it when those integrations are what
you need. cloudevents-kit is for systems that must refuse a bad event, explain why, and
run anywhere:

| | cloudevents-kit | cloudevents-sdk 0.9 |
|---|---|---|
| I/O | none: headers and bytes in, event out | framework integrations |
| `no_std`, no dependencies | yes | no |
| Extension names, `Integer` range, URI attributes | validated | not validated |
| `ce-data` header, duplicate attributes | refused | read as an extension / last one wins |
| `time` after a round trip | as sent | reformatted (`+01:00` → `Z`, `.12` → `.120`) |
| Percent-encoded HTTP header values | decoded | read as sent |
| Refusals | one enum, stable codes, the attribute named | several error types |
| Extensions with typed accessors, profiles | yes | no |
| Subscriptions API filters, CloudEvents SQL | yes | no |
| JSON read / write, one event | 1.0 µs / 0.3 µs | 1.8 µs / 0.4 µs |
| HTTP binary read, one event | 0.9 µs, every rule checked | 0.8 µs |

The differences are tested one by one in the repository's `oracles/` crate; the timings
are its `just bench` on one Apple M-series core.

## Security

The readers are built for input from anyone: every limit is checked before anything is
built, nothing panics (fuzzed; indexing, `unwrap` and `expect` are denied by lint), and
`Display` and `Debug` escape what the peer sent and never show data. A CloudEvent is not
authenticated: `source`, `authid` and the classification attributes are claims by the
sender. Authenticate the transport. See
[SECURITY.md](https://github.com/hupe1980/cloudevents-kit/blob/main/SECURITY.md) and
[THREAT_MODEL.md](https://github.com/hupe1980/cloudevents-kit/blob/main/THREAT_MODEL.md).

## Try it

```sh
cargo run --example produce   # one event as JSON, HTTP binary and structured, Kafka
cargo run --example receive   # an HTTP receiver with a profile, and its refusals
cargo run --example route     # subscriptions with filters, as a broker routes
```

## License

Licensed under either of [Apache License, Version 2.0](https://github.com/hupe1980/cloudevents-kit/blob/main/LICENSE-APACHE)
or [MIT license](https://github.com/hupe1980/cloudevents-kit/blob/main/LICENSE-MIT) at your
option.

Not affiliated with or endorsed by the CloudEvents project or the CNCF.
