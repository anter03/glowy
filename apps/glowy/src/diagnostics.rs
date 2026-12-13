//! Integrated opt-in hook diagnostics (`hook-debug.enabled` + `hook-debug.jsonl`).
//!
//! Manages the local marker file and parses the latest N JSONL records written by
//! `glowy-hook` so users can inspect live hook behavior directly from Settings -> Status.

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

pub const DEFAULT_DEBUG_LOG_LIMIT: usize = 15;
const MARKER_FILE_NAME: &str = "hook-debug.enabled";
const LOG_FILE_NAME: &str = "hook-debug.jsonl";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HookDebugEntry {
    pub ts_unix_ms: u64,
    pub event: String,
    pub outcome: String,
    pub stdout_json: String,
    pub elapsed_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HookDebugStatus {
    pub enabled: bool,
    pub log_path: String,
    pub log_exists: bool,
    pub log_size_bytes: u64,
    pub total_lines: usize,
    pub entries: Vec<HookDebugEntry>,
}

#[derive(Deserialize)]
struct RawHookDebugRecord {
    #[serde(default)]
    ts_unix_ms: u64,
    #[serde(default)]
    event: String,
    #[serde(default)]
    outcome: String,
    #[serde(default)]
    stdout_json: String,
    #[serde(default)]
    elapsed_ms: u64,
}

/// Resolves the per-user Glowy data directory (`%LOCALAPPDATA%\Glowy` on Windows),
/// matching `glowy-hook::resolve_log_file`.
pub fn default_glowy_data_dir(config_path: &Path) -> PathBuf {
    if let Some(local_app_data) = std::env::var_os("LOCALAPPDATA") {
        return PathBuf::from(local_app_data).join("Glowy");
    }
    config_path
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn inspect_hook_debug_in_dir(dir: &Path, limit: usize) -> HookDebugStatus {
    let marker_path = dir.join(MARKER_FILE_NAME);
    let log_path = dir.join(LOG_FILE_NAME);
    let enabled = marker_path.exists();
    let log_meta = fs::metadata(&log_path).ok();
    let log_exists = log_meta.is_some();
    let log_size_bytes = log_meta.map(|m| m.len()).unwrap_or(0);

    let max_entries = limit.clamp(1, 100);
    let mut total_lines = 0usize;
    let mut entries = Vec::new();

    if let Ok(raw) = fs::read_to_string(&log_path) {
        let non_empty: Vec<&str> = raw.lines().filter(|l| !l.trim().is_empty()).collect();
        total_lines = non_empty.len();

        // Collect the newest `max_entries` valid JSONL lines (newest first).
        for line in non_empty.iter().rev() {
            if entries.len() >= max_entries {
                break;
            }
            if let Ok(rec) = serde_json::from_str::<RawHookDebugRecord>(line) {
                entries.push(HookDebugEntry {
                    ts_unix_ms: rec.ts_unix_ms,
                    event: rec.event,
                    outcome: rec.outcome,
                    stdout_json: rec.stdout_json,
                    elapsed_ms: rec.elapsed_ms,
                });
            }
        }
    }

    HookDebugStatus {
        enabled,
        log_path: log_path.to_string_lossy().to_string(),
        log_exists,
        log_size_bytes,
        total_lines,
        entries,
    }
}

pub fn set_hook_debug_enabled_in_dir(
    dir: &Path,
    enabled: bool,
    limit: usize,
) -> Result<HookDebugStatus, String> {
    let marker_path = dir.join(MARKER_FILE_NAME);
    if enabled {
        fs::create_dir_all(dir)
            .map_err(|e| format!("failed to create Glowy data directory: {e}"))?;
        fs::write(&marker_path, b"enabled\n")
            .map_err(|e| format!("failed to enable hook debug logging: {e}"))?;
    } else if marker_path.exists() {
        fs::remove_file(&marker_path)
            .map_err(|e| format!("failed to disable hook debug logging: {e}"))?;
    }
    Ok(inspect_hook_debug_in_dir(dir, limit))
}

pub fn clear_hook_debug_log_in_dir(dir: &Path, limit: usize) -> Result<HookDebugStatus, String> {
    let log_path = dir.join(LOG_FILE_NAME);
    if log_path.exists() {
        fs::remove_file(&log_path)
            .map_err(|e| format!("failed to clear hook debug log: {e}"))?;
    }
    Ok(inspect_hook_debug_in_dir(dir, limit))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggles_marker_parses_latest_entries_and_clears_log() {
        let dir = std::env::temp_dir().join(format!("glowy-diag-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let initial = inspect_hook_debug_in_dir(&dir, 15);
        assert!(!initial.enabled);
        assert!(!initial.log_exists);
        assert!(initial.entries.is_empty());

        let enabled = set_hook_debug_enabled_in_dir(&dir, true, 15).unwrap();
        assert!(enabled.enabled);
        assert!(dir.join(MARKER_FILE_NAME).exists());

        // Write 20 JSONL lines plus one malformed line.
        let mut lines = String::new();
        for i in 1..=20u64 {
            lines.push_str(&format!(
                r#"{{"ts_unix_ms":{},"event":"PreToolUse","outcome":"ok-{}","stdout_json":"{{\"decision\":\"allow\"}}","elapsed_ms":{}}}"#,
                1_700_000_000_000 + i,
                i,
                10 + i
            ));
            lines.push('\n');
        }
        lines.push_str("{broken json line\n");
        fs::write(dir.join(LOG_FILE_NAME), lines).unwrap();

        let status = inspect_hook_debug_in_dir(&dir, 15);
        assert!(status.log_exists);
        assert_eq!(status.total_lines, 21);
        assert_eq!(status.entries.len(), 15);
        // Newest valid entry first.
        assert_eq!(status.entries[0].outcome, "ok-20");
        assert_eq!(status.entries[14].outcome, "ok-6");

        let cleared = clear_hook_debug_log_in_dir(&dir, 15).unwrap();
        assert!(!cleared.log_exists);
        assert_eq!(cleared.total_lines, 0);
        assert!(cleared.entries.is_empty());

        let disabled = set_hook_debug_enabled_in_dir(&dir, false, 15).unwrap();
        assert!(!disabled.enabled);
        assert!(!dir.join(MARKER_FILE_NAME).exists());

        let _ = fs::remove_dir_all(&dir);
    }
}
