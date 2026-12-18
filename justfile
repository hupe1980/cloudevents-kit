# CI sets this for every job. A local gate that does not deny warnings cannot
# reproduce a CI failure.
export RUSTFLAGS := "-D warnings"

default: ci

# Everything CI gates on, runnable locally (fuzz and site aside).
ci: test lint no-std deny oracles

# Check the tools the recipes need.
doctor:
    #!/usr/bin/env bash
    set -uo pipefail
    for tool in cargo rustup just zola cargo-deny cargo-fuzz; do
        if command -v "$tool" >/dev/null; then echo "ok       $tool"; else echo "missing  $tool"; fi
    done
    rustup toolchain list | grep -q '^1.85.0' && echo "ok       rust 1.85.0 (MSRV)" || echo "missing  rustup toolchain install 1.85.0"
    rustup toolchain list | grep -q '^nightly' && echo "ok       nightly (docs, fuzz)" || echo "missing  rustup toolchain install nightly"
    for t in thumbv7em-none-eabihf wasm32-unknown-unknown; do
        rustup target list --installed | grep -q "$t" && echo "ok       $t" || echo "missing  rustup target add $t"
    done

# Every feature set: none, default, all; and the MSRV (1.85: `time` needs 1.88, so not there).
test:
    cargo test --locked -p cloudevents-kit --no-default-features
    cargo test --locked -p cloudevents-kit
    cargo test --locked -p cloudevents-kit --all-features
    cargo +1.85.0 test --locked -p cloudevents-kit --features json,jiff,http
    cargo run -q --locked --example produce
    cargo run -q --locked --example receive
    cargo run -q --locked --example route

lint:
    cargo fmt --all -- --check
    cargo clippy --locked --workspace --all-targets --all-features -- -D warnings
    cargo clippy --locked -p cloudevents-kit --lib --no-default-features -- -D warnings
    # As docs.rs builds it: nightly, every feature, `--cfg docsrs`.
    RUSTDOCFLAGS="-D warnings --cfg docsrs" cargo +nightly doc --locked --all-features --no-deps -p cloudevents-kit
    # The crate as published builds on its own (dirty: a local tree has uncommitted work).
    cargo package --locked --allow-dirty -p cloudevents-kit

fmt:
    cargo fmt --all
    cd fuzz && cargo fmt

# no_std builds (microcontroller, browser); without features, no dependency at all.
no-std:
    #!/usr/bin/env bash
    set -euo pipefail
    for target in thumbv7em-none-eabihf wasm32-unknown-unknown; do
        cargo build --locked -p cloudevents-kit --target "$target" --no-default-features
        cargo build --locked -p cloudevents-kit --target "$target" --no-default-features --features json,jiff
    done
    deps=$(cargo tree --locked -p cloudevents-kit --no-default-features -e normal --prefix none | tail -n +2)
    test -z "$deps" || { echo "dependencies without features:"; echo "$deps"; exit 1; }

# Licences, advisories, sources (deny.toml).
deny:
    cargo deny --all-features check

# Differential tests against cloudevents-sdk and the official JSON schema.
oracles:
    cargo test --locked --release -p cloudevents-kit-oracles

# Rough timings of the hot paths, next to cloudevents-sdk (not a gate).
bench:
    cargo run -q --locked --release -p cloudevents-kit-oracles --example bench

# Fuzz each target (nightly + cargo-fuzz).
fuzz seconds="60":
    cd fuzz && for t in json http_read kafka_read filter values sql; do cargo +nightly fuzz run "$t" -- -max_total_time={{seconds}} -timeout=20 || exit 1; done

# The documentation site (site/).
site:
    zola --root site build
