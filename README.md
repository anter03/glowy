# Glowy

[![CI](https://github.com/anter03/glowy/actions/workflows/ci.yml/badge.svg)](https://github.com/anter03/glowy/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
![Platform: Windows 11](https://img.shields.io/badge/Platform-Windows%2011-0078D4.svg)
![Stack: Tauri v2 + Rust](https://img.shields.io/badge/Stack-Tauri%20v2%20%2B%20Rust-F59E0B.svg)
![Frontend: Zero Frameworks](https://img.shields.io/badge/Frontend-Vanilla%20HTML%2FCSS%2FJS-34D399.svg)

A lightweight, always-on-top desktop gatekeeper mascot for AI coding agents on **Windows 11**, built with **Tauri v2 (Rust)** and zero frontend frameworks.

When **Antigravity** or **Claude Code** wants to run a shell command (or another gated tool), Glowy wakes up, displays the **full command and working directory as plain text**, and lets you approve, approve for the current session, or deny it—without ever auto-approving on error.

<p align="center">
  <img src="apps/glowy/ui/assets/idle.webp" width="96" alt="Idle" title="Idle" />
  <img src="apps/glowy/ui/assets/thinking.webp" width="96" alt="Thinking" title="Thinking" />
  <img src="apps/glowy/ui/assets/working.webp" width="96" alt="Working" title="Working" />
  <img src="apps/glowy/ui/assets/request.webp" width="96" alt="Request" title="Request" />
  <img src="apps/glowy/ui/assets/done.webp" width="96" alt="Done" title="Done" />
</p>

---

## Features

### 1. Always-Visible Animated Mascot (60 fps)
Floats above the system clock by default, draggable across multi-monitor setups, remembers its position, and automatically resets if it ever ends up off-screen.

| State | Color | Antigravity trigger | Claude Code trigger | Meaning |
| :--- | :--- | :--- | :--- | :--- |
| **Idle** | Light blue | Startup / `SessionStart` / after `Done` | `SessionStart` / `SessionEnd` / after `Done` | No active task |
| **Thinking** | Warm yellow | `PreInvocation` / `PostToolUse` | `UserPromptSubmit` / `PostToolUse` / `PostToolUseFailure` / `SubagentStop` | Agent is reasoning or processing results |
| **Working** | Amber | Approved command / `Stop` (`fullyIdle: false`) | Approved command / `Stop` with background tasks | Command or background task is running |
| **Request** | Coral | `PreToolUse` | `PermissionRequest` | Approval required (card opens automatically) |
| **Done** | Emerald green | `Stop` (`fullyIdle: true`, top-level turn) | `Stop` | Turn completed (configurable hold, default `5s`) |

- **Subtle hover feedback**: Soft glow & scale micro-feedback plus a live OS tooltip (`title`) on steady hover—no intrusive popups near the taskbar.
- **Playful click interactions & 1-click return to agent**: Elastic *squish & bounce* on click, 1-click on green `Done` to dismiss and bring `{Agent}` straight to the foreground, and a state-colored **spark-puff shake** reaction on 3 rapid clicks (works across all 5 states without ever obscuring the painted face).

### 2. Fail-Safe Gatekeeper, Risk Highlighter & Request-Only Global Shortcuts
- **Deterministic Risk Highlighter**: Local rule-based classifier flags high-risk commands (`rm -rf`, `Remove-Item -Recurse/-Force`, `git push --force`, `git reset --hard`, `curl | sh`, `iwr | iex`, `Set-ExecutionPolicy`) with a red **HIGH RISK** banner and medium-risk commands (`BypassSandbox: true`, `git push`, package publish) with an amber **CAUTION** banner.
- **Multi-session FIFO queue & host-confirmation notices**: Requests from multiple conversations or future agents never overwrite each other; the Dark Glass card shows the agent, session ID, pending count, an `[Outside Sandbox]` tag, and a clear notice whenever `BypassSandbox: true` may still trigger a native `{Agent}` confirmation prompt (updating the `Working` tooltip to `Executing — check {Agent} if host confirmation appears...` until `PostToolUse`).
- **Global shortcuts** (registered via Win32 `RegisterHotKey` **only** while a request is pending so they never collide with your IDE):
  - `Alt+Y` — Approve command once
  - `Alt+S` — Approve for this session (**strictly** scoped to the exact tuple: `agent + conversation + exact command + exact working directory + sandbox mode`)
  - `Alt+N` — Deny command
- **24-hour approval timeout**: Approval cards stay open on Glowy for up to 24 hours by default (`86400s` in `hooks.json`, `86340s` internal hook guard) so stepping away from your PC never drops a pending command.

### 3. Dark Glass Control Center (on Mascot Click)
Clicking Glowy outside of an active approval request opens a compact Control Center:
- **Live elapsed timer**: Shows how long the agent has been in `Working` or `Thinking` (e.g. `Working · 2m 14s`).
- **Recent history tab**: In-memory circular log of the last **20** resolved commands (never written to disk for privacy), with outcome badges (`Approved`, `Session`, `Auto`, `Rule`, `Handoff`, `Denied`, `Host`), timestamps, click-to-expand full command & directory, and a **Copy** button.
- **Session Grants tab**: Lists all active `Alt+S` grants so you can **Revoke** any individual grant or **Revoke all** without restarting Glowy.
- **Quick controls & Open `{Agent}`**: 1-click **Open `{Agent}`** focus button (also in the mascot right-click menu and System Tray), **Mute** toggle, and **Settings** gear icon in the header; auto-hides when clicking outside or pressing `Esc` (while active approval requests always stay pinned).
- **Native Windows System Tray**: Left-click to toggle the Control Center, double-click or use *Show / Hide mascot* to hide the floating mascot during screen sharing/calls while keeping gatekeeper protection active.

### 4. Synthesized Web Audio Cues
- Soft, warm acoustic cues generated via the **Web Audio API** (`apps/glowy/ui/sound.js`)—zero external audio files, zero bloat, zero latency.
- Distinct cues for `Request`, `Approve`, `Deny`, `Done` (opt-in), and `Poke`, at a gentle `35%` default volume with 1-click Mute in both the card header and right-click menu.

### 5. Dedicated Settings Window (Live Reload, Skin-Ready)
Open **Settings...** from the right-click menu or the card gear icon to open a dedicated Dark Glass Settings window (`580×452`) where all changes apply **immediately without restarting Glowy**:
- **General**: *Start with Windows* toggle, *Delegate outside-sandbox commands to agent* toggle (replaces Approve with `Open {Agent}` → `force_ask` + window focus to avoid double prompts in *Request Review* mode), `Done` hold duration (`3s` / `5s` / `10s` / `Until click`), `Working` watchdog (`15m` / `30m` / `1h` / `Off`), `Thinking` watchdog (`5m` / `10m` / `Off`).
- **Rules**: Strictly opt-in local allowlist (`Exact` or word-boundary `Prefix` rules) with 1-click **Add recommended presets** (`git status`, `git diff`, `git log`, `cargo test`, `cargo check`, `cargo clippy`, `Get-Date`) and custom rules. Rules never auto-approve `BypassSandbox` commands or commands containing shell chaining, piping, or redirection (`&&`, `||`, `;`, `|`, `>`, `<`, `$(`, backticks).
- **Sounds**: Master enable/mute toggle, volume slider (`0–100%`), *Chime on Done* toggle, and live preview buttons (`Test Request`, `Test Done`, `Test Poke`).
- **Appearance & Skins**: Live mascot size (`Small 88px` / `Normal 112px` / `Large 136px`), *Reset position above clock*, and an extensible skin selector ready for future mascot packs.
- **Status & Hook Diagnostics**: Antigravity hook health panel (install state, `PreToolUse` matcher, approval timeout, conflicting hook detection, `config.json` path) plus a 1-click toggle for `%LOCALAPPDATA%\Glowy\hook-debug.enabled`, live viewer for the latest 15 `hook-debug.jsonl` entries (strictly via `textContent`), and **Refresh / Clear log** controls.

---

## Security & Fail-Safe Guarantees

Antigravity's user/workspace `hooks.json` hooks **fail open** on crashes, non-zero exits, invalid JSON, or hook timeouts. Glowy is engineered around that invariant (and applies the same guarantees to Claude Code, whose failed or timed-out hooks fall back to its normal permission flow):

1. **Never auto-approves on error**: `glowy-hook.exe` wraps its entire execution in `catch_unwind` and always exits with code `0`, emitting strict protojson `{"decision":"force_ask",...}` (or `"deny"` with `--fallback deny`) if Glowy is closed, unreachable, times out, or receives malformed input.
2. **Internal timeout guard**: `hooks.json` is configured with an `86400s` (24-hour) timeout by default (configurable via `-ApprovalTimeoutSecs`) while `glowy-hook.exe` enforces a strictly shorter internal timeout (`86340s`), ensuring the hook always responds safely before Antigravity can fail open.
3. **Plain-text command display**: Full command and working directory are shown without hidden truncation and rendered exclusively via `textContent` (never `innerHTML`) under a strict WebView CSP.
4. **No network ports**: Hook and app communicate locally over a per-user Windows Named Pipe (`\\.\pipe\glowy-<user-SID>`) with `PIPE_REJECT_REMOTE_CLIENTS` and a protected DACL restricted to the current user SID.

---

## Permissions, Privacy & System Footprint

- **No administrator privileges required**: Installs strictly per-user under `%LOCALAPPDATA%\Glowy\`.
- **No telemetry & no network calls**: Glowy never opens TCP/UDP ports and never phones home.
- **In-memory history only**: Command history in the Control Center is never saved to disk.
- **Auto-start disabled by default**: Glowy only runs when you launch it (can be toggled anytime from Settings or the right-click menu).
- **What Glowy accesses**:
  - Local per-user Named Pipe `\\.\pipe\glowy-<SID>`
  - Per-user config file `%LOCALAPPDATA%\Glowy\config.json`
  - Antigravity user hook config `%USERPROFILE%\.gemini\config\hooks.json` (only the `"glowy-gatekeeper"` key is added/removed; all other hooks are preserved)
  - Claude Code user settings `%USERPROFILE%\.claude\settings.json` (or `%CLAUDE_CONFIG_DIR%\settings.json`), only with `-Agent claude-code` / `-Agent all`: only handlers pointing to `glowy-hook.exe` are added/removed, all other hooks and settings are preserved, and the previous file is kept as `settings.json.glowy-backup`
  - Win32 process snapshot (`CreateToolhelp32Snapshot`) inside `glowy-hook.exe` for Claude Code, to find the terminal/IDE window hosting the session (read-only, never leaves the machine)
  - Win32 APIs for monitor work areas (`EnumDisplayMonitors`), global hotkeys while a request is active (`RegisterHotKey`), and token SID lookup (`OpenProcessToken`)

---

## Installation (Windows 11, Per-User, No Admin)

### Option 1 — Prebuilt Release Zip (Recommended, works on work PCs without Rust)
1. Download `glowy-<version>-windows-x64.zip` from the [GitHub Releases](../../releases) page and extract it.
2. Open PowerShell in the extracted folder and run:
   ```powershell
   powershell -ExecutionPolicy Bypass -File .\install-windows.ps1
   ```
   Optional flags:
   - `-Agent antigravity` (default), `-Agent claude-code`, or `-Agent all` — which agent(s) to register Glowy's hooks for. See [Using Glowy with Claude Code](#using-glowy-with-claude-code).
   - `-Matcher "run_command"` (default) — intercept shell commands only (`run_command`). Pass `-Matcher "run_command|write_file|edit_file"` to also gate file edits without prompting on read-only/UI status tools, or `-Matcher "*"` to gate every tool call.
   - `-DisableConflictingHooks` — automatically set `"enabled": false` on any other active `PreToolUse` gatekeepers in `%USERPROFILE%\.gemini\config\hooks.json` (for example `coucou`). Antigravity executes all active `PreToolUse` hooks sequentially: if another closed gatekeeper returns `{"decision":"ask"}`, Antigravity will display a duplicate native permission prompt/toast even after you approve in Glowy.
   - `-Fallback deny` — hard-block commands instead of falling back to Antigravity's native prompt when Glowy is closed.
   - `-ApprovalTimeoutSecs 86400` — how long Glowy waits for your approval (default 24 hours; internal `glowy-hook` timeout is automatically set 60 seconds shorter to preserve fail-safe guarantees).
   - `-AutoStart` — enable per-user Windows Startup shortcut (disabled by default; can also be toggled anytime from Settings or Glowy's right-click menu).
3. Launch **Glowy** from the Start Menu (or `%LOCALAPPDATA%\Glowy\bin\glowy.exe`). *(When upgrading, `install-windows.ps1` automatically restarts Glowy if it was already running.)*
4. Open a **new Antigravity conversation** so Antigravity loads the updated `hooks.json`.

### Option 2 — Build From Source
Requirements: Windows 11, Rust toolchain (`x86_64-pc-windows-msvc`), Visual Studio C++ Build Tools, WebView2 Runtime (preinstalled on Windows 11).

```powershell
cargo build --workspace --release
powershell -ExecutionPolicy Bypass -File .\scripts\install-windows.ps1
```

### Using Glowy with Claude Code
Glowy works with Claude Code in any host (Windows Terminal, VS Code, or the Claude desktop app). Register its hooks with:

```powershell
powershell -ExecutionPolicy Bypass -File .\install-windows.ps1 -Agent claude-code
```

- **Gate on `PermissionRequest`**: Glowy appears only when Claude Code would show its own permission dialog, so Claude Code's own allow/deny rules and permission modes keep working and you never get two prompts for the same action. *Approve* answers `allow`, *Deny* answers `deny` (Claude receives the reason), and Alt+S grants stay scoped to the exact `(session, command, directory)` tuple.
- **Fail-safe fallback**: if Glowy is closed, times out, or the payload is invalid, `glowy-hook.exe` answers with **no decision** (`{}`) and Claude Code shows its native permission dialog. With `-Fallback deny` it answers `deny` instead. No error path ever answers `allow`.
- **Exec-form hooks**: the installer writes `"command": "<path>\\glowy-hook.exe"` plus an `"args"` array, so Claude Code starts the hook directly (no Git Bash or PowerShell in between, no quoting issues with spaces).
- **Lifecycle hooks**: `SessionStart`, `UserPromptSubmit`, `PostToolUse`, `PostToolUseFailure`, `Stop`, `SubagentStop`, and `SessionEnd` drive the mascot states. They always answer `{}` within 1–2 s and never block or continue Claude.
- **Open Claude Code**: `glowy-hook.exe` records the nearest ancestor process that owns a visible window (your terminal, VS Code, or Claude desktop), so *Open {Agent}* and the 1-click on green `Done` focus the right window.
- **Settings → Status** shows a separate *Claude Code Hook* card (install state, matcher, timeout, other `PermissionRequest` hooks that might answer first, and the settings file path).
- **`-ClaudeMatcher`** (default `*`) limits which tools Glowy gates, for example `-ClaudeMatcher "Bash|PowerShell"`. **`-ClaudeSettingsPath`** targets a different settings file.
- Start a **new Claude Code session** after installing so it loads the updated hooks.

---

## Uninstallation

Run the uninstaller from the extracted release zip or from the repository:

```powershell
powershell -ExecutionPolicy Bypass -File .\scripts\uninstall-windows.ps1
```

This cleanly removes `"glowy-gatekeeper"` from `%USERPROFILE%\.gemini\config\hooks.json` and every Glowy handler from Claude Code's `settings.json` (keeping all your other hooks and settings intact), deletes the Start Menu and Startup shortcuts, and removes `%LOCALAPPDATA%\Glowy\bin\`.

To also remove your saved position and preferences (`%LOCALAPPDATA%\Glowy\config.json`), pass `-RemoveConfig`:

```powershell
powershell -ExecutionPolicy Bypass -File .\scripts\uninstall-windows.ps1 -RemoveConfig
```

---

## Configuration & Troubleshooting

User preferences are stored in `%LOCALAPPDATA%\Glowy\config.json` (and can all be edited live from **Settings...**):

```json
{
  "mascot_position": { "x": 1792, "y": 904 },
  "done_hold_secs": 5,
  "thinking_watchdog_secs": 300,
  "working_watchdog_secs": 1800,
  "sound_enabled": true,
  "sound_volume": 35,
  "sound_on_done": true,
  "mascot_size": 112,
  "mascot_skin": "classic",
  "delegate_outside_sandbox": false,
  "allowlist_rules": []
}
```

| Key | Default | Description |
| :--- | :--- | :--- |
| `mascot_position` | `null` | Saved `{ x, y }` coordinates (auto-resets if off-screen) |
| `done_hold_secs` | `5` | Seconds to keep the green **Done** state (`0` = hold until click or next event) |
| `thinking_watchdog_secs` | `300` | Seconds before an inactive **Thinking** session returns to **Idle** (`0` = off) |
| `working_watchdog_secs` | `1800` | Seconds before a long build or background task returns to **Idle** (`0` = off) |
| `sound_enabled` | `true` | Enable/mute synthesized Web Audio cues |
| `sound_volume` | `35` | Audio volume percentage (`0–100`) |
| `sound_on_done` | `true` | Play a subtle completion chime when a turn finishes (`Done`) |
| `mascot_size` | `112` | Mascot overlay size in px (`88`, `112`, or `136`, clamped `72–160`) |
| `mascot_skin` | `"classic"` | Active mascot skin identifier (extensible for future skin packs) |
| `delegate_outside_sandbox` | `false` | Replace Approve with `Open {Agent}` (`force_ask` + focus) on `BypassSandbox` requests |
| `allowlist_rules` | `[]` | Strictly opt-in `Exact`/`Prefix` auto-approve rules (never matches `BypassSandbox` or shell chaining) |

### Avoiding Duplicate Prompts or Native Antigravity Toasts
- **Disable other `PreToolUse` hooks**: Ensure no other gatekeeper hook (e.g. `coucou`) is enabled in `%USERPROFILE%\.gemini\config\hooks.json` (`.\install-windows.ps1 -DisableConflictingHooks`). With conflicting hooks disabled, sandboxed commands and file edits approved in Glowy execute immediately (~100 ms) with zero native Antigravity prompts or toasts.
- **Host sandbox elevation (`BypassSandbox: true`)**: By design, Antigravity treats `BypassSandbox: true` (breaking out of the OS terminal sandbox) as a fail-closed host security boundary so an untrusted workspace `.agents/hooks.json` returning `{"decision":"allow"}` cannot silently escape the sandbox. Therefore, in Antigravity's *Request Review* preset, unsandboxed `BypassSandbox: true` commands still trigger Antigravity's native host-execution prompt and toast unless you either:
  1. Set Antigravity's terminal execution policy to **Always Proceed / Auto** and rely on Glowy as your single desktop gatekeeper (recommended—when Glowy is closed, `glowy-hook.exe` safely returns `force_ask` or `deny` so commands never run unapproved), or
  2. Enable **Delegate outside-sandbox commands to agent** in **Settings → General** (`delegate_outside_sandbox: true`) so Glowy replaces *Approve* with a primary **`Open {Agent} (Alt+Y)`** button that sends `force_ask` and immediately focuses Antigravity for a single native confirmation, or
  3. Allowlist trusted command prefixes (e.g. `git commit`) in Antigravity's permission prompt ("Always allow").
- **Recommended `-Matcher` setting**: Use the default `-Matcher "run_command"` (shell commands only) or `-Matcher "run_command|write_file|edit_file"` (commands + file edits) rather than `-Matcher "*"` if you do not want approval cards on read-only/UI status tools (`read_file`, `update_steps`, `update_focus`).
- **Windows "Agent finished" toast**: Antigravity also sends a native Windows desktop notification when a turn finishes (`Agent finished: ...`), which can overlap Glowy above the system clock. Click `...` on the toast → *Turn off all notifications for Antigravity* (or **Windows Settings → System → Notifications → Antigravity → Off**) and let Glowy's green **Done** state notify you instead.
- **Opt-in hook diagnostics**: To inspect live Antigravity hook payloads locally (off by default), toggle **Hook Debug Logging** directly in **Settings → Status** (or pass `--log-file <path>` / set `GLOWY_HOOK_LOG=<path>`). Enabling it creates `%LOCALAPPDATA%\Glowy\hook-debug.enabled` and logs JSONL entries to `%LOCALAPPDATA%\Glowy\hook-debug.jsonl`, viewable and clearable right from **Settings → Status**.

---

## Architecture

Glowy separates agent specifics, OS APIs, and mascot rendering so new agents, skins, or operating systems can be added without touching UI or gatekeeper logic:

```text
glowy/
├── crates/
│   ├── protocol/              # Agent-neutral internal types, WindowHint & SessionGrantKey
│   ├── adapter-antigravity/   # Antigravity hooks.json camelCase parser & protojson output
│   ├── adapter-claude-code/   # Claude Code snake_case parser & hookSpecificOutput serializer
│   ├── ipc/                   # Local IPC (Windows Named Pipe under platform/)
│   └── hook/                  # Fail-safe `glowy-hook` binary, adapter dispatch (+ opt-in JSONL diagnostics)
├── apps/glowy/                # Tauri v2 app (FIFO queue, history, state machine, vanilla UI)
│   ├── src/diagnostics.rs     # Opt-in hook-debug.enabled toggle & hook-debug.jsonl reader
│   ├── src/hook_status.rs     # Read-only Claude Code settings.json health check
│   ├── src/risk.rs            # Local deterministic command risk highlighter
│   ├── src/rules.rs           # Opt-in allowlist rules with shell-chaining & sandbox guards
│   ├── src/platform/          # OS-isolated monitors, Startup shortcut, hotkeys & window focus
│   └── ui/
│       ├── mascot-component.js # Isolated 60 fps mascot rig, SVG VFX & click/KO animations
│       ├── sound.js            # Zero-dependency Web Audio API sound synthesizer
│       ├── index.html / app.js # Approval card + Control Center (Recent & Session Grants)
│       └── settings.html/js/css # Dedicated Dark Glass Settings window (live config reload)
├── scripts/                   # Per-user Windows install/uninstall scripts, Claude settings helper & its tests
└── docs/                      # Architecture decisions (decisions.md), progress & roadmap
```

---

## License

MIT — see [LICENSE](LICENSE).
