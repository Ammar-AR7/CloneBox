//! CloneBox Safety Net & Clean Purge Shield.
//!
//! Provides:
//! 1. Pure path- and app-level protection checks (`is_safe_delete_root`, `is_system_protected_app`)
//!    to prevent purging Windows system components, critical runtimes, drivers, AV/EDR, CloneBox
//!    itself, unsafe root folders, or system-bound applications.
//! 2. Windows System Restore Point creation with bilingual diagnostics.
//! 3. Permanent JSON + `.reg` environment-variable snapshot backup, listing, diffing, and restore,
//!    plus safe `PATH` sanitization/deduplication/merging helpers.

use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use uuid::Uuid;

const MAX_ENV_BACKUPS: usize = 20;
const WINDOWS_ENV_MAX_LEN: usize = 32_760;
const MAX_RESTORE_POINT_DESC_LEN: usize = 128;

// ---------------------------------------------------------------------------
// Public Serde Types
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SystemProtectionReason {
    SystemComponent,
    ProtectedWindowsPath,
    CriticalRuntime,
    HardwareDriver,
    AntivirusSecurity,
    SelfCloneBox,
    SystemBoundApp,
    UnsafeRootPath,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppProtectionVerdict {
    pub protected: bool,
    pub hide_from_purge: bool,
    pub block_manual_purge: bool,
    pub reasons: Vec<SystemProtectionReason>,
    pub reason_ar: Option<String>,
    pub reason_en: Option<String>,
    pub can_launch_official_uninstaller: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemRestorePointResult {
    pub success: bool,
    pub description: String,
    /// One of: "created" | "skipped_frequency_limit" | "service_disabled" | "requires_admin" | "unsupported" | "failed"
    pub status_code: String,
    pub message_ar: String,
    pub message_en: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnvBackupSnapshot {
    pub id: String,
    pub file_path: String,
    pub reg_file_path: Option<String>,
    pub created_at: String,
    pub reason: String,
    pub user_var_count: usize,
    pub system_var_count: usize,
    pub file_size_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnvBackupPayload {
    pub id: String,
    pub created_at: String,
    pub reason: String,
    pub machine_name: String,
    pub user_name: String,
    pub user_vars: BTreeMap<String, String>,
    pub system_vars: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EnvDiffKind {
    Added,
    Removed,
    Modified,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnvDiffEntry {
    /// "user" | "system"
    pub scope: String,
    pub name: String,
    pub kind: EnvDiffKind,
    pub current_value: Option<String>,
    pub snapshot_value: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnvRestoreResult {
    pub success: bool,
    pub restored_user_vars: usize,
    pub restored_system_vars: usize,
    pub warnings: Vec<String>,
    pub message_ar: String,
    pub message_en: String,
}

// ---------------------------------------------------------------------------
// Internal Normalization & Matching Helpers
// ---------------------------------------------------------------------------

fn strip_extended_prefix(s: &str) -> &str {
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        return rest;
    }
    if let Some(rest) = s.strip_prefix(r"\\?\") {
        return rest;
    }
    if let Some(rest) = s.strip_prefix(r"\\.\") {
        return rest;
    }
    s
}

/// Normalizes a Windows path string for prefix/component safety checks.
/// Returns `Some((drive_letter_lower, components_lower))` for absolute drive paths (`C:\...`).
fn parse_windows_drive_components(raw: &str) -> Option<(char, Vec<String>)> {
    let trimmed = raw.trim().trim_matches('"').trim();
    if trimmed.is_empty() {
        return None;
    }
    let replaced = trimmed.replace('/', "\\");
    let stripped = strip_extended_prefix(&replaced);
    let bytes = stripped.as_bytes();
    if bytes.len() < 2 || !bytes[0].is_ascii_alphabetic() || bytes[1] != b':' {
        return None;
    }
    let drive = (bytes[0] as char).to_ascii_lowercase();
    let rest = &stripped[2..];

    // Must be either bare drive root (`C:` / `C:\`) or start with separator (`C:\foo`)
    if !rest.is_empty() && !rest.starts_with('\\') {
        return None;
    }

    let comps: Vec<String> = rest
        .split('\\')
        .map(|seg| seg.trim().to_ascii_lowercase())
        .filter(|seg| !seg.is_empty() && seg != ".")
        .collect();

    Some((drive, comps))
}

fn contains_word(hay_lower: &str, needle_lower: &str) -> bool {
    if needle_lower.is_empty() {
        return false;
    }
    let h_bytes = hay_lower.as_bytes();
    let n_bytes = needle_lower.as_bytes();
    let mut start = 0usize;

    while let Some(pos) = hay_lower[start..].find(needle_lower) {
        let idx = start + pos;
        let end = idx + n_bytes.len();
        let left_ok = idx == 0 || !h_bytes[idx - 1].is_ascii_alphanumeric();
        let right_ok = end == h_bytes.len() || !h_bytes[end].is_ascii_alphanumeric();
        if left_ok && right_ok {
            return true;
        }
        start = idx + 1;
        if start >= hay_lower.len() {
            break;
        }
    }
    false
}

fn reason_label_ar(reason: SystemProtectionReason) -> &'static str {
    match reason {
        SystemProtectionReason::SystemComponent => "مكوّن نظام أساسي في ويندوز",
        SystemProtectionReason::ProtectedWindowsPath => "موجود داخل مسار ويندوز محمي",
        SystemProtectionReason::CriticalRuntime => "مكتبة تشغيل أساسية مطلوبة لعمل البرامج",
        SystemProtectionReason::HardwareDriver => "تعريف عتاد (Driver) أساسي للجهاز",
        SystemProtectionReason::AntivirusSecurity => "برنامج حماية أو مضاد فيروسات",
        SystemProtectionReason::SelfCloneBox => "تطبيق CloneBox نفسه",
        SystemProtectionReason::SystemBoundApp => "تطبيق مرتبط بالنظام (يتطلب أداة الإزالة الرسمية)",
        SystemProtectionReason::UnsafeRootPath => "مسار التثبيت جذر غير آمن للحذف",
    }
}

fn reason_label_en(reason: SystemProtectionReason) -> &'static str {
    match reason {
        SystemProtectionReason::SystemComponent => "Core Windows system component",
        SystemProtectionReason::ProtectedWindowsPath => "Installed inside a protected Windows path",
        SystemProtectionReason::CriticalRuntime => "Critical runtime required by other apps",
        SystemProtectionReason::HardwareDriver => "Essential hardware driver software",
        SystemProtectionReason::AntivirusSecurity => "Antivirus or endpoint security software",
        SystemProtectionReason::SelfCloneBox => "CloneBox itself",
        SystemProtectionReason::SystemBoundApp => {
            "System-bound application (use official uninstaller)"
        }
        SystemProtectionReason::UnsafeRootPath => "Install path is an unsafe root directory",
    }
}

fn is_protected_top_level_name(seg: &str) -> bool {
    matches!(
        seg,
        "program files"
            | "program files (x86)"
            | "programdata"
            | "users"
            | "documents and settings"
            | "system volume information"
            | "$recycle.bin"
            | "perflogs"
            | "recovery"
            | "boot"
            | "efi"
            | "msocache"
            | "config.msi"
            | "windowsapps"
            | "documents"
            | "desktop"
            | "downloads"
            | "public"
            | "onedrive"
            | "pictures"
            | "videos"
            | "music"
    )
}

fn is_windows_top_dir(seg: &str) -> bool {
    seg == "windows"
        || seg.starts_with("windows.")
        || seg == "windowsapps"
        || seg == "windowsbt"
        || seg == "$windows.~bt"
        || seg == "$windows.~ws"
        || seg == "winnt"
}

fn is_user_known_folder(seg: &str) -> bool {
    matches!(
        seg,
        "appdata"
            | "documents"
            | "my documents"
            | "desktop"
            | "downloads"
            | "public"
            | "pictures"
            | "videos"
            | "music"
            | "onedrive"
            | "contacts"
            | "saved games"
            | "favorites"
            | "links"
            | "searches"
            | "3d objects"
            | "templates"
            | "start menu"
            | "recent"
            | "sendto"
    )
}

// ---------------------------------------------------------------------------
// Clean Purge Shield (Pure Functions)
// ---------------------------------------------------------------------------

/// Returns `true` only if `path` is a safe candidate directory root for app removal.
/// Rejects drive roots, `Windows*`, `Program Files`, `Program Files (x86)`, `ProgramData`,
/// `Users`, `Users\<user>`, `AppData` (`Local`/`Roaming`/`LocalLow`), personal library folders
/// (`Documents`, `Desktop`, `Downloads`, `Public`), `WindowsApps`, traversal/wildcard paths,
/// and shallow paths under protected prefixes.
pub fn is_safe_delete_root(path: &Path) -> bool {
    let raw = path.to_string_lossy();
    let trimmed = raw.trim().trim_matches('"').trim();
    if trimmed.is_empty() || trimmed.contains('\0') || trimmed.contains('*') || trimmed.contains('?')
    {
        return false;
    }

    let Some((_drive, comps)) = parse_windows_drive_components(trimmed) else {
        return false;
    };

    // Drive root (`C:\`, `D:\`) or empty path
    if comps.is_empty() {
        return false;
    }

    // Reject path traversal segments
    if comps.iter().any(|c| c == "..") {
        return false;
    }

    let first = comps[0].as_str();

    // Reject Windows* trees completely (`C:\Windows`, `C:\Windows\System32`, `C:\Windows.old`, ...)
    if is_windows_top_dir(first) {
        return false;
    }

    // Reject WindowsApps anywhere in the path
    if comps.iter().any(|c| c == "windowsapps") {
        return false;
    }

    // Reject OS root system folders and everything under them
    if matches!(
        first,
        "system volume information"
            | "$recycle.bin"
            | "perflogs"
            | "recovery"
            | "boot"
            | "efi"
            | "msocache"
            | "config.msi"
            | "documents and settings"
    ) {
        return false;
    }

    // Reject bare protected top-level prefixes (fewer than 2 meaningful components)
    if is_protected_top_level_name(first) && comps.len() < 2 {
        return false;
    }

    // Program Files / Program Files (x86) deeper safety
    if matches!(first, "program files" | "program files (x86)") {
        let second = comps[1].as_str();
        // Reject shared system directories directly under Program Files
        if second == "common files" {
            if comps.len() == 2 {
                return false;
            }
            if comps[2] == "microsoft shared" || comps[2] == "system" || comps[2] == "services" {
                return false;
            }
        }
        if matches!(
            second,
            "windows defender"
                | "windows defender advanced threat protection"
                | "windows mail"
                | "windows media player"
                | "windows multimedia platform"
                | "windows nt"
                | "windows photo viewer"
                | "windows portable devices"
                | "windows security"
                | "windows sidebar"
                | "windowspowershell"
                | "internet explorer"
                | "reference assemblies"
                | "msbuild"
                | "uninstall information"
        ) {
            return false;
        }
        // Reject bare `Program Files\Microsoft`
        if second == "microsoft" && comps.len() < 3 {
            return false;
        }
    }

    // ProgramData deeper safety
    if first == "programdata" {
        let second = comps[1].as_str();
        if second == "microsoft" {
            // Protect `C:\ProgramData\Microsoft` and core Windows/Defender subtrees
            if comps.len() == 2 {
                return false;
            }
            if matches!(
                comps[2].as_str(),
                "windows"
                    | "windows defender"
                    | "windows defender advanced threat protection"
                    | "crypto"
                    | "vault"
                    | "netframework"
                    | "diagnosis"
                    | "search"
                    | "network"
            ) {
                return false;
            }
        }
        if matches!(second, "package cache" | "packages" | "ssh" | "usoprivate") && comps.len() <= 2
        {
            return false;
        }
    }

    // Users tree safety (`C:\Users`, `C:\Users\<user>`, `Public`, `Default`, `AppData\*`, personal folders)
    if first == "users" {
        // `C:\Users\<user>` itself is unsafe
        if comps.len() < 3 {
            return false;
        }
        let user_dir = comps[1].as_str();
        let third = comps[2].as_str();

        // Protect special profile trees (`Public`, `Default`, `Default User`, `All Users`)
        if matches!(user_dir, "public" | "default" | "default user" | "all users")
            && comps.len() <= 3
        {
            return false;
        }
        if user_dir == "public"
            && comps.len() == 3
            && is_user_known_folder(third)
        {
            return false;
        }

        // `C:\Users\<user>\AppData` and `AppData\Local|Roaming|LocalLow` (and `Local\Programs`, `Local\Temp`)
        if third == "appdata" {
            if comps.len() <= 3 {
                return false;
            }
            let fourth = comps[3].as_str();
            if matches!(fourth, "local" | "roaming" | "locallow") {
                if comps.len() == 4 {
                    return false;
                }
                let fifth = comps[4].as_str();
                if matches!(fifth, "programs" | "temp" | "packages" | "microsoft")
                    && comps.len() == 5
                {
                    return false;
                }
                if fifth == "microsoft"
                    && comps.len() >= 6
                    && (matches!(comps[5].as_str(), "windows" | "windowsapps")
                        || (comps[5].as_str() == "edge" && comps.len() == 6))
                {
                    return false;
                }
            }
        } else if third == "onedrive" {
            if comps.len() == 3 {
                return false;
            }
            if comps.len() == 4 && is_user_known_folder(&comps[3]) {
                return false;
            }
        } else if is_user_known_folder(third) && comps.len() == 3 {
            return false;
        }
    }

    // Reject standalone bare known folder names anywhere when they are the final component
    // of a shallow path (e.g. `D:\Work\AppData`, `D:\Data\Documents`).
    if let Some(last) = comps.last() {
        if comps.len() <= 2
            && matches!(
                last.as_str(),
                "appdata" | "documents" | "desktop" | "downloads" | "public"
            )
        {
            return false;
        }
    }

    true
}

/// Detects broad multi-app vendor parent folders directly inside `Program Files`,
/// `Program Files (x86)`, or `ProgramData` (e.g., `C:\Program Files\Adobe`,
/// `C:\Program Files\Google`, `C:\Program Files (x86)\Steam\steamapps`) so Mover
/// and Purge can warn users not to move/delete sibling apps accidentally.
pub fn is_shared_vendor_parent_dir(path: &Path) -> bool {
    let raw = path.to_string_lossy();
    let trimmed = raw.trim().trim_matches('"').trim().replace('/', "\\");
    if trimmed.is_empty() {
        return false;
    }
    let parts: Vec<String> = trimmed
        .split('\\')
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    if parts.len() < 3 {
        return false;
    }
    let segs = if parts[0].ends_with(':') {
        &parts[1..]
    } else {
        &parts[..]
    };
    if segs.len() < 2 {
        return false;
    }
    if segs.len() == 2
        && matches!(
            segs[0].as_str(),
            "program files" | "program files (x86)" | "programdata"
        )
    {
        const SHARED_VENDORS: &[&str] = &[
            "adobe",
            "google",
            "microsoft",
            "microsoft office",
            "common files",
            "autodesk",
            "jetbrains",
            "nvidia corporation",
            "amd",
            "intel",
            "oracle",
            "dotnet",
            "java",
            "mozilla",
            "windowsapps",
            "reference assemblies",
            "msbuild",
            "windows kits",
        ];
        if SHARED_VENDORS.contains(&segs[1].as_str()) {
            return true;
        }
    }
    if let Some(last) = segs.last() {
        if last == "steamapps" {
            return true;
        }
        if segs.len() >= 2 && last == "common" && segs[segs.len() - 2] == "steamapps" {
            return true;
        }
    }
    false
}

/// Returns `true` only if `raw_key` is a safe, app-specific Windows Registry subkey for deletion.
/// Rejects hive roots, `SOFTWARE`/`SYSTEM`/`Classes` roots, OS/service/driver subtrees,
/// `Environment` keys, and broad vendor roots with fewer than 2 subkey levels after `SOFTWARE`.
pub fn is_safe_delete_registry_key(raw_key: &str) -> bool {
    let trimmed = raw_key.trim().trim_matches('"').trim();
    if trimmed.is_empty() || trimmed.contains('\0') || trimmed.contains('*') || trimmed.contains('?')
    {
        return false;
    }

    let normalized = trimmed.replace('/', "\\");
    let parts: Vec<String> = normalized
        .split('\\')
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();

    if parts.is_empty() {
        return false;
    }

    // Must start with a recognized registry hive alias.
    let hive = match parts[0].as_str() {
        "hklm" | "hkey_local_machine" => "hklm",
        "hkcu" | "hkey_current_user" => "hkcu",
        "hkcr" | "hkey_classes_root" => "hkcr",
        "hku" | "hkey_users" => "hku",
        "hkcc" | "hkey_current_config" => "hkcc",
        _ => return false,
    };

    // Reject bare hive roots (`HKLM`, `HKCU`, ...).
    let sub = &parts[1..];
    if sub.is_empty() {
        return false;
    }

    // Never allow deleting directly inside HKCR root / top-level classes/COM trees or HKU/HKCC roots.
    if hive == "hkcr" || hive == "hkcc" {
        return false;
    }
    if hive == "hku" && sub.len() < 3 {
        return false;
    }

    // Reject `HKCU\Environment` (or any trailing `\Environment` under hive root).
    if sub[0] == "environment" {
        return false;
    }
    // Reject `HKLM\SYSTEM` root and critical subtrees.
    if sub[0] == "system" {
        if sub.len() == 1 {
            return false;
        }
        // `SYSTEM\CurrentControlSet` (or `ControlSet001`, etc.)
        if sub[1] == "currentcontrolset" || sub[1].starts_with("controlset") {
            if sub.len() == 2 {
                return false;
            }
            if sub[2] == "control" {
                return false;
            }
            if sub[2] == "services" {
                if sub.len() == 3 {
                    return false;
                }
                const CRITICAL_SERVICES: &[&str] = &[
                    "wuauserv",
                    "bits",
                    "cryptsvc",
                    "rpcss",
                    "dcomlaunch",
                    "winmgmt",
                    "windefend",
                    "eventlog",
                    "dhcp",
                    "dnscache",
                    "mpssvc",
                    "trustedinstaller",
                    "msiserver",
                ];
                if CRITICAL_SERVICES.contains(&sub[3].as_str()) {
                    return false;
                }
            } else {
                // Reject other direct `CurrentControlSet\*` roots (e.g. Enum, Hardware Profiles, Policies).
                if sub.len() <= 3 {
                    return false;
                }
            }
        }
    }

    // Reject broad hive-level roots (`SOFTWARE`, `SOFTWARE\WOW6432Node`, `SOFTWARE\Classes`, `SYSTEM`, ...).
    if sub[0] == "software" {
        if sub.len() == 1 {
            return false;
        }
        // Normalize past `WOW6432Node` so both 64-bit and 32-bit views share the exact same checks.
        let eff = if sub[1] == "wow6432node" {
            if sub.len() == 2 {
                return false;
            }
            &sub[2..]
        } else {
            &sub[1..]
        };

        if eff.is_empty() {
            return false;
        }

        // `SOFTWARE\Classes` root and top-level COM roots.
        if eff[0] == "classes" {
            if eff.len() == 1 {
                return false;
            }
            if matches!(
                eff[1].as_str(),
                "clsid" | "typelib" | "interface" | "appid" | "mime" | "installer"
            ) && eff.len() == 2
            {
                return false;
            }
            if eff.len() < 3 {
                return false;
            }
        }

        // Protect critical `Microsoft\*` subtrees (allowing ONLY explicit per-app `Uninstall\<subkey>`).
        if eff[0] == "microsoft" {
            if eff.len() == 1 {
                return false;
            }
            let second = eff[1].as_str();
            if second == "windows" {
                // Allow explicit per-app `...\Microsoft\Windows\CurrentVersion\Uninstall\<app_subkey>`
                // or `...\Microsoft\Windows\CurrentVersion\App Paths\<app.exe>`.
                let is_specific_uninstall_entry = eff.len() >= 5
                    && eff[2] == "currentversion"
                    && eff[3] == "uninstall"
                    && !eff[4].is_empty();
                let is_specific_app_paths_entry = eff.len() >= 5
                    && eff[2] == "currentversion"
                    && eff[3] == "app paths"
                    && eff[4].ends_with(".exe")
                    && eff[4].len() > 4;
                if !is_specific_uninstall_entry && !is_specific_app_paths_entry {
                    return false;
                }
            } else if second == "windows nt"
                || second == "windows defender"
                || second.starts_with("windows defender ")
                || second == "shared tools"
                || second == ".netframework"
                || second == "visualcpp"
                || second == "edgeupdate"
                || second == "edgewebview"
                || second == "cryptography"
            {
                return false;
            }
        }

        // Reject broad vendor roots with fewer than 2 subkey levels after `SOFTWARE` (e.g. `HKLM\SOFTWARE\Google`).
        if eff.len() < 2 {
            // Allow single-level app key under `HKCU\SOFTWARE\<MyApp>` ONLY when not a known broad vendor.
            if hive == "hkcu"
                && !matches!(
                    eff[0].as_str(),
                    "microsoft"
                        | "google"
                        | "adobe"
                        | "oracle"
                        | "mozilla"
                        | "apple"
                        | "intel"
                        | "nvidia"
                        | "amd"
                        | "valve"
                        | "meta"
                        | "policies"
                        | "classes"
                        | "clients"
                        | "registeredapplications"
                )
            {
                return true;
            }
            return false;
        }
    }

    // Reject `*\Policies` root directly under any hive.
    if sub[0] == "policies" && sub.len() <= 2 {
        return false;
    }

    true
}

fn has_protected_windows_install_path(install_location: &str) -> bool {
    let trimmed = install_location.trim().trim_matches('"').trim();
    if trimmed.is_empty() {
        return false;
    }
    let norm = strip_extended_prefix(&trimmed.replace('/', "\\")).to_ascii_lowercase();
    let padded = if norm.ends_with('\\') {
        norm.clone()
    } else {
        format!("{}\\", norm)
    };

    const MARKERS: &[&str] = &[
        "\\windows\\",
        "\\windows\\system32\\",
        "\\windows\\syswow64\\",
        "\\windows\\winsxs\\",
        "\\program files\\windowsapps\\",
        "\\common files\\microsoft shared\\",
    ];
    MARKERS.iter().any(|m| padded.contains(m))
}

fn is_critical_runtime(name_lower: &str, publisher_lower: &str) -> bool {
    let is_vcpp = (name_lower.contains("visual c++")
        && (name_lower.contains("redist")
            || name_lower.contains("runtime")
            || name_lower.contains("minimum")
            || name_lower.contains("additional")
            || publisher_lower.contains("microsoft")))
        || name_lower.contains("vc++ redist")
        || contains_word(name_lower, "vcredist");

    let is_dotnet_runtime = name_lower.contains(".net runtime")
        || name_lower.contains(".net desktop runtime")
        || name_lower.contains("windows desktop runtime")
        || name_lower.contains("asp.net core runtime")
        || name_lower.contains("asp.net core") && name_lower.contains("shared framework")
        || name_lower.contains("microsoft .net");

    let is_edge_or_webview = name_lower.contains("webview2")
        || name_lower.contains("microsoft edge");

    let is_graphics_audio_runtime = contains_word(name_lower, "directx")
        || contains_word(name_lower, "openal")
        || name_lower.contains("vulkan runtime")
        || contains_word(name_lower, "vulkanrt");

    is_vcpp || is_dotnet_runtime || is_edge_or_webview || is_graphics_audio_runtime
}

fn is_hardware_driver(name_lower: &str, publisher_lower: &str, app_group_lower: &str) -> bool {
    if app_group_lower == "driver" || app_group_lower == "drivers" {
        return true;
    }

    let hay = format!("{} {}", name_lower, publisher_lower);

    const WORD_MARKERS: &[&str] = &[
        "nvidia",
        "amd",
        "intel",
        "realtek",
        "qualcomm",
        "mediatek",
        "synaptics",
        "bluetooth",
        "chipset",
    ];
    if WORD_MARKERS.iter().any(|w| contains_word(&hay, w)) {
        return true;
    }

    const PHRASE_MARKERS: &[&str] = &[
        "audio driver",
        "graphics driver",
        "display driver",
    ];
    PHRASE_MARKERS.iter().any(|p| hay.contains(p))
}

fn is_antivirus_security(name_lower: &str, publisher_lower: &str, app_group_lower: &str) -> bool {
    if matches!(app_group_lower, "security" | "antivirus") {
        return true;
    }

    let hay = format!("{} {}", name_lower, publisher_lower);

    const PHRASE_MARKERS: &[&str] = &[
        "windows defender",
        "microsoft defender",
        "avast",
        "kaspersky",
        "bitdefender",
        "norton",
        "mcafee",
        "malwarebytes",
        "crowdstrike",
    ];
    if PHRASE_MARKERS.iter().any(|p| hay.contains(p)) {
        return true;
    }

    contains_word(&hay, "eset")
}

fn is_self_clonebox(name_lower: &str, install_location: &str) -> bool {
    if contains_word(name_lower, "clonebox") {
        return true;
    }
    let norm = install_location.replace('/', "\\").to_ascii_lowercase();
    if norm.is_empty() {
        return false;
    }
    norm.split('\\')
        .any(|seg| seg == "clonebox" || seg == "clonebox.exe")
}

fn is_system_bound_name(name_lower: &str) -> bool {
    // Never confuse VS Code with full Visual Studio IDE / Build Tools.
    if name_lower.contains("visual studio code")
        || name_lower.contains("vs code")
        || contains_word(name_lower, "vscode")
    {
        return false;
    }

    const PHRASE_MARKERS: &[&str] = &[
        "sql server",
        "microsoft sql",
        "hyper-v",
        "windows subsystem for linux",
        "virtualbox",
        "vmware",
        "visual studio build tools",
        "visual studio community",
        "visual studio professional",
        "visual studio enterprise",
        "visual studio installer",
        "microsoft visual studio",
    ];
    if PHRASE_MARKERS.iter().any(|p| name_lower.contains(p)) {
        return true;
    }

    contains_word(name_lower, "wsl")
}

/// Evaluates whether an application should be hidden from Purge, locked against manual purge,
/// or allowed to launch only its official uninstaller.
pub fn is_system_protected_app(
    name: &str,
    publisher: &str,
    install_location: &str,
    app_group: &str,
    portability_tier: Option<&str>,
    is_system_component: bool,
    uninstall_string: Option<&str>,
) -> AppProtectionVerdict {
    let name_lower = name.trim().to_ascii_lowercase();
    let publisher_lower = publisher.trim().to_ascii_lowercase();
    let app_group_lower = app_group.trim().to_ascii_lowercase();
    let has_uninstall = uninstall_string
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false);

    let mut reasons: Vec<SystemProtectionReason> = Vec::new();
    let mut hard_exclude = false;
    let mut block_manual = false;

    if is_system_component {
        reasons.push(SystemProtectionReason::SystemComponent);
        hard_exclude = true;
        block_manual = true;
    }

    if is_self_clonebox(&name_lower, install_location) {
        reasons.push(SystemProtectionReason::SelfCloneBox);
        hard_exclude = true;
        block_manual = true;
    }

    if has_protected_windows_install_path(install_location) {
        reasons.push(SystemProtectionReason::ProtectedWindowsPath);
        hard_exclude = true;
        block_manual = true;
    }

    if is_critical_runtime(&name_lower, &publisher_lower) {
        reasons.push(SystemProtectionReason::CriticalRuntime);
        hard_exclude = true;
        block_manual = true;
    }

    if is_hardware_driver(&name_lower, &publisher_lower, &app_group_lower) {
        reasons.push(SystemProtectionReason::HardwareDriver);
        hard_exclude = true;
        block_manual = true;
    }

    if is_antivirus_security(&name_lower, &publisher_lower, &app_group_lower) {
        reasons.push(SystemProtectionReason::AntivirusSecurity);
        hard_exclude = true;
        block_manual = true;
    }

    let is_tier_system_bound = portability_tier
        .map(|t| t.trim().eq_ignore_ascii_case("system_bound"))
        .unwrap_or(false);
    if is_tier_system_bound || is_system_bound_name(&name_lower) {
        reasons.push(SystemProtectionReason::SystemBoundApp);
        block_manual = true;
    }

    let install_trimmed = install_location.trim();
    if !install_trimmed.is_empty() && !is_safe_delete_root(Path::new(install_trimmed)) {
        reasons.push(SystemProtectionReason::UnsafeRootPath);
        block_manual = true;
    }

    let protected = !reasons.is_empty();
    let hide_from_purge = hard_exclude;
    let can_launch_official_uninstaller = if protected {
        !hard_exclude && has_uninstall
    } else {
        has_uninstall
    };

    let (reason_ar, reason_en) = if reasons.is_empty() {
        (None, None)
    } else {
        let ar = reasons
            .iter()
            .map(|r| reason_label_ar(*r))
            .collect::<Vec<_>>()
            .join(" • ");
        let en = reasons
            .iter()
            .map(|r| reason_label_en(*r))
            .collect::<Vec<_>>()
            .join(" • ");
        (Some(ar), Some(en))
    };

    AppProtectionVerdict {
        protected,
        hide_from_purge,
        block_manual_purge: block_manual,
        reasons,
        reason_ar,
        reason_en,
        can_launch_official_uninstaller,
    }
}

// ---------------------------------------------------------------------------
// Windows System Restore Point
// ---------------------------------------------------------------------------

fn sanitize_restore_point_description(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .trim()
        .to_string();
    let base = if cleaned.is_empty() {
        "CloneBox Safety Snapshot".to_string()
    } else {
        cleaned
    };
    base.chars().take(MAX_RESTORE_POINT_DESC_LEN).collect()
}

/// Creates a Windows System Restore Point via PowerShell `Checkpoint-Computer`.
/// Always returns a bilingual structured result instead of failing destructively.
pub fn create_system_restore_point(description: &str) -> SystemRestorePointResult {
    let desc = sanitize_restore_point_description(description);

    #[cfg(not(target_os = "windows"))]
    {
        return SystemRestorePointResult {
            success: false,
            description: desc,
            status_code: "unsupported".to_string(),
            message_ar: "نقاط استعادة النظام مدعومة على Windows فقط.".to_string(),
            message_en: "System Restore Points are only supported on Windows.".to_string(),
        };
    }

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;

        if !crate::desktop::is_running_as_admin() {
            return SystemRestorePointResult {
                success: false,
                description: desc,
                status_code: "requires_admin".to_string(),
                message_ar: "إنشاء نقطة استعادة النظام يتطلب تشغيل CloneBox كمسؤول (Administrator)."
                    .to_string(),
                message_en:
                    "Creating a Windows System Restore Point requires Administrator privileges."
                        .to_string(),
            };
        }

        let ps_escaped = desc.replace('\'', "''");
        let script = format!(
            "$ErrorActionPreference = 'Stop'; \
             $warn = $null; \
             Checkpoint-Computer -Description '{ps_escaped}' -RestorePointType 'MODIFY_SETTINGS' \
             -WarningVariable warn -WarningAction SilentlyContinue; \
             if ($warn) {{ Write-Output ($warn -join \"`n\") }}"
        );

        let output = match std::process::Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-Command",
                &script,
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
        {
            Ok(out) => out,
            Err(e) => {
                return SystemRestorePointResult {
                    success: false,
                    description: desc,
                    status_code: "failed".to_string(),
                    message_ar: format!("تعذر تشغيل PowerShell لإنشاء نقطة الاستعادة: {}", e),
                    message_en: format!(
                        "Failed to launch PowerShell to create restore point: {}",
                        e
                    ),
                };
            }
        };

        let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let combined = format!("{}\n{}", stdout, stderr);
        let lower = combined.to_ascii_lowercase();

        if lower.contains("1440")
            || lower.contains("already been created")
            || lower.contains("frequency")
            || lower.contains("past 24 hours")
            || lower.contains("systemrestorepointcreationfrequency")
        {
            return SystemRestorePointResult {
                success: true,
                description: desc,
                status_code: "skipped_frequency_limit".to_string(),
                message_ar:
                    "تم تخطي إنشاء نقطة الاستعادة لأن Windows أنشأ نقطة بالفعل خلال آخر 24 ساعة."
                        .to_string(),
                message_en:
                    "Skipped restore point creation because Windows already created one within the last 24 hours."
                        .to_string(),
            };
        }

        if lower.contains("cannot be started")
            || lower.contains("service is disabled")
            || lower.contains("system restore is disabled")
            || lower.contains("turned off")
            || lower.contains("0x80070422")
            || lower.contains("error 1058")
            || lower.contains("no system restore")
            || lower.contains("protection is turned off")
        {
            return SystemRestorePointResult {
                success: false,
                description: desc,
                status_code: "service_disabled".to_string(),
                message_ar:
                    "خدمة استعادة النظام (System Restore) معطّلة في إعدادات Windows.".to_string(),
                message_en: "Windows System Restore service is disabled or turned off."
                    .to_string(),
            };
        }

        if lower.contains("access is denied")
            || lower.contains("requires elevation")
            || lower.contains("0x80070005")
            || lower.contains("administrator")
        {
            return SystemRestorePointResult {
                success: false,
                description: desc,
                status_code: "requires_admin".to_string(),
                message_ar: "رفض Windows إنشاء نقطة الاستعادة: يتطلب صلاحيات المسؤول.".to_string(),
                message_en:
                    "Windows denied restore point creation: Administrator privileges are required."
                        .to_string(),
            };
        }

        if output.status.success() {
            SystemRestorePointResult {
                success: true,
                description: desc.clone(),
                status_code: "created".to_string(),
                message_ar: format!("تم إنشاء نقطة استعادة للنظام بنجاح: {}", desc),
                message_en: format!("Windows System Restore Point created: {}", desc),
            }
        } else {
            let detail = if !stderr.is_empty() {
                stderr
            } else if !stdout.is_empty() {
                stdout
            } else {
                format!("exit code {:?}", output.status.code())
            };
            SystemRestorePointResult {
                success: false,
                description: desc,
                status_code: "failed".to_string(),
                message_ar: format!("فشل إنشاء نقطة استعادة النظام: {}", detail),
                message_en: format!("Failed to create Windows System Restore Point: {}", detail),
            }
        }
    }
}

// ---------------------------------------------------------------------------
// PATH Sanitization, Deduplication & Safe Merge Helpers
// ---------------------------------------------------------------------------

fn normalize_path_entry_key(entry: &str) -> String {
    let mut s = entry.trim().replace('/', "\\").to_ascii_lowercase();
    while s.ends_with('\\') && s.len() > 3 {
        s.pop();
    }
    s
}

fn sanitize_single_path_entry(raw: &str) -> String {
    let mut s = raw.trim();
    if s.len() >= 2 && s.starts_with('"') && s.ends_with('"') {
        s = &s[1..s.len() - 1];
    }
    s = s.trim();
    if s.starts_with('"') || s.ends_with('"') {
        s = s.trim_matches('"').trim();
    }
    s.to_string()
}

/// Splits a `;`-separated `PATH` value, trims whitespace/quotes, removes empties,
/// deduplicates case-insensitively (preserving first occurrence order), and enforces `max_len`.
pub fn deduplicate_and_sanitize_path(path_value: &str, max_len: usize) -> String {
    if max_len == 0 || path_value.trim().is_empty() {
        return String::new();
    }

    let mut seen: HashSet<String> = HashSet::new();
    let mut kept: Vec<String> = Vec::new();
    let mut total_len = 0usize;

    for raw in path_value.split(';') {
        let cleaned = sanitize_single_path_entry(raw);
        if cleaned.is_empty() {
            continue;
        }
        let key = normalize_path_entry_key(&cleaned);
        if key.is_empty() || !seen.insert(key) {
            continue;
        }
        let added_len = if kept.is_empty() {
            cleaned.len()
        } else {
            1 + cleaned.len()
        };
        if total_len + added_len > max_len {
            break;
        }
        total_len += added_len;
        kept.push(cleaned);
    }

    kept.join(";")
}

/// Preserves ALL existing unique entries in order and appends only new unique entries
/// from `incoming`, deduplicated case-insensitively and bounded to Windows env length limits.
pub fn merge_path_lists(existing: &str, incoming: &str) -> String {
    let combined = match (existing.trim().is_empty(), incoming.trim().is_empty()) {
        (true, true) => return String::new(),
        (true, false) => incoming.to_string(),
        (false, true) => existing.to_string(),
        (false, false) => format!("{};{}", existing, incoming),
    };
    deduplicate_and_sanitize_path(&combined, WINDOWS_ENV_MAX_LEN)
}

// ---------------------------------------------------------------------------
// Permanent Environment Variable Snapshot Backup / List / Diff / Restore
// ---------------------------------------------------------------------------

/// Returns `%LOCALAPPDATA%\CloneBox\env_backups\`, falling back to temp dir if unset.
pub fn env_backups_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    base.join("CloneBox").join("env_backups")
}

fn escape_reg_quoted_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\r' | '\n' => out.push(' '),
            _ => out.push(ch),
        }
    }
    out
}

/// Formats User and System environment variables as a valid Windows Registry Editor v5.00
/// (`.reg`) file using CRLF line endings for emergency double-click recovery.
pub fn format_env_reg_export(
    user_vars: &BTreeMap<String, String>,
    system_vars: &BTreeMap<String, String>,
) -> String {
    let mut out = String::from("Windows Registry Editor Version 5.00\r\n\r\n");
    out.push_str("[HKEY_CURRENT_USER\\Environment]\r\n");
    for (k, v) in user_vars {
        out.push_str(&format!(
            "\"{}\"=\"{}\"\r\n",
            escape_reg_quoted_string(k),
            escape_reg_quoted_string(v)
        ));
    }

    out.push_str(
        "\r\n[HKEY_LOCAL_MACHINE\\SYSTEM\\CurrentControlSet\\Control\\Session Manager\\Environment]\r\n",
    );
    for (k, v) in system_vars {
        out.push_str(&format!(
            "\"{}\"=\"{}\"\r\n",
            escape_reg_quoted_string(k),
            escape_reg_quoted_string(v)
        ));
    }
    out.push_str("\r\n");
    out
}

#[cfg(target_os = "windows")]
fn decode_utf16_sz(bytes: &[u8]) -> String {
    let u16s: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    let end = u16s.iter().position(|&c| c == 0).unwrap_or(u16s.len());
    String::from_utf16_lossy(&u16s[..end])
}

#[cfg(target_os = "windows")]
fn encode_utf16_sz(s: &str) -> Vec<u8> {
    let mut bytes = Vec::with_capacity((s.len() + 1) * 2);
    for code in s.encode_utf16() {
        bytes.extend_from_slice(&code.to_le_bytes());
    }
    bytes.extend_from_slice(&0u16.to_le_bytes());
    bytes
}

fn read_registry_env_maps() -> Result<(BTreeMap<String, String>, BTreeMap<String, String>), String>
{
    #[cfg(target_os = "windows")]
    {
        use winreg::enums::*;
        use winreg::RegKey;

        let read_key = |key: &RegKey| -> BTreeMap<String, String> {
            let mut map = BTreeMap::new();
            for item in key.enum_values().flatten() {
                let (name, rv) = item;
                if name.trim().is_empty() {
                    continue;
                }
                let val = match rv.vtype {
                    RegType::REG_SZ | RegType::REG_EXPAND_SZ | RegType::REG_NONE => {
                        decode_utf16_sz(&rv.bytes)
                    }
                    RegType::REG_MULTI_SZ => {
                        let u16s: Vec<u16> = rv
                            .bytes
                            .chunks_exact(2)
                            .map(|c| u16::from_le_bytes([c[0], c[1]]))
                            .collect();
                        String::from_utf16_lossy(&u16s)
                            .trim_end_matches('\0')
                            .replace('\0', ";")
                    }
                    RegType::REG_DWORD if rv.bytes.len() >= 4 => u32::from_le_bytes([
                        rv.bytes[0],
                        rv.bytes[1],
                        rv.bytes[2],
                        rv.bytes[3],
                    ])
                    .to_string(),
                    _ => continue,
                };
                map.insert(name, val);
            }
            map
        };

        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let user_vars = hkcu
            .open_subkey("Environment")
            .map(|k| read_key(&k))
            .unwrap_or_default();

        let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
        let system_vars = hklm
            .open_subkey(r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment")
            .map(|k| read_key(&k))
            .unwrap_or_default();

        Ok((user_vars, system_vars))
    }

    #[cfg(not(target_os = "windows"))]
    {
        Ok((BTreeMap::new(), BTreeMap::new()))
    }
}

fn current_machine_name() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_default()
}

fn current_user_name() -> String {
    std::env::var("USERNAME")
        .or_else(|_| std::env::var("USER"))
        .unwrap_or_default()
}

fn prune_old_env_backups(dir: &Path, keep: usize) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut json_files: Vec<(String, PathBuf)> = Vec::new();
    for entry in entries.flatten() {
        let p = entry.path();
        if p.extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("json"))
            .unwrap_or(false)
        {
            let name = p
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default()
                .to_string();
            json_files.push((name, p));
        }
    }

    // Filenames begin with UTC timestamp (`YYYYMMDDTHHMMSSZ_<id>.json`), so sorting desc keeps newest.
    json_files.sort_by(|a, b| b.0.cmp(&a.0));

    for (_, old_json) in json_files.into_iter().skip(keep) {
        let old_reg = old_json.with_extension("reg");
        let _ = fs::remove_file(&old_json);
        if old_reg.exists() {
            let _ = fs::remove_file(&old_reg);
        }
    }
}

/// Reads live `HKCU\Environment` and `HKLM\...\Environment`, saves both a JSON snapshot and an
/// emergency double-click `.reg` export under `env_backups_dir()`, and prunes to the latest 20.
pub fn backup_env_vars(reason: &str) -> Result<EnvBackupSnapshot, String> {
    let dir = env_backups_dir();
    fs::create_dir_all(&dir)
        .map_err(|e| format!("Failed to create env backup directory '{}': {}", dir.display(), e))?;

    let (user_vars, system_vars) = read_registry_env_maps()?;
    let now = Utc::now();
    let short_id = Uuid::new_v4().simple().to_string()[..8].to_string();
    let ts_slug = now.format("%Y%m%dT%H%M%SZ").to_string();
    let id = format!("{}_{}", ts_slug, short_id);

    let payload = EnvBackupPayload {
        id: id.clone(),
        created_at: now.to_rfc3339(),
        reason: if reason.trim().is_empty() {
            "manual".to_string()
        } else {
            reason.trim().to_string()
        },
        machine_name: current_machine_name(),
        user_name: current_user_name(),
        user_vars,
        system_vars,
    };

    let json_path = dir.join(format!("{}.json", id));
    let reg_path = dir.join(format!("{}.reg", id));

    let json_bytes = serde_json::to_vec_pretty(&payload)
        .map_err(|e| format!("Failed to serialize ENV backup payload: {}", e))?;
    fs::write(&json_path, &json_bytes)
        .map_err(|e| format!("Failed to write ENV backup '{}': {}", json_path.display(), e))?;

    let reg_content = format_env_reg_export(&payload.user_vars, &payload.system_vars);
    let reg_file_path = match fs::write(&reg_path, reg_content.as_bytes()) {
        Ok(()) => Some(reg_path.to_string_lossy().to_string()),
        Err(_) => None,
    };

    prune_old_env_backups(&dir, MAX_ENV_BACKUPS);

    Ok(EnvBackupSnapshot {
        id: payload.id,
        file_path: json_path.to_string_lossy().to_string(),
        reg_file_path,
        created_at: payload.created_at,
        reason: payload.reason,
        user_var_count: payload.user_vars.len(),
        system_var_count: payload.system_vars.len(),
        file_size_bytes: json_bytes.len() as u64,
    })
}

/// Lists all saved environment-variable snapshots sorted newest first.
pub fn list_env_backups() -> Result<Vec<EnvBackupSnapshot>, String> {
    let dir = env_backups_dir();
    if !dir.exists() {
        return Ok(Vec::new());
    }

    let mut items = Vec::new();
    let entries = fs::read_dir(&dir)
        .map_err(|e| format!("Failed to read env backups dir '{}': {}", dir.display(), e))?;

    for entry in entries.flatten() {
        let path = entry.path();
        if !path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("json"))
            .unwrap_or(false)
        {
            continue;
        }
        let Ok(raw) = fs::read(&path) else {
            continue;
        };
        let Ok(payload) = serde_json::from_slice::<EnvBackupPayload>(&raw) else {
            continue;
        };
        let reg_candidate = path.with_extension("reg");
        let reg_file_path = if reg_candidate.is_file() {
            Some(reg_candidate.to_string_lossy().to_string())
        } else {
            None
        };
        items.push(EnvBackupSnapshot {
            id: payload.id,
            file_path: path.to_string_lossy().to_string(),
            reg_file_path,
            created_at: payload.created_at,
            reason: payload.reason,
            user_var_count: payload.user_vars.len(),
            system_var_count: payload.system_vars.len(),
            file_size_bytes: raw.len() as u64,
        });
    }

    items.sort_by(|a, b| {
        b.created_at
            .cmp(&a.created_at)
            .then_with(|| b.id.cmp(&a.id))
    });
    Ok(items)
}

fn load_env_backup_payload(snapshot_id_or_path: &str) -> Result<EnvBackupPayload, String> {
    let key = snapshot_id_or_path.trim();
    if key.is_empty() {
        return Err("Snapshot id or path must not be empty.".to_string());
    }

    let direct = PathBuf::from(key);
    if direct.is_file() {
        let raw = fs::read(&direct)
            .map_err(|e| format!("Failed to read ENV backup '{}': {}", direct.display(), e))?;
        return serde_json::from_slice(&raw)
            .map_err(|e| format!("Invalid ENV backup JSON '{}': {}", direct.display(), e));
    }

    let dir = env_backups_dir();
    let candidate = if key.to_ascii_lowercase().ends_with(".json") {
        dir.join(key)
    } else {
        dir.join(format!("{}.json", key))
    };
    if candidate.is_file() {
        let raw = fs::read(&candidate)
            .map_err(|e| format!("Failed to read ENV backup '{}': {}", candidate.display(), e))?;
        return serde_json::from_slice(&raw)
            .map_err(|e| format!("Invalid ENV backup JSON '{}': {}", candidate.display(), e));
    }

    // Fallback: scan directory to match payload.id
    if dir.exists() {
        if let Ok(entries) = fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if !p
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|e| e.eq_ignore_ascii_case("json"))
                    .unwrap_or(false)
                {
                    continue;
                }
                if let Ok(raw) = fs::read(&p) {
                    if let Ok(payload) = serde_json::from_slice::<EnvBackupPayload>(&raw) {
                        if payload.id == key {
                            return Ok(payload);
                        }
                    }
                }
            }
        }
    }

    Err(format!("ENV backup snapshot '{}' not found.", key))
}

fn diff_scope_maps(
    scope: &str,
    current: &BTreeMap<String, String>,
    snapshot: &BTreeMap<String, String>,
    out: &mut Vec<EnvDiffEntry>,
) {
    // Windows environment variable names are case-insensitive.
    let mut cur_ci: BTreeMap<String, (&str, &str)> = BTreeMap::new();
    for (k, v) in current {
        cur_ci.insert(k.to_ascii_uppercase(), (k.as_str(), v.as_str()));
    }
    let mut snap_ci: BTreeMap<String, (&str, &str)> = BTreeMap::new();
    for (k, v) in snapshot {
        snap_ci.insert(k.to_ascii_uppercase(), (k.as_str(), v.as_str()));
    }

    for (upper, (cur_name, cur_val)) in &cur_ci {
        match snap_ci.get(upper) {
            None => out.push(EnvDiffEntry {
                scope: scope.to_string(),
                name: (*cur_name).to_string(),
                kind: EnvDiffKind::Added,
                current_value: Some((*cur_val).to_string()),
                snapshot_value: None,
            }),
            Some((_, snap_val)) if snap_val != cur_val => out.push(EnvDiffEntry {
                scope: scope.to_string(),
                name: (*cur_name).to_string(),
                kind: EnvDiffKind::Modified,
                current_value: Some((*cur_val).to_string()),
                snapshot_value: Some((*snap_val).to_string()),
            }),
            Some(_) => {}
        }
    }

    for (upper, (snap_name, snap_val)) in &snap_ci {
        if !cur_ci.contains_key(upper) {
            out.push(EnvDiffEntry {
                scope: scope.to_string(),
                name: (*snap_name).to_string(),
                kind: EnvDiffKind::Removed,
                current_value: None,
                snapshot_value: Some((*snap_val).to_string()),
            });
        }
    }
}

/// Pure helper computing diffs between live maps and a saved snapshot payload.
pub fn compute_env_diff(
    current_user: &BTreeMap<String, String>,
    current_system: &BTreeMap<String, String>,
    snapshot: &EnvBackupPayload,
) -> Vec<EnvDiffEntry> {
    let mut entries = Vec::new();
    diff_scope_maps("user", current_user, &snapshot.user_vars, &mut entries);
    diff_scope_maps("system", current_system, &snapshot.system_vars, &mut entries);
    entries.sort_by(|a, b| {
        a.scope
            .cmp(&b.scope)
            .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
    });
    entries
}

/// Computes differences between current live registry environment variables and the named snapshot.
pub fn diff_env_backup(snapshot_id_or_path: &str) -> Result<Vec<EnvDiffEntry>, String> {
    let snapshot = load_env_backup_payload(snapshot_id_or_path)?;
    let (cur_user, cur_system) = read_registry_env_maps()?;
    Ok(compute_env_diff(&cur_user, &cur_system, &snapshot))
}

/// Restores environment variables from a saved snapshot (`user` always; `system` only when
/// `restore_system` is `true` and process is elevated) and broadcasts `WM_SETTINGCHANGE`.
pub fn restore_env_backup(
    snapshot_id_or_path: &str,
    restore_system: bool,
) -> Result<EnvRestoreResult, String> {
    let snapshot = load_env_backup_payload(snapshot_id_or_path)?;

    #[cfg(not(target_os = "windows"))]
    {
        let _ = (snapshot, restore_system);
        return Ok(EnvRestoreResult {
            success: false,
            restored_user_vars: 0,
            restored_system_vars: 0,
            warnings: vec!["Restoring registry environment variables is only supported on Windows.".to_string()],
            message_ar: "استعادة متغيرات البيئة من السجل مدعومة على Windows فقط.".to_string(),
            message_en: "Restoring registry environment variables is only supported on Windows."
                .to_string(),
        });
    }

    #[cfg(target_os = "windows")]
    {
        use winreg::enums::*;
        use winreg::{RegKey, RegValue};

        let mut warnings = Vec::new();
        let mut restored_user = 0usize;
        let mut restored_system = 0usize;

        let write_var = |key: &RegKey, name: &str, value: &str| -> Result<(), String> {
            let vtype = if name.eq_ignore_ascii_case("path")
                || name.eq_ignore_ascii_case("pathext")
                || name.eq_ignore_ascii_case("psmodulepath")
                || value.contains('%')
            {
                RegType::REG_EXPAND_SZ
            } else {
                RegType::REG_SZ
            };
            let rv = RegValue {
                bytes: encode_utf16_sz(value).into(),
                vtype,
            };
            key.set_raw_value(name, &rv)
                .map_err(|e| format!("Failed to restore '{}': {}", name, e))
        };

        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let (user_key, _) = hkcu
            .create_subkey("Environment")
            .map_err(|e| format!("Failed to open HKCU\\Environment: {}", e))?;

        for (k, v) in &snapshot.user_vars {
            match write_var(&user_key, k, v) {
                Ok(()) => restored_user += 1,
                Err(e) => warnings.push(format!("user: {}", e)),
            }
        }

        if restore_system {
            if !crate::desktop::is_running_as_admin() {
                warnings.push(
                    "System variables skipped: administrator privileges required.".to_string(),
                );
            } else {
                let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
                match hklm.create_subkey(
                    r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment",
                ) {
                    Ok((sys_key, _)) => {
                        for (k, v) in &snapshot.system_vars {
                            match write_var(&sys_key, k, v) {
                                Ok(()) => restored_system += 1,
                                Err(e) => warnings.push(format!("system: {}", e)),
                            }
                        }
                    }
                    Err(e) => {
                        warnings.push(format!("Failed to open HKLM Environment key: {}", e));
                    }
                }
            }
        }

        crate::discovery::registry::broadcast_env_change();

        let message_ar = if restore_system && restored_system > 0 {
            format!(
                "تمت استعادة {} متغير مستخدم و{} متغير نظام من النسخة الاحتياطية.",
                restored_user, restored_system
            )
        } else {
            format!(
                "تمت استعادة {} متغير مستخدم من النسخة الاحتياطية.",
                restored_user
            )
        };
        let message_en = if restore_system && restored_system > 0 {
            format!(
                "Restored {} user and {} system environment variables from snapshot.",
                restored_user, restored_system
            )
        } else {
            format!(
                "Restored {} user environment variables from snapshot.",
                restored_user
            )
        };

        Ok(EnvRestoreResult {
            success: true,
            restored_user_vars: restored_user,
            restored_system_vars: restored_system,
            warnings,
            message_ar,
            message_en,
        })
    }
}

// ---------------------------------------------------------------------------
// Unit Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safe_delete_root_rejects_system_and_user_roots() {
        let unsafe_paths = [
            "",
            "   ",
            "relative\\app",
            r"C:\",
            r"D:\",
            r"\\?\C:\",
            r"C:\Windows",
            r"C:\Windows\",
            r"C:\Windows\System32",
            r"C:\Windows\SysWOW64\drivers",
            r"C:\Windows.old",
            r"C:\WindowsApps",
            r"D:\WindowsApps\MyPackage",
            r"C:\Program Files",
            r"C:\Program Files\",
            r"C:\Program Files (x86)",
            r"C:\Program Files\WindowsApps\App1",
            r"C:\Program Files\Common Files",
            r"C:\Program Files\Common Files\Microsoft Shared",
            r"C:\Program Files\Common Files\Microsoft Shared\ClickToRun",
            r"C:\Program Files\Windows Defender",
            r"C:\ProgramData",
            r"C:\ProgramData\Microsoft",
            r"C:\ProgramData\Microsoft\Windows Defender",
            r"C:\Users",
            r"C:\Users\Alice",
            r"C:\Users\Public",
            r"C:\Users\Default",
            r"C:\Users\Alice\AppData",
            r"C:\Users\Alice\AppData\Local",
            r"C:\Users\Alice\AppData\Roaming",
            r"C:\Users\Alice\AppData\LocalLow",
            r"C:\Users\Alice\AppData\Local\Programs",
            r"C:\Users\Alice\AppData\Local\Temp",
            r"C:\Users\Alice\Documents",
            r"C:\Users\Alice\Desktop",
            r"C:\Users\Alice\Downloads",
            r"C:\Users\Alice\OneDrive",
            r"C:\Documents",
            r"D:\Downloads",
            r"D:\Desktop",
            r"D:\Public",
            r"C:\System Volume Information",
            r"C:\$Recycle.Bin",
            r"C:\Program Files\..\Windows",
            r"C:\Program Files\*",
        ];

        for p in unsafe_paths {
            assert!(
                !is_safe_delete_root(Path::new(p)),
                "Expected unsafe delete root: {}",
                p
            );
        }
    }

    #[test]
    fn safe_delete_root_allows_legitimate_app_dirs() {
        let safe_paths = [
            r"C:\Program Files\obs-studio",
            r"C:\Program Files (x86)\Steam",
            r"C:\ProgramData\MyVendorApp",
            r"C:\Users\Alice\AppData\Local\MyApp",
            r"C:\Users\Alice\AppData\Local\Programs\Microsoft VS Code",
            r"C:\Users\Alice\AppData\Roaming\Obsidian",
            r"D:\Games\Cyberpunk 2077",
            r"D:\Tools\CloneTargetApp",
            r"E:\PortableApp",
        ];

        for p in safe_paths {
            assert!(
                is_safe_delete_root(Path::new(p)),
                "Expected safe delete root: {}",
                p
            );
        }
    }

    #[test]
    fn protected_app_hard_excludes_webview2_vcpp_nvidia_defender_clonebox() {
        let wv2 = is_system_protected_app(
            "Microsoft Edge WebView2 Runtime",
            "Microsoft Corporation",
            r"C:\Program Files (x86)\Microsoft\EdgeWebView\Application",
            "system",
            Some("system_bound"),
            false,
            Some("setup.exe --uninstall"),
        );
        assert!(wv2.protected && wv2.hide_from_purge && wv2.block_manual_purge);
        assert!(wv2.reasons.contains(&SystemProtectionReason::CriticalRuntime));

        let vcpp = is_system_protected_app(
            "Microsoft Visual C++ 2015-2022 Redistributable (x64)",
            "Microsoft Corporation",
            "",
            "system",
            None,
            false,
            Some("vcredist.exe /uninstall"),
        );
        assert!(vcpp.protected && vcpp.hide_from_purge && vcpp.block_manual_purge);
        assert!(vcpp.reasons.contains(&SystemProtectionReason::CriticalRuntime));

        let nvidia = is_system_protected_app(
            "NVIDIA Graphics Driver 555.99",
            "NVIDIA Corporation",
            r"C:\Program Files\NVIDIA Corporation\Installer2",
            "system",
            None,
            false,
            None,
        );
        assert!(nvidia.protected && nvidia.hide_from_purge && nvidia.block_manual_purge);
        assert!(nvidia.reasons.contains(&SystemProtectionReason::HardwareDriver));

        let defender = is_system_protected_app(
            "Windows Defender",
            "Microsoft Corporation",
            r"C:\Program Files\Windows Defender",
            "security",
            None,
            true,
            None,
        );
        assert!(defender.protected && defender.hide_from_purge && defender.block_manual_purge);
        assert!(defender.reasons.contains(&SystemProtectionReason::AntivirusSecurity));
        assert!(defender.reasons.contains(&SystemProtectionReason::SystemComponent));

        let self_app = is_system_protected_app(
            "CloneBox",
            "CloneBox Team",
            r"C:\Program Files\CloneBox",
            "apps",
            Some("portable"),
            false,
            Some("unins000.exe"),
        );
        assert!(self_app.protected && self_app.hide_from_purge && self_app.block_manual_purge);
        assert!(self_app.reasons.contains(&SystemProtectionReason::SelfCloneBox));
        assert!(!self_app.can_launch_official_uninstaller);
    }

    #[test]
    fn protected_app_locks_system_bound_without_hiding() {
        let sql = is_system_protected_app(
            "Microsoft SQL Server 2022",
            "Microsoft Corporation",
            r"C:\Program Files\Microsoft SQL Server\160",
            "dev",
            Some("system_bound"),
            false,
            Some("msiexec /x {1234}"),
        );
        assert!(sql.protected);
        assert!(!sql.hide_from_purge);
        assert!(sql.block_manual_purge);
        assert!(sql.can_launch_official_uninstaller);
        assert!(sql.reasons.contains(&SystemProtectionReason::SystemBoundApp));

        let vbox = is_system_protected_app(
            "Oracle VM VirtualBox 7.0",
            "Oracle Corporation",
            r"C:\Program Files\Oracle\VirtualBox",
            "dev",
            None,
            false,
            Some("msiexec /x {ABCD}"),
        );
        assert!(vbox.protected && !vbox.hide_from_purge && vbox.block_manual_purge);
        assert!(vbox.can_launch_official_uninstaller);
    }

    #[test]
    fn protected_app_allows_normal_apps_and_avoids_false_positives() {
        let obs = is_system_protected_app(
            "OBS Studio",
            "OBS Project",
            r"C:\Program Files\obs-studio",
            "media",
            Some("portable"),
            false,
            Some(r"C:\Program Files\obs-studio\uninstall.exe"),
        );
        assert!(!obs.protected);
        assert!(!obs.hide_from_purge);
        assert!(!obs.block_manual_purge);
        assert!(obs.reasons.is_empty());
        assert!(obs.can_launch_official_uninstaller);

        // Ensure "Steam" does NOT trigger word "amd", and "Visual Studio Code" does NOT trigger VS core.
        let steam = is_system_protected_app(
            "Steam",
            "Valve Corporation",
            r"C:\Program Files (x86)\Steam",
            "games",
            Some("portable"),
            false,
            Some(r"C:\Program Files (x86)\Steam\uninstall.exe"),
        );
        assert!(!steam.protected);

        let vscode = is_system_protected_app(
            "Microsoft Visual Studio Code",
            "Microsoft Corporation",
            r"C:\Users\Alice\AppData\Local\Programs\Microsoft VS Code",
            "dev",
            Some("portable"),
            false,
            Some(r"unins000.exe"),
        );
        assert!(!vscode.protected);
    }

    #[test]
    fn deduplicate_and_merge_path_lists_preserve_order_and_respect_max_len() {
        let raw = r#"  "C:\Tools\Bin" ; ; C:/tools/bin\ ; C:\Go\bin ; "C:\Rust\bin" ; C:\go\bin  "#;
        let cleaned = deduplicate_and_sanitize_path(raw, 2048);
        assert_eq!(cleaned, r"C:\Tools\Bin;C:\Go\bin;C:\Rust\bin");

        let capped_exact = deduplicate_and_sanitize_path(raw, 22);
        assert_eq!(capped_exact, r"C:\Tools\Bin;C:\Go\bin");
        assert!(capped_exact.len() <= 22);

        let capped_strict = deduplicate_and_sanitize_path(raw, 21);
        assert_eq!(capped_strict, r"C:\Tools\Bin");
        assert!(capped_strict.len() <= 21);

        let merged = merge_path_lists(
            r"C:\Windows\System32;C:\Tools\Bin",
            r"c:\tools\bin\;D:\Flutter\bin;D:\Nodejs",
        );
        assert_eq!(merged, r"C:\Windows\System32;C:\Tools\Bin;D:\Flutter\bin;D:\Nodejs");
    }

    #[test]
    fn format_env_reg_export_emits_valid_v5_sections() {
        let mut user = BTreeMap::new();
        user.insert("MY_TOOL".to_string(), r#"C:\Tools\"Quoted""#.to_string());
        let mut sys = BTreeMap::new();
        sys.insert("JAVA_HOME".to_string(), r"C:\Program Files\Java".to_string());

        let reg = format_env_reg_export(&user, &sys);
        assert!(reg.starts_with("Windows Registry Editor Version 5.00\r\n\r\n"));
        assert!(reg.contains("[HKEY_CURRENT_USER\\Environment]\r\n"));
        assert!(reg.contains(r#""MY_TOOL"="C:\\Tools\\\"Quoted\""#));
        assert!(reg.contains(
            "[HKEY_LOCAL_MACHINE\\SYSTEM\\CurrentControlSet\\Control\\Session Manager\\Environment]\r\n"
        ));
        assert!(reg.contains(r#""JAVA_HOME"="C:\\Program Files\\Java""#));
    }

    #[test]
    fn compute_env_diff_detects_added_removed_modified_case_insensitively() {
        let mut cur_user = BTreeMap::new();
        cur_user.insert("path".to_string(), r"C:\New".to_string());
        cur_user.insert("ADDED_VAR".to_string(), "1".to_string());
        cur_user.insert("UNCHANGED".to_string(), "ok".to_string());

        let mut snap_user = BTreeMap::new();
        snap_user.insert("PATH".to_string(), r"C:\Old".to_string());
        snap_user.insert("REMOVED_VAR".to_string(), "gone".to_string());
        snap_user.insert("unchanged".to_string(), "ok".to_string());

        let payload = EnvBackupPayload {
            id: "snap1".to_string(),
            created_at: "2026-01-01T00:00:00Z".to_string(),
            reason: "test".to_string(),
            machine_name: "PC".to_string(),
            user_name: "Alice".to_string(),
            user_vars: snap_user,
            system_vars: BTreeMap::new(),
        };

        let diffs = compute_env_diff(&cur_user, &BTreeMap::new(), &payload);
        assert_eq!(diffs.len(), 3);
        assert_eq!(diffs[0].name, "ADDED_VAR");
        assert_eq!(diffs[0].kind, EnvDiffKind::Added);
        assert_eq!(diffs[1].name, "path");
        assert_eq!(diffs[1].kind, EnvDiffKind::Modified);
        assert_eq!(diffs[1].snapshot_value.as_deref(), Some(r"C:\Old"));
        assert_eq!(diffs[1].current_value.as_deref(), Some(r"C:\New"));
        assert_eq!(diffs[2].name, "REMOVED_VAR");
        assert_eq!(diffs[2].kind, EnvDiffKind::Removed);
    }

    #[test]
    fn safe_delete_registry_key_blocks_os_roots_and_allows_app_keys() {
        let unsafe_keys = [
            "",
            "   ",
            "HKLM",
            "HKCU",
            "HKEY_LOCAL_MACHINE\\SOFTWARE",
            "HKCU\\SOFTWARE",
            "HKLM\\SOFTWARE\\WOW6432Node",
            "HKLM\\SYSTEM",
            "HKLM\\SYSTEM\\CurrentControlSet",
            "HKLM\\SYSTEM\\CurrentControlSet\\Services",
            "HKLM\\SYSTEM\\CurrentControlSet\\Services\\wuauserv",
            "HKLM\\SYSTEM\\CurrentControlSet\\Services\\WinDefend",
            "HKLM\\SYSTEM\\CurrentControlSet\\Services\\TrustedInstaller",
            "HKLM\\SYSTEM\\CurrentControlSet\\Services\\msiserver",
            "HKLM\\SYSTEM\\CurrentControlSet\\Control",
            "HKLM\\SYSTEM\\CurrentControlSet\\Control\\Session Manager\\Environment",
            "HKLM\\SYSTEM\\CurrentControlSet\\Control\\SafeBoot",
            "HKLM\\SOFTWARE\\Classes",
            "HKCU\\SOFTWARE\\Classes",
            "HKLM\\SOFTWARE\\Classes\\CLSID",
            "HKLM\\SOFTWARE\\Classes\\TypeLib",
            "HKLM\\SOFTWARE\\Classes\\Interface",
            "HKLM\\SOFTWARE\\Microsoft",
            "HKCU\\SOFTWARE\\Microsoft",
            "HKLM\\SOFTWARE\\WOW6432Node\\Microsoft",
            "HKLM\\SOFTWARE\\Google",
            "HKLM\\SOFTWARE\\Adobe",
            "HKLM\\SOFTWARE\\Microsoft\\Windows",
            "HKLM\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion",
            "HKLM\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
            "HKLM\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Run",
            "HKLM\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Policies",
            "HKLM\\SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion",
            "HKLM\\SOFTWARE\\Microsoft\\Windows Defender\\Exclusions",
            "HKLM\\SOFTWARE\\Microsoft\\Shared Tools\\MSInfo",
            "HKLM\\SOFTWARE\\Microsoft\\.NETFramework\\v4.0.30319",
            "HKLM\\SOFTWARE\\Microsoft\\VisualCpp\\14.0",
            "HKLM\\SOFTWARE\\Microsoft\\EdgeUpdate\\Clients",
            "HKLM\\SOFTWARE\\Microsoft\\EdgeWebView",
            "HKLM\\SOFTWARE\\Microsoft\\Cryptography",
            "HKCU\\Environment",
            "HKCR\\*\\shell",
            "HKLM\\SOFTWARE\\MyApp\\*",
        ];

        for k in unsafe_keys {
            assert!(
                !is_safe_delete_registry_key(k),
                "Expected unsafe registry key: {}",
                k
            );
        }

        let safe_keys = [
            r"HKLM\SOFTWARE\MyVendor\MyApp",
            r"HKCU\SOFTWARE\MyApp",
            r"HKCU\SOFTWARE\MyVendor\MyApp",
            r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\MyApp",
            r"HKLM\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\{1234-5678}",
            r"HKLM\SOFTWARE\WOW6432Node\MyVendor\MyApp",
            r"HKLM\SYSTEM\CurrentControlSet\Services\MyCustomAppSvc",
        ];

        for k in safe_keys {
            assert!(
                is_safe_delete_registry_key(k),
                "Expected safe registry key: {}",
                k
            );
        }

        // Per-app App Paths\*.exe is allowed while parent App Paths remains blocked.
        assert!(is_safe_delete_registry_key(
            r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\InDesign.exe"
        ));
        assert!(!is_safe_delete_registry_key(
            r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths"
        ));

        // Shared vendor parent folder detector.
        assert!(is_shared_vendor_parent_dir(Path::new(r"C:\Program Files\Adobe")));
        assert!(is_shared_vendor_parent_dir(Path::new(
            r"C:\Program Files (x86)\Steam\steamapps\common"
        )));
        assert!(!is_shared_vendor_parent_dir(Path::new(
            r"C:\Program Files\Adobe\Adobe InDesign 2023"
        )));
    }
}
