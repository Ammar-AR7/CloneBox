use crate::archive::format::{
    self, ArchiveIndex, BlockRootMeta, ParallelByteBudget, ParallelWorkQueue, ENTRY_TYPE_DIR,
    ENTRY_TYPE_FILE, ENTRY_TYPE_META, ROOTS_META_PATH,
};
use crate::archive::tokens::{
    build_detokenize_replacements, collect_current_standard_env, detokenize_config_bytes,
    detokenize_standard_only, detokenize_string, TokenContext,
};
use crate::archive::verifier::inspect_package_sync;
use crate::desktop::{get_system_drives, is_running_as_admin};
use crate::discovery::footprint::create_windows_shortcut;
use crate::discovery::registry::{
    broadcast_env_change, delete_registry_subtree, export_registry_subtree,
    import_registry_subtree, is_app_running, make_app_id, read_env_vars, remove_env_var,
    write_env_var, RegistryKeyDump,
};
use crate::models::{
    emit_job_progress, ConflictItem, ConflictPolicy, DriveCheck, EnvVarEntry, ExistingAppStatus,
    HealthCheckItem, HealthCheckResult, JobProgressEvent, PackageBlockInfo, PackageManifest,
    PreflightReport, RestoreConfig, RestoreMode, RestoreResult, RuntimeCheck, ShortcutEntry,
};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, File};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, UNIX_EPOCH};

fn custom_app_selected(config: &RestoreConfig, app_id: &str) -> bool {
    config.selected_app_ids.is_empty()
        || config.selected_app_ids.iter().any(|id| id == app_id)
        || app_id == "extra"
}

fn custom_app_include_runtime(config: &RestoreConfig, app_id: &str) -> bool {
    config
        .app_layer_selections
        .get(app_id)
        .map(|s| s.include_runtime)
        .unwrap_or(config.include_runtime)
}

fn custom_app_include_cache(config: &RestoreConfig, app_id: &str) -> bool {
    config
        .app_layer_selections
        .get(app_id)
        .map(|s| s.include_cache)
        .unwrap_or(config.include_cache)
}

fn custom_app_memory_subkeys<'a>(
    config: &'a RestoreConfig,
    app_id: &str,
) -> Option<&'a Vec<String>> {
    config
        .app_layer_selections
        .get(app_id)
        .and_then(|s| s.selected_memory_subkeys.as_ref())
        .or_else(|| config.selected_memory_subkeys.get(app_id))
}

fn should_select_block(blk: &PackageBlockInfo, config: &RestoreConfig) -> bool {
    if blk.layer == "manifest" || blk.layer == "icon" {
        return false;
    }

    match config.mode {
        RestoreMode::CacheMerge => {
            if blk.layer != "cache" {
                return false;
            }
            if !config.selected_app_ids.is_empty() {
                return config.selected_app_ids.iter().any(|id| id == &blk.app_id)
                    || blk.app_id == "extra";
            }
            true
        }
        RestoreMode::MemoryOnly => {
            if !matches!(
                blk.layer.as_str(),
                "memory" | "registry" | "env" | "shortcuts"
            ) {
                return false;
            }
            if blk.layer == "env" && !config.update_env {
                return false;
            }
            if blk.layer == "shortcuts" && !config.rebuild_shortcuts {
                return false;
            }
            if !config.selected_app_ids.is_empty() {
                return config.selected_app_ids.iter().any(|id| id == &blk.app_id)
                    || blk.app_id == "extra";
            }
            true
        }
        RestoreMode::Full => {
            if blk.layer == "runtime" && !config.include_runtime {
                // Full defaults to include_runtime=true in UI, still honor explicit false if set
                return false;
            }
            if blk.layer == "cache" && !config.include_cache {
                return false;
            }
            if blk.layer == "env" && !config.update_env {
                return false;
            }
            if blk.layer == "shortcuts" && !config.rebuild_shortcuts {
                return false;
            }
            if !config.selected_app_ids.is_empty() {
                return config.selected_app_ids.iter().any(|id| id == &blk.app_id)
                    || blk.app_id == "extra";
            }
            true
        }
        RestoreMode::Custom => {
            if !custom_app_selected(config, &blk.app_id) {
                return false;
            }
            let app_sel = config.app_layer_selections.get(&blk.app_id);
            match blk.layer.as_str() {
                "runtime" => custom_app_include_runtime(config, &blk.app_id),
                "cache" => custom_app_include_cache(config, &blk.app_id),
                "env" => {
                    if !config.update_env {
                        return false;
                    }
                    app_sel
                        .map(|s| {
                            let has_mem = s
                                .selected_memory_subkeys
                                .as_ref()
                                .map(|m| !m.is_empty())
                                .unwrap_or(true);
                            s.include_registry || s.include_runtime || has_mem
                        })
                        .unwrap_or(true)
                }
                "shortcuts" => {
                    if !config.rebuild_shortcuts {
                        return false;
                    }
                    app_sel
                        .map(|s| s.include_shortcuts && s.include_runtime)
                        .unwrap_or(true)
                }
                "memory" => {
                    if let Some(selected) = custom_app_memory_subkeys(config, &blk.app_id) {
                        blk.subkey
                            .as_ref()
                            .map(|s| selected.iter().any(|k| k == s))
                            .unwrap_or(true)
                    } else {
                        true
                    }
                }
                "registry" => app_sel
                    .map(|s| {
                        let has_mem = s
                            .selected_memory_subkeys
                            .as_ref()
                            .map(|m| !m.is_empty())
                            .unwrap_or(true);
                        s.include_registry || s.include_runtime || has_mem
                    })
                    .unwrap_or(true),
                _ => false,
            }
        }
    }
}

fn build_restore_token_context(
    manifest: &PackageManifest,
    config: &RestoreConfig,
) -> TokenContext {
    let base_ctx = TokenContext::from_current_env(
        &[],
        &config.install_root_overrides,
        &config.heavy_dir_overrides,
    );

    let mut heavy_dirs = HashMap::new();
    for hd in &manifest.heavy_dirs {
        if let Some(ov) = config.heavy_dir_overrides.get(&hd.id) {
            if !ov.trim().is_empty() {
                heavy_dirs.insert(hd.id.clone(), ov.trim().to_string());
                continue;
            }
        }
        let resolved =
            detokenize_string(&detokenize_standard_only(&hd.path, &base_ctx), &base_ctx, false);
        if !resolved.is_empty() {
            heavy_dirs.insert(hd.id.clone(), resolved);
        }
    }
    for (dir_id, ov) in &config.heavy_dir_overrides {
        if !ov.trim().is_empty() {
            heavy_dirs.insert(dir_id.clone(), ov.trim().to_string());
        }
    }

    let standard_env = collect_current_standard_env();
    TokenContext::with_roots(&standard_env, &config.install_root_overrides, &heavy_dirs)
}

fn sanitize_rel_path(rel: &str) -> Result<PathBuf, String> {
    let mut out = PathBuf::new();
    for comp in Path::new(&rel.replace('\\', "/")).components() {
        match comp {
            Component::Normal(part) => out.push(part),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(format!("Unsafe archive relative path rejected: '{}'", rel));
            }
        }
    }
    Ok(out)
}

fn build_default_token_context(manifest: &PackageManifest) -> TokenContext {
    let empty_map = HashMap::new();
    let base_ctx = TokenContext::from_current_env(&[], &empty_map, &empty_map);
    let mut heavy_dirs = HashMap::new();
    for hd in &manifest.heavy_dirs {
        let resolved =
            detokenize_string(&detokenize_standard_only(&hd.path, &base_ctx), &base_ctx, false);
        if !resolved.is_empty() {
            heavy_dirs.insert(hd.id.clone(), resolved);
        }
    }
    let standard_env = collect_current_standard_env();
    TokenContext::with_roots(&standard_env, &empty_map, &heavy_dirs)
}

fn resolve_memory_override(
    config: &RestoreConfig,
    app_id: &str,
    subkey: Option<&str>,
) -> Option<PathBuf> {
    if let Some(sk) = subkey {
        let composite = format!("{}.{}", app_id, sk);
        if let Some(ov) = config.memory_dir_overrides.get(&composite) {
            let t = ov.trim();
            if !t.is_empty() {
                return Some(PathBuf::from(t));
            }
        }
        if let Some(app_base) = config.memory_dir_overrides.get(app_id) {
            let t = app_base.trim();
            if !t.is_empty() {
                return Some(PathBuf::from(t).join(sk));
            }
        }
    } else if let Some(app_base) = config.memory_dir_overrides.get(app_id) {
        let t = app_base.trim();
        if !t.is_empty() {
            return Some(PathBuf::from(t));
        }
    }
    None
}

fn resolve_root_destination(
    meta: &BlockRootMeta,
    ctx: &TokenContext,
    manifest: Option<&PackageManifest>,
) -> Result<PathBuf, String> {
    let mut resolved = detokenize_string(&meta.tokenized_root, ctx, false);
    if resolved.contains("{{INSTALL_ROOT:") {
        if let Some(app_id) = meta.app_id.as_deref() {
            let tok = format!("{{{{INSTALL_ROOT:{}}}}}", app_id);
            if resolved.contains(&tok) {
                if let Some(m) = manifest {
                    if let Some(app) = m.apps.iter().find(|a| a.id == app_id) {
                        if let Some(ref orig) = app.original_install_location {
                            let candidate = detokenize_string(orig, ctx, false);
                            let trimmed = candidate.trim().trim_end_matches(['\\', '/']);
                            if !trimmed.is_empty() && !trimmed.contains("{{") {
                                resolved = resolved.replace(&tok, trimmed);
                                if !resolved.contains("{{") {
                                    return Ok(PathBuf::from(resolved));
                                }
                            }
                        }
                    }
                }
                let fallback = ctx
                    .pairs
                    .iter()
                    .find(|(t, _)| t == "{{PROGRAM_FILES}}")
                    .map(|(_, v)| v.as_str())
                    .unwrap_or("C:\\Program Files");
                let fallback_root = PathBuf::from(fallback).join(app_id);
                resolved = resolved.replace(&tok, &fallback_root.to_string_lossy());
                if !resolved.contains("{{") {
                    return Ok(PathBuf::from(resolved));
                }
            }
        }
        let fallback = ctx
            .pairs
            .iter()
            .find(|(t, _)| t == "{{PROGRAM_FILES}}")
            .map(|(_, v)| v.as_str())
            .unwrap_or("C:\\Program Files");
        let app_name = meta.app_id.as_deref().unwrap_or("CloneBoxApp");
        return Ok(PathBuf::from(fallback).join(app_name));
    }
    if resolved.contains("{{") && resolved.contains("}}") {
        return Err(format!(
            "Unresolved path token in archive root '{}'",
            resolved
        ));
    }
    Ok(PathBuf::from(resolved))
}

fn paths_equivalent_win(a: &Path, b: &Path) -> bool {
    let norm = |p: &Path| -> String {
        p.to_string_lossy()
            .replace('/', "\\")
            .trim_end_matches('\\')
            .to_ascii_lowercase()
    };
    norm(a) == norm(b)
}

fn extract_drive_letter(path: &str) -> String {
    let trimmed = path.trim();
    let bytes = trimmed.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return format!("{}:", (bytes[0] as char).to_ascii_uppercase());
    }
    "C:".to_string()
}

fn check_windows_runtimes() -> Vec<RuntimeCheck> {
    #[cfg(target_os = "windows")]
    {
        use winreg::enums::*;
        use winreg::RegKey;

        let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);

        // 1. VC++ Redistributable (x64)
        let vc_version = hklm
            .open_subkey(r"SOFTWARE\Microsoft\VisualStudio\14.0\VC\Runtimes\x64")
            .and_then(|k| k.get_value::<String, _>("Version"))
            .ok();
        let vc_dll_exists = std::env::var("SystemRoot")
            .map(|sr| PathBuf::from(sr).join("System32").join("vcruntime140.dll").is_file())
            .unwrap_or(false);
        let vc_check = RuntimeCheck {
            name: "Visual C++ 2015-2022 Redistributable (x64)".to_string(),
            installed: vc_version.is_some() || vc_dll_exists,
            version: vc_version,
        };

        // 2. WebView2 Runtime
        let wv2_guid = "{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}";
        let wv2_ver = hklm
            .open_subkey(format!(
                r"SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{}",
                wv2_guid
            ))
            .and_then(|k| k.get_value::<String, _>("pv"))
            .or_else(|_| {
                hklm.open_subkey(format!(
                    r"SOFTWARE\Microsoft\EdgeUpdate\Clients\{}",
                    wv2_guid
                ))
                .and_then(|k| k.get_value::<String, _>("pv"))
            })
            .or_else(|_| {
                hkcu.open_subkey(format!(
                    r"SOFTWARE\Microsoft\EdgeUpdate\Clients\{}",
                    wv2_guid
                ))
                .and_then(|k| k.get_value::<String, _>("pv"))
            })
            .ok();
        let wv2_check = RuntimeCheck {
            name: "Microsoft Edge WebView2 Runtime".to_string(),
            installed: wv2_ver.is_some(),
            version: wv2_ver,
        };

        // 3. .NET Runtime
        let dotnet_ver = hklm
            .open_subkey(r"SOFTWARE\dotnet\Setup\InstalledVersions\x64\sharedhost")
            .and_then(|k| k.get_value::<String, _>("Version"))
            .ok()
            .or_else(|| {
                let base = PathBuf::from(
                    std::env::var("ProgramFiles").unwrap_or_else(|_| "C:\\Program Files".into()),
                )
                .join("dotnet")
                .join("shared")
                .join("Microsoft.NETCore.App");
                fs::read_dir(base).ok().and_then(|mut rd| {
                    rd.find_map(|e| e.ok().map(|d| d.file_name().to_string_lossy().to_string()))
                })
            });
        let dotnet_check = RuntimeCheck {
            name: ".NET Desktop / Shared Runtime".to_string(),
            installed: dotnet_ver.is_some(),
            version: dotnet_ver,
        };

        vec![vc_check, wv2_check, dotnet_check]
    }

    #[cfg(not(target_os = "windows"))]
    {
        Vec::new()
    }
}

fn is_install_reloc_id(id: &str) -> Option<&str> {
    id.strip_suffix("_install")
}

fn should_check_heavy_dir_for_restore(
    hd: &crate::models::HeavyDirInfo,
    config: &RestoreConfig,
    active_runtime_app_ids: Option<&HashSet<&str>>,
    active_cache_app_ids: Option<&HashSet<&str>>,
) -> bool {
    if let Some(app_id) = is_install_reloc_id(&hd.id) {
        if let Some(active) = active_runtime_app_ids {
            return active.contains(app_id);
        }
        return match config.mode {
            RestoreMode::MemoryOnly | RestoreMode::CacheMerge => false,
            RestoreMode::Full => config.include_runtime && custom_app_selected(config, app_id),
            RestoreMode::Custom => {
                custom_app_selected(config, app_id) && custom_app_include_runtime(config, app_id)
            }
        };
    }

    if let Some(active) = active_cache_app_ids {
        if active.is_empty() {
            return false;
        }
        return true;
    }

    match config.mode {
        RestoreMode::MemoryOnly => false,
        RestoreMode::CacheMerge => true,
        RestoreMode::Full => config.include_cache,
        RestoreMode::Custom => {
            if !config.app_layer_selections.is_empty() {
                let candidates: Vec<&str> = if config.selected_app_ids.is_empty() {
                    config
                        .app_layer_selections
                        .keys()
                        .map(|s| s.as_str())
                        .collect()
                } else {
                    config
                        .selected_app_ids
                        .iter()
                        .map(|s| s.as_str())
                        .collect()
                };
                candidates
                    .into_iter()
                    .any(|id| custom_app_include_cache(config, id))
            } else {
                config.include_cache
            }
        }
    }
}

pub fn collect_preflight_target_paths(
    config: &RestoreConfig,
    manifest: &PackageManifest,
) -> Vec<String> {
    let ctx = build_restore_token_context(manifest, config);
    let mut paths = Vec::new();
    for hd in &manifest.heavy_dirs {
        if !should_check_heavy_dir_for_restore(hd, config, None, None) {
            continue;
        }
        let p = detokenize_string(&hd.path, &ctx, false);
        if !p.contains("{{") {
            paths.push(p);
        }
    }
    for (app_id, ov) in &config.install_root_overrides {
        let runtime_wanted = match config.mode {
            RestoreMode::MemoryOnly | RestoreMode::CacheMerge => false,
            RestoreMode::Full => config.include_runtime && custom_app_selected(config, app_id),
            RestoreMode::Custom => {
                custom_app_selected(config, app_id) && custom_app_include_runtime(config, app_id)
            }
        };
        if runtime_wanted && !ov.trim().is_empty() {
            paths.push(ov.trim().to_string());
        }
    }
    let any_cache_wanted = match config.mode {
        RestoreMode::MemoryOnly => false,
        RestoreMode::CacheMerge => true,
        RestoreMode::Full => config.include_cache,
        RestoreMode::Custom => {
            if !config.app_layer_selections.is_empty() {
                manifest.apps.iter().any(|a| {
                    custom_app_selected(config, &a.id) && custom_app_include_cache(config, &a.id)
                })
            } else {
                config.include_cache
            }
        }
    };
    if any_cache_wanted {
        for ov in config.heavy_dir_overrides.values() {
            if !ov.trim().is_empty() {
                paths.push(ov.trim().to_string());
            }
        }
    }
    paths
}

struct LightInstalledEntry {
    id: String,
    name_lower: String,
    version: Option<String>,
    install_location: String,
    display_icon: String,
}

#[cfg(target_os = "windows")]
fn collect_running_processes_light() -> (HashSet<String>, HashSet<String>) {
    use windows::core::PWSTR;
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };
    use windows::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };

    let mut running_paths = HashSet::new();
    let mut running_names = HashSet::new();

    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return (running_paths, running_names);
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if Process32FirstW(snap, &mut entry).is_ok() {
            loop {
                let nul_pos = entry
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szExeFile.len());
                let exe_name = String::from_utf16_lossy(&entry.szExeFile[..nul_pos])
                    .trim()
                    .to_ascii_lowercase();
                if !exe_name.is_empty() {
                    running_names.insert(exe_name);
                }

                if entry.th32ProcessID > 4 {
                    if let Ok(proc_handle) = OpenProcess(
                        PROCESS_QUERY_LIMITED_INFORMATION,
                        false,
                        entry.th32ProcessID,
                    ) {
                        let mut buf = [0u16; 1024];
                        let mut len = buf.len() as u32;
                        if QueryFullProcessImageNameW(
                            proc_handle,
                            PROCESS_NAME_WIN32,
                            PWSTR(buf.as_mut_ptr()),
                            &mut len,
                        )
                        .is_ok()
                            && len > 0
                        {
                            let path_str = String::from_utf16_lossy(&buf[..len as usize])
                                .trim()
                                .replace('/', "\\")
                                .to_ascii_lowercase();
                            if !path_str.is_empty() {
                                running_paths.insert(path_str);
                            }
                        }
                        let _ = CloseHandle(proc_handle);
                    }
                }

                if Process32NextW(snap, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }

    (running_paths, running_names)
}

#[cfg(not(target_os = "windows"))]
fn collect_running_processes_light() -> (HashSet<String>, HashSet<String>) {
    (HashSet::new(), HashSet::new())
}

#[cfg(target_os = "windows")]
fn scan_installed_apps_light() -> Vec<LightInstalledEntry> {
    use winreg::enums::*;
    use winreg::RegKey;

    let mut out = Vec::new();
    let roots = [
        (
            HKEY_LOCAL_MACHINE,
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
        ),
        (
            HKEY_LOCAL_MACHINE,
            r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
        ),
        (
            HKEY_CURRENT_USER,
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
        ),
    ];

    for (hive, subkey_path) in roots {
        let root = RegKey::predef(hive);
        let Ok(uninst) = root.open_subkey_with_flags(subkey_path, KEY_READ) else {
            continue;
        };
        for key_name in uninst.enum_keys().flatten() {
            let Ok(sub) = uninst.open_subkey_with_flags(&key_name, KEY_READ) else {
                continue;
            };
            let display_name: String = match sub.get_value("DisplayName") {
                Ok(n) => n,
                Err(_) => continue,
            };
            let trimmed_name = display_name.trim();
            if trimmed_name.is_empty() {
                continue;
            }
            let version: Option<String> = sub
                .get_value::<String, _>("DisplayVersion")
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
            let install_location: String = sub
                .get_value::<String, _>("InstallLocation")
                .unwrap_or_default()
                .trim()
                .trim_matches('"')
                .to_string();
            let display_icon: String = sub
                .get_value::<String, _>("DisplayIcon")
                .unwrap_or_default();

            out.push(LightInstalledEntry {
                id: make_app_id(trimmed_name),
                name_lower: trimmed_name.to_ascii_lowercase(),
                version,
                install_location,
                display_icon,
            });
        }
    }
    out
}

#[cfg(not(target_os = "windows"))]
fn scan_installed_apps_light() -> Vec<LightInstalledEntry> {
    Vec::new()
}

/// Lightweight check matching `manifest.apps` against installed Windows apps and running processes
/// without icon decoding so preflight and standalone SFX stay fast (<30ms).
pub fn detect_existing_apps_for_manifest(manifest: &PackageManifest) -> Vec<ExistingAppStatus> {
    if manifest.apps.is_empty() {
        return Vec::new();
    }
    let installed = scan_installed_apps_light();
    let (running_paths, running_names) = collect_running_processes_light();

    manifest
        .apps
        .iter()
        .map(|app| {
            let app_id_lower = app.id.to_ascii_lowercase();
            let app_name_lower = app.name.trim().to_ascii_lowercase();
            let app_norm_id = make_app_id(&app.name);
            let recipe_lower = app
                .recipe_id
                .as_deref()
                .map(|r| r.to_ascii_lowercase());

            let matched = installed.iter().find(|inst| {
                inst.id.eq_ignore_ascii_case(&app_id_lower)
                    || inst.id == app_norm_id
                    || inst.name_lower == app_name_lower
                    || recipe_lower
                        .as_deref()
                        .map(|r| inst.id.eq_ignore_ascii_case(r))
                        .unwrap_or(false)
            });

            if let Some(inst) = matched {
                let running = is_app_running(
                    &inst.install_location,
                    &inst.display_icon,
                    &running_paths,
                    &running_names,
                );
                let install_loc = if inst.install_location.is_empty() {
                    None
                } else {
                    Some(inst.install_location.clone())
                };
                ExistingAppStatus {
                    app_id: app.id.clone(),
                    app_name: app.name.clone(),
                    already_installed: true,
                    installed_version: inst.version.clone(),
                    install_location: install_loc,
                    is_running: running,
                }
            } else {
                // Still check if an executable with matching app id/compact name is running
                let compact_exe = format!(
                    "{}.exe",
                    app_name_lower
                        .chars()
                        .filter(|c| c.is_ascii_alphanumeric())
                        .collect::<String>()
                );
                let id_exe = format!("{}.exe", app_id_lower);
                let running = (compact_exe.len() > 6 && running_names.contains(&compact_exe))
                    || (id_exe.len() > 6 && running_names.contains(&id_exe));
                ExistingAppStatus {
                    app_id: app.id.clone(),
                    app_name: app.name.clone(),
                    already_installed: false,
                    installed_version: None,
                    install_location: None,
                    is_running: running,
                }
            }
        })
        .collect()
}

struct DriveRequirementsSummary {
    drive_checks: Vec<DriveCheck>,
    target_roots: Vec<PathBuf>,
    requires_admin: bool,
    warnings: Vec<String>,
}

/// Shared drive requirement and free-space evaluator used by both Preflight and Restore Execution.
fn compute_restore_drive_checks(
    manifest: &PackageManifest,
    ctx: &TokenContext,
    config: &RestoreConfig,
    selected_blocks: &[(usize, &PackageBlockInfo)],
    free_space_override: Option<(&str, u64)>,
) -> DriveRequirementsSummary {
    let mut drive_required: BTreeMap<String, u64> = BTreeMap::new();
    let mut target_roots: Vec<PathBuf> = Vec::new();
    let mut seen_roots: HashSet<String> = HashSet::new();
    let mut push_root = |raw: &str| {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return;
        }
        let norm = trimmed.to_ascii_lowercase();
        if seen_roots.insert(norm) {
            target_roots.push(PathBuf::from(trimmed));
        }
    };
    let mut requires_admin = false;

    for (_idx, blk) in selected_blocks {
        match blk.layer.as_str() {
            "runtime" => {
                let target_root = config
                    .install_root_overrides
                    .get(&blk.app_id)
                    .filter(|s| !s.trim().is_empty())
                    .cloned()
                    .or_else(|| {
                        manifest
                            .apps
                            .iter()
                            .find(|a| a.id == blk.app_id)
                            .and_then(|a| a.original_install_location.as_ref())
                            .map(|orig| detokenize_string(orig, ctx, false))
                            .filter(|s| !s.trim().is_empty() && !s.contains("{{"))
                    })
                    .unwrap_or_else(|| "C:\\Program Files".to_string());
                let lower = target_root.to_ascii_lowercase();
                if lower.contains("\\program files") || lower.contains("\\programdata") {
                    requires_admin = true;
                }
                push_root(&target_root);
                let drv = extract_drive_letter(&target_root);
                *drive_required.entry(drv).or_insert(0) += blk.uncompressed_size;
            }
            "cache" => {
                let app_heavy: Vec<_> = manifest
                    .heavy_dirs
                    .iter()
                    .filter(|hd| {
                        blk.subkey.as_deref() == Some(hd.id.as_str())
                            || hd
                                .path
                                .to_ascii_lowercase()
                                .contains(&format!("{{{{install_root:{}}}}}", blk.app_id.to_ascii_lowercase()))
                    })
                    .collect();
                let candidates: Vec<_> = if app_heavy.is_empty() {
                    manifest.heavy_dirs.iter().collect()
                } else {
                    app_heavy
                };
                let mut resolved_targets = Vec::new();
                for hd in candidates {
                    let resolved =
                        detokenize_string(&format!("{{{{HEAVY_DIR:{}}}}}", hd.id), ctx, false);
                    if !resolved.contains("{{") && !resolved.trim().is_empty() {
                        resolved_targets.push(resolved);
                    } else if let Some(inst_ov) = config
                        .install_root_overrides
                        .get(&blk.app_id)
                        .filter(|s| !s.trim().is_empty())
                    {
                        resolved_targets.push(inst_ov.trim().to_string());
                    }
                }
                if resolved_targets.is_empty() {
                    *drive_required.entry("C:".to_string()).or_insert(0) += blk.uncompressed_size;
                } else {
                    let share = blk.uncompressed_size / (resolved_targets.len() as u64);
                    let rem = blk.uncompressed_size % (resolved_targets.len() as u64);
                    for (i, target) in resolved_targets.into_iter().enumerate() {
                        push_root(&target);
                        let drv = extract_drive_letter(&target);
                        *drive_required.entry(drv).or_insert(0) +=
                            share + if i == 0 { rem } else { 0 };
                    }
                }
            }
            "memory" => {
                let target_override =
                    resolve_memory_override(config, &blk.app_id, blk.subkey.as_deref());
                let resolved_target = match target_override {
                    Some(p) => p.to_string_lossy().to_string(),
                    None => manifest
                        .apps
                        .iter()
                        .find(|a| a.id == blk.app_id)
                        .and_then(|a| {
                            blk.subkey.as_deref().and_then(|sk| {
                                a.memory_paths.iter().find(|m| m.subkey == sk).map(|m| {
                                    let resolved = detokenize_string(&m.path, ctx, false);
                                    if let (Some(orig), Some(inst_ov)) = (
                                        a.original_install_location.as_deref(),
                                        config.install_root_overrides.get(&blk.app_id),
                                    ) {
                                        let orig_resolved = detokenize_string(orig, ctx, false);
                                        if !orig_resolved.trim().is_empty()
                                            && resolved
                                                .to_ascii_lowercase()
                                                .starts_with(&orig_resolved.to_ascii_lowercase())
                                            && !inst_ov.trim().is_empty()
                                        {
                                            return inst_ov.clone();
                                        }
                                    }
                                    resolved
                                })
                            })
                        })
                        .unwrap_or_else(|| {
                            std::env::var("USERPROFILE").unwrap_or_else(|_| "C:\\".to_string())
                        }),
                };
                push_root(&resolved_target);
                let drv = extract_drive_letter(&resolved_target);
                *drive_required.entry(drv).or_insert(0) += blk.uncompressed_size;
            }
            _ => {}
        }
    }

    let system_drives = get_system_drives().unwrap_or_default();
    let mut drive_checks = Vec::new();
    let mut warnings = Vec::new();
    for (drv, req) in drive_required {
        let free = if let Some((ov_drv, ov_free)) = free_space_override {
            if ov_drv.eq_ignore_ascii_case(&drv) {
                ov_free
            } else {
                system_drives
                    .iter()
                    .find(|d| d.letter.eq_ignore_ascii_case(&drv))
                    .map(|d| d.free_bytes)
                    .unwrap_or_else(|| query_drive_free_bytes(&drv).unwrap_or(u64::MAX))
            }
        } else {
            system_drives
                .iter()
                .find(|d| d.letter.eq_ignore_ascii_case(&drv))
                .map(|d| d.free_bytes)
                .unwrap_or_else(|| query_drive_free_bytes(&drv).unwrap_or(u64::MAX))
        };
        let sufficient = free >= req;
        if !sufficient {
            warnings.push(format!(
                "Insufficient free space on drive {}: need {} bytes, available {} bytes",
                drv, req, free
            ));
        }
        drive_checks.push(DriveCheck {
            drive: drv,
            required_bytes: req,
            free_bytes: free,
            sufficient,
        });
    }

    DriveRequirementsSummary {
        drive_checks,
        target_roots,
        requires_admin,
        warnings,
    }
}

pub fn preflight_restore_sync(config: &RestoreConfig) -> Result<PreflightReport, String> {
    let inspection = inspect_package_sync(&config.package_path, config.password.as_deref())?;
    if inspection.requires_password {
        return Err("Encrypted package requires a valid password before preflight".to_string());
    }
    let manifest = inspection
        .manifest
        .as_ref()
        .ok_or_else(|| "Package does not contain a valid manifest.json".to_string())?;

    let target_arch = std::env::consts::ARCH.to_string();
    let os_arch = manifest.os_arch.clone();
    let arch_compatible =
        os_arch == target_arch || (os_arch == "x86" && target_arch == "x86_64");

    let ctx = build_restore_token_context(manifest, config);
    let selected_blocks: Vec<(usize, &PackageBlockInfo)> = inspection
        .blocks
        .iter()
        .enumerate()
        .filter(|(_, b)| should_select_block(b, config))
        .collect();

    let drive_summary =
        compute_restore_drive_checks(manifest, &ctx, config, &selected_blocks, None);
    let mut requires_admin = drive_summary.requires_admin;
    let mut conflicts: Vec<ConflictItem> = Vec::new();
    let mut warnings: Vec<String> = drive_summary.warnings;
    let drive_checks = drive_summary.drive_checks;

    if !arch_compatible {
        warnings.push(format!(
            "Archive architecture '{}' differs from host architecture '{}'",
            os_arch, target_arch
        ));
    }

    let (mut reader, _file_size, _is_sfx) =
        crate::archive::sfx::open_package_reader(Path::new(&config.package_path))?;
    let (header, _) = format::read_archive_metadata(&mut reader)?;
    let key = if header.is_encrypted() {
        let pw = config.password.as_deref().unwrap_or("");
        let salt = header
            .salt
            .as_ref()
            .ok_or_else(|| "Encrypted archive missing salt".to_string())?;
        Some(format::derive_key(salt, pw))
    } else {
        None
    };

    const MAX_CONFLICTS: usize = 200;

    for (idx, blk) in &selected_blocks {
        match blk.layer.as_str() {
            "registry" => {
                if let Ok(bytes) =
                    format::read_block_verified(&mut reader, &header, *idx, blk, key.as_deref())
                {
                    if let Ok(dumps) = serde_json::from_slice::<Vec<RegistryKeyDump>>(&bytes) {
                        for d in dumps {
                            if d.hive.eq_ignore_ascii_case("HKLM") {
                                requires_admin = true;
                            }
                            if conflicts.len() < MAX_CONFLICTS
                                && export_registry_subtree(&d.hive, &d.key_path).is_ok()
                            {
                                conflicts.push(ConflictItem {
                                    path_or_key: format!("{}\\{}", d.hive, d.key_path),
                                    kind: "registry".to_string(),
                                    reason: "Registry key already exists on target machine"
                                        .to_string(),
                                });
                            }
                        }
                    }
                }
            }
            "env" => {
                if let Ok(bytes) =
                    format::read_block_verified(&mut reader, &header, *idx, blk, key.as_deref())
                {
                    if let Ok(envs) = serde_json::from_slice::<Vec<EnvVarEntry>>(&bytes) {
                        let existing_envs = read_env_vars();
                        for e in envs {
                            if e.scope.eq_ignore_ascii_case("system") {
                                requires_admin = true;
                            }
                            if conflicts.len() < MAX_CONFLICTS
                                && existing_envs.iter().any(|cur| {
                                    cur.scope.eq_ignore_ascii_case(&e.scope)
                                        && cur.name.eq_ignore_ascii_case(&e.name)
                                })
                            {
                                conflicts.push(ConflictItem {
                                    path_or_key: format!("{} ({})", e.name, e.scope),
                                    kind: "env".to_string(),
                                    reason: "Environment variable already defined".to_string(),
                                });
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }

    // Check heavy_dir and install override file conflicts only for selected runtime/cache layers
    let active_runtime_apps: HashSet<&str> = selected_blocks
        .iter()
        .filter(|(_, b)| b.layer == "runtime")
        .map(|(_, b)| b.app_id.as_str())
        .collect();
    let active_cache_apps: HashSet<&str> = selected_blocks
        .iter()
        .filter(|(_, b)| b.layer == "cache")
        .map(|(_, b)| b.app_id.as_str())
        .collect();

    for hd in &manifest.heavy_dirs {
        if conflicts.len() >= MAX_CONFLICTS {
            break;
        }
        if !should_check_heavy_dir_for_restore(
            hd,
            config,
            Some(&active_runtime_apps),
            Some(&active_cache_apps),
        ) {
            continue;
        }
        let resolved = detokenize_string(&format!("{{{{HEAVY_DIR:{}}}}}", hd.id), &ctx, false);
        if !resolved.contains("{{") && Path::new(&resolved).exists() {
            conflicts.push(ConflictItem {
                path_or_key: resolved,
                kind: "file".to_string(),
                reason: "Target directory already exists on disk".to_string(),
            });
        }
    }
    for (app_id, ov) in &config.install_root_overrides {
        if conflicts.len() >= MAX_CONFLICTS {
            break;
        }
        if !active_runtime_apps.contains(app_id.as_str()) {
            continue;
        }
        let trimmed = ov.trim();
        if !trimmed.is_empty() && Path::new(trimmed).exists() {
            conflicts.push(ConflictItem {
                path_or_key: trimmed.to_string(),
                kind: "file".to_string(),
                reason: format!("Install override target for '{}' already exists", app_id),
            });
        }
    }

    let is_admin = is_running_as_admin();
    if requires_admin && !is_admin {
        warnings.push(
            "Administrator privileges are recommended for HKLM registry, system ENV, or Program Files restoration"
                .to_string(),
        );
    }

    let runtimes = check_windows_runtimes();
    let existing_apps = detect_existing_apps_for_manifest(manifest);
    let installed_count = existing_apps.iter().filter(|a| a.already_installed).count();
    let running_count = existing_apps.iter().filter(|a| a.is_running).count();
    if installed_count > 0 {
        warnings.push(format!(
            "{} app(s) in this package are already installed on this PC — consider skipping them or switching to Custom mode.",
            installed_count
        ));
    }
    if running_count > 0 {
        warnings.push(format!(
            "{} app(s) in this package are currently running — close or skip them before restoring.",
            running_count
        ));
    }

    let can_proceed = arch_compatible && drive_checks.iter().all(|d| d.sufficient);

    Ok(PreflightReport {
        os_arch,
        target_arch,
        arch_compatible,
        requires_admin,
        is_admin,
        drive_checks,
        runtimes,
        locking_processes: Vec::new(),
        conflicts,
        warnings,
        can_proceed,
        existing_apps,
    })
}

fn query_drive_free_bytes(drive_letter: &str) -> Option<u64> {
    #[cfg(target_os = "windows")]
    {
        use windows::core::PCWSTR;
        use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;

        let root = if drive_letter.ends_with('\\') {
            drive_letter.to_string()
        } else {
            format!("{}\\", drive_letter)
        };
        let wide: Vec<u16> = root.encode_utf16().chain(std::iter::once(0)).collect();
        let mut free_avail = 0u64;
        let ok = unsafe {
            GetDiskFreeSpaceExW(PCWSTR(wide.as_ptr()), Some(&mut free_avail), None, None).is_ok()
        };
        if ok {
            Some(free_avail)
        } else {
            None
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = drive_letter;
        None
    }
}

struct RollbackState {
    backup_root: PathBuf,
    backed_up_files: Vec<(PathBuf, PathBuf)>,
    created_files: Vec<PathBuf>,
    created_dirs: Vec<PathBuf>,
    created_junctions: Vec<PathBuf>,
    env_backups: Vec<(String, String, Option<String>)>,
    registry_backups: Vec<(String, String, Option<RegistryKeyDump>)>,
    backup_seq: u64,
}

impl RollbackState {
    /// Stages temporary rollback backups on the primary restore destination drive when writable, falling back to `temp_dir()`.
    fn new_for_targets(target_roots: &[PathBuf]) -> Result<Self, String> {
        let rb_name = format!(".clonebox_rb_{}", uuid::Uuid::new_v4());
        let temp_base = std::env::temp_dir();
        let temp_drv = extract_drive_letter(&temp_base.to_string_lossy());

        let mut non_temp_roots: Vec<PathBuf> = Vec::new();
        let mut same_drv_roots: Vec<PathBuf> = Vec::new();
        for root in target_roots {
            let drv = extract_drive_letter(&root.to_string_lossy());
            let drv_root = PathBuf::from(format!("{}\\", drv));
            if !drv.eq_ignore_ascii_case(&temp_drv) {
                non_temp_roots.push(drv_root);
            } else {
                same_drv_roots.push(drv_root);
            }
        }

        let mut candidates: Vec<PathBuf> = Vec::new();
        for drv_root in non_temp_roots {
            candidates.push(drv_root.join(&rb_name));
        }
        candidates.push(temp_base.join(format!("clonebox_rb_{}", uuid::Uuid::new_v4())));
        for drv_root in same_drv_roots {
            candidates.push(drv_root.join(&rb_name));
        }

        let mut chosen = None;
        let mut last_err = None;
        for cand in candidates {
            match fs::create_dir_all(&cand) {
                Ok(()) => {
                    chosen = Some(cand);
                    break;
                }
                Err(e) => {
                    last_err = Some(e);
                }
            }
        }
        let backup_root = chosen.ok_or_else(|| {
            format!(
                "Failed to create rollback directory: {}",
                last_err
                    .map(|e| e.to_string())
                    .unwrap_or_else(|| "no writable candidate".to_string())
            )
        })?;

        Ok(Self {
            backup_root,
            backed_up_files: Vec::new(),
            created_files: Vec::new(),
            created_dirs: Vec::new(),
            created_junctions: Vec::new(),
            env_backups: Vec::new(),
            registry_backups: Vec::new(),
            backup_seq: 0,
        })
    }

    fn ensure_dir_tracked(&mut self, dir: &Path) -> Result<(), String> {
        if dir.exists() {
            return Ok(());
        }
        let mut missing = Vec::new();
        let mut cur = Some(dir);
        while let Some(p) = cur {
            if p.exists() {
                break;
            }
            missing.push(p.to_path_buf());
            cur = p.parent();
        }
        fs::create_dir_all(dir)
            .map_err(|e| format!("Failed to create directory '{}': {}", dir.display(), e))?;
        missing.reverse();
        for d in missing {
            self.created_dirs.push(d);
        }
        Ok(())
    }

    fn backup_existing_file(&mut self, dest: &Path) -> Result<(), String> {
        if !dest.exists() {
            return Ok(());
        }
        self.backup_seq += 1;
        let bak_path = self.backup_root.join(format!("bak_{}", self.backup_seq));
        fs::copy(dest, &bak_path).map_err(|e| {
            format!(
                "Failed to back up '{}' before overwrite: {}",
                dest.display(),
                e
            )
        })?;
        self.backed_up_files.push((bak_path, dest.to_path_buf()));
        Ok(())
    }

    fn record_created_file(&mut self, dest: &Path) {
        self.created_files.push(dest.to_path_buf());
    }

    fn rollback(&mut self) -> String {
        let mut restored_files = 0usize;
        let mut removed_files = 0usize;
        let mut restored_reg = 0usize;
        let mut restored_env = 0usize;

        for junc in self.created_junctions.iter().rev() {
            let _ = crate::mover::remove_path_robust(junc);
        }

        for (bak, orig) in self.backed_up_files.iter().rev() {
            if let Some(parent) = orig.parent() {
                let _ = fs::create_dir_all(parent);
            }
            if fs::copy(bak, orig).is_ok() {
                restored_files += 1;
            }
        }
        for created in self.created_files.iter().rev() {
            if created.exists() && fs::remove_file(created).is_ok() {
                removed_files += 1;
            }
        }
        for dir in self.created_dirs.iter().rev() {
            let _ = fs::remove_dir(dir);
        }
        for (scope, name, prev_opt) in self.env_backups.iter().rev() {
            match prev_opt {
                Some(prev) => {
                    if write_env_var(scope, name, prev).is_ok() {
                        restored_env += 1;
                    }
                }
                None => {
                    if remove_env_var(scope, name).is_ok() {
                        restored_env += 1;
                    }
                }
            }
        }
        if !self.env_backups.is_empty() {
            broadcast_env_change();
        }
        for (hive, key_path, prev_dump) in self.registry_backups.iter().rev() {
            let _ = delete_registry_subtree(hive, key_path);
            if let Some(dump) = prev_dump {
                if import_registry_subtree(dump, &[]).is_ok() {
                    restored_reg += 1;
                }
            } else {
                restored_reg += 1;
            }
        }

        let _ = fs::remove_dir_all(&self.backup_root);
        format!(
            "Rolled back {} overwritten file(s), removed {} new file(s), reverted {} registry key(s) and {} ENV var(s)",
            restored_files, removed_files, restored_reg, restored_env
        )
    }

    fn commit(self) {
        let _ = fs::remove_dir_all(&self.backup_root);
    }
}

fn file_mtime_secs(path: &Path) -> Option<u64> {
    fs::metadata(path)
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
}

fn layer_order(layer: &str) -> u8 {
    match layer {
        "runtime" => 0,
        "memory" => 1,
        "cache" => 2,
        "registry" => 3,
        "env" => 4,
        "shortcuts" => 5,
        _ => 6,
    }
}

struct RestoreRawTask {
    pos: usize,
    idx: usize,
    raw_bytes: Vec<u8>,
    permit: format::ParallelBudgetPermit,
}

struct RestoreDecodedBlock {
    pos: usize,
    idx: usize,
    entries: Vec<format::ArchiveEntry>,
    _permit: format::ParallelBudgetPermit,
}

fn emit_restore_progress(
    app: Option<&tauri::AppHandle>,
    job_id: &str,
    mode: &RestoreMode,
    stage: String,
    current_block: Option<String>,
    current_item: Option<String>,
    processed_bytes: u64,
    total_bytes: u64,
    start: &Instant,
    pct_floor: f64,
) {
    let Some(handle) = app else {
        return;
    };
    let pct = if total_bytes > 0 {
        (processed_bytes as f64 / total_bytes as f64) * 95.0
    } else {
        pct_floor
    };
    let elapsed = start.elapsed().as_secs_f64().max(0.001);
    let speed_bps = processed_bytes as f64 / elapsed;
    let speed_mbps = speed_bps / (1024.0 * 1024.0);
    let remaining = total_bytes.saturating_sub(processed_bytes);
    let eta_seconds = if total_bytes > 0 && remaining == 0 {
        Some(0)
    } else if total_bytes > 0 && speed_bps > 1.0 {
        Some(((remaining as f64) / speed_bps).ceil().max(1.0) as u64)
    } else {
        None
    };

    emit_job_progress(
        handle,
        JobProgressEvent {
            job_id: job_id.to_string(),
            job_type: if *mode == RestoreMode::CacheMerge {
                "cache_merge".to_string()
            } else {
                "restore".to_string()
            },
            stage,
            current_block,
            current_item,
            percent: pct.min(95.0),
            processed_bytes,
            compressed_bytes: None,
            total_bytes,
            speed_mbps,
            compression_ratio: None,
            eta_seconds,
            done: false,
            cancelled: false,
            error: None,
        },
    );
}

pub fn restore_bundle_with_hook(
    config: &RestoreConfig,
    app: Option<&tauri::AppHandle>,
    cancel_flag: Option<&Arc<AtomicBool>>,
    job_id: &str,
    post_files_hook: Option<&dyn Fn() -> Result<(), String>>,
) -> Result<RestoreResult, String> {
    restore_bundle_with_options(config, app, cancel_flag, job_id, post_files_hook, None)
}

pub fn restore_bundle_with_options(
    config: &RestoreConfig,
    app: Option<&tauri::AppHandle>,
    cancel_flag: Option<&Arc<AtomicBool>>,
    job_id: &str,
    post_files_hook: Option<&dyn Fn() -> Result<(), String>>,
    free_space_override: Option<(&str, u64)>,
) -> Result<RestoreResult, String> {
    let start = Instant::now();

    let inspection = inspect_package_sync(&config.package_path, config.password.as_deref())?;
    if inspection.requires_password {
        return Err("Encrypted package requires a password to restore".to_string());
    }
    let manifest = inspection
        .manifest
        .as_ref()
        .ok_or_else(|| "Archive missing manifest.json".to_string())?;

    let (mut reader, _file_size, _is_sfx) =
        crate::archive::sfx::open_package_reader(Path::new(&config.package_path))?;
    let (header, index) = format::read_archive_metadata(&mut reader)?;

    let key = if header.is_encrypted() {
        let pw = config
            .password
            .as_deref()
            .filter(|p| !p.is_empty())
            .ok_or_else(|| "Encrypted package requires a password".to_string())?;
        let salt = header
            .salt
            .as_ref()
            .ok_or_else(|| "Encrypted archive missing salt".to_string())?;
        Some(format::derive_key(salt, pw))
    } else {
        None
    };

    let ctx = build_restore_token_context(manifest, config);
    let default_ctx = build_default_token_context(manifest);
    let token_replacements = build_detokenize_replacements(&ctx);

    let mut selected_indices: Vec<usize> = index
        .blocks
        .iter()
        .enumerate()
        .filter(|(_, b)| should_select_block(b, config))
        .map(|(i, _)| i)
        .collect();

    // Order by layer priority and dependency order
    let dep_pos: HashMap<&str, usize> = manifest
        .dependency_order
        .iter()
        .enumerate()
        .map(|(i, id)| (id.as_str(), i))
        .collect();
    selected_indices.sort_by_key(|&i| {
        let b = &index.blocks[i];
        (
            layer_order(&b.layer),
            dep_pos.get(b.app_id.as_str()).copied().unwrap_or(usize::MAX),
            i,
        )
    });

    let selected_pairs: Vec<(usize, &PackageBlockInfo)> = selected_indices
        .iter()
        .map(|&i| (i, &index.blocks[i]))
        .collect();
    let drive_summary = compute_restore_drive_checks(
        manifest,
        &ctx,
        config,
        &selected_pairs,
        free_space_override,
    );
    if let Some(insufficient) = drive_summary.drive_checks.iter().find(|d| !d.sufficient) {
        return Err(format!(
            "[INSUFFICIENT_DISK_SPACE] Insufficient free space on drive {}: need {} bytes, available {} bytes",
            insufficient.drive, insufficient.required_bytes, insufficient.free_bytes
        ));
    }

    let total_bytes: u64 = selected_blocks_bytes(&index, &selected_indices);
    let mut processed_bytes = 0u64;
    let mut last_progress_emit = Instant::now() - Duration::from_secs(1);

    let mut rollback = RollbackState::new_for_targets(&drive_summary.target_roots)?;
    let mut restored_files_count = 0u64;
    let mut restored_registry_count = 0u64;
    let mut updated_env_count = 0u64;
    let mut created_junctions_count = 0u64;
    let mut junction_warnings: Vec<String> = Vec::new();
    let mut seen_junctions: HashSet<(String, String)> = HashSet::new();
    let mut env_changed = false;
    let mut seen_env_snapshot: HashSet<(String, String)> = HashSet::new();
    let mut seen_reg_snapshot: HashSet<(String, String)> = HashSet::new();
    let mut file_hook_ran = false;

    let (file_indices, meta_indices): (Vec<usize>, Vec<usize>) = selected_indices
        .iter()
        .copied()
        .partition(|&idx| {
            matches!(
                index.blocks[idx].layer.as_str(),
                "runtime" | "memory" | "cache"
            )
        });

    let exec_result: Result<(), String> = (|| {
        if !file_indices.is_empty() {
            let worker_count = format::resolve_parallel_workers(config.turbo_mode);
            let budget = ParallelByteBudget::new(worker_count);
            let raw_queue = ParallelWorkQueue::<RestoreRawTask>::new();
            let decoded_queue = ParallelWorkQueue::<RestoreDecodedBlock>::new();
            let abort_flag = Arc::new(AtomicBool::new(false));
            let first_error = Arc::new(Mutex::new(None::<String>));
            let remaining_workers = Arc::new(AtomicUsize::new(worker_count));

            let index_blocks_ref = &index.blocks;
            let header_ref = &header;
            let key_ref = key.as_deref();
            let file_indices_ref = &file_indices;

            std::thread::scope(|scope| -> Result<(), String> {
                let reader_handle = {
                    let rq = Arc::clone(&raw_queue);
                    let dq = Arc::clone(&decoded_queue);
                    let bg = Arc::clone(&budget);
                    let af = Arc::clone(&abort_flag);
                    let fe = Arc::clone(&first_error);
                    let reader_mut = &mut reader;

                    scope.spawn(move || {
                        let fail_all = |msg: String| {
                            let mut g = fe.lock().unwrap();
                            if g.is_none() {
                                *g = Some(msg);
                            }
                            drop(g);
                            af.store(true, Ordering::SeqCst);
                            bg.abort();
                            rq.abort();
                            dq.abort();
                        };

                        for (pos, &idx) in file_indices_ref.iter().enumerate() {
                            if af.load(Ordering::SeqCst)
                                || cancel_flag.map(|f| f.load(Ordering::SeqCst)).unwrap_or(false)
                            {
                                fail_all("Restore cancelled by user".to_string());
                                return;
                            }
                            let blk = &index_blocks_ref[idx];
                            let Some(permit) = bg.acquire(blk.uncompressed_size.max(4096)) else {
                                fail_all("Restore cancelled by user".to_string());
                                return;
                            };
                            match format::read_block_raw(&mut **reader_mut, blk) {
                                Ok(raw_bytes) => {
                                    if !rq.push(RestoreRawTask {
                                        pos,
                                        idx,
                                        raw_bytes,
                                        permit,
                                    }) {
                                        return;
                                    }
                                }
                                Err(e) => {
                                    fail_all(e);
                                    return;
                                }
                            }
                        }
                        rq.close();
                    })
                };

                let mut worker_handles = Vec::with_capacity(worker_count);
                for _ in 0..worker_count {
                    let rq = Arc::clone(&raw_queue);
                    let dq = Arc::clone(&decoded_queue);
                    let bg = Arc::clone(&budget);
                    let af = Arc::clone(&abort_flag);
                    let fe = Arc::clone(&first_error);
                    let rem = Arc::clone(&remaining_workers);

                    let handle = scope.spawn(move || {
                        let fail_all = |msg: String| {
                            let mut g = fe.lock().unwrap();
                            if g.is_none() {
                                *g = Some(msg);
                            }
                            drop(g);
                            af.store(true, Ordering::SeqCst);
                            bg.abort();
                            rq.abort();
                            dq.abort();
                        };

                        while let Some(task) = rq.pop() {
                            if af.load(Ordering::SeqCst)
                                || cancel_flag.map(|f| f.load(Ordering::SeqCst)).unwrap_or(false)
                            {
                                fail_all("Restore cancelled by user".to_string());
                                break;
                            }
                            let blk = &index_blocks_ref[task.idx];
                            let plain = match format::decode_and_verify_raw_block(
                                task.raw_bytes,
                                header_ref,
                                task.idx,
                                blk,
                                key_ref,
                                true,
                            ) {
                                Ok(p) => p,
                                Err(e) => {
                                    fail_all(e);
                                    break;
                                }
                            };
                            let entries = match format::decode_entries(&plain) {
                                Ok(e) => e,
                                Err(e) => {
                                    fail_all(e);
                                    break;
                                }
                            };
                            drop(plain);

                            if !dq.push(RestoreDecodedBlock {
                                pos: task.pos,
                                idx: task.idx,
                                entries,
                                _permit: task.permit,
                            }) {
                                break;
                            }
                        }

                        if rem.fetch_sub(1, Ordering::SeqCst) == 1 {
                            dq.close();
                        }
                    });
                    worker_handles.push(handle);
                }

                let extract_res: Result<(), String> = (|| {
                    let mut next_pos: usize = 0;
                    let mut pending: BTreeMap<usize, RestoreDecodedBlock> = BTreeMap::new();

                    while let Some(decoded) = decoded_queue.pop() {
                        if abort_flag.load(Ordering::SeqCst)
                            || cancel_flag.map(|f| f.load(Ordering::SeqCst)).unwrap_or(false)
                        {
                            return Err("Restore cancelled by user".to_string());
                        }
                        pending.insert(decoded.pos, decoded);

                        while let Some(ready) = pending.remove(&next_pos) {
                            let blk = &index_blocks_ref[ready.idx];
                            emit_restore_progress(
                                app,
                                job_id,
                                &config.mode,
                                format!("Restoring {}", blk.key),
                                Some(blk.key.clone()),
                                None,
                                processed_bytes,
                                total_bytes,
                                &start,
                                10.0,
                            );

                            let entries = ready.entries;
                            let roots_meta: Vec<BlockRootMeta> = entries
                                .iter()
                                .find(|e| {
                                    e.entry_type == ENTRY_TYPE_META && e.rel_path == ROOTS_META_PATH
                                })
                                .map(|e| {
                                    serde_json::from_slice(&e.data).map_err(|err| {
                                        format!(
                                            "Invalid root metadata in block '{}': {}",
                                            blk.key, err
                                        )
                                    })
                                })
                                .transpose()?
                                .unwrap_or_default();

                            let multi_root = roots_meta.len() > 1;
                            let mut root_map: HashMap<String, PathBuf> = HashMap::new();
                            let mut junction_pairs: Vec<(PathBuf, PathBuf)> = Vec::new();
                            let mut in_block_bytes = 0u64;
                            for rm in &roots_meta {
                                let mem_override = if blk.layer == "memory" {
                                    resolve_memory_override(config, &blk.app_id, blk.subkey.as_deref())
                                } else {
                                    None
                                };
                                let dest_root = match mem_override {
                                    Some(ov) => ov,
                                    None => resolve_root_destination(rm, &ctx, Some(manifest))?,
                                };
                                if config.link_relocated_paths {
                                    if let Ok(orig_root) =
                                        resolve_root_destination(rm, &default_ctx, Some(manifest))
                                    {
                                        if !paths_equivalent_win(&orig_root, &dest_root) {
                                            junction_pairs.push((orig_root, dest_root.clone()));
                                        }
                                    }
                                }
                                root_map.insert(rm.id.clone(), dest_root);
                            }

                            for entry in entries {
                                if entry.entry_type == ENTRY_TYPE_META {
                                    continue;
                                }
                                if cancel_flag.map(|f| f.load(Ordering::SeqCst)).unwrap_or(false) {
                                    return Err("Restore cancelled by user".to_string());
                                }

                                let (root_dir, sub_rel_str) = if multi_root {
                                    let normalized = entry.rel_path.replace('\\', "/");
                                    let (id_part, rest) =
                                        normalized.split_once('/').ok_or_else(|| {
                                            format!(
                                                "Multi-root entry '{}' missing root id prefix",
                                                entry.rel_path
                                            )
                                        })?;
                                    let r = root_map.get(id_part).ok_or_else(|| {
                                        format!(
                                            "Unknown root id '{}' in block '{}'",
                                            id_part, blk.key
                                        )
                                    })?;
                                    (r.clone(), rest.to_string())
                                } else {
                                    let r = roots_meta
                                        .first()
                                        .and_then(|rm| root_map.get(&rm.id))
                                        .cloned()
                                        .ok_or_else(|| {
                                            format!("Missing root path in block '{}'", blk.key)
                                        })?;
                                    (r, entry.rel_path.clone())
                                };

                                let safe_rel = sanitize_rel_path(&sub_rel_str)?;
                                let dest_path = root_dir.join(&safe_rel);

                                if entry.entry_type == ENTRY_TYPE_DIR {
                                    rollback.ensure_dir_tracked(&dest_path)?;
                                } else if entry.entry_type == ENTRY_TYPE_FILE {
                                    in_block_bytes =
                                        in_block_bytes.saturating_add(entry.data.len() as u64);
                                    if let Some(parent) = dest_path.parent() {
                                        rollback.ensure_dir_tracked(parent)?;
                                    }

                                    let exists = dest_path.exists();
                                    let mut wrote_file = false;
                                    if exists {
                                        let should_write = match config.mode {
                                            RestoreMode::CacheMerge => {
                                                let existing_mtime =
                                                    file_mtime_secs(&dest_path).unwrap_or(0);
                                                entry.mtime_secs > existing_mtime
                                            }
                                            _ => match config.conflict_policy {
                                                ConflictPolicy::Skip => false,
                                                ConflictPolicy::OverwriteWithBackup => true,
                                                ConflictPolicy::MergeNewer => {
                                                    let existing_mtime =
                                                        file_mtime_secs(&dest_path).unwrap_or(0);
                                                    entry.mtime_secs > existing_mtime
                                                }
                                            },
                                        };

                                        if should_write {
                                            rollback.backup_existing_file(&dest_path)?;
                                            wrote_file = true;
                                        }
                                    } else {
                                        rollback.record_created_file(&dest_path);
                                        wrote_file = true;
                                    }

                                    if wrote_file {
                                        let final_bytes = detokenize_config_bytes(
                                            &sub_rel_str,
                                            &entry.data,
                                            &ctx,
                                        );
                                        let mut out_file =
                                            File::create(&dest_path).map_err(|e| {
                                                format!(
                                                    "Failed to write file '{}': {}",
                                                    dest_path.display(),
                                                    e
                                                )
                                            })?;
                                        std::io::Write::write_all(&mut out_file, &final_bytes)
                                            .map_err(|e| {
                                                format!(
                                                    "Failed writing data to '{}': {}",
                                                    dest_path.display(),
                                                    e
                                                )
                                            })?;
                                        if entry.mtime_secs > 0 {
                                            let _ = out_file.set_modified(
                                                UNIX_EPOCH + Duration::from_secs(entry.mtime_secs),
                                            );
                                        }
                                        restored_files_count += 1;
                                    }

                                    if last_progress_emit.elapsed() >= Duration::from_millis(140) {
                                        last_progress_emit = Instant::now();
                                        let live_processed = processed_bytes
                                            .saturating_add(in_block_bytes.min(blk.uncompressed_size));
                                        emit_restore_progress(
                                            app,
                                            job_id,
                                            &config.mode,
                                            format!("Restoring {}", blk.key),
                                            Some(blk.key.clone()),
                                            Some(sub_rel_str.clone()),
                                            live_processed,
                                            total_bytes,
                                            &start,
                                            15.0,
                                        );
                                    }
                                }
                            }

                            for (orig_root, dest_root) in junction_pairs {
                                let pair_key = (
                                    orig_root.to_string_lossy().to_ascii_lowercase(),
                                    dest_root.to_string_lossy().to_ascii_lowercase(),
                                );
                                if !seen_junctions.insert(pair_key) {
                                    continue;
                                }
                                if rollback.ensure_dir_tracked(&dest_root).is_err() {
                                    continue;
                                }
                                if let (Ok(c_orig), Ok(c_dest)) =
                                    (fs::canonicalize(&orig_root), fs::canonicalize(&dest_root))
                                {
                                    if c_orig == c_dest {
                                        continue;
                                    }
                                }
                                if let Ok(meta) = fs::symlink_metadata(&orig_root) {
                                    if meta.file_type().is_symlink() {
                                        if let (Ok(c_orig), Ok(c_dest)) =
                                            (fs::canonicalize(&orig_root), fs::canonicalize(&dest_root))
                                        {
                                            if c_orig == c_dest {
                                                continue;
                                            }
                                        }
                                        if config.conflict_policy == ConflictPolicy::Skip {
                                            junction_warnings.push(format!(
                                                "Skipped junction '{}' -> '{}' (existing link preserved by Skip policy)",
                                                orig_root.display(),
                                                dest_root.display()
                                            ));
                                            continue;
                                        }
                                        if let Err(e) = crate::mover::remove_path_robust(&orig_root) {
                                            junction_warnings.push(format!(
                                                "Could not replace existing link '{}': {}",
                                                orig_root.display(),
                                                e
                                            ));
                                            continue;
                                        }
                                    } else if meta.is_dir() {
                                        let is_empty = fs::read_dir(&orig_root)
                                            .map(|mut d| d.next().is_none())
                                            .unwrap_or(false);
                                        if is_empty {
                                            if let Err(e) = fs::remove_dir(&orig_root) {
                                                junction_warnings.push(format!(
                                                    "Could not replace empty dir '{}': {}",
                                                    orig_root.display(),
                                                    e
                                                ));
                                                continue;
                                            }
                                        } else {
                                            junction_warnings.push(format!(
                                                "Skipped junction '{}' -> '{}' (existing non-empty folder preserved)",
                                                orig_root.display(),
                                                dest_root.display()
                                            ));
                                            continue;
                                        }
                                    } else {
                                        junction_warnings.push(format!(
                                            "Skipped junction '{}' -> '{}' (a file exists at link path)",
                                            orig_root.display(),
                                            dest_root.display()
                                        ));
                                        continue;
                                    }
                                }
                                if let Some(parent) = orig_root.parent() {
                                    if let Err(e) = rollback.ensure_dir_tracked(parent) {
                                        junction_warnings.push(format!(
                                            "Could not prepare parent for junction '{}': {}",
                                            orig_root.display(),
                                            e
                                        ));
                                        continue;
                                    }
                                }
                                match crate::mover::create_ntfs_junction(&orig_root, &dest_root) {
                                    Ok(()) => {
                                        rollback.created_junctions.push(orig_root);
                                        created_junctions_count += 1;
                                    }
                                    Err(e) => {
                                        junction_warnings.push(format!(
                                            "Could not create NTFS junction '{}' -> '{}': {}",
                                            orig_root.display(),
                                            dest_root.display(),
                                            e
                                        ));
                                    }
                                }
                            }

                            processed_bytes = processed_bytes.saturating_add(blk.uncompressed_size);
                            next_pos += 1;
                        }
                    }

                    if !pending.is_empty() && next_pos < file_indices_ref.len() {
                        return Err("Parallel restore stream ended unexpectedly".to_string());
                    }
                    Ok(())
                })();

                if extract_res.is_err() {
                    abort_flag.store(true, Ordering::SeqCst);
                    budget.abort();
                    raw_queue.abort();
                    decoded_queue.abort();
                }

                let _ = reader_handle.join();
                for h in worker_handles {
                    let _ = h.join();
                }

                if let Err(e) = extract_res {
                    return Err(e);
                }
                if let Some(e) = first_error.lock().unwrap().clone() {
                    return Err(e);
                }
                Ok(())
            })?;
        }

        if !file_hook_ran {
            file_hook_ran = true;
            if let Some(hook) = post_files_hook {
                hook()?;
            }
        }

        for &idx in &meta_indices {
            if cancel_flag.map(|f| f.load(Ordering::SeqCst)).unwrap_or(false) {
                return Err("Restore cancelled by user".to_string());
            }

            let blk = &index.blocks[idx];
            emit_restore_progress(
                app,
                job_id,
                &config.mode,
                format!("Restoring {}", blk.key),
                Some(blk.key.clone()),
                None,
                processed_bytes,
                total_bytes,
                &start,
                85.0,
            );

            let plain =
                format::read_block_verified(&mut reader, &header, idx, blk, key.as_deref())?;

            match blk.layer.as_str() {
                "runtime" | "memory" | "cache" => {}
                "registry" => {
                    let dumps: Vec<RegistryKeyDump> = serde_json::from_slice(&plain).map_err(|e| {
                        format!("Failed to parse registry block '{}': {}", blk.key, e)
                    })?;
                    for dump in dumps {
                        let key_id =
                            (dump.hive.to_ascii_uppercase(), dump.key_path.to_ascii_lowercase());
                        if seen_reg_snapshot.insert(key_id) {
                            let prev = export_registry_subtree(&dump.hive, &dump.key_path).ok();
                            rollback.registry_backups.push((
                                dump.hive.clone(),
                                dump.key_path.clone(),
                                prev,
                            ));
                        }
                        let count = import_registry_subtree(&dump, &token_replacements)?;
                        restored_registry_count += count as u64;
                    }
                }
                "env" => {
                    if config.update_env {
                        let envs: Vec<EnvVarEntry> =
                            serde_json::from_slice(&plain).map_err(|e| {
                                format!("Failed to parse env block '{}': {}", blk.key, e)
                            })?;
                        let existing_envs = read_env_vars();
                        for env in envs {
                            let env_id = (
                                env.scope.to_ascii_lowercase(),
                                env.name.to_ascii_uppercase(),
                            );
                            if seen_env_snapshot.insert(env_id) {
                                let prev = existing_envs
                                    .iter()
                                    .find(|cur| {
                                        cur.scope.eq_ignore_ascii_case(&env.scope)
                                            && cur.name.eq_ignore_ascii_case(&env.name)
                                    })
                                    .map(|cur| cur.value.clone());
                                rollback.env_backups.push((
                                    env.scope.clone(),
                                    env.name.clone(),
                                    prev,
                                ));
                            }
                            let resolved_val = detokenize_string(&env.value, &ctx, false);
                            write_env_var(&env.scope, &env.name, &resolved_val)?;
                            updated_env_count += 1;
                            env_changed = true;
                        }
                    }
                }
                "shortcuts" => {
                    if config.rebuild_shortcuts {
                        let shortcuts: Vec<ShortcutEntry> =
                            serde_json::from_slice(&plain).map_err(|e| {
                                format!("Failed to parse shortcuts block '{}': {}", blk.key, e)
                            })?;
                        for sc in shortcuts {
                            let lnk = detokenize_string(&sc.lnk_path, &ctx, false);
                            let target = detokenize_string(&sc.target_path, &ctx, false);
                            let args = sc
                                .arguments
                                .as_ref()
                                .map(|a| detokenize_string(a, &ctx, false));
                            let icon = sc
                                .icon_path
                                .as_ref()
                                .map(|i| detokenize_string(i, &ctx, false));
                            if let Some(parent) = Path::new(&lnk).parent() {
                                rollback.ensure_dir_tracked(parent)?;
                            }
                            let lnk_path = Path::new(&lnk);
                            if lnk_path.exists() {
                                rollback.backup_existing_file(lnk_path)?;
                            } else {
                                rollback.record_created_file(lnk_path);
                            }
                            create_windows_shortcut(
                                lnk_path,
                                &target,
                                args.as_deref(),
                                icon.as_deref(),
                            )?;
                        }
                    }
                }
                _ => {}
            }

            processed_bytes = processed_bytes.saturating_add(blk.uncompressed_size);
        }

        if !file_hook_ran {
            if let Some(hook) = post_files_hook {
                hook()?;
            }
        }

        // Synthesize user ENV variables for any heavy cache dir relocated via override
        if config.update_env && !config.heavy_dir_overrides.is_empty() {
            let existing_envs = read_env_vars();
            for hd in &manifest.heavy_dirs {
                let Some(ref var_name) = hd.env_var_name else {
                    continue;
                };
                if var_name.trim().is_empty() {
                    continue;
                }
                let Some(ov) = config.heavy_dir_overrides.get(&hd.id) else {
                    continue;
                };
                let target_val = ov.trim();
                if target_val.is_empty() {
                    continue;
                }
                let env_id = ("user".to_string(), var_name.to_ascii_uppercase());
                if seen_env_snapshot.insert(env_id) {
                    let prev = existing_envs
                        .iter()
                        .find(|cur| {
                            cur.scope.eq_ignore_ascii_case("user")
                                && cur.name.eq_ignore_ascii_case(var_name)
                        })
                        .map(|cur| cur.value.clone());
                    rollback
                        .env_backups
                        .push(("user".to_string(), var_name.clone(), prev));
                }
                write_env_var("user", var_name, target_val)?;
                updated_env_count += 1;
                env_changed = true;
            }
        }

        Ok(())
    })();

    if let Err(err_msg) = exec_result {
        let rb_msg = rollback.rollback();
        let cancelled = cancel_flag.map(|f| f.load(Ordering::SeqCst)).unwrap_or(false);
        if let Some(handle) = app {
            emit_job_progress(
                handle,
                JobProgressEvent {
                    job_id: job_id.to_string(),
                    job_type: if config.mode == RestoreMode::CacheMerge {
                        "cache_merge".to_string()
                    } else {
                        "restore".to_string()
                    },
                    stage: "Rolled back after failure".to_string(),
                    current_block: None,
                    current_item: None,
                    percent: 0.0,
                    processed_bytes: 0,
                    compressed_bytes: None,
                    total_bytes,
                    speed_mbps: 0.0,
                    compression_ratio: None,
                    eta_seconds: None,
                    done: true,
                    cancelled,
                    error: Some(err_msg.clone()),
                },
            );
        }
        return Ok(RestoreResult {
            success: false,
            restored_files_count: 0,
            restored_registry_count: 0,
            updated_env_count: 0,
            created_junctions_count: 0,
            junction_warnings: Vec::new(),
            rolled_back: true,
            rollback_message: Some(rb_msg),
            error: Some(err_msg),
            duration_ms: start.elapsed().as_millis() as u64,
            health_checks: Vec::new(),
        });
    }

    if env_changed {
        broadcast_env_change();
    }
    rollback.commit();

    let health_checks = if config.run_health_checks {
        let suggested = default_checks_for_manifest(manifest);
        health_check_stack_sync(&suggested)
    } else {
        Vec::new()
    };

    if let Some(handle) = app {
        let elapsed = start.elapsed().as_secs_f64().max(0.001);
        let speed_mbps = (total_bytes as f64 / (1024.0 * 1024.0)) / elapsed;
        emit_job_progress(
            handle,
            JobProgressEvent {
                job_id: job_id.to_string(),
                job_type: if config.mode == RestoreMode::CacheMerge {
                    "cache_merge".to_string()
                } else {
                    "restore".to_string()
                },
                stage: "Restore completed".to_string(),
                current_block: None,
                current_item: None,
                percent: 100.0,
                processed_bytes: total_bytes,
                compressed_bytes: None,
                total_bytes,
                speed_mbps,
                compression_ratio: None,
                eta_seconds: Some(0),
                done: true,
                cancelled: false,
                error: None,
            },
        );
    }

    Ok(RestoreResult {
        success: true,
        restored_files_count,
        restored_registry_count,
        updated_env_count,
        created_junctions_count,
        junction_warnings,
        rolled_back: false,
        rollback_message: None,
        error: None,
        duration_ms: start.elapsed().as_millis() as u64,
        health_checks,
    })
}

pub fn restore_bundle_sync(
    config: &RestoreConfig,
    app: Option<&tauri::AppHandle>,
    cancel_flag: Option<&Arc<AtomicBool>>,
) -> Result<RestoreResult, String> {
    let job_id = format!("restore-{}", uuid::Uuid::new_v4());
    restore_bundle_with_hook(config, app, cancel_flag, &job_id, None)
}

fn selected_blocks_bytes(index: &ArchiveIndex, selected_indices: &[usize]) -> u64 {
    selected_indices
        .iter()
        .map(|&i| index.blocks[i].uncompressed_size)
        .sum()
}

fn default_checks_for_manifest(manifest: &PackageManifest) -> Vec<HealthCheckItem> {
    let text = manifest
        .apps
        .iter()
        .map(|a| format!("{} {} {}", a.id, a.name, a.recipe_id.as_deref().unwrap_or("")))
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase();

    let mut checks = Vec::new();
    if text.contains("flutter") || text.contains("dart") {
        checks.push(HealthCheckItem {
            label: "Flutter SDK".to_string(),
            command: "flutter".to_string(),
            args: vec!["--version".to_string()],
        });
    }
    if text.contains("node") || text.contains("npm") {
        checks.push(HealthCheckItem {
            label: "Node.js".to_string(),
            command: "node".to_string(),
            args: vec!["-v".to_string()],
        });
    }
    if text.contains("python") || text.contains("pip") {
        checks.push(HealthCheckItem {
            label: "Python".to_string(),
            command: "python".to_string(),
            args: vec!["--version".to_string()],
        });
    }
    if text.contains("rust") || text.contains("cargo") {
        checks.push(HealthCheckItem {
            label: "Rust / Cargo".to_string(),
            command: "cargo".to_string(),
            args: vec!["--version".to_string()],
        });
    }
    checks
}

pub fn health_check_stack_sync(checks: &[HealthCheckItem]) -> Vec<HealthCheckResult> {
    checks.iter().map(run_single_health_check).collect()
}

fn run_single_health_check(item: &HealthCheckItem) -> HealthCheckResult {
    use std::process::{Command, Stdio};

    #[cfg(target_os = "windows")]
    const CREATE_NO_WINDOW: u32 = 0x08000000;

    let spawn_direct = || {
        let mut cmd = Command::new(&item.command);
        cmd.args(&item.args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        cmd.spawn()
    };

    let child_res = match spawn_direct() {
        Ok(c) => Ok(c),
        Err(e) if cfg!(target_os = "windows") && e.kind() == std::io::ErrorKind::NotFound => {
            let mut cmd = Command::new("cmd");
            cmd.arg("/C")
                .arg(&item.command)
                .args(&item.args)
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            #[cfg(target_os = "windows")]
            {
                use std::os::windows::process::CommandExt;
                cmd.creation_flags(CREATE_NO_WINDOW);
            }
            cmd.spawn()
        }
        Err(e) => Err(e),
    };

    let mut child = match child_res {
        Ok(c) => c,
        Err(e) => {
            return HealthCheckResult {
                label: item.label.clone(),
                command: format!("{} {}", item.command, item.args.join(" ")).trim().to_string(),
                passed: false,
                output: format!("Failed to execute '{}': {}", item.command, e),
                exit_code: None,
            };
        }
    };

    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return HealthCheckResult {
                        label: item.label.clone(),
                        command: format!("{} {}", item.command, item.args.join(" "))
                            .trim()
                            .to_string(),
                        passed: false,
                        output: "Health check timed out after 10s".to_string(),
                        exit_code: None,
                    };
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(e) => {
                return HealthCheckResult {
                    label: item.label.clone(),
                    command: format!("{} {}", item.command, item.args.join(" "))
                        .trim()
                        .to_string(),
                    passed: false,
                    output: format!("Failed waiting for command: {}", e),
                    exit_code: None,
                };
            }
        }
    }

    match child.wait_with_output() {
        Ok(output) => {
            let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            let combined = match (stdout.is_empty(), stderr.is_empty()) {
                (false, true) => stdout,
                (true, false) => stderr,
                (false, false) => format!("{}\n{}", stdout, stderr),
                (true, true) => String::new(),
            };
            HealthCheckResult {
                label: item.label.clone(),
                command: format!("{} {}", item.command, item.args.join(" "))
                    .trim()
                    .to_string(),
                passed: output.status.success(),
                output: combined,
                exit_code: output.status.code(),
            }
        }
        Err(e) => HealthCheckResult {
            label: item.label.clone(),
            command: format!("{} {}", item.command, item.args.join(" ")).trim().to_string(),
            passed: false,
            output: format!("Failed reading command output: {}", e),
            exit_code: None,
        },
    }
}
