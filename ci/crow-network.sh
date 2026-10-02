#!/usr/bin/env bash
set -euo pipefail
: "${CI:?CI only}"
# Use the provisioned KVM/Nix worker; Docker runs only inside the disposable VM.
command -v nix
command -v nix-build
[[ -r /dev/kvm && -w /dev/kvm ]]
export CVLN_NETWORK_EXECUTOR=nixos-test
command -v cargo-llvm-cov
cargo llvm-cov --version
rustc --version
export CARGO_BUILD_JOBS="${CI_JOBS:-2}"
export CARGO_PROFILE_DEV_DEBUG=0
export CARGO_PROFILE_TEST_DEBUG=0
export CARGO_NET_GIT_FETCH_WITH_CLI=true
export CARGO_HTTP_USER_AGENT=network-adapter-ci
export RUSTFLAGS="${RUSTFLAGS:---cfg tokio_unstable}"
export RUNNER_TEMP
RUNNER_TEMP=$(mktemp -d "${TMPDIR:-/tmp}/cvln-network-check.XXXXXXXX")
bash ci/coverage-network.sh
python3 .github/test-source-coverage.py
cvln_reports="${CI_ACCEPTANCE_ARTIFACTS:-.}"
python3 .github/check-source-coverage.py "$cvln_reports/coverage.lcov" "$cvln_reports/coverage.json" "$cvln_reports/coverage.txt"
