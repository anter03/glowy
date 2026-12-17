//! Platform-specific console prompting for Milestone 1.
//!
//! All OS-specific code is isolated under `platform/` so macOS and Linux
//! implementations can be added cleanly later.

use glowy_protocol::{ApprovalDecision, ApprovalRequest};

#[cfg(windows)]
mod host_window;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use host_window::find_host_window_pid;
#[cfg(windows)]
pub use windows::prompt_user_in_console;

#[cfg(not(windows))]
mod other;
#[cfg(not(windows))]
pub use other::{find_host_window_pid, prompt_user_in_console};

/// Formats an approval request as plain text for terminal display.
///
/// The full command and working directory are always preserved without hidden
/// truncation. Control characters (such as ANSI escape sequences or carriage
/// returns) are escaped so a malicious command cannot forge or overwrite the
/// confirmation prompt.
pub fn format_prompt_plain_text(req: &ApprovalRequest) -> String {
    let mut out = String::new();
    out.push_str("\n============================================================\n");
    out.push_str(&format!(
        "  GLOWY GATEKEEPER  |  Agent: {}  |  Session: {}\n",
        escape_control_chars(&req.agent.to_string()),
        escape_control_chars(&req.session_id)
    ));
    out.push_str("============================================================\n");
    out.push_str(&format!(
        "Working directory:\n  {}\n",
        escape_control_chars(&req.working_dir)
    ));
    if let Some(ref explanation) = req.explanation {
        out.push_str(&format!(
            "Summary:\n  {}\n",
            escape_control_chars(explanation)
        ));
    }
    out.push_str(&format!(
        "Command (full):\n  {}\n",
        escape_control_chars(&req.command)
    ));
    out.push_str("------------------------------------------------------------\n");
    out.push_str(&format!(
        "[A]pprove   [D]eny   [F]orce ask ({} prompt)\n",
        escape_control_chars(&req.agent.to_string())
    ));
    out
}

/// Parses a single line of user input into a decision, or `None` if unrecognized.
pub fn parse_console_answer(line: &str) -> Option<ApprovalDecision> {
    match line.trim().to_ascii_lowercase().as_str() {
        "a" | "approve" | "y" | "yes" => Some(ApprovalDecision::Approve),
        "d" | "deny" | "n" | "no" => Some(ApprovalDecision::Deny {
            reason: "Denied by user via Glowy terminal prompt".to_string(),
        }),
        "f" | "force" | "ask" => Some(ApprovalDecision::FallbackAsk {
            reason: "Deferred to the agent's native prompt by user".to_string(),
        }),
        _ => None,
    }
}

/// Escapes ASCII/Unicode control characters (except spaces) while keeping the
/// full visible text intact and never truncating.
pub fn escape_control_chars(input: &str) -> String {
    let mut escaped = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '\n' => escaped.push_str("\\n"),
            '\r' => escaped.push_str("\\r"),
            '\t' => escaped.push_str("\\t"),
            c if c.is_control() => {
                escaped.push_str(&format!("\\u{{{:04X}}}", c as u32));
            }
            c => escaped.push(c),
        }
    }
    escaped
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_ansi_and_control_sequences_without_truncating() {
        let malicious = "echo safe\r\x1b[2Krm -rf /";
        let sanitized = escape_control_chars(malicious);
        assert!(!sanitized.contains('\x1b'));
        assert!(!sanitized.contains('\r'));
        assert!(sanitized.contains("echo safe"));
        assert!(sanitized.contains("rm -rf /"));
    }

    #[test]
    fn parses_valid_console_answers_and_rejects_empty() {
        assert_eq!(parse_console_answer("a"), Some(ApprovalDecision::Approve));
        assert_eq!(parse_console_answer("Y\r\n"), Some(ApprovalDecision::Approve));
        assert!(matches!(
            parse_console_answer("d"),
            Some(ApprovalDecision::Deny { .. })
        ));
        assert!(matches!(
            parse_console_answer("f"),
            Some(ApprovalDecision::FallbackAsk { .. })
        ));
        assert_eq!(parse_console_answer(""), None);
        assert_eq!(parse_console_answer("maybe"), None);
    }
}
