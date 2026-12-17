# Glowy — Product & Engineering Roadmap

This document tracks prioritized post-Milestone 9 improvements for Glowy so ideas stay organized across sessions.

## Milestone 10 — Risk Highlighter, Blur Auto-Hide & Esc Key *(Completed)*
- **Deterministic Risk Highlighter (`apps/glowy/src/risk.rs`)**: Local rule-based classifier (zero AI, zero network) that flags high-risk (`rm -rf`, `Remove-Item -Recurse -Force`, `git push --force`, `git reset --hard`, `curl | sh`, `iwr | iex`, `Set-ExecutionPolicy`, etc.) and medium-risk (`BypassSandbox: true`, `git push`, package publish) commands with a clear visual pill badge in the approval card.
- **Control Center auto-hide on blur**: Automatically closes the `card` window when clicking outside while in `Idle`/`Thinking`/`Working`/`Done`, while keeping active `Request` approval cards pinned on screen.
- **Keyboard ergonomics**: `Esc` closes the Control Center (when no request is pending) and closes the Settings window.

## Milestone 11 — System Tray & Screen-Share Hide *(Completed)*
- Native Windows System Tray icon with quick actions: *Show/Hide Mascot* (1-click hide during screen sharing/calls), *Open Control Center*, *Mute Sounds*, *Settings*, and *Quit*.

## Milestone 12 — Integrated Hook Diagnostics, Host-Confirmation Notices & Agent-Neutral Window Focus *(Completed)*
- **Integrated Hook Diagnostics (`Settings → Status`)**: 1-click toggle for `%LOCALAPPDATA%\Glowy\hook-debug.enabled`, live viewer for the latest 15 `hook-debug.jsonl` records via `textContent`, plus Refresh and Clear log actions.
- **Agent-Neutral Host-Confirmation Notices**: Explicit warning in the approval card when `bypass_sandbox == true` and explicit `Working` detail + tooltip (`Executing — check {Agent} if host confirmation appears...`) until `PostToolUse`.
- **Agent-Neutral Window Focus (`Open {Agent}`)**: Optional `WindowHint` in `crates/protocol` populated by adapters, isolated Win32 window scoring/focus in `platform/windows.rs`, 1-click mascot focus on `Done`, plus `Open {Agent}` button in Control Center, mascot context menu, and System Tray.

## Milestone 13 — Persistent Opt-In Allowlist (`Settings → Rules`) & Reliable Mascot Drag *(Completed)*
- Dedicated **Rules** tab in Settings for user-curated `Exact`/`Prefix` read-only allowlist rules with 1-click recommended presets (`git status`, `git diff`, `git log`, `cargo test`, `cargo check`, `cargo clippy`, `Get-Date`), strictly opt-in, 1-click toggleable/deletable, and guarded against `BypassSandbox` and shell chaining/piping/redirection (`&&`, `||`, `;`, `|`, `>`, `<`, `$(`, backticks).
- Replaced `WM_NCLBUTTONDOWN` drag with `setPointerCapture` + Win32 `GetCursorPos` for reliable mascot dragging.

## Milestone 14 — Custom Mascot Skins (`%LOCALAPPDATA%\Glowy\skins\`)
- Dynamic skin pack loader reading custom sprite sets (`idle/thinking/working/request/done.webp` or `.png`) from `%LOCALAPPDATA%\Glowy\skins\<pack>\` and exposing them live in Settings → **Appearance & Skins**.

## Milestone 15 — Multi-Agent Adapters & `v0.1.0` Public Release
- **15a** *(Implemented, pending local verification)*: Agent-neutral hook engine (`HookEvent` in `crates/protocol`, `AdapterKind` dispatch in `crates/hook/src/adapter.rs`, `AgentKind::ClaudeCode`). See ADR-020.
- **15b**: `crates/adapter-claude-code` gating on Claude Code `PermissionRequest`, lifecycle state mapping, and tests built from captured live payloads.
- **15c**: Installer, uninstaller, and Settings → Status diagnostics for `~/.claude/settings.json` (exec-form `args`, explicit `timeout`).
- **15d**: Claude Code host window focus (Windows Terminal / VS Code / Claude desktop) via `WindowHint.host_pid`, plus README updates.
- Further adapter crates (e.g. `crates/adapter-gemini-cli`) reusing the existing `protocol`, `ipc`, and FIFO queue unchanged.
- Global hotkey (e.g. `Alt+G`) to toggle the Control Center and a small pending-count badge on the mascot when `pending_count >= 2`.
- Tag `v0.1.0` to trigger `.github/workflows/release.yml` and publish `glowy-v0.1.0-windows-x64.zip` + `SHA256SUMS.txt` on GitHub Releases.
