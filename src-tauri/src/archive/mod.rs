pub mod format;
pub mod packer;
pub mod restorer;
pub mod sfx;
pub mod tokens;
pub mod verifier;

use crate::discovery::{inspect_app_footprint_sync, scan_dev_stacks_sync, scan_installed_apps_sync};
use crate::models::{
    HealthCheckItem, HealthCheckResult, JobRegistry, PackConfig, PackResult, PackageInspection,
    PreflightReport, RestoreConfig, RestoreResult, VerifyPackageResult,
};
use std::collections::HashSet;

pub use packer::pack_bundle_sync;
pub use restorer::{health_check_stack_sync, preflight_restore_sync, restore_bundle_sync};
pub use sfx::export_sfx_exe_sync;
pub use verifier::{inspect_package_sync, verify_package_integrity_sync};

struct JobGuard {
    jobs: JobRegistry,
    job_id: String,
}

impl Drop for JobGuard {
    fn drop(&mut self) {
        self.jobs.finish(&self.job_id);
    }
}

fn expand_linked_app_ids(initial_ids: &[String], include_linked: bool) -> Vec<String> {
    if !include_linked {
        return initial_ids.to_vec();
    }

    let apps = scan_installed_apps_sync();
    let stacks = scan_dev_stacks_sync();
    let mut visited: HashSet<String> = HashSet::new();
    let mut ordered: Vec<String> = Vec::new();
    let mut queue: std::collections::VecDeque<String> = initial_ids.iter().cloned().collect();

    while let Some(id) = queue.pop_front() {
        if !visited.insert(id.clone()) {
            continue;
        }
        ordered.push(id.clone());

        if let Some(app) = apps.iter().find(|a| a.id == id) {
            for linked in &app.linked_app_ids {
                if !visited.contains(linked) {
                    queue.push_back(linked.clone());
                }
            }
        }
        if let Some(stack) = stacks.iter().find(|s| s.id == id) {
            for linked in &stack.linked_stack_ids {
                if !visited.contains(linked) {
                    queue.push_back(linked.clone());
                }
            }
        }
    }

    ordered
}

#[tauri::command]
pub async fn pack_bundle(
    app: tauri::AppHandle,
    jobs: tauri::State<'_, JobRegistry>,
    config: PackConfig,
) -> Result<PackResult, String> {
    let job_id = format!("pack-{}", uuid::Uuid::new_v4());
    let cancel_flag = jobs.register(&job_id);
    let jobs_cloned = jobs.inner().clone();
    let job_id_cloned = job_id.clone();

    tauri::async_runtime::spawn_blocking(move || {
        let _guard = JobGuard {
            jobs: jobs_cloned,
            job_id: job_id_cloned.clone(),
        };
        let expanded_ids =
            expand_linked_app_ids(&config.app_ids, config.include_linked_components);
        let footprints = if expanded_ids.is_empty() {
            Vec::new()
        } else {
            inspect_app_footprint_sync(&expanded_ids)
        };
        packer::pack_bundle_with_job(
            &config,
            &footprints,
            Some(&app),
            Some(&cancel_flag),
            &job_id_cloned,
        )
    })
    .await
    .map_err(|e| format!("Pack task panicked: {}", e))?
}

#[tauri::command]
pub async fn inspect_package(
    path: String,
    password: Option<String>,
) -> Result<PackageInspection, String> {
    tauri::async_runtime::spawn_blocking(move || {
        inspect_package_sync(&path, password.as_deref())
    })
    .await
    .map_err(|e| format!("Inspect task panicked: {}", e))?
}

#[tauri::command]
pub async fn verify_package_integrity(
    app: tauri::AppHandle,
    jobs: tauri::State<'_, JobRegistry>,
    path: String,
    password: Option<String>,
) -> Result<VerifyPackageResult, String> {
    let job_id = format!("verify-{}", uuid::Uuid::new_v4());
    let cancel_flag = jobs.register(&job_id);
    let jobs_cloned = jobs.inner().clone();
    let job_id_cloned = job_id.clone();

    tauri::async_runtime::spawn_blocking(move || {
        let _guard = JobGuard {
            jobs: jobs_cloned,
            job_id: job_id_cloned.clone(),
        };
        verifier::verify_package_integrity_with_job(
            &path,
            password.as_deref(),
            Some(&app),
            Some(&cancel_flag),
            &job_id_cloned,
        )
    })
    .await
    .map_err(|e| format!("Verify task panicked: {}", e))?
}

#[tauri::command]
pub async fn export_sfx_exe(
    app: tauri::AppHandle,
    jobs: tauri::State<'_, JobRegistry>,
    package_path: String,
    output_exe_path: String,
) -> Result<String, String> {
    let job_id = format!("sfx-{}", uuid::Uuid::new_v4());
    let cancel_flag = jobs.register(&job_id);
    let jobs_cloned = jobs.inner().clone();
    let job_id_cloned = job_id.clone();

    tauri::async_runtime::spawn_blocking(move || {
        let _guard = JobGuard {
            jobs: jobs_cloned,
            job_id: job_id_cloned.clone(),
        };
        let stub = sfx::find_sfx_stub_exe()?;
        sfx::export_sfx_exe_with_stub(
            &stub,
            &package_path,
            &output_exe_path,
            Some(&app),
            Some(&cancel_flag),
            &job_id_cloned,
        )
    })
    .await
    .map_err(|e| format!("SFX export task panicked: {}", e))?
}

#[tauri::command]
pub async fn preflight_restore(config: RestoreConfig) -> Result<PreflightReport, String> {
    let cfg_clone = config.clone();
    let mut report =
        tauri::async_runtime::spawn_blocking(move || preflight_restore_sync(&cfg_clone))
            .await
            .map_err(|e| format!("Preflight task panicked: {}", e))??;

    if let Ok(insp) = inspect_package_sync(&config.package_path, config.password.as_deref()) {
        if let Some(ref manifest) = insp.manifest {
            let paths = restorer::collect_preflight_target_paths(&config, manifest);
            if !paths.is_empty() {
                if let Ok(locks) = crate::process_guard::check_locking_processes(paths).await {
                    if !locks.is_empty() {
                        report.warnings.push(format!(
                            "{} running process(es) may lock target files during restore",
                            locks.len()
                        ));
                    }
                    report.locking_processes = locks;
                }
            }
        }
    }

    Ok(report)
}

#[tauri::command]
pub async fn restore_bundle(
    app: tauri::AppHandle,
    jobs: tauri::State<'_, JobRegistry>,
    config: RestoreConfig,
) -> Result<RestoreResult, String> {
    let job_id = format!("restore-{}", uuid::Uuid::new_v4());
    let cancel_flag = jobs.register(&job_id);
    let jobs_cloned = jobs.inner().clone();
    let job_id_cloned = job_id.clone();

    tauri::async_runtime::spawn_blocking(move || {
        let _guard = JobGuard {
            jobs: jobs_cloned,
            job_id: job_id_cloned.clone(),
        };
        restorer::restore_bundle_with_hook(
            &config,
            Some(&app),
            Some(&cancel_flag),
            &job_id_cloned,
            None,
        )
    })
    .await
    .map_err(|e| format!("Restore task panicked: {}", e))?
}

#[tauri::command]
pub async fn health_check_stack(
    checks: Vec<HealthCheckItem>,
) -> Result<Vec<HealthCheckResult>, String> {
    tauri::async_runtime::spawn_blocking(move || Ok(health_check_stack_sync(&checks)))
        .await
        .map_err(|e| format!("Health check task panicked: {}", e))?
}

#[tauri::command]
pub fn cancel_job(jobs: tauri::State<'_, JobRegistry>, job_id: String) -> Result<bool, String> {
    Ok(jobs.cancel(&job_id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{
        AppFootprint, ConflictPolicy, HeavyDirInfo, MemorySubItem, RelocationSafety, RestoreMode,
    };
    use std::collections::HashMap;
    use std::fs::{self, File};
    use std::io::Write;
    use std::path::{Path, PathBuf};
    use std::time::{Duration, UNIX_EPOCH};

    struct TempDirGuard(PathBuf);
    impl TempDirGuard {
        fn new(name: &str) -> Self {
            let p = std::env::temp_dir().join(format!(
                "clonebox_arch_test_{}_{}",
                name,
                uuid::Uuid::new_v4()
            ));
            fs::create_dir_all(&p).unwrap();
            Self(p)
        }
    }
    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn build_sample_footprint(src_root: &Path) -> AppFootprint {
        let install_dir = src_root.join("install");
        let mem_dir = src_root.join("memory_settings");
        let cache_dir = src_root.join("cache_pub");
        fs::create_dir_all(&install_dir).unwrap();
        fs::create_dir_all(&mem_dir).unwrap();
        fs::create_dir_all(&cache_dir).unwrap();

        fs::write(install_dir.join("app.bin"), b"BINARY_EXE_STUB").unwrap();
        fs::write(install_dir.join("junk.tmp"), b"IGNORE_ME").unwrap();
        let crashpad = install_dir.join("Crashpad");
        fs::create_dir_all(&crashpad).unwrap();
        fs::write(crashpad.join("dump.dmp"), b"CRASH_DATA").unwrap();

        let cfg_content = format!(
            "{{\"cache\":\"{}\",\"env\":\"prod\"}}",
            cache_dir.to_string_lossy().replace('\\', "\\\\")
        );
        fs::write(mem_dir.join("settings.json"), cfg_content).unwrap();

        let old_file = cache_dir.join("pkg_old.dat");
        let mut f = File::create(&old_file).unwrap();
        f.write_all(b"OLD_ARCHIVE_BYTES").unwrap();
        let _ = f.set_modified(UNIX_EPOCH + Duration::from_secs(1_700_000_000));

        let new_file = cache_dir.join("pkg_new.dat");
        let mut f2 = File::create(&new_file).unwrap();
        f2.write_all(b"NEWER_IN_ARCHIVE").unwrap();
        let _ = f2.set_modified(UNIX_EPOCH + Duration::from_secs(1_700_001_000));

        AppFootprint {
            app_id: "sample_app".to_string(),
            app_name: "Sample App".to_string(),
            version: Some("1.0.0".to_string()),
            icon_base64: None,
            install_location: Some(install_dir.to_string_lossy().to_string()),
            runtime_size_bytes: 15,
            memory_items: vec![MemorySubItem {
                subkey: "settings".to_string(),
                label: "Settings".to_string(),
                path: mem_dir.to_string_lossy().to_string(),
                size_bytes: 64,
                selected_by_default: true,
            }],
            cache_paths: vec![HeavyDirInfo {
                id: "pub_cache".to_string(),
                label: "Pub Cache".to_string(),
                path: cache_dir.to_string_lossy().to_string(),
                size_bytes: 32,
                safety: RelocationSafety::Relocatable,
                env_var_name: Some("PUB_CACHE".to_string()),
                description: None,
            }],
            registry_keys: Vec::new(),
            shortcuts: Vec::new(),
            env_vars: Vec::new(),
            linked_app_ids: Vec::new(),
            total_size_bytes: 111,
            relocation_items: Vec::new(),
        }
    }

    #[test]
    fn pack_inspect_verify_and_restore_encrypted_roundtrip() {
        let tmp = TempDirGuard::new("roundtrip");
        let src_root = tmp.0.join("src");
        let dst_install = tmp.0.join("dst_install");
        let dst_cache = tmp.0.join("dst_cache");
        let pkg_path = tmp.0.join("bundle.clonebox");

        let fp = build_sample_footprint(&src_root);
        let pack_cfg = PackConfig {
            package_name: "TestBundle".to_string(),
            output_path: pkg_path.to_string_lossy().to_string(),
            app_ids: vec![fp.app_id.clone()],
            extra_paths: Vec::new(),
            extra_registry_keys: Vec::new(),
            extra_env_vars: Vec::new(),
            include_runtime: true,
            selected_memory_subkeys: HashMap::new(),
            include_cache: true,
            include_linked_components: false,
            compression_level: 12, // brotli
            password: Some("StrongPass!42".to_string()),
            export_sfx_exe: false,
            exclusion_globs: vec!["*.tmp".to_string(), "**/Crashpad/**".to_string()],
            include_runtime_snapshot: false,
        };

        let pack_res = pack_bundle_sync(&pack_cfg, &[fp], None, None).expect("pack succeeds");
        assert!(pack_res.encrypted);
        assert!(pkg_path.is_file());

        // Inspect without password -> requiresPassword = true, blocks visible
        let no_pw = inspect_package_sync(&pack_cfg.output_path, None).expect("inspect no pw");
        assert!(no_pw.encrypted);
        assert!(no_pw.requires_password);
        assert!(no_pw.manifest.is_none());
        assert!(!no_pw.blocks.is_empty());

        // Inspect with wrong password -> error
        assert!(inspect_package_sync(&pack_cfg.output_path, Some("wrong")).is_err());

        // Inspect with right password
        let ok_insp =
            inspect_package_sync(&pack_cfg.output_path, Some("StrongPass!42")).expect("inspect ok");
        assert!(!ok_insp.requires_password);
        assert_eq!(ok_insp.manifest.unwrap().package_name, "TestBundle");

        // Verify integrity
        let verify_res =
            verify_package_integrity_sync(&pack_cfg.output_path, Some("StrongPass!42"), None, None)
                .expect("verify ok");
        assert!(verify_res.valid);
        assert!(verify_res.failed_blocks.is_empty());

        // Restore with overrides (also verify junk exclusions were omitted)
        let mut install_ov = HashMap::new();
        install_ov.insert("sample_app".to_string(), dst_install.to_string_lossy().to_string());
        let mut heavy_ov = HashMap::new();
        heavy_ov.insert("pub_cache".to_string(), dst_cache.to_string_lossy().to_string());

        let restore_cfg = RestoreConfig {
            package_path: pack_cfg.output_path.clone(),
            password: Some("StrongPass!42".to_string()),
            mode: RestoreMode::Full,
            selected_app_ids: vec!["sample_app".to_string()],
            include_runtime: true,
            selected_memory_subkeys: HashMap::new(),
            include_cache: true,
            heavy_dir_overrides: heavy_ov,
            install_root_overrides: install_ov,
            conflict_policy: ConflictPolicy::OverwriteWithBackup,
            update_env: false,
            rebuild_shortcuts: false,
            run_health_checks: false,
        };

        // Mutate original settings.json so we prove restore actually overwrote & remapped it from archive
        fs::write(src_root.join("memory_settings/settings.json"), b"STALE").unwrap();

        let res = restore_bundle_sync(&restore_cfg, None, None).expect("restore succeeds");
        assert!(res.success);
        assert!(!res.rolled_back);
        assert!(dst_install.join("app.bin").is_file());
        assert!(!dst_install.join("junk.tmp").exists());
        assert!(!dst_install.join("Crashpad").exists());

        // Check that settings.json inside memory block had its cache path remapped to dst_cache!
        let mem_settings = fs::read_to_string(src_root.join("memory_settings/settings.json")).unwrap();
        assert!(mem_settings.contains(&dst_cache.to_string_lossy().replace('\\', "\\\\")));
    }

    #[test]
    fn cache_merge_preserves_newer_existing_files() {
        let tmp = TempDirGuard::new("cache_merge");
        let src_root = tmp.0.join("src");
        let dst_cache = tmp.0.join("dst_cache");
        let pkg_path = tmp.0.join("cache.clonebox");

        let fp = build_sample_footprint(&src_root);
        let pack_cfg = PackConfig {
            package_name: "CacheTest".to_string(),
            output_path: pkg_path.to_string_lossy().to_string(),
            app_ids: vec![fp.app_id.clone()],
            extra_paths: Vec::new(),
            extra_registry_keys: Vec::new(),
            extra_env_vars: Vec::new(),
            include_runtime: false,
            selected_memory_subkeys: HashMap::new(),
            include_cache: true,
            include_linked_components: false,
            compression_level: 6,
            password: None,
            export_sfx_exe: false,
            exclusion_globs: Vec::new(),
            include_runtime_snapshot: false,
        };
        pack_bundle_sync(&pack_cfg, &[fp], None, None).unwrap();

        fs::create_dir_all(&dst_cache).unwrap();
        let existing_newer = dst_cache.join("pkg_old.dat");
        {
            let mut f = File::create(&existing_newer).unwrap();
            f.write_all(b"LOCAL_MUCH_NEWER").unwrap();
            let _ = f.set_modified(UNIX_EPOCH + Duration::from_secs(1_800_000_000));
        }

        let mut heavy_ov = HashMap::new();
        heavy_ov.insert("pub_cache".to_string(), dst_cache.to_string_lossy().to_string());
        let restore_cfg = RestoreConfig {
            package_path: pkg_path.to_string_lossy().to_string(),
            password: None,
            mode: RestoreMode::CacheMerge,
            selected_app_ids: Vec::new(),
            include_runtime: false,
            selected_memory_subkeys: HashMap::new(),
            include_cache: true,
            heavy_dir_overrides: heavy_ov,
            install_root_overrides: HashMap::new(),
            conflict_policy: ConflictPolicy::MergeNewer,
            update_env: false,
            rebuild_shortcuts: false,
            run_health_checks: false,
        };

        let res = restore_bundle_sync(&restore_cfg, None, None).unwrap();
        assert!(res.success);
        // Newer local file must NOT be overwritten
        assert_eq!(fs::read(&existing_newer).unwrap(), b"LOCAL_MUCH_NEWER");
        // Missing file must be extracted
        assert_eq!(
            fs::read(dst_cache.join("pkg_new.dat")).unwrap(),
            b"NEWER_IN_ARCHIVE"
        );
    }

    #[test]
    fn transactional_rollback_reverts_overwritten_and_created_files() {
        let tmp = TempDirGuard::new("rollback");
        let src_root = tmp.0.join("src");
        let dst_install = tmp.0.join("dst_install");
        let dst_cache = tmp.0.join("dst_cache");
        let pkg_path = tmp.0.join("rb.clonebox");

        let fp = build_sample_footprint(&src_root);
        let pack_cfg = PackConfig {
            package_name: "RollbackTest".to_string(),
            output_path: pkg_path.to_string_lossy().to_string(),
            app_ids: vec![fp.app_id.clone()],
            extra_paths: Vec::new(),
            extra_registry_keys: Vec::new(),
            extra_env_vars: Vec::new(),
            include_runtime: true,
            selected_memory_subkeys: HashMap::new(),
            include_cache: true,
            include_linked_components: false,
            compression_level: 3,
            password: None,
            export_sfx_exe: false,
            exclusion_globs: vec!["*.tmp".to_string(), "**/Crashpad/**".to_string()],
            include_runtime_snapshot: false,
        };
        pack_bundle_sync(&pack_cfg, &[fp], None, None).unwrap();

        fs::create_dir_all(&dst_install).unwrap();
        let pre_existing = dst_install.join("app.bin");
        fs::write(&pre_existing, b"ORIGINAL_UNTOUCHED").unwrap();

        let mut install_ov = HashMap::new();
        install_ov.insert("sample_app".to_string(), dst_install.to_string_lossy().to_string());
        let mut heavy_ov = HashMap::new();
        heavy_ov.insert("pub_cache".to_string(), dst_cache.to_string_lossy().to_string());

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
            conflict_policy: ConflictPolicy::OverwriteWithBackup,
            update_env: false,
            rebuild_shortcuts: false,
            run_health_checks: false,
        };

        let hook = || Err("Simulated mid-restore failure".to_string());
        let res = restorer::restore_bundle_with_hook(
            &restore_cfg,
            None,
            None,
            "test-rb",
            Some(&hook),
        )
        .unwrap();

        assert!(!res.success);
        assert!(res.rolled_back);
        assert_eq!(fs::read(&pre_existing).unwrap(), b"ORIGINAL_UNTOUCHED");
        assert!(!dst_cache.join("pkg_new.dat").exists());
    }

    #[test]
    fn sfx_trailer_and_payload_slice_roundtrip() {
        let tmp = TempDirGuard::new("sfx");
        let stub_path = tmp.0.join("fake_stub.exe");
        let src_dir = tmp.0.join("src");
        let pkg_path = tmp.0.join("pkg.clonebox");
        let out_exe = tmp.0.join("bundle.exe");

        fs::write(&stub_path, b"MZ_FAKE_STUB_HEADER_BYTES_0123456789").unwrap();
        fs::create_dir_all(&src_dir).unwrap();
        fs::write(src_dir.join("hello.txt"), b"Hello SFX!").unwrap();

        let pack_cfg = PackConfig {
            package_name: "SfxBundle".to_string(),
            output_path: pkg_path.to_string_lossy().to_string(),
            app_ids: Vec::new(),
            extra_paths: vec![src_dir.to_string_lossy().to_string()],
            extra_registry_keys: Vec::new(),
            extra_env_vars: Vec::new(),
            include_runtime: false,
            selected_memory_subkeys: HashMap::new(),
            include_cache: false,
            include_linked_components: false,
            compression_level: 5,
            password: None,
            export_sfx_exe: false,
            exclusion_globs: Vec::new(),
            include_runtime_snapshot: false,
        };
        pack_bundle_sync(&pack_cfg, &[], None, None).unwrap();

        let created = sfx::export_sfx_exe_with_stub(
            &stub_path,
            &pkg_path.to_string_lossy(),
            &out_exe.to_string_lossy(),
            None,
            None,
            "sfx-test",
        )
        .unwrap();
        assert_eq!(Path::new(&created), out_exe.as_path());

        let mut exe_file = File::open(&out_exe).unwrap();
        let (payload_offset, trailer_offset) = sfx::read_sfx_trailer(&mut exe_file).unwrap();
        assert_eq!(payload_offset, 36);
        assert!(trailer_offset > payload_offset);
    }

    #[test]
    fn real_sfx_stub_verify_and_extract_and_tamper_detection() {
        let tmp = TempDirGuard::new("real_sfx");
        let src_dir = tmp.0.join("src");
        let pkg_path = tmp.0.join("pkg.clonebox");
        let out_exe = tmp.0.join("bundle_sfx.exe");
        let extract_dir = tmp.0.join("extracted");

        fs::create_dir_all(&src_dir).unwrap();
        fs::write(src_dir.join("config.ini"), b"mode=portable\n").unwrap();

        let pack_cfg = PackConfig {
            package_name: "RealSfxBundle".to_string(),
            output_path: pkg_path.to_string_lossy().to_string(),
            app_ids: Vec::new(),
            extra_paths: vec![src_dir.to_string_lossy().to_string()],
            extra_registry_keys: Vec::new(),
            extra_env_vars: Vec::new(),
            include_runtime: false,
            selected_memory_subkeys: HashMap::new(),
            include_cache: false,
            include_linked_components: false,
            compression_level: 6,
            password: Some("SfxPass99".to_string()),
            export_sfx_exe: false,
            exclusion_globs: Vec::new(),
            include_runtime_snapshot: false,
        };
        pack_bundle_sync(&pack_cfg, &[], None, None).unwrap();

        // Preflight check passes for un-overridden extra package
        let preflight = preflight_restore_sync(&RestoreConfig {
            package_path: pkg_path.to_string_lossy().to_string(),
            password: Some("SfxPass99".to_string()),
            mode: RestoreMode::MemoryOnly,
            selected_app_ids: Vec::new(),
            include_runtime: false,
            selected_memory_subkeys: HashMap::new(),
            include_cache: false,
            heavy_dir_overrides: HashMap::new(),
            install_root_overrides: HashMap::new(),
            conflict_policy: ConflictPolicy::OverwriteWithBackup,
            update_env: false,
            rebuild_shortcuts: false,
            run_health_checks: false,
        })
        .expect("preflight ok");
        assert!(preflight.arch_compatible);
        assert!(preflight.can_proceed);

        // Export real SFX executable using compiled clonebox-sfx-stub.exe
        let sfx_out = export_sfx_exe_sync(
            &pkg_path.to_string_lossy(),
            &out_exe.to_string_lossy(),
        )
        .expect("export_sfx_exe_sync ok");
        assert!(Path::new(&sfx_out).is_file());

        let verify_status = std::process::Command::new(&sfx_out)
            .args(["--verify-only", "--password", "SfxPass99"])
            .status()
            .expect("run sfx --verify-only");
        assert!(verify_status.success());

        let extract_status = std::process::Command::new(&sfx_out)
            .args([
                "--target",
                &extract_dir.to_string_lossy(),
                "--password",
                "SfxPass99",
            ])
            .status()
            .expect("run sfx --target");
        assert!(extract_status.success());
        assert_eq!(
            fs::read_to_string(extract_dir.join("extra/memory_extra_paths/config.ini")).unwrap(),
            "mode=portable\n"
        );

        // Tamper a byte inside block 0 and confirm verify_package_integrity_sync fails it
        let insp = inspect_package_sync(&pkg_path.to_string_lossy(), Some("SfxPass99")).unwrap();
        let blk0_offset = insp.blocks[0].offset;
        {
            use std::io::{Read, Seek, SeekFrom, Write};
            let mut f = fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(&pkg_path)
                .unwrap();
            f.seek(SeekFrom::Start(blk0_offset + 2)).unwrap();
            let mut b = [0u8; 1];
            f.read_exact(&mut b).unwrap();
            b[0] ^= 0xFF;
            f.seek(SeekFrom::Start(blk0_offset + 2)).unwrap();
            f.write_all(&b).unwrap();
        }
        let tampered =
            verify_package_integrity_sync(&pkg_path.to_string_lossy(), Some("SfxPass99"), None, None)
                .unwrap();
        assert!(!tampered.valid);
        assert!(!tampered.failed_blocks.is_empty());
    }
}
