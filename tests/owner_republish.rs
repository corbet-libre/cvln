//! Public-API reproduction of owner republication, sequence and nonce behavior.
//! Diagnostic reads inspect throwaway test values only; no table mutation or fork.
#![cfg(not(target_arch = "wasm32"))]
use cvln::core::*;
use std::{sync::Arc, time::Duration};

async fn start(path: &std::path::Path) -> VeilidAPI {
    let mut config = VeilidConfig::new(
        "republish_test",
        "transport",
        "org",
        Some(path.to_str().unwrap()),
        None,
    );
    config.protected_store.always_use_insecure_storage = true;
    config.network.routing_table.bootstrap.clear();
    config.network.routing_table.bootstrap_keys.clear();
    api_startup(Arc::new(|_| {}), config).await.unwrap()
}

async fn publish(context: &RoutingContext, key: &RecordKey, data: &[u8], minimum: u32) {
    let result = context
        .set_dht_value(
            key.clone(),
            0,
            data.to_vec(),
            Some(SetDHTValueOptions {
                min_seqnum: Some(minimum.into()),
                ..Default::default()
            }),
        )
        .await
        .unwrap();
    assert!(result.is_none());
}

fn nonce(diagnostic: &str) -> &str {
    diagnostic
        .split("nonce: Some(")
        .nth(1)
        .expect("encrypted value diagnostics require upstream debug-api in test builds")
        .split(')')
        .next()
        .unwrap()
        .trim()
}

fn signature(diagnostic: &str) -> &str {
    diagnostic
        .lines()
        .find(|line| line.trim_start().starts_with("signature:"))
        .expect("upstream diagnostic must expose the stored signature")
}

#[tokio::test]
async fn own_keys_and_explicit_sequence_do_not_preserve_encrypted_bytes() {
    let original_store = tempfile::tempdir().unwrap();
    let fresh_store = tempfile::tempdir().unwrap();
    let api = start(original_store.path()).await;
    let context = api.routing_context().unwrap();
    let schema = DHTSchema::dflt(1).unwrap();
    let descriptor = context
        .create_dht_record(CRYPTO_KIND_VLD0, schema.clone(), None)
        .await
        .unwrap();
    let key = descriptor.key();
    let owner = descriptor.owner_keypair().unwrap();
    publish(&context, &key, b"value", 7).await;
    let value = context
        .get_dht_value(key.clone(), 0, false)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(u32::from(value.seq()), 7);
    assert_eq!(value.data(), b"value");
    let first = api.debug(format!("record info {key} 0")).await.unwrap();
    assert!(!nonce(&first).is_empty());
    assert!(!signature(&first).is_empty());
    // Ok(None) means local queued custody while unattached, not network durability.
    assert!(
        !context
            .flush_dht_record(key.clone(), Some(Duration::from_millis(5)))
            .await
            .unwrap()
    );
    api.shutdown().await;

    // A second empty real core receives only this record owner's own keys/schema.
    let api = start(fresh_store.path()).await;
    let context = api.routing_context().unwrap();
    let recreated = context
        .create_dht_record(CRYPTO_KIND_VLD0, schema, Some(owner))
        .await
        .unwrap();
    assert!(recreated.key().opaque() == key.opaque());
    assert!(recreated.key().encryption_key() != key.encryption_key());
    // Supplying the ORIGINAL complete read key avoids the newly generated secret;
    // the public set API still generates a fresh nonce before deterministic signing.
    publish(&context, &key, b"value", 7).await;
    let republished = context
        .get_dht_value(key.clone(), 0, false)
        .await
        .unwrap()
        .unwrap();
    assert!(republished == value);
    let second = api.debug(format!("record info {key} 0")).await.unwrap();
    assert!(nonce(&first) != nonce(&second));
    assert!(signature(&first) != signature(&second));
    assert!(first != second);

    // min_seqnum is a floor, not an exact sequence override: a changed value wins
    // a new number even when the caller supplies the old minimum.
    publish(&context, &key, b"changed", 7).await;
    assert_eq!(
        u32::from(
            context
                .get_dht_value(key.clone(), 0, false)
                .await
                .unwrap()
                .unwrap()
                .seq()
        ),
        8
    );
    publish(&context, &key, b"value", 7).await;
    assert_eq!(
        u32::from(
            context
                .get_dht_value(key.clone(), 0, false)
                .await
                .unwrap()
                .unwrap()
                .seq()
        ),
        9
    );
    api.shutdown().await;
}
