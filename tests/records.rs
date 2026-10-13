//! Actual-core whole-record custody, semantic republication and lifecycle tests.
#![cfg(not(target_arch = "wasm32"))]
use cvln::{Error, Limits, Node, Publication, RecordInitializer, core::*};
use std::{num::NonZeroUsize, time::Duration};

async fn start(directory: &std::path::Path) -> Node {
    let mut config = VeilidConfig::new(
        "record_test",
        "transport",
        "org",
        Some(directory.to_str().unwrap()),
        None,
    );
    config.protected_store.always_use_insecure_storage = true;
    config.network.routing_table.bootstrap.clear();
    config.network.routing_table.bootstrap_keys.clear();
    Node::start(
        config,
        Limits {
            queued_messages: NonZeroUsize::new(8).unwrap(),
            listeners: NonZeroUsize::new(2).unwrap(),
            deadline: Duration::from_millis(100),
        },
    )
    .await
    .unwrap()
}

#[tokio::test]
async fn same_runtime_owner_republication_preserves_original_semantics() {
    let original = tempfile::tempdir().unwrap();
    let replacement = tempfile::tempdir().unwrap();
    let node = start(original.path()).await;
    assert!(matches!(
        node.record_backend(NonZeroUsize::new(usize::MAX).unwrap()),
        Err(Error::Invalid)
    ));
    let records = node.record_backend(NonZeroUsize::new(1).unwrap()).unwrap();
    assert!(node.record_backend(NonZeroUsize::new(1).unwrap()).is_ok());
    assert!(matches!(
        node.record_backend(NonZeroUsize::new(2).unwrap()),
        Err(Error::Invalid)
    ));
    let schema = DHTSchema::dflt(1).unwrap();
    let owner = Crypto::generate_keypair(CRYPTO_KIND_VLD0).unwrap();
    let read_secret = BareSharedSecret::new(&[42; 32]); // Public fixture material.
    let record = records
        .initialize(RecordInitializer::owner(
            schema.clone(),
            owner.clone(),
            SharedSecret::new(CRYPTO_KIND_VLD0, read_secret.clone()),
        ))
        .await
        .unwrap();
    // The fixture retains its own capability; the record port reveals no secret.
    let key = RecordKey::from_opaque(record.key(), Some(read_secret));
    assert!(record.key() == key.opaque());
    assert!(record.schema() == &schema);
    assert!(record.owner() == owner.key());
    assert!(record.writer() == Some(owner.key()));
    assert!(matches!(
        records.open(key.clone(), None).await,
        Err(Error::Limit)
    ));
    assert!(matches!(
        record.republish(0, 7, b"original").await.unwrap(),
        Publication::Queued
    ));
    assert!(matches!(
        record.republish(0, 7, b"conflict").await.unwrap(),
        Publication::Conflict(_)
    ));
    assert!(matches!(
        record.republish(0, 6, b"older").await.unwrap(),
        Publication::Conflict(_)
    ));
    assert!(!record.flush().await.unwrap());
    assert!(!record.cancel_watch().await.unwrap());
    assert!(record.watch().await.unwrap());
    assert!(!record.cancel_watch().await.unwrap());
    assert!(record.changes().ranges.is_empty());
    record.close().await.unwrap();
    node.shutdown().await;

    // Empty device store, same owner/schema/FULL read key, no second native stack.
    let node = start(replacement.path()).await;
    let records = node.record_backend(NonZeroUsize::new(1).unwrap()).unwrap();
    assert!(matches!(
        records.open(key.clone(), None).await,
        Err(Error::Unavailable)
    ));
    // Failed opens keep their lease until actual asynchronous close completes.
    let record = tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            match records
                .initialize(RecordInitializer::owner(
                    schema.clone(),
                    owner.clone(),
                    key.encryption_key().unwrap(),
                ))
                .await
            {
                Ok(record) => break record,
                Err(Error::Limit | Error::Invalid) => {
                    tokio::time::sleep(Duration::from_millis(10)).await
                }
                Err(error) => panic!("owner opening failed: {error}"),
            }
        }
    })
    .await
    .unwrap();
    assert!(matches!(
        record.get(0, false).await,
        Err(Error::Unavailable)
    ));
    assert!(matches!(
        record.republish(0, 7, b"original").await.unwrap(),
        Publication::Queued
    ));
    let value = record.get(0, false).await.unwrap().unwrap();
    assert_eq!(value.data(), b"original");
    assert_eq!(u32::from(value.seq()), 7);
    assert!(value.writer() == owner.key());
    assert!(matches!(
        record.republish(0, u32::MAX, b"bad").await,
        Err(Error::Invalid)
    ));
    assert!(matches!(
        record.republish(0, 8, &vec![0; 32769]).await,
        Err(Error::Invalid)
    ));
    assert!(record.republish(1, 0, b"outside schema").await.is_err());
    assert!(matches!(
        record.republish(0, 8, b"newer").await.unwrap(),
        Publication::Queued
    ));
    record.close().await.unwrap();
    let reader = records
        .initialize(RecordInitializer::reader(key.clone()))
        .await
        .unwrap();
    assert!(reader.writer().is_none());
    assert!(matches!(
        reader.republish(0, 9, b"refused").await,
        Err(Error::Unsupported)
    ));
    assert_eq!(
        reader.get(0, false).await.unwrap().unwrap().data(),
        b"newer"
    );
    reader.close().await.unwrap();
    assert!(matches!(
        records
            .owner(key.clone(), DHTSchema::dflt(2).unwrap(), owner.clone())
            .await,
        Err(Error::Invalid)
    ));
    let record = records.owner(key, schema, owner).await.unwrap();
    // Even cancellation during a real attachment attempt permanently ends local
    // staging. Offline transaction failure must not fall back to check-then-set.
    let attempted = tokio::time::timeout(Duration::from_millis(1), node.attach()).await;
    assert!(!matches!(attempted, Ok(Ok(()))));
    assert!(record.republish(0, 8, b"newer").await.is_err());
    assert!(record.republish(0, 9, b"must not queue").await.is_err());
    let retained = record.get(0, false).await.unwrap().unwrap();
    assert_eq!(u32::from(retained.seq()), 8);
    assert_eq!(retained.data(), b"newer");
    node.shutdown().await;
    assert!(record.changes().lost);
    assert!(matches!(record.get(0, false).await, Err(Error::Closed)));
    drop(record);
}
