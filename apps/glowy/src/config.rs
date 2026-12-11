//! Per-user persistent configuration stored in `%LOCALAPPDATA%\Glowy\config.json`.

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedPosition {
    pub x: i32,
    pub y: i32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserConfig {
    pub mascot_position: Option<SavedPosition>,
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
        };
        save_config(&path, &cfg).expect("save should succeed");
        assert_eq!(load_config(&path), cfg);

        let _ = fs::remove_dir_all(&dir);
    }
}
