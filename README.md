# cloudevents-kit

Strict, sans-I/O CloudEvents for Rust.

> Experimental: pre-1.0, the API can change.

[CloudEvents](https://cloudevents.io) is the CNCF specification for describing events
in a common way. This crate is for systems that must refuse a bad event and run anywhere:
the envelope with the documented extensions as typed fields (partitioning, data
classification, correlation, auth context, distributed tracing), receiver profiles that
refuse an event missing what the receiver requires, with a named reason, the JSON format,
the HTTP and Kafka bindings as pure functions (headers and body in, event out, no I/O),
and the filter dialects of the CloudEvents Subscriptions API (`exact`, `prefix`,
`suffix`, `all`, `any`, `not`), evaluated as Knative Eventing evaluates them. The core is
`no_std`.

For a web service that wants framework integrations (actix, axum, reqwest, rdkafka),
use the official [`cloudevents-sdk`](https://crates.io/crates/cloudevents-sdk).

This first release holds the specification version and the attribute-name rule:

```rust
use cloudevents_kit::{is_valid_attribute_name, SPEC_VERSION};

assert_eq!(SPEC_VERSION, "1.0");
assert!(is_valid_attribute_name("partitionkey"));
assert!(!is_valid_attribute_name("partition_key"));
```

Not affiliated with or endorsed by the CloudEvents project or the CNCF.

Dual-licensed under MIT or Apache-2.0.
