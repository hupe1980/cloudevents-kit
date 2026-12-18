+++
title = "CloudEvents in ten minutes"
description = "What a CloudEvent is: attributes, identity, the type system, data, extensions, and the difference between an event format and a protocol binding with its binary, structured and batched modes."
weight = 5

[extra]
seo_title = "CloudEvents explained: attributes, formats and bindings"
+++

CloudEvents is a CNCF specification for describing events the same way everywhere. It
does not define a transport or a broker. It defines an **envelope**: a few named
attributes that say what happened, where and when, around the **data** that describes it.
A producer sends events, a consumer receives them, and intermediaries such as brokers and
routers pass them on, often reading only the envelope.

## Attributes

Every event has four required attributes:

| Attribute | What it is | Example |
|---|---|---|
| `specversion` | the CloudEvents version; always `1.0` | `1.0` |
| `id` | an identifier the producer chooses | `A234-1234-1234` |
| `source` | where the event happened, a URI-reference | `/meters/7` |
| `type` | what happened, usually reverse-DNS | `com.example.reading` |

`source` and `id` together identify an event: a consumer may treat two events with the
same pair as the same event, sent twice.

Four more are optional:

| Attribute | What it is |
|---|---|
| `datacontenttype` | the media type of the data, such as `application/json` |
| `dataschema` | an absolute URI of the schema the data follows |
| `subject` | what the event is about, within `source`: `order/42` |
| `time` | when it happened, RFC 3339 |

Every other attribute is an **extension**. Attribute names are lower-case ASCII letters
and digits only: `partitionkey` is a name, `partition_key` and `partitionKey` are not.
`data` is reserved.

## Types

Each attribute value has one of seven types: `Boolean`, `Integer` (32-bit), `String`
(Unicode without control characters or noncharacters), `Binary`, `URI` (absolute),
`URI-reference` and `Timestamp`. Each type has a **canonical string**: `true`, `42`, the
text, Base64. That matters because some transports carry every attribute as a string: an
HTTP header has no integers. So cloudevents-kit compares attributes by their canonical
string: an extension `n` read as the integer `5` from JSON equals one read as the header
`ce-n: 5`.

In cloudevents-kit a value is a [`Value`](https://docs.rs/cloudevents-kit/latest/cloudevents_kit/enum.Value.html),
and `time` is a `Timestamp` that keeps the text it was sent as and compares by instant.

## Data

The data is whatever the producer sends: JSON, text, bytes. `datacontenttype` says which.
The envelope does not interpret it; cloudevents-kit keeps the bytes exactly as received
and decodes JSON only when asked (`event.data_as::<T>()`).

## Formats and bindings

Two different documents describe how an event travels:

- An **event format** turns a whole event, attributes and data, into bytes. This crate
  implements the **JSON format**: one JSON object per event, a JSON array for a batch.
- A **protocol binding** says how an event is carried by a protocol. This crate
  implements the **HTTP** and **Kafka** bindings.

A binding offers modes:

| Mode | Attributes | Data | Content type |
|---|---|---|---|
| **binary** | protocol headers: `ce-id` on HTTP, `ce_id` on Kafka | the body or record value, as is | the data's, such as `application/json` |
| **structured** | inside the body, in an event format | inside the body too | `application/cloudevents+json` |
| **batched** (HTTP only) | several events in the body | | `application/cloudevents-batch+json` |

The same event in binary mode:

```text
POST /events HTTP/1.1
ce-specversion: 1.0
ce-id: 1
ce-source: /meters/7
ce-type: com.example.reading
content-type: application/json

{"volts":230.1}
```

and in structured mode:

```text
POST /events HTTP/1.1
content-type: application/cloudevents+json

{"specversion":"1.0","id":"1","source":"/meters/7","type":"com.example.reading",
 "datacontenttype":"application/json","data":{"volts":230.1}}
```

The receiver tells them apart by the content type. Binary mode lets a router read the
attributes without parsing the body and keeps the data untouched; structured mode keeps
the event in one piece, so a signature over the body covers every attribute. Both read to
the same event:

{% <rust> %}
```rust
# #[cfg(feature = "json")] {
use cloudevents_kit::http;

let binary = http::read(
    &[("ce-specversion", "1.0"), ("ce-id", "1"), ("ce-source", "/meters/7"),
      ("ce-type", "com.example.reading"), ("content-type", "application/json")],
    br#"{"volts":230.1}"#,
)?;
let structured = http::read(
    &[("content-type", "application/cloudevents+json")],
    br#"{"specversion":"1.0","id":"1","source":"/meters/7","type":"com.example.reading",
        "datacontenttype":"application/json","data":{"volts":230.1}}"#,
)?;
assert_eq!(binary, structured);
# }
# Ok::<(), cloudevents_kit::Refusal>(())
```
{% </rust> %}

## Extensions

The specification documents a set of extensions: `partitionkey` for partitioning,
`traceparent` for distributed tracing, `correlationid` and `causationid`, data
classification, auth context, deprecation and others. They "have no official standing
and might be changed, or removed, at any time", so an event without them is valid.
cloudevents-kit gives them typed accessors and lets a receiver require them: see
[Profiles and extensions](@/docs/extensions.md).

## What CloudEvents does not do

No authentication, no encryption, no delivery guarantee, no ordering. Those belong to the
transport and the broker. An attribute such as `source` or `authid` is what the sender
wrote, not proof: see [Security](@/docs/security.md).
