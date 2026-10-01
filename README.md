# cvln

**Transport leaf for the Veilid network.**

## Scope

Home: `cmsg` → `cmsh` → `cvln`. This leaf owns the one `veilid-core`
instance: attach, private-route renewal, app messages/calls, native DHT access
for `cdht` and browser tab leader election. It is the full Veilid backend behind
Mesh's network-independent message interface. `cfbk` selects the network;
Veilid speaks messages directly and does not use Ferry stream framing.

The intended lifecycle is Disabled → Attaching → Ready, then RouteLost/Renewing
or Unavailable. It must never silently downgrade privacy, load a second Veilid
stack, run Veilid over Tor, or introduce operator DHT storage. It cannot promise
remote deletion or interpret LRU eviction as record expiry.

Status: name reserved; no implementation yet. Release activation requires real
native and browser HTTPS interoperability, upstream byte-conformance vectors,
owner import/record rehydration, route-loss recovery and privacy qualification.
A localhost browser result alone cannot qualify browser HTTPS operation.
No live backend or restore success is claimed. See [the contract](docs/CONTRACT.md).

## License

Copyright 2026 Julian Y. Richard Corbet. Licensed under
[LGPL-3.0-only](LICENSES/LGPL-3.0-only.txt)
[WITH LGPL-3.0-linking-exception](LICENSES/LGPL-3.0-linking-exception.txt).
See [LICENSE.md](LICENSE.md).

## Continuous verification

Dependency updates follow main and are tested against one CI-resolved lockfile.
Line and branch coverage target 100%; failures remain blocking. See
[the coverage contract](docs/COVERAGE.md) for measurement and exclusions.
