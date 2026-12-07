# Changelog

## 0.2.0 (2026-12-07)

Security: requires `serde_json` 1.0.157. With 1.0.154, a crafted filter list
(RUSTSEC-2026-0650) overflowed the stack in `Filters::parse` and aborted the process.
RUSTSEC-2026-0649 does not reach `Event`, whose data is read again by the strict reader.
Both are pinned in `tests/regressions.rs`.

Breaking:

- `Refusal::InvalidFilter { reason: &str }` is now `InvalidFilter { problem: FilterProblem }`.
  `FilterProblem` is `#[non_exhaustive]` and has a stable `code()` and an English
  `Display`; every sentence says `MUST`.
- A refusal from inside a parsed filter document is wrapped in `Refusal::InFilter { path,
  refusal }`, where `path` is a JSON Pointer (`/1/any/0`). `code()` and `attribute()` pass
  through.
- `Event::traceparent()` returns `None` for a value that is not a W3C Trace Context
  `traceparent`; `extension("traceparent")` still has the text.

Added:

- `Refusal::cause()`: the refusal inside `InBatch` or `InFilter`.
- `Filter::parse` and `Filter::parse_with` for one filter object.
- `tests/vectors/deliveries/`: the deliveries Azure Event Grid, Google Eventarc, Dapr and
  Knative document, verbatim, with the result for each.
- `oracles` and `fuzz` forbid `unsafe_code`.

## 0.1.0 (2026-12-06)

The first implementation of CloudEvents 1.0.2 with selected 1.0.3 rules.

- `Event`, built by `Event::builder` or read, valid by construction; CloudEvents equality
  (attributes by canonical string, `time` by instant, data by bytes).
- `Value` for the seven attribute types, `Timestamp` that keeps the text it was read
  from, `Data` that keeps its kind (JSON, text, binary) and never shows its content in
  `Debug`.
- `Refusal`: one enum with stable codes (`code()`) and the attribute named
  (`attribute()`), every message citing the rule it enforces.
- The JSON format (`json`), also as serde `Serialize`/`Deserialize` for `Event` inside
  any `serde_json` document; the HTTP binding (`http`: binary, structured and batched
  mode; the web hook validation handshake) and the Kafka binding (`kafka`), as pure
  functions over any headers.
- Typed accessors and setters for the documented extensions: partitioning, distributed
  tracing, correlation, sequence, dataref, auth context, data classification and
  deprecation.
- `Profile`: what a receiver requires, as a `const`.
- `filter`: the Subscriptions API filter dialects, evaluated as Knative Eventing does,
  refusing invalid filters; `sql` (and Knative's `cesql`) with CloudEvents SQL.
- `sql`: the CloudEvents SQL Expression Language v1.0, passing every TCK case;
  `Expression::evaluate` gives the value and the first error.
- `Limits` on every reader.
- Features `json` (default), `http`, `jiff`, `time`; `no_std` without them.

## 0.0.1 (2026-12-06)

- `SPEC_VERSION` and `is_valid_attribute_name` (CloudEvents 1.0, attribute naming).
