#!/usr/bin/env bash
set -euo pipefail
: "${CI:?CI only}"
: "${RUNNER_TEMP:?}"
: "${LLVM_PROFILE_FILE:?coverage instrumentation required}"
command -v nix-build
[[ -r /dev/kvm && -w /dev/kvm ]]
# Resolve the maintained unstable channel once; retain its exact revision receipt.
# This is an isolated test dependency, never a product manifest pin.
nix flake metadata --json github:NixOS/nixpkgs/nixos-unstable > network-nixpkgs.json
cvln_nixpkgs=$(python3 -c 'import json; print(json.load(open("network-nixpkgs.json"))["path"])')
cvln_driver=$(nix-build ci/network-vm.nix -A driver --no-out-link \
  --max-jobs "${CI_NIX_JOBS:-2}" --cores 2 \
  --arg pkgs "import $cvln_nixpkgs {}" --arg binaries "$(pwd)/target/network-image")
cvln_vm_output="$RUNNER_TEMP/vm-output"
mkdir -p "$cvln_vm_output"
set +e
out="$cvln_vm_output" "$cvln_driver/bin/nixos-test-driver"
cvln_vm_status=$?
set -e
[[ ! -f "$cvln_vm_output/network-report.json" ]] || cp "$cvln_vm_output/network-report.json" .
cvln_profiles=$(dirname "$LLVM_PROFILE_FILE")
mkdir -p "$cvln_profiles"
if [[ -d "$cvln_vm_output/profiles" ]]; then
  find "$cvln_vm_output/profiles" -type f -name '*.profraw' -exec cp '{}' "$cvln_profiles/" \;
fi
exit "$cvln_vm_status"
