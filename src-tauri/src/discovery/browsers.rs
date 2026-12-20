//! Browser Profile & Account Discovery and Verification Engine.
//!
//! Supports Chromium-family browsers (Chrome, Edge, Brave, Opera / Opera GX, Vivaldi)
//! and Mozilla Firefox (NSS portable profile format).
//!
//! Security boundary:
//! - Strictly read-only inspection of profile metadata (`Local State`, `profiles.ini`,
//!   `signedInUser.json`) and file presence checks.
//! - NEVER decrypts DPAPI keys, NEVER calls `CryptUnprotectData`, and NEVER bypasses
//!   or injects into Chromium v127+ App-Bound Encryption (`v20`).

use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};

/// Supported browser families.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BrowserFamily {
    Chrome,
    Edge,
    Brave,
    Opera,
    Vivaldi,
    Firefox,
}

impl BrowserFamily {
    /// Returns all supported browser families in canonical discovery order.
    pub fn all() -> &'static [BrowserFamily] {
        &[
            BrowserFamily::Chrome,
            BrowserFamily::Edge,
            BrowserFamily::Brave,
            BrowserFamily::Opera,
            BrowserFamily::Vivaldi,
            BrowserFamily::Firefox,
        ]
    }

    /// Human-readable display name for this browser family.
    pub fn display_name(self) -> &'static str {
        match self {
            BrowserFamily::Chrome => "Google Chrome",
            BrowserFamily::Edge => "Microsoft Edge",
            BrowserFamily::Brave => "Brave",
            BrowserFamily::Opera => "Opera",
            BrowserFamily::Vivaldi => "Vivaldi",
            BrowserFamily::Firefox => "Mozilla Firefox",
        }
    }

    /// Returns `true` if the browser uses the Chromium profile layout.
    pub fn is_chromium(self) -> bool {
        !matches!(self, BrowserFamily::Firefox)
    }
}

/// How a browser encrypts and binds saved credentials and session cookies.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BrowserCredentialMode {
    /// 100% portable across PCs (`key4.db` + `logins.json` + `cookies.sqlite`, NOT DPAPI).
    FirefoxPortableNss,
    /// Windows DPAPI v10 (portable for the same Windows user/PC; new PC requires re-login
    /// unless Passwords.csv is exported).
    ChromiumDpapiV10,
    /// Chromium v127+ App-Bound Encryption v20 (`os_crypt.app_bound_encrypted_key` in
    /// `Local State`); strictly NEVER bypassed or injected.
    ChromiumAppBoundV20,
}

/// Discovered profile metadata with cache/memory size breakdown.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserProfileInfo {
    pub browser: BrowserFamily,
    pub browser_name: String,
    pub profile_dir_name: String,
    pub display_name: String,
    pub account_email: Option<String>,
    pub profile_path: String,
    pub user_data_root: String,
    pub memory_size_bytes: u64,
    pub cache_size_bytes: u64,
    pub cache_paths: Vec<String>,
    pub credential_mode: BrowserCredentialMode,
    pub has_bookmarks: bool,
    pub has_history: bool,
    pub has_extensions: bool,
    pub has_logins: bool,
    pub has_cookies: bool,
    pub is_default: bool,
    pub export_passwords_url: String,
    pub import_passwords_url: String,
}

/// Aggregate discovery result for a browser user data root.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserDiscoveryResult {
    pub browser: BrowserFamily,
    pub browser_name: String,
    pub user_data_root: String,
    pub local_state_path: Option<String>,
    pub credential_mode: BrowserCredentialMode,
    pub profiles: Vec<BrowserProfileInfo>,
    pub total_memory_bytes: u64,
    pub total_cache_bytes: u64,
    pub warnings: Vec<String>,
}

/// Metadata for an optional user-exported `Passwords.csv` attached to an archive.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserPasswordsAttachmentMeta {
    pub browser: BrowserFamily,
    pub profile_dir_name: String,
    pub relative_archive_path: String,
    pub source_file_name: String,
    pub encrypted: bool,
}

/// Post-restore verification status for a browser profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BrowserProfileVerificationStatus {
    PortableReady,
    SameMachineReady,
    ReloginRequired,
    MissingProfile,
}

/// Verification report for a single restored browser profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserVerificationResult {
    pub browser: BrowserFamily,
    pub browser_name: String,
    pub profile_dir_name: String,
    pub display_name: String,
    pub account_email: Option<String>,
    pub credential_mode: BrowserCredentialMode,
    pub status: BrowserProfileVerificationStatus,
    pub bookmarks_restored: bool,
    pub extensions_restored: bool,
    pub history_restored: bool,
    pub cookies_present: bool,
    pub logins_present: bool,
    pub local_state_present: bool,
    pub message_ar: String,
    pub message_en: String,
    pub action_url: Option<String>,
}

/// Known single-segment cache directory names for Chromium and Firefox profiles.
const SINGLE_SEGMENT_CACHE_DIRS: &[&str] = &[
    "cache",
    "code cache",
    "gpucache",
    "dawncache",
    "dawngraphitecache",
    "dawnwebgpucache",
    "shadercache",
    "grshadercache",
    "media cache",
    "cachestorage",
    "scriptcache",
    "cache2",
    "startupcache",
    "thumbnails",
    "jumplistcache",
];

/// Chromium cache subpaths relative to a profile directory.
const CHROMIUM_CACHE_SUBPATHS: &[&[&str]] = &[
    &["Cache"],
    &["Code Cache"],
    &["GPUCache"],
    &["DawnCache"],
    &["DawnGraphiteCache"],
    &["DawnWebGPUCache"],
    &["ShaderCache"],
    &["GrShaderCache"],
    &["Media Cache"],
    &["Service Worker", "CacheStorage"],
    &["Service Worker", "ScriptCache"],
];

/// Firefox cache subpaths relative to a profile directory.
const FIREFOX_CACHE_SUBPATHS: &[&[&str]] = &[
    &["cache2"],
    &["startupCache"],
    &["thumbnails"],
    &["jumpListCache"],
];

/// Returns `true` if `name` matches a known browser cache directory name (case-insensitive).
pub fn is_browser_cache_dir_name(name: &str) -> bool {
    let trimmed = name.trim().to_ascii_lowercase();
    SINGLE_SEGMENT_CACHE_DIRS.contains(&trimmed.as_str())
}

/// Returns `(export_passwords_url, import_passwords_url)` for the given browser family.
pub fn password_urls_for_browser(family: BrowserFamily) -> (&'static str, &'static str) {
    match family {
        BrowserFamily::Chrome => (
            "chrome://password-manager/settings",
            "chrome://password-manager/settings",
        ),
        BrowserFamily::Edge => ("edge://settings/passwords", "edge://settings/passwords"),
        BrowserFamily::Brave => ("brave://settings/passwords", "brave://settings/passwords"),
        BrowserFamily::Opera => ("opera://settings/passwords", "opera://settings/passwords"),
        BrowserFamily::Vivaldi => ("vivaldi://settings/passwords", "vivaldi://settings/passwords"),
        BrowserFamily::Firefox => ("about:logins", "about:logins"),
    }
}

/// Detects the browser family from app display name, install location, and/or executable path.
///
/// Explicitly excludes Microsoft Edge WebView2 runtimes and non-browser helper utilities.
pub fn detect_browser_family(
    app_name: &str,
    install_location: Option<&str>,
    exe_path: Option<&str>,
) -> Option<BrowserFamily> {
    let name_lc = app_name.trim().to_ascii_lowercase();
    let loc_lc = install_location
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    let exe_lc = exe_path.unwrap_or_default().trim().to_ascii_lowercase();
    let exe_file = exe_lc
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or_default();

    // Exclude Edge WebView2 runtime and helper components.
    if name_lc.contains("webview2")
        || loc_lc.contains("edgewebview")
        || exe_lc.contains("edgewebview")
        || exe_file == "msedgewebview2.exe"
    {
        return None;
    }

    // Exclude Chrome Remote Desktop / ChromeDriver helpers.
    if name_lc.contains("chrome remote desktop") || name_lc.contains("chromedriver") {
        return None;
    }

    // Match exact executable names first for highest precision.
    match exe_file {
        "msedge.exe" => return Some(BrowserFamily::Edge),
        "chrome.exe" => return Some(BrowserFamily::Chrome),
        "brave.exe" => return Some(BrowserFamily::Brave),
        "opera.exe" => return Some(BrowserFamily::Opera),
        "vivaldi.exe" => return Some(BrowserFamily::Vivaldi),
        "firefox.exe" => return Some(BrowserFamily::Firefox),
        _ => {}
    }

    // Fall back to display name / install location matching.
    if name_lc.contains("microsoft edge")
        || name_lc == "edge"
        || loc_lc.contains("\\microsoft\\edge\\application")
        || loc_lc.contains("/microsoft/edge/application")
    {
        return Some(BrowserFamily::Edge);
    }
    if name_lc.contains("brave")
        || loc_lc.contains("\\bravesoftware\\brave-browser")
        || loc_lc.contains("/bravesoftware/brave-browser")
    {
        return Some(BrowserFamily::Brave);
    }
    if name_lc.contains("vivaldi")
        || loc_lc.contains("\\vivaldi\\application")
        || loc_lc.contains("/vivaldi/application")
    {
        return Some(BrowserFamily::Vivaldi);
    }
    if name_lc.contains("opera gx")
        || name_lc.contains("opera browser")
        || name_lc == "opera"
        || name_lc.starts_with("opera ")
        || loc_lc.contains("\\programs\\opera")
        || loc_lc.contains("/programs/opera")
    {
        return Some(BrowserFamily::Opera);
    }
    if name_lc.contains("mozilla firefox")
        || name_lc == "firefox"
        || name_lc.starts_with("firefox ")
        || loc_lc.contains("\\mozilla firefox")
        || loc_lc.contains("/mozilla firefox")
    {
        return Some(BrowserFamily::Firefox);
    }
    if name_lc.contains("google chrome")
        || name_lc == "chrome"
        || loc_lc.contains("\\google\\chrome\\application")
        || loc_lc.contains("/google/chrome/application")
    {
        return Some(BrowserFamily::Chrome);
    }

    None
}

/// Returns standard Windows user-data roots for the given browser family.
///
/// On non-Windows platforms returns an empty `Vec`.
pub fn get_browser_user_data_roots(family: BrowserFamily) -> Vec<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
        let roaming = std::env::var_os("APPDATA").map(PathBuf::from);
        let mut roots = Vec::new();
        match family {
            BrowserFamily::Chrome => {
                if let Some(l) = local {
                    roots.push(l.join("Google").join("Chrome").join("User Data"));
                }
            }
            BrowserFamily::Edge => {
                if let Some(l) = local {
                    roots.push(l.join("Microsoft").join("Edge").join("User Data"));
                }
            }
            BrowserFamily::Brave => {
                if let Some(l) = local {
                    roots.push(
                        l.join("BraveSoftware")
                            .join("Brave-Browser")
                            .join("User Data"),
                    );
                }
            }
            BrowserFamily::Opera => {
                if let Some(r) = roaming {
                    roots.push(r.join("Opera Software").join("Opera Stable"));
                    roots.push(r.join("Opera Software").join("Opera GX Stable"));
                }
            }
            BrowserFamily::Vivaldi => {
                if let Some(l) = local {
                    roots.push(l.join("Vivaldi").join("User Data"));
                }
            }
            BrowserFamily::Firefox => {
                if let Some(r) = roaming {
                    roots.push(r.join("Mozilla").join("Firefox"));
                }
            }
        }
        roots
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = family;
        Vec::new()
    }
}

/// Classifies a Chromium user data root's credential encryption mode by inspecting
/// `Local State` JSON read-only. NEVER decrypts or bypasses any key.
pub fn classify_chromium_credential_mode(user_data_root: &Path) -> BrowserCredentialMode {
    let local_state = user_data_root.join("Local State");
    let Ok(raw) = std::fs::read_to_string(&local_state) else {
        return BrowserCredentialMode::ChromiumDpapiV10;
    };
    let Ok(json) = serde_json::from_str::<serde_json::Value>(&raw) else {
        return BrowserCredentialMode::ChromiumDpapiV10;
    };
    classify_chromium_credential_mode_from_json(&json)
        .unwrap_or(BrowserCredentialMode::ChromiumDpapiV10)
}

/// Extracts credential mode from parsed `Local State` JSON, returning `None` if neither
/// `app_bound_encrypted_key` nor `encrypted_key` is present as a non-empty string.
fn classify_chromium_credential_mode_from_json(
    json: &serde_json::Value,
) -> Option<BrowserCredentialMode> {
    let os_crypt = json.get("os_crypt")?;
    let has_non_empty = |key: &str| {
        os_crypt
            .get(key)
            .and_then(|v| v.as_str())
            .is_some_and(|s| !s.trim().is_empty())
    };
    if has_non_empty("app_bound_encrypted_key") {
        Some(BrowserCredentialMode::ChromiumAppBoundV20)
    } else if has_non_empty("encrypted_key") {
        Some(BrowserCredentialMode::ChromiumDpapiV10)
    } else {
        None
    }
}

/// Parses a Chromium browser's `user_data_root`, extracting profile metadata from
/// `Local State -> profile.info_cache` (or scanning `Default` / `Profile *` fallback dirs)
/// and separating cache subdirectories from profile memory size.
pub fn parse_chromium_profiles(
    family: BrowserFamily,
    user_data_root: &Path,
) -> BrowserDiscoveryResult {
    let (export_url, import_url) = password_urls_for_browser(family);
    let local_state_file = user_data_root.join("Local State");
    let local_state_exists = local_state_file.is_file();
    let local_state_json: Option<serde_json::Value> = if local_state_exists {
        std::fs::read_to_string(&local_state_file)
            .ok()
            .and_then(|raw| serde_json::from_str(&raw).ok())
    } else {
        None
    };

    let credential_mode = local_state_json
        .as_ref()
        .and_then(classify_chromium_credential_mode_from_json)
        .unwrap_or(BrowserCredentialMode::ChromiumDpapiV10);

    let mut warnings = Vec::new();
    if !local_state_exists {
        warnings.push(format!(
            "Local State not found at {}; scanned profile folders directly.",
            local_state_file.display()
        ));
    }
    match credential_mode {
        BrowserCredentialMode::ChromiumAppBoundV20 => warnings.push(format!(
            "{} uses Chromium App-Bound Encryption (v20). CloneBox never bypasses it; export Passwords.csv from {} before moving to a new PC.",
            family.display_name(),
            export_url
        )),
        BrowserCredentialMode::ChromiumDpapiV10 => warnings.push(format!(
            "{} uses Windows DPAPI (v10). Saved logins and cookies remain usable on the same Windows account and PC; export Passwords.csv from {} for migration to a new PC.",
            family.display_name(),
            export_url
        )),
        BrowserCredentialMode::FirefoxPortableNss => {}
    }

    let last_used_dir = local_state_json
        .as_ref()
        .and_then(|v| v.pointer("/profile/last_used"))
        .and_then(|v| v.as_str())
        .map(str::to_string);

    let info_cache = local_state_json
        .as_ref()
        .and_then(|v| v.pointer("/profile/info_cache"))
        .and_then(|v| v.as_object());

    let mut discovered_dirs: Vec<String> = Vec::new();
    let mut seen_lc: HashSet<String> = HashSet::new();

    if let Some(cache_map) = info_cache {
        for dir_name in cache_map.keys() {
            let candidate = user_data_root.join(dir_name);
            if candidate.is_dir() && seen_lc.insert(dir_name.to_ascii_lowercase()) {
                discovered_dirs.push(dir_name.clone());
            }
        }
    }

    // Fallback scan for Default and Profile * directories missing from Local State.
    if let Ok(entries) = std::fs::read_dir(user_data_root) {
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() || is_reparse_point(&path) {
                continue;
            }
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let name_lc = name.to_ascii_lowercase();
            let is_profile_dir = name_lc == "default" || name_lc.starts_with("profile ");
            if is_profile_dir && seen_lc.insert(name_lc) {
                discovered_dirs.push(name.to_string());
            }
        }
    }

    // Opera / Opera GX older & some current installs keep profile files directly in root.
    if discovered_dirs.is_empty()
        && family == BrowserFamily::Opera
        && looks_like_chromium_profile_dir(user_data_root)
    {
        discovered_dirs.push(".".to_string());
    }

    let user_data_root_str = user_data_root.to_string_lossy().to_string();
    let mut profiles: Vec<BrowserProfileInfo> = Vec::new();

    for dir_name in discovered_dirs {
        let profile_path = if dir_name == "." {
            user_data_root.to_path_buf()
        } else {
            user_data_root.join(&dir_name)
        };
        let meta = info_cache.and_then(|m| m.get(&dir_name));

        let display_name = extract_chromium_display_name(meta, &dir_name, family);
        let account_email = extract_chromium_account_email(meta);

        let is_default = if let Some(ref last) = last_used_dir {
            last.eq_ignore_ascii_case(&dir_name)
        } else {
            dir_name.eq_ignore_ascii_case("default") || dir_name == "."
        };

        let (memory_size_bytes, cache_size_bytes, cache_paths) =
            measure_profile_with_caches(&profile_path, CHROMIUM_CACHE_SUBPATHS);

        let has_bookmarks = profile_path.join("Bookmarks").is_file();
        let has_history = profile_path.join("History").is_file();
        let has_extensions = dir_has_entries(&profile_path.join("Extensions"));
        let has_logins = profile_path.join("Login Data").is_file()
            || profile_path.join("Login Data For Account").is_file();
        let has_cookies = profile_path.join("Network").join("Cookies").is_file()
            || profile_path.join("Cookies").is_file();

        profiles.push(BrowserProfileInfo {
            browser: family,
            browser_name: family.display_name().to_string(),
            profile_dir_name: dir_name,
            display_name,
            account_email,
            profile_path: profile_path.to_string_lossy().to_string(),
            user_data_root: user_data_root_str.clone(),
            memory_size_bytes,
            cache_size_bytes,
            cache_paths,
            credential_mode,
            has_bookmarks,
            has_history,
            has_extensions,
            has_logins,
            has_cookies,
            is_default,
            export_passwords_url: export_url.to_string(),
            import_passwords_url: import_url.to_string(),
        });
    }

    // Ensure at least one profile is marked default when profiles exist.
    if !profiles.is_empty() && !profiles.iter().any(|p| p.is_default) {
        profiles[0].is_default = true;
    }

    profiles.sort_by(|a, b| {
        b.is_default
            .cmp(&a.is_default)
            .then_with(|| {
                a.display_name
                    .to_ascii_lowercase()
                    .cmp(&b.display_name.to_ascii_lowercase())
            })
            .then_with(|| {
                a.profile_dir_name
                    .to_ascii_lowercase()
                    .cmp(&b.profile_dir_name.to_ascii_lowercase())
            })
    });

    let total_memory_bytes = profiles
        .iter()
        .fold(0u64, |acc, p| acc.saturating_add(p.memory_size_bytes));
    let total_cache_bytes = profiles
        .iter()
        .fold(0u64, |acc, p| acc.saturating_add(p.cache_size_bytes));

    BrowserDiscoveryResult {
        browser: family,
        browser_name: family.display_name().to_string(),
        user_data_root: user_data_root_str,
        local_state_path: local_state_exists
            .then(|| local_state_file.to_string_lossy().to_string()),
        credential_mode,
        profiles,
        total_memory_bytes,
        total_cache_bytes,
        warnings,
    }
}

/// Parses Mozilla Firefox's `profiles.ini` under `user_data_root`, handles `IsRelative=1/0`,
/// reads optional `signedInUser.json` account email, separates cache directories (including
/// LocalAppData caches when scanning the live Windows Firefox root), and classifies the
/// browser as `BrowserCredentialMode::FirefoxPortableNss`.
pub fn parse_firefox_profiles(user_data_root: &Path) -> BrowserDiscoveryResult {
    let family = BrowserFamily::Firefox;
    let (export_url, import_url) = password_urls_for_browser(family);
    let profiles_ini = user_data_root.join("profiles.ini");
    let ini_exists = profiles_ini.is_file();
    let mut warnings = Vec::new();
    let mut raw_profiles: Vec<FirefoxIniProfile> = Vec::new();
    let mut install_defaults: HashSet<String> = HashSet::new();

    if ini_exists {
        match std::fs::read_to_string(&profiles_ini) {
            Ok(content) => {
                let (parsed, defaults) = parse_firefox_profiles_ini(&content);
                raw_profiles = parsed;
                install_defaults = defaults;
            }
            Err(e) => {
                warnings.push(format!("Failed to read {}: {}", profiles_ini.display(), e));
            }
        }
    } else {
        warnings.push(format!(
            "profiles.ini not found at {}; scanned Profiles directory directly.",
            profiles_ini.display()
        ));
    }

    // Fallback: scan <user_data_root>/Profiles/* when profiles.ini yields nothing.
    if raw_profiles.is_empty() {
        let profiles_subdir = user_data_root.join("Profiles");
        if let Ok(entries) = std::fs::read_dir(&profiles_subdir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_dir() && !is_reparse_point(&p) {
                    if let Some(dir_name) = p.file_name().and_then(|n| n.to_str()) {
                        let rel_path = format!("Profiles/{}", dir_name);
                        raw_profiles.push(FirefoxIniProfile {
                            name: dir_name.to_string(),
                            path: rel_path,
                            is_relative: true,
                            is_default: false,
                        });
                    }
                }
            }
        }
    }

    let local_firefox_root = matching_windows_local_firefox_root(user_data_root);
    let user_data_root_str = user_data_root.to_string_lossy().to_string();
    let mut profiles = Vec::new();

    for raw in raw_profiles {
        let normalized_rel = raw.path.replace('\\', "/");
        let profile_path = if raw.is_relative {
            let mut pb = user_data_root.to_path_buf();
            for part in normalized_rel.split('/') {
                if !part.is_empty() {
                    pb.push(part);
                }
            }
            pb
        } else {
            PathBuf::from(&raw.path)
        };

        if !profile_path.is_dir() {
            warnings.push(format!(
                "Firefox profile '{}' points to missing directory {}.",
                raw.name,
                profile_path.display()
            ));
            continue;
        }

        let profile_dir_name = profile_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(&raw.name)
            .to_string();

        let is_default = raw.is_default
            || install_defaults.contains(&raw.path.replace('\\', "/").to_ascii_lowercase());

        let account_email = read_firefox_signed_in_email(&profile_path);

        let (memory_size_bytes, mut cache_size_bytes, mut cache_paths) =
            measure_profile_with_caches(&profile_path, FIREFOX_CACHE_SUBPATHS);

        // If scanning the live Windows Roaming Firefox root, also account for cache2 /
        // startupCache / thumbnails / jumpListCache under %LOCALAPPDATA%\Mozilla\Firefox\Profiles\<dir>.
        if let Some(ref local_root) = local_firefox_root {
            let local_profile = local_root.join("Profiles").join(&profile_dir_name);
            if local_profile.is_dir() {
                let mut seen_cache_lc: HashSet<String> = cache_paths
                    .iter()
                    .map(|p| p.to_ascii_lowercase())
                    .collect();
                for sub in FIREFOX_CACHE_SUBPATHS {
                    let mut cp = local_profile.clone();
                    for seg in *sub {
                        cp.push(seg);
                    }
                    if cp.is_dir() && !is_reparse_point(&cp) {
                        let cp_str = cp.to_string_lossy().to_string();
                        if seen_cache_lc.insert(cp_str.to_ascii_lowercase()) {
                            cache_size_bytes = cache_size_bytes.saturating_add(dir_size_safe(&cp));
                            cache_paths.push(cp_str);
                        }
                    }
                }
            }
        }

        let has_places = profile_path.join("places.sqlite").is_file();
        let has_extensions = profile_path.join("extensions.json").is_file()
            || dir_has_entries(&profile_path.join("extensions"));
        let has_logins = profile_path.join("logins.json").is_file();
        let has_cookies = profile_path.join("cookies.sqlite").is_file();

        profiles.push(BrowserProfileInfo {
            browser: family,
            browser_name: family.display_name().to_string(),
            profile_dir_name,
            display_name: if raw.name.trim().is_empty() {
                "Firefox Profile".to_string()
            } else {
                raw.name
            },
            account_email,
            profile_path: profile_path.to_string_lossy().to_string(),
            user_data_root: user_data_root_str.clone(),
            memory_size_bytes,
            cache_size_bytes,
            cache_paths,
            credential_mode: BrowserCredentialMode::FirefoxPortableNss,
            has_bookmarks: has_places,
            has_history: has_places,
            has_extensions,
            has_logins,
            has_cookies,
            is_default,
            export_passwords_url: export_url.to_string(),
            import_passwords_url: import_url.to_string(),
        });
    }

    if !profiles.is_empty() && !profiles.iter().any(|p| p.is_default) {
        profiles[0].is_default = true;
    }

    profiles.sort_by(|a, b| {
        b.is_default
            .cmp(&a.is_default)
            .then_with(|| {
                a.display_name
                    .to_ascii_lowercase()
                    .cmp(&b.display_name.to_ascii_lowercase())
            })
            .then_with(|| {
                a.profile_dir_name
                    .to_ascii_lowercase()
                    .cmp(&b.profile_dir_name.to_ascii_lowercase())
            })
    });

    let total_memory_bytes = profiles
        .iter()
        .fold(0u64, |acc, p| acc.saturating_add(p.memory_size_bytes));
    let total_cache_bytes = profiles
        .iter()
        .fold(0u64, |acc, p| acc.saturating_add(p.cache_size_bytes));

    BrowserDiscoveryResult {
        browser: family,
        browser_name: family.display_name().to_string(),
        user_data_root: user_data_root_str,
        local_state_path: ini_exists.then(|| profiles_ini.to_string_lossy().to_string()),
        credential_mode: BrowserCredentialMode::FirefoxPortableNss,
        profiles,
        total_memory_bytes,
        total_cache_bytes,
        warnings,
    }
}

/// Discovers installed profiles for a single browser family across its standard Windows roots.
///
/// For families with multiple roots (such as Opera and Opera GX), merges discovered profiles
/// into a single `BrowserDiscoveryResult` and escalates `credential_mode` conservatively if
/// any root uses `ChromiumAppBoundV20`.
pub fn discover_browser_profiles(family: BrowserFamily) -> Option<BrowserDiscoveryResult> {
    let roots = get_browser_user_data_roots(family);
    let mut merged: Option<BrowserDiscoveryResult> = None;

    for root in roots {
        if !root.is_dir() {
            continue;
        }
        let result = match family {
            BrowserFamily::Firefox => parse_firefox_profiles(&root),
            _ => parse_chromium_profiles(family, &root),
        };
        if result.profiles.is_empty() {
            continue;
        }
        match &mut merged {
            None => merged = Some(result),
            Some(existing) => {
                if result.credential_mode == BrowserCredentialMode::ChromiumAppBoundV20 {
                    existing.credential_mode = BrowserCredentialMode::ChromiumAppBoundV20;
                }
                existing.total_memory_bytes = existing
                    .total_memory_bytes
                    .saturating_add(result.total_memory_bytes);
                existing.total_cache_bytes = existing
                    .total_cache_bytes
                    .saturating_add(result.total_cache_bytes);
                existing.profiles.extend(result.profiles);
                for w in result.warnings {
                    if !existing.warnings.contains(&w) {
                        existing.warnings.push(w);
                    }
                }
            }
        }
    }

    merged
}

/// Discovers profiles for all supported browser families present on this machine.
pub fn discover_all_browsers() -> Vec<BrowserDiscoveryResult> {
    BrowserFamily::all()
        .iter()
        .filter_map(|&family| discover_browser_profiles(family))
        .collect()
}

/// Returns a non-secret machine+user fingerprint on Windows by combining
/// `HKLM\SOFTWARE\Microsoft\Cryptography\MachineGuid` and `%USERNAME%`.
///
/// Used strictly to detect whether a restore is running on the same Windows account and PC
/// without touching DPAPI secrets or triggering antivirus alerts.
pub fn current_windows_machine_fingerprint() -> Option<String> {
    #[cfg(target_os = "windows")]
    {
        use winreg::enums::HKEY_LOCAL_MACHINE;
        use winreg::RegKey;

        let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
        let crypto = hklm.open_subkey("SOFTWARE\\Microsoft\\Cryptography").ok()?;
        let guid: String = crypto.get_value("MachineGuid").ok()?;
        let guid_norm = guid.trim().to_ascii_lowercase();
        if guid_norm.is_empty() {
            return None;
        }
        let user_norm = std::env::var("USERNAME")
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        if user_norm.is_empty() {
            return None;
        }
        Some(format!("{}:{}", guid_norm, user_norm))
    }

    #[cfg(not(target_os = "windows"))]
    {
        None
    }
}

/// Returns `true` when `source_fingerprint` matches the current Windows machine+user fingerprint.
pub fn is_same_machine_and_user(source_fingerprint: Option<&str>) -> bool {
    let Some(expected) = source_fingerprint.map(str::trim).filter(|s| !s.is_empty()) else {
        return false;
    };
    current_windows_machine_fingerprint()
        .is_some_and(|current| current.eq_ignore_ascii_case(expected))
}

/// Verifies restored browser profiles under `restored_roots` without ever decrypting DPAPI
/// keys or bypassing Chromium App-Bound Encryption.
///
/// - For Firefox (`FirefoxPortableNss`): verifies `key4.db` exists along with `logins.json`
///   or `cookies.sqlite` -> `PortableReady` ("الحسابات والجلسات جاهزة 100%").
/// - For Chromium (`ChromiumDpapiV10` / `ChromiumAppBoundV20`): checks profile data files and
///   whether `Local State` contains an `os_crypt` key. Returns `SameMachineReady` when
///   `same_machine_and_user` is `true` and the key is present; otherwise `ReloginRequired`
///   with the browser's password import URL.
pub fn verify_restored_browser_profiles(
    expected: &[BrowserProfileInfo],
    restored_roots: &[PathBuf],
    same_machine_and_user: bool,
) -> Vec<BrowserVerificationResult> {
    expected
        .iter()
        .map(|exp| verify_single_profile(exp, restored_roots, same_machine_and_user))
        .collect()
}

fn verify_single_profile(
    exp: &BrowserProfileInfo,
    restored_roots: &[PathBuf],
    same_machine_and_user: bool,
) -> BrowserVerificationResult {
    let (_export_url, import_url) = password_urls_for_browser(exp.browser);
    let located = find_restored_profile_dir(exp, restored_roots);

    let Some((profile_dir, root_dir)) = located else {
        return BrowserVerificationResult {
            browser: exp.browser,
            browser_name: exp.browser_name.clone(),
            profile_dir_name: exp.profile_dir_name.clone(),
            display_name: exp.display_name.clone(),
            account_email: exp.account_email.clone(),
            credential_mode: exp.credential_mode,
            status: BrowserProfileVerificationStatus::MissingProfile,
            bookmarks_restored: false,
            extensions_restored: false,
            history_restored: false,
            cookies_present: false,
            logins_present: false,
            local_state_present: false,
            message_ar: format!(
                "لم يتم العثور على مجلد الملف الشخصي ({}) بعد الاستعادة.",
                exp.display_name
            ),
            message_en: format!(
                "Restored profile directory for '{}' ({}) was not found.",
                exp.display_name, exp.profile_dir_name
            ),
            action_url: None,
        };
    };

    if exp.browser == BrowserFamily::Firefox {
        let places = profile_dir.join("places.sqlite").is_file();
        let extensions = profile_dir.join("extensions.json").is_file()
            || dir_has_entries(&profile_dir.join("extensions"));
        let cookies = profile_dir.join("cookies.sqlite").is_file();
        let logins = profile_dir.join("logins.json").is_file();
        let key4 = profile_dir.join("key4.db").is_file();

        let (status, message_ar, message_en, action_url) = if key4 && (logins || cookies) {
            (
                BrowserProfileVerificationStatus::PortableReady,
                "الحسابات والجلسات جاهزة 100%".to_string(),
                "Accounts and sessions are 100% portable and ready.".to_string(),
                None,
            )
        } else if !key4 && (logins || cookies) {
            (
                BrowserProfileVerificationStatus::ReloginRequired,
                "ملف المفاتيح key4.db مفقود؛ يرجى إعادة تسجيل الدخول أو استيراد كلمات المرور.".to_string(),
                "Firefox key4.db is missing; please sign in again or import your saved passwords."
                    .to_string(),
                Some(import_url.to_string()),
            )
        } else {
            (
                BrowserProfileVerificationStatus::ReloginRequired,
                "تمت استعادة ملف المتصفح لكن لم يتم العثور على بيانات الدخول أو الجلسات.".to_string(),
                "Profile restored, but no logins.json or cookies.sqlite was found.".to_string(),
                Some(import_url.to_string()),
            )
        };

        return BrowserVerificationResult {
            browser: exp.browser,
            browser_name: exp.browser_name.clone(),
            profile_dir_name: exp.profile_dir_name.clone(),
            display_name: exp.display_name.clone(),
            account_email: exp.account_email.clone(),
            credential_mode: BrowserCredentialMode::FirefoxPortableNss,
            status,
            bookmarks_restored: places,
            extensions_restored: extensions,
            history_restored: places,
            cookies_present: cookies,
            logins_present: logins,
            local_state_present: key4,
            message_ar,
            message_en,
            action_url,
        };
    }

    // Chromium verification.
    let bookmarks = profile_dir.join("Bookmarks").is_file();
    let history = profile_dir.join("History").is_file();
    let extensions = dir_has_entries(&profile_dir.join("Extensions"));
    let cookies =
        profile_dir.join("Network").join("Cookies").is_file() || profile_dir.join("Cookies").is_file();
    let logins = profile_dir.join("Login Data").is_file()
        || profile_dir.join("Login Data For Account").is_file();

    let local_state_path = find_chromium_local_state(&profile_dir, &root_dir);
    let local_state_json = local_state_path.as_ref().and_then(|p| {
        std::fs::read_to_string(p)
            .ok()
            .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok())
    });
    let detected_mode = local_state_json
        .as_ref()
        .and_then(classify_chromium_credential_mode_from_json);
    let local_state_present = local_state_path.is_some();
    let has_os_crypt_key = detected_mode.is_some();
    let effective_mode = if exp.credential_mode == BrowserCredentialMode::ChromiumAppBoundV20 {
        BrowserCredentialMode::ChromiumAppBoundV20
    } else {
        detected_mode.unwrap_or(exp.credential_mode)
    };

    let (status, message_ar, message_en, action_url) = if same_machine_and_user && has_os_crypt_key {
        (
            BrowserProfileVerificationStatus::SameMachineReady,
            "نفس الجهاز والمستخدم: البيانات والمفاتيح المحلية جاهزة.".to_string(),
            "Same Windows user and PC: profile data and local encryption keys are ready."
                .to_string(),
            None,
        )
    } else if !same_machine_and_user {
        let (ar, en) = match effective_mode {
            BrowserCredentialMode::ChromiumAppBoundV20 => (
                "تمت استعادة الإشارات والسجل والإضافات. بسبب حماية App-Bound Encryption v20 في Chromium، يرجى إعادة تسجيل الدخول أو استيراد ملف كلمات المرور CSV.".to_string(),
                "Bookmarks, history, and extensions are restored. Due to Chromium App-Bound Encryption (v20), please sign in again or import your exported Passwords.csv.".to_string(),
            ),
            _ => (
                "تمت استعادة الإشارات والسجل والإضافات. بيانات الدخول المشفرة بـ DPAPI v10 مرتبطة بالجهاز الأصلي؛ يرجى إعادة تسجيل الدخول أو استيراد ملف كلمات المرور CSV.".to_string(),
                "Bookmarks, history, and extensions are restored. DPAPI v10 credentials are bound to the original Windows account/PC; please sign in again or import your exported Passwords.csv.".to_string(),
            ),
        };
        (
            BrowserProfileVerificationStatus::ReloginRequired,
            ar,
            en,
            Some(import_url.to_string()),
        )
    } else {
        (
            BrowserProfileVerificationStatus::ReloginRequired,
            "ملف Local State أو مفتاح التشفير مفقود؛ يرجى إعادة تسجيل الدخول أو استيراد كلمات المرور.".to_string(),
            "Local State or its os_crypt key is missing; please sign in again or import your exported Passwords.csv.".to_string(),
            Some(import_url.to_string()),
        )
    };

    BrowserVerificationResult {
        browser: exp.browser,
        browser_name: exp.browser_name.clone(),
        profile_dir_name: exp.profile_dir_name.clone(),
        display_name: exp.display_name.clone(),
        account_email: exp.account_email.clone(),
        credential_mode: effective_mode,
        status,
        bookmarks_restored: bookmarks,
        extensions_restored: extensions,
        history_restored: history,
        cookies_present: cookies,
        logins_present: logins,
        local_state_present,
        message_ar,
        message_en,
        action_url,
    }
}

fn find_restored_profile_dir(
    exp: &BrowserProfileInfo,
    restored_roots: &[PathBuf],
) -> Option<(PathBuf, PathBuf)> {
    for root in restored_roots {
        if !root.is_dir() {
            continue;
        }
        if exp.profile_dir_name == "." || exp.profile_dir_name.is_empty() {
            return Some((root.clone(), root.clone()));
        }

        let direct = root.join(&exp.profile_dir_name);
        if direct.is_dir() {
            return Some((direct, root.clone()));
        }

        if exp.browser == BrowserFamily::Firefox {
            let nested = root.join("Profiles").join(&exp.profile_dir_name);
            if nested.is_dir() {
                return Some((nested, root.clone()));
            }
        }

        if root
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.eq_ignore_ascii_case(&exp.profile_dir_name))
        {
            let parent = root.parent().map(Path::to_path_buf).unwrap_or_else(|| root.clone());
            return Some((root.clone(), parent));
        }
    }
    None
}

fn find_chromium_local_state(profile_dir: &Path, root_dir: &Path) -> Option<PathBuf> {
    let at_root = root_dir.join("Local State");
    if at_root.is_file() {
        return Some(at_root);
    }
    let at_profile = profile_dir.join("Local State");
    if at_profile.is_file() {
        return Some(at_profile);
    }
    let at_parent = profile_dir.parent().map(|p| p.join("Local State"));
    if let Some(p) = at_parent {
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

fn extract_chromium_display_name(
    meta: Option<&serde_json::Value>,
    dir_name: &str,
    family: BrowserFamily,
) -> String {
    if let Some(obj) = meta {
        for key in ["shortcut_name", "name"] {
            if let Some(val) = obj.get(key).and_then(|v| v.as_str()) {
                let trimmed = val.trim();
                if !trimmed.is_empty() {
                    return trimmed.to_string();
                }
            }
        }
    }
    if dir_name == "." {
        family.display_name().to_string()
    } else {
        dir_name.to_string()
    }
}

fn extract_chromium_account_email(meta: Option<&serde_json::Value>) -> Option<String> {
    let obj = meta?;
    for key in ["user_name", "email", "gaia_name"] {
        if let Some(val) = obj.get(key).and_then(|v| v.as_str()) {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    None
}

fn looks_like_chromium_profile_dir(path: &Path) -> bool {
    ["Bookmarks", "History", "Login Data", "Preferences", "Cookies"]
        .iter()
        .any(|f| path.join(f).is_file())
        || path.join("Network").join("Cookies").is_file()
}

struct FirefoxIniProfile {
    name: String,
    path: String,
    is_relative: bool,
    is_default: bool,
}

fn parse_firefox_profiles_ini(content: &str) -> (Vec<FirefoxIniProfile>, HashSet<String>) {
    let mut profiles: Vec<FirefoxIniProfile> = Vec::new();
    let mut install_defaults: HashSet<String> = HashSet::new();
    let mut section_map: HashMap<String, String> = HashMap::new();
    let mut current_section = String::new();

    let flush_section = |sec: &str,
                         kv: &HashMap<String, String>,
                         profiles: &mut Vec<FirefoxIniProfile>,
                         install_defaults: &mut HashSet<String>| {
        let sec_lc = sec.to_ascii_lowercase();
        if sec_lc.starts_with("profile") {
            if let Some(path) = kv.get("path").map(|s| s.trim()).filter(|s| !s.is_empty()) {
                let name = kv
                    .get("name")
                    .map(|s| s.trim().to_string())
                    .unwrap_or_default();
                let is_relative = kv
                    .get("isrelative")
                    .map(|s| s.trim() != "0")
                    .unwrap_or(true);
                let is_default = kv
                    .get("default")
                    .map(|s| s.trim() == "1")
                    .unwrap_or(false);
                profiles.push(FirefoxIniProfile {
                    name,
                    path: path.to_string(),
                    is_relative,
                    is_default,
                });
            }
        } else if sec_lc.starts_with("install") {
            if let Some(def) = kv.get("default").map(|s| s.trim()).filter(|s| !s.is_empty()) {
                install_defaults.insert(def.replace('\\', "/").to_ascii_lowercase());
            }
        }
    };

    for raw_line in content.lines() {
        let line = raw_line.trim().trim_start_matches('\u{feff}');
        if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            flush_section(
                &current_section,
                &section_map,
                &mut profiles,
                &mut install_defaults,
            );
            current_section = line[1..line.len() - 1].trim().to_string();
            section_map.clear();
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            section_map.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }
    flush_section(
        &current_section,
        &section_map,
        &mut profiles,
        &mut install_defaults,
    );

    (profiles, install_defaults)
}

fn read_firefox_signed_in_email(profile_dir: &Path) -> Option<String> {
    let signed_in = profile_dir.join("signedInUser.json");
    let raw = std::fs::read_to_string(&signed_in).ok()?;
    let json = serde_json::from_str::<serde_json::Value>(&raw).ok()?;
    let email = json.pointer("/accountData/email").and_then(|v| v.as_str())?;
    let trimmed = email.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

/// Returns `%LOCALAPPDATA%\Mozilla\Firefox` ONLY when `user_data_root` matches the live
/// Windows `%APPDATA%\Mozilla\Firefox` directory, preventing host filesystem bleed during tests.
fn matching_windows_local_firefox_root(user_data_root: &Path) -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        let roaming = PathBuf::from(std::env::var_os("APPDATA")?);
        let expected_roaming = roaming.join("Mozilla").join("Firefox");
        let norm = |p: &Path| {
            p.to_string_lossy()
                .replace('/', "\\")
                .trim_end_matches('\\')
                .to_ascii_lowercase()
        };
        if norm(user_data_root) == norm(&expected_roaming) {
            let local = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
            let local_ff = local.join("Mozilla").join("Firefox");
            if local_ff.is_dir() {
                return Some(local_ff);
            }
        }
        None
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = user_data_root;
        None
    }
}

fn measure_profile_with_caches(profile_dir: &Path, cache_subpaths: &[&[&str]]) -> (u64, u64, Vec<String>) {
    let mut cache_paths = Vec::new();
    let mut seen_cache_lc = HashSet::new();
    for sub in cache_subpaths {
        let mut candidate = profile_dir.to_path_buf();
        for seg in *sub {
            candidate.push(seg);
        }
        if candidate.is_dir() && !is_reparse_point(&candidate) {
            let s = candidate.to_string_lossy().to_string();
            if seen_cache_lc.insert(s.to_ascii_lowercase()) {
                cache_paths.push(s);
            }
        }
    }

    let mut memory_bytes: u64 = 0;
    let mut cache_bytes: u64 = 0;

    let walker = walkdir::WalkDir::new(profile_dir)
        .follow_links(false)
        .into_iter()
        .filter_entry(|entry| {
            if entry.depth() == 0 {
                return true;
            }
            !entry.path_is_symlink() && !is_reparse_point(entry.path())
        });

    for entry in walker.flatten() {
        if entry.depth() == 0 || !entry.file_type().is_file() || entry.path_is_symlink() {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let len = meta.len();
        let is_cache = entry
            .path()
            .strip_prefix(profile_dir)
            .ok()
            .is_some_and(|rel| rel_path_matches_any_cache_subpath(rel, cache_subpaths));

        if is_cache {
            cache_bytes = cache_bytes.saturating_add(len);
        } else {
            memory_bytes = memory_bytes.saturating_add(len);
        }
    }

    cache_paths.sort_by_key(|p| p.to_ascii_lowercase());
    (memory_bytes, cache_bytes, cache_paths)
}

fn rel_path_matches_any_cache_subpath(rel: &Path, cache_subpaths: &[&[&str]]) -> bool {
    let parts: Vec<String> = rel
        .components()
        .filter_map(|c| match c {
            Component::Normal(os) => os.to_str().map(|s| s.to_ascii_lowercase()),
            _ => None,
        })
        .collect();
    for sub in cache_subpaths {
        if parts.len() >= sub.len()
            && sub
                .iter()
                .zip(parts.iter())
                .all(|(expected, actual)| actual.eq_ignore_ascii_case(expected))
        {
            return true;
        }
    }
    false
}

fn dir_has_entries(path: &Path) -> bool {
    std::fs::read_dir(path)
        .ok()
        .and_then(|mut it| it.next())
        .is_some()
}

fn dir_size_safe(path: &Path) -> u64 {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return 0;
    };
    if is_reparse_point(path) {
        return 0;
    }
    if meta.is_file() {
        return meta.len();
    }
    if !meta.is_dir() {
        return 0;
    }
    let mut total: u64 = 0;
    let walker = walkdir::WalkDir::new(path)
        .follow_links(false)
        .into_iter()
        .filter_entry(|entry| {
            if entry.depth() == 0 {
                return true;
            }
            !entry.path_is_symlink() && !is_reparse_point(entry.path())
        });
    for entry in walker.flatten() {
        if entry.depth() == 0 || !entry.file_type().is_file() || entry.path_is_symlink() {
            continue;
        }
        if let Ok(m) = entry.metadata() {
            total = total.saturating_add(m.len());
        }
    }
    total
}

#[cfg(target_os = "windows")]
fn is_reparse_point(path: &Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
    std::fs::symlink_metadata(path)
        .map(|m| {
            (m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0 || m.file_type().is_symlink()
        })
        .unwrap_or(false)
}

#[cfg(not(target_os = "windows"))]
fn is_reparse_point(path: &Path) -> bool {
    std::fs::symlink_metadata(path)
        .map(|m| m.file_type().is_symlink())
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEST_COUNTER: AtomicU64 = AtomicU64::new(0);

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(prefix: &str) -> Self {
            let id = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!(
                "clonebox_browsers_test_{}_{}_{}",
                prefix,
                std::process::id(),
                id
            ));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).expect("create temp dir");
            Self(dir)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn write_bytes(path: &Path, content: &[u8]) {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("create parent dirs");
        }
        std::fs::write(path, content).expect("write test file");
    }

    #[test]
    fn detect_browser_family_identifies_browsers_and_excludes_webview2() {
        assert_eq!(
            detect_browser_family("Google Chrome", None, Some(r"C:\Program Files\Google\Chrome\Application\chrome.exe")),
            Some(BrowserFamily::Chrome)
        );
        assert_eq!(
            detect_browser_family("Microsoft Edge", None, Some(r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe")),
            Some(BrowserFamily::Edge)
        );
        assert_eq!(
            detect_browser_family("Microsoft Edge WebView2 Runtime", Some(r"C:\Program Files (x86)\Microsoft\EdgeWebView\Application"), None),
            None
        );
        assert_eq!(
            detect_browser_family("Brave", None, None),
            Some(BrowserFamily::Brave)
        );
        assert_eq!(
            detect_browser_family("Opera GX Stable", None, None),
            Some(BrowserFamily::Opera)
        );
        assert_eq!(
            detect_browser_family("Vivaldi", None, None),
            Some(BrowserFamily::Vivaldi)
        );
        assert_eq!(
            detect_browser_family("Mozilla Firefox (x64 en-US)", None, Some(r"C:\Program Files\Mozilla Firefox\firefox.exe")),
            Some(BrowserFamily::Firefox)
        );
        assert_eq!(
            detect_browser_family("Chrome Remote Desktop Host", None, None),
            None
        );
    }

    #[test]
    fn cache_dir_name_matching_is_case_insensitive() {
        for name in [
            "Cache",
            "code cache",
            "GPUCache",
            "DawnCache",
            "DawnGraphiteCache",
            "DawnWebGPUCache",
            "ShaderCache",
            "Media Cache",
            "CacheStorage",
            "ScriptCache",
            "cache2",
            "startupCache",
            "thumbnails",
            "jumpListCache",
        ] {
            assert!(is_browser_cache_dir_name(name), "expected cache dir: {}", name);
        }
        assert!(!is_browser_cache_dir_name("Bookmarks"));
        assert!(!is_browser_cache_dir_name("Extensions"));
        assert!(!is_browser_cache_dir_name("Database"));
    }

    #[test]
    fn chromium_dpapi_v10_profile_parsing_and_cache_separation() {
        let tmp = TempDir::new("chromium_v10");
        let root = tmp.path();

        let local_state = serde_json::json!({
            "os_crypt": {
                "encrypted_key": "RFBBUEkBAQAAfakev10key"
            },
            "profile": {
                "last_used": "Default",
                "info_cache": {
                    "Default": {
                        "name": "Personal",
                        "user_name": "alice@example.com"
                    },
                    "Profile 1": {
                        "name": "Work Profile",
                        "shortcut_name": "Work",
                        "user_name": "alice@corp.example"
                    }
                }
            }
        });
        write_bytes(&root.join("Local State"), local_state.to_string().as_bytes());

        // Memory files (total = 10 + 20 + 30 + 40 + 50 + 15 = 165)
        let def = root.join("Default");
        write_bytes(&def.join("Bookmarks"), &[1u8; 10]);
        write_bytes(&def.join("History"), &[2u8; 20]);
        write_bytes(&def.join("Login Data"), &[3u8; 30]);
        write_bytes(&def.join("Network").join("Cookies"), &[4u8; 40]);
        write_bytes(&def.join("Extensions").join("ext1").join("manifest.json"), &[5u8; 50]);
        write_bytes(&def.join("Service Worker").join("Database").join("0001.ldb"), &[6u8; 15]);

        // Cache files (total = 100 + 200 + 300 + 400 + 500 + 600 = 2100)
        write_bytes(&def.join("Cache").join("data_0"), &[7u8; 100]);
        write_bytes(&def.join("Code Cache").join("js_1"), &[7u8; 200]);
        write_bytes(&def.join("GPUCache").join("index"), &[7u8; 300]);
        write_bytes(&def.join("DawnGraphiteCache").join("data"), &[7u8; 400]);
        write_bytes(&def.join("Service Worker").join("CacheStorage").join("blob"), &[7u8; 500]);
        write_bytes(&def.join("Service Worker").join("ScriptCache").join("script"), &[7u8; 600]);

        let p1 = root.join("Profile 1");
        write_bytes(&p1.join("Bookmarks"), &[1u8; 25]);

        assert_eq!(
            classify_chromium_credential_mode(root),
            BrowserCredentialMode::ChromiumDpapiV10
        );

        let res = parse_chromium_profiles(BrowserFamily::Chrome, root);
        assert_eq!(res.credential_mode, BrowserCredentialMode::ChromiumDpapiV10);
        assert_eq!(res.profiles.len(), 2);
        assert!(res.local_state_path.is_some());

        let default_profile = &res.profiles[0];
        assert_eq!(default_profile.profile_dir_name, "Default");
        assert!(default_profile.is_default);
        assert_eq!(default_profile.display_name, "Personal");
        assert_eq!(default_profile.account_email.as_deref(), Some("alice@example.com"));
        assert_eq!(default_profile.memory_size_bytes, 165);
        assert_eq!(default_profile.cache_size_bytes, 2100);
        assert_eq!(default_profile.cache_paths.len(), 6);
        assert!(default_profile.has_bookmarks);
        assert!(default_profile.has_history);
        assert!(default_profile.has_extensions);
        assert!(default_profile.has_logins);
        assert!(default_profile.has_cookies);
        assert_eq!(
            default_profile.export_passwords_url,
            "chrome://password-manager/settings"
        );

        let work_profile = &res.profiles[1];
        assert_eq!(work_profile.display_name, "Work");
        assert_eq!(work_profile.account_email.as_deref(), Some("alice@corp.example"));
        assert_eq!(work_profile.memory_size_bytes, 25);
        assert_eq!(work_profile.cache_size_bytes, 0);
        assert_eq!(res.total_memory_bytes, 190);
        assert_eq!(res.total_cache_bytes, 2100);
    }

    #[test]
    fn chromium_app_bound_v20_classification_and_fallback_scan() {
        let tmp = TempDir::new("chromium_v20");
        let root = tmp.path();

        let local_state = serde_json::json!({
            "os_crypt": {
                "encrypted_key": "RFBBUEkBAQAAold",
                "app_bound_encrypted_key": "APPBfakev20key"
            }
        });
        write_bytes(&root.join("Local State"), local_state.to_string().as_bytes());
        write_bytes(&root.join("Default").join("Bookmarks"), b"{}");
        write_bytes(&root.join("Profile 2").join("History"), b"hist");

        assert_eq!(
            classify_chromium_credential_mode(root),
            BrowserCredentialMode::ChromiumAppBoundV20
        );

        let res = parse_chromium_profiles(BrowserFamily::Edge, root);
        assert_eq!(res.credential_mode, BrowserCredentialMode::ChromiumAppBoundV20);
        assert_eq!(res.profiles.len(), 2);
        assert!(res.warnings.iter().any(|w| w.contains("App-Bound")));

        // Verify same machine vs new machine behavior.
        let same = verify_restored_browser_profiles(&res.profiles, &[root.to_path_buf()], true);
        assert_eq!(same[0].status, BrowserProfileVerificationStatus::SameMachineReady);
        assert!(same[0].action_url.is_none());

        let new_pc = verify_restored_browser_profiles(&res.profiles, &[root.to_path_buf()], false);
        assert_eq!(new_pc[0].status, BrowserProfileVerificationStatus::ReloginRequired);
        assert_eq!(
            new_pc[0].action_url.as_deref(),
            Some("edge://settings/passwords")
        );
        assert!(new_pc[0].message_en.contains("App-Bound"));
    }

    #[test]
    fn firefox_profiles_ini_relative_and_absolute_parsing_and_verification() {
        let tmp = TempDir::new("firefox_nss");
        let root = tmp.path();
        let abs_profile = root.join("external_abs_profile");

        // Relative profile
        let rel_profile = root.join("Profiles").join("abcd1234.default-release");
        write_bytes(&rel_profile.join("key4.db"), &[1u8; 50]);
        write_bytes(&rel_profile.join("logins.json"), &[2u8; 30]);
        write_bytes(&rel_profile.join("cookies.sqlite"), &[3u8; 40]);
        write_bytes(&rel_profile.join("places.sqlite"), &[4u8; 60]);
        write_bytes(&rel_profile.join("extensions.json"), &[5u8; 20]);
        write_bytes(
            &rel_profile.join("signedInUser.json"),
            br#"{"accountData":{"email":"bob@mozilla.example"}}"#,
        );
        // Caches inside profile dir
        write_bytes(&rel_profile.join("cache2").join("entry1"), &[9u8; 100]);
        write_bytes(&rel_profile.join("startupCache").join("sc1"), &[9u8; 200]);

        // Absolute profile missing key4.db
        write_bytes(&abs_profile.join("logins.json"), &[2u8; 10]);

        let ini = format!(
            "[Install308046B0AF4A39CB]\r\n\
             Default=Profiles/abcd1234.default-release\r\n\
             \r\n\
             [Profile0]\r\n\
             Name=default-release\r\n\
             IsRelative=1\r\n\
             Path=Profiles/abcd1234.default-release\r\n\
             \r\n\
             [Profile1]\r\n\
             Name=external\r\n\
             IsRelative=0\r\n\
             Path={}\r\n",
            abs_profile.to_string_lossy()
        );
        write_bytes(&root.join("profiles.ini"), ini.as_bytes());

        let res = parse_firefox_profiles(root);
        assert_eq!(res.credential_mode, BrowserCredentialMode::FirefoxPortableNss);
        assert_eq!(res.profiles.len(), 2);

        let def = &res.profiles[0];
        assert!(def.is_default);
        assert_eq!(def.display_name, "default-release");
        assert_eq!(def.account_email.as_deref(), Some("bob@mozilla.example"));
        assert_eq!(def.cache_size_bytes, 300);
        assert_eq!(def.cache_paths.len(), 2);
        assert!(def.has_bookmarks);
        assert!(def.has_history);
        assert!(def.has_extensions);
        assert!(def.has_logins);
        assert!(def.has_cookies);
        assert_eq!(def.export_passwords_url, "about:logins");

        // Even on a NEW machine (same_machine_and_user = false), Firefox NSS with key4.db is PortableReady!
        let verification = verify_restored_browser_profiles(
            &res.profiles,
            &[root.to_path_buf(), abs_profile.clone()],
            false,
        );
        assert_eq!(verification[0].status, BrowserProfileVerificationStatus::PortableReady);
        assert_eq!(verification[0].message_ar, "الحسابات والجلسات جاهزة 100%");
        assert!(verification[0].action_url.is_none());

        // Profile missing key4.db requires re-login.
        assert_eq!(verification[1].status, BrowserProfileVerificationStatus::ReloginRequired);
        assert_eq!(verification[1].action_url.as_deref(), Some("about:logins"));

        // Missing profile directory yields MissingProfile.
        let empty = TempDir::new("empty_restore");
        let missing = verify_restored_browser_profiles(&res.profiles[..1], &[empty.path().to_path_buf()], false);
        assert_eq!(missing[0].status, BrowserProfileVerificationStatus::MissingProfile);
    }

    #[test]
    fn serde_json_uses_camel_case_and_snake_case_enums() {
        let meta = BrowserPasswordsAttachmentMeta {
            browser: BrowserFamily::Brave,
            profile_dir_name: "Default".to_string(),
            relative_archive_path: "browsers/brave/Default/Passwords.csv".to_string(),
            source_file_name: "Passwords.csv".to_string(),
            encrypted: true,
        };
        let json = serde_json::to_value(&meta).expect("serialize meta");
        assert_eq!(json["browser"], "brave");
        assert_eq!(json["profileDirName"], "Default");
        assert_eq!(json["relativeArchivePath"], "browsers/brave/Default/Passwords.csv");
        assert_eq!(json["sourceFileName"], "Passwords.csv");
        assert_eq!(json["encrypted"], true);

        let mode_json = serde_json::to_value(BrowserCredentialMode::ChromiumAppBoundV20).unwrap();
        assert_eq!(mode_json, "chromium_app_bound_v20");
        let status_json = serde_json::to_value(BrowserProfileVerificationStatus::PortableReady).unwrap();
        assert_eq!(status_json, "portable_ready");
    }
}
