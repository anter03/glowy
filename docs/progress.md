# Glowy — Development Progress

## Current Milestone
**Milestone 3 — Mascot Window, Position Persistence, Context Menu & Global Hotkeys** — *Ready for User Verification*

## Environment Check
- OS: Windows 11
- Rust: `rustc 1.94.0`, `cargo 1.94.0` (`stable-x86_64-pc-windows-msvc`)
- Linker: Visual Studio 2019 Build Tools (`14.29.30133`, `vcvars64.bat`) verified working
- Node.js / npm: `v22.0.0` / `10.5.1`
- WebView2 Runtime: `158.0.4370.61`
- Tauri v2: `tauri 2.13.0` compiled natively via `cargo` (vanilla HTML/CSS/JS frontend, no `node_modules`)

## What Was Built in Milestone 3
- `apps/glowy/src/platform/`: OS-isolated Windows 11 integration (`windows.rs` + `other.rs` stub):
  - Multi-monitor work area enumeration (`EnumDisplayMonitors` + `SPI_GETWORKAREA`).
  - Default mascot position above the Windows clock (bottom-right of primary work area), automatic off-screen reset when saved coordinates fall outside connected monitors.
  - Smart inward card placement (`compute_card_position`) so the card opens toward the inside of the active monitor from any corner.
  - Request-only global Win32 hotkeys (`Alt+Y` approve, `Alt+N` deny, `Alt+S` session) via `RegisterHotKey` / `UnregisterHotKey`, unregistered immediately once no request is pending.
- `apps/glowy/src/config.rs`: per-user JSON persistence in `%LOCALAPPDATA%\Glowy\config.json` with debounced saves during drag.
- Two-window Tauri v2 architecture (`mascot` 64×64 transparent always-on-top `skipTaskbar` overlay + `card` borderless approval window) with native right-click menu ("Reimposta posizione", "Esci").
- Isolated mascot UI component (`apps/glowy/ui/mascot-component.js`) accepting only state names (`idle`, `thinking`, `working`, `request`, `done`) for drop-in replacement with animations in Milestone 5.

## Milestones Checklist
- [x] **Milestone 1**: Hook only (`PreToolUse` in `.agents/hooks.json`, terminal confirmation without touching `stdin`/`stdout`, error-case tests) — *committed (`6fcc9e3`)*
- [x] **Milestone 2**: Small Tauri v2 window with command, Approve & Deny connected to hook via Named Pipe — *committed (`023a468`)*
- [x] **Milestone 3**: Mascot window (always-on-top, draggable, saved position, off-screen reset, right-click menu, global shortcuts `Alt+Y`/`Alt+N`/`Alt+S`) — *awaiting user sign-off*
- [ ] **Milestone 4**: Full mascot states (`idle`, `thinking`, `working`, `request`, `done`) with colored circle component
- [ ] **Milestone 5**: Animated mascot clips (WebM/WebP)
- [ ] **Milestone 6**: README (overview, permissions, install/uninstall), license, GitHub Actions release workflow

## Deferred
- Live command logs
- Stop/kill button
- Mica/Acrylic backdrop
- Sound effects
