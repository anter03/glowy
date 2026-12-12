# Glowy — Architectural Decisions

This document records the key architectural, security, and product decisions for Glowy so any future session can resume cleanly.

## ADR-001: Target Platform & Stack
- **Decision**: Build Glowy with **Tauri v2 (Rust)** and a minimal HTML/CSS/JS frontend.
- **Initial target**: Windows 11, per-user installation without administrator privileges.
- **Portability**: Isolate OS-specific code (Windows console prompt, named pipe ACLs, window flags, global hotkeys, monitor work area) inside dedicated `platform/` modules so macOS and Linux can be added later without changing core logic or UI.
- **Privacy & defaults**: No telemetry; auto-start disabled by default; no taskbar injection (standard borderless always-on-top window).

## ADR-002: Agent-Neutral Core + Adapter Pattern
- **Decision**: Separate the codebase into a Cargo workspace:
  - `crates/protocol`: agent-neutral types (`ApprovalRequest`, `ApprovalDecision`, `MascotState`, `SessionGrantKey`, `FallbackMode`).
  - `crates/adapter-antigravity`: all Antigravity-specific hook schemas, tool names (`run_command`), camelCase `stdin` parsing, and strict protojson `stdout` serialization.
  - `crates/hook`: `glowy-hook` binary invoked by agent hooks (e.g. `glowy-hook --agent antigravity`).
- **Rationale**: Inspired by `louis-cfm/coucou`. Adding another AI agent later only requires writing a new adapter crate without touching the UI or gatekeeper logic.
- **Queueing**: Requests from multiple agents or sessions are queued FIFO; the UI card always displays the source agent and session.

## ADR-003: Security & Fail-Safe Against Antigravity Fail-Open
- **Context**: Official Antigravity documentation states that user/workspace `hooks.json` hooks **fail open** on non-zero exit codes, crashes, missing binaries, invalid JSON, or hook timeouts (default 30s).
- **Decision**:
  1. `glowy-hook` **must never** return `allow` on any error path.
  2. Every error path (invalid JSON, empty `stdin`, missing fields, unreachable Glowy app, internal timeout, I/O error, or Rust panic via `catch_unwind`) exits with **code `0`** and writes a valid strict JSON decision to `stdout`: `{"decision":"force_ask","reason":"..."}` by default (configurable to `"deny"` via `--fallback deny`).
  3. The hook configures a larger timeout in `hooks.json` (e.g. `120s`) and enforces a strictly shorter internal timeout (`110s`) so `glowy-hook` always emits its safe fallback decision before Antigravity kills it.
  4. Commands and working directories are always displayed in full as plain text without hidden truncation (control/ANSI escape bytes are neutralized in terminal display to prevent prompt spoofing).
  5. **"Approve for session" (`Alt+S`)** is scoped strictly to the exact tuple `(agent, session_id, exact_command, exact_working_dir)`.

## ADR-004: Local IPC Transport (Milestone 2+)
- **Decision**: Use a local Windows **Named Pipe** (`\\.\pipe\glowy-<user-SID>`) with a DACL restricted to the current user SID, exchanging newline-delimited JSON (NDJSON). No network ports (`127.0.0.1`) are opened.
- **Future platforms**: Unix domain sockets (`glowy.sock`, `0600` permissions) on macOS/Linux behind the same transport trait.

## ADR-005: Milestone 1 Terminal Confirmation Strategy
- **Context**: Antigravity runs `PreToolUse` hooks via `cmd /c` with `stdin` and `stdout` piped for JSON. The hook cannot read user input from `stdin` or write prompts to `stdout`, and Antigravity IDE may spawn the hook without an attached console.
- **Decision**: In Milestone 1, `glowy-hook` reads/writes directly to `CONIN$` / `CONOUT$` on Windows, calling `AllocConsole` as a fallback if no console is attached (and freeing it before exit). A `--prompt-mode none` flag is provided for automated error-case testing. This console prompt is temporary and will be replaced by the Named Pipe client in Milestone 2.

## ADR-006: Mascot States & Hook Event Mapping
- **States**: `idle` (light blue), `thinking` (warm yellow), `working` (amber), `request` (coral), `done` (green).
- **Hook mapping (Antigravity)**:
  - `idle`: startup, `SessionStart`, or shortly after `Stop` (`fullyIdle: true`), plus an inactivity watchdog if `Stop` never arrives.
  - `thinking`: `PreInvocation` and `PostToolUse` (note: cannot reliably distinguish model reasoning from final text streaming).
  - `request`: `PreToolUse` when approval is required.
  - `working`: after approval in `PreToolUse` until `PostToolUse` (note: backgrounded commands fire `PostToolUse` immediately; `Stop.fullyIdle == false` indicates background work, but no per-task completion hook exists).
  - `done`: `Stop` with normal completion (`NO_TOOL_CALL` and `fullyIdle: true`).
- **Graphics**: Mascot is an isolated component receiving only the state name. Colored circle in Milestones 3–4; animated WebM/WebP clips in Milestone 5 (using the flame-ghost visual identity).

## ADR-007: Scope Boundaries (Deferred Features)
- Explicitly deferred from the initial milestones: live command log streaming, Stop/kill button, Windows Mica/Acrylic backdrop, sound effects.
- Note: Antigravity's lifecycle hooks do not expose live stdout streams or child PIDs, so live logs and process termination are not achievable via hooks alone.

## ADR-008: Minimal Vanilla Frontend for Tauri v2
- **Decision**: Use plain HTML + CSS + JavaScript in `apps/glowy/ui/` loaded directly by Tauri v2 (`frontendDist`), with zero JS frameworks, zero bundlers, and no `node_modules`.
- **Security**: Render all command strings, working directories, agent names, and session IDs strictly via `textContent` (never `innerHTML`) so malicious commands cannot inject HTML/JS into the WebView.
- **Dev workflow**: Run and build with `cargo run -p glowy` without requiring a global `cargo-tauri` install until Milestone 6 (packaging/release).

## ADR-009: Two-Window Mascot Architecture, Position Persistence & Global Hotkeys
- **Windows**: Two separate borderless always-on-top Tauri v2 windows:
  - `mascot`: 64×64 transparent overlay, skipped from taskbar and Alt+Tab (`skipTaskbar` + `WS_EX_TOOLWINDOW`), draggable, default position above the system clock (bottom-right of primary work area), right-click menu ("Reset position", "Quit").
  - `card`: borderless approval/status card that opens automatically on `request` or on mascot click, dynamically positioned toward the inside of the active monitor so it never clips off-screen.
- **Persistence**: Mascot coordinates saved per-user in `%LOCALAPPDATA%\Glowy\config.json` (JSON, no admin rights, no registry dependency). If saved coordinates fall outside all connected monitors' work areas, Glowy automatically resets to the default position above the clock.
- **Global hotkeys**: `Alt+Y` (Approve), `Alt+N` (Deny), `Alt+S` (Approve for session) implemented via Win32 `RegisterHotKey` / `UnregisterHotKey` inside `apps/glowy/src/platform/windows.rs`, registered **only** while a request is active (`request` state) and immediately unregistered once resolved.

## ADR-010: Multi-Session State Machine & Configurable `done` Hold Time
- **IPC envelope**: Unified `IpcRequest` (`Approval` / `State`) and `IpcResponse` (`Decision` / `Ack`) over the existing per-user Named Pipe. Non-gatekeeper hooks (`SessionStart`, `PreInvocation`, `PostToolUse`, `Stop`) always exit `0` with `{}` immediately if Glowy is closed.
- **State priority across concurrent sessions**: `request` > `working` > `thinking` > `done` > `idle`.
- **Configurable `done` duration**: `done_hold_secs` in `%LOCALAPPDATA%\Glowy\config.json` defaults to **`2` seconds**, after which `done` transitions back to `idle` (setting `0` holds `done` until the next event or click).
- **Inactivity watchdog**: Sessions stuck in `thinking` or `working` without events for 90 seconds automatically return to `idle` in case the agent exits abruptly without emitting `Stop`.

## ADR-011: Animated Mascot (2.5D Glossy Layered SVG, 60 fps)
- **Decision**: Replaced chroma-keyed AI video clips with a single layered 2.5D glossy SVG flame-ghost mascot in `apps/glowy/ui/mascot-component.js` + `mascot.css` animated at native 60 fps via CSS keyframes, modeled directly after the original flame-ghost concept.
- **Rationale**: Eliminates character inconsistency across states, chroma-key edge halos, loop jump artifacts, and ~1.5 MB raster payload, while delivering pixel-perfect transparency on both light and dark backgrounds and smooth 350ms color transitions across all 5 states (`idle`, `thinking`, `working`, `request`, `done`), plus `prefers-reduced-motion` support.
- **Archive**: Earlier AI video experiments and WebP clips are preserved in `assets-archive/v1-dark-bg/` and `assets-archive/v2-magenta-bg/`.
- **Build reliability**: Added `cargo:rerun-if-changed=ui` in `apps/glowy/build.rs` so Cargo always re-embeds frontend changes on `cargo run`.
- **Window size**: `mascot` overlay remains `112×112` px (`108×108` SVG stage).

## ADR-012: Glow Design System Approval Card (Dark Glass CSS)
- **Visual language**: Adopted the Dark Glass palette (`--surface-card`, `--surface-code`, `16px` radius on transparent window, zenithal `1px` specular rim light, Fluent typography, coral glow primary CTA, unified monospace Directory + Command box with hover Copy button, and `prefers-reduced-motion` support).
- **Deferred items kept out**: Native Win32 Mica/Acrylic (`DwmSetWindowAttribute`), Mute button/sounds, live logs/Stop button, and fixed right-side pointer triangle (incompatible with free dragging) remain excluded per project scope.
- **Language**: UI labels remain in English for the public GitHub repository.





