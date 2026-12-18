+++
title = "Kafka"
description = "The CloudEvents Kafka binding as pure functions: binary and structured records, the record key from partitionkey, tombstones, and reading headers from any Kafka client."
weight = 60

[extra]
seo_title = "CloudEvents Kafka binding in Rust"
+++

The Kafka binding works like the HTTP one, with no Kafka client in the crate: an event
becomes a [`Record`](https://docs.rs/cloudevents-kit/latest/cloudevents_kit/kafka/struct.Record.html)
(key, headers, value) that you hand to rdkafka or any other producer, and a record's
headers and value become an event.

{% <rust> %}
```rust
use cloudevents_kit::{Event, kafka::{self, Key}};

let event = Event::builder("1", "/meters/7", "com.example.reading")
    .partitionkey("meter-7")
    .build()?;
let record = kafka::binary(&event, Key::PartitionKey)?;
assert_eq!(record.key.as_deref(), Some(&b"meter-7"[..]));
assert_eq!(record.value, None); // no data: no value
assert_eq!(kafka::read(&record.headers, record.value.as_deref())?, event);
# Ok::<(), cloudevents_kit::Refusal>(())
```
{% </rust> %}

## The key

The key is always your choice, as the binding makes the user's key the default and
mapping `partitionkey` to it opt-in:

| `Key` | Record key |
|---|---|
| `Key::None` | none: the producer's partitioner decides |
| `Key::Given(bytes)` | these bytes |
| `Key::PartitionKey` | the event's `partitionkey`; an event without one is refused with `missing-attribute`. The attribute stays in the event. |

## Binary and structured

| | `kafka::binary` | `kafka::structured` (feature `json`) |
|---|---|---|
| Attributes | `ce_` headers, raw UTF-8 values | in the value, JSON format |
| `content-type` header | the data's content type (`application/json` for JSON data without one) | `application/cloudevents+json; charset=utf-8` |
| Value | the data's bytes; `None` without data | the JSON event |

In binary mode an event without data is a record without a value, which is a tombstone on
a compacted topic. Use structured mode, or give the event data, if that is not what you
want.

## Reading

`kafka::read(headers, value)` takes the record's headers as any
[`Headers`](https://docs.rs/cloudevents-kit/latest/cloudevents_kit/trait.Headers.html) and
the value as `Option<&[u8]>`. Client libraries return header values as
`Option<&[u8]>`; map them with `headers(iter)`:

{% <rust> %}
```rust
use cloudevents_kit::{headers, kafka};

let raw: [(&str, Option<&[u8]>); 4] = [
    ("ce_specversion", Some(b"1.0")),
    ("ce_id", Some(b"1")),
    ("ce_source", Some(b"/sensors/tn-1")),
    ("ce_type", Some(b"com.example.reading")),
];
let event = kafka::read(headers(raw.iter().map(|(n, v)| (*n, v.unwrap_or_default()))), None)?;
assert_eq!(event.source(), "/sensors/tn-1");
# Ok::<(), cloudevents_kit::Refusal>(())
```
{% </rust> %}

Differences from HTTP:

- The `ce_` prefix is exact: `CE_id` is not an attribute.
- Values are raw UTF-8, not percent-encoded.
- There is no batch mode: a batch content type is refused with `unsolicited-batch`.
- The same rules otherwise: duplicates, `ce_datacontenttype` and `ce_data` refused, a
  `ce_` header beside a structured value must agree with it, `Limits` applied
  (`kafka::read_with` for others).
