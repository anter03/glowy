//! Multi-session mascot state machine with priority resolution, configurable
//! `done` hold duration, and inactivity watchdog.

use crate::config::{DEFAULT_THINKING_WATCHDOG_SECS, DEFAULT_WORKING_WATCHDOG_SECS};
use glowy_protocol::{AgentKind, MascotState, StateEvent, WindowHint};
use serde::Serialize;
use std::collections::HashMap;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[derive(Debug, Clone)]
struct SessionEntry {
    state: MascotState,
    detail: Option<String>,
    window_hint: Option<WindowHint>,
    updated_at: Instant,
    since_unix_ms: u64,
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
    pub since_unix_ms: Option<u64>,
    pub can_focus_agent: bool,
    pub focus_agent_label: Option<String>,
}

pub struct SessionTracker {
    sessions: HashMap<(AgentKind, String), SessionEntry>,
    last_agent: Option<(AgentKind, Option<WindowHint>)>,
    done_hold: Duration,
    thinking_timeout: Duration,
    working_timeout: Duration,
}

impl SessionTracker {
    #[allow(dead_code)]
    pub fn new(done_hold_secs: u64) -> Self {
        Self::with_watchdogs(
            done_hold_secs,
            DEFAULT_THINKING_WATCHDOG_SECS,
            DEFAULT_WORKING_WATCHDOG_SECS,
        )
    }

    pub fn with_watchdogs(
        done_hold_secs: u64,
        thinking_watchdog_secs: u64,
        working_watchdog_secs: u64,
    ) -> Self {
        Self {
            sessions: HashMap::new(),
            last_agent: None,
            done_hold: Duration::from_secs(done_hold_secs),
            thinking_timeout: Duration::from_secs(thinking_watchdog_secs),
            working_timeout: Duration::from_secs(working_watchdog_secs),
        }
    }

    pub fn update_timeouts(
        &mut self,
        done_hold_secs: u64,
        thinking_watchdog_secs: u64,
        working_watchdog_secs: u64,
    ) {
        self.done_hold = Duration::from_secs(done_hold_secs);
        self.thinking_timeout = Duration::from_secs(thinking_watchdog_secs);
        self.working_timeout = Duration::from_secs(working_watchdog_secs);
    }

    pub fn dismiss_done(&mut self, now: Instant) -> bool {
        let mut changed = false;
        let ts = now_unix_ms();
        for entry in self.sessions.values_mut() {
            if entry.state == MascotState::Done {
                entry.state = MascotState::Idle;
                entry.detail = None;
                entry.updated_at = now;
                entry.since_unix_ms = ts;
                changed = true;
            }
        }
        changed
    }

    pub fn update_event(&mut self, event: StateEvent, now: Instant) {
        self.set_session_state_with_hint(
            event.agent,
            event.session_id,
            event.state,
            event.detail,
            event.window_hint,
            now,
        );
    }

    pub fn record_agent_hint(
        &mut self,
        agent: &AgentKind,
        session_id: &str,
        window_hint: Option<WindowHint>,
    ) {
        let valid_hint = window_hint.filter(|h| !h.is_empty());
        if let Some(ref hint) = valid_hint {
            let key = (agent.clone(), session_id.to_string());
            if let Some(entry) = self.sessions.get_mut(&key) {
                entry.window_hint = Some(hint.clone());
            }
            self.last_agent = Some((agent.clone(), Some(hint.clone())));
        } else if self.last_agent.is_none() {
            self.last_agent = Some((agent.clone(), None));
        }
    }

    #[allow(dead_code)]
    pub fn set_session_state(
        &mut self,
        agent: AgentKind,
        session_id: String,
        state: MascotState,
        detail: Option<String>,
        now: Instant,
    ) {
        self.set_session_state_with_hint(agent, session_id, state, detail, None, now);
    }

    pub fn set_session_state_with_hint(
        &mut self,
        agent: AgentKind,
        session_id: String,
        state: MascotState,
        detail: Option<String>,
        window_hint: Option<WindowHint>,
        now: Instant,
    ) {
        let key = (agent.clone(), session_id);
        let prev = self.sessions.get(&key);
        let since_unix_ms = match prev {
            Some(p) if p.state == state => p.since_unix_ms,
            _ => now_unix_ms(),
        };
        let merged_hint = window_hint
            .filter(|h| !h.is_empty())
            .or_else(|| prev.and_then(|p| p.window_hint.clone()));

        if let Some(ref hint) = merged_hint {
            self.last_agent = Some((agent, Some(hint.clone())));
        } else {
            let prev_last_hint = self
                .last_agent
                .as_ref()
                .filter(|(a, _)| a == &agent)
                .and_then(|(_, h)| h.clone());
            self.last_agent = Some((agent, prev_last_hint));
        }

        self.sessions.insert(
            key,
            SessionEntry {
                state,
                detail,
                window_hint: merged_hint,
                updated_at: now,
                since_unix_ms,
            },
        );
    }

    /// Returns the best available `(agent_display_name, WindowHint)` for focusing
    /// the active or most recently seen agent window.
    pub fn active_window_hint(&self) -> Option<(String, WindowHint)> {
        let active_best = self
            .sessions
            .iter()
            .filter(|(_, e)| e.state != MascotState::Idle)
            .max_by_key(|(_, e)| (priority_rank(e.state), e.updated_at));

        if let Some(((agent, _), entry)) = active_best {
            if let Some(ref hint) = entry.window_hint {
                if !hint.is_empty() {
                    return Some((agent.to_string(), hint.clone()));
                }
            }
        }

        if let Some((ref agent, Some(ref hint))) = self.last_agent {
            if !hint.is_empty() {
                return Some((agent.to_string(), hint.clone()));
            }
        }

        None
    }

    /// Expires `done` states past `done_hold` (if > 0) and stale `thinking`/`working`
    /// sessions past their respective watchdogs (if > 0). Returns `true` if any changed.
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
                MascotState::Thinking
                    if !self.thinking_timeout.is_zero() && elapsed >= self.thinking_timeout =>
                {
                    entry.state = MascotState::Idle;
                    entry.detail = None;
                    entry.updated_at = now;
                    changed = true;
                }
                MascotState::Working
                    if !self.working_timeout.is_zero() && elapsed >= self.working_timeout =>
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
    /// Priority: `request` > `working` > `done` > `thinking` > `idle`.
    ///
    /// Placing `done` above `thinking` ensures a completed top-level conversation
    /// always displays its emerald-green hold window even if another tab was left
    /// in `thinking` (while subagent `Stop` events map to `idle` in the adapter).
    pub fn effective_status(&self, pending_count: usize) -> EffectiveStatus {
        let focus_info = self.active_window_hint();
        let can_focus_agent = focus_info.is_some();
        let focus_agent_label = focus_info.map(|(name, _)| name);

        if pending_count > 0 {
            return EffectiveStatus {
                state: MascotState::Request,
                pending_count,
                agent: None,
                session_id: None,
                detail: Some("Waiting for approval".to_string()),
                since_unix_ms: Some(now_unix_ms()),
                can_focus_agent,
                focus_agent_label,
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
                since_unix_ms: Some(entry.since_unix_ms),
                can_focus_agent,
                focus_agent_label,
            },
            None => EffectiveStatus {
                state: MascotState::Idle,
                pending_count: 0,
                agent: self.last_agent.as_ref().map(|(a, _)| a.to_string()),
                session_id: None,
                detail: None,
                since_unix_ms: None,
                can_focus_agent,
                focus_agent_label,
            },
        }
    }
}

fn priority_rank(state: MascotState) -> u8 {
    match state {
        MascotState::Idle => 0,
        MascotState::Thinking => 1,
        MascotState::Done => 2,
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
        let mut tracker = SessionTracker::new(5);

        tracker.set_session_state(
            AgentKind::Antigravity,
            "s1".to_string(),
            MascotState::Thinking,
            None,
            now,
        );
        assert_eq!(tracker.effective_status(0).state, MascotState::Thinking);

        // Completed top-level session `Done` is visible above another tab's `Thinking`,
        // then smoothly falls back to `Thinking` once `done_hold` expires.
        tracker.set_session_state(
            AgentKind::Antigravity,
            "s3".to_string(),
            MascotState::Done,
            None,
            now,
        );
        assert_eq!(tracker.effective_status(0).state, MascotState::Done);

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
        let mut tracker = SessionTracker::new(5);

        tracker.set_session_state(
            AgentKind::Antigravity,
            "s1".to_string(),
            MascotState::Done,
            Some("Done".to_string()),
            start,
        );
        assert_eq!(tracker.effective_status(0).state, MascotState::Done);

        assert!(!tracker.expire(start + Duration::from_secs(4)));
        assert_eq!(tracker.effective_status(0).state, MascotState::Done);

        assert!(tracker.expire(start + Duration::from_secs(5)));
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
    fn separate_thinking_and_working_watchdogs_keep_long_builds_active() {
        let start = Instant::now();
        let mut tracker = SessionTracker::with_watchdogs(5, 300, 1800);

        tracker.set_session_state(
            AgentKind::Antigravity,
            "think-sess".to_string(),
            MascotState::Thinking,
            None,
            start,
        );
        tracker.set_session_state(
            AgentKind::Antigravity,
            "build-sess".to_string(),
            MascotState::Working,
            Some("Background task still running...".to_string()),
            start,
        );

        // At 4 minutes (> old 90s limit), both Thinking and Working are still active.
        assert!(!tracker.expire(start + Duration::from_secs(240)));
        assert_eq!(tracker.effective_status(0).state, MascotState::Working);

        // At 6 minutes, Thinking expires (300s) while Working (1800s) stays active.
        assert!(tracker.expire(start + Duration::from_secs(360)));
        assert_eq!(tracker.effective_status(0).state, MascotState::Working);

        // At 31 minutes, Working finally expires to Idle.
        assert!(tracker.expire(start + Duration::from_secs(1860)));
        assert_eq!(tracker.effective_status(0).state, MascotState::Idle);

        // Watchdog value of 0 disables automatic expiry.
        let mut no_wd = SessionTracker::with_watchdogs(5, 0, 0);
        no_wd.set_session_state(
            AgentKind::Antigravity,
            "long-job".to_string(),
            MascotState::Working,
            None,
            start,
        );
        assert!(!no_wd.expire(start + Duration::from_secs(7200)));
        assert_eq!(no_wd.effective_status(0).state, MascotState::Working);
    }

    #[test]
    fn live_timeout_updates_and_dismiss_done_work_without_restart() {
        let start = Instant::now();
        let mut tracker = SessionTracker::with_watchdogs(0, 300, 1800);
        tracker.set_session_state(
            AgentKind::Antigravity,
            "s1".to_string(),
            MascotState::Done,
            Some("Task completed".to_string()),
            start,
        );
        assert!(tracker.effective_status(0).since_unix_ms.is_some());
        assert!(!tracker.expire(start + Duration::from_secs(60)));

        // Dismiss Done explicitly (e.g. clicking mascot when done_hold_secs == 0).
        assert!(tracker.dismiss_done(start + Duration::from_secs(61)));
        assert_eq!(tracker.effective_status(0).state, MascotState::Idle);

        // Live timeout update applies immediately.
        tracker.update_timeouts(3, 60, 120);
        tracker.set_session_state(
            AgentKind::Antigravity,
            "s1".to_string(),
            MascotState::Done,
            None,
            start,
        );
        assert!(tracker.expire(start + Duration::from_secs(3)));
        assert_eq!(tracker.effective_status(0).state, MascotState::Idle);
    }

    #[test]
    fn preserves_window_hint_across_events_and_idle() {
        let now = Instant::now();
        let mut tracker = SessionTracker::new(5);
        assert!(!tracker.effective_status(0).can_focus_agent);

        let hint = WindowHint {
            process_names: vec!["Antigravity".to_string()],
            title_keywords: vec!["glowy".to_string(), "Antigravity".to_string()],
            host_pid: None,
        };
        tracker.set_session_state_with_hint(
            AgentKind::Antigravity,
            "s1".to_string(),
            MascotState::Working,
            Some("Executing — check Antigravity if host confirmation appears...".to_string()),
            Some(hint.clone()),
            now,
        );
        let st = tracker.effective_status(0);
        assert!(st.can_focus_agent);
        assert_eq!(st.focus_agent_label.as_deref(), Some("Antigravity"));

        // Subsequent event without a hint preserves the session's hint and last_agent.
        tracker.set_session_state_with_hint(
            AgentKind::Antigravity,
            "s1".to_string(),
            MascotState::Idle,
            None,
            None,
            now + Duration::from_secs(1),
        );
        let idle = tracker.effective_status(0);
        assert_eq!(idle.state, MascotState::Idle);
        assert!(idle.can_focus_agent);
        assert_eq!(tracker.active_window_hint(), Some(("Antigravity".to_string(), hint)));
    }
}
