//! Microsoft Store / MSIX / UWP Application Discovery and Safe Data Footprint Engine.
//!
//! Security boundary:
//! - Strictly uses official Windows PowerShell (`Get-AppxPackage`) and readable per-user paths.
//! - NEVER bypasses `TrustedInstaller`, `WindowsApps` ACLs, or Store DRM/licensing.
//! - Separates portable user data under `%LOCALAPPDATA%\Packages\<PackageFamilyName>`
//!   (`LocalState`, `RoamingState`, `LocalCache`, `Settings`) from disposable caches (`AC`,
//!   `TempState`, `LocalCache\Local\Temp`, `INetCache`).

use crate::models::{AppCategory, InstalledApp};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Discovered Microsoft Store / MSIX / UWP package metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoreAppEntry {
    pub package_full_name: String,
    pub package_family_name: String,
    pub name: String,
    pub display_name: String,
    pub publisher: String,
    pub version: String,
    pub install_location: String,
    pub signature_kind: String,
    pub non_removable: bool,
    pub is_store: bool,
    pub logo_path: Option<String>,
    pub app_data_root: Option<String>,
    pub store_product_id: Option<String>,
    pub winget_hint: Option<String>,
}

/// Built-in OS/shell/framework prefixes that should be excluded from user Store app discovery.
const EXCLUDED_EXACT_NAMES: &[&str] = &[
    "microsoft.desktopappinstaller",
    "microsoft.storepurchaseapp",
    "microsoft.windowsstore",
    "microsoft.sechealthui",
    "microsoft.xboxgamingoverlay",
    "microsoft.xboxgameoverlay",
    "microsoft.xboxidentityprovider",
    "microsoft.xboxspeechtotextoverlay",
    "microsoft.xbox.tcui",
    "microsoft.gethelp",
    "microsoft.getstarted",
    "microsoft.bingweather",
    "microsoft.bingnews",
    "microsoft.zunevideo",
    "microsoft.zunemusic",
    "microsoft.people",
    "microsoft.windowscamera",
    "microsoft.windowsalarms",
    "microsoft.windowscalculator",
    "microsoft.windowsfeedbackhub",
    "microsoft.windowscommunicationsapps",
    "microsoft.windowsmaps",
    "microsoft.microsoftedge",
    "microsoft.microsoftedge.stable",
    "microsoft.heifimageextension",
    "microsoft.hevcvideoextension",
    "microsoft.vp9videoextensions",
    "microsoft.webmediaextensions",
    "microsoft.webpimageextension",
    "microsoft.rawimageextension",
    "microsoft.av1videoextension",
    "microsoft.mpeg2videoextension",
    "microsoft.yourphone",
    "microsoft.phonelink",
    "microsoft.screenSketch",
    "microsoft.screensketch",
    "microsoft.paint",
    "microsoft.windowsnotepad",
    "microsoft.windows.photos",
    "microsoft.microsoftstickynotes",
    "microsoft.todos",
    "microsoft.clipchamp",
    "microsoft.powerautomatedesktop",
    "microsoft.quickassist",
    "microsoft.outlookforwindows",
    "microsoft.onedrive",
    "microsoft.copilot",
    "microsoft.widgetsplatformruntime",
    "microsoft.windowsappruntime",
    "microsoft.languageexperiencepack",
    "microsoft.vclibs",
    "microsoft.net.native",
    "microsoft.ui.xaml",
];

const EXCLUDED_PREFIXES: &[&str] = &[
    "microsoft.windows.",
    "microsoftwindows.",
    "microsoft.ui.xaml",
    "microsoft.vclibs",
    "microsoft.net.native",
    "microsoft.windowsappruntime",
    "microsoft.languageexperiencepack",
    "microsoft.advertising.",
    "microsoft.services.store.",
    "microsoft.d3dmappinglayers",
    "microsoft.directx",
    "microsoft.winjs",
    "windows.",
    "nvidiacorp.nvidiacontrolpanel",
    "realteksemiconductorcorp.",
    "advancedmicrodevicesinc-",
    "appup.intelgraphics",
    "appup.intelarc",
    "dolbylaboratories.",
];

/// Determines whether an AppX / MSIX package returned by `Get-AppxPackage` represents a
/// user-facing Store or MSIX app worth surfacing in CloneBox.
pub fn should_include_appx_package(
    name: &str,
    signature_kind: &str,
    is_framework: bool,
    is_resource: bool,
    _is_bundle: bool,
    non_removable: bool,
) -> bool {
    if is_framework || is_resource || non_removable {
        return false;
    }

    let name_lc = name.trim().to_ascii_lowercase();
    if name_lc.is_empty() {
        return false;
    }

    let sig_lc = signature_kind.trim().to_ascii_lowercase();
    // Skip inbox System-signed OS components unless they are widely used user apps
    // (e.g. Windows Terminal or PowerToys can arrive via Store/Developer/Enterprise).
    if sig_lc == "system" {
        return false;
    }

    // Explicitly keep well-known user apps even if their publisher starts with Microsoft.
    if name_lc == "microsoft.windowsterminal"
        || name_lc == "microsoft.windowsterminalpreview"
        || name_lc == "microsoft.powertoys"
        || name_lc.starts_with("canonicalgrouplimited.")
        || name_lc.starts_with("microsoft.visualstudiocode")
    {
        return true;
    }

    if EXCLUDED_EXACT_NAMES.iter().any(|&ex| name_lc == ex.to_ascii_lowercase()) {
        return false;
    }
    if EXCLUDED_PREFIXES.iter().any(|&pfx| name_lc.starts_with(pfx)) {
        return false;
    }
    // Filter codec/language/runtime helper packages.
    if name_lc.contains("videoextension")
        || name_lc.contains("imageextension")
        || name_lc.contains("audioextension")
        || name_lc.contains("languagepack")
        || name_lc.contains(".runtime.")
        || name_lc.ends_with(".runtime")
    {
        return false;
    }

    true
}

/// Safely reads `AppxManifest.xml` (without touching ACLs) to resolve a friendly
/// `DisplayName` (skipping `ms-resource:` tokens) and an on-disk `Logo` PNG path
/// (resolving DPI/targetsize asset variants).
pub fn resolve_display_name_and_logo_from_manifest(
    install_location: &Path,
    fallback_name: &str,
) -> (String, Option<String>) {
    let fallback = prettify_package_name(fallback_name);
    let manifest_path = install_location.join("AppxManifest.xml");
    let Ok(xml) = std::fs::read_to_string(&manifest_path) else {
        return (fallback, None);
    };

    let props_slice = extract_tag_inner(&xml, "Properties").unwrap_or(&xml);

    let display_name = extract_tag_inner(props_slice, "DisplayName")
        .map(unescape_xml_entities)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty() && !s.to_ascii_lowercase().starts_with("ms-resource:"))
        .unwrap_or(fallback);

    let mut logo_candidates: Vec<String> = Vec::new();
    // Prefer VisualElements Square44x44Logo (clean app icon, often unplated),
    // then Properties/Logo (StoreLogo), then Square150x150Logo — mirroring NetLock's MSIX resolver.
    if let Some(ve_idx) = xml
        .find("<uap:VisualElements")
        .or_else(|| xml.find("<VisualElements"))
    {
        let ve_slice = &xml[ve_idx..];
        let tag_end = ve_slice.find('>').unwrap_or(ve_slice.len());
        let ve_tag = &ve_slice[..tag_end];
        if let Some(sq44) = extract_xml_attr(ve_tag, "Square44x44Logo") {
            logo_candidates.push(unescape_xml_entities(sq44));
        }
    }
    if let Some(raw_logo) = extract_tag_inner(props_slice, "Logo")
        .map(unescape_xml_entities)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
    {
        logo_candidates.push(raw_logo);
    }
    if let Some(ve_idx) = xml
        .find("<uap:VisualElements")
        .or_else(|| xml.find("<VisualElements"))
    {
        let ve_slice = &xml[ve_idx..];
        let tag_end = ve_slice.find('>').unwrap_or(ve_slice.len());
        let ve_tag = &ve_slice[..tag_end];
        if let Some(sq150) = extract_xml_attr(ve_tag, "Square150x150Logo") {
            logo_candidates.push(unescape_xml_entities(sq150));
        }
    }

    let logo_path = logo_candidates
        .into_iter()
        .find_map(|rel| resolve_logo_asset_variant(install_location, &rel))
        .map(|p| p.to_string_lossy().to_string());

    (display_name, logo_path)
}

fn extract_xml_attr<'a>(tag: &'a str, attr: &str) -> Option<&'a str> {
    let needle = format!("{attr}=\"");
    let start = tag.find(&needle)? + needle.len();
    let end = tag[start..].find('"')?;
    let val = tag[start..start + end].trim();
    if val.is_empty() {
        None
    } else {
        Some(val)
    }
}

fn is_safe_relative_package_path(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.contains(':') || trimmed.starts_with('\\') || trimmed.starts_with('/') {
        return false;
    }
    let norm = trimmed.replace('/', "\\");
    Path::new(&norm).components().all(|c| match c {
        std::path::Component::Normal(_) | std::path::Component::CurDir => true,
        std::path::Component::ParentDir
        | std::path::Component::RootDir
        | std::path::Component::Prefix(_) => false,
    })
}

fn extract_tag_inner<'a>(xml: &'a str, tag: &str) -> Option<&'a str> {
    let open_prefix = format!("<{}", tag);
    let close_tag = format!("</{}>", tag);
    let mut search_from = 0usize;
    while let Some(rel_start) = xml[search_from..].find(&open_prefix) {
        let abs_start = search_from + rel_start;
        let after_name = abs_start + open_prefix.len();
        let Some(next_ch) = xml[after_name..].chars().next() else {
            return None;
        };
        if next_ch != '>' && !next_ch.is_ascii_whitespace() {
            search_from = after_name;
            continue;
        }
        let gt_rel = xml[after_name..].find('>')?;
        let gt_abs = after_name + gt_rel;
        if gt_abs > 0 && xml.as_bytes()[gt_abs - 1] == b'/' {
            search_from = gt_abs + 1;
            continue;
        }
        let body_start = gt_abs + 1;
        let body_end_rel = xml[body_start..].find(&close_tag)?;
        return Some(&xml[body_start..body_start + body_end_rel]);
    }
    None
}

fn unescape_xml_entities(input: &str) -> String {
    input
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
}

fn resolve_logo_asset_variant(install_location: &Path, raw_rel: &str) -> Option<PathBuf> {
    if !is_safe_relative_package_path(raw_rel) {
        return None;
    }
    let rel_norm = raw_rel.replace(['/', '\\'], std::path::MAIN_SEPARATOR_STR);
    let exact = install_location.join(&rel_norm);
    if exact.is_file() {
        return Some(exact);
    }

    let parent = exact.parent()?;
    let stem = exact.file_stem()?.to_str()?.to_ascii_lowercase();
    let ext = exact.extension()?.to_str()?.to_ascii_lowercase();
    if stem.is_empty() || !parent.is_dir() {
        return None;
    }

    let mut best: Option<(i32, PathBuf)> = None;
    let Ok(rd) = std::fs::read_dir(parent) else {
        return None;
    };
    for entry in rd.flatten() {
        let p = entry.path();
        if !p.is_file() {
            continue;
        }
        let fname_lc = entry.file_name().to_string_lossy().to_ascii_lowercase();
        if !fname_lc.starts_with(&stem) || !fname_lc.ends_with(&format!(".{}", ext)) {
            continue;
        }
        let rest = &fname_lc[stem.len()..fname_lc.len() - ext.len() - 1];
        if !rest.is_empty()
            && !rest.starts_with('.')
            && !rest.starts_with('_')
            && !rest.starts_with('-')
        {
            continue;
        }
        // Score mirroring NetLock's MSIX resolver, preferring unplated targetsize-48 / scale-200 icons.
        let score = if fname_lc.contains("altform-unplated_targetsize-48")
            || fname_lc.contains("altform-lightunplated_targetsize-48")
        {
            5
        } else if fname_lc.contains("targetsize-48") || fname_lc.contains("scale-200") {
            4
        } else if fname_lc.contains("targetsize-64")
            || fname_lc.contains("targetsize-96")
            || fname_lc.contains("scale-150")
            || fname_lc.contains("scale-125")
        {
            3
        } else if fname_lc.contains("scale-100") || fname_lc.contains("scale-400") {
            2
        } else {
            1
        };
        if best.as_ref().is_none_or(|(b, _)| score > *b) {
            best = Some((score, p));
        }
    }

    best.map(|(_, p)| p)
}

fn prettify_package_name(raw_name: &str) -> String {
    let trimmed = raw_name.trim();
    if trimmed.is_empty() {
        return "Store App".to_string();
    }
    let after_dot = trimmed.rsplit('.').next().unwrap_or(trimmed);
    let cleaned = after_dot
        .trim_start_matches("Desktop")
        .trim_matches(['-', '_', ' ']);
    if cleaned.is_empty() {
        after_dot.to_string()
    } else {
        cleaned.to_string()
    }
}

fn clean_publisher_dn(raw: &str) -> String {
    let trimmed = raw.trim();
    for part in trimmed.split(',') {
        let p = part.trim();
        if let Some(val) = p.strip_prefix("O=").or_else(|| p.strip_prefix("CN=")) {
            let v = val.trim().trim_matches('"');
            if !v.is_empty() {
                return v.to_string();
            }
        }
    }
    trimmed.to_string()
}

fn val_str(obj: &serde_json::Value, key: &str) -> String {
    obj.get(key)
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .trim()
        .to_string()
}

fn val_bool(obj: &serde_json::Value, key: &str) -> bool {
    obj.get(key).and_then(|v| v.as_bool()).unwrap_or(false)
}

/// Parses PowerShell `Get-AppxPackage | Select-Object ... | ConvertTo-Json -Depth 2` output.
/// Handles both a JSON array and a single JSON object.
pub fn parse_appx_packages_json(
    json_str: &str,
    local_app_data: Option<&Path>,
) -> Vec<StoreAppEntry> {
    let trimmed = json_str.trim().trim_start_matches('\u{feff}');
    if trimmed.is_empty() || trimmed == "null" {
        return Vec::new();
    }
    let Ok(parsed) = serde_json::from_str::<serde_json::Value>(trimmed) else {
        return Vec::new();
    };

    let items: Vec<&serde_json::Value> = match &parsed {
        serde_json::Value::Array(arr) => arr.iter().collect(),
        serde_json::Value::Object(_) => vec![&parsed],
        _ => return Vec::new(),
    };

    let mut seen_pfn: HashSet<String> = HashSet::new();
    let mut out = Vec::new();

    for item in items {
        let name = val_str(item, "Name");
        let signature_kind = val_str(item, "SignatureKind");
        let is_framework = val_bool(item, "IsFramework");
        let is_resource = val_bool(item, "IsResourcePackage");
        let is_bundle = val_bool(item, "IsBundle");
        let non_removable = val_bool(item, "NonRemovable");

        if !should_include_appx_package(
            &name,
            &signature_kind,
            is_framework,
            is_resource,
            is_bundle,
            non_removable,
        ) {
            continue;
        }

        let package_family_name = val_str(item, "PackageFamilyName");
        if package_family_name.is_empty()
            || !seen_pfn.insert(package_family_name.to_ascii_lowercase())
        {
            continue;
        }

        let package_full_name = val_str(item, "PackageFullName");
        let publisher_raw = val_str(item, "PublisherDisplayName");
        let publisher = if !publisher_raw.is_empty() {
            publisher_raw
        } else {
            clean_publisher_dn(&val_str(item, "Publisher"))
        };
        let version = val_str(item, "Version");
        let install_location = val_str(item, "InstallLocation");
        let is_store = signature_kind.eq_ignore_ascii_case("store");

        let (display_name, logo_path) = if !install_location.is_empty() {
            resolve_display_name_and_logo_from_manifest(Path::new(&install_location), &name)
        } else {
            (prettify_package_name(&name), None)
        };

        let app_data_root = local_app_data
            .map(|l| l.join("Packages").join(&package_family_name))
            .filter(|p| p.is_dir())
            .map(|p| p.to_string_lossy().to_string());

        let winget_hint = if is_store {
            Some(format!(
                "winget install --name \"{}\" --source msstore",
                display_name.replace('"', "")
            ))
        } else {
            None
        };

        out.push(StoreAppEntry {
            package_full_name,
            package_family_name,
            name,
            display_name,
            publisher,
            version,
            install_location,
            signature_kind,
            non_removable,
            is_store,
            logo_path,
            app_data_root,
            store_product_id: None,
            winget_hint,
        });
    }

    out.sort_by(|a, b| {
        a.display_name
            .to_ascii_lowercase()
            .cmp(&b.display_name.to_ascii_lowercase())
    });
    out
}

/// Discovers installed Microsoft Store / MSIX / UWP apps using official `Get-AppxPackage`.
/// Returns an empty list on non-Windows platforms or if PowerShell fails/times out.
pub fn discover_store_apps() -> Vec<StoreAppEntry> {
    #[cfg(target_os = "windows")]
    {
        use std::io::Read;
        use std::process::{Command, Stdio};
        use std::time::{Duration, Instant};

        let ps_cmd = concat!(
            "$ErrorActionPreference='SilentlyContinue'; ",
            "[Console]::OutputEncoding=[System.Text.Encoding]::UTF8; ",
            "Get-AppxPackage | Where-Object { -not $_.IsFramework -and -not $_.IsResourcePackage -and -not $_.NonRemovable } | ",
            "Select-Object Name,PackageFullName,PackageFamilyName,Publisher,Version,InstallLocation,SignatureKind,IsFramework,IsResourcePackage,IsBundle,NonRemovable | ",
            "ConvertTo-Json -Depth 2 -Compress"
        );

        let mut cmd = Command::new("powershell.exe");
        cmd.args(["-NoProfile", "-NonInteractive", "-Command", ps_cmd])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW);

        let Ok(mut child) = cmd.spawn() else {
            return Vec::new();
        };
        let stdout = child.stdout.take();
        let out_handle = stdout.map(|mut out| {
            std::thread::spawn(move || {
                let mut buf = Vec::new();
                let _ = out.read_to_end(&mut buf);
                buf
            })
        });

        let start = Instant::now();
        let timeout = Duration::from_secs(12);
        let ok = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status.success(),
                Ok(None) => {
                    if start.elapsed() >= timeout {
                        let _ = child.kill();
                        let _ = child.wait();
                        break false;
                    }
                    std::thread::sleep(Duration::from_millis(30));
                }
                Err(_) => {
                    let _ = child.kill();
                    break false;
                }
            }
        };

        if !ok {
            return Vec::new();
        }
        let bytes = out_handle.and_then(|h| h.join().ok()).unwrap_or_default();
        let json_str = String::from_utf8_lossy(&bytes);
        let local_app_data = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
        parse_appx_packages_json(&json_str, local_app_data.as_deref())
    }

    #[cfg(not(target_os = "windows"))]
    {
        Vec::new()
    }
}

/// Separates user data under `%LOCALAPPDATA%\Packages\<PFN>` into:
/// - **Memory** tuples `(id, label, path, size_bytes)`: `LocalState`, `RoamingState`, `LocalCache`, `Settings`
/// - **Cache** tuples `(id, label, path, size_bytes)`: `AC`, `TempState`, `LocalCache\Local\Temp`, `INetCache`
pub fn build_store_app_data_layers(
    app_data_root: &Path,
) -> (
    Vec<(String, String, String, u64)>,
    Vec<(String, String, String, u64)>,
) {
    let mut memory = Vec::new();
    let mut cache = Vec::new();
    if !app_data_root.is_dir() {
        return (memory, cache);
    }

    let local_cache_temp = app_data_root.join("LocalCache").join("Local").join("Temp");
    let local_cache_temp_size = if local_cache_temp.is_dir() {
        super::footprint::dir_size_safe(&local_cache_temp)
    } else {
        0
    };

    let memory_defs: &[(&str, &str, &str)] = &[
        ("uwp_local_state", "Store App LocalState (User Data)", "LocalState"),
        ("uwp_roaming_state", "Store App RoamingState", "RoamingState"),
        ("uwp_local_cache", "Store App LocalCache (App Data)", "LocalCache"),
        ("uwp_settings", "Store App Settings", "Settings"),
    ];
    for &(id, label, rel) in memory_defs {
        let p = app_data_root.join(rel);
        if p.is_dir() {
            let mut sz = super::footprint::dir_size_safe(&p);
            // Avoid double-counting LocalCache\Local\Temp when separated into cache layer.
            if rel == "LocalCache" {
                sz = sz.saturating_sub(local_cache_temp_size);
            }
            if sz > 0 {
                memory.push((id.to_string(), label.to_string(), p.to_string_lossy().to_string(), sz));
            }
        }
    }

    let cache_defs: &[(&str, &str, PathBuf)] = &[
        ("uwp_ac_cache", "Store App Container Cache (AC)", app_data_root.join("AC")),
        ("uwp_temp_state", "Store App TempState", app_data_root.join("TempState")),
        ("uwp_local_cache_temp", "Store App LocalCache Temp", local_cache_temp),
        ("uwp_inet_cache", "Store App INetCache", app_data_root.join("AC").join("INetCache")),
    ];
    for (id, label, p) in cache_defs {
        if p.is_dir() {
            let sz = super::footprint::dir_size_safe(p);
            if sz > 0 {
                cache.push(((*id).to_string(), (*label).to_string(), p.to_string_lossy().to_string(), sz));
            }
        }
    }

    (memory, cache)
}

/// Returns an honest portability verdict tuple `(success_range_label, will_work_items, limitations_items)`
/// for a Microsoft Store / MSIX / UWP application.
pub fn build_store_app_portability_verdict(
    signature_kind: &str,
    has_dpapi: bool,
) -> (String, Vec<String>, Vec<String>) {
    let is_store = signature_kind.eq_ignore_ascii_case("store");
    let will_work = vec![
        "User data, LocalState/RoamingState, LocalCache, and Settings under %LOCALAPPDATA%\\Packages back up & restore 100% cleanly once the app is closed".to_string(),
        "App list and reinstall hint (winget --source msstore / Microsoft Store link) are preserved".to_string(),
    ];

    let mut limitations = vec![
        if is_store {
            "Microsoft Store binaries under WindowsApps are DRM/TrustedInstaller-protected; reinstall via `winget --source msstore` or Microsoft Store instead of raw-copying WindowsApps".to_string()
        } else {
            "MSIX/UWP binaries under WindowsApps are ACL-protected; reinstall from original MSIX installer or Store on a new PC".to_string()
        },
    ];
    if has_dpapi {
        limitations.push(
            "WAM/DPAPI session tokens (e.g. WhatsApp/Teams/banking apps) may require a one-time sign-in on a new PC".to_string(),
        );
    }

    ("75–90%".to_string(), will_work, limitations)
}

/// Converts discovered `StoreAppEntry` records into CloneBox `InstalledApp` entries.
pub fn store_apps_to_installed_apps(entries: &[StoreAppEntry]) -> Vec<InstalledApp> {
    entries
        .iter()
        .map(|entry| {
            let estimated_size_bytes = entry
                .app_data_root
                .as_deref()
                .map(|r| {
                    let (mem, cache) = build_store_app_data_layers(Path::new(r));
                    mem.iter()
                        .chain(cache.iter())
                        .fold(0u64, |acc, (_, _, _, sz)| acc.saturating_add(*sz))
                })
                .unwrap_or(0);

            let app_group = super::registry::classify_app_group(
                &entry.display_name,
                &entry.publisher,
                &entry.install_location,
                None,
            );
            let protection = Some(crate::safety::is_system_protected_app(
                &entry.display_name,
                &entry.publisher,
                &entry.install_location,
                &app_group,
                Some("system_bound"),
                false,
                None,
            ));
            let browser_family = super::browsers::detect_browser_family(
                &entry.display_name,
                Some(&entry.install_location),
                None,
            );

            InstalledApp {
                id: format!("msstore::{}", entry.package_family_name),
                name: entry.display_name.clone(),
                version: entry.version.clone(),
                publisher: entry.publisher.clone(),
                install_location: entry.install_location.clone(),
                display_icon: entry.logo_path.clone().unwrap_or_default(),
                icon_base64: entry
                    .logo_path
                    .as_deref()
                    .and_then(|p| super::icons::extract_icon_base64(p, &entry.install_location)),
                uninstall_string: None,
                estimated_size_bytes,
                install_date: None,
                category: AppCategory::App,
                registry_key: Some(format!("APPX\\{}", entry.package_full_name)),
                linked_app_ids: Vec::new(),
                recipe_id: None,
                app_group,
                is_running: false,
                is_custom: false,
                executable_path: None,
                protection,
                browser_family,
            }
        })
        .collect()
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
                "clonebox_store_apps_test_{}_{}_{}",
                prefix,
                std::process::id(),
                id
            ));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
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

    fn write_file(path: &Path, data: &[u8]) {
        if let Some(p) = path.parent() {
            std::fs::create_dir_all(p).unwrap();
        }
        std::fs::write(path, data).unwrap();
    }

    #[test]
    fn should_include_appx_package_keeps_user_apps_and_filters_noise() {
        // Real Store user apps kept
        assert!(should_include_appx_package("5319275A.WhatsAppDesktop", "Store", false, false, false, false));
        assert!(should_include_appx_package("TelegramMessengerLLP.TelegramDesktop", "Store", false, false, false, false));
        assert!(should_include_appx_package("SpotifyAB.SpotifyMusic", "Store", false, false, false, false));
        assert!(should_include_appx_package("Microsoft.WindowsTerminal", "Store", false, false, false, false));
        assert!(should_include_appx_package("Microsoft.PowerToys", "Store", false, false, false, false));
        assert!(should_include_appx_package("CanonicalGroupLimited.Ubuntu22.04LTS", "Store", false, false, false, false));

        // Noise / frameworks / OS components filtered
        assert!(!should_include_appx_package("Microsoft.VCLibs.140.00", "Store", true, false, false, false));
        assert!(!should_include_appx_package("Microsoft.UI.Xaml.2.8", "Store", false, false, false, false));
        assert!(!should_include_appx_package("Microsoft.NET.Native.Runtime.2.2", "Store", false, false, false, false));
        assert!(!should_include_appx_package("Microsoft.Windows.ShellExperienceHost", "System", false, false, false, true));
        assert!(!should_include_appx_package("Microsoft.DesktopAppInstaller", "Store", false, false, false, false));
        assert!(!should_include_appx_package("Microsoft.SecHealthUI", "System", false, false, false, false));
        assert!(!should_include_appx_package("Microsoft.XboxGamingOverlay", "Store", false, false, false, false));
        assert!(!should_include_appx_package("Microsoft.HEVCVideoExtension", "Store", false, false, false, false));
        assert!(!should_include_appx_package("SomeApp.Lang", "Store", false, true, false, false));
    }

    #[test]
    fn parse_appx_packages_json_handles_single_object_and_array() {
        let tmp = TempDir::new("parse_json");
        let pfn = "5319275A.WhatsAppDesktop_cv1g1gvanyjgm";
        let pkg_data = tmp.path().join("Packages").join(pfn);
        std::fs::create_dir_all(pkg_data.join("LocalState")).unwrap();

        let single = format!(
            r#"{{"Name":"5319275A.WhatsAppDesktop","PackageFullName":"5319275A.WhatsAppDesktop_2.24.0_x64__cv1g1gvanyjgm","PackageFamilyName":"{}","Publisher":"CN=WhatsApp Inc.","Version":"2.24.0.0","InstallLocation":"","SignatureKind":"Store","IsFramework":false,"IsResourcePackage":false,"IsBundle":false,"NonRemovable":false}}"#,
            pfn
        );
        let parsed_single = parse_appx_packages_json(&single, Some(tmp.path()));
        assert_eq!(parsed_single.len(), 1);
        assert!(parsed_single[0].is_store);
        assert_eq!(parsed_single[0].publisher, "WhatsApp Inc.");
        assert_eq!(
            parsed_single[0].app_data_root.as_deref(),
            Some(pkg_data.to_string_lossy().as_ref())
        );
        assert!(parsed_single[0]
            .winget_hint
            .as_deref()
            .is_some_and(|h| h.contains("--source msstore")));

        let arr = format!(
            r#"[
                {{"Name":"Microsoft.VCLibs.140.00","PackageFullName":"vc","PackageFamilyName":"vc_pfn","Publisher":"CN=MS","Version":"14.0","InstallLocation":"","SignatureKind":"Store","IsFramework":true,"IsResourcePackage":false,"IsBundle":false,"NonRemovable":false}},
                {{"Name":"SpotifyAB.SpotifyMusic","PackageFullName":"Spotify_1","PackageFamilyName":"SpotifyAB.SpotifyMusic_zpdnekdrzrea0","Publisher":"O=Spotify AB","Version":"1.240.0.0","InstallLocation":"","SignatureKind":"Store","IsFramework":false,"IsResourcePackage":false,"IsBundle":false,"NonRemovable":false}}
            ]"#
        );
        let parsed_arr = parse_appx_packages_json(&arr, Some(tmp.path()));
        assert_eq!(parsed_arr.len(), 1);
        assert_eq!(parsed_arr[0].name, "SpotifyAB.SpotifyMusic");
        assert_eq!(parsed_arr[0].publisher, "Spotify AB");
    }

    #[test]
    fn build_store_app_data_layers_separates_memory_from_cache() {
        let tmp = TempDir::new("data_layers");
        let root = tmp.path();
        write_file(&root.join("LocalState").join("db.sqlite"), &[1u8; 100]);
        write_file(&root.join("RoamingState").join("prefs.json"), &[2u8; 40]);
        write_file(&root.join("Settings").join("settings.dat"), &[3u8; 60]);
        write_file(&root.join("LocalCache").join("Local").join("app.dat"), &[4u8; 200]);
        write_file(&root.join("LocalCache").join("Local").join("Temp").join("t.tmp"), &[9u8; 300]);
        write_file(&root.join("TempState").join("scratch.tmp"), &[8u8; 150]);
        write_file(&root.join("AC").join("cache.bin"), &[7u8; 250]);

        let (mem, cache) = build_store_app_data_layers(root);
        let mem_total: u64 = mem.iter().map(|x| x.3).sum();
        let cache_total: u64 = cache.iter().map(|x| x.3).sum();
        // Memory: LocalState(100) + RoamingState(40) + Settings(60) + LocalCache-Temp(200) = 400
        assert_eq!(mem_total, 400);
        // Cache: AC(250) + TempState(150) + LocalCache\Local\Temp(300) = 700
        assert_eq!(cache_total, 700);
        assert!(mem.iter().any(|x| x.0 == "uwp_local_state"));
        assert!(cache.iter().any(|x| x.0 == "uwp_temp_state"));
        assert!(cache.iter().any(|x| x.0 == "uwp_ac_cache"));
    }

    #[test]
    fn appx_manifest_resolves_display_name_skipping_ms_resource_and_picks_logo_variant() {
        let tmp = TempDir::new("manifest");
        let root = tmp.path();
        write_file(
            &root.join("AppxManifest.xml"),
            br#"<?xml version="1.0" encoding="utf-8"?>
<Package>
  <Properties>
    <DisplayName>ms-resource:AppDisplayName</DisplayName>
    <Logo>Assets\StoreLogo.png</Logo>
  </Properties>
</Package>"#,
        );
        write_file(&root.join("Assets").join("StoreLogo.scale-100.png"), b"100");
        write_file(&root.join("Assets").join("StoreLogo.scale-200.png"), b"200");

        let (name, logo) = resolve_display_name_and_logo_from_manifest(root, "Vendor.CoolApp");
        assert_eq!(name, "CoolApp");
        assert!(logo.as_deref().is_some_and(|p| p.ends_with("StoreLogo.scale-200.png")));

        // Literal DisplayName should be returned directly.
        write_file(
            &root.join("AppxManifest.xml"),
            br#"<Package><Properties><DisplayName>Telegram &amp; More</DisplayName><Logo>Assets\StoreLogo.png</Logo></Properties></Package>"#,
        );
        let (name2, _) = resolve_display_name_and_logo_from_manifest(root, "Vendor.Fallback");
        assert_eq!(name2, "Telegram & More");
    }

    #[test]
    fn store_verdict_is_honest_about_windowsapps_and_dpapi() {
        let (range, will_work, limitations) = build_store_app_portability_verdict("Store", true);
        assert_eq!(range, "75–90%");
        assert!(!will_work.is_empty());
        assert!(limitations.iter().any(|l| l.contains("winget --source msstore")));
        assert!(limitations.iter().any(|l| l.contains("DPAPI")));
    }
}
