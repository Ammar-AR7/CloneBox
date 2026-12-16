pub mod footprint;
pub mod icons;
pub mod recipes;
pub mod registry;

use crate::models::{AppFootprint, CustomDevStack, DevStack, InstalledApp};
use std::sync::{Mutex, OnceLock};

static CACHED_APPS: OnceLock<Mutex<Option<Vec<InstalledApp>>>> = OnceLock::new();
static CACHED_STACKS: OnceLock<Mutex<Option<Vec<DevStack>>>> = OnceLock::new();

fn apps_cache() -> &'static Mutex<Option<Vec<InstalledApp>>> {
    CACHED_APPS.get_or_init(|| Mutex::new(None))
}

fn stacks_cache() -> &'static Mutex<Option<Vec<DevStack>>> {
    CACHED_STACKS.get_or_init(|| Mutex::new(None))
}

/// Synchronously scan installed applications from Windows Uninstall registry hives
/// and extract cached 32x32 PNG icons.
pub fn scan_installed_apps_sync() -> Vec<InstalledApp> {
    let apps = registry::scan_uninstall_apps();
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

    let apps = {
        let cached = match apps_cache().lock() {
            Ok(g) => g.clone(),
            Err(p) => p.into_inner().clone(),
        };
        cached.unwrap_or_else(scan_installed_apps_sync)
    };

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
