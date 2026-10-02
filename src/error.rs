use std::fmt;

/// Coarse failures, carrying no routes, keys, addresses or payloads.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    /// The upstream capability is not available or qualified.
    Unsupported,
    /// A cvln runtime already owns this process.
    AlreadyStarted,
    /// Invalid configuration or private-route encoding.
    Invalid,
    /// An explicit memory or message bound was exceeded.
    Limit,
    /// The node, route or listener has closed.
    Closed,
    /// The operation exceeded its caller-selected deadline; do not replay it.
    Timeout,
    /// Upstream cannot currently complete the operation.
    Unavailable,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Veilid operation failed: {self:?}")
    }
}
impl std::error::Error for Error {}

#[cfg(not(target_arch = "wasm32"))]
impl From<veilid_core::VeilidAPIError> for Error {
    fn from(value: veilid_core::VeilidAPIError) -> Self {
        use veilid_core::VeilidAPIError as V;
        match value {
            V::NotInitialized => Self::Closed,
            V::AlreadyInitialized => Self::AlreadyStarted,
            V::Timeout => Self::Timeout,
            V::InvalidArgument { .. } | V::ParseError { .. } => Self::Invalid,
            V::Unimplemented { .. } => Self::Unsupported,
            _ => Self::Unavailable,
        }
    }
}
