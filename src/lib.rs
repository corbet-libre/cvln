//! Native Veilid messages and DHT access through one upstream runtime.
//! HTTPS browser support and external signed-record import are refused until
//! upstream supplies qualified implementations. No fallback or delivery policy.
#![forbid(unsafe_code)]

mod error;
pub use error::Error;

/// Upstream's maximum complete app message, call or reply size.
pub const MAX_PAYLOAD: usize = 32_768;

/// HTTPS pages have no qualified upstream Veilid transport yet.
pub fn browser_https() -> Result<(), Error> {
    Err(Error::Unsupported)
}

/// Original signed records cannot yet enter core through a public import API.
/// This refusal prevents accidental re-signing through `set_dht_value`.
pub fn signed_record_import() -> Result<(), Error> {
    Err(Error::Unsupported)
}

#[cfg(not(target_arch = "wasm32"))]
mod native;
#[cfg(not(target_arch = "wasm32"))]
pub use native::{Incoming, Limits, Listener, Messages, Node, RecordHint, Reply, Update};

#[cfg(not(target_arch = "wasm32"))]
mod records;
#[cfg(not(target_arch = "wasm32"))]
pub use records::{Publication, Record, RecordChange, RecordInitializer, Records};

/// Upstream configuration and DHT types; this does not start a second runtime.
#[cfg(not(target_arch = "wasm32"))]
pub use veilid_core as core;
