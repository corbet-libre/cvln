# Bootstrap-only operator nodes

Use the maintained `veilid-server` from the same core revision as the clients.
No service is deployed by this repository. Site address, key custody and DNS
remain operator configuration; no community identifier or record is provisioned.

Required server configuration overlay:

```yaml
client_api:
  ipc_enabled: false
  network_enabled: false
core:
  capabilities:
    disable: [DHTV]
```

DHTV is upstream's DHT value-storage capability. Core checks the advertised
capability when handling inbound GetValue/SetValue. Disable it from initial
startup, do not give bootstrap nodes record capabilities or application workloads,
and verify both their advertised capability list and empty local/remote record
inventory. Disabling the capability on an existing data-bearing node does not
prove that previously stored records have been removed. Use new bootstrap-only
nodes and establish the inventory before admission; do not silently repurpose a
member node. Core's identity/routing state is not a community storage service.

Upgrade order: bootstrap servers must run veilid 0.6.0 before their clients do. At
the held revision, nodes bootstrap only over B02T and TXT-record bootstrap is gone
(upstream `CHANGELOG.md`).

Follow upstream's `BOOTSTRAP-SETUP.md`: print each server's node line with
`veilid-server --dump-bootstrap-records`, sign all node lines once with
`veilid-server --sign-bootstrap-payload`, put the resulting `2|` line into every
server's `bootstrap_records`, and give clients the signing public key in
`bootstrap_keys`. A bootstrap given as a host name or a bare address is
dialed over WSS or WebTransport; this crate builds WSS only, so such a server needs
a certificate for that name or address. No custom registry, mailbox, relay or restore database is added.

The CI network script (`ci/network.py`) makes an unsigned payload the same way, but
it does not work with the held revision: its nodes need a default route, which
Docker's `--internal` network does not give as far as we know, and in a hand-run
private network with a route the plain nodes did not join within 90 s (cause not
found). Production DNS and key trust still need their own qualification.

In CI only, loopback control is enabled to audit the DHTV configuration and zero
record/subkey/watch inventories on both bootstrap nodes. Six separate ordinary
nodes model active user devices holding DHT data. They are not deployment plans
for operator-hosted storage. Native clients participate while their app is in use;
mobile suspension cannot be promised to preserve continuous participation.

HTTPS-browser capability is refused. Do not compensate with a storing relay.
