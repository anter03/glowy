---
name: glowy-windows-dev
description: >-
  Runbook for building, testing, and debugging the Glowy Rust/Tauri v2 workspace
  on Windows 11, including MSVC vcvars64 setup, Named Pipe ACLs in sandboxed
  tests, and Antigravity hook testing. Use when compiling, running tests, or
  troubleshooting Windows IPC/hook issues in Glowy.
---

# Glowy Windows Development Runbook

## 1. Building & Testing Rust/Tauri in Sandboxed Shells
When `rustc` reports `linker 'link.exe' not found` inside a sandboxed shell, load the Visual Studio 2019 Build Tools environment before invoking `cargo`:

```powershell
cmd /c '"C:\Program Files (x86)\Microsoft Visual Studio\2019\BuildTools\VC\Auxiliary\Build\vcvars64.bat" >nul && cargo test --workspace --offline'
```

- Only run `cargo fetch` outside the sandbox when adding or updating crates; keep all builds and tests offline inside the sandbox.
- If `cargo build -p glowy` fails with `Accesso negato (os error 5)` on `target\debug\glowy.exe`, an existing `glowy.exe` instance is running and must be closed first.
- On Windows, `Stop-Process` is asynchronous: any script replacing `glowy.exe` must call `Wait-Process` and retry `Copy-Item` before overwriting the binary.

## 2. Windows Named Pipe ACLs (`crates/ipc`)
- Production pipes use `\\.\pipe\glowy-<user-SID>` with `PIPE_REJECT_REMOTE_CLIENTS` and a protected DACL `D:P(A;;GA;;;{user_sid})`.
- Under restricted tokens / Windows AppContainer (such as sandboxed test runs), `CreateNamedPipeW` must also include the current token's `TokenRestrictedSids` and `TokenAppContainerSid` (when present) or client `OpenOptions::open` fails with `os error 5`. On normal desktop tokens these extra SIDs are absent.

## 3. Testing Antigravity Hooks Live
- `.agents/hooks.json` uses the distinct hook group name `"glowy-workspace-dev"` (never `"glowy-gatekeeper"`, because Antigravity merges same-named hook groups across workspace and global `~/.gemini/config/hooks.json`, which would cause global `"enabled": true` to activate workspace debug handlers and run `glowy-hook` twice).
- `.agents/hooks.json` runs `command` via `cmd /c` with working directory `.agents\`, so relative binary paths start with `..\target\debug\glowy-hook.exe`.
- Antigravity discovers `.agents/hooks.json` at session start; open a **new conversation** after enabling `"enabled": true` to test live.
- Reset `"enabled": false` when resuming normal development.
- To capture live Antigravity payloads without modifying `hooks.json`, create `%LOCALAPPDATA%\Glowy\hook-debug.enabled` (writes JSONL to `%LOCALAPPDATA%\Glowy\hook-debug.jsonl`; delete `.enabled` when done).
- Note on Antigravity `BypassSandbox: true`: routine unsandboxed commands route through `glowy-hook`, whereas commands overwriting protected external paths (`~/.gemini/config/hooks.json`, `%LOCALAPPDATA%\Glowy`) can still trigger Antigravity's built-in security prompt before or after `PreToolUse` even in `Auto` mode.
