//! Read-only health inspection of Glowy's Claude Code hooks.
//!
//! Claude Code keeps user hooks in `~/.claude/settings.json` (or
//! `%CLAUDE_CONFIG_DIR%\settings.json`). Glowy's handlers are recognized by a
//! `command` pointing to `glowy-hook.exe`, mirroring `scripts/glowy-claude-hooks.ps1`.

use crate::HookHealthStatus;
use serde_json::Value;
use std::path::PathBuf;

/// Resolves Claude Code's user settings file.
pub fn claude_settings_path() -> PathBuf {
    if let Some(dir) = std::env::var_os("CLAUDE_CONFIG_DIR").filter(|d| !d.is_empty()) {
        return PathBuf::from(dir).join("settings.json");
    }
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(|h| PathBuf::from(h).join(".claude").join("settings.json"))
        .unwrap_or_else(|| PathBuf::from("settings.json"))
}

/// Inspects the user's Claude Code settings for Glowy's `PermissionRequest` gate.
pub fn inspect_claude_code_hook_status() -> HookHealthStatus {
    let path = claude_settings_path();
    let raw = std::fs::read_to_string(&path).ok();
    status_from_settings(path.to_string_lossy().to_string(), raw.as_deref())
}

fn is_glowy_handler(handler: &Value) -> bool {
    handler
        .get("command")
        .and_then(Value::as_str)
        .is_some_and(|c| c.to_ascii_lowercase().contains("glowy-hook"))
}

/// Pure status computation from the raw settings text (`None` = unreadable).
///
/// `enabled` is `false` when `disableAllHooks` is set; `conflicting_hooks`
/// lists other `PermissionRequest` handlers that could answer before Glowy.
pub(crate) fn status_from_settings(hooks_path: String, raw: Option<&str>) -> HookHealthStatus {
    let mut status = HookHealthStatus {
        hooks_path,
        installed: false,
        enabled: false,
        matcher: None,
        timeout_secs: None,
        conflicting_hooks: Vec::new(),
    };

    let Some(root) = raw
        .map(|r| r.trim_start_matches('\u{feff}'))
        .and_then(|r| serde_json::from_str::<Value>(r).ok())
    else {
        return status;
    };

    let all_hooks_disabled = root
        .get("disableAllHooks")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let groups = root
        .get("hooks")
        .and_then(|h| h.get("PermissionRequest"))
        .and_then(Value::as_array);

    for group in groups.into_iter().flatten() {
        let handlers = group.get("hooks").and_then(Value::as_array);
        for handler in handlers.into_iter().flatten() {
            if is_glowy_handler(handler) {
                if !status.installed {
                    status.installed = true;
                    let matcher = group
                        .get("matcher")
                        .and_then(Value::as_str)
                        .filter(|m| !m.is_empty())
                        .unwrap_or("*");
                    status.matcher = Some(matcher.to_string());
                    status.timeout_secs = handler.get("timeout").and_then(Value::as_u64);
                }
            } else {
                let label = handler
                    .get("command")
                    .or_else(|| handler.get("url"))
                    .and_then(Value::as_str)
                    .unwrap_or("(unnamed handler)");
                status.conflicting_hooks.push(label.to_string());
            }
        }
    }

    status.enabled = status.installed && !all_hooks_disabled;
    status
}

#[cfg(test)]
mod tests {
    use super::*;

    const INSTALLED: &str = r#"{
        "model": "opus",
        "hooks": {
            "PermissionRequest": [
                { "matcher": "Edit", "hooks": [ { "type": "command", "command": "other-gate.exe" } ] },
                { "matcher": "*", "hooks": [ {
                    "type": "command",
                    "command": "C:\\Users\\me\\AppData\\Local\\Glowy\\bin\\glowy-hook.exe",
                    "args": ["--agent", "claude-code", "--event", "PermissionRequest"],
                    "timeout": 86400
                } ] }
            ]
        }
    }"#;

    #[test]
    fn detects_installed_gate_and_conflicts() {
        let st = status_from_settings("p".to_string(), Some(INSTALLED));
        assert!(st.installed);
        assert!(st.enabled);
        assert_eq!(st.matcher.as_deref(), Some("*"));
        assert_eq!(st.timeout_secs, Some(86400));
        assert_eq!(st.conflicting_hooks, vec!["other-gate.exe".to_string()]);
    }

    #[test]
    fn disable_all_hooks_marks_installed_but_disabled() {
        let raw = INSTALLED.replacen("\"model\"", "\"disableAllHooks\": true, \"model\"", 1);
        let st = status_from_settings("p".to_string(), Some(&raw));
        assert!(st.installed);
        assert!(!st.enabled);
    }

    #[test]
    fn missing_or_invalid_settings_report_not_installed() {
        for raw in [None, Some(""), Some("{not json"), Some("{}"), Some(r#"{"hooks":{}}"#)] {
            let st = status_from_settings("p".to_string(), raw);
            assert!(!st.installed, "{raw:?}");
            assert!(!st.enabled, "{raw:?}");
            assert!(st.conflicting_hooks.is_empty(), "{raw:?}");
        }
    }

    #[test]
    fn tolerates_utf8_bom() {
        let raw = format!("\u{feff}{INSTALLED}");
        assert!(status_from_settings("p".to_string(), Some(&raw)).installed);
    }
}
