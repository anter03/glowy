//! Claude Code hook adapter for Glowy.
//!
//! Translates Claude Code hook `stdin` JSON (snake_case: `session_id`, `cwd`,
//! `tool_name`, `tool_input`, ...) into Glowy's agent-neutral protocol types,
//! and serializes `ApprovalDecision` back into Claude Code's
//! `hookSpecificOutput` `stdout` contract.
//!
//! Gatekeeper events:
//! - `PermissionRequest` (recommended): fires only when Claude Code would show
//!   its own permission dialog. Glowy answers `allow` / `deny`; a fallback
//!   ("ask") emits no decision so Claude Code shows its native dialog.
//! - `PreToolUse` (optional, stricter): gates every matched tool call with
//!   `permissionDecision` `allow` / `deny` / `ask`.
//!
//! Fail-safe invariant: no error path ever produces an `allow` decision.

use glowy_protocol::{
    ActionKind, AgentKind, ApprovalDecision, ApprovalRequest, HookEvent, MascotState, StateEvent,
    WindowHint,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::fmt;
use std::time::{SystemTime, UNIX_EPOCH};

/// Host processes that commonly own the window Claude Code runs in. Used as a
/// fallback anchor when the hook could not resolve the exact host window PID.
const HOST_PROCESS_NAMES: &[&str] = &["WindowsTerminal", "Code", "Cursor", "Claude"];

/// Tools whose `tool_input.command` is a shell command line.
const SHELL_TOOLS: &[&str] = &["Bash", "PowerShell"];

/// Errors that can happen while parsing a Claude Code hook payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AdapterError {
    EmptyInput,
    InvalidJson(String),
    UnexpectedEvent(String),
    UnsupportedEvent(HookEvent),
    MissingSessionId,
    MissingToolName,
    MissingCommand,
}

impl fmt::Display for AdapterError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyInput => write!(f, "empty hook stdin payload"),
            Self::InvalidJson(err) => write!(f, "invalid hook JSON payload: {err}"),
            Self::UnexpectedEvent(ev) => write!(f, "unexpected hook_event_name: {ev}"),
            Self::UnsupportedEvent(ev) => {
                write!(f, "event {ev:?} is not supported by the Claude Code adapter here")
            }
            Self::MissingSessionId => write!(f, "missing or empty session_id"),
            Self::MissingToolName => write!(f, "missing or empty tool_name"),
            Self::MissingCommand => write!(f, "missing or empty command in tool_input"),
        }
    }
}

impl std::error::Error for AdapterError {}

/// Union of the Claude Code hook input fields Glowy reads. Unknown fields are
/// ignored so newer Claude Code versions keep working.
#[derive(Debug, Deserialize)]
struct HookInput {
    #[serde(default)]
    session_id: String,
    #[serde(default)]
    cwd: Option<String>,
    #[serde(default)]
    hook_event_name: Option<String>,
    #[serde(default)]
    tool_name: Option<String>,
    #[serde(default)]
    tool_input: Value,
    #[serde(default)]
    tool_use_id: Option<String>,
    #[serde(default)]
    agent_id: Option<String>,
    /// `SessionStart` source: `startup`, `resume`, `clear`, `compact`, `fork`.
    #[serde(default)]
    source: Option<String>,
    /// `Stop` / `SubagentStop`: background tasks still attached to the session.
    #[serde(default)]
    background_tasks: Value,
}

/// Returns `true` for the Claude Code hook events this adapter handles.
pub fn supports_event(event: HookEvent) -> bool {
    matches!(
        event,
        HookEvent::PreToolUse
            | HookEvent::PermissionRequest
            | HookEvent::PostToolUse
            | HookEvent::PostToolUseFailure
            | HookEvent::UserPromptSubmit
            | HookEvent::SessionStart
            | HookEvent::Stop
            | HookEvent::SubagentStop
            | HookEvent::SessionEnd
    )
}

/// Claude Code's native `hook_event_name` for a supported event.
pub fn native_event_name(event: HookEvent) -> &'static str {
    match event {
        HookEvent::PreToolUse => "PreToolUse",
        HookEvent::PermissionRequest => "PermissionRequest",
        HookEvent::PostToolUse => "PostToolUse",
        HookEvent::PostToolUseFailure => "PostToolUseFailure",
        HookEvent::UserPromptSubmit => "UserPromptSubmit",
        HookEvent::SessionStart => "SessionStart",
        HookEvent::Stop => "Stop",
        HookEvent::SubagentStop => "SubagentStop",
        HookEvent::SessionEnd => "SessionEnd",
        HookEvent::PreInvocation => "PreInvocation",
    }
}

fn parse_input(raw_json: &str, expected: HookEvent) -> Result<HookInput, AdapterError> {
    if !supports_event(expected) {
        return Err(AdapterError::UnsupportedEvent(expected));
    }
    let trimmed = raw_json.trim();
    if trimmed.is_empty() {
        return Err(AdapterError::EmptyInput);
    }
    let input: HookInput =
        serde_json::from_str(trimmed).map_err(|e| AdapterError::InvalidJson(e.to_string()))?;

    if let Some(name) = input.hook_event_name.as_deref().map(str::trim) {
        if !name.is_empty() && name != native_event_name(expected) {
            return Err(AdapterError::UnexpectedEvent(name.to_string()));
        }
    }
    Ok(input)
}

/// Parses a `PermissionRequest` or `PreToolUse` payload into a neutral `ApprovalRequest`.
pub fn parse_approval_request(
    raw_json: &str,
    event: HookEvent,
) -> Result<ApprovalRequest, AdapterError> {
    if !event.is_gatekeeper() {
        return Err(AdapterError::UnsupportedEvent(event));
    }
    let input = parse_input(raw_json, event)?;

    let session_id = input.session_id.trim().to_string();
    if session_id.is_empty() {
        return Err(AdapterError::MissingSessionId);
    }

    let tool_name = input
        .tool_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or(AdapterError::MissingToolName)?
        .to_string();

    let is_shell = SHELL_TOOLS.contains(&tool_name.as_str());
    let action = if is_shell {
        ActionKind::RunCommand
    } else {
        ActionKind::Other(tool_name.clone())
    };

    let command = if is_shell {
        non_empty_str(&input.tool_input, "command").ok_or(AdapterError::MissingCommand)?
    } else {
        format_non_shell_tool(&tool_name, &input.tool_input)
    };

    let working_dir = match non_empty(input.cwd.as_deref()) {
        Some(dir) => dir,
        None if is_shell => "(unspecified)".to_string(),
        None => "(workspace)".to_string(),
    };

    let bypass_sandbox = input
        .tool_input
        .get("dangerouslyDisableSandbox")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let base_explanation = if is_shell {
        non_empty_str(&input.tool_input, "description")
    } else {
        Some(format!("Tool call: {tool_name}"))
    };
    let base_explanation = match (base_explanation, non_empty(input.agent_id.as_deref())) {
        (Some(text), Some(_)) => Some(format!("[Subagent] {text}")),
        (None, Some(_)) => Some("[Subagent] Tool call".to_string()),
        (text, None) => text,
    };
    let explanation = if bypass_sandbox {
        Some(match base_explanation {
            Some(text) => format!("[Outside Sandbox] {text}"),
            None => "[Outside Sandbox] Unsandboxed execution requested".to_string(),
        })
    } else {
        base_explanation
    };

    let request_id = non_empty(input.tool_use_id.as_deref())
        .unwrap_or_else(|| generate_request_id(native_event_name(event)));

    Ok(ApprovalRequest {
        request_id,
        agent: AgentKind::ClaudeCode,
        session_id,
        action,
        tool_name,
        command,
        working_dir,
        explanation,
        bypass_sandbox,
        window_hint: Some(build_window_hint(input.cwd.as_deref())),
    })
}

/// Serializes a gatekeeper decision into Claude Code's `stdout` JSON for `event`.
///
/// - `PermissionRequest`: `allow` / `deny` through `decision.behavior`; a
///   fallback ("ask") emits `{}` (no decision) so Claude Code shows its native
///   permission dialog.
/// - `PreToolUse`: `permissionDecision` `allow` / `deny` / `ask`.
///
/// `ApprovalDecision::FallbackAsk` never serializes as `allow`.
pub fn serialize_decision(decision: &ApprovalDecision, event: HookEvent) -> String {
    match event {
        HookEvent::PermissionRequest => match decision {
            ApprovalDecision::Approve | ApprovalDecision::ApproveForSession => json!({
                "hookSpecificOutput": {
                    "hookEventName": "PermissionRequest",
                    "decision": { "behavior": "allow" }
                }
            })
            .to_string(),
            ApprovalDecision::Deny { reason } => json!({
                "hookSpecificOutput": {
                    "hookEventName": "PermissionRequest",
                    "decision": { "behavior": "deny", "message": reason }
                }
            })
            .to_string(),
            ApprovalDecision::FallbackAsk { .. } => "{}".to_string(),
        },
        _ => {
            let (decision_str, reason) = match decision {
                ApprovalDecision::Approve | ApprovalDecision::ApproveForSession => ("allow", None),
                ApprovalDecision::Deny { reason } => ("deny", Some(reason.as_str())),
                ApprovalDecision::FallbackAsk { reason } => ("ask", Some(reason.as_str())),
            };
            let mut specific = json!({
                "hookEventName": "PreToolUse",
                "permissionDecision": decision_str,
            });
            if let Some(reason) = reason {
                specific["permissionDecisionReason"] = Value::String(reason.to_string());
            }
            json!({ "hookSpecificOutput": specific }).to_string()
        }
    }
}

/// Safe acknowledgement for non-gatekeeper lifecycle hooks.
///
/// Always `{}`: Glowy never blocks prompts and never prevents Claude Code from
/// stopping (no `"decision": "block"` on `Stop` / `SubagentStop`).
pub fn ack_stdout(_event: HookEvent) -> &'static str {
    "{}"
}

/// Parses a non-gatekeeper lifecycle payload into a neutral `StateEvent`.
pub fn parse_state_event(raw_json: &str, event: HookEvent) -> Result<StateEvent, AdapterError> {
    if event.is_gatekeeper() {
        return Err(AdapterError::UnsupportedEvent(event));
    }
    let input = parse_input(raw_json, event)?;

    let session_id = non_empty(Some(input.session_id.as_str())).unwrap_or_else(|| "default".to_string());
    let tool = non_empty(input.tool_name.as_deref()).unwrap_or_else(|| "tool".to_string());

    let (state, detail) = match event {
        HookEvent::SessionStart => {
            if input.source.as_deref() == Some("compact") {
                (MascotState::Thinking, "Compacting context...".to_string())
            } else {
                (MascotState::Idle, "Session started".to_string())
            }
        }
        HookEvent::UserPromptSubmit => (MascotState::Thinking, "Thinking on next step...".to_string()),
        HookEvent::PostToolUse => (
            MascotState::Thinking,
            format!("Finished {tool}, analyzing result..."),
        ),
        HookEvent::PostToolUseFailure => (
            MascotState::Thinking,
            format!("{tool} failed, analyzing error..."),
        ),
        HookEvent::Stop => {
            if has_background_tasks(&input.background_tasks) {
                (MascotState::Working, "Background task still running...".to_string())
            } else {
                (MascotState::Done, "Task completed".to_string())
            }
        }
        // Subagent hooks share the parent's session; the parent keeps working.
        HookEvent::SubagentStop => (
            MascotState::Thinking,
            "Subagent finished, continuing...".to_string(),
        ),
        HookEvent::SessionEnd => (MascotState::Idle, "Session ended".to_string()),
        other => return Err(AdapterError::UnsupportedEvent(other)),
    };

    Ok(StateEvent {
        agent: AgentKind::ClaudeCode,
        session_id,
        state,
        detail: Some(detail),
        window_hint: Some(build_window_hint(input.cwd.as_deref())),
    })
}

fn has_background_tasks(value: &Value) -> bool {
    match value {
        Value::Array(items) => !items.is_empty(),
        Value::Object(map) => !map.is_empty(),
        _ => false,
    }
}

fn non_empty(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn non_empty_str(args: &Value, key: &str) -> Option<String> {
    args.get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string)
}

/// Plain-text, untruncated rendering of a non-shell tool call.
fn format_non_shell_tool(tool_name: &str, args: &Value) -> String {
    for key in ["file_path", "notebook_path", "url", "path", "pattern", "query"] {
        if let Some(value) = non_empty_str(args, key) {
            return format!("{tool_name} {value}");
        }
    }
    match args {
        Value::Null => tool_name.to_string(),
        Value::Object(map) if map.is_empty() => tool_name.to_string(),
        other => format!("{tool_name} {other}"),
    }
}

fn generate_request_id(prefix: &str) -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{prefix}-{}-{nanos}", std::process::id())
}

fn dir_basename(path: &str) -> Option<String> {
    let trimmed = path.trim().trim_end_matches(['\\', '/']);
    let last = trimmed.rsplit(['\\', '/']).next()?.trim();
    if last.is_empty() || last.ends_with(':') {
        None
    } else {
        Some(last.to_string())
    }
}

fn build_window_hint(cwd: Option<&str>) -> WindowHint {
    WindowHint {
        process_names: HOST_PROCESS_NAMES.iter().map(|s| s.to_string()).collect(),
        title_keywords: cwd.and_then(dir_basename).into_iter().collect(),
        host_pid: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn permission_bash_payload() -> &'static str {
        r#"{
            "session_id": "abc123",
            "transcript_path": "C:\\Users\\me\\.claude\\projects\\x\\abc123.jsonl",
            "cwd": "C:\\workspace\\glowy",
            "permission_mode": "default",
            "hook_event_name": "PermissionRequest",
            "tool_name": "Bash",
            "tool_input": {
                "command": "git push origin main",
                "description": "Push commits to origin"
            },
            "permission_suggestions": [
                { "type": "addRules", "rules": [{ "toolName": "Bash" }], "behavior": "allow", "destination": "localSettings" }
            ]
        }"#
    }

    #[test]
    fn parses_permission_request_for_shell_command() {
        let req = parse_approval_request(permission_bash_payload(), HookEvent::PermissionRequest)
            .expect("valid payload should parse");
        assert_eq!(req.agent, AgentKind::ClaudeCode);
        assert_eq!(req.session_id, "abc123");
        assert_eq!(req.action, ActionKind::RunCommand);
        assert_eq!(req.tool_name, "Bash");
        assert_eq!(req.command, "git push origin main");
        assert_eq!(req.working_dir, "C:\\workspace\\glowy");
        assert_eq!(req.explanation.as_deref(), Some("Push commits to origin"));
        assert!(!req.bypass_sandbox);
        assert!(req.request_id.starts_with("PermissionRequest-"));
        let hint = req.window_hint.expect("window hint");
        assert_eq!(hint.title_keywords, vec!["glowy"]);
        assert!(hint.process_names.iter().any(|p| p == "WindowsTerminal"));
        assert_eq!(hint.host_pid, None);
    }

    #[test]
    fn parses_powershell_and_sandbox_bypass_and_subagent() {
        let raw = r#"{
            "session_id": "s1",
            "cwd": "C:\\work",
            "hook_event_name": "PreToolUse",
            "tool_name": "PowerShell",
            "tool_use_id": "toolu_9",
            "agent_id": "agent-1",
            "tool_input": { "command": "Remove-Item -Recurse x", "dangerouslyDisableSandbox": true }
        }"#;
        let req = parse_approval_request(raw, HookEvent::PreToolUse).unwrap();
        assert_eq!(req.request_id, "toolu_9");
        assert_eq!(req.action, ActionKind::RunCommand);
        assert!(req.bypass_sandbox);
        assert_eq!(
            req.explanation.as_deref(),
            Some("[Outside Sandbox] [Subagent] Tool call")
        );
    }

    #[test]
    fn renders_non_shell_tools_as_plain_text() {
        let edit = r#"{
            "session_id": "s1",
            "cwd": "C:\\work",
            "hook_event_name": "PermissionRequest",
            "tool_name": "Edit",
            "tool_input": { "file_path": "C:\\work\\README.md", "old_string": "a", "new_string": "b" }
        }"#;
        let req = parse_approval_request(edit, HookEvent::PermissionRequest).unwrap();
        assert_eq!(req.action, ActionKind::Other("Edit".to_string()));
        assert_eq!(req.command, "Edit C:\\work\\README.md");
        assert_eq!(req.explanation.as_deref(), Some("Tool call: Edit"));

        let mcp = r#"{
            "session_id": "s1",
            "hook_event_name": "PermissionRequest",
            "tool_name": "mcp__github__create_issue",
            "tool_input": { "title": "Bug" }
        }"#;
        let req = parse_approval_request(mcp, HookEvent::PermissionRequest).unwrap();
        assert_eq!(req.command, r#"mcp__github__create_issue {"title":"Bug"}"#);
        assert_eq!(req.working_dir, "(workspace)");
    }

    #[test]
    fn rejects_invalid_or_incomplete_payloads() {
        let ev = HookEvent::PermissionRequest;
        assert_eq!(parse_approval_request("", ev), Err(AdapterError::EmptyInput));
        assert!(matches!(
            parse_approval_request("{nope", ev),
            Err(AdapterError::InvalidJson(_))
        ));
        assert_eq!(
            parse_approval_request(r#"{"session_id":"","tool_name":"Bash","tool_input":{"command":"x"}}"#, ev),
            Err(AdapterError::MissingSessionId)
        );
        assert_eq!(
            parse_approval_request(r#"{"session_id":"s","tool_input":{}}"#, ev),
            Err(AdapterError::MissingToolName)
        );
        assert_eq!(
            parse_approval_request(r#"{"session_id":"s","tool_name":"Bash","tool_input":{}}"#, ev),
            Err(AdapterError::MissingCommand)
        );
        assert!(matches!(
            parse_approval_request(
                r#"{"session_id":"s","hook_event_name":"PostToolUse","tool_name":"Bash","tool_input":{"command":"x"}}"#,
                ev
            ),
            Err(AdapterError::UnexpectedEvent(_))
        ));
        assert_eq!(
            parse_approval_request(permission_bash_payload(), HookEvent::Stop),
            Err(AdapterError::UnsupportedEvent(HookEvent::Stop))
        );
        assert_eq!(
            parse_approval_request("{}", HookEvent::PreInvocation),
            Err(AdapterError::UnsupportedEvent(HookEvent::PreInvocation))
        );
    }

    #[test]
    fn serializes_permission_request_decisions() {
        let ev = HookEvent::PermissionRequest;
        let allow: Value =
            serde_json::from_str(&serialize_decision(&ApprovalDecision::Approve, ev)).unwrap();
        assert_eq!(allow["hookSpecificOutput"]["hookEventName"], "PermissionRequest");
        assert_eq!(allow["hookSpecificOutput"]["decision"]["behavior"], "allow");

        let session: Value =
            serde_json::from_str(&serialize_decision(&ApprovalDecision::ApproveForSession, ev))
                .unwrap();
        assert_eq!(session["hookSpecificOutput"]["decision"]["behavior"], "allow");

        let deny: Value = serde_json::from_str(&serialize_decision(
            &ApprovalDecision::Deny {
                reason: "Rejected by user".to_string(),
            },
            ev,
        ))
        .unwrap();
        assert_eq!(deny["hookSpecificOutput"]["decision"]["behavior"], "deny");
        assert_eq!(deny["hookSpecificOutput"]["decision"]["message"], "Rejected by user");

        let ask = serialize_decision(
            &ApprovalDecision::FallbackAsk {
                reason: "Glowy closed".to_string(),
            },
            ev,
        );
        assert_eq!(ask, "{}");
    }

    #[test]
    fn serializes_pre_tool_use_decisions() {
        let ev = HookEvent::PreToolUse;
        let allow: Value =
            serde_json::from_str(&serialize_decision(&ApprovalDecision::Approve, ev)).unwrap();
        assert_eq!(allow["hookSpecificOutput"]["hookEventName"], "PreToolUse");
        assert_eq!(allow["hookSpecificOutput"]["permissionDecision"], "allow");

        let ask: Value = serde_json::from_str(&serialize_decision(
            &ApprovalDecision::FallbackAsk {
                reason: "timeout".to_string(),
            },
            ev,
        ))
        .unwrap();
        assert_eq!(ask["hookSpecificOutput"]["permissionDecision"], "ask");
        assert_eq!(ask["hookSpecificOutput"]["permissionDecisionReason"], "timeout");

        let deny: Value = serde_json::from_str(&serialize_decision(
            &ApprovalDecision::Deny {
                reason: "no".to_string(),
            },
            ev,
        ))
        .unwrap();
        assert_eq!(deny["hookSpecificOutput"]["permissionDecision"], "deny");
    }

    #[test]
    fn fallbacks_never_allow() {
        for ev in [HookEvent::PermissionRequest, HookEvent::PreToolUse] {
            for decision in [
                ApprovalDecision::FallbackAsk {
                    reason: "x".to_string(),
                },
                ApprovalDecision::Deny {
                    reason: "x".to_string(),
                },
            ] {
                let out = serialize_decision(&decision, ev);
                assert!(!out.contains("\"allow\""), "{ev:?} -> {out}");
            }
        }
    }

    #[test]
    fn maps_lifecycle_events_to_mascot_states() {
        let cases = [
            (
                r#"{"session_id":"s","hook_event_name":"SessionStart","source":"startup"}"#,
                HookEvent::SessionStart,
                MascotState::Idle,
            ),
            (
                r#"{"session_id":"s","hook_event_name":"SessionStart","source":"compact"}"#,
                HookEvent::SessionStart,
                MascotState::Thinking,
            ),
            (
                r#"{"session_id":"s","hook_event_name":"UserPromptSubmit","prompt":"hi"}"#,
                HookEvent::UserPromptSubmit,
                MascotState::Thinking,
            ),
            (
                r#"{"session_id":"s","hook_event_name":"PostToolUse","tool_name":"Bash","tool_input":{},"tool_response":{}}"#,
                HookEvent::PostToolUse,
                MascotState::Thinking,
            ),
            (
                r#"{"session_id":"s","hook_event_name":"PostToolUseFailure","tool_name":"Bash","error":"boom"}"#,
                HookEvent::PostToolUseFailure,
                MascotState::Thinking,
            ),
            (
                r#"{"session_id":"s","hook_event_name":"Stop","stop_hook_active":false}"#,
                HookEvent::Stop,
                MascotState::Done,
            ),
            (
                r#"{"session_id":"s","hook_event_name":"Stop","background_tasks":[{"id":"b1"}]}"#,
                HookEvent::Stop,
                MascotState::Working,
            ),
            (
                r#"{"session_id":"s","hook_event_name":"SubagentStop","agent_id":"a1","agent_type":"Explore"}"#,
                HookEvent::SubagentStop,
                MascotState::Thinking,
            ),
            (
                r#"{"session_id":"s","hook_event_name":"SessionEnd","reason":"other"}"#,
                HookEvent::SessionEnd,
                MascotState::Idle,
            ),
        ];
        for (raw, ev, expected) in cases {
            let state = parse_state_event(raw, ev).unwrap_or_else(|e| panic!("{ev:?}: {e}"));
            assert_eq!(state.state, expected, "{ev:?}");
            assert_eq!(state.agent, AgentKind::ClaudeCode);
            assert_eq!(state.session_id, "s");
        }
    }

    #[test]
    fn state_events_reject_gatekeeper_and_foreign_events() {
        assert_eq!(
            parse_state_event("{}", HookEvent::PermissionRequest),
            Err(AdapterError::UnsupportedEvent(HookEvent::PermissionRequest))
        );
        assert_eq!(
            parse_state_event("{}", HookEvent::PreInvocation),
            Err(AdapterError::UnsupportedEvent(HookEvent::PreInvocation))
        );
        let ev = parse_state_event(r#"{"hook_event_name":"Stop"}"#, HookEvent::Stop).unwrap();
        assert_eq!(ev.session_id, "default");
    }

    #[test]
    fn acks_never_block() {
        for ev in [HookEvent::Stop, HookEvent::SubagentStop, HookEvent::UserPromptSubmit] {
            assert_eq!(ack_stdout(ev), "{}");
        }
    }
}
