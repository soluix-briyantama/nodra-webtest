//! Chrome DevTools Protocol adapter: WebSocket client and endpoint resolution.

pub mod client;
pub mod driver;
pub mod emulation;
pub mod endpoint;
pub mod input;

pub use client::{CdpClient, CdpEvent};
pub use driver::{CdpConfig, CdpDriver};
pub use emulation::Emulation;

use std::fmt;

/// Marker for a CDP session handle. Banned workspace-wide by `clippy.toml`
/// (`disallowed-types`): only the composition root uses `CdpDriver`.
pub struct CdpSession;

/// Failure of a CDP transport call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CdpError {
    /// The call exceeded its deadline.
    Timeout,
    /// The cancellation token fired.
    Cancelled,
    /// The connection is closed.
    Closed,
    /// The browser answered with a protocol error.
    Remote { code: i64, message: String },
    /// The endpoint host is not loopback.
    NotLoopback(String),
    /// Connect, HTTP or socket failure.
    Io(String),
    /// Malformed endpoint or reply.
    Protocol(String),
}

impl fmt::Display for CdpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Timeout => f.write_str("call timed out"),
            Self::Cancelled => f.write_str("call cancelled"),
            Self::Closed => f.write_str("connection closed"),
            Self::Remote { code, message } => write!(f, "remote error {code}: {message}"),
            Self::NotLoopback(h) => write!(f, "endpoint host is not loopback: {h}"),
            Self::Io(m) => write!(f, "io error: {m}"),
            Self::Protocol(m) => write!(f, "protocol error: {m}"),
        }
    }
}

impl std::error::Error for CdpError {}
