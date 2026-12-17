//! Glowy Tauri v2 desktop backend.
//!
//! Manages three windows:
//! - `mascot`: transparent always-on-top draggable overlay with right-click menu.
//! - `card`: borderless approval & Control Center card positioned inward from the mascot.
//! - `settings`: dedicated Dark Glass settings window opened on demand.

mod config;
mod diagnostics;
mod hook_status;
mod platform;
mod queue;
mod risk;
mod rules;
mod state;

use config::{default_config_path, load_config, save_config, SavedPosition, UserConfig};
use diagnostics::{
    clear_hook_debug_log_in_dir, default_glowy_data_dir, inspect_hook_debug_in_dir,
    set_hook_debug_enabled_in_dir, HookDebugStatus, DEFAULT_DEBUG_LOG_LIMIT,
};
use glowy_protocol::{
    AgentKind, ApprovalDecision, ApprovalRequest, IpcRequest, IpcResponse, MascotState,
    SessionGrantKey, StateEvent,
};
use platform::{
    all_work_areas, compute_card_position, cursor_screen_pos, default_mascot_position,
    focus_agent_window, is_auto_start_enabled, is_rect_visible_on_any_monitor, primary_work_area,
    set_auto_start, HotkeyAction, HotkeyController,
};
use queue::{ActivitySnapshot, ApprovalQueue, EnqueueOutcome, QueueSnapshot, UserAction};
use rules::{recommended_presets, AllowlistRule};
use serde::{Deserialize, Serialize};
use state::{EffectiveStatus, SessionTracker};
use std::path::PathBuf;
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::menu::{CheckMenuItemBuilder, MenuBuilder, MenuItemBuilder};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, State, WindowEvent};

const EVENT_QUEUE_UPDATED: &str = "queue-updated";
const EVENT_MASCOT_STATE: &str = "mascot-state";
const EVENT_ACTIVITY_UPDATED: &str = "activity-updated";
const EVENT_CONFIG_UPDATED: &str = "config-updated";
const EVENT_SOUND_CUE: &str = "sound-cue";

const MASCOT_MARGIN_PX: i32 = 16;
const CARD_GAP_PX: i32 = 10;

struct AppState {
    queue: Arc<Mutex<ApprovalQueue>>,
    tracker: Arc<Mutex<SessionTracker>>,
    hotkeys: Arc<HotkeyController>,
    user_config: Arc<Mutex<UserConfig>>,
    config_path: PathBuf,
    drag_offset: Mutex<Option<(i32, i32)>>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct HookHealthStatus {
    hooks_path: String,
    installed: bool,
    enabled: bool,
    matcher: Option<String>,
    timeout_secs: Option<u64>,
    conflicting_hooks: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct UserConfigPayload {
    config: UserConfig,
    auto_start: bool,
    config_path: String,
    hook_status: HookHealthStatus,
    claude_hook_status: HookHealthStatus,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct UserConfigPatch {
    done_hold_secs: Option<u64>,
    thinking_watchdog_secs: Option<u64>,
    working_watchdog_secs: Option<u64>,
    sound_enabled: Option<bool>,
    sound_volume: Option<u8>,
    sound_on_done: Option<bool>,
    mascot_size: Option<u32>,
    mascot_skin: Option<String>,
    auto_start: Option<bool>,
    delegate_outside_sandbox: Option<bool>,
    allowlist_rules: Option<Vec<AllowlistRule>>,
}

fn inspect_antigravity_hook_status() -> HookHealthStatus {
    let hooks_path = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(|h| PathBuf::from(h).join(".gemini").join("config").join("hooks.json"))
        .unwrap_or_else(|| PathBuf::from("hooks.json"));
    let hooks_path_str = hooks_path.to_string_lossy().to_string();

    let Ok(raw) = std::fs::read_to_string(&hooks_path) else {
        return HookHealthStatus {
            hooks_path: hooks_path_str,
            installed: false,
            enabled: false,
            matcher: None,
            timeout_secs: None,
            conflicting_hooks: Vec::new(),
        };
    };

    let Ok(root) = serde_json::from_str::<serde_json::Value>(&raw) else {
        return HookHealthStatus {
            hooks_path: hooks_path_str,
            installed: false,
            enabled: false,
            matcher: None,
            timeout_secs: None,
            conflicting_hooks: Vec::new(),
        };
    };

    let mut installed = false;
    let mut enabled = false;
    let mut matcher = None;
    let mut timeout_secs = None;
    let mut conflicting_hooks = Vec::new();

    if let Some(map) = root.as_object() {
        for (name, val) in map {
            let is_enabled = val.get("enabled").and_then(|v| v.as_bool()).unwrap_or(true);
            if name == "glowy-gatekeeper" {
                installed = true;
                enabled = is_enabled;
                if let Some(first_pre) = val
                    .get("PreToolUse")
                    .and_then(|v| v.as_array())
                    .and_then(|arr| arr.first())
                {
                    matcher = first_pre
                        .get("matcher")
                        .and_then(|v| v.as_str())
                        .map(str::to_string);
                    timeout_secs = first_pre
                        .get("hooks")
                        .and_then(|v| v.as_array())
                        .and_then(|arr| arr.first())
                        .and_then(|h| h.get("timeout"))
                        .and_then(|t| t.as_u64());
                }
            } else if is_enabled && val.get("PreToolUse").is_some() {
                conflicting_hooks.push(name.clone());
            }
        }
    }

    HookHealthStatus {
        hooks_path: hooks_path_str,
        installed,
        enabled,
        matcher,
        timeout_secs,
        conflicting_hooks,
    }
}

fn build_config_payload(state: &AppState) -> UserConfigPayload {
    let cfg = state
        .user_config
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    UserConfigPayload {
        config: cfg,
        auto_start: is_auto_start_enabled(),
        config_path: state.config_path.to_string_lossy().to_string(),
        hook_status: inspect_antigravity_hook_status(),
        claude_hook_status: hook_status::inspect_claude_code_hook_status(),
    }
}

fn apply_mascot_size(app: &AppHandle, size_px: u32) {
    if let Some(mascot) = app.get_webview_window("mascot") {
        let clamped = size_px.clamp(72, 160) as f64;
        let _ = mascot.set_size(LogicalSize::new(clamped, clamped));
        if let Some(card) = app.get_webview_window("card") {
            if card.is_visible().unwrap_or(false) {
                position_card_relative_to_mascot(app);
            }
        }
    }
}

fn working_detail_for_approval(agent: &AgentKind, bypass_sandbox: bool, auto_session: bool) -> String {
    if bypass_sandbox {
        format!("Executing \u{2014} check {agent} if host confirmation appears...")
    } else if auto_session {
        "Executing session-approved command...".to_string()
    } else {
        "Executing approved command...".to_string()
    }
}

fn focus_active_agent(state: &AppState) -> Result<bool, String> {
    let hint = {
        let tracker = state.tracker.lock().unwrap_or_else(|e| e.into_inner());
        tracker.active_window_hint().map(|(_, h)| h)
    };
    match hint {
        Some(h) => focus_agent_window(&h),
        None => Ok(false),
    }
}

#[tauri::command]
fn get_hook_debug_status(state: State<'_, AppState>, limit: Option<usize>) -> HookDebugStatus {
    let dir = default_glowy_data_dir(&state.config_path);
    inspect_hook_debug_in_dir(&dir, limit.unwrap_or(DEFAULT_DEBUG_LOG_LIMIT))
}

#[tauri::command]
fn set_hook_debug_enabled(
    state: State<'_, AppState>,
    enabled: bool,
    limit: Option<usize>,
) -> Result<HookDebugStatus, String> {
    let dir = default_glowy_data_dir(&state.config_path);
    set_hook_debug_enabled_in_dir(&dir, enabled, limit.unwrap_or(DEFAULT_DEBUG_LOG_LIMIT))
}

#[tauri::command]
fn clear_hook_debug_log(
    state: State<'_, AppState>,
    limit: Option<usize>,
) -> Result<HookDebugStatus, String> {
    let dir = default_glowy_data_dir(&state.config_path);
    clear_hook_debug_log_in_dir(&dir, limit.unwrap_or(DEFAULT_DEBUG_LOG_LIMIT))
}

#[tauri::command]
fn focus_agent(state: State<'_, AppState>) -> Result<bool, String> {
    focus_active_agent(&state)
}

#[tauri::command]
fn get_queue_state(state: State<'_, AppState>) -> QueueSnapshot {
    let guard = state.queue.lock().unwrap_or_else(|e| e.into_inner());
    guard.snapshot()
}

#[tauri::command]
fn get_activity_snapshot(state: State<'_, AppState>) -> ActivitySnapshot {
    let guard = state.queue.lock().unwrap_or_else(|e| e.into_inner());
    guard.activity_snapshot()
}

#[tauri::command]
fn revoke_session_grant(
    app: AppHandle,
    state: State<'_, AppState>,
    grant: SessionGrantKey,
) -> ActivitySnapshot {
    let activity = {
        let mut guard = state.queue.lock().unwrap_or_else(|e| e.into_inner());
        guard.revoke_session_grant(&grant);
        guard.activity_snapshot()
    };
    let _ = app.emit(EVENT_ACTIVITY_UPDATED, &activity);
    activity
}

#[tauri::command]
fn clear_session_grants(app: AppHandle, state: State<'_, AppState>) -> ActivitySnapshot {
    let activity = {
        let mut guard = state.queue.lock().unwrap_or_else(|e| e.into_inner());
        guard.clear_session_grants();
        guard.activity_snapshot()
    };
    let _ = app.emit(EVENT_ACTIVITY_UPDATED, &activity);
    activity
}

#[tauri::command]
fn get_user_config(state: State<'_, AppState>) -> UserConfigPayload {
    build_config_payload(&state)
}

#[tauri::command]
fn update_user_config(
    app: AppHandle,
    state: State<'_, AppState>,
    patch: UserConfigPatch,
) -> Result<UserConfigPayload, String> {
    if let Some(auto_start) = patch.auto_start {
        set_auto_start(auto_start)?;
    }

    let (updated_cfg, size_changed) = {
        let mut cfg = state.user_config.lock().unwrap_or_else(|e| e.into_inner());
        let prev_size = cfg.mascot_size;
        if let Some(v) = patch.done_hold_secs {
            cfg.done_hold_secs = v;
        }
        if let Some(v) = patch.thinking_watchdog_secs {
            cfg.thinking_watchdog_secs = v;
        }
        if let Some(v) = patch.working_watchdog_secs {
            cfg.working_watchdog_secs = v;
        }
        if let Some(v) = patch.sound_enabled {
            cfg.sound_enabled = v;
        }
        if let Some(v) = patch.sound_volume {
            cfg.sound_volume = v;
        }
        if let Some(v) = patch.sound_on_done {
            cfg.sound_on_done = v;
        }
        if let Some(v) = patch.mascot_size {
            cfg.mascot_size = v;
        }
        if let Some(v) = patch.mascot_skin {
            cfg.mascot_skin = v;
        }
        if let Some(v) = patch.delegate_outside_sandbox {
            cfg.delegate_outside_sandbox = v;
        }
        if let Some(v) = patch.allowlist_rules {
            cfg.allowlist_rules = v;
        }
        *cfg = cfg.clone().sanitized();
        let next = cfg.clone();
        (next.clone(), next.mascot_size != prev_size)
    };

    {
        let mut tracker = state.tracker.lock().unwrap_or_else(|e| e.into_inner());
        tracker.update_timeouts(
            updated_cfg.done_hold_secs,
            updated_cfg.thinking_watchdog_secs,
            updated_cfg.working_watchdog_secs,
        );
    }

    save_config(&state.config_path, &updated_cfg)?;

    if size_changed {
        apply_mascot_size(&app, updated_cfg.mascot_size);
    }

    let payload = build_config_payload(&state);
    let _ = app.emit(EVENT_CONFIG_UPDATED, &payload);
    Ok(payload)
}

#[tauri::command]
fn add_recommended_rules(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<UserConfigPayload, String> {
    let updated_cfg = {
        let mut cfg = state.user_config.lock().unwrap_or_else(|e| e.into_inner());
        for preset in recommended_presets() {
            let exists = cfg.allowlist_rules.iter().any(|r| {
                r.pattern.eq_ignore_ascii_case(&preset.pattern) && r.match_kind == preset.match_kind
            });
            if !exists {
                cfg.allowlist_rules.push(preset);
            }
        }
        *cfg = cfg.clone().sanitized();
        cfg.clone()
    };
    save_config(&state.config_path, &updated_cfg)?;
    let payload = build_config_payload(&state);
    let _ = app.emit(EVENT_CONFIG_UPDATED, &payload);
    Ok(payload)
}

#[tauri::command]
fn toggle_mute(app: AppHandle, state: State<'_, AppState>) -> Result<UserConfigPayload, String> {
    let updated_cfg = {
        let mut cfg = state.user_config.lock().unwrap_or_else(|e| e.into_inner());
        cfg.sound_enabled = !cfg.sound_enabled;
        cfg.clone()
    };
    save_config(&state.config_path, &updated_cfg)?;
    let payload = build_config_payload(&state);
    let _ = app.emit(EVENT_CONFIG_UPDATED, &payload);
    Ok(payload)
}

#[tauri::command]
fn preview_sound(app: AppHandle, cue: String) {
    let _ = app.emit(EVENT_SOUND_CUE, cue);
}

#[tauri::command]
fn open_settings(app: AppHandle, state: State<'_, AppState>) {
    if let Some(settings) = app.get_webview_window("settings") {
        let payload = build_config_payload(&state);
        let _ = app.emit(EVENT_CONFIG_UPDATED, &payload);
        let _ = settings.unminimize();
        let _ = settings.show();
        let _ = settings.set_focus();
    }
}

#[tauri::command]
fn hide_settings(app: AppHandle) {
    if let Some(settings) = app.get_webview_window("settings") {
        let _ = settings.hide();
    }
}

#[tauri::command]
fn reset_mascot_position_cmd(app: AppHandle, state: State<'_, AppState>) {
    reset_mascot_to_default(&app, &state.config_path, &state.user_config);
}

#[tauri::command]
fn dismiss_done(app: AppHandle, state: State<'_, AppState>) {
    let changed = {
        let mut tracker = state.tracker.lock().unwrap_or_else(|e| e.into_inner());
        tracker.dismiss_done(Instant::now())
    };
    if changed {
        let pending = {
            let q = state.queue.lock().unwrap_or_else(|e| e.into_inner());
            q.snapshot().pending_count
        };
        emit_mascot_status(&app, &state.tracker, pending);
    }
}

#[tauri::command]
fn get_mascot_state(state: State<'_, AppState>) -> EffectiveStatus {
    let pending_count = {
        let q = state.queue.lock().unwrap_or_else(|e| e.into_inner());
        q.snapshot().pending_count
    };
    let tracker = state.tracker.lock().unwrap_or_else(|e| e.into_inner());
    tracker.effective_status(pending_count)
}

#[tauri::command]
fn respond_request(
    app: AppHandle,
    state: State<'_, AppState>,
    queue_id: u64,
    action: String,
) -> Result<QueueSnapshot, String> {
    let parsed_action = match action.as_str() {
        "approve" => UserAction::Approve,
        "deny" => UserAction::Deny,
        "approve_session" => UserAction::ApproveForSession,
        "handoff" => UserAction::HandoffToAgent,
        other => return Err(format!("unsupported action: {other}")),
    };

    let (resolved_meta, snapshot, activity) = {
        let mut guard = state.queue.lock().unwrap_or_else(|e| e.into_inner());
        let meta = guard.resolve_with_meta(queue_id, parsed_action);
        let snapshot = guard.snapshot();
        let activity = guard.activity_snapshot();
        (meta, snapshot, activity)
    };

    let mut focus_hint_after = None;
    if let Some(meta) = resolved_meta {
        let mut tracker = state.tracker.lock().unwrap_or_else(|e| e.into_inner());
        match parsed_action {
            UserAction::Approve | UserAction::ApproveForSession => {
                let detail = working_detail_for_approval(&meta.agent, meta.bypass_sandbox, false);
                tracker.set_session_state_with_hint(
                    meta.agent,
                    meta.session_id,
                    MascotState::Working,
                    Some(detail),
                    meta.window_hint,
                    Instant::now(),
                );
                let _ = app.emit(EVENT_SOUND_CUE, "approve");
            }
            UserAction::Deny => {
                tracker.set_session_state_with_hint(
                    meta.agent,
                    meta.session_id,
                    MascotState::Thinking,
                    Some("Command denied, waiting for agent...".to_string()),
                    meta.window_hint,
                    Instant::now(),
                );
                let _ = app.emit(EVENT_SOUND_CUE, "deny");
            }
            UserAction::HandoffToAgent => {
                let detail = format!("Confirming in {}...", meta.agent);
                let hint_for_focus = meta
                    .window_hint
                    .clone()
                    .or_else(|| tracker.active_window_hint().map(|(_, h)| h));
                tracker.set_session_state_with_hint(
                    meta.agent,
                    meta.session_id,
                    MascotState::Working,
                    Some(detail),
                    meta.window_hint,
                    Instant::now(),
                );
                focus_hint_after = hint_for_focus;
            }
        }
    }

    let _ = app.emit(EVENT_ACTIVITY_UPDATED, &activity);
    sync_ui_and_hotkeys(&app, &state.tracker, &state.hotkeys, &snapshot, false);
    if let Some(hint) = focus_hint_after {
        let _ = focus_agent_window(&hint);
    }
    Ok(snapshot)
}

#[tauri::command]
fn begin_mascot_drag(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    let Some(mascot) = app.get_webview_window("mascot") else {
        return Ok(());
    };
    if let (Ok(win_pos), Some((cx, cy))) = (mascot.outer_position(), cursor_screen_pos()) {
        let mut guard = state.drag_offset.lock().unwrap_or_else(|e| e.into_inner());
        *guard = Some((win_pos.x - cx, win_pos.y - cy));
        return Ok(());
    }
    mascot
        .start_dragging()
        .map_err(|e| format!("failed to start dragging: {e}"))
}

#[tauri::command]
fn move_mascot_drag(app: AppHandle, state: State<'_, AppState>) {
    let offset = {
        let guard = state.drag_offset.lock().unwrap_or_else(|e| e.into_inner());
        *guard
    };
    let (Some((off_x, off_y)), Some((cx, cy)), Some(mascot)) = (
        offset,
        cursor_screen_pos(),
        app.get_webview_window("mascot"),
    ) else {
        return;
    };
    let _ = mascot.set_position(PhysicalPosition::new(cx + off_x, cy + off_y));
}

#[tauri::command]
fn end_mascot_drag(state: State<'_, AppState>) {
    let mut guard = state.drag_offset.lock().unwrap_or_else(|e| e.into_inner());
    *guard = None;
}

#[tauri::command]
fn start_mascot_drag(app: AppHandle) -> Result<(), String> {
    if let Some(mascot) = app.get_webview_window("mascot") {
        mascot
            .start_dragging()
            .map_err(|e| format!("failed to start dragging: {e}"))?;
    }
    Ok(())
}

fn toggle_card_window(app: &AppHandle, state: &AppState) {
    let Some(card) = app.get_webview_window("card") else {
        return;
    };
    let visible = card.is_visible().unwrap_or(false);
    if visible {
        let _ = card.hide();
    } else {
        let (snapshot, activity) = {
            let guard = state.queue.lock().unwrap_or_else(|e| e.into_inner());
            (guard.snapshot(), guard.activity_snapshot())
        };
        let status = {
            let tracker = state.tracker.lock().unwrap_or_else(|e| e.into_inner());
            tracker.effective_status(snapshot.pending_count)
        };
        let cfg_payload = build_config_payload(state);
        let _ = app.emit(EVENT_QUEUE_UPDATED, &snapshot);
        let _ = app.emit(EVENT_ACTIVITY_UPDATED, &activity);
        let _ = app.emit(EVENT_MASCOT_STATE, &status);
        let _ = app.emit(EVENT_CONFIG_UPDATED, &cfg_payload);
        position_card_relative_to_mascot(app);
        let _ = card.show();
        let _ = card.set_focus();
    }
}

fn toggle_mascot_visibility(app: &AppHandle) {
    if let Some(mascot) = app.get_webview_window("mascot") {
        if mascot.is_visible().unwrap_or(true) {
            let _ = mascot.hide();
        } else {
            let _ = mascot.unminimize();
            let _ = mascot.show();
        }
    }
}

#[tauri::command]
fn toggle_card(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    toggle_card_window(&app, &state);
    Ok(())
}

#[tauri::command]
fn hide_card(app: AppHandle) {
    if let Some(card) = app.get_webview_window("card") {
        let _ = card.hide();
    }
}

#[tauri::command]
fn show_mascot_menu(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    let Some(mascot) = app.get_webview_window("mascot") else {
        return Ok(());
    };
    let is_muted = {
        let cfg = state.user_config.lock().unwrap_or_else(|e| e.into_inner());
        !cfg.sound_enabled
    };
    let focus_agent_name = {
        let tracker = state.tracker.lock().unwrap_or_else(|e| e.into_inner());
        tracker.active_window_hint().map(|(name, _)| name)
    };
    let settings_item = MenuItemBuilder::with_id("open_settings", "Settings...")
        .build(&app)
        .map_err(|e| e.to_string())?;
    let hide_mascot_item = MenuItemBuilder::with_id("toggle_mascot", "Hide mascot (tray)")
        .build(&app)
        .map_err(|e| e.to_string())?;
    let mute_item = CheckMenuItemBuilder::with_id("toggle_mute", "Mute sounds")
        .checked(is_muted)
        .build(&app)
        .map_err(|e| e.to_string())?;
    let autostart_item = CheckMenuItemBuilder::with_id("toggle_autostart", "Start with Windows")
        .checked(is_auto_start_enabled())
        .build(&app)
        .map_err(|e| e.to_string())?;
    let reset_item = MenuItemBuilder::with_id("reset_position", "Reset position")
        .build(&app)
        .map_err(|e| e.to_string())?;
    let quit_item = MenuItemBuilder::with_id("quit", "Quit")
        .build(&app)
        .map_err(|e| e.to_string())?;
    let mut builder = MenuBuilder::new(&app);
    if let Some(agent_name) = focus_agent_name {
        let focus_item = MenuItemBuilder::with_id("focus_agent", format!("Open {agent_name}"))
            .build(&app)
            .map_err(|e| e.to_string())?;
        builder = builder.item(&focus_item).separator();
    }
    let menu = builder
        .item(&settings_item)
        .item(&hide_mascot_item)
        .separator()
        .item(&mute_item)
        .item(&autostart_item)
        .item(&reset_item)
        .separator()
        .item(&quit_item)
        .build()
        .map_err(|e| e.to_string())?;

    mascot.popup_menu(&menu).map_err(|e| e.to_string())
}

fn emit_mascot_status(
    app: &AppHandle,
    tracker: &Arc<Mutex<SessionTracker>>,
    pending_count: usize,
) {
    let status = {
        let guard = tracker.lock().unwrap_or_else(|e| e.into_inner());
        guard.effective_status(pending_count)
    };
    let _ = app.emit(EVENT_MASCOT_STATE, &status);
}

fn sync_ui_and_hotkeys(
    app: &AppHandle,
    tracker: &Arc<Mutex<SessionTracker>>,
    hotkeys: &HotkeyController,
    snapshot: &QueueSnapshot,
    auto_open_card: bool,
) {
    let has_request = snapshot.pending_count > 0;
    hotkeys.set_active(has_request);

    let _ = app.emit(EVENT_QUEUE_UPDATED, snapshot);
    emit_mascot_status(app, tracker, snapshot.pending_count);

    if let Some(card) = app.get_webview_window("card") {
        if has_request && auto_open_card {
            position_card_relative_to_mascot(app);
            let _ = card.unminimize();
            let _ = card.show();
            let _ = card.set_focus();
        } else if !has_request {
            let _ = card.hide();
        }
    }
}

fn position_card_relative_to_mascot(app: &AppHandle) {
    let (Some(mascot), Some(card)) = (
        app.get_webview_window("mascot"),
        app.get_webview_window("card"),
    ) else {
        return;
    };

    let Ok(m_pos) = mascot.outer_position() else {
        return;
    };
    let m_size = mascot
        .outer_size()
        .map(|s| s.width as i32)
        .unwrap_or(112);
    let (card_w, card_h) = card
        .outer_size()
        .map(|s| (s.width as i32, s.height as i32))
        .unwrap_or((532, 420));

    let monitors = all_work_areas();
    let primary = primary_work_area();
    let (cx, cy) = compute_card_position(
        m_pos.x,
        m_pos.y,
        m_size,
        card_w,
        card_h,
        CARD_GAP_PX,
        &monitors,
        primary,
    );
    let _ = card.set_position(PhysicalPosition::new(cx, cy));
}

fn reset_mascot_to_default(
    app: &AppHandle,
    config_path: &std::path::Path,
    user_config: &Arc<Mutex<UserConfig>>,
) {
    let Some(mascot) = app.get_webview_window("mascot") else {
        return;
    };
    let m_size = mascot
        .outer_size()
        .map(|s| s.width as i32)
        .unwrap_or(112);
    let primary = primary_work_area();
    let (x, y) = default_mascot_position(primary, m_size, MASCOT_MARGIN_PX);
    let _ = mascot.set_position(PhysicalPosition::new(x, y));

    let updated = {
        let mut cfg = user_config.lock().unwrap_or_else(|e| e.into_inner());
        cfg.mascot_position = Some(SavedPosition { x, y });
        cfg.clone()
    };
    let _ = save_config(config_path, &updated);

    if let Some(card) = app.get_webview_window("card") {
        if card.is_visible().unwrap_or(false) {
            position_card_relative_to_mascot(app);
        }
    }
}

fn restore_mascot_position(app: &AppHandle, config_path: &std::path::Path) {
    let Some(mascot) = app.get_webview_window("mascot") else {
        return;
    };
    let m_size = mascot
        .outer_size()
        .map(|s| s.width as i32)
        .unwrap_or(112);

    let monitors = all_work_areas();
    let primary = primary_work_area();
    let cfg = load_config(config_path);

    let (x, y) = match cfg.mascot_position {
        Some(pos) if is_rect_visible_on_any_monitor(pos.x, pos.y, m_size, m_size, &monitors) => {
            (pos.x, pos.y)
        }
        _ => default_mascot_position(primary, m_size, MASCOT_MARGIN_PX),
    };

    let _ = mascot.set_position(PhysicalPosition::new(x, y));
}

fn start_debounced_config_saver(
    config_path: PathBuf,
    user_config: Arc<Mutex<UserConfig>>,
) -> mpsc::Sender<SavedPosition> {
    let (tx, rx) = mpsc::channel::<SavedPosition>();
    std::thread::spawn(move || {
        while let Ok(mut latest) = rx.recv() {
            while let Ok(newer) = rx.recv_timeout(Duration::from_millis(250)) {
                latest = newer;
            }
            let updated = {
                let mut cfg = user_config.lock().unwrap_or_else(|e| e.into_inner());
                cfg.mascot_position = Some(latest);
                cfg.clone()
            };
            let _ = save_config(&config_path, &updated);
        }
    });
    tx
}

fn handle_approval_request(
    app: &AppHandle,
    queue: &Arc<Mutex<ApprovalQueue>>,
    tracker: &Arc<Mutex<SessionTracker>>,
    hotkeys: &Arc<HotkeyController>,
    user_config: &Arc<Mutex<UserConfig>>,
    request: ApprovalRequest,
) -> ApprovalDecision {
    let agent = request.agent.clone();
    let session_id = request.session_id.clone();
    let bypass_sandbox = request.bypass_sandbox;
    let window_hint = request.window_hint.clone();
    let rules = {
        let cfg = user_config.lock().unwrap_or_else(|e| e.into_inner());
        cfg.allowlist_rules.clone()
    };

    {
        let mut t = tracker.lock().unwrap_or_else(|e| e.into_inner());
        t.record_agent_hint(&agent, &session_id, window_hint.clone());
    }

    let (outcome, snapshot, activity) = {
        let mut guard = queue.lock().unwrap_or_else(|e| e.into_inner());
        let outcome = guard.enqueue_with_rules(request, &rules);
        let snapshot = guard.snapshot();
        let activity = guard.activity_snapshot();
        (outcome, snapshot, activity)
    };

    match outcome {
        EnqueueOutcome::AutoApprovedBySession => {
            {
                let mut t = tracker.lock().unwrap_or_else(|e| e.into_inner());
                let detail = working_detail_for_approval(&agent, bypass_sandbox, true);
                t.set_session_state_with_hint(
                    agent,
                    session_id,
                    MascotState::Working,
                    Some(detail),
                    window_hint,
                    Instant::now(),
                );
            }
            let _ = app.emit(EVENT_ACTIVITY_UPDATED, &activity);
            emit_mascot_status(app, tracker, snapshot.pending_count);
            ApprovalDecision::Approve
        }
        EnqueueOutcome::AutoApprovedByRule { rule_pattern } => {
            {
                let mut t = tracker.lock().unwrap_or_else(|e| e.into_inner());
                t.set_session_state_with_hint(
                    agent,
                    session_id,
                    MascotState::Working,
                    Some(format!("Auto-approved by rule: {rule_pattern}")),
                    window_hint,
                    Instant::now(),
                );
            }
            let _ = app.emit(EVENT_ACTIVITY_UPDATED, &activity);
            emit_mascot_status(app, tracker, snapshot.pending_count);
            ApprovalDecision::Approve
        }
        EnqueueOutcome::Queued { receiver, .. } => {
            let _ = app.emit(EVENT_SOUND_CUE, "request");
            sync_ui_and_hotkeys(app, tracker, hotkeys, &snapshot, true);

            receiver.recv().unwrap_or_else(|_| ApprovalDecision::FallbackAsk {
                reason: "Glowy window closed before a decision was made".to_string(),
            })
        }
    }
}

fn handle_state_event(
    app: &AppHandle,
    queue: &Arc<Mutex<ApprovalQueue>>,
    tracker: &Arc<Mutex<SessionTracker>>,
    event: StateEvent,
) {
    let is_done = event.state == MascotState::Done;
    {
        let mut guard = tracker.lock().unwrap_or_else(|e| e.into_inner());
        guard.update_event(event, Instant::now());
    }
    let pending_count = {
        let q = queue.lock().unwrap_or_else(|e| e.into_inner());
        q.snapshot().pending_count
    };
    if is_done && pending_count == 0 {
        let _ = app.emit(EVENT_SOUND_CUE, "done");
    }
    emit_mascot_status(app, tracker, pending_count);
}

pub fn run() {
    let config_path = default_config_path();
    let initial_cfg = load_config(&config_path);

    let queue = Arc::new(Mutex::new(ApprovalQueue::default()));
    let tracker = Arc::new(Mutex::new(SessionTracker::with_watchdogs(
        initial_cfg.done_hold_secs,
        initial_cfg.thinking_watchdog_secs,
        initial_cfg.working_watchdog_secs,
    )));
    let user_config = Arc::new(Mutex::new(initial_cfg.clone()));
    let save_tx = start_debounced_config_saver(config_path.clone(), Arc::clone(&user_config));

    let queue_for_setup = Arc::clone(&queue);
    let tracker_for_setup = Arc::clone(&tracker);
    let user_config_for_setup = Arc::clone(&user_config);
    let config_path_for_setup = config_path.clone();
    let save_tx_for_setup = save_tx.clone();
    let initial_mascot_size = initial_cfg.mascot_size;

    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            get_hook_debug_status,
            set_hook_debug_enabled,
            clear_hook_debug_log,
            focus_agent,
            get_queue_state,
            get_activity_snapshot,
            revoke_session_grant,
            clear_session_grants,
            get_user_config,
            update_user_config,
            add_recommended_rules,
            toggle_mute,
            preview_sound,
            open_settings,
            hide_settings,
            reset_mascot_position_cmd,
            dismiss_done,
            get_mascot_state,
            respond_request,
            begin_mascot_drag,
            move_mascot_drag,
            end_mascot_drag,
            start_mascot_drag,
            toggle_card,
            hide_card,
            show_mascot_menu,
        ])
        .on_menu_event(|app, event| match event.id().as_ref() {
            "focus_agent" => {
                let state = app.state::<AppState>();
                let _ = focus_active_agent(&state);
            }
            "toggle_mascot" => {
                toggle_mascot_visibility(app);
            }
            "toggle_card" => {
                let state = app.state::<AppState>();
                toggle_card_window(app, &state);
            }
            "open_settings" => {
                let state = app.state::<AppState>();
                if let Some(settings) = app.get_webview_window("settings") {
                    let payload = build_config_payload(&state);
                    let _ = app.emit(EVENT_CONFIG_UPDATED, &payload);
                    let _ = settings.unminimize();
                    let _ = settings.show();
                    let _ = settings.set_focus();
                }
            }
            "toggle_mute" => {
                let state = app.state::<AppState>();
                let updated = {
                    let mut cfg = state.user_config.lock().unwrap_or_else(|e| e.into_inner());
                    cfg.sound_enabled = !cfg.sound_enabled;
                    cfg.clone()
                };
                let _ = save_config(&state.config_path, &updated);
                let payload = build_config_payload(&state);
                let _ = app.emit(EVENT_CONFIG_UPDATED, &payload);
            }
            "toggle_autostart" => {
                let next = !is_auto_start_enabled();
                if let Err(err) = set_auto_start(next) {
                    eprintln!("Failed to update Windows auto-start: {err}");
                }
                let state = app.state::<AppState>();
                let payload = build_config_payload(&state);
                let _ = app.emit(EVENT_CONFIG_UPDATED, &payload);
            }
            "reset_position" => {
                let state = app.state::<AppState>();
                reset_mascot_to_default(app, &state.config_path, &state.user_config);
            }
            "quit" => {
                app.exit(0);
            }
            _ => {}
        })
        .setup(move |app| {
            let handle = app.handle().clone();

            // Start request-scoped global hotkeys (Alt+Y, Alt+N, Alt+S).
            let hk_handle = handle.clone();
            let hk_queue = Arc::clone(&queue_for_setup);
            let hk_tracker = Arc::clone(&tracker_for_setup);
            let hk_config = Arc::clone(&user_config_for_setup);
            let hotkeys = Arc::new(HotkeyController::start(move |action| {
                let delegate_outside = {
                    let cfg = hk_config.lock().unwrap_or_else(|e| e.into_inner());
                    cfg.delegate_outside_sandbox
                };
                let (effective_action, resolved_meta, snapshot, activity) = {
                    let mut guard = hk_queue.lock().unwrap_or_else(|e| e.into_inner());
                    let is_outside = guard.front_is_outside_sandbox();
                    let user_action = match action {
                        HotkeyAction::Approve if delegate_outside && is_outside => {
                            UserAction::HandoffToAgent
                        }
                        HotkeyAction::Approve => UserAction::Approve,
                        HotkeyAction::Deny => UserAction::Deny,
                        HotkeyAction::ApproveForSession if delegate_outside && is_outside => {
                            // Session grants are disabled when delegating outside-sandbox requests.
                            return;
                        }
                        HotkeyAction::ApproveForSession => UserAction::ApproveForSession,
                    };
                    let meta = guard.resolve_front_with_meta(user_action);
                    let snapshot = guard.snapshot();
                    let activity = guard.activity_snapshot();
                    (user_action, meta, snapshot, activity)
                };
                if let Some(meta) = resolved_meta {
                    let mut focus_hint_after = None;
                    {
                        let mut t = hk_tracker.lock().unwrap_or_else(|e| e.into_inner());
                        match effective_action {
                            UserAction::Approve | UserAction::ApproveForSession => {
                                let detail = working_detail_for_approval(
                                    &meta.agent,
                                    meta.bypass_sandbox,
                                    false,
                                );
                                t.set_session_state_with_hint(
                                    meta.agent,
                                    meta.session_id,
                                    MascotState::Working,
                                    Some(detail),
                                    meta.window_hint,
                                    Instant::now(),
                                );
                                let _ = hk_handle.emit(EVENT_SOUND_CUE, "approve");
                            }
                            UserAction::Deny => {
                                t.set_session_state_with_hint(
                                    meta.agent,
                                    meta.session_id,
                                    MascotState::Thinking,
                                    Some("Command denied, waiting for agent...".to_string()),
                                    meta.window_hint,
                                    Instant::now(),
                                );
                                let _ = hk_handle.emit(EVENT_SOUND_CUE, "deny");
                            }
                            UserAction::HandoffToAgent => {
                                let detail = format!("Confirming in {}...", meta.agent);
                                focus_hint_after = meta
                                    .window_hint
                                    .clone()
                                    .or_else(|| t.active_window_hint().map(|(_, h)| h));
                                t.set_session_state_with_hint(
                                    meta.agent,
                                    meta.session_id,
                                    MascotState::Working,
                                    Some(detail),
                                    meta.window_hint,
                                    Instant::now(),
                                );
                            }
                        }
                    }
                    let _ = hk_handle.emit(EVENT_ACTIVITY_UPDATED, &activity);
                    let state = hk_handle.state::<AppState>();
                    sync_ui_and_hotkeys(&hk_handle, &state.tracker, &state.hotkeys, &snapshot, false);
                    if let Some(hint) = focus_hint_after {
                        let _ = focus_agent_window(&hint);
                    }
                }
            }));

            app.manage(AppState {
                queue: Arc::clone(&queue_for_setup),
                tracker: Arc::clone(&tracker_for_setup),
                hotkeys: Arc::clone(&hotkeys),
                user_config: Arc::clone(&user_config_for_setup),
                config_path: config_path_for_setup.clone(),
                drag_offset: Mutex::new(None),
            });

            if initial_mascot_size != config::DEFAULT_MASCOT_SIZE {
                apply_mascot_size(&handle, initial_mascot_size);
            }
            restore_mascot_position(&handle, &config_path_for_setup);

            // Native Windows System Tray icon (quick Show/Hide mascot for screen-sharing,
            // Control Center, Settings, Mute, Reset position, Quit).
            let tray_focus_agent =
                MenuItemBuilder::with_id("focus_agent", "Open active agent").build(app)?;
            let tray_toggle_mascot =
                MenuItemBuilder::with_id("toggle_mascot", "Show / Hide mascot").build(app)?;
            let tray_toggle_card =
                MenuItemBuilder::with_id("toggle_card", "Open Control Center").build(app)?;
            let tray_settings =
                MenuItemBuilder::with_id("open_settings", "Settings...").build(app)?;
            let tray_mute =
                MenuItemBuilder::with_id("toggle_mute", "Mute / Unmute sounds").build(app)?;
            let tray_reset =
                MenuItemBuilder::with_id("reset_position", "Reset position").build(app)?;
            let tray_quit = MenuItemBuilder::with_id("quit", "Quit").build(app)?;
            let tray_menu = MenuBuilder::new(app)
                .item(&tray_focus_agent)
                .separator()
                .item(&tray_toggle_mascot)
                .item(&tray_toggle_card)
                .item(&tray_settings)
                .separator()
                .item(&tray_mute)
                .item(&tray_reset)
                .separator()
                .item(&tray_quit)
                .build()?;

            let mut tray_builder = TrayIconBuilder::with_id("glowy-tray")
                .tooltip("Glowy — AI Agent Gatekeeper")
                .menu(&tray_menu)
                .show_menu_on_left_click(false)
                .on_tray_icon_event(|tray, event| match event {
                    TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } => {
                        let app = tray.app_handle();
                        let state = app.state::<AppState>();
                        toggle_card_window(app, &state);
                    }
                    TrayIconEvent::DoubleClick {
                        button: MouseButton::Left,
                        ..
                    } => {
                        let app = tray.app_handle();
                        toggle_mascot_visibility(app);
                    }
                    _ => {}
                });
            if let Some(icon) = app.default_window_icon().cloned() {
                tray_builder = tray_builder.icon(icon);
            }
            let _tray = tray_builder.build(app)?;

            if let Some(settings) = app.get_webview_window("settings") {
                let settings_clone = settings.clone();
                settings.on_window_event(move |event| {
                    if let WindowEvent::CloseRequested { api, .. } = event {
                        api.prevent_close();
                        let _ = settings_clone.hide();
                    }
                });
            }

            // Auto-hide the Control Center card on focus loss ONLY when no approval
            // request is pending (active permission requests stay pinned on screen).
            if let Some(card) = app.get_webview_window("card") {
                let card_clone = card.clone();
                let blur_queue = Arc::clone(&queue_for_setup);
                card.on_window_event(move |event| {
                    if let WindowEvent::Focused(false) = event {
                        let has_pending = {
                            let q = blur_queue.lock().unwrap_or_else(|e| e.into_inner());
                            q.snapshot().pending_count > 0
                        };
                        if !has_pending {
                            let _ = card_clone.hide();
                        }
                    }
                });
            }

            if let Some(mascot) = app.get_webview_window("mascot") {
                let move_handle = handle.clone();
                let move_save_tx = save_tx_for_setup.clone();
                mascot.on_window_event(move |event| {
                    if let WindowEvent::Moved(pos) = event {
                        let _ = move_save_tx.send(SavedPosition { x: pos.x, y: pos.y });
                        if let Some(card) = move_handle.get_webview_window("card") {
                            if card.is_visible().unwrap_or(false) {
                                position_card_relative_to_mascot(&move_handle);
                            }
                        }
                    }
                });
            }

            // Watchdog & `done` auto-return ticker (runs every 500ms).
            let tick_handle = handle.clone();
            let tick_queue = Arc::clone(&queue_for_setup);
            let tick_tracker = Arc::clone(&tracker_for_setup);
            std::thread::spawn(move || loop {
                std::thread::sleep(Duration::from_millis(500));
                let changed = {
                    let mut guard = tick_tracker.lock().unwrap_or_else(|e| e.into_inner());
                    guard.expire(Instant::now())
                };
                if changed {
                    let pending = {
                        let q = tick_queue.lock().unwrap_or_else(|e| e.into_inner());
                        q.snapshot().pending_count
                    };
                    emit_mascot_status(&tick_handle, &tick_tracker, pending);
                }
            });

            // Start Windows Named Pipe IPC server in a background thread.
            let ipc_handle = handle.clone();
            let ipc_queue = Arc::clone(&queue_for_setup);
            let ipc_tracker = Arc::clone(&tracker_for_setup);
            let ipc_hotkeys = Arc::clone(&hotkeys);
            let ipc_config = Arc::clone(&user_config_for_setup);
            std::thread::spawn(move || {
                let endpoint = match glowy_ipc::default_endpoint() {
                    Ok(ep) => ep,
                    Err(err) => {
                        eprintln!("Glowy IPC endpoint error: {err}");
                        return;
                    }
                };

                if let Err(err) = glowy_ipc::serve_forever(&endpoint, move |msg| match msg {
                    IpcRequest::Approval(req) => IpcResponse::Decision(handle_approval_request(
                        &ipc_handle,
                        &ipc_queue,
                        &ipc_tracker,
                        &ipc_hotkeys,
                        &ipc_config,
                        req,
                    )),
                    IpcRequest::State(ev) => {
                        handle_state_event(&ipc_handle, &ipc_queue, &ipc_tracker, ev);
                        IpcResponse::Ack
                    }
                }) {
                    eprintln!("Glowy IPC server stopped: {err}");
                }
            });

            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running Glowy");
}
