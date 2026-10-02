//! Whole-record operations on the existing native core. Core owns authentication,
//! encryption, persistence, fanout and watch reconciliation.
use crate::{Error, Update, core::*};
use parking_lot::Mutex;
use std::{collections::HashSet, num::NonZeroUsize, sync::Arc, time::Duration};
use tokio::sync::{OwnedSemaphorePermit, RwLock, Semaphore, broadcast};

struct Shared {
    context: RoutingContext,
    updates: broadcast::Sender<Update>,
    slots: Arc<Semaphore>,
    opened: Mutex<HashSet<OpaqueRecordKey>>,
    deadline: Duration,
    runtime: tokio::runtime::Handle,
    startup: Arc<RwLock<bool>>,
}

/// Bounded record capability factory sharing the node's sole core instance.
#[derive(Clone)]
pub struct Records(Arc<Shared>);

/// Opaque one-use native initialization capability. Construct only inside the
/// scoped key owner. No key getter, cloning or serialization is provided.
/// This carries record-purpose material, never a root, PRF or wrapping key.
pub struct RecordInitializer(Initialization);
enum Initialization {
    Open {
        key: RecordKey,
        writer: Option<KeyPair>,
    },
    Owner {
        schema: DHTSchema,
        owner: KeyPair,
        read_secret: SharedSecret,
    },
}
impl RecordInitializer {
    /// Transfer one original full read capability into the native engine.
    pub fn reader(key: RecordKey) -> Self {
        Self(Initialization::Open { key, writer: None })
    }
    /// Transfer one original full key and scoped writer into the native engine.
    pub fn writer(key: RecordKey, writer: KeyPair) -> Self {
        Self(Initialization::Open {
            key,
            writer: Some(writer),
        })
    }
    /// Transfer purpose-derived owner/read material. Core derives the canonical
    /// record key from this owner and schema, retaining the original read secret.
    pub fn owner(schema: DHTSchema, owner: KeyPair, read_secret: SharedSecret) -> Self {
        Self(Initialization::Owner {
            schema,
            owner,
            read_secret,
        })
    }
}

/// One opened record. The full read key remains inside this capability.
/// Dropping it schedules upstream close and retains its slot until close finishes.
pub struct Record {
    lease: Option<Lease>,
    schema: DHTSchema,
    owner: PublicKey,
    writer: Option<PublicKey>,
    operations: Arc<tokio::sync::Mutex<()>>,
    updates: Mutex<broadcast::Receiver<Update>>,
}

struct Lease {
    shared: Arc<Shared>,
    key: RecordKey,
    permit: Option<OwnedSemaphorePermit>,
    operations: Arc<tokio::sync::Mutex<()>>,
}
impl Drop for Lease {
    fn drop(&mut self) {
        if let Some(permit) = self.permit.take() {
            let shared = self.shared.clone();
            let key = self.key.clone();
            let operations = self.operations.clone();
            self.shared.runtime.spawn(async move {
                let _operation = operations.lock_owned().await;
                let _ = shared.context.close_dht_record(key.clone()).await;
                shared.opened.lock().remove(&key.opaque());
                drop(permit);
            });
        }
    }
}

/// Result of an owner write. Local queuing is distinct from native network flush.
pub enum Publication {
    /// Core retained the write locally; replication has not been confirmed.
    Queued,
    /// Core confirmed its normal record flush, not an application delivery receipt.
    Replicated,
    /// Core already holds a newer or equal-sequence conflicting value.
    Conflict(ValueData),
}

/// An upstream hint. Refresh the indicated subkeys; it is not a value or an ACK.
pub struct RecordChange {
    /// Changed inclusive subkey ranges.
    pub ranges: Vec<(u32, u32)>,
    /// The watch ended or the subscriber missed updates and must refresh.
    pub lost: bool,
}

impl Records {
    pub(crate) fn new(
        context: RoutingContext,
        updates: broadcast::Sender<Update>,
        maximum: NonZeroUsize,
        deadline: Duration,
        startup: Arc<RwLock<bool>>,
    ) -> Result<Self, Error> {
        if maximum.get() > Semaphore::MAX_PERMITS {
            return Err(Error::Invalid);
        }
        Ok(Self(Arc::new(Shared {
            context,
            updates,
            slots: Arc::new(Semaphore::new(maximum.get())),
            opened: Mutex::default(),
            deadline,
            runtime: tokio::runtime::Handle::current(),
            startup,
        })))
    }

    /// Consume a key-owner initializer into the existing maintained native core.
    pub async fn initialize(&self, initializer: RecordInitializer) -> Result<Record, Error> {
        match initializer.0 {
            Initialization::Open { key, writer } => self.open(key, writer).await,
            Initialization::Owner {
                schema,
                owner,
                read_secret,
            } => {
                let key = self
                    .0
                    .context
                    .api()
                    .get_dht_record_key(schema.clone(), owner.key(), Some(read_secret))
                    .await
                    .map_err(Error::from)?;
                self.owner(key, schema, owner).await
            }
        }
    }

    /// Open an existing record with its original full read capability and optional
    /// scoped writer. No missing network answer is treated as an empty record.
    pub async fn open(&self, key: RecordKey, writer: Option<KeyPair>) -> Result<Record, Error> {
        self.open_inner(key, writer, None).await
    }

    /// Re-establish an owner's known descriptor using the original full read key.
    /// The supplied keypair must own this exact schema/locator. Existing values are
    /// kept; only the owner may create local custody when a remote open is unavailable.
    pub async fn owner(
        &self,
        key: RecordKey,
        schema: DHTSchema,
        owner: KeyPair,
    ) -> Result<Record, Error> {
        let expected = self
            .0
            .context
            .api()
            .get_dht_record_key(schema.clone(), owner.key(), key.encryption_key())
            .await
            .map_err(Error::from)?;
        if expected != key || key.encryption_key().is_none() {
            return Err(Error::Invalid);
        }
        self.open_inner(key, Some(owner), Some(schema)).await
    }

    async fn open_inner(
        &self,
        key: RecordKey,
        writer: Option<KeyPair>,
        owner_schema: Option<DHTSchema>,
    ) -> Result<Record, Error> {
        let shared = self.0.clone();
        let deadline = shared.deadline;
        // Cancellation cannot abandon an upstream open or release its reservation
        // while a detached operation is still changing that record's writer.
        tokio::time::timeout(
            deadline,
            tokio::spawn(async move {
                let permit = shared
                    .slots
                    .clone()
                    .try_acquire_owned()
                    .map_err(|_| Error::Limit)?;
                if !shared.opened.lock().insert(key.opaque()) {
                    return Err(Error::Invalid);
                }
                let operations = Arc::new(tokio::sync::Mutex::new(()));
                let lease = Lease {
                    operations: operations.clone(),
                    shared: shared.clone(),
                    key: key.clone(),
                    permit: Some(permit),
                };
                let opened = shared
                    .context
                    .open_dht_record(key.clone(), writer.clone(), None)
                    .await;
                let descriptor = match opened {
                    Ok(descriptor) => descriptor,
                    Err(VeilidAPIError::TryAgain { .. } | VeilidAPIError::KeyNotFound { .. })
                        if owner_schema.is_some() =>
                    {
                        let schema = owner_schema.as_ref().unwrap().clone();
                        let created = shared
                            .context
                            .create_dht_record(key.kind(), schema, writer.clone())
                            .await?;
                        if created.key().opaque() != key.opaque() {
                            return Err(Error::Invalid);
                        }
                        // Create selects an ephemeral read secret. Replace the open
                        // context with the ORIGINAL key before reading or writing data.
                        shared
                            .context
                            .open_dht_record(key.clone(), writer.clone(), None)
                            .await?
                    }
                    Err(error) => return Err(error.into()),
                };
                if let Some(schema) = owner_schema
                    && (descriptor.schema() != schema
                        || Some(descriptor.owner()) != writer.as_ref().map(KeyPair::key))
                {
                    return Err(Error::Invalid);
                }
                Ok(Record {
                    schema: descriptor.schema(),
                    owner: descriptor.owner(),
                    writer: writer.as_ref().map(KeyPair::key),
                    operations,
                    updates: Mutex::new(shared.updates.subscribe()),
                    lease: Some(lease),
                })
            }),
        )
        .await
        .map_err(|_| Error::Timeout)?
        .map_err(|_| Error::Unavailable)?
    }
}

impl Record {
    fn lease(&self) -> &Lease {
        self.lease
            .as_ref()
            .expect("record lease held until consuming close")
    }
    /// Public locator only; never the read secret.
    pub fn key(&self) -> OpaqueRecordKey {
        self.lease().key.opaque()
    }
    /// The core-authenticated schema.
    pub fn schema(&self) -> &DHTSchema {
        &self.schema
    }
    /// The core-authenticated record owner.
    pub fn owner(&self) -> PublicKey {
        self.owner.clone()
    }
    /// The public writer authorized by the supplied scoped capability, if any.
    pub fn writer(&self) -> Option<PublicKey> {
        self.writer.clone()
    }

    /// Read core-authenticated decrypted data. Offline absence remains unavailable.
    pub async fn get(&self, subkey: u32, refresh: bool) -> Result<Option<ValueData>, Error> {
        let lease = self.lease();
        super::native::bounded(
            lease.shared.deadline,
            lease
                .shared
                .context
                .get_dht_value(lease.key.clone(), subkey, refresh),
        )
        .await
    }

    /// Republish this writer's own plaintext at its prior sequence. Fresh encryption
    /// is upstream's job. Before first attach, staging is serialized with attach.
    /// After any attach attempt, only the original atomic online transaction is used.
    /// A conflicting value is returned before commit, without overwriting.
    /// Callers must reconcile uncertain failures; this method never retries a write.
    pub async fn republish(
        &self,
        subkey: u32,
        sequence: u32,
        data: &[u8],
    ) -> Result<Publication, Error> {
        if data.len() > ValueData::MAX_LEN || sequence == u32::MAX {
            return Err(Error::Invalid);
        }
        let writer = self.writer.clone().ok_or(Error::Unsupported)?;
        let lease = self.lease();
        let shared = lease.shared.clone();
        let key = lease.key.clone();
        let operations = self.operations.clone();
        let data = data.to_vec();
        let deadline = shared.deadline;
        // Cancellation drops only the waiting handle. Actual mutation keeps its
        // record/startup leases, preventing attach or close from racing past it.
        let task = shared.runtime.clone().spawn(async move {
            let _operation = tokio::time::timeout(deadline, operations.lock_owned())
                .await
                .map_err(|_| Error::Timeout)?;
            let startup = tokio::time::timeout(deadline, shared.startup.clone().read_owned())
                .await
                .map_err(|_| Error::Timeout)?;
            if !*startup {
                return stage_before_attach(&shared, key, subkey, sequence, data, writer).await;
            }
            drop(startup);
            transact_republication(&shared, key, subkey, sequence, data, writer).await
        });
        tokio::time::timeout(deadline, task)
            .await
            .map_err(|_| Error::Timeout)?
            .map_err(|_| Error::Closed)?
    }

    /// Delegate queue reconciliation to native core; no second offline queue.
    pub async fn flush(&self) -> Result<bool, Error> {
        let lease = self.lease();
        lease
            .shared
            .context
            .flush_dht_record(lease.key.clone(), Some(lease.shared.deadline))
            .await
            .map_err(Into::into)
    }

    /// Ask core to reconcile one full-record watch. True is desired active state,
    /// not a promise that a remote node has already accepted the watch.
    pub async fn watch(&self) -> Result<bool, Error> {
        let lease = self.lease();
        lease
            .shared
            .context
            .watch_dht_values(lease.key.clone(), None, None, None)
            .await
            .map_err(Into::into)
    }
    /// Cancel the full-record watch through core.
    pub async fn cancel_watch(&self) -> Result<bool, Error> {
        let lease = self.lease();
        lease
            .shared
            .context
            .cancel_dht_watch(lease.key.clone(), None)
            .await
            .map_err(Into::into)
    }
    /// Take currently buffered hints. Gaps and shutdown require a full refresh.
    pub fn changes(&self) -> RecordChange {
        let mut receiver = self.updates.lock();
        let mut ranges = ValueSubkeyRangeSet::new();
        let mut lost = false;
        // Bound work to the call-time backlog even if core keeps publishing.
        // A lagged receiver exits immediately; check once when empty for closure.
        for _ in 0..receiver.len().max(1) {
            match receiver.try_recv() {
                Ok(Update::ValueChange(change)) if change.key == self.key() => {
                    lost |= change.subkeys.is_empty() || change.count == 0;
                    ranges = ranges.union(&change.subkeys);
                }
                Ok(Update::Shutdown)
                | Err(
                    broadcast::error::TryRecvError::Closed
                    | broadcast::error::TryRecvError::Lagged(_),
                ) => {
                    lost = true;
                    break;
                }
                Ok(_) => {}
                Err(broadcast::error::TryRecvError::Empty) => break,
            }
        }
        RecordChange {
            ranges: ranges
                .ranges()
                .map(|range| (*range.start(), *range.end()))
                .collect(),
            lost,
        }
    }

    /// Close this record and release its capability only after upstream closes it.
    pub async fn close(mut self) -> Result<(), Error> {
        let mut lease = self.lease.take().unwrap();
        let runtime = lease.shared.runtime.clone();
        runtime
            .spawn(async move {
                let _operation = lease.operations.clone().lock_owned().await;
                let result = lease
                    .shared
                    .context
                    .close_dht_record(lease.key.clone())
                    .await;
                lease.shared.opened.lock().remove(&lease.key.opaque());
                drop(lease.permit.take());
                result.map_err(Error::from)
            })
            .await
            .map_err(|_| Error::Unavailable)?
    }
}

fn conflict(current: &ValueData, sequence: u32, data: &[u8], writer: &PublicKey) -> bool {
    u32::from(current.seq()) != sequence || current.data() != data || current.ref_writer() != writer
}

// This path is possible only before the sole core has EVER begun attachment.
// Its read gate prevents Node::attach from starting until the actual set finishes.
async fn stage_before_attach(
    shared: &Shared,
    key: RecordKey,
    subkey: u32,
    sequence: u32,
    data: Vec<u8>,
    writer: PublicKey,
) -> Result<Publication, Error> {
    let current = tokio::time::timeout(
        shared.deadline,
        shared.context.get_dht_value(key.clone(), subkey, false),
    )
    .await
    .map_err(|_| Error::Timeout)?;
    match current {
        Ok(Some(current)) if u32::from(current.seq()) >= sequence => {
            return Ok(if conflict(&current, sequence, &data, &writer) {
                Publication::Conflict(current)
            } else {
                Publication::Queued
            });
        }
        Ok(_) | Err(VeilidAPIError::TryAgain { .. }) => {}
        Err(error) => return Err(error.into()),
    }
    let options = Some(SetDHTValueOptions {
        min_seqnum: Some(sequence.into()),
        ..Default::default()
    });
    if let Some(current) = super::native::bounded(
        shared.deadline,
        shared
            .context
            .set_dht_value(key.clone(), subkey, data.clone(), options),
    )
    .await?
    {
        return Ok(Publication::Conflict(current));
    }
    let current = super::native::bounded(
        shared.deadline,
        shared.context.get_dht_value(key, subkey, false),
    )
    .await?
    .ok_or(Error::Unavailable)?;
    if conflict(&current, sequence, &data, &writer) {
        return Err(Error::Unavailable);
    }
    Ok(Publication::Queued)
}

async fn transact_republication(
    shared: &Shared,
    key: RecordKey,
    subkey: u32,
    sequence: u32,
    data: Vec<u8>,
    writer: PublicKey,
) -> Result<Publication, Error> {
    let transaction = super::native::bounded(
        shared.deadline,
        shared
            .context
            .api()
            .transact_dht_records(vec![key.clone()], None),
    )
    .await?;
    // A mismatched value discovered at any point before commit is rolled back.
    // The maintained transaction uses its begin/current snapshot for sequence assignment.
    let prepared = async {
        if let Some(current) =
            super::native::bounded(shared.deadline, transaction.get(key.clone(), subkey)).await?
            && u32::from(current.seq()) >= sequence
        {
            return Ok(Some(if conflict(&current, sequence, &data, &writer) {
                Publication::Conflict(current)
            } else {
                Publication::Replicated
            }));
        }
        let options = Some(DHTTransactionSetValueOptions {
            min_seqnum: Some(sequence.into()),
            ..Default::default()
        });
        if let Some(current) = super::native::bounded(
            shared.deadline,
            transaction.set(key.clone(), subkey, data.clone(), options),
        )
        .await?
        {
            return Ok(Some(Publication::Conflict(current)));
        }
        let current = super::native::bounded(shared.deadline, transaction.get(key, subkey))
            .await?
            .ok_or(Error::Unavailable)?;
        if conflict(&current, sequence, &data, &writer) {
            return Ok(Some(Publication::Conflict(current)));
        }
        Ok::<_, Error>(None)
    }
    .await;
    match prepared {
        Ok(None) => {
            // Commit consumes core's transaction handle. Let the detached operation
            // finish even after the caller deadline; dropping commit mid-flight
            // would lose its cleanup handle and could race a later record close.
            transaction.commit().await.map_err(Error::from)?;
            Ok(Publication::Replicated)
        }
        Ok(Some(outcome)) => {
            transaction.rollback().await.map_err(Error::from)?;
            Ok(outcome)
        }
        Err(error) => {
            let _ = transaction.rollback().await;
            Err(error)
        }
    }
}
