//! Agent-neutral internal protocol for Glowy.
//!
//! All agent-specific formats (e.g., Antigravity hooks.json payloads) must be
//! translated into these types inside dedicated adapter crates.

use serde::{Deserialize, Serialize};
use std::fmt;

/// Supported AI agents.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentKind {
    Antigravity,
    ClaudeCode,
    Custom(String),
}

impl fmt::Display for AgentKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Antigravity => write!(f, "Antigravity"),
            Self::ClaudeCode => write!(f, "Claude Code"),
            Self::Custom(name) => write!(f, "{name}"),
        }
    }
}

/// Agent-neutral lifecycle hook events understood by the `glowy-hook` engine.
///
/// This is the union of the events supported by all adapters; each adapter
/// declares which subset it handles. Gatekeeper events (`PreToolUse`,
/// `PermissionRequest`) block the agent until a decision is returned; every
/// other event is a non-blocking mascot state update that must never slow the
/// agent down.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HookEvent {
    /// Before a tool runs (Antigravity gatekeeper; optional Claude Code gatekeeper).
    PreToolUse,
    /// Claude Code is about to show its own permission dialog (Claude Code gatekeeper).
    PermissionRequest,
    PostToolUse,
    /// A tool call failed (Claude Code).
    PostToolUseFailure,
    /// The agent starts reasoning on its next step (Antigravity).
    PreInvocation,
    /// The user submitted a prompt (Claude Code).
    UserPromptSubmit,
    SessionStart,
    Stop,
    /// A subagent finished (Claude Code).
    SubagentStop,
    /// The session ended (Claude Code).
    SessionEnd,
}

impl HookEvent {
    /// Parses a `--event` CLI value (case-insensitive, accepts kebab/snake case).
    pub fn parse_cli(value: &str) -> Result<Self, String> {
        let normalized: String = value
            .trim()
            .chars()
            .filter(|c| *c != '-' && *c != '_')
            .collect::<String>()
            .to_ascii_lowercase();
        match normalized.as_str() {
            "pretooluse" => Ok(Self::PreToolUse),
            "permissionrequest" => Ok(Self::PermissionRequest),
            "posttooluse" => Ok(Self::PostToolUse),
            "posttoolusefailure" => Ok(Self::PostToolUseFailure),
            "preinvocation" => Ok(Self::PreInvocation),
            "userpromptsubmit" => Ok(Self::UserPromptSubmit),
            "sessionstart" => Ok(Self::SessionStart),
            "stop" => Ok(Self::Stop),
            "subagentstop" => Ok(Self::SubagentStop),
            "sessionend" => Ok(Self::SessionEnd),
            _ => Err(format!("unsupported hook event: {}", value.trim())),
        }
    }

    /// Returns `true` for blocking approval events that must always emit a
    /// fail-safe decision (ask / deny, never allow) on error.
    pub fn is_gatekeeper(self) -> bool {
        matches!(self, Self::PreToolUse | Self::PermissionRequest)
    }
}

/// Visual states for the Glowy mascot component.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MascotState {
    Idle,
    Thinking,
    Working,
    Request,
    Done,
}

/// Normalized action kind requested by an agent.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActionKind {
    RunCommand,
    Other(String),
}

/// Agent-neutral hints used by Glowy to locate and focus the source agent's
/// host window (IDE, desktop app, or terminal) without hardcoding agent logic
/// in the desktop core or UI.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowHint {
    /// Candidate executable basenames (case-insensitive, without `.exe`),
    /// e.g. `["Antigravity"]` or `["WindowsTerminal", "Code"]`.
    #[serde(default)]
    pub process_names: Vec<String>,
    /// Candidate window title substrings (case-insensitive),
    /// e.g. workspace folder name and app title.
    #[serde(default)]
    pub title_keywords: Vec<String>,
    /// Optional ancestor host process ID captured by an adapter.
    #[serde(default)]
    pub host_pid: Option<u32>,
}

impl WindowHint {
    pub fn is_empty(&self) -> bool {
        self.host_pid.is_none() && self.process_names.is_empty() && self.title_keywords.is_empty()
    }
}

/// Agent-neutral approval request shown to the user.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApprovalRequest {
    pub request_id: String,
    pub agent: AgentKind,
    pub session_id: String,
    pub action: ActionKind,
    pub tool_name: String,
    pub command: String,
    pub working_dir: String,
    pub explanation: Option<String>,
    #[serde(default)]
    pub bypass_sandbox: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_hint: Option<WindowHint>,
}

impl ApprovalRequest {
    /// Returns the strict session-grant key: exact command + exact working directory +
    /// exact session + sandbox mode.
    pub fn session_grant_key(&self) -> SessionGrantKey {
        SessionGrantKey {
            agent: self.agent.clone(),
            session_id: self.session_id.clone(),
            command: self.command.clone(),
            working_dir: self.working_dir.clone(),
            bypass_sandbox: self.bypass_sandbox,
        }
    }
}

/// Strict key for "Approve for this session" grants.
///
/// Only an identical command in the identical working directory, conversation,
/// and sandbox mode matches a previous session grant.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SessionGrantKey {
    pub agent: AgentKind,
    pub session_id: String,
    pub command: String,
    pub working_dir: String,
    #[serde(default)]
    pub bypass_sandbox: bool,
}

/// Decision returned by Glowy or the terminal gatekeeper.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ApprovalDecision {
    Approve,
    Deny { reason: String },
    ApproveForSession,
    FallbackAsk { reason: String },
}

/// Safe fallback behavior when Glowy is closed, unreachable, times out, or encounters an error.
///
/// By construction, a fallback can never produce `Approve` or `ApproveForSession`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FallbackMode {
    #[default]
    ForceAsk,
    Deny,
}

impl FallbackMode {
    pub fn to_decision(self, reason: impl Into<String>) -> ApprovalDecision {
        let reason = reason.into();
        match self {
            Self::ForceAsk => ApprovalDecision::FallbackAsk { reason },
            Self::Deny => ApprovalDecision::Deny { reason },
        }
    }
}

/// Non-blocking lifecycle state update sent from a hook to Glowy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StateEvent {
    pub agent: AgentKind,
    pub session_id: String,
    pub state: MascotState,
    pub detail: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_hint: Option<WindowHint>,
}

/// Unified IPC request envelope sent over the local Named Pipe.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum IpcRequest {
    Approval(ApprovalRequest),
    State(StateEvent),
}

/// Unified IPC response envelope returned by the Glowy desktop app.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum IpcResponse {
    Decision(ApprovalDecision),
    Ack,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_request() -> ApprovalRequest {
        ApprovalRequest {
            request_id: "toolu_01".to_string(),
            agent: AgentKind::Antigravity,
            session_id: "conv-123".to_string(),
            action: ActionKind::RunCommand,
            tool_name: "run_command".to_string(),
            command: "cargo test".to_string(),
            working_dir: "C:\\workspace\\glowy".to_string(),
            explanation: Some("Run unit tests".to_string()),
            bypass_sandbox: false,
            window_hint: None,
        }
    }

    #[test]
    fn window_hint_is_empty_helper_works() {
        assert!(WindowHint::default().is_empty());
        let with_proc = WindowHint {
            process_names: vec!["Antigravity".to_string()],
            title_keywords: Vec::new(),
            host_pid: None,
        };
        assert!(!with_proc.is_empty());
    }

    #[test]
    fn session_grant_key_requires_exact_match() {
        let base = sample_request();
        let mut diff_cmd = base.clone();
        diff_cmd.command = "cargo test --release".to_string();

        let mut diff_dir = base.clone();
        diff_dir.working_dir = "C:\\workspace\\other".to_string();

        let mut diff_session = base.clone();
        diff_session.session_id = "conv-999".to_string();

        let mut diff_sandbox = base.clone();
        diff_sandbox.bypass_sandbox = true;

        assert_eq!(base.session_grant_key(), sample_request().session_grant_key());
        assert_ne!(base.session_grant_key(), diff_cmd.session_grant_key());
        assert_ne!(base.session_grant_key(), diff_dir.session_grant_key());
        assert_ne!(base.session_grant_key(), diff_session.session_grant_key());
        assert_ne!(base.session_grant_key(), diff_sandbox.session_grant_key());
    }

    #[test]
    fn hook_event_cli_parsing_and_gatekeeper_role() {
        assert_eq!(HookEvent::parse_cli("PreToolUse"), Ok(HookEvent::PreToolUse));
        assert_eq!(HookEvent::parse_cli("pre-tool-use"), Ok(HookEvent::PreToolUse));
        assert_eq!(HookEvent::parse_cli("session_start"), Ok(HookEvent::SessionStart));
        assert_eq!(HookEvent::parse_cli(" Stop "), Ok(HookEvent::Stop));
        assert_eq!(
            HookEvent::parse_cli("PermissionRequest"),
            Ok(HookEvent::PermissionRequest)
        );
        assert_eq!(
            HookEvent::parse_cli("user-prompt-submit"),
            Ok(HookEvent::UserPromptSubmit)
        );
        assert_eq!(
            HookEvent::parse_cli("PostToolUseFailure"),
            Ok(HookEvent::PostToolUseFailure)
        );
        assert_eq!(HookEvent::parse_cli("SubagentStop"), Ok(HookEvent::SubagentStop));
        assert_eq!(HookEvent::parse_cli("session_end"), Ok(HookEvent::SessionEnd));
        assert!(HookEvent::parse_cli("unknown").is_err());
        assert!(HookEvent::parse_cli("").is_err());

        assert!(HookEvent::PreToolUse.is_gatekeeper());
        assert!(HookEvent::PermissionRequest.is_gatekeeper());
        for ev in [
            HookEvent::PostToolUse,
            HookEvent::PostToolUseFailure,
            HookEvent::PreInvocation,
            HookEvent::UserPromptSubmit,
            HookEvent::SessionStart,
            HookEvent::Stop,
            HookEvent::SubagentStop,
            HookEvent::SessionEnd,
        ] {
            assert!(!ev.is_gatekeeper());
        }
    }

    #[test]
    fn agent_kind_display_names() {
        assert_eq!(AgentKind::Antigravity.to_string(), "Antigravity");
        assert_eq!(AgentKind::ClaudeCode.to_string(), "Claude Code");
        assert_eq!(AgentKind::Custom("Foo".to_string()).to_string(), "Foo");
    }

    #[test]
    fn fallback_never_approves() {
        let ask = FallbackMode::ForceAsk.to_decision("timeout");
        assert!(matches!(ask, ApprovalDecision::FallbackAsk { .. }));

        let deny = FallbackMode::Deny.to_decision("timeout");
        assert!(matches!(deny, ApprovalDecision::Deny { .. }));
    }
}
