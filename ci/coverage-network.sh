#!/usr/bin/env bash
set -euo pipefail
: "${CI:?CI only}"
# Upstream's external-test mechanism instruments the very participant binary
# executed in containers. All library code remains in the coverage denominator.
cvln_reports="${CI_ACCEPTANCE_ARTIFACTS:-.}"
mkdir -p "$cvln_reports"
source <(cargo llvm-cov show-env --sh --branch --no-cfg-coverage --no-cfg-coverage-nightly)
cargo llvm-cov clean --workspace
cargo test --locked
ci/build-network.sh
cargo llvm-cov report --locked --branch --json --output-path "$cvln_reports/coverage.json"
cargo llvm-cov report --locked --branch --lcov --output-path "$cvln_reports/coverage.lcov"
cargo llvm-cov report --locked --branch --text --output-path "$cvln_reports/coverage.txt"
