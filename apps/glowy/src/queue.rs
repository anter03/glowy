//! FIFO approval queue supporting multiple concurrent agents and sessions,
//! plus strict per-session command grants.

use glowy_protocol::{ApprovalDecision, ApprovalRequest, SessionGrantKey};
use serde::Serialize;
use std::collections::{HashSet, VecDeque};
use std::sync::mpsc::{self, Receiver, Sender};

/// Serializable view of the currently displayed approval request.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingRequestView {
    pub queue_id: u64,
    pub request_id: String,
    pub agent: String,
    pub session_id: String,
    pub tool_name: String,
    pub command: String,
    pub working_dir: String,
    pub explanation: Option<String>,
}

/// Snapshot pushed to the Tauri frontend whenever the queue changes.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueSnapshot {
    pub pending_count: usize,
    pub current: Option<PendingRequestView>,
}

struct PendingItem {
    queue_id: u64,
    request: ApprovalRequest,
    responder: Sender<ApprovalDecision>,
}

pub enum EnqueueOutcome {
    AutoApprovedBySession,
    Queued {
        #[allow(dead_code)]
        queue_id: u64,
        receiver: Receiver<ApprovalDecision>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UserAction {
    Approve,
    Deny,
    ApproveForSession,
}

#[derive(Default)]
pub struct ApprovalQueue {
    next_id: u64,
    pending: VecDeque<PendingItem>,
    session_grants: HashSet<SessionGrantKey>,
}

impl ApprovalQueue {
    pub fn enqueue(&mut self, request: ApprovalRequest) -> EnqueueOutcome {
        if self.session_grants.contains(&request.session_grant_key()) {
            return EnqueueOutcome::AutoApprovedBySession;
        }

        self.next_id += 1;
        let queue_id = self.next_id;
        let (tx, rx) = mpsc::channel();
        self.pending.push_back(PendingItem {
            queue_id,
            request,
            responder: tx,
        });

        EnqueueOutcome::Queued {
            queue_id,
            receiver: rx,
        }
    }

    pub fn resolve_with_meta(
        &mut self,
        queue_id: u64,
        action: UserAction,
    ) -> Option<(glowy_protocol::AgentKind, String)> {
        let pos = self.pending.iter().position(|item| item.queue_id == queue_id)?;
        let item = self.pending.remove(pos)?;
        let meta = (item.request.agent.clone(), item.request.session_id.clone());

        let decision = match action {
            UserAction::Approve => ApprovalDecision::Approve,
            UserAction::Deny => ApprovalDecision::Deny {
                reason: "Denied by user in Glowy".to_string(),
            },
            UserAction::ApproveForSession => {
                self.session_grants.insert(item.request.session_grant_key());
                ApprovalDecision::ApproveForSession
            }
        };

        let _ = item.responder.send(decision);
        Some(meta)
    }

    pub fn resolve_front_with_meta(
        &mut self,
        action: UserAction,
    ) -> Option<(glowy_protocol::AgentKind, String)> {
        let front_id = self.pending.front().map(|item| item.queue_id)?;
        self.resolve_with_meta(front_id, action)
    }

    #[allow(dead_code)]
    pub fn resolve(&mut self, queue_id: u64, action: UserAction) -> bool {
        self.resolve_with_meta(queue_id, action).is_some()
    }

    pub fn snapshot(&self) -> QueueSnapshot {
        let current = self.pending.front().map(|item| PendingRequestView {
            queue_id: item.queue_id,
            request_id: item.request.request_id.clone(),
            agent: item.request.agent.to_string(),
            session_id: item.request.session_id.clone(),
            tool_name: item.request.tool_name.clone(),
            command: item.request.command.clone(),
            working_dir: item.request.working_dir.clone(),
            explanation: item.request.explanation.clone(),
        });

        QueueSnapshot {
            pending_count: self.pending.len(),
            current,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glowy_protocol::{ActionKind, AgentKind};

    fn make_req(session: &str, cmd: &str, dir: &str) -> ApprovalRequest {
        ApprovalRequest {
            request_id: "toolu_1".to_string(),
            agent: AgentKind::Antigravity,
            session_id: session.to_string(),
            action: ActionKind::RunCommand,
            tool_name: "run_command".to_string(),
            command: cmd.to_string(),
            working_dir: dir.to_string(),
            explanation: None,
            bypass_sandbox: false,
        }
    }

    #[test]
    fn queues_multiple_sessions_in_fifo_order() {
        let mut q = ApprovalQueue::default();
        let (id1, rx1) = match q.enqueue(make_req("sess-a", "git status", "C:\\a")) {
            EnqueueOutcome::Queued { queue_id, receiver } => (queue_id, receiver),
            _ => panic!("expected queued"),
        };
        let (id2, rx2) = match q.enqueue(make_req("sess-b", "cargo test", "C:\\b")) {
            EnqueueOutcome::Queued { queue_id, receiver } => (queue_id, receiver),
            _ => panic!("expected queued"),
        };

        let snap = q.snapshot();
        assert_eq!(snap.pending_count, 2);
        assert_eq!(snap.current.unwrap().session_id, "sess-a");

        assert!(q.resolve(id1, UserAction::Approve));
        assert_eq!(rx1.recv().unwrap(), ApprovalDecision::Approve);

        let snap2 = q.snapshot();
        assert_eq!(snap2.pending_count, 1);
        assert_eq!(snap2.current.unwrap().session_id, "sess-b");

        assert!(q.resolve(id2, UserAction::Deny));
        assert!(matches!(rx2.recv().unwrap(), ApprovalDecision::Deny { .. }));
        assert_eq!(q.snapshot().pending_count, 0);
    }

    #[test]
    fn session_grant_only_matches_exact_command_dir_and_session() {
        let mut q = ApprovalQueue::default();
        let (id, rx) = match q.enqueue(make_req("sess-1", "git status", "C:\\repo")) {
            EnqueueOutcome::Queued { queue_id, receiver } => (queue_id, receiver),
            _ => panic!("expected queued"),
        };
        assert!(q.resolve(id, UserAction::ApproveForSession));
        assert_eq!(rx.recv().unwrap(), ApprovalDecision::ApproveForSession);

        // Identical tuple -> auto-approved.
        assert!(matches!(
            q.enqueue(make_req("sess-1", "git status", "C:\\repo")),
            EnqueueOutcome::AutoApprovedBySession
        ));

        // Different command, dir, or session -> must still be queued.
        assert!(matches!(
            q.enqueue(make_req("sess-1", "git status -s", "C:\\repo")),
            EnqueueOutcome::Queued { .. }
        ));
        assert!(matches!(
            q.enqueue(make_req("sess-1", "git status", "C:\\other")),
            EnqueueOutcome::Queued { .. }
        ));
        assert!(matches!(
            q.enqueue(make_req("sess-2", "git status", "C:\\repo")),
            EnqueueOutcome::Queued { .. }
        ));
    }
}
