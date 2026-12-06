+++
title = "Compared"
description = "cloudevents-kit next to the official cloudevents-sdk crate: I/O model, no_std, validation, refusals, extensions, filters and CloudEvents SQL."
weight = 110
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

The differences are tested one by one in the repository's `oracles/` crate, which reads
the same inputs with both crates and lists every expected disagreement.
