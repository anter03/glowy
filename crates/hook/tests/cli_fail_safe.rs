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
