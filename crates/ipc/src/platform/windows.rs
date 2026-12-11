//! Windows Named Pipe IPC with per-user SID naming and restricted DACL.

use crate::{read_json_line, write_json_line, IpcError};
use glowy_protocol::{ApprovalDecision, ApprovalRequest};
use std::ffi::c_void;
use std::fs::{File, OpenOptions};
use std::os::windows::io::FromRawHandle;
use std::ptr;
use std::sync::Arc;

type Handle = *mut c_void;
type Bool = i32;
type Dword = u32;

const INVALID_HANDLE_VALUE: Handle = -1isize as Handle;
const TOKEN_QUERY: Dword = 0x0008;
const TOKEN_USER_CLASS: Dword = 1;
const TOKEN_RESTRICTED_SIDS_CLASS: Dword = 11;
const TOKEN_APP_CONTAINER_SID_CLASS: Dword = 31;
const SDDL_REVISION_1: Dword = 1;

const PIPE_ACCESS_DUPLEX: Dword = 0x0000_0003;
const PIPE_TYPE_BYTE: Dword = 0x0000_0000;
const PIPE_READMODE_BYTE: Dword = 0x0000_0000;
const PIPE_WAIT: Dword = 0x0000_0000;
const PIPE_REJECT_REMOTE_CLIENTS: Dword = 0x0000_0008;
const PIPE_UNLIMITED_INSTANCES: Dword = 255;

const ERROR_FILE_NOT_FOUND: i32 = 2;
const ERROR_PIPE_BUSY: i32 = 231;
const ERROR_PIPE_CONNECTED: Dword = 535;

#[repr(C)]
struct SecurityAttributes {
    n_length: Dword,
    lp_security_descriptor: *mut c_void,
    b_inherit_handle: Bool,
}

#[repr(C)]
struct SidAndAttributes {
    sid: *mut c_void,
    attributes: Dword,
}

#[repr(C)]
struct TokenUser {
    user: SidAndAttributes,
}

#[repr(C)]
struct TokenAppContainerInformation {
    token_app_container: *mut c_void,
}

#[repr(C)]
struct TokenGroupsHeader {
    group_count: Dword,
    groups: [SidAndAttributes; 1],
}

#[link(name = "kernel32")]
extern "system" {
    fn GetCurrentProcess() -> Handle;
    fn CloseHandle(h_object: Handle) -> Bool;
    fn LocalFree(h_mem: *mut c_void) -> *mut c_void;
    fn GetLastError() -> Dword;
    fn CreateNamedPipeW(
        lp_name: *const u16,
        dw_open_mode: Dword,
        dw_pipe_mode: Dword,
        n_max_instances: Dword,
        n_out_buffer_size: Dword,
        n_in_buffer_size: Dword,
        n_default_time_out: Dword,
        lp_security_attributes: *mut SecurityAttributes,
    ) -> Handle;
    fn ConnectNamedPipe(h_named_pipe: Handle, lp_overlapped: *mut c_void) -> Bool;
    fn DisconnectNamedPipe(h_named_pipe: Handle) -> Bool;
    fn WaitNamedPipeW(lp_named_pipe_name: *const u16, n_time_out: Dword) -> Bool;
}

#[link(name = "advapi32")]
extern "system" {
    fn OpenProcessToken(
        process_handle: Handle,
        desired_access: Dword,
        token_handle: *mut Handle,
    ) -> Bool;
    fn GetTokenInformation(
        token_handle: Handle,
        token_information_class: Dword,
        token_information: *mut c_void,
        token_information_length: Dword,
        return_length: *mut Dword,
    ) -> Bool;
    fn ConvertSidToStringSidW(sid: *mut c_void, string_sid: *mut *mut u16) -> Bool;
    fn ConvertStringSecurityDescriptorToSecurityDescriptorW(
        string_security_descriptor: *const u16,
        string_sd_revision: Dword,
        security_descriptor: *mut *mut c_void,
        security_descriptor_size: *mut Dword,
    ) -> Bool;
}

fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Resolves the current Windows user SID string (e.g. `S-1-5-21-...`) and any
/// restricted SIDs present on the current process token.
fn current_token_sids() -> Result<(String, Vec<String>), IpcError> {
    let mut token: Handle = ptr::null_mut();
    // SAFETY: Standard Win32 OpenProcessToken query on current process.
    let ok = unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) };
    if ok == 0 || token.is_null() {
        return Err(IpcError::Platform(format!(
            "OpenProcessToken failed with error {}",
            unsafe { GetLastError() }
        )));
    }

    let user = query_token_sid(token);
    let mut extra = query_restricted_sids(token);
    if let Some(app_sid) = query_appcontainer_sid(token) {
        extra.push(app_sid);
    }
    unsafe {
        CloseHandle(token);
    }
    Ok((user?, extra))
}

fn query_appcontainer_sid(token: Handle) -> Option<String> {
    let mut needed: Dword = 0;
    unsafe {
        GetTokenInformation(
            token,
            TOKEN_APP_CONTAINER_SID_CLASS,
            ptr::null_mut(),
            0,
            &mut needed,
        );
    }
    if needed == 0 {
        return None;
    }

    let mut buffer = vec![0u8; needed as usize];
    let ok = unsafe {
        GetTokenInformation(
            token,
            TOKEN_APP_CONTAINER_SID_CLASS,
            buffer.as_mut_ptr() as *mut c_void,
            needed,
            &mut needed,
        )
    };
    if ok == 0 {
        return None;
    }

    let info = unsafe { &*(buffer.as_ptr() as *const TokenAppContainerInformation) };
    if info.token_app_container.is_null() {
        return None;
    }
    sid_to_string(info.token_app_container).ok()
}

/// Resolves the current Windows user SID string (e.g. `S-1-5-21-...`).
pub fn current_user_sid() -> Result<String, IpcError> {
    current_token_sids().map(|(user, _)| user)
}

fn sid_to_string(sid: *mut c_void) -> Result<String, IpcError> {
    let mut sid_ptr: *mut u16 = ptr::null_mut();
    let ok = unsafe { ConvertSidToStringSidW(sid, &mut sid_ptr) };
    if ok == 0 || sid_ptr.is_null() {
        return Err(IpcError::Platform(format!(
            "ConvertSidToStringSidW failed with error {}",
            unsafe { GetLastError() }
        )));
    }

    let sid_string = unsafe {
        let mut len = 0usize;
        while *sid_ptr.add(len) != 0 {
            len += 1;
        }
        let slice = std::slice::from_raw_parts(sid_ptr, len);
        let s = String::from_utf16_lossy(slice);
        LocalFree(sid_ptr as *mut c_void);
        s
    };

    Ok(sid_string)
}

fn query_restricted_sids(token: Handle) -> Vec<String> {
    let mut needed: Dword = 0;
    unsafe {
        GetTokenInformation(
            token,
            TOKEN_RESTRICTED_SIDS_CLASS,
            ptr::null_mut(),
            0,
            &mut needed,
        );
    }
    if needed == 0 {
        return Vec::new();
    }

    let mut buffer = vec![0u8; needed as usize];
    let ok = unsafe {
        GetTokenInformation(
            token,
            TOKEN_RESTRICTED_SIDS_CLASS,
            buffer.as_mut_ptr() as *mut c_void,
            needed,
            &mut needed,
        )
    };
    if ok == 0 {
        return Vec::new();
    }

    let header = unsafe { &*(buffer.as_ptr() as *const TokenGroupsHeader) };
    let count = header.group_count as usize;
    let groups_ptr = &header.groups[0] as *const SidAndAttributes;
    let mut sids = Vec::with_capacity(count);
    for i in 0..count {
        let entry = unsafe { &*groups_ptr.add(i) };
        if !entry.sid.is_null() {
            if let Ok(s) = sid_to_string(entry.sid) {
                sids.push(s);
            }
        }
    }
    sids
}

fn query_token_sid(token: Handle) -> Result<String, IpcError> {
    let mut needed: Dword = 0;
    unsafe {
        GetTokenInformation(
            token,
            TOKEN_USER_CLASS,
            ptr::null_mut(),
            0,
            &mut needed,
        );
    }
    if needed == 0 {
        return Err(IpcError::Platform(format!(
            "GetTokenInformation size query failed with error {}",
            unsafe { GetLastError() }
        )));
    }

    let mut buffer = vec![0u8; needed as usize];
    let ok = unsafe {
        GetTokenInformation(
            token,
            TOKEN_USER_CLASS,
            buffer.as_mut_ptr() as *mut c_void,
            needed,
            &mut needed,
        )
    };
    if ok == 0 {
        return Err(IpcError::Platform(format!(
            "GetTokenInformation failed with error {}",
            unsafe { GetLastError() }
        )));
    }

    let token_user = unsafe { &*(buffer.as_ptr() as *const TokenUser) };
    sid_to_string(token_user.user.sid)
}

pub fn default_endpoint() -> Result<String, IpcError> {
    let sid = current_user_sid()?;
    Ok(format!(r"\\.\pipe\glowy-{sid}"))
}

pub fn send_request(
    endpoint: &str,
    request: &ApprovalRequest,
) -> Result<ApprovalDecision, IpcError> {
    let mut pipe = open_client_pipe(endpoint)?;
    write_json_line(&mut pipe, request)?;
    read_json_line(&mut pipe)
}

fn open_client_pipe(endpoint: &str) -> Result<File, IpcError> {
    let wide = to_wide_null(endpoint);
    for attempt in 0..5 {
        match OpenOptions::new().read(true).write(true).open(endpoint) {
            Ok(file) => return Ok(file),
            Err(err) => match err.raw_os_error() {
                Some(ERROR_FILE_NOT_FOUND) => {
                    return Err(IpcError::ServerUnavailable(
                        "Glowy desktop app is not running".to_string(),
                    ));
                }
                Some(ERROR_PIPE_BUSY) if attempt < 4 => {
                    unsafe {
                        WaitNamedPipeW(wide.as_ptr(), 1500);
                    }
                    continue;
                }
                _ => return Err(IpcError::Io(err.to_string())),
            },
        }
    }

    Err(IpcError::ServerUnavailable(
        "Glowy pipe remained busy after retries".to_string(),
    ))
}

pub fn serve_forever<F>(endpoint: &str, handler: F) -> Result<(), IpcError>
where
    F: Fn(ApprovalRequest) -> ApprovalDecision + Send + Sync + 'static,
{
    let (sid, restricted_sids) = current_token_sids()?;
    // Grant Generic All exclusively to the current user SID (plus any restricted
    // SIDs on the current process token, if running under a restricted token).
    let mut sddl = format!("D:P(A;;GA;;;{sid})");
    for rsid in restricted_sids {
        sddl.push_str(&format!("(A;;GA;;;{rsid})"));
    }
    let wide_endpoint = to_wide_null(endpoint);
    let wide_sddl = to_wide_null(&sddl);
    let handler = Arc::new(handler);

    loop {
        let handle = create_pipe_instance(&wide_endpoint, &wide_sddl)?;

        let connected = unsafe { ConnectNamedPipe(handle, ptr::null_mut()) };
        if connected == 0 {
            let err = unsafe { GetLastError() };
            if err != ERROR_PIPE_CONNECTED {
                unsafe {
                    CloseHandle(handle);
                }
                continue;
            }
        }

        let handler_clone = Arc::clone(&handler);
        let raw_addr = handle as usize;
        std::thread::spawn(move || {
            let raw_handle = raw_addr as Handle;
            // SAFETY: `raw_handle` is a valid connected named pipe handle owned by this thread.
            let mut pipe_file = unsafe { File::from_raw_handle(raw_handle as *mut _) };

            if let Ok(req) = read_json_line::<_, ApprovalRequest>(&pipe_file) {
                let decision = handler_clone(req);
                let _ = write_json_line(&mut pipe_file, &decision);
            }

            // Flush & disconnect cleanly before dropping the File handle.
            unsafe {
                DisconnectNamedPipe(raw_handle);
            }
            drop(pipe_file);
        });
    }
}

fn create_pipe_instance(wide_endpoint: &[u16], wide_sddl: &[u16]) -> Result<Handle, IpcError> {
    let mut sd: *mut c_void = ptr::null_mut();
    let ok = unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            wide_sddl.as_ptr(),
            SDDL_REVISION_1,
            &mut sd,
            ptr::null_mut(),
        )
    };
    if ok == 0 || sd.is_null() {
        return Err(IpcError::Platform(format!(
            "ConvertStringSecurityDescriptorToSecurityDescriptorW failed with error {}",
            unsafe { GetLastError() }
        )));
    }

    let mut sa = SecurityAttributes {
        n_length: std::mem::size_of::<SecurityAttributes>() as Dword,
        lp_security_descriptor: sd,
        b_inherit_handle: 0,
    };

    let handle = unsafe {
        CreateNamedPipeW(
            wide_endpoint.as_ptr(),
            PIPE_ACCESS_DUPLEX,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            PIPE_UNLIMITED_INSTANCES,
            64 * 1024,
            64 * 1024,
            0,
            &mut sa,
        )
    };

    unsafe {
        LocalFree(sd);
    }

    if handle == INVALID_HANDLE_VALUE || handle.is_null() {
        return Err(IpcError::Platform(format!(
            "CreateNamedPipeW failed with error {}",
            unsafe { GetLastError() }
        )));
    }

    Ok(handle)
}
