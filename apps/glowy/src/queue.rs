//! FIFO approval queue supporting multiple concurrent agents and sessions,
//! plus strict per-session command grants.

use crate::risk::{assess_command_risk, RiskAssessment};
use crate::rules::{find_matching_rule, AllowlistRule};
use glowy_protocol::{AgentKind, ApprovalDecision, ApprovalRequest, SessionGrantKey, WindowHint};
use serde::Serialize;
use std::collections::{HashSet, VecDeque};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{SystemTime, UNIX_EPOCH};

/// Maximum number of resolved commands kept in memory for the Control Center.
const MAX_HISTORY_ENTRIES: usize = 20;

/// Serializable view of a resolved command kept purely in memory (never persisted to disk).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryEntry {
    pub id: u64,
    pub timestamp_unix_ms: u64,
    pub agent: String,
    pub session_id: String,
    pub tool_name: String,
    pub command: String,
    pub working_dir: String,
    pub bypass_sandbox: bool,
    pub outcome: String,
}

/// Snapshot of recent in-memory command history and active `Alt+S` session grants.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivitySnapshot {
    pub history: Vec<HistoryEntry>,
    pub grants: Vec<SessionGrantKey>,
}

fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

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
    pub bypass_sandbox: bool,
    pub risk: Option<RiskAssessment>,
}

/// Metadata returned when a pending request is resolved by user action.
#[derive(Debug, Clone)]
pub struct ResolvedRequestMeta {
    pub agent: AgentKind,
    pub session_id: String,
    pub bypass_sandbox: bool,
    pub window_hint: Option<WindowHint>,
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
    AutoApprovedByRule {
        rule_pattern: String,
    },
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
    HandoffToAgent,
}

#[derive(Default)]
pub struct ApprovalQueue {
    next_id: u64,
    next_history_id: u64,
    pending: VecDeque<PendingItem>,
    session_grants: HashSet<SessionGrantKey>,
    history: VecDeque<HistoryEntry>,
}

impl ApprovalQueue {
    fn record_history(&mut self, request: &ApprovalRequest, outcome: &str) {
        self.next_history_id += 1;
        let entry = HistoryEntry {
            id: self.next_history_id,
            timestamp_unix_ms: now_unix_ms(),
            agent: request.agent.to_string(),
            session_id: request.session_id.clone(),
            tool_name: request.tool_name.clone(),
            command: request.command.clone(),
            working_dir: request.working_dir.clone(),
            bypass_sandbox: request.bypass_sandbox,
            outcome: outcome.to_string(),
        };
        self.history.push_front(entry);
        while self.history.len() > MAX_HISTORY_ENTRIES {
            self.history.pop_back();
        }
    }

    #[allow(dead_code)]
    pub fn enqueue(&mut self, request: ApprovalRequest) -> EnqueueOutcome {
        self.enqueue_with_rules(request, &[])
    }

    pub fn enqueue_with_rules(
        &mut self,
        request: ApprovalRequest,
        rules: &[AllowlistRule],
    ) -> EnqueueOutcome {
        if self.session_grants.contains(&request.session_grant_key()) {
            self.record_history(&request, "auto_session");
            return EnqueueOutcome::AutoApprovedBySession;
        }

        if let Some(rule) = find_matching_rule(rules, &request) {
            self.record_history(&request, "auto_rule");
            return EnqueueOutcome::AutoApprovedByRule {
                rule_pattern: rule.pattern.clone(),
            };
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
    ) -> Option<ResolvedRequestMeta> {
        let pos = self.pending.iter().position(|item| item.queue_id == queue_id)?;
        let item = self.pending.remove(pos)?;
        let meta = ResolvedRequestMeta {
            agent: item.request.agent.clone(),
            session_id: item.request.session_id.clone(),
            bypass_sandbox: item.request.bypass_sandbox,
            window_hint: item.request.window_hint.clone(),
        };

        let (decision, outcome_label) = match action {
            UserAction::Approve => (ApprovalDecision::Approve, "approved"),
            UserAction::Deny => (
                ApprovalDecision::Deny {
                    reason: "Denied by user in Glowy".to_string(),
                },
                "denied",
            ),
            UserAction::ApproveForSession => {
                self.session_grants.insert(item.request.session_grant_key());
                (ApprovalDecision::ApproveForSession, "approved_session")
            }
            UserAction::HandoffToAgent => (
                ApprovalDecision::FallbackAsk {
                    reason: format!("Handed off to {} by user in Glowy", item.request.agent),
                },
                "handoff",
            ),
        };

        self.record_history(&item.request, outcome_label);
        let _ = item.responder.send(decision);
        Some(meta)
    }

    pub fn revoke_session_grant(&mut self, key: &SessionGrantKey) -> bool {
        self.session_grants.remove(key)
    }

    pub fn clear_session_grants(&mut self) -> usize {
        let count = self.session_grants.len();
        self.session_grants.clear();
        count
    }

    pub fn activity_snapshot(&self) -> ActivitySnapshot {
        let mut grants: Vec<SessionGrantKey> = self.session_grants.iter().cloned().collect();
        grants.sort_by(|a, b| {
            (&a.session_id, &a.command, &a.working_dir, a.bypass_sandbox)
                .cmp(&(&b.session_id, &b.command, &b.working_dir, b.bypass_sandbox))
        });
        ActivitySnapshot {
            history: self.history.iter().cloned().collect(),
            grants,
        }
    }

    pub fn front_is_outside_sandbox(&self) -> bool {
        self.pending
            .front()
            .map(|item| item.request.bypass_sandbox)
            .unwrap_or(false)
    }

    pub fn resolve_front_with_meta(
        &mut self,
        action: UserAction,
    ) -> Option<ResolvedRequestMeta> {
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
            bypass_sandbox: item.request.bypass_sandbox,
            risk: assess_command_risk(&item.request.command, item.request.bypass_sandbox),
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
            window_hint: None,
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

    #[test]
    fn records_bounded_in_memory_history_and_revokes_session_grants() {
        let mut q = ApprovalQueue::default();
        let req = make_req("sess-1", "cargo test", "C:\\repo");
        let key = req.session_grant_key();

        let id = match q.enqueue(req.clone()) {
            EnqueueOutcome::Queued { queue_id, .. } => queue_id,
            _ => panic!("expected queued"),
        };
        assert!(q.resolve(id, UserAction::ApproveForSession));
        assert!(matches!(
            q.enqueue(req.clone()),
            EnqueueOutcome::AutoApprovedBySession
        ));

        let activity = q.activity_snapshot();
        assert_eq!(activity.grants.len(), 1);
        assert_eq!(activity.grants[0], key);
        assert_eq!(activity.history.len(), 2);
        assert_eq!(activity.history[0].outcome, "auto_session");
        assert_eq!(activity.history[1].outcome, "approved_session");

        // Revoking the grant forces the next identical command back into the queue.
        assert!(q.revoke_session_grant(&key));
        assert!(q.activity_snapshot().grants.is_empty());
        assert!(matches!(
            q.enqueue(req),
            EnqueueOutcome::Queued { .. }
        ));

        // History caps at MAX_HISTORY_ENTRIES (20).
        for i in 0..25 {
            let r = make_req("sess-1", &format!("cmd-{i}"), "C:\\repo");
            if let EnqueueOutcome::Queued { queue_id, .. } = q.enqueue(r) {
                q.resolve(queue_id, UserAction::Approve);
            }
        }
        assert_eq!(q.activity_snapshot().history.len(), MAX_HISTORY_ENTRIES);
        assert_eq!(q.activity_snapshot().history[0].command, "cmd-24");
    }

    #[test]
    fn handoff_action_returns_fallback_ask_and_never_creates_session_grant() {
        let mut q = ApprovalQueue::default();
        let mut req = make_req("sess-1", "git push origin main", "C:\\repo");
        req.bypass_sandbox = true;

        let (id, rx) = match q.enqueue(req) {
            EnqueueOutcome::Queued { queue_id, receiver } => (queue_id, receiver),
            _ => panic!("expected queued"),
        };
        assert!(q.front_is_outside_sandbox());

        let meta = q
            .resolve_with_meta(id, UserAction::HandoffToAgent)
            .expect("handoff should resolve");
        assert!(meta.bypass_sandbox);
        assert!(matches!(
            rx.recv().unwrap(),
            ApprovalDecision::FallbackAsk { .. }
        ));

        let activity = q.activity_snapshot();
        assert!(activity.grants.is_empty());
        assert_eq!(activity.history.len(), 1);
        assert_eq!(activity.history[0].outcome, "handoff");
    }
}
