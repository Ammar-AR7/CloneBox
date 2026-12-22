pub mod browsers;
pub mod cache;
pub mod footprint;
pub mod games_db;
pub mod icons;
pub mod recipes;
pub mod registry;
pub mod store_apps;

use crate::models::{
    AppCategory, AppFootprint, AppFootprintOverride, CatalogScanMeta, CatalogScanResult,
    CustomAppEntry, CustomAppProbeResult, CustomDevStack, DevStack, InstalledApp,
};
use chrono::Utc;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

static CACHED_CATALOG: OnceLock<Mutex<Option<cache::CatalogCacheData>>> = OnceLock::new();
static CACHED_STACKS: OnceLock<Mutex<Option<Vec<DevStack>>>> = OnceLock::new();

fn catalog_cache_mem() -> &'static Mutex<Option<cache::CatalogCacheData>> {
    CACHED_CATALOG.get_or_init(|| Mutex::new(None))
}

fn stacks_cache() -> &'static Mutex<Option<Vec<DevStack>>> {
    CACHED_STACKS.get_or_init(|| Mutex::new(None))
}

/// Invalidates the in-memory and disk catalog cache (`catalog_cache.json`).
pub fn invalidate_catalog_cache() {
    {
        let mut guard = match catalog_cache_mem().lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        *guard = None;
    }
    cache::invalidate_catalog_cache_in_dir(&cache::get_cache_dir());
}

/// Invalidates the cached footprint for a single `app_id` in `footprint_cache.json`.
pub fn invalidate_footprint_cache_for_app(app_id: &str) {
    let clean = app_id.trim();
    if !clean.is_empty() {
        cache::invalidate_footprint_entry_in_dir(&cache::get_cache_dir(), clean);
    }
}

/// Invalidates both catalog and footprint caches (in-memory and on disk).
pub fn invalidate_all_discovery_caches() {
    {
        let mut guard = match catalog_cache_mem().lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        *guard = None;
    }
    {
        let mut guard = match stacks_cache().lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        *guard = None;
    }
    cache::invalidate_all_caches_in_dir(&cache::get_cache_dir());
}

fn custom_app_to_installed_app(
    custom: &CustomAppEntry,
    cached_prev: Option<&InstalledApp>,
    running_paths: &HashSet<String>,
    running_names: &HashSet<String>,
) -> InstalledApp {
    let exe_or_dir = custom
        .executable_path
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(custom.install_location.as_str());

    let can_reuse_prev = cached_prev.is_some_and(|p| {
        p.is_custom
            && p.install_location == custom.install_location
            && p.executable_path == custom.executable_path
            && p.name == custom.name
            && p.version == custom.version
            && p.publisher == custom.publisher
    });

    let icon_base64 = custom
        .icon_base64
        .clone()
        .or_else(|| {
            if can_reuse_prev {
                cached_prev.and_then(|p| p.icon_base64.clone())
            } else {
                None
            }
        })
        .or_else(|| icons::extract_icon_base64(exe_or_dir, &custom.install_location));

    let estimated_size_bytes = if custom.install_location.trim().is_empty() {
        0
    } else if can_reuse_prev {
        cached_prev.map(|p| p.estimated_size_bytes).unwrap_or(0)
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

    let protection = Some(crate::safety::is_system_protected_app(
        &custom.name,
        &custom.publisher,
        &custom.install_location,
        &app_group,
        None,
        false,
        None,
    ));
    let browser_family = browsers::detect_browser_family(
        &custom.name,
        Some(&custom.install_location),
        custom.executable_path.as_deref(),
    );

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
        protection,
        browser_family,
    }
}

/// Scans installed applications with persistent disk caching (`catalog_cache.json`) and
/// incremental Uninstall hive diffing. Returns cached catalog + live running-process overlay
/// in `<15ms` when cache is valid and Uninstall hives/custom_apps haven't changed.
pub fn scan_installed_apps_with_options_sync(force_refresh: bool) -> CatalogScanResult {
    let started = Instant::now();
    let cache_dir = cache::get_cache_dir();
    let custom_apps = crate::vault::load_settings_default().custom_apps;
    let custom_sig = cache::compute_custom_apps_signature(&custom_apps);
    let snapshots = registry::collect_uninstall_hive_snapshots();

    let existing_cache: Option<cache::CatalogCacheData> = {
        let mem = match catalog_cache_mem().lock() {
            Ok(g) => g.clone(),
            Err(p) => p.into_inner().clone(),
        };
        mem.or_else(|| cache::load_catalog_cache_from_dir(&cache_dir))
    };

    if !force_refresh {
        if let Some(mut cached) = existing_cache.clone() {
            if cached.uninstall_snapshots == snapshots
                && cached.custom_apps_signature == custom_sig
                && !snapshots.is_empty()
            {
                registry::overlay_running_status(&mut cached.apps);
                let elapsed_ms = started.elapsed().as_millis() as u64;
                let total_apps = cached.apps.len();
                let meta = CatalogScanMeta {
                    scan_timestamp: cached.scan_timestamp.clone(),
                    last_scan_ms: elapsed_ms,
                    from_cache: true,
                    total_apps,
                };
                if !cached.stacks.is_empty() {
                    let mut sg = match stacks_cache().lock() {
                        Ok(g) => g,
                        Err(p) => p.into_inner(),
                    };
                    if sg.is_none() {
                        *sg = Some(cached.stacks.clone());
                    }
                }
                let apps_out = cached.apps.clone();
                let mut guard = match catalog_cache_mem().lock() {
                    Ok(g) => g,
                    Err(p) => p.into_inner(),
                };
                *guard = Some(cached);
                return CatalogScanResult {
                    apps: apps_out,
                    meta,
                };
            }
        }
    }

    let prev_apps: Vec<InstalledApp> = if force_refresh {
        Vec::new()
    } else {
        existing_cache
            .as_ref()
            .map(|c| c.apps.clone())
            .unwrap_or_default()
    };

    let mut apps = registry::scan_uninstall_apps_incremental(&prev_apps);

    // Merge user-installed Microsoft Store / MSIX / UWP apps (deduped against Win32 entries).
    let store_entries = store_apps::discover_store_apps();
    if !store_entries.is_empty() {
        let store_installed = store_apps::store_apps_to_installed_apps(&store_entries);
        let mut seen_names: HashSet<String> = apps
            .iter()
            .map(|a| a.name.trim().to_ascii_lowercase())
            .collect();
        let mut seen_locs: HashSet<String> = apps
            .iter()
            .filter_map(|a| {
                let norm = a
                    .install_location
                    .trim()
                    .replace('/', "\\")
                    .trim_end_matches('\\')
                    .to_ascii_lowercase();
                if norm.is_empty() { None } else { Some(norm) }
            })
            .collect();
        let mut seen_ids: HashSet<String> = apps.iter().map(|a| a.id.clone()).collect();

        for s_app in store_installed {
            let name_lc = s_app.name.trim().to_ascii_lowercase();
            let loc_lc = s_app
                .install_location
                .trim()
                .replace('/', "\\")
                .trim_end_matches('\\')
                .to_ascii_lowercase();
            if seen_ids.contains(&s_app.id)
                || (!name_lc.is_empty() && seen_names.contains(&name_lc))
                || (!loc_lc.is_empty() && seen_locs.contains(&loc_lc))
            {
                continue;
            }
            seen_ids.insert(s_app.id.clone());
            if !name_lc.is_empty() {
                seen_names.insert(name_lc);
            }
            if !loc_lc.is_empty() {
                seen_locs.insert(loc_lc);
            }
            apps.push(s_app);
        }
        apps.sort_by(|a, b| {
            a.name
                .to_ascii_lowercase()
                .cmp(&b.name.to_ascii_lowercase())
        });
    }

    if !custom_apps.is_empty() {
        let prev_custom_by_id: HashMap<String, &InstalledApp> = prev_apps
            .iter()
            .filter(|a| a.is_custom)
            .map(|a| (a.id.clone(), a))
            .collect();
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
            let prev = if force_refresh {
                None
            } else {
                prev_custom_by_id.get(&custom.id).copied()
            };
            apps.push(custom_app_to_installed_app(
                custom,
                prev,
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

    let stacks_snapshot = {
        let sg = match stacks_cache().lock() {
            Ok(g) => g.clone(),
            Err(p) => p.into_inner().clone(),
        };
        sg.or_else(|| existing_cache.map(|c| c.stacks))
            .unwrap_or_default()
    };

    let elapsed_ms = started.elapsed().as_millis() as u64;
    let scan_timestamp = Utc::now().to_rfc3339();
    let total_apps = apps.len();

    let cache_data = cache::CatalogCacheData {
        format_version: cache::CATALOG_CACHE_FORMAT_VERSION,
        apps: apps.clone(),
        stacks: stacks_snapshot,
        last_scan_ms: elapsed_ms,
        scan_timestamp: scan_timestamp.clone(),
        uninstall_snapshots: snapshots,
        custom_apps_signature: custom_sig,
    };
    let _ = cache::save_catalog_cache_to_dir(&cache_dir, &cache_data);

    {
        let mut guard = match catalog_cache_mem().lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        *guard = Some(cache_data);
    }

    CatalogScanResult {
        apps,
        meta: CatalogScanMeta {
            scan_timestamp,
            last_scan_ms: elapsed_ms,
            from_cache: false,
            total_apps,
        },
    }
}

/// Synchronously scan installed applications from Windows Uninstall registry hives
/// plus user-added custom apps/games, leveraging persistent cache and incremental diff.
pub fn scan_installed_apps_sync() -> Vec<InstalledApp> {
    scan_installed_apps_with_options_sync(false).apps
}

/// Synchronously probe all built-in Dev Stack recipes (Flutter, Node/Node-RED, Android SDK,
/// Python, Rust/Cargo, VS Code, Dev Dotfiles).
pub fn scan_dev_stacks_sync() -> Vec<DevStack> {
    // Return in-memory or on-disk cached stacks immediately so switching to Dev Stacks never blocks on a full disk walk.
    // Explicit refresh calls `invalidate_all_discovery_caches` before scanning.
    {
        let guard = match stacks_cache().lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        if let Some(cached) = guard.as_ref() {
            if !cached.is_empty() {
                return cached.clone();
            }
        }
    }
    let cache_dir = cache::get_cache_dir();
    if let Some(cat) = cache::load_catalog_cache_from_dir(&cache_dir) {
        if !cat.stacks.is_empty() {
            let mut guard = match stacks_cache().lock() {
                Ok(g) => g,
                Err(p) => p.into_inner(),
            };
            *guard = Some(cat.stacks.clone());
            return cat.stacks;
        }
    }

    let stacks = recipes::scan_dev_stacks_with_recipes();
    {
        let mut guard = match stacks_cache().lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        *guard = Some(stacks.clone());
    }
    if let Some(mut cat) = cache::load_catalog_cache_from_dir(&cache_dir) {
        cat.stacks = stacks.clone();
        let _ = cache::save_catalog_cache_to_dir(&cache_dir, &cat);
    }
    stacks
}

/// Synchronously inspect deep footprints for the requested `app_ids` with optional `footprint_cache.json` reuse.
pub fn inspect_app_footprint_with_options_sync(
    app_ids: &[String],
    force_refresh: bool,
) -> Vec<AppFootprint> {
    if app_ids.is_empty() {
        return Vec::new();
    }

    let mut apps = {
        let cached = match catalog_cache_mem().lock() {
            Ok(g) => g.clone(),
            Err(p) => p.into_inner().clone(),
        };
        cached
            .map(|c| c.apps)
            .unwrap_or_else(scan_installed_apps_sync)
    };

    let settings = crate::vault::load_settings_default();
    if app_ids.iter().any(|id| !apps.iter().any(|a| &a.id == id)) && !settings.custom_apps.is_empty() {
        let (running_paths, running_names) = registry::collect_running_process_snapshot();
        for custom in &settings.custom_apps {
            if !apps.iter().any(|a| a.id == custom.id) {
                apps.push(custom_app_to_installed_app(
                    custom,
                    None,
                    &running_paths,
                    &running_names,
                ));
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

    let cache_dir = cache::get_cache_dir();
    let mut fp_cache = cache::load_footprint_cache_from_dir(&cache_dir);
    let now_ms = cache::now_epoch_ms();
    let roots = footprint::DiscoveryRoots::from_system_env();

    let mut cached_hits: HashMap<String, AppFootprint> = HashMap::new();
    let mut missing_ids: Vec<(String, String)> = Vec::new();

    for id in app_ids {
        let custom_app = settings.custom_apps.iter().find(|c| &c.id == id);
        let override_cfg = settings.app_path_overrides.get(id);
        let inst_loc = apps
            .iter()
            .find(|a| &a.id == id)
            .map(|a| a.install_location.as_str())
            .or_else(|| custom_app.map(|c| c.install_location.as_str()));
        let sig = cache::compute_footprint_signature(id, custom_app, override_cfg, inst_loc);

        if !force_refresh {
            if let Some(entry) = fp_cache.entries.get(id) {
                if entry.signature == sig
                    && now_ms.saturating_sub(entry.cached_at_ms) <= cache::FOOTPRINT_CACHE_TTL_MS
                {
                    cached_hits.insert(id.clone(), entry.footprint.clone());
                    continue;
                }
            }
        }
        missing_ids.push((id.clone(), sig));
    }

    if !missing_ids.is_empty() {
        let computed: Vec<(String, String, Option<AppFootprint>)> = std::thread::scope(|s| {
            let handles: Vec<_> = missing_ids
                .iter()
                .map(|(id, sig)| {
                    let apps_ref = &apps;
                    let stacks_ref = &stacks;
                    let custom_app = settings.custom_apps.iter().find(|c| &c.id == id);
                    let override_cfg = settings.app_path_overrides.get(id);
                    let roots_ref = &roots;
                    let id_str = id.as_str();
                    let sig_clone = sig.clone();
                    s.spawn(move || {
                        let fp = footprint::collect_app_footprint_with_context(
                            id_str,
                            apps_ref,
                            stacks_ref,
                            custom_app,
                            override_cfg,
                            roots_ref,
                        );
                        (id_str.to_string(), sig_clone, fp)
                    })
                })
                .collect();

            handles.into_iter().filter_map(|h| h.join().ok()).collect()
        });

        let mut cache_dirty = false;
        let finish_ms = cache::now_epoch_ms();
        for (id, sig, fp_opt) in computed {
            if let Some(fp) = fp_opt {
                fp_cache.entries.insert(
                    id.clone(),
                    cache::CachedFootprintEntry {
                        footprint: fp.clone(),
                        cached_at_ms: finish_ms,
                        signature: sig,
                    },
                );
                cached_hits.insert(id, fp);
                cache_dirty = true;
            }
        }
        if cache_dirty {
            let _ = cache::save_footprint_cache_to_dir(&cache_dir, &fp_cache);
        }
    }

    app_ids
        .iter()
        .filter_map(|id| cached_hits.get(id).cloned())
        .collect()
}

/// Synchronously inspect deep footprints for the requested `app_ids` (matching installed apps
/// and/or dev stacks).
pub fn inspect_app_footprint_sync(app_ids: &[String]) -> Vec<AppFootprint> {
    inspect_app_footprint_with_options_sync(app_ids, false)
}

#[tauri::command]
pub async fn scan_installed_apps() -> Result<Vec<InstalledApp>, String> {
    tauri::async_runtime::spawn_blocking(scan_installed_apps_sync)
        .await
        .map_err(|e| format!("Failed to scan installed apps: {}", e))
}

#[tauri::command]
pub async fn scan_installed_apps_with_options(
    force_refresh: Option<bool>,
) -> Result<CatalogScanResult, String> {
    let force = force_refresh.unwrap_or(false);
    tauri::async_runtime::spawn_blocking(move || scan_installed_apps_with_options_sync(force))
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
pub async fn inspect_app_footprint_with_options(
    app_ids: Vec<String>,
    force_refresh: Option<bool>,
) -> Result<Vec<AppFootprint>, String> {
    let force = force_refresh.unwrap_or(false);
    tauri::async_runtime::spawn_blocking(move || {
        inspect_app_footprint_with_options_sync(&app_ids, force)
    })
    .await
    .map_err(|e| format!("Failed to inspect app footprint: {}", e))
}

#[tauri::command]
pub async fn invalidate_discovery_cache() -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(invalidate_all_discovery_caches)
        .await
        .map_err(|e| format!("Failed to invalidate discovery cache: {}", e))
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
        let target_id = stack.id.clone();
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
        let settings_path =
            crate::vault::get_settings_path_in_dir(&crate::vault::get_clonebox_data_dir());
        crate::vault::save_settings_to_path(&settings, &settings_path)?;
        invalidate_footprint_cache_for_app(&target_id);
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
        let settings_path =
            crate::vault::get_settings_path_in_dir(&crate::vault::get_clonebox_data_dir());
        crate::vault::save_settings_to_path(&settings, &settings_path)?;
        invalidate_footprint_cache_for_app(&target_id);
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
        let target_id = app.id.clone();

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
        let settings_path =
            crate::vault::get_settings_path_in_dir(&crate::vault::get_clonebox_data_dir());
        crate::vault::save_settings_to_path(&settings, &settings_path)?;
        invalidate_footprint_cache_for_app(&target_id);
        Ok(scan_installed_apps_with_options_sync(false).apps)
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
        let settings_path =
            crate::vault::get_settings_path_in_dir(&crate::vault::get_clonebox_data_dir());
        crate::vault::save_settings_to_path(&settings, &settings_path)?;
        invalidate_footprint_cache_for_app(&target_id);
        Ok(scan_installed_apps_with_options_sync(false).apps)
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
        let settings_path =
            crate::vault::get_settings_path_in_dir(&crate::vault::get_clonebox_data_dir());
        crate::vault::save_settings_to_path(&settings, &settings_path)?;

        invalidate_footprint_cache_for_app(&clean_id);
        inspect_app_footprint_with_options_sync(&[clean_id], true)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scan_installed_apps_with_options_uses_disk_cache_on_repeat_call() {
        let first = scan_installed_apps_with_options_sync(true);
        let second = scan_installed_apps_with_options_sync(false);
        // On Windows where Uninstall hives exist, second call hits cache rapidly
        if !first.apps.is_empty() {
            assert!(second.meta.from_cache);
            assert_eq!(first.apps.len(), second.apps.len());
        }
    }
}
