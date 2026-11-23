//! Platform hand-off: the running app exits, a helper waits for it, swaps in
//! the verified update, and relaunches.

use std::path::{Path, PathBuf};

use crate::UpdateError;
use crate::install::InstallKind;

/// What the hand-off must do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HandOffPlan {
    /// Process to wait for (the running app).
    pub wait_pid: u32,
    pub kind: InstallKind,
    /// Verified download (installer, archive or AppImage).
    pub payload: PathBuf,
    /// Install location to replace: bundle, AppImage file or portable folder.
    pub target: PathBuf,
    /// What to start after the swap.
    pub relaunch: PathBuf,
    /// Unique suffix for backup / staging names.
    pub stamp: u64,
}

impl HandOffPlan {
    /// Plan for the running process. Returns `Unsupported` for kinds that
    /// cannot self-update.
    pub fn for_current(kind: InstallKind, payload: PathBuf) -> Result<Self, UpdateError> {
        let exe = std::env::current_exe()?;
        let target = match &kind {
            InstallKind::MacApp { bundle } => bundle.clone(),
            InstallKind::LinuxAppImage { path } => path.clone(),
            InstallKind::WindowsInno => exe.clone(),
            InstallKind::WindowsPortable | InstallKind::LinuxPortable => exe
                .parent()
                .ok_or_else(|| UpdateError::Unsupported("no install folder".into()))?
                .to_path_buf(),
            InstallKind::LinuxManaged => {
                return Err(UpdateError::Unsupported(
                    "managed by the system package manager".into(),
                ));
            }
            InstallKind::Unknown => return Err(UpdateError::Unsupported("unknown install".into())),
        };
        let relaunch = match &kind {
            InstallKind::MacApp { bundle } => bundle.clone(),
            InstallKind::LinuxAppImage { path } => path.clone(),
            _ => exe,
        };
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        Ok(Self {
            wait_pid: std::process::id(),
            kind,
            payload,
            target,
            relaunch,
            stamp,
        })
    }
}

/// POSIX single-quote a path.
pub fn sh_quote(p: &Path) -> String {
    format!("'{}'", p.to_string_lossy().replace('\'', r"'\''"))
}

/// Prefix of the temp folder that holds the generated hand-off script
/// (`nexus-update-<pid>-<stamp>`). The download folder uses `nexus-update-dl-`.
pub const SCRIPT_DIR_PREFIX: &str = "nexus-update-";

/// Last step of the hand-off script: remove the folder holding the script, but
/// only when its name is `nexus-update-<digits>-<digits>`. Any other folder
/// (for example a shared one) is left alone.
const UNIX_SELF_CLEANUP: &str = "SELF_DIR=\"$(dirname \"$0\")\"\n\
case \"$(basename \"$SELF_DIR\")\" in\n\
\x20 nexus-update-[0-9]*-[0-9]*)\n\
\x20   REST=\"$(basename \"$SELF_DIR\")\"; REST=\"${REST#nexus-update-}\"\n\
\x20   case \"$REST\" in\n\
\x20     *[!0-9-]*) ;;\n\
\x20     *) rm -rf -- \"$SELF_DIR\" ;;\n\
\x20   esac ;;\n\
esac\n";

/// Render the POSIX sh hand-off script (pure).
pub fn unix_handoff_script(plan: &HandOffPlan) -> Result<String, UpdateError> {
    let q = sh_quote;
    let ts = plan.stamp;
    let target = &plan.target;
    let parent = target
        .parent()
        .ok_or_else(|| UpdateError::Install("install path has no parent".into()))?;
    let mut s = String::new();
    s.push_str("#!/bin/sh\n# Nexus update hand-off (generated)\nset -u\n");
    s.push_str(&format!("PID={}\n", plan.wait_pid));
    s.push_str(&format!("TARGET={}\n", q(target)));
    s.push_str(&format!("PAYLOAD={}\n", q(&plan.payload)));
    s.push_str(&format!("RELAUNCH={}\n", q(&plan.relaunch)));
    s.push_str(&format!("BACKUP=\"$TARGET.bak-{ts}\"\n"));
    s.push_str(&format!(
        "STAGE={}\n",
        q(&parent.join(format!(".nexus-update-{ts}")))
    ));
    s.push_str(
        "i=0\n\
         while kill -0 \"$PID\" 2>/dev/null; do\n\
         \x20 i=$((i+1))\n\
         \x20 if [ \"$i\" -ge 120 ]; then echo 'nexus-update: app did not exit' >&2; exit 1; fi\n\
         \x20 sleep 0.5\n\
         done\n\
         restore() {\n\
         \x20 if [ -e \"$BACKUP\" ]; then rm -rf \"$TARGET\"; mv \"$BACKUP\" \"$TARGET\"; fi\n\
         \x20 rm -rf \"$STAGE\"\n\
         \x20 echo 'nexus-update: swap failed, restored previous version' >&2\n\
         \x20 exit 1\n\
         }\n",
    );
    match &plan.kind {
        InstallKind::MacApp { .. } | InstallKind::LinuxPortable => {
            s.push_str(
                "mkdir -p \"$STAGE\" || exit 1\n\
                 tar -xzf \"$PAYLOAD\" -C \"$STAGE\" || { rm -rf \"$STAGE\"; exit 1; }\n\
                 set -- \"$STAGE\"/*\n\
                 if [ \"$#\" -eq 1 ] && [ -d \"$1\" ]; then NEW=\"$1\"; else NEW=\"$STAGE\"; fi\n\
                 mv \"$TARGET\" \"$BACKUP\" || { rm -rf \"$STAGE\"; exit 1; }\n\
                 mv \"$NEW\" \"$TARGET\" || restore\n\
                 rm -rf \"$BACKUP\" \"$STAGE\"\n",
            );
            if matches!(plan.kind, InstallKind::MacApp { .. }) {
                s.push_str("open \"$TARGET\"\n");
            } else {
                s.push_str("nohup \"$RELAUNCH\" >/dev/null 2>&1 &\n");
            }
        }
        InstallKind::LinuxAppImage { .. } => {
            s.push_str(
                "chmod +x \"$PAYLOAD\" || exit 1\n\
                 mv -f \"$TARGET\" \"$BACKUP\" || exit 1\n\
                 mv -f \"$PAYLOAD\" \"$TARGET\" || restore\n\
                 rm -f \"$BACKUP\"\n\
                 nohup \"$RELAUNCH\" >/dev/null 2>&1 &\n",
            );
        }
        other => {
            return Err(UpdateError::Unsupported(format!(
                "no unix hand-off for {other:?}"
            )));
        }
    }
    // Success path only: remove the download dir (when this app made it)
    // and the directory holding this script.
    if let Some(dl) = plan.payload.parent().filter(|d| {
        d.file_name()
            .is_some_and(|n| n.to_string_lossy().starts_with("nexus-update-dl-"))
    }) {
        s.push_str(&format!("DLDIR={}\n", q(dl)));
        s.push_str("rm -rf -- \"$DLDIR\"\n");
    }
    s.push_str(UNIX_SELF_CLEANUP);
    s.push_str("exit 0\n");
    Ok(s)
}

/// Write the hand-off script into a fresh temp dir and return its path.
#[cfg(unix)]
pub fn write_unix_handoff_script(plan: &HandOffPlan) -> Result<PathBuf, UpdateError> {
    use std::os::unix::fs::PermissionsExt;
    let text = unix_handoff_script(plan)?;
    let dir = std::env::temp_dir().join(format!(
        "{SCRIPT_DIR_PREFIX}{}-{}",
        plan.wait_pid, plan.stamp
    ));
    std::fs::create_dir_all(&dir)?;
    let path = dir.join("handoff.sh");
    std::fs::write(&path, text)?;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700))?;
    Ok(path)
}

/// Start the hand-off script detached. The caller then exits the app.
#[cfg(unix)]
pub fn spawn_unix_handoff(script: &Path) -> Result<(), UpdateError> {
    use std::process::{Command, Stdio};
    Command::new("/bin/sh")
        .arg(script)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|e| UpdateError::Install(format!("could not start the updater: {e}")))
}

/// Arguments of the Windows `--update-helper` mode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HelperArgs {
    pub wait_pid: u32,
    pub installer: PathBuf,
    pub minisig: PathBuf,
    pub relaunch: PathBuf,
    pub portable: bool,
}

/// Parse `--update-helper` args (pure). `None` if not helper mode or malformed.
pub fn parse_helper_args(args: &[String]) -> Option<HelperArgs> {
    if !args.iter().any(|a| a == "--update-helper") {
        return None;
    }
    let get = |flag: &str| {
        args.iter()
            .position(|a| a == flag)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };
    Some(HelperArgs {
        wait_pid: get("--wait-pid")?.parse().ok()?,
        installer: get("--installer")?.into(),
        minisig: get("--minisig")?.into(),
        relaunch: get("--relaunch")?.into(),
        portable: args.iter().any(|a| a == "--portable"),
    })
}

/// File name of the Windows helper log, written in the temp folder.
pub const HELPER_LOG_NAME: &str = "nexus-update-helper.log";
/// File-name prefix of the helper's temp copy of the exe.
pub const HELPER_COPY_PREFIX: &str = "nexus-update-helper-";

/// Path of the helper log: `<temp dir>/nexus-update-helper.log` (on Windows,
/// `%TEMP%\nexus-update-helper.log`). Every helper run appends to it.
pub fn helper_log_path() -> PathBuf {
    std::env::temp_dir().join(HELPER_LOG_NAME)
}

/// Append one timestamped line to `log`. Best effort: never fails the update.
pub fn append_log(log: &Path, msg: &str) {
    use std::io::Write;
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log)
    {
        let _ = writeln!(f, "{secs} pid={} {msg}", std::process::id());
    }
}

/// True when `p` looks like the helper's own temp copy of the exe.
/// Guards the self-delete so it can never remove the installed app.
pub fn is_helper_copy(p: &Path) -> bool {
    p.file_name().is_some_and(|n| {
        let n = n.to_string_lossy().to_ascii_lowercase();
        n.starts_with(HELPER_COPY_PREFIX) && n.ends_with(".exe")
    })
}

/// True when the self-delete command line is safe for `exe`. `cmd` expands
/// `%NAME%` inside the command line, so a path with `%` is never scheduled.
pub fn self_delete_path_ok(exe: &Path) -> bool {
    !exe.to_string_lossy().contains('%')
}

/// `cmd /C` command line that waits about 3 seconds, then deletes `exe`.
/// A running exe cannot delete itself, so a detached `cmd` does it after exit.
pub fn self_delete_cmdline(exe: &Path) -> String {
    format!(
        "ping -n 4 127.0.0.1 >nul & del /f /q \"{}\"",
        exe.to_string_lossy().replace('"', "")
    )
}

#[cfg(windows)]
pub use windows_impl::{run_helper, run_helper_logged, spawn_windows_helper};

#[cfg(windows)]
mod windows_impl {
    use super::HelperArgs;
    use crate::UpdateError;
    use crate::install::InstallKind;
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::process::CommandExt;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Stdio};

    use windows_sys::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
    use windows_sys::Win32::System::Threading::{
        GetExitCodeProcess, INFINITE, OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject,
    };
    use windows_sys::Win32::UI::Shell::{
        SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE;

    const DETACHED_PROCESS: u32 = 0x0000_0008;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const INNO_ARGS: &str = "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /CLOSEAPPLICATIONS";

    fn wide(s: &std::ffi::OsStr) -> Vec<u16> {
        s.encode_wide().chain(std::iter::once(0)).collect()
    }

    /// Copy this exe to %TEMP% and start it in helper mode, detached.
    /// The caller exits the app right after this returns Ok.
    pub fn spawn_windows_helper(
        installer: &Path,
        minisig: &Path,
        kind: &InstallKind,
    ) -> Result<(), UpdateError> {
        let portable = match kind {
            InstallKind::WindowsInno => false,
            InstallKind::WindowsPortable => true,
            other => return Err(UpdateError::Unsupported(format!("{other:?} on Windows"))),
        };
        let pid = std::process::id();
        let exe = std::env::current_exe()?;
        let helper = std::env::temp_dir().join(format!("{}{pid}.exe", super::HELPER_COPY_PREFIX));
        std::fs::copy(&exe, &helper)?;
        super::append_log(
            &super::helper_log_path(),
            &format!("spawning helper {}", helper.display()),
        );
        let mut cmd = Command::new(&helper);
        cmd.arg("--update-helper")
            .arg("--wait-pid")
            .arg(pid.to_string())
            .arg("--installer")
            .arg(installer)
            .arg("--minisig")
            .arg(minisig)
            .arg("--relaunch")
            .arg(&exe);
        if portable {
            cmd.arg("--portable");
        }
        cmd.stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP)
            .spawn()
            .map(|_| ())
            .map_err(|e| UpdateError::Install(format!("could not start the updater: {e}")))
    }

    fn wait_pid(pid: u32) {
        // SAFETY: plain Win32 calls; the handle is closed before return.
        unsafe {
            let h = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
            if h.is_null() {
                return; // already gone
            }
            let _ = WaitForSingleObject(h, 120_000);
            CloseHandle(h);
        }
    }

    fn run_elevated_and_wait(file: &Path, params: &str) -> Result<u32, UpdateError> {
        let verb = wide("runas".as_ref());
        let file_w = wide(file.as_os_str());
        let params_w = wide(params.as_ref());
        // SAFETY: the struct is zero-initialised then filled; all string
        // pointers outlive the call; the process handle is closed.
        unsafe {
            let mut info: SHELLEXECUTEINFOW = std::mem::zeroed();
            info.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
            info.fMask = SEE_MASK_NOCLOSEPROCESS;
            info.lpVerb = verb.as_ptr();
            info.lpFile = file_w.as_ptr();
            info.lpParameters = params_w.as_ptr();
            info.nShow = SW_HIDE;
            if ShellExecuteExW(&mut info) == 0 || info.hProcess.is_null() {
                return Err(UpdateError::Install(
                    "the installer did not start (elevation was declined?)".into(),
                ));
            }
            let waited = WaitForSingleObject(info.hProcess, INFINITE);
            let mut code: u32 = 1;
            let ok = GetExitCodeProcess(info.hProcess, &mut code);
            CloseHandle(info.hProcess);
            if waited != WAIT_OBJECT_0 || ok == 0 {
                return Err(UpdateError::Install("lost track of the installer".into()));
            }
            Ok(code)
        }
    }

    fn swap_portable(zip: &Path, dir: &Path, stamp: u64) -> Result<(), UpdateError> {
        let name = dir
            .file_name()
            .ok_or_else(|| UpdateError::Install("bad install folder".into()))?
            .to_string_lossy()
            .into_owned();
        let parent = dir
            .parent()
            .ok_or_else(|| UpdateError::Install("bad install folder".into()))?;
        let stage = parent.join(format!("{name}.new-{stamp}"));
        let backup = parent.join(format!("{name}.bak-{stamp}"));
        std::fs::create_dir_all(&stage)?;
        let ok = Command::new("tar.exe")
            .arg("-xf")
            .arg(zip)
            .arg("-C")
            .arg(&stage)
            .creation_flags(CREATE_NO_WINDOW)
            .status()
            .is_ok_and(|s| s.success());
        if !ok {
            let _ = std::fs::remove_dir_all(&stage);
            return Err(UpdateError::Install("could not extract the update".into()));
        }
        let entries: Vec<PathBuf> = std::fs::read_dir(&stage)?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .collect();
        let new_root = match entries.as_slice() {
            [only] if only.is_dir() => only.clone(),
            _ => stage.clone(),
        };
        if let Err(e) = std::fs::rename(dir, &backup) {
            let _ = std::fs::remove_dir_all(&stage);
            return Err(UpdateError::Install(format!(
                "install folder is in use: {e}"
            )));
        }
        if let Err(e) = std::fs::rename(&new_root, dir) {
            let _ = std::fs::rename(&backup, dir);
            let _ = std::fs::remove_dir_all(&stage);
            return Err(UpdateError::Install(format!("swap failed, restored: {e}")));
        }
        let _ = std::fs::remove_dir_all(&backup);
        let _ = std::fs::remove_dir_all(&stage);
        Ok(())
    }

    fn show_error(msg: &str) {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            MB_ICONERROR, MB_OK, MB_SETFOREGROUND, MessageBoxW,
        };
        let text = wide(msg.as_ref());
        let title = wide("Nexus System Monitor update".as_ref());
        // SAFETY: both buffers are NUL-terminated and outlive the call.
        unsafe {
            MessageBoxW(
                std::ptr::null_mut(),
                text.as_ptr(),
                title.as_ptr(),
                MB_OK | MB_ICONERROR | MB_SETFOREGROUND,
            );
        }
    }

    /// Delete this helper's temp copy of the exe once the process has exited.
    fn schedule_self_delete(log: &Path) {
        let Ok(exe) = std::env::current_exe() else {
            return;
        };
        if !super::is_helper_copy(&exe) {
            super::append_log(log, "self-delete skipped: not a helper temp copy");
            return;
        }
        if !super::self_delete_path_ok(&exe) {
            super::append_log(log, "self-delete skipped: helper path contains '%'");
            return;
        }
        let r = Command::new("cmd")
            .arg("/C")
            .raw_arg(super::self_delete_cmdline(&exe))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP)
            .spawn();
        match r {
            Ok(_) => super::append_log(log, "scheduled deletion of the helper temp copy"),
            Err(e) => super::append_log(log, &format!("could not schedule self-delete: {e}")),
        }
    }

    /// Helper entry point used by the app: logs every run to
    /// [`super::helper_log_path`], shows a message box on failure, and
    /// schedules deletion of the helper's temp copy. Returns the exit code.
    pub fn run_helper_logged(args: &HelperArgs) -> i32 {
        let log = super::helper_log_path();
        super::append_log(
            &log,
            &format!(
                "helper start: wait_pid={} installer={} relaunch={} portable={}",
                args.wait_pid,
                args.installer.display(),
                args.relaunch.display(),
                args.portable
            ),
        );
        let hook_log = log.clone();
        std::panic::set_hook(Box::new(move |info| {
            super::append_log(&hook_log, &format!("helper panic: {info}"));
        }));
        let code = match std::panic::catch_unwind(|| run_helper(args)) {
            Ok(Ok(())) => {
                super::append_log(&log, "helper ok: update installed and app relaunched");
                0
            }
            Ok(Err(e)) => {
                super::append_log(&log, &format!("helper FAILED: {e}"));
                show_error(&format!(
                    "{e}\n\nThe app was not updated. Details: {}",
                    log.display()
                ));
                1
            }
            Err(_) => {
                super::append_log(&log, "helper FAILED: internal error (panic)");
                show_error(&format!(
                    "The update failed unexpectedly.\n\nDetails: {}",
                    log.display()
                ));
                1
            }
        };
        schedule_self_delete(&log);
        code
    }

    /// Helper-mode entry point (binary calls this on `--update-helper`).
    pub fn run_helper(args: &HelperArgs) -> Result<(), UpdateError> {
        wait_pid(args.wait_pid);
        // Hold the installer open with read-only sharing from verify until the
        // installer exits: other processes cannot write, delete or rename it, so
        // the verified bytes are the bytes that run. The handle must stay alive.
        const FILE_SHARE_READ: u32 = 0x1;
        let installer_handle = {
            use std::os::windows::fs::OpenOptionsExt;
            std::fs::OpenOptions::new()
                .read(true)
                .share_mode(FILE_SHARE_READ)
                .open(&args.installer)?
        };
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut &installer_handle, &mut bytes)?;
        let sig = std::fs::read_to_string(&args.minisig)?;
        crate::feed::verify_bytes(&bytes, &sig, crate::PUBLIC_KEY)?;
        drop(bytes);
        let _keep_open = &installer_handle;
        if args.portable {
            let dir = args
                .relaunch
                .parent()
                .ok_or_else(|| UpdateError::Install("bad install folder".into()))?;
            let stamp = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            swap_portable(&args.installer, dir, stamp)?;
        } else {
            let code = run_elevated_and_wait(&args.installer, INNO_ARGS)?;
            if code != 0 {
                return Err(UpdateError::Install(format!(
                    "the installer failed (code {code})"
                )));
            }
        }
        Command::new(&args.relaunch)
            .creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP)
            .spawn()
            .map(|_| ())
            .map_err(|e| UpdateError::Install(format!("updated, but relaunch failed: {e}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    fn plan(kind: InstallKind, target: &str) -> HandOffPlan {
        HandOffPlan {
            wait_pid: 4242,
            kind,
            payload: "/tmp/dl dir/it's.tar.gz".into(),
            target: target.into(),
            relaunch: target.into(),
            stamp: 7,
        }
    }

    #[cfg(unix)]
    #[test]
    fn mac_script_has_wait_and_quotes() {
        let p = plan(
            InstallKind::MacApp {
                bundle: "/Applications/Nexus Monitor.app".into(),
            },
            "/Applications/Nexus Monitor.app",
        );
        let s = unix_handoff_script(&p).unwrap();
        assert!(s.starts_with("#!/bin/sh"));
        assert!(s.contains("PID=4242"));
        assert!(s.contains("kill -0 \"$PID\""));
        assert!(s.contains("sleep 0.5"));
        assert!(s.contains("TARGET='/Applications/Nexus Monitor.app'"));
        assert!(s.contains(r"PAYLOAD='/tmp/dl dir/it'\''s.tar.gz'"));
        assert!(s.contains("STAGE='/Applications/.nexus-update-7'"));
        assert!(s.contains("tar -xzf \"$PAYLOAD\""));
        assert!(s.contains("open \"$TARGET\""));
        assert!(s.contains("restore"));
        // Not an app-made download dir: only the script dir is removed.
        assert!(!s.contains("DLDIR="));
        assert!(s.ends_with(&format!("{UNIX_SELF_CLEANUP}exit 0\n")));
    }

    #[cfg(unix)]
    #[test]
    fn script_cleans_temp_dirs_last() {
        let mut p = plan(InstallKind::LinuxPortable, "/opt/nexus");
        p.payload = "/tmp/nexus-update-dl-1-7/n.tar.gz".into();
        let s = unix_handoff_script(&p).unwrap();
        let tail = s.split("nohup \"$RELAUNCH\"").nth(1).unwrap();
        assert!(tail.contains("DLDIR='/tmp/nexus-update-dl-1-7'\nrm -rf -- \"$DLDIR\"\n"));
        assert!(tail.ends_with(&format!("{UNIX_SELF_CLEANUP}exit 0\n")));
        // Failure paths (restore) never touch DLDIR.
        let head = s.split("nohup \"$RELAUNCH\"").next().unwrap();
        assert!(!head.contains("rm -rf -- \"$DLDIR\""));
    }

    #[cfg(unix)]
    #[test]
    fn appimage_and_portable_scripts() {
        let s = unix_handoff_script(&plan(
            InstallKind::LinuxAppImage {
                path: "/home/u/Nexus.AppImage".into(),
            },
            "/home/u/Nexus.AppImage",
        ))
        .unwrap();
        assert!(s.contains("chmod +x \"$PAYLOAD\""));
        assert!(s.contains("mv -f \"$PAYLOAD\" \"$TARGET\""));
        let s = unix_handoff_script(&plan(InstallKind::LinuxPortable, "/opt/nexus")).unwrap();
        assert!(s.contains("nohup \"$RELAUNCH\""));
        assert!(unix_handoff_script(&plan(InstallKind::LinuxManaged, "/usr/bin/x")).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn script_parses_with_sh() {
        let s = unix_handoff_script(&plan(InstallKind::LinuxPortable, "/opt/nexus")).unwrap();
        let path = std::env::temp_dir().join(format!("nexus-sh-n-{}.sh", std::process::id()));
        std::fs::write(&path, s).unwrap();
        if let Ok(out) = std::process::Command::new("sh")
            .arg("-n")
            .arg(&path)
            .output()
        {
            assert!(
                out.status.success(),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
        }
        let _ = std::fs::remove_file(&path);
    }

    #[cfg(unix)]
    fn run_cleanup_in(dir_name: &str) -> bool {
        let base = std::env::temp_dir().join(format!("nexus-guard-test-{}", std::process::id()));
        let dir = base.join(dir_name);
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("handoff.sh");
        std::fs::write(&script, format!("#!/bin/sh\n{UNIX_SELF_CLEANUP}exit 0\n")).unwrap();
        let st = std::process::Command::new("/bin/sh")
            .arg(&script)
            .status()
            .unwrap();
        assert!(st.success());
        let gone = !dir.exists();
        let _ = std::fs::remove_dir_all(&base);
        gone
    }

    #[cfg(unix)]
    #[test]
    fn self_cleanup_only_removes_own_temp_dir() {
        assert!(run_cleanup_in("nexus-update-4242-1700000000"));
        // Shared, unrelated and download folders are kept.
        assert!(!run_cleanup_in("shared"));
        assert!(!run_cleanup_in("Downloads"));
        assert!(!run_cleanup_in("nexus-update-dl-4242-1700000000"));
        assert!(!run_cleanup_in("nexus-update-"));
        assert!(!run_cleanup_in("nexus-update-9x-9y"));
        assert!(!run_cleanup_in("nexus-update-12-3x"));
    }

    #[test]
    fn helper_log_appends_every_run() {
        let log =
            std::env::temp_dir().join(format!("nexus-helper-log-test-{}", std::process::id()));
        let _ = std::fs::remove_file(&log);
        append_log(&log, "first");
        append_log(&log, "second");
        let text = std::fs::read_to_string(&log).unwrap();
        let _ = std::fs::remove_file(&log);
        assert_eq!(text.lines().count(), 2);
        assert!(text.lines().next().unwrap().ends_with("first"));
        assert!(text.contains("pid="));
        assert!(helper_log_path().ends_with(HELPER_LOG_NAME));
    }

    #[test]
    fn helper_copy_guard_and_delete_cmd() {
        assert!(is_helper_copy(Path::new(
            "Temp/nexus-update-helper-123.exe"
        )));
        assert!(!is_helper_copy(Path::new(
            "Program Files/Nexus/nexus-monitor.exe"
        )));
        let c = self_delete_cmdline(Path::new("C:\\Temp\\nexus-update-helper-9.exe"));
        assert!(c.contains("del /f /q \"C:\\Temp\\nexus-update-helper-9.exe\""));
        assert!(c.starts_with("ping -n 4"));
    }

    #[test]
    fn self_delete_skipped_for_percent_paths() {
        assert!(self_delete_path_ok(Path::new(
            "C:\\Temp\\nexus-update-helper-9.exe"
        )));
        assert!(!self_delete_path_ok(Path::new(
            "C:\\Users\\%USERNAME%\\nexus-update-helper-9.exe"
        )));
    }

    #[test]
    fn helper_args() {
        let v: Vec<String> = [
            "nexus",
            "--update-helper",
            "--wait-pid",
            "12",
            "--installer",
            "C:\\a b\\i.exe",
            "--minisig",
            "C:\\i.minisig",
            "--relaunch",
            "C:\\n.exe",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let a = parse_helper_args(&v).unwrap();
        assert_eq!(a.wait_pid, 12);
        assert_eq!(a.installer, PathBuf::from("C:\\a b\\i.exe"));
        assert!(!a.portable);
        assert!(parse_helper_args(&v[2..]).is_none());
        assert!(parse_helper_args(&v[..4]).is_none());
    }
}
