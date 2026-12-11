# Glowy — Development Progress

## Current Milestone
**Milestone 2 — Tauri v2 Approval Window + Windows Named Pipe IPC** — *Ready for User Verification*

## Environment Check
- OS: Windows 11
- Rust: `rustc 1.94.0`, `cargo 1.94.0` (`stable-x86_64-pc-windows-msvc`)
- Linker: Visual Studio 2019 Build Tools (`14.29.30133`, `vcvars64.bat`) verified working
- Node.js / npm: `v22.0.0` / `10.5.1`
- WebView2 Runtime: `158.0.4370.61`
- Tauri v2: `tauri 2.13.0` compiled natively via `cargo` (vanilla HTML/CSS/JS frontend, no `node_modules`)

## What Was Built in Milestone 2
- `crates/ipc`: Windows Named Pipe transport (`\\.\pipe\glowy-<user-SID>`) with protected DACL restricted to the current user SID and `PIPE_REJECT_REMOTE_CLIENTS` enabled, isolated under `src/platform/`.
- `crates/hook`: `glowy-hook` now defaults to Named Pipe mode (`--prompt-mode pipe`), returning `force_ask` (or `deny` with `--fallback deny`) immediately with exit code `0` if Glowy is closed, unreachable, or times out.
- `apps/glowy`: Tauri v2 desktop app with:
  - Background Named Pipe server feeding a thread-safe FIFO `ApprovalQueue` (multi-agent, multi-session).
  - Strict session grant cache (`agent + session_id + exact command + exact working_dir`).
  - Minimal vanilla HTML/CSS/JS frontend (`apps/glowy/ui/`) rendering full command and working directory strictly as plain text via `textContent`, with Approve / Approve for Session / Deny buttons and queue counter (`1 of N pending`).

## Milestones Checklist
- [x] **Milestone 1**: Hook only (`PreToolUse` in `.agents/hooks.json`, terminal confirmation without touching `stdin`/`stdout`, error-case tests) — *verified live & committed*
- [x] **Milestone 2**: Small Tauri v2 window with command, Approve & Deny connected to hook via Named Pipe — *awaiting user sign-off*
- [ ] **Milestone 3**: Mascot window (always-on-top, draggable, saved position, off-screen reset, right-click menu, global shortcuts `Alt+Y`/`Alt+N`/`Alt+S`)
- [ ] **Milestone 4**: Full mascot states (`idle`, `thinking`, `working`, `request`, `done`) with colored circle component
- [ ] **Milestone 5**: Animated mascot clips (WebM/WebP)
- [ ] **Milestone 6**: README (overview, permissions, install/uninstall), license, GitHub Actions release workflow

## Deferred
- Live command logs
- Stop/kill button
- Mica/Acrylic backdrop
- Sound effects
