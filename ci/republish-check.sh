#!/usr/bin/env bash
set -euo pipefail
: "${CI:?CI only}"
export CARGO_BUILD_JOBS="${CI_JOBS:-2}"
export CARGO_PROFILE_DEV_DEBUG=0
export CARGO_PROFILE_TEST_DEBUG=0
export CARGO_NET_GIT_FETCH_WITH_CLI=true
export CARGO_HTTP_USER_AGENT=network-adapter-ci
export RUSTFLAGS="${RUSTFLAGS:---cfg tokio_unstable}"
rustc --version
cargo test --locked --test owner_republish
