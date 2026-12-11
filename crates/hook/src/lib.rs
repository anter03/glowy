//! Core fail-safe execution engine for `glowy-hook`.

pub mod platform;

use glowy_adapter_antigravity::{
    parse_pre_tool_use, parse_state_event, serialize_pre_tool_use_decision, HookEvent,
};
use glowy_protocol::{ApprovalDecision, ApprovalRequest, FallbackMode};
use std::io::Read;
use std::sync::mpsc;
use std::time::Duration;

/// Maximum bytes accepted on stdin (1 MiB) to guard against oversized payloads.
const MAX_STDIN_BYTES: u64 = 1024 * 1024;

/// Supported agent adapters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdapterKind {
    Antigravity,
}

/// How the hook obtains a decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PromptMode {
    /// Local Windows Named Pipe to the running Glowy desktop app (default from Milestone 2).
    Pipe,
    /// Interactive Windows console prompt (Milestone 1 fallback / debug).
    Console,
    /// Simulates Glowy being closed/unreachable (always returns fallback decision).
    None,
    /// Simulates a hung UI to verify the internal timeout guard.
    Hang,
}

/// Runtime configuration parsed from CLI flags.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookConfig {
    pub adapter: AdapterKind,
    pub event: HookEvent,
    pub fallback: FallbackMode,
    pub timeout: Duration,
    pub prompt_mode: PromptMode,
    pub pipe_endpoint: Option<String>,
}

impl Default for HookConfig {
    fn default() -> Self {
        Self {
            adapter: AdapterKind::Antigravity,
            event: HookEvent::PreToolUse,
            fallback: FallbackMode::ForceAsk,
            timeout: Duration::from_secs(110),
            prompt_mode: PromptMode::Pipe,
            pipe_endpoint: None,
        }
    }
}

/// Parses CLI arguments. Unknown flags return an error so the caller can fail safe.
pub fn parse_args<I, S>(args: I) -> Result<HookConfig, String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut cfg = HookConfig::default();
    let mut iter = args.into_iter().skip(1);

    while let Some(arg) = iter.next() {
        match arg.as_ref() {
            "--agent" => {
                let value = iter
                    .next()
                    .ok_or_else(|| "missing value for --agent".to_string())?;
                match value.as_ref().to_ascii_lowercase().as_str() {
                    "antigravity" => cfg.adapter = AdapterKind::Antigravity,
                    other => return Err(format!("unsupported agent adapter: {other}")),
                }
            }
            "--event" => {
                let value = iter
                    .next()
                    .ok_or_else(|| "missing value for --event".to_string())?;
                cfg.event = HookEvent::parse_cli(value.as_ref())?;
            }
            "--fallback" => {
                let value = iter
                    .next()
                    .ok_or_else(|| "missing value for --fallback".to_string())?;
                match value.as_ref().to_ascii_lowercase().as_str() {
                    "force-ask" | "force_ask" => cfg.fallback = FallbackMode::ForceAsk,
                    "deny" => cfg.fallback = FallbackMode::Deny,
                    other => return Err(format!("unsupported fallback mode: {other}")),
                }
            }
            "--timeout-secs" => {
                let value = iter
                    .next()
                    .ok_or_else(|| "missing value for --timeout-secs".to_string())?;
                let secs: u64 = value
                    .as_ref()
                    .parse()
                    .map_err(|_| format!("invalid --timeout-secs value: {}", value.as_ref()))?;
                cfg.timeout = Duration::from_secs(secs);
            }
            "--timeout-ms" => {
                let value = iter
                    .next()
                    .ok_or_else(|| "missing value for --timeout-ms".to_string())?;
                let ms: u64 = value
                    .as_ref()
                    .parse()
                    .map_err(|_| format!("invalid --timeout-ms value: {}", value.as_ref()))?;
                cfg.timeout = Duration::from_millis(ms);
            }
            "--prompt-mode" => {
                let value = iter
                    .next()
                    .ok_or_else(|| "missing value for --prompt-mode".to_string())?;
                match value.as_ref().to_ascii_lowercase().as_str() {
                    "pipe" | "auto" => cfg.prompt_mode = PromptMode::Pipe,
                    "console" => cfg.prompt_mode = PromptMode::Console,
                    "none" => cfg.prompt_mode = PromptMode::None,
                    "hang" => cfg.prompt_mode = PromptMode::Hang,
                    other => return Err(format!("unsupported --prompt-mode value: {other}")),
                }
            }
            "--pipe" => {
                let value = iter
                    .next()
                    .ok_or_else(|| "missing value for --pipe".to_string())?;
                cfg.pipe_endpoint = Some(value.as_ref().to_string());
            }
            other => return Err(format!("unknown argument: {other}")),
        }
    }

    Ok(cfg)
}

/// Reads stdin up to `MAX_STDIN_BYTES`.
pub fn read_bounded_stdin<R: Read>(reader: R) -> Result<String, String> {
    let mut buf = String::new();
    let mut limited = reader.take(MAX_STDIN_BYTES + 1);
    limited
        .read_to_string(&mut buf)
        .map_err(|e| format!("failed to read hook stdin: {e}"))?;
    if buf.len() as u64 > MAX_STDIN_BYTES {
        return Err("hook stdin payload exceeded 1 MiB safety limit".to_string());
    }
    Ok(buf)
}

/// Handles non-gatekeeper lifecycle hooks (`SessionStart`, `PreInvocation`,
/// `PostToolUse`, `Stop`) by forwarding a `StateEvent` to Glowy if running.
///
/// Always returns the adapter's safe ack JSON so a closed Glowy app never
/// slows down or blocks the agent.
pub fn handle_state_hook(raw_stdin: &str, cfg: &HookConfig) -> String {
    if let Ok(event) = parse_state_event(raw_stdin, cfg.event) {
        if cfg.prompt_mode == PromptMode::Pipe {
            let endpoint = cfg
                .pipe_endpoint
                .clone()
                .or_else(|| glowy_ipc::default_endpoint().ok());
            if let Some(ep) = endpoint {
                let (tx, rx) = mpsc::channel();
                std::thread::spawn(move || {
                    let _ = glowy_ipc::send_state_event(&ep, &event);
                    let _ = tx.send(());
                });
                let _ = rx.recv_timeout(cfg.timeout.min(Duration::from_secs(2)));
            }
        }
    }
    cfg.event.ack_stdout().to_string()
}

/// Evaluates a raw hook payload and returns a guaranteed-safe `ApprovalDecision`.
///
/// This function never returns `ApprovalDecision::Approve` on any error path.
pub fn handle_payload(raw_stdin: &str, cfg: &HookConfig) -> ApprovalDecision {
    let request = match cfg.adapter {
        AdapterKind::Antigravity => match parse_pre_tool_use(raw_stdin) {
            Ok(req) => req,
            Err(err) => {
                return cfg
                    .fallback
                    .to_decision(format!("Glowy rejected invalid hook payload: {err}"));
            }
        },
    };

    request_decision_with_timeout(request, cfg)
}

/// Serializes the decision for the configured agent adapter.
pub fn format_output(decision: &ApprovalDecision, adapter: AdapterKind) -> String {
    match adapter {
        AdapterKind::Antigravity => serialize_pre_tool_use_decision(decision),
    }
}

fn request_decision_with_timeout(request: ApprovalRequest, cfg: &HookConfig) -> ApprovalDecision {
    match cfg.prompt_mode {
        PromptMode::Pipe => {
            let endpoint = match cfg.pipe_endpoint.clone() {
                Some(ep) => ep,
                None => match glowy_ipc::default_endpoint() {
                    Ok(ep) => ep,
                    Err(err) => {
                        return cfg
                            .fallback
                            .to_decision(format!("Glowy IPC endpoint error: {err}"));
                    }
                },
            };

            let (tx, rx) = mpsc::channel();
            std::thread::spawn(move || {
                let result = std::panic::catch_unwind(|| glowy_ipc::send_request(&endpoint, &request))
                    .unwrap_or_else(|_| {
                        Err(glowy_ipc::IpcError::Platform(
                            "panic inside IPC client".to_string(),
                        ))
                    });
                let _ = tx.send(result);
            });

            match rx.recv_timeout(cfg.timeout) {
                Ok(Ok(decision)) => decision,
                Ok(Err(err)) => cfg.fallback.to_decision(err.to_string()),
                Err(_) => cfg.fallback.to_decision(format!(
                    "Glowy approval timed out after {}s",
                    cfg.timeout.as_secs()
                )),
            }
        }
        PromptMode::None => cfg
            .fallback
            .to_decision("Glowy UI is not connected (prompt-mode=none)"),
        PromptMode::Hang => {
            let (_tx, rx) = mpsc::channel::<Result<ApprovalDecision, String>>();
            match rx.recv_timeout(cfg.timeout) {
                Ok(Ok(decision)) => decision,
                Ok(Err(err)) => cfg.fallback.to_decision(format!("Glowy prompt error: {err}")),
                Err(_) => cfg.fallback.to_decision(format!(
                    "Glowy approval timed out after {}ms",
                    cfg.timeout.as_millis()
                )),
            }
        }
        PromptMode::Console => {
            let (tx, rx) = mpsc::channel();
            std::thread::spawn(move || {
                let result = std::panic::catch_unwind(|| platform::prompt_user_in_console(&request))
                    .unwrap_or_else(|_| Err("panic inside console prompt".to_string()));
                let _ = tx.send(result);
            });

            match rx.recv_timeout(cfg.timeout) {
                Ok(Ok(decision)) => decision,
                Ok(Err(err)) => cfg.fallback.to_decision(format!("Glowy prompt error: {err}")),
                Err(_) => cfg.fallback.to_decision(format!(
                    "Glowy approval timed out after {}s",
                    cfg.timeout.as_secs()
                )),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid_payload() -> &'static str {
        r#"{
            "conversationId": "conv-42",
            "cwd": "C:\\Users\\anton\\Documents\\GitHub\\glowy",
            "hookEventName": "PreToolUse",
            "toolCall": {
                "id": "toolu_42",
                "name": "run_command",
                "args": {
                    "CommandLine": "cargo test"
                }
            }
        }"#
    }

    #[test]
    fn invalid_json_falls_back_to_force_ask_by_default() {
        let cfg = HookConfig {
            prompt_mode: PromptMode::None,
            ..HookConfig::default()
        };
        let decision = handle_payload("{broken json", &cfg);
        assert!(matches!(decision, ApprovalDecision::FallbackAsk { .. }));
    }

    #[test]
    fn empty_stdin_falls_back_to_deny_when_configured() {
        let cfg = HookConfig {
            fallback: FallbackMode::Deny,
            prompt_mode: PromptMode::None,
            ..HookConfig::default()
        };
        let decision = handle_payload("", &cfg);
        assert!(matches!(decision, ApprovalDecision::Deny { .. }));
    }

    #[test]
    fn unreachable_ui_never_approves() {
        let cfg = HookConfig {
            prompt_mode: PromptMode::None,
            ..HookConfig::default()
        };
        let decision = handle_payload(valid_payload(), &cfg);
        assert!(matches!(decision, ApprovalDecision::FallbackAsk { .. }));
    }

    #[test]
    fn internal_timeout_returns_safe_fallback() {
        let cfg = HookConfig {
            timeout: Duration::from_millis(50),
            prompt_mode: PromptMode::Hang,
            ..HookConfig::default()
        };
        let decision = handle_payload(valid_payload(), &cfg);
        assert!(matches!(decision, ApprovalDecision::FallbackAsk { .. }));
        let json = format_output(&decision, cfg.adapter);
        assert!(json.contains(r#""decision":"force_ask""#));
    }

    #[test]
    fn bounded_stdin_rejects_oversized_input() {
        let oversized = vec![b'a'; (MAX_STDIN_BYTES as usize) + 10];
        let result = read_bounded_stdin(oversized.as_slice());
        assert!(result.is_err());
    }
}
