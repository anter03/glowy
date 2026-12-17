//! Resolves the window that hosts the calling agent (Windows only).
//!
//! Agents like Claude Code run inside arbitrary hosts (Windows Terminal,
//! VS Code, the Claude desktop app, ...). The hook walks its own process
//! ancestry and returns the nearest ancestor that owns a visible, titled
//! top-level window, so Glowy can focus that exact window later.
//!
//! Everything here is best-effort and read-only: any failure yields `None`.

use std::collections::{HashMap, HashSet};
use std::ffi::c_void;

type Handle = *mut c_void;
type WndEnumProc = unsafe extern "system" fn(Handle, isize) -> i32;

const TH32CS_SNAPPROCESS: u32 = 0x0000_0002;
const MAX_PATH: usize = 260;
const MAX_ANCESTOR_DEPTH: usize = 16;

/// Mirror of Win32 `PROCESSENTRY32W`; only the PID fields are read.
#[repr(C)]
#[allow(dead_code)]
struct ProcessEntry32W {
    dw_size: u32,
    cnt_usage: u32,
    th32_process_id: u32,
    th32_default_heap_id: usize,
    th32_module_id: u32,
    cnt_threads: u32,
    th32_parent_process_id: u32,
    pc_pri_class_base: i32,
    dw_flags: u32,
    sz_exe_file: [u16; MAX_PATH],
}

#[link(name = "kernel32")]
extern "system" {
    fn CreateToolhelp32Snapshot(dw_flags: u32, th32_process_id: u32) -> Handle;
    fn Process32FirstW(h_snapshot: Handle, lppe: *mut ProcessEntry32W) -> i32;
    fn Process32NextW(h_snapshot: Handle, lppe: *mut ProcessEntry32W) -> i32;
    fn CloseHandle(h_object: Handle) -> i32;
}

#[link(name = "user32")]
extern "system" {
    fn EnumWindows(lp_enum_func: WndEnumProc, l_param: isize) -> i32;
    fn IsWindowVisible(h_wnd: Handle) -> i32;
    fn GetWindowTextW(h_wnd: Handle, lp_string: *mut u16, n_max_count: i32) -> i32;
    fn GetWindowThreadProcessId(h_wnd: Handle, lpdw_process_id: *mut u32) -> u32;
}

/// Returns the PID of the nearest ancestor process owning a visible, titled
/// top-level window, or `None` if none is found.
pub fn find_host_window_pid() -> Option<u32> {
    let parents = process_parent_map()?;
    let owners = window_owner_pids();
    nearest_ancestor_in(std::process::id(), &parents, &owners)
}

/// Walks `start`'s ancestry (bounded, cycle-safe) and returns the first
/// ancestor contained in `owners`.
pub(crate) fn nearest_ancestor_in(
    start: u32,
    parents: &HashMap<u32, u32>,
    owners: &HashSet<u32>,
) -> Option<u32> {
    let mut seen = HashSet::new();
    let mut current = start;
    for _ in 0..MAX_ANCESTOR_DEPTH {
        let parent = *parents.get(&current)?;
        if parent == 0 || parent == current || !seen.insert(parent) {
            return None;
        }
        if owners.contains(&parent) {
            return Some(parent);
        }
        current = parent;
    }
    None
}

fn process_parent_map() -> Option<HashMap<u32, u32>> {
    // SAFETY: Toolhelp snapshot APIs are read-only; the entry struct matches
    // PROCESSENTRY32W and `dw_size` is set before the first call; the handle
    // is closed on every path after a successful snapshot.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot.is_null() || snapshot as isize == -1 {
            return None;
        }
        let mut entry: ProcessEntry32W = std::mem::zeroed();
        entry.dw_size = std::mem::size_of::<ProcessEntry32W>() as u32;

        let mut map = HashMap::new();
        if Process32FirstW(snapshot, &mut entry) != 0 {
            loop {
                map.insert(entry.th32_process_id, entry.th32_parent_process_id);
                if Process32NextW(snapshot, &mut entry) == 0 {
                    break;
                }
            }
        }
        CloseHandle(snapshot);
        if map.is_empty() {
            None
        } else {
            Some(map)
        }
    }
}

unsafe extern "system" fn collect_owner_cb(hwnd: Handle, l_param: isize) -> i32 {
    let owners = &mut *(l_param as *mut HashSet<u32>);
    if IsWindowVisible(hwnd) == 0 {
        return 1;
    }
    // GetWindowTextW does not send messages to windows of other processes,
    // so a hung window can never block the hook here.
    let mut buf = [0u16; 2];
    if GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32) <= 0 {
        return 1;
    }
    let mut pid = 0u32;
    GetWindowThreadProcessId(hwnd, &mut pid);
    if pid != 0 {
        owners.insert(pid);
    }
    1
}

fn window_owner_pids() -> HashSet<u32> {
    let mut owners: HashSet<u32> = HashSet::new();
    // SAFETY: the callback only runs synchronously inside EnumWindows while
    // `owners` is alive and exclusively borrowed through `l_param`.
    unsafe {
        EnumWindows(collect_owner_cb, (&mut owners as *mut HashSet<u32>) as isize);
    }
    owners
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_nearest_windowed_ancestor() {
        // hook(10) -> claude(20) -> shell(30) -> terminal(40) -> explorer(50)
        let parents = HashMap::from([(10, 20), (20, 30), (30, 40), (40, 50), (50, 0)]);
        let owners = HashSet::from([40, 50]);
        assert_eq!(nearest_ancestor_in(10, &parents, &owners), Some(40));
    }

    #[test]
    fn stops_on_missing_parent_cycles_and_depth() {
        let owners = HashSet::from([999]);
        let parents = HashMap::from([(10, 20)]);
        assert_eq!(nearest_ancestor_in(10, &parents, &owners), None);

        let cyclic = HashMap::from([(10, 20), (20, 10)]);
        assert_eq!(nearest_ancestor_in(10, &cyclic, &owners), None);

        let self_parent = HashMap::from([(10, 10)]);
        assert_eq!(nearest_ancestor_in(10, &self_parent, &owners), None);

        let chain: HashMap<u32, u32> = (1..100).map(|i| (i, i + 1)).collect();
        assert_eq!(nearest_ancestor_in(1, &chain, &HashSet::from([90])), None);
    }

    #[test]
    fn live_lookup_never_panics() {
        // Under `cargo test` there may or may not be a windowed ancestor.
        let _ = find_host_window_pid();
    }
}
