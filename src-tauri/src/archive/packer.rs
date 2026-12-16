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
    emit_job_progress, AppFootprint, EnvVarEntry, HeavyDirInfo, JobProgressEvent, PackConfig,
    PackResult, PackageAppSummary, PackageManifest, ShortcutEntry,
};
use glob::Pattern;
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Instant, UNIX_EPOCH};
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

struct RootSource<'a> {
    id: String,
    tokenized_root: String,
    dir_id: Option<String>,
    app_id: Option<String>,
    source_path: &'a Path,
}

fn collect_roots_block_entries(
    roots: &[RootSource<'_>],
    globs: &[CompiledGlob],
    ctx: &TokenContext,
    cancel_flag: Option<&Arc<AtomicBool>>,
) -> Result<Option<Vec<u8>>, String> {
    let mut root_metas: Vec<BlockRootMeta> = Vec::new();
    let mut entries: Vec<ArchiveEntry> = Vec::new();
    let multi_root = roots.len() > 1;

    for root in roots {
        if cancel_flag.map(|f| f.load(Ordering::SeqCst)).unwrap_or(false) {
            return Err("Pack operation cancelled by user".to_string());
        }
        let Ok(meta) = fs::symlink_metadata(root.source_path) else {
            continue;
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
            let bytes = fs::read(root.source_path).map_err(|e| {
                format!(
                    "Failed to read file '{}': {}",
                    root.source_path.display(),
                    e
                )
            })?;
            let processed = tokenize_config_bytes(&file_name, &bytes, ctx);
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
            let Ok(entry) = item else {
                continue;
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
                let Ok(raw_bytes) = fs::read(entry.path()) else {
                    continue;
                };
                let processed = tokenize_config_bytes(&rel_slash, &raw_bytes, ctx);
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

    if let Some(handle) = app {
        emit_job_progress(
            handle,
            JobProgressEvent {
                job_id: job_id.to_string(),
                job_type: "pack".to_string(),
                stage: "Collecting files and metadata".to_string(),
                current_block: None,
                current_item: None,
                percent: 2.0,
                processed_bytes: 0,
                total_bytes: 0,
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
    let mut app_summaries: Vec<PackageAppSummary> = Vec::new();
    let mut all_heavy_dirs: Vec<HeavyDirInfo> = Vec::new();
    let mut seen_heavy_ids: HashSet<String> = HashSet::new();
    let mut all_env_vars: Vec<EnvVarEntry> = Vec::new();
    let mut seen_env_keys: HashSet<(String, String)> = HashSet::new();
    let mut dep_graph: HashMap<String, Vec<String>> = HashMap::new();
    let mut app_ids: Vec<String> = Vec::new();

    for fp in footprints {
        if cancel_flag.map(|f| f.load(Ordering::SeqCst)).unwrap_or(false) {
            return Err("Pack operation cancelled by user".to_string());
        }
        app_ids.push(fp.app_id.clone());
        dep_graph.insert(fp.app_id.clone(), fp.linked_app_ids.clone());
        app_summaries.push(PackageAppSummary {
            id: fp.app_id.clone(),
            name: fp.app_name.clone(),
            version: fp.version.clone(),
            icon_base64: fp.icon_base64.clone(),
            recipe_id: None,
            linked_app_ids: fp.linked_app_ids.clone(),
        });

        for hd in fp.cache_paths.iter().chain(fp.relocation_items.iter()) {
            if seen_heavy_ids.insert(hd.id.clone()) {
                let mut tokenized_hd = hd.clone();
                tokenized_hd.path = tokenize_string(&hd.path, &ctx);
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
                    };
                    if let Some(payload) =
                        collect_roots_block_entries(&[root], &globs, &ctx, cancel_flag)?
                    {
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

        // Memory subkey blocks
        let selected_subkeys = config.selected_memory_subkeys.get(&fp.app_id);
        for mem in &fp.memory_items {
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
            let tokenized_root = tokenize_string(&mem.path, &ctx);
            let root = RootSource {
                id: "0".to_string(),
                tokenized_root,
                dir_id: None,
                app_id: Some(fp.app_id.clone()),
                source_path: mem_path,
            };
            if let Some(payload) =
                collect_roots_block_entries(&[root], &globs, &ctx, cancel_flag)?
            {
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
                })
                .collect();
            if !roots.is_empty() {
                if let Some(payload) =
                    collect_roots_block_entries(&roots, &globs, &ctx, cancel_flag)?
                {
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
                }
            })
            .collect();
        if !extra_roots.is_empty() {
            if let Some(payload) =
                collect_roots_block_entries(&extra_roots, &globs, &ctx, cancel_flag)?
            {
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

    // Parallel compression + per-block AEAD encryption
    let next_idx = AtomicUsize::new(0);
    let processed_bytes_atomic = AtomicU64::new(0);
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
                let compressed = match format::compress_payload(&raw.payload, compression_level) {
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

                let prepared = PreparedBlock {
                    key: raw.key.clone(),
                    app_id: raw.app_id.clone(),
                    layer: raw.layer.clone(),
                    subkey: raw.subkey.clone(),
                    uncompressed_size: raw.payload.len() as u64,
                    sha256_hex: sha_hex,
                    payload_on_disk,
                    encrypted,
                };

                *results_slots[idx].lock().unwrap() = Some(prepared);

                let done_now = processed_bytes_atomic
                    .fetch_add(raw.payload.len() as u64, Ordering::SeqCst)
                    + (raw.payload.len() as u64);

                if let Some(handle) = app {
                    let pct = if total_uncompressed_bytes > 0 {
                        5.0 + (done_now as f64 / total_uncompressed_bytes as f64) * 85.0
                    } else {
                        50.0
                    };
                    let elapsed = start.elapsed().as_secs_f64().max(0.001);
                    let speed_mbps = (done_now as f64 / (1024.0 * 1024.0)) / elapsed;
                    emit_job_progress(
                        handle,
                        JobProgressEvent {
                            job_id: job_id.to_string(),
                            job_type: "pack".to_string(),
                            stage: format!("Compressing {}", raw.key),
                            current_block: Some(raw.key.clone()),
                            current_item: None,
                            percent: pct.min(92.0),
                            processed_bytes: done_now,
                            total_bytes: total_uncompressed_bytes,
                            speed_mbps,
                            compression_ratio: None,
                            eta_seconds: None,
                            done: false,
                            cancelled: false,
                            error: None,
                        },
                    );
                }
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

    // Write atomically to temp file and rename on success
    let out_path = PathBuf::from(&config.output_path);
    if let Some(parent) = out_path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create output directory: {}", e))?;
        }
    }
    let tmp_path = out_path.with_extension(format!("clonebox.tmp.{}", uuid::Uuid::new_v4()));

    let write_res = (|| -> Result<u64, String> {
        if cancel_flag.map(|f| f.load(Ordering::SeqCst)).unwrap_or(false) {
            return Err("Pack operation cancelled by user".to_string());
        }
        let file = File::create(&tmp_path)
            .map_err(|e| format!("Failed to create temporary archive '{}': {}", tmp_path.display(), e))?;
        let mut writer = BufWriter::with_capacity(256 * 1024, file);
        let index = format::write_archive(&mut writer, encrypted, salt_nonce, &prepared_blocks)?;
        drop(writer);
        let compressed_total: u64 = index.blocks.iter().map(|b| b.compressed_size).sum();
        Ok(compressed_total)
    })();

    let total_compressed_bytes = match write_res {
        Ok(c) => c,
        Err(err) => {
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
    };

    if out_path.exists() {
        let _ = fs::remove_file(&out_path);
    }
    fs::rename(&tmp_path, &out_path).map_err(|e| {
        let _ = fs::remove_file(&tmp_path);
        format!("Failed to finalize package '{}': {}", config.output_path, e)
    })?;

    let sfx_path = if config.export_sfx_exe {
        let exe_out = out_path.with_extension("exe");
        let stub = sfx::find_sfx_stub_exe()?;
        let sfx_job = format!("{}-sfx", job_id);
        let created = sfx::export_sfx_exe_with_stub(
            &stub,
            &out_path.to_string_lossy(),
            &exe_out.to_string_lossy(),
            app,
            cancel_flag,
            &sfx_job,
        )?;
        Some(created)
    } else {
        None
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
                current_item: Some(config.output_path.clone()),
                percent: 100.0,
                processed_bytes: total_uncompressed_bytes,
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

    Ok(PackResult {
        package_path: config.output_path.clone(),
        sfx_path,
        total_uncompressed_bytes,
        total_compressed_bytes,
        compression_ratio,
        block_count: total_blocks,
        duration_ms,
        encrypted,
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
