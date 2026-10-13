#!/usr/bin/env bash
set -euo pipefail
[[ "${CI:-}" == crow ]]
: "${CI_ACCEPTANCE_ARTIFACTS:?}"
export PYTHONDONTWRITEBYTECODE=1
cvln_original_lock=$(sha256sum Cargo.lock | cut -d ' ' -f1)
for cvln_tool in cargo rustc rustfmt cargo-clippy cargo-deny curl tar python3 sha256sum node chromium chromedriver nix nix-build; do
  command -v "$cvln_tool"
done
[[ -r /dev/kvm && -w /dev/kvm ]]
[[ -d "$(rustc --print target-libdir --target wasm32-unknown-unknown)" ]]
python3 -c 'import selenium'
{
  rustc --version --verbose
  cargo --version
  cargo deny --version
  node --version
  chromium --version
  chromedriver --version
  nix --version
  (
    printf '%s  %s\n' "$CI_ACCEPTANCE_COVERAGE_SHA256" "$CI_ACCEPTANCE_COVERAGE_SETUP" | sha256sum --check --strict
    . "$CI_ACCEPTANCE_COVERAGE_SETUP"
    rustc --version --verbose
    cargo llvm-cov --version
  )
  (
    printf '%s  %s\n' "$CI_ACCEPTANCE_WASM_COVERAGE_SHA256" "$CI_ACCEPTANCE_WASM_COVERAGE_SETUP" | sha256sum --check --strict
    . "$CI_ACCEPTANCE_WASM_COVERAGE_SETUP"
    rustc --version --verbose
    [[ -d "$(rustc --print target-libdir --target wasm32-unknown-unknown)" ]]
    "$LLVM_COV" --version
    "$LLVM_PROFDATA" --version
  )
} > "$CI_ACCEPTANCE_ARTIFACTS/tool-versions.txt"
python3 .github/check-first-party.py --archive
python3 .github/test-source-coverage.py
cargo metadata --locked --all-features --format-version 1 > "$CI_ACCEPTANCE_ARTIFACTS/baseline-dependency-metadata.json"
python3 .github/check-first-party.py --archive --metadata "$CI_ACCEPTANCE_ARTIFACTS/baseline-dependency-metadata.json"
[[ "$(sha256sum Cargo.lock | cut -d ' ' -f1)" == "$cvln_original_lock" ]]
