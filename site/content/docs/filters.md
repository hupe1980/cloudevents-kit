+++
title = "Filters"
description = "Subscriptions API filters in Rust: the exact, prefix, suffix, all, any, not and sql (CloudEvents SQL, CESQL) dialects, how missing and non-string attributes compare, why invalid filters are refused, differences from Knative Eventing, and limits."
weight = 50
+++

A subscription says which events it wants with a list of filters, as the CloudEvents
Subscriptions API defines them. cloudevents-kit parses and evaluates them, so a broker,
a router or a fan-out service can decide where each event goes.

{% <rust> %}
```rust
# #[cfg(feature = "json")] {
use cloudevents_kit::{Event, filter::Filters};

let billing = Filters::parse(r#"[
    { "prefix": { "type": "com.example.order." } },
    { "not": { "exact": { "source": "/test" } } }
]"#)?;
let event = Event::builder("1", "/shop", "com.example.order.placed").build()?;
assert!(billing.matches(&event));
# }
# Ok::<(), cloudevents_kit::Refusal>(())
```
{% </rust> %}

Filters can also be built in code, without the `json` feature:

{% <rust> %}
```rust
use cloudevents_kit::{Event, filter::{Filter, Filters}};

let filters = Filters::new([
    Filter::prefix("type", "com.example.order.")?,
    Filter::not(Filter::exact("subject", "test")?),
]);
let event = Event::builder("1", "/shop", "com.example.order.placed").subject("order/42").build()?;
assert!(filters.matches(&event));
# Ok::<(), cloudevents_kit::Refusal>(())
```
{% </rust> %}

## Dialects

| Dialect | JSON | True when |
|---|---|---|
| `exact` | `{"exact": {"type": "com.example.a"}}` | every named attribute equals its value |
| `prefix` | `{"prefix": {"type": "com.example."}}` | every named attribute starts with its value |
| `suffix` | `{"suffix": {"source": "/eu"}}` | every named attribute ends with its value |
| `all` | `{"all": [f, …]}` | every nested filter is true |
| `any` | `{"any": [f, …]}` | at least one nested filter is true |
| `not` | `{"not": f}` | the nested filter is false |
| `sql` | `{"sql": "type LIKE 'com.example.%' AND EXISTS subject"}` | the CloudEvents SQL expression is `true` without an error |

A list of filters is true when every filter in it is true; an empty list matches
everything. `Filters` implements serde's `Deserialize` (feature `json`), so it can be a
field of your subscription type; `Display` writes the list back as JSON that parses to an
equal list.

## CloudEvents SQL

`sql` takes an expression in the CloudEvents SQL Expression Language (CESQL) v1.0.
Knative triggers write the same dialect as `cesql`; both keys are read, and a filter is
written back as `sql`. Every case of the CESQL v1.0 TCK passes.

{% <rust> %}
```rust
# #[cfg(feature = "json")] {
use cloudevents_kit::{Event, filter::Filters};

let large = Filters::parse(r#"[{"cesql": "type LIKE 'com.example.order.%' AND amount > 100"}]"#)?;
let event = Event::builder("1", "/shop", "com.example.order.placed")
    .extension("amount", 250)
    .build()?;
assert!(large.matches(&event));
# }
# Ok::<(), cloudevents_kit::Refusal>(())
```
{% </rust> %}

The language in brief:

- **Values** are Boolean, Integer (32-bit) or String. An Integer or Boolean extension
  keeps its type; every other attribute, `time` included, is its string. `data` is not
  addressable.
- **Operators**: `NOT`, `AND`, `OR`, `XOR`; `=`, `!=`, `<>`, `<`, `<=`, `>`, `>=`;
  `+`, `-`, `*`, `/`, `%`; `x [NOT] LIKE 'pat'` with `%` and `_`; `EXISTS name`;
  `x [NOT] IN (a, b, …)`.
- **Functions**: `LENGTH`, `CONCAT`, `CONCAT_WS`, `LOWER`, `UPPER`, `TRIM`, `LEFT`,
  `RIGHT`, `SUBSTRING`, `ABS`, and the casts `INT`, `BOOL`, `STRING`.
- **Casts**: `=` and `!=` cast the left operand to the type of the right, so
  `sequence = 10` matches a `sequence` sent as the String `"10"`.
- **Errors never pass.** A missing attribute, a failed cast, a division by zero: the
  expression still has a value, but the filter does not match. `NOT (missing = 'x')`
  does not match an event without `missing` either.

Two rules surprise people who know SQL:

- `NOT` binds tighter than `=`: `NOT type = 'x'` is `(NOT type) = 'x'`, a cast error.
  Write `type != 'x'` or `NOT (type = 'x')`.
- `AND`, `OR` and `XOR` share one precedence level, and implementations disagree on its
  order. A mixture without parentheses, such as `a OR b AND c`, is refused: write
  `a OR (b AND c)`.

To see why an expression does not match, evaluate it with `sql::Expression`: you get
the value and the first error.

{% <rust> %}
```rust
use cloudevents_kit::{Event, sql::{Expression, SqlError, SqlValue}};

let event = Event::builder("1", "/shop", "com.example.order.placed").build()?;
let expr = Expression::parse("LENGTH(subject) > 3")?;
let result = expr.evaluate(&event);
assert_eq!(result.value, SqlValue::Boolean(false));
assert_eq!(result.error, Some(SqlError::MissingAttribute));
# Ok::<(), cloudevents_kit::Refusal>(())
```
{% </rust> %}

## Semantics

For `exact`, `prefix` and `suffix`, the Subscriptions API (a working draft) leaves two
questions open. cloudevents-kit answers them one way, pinned by test vectors:

- **A missing attribute is false.** `{"exact": {"subject": "x"}}` does not match an event
  without `subject`, so `{"not": {"exact": {"subject": "x"}}}` does.
- **Values compare as their canonical string.** An Integer extension in decimal (`42`,
  `-7`), a Boolean as `true` or `false` (lower case), Binary as Base64, `time` as the
  text the sender wrote, not as an instant: `2026-01-01T00:00:00Z` and
  `2026-01-01T01:00:00+01:00` are different strings.

Comparison is case-sensitive and byte-wise. Every attribute can be filtered, `specversion`
and `datacontenttype` included. `matches` allocates nothing and runs in time linear in the
size of the filter.

{% <rust> %}
```rust
use cloudevents_kit::{Event, filter::Filter};

let event = Event::builder("1", "/s", "com.example.reading").extension("retries", 2).build()?;
assert!(Filter::exact("retries", "2")?.matches(&event));              // Integer as decimal
assert!(!Filter::exact("subject", "x")?.matches(&event));             // missing: false
assert!(Filter::not(Filter::exact("subject", "x")?).matches(&event)); // so `not` is true
assert!(!Filter::exact("type", "COM.example.reading")?.matches(&event)); // case-sensitive
# Ok::<(), cloudevents_kit::Refusal>(())
```
{% </rust> %}

## Invalid filters are refused

A subscription whose filter cannot be evaluated would receive more than it asked for. So
an invalid filter is refused when it is parsed or built, never skipped:

| Filter | Refusal |
|---|---|
| an empty value: `{"exact": {"type": ""}}` | `invalid-filter` |
| a name that is not `a-z0-9`: `{"exact": {"Type": "x"}}` | `invalid-filter` |
| a value that is not a string: `{"exact": {"n": 1}}` | `invalid-filter` |
| no entries, or an empty `all` or `any`: `{"exact": {}}`, `{"all": []}` | `invalid-filter` |
| two dialects in one object, or none: `{}` | `invalid-filter` |
| `not` with a list, `all` without one, a filter that is not an object | `invalid-filter` |
| `filters` that is not an array, or invalid JSON | `invalid-filter` |
| a `sql` expression that does not parse: `type = 'a' AND` | `invalid-expression`, with the byte offset |
| a `sql` call to an unknown function, or with the wrong number of arguments | `invalid-expression`, at the call |
| any other dialect, such as an extension URI | `unsupported-dialect` |
| deeper than `filter_depth` or larger than `filter_nodes` | `too-large` |

{% <rust> %}
```rust
# #[cfg(feature = "json")] {
use cloudevents_kit::filter::Filters;

let refusal = Filters::parse(r#"[{"sql": "type = 'a' AND"}]"#).unwrap_err();
assert_eq!(refusal.code(), "invalid-expression");
assert_eq!(refusal.to_string(), "invalid CloudEvents SQL expression at byte 14: expected an expression [CESQL §2.1]");
assert_eq!(Filters::parse(r#"[{"exact": {"type": ""}}]"#).unwrap_err().code(), "invalid-filter");
# }
```
{% </rust> %}

## Compared with Knative Eventing

The evaluation follows Knative Eventing's Subscriptions API filters, and Knative's own
filter test suite runs against this crate. Where they differ, cloudevents-kit refuses
instead of matching:

| Input | Knative Eventing | cloudevents-kit |
|---|---|---|
| an empty `all`, `any`, or `not` of an empty filter | treated as no filter: matches everything | `invalid-filter` |
| an attribute name that is not a valid CloudEvents name | treated as a missing attribute | `invalid-filter` |
| an empty `cesql` expression | treated as no filter: matches everything | `invalid-expression` |
| `cesql` mixing `AND`, `OR`, `XOR` without parentheses | right to left | `invalid-expression` |

## Limits

`Filters::parse` uses `Limits::DEFAULT`: nesting up to 32 deep and at most 1,024 nodes,
counting `all`, `any` and `not`, entries, and the operators and operands of `sql`
expressions together. A string a `sql` function builds is at most `attribute_bytes`
(64 KiB) long; beyond that the function fails and the filter does not match. `Filters::parse_with` takes other
limits; the `Deserialize` implementation uses the defaults. A filter built in code is as
large as the code makes it.
