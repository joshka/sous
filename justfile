# Tools come from .config/mise.toml (`mise install`); rustfmt needs a nightly toolchain.

default:
    @just --list

# Format Rust (nightly rustfmt, for its unstable options) and Markdown.
fmt:
    cargo +nightly fmt --all
    rumdl fmt .

fmt-check:
    cargo +nightly fmt --all -- --check

clippy:
    cargo clippy --all-targets --locked -- -D warnings

test:
    cargo test --locked

docs:
    RUSTDOCFLAGS='-D warnings' cargo doc --no-deps --document-private-items --locked

deny:
    cargo deny --config .config/deny.toml check

machete:
    cargo machete

typos:
    typos --config .config/typos.toml

lint-md:
    rumdl check .

# Audit sous with its own checks, uncommitted work included; fails on any FAIL.
self-audit:
    cargo run --quiet --locked -- audit --rev @ .

# Run every check.
ci: fmt-check clippy test docs deny machete typos lint-md self-audit

# Refresh the repo list, then scan and audit every repo.
audit-all:
    cargo run --release -- repos
    cargo run --release -- scan
    cargo run --release -- audit
