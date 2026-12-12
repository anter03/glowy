# Glowy

A lightweight, always-on-top desktop gatekeeper mascot for AI coding agents on **Windows 11**, built with **Tauri v2 (Rust)** and zero frontend frameworks.

When **Antigravity** wants to run a shell command, Glowy wakes up, displays the **full command and working directory as plain text**, and lets you approve, approve for the current session, or deny it—without ever auto-approving on error.

---

## What Glowy Does

- **Always-visible animated mascot**: Floats above the system clock by default, draggable anywhere across multi-monitor setups, remembers its position, and automatically resets to default if it ever ends up off-screen.
- **5 live agent states**:
  - **Idle** (light blue): No active task.
  - **Thinking** (warm yellow): Agent is reasoning (`PreInvocation` / `PostToolUse`).
  - **Working** (amber): Approved command or background task (`Stop.fullyIdle == false`) is running.
  - **Request** (coral): Command approval required—the Dark Glass card opens automatically toward the inside of the screen.
  - **Done** (emerald green): Turn completed (`Stop`), returning automatically to Idle after a configurable hold time (default `5s`).
- **Multi-session FIFO queue**: Requests from multiple conversations or future agents never overwrite each other; the card shows the source agent, session ID, and pending count.
- **Global shortcuts (request-only)**:
  - `Alt+Y` — Approve command once
  - `Alt+S` — Approve for this session (**strictly** matched on the exact tuple: agent + conversation + identical command + identical working directory)
  - `Alt+N` — Deny command
  - Shortcuts are registered via Win32 `RegisterHotKey` **only** while a request is pending and immediately unregistered afterward so they never collide with your IDE.
- **Control Center on click**: Clicking Glowy outside of an approval request opens a Dark Glass Control Center with a live elapsed timer, an in-memory **Recent** command history (last 20 commands, never persisted to disk, expandable with Copy), and a **Session Grants** tab to revoke individual or all `Alt+S` grants anytime.
- **Dedicated Settings window & Web Audio cues**: Open *Impostazioni...* from the right-click menu or card gear icon to configure auto-start, `Done` hold duration, `Working`/`Thinking` watchdogs, synthesized Web Audio sound cues (with 1-click Mute and volume slider), mascot size (`S`/`M`/`L`), and future mascot skins—all applied live without restarting Glowy.
- **Right-click menu**: *Impostazioni...*, *Silenzia suoni*, *Avvia con Windows* (per-user Startup toggle, disabled by default), *Reimposta posizione* (Reset position), and *Esci* (Quit).

---

## Security & Fail-Safe Guarantees

Antigravity's user/workspace `hooks.json` hooks **fail open** on crashes, non-zero exits, invalid JSON, or hook timeouts. Glowy is designed around that invariant:

1. **Never auto-approves on error**: `glowy-hook.exe` wraps its entire execution in `catch_unwind` and always exits with code `0`, emitting strict protojson `{"decision":"force_ask",...}` (or `"deny"` with `--fallback deny`) if Glowy is closed, unreachable, times out, or receives malformed input.
2. **Internal timeout guard**: `hooks.json` is configured with a `86400s` (24-hour) timeout by default (configurable via `-ApprovalTimeoutSecs`) while `glowy-hook.exe` enforces a strictly shorter internal timeout (`86340s`), so approval cards stay open on Glowy without expiring while you step away and still respond safely before Antigravity could ever fail open.
3. **Plain-text command display**: Full command and working directory are shown without hidden truncation and rendered exclusively via `textContent` (never `innerHTML`) under a strict WebView CSP.
4. **No network ports**: Hook and app communicate locally over a per-user Windows Named Pipe (`\\.\pipe\glowy-<user-SID>`) with `PIPE_REJECT_REMOTE_CLIENTS` and a protected DACL restricted to the current user SID.

---

## Permissions, Privacy & System Footprint

- **No administrator privileges required**: Installs strictly per-user under `%LOCALAPPDATA%\Glowy\`.
- **No telemetry & no network calls**: Glowy never opens TCP/UDP ports and never phones home.
- **Auto-start disabled by default**: Glowy only runs when you launch it.
- **What Glowy accesses**:
  - Local per-user Named Pipe `\\.\pipe\glowy-<SID>`
  - Per-user config file `%LOCALAPPDATA%\Glowy\config.json`
  - Antigravity user hook config `%USERPROFILE%\.gemini\config\hooks.json` (only the `"glowy-gatekeeper"` key is added/removed; all other hooks are preserved)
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
   - `-Matcher "run_command"` (default) — intercept shell commands only (`run_command`). Pass `-Matcher "run_command|write_file|edit_file"` to also gate file edits without prompting on read-only/UI status tools, or `-Matcher "*"` to gate every tool call.
   - `-DisableConflictingHooks` — automatically set `"enabled": false` on any other active `PreToolUse` gatekeepers in `%USERPROFILE%\.gemini\config\hooks.json` (for example `coucou`). Antigravity executes all active `PreToolUse` hooks sequentially: if another closed gatekeeper returns `{"decision":"ask"}`, Antigravity will display a duplicate native permission prompt/toast even after you approve in Glowy.
   - `-Fallback deny` — hard-block commands instead of falling back to Antigravity's native prompt when Glowy is closed.
   - `-ApprovalTimeoutSecs 86400` — how long Glowy waits for your approval (default 24 hours; internal `glowy-hook` timeout is automatically set 60 seconds shorter to preserve fail-safe guarantees).
   - `-AutoStart` — enable per-user Windows Startup shortcut (disabled by default; can also be toggled anytime from Glowy's right-click menu).
3. Launch **Glowy** from the Start Menu (or `%LOCALAPPDATA%\Glowy\bin\glowy.exe`).
4. Open a **new Antigravity conversation** so Antigravity loads the updated `hooks.json`.

### Option 2 — Build From Source
Requirements: Windows 11, Rust toolchain (`x86_64-pc-windows-msvc`), Visual Studio C++ Build Tools, WebView2 Runtime (preinstalled on Windows 11).

```powershell
cargo build --workspace --release
powershell -ExecutionPolicy Bypass -File .\scripts\install-windows.ps1
```

---

## Uninstallation

Run the uninstaller from the extracted release zip or from the repository:

```powershell
powershell -ExecutionPolicy Bypass -File .\scripts\uninstall-windows.ps1
```

This cleanly removes `"glowy-gatekeeper"` from `%USERPROFILE%\.gemini\config\hooks.json` (keeping all your other hooks intact), deletes the Start Menu shortcut, and removes `%LOCALAPPDATA%\Glowy\bin\`.

To also remove your saved position and preferences (`%LOCALAPPDATA%\Glowy\config.json`), pass `-RemoveConfig`:

```powershell
powershell -ExecutionPolicy Bypass -File .\scripts\uninstall-windows.ps1 -RemoveConfig
```

---

## Configuration & Troubleshooting

User preferences are stored in `%LOCALAPPDATA%\Glowy\config.json`:

```json
{
  "mascot_position": { "x": 1792, "y": 904 },
  "done_hold_secs": 5,
  "thinking_watchdog_secs": 300,
  "working_watchdog_secs": 1800,
  "sound_enabled": true,
  "sound_volume": 35,
  "sound_on_done": false,
  "mascot_size": 112,
  "mascot_skin": "classic"
}
```

- `done_hold_secs` (default `5`): Seconds to keep the green **Done** state before returning to **Idle**. Set to `0` to keep **Done** until the next agent event.
- `thinking_watchdog_secs` (default `300`): Seconds before an inactive **Thinking** session automatically returns to **Idle** (`0` disables expiry).
- `working_watchdog_secs` (default `1800`): Seconds before a long build or background task (**Working**) automatically returns to **Idle** (`0` disables expiry).

### Avoiding Duplicate Prompts or Native Antigravity Toasts
- **Disable other `PreToolUse` hooks**: Ensure no other gatekeeper hook (e.g. `coucou`) is enabled in `%USERPROFILE%\.gemini\config\hooks.json` (`.\install-windows.ps1 -DisableConflictingHooks`). With conflicting hooks disabled, sandboxed commands and file edits approved in Glowy execute immediately (~100 ms) with zero native Antigravity prompts or toasts.
- **Host sandbox elevation (`BypassSandbox: true`)**: By design, Antigravity treats `BypassSandbox: true` (breaking out of the OS terminal sandbox) as a fail-closed host security boundary so an untrusted workspace `.agents/hooks.json` returning `{"decision":"allow"}` cannot silently escape the sandbox. Therefore, in Antigravity's *Request Review* preset, unsandboxed `BypassSandbox: true` commands still trigger Antigravity's native host-execution prompt and toast unless you either:
  1. Allowlist trusted command prefixes (e.g. `git commit`) in Antigravity's permission prompt ("Always allow"), or
  2. Set Antigravity's terminal execution policy to *Always Proceed* / *Auto* and rely on Glowy as your single desktop gatekeeper (when Glowy is closed, `glowy-hook.exe` safely returns `force_ask` or `deny` so commands never run unapproved).
- **Recommended `-Matcher` setting**: Use the default `-Matcher "run_command"` (shell commands only) or `-Matcher "run_command|write_file|edit_file"` (commands + file edits) rather than `-Matcher "*"` if you do not want approval cards on read-only/UI status tools (`read_file`, `update_steps`, `update_focus`).
- **Windows "Agent finished" toast**: Antigravity also sends a native Windows desktop notification when a turn finishes (`Agent finished: ...`), which can overlap Glowy above the system clock. Click `...` on the toast → *Turn off all notifications for Antigravity* (or **Windows Settings → System → Notifications → Antigravity → Off**) and let Glowy's green **Done** state notify you instead.
- **Opt-in hook diagnostics**: To inspect live Antigravity hook payloads locally (off by default), pass `--log-file <path>`, set `GLOWY_HOOK_LOG=<path>`, or create `%LOCALAPPDATA%\Glowy\hook-debug.enabled` (writes JSONL to `%LOCALAPPDATA%\Glowy\hook-debug.jsonl`; delete the `.enabled` file when done).

---

## Architecture

Glowy separates agent specifics, OS APIs, and mascot rendering so new agents or operating systems can be added without touching UI or gatekeeper logic:

```text
glowy/
├── crates/
│   ├── protocol/              # Agent-neutral internal types & strict SessionGrantKey
│   ├── adapter-antigravity/   # Antigravity hooks.json camelCase parser & protojson output
│   ├── ipc/                   # Local IPC (Windows Named Pipe under platform/)
│   └── hook/                  # Fail-safe `glowy-hook` binary
├── apps/glowy/                # Tauri v2 app (FIFO queue, state machine, vanilla UI)
│   ├── src/platform/          # OS-isolated monitors & request-only global hotkeys
│   └── ui/mascot-component.js # Isolated mascot component (receives only state name)
├── scripts/                   # Per-user Windows install & uninstall PowerShell scripts
└── docs/                      # Architecture decisions (decisions.md) & progress log
```

---

## License

MIT — see [LICENSE](LICENSE).
