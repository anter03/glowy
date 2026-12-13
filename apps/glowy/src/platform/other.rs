//! Placeholder platform module for macOS/Linux (planned later).

use super::{HotkeyAction, MonitorRect};

pub fn primary_work_area() -> MonitorRect {
    MonitorRect {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1080,
    }
}

pub fn all_work_areas() -> Vec<MonitorRect> {
    vec![primary_work_area()]
}

pub struct HotkeyController;

impl HotkeyController {
    pub fn start<F>(_on_hotkey: F) -> Self
    where
        F: Fn(HotkeyAction) + Send + 'static,
    {
        Self
    }

    pub fn set_active(&self, _active: bool) {}
}

pub fn is_auto_start_enabled() -> bool {
    false
}

pub fn set_auto_start(_enabled: bool) -> Result<(), String> {
    Err("auto-start is currently only implemented for Windows".to_string())
}

pub fn focus_agent_window(_hint: &glowy_protocol::WindowHint) -> Result<bool, String> {
    Ok(false)
}

pub fn cursor_screen_pos() -> Option<(i32, i32)> {
    None
}
