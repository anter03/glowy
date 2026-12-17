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
}

impl AdapterKind {
    /// Parses a `--agent` CLI value (case-insensitive).
    pub fn parse_cli(value: &str) -> Result<Self, String> {
        match value.trim().to_ascii_lowercase().as_str() {
            "antigravity" => Ok(Self::Antigravity),
            other => Err(format!("unsupported agent adapter: {other}")),
        }
    }

    /// Best-effort detection of the `--agent` value from raw CLI arguments.
    ///
    /// Used before (or without) full argument parsing, e.g. for panic and
    /// invalid-argument fallbacks, so a fail-safe decision is always serialized
    /// in the calling agent's format. Never fails: unknown or missing values
    /// resolve to the default adapter. The last `--agent` occurrence wins, to
    /// mirror `parse_args`.
    pub fn sniff_from_args<S: AsRef<str>>(args: &[S]) -> Self {
        args.iter()
            .rposition(|a| a.as_ref() == "--agent")
            .and_then(|i| args.get(i + 1))
            .and_then(|v| Self::parse_cli(v.as_ref()).ok())
            .unwrap_or_default()
    }

    /// Parses the agent's gatekeeper payload into a neutral `ApprovalRequest`.
    pub fn parse_approval_request(self, raw_stdin: &str) -> Result<ApprovalRequest, String> {
        match self {
            Self::Antigravity => {
                glowy_adapter_antigravity::parse_pre_tool_use(raw_stdin).map_err(|e| e.to_string())
            }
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
        }
    }

    /// Serializes a gatekeeper decision in the agent's strict `stdout` format.
    pub fn format_decision(self, decision: &ApprovalDecision) -> String {
        match self {
            Self::Antigravity => {
                glowy_adapter_antigravity::serialize_pre_tool_use_decision(decision)
            }
        }
    }

    /// Safe acknowledgement written to `stdout` for non-gatekeeper lifecycle hooks.
    pub fn ack_stdout(self, event: HookEvent) -> &'static str {
        match self {
            Self::Antigravity => glowy_adapter_antigravity::ack_stdout(event),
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
        assert!(AdapterKind::parse_cli("unknown-agent").is_err());
    }

    #[test]
    fn sniffs_agent_from_raw_args_without_failing() {
        let args = ["glowy-hook", "--agent", "antigravity", "--event", "Stop"];
        assert_eq!(AdapterKind::sniff_from_args(&args), AdapterKind::Antigravity);

        let missing_value = ["glowy-hook", "--agent"];
        assert_eq!(AdapterKind::sniff_from_args(&missing_value), AdapterKind::default());

        let unknown = ["glowy-hook", "--agent", "nope"];
        assert_eq!(AdapterKind::sniff_from_args(&unknown), AdapterKind::default());

        let empty: [&str; 0] = [];
        assert_eq!(AdapterKind::sniff_from_args(&empty), AdapterKind::default());
    }

    #[test]
    fn fallback_decisions_never_serialize_as_allow() {
        let ask = AdapterKind::Antigravity.format_decision(&ApprovalDecision::FallbackAsk {
            reason: "x".to_string(),
        });
        assert!(ask.contains(r#""decision":"force_ask""#));
        let deny = AdapterKind::Antigravity.format_decision(&ApprovalDecision::Deny {
            reason: "x".to_string(),
        });
        assert!(deny.contains(r#""decision":"deny""#));
    }
}
