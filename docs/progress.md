# Glowy — Development Progress

## Current Milestone
**Milestone 15 (a–d) — Claude Code Support (ADR-020, ADR-021)** — *Implemented on `feat/m15-claude-code`; awaiting CI and a live Claude Code test before opening the PR*
*(See `docs/roadmap.md` for upcoming Milestones 14–15.)*

## Environment Check
- OS: Windows 11
- Rust: `rustc 1.94.0`, `cargo 1.94.0` (`stable-x86_64-pc-windows-msvc`)
- Linker: Visual Studio 2019 Build Tools (`14.29.30133`, `vcvars64.bat`) verified working
- Node.js / npm: `v22.0.0` / `10.5.1`
- WebView2 Runtime: `158.0.4370.61`
- Tauri v2: `tauri 2.13.0` compiled natively via `cargo` (vanilla HTML/CSS/JS frontend, no `node_modules`)

## What Was Fixed in Live Integration Hardening (ADR-015)
- **Opt-in `glowy-hook` JSONL diagnostics**: added `--log-file <path>`, `GLOWY_HOOK_LOG`, and `%LOCALAPPDATA%\Glowy\hook-debug.enabled` marker support (off by default) to inspect exact live Antigravity `SessionStart`, `PreInvocation`, `PreToolUse`, `PostToolUse`, and `Stop` payloads.
- **Duplicate approval prompts & non-shell tool prompts**:
  - Identified and resolved two real hook-merging conflicts: active `"coucou"` in `~/.gemini/config/hooks.json` returning `{"decision":"ask"}` (overriding Glowy's `{"decision":"allow"}` and forcing prompts on `update_steps`) and same-name `"glowy-gatekeeper"` merging between `.agents/hooks.json` and global `hooks.json` (fixed by renaming `.agents/hooks.json` key to `"glowy-workspace-dev"`).
  - Added automatic conflicting `PreToolUse` hook detection + `-DisableConflictingHooks` to `scripts/install-windows.ps1`.
  - Allowed workspace-less `run_command` payloads to display `(unspecified)` in Glowy instead of falling back to `force_ask`.
- **Premature `Idle` during long/background commands**: replaced the 90s single inactivity timeout with separate configurable `thinking_watchdog_secs` (`300`s default) and `working_watchdog_secs` (`1800`s default, `0` = disabled) in `config.json`.
- **Visible `Done` (green) state**: increased `DEFAULT_DONE_HOLD_SECS` from `2`s to `5`s, mapped helper subagent `Stop` (`rootConversationId != conversationId`) to `Idle`, and ranked `Done` above `Thinking` so completed turns always display their green completion hold.
- **24-hour approval timeout & `BypassSandbox` isolation**: increased default `PreToolUse` timeout to `86400s` (`86340s` internal, configurable via `-ApprovalTimeoutSecs`), added `Wait-Process` + retry + auto-restart to `install-windows.ps1`, and scoped `SessionGrantKey` (`Alt+S`) by `bypass_sandbox` with an `[Outside Sandbox]` card annotation.

## What Was Built in Milestone 6
- `scripts/install-windows.ps1` & `scripts/uninstall-windows.ps1`: per-user Windows 11 installer/uninstaller requiring zero administrator privileges, working from both portable GitHub Release zips and local `target\release\` builds, safely merging/removing only `"glowy-gatekeeper"` in `%USERPROFILE%\.gemini\config\hooks.json` (UTF-8 without BOM), with auto-start disabled by default.
- `README.md` (English): full documentation covering features, fail-safe security model, permissions/privacy footprint, installation (release zip & source), clean uninstallation, `config.json` options, and modular architecture.
- `LICENSE`: MIT License.
- `.github/workflows/ci.yml` & `.github/workflows/release.yml`: automated Windows test/build CI and tagged `v*.*.*` portable release zip + SHA-256 checksum publisher.

## Milestones Checklist
- [x] **Milestone 1**: Hook only (`PreToolUse` in `.agents/hooks.json`, terminal confirmation without touching `stdin`/`stdout`, error-case tests) — *committed (`6fcc9e3`)*
- [x] **Milestone 2**: Small Tauri v2 window with command, Approve & Deny connected to hook via Named Pipe — *committed (`023a468`)*
- [x] **Milestone 3**: Mascot window (always-on-top, draggable, saved position, off-screen reset, right-click menu, global shortcuts `Alt+Y`/`Alt+N`/`Alt+S`) — *committed (`b329389`)*
- [x] **Milestone 4**: Full mascot states (`idle`, `thinking`, `working`, `request`, `done`) with colored circle component — *committed (`719b153`)*
- [x] **Milestone 5**: Animated mascot (original concept art sprites + 60 fps rig) & Glow Design System card — *committed (`8ff168d`)*
- [x] **Milestone 6**: Per-user Windows installer/uninstaller, README, MIT license, GitHub Actions CI & release workflows — *committed (`d43e6b3`, `422b923`)*
- [x] **Live Antigravity Integration Hardening (ADR-015)**: Opt-in hook diagnostics, `hooks.json` conflict detection, separate `thinking`/`working` watchdogs (`300s`/`1800s`), subagent `Stop` cleanup, and `5s` `Done` hold — *committed (`cced180`, `d61bddb`)*
- [x] **Milestone 7**: Control Center in `card` (in-memory `Recent` history, `Alt+S` grant revocation, live timer, subtle hover tooltip)
- [x] **Milestone 8**: Click squish, Pokémon-style KO Easter Egg overlay (preserving all existing 60 fps animations), and Web Audio API sound cues with 1-click Mute
- [x] **Milestone 9**: Dedicated Dark Glass `settings` window with live config reload, mascot size (`S/M/L`), skin selector architecture, and read-only hook health status — *committed (`f6303d6`, `53ecf5b`)*
- [x] **Milestone 10**: Deterministic local Risk Highlighter (`apps/glowy/src/risk.rs`), Control Center auto-hide on blur (only when no request is pending), `Esc` close shortcut, and `docs/roadmap.md`
- [x] **Milestone 11**: Native Windows System Tray icon (`TrayIconBuilder`) with 1-click *Show/Hide Mascot* for screen sharing, Control Center, Settings, Mute, Reset position, and Quit
- [x] **Milestone 12**: Integrated Hook Diagnostics in Settings → Status (`hook-debug.enabled` toggle, latest 15 `hook-debug.jsonl` entries via `textContent`, Clear log), agent-neutral `BypassSandbox` host-confirmation notices in approval card + `Working` tooltip, opt-in `delegate_outside_sandbox` handoff toggle (`Open {Agent}` → `force_ask` + window focus), and agent-neutral `WindowHint` + Win32 `Open {Agent}` focus (1-click on `Done`, Control Center button, context menu & tray)
- [x] **Milestone 13**: Opt-in Command Allowlist (`Settings → Rules`) with 1-click recommended presets (`git status/diff/log`, `cargo test/check/clippy`, `Get-Date`), strict anti-chaining & anti-`BypassSandbox` safety guards, `Rule` badge in Recent history, and reliable `setPointerCapture` + `GetCursorPos` mascot dragging
- [x] **Milestone 15a**: Agent-neutral hook engine. `HookEvent` moved to `crates/protocol` (with `is_gatekeeper()`), `AdapterKind` dispatch in `crates/hook/src/adapter.rs`, `--agent` sniffing for panic and argument-error fallbacks, `AgentKind::ClaudeCode`, and neutral console-prompt wording. No behavior change for Antigravity. *(CI green on PR #1, commit `100a5c7`.)*
- [ ] **Milestones 15b–15d**: `crates/adapter-claude-code` (`PermissionRequest` gate, lifecycle states), host window PID resolution, installer/uninstaller `-Agent claude-code|all` with `scripts/glowy-claude-hooks.ps1` (+ PowerShell tests), Settings → Status *Claude Code Hook* card, CI artifacts, README. *(Pending CI and live test.)*

## Environment Notes
- Some development machines have no Rust toolchain; rely on GitHub Actions CI (`test-windows`, which runs on `feat/**` pushes and uploads `glowy-windows-x64-<sha>` artifacts) to compile, test, and obtain binaries for live testing.

## Deferred
- Live command logs
- Stop/kill button
- Mica/Acrylic backdrop
- Sound effects
