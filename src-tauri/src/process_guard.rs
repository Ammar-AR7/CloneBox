use crate::models::LockingProcessInfo;
use std::collections::{BTreeSet, HashMap};
use std::path::Path;

/// Explicit denylist of core Windows OS / session / security processes that
/// must never be force-terminated by CloneBox's Process Guard.
pub fn is_critical_system_process(exe_name: &str, pid: u32) -> bool {
    if pid == 0 || pid == 4 {
        return true;
    }
    let normalized = exe_name
        .trim()
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(exe_name)
        .to_ascii_lowercase();
    matches!(
        normalized.as_str(),
        "system"
            | "system idle process"
            | "smss.exe"
            | "csrss.exe"
            | "wininit.exe"
            | "winlogon.exe"
            | "services.exe"
            | "lsass.exe"
            | "lsm.exe"
            | "svchost.exe"
            | "explorer.exe"
            | "dwm.exe"
            | "sihost.exe"
            | "fontdrvhost.exe"
            | "audiodg.exe"
            | "msmpeng.exe"
            | "nissrv.exe"
            | "securityhealthservice.exe"
            | "trustedinstaller.exe"
            | "tiworker.exe"
            | "spoolsv.exe"
            | "registry"
            | "memory compression"
    )
}

#[cfg(target_os = "windows")]
fn normalize_win_path(p: &str) -> String {
    let mut s = p.trim().replace('/', "\\").to_lowercase();
    while s.ends_with('\\') && s.len() > 3 {
        s.pop();
    }
    s
}

#[cfg(target_os = "windows")]
fn path_starts_with_dir(file_norm: &str, dir_norm: &str) -> bool {
    if file_norm == dir_norm {
        return true;
    }
    if dir_norm.ends_with('\\') {
        file_norm.starts_with(dir_norm)
    } else if let Some(rest) = file_norm.strip_prefix(dir_norm) {
        rest.starts_with('\\')
    } else {
        false
    }
}

#[cfg(target_os = "windows")]
fn utf16_slice_to_string(buf: &[u16]) -> String {
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

#[cfg(target_os = "windows")]
fn query_process_exe_path(pid: u32) -> Option<String> {
    use windows::core::PWSTR;
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };

    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = vec![0u16; 1024];
        let mut size = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut size,
        )
        .is_ok();
        let _ = CloseHandle(handle);
        if ok && size > 0 {
            Some(String::from_utf16_lossy(&buf[..size as usize]))
        } else {
            None
        }
    }
}

#[cfg(target_os = "windows")]
fn collect_sample_files_for_rm(target_paths: &[String]) -> Vec<(String, String)> {
    // Returns (file_path, original_target_path) capped to keep Restart Manager fast.
    const MAX_FILES_PER_TARGET: usize = 48;
    const MAX_TOTAL_FILES: usize = 192;

    let mut samples: Vec<(String, String)> = Vec::new();
    let mut seen_files: BTreeSet<String> = BTreeSet::new();

    for target in target_paths {
        if samples.len() >= MAX_TOTAL_FILES {
            break;
        }
        let p = Path::new(target);
        if !p.exists() {
            continue;
        }
        if p.is_file() {
            let s = p.to_string_lossy().to_string();
            let norm = normalize_win_path(&s);
            if seen_files.insert(norm) {
                samples.push((s, target.clone()));
            }
            continue;
        }

        // Prioritize executables, DLLs, databases, and lock files up to depth 3
        let mut high_priority = Vec::new();
        let mut fallback = Vec::new();

        for entry in walkdir::WalkDir::new(p)
            .max_depth(3)
            .follow_links(false)
            .into_iter()
            .filter_map(|e| e.ok())
        {
            if !entry.file_type().is_file() {
                continue;
            }
            let path_str = entry.path().to_string_lossy().to_string();
            let ext = entry
                .path()
                .extension()
                .and_then(|e| e.to_str())
                .map(|s| s.to_ascii_lowercase())
                .unwrap_or_default();

            if matches!(
                ext.as_str(),
                "exe" | "dll" | "node" | "db" | "sqlite" | "sqlite3" | "lock" | "ldb" | "pak"
            ) {
                high_priority.push(path_str);
            } else if fallback.len() < MAX_FILES_PER_TARGET {
                fallback.push(path_str);
            }

            if high_priority.len() >= MAX_FILES_PER_TARGET {
                break;
            }
        }

        let mut added_for_target = 0usize;
        for f in high_priority.into_iter().chain(fallback.into_iter()) {
            if added_for_target >= MAX_FILES_PER_TARGET || samples.len() >= MAX_TOTAL_FILES {
                break;
            }
            let norm = normalize_win_path(&f);
            if seen_files.insert(norm) {
                samples.push((f, target.clone()));
                added_for_target += 1;
            }
        }
    }

    samples
}

#[cfg(target_os = "windows")]
struct RmSessionGuard(u32);

#[cfg(target_os = "windows")]
impl Drop for RmSessionGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = windows::Win32::System::RestartManager::RmEndSession(self.0);
        }
    }
}

#[cfg(target_os = "windows")]
fn scan_toolhelp_processes(
    current_pid: u32,
    normalized_targets: &[(String, String)],
    found: &mut HashMap<u32, (String, String, BTreeSet<String>)>,
) {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };

    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return;
        };

        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };

        if Process32FirstW(snapshot, &mut entry).is_ok() {
            loop {
                let pid = entry.th32ProcessID;
                if pid != 0 && pid != 4 && pid != current_pid {
                    if let Some(exe_path) = query_process_exe_path(pid) {
                        let exe_norm = normalize_win_path(&exe_path);
                        let mut matched = Vec::new();
                        for (orig, norm_target) in normalized_targets {
                            if path_starts_with_dir(&exe_norm, norm_target) {
                                matched.push(orig.clone());
                            }
                        }
                        if !matched.is_empty() {
                            let proc_name = utf16_slice_to_string(&entry.szExeFile);
                            let entry_map = found.entry(pid).or_insert_with(|| {
                                (proc_name, exe_path.clone(), BTreeSet::new())
                            });
                            if entry_map.1.is_empty() {
                                entry_map.1 = exe_path;
                            }
                            for m in matched {
                                entry_map.2.insert(m);
                            }
                        }
                    }
                }

                if Process32NextW(snapshot, &mut entry).is_err() {
                    break;
                }
            }
        }

        let _ = CloseHandle(snapshot);
    }
}

#[cfg(target_os = "windows")]
fn scan_restart_manager_locks(
    current_pid: u32,
    target_paths: &[String],
    found: &mut HashMap<u32, (String, String, BTreeSet<String>)>,
) {
    use windows::core::{PCWSTR, PWSTR};
    use windows::Win32::Foundation::{ERROR_MORE_DATA, ERROR_SUCCESS};
    use windows::Win32::System::RestartManager::{
        RmGetList, RmRegisterResources, RmStartSession, CCH_RM_SESSION_KEY, RM_PROCESS_INFO,
    };

    let sampled = collect_sample_files_for_rm(target_paths);
    if sampled.is_empty() {
        return;
    }

    unsafe {
        let mut session: u32 = 0;
        let mut session_key = [0u16; (CCH_RM_SESSION_KEY as usize) + 1];
        let start_err = RmStartSession(&mut session, Some(0), PWSTR(session_key.as_mut_ptr()));
        if start_err != ERROR_SUCCESS {
            return;
        }
        let _guard = RmSessionGuard(session);

        let wide_files: Vec<Vec<u16>> = sampled
            .iter()
            .map(|(f, _)| f.encode_utf16().chain(std::iter::once(0)).collect())
            .collect();
        let pcw_files: Vec<PCWSTR> = wide_files
            .iter()
            .map(|w| PCWSTR(w.as_ptr()))
            .collect();

        if RmRegisterResources(session, Some(&pcw_files), None, None) != ERROR_SUCCESS {
            return;
        }

        let mut needed: u32 = 0;
        let mut count: u32 = 0;
        let mut reboot_reasons: u32 = 0;

        let first = RmGetList(
            session,
            &mut needed,
            &mut count,
            None,
            &mut reboot_reasons,
        );

        if needed == 0 {
            return;
        }

        if first != ERROR_SUCCESS && first != ERROR_MORE_DATA {
            return;
        }

        let mut procs = vec![RM_PROCESS_INFO::default(); needed as usize];
        count = needed;
        if RmGetList(
            session,
            &mut needed,
            &mut count,
            Some(procs.as_mut_ptr()),
            &mut reboot_reasons,
        ) != ERROR_SUCCESS
        {
            return;
        }

        for info in procs.into_iter().take(count as usize) {
            let pid = info.Process.dwProcessId;
            if pid == 0 || pid == 4 || pid == current_pid {
                continue;
            }
            let app_name = utf16_slice_to_string(&info.strAppName);
            let exe_path = query_process_exe_path(pid).unwrap_or_default();
            let entry_map = found
                .entry(pid)
                .or_insert_with(|| (app_name.clone(), exe_path.clone(), BTreeSet::new()));
            if entry_map.0.is_empty() && !app_name.is_empty() {
                entry_map.0 = app_name;
            }
            if entry_map.1.is_empty() && !exe_path.is_empty() {
                entry_map.1 = exe_path;
            }
            for target in target_paths {
                entry_map.2.insert(target.clone());
            }
        }
    }
}

#[tauri::command]
pub async fn check_locking_processes(
    paths: Vec<String>,
) -> Result<Vec<LockingProcessInfo>, String> {
    #[cfg(target_os = "windows")]
    {
        tauri::async_runtime::spawn_blocking(move || {
            use windows::Win32::System::Threading::GetCurrentProcessId;

            let clean_targets: Vec<String> = paths
                .into_iter()
                .map(|p| p.trim().to_string())
                .filter(|p| !p.is_empty())
                .collect();

            if clean_targets.is_empty() {
                return Ok(Vec::new());
            }

            let normalized_targets: Vec<(String, String)> = clean_targets
                .iter()
                .map(|p| (p.clone(), normalize_win_path(p)))
                .collect();

            let current_pid = unsafe { GetCurrentProcessId() };
            let mut found: HashMap<u32, (String, String, BTreeSet<String>)> = HashMap::new();

            scan_toolhelp_processes(current_pid, &normalized_targets, &mut found);
            scan_restart_manager_locks(current_pid, &clean_targets, &mut found);

            let mut result: Vec<LockingProcessInfo> = found
                .into_iter()
                .map(|(pid, (name, exe_path, locked_set))| {
                    let exe_for_check = if !exe_path.trim().is_empty() {
                        &exe_path
                    } else {
                        &name
                    };
                    let is_critical = is_critical_system_process(&name, pid)
                        || is_critical_system_process(exe_for_check, pid);
                    LockingProcessInfo {
                        pid,
                        name,
                        exe_path,
                        locked_paths: locked_set.into_iter().collect(),
                        is_critical,
                        can_terminate: !is_critical,
                    }
                })
                .collect();

            result.sort_by_key(|p| p.pid);
            Ok(result)
        })
        .await
        .map_err(|e| format!("Failed to check locking processes: {}", e))?
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = paths;
        Ok(Vec::new())
    }
}

#[tauri::command]
pub async fn terminate_processes(pids: Vec<u32>) -> Result<Vec<u32>, String> {
    #[cfg(target_os = "windows")]
    {
        tauri::async_runtime::spawn_blocking(move || {
            use windows::Win32::Foundation::CloseHandle;
            use windows::Win32::System::Threading::{
                GetCurrentProcessId, OpenProcess, TerminateProcess, WaitForSingleObject,
                PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
            };

            let current_pid = unsafe { GetCurrentProcessId() };
            let mut terminated = Vec::new();
            let mut seen = BTreeSet::new();

            for pid in pids {
                if pid == 0 || pid == 4 || pid == current_pid || !seen.insert(pid) {
                    continue;
                }
                if let Some(exe_path) = query_process_exe_path(pid) {
                    if is_critical_system_process(&exe_path, pid) {
                        continue;
                    }
                }
                unsafe {
                    if let Ok(handle) =
                        OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, false, pid)
                    {
                        if TerminateProcess(handle, 1).is_ok() {
                            let _ = WaitForSingleObject(handle, 2000);
                            terminated.push(pid);
                        }
                        let _ = CloseHandle(handle);
                    }
                }
            }

            Ok(terminated)
        })
        .await
        .map_err(|e| format!("Failed to terminate processes: {}", e))?
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = pids;
        Ok(Vec::new())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn critical_system_process_denylist_blocks_os_core_and_allows_user_apps() {
        assert!(is_critical_system_process("System", 4));
        assert!(is_critical_system_process("anything.exe", 0));
        assert!(is_critical_system_process(r"C:\Windows\System32\csrss.exe", 512));
        assert!(is_critical_system_process("lsass.exe", 640));
        assert!(is_critical_system_process("explorer.exe", 4200));
        assert!(is_critical_system_process("svchost.exe", 900));
        assert!(!is_critical_system_process(r"C:\Apps\MyTool\mytool.exe", 8888));
    }
}
