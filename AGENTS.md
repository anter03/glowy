---
description: Project guardrails, security invariants, and milestone workflow for Glowy.
---

# Glowy — Workspace Rules

## Collaboration & Documentation
- Communicate with the user in **Italian**; write all code, comments, docs, and README in **English**.
- Work strictly milestone by milestone: stop at the end of each milestone, explain how to test it, and wait for explicit user approval before moving to the next one.
- Before major architectural choices, present at most 2–3 options with pros, cons, and a recommendation.
- Never install global packages or change system/global settings (including `~/.gemini/config/hooks.json`) without asking first.
- Keep `docs/decisions.md` and `docs/progress.md` up to date so any new session can resume cleanly.

## Architecture & Security Invariants
- **Fail-safe hooks**: Antigravity user/workspace `hooks.json` hooks **fail open** on non-zero exit codes, crashes, invalid JSON, or timeouts. Gatekeeper events in `glowy-hook` (Antigravity `PreToolUse`, Claude Code `PermissionRequest`/`PreToolUse`) must **always** exit `0` and emit valid output that never allows on any error, panic, unreachable app, or internal timeout (Antigravity: `force_ask` or `deny`; Claude Code: no decision `{}`, `ask`, or `deny`). Lifecycle hooks must never block or continue the agent. Keep internal timeout strictly shorter than the agent's hook timeout.
- **Plain-text command display**: Always display the full command and working directory without hidden truncation; render untrusted text in the UI exclusively via `textContent` (never `innerHTML`).
- **Strict session grants**: "Approve for session" (`Alt+S`) must match only the exact tuple `(agent, session_id, exact_command, exact_working_dir, bypass_sandbox)`.
- **Separation of concerns**: Keep agent specifics inside their adapter crates (`crates/adapter-antigravity`, `crates/adapter-claude-code`, dispatched only via `crates/hook/src/adapter.rs`), OS-specific APIs inside `platform/` modules, and mascot rendering isolated in `apps/glowy/ui/mascot-component.js` (keep interactive VFX as rig physics + perimeter SVG sparks; never draw overlays over the painted sprite face/eyes).
- **WebView2 multi-window parity**: Every Tauri window in `apps/glowy/tauri.conf.json` (`mascot`, `card`, `settings`) sharing the default WebView2 user-data folder must specify identical `additionalBrowserArgs`, otherwise secondary windows fail to initialize and crash the app on startup.
- Keep `.agents/hooks.json` set to `"enabled": false` during normal repo development so hooks do not interrupt build/dev commands.
