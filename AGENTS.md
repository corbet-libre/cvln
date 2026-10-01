# Agent instructions

Write all code comments and documentation in English.

## Product boundary

- Transport leaf for the Veilid network, the primary P2P backend under the cmsh facade.
- Implements the `cmsh` backend interface over Veilid and declares its capabilities.
- Payload-agnostic: never interprets or stores payloads.
- Never decides fallback: `cfbk` selects the network for the `cmsh` facade.
- This crate is LGPL-3.0-only WITH LGPL-3.0-linking-exception. Do not add implementation code available only under the full GPL or AGPL.

## Quality boundary

- `cargo fmt --check`, `cargo clippy --all-targets` (no warnings),
  `cargo test` — all green before every commit. No local workstation
  builds; use GHA, Crow as fallback.
