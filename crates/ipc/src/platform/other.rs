//! Placeholder IPC module for macOS/Linux (Unix domain socket planned later).

use crate::IpcError;
use glowy_protocol::{ApprovalDecision, ApprovalRequest};

pub fn default_endpoint() -> Result<String, IpcError> {
    Err(IpcError::Platform(
        "IPC is currently only implemented for Windows Named Pipes".to_string(),
    ))
}

pub fn send_request(
    _endpoint: &str,
    _request: &ApprovalRequest,
) -> Result<ApprovalDecision, IpcError> {
    Err(IpcError::Platform(
        "IPC is currently only implemented for Windows Named Pipes".to_string(),
    ))
}

pub fn serve_forever<F>(_endpoint: &str, _handler: F) -> Result<(), IpcError>
where
    F: Fn(ApprovalRequest) -> ApprovalDecision + Send + Sync + 'static,
{
    Err(IpcError::Platform(
        "IPC is currently only implemented for Windows Named Pipes".to_string(),
    ))
}
