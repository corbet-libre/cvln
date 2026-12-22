#!/usr/bin/env bash
set -euo pipefail
: "${CI:?CI only}"
: "${RUNNER_TEMP:?}"
cargo build --locked --example participant
cargo metadata --locked --format-version 1 > "$RUNNER_TEMP/cvln-metadata.json"
cvln_upstream=$(python3 - "$RUNNER_TEMP/cvln-metadata.json" <<'PY'
import json,sys
p=next(p for p in json.load(open(sys.argv[1]))['packages'] if p['name']=='veilid-core')
assert p['source'].startswith('git+') and '#' in p['source']
print(p['source'].split('#')[1])
PY
)
cvln_root=$(pwd)
cvln_reports="${CI_ACCEPTANCE_ARTIFACTS:-$cvln_root}"
mkdir -p "$cvln_reports"
cvln_target=$(cargo metadata --locked --no-deps --format-version 1 | python3 -c 'import json,sys; print(json.load(sys.stdin)["target_directory"])')
git -c http.userAgent=network-adapter-ci init "$RUNNER_TEMP/cvln-upstream"
git -C "$RUNNER_TEMP/cvln-upstream" -c http.userAgent=network-adapter-ci fetch --depth=1 "${VEILID_GIT_URL:-https://gitlab.com/veilid/veilid.git}" "$cvln_upstream"
git -C "$RUNNER_TEMP/cvln-upstream" switch --detach FETCH_HEAD
# One upstream revision for participant and real server. Keep its own resolution
# as evidence: the server has additional dependencies outside the adapter graph.
env -u CARGO_ENCODED_RUSTFLAGS -u LLVM_PROFILE_FILE -u CARGO_LLVM_COV_TARGET_DIR -u CARGO_LLVM_COV -u CARGO_LLVM_COV_SHOW_ENV \
  RUSTFLAGS='--cfg tokio_unstable' CARGO_TARGET_DIR="${CVLN_SERVER_TARGET_DIR:-${CI_CACHE_ROOT:-$cvln_root/target}/cvln-server}" \
  cargo build --locked --manifest-path "$RUNNER_TEMP/cvln-upstream/Cargo.toml" -p veilid-server
CVLN_NETWORK_PROGRAMS="$cvln_reports/network-image"
export CVLN_NETWORK_PROGRAMS
mkdir -p "$CVLN_NETWORK_PROGRAMS"
cp "${CVLN_SERVER_TARGET_DIR:-${CI_CACHE_ROOT:-$cvln_root/target}/cvln-server}/debug/veilid-server" "$cvln_target/debug/examples/participant" "$CVLN_NETWORK_PROGRAMS/"
cp "$RUNNER_TEMP/cvln-upstream/Cargo.lock" "$cvln_reports/server-Cargo.lock"
printf '%s\n' "$cvln_upstream" > "$cvln_reports/upstream-revision.txt"
if [[ "${CVLN_NETWORK_EXECUTOR:-docker}" == nixos-test ]]; then
  bash ci/run-network-vm.sh
else
  python3 ci/network.py
fi
