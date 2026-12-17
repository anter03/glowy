//! Agent adapter dispatch for `glowy-hook`.
//!
//! Every agent-specific operation (stdin parsing, stdout serialization, and
//! lifecycle acknowledgements) goes through `AdapterKind`, so the fail-safe
//! engine in `lib.rs` and `main.rs` stays agent-neutral. Adding a new agent
//! only requires a new adapter crate plus one match arm per method here.

use glowy_protocol::{ApprovalDecision, ApprovalRequest, HookEvent, StateEvent};

/// Supported agent adapters (selected via `--agent <name>`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AdapterKind {
    #[default]
    Antigravity,
    ClaudeCode,
}

impl AdapterKind {
    /// Parses a `--agent` CLI value (case-insensitive).
    pub fn parse_cli(value: &str) -> Result<Self, String> {
        match value.trim().to_ascii_lowercase().as_str() {
            "antigravity" => Ok(Self::Antigravity),
            "claude-code" | "claude_code" | "claudecode" | "claude" => Ok(Self::ClaudeCode),
            other => Err(format!("unsupported agent adapter: {other}")),
        }
    }

    /// Best-effort detection of `--agent` and `--event` from raw CLI arguments.
    ///
    /// Used before (or without) full argument parsing, e.g. for panic and
    /// invalid-argument fallbacks, so a fail-safe answer is always serialized
    /// in the calling agent's format for the right event. Never fails: unknown
    /// or missing values resolve to the defaults (`Antigravity`, `PreToolUse`).
    /// The last occurrence of each flag wins, to mirror `parse_args`.
    pub fn sniff_from_args<S: AsRef<str>>(args: &[S]) -> (Self, HookEvent) {
        let value_after = |flag: &str| {
            args.iter()
                .rposition(|a| a.as_ref() == flag)
                .and_then(|i| args.get(i + 1))
                .map(|v| v.as_ref().to_string())
        };
        let adapter = value_after("--agent")
            .and_then(|v| Self::parse_cli(&v).ok())
            .unwrap_or_default();
        let event = value_after("--event")
            .and_then(|v| HookEvent::parse_cli(&v).ok())
            .unwrap_or(HookEvent::PreToolUse);
        (adapter, event)
    }

    /// Returns `true` if this adapter handles `event`.
    pub fn supports_event(self, event: HookEvent) -> bool {
        match self {
            Self::Antigravity => glowy_adapter_antigravity::supports_event(event),
            Self::ClaudeCode => glowy_adapter_claude_code::supports_event(event),
        }
    }

    /// Returns `true` if the hook should resolve the host window PID from its
    /// process ancestry (agents that run inside arbitrary terminals/IDEs).
    pub fn wants_host_pid(self) -> bool {
        matches!(self, Self::ClaudeCode)
    }

    /// Parses the agent's gatekeeper payload into a neutral `ApprovalRequest`.
    pub fn parse_approval_request(
        self,
        raw_stdin: &str,
        event: HookEvent,
    ) -> Result<ApprovalRequest, String> {
        match self {
            Self::Antigravity => {
                glowy_adapter_antigravity::parse_pre_tool_use(raw_stdin).map_err(|e| e.to_string())
            }
            Self::ClaudeCode => glowy_adapter_claude_code::parse_approval_request(raw_stdin, event)
                .map_err(|e| e.to_string()),
        }
    }

    /// Parses a non-gatekeeper lifecycle payload into a neutral `StateEvent`.
    pub fn parse_state_event(
        self,
        raw_stdin: &str,
        event: HookEvent,
    ) -> Result<StateEvent, String> {
        match self {
            Self::Antigravity => glowy_adapter_antigravity::parse_state_event(raw_stdin, event)
                .map_err(|e| e.to_string()),
            Self::ClaudeCode => glowy_adapter_claude_code::parse_state_event(raw_stdin, event)
                .map_err(|e| e.to_string()),
        }
    }

    /// Serializes a gatekeeper decision in the agent's strict `stdout` format.
    pub fn format_decision(self, decision: &ApprovalDecision, event: HookEvent) -> String {
        match self {
            Self::Antigravity => {
                glowy_adapter_antigravity::serialize_pre_tool_use_decision(decision)
            }
            Self::ClaudeCode => glowy_adapter_claude_code::serialize_decision(decision, event),
        }
    }

    /// Safe acknowledgement written to `stdout` for non-gatekeeper lifecycle hooks.
    pub fn ack_stdout(self, event: HookEvent) -> &'static str {
        match self {
            Self::Antigravity => glowy_adapter_antigravity::ack_stdout(event),
            Self::ClaudeCode => glowy_adapter_claude_code::ack_stdout(event),
        }
    }

    /// Safe `stdout` for a failure before or outside normal processing: a
    /// fallback decision for gatekeeper events, the plain ack otherwise.
    pub fn fallback_output(self, decision: &ApprovalDecision, event: HookEvent) -> String {
        if event.is_gatekeeper() {
            self.format_decision(decision, event)
        } else {
            self.ack_stdout(event).to_string()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_cli_agent_names() {
        assert_eq!(AdapterKind::parse_cli("antigravity"), Ok(AdapterKind::Antigravity));
        assert_eq!(AdapterKind::parse_cli(" Antigravity "), Ok(AdapterKind::Antigravity));
        assert_eq!(AdapterKind::parse_cli("claude-code"), Ok(AdapterKind::ClaudeCode));
        assert_eq!(AdapterKind::parse_cli("Claude"), Ok(AdapterKind::ClaudeCode));
        assert!(AdapterKind::parse_cli("unknown-agent").is_err());
    }

    #[test]
    fn sniffs_agent_and_event_from_raw_args_without_failing() {
        let args = ["glowy-hook", "--agent", "claude-code", "--event", "Stop"];
        assert_eq!(
            AdapterKind::sniff_from_args(&args),
            (AdapterKind::ClaudeCode, HookEvent::Stop)
        );

        let missing_value = ["glowy-hook", "--agent"];
        assert_eq!(
            AdapterKind::sniff_from_args(&missing_value),
            (AdapterKind::Antigravity, HookEvent::PreToolUse)
        );

        let unknown = ["glowy-hook", "--agent", "nope", "--event", "nope"];
        assert_eq!(
            AdapterKind::sniff_from_args(&unknown),
            (AdapterKind::Antigravity, HookEvent::PreToolUse)
        );

        let empty: [&str; 0] = [];
        assert_eq!(
            AdapterKind::sniff_from_args(&empty),
            (AdapterKind::Antigravity, HookEvent::PreToolUse)
        );
    }

    #[test]
    fn declares_supported_events_per_agent() {
        assert!(AdapterKind::Antigravity.supports_event(HookEvent::PreInvocation));
        assert!(!AdapterKind::Antigravity.supports_event(HookEvent::PermissionRequest));
        assert!(AdapterKind::ClaudeCode.supports_event(HookEvent::PermissionRequest));
        assert!(!AdapterKind::ClaudeCode.supports_event(HookEvent::PreInvocation));
    }

    #[test]
    fn fallback_decisions_never_serialize_as_allow() {
        let ask = ApprovalDecision::FallbackAsk {
            reason: "x".to_string(),
        };
        let deny = ApprovalDecision::Deny {
            reason: "x".to_string(),
        };

        let ag_ask = AdapterKind::Antigravity.format_decision(&ask, HookEvent::PreToolUse);
        assert!(ag_ask.contains(r#""decision":"force_ask""#));
        let ag_deny = AdapterKind::Antigravity.format_decision(&deny, HookEvent::PreToolUse);
        assert!(ag_deny.contains(r#""decision":"deny""#));

        for ev in [HookEvent::PermissionRequest, HookEvent::PreToolUse] {
            for d in [&ask, &deny] {
                let out = AdapterKind::ClaudeCode.format_decision(d, ev);
                assert!(!out.contains("allow"), "{ev:?}: {out}");
            }
        }
    }

    #[test]
    fn fallback_output_uses_ack_for_state_events() {
        let ask = ApprovalDecision::FallbackAsk {
            reason: "x".to_string(),
        };
        assert_eq!(
            AdapterKind::Antigravity.fallback_output(&ask, HookEvent::Stop),
            r#"{"decision":"stop"}"#
        );
        assert_eq!(AdapterKind::ClaudeCode.fallback_output(&ask, HookEvent::Stop), "{}");
        assert_eq!(
            AdapterKind::ClaudeCode.fallback_output(&ask, HookEvent::PermissionRequest),
            "{}"
        );
    }
}
