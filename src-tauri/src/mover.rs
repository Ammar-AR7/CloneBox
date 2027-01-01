use crate::models::{
    emit_job_progress, ActivityLogEntry, AppFootprint, BatchPurgeAppResult, BatchPurgeConfig,
    BatchPurgeResult, EnvVarEntry, HeavyDirInfo, JobProgressEvent, JobRegistry, MemorySubItem,
    MoveLocalConfig, MoveLocalResult, MoveStrategy, PackConfig, PackOutputMode, PurgeConfig,
    PurgeResult, RegistryEntry, RelocationSafety,
};
use crate::vault;
use chrono::Utc;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;
use walkdir::WalkDir;

const COPY_BUF_SIZE: usize = 64 * 1024;
const PROGRESS_EMIT_INTERVAL_MS: u128 = 100;

fn is_permission_denied_io(err: &std::io::Error) -> bool {
    err.kind() == std::io::ErrorKind::PermissionDenied
        || matches!(err.raw_os_error(), Some(5 | 1314))
}

fn format_io_err(context: &str, err: std::io::Error) -> String {
    if is_permission_denied_io(&err) {
        format!("[ADMIN_REQUIRED] {}: {}", context, err)
    } else {
        format!("{}: {}", context, err)
    }
}

fn tag_admin_required_if_denied(msg: String) -> String {
    if msg.contains("[ADMIN_REQUIRED]") {
        return msg;
    }
    let lower = msg.to_ascii_lowercase();
    if lower.contains("access is denied")
        || lower.contains("os error 5")
        || lower.contains("os error 1314")
        || lower.contains("permission denied")
        || lower.contains("sufficient privilege")
        || lower.contains("requires elevation")
    {
        format!("[ADMIN_REQUIRED] {}", msg)
    } else {
        msg
    }
}

fn normalize_win_path(p: &str) -> String {
    let mut s = p.trim().replace('/', "\\");
    while s.ends_with('\\') && s.len() > 3 {
        s.pop();
    }
    s.to_ascii_lowercase()
}

fn is_sub_or_equal_path(a: &str, b: &str) -> bool {
    let na = normalize_win_path(a);
    let nb = normalize_win_path(b);
    if na.is_empty() || nb.is_empty() {
        return false;
    }
    if na == nb {
        return true;
    }
    let a_starts_b = if nb.ends_with('\\') {
        na.starts_with(&nb)
    } else {
        na.strip_prefix(&nb)
            .map(|rest| rest.starts_with('\\'))
            .unwrap_or(false)
    };
    let b_starts_a = if na.ends_with('\\') {
        nb.starts_with(&na)
    } else {
        nb.strip_prefix(&na)
            .map(|rest| rest.starts_with('\\'))
            .unwrap_or(false)
    };
    b_starts_a || a_starts_b
}

fn is_equal_or_inside(candidate: &str, ancestor: &str) -> bool {
    let nc = normalize_win_path(candidate);
    let na = normalize_win_path(ancestor);
    if nc.is_empty() || na.is_empty() {
        return false;
    }
    if nc == na {
        return true;
    }
    if na.ends_with('\\') {
        nc.starts_with(&na)
    } else {
        nc.strip_prefix(&na)
            .map(|rest| rest.starts_with('\\'))
            .unwrap_or(false)
    }
}

fn is_cancelled(cancel_flag: Option<&Arc<AtomicBool>>) -> bool {
    cancel_flag
        .map(|flag| flag.load(Ordering::SeqCst))
        .unwrap_or(false)
}

fn make_activity_entry(
    action: &str,
    title: String,
    status: &str,
    details: String,
    bytes_processed: u64,
    duration_ms: u64,
) -> ActivityLogEntry {
    ActivityLogEntry {
        id: uuid::Uuid::new_v4().to_string(),
        timestamp: Utc::now().to_rfc3339(),
        action: action.to_string(),
        title,
        status: status.to_string(),
        details,
        bytes_processed,
        duration_ms,
    }
}

fn emit_move_progress(
    app: Option<&tauri::AppHandle>,
    job_id: &str,
    stage: &str,
    current_item: Option<String>,
    percent: f64,
    processed_bytes: u64,
    total_bytes: u64,
    elapsed_secs: f64,
    done: bool,
    cancelled: bool,
    error: Option<String>,
) {
    let Some(app_handle) = app else {
        return;
    };
    let speed_mbps = if elapsed_secs > 0.05 && processed_bytes > 0 {
        (processed_bytes as f64 / (1024.0 * 1024.0)) / elapsed_secs
    } else {
        0.0
    };
    let eta_seconds = if !done && speed_mbps > 0.01 && total_bytes > processed_bytes {
        let remaining_mb = (total_bytes - processed_bytes) as f64 / (1024.0 * 1024.0);
        Some((remaining_mb / speed_mbps).ceil() as u64)
    } else {
        None
    };

    emit_job_progress(
        app_handle,
        JobProgressEvent {
            job_id: job_id.to_string(),
            job_type: "move".to_string(),
            stage: stage.to_string(),
            current_block: None,
            current_item,
            percent: percent.clamp(0.0, 100.0),
            processed_bytes,
            compressed_bytes: None,
            total_bytes,
            speed_mbps,
            compression_ratio: None,
            eta_seconds,
            done,
            cancelled,
            error,
            paused: false,
            priority: None,
            allocated_workers: None,
            compute_backend: None,
            compression_policy: None,
            compression_level: None,
            package_name: None,
        },
    );
}

fn check_locking_processes_sync(
    paths: &[String],
) -> Result<Vec<crate::models::LockingProcessInfo>, String> {
    let owned = paths.to_vec();
    std::thread::spawn(move || {
        tauri::async_runtime::block_on(crate::process_guard::check_locking_processes(owned))
    })
    .join()
    .map_err(|_| "Process guard worker thread panicked.".to_string())?
}

#[cfg(target_os = "windows")]
fn get_free_bytes_for_target(target_path: &Path) -> Option<u64> {
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;

    let mut probe = Some(target_path);
    let mut existing_ancestor: Option<PathBuf> = None;
    while let Some(p) = probe {
        if p.exists() {
            existing_ancestor = Some(p.to_path_buf());
            break;
        }
        probe = p.parent();
    }

    let check_path = if let Some(anc) = existing_ancestor {
        anc
    } else {
        let raw = target_path.to_string_lossy();
        let trimmed = raw.trim();
        if trimmed.len() >= 2 && trimmed.as_bytes()[1] == b':' {
            let letter = trimmed.chars().next()?.to_ascii_uppercase();
            PathBuf::from(format!("{}:\\", letter))
        } else {
            return None;
        }
    };

    let wide: Vec<u16> = check_path
        .to_string_lossy()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let mut free_available: u64 = 0;
    let mut total_bytes: u64 = 0;
    let mut total_free: u64 = 0;

    let ok = unsafe {
        GetDiskFreeSpaceExW(
            PCWSTR(wide.as_ptr()),
            Some(&mut free_available),
            Some(&mut total_bytes),
            Some(&mut total_free),
        )
        .is_ok()
    };

    if ok {
        return Some(free_available);
    }

    // Fallback to desktop::get_system_drives
    let raw = target_path.to_string_lossy();
    let target_drive = raw.trim().get(0..2)?.to_ascii_uppercase();
    if let Ok(drives) = crate::desktop::get_system_drives() {
        for d in drives {
            if d.letter.eq_ignore_ascii_case(&target_drive) {
                return Some(d.free_bytes);
            }
        }
    }
    None
}

#[cfg(not(target_os = "windows"))]
fn get_free_bytes_for_target(_target_path: &Path) -> Option<u64> {
    None
}

/// Removes a file, directory, or junction safely without following reparse points and
/// clears Windows read-only attributes if needed (e.g. `.git` pack files).
pub(crate) fn remove_path_robust(path: &Path) -> Result<(), String> {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return Ok(());
    };

    if meta.file_type().is_symlink() {
        #[cfg(target_os = "windows")]
        {
            if fs::remove_dir(path).is_ok() {
                return Ok(());
            }
        }
        return fs::remove_file(path)
            .or_else(|_| fs::remove_dir(path))
            .map_err(|e| format_io_err(&format!("Failed to remove link '{}'", path.display()), e));
    }

    if meta.is_file() {
        if meta.permissions().readonly() {
            let mut perms = meta.permissions();
            perms.set_readonly(false);
            let _ = fs::set_permissions(path, perms);
        }
        return fs::remove_file(path)
            .map_err(|e| format_io_err(&format!("Failed to remove file '{}'", path.display()), e));
    }

    if fs::remove_dir_all(path).is_ok() {
        return Ok(());
    }

    // Clear read-only flags bottom-up (never following symlinks/junctions) and retry.
    let mut entries: Vec<(PathBuf, bool)> = Vec::new();
    for entry in WalkDir::new(path).follow_links(false).into_iter().flatten() {
        let p = entry.path().to_path_buf();
        let is_dir = entry.file_type().is_dir() && !entry.file_type().is_symlink();
        if let Ok(m) = fs::symlink_metadata(&p) {
            if m.permissions().readonly() {
                let mut perms = m.permissions();
                perms.set_readonly(false);
                let _ = fs::set_permissions(&p, perms);
            }
        }
        entries.push((p, is_dir));
    }

    for (p, is_dir) in entries.into_iter().rev() {
        if is_dir {
            let _ = fs::remove_dir(&p);
        } else if fs::symlink_metadata(&p)
            .map(|m| m.file_type().is_symlink())
            .unwrap_or(false)
        {
            let _ = fs::remove_dir(&p).or_else(|_| fs::remove_file(&p));
        } else {
            let _ = fs::remove_file(&p);
        }
    }

    if path.exists() {
        fs::remove_dir_all(path)
            .map_err(|e| format_io_err(&format!("Failed to remove directory '{}'", path.display()), e))?;
    }
    Ok(())
}

fn copy_file_verified_sha256<F>(
    src: &Path,
    dst: &Path,
    cancel_flag: Option<&Arc<AtomicBool>>,
    mut on_chunk: F,
) -> Result<u64, String>
where
    F: FnMut(u64, bool),
{
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent).map_err(|e| {
            format_io_err(
                &format!("Failed to create parent directory '{}'", parent.display()),
                e,
            )
        })?;
    }

    let mut reader = File::open(src)
        .map_err(|e| format_io_err(&format!("Failed to open source file '{}'", src.display()), e))?;
    let mut writer = File::create(dst)
        .map_err(|e| format_io_err(&format!("Failed to create target file '{}'", dst.display()), e))?;

    let mut src_hasher = Sha256::new();
    let mut buf = vec![0u8; COPY_BUF_SIZE];
    let mut bytes_copied: u64 = 0;

    loop {
        if is_cancelled(cancel_flag) {
            drop(writer);
            let _ = fs::remove_file(dst);
            return Err("Move cancelled by user.".to_string());
        }
        let n = reader
            .read(&mut buf)
            .map_err(|e| format!("Failed reading '{}': {}", src.display(), e))?;
        if n == 0 {
            break;
        }
        src_hasher.update(&buf[..n]);
        writer
            .write_all(&buf[..n])
            .map_err(|e| format!("Failed writing '{}': {}", dst.display(), e))?;
        bytes_copied += n as u64;
        on_chunk(bytes_copied, false);
    }

    writer
        .flush()
        .map_err(|e| format!("Failed flushing '{}': {}", dst.display(), e))?;
    drop(writer);

    // Re-read target file to compute SHA-256 and confirm exact byte integrity on target drive
    let mut verify_reader = File::open(dst)
        .map_err(|e| format!("Failed to reopen target file '{}': {}", dst.display(), e))?;
    let mut dst_hasher = Sha256::new();
    let mut verified_bytes: u64 = 0;
    loop {
        if is_cancelled(cancel_flag) {
            drop(verify_reader);
            let _ = fs::remove_file(dst);
            return Err("Move cancelled by user.".to_string());
        }
        let n = verify_reader
            .read(&mut buf)
            .map_err(|e| format!("Failed reading target file '{}' for SHA-256 verify: {}", dst.display(), e))?;
        if n == 0 {
            break;
        }
        dst_hasher.update(&buf[..n]);
        verified_bytes += n as u64;
        on_chunk(verified_bytes, true);
    }

    let src_digest = src_hasher.finalize();
    let dst_digest = dst_hasher.finalize();
    if src_digest != dst_digest {
        return Err(format!(
            "SHA-256 integrity verification mismatch after copying '{}'",
            dst.display()
        ));
    }

    Ok(bytes_copied)
}

pub fn create_ntfs_junction(source_link: &Path, target_dir: &Path) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;

        let link_str = source_link.to_string_lossy().replace('/', "\\");
        let target_str = target_dir.to_string_lossy().replace('/', "\\");

        if link_str.contains('"')
            || target_str.contains('"')
            || link_str.contains('\n')
            || link_str.contains('\r')
            || target_str.contains('\n')
            || target_str.contains('\r')
        {
            return Err("Invalid quote or newline character in junction path.".to_string());
        }

        let raw_args = format!("/C mklink /J \"{}\" \"{}\"", link_str, target_str);
        let output = std::process::Command::new("cmd")
            .raw_arg(&raw_args)
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|e| format!("Failed to execute mklink /J: {}", e))?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
            let msg = if !stderr.is_empty() { stderr } else { stdout };
            return Err(tag_admin_required_if_denied(format!(
                "mklink /J failed (code {:?}): {}",
                output.status.code(),
                msg
            )));
        }

        if fs::symlink_metadata(source_link).is_err() {
            return Err(format!(
                "NTFS junction was not created at '{}'",
                source_link.display()
            ));
        }
        Ok(())
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = (source_link, target_dir);
        Err("NTFS junctions are only supported on Windows.".to_string())
    }
}

fn parse_registry_hive_and_path(raw: &str) -> Option<(String, String)> {
    let cleaned = raw.trim().replace('/', "\\");
    let (hive_raw, sub) = cleaned.split_once('\\')?;
    let hive = match hive_raw.to_ascii_uppercase().as_str() {
        "HKCU" | "HKEY_CURRENT_USER" => "HKCU",
        "HKLM" | "HKEY_LOCAL_MACHINE" => "HKLM",
        "HKU" | "HKEY_USERS" => "HKU",
        "HKCR" | "HKEY_CLASSES_ROOT" => "HKCR",
        "HKCC" | "HKEY_CURRENT_CONFIG" => "HKCC",
        _ => return None,
    };
    let sub_trimmed = sub.trim_start_matches('\\');
    if sub_trimmed.is_empty() {
        return None;
    }
    Some((hive.to_string(), sub_trimmed.to_string()))
}

fn is_path_boundary_char(ch: char) -> bool {
    matches!(
        ch,
        '\\' | '/' | '"' | '\'' | ';' | ',' | ' ' | '\t' | '\r' | '\n' | ')' | ']' | '}'
    )
}

/// Case-insensitive path replacement respecting Windows path boundaries, handling
/// standard backslashes, forward slashes, and JSON-escaped double backslashes.
fn replace_path_case_insensitive(input: &str, old_path: &str, new_path: &str) -> (String, bool) {
    let old_bs = old_path.trim().replace('/', "\\");
    let new_bs = new_path.trim().replace('/', "\\");
    if old_bs.is_empty() {
        return (input.to_string(), false);
    }

    let variants = [
        (old_bs.clone(), new_bs.clone()),
        (old_bs.replace('\\', "/"), new_bs.replace('\\', "/")),
        (old_bs.replace('\\', "\\\\"), new_bs.replace('\\', "\\\\")),
    ];

    let mut current = input.to_string();
    let mut any_changed = false;

    for (needle, replacement) in variants {
        if needle.is_empty() || needle.eq_ignore_ascii_case(&replacement) {
            continue;
        }
        let haystack_lower = current.to_ascii_lowercase();
        let needle_lower = needle.to_ascii_lowercase();
        if !haystack_lower.contains(&needle_lower) {
            continue;
        }

        let mut out = String::with_capacity(current.len());
        let mut cursor = 0usize;
        let mut replaced_this = false;

        while cursor < current.len() {
            if let Some(rel_idx) = haystack_lower[cursor..].find(&needle_lower) {
                let start = cursor + rel_idx;
                let end = start + needle.len();
                let before_ok = start == 0
                    || current[..start]
                        .chars()
                        .next_back()
                        .map(is_path_boundary_char)
                        .unwrap_or(true);
                let after_ok = end == current.len()
                    || current[end..]
                        .chars()
                        .next()
                        .map(is_path_boundary_char)
                        .unwrap_or(true);

                if before_ok && after_ok {
                    out.push_str(&current[cursor..start]);
                    out.push_str(&replacement);
                    cursor = end;
                    replaced_this = true;
                    continue;
                }
                // Not a boundary match; advance safely by one char.
                let next_char_len = current[start..]
                    .chars()
                    .next()
                    .map(|c| c.len_utf8())
                    .unwrap_or(1);
                out.push_str(&current[cursor..start + next_char_len]);
                cursor = start + next_char_len;
            } else {
                out.push_str(&current[cursor..]);
                break;
            }
        }

        if replaced_this {
            current = out;
            any_changed = true;
        }
    }

    (current, any_changed)
}

#[cfg(target_os = "windows")]
fn open_predef_hive(hive: &str) -> Option<winreg::RegKey> {
    use winreg::enums::*;
    use winreg::RegKey;
    match hive {
        "HKCU" => Some(RegKey::predef(HKEY_CURRENT_USER)),
        "HKLM" => Some(RegKey::predef(HKEY_LOCAL_MACHINE)),
        "HKU" => Some(RegKey::predef(HKEY_USERS)),
        "HKCR" => Some(RegKey::predef(HKEY_CLASSES_ROOT)),
        "HKCC" => Some(RegKey::predef(HKEY_CURRENT_CONFIG)),
        _ => None,
    }
}

#[cfg(target_os = "windows")]
fn remap_registry_key_recursive(
    key: &winreg::RegKey,
    old_path: &str,
    new_path: &str,
) -> Result<usize, String> {
    use winreg::enums::*;
    use winreg::RegValue;

    let mut updated_count = 0usize;
    let value_items: Vec<(String, RegValue)> = key
        .enum_values()
        .filter_map(|res| res.ok())
        .collect();

    for (name, val) in value_items {
        match val.vtype {
            REG_SZ | REG_EXPAND_SZ => {
                if let Ok(existing_str) = key.get_value::<String, _>(&name) {
                    let (replaced, changed) =
                        replace_path_case_insensitive(&existing_str, old_path, new_path);
                    if changed {
                        let bytes: Vec<u8> = replaced
                            .encode_utf16()
                            .chain(std::iter::once(0))
                            .flat_map(|u| u.to_le_bytes())
                            .collect();
                        let new_reg_val = RegValue {
                            vtype: val.vtype,
                            bytes: std::borrow::Cow::Owned(bytes),
                        };
                        key.set_raw_value(&name, &new_reg_val).map_err(|e| {
                            format_reg_io_err_mover(&format!("Failed to update registry value '{}'", name), e)
                        })?;
                        updated_count += 1;
                    }
                }
            }
            REG_MULTI_SZ => {
                if let Ok(existing_vec) = key.get_value::<Vec<String>, _>(&name) {
                    let mut any_changed = false;
                    let mut new_vec = Vec::with_capacity(existing_vec.len());
                    for item in existing_vec {
                        let (replaced, changed) =
                            replace_path_case_insensitive(&item, old_path, new_path);
                        if changed {
                            any_changed = true;
                        }
                        new_vec.push(replaced);
                    }
                    if any_changed {
                        key.set_value(&name, &new_vec).map_err(|e| {
                            format_reg_io_err_mover(
                                &format!("Failed to update multi-string registry value '{}'", name),
                                e,
                            )
                        })?;
                        updated_count += 1;
                    }
                }
            }
            _ => {}
        }
    }

    let subkey_names: Vec<String> = key.enum_keys().filter_map(|res| res.ok()).collect();
    for sub_name in subkey_names {
        let sub_key = key
            .open_subkey_with_flags(&sub_name, KEY_READ | KEY_WRITE)
            .map_err(|e| {
                format_reg_io_err_mover(&format!("Failed to open subkey '{}' for writing", sub_name), e)
            })?;
        updated_count += remap_registry_key_recursive(&sub_key, old_path, new_path)?;
    }

    Ok(updated_count)
}

#[cfg(target_os = "windows")]
fn format_reg_io_err_mover(context: &str, err: std::io::Error) -> String {
    format_io_err(context, err)
}

#[cfg(target_os = "windows")]
fn registry_key_exists(hive: &str, key_path: &str) -> bool {
    use winreg::enums::KEY_READ;
    open_predef_hive(hive)
        .and_then(|root| root.open_subkey_with_flags(key_path, KEY_READ).ok())
        .is_some()
}

#[cfg(not(target_os = "windows"))]
fn registry_key_exists(_hive: &str, _key_path: &str) -> bool {
    false
}

struct RemapRollbackState {
    env_backups: Vec<(String, String, String)>,
    reg_backups: Vec<crate::discovery::registry::RegistryKeyDump>,
}

impl RemapRollbackState {
    fn new() -> Self {
        Self {
            env_backups: Vec::new(),
            reg_backups: Vec::new(),
        }
    }

    fn rollback(&self) {
        if !self.env_backups.is_empty() {
            for (scope, name, old_value) in self.env_backups.iter().rev() {
                let _ = crate::discovery::registry::write_env_var(scope, name, old_value);
            }
            crate::discovery::registry::broadcast_env_change();
        }
        for dump in self.reg_backups.iter().rev() {
            let _ = crate::discovery::registry::import_registry_subtree(dump, &[]);
        }
    }
}

fn apply_remap_strategy(
    config: &MoveLocalConfig,
    source_clean: &str,
    target_clean: &str,
) -> Result<RemapRollbackState, String> {
    let mut state = RemapRollbackState::new();

    if !config.env_var_names.is_empty() {
        let current_envs = crate::discovery::registry::read_env_vars();
        let mut env_changed = false;
        let mut env_backed_up = false;

        for env_name in &config.env_var_names {
            let trimmed = env_name.trim();
            if trimmed.is_empty() {
                continue;
            }
            for entry in current_envs
                .iter()
                .filter(|e| e.name.eq_ignore_ascii_case(trimmed))
            {
                let (replaced, changed) =
                    replace_path_case_insensitive(&entry.value, source_clean, target_clean);
                let new_val = if changed {
                    if entry.is_path_list || entry.name.eq_ignore_ascii_case("PATH") {
                        crate::safety::deduplicate_and_sanitize_path(&replaced, 32_760)
                    } else {
                        replaced
                    }
                } else if !entry.is_path_list
                    && !crate::discovery::registry::is_protected_env_var(&entry.name)
                {
                    // For dedicated root variables (e.g. PUB_CACHE / CARGO_HOME), update directly if requested.
                    target_clean.to_string()
                } else {
                    continue;
                };

                if new_val != entry.value {
                    if !env_backed_up {
                        let reason = format!(
                            "before_move:{}",
                            config.app_id.as_deref().unwrap_or("app")
                        );
                        let _ = crate::safety::backup_env_vars(&reason);
                        env_backed_up = true;
                    }
                    state.env_backups.push((
                        entry.scope.clone(),
                        entry.name.clone(),
                        entry.value.clone(),
                    ));
                    if let Err(e) = crate::discovery::registry::write_env_var(
                        &entry.scope,
                        &entry.name,
                        &new_val,
                    ) {
                        state.rollback();
                        return Err(tag_admin_required_if_denied(format!(
                            "Failed to update environment variable '{}': {}",
                            entry.name, e
                        )));
                    }
                    env_changed = true;
                }
            }
        }

        if env_changed {
            crate::discovery::registry::broadcast_env_change();
        }
    }

    #[cfg(target_os = "windows")]
    if !config.registry_keys.is_empty() {
        use winreg::enums::{KEY_READ, KEY_WRITE};

        for raw_key in &config.registry_keys {
            let Some((hive, key_path)) = parse_registry_hive_and_path(raw_key) else {
                continue;
            };
            if !registry_key_exists(&hive, &key_path) {
                continue;
            }
            match crate::discovery::registry::export_registry_subtree(&hive, &key_path) {
                Ok(dump) => state.reg_backups.push(dump),
                Err(e) => {
                    state.rollback();
                    return Err(format!(
                        "Failed to backup registry key '{}\\{}' before remap: {}",
                        hive, key_path, e
                    ));
                }
            }

            let Some(root) = open_predef_hive(&hive) else {
                state.rollback();
                return Err(format!("Unsupported registry hive '{}'", hive));
            };

            let key = match root.open_subkey_with_flags(&key_path, KEY_READ | KEY_WRITE) {
                Ok(k) => k,
                Err(e) => {
                    state.rollback();
                    return Err(format_io_err(
                        &format!("Failed to open registry key '{}\\{}' for writing", hive, key_path),
                        e,
                    ));
                }
            };

            if let Err(e) = remap_registry_key_recursive(&key, source_clean, target_clean) {
                state.rollback();
                return Err(e);
            }
        }
    }

    Ok(state)
}

fn strip_win_verbatim(p: &Path) -> PathBuf {
    let s = p.to_string_lossy();
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{}", rest))
    } else if let Some(rest) = s.strip_prefix(r"\\?\") {
        PathBuf::from(rest)
    } else if let Some(rest) = s.strip_prefix(r"\??\") {
        PathBuf::from(rest)
    } else {
        p.to_path_buf()
    }
}

fn normalize_lexical_path(path: &Path) -> PathBuf {
    use std::path::Component;
    let stripped = strip_win_verbatim(path);
    let mut stack: Vec<Component<'_>> = Vec::new();
    for comp in stripped.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                if matches!(stack.last(), Some(Component::Normal(_))) {
                    stack.pop();
                } else if !matches!(
                    stack.last(),
                    Some(Component::RootDir) | Some(Component::Prefix(_))
                ) {
                    stack.push(comp);
                }
            }
            _ => stack.push(comp),
        }
    }
    let mut out = PathBuf::new();
    for comp in stack {
        out.push(comp.as_os_str());
    }
    out
}

fn compute_relative_path(from_dir: &Path, to_path: &Path) -> PathBuf {
    use std::path::Component;
    let from_norm = normalize_lexical_path(from_dir);
    let to_norm = normalize_lexical_path(to_path);
    let from_comps: Vec<Component<'_>> = from_norm.components().collect();
    let to_comps: Vec<Component<'_>> = to_norm.components().collect();

    let mut common = 0usize;
    while common < from_comps.len() && common < to_comps.len() {
        let a = from_comps[common].as_os_str().to_string_lossy();
        let b = to_comps[common].as_os_str().to_string_lossy();
        if a.eq_ignore_ascii_case(&b) {
            common += 1;
        } else {
            break;
        }
    }

    if common == 0 {
        return to_norm;
    }

    let mut rel = PathBuf::new();
    for _ in common..from_comps.len() {
        rel.push("..");
    }
    for comp in &to_comps[common..] {
        rel.push(comp.as_os_str());
    }
    if rel.as_os_str().is_empty() {
        PathBuf::from(".")
    } else {
        rel
    }
}

fn strip_prefix_case_insensitive(base: &Path, candidate: &Path) -> Option<PathBuf> {
    use std::path::Component;
    let base_norm = normalize_lexical_path(base);
    let cand_norm = normalize_lexical_path(candidate);
    let base_comps: Vec<Component<'_>> = base_norm.components().collect();
    let cand_comps: Vec<Component<'_>> = cand_norm.components().collect();

    if base_comps.is_empty() || cand_comps.len() < base_comps.len() {
        return None;
    }
    for (b, c) in base_comps.iter().zip(cand_comps.iter()) {
        let bs = b.as_os_str().to_string_lossy();
        let cs = c.as_os_str().to_string_lossy();
        if !bs.eq_ignore_ascii_case(&cs) {
            return None;
        }
    }
    let mut rel = PathBuf::new();
    for comp in &cand_comps[base_comps.len()..] {
        rel.push(comp.as_os_str());
    }
    Some(rel)
}

fn extract_rel_within_root(src_root: &Path, resolved_target: &Path) -> Option<PathBuf> {
    if let Some(rel) = strip_prefix_case_insensitive(src_root, resolved_target) {
        return Some(rel);
    }
    if let (Ok(canon_root), Ok(canon_target)) =
        (fs::canonicalize(src_root), fs::canonicalize(resolved_target))
    {
        if let Some(rel) = strip_prefix_case_insensitive(&canon_root, &canon_target) {
            return Some(rel);
        }
    }
    None
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum RelocatedLinkTarget {
    Relative(PathBuf),
    Absolute(PathBuf),
}

#[derive(Debug, Clone)]
struct PlannedLink {
    rel_path: PathBuf,
    is_dir: bool,
    target: RelocatedLinkTarget,
    abs_fallback_dir_target: Option<PathBuf>,
}

fn is_reparse_entry_dir(entry_path: &Path, meta: &fs::Metadata) -> bool {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;
        if (meta.file_attributes() & FILE_ATTRIBUTE_DIRECTORY) != 0 {
            return true;
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = meta;

    fs::metadata(entry_path).map(|m| m.is_dir()).unwrap_or(false)
}

fn plan_relocated_link(
    src_root: &Path,
    dst_root: &Path,
    entry_path: &Path,
    rel_path: &Path,
    is_dir: bool,
    raw_target: &Path,
) -> PlannedLink {
    let was_relative = !raw_target.is_absolute() && !raw_target.has_root();
    let resolved_src_target = if was_relative {
        let parent = entry_path.parent().unwrap_or(src_root);
        normalize_lexical_path(&parent.join(raw_target))
    } else {
        normalize_lexical_path(&strip_win_verbatim(raw_target))
    };

    if let Some(target_rel) = extract_rel_within_root(src_root, &resolved_src_target) {
        let dst_abs_target = if target_rel.as_os_str().is_empty() {
            dst_root.to_path_buf()
        } else {
            dst_root.join(&target_rel)
        };
        if was_relative {
            let dst_link = dst_root.join(rel_path);
            let dst_link_parent = dst_link
                .parent()
                .map(|p| p.to_path_buf())
                .unwrap_or_else(|| dst_root.to_path_buf());
            let rel_target = compute_relative_path(&dst_link_parent, &dst_abs_target);
            PlannedLink {
                rel_path: rel_path.to_path_buf(),
                is_dir,
                target: RelocatedLinkTarget::Relative(rel_target),
                abs_fallback_dir_target: if is_dir { Some(dst_abs_target) } else { None },
            }
        } else {
            PlannedLink {
                rel_path: rel_path.to_path_buf(),
                is_dir,
                target: RelocatedLinkTarget::Absolute(dst_abs_target.clone()),
                abs_fallback_dir_target: if is_dir { Some(dst_abs_target) } else { None },
            }
        }
    } else {
        PlannedLink {
            rel_path: rel_path.to_path_buf(),
            is_dir,
            target: RelocatedLinkTarget::Absolute(resolved_src_target.clone()),
            abs_fallback_dir_target: if is_dir {
                Some(resolved_src_target)
            } else {
                None
            },
        }
    }
}

fn recreate_relocated_link(dst_root: &Path, planned: &PlannedLink) -> Result<(), String> {
    let dst_link = dst_root.join(&planned.rel_path);
    if let Some(parent) = dst_link.parent() {
        fs::create_dir_all(parent).map_err(|e| {
            format_io_err(
                &format!(
                    "Failed to create parent directory '{}' for symlink",
                    parent.display()
                ),
                e,
            )
        })?;
    }

    #[cfg(target_os = "windows")]
    {
        if planned.is_dir {
            match &planned.target {
                RelocatedLinkTarget::Relative(rel_target) => {
                    match std::os::windows::fs::symlink_dir(rel_target, &dst_link) {
                        Ok(()) => Ok(()),
                        Err(e) => {
                            if is_permission_denied_io(&e) {
                                if let Some(ref abs_dir) = planned.abs_fallback_dir_target {
                                    if abs_dir.is_dir() {
                                        return create_ntfs_junction(&dst_link, abs_dir);
                                    }
                                }
                            }
                            Err(format_io_err(
                                &format!(
                                    "Failed to recreate directory symlink '{}' -> '{}'",
                                    dst_link.display(),
                                    rel_target.display()
                                ),
                                e,
                            ))
                        }
                    }
                }
                RelocatedLinkTarget::Absolute(abs_target) => {
                    match create_ntfs_junction(&dst_link, abs_target) {
                        Ok(()) => Ok(()),
                        Err(j_err) => {
                            std::os::windows::fs::symlink_dir(abs_target, &dst_link).map_err(|s_err| {
                                tag_admin_required_if_denied(format!(
                                    "Failed to recreate directory link '{}' -> '{}': junction error ({}); symlink error ({})",
                                    dst_link.display(),
                                    abs_target.display(),
                                    j_err,
                                    s_err
                                ))
                            })
                        }
                    }
                }
            }
        } else {
            let target_path = match &planned.target {
                RelocatedLinkTarget::Relative(p) | RelocatedLinkTarget::Absolute(p) => p,
            };
            std::os::windows::fs::symlink_file(target_path, &dst_link).map_err(|e| {
                format_io_err(
                    &format!(
                        "Failed to recreate file symlink '{}' -> '{}'",
                        dst_link.display(),
                        target_path.display()
                    ),
                    e,
                )
            })
        }
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = (dst_root, planned);
        Err("Symlink relocation is only supported on Windows.".to_string())
    }
}

fn move_local_app_sync_inner(
    config: &MoveLocalConfig,
    app: Option<&tauri::AppHandle>,
    cancel_flag: Option<&Arc<AtomicBool>>,
    job_id: &str,
    post_rename_hook: Option<&dyn Fn() -> Result<(), String>>,
) -> Result<MoveLocalResult, String> {
    let started = Instant::now();
    let src_clean = config.source_path.trim().replace('/', "\\");
    let dst_clean = config.target_path.trim().replace('/', "\\");

    if src_clean.is_empty() || dst_clean.is_empty() {
        return Err("Source path and target path must both be provided.".to_string());
    }

    // Refuse Microsoft Store / MSIX WindowsApps packages upfront (TrustedInstaller ACLs).
    let src_lower = normalize_win_path(&src_clean);
    if src_lower.contains(r"\program files\windowsapps")
        || src_lower.ends_with(r"\windowsapps")
        || src_lower.contains(r"\windowsapps\")
    {
        return Err(format!(
            "[WINDOWS_APPS_PROTECTED] Cannot relocate Microsoft Store / MSIX package '{}' via NTFS Junction because WindowsApps uses TrustedInstaller ACLs.",
            src_clean
        ));
    }

    let src_path = Path::new(&src_clean);
    let dst_path = Path::new(&dst_clean);

    let src_meta = fs::symlink_metadata(src_path).map_err(|e| {
        format_io_err(&format!("Source path '{}' is not accessible", src_clean), e)
    })?;
    if src_meta.file_type().is_symlink() {
        return Err(format!(
            "Source path '{}' is already a junction or symbolic link.",
            src_clean
        ));
    }
    if !src_meta.is_dir() {
        return Err(format!(
            "Source path '{}' must be an existing directory.",
            src_clean
        ));
    }

    // Refuse moving unsafe root/OS/system directories (or CloneBox itself).
    if !crate::safety::is_safe_delete_root(src_path) {
        return Err(format!(
            "[UNSAFE_MOVE_ROOT] Refusing to move protected or root directory '{}'. Select a specific app folder instead.",
            src_clean
        ));
    }
    let dir_name_guess = src_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or_default();
    let protection_verdict = crate::safety::is_system_protected_app(
        dir_name_guess,
        "",
        &src_clean,
        "",
        None,
        false,
        None,
    );
    if protection_verdict.protected {
        return Err(format!(
            "[SYSTEM_PROTECTED_APP] Refusing to move protected system/critical directory '{}': {}",
            src_clean,
            protection_verdict
                .reason_en
                .as_deref()
                .unwrap_or("Protected Windows or critical app")
        ));
    }

    if is_sub_or_equal_path(&src_clean, &dst_clean) {
        return Err(
            "Target path cannot be identical to or nested inside the source path (or vice versa)."
                .to_string(),
        );
    }

    if dst_path.exists() {
        if dst_path.is_file() {
            return Err(format!(
                "Target path '{}' already exists as a file.",
                dst_clean
            ));
        }
        let has_entries = fs::read_dir(dst_path)
            .map(|mut rd| rd.next().is_some())
            .unwrap_or(true);
        if has_entries {
            return Err(format!(
                "Target directory '{}' already exists and is not empty.",
                dst_clean
            ));
        }
    }

    // 0. Zero-waste preflight checks (NTFS filesystem, HKLM admin, parent/target write ACL)
    if config.strategy == MoveStrategy::Junction {
        if let Some(src_drv) = crate::models::extract_drive_prefix(&src_clean) {
            if let Ok(drives) = crate::desktop::get_system_drives() {
                if let Some(info) = drives
                    .iter()
                    .find(|d| d.letter.to_ascii_uppercase().starts_with(&src_drv))
                {
                    if !info.file_system.is_empty()
                        && !info.file_system.eq_ignore_ascii_case("NTFS")
                    {
                        return Err(format!(
                            "[NTFS_REQUIRED] Source drive '{}' uses '{}' filesystem. NTFS Junction requires an NTFS drive.",
                            src_drv, info.file_system
                        ));
                    }
                }
            }
        }
    }

    if config.strategy == MoveStrategy::Remap && !crate::desktop::is_running_as_admin() {
        let needs_hklm = config.registry_keys.iter().any(|k| {
            let up = k.trim().to_ascii_uppercase();
            up.starts_with("HKLM\\") || up.starts_with("HKEY_LOCAL_MACHINE\\")
        });
        if needs_hklm {
            return Err(
                "[ADMIN_REQUIRED] Updating HKLM registry keys requires Administrator privileges. Restart CloneBox as Administrator before moving."
                    .to_string(),
            );
        }
    }

    let probe_dir_writable = |dir: &Path| -> Result<(), std::io::Error> {
        let probe = dir.join(format!(".clonebox_perm_probe_{}", uuid::Uuid::new_v4()));
        let f = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&probe)?;
        drop(f);
        let _ = fs::remove_file(&probe);
        Ok(())
    };

    if let Some(src_parent) = src_path.parent() {
        if src_parent.exists() {
            if let Err(e) = probe_dir_writable(src_parent) {
                if is_permission_denied_io(&e) {
                    return Err(format!(
                        "[ADMIN_REQUIRED] No write permission in source parent folder '{}' ({}). Restart CloneBox as Administrator before moving.",
                        src_parent.display(),
                        e
                    ));
                }
            }
        }
    }
    if dst_path.exists() {
        if let Err(e) = probe_dir_writable(dst_path) {
            if is_permission_denied_io(&e) {
                return Err(format!(
                    "[ADMIN_REQUIRED] No write permission in target folder '{}' ({}). Choose another target or restart CloneBox as Administrator.",
                    dst_path.display(),
                    e
                ));
            }
        }
    } else if let Some(dst_parent) = dst_path.parent() {
        if dst_parent.exists() {
            if let Err(e) = probe_dir_writable(dst_parent) {
                if is_permission_denied_io(&e) {
                    return Err(format!(
                        "[ADMIN_REQUIRED] No write permission in target parent folder '{}' ({}). Choose another target or restart CloneBox as Administrator.",
                        dst_parent.display(),
                        e
                    ));
                }
            }
        }
    }

    // 1. Check locking processes before touching files
    let locking = check_locking_processes_sync(&[src_clean.clone()])?;
    if !locking.is_empty() {
        let summary = locking
            .iter()
            .map(|p| format!("{} (PID {})", p.name, p.pid))
            .collect::<Vec<_>>()
            .join(", ");
        return Err(format!(
            "Source path is locked by running process(es): {}. Terminate them before moving.",
            summary
        ));
    }

    // 2. Scan source tree (never follow junctions/symlinks, but record internal links for recreation)
    let mut dirs_to_create: Vec<PathBuf> = Vec::new();
    let mut files_to_copy: Vec<(PathBuf, PathBuf, u64)> = Vec::new();
    let mut links_to_recreate: Vec<PlannedLink> = Vec::new();
    let mut total_bytes: u64 = 0;

    for entry in WalkDir::new(src_path).follow_links(false).into_iter() {
        let entry = entry.map_err(|e| format!("Failed scanning '{}': {}", src_clean, e))?;
        let rel = entry
            .path()
            .strip_prefix(src_path)
            .map_err(|e| format!("Path strip error: {}", e))?
            .to_path_buf();

        if entry.file_type().is_symlink() {
            if !rel.as_os_str().is_empty() {
                if let Ok(raw_target) = fs::read_link(entry.path()) {
                    let is_dir = fs::symlink_metadata(entry.path())
                        .map(|m| is_reparse_entry_dir(entry.path(), &m))
                        .unwrap_or(false);
                    links_to_recreate.push(plan_relocated_link(
                        src_path,
                        dst_path,
                        entry.path(),
                        &rel,
                        is_dir,
                        &raw_target,
                    ));
                }
            }
            continue;
        }

        if entry.file_type().is_dir() {
            if !rel.as_os_str().is_empty() {
                dirs_to_create.push(rel);
            }
        } else if entry.file_type().is_file() {
            let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
            total_bytes += size;
            files_to_copy.push((entry.path().to_path_buf(), rel, size));
        }
    }

    // 3. Check target drive free space
    if let Some(free_bytes) = get_free_bytes_for_target(dst_path) {
        if free_bytes < total_bytes {
            return Err(format!(
                "Insufficient free space on target drive: required {} bytes, available {} bytes.",
                total_bytes, free_bytes
            ));
        }
    }

    emit_move_progress(
        app,
        job_id,
        "copying",
        Some(src_clean.clone()),
        0.0,
        0,
        total_bytes,
        0.0,
        false,
        false,
        None,
    );

    // 4. Create target directories and copy + SHA-256 verify all files
    let dst_existed_empty = dst_path.exists();
    if let Err(e) = fs::create_dir_all(dst_path) {
        return Err(format_io_err(
            &format!("Failed to create target directory '{}'", dst_clean),
            e,
        ));
    }

    for rel_dir in &dirs_to_create {
        if let Err(e) = fs::create_dir_all(dst_path.join(rel_dir)) {
            if !dst_existed_empty {
                let _ = remove_path_robust(dst_path);
            }
            return Err(format_io_err("Failed to create subdirectory", e));
        }
    }

    let mut processed_bytes: u64 = 0;
    let mut files_moved: u64 = 0;
    let mut last_emit = Instant::now();

    for (src_file, rel_path, _file_len) in &files_to_copy {
        if is_cancelled(cancel_flag) {
            let _ = remove_path_robust(dst_path);
            let duration_ms = started.elapsed().as_millis() as u64;
            emit_move_progress(
                app,
                job_id,
                "cancelled",
                Some(rel_path.to_string_lossy().to_string()),
                if total_bytes > 0 {
                    (processed_bytes as f64 / total_bytes as f64) * 90.0
                } else {
                    0.0
                },
                processed_bytes,
                total_bytes,
                started.elapsed().as_secs_f64(),
                true,
                true,
                Some("Move cancelled by user.".to_string()),
            );
            vault::append_activity_log_default(make_activity_entry(
                "move",
                format!("Move {}", src_clean),
                "cancelled",
                format!("Cancelled move from {} to {}", src_clean, dst_clean),
                processed_bytes,
                duration_ms,
            ));
            return Err("Move cancelled by user.".to_string());
        }

        let dst_file = dst_path.join(rel_path);
        let base_bytes = processed_bytes;
        let rel_label = rel_path.to_string_lossy().to_string();
        let copy_res = copy_file_verified_sha256(src_file, &dst_file, cancel_flag, |chunk_bytes, is_verify| {
            if last_emit.elapsed().as_millis() >= PROGRESS_EMIT_INTERVAL_MS {
                // Copy counts 0..72% weight of each file; SHA-256 re-read verify counts 72..90%.
                let effective_done = if is_verify {
                    base_bytes.saturating_add(
                        (_file_len.saturating_mul(72) / 100)
                            .saturating_add(chunk_bytes.saturating_mul(18) / 100),
                    )
                } else {
                    base_bytes.saturating_add(chunk_bytes.saturating_mul(72) / 100)
                };
                let pct = if total_bytes > 0 {
                    ((effective_done as f64 / total_bytes as f64) * 90.0).min(90.0)
                } else {
                    90.0
                };
                let stage = if is_verify { "verifying" } else { "copying" };
                emit_move_progress(
                    app,
                    job_id,
                    stage,
                    Some(rel_label.clone()),
                    pct,
                    base_bytes.saturating_add(if is_verify { *_file_len } else { chunk_bytes }),
                    total_bytes,
                    started.elapsed().as_secs_f64(),
                    false,
                    false,
                    None,
                );
                last_emit = Instant::now();
            }
        });
        match copy_res {
            Ok(copied) => {
                processed_bytes += copied;
                files_moved += 1;
                if last_emit.elapsed().as_millis() >= PROGRESS_EMIT_INTERVAL_MS {
                    let pct = if total_bytes > 0 {
                        (processed_bytes as f64 / total_bytes as f64) * 90.0
                    } else {
                        90.0
                    };
                    emit_move_progress(
                        app,
                        job_id,
                        "copying",
                        Some(rel_label),
                        pct,
                        processed_bytes,
                        total_bytes,
                        started.elapsed().as_secs_f64(),
                        false,
                        false,
                        None,
                    );
                    last_emit = Instant::now();
                }
            }
            Err(err_msg) if err_msg == "Move cancelled by user." => {
                let _ = remove_path_robust(dst_path);
                let duration_ms = started.elapsed().as_millis() as u64;
                emit_move_progress(
                    app,
                    job_id,
                    "cancelled",
                    Some(rel_label),
                    if total_bytes > 0 {
                        (processed_bytes as f64 / total_bytes as f64) * 90.0
                    } else {
                        0.0
                    },
                    processed_bytes,
                    total_bytes,
                    started.elapsed().as_secs_f64(),
                    true,
                    true,
                    Some(err_msg.clone()),
                );
                vault::append_activity_log_default(make_activity_entry(
                    "move",
                    format!("Move {}", src_clean),
                    "cancelled",
                    format!("Cancelled move from {} to {}", src_clean, dst_clean),
                    processed_bytes,
                    duration_ms,
                ));
                return Err(err_msg);
            }
            Err(err_msg) => {
                let _ = remove_path_robust(dst_path);
                let duration_ms = started.elapsed().as_millis() as u64;
                emit_move_progress(
                    app,
                    job_id,
                    "failed",
                    Some(rel_path.to_string_lossy().to_string()),
                    0.0,
                    processed_bytes,
                    total_bytes,
                    started.elapsed().as_secs_f64(),
                    true,
                    false,
                    Some(err_msg.clone()),
                );
                vault::append_activity_log_default(make_activity_entry(
                    "move",
                    format!("Move {}", src_clean),
                    "failed",
                    format!("Copy/SHA-256 verification failed: {}", err_msg),
                    processed_bytes,
                    duration_ms,
                ));
                return Err(err_msg);
            }
        }
    }

    // 4b. Recreate internal symlinks/junctions at target after directories & files exist
    for planned_link in &links_to_recreate {
        if is_cancelled(cancel_flag) {
            let _ = remove_path_robust(dst_path);
            return Err("Move cancelled by user.".to_string());
        }
        if let Err(err_msg) = recreate_relocated_link(dst_path, planned_link) {
            let _ = remove_path_robust(dst_path);
            let duration_ms = started.elapsed().as_millis() as u64;
            emit_move_progress(
                app,
                job_id,
                "failed",
                Some(planned_link.rel_path.to_string_lossy().to_string()),
                0.0,
                processed_bytes,
                total_bytes,
                started.elapsed().as_secs_f64(),
                true,
                false,
                Some(err_msg.clone()),
            );
            vault::append_activity_log_default(make_activity_entry(
                "move",
                format!("Move {}", src_clean),
                "failed",
                format!("Symlink/junction recreation failed: {}", err_msg),
                processed_bytes,
                duration_ms,
            ));
            return Err(err_msg);
        }
    }

    if is_cancelled(cancel_flag) {
        let _ = remove_path_robust(dst_path);
        return Err("Move cancelled by user.".to_string());
    }

    // 5. Rename source -> <source>.clonebox_bak_<ts>
    let ts_ms = Utc::now().timestamp_millis();
    let bak_path = PathBuf::from(format!("{}.clonebox_bak_{}", src_clean, ts_ms));
    if let Err(e) = fs::rename(src_path, &bak_path) {
        let _ = remove_path_robust(dst_path);
        let err_msg = if e.raw_os_error() == Some(32)
            || (crate::desktop::is_running_as_admin() && is_permission_denied_io(&e))
        {
            let lock_hint = check_locking_processes_sync(&[src_clean.clone()])
                .ok()
                .filter(|v| !v.is_empty())
                .map(|v| {
                    v.iter()
                        .map(|p| format!("{} (PID {})", p.name, p.pid))
                        .collect::<Vec<_>>()
                        .join(", ")
                });
            if let Some(procs) = lock_hint {
                format!(
                    "[LOCKED_BY_PROCESS] Failed to rename source folder '{}' because active process(es) are holding it open: {} ({})",
                    src_clean, procs, e
                )
            } else {
                format!(
                    "[LOCKED_BY_PROCESS] Failed to rename source folder '{}' ({}). A background process, service, or shell window may be holding an open handle to this folder.",
                    src_clean, e
                )
            }
        } else {
            format_io_err(
                &format!(
                    "Failed to rename source folder '{}' to backup before linking",
                    src_clean
                ),
                e,
            )
        };
        let duration_ms = started.elapsed().as_millis() as u64;
        emit_move_progress(
            app,
            job_id,
            "failed",
            Some(src_clean.clone()),
            90.0,
            processed_bytes,
            total_bytes,
            started.elapsed().as_secs_f64(),
            true,
            false,
            Some(err_msg.clone()),
        );
        vault::append_activity_log_default(make_activity_entry(
            "move",
            format!("Move {}", src_clean),
            "failed",
            err_msg.clone(),
            processed_bytes,
            duration_ms,
        ));
        return Err(err_msg);
    }

    // 6. Apply MoveStrategy (any error after rename triggers full rollback!)
    let stage_name = match config.strategy {
        MoveStrategy::Junction => "junction",
        MoveStrategy::Remap => "remapping",
    };
    emit_move_progress(
        app,
        job_id,
        stage_name,
        Some(src_clean.clone()),
        95.0,
        processed_bytes,
        total_bytes,
        started.elapsed().as_secs_f64(),
        false,
        false,
        None,
    );

    let mut remap_state: Option<RemapRollbackState> = None;
    let strategy_result: Result<(), String> = (|| {
        if let Some(hook) = post_rename_hook {
            hook()?;
        }
        match config.strategy {
            MoveStrategy::Junction => create_ntfs_junction(src_path, dst_path),
            MoveStrategy::Remap => {
                let state = apply_remap_strategy(config, &src_clean, &dst_clean)?;
                remap_state = Some(state);
                Ok(())
            }
        }
    })();

    if let Err(err_msg) = strategy_result {
        // Rollback everything cleanly
        if let Some(ref state) = remap_state {
            state.rollback();
        }
        if fs::symlink_metadata(src_path).is_ok() {
            let _ = remove_path_robust(src_path);
        }
        let restore_res = fs::rename(&bak_path, src_path);
        let _ = remove_path_robust(dst_path);

        let full_error = match restore_res {
            Ok(()) => err_msg,
            Err(re) => format!("{} (backup restore warning: {})", err_msg, re),
        };

        let duration_ms = started.elapsed().as_millis() as u64;
        emit_move_progress(
            app,
            job_id,
            "rolled_back",
            Some(src_clean.clone()),
            100.0,
            processed_bytes,
            total_bytes,
            started.elapsed().as_secs_f64(),
            true,
            false,
            Some(full_error.clone()),
        );
        vault::append_activity_log_default(make_activity_entry(
            "move",
            format!("Move {}", src_clean),
            "failed",
            format!("Rolled back after error: {}", full_error),
            0,
            duration_ms,
        ));

        return Ok(MoveLocalResult {
            success: false,
            source_path: src_clean,
            target_path: dst_clean,
            strategy: config.strategy,
            moved_bytes: 0,
            files_moved: 0,
            rolled_back: true,
            error: Some(full_error),
            duration_ms,
        });
    }

    // 7. Success: remove .clonebox_bak_<ts>
    let _ = remove_path_robust(&bak_path);
    let duration_ms = started.elapsed().as_millis() as u64;

    emit_move_progress(
        app,
        job_id,
        "completed",
        Some(dst_clean.clone()),
        100.0,
        total_bytes,
        total_bytes,
        started.elapsed().as_secs_f64(),
        true,
        false,
        None,
    );

    let strategy_label = match config.strategy {
        MoveStrategy::Junction => "NTFS Junction",
        MoveStrategy::Remap => "Registry/ENV Remap",
    };
    vault::append_activity_log_default(make_activity_entry(
        "move",
        format!("Move {} ({})", src_clean, strategy_label),
        "success",
        format!(
            "{} -> {} ({} files, {} bytes, strategy={})",
            src_clean, dst_clean, files_moved, processed_bytes, strategy_label
        ),
        processed_bytes,
        duration_ms,
    ));

    Ok(MoveLocalResult {
        success: true,
        source_path: src_clean,
        target_path: dst_clean,
        strategy: config.strategy,
        moved_bytes: processed_bytes,
        files_moved,
        rolled_back: false,
        error: None,
        duration_ms,
    })
}

pub fn move_local_app_sync(
    config: &MoveLocalConfig,
    app: Option<&tauri::AppHandle>,
    cancel_flag: Option<&Arc<AtomicBool>>,
) -> Result<MoveLocalResult, String> {
    let job_id = format!("move-{}", uuid::Uuid::new_v4());
    move_local_app_sync_inner(config, app, cancel_flag, &job_id, None)
}

#[tauri::command]
pub async fn move_local_app(
    app: tauri::AppHandle,
    jobs: tauri::State<'_, JobRegistry>,
    config: MoveLocalConfig,
) -> Result<MoveLocalResult, String> {
    let job_id = format!("move-{}", uuid::Uuid::new_v4());
    let cancel_flag = jobs.register(&job_id);
    let registry = jobs.inner().clone();
    let job_id_clone = job_id.clone();

    let res = tauri::async_runtime::spawn_blocking(move || {
        move_local_app_sync_inner(&config, Some(&app), Some(&cancel_flag), &job_id_clone, None)
    })
    .await;

    registry.finish(&job_id);

    res.map_err(|e| format!("Move task panicked: {}", e))?
}

fn sanitize_path_component(input: &str) -> String {
    let cleaned: String = input
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.is_empty() {
        "app".to_string()
    } else {
        cleaned
    }
}

fn measure_path_bytes(path: &Path) -> u64 {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return 0;
    };
    if meta.file_type().is_symlink() {
        return 0;
    }
    if meta.is_file() {
        return meta.len();
    }
    let mut total = 0u64;
    for entry in WalkDir::new(path).follow_links(false).into_iter().flatten() {
        if entry.file_type().is_file() && !entry.file_type().is_symlink() {
            total += entry.metadata().map(|m| m.len()).unwrap_or(0);
        }
    }
    total
}

fn collect_deduped_purge_paths(config: &PurgeConfig) -> Vec<String> {
    let mut raw_paths: Vec<String> = Vec::new();
    if let Some(ref loc) = config.install_location {
        let trimmed = loc.trim();
        if !trimmed.is_empty() {
            raw_paths.push(trimmed.to_string());
        }
    }
    for p in &config.memory_paths {
        let trimmed = p.trim();
        if !trimmed.is_empty() {
            raw_paths.push(trimmed.to_string());
        }
    }
    for p in &config.cache_paths {
        let trimmed = p.trim();
        if !trimmed.is_empty() {
            raw_paths.push(trimmed.to_string());
        }
    }

    let mut seen_paths = HashSet::new();
    let mut unique_paths: Vec<String> = Vec::new();
    for p in raw_paths {
        let key = normalize_win_path(&p);
        if !key.is_empty() && seen_paths.insert(key) {
            unique_paths.push(p.replace('/', "\\"));
        }
    }
    unique_paths
}

fn build_purge_footprint(
    config: &PurgeConfig,
    claimed_by_prev_apps: &mut Vec<String>,
    system_envs: &[EnvVarEntry],
) -> AppFootprint {
    let mut app_seen_paths = HashSet::new();
    let mut this_app_claimed: Vec<String> = Vec::new();

    let mut try_claim = |raw: &str| -> Option<(String, u64)> {
        let clean = raw.trim().replace('/', "\\");
        let key = normalize_win_path(&clean);
        if key.is_empty() {
            return None;
        }
        if claimed_by_prev_apps
            .iter()
            .any(|prev| is_equal_or_inside(&clean, prev))
        {
            return None;
        }
        if !app_seen_paths.insert(key) {
            return None;
        }
        let target = Path::new(&clean);
        if fs::symlink_metadata(target).is_err() {
            return None;
        }
        this_app_claimed.push(clean.clone());
        let bytes = measure_path_bytes(target);
        Some((clean, bytes))
    };

    let (install_location, runtime_size_bytes) = match config.install_location.as_deref() {
        Some(loc) => match try_claim(loc) {
            Some((clean, bytes)) => (Some(clean), bytes),
            None => (None, 0),
        },
        None => (None, 0),
    };

    let mut memory_items = Vec::new();
    for (idx, raw) in config.memory_paths.iter().enumerate() {
        if let Some((clean, bytes)) = try_claim(raw) {
            let label = Path::new(&clean)
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| format!("Memory {}", idx + 1));
            memory_items.push(MemorySubItem {
                subkey: format!("mem_{}", idx),
                label,
                path: clean,
                size_bytes: bytes,
                selected_by_default: true,
                confidence: None,
                reason: None,
            });
        }
    }

    let mut cache_paths = Vec::new();
    let app_slug = sanitize_path_component(&config.app_id);
    for (idx, raw) in config.cache_paths.iter().enumerate() {
        if let Some((clean, bytes)) = try_claim(raw) {
            let label = Path::new(&clean)
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| format!("Cache {}", idx + 1));
            cache_paths.push(HeavyDirInfo {
                id: format!("{}_cache_{}", app_slug, idx),
                label,
                path: clean,
                size_bytes: bytes,
                safety: RelocationSafety::Relocatable,
                env_var_name: None,
                description: None,
                confidence: None,
                reason: None,
            });
        }
    }

    claimed_by_prev_apps.extend(this_app_claimed);

    let mut seen_reg = HashSet::new();
    let mut registry_keys = Vec::new();
    for raw_key in &config.registry_keys {
        if let Some((hive, key_path)) = parse_registry_hive_and_path(raw_key) {
            let reg_dedup = format!("{}\\{}", hive, key_path).to_ascii_lowercase();
            if seen_reg.insert(reg_dedup) && registry_key_exists(&hive, &key_path) {
                registry_keys.push(RegistryEntry {
                    hive,
                    key_path,
                    value_count: 0,
                    tokenized_path: None,
                    confidence: None,
                    reason: None,
                });
            }
        }
    }

    let mut seen_env = HashSet::new();
    let mut env_vars = Vec::new();
    for env_name in &config.env_var_names {
        let trimmed = env_name.trim();
        if trimmed.is_empty() {
            continue;
        }
        for entry in system_envs
            .iter()
            .filter(|e| e.name.eq_ignore_ascii_case(trimmed))
        {
            if seen_env.insert((
                entry.scope.to_ascii_lowercase(),
                entry.name.to_ascii_uppercase(),
            )) {
                env_vars.push(entry.clone());
            }
        }
    }

    let total_size_bytes = runtime_size_bytes
        .saturating_add(memory_items.iter().map(|m| m.size_bytes).sum::<u64>())
        .saturating_add(cache_paths.iter().map(|c| c.size_bytes).sum::<u64>());

    AppFootprint {
        app_id: config.app_id.clone(),
        app_name: config.app_id.clone(),
        version: None,
        icon_base64: None,
        install_location,
        runtime_size_bytes,
        memory_items,
        cache_paths,
        registry_keys,
        shortcuts: Vec::new(),
        env_vars,
        linked_app_ids: Vec::new(),
        total_size_bytes,
        relocation_items: Vec::new(),
        portability: None,
    }
}

fn resolve_purge_backup_archive_path(
    explicit_archive_path: Option<&str>,
    backup_output_dir: Option<&str>,
    use_vault_backup: bool,
    file_stem: &str,
    data_dir: &Path,
    vault_dir_override: Option<&Path>,
) -> PathBuf {
    if let Some(explicit) = explicit_archive_path
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let p = PathBuf::from(explicit);
        let lower = explicit.to_ascii_lowercase();
        if lower.ends_with(".clonebox") {
            return p;
        }
        if lower.ends_with(".exe") {
            return p.with_extension("clonebox");
        }
        return PathBuf::from(format!("{}.clonebox", explicit));
    }

    let target_dir = if let Some(custom) = backup_output_dir
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        PathBuf::from(custom)
    } else if use_vault_backup {
        if let Some(ov) = vault_dir_override {
            ov.to_path_buf()
        } else {
            let settings_path = vault::get_settings_path_in_dir(data_dir);
            if settings_path.is_file() {
                PathBuf::from(vault::load_settings_from_path(&settings_path).vault_dir)
            } else {
                data_dir.join("Vault")
            }
        }
    } else {
        data_dir.join("PurgeBackups")
    };

    let ts = Utc::now().format("%Y%m%d_%H%M%S_%3f");
    target_dir.join(format!("CloneBox_{}_{}.clonebox", file_stem, ts))
}

fn create_purge_backup_archive(
    archive_path: &Path,
    package_name: &str,
    footprints: &[AppFootprint],
    free_space_override: Option<(&str, u64)>,
) -> Result<String, String> {
    if let Some(parent) = archive_path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| {
                format_io_err(
                    &format!("Failed to create purge backup directory '{}'", parent.display()),
                    e,
                )
            })?;
        }
    }

    let pack_cfg = PackConfig {
        package_name: package_name.to_string(),
        output_path: archive_path.to_string_lossy().to_string(),
        app_ids: footprints.iter().map(|fp| fp.app_id.clone()).collect(),
        extra_paths: Vec::new(),
        extra_registry_keys: Vec::new(),
        extra_env_vars: Vec::new(),
        include_runtime: true,
        selected_memory_subkeys: HashMap::new(),
        include_cache: true,
        include_linked_components: false,
        compression_level: 3,
        password: None,
        export_sfx_exe: false,
        output_mode: Some(PackOutputMode::CloneboxOnly),
        exclusion_globs: Vec::new(),
        include_runtime_snapshot: false,
        footprint_overrides: HashMap::new(),
        app_layer_selections: HashMap::new(),
        turbo_mode: true,
        create_system_restore_point: false,
        sfx_icon_base64: None,
        backup_env_before_pack: false,
        browser_password_csv_paths: HashMap::new(),
            compression_policy: crate::models::CompressionPolicy::FastSkip,
            compute_backend: crate::models::ComputeBackend::Cpu,
            priority: crate::models::JobPriority::Normal,
            max_workers: None,
            job_id: None,
        post_pack_cleanup_mode: crate::models::PostPackCleanupMode::None,
    };

    let res = crate::archive::packer::pack_bundle_with_options(
        &pack_cfg,
        footprints,
        None,
        None,
        &format!("purge-backup-{}", uuid::Uuid::new_v4()),
        crate::archive::packer::DEFAULT_STREAMING_PART_RAW_LIMIT,
        free_space_override,
    )?;

    Ok(res.package_path)
}

fn validate_purge_config_safety(config: &PurgeConfig) -> Result<(), String> {
    let normalized_name = config.app_id.replace(['-', '_'], " ");
    let install_loc = config.install_location.as_deref().unwrap_or("");
    let verdict = crate::safety::is_system_protected_app(
        &normalized_name,
        "",
        install_loc,
        "",
        None,
        false,
        None,
    );

    if verdict.block_manual_purge {
        let unsafe_tag = if verdict
            .reasons
            .contains(&crate::safety::SystemProtectionReason::UnsafeRootPath)
        {
            " [UNSAFE_DELETE_ROOT]"
        } else {
            ""
        };
        let reason_en = verdict
            .reason_en
            .unwrap_or_else(|| "Protected system application".to_string());
        let reason_ar = verdict
            .reason_ar
            .unwrap_or_else(|| "تطبيق نظام محمي".to_string());
        return Err(format!(
            "[SYSTEM_PROTECTED_APP]{} Refusing manual purge of '{}': {} / تم رفض الحذف اليدوي للتطبيق '{}': {}",
            unsafe_tag, config.app_id, reason_en, config.app_id, reason_ar
        ));
    }

    for p in collect_deduped_purge_paths(config) {
        if !crate::safety::is_safe_delete_root(Path::new(&p)) {
            return Err(format!(
                "[SYSTEM_PROTECTED_APP] [UNSAFE_DELETE_ROOT] Refusing to delete unsafe root directory '{}' / تم رفض حذف مسار جذري غير آمن '{}'",
                p, p
            ));
        }
    }

    for raw_key in &config.registry_keys {
        let trimmed = raw_key.trim();
        if !trimmed.is_empty() && !crate::safety::is_safe_delete_registry_key(trimmed) {
            return Err(format!(
                "[SYSTEM_PROTECTED_APP] [UNSAFE_REGISTRY_KEY] Refusing to delete protected or broad registry key '{}' / تم رفض حذف مفتاح سجل محمي أو واسع '{}'",
                trimmed, trimmed
            ));
        }
    }

    Ok(())
}

fn execute_single_app_purge_cleanup(
    config: &PurgeConfig,
    current_envs: &[EnvVarEntry],
) -> (Vec<String>, Vec<String>, u64, bool, Vec<String>) {
    let unique_paths = collect_deduped_purge_paths(config);
    let mut removed_paths: Vec<String> = Vec::new();
    let mut removed_registry_keys: Vec<String> = Vec::new();
    let mut freed_bytes: u64 = 0;
    let mut errors: Vec<String> = Vec::new();

    for p in &unique_paths {
        let target = Path::new(p);
        if !crate::safety::is_safe_delete_root(target) {
            errors.push(format!(
                "[SYSTEM_PROTECTED_APP] [UNSAFE_DELETE_ROOT] Refusing to delete unsafe root directory '{}'",
                p
            ));
            continue;
        }
        if fs::symlink_metadata(target).is_err() {
            continue;
        }
        let size = measure_path_bytes(target);
        match remove_path_robust(target) {
            Ok(()) => {
                freed_bytes += size;
                removed_paths.push(p.clone());
            }
            Err(e) => errors.push(e),
        }
    }

    for raw_key in &config.registry_keys {
        if !crate::safety::is_safe_delete_registry_key(raw_key) {
            errors.push(format!(
                "[SYSTEM_PROTECTED_APP] [UNSAFE_REGISTRY_KEY] Refusing to delete protected or broad registry key '{}'",
                raw_key
            ));
            continue;
        }
        let Some((hive, key_path)) = parse_registry_hive_and_path(raw_key) else {
            continue;
        };
        if !registry_key_exists(&hive, &key_path) {
            continue;
        }
        match crate::discovery::registry::delete_registry_subtree(&hive, &key_path) {
            Ok(()) => removed_registry_keys.push(raw_key.clone()),
            Err(e) => errors.push(tag_admin_required_if_denied(format!(
                "Registry delete '{}\\{}': {}",
                hive, key_path, e
            ))),
        }
    }

    let mut env_removed = false;
    if !config.env_var_names.is_empty() {
        let mut purge_path_roots: Vec<String> = removed_paths.clone();
        if let Some(ref inst) = config.install_location {
            let trimmed_inst = inst.trim();
            if !trimmed_inst.is_empty() && !purge_path_roots.iter().any(|p| p.eq_ignore_ascii_case(trimmed_inst)) {
                purge_path_roots.push(trimmed_inst.to_string());
            }
        }
        for env_name in &config.env_var_names {
            let trimmed = env_name.trim();
            if trimmed.is_empty() {
                continue;
            }
            let matching_scopes: Vec<String> = current_envs
                .iter()
                .filter(|e| e.name.eq_ignore_ascii_case(trimmed))
                .map(|e| e.scope.clone())
                .collect();

            if matching_scopes.is_empty() {
                continue;
            }
            for scope in matching_scopes {
                if crate::discovery::registry::is_protected_env_var(trimmed) {
                    if trimmed.eq_ignore_ascii_case("PATH") && !purge_path_roots.is_empty() {
                        match crate::discovery::registry::remove_path_env_segments(
                            &scope,
                            trimmed,
                            &purge_path_roots,
                        ) {
                            Ok(true) => env_removed = true,
                            Ok(false) => {}
                            Err(e) => errors.push(tag_admin_required_if_denied(format!(
                                "ENV PATH cleanup '{}' ({}): {}",
                                trimmed, scope, e
                            ))),
                        }
                    }
                    continue;
                }
                match crate::discovery::registry::remove_env_var(&scope, trimmed) {
                    Ok(()) => env_removed = true,
                    Err(e) => errors.push(tag_admin_required_if_denied(format!(
                        "ENV remove '{}' ({}): {}",
                        trimmed, scope, e
                    ))),
                }
            }
        }
    }

    (
        removed_paths,
        removed_registry_keys,
        freed_bytes,
        env_removed,
        errors,
    )
}

fn purge_app_sync_internal(
    config: &PurgeConfig,
    data_dir: &Path,
    vault_dir_override: Option<&Path>,
    free_space_override: Option<(&str, u64)>,
) -> Result<PurgeResult, String> {
    let started = Instant::now();
    // Enforce Clean Purge Shield before backing up or touching any file/registry/ENV.
    validate_purge_config_safety(config)?;

    let current_envs = if config.env_var_names.is_empty() {
        Vec::new()
    } else {
        crate::discovery::registry::read_env_vars()
    };

    // Create real .clonebox backup archive BEFORE deleting anything; abort on failure/insufficient space
    let backup_path = if config.create_backup_snapshot {
        let mut claimed = Vec::new();
        let fp = build_purge_footprint(config, &mut claimed, &current_envs);
        let archive_path = resolve_purge_backup_archive_path(
            None,
            config.backup_output_dir.as_deref(),
            config.use_vault_backup,
            &sanitize_path_component(&config.app_id),
            data_dir,
            vault_dir_override,
        );
        let pkg_name = format!("Purge Backup - {}", config.app_id);
        let created = create_purge_backup_archive(
            &archive_path,
            &pkg_name,
            &[fp],
            free_space_override,
        )?;
        Some(created)
    } else {
        None
    };

    if !config.env_var_names.is_empty() && !current_envs.is_empty() {
        let _ = crate::safety::backup_env_vars(&format!("before_purge:{}", config.app_id));
    }

    let (removed_paths, removed_registry_keys, freed_bytes, env_removed, errors) =
        execute_single_app_purge_cleanup(config, &current_envs);

    if env_removed {
        crate::discovery::registry::broadcast_env_change();
    }

    let success = errors.is_empty();
    let error = if success {
        None
    } else {
        Some(errors.join("; "))
    };
    let duration_ms = started.elapsed().as_millis() as u64;

    let _ = vault::append_activity_log_in_dir(
        data_dir,
        make_activity_entry(
            "purge",
            format!("Clean Purge {}", config.app_id),
            if success { "success" } else { "failed" },
            format!(
                "Removed {} path(s), {} registry key(s), freed {} bytes{}",
                removed_paths.len(),
                removed_registry_keys.len(),
                freed_bytes,
                backup_path
                    .as_ref()
                    .map(|b| format!(", backup={}", b))
                    .unwrap_or_default()
            ),
            freed_bytes,
            duration_ms,
        ),
    );

    Ok(PurgeResult {
        success,
        removed_paths,
        removed_registry_keys,
        freed_bytes,
        backup_path,
        error,
    })
}

pub fn purge_app_sync_in_data_dir(config: &PurgeConfig, data_dir: &Path) -> Result<PurgeResult, String> {
    purge_app_sync_internal(config, data_dir, None, None)
}

pub fn purge_app_sync(config: &PurgeConfig) -> Result<PurgeResult, String> {
    let vault_dir = vault::load_settings_default().vault_dir;
    purge_app_sync_internal(
        config,
        &vault::get_clonebox_data_dir(),
        Some(Path::new(&vault_dir)),
        None,
    )
}

#[tauri::command]
pub async fn purge_app(config: PurgeConfig) -> Result<PurgeResult, String> {
    tauri::async_runtime::spawn_blocking(move || purge_app_sync(&config))
        .await
        .map_err(|e| format!("Purge task panicked: {}", e))?
}

fn purge_apps_batch_sync_internal(
    config: &BatchPurgeConfig,
    data_dir: &Path,
    vault_dir_override: Option<&Path>,
    free_space_override: Option<(&str, u64)>,
) -> Result<BatchPurgeResult, String> {
    let started = Instant::now();
    if config.apps.is_empty() {
        return Err("No applications selected for batch purge.".to_string());
    }

    // 0. Enforce Clean Purge Shield on every selected app BEFORE lock checks, backups, or deletions
    for app_cfg in &config.apps {
        validate_purge_config_safety(app_cfg)?;
    }

    // 1. Collect & deduplicate all target paths across selected apps and check locks first
    let mut seen_lock_paths = HashSet::new();
    let mut all_lock_paths: Vec<String> = Vec::new();
    for app_cfg in &config.apps {
        for p in collect_deduped_purge_paths(app_cfg) {
            let key = normalize_win_path(&p);
            if !key.is_empty() && seen_lock_paths.insert(key) && fs::symlink_metadata(Path::new(&p)).is_ok() {
                all_lock_paths.push(p);
            }
        }
    }

    if !all_lock_paths.is_empty() {
        let locking = check_locking_processes_sync(&all_lock_paths)?;
        if !locking.is_empty() {
            let summary = locking
                .iter()
                .map(|p| format!("{} (PID {})", p.name, p.pid))
                .collect::<Vec<_>>()
                .join(", ");
            return Err(format!(
                "Selected path(s) are locked by running process(es): {}. Terminate them before purging.",
                summary
            ));
        }
    }

    let needs_envs = config.apps.iter().any(|a| !a.env_var_names.is_empty());
    let current_envs = if needs_envs {
        crate::discovery::registry::read_env_vars()
    } else {
        Vec::new()
    };

    // 2. Pack all selected apps into a single deduplicated .clonebox archive BEFORE deleting anything
    let backup_path = if config.create_backup_snapshot {
        let mut claimed_by_prev_apps: Vec<String> = Vec::new();
        let footprints: Vec<AppFootprint> = config
            .apps
            .iter()
            .map(|app_cfg| build_purge_footprint(app_cfg, &mut claimed_by_prev_apps, &current_envs))
            .collect();

        let fallback_custom_dir = config.apps.iter().find_map(|a| {
            a.backup_output_dir
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
        });
        let effective_backup_dir = config
            .backup_output_dir
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .or(fallback_custom_dir);

        let archive_path = resolve_purge_backup_archive_path(
            config.single_archive_path.as_deref(),
            effective_backup_dir,
            true,
            "BatchPurge",
            data_dir,
            vault_dir_override,
        );
        let pkg_name = format!("Batch Purge Backup ({} apps)", config.apps.len());
        let created = create_purge_backup_archive(
            &archive_path,
            &pkg_name,
            &footprints,
            free_space_override,
        )?;
        Some(created)
    } else {
        None
    };

    // 3. Safely remove files, registry keys, and env vars per app
    if needs_envs && !current_envs.is_empty() {
        let _ = crate::safety::backup_env_vars(&format!(
            "before_batch_purge:{}",
            config.apps.len()
        ));
    }

    let mut results: Vec<BatchPurgeAppResult> = Vec::with_capacity(config.apps.len());
    let mut total_freed_bytes: u64 = 0;
    let mut any_env_removed = false;
    let mut batch_errors: Vec<String> = Vec::new();

    for app_cfg in &config.apps {
        let (removed_paths, removed_registry_keys, freed_bytes, env_removed, errors) =
            execute_single_app_purge_cleanup(app_cfg, &current_envs);
        if env_removed {
            any_env_removed = true;
        }
        total_freed_bytes = total_freed_bytes.saturating_add(freed_bytes);
        let app_success = errors.is_empty();
        let app_err = if app_success {
            None
        } else {
            let joined = errors.join("; ");
            batch_errors.push(format!("{}: {}", app_cfg.app_id, joined));
            Some(joined)
        };
        results.push(BatchPurgeAppResult {
            app_id: app_cfg.app_id.clone(),
            success: app_success,
            removed_paths,
            removed_registry_keys,
            freed_bytes,
            error: app_err,
        });
    }

    if any_env_removed {
        crate::discovery::registry::broadcast_env_change();
    }

    let overall_success = batch_errors.is_empty();
    let error = if overall_success {
        None
    } else {
        Some(batch_errors.join(" | "))
    };
    let duration_ms = started.elapsed().as_millis() as u64;

    let _ = vault::append_activity_log_in_dir(
        data_dir,
        make_activity_entry(
            "purge",
            format!("Batch Clean Purge ({} apps)", config.apps.len()),
            if overall_success { "success" } else { "failed" },
            format!(
                "Purged {} app(s), freed {} bytes{}",
                results.len(),
                total_freed_bytes,
                backup_path
                    .as_ref()
                    .map(|b| format!(", backup={}", b))
                    .unwrap_or_default()
            ),
            total_freed_bytes,
            duration_ms,
        ),
    );

    Ok(BatchPurgeResult {
        success: overall_success,
        results,
        total_freed_bytes,
        backup_path,
        error,
    })
}

pub fn purge_apps_batch_sync_in_data_dir(
    config: &BatchPurgeConfig,
    data_dir: &Path,
) -> Result<BatchPurgeResult, String> {
    purge_apps_batch_sync_internal(config, data_dir, None, None)
}

pub fn purge_apps_batch_sync(config: &BatchPurgeConfig) -> Result<BatchPurgeResult, String> {
    let vault_dir = vault::load_settings_default().vault_dir;
    purge_apps_batch_sync_internal(
        config,
        &vault::get_clonebox_data_dir(),
        Some(Path::new(&vault_dir)),
        None,
    )
}

#[tauri::command]
pub async fn purge_apps_batch(config: BatchPurgeConfig) -> Result<BatchPurgeResult, String> {
    tauri::async_runtime::spawn_blocking(move || purge_apps_batch_sync(&config))
        .await
        .map_err(|e| format!("Batch purge task panicked: {}", e))?
}

fn split_uninstall_command(raw: &str) -> (String, String) {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix('"') {
        if let Some(close_idx) = rest.find('"') {
            let exe = rest[..close_idx].trim().to_string();
            let args = rest[close_idx + 1..].trim().to_string();
            return (exe, args);
        }
    }
    if let Some(ws_idx) = trimmed.find(char::is_whitespace) {
        (
            trimmed[..ws_idx].trim().to_string(),
            trimmed[ws_idx..].trim().to_string(),
        )
    } else {
        (trimmed.to_string(), String::new())
    }
}

/// Safely launches an application's official Windows uninstaller string without deleting
/// any files manually. Spawns non-blockingly so the UI stays responsive.
pub fn launch_official_uninstaller(uninstall_string: &str) -> Result<String, String> {
    let trimmed = uninstall_string.trim();
    if trimmed.is_empty() {
        return Err("Uninstall command must not be empty.".to_string());
    }
    if trimmed.contains('\0') || trimmed.contains('\r') || trimmed.contains('\n') {
        return Err("Uninstall command contains invalid control characters.".to_string());
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = trimmed;
        Err("Launching official Windows uninstallers is only supported on Windows.".to_string())
    }

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;

        let (exe_part, args_part) = split_uninstall_command(trimmed);
        let exe_lower = exe_part.to_ascii_lowercase();

        // Direct spawn for msiexec avoids shell metacharacter handling.
        if exe_lower == "msiexec"
            || exe_lower == "msiexec.exe"
            || exe_lower.ends_with("\\msiexec.exe")
        {
            let sys_root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_string());
            let msiexec = PathBuf::from(sys_root).join("System32").join("msiexec.exe");
            let mut cmd = std::process::Command::new(msiexec);
            if !args_part.is_empty() {
                cmd.raw_arg(&args_part);
            }
            cmd.spawn()
                .map_err(|e| tag_admin_required_if_denied(format!("Failed to launch msiexec: {}", e)))?;
            return Ok(format!("Launched official uninstaller: {}", trimmed));
        }

        // Direct spawn when quoted/unquoted executable path exists on disk.
        if !exe_part.is_empty() && Path::new(&exe_part).is_file() {
            let mut cmd = std::process::Command::new(&exe_part);
            if !args_part.is_empty() {
                cmd.raw_arg(&args_part);
            }
            cmd.spawn().map_err(|e| {
                tag_admin_required_if_denied(format!(
                    "Failed to launch official uninstaller '{}': {}",
                    exe_part, e
                ))
            })?;
            return Ok(format!("Launched official uninstaller: {}", exe_part));
        }

        // Fallback via cmd.exe /D /S /C for shell-resolved uninstall commands.
        let mut cmd = std::process::Command::new("cmd.exe");
        cmd.raw_arg(format!("/D /S /C \"{}\"", trimmed));
        cmd.spawn().map_err(|e| {
            tag_admin_required_if_denied(format!(
                "Failed to launch official uninstaller command: {}",
                e
            ))
        })?;
        Ok(format!("Launched official uninstaller: {}", trimmed))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicU64;

    static TEST_COUNTER: AtomicU64 = AtomicU64::new(1);

    fn make_temp_dir(label: &str) -> PathBuf {
        let id = TEST_COUNTER.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!(
            "clonebox_mover_test_{}_{}_{}",
            label,
            std::process::id(),
            id
        ));
        let _ = remove_path_robust(&dir);
        fs::create_dir_all(&dir).expect("create temp test dir");
        dir
    }

    #[test]
    fn path_replacement_handles_case_and_boundaries() {
        let (res, changed) = replace_path_case_insensitive(
            r#"c:\apps\mytool\bin\tool.exe;C:\Apps\MyTool2\bin"#,
            r"C:\Apps\MyTool",
            r"D:\Moved\MyTool",
        );
        assert!(changed);
        assert_eq!(res, r#"D:\Moved\MyTool\bin\tool.exe;C:\Apps\MyTool2\bin"#);

        let (escaped, esc_changed) = replace_path_case_insensitive(
            r#"{"root":"C:\\Apps\\MyTool\\data"}"#,
            r"C:\Apps\MyTool",
            r"D:\Moved\MyTool",
        );
        assert!(esc_changed);
        assert_eq!(escaped, r#"{"root":"D:\\Moved\\MyTool\\data"}"#);
    }

    #[test]
    fn move_junction_succeeds_and_reads_through_junction() {
        let root = make_temp_dir("junction_ok");
        let src = root.join("SourceApp");
        let dst = root.join("TargetDrive").join("SourceApp");
        fs::create_dir_all(src.join("sub")).unwrap();
        fs::write(src.join("app.bin"), b"binary-payload-12345").unwrap();
        fs::write(src.join("sub").join("cfg.json"), br#"{"ok":true}"#).unwrap();

        let cfg = MoveLocalConfig {
            app_id: Some("test_app".to_string()),
            source_path: src.to_string_lossy().to_string(),
            target_path: dst.to_string_lossy().to_string(),
            strategy: MoveStrategy::Junction,
            registry_keys: Vec::new(),
            env_var_names: Vec::new(),
        };

        let res = move_local_app_sync(&cfg, None, None).expect("move should succeed");
        assert!(res.success);
        assert!(!res.rolled_back);
        assert_eq!(res.files_moved, 2);
        assert!(res.moved_bytes > 0);
        assert!(dst.join("app.bin").is_file());
        assert_eq!(
            fs::read(src.join("sub").join("cfg.json")).expect("read through junction"),
            br#"{"ok":true}"#
        );

        let meta = fs::symlink_metadata(&src).expect("junction metadata");
        assert!(meta.file_type().is_symlink());

        // Cleanup junction safely first so temp target isn't traversed
        let _ = remove_path_robust(&src);
        let _ = remove_path_robust(&root);
    }

    #[test]
    fn move_cancellation_cleans_partial_target_and_keeps_source() {
        let root = make_temp_dir("cancel");
        let src = root.join("SourceCancel");
        let dst = root.join("TargetCancel");
        fs::create_dir_all(&src).unwrap();
        fs::write(src.join("file1.txt"), b"hello world").unwrap();

        let cancel_flag = Arc::new(AtomicBool::new(true));
        let cfg = MoveLocalConfig {
            app_id: None,
            source_path: src.to_string_lossy().to_string(),
            target_path: dst.to_string_lossy().to_string(),
            strategy: MoveStrategy::Junction,
            registry_keys: Vec::new(),
            env_var_names: Vec::new(),
        };

        let err = move_local_app_sync(&cfg, None, Some(&cancel_flag)).unwrap_err();
        assert!(err.to_lowercase().contains("cancel"));
        assert!(src.join("file1.txt").is_file());
        assert!(!dst.exists());

        let _ = remove_path_robust(&root);
    }

    #[test]
    fn move_rollback_restores_source_on_post_rename_failure() {
        let root = make_temp_dir("rollback");
        let src = root.join("SourceRollback");
        let dst = root.join("TargetRollback");
        fs::create_dir_all(&src).unwrap();
        fs::write(src.join("important.dat"), b"do-not-lose-me").unwrap();

        let cfg = MoveLocalConfig {
            app_id: Some("rollback_app".to_string()),
            source_path: src.to_string_lossy().to_string(),
            target_path: dst.to_string_lossy().to_string(),
            strategy: MoveStrategy::Junction,
            registry_keys: Vec::new(),
            env_var_names: Vec::new(),
        };

        let res = move_local_app_sync_inner(
            &cfg,
            None,
            None,
            "test-rollback",
            Some(&|| Err("Simulated failure after backup rename".to_string())),
        )
        .expect("returns MoveLocalResult with rolled_back=true");

        assert!(!res.success);
        assert!(res.rolled_back);
        assert!(res.error.unwrap_or_default().contains("Simulated failure"));
        assert_eq!(
            fs::read(src.join("important.dat")).expect("source restored"),
            b"do-not-lose-me"
        );
        assert!(!dst.exists());

        let _ = remove_path_robust(&root);
    }

    #[test]
    fn purge_creates_backup_snapshot_and_frees_bytes() {
        let root = make_temp_dir("purge");
        let data_dir = root.join("AppDataCloneBox");
        let install_dir = root.join("InstallDir");
        let cache_dir = root.join("CacheDir");
        fs::create_dir_all(&install_dir).unwrap();
        fs::create_dir_all(&cache_dir).unwrap();

        let ro_file = install_dir.join("readonly.bin");
        fs::write(&ro_file, vec![42u8; 1024]).unwrap();
        let mut perms = fs::metadata(&ro_file).unwrap().permissions();
        perms.set_readonly(true);
        fs::set_permissions(&ro_file, perms).unwrap();

        fs::write(cache_dir.join("cache.dat"), vec![7u8; 512]).unwrap();

        let cfg = PurgeConfig {
            app_id: "sample_purge_app".to_string(),
            install_location: Some(install_dir.to_string_lossy().to_string()),
            memory_paths: Vec::new(),
            cache_paths: vec![cache_dir.to_string_lossy().to_string()],
            registry_keys: Vec::new(),
            env_var_names: Vec::new(),
            create_backup_snapshot: true,
            backup_output_dir: None,
            use_vault_backup: true,
        };

        let res = purge_app_sync_in_data_dir(&cfg, &data_dir).expect("purge succeeds");
        assert!(res.success);
        assert_eq!(res.freed_bytes, 1536);
        assert_eq!(res.removed_paths.len(), 2);
        assert!(!install_dir.exists());
        assert!(!cache_dir.exists());

        let backup_str = res.backup_path.expect("backup path created");
        let backup_file = PathBuf::from(&backup_str);
        assert!(backup_file.is_file());
        assert!(backup_str.ends_with(".clonebox"));
        let fname = backup_file.file_name().unwrap().to_string_lossy();
        assert!(fname.starts_with("CloneBox_sample_purge_app_"));

        let inspected = crate::archive::inspect_package_sync(&backup_str, None)
            .expect("backup .clonebox must be inspectable");
        let manifest = inspected.manifest.expect("manifest present");
        assert_eq!(manifest.app_ids, vec!["sample_purge_app".to_string()]);
        assert!(inspected.blocks.iter().any(|b| b.layer == "runtime"));
        assert!(inspected.blocks.iter().any(|b| b.layer == "cache"));

        let logs = vault::read_activity_logs_in_dir(&data_dir).expect("read purge activity log");
        assert_eq!(logs.len(), 1);
        assert_eq!(logs[0].action, "purge");
        assert_eq!(logs[0].bytes_processed, 1536);

        let _ = remove_path_robust(&root);
    }

    #[test]
    fn purge_with_custom_backup_dir_and_aborts_on_insufficient_space() {
        let root = make_temp_dir("purge_custom_abort");
        let data_dir = root.join("AppDataCloneBox");
        let custom_dir = root.join("CustomVault");
        let install_dir = root.join("AppInstall");
        fs::create_dir_all(&install_dir).unwrap();
        fs::write(install_dir.join("payload.bin"), vec![11u8; 4096]).unwrap();

        let cfg = PurgeConfig {
            app_id: "custom_dir_app".to_string(),
            install_location: Some(install_dir.to_string_lossy().to_string()),
            memory_paths: Vec::new(),
            cache_paths: Vec::new(),
            registry_keys: Vec::new(),
            env_var_names: Vec::new(),
            create_backup_snapshot: true,
            backup_output_dir: Some(custom_dir.to_string_lossy().to_string()),
            use_vault_backup: true,
        };

        // Insufficient disk space must abort purge WITHOUT deleting install_dir
        let err = purge_app_sync_internal(&cfg, &data_dir, None, Some(("C:", 1)))
            .expect_err("purge must abort when disk space is insufficient");
        assert!(err.contains("INSUFFICIENT_DISK_SPACE"));
        assert!(install_dir.join("payload.bin").is_file());

        // With sufficient space, backup goes into custom_dir
        let res = purge_app_sync_in_data_dir(&cfg, &data_dir).expect("purge succeeds");
        assert!(res.success);
        let backup_file = PathBuf::from(res.backup_path.expect("backup created"));
        assert!(backup_file.starts_with(&custom_dir));
        assert!(backup_file.is_file());
        assert!(!install_dir.exists());

        let _ = remove_path_robust(&root);
    }

    #[test]
    fn batch_purge_packs_deduped_clonebox_and_purges_multiple_apps() {
        let root = make_temp_dir("batch_purge");
        let data_dir = root.join("AppDataCloneBox");
        let vault_dir = root.join("VaultDir");
        let app1_dir = root.join("AppOne");
        let app2_dir = root.join("AppTwo");
        let shared_cache = root.join("SharedCache");
        fs::create_dir_all(&app1_dir).unwrap();
        fs::create_dir_all(&app2_dir).unwrap();
        fs::create_dir_all(&shared_cache).unwrap();

        fs::write(app1_dir.join("one.bin"), vec![1u8; 1000]).unwrap();
        fs::write(app2_dir.join("two.bin"), vec![2u8; 2000]).unwrap();
        fs::write(shared_cache.join("shared.dat"), vec![3u8; 500]).unwrap();

        let batch_cfg = BatchPurgeConfig {
            apps: vec![
                PurgeConfig {
                    app_id: "app_one".to_string(),
                    install_location: Some(app1_dir.to_string_lossy().to_string()),
                    memory_paths: Vec::new(),
                    cache_paths: vec![shared_cache.to_string_lossy().to_string()],
                    registry_keys: Vec::new(),
                    env_var_names: Vec::new(),
                    create_backup_snapshot: true,
                    backup_output_dir: None,
                    use_vault_backup: true,
                },
                PurgeConfig {
                    app_id: "app_two".to_string(),
                    install_location: Some(app2_dir.to_string_lossy().to_string()),
                    memory_paths: Vec::new(),
                    cache_paths: vec![shared_cache.to_string_lossy().to_string()],
                    registry_keys: Vec::new(),
                    env_var_names: Vec::new(),
                    create_backup_snapshot: true,
                    backup_output_dir: None,
                    use_vault_backup: true,
                },
            ],
            single_archive_path: None,
            backup_output_dir: Some(vault_dir.to_string_lossy().to_string()),
            create_backup_snapshot: true,
        };

        // First verify insufficient disk space aborts batch purge without deleting anything
        let abort_err = purge_apps_batch_sync_internal(
            &batch_cfg,
            &data_dir,
            Some(&vault_dir),
            Some(("C:", 1)),
        )
        .expect_err("batch purge must abort on insufficient space");
        assert!(abort_err.contains("INSUFFICIENT_DISK_SPACE"));
        assert!(app1_dir.exists());
        assert!(app2_dir.exists());
        assert!(shared_cache.exists());

        // Now run real batch purge
        let res = purge_apps_batch_sync_internal(&batch_cfg, &data_dir, Some(&vault_dir), None)
            .expect("batch purge succeeds");
        assert!(res.success);
        assert_eq!(res.results.len(), 2);
        assert_eq!(res.total_freed_bytes, 3500);
        assert!(!app1_dir.exists());
        assert!(!app2_dir.exists());
        assert!(!shared_cache.exists());

        let backup_str = res.backup_path.expect("batch backup path");
        let backup_path = PathBuf::from(&backup_str);
        assert!(backup_path.starts_with(&vault_dir));
        assert!(backup_path.is_file());

        let inspected = crate::archive::inspect_package_sync(&backup_str, None)
            .expect("inspect batch backup");
        let manifest = inspected.manifest.expect("manifest");
        assert_eq!(
            manifest.app_ids,
            vec!["app_one".to_string(), "app_two".to_string()]
        );
        // SharedCache was deduplicated: only app_one should have a cache block
        let cache_blocks: Vec<_> = inspected
            .blocks
            .iter()
            .filter(|b| b.layer == "cache")
            .collect();
        assert_eq!(cache_blocks.len(), 1);
        assert_eq!(cache_blocks[0].app_id, "app_one");

        let _ = remove_path_robust(&root);
    }

    #[test]
    fn move_preserves_internal_junction_and_rewrites_target_to_dst() {
        let root = make_temp_dir("move_internal_junction");
        let src = root.join("SourceWithJunction");
        let dst = root.join("MovedTarget").join("SourceWithJunction");
        fs::create_dir_all(src.join("versions").join("v2")).unwrap();
        fs::write(src.join("versions").join("v2").join("engine.dat"), b"v2-engine-ok").unwrap();

        let src_junction = src.join("current");
        create_ntfs_junction(&src_junction, &src.join("versions").join("v2"))
            .expect("create internal junction");

        let cfg = MoveLocalConfig {
            app_id: Some("junction_preserve_app".to_string()),
            source_path: src.to_string_lossy().to_string(),
            target_path: dst.to_string_lossy().to_string(),
            strategy: MoveStrategy::Remap,
            registry_keys: Vec::new(),
            env_var_names: Vec::new(),
        };

        let res = move_local_app_sync(&cfg, None, None).expect("move succeeds");
        assert!(res.success);
        assert!(!src.exists());

        let dst_junction = dst.join("current");
        let meta = fs::symlink_metadata(&dst_junction).expect("dst junction exists");
        assert!(meta.file_type().is_symlink());
        assert_eq!(
            fs::read(dst_junction.join("engine.dat")).expect("read through relocated junction"),
            b"v2-engine-ok"
        );

        let raw_link_target = fs::read_link(&dst_junction).expect("read relocated junction target");
        let clean_target = strip_win_verbatim(&raw_link_target);
        assert!(
            extract_rel_within_root(&dst, &clean_target).is_some(),
            "relocated junction target {:?} must point inside dst {:?}",
            clean_target,
            dst
        );

        let _ = remove_path_robust(&dst_junction);
        let _ = remove_path_robust(&root);
    }

    #[test]
    fn symlink_target_resolution_handles_internal_relative_and_external_links() {
        let src_root = Path::new(r"C:\Apps\MyApp");
        let dst_root = Path::new(r"D:\Moved\MyApp");

        // 1. Internal relative file symlink: bin\tool.dll -> ..\lib\tool.dll
        let planned_rel = plan_relocated_link(
            src_root,
            dst_root,
            &src_root.join("bin").join("tool.dll"),
            Path::new(r"bin\tool.dll"),
            false,
            Path::new(r"..\lib\tool.dll"),
        );
        assert_eq!(
            planned_rel.target,
            RelocatedLinkTarget::Relative(PathBuf::from(r"..\lib\tool.dll"))
        );

        // 2. Internal relative dir symlink pointing outside src_root: shared -> ..\SharedRuntime
        let planned_ext_rel = plan_relocated_link(
            src_root,
            dst_root,
            &src_root.join("shared"),
            Path::new("shared"),
            true,
            Path::new(r"..\SharedRuntime"),
        );
        assert_eq!(
            planned_ext_rel.target,
            RelocatedLinkTarget::Absolute(PathBuf::from(r"C:\Apps\SharedRuntime"))
        );

        // 3. Internal absolute junction with \\?\ prefix and mixed case
        let planned_abs_int = plan_relocated_link(
            src_root,
            dst_root,
            &src_root.join("current"),
            Path::new("current"),
            true,
            Path::new(r"\\?\c:\apps\myapp\versions\v2"),
        );
        assert_eq!(
            planned_abs_int.target,
            RelocatedLinkTarget::Absolute(PathBuf::from(r"D:\Moved\MyApp\versions\v2"))
        );

        // 4. External absolute junction
        let planned_abs_ext = plan_relocated_link(
            src_root,
            dst_root,
            &src_root.join("ext"),
            Path::new("ext"),
            true,
            Path::new(r"C:\ProgramData\Common"),
        );
        assert_eq!(
            planned_abs_ext.target,
            RelocatedLinkTarget::Absolute(PathBuf::from(r"C:\ProgramData\Common"))
        );
    }

    #[test]
    fn permission_denied_errors_include_admin_required_marker() {
        let io_perm = std::io::Error::new(std::io::ErrorKind::PermissionDenied, "Access is denied");
        let formatted = format_io_err("Failed to remove directory 'C:\\Program Files\\Demo'", io_perm);
        assert!(formatted.starts_with("[ADMIN_REQUIRED]"));

        let os5 = std::io::Error::from_raw_os_error(5);
        let formatted_os5 = format_io_err("Registry delete", os5);
        assert!(formatted_os5.starts_with("[ADMIN_REQUIRED]"));

        let tagged = tag_admin_required_if_denied(
            "Registry delete 'HKLM\\SOFTWARE\\Demo': Access is denied. (os error 5)".to_string(),
        );
        assert!(tagged.starts_with("[ADMIN_REQUIRED]"));

        let normal_err = std::io::Error::new(std::io::ErrorKind::NotFound, "not found");
        let normal_msg = format_io_err("Missing file", normal_err);
        assert!(!normal_msg.contains("[ADMIN_REQUIRED]"));
    }

    #[test]
    fn clean_purge_shield_blocks_protected_apps_and_unsafe_roots() {
        let root = make_temp_dir("purge_shield");
        let data_dir = root.join("Data");
        let safe_dir = root.join("NormalApp");
        fs::create_dir_all(&safe_dir).unwrap();
        fs::write(safe_dir.join("ok.bin"), b"ok").unwrap();

        let cases = [
            ("microsoft-edge-webview2-runtime", None),
            ("Microsoft Visual C++ 2015-2022 Redistributable (x64)", None),
            ("nvidia-graphics-driver", None),
            ("clonebox", None),
            ("some-normal-app", Some(r"C:\Program Files")),
            ("some-normal-app", Some(r"C:\Windows\System32\driver")),
            ("some-normal-app", Some(r"C:\Users\Alice\AppData\Local")),
        ];

        for (app_id, loc) in cases {
            let cfg = PurgeConfig {
                app_id: app_id.to_string(),
                install_location: loc.map(str::to_string),
                memory_paths: Vec::new(),
                cache_paths: Vec::new(),
                registry_keys: Vec::new(),
                env_var_names: Vec::new(),
                create_backup_snapshot: false,
                backup_output_dir: None,
                use_vault_backup: false,
            };
            let err = purge_app_sync_in_data_dir(&cfg, &data_dir)
                .expect_err(&format!("Expected purge blocked for {} ({:?})", app_id, loc));
            assert!(
                err.contains("[SYSTEM_PROTECTED_APP]"),
                "Missing [SYSTEM_PROTECTED_APP] tag for {} ({:?}): {}",
                app_id,
                loc,
                err
            );
            if loc.is_some() {
                assert!(
                    err.contains("[UNSAFE_DELETE_ROOT]") || app_id == "clonebox",
                    "Missing [UNSAFE_DELETE_ROOT] for {:?}: {}",
                    loc,
                    err
                );
            }
        }

        // Batch purge must abort BEFORE deleting even the safe app if any item is protected.
        let batch_cfg = BatchPurgeConfig {
            apps: vec![
                PurgeConfig {
                    app_id: "normal_app".to_string(),
                    install_location: Some(safe_dir.to_string_lossy().to_string()),
                    memory_paths: Vec::new(),
                    cache_paths: Vec::new(),
                    registry_keys: Vec::new(),
                    env_var_names: Vec::new(),
                    create_backup_snapshot: false,
                    backup_output_dir: None,
                    use_vault_backup: false,
                },
                PurgeConfig {
                    app_id: "nvidia-graphics-driver".to_string(),
                    install_location: None,
                    memory_paths: Vec::new(),
                    cache_paths: Vec::new(),
                    registry_keys: Vec::new(),
                    env_var_names: Vec::new(),
                    create_backup_snapshot: false,
                    backup_output_dir: None,
                    use_vault_backup: false,
                },
            ],
            single_archive_path: None,
            backup_output_dir: None,
            create_backup_snapshot: false,
        };
        let batch_err = purge_apps_batch_sync_in_data_dir(&batch_cfg, &data_dir)
            .expect_err("batch purge must abort when any app is protected");
        assert!(batch_err.contains("[SYSTEM_PROTECTED_APP]"));
        assert!(safe_dir.exists(), "safe app must remain untouched on abort");

        let unsafe_reg_keys = [
            r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion",
            r"HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Environment",
            r"HKLM\SOFTWARE\Microsoft",
            r"HKCU\Environment",
        ];
        for reg_key in unsafe_reg_keys {
            let cfg = PurgeConfig {
                app_id: "normal_app".to_string(),
                install_location: None,
                memory_paths: Vec::new(),
                cache_paths: Vec::new(),
                registry_keys: vec![reg_key.to_string()],
                env_var_names: Vec::new(),
                create_backup_snapshot: false,
                backup_output_dir: None,
                use_vault_backup: false,
            };
            let err = purge_app_sync_in_data_dir(&cfg, &data_dir)
                .expect_err(&format!("Expected registry key blocked: {}", reg_key));
            assert!(
                err.contains("[SYSTEM_PROTECTED_APP]") && err.contains("[UNSAFE_REGISTRY_KEY]"),
                "Missing shield tags for {}: {}",
                reg_key,
                err
            );
        }

        let _ = remove_path_robust(&root);
    }

    #[test]
    fn launch_official_uninstaller_validates_and_splits_quoted_commands() {
        assert!(launch_official_uninstaller("").is_err());
        assert!(launch_official_uninstaller("   ").is_err());
        assert!(launch_official_uninstaller("msiexec.exe /x {1}\r\nwhoami").is_err());

        let (exe, args) = split_uninstall_command(r#""C:\Program Files\Demo\unins000.exe" /SILENT /NORESTART"#);
        assert_eq!(exe, r"C:\Program Files\Demo\unins000.exe");
        assert_eq!(args, "/SILENT /NORESTART");

        let (msi, msi_args) = split_uninstall_command("msiexec.exe /X{1234-5678}");
        assert_eq!(msi, "msiexec.exe");
        assert_eq!(msi_args, "/X{1234-5678}");
    }

    #[test]
    fn move_refuses_windowsapps_and_nested_or_nonempty_targets() {
        let winapps_cfg = MoveLocalConfig {
            app_id: Some("store-app".to_string()),
            source_path: r"C:\Program Files\WindowsApps\ExampleApp_1.0.0_x64__abc".to_string(),
            target_path: r"D:\CloneBoxMoved\ExampleApp".to_string(),
            strategy: MoveStrategy::Junction,
            registry_keys: Vec::new(),
            env_var_names: Vec::new(),
        };
        let err = move_local_app_sync(&winapps_cfg, None, None)
            .expect_err("WindowsApps must be refused upfront");
        assert!(err.contains("[WINDOWS_APPS_PROTECTED]"), "got: {}", err);

        let root = make_temp_dir("mover_guards");
        let src = root.join("src_app");
        let nested = src.join("sub");
        let nonempty = root.join("nonempty_dst");
        fs::create_dir_all(&nested).unwrap();
        fs::create_dir_all(&nonempty).unwrap();
        fs::write(src.join("a.bin"), b"abc").unwrap();
        fs::write(nonempty.join("existing.txt"), b"keep").unwrap();

        let nested_cfg = MoveLocalConfig {
            app_id: None,
            source_path: src.to_string_lossy().to_string(),
            target_path: nested.to_string_lossy().to_string(),
            strategy: MoveStrategy::Junction,
            registry_keys: Vec::new(),
            env_var_names: Vec::new(),
        };
        assert!(move_local_app_sync(&nested_cfg, None, None).is_err());

        let nonempty_cfg = MoveLocalConfig {
            app_id: None,
            source_path: src.to_string_lossy().to_string(),
            target_path: nonempty.to_string_lossy().to_string(),
            strategy: MoveStrategy::Junction,
            registry_keys: Vec::new(),
            env_var_names: Vec::new(),
        };
        assert!(move_local_app_sync(&nonempty_cfg, None, None)
            .unwrap_err()
            .to_ascii_lowercase()
            .contains("not empty"));

        let _ = remove_path_robust(&root);
    }

    #[test]
    fn move_preflight_probe_allows_writable_temp_and_cleans_probe_file() {
        let root = make_temp_dir("mover_probe_clean");
        let src = root.join("app_src");
        let dst = root.join("app_dst");
        fs::create_dir_all(&src).unwrap();
        fs::write(src.join("ok.txt"), b"hello").unwrap();

        let cfg = MoveLocalConfig {
            app_id: None,
            source_path: src.to_string_lossy().to_string(),
            target_path: dst.to_string_lossy().to_string(),
            strategy: MoveStrategy::Remap,
            registry_keys: Vec::new(),
            env_var_names: Vec::new(),
        };
        let res = move_local_app_sync(&cfg, None, None).expect("move should succeed");
        assert!(res.success);

        let leftovers: Vec<String> = fs::read_dir(&root)
            .unwrap()
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().to_string();
                if name.starts_with(".clonebox_perm_probe_") {
                    Some(name)
                } else {
                    None
                }
            })
            .collect();
        assert!(leftovers.is_empty(), "leftover probe files: {:?}", leftovers);
        let _ = remove_path_robust(&root);
    }
}
