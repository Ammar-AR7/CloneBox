pub mod footprint;
pub mod icons;
pub mod recipes;
pub mod registry;

use crate::models::{
    AppCategory, AppFootprint, AppFootprintOverride, CustomAppEntry, CustomAppProbeResult,
    CustomDevStack, DevStack, InstalledApp,
};
use std::collections::HashSet;
use std::path::Path;
use std::sync::{Mutex, OnceLock};

static CACHED_APPS: OnceLock<Mutex<Option<Vec<InstalledApp>>>> = OnceLock::new();
static CACHED_STACKS: OnceLock<Mutex<Option<Vec<DevStack>>>> = OnceLock::new();

fn apps_cache() -> &'static Mutex<Option<Vec<InstalledApp>>> {
    CACHED_APPS.get_or_init(|| Mutex::new(None))
}

fn stacks_cache() -> &'static Mutex<Option<Vec<DevStack>>> {
    CACHED_STACKS.get_or_init(|| Mutex::new(None))
}

fn custom_app_to_installed_app(
    custom: &CustomAppEntry,
    running_paths: &HashSet<String>,
    running_names: &HashSet<String>,
) -> InstalledApp {
    let exe_or_dir = custom
        .executable_path
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(custom.install_location.as_str());
    let icon_base64 = custom
        .icon_base64
        .clone()
        .or_else(|| icons::extract_icon_base64(exe_or_dir, &custom.install_location));
    let estimated_size_bytes = if custom.install_location.trim().is_empty() {
        0
    } else {
        footprint::dir_size_safe(Path::new(&custom.install_location))
    };
    let is_running = registry::is_app_running(
        &custom.install_location,
        exe_or_dir,
        running_paths,
        running_names,
    );
    let app_group = if custom.app_group.trim().is_empty() {
        if custom.steam_app_id.is_some() {
            "games".to_string()
        } else {
            "apps".to_string()
        }
    } else {
        custom.app_group.clone()
    };

    InstalledApp {
        id: custom.id.clone(),
        name: custom.name.clone(),
        version: custom.version.clone(),
        publisher: custom.publisher.clone(),
        install_location: custom.install_location.clone(),
        display_icon: exe_or_dir.to_string(),
        icon_base64,
        uninstall_string: None,
        estimated_size_bytes,
        install_date: None,
        category: AppCategory::Portable,
        registry_key: None,
        linked_app_ids: Vec::new(),
        recipe_id: None,
        app_group,
        is_running,
        is_custom: true,
        executable_path: custom.executable_path.clone(),
    }
}

/// Synchronously scan installed applications from Windows Uninstall registry hives
/// plus user-added custom apps/games, extracting cached icons and live running status.
pub fn scan_installed_apps_sync() -> Vec<InstalledApp> {
    let mut apps = registry::scan_uninstall_apps();
    let custom_apps = crate::vault::load_settings_default().custom_apps;

    if !custom_apps.is_empty() {
        let (running_paths, running_names) = registry::collect_running_process_snapshot();
        let mut seen_ids: HashSet<String> = apps.iter().map(|a| a.id.clone()).collect();
        for custom in &custom_apps {
            if custom.id.trim().is_empty() || custom.name.trim().is_empty() {
                continue;
            }
            if seen_ids.contains(&custom.id) {
                apps.retain(|a| a.id != custom.id);
            }
            seen_ids.insert(custom.id.clone());
            apps.push(custom_app_to_installed_app(
                custom,
                &running_paths,
                &running_names,
            ));
        }
        apps.sort_by(|a, b| {
            a.name
                .to_ascii_lowercase()
                .cmp(&b.name.to_ascii_lowercase())
        });
    }

    let mut guard = match apps_cache().lock() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    };
    *guard = Some(apps.clone());
    apps
}

/// Synchronously probe all built-in Dev Stack recipes (Flutter, Node/Node-RED, Android SDK,
/// Python, Rust/Cargo, VS Code, Dev Dotfiles).
pub fn scan_dev_stacks_sync() -> Vec<DevStack> {
    let stacks = recipes::scan_dev_stacks_with_recipes();
    let mut guard = match stacks_cache().lock() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    };
    *guard = Some(stacks.clone());
    stacks
}

/// Synchronously inspect deep footprints for the requested `app_ids` (matching installed apps
/// and/or dev stacks).
pub fn inspect_app_footprint_sync(app_ids: &[String]) -> Vec<AppFootprint> {
    if app_ids.is_empty() {
        return Vec::new();
    }

    let mut apps = {
        let cached = match apps_cache().lock() {
            Ok(g) => g.clone(),
            Err(p) => p.into_inner().clone(),
        };
        cached.unwrap_or_else(scan_installed_apps_sync)
    };

    // Ensure custom apps are always visible to footprint inspection even if cache predated add_custom_app
    if app_ids.iter().any(|id| !apps.iter().any(|a| &a.id == id)) {
        let custom_apps = crate::vault::load_settings_default().custom_apps;
        if !custom_apps.is_empty() {
            let (running_paths, running_names) = registry::collect_running_process_snapshot();
            for custom in &custom_apps {
                if !apps.iter().any(|a| a.id == custom.id) {
                    apps.push(custom_app_to_installed_app(
                        custom,
                        &running_paths,
                        &running_names,
                    ));
                }
            }
        }
    }

    let stacks = {
        let cached = match stacks_cache().lock() {
            Ok(g) => g.clone(),
            Err(p) => p.into_inner().clone(),
        };
        cached.unwrap_or_else(scan_dev_stacks_sync)
    };

    std::thread::scope(|s| {
        let handles: Vec<_> = app_ids
            .iter()
            .map(|id| {
                let apps_ref = &apps;
                let stacks_ref = &stacks;
                s.spawn(move || footprint::collect_app_footprint(id, apps_ref, stacks_ref))
            })
            .collect();

        handles
            .into_iter()
            .filter_map(|h| h.join().ok().flatten())
            .collect()
    })
}

#[tauri::command]
pub async fn scan_installed_apps() -> Result<Vec<InstalledApp>, String> {
    tauri::async_runtime::spawn_blocking(scan_installed_apps_sync)
        .await
        .map_err(|e| format!("Failed to scan installed apps: {}", e))
}

#[tauri::command]
pub async fn scan_dev_stacks() -> Result<Vec<DevStack>, String> {
    tauri::async_runtime::spawn_blocking(scan_dev_stacks_sync)
        .await
        .map_err(|e| format!("Failed to scan dev stacks: {}", e))
}

#[tauri::command]
pub async fn inspect_app_footprint(app_ids: Vec<String>) -> Result<Vec<AppFootprint>, String> {
    tauri::async_runtime::spawn_blocking(move || inspect_app_footprint_sync(&app_ids))
        .await
        .map_err(|e| format!("Failed to inspect app footprint: {}", e))
}

#[tauri::command]
pub async fn add_custom_dev_stack(mut stack: CustomDevStack) -> Result<Vec<DevStack>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let clean_name = stack.name.trim().to_string();
        if clean_name.is_empty() {
            return Err("Dev stack name cannot be empty".to_string());
        }
        stack.name = clean_name;
        if stack.id.trim().is_empty() {
            stack.id = format!("custom-{}", registry::make_app_id(&stack.name));
        }
        let mut settings = crate::vault::load_settings_default();
        if let Some(existing) = settings
            .custom_dev_stacks
            .iter_mut()
            .find(|s| s.id.eq_ignore_ascii_case(&stack.id))
        {
            *existing = stack;
        } else {
            settings.custom_dev_stacks.push(stack);
        }
        let settings_path = crate::vault::get_settings_path_in_dir(&crate::vault::get_clonebox_data_dir());
        crate::vault::save_settings_to_path(&settings, &settings_path)?;
        Ok(scan_dev_stacks_sync())
    })
    .await
    .map_err(|e| format!("Failed to add custom dev stack: {}", e))?
}

#[tauri::command]
pub async fn remove_custom_dev_stack(id: String) -> Result<Vec<DevStack>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let target_id = id.trim().to_string();
        let mut settings = crate::vault::load_settings_default();
        settings
            .custom_dev_stacks
            .retain(|s| !s.id.eq_ignore_ascii_case(&target_id));
        let settings_path = crate::vault::get_settings_path_in_dir(&crate::vault::get_clonebox_data_dir());
        crate::vault::save_settings_to_path(&settings, &settings_path)?;
        Ok(scan_dev_stacks_sync())
    })
    .await
    .map_err(|e| format!("Failed to remove custom dev stack: {}", e))?
}

#[tauri::command]
pub async fn probe_custom_app_source(path: String) -> Result<CustomAppProbeResult, String> {
    tauri::async_runtime::spawn_blocking(move || footprint::probe_custom_app_source_sync(&path))
        .await
        .map_err(|e| format!("Failed to probe custom app source: {}", e))?
}

#[tauri::command]
pub async fn add_custom_app(mut app: CustomAppEntry) -> Result<Vec<InstalledApp>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let clean_name = app.name.trim().to_string();
        if clean_name.is_empty() {
            return Err("Application or game name cannot be empty.".to_string());
        }
        let clean_loc = app.install_location.trim().to_string();
        if clean_loc.is_empty() || !Path::new(&clean_loc).exists() {
            return Err("Install location must point to an existing directory.".to_string());
        }
        app.name = clean_name;
        app.install_location = clean_loc;
        if app.id.trim().is_empty() {
            app.id = format!("custom-{}", registry::make_app_id(&app.name));
        }

        let mut settings = crate::vault::load_settings_default();
        if let Some(existing) = settings
            .custom_apps
            .iter_mut()
            .find(|a| a.id.eq_ignore_ascii_case(&app.id))
        {
            *existing = app;
        } else {
            settings.custom_apps.push(app);
        }
        let settings_path = crate::vault::get_settings_path_in_dir(&crate::vault::get_clonebox_data_dir());
        crate::vault::save_settings_to_path(&settings, &settings_path)?;
        Ok(scan_installed_apps_sync())
    })
    .await
    .map_err(|e| format!("Failed to add custom app: {}", e))?
}

#[tauri::command]
pub async fn remove_custom_app(id: String) -> Result<Vec<InstalledApp>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let target_id = id.trim().to_string();
        let mut settings = crate::vault::load_settings_default();
        settings
            .custom_apps
            .retain(|a| !a.id.eq_ignore_ascii_case(&target_id));
        settings.app_path_overrides.remove(&target_id);
        let settings_path = crate::vault::get_settings_path_in_dir(&crate::vault::get_clonebox_data_dir());
        crate::vault::save_settings_to_path(&settings, &settings_path)?;
        Ok(scan_installed_apps_sync())
    })
    .await
    .map_err(|e| format!("Failed to remove custom app: {}", e))?
}

#[tauri::command]
pub async fn save_app_path_override(
    app_id: String,
    override_config: AppFootprintOverride,
) -> Result<AppFootprint, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let clean_id = app_id.trim().to_string();
        if clean_id.is_empty() {
            return Err("app_id cannot be empty.".to_string());
        }
        let mut settings = crate::vault::load_settings_default();
        settings
            .app_path_overrides
            .insert(clean_id.clone(), override_config);
        let settings_path = crate::vault::get_settings_path_in_dir(&crate::vault::get_clonebox_data_dir());
        crate::vault::save_settings_to_path(&settings, &settings_path)?;

        inspect_app_footprint_sync(&[clean_id])
            .into_iter()
            .next()
            .ok_or_else(|| "Failed to re-inspect footprint after saving path override.".to_string())
    })
    .await
    .map_err(|e| format!("Failed to save app path override: {}", e))?
}

#[tauri::command]
pub async fn measure_path_size(path: String) -> Result<u64, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let trimmed = path.trim();
        if trimmed.is_empty() {
            return Ok(0);
        }
        Ok(footprint::dir_size_safe(Path::new(trimmed)))
    })
    .await
    .map_err(|e| format!("Failed to measure path size: {}", e))?
}
