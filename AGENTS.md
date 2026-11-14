# cvln agent instructions

Write comments and documentation in English. Owned code forbids unsafe Rust
(`#![forbid(unsafe_code)]`, `src/lib.rs:4`).

## Build and test (lane: `~/agents/scratch/cbuild <lane> ...`)

- `fmt -p cvln -- --check` (exit 0)
- `clippy -p cvln --locked --all-targets -- -D warnings` (exit 0)
- `test -p cvln --locked` (exit 0: native lifecycle/storage/refusals 1,
  records 1, lib 0, doc 3)
- `check -p cvln --locked --target wasm32-unknown-unknown` (exit 0)
- CI-only (GHA verify (declared commands in `.ci/ccid.toml`)): wasm exec (`tests/browser.rs`, headless
  Chrome), nightly `llvm-cov` coverage gate (`docs/COVERAGE.md`).

## Hard invariants (each with its enforcing test)

- One `veilid-core` instance per process: a second start is `AlreadyStarted`;
  drop and shutdown release the runtime before any restart
  (`docs/CONTRACT.md:3-4`):
  `actual_core_local_lifecycle_storage_and_refusals` (`tests/native.rs`).
- Every call, message, queue and parse operation has an explicit bound and a
  failure path; oversized or invalid inputs are refused, never retried
  (`docs/CONTRACT.md:8-11`): same native test (`Invalid`/`Limit` asserts,
  `MAX_PAYLOAD` 32768).
- Browser HTTPS and signed record import stay explicit `Unsupported` results;
  native success never qualifies a PWA (`docs/CONTRACT.md:19-20`):
  `browser_and_raw_import_remain_explicitly_unavailable`
  (`tests/browser.rs`, wasm) plus the native asserts.
- No silent downgrade, no second Veilid stack, no Veilid-over-Tor, no
  operator DHT storage (`README.md` Scope, `docs/CONTRACT.md:18`).
- Publication is never durable delivery; watch lag needs a fresh native read
  (`docs/CONTRACT.md:22`).
- Native Records is an unqualified candidate: upstream byte vectors and
  Tor-held import without conversion are still required
  (`docs/CONTRACT.md:13-17`, `docs/RECORDS.md`).

Pointers: `docs/CONTRACT.md`, `docs/RECORDS.md`, `docs/BOOTSTRAP.md`,
`docs/COVERAGE.md`.
