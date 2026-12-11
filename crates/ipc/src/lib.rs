//! Local IPC transport between `glowy-hook` and the Glowy desktop app.
//!
//! Uses a per-user Windows Named Pipe (`\\.\pipe\glowy-<SID>`) with a DACL
//! restricted to the current user and remote clients rejected at the kernel
//! level. No network ports are opened.

pub mod platform;

use glowy_protocol::{ApprovalDecision, ApprovalRequest};
use std::fmt;
use std::io::{BufRead, BufReader, Read, Write};

/// Maximum single-message size (1 MiB).
pub const MAX_MESSAGE_BYTES: u64 = 1024 * 1024;

#[derive(Debug)]
pub enum IpcError {
    ServerUnavailable(String),
    Io(String),
    Protocol(String),
    Platform(String),
}

impl fmt::Display for IpcError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ServerUnavailable(msg) => write!(f, "Glowy IPC server unavailable: {msg}"),
            Self::Io(msg) => write!(f, "Glowy IPC I/O error: {msg}"),
            Self::Protocol(msg) => write!(f, "Glowy IPC protocol error: {msg}"),
            Self::Platform(msg) => write!(f, "Glowy IPC platform error: {msg}"),
        }
    }
}

impl std::error::Error for IpcError {}

/// Returns the default per-user IPC endpoint name (e.g. `\\.\pipe\glowy-S-1-5-...`).
pub fn default_endpoint() -> Result<String, IpcError> {
    platform::default_endpoint()
}

/// Sends an `ApprovalRequest` over the local IPC channel and waits synchronously
/// for the `ApprovalDecision` response.
pub fn send_request(endpoint: &str, request: &ApprovalRequest) -> Result<ApprovalDecision, IpcError> {
    platform::send_request(endpoint, request)
}

/// Starts serving incoming IPC connections on `endpoint`, invoking `handler`
/// concurrently on a worker thread for each connected hook client.
pub fn serve_forever<F>(endpoint: &str, handler: F) -> Result<(), IpcError>
where
    F: Fn(ApprovalRequest) -> ApprovalDecision + Send + Sync + 'static,
{
    platform::serve_forever(endpoint, handler)
}

/// Helper: writes a single NDJSON line and flushes.
pub(crate) fn write_json_line<W: Write, T: serde::Serialize>(
    writer: &mut W,
    value: &T,
) -> Result<(), IpcError> {
    let mut line = serde_json::to_string(value).map_err(|e| IpcError::Protocol(e.to_string()))?;
    line.push('\n');
    writer
        .write_all(line.as_bytes())
        .map_err(|e| IpcError::Io(e.to_string()))?;
    writer.flush().map_err(|e| IpcError::Io(e.to_string()))
}

/// Helper: reads a single bounded NDJSON line and deserializes it.
pub(crate) fn read_json_line<R: Read, T: serde::de::DeserializeOwned>(
    reader: R,
) -> Result<T, IpcError> {
    let limited = reader.take(MAX_MESSAGE_BYTES + 1);
    let mut buf_reader = BufReader::new(limited);
    let mut line = String::new();
    let bytes = buf_reader
        .read_line(&mut line)
        .map_err(|e| IpcError::Io(e.to_string()))?;
    if bytes == 0 {
        return Err(IpcError::Protocol("peer closed connection before sending data".to_string()));
    }
    if line.len() as u64 > MAX_MESSAGE_BYTES {
        return Err(IpcError::Protocol("IPC message exceeded 1 MiB limit".to_string()));
    }
    serde_json::from_str(line.trim()).map_err(|e| IpcError::Protocol(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use glowy_protocol::{ActionKind, AgentKind};
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    #[cfg(windows)]
    #[test]
    fn named_pipe_roundtrip_with_current_user_acl() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let endpoint = format!(r"\\.\pipe\glowy-test-{}-{nanos}", std::process::id());
        let server_ep = endpoint.clone();

        std::thread::spawn(move || {
            if let Err(err) = serve_forever(&server_ep, |req| {
                if req.command == "git status" {
                    ApprovalDecision::Approve
                } else {
                    ApprovalDecision::Deny {
                        reason: "unexpected command".to_string(),
                    }
                }
            }) {
                eprintln!("serve_forever failed: {err}");
            }
        });

        // Give the server thread a brief moment to create the pipe instance.
        std::thread::sleep(Duration::from_millis(80));

        let req = ApprovalRequest {
            request_id: "req-1".to_string(),
            agent: AgentKind::Antigravity,
            session_id: "sess-1".to_string(),
            action: ActionKind::RunCommand,
            tool_name: "run_command".to_string(),
            command: "git status".to_string(),
            working_dir: "C:\\work".to_string(),
            explanation: Some("Check status".to_string()),
        };

        let decision = send_request(&endpoint, &req).expect("roundtrip should succeed");
        assert_eq!(decision, ApprovalDecision::Approve);
    }

    #[cfg(windows)]
    #[test]
    fn missing_pipe_returns_server_unavailable() {
        let endpoint = format!(r"\\.\pipe\glowy-nonexistent-{}", std::process::id());
        let req = ApprovalRequest {
            request_id: "req-2".to_string(),
            agent: AgentKind::Antigravity,
            session_id: "sess-1".to_string(),
            action: ActionKind::RunCommand,
            tool_name: "run_command".to_string(),
            command: "dir".to_string(),
            working_dir: "C:\\work".to_string(),
            explanation: None,
        };

        let err = send_request(&endpoint, &req).expect_err("missing pipe should fail");
        assert!(matches!(err, IpcError::ServerUnavailable(_)), "got: {err}");
    }
}
