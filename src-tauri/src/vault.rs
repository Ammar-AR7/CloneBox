use crate::models::{ActivityLogEntry, AppSettings, VaultPackageSummary};
use chrono::{DateTime, Utc};
use std::collections::HashSet;
use std::fs::{self, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

static ACTIVITY_LOG_MUTEX: Mutex<()> = Mutex::new(());

/// Resolves the CloneBox application data directory (`%LOCALAPPDATA%\CloneBox`).
pub fn get_clonebox_data_dir() -> PathBuf {
    if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
        let trimmed = local_app_data.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed).join("CloneBox");
        }
    }
    if let Ok(user_profile) = std::env::var("USERPROFILE") {
        let trimmed = user_profile.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed)
                .join("AppData")
                .join("Local")
                .join("CloneBox");
        }
    }
    std::env::temp_dir().join("CloneBox")
}

pub fn get_settings_path_in_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("settings.json")
}

pub fn get_activity_log_path_in_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("activity_logs.jsonl")
}

fn normalize_path_key(path: &Path) -> String {
    let mut s = path.to_string_lossy().trim().replace('/', "\\");
    while s.ends_with('\\') && s.len() > 3 {
        s.pop();
    }
    s.to_ascii_lowercase()
}

fn sanitize_settings(mut settings: AppSettings) -> AppSettings {
    let default_settings = AppSettings::default();

    let trimmed_vault = settings.vault_dir.trim().to_string();
    settings.vault_dir = if trimmed_vault.is_empty() {
        default_settings.vault_dir
    } else {
        trimmed_vault
    };

    let primary_key = normalize_path_key(Path::new(&settings.vault_dir));
    let mut seen_extra = HashSet::new();
    let mut cleaned_extra = Vec::new();
    for dir in settings.extra_vault_dirs {
        let trimmed = dir.trim();
        if trimmed.is_empty() {
            continue;
        }
        let key = normalize_path_key(Path::new(trimmed));
        if key == primary_key || !seen_extra.insert(key) {
            continue;
        }
        cleaned_extra.push(trimmed.to_string());
    }
    settings.extra_vault_dirs = cleaned_extra;
    settings.default_compression_level = settings.default_compression_level.clamp(1, 19);
    settings.update_check_interval_minutes = if settings.update_check_interval_minutes == 0 {
        30
    } else {
        settings.update_check_interval_minutes.clamp(15, 1440)
    };
    settings.last_update_check_at = settings
        .last_update_check_at
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    settings.skipped_update_version = settings
        .skipped_update_version
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    settings.custom_exclusion_globs = settings
        .custom_exclusion_globs
        .into_iter()
        .map(|g| g.trim().to_string())
        .filter(|g| !g.is_empty())
        .collect();

    let mut seen_custom_ids = HashSet::new();
    settings.custom_dev_stacks.retain(|s| {
        let id = s.id.trim();
        let name = s.name.trim();
        !id.is_empty() && !name.is_empty() && seen_custom_ids.insert(id.to_ascii_lowercase())
    });

    settings
}

/// Loads `AppSettings` from a specific JSON file path, creating defaults (and the default vault
/// folder) if the settings file is missing or unreadable.
pub fn load_settings_from_path(path: &Path) -> AppSettings {
    if let Ok(content) = fs::read_to_string(path) {
        if let Ok(parsed) = serde_json::from_str::<AppSettings>(&content) {
            let sanitized = sanitize_settings(parsed);
            let _ = fs::create_dir_all(&sanitized.vault_dir);
            return sanitized;
        }
    }

    let defaults = AppSettings::default();
    let _ = fs::create_dir_all(&defaults.vault_dir);
    if !path.exists() {
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(&defaults) {
            let _ = fs::write(path, json);
        }
    }
    defaults
}

pub fn load_settings_default() -> AppSettings {
    let path = get_settings_path_in_dir(&get_clonebox_data_dir());
    load_settings_from_path(&path)
}

pub fn load_settings_sync(_app: &tauri::AppHandle) -> AppSettings {
    load_settings_default()
}

pub fn save_settings_to_path(settings: &AppSettings, path: &Path) -> Result<AppSettings, String> {
    let normalized = sanitize_settings(settings.clone());
    fs::create_dir_all(&normalized.vault_dir)
        .map_err(|e| format!("Failed to create vault directory '{}': {}", normalized.vault_dir, e))?;

    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create settings directory: {}", e))?;
        }
    }

    let json = serde_json::to_string_pretty(&normalized)
        .map_err(|e| format!("Failed to serialize settings: {}", e))?;
    fs::write(path, json).map_err(|e| format!("Failed to write settings file: {}", e))?;
    Ok(normalized)
}

pub fn save_settings_sync(settings: &AppSettings) -> Result<AppSettings, String> {
    let path = get_settings_path_in_dir(&get_clonebox_data_dir());
    save_settings_to_path(settings, &path)
}

/// Appends one `ActivityLogEntry` as a JSON line in `<dir>/activity_logs.jsonl` thread-safely.
pub fn append_activity_log_in_dir(dir: &Path, entry: ActivityLogEntry) -> Result<(), String> {
    let _guard = ACTIVITY_LOG_MUTEX
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());

    fs::create_dir_all(dir)
        .map_err(|e| format!("Failed to create activity log directory: {}", e))?;
    let log_path = get_activity_log_path_in_dir(dir);

    let line = serde_json::to_string(&entry)
        .map_err(|e| format!("Failed to serialize activity log entry: {}", e))?;

    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)
        .map_err(|e| format!("Failed to open activity log file: {}", e))?;

    writeln!(file, "{}", line).map_err(|e| format!("Failed to write activity log entry: {}", e))?;
    file.flush()
        .map_err(|e| format!("Failed to flush activity log file: {}", e))?;
    Ok(())
}

pub fn append_activity_log_default(entry: ActivityLogEntry) {
    let _ = append_activity_log_in_dir(&get_clonebox_data_dir(), entry);
}

/// Reads all activity log entries from `<dir>/activity_logs.jsonl`, newest first.
pub fn read_activity_logs_in_dir(dir: &Path) -> Result<Vec<ActivityLogEntry>, String> {
    let _guard = ACTIVITY_LOG_MUTEX
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());

    let log_path = get_activity_log_path_in_dir(dir);
    if !log_path.exists() {
        return Ok(Vec::new());
    }

    let file =
        fs::File::open(&log_path).map_err(|e| format!("Failed to open activity logs: {}", e))?;
    let reader = BufReader::new(file);
    let mut entries = Vec::new();

    for line_res in reader.lines() {
        let line = match line_res {
            Ok(l) => l,
            Err(_) => continue,
        };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Ok(entry) = serde_json::from_str::<ActivityLogEntry>(trimmed) {
            entries.push(entry);
        }
    }

    entries.reverse();
    Ok(entries)
}

fn escape_csv_field(value: &str) -> String {
    let needs_quotes =
        value.contains(',') || value.contains('"') || value.contains('\n') || value.contains('\r');
    if needs_quotes {
        let escaped = value.replace('"', "\"\"");
        format!("\"{}\"", escaped)
    } else {
        value.to_string()
    }
}

/// Exports activity logs to `json` or RFC-4180 `csv` (with UTF-8 BOM for Excel compatibility).
pub fn export_activity_logs_to_file(
    logs: &[ActivityLogEntry],
    format: &str,
    target_path: &str,
) -> Result<String, String> {
    let trimmed_target = target_path.trim();
    if trimmed_target.is_empty() {
        return Err("Export target path cannot be empty.".to_string());
    }

    let out_path = Path::new(trimmed_target);
    if let Some(parent) = out_path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create export directory: {}", e))?;
        }
    }

    match format.trim().to_ascii_lowercase().as_str() {
        "json" => {
            let json = serde_json::to_string_pretty(logs)
                .map_err(|e| format!("Failed to serialize activity logs: {}", e))?;
            fs::write(out_path, json.as_bytes())
                .map_err(|e| format!("Failed to write JSON export: {}", e))?;
        }
        "csv" => {
            let mut buf: Vec<u8> = Vec::with_capacity(256 + logs.len() * 128);
            // UTF-8 BOM so Microsoft Excel opens Arabic/UTF-8 text cleanly
            buf.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
            buf.extend_from_slice(
                b"id,timestamp,action,title,status,details,bytesProcessed,durationMs\r\n",
            );
            for entry in logs {
                let row = format!(
                    "{},{},{},{},{},{},{},{}\r\n",
                    escape_csv_field(&entry.id),
                    escape_csv_field(&entry.timestamp),
                    escape_csv_field(&entry.action),
                    escape_csv_field(&entry.title),
                    escape_csv_field(&entry.status),
                    escape_csv_field(&entry.details),
                    entry.bytes_processed,
                    entry.duration_ms
                );
                buf.extend_from_slice(row.as_bytes());
            }
            fs::write(out_path, &buf)
                .map_err(|e| format!("Failed to write CSV export: {}", e))?;
        }
        other => {
            return Err(format!(
                "Unsupported export format '{}'. Expected 'json' or 'csv'.",
                other
            ));
        }
    }

    Ok(trimmed_target.to_string())
}

fn file_mtime_rfc3339(path: &Path) -> String {
    fs::metadata(path)
        .and_then(|m| m.modified())
        .map(|st| {
            let dt: DateTime<Utc> = st.into();
            dt.to_rfc3339()
        })
        .unwrap_or_default()
}

pub fn list_vault_packages_in_dir(dir: &Path) -> Vec<VaultPackageSummary> {
    list_vault_packages_in_dirs(&[dir.to_path_buf()])
}

fn resolve_non_empty_icon(raw: Option<String>) -> Option<String> {
    raw.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

fn read_first_icon_block_unencrypted(path: &Path) -> Option<String> {
    let (mut reader, _, _) = crate::archive::sfx::open_package_reader(path).ok()?;
    let (header, index) = crate::archive::format::read_archive_metadata(&mut reader).ok()?;
    if header.is_encrypted() {
        return None;
    }
    let (idx, blk) = index
        .blocks
        .iter()
        .enumerate()
        .find(|(_, b)| b.layer == "icon" || b.key.starts_with("icon."))?;
    let bytes =
        crate::archive::format::read_block_verified(&mut reader, &header, idx, blk, None).ok()?;
    let text = String::from_utf8(bytes).ok()?;
    resolve_non_empty_icon(Some(text))
}

fn resolve_vault_fallback_icon(
    path: &Path,
    has_sfx_sibling: bool,
    is_standalone_sfx: bool,
    is_installer_folder: bool,
) -> Option<String> {
    if is_installer_folder {
        let ico_path = path.parent().unwrap_or_else(|| Path::new(".")).join("package.ico");
        if ico_path.is_file() {
            if let Some(uri) = crate::discovery::icons::extract_icon_base64(
                &ico_path.to_string_lossy(),
                "",
            ) {
                return Some(uri);
            }
        }
    }

    if is_standalone_sfx {
        let exe_str = path.to_string_lossy();
        if let Some(uri) = crate::discovery::icons::extract_icon_base64(&exe_str, "") {
            return Some(uri);
        }
    } else if has_sfx_sibling || is_installer_folder {
        let (paired_exes, _) = check_companion_setup_exe(path);
        for candidate in paired_exes {
            if candidate.is_file() {
                if let Some(uri) = crate::discovery::icons::extract_icon_base64(
                    &candidate.to_string_lossy(),
                    "",
                ) {
                    return Some(uri);
                }
            }
        }
    }

    None
}

fn inspect_vault_package_entry(
    path: &Path,
    has_sfx_sibling: bool,
    is_standalone_sfx: bool,
    is_installer_folder: bool,
) -> Option<VaultPackageSummary> {
    let path_str = path.to_string_lossy().to_string();
    let inspection = crate::archive::inspect_package_sync(&path_str, None).ok()?;

    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| path_str.clone());
    let file_stem = path
        .file_stem()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| file_name.clone());

    let (package_name, created_at, app_count, app_names, app_icons) = match inspection.manifest {
        Some(manifest) => {
            let count = if manifest.apps.is_empty() {
                manifest.app_ids.len()
            } else {
                manifest.apps.len()
            };
            let (names, icons) = if manifest.apps.is_empty() {
                (manifest.app_ids, Vec::new())
            } else {
                let mut n = Vec::with_capacity(manifest.apps.len());
                let mut ic = Vec::with_capacity(manifest.apps.len());
                for a in manifest.apps {
                    n.push(a.name);
                    ic.push(resolve_non_empty_icon(a.icon_base64));
                }
                (n, ic)
            };
            (manifest.package_name, manifest.created_at, count, names, icons)
        }
        None => {
            let distinct_apps: HashSet<&str> = inspection
                .blocks
                .iter()
                .map(|b| b.app_id.as_str())
                .filter(|id| !id.is_empty() && *id != "manifest" && *id != "__manifest__")
                .collect();
            (
                file_stem,
                file_mtime_rfc3339(path),
                distinct_apps.len(),
                Vec::new(),
                Vec::new(),
            )
        }
    };

    let mut icon_base64 = app_icons.iter().find_map(|o| o.clone());
    if icon_base64.is_none() && !inspection.encrypted {
        icon_base64 = read_first_icon_block_unencrypted(path);
    }
    if icon_base64.is_none() {
        icon_base64 = resolve_vault_fallback_icon(
            path,
            has_sfx_sibling,
            is_standalone_sfx,
            is_installer_folder,
        );
    }

    Some(VaultPackageSummary {
        path: path_str,
        file_name,
        package_name,
        file_size_bytes: inspection.file_size_bytes,
        created_at,
        encrypted: inspection.encrypted,
        app_count,
        app_names,
        total_layer_count: inspection.blocks.len(),
        has_sfx_sibling,
        is_standalone_sfx,
        oversize_sfx: inspection.oversize_sfx,
        is_installer_folder,
        icon_base64,
        app_icons,
    })
}

fn check_companion_setup_exe(cbx_path: &Path) -> (Vec<PathBuf>, bool) {
    let sibling_exe = cbx_path.with_extension("exe");
    let setup_exe = cbx_path.file_stem().and_then(|s| s.to_str()).map(|stem| {
        cbx_path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join(format!("{}-Setup.exe", stem))
    });
    let has_sibling = sibling_exe.is_file() || setup_exe.as_ref().is_some_and(|p| p.is_file());
    let mut paired = vec![sibling_exe];
    if let Some(s) = setup_exe {
        paired.push(s);
    }
    (paired, has_sibling)
}

/// Scans the given vault directories for `.clonebox` packages (including 1-level-deep
/// `<VaultDir>\<SubFolder>\*.clonebox` installer folders and standalone `CBXSFX01` `.exe`
/// SFX bundles without a `.clonebox` sibling), inspecting metadata via `crate::archive::inspect_package_sync`.
pub fn list_vault_packages_in_dirs(dirs: &[PathBuf]) -> Vec<VaultPackageSummary> {
    let mut unique_dirs: Vec<PathBuf> = Vec::new();
    let mut seen_dirs = HashSet::new();
    for dir in dirs {
        if dir.as_os_str().is_empty() || !dir.is_dir() {
            continue;
        }
        let dir_key = normalize_path_key(dir);
        if seen_dirs.insert(dir_key) {
            unique_dirs.push(dir.clone());
        }
    }

    let mut seen_files = HashSet::new();
    let mut paired_exe_paths = HashSet::new();
    let mut packages = Vec::new();

    // Pass 1: Scan all top-level `.clonebox` files and 1-level-deep installer folders (`<SubFolder>\*.clonebox`).
    for dir in &unique_dirs {
        let Ok(entries) = fs::read_dir(dir) else {
            continue;
        };

        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_file() {
                let is_clonebox = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|ext| ext.eq_ignore_ascii_case("clonebox"))
                    .unwrap_or(false);
                if !is_clonebox {
                    continue;
                }

                let file_key = normalize_path_key(&path);
                if !seen_files.insert(file_key) {
                    continue;
                }

                let (paired_exes, has_sfx_sibling) = check_companion_setup_exe(&path);
                for sibling_exe in paired_exes {
                    paired_exe_paths.insert(normalize_path_key(&sibling_exe));
                }

                if let Some(summary) =
                    inspect_vault_package_entry(&path, has_sfx_sibling, false, false)
                {
                    packages.push(summary);
                }
            } else if path.is_dir() {
                let Ok(sub_entries) = fs::read_dir(&path) else {
                    continue;
                };
                for sub_entry in sub_entries.flatten() {
                    let sub_path = sub_entry.path();
                    if !sub_path.is_file() {
                        continue;
                    }
                    let is_clonebox = sub_path
                        .extension()
                        .and_then(|e| e.to_str())
                        .map(|ext| ext.eq_ignore_ascii_case("clonebox"))
                        .unwrap_or(false);
                    if !is_clonebox {
                        continue;
                    }

                    let file_key = normalize_path_key(&sub_path);
                    if !seen_files.insert(file_key) {
                        continue;
                    }

                    let (paired_exes, has_sfx_sibling) = check_companion_setup_exe(&sub_path);
                    for sibling_exe in paired_exes {
                        paired_exe_paths.insert(normalize_path_key(&sibling_exe));
                    }

                    if let Some(summary) =
                        inspect_vault_package_entry(&sub_path, has_sfx_sibling, false, true)
                    {
                        packages.push(summary);
                    }
                }
            }
        }
    }

    // Pass 2: Scan standalone CloneBox SFX `.exe` files that do not have a `.clonebox` sibling.
    for dir in &unique_dirs {
        let Ok(entries) = fs::read_dir(dir) else {
            continue;
        };

        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let is_exe = path
                .extension()
                .and_then(|e| e.to_str())
                .map(|ext| ext.eq_ignore_ascii_case("exe"))
                .unwrap_or(false);
            if !is_exe {
                continue;
            }

            let file_key = normalize_path_key(&path);
            if paired_exe_paths.contains(&file_key) || !seen_files.insert(file_key) {
                continue;
            }

            if !crate::archive::sfx::is_sfx_executable(&path) {
                continue;
            }

            if let Some(summary) = inspect_vault_package_entry(&path, true, true, false) {
                packages.push(summary);
            }
        }
    }

    packages.sort_by(|a, b| {
        b.created_at
            .cmp(&a.created_at)
            .then_with(|| a.file_name.to_lowercase().cmp(&b.file_name.to_lowercase()))
    });

    packages
}

pub fn delete_vault_package_sync(path: &str) -> Result<bool, String> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return Err("Package path cannot be empty.".to_string());
    }
    let pkg_path = Path::new(trimmed);
    let ext = pkg_path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    let is_valid_clonebox = ext == "clonebox";
    let is_valid_sfx_exe = if ext == "exe" && pkg_path.is_file() {
        let file = fs::File::open(pkg_path)
            .map_err(|e| format!("Failed to open vault SFX executable '{}': {}", trimmed, e))?;
        let mut reader = BufReader::new(file);
        crate::archive::sfx::read_sfx_trailer(&mut reader).is_ok()
    } else {
        false
    };

    if !is_valid_clonebox && !is_valid_sfx_exe {
        return Err("Refusing to delete a non-CloneBox file from the vault.".to_string());
    }
    if !pkg_path.is_file() {
        return Err(format!("Vault package not found: {}", trimmed));
    }
    fs::remove_file(pkg_path)
        .map_err(|e| format!("Failed to delete vault package '{}': {}", trimmed, e))?;
    Ok(true)
}

#[tauri::command]
pub async fn list_vault_packages(
    _app: tauri::AppHandle,
) -> Result<Vec<VaultPackageSummary>, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let settings = load_settings_default();
        let mut dirs = Vec::with_capacity(1 + settings.extra_vault_dirs.len());
        dirs.push(PathBuf::from(settings.vault_dir));
        for extra in settings.extra_vault_dirs {
            dirs.push(PathBuf::from(extra));
        }
        Ok(list_vault_packages_in_dirs(&dirs))
    })
    .await
    .map_err(|e| format!("Failed to list vault packages: {}", e))?
}

#[tauri::command]
pub async fn delete_vault_package(path: String) -> Result<bool, String> {
    tauri::async_runtime::spawn_blocking(move || delete_vault_package_sync(&path))
        .await
        .map_err(|e| format!("Failed to delete vault package: {}", e))?
}

#[tauri::command]
pub async fn get_activity_logs(_app: tauri::AppHandle) -> Result<Vec<ActivityLogEntry>, String> {
    tauri::async_runtime::spawn_blocking(|| read_activity_logs_in_dir(&get_clonebox_data_dir()))
        .await
        .map_err(|e| format!("Failed to read activity logs: {}", e))?
}

#[tauri::command]
pub async fn export_activity_logs(
    _app: tauri::AppHandle,
    format: String,
    target_path: String,
) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let logs = read_activity_logs_in_dir(&get_clonebox_data_dir())?;
        export_activity_logs_to_file(&logs, &format, &target_path)
    })
    .await
    .map_err(|e| format!("Failed to export activity logs: {}", e))?
}

#[tauri::command]
pub async fn get_app_settings(_app: tauri::AppHandle) -> Result<AppSettings, String> {
    tauri::async_runtime::spawn_blocking(load_settings_default)
        .await
        .map_err(|e| format!("Failed to load app settings: {}", e))
}

pub fn register_vault_dir_in_settings_path(
    dir_path: &str,
    settings_path: &Path,
) -> Result<AppSettings, String> {
    let trimmed = dir_path.trim().trim_matches('"');
    if trimmed.is_empty() {
        return Err("Vault directory path cannot be empty.".to_string());
    }
    let dir = Path::new(trimmed);
    if !dir.is_dir() {
        return Err(format!("Vault directory does not exist: {}", trimmed));
    }

    let mut settings = load_settings_from_path(settings_path);
    let target_key = normalize_path_key(dir);
    let primary_key = normalize_path_key(Path::new(&settings.vault_dir));
    let already_exists = target_key == primary_key
        || settings
            .extra_vault_dirs
            .iter()
            .any(|d| normalize_path_key(Path::new(d)) == target_key);
    if !already_exists {
        settings.extra_vault_dirs.push(trimmed.to_string());
        return save_settings_to_path(&settings, settings_path);
    }
    Ok(settings)
}

pub fn register_vault_dir_sync(dir_path: &str) -> Result<AppSettings, String> {
    let settings_path = get_settings_path_in_dir(&get_clonebox_data_dir());
    register_vault_dir_in_settings_path(dir_path, &settings_path)
}

#[tauri::command]
pub async fn register_vault_dir(dir_path: String) -> Result<AppSettings, String> {
    tauri::async_runtime::spawn_blocking(move || register_vault_dir_sync(&dir_path))
        .await
        .map_err(|e| format!("Failed to register vault directory: {}", e))?
}

#[tauri::command]
pub async fn save_app_settings(
    _app: tauri::AppHandle,
    settings: AppSettings,
) -> Result<AppSettings, String> {
    tauri::async_runtime::spawn_blocking(move || save_settings_sync(&settings))
        .await
        .map_err(|e| format!("Failed to save app settings: {}", e))?
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{AppFootprint, PackConfig};
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEST_COUNTER: AtomicU64 = AtomicU64::new(1);

    fn make_temp_dir(label: &str) -> PathBuf {
        let id = TEST_COUNTER.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!(
            "clonebox_vault_test_{}_{}_{}",
            label,
            std::process::id(),
            id
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp test dir");
        dir
    }

    fn sample_log(id: &str, title: &str, details: &str) -> ActivityLogEntry {
        ActivityLogEntry {
            id: id.to_string(),
            timestamp: "2026-12-16T10:00:00Z".to_string(),
            action: "move".to_string(),
            title: title.to_string(),
            status: "success".to_string(),
            details: details.to_string(),
            bytes_processed: 4096,
            duration_ms: 250,
        }
    }

    #[test]
    fn settings_load_creates_default_and_roundtrips() {
        let root = make_temp_dir("settings");
        let settings_path = root.join("nested").join("settings.json");

        let loaded_default = load_settings_from_path(&settings_path);
        assert!(settings_path.is_file());
        assert!(loaded_default.vault_dir.contains("CloneBox Vault"));
        assert_eq!(loaded_default.default_compression_level, 6);

        let vault_custom = root.join("CustomVault");
        let updated = AppSettings {
            vault_dir: vault_custom.to_string_lossy().to_string(),
            extra_vault_dirs: vec![
                vault_custom.to_string_lossy().to_string(),
                root.join("ExtraVault").to_string_lossy().to_string(),
                "   ".to_string(),
            ],
            default_compression_level: 99,
            close_to_tray: true,
            enable_notifications: false,
            custom_exclusion_globs: vec!["*.tmp".to_string(), " ".to_string()],
            custom_dev_stacks: Vec::new(),
            custom_apps: Vec::new(),
            app_path_overrides: std::collections::HashMap::new(),
            auto_check_updates: true,
            update_check_interval_minutes: 30,
            last_update_check_at: None,
            skipped_update_version: None,
            default_compression_policy: crate::models::CompressionPolicy::SmartProbeAll,
            default_compute_backend: crate::models::ComputeBackend::Cpu,
            max_workers: None,
        };

        let saved = save_settings_to_path(&updated, &settings_path).expect("save settings");
        assert!(vault_custom.is_dir());
        assert_eq!(saved.default_compression_level, 19);
        assert_eq!(saved.extra_vault_dirs.len(), 1);
        assert_eq!(saved.custom_exclusion_globs, vec!["*.tmp".to_string()]);

        let reloaded = load_settings_from_path(&settings_path);
        assert_eq!(reloaded.vault_dir, saved.vault_dir);
        assert_eq!(reloaded.close_to_tray, true);
        assert_eq!(reloaded.enable_notifications, false);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn activity_log_append_read_and_export_json_csv() {
        let root = make_temp_dir("logs");

        let entry1 = sample_log("log-1", "First, \"Quoted\" Op", "Line1\nLine2");
        let entry2 = sample_log("log-2", "Second Arabic نقل", "C:\\Apps\\Test");

        append_activity_log_in_dir(&root, entry1.clone()).expect("append log 1");
        append_activity_log_in_dir(&root, entry2.clone()).expect("append log 2");

        let logs = read_activity_logs_in_dir(&root).expect("read logs");
        assert_eq!(logs.len(), 2);
        // Newest entry is returned first
        assert_eq!(logs[0].id, "log-2");
        assert_eq!(logs[1].id, "log-1");

        let csv_path = root.join("exports").join("logs.csv");
        export_activity_logs_to_file(&logs, "csv", &csv_path.to_string_lossy())
            .expect("export csv");
        let csv_bytes = fs::read(&csv_path).expect("read csv bytes");
        assert!(csv_bytes.starts_with(&[0xEF, 0xBB, 0xBF]));
        let csv_text = String::from_utf8(csv_bytes[3..].to_vec()).expect("utf8 csv");
        assert!(csv_text.contains("\"First, \"\"Quoted\"\" Op\""));
        assert!(csv_text.contains("\"Line1\nLine2\""));
        assert!(csv_text.contains("Second Arabic نقل"));

        let json_path = root.join("exports").join("logs.json");
        export_activity_logs_to_file(&logs, "json", &json_path.to_string_lossy())
            .expect("export json");
        let parsed: Vec<ActivityLogEntry> =
            serde_json::from_str(&fs::read_to_string(&json_path).expect("read json"))
                .expect("parse exported json");
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].id, "log-2");

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn vault_lists_real_clonebox_packages_and_detects_sfx_sibling() {
        let root = make_temp_dir("packages");
        let vault_a = root.join("vault_a");
        let vault_b = root.join("vault_b");
        let payload_dir = root.join("sample_app");
        fs::create_dir_all(&vault_a).unwrap();
        fs::create_dir_all(&vault_b).unwrap();
        fs::create_dir_all(&payload_dir).unwrap();
        fs::write(payload_dir.join("hello.txt"), b"clonebox vault test payload").unwrap();

        let pkg_path = vault_a.join("demo_bundle.clonebox");
        let sfx_sibling = vault_a.join("demo_bundle.exe");
        fs::write(&sfx_sibling, b"MZ-stub-placeholder").unwrap();

        let footprint = AppFootprint {
            app_id: "demo_app".to_string(),
            app_name: "Demo App".to_string(),
            version: Some("1.0.0".to_string()),
            icon_base64: Some("data:image/png;base64,iVBORw0KGgo=".to_string()),
            install_location: Some(payload_dir.to_string_lossy().to_string()),
            runtime_size_bytes: 27,
            memory_items: Vec::new(),
            cache_paths: Vec::new(),
            registry_keys: Vec::new(),
            shortcuts: Vec::new(),
            env_vars: Vec::new(),
            linked_app_ids: Vec::new(),
            total_size_bytes: 27,
            relocation_items: Vec::new(),
            portability: None,
        };

        let pack_cfg = PackConfig {
            package_name: "Demo Vault Bundle".to_string(),
            output_path: pkg_path.to_string_lossy().to_string(),
            app_ids: vec!["demo_app".to_string()],
            extra_paths: Vec::new(),
            extra_registry_keys: Vec::new(),
            extra_env_vars: Vec::new(),
            include_runtime: true,
            selected_memory_subkeys: HashMap::new(),
            include_cache: false,
            include_linked_components: false,
            compression_level: 6,
            password: None,
            export_sfx_exe: false,
            output_mode: None,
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

        crate::archive::pack_bundle_sync(&pack_cfg, &[footprint], None, None)
            .expect("pack sample bundle");

        // Also drop an invalid file that should be ignored
        fs::write(vault_b.join("broken.clonebox"), b"not a valid package").unwrap();

        let summaries = list_vault_packages_in_dirs(&[vault_a.clone(), vault_b, vault_a.clone()]);
        assert_eq!(summaries.len(), 1);
        assert_eq!(summaries[0].package_name, "Demo Vault Bundle");
        assert_eq!(summaries[0].app_count, 1);
        assert_eq!(summaries[0].app_names, vec!["Demo App".to_string()]);
        assert!(summaries[0].has_sfx_sibling);
        assert!(!summaries[0].is_standalone_sfx);
        assert!(!summaries[0].encrypted);
        assert_eq!(
            summaries[0].icon_base64.as_deref(),
            Some("data:image/png;base64,iVBORw0KGgo=")
        );
        assert_eq!(
            summaries[0].app_icons,
            vec![Some("data:image/png;base64,iVBORw0KGgo=".to_string())]
        );

        let deleted = delete_vault_package_sync(&summaries[0].path).expect("delete package");
        assert!(deleted);
        assert!(!pkg_path.exists());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn vault_discovers_and_deletes_standalone_sfx_exe_and_rejects_unrelated_exe() {
        let root = make_temp_dir("standalone_sfx");
        let vault_dir = root.join("vault");
        let payload_dir = root.join("app_payload");
        fs::create_dir_all(&vault_dir).unwrap();
        fs::create_dir_all(&payload_dir).unwrap();
        fs::write(payload_dir.join("data.txt"), b"standalone sfx payload").unwrap();

        let pkg_path = vault_dir.join("standalone_bundle.clonebox");
        let sfx_path = vault_dir.join("standalone_bundle.exe");
        let unrelated_exe = vault_dir.join("unrelated_tool.exe");
        let fake_stub = root.join("fake_stub.exe");
        fs::write(&fake_stub, vec![b'M', b'Z', 0x90, 0x00, 0x03, 0x00, 0x00, 0x00]).unwrap();
        fs::write(&unrelated_exe, b"MZ-not-a-clonebox-sfx-binary").unwrap();

        let footprint = AppFootprint {
            app_id: "sfx_demo".to_string(),
            app_name: "SFX Demo App".to_string(),
            version: Some("2.0.0".to_string()),
            icon_base64: None,
            install_location: Some(payload_dir.to_string_lossy().to_string()),
            runtime_size_bytes: 22,
            memory_items: Vec::new(),
            cache_paths: Vec::new(),
            registry_keys: Vec::new(),
            shortcuts: Vec::new(),
            env_vars: Vec::new(),
            linked_app_ids: Vec::new(),
            total_size_bytes: 22,
            relocation_items: Vec::new(),
            portability: None,
        };

        let pack_cfg = PackConfig {
            package_name: "Standalone SFX Test".to_string(),
            output_path: pkg_path.to_string_lossy().to_string(),
            app_ids: vec!["sfx_demo".to_string()],
            extra_paths: Vec::new(),
            extra_registry_keys: Vec::new(),
            extra_env_vars: Vec::new(),
            include_runtime: true,
            selected_memory_subkeys: HashMap::new(),
            include_cache: false,
            include_linked_components: false,
            compression_level: 6,
            password: None,
            export_sfx_exe: false,
            output_mode: None,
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

        crate::archive::pack_bundle_sync(&pack_cfg, &[footprint], None, None)
            .expect("pack bundle");

        crate::archive::sfx::export_sfx_exe_with_stub(
            &fake_stub,
            &pkg_path.to_string_lossy(),
            &sfx_path.to_string_lossy(),
            None,
            None,
            "vault-sfx-test",
        )
        .expect("build sfx exe");

        // Coexisting `.clonebox` + `.exe` => single entry (`is_standalone_sfx == false`, `has_sfx_sibling == true`)
        let paired = list_vault_packages_in_dir(&vault_dir);
        assert_eq!(paired.len(), 1);
        assert_eq!(paired[0].file_name, "standalone_bundle.clonebox");
        assert!(paired[0].has_sfx_sibling);
        assert!(!paired[0].is_standalone_sfx);

        // Delete `.clonebox`, leaving standalone `.exe` + unrelated `.exe`
        fs::remove_file(&pkg_path).unwrap();

        let standalone = list_vault_packages_in_dir(&vault_dir);
        assert_eq!(standalone.len(), 1);
        assert_eq!(standalone[0].file_name, "standalone_bundle.exe");
        assert_eq!(standalone[0].package_name, "Standalone SFX Test");
        assert_eq!(standalone[0].app_names, vec!["SFX Demo App".to_string()]);
        assert!(standalone[0].has_sfx_sibling);
        assert!(standalone[0].is_standalone_sfx);

        // Unrelated `.exe` must be rejected by delete
        assert!(delete_vault_package_sync(&unrelated_exe.to_string_lossy()).is_err());
        assert!(unrelated_exe.is_file());

        // Verified standalone SFX `.exe` can be deleted cleanly
        assert!(delete_vault_package_sync(&sfx_path.to_string_lossy()).unwrap());
        assert!(!sfx_path.exists());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn vault_discovers_installer_folder_one_level_deep() {
        let root = make_temp_dir("installer_folder");
        let vault_dir = root.join("vault");
        let sub_folder = vault_dir.join("MyInstallerBundle");
        let payload_dir = root.join("payload");
        fs::create_dir_all(&sub_folder).unwrap();
        fs::create_dir_all(&payload_dir).unwrap();
        fs::write(payload_dir.join("app.dat"), b"installer folder vault test").unwrap();

        let pkg_path = sub_folder.join("MyInstallerBundle.clonebox");
        let setup_exe = sub_folder.join("MyInstallerBundle-Setup.exe");
        fs::write(&setup_exe, b"MZ-setup-stub").unwrap();

        let footprint = AppFootprint {
            app_id: "inst_app".to_string(),
            app_name: "Installer App".to_string(),
            version: Some("1.2.0".to_string()),
            icon_base64: None,
            install_location: Some(payload_dir.to_string_lossy().to_string()),
            runtime_size_bytes: 27,
            memory_items: Vec::new(),
            cache_paths: Vec::new(),
            registry_keys: Vec::new(),
            shortcuts: Vec::new(),
            env_vars: Vec::new(),
            linked_app_ids: Vec::new(),
            total_size_bytes: 27,
            relocation_items: Vec::new(),
            portability: None,
        };

        let pack_cfg = PackConfig {
            package_name: "MyInstallerBundle".to_string(),
            output_path: pkg_path.to_string_lossy().to_string(),
            app_ids: vec!["inst_app".to_string()],
            extra_paths: Vec::new(),
            extra_registry_keys: Vec::new(),
            extra_env_vars: Vec::new(),
            include_runtime: true,
            selected_memory_subkeys: HashMap::new(),
            include_cache: false,
            include_linked_components: false,
            compression_level: 3,
            password: None,
            export_sfx_exe: false,
            output_mode: Some(crate::models::PackOutputMode::CloneboxOnly),
            exclusion_globs: Vec::new(),
            include_runtime_snapshot: false,
            footprint_overrides: HashMap::new(),
            app_layer_selections: HashMap::new(),
            turbo_mode: false,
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
        crate::archive::pack_bundle_sync(&pack_cfg, &[footprint], None, None)
            .expect("pack inside subfolder");

        let summaries = list_vault_packages_in_dirs(&[vault_dir]);
        assert_eq!(summaries.len(), 1);
        assert_eq!(summaries[0].package_name, "MyInstallerBundle");
        assert!(summaries[0].is_installer_folder);
        assert!(summaries[0].has_sfx_sibling);
        assert!(!summaries[0].is_standalone_sfx);
        assert!(!summaries[0].oversize_sfx);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn register_vault_dir_deduplicates_primary_and_extra_dirs() {
        let root = make_temp_dir("register_vault_dir");
        let primary = root.join("PrimaryVault");
        let extra = root.join("ExtraVault");
        fs::create_dir_all(&primary).unwrap();
        fs::create_dir_all(&extra).unwrap();
        let settings_path = root.join("settings.json");

        let mut initial = AppSettings::default();
        initial.vault_dir = primary.to_string_lossy().to_string();
        initial.extra_vault_dirs.clear();
        save_settings_to_path(&initial, &settings_path).expect("save initial");

        // Registering primary vault should not duplicate it into extra_vault_dirs
        let s1 = register_vault_dir_in_settings_path(&primary.to_string_lossy(), &settings_path)
            .expect("register primary");
        assert!(s1.extra_vault_dirs.is_empty());

        // Registering extra vault twice (different case/slash) keeps exactly one entry
        let s2 = register_vault_dir_in_settings_path(&extra.to_string_lossy(), &settings_path)
            .expect("register extra 1");
        assert_eq!(s2.extra_vault_dirs.len(), 1);

        let extra_alt = format!("{}/", extra.to_string_lossy().replace('\\', "/").to_uppercase());
        let s3 = register_vault_dir_in_settings_path(&extra_alt, &settings_path)
            .expect("register extra 2");
        assert_eq!(s3.extra_vault_dirs.len(), 1);

        // Non-existent dir is rejected
        assert!(register_vault_dir_in_settings_path(
            &root.join("missing").to_string_lossy(),
            &settings_path
        )
        .is_err());

        let _ = fs::remove_dir_all(&root);
    }
}
