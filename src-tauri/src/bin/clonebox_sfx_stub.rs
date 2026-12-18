#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use clonebox_lib::archive::format::{
    self, BlockRootMeta, ENTRY_TYPE_DIR, ENTRY_TYPE_FILE, ENTRY_TYPE_FILE_CHUNK, ENTRY_TYPE_META,
    ENTRY_TYPE_SYMLINK, ROOTS_META_PATH,
};
use clonebox_lib::archive::restorer::detect_existing_apps_for_manifest;
use clonebox_lib::archive::sfx::{self, ReadSeek};
use clonebox_lib::archive::tokens::{detokenize_config_bytes, detokenize_string, TokenContext};
use clonebox_lib::models::{ExistingAppStatus, JobRegistry, PackageManifest};
use clonebox_lib::{archive, desktop, process_guard};
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{self, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};

struct CliArgs {
    target: Option<PathBuf>,
    password: Option<String>,
    verify_only: bool,
    help: bool,
    #[allow(dead_code)]
    force_standalone: bool,
    has_cli_action: bool,
}

fn parse_args() -> Result<CliArgs, String> {
    let mut target = None;
    let mut password = None;
    let mut verify_only = false;
    let mut help = false;
    let mut force_standalone = false;

    let current_exe_canon = std::env::current_exe()
        .ok()
        .map(|p| p.to_string_lossy().to_ascii_lowercase());

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--help" || arg == "-h" {
            help = true;
        } else if arg == "--verify-only" {
            verify_only = true;
        } else if arg == "--force-standalone" {
            force_standalone = true;
        } else if let Some(val) = arg.strip_prefix("--target=") {
            target = Some(PathBuf::from(val));
        } else if arg == "--target" {
            let val = args
                .next()
                .ok_or_else(|| "--target requires a directory path".to_string())?;
            target = Some(PathBuf::from(val));
        } else if let Some(val) = arg.strip_prefix("--password=") {
            password = Some(val.to_string());
        } else if arg == "--password" {
            let val = args
                .next()
                .ok_or_else(|| "--password requires a value".to_string())?;
            password = Some(val);
        } else if arg.starts_with("--uac-resume=") {
            // Consumed via desktop::load_and_consume_uac_resume_from_args()
        } else if arg == "--uac-resume" {
            let _ = args.next();
        } else if !arg.starts_with('-')
            && current_exe_canon
                .as_deref()
                .map(|exe| exe == arg.trim().trim_matches('"').to_ascii_lowercase())
                .unwrap_or(false)
        {
            // Ignore self-executable path when relaunched via UAC elevation
        } else {
            return Err(format!("Unknown argument: {}", arg));
        }
    }

    let has_cli_action = help || verify_only || target.is_some() || password.is_some();

    Ok(CliArgs {
        target,
        password,
        verify_only,
        help,
        force_standalone,
        has_cli_action,
    })
}

fn sanitize_rel_path(rel: &str) -> Result<PathBuf, String> {
    let mut out = PathBuf::new();
    for comp in Path::new(&rel.replace('\\', "/")).components() {
        match comp {
            Component::Normal(p) => out.push(p),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(format!("Unsafe relative path rejected: {}", rel));
            }
        }
    }
    Ok(out)
}

#[derive(Clone)]
struct ExtractOptions {
    target: Option<PathBuf>,
    password: Option<String>,
    verify_only: bool,
    include_runtime: bool,
    include_memory: bool,
    include_cache: bool,
    skip_existing_apps: bool,
}

struct ExtractSummary {
    package_name: String,
    app_count: usize,
    block_count: usize,
    extracted_files: u64,
    skipped_app_names: Vec<String>,
}

struct StubPayloadSource {
    path: PathBuf,
    is_embedded_sfx: bool,
}

fn resolve_stub_payload_source(exe_path: &Path) -> Result<StubPayloadSource, String> {
    if sfx::is_sfx_executable(exe_path) {
        return Ok(StubPayloadSource {
            path: exe_path.to_path_buf(),
            is_embedded_sfx: true,
        });
    }
    if let Some(companion) = sfx::find_companion_clonebox(exe_path) {
        return Ok(StubPayloadSource {
            path: companion,
            is_embedded_sfx: false,
        });
    }
    Err(
        "This executable does not contain an embedded CloneBox package payload or a companion .clonebox file in the same folder."
            .to_string(),
    )
}

fn has_uac_resume_arg() -> bool {
    std::env::args()
        .skip(1)
        .any(|a| a == "--uac-resume" || a.starts_with("--uac-resume="))
}

fn parse_exe_from_shell_command(raw: &str) -> Option<PathBuf> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let cand = if let Some(rest) = trimmed.strip_prefix('"') {
        rest.split('"').next().unwrap_or("")
    } else {
        trimmed.split_whitespace().next().unwrap_or("")
    };
    let p = PathBuf::from(cand);
    if p.is_file() {
        Some(p)
    } else {
        None
    }
}

fn find_installed_clonebox_exe(self_exe: &Path) -> Option<PathBuf> {
    let self_canon = fs::canonicalize(self_exe).ok();
    let is_distinct_exe = |cand: &Path| -> bool {
        if !cand.is_file() {
            return false;
        }
        match (&self_canon, fs::canonicalize(cand).ok()) {
            (Some(a), Some(b)) => a != &b,
            _ => true,
        }
    };

    if let Some(dir) = self_exe.parent() {
        let local = dir.join("clonebox.exe");
        if is_distinct_exe(&local) {
            return Some(local);
        }
    }

    #[cfg(target_os = "windows")]
    {
        use winreg::enums::{HKEY_CLASSES_ROOT, HKEY_CURRENT_USER};
        use winreg::RegKey;

        for (hive, subkey) in [
            (
                HKEY_CURRENT_USER,
                r"Software\Classes\CloneBox.Package\shell\open\command",
            ),
            (
                HKEY_CLASSES_ROOT,
                r"CloneBox.Package\shell\open\command",
            ),
        ] {
            if let Ok(key) = RegKey::predef(hive).open_subkey(subkey) {
                if let Ok(cmd) = key.get_value::<String, _>("") {
                    if let Some(p) = parse_exe_from_shell_command(&cmd) {
                        if is_distinct_exe(&p) {
                            return Some(p);
                        }
                    }
                }
            }
        }
    }

    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(local_app) = std::env::var("LOCALAPPDATA") {
        candidates.push(
            PathBuf::from(&local_app)
                .join("Programs")
                .join("CloneBox")
                .join("clonebox.exe"),
        );
        candidates.push(PathBuf::from(local_app).join("CloneBox").join("clonebox.exe"));
    }
    if let Ok(pf) = std::env::var("ProgramFiles") {
        candidates.push(PathBuf::from(pf).join("CloneBox").join("clonebox.exe"));
    }
    if let Ok(pf86) = std::env::var("ProgramFiles(x86)") {
        candidates.push(PathBuf::from(pf86).join("CloneBox").join("clonebox.exe"));
    }

    candidates.into_iter().find(|p| is_distinct_exe(p))
}

fn open_self_payload(pkg_path: &Path) -> Result<Box<dyn ReadSeek>, String> {
    let (reader, _, _) = sfx::open_package_reader(pkg_path)?;
    Ok(reader)
}

struct SfxPreview {
    package_name: String,
    encrypted: bool,
    block_count: usize,
    manifest: Option<PackageManifest>,
    existing_apps: Vec<ExistingAppStatus>,
}

fn load_sfx_preview(exe_path: &Path) -> Result<SfxPreview, String> {
    let mut reader = open_self_payload(exe_path)?;
    let (header, index) = format::read_archive_metadata(&mut reader)?;
    let encrypted = header.is_encrypted();
    let block_count = index.blocks.len();

    let mut package_name = exe_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("CloneBox Package")
        .to_string();
    let mut manifest = None;
    let mut existing_apps = Vec::new();

    if !encrypted {
        if let Some((idx, blk)) = index
            .blocks
            .iter()
            .enumerate()
            .find(|(_, b)| b.key == "manifest.json" || b.layer == "manifest")
        {
            if let Ok(bytes) = format::read_block_verified(&mut reader, &header, idx, blk, None) {
                if let Ok(m) = serde_json::from_slice::<PackageManifest>(&bytes) {
                    package_name = m.package_name.clone();
                    existing_apps = detect_existing_apps_for_manifest(&m);
                    manifest = Some(m);
                }
            }
        }
    }

    Ok(SfxPreview {
        package_name,
        encrypted,
        block_count,
        manifest,
        existing_apps,
    })
}

fn extract_sfx_archive<F>(
    exe_path: &Path,
    opts: &ExtractOptions,
    prompt_stdin_if_missing_pw: bool,
    mut on_progress: F,
) -> Result<ExtractSummary, String>
where
    F: FnMut(u32, &str),
{
    let mut reader = open_self_payload(exe_path)?;
    let (header, index) = format::read_archive_metadata(&mut reader)?;

    let key = if header.is_encrypted() {
        let pw = match opts.password.as_deref().filter(|p| !p.is_empty()) {
            Some(p) => p.to_string(),
            None if prompt_stdin_if_missing_pw => {
                print!("Enter archive password: ");
                let _ = io::stdout().flush();
                let mut line = String::new();
                io::stdin()
                    .read_line(&mut line)
                    .map_err(|e| format!("Failed to read password from stdin: {}", e))?;
                let trimmed = line.trim_end_matches(&['\r', '\n'][..]).to_string();
                if trimmed.is_empty() {
                    return Err("Password is required for encrypted SFX archive".to_string());
                }
                trimmed
            }
            None => {
                return Err("Password is required for this encrypted SFX package.".to_string());
            }
        };
        let salt = header
            .salt
            .as_ref()
            .ok_or_else(|| "Encrypted SFX payload missing salt".to_string())?;
        Some(format::derive_key(salt, &pw))
    } else {
        None
    };

    let mut package_name = exe_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("CloneBox Package")
        .to_string();
    let mut app_count = 0usize;
    let mut skip_app_ids: HashSet<String> = HashSet::new();
    let mut skipped_app_names: Vec<String> = Vec::new();

    if let Some((idx, blk)) = index
        .blocks
        .iter()
        .enumerate()
        .find(|(_, b)| b.key == "manifest.json" || b.layer == "manifest")
    {
        let manifest_bytes =
            format::read_block_verified(&mut reader, &header, idx, blk, key.as_deref())?;
        let manifest: PackageManifest = serde_json::from_slice(&manifest_bytes)
            .map_err(|e| format!("Failed to parse manifest.json: {}", e))?;
        package_name = manifest.package_name.clone();
        app_count = manifest.apps.len();

        if opts.skip_existing_apps && !opts.verify_only {
            for st in detect_existing_apps_for_manifest(&manifest) {
                if st.already_installed || st.is_running {
                    skip_app_ids.insert(st.app_id);
                    skipped_app_names.push(st.app_name);
                }
            }
        }
    }

    let ctx = TokenContext::from_current_env(&[], &HashMap::new(), &HashMap::new());
    let mut extracted_files = 0u64;
    let total_blocks = index.blocks.len().max(1);
    let mut active_chunk_files: HashMap<PathBuf, (File, u64)> = HashMap::new();
    let mut deferred_symlinks: Vec<(PathBuf, PathBuf, String, bool)> = Vec::new();

    for (idx, blk) in index.blocks.iter().enumerate() {
        let pct = ((idx as f64 / total_blocks as f64) * 95.0).round() as u32;
        on_progress(pct, &format!("Processing {} ({}/{})...", blk.key, idx + 1, index.blocks.len()));

        if !opts.verify_only {
            if skip_app_ids.contains(&blk.app_id) {
                continue;
            }
            match blk.layer.as_str() {
                "runtime" if !opts.include_runtime => continue,
                "memory" if !opts.include_memory => continue,
                "cache" if !opts.include_cache => continue,
                "runtime" | "memory" | "cache" => {}
                _ => continue,
            }
        }

        let plain = format::read_block_verified(&mut reader, &header, idx, blk, key.as_deref())?;
        if opts.verify_only {
            continue;
        }

        let entries = format::decode_entries(&plain)?;
        let roots_meta: Vec<BlockRootMeta> = entries
            .iter()
            .find(|e| e.entry_type == ENTRY_TYPE_META && e.rel_path == ROOTS_META_PATH)
            .map(|e| serde_json::from_slice(&e.data).unwrap_or_default())
            .unwrap_or_default();
        let multi_root = roots_meta.len() > 1;

        let mut root_map: HashMap<String, PathBuf> = HashMap::new();
        for rm in &roots_meta {
            let dest_root = if let Some(ref base_target) = opts.target {
                let layer_folder = match &blk.subkey {
                    Some(sub) => format!("{}_{}", blk.layer, sub),
                    None => blk.layer.clone(),
                };
                let app_dir = base_target.join(&blk.app_id).join(layer_folder);
                if multi_root {
                    app_dir.join(&rm.id)
                } else {
                    app_dir
                }
            } else {
                let resolved = detokenize_string(&rm.tokenized_root, &ctx, false);
                if resolved.contains("{{INSTALL_ROOT:") {
                    let pf = std::env::var("ProgramFiles")
                        .unwrap_or_else(|_| "C:\\Program Files".to_string());
                    PathBuf::from(pf).join(&blk.app_id)
                } else {
                    PathBuf::from(resolved)
                }
            };
            root_map.insert(rm.id.clone(), dest_root);
        }

        for entry in entries {
            if entry.entry_type == ENTRY_TYPE_META {
                continue;
            }
            let (dest_root, sub_rel) = if multi_root {
                let norm = entry.rel_path.replace('\\', "/");
                let Some((id_part, rest)) = norm.split_once('/') else {
                    continue;
                };
                let Some(r) = root_map.get(id_part) else {
                    continue;
                };
                (r.clone(), rest.to_string())
            } else {
                let Some(r) = roots_meta.first().and_then(|rm| root_map.get(&rm.id)) else {
                    continue;
                };
                (r.clone(), entry.rel_path.clone())
            };

            let safe_rel = sanitize_rel_path(&sub_rel)?;
            let dest_path = dest_root.join(&safe_rel);
            if entry.entry_type == ENTRY_TYPE_DIR {
                fs::create_dir_all(&dest_path)
                    .map_err(|e| format!("Failed to create dir '{}': {}", dest_path.display(), e))?;
            } else if entry.entry_type == ENTRY_TYPE_SYMLINK {
                if entry.data.len() < 2 {
                    return Err(format!("Corrupt symlink entry '{}' in SFX archive", sub_rel));
                }
                let target_is_dir = entry.data[0] != 0;
                let rel_target = std::str::from_utf8(&entry.data[1..])
                    .map_err(|e| format!("Invalid UTF-8 symlink target in '{}': {}", sub_rel, e))?
                    .trim()
                    .replace('\\', "/");
                if rel_target.is_empty()
                    || rel_target.starts_with('/')
                    || (rel_target.as_bytes().len() >= 2
                        && rel_target.as_bytes()[0].is_ascii_alphabetic()
                        && rel_target.as_bytes()[1] == b':')
                {
                    return Err(format!("Unsafe SFX symlink target rejected: '{}'", rel_target));
                }
                let mut stack: Vec<String> = safe_rel
                    .parent()
                    .map(|p| {
                        p.components()
                            .filter_map(|c| match c {
                                Component::Normal(s) => Some(s.to_string_lossy().to_string()),
                                _ => None,
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                for seg in rel_target.split('/') {
                    match seg {
                        "" | "." => continue,
                        ".." => {
                            if stack.pop().is_none() {
                                return Err(format!(
                                    "Unsafe SFX symlink target escaping root rejected: '{}'",
                                    rel_target
                                ));
                            }
                        }
                        other => stack.push(other.to_string()),
                    }
                }
                let mut resolved_rel = PathBuf::new();
                for seg in stack {
                    resolved_rel.push(seg);
                }
                deferred_symlinks.push((
                    dest_path,
                    dest_root.join(resolved_rel),
                    rel_target,
                    target_is_dir,
                ));
            } else if entry.entry_type == ENTRY_TYPE_FILE_CHUNK {
                if entry.data.len() < 9 {
                    return Err(format!("Corrupt chunk entry '{}' in SFX archive", sub_rel));
                }
                let offset = u64::from_le_bytes(
                    entry.data[0..8]
                        .try_into()
                        .map_err(|_| "Invalid chunk offset".to_string())?,
                );
                let is_final = (entry.data[8] & 0x01) != 0;
                let payload = &entry.data[9..];
                if offset == 0 {
                    if let Some(parent) = dest_path.parent() {
                        fs::create_dir_all(parent).map_err(|e| {
                            format!("Failed to create parent '{}': {}", parent.display(), e)
                        })?;
                    }
                    let f = File::create(&dest_path)
                        .map_err(|e| format!("Failed to create '{}': {}", dest_path.display(), e))?;
                    active_chunk_files.insert(dest_path.clone(), (f, 0));
                }
                {
                    let (f, next_off) = active_chunk_files.get_mut(&dest_path).ok_or_else(|| {
                        format!(
                            "Chunked file '{}' missing initial offset 0",
                            dest_path.display()
                        )
                    })?;
                    if *next_off != offset {
                        f.seek(SeekFrom::Start(offset))
                            .map_err(|e| format!("Failed seeking '{}': {}", dest_path.display(), e))?;
                    }
                    f.write_all(payload)
                        .map_err(|e| format!("Failed writing chunk '{}': {}", dest_path.display(), e))?;
                    *next_off = offset.saturating_add(payload.len() as u64);
                }
                if is_final {
                    if let Some((mut f, _)) = active_chunk_files.remove(&dest_path) {
                        let _ = f.flush();
                        extracted_files += 1;
                    }
                }
            } else if entry.entry_type == ENTRY_TYPE_FILE {
                if let Some(parent) = dest_path.parent() {
                    fs::create_dir_all(parent).map_err(|e| {
                        format!("Failed to create parent '{}': {}", parent.display(), e)
                    })?;
                }
                let data = detokenize_config_bytes(&sub_rel, &entry.data, &ctx);
                fs::write(&dest_path, &data)
                    .map_err(|e| format!("Failed to write '{}': {}", dest_path.display(), e))?;
                extracted_files += 1;
            }
        }
    }

    if !active_chunk_files.is_empty() {
        return Err("Incomplete chunked file stream in SFX archive".to_string());
    }
    for (dest_path, abs_target, rel_target, target_is_dir) in deferred_symlinks {
        if let Some(parent) = dest_path.parent() {
            fs::create_dir_all(parent).map_err(|e| {
                format!("Failed to create parent '{}': {}", parent.display(), e)
            })?;
        }
        #[cfg(target_os = "windows")]
        {
            let win_rel = rel_target.replace('/', "\\");
            let res = if target_is_dir {
                std::os::windows::fs::symlink_dir(&win_rel, &dest_path)
            } else {
                std::os::windows::fs::symlink_file(&win_rel, &dest_path)
            };
            if res.is_err() {
                if target_is_dir {
                    let _ = clonebox_lib::mover::create_ntfs_junction(&dest_path, &abs_target);
                } else if abs_target.is_file() {
                    let _ = fs::hard_link(&abs_target, &dest_path);
                }
            }
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = (&abs_target, target_is_dir);
            let _ = std::os::unix::fs::symlink(&rel_target, &dest_path);
        }
    }

    on_progress(100, "Complete");

    Ok(ExtractSummary {
        package_name,
        app_count,
        block_count: index.blocks.len(),
        extracted_files,
        skipped_app_names,
    })
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct SfxBootstrapPayload {
    package_path: String,
    package_name: Option<String>,
    encrypted: bool,
}

struct SfxBootstrapState(SfxBootstrapPayload);

#[tauri::command]
fn get_sfx_bootstrap_info(
    state: tauri::State<'_, SfxBootstrapState>,
) -> Option<SfxBootstrapPayload> {
    Some(state.0.clone())
}

fn run_tauri_installer_gui(pkg_path: &Path) -> Result<(), String> {
    desktop::load_and_consume_uac_resume_from_args();
    let uac_resume_payload = desktop::take_pending_uac_resume();

    // Verify embedded CBXSFX01 archive or companion .clonebox before starting WebView2
    let (mut reader, _size, _is_sfx) = sfx::open_package_reader(pkg_path)?;
    let (header, index) = format::read_archive_metadata(&mut reader)?;
    let encrypted = header.is_encrypted();
    let (package_name, primary_icon_uri) = if !encrypted {
        let m_opt = index
            .blocks
            .iter()
            .enumerate()
            .find(|(_, b)| b.key == "manifest.json" || b.layer == "manifest")
            .and_then(|(i, b)| format::read_block_verified(&mut reader, &header, i, b, None).ok())
            .and_then(|bytes| serde_json::from_slice::<PackageManifest>(&bytes).ok());

        let mut extra_icons: HashMap<String, String> = HashMap::new();
        for (i, b) in index.blocks.iter().enumerate() {
            if b.layer == "icon" {
                if let Ok(bytes) = format::read_block_verified(&mut reader, &header, i, b, None) {
                    if let Ok(txt) = String::from_utf8(bytes) {
                        if !txt.trim().is_empty() {
                            extra_icons.insert(b.app_id.clone(), txt);
                        }
                    }
                }
            }
        }

        let icon_uri = m_opt
            .as_ref()
            .and_then(|m| sfx::select_sfx_icon_from_manifest(m, &index.blocks, &extra_icons));
        (m_opt.map(|m| m.package_name), icon_uri)
    } else {
        (None, None)
    };

    let bootstrap = SfxBootstrapPayload {
        package_path: pkg_path.to_string_lossy().to_string(),
        package_name: package_name.clone(),
        encrypted,
    };

    let bootstrap_json = serde_json::to_string(&bootstrap)
        .map_err(|e| format!("Failed to serialize SFX bootstrap payload: {}", e))?;
    let mut init_script = format!("window.__CLONEBOX_SFX_BOOTSTRAP__ = {};", bootstrap_json);
    if let Some(ref resume_val) = uac_resume_payload {
        if let Ok(resume_json) = serde_json::to_string(resume_val) {
            init_script.push_str(&format!("\nwindow.__CLONEBOX_UAC_RESUME__ = {};", resume_json));
        }
    }

    let window_title = match package_name {
        Some(ref name) if !name.trim().is_empty() => format!("{} — CloneBox Setup", name.trim()),
        _ => "CloneBox Setup".to_string(),
    };

    let wv2_data_dir =
        std::env::temp_dir().join(format!("CloneBoxSfxWV2_{}", std::process::id()));
    let _ = fs::create_dir_all(&wv2_data_dir);
    let wv2_data_dir_cleanup = wv2_data_dir.clone();

    let mut context = tauri::generate_context!();
    context.config_mut().app.windows.clear();

    let job_registry = JobRegistry::new();
    let builder = tauri::Builder::default()
        .manage(job_registry)
        .manage(SfxBootstrapState(bootstrap))
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_os::init())
        .plugin(tauri_plugin_notification::init())
        .invoke_handler(tauri::generate_handler![
            archive::inspect_package,
            archive::verify_package_integrity,
            archive::preflight_restore,
            archive::restore_bundle,
            archive::health_check_stack,
            archive::cancel_job,
            process_guard::check_locking_processes,
            process_guard::terminate_processes,
            desktop::get_system_drives,
            desktop::get_uac_status,
            desktop::restart_as_admin,
            desktop::get_uac_resume_state,
            desktop::open_in_explorer,
            get_sfx_bootstrap_info
        ])
        .setup(move |app| {
            let win = tauri::WebviewWindowBuilder::new(
                app,
                "main",
                tauri::WebviewUrl::App("index.html".into()),
            )
            .title(&window_title)
            .inner_size(1060.0, 760.0)
            .min_inner_size(760.0, 560.0)
            .center()
            .data_directory(wv2_data_dir.clone())
            .initialization_script(&init_script)
            .build()
            .map_err(|e| Box::new(e) as Box<dyn std::error::Error>)?;

            let custom_icon = primary_icon_uri
                .as_deref()
                .and_then(sfx::decode_icon_data_uri_to_rgba)
                .map(|(w, h, rgba)| tauri::image::Image::new_owned(rgba, w, h));
            if let Some(icon_img) = custom_icon.or_else(|| app.default_window_icon().cloned()) {
                let _ = win.set_icon(icon_img);
            }

            #[cfg(target_os = "windows")]
            if let Ok(hwnd) = win.hwnd() {
                desktop::set_main_window_hwnd(hwnd.0 as isize);
            }

            let _ = win.show();
            let _ = win.set_focus();
            Ok(())
        });

    let app = builder
        .build(context)
        .map_err(|e| format!("Failed to initialize CloneBox Setup UI: {}", e))?;
    app.run(|_app_handle, _event| {});

    let _ = fs::remove_dir_all(&wv2_data_dir_cleanup);
    Ok(())
}

#[cfg(target_os = "windows")]
fn attach_parent_console_if_available() {
    #[link(name = "kernel32")]
    extern "system" {
        fn AttachConsole(dwProcessId: u32) -> i32;
    }
    const ATTACH_PARENT_PROCESS: u32 = 0xFFFF_FFFF;
    unsafe {
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

fn run_cli(cli: CliArgs) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    attach_parent_console_if_available();

    if cli.help {
        println!(
            "CloneBox Self-Extracting Package\n\
             Usage: <sfx.exe> [--target <dir>] [--password <pw>] [--verify-only] [--force-standalone]"
        );
        return Ok(());
    }

    let exe_path = std::env::current_exe()
        .map_err(|e| format!("Failed to locate running executable: {}", e))?;
    let payload_src = resolve_stub_payload_source(&exe_path)?;

    let opts = ExtractOptions {
        target: cli.target,
        password: cli.password,
        verify_only: cli.verify_only,
        include_runtime: true,
        include_memory: true,
        include_cache: true,
        skip_existing_apps: false,
    };

    let summary = extract_sfx_archive(&payload_src.path, &opts, true, |_, _| {})?;
    println!(
        "CloneBox SFX: '{}' ({} app(s), {} block(s))",
        summary.package_name, summary.app_count, summary.block_count
    );

    if cli.verify_only {
        println!("Verified {} block(s) successfully.", summary.block_count);
    } else {
        println!(
            "Extraction complete: {} file(s) restored across {} block(s).",
            summary.extracted_files, summary.block_count
        );
    }

    Ok(())
}

// =============================================================================
// STEP B: Native Win32 GUI Visual Setup Wizard (Zero Console Window)
// =============================================================================
#[cfg(target_os = "windows")]
mod win32_wizard {
    use super::*;
    use std::cell::RefCell;
    use windows::core::{PCWSTR, PWSTR};
    use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows::Win32::Graphics::Gdi::{
        BeginPaint, CreateFontW, CreateSolidBrush, DeleteObject, DrawTextW, EndPaint, FillRect,
        InvalidateRect, SelectObject, SetBkColor, SetBkMode, SetTextColor, UpdateWindow,
        CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH, DT_LEFT,
        DT_SINGLELINE, DT_VCENTER, FF_SWISS, FW_BOLD, FW_NORMAL, FW_SEMIBOLD, HBRUSH, HDC, HFONT,
        HGDIOBJ, OUT_DEFAULT_PRECIS, PAINTSTRUCT, TRANSPARENT,
    };
    use windows::Win32::System::Com::{
        CoInitializeEx, CoTaskMemFree, CoUninitialize, COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::UI::Shell::{
        SHBrowseForFolderW, SHGetPathFromIDListW, BIF_NEWDIALOGSTYLE, BIF_RETURNONLYFSDIRS,
        BROWSEINFOW,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, GetSystemMetrics,
        GetWindowTextLengthW, GetWindowTextW, LoadCursorW, MessageBoxW, PostMessageW,
        PostQuitMessage, RegisterClassExW, SendMessageW, SetWindowTextW, ShowWindow,
        TranslateMessage, BM_GETCHECK, BM_SETCHECK, BS_AUTOCHECKBOX, BS_DEFPUSHBUTTON,
        BS_PUSHBUTTON, CS_HREDRAW, CS_VREDRAW, ES_AUTOHSCROLL, ES_MULTILINE, ES_PASSWORD,
        ES_READONLY, HMENU, IDC_ARROW, MB_ICONERROR, MB_ICONINFORMATION, MB_OK, MSG, SM_CXSCREEN,
        SM_CYSCREEN, SW_HIDE, SW_SHOW, WINDOW_EX_STYLE, WINDOW_STYLE, WM_APP, WM_CLOSE,
        WM_COMMAND, WM_CTLCOLORBTN, WM_CTLCOLORSTATIC, WM_DESTROY, WM_PAINT, WM_SETFONT,
        WNDCLASSEXW, WS_BORDER, WS_CAPTION, WS_CHILD, WS_EX_CLIENTEDGE, WS_MINIMIZEBOX,
        WS_OVERLAPPED, WS_SYSMENU, WS_TABSTOP, WS_VISIBLE, WS_VSCROLL,
    };

    const ID_BTN_BACK: usize = 1001;
    const ID_BTN_NEXT: usize = 1002;
    const ID_BTN_CANCEL: usize = 1003;
    const ID_CHK_RUNTIME: usize = 1101;
    const ID_CHK_MEMORY: usize = 1102;
    const ID_CHK_CACHE: usize = 1103;
    const ID_CHK_SKIP_EXISTING: usize = 1104;
    const ID_EDIT_TARGET: usize = 1201;
    const ID_BTN_BROWSE: usize = 1202;
    const ID_EDIT_PASSWORD: usize = 1203;

    const WM_WIZARD_PROGRESS: u32 = WM_APP + 10;
    const WM_WIZARD_DONE: u32 = WM_APP + 11;

    const WIN_W: i32 = 620;
    const WIN_H: i32 = 475;

    // CloneBox Brand Colors (0x00BBGGRR)
    const COL_CANVAS: u32 = 0x00FC_F7_F3; // #F3F7FC
    const COL_NAVY: u32 = 0x004D_28_0E;   // #0E284D
    const COL_CYAN: u32 = 0x00FF_A0_00;   // #00A0FF
    const COL_WHITE: u32 = 0x00FF_FF_FF;  // #FFFFFF
    const COL_BORDER: u32 = 0x00F3_E7_DD; // #DDE7F3
    const COL_TEXT: u32 = 0x004D_28_0E;   // #0E284D
    const COL_MUTED: u32 = 0x007A_5E_47;  // #475E7A

    #[link(name = "kernel32")]
    extern "system" {
        fn GetModuleHandleW(lpModuleName: *const u16) -> *mut std::ffi::c_void;
    }

    #[link(name = "user32")]
    extern "system" {
        fn EnableWindow(hWnd: *mut std::ffi::c_void, bEnable: i32) -> i32;
    }

    fn set_enabled(ctrl: HWND, enabled: bool) {
        unsafe {
            let _ = EnableWindow(ctrl.0, if enabled { 1 } else { 0 });
        }
    }

    fn to_wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn show_msg(hwnd: HWND, title: &str, body: &str, is_error: bool) {
        let t = to_wide(title);
        let b = to_wide(body);
        unsafe {
            MessageBoxW(
                Some(hwnd),
                PCWSTR(b.as_ptr()),
                PCWSTR(t.as_ptr()),
                if is_error {
                    MB_OK | MB_ICONERROR
                } else {
                    MB_OK | MB_ICONINFORMATION
                },
            );
        }
    }

    struct WizardState {
        exe_path: PathBuf,
        preview: SfxPreview,
        page: usize, // 0 = Page 1, 1 = Page 2, 2 = Page 3
        running: bool,
        finished: bool,
        progress_pct: u32,
        progress_text: String,

        // GDI resources
        font_title: HFONT,
        font_sub: HFONT,
        font_ui: HFONT,
        font_bold: HFONT,
        brush_canvas: HBRUSH,
        brush_white: HBRUSH,

        // Controls
        hwnd: HWND,
        btn_back: HWND,
        btn_next: HWND,
        btn_cancel: HWND,

        // Page 1 controls
        p1_summary: HWND,
        p1_apps_box: HWND,
        p1_chk_runtime: HWND,
        p1_chk_memory: HWND,
        p1_chk_cache: HWND,
        p1_chk_skip_existing: HWND,

        // Page 2 controls
        p2_target_lbl: HWND,
        p2_target_hint: HWND,
        p2_target_edit: HWND,
        p2_browse_btn: HWND,
        p2_pw_lbl: HWND,
        p2_pw_edit: HWND,

        // Page 3 controls
        p3_status_lbl: HWND,
        p3_log_box: HWND,
    }

    thread_local! {
        static WIZARD_STATE: RefCell<Option<WizardState>> = const { RefCell::new(None) };
    }

    fn set_font(ctrl: HWND, font: HFONT) {
        unsafe {
            SendMessageW(ctrl, WM_SETFONT, Some(WPARAM(font.0 as usize)), Some(LPARAM(1)));
        }
    }

    fn set_visible(ctrl: HWND, visible: bool) {
        unsafe {
            let _ = ShowWindow(ctrl, if visible { SW_SHOW } else { SW_HIDE });
        }
    }

    fn get_checked(ctrl: HWND) -> bool {
        unsafe { SendMessageW(ctrl, BM_GETCHECK, None, None).0 == 1 }
    }

    fn set_checked(ctrl: HWND, checked: bool) {
        unsafe {
            SendMessageW(ctrl, BM_SETCHECK, Some(WPARAM(if checked { 1 } else { 0 })), None);
        }
    }

    fn get_text(ctrl: HWND) -> String {
        unsafe {
            let len = GetWindowTextLengthW(ctrl);
            if len <= 0 {
                return String::new();
            }
            let mut buf = vec![0u16; (len as usize) + 1];
            let read = GetWindowTextW(ctrl, &mut buf);
            String::from_utf16_lossy(&buf[..read as usize])
        }
    }

    fn set_text(ctrl: HWND, text: &str) {
        let wide = to_wide(text);
        unsafe {
            let _ = SetWindowTextW(ctrl, PCWSTR(wide.as_ptr()));
        }
    }

    fn browse_for_folder(owner: HWND) -> Option<String> {
        unsafe {
            let co_hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let title = to_wide("Select target extraction folder");
            let mut display_buf = [0u16; 260];
            let bi = BROWSEINFOW {
                hwndOwner: owner,
                pszDisplayName: PWSTR(display_buf.as_mut_ptr()),
                lpszTitle: PCWSTR(title.as_ptr()),
                ulFlags: BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE,
                ..Default::default()
            };
            let pidl = SHBrowseForFolderW(&bi);
            let result = if !pidl.is_null() {
                let mut path_buf = [0u16; 260];
                if SHGetPathFromIDListW(pidl, &mut path_buf).as_bool() {
                    let nul = path_buf
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(path_buf.len());
                    let s = String::from_utf16_lossy(&path_buf[..nul]);
                    if !s.trim().is_empty() {
                        Some(s)
                    } else {
                        None
                    }
                } else {
                    None
                }
            } else {
                None
            };
            if !pidl.is_null() {
                CoTaskMemFree(Some(pidl as *const std::ffi::c_void));
            }
            if co_hr.is_ok() {
                CoUninitialize();
            }
            result
        }
    }

    fn sync_page_visibility(st: &WizardState) {
        let p0 = st.page == 0;
        let p1 = st.page == 1;
        let p2 = st.page == 2;

        set_visible(st.p1_summary, p0);
        set_visible(st.p1_apps_box, p0);
        set_visible(st.p1_chk_runtime, p0);
        set_visible(st.p1_chk_memory, p0);
        set_visible(st.p1_chk_cache, p0);
        set_visible(st.p1_chk_skip_existing, p0);

        set_visible(st.p2_target_lbl, p1);
        set_visible(st.p2_target_hint, p1);
        set_visible(st.p2_target_edit, p1);
        set_visible(st.p2_browse_btn, p1);
        set_visible(st.p2_pw_lbl, p1);
        set_visible(st.p2_pw_edit, p1);

        set_visible(st.p3_status_lbl, p2);
        set_visible(st.p3_log_box, p2);

        set_enabled(st.btn_back, p1 && !st.running);
        set_enabled(st.btn_cancel, !st.running && !st.finished);
        if p0 {
            set_text(st.btn_next, "Next >");
            set_enabled(st.btn_next, true);
        } else if p1 {
            set_text(st.btn_next, "Install Now >");
            set_enabled(st.btn_next, true);
        } else {
            set_text(st.btn_next, "Finish");
            set_enabled(st.btn_next, st.finished);
        }
        unsafe {
            let _ = InvalidateRect(Some(st.hwnd), None, true);
        }
    }

    fn start_extraction_worker(st: &mut WizardState) {
        let target_raw = get_text(st.p2_target_edit).trim().to_string();
        let pw_raw = get_text(st.p2_pw_edit);
        if st.preview.encrypted && pw_raw.is_empty() {
            show_msg(
                st.hwnd,
                "Password Required",
                "This CloneBox SFX package is AES-256 encrypted. Please enter the password before installing.",
                true,
            );
            return;
        }

        let opts = ExtractOptions {
            target: if target_raw.is_empty() {
                None
            } else {
                Some(PathBuf::from(target_raw))
            },
            password: if pw_raw.is_empty() {
                None
            } else {
                Some(pw_raw)
            },
            verify_only: false,
            include_runtime: get_checked(st.p1_chk_runtime),
            include_memory: get_checked(st.p1_chk_memory),
            include_cache: get_checked(st.p1_chk_cache),
            skip_existing_apps: get_checked(st.p1_chk_skip_existing),
        };

        st.page = 2;
        st.running = true;
        st.finished = false;
        st.progress_pct = 2;
        st.progress_text = "Starting extraction...".to_string();
        set_text(st.p3_status_lbl, "Starting extraction (2%)...");
        set_text(st.p3_log_box, "Verifying SHA-256 integrity and extracting files...\r\n");
        sync_page_visibility(st);

        let hwnd_raw = st.hwnd.0 as isize;
        let exe_path = st.exe_path.clone();

        std::thread::spawn(move || {
            let res = extract_sfx_archive(&exe_path, &opts, false, |pct, msg| {
                let boxed = Box::new(msg.to_string());
                let ptr = Box::into_raw(boxed) as isize;
                unsafe {
                    let _ = PostMessageW(
                        Some(HWND(hwnd_raw as *mut std::ffi::c_void)),
                        WM_WIZARD_PROGRESS,
                        WPARAM(pct as usize),
                        LPARAM(ptr),
                    );
                }
            });

            let result_box = Box::new(res);
            let ptr = Box::into_raw(result_box) as isize;
            unsafe {
                let _ = PostMessageW(
                    Some(HWND(hwnd_raw as *mut std::ffi::c_void)),
                    WM_WIZARD_DONE,
                    WPARAM(0),
                    LPARAM(ptr),
                );
            }
        });
    }

    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let hdc = BeginPaint(hwnd, &mut ps);

                WIZARD_STATE.with(|cell| {
                    if let Some(ref st) = *cell.borrow() {
                        // Canvas fill
                        let full = RECT {
                            left: 0,
                            top: 0,
                            right: WIN_W,
                            bottom: WIN_H,
                        };
                        FillRect(hdc, &full, st.brush_canvas);

                        // Header bar (#0E284D)
                        let navy_brush = CreateSolidBrush(COLORREF(COL_NAVY));
                        let header_rect = RECT {
                            left: 0,
                            top: 0,
                            right: WIN_W,
                            bottom: 72,
                        };
                        FillRect(hdc, &header_rect, navy_brush);
                        let _ = DeleteObject(HGDIOBJ(navy_brush.0));

                        // Cyan accent stripe (#00A0FF)
                        let cyan_brush = CreateSolidBrush(COLORREF(COL_CYAN));
                        let stripe_rect = RECT {
                            left: 0,
                            top: 72,
                            right: WIN_W,
                            bottom: 76,
                        };
                        FillRect(hdc, &stripe_rect, cyan_brush);

                        // Footer separator
                        let border_brush = CreateSolidBrush(COLORREF(COL_BORDER));
                        let sep_rect = RECT {
                            left: 0,
                            top: 382,
                            right: WIN_W,
                            bottom: 384,
                        };
                        FillRect(hdc, &sep_rect, border_brush);

                        // Header text
                        SetBkMode(hdc, TRANSPARENT);
                        SetTextColor(hdc, COLORREF(COL_WHITE));
                        let old_font = SelectObject(hdc, HGDIOBJ(st.font_title.0));
                        let mut title_w = to_wide("CloneBox Setup Wizard");
                        let title_len = title_w.len() - 1;
                        let mut title_rc = RECT {
                            left: 22,
                            top: 12,
                            right: WIN_W - 22,
                            bottom: 40,
                        };
                        DrawTextW(
                            hdc,
                            &mut title_w[..title_len],
                            &mut title_rc,
                            DT_LEFT | DT_SINGLELINE | DT_VCENTER,
                        );

                        let step_label = match st.page {
                            0 => format!("Step 1 of 3  •  {}  •  Select Components", st.preview.package_name),
                            1 => format!("Step 2 of 3  •  {}  •  Destination & Security", st.preview.package_name),
                            _ => format!("Step 3 of 3  •  {}  •  Installing", st.preview.package_name),
                        };
                        SetTextColor(hdc, COLORREF(0x00FA_E2_C8));
                        SelectObject(hdc, HGDIOBJ(st.font_sub.0));
                        let mut sub_w = to_wide(&step_label);
                        let sub_len = sub_w.len() - 1;
                        let mut sub_rc = RECT {
                            left: 22,
                            top: 42,
                            right: WIN_W - 22,
                            bottom: 64,
                        };
                        DrawTextW(
                            hdc,
                            &mut sub_w[..sub_len],
                            &mut sub_rc,
                            DT_LEFT | DT_SINGLELINE | DT_VCENTER,
                        );

                        // Page 3 custom crisp GDI progress bar
                        if st.page == 2 {
                            let track_rc = RECT {
                                left: 24,
                                top: 132,
                                right: WIN_W - 40,
                                bottom: 154,
                            };
                            FillRect(hdc, &track_rc, border_brush);
                            let track_w = track_rc.right - track_rc.left;
                            let fill_w = ((track_w as u32 * st.progress_pct.min(100)) / 100) as i32;
                            if fill_w > 0 {
                                let fill_rc = RECT {
                                    left: track_rc.left,
                                    top: track_rc.top,
                                    right: track_rc.left + fill_w,
                                    bottom: track_rc.bottom,
                                };
                                FillRect(hdc, &fill_rc, cyan_brush);
                            }
                        }

                        SelectObject(hdc, old_font);
                        let _ = DeleteObject(HGDIOBJ(cyan_brush.0));
                        let _ = DeleteObject(HGDIOBJ(border_brush.0));
                    }
                });

                let _ = EndPaint(hwnd, &ps);
                LRESULT(0)
            }
            WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
                let hdc = HDC(wparam.0 as *mut std::ffi::c_void);
                SetBkMode(hdc, TRANSPARENT);
                SetTextColor(hdc, COLORREF(COL_TEXT));
                SetBkColor(hdc, COLORREF(COL_CANVAS));
                let mut ret = LRESULT(0);
                WIZARD_STATE.with(|cell| {
                    if let Some(ref st) = *cell.borrow() {
                        if HWND(lparam.0 as *mut std::ffi::c_void) == st.p2_target_hint {
                            SetTextColor(hdc, COLORREF(COL_MUTED));
                        }
                        ret = LRESULT(st.brush_canvas.0 as isize);
                    }
                });
                ret
            }
            WM_COMMAND => {
                let ctrl_id = wparam.0 & 0xFFFF;
                WIZARD_STATE.with(|cell| {
                    if let Some(ref mut st) = *cell.borrow_mut() {
                        match ctrl_id {
                            ID_BTN_CANCEL => {
                                if !st.running {
                                    PostQuitMessage(0);
                                }
                            }
                            ID_BTN_BACK => {
                                if st.page == 1 && !st.running {
                                    st.page = 0;
                                    sync_page_visibility(st);
                                }
                            }
                            ID_BTN_BROWSE => {
                                if let Some(folder) = browse_for_folder(st.hwnd) {
                                    set_text(st.p2_target_edit, &folder);
                                }
                            }
                            ID_BTN_NEXT => {
                                if st.page == 0 {
                                    st.page = 1;
                                    sync_page_visibility(st);
                                } else if st.page == 1 {
                                    start_extraction_worker(st);
                                } else if st.page == 2 && st.finished {
                                    PostQuitMessage(0);
                                }
                            }
                            _ => {}
                        }
                    }
                });
                LRESULT(0)
            }
            WM_WIZARD_PROGRESS => {
                let pct = wparam.0 as u32;
                let msg_ptr = lparam.0 as *mut String;
                let status_str = if !msg_ptr.is_null() {
                    *Box::from_raw(msg_ptr)
                } else {
                    String::new()
                };
                WIZARD_STATE.with(|cell| {
                    if let Some(ref mut st) = *cell.borrow_mut() {
                        st.progress_pct = pct.min(100);
                        st.progress_text = format!("{} ({}%)", status_str, st.progress_pct);
                        set_text(st.p3_status_lbl, &st.progress_text);
                        let _ = InvalidateRect(Some(st.hwnd), None, false);
                    }
                });
                LRESULT(0)
            }
            WM_WIZARD_DONE => {
                let res_ptr = lparam.0 as *mut Result<ExtractSummary, String>;
                let res = if !res_ptr.is_null() {
                    *Box::from_raw(res_ptr)
                } else {
                    Err("Unknown worker result".to_string())
                };
                WIZARD_STATE.with(|cell| {
                    if let Some(ref mut st) = *cell.borrow_mut() {
                        st.running = false;
                        st.finished = true;
                        match res {
                            Ok(summary) => {
                                st.progress_pct = 100;
                                set_text(
                                    st.p3_status_lbl,
                                    "Installation Complete (100%)",
                                );
                                let mut report = format!(
                                    "Package: {}\r\nFiles restored: {}\r\nBlocks verified (SHA-256): {}\r\n",
                                    summary.package_name,
                                    summary.extracted_files,
                                    summary.block_count
                                );
                                if !summary.skipped_app_names.is_empty() {
                                    report.push_str(&format!(
                                        "Skipped already-installed/running apps: {}\r\n",
                                        summary.skipped_app_names.join(", ")
                                    ));
                                }
                                report.push_str("\r\nYou may now click Finish to close the wizard.");
                                set_text(st.p3_log_box, &report);
                            }
                            Err(err) => {
                                set_text(st.p3_status_lbl, "Installation Failed");
                                set_text(
                                    st.p3_log_box,
                                    &format!(
                                        "Error:\r\n{}\r\n\r\nVerify your password or target permissions and try again.",
                                        err
                                    ),
                                );
                                show_msg(st.hwnd, "Extraction Failed", &err, true);
                            }
                        }
                        sync_page_visibility(st);
                    }
                });
                LRESULT(0)
            }
            WM_CLOSE => {
                let can_close = WIZARD_STATE.with(|cell| {
                    cell.borrow().as_ref().map(|s| !s.running).unwrap_or(true)
                });
                if can_close {
                    PostQuitMessage(0);
                }
                LRESULT(0)
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }

    pub fn run_visual_wizard(exe_path: PathBuf) -> Result<(), String> {
        let preview = load_sfx_preview(&exe_path)?;

        unsafe {
            let hinst = HINSTANCE(GetModuleHandleW(std::ptr::null()));
            let class_name = to_wide("CloneBoxSfxWizardClass");
            let cursor = LoadCursorW(None, IDC_ARROW).unwrap_or_default();

            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(wnd_proc),
                hInstance: hinst,
                hCursor: cursor,
                lpszClassName: PCWSTR(class_name.as_ptr()),
                ..Default::default()
            };
            RegisterClassExW(&wc);

            let screen_w = GetSystemMetrics(SM_CXSCREEN);
            let screen_h = GetSystemMetrics(SM_CYSCREEN);
            let pos_x = ((screen_w - WIN_W) / 2).max(40);
            let pos_y = ((screen_h - WIN_H) / 2).max(40);

            let win_title = to_wide(&format!("CloneBox Setup — {}", preview.package_name));
            let hwnd = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                PCWSTR(class_name.as_ptr()),
                PCWSTR(win_title.as_ptr()),
                WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_VISIBLE,
                pos_x,
                pos_y,
                WIN_W,
                WIN_H,
                None,
                None,
                Some(hinst),
                None,
            )
            .map_err(|e| format!("Failed to create setup wizard window: {}", e))?;

            let segoe = to_wide("Segoe UI");
            let font_title = CreateFontW(
                -20, 0, 0, 0, FW_BOLD.0 as i32, 0, 0, 0,
                DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS,
                CLEARTYPE_QUALITY, DEFAULT_PITCH.0 as u32 | FF_SWISS.0 as u32,
                PCWSTR(segoe.as_ptr()),
            );
            let font_sub = CreateFontW(
                -13, 0, 0, 0, FW_NORMAL.0 as i32, 0, 0, 0,
                DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS,
                CLEARTYPE_QUALITY, DEFAULT_PITCH.0 as u32 | FF_SWISS.0 as u32,
                PCWSTR(segoe.as_ptr()),
            );
            let font_ui = CreateFontW(
                -14, 0, 0, 0, FW_NORMAL.0 as i32, 0, 0, 0,
                DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS,
                CLEARTYPE_QUALITY, DEFAULT_PITCH.0 as u32 | FF_SWISS.0 as u32,
                PCWSTR(segoe.as_ptr()),
            );
            let font_bold = CreateFontW(
                -14, 0, 0, 0, FW_SEMIBOLD.0 as i32, 0, 0, 0,
                DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS,
                CLEARTYPE_QUALITY, DEFAULT_PITCH.0 as u32 | FF_SWISS.0 as u32,
                PCWSTR(segoe.as_ptr()),
            );
            let brush_canvas = CreateSolidBrush(COLORREF(COL_CANVAS));
            let brush_white = CreateSolidBrush(COLORREF(COL_WHITE));

            let static_cls = to_wide("STATIC");
            let button_cls = to_wide("BUTTON");
            let edit_cls = to_wide("EDIT");

            let mk = |cls: &[u16],
                      text: &str,
                      ex: WINDOW_EX_STYLE,
                      style: WINDOW_STYLE,
                      x: i32,
                      y: i32,
                      w: i32,
                      h: i32,
                      id: usize|
             -> HWND {
                let tw = to_wide(text);
                CreateWindowExW(
                    ex,
                    PCWSTR(cls.as_ptr()),
                    PCWSTR(tw.as_ptr()),
                    style,
                    x,
                    y,
                    w,
                    h,
                    Some(hwnd),
                    Some(HMENU(id as *mut std::ffi::c_void)),
                    Some(hinst),
                    None,
                )
                .unwrap_or_default()
            };

            // Footer buttons
            let btn_back = mk(
                &button_cls,
                "< Back",
                WINDOW_EX_STYLE(0),
                WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(BS_PUSHBUTTON as u32),
                290, 396, 92, 30, ID_BTN_BACK,
            );
            let btn_next = mk(
                &button_cls,
                "Next >",
                WINDOW_EX_STYLE(0),
                WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(BS_DEFPUSHBUTTON as u32),
                390, 396, 108, 30, ID_BTN_NEXT,
            );
            let btn_cancel = mk(
                &button_cls,
                "Cancel",
                WINDOW_EX_STYLE(0),
                WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(BS_PUSHBUTTON as u32),
                506, 396, 86, 30, ID_BTN_CANCEL,
            );

            // Page 1 controls
            let summary_txt = if preview.encrypted {
                format!(
                    "Package: {}  •  {} block(s)  •  AES-256 Encrypted (password required on next step)",
                    preview.package_name, preview.block_count
                )
            } else {
                let app_cnt = preview.manifest.as_ref().map(|m| m.apps.len()).unwrap_or(0);
                format!(
                    "Package: {}  •  {} app(s)  •  {} verified block(s)",
                    preview.package_name, app_cnt, preview.block_count
                )
            };
            let p1_summary = mk(
                &static_cls,
                &summary_txt,
                WINDOW_EX_STYLE(0),
                WS_CHILD | WS_VISIBLE,
                24, 92, 560, 22, 0,
            );

            let mut apps_lines = String::new();
            if preview.encrypted {
                apps_lines.push_str(
                    "This package is encrypted. App details and existing-app checks will unlock automatically once you enter the password on Step 2.\r\n",
                );
            } else if preview.existing_apps.is_empty() {
                apps_lines.push_str("Standalone folder / configuration bundle ready to restore.\r\n");
            } else {
                for app in &preview.existing_apps {
                    let mut badges = Vec::new();
                    if app.already_installed {
                        let ver = app
                            .installed_version
                            .as_deref()
                            .map(|v| format!(" v{}", v))
                            .unwrap_or_default();
                        badges.push(format!("ALREADY INSTALLED{}", ver));
                    }
                    if app.is_running {
                        badges.push("CURRENTLY RUNNING".to_string());
                    }
                    if badges.is_empty() {
                        apps_lines.push_str(&format!("• {}  [Ready to install]\r\n", app.app_name));
                    } else {
                        apps_lines.push_str(&format!(
                            "• {}  [{}]\r\n",
                            app.app_name,
                            badges.join(" • ")
                        ));
                    }
                }
            }
            let p1_apps_box = mk(
                &edit_cls,
                &apps_lines,
                WS_EX_CLIENTEDGE,
                WS_CHILD
                    | WS_VISIBLE
                    | WS_VSCROLL
                    | WINDOW_STYLE((ES_MULTILINE | ES_READONLY) as u32),
                24, 120, 560, 125, 0,
            );

            let p1_chk_runtime = mk(
                &button_cls,
                "Include Runtime (Application binaries & install folder)",
                WINDOW_EX_STYLE(0),
                WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(BS_AUTOCHECKBOX as u32),
                24, 258, 550, 22, ID_CHK_RUNTIME,
            );
            let p1_chk_memory = mk(
                &button_cls,
                "Include Memory & Settings (User configs, profiles, AppData)",
                WINDOW_EX_STYLE(0),
                WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(BS_AUTOCHECKBOX as u32),
                24, 286, 550, 22, ID_CHK_MEMORY,
            );
            let p1_chk_cache = mk(
                &button_cls,
                "Include Caches (SDK / package caches)",
                WINDOW_EX_STYLE(0),
                WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(BS_AUTOCHECKBOX as u32),
                24, 314, 550, 22, ID_CHK_CACHE,
            );
            let p1_chk_skip_existing = mk(
                &button_cls,
                "Skip already-installed or currently running apps (Recommended)",
                WINDOW_EX_STYLE(0),
                WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(BS_AUTOCHECKBOX as u32),
                24, 344, 550, 22, ID_CHK_SKIP_EXISTING,
            );
            set_checked(p1_chk_runtime, true);
            set_checked(p1_chk_memory, true);
            set_checked(p1_chk_cache, true);
            set_checked(p1_chk_skip_existing, true);

            // Page 2 controls
            let p2_target_lbl = mk(
                &static_cls,
                "Destination Folder:",
                WINDOW_EX_STYLE(0),
                WS_CHILD,
                24, 100, 550, 20, 0,
            );
            let p2_target_hint = mk(
                &static_cls,
                "Leave blank to restore each app to its original Windows path, or pick a folder below:",
                WINDOW_EX_STYLE(0),
                WS_CHILD,
                24, 122, 560, 20, 0,
            );
            let p2_target_edit = mk(
                &edit_cls,
                "",
                WS_EX_CLIENTEDGE,
                WS_CHILD | WS_TABSTOP | WS_BORDER | WINDOW_STYLE(ES_AUTOHSCROLL as u32),
                24, 148, 456, 26, ID_EDIT_TARGET,
            );
            let p2_browse_btn = mk(
                &button_cls,
                "Browse...",
                WINDOW_EX_STYLE(0),
                WS_CHILD | WS_TABSTOP | WINDOW_STYLE(BS_PUSHBUTTON as u32),
                488, 147, 96, 28, ID_BTN_BROWSE,
            );

            let pw_label_text = if preview.encrypted {
                "Archive Password (Required — AES-256-GCM encrypted):"
            } else {
                "Archive Password (Not encrypted — leave blank):"
            };
            let p2_pw_lbl = mk(
                &static_cls,
                pw_label_text,
                WINDOW_EX_STYLE(0),
                WS_CHILD,
                24, 204, 560, 20, 0,
            );
            let p2_pw_edit = mk(
                &edit_cls,
                "",
                WS_EX_CLIENTEDGE,
                WS_CHILD
                    | WS_TABSTOP
                    | WS_BORDER
                    | WINDOW_STYLE((ES_AUTOHSCROLL | ES_PASSWORD) as u32),
                24, 230, 320, 26, ID_EDIT_PASSWORD,
            );
            set_enabled(p2_pw_edit, preview.encrypted);

            // Page 3 controls
            let p3_status_lbl = mk(
                &static_cls,
                "Preparing extraction...",
                WINDOW_EX_STYLE(0),
                WS_CHILD,
                24, 100, 560, 24, 0,
            );
            let p3_log_box = mk(
                &edit_cls,
                "",
                WS_EX_CLIENTEDGE,
                WS_CHILD
                    | WS_VSCROLL
                    | WINDOW_STYLE((ES_MULTILINE | ES_READONLY) as u32),
                24, 170, 560, 192, 0,
            );

            for ctrl in [
                btn_back,
                btn_next,
                btn_cancel,
                p1_apps_box,
                p1_chk_runtime,
                p1_chk_memory,
                p1_chk_cache,
                p1_chk_skip_existing,
                p2_target_hint,
                p2_target_edit,
                p2_browse_btn,
                p2_pw_edit,
                p3_log_box,
            ] {
                set_font(ctrl, font_ui);
            }
            for ctrl in [p1_summary, p2_target_lbl, p2_pw_lbl, p3_status_lbl] {
                set_font(ctrl, font_bold);
            }

            let state = WizardState {
                exe_path,
                preview,
                page: 0,
                running: false,
                finished: false,
                progress_pct: 0,
                progress_text: String::new(),
                font_title,
                font_sub,
                font_ui,
                font_bold,
                brush_canvas,
                brush_white,
                hwnd,
                btn_back,
                btn_next,
                btn_cancel,
                p1_summary,
                p1_apps_box,
                p1_chk_runtime,
                p1_chk_memory,
                p1_chk_cache,
                p1_chk_skip_existing,
                p2_target_lbl,
                p2_target_hint,
                p2_target_edit,
                p2_browse_btn,
                p2_pw_lbl,
                p2_pw_edit,
                p3_status_lbl,
                p3_log_box,
            };
            sync_page_visibility(&state);

            WIZARD_STATE.with(|cell| {
                *cell.borrow_mut() = Some(state);
            });

            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = UpdateWindow(hwnd);

            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }

            // Cleanup GDI handles
            WIZARD_STATE.with(|cell| {
                if let Some(st) = cell.borrow_mut().take() {
                    let _ = DeleteObject(HGDIOBJ(st.font_title.0));
                    let _ = DeleteObject(HGDIOBJ(st.font_sub.0));
                    let _ = DeleteObject(HGDIOBJ(st.font_ui.0));
                    let _ = DeleteObject(HGDIOBJ(st.font_bold.0));
                    let _ = DeleteObject(HGDIOBJ(st.brush_canvas.0));
                    let _ = DeleteObject(HGDIOBJ(st.brush_white.0));
                }
            });
        }

        Ok(())
    }
}

fn main() {
    let cli = match parse_args() {
        Ok(c) => c,
        Err(err) => {
            #[cfg(target_os = "windows")]
            attach_parent_console_if_available();
            eprintln!("CloneBox SFX Error: {}", err);
            std::process::exit(1);
        }
    };

    if cli.has_cli_action {
        if let Err(err) = run_cli(cli) {
            eprintln!("CloneBox SFX Error: {}", err);
            std::process::exit(1);
        }
        return;
    }

    let exe_path = match std::env::current_exe() {
        Ok(p) => p,
        Err(err) => {
            eprintln!("CloneBox SFX Error: {}", err);
            std::process::exit(1);
        }
    };

    let payload_src = match resolve_stub_payload_source(&exe_path) {
        Ok(src) => src,
        Err(err) => {
            #[cfg(target_os = "windows")]
            {
                let title: Vec<u16> = "CloneBox Setup\0".encode_utf16().collect();
                let body: Vec<u16> = format!("{}\0", err).encode_utf16().collect();
                unsafe {
                    windows::Win32::UI::WindowsAndMessaging::MessageBoxW(
                        None,
                        windows::core::PCWSTR(body.as_ptr()),
                        windows::core::PCWSTR(title.as_ptr()),
                        windows::Win32::UI::WindowsAndMessaging::MB_OK
                            | windows::Win32::UI::WindowsAndMessaging::MB_ICONERROR,
                    );
                }
            }
            #[cfg(not(target_os = "windows"))]
            eprintln!("CloneBox Setup Error: {}", err);
            std::process::exit(1);
        }
    };

    // Companion .clonebox mode: if CloneBox is installed on this PC (and not --force-standalone / UAC resume),
    // launch CloneBox directly into the full interactive Restore Wizard pointing to the companion .clonebox.
    if !payload_src.is_embedded_sfx && !cli.force_standalone && !has_uac_resume_arg() {
        if let Some(installed_cbx) = find_installed_clonebox_exe(&exe_path) {
            if std::process::Command::new(&installed_cbx)
                .arg(&payload_src.path)
                .spawn()
                .is_ok()
            {
                return;
            }
        }
    }

    // STEP A: Launch unified standalone Setup Wizard GUI directly (embedded SFX or companion .clonebox fallback)
    if let Err(tauri_err) = run_tauri_installer_gui(&payload_src.path) {
        // If payload is unreadable/corrupt and not an embedded SFX or valid companion archive, show error
        if !payload_src.is_embedded_sfx && !payload_src.path.is_file() {
            #[cfg(target_os = "windows")]
            {
                let title: Vec<u16> = "CloneBox Setup\0".encode_utf16().collect();
                let body: Vec<u16> = format!("{}\0", tauri_err).encode_utf16().collect();
                unsafe {
                    windows::Win32::UI::WindowsAndMessaging::MessageBoxW(
                        None,
                        windows::core::PCWSTR(body.as_ptr()),
                        windows::core::PCWSTR(title.as_ptr()),
                        windows::Win32::UI::WindowsAndMessaging::MB_OK
                            | windows::Win32::UI::WindowsAndMessaging::MB_ICONERROR,
                    );
                }
            }
            std::process::exit(1);
        }

        // STEP B: Fallback to native Win32 setup wizard if WebView2 runtime is unavailable
        #[cfg(target_os = "windows")]
        {
            if let Err(err) = win32_wizard::run_visual_wizard(payload_src.path) {
                let title: Vec<u16> = "CloneBox SFX Error\0".encode_utf16().collect();
                let body: Vec<u16> = format!("{}\0", err).encode_utf16().collect();
                unsafe {
                    windows::Win32::UI::WindowsAndMessaging::MessageBoxW(
                        None,
                        windows::core::PCWSTR(body.as_ptr()),
                        windows::core::PCWSTR(title.as_ptr()),
                        windows::Win32::UI::WindowsAndMessaging::MB_OK
                            | windows::Win32::UI::WindowsAndMessaging::MB_ICONERROR,
                    );
                }
                std::process::exit(1);
            }
        }
    }

    #[cfg(not(target_os = "windows"))]
    {
        let fallback_cli = CliArgs {
            target: None,
            password: None,
            verify_only: false,
            help: false,
            force_standalone: true,
            has_cli_action: true,
        };
        if let Err(err) = run_cli(fallback_cli) {
            eprintln!("CloneBox SFX Error: {}", err);
            std::process::exit(1);
        }
    }
}
