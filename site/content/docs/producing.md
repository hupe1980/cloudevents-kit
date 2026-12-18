+++
title = "Producing"
description = "Build CloudEvents with the checked builder, choose a data kind, and write binary, structured or batched HTTP messages and the JSON format."
weight = 30

[extra]
seo_title = "Producing CloudEvents in Rust: builder, HTTP binary and structured mode"
+++

## The builder

`Event::builder` takes the three attributes every event needs, positionally so none can be
forgotten. Setters never fail; `build` checks every value and returns the first refusal,
so there is no partly valid event.

{% <rust> %}
```rust
# #[cfg(feature = "json")] {
use cloudevents_kit::{Data, Event, json};
use serde::Serialize;

#[derive(Serialize)]
struct OrderPlaced { order: u32, total_cents: u64 }

let event = Event::builder("1", "/shop/orders", "com.example.order.placed")
    .subject("order/1042")
    .time("2026-12-06T09:30:00Z")
    .data(Data::json(&OrderPlaced { order: 1042, total_cents: 4_990 })?)
    .build()?;

assert_eq!(
    json::to_vec(&event),
    br#"{"specversion":"1.0","id":"1","source":"/shop/orders","type":"com.example.order.placed","subject":"order/1042","time":"2026-12-06T09:30:00Z","data":{"order":1042,"total_cents":4990}}"#
);
# }
# Ok::<(), cloudevents_kit::Refusal>(())
```
{% </rust> %}

What `build` checks:

- `id`, `type` and `subject` are non-empty Strings without control characters or
  noncharacters; `source` is a non-empty URI-reference; `dataschema` an absolute URI;
  `datacontenttype` a media type.
- Extension names are `a-z0-9`, not `data` and not a core attribute's name; values follow
  their type (`Value::Uri` is an absolute URI, a `String` has no control characters).
- The data fits the content type (below).

Setting an attribute twice keeps the last value. `time` takes a `Timestamp`, RFC 3339
text, and with the `jiff` or `time` feature their timestamp types. Without a clock
library, `Timestamp::from_unix(seconds, nanos)` writes UTC with only the fraction digits
needed:

{% <rust> %}
```rust
use cloudevents_kit::Timestamp;

let t = Timestamp::from_unix(1_767_225_600, 500_000_000)?;
assert_eq!(t.as_str(), "2026-01-01T00:00:00.5Z");
# Ok::<(), cloudevents_kit::Refusal>(())
```
{% </rust> %}

## Extensions

`extension(name, value)` sets any extension; the value is anything that converts into a
[`Value`](https://docs.rs/cloudevents-kit/latest/cloudevents_kit/enum.Value.html):
`bool`, `i32`, `&str`, `String`, bytes or a `Timestamp`. `Value::uri` and
`Value::uri_ref` make the two URI types, checked. The documented extensions have setters
named after their attribute (`partitionkey`, `traceparent`, `dataclassification`, …), and
`build()` refuses what their typed accessor would refuse: see
[Profiles and extensions](@/docs/extensions.md).

{% <rust> %}
```rust
use cloudevents_kit::{Event, Value};

let event = Event::builder("1", "/meters/7", "com.example.reading")
    .partitionkey("meter-7")
    .extension("retries", 2)
    .extension("manual", Value::uri("https://example.com/meters/7")?)
    .build()?;
assert_eq!(event.extension("retries"), Some(&Value::Integer(2)));

// A refused extension name: upper case and `_` are not allowed.
let refusal = Event::builder("1", "/s", "t").extension("retry_count", 2).build().unwrap_err();
assert_eq!(refusal.code(), "invalid-name");
# Ok::<(), cloudevents_kit::Refusal>(())
```
{% </rust> %}

To change an event, `event.into_builder()` gives a builder holding it (the data is moved,
not copied); `remove(name)` drops an optional attribute.

## Data

[`Data`](https://docs.rs/cloudevents-kit/latest/cloudevents_kit/struct.Data.html) has
three kinds, and the kind decides how the JSON format writes it:

| Constructor | Kind | For | Written in the JSON format as |
|---|---|---|---|
| `Data::json(&value)`, `Data::json_text(text)` (feature `json`) | `Json` | JSON, with a JSON `datacontenttype` or none | `"data": {…}`, the JSON value |
| `Data::text(text)` | `Text` | text in a non-JSON type: `text/plain`, `application/xml` | `"data": "…"`, a JSON string |
| `Data::binary(bytes)` | `Binary` | anything else | `"data_base64": "…"`, unless the type is JSON and the bytes are one JSON value |

`build` refuses text whose `datacontenttype` is JSON or absent, and JSON whose
`datacontenttype` is not JSON: either would read back as different data. JSON data
without a `datacontenttype` is `application/json` when written to a binding.

{% <rust> %}
```rust
use cloudevents_kit::{Data, Event};

let text = Event::builder("1", "/s", "t").data(Data::text("230.1")).build();
assert_eq!(text.unwrap_err().attribute(), Some("data")); // text needs a content type

let event = Event::builder("1", "/s", "t")
    .datacontenttype("text/plain")
    .data(Data::text("230.1"))
    .build()?;
assert_eq!(event.data().and_then(|d| d.as_str()), Some("230.1"));
# Ok::<(), cloudevents_kit::Refusal>(())
```
{% </rust> %}

Data is kept as bytes and compared by bytes. `Debug` of `Data` and `Event` shows the kind
and the length, never the content.

## Binary, structured or batched

All writers are pure functions that return a
[`Message`](https://docs.rs/cloudevents-kit/latest/cloudevents_kit/http/struct.Message.html):
header pairs with lower-case names and visible-ASCII values, `content-type` first, and a
body. Send them with any HTTP client; with the `http` feature,
`message.header_map()` gives an `http::HeaderMap`.

{% <rust> %}
```rust
# #[cfg(feature = "json")] {
use cloudevents_kit::{Data, Event, http};

let event = Event::builder("1", "/meters/7", "com.example.reading")
    .subject("Zähler 7")
    .data(Data::json_text(r#"{"volts":230.1}"#)?)
    .build()?;

let binary = http::binary(&event);
assert_eq!(binary.header("content-type"), Some("application/json"));
assert_eq!(binary.header("ce-subject"), Some("Z%C3%A4hler%207")); // percent-encoded
assert_eq!(binary.body, br#"{"volts":230.1}"#);

let structured = http::structured(&event);
assert_eq!(structured.header("content-type"), Some("application/cloudevents+json; charset=utf-8"));

let batch = http::batch(&[event.clone(), event]);
assert_eq!(batch.header("content-type"), Some("application/cloudevents-batch+json; charset=utf-8"));
# }
# Ok::<(), cloudevents_kit::Refusal>(())
```
{% </rust> %}

| Writer | Feature | Use when |
|---|---|---|
| `http::binary` | none | the default: data stays as it is, routers read headers without parsing the body |
| `http::structured` | `json` | the event must stay in one piece, for example because the body is signed: a signature over a binary-mode body does not cover the `ce-` headers |
| `http::batch` | `json` | the receiver asked for batches; never send one unsolicited |

For the JSON format without HTTP, `json::to_vec` and `json::batch_to_vec` write and
`json::from_slice` and `json::batch_from_slice` read. Output is deterministic: core
attributes in specification order, extensions sorted by name, then the data. `time` is
written as the text it was read or built from, never reformatted.

## Kafka

`kafka::binary(&event, key)` and `kafka::structured(&event, key)` return a record with
key, headers and value for any Kafka client. See [Kafka](@/docs/kafka.md).
