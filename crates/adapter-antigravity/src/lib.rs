//! Antigravity hook adapter for Glowy.
//!
//! Translates Antigravity `PreToolUse` stdin JSON (camelCase) into Glowy's
//! agent-neutral `ApprovalRequest`, and serializes `ApprovalDecision` back into
//! Antigravity's strict protojson stdout contract.

use glowy_protocol::{ActionKind, AgentKind, ApprovalDecision, ApprovalRequest};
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
    let action = if tool_name == "run_command" {
        ActionKind::RunCommand
    } else {
        ActionKind::Other(tool_name.clone())
    };

    let command = extract_command(&input.tool_call.args).ok_or(AdapterError::MissingCommand)?;

    let working_dir = extract_working_dir(&input.tool_call.args, input.cwd.as_deref(), &input.workspace_paths)
        .ok_or(AdapterError::MissingWorkingDir)?;

    let explanation = extract_non_empty_str(&input.tool_call.args, "toolSummary");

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

    Ok(ApprovalRequest {
        request_id,
        agent: AgentKind::Antigravity,
        session_id,
        action,
        tool_name,
        command,
        working_dir,
        explanation,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_valid_run_command_payload() {
        let raw = r#"{
            "conversationId": "ec33ebf9-0cba-4100-8142-c61503f6c587",
            "workspacePaths": ["C:\\Users\\anton\\Documents\\GitHub\\glowy"],
            "hookEventName": "PreToolUse",
            "cwd": "C:\\Users\\anton\\Documents\\GitHub\\glowy",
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
        assert_eq!(req.working_dir, "C:\\Users\\anton\\Documents\\GitHub\\glowy");
        assert_eq!(req.explanation.as_deref(), Some("Git status check"));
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
        assert_eq!(parse_pre_tool_use(missing_cwd), Err(AdapterError::MissingWorkingDir));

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
}
