# Glowy — Development Progress

## Current Milestone
**Milestone 5 — Animated Mascot Clips (Transparent WebP)** — *Ready for User Verification*

## Environment Check
- OS: Windows 11
- Rust: `rustc 1.94.0`, `cargo 1.94.0` (`stable-x86_64-pc-windows-msvc`)
- Linker: Visual Studio 2019 Build Tools (`14.29.30133`, `vcvars64.bat`) verified working
- Node.js / npm: `v22.0.0` / `10.5.1`
- WebView2 Runtime: `158.0.4370.61`
- FFmpeg: `ffmpeg 9.1` (used to generate the 5 transparent animated WebP clips)
- Tauri v2: `tauri 2.13.0` compiled natively via `cargo` (vanilla HTML/CSS/JS frontend, no `node_modules`)

## What Was Built in Milestone 5
- Archived original videos and clips in `assets-archive/v1-dark-bg/` and `assets-archive/v2-magenta-bg/`.
- Extracted and RGB chroma-keyed 5 transparent seamless ping-pong animated WebP clips (`224×224`, 18 fps, no audio) from the v2 magenta-screen reel into `apps/glowy/ui/assets/`:
  - `idle.webp` (0.10s – 1.80s ping-pong)
  - `thinking.webp` (2.35s – 3.80s ping-pong)
  - `working.webp` (4.15s – 5.75s ping-pong)
  - `request.webp` (6.50s – 7.85s ping-pong, tightened coral key)
  - `done.webp` (8.30s – 9.90s ping-pong)
- Replaced only `apps/glowy/ui/mascot-component.js` and `mascot.css` to preload all 5 WebP sprites for instant zero-flicker state switches (with colored-orb fallback on error).
- Resized `mascot` overlay window to `112×112` px (`apps/glowy/tauri.conf.json`).
- Restyled the approval/status card (`apps/glowy/ui/index.html`, `styles.css`, `app.js`) with the Glow Design System (Dark Glass tokens, unified monospace Directory + Command panel with hover Copy button, semantic state glow pills, working shimmer bar, and `prefers-reduced-motion` support; English UI).

## Milestones Checklist
- [x] **Milestone 1**: Hook only (`PreToolUse` in `.agents/hooks.json`, terminal confirmation without touching `stdin`/`stdout`, error-case tests) — *committed (`6fcc9e3`)*
- [x] **Milestone 2**: Small Tauri v2 window with command, Approve & Deny connected to hook via Named Pipe — *committed (`023a468`)*
- [x] **Milestone 3**: Mascot window (always-on-top, draggable, saved position, off-screen reset, right-click menu, global shortcuts `Alt+Y`/`Alt+N`/`Alt+S`) — *committed (`b329389`)*
- [x] **Milestone 4**: Full mascot states (`idle`, `thinking`, `working`, `request`, `done`) with colored circle component — *committed (`719b153`)*
- [x] **Milestone 5**: Animated mascot clips (WebP transparent) — *awaiting user sign-off*
- [ ] **Milestone 6**: README (overview, permissions, install/uninstall), license, GitHub Actions release workflow

## Deferred
- Live command logs
- Stop/kill button
- Mica/Acrylic backdrop
- Sound effects
