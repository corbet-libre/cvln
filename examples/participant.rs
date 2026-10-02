//! CI-only control process. Payloads and record capabilities stay on its private
//! stdin/stdout channel; the orchestrator emits only assertion results.
#[cfg(not(target_arch = "wasm32"))]
mod native {
    use cvln::{Incoming, Limits, Listener, Node, core::*};
    use serde_json::{Value, json};
    use std::{collections::HashMap, num::NonZeroUsize, time::Duration};
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt};

    pub async fn run() -> Result<(), Box<dyn std::error::Error>> {
        let input: Value = serde_json::from_slice(&std::fs::read("/config/member.json")?)?;
        let ip = input["ip"].as_str().ok_or("missing IP")?;
        let mut config =
            VeilidConfig::new("network_test", "transport", "org", Some("/state"), None);
        config.protected_store.always_use_insecure_storage = true; // Throwaway test keys.
        config.network.routing_table.bootstrap =
            serde_json::from_value(input["bootstrap"].clone())?;
        config.network.routing_table.bootstrap_keys.clear();
        config.network.routing_table.bootstrap_records =
            serde_json::from_value(input["records"].clone())?;
        config.network.network_key_password = Some(
            input["password"]
                .as_str()
                .ok_or("missing network key")?
                .into(),
        );
        config.network.upnp = false;
        config.network.detect_address_changes = Some(false);
        config.network.protocol.udp.listen_address = format!("{ip}:5150");
        config.network.protocol.udp.public_address = Some(format!("{ip}:5150"));
        config.network.protocol.tcp.listen_address = format!("{ip}:5150");
        config.network.protocol.tcp.public_address = Some(format!("{ip}:5150"));
        config.network.protocol.ws.listen_address = format!("{ip}:5150");
        config.network.protocol.ws.url = Some(format!("ws://{ip}:5150/ws"));
        let node = Node::start(
            config,
            Limits {
                queued_messages: NonZeroUsize::new(4).unwrap(),
                listeners: NonZeroUsize::new(2).unwrap(),
                deadline: Duration::from_secs(180),
            },
        )
        .await?;
        let messages = node.messages()?;
        let mut public_updates = node.updates();
        let factory = node.record_backend(NonZeroUsize::new(2).unwrap())?;
        let mut held_record: Option<cvln::Record> = None;
        let mut listeners: HashMap<String, Listener> = HashMap::new();
        let mut lines = tokio::io::BufReader::new(tokio::io::stdin()).lines();
        let mut output = tokio::io::stdout();
        output.write_all(b"{\"started\":true}\n").await?;
        output.flush().await?;
        while let Some(line) = lines.next_line().await? {
            let request: Value = serde_json::from_str(&line)?;
            let operation = request["op"].as_str().ok_or("missing operation")?;
            if operation == "stop" {
                break;
            }
            let result: Result<Value, Box<dyn std::error::Error>> = async {
                Ok(match operation {
                    "public_changes" => {
                        let mut hints = Vec::new();
                        while let Ok(update) = public_updates.try_recv() {
                            if let cvln::Update::ValueChange(cvln::RecordHint {
                                key,
                                subkeys,
                                count,
                            }) = update
                            {
                                let ranges: Vec<_> = subkeys
                                    .ranges()
                                    .map(|range| (*range.start(), *range.end()))
                                    .collect();
                                hints.push(json!({"key":key,"ranges":ranges,"count":count}));
                            }
                        }
                        json!(hints)
                    }
                    "attach" => {
                        node.attach().await?;
                        json!(true)
                    }
                    "state" => {
                        let s = node.attachment().await?;
                        json!({"ready":s.public_internet_ready,"peers":s.live_peer_count})
                    }
                    "listen" => {
                        let listener = messages.listen().await?;
                        let address = listener.address().to_vec();
                        listeners.insert(
                            request["name"].as_str().ok_or("missing name")?.into(),
                            listener,
                        );
                        json!(address)
                    }
                    "close" => {
                        listeners.remove(request["name"].as_str().ok_or("missing name")?);
                        json!(true)
                    }
                    "message" | "call" => {
                        let address: Vec<u8> = serde_json::from_value(request["address"].clone())?;
                        let payload: Vec<u8> = serde_json::from_value(request["payload"].clone())?;
                        if operation == "call" {
                            json!(messages.app_call(&address, &payload).await?)
                        } else {
                            messages.app_message(&address, &payload).await?;
                            json!(true)
                        }
                    }
                    "receive" => {
                        let listener = listeners
                            .get_mut(request["name"].as_str().ok_or("missing name")?)
                            .ok_or("unknown listener")?;
                        match tokio::time::timeout(Duration::from_secs(180), listener.next())
                            .await??
                        {
                            Incoming::Message(payload) => json!({"message":payload}),
                            Incoming::Call { payload, reply } => {
                                reply.send(&payload).await?;
                                json!({"call":payload})
                            }
                        }
                    }
                    "create" => {
                        if held_record.is_some() {
                            return Err("record already held".into());
                        }
                        let owner = Crypto::generate_keypair(CRYPTO_KIND_VLD0)?;
                        let schema = DHTSchema::dflt(1)?;
                        let read_bytes: [u8; 32] =
                            serde_json::from_value(request["read_secret"].clone())?;
                        let read_secret = BareSharedSecret::new(&read_bytes);
                        let record = factory
                            .initialize(cvln::RecordInitializer::owner(
                                schema.clone(),
                                owner.clone(),
                                SharedSecret::new(CRYPTO_KIND_VLD0, read_secret.clone()),
                            ))
                            .await?;
                        let key = RecordKey::from_opaque(record.key(), Some(read_secret));
                        held_record = Some(record);
                        // Job-private channel only; never a log or artifact.
                        json!({"key":key,"owner":owner,"schema":schema})
                    }
                    "open" | "owner" => {
                        if held_record.is_some() {
                            return Err("record already held".into());
                        }
                        let key: RecordKey = serde_json::from_value(request["key"].clone())?;
                        held_record = Some(if operation == "owner" {
                            factory
                                .owner(
                                    key,
                                    serde_json::from_value(request["schema"].clone())?,
                                    serde_json::from_value(request["owner"].clone())?,
                                )
                                .await?
                        } else {
                            factory.open(key, None).await?
                        });
                        json!(true)
                    }
                    "set" => {
                        let record = held_record.as_ref().ok_or("record unavailable")?;
                        let payload: Vec<u8> = serde_json::from_value(request["payload"].clone())?;
                        let sequence: u32 = serde_json::from_value(request["sequence"].clone())?;
                        match record.republish(0, sequence, &payload).await? {
                            cvln::Publication::Queued => json!("queued"),
                            cvln::Publication::Replicated => json!("replicated"),
                            cvln::Publication::Conflict(_) => json!("conflict"),
                        }
                    }
                    "flush" => json!(
                        held_record
                            .as_ref()
                            .ok_or("record unavailable")?
                            .flush()
                            .await?
                    ),
                    "get" => {
                        match held_record
                            .as_ref()
                            .ok_or("record unavailable")?
                            .get(0, true)
                            .await?
                        {
                            Some(value) => json!({"data":value.data(),"seq":value.seq()}),
                            None => Value::Null,
                        }
                    }
                    "watch" => json!(
                        held_record
                            .as_ref()
                            .ok_or("record unavailable")?
                            .watch()
                            .await?
                    ),
                    "cancel_watch" => json!(
                        held_record
                            .as_ref()
                            .ok_or("record unavailable")?
                            .cancel_watch()
                            .await?
                    ),
                    "changed" => {
                        let record = held_record.as_ref().ok_or("record unavailable")?;
                        tokio::time::timeout(Duration::from_secs(180), async {
                            loop {
                                let changes = record.changes();
                                if changes.lost || !changes.ranges.is_empty() {
                                    break json!({"ranges":changes.ranges,"lost":changes.lost});
                                }
                                tokio::time::sleep(Duration::from_millis(25)).await;
                            }
                        })
                        .await?
                    }
                    "background" => {
                        node.lifecycle(VeilidAppLifecycleState::Background)?;
                        json!(true)
                    }
                    "foreground" => {
                        node.lifecycle(VeilidAppLifecycleState::Active)?;
                        json!(true)
                    }
                    _ => return Err("unknown operation".into()),
                })
            }
            .await;
            let response = match result {
                Ok(value) => json!({"ok":value}),
                Err(_) => json!({"error":true}), // Never serialize upstream diagnostics.
            };
            output
                .write_all(serde_json::to_string(&response)?.as_bytes())
                .await?;
            output.write_all(b"\n").await?;
            output.flush().await?;
        }
        if let Some(record) = held_record {
            record.close().await?;
        }
        drop(listeners);
        node.shutdown().await;
        Ok(())
    }
}
#[cfg(not(target_arch = "wasm32"))]
#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    native::run().await
}
#[cfg(target_arch = "wasm32")]
fn main() {}
