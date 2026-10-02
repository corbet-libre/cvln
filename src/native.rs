use crate::{Error, MAX_PAYLOAD};
use parking_lot::Mutex;
use std::{
    collections::HashMap,
    num::NonZeroUsize,
    sync::{Arc, Weak},
    time::Duration,
};
use tokio::sync::{OwnedSemaphorePermit, RwLock, Semaphore, SemaphorePermit, broadcast};
use veilid_core::{
    OpaqueRecordKey, OperationId, RouteId, RoutingContext, Target, ValueSubkeyRangeSet, VeilidAPI,
    VeilidAppLifecycleState, VeilidConfig, VeilidStateAttachment, VeilidUpdate,
};

static STACK: Semaphore = Semaphore::const_new(1);

/// Caller-selected resource and operation bounds; no DHT policy is added here.
#[derive(Clone, Copy)]
pub struct Limits {
    /// Complete messages queued for each listener before it is closed.
    pub queued_messages: NonZeroUsize,
    /// Simultaneous independent private-route listeners on the node.
    pub listeners: NonZeroUsize,
    /// Maximum duration for attach, route allocation, sends and calls.
    pub deadline: Duration,
}

/// Updates relevant to node health or native record consumers.
/// A lagged subscription requires an upstream state/value refresh.
#[derive(Clone)]
pub enum Update {
    /// Upstream attachment state, without node identities or diagnostic logs.
    Attachment(VeilidStateAttachment),
    /// Opaque DHT watch hint, never a read capability, value or delivery receipt.
    ValueChange(RecordHint),
    /// Runtime shutdown.
    Shutdown,
}

/// Public refresh metadata only. Core's FULL RecordKey and optional decrypted
/// ValueData are removed before any broadcast subscriber can observe the event.
///
/// The opaque key has no read-secret accessor:
/// ```compile_fail
/// fn extract(hint: cvln::RecordHint) {
///     let _ = hint.key.encryption_key();
/// }
/// ```
/// No plaintext value is present on the public event:
/// ```compile_fail
/// fn extract(hint: cvln::RecordHint) {
///     let _ = hint.value;
/// }
/// ```
#[derive(Clone)]
pub struct RecordHint {
    /// Original public locator, without the record's secret read capability.
    pub key: OpaqueRecordKey,
    /// Original inclusive changed ranges. Empty means the watch was lost.
    pub subkeys: ValueSubkeyRangeSet,
    /// Remaining watch count; zero means the watch was lost.
    pub count: u32,
}

struct Subscription {
    send: flume::Sender<Packet>,
    closed: Arc<Mutex<Option<Error>>>,
}
enum Packet {
    Message(Vec<u8>),
    Call(Vec<u8>, OperationId),
}
struct Hub {
    listeners: Mutex<HashMap<RouteId, Subscription>>,
    listener_slots: Arc<Semaphore>,
    imported: Mutex<HashMap<Vec<u8>, Weak<Imported>>>,
    updates: broadcast::Sender<Update>,
}
impl Hub {
    fn close(&self, route: &RouteId, reason: Error) {
        if let Some(subscription) = self.listeners.lock().remove(route) {
            *subscription.closed.lock() = Some(reason);
        }
    }
    fn close_all(&self) {
        for (_, subscription) in self.listeners.lock().drain() {
            *subscription.closed.lock() = Some(Error::Closed);
        }
    }
    fn deliver(&self, route: Option<&RouteId>, packet: Packet) {
        // Only traffic received on a locally published private route is delivered.
        let Some(route) = route else { return };
        let mut listeners = self.listeners.lock();
        if let Some(subscription) = listeners.get(route)
            && subscription.send.try_send(packet).is_err()
        {
            *subscription.closed.lock() = Some(Error::Limit);
            listeners.remove(route);
        }
    }
    fn update(&self, update: VeilidUpdate) {
        match update {
            VeilidUpdate::AppMessage(message) => self.deliver(
                message.route_id(),
                Packet::Message(message.message().to_vec()),
            ),
            VeilidUpdate::AppCall(call) => self.deliver(
                call.route_id(),
                Packet::Call(call.message().to_vec(), call.id()),
            ),
            VeilidUpdate::RouteChange(change) => {
                for route in change.dead_routes {
                    self.close(&route, Error::Closed);
                }
            }
            VeilidUpdate::Attachment(state) => {
                let _ = self.updates.send(Update::Attachment(*state));
            }
            VeilidUpdate::ValueChange(change) => {
                let hint = RecordHint {
                    key: change.key.opaque(),
                    subkeys: change.subkeys,
                    count: change.count,
                };
                let _ = self.updates.send(Update::ValueChange(hint));
            }
            VeilidUpdate::Shutdown => {
                self.close_all();
                let _ = self.updates.send(Update::Shutdown);
            }
            // Core logs, peer addresses and configuration never cross this port.
            _ => {}
        }
    }
}

/// Sole runtime owner. Explicit shutdown is preferred; dropping schedules shutdown
/// on the creating Tokio runtime and retains the singleton permit until it finishes.
/// Raw core handles cannot bypass attachment or record writer serialization:
/// ```compile_fail
/// fn bypass(node: &cvln::Node) {
///     let _ = node.records();
/// }
/// ```
pub struct Node {
    api: Option<VeilidAPI>,
    permit: Option<SemaphorePermit<'static>>,
    hub: Arc<Hub>,
    limits: Limits,
    runtime: tokio::runtime::Handle,
    record_backend: Mutex<Option<(usize, crate::Records)>>,
    startup: Arc<RwLock<bool>>,
}
impl Node {
    /// Start core locally without attaching. Uses the supplied upstream storage,
    /// bootstrap and lifecycle configuration unchanged. No tracing subscriber is installed.
    pub async fn start(config: VeilidConfig, limits: Limits) -> Result<Self, Error> {
        if limits.deadline.is_zero()
            || limits.listeners.get() > Semaphore::MAX_PERMITS
            || limits.queued_messages.get() > Semaphore::MAX_PERMITS
        {
            return Err(Error::Invalid);
        }
        let permit = STACK.try_acquire().map_err(|_| Error::AlreadyStarted)?;
        let hub = Arc::new(Hub {
            listeners: Mutex::new(HashMap::new()),
            listener_slots: Arc::new(Semaphore::new(limits.listeners.get())),
            imported: Mutex::new(HashMap::new()),
            updates: broadcast::channel(limits.queued_messages.get()).0,
        });
        let callback_hub = hub.clone();
        // Finish startup even if the caller cancels. The returned Node's Drop
        // then shuts down core rather than abandoning an initialized stack.
        let runtime = tokio::runtime::Handle::current();
        tokio::spawn(async move {
            let api =
                veilid_core::api_startup(Arc::new(move |event| callback_hub.update(event)), config)
                    .await?;
            Ok(Self {
                api: Some(api),
                permit: Some(permit),
                hub,
                limits,
                runtime,
                record_backend: Mutex::new(None),
                startup: Arc::new(RwLock::new(false)),
            })
        })
        .await
        .map_err(|_| Error::Unavailable)?
    }

    fn api(&self) -> &VeilidAPI {
        self.api
            .as_ref()
            .expect("API held until consuming shutdown")
    }

    /// Attach and await core's PublicInternet-ready condition, with a deadline.
    pub async fn attach(&self) -> Result<(), Error> {
        // The flag never returns to false, including failed/cancelled attachment.
        // Startup writes retain a read lease until their actual operation finishes.
        let mut attached = tokio::time::timeout(self.limits.deadline, self.startup.write())
            .await
            .map_err(|_| Error::Timeout)?;
        *attached = true;
        drop(attached);
        self.api().attach().await?;
        let _ = self
            .api()
            .wait_for_attachment_condition(None, Some(self.limits.deadline))
            .await?;
        Ok(())
    }

    /// A message handle sharing this node; each listener allocates its own route.
    pub fn messages(&self) -> Result<Messages, Error> {
        Ok(Messages {
            context: self.api().routing_context()?.with_default_safety()?,
            hub: self.hub.clone(),
            limits: self.limits,
        })
    }

    // Internal routing context only: exporting it would bypass startup/writer gates.
    pub(crate) fn records(&self) -> Result<RoutingContext, Error> {
        Ok(self.api().routing_context()?.with_default_safety()?)
    }

    /// Obtain the bounded whole-record factory on this same runtime. The first
    /// caller fixes its resource bound; subsequent callers must use that bound.
    pub fn record_backend(&self, maximum: NonZeroUsize) -> Result<crate::Records, Error> {
        let mut current = self.record_backend.lock();
        if let Some((limit, backend)) = current.as_ref() {
            return if *limit == maximum.get() {
                Ok(backend.clone())
            } else {
                Err(Error::Invalid)
            };
        }
        let backend = crate::Records::new(
            self.records()?,
            self.hub.updates.clone(),
            maximum,
            self.limits.deadline,
            self.startup.clone(),
        )?;
        *current = Some((maximum.get(), backend.clone()));
        Ok(backend)
    }

    /// Subscribe before starting a watch. Lag is observable and requires refresh.
    pub fn updates(&self) -> broadcast::Receiver<Update> {
        self.hub.updates.subscribe()
    }

    /// Ask core for current attachment state after startup or an update gap.
    pub async fn attachment(&self) -> Result<VeilidStateAttachment, Error> {
        Ok(*self.api().get_state().await?.attachment)
    }

    /// Forward app background/foreground changes to core's lifecycle machinery.
    pub fn lifecycle(&self, state: VeilidAppLifecycleState) -> Result<(), Error> {
        Ok(self.api().report_app_lifecycle_state(state)?)
    }

    /// Close listeners and core, persist through upstream, then release ownership.
    pub async fn shutdown(mut self) {
        self.hub.close_all();
        let api = self
            .api
            .take()
            .expect("runtime owner consumes shutdown once");
        let permit = self.permit.take();
        // Cancellation of the waiter must not cancel core shutdown.
        let _ = self
            .runtime
            .spawn(async move {
                api.shutdown().await;
                drop(permit);
            })
            .await;
    }
}
impl Drop for Node {
    fn drop(&mut self) {
        self.hub.close_all();
        if let Some(api) = self.api.take() {
            let permit = self.permit.take();
            self.runtime.spawn(async move {
                api.shutdown().await;
                drop(permit);
            });
        }
    }
}

/// Cloneable complete-message port on the single native core.
#[derive(Clone)]
pub struct Messages {
    context: RoutingContext,
    hub: Arc<Hub>,
    limits: Limits,
}

pub(crate) async fn bounded<T>(
    deadline: Duration,
    future: impl std::future::Future<Output = veilid_core::VeilidAPIResult<T>>,
) -> Result<T, Error> {
    tokio::time::timeout(deadline, future)
        .await
        .map_err(|_| Error::Timeout)?
        .map_err(Into::into)
}
fn check_payload(payload: &[u8]) -> Result<(), Error> {
    if payload.len() > MAX_PAYLOAD {
        Err(Error::Limit)
    } else {
        Ok(())
    }
}
struct Imported {
    api: VeilidAPI,
    id: RouteId,
}
impl Drop for Imported {
    fn drop(&mut self) {
        let _ = self.api.release_private_route(self.id.clone());
    }
}
impl Messages {
    /// The native complete-message bound, also applied to replies.
    pub fn max_payload(&self) -> usize {
        MAX_PAYLOAD
    }

    fn import(&self, address: &[u8]) -> Result<Arc<Imported>, Error> {
        // A local allocation bound; the bytes themselves are upstream RouteBlob.
        if address.is_empty() || address.len() > 65_536 {
            return Err(Error::Invalid);
        }
        let mut imported = self.hub.imported.lock();
        imported.retain(|_, route| route.strong_count() != 0);
        if let Some(route) = imported.get(address).and_then(Weak::upgrade) {
            return Ok(route);
        }
        if imported.len() >= self.limits.listeners.get() {
            return Err(Error::Limit);
        }
        let api = self.context.api();
        let id = api.import_remote_private_route(address.to_vec())?;
        let route = Arc::new(Imported { api, id });
        imported.insert(address.to_vec(), Arc::downgrade(&route));
        Ok(route)
    }

    /// Send exactly once to an upstream private-route blob, over a safety route.
    /// Completion does not imply durable recipient delivery.
    pub async fn app_message(&self, address: &[u8], payload: &[u8]) -> Result<(), Error> {
        check_payload(payload)?;
        let route = self.import(address)?;
        bounded(
            self.limits.deadline,
            self.context
                .app_message(Target::RouteId(route.id.clone()), payload.to_vec()),
        )
        .await
    }

    /// Call exactly once. Timeout/cancellation is uncertain and must not be replayed.
    pub async fn app_call(&self, address: &[u8], payload: &[u8]) -> Result<Vec<u8>, Error> {
        check_payload(payload)?;
        let route = self.import(address)?;
        bounded(
            self.limits.deadline,
            self.context
                .app_call(Target::RouteId(route.id.clone()), payload.to_vec()),
        )
        .await
    }

    /// Allocate a private route. After loss, create a new listener and republish
    /// its address through the application's existing reachability owner.
    pub async fn listen(&self) -> Result<Listener, Error> {
        let messages = self.clone();
        // If allocation finishes after cancellation, dropping the detached task's
        // result releases the actual upstream route and listener registration.
        tokio::time::timeout(
            self.limits.deadline,
            tokio::spawn(async move { messages.allocate_listener().await }),
        )
        .await
        .map_err(|_| Error::Timeout)?
        .map_err(|_| Error::Unavailable)?
    }

    async fn allocate_listener(&self) -> Result<Listener, Error> {
        // Reserve before core allocation: cancelled callers cannot accumulate
        // an unbounded number of detached route-allocation tasks.
        let permit = self
            .hub
            .listener_slots
            .clone()
            .try_acquire_owned()
            .map_err(|_| Error::Limit)?;
        let api = self.context.api();
        let blob = api.new_private_route().await?;
        let (send, receive) = flume::bounded(self.limits.queued_messages.get());
        let listener = Listener {
            route: Imported {
                api,
                id: blob.route_id,
            },
            address: blob.blob,
            receive,
            closed: Arc::new(Mutex::new(None)),
            hub: self.hub.clone(),
            deadline: self.limits.deadline,
            _permit: permit,
        };
        {
            let mut listeners = self.hub.listeners.lock();
            listeners.insert(
                listener.route.id.clone(),
                Subscription {
                    send,
                    closed: listener.closed.clone(),
                },
            );
        }
        Ok(listener)
    }
}

/// A complete inbound message or one-use call; there is no implicit ACK.
pub enum Incoming {
    /// Opaque application bytes.
    Message(Vec<u8>),
    /// Opaque request with a reply bound to this listener's generation.
    Call {
        /// Request bytes.
        payload: Vec<u8>,
        /// One-use upstream response capability.
        reply: Reply,
    },
}
/// One private-route listener. Drop withdraws reachability and invalidates replies.
pub struct Listener {
    route: Imported,
    address: Vec<u8>,
    receive: flume::Receiver<Packet>,
    closed: Arc<Mutex<Option<Error>>>,
    hub: Arc<Hub>,
    deadline: Duration,
    _permit: OwnedSemaphorePermit,
}
impl Listener {
    /// Original upstream route bytes; independent of other listeners/communities.
    pub fn address(&self) -> &[u8] {
        &self.address
    }

    /// Receive one complete message; route loss or overflow is terminal.
    pub async fn next(&mut self) -> Result<Incoming, Error> {
        let received = self.receive.recv_async().await;
        if let Some(reason) = *self.closed.lock() {
            return Err(reason);
        }
        match received.map_err(|_| Error::Closed)? {
            Packet::Message(payload) => Ok(Incoming::Message(payload)),
            Packet::Call(payload, id) => Ok(Incoming::Call {
                payload,
                reply: Reply {
                    api: self.route.api.clone(),
                    id,
                    closed: self.closed.clone(),
                    deadline: self.deadline,
                },
            }),
        }
    }
}
impl Drop for Listener {
    fn drop(&mut self) {
        *self.closed.lock() = Some(Error::Closed);
        self.hub.close(&self.route.id, Error::Closed);
    }
}

/// Consumed reply, invalid after its listener dies, never cloned or serialized.
pub struct Reply {
    api: VeilidAPI,
    id: OperationId,
    closed: Arc<Mutex<Option<Error>>>,
    deadline: Duration,
}
impl Reply {
    /// Reply once. Core resolves the pending call on its original route.
    pub async fn send(self, payload: &[u8]) -> Result<(), Error> {
        check_payload(payload)?;
        if let Some(reason) = *self.closed.lock() {
            return Err(reason);
        }
        bounded(
            self.deadline,
            self.api.app_call_reply(self.id, payload.to_vec()),
        )
        .await
    }
}
