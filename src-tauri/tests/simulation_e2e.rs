use clonebox_lib::archive::contracts::{
    build_default_contracts_for_recipes, detect_latest_win10_sdk_version, expand_contract_tokens,
    OsContract,
};
use clonebox_lib::archive::format::{
    align_sparse_hole_inner, CODEC_BROTLI, CODEC_FLATE2, SPARSE_BLOCK_ALIGN,
};
use clonebox_lib::archive::restorer::restore_bundle_with_hook;
use clonebox_lib::archive::sfx;
use clonebox_lib::archive::{
    convert_package_to_installer_folder_with_job, export_sfx_exe_sync, inspect_package_sync,
    pack_bundle_sync, restore_bundle_sync, verify_package_integrity_sync,
};
use clonebox_lib::discovery::browsers::{
    parse_chromium_profiles, parse_firefox_profiles, verify_restored_browser_profiles,
    BrowserCredentialMode, BrowserFamily, BrowserProfileVerificationStatus,
};
use clonebox_lib::models::{
    ActivityLogEntry, AppFootprint, ArchiveCleanupMode, ConflictPolicy, HeavyDirInfo,
    MemorySubItem, MoveLocalConfig, MoveStrategy, PackConfig, PackOutputMode, PurgeConfig,
    RelocationSafety, RestoreConfig, RestoreMode,
};
use clonebox_lib::mover::{move_local_app_sync, purge_app_sync_in_data_dir};
use clonebox_lib::safety::{
    deduplicate_and_sanitize_path, format_env_reg_export, is_safe_delete_root,
    is_system_protected_app, merge_path_lists, SystemProtectionReason,
};
use clonebox_lib::vault::{
    append_activity_log_in_dir, export_activity_logs_to_file, list_vault_packages_in_dir,
    read_activity_logs_in_dir,
};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::time::{Duration, SystemTime};
use walkdir::WalkDir;

static SANDBOX_SEQ: AtomicU64 = AtomicU64::new(1);

struct TempSandbox {
    root: PathBuf,
}

impl TempSandbox {
    fn new(label: &str) -> Self {
        let id = SANDBOX_SEQ.fetch_add(1, Ordering::SeqCst);
        let root = std::env::temp_dir().join(format!(
            "clonebox_e2e_{}_{}_{}",
            label,
            std::process::id(),
            id
        ));
        cleanup_dir_robust(&root);
        fs::create_dir_all(&root).expect("create sandbox root");
        Self { root }
    }

    fn join(&self, rel: &str) -> PathBuf {
        self.root.join(rel)
    }
}

impl Drop for TempSandbox {
    fn drop(&mut self) {
        cleanup_dir_robust(&self.root);
    }
}

fn cleanup_dir_robust(path: &Path) {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return;
    };
    if meta.file_type().is_symlink() {
        let _ = fs::remove_dir(path).or_else(|_| fs::remove_file(path));
        return;
    }
    if meta.is_file() {
        if meta.permissions().readonly() {
            let mut perms = meta.permissions();
            perms.set_readonly(false);
            let _ = fs::set_permissions(path, perms);
        }
        let _ = fs::remove_file(path);
        return;
    }

    let mut items: Vec<(PathBuf, bool, bool)> = Vec::new();
    for entry in WalkDir::new(path).follow_links(false).into_iter().flatten() {
        let p = entry.path().to_path_buf();
        let is_link = entry.file_type().is_symlink();
        let is_dir = entry.file_type().is_dir() && !is_link;
        if let Ok(m) = fs::symlink_metadata(&p) {
            if m.permissions().readonly() {
                let mut perms = m.permissions();
                perms.set_readonly(false);
                let _ = fs::set_permissions(&p, perms);
            }
        }
        items.push((p, is_dir, is_link));
    }

    for (p, is_dir, is_link) in items.into_iter().rev() {
        if is_link {
            let _ = fs::remove_dir(&p).or_else(|_| fs::remove_file(&p));
        } else if is_dir {
            let _ = fs::remove_dir(&p);
        } else {
            let _ = fs::remove_file(&p);
        }
    }
    let _ = fs::remove_dir_all(path);
}

fn write_file_bytes(path: &Path, data: &[u8]) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create parent dirs");
    }
    fs::write(path, data).expect("write file bytes");
}

fn sha256_file_hex(path: &Path) -> String {
    let bytes = fs::read(path).expect("read file for sha256");
    let mut hasher = Sha256::new();
    hasher.update(&bytes);
    hex::encode(hasher.finalize())
}

fn try_create_junction(link: &Path, target: &Path) -> bool {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;

        if let Some(parent) = link.parent() {
            if fs::create_dir_all(parent).is_err() {
                return false;
            }
        }
        let link_str = link.to_string_lossy().replace('/', "\\");
        let target_str = target.to_string_lossy().replace('/', "\\");
        let raw_args = format!("/C mklink /J \"{}\" \"{}\"", link_str, target_str);
        let Ok(out) = Command::new("cmd")
            .raw_arg(&raw_args)
            .creation_flags(CREATE_NO_WINDOW)
            .output()
        else {
            return false;
        };
        out.status.success()
            && fs::symlink_metadata(link)
                .map(|m| m.file_type().is_symlink())
                .unwrap_or(false)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (link, target);
        false
    }
}

fn make_heavy_dir(id: &str, label: &str, path: &Path) -> HeavyDirInfo {
    HeavyDirInfo {
        id: id.to_string(),
        label: label.to_string(),
        path: path.to_string_lossy().to_string(),
        size_bytes: 0,
        safety: RelocationSafety::RelocatableWithRemap,
        env_var_name: None,
        description: None,
        confidence: None,
        reason: None,
    }
}

fn make_memory_item(subkey: &str, label: &str, path: &Path) -> MemorySubItem {
    MemorySubItem {
        subkey: subkey.to_string(),
        label: label.to_string(),
        path: path.to_string_lossy().to_string(),
        size_bytes: 0,
        selected_by_default: true,
        confidence: None,
        reason: None,
    }
}

fn build_default_pack_config(
    package_name: &str,
    output_path: &Path,
    app_id: &str,
    compression_level: i32,
    password: Option<&str>,
) -> PackConfig {
    PackConfig {
        package_name: package_name.to_string(),
        output_path: output_path.to_string_lossy().to_string(),
        app_ids: vec![app_id.to_string()],
        extra_paths: Vec::new(),
        extra_registry_keys: Vec::new(),
        extra_env_vars: Vec::new(),
        include_runtime: true,
        selected_memory_subkeys: HashMap::new(),
        include_cache: true,
        include_linked_components: false,
        compression_level,
        password: password.map(|s| s.to_string()),
        export_sfx_exe: false,
        output_mode: None,
        exclusion_globs: vec!["*.tmp".to_string(), "Crashpad/**".to_string()],
        include_runtime_snapshot: false,
        footprint_overrides: HashMap::new(),
        app_layer_selections: HashMap::new(),
        turbo_mode: true,
        create_system_restore_point: false,
            sfx_icon_base64: None,
        backup_env_before_pack: false,
        browser_password_csv_paths: HashMap::new(),
        compression_policy: clonebox_lib::models::CompressionPolicy::FastSkip,
        compute_backend: clonebox_lib::models::ComputeBackend::Cpu,
        priority: clonebox_lib::models::JobPriority::Normal,
        max_workers: None,
        job_id: None,
    }
}

/// Simulation 1:
/// Layered `.clonebox` Pack (flate2 level 6 + brotli level 14) + Instant Inspect +
/// Exclusion Globs & Junction Safety + SHA-256 Integrity Verify + 1-Byte Tamper Detection.
#[test]
fn sim_1_layered_pack_inspect_verify_and_tamper_detection() {
    let sb = TempSandbox::new("sim1");
    let install_dir = sb.join("app_install");
    let mem_root = sb.join("app_mem_root");
    let mem_settings = mem_root.join("settings");
    let mem_plugins = mem_root.join("plugins");
    let cache_dir = sb.join("app_cache");
    let junction_target = sb.join("external_junction_target");

    // Runtime files + junk that MUST be excluded + optional directory junction
    let exe_payload = b"MZ_SYNTHETIC_PE_HEADER_".repeat(64);
    let dll_payload = b"SYNTHETIC_CORE_DLL_DATA_".repeat(48);
    write_file_bytes(&install_dir.join("app.exe"), &exe_payload);
    write_file_bytes(&install_dir.join("bin").join("core.dll"), &dll_payload);
    write_file_bytes(&install_dir.join("scratch.tmp"), b"must-be-excluded-tmp");
    write_file_bytes(
        &install_dir.join("Crashpad").join("reports").join("crash.dmp"),
        b"must-be-excluded-crashpad",
    );
    write_file_bytes(&junction_target.join("do_not_pack.txt"), b"junction-secret");
    let junction_path = install_dir.join("linked_external");
    let junction_created = try_create_junction(&junction_path, &junction_target);

    // Memory subkeys
    write_file_bytes(
        &mem_settings.join("settings.json"),
        br#"{"theme":"dark","telemetry":false}"#,
    );
    write_file_bytes(
        &mem_plugins.join("plugin_a.dat"),
        b"PLUGIN_BINARY_PAYLOAD_123456",
    );

    // Cache layer (plus a .tmp inside cache to test exclusion across layers)
    write_file_bytes(&cache_dir.join("shader.cache"), &vec![0xAB; 4096]);
    write_file_bytes(&cache_dir.join("stale.tmp"), b"ignored-cache-tmp");

    let footprint = AppFootprint {
        app_id: "sim_app_1".to_string(),
        app_name: "SimApp One".to_string(),
        version: Some("1.2.3".to_string()),
        icon_base64: None,
        install_location: Some(install_dir.to_string_lossy().to_string()),
        runtime_size_bytes: 0,
        memory_items: vec![
            make_memory_item("settings", "Settings", &mem_settings),
            make_memory_item("plugins", "Plugins", &mem_plugins),
        ],
        cache_paths: vec![make_heavy_dir("sim1_cache", "Sim1 Cache", &cache_dir)],
        registry_keys: Vec::new(),
        shortcuts: Vec::new(),
        env_vars: Vec::new(),
        linked_app_ids: Vec::new(),
        total_size_bytes: 0,
        relocation_items: vec![make_heavy_dir("sim1_mem_root", "Sim1 Mem Root", &mem_root)],
        portability: None,
    };

    for (label, level, expected_codec) in [
        ("flate2", 6, CODEC_FLATE2),
        ("brotli", 14, CODEC_BROTLI),
    ] {
        let pkg_path = sb.join(&format!("bundle_{}.clonebox", label));
        let cfg = build_default_pack_config(
            &format!("Sim1_{}", label),
            &pkg_path,
            "sim_app_1",
            level,
            None,
        );
        let pack_res = pack_bundle_sync(&cfg, &[footprint.clone()], None, None)
            .expect("pack_bundle_sync succeeds");
        assert!(!pack_res.encrypted);
        assert!(
            pack_res.block_count >= 5,
            "expected >=5 blocks for {}, got {} (uncompressed={})",
            label,
            pack_res.block_count,
            pack_res.total_uncompressed_bytes
        ); // runtime + settings + plugins + cache + manifest
        assert!(pkg_path.is_file());

        // Instant inspect without extracting payload
        let insp = inspect_package_sync(&pkg_path.to_string_lossy(), None)
            .expect("inspect_package_sync succeeds");
        assert!(!insp.encrypted);
        assert!(!insp.requires_password);
        let manifest = insp.manifest.as_ref().expect("manifest present");
        assert_eq!(manifest.package_name, format!("Sim1_{}", label));
        assert_eq!(manifest.app_ids, vec!["sim_app_1".to_string()]);

        let block_keys: Vec<&str> = insp.blocks.iter().map(|b| b.key.as_str()).collect();
        assert!(block_keys.contains(&"sim_app_1.runtime"));
        assert!(block_keys.contains(&"sim_app_1.memory.settings"));
        assert!(block_keys.contains(&"sim_app_1.memory.plugins"));
        assert!(block_keys.contains(&"sim_app_1.cache"));
        assert!(block_keys.contains(&"manifest.json"));

        // Verify raw codec byte on disk matches expected flate2 (1) or brotli (2)
        let runtime_blk = insp
            .blocks
            .iter()
            .find(|b| b.key == "sim_app_1.runtime")
            .expect("runtime block exists");
        {
            let mut f = File::open(&pkg_path).expect("open packed archive");
            f.seek(SeekFrom::Start(runtime_blk.offset))
                .expect("seek to runtime block");
            let mut codec_byte = [0u8; 1];
            f.read_exact(&mut codec_byte).expect("read codec byte");
            assert_eq!(
                codec_byte[0], expected_codec,
                "unexpected codec byte for {} level {}",
                label, level
            );
        }

        // Verify integrity passes 100%
        let verify_ok = verify_package_integrity_sync(&pkg_path.to_string_lossy(), None, None, None)
            .expect("verify_package_integrity_sync succeeds");
        assert!(verify_ok.valid);
        assert_eq!(verify_ok.checked_blocks, insp.blocks.len());
        assert!(verify_ok.failed_blocks.is_empty());

        // Restore into an isolated verify dir to prove exclusions & junction skipping
        let verify_out = sb.join(&format!("verify_extract_{}", label));
        let mut install_ov = HashMap::new();
        install_ov.insert(
            "sim_app_1".to_string(),
            verify_out.join("runtime").to_string_lossy().to_string(),
        );
        let mut heavy_ov = HashMap::new();
        heavy_ov.insert(
            "sim1_mem_root".to_string(),
            verify_out.join("mem").to_string_lossy().to_string(),
        );
        heavy_ov.insert(
            "sim1_cache".to_string(),
            verify_out.join("cache").to_string_lossy().to_string(),
        );
        let restore_cfg = RestoreConfig {
            package_path: pkg_path.to_string_lossy().to_string(),
            password: None,
            mode: RestoreMode::Full,
            selected_app_ids: Vec::new(),
            include_runtime: true,
            selected_memory_subkeys: HashMap::new(),
            include_cache: true,
            heavy_dir_overrides: heavy_ov,
            install_root_overrides: install_ov,
            memory_dir_overrides: HashMap::new(),
            link_relocated_paths: true,
            conflict_policy: ConflictPolicy::OverwriteWithBackup,
            update_env: false,
            rebuild_shortcuts: false,
            run_health_checks: false,
            app_layer_selections: HashMap::new(),
            turbo_mode: true,
            archive_cleanup_mode: ArchiveCleanupMode::Keep,
            create_system_restore_point: false,
            backup_env_before_restore: false,
            apply_os_contracts: false,
        };
        let restore_res =
            restore_bundle_sync(&restore_cfg, None, None).expect("restore verify succeeds");
        assert!(restore_res.success);
        assert_eq!(
            fs::read(verify_out.join("runtime").join("app.exe")).unwrap(),
            exe_payload
        );
        assert!(!verify_out.join("runtime").join("scratch.tmp").exists());
        assert!(!verify_out.join("runtime").join("Crashpad").exists());
        if junction_created {
            assert!(!verify_out.join("runtime").join("linked_external").exists());
        }
        assert!(!verify_out.join("cache").join("stale.tmp").exists());
        assert!(verify_out.join("cache").join("shader.cache").is_file());

        // Tamper 1 byte inside the runtime block in a copy of the archive
        let tampered_path = sb.join(&format!("bundle_{}_tampered.clonebox", label));
        fs::copy(&pkg_path, &tampered_path).expect("copy archive for tamper test");
        {
            let mut tf = fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(&tampered_path)
                .expect("open tampered copy");
            let flip_pos = runtime_blk.offset + (runtime_blk.compressed_size / 2).max(1);
            tf.seek(SeekFrom::Start(flip_pos)).expect("seek flip pos");
            let mut b = [0u8; 1];
            tf.read_exact(&mut b).expect("read byte to flip");
            b[0] ^= 0xFF;
            tf.seek(SeekFrom::Start(flip_pos))
                .expect("seek flip pos write");
            tf.write_all(&b).expect("write flipped byte");
            tf.flush().expect("flush tampered archive");
        }

        let tamper_res =
            verify_package_integrity_sync(&tampered_path.to_string_lossy(), None, None, None)
                .expect("verify returns structured failure result");
        assert!(!tamper_res.valid, "tampered {} archive must fail verification", label);
        assert!(
            tamper_res
                .failed_blocks
                .iter()
                .any(|fb| fb.key == "sim_app_1.runtime" && !fb.passed),
            "tampered block 'sim_app_1.runtime' must be identified in failed_blocks: {:?}",
            tamper_res.failed_blocks
        );
    }
}

/// Simulation 2:
/// Cross-Path Selective Restore & Config Remapping Simulation (`.json` escaped `\\`, `.ini`, `.npmrc`)
#[test]
fn sim_2_cross_path_selective_restore_and_config_remapping() {
    let sb = TempSandbox::new("sim2");
    let old_install = sb.join("old_env").join("apps").join("flutter_nodered");
    let old_heavy = sb.join("old_env").join("heavy").join("pub_cache");
    let old_mem_root = sb.join("old_env").join("user_data");
    let old_settings = old_mem_root.join("settings");
    let old_plugins = old_mem_root.join("plugins");

    write_file_bytes(&old_install.join("bin").join("flutter.bat"), b"@echo ok\r\n");
    write_file_bytes(&old_heavy.join("hosted").join("pkg.tar.gz"), b"cached-pub-pkg");
    write_file_bytes(&old_plugins.join("node-red-contrib.js"), b"module.exports={};");

    let old_install_str = old_install.to_string_lossy().to_string();
    let old_heavy_str = old_heavy.to_string_lossy().to_string();
    let old_install_esc = old_install_str.replace('\\', "\\\\");
    let old_heavy_esc = old_heavy_str.replace('\\', "\\\\");

    let json_cfg = format!(
        "{{\"sdkRoot\":\"{}\\\\bin\",\"pubCache\":\"{}\\\\hosted\",\"keepPartial\":\"{}_other\\\\x\"}}",
        old_install_esc, old_heavy_esc, old_install_esc
    );
    let ini_cfg = format!(
        "[paths]\r\ninstall={}\\bin\r\ncache={}\\hosted\r\n",
        old_install_str, old_heavy_str
    );
    let npmrc_cfg = format!(
        "prefix={}\\node_global\ncache={}\\npm_cache\n",
        old_install_str, old_heavy_str
    );

    write_file_bytes(&old_settings.join("flow_config.json"), json_cfg.as_bytes());
    write_file_bytes(&old_settings.join("runtime.ini"), ini_cfg.as_bytes());
    write_file_bytes(&old_settings.join(".npmrc"), npmrc_cfg.as_bytes());

    let footprint = AppFootprint {
        app_id: "flutter_nodered".to_string(),
        app_name: "Flutter + Node-RED Synthetic".to_string(),
        version: Some("3.0.0".to_string()),
        icon_base64: None,
        install_location: Some(old_install_str.clone()),
        runtime_size_bytes: 0,
        memory_items: vec![
            make_memory_item("settings", "Settings", &old_settings),
            make_memory_item("plugins", "Plugins", &old_plugins),
        ],
        cache_paths: vec![make_heavy_dir("pub_cache", "Pub Cache", &old_heavy)],
        registry_keys: Vec::new(),
        shortcuts: Vec::new(),
        env_vars: Vec::new(),
        linked_app_ids: Vec::new(),
        total_size_bytes: 0,
        relocation_items: vec![make_heavy_dir("user_data", "User Data", &old_mem_root)],
        portability: None,
    };

    let pkg_path = sb.join("cross_path_app.clonebox");
    let pack_cfg = build_default_pack_config(
        "CrossPathApp",
        &pkg_path,
        "flutter_nodered",
        6,
        None,
    );
    pack_bundle_sync(&pack_cfg, &[footprint], None, None).expect("pack cross-path bundle");

    // Restore selectively to brand-new target paths
    let new_install = sb.join("new_drive").join("SDKs").join("flutter_nodered");
    let new_heavy = sb.join("new_drive").join("DevCache").join("pub_cache");
    let new_mem_root = sb.join("new_drive").join("Profile").join("user_data");

    let mut selected_mem = HashMap::new();
    selected_mem.insert("flutter_nodered".to_string(), vec!["settings".to_string()]);
    let mut install_ov = HashMap::new();
    install_ov.insert(
        "flutter_nodered".to_string(),
        new_install.to_string_lossy().to_string(),
    );
    let mut heavy_ov = HashMap::new();
    heavy_ov.insert(
        "pub_cache".to_string(),
        new_heavy.to_string_lossy().to_string(),
    );
    heavy_ov.insert(
        "user_data".to_string(),
        new_mem_root.to_string_lossy().to_string(),
    );

    let restore_cfg = RestoreConfig {
        package_path: pkg_path.to_string_lossy().to_string(),
        password: None,
        mode: RestoreMode::Custom,
        selected_app_ids: vec!["flutter_nodered".to_string()],
        include_runtime: true,
        selected_memory_subkeys: selected_mem,
        include_cache: false,
        heavy_dir_overrides: heavy_ov,
        install_root_overrides: install_ov,
        memory_dir_overrides: HashMap::new(),
        link_relocated_paths: true,
        conflict_policy: ConflictPolicy::OverwriteWithBackup,
        update_env: false,
        rebuild_shortcuts: false,
        run_health_checks: false,
        app_layer_selections: HashMap::new(),
        turbo_mode: true,
        archive_cleanup_mode: ArchiveCleanupMode::Keep,
        create_system_restore_point: false,
        backup_env_before_restore: false,
        apply_os_contracts: false,
    };

    let res = restore_bundle_sync(&restore_cfg, None, None).expect("selective restore succeeds");
    assert!(res.success);
    assert!(!res.rolled_back);

    // Runtime & settings restored; plugins & cache NOT restored
    assert!(new_install.join("bin").join("flutter.bat").is_file());
    let restored_settings = new_mem_root.join("settings");
    assert!(restored_settings.join("flow_config.json").is_file());
    assert!(restored_settings.join("runtime.ini").is_file());
    assert!(restored_settings.join(".npmrc").is_file());
    assert!(!new_mem_root.join("plugins").exists(), "plugins subkey must not be restored");
    assert!(!new_heavy.exists(), "cache must not be restored when include_cache=false");

    // Verify JSON escaped `\\`, INI, and .npmrc remapped to new paths
    let new_install_str = new_install.to_string_lossy().to_string();
    let new_heavy_str = new_heavy.to_string_lossy().to_string();
    let new_install_esc = new_install_str.replace('\\', "\\\\");
    let new_heavy_esc = new_heavy_str.replace('\\', "\\\\");

    let json_out = fs::read_to_string(restored_settings.join("flow_config.json")).unwrap();
    let parsed_json: serde_json::Value =
        serde_json::from_str(&json_out).expect("remapped JSON must remain valid JSON");
    assert_eq!(parsed_json["sdkRoot"], format!("{}\\bin", new_install_str));
    assert_eq!(parsed_json["pubCache"], format!("{}\\hosted", new_heavy_str));
    assert!(json_out.contains(&new_install_esc));
    assert!(json_out.contains(&new_heavy_esc));
    // Boundary check: `_other` must NOT be corrupted into new path
    assert!(json_out.contains(&format!("{}_other\\\\x", old_install_esc)));

    let ini_out = fs::read_to_string(restored_settings.join("runtime.ini")).unwrap();
    assert!(ini_out.contains(&format!("install={}\\bin", new_install_str)));
    assert!(ini_out.contains(&format!("cache={}\\hosted", new_heavy_str)));
    assert!(!ini_out.contains(&old_install_str));
    assert!(!ini_out.contains(&old_heavy_str));

    let npmrc_out = fs::read_to_string(restored_settings.join(".npmrc")).unwrap();
    assert!(npmrc_out.contains(&format!("prefix={}\\node_global", new_install_str)));
    assert!(npmrc_out.contains(&format!("cache={}\\npm_cache", new_heavy_str)));
    assert!(!npmrc_out.contains(&old_install_str));
    assert!(!npmrc_out.contains(&old_heavy_str));
}

/// Simulation 3:
/// Smart Cache Merge Simulation (`RestoreMode::CacheMerge`)
#[test]
fn sim_3_smart_cache_merge_restores_missing_and_preserves_newer() {
    let sb = TempSandbox::new("sim3");
    let src_cache = sb.join("src_cache");
    write_file_bytes(&src_cache.join("pkg_a.tar"), b"archived-pkg-a");
    write_file_bytes(&src_cache.join("nested").join("pkg_b.tar"), b"archived-pkg-b");
    write_file_bytes(&src_cache.join("active.lock"), b"old-archived-lock");

    let footprint = AppFootprint {
        app_id: "cache_app".to_string(),
        app_name: "CacheApp".to_string(),
        version: None,
        icon_base64: None,
        install_location: None,
        runtime_size_bytes: 0,
        memory_items: Vec::new(),
        cache_paths: vec![make_heavy_dir("main_cache", "Main Cache", &src_cache)],
        registry_keys: Vec::new(),
        shortcuts: Vec::new(),
        env_vars: Vec::new(),
        linked_app_ids: Vec::new(),
        total_size_bytes: 0,
        relocation_items: Vec::new(),
        portability: None,
    };

    let pkg_path = sb.join("cache_merge.clonebox");
    let pack_cfg = build_default_pack_config("CacheMergePkg", &pkg_path, "cache_app", 6, None);
    pack_bundle_sync(&pack_cfg, &[footprint], None, None).expect("pack cache bundle");

    let target_cache = sb.join("target_cache");
    let mut heavy_ov = HashMap::new();
    heavy_ov.insert(
        "main_cache".to_string(),
        target_cache.to_string_lossy().to_string(),
    );

    // 1. Initial full cache restore
    let full_cfg = RestoreConfig {
        package_path: pkg_path.to_string_lossy().to_string(),
        password: None,
        mode: RestoreMode::Full,
        selected_app_ids: vec!["cache_app".to_string()],
        include_runtime: false,
        selected_memory_subkeys: HashMap::new(),
        include_cache: true,
        heavy_dir_overrides: heavy_ov.clone(),
        install_root_overrides: HashMap::new(),
        memory_dir_overrides: HashMap::new(),
        link_relocated_paths: true,
        conflict_policy: ConflictPolicy::OverwriteWithBackup,
        update_env: false,
        rebuild_shortcuts: false,
        run_health_checks: false,
        app_layer_selections: HashMap::new(),
        turbo_mode: true,
        archive_cleanup_mode: ArchiveCleanupMode::Keep,
        create_system_restore_point: false,
        backup_env_before_restore: false,
        apply_os_contracts: false,
    };
    let full_res = restore_bundle_sync(&full_cfg, None, None).expect("initial cache restore");
    assert!(full_res.success);
    assert_eq!(full_res.restored_files_count, 3);

    // 2. Delete 2 files & overwrite 1 file with newer content + strictly newer mtime
    fs::remove_file(target_cache.join("pkg_a.tar")).unwrap();
    fs::remove_file(target_cache.join("nested").join("pkg_b.tar")).unwrap();

    let newer_content = b"USER_UPDATED_LOCK_V2_NEWER";
    {
        let mut f = File::create(target_cache.join("active.lock")).unwrap();
        f.write_all(newer_content).unwrap();
        f.flush().unwrap();
        let future_mtime = SystemTime::now() + Duration::from_secs(120);
        f.set_modified(future_mtime).expect("set newer mtime");
    }

    // 3. Run RestoreMode::CacheMerge
    let merge_cfg = RestoreConfig {
        mode: RestoreMode::CacheMerge,
        ..full_cfg
    };
    let merge_res = restore_bundle_sync(&merge_cfg, None, None).expect("cache merge succeeds");
    assert!(merge_res.success);
    assert_eq!(
        merge_res.restored_files_count, 2,
        "only the 2 missing cache files should be restored"
    );
    assert_eq!(
        fs::read(target_cache.join("pkg_a.tar")).unwrap(),
        b"archived-pkg-a"
    );
    assert_eq!(
        fs::read(target_cache.join("nested").join("pkg_b.tar")).unwrap(),
        b"archived-pkg-b"
    );
    assert_eq!(
        fs::read(target_cache.join("active.lock")).unwrap(),
        newer_content,
        "newer modified cache file must be preserved untouched"
    );
}

/// Simulation 4:
/// Encrypted Archive Simulation (`AES-256-GCM` + `PBKDF2-HMAC-SHA256`)
#[test]
fn sim_4_encrypted_archive_password_enforcement_and_roundtrip() {
    let sb = TempSandbox::new("sim4");
    let src_install = sb.join("secret_app");
    let secret_payload = b"CONFIDENTIAL_KEY_MATERIAL_99887766";
    write_file_bytes(&src_install.join("secret.bin"), secret_payload);
    write_file_bytes(&src_install.join("cfg.json"), br#"{"secure":true}"#);

    let footprint = AppFootprint {
        app_id: "sec_app".to_string(),
        app_name: "SecretApp".to_string(),
        version: Some("2.0".to_string()),
        icon_base64: None,
        install_location: Some(src_install.to_string_lossy().to_string()),
        runtime_size_bytes: 0,
        memory_items: Vec::new(),
        cache_paths: Vec::new(),
        registry_keys: Vec::new(),
        shortcuts: Vec::new(),
        env_vars: Vec::new(),
        linked_app_ids: Vec::new(),
        total_size_bytes: 0,
        relocation_items: Vec::new(),
        portability: None,
    };

    let pw = "CorrectHorse!CloneBox#2026";
    let pkg_path = sb.join("encrypted.clonebox");
    let pack_cfg = build_default_pack_config("EncryptedBundle", &pkg_path, "sec_app", 6, Some(pw));
    let pack_res = pack_bundle_sync(&pack_cfg, &[footprint], None, None).expect("encrypted pack");
    assert!(pack_res.encrypted);

    // Inspect without password -> encrypted=true, requires_password=true, manifest=None
    let no_pw_insp =
        inspect_package_sync(&pkg_path.to_string_lossy(), None).expect("inspect header without pw");
    assert!(no_pw_insp.encrypted);
    assert!(no_pw_insp.requires_password);
    assert!(no_pw_insp.manifest.is_none());
    assert!(!no_pw_insp.blocks.is_empty());

    // Wrong password must fail on inspect, verify, and restore
    assert!(inspect_package_sync(&pkg_path.to_string_lossy(), Some("wrong-pw")).is_err());
    assert!(
        verify_package_integrity_sync(&pkg_path.to_string_lossy(), Some("wrong-pw"), None, None)
            .is_err()
    );

    let target_dir = sb.join("restored_secret");
    let mut install_ov = HashMap::new();
    install_ov.insert(
        "sec_app".to_string(),
        target_dir.to_string_lossy().to_string(),
    );
    let wrong_restore_cfg = RestoreConfig {
        package_path: pkg_path.to_string_lossy().to_string(),
        password: Some("wrong-pw".to_string()),
        mode: RestoreMode::Full,
        selected_app_ids: Vec::new(),
        include_runtime: true,
        selected_memory_subkeys: HashMap::new(),
        include_cache: false,
        heavy_dir_overrides: HashMap::new(),
        install_root_overrides: install_ov,
        memory_dir_overrides: HashMap::new(),
        link_relocated_paths: true,
        conflict_policy: ConflictPolicy::OverwriteWithBackup,
        update_env: false,
        rebuild_shortcuts: false,
        run_health_checks: false,
        app_layer_selections: HashMap::new(),
        turbo_mode: true,
        archive_cleanup_mode: ArchiveCleanupMode::Keep,
        create_system_restore_point: false,
        backup_env_before_restore: false,
        apply_os_contracts: false,
    };
    assert!(restore_bundle_sync(&wrong_restore_cfg, None, None).is_err());
    assert!(!target_dir.exists());

    // Correct password succeeds on inspect, verify, and restore
    let ok_insp =
        inspect_package_sync(&pkg_path.to_string_lossy(), Some(pw)).expect("inspect with pw");
    assert!(ok_insp.encrypted);
    assert!(!ok_insp.requires_password);
    assert_eq!(
        ok_insp.manifest.as_ref().unwrap().package_name,
        "EncryptedBundle"
    );

    let ok_verify = verify_package_integrity_sync(&pkg_path.to_string_lossy(), Some(pw), None, None)
        .expect("verify with pw");
    assert!(ok_verify.valid);

    let ok_restore_cfg = RestoreConfig {
        password: Some(pw.to_string()),
        ..wrong_restore_cfg
    };
    let ok_restore =
        restore_bundle_sync(&ok_restore_cfg, None, None).expect("restore with correct pw");
    assert!(ok_restore.success);
    assert_eq!(fs::read(target_dir.join("secret.bin")).unwrap(), secret_payload);
    assert_eq!(
        fs::read_to_string(target_dir.join("cfg.json")).unwrap(),
        r#"{"secure":true}"#
    );
}

/// Simulation 5:
/// Transactional Rollback Simulation (`ConflictPolicy::OverwriteWithBackup` + `restore_bundle_with_hook`)
#[test]
fn sim_5_transactional_rollback_restores_preexisting_files_on_failure() {
    let sb = TempSandbox::new("sim5");
    let src_install = sb.join("v2_src");
    write_file_bytes(&src_install.join("v1_data.txt"), b"v2-new-overwritten-data");
    write_file_bytes(&src_install.join("keep.cfg"), b"v2-new-cfg");
    write_file_bytes(&src_install.join("brand_new.bin"), b"should-be-removed-on-rollback");

    let footprint = AppFootprint {
        app_id: "rb_app".to_string(),
        app_name: "RollbackApp".to_string(),
        version: Some("2.0".to_string()),
        icon_base64: None,
        install_location: Some(src_install.to_string_lossy().to_string()),
        runtime_size_bytes: 0,
        memory_items: Vec::new(),
        cache_paths: Vec::new(),
        registry_keys: Vec::new(),
        shortcuts: Vec::new(),
        env_vars: Vec::new(),
        linked_app_ids: Vec::new(),
        total_size_bytes: 0,
        relocation_items: Vec::new(),
        portability: None,
    };

    let pkg_path = sb.join("rollback_v2.clonebox");
    let pack_cfg = build_default_pack_config("RollbackV2", &pkg_path, "rb_app", 6, None);
    pack_bundle_sync(&pack_cfg, &[footprint], None, None).expect("pack v2");

    // Pre-populate target directory with v1 files
    let target_dir = sb.join("live_target");
    let orig_v1 = b"ORIGINAL_V1_DATA_DO_NOT_LOSE";
    let orig_cfg = b"ORIGINAL_KEEP_CFG_INTACT";
    write_file_bytes(&target_dir.join("v1_data.txt"), orig_v1);
    write_file_bytes(&target_dir.join("keep.cfg"), orig_cfg);

    let mut install_ov = HashMap::new();
    install_ov.insert(
        "rb_app".to_string(),
        target_dir.to_string_lossy().to_string(),
    );
    let restore_cfg = RestoreConfig {
        package_path: pkg_path.to_string_lossy().to_string(),
        password: None,
        mode: RestoreMode::Full,
        selected_app_ids: Vec::new(),
        include_runtime: true,
        selected_memory_subkeys: HashMap::new(),
        include_cache: false,
        heavy_dir_overrides: HashMap::new(),
        install_root_overrides: install_ov,
        memory_dir_overrides: HashMap::new(),
        link_relocated_paths: true,
        conflict_policy: ConflictPolicy::OverwriteWithBackup,
        update_env: false,
        rebuild_shortcuts: false,
        run_health_checks: false,
        app_layer_selections: HashMap::new(),
        turbo_mode: true,
        archive_cleanup_mode: ArchiveCleanupMode::Keep,
        create_system_restore_point: false,
        backup_env_before_restore: false,
        apply_os_contracts: false,
    };

    let rb_res = restore_bundle_with_hook(
        &restore_cfg,
        None,
        None,
        "sim5-rollback-job",
        Some(&|| Err("Simulated mid-restore failure".to_string())),
    )
    .expect("restore_bundle_with_hook returns RestoreResult");

    assert!(!rb_res.success);
    assert!(rb_res.rolled_back);
    assert!(rb_res
        .error
        .as_deref()
        .unwrap_or("")
        .contains("Simulated mid-restore failure"));
    assert_eq!(fs::read(target_dir.join("v1_data.txt")).unwrap(), orig_v1);
    assert_eq!(fs::read(target_dir.join("keep.cfg")).unwrap(), orig_cfg);
    assert!(
        !target_dir.join("brand_new.bin").exists(),
        "newly created file must be deleted on rollback"
    );
}

/// Simulation 6:
/// Local Drive Mover (`MoveStrategy::Remap`) + Rollback/Conflict Guards + Clean Purge Snapshot
#[test]
fn sim_6_local_drive_mover_remap_and_clean_purge_snapshot() {
    let sb = TempSandbox::new("sim6");

    // Part A: move_local_app_sync (MoveStrategy::Remap)
    let move_src = sb.join("mover_src");
    let move_dst = sb.join("mover_dst").join("MovedApp");
    let file1 = move_src.join("bin").join("tool.exe");
    let file2 = move_src.join("data").join("state.json");
    write_file_bytes(&file1, b"TOOL_EXE_BINARY_STREAM_0123456789");
    write_file_bytes(&file2, br#"{"moved":true,"count":42}"#);
    let sha1_before = sha256_file_hex(&file1);
    let sha2_before = sha256_file_hex(&file2);

    let move_cfg = MoveLocalConfig {
        app_id: Some("sim6_mover".to_string()),
        source_path: move_src.to_string_lossy().to_string(),
        target_path: move_dst.to_string_lossy().to_string(),
        strategy: MoveStrategy::Remap,
        registry_keys: Vec::new(),
        env_var_names: Vec::new(),
    };
    let move_res = move_local_app_sync(&move_cfg, None, None).expect("move_local_app_sync succeeds");
    assert!(move_res.success);
    assert!(!move_res.rolled_back);
    assert_eq!(move_res.files_moved, 2);
    assert!(move_res.moved_bytes > 0);
    assert!(!move_src.exists(), "Remap strategy must remove source backup after completion");
    assert_eq!(sha256_file_hex(&move_dst.join("bin").join("tool.exe")), sha1_before);
    assert_eq!(sha256_file_hex(&move_dst.join("data").join("state.json")), sha2_before);

    // Invalid destination (nested inside source) must fail cleanly without touching move_dst
    let nested_cfg = MoveLocalConfig {
        app_id: Some("sim6_mover".to_string()),
        source_path: move_dst.to_string_lossy().to_string(),
        target_path: move_dst.join("nested").to_string_lossy().to_string(),
        strategy: MoveStrategy::Remap,
        registry_keys: Vec::new(),
        env_var_names: Vec::new(),
    };
    assert!(move_local_app_sync(&nested_cfg, None, None).is_err());
    assert!(move_dst.join("bin").join("tool.exe").is_file());

    // Conflicting non-empty destination must fail cleanly without overwriting destination or deleting source
    let conflict_dst = sb.join("conflict_dst");
    write_file_bytes(&conflict_dst.join("existing.txt"), b"keep-existing-dest");
    let conflict_cfg = MoveLocalConfig {
        app_id: Some("sim6_mover".to_string()),
        source_path: move_dst.to_string_lossy().to_string(),
        target_path: conflict_dst.to_string_lossy().to_string(),
        strategy: MoveStrategy::Remap,
        registry_keys: Vec::new(),
        env_var_names: Vec::new(),
    };
    assert!(move_local_app_sync(&conflict_cfg, None, None).is_err());
    assert!(move_dst.join("bin").join("tool.exe").is_file());
    assert_eq!(
        fs::read(conflict_dst.join("existing.txt")).unwrap(),
        b"keep-existing-dest"
    );

    // Part B: purge_app_sync_in_data_dir with create_backup_snapshot: true
    let sandbox_data_dir = sb.join("clonebox_data_dir");
    let purge_install = sb.join("purge_install");
    let purge_mem = sb.join("purge_mem");
    let purge_cache = sb.join("purge_cache");

    let ro_file = purge_install.join("locked_ro.dll");
    write_file_bytes(&ro_file, &vec![0x11; 1024]);
    let mut perms = fs::metadata(&ro_file).unwrap().permissions();
    perms.set_readonly(true);
    fs::set_permissions(&ro_file, perms).unwrap();

    write_file_bytes(&purge_mem.join("prefs.json"), &vec![0x22; 256]);
    write_file_bytes(&purge_cache.join("blob.cache"), &vec![0x33; 512]);

    let purge_cfg = PurgeConfig {
        app_id: "sim6_purge_app".to_string(),
        install_location: Some(purge_install.to_string_lossy().to_string()),
        memory_paths: vec![purge_mem.to_string_lossy().to_string()],
        cache_paths: vec![purge_cache.to_string_lossy().to_string()],
        registry_keys: Vec::new(),
        env_var_names: Vec::new(),
        create_backup_snapshot: true,
        backup_output_dir: None,
        use_vault_backup: false,
    };

    let purge_res =
        purge_app_sync_in_data_dir(&purge_cfg, &sandbox_data_dir).expect("purge succeeds");
    assert!(purge_res.success);
    assert_eq!(purge_res.freed_bytes, 1024 + 256 + 512);
    assert_eq!(purge_res.removed_paths.len(), 3);
    assert!(!purge_install.exists());
    assert!(!purge_mem.exists());
    assert!(!purge_cache.exists());

    let backup_pkg = PathBuf::from(purge_res.backup_path.expect("backup archive created"));
    assert!(backup_pkg.is_file());
    assert_eq!(
        backup_pkg.extension().and_then(|e| e.to_str()),
        Some("clonebox")
    );
    let backup_insp = inspect_package_sync(&backup_pkg.to_string_lossy(), None)
        .expect("purge backup must be a valid .clonebox archive");
    assert!(!backup_insp.blocks.is_empty());

    let logs = read_activity_logs_in_dir(&sandbox_data_dir).expect("read sandbox purge logs");
    assert_eq!(logs.len(), 1);
    assert_eq!(logs[0].action, "purge");
    assert_eq!(logs[0].bytes_processed, 1792);
}

/// Simulation 7:
/// SFX Trailer Roundtrip + Vault Scanner + Activity Logs Persistence/Export + Single-Instance IPC Loopback
#[test]
fn sim_7_sfx_roundtrip_vault_logs_export_and_single_instance_ipc() {
    let sb = TempSandbox::new("sim7");
    let vault_dir = sb.join("vault");
    fs::create_dir_all(&vault_dir).unwrap();

    // 1. Pack unencrypted package into vault_dir + export sibling SFX .exe
    let app_src = sb.join("sfx_app_src");
    let app_payload = b"SFX_EXECUTABLE_ROUNDTRIP_PAYLOAD_XYZ";
    write_file_bytes(&app_src.join("hello.txt"), app_payload);
    write_file_bytes(&app_src.join("sub").join("data.json"), br#"{"sfx":true}"#);

    let fp = AppFootprint {
        app_id: "sfx_app".to_string(),
        app_name: "SfxApp".to_string(),
        version: Some("1.0.0".to_string()),
        icon_base64: None,
        install_location: Some(app_src.to_string_lossy().to_string()),
        runtime_size_bytes: 0,
        memory_items: Vec::new(),
        cache_paths: Vec::new(),
        registry_keys: Vec::new(),
        shortcuts: Vec::new(),
        env_vars: Vec::new(),
        linked_app_ids: Vec::new(),
        total_size_bytes: 0,
        relocation_items: Vec::new(),
        portability: None,
    };

    let pkg_main = vault_dir.join("SfxApp.clonebox");
    let pack_cfg = build_default_pack_config("SfxBundle", &pkg_main, "sfx_app", 6, None);
    pack_bundle_sync(&pack_cfg, &[fp.clone()], None, None).expect("pack SfxApp");

    let sfx_exe = vault_dir.join("SfxApp.exe");
    let exported_exe = export_sfx_exe_sync(
        &pkg_main.to_string_lossy(),
        &sfx_exe.to_string_lossy(),
    )
    .expect("export_sfx_exe_sync succeeds (ensure clonebox-sfx-stub is built)");
    assert_eq!(PathBuf::from(&exported_exe), sfx_exe);
    assert!(sfx_exe.is_file());

    // Validate CBXSFX01 trailer
    {
        let mut f = BufReader::new(File::open(&sfx_exe).unwrap());
        let (payload_off, trailer_off) = sfx::read_sfx_trailer(&mut f).expect("valid SFX trailer");
        assert!(payload_off > 0 && trailer_off > payload_off);
    }

    // Execute produced SFX .exe with --target <dir> --verify-only
    let sfx_extract_dir = sb.join("sfx_extracted");
    let verify_out = Command::new(&sfx_exe)
        .arg("--target")
        .arg(&sfx_extract_dir)
        .arg("--verify-only")
        .output()
        .expect("run SFX --verify-only");
    assert!(
        verify_out.status.success(),
        "SFX --verify-only failed: stdout={}, stderr={}",
        String::from_utf8_lossy(&verify_out.stdout),
        String::from_utf8_lossy(&verify_out.stderr)
    );
    assert!(String::from_utf8_lossy(&verify_out.stdout).contains("CloneBox SFX:"));
    assert!(!sfx_extract_dir.exists(), "--verify-only must not write extracted files");

    // Execute produced SFX .exe to extract into --target <dir>
    let extract_out = Command::new(&sfx_exe)
        .arg("--target")
        .arg(&sfx_extract_dir)
        .output()
        .expect("run SFX extract");
    assert!(
        extract_out.status.success(),
        "SFX extract failed: stdout={}, stderr={}",
        String::from_utf8_lossy(&extract_out.stdout),
        String::from_utf8_lossy(&extract_out.stderr)
    );
    let extracted_hello = sfx_extract_dir.join("sfx_app").join("runtime").join("hello.txt");
    let extracted_json = sfx_extract_dir
        .join("sfx_app")
        .join("runtime")
        .join("sub")
        .join("data.json");
    assert_eq!(fs::read(&extracted_hello).unwrap(), app_payload);
    assert_eq!(fs::read_to_string(&extracted_json).unwrap(), r#"{"sfx":true}"#);

    // 2. Pack a second encrypted package (without .exe sibling) into vault_dir and scan vault
    let pkg_enc = vault_dir.join("VaultSecret.clonebox");
    let enc_cfg = build_default_pack_config("VaultSecret", &pkg_enc, "sfx_app", 6, Some("pw123"));
    pack_bundle_sync(&enc_cfg, &[fp], None, None).expect("pack VaultSecret");

    let packages = list_vault_packages_in_dir(&vault_dir);
    assert_eq!(packages.len(), 2);
    let main_summary = packages
        .iter()
        .find(|p| p.file_name == "SfxApp.clonebox")
        .expect("SfxApp in vault");
    assert!(main_summary.has_sfx_sibling);
    assert!(!main_summary.encrypted);
    assert_eq!(main_summary.package_name, "SfxBundle");
    assert_eq!(main_summary.app_count, 1);

    let enc_summary = packages
        .iter()
        .find(|p| p.file_name == "VaultSecret.clonebox")
        .expect("VaultSecret in vault");
    assert!(!enc_summary.has_sfx_sibling);
    assert!(enc_summary.encrypted);

    // 3. Activity Logs persistence + JSON & RFC-4180 CSV export (UTF-8 BOM + quoting)
    let logs_dir = sb.join("logs_dir");
    let entry1 = ActivityLogEntry {
        id: "act-1".to_string(),
        timestamp: "2026-12-16T10:00:00Z".to_string(),
        action: "pack".to_string(),
        title: "Pack SfxApp, v1".to_string(),
        status: "success".to_string(),
        details: "Packed \"SfxApp\" cleanly".to_string(),
        bytes_processed: 1024,
        duration_ms: 55,
    };
    let entry2 = ActivityLogEntry {
        id: "act-2".to_string(),
        timestamp: "2026-12-16T10:05:00Z".to_string(),
        action: "restore".to_string(),
        title: "استعادة الحزمة".to_string(),
        status: "success".to_string(),
        details: "Line1\nLine2, \"quoted\"".to_string(),
        bytes_processed: 2048,
        duration_ms: 80,
    };
    append_activity_log_in_dir(&logs_dir, entry1.clone()).expect("append entry1");
    append_activity_log_in_dir(&logs_dir, entry2.clone()).expect("append entry2");

    let loaded_logs = read_activity_logs_in_dir(&logs_dir).expect("read activity logs");
    assert_eq!(loaded_logs.len(), 2);
    assert_eq!(loaded_logs[0].id, "act-2"); // newest first
    assert_eq!(loaded_logs[1].id, "act-1");

    let json_export_path = sb.join("exports").join("logs.json");
    export_activity_logs_to_file(&loaded_logs, "json", &json_export_path.to_string_lossy())
        .expect("export json");
    let parsed_logs: Vec<ActivityLogEntry> =
        serde_json::from_str(&fs::read_to_string(&json_export_path).unwrap()).unwrap();
    assert_eq!(parsed_logs.len(), 2);
    assert_eq!(parsed_logs[0].title, "استعادة الحزمة");

    let csv_export_path = sb.join("exports").join("logs.csv");
    export_activity_logs_to_file(&loaded_logs, "csv", &csv_export_path.to_string_lossy())
        .expect("export csv");
    let csv_bytes = fs::read(&csv_export_path).unwrap();
    assert!(
        csv_bytes.starts_with(&[0xEF, 0xBB, 0xBF]),
        "CSV export must begin with UTF-8 BOM"
    );
    let csv_text = std::str::from_utf8(&csv_bytes[3..]).unwrap();
    assert!(csv_text.starts_with(
        "id,timestamp,action,title,status,details,bytesProcessed,durationMs\r\n"
    ));
    assert!(csv_text.contains("\"Pack SfxApp, v1\""));
    assert!(csv_text.contains("\"Packed \"\"SfxApp\"\" cleanly\""));
    assert!(csv_text.contains("\"Line1\nLine2, \"\"quoted\"\"\""));
    assert!(csv_text.contains("استعادة الحزمة"));

    // 4. Single-Instance IPC Loopback Simulation (`OPEN:<path>.clonebox`)
    let listener = TcpListener::bind(("127.0.0.1", 0)).expect("bind loopback ephemeral port");
    let addr = listener.local_addr().expect("local addr");
    let (tx, rx) = mpsc::channel::<String>();

    let server = std::thread::spawn(move || {
        let (stream, _) = listener.accept().expect("accept IPC client");
        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
        let mut reader = BufReader::new(stream);
        let mut line = String::new();
        reader.read_line(&mut line).expect("read IPC line");
        let trimmed = line.trim();
        if let Some(pkg) = trimmed.strip_prefix("OPEN:") {
            tx.send(pkg.trim().to_string()).expect("send parsed pkg");
        }
    });

    let expected_open_pkg = pkg_main.to_string_lossy().to_string();
    {
        let mut client = TcpStream::connect(addr).expect("connect to loopback IPC");
        let msg = format!("OPEN:{}\n", expected_open_pkg);
        client.write_all(msg.as_bytes()).expect("write OPEN message");
        client.flush().expect("flush IPC stream");
    }

    let received = rx
        .recv_timeout(Duration::from_secs(2))
        .expect("receive OPEN path from IPC server");
    assert_eq!(received, expected_open_pkg);
    server.join().expect("join IPC thread");
}

/// Simulation 8 (v1.2.0):
/// Icon-Branded Installer Folder (`PackOutputMode::InstallerFolder`), Companion Stub CLI Extraction,
/// Vault 1-Level Subfolder Discovery (`is_installer_folder`), and `convert_package_to_installer_folder` Rescue
#[test]
fn sim_8_v120_installer_folder_companion_stub_and_rescue() {
    let sb = TempSandbox::new("sim8_v120");
    let vault_dir = sb.join("vault");
    let app_src = sb.join("flutter_like_src");
    fs::create_dir_all(&vault_dir).unwrap();
    write_file_bytes(&app_src.join("bin").join("flutter.bat"), b"@echo off\r\necho 3.24\r\n");
    write_file_bytes(&app_src.join("version"), b"3.24.0");

    let fp = AppFootprint {
        app_id: "sim8_app".to_string(),
        app_name: "Sim8App".to_string(),
        version: Some("1.2.0".to_string()),
        icon_base64: None,
        install_location: Some(app_src.to_string_lossy().to_string()),
        runtime_size_bytes: 0,
        memory_items: Vec::new(),
        cache_paths: Vec::new(),
        registry_keys: Vec::new(),
        shortcuts: Vec::new(),
        env_vars: Vec::new(),
        linked_app_ids: Vec::new(),
        total_size_bytes: 0,
        relocation_items: Vec::new(),
        portability: None,
    };

    // 1. Pack directly in PackOutputMode::InstallerFolder
    let requested_out = vault_dir.join("Sim8Bundle");
    let mut pack_cfg = build_default_pack_config("Sim8Bundle", &requested_out, "sim8_app", 6, None);
    pack_cfg.output_mode = Some(PackOutputMode::InstallerFolder);

    let pack_res = pack_bundle_sync(&pack_cfg, &[fp.clone()], None, None)
        .expect("pack_bundle_sync InstallerFolder succeeds");
    let installer_dir = PathBuf::from(
        pack_res
            .installer_dir_path
            .as_deref()
            .expect("installer_dir_path must be populated"),
    );
    let cbx_path = installer_dir.join("Sim8Bundle.clonebox");
    let setup_exe = installer_dir.join("Sim8Bundle-Setup.exe");
    assert!(installer_dir.is_dir());
    assert!(cbx_path.is_file());
    assert!(setup_exe.is_file());
    assert!(installer_dir.join("desktop.ini").is_file());
    assert!(
        !sfx::is_sfx_executable(&setup_exe),
        "Installer folder Setup.exe must stay lightweight without CBXSFX01 trailer"
    );

    // 2. Run Setup.exe in companion .clonebox mode (--verify-only and --target)
    let verify_out = Command::new(&setup_exe)
        .arg("--target")
        .arg(sb.join("verify_unused"))
        .arg("--verify-only")
        .output()
        .expect("run companion Setup.exe --verify-only");
    assert!(
        verify_out.status.success(),
        "Companion Setup.exe --verify-only failed: {}",
        String::from_utf8_lossy(&verify_out.stderr)
    );
    assert!(String::from_utf8_lossy(&verify_out.stdout).contains("CloneBox SFX:"));

    let extract_dir = sb.join("companion_extracted");
    let extract_out = Command::new(&setup_exe)
        .arg("--target")
        .arg(&extract_dir)
        .output()
        .expect("run companion Setup.exe extract");
    assert!(
        extract_out.status.success(),
        "Companion Setup.exe extract failed: {}",
        String::from_utf8_lossy(&extract_out.stderr)
    );
    assert_eq!(
        fs::read_to_string(extract_dir.join("sim8_app").join("runtime").join("version")).unwrap(),
        "3.24.0"
    );

    // 3. Vault discovers the 1-level-deep Installer Folder cleanly
    let vault_list = list_vault_packages_in_dir(&vault_dir);
    assert_eq!(vault_list.len(), 1);
    assert_eq!(vault_list[0].package_name, "Sim8Bundle");
    assert!(vault_list[0].is_installer_folder);
    assert!(vault_list[0].has_sfx_sibling);
    assert!(!vault_list[0].oversize_sfx);

    // 4. Rescue conversion: convert standalone .clonebox into a new Installer Folder without recompressing
    let standalone_cbx = sb.join("StandaloneSource.clonebox");
    let standalone_cfg =
        build_default_pack_config("RescueBundle", &standalone_cbx, "sim8_app", 6, None);
    pack_bundle_sync(&standalone_cfg, &[fp], None, None).expect("pack standalone source");

    let rescue_out_parent = sb.join("rescued_root");
    fs::create_dir_all(&rescue_out_parent).unwrap();
    let rescue_res = convert_package_to_installer_folder_with_job(
        &standalone_cbx.to_string_lossy(),
        Some(&rescue_out_parent.to_string_lossy()),
        None,
        None,
        "sim8-rescue-test",
    )
    .expect("convert_package_to_installer_folder_with_job succeeds");

    let rescued_dir = PathBuf::from(rescue_res.installer_dir_path.expect("rescued installer_dir_path"));
    let rescued_cbx = rescued_dir.join("RescueBundle.clonebox");
    assert!(rescued_dir.join("RescueBundle-Setup.exe").is_file());
    assert!(rescued_cbx.is_file());
    let rescued_verify =
        verify_package_integrity_sync(&rescued_cbx.to_string_lossy(), None, None, None)
            .expect("verify rescued .clonebox");
    assert!(rescued_verify.valid);
    assert!(rescued_verify.failed_blocks.is_empty());
    assert!(rescued_verify.checked_blocks >= 2);

    // 5. Full restore directly from rescued .clonebox
    let restore_target = sb.join("restored_target");
    let mut install_ov = HashMap::new();
    install_ov.insert(
        "sim8_app".to_string(),
        restore_target.to_string_lossy().to_string(),
    );
    let restore_cfg = RestoreConfig {
        package_path: rescued_cbx.to_string_lossy().to_string(),
        password: None,
        mode: RestoreMode::Full,
        selected_app_ids: Vec::new(),
        include_runtime: true,
        selected_memory_subkeys: HashMap::new(),
        include_cache: false,
        heavy_dir_overrides: HashMap::new(),
        install_root_overrides: install_ov,
        memory_dir_overrides: HashMap::new(),
        link_relocated_paths: true,
        conflict_policy: ConflictPolicy::OverwriteWithBackup,
        update_env: false,
        rebuild_shortcuts: false,
        run_health_checks: false,
        app_layer_selections: HashMap::new(),
        turbo_mode: true,
        archive_cleanup_mode: ArchiveCleanupMode::Keep,
        create_system_restore_point: false,
        backup_env_before_restore: false,
        apply_os_contracts: false,
    };
    let restore_res = restore_bundle_sync(&restore_cfg, None, None).expect("restore rescued folder");
    assert!(restore_res.success);
    assert_eq!(
        fs::read_to_string(restore_target.join("version")).unwrap(),
        "3.24.0"
    );
}

/// Simulation 9 (v2.0.0):
/// OS Contracts (SDK version picking + token expansion + manifest round-trip),
/// Browser Profiles (Firefox Portable NSS vs Chromium App-Bound v20 verification),
/// Sparse 64 KiB inner-alignment + ArchiveCleanupMode::DeleteAfterSuccess / StreamingReclaim safety,
/// and Safety Net (Clean Purge Shield, PATH dedupe/merge, `.reg` v5.00 export).
#[test]
fn sim_9_v200_contracts_browsers_sparse_and_purge_shield() {
    let sb = TempSandbox::new("sim9_v200");

    // 1. OS Contracts: dynamic Win10 SDK version picking (ignoring incomplete dirs) + round-trip
    let kits_root = sb.join("Windows Kits").join("10");
    write_file_bytes(
        &kits_root.join("Lib").join("10.0.19041.0").join("um").join("x64").join("kernel32.lib"),
        b"old-sdk",
    );
    write_file_bytes(
        &kits_root.join("Lib").join("10.0.22621.0").join("um").join("x64").join("kernel32.lib"),
        b"latest-valid-sdk",
    );
    fs::create_dir_all(kits_root.join("Lib").join("10.0.26100.0")).unwrap(); // incomplete: no kernel32.lib
    write_file_bytes(
        &kits_root.join("Lib").join("preview-bad").join("um").join("x64").join("kernel32.lib"),
        b"non-numeric",
    );

    assert_eq!(
        detect_latest_win10_sdk_version(&kits_root),
        Some(("10.0.22621.0".to_string(), "10.0.22621".to_string()))
    );
    assert_eq!(
        expand_contract_tokens(
            "ProductVersion={{LATEST_WIN10_SDK_VERSION}}",
            Some(&kits_root)
        ),
        "ProductVersion=10.0.22621"
    );

    let contracts = build_default_contracts_for_recipes(
        &["visual_studio".to_string(), "rust_cargo".to_string()],
        &HashMap::new(),
    );
    assert!(contracts
        .iter()
        .any(|c| matches!(c, OsContract::ComRegister { arch, .. } if arch == "x64")));
    assert!(contracts
        .iter()
        .any(|c| matches!(c, OsContract::ComRegister { arch, .. } if arch == "x86")));
    assert!(contracts
        .iter()
        .any(|c| matches!(c, OsContract::RegistryDualWrite { subkey_path, .. } if subkey_path.contains("Windows Kits\\Installed Roots"))));
    assert!(contracts
        .iter()
        .any(|c| matches!(c, OsContract::RuntimePrereqCheck { runtime_id, .. } if runtime_id == "vc_redist_x64")));

    // Round-trip os_contracts through serde_json
    let contracts_json = serde_json::to_string(&contracts).expect("serialize os_contracts");
    let contracts_back: Vec<OsContract> =
        serde_json::from_str(&contracts_json).expect("deserialize os_contracts");
    assert_eq!(contracts_back.len(), contracts.len());

    // 2. Browser Profiles: Firefox Portable NSS vs Chromium App-Bound v20
    let ff_root = sb.join("mock_firefox");
    let ff_prof = ff_root.join("Profiles").join("work.default");
    write_file_bytes(
        &ff_root.join("profiles.ini"),
        b"[Profile0]\r\nName=Work\r\nIsRelative=1\r\nPath=Profiles/work.default\r\nDefault=1\r\n",
    );
    write_file_bytes(&ff_prof.join("key4.db"), b"nss-key-db");
    write_file_bytes(&ff_prof.join("logins.json"), b"{}");
    write_file_bytes(&ff_prof.join("cookies.sqlite"), b"sqlite");
    write_file_bytes(&ff_prof.join("places.sqlite"), b"places");
    write_file_bytes(&ff_prof.join("extensions.json"), b"{}");
    write_file_bytes(
        &ff_prof.join("signedInUser.json"),
        br#"{"accountData":{"email":"alice@example.org"}}"#,
    );

    let ff_disc = parse_firefox_profiles(&ff_root);
    assert_eq!(ff_disc.credential_mode, BrowserCredentialMode::FirefoxPortableNss);
    assert_eq!(ff_disc.profiles.len(), 1);
    assert_eq!(
        ff_disc.profiles[0].account_email.as_deref(),
        Some("alice@example.org")
    );
    let ff_verify_new_pc =
        verify_restored_browser_profiles(&ff_disc.profiles, &[ff_root.clone()], false);
    assert_eq!(ff_verify_new_pc.len(), 1);
    assert_eq!(
        ff_verify_new_pc[0].status,
        BrowserProfileVerificationStatus::PortableReady
    );

    let chrome_root = sb.join("mock_chrome");
    let chrome_prof = chrome_root.join("Default");
    write_file_bytes(
        &chrome_root.join("Local State"),
        br#"{
            "os_crypt": {
                "encrypted_key": "RFBBUEk=",
                "app_bound_encrypted_key": "QVBQQg=="
            },
            "profile": {
                "info_cache": {
                    "Default": { "name": "Personal", "user_name": "bob@gmail.com" }
                }
            }
        }"#,
    );
    write_file_bytes(&chrome_prof.join("Bookmarks"), b"{}");
    write_file_bytes(&chrome_prof.join("Login Data"), b"sqlite-login");
    write_file_bytes(&chrome_prof.join("Network").join("Cookies"), b"sqlite-cookies");

    let chrome_disc = parse_chromium_profiles(BrowserFamily::Chrome, &chrome_root);
    assert_eq!(
        chrome_disc.credential_mode,
        BrowserCredentialMode::ChromiumAppBoundV20
    );
    assert_eq!(chrome_disc.profiles.len(), 1);

    let chrome_same_pc =
        verify_restored_browser_profiles(&chrome_disc.profiles, &[chrome_root.clone()], true);
    assert_eq!(
        chrome_same_pc[0].status,
        BrowserProfileVerificationStatus::SameMachineReady
    );
    let chrome_new_pc =
        verify_restored_browser_profiles(&chrome_disc.profiles, &[chrome_root.clone()], false);
    assert_eq!(
        chrome_new_pc[0].status,
        BrowserProfileVerificationStatus::ReloginRequired
    );

    // 3. Sparse 64 KiB inner alignment + ArchiveCleanupMode::DeleteAfterSuccess + StreamingReclaim guard
    assert_eq!(align_sparse_hole_inner(0, SPARSE_BLOCK_ALIGN - 1), None);
    let (a_start, a_len) =
        align_sparse_hole_inner(123, SPARSE_BLOCK_ALIGN * 2 + 500).expect("inner aligned hole");
    assert!(a_start >= 123);
    assert!(a_start + a_len <= 123 + SPARSE_BLOCK_ALIGN * 2 + 500);
    assert_eq!(a_start % SPARSE_BLOCK_ALIGN, 0);
    assert_eq!(a_len % SPARSE_BLOCK_ALIGN, 0);

    let src_dir = sb.join("cleanup_src");
    write_file_bytes(&src_dir.join("app.dat"), &vec![0x5A; 2048]);
    let fp = AppFootprint {
        app_id: "sim9_cleanup".to_string(),
        app_name: "Sim9Cleanup".to_string(),
        version: Some("2.0.0".to_string()),
        icon_base64: None,
        install_location: Some(src_dir.to_string_lossy().to_string()),
        runtime_size_bytes: 0,
        memory_items: Vec::new(),
        cache_paths: Vec::new(),
        registry_keys: Vec::new(),
        shortcuts: Vec::new(),
        env_vars: Vec::new(),
        linked_app_ids: Vec::new(),
        total_size_bytes: 0,
        relocation_items: Vec::new(),
        portability: None,
    };
    let pkg_path = sb.join("sim9_cleanup.clonebox");
    let pack_cfg = build_default_pack_config("Sim9Cleanup", &pkg_path, "sim9_cleanup", 6, None);
    pack_bundle_sync(&pack_cfg, &[fp], None, None).expect("pack sim9 cleanup bundle");
    let pkg_size_before = fs::metadata(&pkg_path).expect("pkg metadata").len();
    assert!(pkg_size_before > 0);

    let insp = inspect_package_sync(&pkg_path.to_string_lossy(), None).expect("inspect sim9");
    let mut manifest = insp.manifest.expect("manifest present");
    manifest.os_contracts = contracts.clone();
    let manifest_json =
        serde_json::to_string(&manifest).expect("serialize manifest with os_contracts");
    let manifest_roundtrip: clonebox_lib::models::PackageManifest =
        serde_json::from_str(&manifest_json).expect("deserialize manifest with os_contracts");
    assert_eq!(manifest_roundtrip.os_contracts.len(), contracts.len());

    let target_dir = sb.join("cleanup_target");
    let mut install_ov = HashMap::new();
    install_ov.insert(
        "sim9_cleanup".to_string(),
        target_dir.to_string_lossy().to_string(),
    );
    let del_cfg = RestoreConfig {
        package_path: pkg_path.to_string_lossy().to_string(),
        password: None,
        mode: RestoreMode::Full,
        selected_app_ids: Vec::new(),
        include_runtime: true,
        selected_memory_subkeys: HashMap::new(),
        include_cache: false,
        heavy_dir_overrides: HashMap::new(),
        install_root_overrides: install_ov,
        memory_dir_overrides: HashMap::new(),
        link_relocated_paths: false,
        conflict_policy: ConflictPolicy::OverwriteWithBackup,
        update_env: false,
        rebuild_shortcuts: false,
        run_health_checks: false,
        app_layer_selections: HashMap::new(),
        turbo_mode: true,
        archive_cleanup_mode: ArchiveCleanupMode::DeleteAfterSuccess,
        create_system_restore_point: false,
        backup_env_before_restore: false,
        apply_os_contracts: false,
    };
    let del_res = restore_bundle_sync(&del_cfg, None, None).expect("restore DeleteAfterSuccess");
    assert!(del_res.success);
    assert!(del_res.archive_deleted);
    assert!(del_res.reclaimed_bytes >= pkg_size_before);
    assert!(!pkg_path.exists());
    assert!(target_dir.join("app.dat").is_file());

    // Confirm StreamingReclaim fails gracefully on non-existent archive
    let missing_stream_cfg = RestoreConfig {
        package_path: sb.join("does_not_exist.clonebox").to_string_lossy().to_string(),
        archive_cleanup_mode: ArchiveCleanupMode::StreamingReclaim,
        ..del_cfg
    };
    assert!(restore_bundle_sync(&missing_stream_cfg, None, None).is_err());

    // 4. Safety Net: Clean Purge Shield, PATH dedupe/merge, and valid `.reg` v5.00 export
    assert!(!is_safe_delete_root(Path::new(r"C:\Program Files")));
    assert!(!is_safe_delete_root(Path::new(r"C:\Windows\System32")));
    assert!(is_safe_delete_root(Path::new(r"D:\Apps\CustomTool")));

    let protected_cases = [
        (
            "Microsoft Edge WebView2 Runtime",
            "Microsoft Corporation",
            "",
            SystemProtectionReason::CriticalRuntime,
        ),
        (
            "Microsoft Visual C++ 2015-2022 Redistributable (x64)",
            "Microsoft Corporation",
            "",
            SystemProtectionReason::CriticalRuntime,
        ),
        (
            "NVIDIA Graphics Driver",
            "NVIDIA Corporation",
            r"C:\Program Files\NVIDIA Corporation\Display",
            SystemProtectionReason::HardwareDriver,
        ),
        (
            "CloneBox",
            "CloneBox Team",
            r"C:\Program Files\CloneBox",
            SystemProtectionReason::SelfCloneBox,
        ),
    ];
    let data_dir = sb.join("safety_data_dir");
    for (name, publisher, loc, expected_reason) in protected_cases {
        let verdict = is_system_protected_app(name, publisher, loc, "", None, false, None);
        assert!(verdict.protected && verdict.hide_from_purge && verdict.block_manual_purge);
        assert!(verdict.reasons.contains(&expected_reason));

        let purge_err = purge_app_sync_in_data_dir(
            &PurgeConfig {
                app_id: name.to_string(),
                install_location: if loc.is_empty() {
                    None
                } else {
                    Some(loc.to_string())
                },
                memory_paths: Vec::new(),
                cache_paths: Vec::new(),
                registry_keys: Vec::new(),
                env_var_names: Vec::new(),
                create_backup_snapshot: false,
                backup_output_dir: None,
                use_vault_backup: false,
            },
            &data_dir,
        )
        .expect_err("purge shield must block protected app");
        assert!(purge_err.contains("[SYSTEM_PROTECTED_APP]"));
    }

    let unsafe_root_err = purge_app_sync_in_data_dir(
        &PurgeConfig {
            app_id: "normal_app".to_string(),
            install_location: Some(r"C:\Program Files".to_string()),
            memory_paths: Vec::new(),
            cache_paths: Vec::new(),
            registry_keys: Vec::new(),
            env_var_names: Vec::new(),
            create_backup_snapshot: false,
            backup_output_dir: None,
            use_vault_backup: false,
        },
        &data_dir,
    )
    .expect_err("purge shield must block unsafe root");
    assert!(unsafe_root_err.contains("[SYSTEM_PROTECTED_APP]"));
    assert!(unsafe_root_err.contains("[UNSAFE_DELETE_ROOT]"));

    let deduped =
        deduplicate_and_sanitize_path(r#" "C:\Tools" ; ; c:/tools\ ; D:\SDK\bin "#, 2048);
    assert_eq!(deduped, r"C:\Tools;D:\SDK\bin");
    let merged = merge_path_lists(r"C:\Windows\System32;C:\Tools", r"c:\tools\;E:\Cargo\bin");
    assert_eq!(merged, r"C:\Windows\System32;C:\Tools;E:\Cargo\bin");

    let mut user_env = std::collections::BTreeMap::new();
    user_env.insert("CARGO_HOME".to_string(), r"D:\Rust\cargo".to_string());
    let mut sys_env = std::collections::BTreeMap::new();
    sys_env.insert("JAVA_HOME".to_string(), r"C:\Program Files\Java".to_string());
    let reg_text = format_env_reg_export(&user_env, &sys_env);
    assert!(reg_text.starts_with("Windows Registry Editor Version 5.00\r\n\r\n"));
    assert!(reg_text.contains("[HKEY_CURRENT_USER\\Environment]\r\n"));
    assert!(reg_text.contains(r#""CARGO_HOME"="D:\\Rust\\cargo""#));
    assert!(reg_text.contains(
        "[HKEY_LOCAL_MACHINE\\SYSTEM\\CurrentControlSet\\Control\\Session Manager\\Environment]\r\n"
    ));

    // 5. Single-file memory item (.gitconfig) packs & restores as a FILE, never a directory
    let sf_src_home = sb.join("single_file_src_home");
    fs::create_dir_all(&sf_src_home).unwrap();
    let gitconfig_file = sf_src_home.join(".gitconfig");
    fs::write(&gitconfig_file, b"[user]\n\tname = Ammar\n").unwrap();

    let sf_fp = AppFootprint {
        app_id: "git_cli_sf".to_string(),
        app_name: "Git CLI".to_string(),
        version: Some("2.45.0".to_string()),
        icon_base64: None,
        install_location: None,
        runtime_size_bytes: 0,
        memory_items: vec![MemorySubItem {
            subkey: "gitconfig".to_string(),
            label: "Global .gitconfig".to_string(),
            path: gitconfig_file.to_string_lossy().to_string(),
            size_bytes: 28,
            selected_by_default: true,
            confidence: None,
            reason: None,
        }],
        cache_paths: Vec::new(),
        registry_keys: Vec::new(),
        shortcuts: Vec::new(),
        env_vars: Vec::new(),
        linked_app_ids: Vec::new(),
        total_size_bytes: 28,
        relocation_items: Vec::new(),
        portability: None,
    };
    let sf_pkg = sb.join("single_file.clonebox");
    let sf_pack_cfg = build_default_pack_config("SingleFile", &sf_pkg, "git_cli_sf", 3, None);
    pack_bundle_sync(&sf_pack_cfg, &[sf_fp], None, None).expect("pack single-file memory item");

    // Delete original file and restore into the same path
    fs::remove_file(&gitconfig_file).unwrap();
    let sf_restore_cfg = RestoreConfig {
        package_path: sf_pkg.to_string_lossy().to_string(),
        password: None,
        mode: RestoreMode::MemoryOnly,
        selected_app_ids: vec!["git_cli_sf".to_string()],
        include_runtime: false,
        selected_memory_subkeys: HashMap::new(),
        include_cache: false,
        heavy_dir_overrides: HashMap::new(),
        install_root_overrides: HashMap::new(),
        memory_dir_overrides: HashMap::new(),
        link_relocated_paths: false,
        conflict_policy: ConflictPolicy::OverwriteWithBackup,
        update_env: false,
        rebuild_shortcuts: false,
        run_health_checks: false,
        app_layer_selections: HashMap::new(),
        turbo_mode: false,
        archive_cleanup_mode: ArchiveCleanupMode::Keep,
        create_system_restore_point: false,
        backup_env_before_restore: false,
        apply_os_contracts: false,
    };
    let sf_res = restore_bundle_sync(&sf_restore_cfg, None, None).expect("restore single-file");
    assert!(sf_res.success);
    assert!(
        gitconfig_file.is_file() && !gitconfig_file.is_dir(),
        ".gitconfig must be restored as a FILE, not a directory!"
    );
    assert!(fs::read_to_string(&gitconfig_file).unwrap().contains("name = Ammar"));
}
