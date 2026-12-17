use crate::models::{
    AppCategory, AppFootprint, AppFootprintOverride, CustomAppEntry, CustomAppProbeResult,
    DevStack, EnvVarEntry, HeavyDirInfo, InstalledApp, MemorySubItem, RegistryEntry,
    RelocationSafety, ShortcutEntry,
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

        Self {
            appdata,
            localappdata,
            locallow,
            programdata,
            saved_games,
            documents,
            public_documents,
            steam_userdata_roots,
        }
    }
}

fn process_unreal_saved_subdir(
    saved_dir: &Path,
    root_label: &str,
    cand_label: &str,
    memory_items: &mut Vec<MemorySubItem>,
    cache_paths: &mut Vec<HeavyDirInfo>,
    subkey_counts: &mut HashMap<String, usize>,
) {
    let mut covered: Vec<PathBuf> = Vec::new();
    let entries = match std::fs::read_dir(saved_dir) {
        Ok(e) => e,
        Err(_) => return,
    };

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
                selected_by_default: true,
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
                selected_by_default: true,
            });
        }
    }
}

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
            if !candidate_path.is_dir()
                || is_broad_system_root(&candidate_path)
                || is_reparse_point(&candidate_path)
            {
                continue;
            }
            let norm = candidate_path
                .to_string_lossy()
                .replace('/', "\\")
                .to_ascii_lowercase();
            if !seen_paths.insert(norm) {
                continue;
            }

            // Separate cache, Unreal `Saved/*`, & explicit granular folders, while preserving
            // ALL root files (e.g. db.sqlite, settings.ini) and remaining subdirectories.
            let mut covered_children: Vec<PathBuf> = Vec::new();
            if let Ok(entries) = std::fs::read_dir(&candidate_path) {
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
                        });
                    } else if lower_child == "saved" {
                        covered_children.push(child.clone());
                        process_unreal_saved_subdir(
                            &child,
                            root_label,
                            cand,
                            memory_items,
                            cache_paths,
                            &mut subkey_counts,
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
                        let (base_sub, label, sel) = classify_memory_subkey_label(&child_name);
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
                        });
                    }
                }
            }

            if covered_children.is_empty() || has_uncovered_entries(&candidate_path, &covered_children) {
                let remaining_bytes =
                    dir_size_excluding_children(&candidate_path, &covered_children);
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
                    label: format!("{} ({})", cand, root_label),
                    path: candidate_path.to_string_lossy().to_string(),
                    size_bytes: remaining_bytes,
                    selected_by_default: true,
                });
            }
        }
    }
}

fn try_add_memory_dir(
    path: &Path,
    subkey: String,
    label: String,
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
        selected_by_default: true,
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
        });
        found_paths.push(dir_path.to_path_buf());
    }

    found_paths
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
    scan_appdata_layers_in_roots(
        base_roots,
        app_name,
        publisher,
        memory_items,
        cache_paths,
        seen_paths,
    );

    // Windows Saved Games, Documents, My Games, and Public Documents candidate folders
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

    let candidates = candidate_folder_names(app_name, publisher);
    let mut doc_idx = 0usize;
    for (root_label, root_dir) in doc_roots {
        if !root_dir.is_dir() {
            continue;
        }
        for cand in &candidates {
            let candidate_path = root_dir.join(cand);
            doc_idx += 1;
            let subkey = if doc_idx == 1 {
                root_label.to_string()
            } else {
                format!("{}_{}", root_label, doc_idx)
            };
            try_add_memory_dir(
                &candidate_path,
                subkey,
                format!("{} ({})", cand, root_label),
                memory_items,
                seen_paths,
            );
        }
    }

    // Scene / Emulator / Steam userdata save locations keyed by Steam AppID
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
                try_add_memory_dir(
                    &path,
                    sub.to_string(),
                    format!("{} ({})", lbl, app_id_num),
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
                try_add_memory_dir(
                    &path,
                    sub.to_string(),
                    format!("{} ({})", lbl, app_id_num),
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
                    try_add_memory_dir(
                        &save_dir,
                        format!("SteamCloudSaves_{}", steam_id3),
                        format!("Steam Userdata {} ({})", steam_id3, app_id_num),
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
        .filter(|ev| {
            if recipe_env_names
                .iter()
                .any(|n| n.eq_ignore_ascii_case(&ev.name))
            {
                return true;
            }
            if let Some(ref inst) = inst_lower {
                let segments = ev.value.split(';');
                for seg in segments {
                    let seg_norm = seg
                        .trim()
                        .trim_matches('"')
                        .replace('/', "\\")
                        .trim_end_matches('\\')
                        .to_ascii_lowercase();
                    if !seg_norm.is_empty() && path_starts_with_dir(&seg_norm, inst) {
                        return true;
                    }
                }
            }
            if short_name.len() >= 4 && ev.name.to_ascii_lowercase().contains(&short_name) {
                return true;
            }
            false
        })
        .cloned()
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

fn resolve_install_root_from_exe(exe_path: &Path) -> PathBuf {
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
    let fallback_name = install_dir
        .file_name()
        .or_else(|| primary_exe.file_stem())
        .and_then(|n| n.to_str())
        .unwrap_or("Custom App")
        .to_string();
    let name = pe_meta.product_name.unwrap_or(fallback_name);
    let publisher = pe_meta.company_name.unwrap_or_default();
    let version = pe_meta.file_version.unwrap_or_default();
    let icon_base64 = super::icons::extract_icon_base64(&primary_exe_str, &install_location_str);

    let fp_info = parse_game_fingerprints(&install_dir, &detected_exes);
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
                    });
                }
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

    // Deep scan: %APPDATA%, %LOCALAPPDATA%, %LOCALAPPDATA%Low, %PROGRAMDATA%,
    // Saved Games, Documents, My Games, Public Documents, Scene/Emu saves, Steam userdata, In-Folder saves
    let in_folder_save_paths = scan_deep_layers_in_roots(
        roots,
        &app_name,
        &publisher,
        install_location.as_deref().map(Path::new),
        detected_steam_app_id.as_deref(),
        &mut memory_items,
        &mut cache_paths,
        &mut seen_paths,
    );

    let runtime_size_bytes = install_location
        .as_deref()
        .map(|p| dir_size_excluding_children(Path::new(p), &in_folder_save_paths))
        .or_else(|| matched_app.map(|a| a.estimated_size_bytes))
        .unwrap_or(0);

    // Registry keys (plus custom stack explicit registry keys if present)
    let primary_reg = matched_app.and_then(|a| a.registry_key.as_deref());
    let mut registry_keys =
        super::registry::find_matching_registry_keys(&app_name, &publisher, primary_reg);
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
    };

    apply_footprint_override(&mut fp, custom_app, override_cfg);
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
                },
                MemorySubItem {
                    subkey: "WrongOne".to_string(),
                    label: "Wrong Auto".to_string(),
                    path: wrong_mem.to_string_lossy().to_string(),
                    size_bytes: 200,
                    selected_by_default: true,
                },
            ],
            cache_paths: Vec::new(),
            registry_keys: Vec::new(),
            shortcuts: Vec::new(),
            env_vars: Vec::new(),
            linked_app_ids: Vec::new(),
            total_size_bytes: 1300,
            relocation_items: Vec::new(),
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
}
