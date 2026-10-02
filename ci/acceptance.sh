#!/usr/bin/env bash
set -euo pipefail
[[ "${CI:-}" == crow ]]
: "${CI_ACCEPTANCE_ARTIFACTS:?}"
export PYTHONDONTWRITEBYTECODE=1
export CARGO_HTTP_USER_AGENT=network-adapter-ci
export CARGO_NET_GIT_FETCH_WITH_CLI=true
export RUSTFLAGS='--cfg tokio_unstable'
export RUNNER_TEMP
RUNNER_TEMP=$(mktemp -d "${TMPDIR:-/tmp}/cvln-acceptance.XXXXXXXX")
export DEPENDENCY_METADATA="$CI_ACCEPTANCE_ARTIFACTS/resolved-dependency-metadata.json"
cargo metadata --locked --all-features --format-version 1 > "$DEPENDENCY_METADATA"
python3 .github/check-first-party.py --archive --metadata "$DEPENDENCY_METADATA"
# Acquire the exact resolved runner before any product compilation, not during it.
bash ci/wasm-runner.sh
export PATH="$CI_ACCEPTANCE_ARTIFACTS/wasm-runner:$PATH"
export CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUNNER=wasm-bindgen-test-runner
export WASM_BINDGEN_USE_BROWSER=1
export CHROMEDRIVER
CHROMEDRIVER=$(command -v chromedriver)
export CHROME
CHROME=$(command -v chromium)
# Maintained runner capability interface; keep the exact qualified browser and
# isolated profile explicit. No media/device/transport simulation flags.
# https://wasm-bindgen.github.io/wasm-bindgen/wasm-bindgen-test/browsers.html
export WASM_BINDGEN_TEST_WEBDRIVER_JSON="$CI_ACCEPTANCE_ARTIFACTS/webdriver.json"
python3 - <<'PYDRIVER'
import json,os
from pathlib import Path
Path(os.environ['WASM_BINDGEN_TEST_WEBDRIVER_JSON']).write_text(json.dumps({
    'goog:chromeOptions': {
        'binary': os.environ['CHROME'],
        'args': ['--no-sandbox','--disable-dev-shm-usage','--no-first-run',
                 '--no-default-browser-check','--disable-background-networking',
                 '--disable-component-update','--disable-sync','--no-proxy-server',
                 '--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE localhost, EXCLUDE 127.0.0.1',
                 '--user-data-dir='+str(Path(os.environ['RUNNER_TEMP'])/'browser-profile')]
    }
})+'\n')
PYDRIVER
printf '[]\n' > "$CI_ACCEPTANCE_ARTIFACTS/phases.json"
cvln_expected_lock=$(sha256sum Cargo.lock | cut -d ' ' -f1)
phase() {
  local name=$1
  shift
  local before after status
  before=$(sha256sum Cargo.lock | cut -d ' ' -f1)
  [[ "$before" == "$cvln_expected_lock" ]]
  if "$@" > "$CI_ACCEPTANCE_ARTIFACTS/$name.log" 2>&1; then
    cat "$CI_ACCEPTANCE_ARTIFACTS/$name.log"
  else
    status=$?
    cat "$CI_ACCEPTANCE_ARTIFACTS/$name.log"
    printf 'Acceptance phase %s failed with exit %s\n' "$name" "$status" >&2
    return "$status"
  fi
  after=$(sha256sum Cargo.lock | cut -d ' ' -f1)
  [[ "$before" == "$after" ]]
  python3 - "$CI_ACCEPTANCE_ARTIFACTS/phases.json" "$name" "$before" "$after" <<'PY'
import json,sys
from pathlib import Path
path,name,before,after=sys.argv[1:]
p=Path(path); phases=json.loads(p.read_text())
assert not any(item['name']==name for item in phases)
phases.append(dict(name=name,status='passed',lock_before=before,lock_after=after,log=name+'.log'))
p.write_text(json.dumps(phases,indent=2)+'\n')
PY
}
network_phase() (
  printf '%s  %s\n' "$CI_ACCEPTANCE_COVERAGE_SHA256" "$CI_ACCEPTANCE_COVERAGE_SETUP" | sha256sum --check --strict
  . "$CI_ACCEPTANCE_COVERAGE_SETUP"
  export CVLN_NETWORK_EXECUTOR=nixos-test
  # Instrument actual core tests and the participant executed inside the real VM.
  bash ci/coverage-network.sh
  python3 - "$CI_ACCEPTANCE_ARTIFACTS/network-report.json" <<'PY'
import json,sys
report=json.load(open(sys.argv[1]))
required=['private_messages','calls','watch','owner_restart','owner_rehydration','fresh_device','bootstrap_dht_disabled','owner_semantic_switch','public_watch_metadata_only','competing_republication']
assert all(report.get(key) is True for key in required), report
# Passkey composition remains the Vault/Keys integration gate, not inferred here.
assert report['passkey_restore']=='not tested: requires Vault/Keys composition'
PY
)
coverage_phase() {
  python3 .github/test-source-coverage.py
  python3 .github/check-source-coverage.py "$CI_ACCEPTANCE_ARTIFACTS/coverage.lcov" "$CI_ACCEPTANCE_ARTIFACTS/coverage.json" "$CI_ACCEPTANCE_ARTIFACTS/coverage.txt"
  bash ci/coverage-browser.sh
}
policy_phase() {
  python3 .github/check-first-party.py --archive --metadata "$DEPENDENCY_METADATA"
  cargo deny --locked check advisories
}
phase native bash ci/native-check.sh
phase wasm cargo check --locked --target wasm32-unknown-unknown
# The owned browser coverage runtime builds minicov for wasm32 even in this stable
# phase, and minicov hard-codes the compiler name `clang`: the qualified compiler's
# directory goes in front of PATH for this one phase only (no PATH fallback).
printf '%s  %s\n' "$CI_ACCEPTANCE_WASM_COVERAGE_SHA256" "$CI_ACCEPTANCE_WASM_COVERAGE_SETUP" | sha256sum --check --strict
wasm_clang_dir=$(. "$CI_ACCEPTANCE_WASM_COVERAGE_SETUP" >/dev/null 2>&1; dirname "$CC_wasm32_unknown_unknown")
[[ "$wasm_clang_dir" == /nix/store/* ]]
PATH="$wasm_clang_dir:$PATH" phase browser cargo test --locked --target wasm32-unknown-unknown --test browser
phase native-network network_phase
phase coverage coverage_phase
phase dependency-policy policy_phase
