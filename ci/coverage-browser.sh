#!/usr/bin/env bash
set -euo pipefail
: "${CI:?CI only}" "${CI_ACCEPTANCE_ARTIFACTS:?}"
printf '%s  %s\n' "$CI_ACCEPTANCE_WASM_COVERAGE_SHA256" "$CI_ACCEPTANCE_WASM_COVERAGE_SETUP" | sha256sum --check --strict
. "$CI_ACCEPTANCE_WASM_COVERAGE_SETUP"
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS
export CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUNNER='python3 ci/browser-coverage-runner.py'
export CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUSTFLAGS='-Zno-profiler-runtime -Clink-args=--no-gc-sections --cfg=owned_browser_coverage'
export WASM_BINDGEN_TEST_ONLY_WEB=1 WASM_BINDGEN_SPLIT_LINKED_MODULES=1
export CVLN_BROWSER_COVERAGE_RECEIPT="$CI_ACCEPTANCE_ARTIFACTS/browser-coverage-runtime.json"
# Only the test-only profiler binding and harness are outside the product source
# inventory. Neither native nor Wasm product code receives a coverage exclusion.
cvln_ignore='/(tests|\.ci)/'
cargo llvm-cov test --locked --branch --coverage-target-only --target wasm32-unknown-unknown --test browser --json --output-path "$CI_ACCEPTANCE_ARTIFACTS/wasm-coverage.json" --ignore-filename-regex "$cvln_ignore"
cargo llvm-cov report --locked --branch --target wasm32-unknown-unknown --lcov --output-path "$CI_ACCEPTANCE_ARTIFACTS/wasm-coverage.lcov" --ignore-filename-regex "$cvln_ignore"
cargo llvm-cov report --locked --branch --target wasm32-unknown-unknown --text --output-path "$CI_ACCEPTANCE_ARTIFACTS/wasm-coverage.txt" --ignore-filename-regex "$cvln_ignore"
python3 .github/check-source-coverage.py "$CI_ACCEPTANCE_ARTIFACTS/wasm-coverage.lcov" "$CI_ACCEPTANCE_ARTIFACTS/wasm-coverage.json" "$CI_ACCEPTANCE_ARTIFACTS/wasm-coverage.txt"
python3 - <<'PY'
import hashlib,json,os,shutil
from pathlib import Path
root=Path(os.environ['CI_ACCEPTANCE_ARTIFACTS'])
receipt=json.loads((root/'browser-coverage-runtime.json').read_text())
wasm=Path(receipt['wasm'])
retained=root/'browser-coverage.wasm'
shutil.copyfile(wasm,retained)
receipt['wasm_sha256']=hashlib.sha256(retained.read_bytes()).hexdigest()
(root/'browser-coverage-runtime.json').write_text(json.dumps(receipt,sort_keys=True,indent=2)+'\n')
PY
