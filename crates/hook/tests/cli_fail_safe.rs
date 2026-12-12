//! End-to-end process tests for `glowy-hook` fail-safe guarantees.
//!
//! Every error case must exit with status code 0 and emit valid strict JSON
//! with `decision` set to `force_ask` or `deny` (never `allow`).

use std::io::Write;
use std::process::{Command, Stdio};
use std::time::Instant;

fn run_hook(args: &[&str], stdin_data: &str) -> (i32, String) {
    let bin = env!("CARGO_BIN_EXE_glowy-hook");
    let mut child = Command::new(bin)
        .args(args)
        .env("GLOWY_HOOK_LOG", "0")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("failed to spawn glowy-hook");

    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(stdin_data.as_bytes());
    }

    let output = child.wait_with_output().expect("failed to wait for child");
    let code = output.status.code().unwrap_or(-1);
    let stdout = String::from_utf8(output.stdout).expect("stdout must be UTF-8");
    (code, stdout.trim().to_string())
}

fn valid_payload() -> &'static str {
    r#"{
        "conversationId": "conv-e2e-1",
        "cwd": "C:\\Users\\anton\\Documents\\GitHub\\glowy",
        "hookEventName": "PreToolUse",
        "toolCall": {
            "id": "toolu_e2e_1",
            "name": "run_command",
            "args": {
                "CommandLine": "git status",
                "toolSummary": "Check git status"
            }
        }
    }"#
}

#[test]
fn empty_stdin_returns_exit_0_and_force_ask() {
    let (code, out) = run_hook(&["--prompt-mode", "none"], "");
    assert_eq!(code, 0);
    assert!(out.contains(r#""decision":"force_ask""#), "got: {out}");
    assert!(!out.contains(r#""decision":"allow""#));
}

#[test]
fn invalid_json_returns_exit_0_and_force_ask() {
    let (code, out) = run_hook(&["--prompt-mode", "none"], "{not-json");
    assert_eq!(code, 0);
    assert!(out.contains(r#""decision":"force_ask""#), "got: {out}");
}

#[test]
fn missing_command_returns_exit_0_and_deny_when_configured() {
    let payload = r#"{
        "conversationId": "conv-1",
        "cwd": "C:\\work",
        "toolCall": { "name": "run_command", "args": {} }
    }"#;
    let (code, out) = run_hook(&["--prompt-mode", "none", "--fallback", "deny"], payload);
    assert_eq!(code, 0);
    assert!(out.contains(r#""decision":"deny""#), "got: {out}");
}

#[test]
fn unknown_cli_flag_returns_exit_0_and_force_ask() {
    let (code, out) = run_hook(&["--unknown-flag"], valid_payload());
    assert_eq!(code, 0);
    assert!(out.contains(r#""decision":"force_ask""#), "got: {out}");
}

#[test]
fn unreachable_ui_returns_force_ask_by_default_and_deny_if_requested() {
    let (code1, out1) = run_hook(&["--prompt-mode", "none"], valid_payload());
    assert_eq!(code1, 0);
    assert!(out1.contains(r#""decision":"force_ask""#), "got: {out1}");

    let (code2, out2) = run_hook(&["--prompt-mode", "none", "--fallback", "deny"], valid_payload());
    assert_eq!(code2, 0);
    assert!(out2.contains(r#""decision":"deny""#), "got: {out2}");
}

#[test]
fn internal_timeout_exits_promptly_with_exit_0_and_force_ask() {
    let start = Instant::now();
    let (code, out) = run_hook(&["--prompt-mode", "hang", "--timeout-ms", "150"], valid_payload());
    let elapsed = start.elapsed();

    assert_eq!(code, 0);
    assert!(out.contains(r#""decision":"force_ask""#), "got: {out}");
    assert!(
        elapsed.as_secs() < 3,
        "hook took too long to time out: {elapsed:?}"
    );
}

#[cfg(windows)]
#[test]
fn pipe_mode_roundtrip_and_closed_app_fallback() {
    use glowy_protocol::{ApprovalDecision, IpcRequest, IpcResponse};
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let missing_pipe = format!(r"\\.\pipe\glowy-e2e-missing-{}-{nanos}", std::process::id());
    let (code, out) = run_hook(&["--prompt-mode", "pipe", "--pipe", &missing_pipe], valid_payload());
    assert_eq!(code, 0);
    assert!(out.contains(r#""decision":"force_ask""#), "got: {out}");

    let live_pipe = format!(r"\\.\pipe\glowy-e2e-live-{}-{nanos}", std::process::id());
    let server_pipe = live_pipe.clone();
    std::thread::spawn(move || {
        let _ = glowy_ipc::serve_forever(&server_pipe, |msg| match msg {
            IpcRequest::Approval(req) => {
                if req.command == "git status" {
                    IpcResponse::Decision(ApprovalDecision::Approve)
                } else {
                    IpcResponse::Decision(ApprovalDecision::Deny {
                        reason: "Blocked by test server".to_string(),
                    })
                }
            }
            IpcRequest::State(_) => IpcResponse::Ack,
        });
    });

    std::thread::sleep(Duration::from_millis(100));

    let (code_ok, out_ok) = run_hook(&["--prompt-mode", "pipe", "--pipe", &live_pipe], valid_payload());
    assert_eq!(code_ok, 0);
    assert_eq!(out_ok, r#"{"decision":"allow"}"#);

    // State event hook should exit 0 with `{}` (or `{"decision":"stop"}` for Stop).
    let pre_inv = r#"{"conversationId":"conv-e2e-1","hookEventName":"PreInvocation","invocationNum":0}"#;
    let (code_st, out_st) = run_hook(
        &["--event", "PreInvocation", "--pipe", &live_pipe],
        pre_inv,
    );
    assert_eq!(code_st, 0);
    assert_eq!(out_st, "{}");

    let stop_payload = r#"{"conversationId":"conv-e2e-1","hookEventName":"Stop","terminationReason":"NO_TOOL_CALL","fullyIdle":true}"#;
    let (code_stop, out_stop) = run_hook(
        &["--event", "Stop", "--pipe", &missing_pipe],
        stop_payload,
    );
    assert_eq!(code_stop, 0);
    assert_eq!(out_stop, r#"{"decision":"stop"}"#);
}

#[test]
fn opt_in_debug_log_writes_jsonl_only_when_requested() {
    let dir = std::env::temp_dir().join(format!("glowy-hook-log-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let log_path = dir.join("hook-debug.jsonl");
    let log_str = log_path.to_str().unwrap();

    // Without `--log-file`, no log directory or file is created.
    let (code0, _) = run_hook(&["--prompt-mode", "none"], valid_payload());
    assert_eq!(code0, 0);
    assert!(!log_path.exists());

    // With `--log-file`, both PreToolUse and Stop append valid JSONL entries.
    let (code1, out1) = run_hook(
        &["--prompt-mode", "none", "--log-file", log_str],
        valid_payload(),
    );
    assert_eq!(code1, 0);
    assert!(out1.contains(r#""decision":"force_ask""#));

    let stop_payload =
        r#"{"conversationId":"conv-e2e-1","hookEventName":"Stop","terminationReason":"NO_TOOL_CALL","fullyIdle":true}"#;
    let (code2, out2) = run_hook(
        &["--event", "Stop", "--prompt-mode", "none", "--log-file", log_str],
        stop_payload,
    );
    assert_eq!(code2, 0);
    assert_eq!(out2, r#"{"decision":"stop"}"#);

    let contents = std::fs::read_to_string(&log_path).expect("log file should exist");
    let lines: Vec<&str> = contents.lines().collect();
    assert_eq!(lines.len(), 2);
    assert!(lines[0].contains(r#""event":"PreToolUse""#));
    assert!(lines[0].contains(r#""tool=run_command"#));
    assert!(lines[1].contains(r#""event":"Stop""#));
    assert!(lines[1].contains(r#""state=Done"#));

    let _ = std::fs::remove_dir_all(&dir);
}
