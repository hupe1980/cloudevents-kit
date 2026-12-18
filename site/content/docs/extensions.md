+++
title = "Profiles and extensions"
description = "Typed accessors and setters for the documented CloudEvents extensions (partitioning, tracing, correlation, sequence, dataref, auth context, data classification, deprecation) and receiver profiles that require them."
weight = 40

[extra]
seo_title = "CloudEvents extensions and receiver profiles in Rust"
+++

## Extensions are attributes, accessors check them

The documented extensions "have no official standing and might be changed, or removed,
at any time". So cloudevents-kit does not make them fields: every extension lives in the
event's attribute map, reading an event never fails on an extension's own rule, and a
typed accessor checks the rule when you call it. A [profile](#profiles) makes an
attribute mandatory.

Writing is stricter than reading. A typed setter promises that its accessor reads the
value back: `build()` refuses a `traceparent` that is not W3C Trace Context, `authid`
without `authtype`, a malformed `dataregulation` list, a `dataref` that is not a
URI-reference, a sunset before `deprecationfrom`. `extension(name, value)` checks only the
value's type, as a reader does.

{% <rust> %}
```rust
use cloudevents_kit::{Event, ext::is_traceparent};

let refusal = Event::builder("1", "/s", "t").authid("billing").build().unwrap_err();
assert_eq!((refusal.code(), refusal.attribute()), ("missing-attribute", Some("authtype")));

// Before an event exists, with a span's context in hand:
assert!(is_traceparent("00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01"));
assert!(!is_traceparent("00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7"));
```
{% </rust> %}

| Extension | Setter on the builder | Accessor on `Event` |
|---|---|---|
| partitioning | `partitionkey` | `partitionkey() -> Option<&str>` |
| distributed tracing | `traceparent`, `tracestate` | `traceparent()`, `tracestate()` |
| sequence | `sequence` | `sequence()` |
| correlation | `correlationid`, `causationid`, `caused_by` | `correlation() -> Option<Correlation>` |
| dataref | `dataref` | `dataref() -> Result<Option<&str>, Refusal>` |
| auth context | `authtype`, `authid`, `authclaims` | `auth() -> Result<Option<AuthContext>, Refusal>` |
| data classification | `dataclassification`, `dataregulation`, `datacategory` | `classification() -> Result<Option<Classification>, Refusal>` |
| deprecation | `deprecated`, then `extension(…)` for the others | `deprecation() -> Result<Option<Deprecation>, Refusal>` |

Simple accessors return `Option<&str>`: `None` when the attribute is absent, and also when
a JSON sender used a number or a boolean for it. Grouped accessors return a small view, or
a `Refusal` when the attribute is present but breaks its extension's rule. Any other
extension is read with `event.extension(name)`, which returns the
[`Value`](https://docs.rs/cloudevents-kit/latest/cloudevents_kit/enum.Value.html).

## Tracing and correlation

`traceparent()` returns the value as sent when it is a W3C Trace Context `traceparent`,
and `None` when it is not: Trace Context says to ignore a malformed one and start a new
trace. Hand it to your OpenTelemetry propagator. `ext::is_traceparent` is the same rule
for a value you are about to write. It is the trace that started the chain
of events, not the current HTTP request's.

`caused_by(&cause)` links an event to the one that caused it: `causationid` becomes the
cause's `id`, and `correlationid` continues the cause's chain, or starts it at the cause's
`id`.

{% <rust> %}
```rust
use cloudevents_kit::Event;

let placed = Event::builder("o-1", "/shop", "com.example.order.placed").build()?;
let paid = Event::builder("p-1", "/payments", "com.example.order.paid").caused_by(&placed).build()?;
let shipped = Event::builder("s-1", "/warehouse", "com.example.order.shipped").caused_by(&paid).build()?;

let c = shipped.correlation().unwrap();
assert_eq!(c.correlationid, Some("o-1")); // the chain started with the order
assert_eq!(c.causationid, Some("p-1"));   // the direct cause
# Ok::<(), cloudevents_kit::Refusal>(())
```
{% </rust> %}

## Auth context

`authtype` is one of seven recommended values or any other; `AuthType::Other` keeps the
unknown one. `authid` or `authclaims` without `authtype` is refused by the accessor.
`authclaims` must not carry credentials.

{% <rust> %}
```rust
use cloudevents_kit::{Event, ext::AuthType};

let event = Event::builder("1", "/s", "t").authtype("service_account").authid("billing").build()?;
let auth = event.auth()?.unwrap();
assert_eq!(auth.authtype, AuthType::ServiceAccount);
assert_eq!(auth.authid, Some("billing"));
# Ok::<(), cloudevents_kit::Refusal>(())
```
{% </rust> %}

These attributes describe who caused the event, as the sender says. They are not a
credential and secure nothing: see [Security](@/docs/security.md).

## Data classification

`dataclassification` is the level (`ext::CLASSIFICATION_LEVELS` lists the recommended
`public`, `internal`, `confidential`, `restricted`), `dataregulation` a comma-delimited
list such as `GDPR,HIPAA`, `datacategory` a value such as `standard` or `sensitive`.
`classification()` refuses `dataregulation` or `datacategory` without a level, an empty
value, and a regulation entry that is empty or has an internal space; entries are
trimmed.

{% <rust> %}
```rust
use cloudevents_kit::Event;

let event = Event::builder("1", "/hr", "com.example.employee.updated")
    .dataclassification("confidential")
    .dataregulation(&["GDPR", "HIPAA"])
    .build()?;
let c = event.classification()?.unwrap();
assert_eq!(c.level, "confidential");
assert_eq!(c.regulations().collect::<Vec<_>>(), ["GDPR", "HIPAA"]);
# Ok::<(), cloudevents_kit::Refusal>(())
```
{% </rust> %}

## Deprecation

`deprecated()` sets `deprecated: true`. `deprecationfrom` and `deprecationsunset` are
timestamps, `deprecationmigration` an absolute URI; set them with `extension`. Because a
binary-mode header carries text, `deprecation()` also accepts them as strings and parses
them. It refuses `deprecated` other than `true`, a sunset before `from`, a migration that
is not an absolute URI, and any of the others without `deprecated`.

{% <rust> %}
```rust
use cloudevents_kit::Event;

let event = Event::builder("1", "/s", "com.example.v1.reading")
    .deprecated()
    .extension("deprecationsunset", "2027-06-30T00:00:00Z")
    .extension("deprecationmigration", "https://example.com/migrate-to-v2")
    .build()?;
let d = event.deprecation()?.unwrap();
assert_eq!(d.sunset.unwrap().as_str(), "2027-06-30T00:00:00Z");
# Ok::<(), cloudevents_kit::Refusal>(())
```
{% </rust> %}

## dataref

`dataref` is where the data can be fetched (the claim-check pattern), a URI-reference.
`dataref()` checks it; cloudevents-kit never fetches it.

## Profiles

The readers refuse everything the specification forbids. What *your* receiver needs on
top (a `subject`, a known `type`, a classification) is a
[`Profile`](https://docs.rs/cloudevents-kit/latest/cloudevents_kit/struct.Profile.html),
built as a `const`:

{% <rust> %}
```rust
use cloudevents_kit::{Classifications, Event, Profile, ext::CLASSIFICATION_LEVELS};

const ORDERS: Profile = Profile::new()
    .require(&["subject", "time", "partitionkey"])
    .allow(&[("type", &["com.example.order.placed", "com.example.order.paid"])])
    .classification(Classifications {
        levels: CLASSIFICATION_LEVELS,
        regulations: &["GDPR"],
        categories: &["standard", "sensitive"],
    });

let event = Event::builder("1", "/shop", "com.example.order.placed")
    .subject("order/42")
    .time("2026-12-06T10:00:00Z")
    .partitionkey("customer/7")
    .dataclassification("confidential")
    .dataregulation(&["GDPR", "ISO-27001"])
    .build()?;

let refusal = ORDERS.check(&event).unwrap_err();
assert_eq!(refusal.code(), "unknown-value");
assert_eq!(refusal.to_string(), "dataregulation `ISO-27001` is not a value this receiver understands");
# Ok::<(), cloudevents_kit::Refusal>(())
```
{% </rust> %}

| Setter | Checks | Refusal |
|---|---|---|
| `require(&[names])` | each attribute, core or extension, is present | `missing-attribute` |
| `classification(known)` | `dataclassification` is present and listed; every `dataregulation` entry and the `datacategory` are listed; the extension's own rules hold | `missing-attribute`, `unknown-value`, `invalid-attribute` |
| `allow(&[(name, &[values])])` | when present, the attribute has one of the values, compared as canonical strings | `unknown-value` |

Checks run in that order and stop at the first violation. Each setter replaces its list.
`Profile::new()` checks nothing beyond the specification.

Turning classification on is the receiver's claim that it supports the data
classification extension, and that extension says a receiver that supports it and does
not know a value must reject the event. An empty list knows no value, so any value of
that attribute is refused. Without `classification`, any well-formed classification passes.
