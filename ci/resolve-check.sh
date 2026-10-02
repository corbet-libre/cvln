#!/usr/bin/env bash
set -euo pipefail
: "${CI:?CI only}"
: "${CARGO_HOME:?}" "${CI_COMMIT_SHA:?}" "${SOURCE_SHA256:?}"
export CARGO_HTTP_USER_AGENT=network-adapter-ci
export CARGO_NET_GIT_FETCH_WITH_CLI=true
mkdir -p "$CARGO_HOME/ccid-artifacts/cvln-resolution"
cvln_resolution=$(mktemp -d "$CARGO_HOME/ccid-artifacts/cvln-resolution/$CI_COMMIT_SHA.XXXXXXXX")
export CVLN_RESOLUTION_ARTIFACTS="$cvln_resolution"
retain_resolution() {
  local result=$?
  trap - EXIT
  cp Cargo.lock "$cvln_resolution/Cargo.lock"
  rustc --version --verbose > "$cvln_resolution/rustc.txt"
  cargo --version > "$cvln_resolution/cargo.txt"
  python3 - "$result" <<'PY'
import datetime,hashlib,json,os,sys
from pathlib import Path
root=Path(os.environ['CVLN_RESOLUTION_ARTIFACTS'])
sha=lambda p: hashlib.sha256(p.read_bytes()).hexdigest()
receipt={'schema':1,'exit_code':int(sys.argv[1]),'source_commit':os.environ['CI_COMMIT_SHA'],
         'source_archive_sha256':os.environ['SOURCE_SHA256'],
         'resolved_at':datetime.datetime.now(datetime.timezone.utc).isoformat(),
         'artifacts':{p.name:sha(p) for p in root.iterdir() if p.is_file()}}
path=root/'receipt.json'
path.write_text(json.dumps(receipt,sort_keys=True,indent=2)+'\n')
print(json.dumps({'resolution_receipt':str(path),'sha256':sha(path),'exit_code':receipt['exit_code']}))
PY
  exit "$result"
}
trap retain_resolution EXIT
python3 .github/check-first-party.py --archive
cargo update
sha256sum Cargo.lock
# The orchestrator fetches the retained artifact by exact path and digest. Never
# frame the complete lockfile as console data or perform a second resolution.
python3 .github/check-first-party.py --archive
