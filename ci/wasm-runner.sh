#!/usr/bin/env bash
# Same maintained upstream release acquisition as Beacon's reviewed CI runner.
set -euo pipefail
: "${CI_ACCEPTANCE_ARTIFACTS:?}"
: "${DEPENDENCY_METADATA:?}"
cvln_wasm_version=$(python3 - "$DEPENDENCY_METADATA" <<'PY'
import json,re,sys
versions={p['version'] for p in json.load(open(sys.argv[1]))['packages'] if p['name']=='wasm-bindgen'}
assert len(versions)==1, 'one matching wasm-bindgen required'
version=versions.pop()
assert re.fullmatch(r'[0-9]+\.[0-9]+\.[0-9]+',version)
print(version)
PY
)
cvln_wasm_archive="wasm-bindgen-${cvln_wasm_version}-x86_64-unknown-linux-musl.tar.gz"
cvln_wasm_base="${WASM_BINDGEN_DOWNLOAD_BASE:-https://github.com/wasm-bindgen/wasm-bindgen/releases/download}/${cvln_wasm_version}"
cvln_wasm_dir="$CI_ACCEPTANCE_ARTIFACTS/wasm-runner"
mkdir "$cvln_wasm_dir"
cd "$cvln_wasm_dir"
curl -A 'ci-dependency-fetch/1.0' --fail --location --retry 3 --remote-name "$cvln_wasm_base/$cvln_wasm_archive"
curl -A 'ci-dependency-fetch/1.0' --fail --location --retry 3 --remote-name "$cvln_wasm_base/$cvln_wasm_archive.sha256sum"
cvln_wasm_checksum=$(cut -d ' ' -f1 "$cvln_wasm_archive.sha256sum")
[[ "$cvln_wasm_checksum" =~ ^[0-9a-f]{64}$ ]]
printf '%s  %s\n' "$cvln_wasm_checksum" "$cvln_wasm_archive" | sha256sum --check --strict
tar -xzf "$cvln_wasm_archive" --strip-components=1
[[ "$(./wasm-bindgen --version)" == "wasm-bindgen $cvln_wasm_version" ]]
printf '%s  %s\n' "$cvln_wasm_checksum" "$cvln_wasm_archive" > "$CI_ACCEPTANCE_ARTIFACTS/runner-artifact.sha256"
./wasm-bindgen-test-runner --version > "$CI_ACCEPTANCE_ARTIFACTS/runner-version.txt"
