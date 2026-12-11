//! Multi-session mascot state machine with priority resolution, configurable
//! `done` hold duration, and inactivity watchdog.

use glowy_protocol::{AgentKind, MascotState, StateEvent};
use serde::Serialize;
use std::collections::HashMap;
use std::time::{Duration, Instant};

const INACTIVITY_WATCHDOG_SECS: u64 = 90;

#[derive(Debug, Clone)]
struct SessionEntry {
    state: MascotState,
    detail: Option<String>,
    updated_at: Instant,
}

/// Aggregated visual status pushed to both the mascot and the card windows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EffectiveStatus {
    pub state: MascotState,
    pub pending_count: usize,
    pub agent: Option<String>,
    pub session_id: Option<String>,
    pub detail: Option<String>,
}

pub struct SessionTracker {
    sessions: HashMap<(AgentKind, String), SessionEntry>,
    done_hold: Duration,
    inactivity_timeout: Duration,
}

impl SessionTracker {
    pub fn new(done_hold_secs: u64) -> Self {
        Self {
            sessions: HashMap::new(),
            done_hold: Duration::from_secs(done_hold_secs),
            inactivity_timeout: Duration::from_secs(INACTIVITY_WATCHDOG_SECS),
        }
    }

    pub fn update_event(&mut self, event: StateEvent, now: Instant) {
        self.sessions.insert(
            (event.agent, event.session_id),
            SessionEntry {
                state: event.state,
                detail: event.detail,
                updated_at: now,
            },
        );
    }

    pub fn set_session_state(
        &mut self,
        agent: AgentKind,
        session_id: String,
        state: MascotState,
        detail: Option<String>,
        now: Instant,
    ) {
        self.sessions.insert(
            (agent, session_id),
            SessionEntry {
                state,
                detail,
                updated_at: now,
            },
        );
    }

    /// Expires `done` states past `done_hold` (if > 0) and stale `thinking`/`working`
    /// sessions past the inactivity watchdog. Returns `true` if any session changed.
    pub fn expire(&mut self, now: Instant) -> bool {
        let mut changed = false;
        for entry in self.sessions.values_mut() {
            let elapsed = now.saturating_duration_since(entry.updated_at);
            match entry.state {
                MascotState::Done if !self.done_hold.is_zero() && elapsed >= self.done_hold => {
                    entry.state = MascotState::Idle;
                    entry.detail = None;
                    entry.updated_at = now;
                    changed = true;
                }
                MascotState::Thinking | MascotState::Working
                    if elapsed >= self.inactivity_timeout =>
                {
                    entry.state = MascotState::Idle;
                    entry.detail = None;
                    entry.updated_at = now;
                    changed = true;
                }
                _ => {}
            }
        }
        changed
    }

    /// Computes the highest-priority status across all sessions.
    /// Priority: `request` > `working` > `thinking` > `done` > `idle`.
    pub fn effective_status(&self, pending_count: usize) -> EffectiveStatus {
        if pending_count > 0 {
            return EffectiveStatus {
                state: MascotState::Request,
                pending_count,
                agent: None,
                session_id: None,
                detail: Some("Waiting for approval".to_string()),
            };
        }

        let best = self
            .sessions
            .iter()
            .filter(|(_, e)| e.state != MascotState::Idle)
            .max_by_key(|(_, e)| (priority_rank(e.state), e.updated_at));

        match best {
            Some(((agent, session_id), entry)) => EffectiveStatus {
                state: entry.state,
                pending_count: 0,
                agent: Some(agent.to_string()),
                session_id: Some(session_id.clone()),
                detail: entry.detail.clone(),
            },
            None => EffectiveStatus {
                state: MascotState::Idle,
                pending_count: 0,
                agent: None,
                session_id: None,
                detail: None,
            },
        }
    }
}

fn priority_rank(state: MascotState) -> u8 {
    match state {
        MascotState::Idle => 0,
        MascotState::Done => 1,
        MascotState::Thinking => 2,
        MascotState::Working => 3,
        MascotState::Request => 4,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_state_priority_across_sessions() {
        let now = Instant::now();
        let mut tracker = SessionTracker::new(2);

        tracker.set_session_state(
            AgentKind::Antigravity,
            "s1".to_string(),
            MascotState::Thinking,
            None,
            now,
        );
        assert_eq!(tracker.effective_status(0).state, MascotState::Thinking);

        tracker.set_session_state(
            AgentKind::Antigravity,
            "s2".to_string(),
            MascotState::Working,
            None,
            now,
        );
        assert_eq!(tracker.effective_status(0).state, MascotState::Working);

        // Request always takes top priority when queue is non-empty.
        assert_eq!(tracker.effective_status(1).state, MascotState::Request);
    }

    #[test]
    fn done_expires_after_configured_hold_duration() {
        let start = Instant::now();
        let mut tracker = SessionTracker::new(2);

        tracker.set_session_state(
            AgentKind::Antigravity,
            "s1".to_string(),
            MascotState::Done,
            Some("Done".to_string()),
            start,
        );
        assert_eq!(tracker.effective_status(0).state, MascotState::Done);

        assert!(!tracker.expire(start + Duration::from_secs(1)));
        assert_eq!(tracker.effective_status(0).state, MascotState::Done);

        assert!(tracker.expire(start + Duration::from_secs(2)));
        assert_eq!(tracker.effective_status(0).state, MascotState::Idle);
    }

    #[test]
    fn done_hold_zero_does_not_auto_expire() {
        let start = Instant::now();
        let mut tracker = SessionTracker::new(0);
        tracker.set_session_state(
            AgentKind::Antigravity,
            "s1".to_string(),
            MascotState::Done,
            None,
            start,
        );
        assert!(!tracker.expire(start + Duration::from_secs(60)));
        assert_eq!(tracker.effective_status(0).state, MascotState::Done);
    }

    #[test]
    fn inactivity_watchdog_resets_stuck_working_session() {
        let start = Instant::now();
        let mut tracker = SessionTracker::new(2);
        tracker.set_session_state(
            AgentKind::Antigravity,
            "s1".to_string(),
            MascotState::Working,
            None,
            start,
        );
        assert!(!tracker.expire(start + Duration::from_secs(30)));
        assert!(tracker.expire(start + Duration::from_secs(95)));
        assert_eq!(tracker.effective_status(0).state, MascotState::Idle);
    }
}
