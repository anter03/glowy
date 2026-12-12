//! Glowy Tauri v2 desktop backend.
//!
//! Manages two windows:
//! - `mascot`: 64x64 transparent always-on-top draggable overlay with right-click menu.
//! - `card`: borderless approval/status card positioned inward from the mascot.

mod config;
mod platform;
mod queue;
mod state;

use config::{default_config_path, load_config, save_config, SavedPosition};
use glowy_protocol::{
    ApprovalDecision, ApprovalRequest, IpcRequest, IpcResponse, MascotState, StateEvent,
};
use platform::{
    all_work_areas, compute_card_position, default_mascot_position, is_auto_start_enabled,
    is_rect_visible_on_any_monitor, primary_work_area, set_auto_start, HotkeyAction,
    HotkeyController,
};
use queue::{ApprovalQueue, EnqueueOutcome, QueueSnapshot, UserAction};
use state::{EffectiveStatus, SessionTracker};
use std::path::PathBuf;
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::menu::{CheckMenuItemBuilder, MenuBuilder, MenuItemBuilder};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, State, WindowEvent};

const EVENT_QUEUE_UPDATED: &str = "queue-updated";
const EVENT_MASCOT_STATE: &str = "mascot-state";

const MASCOT_MARGIN_PX: i32 = 16;
const CARD_GAP_PX: i32 = 10;

struct AppState {
    queue: Arc<Mutex<ApprovalQueue>>,
    tracker: Arc<Mutex<SessionTracker>>,
    hotkeys: Arc<HotkeyController>,
    config_path: PathBuf,
}

#[tauri::command]
fn get_queue_state(state: State<'_, AppState>) -> QueueSnapshot {
    let guard = state.queue.lock().unwrap_or_else(|e| e.into_inner());
    guard.snapshot()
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
        other => return Err(format!("unsupported action: {other}")),
    };

    let (resolved_meta, snapshot) = {
        let mut guard = state.queue.lock().unwrap_or_else(|e| e.into_inner());
        let meta = guard.resolve_with_meta(queue_id, parsed_action);
        let snapshot = guard.snapshot();
        (meta, snapshot)
    };

    if let Some((agent, session_id)) = resolved_meta {
        let mut tracker = state.tracker.lock().unwrap_or_else(|e| e.into_inner());
        match parsed_action {
            UserAction::Approve | UserAction::ApproveForSession => {
                tracker.set_session_state(
                    agent,
                    session_id,
                    MascotState::Working,
                    Some("Executing approved command...".to_string()),
                    Instant::now(),
                );
            }
            UserAction::Deny => {
                tracker.set_session_state(
                    agent,
                    session_id,
                    MascotState::Thinking,
                    Some("Command denied, waiting for agent...".to_string()),
                    Instant::now(),
                );
            }
        }
    }

    sync_ui_and_hotkeys(&app, &state.tracker, &state.hotkeys, &snapshot, false);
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
        let status = {
            let tracker = state.tracker.lock().unwrap_or_else(|e| e.into_inner());
            tracker.effective_status(snapshot.pending_count)
        };
        let _ = app.emit(EVENT_QUEUE_UPDATED, &snapshot);
        let _ = app.emit(EVENT_MASCOT_STATE, &status);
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
    let autostart_item = CheckMenuItemBuilder::with_id("toggle_autostart", "Avvia con Windows")
        .checked(is_auto_start_enabled())
        .build(&app)
        .map_err(|e| e.to_string())?;
    let reset_item = MenuItemBuilder::with_id("reset_position", "Reimposta posizione")
        .build(&app)
        .map_err(|e| e.to_string())?;
    let quit_item = MenuItemBuilder::with_id("quit", "Esci")
        .build(&app)
        .map_err(|e| e.to_string())?;
    let menu = MenuBuilder::new(&app)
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
        .unwrap_or((532, 396));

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
        .unwrap_or(112);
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

fn start_debounced_config_saver(config_path: PathBuf) -> mpsc::Sender<SavedPosition> {
    let (tx, rx) = mpsc::channel::<SavedPosition>();
    std::thread::spawn(move || {
        while let Ok(mut latest) = rx.recv() {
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

fn handle_approval_request(
    app: &AppHandle,
    queue: &Arc<Mutex<ApprovalQueue>>,
    tracker: &Arc<Mutex<SessionTracker>>,
    hotkeys: &Arc<HotkeyController>,
    request: ApprovalRequest,
) -> ApprovalDecision {
    let agent = request.agent.clone();
    let session_id = request.session_id.clone();

    let (outcome, snapshot) = {
        let mut guard = queue.lock().unwrap_or_else(|e| e.into_inner());
        let outcome = guard.enqueue(request);
        let snapshot = guard.snapshot();
        (outcome, snapshot)
    };

    match outcome {
        EnqueueOutcome::AutoApprovedBySession => {
            {
                let mut t = tracker.lock().unwrap_or_else(|e| e.into_inner());
                t.set_session_state(
                    agent,
                    session_id,
                    MascotState::Working,
                    Some("Executing session-approved command...".to_string()),
                    Instant::now(),
                );
            }
            emit_mascot_status(app, tracker, snapshot.pending_count);
            ApprovalDecision::Approve
        }
        EnqueueOutcome::Queued { receiver, .. } => {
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
    {
        let mut guard = tracker.lock().unwrap_or_else(|e| e.into_inner());
        guard.update_event(event, Instant::now());
    }
    let pending_count = {
        let q = queue.lock().unwrap_or_else(|e| e.into_inner());
        q.snapshot().pending_count
    };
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
    let save_tx = start_debounced_config_saver(config_path.clone());

    let queue_for_setup = Arc::clone(&queue);
    let tracker_for_setup = Arc::clone(&tracker);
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
            "toggle_autostart" => {
                let next = !is_auto_start_enabled();
                if let Err(err) = set_auto_start(next) {
                    eprintln!("Failed to update Windows auto-start: {err}");
                }
            }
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
            let hk_tracker = Arc::clone(&tracker_for_setup);
            let hotkeys = Arc::new(HotkeyController::start(move |action| {
                let user_action = match action {
                    HotkeyAction::Approve => UserAction::Approve,
                    HotkeyAction::Deny => UserAction::Deny,
                    HotkeyAction::ApproveForSession => UserAction::ApproveForSession,
                };
                let (resolved_meta, snapshot) = {
                    let mut guard = hk_queue.lock().unwrap_or_else(|e| e.into_inner());
                    let meta = guard.resolve_front_with_meta(user_action);
                    let snapshot = guard.snapshot();
                    (meta, snapshot)
                };
                if let Some((agent, session_id)) = resolved_meta {
                    {
                        let mut t = hk_tracker.lock().unwrap_or_else(|e| e.into_inner());
                        match user_action {
                            UserAction::Approve | UserAction::ApproveForSession => {
                                t.set_session_state(
                                    agent,
                                    session_id,
                                    MascotState::Working,
                                    Some("Executing approved command...".to_string()),
                                    Instant::now(),
                                );
                            }
                            UserAction::Deny => {
                                t.set_session_state(
                                    agent,
                                    session_id,
                                    MascotState::Thinking,
                                    Some("Command denied, waiting for agent...".to_string()),
                                    Instant::now(),
                                );
                            }
                        }
                    }
                    let state = hk_handle.state::<AppState>();
                    sync_ui_and_hotkeys(&hk_handle, &state.tracker, &state.hotkeys, &snapshot, false);
                }
            }));

            app.manage(AppState {
                queue: Arc::clone(&queue_for_setup),
                tracker: Arc::clone(&tracker_for_setup),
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
