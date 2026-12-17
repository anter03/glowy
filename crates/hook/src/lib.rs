//! Core fail-safe execution engine for `glowy-hook`.

pub mod adapter;
pub mod platform;

pub use adapter::AdapterKind;
use glowy_protocol::{ApprovalDecision, ApprovalRequest, FallbackMode, HookEvent};
use serde::Serialize;
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Maximum bytes accepted on stdin (1 MiB) to guard against oversized payloads.
const MAX_STDIN_BYTES: u64 = 1024 * 1024;

/// Maximum raw stdin characters stored in a single debug log entry (16 KiB).
const MAX_LOG_STDIN_BYTES: usize = 16 * 1024;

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
    pub log_file: Option<PathBuf>,
}

impl Default for HookConfig {
    fn default() -> Self {
        Self {
            adapter: AdapterKind::Antigravity,
            event: HookEvent::PreToolUse,
            fallback: FallbackMode::ForceAsk,
            timeout: Duration::from_secs(86_340),
            prompt_mode: PromptMode::Pipe,
            pipe_endpoint: None,
            log_file: None,
        }
    }
}

/// Context recorded for a single opt-in diagnostic JSONL log line.
pub struct DebugLogContext<'a> {
    pub event: &'a str,
    pub cli_args: &'a [String],
    pub raw_stdin: &'a str,
    pub outcome: &'a str,
    pub stdout_json: &'a str,
    pub elapsed: Duration,
}

#[derive(Serialize)]
struct DebugLogRecord<'a> {
    ts_unix_ms: u128,
    pid: u32,
    event: &'a str,
    cli_args: &'a [String],
    stdin_len: usize,
    stdin_truncated: bool,
    raw_stdin: &'a str,
    outcome: &'a str,
    stdout_json: &'a str,
    elapsed_ms: u128,
}

/// Resolves the active diagnostic log file path, if opt-in logging is enabled via:
/// 1. `--log-file <path>` CLI flag,
/// 2. `GLOWY_HOOK_LOG` environment variable (set to `0` or `false` to force-disable), or
/// 3. `%LOCALAPPDATA%\Glowy\hook-debug.enabled` marker file (logs to `hook-debug.jsonl`).
pub fn resolve_log_file(cfg: &HookConfig) -> Option<PathBuf> {
    if let Some(ref path) = cfg.log_file {
        return Some(path.clone());
    }
    if let Some(env_val) = std::env::var_os("GLOWY_HOOK_LOG") {
        let s = env_val.to_string_lossy();
        let trimmed = s.trim();
        if trimmed.is_empty() || trimmed == "0" || trimmed.eq_ignore_ascii_case("false") {
            return None;
        }
        return Some(PathBuf::from(trimmed));
    }
    if let Some(local_app_data) = std::env::var_os("LOCALAPPDATA") {
        let glowy_dir = PathBuf::from(local_app_data).join("Glowy");
        if glowy_dir.join("hook-debug.enabled").exists() {
            return Some(glowy_dir.join("hook-debug.jsonl"));
        }
    }
    None
}

/// Best-effort JSONL diagnostic logger. Never panics or fails the hook.
pub fn append_debug_log(path: &Path, ctx: DebugLogContext<'_>) {
    let ts_unix_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);

    let (clipped_stdin, stdin_truncated) = truncate_utf8(ctx.raw_stdin, MAX_LOG_STDIN_BYTES);

    let record = DebugLogRecord {
        ts_unix_ms,
        pid: std::process::id(),
        event: ctx.event,
        cli_args: ctx.cli_args,
        stdin_len: ctx.raw_stdin.len(),
        stdin_truncated,
        raw_stdin: clipped_stdin,
        outcome: ctx.outcome,
        stdout_json: ctx.stdout_json,
        elapsed_ms: ctx.elapsed.as_millis(),
    };

    let Ok(mut line) = serde_json::to_string(&record) else {
        return;
    };
    line.push('\n');

    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            let _ = fs::create_dir_all(parent);
        }
    }
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = file.write_all(line.as_bytes());
    }
}

fn truncate_utf8(input: &str, max_bytes: usize) -> (&str, bool) {
    if input.len() <= max_bytes {
        return (input, false);
    }
    let mut end = max_bytes;
    while end > 0 && !input.is_char_boundary(end) {
        end -= 1;
    }
    (&input[..end], true)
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
                cfg.adapter = AdapterKind::parse_cli(value.as_ref())?;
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
            "--log-file" => {
                let value = iter
                    .next()
                    .ok_or_else(|| "missing value for --log-file".to_string())?;
                let trimmed = value.as_ref().trim();
                if trimmed.is_empty() {
                    return Err("empty value for --log-file".to_string());
                }
                cfg.log_file = Some(PathBuf::from(trimmed));
            }
            other => return Err(format!("unknown argument: {other}")),
        }
    }

    if !cfg.adapter.supports_event(cfg.event) {
        return Err(format!(
            "event {:?} is not supported by the {:?} adapter",
            cfg.event, cfg.adapter
        ));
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
    handle_state_hook_with_trace(raw_stdin, cfg).0
}

/// Same as `handle_state_hook`, also returning a diagnostic outcome summary.
pub fn handle_state_hook_with_trace(raw_stdin: &str, cfg: &HookConfig) -> (String, String) {
    let ack = cfg.adapter.ack_stdout(cfg.event).to_string();
    let mut event = match cfg.adapter.parse_state_event(raw_stdin, cfg.event) {
        Ok(ev) => ev,
        Err(err) => {
            return (ack, format!("state_parse_err: {err}"));
        }
    };
    if cfg.adapter.wants_host_pid() {
        attach_host_pid(&mut event.window_hint);
    }

    let summary = format!(
        "state={:?},session={},detail={}",
        event.state,
        event.session_id,
        event.detail.as_deref().unwrap_or("-")
    );

    if cfg.prompt_mode != PromptMode::Pipe {
        return (ack, format!("{summary} -> skipped_ipc(mode={:?})", cfg.prompt_mode));
    }

    let endpoint = match cfg
        .pipe_endpoint
        .clone()
        .or_else(|| glowy_ipc::default_endpoint().ok())
    {
        Some(ep) => ep,
        None => return (ack, format!("{summary} -> no_ipc_endpoint")),
    };

    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let res = glowy_ipc::send_state_event(&endpoint, &event);
        let _ = tx.send(res);
    });

    let ipc_trace = match rx.recv_timeout(cfg.timeout.min(Duration::from_secs(2))) {
        Ok(Ok(())) => "ipc_ok".to_string(),
        Ok(Err(err)) => format!("ipc_err: {err}"),
        Err(_) => "ipc_timeout".to_string(),
    };

    (ack, format!("{summary} -> {ipc_trace}"))
}

/// Evaluates a raw hook payload and returns a guaranteed-safe `ApprovalDecision`.
///
/// This function never returns `ApprovalDecision::Approve` on any error path.
pub fn handle_payload(raw_stdin: &str, cfg: &HookConfig) -> ApprovalDecision {
    handle_payload_with_trace(raw_stdin, cfg).0
}

/// Same as `handle_payload`, also returning a diagnostic outcome summary.
pub fn handle_payload_with_trace(raw_stdin: &str, cfg: &HookConfig) -> (ApprovalDecision, String) {
    let mut request = match cfg.adapter.parse_approval_request(raw_stdin, cfg.event) {
        Ok(req) => req,
        Err(err) => {
            let msg = format!("Glowy rejected invalid hook payload: {err}");
            return (cfg.fallback.to_decision(msg), format!("parse_err: {err}"));
        }
    };
    if cfg.adapter.wants_host_pid() {
        attach_host_pid(&mut request.window_hint);
    }

    let meta = format!("tool={},session={}", request.tool_name, request.session_id);
    let decision = request_decision_with_timeout(request, cfg);
    let trace = format!("{meta} -> {decision:?}");
    (decision, trace)
}

/// Serializes the decision for the configured agent adapter and gatekeeper event.
pub fn format_output(decision: &ApprovalDecision, adapter: AdapterKind, event: HookEvent) -> String {
    adapter.format_decision(decision, event)
}

/// Best-effort: records the PID of the nearest ancestor process that owns a
/// visible top-level window (terminal, IDE, or desktop app hosting the agent)
/// so Glowy can focus the exact host window. Never fails the hook.
fn attach_host_pid(hint: &mut Option<glowy_protocol::WindowHint>) {
    let found = std::panic::catch_unwind(platform::find_host_window_pid)
        .ok()
        .flatten();
    if let Some(pid) = found {
        hint.get_or_insert_with(Default::default).host_pid = Some(pid);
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
            "cwd": "C:\\workspace\\glowy",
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
        let json = format_output(&decision, cfg.adapter, cfg.event);
        assert!(json.contains(r#""decision":"force_ask""#));
    }

    fn claude_permission_payload() -> &'static str {
        r#"{
            "session_id": "sess-1",
            "cwd": "C:\\workspace\\glowy",
            "hook_event_name": "PermissionRequest",
            "tool_name": "Bash",
            "tool_input": { "command": "cargo test" }
        }"#
    }

    fn claude_cfg() -> HookConfig {
        HookConfig {
            adapter: AdapterKind::ClaudeCode,
            event: HookEvent::PermissionRequest,
            prompt_mode: PromptMode::None,
            ..HookConfig::default()
        }
    }

    #[test]
    fn claude_unreachable_ui_defers_to_native_dialog() {
        let cfg = claude_cfg();
        let decision = handle_payload(claude_permission_payload(), &cfg);
        assert!(matches!(decision, ApprovalDecision::FallbackAsk { .. }));
        assert_eq!(format_output(&decision, cfg.adapter, cfg.event), "{}");
    }

    #[test]
    fn claude_invalid_payload_with_deny_fallback_denies() {
        let cfg = HookConfig {
            fallback: FallbackMode::Deny,
            ..claude_cfg()
        };
        let decision = handle_payload("{broken", &cfg);
        assert!(matches!(decision, ApprovalDecision::Deny { .. }));
        let out = format_output(&decision, cfg.adapter, cfg.event);
        assert!(out.contains(r#""behavior":"deny""#), "{out}");
    }

    #[test]
    fn claude_timeout_never_allows() {
        let cfg = HookConfig {
            timeout: Duration::from_millis(50),
            prompt_mode: PromptMode::Hang,
            ..claude_cfg()
        };
        let decision = handle_payload(claude_permission_payload(), &cfg);
        assert!(matches!(decision, ApprovalDecision::FallbackAsk { .. }));
        assert!(!format_output(&decision, cfg.adapter, cfg.event).contains("allow"));
    }

    #[test]
    fn claude_state_hooks_always_ack_with_empty_object() {
        let cfg = HookConfig {
            event: HookEvent::Stop,
            ..claude_cfg()
        };
        let (out, trace) = handle_state_hook_with_trace(
            r#"{"session_id":"sess-1","hook_event_name":"Stop"}"#,
            &cfg,
        );
        assert_eq!(out, "{}");
        assert!(trace.contains("Done"), "{trace}");
        let (out, _) = handle_state_hook_with_trace("{garbage", &cfg);
        assert_eq!(out, "{}");
    }

    #[test]
    fn parse_args_rejects_events_unsupported_by_the_adapter() {
        let ok = parse_args([
            "glowy-hook",
            "--agent",
            "claude-code",
            "--event",
            "PermissionRequest",
        ]);
        assert!(ok.is_ok());
        let wrong = parse_args(["glowy-hook", "--agent", "antigravity", "--event", "PermissionRequest"]);
        assert!(wrong.is_err());
        let wrong = parse_args(["glowy-hook", "--agent", "claude-code", "--event", "PreInvocation"]);
        assert!(wrong.is_err());
    }

    #[test]
    fn bounded_stdin_rejects_oversized_input() {
        let oversized = vec![b'a'; (MAX_STDIN_BYTES as usize) + 10];
        let result = read_bounded_stdin(oversized.as_slice());
        assert!(result.is_err());
    }
}
