# cvln

**Transport leaf for the Veilid network.**

`cvln` will connect `cmsh` to the Veilid network, the primary anonymous P2P backend. A spike still has to confirm Veilid before building on it.

Status: name reserved, no implementation yet.

## Boundaries

What it does:

- Implements the `cmsh` backend interface over Veilid and declares its capabilities.

What it never does:

- Payload-agnostic: never interprets or stores payloads.
- Never decides fallback (that is `cmsh`).

## License

Copyright 2026 Julian Y. Richard Corbet. Licensed under
[LGPL-3.0-only](LICENSES/LGPL-3.0-only.txt)
[WITH LGPL-3.0-linking-exception](LICENSES/LGPL-3.0-linking-exception.txt).
See [LICENSE.md](LICENSE.md).
