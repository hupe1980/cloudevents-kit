+++
title = "Limits"
description = "The bounds cloudevents-kit applies to every input a peer controls: event and batch size, events per batch, attributes, id length and filter size, with their defaults."
weight = 90

[extra]
seo_title = "CloudEvents size limits for untrusted input in Rust"
+++

Every reader and the filter parser apply
[`Limits`](https://docs.rs/cloudevents-kit/latest/cloudevents_kit/struct.Limits.html)
before they build anything. Input beyond a bound is refused with `too-large`, naming the
limit, the bound and the size found. Nothing is clamped or cut.

| Field | Default | Bounds |
|---|---|---|
| `event_bytes` | 1 MiB | one event: a structured body, or a binary body plus its headers |
| `batch_bytes` | 1 MiB | one batch body |
| `batch_events` | 1,000 | events in one batch |
| `attributes` | 128 | attributes in one event, core and extensions |
| `attribute_bytes` | 64 KiB | one attribute value; a string a `sql` function builds |
| `id_bytes` | 256 | the `id`: ids are keys in deduplication stores and logs |
| `filter_depth` | 32 | nesting of `all`, `any`, `not` and `sql` sub-expressions in a parsed filter |
| `filter_nodes` | 1,024 | filters, entries, and `sql` operators and operands in a parsed filter list |

1 MiB per event is Azure Event Grid's maximum; the specification asks receivers to accept
at least 64 KiB. The plain readers (`http::read`, `kafka::read`, `json::from_slice`,
`Filters::parse`, …) use `Limits::DEFAULT`; each has a `_with` variant that takes others:

{% <rust> %}
```rust
use cloudevents_kit::{Limits, http};

// A batch receiver behind Azure Event Grid, which sends up to 5,000 events.
const BATCHES: Limits = Limits { batch_events: 5_000, batch_bytes: 5 << 20, ..Limits::DEFAULT };

# let headers = [("ce-specversion", "1.0"), ("ce-id", "1"), ("ce-source", "/s"), ("ce-type", "t")];
# let body = b"";
let events = http::read_batch_with(&BATCHES, &headers, body)?;
# assert_eq!(events.len(), 1);
# Ok::<(), cloudevents_kit::Refusal>(())
```
{% </rust> %}

`Display` of the refusal names the field:

{% <rust> %}
```rust
use cloudevents_kit::http;

let id = "x".repeat(300);
let headers = [("ce-specversion", "1.0"), ("ce-id", id.as_str()), ("ce-source", "/s"), ("ce-type", "t")];
let refusal = http::read(&headers, b"").unwrap_err();
assert_eq!(refusal.to_string(), "id_bytes is 300, above the limit of 256");
```
{% </rust> %}

The limits bound what cloudevents-kit builds from bytes you already hold. Reading the
request itself is your server's job: cap the body size there too.
