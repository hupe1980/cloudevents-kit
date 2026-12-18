+++
title = "Status"
description = "Which CloudEvents documents and versions cloudevents-kit implements, what it was tested against, and what it does not do."
weight = 120

[extra]
seo_title = "CloudEvents spec coverage and conformance of cloudevents-kit"
+++

cloudevents-kit is **experimental**: the documents below are implemented, the API may
still change before 1.0.

## Implemented

| Document | Version | Coverage |
|---|---|---|
| CloudEvents core | 1.0.2 | every MUST: attributes, naming, the type system; `specversion` `1.0` only |
| JSON event format | 1.0.2 | single events and batches, `data` and `data_base64` |
| HTTP protocol binding | 1.0.2 | binary, structured and batched mode, read and written |
| Kafka protocol binding | 1.0.2 | binary and structured mode, key choice, tombstones |
| HTTP web hooks | 1.0.2 | the validation handshake (receiver side) |
| Documented extensions | | partitioning, distributed tracing, correlation, sequence, dataref, auth context, data classification, deprecation |
| Subscriptions API | 0.1-wip | the filter dialects `exact`, `prefix`, `suffix`, `all`, `any`, `not`, `sql` |
| CloudEvents SQL (CESQL) | 1.0.0 | the whole language and its built-in functions; every TCK case |

From the 1.0.3 working draft, the crate adopts rules that tighten 1.0.2 compatibly:

- Each attribute appears at most once: a duplicate JSON member or a repeated header is
  refused.
- `data` and `data_base64` together are refused.
- `datacontenttype` is compared case-insensitively.
- Timestamps the crate makes are written with upper-case `T` and `Z`; lower-case is still
  read.
- Binary-mode header values are decoded under both the 1.0.2 and the 1.0.3 rules; they
  are written with the 1.0.2 percent-encoding set, which is valid under both.

## Tested against

- Every example in the CloudEvents 1.0.2 documents the crate implements.
- The deliveries Azure Event Grid, Google Eventarc, Dapr and Knative document, verbatim:
  each reads, or is refused for a stated reason (a placeholder, a missing `specversion`,
  a camelCase name, `ce_` headers over HTTP).
- The official JSON Schema.
- Knative Eventing's Subscriptions API and CESQL filter tests, and the whole CESQL v1.0
  TCK.
- `cloudevents-sdk` as a peer: see [Compared](@/docs/comparison.md).
- Fuzzing of the JSON format, both bindings, filters, CESQL expressions and every value
  parser.

## Not implemented

- CESQL user-defined functions [CESQL §3.5]: only the built-in functions exist.
- The Protobuf, Avro and XML event formats: a structured body in another format is
  refused as `malformed`.
- The AMQP, MQTT, NATS and WebSockets bindings. Structured mode needs only the JSON
  format, which works over any transport: `json::from_slice` and `json::to_vec`.
- The Subscriptions API's subscription manager (creating and managing subscriptions):
  only its filters.
- Other `specversion`s than `1.0`.
- The web hook callback (`WebHook-Request-Callback`) is exposed, never called.
