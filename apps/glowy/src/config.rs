//! Per-user persistent configuration stored in `%LOCALAPPDATA%\Glowy\config.json`.

use crate::rules::AllowlistRule;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

pub const DEFAULT_DONE_HOLD_SECS: u64 = 5;
pub const DEFAULT_THINKING_WATCHDOG_SECS: u64 = 300;
pub const DEFAULT_WORKING_WATCHDOG_SECS: u64 = 1800;
pub const DEFAULT_SOUND_ENABLED: bool = true;
pub const DEFAULT_SOUND_VOLUME: u8 = 35;
pub const DEFAULT_SOUND_ON_DONE: bool = true;
pub const DEFAULT_MASCOT_SIZE: u32 = 112;
pub const DEFAULT_MASCOT_SKIN: &str = "classic";
pub const DEFAULT_DELEGATE_OUTSIDE_SANDBOX: bool = false;

fn default_done_hold_secs() -> u64 {
    DEFAULT_DONE_HOLD_SECS
}

fn default_thinking_watchdog_secs() -> u64 {
    DEFAULT_THINKING_WATCHDOG_SECS
}

fn default_working_watchdog_secs() -> u64 {
    DEFAULT_WORKING_WATCHDOG_SECS
}

fn default_sound_enabled() -> bool {
    DEFAULT_SOUND_ENABLED
}

fn default_sound_volume() -> u8 {
    DEFAULT_SOUND_VOLUME
}

fn default_sound_on_done() -> bool {
    DEFAULT_SOUND_ON_DONE
}

fn default_mascot_size() -> u32 {
    DEFAULT_MASCOT_SIZE
}

fn default_mascot_skin() -> String {
    DEFAULT_MASCOT_SKIN.to_string()
}

fn default_delegate_outside_sandbox() -> bool {
    DEFAULT_DELEGATE_OUTSIDE_SANDBOX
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
    /// Whether synthesized Web Audio cues are enabled. Default: true.
    #[serde(default = "default_sound_enabled")]
    pub sound_enabled: bool,
    /// Audio volume percentage (0..=100). Default: 35.
    #[serde(default = "default_sound_volume")]
    pub sound_volume: u8,
    /// Whether to also play a subtle chime when a turn completes (`done`). Default: false.
    #[serde(default = "default_sound_on_done")]
    pub sound_on_done: bool,
    /// Mascot window size in pixels (88, 112, or 136). Default: 112.
    #[serde(default = "default_mascot_size")]
    pub mascot_size: u32,
    /// Active mascot skin identifier. Default: "classic".
    #[serde(default = "default_mascot_skin")]
    pub mascot_skin: String,
    /// When true, `bypass_sandbox` approval cards replace Approve / This Session
    /// with an "Open {Agent}" handoff button that emits `force_ask` and focuses
    /// the host agent window to avoid double confirmation in Request Review mode.
    /// Default: false.
    #[serde(default = "default_delegate_outside_sandbox")]
    pub delegate_outside_sandbox: bool,
    /// Strictly opt-in local allowlist rules (empty by default).
    #[serde(default)]
    pub allowlist_rules: Vec<AllowlistRule>,
}

impl UserConfig {
    /// Clamps numeric preferences to safe UI ranges.
    pub fn sanitized(mut self) -> Self {
        self.sound_volume = self.sound_volume.min(100);
        self.mascot_size = self.mascot_size.clamp(72, 160);
        if self.mascot_skin.trim().is_empty() {
            self.mascot_skin = DEFAULT_MASCOT_SKIN.to_string();
        }
        for rule in &mut self.allowlist_rules {
            rule.pattern = rule.pattern.trim().to_string();
        }
        self.allowlist_rules.retain(|r| !r.pattern.is_empty());
        self
    }
}

impl Default for UserConfig {
    fn default() -> Self {
        Self {
            mascot_position: None,
            done_hold_secs: DEFAULT_DONE_HOLD_SECS,
            thinking_watchdog_secs: DEFAULT_THINKING_WATCHDOG_SECS,
            working_watchdog_secs: DEFAULT_WORKING_WATCHDOG_SECS,
            sound_enabled: DEFAULT_SOUND_ENABLED,
            sound_volume: DEFAULT_SOUND_VOLUME,
            sound_on_done: DEFAULT_SOUND_ON_DONE,
            mascot_size: DEFAULT_MASCOT_SIZE,
            mascot_skin: DEFAULT_MASCOT_SKIN.to_string(),
            delegate_outside_sandbox: DEFAULT_DELEGATE_OUTSIDE_SANDBOX,
            allowlist_rules: Vec::new(),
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
    serde_json::from_str::<UserConfig>(&raw)
        .unwrap_or_default()
        .sanitized()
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
            sound_enabled: false,
            sound_volume: 60,
            sound_on_done: false,
            mascot_size: 136,
            mascot_skin: "classic".to_string(),
            delegate_outside_sandbox: true,
            allowlist_rules: Vec::new(),
        };
        save_config(&path, &cfg).expect("save should succeed");
        assert_eq!(load_config(&path), cfg);

        // Missing fields in older config files must fall back to current defaults.
        fs::write(&path, r#"{"mascot_position":{"x":10,"y":20}}"#).unwrap();
        let legacy = load_config(&path);
        assert_eq!(legacy.done_hold_secs, DEFAULT_DONE_HOLD_SECS);
        assert_eq!(legacy.thinking_watchdog_secs, DEFAULT_THINKING_WATCHDOG_SECS);
        assert_eq!(legacy.working_watchdog_secs, DEFAULT_WORKING_WATCHDOG_SECS);
        assert_eq!(legacy.sound_enabled, DEFAULT_SOUND_ENABLED);
        assert_eq!(legacy.sound_volume, DEFAULT_SOUND_VOLUME);
        assert_eq!(legacy.sound_on_done, DEFAULT_SOUND_ON_DONE);
        assert_eq!(legacy.mascot_size, DEFAULT_MASCOT_SIZE);
        assert_eq!(legacy.mascot_skin, DEFAULT_MASCOT_SKIN);
        assert_eq!(
            legacy.delegate_outside_sandbox,
            DEFAULT_DELEGATE_OUTSIDE_SANDBOX
        );

        let _ = fs::remove_dir_all(&dir);
    }
}
