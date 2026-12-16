use crate::archive::format::{
    self, ArchiveEntry, BlockRootMeta, PreparedBlock, ENTRY_TYPE_DIR, ENTRY_TYPE_FILE,
    ENTRY_TYPE_META, ROOTS_META_PATH,
};
use crate::archive::sfx;
use crate::archive::tokens::{
    tokenize_config_bytes, tokenize_registry_dump, tokenize_string, TokenContext,
};
use crate::discovery::recipes::{collect_runtime_snapshot, resolve_dependency_order};
use crate::discovery::registry::{export_registry_subtree, read_env_vars, RegistryKeyDump};
use crate::models::{
    emit_job_progress, AppFootprint, EnvVarEntry, HeavyDirInfo, JobProgressEvent, MemorySubItem,
    PackConfig, PackOutputMode, PackResult, PackageAppSummary, PackageManifest, ShortcutEntry,
};
use glob::Pattern;
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, UNIX_EPOCH};
use walkdir::WalkDir;

struct RawBlockInput {
    key: String,
    app_id: String,
    layer: String,
    subkey: Option<String>,
    payload: Vec<u8>,
}

struct CompiledGlob {
    pattern: Pattern,
    no_slash: bool,
    stripped_star_slash: Option<Pattern>,
}

fn compile_globs(globs: &[String]) -> Vec<CompiledGlob> {
    let mut out = Vec::new();
    for raw in globs {
        let norm = raw.trim().replace('\\', "/").to_ascii_lowercase();
        if norm.is_empty() {
            continue;
        }
        if let Ok(pattern) = Pattern::new(&norm) {
            let stripped_star_slash = norm
                .strip_prefix("**/")
                .and_then(|rest| Pattern::new(rest).ok());
            let no_slash = !norm.contains('/');
            out.push(CompiledGlob {
                pattern,
                no_slash,
                stripped_star_slash,
            });
        }
    }
    out
}

fn should_exclude(rel_slash: &str, file_name: &str, is_dir: bool, globs: &[CompiledGlob]) -> bool {
    if globs.is_empty() {
        return false;
    }
    let rel_lower = rel_slash.to_ascii_lowercase();
    let name_lower = file_name.to_ascii_lowercase();
    let dir_probe = if is_dir {
        Some(format!("{}/__probe__", rel_lower))
    } else {
        None
    };

    for g in globs {
        if g.pattern.matches(&rel_lower) {
            return true;
        }
        if g.no_slash && g.pattern.matches(&name_lower) {
            return true;
        }
        if let Some(ref stripped) = g.stripped_star_slash {
            if stripped.matches(&rel_lower) {
                return true;
            }
            if let Some(ref probe) = dir_probe {
                if stripped.matches(probe) {
                    return true;
                }
            }
        }
        if let Some(ref probe) = dir_probe {
            if g.pattern.matches(probe) {
                return true;
            }
        }
    }
    false
}

fn file_mtime_secs(meta: &fs::Metadata) -> u64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

const MAX_SKIPPED_LOCKED_REPORTED: usize = 100;

fn is_locked_or_denied_error(err: &std::io::Error) -> bool {
    err.kind() == std::io::ErrorKind::PermissionDenied
        || matches!(err.raw_os_error(), Some(5 | 32 | 33))
}

fn read_once_shared(path: &Path) -> std::io::Result<Vec<u8>> {
    #[cfg(target_os = "windows")]
    let mut file = {
        use std::os::windows::fs::OpenOptionsExt;
        // FILE_SHARE_READ (0x1) | FILE_SHARE_WRITE (0x2) | FILE_SHARE_DELETE (0x4)
        fs::OpenOptions::new()
            .read(true)
            .share_mode(0x1 | 0x2 | 0x4)
            .open(path)?
    };
    #[cfg(not(target_os = "windows"))]
    let mut file = File::open(path)?;

    let mut buf = Vec::new();
    if let Ok(meta) = file.metadata() {
        let len = meta.len();
        if len > 0 && len <= 64 * 1024 * 1024 {
            buf.reserve(len as usize);
        }
    }
    file.read_to_end(&mut buf)?;
    Ok(buf)
}

/// Safely reads a live file in read-only mode using full Windows shared-read flags
/// so files held open for writing by running programs (logs, DBs, active binaries)
/// can be copied without disturbing the running app. Retries once after 30ms on
/// sharing/lock/permission errors.
fn read_file_shared_live(path: &Path) -> std::io::Result<Vec<u8>> {
    match read_once_shared(path) {
        Ok(bytes) => Ok(bytes),
        Err(err) if is_locked_or_denied_error(&err) => {
            std::thread::sleep(Duration::from_millis(30));
            read_once_shared(path)
        }
        Err(err) => Err(err),
    }
}

fn record_skipped_locked(skipped_locked: &Mutex<Vec<String>>, path: &Path) {
    if let Ok(mut list) = skipped_locked.lock() {
        if list.len() < MAX_SKIPPED_LOCKED_REPORTED {
            let display = path.display().to_string();
            if !list.contains(&display) {
                list.push(display);
            }
        }
    }
}

struct CollectionProgressCtx<'a> {
    app: Option<&'a tauri::AppHandle>,
    job_id: &'a str,
    start: Instant,
    estimated_total_bytes: u64,
    collected_bytes: AtomicU64,
    collected_files: AtomicU64,
    last_emit_ms: AtomicU64,
}

impl<'a> CollectionProgressCtx<'a> {
    fn new(
        app: Option<&'a tauri::AppHandle>,
        job_id: &'a str,
        start: Instant,
        estimated_total_bytes: u64,
    ) -> Self {
        Self {
            app,
            job_id,
            start,
            estimated_total_bytes,
            collected_bytes: AtomicU64::new(0),
            collected_files: AtomicU64::new(0),
            last_emit_ms: AtomicU64::new(0),
        }
    }

    fn on_file_read(&self, bytes: u64, current_item: &str) {
        let done_bytes = self.collected_bytes.fetch_add(bytes, Ordering::Relaxed) + bytes;
        let done_files = self.collected_files.fetch_add(1, Ordering::Relaxed) + 1;

        let Some(handle) = self.app else {
            return;
        };

        let now_ms = self.start.elapsed().as_millis() as u64;
        let last_ms = self.last_emit_ms.load(Ordering::Relaxed);
        if now_ms.saturating_sub(last_ms) < 150 {
            return;
        }
        if self
            .last_emit_ms
            .compare_exchange(last_ms, now_ms, Ordering::SeqCst, Ordering::Relaxed)
            .is_err()
        {
            return;
        }

        let frac = if self.estimated_total_bytes > 0 {
            (done_bytes as f64 / self.estimated_total_bytes as f64).clamp(0.0, 1.0)
        } else {
            1.0 - (1.0 / (1.0 + done_files as f64 / 200.0))
        };
        let pct = (5.0 + frac * 20.0).min(25.0);
        let elapsed = self.start.elapsed().as_secs_f64().max(0.001);
        let speed_mbps = (done_bytes as f64 / (1024.0 * 1024.0)) / elapsed;

        emit_job_progress(
            handle,
            JobProgressEvent {
                job_id: self.job_id.to_string(),
                job_type: "pack".to_string(),
                stage: format!("Collecting files ({} read)", done_files),
                current_block: None,
                current_item: Some(current_item.to_string()),
                percent: pct,
                processed_bytes: done_bytes,
                compressed_bytes: None,
                total_bytes: self.estimated_total_bytes.max(done_bytes),
                speed_mbps,
                compression_ratio: None,
                eta_seconds: None,
                done: false,
                cancelled: false,
                error: None,
            },
        );
    }
}

struct RootSource<'a> {
    id: String,
    tokenized_root: String,
    dir_id: Option<String>,
    app_id: Option<String>,
    source_path: &'a Path,
    excluded_subpaths: Vec<String>,
}

fn norm_win_path_lower(p: &Path) -> String {
    p.to_string_lossy()
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_ascii_lowercase()
}

fn path_matches_or_inside(candidate_lower: &str, prefix_lower: &str) -> bool {
    if candidate_lower == prefix_lower {
        return true;
    }
    candidate_lower
        .strip_prefix(prefix_lower)
        .is_some_and(|rest| rest.starts_with('\\'))
}

fn collect_roots_block_entries(
    roots: &[RootSource<'_>],
    globs: &[CompiledGlob],
    ctx: &TokenContext,
    cancel_flag: Option<&Arc<AtomicBool>>,
    skipped_locked: &Mutex<Vec<String>>,
    progress: Option<&CollectionProgressCtx<'_>>,
) -> Result<Option<Vec<u8>>, String> {
    let mut root_metas: Vec<BlockRootMeta> = Vec::new();
    let mut entries: Vec<ArchiveEntry> = Vec::new();
    let multi_root = roots.len() > 1;

    for root in roots {
        if cancel_flag.map(|f| f.load(Ordering::SeqCst)).unwrap_or(false) {
            return Err("Pack operation cancelled by user".to_string());
        }
        let meta = match fs::symlink_metadata(root.source_path) {
            Ok(m) => m,
            Err(e) => {
                if is_locked_or_denied_error(&e) {
                    record_skipped_locked(skipped_locked, root.source_path);
                }
                continue;
            }
        };
        if meta.file_type().is_symlink() {
            continue;
        }

        if meta.is_file() {
            let file_name = root
                .source_path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("file")
                .to_string();
            if should_exclude(&file_name, &file_name, false, globs) {
                continue;
            }
            let bytes = match read_file_shared_live(root.source_path) {
                Ok(b) => b,
                Err(e) if is_locked_or_denied_error(&e) => {
                    record_skipped_locked(skipped_locked, root.source_path);
                    continue;
                }
                Err(e) => {
                    return Err(format!(
                        "Failed to read file '{}': {}",
                        root.source_path.display(),
                        e
                    ));
                }
            };
            let processed = tokenize_config_bytes(&file_name, &bytes, ctx);
            if let Some(p) = progress {
                p.on_file_read(bytes.len() as u64, &file_name);
            }
            let rel_path = if multi_root {
                format!("{}/{}", root.id, file_name)
            } else {
                file_name
            };
            root_metas.push(BlockRootMeta {
                id: root.id.clone(),
                tokenized_root: root.tokenized_root.clone(),
                dir_id: root.dir_id.clone(),
                app_id: root.app_id.clone(),
                is_single_file: true,
            });
            entries.push(ArchiveEntry {
                entry_type: ENTRY_TYPE_FILE,
                mtime_secs: file_mtime_secs(&meta),
                rel_path,
                data: processed,
            });
            continue;
        }

        if !meta.is_dir() {
            continue;
        }

        root_metas.push(BlockRootMeta {
            id: root.id.clone(),
            tokenized_root: root.tokenized_root.clone(),
            dir_id: root.dir_id.clone(),
            app_id: root.app_id.clone(),
            is_single_file: false,
        });

        let base = root.source_path;
        let excluded_subpaths = &root.excluded_subpaths;
        let walker = WalkDir::new(base)
            .follow_links(false)
            .into_iter()
            .filter_entry(|e| {
                if e.depth() == 0 {
                    return true;
                }
                if e.path_is_symlink() {
                    return false;
                }
                if !excluded_subpaths.is_empty() {
                    let entry_norm = norm_win_path_lower(e.path());
                    if excluded_subpaths
                        .iter()
                        .any(|ex| path_matches_or_inside(&entry_norm, ex))
                    {
                        return false;
                    }
                }
                let Ok(rel) = e.path().strip_prefix(base) else {
                    return false;
                };
                let rel_slash = rel.to_string_lossy().replace('\\', "/");
                let fname = e.file_name().to_string_lossy();
                !should_exclude(&rel_slash, &fname, e.file_type().is_dir(), globs)
            });

        for item in walker {
            if cancel_flag.map(|f| f.load(Ordering::SeqCst)).unwrap_or(false) {
                return Err("Pack operation cancelled by user".to_string());
            }
            let entry = match item {
                Ok(e) => e,
                Err(walk_err) => {
                    if let (Some(io_err), Some(path)) = (walk_err.io_error(), walk_err.path()) {
                        if is_locked_or_denied_error(io_err) {
                            record_skipped_locked(skipped_locked, path);
                        }
                    }
                    continue;
                }
            };
            if entry.depth() == 0 {
                continue;
            }
            let Ok(rel) = entry.path().strip_prefix(base) else {
                continue;
            };
            let rel_slash = rel.to_string_lossy().replace('\\', "/");
            if rel_slash.is_empty() {
                continue;
            }
            let full_rel = if multi_root {
                format!("{}/{}", root.id, rel_slash)
            } else {
                rel_slash.clone()
            };
            let Ok(md) = entry.metadata() else {
                continue;
            };
            if entry.file_type().is_dir() {
                entries.push(ArchiveEntry {
                    entry_type: ENTRY_TYPE_DIR,
                    mtime_secs: file_mtime_secs(&md),
                    rel_path: full_rel,
                    data: Vec::new(),
                });
            } else if entry.file_type().is_file() {
                let raw_bytes = match read_file_shared_live(entry.path()) {
                    Ok(b) => b,
                    Err(e) if is_locked_or_denied_error(&e) => {
                        record_skipped_locked(skipped_locked, entry.path());
                        continue;
                    }
                    Err(_) => continue,
                };
                let processed = tokenize_config_bytes(&rel_slash, &raw_bytes, ctx);
                if let Some(p) = progress {
                    p.on_file_read(raw_bytes.len() as u64, &rel_slash);
                }
                entries.push(ArchiveEntry {
                    entry_type: ENTRY_TYPE_FILE,
                    mtime_secs: file_mtime_secs(&md),
                    rel_path: full_rel,
                    data: processed,
                });
            }
        }
    }

    if root_metas.is_empty() {
        return Ok(None);
    }

    let meta_bytes = serde_json::to_vec(&root_metas)
        .map_err(|e| format!("Failed to serialize block root metadata: {}", e))?;
    let mut final_entries = Vec::with_capacity(entries.len() + 1);
    final_entries.push(ArchiveEntry {
        entry_type: ENTRY_TYPE_META,
        mtime_secs: 0,
        rel_path: ROOTS_META_PATH.to_string(),
        data: meta_bytes,
    });
    final_entries.extend(entries);

    let encoded = format::encode_entries(&final_entries)?;
    Ok(Some(encoded))
}

fn parse_registry_spec(raw: &str) -> Option<(String, String)> {
    let trimmed = raw.trim().replace('/', "\\");
    let upper = trimmed.to_ascii_uppercase();
    if let Some(rest) = upper
        .strip_prefix("HKCU\\")
        .or_else(|| upper.strip_prefix("HKEY_CURRENT_USER\\"))
    {
        let prefix_len = trimmed.len() - rest.len();
        return Some(("HKCU".to_string(), trimmed[prefix_len..].to_string()));
    }
    if let Some(rest) = upper
        .strip_prefix("HKLM\\")
        .or_else(|| upper.strip_prefix("HKEY_LOCAL_MACHINE\\"))
    {
        let prefix_len = trimmed.len() - rest.len();
        return Some(("HKLM".to_string(), trimmed[prefix_len..].to_string()));
    }
    None
}

pub fn pack_bundle_with_job(
    config: &PackConfig,
    footprints: &[AppFootprint],
    app: Option<&tauri::AppHandle>,
    cancel_flag: Option<&Arc<AtomicBool>>,
    job_id: &str,
) -> Result<PackResult, String> {
    let start = Instant::now();

    if footprints.is_empty()
        && config.extra_paths.is_empty()
        && config.extra_registry_keys.is_empty()
        && config.extra_env_vars.is_empty()
    {
        return Err("Nothing selected to pack: no footprints or extra items provided".to_string());
    }

    let globs = compile_globs(&config.exclusion_globs);
    let ctx = TokenContext::from_current_env(footprints, &HashMap::new(), &HashMap::new());

    let estimated_collect_bytes: u64 = footprints
        .iter()
        .map(|fp| {
            let mut sum = 0u64;
            if config.include_runtime {
                sum = sum.saturating_add(fp.runtime_size_bytes);
            }
            let selected_subkeys = config.selected_memory_subkeys.get(&fp.app_id);
            for mem in &fp.memory_items {
                let is_selected = match selected_subkeys {
                    Some(list) => list.iter().any(|s| s == &mem.subkey),
                    None => mem.selected_by_default,
                };
                if is_selected {
                    sum = sum.saturating_add(mem.size_bytes);
                }
            }
            if config.include_cache {
                for hd in &fp.cache_paths {
                    sum = sum.saturating_add(hd.size_bytes);
                }
            }
            sum
        })
        .sum();
    let collect_progress = CollectionProgressCtx::new(app, job_id, start, estimated_collect_bytes);

    if let Some(handle) = app {
        emit_job_progress(
            handle,
            JobProgressEvent {
                job_id: job_id.to_string(),
                job_type: "pack".to_string(),
                stage: "Collecting files and metadata".to_string(),
                current_block: None,
                current_item: None,
                percent: 5.0,
                processed_bytes: 0,
                compressed_bytes: None,
                total_bytes: estimated_collect_bytes,
                speed_mbps: 0.0,
                compression_ratio: None,
                eta_seconds: None,
                done: false,
                cancelled: false,
                error: None,
            },
        );
    }

    let mut raw_blocks: Vec<RawBlockInput> = Vec::new();
    let skipped_locked: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let mut app_summaries: Vec<PackageAppSummary> = Vec::new();
    let mut all_heavy_dirs: Vec<HeavyDirInfo> = Vec::new();
    let mut seen_heavy_ids: HashSet<String> = HashSet::new();
    let mut all_env_vars: Vec<EnvVarEntry> = Vec::new();
    let mut seen_env_keys: HashSet<(String, String)> = HashSet::new();
    let mut dep_graph: HashMap<String, Vec<String>> = HashMap::new();
    let mut app_ids: Vec<String> = Vec::new();

    let standard_ctx = TokenContext::from_current_env(&[], &HashMap::new(), &HashMap::new());
    let sfx_icon_uri = sfx::select_sfx_icon_from_footprints(&footprints);

    for fp in footprints {
        if cancel_flag.map(|f| f.load(Ordering::SeqCst)).unwrap_or(false) {
            return Err("Pack operation cancelled by user".to_string());
        }
        app_ids.push(fp.app_id.clone());
        dep_graph.insert(fp.app_id.clone(), fp.linked_app_ids.clone());
        let selected_subkeys_for_summary = config.selected_memory_subkeys.get(&fp.app_id);
        let memory_paths: Vec<MemorySubItem> = fp
            .memory_items
            .iter()
            .filter(|mem| match selected_subkeys_for_summary {
                Some(list) => list.iter().any(|s| s == &mem.subkey),
                None => mem.selected_by_default,
            })
            .map(|mem| {
                let mut cloned = mem.clone();
                cloned.path = tokenize_string(&cloned.path, &standard_ctx);
                cloned
            })
            .collect();
        app_summaries.push(PackageAppSummary {
            id: fp.app_id.clone(),
            name: fp.app_name.clone(),
            version: fp.version.clone(),
            icon_base64: fp.icon_base64.clone(),
            recipe_id: None,
            linked_app_ids: fp.linked_app_ids.clone(),
            original_install_location: fp
                .install_location
                .as_ref()
                .map(|p| tokenize_string(p, &standard_ctx)),
            memory_paths,
        });

        for hd in fp.cache_paths.iter().chain(fp.relocation_items.iter()) {
            if seen_heavy_ids.insert(hd.id.clone()) {
                let mut tokenized_hd = hd.clone();
                tokenized_hd.path = tokenize_string(&hd.path, &standard_ctx);
                all_heavy_dirs.push(tokenized_hd);
            }
        }

        // Icon block
        if let Some(ref icon_b64) = fp.icon_base64 {
            if !icon_b64.is_empty() {
                raw_blocks.push(RawBlockInput {
                    key: format!("icon.{}", fp.app_id),
                    app_id: fp.app_id.clone(),
                    layer: "icon".to_string(),
                    subkey: None,
                    payload: icon_b64.as_bytes().to_vec(),
                });
            }
        }

        // Runtime block
        if config.include_runtime {
            if let Some(ref install_loc) = fp.install_location {
                let install_path = Path::new(install_loc);
                if install_path.exists() {
                    let root = RootSource {
                        id: "0".to_string(),
                        tokenized_root: format!("{{{{INSTALL_ROOT:{}}}}}", fp.app_id),
                        dir_id: None,
                        app_id: Some(fp.app_id.clone()),
                        source_path: install_path,
                        excluded_subpaths: Vec::new(),
                    };
                    if let Some(payload) = collect_roots_block_entries(
                        &[root],
                        &globs,
                        &ctx,
                        cancel_flag,
                        &skipped_locked,
                        Some(&collect_progress),
                    )? {
                        raw_blocks.push(RawBlockInput {
                            key: format!("{}.runtime", fp.app_id),
                            app_id: fp.app_id.clone(),
                            layer: "runtime".to_string(),
                            subkey: None,
                            payload,
                        });
                    }
                }
            }
        }

        // Memory subkey blocks (excluding any descendant cache/relocation/more-specific memory dirs)
        let selected_subkeys = config.selected_memory_subkeys.get(&fp.app_id);
        for (mem_idx, mem) in fp.memory_items.iter().enumerate() {
            let is_selected = match selected_subkeys {
                Some(list) => list.iter().any(|s| s == &mem.subkey),
                None => mem.selected_by_default,
            };
            if !is_selected {
                continue;
            }
            let mem_path = Path::new(&mem.path);
            if !mem_path.exists() {
                continue;
            }
            let mem_norm = norm_win_path_lower(mem_path);
            let mut excluded_subpaths: Vec<String> = Vec::new();
            for hd in fp.cache_paths.iter().chain(fp.relocation_items.iter()) {
                let hd_norm = norm_win_path_lower(Path::new(&hd.path));
                if hd_norm != mem_norm && path_matches_or_inside(&hd_norm, &mem_norm) {
                    excluded_subpaths.push(hd_norm);
                }
            }
            for (other_idx, other_mem) in fp.memory_items.iter().enumerate() {
                if other_idx == mem_idx {
                    continue;
                }
                let other_norm = norm_win_path_lower(Path::new(&other_mem.path));
                if other_norm != mem_norm && path_matches_or_inside(&other_norm, &mem_norm) {
                    excluded_subpaths.push(other_norm);
                }
            }
            let tokenized_root = tokenize_string(&mem.path, &ctx);
            let root = RootSource {
                id: "0".to_string(),
                tokenized_root,
                dir_id: None,
                app_id: Some(fp.app_id.clone()),
                source_path: mem_path,
                excluded_subpaths,
            };
            if let Some(payload) = collect_roots_block_entries(
                &[root],
                &globs,
                &ctx,
                cancel_flag,
                &skipped_locked,
                Some(&collect_progress),
            )? {
                raw_blocks.push(RawBlockInput {
                    key: format!("{}.memory.{}", fp.app_id, mem.subkey),
                    app_id: fp.app_id.clone(),
                    layer: "memory".to_string(),
                    subkey: Some(mem.subkey.clone()),
                    payload,
                });
            }
        }

        // Cache block
        if config.include_cache && !fp.cache_paths.is_empty() {
            let roots: Vec<RootSource<'_>> = fp
                .cache_paths
                .iter()
                .enumerate()
                .filter(|(_, hd)| Path::new(&hd.path).exists())
                .map(|(idx, hd)| RootSource {
                    id: idx.to_string(),
                    tokenized_root: format!("{{{{HEAVY_DIR:{}}}}}", hd.id),
                    dir_id: Some(hd.id.clone()),
                    app_id: Some(fp.app_id.clone()),
                    source_path: Path::new(&hd.path),
                    excluded_subpaths: Vec::new(),
                })
                .collect();
            if !roots.is_empty() {
                if let Some(payload) = collect_roots_block_entries(
                    &roots,
                    &globs,
                    &ctx,
                    cancel_flag,
                    &skipped_locked,
                    Some(&collect_progress),
                )? {
                    raw_blocks.push(RawBlockInput {
                        key: format!("{}.cache", fp.app_id),
                        app_id: fp.app_id.clone(),
                        layer: "cache".to_string(),
                        subkey: None,
                        payload,
                    });
                }
            }
        }

        // Registry block
        if !fp.registry_keys.is_empty() {
            let mut dumps: Vec<RegistryKeyDump> = Vec::new();
            for entry in &fp.registry_keys {
                if let Ok(mut dump) = export_registry_subtree(&entry.hive, &entry.key_path) {
                    tokenize_registry_dump(&mut dump, &ctx);
                    dumps.push(dump);
                }
            }
            if !dumps.is_empty() {
                let bytes = serde_json::to_vec(&dumps)
                    .map_err(|e| format!("Failed to serialize registry dump: {}", e))?;
                raw_blocks.push(RawBlockInput {
                    key: format!("{}.registry", fp.app_id),
                    app_id: fp.app_id.clone(),
                    layer: "registry".to_string(),
                    subkey: None,
                    payload: bytes,
                });
            }
        }

        // Env vars block
        if !fp.env_vars.is_empty() {
            let mut tokenized_envs = Vec::with_capacity(fp.env_vars.len());
            for env in &fp.env_vars {
                let mut e = env.clone();
                e.value = tokenize_string(&env.value, &ctx);
                if seen_env_keys.insert((e.scope.to_ascii_lowercase(), e.name.to_ascii_uppercase()))
                {
                    all_env_vars.push(e.clone());
                }
                tokenized_envs.push(e);
            }
            let bytes = serde_json::to_vec(&tokenized_envs)
                .map_err(|e| format!("Failed to serialize env vars: {}", e))?;
            raw_blocks.push(RawBlockInput {
                key: format!("{}.env", fp.app_id),
                app_id: fp.app_id.clone(),
                layer: "env".to_string(),
                subkey: None,
                payload: bytes,
            });
        }

        // Shortcuts block
        if !fp.shortcuts.is_empty() {
            let tokenized_shortcuts: Vec<ShortcutEntry> = fp
                .shortcuts
                .iter()
                .map(|s| ShortcutEntry {
                    name: s.name.clone(),
                    location: s.location.clone(),
                    lnk_path: tokenize_string(&s.lnk_path, &ctx),
                    target_path: tokenize_string(&s.target_path, &ctx),
                    arguments: s.arguments.as_ref().map(|a| tokenize_string(a, &ctx)),
                    icon_path: s.icon_path.as_ref().map(|i| tokenize_string(i, &ctx)),
                })
                .collect();
            let bytes = serde_json::to_vec(&tokenized_shortcuts)
                .map_err(|e| format!("Failed to serialize shortcuts: {}", e))?;
            raw_blocks.push(RawBlockInput {
                key: format!("{}.shortcuts", fp.app_id),
                app_id: fp.app_id.clone(),
                layer: "shortcuts".to_string(),
                subkey: None,
                payload: bytes,
            });
        }
    }

    // Extra paths
    if !config.extra_paths.is_empty() {
        let extra_roots: Vec<RootSource<'_>> = config
            .extra_paths
            .iter()
            .enumerate()
            .filter(|(_, p)| Path::new(p.trim()).exists())
            .map(|(idx, p)| {
                let path_obj = Path::new(p.trim());
                let tokenized = if path_obj.is_file() {
                    let parent = path_obj
                        .parent()
                        .map(|par| par.to_string_lossy().to_string())
                        .unwrap_or_default();
                    tokenize_string(&parent, &ctx)
                } else {
                    tokenize_string(p.trim(), &ctx)
                };
                RootSource {
                    id: idx.to_string(),
                    tokenized_root: tokenized,
                    dir_id: None,
                    app_id: Some("extra".to_string()),
                    source_path: path_obj,
                    excluded_subpaths: Vec::new(),
                }
            })
            .collect();
        if !extra_roots.is_empty() {
            if let Some(payload) = collect_roots_block_entries(
                &extra_roots,
                &globs,
                &ctx,
                cancel_flag,
                &skipped_locked,
                Some(&collect_progress),
            )? {
                raw_blocks.push(RawBlockInput {
                    key: "extra.memory.extra_paths".to_string(),
                    app_id: "extra".to_string(),
                    layer: "memory".to_string(),
                    subkey: Some("extra_paths".to_string()),
                    payload,
                });
            }
        }
    }

    // Extra registry keys
    if !config.extra_registry_keys.is_empty() {
        let mut extra_dumps = Vec::new();
        for raw_key in &config.extra_registry_keys {
            if let Some((hive, subkey)) = parse_registry_spec(raw_key) {
                if let Ok(mut dump) = export_registry_subtree(&hive, &subkey) {
                    tokenize_registry_dump(&mut dump, &ctx);
                    extra_dumps.push(dump);
                }
            }
        }
        if !extra_dumps.is_empty() {
            let bytes = serde_json::to_vec(&extra_dumps)
                .map_err(|e| format!("Failed to serialize extra registry keys: {}", e))?;
            raw_blocks.push(RawBlockInput {
                key: "extra.registry".to_string(),
                app_id: "extra".to_string(),
                layer: "registry".to_string(),
                subkey: None,
                payload: bytes,
            });
        }
    }

    // Extra ENV vars
    if !config.extra_env_vars.is_empty() {
        let system_envs = read_env_vars();
        let mut extra_envs = Vec::new();
        for name in &config.extra_env_vars {
            let clean_name = name.trim();
            if clean_name.is_empty() {
                continue;
            }
            if let Some(found) = system_envs
                .iter()
                .find(|e| e.name.eq_ignore_ascii_case(clean_name))
            {
                let mut e = found.clone();
                e.value = tokenize_string(&found.value, &ctx);
                if seen_env_keys.insert((e.scope.to_ascii_lowercase(), e.name.to_ascii_uppercase()))
                {
                    all_env_vars.push(e.clone());
                }
                extra_envs.push(e);
            } else if let Ok(val) = std::env::var(clean_name) {
                let e = EnvVarEntry {
                    scope: "user".to_string(),
                    name: clean_name.to_string(),
                    value: tokenize_string(&val, &ctx),
                    is_path_list: val.contains(';'),
                    matched_tokens: Vec::new(),
                };
                if seen_env_keys.insert((e.scope.to_ascii_lowercase(), e.name.to_ascii_uppercase()))
                {
                    all_env_vars.push(e.clone());
                }
                extra_envs.push(e);
            }
        }
        if !extra_envs.is_empty() {
            let bytes = serde_json::to_vec(&extra_envs)
                .map_err(|e| format!("Failed to serialize extra env vars: {}", e))?;
            raw_blocks.push(RawBlockInput {
                key: "extra.env".to_string(),
                app_id: "extra".to_string(),
                layer: "env".to_string(),
                subkey: None,
                payload: bytes,
            });
        }
    }

    // Dependency order & manifest
    let dependency_order = resolve_dependency_order(&app_ids, &dep_graph);
    let runtime_snapshot = if config.include_runtime_snapshot {
        Some(collect_runtime_snapshot())
    } else {
        None
    };

    let manifest = PackageManifest {
        format_version: format::FORMAT_VERSION,
        package_name: config.package_name.clone(),
        created_at: chrono::Utc::now().to_rfc3339(),
        machine_name: std::env::var("COMPUTERNAME")
            .or_else(|_| std::env::var("HOSTNAME"))
            .unwrap_or_else(|_| "UNKNOWN".to_string()),
        os_arch: std::env::consts::ARCH.to_string(),
        app_ids,
        apps: app_summaries,
        heavy_dirs: all_heavy_dirs,
        env_vars: all_env_vars,
        dependency_order,
        runtime_snapshot,
    };
    let manifest_bytes = serde_json::to_vec(&manifest)
        .map_err(|e| format!("Failed to serialize manifest.json: {}", e))?;
    raw_blocks.push(RawBlockInput {
        key: "manifest.json".to_string(),
        app_id: "manifest".to_string(),
        layer: "manifest".to_string(),
        subkey: None,
        payload: manifest_bytes,
    });

    // Encryption setup
    let password = config.password.as_deref().filter(|p| !p.is_empty());
    let encrypted = password.is_some();
    let (salt_nonce, derived_key) = if let Some(pw) = password {
        let (salt, base_nonce) = format::generate_salt_and_nonce()?;
        let key = format::derive_key(&salt, pw);
        (Some((salt, base_nonce)), Some(key))
    } else {
        (None, None)
    };

    let total_uncompressed_bytes: u64 = raw_blocks.iter().map(|b| b.payload.len() as u64).sum();
    let total_blocks = raw_blocks.len();

    if let Some(handle) = app {
        emit_job_progress(
            handle,
            JobProgressEvent {
                job_id: job_id.to_string(),
                job_type: "pack".to_string(),
                stage: "Compressing blocks".to_string(),
                current_block: None,
                current_item: None,
                percent: 25.0,
                processed_bytes: 0,
                compressed_bytes: Some(0),
                total_bytes: total_uncompressed_bytes,
                speed_mbps: 0.0,
                compression_ratio: None,
                eta_seconds: None,
                done: false,
                cancelled: false,
                error: None,
            },
        );
    }

    // Parallel chunked compression + per-block AEAD encryption
    let compress_start = Instant::now();
    let next_idx = AtomicUsize::new(0);
    let processed_bytes_atomic = AtomicU64::new(0);
    let compressed_bytes_atomic = AtomicU64::new(0);
    let last_emit_ms = AtomicU64::new(0);
    let results_slots: Vec<Mutex<Option<PreparedBlock>>> =
        (0..total_blocks).map(|_| Mutex::new(None)).collect();
    let first_error: Mutex<Option<String>> = Mutex::new(None);
    let worker_count = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .clamp(1, 8)
        .min(total_blocks.max(1));

    let compression_level = config.compression_level;
    let key_ref = derived_key.as_deref();
    let nonce_ref = salt_nonce.as_ref().map(|(_, n)| n);

    let emit_compress_progress =
        |block_key: &str, item_label: Option<&str>, force: bool| {
            let Some(handle) = app else {
                return;
            };
            let now_ms = compress_start.elapsed().as_millis() as u64;
            if !force {
                let last_ms = last_emit_ms.load(Ordering::Relaxed);
                if now_ms.saturating_sub(last_ms) < 120 {
                    return;
                }
                if last_emit_ms
                    .compare_exchange(last_ms, now_ms, Ordering::SeqCst, Ordering::Relaxed)
                    .is_err()
                {
                    return;
                }
            } else {
                last_emit_ms.store(now_ms, Ordering::Relaxed);
            }

            let done_uncompressed = processed_bytes_atomic.load(Ordering::Relaxed);
            let done_compressed = compressed_bytes_atomic.load(Ordering::Relaxed);
            let pct = if total_uncompressed_bytes > 0 {
                25.0 + (done_uncompressed as f64 / total_uncompressed_bytes as f64) * 67.0
            } else {
                60.0
            };
            let elapsed = compress_start.elapsed().as_secs_f64().max(0.001);
            let speed_bps = done_uncompressed as f64 / elapsed;
            let speed_mbps = speed_bps / (1024.0 * 1024.0);
            let compression_ratio = if done_uncompressed > 0 {
                Some(
                    (1.0 - (done_compressed as f64 / done_uncompressed as f64)).clamp(0.0, 0.99),
                )
            } else {
                None
            };
            let remaining_bytes = total_uncompressed_bytes.saturating_sub(done_uncompressed);
            let eta_seconds = if remaining_bytes == 0 {
                Some(0)
            } else if speed_bps > 1.0 {
                Some(((remaining_bytes as f64) / speed_bps).ceil().max(1.0) as u64)
            } else {
                None
            };
            emit_job_progress(
                handle,
                JobProgressEvent {
                    job_id: job_id.to_string(),
                    job_type: "pack".to_string(),
                    stage: format!("Compressing {}", block_key),
                    current_block: Some(block_key.to_string()),
                    current_item: item_label.map(|s| s.to_string()),
                    percent: pct.min(92.0),
                    processed_bytes: done_uncompressed,
                    compressed_bytes: Some(done_compressed),
                    total_bytes: total_uncompressed_bytes,
                    speed_mbps,
                    compression_ratio,
                    eta_seconds,
                    done: false,
                    cancelled: false,
                    error: None,
                },
            );
        };

    std::thread::scope(|s| {
        for _ in 0..worker_count {
            s.spawn(|| loop {
                if cancel_flag.map(|f| f.load(Ordering::SeqCst)).unwrap_or(false) {
                    let mut err_guard = first_error.lock().unwrap();
                    if err_guard.is_none() {
                        *err_guard = Some("Pack operation cancelled by user".to_string());
                    }
                    break;
                }
                if first_error.lock().unwrap().is_some() {
                    break;
                }

                let idx = next_idx.fetch_add(1, Ordering::SeqCst);
                if idx >= total_blocks {
                    break;
                }

                let raw = &raw_blocks[idx];
                let sha_hex = format::sha256_hex(&raw.payload);
                let mut reported_comp: usize = 0;
                let compressed = match format::compress_payload_with_progress(
                    &raw.payload,
                    compression_level,
                    &|| cancel_flag.map(|f| f.load(Ordering::SeqCst)).unwrap_or(false),
                    |chunk_raw_len, comp_so_far| {
                        processed_bytes_atomic.fetch_add(chunk_raw_len as u64, Ordering::Relaxed);
                        if comp_so_far >= reported_comp {
                            let delta = comp_so_far - reported_comp;
                            reported_comp = comp_so_far;
                            compressed_bytes_atomic.fetch_add(delta as u64, Ordering::Relaxed);
                        }
                        emit_compress_progress(&raw.key, None, false);
                    },
                ) {
                    Ok(c) => c,
                    Err(e) => {
                        let mut err_guard = first_error.lock().unwrap();
                        if err_guard.is_none() {
                            *err_guard = Some(e);
                        }
                        break;
                    }
                };

                let payload_on_disk = if let (Some(k), Some(bn)) = (key_ref, nonce_ref) {
                    match format::encrypt_block(k, bn, idx as u64, &raw.key, &compressed) {
                        Ok(ct) => ct,
                        Err(e) => {
                            let mut err_guard = first_error.lock().unwrap();
                            if err_guard.is_none() {
                                *err_guard = Some(e);
                            }
                            break;
                        }
                    }
                } else {
                    compressed
                };

                let raw_len = raw.payload.len() as u64;
                let comp_len = payload_on_disk.len() as u64;
                let reported_u64 = reported_comp as u64;
                if comp_len >= reported_u64 {
                    compressed_bytes_atomic.fetch_add(comp_len - reported_u64, Ordering::Relaxed);
                } else {
                    compressed_bytes_atomic.fetch_sub(reported_u64 - comp_len, Ordering::Relaxed);
                }

                let prepared = PreparedBlock {
                    key: raw.key.clone(),
                    app_id: raw.app_id.clone(),
                    layer: raw.layer.clone(),
                    subkey: raw.subkey.clone(),
                    uncompressed_size: raw_len,
                    sha256_hex: sha_hex,
                    payload_on_disk,
                    encrypted,
                };

                *results_slots[idx].lock().unwrap() = Some(prepared);
                emit_compress_progress(&raw.key, None, false);
            });
        }
    });

    if let Some(err) = first_error.into_inner().unwrap() {
        let cancelled = cancel_flag.map(|f| f.load(Ordering::SeqCst)).unwrap_or(false);
        if let Some(handle) = app {
            emit_job_progress(
                handle,
                JobProgressEvent {
                    job_id: job_id.to_string(),
                    job_type: "pack".to_string(),
                    stage: if cancelled {
                        "Cancelled".to_string()
                    } else {
                        "Failed".to_string()
                    },
                    current_block: None,
                    current_item: None,
                    percent: 0.0,
                    processed_bytes: 0,
                    compressed_bytes: None,
                    total_bytes: total_uncompressed_bytes,
                    speed_mbps: 0.0,
                    compression_ratio: None,
                    eta_seconds: None,
                    done: true,
                    cancelled,
                    error: Some(err.clone()),
                },
            );
        }
        return Err(err);
    }

    let prepared_blocks: Vec<PreparedBlock> = results_slots
        .into_iter()
        .map(|m| m.into_inner().unwrap().expect("block slot populated"))
        .collect();

    let output_mode = config.effective_output_mode();
    let requested_out = PathBuf::from(&config.output_path);
    let requested_is_exe = requested_out
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("exe"))
        .unwrap_or(false);

    let final_comp_bytes: u64 = prepared_blocks
        .iter()
        .map(|b| b.payload_on_disk.len() as u64)
        .sum();

    if let Some(handle) = app {
        let live_ratio = if total_uncompressed_bytes > 0 {
            Some(
                (1.0 - (final_comp_bytes as f64 / total_uncompressed_bytes as f64))
                    .clamp(0.0, 0.99),
            )
        } else {
            None
        };
        let elapsed = compress_start.elapsed().as_secs_f64().max(0.001);
        let speed_mbps = (total_uncompressed_bytes as f64 / (1024.0 * 1024.0)) / elapsed;
        emit_job_progress(
            handle,
            JobProgressEvent {
                job_id: job_id.to_string(),
                job_type: "pack".to_string(),
                stage: match output_mode {
                    PackOutputMode::ExeOnly => "Writing standalone .exe installer".to_string(),
                    PackOutputMode::Both => "Writing .clonebox & .exe installer".to_string(),
                    PackOutputMode::CloneboxOnly => "Writing package file".to_string(),
                },
                current_block: None,
                current_item: Some(config.output_path.clone()),
                percent: 94.0,
                processed_bytes: total_uncompressed_bytes,
                compressed_bytes: Some(final_comp_bytes),
                total_bytes: total_uncompressed_bytes,
                speed_mbps,
                compression_ratio: live_ratio,
                eta_seconds: Some(1),
                done: false,
                cancelled: false,
                error: None,
            },
        );
    }

    let total_compressed_bytes = final_comp_bytes;

    let (primary_package_path, sfx_path, output_file_bytes, sfx_file_bytes) = match output_mode {
        PackOutputMode::ExeOnly => {
            let exe_out = if requested_is_exe {
                requested_out.clone()
            } else {
                requested_out.with_extension("exe")
            };
            if let Some(parent) = exe_out.parent() {
                if !parent.as_os_str().is_empty() {
                    fs::create_dir_all(parent)
                        .map_err(|e| format!("Failed to create output directory: {}", e))?;
                }
            }
            let stub = sfx::find_sfx_stub_exe()?;
            let prepared_stub = sfx::TempPatchedStub::prepare(&stub, sfx_icon_uri.as_deref())?;
            let tmp_exe = exe_out.with_extension(format!("exe.tmp.{}", uuid::Uuid::new_v4()));

            let write_exe_res = (|| -> Result<(), String> {
                if cancel_flag.map(|f| f.load(Ordering::SeqCst)).unwrap_or(false) {
                    return Err("Pack operation cancelled by user".to_string());
                }
                let file = File::create(&tmp_exe).map_err(|e| {
                    format!(
                        "Failed to create temporary SFX output '{}': {}",
                        tmp_exe.display(),
                        e
                    )
                })?;
                let mut writer = BufWriter::with_capacity(256 * 1024, file);
                let stub_len =
                    sfx::copy_stub_to_writer(prepared_stub.path(), &mut writer, cancel_flag)?;
                format::write_archive_at_offset(
                    &mut writer,
                    stub_len,
                    encrypted,
                    salt_nonce,
                    &prepared_blocks,
                )?;
                sfx::write_sfx_trailer(&mut writer, stub_len)?;
                writer
                    .flush()
                    .map_err(|e| format!("Failed to flush SFX executable: {}", e))?;
                Ok(())
            })();

            if let Err(err) = write_exe_res {
                let _ = fs::remove_file(&tmp_exe);
                let cancelled = cancel_flag.map(|f| f.load(Ordering::SeqCst)).unwrap_or(false);
                if let Some(handle) = app {
                    emit_job_progress(
                        handle,
                        JobProgressEvent {
                            job_id: job_id.to_string(),
                            job_type: "pack".to_string(),
                            stage: "Pack failed".to_string(),
                            current_block: None,
                            current_item: None,
                            percent: 0.0,
                            processed_bytes: 0,
                            compressed_bytes: None,
                            total_bytes: total_uncompressed_bytes,
                            speed_mbps: 0.0,
                            compression_ratio: None,
                            eta_seconds: None,
                            done: true,
                            cancelled,
                            error: Some(err.clone()),
                        },
                    );
                }
                return Err(err);
            }

            if exe_out.exists() {
                let _ = fs::remove_file(&exe_out);
            }
            fs::rename(&tmp_exe, &exe_out).map_err(|e| {
                let _ = fs::remove_file(&tmp_exe);
                format!(
                    "Failed to finalize SFX executable '{}': {}",
                    exe_out.display(),
                    e
                )
            })?;
            sfx::notify_explorer_path_updated(&exe_out);

            let exe_len = fs::metadata(&exe_out)
                .map(|m| m.len())
                .unwrap_or(total_compressed_bytes);
            let exe_str = exe_out.to_string_lossy().to_string();
            (exe_str.clone(), Some(exe_str), exe_len, Some(exe_len))
        }
        PackOutputMode::CloneboxOnly | PackOutputMode::Both => {
            let cbx_out = if requested_is_exe {
                requested_out.with_extension("clonebox")
            } else {
                requested_out.clone()
            };
            if let Some(parent) = cbx_out.parent() {
                if !parent.as_os_str().is_empty() {
                    fs::create_dir_all(parent)
                        .map_err(|e| format!("Failed to create output directory: {}", e))?;
                }
            }
            let tmp_path =
                cbx_out.with_extension(format!("clonebox.tmp.{}", uuid::Uuid::new_v4()));

            let write_res = (|| -> Result<(), String> {
                if cancel_flag.map(|f| f.load(Ordering::SeqCst)).unwrap_or(false) {
                    return Err("Pack operation cancelled by user".to_string());
                }
                let file = File::create(&tmp_path).map_err(|e| {
                    format!(
                        "Failed to create temporary archive '{}': {}",
                        tmp_path.display(),
                        e
                    )
                })?;
                let mut writer = BufWriter::with_capacity(256 * 1024, file);
                format::write_archive(&mut writer, encrypted, salt_nonce, &prepared_blocks)?;
                Ok(())
            })();

            if let Err(err) = write_res {
                let _ = fs::remove_file(&tmp_path);
                let cancelled = cancel_flag.map(|f| f.load(Ordering::SeqCst)).unwrap_or(false);
                if let Some(handle) = app {
                    emit_job_progress(
                        handle,
                        JobProgressEvent {
                            job_id: job_id.to_string(),
                            job_type: "pack".to_string(),
                            stage: "Pack failed".to_string(),
                            current_block: None,
                            current_item: None,
                            percent: 0.0,
                            processed_bytes: 0,
                            compressed_bytes: None,
                            total_bytes: total_uncompressed_bytes,
                            speed_mbps: 0.0,
                            compression_ratio: None,
                            eta_seconds: None,
                            done: true,
                            cancelled,
                            error: Some(err.clone()),
                        },
                    );
                }
                return Err(err);
            }

            if cbx_out.exists() {
                let _ = fs::remove_file(&cbx_out);
            }
            fs::rename(&tmp_path, &cbx_out).map_err(|e| {
                let _ = fs::remove_file(&tmp_path);
                format!(
                    "Failed to finalize package '{}': {}",
                    cbx_out.display(),
                    e
                )
            })?;

            let cbx_len = fs::metadata(&cbx_out)
                .map(|m| m.len())
                .unwrap_or(total_compressed_bytes);
            let cbx_str = cbx_out.to_string_lossy().to_string();

            if output_mode == PackOutputMode::Both {
                if let Some(handle) = app {
                    let elapsed = compress_start.elapsed().as_secs_f64().max(0.001);
                    let speed_mbps = (total_uncompressed_bytes as f64 / (1024.0 * 1024.0)) / elapsed;
                    emit_job_progress(
                        handle,
                        JobProgressEvent {
                            job_id: job_id.to_string(),
                            job_type: "pack".to_string(),
                            stage: "Building standalone .exe installer".to_string(),
                            current_block: None,
                            current_item: Some(cbx_out.with_extension("exe").to_string_lossy().to_string()),
                            percent: 97.0,
                            processed_bytes: total_uncompressed_bytes,
                            compressed_bytes: Some(final_comp_bytes),
                            total_bytes: total_uncompressed_bytes,
                            speed_mbps,
                            compression_ratio: None,
                            eta_seconds: Some(1),
                            done: false,
                            cancelled: false,
                            error: None,
                        },
                    );
                }
                let exe_out = cbx_out.with_extension("exe");
                let stub = sfx::find_sfx_stub_exe()?;
                let sfx_job = format!("{}-sfx", job_id);
                let created = sfx::export_sfx_exe_with_stub_and_icon(
                    &stub,
                    &cbx_str,
                    &exe_out.to_string_lossy(),
                    sfx_icon_uri.as_deref(),
                    None,
                    cancel_flag,
                    &sfx_job,
                )?;
                let exe_len = fs::metadata(&created).map(|m| m.len()).ok();
                (cbx_str, Some(created), cbx_len, exe_len)
            } else {
                (cbx_str, None, cbx_len, None)
            }
        }
    };

    let compression_ratio = if total_uncompressed_bytes > 0 {
        1.0 - (total_compressed_bytes as f64 / total_uncompressed_bytes as f64)
    } else {
        0.0
    };
    let duration_ms = start.elapsed().as_millis() as u64;

    if let Some(handle) = app {
        let elapsed = start.elapsed().as_secs_f64().max(0.001);
        let speed_mbps = (total_uncompressed_bytes as f64 / (1024.0 * 1024.0)) / elapsed;
        emit_job_progress(
            handle,
            JobProgressEvent {
                job_id: job_id.to_string(),
                job_type: "pack".to_string(),
                stage: "Package ready".to_string(),
                current_block: None,
                current_item: Some(primary_package_path.clone()),
                percent: 100.0,
                processed_bytes: total_uncompressed_bytes,
                compressed_bytes: Some(sfx_file_bytes.unwrap_or(output_file_bytes)),
                total_bytes: total_uncompressed_bytes,
                speed_mbps,
                compression_ratio: Some(compression_ratio),
                eta_seconds: Some(0),
                done: true,
                cancelled: false,
                error: None,
            },
        );
    }

    let skipped_locked_files = skipped_locked.into_inner().unwrap_or_default();

    Ok(PackResult {
        package_path: primary_package_path,
        sfx_path,
        total_uncompressed_bytes,
        total_compressed_bytes,
        output_file_bytes,
        sfx_file_bytes,
        compression_ratio,
        block_count: total_blocks,
        duration_ms,
        encrypted,
        skipped_locked_files,
    })
}

pub fn pack_bundle_sync(
    config: &PackConfig,
    footprints: &[AppFootprint],
    app: Option<&tauri::AppHandle>,
    cancel_flag: Option<&Arc<AtomicBool>>,
) -> Result<PackResult, String> {
    let job_id = format!("pack-{}", uuid::Uuid::new_v4());
    pack_bundle_with_job(config, footprints, app, cancel_flag, &job_id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn test_read_file_shared_live_reads_file_open_for_writing() {
        let dir = std::env::temp_dir().join(format!(
            "clonebox_shared_live_{}",
            uuid::Uuid::new_v4()
        ));
        fs::create_dir_all(&dir).expect("create temp dir");
        let file_path = dir.join("live.log");

        // Hold the file open for writing with FILE_SHARE_READ only (typical active writer/logger)
        let mut opts = fs::OpenOptions::new();
        opts.create(true).write(true).truncate(true);
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::fs::OpenOptionsExt;
            opts.share_mode(0x1); // FILE_SHARE_READ
        }
        let mut writer = opts.open(&file_path).expect("open live writer handle");
        writer
            .write_all(b"live-process-payload-12345")
            .expect("write live payload");
        writer.flush().expect("flush live payload");

        // Must succeed while `writer` is still open
        let copied = read_file_shared_live(&file_path)
            .expect("read_file_shared_live must read a file held open for writing");
        assert_eq!(copied, b"live-process-payload-12345");

        drop(writer);
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn test_collect_roots_skips_exclusively_locked_file_safely() {
        use std::os::windows::fs::OpenOptionsExt;

        let dir = std::env::temp_dir().join(format!(
            "clonebox_locked_skip_{}",
            uuid::Uuid::new_v4()
        ));
        fs::create_dir_all(&dir).expect("create temp dir");

        let ok_path = dir.join("readable.txt");
        let locked_path = dir.join("strictly_locked.dat");
        fs::write(&ok_path, b"safe-content").expect("write readable file");

        // Hold strictly_locked.dat with share_mode(0) (exclusive lock like kernel/AV self-defense)
        let mut exclusive_handle = fs::OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .share_mode(0)
            .open(&locked_path)
            .expect("open exclusively locked file");
        exclusive_handle
            .write_all(b"secret-locked-bytes")
            .expect("write locked file");
        exclusive_handle.flush().expect("flush locked file");

        let ctx = TokenContext::from_current_env(&[], &HashMap::new(), &HashMap::new());
        let skipped_locked: Mutex<Vec<String>> = Mutex::new(Vec::new());
        let root = RootSource {
            id: "0".to_string(),
            tokenized_root: "{{INSTALL_ROOT:test}}".to_string(),
            dir_id: None,
            app_id: Some("test".to_string()),
            source_path: &dir,
            excluded_subpaths: Vec::new(),
        };

        let encoded =
            collect_roots_block_entries(&[root], &[], &ctx, None, &skipped_locked, None)
                .expect("collect_roots_block_entries must not fail on exclusively locked files")
                .expect("block payload should be produced");

        let decoded = format::decode_entries(&encoded).expect("archive block must remain valid");
        let paths: Vec<&str> = decoded.iter().map(|e| e.rel_path.as_str()).collect();
        assert!(paths.contains(&"readable.txt"));
        assert!(!paths.contains(&"strictly_locked.dat"));

        let skipped = skipped_locked.into_inner().unwrap();
        assert_eq!(skipped.len(), 1);
        assert_eq!(skipped[0], locked_path.display().to_string());

        drop(exclusive_handle);
        let _ = fs::remove_dir_all(&dir);
    }
}
