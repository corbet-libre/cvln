# Coverage contract

CI targets 100% of reachable production lines and branches. Stable Rust runs
the existing native and wasm checks. Nightly Rust is used only for LLVM branch
instrumentation, which currently requires it. Both jobs use the same resolved
Cargo.lock snapshot; all build and test commands after resolution use --locked.

The native-network job instruments the native tests and real container participant
with cargo-llvm-cov's external-test environment. Containers write profiles to the
same job-owned profile directory. The following coverage job checks those reports;
it does not rerun the network. Raw JSON, LCOV and annotated text are retained even
when the coverage gate fails. The checker compares emitted integer counters;
rounded percentages and an empty report cannot pass. Upstream's default exclusions
remove tests/examples and dependencies; every cvln production source remains in
the denominator. No production source exclusions are currently approved.

A failing gate is missing evidence, not permission to lower the threshold or
change domain behavior. Add meaningful failure and round-trip tests. Document
any genuinely unreachable defensive branch precisely before excluding it. Native
coverage does not establish browser execution. HTTPS transport is refused, and
its Wasm build check is not a claim of browser message interoperability.

First-party dependencies follow main. Their resolved full revisions remain in
Cargo.lock, with exactly one source per first-party crate. Dependabot maintains
committed snapshots; CI refreshes once per run and retains the tested snapshot.
Auto-merge requires protected main and successful substantive checks on the
exact current Dependabot head. It never executes PR code with write permissions.

## Emitted source metric

The acceptance metric is now 100% of upstream LLVM LCOV's emitted production
source line counters (DA) and branch counters (BRDA), from the same execution as
the retained raw JSON. This is source coverage, not every generic instantiation.
LLVM JSON and LCOV summary totals can count generic copies differently from
the merged source records. The original JSON checker remains diagnostic code;
its stricter instantiation totals are not described as passed.

The source gate requires a nonempty report, an exact file inventory matching the
companion JSON, matching raw summary metadata, complete emitted branch counts
and no duplicate, unknown or zero counters. It has no production exclusions.
Actual browser/device execution remains separate from native coverage.

## Where the gate runs

The gate is the `coverage` job, started by hand. It does not pass on the current
tree: much of `native.rs` is reached only by the container network test. The
`verify` job runs on pushes to main and on pull requests without it. The gate
joins `verify` again once it passes.
