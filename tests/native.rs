//! Real local core lifecycle, durable native records and fail-closed capabilities.
#![cfg(not(target_arch = "wasm32"))]
use cvln::{Error, Limits, Node, core::*};
use std::{num::NonZeroUsize, time::Duration};

fn limits() -> Limits {
    Limits {
        queued_messages: NonZeroUsize::new(2).unwrap(),
        listeners: NonZeroUsize::new(2).unwrap(),
        deadline: Duration::from_millis(50),
    }
}
fn config(path: &str) -> VeilidConfig {
    let mut c = VeilidConfig::new("native_test", "transport", "org", Some(path), None);
    c.protected_store.always_use_insecure_storage = true; // Ephemeral test data only.
    c.network.routing_table.bootstrap.clear();
    c.network.routing_table.bootstrap_keys.clear();
    c
}

#[tokio::test]
async fn actual_core_local_lifecycle_storage_and_refusals() {
    assert_eq!(cvln::browser_https(), Err(Error::Unsupported));
    assert_eq!(cvln::signed_record_import(), Err(Error::Unsupported));
    assert!(Error::Unavailable.to_string().contains("Unavailable"));
    let dir = tempfile::tempdir().unwrap();
    let c = config(dir.path().to_str().unwrap());
    let mut bad_limits = limits();
    bad_limits.deadline = Duration::ZERO;
    assert!(matches!(
        Node::start(c.clone(), bad_limits).await,
        Err(Error::Invalid)
    ));
    for listeners in [true, false] {
        let mut too_large = limits();
        if listeners {
            too_large.listeners = NonZeroUsize::new(usize::MAX).unwrap();
        } else {
            too_large.queued_messages = NonZeroUsize::new(usize::MAX).unwrap();
        }
        assert!(matches!(
            Node::start(c.clone(), too_large).await,
            Err(Error::Invalid)
        ));
    }
    let mut invalid = c.clone();
    invalid.program_name.clear();
    assert!(Node::start(invalid, limits()).await.is_err());
    let node = Node::start(c.clone(), limits()).await.unwrap();
    assert!(matches!(
        Node::start(c.clone(), limits()).await,
        Err(Error::AlreadyStarted)
    ));
    assert!(!node.attachment().await.unwrap().state.is_attached());
    let mut updates = node.updates();
    let messages = node.messages().unwrap();
    assert_eq!(messages.max_payload(), 32768);
    for bad in [&[][..], &[0], &vec![1; 65537]] {
        assert!(matches!(
            messages.app_message(bad, b"data").await,
            Err(Error::Invalid | Error::Unavailable)
        ));
        assert!(messages.app_call(bad, b"data").await.is_err());
    }
    assert_eq!(
        messages.app_message(&[], &vec![0; 32769]).await,
        Err(Error::Limit)
    );
    assert_eq!(
        messages.app_call(&[], &vec![0; 32769]).await,
        Err(Error::Limit)
    );
    assert!(messages.listen().await.is_err());
    node.lifecycle(VeilidAppLifecycleState::Background).unwrap();
    node.lifecycle(VeilidAppLifecycleState::Active).unwrap();
    let records = node.records().unwrap();
    assert!(matches!(records.safety(), SafetySelection::Safe(_)));
    let record = records
        .create_dht_record(CRYPTO_KIND_VLD0, DHTSchema::dflt(1).unwrap(), None)
        .await
        .unwrap();
    let key = record.key();
    assert!(
        records
            .set_dht_value(key.clone(), 0, b"opaque padded test bytes".to_vec(), None)
            .await
            .unwrap()
            .is_none()
    );
    let value = records
        .get_dht_value(key.clone(), 0, false)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(value.data(), b"opaque padded test bytes");
    assert!(
        !records
            .flush_dht_record(key.clone(), Some(Duration::from_millis(5)))
            .await
            .unwrap()
    );
    records.close_dht_record(key.clone()).await.unwrap();
    node.shutdown().await;
    assert!(records.get_dht_value(key.clone(), 0, false).await.is_err());
    // Shutdown is a real core event; no fabricated update source.
    let mut shutdown = false;
    while let Ok(update) = updates.try_recv() {
        shutdown |= matches!(update, cvln::Update::Shutdown);
    }
    assert!(shutdown);
    let reopened = Node::start(c.clone(), limits()).await.unwrap();
    let records = reopened.records().unwrap();
    let _ = records
        .open_dht_record(key.clone(), None, None)
        .await
        .unwrap();
    assert_eq!(
        records
            .get_dht_value(key.clone(), 0, false)
            .await
            .unwrap()
            .unwrap(),
        value
    );
    records.close_dht_record(key).await.unwrap();
    // Drop must also release the actual upstream runtime before starting again.
    drop(reopened);
    let next = tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            match Node::start(c.clone(), limits()).await {
                Ok(node) => break node,
                Err(Error::AlreadyStarted) => tokio::time::sleep(Duration::from_millis(20)).await,
                Err(error) => panic!("unexpected restart refusal: {error}"),
            }
        }
    })
    .await
    .unwrap();
    next.shutdown().await;
}
