//! Opt-in local command allowlist rules with strict shell-safety guards.
//!
//! Rules are strictly opt-in (empty by default) and NEVER auto-approve:
//! - non-shell tools (`ActionKind::Other`),
//! - `BypassSandbox: true` requests, or
//! - commands containing shell chaining, piping, redirection, or subshells
//!   (`&&`, `||`, `;`, `|`, `>`, `<`, `$(`, backticks, or newlines).

use glowy_protocol::{ActionKind, ApprovalRequest};
use serde::{Deserialize, Serialize};

fn default_rule_enabled() -> bool {
    true
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleMatchKind {
    Exact,
    Prefix,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AllowlistRule {
    pub id: String,
    pub pattern: String,
    pub match_kind: RuleMatchKind,
    #[serde(default = "default_rule_enabled")]
    pub enabled: bool,
}

/// Curated read-only / verification presets that users can add with 1 click.
pub fn recommended_presets() -> Vec<AllowlistRule> {
    [
        ("preset-git-status", "git status", RuleMatchKind::Prefix),
        ("preset-git-diff", "git diff", RuleMatchKind::Prefix),
        ("preset-git-log", "git log", RuleMatchKind::Prefix),
        ("preset-cargo-test", "cargo test", RuleMatchKind::Prefix),
        ("preset-cargo-check", "cargo check", RuleMatchKind::Prefix),
        ("preset-cargo-clippy", "cargo clippy", RuleMatchKind::Prefix),
        ("preset-get-date", "Get-Date", RuleMatchKind::Exact),
    ]
    .into_iter()
    .map(|(id, pattern, match_kind)| AllowlistRule {
        id: id.to_string(),
        pattern: pattern.to_string(),
        match_kind,
        enabled: true,
    })
    .collect()
}

/// Returns `true` if the command contains shell chaining, piping, redirection,
/// command substitution, or multiline breaks that could smuggle a second command.
pub fn has_shell_chaining_or_redirection(command: &str) -> bool {
    if command.contains('\n') || command.contains('\r') {
        return true;
    }
    ["&&", "||", ";", "|", ">", "<", "$(", "`"]
        .iter()
        .any(|token| command.contains(token))
}

/// Checks whether a single enabled rule safely matches an incoming `ApprovalRequest`.
pub fn matches_rule(rule: &AllowlistRule, request: &ApprovalRequest) -> bool {
    if !rule.enabled || request.action != ActionKind::RunCommand || request.bypass_sandbox {
        return false;
    }

    let pattern = rule.pattern.trim();
    if pattern.is_empty() {
        return false;
    }

    let cmd = request.command.trim();
    if cmd.is_empty() || has_shell_chaining_or_redirection(cmd) {
        return false;
    }

    match rule.match_kind {
        RuleMatchKind::Exact => cmd == pattern,
        RuleMatchKind::Prefix => {
            if cmd == pattern {
                return true;
            }
            if let Some(rest) = cmd.strip_prefix(pattern) {
                rest.as_bytes()
                    .first()
                    .is_some_and(|b| b.is_ascii_whitespace())
            } else {
                false
            }
        }
    }
}

pub fn find_matching_rule<'a>(
    rules: &'a [AllowlistRule],
    request: &ApprovalRequest,
) -> Option<&'a AllowlistRule> {
    rules.iter().find(|rule| matches_rule(rule, request))
}

#[cfg(test)]
mod tests {
    use super::*;
    use glowy_protocol::AgentKind;

    fn req(cmd: &str, bypass_sandbox: bool) -> ApprovalRequest {
        ApprovalRequest {
            request_id: "t1".to_string(),
            agent: AgentKind::Antigravity,
            session_id: "s1".to_string(),
            action: ActionKind::RunCommand,
            tool_name: "run_command".to_string(),
            command: cmd.to_string(),
            working_dir: "C:\\repo".to_string(),
            explanation: None,
            bypass_sandbox,
            window_hint: None,
        }
    }

    #[test]
    fn prefix_rule_matches_word_boundary_and_blocks_shell_chaining() {
        let rules = recommended_presets();

        assert!(find_matching_rule(&rules, &req("git status", false)).is_some());
        assert!(find_matching_rule(&rules, &req("git status -s", false)).is_some());
        assert!(find_matching_rule(&rules, &req("cargo test --workspace --offline", false)).is_some());
        assert!(find_matching_rule(&rules, &req("Get-Date", false)).is_some());

        // Exact rule does not match extra args.
        assert!(find_matching_rule(&rules, &req("Get-Date -Format o", false)).is_none());

        // Prefix rule requires whitespace boundary.
        assert!(find_matching_rule(&rules, &req("git status_evil", false)).is_none());

        // Chaining / piping / redirection / subshells are strictly rejected.
        assert!(find_matching_rule(&rules, &req("git status && rm -rf .", false)).is_none());
        assert!(find_matching_rule(&rules, &req("git diff | iex", false)).is_none());
        assert!(find_matching_rule(&rules, &req("git log; whoami", false)).is_none());
        assert!(find_matching_rule(&rules, &req("git diff > out.txt", false)).is_none());
        assert!(find_matching_rule(&rules, &req("git status\nwhoami", false)).is_none());

        // Outside-sandbox requests are never auto-approved by allowlist rules.
        assert!(find_matching_rule(&rules, &req("git status", true)).is_none());
    }
}
