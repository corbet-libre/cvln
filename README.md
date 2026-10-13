# cvln

**Transport leaf for the Veilid network.**

## Scope

Home: `cmsg` → `cmsh` → `cvln`. This native leaf owns one `veilid-core`
instance: attach, private-route allocation/loss, app messages/calls and upstream
DHT access. It is a candidate for Mesh's network-independent message interface.
Native whole-record custody is implemented as a candidate; network and coverage qualification remain pending. `cfbk` selects the network;
Veilid speaks messages directly and does not use Ferry stream framing.

The intended lifecycle is Disabled → Attaching → Ready, then RouteLost/Renewing
or Unavailable. It must never silently downgrade privacy, load a second Veilid
stack, run Veilid over Tor, or introduce operator DHT storage. It cannot promise
remote deletion or interpret LRU eviction as record expiry.

Native implementation candidate: `Node` owns one core runtime; `Messages` exposes
bounded `app_message`, `app_call` and `listen`, with one-use replies. Each listener
publishes an independent upstream private route. Listener drop, route loss or
queue overflow closes that listener; dropping it releases the route. Callers publish a replacement through their
existing reachability owner. Uncertain application traffic is never retried.

`Node::record_backend` returns a bounded whole-record factory sharing the same
core as Messages. Owner recreation retains the original **full** record key,
schema and subkeys. Republication preserves sequence and decrypted content;
fresh nonce/ciphertext/signature are expected. Core owns signature checks,
encryption, replication, offline persistence and watch reconciliation. The
adapter refuses equal-sequence conflicts and never retries ambiguous writes.
Startup staging is serialized with the first attachment attempt. Once attachment
has been attempted, republication uses core's atomic online DHT transaction;
offline failure never falls back to a separate check/set. Raw core handles stay
private. Public watch events carry only opaque keys, changed ranges and count.
`signed_record_import()` refuses external import; no production table mutation,
format conversion or third-party re-signing is implemented.
`browser_https()` also refuses; native success cannot qualify an HTTPS PWA.

The caller supplies upstream configuration and explicit message resource limits.
Keep the Tokio runtime alive until `Node::shutdown` completes. No log subscriber
is installed; embedders must keep Veilid payload/key tracing disabled. Watch update
lag is observable and requires a fresh native read. Records API errors retain
upstream semantics; a failed lookup never establishes global absence.

CI contains actual local native persistence tests and a multi-container network
fixture: two bootstrap servers with DHTV disabled, six normal member storage nodes,
and independent application processes. It tests messages/calls, watch hints,
owner restart and recovery on a fresh node after old devices stop. Fixture record
capabilities are supplied directly; this does not test passkey restore or public
retention. Qualification and full coverage remain pending until the required CI
checks pass. See [the contract](docs/CONTRACT.md) and
[the native Records boundary](docs/RECORDS.md).

## License

Copyright 2026 Julian Y. Richard Corbet. Licensed under
[LGPL-3.0-only](LICENSES/LGPL-3.0-only.txt)
[WITH LGPL-3.0-linking-exception](LICENSES/LGPL-3.0-linking-exception.txt).
See [LICENSE.md](LICENSE.md).

## Continuous verification

Dependency updates follow main and are tested against one CI-resolved lockfile.
Line and branch coverage target 100%; failures remain blocking. See
[the coverage contract](docs/COVERAGE.md) for measurement and exclusions.
