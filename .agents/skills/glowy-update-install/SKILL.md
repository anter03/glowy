---
name: glowy-update-install
description: >-
  Builds the Glowy workspace in release mode (offline, with MSVC vcvars64) and
  updates/reinstalls the per-user Windows 11 binaries (`glowy.exe`,
  `glowy-hook.exe`) and Antigravity hooks via `scripts/install-windows.ps1`,
  automatically restarting Glowy when already running. Use whenever the user
  asks to update, rebuild, deploy, or reinstall Glowy locally.
---

# Glowy — Update & Reinstall Runbook (Windows 11)

Use this procedure whenever the user asks to rebuild, update, or reinstall Glowy on their local Windows 11 machine.

## Preconditions & Guardrails
- Only run the installation step when the user explicitly asks to update/reinstall Glowy (because `scripts/install-windows.ps1` updates `%LOCALAPPDATA%\Glowy\bin\` and `%USERPROFILE%\.gemini\config\hooks.json`).
- Keep build/test steps **inside the sandbox** (`BypassSandbox: false`) and run **only** `scripts/install-windows.ps1` as its own separate command with `BypassSandbox: true`. Never chain the build and install steps into a single unsandboxed command.

## Step 1 — Test & Build Release (Sandboxed, Offline)
Load Visual Studio 2019 Build Tools (`vcvars64.bat`), run the offline workspace test suite, and build the release binaries (`target\release\glowy.exe` and `target\release\glowy-hook.exe`):

```powershell
cmd /c '"C:\Program Files (x86)\Microsoft Visual Studio\2019\BuildTools\VC\Auxiliary\Build\vcvars64.bat" >nul && cargo test --workspace --offline && cargo build --workspace --release --offline'
```

- Run this with `BypassSandbox: false`.
- Wait for it to succeed (`exit code 0`) before running Step 2.
- If `cargo build` fails with `Accesso negato (os error 5)` on `target\release\glowy.exe`, a dev/release instance launched directly from `target\` is still running and must be closed first.

## Step 2 — Install & Restart Per-User Glowy (`BypassSandbox: true`)
Run `scripts/install-windows.ps1` as a standalone command with `BypassSandbox: true`:

```powershell
powershell -ExecutionPolicy Bypass -File .\scripts\install-windows.ps1
```

What this script does automatically:
1. Detects any running `%LOCALAPPDATA%\Glowy\bin\glowy.exe`, stops it cleanly (`Stop-Process` + `Wait-Process`), and remembers to relaunch it afterward.
2. Copies `target\release\glowy.exe` and `target\release\glowy-hook.exe` to `%LOCALAPPDATA%\Glowy\bin\` with retry logic (`Copy-FileWithRetry`).
3. Safely merges only `"glowy-gatekeeper"` into `%USERPROFILE%\.gemini\config\hooks.json` (UTF-8 without BOM), preserving all other hooks and warning if conflicting `PreToolUse` hooks exist.
4. Refreshes the Start Menu shortcut and automatically restarts `glowy.exe` if it was already running.

### Optional Flags (only pass if requested by the user)
- `-Matcher "run_command"` (default) / `-Matcher "run_command|write_file|edit_file"` / `-Matcher "*"`
- `-DisableConflictingHooks` — disables other active `PreToolUse` hook groups in `hooks.json`
- `-AutoStart` — enables the per-user Windows Startup shortcut
- `-Fallback deny` — hard-blocks instead of `force_ask` when Glowy is closed
- `-ApprovalTimeoutSecs 86400` — custom approval timeout (internal hook timeout is automatically set 60s shorter)

> **Note**: Because `install-windows.ps1` writes to `%LOCALAPPDATA%\Glowy` and `%USERPROFILE%\.gemini\config\hooks.json`, Antigravity may show a native host confirmation prompt even after approval in Glowy.

## Step 3 — Post-Install Check
- Confirm `install-windows.ps1` printed `Glowy installed successfully`.
- Report whether Glowy restarted automatically (`Status : Glowy restarted automatically.`). If it was not running beforehand, tell the user they can launch it from the Start Menu (or offer to start `%LOCALAPPDATA%\Glowy\bin\glowy.exe`).
- Remind the user: binary updates to `glowy.exe` take effect immediately on restart; if `hooks.json` parameters changed, open a **new Antigravity conversation** for the updated hooks to take effect.
