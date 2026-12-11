//! Glowy Tauri v2 desktop backend.
//!
//! Manages two windows:
//! - `mascot`: 64x64 transparent always-on-top draggable overlay with right-click menu.
//! - `card`: borderless approval/status card positioned inward from the mascot.

mod config;
mod platform;
mod queue;

use config::{default_config_path, load_config, save_config, SavedPosition};
use glowy_protocol::{ApprovalDecision, ApprovalRequest, MascotState};
use platform::{
    all_work_areas, compute_card_position, default_mascot_position, is_rect_visible_on_any_monitor,
    primary_work_area, HotkeyAction, HotkeyController,
};
use queue::{ApprovalQueue, EnqueueOutcome, QueueSnapshot, UserAction};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::menu::{MenuBuilder, MenuItemBuilder};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, State, WindowEvent};

const EVENT_QUEUE_UPDATED: &str = "queue-updated";
const EVENT_MASCOT_STATE: &str = "mascot-state";

const MASCOT_MARGIN_PX: i32 = 16;
const CARD_GAP_PX: i32 = 10;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct MascotStatePayload {
    state: MascotState,
    pending_count: usize,
}

struct AppState {
    queue: Arc<Mutex<ApprovalQueue>>,
    hotkeys: Arc<HotkeyController>,
    config_path: PathBuf,
}

#[tauri::command]
fn get_queue_state(state: State<'_, AppState>) -> QueueSnapshot {
    let guard = state.queue.lock().unwrap_or_else(|e| e.into_inner());
    guard.snapshot()
}

#[tauri::command]
fn get_mascot_state(state: State<'_, AppState>) -> MascotStatePayload {
    let guard = state.queue.lock().unwrap_or_else(|e| e.into_inner());
    let snap = guard.snapshot();
    mascot_payload_from_snapshot(&snap)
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
        other => return Err(format!("unsupported action: {other}")),
    };

    let snapshot = {
        let mut guard = state.queue.lock().unwrap_or_else(|e| e.into_inner());
        guard.resolve(queue_id, parsed_action);
        guard.snapshot()
    };

    sync_ui_and_hotkeys(&app, &state.hotkeys, &snapshot, false);
    Ok(snapshot)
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

#[tauri::command]
fn toggle_card(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    let Some(card) = app.get_webview_window("card") else {
        return Ok(());
    };
    let visible = card.is_visible().unwrap_or(false);
    if visible {
        let _ = card.hide();
    } else {
        let snapshot = {
            let guard = state.queue.lock().unwrap_or_else(|e| e.into_inner());
            guard.snapshot()
        };
        let _ = app.emit(EVENT_QUEUE_UPDATED, &snapshot);
        position_card_relative_to_mascot(&app);
        let _ = card.show();
        let _ = card.set_focus();
    }
    Ok(())
}

#[tauri::command]
fn hide_card(app: AppHandle) {
    if let Some(card) = app.get_webview_window("card") {
        let _ = card.hide();
    }
}

#[tauri::command]
fn show_mascot_menu(app: AppHandle) -> Result<(), String> {
    let Some(mascot) = app.get_webview_window("mascot") else {
        return Ok(());
    };
    let reset_item = MenuItemBuilder::with_id("reset_position", "Reimposta posizione")
        .build(&app)
        .map_err(|e| e.to_string())?;
    let quit_item = MenuItemBuilder::with_id("quit", "Esci")
        .build(&app)
        .map_err(|e| e.to_string())?;
    let menu = MenuBuilder::new(&app)
        .item(&reset_item)
        .separator()
        .item(&quit_item)
        .build()
        .map_err(|e| e.to_string())?;

    mascot.popup_menu(&menu).map_err(|e| e.to_string())
}

fn mascot_payload_from_snapshot(snapshot: &QueueSnapshot) -> MascotStatePayload {
    let state = if snapshot.pending_count > 0 {
        MascotState::Request
    } else {
        MascotState::Idle
    };
    MascotStatePayload {
        state,
        pending_count: snapshot.pending_count,
    }
}

fn sync_ui_and_hotkeys(
    app: &AppHandle,
    hotkeys: &HotkeyController,
    snapshot: &QueueSnapshot,
    auto_open_card: bool,
) {
    let has_request = snapshot.pending_count > 0;
    hotkeys.set_active(has_request);

    let _ = app.emit(EVENT_QUEUE_UPDATED, snapshot);
    let _ = app.emit(EVENT_MASCOT_STATE, mascot_payload_from_snapshot(snapshot));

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
        .unwrap_or(64);
    let (card_w, card_h) = card
        .outer_size()
        .map(|s| (s.width as i32, s.height as i32))
        .unwrap_or((480, 380));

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

fn reset_mascot_to_default(app: &AppHandle, config_path: &std::path::Path) {
    let Some(mascot) = app.get_webview_window("mascot") else {
        return;
    };
    let m_size = mascot
        .outer_size()
        .map(|s| s.width as i32)
        .unwrap_or(64);
    let primary = primary_work_area();
    let (x, y) = default_mascot_position(primary, m_size, MASCOT_MARGIN_PX);
    let _ = mascot.set_position(PhysicalPosition::new(x, y));

    let mut cfg = load_config(config_path);
    cfg.mascot_position = Some(SavedPosition { x, y });
    let _ = save_config(config_path, &cfg);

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
        .unwrap_or(64);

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

fn start_debounced_config_saver(config_path: PathBuf) -> mpsc::Sender<SavedPosition> {
    let (tx, rx) = mpsc::channel::<SavedPosition>();
    std::thread::spawn(move || {
        while let Ok(mut latest) = rx.recv() {
            // Coalesce rapid drag move events before writing config.json.
            while let Ok(newer) = rx.recv_timeout(Duration::from_millis(250)) {
                latest = newer;
            }
            let mut cfg = load_config(&config_path);
            cfg.mascot_position = Some(latest);
            let _ = save_config(&config_path, &cfg);
        }
    });
    tx
}

fn handle_ipc_request(
    app: &AppHandle,
    queue: &Arc<Mutex<ApprovalQueue>>,
    hotkeys: &Arc<HotkeyController>,
    request: ApprovalRequest,
) -> ApprovalDecision {
    let (outcome, snapshot) = {
        let mut guard = queue.lock().unwrap_or_else(|e| e.into_inner());
        let outcome = guard.enqueue(request);
        let snapshot = guard.snapshot();
        (outcome, snapshot)
    };

    match outcome {
        EnqueueOutcome::AutoApprovedBySession => ApprovalDecision::Approve,
        EnqueueOutcome::Queued { receiver, .. } => {
            sync_ui_and_hotkeys(app, hotkeys, &snapshot, true);

            receiver.recv().unwrap_or_else(|_| ApprovalDecision::FallbackAsk {
                reason: "Glowy window closed before a decision was made".to_string(),
            })
        }
    }
}

pub fn run() {
    let queue = Arc::new(Mutex::new(ApprovalQueue::default()));
    let config_path = default_config_path();
    let save_tx = start_debounced_config_saver(config_path.clone());

    let queue_for_setup = Arc::clone(&queue);
    let config_path_for_setup = config_path.clone();
    let save_tx_for_setup = save_tx.clone();

    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            get_queue_state,
            get_mascot_state,
            respond_request,
            start_mascot_drag,
            toggle_card,
            hide_card,
            show_mascot_menu,
        ])
        .on_menu_event(|app, event| match event.id().as_ref() {
            "reset_position" => {
                let state = app.state::<AppState>();
                reset_mascot_to_default(app, &state.config_path);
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
            let hotkeys = Arc::new(HotkeyController::start(move |action| {
                let user_action = match action {
                    HotkeyAction::Approve => UserAction::Approve,
                    HotkeyAction::Deny => UserAction::Deny,
                    HotkeyAction::ApproveForSession => UserAction::ApproveForSession,
                };
                let (resolved, snapshot) = {
                    let mut guard = hk_queue.lock().unwrap_or_else(|e| e.into_inner());
                    let resolved = guard.resolve_front(user_action);
                    let snapshot = guard.snapshot();
                    (resolved, snapshot)
                };
                if resolved {
                    let state = hk_handle.state::<AppState>();
                    sync_ui_and_hotkeys(&hk_handle, &state.hotkeys, &snapshot, false);
                }
            }));

            app.manage(AppState {
                queue: Arc::clone(&queue_for_setup),
                hotkeys: Arc::clone(&hotkeys),
                config_path: config_path_for_setup.clone(),
            });

            restore_mascot_position(&handle, &config_path_for_setup);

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

            // Start Windows Named Pipe IPC server in a background thread.
            let ipc_handle = handle.clone();
            let ipc_queue = Arc::clone(&queue_for_setup);
            let ipc_hotkeys = Arc::clone(&hotkeys);
            std::thread::spawn(move || {
                let endpoint = match glowy_ipc::default_endpoint() {
                    Ok(ep) => ep,
                    Err(err) => {
                        eprintln!("Glowy IPC endpoint error: {err}");
                        return;
                    }
                };

                if let Err(err) = glowy_ipc::serve_forever(&endpoint, move |req| {
                    handle_ipc_request(&ipc_handle, &ipc_queue, &ipc_hotkeys, req)
                }) {
                    eprintln!("Glowy IPC server stopped: {err}");
                }
            });

            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running Glowy");
}
