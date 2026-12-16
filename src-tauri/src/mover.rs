use crate::models::{
    emit_job_progress, ActivityLogEntry, JobProgressEvent, JobRegistry, MoveLocalConfig,
    MoveLocalResult, MoveStrategy, PurgeConfig, PurgeResult,
};
use crate::vault;
use chrono::Utc;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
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
    err.kind() == std::io::ErrorKind::PermissionDenied || err.raw_os_error() == Some(5)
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
    a_starts_b || b_starts_a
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

fn copy_file_verified_sha256(src: &Path, dst: &Path) -> Result<u64, String> {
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
    }

    writer
        .flush()
        .map_err(|e| format!("Failed flushing '{}': {}", dst.display(), e))?;
    drop(writer);

    // Re-read target file to compute SHA-256 and confirm exact byte integrity on target drive
    let mut verify_reader = File::open(dst)
        .map_err(|e| format!("Failed to reopen target file '{}': {}", dst.display(), e))?;
    let mut dst_hasher = Sha256::new();
    loop {
        let n = verify_reader
            .read(&mut buf)
            .map_err(|e| format!("Failed reading target file '{}' for SHA-256 verify: {}", dst.display(), e))?;
        if n == 0 {
            break;
        }
        dst_hasher.update(&buf[..n]);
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

pub(crate) fn create_ntfs_junction(source_link: &Path, target_dir: &Path) -> Result<(), String> {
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
                    replaced
                } else if !entry.is_path_list {
                    // For dedicated root variables (e.g. PUB_CACHE / CARGO_HOME), update directly if requested.
                    target_clean.to_string()
                } else {
                    continue;
                };

                if new_val != entry.value {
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

    // 2. Scan source tree (never follow junctions/symlinks)
    let mut dirs_to_create: Vec<PathBuf> = Vec::new();
    let mut files_to_copy: Vec<(PathBuf, PathBuf, u64)> = Vec::new();
    let mut total_bytes: u64 = 0;

    for entry in WalkDir::new(src_path).follow_links(false).into_iter() {
        let entry = entry.map_err(|e| format!("Failed scanning '{}': {}", src_clean, e))?;
        let rel = entry
            .path()
            .strip_prefix(src_path)
            .map_err(|e| format!("Path strip error: {}", e))?
            .to_path_buf();

        if entry.file_type().is_symlink() {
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
        match copy_file_verified_sha256(src_file, &dst_file) {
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
                        Some(rel_path.to_string_lossy().to_string()),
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

    if is_cancelled(cancel_flag) {
        let _ = remove_path_robust(dst_path);
        return Err("Move cancelled by user.".to_string());
    }

    // 5. Rename source -> <source>.clonebox_bak_<ts>
    let ts_ms = Utc::now().timestamp_millis();
    let bak_path = PathBuf::from(format!("{}.clonebox_bak_{}", src_clean, ts_ms));
    if let Err(e) = fs::rename(src_path, &bak_path) {
        let _ = remove_path_robust(dst_path);
        let err_msg = format_io_err(
            &format!(
                "Failed to rename source folder '{}' to backup before linking",
                src_clean
            ),
            e,
        );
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

fn copy_tree_for_snapshot(src: &Path, dst: &Path) -> Result<(), String> {
    let Ok(meta) = fs::symlink_metadata(src) else {
        return Ok(());
    };
    if meta.file_type().is_symlink() {
        return Ok(());
    }
    if meta.is_file() {
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed creating snapshot parent dir: {}", e))?;
        }
        fs::copy(src, dst)
            .map_err(|e| format!("Failed backing up file '{}': {}", src.display(), e))?;
        return Ok(());
    }

    fs::create_dir_all(dst)
        .map_err(|e| format!("Failed creating snapshot directory '{}': {}", dst.display(), e))?;

    for entry in WalkDir::new(src).follow_links(false).into_iter() {
        let entry = entry.map_err(|e| format!("Snapshot walk error: {}", e))?;
        if entry.file_type().is_symlink() {
            continue;
        }
        let rel = entry
            .path()
            .strip_prefix(src)
            .map_err(|e| format!("Snapshot strip prefix error: {}", e))?;
        if rel.as_os_str().is_empty() {
            continue;
        }
        let out = dst.join(rel);
        if entry.file_type().is_dir() {
            fs::create_dir_all(&out)
                .map_err(|e| format!("Failed creating snapshot subdir '{}': {}", out.display(), e))?;
        } else if entry.file_type().is_file() {
            if let Some(parent) = out.parent() {
                fs::create_dir_all(parent).map_err(|e| {
                    format!("Failed creating snapshot parent '{}': {}", parent.display(), e)
                })?;
            }
            fs::copy(entry.path(), &out).map_err(|e| {
                format!(
                    "Failed backing up '{}' to snapshot: {}",
                    entry.path().display(),
                    e
                )
            })?;
        }
    }

    Ok(())
}

pub fn purge_app_sync_in_data_dir(config: &PurgeConfig, data_dir: &Path) -> Result<PurgeResult, String> {
    let started = Instant::now();

    // Collect & deduplicate filesystem target paths (skipping children if parent is already included)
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

    // Create safety backup snapshot under <data_dir>\PurgeBackups\<appId>_<ts> if requested
    let backup_path = if config.create_backup_snapshot {
        let ts = Utc::now().format("%Y%m%d_%H%M%S_%3f");
        let folder_name = format!("{}_{}", sanitize_path_component(&config.app_id), ts);
        let backup_dir = data_dir.join("PurgeBackups").join(folder_name);
        fs::create_dir_all(&backup_dir).map_err(|e| {
            format!(
                "Failed to create purge backup directory '{}': {}",
                backup_dir.display(),
                e
            )
        })?;

        for (idx, p) in unique_paths.iter().enumerate() {
            let src = Path::new(p);
            if fs::symlink_metadata(src).is_err() {
                continue;
            }
            let base = src
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| "root".to_string());
            let snap_target = backup_dir
                .join("files")
                .join(format!("{}_{}", idx, sanitize_path_component(&base)));
            copy_tree_for_snapshot(src, &snap_target)?;
        }

        // Export registry keys into backup snapshot if any exist
        let mut reg_dumps = Vec::new();
        for raw_key in &config.registry_keys {
            if let Some((hive, key_path)) = parse_registry_hive_and_path(raw_key) {
                if registry_key_exists(&hive, &key_path) {
                    if let Ok(dump) = crate::discovery::registry::export_registry_subtree(&hive, &key_path) {
                        reg_dumps.push(dump);
                    }
                }
            }
        }
        if !reg_dumps.is_empty() {
            if let Ok(json) = serde_json::to_string_pretty(&reg_dumps) {
                let _ = fs::write(backup_dir.join("registry_backup.json"), json);
            }
        }
        if let Ok(meta_json) = serde_json::to_string_pretty(config) {
            let _ = fs::write(backup_dir.join("purge_manifest.json"), meta_json);
        }

        Some(backup_dir.to_string_lossy().to_string())
    } else {
        None
    };

    let mut removed_paths: Vec<String> = Vec::new();
    let mut removed_registry_keys: Vec<String> = Vec::new();
    let mut freed_bytes: u64 = 0;
    let mut errors: Vec<String> = Vec::new();

    for p in &unique_paths {
        let target = Path::new(p);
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

    if !config.env_var_names.is_empty() {
        let current_envs = crate::discovery::registry::read_env_vars();
        let mut env_removed = false;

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
                match crate::discovery::registry::remove_env_var(&scope, trimmed) {
                    Ok(()) => env_removed = true,
                    Err(e) => errors.push(tag_admin_required_if_denied(format!(
                        "ENV remove '{}' ({}): {}",
                        trimmed, scope, e
                    ))),
                }
            }
        }

        if env_removed {
            crate::discovery::registry::broadcast_env_change();
        }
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

pub fn purge_app_sync(config: &PurgeConfig) -> Result<PurgeResult, String> {
    purge_app_sync_in_data_dir(config, &vault::get_clonebox_data_dir())
}

#[tauri::command]
pub async fn purge_app(config: PurgeConfig) -> Result<PurgeResult, String> {
    tauri::async_runtime::spawn_blocking(move || purge_app_sync(&config))
        .await
        .map_err(|e| format!("Purge task panicked: {}", e))?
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
        };

        let res = purge_app_sync_in_data_dir(&cfg, &data_dir).expect("purge succeeds");
        assert!(res.success);
        assert_eq!(res.freed_bytes, 1536);
        assert_eq!(res.removed_paths.len(), 2);
        assert!(!install_dir.exists());
        assert!(!cache_dir.exists());

        let backup_dir = PathBuf::from(res.backup_path.expect("backup path created"));
        assert!(backup_dir.is_dir());
        assert!(backup_dir.join("purge_manifest.json").is_file());
        assert!(backup_dir.join("files").is_dir());

        let logs = vault::read_activity_logs_in_dir(&data_dir).expect("read purge activity log");
        assert_eq!(logs.len(), 1);
        assert_eq!(logs[0].action, "purge");
        assert_eq!(logs[0].bytes_processed, 1536);

        let _ = remove_path_robust(&root);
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
}
