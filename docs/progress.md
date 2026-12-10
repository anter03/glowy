# Glowy — Development Progress

## Current Milestone
**Milestone 2 — Tauri v2 Approval Window + Windows Named Pipe IPC** — *In Progress*

## Environment Check
- OS: Windows 11
- Rust: `rustc 1.94.0`, `cargo 1.94.0` (`stable-x86_64-pc-windows-msvc`)
- Linker: Visual Studio 2019 Build Tools (`14.29.30133`, `vcvars64.bat`) verified working
- Node.js / npm: `v22.0.0` / `10.5.1`
- WebView2 Runtime: `158.0.4370.61`
- Tauri CLI: not installed yet (needed from Milestone 2)

## What Was Built in Milestone 1
- Cargo workspace with clean separation:
  - `crates/protocol`: agent-neutral types (`ApprovalRequest`, `ApprovalDecision`, `MascotState`, `SessionGrantKey`, `FallbackMode`).
  - `crates/adapter-antigravity`: Antigravity `PreToolUse` camelCase stdin parser and strict protojson stdout serializer.
  - `crates/hook`: `glowy-hook` binary with fail-safe error/panic handling (always exits `0` with `force_ask` or `deny`, never `allow`), internal timeout guard, plain-text control-char sanitization without truncation, and Windows console prompt (`CONIN$` / `CONOUT$` with `AllocConsole` fallback) isolated under `src/platform/`.
- `.agents/hooks.json` configured for `PreToolUse` on `run_command` (`timeout: 120s`, hook internal timeout `110s`, `"enabled": false` by default during repo development).
- 20 automated tests passing (unit + end-to-end binary fail-safe tests).

## Milestones Checklist
- [x] **Milestone 1**: Hook only (`PreToolUse` in `.agents/hooks.json`, terminal confirmation without touching `stdin`/`stdout`, error-case tests) — *awaiting user sign-off*
- [ ] **Milestone 2**: Small Tauri v2 window with command, Approve & Deny connected to hook via Named Pipe
- [ ] **Milestone 3**: Mascot window (always-on-top, draggable, saved position, off-screen reset, right-click menu, global shortcuts `Alt+Y`/`Alt+N`/`Alt+S`)
- [ ] **Milestone 4**: Full mascot states (`idle`, `thinking`, `working`, `request`, `done`) with colored circle component
- [ ] **Milestone 5**: Animated mascot clips (WebM/WebP)
- [ ] **Milestone 6**: README (overview, permissions, install/uninstall), license, GitHub Actions release workflow

## Deferred
- Live command logs
- Stop/kill button
- Mica/Acrylic backdrop
- Sound effects
