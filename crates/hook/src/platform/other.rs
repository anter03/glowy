//! Placeholder platform module for non-Windows targets (macOS/Linux planned later).

use glowy_protocol::{ApprovalDecision, ApprovalRequest};

/// Host window resolution is only implemented on Windows for now.
pub fn find_host_window_pid() -> Option<u32> {
    None
}

pub fn prompt_user_in_console(_req: &ApprovalRequest) -> Result<ApprovalDecision, String> {
    Err("console prompt is currently only implemented for Windows".to_string())
}
