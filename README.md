# cvln

**Transport leaf for the Veilid network.**

## Scope

### Purpose

cvln is the Veilid network backend behind the Mesh message interface and holds the single `veilid-core` instance.

### Owns

| Area | Description |
|---|---|
| Attach | Network attach and private-route renewal. |
| Messaging | Mapping Veilid `app_message` and `app_call` to Mesh. |
| Records | Veilid native DHT record capability for `cdht`, once qualified. |
| Browser tabs | Leader election across tabs. |

### Never

| Rule | Description |
|---|---|
| One stack | No second `veilid-core` stack. |
| Full backend | No mailbox-only role; this is a full network backend. |
| No layering | No Veilid over Tor. |
| Qualified release only | No release activation before qualification; a localhost test alone does not qualify browser HTTPS operation. |
| No deletion promise | No promise of remote deletion; cache eviction is not expiry. |

### States

Disabled, Attaching, Ready, RouteLost/Renewing, and Unavailable.

### Test obligations

| Area | Description |
|---|---|
| Conformance | Mesh and `cdht` byte-conformance vectors against the selected Veilid version. |
| Records | Owner import and rehydration of Tor-held records. |
| Browser | HTTPS interoperability evidence from real browser deployments. |
| Routes | Route renewal and loss recovery. |
| Privacy | Privacy qualification before release. |
| Common | Same test vectors on native and Wasm; full line and branch coverage with real round trips; injected delay, duplication, loss, cancellation, clock regression, corruption, and storage conflicts; per-community isolation; bounded inputs with no secrets in errors. |

## License

Copyright 2026 Julian Y. Richard Corbet. Licensed under
[LGPL-3.0-only](LICENSES/LGPL-3.0-only.txt)
[WITH LGPL-3.0-linking-exception](LICENSES/LGPL-3.0-linking-exception.txt).
See [LICENSE.md](LICENSE.md).

## Continuous verification

Dependency updates follow main and are tested against one CI-resolved lockfile.
Line and branch coverage target 100%; failures remain blocking. See
[the coverage contract](docs/COVERAGE.md) for measurement and exclusions.
