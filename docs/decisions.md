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
- **IPC envelope**: Unified `IpcRequest` (`Approval` / `State`) and `IpcResponse` (`Decision` / `Ack`) over the existing per-user Named Pipe. Non-gatekeeper hooks (`SessionStart`, `PreInvocation`, `PostToolUse`, `Stop`) always exit `0` with `{}` (or `{"decision":"stop"}` for `Stop`) immediately if Glowy is closed.
- **State priority across concurrent sessions**: `request` > `working` > `done` > `thinking` > `idle` (updated in ADR-015 so a completed top-level conversation is never hidden behind another tab left in `thinking`, while subagent `Stop` events clean up to `idle`).
- **Configurable `done` duration**: `done_hold_secs` in `%LOCALAPPDATA%\Glowy\config.json` defaults to **`5` seconds** (updated from `2`s in ADR-015), after which `done` transitions back to `idle` (setting `0` holds `done` until the next event).
- **Separate configurable inactivity watchdogs**: `thinking_watchdog_secs` (default `300`s = 5 min) and `working_watchdog_secs` (default `1800`s = 30 min) in `config.json` (setting `0` disables expiry), replacing the earlier 90s single timeout that prematurely dropped long builds and background tasks to `idle`.

## ADR-011: Animated Mascot (Original Concept Art Sprites + 60 fps Organic Rig)
- **Decision**: Extracted lossless `256×256` transparent WebP sprites directly from the original 2×2 painted flame-ghost concept sheet (`assets-archive/reference-concept.jpeg`) via `tools/extract_mascot_sprites.py` (2D quadratic background modeling + perimeter flood-fill + additive light unmixing for outer glow/stars, zero dark fringes on light or dark desktops), deriving the 5th `working` state via warm amber HSV shift, and animating them at native 60 fps in `apps/glowy/ui/mascot-component.js` + `mascot.css` with layered SVG micro-effects (rising motes, pulsing `...` thought cloud, swirling amber orbit, pulsing `!`, twinkling stars, and elastic recoil).
- **Rationale**: Preserves 100% of the exact painted character look loved by the user while guaranteeing seamless zero-cut 60 fps motion, ~46 KB lossless assets, smooth 220ms state cross-fades, and `prefers-reduced-motion` support.
- **Archive**: Earlier AI video experiments and reference art are preserved in `assets-archive/`.
- **Build reliability**: Added `cargo:rerun-if-changed=ui` in `apps/glowy/build.rs` so Cargo always re-embeds frontend changes on `cargo run`.
- **Window size**: `mascot` overlay is `112×112` px (`108×108` stage).

## ADR-012: Glow Design System Approval Card (Dark Glass CSS)
- **Visual language**: Adopted the Dark Glass palette (`--surface-card`, `--surface-code`, `16px` radius on transparent window, zenithal `1px` specular rim light, Fluent typography, coral glow primary CTA, unified monospace Directory + Command box with hover Copy button, and `prefers-reduced-motion` support).
- **Deferred items kept out**: Native Win32 Mica/Acrylic (`DwmSetWindowAttribute`), Mute button/sounds, live logs/Stop button, and fixed right-side pointer triangle (incompatible with free dragging) remain excluded per project scope.
- **Language**: UI labels remain in English for the public GitHub repository.

## ADR-013: Per-User Windows Installation, Packaging & GitHub Actions Releases
- **Per-user install (`scripts/install-windows.ps1`)**: Installs `glowy.exe` and `glowy-hook.exe` into `%LOCALAPPDATA%\Glowy\bin\` without administrator rights, works identically from a source build (`target\release\`) or a portable GitHub Release zip (so it runs on restricted work PCs without Rust installed), safely merges only `"glowy-gatekeeper"` into `%USERPROFILE%\.gemini\config\hooks.json` in UTF-8 without BOM, and leaves Windows auto-start disabled by default.
- **Clean uninstall (`scripts/uninstall-windows.ps1`)**: Removes only `"glowy-gatekeeper"` from `hooks.json`, deletes the Start Menu shortcut and `bin\`, and preserves `config.json` unless `-RemoveConfig` is passed.
- **CI/CD**: `.github/workflows/ci.yml` runs `cargo test --workspace` and release builds on `windows-latest`; `.github/workflows/release.yml` packages `glowy-<tag>-windows-x64.zip` + `SHA256SUMS.txt` and publishes a GitHub Release on `v*.*.*` tags.

## ADR-014: Multi-Tool PreToolUse Support & Per-User Windows Auto-Start
- **Antigravity hook scope**: Antigravity currently exposes `PreToolUse` (which fires before internal permission evaluation without indicating whether the app would prompt) rather than a dedicated `PermissionRequest` hook. `crates/adapter-antigravity` now formats both `run_command` and non-shell tool calls (`edit_file`, `write_file`, `update_steps`, etc.) cleanly in plain text, and `scripts/install-windows.ps1` exposes `-Matcher` (default `run_command`; `-Matcher "*"` for *Request Review* users).
- **Per-user auto-start**: Disabled by default. Users can toggle it via Glowy's right-click menu (*Start with Windows*) or pass `-AutoStart` to `install-windows.ps1`, managed strictly via `%APPDATA%\Microsoft\Windows\Start Menu\Programs\Startup\Glowy.lnk` (no admin rights, no registry edits, cleaned up by `uninstall-windows.ps1`).

## ADR-015: Live Antigravity Hook Diagnostics, Hook Conflict Prevention & Lifecycle Refinements
- **Opt-in diagnostic hook logging (`glowy-hook`)**: Disabled by default (zero files written, preserving ADR-001 privacy guarantees). Can be enabled on demand via `--log-file <path>`, `GLOWY_HOOK_LOG=<path>`, or a local marker file `%LOCALAPPDATA%\Glowy\hook-debug.enabled` (which logs structured JSONL records to `%LOCALAPPDATA%\Glowy\hook-debug.jsonl` with UTF-8-safe 16 KiB stdin clipping, outcome trace, stdout decision, and latency).
- **Preventing duplicate `PreToolUse` prompts & hook merging collisions**:
  1. Live diagnostics proved that Antigravity merges same-named hook groups across workspace `.agents/hooks.json` and global `%USERPROFILE%\.gemini\config\hooks.json`, causing global `"enabled": true` on `"glowy-gatekeeper"` to activate workspace debug handlers and invoke `glowy-hook` twice. Renamed the workspace dev hook group in `.agents/hooks.json` to `"glowy-workspace-dev"` (`"enabled": false`).
  2. Live diagnostics proved that another active `PreToolUse` gatekeeper in `hooks.json` (e.g., `coucou` with Coucou closed) returns `{"decision":"ask"}`, which overrides Glowy's `{"decision":"allow"}` during sequential hook evaluation—causing duplicate Antigravity permission prompts/toasts and unexpected prompts on non-shell tools (`update_steps`). `scripts/install-windows.ps1` now detects other active `PreToolUse` hook groups, warns the user, and offers `-DisableConflictingHooks`.
  3. Workspace-less `run_command` payloads (where both `cwd` and `workspacePaths` are empty) now display `(unspecified)` in Glowy rather than failing payload parsing into `force_ask`.
  4. Live latency measurements confirmed that once conflicting hooks are disabled, `{"decision":"allow"}` from `glowy-hook` executes sandboxed commands and non-shell tools in ~85–130 ms with zero native prompts/toasts, whereas `run_command` with `BypassSandbox: true` under Antigravity's *Request Review* preset intentionally triggers Antigravity's fail-closed host-sandbox elevation prompt (preventing untrusted workspace `.agents/hooks.json` files from escaping the OS sandbox). Documented allowlisting prefixes or switching Antigravity terminal execution to *Always Proceed* when using Glowy as sole gatekeeper.
- **Long builds, background tasks (`Stop.fullyIdle == false`) & `Done` visibility**:
  1. Replaced the fixed 90s watchdog with separate configurable `thinking_watchdog_secs` (default `300`s) and `working_watchdog_secs` (default `1800`s, `0` = disabled) so long builds (`cargo build --release`) and background tasks (`1 task running`) stay in `working` (amber) until completion.
  2. Increased default `done_hold_secs` from `2`s to `5`s, mapped subagent `Stop` completions (`rootConversationId != conversationId` with `fullyIdle: true`) to `idle` so helper subagents clean up without premature `done` flashes, and prioritized `done` above `thinking` (`request > working > done > thinking > idle`) so completed top-level turns are never masked by another tab left in `thinking`.
- **24-hour fail-safe approval timeout & `BypassSandbox` session-grant isolation**:
  1. Raised default `PreToolUse` approval timeout from `120s`/`110s` to `86400s` (24h) in `hooks.json` and `86340s` in `glowy-hook` (configurable via `-ApprovalTimeoutSecs` in `install-windows.ps1`, always keeping internal timeout strictly shorter than `hooks.json`).
  2. Added `bypass_sandbox` to `ApprovalRequest` and `SessionGrantKey` so `Alt+S` (*Approve for session*) on a sandboxed command never silently auto-approves an unsandboxed `BypassSandbox: true` invocation, and annotated `BypassSandbox: true` cards with `[Outside Sandbox]`.

## ADR-016: Control Center, Click Animations, Web Audio Cues & Dedicated Settings Window (Milestones 7–9)
- **Control Center in `card` (Milestone 7)**: Clicking Glowy outside of an active `Request` opens a compact Dark Glass Control Center with a live elapsed timer (`since_unix_ms`), a **Recent** tab (in-memory circular history of the last 20 resolved commands, never persisted to disk, expandable with Copy, strictly rendered via `textContent`), and a **Session Grants** tab to inspect and revoke individual or all `Alt+S` grants without restarting Glowy. Hovering Glowy uses subtle micro-glow + native OS tooltip (`title`) with zero intrusive floating windows.
- **Click Animations, Spark-Puff Poke & Web Audio Cues (Milestone 8)**: Preserves 100% of existing 60 fps WebP sprites and CSS state animations untouched, layering an elastic click squish and a 3-rapid-click state-colored spark-puff + shake reaction across all 5 states (never overlaying the painted face). Sound cues (`request`, `approve`, `deny`, `done`, `poke`) are synthesized via Web Audio API in `apps/glowy/ui/sound.js` (zero audio files, soft 35% default volume on `Request`, 1-click Mute in card header and right-click menu, with WebView2 `--autoplay-policy=no-user-gesture-required` + async `AudioContext.resume()` so cues play reliably before the first click).
- **Dedicated Settings Window (Milestone 9)**: Separated into a third borderless Dark Glass window (`settings`, `580×452`, hidden by default) with 4 sidebar sections (**General**, **Sounds**, **Appearance & Skins**, **Status**) and live config reload (`update_user_config` updates `SessionTracker` timeouts, audio settings, auto-start, and mascot window size `S/M/L` without restarting). Prepared `mascot_skin` in `UserConfig` and the Appearance skin grid for future mascot packs.

## ADR-017: Deterministic Risk Highlighter, Blur Auto-Hide & Native System Tray (Milestones 10–11)
- **Risk Highlighter (`apps/glowy/src/risk.rs`)**: Local rule-based classifier (zero AI, zero network, purely informational) flagging high-risk destructive/remote-exec/policy patterns (`HIGH RISK`) and medium-risk host/remote-publish operations (`CAUTION`) in the approval card via `textContent`.
- **Control Center ergonomics**: Auto-hides `card` on `WindowEvent::Focused(false)` strictly when `pending_count == 0` (leaving active approval requests pinned), and binds `Esc` to hide the Control Center and Settings windows.
- **Native System Tray (`tray-icon`)**: Uses Glowy's multi-size `.ico` in the Windows tray with left-click Control Center toggle, double-click mascot show/hide, and an English tray menu (*Open active agent*, *Show / Hide mascot*, *Open Control Center*, *Settings...*, *Mute / Unmute sounds*, *Reset position*, *Quit*) so users can hide the floating mascot during screen sharing without stopping gatekeeper protection.

## ADR-018: Integrated Hook Diagnostics, Agent-Neutral Host-Confirmation Notices & Window Focus (Milestone 12)
- **Integrated Hook Diagnostics (`apps/glowy/src/diagnostics.rs` + Settings → Status)**: Exposes a 1-click toggle for `%LOCALAPPDATA%\Glowy\hook-debug.enabled`, a live viewer for the latest 15 JSONL entries in `hook-debug.jsonl` (`ts`, `event`, `outcome`, `stdout_json`, `elapsed_ms`, rendered strictly via `textContent`), plus **Refresh** and **Clear log** actions. Remains off by default with zero files written unless enabled.
- **Agent-Neutral Host-Confirmation Warnings**: When `ApprovalRequest.bypass_sandbox == true`, the approval card displays an explicit notice using the active agent's display name (`{Agent}`), and immediately after approval (via UI click, global hotkeys, or session grant) the `Working` state detail and mascot tooltip display `Executing — check {Agent} if host confirmation appears...` until `PostToolUse` arrives.
- **Agent-Neutral Window Focus ("Open {Agent}")**: Added an optional, backward-compatible `WindowHint` (`process_names`, `title_keywords`, `host_pid`) to `ApprovalRequest` and `StateEvent` in `crates/protocol`, populated by `crates/adapter-antigravity` from workspace folder + process name (and extensible to future CLI/IDE adapters). Isolated Win32 `EnumWindows` + `QueryFullProcessImageNameW` + `ShowWindow(SW_RESTORE)` / `SetForegroundWindow` scoring and focus logic inside `apps/glowy/src/platform/windows.rs`.
- **UX (Option B)**: Clicking Glowy in the green `Done` state immediately dismisses `Done` and focuses `{Agent}` (falling back to the Control Center if no window matches); an `Open {Agent}` button in the Control Center, plus context-menu and System Tray entries, provide focus access in every other state (`Working`, `Thinking`, `Idle`).
- **Opt-in Outside-Sandbox Handoff (`delegate_outside_sandbox`)**: Added a per-user boolean toggle in `config.json` and **Settings → General** (default `false`). When enabled, `bypass_sandbox == true` approval cards replace `Approve` and `This session` with a primary **`Open {Agent} (Alt+Y)`** button (`UserAction::HandoffToAgent`) that emits fail-safe `ApprovalDecision::FallbackAsk` (`force_ask`) and immediately focuses the host agent window (while keeping `Deny (Alt+N)` active and ignoring `Alt+S`), eliminating double prompts for users working in *Request Review* mode without ever allowing silent execution.

## ADR-019: Opt-In Command Allowlist (`Settings → Rules`) & Pointer-Capture Mascot Drag (Milestone 13)
- **Opt-In Allowlist (`apps/glowy/src/rules.rs`)**: Strictly opt-in (`allowlist_rules` in `config.json` defaults to `[]`). Supports `Exact` and `Prefix` (word-boundary) rules with 1-click **Add recommended presets** (`git status`, `git diff`, `git log`, `cargo test`, `cargo check`, `cargo clippy`, `Get-Date`) and custom rules in **Settings → Rules**.
- **Shell-safety invariants**: Allowlist rules NEVER auto-approve non-shell tools, `BypassSandbox: true` requests, or any command containing shell chaining, piping, redirection, subshells, or newlines (`&&`, `||`, `;`, `|`, `>`, `<`, `$(`, backticks, `\r`, `\n`). Auto-approved commands record a `Rule` (`auto_rule`) badge in the Control Center's in-memory `Recent` list.
- **Reliable Mascot Drag**: Replaced Tauri's `WM_NCLBUTTONDOWN`-based `start_dragging()` (which could lose mouse capture under WebView2) with `setPointerCapture` in `apps/glowy/ui/mascot.js` paired with Win32 `GetCursorPos` (`cursor_screen_pos()` in `platform/windows.rs`) and `set_position` (`begin_mascot_drag` / `move_mascot_drag` / `end_mascot_drag`), working reliably across all WebView2 versions and DPI scales.

## ADR-020: Agent-Neutral Hook Engine & Claude Code Adapter Plan (Milestone 15a)
- **Context**: Glowy must support Claude Code next to Antigravity. Claude Code hooks live in `~/.claude/settings.json` (`"hooks"` keyed by event name with matcher groups and no named groups), use snake_case stdin (`session_id`, `cwd`, `tool_name`, `tool_input`, `tool_use_id`), and expect `{"hookSpecificOutput":{...}}` on stdout. A failed or timed-out Claude Code `PreToolUse` hook falls back to the normal permission flow rather than silent execution. Claude Code also offers `PermissionRequest`, which fires only when Claude Code would show its own permission dialog.
- **Decision (M15a, no behavior change for Antigravity)**:
  1. Moved `HookEvent` from `crates/adapter-antigravity` into `crates/protocol` as the agent-neutral lifecycle event set, with `HookEvent::is_gatekeeper()` identifying the single blocking approval event. `adapter-antigravity` re-exports it for compatibility and exposes `ack_stdout(event)` as a free function.
  2. Added `crates/hook/src/adapter.rs`: `AdapterKind` owns every agent-specific call (`parse_cli`, `parse_approval_request`, `parse_state_event`, `format_decision`, `ack_stdout`). The fail-safe engine (`lib.rs`, `main.rs`) no longer calls adapter crates directly. Adding an agent requires one adapter crate plus one match arm per method.
  3. `main.rs` sniffs `--agent` from raw `args_os` (lossy, non-panicking) before `catch_unwind`, so panic and invalid-argument fallbacks are serialized in the calling agent's format instead of always Antigravity's.
  4. Added `AgentKind::ClaudeCode` (display name `Claude Code`) to `crates/protocol`. No adapter produces it yet.
  5. Neutralized the console-prompt wording (`[F]orce ask ({Agent} prompt)`).
- **Next (M15b, chosen direction)**: `crates/adapter-claude-code` will gate approvals on Claude Code's `PermissionRequest` event. Glowy then appears only when Claude Code would prompt, which respects Claude Code's own allow/deny rules and avoids double prompts, and an unreachable Glowy falls back to Claude Code's native dialog. The adapter will map `SessionStart`/`UserPromptSubmit`/`PostToolUse`/`Stop`/`SubagentStop`/`SessionEnd` to mascot states and must never emit `{"decision":"block"}` on `Stop`. Exact payloads, including any sandbox-bypass field, will be captured live via `hook-debug.jsonl` before the parser is finalized.

## ADR-021: Claude Code Adapter, Installer & Host Window Focus (Milestones 15b–15d)
- **`crates/adapter-claude-code`**: Parses snake_case stdin (`session_id`, `cwd`, `tool_name`, `tool_input`, `tool_use_id`, `agent_id`). `Bash` and `PowerShell` map to `ActionKind::RunCommand` (`tool_input.command`, `description` as summary), so allowlist rules and the risk highlighter apply unchanged; other tools render as plain text (`Edit C:\path`, `WebFetch <url>`, or compact JSON for MCP tools). `tool_input.dangerouslyDisableSandbox` (if present) maps to `bypass_sandbox`; subagent calls are tagged `[Subagent]`. `PermissionRequest` has no `tool_use_id`, so a unique `request_id` is generated.
- **Decision contract**: `PermissionRequest` → `hookSpecificOutput.decision.behavior` `allow` / `deny` (+ `message`); `FallbackAsk` → `{}` (no decision, so Claude Code shows its native dialog). Optional `PreToolUse` gate → `permissionDecision` `allow` / `deny` / `ask`. Lifecycle hooks always ack `{}` (never `"decision": "block"`, which would keep Claude running). Unit tests assert that no fallback path serializes `allow`.
- **State mapping**: `SessionStart` → `idle` (`compact` → `thinking`), `UserPromptSubmit` / `PostToolUse` / `PostToolUseFailure` → `thinking`, `Stop` → `done` (`working` if `background_tasks` is non-empty), `SubagentStop` → `thinking` (subagent hooks share the parent `session_id`, so the parent keeps working), `SessionEnd` → `idle`.
- **Engine**: `HookEvent` gained `PermissionRequest`, `PostToolUseFailure`, `UserPromptSubmit`, `SubagentStop`, `SessionEnd`; `is_gatekeeper()` covers `PreToolUse` and `PermissionRequest`. Each adapter declares `supports_event`, and `parse_args` rejects unsupported combinations (falling back safely). Panic and argument-error fallbacks now sniff both `--agent` and `--event`, answering with the ack for lifecycle events and with the fallback decision for gatekeeper events.
- **Host window focus**: For Claude Code, `glowy-hook` walks its own process ancestry (`CreateToolhelp32Snapshot`, bounded depth, cycle-safe) and records the nearest ancestor owning a visible, titled top-level window as `WindowHint.host_pid` (`crates/hook/src/platform/host_window.rs`). `title_keywords` carry the `cwd` folder name and `process_names` (`WindowsTerminal`, `Code`, `Cursor`, `Claude`) remain a fallback anchor. Antigravity behavior is unchanged.
- **Installer**: `install-windows.ps1 -Agent antigravity|claude-code|all` (default `antigravity`). Claude Code logic lives in `scripts/glowy-claude-hooks.ps1` (dot-sourced by install and uninstall; shipped in the release zip): exec-form handlers (`command` = absolute `glowy-hook.exe` path, `args` array) for 8 events, idempotent re-install, removal of only `glowy-hook` handlers, JSON validated before writing, previous file kept as `settings.json.glowy-backup`, `%CLAUDE_CONFIG_DIR%` honored, and other `PermissionRequest` hooks reported as possible conflicts. Covered by `scripts/tests/glowy-claude-hooks.tests.ps1` (Windows PowerShell 5.1) in CI.
- **Diagnostics**: `apps/glowy/src/hook_status.rs` reports a separate *Claude Code Hook* card in Settings → Status (installed/active, `disableAllHooks`, matcher, timeout, other `PermissionRequest` handlers, settings path).
- **CI**: runs on `feat/**` pushes and manually, executes the PowerShell helper tests, and uploads the release binaries plus scripts as a 14-day artifact for live testing.







