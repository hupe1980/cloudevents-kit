+++
title = "Receiving"
description = "Read CloudEvents from HTTP requests: headers from axum, hyper or any server, mode detection, binary and structured mode, batches, limits and what to answer."
weight = 20

[extra]
seo_title = "Receiving CloudEvents over HTTP in Rust (axum, hyper, any server)"
+++

A receiver calls one function with the request's headers and body:

{% <rust> %}
```rust
use cloudevents_kit::http;

let headers = [("ce-specversion", "1.0"), ("ce-id", "1"), ("ce-source", "/meters/7"),
               ("ce-type", "com.example.reading"), ("ce-subject", "Euro%20%E2%82%AC")];
let event = http::read(&headers, b"")?;
assert_eq!(event.subject(), Some("Euro €")); // header values are percent-decoded
# Ok::<(), cloudevents_kit::Refusal>(())
```
{% </rust> %}

The crate does no I/O: your server reads the request, cloudevents-kit reads the event.

## Headers from your server

Readers take anything that implements
[`Headers`](https://docs.rs/cloudevents-kit/latest/cloudevents_kit/trait.Headers.html):

- `&http::HeaderMap` with the `http` feature: what axum, hyper and reqwest give you;
- a slice, array or `Vec` of pairs whose name is `AsRef<str>` and value `AsRef<[u8]>`:
  `&[("ce-id", "1")]`, a `Message`'s headers, a Kafka `Record`'s;
- `headers(iter)` over any iterator of `(&str, &[u8])`: httparse, a WASI request, a
  client library with its own header type.

With the `http` feature:

{% <rust> %}
```rust
# #[cfg(feature = "http")] {
use cloudevents_kit::http;

// What axum and hyper hand you as `req.headers()`.
let mut headers = ::http::HeaderMap::new();
headers.insert("ce-specversion", "1.0".parse().unwrap());
headers.insert("ce-id", "1".parse().unwrap());
headers.insert("ce-source", "/meters/7".parse().unwrap());
headers.insert("ce-type", "com.example.reading".parse().unwrap());
let event = http::read(&headers, b"")?;

// And back: a `Message`'s headers as a `HeaderMap`, for a response or a client.
let map = http::binary(&event).header_map();
assert_eq!(map["ce-source"], "/meters/7");
# }
# Ok::<(), cloudevents_kit::Refusal>(())
```
{% </rust> %}

An axum handler, for illustration (cloudevents-kit does not depend on axum):

{% <rust> %}
```rust,ignore
use axum::{body::Bytes, http::{HeaderMap, StatusCode}};
use cloudevents_kit::http;

async fn events(headers: HeaderMap, body: Bytes) -> StatusCode {
    match http::read(&headers, &body) {
        Ok(event) => {
            println!("{event}");
            StatusCode::ACCEPTED
        }
        Err(refusal) => {
            eprintln!("refused [{}] {refusal}", refusal.code());
            StatusCode::BAD_REQUEST
        }
    }
}
```
{% </rust> %}

With hyper, collect the body first, then call `http::read(req.headers(), &bytes)`.

## How the mode is found

`Content-Type` decides, compared case-insensitively and without parameters:

| `Content-Type` | Mode | `http::read` |
|---|---|---|
| `application/cloudevents-batch+json` | batched | refuses with `unsolicited-batch`; use `read_batch` |
| `application/cloudevents+json` or `application/cloudevents` | structured | reads the body as the JSON format |
| `application/cloudevents+` another format | structured | refuses with `malformed` |
| anything else, or none | binary | needs a `ce-specversion` header |

A request with neither a CloudEvents content type nor `ce-specversion` is refused with
`not-a-cloudevent`. Structured and batched mode need the `json` feature; without it both
readers refuse structured mode, and `read_batch` refuses a batch, with `malformed`.

## Binary mode

Attributes are `ce-` headers, the body is the data:

- Header names are case-insensitive: `CE-Type` is `type`.
- Values are percent-decoded; a value in double quotes is unquoted and outer spaces are
  trimmed. The result must be valid UTF-8 and follow the attribute's type.
- `Content-Type` is `datacontenttype`. A `ce-datacontenttype` header is refused, and so
  are `ce-data` and `ce-data_base64`: data does not travel in headers.
- An attribute that appears twice is refused, whatever its values.
- Every extension read from a header is a `String`, since a header carries text. Typed
  accessors parse where an extension defines another type, and comparisons use the
  canonical string, so `ce-n: 5` equals an Integer `5`.
- The body is kept as bytes (`DataKind::Binary`). An empty body is empty data when a
  `Content-Type` is present, and no data otherwise.
- Headers without the `ce-` prefix are not attributes. A `traceparent` HTTP header is the
  request's trace context, not the `traceparent` extension (that would be
  `ce-traceparent`).

## Structured mode

The body is the event in the JSON format. A duplicate member, `data` together with
`data_base64`, a number outside the 32-bit range, an object or array as an attribute
value, or a `specversion` other than `1.0` is refused; `null` means unset. JSON data is
kept as the exact text that was sent, `data_base64` as the decoded bytes.

A `ce-` header beside a structured body must agree with the body, or the event is
refused: a router reading headers and a consumer reading the body cannot be shown two
different events.

## Batches

Batches must be asked for: `http::read` refuses one. A receiver that subscribed with
batching (Event Grid, for example) calls `read_batch`, which also accepts a single event
as a batch of one:

{% <rust> %}
```rust
# #[cfg(feature = "json")] {
use cloudevents_kit::{Refusal, http};

let headers = [("content-type", "application/cloudevents-batch+json")];
let body = br#"[{"specversion":"1.0","id":"1","source":"/s","type":"t"},
                {"specversion":"1.0","id":"2","source":"/s"}]"#;
match http::read_batch(&headers, body) {
    Err(Refusal::InBatch { index, refusal }) => {
        assert_eq!((index, refusal.code()), (1, "missing-attribute"));
    }
    other => panic!("{other:?}"),
}
# }
```
{% </rust> %}

One invalid event refuses the whole batch, naming its position from 0; `code()` and
`attribute()` of an `InBatch` refusal are those of its cause.

## Limits

Every reader applies
[`Limits`](https://docs.rs/cloudevents-kit/latest/cloudevents_kit/struct.Limits.html) before
it builds anything; `read` and `read_batch` use `Limits::DEFAULT` (1 MiB per event and per
batch, 1,000 events per batch). For other bounds, use `read_with` and `read_batch_with`:

{% <rust> %}
```rust
use cloudevents_kit::{Limits, http};

const SMALL: Limits = Limits { event_bytes: 64 << 10, ..Limits::DEFAULT };
# let headers = [("ce-specversion", "1.0"), ("ce-id", "1"), ("ce-source", "/s"), ("ce-type", "t")];
let refusal = http::read_with(&SMALL, &headers, &[0; 100_000]).unwrap_err();
assert_eq!(refusal.code(), "too-large");
```
{% </rust> %}

The limit counts the body and the headers. cloudevents-kit sees the body only after your
server has read it, so cap the request body size in the server as well. See
[Limits](@/docs/limits.md).

## After reading

The specification's rules are checked; what your receiver needs is not. Check that with
a [profile](@/docs/extensions.md#profiles) and answer:

| Outcome | Status |
|---|---|
| read and accepted | `200 OK`, `202 Accepted` or `204 No Content` |
| `too-large` | `413 Content Too Large` |
| any other refusal | `400 Bad Request`, with `refusal.code()` as a problem+json `type` |

Refusals are safe to log as they are: `Display` escapes control and non-ASCII
characters, cuts long values at 120 characters and never quotes event data.

## One profile per event type

A catalogue of event types becomes one `const Profile` per entry: the `type`, the
`dataschema` that goes with it, the attributes it requires and its classification. Pick
the profile by `type`, check it, then decode the data into the entry's struct:

{% <rust> %}
```rust
# #[cfg(feature = "json")] {
use cloudevents_kit::{Data, Event, Profile};

#[derive(serde::Serialize, serde::Deserialize, PartialEq, Debug)]
struct Reported { kwh: u32 }

const REPORTED: Profile = Profile::new()
    .require(&["subject", "time", "partitionkey", "dataschema"])
    .allow(&[
        ("type", &["com.example.meter.reported"]),
        ("dataschema", &["https://schemas.example.com/meter/reported/v1"]),
    ]);

let event = Event::builder("1", "/meters", "com.example.meter.reported")
    .subject("meter-7")
    .time("2026-12-07T09:00:00Z")
    .partitionkey("site-1")
    .dataschema("https://schemas.example.com/meter/reported/v1")
    .data(Data::json(&Reported { kwh: 12 })?)
    .build()?;

REPORTED.check(&event)?;
assert_eq!(event.data_as::<Reported>()?, Reported { kwh: 12 });
# }
# Ok::<(), cloudevents_kit::Refusal>(())
```
{% </rust> %}

Rules across attributes, such as a minimum classification level per type, stay in your
code after `check`.
