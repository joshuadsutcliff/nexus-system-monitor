use nexus_core::{FileLockEntry, FileLockReport};
use std::collections::HashSet;
use std::fs;
#[cfg(target_os = "windows")]
use std::path::Path;
use std::path::PathBuf;
use std::time::{Duration, Instant};

pub const MAX_WALK_FILES: usize = 10_000;
pub const WALK_TIME_BUDGET: Duration = Duration::from_secs(5);
pub const RM_BATCH_SIZE: usize = 256;

/// Maps Windows Restart Manager `RM_APP_TYPE` enum values to user-facing labels.
pub const fn rm_app_type_label(app_type: i32) -> &'static str {
    match app_type {
        1 | 2 => "Application",
        3 => "Service",
        4 => "Explorer",
        5 => "Console",
        1000 => "Critical System",
        _ => "Process",
    }
}

/// Walks input paths (expanding directories iteratively) within `max_files` and `budget`.
/// Returns `(files, truncated, warnings)`.
pub fn collect_target_files_with_budget(
    paths: &[PathBuf],
    max_files: usize,
    budget: Duration,
) -> (Vec<PathBuf>, bool, Vec<String>) {
    let start = Instant::now();
    let mut files = Vec::new();
    let mut warnings = Vec::new();
    let mut truncated = false;
    let mut stack: Vec<PathBuf> = paths.iter().rev().cloned().collect();

    while let Some(path) = stack.pop() {
        if files.len() >= max_files || start.elapsed() >= budget {
            truncated = true;
            break;
        }
        match fs::symlink_metadata(&path) {
            Ok(meta) => {
                if meta.is_dir() {
                    match fs::read_dir(&path) {
                        Ok(rd) => {
                            let mut children = Vec::new();
                            for entry in rd {
                                match entry {
                                    Ok(e) => children.push(e.path()),
                                    Err(err) => warnings.push(format!(
                                        "Failed reading entry in {}: {err}",
                                        path.display()
                                    )),
                                }
                            }
                            children.sort();
                            for child in children.into_iter().rev() {
                                stack.push(child);
                            }
                        }
                        Err(err) => {
                            warnings
                                .push(format!("Cannot read directory {}: {err}", path.display()));
                        }
                    }
                } else {
                    files.push(path);
                }
            }
            Err(err) => {
                warnings.push(format!("Cannot access {}: {err}", path.display()));
            }
        }
    }

    (files, truncated, warnings)
}

/// Deduplicates lock entries by `(pid, matched_path)`, preserving discovery order.
pub fn deduplicate_lock_entries(entries: Vec<FileLockEntry>) -> Vec<FileLockEntry> {
    let mut seen: HashSet<(u32, String)> = HashSet::with_capacity(entries.len());
    let mut out = Vec::with_capacity(entries.len());
    for entry in entries {
        if seen.insert((entry.pid, entry.matched_path.clone())) {
            out.push(entry);
        }
    }
    out
}

/// Binary-splits `items` when `probe` fails on a multi-item batch (e.g. one protected file)
/// or when `probe` finds lockers in a multi-item batch and time remains to pinpoint exact paths.
/// `on_found` receives `(exact_item_or_none_if_fallback, batch_slice, lockers)`.
pub fn probe_with_binary_split<T, L, F, G, E>(
    items: &[T],
    deadline: Instant,
    probe: &mut F,
    on_found: &mut G,
    on_error: &mut E,
    truncated: &mut bool,
) where
    F: FnMut(&[T]) -> Result<Vec<L>, u32>,
    G: FnMut(Option<&T>, &[T], Vec<L>),
    E: FnMut(&T, u32),
{
    if items.is_empty() {
        return;
    }
    match probe(items) {
        Ok(matches) => {
            if matches.is_empty() {
                return;
            }
            if items.len() == 1 {
                on_found(Some(&items[0]), items, matches);
            } else if Instant::now() < deadline {
                let mid = items.len() / 2;
                let (left, right) = items.split_at(mid);
                probe_with_binary_split(left, deadline, probe, on_found, on_error, truncated);
                probe_with_binary_split(right, deadline, probe, on_found, on_error, truncated);
            } else {
                *truncated = true;
                on_found(None, items, matches);
            }
        }
        Err(err_code) => {
            if items.len() == 1 {
                on_error(&items[0], err_code);
            } else if Instant::now() < deadline {
                let mid = items.len() / 2;
                let (left, right) = items.split_at(mid);
                probe_with_binary_split(left, deadline, probe, on_found, on_error, truncated);
                probe_with_binary_split(right, deadline, probe, on_found, on_error, truncated);
            } else {
                *truncated = true;
            }
        }
    }
}

pub fn find_file_locks_win32(paths: &[PathBuf]) -> FileLockReport {
    #[cfg(target_os = "windows")]
    {
        win32_impl::find_file_locks(paths)
    }
    #[cfg(not(target_os = "windows"))]
    {
        FileLockReport {
            target_paths: paths.iter().map(|p| p.display().to_string()).collect(),
            entries: Vec::new(),
            scanned_files: 0,
            truncated: false,
            privilege_note: None,
            warnings: vec!["Windows Restart Manager is only available on Windows hosts.".into()],
        }
    }
}

#[cfg(target_os = "windows")]
mod win32_impl {
    use super::*;
    use std::ptr;
    use windows_sys::Win32::Foundation::ERROR_MORE_DATA;
    use windows_sys::Win32::System::RestartManager::{
        CCH_RM_SESSION_KEY, RM_PROCESS_INFO, RmEndSession, RmGetList, RmRegisterResources,
        RmStartSession,
    };

    struct RmRawLocker {
        pid: u32,
        process_name: String,
        app_type: &'static str,
        service_name: Option<String>,
    }

    struct RmSessionGuard(u32);
    impl Drop for RmSessionGuard {
        fn drop(&mut self) {
            // SAFETY: `self.0` is an active Restart Manager session handle from `RmStartSession`.
            unsafe {
                let _ = RmEndSession(self.0);
            }
        }
    }

    fn utf16_z_to_string(buf: &[u16]) -> String {
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        String::from_utf16_lossy(&buf[..len])
    }

    fn to_wide_z(path: &Path) -> Vec<u16> {
        use std::os::windows::ffi::OsStrExt;
        let mut w: Vec<u16> = path.as_os_str().encode_wide().collect();
        w.push(0);
        w
    }

    fn probe_rm_batch(files: &[PathBuf]) -> Result<Vec<RmRawLocker>, u32> {
        if files.is_empty() {
            return Ok(Vec::new());
        }
        let mut session: u32 = 0;
        let mut session_key = [0u16; (CCH_RM_SESSION_KEY as usize) + 1];
        // SAFETY: `session` and `session_key` are properly sized stack buffers.
        let rc = unsafe { RmStartSession(&raw mut session, 0, session_key.as_mut_ptr()) };
        if rc != 0 {
            return Err(rc);
        }
        let _guard = RmSessionGuard(session);

        let wide_storage: Vec<Vec<u16>> = files.iter().map(|p| to_wide_z(p)).collect();
        let wide_ptrs: Vec<*const u16> = wide_storage.iter().map(|w| w.as_ptr()).collect();

        // SAFETY: `wide_ptrs` points to valid NUL-terminated UTF-16 paths in `wide_storage`.
        let reg_rc = unsafe {
            RmRegisterResources(
                session,
                wide_ptrs.len() as u32,
                wide_ptrs.as_ptr(),
                0,
                ptr::null(),
                0,
                ptr::null(),
            )
        };
        if reg_rc != 0 {
            return Err(reg_rc);
        }

        for _ in 0..4 {
            let mut needed: u32 = 0;
            let mut count: u32 = 0;
            let mut reboot_reasons: u32 = 0;
            // SAFETY: Query required buffer size (`count == 0`, null pointer).
            let list_rc = unsafe {
                RmGetList(
                    session,
                    &raw mut needed,
                    &raw mut count,
                    ptr::null_mut(),
                    &raw mut reboot_reasons,
                )
            };
            if list_rc == 0 {
                return Ok(Vec::new());
            }
            if list_rc != ERROR_MORE_DATA {
                return Err(list_rc);
            }
            if needed == 0 {
                return Ok(Vec::new());
            }

            let mut infos = vec![RM_PROCESS_INFO::default(); needed as usize];
            count = needed;
            // SAFETY: `infos` has capacity `needed` elements.
            let fill_rc = unsafe {
                RmGetList(
                    session,
                    &raw mut needed,
                    &raw mut count,
                    infos.as_mut_ptr(),
                    &raw mut reboot_reasons,
                )
            };
            if fill_rc == ERROR_MORE_DATA {
                continue;
            }
            if fill_rc != 0 {
                return Err(fill_rc);
            }

            infos.truncate(count as usize);
            let mut lockers = Vec::with_capacity(infos.len());
            for info in infos {
                let app_name = utf16_z_to_string(&info.strAppName);
                let svc_raw = utf16_z_to_string(&info.strServiceShortName);
                let service_name = if svc_raw.is_empty() {
                    None
                } else {
                    Some(svc_raw)
                };
                lockers.push(RmRawLocker {
                    pid: info.Process.dwProcessId,
                    process_name: app_name,
                    app_type: rm_app_type_label(info.ApplicationType),
                    service_name,
                });
            }
            return Ok(lockers);
        }

        Err(ERROR_MORE_DATA)
    }

    pub fn find_file_locks(paths: &[PathBuf]) -> FileLockReport {
        let target_paths: Vec<String> = paths.iter().map(|p| p.display().to_string()).collect();
        let start = Instant::now();
        let (files, mut truncated, mut warnings) =
            collect_target_files_with_budget(paths, MAX_WALK_FILES, WALK_TIME_BUDGET);
        let scanned_files = files.len();

        let remaining = WALK_TIME_BUDGET.saturating_sub(start.elapsed());
        let deadline = Instant::now() + remaining;

        let mut raw_entries = Vec::new();
        let mut proc_key_cache: std::collections::HashMap<u32, Option<nexus_core::ProcessKey>> =
            std::collections::HashMap::new();

        for chunk in files.chunks(RM_BATCH_SIZE) {
            if Instant::now() >= deadline {
                truncated = true;
                break;
            }
            probe_with_binary_split(
                chunk,
                deadline,
                &mut probe_rm_batch,
                &mut |exact_path, batch, lockers| {
                    let matched_path = if let Some(p) = exact_path {
                        p.display().to_string()
                    } else {
                        batch
                            .first()
                            .and_then(|p| p.parent().or(Some(p.as_path())))
                            .map(|p| p.display().to_string())
                            .unwrap_or_default()
                    };
                    for l in lockers {
                        let key = *proc_key_cache.entry(l.pid).or_insert_with(|| {
                            crate::read_process_key(l.pid as i32).map(|(k, _, _)| k)
                        });
                        raw_entries.push(FileLockEntry {
                            pid: l.pid,
                            process_name: l.process_name,
                            matched_path: matched_path.clone(),
                            app_type: l.app_type.to_string(),
                            service_name: l.service_name,
                            process_key: key,
                        });
                    }
                },
                &mut |path, err_code| {
                    warnings.push(format!(
                        "Restart Manager failed for {} (Win32 error {err_code}).",
                        path.display()
                    ));
                },
                &mut truncated,
            );
        }

        let entries = deduplicate_lock_entries(raw_entries);
        FileLockReport {
            target_paths,
            entries,
            scanned_files,
            truncated,
            privilege_note: Some(
                "Windows Restart Manager reports user-accessible file locks without elevation. Elevated services or kernel handles may require Administrator rights."
                    .to_string(),
            ),
            warnings,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rm_app_type_labels_cover_known_types() {
        assert_eq!(rm_app_type_label(1), "Application");
        assert_eq!(rm_app_type_label(2), "Application");
        assert_eq!(rm_app_type_label(3), "Service");
        assert_eq!(rm_app_type_label(4), "Explorer");
        assert_eq!(rm_app_type_label(5), "Console");
        assert_eq!(rm_app_type_label(1000), "Critical System");
        assert_eq!(rm_app_type_label(99), "Process");
    }

    #[test]
    fn binary_split_isolates_protected_file_and_pinpoints_locked_file() {
        let items = vec![10, 20, 30, 40, 50];
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut matched = Vec::new();
        let mut errors = Vec::new();
        let mut truncated = false;

        // Item 20 errors (access denied); item 40 is locked by PID 999.
        let mut probe = |slice: &[i32]| -> Result<Vec<u32>, u32> {
            if slice.contains(&20) {
                return Err(5); // ERROR_ACCESS_DENIED
            }
            if slice.contains(&40) {
                return Ok(vec![999]);
            }
            Ok(Vec::new())
        };

        probe_with_binary_split(
            &items,
            deadline,
            &mut probe,
            &mut |exact, _, lockers| {
                if let Some(item) = exact {
                    matched.push((*item, lockers));
                }
            },
            &mut |item, code| errors.push((*item, code)),
            &mut truncated,
        );

        assert!(!truncated);
        assert_eq!(matched, vec![(40, vec![999])]);
        assert_eq!(errors, vec![(20, 5)]);
    }

    #[test]
    fn deduplicate_lock_entries_preserves_order_and_removes_dups() {
        let e1 = FileLockEntry {
            pid: 100,
            process_name: "app.exe".into(),
            matched_path: "C:\\a.txt".into(),
            app_type: "Application".into(),
            service_name: None,
            process_key: None,
        };
        let e2 = FileLockEntry {
            pid: 100,
            process_name: "app.exe".into(),
            matched_path: "C:\\b.txt".into(),
            app_type: "Application".into(),
            service_name: None,
            process_key: None,
        };
        let deduped = deduplicate_lock_entries(vec![e1.clone(), e1.clone(), e2.clone()]);
        assert_eq!(deduped, vec![e1, e2]);
    }
}
