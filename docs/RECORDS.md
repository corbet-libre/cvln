# Native Records boundary

Veilid owns fanout, consensus, watches, eviction, persistence and rehydration.
`Node::record_backend()` shares the existing core runtime. The adapter does not put a
per-peer fanout engine in front of native core or start another stack.

Native initialization, authenticated reads, semantic republication, watch hints
and persisted owner reopen are available through bounded record capabilities.
Owner republication uses the owner's own keys through these public operations.
This avoids any need to import third-party records. Switch identity means the
original full read key, owner/schema, subkeys, sequence and decrypted content.
Fresh nonce, ciphertext and signature are expected on both transports.

At upstream main `dd8e2cdd72b5bf817172ac31c20872b168c5c8fc`:

- `create_dht_record` accepts an owner keypair and schema. Recreating them preserves
  the opaque locator, but `create_record.rs` always generates a new encryption
  secret. The original complete read key must be retained separately.
- `SetDHTValueOptions::min_seqnum` is available. A fresh subkey can use that
  sequence, but it is a floor after normal increment, not an exact override when
  another value already exists.
- Even with the original complete key, same plaintext, writer and sequence,
  `record_encryption.rs::maybe_encrypt_value_data` generates a random nonce before
  signing. The encrypted data and signature transcript therefore change. The
  public set options do not accept an original nonce.
- Sending original ciphertext with a key lacking its encryption secret produces
  a value with no nonce and uses the legacy signing transcript. It does not
  preserve the original encrypted value format.
- `get_dht_value` returns decoded ValueData, not the original signature/nonce blob.
  SignedValueData and StorageManager are private. A local `Ok(None)` write can be
  queued offline; it is not network durability. Flush status must be checked.

`tests/owner_republish.rs` exercises these public operations against two empty
real stores, with the same owner, schema, original complete read key and explicit
sequence. Upstream's public read-only diagnostic API is enabled only for tests to
compare stored nonces and signatures. It neither patches upstream nor edits tables.
Its execution receipt is required before claiming the observed behavior; the
presence of this test alone is not qualification.

`Node::record_backend(maximum)` creates one bounded capability factory for the
same core. `Records::open` never treats an unavailable replica as empty.
`Records::owner` checks the original full key against owner/schema before creating
local custody through public core APIs. It immediately reopens with that original
full key, replacing creation's newly generated secret before any values are used.

`Record::republish(subkey, sequence, plaintext)` accepts only its own writer.
It returns `Queued`, `Replicated` or an authenticated conflicting value. Same
sequence/content is checked without a new set. Before the first attachment attempt,
local staging holds a startup read lease through the actual write. Attach takes the
exclusive lease and permanently ends staging, including failed/cancelled attempts.
Thereafter, core's original `DHTTransaction` checks and sets the same transaction
snapshot; disagreement rolls back before commit. There is no offline fallback.
A higher or conflicting equal sequence is not overwritten. An uncertain error is
returned without retry. Caller cancellation leaves mutation and consuming commit/
rollback cleanup running with the record reservation held; close waits for it.
The native core owns the sole queue and durable store. In-flight opens likewise
retain their reservation. A saturated factory refuses further records.

The public raw RoutingContext escape is removed: it could otherwise attach core
or change a writer outside these gates. Restore composition must prepare the runtime,
initialize/stage the owner's original record, then attach and await actual flush.
Mesh exposes this order as `VeilidRuntime::prepare` followed by `attach`.

Public `Update::ValueChange(RecordHint)` drops the full read key and optional
plaintext before broadcasting. It carries only the original opaque locator,
changed ranges and remaining watch count. Compile-fail extraction tests and the
real network subscriber check this boundary. Record hints add no sequence or ACK.
The real network fixture also races independent owner transactions against core
watch updates and verifies that stale content never receives a later sequence.
Lag, termination and shutdown require refresh. Explicit close waits for the core;
keep the Tokio runtime alive through node shutdown.

The Records runtime facade validates public identity and bounds above this port.
Original Tor signed bytes are verified before their content is prepared for native
owner replay under the key owner's synchronous cipher callback. Raw signed-byte
forwarding and native authenticated plaintext are distinct ports: signatures are
never fabricated from decoded values. The native core is part of the in-process trust boundary. Actual
network/strict-coverage qualification remains pending; local fixtures do not
establish public retention or a WebAuthn/PRF restore ceremony.

Bootstrap servers advertise no DHTV capability. The container fixture checks their
local and remote record inventories after traffic. Member nodes use normal upstream
DHT defaults. Disabling DHTV does not remove bootstrap routing identity state.
