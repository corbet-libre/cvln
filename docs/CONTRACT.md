# Veilid backend contract

`cvln` is Mesh's Veilid message backend and the owner of the single
`veilid-core` instance. It maps upstream app messages/calls, private routes and
record capabilities without defining its own cryptography or DHT semantics.
`cdht` owns byte-compatible records; network choice is delegated to `cfbk`.

States: Disabled, Attaching, Ready, RouteLost/Renewing, Unavailable. Disabled or
unqualified backends cannot become selectable in release clients. Every call,
message, queue and parse operation must have explicit bounds and failure paths.
Community scopes have independent transport identities and keys.

Acceptance requires actual native/wasm message parity, upstream record vectors,
Tor-held record import without conversion, real browser HTTPS interoperability,
route renewal/loss and privacy qualification. Operator nodes store no DHT data.
This scaffold implements none of those states yet; an empty coverage inventory
must fail rather than certify a working transport.
