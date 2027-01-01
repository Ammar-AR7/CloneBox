use crate::archive::format::{
    self, PreparedBlock, StreamingArchiveWriter,
};
use crate::archive::packer::{
    check_target_drive_free_space, compile_globs, estimate_extra_paths_raw_bytes,
    estimate_required_pack_output_bytes, pack_extra_items_into_sink,
    pack_single_footprint_into_sink, resolve_app_layers_from_map, run_parallel_pack_scope,
    StreamingProgressCtx, TempFileGuard, DEFAULT_STREAMING_PART_RAW_LIMIT,
};
use crate::archive::sfx;
use crate::archive::tokens::TokenContext;
use crate::discovery::footprint::apply_footprint_override;
use crate::discovery::inspect_app_footprint_sync;
use crate::discovery::recipes::resolve_dependency_order;
use crate::models::{
    emit_job_progress, AppFootprint, EditPackageConfig, EditPackageResult, EnvVarEntry,
    HeavyDirInfo, JobProgressEvent, PackOutputMode, PackageAppSummary, PackageBlockInfo,
    PackageManifest,
};
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

fn should_remove_existing_block(
    blk: &PackageBlockInfo,
    config: &EditPackageConfig,
    add_footprints_by_id: &HashMap<&str, &AppFootprint>,
    empty_mem_map: &HashMap<String, Vec<String>>,
) -> bool {
    if blk.layer == "manifest" || blk.key == "manifest.json" {
        return true;
    }
    if config.remove_block_keys.iter().any(|k| k == &blk.key) {
        return true;
    }
    if config.remove_app_ids.iter().any(|id| id == &blk.app_id) {
        return true;
    }
    if let Some(fp) = add_footprints_by_id.get(blk.app_id.as_str()) {
        let (add_rt, add_cache, add_reg, add_sc, add_mem_subkeys) = resolve_app_layers_from_map(
            &config.app_layer_selections,
            empty_mem_map,
            true,
            true,
            &fp.app_id,
        );
        match blk.layer.as_str() {
            "runtime" => {
                return add_rt
                    && fp
                        .install_location
                        .as_ref()
                        .is_some_and(|p| Path::new(p).exists());
            }
            "cache" => {
                return add_cache && fp.cache_paths.iter().any(|hd| Path::new(&hd.path).exists());
            }
            "registry" => return add_reg && !fp.registry_keys.is_empty(),
            "shortcuts" => return add_sc && !fp.shortcuts.is_empty(),
            "icon" => return fp.icon_base64.as_deref().is_some_and(|s| !s.is_empty()),
            "memory" => {
                if let Some(ref sk) = blk.subkey {
                    return fp.memory_items.iter().any(|mem| {
                        &mem.subkey == sk
                            && Path::new(&mem.path).exists()
                            && match add_mem_subkeys {
                                Some(list) => list.iter().any(|s| s == sk),
                                None => mem.selected_by_default,
                            }
                    });
                }
            }
            "env" => {
                let has_sel_mem = fp.memory_items.iter().any(|mem| match add_mem_subkeys {
                    Some(list) => list.iter().any(|s| s == &mem.subkey),
                    None => mem.selected_by_default,
                });
                return !fp.env_vars.is_empty() && (add_rt || add_reg || has_sel_mem);
            }
            _ => {}
        }
    }
    false
}

fn emit_edit_progress(
    app: Option<&tauri::AppHandle>,
    job_id: &str,
    stage: impl Into<String>,
    percent: f64,
    processed_bytes: u64,
    total_bytes: u64,
    done: bool,
    cancelled: bool,
    error: Option<String>,
) {
    let Some(handle) = app else {
        return;
    };
    emit_job_progress(
        handle,
        JobProgressEvent {
            job_id: job_id.to_string(),
            job_type: "edit".to_string(),
            stage: stage.into(),
            current_block: None,
            current_item: None,
            percent,
            processed_bytes,
            compressed_bytes: None,
            total_bytes,
            speed_mbps: 0.0,
            compression_ratio: None,
            eta_seconds: None,
            done,
            cancelled,
            error,
            paused: false,
            priority: None,
            allocated_workers: None,
            compute_backend: None,
            compression_policy: None,
            compression_level: None,
            package_name: None,
        },
    );
}

pub fn edit_package_bundle_with_footprints(
    config: &EditPackageConfig,
    add_footprints: &[AppFootprint],
    app: Option<&tauri::AppHandle>,
    cancel_flag: Option<&Arc<AtomicBool>>,
    job_id: &str,
    free_space_override: Option<(&str, u64)>,
) -> Result<EditPackageResult, String> {
    let start = Instant::now();
    let src_path = PathBuf::from(&config.package_path);
    if !src_path.is_file() {
        return Err(format!("Source package does not exist: {}", config.package_path));
    }

    let (mut reader, _src_file_size, src_is_sfx) = sfx::open_package_reader(&src_path)?;
    let (src_header, src_index) = format::read_archive_metadata(&mut reader)?;

    let src_key = if src_header.is_encrypted() {
        let pw = config
            .password
            .as_deref()
            .filter(|p| !p.is_empty())
            .ok_or_else(|| "Encrypted package requires the current password to edit".to_string())?;
        let salt = src_header
            .salt
            .as_ref()
            .ok_or_else(|| "Encrypted archive missing salt".to_string())?;
        Some(format::derive_key(salt, pw))
    } else {
        None
    };

    let (m_idx, m_blk) = src_index
        .blocks
        .iter()
        .enumerate()
        .find(|(_, b)| b.key == "manifest.json" || b.layer == "manifest")
        .ok_or_else(|| "Source package missing manifest.json".to_string())?;
    let manifest_bytes =
        format::read_block_verified(&mut reader, &src_header, m_idx, m_blk, src_key.as_deref())?;
    let src_manifest: PackageManifest = serde_json::from_slice(&manifest_bytes)
        .map_err(|e| format!("Invalid manifest.json in source package: {}", e))?;

    let effective_add_footprints: Vec<AppFootprint> = add_footprints
        .iter()
        .map(|fp| {
            let mut cloned = fp.clone();
            if let Some(ov) = config.footprint_overrides.get(&fp.app_id) {
                apply_footprint_override(&mut cloned, None, Some(ov));
            }
            cloned
        })
        .collect();
    let add_footprints_by_id: HashMap<&str, &AppFootprint> = effective_add_footprints
        .iter()
        .map(|fp| (fp.app_id.as_str(), fp))
        .collect();
    let empty_mem_map: HashMap<String, Vec<String>> = HashMap::new();

    let requested_out = config
        .output_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| src_path.clone());
    let output_mode = config.output_mode.unwrap_or(if src_is_sfx {
        PackOutputMode::ExeOnly
    } else {
        PackOutputMode::CloneboxOnly
    });
    let requested_is_exe = requested_out
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("exe"))
        .unwrap_or(false);
    let primary_out = match output_mode {
        PackOutputMode::ExeOnly => {
            if requested_is_exe {
                requested_out.clone()
            } else {
                requested_out.with_extension("exe")
            }
        }
        PackOutputMode::CloneboxOnly | PackOutputMode::Both | PackOutputMode::InstallerFolder => {
            if requested_is_exe {
                requested_out.with_extension("clonebox")
            } else {
                requested_out.clone()
            }
        }
    };
    let primary_out = if output_mode == PackOutputMode::InstallerFolder {
        let stem = primary_out
            .file_stem()
            .and_then(|s| s.to_str())
            .map(sfx::sanitize_package_file_stem)
            .unwrap_or_else(|| sfx::sanitize_package_file_stem(&src_manifest.package_name));
        let parent = primary_out.parent().unwrap_or_else(|| Path::new("."));
        let dir = if parent
            .file_name()
            .and_then(|n| n.to_str())
            .map(|n| n.eq_ignore_ascii_case(&stem))
            .unwrap_or(false)
        {
            parent.to_path_buf()
        } else {
            parent.join(&stem)
        };
        dir.join(format!("{}.clonebox", stem))
    } else {
        primary_out
    };

    // Determine target encryption & whether raw untouched blocks can be byte-copied verbatim
    let (dst_encrypted, dst_salt_nonce, dst_key, rekey_or_decrypt) = match config.new_password.as_deref()
    {
        None => {
            let sn = match (src_header.salt, src_header.base_nonce) {
                (Some(s), Some(n)) => Some((s, n)),
                _ => None,
            };
            (src_header.is_encrypted(), sn, src_key.clone(), false)
        }
        Some("") => (false, None, None, src_header.is_encrypted()),
        Some(new_pw) => {
            let (salt, base_nonce) = format::generate_salt_and_nonce()?;
            let key = format::derive_key(&salt, new_pw);
            (true, Some((salt, base_nonce)), Some(key), true)
        }
    };
    let compression_level = config.compression_level.unwrap_or(6).clamp(1, 19);

    let mut kept_indices: Vec<usize> = Vec::new();
    let mut blocks_removed: usize = 0;
    let mut kept_compressed_bytes: u64 = 0;
    let mut kept_icons: HashMap<String, String> = HashMap::new();
    let mut kept_keys: HashSet<String> = HashSet::new();

    for (idx, blk) in src_index.blocks.iter().enumerate() {
        if blk.layer == "manifest" || blk.key == "manifest.json" {
            continue;
        }
        if should_remove_existing_block(blk, config, &add_footprints_by_id, &empty_mem_map) {
            blocks_removed += 1;
            continue;
        }
        if blk.layer == "icon" {
            if let Ok(bytes) =
                format::read_block_verified(&mut reader, &src_header, idx, blk, src_key.as_deref())
            {
                if let Ok(uri) = String::from_utf8(bytes) {
                    kept_icons.insert(blk.app_id.clone(), uri);
                }
            }
        }
        kept_keys.insert(blk.key.clone());
        kept_compressed_bytes = kept_compressed_bytes.saturating_add(blk.compressed_size);
        kept_indices.push(idx);
    }
    let estimated_new_raw_bytes: u64 = effective_add_footprints
        .iter()
        .map(|fp| {
            let (app_include_runtime, app_include_cache, _, _, selected_subkeys) =
                resolve_app_layers_from_map(
                    &config.app_layer_selections,
                    &empty_mem_map,
                    true,
                    true,
                    &fp.app_id,
                );
            let mut sum = 0u64;
            if app_include_runtime {
                sum = sum.saturating_add(fp.runtime_size_bytes);
            }
            for mem in &fp.memory_items {
                let is_sel = match selected_subkeys {
                    Some(list) => list.iter().any(|s| s == &mem.subkey),
                    None => mem.selected_by_default,
                };
                if is_sel {
                    sum = sum.saturating_add(mem.size_bytes);
                }
            }
            if app_include_cache {
                for hd in &fp.cache_paths {
                    sum = sum.saturating_add(hd.size_bytes);
                }
            }
            sum
        })
        .sum::<u64>()
        .saturating_add(estimate_extra_paths_raw_bytes(&config.extra_paths));

    let stub_bytes_hint = if output_mode == PackOutputMode::CloneboxOnly {
        0
    } else {
        sfx::find_sfx_stub_exe()
            .ok()
            .and_then(|p| fs::metadata(p).ok())
            .map(|m| m.len())
            .unwrap_or(8 * 1024 * 1024)
    };
    let mut required_disk_bytes = kept_compressed_bytes.saturating_add(
        estimate_required_pack_output_bytes(
            output_mode,
            compression_level,
            estimated_new_raw_bytes,
            stub_bytes_hint,
        ),
    );
    if output_mode == PackOutputMode::Both {
        required_disk_bytes = required_disk_bytes.saturating_add(kept_compressed_bytes);
    }

    if let Err(err) =
        check_target_drive_free_space(&primary_out, required_disk_bytes, free_space_override)
    {
        emit_edit_progress(
            app,
            job_id,
            "Insufficient disk space",
            0.0,
            0,
            required_disk_bytes,
            true,
            false,
            Some(err.clone()),
        );
        return Err(err);
    }

    if let Some(parent) = primary_out.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create output directory: {}", e))?;
        }
    }

    emit_edit_progress(
        app,
        job_id,
        "Copying untouched blocks & applying edits",
        5.0,
        0,
        kept_compressed_bytes.saturating_add(estimated_new_raw_bytes),
        false,
        false,
        None,
    );

    let tmp_path = match output_mode {
        PackOutputMode::ExeOnly => {
            primary_out.with_extension(format!("exe.tmp.{}", uuid::Uuid::new_v4()))
        }
        PackOutputMode::CloneboxOnly | PackOutputMode::Both | PackOutputMode::InstallerFolder => {
            primary_out.with_extension(format!("clonebox.tmp.{}", uuid::Uuid::new_v4()))
        }
    };

    // Determine best SFX icon upfront from remaining apps + added footprints
    let kept_app_ids_preview: HashSet<&str> = kept_indices
        .iter()
        .map(|&i| src_index.blocks[i].app_id.as_str())
        .collect();
    let kept_blocks_preview: Vec<PackageBlockInfo> = kept_indices
        .iter()
        .map(|&i| src_index.blocks[i].clone())
        .collect();
    let mut preview_apps: Vec<PackageAppSummary> = src_manifest
        .apps
        .iter()
        .filter(|a| kept_app_ids_preview.contains(a.id.as_str()))
        .cloned()
        .collect();
    for fp in &effective_add_footprints {
        if preview_apps.iter().all(|a| a.id != fp.app_id) {
            preview_apps.push(PackageAppSummary {
                id: fp.app_id.clone(),
                name: fp.app_name.clone(),
                version: fp.version.clone(),
                icon_base64: fp.icon_base64.clone(),
                recipe_id: None,
                linked_app_ids: fp.linked_app_ids.clone(),
                original_install_location: fp.install_location.clone(),
                memory_paths: fp.memory_items.clone(),
                is_store_app: fp.app_id.starts_with("msstore::"),
                package_family_name: fp.app_id.strip_prefix("msstore::").map(|s| s.to_string()),
                winget_hint: None,
                store_product_id: None,
            });
        }
    }
    let preview_manifest = PackageManifest {
        apps: preview_apps,
        ..src_manifest.clone()
    };
    let sfx_icon_uri =
        sfx::select_sfx_icon_from_manifest(&preview_manifest, &kept_blocks_preview, &kept_icons)
            .or_else(|| sfx::select_sfx_icon_from_footprints(&effective_add_footprints));

    let prepared_stub_opt = if output_mode == PackOutputMode::ExeOnly {
        let stub = sfx::find_sfx_stub_exe()?;
        Some(sfx::TempPatchedStub::prepare_in_dir(
            &stub,
            sfx_icon_uri.as_deref(),
            primary_out.parent(),
        )?)
    } else {
        None
    };

    let mut tmp_guard = TempFileGuard::new(tmp_path.clone());
    let src_next_nonce_id = src_index.next_nonce_id.unwrap_or_else(|| {
        src_index
            .blocks
            .iter()
            .enumerate()
            .map(|(i, b)| b.nonce_id.unwrap_or(i as u64))
            .max()
            .map(|m| m + 1)
            .unwrap_or(0)
    });

    let globs = compile_globs(&config.exclusion_globs);
    let ctx = TokenContext::from_current_env(&effective_add_footprints, &HashMap::new(), &HashMap::new());
    let progress = StreamingProgressCtx::new(app, job_id, start, estimated_new_raw_bytes);
    let skipped_locked: Mutex<Vec<String>> = Mutex::new(Vec::new());

    let write_res = (|| -> Result<(usize, usize, usize, u64, u64), String> {
        let out_file = File::create(&tmp_path).map_err(|e| {
            format!(
                "Failed to create temporary edited archive '{}': {}",
                tmp_path.display(),
                e
            )
        })?;
        let mut buf_writer = BufWriter::with_capacity(1024 * 1024, out_file);
        let base_offset = if let Some(ref prepared_stub) = prepared_stub_opt {
            sfx::copy_stub_to_writer(prepared_stub.path(), &mut buf_writer, cancel_flag)?
        } else {
            0
        };

        let mut archive_writer =
            StreamingArchiveWriter::begin(buf_writer, base_offset, dst_encrypted, dst_salt_nonce)?;

        let mut blocks_copied_raw: usize = 0;
        let mut blocks_recompressed: usize = 0;
        let mut kept_uncomp: u64 = 0;
        let mut kept_comp: u64 = 0;
        let mut next_nonce_cursor: u64 = if rekey_or_decrypt { 0 } else { src_next_nonce_id };

        if !rekey_or_decrypt {
            archive_writer.set_initial_next_nonce_id(src_next_nonce_id);
        }

        // Copy or re-key untouched blocks one by one
        for &src_idx in &kept_indices {
            if cancel_flag.map(|f| f.load(Ordering::SeqCst)).unwrap_or(false) {
                return Err("Edit operation cancelled by user".to_string());
            }
            let blk = &src_index.blocks[src_idx];
            let prepared = if !rekey_or_decrypt {
                let raw_bytes = format::read_block_raw(&mut reader, blk)?;
                let nid = if blk.encrypted {
                    Some(blk.nonce_id.unwrap_or(src_idx as u64))
                } else {
                    None
                };
                blocks_copied_raw += 1;
                kept_uncomp = kept_uncomp.saturating_add(blk.uncompressed_size);
                kept_comp = kept_comp.saturating_add(raw_bytes.len() as u64);
                PreparedBlock {
                    key: blk.key.clone(),
                    app_id: blk.app_id.clone(),
                    layer: blk.layer.clone(),
                    subkey: blk.subkey.clone(),
                    uncompressed_size: blk.uncompressed_size,
                    sha256_hex: blk.blake3.clone(),
                    payload_on_disk: raw_bytes,
                    encrypted: blk.encrypted,
                    nonce_id: nid,
                }
            } else {
                let plain = format::read_block_verified(
                    &mut reader,
                    &src_header,
                    src_idx,
                    blk,
                    src_key.as_deref(),
                )?;
                let sha_hex = format::sha256_hex(&plain);
                let compressed = format::compress_payload(&plain, compression_level)?;
                let (payload_on_disk, nid) = if let (Some(k), Some((_, bn))) =
                    (dst_key.as_deref(), dst_salt_nonce.as_ref())
                {
                    let assigned = next_nonce_cursor;
                    next_nonce_cursor += 1;
                    let ct = format::encrypt_block(k, bn, assigned, &blk.key, &compressed)?;
                    (ct, Some(assigned))
                } else {
                    (compressed, None)
                };
                blocks_recompressed += 1;
                kept_uncomp = kept_uncomp.saturating_add(blk.uncompressed_size);
                kept_comp = kept_comp.saturating_add(payload_on_disk.len() as u64);
                PreparedBlock {
                    key: blk.key.clone(),
                    app_id: blk.app_id.clone(),
                    layer: blk.layer.clone(),
                    subkey: blk.subkey.clone(),
                    uncompressed_size: blk.uncompressed_size,
                    sha256_hex: sha_hex,
                    payload_on_disk,
                    encrypted: dst_encrypted,
                    nonce_id: nid,
                }
            };
            archive_writer.write_prepared_block(&prepared)?;
        }

        // Release read handle on source archive before writing new blocks & atomic rename
        drop(reader);

        let dst_nonce_ref = dst_salt_nonce.as_ref().map(|(_, n)| n);
        let (mut writer, _final_idx, added_uncomp, added_comp, added_total_blocks) =
            run_parallel_pack_scope(
                archive_writer,
                compression_level,
                true,
                dst_encrypted,
                next_nonce_cursor,
                dst_key.as_deref(),
                dst_nonce_ref,
                cancel_flag,
                &progress,
                |sink| -> Result<(), String> {
                    let mut app_summaries: Vec<PackageAppSummary> = Vec::new();
                    let mut all_heavy_dirs: Vec<HeavyDirInfo> = Vec::new();
                    let mut seen_heavy_ids: HashSet<String> = HashSet::new();
                    let mut all_env_vars: Vec<EnvVarEntry> = Vec::new();
                    let mut seen_env_keys: HashSet<(String, String)> = HashSet::new();
                    let mut dep_graph: HashMap<String, Vec<String>> = HashMap::new();
                    let mut app_ids: Vec<String> = Vec::new();

                    // Carry over surviving metadata from kept blocks
                    let mut surviving_apps: HashSet<String> = HashSet::new();
                    let mut surviving_runtime: HashSet<String> = HashSet::new();
                    let mut surviving_cache: HashSet<String> = HashSet::new();
                    let mut surviving_mem: HashMap<String, HashSet<String>> = HashMap::new();
                    let mut surviving_any_env = false;

                    for &src_idx in &kept_indices {
                        let b = &src_index.blocks[src_idx];
                        if b.layer != "icon" && b.layer != "manifest" {
                            surviving_apps.insert(b.app_id.clone());
                        }
                        if b.layer == "runtime" {
                            surviving_runtime.insert(b.app_id.clone());
                        } else if b.layer == "cache" {
                            surviving_cache.insert(b.app_id.clone());
                        } else if b.layer == "memory" {
                            if let Some(ref sk) = b.subkey {
                                surviving_mem
                                    .entry(b.app_id.clone())
                                    .or_default()
                                    .insert(sk.clone());
                            }
                        } else if b.layer == "env" {
                            surviving_any_env = true;
                        }
                    }

                    for app_sum in &src_manifest.apps {
                        if !surviving_apps.contains(&app_sum.id) {
                            continue;
                        }
                        let mut kept_app = app_sum.clone();
                        if !surviving_runtime.contains(&app_sum.id) {
                            kept_app.original_install_location = None;
                        }
                        if let Some(kept_sk) = surviving_mem.get(&app_sum.id) {
                            kept_app
                                .memory_paths
                                .retain(|m| kept_sk.contains(&m.subkey));
                        } else {
                            kept_app.memory_paths.clear();
                        }
                        app_ids.push(kept_app.id.clone());
                        dep_graph.insert(kept_app.id.clone(), kept_app.linked_app_ids.clone());
                        app_summaries.push(kept_app);
                    }

                    for hd in &src_manifest.heavy_dirs {
                        let owned_by_removed_or_deselected = src_manifest.apps.iter().any(|a| {
                            let is_install = hd.id == format!("{}_install", a.id);
                            let is_cache = !is_install && hd.id.starts_with(&format!("{}_", a.id));
                            (is_install && !surviving_runtime.contains(&a.id))
                                || (is_cache && !surviving_cache.contains(&a.id))
                        });
                        if !owned_by_removed_or_deselected && seen_heavy_ids.insert(hd.id.clone()) {
                            all_heavy_dirs.push(hd.clone());
                        }
                    }

                    if surviving_any_env {
                        for env in &src_manifest.env_vars {
                            if seen_env_keys.insert((
                                env.scope.to_ascii_lowercase(),
                                env.name.to_ascii_uppercase(),
                            )) {
                                all_env_vars.push(env.clone());
                            }
                        }
                    }

                    let standard_ctx =
                        TokenContext::from_current_env(&[], &HashMap::new(), &HashMap::new());
                    let mut added_summaries: Vec<PackageAppSummary> = Vec::new();
                    for fp in &effective_add_footprints {
                        if cancel_flag.map(|f| f.load(Ordering::SeqCst)).unwrap_or(false) {
                            return Err("Edit operation cancelled by user".to_string());
                        }
                        let (
                            app_include_runtime,
                            app_include_cache,
                            app_include_registry,
                            app_include_shortcuts,
                            selected_subkeys,
                        ) = resolve_app_layers_from_map(
                            &config.app_layer_selections,
                            &empty_mem_map,
                            true,
                            true,
                            &fp.app_id,
                        );
                        pack_single_footprint_into_sink(
                            fp,
                            app_include_runtime,
                            app_include_cache,
                            app_include_registry,
                            app_include_shortcuts,
                            selected_subkeys,
                            &globs,
                            &ctx,
                            &standard_ctx,
                            cancel_flag,
                            &skipped_locked,
                            &progress,
                            DEFAULT_STREAMING_PART_RAW_LIMIT,
                            sink,
                            &mut added_summaries,
                            &mut all_heavy_dirs,
                            &mut seen_heavy_ids,
                            &mut all_env_vars,
                            &mut seen_env_keys,
                        )?;
                    }

                    for added in added_summaries {
                        if let Some(existing) = app_summaries.iter_mut().find(|a| a.id == added.id) {
                            if existing.original_install_location.is_none() {
                                existing.original_install_location =
                                    added.original_install_location;
                            }
                            if existing.version.is_none() {
                                existing.version = added.version;
                            }
                            if existing.icon_base64.is_none() {
                                existing.icon_base64 = added.icon_base64;
                            }
                            for mem in added.memory_paths {
                                if let Some(slot) = existing
                                    .memory_paths
                                    .iter_mut()
                                    .find(|m| m.subkey == mem.subkey)
                                {
                                    *slot = mem;
                                } else {
                                    existing.memory_paths.push(mem);
                                }
                            }
                            for linked in added.linked_app_ids {
                                if !existing.linked_app_ids.contains(&linked) {
                                    existing.linked_app_ids.push(linked);
                                }
                            }
                            dep_graph.insert(
                                existing.id.clone(),
                                existing.linked_app_ids.clone(),
                            );
                        } else {
                            app_ids.push(added.id.clone());
                            dep_graph.insert(added.id.clone(), added.linked_app_ids.clone());
                            app_summaries.push(added);
                        }
                    }

                    // Avoid block key collision if extra items are appended alongside existing extra.* blocks
                    if !config.extra_paths.is_empty()
                        || !config.extra_registry_keys.is_empty()
                        || !config.extra_env_vars.is_empty()
                    {
                        let collision = kept_keys.contains("extra.memory.extra_paths")
                            || kept_keys.contains("extra.memory.extra_paths.part_0001")
                            || kept_keys.contains("extra.registry")
                            || kept_keys.contains("extra.env");
                        let tag = if collision {
                            Some(format!("edit_{}", &uuid::Uuid::new_v4().simple().to_string()[..8]))
                        } else {
                            None
                        };
                        pack_extra_items_into_sink(
                            &config.extra_paths,
                            &config.extra_registry_keys,
                            &config.extra_env_vars,
                            tag.as_deref(),
                            &globs,
                            &ctx,
                            cancel_flag,
                            &skipped_locked,
                            &progress,
                            DEFAULT_STREAMING_PART_RAW_LIMIT,
                            sink,
                            &mut all_env_vars,
                            &mut seen_env_keys,
                        )?;
                    }

                    let dependency_order = resolve_dependency_order(&app_ids, &dep_graph);
                    let manifest = PackageManifest {
                        format_version: format::FORMAT_VERSION,
                        package_name: src_manifest.package_name.clone(),
                        created_at: chrono::Utc::now().to_rfc3339(),
                        machine_name: src_manifest.machine_name.clone(),
                        os_arch: std::env::consts::ARCH.to_string(),
                        app_ids,
                        apps: app_summaries,
                        heavy_dirs: all_heavy_dirs,
                        env_vars: all_env_vars,
                        dependency_order,
                        runtime_snapshot: src_manifest.runtime_snapshot.clone(),
                        vsconfig_json: src_manifest.vsconfig_json.clone(),
                        os_contracts: src_manifest.os_contracts.clone(),
                        browser_profiles: src_manifest.browser_profiles.clone(),
                        source_machine_fingerprint: src_manifest.source_machine_fingerprint.clone(),
                    };
                    let manifest_bytes = serde_json::to_vec(&manifest)
                        .map_err(|e| format!("Failed to serialize manifest.json: {}", e))?;
                    sink.write_block(
                        "manifest.json".to_string(),
                        "manifest".to_string(),
                        "manifest".to_string(),
                        None,
                        manifest_bytes,
                        true,
                    )?;
                    Ok(())
                },
            )?;

        if prepared_stub_opt.is_some() {
            sfx::write_sfx_trailer(&mut writer, base_offset)?;
        }
        writer
            .flush()
            .map_err(|e| format!("Failed to flush edited archive: {}", e))?;

        // `added_total_blocks` includes the rebuilt `manifest.json` block
        let blocks_added = added_total_blocks.saturating_sub(1);
        let total_uncomp = kept_uncomp.saturating_add(added_uncomp);
        let total_comp = kept_comp.saturating_add(added_comp);
        Ok((
            blocks_copied_raw,
            blocks_recompressed,
            blocks_added,
            total_uncomp,
            total_comp,
        ))
    })();

    drop(prepared_stub_opt);

    let (blocks_copied_raw, blocks_recompressed, blocks_added, total_uncompressed_bytes, total_compressed_bytes) =
        match write_res {
            Ok(vals) => vals,
            Err(err) => {
                drop(tmp_guard);
                let cancelled = cancel_flag.map(|f| f.load(Ordering::SeqCst)).unwrap_or(false);
                emit_edit_progress(
                    app,
                    job_id,
                    if cancelled { "Cancelled" } else { "Package edit failed" },
                    0.0,
                    0,
                    0,
                    true,
                    cancelled,
                    Some(err.clone()),
                );
                return Err(err);
            }
        };

    if primary_out.exists() {
        fs::remove_file(&primary_out).map_err(|e| {
            format!(
                "Failed to replace destination archive '{}': {}",
                primary_out.display(),
                e
            )
        })?;
    }
    fs::rename(&tmp_path, &primary_out).map_err(|e| {
        format!(
            "Failed to finalize edited package '{}': {}",
            primary_out.display(),
            e
        )
    })?;
    tmp_guard.disarm();

    let (package_path, sfx_path, output_file_bytes) = match output_mode {
        PackOutputMode::ExeOnly => {
            sfx::notify_explorer_path_updated(&primary_out);
            let exe_len = fs::metadata(&primary_out)
                .map(|m| m.len())
                .unwrap_or(total_compressed_bytes);
            let exe_str = primary_out.to_string_lossy().to_string();
            (exe_str.clone(), Some(exe_str), exe_len)
        }
        PackOutputMode::CloneboxOnly => {
            let cbx_len = fs::metadata(&primary_out)
                .map(|m| m.len())
                .unwrap_or(total_compressed_bytes);
            (primary_out.to_string_lossy().to_string(), None, cbx_len)
        }
        PackOutputMode::Both => {
            let cbx_len = fs::metadata(&primary_out)
                .map(|m| m.len())
                .unwrap_or(total_compressed_bytes);
            let cbx_str = primary_out.to_string_lossy().to_string();
            let exe_out = primary_out.with_extension("exe");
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
            (cbx_str, Some(created), cbx_len)
        }
        PackOutputMode::InstallerFolder => {
            let cbx_len = fs::metadata(&primary_out)
                .map(|m| m.len())
                .unwrap_or(total_compressed_bytes);
            let cbx_str = primary_out.to_string_lossy().to_string();
            let folder_dir = primary_out.parent().unwrap_or_else(|| Path::new("."));
            let stem = primary_out
                .file_stem()
                .and_then(|s| s.to_str())
                .map(sfx::sanitize_package_file_stem)
                .unwrap_or_else(|| sfx::sanitize_package_file_stem(&src_manifest.package_name));
            let setup_exe = folder_dir.join(format!("{}-Setup.exe", stem));
            let stub = sfx::find_sfx_stub_exe()?;
            let _ = sfx::write_lightweight_setup_stub(
                &stub,
                &setup_exe,
                sfx_icon_uri.as_deref(),
                cancel_flag,
            )?;
            let ico_path = folder_dir.join("package.ico");
            let ico_opt = match sfx_icon_uri.as_deref() {
                Some(uri) if sfx::write_ico_file_from_data_uri(uri, &ico_path).is_ok() => {
                    Some(ico_path)
                }
                _ => None,
            };
            let _ = sfx::apply_folder_icon_and_desktop_ini(
                folder_dir,
                ico_opt.as_deref(),
                Some(&src_manifest.package_name),
            );
            (
                cbx_str,
                Some(setup_exe.to_string_lossy().to_string()),
                cbx_len,
            )
        }
    };

    emit_edit_progress(
        app,
        job_id,
        "Package updated",
        100.0,
        total_uncompressed_bytes,
        total_uncompressed_bytes,
        true,
        false,
        None,
    );

    Ok(EditPackageResult {
        package_path,
        sfx_path,
        blocks_copied_raw,
        blocks_recompressed,
        blocks_added,
        blocks_removed,
        total_uncompressed_bytes,
        total_compressed_bytes,
        output_file_bytes,
        duration_ms: start.elapsed().as_millis() as u64,
        encrypted: dst_encrypted,
    })
}

pub fn edit_package_bundle_with_job(
    config: &EditPackageConfig,
    app: Option<&tauri::AppHandle>,
    cancel_flag: Option<&Arc<AtomicBool>>,
    job_id: &str,
) -> Result<EditPackageResult, String> {
    let expanded_ids = if config.add_app_ids.is_empty() {
        Vec::new()
    } else {
        crate::archive::expand_linked_app_ids(&config.add_app_ids, config.include_linked_components)
    };
    let footprints = if expanded_ids.is_empty() {
        Vec::new()
    } else {
        inspect_app_footprint_sync(&expanded_ids)
    };
    edit_package_bundle_with_footprints(config, &footprints, app, cancel_flag, job_id, None)
}

pub fn edit_package_bundle_sync(config: &EditPackageConfig) -> Result<EditPackageResult, String> {
    let job_id = format!("edit-{}", uuid::Uuid::new_v4());
    edit_package_bundle_with_job(config, None, None, &job_id)
}
