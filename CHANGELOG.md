# Changelog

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
