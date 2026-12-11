# Glowy — Development Progress

## Current Milestone
**Milestone 4 — Completed** — Ready to start **Milestone 5 (Animated Mascot Clips — WebM/WebP)**

## Environment Check
- OS: Windows 11
- Rust: `rustc 1.94.0`, `cargo 1.94.0` (`stable-x86_64-pc-windows-msvc`)
- Linker: Visual Studio 2019 Build Tools (`14.29.30133`, `vcvars64.bat`) verified working
- Node.js / npm: `v22.0.0` / `10.5.1`
- WebView2 Runtime: `158.0.4370.61`
- Tauri v2: `tauri 2.13.0` compiled natively via `cargo` (vanilla HTML/CSS/JS frontend, no `node_modules`)

## What Was Built in Milestone 4
- `crates/protocol` & `crates/ipc`: unified `IpcRequest` (`Approval` / `State`) and `IpcResponse` (`Decision` / `Ack`) envelopes over the existing per-user Windows Named Pipe.
- `crates/adapter-antigravity` & `crates/hook`: added `--event <SessionStart|PreInvocation|PreToolUse|PostToolUse|Stop>` support. Non-gatekeeper hooks forward `StateEvent`s and immediately return `{}` (or `{"decision":"stop"}` for `Stop`) with exit code `0` even if Glowy is closed.
- `apps/glowy/src/state.rs`: multi-session `SessionTracker` with priority `request > working > thinking > done > idle`, 90s inactivity watchdog, and configurable `done_hold_secs` (default `2`s in `%LOCALAPPDATA%\Glowy\config.json`, `0` holds indefinitely).
- `apps/glowy/ui/`: card and isolated mascot component display all 5 states with their designated colors (`idle` light blue, `thinking` yellow, `working` amber, `request` coral, `done` green).
- `.agents/hooks.json`: wired all 5 Antigravity lifecycle hooks (`SessionStart`, `PreInvocation`, `PreToolUse`, `PostToolUse`, `Stop`).

## Milestones Checklist
- [x] **Milestone 1**: Hook only (`PreToolUse` in `.agents/hooks.json`, terminal confirmation without touching `stdin`/`stdout`, error-case tests) — *committed (`6fcc9e3`)*
- [x] **Milestone 2**: Small Tauri v2 window with command, Approve & Deny connected to hook via Named Pipe — *committed (`023a468`)*
- [x] **Milestone 3**: Mascot window (always-on-top, draggable, saved position, off-screen reset, right-click menu, global shortcuts `Alt+Y`/`Alt+N`/`Alt+S`) — *committed (`b329389`)*
- [x] **Milestone 4**: Full mascot states (`idle`, `thinking`, `working`, `request`, `done`) with colored circle component — *verified & committed*
- [ ] **Milestone 5**: Animated mascot clips (WebM/WebP)
- [ ] **Milestone 6**: README (overview, permissions, install/uninstall), license, GitHub Actions release workflow

## Deferred
- Live command logs
- Stop/kill button
- Mica/Acrylic backdrop
- Sound effects
