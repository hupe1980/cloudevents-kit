# AGENTS.md — cloudevents-kit

Strict, sans-I/O CloudEvents 1.0 for Rust: the JSON format, the HTTP and Kafka bindings,
the documented extensions, receiver profiles and Subscriptions API filters. `no_std` +
`alloc`, **no dependencies** without features.

`README.md` (which is also the crate documentation) describes the product and
`site/content/docs/` the guides; neither is restated here. This file is the standing
facts and traps an agent needs before touching code.

## Ground rules

- **Breaking changes are fine** until 1.0: hard cuts, no compatibility shims, a note in
  `CHANGELOG.md`.
- **Some working directories are gitignored** (design notes, specifications, local
  feedback files). A clean `git status` does not mean nothing happened. Nothing published
  (code, doc comments, `README.md`, `site/`, this file) may point into them.
- **Docs and comments state current truth only.** History goes in `CHANGELOG.md`.
- **Cite the specification** in refusal messages and doc comments as `[CE §…]`,
  `[JSON §…]`, `[HTTP §…]`, `[KAFKA §…]`, `[SUB §…]`, `[CESQL §…]`, `[EXT name]`, `[WH §…]`.

## Invariants the gate enforces

- **No dependencies without features.** `just no-std` fails if `cargo tree
  --no-default-features` shows any normal dependency. Test peers live in the separate
  `oracles/` crate (`publish = false`).
- **No panic path.** `clippy::indexing_slicing`, `unwrap_used`, `expect_used` and `panic`
  are denied outside tests (`src/lib.rs`). Use `get`, `split_first`, slice patterns.
- **MSRV 1.85** (1.88 with `time`): no let-chains (`if let … &&`). Property tests need
  newer Rust and live in `oracles/`.
- **An `Event` is valid by construction.** Every reader funnels through `EventBuilder`;
  do not add a path that builds an `Event` without it.
- **One error type.** Every failure is a `Refusal` with a stable `code()`; adding a code is
  a breaking change.
- **Limits are refused, never clamped**, and the refusal names the limit (`tests/limits.rs`).

## Build and test

```bash
just ci          # test, lint, no-std, deny, oracles: the gate
just test        # all feature sets, doctests, MSRV
just oracles     # cloudevents-sdk differential, codec oracles, JSON Schema, proptest
just fuzz 60     # every fuzz target for 60 s (nightly, cargo-fuzz)
just site        # serve site/ with zola
just doctor      # which of the tools above are missing
```

Run `cargo fmt` after any scripted edit.

## Where things are

| Path | What |
|---|---|
| `src/event.rs`, `src/builder.rs` | `Event` and the one path that builds it |
| `src/value.rs`, `src/data.rs` | `Value`, `Timestamp`, `Data` |
| `src/codec/` | hand-written Base64, percent-encoding, URI, RFC 3339, media types |
| `src/json.rs`, `src/http/`, `src/kafka.rs` | the format and the bindings; `http::Collected` is shared with Kafka |
| `src/ext.rs`, `src/profile.rs` | extension accessors, receiver profiles |
| `src/filter.rs`, `src/sql/` | Subscriptions API filters; CloudEvents SQL (lexer, parser, functions) |
| `tests/vectors/filters/`, `tests/vectors/cesql/` | filter vectors (Knative's suite, the CESQL TCK's recreations, ours); the CESQL v1.0 TCK |
| `tests/vectors/deliveries/` | what Event Grid, Eventarc, Dapr and Knative document, verbatim, with sources and the expected result |
| `tests/regressions.rs` | bugs found in peer SDKs and advisories, named after the public issue |
| `oracles/` | differential and property tests; `oracles/expected.md` lists every known difference from `cloudevents-sdk` |

## Traps

- **Equality is not structural.** `Integer(5)` equals `String("5")` as an extension,
  because a binding carries every attribute as a string. Keep `PartialEq` and the
  bindings in step.
- **`time` keeps its text.** Comparisons are by instant, but every writer emits the text
  that was read; never reformat it.
- **Kafka header names are exact** (`ce_`), HTTP header names case-insensitive (`ce-`);
  Kafka values are raw UTF-8, HTTP values percent-encoded. `Collected` takes the prefix
  and a percent flag.
- **JSON data without `datacontenttype`** gets `application/json` when written to a
  binding, and binary data without one is never assumed to be JSON [JSON §3.1.2].
- **An empty HTTP body** is empty data when a content type is present, and no data
  otherwise.
