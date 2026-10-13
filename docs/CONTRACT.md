# Veilid backend contract

`cvln` is Mesh's Veilid message backend and the owner of the single
`veilid-core` instance. It maps upstream app messages/calls, private routes and
record capabilities without defining its own cryptography or DHT semantics.
`cdht` owns byte-compatible records; network choice is delegated to `cfbk`.

States: Disabled, Attaching, Ready, RouteLost/Renewing, Unavailable. Disabled or
unqualified backends cannot become selectable in release clients. Every call,
message, queue and parse operation must have explicit bounds and failure paths.
Community scopes have independent transport identities and keys.

Native message acceptance requires real private+safety-route traffic, independent
listener loss/replacement, bounded failures and privacy qualification. Native
Records additionally requires upstream byte vectors and Tor-held record import
without conversion. Browser message parity and HTTPS interoperability are a
separate blocked capability; native-only clients can qualify independently.
Operator nodes store no DHT data.
The native implementation is an unqualified candidate. Browser HTTPS and signed
record import remain explicit Unsupported results. Core receives the selected
configuration unchanged. Local resource limits close listeners on overflow; the
application must not interpret a successful send as durable delivery.
