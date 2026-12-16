use crate::models::{
    AppFootprint, DevStack, EnvVarEntry, HeavyDirInfo, InstalledApp, MemorySubItem,
    RegistryEntry, RelocationSafety, ShortcutEntry,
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
            | "crashpad"
            | "crashdumps"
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
            if !candidate_path.is_dir() || is_broad_system_root(&candidate_path) {
                continue;
            }
            let norm = candidate_path
                .to_string_lossy()
                .replace('/', "\\")
                .to_ascii_lowercase();
            if !seen_paths.insert(norm) {
                continue;
            }

            // Separate cache & explicit granular folders, while preserving ALL root files
            // (e.g. db.sqlite, settings.ini) and remaining subdirectories (e.g. backup/).
            let mut covered_children: Vec<PathBuf> = Vec::new();
            if let Ok(entries) = std::fs::read_dir(&candidate_path) {
                for entry in entries.flatten() {
                    let child = entry.path();
                    if !child.is_dir() || is_reparse_point(&child) {
                        continue;
                    }
                    let child_name = entry.file_name().to_string_lossy().to_string();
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
                    } else {
                        let lower_child = child_name.to_ascii_lowercase();
                        if lower_child.contains("setting")
                            || lower_child.contains("config")
                            || lower_child.contains("extension")
                            || lower_child.contains("profile")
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

fn scan_appdata_layers(
    app_name: &str,
    publisher: &str,
    memory_items: &mut Vec<MemorySubItem>,
    cache_paths: &mut Vec<HeavyDirInfo>,
    seen_paths: &mut HashSet<String>,
) {
    let mut base_roots: Vec<(&str, PathBuf)> = Vec::new();
    if let Ok(roaming) = std::env::var("APPDATA") {
        base_roots.push(("Roaming", PathBuf::from(roaming)));
    }
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        base_roots.push(("Local", PathBuf::from(local)));
    }
    if let Ok(up) = std::env::var("USERPROFILE") {
        let locallow = PathBuf::from(&up).join("AppData").join("LocalLow");
        if locallow.is_dir() {
            base_roots.push(("LocalLow", locallow));
        }
    }
    if let Ok(pd) = std::env::var("PROGRAMDATA") {
        base_roots.push(("ProgramData", PathBuf::from(pd)));
    }
    scan_appdata_layers_in_roots(
        base_roots,
        app_name,
        publisher,
        memory_items,
        cache_paths,
        seen_paths,
    );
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

/// Inspect the deep disk, memory, cache, registry, shortcut, and ENV footprint of an app or dev stack.
pub fn collect_app_footprint(
    app_id: &str,
    apps: &[InstalledApp],
    stacks: &[DevStack],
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

    if matched_app.is_none() && matched_stack.is_none() {
        return None;
    }

    let recipes = super::recipes::builtin_recipes();
    let matched_recipe = matched_app
        .and_then(|a| a.recipe_id.as_deref())
        .or_else(|| matched_stack.map(|s| s.recipe_id.as_str()))
        .and_then(|rid| recipes.iter().find(|r| r.id == rid));

    let app_name = matched_app
        .map(|a| a.name.clone())
        .or_else(|| matched_stack.map(|s| s.name.clone()))?;
    let publisher = matched_app
        .map(|a| a.publisher.clone())
        .unwrap_or_default();
    let version = matched_app
        .map(|a| a.version.clone())
        .filter(|v| !v.is_empty())
        .or_else(|| matched_stack.and_then(|s| s.version.clone()));
    let icon_base64 = matched_app.and_then(|a| a.icon_base64.clone());

    let raw_install_location = matched_app
        .map(|a| a.install_location.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| matched_stack.and_then(|s| s.root_path.clone()));

    let install_location = raw_install_location.filter(|p| {
        let path = Path::new(p);
        path.exists() && !is_broad_system_root(path)
    });

    let runtime_size_bytes = install_location
        .as_deref()
        .map(|p| dir_size_safe(Path::new(p)))
        .or_else(|| matched_app.map(|a| a.estimated_size_bytes))
        .unwrap_or(0);

    let mut memory_items: Vec<MemorySubItem> = Vec::new();
    let mut cache_paths: Vec<HeavyDirInfo> = Vec::new();
    let mut seen_paths: HashSet<String> = HashSet::new();

    if let Some(ref inst) = install_location {
        seen_paths.insert(inst.replace('/', "\\").to_ascii_lowercase());
    }

    // Add stack heavy dirs if associated with a recipe/stack
    if let Some(stack) = matched_stack {
        for hd in &stack.heavy_dirs {
            let p = Path::new(&hd.path);
            let norm = hd.path.replace('/', "\\").to_ascii_lowercase();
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

    // Scan %APPDATA%, %LOCALAPPDATA%, %LOCALAPPDATA%Low, %PROGRAMDATA%
    scan_appdata_layers(
        &app_name,
        &publisher,
        &mut memory_items,
        &mut cache_paths,
        &mut seen_paths,
    );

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

    Some(AppFootprint {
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
    })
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
}
