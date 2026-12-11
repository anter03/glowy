//! Glowy Tauri v2 desktop backend.

mod queue;

use glowy_protocol::{ApprovalDecision, ApprovalRequest};
use queue::{ApprovalQueue, EnqueueOutcome, QueueSnapshot, UserAction};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager, State};

const EVENT_QUEUE_UPDATED: &str = "queue-updated";

struct AppState {
    queue: Arc<Mutex<ApprovalQueue>>,
}

#[tauri::command]
fn get_queue_state(state: State<'_, AppState>) -> QueueSnapshot {
    let guard = state.queue.lock().unwrap_or_else(|e| e.into_inner());
    guard.snapshot()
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

    let _ = app.emit(EVENT_QUEUE_UPDATED, &snapshot);
    Ok(snapshot)
}

fn handle_ipc_request(
    app: &AppHandle,
    queue: &Arc<Mutex<ApprovalQueue>>,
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
            let _ = app.emit(EVENT_QUEUE_UPDATED, &snapshot);
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.show();
                let _ = window.set_focus();
            }

            receiver.recv().unwrap_or_else(|_| ApprovalDecision::FallbackAsk {
                reason: "Glowy window closed before a decision was made".to_string(),
            })
        }
    }
}

pub fn run() {
    let queue = Arc::new(Mutex::new(ApprovalQueue::default()));
    let queue_for_server = Arc::clone(&queue);

    tauri::Builder::default()
        .manage(AppState { queue })
        .invoke_handler(tauri::generate_handler![get_queue_state, respond_request])
        .setup(move |app| {
            let handle = app.handle().clone();
            let queue_arc = Arc::clone(&queue_for_server);

            std::thread::spawn(move || {
                let endpoint = match glowy_ipc::default_endpoint() {
                    Ok(ep) => ep,
                    Err(err) => {
                        eprintln!("Glowy IPC endpoint error: {err}");
                        return;
                    }
                };

                let handler_handle = handle.clone();
                if let Err(err) = glowy_ipc::serve_forever(&endpoint, move |req| {
                    handle_ipc_request(&handler_handle, &queue_arc, req)
                }) {
                    eprintln!("Glowy IPC server stopped: {err}");
                }
            });

            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running Glowy");
}
