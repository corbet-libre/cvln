//! Real local core lifecycle, durable native records and fail-closed capabilities.
#![cfg(not(target_arch = "wasm32"))]
use cvln::{Error, Limits, Node, Publication, RecordInitializer, core::*};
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
    // A configuration that names bootstraps must start: core refuses one whose bootstrap
    // protocols this build cannot dial. Starting does not attach, so nothing is contacted.
    let named_dir = tempfile::tempdir().unwrap();
    for bootstrap in [
        None,
        Some("bootstrap.example.invalid"),
        Some("tcp://192.0.2.1:5150"),
    ] {
        let mut named = VeilidConfig::new(
            "native_test",
            "transport",
            "org",
            Some(named_dir.path().to_str().unwrap()),
            None,
        );
        named.protected_store.always_use_insecure_storage = true; // Ephemeral test data only.
        if let Some(address) = bootstrap {
            named.network.routing_table.bootstrap = vec![address.to_owned()];
        }
        let node = Node::start(named, limits()).await;
        assert!(node.is_ok(), "bootstrap {bootstrap:?}: {:?}", node.err());
        node.unwrap().shutdown().await;
    }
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
    let records = node.record_backend(NonZeroUsize::new(1).unwrap()).unwrap();
    let read_secret = BareSharedSecret::new(&[19; 32]); // Public fixture material.
    let record = records
        .initialize(RecordInitializer::owner(
            DHTSchema::dflt(1).unwrap(),
            Crypto::generate_keypair(CRYPTO_KIND_VLD0).unwrap(),
            SharedSecret::new(CRYPTO_KIND_VLD0, read_secret.clone()),
        ))
        .await
        .unwrap();
    let key = RecordKey::from_opaque(record.key(), Some(read_secret));
    assert!(matches!(
        record
            .republish(0, 0, b"opaque padded test bytes")
            .await
            .unwrap(),
        Publication::Queued
    ));
    let value = record.get(0, false).await.unwrap().unwrap();
    assert_eq!(value.data(), b"opaque padded test bytes");
    assert!(!record.flush().await.unwrap());
    record.close().await.unwrap();
    node.shutdown().await;
    assert!(
        records
            .initialize(RecordInitializer::reader(key.clone()))
            .await
            .is_err()
    );
    // Shutdown is a real core event; no fabricated update source.
    let mut shutdown = false;
    while let Ok(update) = updates.try_recv() {
        shutdown |= matches!(update, cvln::Update::Shutdown);
    }
    assert!(shutdown);
    let reopened = Node::start(c.clone(), limits()).await.unwrap();
    let records = reopened
        .record_backend(NonZeroUsize::new(1).unwrap())
        .unwrap();
    let record = records
        .initialize(RecordInitializer::reader(key))
        .await
        .unwrap();
    assert_eq!(record.get(0, false).await.unwrap().unwrap(), value);
    record.close().await.unwrap();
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
