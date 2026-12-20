use crate::models::{AppFootprint, AppFootprintOverride, CustomAppEntry, DevStack, InstalledApp};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const CATALOG_CACHE_FORMAT_VERSION: u32 = 2;
pub const FOOTPRINT_CACHE_FORMAT_VERSION: u32 = 2;
pub const FOOTPRINT_CACHE_TTL_MS: u64 = 5 * 60 * 1000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UninstallHiveSnapshot {
    pub key_path: String,
    pub subkey_count: u32,
    pub last_write_time_100ns: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogCacheData {
    pub format_version: u32,
    pub apps: Vec<InstalledApp>,
    #[serde(default)]
    pub stacks: Vec<DevStack>,
    pub last_scan_ms: u64,
    pub scan_timestamp: String,
    #[serde(default)]
    pub uninstall_snapshots: Vec<UninstallHiveSnapshot>,
    #[serde(default)]
    pub custom_apps_signature: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CachedFootprintEntry {
    pub footprint: AppFootprint,
    pub cached_at_ms: u64,
    pub signature: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FootprintCacheData {
    pub format_version: u32,
    #[serde(default)]
    pub entries: HashMap<String, CachedFootprintEntry>,
}

/// Resolves `%LOCALAPPDATA%\CloneBox\cache`.
pub fn get_cache_dir() -> PathBuf {
    crate::vault::get_clonebox_data_dir().join("cache")
}

pub fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn sha256_hex_bytes(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}

pub fn compute_custom_apps_signature(custom_apps: &[CustomAppEntry]) -> String {
    let serialized = serde_json::to_vec(custom_apps).unwrap_or_default();
    sha256_hex_bytes(&serialized)
}

pub fn compute_footprint_signature(
    app_id: &str,
    custom_app: Option<&CustomAppEntry>,
    override_cfg: Option<&AppFootprintOverride>,
    install_location: Option<&str>,
) -> String {
    let payload = serde_json::json!({
        "appId": app_id,
        "customApp": custom_app,
        "overrideCfg": override_cfg,
        "installLocation": install_location.unwrap_or_default(),
    });
    let serialized = serde_json::to_vec(&payload).unwrap_or_default();
    sha256_hex_bytes(&serialized)
}

fn atomic_write_json<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create cache dir '{}': {}", parent.display(), e))?;
        }
    }
    let tmp_path = path.with_extension(format!("json.tmp.{}", std::process::id()));
    let json = serde_json::to_vec(value)
        .map_err(|e| format!("Failed to serialize cache '{}': {}", path.display(), e))?;
    fs::write(&tmp_path, json)
        .map_err(|e| format!("Failed to write cache temp '{}': {}", tmp_path.display(), e))?;
    if path.exists() {
        let _ = fs::remove_file(path);
    }
    fs::rename(&tmp_path, path)
        .map_err(|e| format!("Failed to finalize cache '{}': {}", path.display(), e))?;
    Ok(())
}

pub fn catalog_cache_path(cache_dir: &Path) -> PathBuf {
    cache_dir.join("catalog_cache.json")
}

pub fn footprint_cache_path(cache_dir: &Path) -> PathBuf {
    cache_dir.join("footprint_cache.json")
}

pub fn load_catalog_cache_from_dir(cache_dir: &Path) -> Option<CatalogCacheData> {
    let path = catalog_cache_path(cache_dir);
    let raw = fs::read(&path).ok()?;
    let parsed: CatalogCacheData = serde_json::from_slice(&raw).ok()?;
    if parsed.format_version != CATALOG_CACHE_FORMAT_VERSION {
        return None;
    }
    Some(parsed)
}

pub fn save_catalog_cache_to_dir(cache_dir: &Path, data: &CatalogCacheData) -> Result<(), String> {
    atomic_write_json(&catalog_cache_path(cache_dir), data)
}

pub fn load_footprint_cache_from_dir(cache_dir: &Path) -> FootprintCacheData {
    let path = footprint_cache_path(cache_dir);
    let Ok(raw) = fs::read(&path) else {
        return FootprintCacheData {
            format_version: FOOTPRINT_CACHE_FORMAT_VERSION,
            entries: HashMap::new(),
        };
    };
    let Ok(parsed) = serde_json::from_slice::<FootprintCacheData>(&raw) else {
        return FootprintCacheData {
            format_version: FOOTPRINT_CACHE_FORMAT_VERSION,
            entries: HashMap::new(),
        };
    };
    if parsed.format_version != FOOTPRINT_CACHE_FORMAT_VERSION {
        return FootprintCacheData {
            format_version: FOOTPRINT_CACHE_FORMAT_VERSION,
            entries: HashMap::new(),
        };
    }
    parsed
}

pub fn save_footprint_cache_to_dir(cache_dir: &Path, data: &FootprintCacheData) -> Result<(), String> {
    atomic_write_json(&footprint_cache_path(cache_dir), data)
}

pub fn invalidate_catalog_cache_in_dir(cache_dir: &Path) {
    let path = catalog_cache_path(cache_dir);
    if path.exists() {
        let _ = fs::remove_file(path);
    }
}

pub fn invalidate_footprint_entry_in_dir(cache_dir: &Path, app_id: &str) {
    let path = footprint_cache_path(cache_dir);
    if !path.exists() {
        return;
    }
    let mut cache = load_footprint_cache_from_dir(cache_dir);
    if cache.entries.remove(app_id).is_some() {
        let _ = save_footprint_cache_to_dir(cache_dir, &cache);
    }
}

pub fn invalidate_all_caches_in_dir(cache_dir: &Path) {
    invalidate_catalog_cache_in_dir(cache_dir);
    let fp_path = footprint_cache_path(cache_dir);
    if fp_path.exists() {
        let _ = fs::remove_file(fp_path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{AppCategory, PortabilityAssessment};

    fn make_temp_cache_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "clonebox_cache_test_{}_{}_{}",
            name,
            std::process::id(),
            now_epoch_ms()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn catalog_and_footprint_cache_roundtrip_and_invalidation() {
        let dir = make_temp_cache_dir("roundtrip");
        let app = InstalledApp {
            id: "test-app".to_string(),
            name: "Test App".to_string(),
            version: "1.0".to_string(),
            publisher: "TestCo".to_string(),
            install_location: r"C:\Apps\Test".to_string(),
            display_icon: String::new(),
            icon_base64: None,
            uninstall_string: None,
            estimated_size_bytes: 1024,
            install_date: None,
            category: AppCategory::App,
            registry_key: Some(r"HKLM\SOFTWARE\...\Test".to_string()),
            linked_app_ids: vec![],
            recipe_id: None,
            app_group: "apps".to_string(),
            is_running: false,
            is_custom: false,
            executable_path: None,
            protection: None,
            browser_family: None,
        };
        let cat = CatalogCacheData {
            format_version: CATALOG_CACHE_FORMAT_VERSION,
            apps: vec![app],
            stacks: vec![],
            last_scan_ms: 12,
            scan_timestamp: "2026-12-18T00:00:00Z".to_string(),
            uninstall_snapshots: vec![UninstallHiveSnapshot {
                key_path: r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall".to_string(),
                subkey_count: 10,
                last_write_time_100ns: 123456,
            }],
            custom_apps_signature: "sig".to_string(),
        };
        save_catalog_cache_to_dir(&dir, &cat).expect("save catalog");
        let loaded = load_catalog_cache_from_dir(&dir).expect("load catalog");
        assert_eq!(loaded.apps.len(), 1);
        assert_eq!(loaded.last_scan_ms, 12);

        let fp = AppFootprint {
            app_id: "test-app".to_string(),
            app_name: "Test App".to_string(),
            version: Some("1.0".to_string()),
            icon_base64: None,
            install_location: Some(r"C:\Apps\Test".to_string()),
            runtime_size_bytes: 1024,
            memory_items: vec![],
            cache_paths: vec![],
            registry_keys: vec![],
            shortcuts: vec![],
            env_vars: vec![],
            linked_app_ids: vec![],
            total_size_bytes: 1024,
            relocation_items: vec![],
            portability: Some(PortabilityAssessment::default()),
        };
        let mut fp_cache = load_footprint_cache_from_dir(&dir);
        fp_cache.entries.insert(
            "test-app".to_string(),
            CachedFootprintEntry {
                footprint: fp,
                cached_at_ms: now_epoch_ms(),
                signature: "fpsig".to_string(),
            },
        );
        save_footprint_cache_to_dir(&dir, &fp_cache).expect("save fp cache");
        let loaded_fp = load_footprint_cache_from_dir(&dir);
        assert!(loaded_fp.entries.contains_key("test-app"));

        invalidate_footprint_entry_in_dir(&dir, "test-app");
        let loaded_fp2 = load_footprint_cache_from_dir(&dir);
        assert!(!loaded_fp2.entries.contains_key("test-app"));

        invalidate_all_caches_in_dir(&dir);
        assert!(load_catalog_cache_from_dir(&dir).is_none());

        let _ = fs::remove_dir_all(&dir);
    }
}
