//! Per-user persistent configuration stored in `%LOCALAPPDATA%\Glowy\config.json`.

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

pub const DEFAULT_DONE_HOLD_SECS: u64 = 5;
pub const DEFAULT_THINKING_WATCHDOG_SECS: u64 = 300;
pub const DEFAULT_WORKING_WATCHDOG_SECS: u64 = 1800;

fn default_done_hold_secs() -> u64 {
    DEFAULT_DONE_HOLD_SECS
}

fn default_thinking_watchdog_secs() -> u64 {
    DEFAULT_THINKING_WATCHDOG_SECS
}

fn default_working_watchdog_secs() -> u64 {
    DEFAULT_WORKING_WATCHDOG_SECS
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedPosition {
    pub x: i32,
    pub y: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserConfig {
    pub mascot_position: Option<SavedPosition>,
    /// Seconds to stay in the green `done` state before returning to `idle`.
    /// Default: 5. Set to 0 to keep `done` until the next event.
    #[serde(default = "default_done_hold_secs")]
    pub done_hold_secs: u64,
    /// Inactivity timeout (seconds) before a stale `thinking` session resets to `idle`.
    /// Default: 300 (5 min). Set to 0 to disable.
    #[serde(default = "default_thinking_watchdog_secs")]
    pub thinking_watchdog_secs: u64,
    /// Inactivity timeout (seconds) before a `working` session (long build or background
    /// task) resets to `idle`. Default: 1800 (30 min). Set to 0 to disable.
    #[serde(default = "default_working_watchdog_secs")]
    pub working_watchdog_secs: u64,
}

impl Default for UserConfig {
    fn default() -> Self {
        Self {
            mascot_position: None,
            done_hold_secs: DEFAULT_DONE_HOLD_SECS,
            thinking_watchdog_secs: DEFAULT_THINKING_WATCHDOG_SECS,
            working_watchdog_secs: DEFAULT_WORKING_WATCHDOG_SECS,
        }
    }
}

/// Returns `%LOCALAPPDATA%\Glowy\config.json` on Windows (or a fallback path).
pub fn default_config_path() -> PathBuf {
    if let Some(local_app_data) = std::env::var_os("LOCALAPPDATA") {
        return PathBuf::from(local_app_data).join("Glowy").join("config.json");
    }
    if let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) {
        return PathBuf::from(home).join(".glowy").join("config.json");
    }
    PathBuf::from("glowy-config.json")
}

pub fn load_config(path: &Path) -> UserConfig {
    let Ok(raw) = fs::read_to_string(path) else {
        return UserConfig::default();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

pub fn save_config(path: &Path, cfg: &UserConfig) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("failed to create config dir: {e}"))?;
    }
    let json =
        serde_json::to_string_pretty(cfg).map_err(|e| format!("failed to serialize config: {e}"))?;
    let tmp_path = path.with_extension("json.tmp");
    fs::write(&tmp_path, json).map_err(|e| format!("failed to write temp config: {e}"))?;
    fs::rename(&tmp_path, path).or_else(|_| {
        // On Windows `rename` can fail if target exists; fall back to direct write.
        let _ = fs::remove_file(&tmp_path);
        fs::write(path, serde_json::to_string_pretty(cfg).unwrap_or_default())
    })
    .map_err(|e| format!("failed to persist config: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrips_mascot_position_in_json() {
        let dir = std::env::temp_dir().join(format!("glowy-cfg-test-{}", std::process::id()));
        let path = dir.join("config.json");
        let _ = fs::remove_dir_all(&dir);

        assert_eq!(load_config(&path), UserConfig::default());

        let cfg = UserConfig {
            mascot_position: Some(SavedPosition { x: 1234, y: 567 }),
            done_hold_secs: 4,
            thinking_watchdog_secs: 240,
            working_watchdog_secs: 3600,
        };
        save_config(&path, &cfg).expect("save should succeed");
        assert_eq!(load_config(&path), cfg);

        // Missing fields in older config files must fall back to current defaults.
        fs::write(&path, r#"{"mascot_position":{"x":10,"y":20}}"#).unwrap();
        let legacy = load_config(&path);
        assert_eq!(legacy.done_hold_secs, DEFAULT_DONE_HOLD_SECS);
        assert_eq!(legacy.thinking_watchdog_secs, DEFAULT_THINKING_WATCHDOG_SECS);
        assert_eq!(legacy.working_watchdog_secs, DEFAULT_WORKING_WATCHDOG_SECS);

        let _ = fs::remove_dir_all(&dir);
    }
}
