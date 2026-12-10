//! Windows-specific console confirmation prompt for Milestone 1.
//!
//! Opens `CONIN$` and `CONOUT$` directly so the hook's piped `stdin` and
//! `stdout` remain untouched for Antigravity's JSON protocol. When Antigravity
//! spawns the hook without an attached console, this module allocates a
//! temporary console window via `AllocConsole` and frees it before returning.

use super::{format_prompt_plain_text, parse_console_answer};
use glowy_protocol::{ApprovalDecision, ApprovalRequest};
use std::ffi::c_void;
use std::fs::OpenOptions;
use std::io::{BufRead, BufReader, Write};

#[link(name = "kernel32")]
extern "system" {
    fn AllocConsole() -> i32;
    fn FreeConsole() -> i32;
    fn GetConsoleWindow() -> *mut c_void;
    fn SetConsoleTitleW(lp_console_title: *const u16) -> i32;
}

#[link(name = "user32")]
extern "system" {
    fn IsWindowVisible(h_wnd: *mut c_void) -> i32;
    fn ShowWindow(h_wnd: *mut c_void, n_cmd_show: i32) -> i32;
    fn SetForegroundWindow(h_wnd: *mut c_void) -> i32;
}

const SW_SHOW: i32 = 5;

struct ConsoleGuard {
    allocated: bool,
}

impl Drop for ConsoleGuard {
    fn drop(&mut self) {
        if self.allocated {
            // SAFETY: Only called when this process called AllocConsole successfully.
            unsafe {
                FreeConsole();
            }
        }
    }
}

/// Returns true if the process is already attached to a user-visible terminal
/// (such as Windows Terminal, an integrated IDE terminal, or a visible conhost).
fn has_visible_console() -> bool {
    if std::env::var_os("WT_SESSION").is_some() || std::env::var_os("TERM_PROGRAM").is_some() {
        return true;
    }
    // SAFETY: GetConsoleWindow and IsWindowVisible are safe read-only Win32 queries.
    unsafe {
        let hwnd = GetConsoleWindow();
        !hwnd.is_null() && IsWindowVisible(hwnd) != 0
    }
}

/// Prompts the user directly through the Windows console device (`CONIN$` / `CONOUT$`).
pub fn prompt_user_in_console(req: &ApprovalRequest) -> Result<ApprovalDecision, String> {
    let mut guard = ConsoleGuard { allocated: false };

    let (con_in, mut con_out) = if has_visible_console() {
        open_console_handles()
            .map_err(|e| format!("failed to open CONIN$/CONOUT$ on visible console: {e}"))?
    } else {
        // Detach from any hidden console inherited from Antigravity / `cmd /c`
        // before allocating a fresh visible window for the user.
        // SAFETY: FreeConsole is safe even if no console is attached.
        unsafe {
            FreeConsole();
        }
        // SAFETY: AllocConsole creates a new console for this process.
        let ok = unsafe { AllocConsole() };
        if ok == 0 {
            return Err("no visible console and AllocConsole failed".to_string());
        }
        guard.allocated = true;
        configure_allocated_console();
        open_console_handles()
            .map_err(|e| format!("failed to open CONIN$/CONOUT$ after AllocConsole: {e}"))?
    };

    let banner = format_prompt_plain_text(req);
    con_out
        .write_all(banner.as_bytes())
        .map_err(|e| format!("failed to write to CONOUT$: {e}"))?;
    con_out
        .flush()
        .map_err(|e| format!("failed to flush CONOUT$: {e}"))?;

    let mut reader = BufReader::new(con_in);
    let mut line = String::new();

    loop {
        con_out
            .write_all(b"Choice [a/d/f]: ")
            .map_err(|e| format!("failed to write prompt to CONOUT$: {e}"))?;
        con_out
            .flush()
            .map_err(|e| format!("failed to flush CONOUT$: {e}"))?;

        line.clear();
        let bytes = reader
            .read_line(&mut line)
            .map_err(|e| format!("failed to read from CONIN$: {e}"))?;
        if bytes == 0 {
            return Err("CONIN$ closed before user answered".to_string());
        }

        if let Some(decision) = parse_console_answer(&line) {
            return Ok(decision);
        }

        let _ = con_out.write_all(b"Invalid choice. Enter 'a' (approve), 'd' (deny), or 'f' (force_ask).\n");
        let _ = con_out.flush();
    }
}

fn open_console_handles() -> Result<(std::fs::File, std::fs::File), std::io::Error> {
    let con_in = OpenOptions::new().read(true).write(true).open("CONIN$")?;
    let con_out = OpenOptions::new().read(true).write(true).open("CONOUT$")?;
    Ok((con_in, con_out))
}

fn configure_allocated_console() {
    let title: Vec<u16> = "Glowy Gatekeeper\0".encode_utf16().collect();
    // SAFETY: `title` is NUL-terminated UTF-16.
    unsafe {
        SetConsoleTitleW(title.as_ptr());
        let hwnd = GetConsoleWindow();
        if !hwnd.is_null() {
            ShowWindow(hwnd, SW_SHOW);
            SetForegroundWindow(hwnd);
        }
    }
}
