#!/usr/bin/env bash
set -euo pipefail
: "${CI:?CI only}"
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-2}"
export CARGO_PROFILE_DEV_DEBUG=0
export CARGO_PROFILE_TEST_DEBUG=0
export CARGO_HTTP_USER_AGENT=network-adapter-ci
export CARGO_NET_GIT_FETCH_WITH_CLI=true
export RUSTFLAGS="${RUSTFLAGS:---cfg tokio_unstable}"
rustc --version
python3 .github/check-first-party.py --archive
cargo fmt --all --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
