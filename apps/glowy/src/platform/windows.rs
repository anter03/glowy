//! Windows 11 platform integration: multi-monitor work areas and request-only
//! global hotkeys (`Alt+Y`, `Alt+N`, `Alt+S`) via Win32 `RegisterHotKey`.

use super::{HotkeyAction, MonitorRect};
use glowy_protocol::WindowHint;
use std::ffi::c_void;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use std::ptr;
use std::sync::mpsc;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

type Bool = i32;
type Dword = u32;
type Uint = u32;
type Handle = *mut c_void;
type Lparam = isize;
type Wparam = usize;

const SPI_GETWORKAREA: Uint = 0x0030;
const WM_HOTKEY: Uint = 0x0312;
const WM_APP_ENABLE_HOTKEYS: Uint = 0x8001;
const WM_APP_DISABLE_HOTKEYS: Uint = 0x8002;
const WM_QUIT: Uint = 0x0012;

const MOD_ALT: Uint = 0x0001;
const MOD_NOREPEAT: Uint = 0x4000;

const VK_Y: Uint = 0x59;
const VK_N: Uint = 0x4E;
const VK_S: Uint = 0x53;

const ID_APPROVE: i32 = 1;
const ID_DENY: i32 = 2;
const ID_SESSION: i32 = 3;

const SW_RESTORE: i32 = 9;
const PROCESS_QUERY_LIMITED_INFORMATION: Dword = 0x1000;

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[repr(C)]
struct MonitorInfo {
    cb_size: Dword,
    rc_monitor: Rect,
    rc_work: Rect,
    dw_flags: Dword,
}

#[repr(C)]
#[derive(Default)]
struct Point {
    x: i32,
    y: i32,
}

#[repr(C)]
#[derive(Default)]
struct Msg {
    hwnd: Handle,
    message: Uint,
    w_param: Wparam,
    l_param: Lparam,
    time: Dword,
    pt: Point,
}

type MonitorEnumProc =
    unsafe extern "system" fn(hmonitor: Handle, hdc: Handle, lprc: *mut Rect, dw_data: Lparam) -> Bool;
type WndEnumProc = unsafe extern "system" fn(hwnd: Handle, l_param: Lparam) -> Bool;

#[link(name = "user32")]
extern "system" {
    fn SystemParametersInfoW(
        ui_action: Uint,
        ui_param: Uint,
        pv_param: *mut c_void,
        f_win_ini: Uint,
    ) -> Bool;
    fn EnumDisplayMonitors(
        hdc: Handle,
        lprc_clip: *const Rect,
        lpfn_enum: MonitorEnumProc,
        dw_data: Lparam,
    ) -> Bool;
    fn GetMonitorInfoW(h_monitor: Handle, lpmi: *mut MonitorInfo) -> Bool;
    fn RegisterHotKey(h_wnd: Handle, id: i32, fs_modifiers: Uint, vk: Uint) -> Bool;
    fn UnregisterHotKey(h_wnd: Handle, id: i32) -> Bool;
    fn PeekMessageW(
        lp_msg: *mut Msg,
        h_wnd: Handle,
        w_msg_filter_min: Uint,
        w_msg_filter_max: Uint,
        w_remove_msg: Uint,
    ) -> Bool;
    fn GetMessageW(
        lp_msg: *mut Msg,
        h_wnd: Handle,
        w_msg_filter_min: Uint,
        w_msg_filter_max: Uint,
    ) -> Bool;
    fn PostThreadMessageW(
        id_thread: Dword,
        msg: Uint,
        w_param: Wparam,
        l_param: Lparam,
    ) -> Bool;
    fn EnumWindows(lp_enum_func: WndEnumProc, l_param: Lparam) -> Bool;
    fn IsWindowVisible(h_wnd: Handle) -> Bool;
    fn IsIconic(h_wnd: Handle) -> Bool;
    fn GetWindowTextW(h_wnd: Handle, lp_string: *mut u16, n_max_count: i32) -> i32;
    fn GetWindowThreadProcessId(h_wnd: Handle, lpdw_process_id: *mut Dword) -> Dword;
    fn GetForegroundWindow() -> Handle;
    fn AttachThreadInput(id_attach: Dword, id_attach_to: Dword, f_attach: Bool) -> Bool;
    fn ShowWindow(h_wnd: Handle, n_cmd_show: i32) -> Bool;
    fn BringWindowToTop(h_wnd: Handle) -> Bool;
    fn SetForegroundWindow(h_wnd: Handle) -> Bool;
    fn GetCursorPos(lp_point: *mut Point) -> Bool;
}

#[link(name = "kernel32")]
extern "system" {
    fn GetCurrentThreadId() -> Dword;
    fn OpenProcess(dw_desired_access: Dword, b_inherit_handle: Bool, dw_process_id: Dword) -> Handle;
    fn QueryFullProcessImageNameW(
        h_process: Handle,
        dw_flags: Dword,
        lp_exe_name: *mut u16,
        lpdw_size: *mut Dword,
    ) -> Bool;
    fn CloseHandle(h_object: Handle) -> Bool;
}

/// Returns the current cursor position in physical screen coordinates.
pub fn cursor_screen_pos() -> Option<(i32, i32)> {
    let mut pt = Point::default();
    let ok = unsafe { GetCursorPos(&mut pt) };
    if ok != 0 {
        Some((pt.x, pt.y))
    } else {
        None
    }
}

pub fn primary_work_area() -> MonitorRect {
    let mut rect = Rect::default();
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            (&mut rect as *mut Rect) as *mut c_void,
            0,
        )
    };
    if ok != 0 {
        MonitorRect {
            left: rect.left,
            top: rect.top,
            right: rect.right,
            bottom: rect.bottom,
        }
    } else {
        MonitorRect {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1032,
        }
    }
}

unsafe extern "system" fn enum_monitor_cb(
    hmonitor: Handle,
    _hdc: Handle,
    _lprc: *mut Rect,
    dw_data: Lparam,
) -> Bool {
    let list = &mut *(dw_data as *mut Vec<MonitorRect>);
    let mut info = MonitorInfo {
        cb_size: std::mem::size_of::<MonitorInfo>() as Dword,
        rc_monitor: Rect::default(),
        rc_work: Rect::default(),
        dw_flags: 0,
    };
    if GetMonitorInfoW(hmonitor, &mut info) != 0 {
        list.push(MonitorRect {
            left: info.rc_work.left,
            top: info.rc_work.top,
            right: info.rc_work.right,
            bottom: info.rc_work.bottom,
        });
    }
    1
}

pub fn all_work_areas() -> Vec<MonitorRect> {
    let mut list: Vec<MonitorRect> = Vec::new();
    let ptr = (&mut list as *mut Vec<MonitorRect>) as Lparam;
    unsafe {
        EnumDisplayMonitors(ptr::null_mut(), ptr::null(), enum_monitor_cb, ptr);
    }
    if list.is_empty() {
        list.push(primary_work_area());
    }
    list
}

/// Manages global Win32 hotkeys (`Alt+Y`, `Alt+N`, `Alt+S`) on a dedicated
/// message-loop thread. Hotkeys are registered ONLY while active (`request`).
pub struct HotkeyController {
    thread_id: Dword,
}

impl HotkeyController {
    pub fn start<F>(on_hotkey: F) -> Self
    where
        F: Fn(HotkeyAction) + Send + 'static,
    {
        let (tx, rx) = mpsc::channel::<Dword>();
        std::thread::spawn(move || {
            // Ensure this thread has a Win32 message queue before announcing its thread ID.
            let mut msg = Msg::default();
            unsafe {
                PeekMessageW(&mut msg, ptr::null_mut(), 0, 0, 0);
            }
            let tid = unsafe { GetCurrentThreadId() };
            let _ = tx.send(tid);

            let mut registered = false;
            loop {
                let res = unsafe { GetMessageW(&mut msg, ptr::null_mut(), 0, 0) };
                if res <= 0 {
                    break;
                }
                match msg.message {
                    WM_APP_ENABLE_HOTKEYS => {
                        if !registered {
                            unsafe {
                                RegisterHotKey(ptr::null_mut(), ID_APPROVE, MOD_ALT | MOD_NOREPEAT, VK_Y);
                                RegisterHotKey(ptr::null_mut(), ID_DENY, MOD_ALT | MOD_NOREPEAT, VK_N);
                                RegisterHotKey(ptr::null_mut(), ID_SESSION, MOD_ALT | MOD_NOREPEAT, VK_S);
                            }
                            registered = true;
                        }
                    }
                    WM_APP_DISABLE_HOTKEYS => {
                        if registered {
                            unsafe {
                                UnregisterHotKey(ptr::null_mut(), ID_APPROVE);
                                UnregisterHotKey(ptr::null_mut(), ID_DENY);
                                UnregisterHotKey(ptr::null_mut(), ID_SESSION);
                            }
                            registered = false;
                        }
                    }
                    WM_HOTKEY => {
                        let action = match msg.w_param as i32 {
                            ID_APPROVE => Some(HotkeyAction::Approve),
                            ID_DENY => Some(HotkeyAction::Deny),
                            ID_SESSION => Some(HotkeyAction::ApproveForSession),
                            _ => None,
                        };
                        if let Some(act) = action {
                            on_hotkey(act);
                        }
                    }
                    _ => {}
                }
            }

            if registered {
                unsafe {
                    UnregisterHotKey(ptr::null_mut(), ID_APPROVE);
                    UnregisterHotKey(ptr::null_mut(), ID_DENY);
                    UnregisterHotKey(ptr::null_mut(), ID_SESSION);
                }
            }
        });

        let thread_id = rx.recv().unwrap_or(0);
        Self { thread_id }
    }

    pub fn set_active(&self, active: bool) {
        if self.thread_id == 0 {
            return;
        }
        let msg = if active {
            WM_APP_ENABLE_HOTKEYS
        } else {
            WM_APP_DISABLE_HOTKEYS
        };
        unsafe {
            PostThreadMessageW(self.thread_id, msg, 0, 0);
        }
    }
}

impl Drop for HotkeyController {
    fn drop(&mut self) {
        if self.thread_id != 0 {
            unsafe {
                PostThreadMessageW(self.thread_id, WM_QUIT, 0, 0);
            }
        }
    }
}

fn startup_shortcut_path() -> Option<PathBuf> {
    let app_data = std::env::var_os("APPDATA")?;
    Some(
        PathBuf::from(app_data)
            .join("Microsoft")
            .join("Windows")
            .join("Start Menu")
            .join("Programs")
            .join("Startup")
            .join("Glowy.lnk"),
    )
}

/// Returns true if the per-user Windows Startup shortcut for Glowy exists.
pub fn is_auto_start_enabled() -> bool {
    startup_shortcut_path()
        .map(|p| p.exists())
        .unwrap_or(false)
}

/// Enables or disables per-user Windows auto-start via the Startup folder shortcut
/// (`%APPDATA%\Microsoft\Windows\Start Menu\Programs\Startup\Glowy.lnk`).
/// Requires no administrator privileges and touches no registry keys.
pub fn set_auto_start(enabled: bool) -> Result<(), String> {
    let shortcut = startup_shortcut_path()
        .ok_or_else(|| "APPDATA environment variable is not set".to_string())?;

    if !enabled {
        if shortcut.exists() {
            std::fs::remove_file(&shortcut)
                .map_err(|e| format!("failed to remove startup shortcut: {e}"))?;
        }
        return Ok(());
    }

    let exe = std::env::current_exe()
        .map_err(|e| format!("failed to resolve current executable path: {e}"))?;
    let work_dir = exe
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."));

    let esc = |p: &std::path::Path| p.to_string_lossy().replace('\'', "''");
    let script = format!(
        "$s = (New-Object -ComObject WScript.Shell).CreateShortcut('{}'); \
         $s.TargetPath = '{}'; \
         $s.WorkingDirectory = '{}'; \
         $s.Description = 'Glowy - AI Agent Gatekeeper'; \
         $s.Save()",
        esc(&shortcut),
        esc(&exe),
        esc(&work_dir),
    );

    let status = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", &script])
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map_err(|e| format!("failed to launch PowerShell for startup shortcut: {e}"))?;

    if !status.success() {
        return Err(format!("PowerShell exited with status {status}"));
    }
    Ok(())
}

struct WindowCandidate {
    hwnd: Handle,
    score: i32,
}

struct EnumSearchCtx<'a> {
    hint: &'a WindowHint,
    self_pid: Dword,
    best: Option<WindowCandidate>,
}

fn query_process_basename(pid: Dword) -> Option<String> {
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if handle.is_null() {
        return None;
    }
    let mut buf = [0u16; 512];
    let mut len = buf.len() as Dword;
    let ok = unsafe { QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut len) };
    unsafe {
        CloseHandle(handle);
    }
    if ok == 0 || len == 0 {
        return None;
    }
    let full = String::from_utf16_lossy(&buf[..len as usize]);
    let file_name = std::path::Path::new(&full)
        .file_stem()
        .and_then(|s| s.to_str())?
        .trim();
    if file_name.is_empty() {
        None
    } else {
        Some(file_name.to_string())
    }
}

fn score_window_match(
    hint: &WindowHint,
    pid: Dword,
    proc_name: Option<&str>,
    title: &str,
) -> i32 {
    let mut score = 0i32;
    let mut matched_anchor = false;

    if let Some(target_pid) = hint.host_pid {
        if pid == target_pid {
            score += 100;
            matched_anchor = true;
        }
    }

    if let Some(name) = proc_name {
        if hint
            .process_names
            .iter()
            .any(|p| p.eq_ignore_ascii_case(name))
        {
            score += 50;
            matched_anchor = true;
        }
    }

    let has_anchor_criteria = hint.host_pid.is_some() || !hint.process_names.is_empty();
    let title_lower = title.to_ascii_lowercase();
    let mut title_hits = 0i32;
    for kw in &hint.title_keywords {
        let k = kw.trim().to_ascii_lowercase();
        if !k.is_empty() && title_lower.contains(&k) {
            title_hits += 1;
        }
    }

    if matched_anchor {
        score += title_hits * 20;
        score
    } else if !has_anchor_criteria && title_hits > 0 {
        title_hits * 20
    } else {
        0
    }
}

unsafe extern "system" fn enum_windows_cb(hwnd: Handle, l_param: Lparam) -> Bool {
    let ctx = &mut *(l_param as *mut EnumSearchCtx<'_>);
    if IsWindowVisible(hwnd) == 0 {
        return 1;
    }

    let mut pid: Dword = 0;
    GetWindowThreadProcessId(hwnd, &mut pid);
    if pid == 0 || pid == ctx.self_pid {
        return 1;
    }

    let mut title_buf = [0u16; 512];
    let title_len = GetWindowTextW(hwnd, title_buf.as_mut_ptr(), title_buf.len() as i32);
    if title_len <= 0 {
        return 1;
    }
    let title = String::from_utf16_lossy(&title_buf[..title_len as usize]);
    let proc_name = query_process_basename(pid);
    let score = score_window_match(ctx.hint, pid, proc_name.as_deref(), &title);

    if score > 0 {
        let replace = match ctx.best {
            Some(ref current) => score > current.score,
            None => true,
        };
        if replace {
            ctx.best = Some(WindowCandidate { hwnd, score });
        }
    }
    1
}

/// Brings the best-matching host window for an agent to the foreground.
/// Returns `Ok(true)` if a matching window was found and focused, `Ok(false)` if none matched.
pub fn focus_agent_window(hint: &WindowHint) -> Result<bool, String> {
    if hint.is_empty() {
        return Ok(false);
    }

    let mut ctx = EnumSearchCtx {
        hint,
        self_pid: std::process::id(),
        best: None,
    };

    unsafe {
        EnumWindows(enum_windows_cb, (&mut ctx as *mut EnumSearchCtx<'_>) as Lparam);
    }

    let Some(target) = ctx.best else {
        return Ok(false);
    };

    unsafe {
        if IsIconic(target.hwnd) != 0 {
            ShowWindow(target.hwnd, SW_RESTORE);
        }

        if SetForegroundWindow(target.hwnd) != 0 {
            return Ok(true);
        }

        // Safely attach to the current foreground thread to satisfy Windows'
        // foreground-lock rules, then immediately detach.
        let fg_hwnd = GetForegroundWindow();
        let cur_tid = GetCurrentThreadId();
        let fg_tid = if !fg_hwnd.is_null() {
            GetWindowThreadProcessId(fg_hwnd, ptr::null_mut())
        } else {
            0
        };

        let attached = fg_tid != 0 && fg_tid != cur_tid && AttachThreadInput(cur_tid, fg_tid, 1) != 0;
        let brought = BringWindowToTop(target.hwnd) != 0;
        let focused = SetForegroundWindow(target.hwnd) != 0;
        if attached {
            AttachThreadInput(cur_tid, fg_tid, 0);
        }
        Ok(focused || brought)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scores_process_and_workspace_title_matches() {
        let hint = WindowHint {
            process_names: vec!["Antigravity".to_string()],
            title_keywords: vec!["glowy".to_string(), "Antigravity".to_string()],
            host_pid: None,
        };

        let score_exact = score_window_match(
            &hint,
            100,
            Some("Antigravity"),
            "glowy - Antigravity",
        );
        let score_other_workspace = score_window_match(
            &hint,
            101,
            Some("Antigravity"),
            "other-repo - Antigravity",
        );
        let score_wrong_proc = score_window_match(
            &hint,
            102,
            Some("chrome"),
            "glowy - Antigravity",
        );

        assert!(score_exact > score_other_workspace);
        assert!(score_other_workspace > 0);
        assert_eq!(score_wrong_proc, 0);
    }
}
