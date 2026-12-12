# Glowy — Product & Engineering Roadmap

This document tracks prioritized post-Milestone 9 improvements for Glowy so ideas stay organized across sessions.

## Milestone 10 — Risk Highlighter, Blur Auto-Hide & Esc Key *(Completed)*
- **Deterministic Risk Highlighter (`apps/glowy/src/risk.rs`)**: Local rule-based classifier (zero AI, zero network) that flags high-risk (`rm -rf`, `Remove-Item -Recurse -Force`, `git push --force`, `git reset --hard`, `curl | sh`, `iwr | iex`, `Set-ExecutionPolicy`, etc.) and medium-risk (`BypassSandbox: true`, `git push`, package publish) commands with a clear visual pill badge in the approval card.
- **Control Center auto-hide on blur**: Automatically closes the `card` window when clicking outside while in `Idle`/`Thinking`/`Working`/`Done`, while keeping active `Request` approval cards pinned on screen.
- **Keyboard ergonomics**: `Esc` closes the Control Center (when no request is pending) and closes the Settings window.

## Milestone 11 — System Tray & Screen-Share Hide *(Completed)*
- Native Windows System Tray icon with quick actions: *Show/Hide Mascot* (1-click hide during screen sharing/calls), *Open Control Center*, *Mute Sounds*, *Settings*, and *Quit*.

## Milestone 12 — Persistent Opt-In Allowlist & Expiring Session Grants
- Dedicated **Rules** tab in Settings for user-curated, exact/prefix read-only allowlist rules (e.g., `git status`, `git diff`, `cargo test`), strictly opt-in and 1-click revocable.
- Optional TTL expiration for `Alt+S` session grants (e.g. 30m / 60m / Until restart).

## Milestone 13 — Custom Mascot Skins (`%LOCALAPPDATA%\Glowy\skins\`)
- Dynamic skin pack loader reading custom sprite sets (`idle/thinking/working/request/done.webp` or `.png`) from `%LOCALAPPDATA%\Glowy\skins\<pack>\` and exposing them live in Settings → **Appearance & Skins**.

## Milestone 14 — Multi-Agent Adapters & `v0.1.0` Public Release
- Additional adapter crates (`crates/adapter-claude-code`, `crates/adapter-gemini-cli`) reusing the existing `protocol`, `ipc`, and FIFO queue unchanged.
- Global hotkey (e.g. `Alt+G`) to toggle the Control Center and a small pending-count badge on the mascot when `pending_count >= 2`.
- Tag `v0.1.0` to trigger `.github/workflows/release.yml` and publish `glowy-v0.1.0-windows-x64.zip` + `SHA256SUMS.txt` on GitHub Releases.
