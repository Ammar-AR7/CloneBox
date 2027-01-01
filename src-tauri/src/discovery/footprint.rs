use crate::models::{
    AppCategory, AppFootprint, AppFootprintOverride, ConfidenceLevel, CustomAppEntry,
    CustomAppProbeResult, DevStack, EnvVarEntry, HeavyDirInfo, InstalledApp, MemorySubItem,
    PortabilityAssessment, PortabilityRecommendation, PortabilityVerdict, PortabilityWarning,
    RegistryEntry, RelocationSafety, ShortcutEntry, SuccessConfidence,
};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

#[cfg(target_os = "windows")]
fn is_reparse_point(path: &Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
    std::fs::symlink_metadata(path)
        .map(|m| (m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0 || m.file_type().is_symlink())
        .unwrap_or(false)
}

#[cfg(not(target_os = "windows"))]
fn is_reparse_point(path: &Path) -> bool {
    std::fs::symlink_metadata(path)
        .map(|m| m.file_type().is_symlink())
        .unwrap_or(false)
}

/// Safely computes directory or file byte size without ever following NTFS junctions or symlinks.
pub fn dir_size_safe(path: &Path) -> u64 {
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
        if entry.depth() == 0 {
            continue;
        }
        if entry.file_type().is_file() && !entry.path_is_symlink() {
            if let Ok(m) = entry.metadata() {
                total = total.saturating_add(m.len());
            }
        }
    }
    total
}

fn is_broad_system_root(path: &Path) -> bool {
    let norm = path
        .to_string_lossy()
        .trim()
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_ascii_lowercase();
    if norm.is_empty() || norm.len() <= 2 {
        return true;
    }
    let broad = [
        r"c:\windows",
        r"c:\windows\system32",
        r"c:\windows\syswow64",
        r"c:\program files",
        r"c:\program files (x86)",
        r"c:\programdata",
        r"c:\users",
    ];
    if broad.contains(&norm.as_str()) {
        return true;
    }
    for env_key in ["USERPROFILE", "APPDATA", "LOCALAPPDATA", "PROGRAMDATA", "SYSTEMROOT"] {
        if let Ok(val) = std::env::var(env_key) {
            let v = val
                .trim()
                .replace('/', "\\")
                .trim_end_matches('\\')
                .to_ascii_lowercase();
            if !v.is_empty() && norm == v {
                return true;
            }
        }
    }
    false
}

#[cfg(target_os = "windows")]
struct ComStaGuard(bool);

#[cfg(target_os = "windows")]
impl ComStaGuard {
    fn enter() -> Self {
        use windows::Win32::Foundation::{S_FALSE, S_OK};
        use windows::Win32::System::Com::{
            CoInitializeEx, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
        };
        let hr = unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE)
        };
        Self(hr == S_OK || hr == S_FALSE)
    }
}

#[cfg(target_os = "windows")]
impl Drop for ComStaGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe {
                windows::Win32::System::Com::CoUninitialize();
            }
        }
    }
}

/// Create (or overwrite) a Windows `.lnk` shortcut using `IShellLinkW` and `IPersistFile`.
pub fn create_windows_shortcut(
    lnk_path: &Path,
    target_path: &str,
    args: Option<&str>,
    icon_path: Option<&str>,
) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        use windows::core::{Interface, HSTRING};
        use windows::Win32::System::Com::{CoCreateInstance, IPersistFile, CLSCTX_INPROC_SERVER};
        use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};

        if target_path.trim().is_empty() {
            return Err("Shortcut target_path cannot be empty".to_string());
        }

        if let Some(parent) = lnk_path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("Failed to create shortcut parent dir: {}", e))?;
            }
        }

        let _com = ComStaGuard::enter();
        unsafe {
            let shell_link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)
                .map_err(|e| format!("CoCreateInstance(ShellLink) failed: {}", e))?;

            shell_link
                .SetPath(&HSTRING::from(target_path))
                .map_err(|e| format!("IShellLinkW::SetPath failed: {}", e))?;

            if let Some(target_parent) = Path::new(target_path).parent() {
                let wd = target_parent.to_string_lossy();
                if !wd.is_empty() {
                    let _ = shell_link.SetWorkingDirectory(&HSTRING::from(wd.as_ref()));
                }
            }

            if let Some(a) = args {
                let trimmed = a.trim();
                if !trimmed.is_empty() {
                    shell_link
                        .SetArguments(&HSTRING::from(trimmed))
                        .map_err(|e| format!("IShellLinkW::SetArguments failed: {}", e))?;
                }
            }

            if let Some(icon) = icon_path {
                let trimmed = icon.trim();
                if !trimmed.is_empty() {
                    shell_link
                        .SetIconLocation(&HSTRING::from(trimmed), 0)
                        .map_err(|e| format!("IShellLinkW::SetIconLocation failed: {}", e))?;
                }
            }

            let persist_file: IPersistFile = shell_link
                .cast()
                .map_err(|e| format!("Cast IShellLinkW -> IPersistFile failed: {}", e))?;

            let lnk_str = lnk_path.to_string_lossy();
            persist_file
                .Save(&HSTRING::from(lnk_str.as_ref()), true)
                .map_err(|e| format!("IPersistFile::Save('{}') failed: {}", lnk_str, e))?;
        }

        Ok(())
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = (lnk_path, target_path, args, icon_path);
        Err("Creating .lnk shortcuts is only supported on Windows".to_string())
    }
}

/// Read metadata from an existing Windows `.lnk` file via `IShellLinkW`.
pub fn read_windows_shortcut(lnk_path: &Path, location_label: &str) -> Option<ShortcutEntry> {
    #[cfg(target_os = "windows")]
    {
        use windows::core::{Interface, HSTRING, PWSTR};
        use windows::Win32::System::Com::{
            CoCreateInstance, IPersistFile, CLSCTX_INPROC_SERVER, STGM_READ,
        };
        use windows::Win32::UI::Shell::{IShellLinkW, ShellLink, SLGP_RAWPATH};

        if !lnk_path.is_file() {
            return None;
        }

        let _com = ComStaGuard::enter();
        unsafe {
            let shell_link: IShellLinkW =
                CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
            let persist_file: IPersistFile = shell_link.cast().ok()?;
            let lnk_str = lnk_path.to_string_lossy();
            persist_file
                .Load(&HSTRING::from(lnk_str.as_ref()), STGM_READ)
                .ok()?;

            let mut target_buf = vec![0u16; 1024];
            if shell_link
                .GetPath(&mut target_buf, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32)
                .is_err()
            {
                return None;
            }
            let target_len = target_buf
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(target_buf.len());
            let target_path = String::from_utf16_lossy(&target_buf[..target_len])
                .trim()
                .to_string();
            if target_path.is_empty() {
                return None;
            }

            let mut args_buf = vec![0u16; 1024];
            let arguments = if shell_link.GetArguments(&mut args_buf).is_ok() {
                let len = args_buf
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(args_buf.len());
                let s = String::from_utf16_lossy(&args_buf[..len])
                    .trim()
                    .to_string();
                if s.is_empty() {
                    None
                } else {
                    Some(s)
                }
            } else {
                None
            };

            let mut icon_buf = vec![0u16; 1024];
            let mut icon_idx: i32 = 0;
            let icon_path = if shell_link
                .GetIconLocation(&mut icon_buf, &mut icon_idx)
                .is_ok()
            {
                let len = icon_buf
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(icon_buf.len());
                let s = String::from_utf16_lossy(&icon_buf[..len])
                    .trim()
                    .to_string();
                if s.is_empty() {
                    None
                } else {
                    Some(s)
                }
            } else {
                None
            };

            let _ = PWSTR::null();
            let name = lnk_path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("Shortcut")
                .to_string();

            Some(ShortcutEntry {
                name,
                location: location_label.to_string(),
                lnk_path: lnk_str.to_string(),
                target_path,
                arguments,
                icon_path,
            })
        }
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = (lnk_path, location_label);
        None
    }
}

fn path_starts_with_dir(candidate_lower: &str, dir_lower: &str) -> bool {
    if candidate_lower == dir_lower {
        return true;
    }
    if dir_lower.ends_with('\\') {
        candidate_lower.starts_with(dir_lower)
    } else if let Some(rest) = candidate_lower.strip_prefix(dir_lower) {
        rest.starts_with('\\')
    } else {
        false
    }
}

fn find_matching_shortcuts(app_name: &str, install_location: Option<&str>) -> Vec<ShortcutEntry> {
    let mut roots: Vec<(PathBuf, &str)> = Vec::new();
    if let Ok(up) = std::env::var("USERPROFILE") {
        roots.push((PathBuf::from(&up).join("Desktop"), "Desktop"));
    }
    if let Ok(pub_dir) = std::env::var("PUBLIC") {
        roots.push((PathBuf::from(&pub_dir).join("Desktop"), "Desktop"));
    }
    if let Ok(appdata) = std::env::var("APPDATA") {
        roots.push((
            PathBuf::from(&appdata).join(r"Microsoft\Windows\Start Menu\Programs"),
            "Start Menu",
        ));
    }
    if let Ok(progdata) = std::env::var("PROGRAMDATA") {
        roots.push((
            PathBuf::from(&progdata).join(r"Microsoft\Windows\Start Menu\Programs"),
            "Start Menu",
        ));
    }

    let name_lower = app_name.trim().to_ascii_lowercase();
    let short_lower = name_lower
        .split(&['(', '['][..])
        .next()
        .unwrap_or(&name_lower)
        .trim()
        .to_string();
    let install_lower = install_location
        .map(|s| {
            s.trim()
                .replace('/', "\\")
                .trim_end_matches('\\')
                .to_ascii_lowercase()
        })
        .filter(|s| !s.is_empty());

    let mut found = Vec::new();
    let mut seen_lnk = HashSet::new();

    for (dir, label) in roots {
        if !dir.is_dir() {
            continue;
        }
        for entry in walkdir::WalkDir::new(&dir)
            .max_depth(3)
            .follow_links(false)
            .into_iter()
            .flatten()
        {
            if !entry.file_type().is_file() {
                continue;
            }
            let p = entry.path();
            if !p
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
            {
                continue;
            }
            let stem_lower = p
                .file_stem()
                .and_then(|s| s.to_str())
                .map(|s| s.to_ascii_lowercase())
                .unwrap_or_default();

            let name_matches = (!short_lower.is_empty() && short_lower.len() >= 3 && stem_lower.contains(&short_lower))
                || (!name_lower.is_empty() && stem_lower.contains(&name_lower));

            if let Some(shortcut) = read_windows_shortcut(p, label) {
                let target_lower = shortcut.target_path.replace('/', "\\").to_ascii_lowercase();
                let target_matches = install_lower
                    .as_ref()
                    .is_some_and(|inst| path_starts_with_dir(&target_lower, inst));
                if name_matches || target_matches {
                    let key = shortcut.lnk_path.to_ascii_lowercase();
                    if seen_lnk.insert(key) {
                        found.push(shortcut);
                    }
                }
            }
        }
    }

    found
}

fn is_cache_folder_name(name: &str) -> bool {
    let lower = name.trim().to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "cache"
            | "caches"
            | "code cache"
            | "gpucache"
            | "cacheddata"
            | "cachedextensionvsixs"
            | "dawncache"
            | "shadercache"
            | "d3dscache"
            | "pipelinecache"
            | "webcache"
            | "crashpad"
            | "crashdumps"
            | "crashes"
            | "crashreportclient"
            | "logs"
            | "temp"
            | "tmp"
    ) || lower.ends_with("cache")
}

fn classify_memory_subkey_label(folder_name: &str) -> (String, String, bool) {
    let lower = folder_name.trim().to_ascii_lowercase();
    if lower.contains("setting") || lower.contains("config") || lower == "user" {
        ("Settings".to_string(), format!("Settings ({})", folder_name), true)
    } else if lower.contains("extension") || lower.contains("plugin") || lower.contains("addon") {
        (
            "Extensions".to_string(),
            format!("Extensions ({})", folder_name),
            true,
        )
    } else if lower.contains("profile") || lower.contains("workspace") {
        (
            "Profiles".to_string(),
            format!("Profiles ({})", folder_name),
            true,
        )
    } else {
        ("Data".to_string(), format!("Data ({})", folder_name), true)
    }
}

fn normalize_path_lower(path: &Path) -> String {
    path.to_string_lossy()
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_ascii_lowercase()
}

fn is_excluded_by(entry_norm: &str, excluded_norm: &[String]) -> bool {
    excluded_norm
        .iter()
        .any(|ex| path_starts_with_dir(entry_norm, ex))
}

/// Computes directory byte size excluding reparsed junctions/symlinks and listed child subtrees.
fn dir_size_excluding_children(path: &Path, excluded_children: &[PathBuf]) -> u64 {
    if excluded_children.is_empty() {
        return dir_size_safe(path);
    }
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

    let excluded_norm: Vec<String> = excluded_children
        .iter()
        .map(|p| normalize_path_lower(p))
        .filter(|s| !s.is_empty())
        .collect();

    let mut total: u64 = 0;
    let walker = walkdir::WalkDir::new(path)
        .follow_links(false)
        .into_iter()
        .filter_entry(|entry| {
            if entry.depth() == 0 {
                return true;
            }
            if entry.path_is_symlink() || is_reparse_point(entry.path()) {
                return false;
            }
            let norm = normalize_path_lower(entry.path());
            !is_excluded_by(&norm, &excluded_norm)
        });

    for entry in walker.flatten() {
        if entry.depth() == 0 {
            continue;
        }
        if entry.file_type().is_file() && !entry.path_is_symlink() {
            if let Ok(m) = entry.metadata() {
                total = total.saturating_add(m.len());
            }
        }
    }
    total
}

fn has_uncovered_entries(path: &Path, excluded_children: &[PathBuf]) -> bool {
    let Ok(entries) = std::fs::read_dir(path) else {
        return false;
    };
    let excluded_norm: Vec<String> = excluded_children
        .iter()
        .map(|p| normalize_path_lower(p))
        .collect();
    for entry in entries.flatten() {
        let p = entry.path();
        if is_reparse_point(&p) {
            continue;
        }
        let norm = normalize_path_lower(&p);
        if !is_excluded_by(&norm, &excluded_norm) {
            return true;
        }
    }
    false
}

fn candidate_folder_names(app_name: &str, publisher: &str) -> Vec<String> {
    let mut names = Vec::new();
    let clean_name = app_name.trim();
    let short_name = clean_name
        .split(&['(', '['][..])
        .next()
        .unwrap_or(clean_name)
        .trim();
    let no_spaces: String = short_name.chars().filter(|c| !c.is_whitespace()).collect();

    for raw in [clean_name, short_name, no_spaces.as_str()] {
        if raw.len() >= 3 && !names.iter().any(|x: &String| x.eq_ignore_ascii_case(raw)) {
            names.push(raw.to_string());
        }
    }
    // Also common stripped forms (e.g. "Visual Studio Code" -> "Code")
    let lower = short_name.to_ascii_lowercase();
    if lower.contains("visual studio code") {
        names.push("Code".to_string());
        names.push(".vscode".to_string());
    } else if lower.contains("google chrome") {
        names.push(r"Google\Chrome".to_string());
    } else if lower.contains("microsoft edge") {
        names.push(r"Microsoft\Edge".to_string());
    } else if lower.contains("mozilla firefox") {
        names.push(r"Mozilla\Firefox".to_string());
    }

    if !publisher.trim().is_empty() && !short_name.is_empty() {
        let pub_short = publisher
            .split(&[',', '('][..])
            .next()
            .unwrap_or(publisher)
            .trim();
        if pub_short.len() >= 3 {
            let pub_app = format!("{}\\{}", pub_short, short_name);
            if !names.iter().any(|x| x.eq_ignore_ascii_case(&pub_app)) {
                names.push(pub_app);
            }
            if no_spaces.len() >= 4 && !no_spaces.eq_ignore_ascii_case(short_name) {
                let pub_nospace = format!("{}\\{}", pub_short, no_spaces);
                if !names.iter().any(|x| x.eq_ignore_ascii_case(&pub_nospace)) {
                    names.push(pub_nospace);
                }
            }
        }
    }

    names
}

#[derive(Debug, Clone, Default)]
pub struct DiscoveryRoots {
    pub appdata: Option<PathBuf>,
    pub localappdata: Option<PathBuf>,
    pub locallow: Option<PathBuf>,
    pub programdata: Option<PathBuf>,
    pub saved_games: Option<PathBuf>,
    pub documents: Vec<PathBuf>,
    pub public_documents: Option<PathBuf>,
    pub steam_userdata_roots: Vec<PathBuf>,
    pub common_files_dirs: Vec<PathBuf>,
}

#[cfg(target_os = "windows")]
fn known_folder_path(folder_id: &windows::core::GUID) -> Option<PathBuf> {
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{SHGetKnownFolderPath, KF_FLAG_DEFAULT};

    unsafe {
        let Ok(pwstr) = SHGetKnownFolderPath(folder_id, KF_FLAG_DEFAULT, None) else {
            return None;
        };
        let s = pwstr.to_string().ok();
        CoTaskMemFree(Some(pwstr.0 as *const std::ffi::c_void));
        s.map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    }
}

fn push_unique_dir(list: &mut Vec<PathBuf>, candidate: PathBuf) {
    if candidate.as_os_str().is_empty() || !candidate.is_dir() {
        return;
    }
    let norm = normalize_path_lower(&candidate);
    if !list.iter().any(|p| normalize_path_lower(p) == norm) {
        list.push(candidate);
    }
}

impl DiscoveryRoots {
    pub fn from_system_env() -> Self {
        let appdata = std::env::var("APPDATA")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from);
        let localappdata = std::env::var("LOCALAPPDATA")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from);
        let programdata = std::env::var("PROGRAMDATA")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from);

        #[cfg(target_os = "windows")]
        let (locallow_kf, saved_games_kf, docs_kf) = {
            use windows::Win32::UI::Shell::{
                FOLDERID_Documents, FOLDERID_LocalAppDataLow, FOLDERID_SavedGames,
            };
            (
                known_folder_path(&FOLDERID_LocalAppDataLow),
                known_folder_path(&FOLDERID_SavedGames),
                known_folder_path(&FOLDERID_Documents),
            )
        };
        #[cfg(not(target_os = "windows"))]
        let (locallow_kf, saved_games_kf, docs_kf): (Option<PathBuf>, Option<PathBuf>, Option<PathBuf>) =
            (None, None, None);

        let locallow = locallow_kf.or_else(|| {
            std::env::var("USERPROFILE")
                .ok()
                .map(|up| PathBuf::from(up).join("AppData").join("LocalLow"))
                .filter(|p| p.is_dir())
        });

        let saved_games = saved_games_kf.or_else(|| {
            std::env::var("USERPROFILE")
                .ok()
                .map(|up| PathBuf::from(up).join("Saved Games"))
                .filter(|p| p.is_dir())
        });

        let mut documents: Vec<PathBuf> = Vec::new();
        if let Some(d) = docs_kf {
            push_unique_dir(&mut documents, d);
        }
        if let Ok(up) = std::env::var("USERPROFILE") {
            push_unique_dir(&mut documents, PathBuf::from(&up).join("Documents"));
        }
        for od_env in ["OneDrive", "OneDriveConsumer", "OneDriveCommercial"] {
            if let Ok(od) = std::env::var(od_env) {
                push_unique_dir(&mut documents, PathBuf::from(&od).join("Documents"));
            }
        }

        let public_documents = std::env::var("PUBLIC")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .map(|p| PathBuf::from(p).join("Documents"))
            .or_else(|| {
                let fallback = PathBuf::from(r"C:\Users\Public\Documents");
                if fallback.is_dir() {
                    Some(fallback)
                } else {
                    None
                }
            });

        let mut steam_userdata_roots: Vec<PathBuf> = Vec::new();
        #[cfg(target_os = "windows")]
        {
            use winreg::enums::*;
            use winreg::RegKey;
            let hkcu = RegKey::predef(HKEY_CURRENT_USER);
            if let Ok(key) = hkcu.open_subkey_with_flags(r"Software\Valve\Steam", KEY_READ) {
                if let Ok(steam_path) = key.get_value::<String, _>("SteamPath") {
                    let clean = steam_path.trim().replace('/', "\\");
                    if !clean.is_empty() {
                        push_unique_dir(&mut steam_userdata_roots, PathBuf::from(clean).join("userdata"));
                    }
                }
            }
        }
        if let Ok(pf86) = std::env::var("ProgramFiles(x86)") {
            push_unique_dir(
                &mut steam_userdata_roots,
                PathBuf::from(pf86).join("Steam").join("userdata"),
            );
        }
        if let Ok(pf) = std::env::var("ProgramFiles") {
            push_unique_dir(
                &mut steam_userdata_roots,
                PathBuf::from(pf).join("Steam").join("userdata"),
            );
        }

        let mut common_files_dirs: Vec<PathBuf> = Vec::new();
        for cf_env in ["CommonProgramFiles", "CommonProgramFiles(x86)"] {
            if let Ok(cf) = std::env::var(cf_env) {
                push_unique_dir(&mut common_files_dirs, PathBuf::from(cf));
            }
        }
        if let Ok(pf) = std::env::var("ProgramFiles") {
            push_unique_dir(&mut common_files_dirs, PathBuf::from(pf).join("Common Files"));
        }
        if let Ok(pf86) = std::env::var("ProgramFiles(x86)") {
            push_unique_dir(&mut common_files_dirs, PathBuf::from(pf86).join("Common Files"));
        }

        Self {
            appdata,
            localappdata,
            locallow,
            programdata,
            saved_games,
            documents,
            public_documents,
            steam_userdata_roots,
            common_files_dirs,
        }
    }
}

fn default_selected_for_confidence(conf: ConfidenceLevel) -> bool {
    !matches!(conf, ConfidenceLevel::Possible)
}

fn process_unreal_saved_subdir(
    saved_dir: &Path,
    root_label: &str,
    cand_label: &str,
    conf: ConfidenceLevel,
    reason_prefix: &str,
    memory_items: &mut Vec<MemorySubItem>,
    cache_paths: &mut Vec<HeavyDirInfo>,
    subkey_counts: &mut HashMap<String, usize>,
) {
    let mut covered: Vec<PathBuf> = Vec::new();
    let entries = match std::fs::read_dir(saved_dir) {
        Ok(e) => e,
        Err(_) => return,
    };
    let sel = default_selected_for_confidence(conf);

    for entry in entries.flatten() {
        let child = entry.path();
        if !child.is_dir() || is_reparse_point(&child) {
            continue;
        }
        let child_name = entry.file_name().to_string_lossy().to_string();
        let lower = child_name.to_ascii_lowercase();
        if is_cache_folder_name(&child_name) {
            covered.push(child.clone());
            cache_paths.push(HeavyDirInfo {
                id: format!(
                    "cache_{}_saved_{}",
                    root_label.to_ascii_lowercase(),
                    super::registry::make_app_id(&child_name)
                ),
                label: format!("Saved/{} ({})", child_name, root_label),
                path: child.to_string_lossy().to_string(),
                size_bytes: dir_size_safe(&child),
                safety: RelocationSafety::Relocatable,
                env_var_name: None,
                description: Some(format!("Unreal {} cache directory", root_label)),
                confidence: Some(conf),
                reason: Some(format!("{} (Unreal Saved/{})", reason_prefix, child_name)),
            });
        } else if lower == "savegames" || lower == "config" {
            covered.push(child.clone());
            let base = if lower == "savegames" {
                "SaveGames".to_string()
            } else {
                "Config".to_string()
            };
            let idx = subkey_counts.entry(base.clone()).or_insert(0);
            *idx += 1;
            let subkey = if *idx == 1 {
                base
            } else {
                format!("{}_{}", child_name, root_label)
            };
            memory_items.push(MemorySubItem {
                subkey,
                label: format!("{}/Saved/{} ({})", cand_label, child_name, root_label),
                path: child.to_string_lossy().to_string(),
                size_bytes: dir_size_safe(&child),
                selected_by_default: sel,
                confidence: Some(conf),
                reason: Some(format!("{} (Unreal Saved/{})", reason_prefix, child_name)),
            });
        }
    }

    if covered.is_empty() || has_uncovered_entries(saved_dir, &covered) {
        let rem = dir_size_excluding_children(saved_dir, &covered);
        if rem > 0 {
            let base = format!("SavedData_{}", root_label);
            let idx = subkey_counts.entry(base.clone()).or_insert(0);
            *idx += 1;
            let subkey = if *idx == 1 {
                base
            } else {
                format!("SavedData_{}_{}", root_label, idx)
            };
            memory_items.push(MemorySubItem {
                subkey,
                label: format!("{}/Saved ({})", cand_label, root_label),
                path: saved_dir.to_string_lossy().to_string(),
                size_bytes: rem,
                selected_by_default: sel,
                confidence: Some(conf),
                reason: Some(format!("{} (Unreal Saved)", reason_prefix)),
            });
        }
    }
}

fn ingest_matched_app_dir(
    candidate_path: &Path,
    root_label: &str,
    cand_label: &str,
    conf: ConfidenceLevel,
    reason: &str,
    memory_items: &mut Vec<MemorySubItem>,
    cache_paths: &mut Vec<HeavyDirInfo>,
    seen_paths: &mut HashSet<String>,
    subkey_counts: &mut HashMap<String, usize>,
) {
    if !candidate_path.is_dir()
        || is_broad_system_root(candidate_path)
        || is_reparse_point(candidate_path)
    {
        return;
    }
    let norm = normalize_path_lower(candidate_path);
    if norm.is_empty() || !seen_paths.insert(norm) {
        return;
    }

    let sel = default_selected_for_confidence(conf);
    let mut covered_children: Vec<PathBuf> = Vec::new();
    if let Ok(entries) = std::fs::read_dir(candidate_path) {
        for entry in entries.flatten() {
            let child = entry.path();
            if !child.is_dir() || is_reparse_point(&child) {
                continue;
            }
            let child_name = entry.file_name().to_string_lossy().to_string();
            let lower_child = child_name.to_ascii_lowercase();
            if is_cache_folder_name(&child_name) {
                covered_children.push(child.clone());
                let sz = dir_size_safe(&child);
                let cache_id = format!(
                    "cache_{}_{}",
                    root_label.to_ascii_lowercase(),
                    super::registry::make_app_id(&child_name)
                );
                cache_paths.push(HeavyDirInfo {
                    id: cache_id,
                    label: format!("{} ({})", child_name, root_label),
                    path: child.to_string_lossy().to_string(),
                    size_bytes: sz,
                    safety: RelocationSafety::Relocatable,
                    env_var_name: None,
                    description: Some(format!("{} cache directory", root_label)),
                    confidence: Some(conf),
                    reason: Some(format!("{} ({})", reason, child_name)),
                });
            } else if lower_child == "saved" {
                covered_children.push(child.clone());
                process_unreal_saved_subdir(
                    &child,
                    root_label,
                    cand_label,
                    conf,
                    reason,
                    memory_items,
                    cache_paths,
                    subkey_counts,
                );
            } else if lower_child.contains("setting")
                || lower_child.contains("config")
                || lower_child.contains("extension")
                || lower_child.contains("profile")
                || lower_child.contains("save")
                || lower_child == "user"
                || lower_child == "data"
            {
                covered_children.push(child.clone());
                let (base_sub, label, _) = classify_memory_subkey_label(&child_name);
                let idx = subkey_counts.entry(base_sub.clone()).or_insert(0);
                *idx += 1;
                let subkey = if *idx == 1 {
                    base_sub
                } else {
                    format!("{}_{}", base_sub, root_label)
                };
                memory_items.push(MemorySubItem {
                    subkey,
                    label: format!("{} [{}]", label, root_label),
                    path: child.to_string_lossy().to_string(),
                    size_bytes: dir_size_safe(&child),
                    selected_by_default: sel,
                    confidence: Some(conf),
                    reason: Some(format!("{} ({})", reason, child_name)),
                });
            }
        }
    }

    if covered_children.is_empty() || has_uncovered_entries(candidate_path, &covered_children) {
        let remaining_bytes = dir_size_excluding_children(candidate_path, &covered_children);
        let base_sub = format!("Data_{}", root_label);
        let idx = subkey_counts.entry(base_sub.clone()).or_insert(0);
        *idx += 1;
        let subkey = if *idx == 1 {
            base_sub
        } else {
            format!("Data_{}_{}", root_label, idx)
        };
        memory_items.push(MemorySubItem {
            subkey,
            label: format!("{} ({})", cand_label, root_label),
            path: candidate_path.to_string_lossy().to_string(),
            size_bytes: remaining_bytes,
            selected_by_default: sel,
            confidence: Some(conf),
            reason: Some(reason.to_string()),
        });
    }
}

#[cfg(test)]
fn scan_appdata_layers_in_roots(
    base_roots: Vec<(&str, PathBuf)>,
    app_name: &str,
    publisher: &str,
    memory_items: &mut Vec<MemorySubItem>,
    cache_paths: &mut Vec<HeavyDirInfo>,
    seen_paths: &mut HashSet<String>,
) {
    let candidates = candidate_folder_names(app_name, publisher);
    let mut subkey_counts: HashMap<String, usize> = HashMap::new();

    for (root_label, root_dir) in base_roots {
        if !root_dir.is_dir() {
            continue;
        }
        for cand in &candidates {
            let candidate_path = root_dir.join(cand);
            let conf = if cand.contains('\\') && !publisher.trim().is_empty() {
                ConfidenceLevel::Confirmed
            } else {
                ConfidenceLevel::Probable
            };
            let reason = format!("AppData {} folder match ({})", root_label, cand);
            ingest_matched_app_dir(
                &candidate_path,
                root_label,
                cand,
                conf,
                &reason,
                memory_items,
                cache_paths,
                seen_paths,
                &mut subkey_counts,
            );
        }
    }
}

fn try_add_memory_dir_with_confidence(
    path: &Path,
    subkey: String,
    label: String,
    conf: ConfidenceLevel,
    reason: String,
    memory_items: &mut Vec<MemorySubItem>,
    seen_paths: &mut HashSet<String>,
) {
    if !path.is_dir() || is_broad_system_root(path) || is_reparse_point(path) {
        return;
    }
    let norm = normalize_path_lower(path);
    if norm.is_empty() || !seen_paths.insert(norm) {
        return;
    }
    let size_bytes = dir_size_safe(path);
    if size_bytes == 0 {
        return;
    }
    memory_items.push(MemorySubItem {
        subkey,
        label,
        path: path.to_string_lossy().to_string(),
        size_bytes,
        selected_by_default: default_selected_for_confidence(conf),
        confidence: Some(conf),
        reason: Some(reason),
    });
}

fn scan_in_folder_game_saves(
    install_location: &Path,
    memory_items: &mut Vec<MemorySubItem>,
    seen_paths: &mut HashSet<String>,
) -> Vec<PathBuf> {
    let mut found_paths = Vec::new();
    if !install_location.is_dir() || is_broad_system_root(install_location) {
        return found_paths;
    }

    let save_dir_names = [
        "storage",
        "save",
        "saves",
        "savedata",
        "profile",
        "profiles",
        "onlinefix",
        "tenoke",
        "steam_settings",
    ];

    let walker = walkdir::WalkDir::new(install_location)
        .max_depth(2)
        .follow_links(false)
        .into_iter()
        .filter_entry(|e| {
            if e.depth() == 0 {
                return true;
            }
            if !e.file_type().is_dir() || e.path_is_symlink() || is_reparse_point(e.path()) {
                return false;
            }
            let name_lower = e.file_name().to_string_lossy().to_ascii_lowercase();
            !matches!(
                name_lower.as_str(),
                "engine" | "node_modules" | "__pycache__" | ".git" | "redist" | "_commonredist"
            ) && !name_lower.ends_with("_data")
        });

    let mut used_subkeys: HashSet<String> = memory_items
        .iter()
        .map(|m| m.subkey.to_ascii_lowercase())
        .collect();

    for entry in walker.flatten() {
        if entry.depth() == 0 || !entry.file_type().is_dir() {
            continue;
        }
        let dir_path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        let lower = name.to_ascii_lowercase();
        if !save_dir_names.contains(&lower.as_str()) {
            continue;
        }
        let size = dir_size_safe(dir_path);
        if size == 0 {
            continue;
        }
        let norm = normalize_path_lower(dir_path);
        if !seen_paths.insert(norm) {
            continue;
        }

        let base_subkey = format!("InFolder_{}", name);
        let mut subkey = base_subkey.clone();
        let mut n = 2usize;
        while !used_subkeys.insert(subkey.to_ascii_lowercase()) {
            subkey = format!("{}_{}", base_subkey, n);
            n += 1;
        }

        let rel_label = dir_path
            .strip_prefix(install_location)
            .map(|r| r.to_string_lossy().to_string())
            .unwrap_or_else(|_| name.clone());

        memory_items.push(MemorySubItem {
            subkey,
            label: format!("In-Folder Save ({})", rel_label),
            path: dir_path.to_string_lossy().to_string(),
            size_bytes: size,
            selected_by_default: true,
            confidence: Some(ConfidenceLevel::Confirmed),
            reason: Some(format!("In-folder save directory ({})", rel_label)),
        });
        found_paths.push(dir_path.to_path_buf());
    }

    found_paths
}

fn is_broad_vendor_dir_name(name_lower: &str) -> bool {
    matches!(
        name_lower,
        "microsoft"
            | "windows"
            | "packages"
            | "temp"
            | "tmp"
            | "cache"
            | "crashdumps"
            | "d3dscache"
            | "squirreltemp"
            | "programs"
            | "common files"
            | "internet explorer"
            | "windows defender"
            | "connecteddevicesplatform"
            | "comms"
            | "diagnostics"
            | "licensing"
            | "assembly"
            | "winsxs"
            | "installer"
            | "nvidia"
            | "nvidia corporation"
            | "amd"
            | "intel"
            | "realtek"
            | "system32"
            | "syswow64"
            | "composer"
            | "npm-cache"
            | "pip"
            | "nuget"
            | "pub"
            | "yarn"
            | "pnpm"
            | "cargo"
            | "rustup"
            | "vcpkg"
            | "go-build"
            | "gradle"
    )
}

fn is_generic_subdir_name(name_lower: &str) -> bool {
    matches!(
        name_lower,
        "files"
            | "cache"
            | "caches"
            | "state"
            | "store"
            | "local"
            | "tools"
            | "config"
            | "settings"
            | "profiles"
            | "plugins"
            | "addons"
            | "themes"
            | "users"
            | "shared"
            | "common"
            | "default"
            | "backup"
            | "updates"
            | "installer"
            | "packages"
            | "modules"
            | "assets"
            | "resources"
            | "public"
            | "locales"
            | "fonts"
            | "images"
            | "icons"
            | "scripts"
            | "templates"
            | "reports"
            | "downloads"
    )
}

fn collect_exact_match_tokens(app_name: &str, extra_aliases: &[String]) -> Vec<String> {
    let mut tokens: Vec<String> = Vec::new();
    let clean_name = app_name.trim();
    let short_name = clean_name
        .split(&['(', '['][..])
        .next()
        .unwrap_or(clean_name)
        .trim();
    let no_spaces: String = short_name.chars().filter(|c| !c.is_whitespace()).collect();
    for t in [clean_name, short_name, no_spaces.as_str()] {
        if t.len() >= 3 && !tokens.iter().any(|x| x.eq_ignore_ascii_case(t)) {
            tokens.push(t.to_ascii_lowercase());
        }
    }
    for alias in extra_aliases {
        let t = alias.trim();
        if t.len() >= 3 && !tokens.iter().any(|x| x.eq_ignore_ascii_case(t)) {
            tokens.push(t.to_ascii_lowercase());
        }
    }
    tokens
}

fn scan_vendor_nested_2level(
    roots_list: &[(&str, PathBuf)],
    match_tokens: &[String],
    is_appdata_style: bool,
    memory_items: &mut Vec<MemorySubItem>,
    cache_paths: &mut Vec<HeavyDirInfo>,
    seen_paths: &mut HashSet<String>,
    subkey_counts: &mut HashMap<String, usize>,
) {
    if match_tokens.is_empty() {
        return;
    }
    for (root_label, root_dir) in roots_list {
        if !root_dir.is_dir() {
            continue;
        }
        let Ok(vendor_entries) = std::fs::read_dir(root_dir) else {
            continue;
        };
        for vendor_ent in vendor_entries.flatten() {
            let vendor_path = vendor_ent.path();
            if !vendor_path.is_dir() || is_reparse_point(&vendor_path) {
                continue;
            }
            let vendor_name = vendor_ent.file_name().to_string_lossy().to_string();
            let vendor_lower = vendor_name.to_ascii_lowercase();
            if is_broad_vendor_dir_name(&vendor_lower) {
                continue;
            }

            let Ok(app_entries) = std::fs::read_dir(&vendor_path) else {
                continue;
            };
            for app_ent in app_entries.flatten() {
                let app_path = app_ent.path();
                if !app_path.is_dir() || is_reparse_point(&app_path) {
                    continue;
                }
                let app_dir_name = app_ent.file_name().to_string_lossy().to_string();
                let app_lower = app_dir_name.to_ascii_lowercase();
                let exact = match_tokens.iter().any(|t| *t == app_lower);
                let fuzzy = !exact
                    && app_lower.len() >= 5
                    && !is_generic_subdir_name(&app_lower)
                    && match_tokens
                        .iter()
                        .any(|t| t.len() >= 5 && (app_lower.contains(t) || t.contains(&app_lower)));
                if !exact && !fuzzy {
                    continue;
                }

                let (conf, reason) = if exact {
                    (
                        ConfidenceLevel::Probable,
                        format!(
                            "2-level vendor folder match ({}\\{} in {})",
                            vendor_name, app_dir_name, root_label
                        ),
                    )
                } else {
                    (
                        ConfidenceLevel::Possible,
                        format!(
                            "Possible 2-level vendor folder match ({}\\{} in {})",
                            vendor_name, app_dir_name, root_label
                        ),
                    )
                };

                let label = format!("{}\\{}", vendor_name, app_dir_name);
                if is_appdata_style {
                    ingest_matched_app_dir(
                        &app_path,
                        root_label,
                        &label,
                        conf,
                        &reason,
                        memory_items,
                        cache_paths,
                        seen_paths,
                        subkey_counts,
                    );
                } else {
                    let idx = subkey_counts.entry(root_label.to_string()).or_insert(0);
                    *idx += 1;
                    let subkey = if *idx == 1 {
                        format!("{}_Vendor", root_label)
                    } else {
                        format!("{}_Vendor_{}", root_label, idx)
                    };
                    try_add_memory_dir_with_confidence(
                        &app_path,
                        subkey,
                        format!("{} ({})", label, root_label),
                        conf,
                        reason,
                        memory_items,
                        seen_paths,
                    );
                }
            }
        }
    }
}

fn scan_windows_integration_dirs(
    roots: &DiscoveryRoots,
    app_name: &str,
    publisher: &str,
    install_location: Option<&Path>,
    match_tokens: &[String],
    memory_items: &mut Vec<MemorySubItem>,
    seen_paths: &mut HashSet<String>,
) {
    // 1. %LOCALAPPDATA%\VirtualStore (UAC redirected writes to Program Files / ProgramData)
    if let Some(ref local) = roots.localappdata {
        let vstore = local.join("VirtualStore");
        if vstore.is_dir() {
            // Mirror relative path from install_location (e.g. C:\Program Files\App -> VirtualStore\Program Files\App)
            if let Some(inst) = install_location {
                let inst_str = inst.to_string_lossy().replace('/', "\\");
                if let Some(rest) = inst_str.get(3..) {
                    let mirrored = vstore.join(rest);
                    try_add_memory_dir_with_confidence(
                        &mirrored,
                        "VirtualStore_Install".to_string(),
                        format!("VirtualStore ({})", rest),
                        ConfidenceLevel::Confirmed,
                        "Windows UAC VirtualStore mirror of install directory".to_string(),
                        memory_items,
                        seen_paths,
                    );
                }
            }
            // Scan VirtualStore\Program Files*, VirtualStore\ProgramData for app/vendor folders
            let vstore_bases = [
                vstore.join("Program Files"),
                vstore.join("Program Files (x86)"),
                vstore.join("ProgramData"),
            ];
            let mut vs_idx = 0usize;
            for base in vstore_bases {
                if !base.is_dir() {
                    continue;
                }
                let Ok(entries) = std::fs::read_dir(&base) else {
                    continue;
                };
                for ent in entries.flatten() {
                    let direct = ent.path();
                    if !direct.is_dir() {
                        continue;
                    }
                    let dir_name = ent.file_name().to_string_lossy().to_string();
                    let dir_lower = dir_name.to_ascii_lowercase();
                    if match_tokens.iter().any(|tok| *tok == dir_lower) {
                        vs_idx += 1;
                        let subkey = if vs_idx == 1 {
                            "VirtualStore".to_string()
                        } else {
                            format!("VirtualStore_{}", vs_idx)
                        };
                        try_add_memory_dir_with_confidence(
                            &direct,
                            subkey,
                            format!("VirtualStore ({})", dir_name),
                            ConfidenceLevel::Probable,
                            "Windows UAC VirtualStore app folder".to_string(),
                            memory_items,
                            seen_paths,
                        );
                    }
                }
            }
        }
    }

    // 2. C:\Program Files\Common Files\<Vendor|App>
    let mut cf_idx = 0usize;
    let candidates = candidate_folder_names(app_name, publisher);
    for cf_dir in &roots.common_files_dirs {
        if !cf_dir.is_dir() {
            continue;
        }
        for cand in &candidates {
            let p = cf_dir.join(cand);
            if p.is_dir() {
                cf_idx += 1;
                try_add_memory_dir_with_confidence(
                    &p,
                    format!("CommonFiles_{}", cf_idx),
                    format!("Common Files ({})", cand),
                    ConfidenceLevel::Probable,
                    "Shared app folder in Program Files\\Common Files".to_string(),
                    memory_items,
                    seen_paths,
                );
            }
        }
        for tok in match_tokens {
            let p = cf_dir.join(tok);
            if p.is_dir() {
                cf_idx += 1;
                try_add_memory_dir_with_confidence(
                    &p,
                    format!("CommonFiles_{}", cf_idx),
                    format!("Common Files ({})", tok),
                    ConfidenceLevel::Probable,
                    "Shared app folder in Program Files\\Common Files".to_string(),
                    memory_items,
                    seen_paths,
                );
            }
        }
        let pub_short = publisher
            .split(&[',', '('][..])
            .next()
            .unwrap_or(publisher)
            .trim();
        let pub_lower = pub_short.to_ascii_lowercase();
        if pub_short.len() >= 4 && !is_broad_vendor_dir_name(&pub_lower) {
            let p = cf_dir.join(pub_short);
            if p.is_dir() {
                cf_idx += 1;
                try_add_memory_dir_with_confidence(
                    &p,
                    format!("CommonFilesVendor_{}", cf_idx),
                    format!("Common Files Vendor ({})", pub_short),
                    ConfidenceLevel::Possible,
                    "Shared vendor folder in Program Files\\Common Files".to_string(),
                    memory_items,
                    seen_paths,
                );
            }
        }
    }
}

pub fn scan_deep_layers_in_roots(
    roots: &DiscoveryRoots,
    app_name: &str,
    publisher: &str,
    install_location: Option<&Path>,
    steam_app_id: Option<&str>,
    memory_items: &mut Vec<MemorySubItem>,
    cache_paths: &mut Vec<HeavyDirInfo>,
    seen_paths: &mut HashSet<String>,
) -> Vec<PathBuf> {
    let mut explicit_reg = Vec::new();
    scan_deep_layers_with_meta(
        roots,
        app_name,
        publisher,
        install_location,
        steam_app_id,
        &[],
        memory_items,
        cache_paths,
        seen_paths,
        &mut explicit_reg,
    )
}

pub fn scan_deep_layers_with_meta(
    roots: &DiscoveryRoots,
    app_name: &str,
    publisher: &str,
    install_location: Option<&Path>,
    steam_app_id: Option<&str>,
    extra_aliases: &[String],
    memory_items: &mut Vec<MemorySubItem>,
    cache_paths: &mut Vec<HeavyDirInfo>,
    seen_paths: &mut HashSet<String>,
    explicit_registry_keys: &mut Vec<(String, String)>,
) -> Vec<PathBuf> {
    let mut subkey_counts: HashMap<String, usize> = HashMap::new();
    let mut effective_publisher = publisher.to_string();

    // 1. Engine-specific metadata discovery from install_location (Unity, Unreal, Electron, Godot)
    if let Some(inst) = install_location {
        // 1a. Unity app.info / globalgamemanagers
        if let Some(unity) = parse_unity_app_info(inst, Some(app_name)) {
            if effective_publisher.trim().is_empty() {
                effective_publisher = unity.company_name.clone();
            }
            if let Some(ref locallow) = roots.locallow {
                let save_dir = locallow.join(&unity.company_name).join(&unity.product_name);
                ingest_matched_app_dir(
                    &save_dir,
                    "LocalLow",
                    &format!("{}\\{}", unity.company_name, unity.product_name),
                    ConfidenceLevel::Confirmed,
                    &format!(
                        "Unity {} ({}\\{})",
                        unity.source, unity.company_name, unity.product_name
                    ),
                    memory_items,
                    cache_paths,
                    seen_paths,
                    &mut subkey_counts,
                );
            }
            explicit_registry_keys.push((
                format!("HKCU\\Software\\{}\\{}", unity.company_name, unity.product_name),
                format!("Unity {} registry key", unity.source),
            ));
        }

        // 1b. Unreal Engine *.uproject / sibling project next to Engine\
        for ue_proj in parse_unreal_project_names(inst) {
            if let Some(ref local) = roots.localappdata {
                let saved_dir = local.join(&ue_proj).join("Saved");
                if saved_dir.is_dir() {
                    let norm = normalize_path_lower(&saved_dir);
                    if seen_paths.insert(norm) {
                        process_unreal_saved_subdir(
                            &saved_dir,
                            "Local",
                            &ue_proj,
                            ConfidenceLevel::Confirmed,
                            &format!("Unreal Engine project ({})", ue_proj),
                            memory_items,
                            cache_paths,
                            &mut subkey_counts,
                        );
                    }
                }
            }
            for doc_dir in &roots.documents {
                let my_games_ue = doc_dir.join("My Games").join(&ue_proj);
                try_add_memory_dir_with_confidence(
                    &my_games_ue,
                    format!("MyGames_UE_{}", super::registry::make_app_id(&ue_proj)),
                    format!("{} (My Games)", ue_proj),
                    ConfidenceLevel::Probable,
                    format!("Unreal Engine My Games folder ({})", ue_proj),
                    memory_items,
                    seen_paths,
                );
            }
        }

        // 1c. Electron / Chromium package.json / app.asar
        if let Some(elec) = parse_electron_app_info(inst) {
            let mut elec_names: Vec<String> = Vec::new();
            if let Some(n) = elec.name {
                elec_names.push(n);
            }
            if let Some(pn) = elec.product_name {
                if !elec_names.iter().any(|x| x.eq_ignore_ascii_case(&pn)) {
                    elec_names.push(pn);
                }
            }
            for en in elec_names {
                if let Some(ref roaming) = roots.appdata {
                    ingest_matched_app_dir(
                        &roaming.join(&en),
                        "Roaming",
                        &en,
                        ConfidenceLevel::Confirmed,
                        &format!("Electron package.json ({})", en),
                        memory_items,
                        cache_paths,
                        seen_paths,
                        &mut subkey_counts,
                    );
                }
                if let Some(ref local) = roots.localappdata {
                    ingest_matched_app_dir(
                        &local.join(&en),
                        "Local",
                        &en,
                        ConfidenceLevel::Confirmed,
                        &format!("Electron package.json ({})", en),
                        memory_items,
                        cache_paths,
                        seen_paths,
                        &mut subkey_counts,
                    );
                }
            }
        }

        // 1d. Godot (*.pck / project.godot)
        if let Some(godot_proj) = detect_godot_project_name(inst) {
            for (lbl, path) in
                super::games_db::godot_save_candidates(app_name, Some(&godot_proj), roots)
            {
                try_add_memory_dir_with_confidence(
                    &path,
                    format!("Godot_{}", super::registry::make_app_id(&lbl)),
                    format!("Godot app_userdata ({})", lbl),
                    ConfidenceLevel::Confirmed,
                    format!("Godot project save directory ({})", lbl),
                    memory_items,
                    seen_paths,
                );
            }
        }
    }

    // 2. Curated offline Games DB (PCGamingWiki / Ludusavi-style)
    for rule in super::games_db::lookup_game_saves(steam_app_id, app_name) {
        for tmpl in rule.save_paths {
            for (root_label, resolved_path) in super::games_db::resolve_save_template(tmpl, roots)
            {
                if !resolved_path.is_dir() {
                    continue;
                }
                let leaf = resolved_path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or(app_name);
                if matches!(root_label, "Roaming" | "Local" | "LocalLow" | "ProgramData") {
                    ingest_matched_app_dir(
                        &resolved_path,
                        root_label,
                        leaf,
                        ConfidenceLevel::Confirmed,
                        "Curated games save database match",
                        memory_items,
                        cache_paths,
                        seen_paths,
                        &mut subkey_counts,
                    );
                } else {
                    try_add_memory_dir_with_confidence(
                        &resolved_path,
                        format!("GamesDB_{}", super::registry::make_app_id(leaf)),
                        format!("{} ({})", leaf, root_label),
                        ConfidenceLevel::Confirmed,
                        "Curated games save database match".to_string(),
                        memory_items,
                        seen_paths,
                    );
                }
            }
        }
        for rk in rule.registry_keys {
            explicit_registry_keys.push((
                rk.to_string(),
                "Curated games database registry key".to_string(),
            ));
        }
    }

    // 3. Direct AppData / ProgramData candidate matches (including PE aliases like `sqlitebrowser`)
    let mut base_roots: Vec<(&str, PathBuf)> = Vec::new();
    if let Some(ref r) = roots.appdata {
        base_roots.push(("Roaming", r.clone()));
    }
    if let Some(ref l) = roots.localappdata {
        base_roots.push(("Local", l.clone()));
    }
    if let Some(ref ll) = roots.locallow {
        base_roots.push(("LocalLow", ll.clone()));
    }
    if let Some(ref pd) = roots.programdata {
        base_roots.push(("ProgramData", pd.clone()));
    }

    let mut direct_candidates = candidate_folder_names(app_name, &effective_publisher);
    for alias in extra_aliases {
        let trimmed = alias.trim();
        if trimmed.len() >= 3
            && !direct_candidates
                .iter()
                .any(|c| c.eq_ignore_ascii_case(trimmed))
        {
            direct_candidates.push(trimmed.to_string());
        }
    }

    for (root_label, root_dir) in &base_roots {
        if !root_dir.is_dir() {
            continue;
        }
        for cand in &direct_candidates {
            let candidate_path = root_dir.join(cand);
            let conf = if cand.contains('\\') && !effective_publisher.trim().is_empty() {
                ConfidenceLevel::Confirmed
            } else {
                ConfidenceLevel::Probable
            };
            let reason = if extra_aliases
                .iter()
                .any(|a| a.eq_ignore_ascii_case(cand))
            {
                format!("PE metadata alias match ({} in {})", cand, root_label)
            } else {
                format!("AppData {} folder match ({})", root_label, cand)
            };
            ingest_matched_app_dir(
                &candidate_path,
                root_label,
                cand,
                conf,
                &reason,
                memory_items,
                cache_paths,
                seen_paths,
                &mut subkey_counts,
            );
        }
    }

    // 4. Windows Saved Games, Documents, My Games, and Public Documents candidate folders
    let mut doc_roots: Vec<(&str, PathBuf)> = Vec::new();
    if let Some(ref sg) = roots.saved_games {
        doc_roots.push(("SavedGames", sg.clone()));
    }
    for doc_dir in &roots.documents {
        doc_roots.push(("Documents", doc_dir.clone()));
        let my_games = doc_dir.join("My Games");
        if my_games.is_dir() {
            doc_roots.push(("MyGames", my_games));
        }
    }
    if let Some(ref pub_docs) = roots.public_documents {
        doc_roots.push(("PublicDocs", pub_docs.clone()));
    }

    let mut doc_idx = 0usize;
    for (root_label, root_dir) in &doc_roots {
        if !root_dir.is_dir() {
            continue;
        }
        for cand in &direct_candidates {
            let candidate_path = root_dir.join(cand);
            doc_idx += 1;
            let subkey = if doc_idx == 1 {
                root_label.to_string()
            } else {
                format!("{}_{}", root_label, doc_idx)
            };
            try_add_memory_dir_with_confidence(
                &candidate_path,
                subkey,
                format!("{} ({})", cand, root_label),
                ConfidenceLevel::Probable,
                format!("{} folder match ({})", root_label, cand),
                memory_items,
                seen_paths,
            );
        }
    }

    // 5. 2-level vendor-nested scan (<Root>\<Vendor>\<App>) across AppData & Documents roots
    let match_tokens = collect_exact_match_tokens(app_name, extra_aliases);
    scan_vendor_nested_2level(
        &base_roots,
        &match_tokens,
        true,
        memory_items,
        cache_paths,
        seen_paths,
        &mut subkey_counts,
    );
    scan_vendor_nested_2level(
        &doc_roots,
        &match_tokens,
        false,
        memory_items,
        cache_paths,
        seen_paths,
        &mut subkey_counts,
    );

    // 6. Windows integration paths (VirtualStore & Program Files\Common Files)
    scan_windows_integration_dirs(
        roots,
        app_name,
        &effective_publisher,
        install_location,
        &match_tokens,
        memory_items,
        seen_paths,
    );

    // 7. Scene / Emulator / Steam userdata save locations keyed by Steam AppID
    if let Some(app_id_num) = steam_app_id.map(str::trim).filter(|s| !s.is_empty()) {
        if let Some(ref roaming) = roots.appdata {
            let roaming_emu_roots = [
                ("GoldbergSaves", "Goldberg SteamEmu Saves", roaming.join("Goldberg SteamEmu Saves").join(app_id_num)),
                ("GSESaves", "GSE Saves", roaming.join("GSE Saves").join(app_id_num)),
                ("FLTSaves", "FLT Saves", roaming.join("FLT").join(app_id_num)),
                ("EmpressSaves", "EMPRESS Saves", roaming.join("EMPRESS").join(app_id_num)),
                ("CodexSaves", "CODEX Saves", roaming.join("Steam").join("CODEX").join(app_id_num)),
                ("OnlineFixSaves", "OnlineFix Saves", roaming.join("OnlineFix").join(app_id_num)),
            ];
            for (sub, lbl, path) in roaming_emu_roots {
                try_add_memory_dir_with_confidence(
                    &path,
                    sub.to_string(),
                    format!("{} ({})", lbl, app_id_num),
                    ConfidenceLevel::Confirmed,
                    format!("Steam AppID {} save directory ({})", app_id_num, lbl),
                    memory_items,
                    seen_paths,
                );
            }
        }

        if let Some(ref pub_docs) = roots.public_documents {
            let mut pub_emu_roots = vec![
                ("PublicCodexSaves", "Public CODEX Saves", pub_docs.join("Steam").join("CODEX").join(app_id_num)),
                ("PublicRuneSaves", "Public RUNE Saves", pub_docs.join("Steam").join("RUNE").join(app_id_num)),
                ("PublicEmpressSaves", "Public EMPRESS Saves", pub_docs.join("EMPRESS").join(app_id_num)),
                ("PublicOnlineFixSaves", "Public OnlineFix Saves", pub_docs.join("OnlineFix").join(app_id_num)),
            ];
            if let Some(pub_root) = pub_docs.parent() {
                pub_emu_roots.push((
                    "PublicEmpressRootSaves",
                    "Public EMPRESS Saves",
                    pub_root.join("EMPRESS").join(app_id_num),
                ));
            }
            for (sub, lbl, path) in pub_emu_roots {
                try_add_memory_dir_with_confidence(
                    &path,
                    sub.to_string(),
                    format!("{} ({})", lbl, app_id_num),
                    ConfidenceLevel::Confirmed,
                    format!("Steam AppID {} save directory ({})", app_id_num, lbl),
                    memory_items,
                    seen_paths,
                );
            }
        }

        for userdata_root in &roots.steam_userdata_roots {
            if let Ok(entries) = std::fs::read_dir(userdata_root) {
                for entry in entries.flatten() {
                    let steam_user_dir = entry.path();
                    if !steam_user_dir.is_dir() || is_reparse_point(&steam_user_dir) {
                        continue;
                    }
                    let steam_id3 = entry.file_name().to_string_lossy().to_string();
                    let save_dir = steam_user_dir.join(app_id_num);
                    try_add_memory_dir_with_confidence(
                        &save_dir,
                        format!("SteamCloudSaves_{}", steam_id3),
                        format!("Steam Userdata {} ({})", steam_id3, app_id_num),
                        ConfidenceLevel::Confirmed,
                        format!("Steam userdata folder for AppID {}", app_id_num),
                        memory_items,
                        seen_paths,
                    );
                }
            }
        }
    }

    if let Some(inst) = install_location {
        scan_in_folder_game_saves(inst, memory_items, seen_paths)
    } else {
        Vec::new()
    }
}

fn match_env_vars_for_target(
    all_env: &[EnvVarEntry],
    app_name: &str,
    install_location: Option<&str>,
    recipe_env_names: &[String],
) -> Vec<EnvVarEntry> {
    let inst_lower = install_location
        .map(|s| {
            s.trim()
                .replace('/', "\\")
                .trim_end_matches('\\')
                .to_ascii_lowercase()
        })
        .filter(|s| !s.is_empty());
    let short_name = app_name
        .split(&['(', '['][..])
        .next()
        .unwrap_or(app_name)
        .trim()
        .to_ascii_lowercase();

    all_env
        .iter()
        .filter_map(|ev| {
            if recipe_env_names
                .iter()
                .any(|n| n.eq_ignore_ascii_case(&ev.name))
            {
                return Some(ev.clone());
            }
            if let Some(ref inst) = inst_lower {
                if ev.name.eq_ignore_ascii_case("PATH") {
                    let scoped = super::registry::filter_matching_path_segments(&ev.value, inst);
                    if !scoped.is_empty() {
                        let mut cloned = ev.clone();
                        cloned.value = scoped;
                        return Some(cloned);
                    }
                    return None;
                }
                let segments = ev.value.split(';');
                for seg in segments {
                    let seg_norm = seg
                        .trim()
                        .trim_matches('"')
                        .replace('/', "\\")
                        .trim_end_matches('\\')
                        .to_ascii_lowercase();
                    if !seg_norm.is_empty() && path_starts_with_dir(&seg_norm, inst) {
                        return Some(ev.clone());
                    }
                }
            }
            if short_name.len() >= 4
                && !super::registry::is_protected_env_var(&ev.name)
                && ev.name.to_ascii_lowercase().contains(&short_name)
            {
                return Some(ev.clone());
            }
            None
        })
        .collect()
}

fn recompute_runtime_and_total(fp: &mut AppFootprint) {
    if let Some(ref inst) = fp.install_location {
        let inst_path = Path::new(inst);
        if inst_path.is_dir() {
            let inst_norm = normalize_path_lower(inst_path);
            let mut excluded_inside_inst: Vec<PathBuf> = Vec::new();
            for m in &fp.memory_items {
                let p_norm = normalize_path_lower(Path::new(&m.path));
                if p_norm != inst_norm && path_starts_with_dir(&p_norm, &inst_norm) {
                    excluded_inside_inst.push(PathBuf::from(&m.path));
                }
            }
            for c in &fp.cache_paths {
                let p_norm = normalize_path_lower(Path::new(&c.path));
                if p_norm != inst_norm && path_starts_with_dir(&p_norm, &inst_norm) {
                    excluded_inside_inst.push(PathBuf::from(&c.path));
                }
            }
            fp.runtime_size_bytes = dir_size_excluding_children(inst_path, &excluded_inside_inst);
            for reloc in &mut fp.relocation_items {
                if reloc.id == format!("{}_install", fp.app_id) {
                    reloc.size_bytes = fp.runtime_size_bytes;
                }
            }
        }
    }
    let mem_bytes: u64 = fp.memory_items.iter().map(|m| m.size_bytes).sum();
    let cache_bytes: u64 = fp.cache_paths.iter().map(|c| c.size_bytes).sum();
    fp.total_size_bytes = fp
        .runtime_size_bytes
        .saturating_add(mem_bytes)
        .saturating_add(cache_bytes);
}

/// Applies `CustomAppEntry` exclusions/additions and user `AppFootprintOverride` edits/additions/exclusions.
pub fn apply_footprint_override(
    fp: &mut AppFootprint,
    custom_app: Option<&CustomAppEntry>,
    override_cfg: Option<&AppFootprintOverride>,
) {
    let mut excluded_norms: HashSet<String> = HashSet::new();
    if let Some(ca) = custom_app {
        for p in &ca.excluded_auto_paths {
            let norm = normalize_path_lower(Path::new(p.trim()));
            if !norm.is_empty() {
                excluded_norms.insert(norm);
            }
        }
    }
    if let Some(ov) = override_cfg {
        for p in &ov.excluded_paths {
            let norm = normalize_path_lower(Path::new(p.trim()));
            if !norm.is_empty() {
                excluded_norms.insert(norm);
            }
        }
    }

    if !excluded_norms.is_empty() {
        fp.memory_items
            .retain(|m| !excluded_norms.contains(&normalize_path_lower(Path::new(&m.path))));
        fp.cache_paths
            .retain(|c| !excluded_norms.contains(&normalize_path_lower(Path::new(&c.path))));
        fp.relocation_items
            .retain(|r| !excluded_norms.contains(&normalize_path_lower(Path::new(&r.path))));
    }

    if let Some(ov) = override_cfg {
        for (subkey, new_path_raw) in &ov.memory_path_edits {
            let new_path = new_path_raw.trim();
            if new_path.is_empty() {
                continue;
            }
            if let Some(item) = fp
                .memory_items
                .iter_mut()
                .find(|m| m.subkey.eq_ignore_ascii_case(subkey.trim()))
            {
                let old_norm = normalize_path_lower(Path::new(&item.path));
                item.path = new_path.to_string();
                item.size_bytes = dir_size_safe(Path::new(new_path));
                for reloc in &mut fp.relocation_items {
                    if normalize_path_lower(Path::new(&reloc.path)) == old_norm {
                        reloc.path = new_path.to_string();
                        reloc.size_bytes = item.size_bytes;
                    }
                }
            }
        }
    }

    let mut custom_layers: Vec<&crate::models::CustomLayerPath> = Vec::new();
    if let Some(ca) = custom_app {
        custom_layers.extend(ca.custom_memory_paths.iter());
    }
    if let Some(ov) = override_cfg {
        custom_layers.extend(ov.custom_paths.iter());
    }

    let mut used_mem_subkeys: HashSet<String> = fp
        .memory_items
        .iter()
        .map(|m| m.subkey.to_ascii_lowercase())
        .collect();
    let mut mem_paths_seen: HashSet<String> = fp
        .memory_items
        .iter()
        .map(|m| normalize_path_lower(Path::new(&m.path)))
        .collect();
    let mut cache_paths_seen: HashSet<String> = fp
        .cache_paths
        .iter()
        .map(|c| normalize_path_lower(Path::new(&c.path)))
        .collect();

    for (idx, layer) in custom_layers.into_iter().enumerate() {
        let trimmed_path = layer.path.trim();
        if trimmed_path.is_empty() {
            continue;
        }
        let path_obj = Path::new(trimmed_path);
        let norm = normalize_path_lower(path_obj);
        if excluded_norms.contains(&norm) {
            continue;
        }
        let label = if layer.label.trim().is_empty() {
            path_obj
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("Custom Path")
                .to_string()
        } else {
            layer.label.trim().to_string()
        };
        let size_bytes = dir_size_safe(path_obj);

        if layer.kind.trim().eq_ignore_ascii_case("cache") {
            if cache_paths_seen.insert(norm) {
                let id = layer
                    .subkey
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .unwrap_or_else(|| {
                        format!(
                            "custom_cache_{}_{}",
                            idx + 1,
                            super::registry::make_app_id(&label)
                        )
                    });
                let info = HeavyDirInfo {
                    id,
                    label,
                    path: trimmed_path.to_string(),
                    size_bytes,
                    safety: RelocationSafety::Relocatable,
                    env_var_name: None,
                    description: Some("User-added cache path".to_string()),
                    confidence: Some(ConfidenceLevel::Confirmed),
                    reason: Some("User-configured cache path".to_string()),
                };
                fp.cache_paths.push(info.clone());
                if !fp
                    .relocation_items
                    .iter()
                    .any(|r| normalize_path_lower(Path::new(&r.path)) == normalize_path_lower(path_obj))
                {
                    fp.relocation_items.push(info);
                }
            }
        } else if mem_paths_seen.insert(norm) {
            let base_subkey = layer
                .subkey
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| {
                    format!("Custom_{}", super::registry::make_app_id(&label))
                });
            let mut subkey = base_subkey.clone();
            let mut suffix = 2usize;
            while !used_mem_subkeys.insert(subkey.to_ascii_lowercase()) {
                subkey = format!("{}_{}", base_subkey, suffix);
                suffix += 1;
            }
            fp.memory_items.push(MemorySubItem {
                subkey,
                label,
                path: trimmed_path.to_string(),
                size_bytes,
                selected_by_default: true,
                confidence: Some(ConfidenceLevel::Confirmed),
                reason: Some("User-configured memory path".to_string()),
            });
        }
    }

    if let Some(ca) = custom_app {
        for raw_key in &ca.extra_registry_keys {
            if let Ok((hive, sub)) = super::registry::split_hive_and_path(raw_key) {
                if !fp
                    .registry_keys
                    .iter()
                    .any(|r| r.hive.eq_ignore_ascii_case(hive) && r.key_path.eq_ignore_ascii_case(&sub))
                {
                    fp.registry_keys.push(RegistryEntry {
                        hive: hive.to_string(),
                        key_path: sub.clone(),
                        value_count: 0,
                        tokenized_path: Some(format!("{}\\{}", hive, sub)),
                        confidence: Some(ConfidenceLevel::Confirmed),
                        reason: Some("User-configured extra registry key".to_string()),
                    });
                }
            }
        }
        if !ca.extra_env_vars.is_empty() {
            let all_env = super::registry::read_env_vars();
            for ev_name in &ca.extra_env_vars {
                let trimmed = ev_name.trim();
                if trimmed.is_empty() {
                    continue;
                }
                for ev in all_env
                    .iter()
                    .filter(|e| e.name.eq_ignore_ascii_case(trimmed))
                {
                    if !fp
                        .env_vars
                        .iter()
                        .any(|e| e.scope == ev.scope && e.name.eq_ignore_ascii_case(&ev.name))
                    {
                        fp.env_vars.push(ev.clone());
                    }
                }
            }
        }
    }

    recompute_runtime_and_total(fp);
}

#[derive(Debug, Clone, Default)]
pub struct PeVersionMeta {
    pub product_name: Option<String>,
    pub company_name: Option<String>,
    pub file_version: Option<String>,
    pub internal_name: Option<String>,
    pub original_filename: Option<String>,
    pub file_description: Option<String>,
}

/// Extracts folder/registry alias names from PE version metadata and executable filename
/// (e.g. `sqlitebrowser` from `InternalName`/`OriginalFilename` for `DB Browser for SQLite`).
pub fn extract_pe_alias_names(pe: &PeVersionMeta, exe_path: Option<&Path>) -> Vec<String> {
    let mut aliases: Vec<String> = Vec::new();
    let is_generic = |s: &str| {
        let lower = s.trim().to_ascii_lowercase();
        lower.len() < 3
            || matches!(
                lower.as_str(),
                "setup"
                    | "install"
                    | "installer"
                    | "uninstall"
                    | "unins000"
                    | "launcher"
                    | "bootstrapper"
                    | "main"
                    | "app"
                    | "client"
                    | "game"
                    | "updater"
                    | "update"
                    | "unityplayer"
            )
    };
    let mut push_alias = |raw: &str| {
        let mut s = raw.trim().to_string();
        for ext in [".exe", ".dll", ".EXE", ".DLL"] {
            if let Some(stripped) = s.strip_suffix(ext) {
                s = stripped.trim().to_string();
                break;
            }
        }
        if !is_generic(&s) && !aliases.iter().any(|x| x.eq_ignore_ascii_case(&s)) {
            aliases.push(s);
        }
    };

    if let Some(ref v) = pe.internal_name {
        push_alias(v);
    }
    if let Some(ref v) = pe.original_filename {
        push_alias(v);
    }
    if let Some(ref v) = pe.product_name {
        push_alias(v);
    }
    if let Some(ref v) = pe.file_description {
        if v.len() <= 45 {
            push_alias(v);
        }
    }
    if let Some(ep) = exe_path {
        if let Some(stem) = ep.file_stem().and_then(|s| s.to_str()) {
            push_alias(stem);
        }
    }
    aliases
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnityAppInfo {
    pub company_name: String,
    pub product_name: String,
    pub source: &'static str,
}

fn is_valid_unity_meta_str(raw: &str) -> bool {
    let s = raw.trim();
    if s.len() < 2 || s.len() > 100 {
        return false;
    }
    if s.chars().any(|c| {
        c.is_control()
            || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
    }) {
        return false;
    }
    let lower = s.to_ascii_lowercase();
    !lower.ends_with(".dll")
        && !lower.ends_with(".exe")
        && !lower.ends_with(".asset")
        && !lower.ends_with(".shader")
        && !lower.ends_with(".cginc")
        && !lower.ends_with(".png")
        && !lower.ends_with(".json")
        && !lower.ends_with(".xml")
}

fn normalize_alnum_lower(raw: &str) -> String {
    raw.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

fn parse_unity_globalgamemanagers(path: &Path, hint_norm: &str) -> Option<UnityAppInfo> {
    use std::io::Read;
    let file = std::fs::File::open(path).ok()?;
    let mut buf = Vec::new();
    file.take(4 * 1024 * 1024).read_to_end(&mut buf).ok()?;
    if buf.len() < 32 {
        return None;
    }

    let read_aligned_str = |offset: usize| -> Option<(String, usize)> {
        if offset + 4 > buf.len() {
            return None;
        }
        let len = u32::from_le_bytes([buf[offset], buf[offset + 1], buf[offset + 2], buf[offset + 3]]) as usize;
        if !(2..=80).contains(&len) || offset + 4 + len > buf.len() {
            return None;
        }
        let s = std::str::from_utf8(&buf[offset + 4..offset + 4 + len]).ok()?;
        if !is_valid_unity_meta_str(s) {
            return None;
        }
        let pad = (4 - (len % 4)) % 4;
        let next = offset + 4 + len + pad;
        if next > buf.len() {
            return None;
        }
        // Verify padding bytes are zeroed
        if buf[offset + 4 + len..next].iter().any(|&b| b != 0) {
            return None;
        }
        Some((s.trim().to_string(), next))
    };

    let mut fallback_pair: Option<UnityAppInfo> = None;
    let mut i = 0usize;
    while i + 16 < buf.len() {
        if let Some((company, next_off)) = read_aligned_str(i) {
            if let Some((product, _)) = read_aligned_str(next_off) {
                if !company.eq_ignore_ascii_case(&product) && !company.starts_with("Unity") {
                    let prod_norm = normalize_alnum_lower(&product);
                    if !hint_norm.is_empty() && prod_norm == hint_norm {
                        return Some(UnityAppInfo {
                            company_name: company,
                            product_name: product,
                            source: "globalgamemanagers",
                        });
                    }
                    if fallback_pair.is_none()
                        && company != "DefaultCompany"
                        && !hint_norm.is_empty()
                        && (prod_norm.contains(hint_norm) || hint_norm.contains(&prod_norm))
                        && prod_norm.len() >= 4
                    {
                        fallback_pair = Some(UnityAppInfo {
                            company_name: company,
                            product_name: product,
                            source: "globalgamemanagers",
                        });
                    }
                }
            }
        }
        i += 4;
    }
    fallback_pair
}

/// Parses Unity `<Game>_Data\app.info` (2 lines: CompanyName, ProductName) with fallback
/// to `<Game>_Data\globalgamemanagers`.
pub fn parse_unity_app_info(install_dir: &Path, app_name_hint: Option<&str>) -> Option<UnityAppInfo> {
    if !install_dir.is_dir() {
        return None;
    }
    let mut data_dirs: Vec<PathBuf> = Vec::new();
    if install_dir
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.to_ascii_lowercase().ends_with("_data"))
    {
        data_dirs.push(install_dir.to_path_buf());
    }
    for entry in walkdir::WalkDir::new(install_dir)
        .max_depth(2)
        .follow_links(false)
        .into_iter()
        .flatten()
    {
        if entry.file_type().is_dir()
            && entry
                .file_name()
                .to_string_lossy()
                .to_ascii_lowercase()
                .ends_with("_data")
        {
            data_dirs.push(entry.path().to_path_buf());
        }
    }

    for data_dir in &data_dirs {
        let app_info_path = data_dir.join("app.info");
        if app_info_path.is_file() {
            if let Ok(raw) = std::fs::read_to_string(&app_info_path) {
                let clean = raw.trim_start_matches('\u{feff}');
                let lines: Vec<String> = clean
                    .lines()
                    .map(|l| l.trim().to_string())
                    .filter(|l| !l.is_empty())
                    .collect();
                if lines.len() >= 2
                    && is_valid_unity_meta_str(&lines[0])
                    && is_valid_unity_meta_str(&lines[1])
                {
                    return Some(UnityAppInfo {
                        company_name: lines[0].clone(),
                        product_name: lines[1].clone(),
                        source: "app.info",
                    });
                }
            }
        }
    }

    let data_stem = data_dirs.first().and_then(|d| {
        d.file_name()
            .and_then(|n| n.to_str())
            .and_then(|s| s.strip_suffix("_Data").or_else(|| s.strip_suffix("_data")))
    });
    let hint_norm = app_name_hint
        .or(data_stem)
        .map(normalize_alnum_lower)
        .unwrap_or_default();

    for data_dir in &data_dirs {
        let ggm = data_dir.join("globalgamemanagers");
        if ggm.is_file() {
            if let Some(info) = parse_unity_globalgamemanagers(&ggm, &hint_norm) {
                return Some(info);
            }
        }
    }
    None
}

/// Parses Unreal Engine project names from `*.uproject`, folders next to `Engine\`,
/// `DefaultGame.ini`, or `*-Win64-Shipping.exe` executables.
pub fn parse_unreal_project_names(install_dir: &Path) -> Vec<String> {
    let mut projects: Vec<String> = Vec::new();
    let mut push_proj = |raw: &str| {
        let s = raw.trim();
        if s.len() >= 2
            && !s.eq_ignore_ascii_case("engine")
            && !projects.iter().any(|p| p.eq_ignore_ascii_case(s))
        {
            projects.push(s.to_string());
        }
    };

    if !install_dir.is_dir() {
        return projects;
    }

    let has_engine_dir = install_dir.join("Engine").is_dir();
    if let Ok(entries) = std::fs::read_dir(install_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            let lower = name.to_ascii_lowercase();
            if p.is_file() && lower.ends_with(".uproject") {
                if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
                    push_proj(stem);
                }
            } else if p.is_dir()
                && has_engine_dir
                && !matches!(
                    lower.as_str(),
                    "engine" | "redist" | "_commonredist" | "directx" | "dotnet" | ".egstore"
                )
            {
                if p.join("Content").is_dir()
                    || p.join("Config").is_dir()
                    || p.join("Binaries").is_dir()
                    || p.join("Saved").is_dir()
                {
                    push_proj(&name);
                }
                let default_game_ini = p.join("Config").join("DefaultGame.ini");
                if default_game_ini.is_file() {
                    if let Ok(txt) = std::fs::read_to_string(&default_game_ini) {
                        for line in txt.lines() {
                            if let Some((k, v)) = line.split_once('=') {
                                if k.trim().eq_ignore_ascii_case("ProjectName") {
                                    push_proj(v.trim());
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    for entry in walkdir::WalkDir::new(install_dir)
        .max_depth(3)
        .follow_links(false)
        .into_iter()
        .flatten()
    {
        let p = entry.path();
        if entry.file_type().is_file() {
            let fname = entry.file_name().to_string_lossy();
            let lower = fname.to_ascii_lowercase();
            if lower.ends_with(".uproject") {
                if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
                    push_proj(stem);
                }
            } else if lower.ends_with("-win64-shipping.exe") {
                push_proj(&fname[..fname.len() - "-Win64-Shipping.exe".len()]);
            } else if lower.ends_with("-win32-shipping.exe") {
                push_proj(&fname[..fname.len() - "-Win32-Shipping.exe".len()]);
            }
        }
    }

    projects
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ElectronAppInfo {
    pub name: Option<String>,
    pub product_name: Option<String>,
    pub is_electron: bool,
}

fn parse_electron_package_json_bytes(bytes: &[u8]) -> Option<ElectronAppInfo> {
    let val: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    let name = val
        .get("name")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let product_name = val
        .get("productName")
        .or_else(|| val.get("build").and_then(|b| b.get("productName")))
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    if name.is_none() && product_name.is_none() {
        return None;
    }
    Some(ElectronAppInfo {
        name,
        product_name,
        is_electron: true,
    })
}

fn read_package_json_from_asar(asar_path: &Path) -> Option<ElectronAppInfo> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = std::fs::File::open(asar_path).ok()?;
    let mut hdr_prefix = [0u8; 16];
    file.read_exact(&mut hdr_prefix).ok()?;

    let header_size = u32::from_le_bytes([hdr_prefix[4], hdr_prefix[5], hdr_prefix[6], hdr_prefix[7]]) as usize;
    let json_len = u32::from_le_bytes([hdr_prefix[12], hdr_prefix[13], hdr_prefix[14], hdr_prefix[15]]) as usize;
    if json_len == 0 || json_len > 8 * 1024 * 1024 || header_size < json_len + 8 {
        return None;
    }

    let mut json_buf = vec![0u8; json_len];
    file.read_exact(&mut json_buf).ok()?;
    let index: serde_json::Value = serde_json::from_slice(&json_buf).ok()?;
    let pkg_entry = index.get("files")?.get("package.json")?;
    let size = pkg_entry.get("size")?.as_u64()? as usize;
    if size == 0 || size > 1024 * 1024 {
        return None;
    }
    let offset_u64 = match pkg_entry.get("offset")? {
        serde_json::Value::String(s) => s.trim().parse::<u64>().ok()?,
        serde_json::Value::Number(n) => n.as_u64()?,
        _ => return None,
    };
    let data_start = 8u64.saturating_add(header_size as u64);
    file.seek(SeekFrom::Start(data_start.saturating_add(offset_u64)))
        .ok()?;
    let mut pkg_bytes = vec![0u8; size];
    file.read_exact(&mut pkg_bytes).ok()?;
    parse_electron_package_json_bytes(&pkg_bytes)
}

/// Parses Electron/Chromium app metadata from `resources\app\package.json` or `resources\app.asar`.
pub fn parse_electron_app_info(install_dir: &Path) -> Option<ElectronAppInfo> {
    if !install_dir.is_dir() {
        return None;
    }
    let pkg_candidates = [
        install_dir.join("resources").join("app").join("package.json"),
        install_dir
            .join("resources")
            .join("app.asar.unpacked")
            .join("package.json"),
    ];
    for p in pkg_candidates {
        if p.is_file() {
            if let Ok(bytes) = std::fs::read(&p) {
                if let Some(info) = parse_electron_package_json_bytes(&bytes) {
                    return Some(info);
                }
            }
        }
    }
    let asar_path = install_dir.join("resources").join("app.asar");
    if asar_path.is_file() {
        if let Some(info) = read_package_json_from_asar(&asar_path) {
            return Some(info);
        }
        return Some(ElectronAppInfo {
            name: None,
            product_name: None,
            is_electron: true,
        });
    }
    if install_dir.join("resources").join("electron.asar").is_file()
        || install_dir.join("chrome_100_percent.pak").is_file()
    {
        return Some(ElectronAppInfo {
            name: None,
            product_name: None,
            is_electron: true,
        });
    }
    None
}

pub fn detect_godot_project_name(install_dir: &Path) -> Option<String> {
    if !install_dir.is_dir() {
        return None;
    }
    let godot_cfg = install_dir.join("project.godot");
    if godot_cfg.is_file() {
        if let Ok(txt) = std::fs::read_to_string(&godot_cfg) {
            for line in txt.lines() {
                let trimmed = line.trim();
                if let Some(rest) = trimmed.strip_prefix("config/name=") {
                    let clean = rest.trim().trim_matches('"').trim();
                    if !clean.is_empty() {
                        return Some(clean.to_string());
                    }
                }
            }
        }
    }
    if let Ok(entries) = std::fs::read_dir(install_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_file()
                && p.extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("pck"))
            {
                if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
                    return Some(stem.to_string());
                }
            }
        }
    }
    None
}

fn clean_pe_string(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_matches('\0').trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower == "todo"
        || lower == "bootstrappackagedgame"
        || lower == "<productname>"
        || lower == "<companyname>"
    {
        return None;
    }
    Some(trimmed.to_string())
}

#[cfg(target_os = "windows")]
pub fn read_pe_version_info(exe_path: &Path) -> PeVersionMeta {
    use std::ffi::c_void;

    #[link(name = "version")]
    extern "system" {
        fn GetFileVersionInfoSizeW(lptstrfilename: *const u16, lpdwhandle: *mut u32) -> u32;
        fn GetFileVersionInfoW(
            lptstrfilename: *const u16,
            dwhandle: u32,
            dwlen: u32,
            lpdata: *mut c_void,
        ) -> i32;
        fn VerQueryValueW(
            pblock: *const c_void,
            lpsubblock: *const u16,
            lplpbuffer: *mut *mut c_void,
            pulen: *mut u32,
        ) -> i32;
    }

    unsafe fn query_str(block: *const c_void, subblock: &str) -> Option<String> {
        let wide: Vec<u16> = subblock.encode_utf16().chain(std::iter::once(0)).collect();
        let mut ptr: *mut c_void = std::ptr::null_mut();
        let mut len: u32 = 0;
        if VerQueryValueW(block, wide.as_ptr(), &mut ptr, &mut len) == 0 || ptr.is_null() || len == 0 {
            return None;
        }
        let slice = std::slice::from_raw_parts(ptr as *const u16, len as usize);
        let end = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
        clean_pe_string(&String::from_utf16_lossy(&slice[..end]))
    }

    if !exe_path.is_file() {
        return PeVersionMeta::default();
    }

    let wide_path: Vec<u16> = exe_path
        .to_string_lossy()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();

    unsafe {
        let mut handle: u32 = 0;
        let size = GetFileVersionInfoSizeW(wide_path.as_ptr(), &mut handle);
        if size == 0 {
            return PeVersionMeta::default();
        }
        let mut buf = vec![0u8; size as usize];
        if GetFileVersionInfoW(
            wide_path.as_ptr(),
            handle,
            size,
            buf.as_mut_ptr() as *mut c_void,
        ) == 0
        {
            return PeVersionMeta::default();
        }

        let block = buf.as_ptr() as *const c_void;
        let mut prefixes: Vec<String> = Vec::new();

        let trans_sub: Vec<u16> = r"\VarFileInfo\Translation"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let mut trans_ptr: *mut c_void = std::ptr::null_mut();
        let mut trans_len: u32 = 0;
        if VerQueryValueW(block, trans_sub.as_ptr(), &mut trans_ptr, &mut trans_len) != 0
            && !trans_ptr.is_null()
            && trans_len >= 4
        {
            let count = (trans_len as usize) / 4;
            let pairs = std::slice::from_raw_parts(trans_ptr as *const [u16; 2], count);
            for [lang, cp] in pairs {
                prefixes.push(format!(r"\StringFileInfo\{:04X}{:04X}", lang, cp));
            }
        }
        for fallback in ["040904B0", "040904E4", "000004B0"] {
            let p = format!(r"\StringFileInfo\{}", fallback);
            if !prefixes.iter().any(|x| x.eq_ignore_ascii_case(&p)) {
                prefixes.push(p);
            }
        }

        let mut meta = PeVersionMeta::default();
        for prefix in &prefixes {
            if meta.product_name.is_none() {
                meta.product_name = query_str(block, &format!(r"{}\ProductName", prefix));
            }
            if meta.company_name.is_none() {
                meta.company_name = query_str(block, &format!(r"{}\CompanyName", prefix));
            }
            if meta.file_version.is_none() {
                meta.file_version = query_str(block, &format!(r"{}\FileVersion", prefix));
            }
            if meta.internal_name.is_none() {
                meta.internal_name = query_str(block, &format!(r"{}\InternalName", prefix));
            }
            if meta.original_filename.is_none() {
                meta.original_filename = query_str(block, &format!(r"{}\OriginalFilename", prefix));
            }
            if meta.file_description.is_none() {
                meta.file_description = query_str(block, &format!(r"{}\FileDescription", prefix));
            }
        }
        meta
    }
}

#[cfg(not(target_os = "windows"))]
pub fn read_pe_version_info(_exe_path: &Path) -> PeVersionMeta {
    PeVersionMeta::default()
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GameFingerprint {
    pub steam_app_id: Option<String>,
    pub engine_hint: Option<String>,
    pub is_game: bool,
}

fn parse_numeric_appid(raw: &str) -> Option<String> {
    let digits: String = raw
        .trim()
        .trim_matches('"')
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    if digits.len() >= 2 && digits != "0" {
        Some(digits)
    } else {
        None
    }
}

fn parse_appid_from_ini(content: &str) -> Option<String> {
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with(';') || trimmed.starts_with('[') {
            continue;
        }
        if let Some((k, v)) = trimmed.split_once('=') {
            let key_lower = k.trim().to_ascii_lowercase();
            if matches!(
                key_lower.as_str(),
                "appid" | "steamappid" | "gameid" | "steam_appid" | "app_id"
            ) {
                let val_no_comment = v.split([';', '#']).next().unwrap_or(v).trim();
                if let Some(id) = parse_numeric_appid(val_no_comment) {
                    return Some(id);
                }
            }
        }
    }
    None
}

/// Inspects an install directory (and selected exe list) for Steam AppID, emulator INIs, and Unreal/Unity markers.
pub fn parse_game_fingerprints(install_dir: &Path, detected_exes: &[String]) -> GameFingerprint {
    let mut steam_app_id: Option<String> = None;
    let mut engine_hint: Option<String> = None;
    let mut has_steam_dll = false;
    let mut has_unreal = false;
    let mut has_unity = false;

    for exe in detected_exes {
        if exe.to_ascii_lowercase().contains("shipping") {
            has_unreal = true;
        }
    }

    let walker = walkdir::WalkDir::new(install_dir)
        .max_depth(3)
        .follow_links(false)
        .into_iter()
        .filter_entry(|e| !e.path_is_symlink() && !is_reparse_point(e.path()));

    for entry in walker.flatten() {
        let p = entry.path();
        let name_lower = entry.file_name().to_string_lossy().to_ascii_lowercase();

        if entry.file_type().is_dir() {
            if name_lower == "steam_settings" {
                engine_hint.get_or_insert_with(|| "goldberg".to_string());
            } else if name_lower.ends_with("_data") && p.join("Managed").is_dir() {
                has_unity = true;
            } else if name_lower == "binaries"
                && p.parent()
                    .and_then(|pr| pr.file_name())
                    .is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case("engine"))
            {
                has_unreal = true;
            }
            continue;
        }

        if !entry.file_type().is_file() {
            continue;
        }

        match name_lower.as_str() {
            "steam_appid.txt" => {
                if steam_app_id.is_none() {
                    if let Ok(txt) = std::fs::read_to_string(p) {
                        if let Some(first_tok) = txt.split_whitespace().next() {
                            steam_app_id = parse_numeric_appid(first_tok);
                        }
                    }
                }
                if p.parent()
                    .and_then(|pr| pr.file_name())
                    .is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case("steam_settings"))
                {
                    engine_hint = Some("goldberg".to_string());
                }
                has_steam_dll = true;
            }
            "steam_emu.ini" => {
                if let Ok(txt) = std::fs::read_to_string(p) {
                    if steam_app_id.is_none() {
                        steam_app_id = parse_appid_from_ini(&txt);
                    }
                    let txt_lower = txt.to_ascii_lowercase();
                    if txt_lower.contains("codex") {
                        engine_hint.get_or_insert_with(|| "codex".to_string());
                    } else if txt_lower.contains("goldberg") {
                        engine_hint.get_or_insert_with(|| "goldberg".to_string());
                    } else {
                        engine_hint.get_or_insert_with(|| "steam".to_string());
                    }
                }
            }
            "rune.ini" => {
                engine_hint = Some("rune".to_string());
                if steam_app_id.is_none() {
                    if let Ok(txt) = std::fs::read_to_string(p) {
                        steam_app_id = parse_appid_from_ini(&txt);
                    }
                }
            }
            "codex.ini" => {
                engine_hint = Some("codex".to_string());
                if steam_app_id.is_none() {
                    if let Ok(txt) = std::fs::read_to_string(p) {
                        steam_app_id = parse_appid_from_ini(&txt);
                    }
                }
            }
            "tenoke.ini" => {
                engine_hint = Some("tenoke".to_string());
                if steam_app_id.is_none() {
                    if let Ok(txt) = std::fs::read_to_string(p) {
                        steam_app_id = parse_appid_from_ini(&txt);
                    }
                }
            }
            "empress.ini" | "emp.dll" => {
                engine_hint = Some("empress".to_string());
                if name_lower == "empress.ini" && steam_app_id.is_none() {
                    if let Ok(txt) = std::fs::read_to_string(p) {
                        steam_app_id = parse_appid_from_ini(&txt);
                    }
                }
            }
            "onlinefix.ini" | "onlinefix64.dll" => {
                engine_hint = Some("onlinefix".to_string());
                if name_lower == "onlinefix.ini" && steam_app_id.is_none() {
                    if let Ok(txt) = std::fs::read_to_string(p) {
                        steam_app_id = parse_appid_from_ini(&txt);
                    }
                }
            }
            "flt.ini" => {
                engine_hint = Some("flt".to_string());
                if steam_app_id.is_none() {
                    if let Ok(txt) = std::fs::read_to_string(p) {
                        steam_app_id = parse_appid_from_ini(&txt);
                    }
                }
            }
            "coldclientloader.ini" => {
                engine_hint.get_or_insert_with(|| "goldberg".to_string());
            }
            "unityplayer.dll" | "gameassembly.dll" => {
                has_unity = true;
            }
            "steam_api64.dll" | "steam_api.dll" => {
                has_steam_dll = true;
            }
            _ => {}
        }
    }

    if engine_hint.is_none() {
        if has_unreal {
            engine_hint = Some("unreal".to_string());
        } else if has_unity {
            engine_hint = Some("unity".to_string());
        } else if has_steam_dll || steam_app_id.is_some() {
            engine_hint = Some("steam".to_string());
        } else {
            engine_hint = Some("portable".to_string());
        }
    }

    let inst_lower = normalize_path_lower(install_dir);
    let is_game = steam_app_id.is_some()
        || has_unreal
        || has_unity
        || has_steam_dll
        || inst_lower.contains(r"\games\")
        || inst_lower.contains(r"\steamapps\")
        || matches!(
            engine_hint.as_deref(),
            Some("steam" | "goldberg" | "codex" | "rune" | "empress" | "tenoke" | "flt" | "onlinefix" | "unreal" | "unity")
        );

    GameFingerprint {
        steam_app_id,
        engine_hint,
        is_game,
    }
}

fn is_helper_or_installer_exe(exe_path: &Path) -> bool {
    let fname = exe_path
        .file_name()
        .and_then(|n| n.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    fname.starts_with("unins")
        || fname.contains("uninstall")
        || fname.starts_with("setup")
        || fname.contains("redist")
        || fname.starts_with("crash")
        || fname.starts_with("dxweb")
        || fname.starts_with("vcredist")
        || fname.starts_with("vc_redist")
        || fname.starts_with("ue4prereq")
        || fname.starts_with("ueprereq")
        || fname.starts_with("easyanticheat")
        || fname.starts_with("battleye")
}

pub(crate) fn resolve_install_root_from_exe(exe_path: &Path) -> PathBuf {
    let parent = exe_path
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));

    // Unreal games place their shipping executable at `<GameRoot>\<Project>\Binaries\Win64\Game-Win64-Shipping.exe`
    // or `<GameRoot>\Binaries\Win64\...`. Step up cleanly only when game root markers exist.
    let p_name = parent
        .file_name()
        .and_then(|n| n.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    if matches!(p_name.as_str(), "win64" | "win32" | "x64" | "x86") {
        if let Some(binaries_dir) = parent.parent() {
            if binaries_dir
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.eq_ignore_ascii_case("binaries"))
            {
                if let Some(project_dir) = binaries_dir.parent() {
                    if !is_broad_system_root(project_dir) {
                        if let Some(outer_root) = project_dir.parent() {
                            if !is_broad_system_root(outer_root)
                                && (outer_root.join("Engine").is_dir()
                                    || outer_root.join("steam_appid.txt").is_file())
                            {
                                return outer_root.to_path_buf();
                            }
                        }
                        return project_dir.to_path_buf();
                    }
                }
            }
        }
    }

    parent
}

fn scan_exes_in_dir(dir: &Path) -> Vec<PathBuf> {
    let mut primary_candidates: Vec<(PathBuf, usize, u64)> = Vec::new();
    let mut fallback_candidates: Vec<(PathBuf, usize, u64)> = Vec::new();

    for entry in walkdir::WalkDir::new(dir)
        .max_depth(3)
        .follow_links(false)
        .into_iter()
        .flatten()
    {
        if !entry.file_type().is_file() {
            continue;
        }
        let p = entry.path();
        if !p
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
        {
            continue;
        }
        let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
        if is_helper_or_installer_exe(p) {
            fallback_candidates.push((p.to_path_buf(), entry.depth(), size));
        } else {
            primary_candidates.push((p.to_path_buf(), entry.depth(), size));
        }
    }

    let mut chosen = if primary_candidates.is_empty() {
        fallback_candidates
    } else {
        primary_candidates
    };

    let dir_name_lower = dir
        .file_name()
        .and_then(|n| n.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    chosen.sort_by(|(pa, da, sa), (pb, db, sb)| {
        let score = |p: &Path, depth: usize, size: u64| -> (i64, u64) {
            let stem = p
                .file_stem()
                .and_then(|n| n.to_str())
                .map(|s| s.to_ascii_lowercase())
                .unwrap_or_default();
            let mut s_val: i64 = 0;
            if !dir_name_lower.is_empty()
                && (stem == dir_name_lower || dir_name_lower.contains(&stem) || stem.contains(&dir_name_lower))
            {
                s_val += 1000;
            }
            if stem.contains("shipping") {
                s_val += 500;
            }
            if depth <= 1 {
                s_val += 250;
            }
            (s_val, size)
        };
        score(pb, *db, *sb).cmp(&score(pa, *da, *sa))
    });

    chosen.into_iter().map(|(p, _, _)| p).collect()
}

pub fn probe_custom_app_source_with_roots(
    source_path: &str,
    roots: &DiscoveryRoots,
) -> Result<CustomAppProbeResult, String> {
    let trimmed = source_path.trim().trim_matches('"');
    if trimmed.is_empty() {
        return Err("Source path cannot be empty.".to_string());
    }
    let path = Path::new(trimmed);
    if !path.exists() {
        return Err(format!("Selected path does not exist: {}", trimmed));
    }

    let (install_dir, mut detected_exe_paths, primary_exe) = if path.is_file() {
        if !path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
        {
            return Err(format!(
                "Selected file '{}' must be an executable (.exe) or choose its folder.",
                trimmed
            ));
        }
        let root_dir = resolve_install_root_from_exe(path);
        let mut exes = scan_exes_in_dir(&root_dir);
        let primary_norm = normalize_path_lower(path);
        exes.retain(|p| normalize_path_lower(p) != primary_norm);
        exes.insert(0, path.to_path_buf());
        (root_dir, exes, path.to_path_buf())
    } else if path.is_dir() {
        let exes = scan_exes_in_dir(path);
        let primary = exes.first().cloned().ok_or_else(|| {
            format!(
                "No executable (.exe) files found inside '{}'. Select an app/game folder containing an .exe or choose the .exe file directly.",
                trimmed
            )
        })?;
        (path.to_path_buf(), exes, primary)
    } else {
        return Err(format!("Unsupported source path type: {}", trimmed));
    };

    if is_broad_system_root(&install_dir) {
        return Err(format!(
            "Refusing to probe broad Windows system directory: {}",
            install_dir.display()
        ));
    }

    // Deduplicate detected_exes while preserving order
    let mut seen_exes = HashSet::new();
    detected_exe_paths.retain(|p| seen_exes.insert(normalize_path_lower(p)));
    let detected_exes: Vec<String> = detected_exe_paths
        .iter()
        .map(|p| p.to_string_lossy().to_string())
        .collect();

    let primary_exe_str = primary_exe.to_string_lossy().to_string();
    let install_location_str = install_dir.to_string_lossy().to_string();

    let pe_meta = read_pe_version_info(&primary_exe);
    let unity_info = parse_unity_app_info(&install_dir, pe_meta.product_name.as_deref());
    let electron_info = parse_electron_app_info(&install_dir);
    let godot_proj = detect_godot_project_name(&install_dir);
    let unreal_projs = parse_unreal_project_names(&install_dir);

    let fallback_name = install_dir
        .file_name()
        .or_else(|| primary_exe.file_stem())
        .and_then(|n| n.to_str())
        .unwrap_or("Custom App")
        .to_string();
    let name = pe_meta
        .product_name
        .or_else(|| unity_info.as_ref().map(|u| u.product_name.clone()))
        .or_else(|| {
            electron_info
                .as_ref()
                .and_then(|e| e.product_name.clone().or_else(|| e.name.clone()))
        })
        .unwrap_or(fallback_name);
    let publisher = pe_meta
        .company_name
        .or_else(|| unity_info.as_ref().map(|u| u.company_name.clone()))
        .unwrap_or_default();
    let version = pe_meta.file_version.unwrap_or_default();
    let icon_base64 = super::icons::extract_icon_base64(&primary_exe_str, &install_location_str);

    let mut fp_info = parse_game_fingerprints(&install_dir, &detected_exes);
    if fp_info.engine_hint.as_deref() == Some("portable") || fp_info.engine_hint.is_none() {
        if unity_info.is_some() {
            fp_info.engine_hint = Some("unity".to_string());
            fp_info.is_game = true;
        } else if !unreal_projs.is_empty() {
            fp_info.engine_hint = Some("unreal".to_string());
            fp_info.is_game = true;
        } else if godot_proj.is_some() {
            fp_info.engine_hint = Some("godot".to_string());
            fp_info.is_game = true;
        } else if electron_info.is_some() {
            fp_info.engine_hint = Some("electron".to_string());
        }
    }
    let app_group = if fp_info.is_game {
        "games".to_string()
    } else {
        "apps".to_string()
    };

    let app_id = format!("custom-{}", super::registry::make_app_id(&name));
    let suggested_app = CustomAppEntry {
        id: app_id.clone(),
        name: name.clone(),
        executable_path: Some(primary_exe_str.clone()),
        install_location: install_location_str.clone(),
        publisher: publisher.clone(),
        version: version.clone(),
        app_group: app_group.clone(),
        steam_app_id: fp_info.steam_app_id.clone(),
        engine_hint: fp_info.engine_hint.clone(),
        icon_base64: icon_base64.clone(),
        custom_memory_paths: Vec::new(),
        excluded_auto_paths: Vec::new(),
        extra_registry_keys: Vec::new(),
        extra_env_vars: Vec::new(),
    };

    let temp_installed = InstalledApp {
        id: app_id.clone(),
        name,
        version,
        publisher,
        install_location: install_location_str,
        display_icon: primary_exe_str,
        icon_base64,
        uninstall_string: None,
        estimated_size_bytes: 0,
        install_date: None,
        category: AppCategory::Portable,
        registry_key: None,
        linked_app_ids: Vec::new(),
        recipe_id: None,
        app_group,
        is_running: false,
        is_custom: true,
        executable_path: suggested_app.executable_path.clone(),
        protection: None,
        browser_family: None,
    };

    let preview_footprint = collect_app_footprint_with_context(
        &app_id,
        &[temp_installed],
        &[],
        Some(&suggested_app),
        None,
        roots,
    )
    .ok_or_else(|| "Failed to compute footprint preview for probed source.".to_string())?;

    Ok(CustomAppProbeResult {
        suggested_app,
        detected_exes,
        preview_footprint,
    })
}

pub fn probe_custom_app_source_sync(source_path: &str) -> Result<CustomAppProbeResult, String> {
    let roots = DiscoveryRoots::from_system_env();
    probe_custom_app_source_with_roots(source_path, &roots)
}

fn bytes_contain_subslice(haystack: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() || haystack.len() < needle.len() {
        return false;
    }
    haystack.windows(needle.len()).any(|w| w == needle)
}

fn check_exe_dpapi_hint(exe_path: &Path) -> bool {
    use std::io::Read;
    let Ok(file) = std::fs::File::open(exe_path) else {
        return false;
    };
    let mut buf = Vec::new();
    if file.take(6 * 1024 * 1024).read_to_end(&mut buf).is_err() {
        return false;
    }
    bytes_contain_subslice(&buf, b"CryptProtectData")
        || bytes_contain_subslice(&buf, b"CryptUnprotectData")
}

fn check_local_state_dpapi(dir: &Path) -> bool {
    use std::io::Read;
    for candidate in [
        dir.join("Local State"),
        dir.join("User Data").join("Local State"),
    ] {
        if candidate.is_file() {
            if let Ok(file) = std::fs::File::open(&candidate) {
                let mut buf = Vec::new();
                if file.take(32 * 1024).read_to_end(&mut buf).is_ok() {
                    let s = String::from_utf8_lossy(&buf);
                    if s.contains("os_crypt") || s.contains("encrypted_key") || s.contains("DPAPI") {
                        return true;
                    }
                }
            }
        }
    }
    for sens in ["Login Data", "Cookies"] {
        if dir.join(sens).is_file() || dir.join("Default").join(sens).is_file() {
            return true;
        }
    }
    false
}

/// Evaluates portability risks (DPAPI machine-bound keys, drivers/anti-cheat, Windows Services,
/// COM/CLSID registration, UWP/WindowsApps sandboxing, MSI/VS instance bindings, and Admin elevation).
pub fn assess_portability(
    install_location: Option<&str>,
    primary_exe: Option<&Path>,
    memory_items: &[MemorySubItem],
    registry_keys: &[RegistryEntry],
) -> PortabilityAssessment {
    assess_portability_with_recipe(install_location, primary_exe, memory_items, registry_keys, None)
}

/// Evaluates portability risks with optional DevStack recipe context.
pub fn assess_portability_with_recipe(
    install_location: Option<&str>,
    primary_exe: Option<&Path>,
    memory_items: &[MemorySubItem],
    registry_keys: &[RegistryEntry],
    recipe_id_hint: Option<&str>,
) -> PortabilityAssessment {
    let mut warnings: Vec<PortabilityWarning> = Vec::new();

    let inst_lower = install_location
        .map(|s| s.replace('/', "\\").to_ascii_lowercase())
        .unwrap_or_default();

    let is_uwp = inst_lower.contains(r"\windowsapps\")
        || inst_lower.contains(r"\local\packages\")
        || registry_keys.iter().any(|r| {
            let kp = r.key_path.to_ascii_lowercase();
            kp.contains(r"\appx\") || kp.contains(r"\activatableclassid\")
        });

    let has_services = registry_keys.iter().any(|r| {
        r.hive.eq_ignore_ascii_case("HKLM")
            && r.key_path
                .to_ascii_lowercase()
                .starts_with(r"system\currentcontrolset\services\")
    });

    let has_com = registry_keys.iter().any(|r| {
        let kp = r.key_path.to_ascii_lowercase();
        kp.contains(r"\classes\clsid\") || kp.starts_with(r"software\classes\")
    });

    let mut has_drivers = false;
    let mut has_android_emu_driver = false;
    let is_android_emu_path = |lower: &str| -> bool {
        lower.contains("android_emulator_hypervisor_driver")
            || lower.contains("hardware_accelerated_execution_manager")
    };
    if is_android_emu_path(&inst_lower) {
        has_android_emu_driver = true;
    }
    if let Some(inst) = install_location {
        let inst_path = Path::new(inst);
        if inst_path.is_dir() {
            for entry in walkdir::WalkDir::new(inst_path)
                .max_depth(3)
                .follow_links(false)
                .into_iter()
                .flatten()
            {
                let fname = entry.file_name().to_string_lossy().to_ascii_lowercase();
                let entry_path_lower = entry
                    .path()
                    .to_string_lossy()
                    .replace('/', "\\")
                    .to_ascii_lowercase();
                if fname == "aehd.sys"
                    || fname == "intelhaxm.sys"
                    || is_android_emu_path(&entry_path_lower)
                {
                    has_android_emu_driver = true;
                    continue;
                }
                if entry.file_type().is_file() && fname.ends_with(".sys") {
                    has_drivers = true;
                    break;
                }
                if matches!(
                    fname.as_str(),
                    "easyanticheat"
                        | "battleye"
                        | "bedaisy"
                        | "riot vanguard"
                        | "gameguard"
                        | "vgk.sys"
                        | "vgc.sys"
                        | "winring0.sys"
                        | "winring0x64.sys"
                        | "mhyprot2.sys"
                ) || fname.starts_with("easyanticheat")
                    || fname.starts_with("battleye")
                    || fname.starts_with("bedaisy")
                {
                    has_drivers = true;
                    break;
                }
            }
        }
    }

    let mut has_dpapi = memory_items
        .iter()
        .any(|m| check_local_state_dpapi(Path::new(&m.path)));
    if !has_dpapi {
        if let Some(exe) = primary_exe {
            if exe.is_file() && check_exe_dpapi_hint(exe) {
                has_dpapi = true;
            }
        }
    }

    let is_msi_bound = recipe_id_hint == Some("visual_studio")
        || inst_lower.contains(r"\microsoft visual studio\")
        || inst_lower.contains(r"\windows kits\")
        || registry_keys.iter().any(|r| {
            let kp = r.key_path.to_ascii_lowercase();
            kp.contains(r"\visualstudio\setup")
                || kp.contains(r"\windows kits\installed roots")
                || kp.contains(r"\visualstudio\sxs\")
        });

    let requires_admin = has_services
        || has_drivers
        || is_msi_bound
        || inst_lower.contains(r"\program files\")
        || inst_lower.contains(r"\program files (x86)\")
        || inst_lower.contains(r"\programdata\")
        || inst_lower.contains(r"\windows\")
        || registry_keys
            .iter()
            .any(|r| r.hive.eq_ignore_ascii_case("HKLM"));

    if is_msi_bound {
        warnings.push(PortabilityWarning {
            code: "vs_msi_instance_bound".to_string(),
            severity: "danger".to_string(),
            message: "Visual Studio / Windows Kits rely on Windows Installer (MSI) bindings, ProgramData\\_instances\\state.json, COM/SxS, and HKLM setup keys. Use identical-path NTFS Junctions (Admin) when moving disks locally, or Visual Studio Installer (.vsconfig) on a target PC.".to_string(),
        });
    }
    if is_uwp {
        warnings.push(PortabilityWarning {
            code: "uwp_sandbox".to_string(),
            severity: "high".to_string(),
            message: "Packaged as a UWP/WindowsApps app; Microsoft Store filesystem permissions may prevent full portable copying.".to_string(),
        });
    }
    if has_drivers {
        warnings.push(PortabilityWarning {
            code: "kernel_driver_anticheat".to_string(),
            severity: "high".to_string(),
            message: "Includes kernel drivers (.sys) or anti-cheat modules that require native installation and cannot migrate purely as portable files.".to_string(),
        });
    }
    if has_android_emu_driver {
        warnings.push(PortabilityWarning {
            code: "android_emulator_driver".to_string(),
            severity: "info".to_string(),
            message: "Includes Android Emulator hypervisor driver (aehd.sys / intelhaxm.sys); SDK and AVD files remain relocatable, and hardware acceleration can be reinstalled via Android Studio SDK Manager on a new PC if needed.".to_string(),
        });
    }
    if has_services {
        warnings.push(PortabilityWarning {
            code: "windows_service".to_string(),
            severity: "high".to_string(),
            message: "Registers Windows Service entries tied to its install path.".to_string(),
        });
    }
    if has_dpapi {
        warnings.push(PortabilityWarning {
            code: "dpapi_machine_bound".to_string(),
            severity: "high".to_string(),
            message: "Uses Windows DPAPI encryption (e.g. Chromium Local State / CryptProtectData); saved logins or tokens may require re-authentication on another PC.".to_string(),
        });
    }
    if has_com {
        warnings.push(PortabilityWarning {
            code: "com_clsid".to_string(),
            severity: "medium".to_string(),
            message: "Registers COM/CLSID or ProgID entries bound to absolute file paths.".to_string(),
        });
    }
    if requires_admin {
        warnings.push(PortabilityWarning {
            code: "requires_admin".to_string(),
            severity: "medium".to_string(),
            message: "Modifies machine-wide locations (Program Files / HKLM / Services) requiring Administrator rights on restore or purge.".to_string(),
        });
    }

    let mut effective_has_services = has_services;
    let mut effective_has_com = has_com;
    let mut stack_tier_hint: Option<String> = None;
    let mut stack_verdict_hint: Option<PortabilityVerdict> = None;

    if let Some(rid) = recipe_id_hint {
        let stack_port = super::recipes::assess_stack_portability(rid, install_location, &[], false);
        effective_has_services |= stack_port.has_services;
        effective_has_com |= stack_port.has_com;
        stack_tier_hint = Some(stack_port.portability_tier);
        stack_verdict_hint = stack_port.verdict;
        for w in stack_port.warnings {
            if !warnings.iter().any(|existing| existing.code == w.code) {
                warnings.push(w);
            }
        }
    }

    if is_msi_bound
        && (inst_lower.contains(r"\microsoft visual studio\") || super::recipes::has_vs_state_json_on_disk())
        && !warnings.iter().any(|w| w.code == "vsconfig_available")
    {
        warnings.push(PortabilityWarning {
            code: "vsconfig_available".to_string(),
            severity: "info".to_string(),
            message: "Visual Studio workloads can be exported as a portable .vsconfig manifest (via vswhere/state.json) and imported cleanly with Visual Studio Installer on a target PC.".to_string(),
        });
    }

    let portability_tier = if is_uwp
        || has_drivers
        || is_msi_bound
        || effective_has_services
        || stack_tier_hint.as_deref() == Some("system_bound")
    {
        "system_bound".to_string()
    } else if effective_has_com
        || requires_admin
        || has_android_emu_driver
        || stack_tier_hint.as_deref() == Some("relocatable_remap")
    {
        "relocatable_remap".to_string()
    } else {
        "portable".to_string()
    };

    let verdict = stack_verdict_hint.unwrap_or_else(|| {
        build_generic_app_verdict(
            &portability_tier,
            is_uwp,
            has_drivers,
            effective_has_services,
            is_msi_bound,
            has_dpapi,
        )
    });

    PortabilityAssessment {
        warnings,
        requires_admin,
        has_dpapi,
        has_services: effective_has_services,
        has_com: effective_has_com,
        is_uwp,
        has_drivers,
        is_msi_bound,
        portability_tier,
        verdict: Some(verdict),
    }
}

fn build_generic_app_verdict(
    portability_tier: &str,
    is_uwp: bool,
    has_drivers: bool,
    has_services: bool,
    is_msi_bound: bool,
    has_dpapi: bool,
) -> PortabilityVerdict {
    if is_uwp || has_drivers || has_services || is_msi_bound {
        let mut limitations = Vec::new();
        if is_uwp {
            limitations.push("UWP/WindowsApps packaging restricts raw file copying".to_string());
        }
        if has_drivers {
            limitations.push("Kernel drivers or anti-cheat modules require native installation".to_string());
        }
        if has_services {
            limitations.push("Registers Windows Services bound to absolute paths and ACLs".to_string());
        }
        if is_msi_bound {
            limitations.push("MSI/instance bindings may require official installer repair on a new PC".to_string());
        }
        PortabilityVerdict {
            success_confidence: SuccessConfidence::Low,
            success_range_label: "<50%".to_string(),
            recommendation: PortabilityRecommendation::NotRecommendedRaw,
            will_work_items: vec![
                "User settings and configuration files transfer cleanly".to_string(),
            ],
            limitations_items: limitations,
        }
    } else if has_dpapi || portability_tier == "relocatable_remap" {
        let mut limitations = Vec::new();
        if has_dpapi {
            limitations.push("Saved logins/tokens encrypted with Windows DPAPI require re-login on a new PC".to_string());
        } else {
            limitations.push("Uses machine-level paths or COM registrations that CloneBox remaps on restore".to_string());
        }
        PortabilityVerdict {
            success_confidence: SuccessConfidence::Medium,
            success_range_label: "75–90%".to_string(),
            recommendation: PortabilityRecommendation::RecommendedWithNotes,
            will_work_items: vec![
                "Application binaries, settings, and user data transfer cleanly".to_string(),
            ],
            limitations_items: limitations,
        }
    } else {
        PortabilityVerdict {
            success_confidence: SuccessConfidence::High,
            success_range_label: "95–100%".to_string(),
            recommendation: PortabilityRecommendation::Recommended,
            will_work_items: vec![
                "Portable app files and user data transfer cleanly across PCs".to_string(),
            ],
            limitations_items: Vec::new(),
        }
    }
}

/// Computes directory byte size excluding named top-level subdirectories (e.g. `crashes`).
fn dir_size_excluding_subdirs(dir: &Path, excluded_names_lc: &[&str]) -> u64 {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return 0;
    };
    let mut total: u64 = 0;
    for entry in rd.flatten() {
        let p = entry.path();
        if is_reparse_point(&p) {
            continue;
        }
        let name_lc = entry.file_name().to_string_lossy().to_ascii_lowercase();
        if p.is_dir() && excluded_names_lc.contains(&name_lc.as_str()) {
            continue;
        }
        total = total.saturating_add(dir_size_safe(&p));
    }
    total
}

/// Splits an Electron/Chromium app data directory into memory vs disposable cache layers.
fn split_electron_app_data_dir(
    root: &Path,
    prefix: &str,
    display_label: &str,
    memory_items: &mut Vec<MemorySubItem>,
    cache_paths: &mut Vec<HeavyDirInfo>,
    seen_paths: &mut HashSet<String>,
) -> bool {
    if !root.is_dir() {
        return false;
    }
    let cache_dir_names: &[&str] = &[
        "cache",
        "code cache",
        "gpucache",
        "gpupersistentcache",
        "dawncache",
        "dawngraphitecache",
        "dawnwebgpucache",
        "grshadercache",
        "shadercache",
        "crashpad",
        "crashes",
        "logs",
        "blob_storage",
        "media cache",
    ];
    let mut found_any = false;

    for name in cache_dir_names {
        let candidate = root.join(name);
        if candidate.is_dir() {
            let norm = normalize_path_lower(&candidate);
            if seen_paths.insert(norm) {
                let sz = dir_size_safe(&candidate);
                if sz > 0 {
                    let leaf = candidate
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or(name);
                    cache_paths.push(HeavyDirInfo {
                        id: format!("{}_cache_{}", prefix, leaf.to_ascii_lowercase().replace(' ', "_")),
                        label: format!("{} — {} (Cache)", display_label, leaf),
                        path: candidate.to_string_lossy().to_string(),
                        size_bytes: sz,
                        safety: RelocationSafety::Relocatable,
                        env_var_name: None,
                        description: Some("Disposable AI desktop cache/logs".to_string()),
                        confidence: Some(ConfidenceLevel::Confirmed),
                        reason: Some("AI desktop app cache separated from state/data".to_string()),
                    });
                    found_any = true;
                }
            }
        }
    }

    let root_norm = normalize_path_lower(root);
    if seen_paths.insert(root_norm) {
        let mem_sz = dir_size_excluding_subdirs(root, cache_dir_names);
        if mem_sz > 0 {
            memory_items.push(MemorySubItem {
                subkey: format!("{}_app_data", prefix),
                label: format!("{} (Data & Config)", display_label),
                path: root.to_string_lossy().to_string(),
                size_bytes: mem_sz,
                selected_by_default: true,
                confidence: Some(ConfidenceLevel::Confirmed),
                reason: Some("AI desktop app settings, MCP configs, and session storage".to_string()),
            });
            found_any = true;
        }
    }

    found_any
}

fn push_ai_memory_path(
    memory_items: &mut Vec<MemorySubItem>,
    seen_paths: &mut HashSet<String>,
    path: &Path,
    subkey: &str,
    label: &str,
    reason: &str,
    excluded_subdirs_lc: &[&str],
) -> bool {
    if !path.exists() {
        return false;
    }
    let norm = normalize_path_lower(path);
    if !seen_paths.insert(norm) {
        return false;
    }
    let size_bytes = if path.is_file() {
        std::fs::symlink_metadata(path).map(|m| m.len()).unwrap_or(0)
    } else if excluded_subdirs_lc.is_empty() {
        dir_size_safe(path)
    } else {
        dir_size_excluding_subdirs(path, excluded_subdirs_lc)
    };
    if size_bytes == 0 {
        return false;
    }
    memory_items.push(MemorySubItem {
        subkey: subkey.to_string(),
        label: label.to_string(),
        path: path.to_string_lossy().to_string(),
        size_bytes,
        selected_by_default: true,
        confidence: Some(ConfidenceLevel::Confirmed),
        reason: Some(reason.to_string()),
    });
    true
}

fn push_ai_cache_path(
    cache_paths: &mut Vec<HeavyDirInfo>,
    seen_paths: &mut HashSet<String>,
    path: &Path,
    id: &str,
    label: &str,
    reason: &str,
) -> bool {
    if !path.is_dir() {
        return false;
    }
    let norm = normalize_path_lower(path);
    if !seen_paths.insert(norm) {
        return false;
    }
    let size_bytes = dir_size_safe(path);
    if size_bytes == 0 {
        return false;
    }
    cache_paths.push(HeavyDirInfo {
        id: id.to_string(),
        label: label.to_string(),
        path: path.to_string_lossy().to_string(),
        size_bytes,
        safety: RelocationSafety::Relocatable,
        env_var_name: None,
        description: Some(reason.to_string()),
        confidence: Some(ConfidenceLevel::Confirmed),
        reason: Some(reason.to_string()),
    });
    true
}

/// Discovers hidden AI desktop & agent dotdir state (conversations, brain artifacts, rules,
/// skills, MCP configs, scripts, local models) missed by generic `%APPDATA%` scans.
///
/// Returns `true` if any AI agent dotdir state was added or detected.
pub fn discover_ai_desktop_extra_layers(
    app_name: &str,
    install_location: Option<&str>,
    home_dir: Option<&Path>,
    roaming_dir: Option<&Path>,
    local_dir: Option<&Path>,
    memory_items: &mut Vec<MemorySubItem>,
    cache_paths: &mut Vec<HeavyDirInfo>,
    seen_paths: &mut HashSet<String>,
) -> bool {
    let name_lc = app_name.trim().to_ascii_lowercase();
    let loc_lc = install_location
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    let matches = |kw: &str| name_lc.contains(kw) || loc_lc.contains(kw);

    let mut found_agent_dotdir = false;

    // 1. Antigravity
    if matches("antigravity") {
        if let Some(roaming) = roaming_dir {
            split_electron_app_data_dir(
                &roaming.join("Antigravity"),
                "antigravity_roaming",
                "Antigravity",
                memory_items,
                cache_paths,
                seen_paths,
            );
        }
        if let Some(home) = home_dir {
            let ag_dir = home.join(".gemini").join("antigravity");
            found_agent_dotdir |= push_ai_cache_path(
                cache_paths,
                seen_paths,
                &ag_dir.join("crashes"),
                "antigravity_crashes",
                "Antigravity Crashes (Cache)",
                "Crash dumps excluded from agent state memory",
            );
            found_agent_dotdir |= push_ai_memory_path(
                memory_items,
                seen_paths,
                &ag_dir,
                "antigravity_agent_state",
                "Antigravity Conversations, Brain, Rules & Scripts (.gemini/antigravity)",
                "Antigravity agent conversations, brain artifacts, annotations, plugins & scripts",
                &["crashes"],
            );
            found_agent_dotdir |= push_ai_memory_path(
                memory_items,
                seen_paths,
                &home.join(".gemini").join("config"),
                "gemini_global_config",
                "Gemini / Antigravity Global Config & Rules (.gemini/config)",
                "Global rules, MCP server definitions, and agent configuration",
                &[],
            );
        }
    }

    // 2. Gemini Desktop (excluding Antigravity)
    if matches("gemini") && !matches("antigravity") {
        if let Some(roaming) = roaming_dir {
            split_electron_app_data_dir(
                &roaming.join("Gemini"),
                "gemini_roaming",
                "Gemini Desktop",
                memory_items,
                cache_paths,
                seen_paths,
            );
        }
        if let Some(local) = local_dir {
            let gemini_local = local.join("Google").join("Gemini");
            found_agent_dotdir |= push_ai_memory_path(
                memory_items,
                seen_paths,
                &gemini_local.join("Config"),
                "gemini_desktop_config",
                "Gemini Desktop Config (LocalAppData/Google/Gemini/Config)",
                "Gemini Desktop local configuration and preferences",
                &[],
            );
            push_ai_cache_path(
                cache_paths,
                seen_paths,
                &gemini_local.join("Crashpad"),
                "gemini_desktop_crashpad",
                "Gemini Desktop Crashpad (Cache)",
                "Crash dumps excluded from memory",
            );
            push_ai_cache_path(
                cache_paths,
                seen_paths,
                &gemini_local.join("logs"),
                "gemini_desktop_logs",
                "Gemini Desktop Logs (Cache)",
                "Diagnostic logs excluded from memory",
            );
        }
        if let Some(home) = home_dir {
            found_agent_dotdir |= push_ai_memory_path(
                memory_items,
                seen_paths,
                &home.join(".gemini").join("config"),
                "gemini_global_config",
                "Gemini / Antigravity Global Config & Rules (.gemini/config)",
                "Global rules, MCP server definitions, and agent configuration",
                &[],
            );
        }
    }

    // 3. Claude Desktop / Claude Code
    if matches("claude") || matches("anthropic") {
        if let Some(roaming) = roaming_dir {
            split_electron_app_data_dir(
                &roaming.join("Claude"),
                "claude_roaming",
                "Claude Desktop",
                memory_items,
                cache_paths,
                seen_paths,
            );
        }
        if let Some(local) = local_dir {
            push_ai_memory_path(
                memory_items,
                seen_paths,
                &local.join("AnthropicClaude"),
                "claude_local_anthropic",
                "Claude Desktop Local Data (AnthropicClaude)",
                "Claude Desktop local app data",
                &[],
            );
            push_ai_memory_path(
                memory_items,
                seen_paths,
                &local.join("Claude"),
                "claude_local",
                "Claude Desktop Local Data (LocalAppData/Claude)",
                "Claude Desktop local app data",
                &[],
            );
        }
        if let Some(home) = home_dir {
            found_agent_dotdir |= push_ai_memory_path(
                memory_items,
                seen_paths,
                &home.join(".claude"),
                "claude_code_dotdir",
                "Claude Code Conversations, CLAUDE.md, Rules, Skills & Plugins (.claude)",
                "Claude Code state, CLAUDE.md, rules, skills, commands, scripts & plugins",
                &[],
            );
            found_agent_dotdir |= push_ai_memory_path(
                memory_items,
                seen_paths,
                &home.join(".claude.json"),
                "claude_code_json",
                "Claude Code Global Config (.claude.json)",
                "Claude Code global settings and MCP server configuration",
                &[],
            );
        }
    }

    // 4. ChatGPT Desktop / Codex
    if matches("chatgpt") || matches("openai") || matches("codex") {
        if let Some(roaming) = roaming_dir {
            split_electron_app_data_dir(
                &roaming.join("ChatGPT"),
                "chatgpt_roaming",
                "ChatGPT Desktop",
                memory_items,
                cache_paths,
                seen_paths,
            );
            split_electron_app_data_dir(
                &roaming.join("OpenAI"),
                "openai_roaming",
                "OpenAI Desktop",
                memory_items,
                cache_paths,
                seen_paths,
            );
        }
        if let Some(local) = local_dir {
            push_ai_memory_path(
                memory_items,
                seen_paths,
                &local.join("OpenAI"),
                "openai_local",
                "OpenAI Local Data (LocalAppData/OpenAI)",
                "OpenAI desktop local app data",
                &[],
            );
        }
        if let Some(home) = home_dir {
            found_agent_dotdir |= push_ai_memory_path(
                memory_items,
                seen_paths,
                &home.join(".codex"),
                "codex_dotdir",
                "Codex Sessions, AGENTS.md, Rules, Skills & Config (.codex)",
                "Codex CLI/agent sessions, AGENTS.md, rules, skills, and configuration",
                &[],
            );
        }
    }

    // 5. Cursor / Windsurf / Ollama / LM Studio
    if matches("cursor") {
        if let Some(home) = home_dir {
            found_agent_dotdir |= push_ai_memory_path(
                memory_items,
                seen_paths,
                &home.join(".cursor"),
                "cursor_dotdir",
                "Cursor Rules, Skills, MCP & Config (.cursor)",
                "Cursor agent rules, skills, MCP servers, and extensions metadata",
                &[],
            );
        }
    }
    if matches("windsurf") {
        if let Some(home) = home_dir {
            found_agent_dotdir |= push_ai_memory_path(
                memory_items,
                seen_paths,
                &home.join(".windsurf"),
                "windsurf_dotdir",
                "Windsurf Rules, Skills, MCP & Config (.windsurf)",
                "Windsurf IDE rules, skills, MCP servers, and configuration",
                &[],
            );
            found_agent_dotdir |= push_ai_memory_path(
                memory_items,
                seen_paths,
                &home.join(".codeium"),
                "codeium_dotdir",
                "Codeium / Windsurf State (.codeium)",
                "Codeium/Windsurf local configuration and agent state",
                &[],
            );
        }
    }
    if matches("ollama") {
        if let Some(home) = home_dir {
            found_agent_dotdir |= push_ai_memory_path(
                memory_items,
                seen_paths,
                &home.join(".ollama"),
                "ollama_dotdir",
                "Ollama Models & Config (.ollama)",
                "Ollama local LLM weights, manifests, and configuration",
                &[],
            );
        }
    }
    if matches("lm studio") || matches("lmstudio") {
        if let Some(home) = home_dir {
            found_agent_dotdir |= push_ai_memory_path(
                memory_items,
                seen_paths,
                &home.join(".lmstudio"),
                "lmstudio_dotdir",
                "LM Studio Models & Config (.lmstudio)",
                "LM Studio local LLM models, conversations, and configuration",
                &[],
            );
        }
    }

    found_agent_dotdir
}

fn infer_home_dir_from_roots(roots: &DiscoveryRoots) -> Option<PathBuf> {
    if let Some(ref la) = roots.localappdata {
        // <HOME>\AppData\Local
        if let Some(app_data) = la.parent() {
            if let Some(home) = app_data.parent() {
                if app_data
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.eq_ignore_ascii_case("AppData"))
                {
                    return Some(home.to_path_buf());
                }
            }
        }
    }
    if let Some(ref ad) = roots.appdata {
        if let Some(app_data) = ad.parent() {
            if let Some(home) = app_data.parent() {
                if app_data
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.eq_ignore_ascii_case("AppData"))
                {
                    return Some(home.to_path_buf());
                }
            }
        }
    }
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
}

fn apply_ai_agent_verdict_notes(portability: &mut PortabilityAssessment) {
    let mut verdict = portability.verdict.clone().unwrap_or_else(|| {
        PortabilityVerdict {
            success_confidence: SuccessConfidence::Medium,
            success_range_label: "75–90%".to_string(),
            recommendation: PortabilityRecommendation::RecommendedWithNotes,
            will_work_items: Vec::new(),
            limitations_items: Vec::new(),
        }
    });
    let work_note = "AI conversations, brain artifacts, scripts, skills, rules, MCP configs, and settings restore 100% (tokenized via {{USER_PROFILE}})".to_string();
    if !verdict.will_work_items.iter().any(|s| s.contains("MCP configs")) {
        verdict.will_work_items.insert(0, work_note);
    }
    let lim_note = "DPAPI-encrypted sign-in tokens may require a 1-time re-login on a brand-new PC".to_string();
    if !verdict.limitations_items.iter().any(|s| s.contains("DPAPI")) {
        verdict.limitations_items.push(lim_note);
    }
    portability.verdict = Some(verdict);
}

/// Discovers IDE extensions, plugins, User settings, keybindings, snippets, argv.json, and MCP configs
/// for popular IDEs selected from Installed Apps (VS Code family, JetBrains IDEs, Android Studio,
/// Zed, Sublime Text, Antigravity IDE dotdir).
pub fn discover_ide_extra_layers(
    app_name: &str,
    install_location: Option<&str>,
    home_dir: Option<&Path>,
    roaming_dir: Option<&Path>,
    local_dir: Option<&Path>,
    memory_items: &mut Vec<MemorySubItem>,
    cache_paths: &mut Vec<HeavyDirInfo>,
    seen_paths: &mut HashSet<String>,
) -> bool {
    let name_lc = app_name.trim().to_ascii_lowercase();
    let loc_lc = install_location
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    let has = |kw: &str| name_lc.contains(kw) || loc_lc.contains(kw);
    let mut found = false;

    let is_insiders = has("insiders");
    let is_codium = has("vscodium");
    let is_vscode = !is_insiders
        && !is_codium
        && (has("visual studio code") || has("vscode") || name_lc == "code");

    if is_vscode {
        if let Some(home) = home_dir {
            found |= push_ai_memory_path(
                memory_items,
                seen_paths,
                &home.join(".vscode"),
                "vscode_dotdir",
                "VS Code Extensions & Config (.vscode)",
                "VS Code extensions, extensions.json, argv.json, and MCP configs",
                &[],
            );
        }
        if let Some(roaming) = roaming_dir {
            found |= push_ai_memory_path(
                memory_items,
                seen_paths,
                &roaming.join("Code").join("User"),
                "vscode_user_data",
                "VS Code User Settings, Keybindings & Snippets",
                "VS Code settings.json, keybindings.json, snippets, profiles & storage",
                &[],
            );
        }
    } else if is_insiders {
        if let Some(home) = home_dir {
            found |= push_ai_memory_path(
                memory_items,
                seen_paths,
                &home.join(".vscode-insiders"),
                "vscode_insiders_dotdir",
                "VS Code Insiders Extensions & Config (.vscode-insiders)",
                "VS Code Insiders extensions, extensions.json, and argv.json",
                &[],
            );
        }
        if let Some(roaming) = roaming_dir {
            found |= push_ai_memory_path(
                memory_items,
                seen_paths,
                &roaming.join("Code - Insiders").join("User"),
                "vscode_insiders_user",
                "VS Code Insiders User Settings & Profiles",
                "VS Code Insiders settings.json, keybindings, snippets & storage",
                &[],
            );
        }
    } else if is_codium {
        if let Some(home) = home_dir {
            found |= push_ai_memory_path(
                memory_items,
                seen_paths,
                &home.join(".vscode-oss"),
                "vscodium_dotdir",
                "VSCodium Extensions & Config (.vscode-oss)",
                "VSCodium extensions, extensions.json, and argv.json",
                &[],
            );
        }
        if let Some(roaming) = roaming_dir {
            found |= push_ai_memory_path(
                memory_items,
                seen_paths,
                &roaming.join("VSCodium").join("User"),
                "vscodium_user",
                "VSCodium User Settings & Profiles",
                "VSCodium settings.json, keybindings, snippets & storage",
                &[],
            );
        }
    }

    if has("antigravity") {
        if let Some(home) = home_dir {
            found |= push_ai_memory_path(
                memory_items,
                seen_paths,
                &home.join(".antigravity"),
                "antigravity_ide_dotdir",
                "Antigravity IDE Extensions & Config (.antigravity)",
                "Antigravity IDE extensions and metadata",
                &[],
            );
        }
    }

    if name_lc == "zed" || name_lc.starts_with("zed ") || has("\\zed\\") {
        if let Some(roaming) = roaming_dir {
            found |= push_ai_memory_path(
                memory_items,
                seen_paths,
                &roaming.join("Zed"),
                "zed_config",
                "Zed Settings, Keymaps & Extensions",
                "Zed editor configuration and keybindings",
                &[],
            );
        }
        if let Some(local) = local_dir {
            found |= push_ai_cache_path(
                cache_paths,
                seen_paths,
                &local.join("Zed"),
                "zed_local_cache",
                "Zed Local Extensions & Cache",
                "Zed local state and cache",
            );
        }
    }

    if has("sublime text") {
        if let Some(roaming) = roaming_dir {
            found |= push_ai_memory_path(
                memory_items,
                seen_paths,
                &roaming.join("Sublime Text"),
                "sublime_packages",
                "Sublime Text Packages & User Settings",
                "Sublime Text installed packages, plugins, and user settings",
                &[],
            );
        }
        if let Some(local) = local_dir {
            found |= push_ai_cache_path(
                cache_paths,
                seen_paths,
                &local.join("Sublime Text"),
                "sublime_cache",
                "Sublime Text Cache & Indexes",
                "Sublime Text disposable caches",
            );
        }
    }

    let jetbrains_products = [
        "pycharm", "intellij", "webstorm", "clion", "rider",
        "goland", "phpstorm", "datagrip", "rustrover", "rubymine",
    ];
    for prod in jetbrains_products {
        if has(prod) {
            if let Some(roaming) = roaming_dir {
                let jb_dir = roaming.join("JetBrains");
                if let Ok(entries) = std::fs::read_dir(&jb_dir) {
                    for entry in entries.flatten() {
                        let p = entry.path();
                        let fname = entry.file_name().to_string_lossy().to_string();
                        if p.is_dir() && fname.to_ascii_lowercase().starts_with(prod) {
                            let subkey = format!("jetbrains_cfg_{}", fname.to_ascii_lowercase());
                            let label = format!("{} Settings, Keymaps & Plugins", fname);
                            found |= push_ai_memory_path(
                                memory_items,
                                seen_paths,
                                &p,
                                &subkey,
                                &label,
                                "JetBrains IDE configuration, keymaps, and installed plugins",
                                &[],
                            );
                        }
                    }
                }
            }
            if let Some(local) = local_dir {
                let jb_local = local.join("JetBrains");
                if let Ok(entries) = std::fs::read_dir(&jb_local) {
                    for entry in entries.flatten() {
                        let p = entry.path();
                        let fname = entry.file_name().to_string_lossy().to_string();
                        if p.is_dir() && fname.to_ascii_lowercase().starts_with(prod) {
                            let id = format!("jetbrains_cache_{}", fname.to_ascii_lowercase());
                            let label = format!("{} System Cache & Indexes", fname);
                            found |= push_ai_cache_path(
                                cache_paths,
                                seen_paths,
                                &p,
                                &id,
                                &label,
                                "JetBrains IDE system caches and indexes",
                            );
                        }
                    }
                }
            }
        }
    }

    if has("android studio") {
        if let Some(roaming) = roaming_dir {
            let g_dir = roaming.join("Google");
            if let Ok(entries) = std::fs::read_dir(&g_dir) {
                for entry in entries.flatten() {
                    let p = entry.path();
                    let fname = entry.file_name().to_string_lossy().to_string();
                    if p.is_dir() && fname.to_ascii_lowercase().starts_with("androidstudio") {
                        let subkey = format!("androidstudio_cfg_{}", fname.to_ascii_lowercase());
                        let label = format!("{} Settings, Keymaps & Plugins", fname);
                        found |= push_ai_memory_path(
                            memory_items,
                            seen_paths,
                            &p,
                            &subkey,
                            &label,
                            "Android Studio settings, keymaps, and installed plugins",
                            &[],
                        );
                    }
                }
            }
        }
        if let Some(local) = local_dir {
            let g_local = local.join("Google");
            if let Ok(entries) = std::fs::read_dir(&g_local) {
                for entry in entries.flatten() {
                    let p = entry.path();
                    let fname = entry.file_name().to_string_lossy().to_string();
                    if p.is_dir() && fname.to_ascii_lowercase().starts_with("androidstudio") {
                        let id = format!("androidstudio_cache_{}", fname.to_ascii_lowercase());
                        let label = format!("{} System Cache & Indexes", fname);
                        found |= push_ai_cache_path(
                            cache_paths,
                            seen_paths,
                            &p,
                            &id,
                            &label,
                            "Android Studio system caches and indexes",
                        );
                    }
                }
            }
        }
    }

    found
}

fn apply_ide_verdict_notes(portability: &mut PortabilityAssessment) {
    let mut verdict = portability.verdict.clone().unwrap_or_else(|| PortabilityVerdict {
        success_confidence: SuccessConfidence::High,
        success_range_label: "90–98%".to_string(),
        recommendation: PortabilityRecommendation::RecommendedWithNotes,
        will_work_items: Vec::new(),
        limitations_items: Vec::new(),
    });
    let work_note = "IDE extensions, plugins, User settings, keybindings, snippets, and MCP configs restore cleanly (extensions.json paths rewritten automatically)".to_string();
    if !verdict
        .will_work_items
        .iter()
        .any(|s| s.contains("extensions.json"))
    {
        verdict.will_work_items.insert(0, work_note);
    }
    portability.verdict = Some(verdict);
}

fn enrich_browser_footprint(
    browser_family: super::browsers::BrowserFamily,
    memory_items: &mut Vec<MemorySubItem>,
    cache_paths: &mut Vec<HeavyDirInfo>,
    portability: &mut PortabilityAssessment,
) {
    let Some(discovery) = super::browsers::discover_browser_profiles(browser_family) else {
        return;
    };
    if discovery.profiles.is_empty() {
        return;
    }

    let root_norm = discovery
        .user_data_root
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_ascii_lowercase();

    // Remove broad generic root/profile memory items so we don't double-count against per-profile items.
    memory_items.retain(|m| {
        let p_norm = m
            .path
            .replace('/', "\\")
            .trim_end_matches('\\')
            .to_ascii_lowercase();
        p_norm != root_norm
            && !discovery.profiles.iter().any(|prof| {
                let prof_norm = prof
                    .profile_path
                    .replace('/', "\\")
                    .trim_end_matches('\\')
                    .to_ascii_lowercase();
                p_norm == prof_norm || p_norm.starts_with(&format!("{}\\", prof_norm))
            })
    });

    let mut seen_cache_lc: HashSet<String> = cache_paths
        .iter()
        .map(|c| {
            c.path
                .replace('/', "\\")
                .trim_end_matches('\\')
                .to_ascii_lowercase()
        })
        .collect();

    for prof in &discovery.profiles {
        let slug = prof
            .profile_dir_name
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() {
                    c.to_ascii_lowercase()
                } else {
                    '_'
                }
            })
            .collect::<String>();
        let email_suffix = prof
            .account_email
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .map(|e| format!(" ({})", e))
            .unwrap_or_default();
        let label = format!("{} — {}{}", prof.browser_name, prof.display_name, email_suffix);
        let reason = match prof.credential_mode {
            super::browsers::BrowserCredentialMode::FirefoxPortableNss => {
                "Firefox NSS portable profile (key4.db + logins.json + cookies.sqlite — 100% portable across PCs)".to_string()
            }
            super::browsers::BrowserCredentialMode::ChromiumAppBoundV20 => {
                "Chromium profile (App-Bound Encryption v20 — bookmarks/history/extensions portable; new PC requires re-login or Passwords.csv)".to_string()
            }
            super::browsers::BrowserCredentialMode::ChromiumDpapiV10 => {
                "Chromium profile (DPAPI v10 — bookmarks/history/extensions portable; new PC requires re-login or Passwords.csv)".to_string()
            }
        };

        memory_items.push(MemorySubItem {
            subkey: format!("browser_profile_{}", slug),
            label,
            path: prof.profile_path.clone(),
            size_bytes: prof.memory_size_bytes,
            selected_by_default: true,
            confidence: Some(ConfidenceLevel::Confirmed),
            reason: Some(reason),
        });

        for cp in &prof.cache_paths {
            let cp_norm = cp
                .replace('/', "\\")
                .trim_end_matches('\\')
                .to_ascii_lowercase();
            if seen_cache_lc.insert(cp_norm) {
                let leaf = Path::new(cp)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("Cache");
                cache_paths.push(HeavyDirInfo {
                    id: format!("browser_cache_{}_{}", slug, leaf.to_ascii_lowercase().replace(' ', "_")),
                    label: format!("{} ({}) — {}", prof.browser_name, prof.display_name, leaf),
                    path: cp.clone(),
                    size_bytes: dir_size_safe(Path::new(cp)),
                    safety: RelocationSafety::Relocatable,
                    env_var_name: None,
                    description: Some("Regenerable browser cache directory (excluded from profile memory)".to_string()),
                    confidence: Some(ConfidenceLevel::Confirmed),
                    reason: Some("Browser cache separated by Browser Profile Engine".to_string()),
                });
            }
        }
    }

    match discovery.credential_mode {
        super::browsers::BrowserCredentialMode::FirefoxPortableNss => {
            portability.has_dpapi = false;
            portability.warnings.retain(|w| w.code != "dpapi_machine_bound");
            if !portability.warnings.iter().any(|w| w.code == "firefox_portable_nss") {
                portability.warnings.push(PortabilityWarning {
                    code: "firefox_portable_nss".to_string(),
                    severity: "info".to_string(),
                    message: "Firefox uses NSS portable storage (key4.db + logins.json + cookies.sqlite), not Windows DPAPI. Saved logins, cookies, bookmarks, and extensions migrate 100% across PCs.".to_string(),
                });
            }
            if !portability.is_uwp
                && !portability.has_drivers
                && !portability.has_services
                && !portability.is_msi_bound
            {
                portability.portability_tier = "portable".to_string();
            }
            portability.verdict = Some(PortabilityVerdict {
                success_confidence: SuccessConfidence::High,
                success_range_label: "95–100%".to_string(),
                recommendation: PortabilityRecommendation::Recommended,
                will_work_items: vec![
                    "Saved logins, cookies, sessions, bookmarks, history, and extensions transfer 100%".to_string(),
                    "Firefox NSS (key4.db) is independent of Windows DPAPI across machines".to_string(),
                ],
                limitations_items: vec![
                    "If a Primary Password is enabled in Firefox, enter it once after restore".to_string(),
                ],
            });
        }
        super::browsers::BrowserCredentialMode::ChromiumDpapiV10
        | super::browsers::BrowserCredentialMode::ChromiumAppBoundV20 => {
            portability.has_dpapi = true;
            let is_v20 = discovery.credential_mode
                == super::browsers::BrowserCredentialMode::ChromiumAppBoundV20;
            let code = if is_v20 {
                "chromium_app_bound_v20"
            } else {
                "chromium_dpapi_v10"
            };
            if !portability.warnings.iter().any(|w| w.code == code) {
                let msg = if is_v20 {
                    "Uses Chromium v127+ App-Bound Encryption (v20). CloneBox never bypasses it; bookmarks, history, extensions, and settings transfer 100%, and same-PC logins remain usable. For a new PC, export Passwords.csv (attached AES-256-GCM encrypted) or sign in again."
                } else {
                    "Uses Windows DPAPI (v10). Bookmarks, history, extensions, and settings transfer 100%, and same-PC logins remain usable. For a new PC, export Passwords.csv (attached AES-256-GCM encrypted) or sign in again."
                };
                portability.warnings.push(PortabilityWarning {
                    code: code.to_string(),
                    severity: "medium".to_string(),
                    message: msg.to_string(),
                });
            }
            if !portability.is_uwp
                && !portability.has_drivers
                && !portability.has_services
                && !portability.is_msi_bound
            {
                portability.portability_tier = "relocatable_remap".to_string();
            }
            portability.verdict = Some(PortabilityVerdict {
                success_confidence: SuccessConfidence::Medium,
                success_range_label: "75–90%".to_string(),
                recommendation: PortabilityRecommendation::RecommendedWithNotes,
                will_work_items: vec![
                    "Bookmarks, history, extensions, settings, and cache transfer 100%".to_string(),
                    "Saved logins and sessions work 100% on the same Windows account and PC".to_string(),
                ],
                limitations_items: vec![
                    if is_v20 {
                        "New PC requires re-login due to Chromium App-Bound Encryption v20 (or attach exported Passwords.csv encrypted with AES-256-GCM)".to_string()
                    } else {
                        "New PC requires re-login due to Windows DPAPI v10 (or attach exported Passwords.csv encrypted with AES-256-GCM)".to_string()
                    },
                ],
            });
        }
    }
}

fn extract_exe_path_from_icon_str(raw: &str) -> Option<PathBuf> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let no_idx = match trimmed.rfind(',') {
        Some(idx) if trimmed[idx + 1..].trim().parse::<i32>().is_ok() => &trimmed[..idx],
        _ => trimmed,
    };
    let clean = no_idx.trim().trim_matches('"').trim();
    if clean.is_empty() {
        return None;
    }
    let p = PathBuf::from(clean);
    if p.is_file()
        && p.extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
    {
        Some(p)
    } else {
        None
    }
}

pub fn collect_app_footprint_with_context(
    app_id: &str,
    apps: &[InstalledApp],
    stacks: &[DevStack],
    custom_app: Option<&CustomAppEntry>,
    override_cfg: Option<&AppFootprintOverride>,
    roots: &DiscoveryRoots,
) -> Option<AppFootprint> {
    if app_id.trim().is_empty() {
        return None;
    }
    let matched_app = apps.iter().find(|a| a.id == app_id);
    let matched_stack = if matched_app.is_some() {
        matched_app
            .and_then(|a| a.recipe_id.as_deref())
            .and_then(|rid| stacks.iter().find(|s| s.recipe_id == rid || s.id == rid))
    } else {
        stacks
            .iter()
            .find(|s| s.id == app_id || s.recipe_id == app_id)
    };

    if matched_app.is_none() && matched_stack.is_none() && custom_app.is_none() {
        return None;
    }

    let recipes = super::recipes::builtin_recipes();
    let matched_recipe = matched_app
        .and_then(|a| a.recipe_id.as_deref())
        .or_else(|| matched_stack.map(|s| s.recipe_id.as_str()))
        .and_then(|rid| recipes.iter().find(|r| r.id == rid));

    let app_name = matched_app
        .map(|a| a.name.clone())
        .or_else(|| custom_app.map(|c| c.name.clone()))
        .or_else(|| matched_stack.map(|s| s.name.clone()))?;
    let publisher = matched_app
        .map(|a| a.publisher.clone())
        .or_else(|| custom_app.map(|c| c.publisher.clone()))
        .unwrap_or_default();
    let version = matched_app
        .map(|a| a.version.clone())
        .filter(|v| !v.is_empty())
        .or_else(|| custom_app.map(|c| c.version.clone()).filter(|v| !v.is_empty()))
        .or_else(|| matched_stack.and_then(|s| s.version.clone()));
    let icon_base64 = matched_app
        .and_then(|a| a.icon_base64.clone())
        .or_else(|| custom_app.and_then(|c| c.icon_base64.clone()));

    // Microsoft Store / MSIX / UWP fast-path: NEVER copy DRM/TrustedInstaller-protected WindowsApps;
    // collect strictly portable user data & cache layers under %LOCALAPPDATA%\Packages\<PackageFamilyName>.
    let is_msstore_app = app_id.starts_with("msstore::")
        || matched_app
            .and_then(|a| a.registry_key.as_deref())
            .is_some_and(|rk| rk.to_ascii_uppercase().starts_with("APPX\\"));
    if is_msstore_app {
        let pfn = app_id
            .strip_prefix("msstore::")
            .filter(|s| !s.trim().is_empty())
            .map(str::to_string)
            .or_else(|| {
                matched_app
                    .and_then(|a| a.registry_key.as_deref())
                    .and_then(|rk| rk.rsplit('\\').next())
                    .map(str::to_string)
            });
        let pkg_data_root = pfn
            .as_deref()
            .zip(roots.localappdata.as_deref())
            .map(|(p, l)| l.join("Packages").join(p))
            .filter(|p| p.is_dir());

        let (mem_tuples, cache_tuples) = pkg_data_root
            .as_deref()
            .map(super::store_apps::build_store_app_data_layers)
            .unwrap_or_default();

        let mut memory_items: Vec<MemorySubItem> = mem_tuples
            .into_iter()
            .map(|(subkey, label, path, size_bytes)| MemorySubItem {
                subkey,
                label,
                path,
                size_bytes,
                selected_by_default: true,
                confidence: Some(ConfidenceLevel::Confirmed),
                reason: Some("Microsoft Store / MSIX user data layer".to_string()),
            })
            .collect();
        let mut cache_paths: Vec<HeavyDirInfo> = cache_tuples
            .into_iter()
            .map(|(id, label, path, size_bytes)| HeavyDirInfo {
                id,
                label,
                path,
                size_bytes,
                safety: RelocationSafety::Relocatable,
                env_var_name: None,
                description: Some("Disposable Microsoft Store / MSIX cache".to_string()),
                confidence: Some(ConfidenceLevel::Confirmed),
                reason: Some("Store app cache separated from portable user data".to_string()),
            })
            .collect();

        let mut seen_store_paths: HashSet<String> = memory_items
            .iter()
            .map(|m| normalize_path_lower(Path::new(&m.path)))
            .chain(cache_paths.iter().map(|c| normalize_path_lower(Path::new(&c.path))))
            .collect();
        let store_home = infer_home_dir_from_roots(roots);
        let store_has_ai_dotdir = discover_ai_desktop_extra_layers(
            &app_name,
            matched_app.map(|a| a.install_location.as_str()),
            store_home.as_deref(),
            roots.appdata.as_deref(),
            roots.localappdata.as_deref(),
            &mut memory_items,
            &mut cache_paths,
            &mut seen_store_paths,
        );

        let has_dpapi = memory_items
            .iter()
            .any(|m| check_local_state_dpapi(Path::new(&m.path)));
        let (range_label, mut will_work_items, mut limitations_items) =
            super::store_apps::build_store_app_portability_verdict("Store", has_dpapi);
        if store_has_ai_dotdir {
            will_work_items.insert(
                0,
                "AI conversations, brain artifacts, scripts, skills, rules, MCP configs, and settings restore 100% (tokenized via {{USER_PROFILE}})".to_string(),
            );
            if !limitations_items.iter().any(|s| s.contains("DPAPI")) {
                limitations_items.push(
                    "DPAPI-encrypted sign-in tokens may require a 1-time re-login on a brand-new PC".to_string(),
                );
            }
        }

        let mut warnings = vec![PortabilityWarning {
            code: "uwp_sandbox".to_string(),
            severity: "high".to_string(),
            message: "Microsoft Store / MSIX binary under WindowsApps is DRM/TrustedInstaller-protected. CloneBox backs up user data under %LOCALAPPDATA%\\Packages cleanly and recommends reinstalling the app via `winget --source msstore` or Microsoft Store.".to_string(),
        }];
        if has_dpapi {
            warnings.push(PortabilityWarning {
                code: "dpapi_machine_bound".to_string(),
                severity: "medium".to_string(),
                message: "WAM/DPAPI session tokens inside package data may require a one-time sign-in on a new PC.".to_string(),
            });
        }

        let relocation_items = cache_paths.clone();
        let mem_bytes: u64 = memory_items.iter().map(|m| m.size_bytes).sum();
        let cache_bytes: u64 = cache_paths.iter().map(|c| c.size_bytes).sum();
        let mut fp = AppFootprint {
            app_id: app_id.to_string(),
            app_name,
            version,
            icon_base64,
            install_location: None,
            runtime_size_bytes: 0,
            memory_items: std::mem::take(&mut memory_items),
            cache_paths: std::mem::take(&mut cache_paths),
            registry_keys: Vec::new(),
            shortcuts: Vec::new(),
            env_vars: Vec::new(),
            linked_app_ids: Vec::new(),
            total_size_bytes: mem_bytes.saturating_add(cache_bytes),
            relocation_items,
            portability: Some(PortabilityAssessment {
                warnings,
                requires_admin: false,
                has_dpapi,
                has_services: false,
                has_com: false,
                is_uwp: true,
                has_drivers: false,
                is_msi_bound: false,
                portability_tier: "system_bound".to_string(),
                verdict: Some(PortabilityVerdict {
                    success_confidence: SuccessConfidence::Medium,
                    success_range_label: range_label,
                    recommendation: PortabilityRecommendation::RecommendedWithNotes,
                    will_work_items,
                    limitations_items,
                }),
            }),
        };
        apply_footprint_override(&mut fp, custom_app, override_cfg);
        return Some(fp);
    }

    let raw_install_location = matched_app
        .map(|a| a.install_location.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| {
            custom_app
                .map(|c| c.install_location.trim().to_string())
                .filter(|s| !s.is_empty())
        })
        .or_else(|| matched_stack.and_then(|s| s.root_path.clone()));

    let install_location = raw_install_location.filter(|p| {
        let path = Path::new(p);
        path.exists() && !is_broad_system_root(path)
    });

    let mut memory_items: Vec<MemorySubItem> = Vec::new();
    let mut cache_paths: Vec<HeavyDirInfo> = Vec::new();
    let mut seen_paths: HashSet<String> = HashSet::new();

    if let Some(ref inst) = install_location {
        seen_paths.insert(normalize_path_lower(Path::new(inst)));
    }

    // Add stack heavy dirs if associated with a recipe/stack
    if let Some(stack) = matched_stack {
        for hd in &stack.heavy_dirs {
            let p = Path::new(&hd.path);
            let norm = normalize_path_lower(p);
            let is_cache = matched_recipe
                .and_then(|r| r.heavy_dirs.iter().find(|hr| hr.id == hd.id))
                .map(|hr| hr.is_cache)
                .unwrap_or_else(|| is_cache_folder_name(&hd.label));

            if p.exists() && seen_paths.insert(norm) {
                if is_cache {
                    cache_paths.push(hd.clone());
                } else {
                    memory_items.push(MemorySubItem {
                        subkey: hd.id.clone(),
                        label: hd.label.clone(),
                        path: hd.path.clone(),
                        size_bytes: hd.size_bytes,
                        selected_by_default: true,
                        confidence: hd.confidence.or(Some(ConfidenceLevel::Confirmed)),
                        reason: hd
                            .reason
                            .clone()
                            .or_else(|| Some("Dev stack recipe directory".to_string())),
                    });
                }
            }
        }
    }

    // Resolve primary executable & PE metadata aliases (InternalName, OriginalFilename, FileDescription)
    let primary_exe_path: Option<PathBuf> = custom_app
        .and_then(|c| c.executable_path.as_deref())
        .or_else(|| matched_app.and_then(|a| a.executable_path.as_deref()))
        .map(PathBuf::from)
        .filter(|p| p.is_file())
        .or_else(|| {
            matched_app
                .map(|a| a.display_icon.as_str())
                .and_then(extract_exe_path_from_icon_str)
        })
        .or_else(|| {
            install_location
                .as_deref()
                .and_then(|inst| scan_exes_in_dir(Path::new(inst)).into_iter().next())
        });

    let mut pe_aliases: Vec<String> = Vec::new();
    let mut exe_names: Vec<String> = Vec::new();
    if let Some(ref exe_p) = primary_exe_path {
        let pe_meta = read_pe_version_info(exe_p);
        pe_aliases = extract_pe_alias_names(&pe_meta, Some(exe_p));
        if let Some(fname) = exe_p.file_name().and_then(|n| n.to_str()) {
            exe_names.push(fname.to_string());
        }
        if let Some(ref orig) = pe_meta.original_filename {
            if orig.to_ascii_lowercase().ends_with(".exe")
                && !exe_names.iter().any(|x| x.eq_ignore_ascii_case(orig))
            {
                exe_names.push(orig.clone());
            }
        }
    }

    // Infer Steam AppID from custom_app or install_location fingerprints
    let detected_steam_app_id = custom_app
        .and_then(|c| c.steam_app_id.clone())
        .or_else(|| {
            install_location
                .as_deref()
                .and_then(|inst| parse_game_fingerprints(Path::new(inst), &[]).steam_app_id)
        });

    // Deep scan: Engine parsers (Unity/Unreal/Electron/Godot), Games DB, PE aliases,
    // 2-level vendor scan, Windows integration (VirtualStore/Common Files), Steam userdata, In-Folder saves
    let mut explicit_registry_keys: Vec<(String, String)> = Vec::new();
    let app_lower = app_name.to_ascii_lowercase();
    let inst_str_lower = install_location
        .as_deref()
        .map(|s| s.replace('/', "\\").to_ascii_lowercase())
        .unwrap_or_default();
    let matched_recipe_id = matched_recipe.map(|r| r.id.as_str());
    if matched_recipe_id == Some("visual_studio")
        || app_lower.contains("visual studio")
        || inst_str_lower.contains(r"\microsoft visual studio\")
        || inst_str_lower.contains(r"\windows kits\")
    {
        explicit_registry_keys.push((
            "HKLM".to_string(),
            r"SOFTWARE\Microsoft\VisualStudio\Setup".to_string(),
        ));
        explicit_registry_keys.push((
            "HKLM".to_string(),
            r"SOFTWARE\WOW6432Node\Microsoft\VisualStudio\SxS\VS7".to_string(),
        ));
        explicit_registry_keys.push((
            "HKLM".to_string(),
            r"SOFTWARE\WOW6432Node\Microsoft\Windows Kits\Installed Roots".to_string(),
        ));
    }
    let skip_app_deep_scan = matched_recipe_id == Some("dev_dotfiles")
        && matched_app.is_none()
        && custom_app.is_none();
    let in_folder_save_paths = if skip_app_deep_scan {
        Vec::new()
    } else {
        scan_deep_layers_with_meta(
            roots,
            &app_name,
            &publisher,
            install_location.as_deref().map(Path::new),
            detected_steam_app_id.as_deref(),
            &pe_aliases,
            &mut memory_items,
            &mut cache_paths,
            &mut seen_paths,
            &mut explicit_registry_keys,
        )
    };

    let runtime_size_bytes = install_location
        .as_deref()
        .map(|p| dir_size_excluding_children(Path::new(p), &in_folder_save_paths))
        .or_else(|| matched_app.map(|a| a.estimated_size_bytes))
        .unwrap_or(0);

    // Registry keys (Uninstall + Software + 2-level vendor + App Paths + Services + CLSID + custom stack)
    let primary_reg = matched_app.and_then(|a| a.registry_key.as_deref());
    let mut registry_keys = super::registry::find_matching_registry_keys_deep(
        &app_name,
        &publisher,
        primary_reg,
        install_location.as_deref(),
        &exe_names,
        &pe_aliases,
        &explicit_registry_keys,
    );
    let custom_match = matched_stack.and_then(|s| {
        if s.is_custom {
            crate::vault::load_settings_default()
                .custom_dev_stacks
                .into_iter()
                .find(|c| c.id == s.id || c.id == s.recipe_id)
        } else {
            None
        }
    });
    if let Some(ref custom) = custom_match {
        for raw_key in &custom.registry_keys {
            if let Ok((hive, sub)) = super::registry::split_hive_and_path(raw_key) {
                if !registry_keys
                    .iter()
                    .any(|r| r.hive.eq_ignore_ascii_case(hive) && r.key_path.eq_ignore_ascii_case(&sub))
                {
                    registry_keys.push(RegistryEntry {
                        hive: hive.to_string(),
                        key_path: sub.clone(),
                        value_count: 0,
                        tokenized_path: Some(format!("{}\\{}", hive, sub)),
                        confidence: Some(ConfidenceLevel::Confirmed),
                        reason: Some("Custom dev stack registry key".to_string()),
                    });
                }
            }
        }
    }

    // Shortcuts
    let shortcuts = find_matching_shortcuts(&app_name, install_location.as_deref());

    // ENV vars
    let mut recipe_env_names: Vec<String> = matched_recipe
        .map(|r| r.env_var_names.clone())
        .unwrap_or_default();
    if let Some(ref custom) = custom_match {
        for ev_name in &custom.env_var_names {
            if !recipe_env_names
                .iter()
                .any(|n| n.eq_ignore_ascii_case(ev_name))
            {
                recipe_env_names.push(ev_name.clone());
            }
        }
    }
    let all_env = super::registry::read_env_vars();
    let env_vars = match_env_vars_for_target(
        &all_env,
        &app_name,
        install_location.as_deref(),
        &recipe_env_names,
    );

    // Linked apps/stacks (include both detected stacks and matching installed apps like Android Studio/VS Code)
    let mut linked_app_ids: Vec<String> = matched_app
        .map(|a| a.linked_app_ids.clone())
        .unwrap_or_default();
    if let Some(stack) = matched_stack {
        for sid in &stack.linked_stack_ids {
            let sid_detected = stacks
                .iter()
                .any(|other| (other.id == *sid || other.recipe_id == *sid) && other.detected);
            if sid_detected && !linked_app_ids.contains(sid) {
                linked_app_ids.push(sid.clone());
            }
        }
        // Also link installed apps matching the stack recipe keywords (e.g. Android Studio app when Flutter is inspected)
        if let Some(recipe) = matched_recipe {
            for other_app in apps {
                let lower = other_app.name.to_ascii_lowercase();
                if other_app.id != app_id
                    && recipe.app_match_keywords.iter().any(|kw| lower.contains(kw))
                    && !linked_app_ids.contains(&other_app.id)
                {
                    linked_app_ids.push(other_app.id.clone());
                }
            }
        }
    }

    // Relocation items
    let mut relocation_items: Vec<HeavyDirInfo> = Vec::new();
    if let Some(ref inst) = install_location {
        let safety = super::recipes::classify_relocation_safety(inst, None, false);
        relocation_items.push(HeavyDirInfo {
            id: format!("{}_install", app_id),
            label: format!("{} (Install Root)", app_name),
            path: inst.clone(),
            size_bytes: runtime_size_bytes,
            safety,
            env_var_name: None,
            description: Some("Primary application installation directory".to_string()),
            confidence: Some(ConfidenceLevel::Confirmed),
            reason: Some("Primary application install root".to_string()),
        });
    }
    if let Some(stack) = matched_stack {
        for hd in &stack.heavy_dirs {
            if Path::new(&hd.path).exists()
                && !relocation_items
                    .iter()
                    .any(|r| r.path.eq_ignore_ascii_case(&hd.path))
            {
                relocation_items.push(hd.clone());
            }
        }
    }
    for c in &cache_paths {
        if !relocation_items
            .iter()
            .any(|r| r.path.eq_ignore_ascii_case(&c.path))
        {
            relocation_items.push(c.clone());
        }
    }

    let home_dir = infer_home_dir_from_roots(roots);
    let ai_has_agent_dotdir = discover_ai_desktop_extra_layers(
        &app_name,
        install_location.as_deref(),
        home_dir.as_deref(),
        roots.appdata.as_deref(),
        roots.localappdata.as_deref(),
        &mut memory_items,
        &mut cache_paths,
        &mut seen_paths,
    );
    let ide_has_extra_layers = discover_ide_extra_layers(
        &app_name,
        install_location.as_deref(),
        home_dir.as_deref(),
        roots.appdata.as_deref(),
        roots.localappdata.as_deref(),
        &mut memory_items,
        &mut cache_paths,
        &mut seen_paths,
    );

    let mut portability_val = assess_portability_with_recipe(
        install_location.as_deref(),
        primary_exe_path.as_deref(),
        &memory_items,
        &registry_keys,
        matched_recipe_id,
    );
    if ai_has_agent_dotdir {
        apply_ai_agent_verdict_notes(&mut portability_val);
    }
    if ide_has_extra_layers {
        apply_ide_verdict_notes(&mut portability_val);
    }

    let detected_browser_family = super::browsers::detect_browser_family(
        &app_name,
        install_location.as_deref(),
        primary_exe_path.as_deref().and_then(|p| p.to_str()),
    );
    if let Some(bf) = detected_browser_family {
        enrich_browser_footprint(bf, &mut memory_items, &mut cache_paths, &mut portability_val);
        for c in &cache_paths {
            if !relocation_items
                .iter()
                .any(|r| r.path.eq_ignore_ascii_case(&c.path))
            {
                relocation_items.push(c.clone());
            }
        }
    }

    let mem_bytes: u64 = memory_items.iter().map(|m| m.size_bytes).sum();
    let cache_bytes: u64 = cache_paths.iter().map(|c| c.size_bytes).sum();
    let total_size_bytes = runtime_size_bytes
        .saturating_add(mem_bytes)
        .saturating_add(cache_bytes);

    let mut fp = AppFootprint {
        app_id: app_id.to_string(),
        app_name,
        version,
        icon_base64,
        install_location,
        runtime_size_bytes,
        memory_items,
        cache_paths,
        registry_keys,
        shortcuts,
        env_vars,
        linked_app_ids,
        total_size_bytes,
        relocation_items,
        portability: Some(portability_val),
    };

    apply_footprint_override(&mut fp, custom_app, override_cfg);
    // Re-evaluate portability after custom path overrides (e.g. user added/removed DPAPI profile path)
    let mut updated_portability = assess_portability_with_recipe(
        fp.install_location.as_deref(),
        primary_exe_path.as_deref(),
        &fp.memory_items,
        &fp.registry_keys,
        matched_recipe_id,
    );
    if let Some(bf) = detected_browser_family {
        let mut dummy_mem = fp.memory_items.clone();
        let mut dummy_cache = fp.cache_paths.clone();
        enrich_browser_footprint(bf, &mut dummy_mem, &mut dummy_cache, &mut updated_portability);
    }
    if ai_has_agent_dotdir {
        apply_ai_agent_verdict_notes(&mut updated_portability);
    }
    if ide_has_extra_layers {
        apply_ide_verdict_notes(&mut updated_portability);
    }
    fp.portability = Some(updated_portability);
    Some(fp)
}

/// Inspect the deep disk, memory, cache, registry, shortcut, and ENV footprint of an app or dev stack.
pub fn collect_app_footprint(
    app_id: &str,
    apps: &[InstalledApp],
    stacks: &[DevStack],
) -> Option<AppFootprint> {
    let settings = crate::vault::load_settings_default();
    let custom_app = settings.custom_apps.iter().find(|c| c.id == app_id);
    let override_cfg = settings.app_path_overrides.get(app_id);
    let roots = DiscoveryRoots::from_system_env();
    collect_app_footprint_with_context(app_id, apps, stacks, custom_app, override_cfg, &roots)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::AppCategory;

    fn make_temp_test_dir(prefix: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "clonebox_test_{}_{}_{}",
            prefix,
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn dir_size_safe_counts_real_files_and_ignores_junctions_and_symlinks() {
        let root = make_temp_test_dir("dirsize");
        let sub = root.join("sub");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(root.join("a.bin"), vec![1u8; 100]).unwrap();
        std::fs::write(sub.join("b.bin"), vec![2u8; 250]).unwrap();

        #[cfg(target_os = "windows")]
        {
            // Create a cyclic directory junction inside `sub` pointing back to `root`
            let junction_path = sub.join("loop_junction");
            let _ = std::process::Command::new("cmd")
                .args([
                    "/C",
                    "mklink",
                    "/J",
                    &junction_path.to_string_lossy(),
                    &root.to_string_lossy(),
                ])
                .output();
        }

        let size = dir_size_safe(&root);
        assert_eq!(size, 350);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn collect_app_footprint_supports_apps_and_stacks() {
        let root = make_temp_test_dir("fp");
        std::fs::write(root.join("tool.exe"), vec![0u8; 512]).unwrap();

        let app = InstalledApp {
            id: "demo-tool".to_string(),
            name: "CloneBoxDemoTool".to_string(),
            version: "1.0.0".to_string(),
            publisher: "CloneBox".to_string(),
            install_location: root.to_string_lossy().to_string(),
            display_icon: String::new(),
            icon_base64: None,
            uninstall_string: Some("uninstall.exe".to_string()),
            estimated_size_bytes: 512,
            install_date: None,
            category: AppCategory::App,
            registry_key: None,
            linked_app_ids: vec![],
            recipe_id: None,
            app_group: "apps".to_string(),
            is_running: false,
            is_custom: false,
            executable_path: None,
            protection: None,
            browser_family: None,
        };

        let fp = collect_app_footprint("demo-tool", &[app], &[]).expect("footprint");
        assert_eq!(fp.app_id, "demo-tool");
        assert_eq!(fp.runtime_size_bytes, 512);
        assert!(fp.total_size_bytes >= 512);
        assert!(!fp.relocation_items.is_empty());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn collect_app_footprint_has_zero_cross_app_contamination() {
        let root = make_temp_test_dir("fp_isolation");
        let dir_a = root.join("Demo");
        let dir_b = root.join("DemoPro");
        std::fs::create_dir_all(&dir_a).unwrap();
        std::fs::create_dir_all(&dir_b).unwrap();
        std::fs::write(dir_a.join("a.exe"), vec![1u8; 128]).unwrap();
        std::fs::write(dir_b.join("b.exe"), vec![2u8; 2048]).unwrap();

        let app_a = InstalledApp {
            id: "demo-app-a".to_string(),
            name: "CloneBoxUniqueAlphaApp".to_string(),
            version: "1.0".to_string(),
            publisher: "VendorA".to_string(),
            install_location: dir_a.to_string_lossy().to_string(),
            display_icon: String::new(),
            icon_base64: None,
            uninstall_string: Some("unins000.exe".to_string()),
            estimated_size_bytes: 128,
            install_date: None,
            category: AppCategory::App,
            registry_key: None,
            linked_app_ids: vec![],
            recipe_id: None,
            app_group: "apps".to_string(),
            is_running: false,
            is_custom: false,
            executable_path: None,
            protection: None,
            browser_family: None,
        };
        let app_b = InstalledApp {
            id: "demo-app-b".to_string(),
            name: "CloneBoxUniqueBetaApp".to_string(),
            version: "2.0".to_string(),
            publisher: "VendorB".to_string(),
            install_location: dir_b.to_string_lossy().to_string(),
            display_icon: String::new(),
            icon_base64: None,
            uninstall_string: Some("unins000.exe".to_string()),
            estimated_size_bytes: 2048,
            install_date: None,
            category: AppCategory::App,
            registry_key: None,
            linked_app_ids: vec![],
            recipe_id: None,
            app_group: "apps".to_string(),
            is_running: false,
            is_custom: false,
            executable_path: None,
            protection: None,
            browser_family: None,
        };

        let fp_a = collect_app_footprint("demo-app-a", &[app_a.clone(), app_b.clone()], &[])
            .expect("footprint for app A");
        assert_eq!(fp_a.app_id, "demo-app-a");
        assert_eq!(fp_a.app_name, "CloneBoxUniqueAlphaApp");
        assert_eq!(fp_a.runtime_size_bytes, 128);
        assert_eq!(
            fp_a.install_location.as_deref(),
            Some(dir_a.to_string_lossy().as_ref())
        );
        assert!(fp_a
            .relocation_items
            .iter()
            .all(|r| !r.path.contains("DemoPro")));
        assert!(collect_app_footprint("", &[app_a, app_b], &[]).is_none());

        let env_list = vec![
            EnvVarEntry {
                scope: "user".to_string(),
                name: "OTHER_APP_HOME".to_string(),
                value: dir_b.to_string_lossy().to_string(),
                is_path_list: false,
                matched_tokens: vec![],
            },
            EnvVarEntry {
                scope: "user".to_string(),
                name: "ALPHA_HOME".to_string(),
                value: dir_a.to_string_lossy().to_string(),
                is_path_list: false,
                matched_tokens: vec![],
            },
        ];
        let matched_envs = match_env_vars_for_target(
            &env_list,
            "CloneBoxUniqueAlphaApp",
            Some(dir_a.to_string_lossy().as_ref()),
            &[],
        );
        assert_eq!(matched_envs.len(), 1);
        assert_eq!(matched_envs[0].name, "ALPHA_HOME");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn create_and_read_windows_shortcut_roundtrip() {
        let root = make_temp_test_dir("lnk");
        let target = root.join("sample.exe");
        std::fs::write(&target, b"MZ").unwrap();
        let lnk = root.join("Sample.lnk");

        create_windows_shortcut(
            &lnk,
            &target.to_string_lossy(),
            Some("--minimized"),
            Some(&target.to_string_lossy()),
        )
        .expect("create shortcut");

        let parsed = read_windows_shortcut(&lnk, "Desktop").expect("read shortcut");
        assert_eq!(parsed.name, "Sample");
        assert_eq!(parsed.location, "Desktop");
        assert_eq!(parsed.arguments.as_deref(), Some("--minimized"));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn scan_appdata_layers_preserves_root_memory_alongside_cache() {
        let root = make_temp_test_dir("appdata_mixed");
        let local = root.join("Local");
        let app_dir = local.join("Softdeluxe").join("Free Download Manager");
        std::fs::create_dir_all(app_dir.join("cache")).unwrap();
        std::fs::create_dir_all(app_dir.join("logs")).unwrap();
        std::fs::create_dir_all(app_dir.join("backup")).unwrap();

        std::fs::write(app_dir.join("db.sqlite"), vec![1u8; 400]).unwrap();
        std::fs::write(app_dir.join("settings.ini"), b"[General]\nTheme=Dark\n").unwrap();
        std::fs::write(app_dir.join("backup").join("state.dat"), vec![2u8; 150]).unwrap();
        std::fs::write(app_dir.join("cache").join("blob.bin"), vec![9u8; 2000]).unwrap();
        std::fs::write(app_dir.join("logs").join("fdm.log"), vec![8u8; 500]).unwrap();

        let mut memory_items = Vec::new();
        let mut cache_paths = Vec::new();
        let mut seen = HashSet::new();
        scan_appdata_layers_in_roots(
            vec![("Local", local)],
            "Free Download Manager",
            "Softdeluxe",
            &mut memory_items,
            &mut cache_paths,
            &mut seen,
        );

        assert_eq!(cache_paths.len(), 2, "expected cache and logs dirs in cache_paths");
        assert_eq!(
            memory_items.len(),
            1,
            "expected Data_Local memory item even when cache/logs children exist"
        );
        assert_eq!(memory_items[0].subkey, "Data_Local");
        assert_eq!(memory_items[0].path, app_dir.to_string_lossy());
        // Must count db.sqlite (400) + settings.ini (21) + backup/state.dat (150) WITHOUT double-counting cache/logs (2500)
        assert_eq!(memory_items[0].size_bytes, 400 + 21 + 150);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn probe_custom_app_source_supports_exe_and_dir_with_steam_fingerprints() {
        let root = make_temp_test_dir("probe_game");
        let game_dir = root.join("Hollow Knight");
        let saves_dir = game_dir.join("TENOKE").join("storage");
        let appdata = root.join("AppData");
        let emu_save = appdata.join("Goldberg SteamEmu Saves").join("367520");
        std::fs::create_dir_all(&saves_dir).unwrap();
        std::fs::create_dir_all(&emu_save).unwrap();

        let exe_path = game_dir.join("hollow_knight.exe");
        let helper_exe = game_dir.join("UnityCrashHandler64.exe");
        std::fs::write(&exe_path, vec![0x4Du8, 0x5A, 0x90, 0x00, 1, 2, 3, 4]).unwrap();
        std::fs::write(&helper_exe, b"MZ").unwrap();
        std::fs::write(game_dir.join("UnityPlayer.dll"), b"unity").unwrap();
        std::fs::write(game_dir.join("tenoke.ini"), b"[TENOKE]\nAppId=367520\n").unwrap();
        std::fs::write(saves_dir.join("user1.dat"), vec![1u8; 300]).unwrap();
        std::fs::write(emu_save.join("save.bin"), vec![2u8; 120]).unwrap();

        let roots = DiscoveryRoots {
            appdata: Some(appdata),
            ..Default::default()
        };

        // 1. Folder probe picks primary exe over crash handler & detects Tenoke + Steam AppID + game saves
        let dir_probe =
            probe_custom_app_source_with_roots(&game_dir.to_string_lossy(), &roots).expect("dir probe");
        assert_eq!(dir_probe.suggested_app.app_group, "games");
        assert_eq!(dir_probe.suggested_app.steam_app_id.as_deref(), Some("367520"));
        assert_eq!(dir_probe.suggested_app.engine_hint.as_deref(), Some("tenoke"));
        assert_eq!(
            dir_probe.suggested_app.executable_path.as_deref(),
            Some(exe_path.to_string_lossy().as_ref())
        );
        assert!(dir_probe.detected_exes.len() >= 1);
        assert!(dir_probe
            .preview_footprint
            .memory_items
            .iter()
            .any(|m| m.subkey == "GoldbergSaves" && m.size_bytes == 120));
        assert!(dir_probe
            .preview_footprint
            .memory_items
            .iter()
            .any(|m| m.subkey.starts_with("InFolder_") && m.size_bytes == 300));
        // Runtime excludes in-folder save (300) so total is not double-counted
        assert_eq!(
            dir_probe.preview_footprint.runtime_size_bytes,
            8 + 2 + 5 + b"[TENOKE]\nAppId=367520\n".len() as u64
        );

        // 2. Direct .exe probe also works and preserves exact executable_path
        let exe_probe =
            probe_custom_app_source_with_roots(&exe_path.to_string_lossy(), &roots).expect("exe probe");
        assert_eq!(
            exe_probe.suggested_app.executable_path.as_deref(),
            Some(exe_path.to_string_lossy().as_ref())
        );
        assert_eq!(exe_probe.suggested_app.steam_app_id.as_deref(), Some("367520"));

        // 3. Empty folder without .exe fails clearly
        let empty_dir = root.join("Empty");
        std::fs::create_dir_all(&empty_dir).unwrap();
        assert!(probe_custom_app_source_with_roots(&empty_dir.to_string_lossy(), &roots).is_err());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn deep_game_save_discovery_covers_saved_games_docs_locallow_codex_steam_and_unreal() {
        let root = make_temp_test_dir("deep_saves");
        let appdata = root.join("AppData");
        let localappdata = root.join("LocalAppData");
        let locallow = root.join("LocalLow");
        let saved_games = root.join("SavedGames");
        let docs = root.join("Documents");
        let my_games = docs.join("My Games");
        let pub_docs = root.join("PublicDocs");
        let steam_userdata = root.join("SteamUserdata");

        std::fs::create_dir_all(saved_games.join("My Game")).unwrap();
        std::fs::write(saved_games.join("My Game").join("slot0.sav"), vec![1u8; 50]).unwrap();

        std::fs::create_dir_all(my_games.join("My Game")).unwrap();
        std::fs::write(my_games.join("My Game").join("prefs.ini"), vec![2u8; 30]).unwrap();

        std::fs::create_dir_all(locallow.join("StudioX").join("My Game")).unwrap();
        std::fs::write(
            locallow.join("StudioX").join("My Game").join("player.dat"),
            vec![3u8; 40],
        )
        .unwrap();

        std::fs::create_dir_all(pub_docs.join("Steam").join("CODEX").join("123456")).unwrap();
        std::fs::write(
            pub_docs
                .join("Steam")
                .join("CODEX")
                .join("123456")
                .join("codex.sav"),
            vec![4u8; 60],
        )
        .unwrap();

        std::fs::create_dir_all(steam_userdata.join("987654").join("123456").join("remote"))
            .unwrap();
        std::fs::write(
            steam_userdata
                .join("987654")
                .join("123456")
                .join("remote")
                .join("cloud.bin"),
            vec![5u8; 70],
        )
        .unwrap();

        let ue_saved = localappdata.join("MyGame").join("Saved");
        std::fs::create_dir_all(ue_saved.join("SaveGames")).unwrap();
        std::fs::create_dir_all(ue_saved.join("Logs")).unwrap();
        std::fs::write(ue_saved.join("SaveGames").join("auto.sav"), vec![6u8; 80]).unwrap();
        std::fs::write(ue_saved.join("Logs").join("ue.log"), vec![7u8; 900]).unwrap();

        let roots = DiscoveryRoots {
            appdata: Some(appdata),
            localappdata: Some(localappdata),
            locallow: Some(locallow),
            programdata: None,
            saved_games: Some(saved_games),
            documents: vec![docs],
            public_documents: Some(pub_docs),
            steam_userdata_roots: vec![steam_userdata],
            ..Default::default()
        };

        let mut memory_items = Vec::new();
        let mut cache_paths = Vec::new();
        let mut seen = HashSet::new();
        scan_deep_layers_in_roots(
            &roots,
            "My Game",
            "StudioX",
            None,
            Some("123456"),
            &mut memory_items,
            &mut cache_paths,
            &mut seen,
        );

        let subkeys: Vec<&str> = memory_items.iter().map(|m| m.subkey.as_str()).collect();
        assert!(subkeys.iter().any(|s| s.starts_with("SavedGames")));
        assert!(subkeys.iter().any(|s| s.starts_with("MyGames")));
        assert!(subkeys.iter().any(|s| s == &"Data_LocalLow"));
        assert!(subkeys.iter().any(|s| s == &"PublicCodexSaves"));
        assert!(subkeys.iter().any(|s| s == &"SteamCloudSaves_987654"));
        assert!(subkeys.iter().any(|s| s == &"SaveGames"));
        assert!(cache_paths.iter().any(|c| c.label.contains("Logs")));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn apply_footprint_override_edits_excludes_and_adds_paths_accurately() {
        let root = make_temp_test_dir("fp_override");
        let inst = root.join("Game");
        let auto_mem = root.join("AutoSave");
        let wrong_mem = root.join("WrongAuto");
        let new_mem = root.join("RealUserSave");
        let custom_cache = root.join("ShaderCache");
        std::fs::create_dir_all(&inst).unwrap();
        std::fs::create_dir_all(&auto_mem).unwrap();
        std::fs::create_dir_all(&wrong_mem).unwrap();
        std::fs::create_dir_all(&new_mem).unwrap();
        std::fs::create_dir_all(&custom_cache).unwrap();

        std::fs::write(inst.join("game.exe"), vec![1u8; 1000]).unwrap();
        std::fs::write(auto_mem.join("s.dat"), vec![2u8; 100]).unwrap();
        std::fs::write(wrong_mem.join("w.dat"), vec![3u8; 200]).unwrap();
        std::fs::write(new_mem.join("real.sav"), vec![4u8; 450]).unwrap();
        std::fs::write(custom_cache.join("dx.bin"), vec![5u8; 300]).unwrap();

        let mut fp = AppFootprint {
            app_id: "custom-test".to_string(),
            app_name: "Test Game".to_string(),
            version: None,
            icon_base64: None,
            install_location: Some(inst.to_string_lossy().to_string()),
            runtime_size_bytes: 1000,
            memory_items: vec![
                MemorySubItem {
                    subkey: "SaveGames".to_string(),
                    label: "Auto Save".to_string(),
                    path: auto_mem.to_string_lossy().to_string(),
                    size_bytes: 100,
                    selected_by_default: true,
                    confidence: Some(ConfidenceLevel::Confirmed),
                    reason: None,
                },
                MemorySubItem {
                    subkey: "WrongOne".to_string(),
                    label: "Wrong Auto".to_string(),
                    path: wrong_mem.to_string_lossy().to_string(),
                    size_bytes: 200,
                    selected_by_default: true,
                    confidence: Some(ConfidenceLevel::Probable),
                    reason: None,
                },
            ],
            cache_paths: Vec::new(),
            registry_keys: Vec::new(),
            shortcuts: Vec::new(),
            env_vars: Vec::new(),
            linked_app_ids: Vec::new(),
            total_size_bytes: 1300,
            relocation_items: Vec::new(),
            portability: None,
        };

        let mut edits = HashMap::new();
        edits.insert("SaveGames".to_string(), new_mem.to_string_lossy().to_string());
        let ov = AppFootprintOverride {
            memory_path_edits: edits,
            custom_paths: vec![crate::models::CustomLayerPath {
                subkey: None,
                label: "Shader Cache".to_string(),
                path: custom_cache.to_string_lossy().to_string(),
                kind: "cache".to_string(),
            }],
            excluded_paths: vec![wrong_mem.to_string_lossy().to_string()],
        };

        apply_footprint_override(&mut fp, None, Some(&ov));
        assert_eq!(fp.memory_items.len(), 1);
        assert_eq!(fp.memory_items[0].path, new_mem.to_string_lossy());
        assert_eq!(fp.memory_items[0].size_bytes, 450);
        assert_eq!(fp.cache_paths.len(), 1);
        assert_eq!(fp.cache_paths[0].size_bytes, 300);
        assert_eq!(fp.total_size_bytes, 1000 + 450 + 300);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn unity_app_info_and_globalgamemanagers_map_locallow_without_publisher() {
        let root = make_temp_test_dir("unity_meta");
        let game_dir = root.join("Hollow Knight");
        let data_dir = game_dir.join("hollow_knight_Data");
        let locallow = root.join("LocalLow");
        let hk_save = locallow.join("Team Cherry").join("Hollow Knight");
        std::fs::create_dir_all(&data_dir).unwrap();
        std::fs::create_dir_all(&hk_save).unwrap();
        std::fs::write(game_dir.join("hollow_knight.exe"), b"MZ").unwrap();
        std::fs::write(data_dir.join("app.info"), "Team Cherry\nHollow Knight\n").unwrap();
        std::fs::write(hk_save.join("user1.dat"), vec![1u8; 220]).unwrap();

        let roots = DiscoveryRoots {
            locallow: Some(locallow),
            ..Default::default()
        };
        let probe = probe_custom_app_source_with_roots(&game_dir.to_string_lossy(), &roots)
            .expect("probe unity app.info");
        assert_eq!(probe.suggested_app.publisher, "Team Cherry");
        assert_eq!(probe.suggested_app.engine_hint.as_deref(), Some("unity"));
        assert!(probe.preview_footprint.memory_items.iter().any(|m| {
            m.path == hk_save.to_string_lossy()
                && m.confidence == Some(ConfidenceLevel::Confirmed)
                && m.selected_by_default
        }));

        // Fallback to globalgamemanagers when app.info is absent
        std::fs::remove_file(data_dir.join("app.info")).unwrap();
        let mut ggm = Vec::new();
        let push_unity_str = |buf: &mut Vec<u8>, s: &str| {
            let b = s.as_bytes();
            buf.extend_from_slice(&(b.len() as u32).to_le_bytes());
            buf.extend_from_slice(b);
            let pad = (4 - (b.len() % 4)) % 4;
            buf.extend(std::iter::repeat(0u8).take(pad));
        };
        ggm.extend_from_slice(&[0u8; 16]);
        push_unity_str(&mut ggm, "Team Cherry");
        push_unity_str(&mut ggm, "Hollow Knight");
        ggm.extend_from_slice(&[0u8; 16]);
        std::fs::write(data_dir.join("globalgamemanagers"), &ggm).unwrap();

        let ggm_info = parse_unity_app_info(&game_dir, Some("Hollow Knight")).expect("ggm fallback");
        assert_eq!(ggm_info.company_name, "Team Cherry");
        assert_eq!(ggm_info.product_name, "Hollow Knight");
        assert_eq!(ggm_info.source, "globalgamemanagers");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn unreal_uproject_and_electron_asar_parsers_map_saves_accurately() {
        let root = make_temp_test_dir("ue_electron");

        // 1. Unreal Engine *.uproject + Engine\ sibling
        let ue_root = root.join("CoolUEGame");
        std::fs::create_dir_all(ue_root.join("Engine")).unwrap();
        std::fs::create_dir_all(ue_root.join("MyProject").join("Content")).unwrap();
        std::fs::write(
            ue_root.join("MyProject").join("MyProject.uproject"),
            br#"{"EngineAssociation":"5.3"}"#,
        )
        .unwrap();
        let local = root.join("Local");
        let ue_saves = local.join("MyProject").join("Saved").join("SaveGames");
        let ue_cfg = local.join("MyProject").join("Saved").join("Config");
        std::fs::create_dir_all(&ue_saves).unwrap();
        std::fs::create_dir_all(&ue_cfg).unwrap();
        std::fs::write(ue_saves.join("slot1.sav"), vec![1u8; 120]).unwrap();
        std::fs::write(ue_cfg.join("Game.ini"), b"[Settings]").unwrap();

        let projs = parse_unreal_project_names(&ue_root);
        assert!(projs.iter().any(|p| p == "MyProject"));

        // 2. Electron app.asar binary header + package.json
        let elec_root = root.join("MyElectronApp");
        std::fs::create_dir_all(elec_root.join("resources")).unwrap();
        let pkg_bytes = br#"{"name":"my-electron-slug","productName":"My Electron App"}"#;
        let idx_json = format!(
            r#"{{"files":{{"package.json":{{"size":{},"offset":"0"}}}}}}"#,
            pkg_bytes.len()
        );
        let idx_bytes = idx_json.as_bytes();
        let json_len = idx_bytes.len() as u32;
        let pad = (4 - (idx_bytes.len() % 4)) % 4;
        let header_size = (8 + idx_bytes.len() + pad) as u32;
        let mut asar = Vec::new();
        asar.extend_from_slice(&4u32.to_le_bytes());
        asar.extend_from_slice(&header_size.to_le_bytes());
        asar.extend_from_slice(&(header_size - 4).to_le_bytes());
        asar.extend_from_slice(&json_len.to_le_bytes());
        asar.extend_from_slice(idx_bytes);
        asar.extend(std::iter::repeat(0u8).take(pad));
        asar.extend_from_slice(pkg_bytes);
        std::fs::write(elec_root.join("resources").join("app.asar"), &asar).unwrap();

        let elec_info = parse_electron_app_info(&elec_root).expect("electron asar");
        assert_eq!(elec_info.name.as_deref(), Some("my-electron-slug"));
        assert_eq!(elec_info.product_name.as_deref(), Some("My Electron App"));

        let roaming = root.join("Roaming");
        let elec_data = roaming.join("my-electron-slug");
        std::fs::create_dir_all(&elec_data).unwrap();
        std::fs::write(elec_data.join("config.json"), b"{}").unwrap();

        let roots = DiscoveryRoots {
            appdata: Some(roaming),
            localappdata: Some(local),
            ..Default::default()
        };
        let mut mem = Vec::new();
        let mut cache = Vec::new();
        let mut seen = HashSet::new();
        let mut exp_reg = Vec::new();
        scan_deep_layers_with_meta(
            &roots,
            "UnrelatedDisplayTitle",
            "",
            Some(&elec_root),
            None,
            &[],
            &mut mem,
            &mut cache,
            &mut seen,
            &mut exp_reg,
        );
        assert!(mem
            .iter()
            .any(|m| m.path == elec_data.to_string_lossy()
                && m.confidence == Some(ConfidenceLevel::Confirmed)));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn vendor_nested_2level_confidence_and_portability_assessment_work() {
        let root = make_temp_test_dir("vendor_portability");
        let local = root.join("Local");
        let vendor_exact = local.join("HiddenStudio").join("Nebula Notes");
        let vendor_fuzzy = local.join("OtherVendor").join("Nebula Notes Backup");
        let broad_ms = local.join("Microsoft").join("Nebula Notes");
        let vstore = local
            .join("VirtualStore")
            .join("Program Files")
            .join("Nebula Notes");
        std::fs::create_dir_all(&vendor_exact).unwrap();
        std::fs::create_dir_all(&vendor_fuzzy).unwrap();
        std::fs::create_dir_all(&broad_ms).unwrap();
        std::fs::create_dir_all(&vstore).unwrap();

        std::fs::write(vendor_exact.join("Local State"), br#"{"os_crypt":{"encrypted_key":"DPAPIxyz"}}"#).unwrap();
        std::fs::write(vendor_fuzzy.join("old.dat"), vec![1u8; 50]).unwrap();
        std::fs::write(broad_ms.join("ignored.dat"), vec![1u8; 50]).unwrap();
        std::fs::write(vstore.join("user.ini"), b"[u]").unwrap();

        let inst = root.join("Program Files").join("Nebula Notes");
        std::fs::create_dir_all(&inst).unwrap();
        std::fs::write(inst.join("nebula.exe"), b"MZ").unwrap();
        std::fs::write(inst.join("nebula_drv.sys"), b"SYS").unwrap();

        let roots = DiscoveryRoots {
            localappdata: Some(local),
            ..Default::default()
        };
        let mut mem = Vec::new();
        let mut cache = Vec::new();
        let mut seen = HashSet::new();
        let mut exp_reg = Vec::new();
        scan_deep_layers_with_meta(
            &roots,
            "Nebula Notes",
            "",
            Some(&inst),
            None,
            &[],
            &mut mem,
            &mut cache,
            &mut seen,
            &mut exp_reg,
        );

        let exact_item = mem
            .iter()
            .find(|m| m.path == vendor_exact.to_string_lossy())
            .expect("exact 2-level vendor match");
        assert_eq!(exact_item.confidence, Some(ConfidenceLevel::Probable));
        assert!(exact_item.selected_by_default);

        let fuzzy_item = mem
            .iter()
            .find(|m| m.path == vendor_fuzzy.to_string_lossy())
            .expect("fuzzy 2-level vendor match");
        assert_eq!(fuzzy_item.confidence, Some(ConfidenceLevel::Possible));
        assert!(!fuzzy_item.selected_by_default);

        assert!(!mem.iter().any(|m| m.path == broad_ms.to_string_lossy()));
        assert!(mem.iter().any(|m| m.path == vstore.to_string_lossy()));

        let reg = vec![
            RegistryEntry {
                hive: "HKLM".to_string(),
                key_path: r"SYSTEM\CurrentControlSet\Services\NebulaSvc".to_string(),
                value_count: 2,
                tokenized_path: None,
                confidence: Some(ConfidenceLevel::Confirmed),
                reason: None,
            },
            RegistryEntry {
                hive: "HKCU".to_string(),
                key_path: r"Software\Classes\CLSID\{11111111-1111-1111-1111-111111111111}".to_string(),
                value_count: 1,
                tokenized_path: None,
                confidence: Some(ConfidenceLevel::Confirmed),
                reason: None,
            },
        ];
        let port = assess_portability(
            Some(inst.to_string_lossy().as_ref()),
            None,
            &mem,
            &reg,
        );
        assert!(port.has_dpapi);
        assert!(port.has_drivers);
        assert!(port.has_services);
        assert!(port.has_com);
        assert!(port.requires_admin);
        assert!(!port.is_uwp);
        assert!(!port.is_msi_bound);
        assert_eq!(port.portability_tier, "system_bound");
        assert!(port.warnings.len() >= 4);

        let vs_port = assess_portability_with_recipe(
            Some(r"C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools"),
            None,
            &[],
            &[],
            Some("visual_studio"),
        );
        assert!(vs_port.is_msi_bound);
        assert!(vs_port.requires_admin);
        assert_eq!(vs_port.portability_tier, "system_bound");
        assert!(vs_port
            .warnings
            .iter()
            .any(|w| w.code == "vs_msi_instance_bound"));

        let portable = assess_portability(Some(r"D:\Games\Hollow Knight"), None, &[], &[]);
        assert!(!portable.is_msi_bound);
        assert_eq!(portable.portability_tier, "portable");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn android_emulator_drivers_emit_info_hint_not_kernel_anticheat() {
        let root = make_temp_test_dir("android_emu_drv");
        let aehd_dir = root
            .join("Android")
            .join("Sdk")
            .join("extras")
            .join("google")
            .join("Android_Emulator_Hypervisor_Driver");
        let haxm_dir = root
            .join("Android")
            .join("Sdk")
            .join("extras")
            .join("intel")
            .join("Hardware_Accelerated_Execution_Manager");
        let eac_dir = root.join("GameWithEAC");
        let vgc_dir = root.join("GameWithVGC");
        std::fs::create_dir_all(&aehd_dir).unwrap();
        std::fs::create_dir_all(&haxm_dir).unwrap();
        std::fs::create_dir_all(&eac_dir).unwrap();
        std::fs::create_dir_all(&vgc_dir).unwrap();

        std::fs::write(aehd_dir.join("aehd.sys"), b"AEHD").unwrap();
        std::fs::write(haxm_dir.join("intelhaxm.sys"), b"HAXM").unwrap();
        std::fs::write(eac_dir.join("EasyAntiCheat_EOS.sys"), b"EAC").unwrap();
        std::fs::write(vgc_dir.join("vgc.sys"), b"VGC").unwrap();

        let aehd_port = assess_portability_with_recipe(
            Some(aehd_dir.to_string_lossy().as_ref()),
            None,
            &[],
            &[],
            Some("android_sdk"),
        );
        assert!(!aehd_port.has_drivers);
        assert_eq!(aehd_port.portability_tier, "relocatable_remap");
        assert!(!aehd_port
            .warnings
            .iter()
            .any(|w| w.code == "kernel_driver_anticheat"));
        let aehd_warn = aehd_port
            .warnings
            .iter()
            .find(|w| w.code == "android_emulator_driver")
            .expect("aehd.sys should emit android_emulator_driver");
        assert_eq!(aehd_warn.severity, "info");

        let haxm_port = assess_portability(
            Some(haxm_dir.to_string_lossy().as_ref()),
            None,
            &[],
            &[],
        );
        assert!(!haxm_port.has_drivers);
        assert_eq!(haxm_port.portability_tier, "relocatable_remap");
        assert!(!haxm_port
            .warnings
            .iter()
            .any(|w| w.code == "kernel_driver_anticheat"));
        assert!(haxm_port
            .warnings
            .iter()
            .any(|w| w.code == "android_emulator_driver"));

        let eac_port = assess_portability(
            Some(eac_dir.to_string_lossy().as_ref()),
            None,
            &[],
            &[],
        );
        assert!(eac_port.has_drivers);
        assert_eq!(eac_port.portability_tier, "system_bound");
        assert!(eac_port
            .warnings
            .iter()
            .any(|w| w.code == "kernel_driver_anticheat"));
        assert!(!eac_port
            .warnings
            .iter()
            .any(|w| w.code == "android_emulator_driver"));

        let vgc_port = assess_portability(
            Some(vgc_dir.to_string_lossy().as_ref()),
            None,
            &[],
            &[],
        );
        assert!(vgc_port.has_drivers);
        assert_eq!(vgc_port.portability_tier, "system_bound");
        assert!(vgc_port
            .warnings
            .iter()
            .any(|w| w.code == "kernel_driver_anticheat"));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn dev_dotfiles_excludes_composer_files_and_keeps_genuine_dotfiles() {
        let root = make_temp_test_dir("dev_dotfiles_noise");
        let local = root.join("Local");
        let composer_files = local.join("Composer").join("files");
        let wt_settings = local
            .join("Packages")
            .join("Microsoft.WindowsTerminal_8wekyb3d8bbwe")
            .join("LocalState");
        let gitconfig = root.join(".gitconfig");
        std::fs::create_dir_all(&composer_files).unwrap();
        std::fs::create_dir_all(&wt_settings).unwrap();
        std::fs::write(composer_files.join("pkg.zip"), b"ZIP").unwrap();
        std::fs::write(wt_settings.join("settings.json"), b"{}").unwrap();
        std::fs::write(&gitconfig, b"[user]\n\tname = Test\n").unwrap();

        let roots = DiscoveryRoots {
            localappdata: Some(local.clone()),
            ..Default::default()
        };

        // 1. Direct deep scan for "Developer Dotfiles & Terminal" must NOT surface Composer\files
        let mut mem = Vec::new();
        let mut cache = Vec::new();
        let mut seen = HashSet::new();
        let mut exp_reg = Vec::new();
        scan_deep_layers_with_meta(
            &roots,
            "Developer Dotfiles & Terminal",
            "",
            None,
            None,
            &[],
            &mut mem,
            &mut cache,
            &mut seen,
            &mut exp_reg,
        );
        assert!(
            !mem.iter().any(|m| m.path.to_ascii_lowercase().contains("composer")),
            "Composer\\files must not be surfaced by 2-level vendor scan: {:?}",
            mem
        );

        // 2. Full collect_app_footprint_with_context for dev_dotfiles keeps genuine dotfiles and omits Composer\files
        let stack = DevStack {
            id: "dev_dotfiles".to_string(),
            recipe_id: "dev_dotfiles".to_string(),
            name: "Developer Dotfiles & Terminal".to_string(),
            description: "Dotfiles".to_string(),
            detected: true,
            detection_status: "detected".to_string(),
            detection_note: None,
            version: None,
            root_path: None,
            heavy_dirs: vec![
                HeavyDirInfo {
                    id: "dotfile_gitconfig".to_string(),
                    label: ".gitconfig".to_string(),
                    path: gitconfig.to_string_lossy().to_string(),
                    size_bytes: 20,
                    safety: RelocationSafety::Pinned,
                    env_var_name: None,
                    description: None,
                    confidence: Some(ConfidenceLevel::Confirmed),
                    reason: None,
                },
                HeavyDirInfo {
                    id: "dotfile_wt_settings".to_string(),
                    label: "Windows Terminal Settings".to_string(),
                    path: wt_settings.join("settings.json").to_string_lossy().to_string(),
                    size_bytes: 2,
                    safety: RelocationSafety::Pinned,
                    env_var_name: None,
                    description: None,
                    confidence: Some(ConfidenceLevel::Confirmed),
                    reason: None,
                },
            ],
            env_vars: vec![],
            linked_stack_ids: vec![],
            icon_key: "dev_dotfiles".to_string(),
            is_custom: false,
            portability: None,
        };
        let fp = collect_app_footprint_with_context(
            "dev_dotfiles",
            &[],
            &[stack],
            None,
            None,
            &roots,
        )
        .expect("dev_dotfiles footprint");
        assert!(fp.memory_items.iter().any(|m| m.subkey == "dotfile_gitconfig"));
        assert!(fp.memory_items.iter().any(|m| m.subkey == "dotfile_wt_settings"));
        assert!(!fp
            .memory_items
            .iter()
            .any(|m| m.path.to_ascii_lowercase().contains("composer")));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn check_local_state_dpapi_does_not_flag_firefox_key4_db() {
        let root = make_temp_test_dir("ff_not_dpapi");
        std::fs::write(root.join("key4.db"), b"nss-key-db").unwrap();
        std::fs::write(root.join("logins.json"), b"{}").unwrap();
        assert!(!check_local_state_dpapi(&root));

        // Chromium Login Data still triggers DPAPI detection
        let chrom = make_temp_test_dir("chrom_dpapi");
        std::fs::write(chrom.join("Login Data"), b"sqlite").unwrap();
        assert!(check_local_state_dpapi(&chrom));

        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&chrom);
    }

    #[test]
    fn msstore_app_footprint_uses_packages_data_and_never_copies_windowsapps() {
        let root = make_temp_test_dir("msstore_fp");
        let pfn = "5319275A.WhatsAppDesktop_cv1g1gvanyjgm";
        let pkg = root.join("Local").join("Packages").join(pfn);
        std::fs::create_dir_all(pkg.join("LocalState")).unwrap();
        std::fs::create_dir_all(pkg.join("TempState")).unwrap();
        std::fs::write(pkg.join("LocalState").join("messages.db"), vec![1u8; 512]).unwrap();
        std::fs::write(pkg.join("TempState").join("tmp.bin"), vec![2u8; 256]).unwrap();

        let roots = DiscoveryRoots {
            appdata: Some(root.join("Roaming")),
            localappdata: Some(root.join("Local")),
            locallow: Some(root.join("LocalLow")),
            programdata: Some(root.join("ProgramData")),
            documents: vec![root.join("Documents")],
            saved_games: Some(root.join("Saved Games")),
            public_documents: Some(root.join("PublicDocs")),
            steam_userdata_roots: vec![],
            common_files_dirs: vec![],
        };
        let app = InstalledApp {
            id: format!("msstore::{}", pfn),
            name: "WhatsApp".to_string(),
            version: "2.24.0.0".to_string(),
            publisher: "WhatsApp Inc.".to_string(),
            install_location: r"C:\Program Files\WindowsApps\5319275A.WhatsAppDesktop_2.24.0.0_x64__cv1g1gvanyjgm".to_string(),
            display_icon: String::new(),
            icon_base64: None,
            uninstall_string: None,
            estimated_size_bytes: 768,
            install_date: None,
            category: AppCategory::App,
            registry_key: Some(format!("APPX\\5319275A.WhatsAppDesktop_2.24.0.0_x64__cv1g1gvanyjgm")),
            linked_app_ids: vec![],
            recipe_id: None,
            app_group: "apps".to_string(),
            is_running: false,
            is_custom: false,
            executable_path: None,
            protection: None,
            browser_family: None,
        };

        let app_id = app.id.clone();
        let fp = collect_app_footprint_with_context(&app_id, &[app], &[], None, None, &roots)
            .expect("msstore footprint");
        assert!(fp.install_location.is_none());
        assert_eq!(fp.runtime_size_bytes, 0);
        assert_eq!(fp.memory_items.len(), 1);
        assert_eq!(fp.memory_items[0].size_bytes, 512);
        assert_eq!(fp.cache_paths.len(), 1);
        assert_eq!(fp.cache_paths[0].size_bytes, 256);
        assert_eq!(fp.total_size_bytes, 768);
        let port = fp.portability.expect("portability");
        assert!(port.is_uwp);
        assert!(port.verdict.is_some());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn ai_desktop_apps_capture_conversations_rules_scripts_and_separate_crashes() {
        let home = make_temp_test_dir("ai_desktop_home");
        let appdata = home.join("AppData").join("Roaming");
        let localappdata = home.join("AppData").join("Local");
        let roots = DiscoveryRoots {
            appdata: Some(appdata.clone()),
            localappdata: Some(localappdata.clone()),
            locallow: Some(home.join("AppData").join("LocalLow")),
            programdata: Some(home.join("ProgramData")),
            documents: vec![home.join("Documents")],
            saved_games: None,
            public_documents: None,
            steam_userdata_roots: vec![],
            common_files_dirs: vec![],
        };

        let write_sz = |p: &Path, len: usize| {
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, vec![1u8; len]).unwrap();
        };

        // 1. Antigravity layout
        write_sz(&home.join(".gemini").join("antigravity").join("conversations").join("c1.pb"), 100);
        write_sz(&home.join(".gemini").join("antigravity").join("brain").join("plan.md"), 50);
        write_sz(&home.join(".gemini").join("antigravity").join("conversation_summaries.db"), 200);
        write_sz(&home.join(".gemini").join("antigravity").join("crashes").join("dump.dmp"), 400);
        write_sz(&home.join(".gemini").join("config").join("rules.json"), 80);
        write_sz(&appdata.join("Antigravity").join("app_storage.json"), 60);
        write_sz(&appdata.join("Antigravity").join("GPUCache").join("index"), 300);

        let ag_app = InstalledApp {
            id: "antigravity".to_string(),
            name: "Antigravity".to_string(),
            version: "1.0.0".to_string(),
            publisher: "Google".to_string(),
            install_location: String::new(),
            display_icon: String::new(),
            icon_base64: None,
            uninstall_string: None,
            estimated_size_bytes: 0,
            install_date: None,
            category: AppCategory::App,
            registry_key: None,
            linked_app_ids: vec![],
            recipe_id: None,
            app_group: "dev".to_string(),
            is_running: false,
            is_custom: false,
            executable_path: None,
            protection: None,
            browser_family: None,
        };
        let ag_fp = collect_app_footprint_with_context("antigravity", &[ag_app], &[], None, None, &roots)
            .expect("antigravity footprint");
        let ag_state = ag_fp
            .memory_items
            .iter()
            .find(|m| m.subkey == "antigravity_agent_state")
            .expect("antigravity_agent_state memory item");
        assert_eq!(ag_state.size_bytes, 350); // 100 + 50 + 200, excluding crashes(400)
        assert!(ag_fp.memory_items.iter().any(|m| m.subkey == "gemini_global_config" && m.size_bytes == 80));
        assert!(ag_fp.cache_paths.iter().any(|c| c.id == "antigravity_crashes" && c.size_bytes == 400));
        assert!(ag_fp.portability.as_ref().and_then(|p| p.verdict.as_ref()).is_some_and(|v| v.will_work_items.iter().any(|w| w.contains("MCP configs"))));

        // Ensure zero duplicate memory paths
        let mut norm_mem = HashSet::new();
        for m in &ag_fp.memory_items {
            assert!(norm_mem.insert(normalize_path_lower(Path::new(&m.path))), "duplicate memory path: {}", m.path);
        }

        // 2. Gemini Desktop layout
        write_sz(&localappdata.join("Google").join("Gemini").join("Config").join("prefs.json"), 120);
        write_sz(&localappdata.join("Google").join("Gemini").join("Crashpad").join("c.dmp"), 90);
        let gemini_app = InstalledApp {
            id: "gemini-desktop".to_string(),
            name: "Google Gemini".to_string(),
            version: "1.0.0".to_string(),
            publisher: "Google".to_string(),
            install_location: String::new(),
            display_icon: String::new(),
            icon_base64: None,
            uninstall_string: None,
            estimated_size_bytes: 0,
            install_date: None,
            category: AppCategory::App,
            registry_key: None,
            linked_app_ids: vec![],
            recipe_id: None,
            app_group: "apps".to_string(),
            is_running: false,
            is_custom: false,
            executable_path: None,
            protection: None,
            browser_family: None,
        };
        let gem_fp = collect_app_footprint_with_context("gemini-desktop", &[gemini_app], &[], None, None, &roots)
            .expect("gemini footprint");
        assert!(gem_fp.memory_items.iter().any(|m| m.subkey == "gemini_desktop_config" && m.size_bytes == 120));
        assert!(gem_fp.memory_items.iter().any(|m| m.subkey == "gemini_global_config" && m.size_bytes == 80));
        assert!(gem_fp.cache_paths.iter().any(|c| c.id == "gemini_desktop_crashpad" && c.size_bytes == 90));

        // 3. Claude Desktop (msstore::) captures .claude dir and .claude.json file without WindowsApps
        write_sz(&home.join(".claude").join("CLAUDE.md"), 75);
        write_sz(&home.join(".claude.json"), 45);
        let claude_pfn = "Anthropic.ClaudeDesktop_abc123";
        write_sz(&localappdata.join("Packages").join(claude_pfn).join("LocalState").join("s.dat"), 30);
        let claude_id = format!("msstore::{}", claude_pfn);
        let claude_app = InstalledApp {
            id: claude_id.clone(),
            name: "Claude".to_string(),
            version: "1.0.0".to_string(),
            publisher: "Anthropic".to_string(),
            install_location: r"C:\Program Files\WindowsApps\Anthropic.ClaudeDesktop_1.0.0_x64__abc123".to_string(),
            display_icon: String::new(),
            icon_base64: None,
            uninstall_string: None,
            estimated_size_bytes: 0,
            install_date: None,
            category: AppCategory::App,
            registry_key: Some("APPX\\Anthropic.ClaudeDesktop_1.0.0_x64__abc123".to_string()),
            linked_app_ids: vec![],
            recipe_id: None,
            app_group: "apps".to_string(),
            is_running: false,
            is_custom: false,
            executable_path: None,
            protection: None,
            browser_family: None,
        };
        let claude_fp = collect_app_footprint_with_context(&claude_id, &[claude_app], &[], None, None, &roots)
            .expect("claude msstore footprint");
        assert!(claude_fp.install_location.is_none());
        assert!(claude_fp.memory_items.iter().any(|m| m.subkey == "uwp_local_state" && m.size_bytes == 30));
        assert!(claude_fp.memory_items.iter().any(|m| m.subkey == "claude_code_dotdir" && m.size_bytes == 75));
        assert!(claude_fp.memory_items.iter().any(|m| m.subkey == "claude_code_json" && m.size_bytes == 45));

        // 4. ChatGPT / Codex (msstore::) captures .codex dir without WindowsApps
        write_sz(&home.join(".codex").join("AGENTS.md"), 65);
        let gpt_pfn = "OpenAI.ChatGPT-Desktop_xyz987";
        write_sz(&localappdata.join("Packages").join(gpt_pfn).join("LocalState").join("d.dat"), 20);
        let gpt_id = format!("msstore::{}", gpt_pfn);
        let gpt_app = InstalledApp {
            id: gpt_id.clone(),
            name: "ChatGPT".to_string(),
            version: "1.0.0".to_string(),
            publisher: "OpenAI".to_string(),
            install_location: r"C:\Program Files\WindowsApps\OpenAI.ChatGPT-Desktop_1.0.0_x64__xyz987".to_string(),
            display_icon: String::new(),
            icon_base64: None,
            uninstall_string: None,
            estimated_size_bytes: 0,
            install_date: None,
            category: AppCategory::App,
            registry_key: Some("APPX\\OpenAI.ChatGPT-Desktop_1.0.0_x64__xyz987".to_string()),
            linked_app_ids: vec![],
            recipe_id: None,
            app_group: "apps".to_string(),
            is_running: false,
            is_custom: false,
            executable_path: None,
            protection: None,
            browser_family: None,
        };
        let gpt_fp = collect_app_footprint_with_context(&gpt_id, &[gpt_app], &[], None, None, &roots)
            .expect("chatgpt msstore footprint");
        assert!(gpt_fp.install_location.is_none());
        assert!(gpt_fp.memory_items.iter().any(|m| m.subkey == "uwp_local_state" && m.size_bytes == 20));
        assert!(gpt_fp.memory_items.iter().any(|m| m.subkey == "codex_dotdir" && m.size_bytes == 65));

        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn ide_apps_capture_extensions_plugins_settings_and_caches() {
        let home = make_temp_test_dir("ide_extra_home");
        let appdata = home.join("AppData").join("Roaming");
        let local = home.join("AppData").join("Local");
        let vscode_ext = home.join(".vscode").join("extensions");
        let vscode_user = appdata.join("Code").join("User");
        let pycharm_cfg = appdata.join("JetBrains").join("PyCharm2025.1");
        let pycharm_cache = local.join("JetBrains").join("PyCharm2025.1");
        std::fs::create_dir_all(&vscode_ext).unwrap();
        std::fs::create_dir_all(&vscode_user).unwrap();
        std::fs::create_dir_all(&pycharm_cfg).unwrap();
        std::fs::create_dir_all(&pycharm_cache).unwrap();
        std::fs::write(vscode_ext.join("extensions.json"), b"[]").unwrap();
        std::fs::write(home.join(".vscode").join("argv.json"), b"{}").unwrap();
        std::fs::write(vscode_user.join("settings.json"), b"{}").unwrap();
        std::fs::write(pycharm_cfg.join("options.xml"), b"<xml/>").unwrap();
        std::fs::write(pycharm_cache.join("index.bin"), vec![1u8; 42]).unwrap();

        let mut mem = Vec::new();
        let mut cache = Vec::new();
        let mut seen = HashSet::new();
        assert!(discover_ide_extra_layers(
            "Microsoft Visual Studio Code",
            Some(r"C:\Users\Test\AppData\Local\Programs\Microsoft VS Code"),
            Some(&home),
            Some(&appdata),
            Some(&local),
            &mut mem,
            &mut cache,
            &mut seen,
        ));
        assert!(mem.iter().any(|m| m.subkey == "vscode_dotdir" && m.size_bytes == 4));
        assert!(mem.iter().any(|m| m.subkey == "vscode_user_data" && m.size_bytes == 2));

        let mut jb_mem = Vec::new();
        let mut jb_cache = Vec::new();
        let mut jb_seen = HashSet::new();
        assert!(discover_ide_extra_layers(
            "PyCharm 2025.1",
            Some(r"C:\Program Files\JetBrains\PyCharm 2025.1"),
            Some(&home),
            Some(&appdata),
            Some(&local),
            &mut jb_mem,
            &mut jb_cache,
            &mut jb_seen,
        ));
        assert!(jb_mem.iter().any(|m| m.subkey == "jetbrains_cfg_pycharm2025.1"));
        assert!(jb_cache.iter().any(|c| c.id == "jetbrains_cache_pycharm2025.1" && c.size_bytes == 42));

        let _ = std::fs::remove_dir_all(&home);
    }
}
