+++
title = "Compared"
description = "cloudevents-kit next to the official cloudevents-sdk crate: I/O model, no_std, validation, refusals, extensions, filters and CloudEvents SQL."
weight = 110

[extra]
seo_title = "cloudevents-kit vs cloudevents-sdk (Rust CloudEvents crates compared)"
+++

The official [`cloudevents-sdk`](https://crates.io/crates/cloudevents-sdk) integrates with
actix, axum, warp, poem, reqwest, rdkafka and NATS. Use it when those integrations are
what you need. cloudevents-kit is for systems that must refuse a bad event, explain why,
and run anywhere.

| | cloudevents-kit | cloudevents-sdk 0.9 |
|---|---|---|
| I/O | none: headers and bytes in, event out | framework integrations |
| `no_std`, no dependencies | yes | no |
| Extension names, `Integer` range, URI attributes | validated | not validated |
| `ce-data` header, duplicate attributes | refused | read as an extension / last one wins |
| `time` and data bytes after a round trip | unchanged | `time` reformatted |
| Refusals | one enum, stable codes, the attribute named | several error types |
| Extensions with typed accessors, profiles | yes | no |
| Subscriptions API filters, CloudEvents SQL | yes | no |
| JSON read / write, one event | 1.0 µs / 0.3 µs | 1.8 µs / 0.4 µs |
| HTTP binary read, one event | 0.9 µs, every rule checked | 0.8 µs |

The differences are tested one by one in the repository's `oracles/` crate, which reads
the same inputs with both crates and lists every expected disagreement. The timings are `just bench` on one Apple
M-series core; run it on yours.
