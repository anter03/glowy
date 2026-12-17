//! Antigravity hook adapter for Glowy.
//!
//! Translates Antigravity `PreToolUse` stdin JSON (camelCase) into Glowy's
//! agent-neutral `ApprovalRequest`, and serializes `ApprovalDecision` back into
//! Antigravity's strict protojson stdout contract.

use glowy_protocol::{
    ActionKind, AgentKind, ApprovalDecision, ApprovalRequest, MascotState, StateEvent, WindowHint,
};
/// Re-exported for backward compatibility; the canonical type lives in `glowy-protocol`.
pub use glowy_protocol::HookEvent;
use serde::{Deserialize, Serialize};
use std::fmt;

/// Errors that can happen while parsing an Antigravity hook payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AdapterError {
    EmptyInput,
    InvalidJson(String),
    UnexpectedEvent(String),
    MissingConversationId,
    MissingCommand,
    MissingWorkingDir,
}

impl fmt::Display for AdapterError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyInput => write!(f, "empty hook stdin payload"),
            Self::InvalidJson(err) => write!(f, "invalid hook JSON payload: {err}"),
            Self::UnexpectedEvent(ev) => write!(f, "unexpected hookEventName: {ev}"),
            Self::MissingConversationId => write!(f, "missing or empty conversationId"),
            Self::MissingCommand => write!(f, "missing or empty command in toolCall.args"),
            Self::MissingWorkingDir => write!(f, "missing working directory (cwd / workspacePaths)"),
        }
    }
}

impl std::error::Error for AdapterError {}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PreToolUseInput {
    #[serde(default)]
    conversation_id: String,
    #[serde(default)]
    cwd: Option<String>,
    #[serde(default)]
    workspace_paths: Vec<String>,
    #[serde(default)]
    transcript_path: Option<String>,
    #[serde(default)]
    hook_event_name: Option<String>,
    #[serde(default)]
    step_idx: Option<u64>,
    tool_call: ToolCallInput,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ToolCallInput {
    #[serde(default)]
    id: Option<String>,
    name: String,
    #[serde(default)]
    args: serde_json::Value,
}

/// Strict protojson response schema for Antigravity `PreToolUse`.
///
/// Unknown top-level keys cause Antigravity's protojson parser to fail open,
/// so only documented fields (`decision`, `reason`) are serialized here.
#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PreToolUseOutput {
    pub decision: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// Returns `true` for the lifecycle events Antigravity exposes in `hooks.json`.
pub fn supports_event(event: HookEvent) -> bool {
    matches!(
        event,
        HookEvent::PreToolUse
            | HookEvent::PostToolUse
            | HookEvent::PreInvocation
            | HookEvent::SessionStart
            | HookEvent::Stop
    )
}

/// Safe acknowledgement written to `stdout` for non-gatekeeper lifecycle hooks.
pub fn ack_stdout(event: HookEvent) -> &'static str {
    match event {
        HookEvent::Stop => r#"{"decision":"stop"}"#,
        _ => "{}",
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LifecycleInput {
    #[serde(default)]
    conversation_id: String,
    #[serde(default)]
    root_conversation_id: Option<String>,
    #[serde(default)]
    cwd: Option<String>,
    #[serde(default)]
    workspace_paths: Vec<String>,
    #[serde(default)]
    transcript_path: Option<String>,
    #[serde(default)]
    hook_event_name: Option<String>,
    #[serde(default)]
    termination_reason: Option<String>,
    #[serde(default)]
    fully_idle: Option<bool>,
    #[serde(default)]
    tool_call: Option<ToolCallInput>,
}

/// Parses non-gatekeeper Antigravity lifecycle hooks (`SessionStart`,
/// `PreInvocation`, `PostToolUse`, `Stop`) into a neutral `StateEvent`.
pub fn parse_state_event(raw_json: &str, expected: HookEvent) -> Result<StateEvent, AdapterError> {
    let trimmed = raw_json.trim();
    if trimmed.is_empty() {
        return Err(AdapterError::EmptyInput);
    }

    let input: LifecycleInput =
        serde_json::from_str(trimmed).map_err(|e| AdapterError::InvalidJson(e.to_string()))?;

    let session_id = if input.conversation_id.trim().is_empty() {
        "default".to_string()
    } else {
        input.conversation_id.trim().to_string()
    };

    let is_subagent = input
        .root_conversation_id
        .as_deref()
        .map(str::trim)
        .filter(|root| !root.is_empty())
        .is_some_and(|root| root != session_id);

    let effective_event = match input.hook_event_name.as_deref() {
        Some("SessionStart") => HookEvent::SessionStart,
        Some("PreInvocation") => HookEvent::PreInvocation,
        Some("PostToolUse") => HookEvent::PostToolUse,
        Some("Stop") => HookEvent::Stop,
        _ => expected,
    };

    let (state, detail) = match effective_event {
        HookEvent::SessionStart => (MascotState::Idle, Some("Session started".to_string())),
        HookEvent::PreInvocation => (
            MascotState::Thinking,
            Some("Thinking on next step...".to_string()),
        ),
        HookEvent::PostToolUse => {
            let tool = input
                .tool_call
                .map(|t| t.name)
                .filter(|n| !n.trim().is_empty())
                .unwrap_or_else(|| "tool".to_string());
            (
                MascotState::Thinking,
                Some(format!("Finished {tool}, analyzing result...")),
            )
        }
        HookEvent::Stop => {
            let reason = input.termination_reason.as_deref().unwrap_or("NO_TOOL_CALL");
            if matches!(reason, "ERROR" | "USER_CANCELED") {
                (MascotState::Idle, Some(format!("Stopped ({reason})")))
            } else if input.fully_idle == Some(false) {
                (
                    MascotState::Working,
                    Some("Background task still running...".to_string()),
                )
            } else if is_subagent {
                (MascotState::Idle, Some("Subagent completed".to_string()))
            } else {
                (MascotState::Done, Some("Task completed".to_string()))
            }
        }
        HookEvent::PreToolUse => (
            MascotState::Request,
            Some("Waiting for approval".to_string()),
        ),
        other => return Err(AdapterError::UnexpectedEvent(format!("{other:?}"))),
    };

    let window_hint = Some(build_antigravity_window_hint(
        input.cwd.as_deref(),
        &input.workspace_paths,
        input.transcript_path.as_deref(),
    ));

    Ok(StateEvent {
        agent: AgentKind::Antigravity,
        session_id,
        state,
        detail,
        window_hint,
    })
}

/// Parses an Antigravity `PreToolUse` stdin payload into a neutral `ApprovalRequest`.
pub fn parse_pre_tool_use(raw_json: &str) -> Result<ApprovalRequest, AdapterError> {
    let trimmed = raw_json.trim();
    if trimmed.is_empty() {
        return Err(AdapterError::EmptyInput);
    }

    let input: PreToolUseInput =
        serde_json::from_str(trimmed).map_err(|e| AdapterError::InvalidJson(e.to_string()))?;

    if let Some(ref event_name) = input.hook_event_name {
        if !event_name.is_empty() && event_name != "PreToolUse" {
            return Err(AdapterError::UnexpectedEvent(event_name.clone()));
        }
    }

    let session_id = input.conversation_id.trim().to_string();
    if session_id.is_empty() {
        return Err(AdapterError::MissingConversationId);
    }

    let tool_name = input.tool_call.name.trim().to_string();
    let is_run_command = tool_name == "run_command";
    let action = if is_run_command {
        ActionKind::RunCommand
    } else {
        ActionKind::Other(tool_name.clone())
    };

    let command = if is_run_command {
        extract_command(&input.tool_call.args).ok_or(AdapterError::MissingCommand)?
    } else {
        extract_command(&input.tool_call.args)
            .unwrap_or_else(|| format_non_shell_tool(&tool_name, &input.tool_call.args))
    };

    let working_dir = match extract_working_dir(
        &input.tool_call.args,
        input.cwd.as_deref(),
        &input.workspace_paths,
    ) {
        Some(dir) => dir,
        None if is_run_command => "(unspecified)".to_string(),
        None => "(workspace)".to_string(),
    };

    let bypass_sandbox = extract_bool(&input.tool_call.args, "BypassSandbox")
        .or_else(|| extract_bool(&input.tool_call.args, "bypassSandbox"))
        .unwrap_or(false);

    let base_explanation = extract_non_empty_str(&input.tool_call.args, "toolSummary").or_else(|| {
        if !is_run_command {
            Some(format!("Tool call: {tool_name}"))
        } else {
            None
        }
    });
    let explanation = if bypass_sandbox {
        match base_explanation {
            Some(summary) => Some(format!("[Outside Sandbox] {summary}")),
            None => Some("[Outside Sandbox] Host execution requested".to_string()),
        }
    } else {
        base_explanation
    };

    let request_id = input
        .tool_call
        .id
        .filter(|id| !id.trim().is_empty())
        .unwrap_or_else(|| {
            format!(
                "step-{}",
                input.step_idx.map(|s| s.to_string()).unwrap_or_else(|| "unknown".to_string())
            )
        });

    let window_hint = Some(build_antigravity_window_hint(
        input.cwd.as_deref(),
        &input.workspace_paths,
        input.transcript_path.as_deref(),
    ));

    Ok(ApprovalRequest {
        request_id,
        agent: AgentKind::Antigravity,
        session_id,
        action,
        tool_name,
        command,
        working_dir,
        explanation,
        bypass_sandbox,
        window_hint,
    })
}

/// Converts a neutral `ApprovalDecision` into Antigravity's `PreToolUse` output object.
pub fn encode_pre_tool_use_decision(decision: &ApprovalDecision) -> PreToolUseOutput {
    match decision {
        ApprovalDecision::Approve | ApprovalDecision::ApproveForSession => PreToolUseOutput {
            decision: "allow",
            reason: None,
        },
        ApprovalDecision::Deny { reason } => PreToolUseOutput {
            decision: "deny",
            reason: Some(reason.clone()),
        },
        ApprovalDecision::FallbackAsk { reason } => PreToolUseOutput {
            decision: "force_ask",
            reason: Some(reason.clone()),
        },
    }
}

/// Serializes a `PreToolUse` decision to compact JSON guaranteed to be valid UTF-8.
pub fn serialize_pre_tool_use_decision(decision: &ApprovalDecision) -> String {
    let output = encode_pre_tool_use_decision(decision);
    serde_json::to_string(&output).unwrap_or_else(|_| {
        r#"{"decision":"force_ask","reason":"Glowy failed to serialize decision"}"#.to_string()
    })
}

fn extract_command(args: &serde_json::Value) -> Option<String> {
    extract_non_empty_str(args, "CommandLine")
        .or_else(|| extract_non_empty_str(args, "commandLine"))
        .or_else(|| extract_non_empty_str(args, "command"))
}

fn extract_working_dir(
    args: &serde_json::Value,
    cwd: Option<&str>,
    workspace_paths: &[String],
) -> Option<String> {
    extract_non_empty_str(args, "Cwd")
        .or_else(|| extract_non_empty_str(args, "cwd"))
        .or_else(|| cwd.map(str::trim).filter(|s| !s.is_empty()).map(str::to_string))
        .or_else(|| {
            workspace_paths
                .iter()
                .map(|s| s.trim())
                .find(|s| !s.is_empty())
                .map(str::to_string)
        })
}

fn extract_non_empty_str(args: &serde_json::Value, key: &str) -> Option<String> {
    args.get(key)
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string)
}

fn extract_bool(args: &serde_json::Value, key: &str) -> Option<bool> {
    args.get(key).and_then(|v| v.as_bool())
}

fn extract_dir_basename(path_str: &str) -> Option<String> {
    let trimmed = path_str.trim().trim_end_matches(['\\', '/']);
    if trimmed.is_empty() {
        return None;
    }
    let last = trimmed.rsplit(['\\', '/']).next()?;
    let cleaned = last.trim();
    if cleaned.is_empty() || cleaned.ends_with(':') {
        return None;
    }
    Some(cleaned.to_string())
}

fn build_antigravity_window_hint(
    cwd: Option<&str>,
    workspace_paths: &[String],
    _transcript_path: Option<&str>,
) -> WindowHint {
    let mut title_keywords = Vec::new();
    let workspace_dir = workspace_paths
        .iter()
        .map(|s| s.trim())
        .find(|s| !s.is_empty())
        .or_else(|| cwd.map(str::trim).filter(|s| !s.is_empty()));

    if let Some(dir) = workspace_dir {
        if let Some(folder) = extract_dir_basename(dir) {
            if !folder.eq_ignore_ascii_case("Antigravity") {
                title_keywords.push(folder);
            }
        }
    }
    title_keywords.push("Antigravity".to_string());

    WindowHint {
        process_names: vec!["Antigravity".to_string()],
        title_keywords,
        host_pid: None,
    }
}

fn format_non_shell_tool(tool_name: &str, args: &serde_json::Value) -> String {
    if args.is_null() {
        return tool_name.to_string();
    }
    if let Some(map) = args.as_object() {
        if map.is_empty() {
            return tool_name.to_string();
        }
        if let Some(path) = extract_non_empty_str(args, "Path")
            .or_else(|| extract_non_empty_str(args, "path"))
        {
            return format!("{tool_name} {path}");
        }
    }
    match serde_json::to_string(args) {
        Ok(compact) => format!("{tool_name} {compact}"),
        Err(_) => tool_name.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_valid_run_command_payload() {
        let raw = r#"{
            "conversationId": "ec33ebf9-0cba-4100-8142-c61503f6c587",
            "workspacePaths": ["C:\\workspace\\glowy"],
            "hookEventName": "PreToolUse",
            "cwd": "C:\\workspace\\glowy",
            "stepIdx": 19,
            "toolCall": {
                "id": "toolu_01",
                "name": "run_command",
                "args": {
                    "CommandLine": "git status",
                    "toolSummary": "Git status check"
                }
            }
        }"#;

        let req = parse_pre_tool_use(raw).expect("valid payload should parse");
        assert_eq!(req.request_id, "toolu_01");
        assert_eq!(req.agent, AgentKind::Antigravity);
        assert_eq!(req.session_id, "ec33ebf9-0cba-4100-8142-c61503f6c587");
        assert_eq!(req.action, ActionKind::RunCommand);
        assert_eq!(req.command, "git status");
        assert_eq!(req.working_dir, "C:\\workspace\\glowy");
        assert_eq!(req.explanation.as_deref(), Some("Git status check"));
        assert!(!req.bypass_sandbox);
        let hint = req.window_hint.as_ref().expect("window_hint should be populated");
        assert_eq!(hint.process_names, vec!["Antigravity"]);
        assert_eq!(hint.title_keywords, vec!["glowy", "Antigravity"]);

        let raw_bypass = r#"{
            "conversationId": "c1",
            "cwd": "C:\\work",
            "hookEventName": "PreToolUse",
            "toolCall": {
                "id": "toolu_02",
                "name": "run_command",
                "args": {
                    "CommandLine": "git push origin main",
                    "BypassSandbox": true,
                    "toolSummary": "Push commit to origin main"
                }
            }
        }"#;
        let req_bypass = parse_pre_tool_use(raw_bypass).expect("bypass payload should parse");
        assert!(req_bypass.bypass_sandbox);
        assert_eq!(
            req_bypass.explanation.as_deref(),
            Some("[Outside Sandbox] Push commit to origin main")
        );
    }

    #[test]
    fn rejects_empty_and_invalid_json() {
        assert_eq!(parse_pre_tool_use(""), Err(AdapterError::EmptyInput));
        assert_eq!(parse_pre_tool_use("   \n"), Err(AdapterError::EmptyInput));
        assert!(matches!(
            parse_pre_tool_use("{not valid json"),
            Err(AdapterError::InvalidJson(_))
        ));
    }

    #[test]
    fn rejects_missing_required_fields() {
        let missing_cmd = r#"{
            "conversationId": "c1",
            "cwd": "C:\\work",
            "toolCall": { "name": "run_command", "args": {} }
        }"#;
        assert_eq!(parse_pre_tool_use(missing_cmd), Err(AdapterError::MissingCommand));

        let missing_cwd = r#"{
            "conversationId": "c1",
            "toolCall": { "name": "run_command", "args": { "CommandLine": "dir" } }
        }"#;
        let req_no_cwd = parse_pre_tool_use(missing_cwd).expect("workspace-less chat should still route to Glowy");
        assert_eq!(req_no_cwd.working_dir, "(unspecified)");

        let missing_conv = r#"{
            "conversationId": "",
            "cwd": "C:\\work",
            "toolCall": { "name": "run_command", "args": { "CommandLine": "dir" } }
        }"#;
        assert_eq!(
            parse_pre_tool_use(missing_conv),
            Err(AdapterError::MissingConversationId)
        );
    }

    #[test]
    fn rejects_unexpected_hook_event() {
        let wrong_event = r#"{
            "conversationId": "c1",
            "cwd": "C:\\work",
            "hookEventName": "PostToolUse",
            "toolCall": { "name": "run_command", "args": { "CommandLine": "dir" } }
        }"#;
        assert!(matches!(
            parse_pre_tool_use(wrong_event),
            Err(AdapterError::UnexpectedEvent(_))
        ));
    }

    #[test]
    fn serializes_strict_protojson_decisions() {
        let allow = serialize_pre_tool_use_decision(&ApprovalDecision::Approve);
        assert_eq!(allow, r#"{"decision":"allow"}"#);

        let deny = serialize_pre_tool_use_decision(&ApprovalDecision::Deny {
            reason: "Rejected by user".to_string(),
        });
        assert_eq!(deny, r#"{"decision":"deny","reason":"Rejected by user"}"#);

        let ask = serialize_pre_tool_use_decision(&ApprovalDecision::FallbackAsk {
            reason: "Timed out".to_string(),
        });
        assert_eq!(ask, r#"{"decision":"force_ask","reason":"Timed out"}"#);
    }

    #[test]
    fn maps_lifecycle_events_to_mascot_states() {
        let pre_inv = r#"{"conversationId":"c1","hookEventName":"PreInvocation","invocationNum":0}"#;
        let ev = parse_state_event(pre_inv, HookEvent::PreInvocation).unwrap();
        assert_eq!(ev.state, MascotState::Thinking);

        let stop_done = r#"{"conversationId":"c1","hookEventName":"Stop","terminationReason":"NO_TOOL_CALL","fullyIdle":true}"#;
        let ev = parse_state_event(stop_done, HookEvent::Stop).unwrap();
        assert_eq!(ev.state, MascotState::Done);

        let stop_canceled = r#"{"conversationId":"c1","hookEventName":"Stop","terminationReason":"USER_CANCELED","fullyIdle":true}"#;
        let ev = parse_state_event(stop_canceled, HookEvent::Stop).unwrap();
        assert_eq!(ev.state, MascotState::Idle);

        let stop_bg = r#"{"conversationId":"c1","hookEventName":"Stop","terminationReason":"NO_TOOL_CALL","fullyIdle":false}"#;
        let ev = parse_state_event(stop_bg, HookEvent::Stop).unwrap();
        assert_eq!(ev.state, MascotState::Working);

        // Top-level conversation (`rootConversationId == conversationId`) -> Done.
        let stop_root = r#"{"conversationId":"c1","rootConversationId":"c1","hookEventName":"Stop","terminationReason":"NO_TOOL_CALL","fullyIdle":true}"#;
        let ev = parse_state_event(stop_root, HookEvent::Stop).unwrap();
        assert_eq!(ev.state, MascotState::Done);

        // Subagent completion (`rootConversationId != conversationId`) -> Idle so helper subagents
        // clean up their session entry without triggering a premature green Done mid-turn.
        let stop_subagent = r#"{"conversationId":"sub-1","rootConversationId":"c1","hookEventName":"Stop","terminationReason":"NO_TOOL_CALL","fullyIdle":true}"#;
        let ev = parse_state_event(stop_subagent, HookEvent::Stop).unwrap();
        assert_eq!(ev.state, MascotState::Idle);

        // Subagent waiting on background task still reports Working.
        let stop_subagent_bg = r#"{"conversationId":"sub-1","rootConversationId":"c1","hookEventName":"Stop","terminationReason":"NO_TOOL_CALL","fullyIdle":false}"#;
        let ev = parse_state_event(stop_subagent_bg, HookEvent::Stop).unwrap();
        assert_eq!(ev.state, MascotState::Working);
    }

    #[test]
    fn lifecycle_acks_match_antigravity_contract() {
        assert_eq!(ack_stdout(HookEvent::Stop), r#"{"decision":"stop"}"#);
        assert_eq!(ack_stdout(HookEvent::SessionStart), "{}");
        assert_eq!(ack_stdout(HookEvent::PreInvocation), "{}");
        assert_eq!(ack_stdout(HookEvent::PostToolUse), "{}");
    }

    #[test]
    fn rejects_claude_only_events() {
        assert!(supports_event(HookEvent::PreToolUse));
        assert!(!supports_event(HookEvent::PermissionRequest));
        assert!(!supports_event(HookEvent::SubagentStop));
        let raw = r#"{"conversationId":"c1"}"#;
        assert!(matches!(
            parse_state_event(raw, HookEvent::SessionEnd),
            Err(AdapterError::UnexpectedEvent(_))
        ));
    }

    #[test]
    fn parses_non_shell_tool_calls_cleanly() {
        let edit_payload = r#"{
            "conversationId": "c1",
            "cwd": "C:\\work",
            "hookEventName": "PreToolUse",
            "toolCall": {
                "id": "t2",
                "name": "edit_file",
                "args": { "Path": "C:\\work\\README.md" }
            }
        }"#;
        let req = parse_pre_tool_use(edit_payload).expect("non-shell tool should parse");
        assert_eq!(req.tool_name, "edit_file");
        assert_eq!(req.command, "edit_file C:\\work\\README.md");
        assert_eq!(req.explanation.as_deref(), Some("Tool call: edit_file"));

        let steps_payload = r#"{
            "conversationId": "c1",
            "hookEventName": "PreToolUse",
            "toolCall": {
                "id": "t3",
                "name": "update_steps",
                "args": { "steps": [{"title": "Build", "status": "in_progress"}] }
            }
        }"#;
        let req2 = parse_pre_tool_use(steps_payload).expect("update_steps should parse");
        assert_eq!(req2.tool_name, "update_steps");
        assert!(req2.command.starts_with("update_steps "));
        assert_eq!(req2.working_dir, "(workspace)");
    }
}
