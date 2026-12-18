+++
title = "Refusals"
description = "Every refusal code of cloudevents-kit: what it means, which variant carries it, and what typically causes it."
weight = 80

[extra]
seo_title = "CloudEvents validation errors: every refusal code"
+++

Every failure, whether reading, building, checking a profile or parsing a filter, is one
type: [`Refusal`](https://docs.rs/cloudevents-kit/latest/cloudevents_kit/enum.Refusal.html).

- `code()` is a stable kebab-case string for a metric label, a problem+json `type` or a
  dead-letter reason. Adding a code is a breaking change.
- `attribute()` names the attribute the refusal is about, when there is one.
- `Display` writes one line that says what was wrong and cites the section of the
  specification where one applies. Values taken from the input are escaped (control and
  non-ASCII characters as `\u{..}`) and cut at 120 characters; event data is never
  quoted.

| Code | Variant | Meaning | Typical cause |
|---|---|---|---|
| `not-a-cloudevent` | `NotACloudEvent` | neither a `ce-specversion` header (`ce_specversion` on Kafka) nor a CloudEvents content type | a plain HTTP request on the event endpoint |
| `malformed` | `Malformed` | not well-formed: invalid JSON or UTF-8, an unsupported event format or batch format, structured mode without the `json` feature, data that does not decode into the type asked for | a truncated body; `application/cloudevents+avro` |
| `missing-attribute` | `Missing` | a required attribute is absent, or one a profile, a Kafka `Key::PartitionKey`, an extension's rule or `data_as` needs | no `ce-type` header; no `subject` for a profile that requires it |
| `invalid-attribute` | `Invalid` | a value breaks its type or a rule | `time` of `2026-02-30`, `source` with a space, a JSON number with a fraction, a structured body and a `ce-` header that disagree |
| `invalid-name` | `InvalidName` | an attribute name that is not `a-z0-9`, or is reserved | `ce-data`, `partition_key`, an extension named `subject` |
| `duplicate-attribute` | `Duplicate` | an attribute that appears more than once | two `ce-id` headers, a JSON member twice, two `Content-Type` headers |
| `unsupported-version` | `Unsupported` | a `specversion` other than `1.0` | a CloudEvents 0.3 producer |
| `unknown-value` | `Unknown` | a value a profile does not list | a `type` outside the allowlist, an unknown `dataregulation` |
| `unsolicited-batch` | `Batch` | a batch where one event was expected | a batch sent to `http::read`, or to `kafka::read` |
| `too-large` | `TooLarge` | an input above a `Limits` bound, which names the limit | a body over 1 MiB, a 300-byte `id` |
| `invalid-filter` | `InvalidFilter` | a filter that is not well-formed; `problem` says how, with its own stable code | `{"exact": {"type": ""}}`, `{"all": []}`, `{"sql": 1}` |
| `invalid-expression` | `InvalidExpression` | a CloudEvents SQL expression that does not parse, or a `sql` filter calling an unknown function; carries the byte offset | `type = 'a' AND`, `type LIKE subject`, `a OR b AND c`, `NOPE(type)` in a filter |
| `unsupported-dialect` | `UnsupportedDialect` | a filter dialect this crate does not evaluate | an extension dialect |

A refusal inside a batch is `InBatch { index, refusal }`. Its `code()` and `attribute()`
are those of the event's refusal, and `Display` prefixes the position:

{% <rust> %}
```rust
# #[cfg(feature = "json")] {
use cloudevents_kit::json;

let refusal = json::batch_from_slice(br#"[{"specversion":"1.0","source":"/s","type":"t"}]"#).unwrap_err();
assert_eq!(refusal.code(), "missing-attribute");
assert_eq!(refusal.attribute(), Some("id"));
assert_eq!(
    refusal.to_string(),
    "event 0 of the batch: the event has no `id`, which every event MUST have [CE §Context Attributes]"
);
# }
```
{% </rust> %}

A refusal from inside a filter document is `InFilter { path, refusal }`, with `path` a
JSON Pointer to the place, such as `/1/any`. Both wrappers pass `code()` and
`attribute()` through, and `cause()` returns the refusal they wrap. See
[Filters](@/docs/filters.md#invalid-filters-are-refused) for every `FilterProblem`.

`Refusal` is `#[non_exhaustive]`: match on `code()` for stable handling, or on the
variants with a `_` arm.
