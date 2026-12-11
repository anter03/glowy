//! Platform-specific IPC implementations.

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::{default_endpoint, send_request, serve_forever};

#[cfg(not(windows))]
mod other;
#[cfg(not(windows))]
pub use other::{default_endpoint, send_request, serve_forever};
