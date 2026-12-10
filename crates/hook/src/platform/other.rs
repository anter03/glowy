//! Placeholder platform module for non-Windows targets (macOS/Linux planned later).

use glowy_protocol::{ApprovalDecision, ApprovalRequest};

pub fn prompt_user_in_console(_req: &ApprovalRequest) -> Result<ApprovalDecision, String> {
    Err("console prompt is currently only implemented for Windows".to_string())
}
