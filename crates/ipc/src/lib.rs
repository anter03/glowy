//! Local IPC transport between `glowy-hook` and the Glowy desktop app.
//!
//! Uses a per-user Windows Named Pipe (`\\.\pipe\glowy-<SID>`) with a DACL
//! restricted to the current user and remote clients rejected at the kernel
//! level. No network ports are opened.

pub mod platform;

use glowy_protocol::{ApprovalDecision, ApprovalRequest, IpcRequest, IpcResponse, StateEvent};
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

/// Sends a generic `IpcRequest` over the local IPC channel and reads the `IpcResponse`.
pub fn send_message(endpoint: &str, message: &IpcRequest) -> Result<IpcResponse, IpcError> {
    platform::send_message(endpoint, message)
}

/// Sends an `ApprovalRequest` over the local IPC channel and waits synchronously
/// for the `ApprovalDecision` response.
pub fn send_request(endpoint: &str, request: &ApprovalRequest) -> Result<ApprovalDecision, IpcError> {
    match send_message(endpoint, &IpcRequest::Approval(request.clone()))? {
        IpcResponse::Decision(decision) => Ok(decision),
        IpcResponse::Ack => Err(IpcError::Protocol(
            "expected ApprovalDecision response, got Ack".to_string(),
        )),
    }
}

/// Sends a non-blocking `StateEvent` notification to Glowy.
pub fn send_state_event(endpoint: &str, event: &StateEvent) -> Result<(), IpcError> {
    match send_message(endpoint, &IpcRequest::State(event.clone()))? {
        IpcResponse::Ack => Ok(()),
        IpcResponse::Decision(_) => Err(IpcError::Protocol(
            "expected Ack response for state event".to_string(),
        )),
    }
}

/// Starts serving incoming IPC connections on `endpoint`, invoking `handler`
/// concurrently on a worker thread for each connected hook client.
pub fn serve_forever<F>(endpoint: &str, handler: F) -> Result<(), IpcError>
where
    F: Fn(IpcRequest) -> IpcResponse + Send + Sync + 'static,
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
    use glowy_protocol::{ActionKind, AgentKind, MascotState};
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    #[cfg(windows)]
    #[test]
    fn named_pipe_roundtrip_for_approval_and_state_events() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let endpoint = format!(r"\\.\pipe\glowy-test-{}-{nanos}", std::process::id());
        let server_ep = endpoint.clone();

        std::thread::spawn(move || {
            let _ = serve_forever(&server_ep, |msg| match msg {
                IpcRequest::Approval(req) => {
                    if req.command == "git status" {
                        IpcResponse::Decision(ApprovalDecision::Approve)
                    } else {
                        IpcResponse::Decision(ApprovalDecision::Deny {
                            reason: "unexpected command".to_string(),
                        })
                    }
                }
                IpcRequest::State(_) => IpcResponse::Ack,
            });
        });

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
            bypass_sandbox: false,
            window_hint: None,
        };

        let decision = send_request(&endpoint, &req).expect("approval roundtrip should succeed");
        assert_eq!(decision, ApprovalDecision::Approve);

        let ev = StateEvent {
            agent: AgentKind::Antigravity,
            session_id: "sess-1".to_string(),
            state: MascotState::Thinking,
            detail: Some("PreInvocation".to_string()),
            window_hint: None,
        };
        send_state_event(&endpoint, &ev).expect("state event roundtrip should succeed");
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
            bypass_sandbox: false,
            window_hint: None,
        };

        let err = send_request(&endpoint, &req).expect_err("missing pipe should fail");
        assert!(matches!(err, IpcError::ServerUnavailable(_)), "got: {err}");
    }

    #[test]
    fn window_hint_is_optional_and_backward_compatible() {
        let legacy_json = r#"{
            "agent": "antigravity",
            "session_id": "conv-1",
            "state": "thinking",
            "detail": null
        }"#;
        let parsed: StateEvent =
            serde_json::from_str(legacy_json).expect("legacy StateEvent without window_hint");
        assert!(parsed.window_hint.is_none());

        let with_hint = StateEvent {
            agent: AgentKind::Antigravity,
            session_id: "conv-1".to_string(),
            state: MascotState::Done,
            detail: Some("Task completed".to_string()),
            window_hint: Some(glowy_protocol::WindowHint {
                process_names: vec!["Antigravity".to_string()],
                title_keywords: vec!["glowy".to_string(), "Antigravity".to_string()],
                host_pid: None,
            }),
        };
        let json = serde_json::to_string(&with_hint).unwrap();
        let roundtrip: StateEvent = serde_json::from_str(&json).unwrap();
        assert_eq!(roundtrip, with_hint);
    }
}
