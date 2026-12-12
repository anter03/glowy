//! Windows 11 platform integration: multi-monitor work areas and request-only
//! global hotkeys (`Alt+Y`, `Alt+N`, `Alt+S`) via Win32 `RegisterHotKey`.

use super::{HotkeyAction, MonitorRect};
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
}

#[link(name = "kernel32")]
extern "system" {
    fn GetCurrentThreadId() -> Dword;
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
