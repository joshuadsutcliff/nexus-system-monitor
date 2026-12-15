use std::sync::Arc;

/// Validates a Windows SID string (`S-1-...`) so SDDL interpolation can never inject ACEs.
pub fn validate_windows_sid(sid: &str) -> Result<(), String> {
    let trimmed = sid.trim();
    if !trimmed.starts_with("S-1-") || trimmed.len() < 6 || trimmed.len() > 184 {
        return Err("Invalid Windows SID format".to_string());
    }
    if !trimmed[4..]
        .bytes()
        .all(|b| b.is_ascii_digit() || b == b'-')
        || trimmed.ends_with('-')
        || trimmed.contains("--")
    {
        return Err("Windows SID contains disallowed characters".to_string());
    }
    Ok(())
}

/// Builds a protected DACL SDDL string granting `GENERIC_ALL` exclusively to `sid`.
///
/// `D:P(A;;GA;;;S-1-5-21-...)` prevents inheritance and blocks all other local users.
pub fn build_current_user_pipe_sddl(sid: &str) -> Result<String, String> {
    validate_windows_sid(sid)?;
    Ok(format!("D:P(A;;GA;;;{})", sid.trim()))
}

/// Formats the per-user Windows Named Pipe path `\\.\pipe\NexusSystemMonitor.<sid>`.
pub fn format_windows_ipc_pipe_name(sid: &str) -> Result<String, String> {
    validate_windows_sid(sid)?;
    Ok(format!(r"\\.\pipe\NexusSystemMonitor.{}", sid.trim()))
}

/// Returns the current process token user SID string on Windows (`None` on non-Windows).
pub fn windows_current_user_sid_string() -> Option<String> {
    #[cfg(target_os = "windows")]
    {
        win32_pipe::current_user_sid_string()
    }
    #[cfg(not(target_os = "windows"))]
    {
        None
    }
}

/// Returns the canonical per-user Windows Named Pipe name (`\\.\pipe\NexusSystemMonitor.<sid>`).
pub fn default_windows_ipc_pipe_name() -> String {
    windows_current_user_sid_string()
        .and_then(|sid| format_windows_ipc_pipe_name(&sid).ok())
        .unwrap_or_else(|| r"\\.\pipe\NexusSystemMonitor".to_string())
}

/// RAII guard for a running Windows SDDL Named Pipe IPC server thread.
/// Dropping the guard signals shutdown and joins the server thread cleanly.
pub struct WindowsIpcServerGuard {
    #[cfg(target_os = "windows")]
    stop: Arc<win32_pipe::StopSignal>,
    #[cfg(target_os = "windows")]
    thread: Option<std::thread::JoinHandle<()>>,
}

#[cfg(target_os = "windows")]
impl Drop for WindowsIpcServerGuard {
    fn drop(&mut self) {
        self.stop.signal();
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

/// Attempts to send a single IPC command string to an existing Windows Named Pipe server.
///
/// Returns `Ok(true)` if delivered, `Ok(false)` if no server pipe currently exists, or `Err` on I/O failure.
pub fn try_send_windows_ipc_command(pipe_name: &str, cmd: &str) -> Result<bool, String> {
    #[cfg(target_os = "windows")]
    {
        win32_pipe::try_send_command(pipe_name, cmd)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (pipe_name, cmd);
        Ok(false)
    }
}

/// Spawns a background Windows Named Pipe server locked to the current user's SID via SDDL DACL
/// and `PIPE_REJECT_REMOTE_CLIENTS`.
pub fn spawn_windows_ipc_server(
    pipe_name: String,
    on_command: Arc<dyn Fn(String) + Send + Sync>,
) -> Result<WindowsIpcServerGuard, String> {
    #[cfg(target_os = "windows")]
    {
        win32_pipe::spawn_server(pipe_name, on_command)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (pipe_name, on_command);
        Err("Windows named pipe IPC is only supported on Windows".to_string())
    }
}

#[cfg(target_os = "windows")]
mod win32_pipe {
    use super::*;
    use std::ffi::c_void;
    use std::mem::size_of;
    use std::ptr;
    use std::sync::atomic::{AtomicBool, Ordering};
    use windows_sys::Win32::Foundation::{
        CloseHandle, ERROR_FILE_NOT_FOUND, ERROR_IO_PENDING, ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED,
        GENERIC_WRITE, GetLastError, HANDLE, HLOCAL, INVALID_HANDLE_VALUE, LocalFree,
        WAIT_OBJECT_0,
    };
    use windows_sys::Win32::Security::Authorization::{
        ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
        SDDL_REVISION_1,
    };
    use windows_sys::Win32::Security::{
        GetTokenInformation, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER,
        TokenUser,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FILE_FLAG_OVERLAPPED, FlushFileBuffers, OPEN_EXISTING, PIPE_ACCESS_DUPLEX,
        ReadFile, WriteFile,
    };
    use windows_sys::Win32::System::IO::{CancelIo, GetOverlappedResult, OVERLAPPED};
    use windows_sys::Win32::System::Pipes::{
        ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE,
        PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT, WaitNamedPipeW,
    };
    use windows_sys::Win32::System::Threading::{
        CreateEventW, GetCurrentProcess, OpenProcessToken, ResetEvent, SetEvent,
        WaitForMultipleObjects,
    };

    const INFINITE: u32 = 0xFFFF_FFFF;

    struct HandleGuard(HANDLE);
    impl Drop for HandleGuard {
        fn drop(&mut self) {
            if !self.0.is_null() && self.0 != INVALID_HANDLE_VALUE {
                // SAFETY: `self.0` is an open Win32 handle.
                unsafe {
                    let _ = CloseHandle(self.0);
                }
            }
        }
    }

    struct LocalMemGuard(*mut c_void);
    impl Drop for LocalMemGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: `self.0` was allocated by `ConvertSidToStringSidW` / `ConvertStringSecurityDescriptorToSecurityDescriptorW`.
                unsafe {
                    let _ = LocalFree(self.0 as HLOCAL);
                }
            }
        }
    }

    pub(super) struct StopSignal {
        flag: AtomicBool,
        event: HANDLE,
    }

    // SAFETY: `event` is a Win32 manual-reset Event handle safe to signal via `SetEvent` across threads.
    unsafe impl Send for StopSignal {}
    // SAFETY: `event` is safe to wait on / signal concurrently across threads.
    unsafe impl Sync for StopSignal {}

    impl Drop for StopSignal {
        fn drop(&mut self) {
            if !self.event.is_null() && self.event != INVALID_HANDLE_VALUE {
                // SAFETY: `self.event` was created by `CreateEventW`.
                unsafe {
                    let _ = CloseHandle(self.event);
                }
            }
        }
    }

    impl StopSignal {
        fn new() -> Result<Self, String> {
            // SAFETY: Creates unnamed manual-reset initially non-signaled Win32 event.
            let event = unsafe { CreateEventW(ptr::null(), 1, 0, ptr::null()) };
            if event.is_null() {
                return Err(format!("CreateEventW failed ({})", unsafe {
                    GetLastError()
                }));
            }
            Ok(Self {
                flag: AtomicBool::new(false),
                event,
            })
        }

        pub(super) fn signal(&self) {
            self.flag.store(true, Ordering::SeqCst);
            // SAFETY: `self.event` is a valid Event handle until `StopSignal` drops.
            unsafe {
                let _ = SetEvent(self.event);
            }
        }

        fn is_stopped(&self) -> bool {
            self.flag.load(Ordering::SeqCst)
        }
    }

    fn to_wide_z(s: &str) -> Vec<u16> {
        let mut v: Vec<u16> = s.encode_utf16().collect();
        v.push(0);
        v
    }

    fn pwstr_to_string(ptr: *const u16) -> String {
        if ptr.is_null() {
            return String::new();
        }
        let mut len = 0usize;
        // SAFETY: `ptr` is NUL-terminated UTF-16 allocated by Win32.
        unsafe {
            while *ptr.add(len) != 0 && len < 512 {
                len += 1;
            }
            String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len))
        }
    }

    pub(super) fn current_user_sid_string() -> Option<String> {
        let mut token: HANDLE = ptr::null_mut();
        // SAFETY: Queries current process token with `TOKEN_QUERY`.
        if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &raw mut token) } == 0
            || token.is_null()
        {
            return None;
        }
        let _tok_guard = HandleGuard(token);

        let mut needed = 0u32;
        // SAFETY: First call fetches required `TOKEN_USER` buffer size.
        unsafe {
            let _ = GetTokenInformation(token, TokenUser, ptr::null_mut(), 0, &raw mut needed);
        }
        if needed < size_of::<TOKEN_USER>() as u32 || needed > 4096 {
            return None;
        }
        let mut buf = vec![0u8; needed as usize];
        // SAFETY: `buf` is sized to `needed` bytes.
        if unsafe {
            GetTokenInformation(
                token,
                TokenUser,
                buf.as_mut_ptr().cast::<c_void>(),
                needed,
                &raw mut needed,
            )
        } == 0
        {
            return None;
        }
        // SAFETY: `buf` holds a valid `TOKEN_USER` struct followed by the SID bytes.
        let token_user = unsafe { ptr::read_unaligned(buf.as_ptr().cast::<TOKEN_USER>()) };
        let mut sid_w: *mut u16 = ptr::null_mut();
        // SAFETY: `token_user.User.Sid` points inside `buf`.
        if unsafe { ConvertSidToStringSidW(token_user.User.Sid, &raw mut sid_w) } == 0
            || sid_w.is_null()
        {
            return None;
        }
        let _mem_guard = LocalMemGuard(sid_w.cast::<c_void>());
        let sid = pwstr_to_string(sid_w);
        validate_windows_sid(&sid).ok()?;
        Some(sid)
    }

    fn create_locked_pipe_instance(
        pipe_w: &[u16],
        sddl_w: Option<&[u16]>,
    ) -> Result<HANDLE, String> {
        let mut sd: PSECURITY_DESCRIPTOR = ptr::null_mut();
        let _sd_guard;
        let mut sa = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: ptr::null_mut(),
            bInheritHandle: 0,
        };
        let sa_ptr = if let Some(sddl) = sddl_w {
            // SAFETY: Converts SDDL string into self-relative security descriptor.
            if unsafe {
                ConvertStringSecurityDescriptorToSecurityDescriptorW(
                    sddl.as_ptr(),
                    SDDL_REVISION_1,
                    &raw mut sd,
                    ptr::null_mut(),
                )
            } == 0
                || sd.is_null()
            {
                return Err(format!(
                    "ConvertStringSecurityDescriptorToSecurityDescriptorW failed ({})",
                    unsafe { GetLastError() }
                ));
            }
            _sd_guard = LocalMemGuard(sd);
            sa.lpSecurityDescriptor = sd;
            &raw const sa
        } else {
            ptr::null()
        };

        // SAFETY: Creates overlapped named pipe with `PIPE_REJECT_REMOTE_CLIENTS` and current-user DACL.
        let pipe = unsafe {
            CreateNamedPipeW(
                pipe_w.as_ptr(),
                PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                8,
                4096,
                4096,
                0,
                sa_ptr,
            )
        };
        if pipe == INVALID_HANDLE_VALUE || pipe.is_null() {
            return Err(format!("CreateNamedPipeW failed ({})", unsafe {
                GetLastError()
            }));
        }
        Ok(pipe)
    }

    pub(super) fn try_send_command(pipe_name: &str, cmd: &str) -> Result<bool, String> {
        let pipe_w = to_wide_z(pipe_name);
        let open = || unsafe {
            CreateFileW(
                pipe_w.as_ptr(),
                GENERIC_WRITE,
                0,
                ptr::null(),
                OPEN_EXISTING,
                0,
                ptr::null_mut(),
            )
        };
        let mut h = open();
        if h == INVALID_HANDLE_VALUE {
            let err = unsafe { GetLastError() };
            if err == ERROR_FILE_NOT_FOUND {
                return Ok(false);
            }
            if err == ERROR_PIPE_BUSY {
                // SAFETY: Waits briefly for an existing pipe instance to become available.
                if unsafe { WaitNamedPipeW(pipe_w.as_ptr(), 500) } == 0 {
                    return Ok(false);
                }
                h = open();
            }
        }
        if h == INVALID_HANDLE_VALUE || h.is_null() {
            let err = unsafe { GetLastError() };
            if err == ERROR_FILE_NOT_FOUND {
                return Ok(false);
            }
            return Err(format!("Open named pipe failed ({err})"));
        }
        let _guard = HandleGuard(h);

        let mut payload = Vec::with_capacity(cmd.len() + 1);
        payload.extend_from_slice(cmd.as_bytes());
        if !payload.ends_with(b"\n") {
            payload.push(b'\n');
        }
        let mut written = 0u32;
        // SAFETY: `payload` is valid for `payload.len()` bytes.
        let ok = unsafe {
            WriteFile(
                h,
                payload.as_ptr(),
                payload.len() as u32,
                &raw mut written,
                ptr::null_mut(),
            )
        };
        if ok == 0 {
            return Err(format!("WriteFile to named pipe failed ({})", unsafe {
                GetLastError()
            }));
        }
        // SAFETY: Flushes client write buffer before closing handle.
        unsafe {
            let _ = FlushFileBuffers(h);
        }
        Ok(true)
    }

    fn read_client_commands(
        pipe: HANDLE,
        io_event: HANDLE,
        stop: &StopSignal,
        on_command: &dyn Fn(String),
    ) {
        let mut acc = Vec::new();
        let mut buf = [0u8; 4096];
        while acc.len() < 65_536 && !stop.is_stopped() {
            // SAFETY: Reset manual-reset event before issuing overlapped `ReadFile`.
            unsafe {
                let _ = ResetEvent(io_event);
            }
            let mut ov = OVERLAPPED {
                hEvent: io_event,
                ..Default::default()
            };
            let mut n_read = 0u32;
            // SAFETY: Overlapped `ReadFile` on connected named pipe `pipe`.
            let ok = unsafe {
                ReadFile(
                    pipe,
                    buf.as_mut_ptr(),
                    buf.len() as u32,
                    &raw mut n_read,
                    &raw mut ov,
                )
            };
            if ok == 0 {
                let err = unsafe { GetLastError() };
                if err == ERROR_IO_PENDING {
                    let handles = [io_event, stop.event];
                    // SAFETY: Waits for read completion or stop signal (max 2 seconds).
                    let w = unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, 2000) };
                    if w != WAIT_OBJECT_0 {
                        // SAFETY: Cancel pending I/O and wait synchronously for kernel
                        // completion before stack `ov` and `buf` go out of scope.
                        unsafe {
                            let _ = CancelIo(pipe);
                            let _ = GetOverlappedResult(pipe, &raw const ov, &raw mut n_read, 1);
                        }
                        break;
                    }
                    // SAFETY: `ov` completed on `pipe`.
                    if unsafe { GetOverlappedResult(pipe, &raw const ov, &raw mut n_read, 1) } == 0
                    {
                        break;
                    }
                } else {
                    break;
                }
            }
            if n_read == 0 {
                break;
            }
            acc.extend_from_slice(&buf[..n_read as usize]);
            if acc.contains(&b'\n') {
                break;
            }
        }
        for raw_line in String::from_utf8_lossy(&acc).lines() {
            let trimmed = raw_line.trim();
            if !trimmed.is_empty() {
                on_command(trimmed.to_string());
            }
        }
    }

    pub(super) fn spawn_server(
        pipe_name: String,
        on_command: Arc<dyn Fn(String) + Send + Sync>,
    ) -> Result<WindowsIpcServerGuard, String> {
        let sid = current_user_sid_string();
        let sddl_w = sid
            .as_deref()
            .and_then(|s| build_current_user_pipe_sddl(s).ok())
            .map(|s| to_wide_z(&s));
        let pipe_w = to_wide_z(&pipe_name);
        let stop = Arc::new(StopSignal::new()?);

        // Create initial pipe instance synchronously so callers know the pipe exists immediately.
        let initial_pipe = create_locked_pipe_instance(&pipe_w, sddl_w.as_deref())?;
        struct PipeSend(HANDLE);
        // SAFETY: Ownership of `initial_pipe` moves exclusively to the server thread.
        unsafe impl Send for PipeSend {}
        let mut next_pipe = Some(PipeSend(initial_pipe));

        let stop_bg = Arc::clone(&stop);
        let thread = std::thread::Builder::new()
            .name("nexus-win-ipc-pipe".to_string())
            .spawn(move || {
                // SAFETY: Manual-reset event required by Win32 OVERLAPPED I/O.
                let io_event = unsafe { CreateEventW(ptr::null(), 1, 0, ptr::null()) };
                if io_event.is_null() {
                    if let Some(PipeSend(p)) = next_pipe.take() {
                        unsafe {
                            let _ = CloseHandle(p);
                        }
                    }
                    return;
                }
                let _io_ev_guard = HandleGuard(io_event);

                while !stop_bg.is_stopped() {
                    let pipe = match next_pipe.take() {
                        Some(PipeSend(p)) => p,
                        None => match create_locked_pipe_instance(&pipe_w, sddl_w.as_deref()) {
                            Ok(p) => p,
                            Err(_) => break,
                        },
                    };
                    let _pipe_guard = HandleGuard(pipe);

                    let connected = {
                        // SAFETY: Reset manual-reset event before overlapped `ConnectNamedPipe`.
                        unsafe {
                            let _ = ResetEvent(io_event);
                        }
                        let mut ov = OVERLAPPED {
                            hEvent: io_event,
                            ..Default::default()
                        };
                        // SAFETY: Overlapped `ConnectNamedPipe` awaits a client on `pipe`.
                        let conn_ok = unsafe { ConnectNamedPipe(pipe, &raw mut ov) };
                        if conn_ok != 0 {
                            true
                        } else {
                            let err = unsafe { GetLastError() };
                            if err == ERROR_PIPE_CONNECTED {
                                true
                            } else if err == ERROR_IO_PENDING {
                                let handles = [io_event, stop_bg.event];
                                // SAFETY: Waits for either a client connection or `stop_bg` signal.
                                let w = unsafe {
                                    WaitForMultipleObjects(2, handles.as_ptr(), 0, INFINITE)
                                };
                                let mut dummy = 0u32;
                                if w == WAIT_OBJECT_0 {
                                    unsafe {
                                        GetOverlappedResult(pipe, &raw const ov, &raw mut dummy, 1)
                                            != 0
                                    }
                                } else {
                                    // SAFETY: Cancel pending connect and wait synchronously for
                                    // kernel completion before stack `ov` drops.
                                    unsafe {
                                        let _ = CancelIo(pipe);
                                        let _ = GetOverlappedResult(
                                            pipe,
                                            &raw const ov,
                                            &raw mut dummy,
                                            1,
                                        );
                                    }
                                    false
                                }
                            } else {
                                false
                            }
                        }
                    };

                    if connected && !stop_bg.is_stopped() {
                        read_client_commands(pipe, io_event, &stop_bg, &*on_command);
                        // SAFETY: Disconnects client before closing pipe handle.
                        unsafe {
                            let _ = DisconnectNamedPipe(pipe);
                        }
                    }
                }
            })
            .map_err(|e| format!("Failed to spawn Windows IPC pipe thread: {e}"))?;

        Ok(WindowsIpcServerGuard {
            stop,
            thread: Some(thread),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sddl_builder_validates_sid_and_builds_protected_dacl() {
        let sid = "S-1-5-21-3623811015-3361044348-30300820-1001";
        let sddl = build_current_user_pipe_sddl(sid).expect("valid SID");
        assert_eq!(
            sddl,
            "D:P(A;;GA;;;S-1-5-21-3623811015-3361044348-30300820-1001)"
        );

        let pipe = format_windows_ipc_pipe_name(sid).expect("valid pipe name");
        assert_eq!(
            pipe,
            r"\\.\pipe\NexusSystemMonitor.S-1-5-21-3623811015-3361044348-30300820-1001"
        );

        // Reject malformed or injected SIDs
        assert!(build_current_user_pipe_sddl("").is_err());
        assert!(build_current_user_pipe_sddl("WD").is_err());
        assert!(build_current_user_pipe_sddl("S-1-5-21)(A;;GA;;;WD").is_err());
        assert!(build_current_user_pipe_sddl("S-1-5-").is_err());
        assert!(build_current_user_pipe_sddl("S-1-5--1000").is_err());
    }
}
