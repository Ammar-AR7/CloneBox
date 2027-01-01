pub mod compute;
pub mod contracts;
pub mod editor;
pub mod format;
pub mod packer;
pub mod restorer;
pub mod sfx;
pub mod tokens;
pub mod verifier;

use crate::discovery::{inspect_app_footprint_sync, scan_dev_stacks_sync, scan_installed_apps_sync};
use crate::models::{
    CompressionEstimateReport, CompressionPolicy, CompressionTierEstimate, ComputeBackend,
    ComputeBackendStatus, EditPackageConfig, EditPackageResult, HealthCheckItem, HealthCheckResult,
    JobPriority, JobRegistry, PackConfig, PackResult, PackageInspection, PreflightReport,
    ResourcePlanReport, RestoreConfig, RestoreResult, VerifyPackageResult,
};
use std::collections::HashSet;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

pub use editor::edit_package_bundle_sync;
pub use packer::{convert_package_to_installer_folder_with_job, pack_bundle_sync};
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

pub(crate) fn expand_linked_app_ids(initial_ids: &[String], include_linked: bool) -> Vec<String> {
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

fn sanitize_client_job_id(raw: Option<&str>) -> Option<String> {
    let trimmed = raw?.trim();
    if trimmed.len() < 4 || trimmed.len() > 80 {
        return None;
    }
    if trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        Some(trimmed.to_string())
    } else {
        None
    }
}

#[tauri::command]
pub async fn pack_bundle(
    app: tauri::AppHandle,
    jobs: tauri::State<'_, JobRegistry>,
    config: PackConfig,
) -> Result<PackResult, String> {
    let job_id = sanitize_client_job_id(config.job_id.as_deref())
        .unwrap_or_else(|| format!("pack-{}", uuid::Uuid::new_v4()));
    let jobs_cloned = jobs.inner().clone();
    let job_id_cloned = job_id.clone();

    tauri::async_runtime::spawn_blocking(move || {
        let expanded_ids =
            expand_linked_app_ids(&config.app_ids, config.include_linked_components);
        let footprints = if expanded_ids.is_empty() {
            Vec::new()
        } else {
            inspect_app_footprint_sync(&expanded_ids)
        };
        let raw_est: u64 = footprints
            .iter()
            .map(|fp| {
                let mut sum = 0u64;
                if config.include_runtime {
                    sum = sum.saturating_add(fp.runtime_size_bytes);
                }
                for m in &fp.memory_items {
                    sum = sum.saturating_add(m.size_bytes);
                }
                if config.include_cache {
                    for c in &fp.cache_paths {
                        sum = sum.saturating_add(c.size_bytes);
                    }
                }
                sum
            })
            .sum::<u64>()
            .saturating_add(packer::estimate_extra_paths_raw_bytes(&config.extra_paths));
        let reserved_est = packer::estimate_required_pack_output_bytes(
            config.effective_output_mode(),
            config.compression_level,
            raw_est,
            8 * 1024 * 1024,
        );
        let other_reserved = jobs_cloned
            .reserved_bytes_for_drive(&config.output_path, Some(&job_id_cloned));

        let ctrl = jobs_cloned.register_with_options(
            &job_id_cloned,
            "pack",
            config.priority,
            Some(config.output_path.clone()),
            reserved_est,
            config.max_workers,
        )?;
        ctrl.set_compression(Some(config.compression_level), Some(config.compression_policy));
        let _guard = JobGuard {
            jobs: jobs_cloned.clone(),
            job_id: job_id_cloned.clone(),
        };
        packer::pack_bundle_with_control(
            &config,
            &footprints,
            Some(&app),
            Some(&ctrl),
            &job_id_cloned,
            other_reserved,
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
pub async fn convert_package_to_installer_folder(
    app: tauri::AppHandle,
    jobs: tauri::State<'_, JobRegistry>,
    package_path: String,
    output_dir: Option<String>,
) -> Result<PackResult, String> {
    let job_id = format!("convert-{}", uuid::Uuid::new_v4());
    let cancel_flag = jobs.register(&job_id);
    let jobs_cloned = jobs.inner().clone();
    let job_id_cloned = job_id.clone();

    tauri::async_runtime::spawn_blocking(move || {
        let _guard = JobGuard {
            jobs: jobs_cloned,
            job_id: job_id_cloned.clone(),
        };
        packer::convert_package_to_installer_folder_with_job(
            &package_path,
            output_dir.as_deref(),
            Some(&app),
            Some(&cancel_flag),
            &job_id_cloned,
        )
    })
    .await
    .map_err(|e| format!("Convert to Installer Folder task panicked: {}", e))?
}

#[tauri::command]
pub async fn edit_package_bundle(
    app: tauri::AppHandle,
    jobs: tauri::State<'_, JobRegistry>,
    config: EditPackageConfig,
) -> Result<EditPackageResult, String> {
    let job_id = format!("edit-{}", uuid::Uuid::new_v4());
    let cancel_flag = jobs.register(&job_id);
    let jobs_cloned = jobs.inner().clone();
    let job_id_cloned = job_id.clone();

    tauri::async_runtime::spawn_blocking(move || {
        let _guard = JobGuard {
            jobs: jobs_cloned,
            job_id: job_id_cloned.clone(),
        };
        editor::edit_package_bundle_with_job(
            &config,
            Some(&app),
            Some(&cancel_flag),
            &job_id_cloned,
        )
    })
    .await
    .map_err(|e| format!("Edit package task panicked: {}", e))?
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

#[tauri::command]
pub fn pause_job(jobs: tauri::State<'_, JobRegistry>, job_id: String) -> Result<bool, String> {
    Ok(jobs.pause(&job_id))
}

#[tauri::command]
pub fn resume_job(jobs: tauri::State<'_, JobRegistry>, job_id: String) -> Result<bool, String> {
    Ok(jobs.resume(&job_id))
}

#[tauri::command]
pub fn set_job_priority(
    jobs: tauri::State<'_, JobRegistry>,
    job_id: String,
    priority: JobPriority,
) -> Result<bool, String> {
    Ok(jobs.set_priority(&job_id, priority))
}

#[tauri::command]
pub fn set_job_compression(
    jobs: tauri::State<'_, JobRegistry>,
    job_id: String,
    compression_level: Option<i32>,
    compression_policy: Option<CompressionPolicy>,
) -> Result<bool, String> {
    Ok(jobs.set_compression(&job_id, compression_level, compression_policy))
}

#[tauri::command]
pub fn detect_compute_backends() -> ComputeBackendStatus {
    compute::detect_compute_backends()
}

#[tauri::command]
pub fn get_active_resource_plan(jobs: tauri::State<'_, JobRegistry>) -> ResourcePlanReport {
    jobs.resource_plan()
}

#[tauri::command]
pub async fn auto_repair_os_contracts(
    recipe_ids: Vec<String>,
    custom_contracts: Option<Vec<contracts::OsContract>>,
    kits_root: Option<String>,
) -> Result<contracts::ContractApplyReport, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let custom = custom_contracts.unwrap_or_default();
        let root_path = kits_root
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(std::path::PathBuf::from);
        Ok(contracts::auto_repair_os_contracts(
            &recipe_ids,
            &custom,
            root_path.as_deref(),
        ))
    })
    .await
    .map_err(|e| format!("Auto-repair OS contracts task panicked: {}", e))?
}

#[tauri::command]
pub async fn run_smoke_tests(
    recipe_ids: Vec<String>,
) -> Result<Vec<contracts::SmokeTestCheckResult>, String> {
    tauri::async_runtime::spawn_blocking(move || Ok(contracts::run_real_smoke_tests(&recipe_ids)))
        .await
        .map_err(|e| format!("Smoke tests task panicked: {}", e))?
}

struct CpuCompressionBenchmark {
    cpu_name: String,
    logical_cores: u32,
    cpu_mhz: u32,
    benchmark_ran: bool,
    fast_mbps_1c: f64,
    balanced_mbps_1c: f64,
    ultra_mbps_1c: f64,
}

static CPU_BENCHMARK_CACHE: OnceLock<CpuCompressionBenchmark> = OnceLock::new();

fn detect_cpu_hardware() -> (String, u32, u32) {
    let logical_cores = std::thread::available_parallelism()
        .map(|n| n.get() as u32)
        .unwrap_or(4)
        .max(1);

    #[cfg(target_os = "windows")]
    {
        use winreg::enums::HKEY_LOCAL_MACHINE;
        use winreg::RegKey;

        let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
        if let Ok(key) =
            hklm.open_subkey(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0")
        {
            let raw_name: String = key.get_value("ProcessorNameString").unwrap_or_default();
            let cpu_name = raw_name
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            let cpu_mhz: u32 = key.get_value("~MHz").unwrap_or(0);
            let final_name = if cpu_name.is_empty() {
                std::env::var("PROCESSOR_IDENTIFIER")
                    .unwrap_or_else(|_| format!("{} CPU", std::env::consts::ARCH))
            } else {
                cpu_name
            };
            return (final_name, logical_cores, cpu_mhz);
        }
    }

    let fallback_name = std::env::var("PROCESSOR_IDENTIFIER")
        .unwrap_or_else(|_| format!("{} CPU", std::env::consts::ARCH));
    (fallback_name, logical_cores, 0)
}

fn build_benchmark_sample(size: usize) -> Vec<u8> {
    let mut buf = Vec::with_capacity(size);
    let text_target = size / 2;
    let mut idx = 0u32;
    while buf.len() < text_target {
        let line = format!(
            "{{\"id\":{},\"module\":\"clonebox.runtime.{}\",\"path\":\"C:\\\\Program Files\\\\App\\\\bin\\\\lib_{}.dll\",\"enabled\":true,\"flags\":[1,2,4,8]}}\n",
            idx,
            idx % 17,
            idx % 53
        );
        let remaining = text_target - buf.len();
        let bytes = line.as_bytes();
        buf.extend_from_slice(&bytes[..bytes.len().min(remaining)]);
        idx = idx.wrapping_add(1);
    }

    // Mix realistic binary-like patterns (semi-compressible executable/data sections)
    let mut state: u64 = 0x517cc1b727220a95;
    while buf.len() < size {
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let b = ((state >> 33) & 0xFF) as u8;
        if (buf.len() & 0x1F) < 10 {
            // Periodic structured zeros/headers like PE sections
            buf.push(b & 0x0F);
        } else {
            buf.push(b);
        }
    }
    buf
}

fn get_or_run_cpu_benchmark() -> &'static CpuCompressionBenchmark {
    CPU_BENCHMARK_CACHE.get_or_init(|| {
        let (cpu_name, logical_cores, cpu_mhz) = detect_cpu_hardware();
        let sample = build_benchmark_sample(256 * 1024);

        let t0 = Instant::now();
        let fast_ok = format::compress_payload(&sample, 3).is_ok();
        let fast_secs = t0.elapsed().as_secs_f64().max(0.0002);

        let t1 = Instant::now();
        let bal_ok = format::compress_payload(&sample, 9).is_ok();
        let bal_secs = t1.elapsed().as_secs_f64().max(0.0002);

        let t2 = Instant::now();
        let ultra_ok = format::compress_payload(&sample, 17).is_ok();
        let ultra_secs = t2.elapsed().as_secs_f64().max(0.0002);

        let sample_mb = sample.len() as f64 / (1024.0 * 1024.0);

        let fast_1c = if fast_ok {
            (sample_mb / fast_secs).clamp(8.0, 600.0)
        } else {
            120.0
        };
        let bal_1c = if bal_ok {
            (sample_mb / bal_secs).clamp(4.0, fast_1c * 0.90)
        } else {
            (fast_1c * 0.45).max(8.0)
        };
        let ultra_1c = if ultra_ok {
            (sample_mb / ultra_secs).clamp(1.0, bal_1c * 0.80)
        } else {
            (bal_1c * 0.30).max(2.0)
        };

        CpuCompressionBenchmark {
            cpu_name,
            logical_cores,
            cpu_mhz,
            benchmark_ran: fast_ok && bal_ok && ultra_ok,
            fast_mbps_1c: fast_1c,
            balanced_mbps_1c: bal_1c,
            ultra_mbps_1c: ultra_1c,
        }
    })
}

fn codec_label_for_level(level: u32) -> String {
    if level >= 13 {
        "Zstd + LDM".to_string()
    } else {
        "Zstd".to_string()
    }
}

#[derive(Clone, Copy)]
enum SampleBucket {
    CompressedExt,
    TextLike,
    ExecBin,
    Other,
}

impl SampleBucket {
    fn index(self) -> usize {
        match self {
            SampleBucket::CompressedExt => 0,
            SampleBucket::TextLike => 1,
            SampleBucket::ExecBin => 2,
            SampleBucket::Other => 3,
        }
    }

    fn from_path(path: &std::path::Path) -> Self {
        let name = path.to_string_lossy();
        if format::has_incompressible_extension(&name) {
            return SampleBucket::CompressedExt;
        }
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if matches!(
            ext.as_str(),
            "json"
                | "xml"
                | "yaml"
                | "yml"
                | "toml"
                | "ini"
                | "cfg"
                | "conf"
                | "txt"
                | "log"
                | "md"
                | "csv"
                | "html"
                | "htm"
                | "css"
                | "js"
                | "mjs"
                | "ts"
                | "tsx"
                | "jsx"
                | "py"
                | "rs"
                | "go"
                | "java"
                | "kt"
                | "dart"
                | "cs"
                | "cpp"
                | "c"
                | "h"
                | "sql"
                | "svg"
                | "reg"
        ) {
            SampleBucket::TextLike
        } else if matches!(
            ext.as_str(),
            "exe" | "dll" | "sys" | "pdb" | "so" | "dylib" | "wasm" | "jar" | "class" | "pyc"
        ) {
            SampleBucket::ExecBin
        } else {
            SampleBucket::Other
        }
    }
}

struct SampledProfileData {
    basis_sampled: bool,
    sampled_files: usize,
    sampled_bytes: u64,
    bucket_bytes: [u64; 4],
    bucket_samples: [Vec<(String, Vec<u8>)>; 4],
}

static ESTIMATE_SAMPLE_CACHE: OnceLock<Mutex<Option<(String, Instant, Arc<SampledProfileData>)>>> =
    OnceLock::new();

const ESTIMATE_CACHE_TTL: Duration = Duration::from_secs(90);

fn build_estimate_cache_key(roots: &[std::path::PathBuf], exclusion_globs: &[String]) -> String {
    let mut r: Vec<String> = roots
        .iter()
        .map(|p| p.to_string_lossy().replace('\\', "/").to_ascii_lowercase())
        .collect();
    r.sort();
    r.dedup();
    let mut g: Vec<String> = exclusion_globs
        .iter()
        .map(|s| s.trim().replace('\\', "/").to_ascii_lowercase())
        .collect();
    g.sort();
    g.dedup();
    format!("r:{}|g:{}", r.join(";"), g.join(";"))
}

fn get_or_collect_sampled_profile_data(
    roots: &[std::path::PathBuf],
    exclusion_globs: &[String],
) -> Arc<SampledProfileData> {
    let key = build_estimate_cache_key(roots, exclusion_globs);
    let cache = ESTIMATE_SAMPLE_CACHE.get_or_init(|| Mutex::new(None));
    if let Ok(guard) = cache.lock() {
        if let Some((ref cached_key, ts, ref data)) = *guard {
            if cached_key == &key && ts.elapsed() < ESTIMATE_CACHE_TTL {
                return Arc::clone(data);
            }
        }
    }
    let collected = Arc::new(collect_sampled_profile_data(roots, exclusion_globs));
    if let Ok(mut guard) = cache.lock() {
        *guard = Some((key, Instant::now(), Arc::clone(&collected)));
    }
    collected
}

fn open_sample_file_shared(path: &std::path::Path) -> std::io::Result<std::fs::File> {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::fs::OpenOptionsExt;
        std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0x1 | 0x2 | 0x4)
            .open(path)
    }
    #[cfg(not(target_os = "windows"))]
    {
        std::fs::File::open(path)
    }
}

fn read_representative_slices(path: &std::path::Path, file_len: u64) -> Option<Vec<u8>> {
    use std::io::{Read, Seek, SeekFrom};
    // 5 x 64 KiB = 320 KiB (>= 256 KiB probe & GPU entropy threshold so the
    // estimator triggers the exact same skip/incompressibility logic as real packing).
    const SLICE_LEN: usize = 64 * 1024;
    let mut file = open_sample_file_shared(path).ok()?;
    if file_len == 0 {
        return None;
    }
    if file_len <= (SLICE_LEN * 5) as u64 {
        let mut buf = Vec::with_capacity(file_len as usize);
        file.take(file_len).read_to_end(&mut buf).ok()?;
        return if buf.is_empty() { None } else { Some(buf) };
    }
    let max_start = file_len.saturating_sub(SLICE_LEN as u64);
    let offsets = [0u64, max_start / 4, max_start / 2, (max_start * 3) / 4, max_start];
    let mut combined = Vec::with_capacity(SLICE_LEN * offsets.len());
    for off in offsets {
        if file.seek(SeekFrom::Start(off)).is_err() {
            continue;
        }
        let mut chunk = vec![0u8; SLICE_LEN];
        let mut read_total = 0usize;
        while read_total < SLICE_LEN {
            match file.read(&mut chunk[read_total..]) {
                Ok(0) => break,
                Ok(n) => read_total += n,
                Err(_) => break,
            }
        }
        if read_total > 0 {
            combined.extend_from_slice(&chunk[..read_total]);
        }
    }
    if combined.is_empty() {
        None
    } else {
        Some(combined)
    }
}

fn collect_sampled_profile_data(
    roots: &[std::path::PathBuf],
    exclusion_globs: &[String],
) -> SampledProfileData {
    const MAX_SCAN_ENTRIES: usize = 40_000;
    const MAX_SCAN_TIME: Duration = Duration::from_millis(1_200);
    const MAX_FILES_PER_BUCKET: usize = 24;
    const MAX_LARGEST_PER_BUCKET: usize = 16;
    const MAX_CANDIDATES_PER_BUCKET: usize = 96;
    const MAX_TOTAL_SAMPLE_BYTES: u64 = 8 * 1024 * 1024;
    const SOLID_CHUNK_MAX_BYTES: usize = 4 * 1024 * 1024;

    let compiled: Vec<glob::Pattern> = exclusion_globs
        .iter()
        .filter_map(|g| glob::Pattern::new(&g.trim().replace('\\', "/").to_ascii_lowercase()).ok())
        .collect();

    let mut bucket_bytes = [0u64; 4];
    let mut bucket_candidates: [Vec<(u64, std::path::PathBuf)>; 4] = Default::default();
    let started = Instant::now();
    let mut scanned = 0usize;
    let mut seen_roots = HashSet::new();

    for root in roots {
        if !root.exists() || started.elapsed() >= MAX_SCAN_TIME || scanned >= MAX_SCAN_ENTRIES {
            continue;
        }
        let norm_root = root.to_string_lossy().replace('\\', "/").to_ascii_lowercase();
        if !seen_roots.insert(norm_root) {
            continue;
        }

        let push_file = |p: &std::path::Path,
                         len: u64,
                         seen_idx: usize,
                         bb: &mut [u64; 4],
                         bc: &mut [Vec<(u64, std::path::PathBuf)>; 4]| {
            if len == 0 {
                return;
            }
            let rel_l = p.to_string_lossy().replace('\\', "/").to_ascii_lowercase();
            if compiled.iter().any(|pat| pat.matches(&rel_l)) {
                return;
            }
            let idx = SampleBucket::from_path(p).index();
            bb[idx] = bb[idx].saturating_add(len);
            if bc[idx].len() < MAX_CANDIDATES_PER_BUCKET {
                bc[idx].push((len, p.to_path_buf()));
            } else {
                // Size-biased replacement: keep large assets (.pak/.bin/.dll/.asar)
                // while periodically sampling later files across the directory tree.
                if let Some(min_pos) = bc[idx]
                    .iter()
                    .enumerate()
                    .min_by_key(|(_, (sz, _))| *sz)
                    .map(|(i, _)| i)
                {
                    if len > bc[idx][min_pos].0 || (seen_idx & 0x1F) == 0 {
                        bc[idx][min_pos] = (len, p.to_path_buf());
                    }
                }
            }
        };

        if root.is_file() {
            if let Ok(md) = std::fs::symlink_metadata(root) {
                scanned += 1;
                push_file(root, md.len(), scanned, &mut bucket_bytes, &mut bucket_candidates);
            }
        } else {
            for entry in walkdir::WalkDir::new(root)
                .follow_links(false)
                .into_iter()
                .flatten()
            {
                if started.elapsed() >= MAX_SCAN_TIME || scanned >= MAX_SCAN_ENTRIES {
                    break;
                }
                scanned += 1;
                if !entry.file_type().is_file() {
                    continue;
                }
                if let Ok(md) = entry.metadata() {
                    push_file(
                        entry.path(),
                        md.len(),
                        scanned,
                        &mut bucket_bytes,
                        &mut bucket_candidates,
                    );
                }
            }
        }
    }

    let mut bucket_samples: [Vec<(String, Vec<u8>)>; 4] = Default::default();
    let mut sampled_files = 0usize;
    let mut sampled_bytes = 0u64;

    for idx in 0..4 {
        let mut cands = std::mem::take(&mut bucket_candidates[idx]);
        cands.sort_by(|a, b| b.0.cmp(&a.0));

        // Size-stratified selection: take top-16 largest + up to 8 spread across the rest
        let mut picked_indices: Vec<usize> = Vec::with_capacity(MAX_FILES_PER_BUCKET);
        let top_n = cands.len().min(MAX_LARGEST_PER_BUCKET);
        for i in 0..top_n {
            picked_indices.push(i);
        }
        if cands.len() > top_n {
            let rem_slots = MAX_FILES_PER_BUCKET - top_n;
            let rem_len = cands.len() - top_n;
            let take_rem = rem_len.min(rem_slots);
            let step = if take_rem > 1 {
                (rem_len - 1) as f64 / (take_rem - 1) as f64
            } else {
                0.0
            };
            let mut seen_i = HashSet::new();
            for k in 0..take_rem {
                let off = ((k as f64 * step).round() as usize).min(rem_len - 1);
                if seen_i.insert(off) {
                    picked_indices.push(top_n + off);
                }
            }
        }

        let mut solid_buf: Vec<u8> = Vec::new();
        let mut solid_hint = String::new();

        for pos in picked_indices {
            if sampled_bytes >= MAX_TOTAL_SAMPLE_BYTES {
                break;
            }
            let (len, ref p) = cands[pos];
            let Some(buf) = read_representative_slices(p, len) else {
                continue;
            };
            sampled_bytes = sampled_bytes.saturating_add(buf.len() as u64);
            sampled_files += 1;
            let hint = p.to_string_lossy().to_string();

            // Keep CompressedExt files separate so fast_skip/smart_probe_all extension
            // logic mirrors real packing; also isolate high-entropy `Other` files >= 256 KiB.
            // Concatenate compressible/mixed buckets into solid-like chunks (up to 4 MiB)
            // so Zstd + LDM achieves ratios representative of real 16 MiB CBXE blocks.
            let keep_separate = idx == 0
                || (idx == 3
                    && buf.len() >= compute::GPU_HISTOGRAM_MIN_BYTES
                    && format::is_likely_incompressible_smart(&buf));

            if keep_separate {
                bucket_samples[idx].push((hint, buf));
            } else {
                if !solid_buf.is_empty() && solid_buf.len() + buf.len() > SOLID_CHUNK_MAX_BYTES {
                    bucket_samples[idx].push((std::mem::take(&mut solid_hint), std::mem::take(&mut solid_buf)));
                }
                if solid_hint.is_empty() {
                    solid_hint = format!("solid_bucket_{}.bin", idx);
                }
                solid_buf.extend_from_slice(&buf);
            }
        }
        if !solid_buf.is_empty() {
            bucket_samples[idx].push((solid_hint, solid_buf));
        }
    }

    SampledProfileData {
        basis_sampled: sampled_files > 0 && sampled_bytes > 0,
        sampled_files,
        sampled_bytes,
        bucket_bytes,
        bucket_samples,
    }
}

fn measure_sample_ratio_for_policy(
    sampled: &SampledProfileData,
    level: u32,
    policy: CompressionPolicy,
    backend: ComputeBackend,
) -> (f64, f64) {
    let mut weighted_out = 0.0f64;
    let mut weighted_in = 0.0f64;
    let mut incomp_weight = 0.0f64;

    for idx in 0..4 {
        let b_bytes = sampled.bucket_bytes[idx] as f64;
        if b_bytes <= 0.0 {
            continue;
        }
        let samples = &sampled.bucket_samples[idx];
        if samples.is_empty() {
            let fallback_r = match idx {
                0 => match policy {
                    CompressionPolicy::FastSkip => 1.0,
                    _ => 0.985,
                },
                1 => 0.34,
                2 => 0.66,
                _ => 0.80,
            };
            weighted_in += b_bytes;
            weighted_out += b_bytes * fallback_r;
            if idx == 0 {
                incomp_weight += b_bytes;
            }
            continue;
        }

        let mut s_in = 0u64;
        let mut s_out = 0u64;
        let mut s_raw_kept = 0u64;

        for (hint, data) in samples {
            if data.is_empty() {
                continue;
            }
            let gpu_hint = if policy != CompressionPolicy::ForceCompressAll
                && backend != ComputeBackend::Cpu
                && data.len() >= compute::GPU_HISTOGRAM_MIN_BYTES
            {
                Some(compute::analyze_entropy_with_backend(data, backend).likely_incompressible)
            } else {
                None
            };

            let compressed = format::compress_payload_with_policy_and_progress(
                data,
                Some(hint.as_str()),
                level as i32,
                policy,
                gpu_hint,
                &|| false,
                &|| true,
                |_, _| {},
            );
            s_in = s_in.saturating_add(data.len() as u64);
            match compressed {
                Ok(out) => {
                    let is_raw = out.first().copied() == Some(format::CODEC_RAW);
                    let eff_len = out.len().saturating_sub(1) as u64;
                    s_out = s_out.saturating_add(eff_len.min(data.len() as u64));
                    if is_raw || eff_len >= (data.len() as u64 * 98) / 100 {
                        s_raw_kept = s_raw_kept.saturating_add(data.len() as u64);
                    }
                }
                Err(_) => {
                    s_out = s_out.saturating_add(data.len() as u64);
                    s_raw_kept = s_raw_kept.saturating_add(data.len() as u64);
                }
            }
        }

        if s_in > 0 {
            let ratio = (s_out as f64 / s_in as f64).clamp(0.05, 1.0);
            let incomp_frac = (s_raw_kept as f64 / s_in as f64).clamp(0.0, 1.0);
            weighted_in += b_bytes;
            weighted_out += b_bytes * ratio;
            incomp_weight += b_bytes * incomp_frac;
        }
    }

    if weighted_in <= 0.0 {
        return (0.78, 0.25);
    }
    (
        (weighted_out / weighted_in).clamp(0.05, 1.0),
        (incomp_weight / weighted_in).clamp(0.0, 1.0),
    )
}

#[allow(clippy::too_many_arguments)]
fn estimate_tier_for_level(
    bench: &CpuCompressionBenchmark,
    total_bytes: u64,
    runtime_bytes: u64,
    memory_bytes: u64,
    cache_bytes: u64,
    remainder_bytes: u64,
    level: u32,
    encrypted: bool,
    export_sfx: bool,
    policy: CompressionPolicy,
    sampled: Option<&SampledProfileData>,
    backend: ComputeBackend,
) -> (CompressionTierEstimate, f64) {
    let lvl = level.clamp(1, 19);
    let tier = if lvl <= 5 {
        "fast"
    } else if lvl <= 12 {
        "balanced"
    } else {
        "ultra"
    }
    .to_string();

    let (estimated_output_bytes, est_min, est_max, incomp_share) = if total_bytes == 0 {
        (0, 0, 0, 0.0)
    } else if let Some(s) = sampled.filter(|s| s.basis_sampled) {
        let (ratio, incomp) = measure_sample_ratio_for_policy(s, lvl, policy, backend);
        // Add small container/index framing overhead (~0.5%)
        let est = (((total_bytes as f64) * ratio * 1.005).round() as u64).min(total_bytes);
        let spread = if incomp > 0.75 { 0.03 } else { 0.09 };
        let min_b = (((est as f64) * (1.0 - spread)).round() as u64).min(est);
        let max_b = (((est as f64) * (1.0 + spread)).round() as u64).min(total_bytes);
        (est, min_b, max_b, incomp)
    } else {
        // Conservative policy-aware heuristic fallback (never exaggerates savings!)
        let t = ((lvl - 1) as f64 / 18.0).clamp(0.0, 1.0);
        let policy_bias = match policy {
            CompressionPolicy::FastSkip => 0.08,
            CompressionPolicy::SmartProbeAll => 0.02,
            CompressionPolicy::ForceCompressAll => -0.02,
        };
        let runtime_ratio = (0.80 - 0.12 * t + policy_bias).clamp(0.45, 0.99);
        let memory_ratio = (0.48 - 0.08 * t + policy_bias * 0.5).clamp(0.25, 0.95);
        let cache_ratio = (0.72 - 0.10 * t + policy_bias).clamp(0.35, 0.99);
        let rem_ratio = (0.74 - 0.10 * t + policy_bias).clamp(0.35, 0.99);

        let est_out_f = (runtime_bytes as f64 * runtime_ratio)
            + (memory_bytes as f64 * memory_ratio)
            + (cache_bytes as f64 * cache_ratio)
            + (remainder_bytes as f64 * rem_ratio);
        let est = (est_out_f.round() as u64).min(total_bytes);
        let min_b = (((est as f64) * 0.85).round() as u64).min(est);
        let max_b = (((est as f64) * 1.15).round() as u64).min(total_bytes);
        let incomp_h = if policy == CompressionPolicy::FastSkip {
            0.35
        } else {
            0.22
        };
        (est, min_b, max_b, incomp_h)
    };

    let savings_percent = if total_bytes > 0 {
        (((total_bytes.saturating_sub(estimated_output_bytes)) as f64 / total_bytes as f64) * 100.0)
            .round()
            .clamp(0.0, 99.0) as u32
    } else {
        0
    };

    // Interpolate single-core speed across levels 1..=19
    let single_core_mbps = if lvl <= 3 {
        bench.fast_mbps_1c * (1.0 + (3 - lvl) as f64 * 0.08)
    } else if lvl <= 9 {
        let f = (lvl - 3) as f64 / 6.0;
        bench.fast_mbps_1c + (bench.balanced_mbps_1c - bench.fast_mbps_1c) * f
    } else if lvl <= 17 {
        let f = (lvl - 9) as f64 / 8.0;
        let ratio = (bench.ultra_mbps_1c / bench.balanced_mbps_1c.max(0.1)).clamp(0.01, 1.0);
        bench.balanced_mbps_1c * ratio.powf(f)
    } else {
        let extra = (lvl - 17) as f64;
        (bench.ultra_mbps_1c * (1.0 - extra * 0.12)).max(0.3)
    };

    let parallel_scale = if bench.logical_cores <= 1 {
        0.9
    } else {
        ((bench.logical_cores as f64) * 0.78).max(1.0)
    };
    let policy_speed_mult = match policy {
        CompressionPolicy::FastSkip => 1.0 + incomp_share * 1.4,
        CompressionPolicy::SmartProbeAll => 1.0 + incomp_share * 0.9,
        CompressionPolicy::ForceCompressAll => 0.72,
    };
    let io_cap_mbps = if lvl <= 5 {
        1200.0
    } else if lvl <= 12 {
        850.0
    } else {
        450.0
    };
    let mut throughput_mbps = (single_core_mbps * parallel_scale * policy_speed_mult)
        .min(io_cap_mbps)
        .max(0.5);
    if encrypted {
        throughput_mbps = (throughput_mbps / 1.15).max(0.4);
    }

    let estimated_seconds = if total_bytes == 0 {
        0
    } else {
        let total_mb = total_bytes as f64 / (1024.0 * 1024.0);
        let raw_secs = (total_mb / throughput_mbps) + 0.4;
        let sfx_extra = if export_sfx { 1.0 } else { 0.0 };
        (raw_secs + sfx_extra).ceil().max(1.0) as u64
    };

    (
        CompressionTierEstimate {
            tier,
            level: lvl,
            estimated_output_bytes,
            estimated_min_bytes: est_min,
            estimated_max_bytes: est_max,
            savings_percent,
            estimated_seconds,
            throughput_mbps: (throughput_mbps * 10.0).round() / 10.0,
            codec_label: codec_label_for_level(lvl),
        },
        incomp_share,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn estimate_compression_profile_with_options_sync(
    total_bytes: u64,
    runtime_bytes: Option<u64>,
    memory_bytes: Option<u64>,
    cache_bytes: Option<u64>,
    level: u32,
    encrypted: bool,
    export_sfx: Option<bool>,
    compression_policy: CompressionPolicy,
    compute_backend: ComputeBackend,
    sample_roots: &[std::path::PathBuf],
    exclusion_globs: &[String],
) -> CompressionEstimateReport {
    let bench = get_or_run_cpu_benchmark();
    let gpu_status = compute::detect_compute_backends();
    let sfx = export_sfx.unwrap_or(false);

    let sampled = if !sample_roots.is_empty() && total_bytes > 0 {
        Some(get_or_collect_sampled_profile_data(sample_roots, exclusion_globs))
    } else {
        None
    };

    let raw_r = runtime_bytes.unwrap_or(0);
    let raw_m = memory_bytes.unwrap_or(0);
    let raw_c = cache_bytes.unwrap_or(0);
    let known = raw_r.saturating_add(raw_m).saturating_add(raw_c);

    let (r_bytes, m_bytes, c_bytes, rem_bytes) = if total_bytes == 0 {
        (0, 0, 0, 0)
    } else if known == 0 {
        let r = (total_bytes as f64 * 0.60).round() as u64;
        let m = (total_bytes as f64 * 0.20).round() as u64;
        let c = total_bytes.saturating_sub(r).saturating_sub(m);
        (r, m, c, 0)
    } else if known > total_bytes {
        let scale = total_bytes as f64 / known as f64;
        let r = (raw_r as f64 * scale).round() as u64;
        let m = (raw_m as f64 * scale).round() as u64;
        let c = total_bytes.saturating_sub(r).saturating_sub(m);
        (r, m, c, 0)
    } else {
        (raw_r, raw_m, raw_c, total_bytes.saturating_sub(known))
    };

    let sampled_ref = sampled.as_deref();
    let clamped_level = level.clamp(1, 19);
    let (selected, incomp_share) = estimate_tier_for_level(
        bench,
        total_bytes,
        r_bytes,
        m_bytes,
        c_bytes,
        rem_bytes,
        clamped_level,
        encrypted,
        sfx,
        compression_policy,
        sampled_ref,
        compute_backend,
    );
    let selected_clone = selected.clone();
    let presets: Vec<CompressionTierEstimate> = std::thread::scope(|scope| {
        let handles: Vec<_> = [3u32, 9u32, 17u32]
            .into_iter()
            .map(|lvl| {
                let sel_ref = &selected_clone;
                scope.spawn(move || {
                    if lvl == clamped_level {
                        sel_ref.clone()
                    } else {
                        estimate_tier_for_level(
                            bench,
                            total_bytes,
                            r_bytes,
                            m_bytes,
                            c_bytes,
                            rem_bytes,
                            lvl,
                            encrypted,
                            sfx,
                            compression_policy,
                            sampled_ref,
                            compute_backend,
                        )
                        .0
                    }
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().expect("estimate preset thread panicked"))
            .collect()
    });

    let basis_sampled = sampled.as_ref().is_some_and(|s| s.basis_sampled);
    let sampled_files = sampled.as_ref().map(|s| s.sampled_files).unwrap_or(0);
    let sampled_bytes = sampled.as_ref().map(|s| s.sampled_bytes).unwrap_or(0);

    CompressionEstimateReport {
        cpu_name: bench.cpu_name.clone(),
        logical_cores: bench.logical_cores,
        cpu_mhz: bench.cpu_mhz,
        benchmark_ran: bench.benchmark_ran,
        selected,
        presets,
        compression_policy,
        compute_backend,
        basis: if basis_sampled {
            "sampled".to_string()
        } else {
            "heuristic".to_string()
        },
        sampled_files,
        sampled_bytes,
        incompressible_share: (incomp_share * 1000.0).round() / 1000.0,
        gpu_available: gpu_status.gpu_available,
        gpu_adapter_name: gpu_status.adapter_name,
        gpu_backend_used: compute::effective_backend_label(compute_backend),
    }
}

pub fn estimate_compression_profile_sync(
    total_bytes: u64,
    runtime_bytes: Option<u64>,
    memory_bytes: Option<u64>,
    cache_bytes: Option<u64>,
    level: u32,
    encrypted: bool,
    export_sfx: Option<bool>,
) -> CompressionEstimateReport {
    estimate_compression_profile_with_options_sync(
        total_bytes,
        runtime_bytes,
        memory_bytes,
        cache_bytes,
        level,
        encrypted,
        export_sfx,
        CompressionPolicy::SmartProbeAll,
        ComputeBackend::Cpu,
        &[],
        &[],
    )
}

#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub async fn estimate_compression_profile(
    total_bytes: u64,
    runtime_bytes: Option<u64>,
    memory_bytes: Option<u64>,
    cache_bytes: Option<u64>,
    level: u32,
    encrypted: bool,
    export_sfx: Option<bool>,
    compression_policy: Option<CompressionPolicy>,
    compute_backend: Option<ComputeBackend>,
    app_ids: Option<Vec<String>>,
    extra_paths: Option<Vec<String>>,
    target_paths: Option<Vec<String>>,
    include_runtime: Option<bool>,
    include_cache: Option<bool>,
    exclusion_globs: Option<Vec<String>>,
) -> Result<CompressionEstimateReport, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut sample_roots: Vec<std::path::PathBuf> = Vec::new();
        // When the UI passes exact target_paths (reflecting layer toggles, selected
        // memory subkeys, footprint overrides & extra paths), walk them directly
        // without re-running app discovery with default flags.
        if let Some(exact) = target_paths.filter(|v| !v.is_empty()) {
            for p_str in exact {
                let p = std::path::PathBuf::from(p_str.trim());
                if p.exists() {
                    sample_roots.push(p);
                }
            }
        } else if let Some(ids) = app_ids.filter(|v| !v.is_empty()) {
            let inc_rt = include_runtime.unwrap_or(true);
            let inc_cache = include_cache.unwrap_or(true);
            for fp in inspect_app_footprint_sync(&ids) {
                if inc_rt {
                    if let Some(ref loc) = fp.install_location {
                        let p = std::path::PathBuf::from(loc);
                        if p.exists() {
                            sample_roots.push(p);
                        }
                    }
                }
                for m in &fp.memory_items {
                    if m.selected_by_default {
                        let p = std::path::PathBuf::from(&m.path);
                        if p.exists() {
                            sample_roots.push(p);
                        }
                    }
                }
                if inc_cache {
                    for c in &fp.cache_paths {
                        let p = std::path::PathBuf::from(&c.path);
                        if p.exists() {
                            sample_roots.push(p);
                        }
                    }
                }
            }
        }
        if sample_roots.is_empty() {
            if let Some(extras) = extra_paths {
                for e in extras {
                    let p = std::path::PathBuf::from(e.trim());
                    if p.exists() {
                        sample_roots.push(p);
                    }
                }
            }
        } else if let Some(extras) = extra_paths {
            for e in extras {
                let p = std::path::PathBuf::from(e.trim());
                if p.exists() && !sample_roots.contains(&p) {
                    sample_roots.push(p);
                }
            }
        }
        estimate_compression_profile_with_options_sync(
            total_bytes,
            runtime_bytes,
            memory_bytes,
            cache_bytes,
            level,
            encrypted,
            export_sfx,
            compression_policy.unwrap_or(CompressionPolicy::SmartProbeAll),
            compute_backend.unwrap_or(ComputeBackend::Hybrid),
            &sample_roots,
            &exclusion_globs.unwrap_or_default(),
        )
    })
    .await
    .map_err(|e| format!("Compression estimator task panicked: {}", e))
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
                confidence: None,
                reason: None,
            }],
            cache_paths: vec![HeavyDirInfo {
                id: "pub_cache".to_string(),
                label: "Pub Cache".to_string(),
                path: cache_dir.to_string_lossy().to_string(),
                size_bytes: 32,
                safety: RelocationSafety::Relocatable,
                env_var_name: Some("PUB_CACHE".to_string()),
                description: None,
                confidence: None,
                reason: None,
            }],
            registry_keys: Vec::new(),
            shortcuts: Vec::new(),
            env_vars: Vec::new(),
            linked_app_ids: Vec::new(),
            total_size_bytes: 111,
            relocation_items: Vec::new(),
            portability: None,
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
            output_mode: None,
            exclusion_globs: vec!["*.tmp".to_string(), "**/Crashpad/**".to_string()],
            include_runtime_snapshot: false,
            footprint_overrides: HashMap::new(),
            app_layer_selections: HashMap::new(),
            turbo_mode: true,
            create_system_restore_point: false,
            sfx_icon_base64: None,
            backup_env_before_pack: false,
            browser_password_csv_paths: HashMap::new(),
            compression_policy: crate::models::CompressionPolicy::FastSkip,
            compute_backend: crate::models::ComputeBackend::Cpu,
            priority: crate::models::JobPriority::Normal,
            max_workers: None,
            job_id: None,
            post_pack_cleanup_mode: crate::models::PostPackCleanupMode::None,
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
            memory_dir_overrides: HashMap::new(),
            link_relocated_paths: true,
            conflict_policy: ConflictPolicy::OverwriteWithBackup,
            update_env: false,
            rebuild_shortcuts: false,
            run_health_checks: false,
            app_layer_selections: HashMap::new(),
            turbo_mode: true,
            archive_cleanup_mode: crate::models::ArchiveCleanupMode::Keep,
            create_system_restore_point: false,
            backup_env_before_restore: false,
            apply_os_contracts: false,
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
            output_mode: None,
            exclusion_globs: Vec::new(),
            include_runtime_snapshot: false,
            footprint_overrides: HashMap::new(),
            app_layer_selections: HashMap::new(),
            turbo_mode: true,
            create_system_restore_point: false,
            sfx_icon_base64: None,
            backup_env_before_pack: false,
            browser_password_csv_paths: HashMap::new(),
            compression_policy: crate::models::CompressionPolicy::FastSkip,
            compute_backend: crate::models::ComputeBackend::Cpu,
            priority: crate::models::JobPriority::Normal,
            max_workers: None,
            job_id: None,
            post_pack_cleanup_mode: crate::models::PostPackCleanupMode::None,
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
            memory_dir_overrides: HashMap::new(),
            link_relocated_paths: true,
            conflict_policy: ConflictPolicy::MergeNewer,
            update_env: false,
            rebuild_shortcuts: false,
            run_health_checks: false,
            app_layer_selections: HashMap::new(),
            turbo_mode: true,
            archive_cleanup_mode: crate::models::ArchiveCleanupMode::Keep,
            create_system_restore_point: false,
            backup_env_before_restore: false,
            apply_os_contracts: false,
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
            output_mode: None,
            exclusion_globs: vec!["*.tmp".to_string(), "**/Crashpad/**".to_string()],
            include_runtime_snapshot: false,
            footprint_overrides: HashMap::new(),
            app_layer_selections: HashMap::new(),
            turbo_mode: true,
            create_system_restore_point: false,
            sfx_icon_base64: None,
            backup_env_before_pack: false,
            browser_password_csv_paths: HashMap::new(),
            compression_policy: crate::models::CompressionPolicy::FastSkip,
            compute_backend: crate::models::ComputeBackend::Cpu,
            priority: crate::models::JobPriority::Normal,
            max_workers: None,
            job_id: None,
            post_pack_cleanup_mode: crate::models::PostPackCleanupMode::None,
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
            memory_dir_overrides: HashMap::new(),
            link_relocated_paths: true,
            conflict_policy: ConflictPolicy::OverwriteWithBackup,
            update_env: false,
            rebuild_shortcuts: false,
            run_health_checks: false,
            app_layer_selections: HashMap::new(),
            turbo_mode: true,
            archive_cleanup_mode: crate::models::ArchiveCleanupMode::Keep,
            create_system_restore_point: false,
            backup_env_before_restore: false,
            apply_os_contracts: false,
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
            output_mode: None,
            exclusion_globs: Vec::new(),
            include_runtime_snapshot: false,
            footprint_overrides: HashMap::new(),
            app_layer_selections: HashMap::new(),
            turbo_mode: true,
            create_system_restore_point: false,
            sfx_icon_base64: None,
            backup_env_before_pack: false,
            browser_password_csv_paths: HashMap::new(),
            compression_policy: crate::models::CompressionPolicy::FastSkip,
            compute_backend: crate::models::ComputeBackend::Cpu,
            priority: crate::models::JobPriority::Normal,
            max_workers: None,
            job_id: None,
            post_pack_cleanup_mode: crate::models::PostPackCleanupMode::None,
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
            output_mode: None,
            exclusion_globs: Vec::new(),
            include_runtime_snapshot: false,
            footprint_overrides: HashMap::new(),
            app_layer_selections: HashMap::new(),
            turbo_mode: true,
            create_system_restore_point: false,
            sfx_icon_base64: None,
            backup_env_before_pack: false,
            browser_password_csv_paths: HashMap::new(),
            compression_policy: crate::models::CompressionPolicy::FastSkip,
            compute_backend: crate::models::ComputeBackend::Cpu,
            priority: crate::models::JobPriority::Normal,
            max_workers: None,
            job_id: None,
            post_pack_cleanup_mode: crate::models::PostPackCleanupMode::None,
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
            memory_dir_overrides: HashMap::new(),
            link_relocated_paths: true,
            conflict_policy: ConflictPolicy::OverwriteWithBackup,
            update_env: false,
            rebuild_shortcuts: false,
            run_health_checks: false,
            app_layer_selections: HashMap::new(),
            turbo_mode: true,
            archive_cleanup_mode: crate::models::ArchiveCleanupMode::Keep,
            create_system_restore_point: false,
            backup_env_before_restore: false,
            apply_os_contracts: false,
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

        // Passing own exe path as positional arg (as UAC relaunch might do) must also succeed
        let verify_self_arg_status = std::process::Command::new(&sfx_out)
            .args([&sfx_out, "--verify-only", "--password", "SfxPass99"])
            .status()
            .expect("run sfx with self path arg --verify-only");
        assert!(verify_self_arg_status.success());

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

    #[test]
    fn estimate_compression_profile_returns_calibrated_ordered_presets() {
        let total = 2 * 1024 * 1024 * 1024u64; // 2 GiB
        let report = estimate_compression_profile_sync(
            total,
            Some(1200 * 1024 * 1024),
            Some(300 * 1024 * 1024),
            Some(548 * 1024 * 1024),
            9,
            false,
            Some(false),
        );

        assert!(report.logical_cores >= 1);
        assert!(!report.cpu_name.trim().is_empty());
        assert!(report.benchmark_ran);
        assert_eq!(report.presets.len(), 3);

        let fast = &report.presets[0];
        let balanced = &report.presets[1];
        let ultra = &report.presets[2];

        assert_eq!(fast.tier, "fast");
        assert_eq!(fast.level, 3);
        assert_eq!(balanced.tier, "balanced");
        assert_eq!(balanced.level, 9);
        assert_eq!(ultra.tier, "ultra");
        assert_eq!(ultra.level, 17);

        assert!(fast.throughput_mbps > 0.0);
        assert!(balanced.throughput_mbps > 0.0);
        assert!(ultra.throughput_mbps > 0.0);
        assert!(ultra.estimated_output_bytes <= balanced.estimated_output_bytes);
        assert!(balanced.estimated_output_bytes <= fast.estimated_output_bytes);
        assert!(fast.estimated_seconds <= balanced.estimated_seconds);
        assert!(balanced.estimated_seconds <= ultra.estimated_seconds);
        assert_eq!(report.selected.level, 9);
        assert_eq!(
            report.selected.estimated_output_bytes,
            balanced.estimated_output_bytes
        );

        // Encryption + SFX should not decrease duration
        let enc_sfx = estimate_compression_profile_sync(
            total,
            Some(1200 * 1024 * 1024),
            Some(300 * 1024 * 1024),
            Some(548 * 1024 * 1024),
            9,
            true,
            Some(true),
        );
        assert!(enc_sfx.selected.estimated_seconds >= report.selected.estimated_seconds);
    }

    #[test]
    fn pack_exe_only_writes_direct_exe_without_clonebox_file() {
        let tmp = TempDirGuard::new("exe_only_direct");
        let src_root = tmp.0.join("src");
        let requested_exe = tmp.0.join("direct_bundle.exe");
        let unwanted_cbx = tmp.0.join("direct_bundle.clonebox");

        let fp = build_sample_footprint(&src_root);
        let pack_cfg = PackConfig {
            package_name: "DirectExeBundle".to_string(),
            output_path: requested_exe.to_string_lossy().to_string(),
            app_ids: vec![fp.app_id.clone()],
            extra_paths: Vec::new(),
            extra_registry_keys: Vec::new(),
            extra_env_vars: Vec::new(),
            include_runtime: true,
            selected_memory_subkeys: HashMap::new(),
            include_cache: true,
            include_linked_components: false,
            compression_level: 6,
            password: Some("DirectPass#1".to_string()),
            export_sfx_exe: false,
            output_mode: Some(crate::models::PackOutputMode::ExeOnly),
            exclusion_globs: Vec::new(),
            include_runtime_snapshot: false,
            footprint_overrides: HashMap::new(),
            app_layer_selections: HashMap::new(),
            turbo_mode: true,
            create_system_restore_point: false,
            sfx_icon_base64: None,
            backup_env_before_pack: false,
            browser_password_csv_paths: HashMap::new(),
            compression_policy: crate::models::CompressionPolicy::FastSkip,
            compute_backend: crate::models::ComputeBackend::Cpu,
            priority: crate::models::JobPriority::Normal,
            max_workers: None,
            job_id: None,
            post_pack_cleanup_mode: crate::models::PostPackCleanupMode::None,
        };

        let res = pack_bundle_sync(&pack_cfg, &[fp], None, None).expect("exe-only pack succeeds");
        assert!(requested_exe.is_file(), "direct .exe must be created");
        assert!(!unwanted_cbx.exists(), "no intermediate .clonebox file must exist");
        assert_eq!(Path::new(&res.package_path), requested_exe.as_path());
        assert_eq!(
            res.sfx_path.as_deref(),
            Some(requested_exe.to_string_lossy().as_ref())
        );
        assert!(res.output_file_bytes > 0);
        assert_eq!(res.sfx_file_bytes, Some(res.output_file_bytes));

        let insp = inspect_package_sync(&res.package_path, Some("DirectPass#1")).expect("inspect exe");
        let manifest = insp.manifest.expect("manifest present");
        assert_eq!(manifest.package_name, "DirectExeBundle");
        assert!(manifest.apps[0].original_install_location.is_some());
        assert!(!manifest.apps[0].memory_paths.is_empty());

        let verify_res = verify_package_integrity_sync(&res.package_path, Some("DirectPass#1"), None, None)
            .expect("verify direct exe");
        assert!(verify_res.valid);
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn restore_with_memory_overrides_and_junctions_and_env_synthesis() {
        struct EnvGuard(&'static str);
        impl Drop for EnvGuard {
            fn drop(&mut self) {
                let _ = crate::discovery::registry::remove_env_var("user", self.0);
                crate::discovery::registry::broadcast_env_change();
            }
        }
        const TEST_ENV_VAR: &str = "CLONEBOX_TEST_SYNTH_CACHE_V101";
        let _env_guard = EnvGuard(TEST_ENV_VAR);

        let tmp = TempDirGuard::new("reloc_junction_env");
        let orig_install = tmp.0.join("orig_install");
        let orig_mem = tmp.0.join("orig_mem");
        let orig_cache = tmp.0.join("orig_cache");
        fs::create_dir_all(&orig_install).unwrap();
        fs::create_dir_all(&orig_mem).unwrap();
        fs::create_dir_all(&orig_cache).unwrap();
        fs::write(orig_install.join("bin.exe"), b"APP_BINARY").unwrap();
        fs::write(orig_mem.join("prefs.json"), b"{\"theme\":\"dark\"}").unwrap();
        fs::write(orig_cache.join("pkg.blob"), b"CACHED_BLOB").unwrap();

        let fp = AppFootprint {
            app_id: "reloc_app".to_string(),
            app_name: "Reloc App".to_string(),
            version: Some("1.0".to_string()),
            icon_base64: None,
            install_location: Some(orig_install.to_string_lossy().to_string()),
            runtime_size_bytes: 10,
            memory_items: vec![MemorySubItem {
                subkey: "settings".to_string(),
                label: "Settings".to_string(),
                path: orig_mem.to_string_lossy().to_string(),
                size_bytes: 16,
                selected_by_default: true,
                confidence: None,
                reason: None,
            }],
            cache_paths: vec![HeavyDirInfo {
                id: "synth_cache".to_string(),
                label: "Synth Cache".to_string(),
                path: orig_cache.to_string_lossy().to_string(),
                size_bytes: 11,
                safety: crate::models::RelocationSafety::Relocatable,
                env_var_name: Some(TEST_ENV_VAR.to_string()),
                description: None,
                confidence: None,
                reason: None,
            }],
            registry_keys: Vec::new(),
            shortcuts: Vec::new(),
            env_vars: Vec::new(),
            linked_app_ids: Vec::new(),
            total_size_bytes: 37,
            relocation_items: Vec::new(),
            portability: None,
        };

        let pkg_path = tmp.0.join("reloc.clonebox");
        let pack_cfg = PackConfig {
            package_name: "RelocBundle".to_string(),
            output_path: pkg_path.to_string_lossy().to_string(),
            app_ids: vec!["reloc_app".to_string()],
            extra_paths: Vec::new(),
            extra_registry_keys: Vec::new(),
            extra_env_vars: Vec::new(),
            include_runtime: true,
            selected_memory_subkeys: HashMap::new(),
            include_cache: true,
            include_linked_components: false,
            compression_level: 6,
            password: None,
            export_sfx_exe: false,
            output_mode: Some(crate::models::PackOutputMode::CloneboxOnly),
            exclusion_globs: Vec::new(),
            include_runtime_snapshot: false,
            footprint_overrides: HashMap::new(),
            app_layer_selections: HashMap::new(),
            turbo_mode: true,
            create_system_restore_point: false,
            sfx_icon_base64: None,
            backup_env_before_pack: false,
            browser_password_csv_paths: HashMap::new(),
            compression_policy: crate::models::CompressionPolicy::FastSkip,
            compute_backend: crate::models::ComputeBackend::Cpu,
            priority: crate::models::JobPriority::Normal,
            max_workers: None,
            job_id: None,
            post_pack_cleanup_mode: crate::models::PostPackCleanupMode::None,
        };
        pack_bundle_sync(&pack_cfg, &[fp], None, None).expect("pack reloc bundle");

        // Remove original paths to simulate fresh machine / cleared C: location
        fs::remove_dir_all(&orig_install).unwrap();
        fs::remove_dir_all(&orig_mem).unwrap();
        fs::remove_dir_all(&orig_cache).unwrap();

        let dst_install = tmp.0.join("D_drive/Apps/RelocApp");
        let dst_mem = tmp.0.join("D_drive/Memory/RelocApp");
        let dst_cache = tmp.0.join("D_drive/Cache/RelocApp");

        let mut install_ov = HashMap::new();
        install_ov.insert("reloc_app".to_string(), dst_install.to_string_lossy().to_string());
        let mut mem_ov = HashMap::new();
        mem_ov.insert("reloc_app.settings".to_string(), dst_mem.to_string_lossy().to_string());
        let mut heavy_ov = HashMap::new();
        heavy_ov.insert("synth_cache".to_string(), dst_cache.to_string_lossy().to_string());

        let restore_cfg = RestoreConfig {
            package_path: pkg_path.to_string_lossy().to_string(),
            password: None,
            mode: RestoreMode::Full,
            selected_app_ids: vec!["reloc_app".to_string()],
            include_runtime: true,
            selected_memory_subkeys: HashMap::new(),
            include_cache: true,
            heavy_dir_overrides: heavy_ov,
            install_root_overrides: install_ov,
            memory_dir_overrides: mem_ov,
            link_relocated_paths: true,
            conflict_policy: ConflictPolicy::OverwriteWithBackup,
            update_env: true,
            rebuild_shortcuts: false,
            run_health_checks: false,
            app_layer_selections: HashMap::new(),
            turbo_mode: true,
            archive_cleanup_mode: crate::models::ArchiveCleanupMode::Keep,
            create_system_restore_point: false,
            backup_env_before_restore: false,
            apply_os_contracts: false,
        };

        let res = restore_bundle_sync(&restore_cfg, None, None).expect("reloc restore ok");
        assert!(res.success, "restore failed: {:?}", res.error);
        assert!(res.created_junctions_count >= 3, "expected >=3 junctions, got {}, warnings: {:?}", res.created_junctions_count, res.junction_warnings);
        assert!(res.updated_env_count >= 1);

        // Files live at D_drive targets AND are transparently readable at original paths via junctions
        assert_eq!(fs::read(dst_install.join("bin.exe")).unwrap(), b"APP_BINARY");
        assert_eq!(fs::read(orig_install.join("bin.exe")).unwrap(), b"APP_BINARY");
        assert_eq!(fs::read(dst_mem.join("prefs.json")).unwrap(), b"{\"theme\":\"dark\"}");
        assert_eq!(fs::read(orig_mem.join("prefs.json")).unwrap(), b"{\"theme\":\"dark\"}");
        assert_eq!(fs::read(dst_cache.join("pkg.blob")).unwrap(), b"CACHED_BLOB");
        assert_eq!(fs::read(orig_cache.join("pkg.blob")).unwrap(), b"CACHED_BLOB");

        // Verify synthesized user ENV variable points to relocated cache path
        let envs = crate::discovery::registry::read_env_vars();
        let synth = envs
            .iter()
            .find(|e| e.scope.eq_ignore_ascii_case("user") && e.name == TEST_ENV_VAR)
            .expect("synthesized ENV var must be written");
        assert_eq!(synth.value, dst_cache.to_string_lossy());
    }

    #[test]
    fn pack_and_restore_preserves_root_memory_when_cache_coexists() {
        let tmp = TempDirGuard::new("mem_cache_coexist");
        let app_data = tmp.0.join("LocalApp/Softdeluxe/FDM");
        let cache_dir = app_data.join("cache");
        let backup_dir = app_data.join("backup");
        fs::create_dir_all(&cache_dir).unwrap();
        fs::create_dir_all(&backup_dir).unwrap();

        fs::write(app_data.join("db.sqlite"), b"SQLITE_DOWNLOADS_QUEUE_DATA").unwrap();
        fs::write(app_data.join("settings.ini"), b"AutoStart=true\n").unwrap();
        fs::write(backup_dir.join("queue.bak"), b"BACKUP_STATE").unwrap();
        fs::write(cache_dir.join("thumb.cache"), b"EPHEMERAL_CACHE_BYTES").unwrap();

        let fp = AppFootprint {
            app_id: "fdm".to_string(),
            app_name: "FDM".to_string(),
            version: Some("6.28".to_string()),
            icon_base64: None,
            install_location: None,
            runtime_size_bytes: 0,
            memory_items: vec![MemorySubItem {
                subkey: "Data_Local".to_string(),
                label: "FDM (Local)".to_string(),
                path: app_data.to_string_lossy().to_string(),
                size_bytes: 60,
                selected_by_default: true,
                confidence: None,
                reason: None,
            }],
            cache_paths: vec![HeavyDirInfo {
                id: "cache_local_cache".to_string(),
                label: "cache (Local)".to_string(),
                path: cache_dir.to_string_lossy().to_string(),
                size_bytes: 21,
                safety: crate::models::RelocationSafety::Relocatable,
                env_var_name: None,
                description: None,
                confidence: None,
                reason: None,
            }],
            registry_keys: Vec::new(),
            shortcuts: Vec::new(),
            env_vars: Vec::new(),
            linked_app_ids: Vec::new(),
            total_size_bytes: 81,
            relocation_items: Vec::new(),
            portability: None,
        };

        let pkg_path = tmp.0.join("fdm.clonebox");
        let pack_cfg = PackConfig {
            package_name: "FDMBundle".to_string(),
            output_path: pkg_path.to_string_lossy().to_string(),
            app_ids: vec!["fdm".to_string()],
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
            output_mode: Some(crate::models::PackOutputMode::CloneboxOnly),
            exclusion_globs: Vec::new(),
            include_runtime_snapshot: false,
            footprint_overrides: HashMap::new(),
            app_layer_selections: HashMap::new(),
            turbo_mode: true,
            create_system_restore_point: false,
            sfx_icon_base64: None,
            backup_env_before_pack: false,
            browser_password_csv_paths: HashMap::new(),
            compression_policy: crate::models::CompressionPolicy::FastSkip,
            compute_backend: crate::models::ComputeBackend::Cpu,
            priority: crate::models::JobPriority::Normal,
            max_workers: None,
            job_id: None,
            post_pack_cleanup_mode: crate::models::PostPackCleanupMode::None,
        };
        pack_bundle_sync(&pack_cfg, &[fp], None, None).expect("pack fdm bundle");

        // Verify cache block and memory block both exist without duplicating cache inside memory
        let insp = inspect_package_sync(&pkg_path.to_string_lossy(), None).expect("inspect fdm bundle");
        assert!(insp.blocks.iter().any(|b| b.layer == "memory"));
        assert!(insp.blocks.iter().any(|b| b.layer == "cache"));

        // Wipe app data (simulating full uninstaller cleanup) then restore with include_cache: false
        fs::remove_dir_all(&app_data).unwrap();
        let restore_no_cache = RestoreConfig {
            package_path: pkg_path.to_string_lossy().to_string(),
            password: None,
            mode: RestoreMode::Custom,
            selected_app_ids: vec!["fdm".to_string()],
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
            turbo_mode: true,
            archive_cleanup_mode: crate::models::ArchiveCleanupMode::Keep,
            create_system_restore_point: false,
            backup_env_before_restore: false,
            apply_os_contracts: false,
        };
        let res = restore_bundle_sync(&restore_no_cache, None, None).expect("restore without cache");
        assert!(res.success, "restore failed: {:?}", res.error);
        assert_eq!(fs::read(app_data.join("db.sqlite")).unwrap(), b"SQLITE_DOWNLOADS_QUEUE_DATA");
        assert_eq!(fs::read(app_data.join("settings.ini")).unwrap(), b"AutoStart=true\n");
        assert_eq!(fs::read(backup_dir.join("queue.bak")).unwrap(), b"BACKUP_STATE");
        assert!(
            !cache_dir.join("thumb.cache").exists(),
            "cache file must NOT be leaked inside memory block when include_cache=false"
        );
    }

    #[test]
    fn pack_applies_footprint_overrides_and_isolates_in_folder_saves() {
        let tmp = TempDirGuard::new("overrides_infolder_saves");
        let game_dir = tmp.0.join("Games/MyGame");
        let save_dir = game_dir.join("TENOKE").join("storage");
        let wrong_mem = tmp.0.join("WrongMem");
        let orig_edit_src = tmp.0.join("OrigMem");
        let edited_mem = tmp.0.join("EditedMem");
        let custom_mem = tmp.0.join("SavedGames/MyGame");
        let custom_cache = tmp.0.join("ShaderCache/MyGame");

        fs::create_dir_all(&save_dir).unwrap();
        fs::create_dir_all(&wrong_mem).unwrap();
        fs::create_dir_all(&orig_edit_src).unwrap();
        fs::create_dir_all(&edited_mem).unwrap();
        fs::create_dir_all(&custom_mem).unwrap();
        fs::create_dir_all(&custom_cache).unwrap();

        fs::write(game_dir.join("game.exe"), b"GAME_BINARY_BYTES").unwrap();
        fs::write(save_dir.join("slot1.sav"), b"IN_FOLDER_SAVE_DATA").unwrap();
        fs::write(wrong_mem.join("junk.dat"), b"SHOULD_BE_EXCLUDED").unwrap();
        fs::write(orig_edit_src.join("old.cfg"), b"OLD").unwrap();
        fs::write(edited_mem.join("user.cfg"), b"NEW_EDITED_CFG").unwrap();
        fs::write(custom_mem.join("profile.sav"), b"CUSTOM_MEMORY_SAVE").unwrap();
        fs::write(custom_cache.join("dx.cache"), b"CUSTOM_SHADER_CACHE").unwrap();

        let fp = AppFootprint {
            app_id: "my_game".to_string(),
            app_name: "My Game".to_string(),
            version: Some("1.0".to_string()),
            icon_base64: None,
            install_location: Some(game_dir.to_string_lossy().to_string()),
            runtime_size_bytes: 17,
            memory_items: vec![
                MemorySubItem {
                    subkey: "InFolder_tenoke".to_string(),
                    label: "TENOKE Saves".to_string(),
                    path: save_dir.to_string_lossy().to_string(),
                    size_bytes: 19,
                    selected_by_default: true,
                    confidence: None,
                    reason: None,
                },
                MemorySubItem {
                    subkey: "WrongAuto".to_string(),
                    label: "Wrong Auto".to_string(),
                    path: wrong_mem.to_string_lossy().to_string(),
                    size_bytes: 18,
                    selected_by_default: true,
                    confidence: None,
                    reason: None,
                },
                MemorySubItem {
                    subkey: "ConfigDir".to_string(),
                    label: "Config Dir".to_string(),
                    path: orig_edit_src.to_string_lossy().to_string(),
                    size_bytes: 3,
                    selected_by_default: true,
                    confidence: None,
                    reason: None,
                },
            ],
            cache_paths: Vec::new(),
            registry_keys: Vec::new(),
            shortcuts: Vec::new(),
            env_vars: Vec::new(),
            linked_app_ids: Vec::new(),
            total_size_bytes: 57,
            relocation_items: Vec::new(),
            portability: None,
        };

        let mut memory_path_edits = HashMap::new();
        memory_path_edits.insert(
            "ConfigDir".to_string(),
            edited_mem.to_string_lossy().to_string(),
        );

        let mut overrides = HashMap::new();
        overrides.insert(
            "my_game".to_string(),
            crate::models::AppFootprintOverride {
                memory_path_edits,
                custom_paths: vec![
                    crate::models::CustomLayerPath {
                        subkey: Some("Custom_SavedGames".to_string()),
                        label: "Custom Saved Games".to_string(),
                        path: custom_mem.to_string_lossy().to_string(),
                        kind: "memory".to_string(),
                    },
                    crate::models::CustomLayerPath {
                        subkey: Some("custom_shaders".to_string()),
                        label: "Shader Cache".to_string(),
                        path: custom_cache.to_string_lossy().to_string(),
                        kind: "cache".to_string(),
                    },
                ],
                excluded_paths: vec![wrong_mem.to_string_lossy().to_string()],
            },
        );

        let pkg_path = tmp.0.join("my_game.clonebox");
        let pack_cfg = PackConfig {
            package_name: "MyGameBundle".to_string(),
            output_path: pkg_path.to_string_lossy().to_string(),
            app_ids: vec!["my_game".to_string()],
            extra_paths: Vec::new(),
            extra_registry_keys: Vec::new(),
            extra_env_vars: Vec::new(),
            include_runtime: true,
            selected_memory_subkeys: HashMap::new(),
            include_cache: true,
            include_linked_components: false,
            compression_level: 6,
            password: None,
            export_sfx_exe: false,
            output_mode: Some(crate::models::PackOutputMode::CloneboxOnly),
            exclusion_globs: Vec::new(),
            include_runtime_snapshot: false,
            footprint_overrides: overrides,
            app_layer_selections: HashMap::new(),
            turbo_mode: true,
            create_system_restore_point: false,
            sfx_icon_base64: None,
            backup_env_before_pack: false,
            browser_password_csv_paths: HashMap::new(),
            compression_policy: crate::models::CompressionPolicy::FastSkip,
            compute_backend: crate::models::ComputeBackend::Cpu,
            priority: crate::models::JobPriority::Normal,
            max_workers: None,
            job_id: None,
            post_pack_cleanup_mode: crate::models::PostPackCleanupMode::None,
        };

        pack_bundle_sync(&pack_cfg, &[fp], None, None).expect("pack game with overrides");

        let insp = inspect_package_sync(&pkg_path.to_string_lossy(), None).expect("inspect");
        assert!(insp.blocks.iter().any(|b| b.key == "my_game.runtime"));
        assert!(insp
            .blocks
            .iter()
            .any(|b| b.key == "my_game.memory.InFolder_tenoke"));
        assert!(insp
            .blocks
            .iter()
            .any(|b| b.key == "my_game.memory.ConfigDir"));
        assert!(insp
            .blocks
            .iter()
            .any(|b| b.key == "my_game.memory.Custom_SavedGames"));
        assert!(insp.blocks.iter().any(|b| b.key == "my_game.cache"));
        assert!(
            !insp
                .blocks
                .iter()
                .any(|b| b.key == "my_game.memory.WrongAuto"),
            "excluded memory subkey must not be packed"
        );

        // Verify runtime block does NOT contain TENOKE/storage/slot1.sav (no duplicate bytes!)
        let mut raw_file = File::open(&pkg_path).unwrap();
        let (header, index) = format::read_archive_metadata(&mut raw_file).unwrap();
        let rt_idx = index
            .blocks
            .iter()
            .position(|b| b.key == "my_game.runtime")
            .unwrap();
        let rt_plain =
            format::read_block_verified(&mut raw_file, &header, rt_idx, &index.blocks[rt_idx], None)
                .unwrap();
        let rt_entries = format::decode_entries(&rt_plain).unwrap();
        assert!(rt_entries.iter().any(|e| e.rel_path == "game.exe"));
        assert!(
            !rt_entries
                .iter()
                .any(|e| e.rel_path.to_ascii_lowercase().contains("slot1.sav")),
            "in-folder save must be excluded from runtime block"
        );

        // Wipe originals and test MemoryOnly restore with install_root_override
        fs::remove_dir_all(&game_dir).unwrap();
        fs::remove_dir_all(&edited_mem).unwrap();
        fs::remove_dir_all(&custom_mem).unwrap();
        fs::remove_dir_all(&custom_cache).unwrap();

        let relocated_game = tmp.0.join("NewDrive/Games/MyGame");
        let mut install_ov = HashMap::new();
        install_ov.insert(
            "my_game".to_string(),
            relocated_game.to_string_lossy().to_string(),
        );

        let mem_only_res = restore_bundle_sync(
            &RestoreConfig {
                package_path: pkg_path.to_string_lossy().to_string(),
                password: None,
                mode: RestoreMode::MemoryOnly,
                selected_app_ids: vec!["my_game".to_string()],
                include_runtime: false,
                selected_memory_subkeys: HashMap::new(),
                include_cache: false,
                heavy_dir_overrides: HashMap::new(),
                install_root_overrides: install_ov.clone(),
                memory_dir_overrides: HashMap::new(),
                link_relocated_paths: false,
                conflict_policy: ConflictPolicy::OverwriteWithBackup,
                update_env: false,
                rebuild_shortcuts: false,
                run_health_checks: false,
                app_layer_selections: HashMap::new(),
                turbo_mode: true,
                archive_cleanup_mode: crate::models::ArchiveCleanupMode::Keep,
                create_system_restore_point: false,
                backup_env_before_restore: false,
                apply_os_contracts: false,
            },
            None,
            None,
        )
        .expect("memory_only restore ok");
        assert!(mem_only_res.success);
        assert_eq!(
            fs::read(relocated_game.join("TENOKE/storage/slot1.sav")).unwrap(),
            b"IN_FOLDER_SAVE_DATA"
        );
        assert!(!relocated_game.join("game.exe").exists());
        assert_eq!(
            fs::read(edited_mem.join("user.cfg")).unwrap(),
            b"NEW_EDITED_CFG"
        );
        assert_eq!(
            fs::read(custom_mem.join("profile.sav")).unwrap(),
            b"CUSTOM_MEMORY_SAVE"
        );
        assert!(!custom_cache.join("dx.cache").exists());

        // Full restore restores runtime + cache + memory cleanly
        let full_res = restore_bundle_sync(
            &RestoreConfig {
                package_path: pkg_path.to_string_lossy().to_string(),
                password: None,
                mode: RestoreMode::Full,
                selected_app_ids: vec!["my_game".to_string()],
                include_runtime: true,
                selected_memory_subkeys: HashMap::new(),
                include_cache: true,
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
                archive_cleanup_mode: crate::models::ArchiveCleanupMode::Keep,
                create_system_restore_point: false,
                backup_env_before_restore: false,
                apply_os_contracts: false,
            },
            None,
            None,
        )
        .expect("full restore ok");
        assert!(full_res.success);
        assert_eq!(
            fs::read(relocated_game.join("game.exe")).unwrap(),
            b"GAME_BINARY_BYTES"
        );
        assert_eq!(
            fs::read(custom_cache.join("dx.cache")).unwrap(),
            b"CUSTOM_SHADER_CACHE"
        );

        // Custom mode: restore only selected memory subkey + cache (no runtime)
        let custom_dir = tmp.0.join("CustomModeTarget");
        let mut custom_subkeys = HashMap::new();
        custom_subkeys.insert("my_game".to_string(), vec!["ConfigDir".to_string()]);
        let mut custom_mem_ov = HashMap::new();
        custom_mem_ov.insert(
            "my_game.ConfigDir".to_string(),
            custom_dir.join("cfg").to_string_lossy().to_string(),
        );
        let mut custom_heavy_ov = HashMap::new();
        custom_heavy_ov.insert(
            "custom_shaders".to_string(),
            custom_dir.join("cache").to_string_lossy().to_string(),
        );
        let custom_res = restore_bundle_sync(
            &RestoreConfig {
                package_path: pkg_path.to_string_lossy().to_string(),
                password: None,
                mode: RestoreMode::Custom,
                selected_app_ids: vec!["my_game".to_string()],
                include_runtime: false,
                selected_memory_subkeys: custom_subkeys,
                include_cache: true,
                heavy_dir_overrides: custom_heavy_ov.clone(),
                install_root_overrides: HashMap::new(),
                memory_dir_overrides: custom_mem_ov,
                link_relocated_paths: false,
                conflict_policy: ConflictPolicy::OverwriteWithBackup,
                update_env: false,
                rebuild_shortcuts: false,
                run_health_checks: false,
                app_layer_selections: HashMap::new(),
                turbo_mode: true,
                archive_cleanup_mode: crate::models::ArchiveCleanupMode::Keep,
                create_system_restore_point: false,
                backup_env_before_restore: false,
                apply_os_contracts: false,
            },
            None,
            None,
        )
        .expect("custom restore ok");
        assert!(custom_res.success);
        assert_eq!(
            fs::read(custom_dir.join("cfg/user.cfg")).unwrap(),
            b"NEW_EDITED_CFG"
        );
        assert_eq!(
            fs::read(custom_dir.join("cache/dx.cache")).unwrap(),
            b"CUSTOM_SHADER_CACHE"
        );

        // CacheMerge mode: preserves newer local cache file
        let mut older_file = File::create(custom_dir.join("cache/dx.cache")).unwrap();
        older_file.write_all(b"NEWER_LOCAL_CACHE").unwrap();
        let _ = older_file.set_modified(UNIX_EPOCH + Duration::from_secs(1_900_000_000));
        let merge_res = restore_bundle_sync(
            &RestoreConfig {
                package_path: pkg_path.to_string_lossy().to_string(),
                password: None,
                mode: RestoreMode::CacheMerge,
                selected_app_ids: vec!["my_game".to_string()],
                include_runtime: false,
                selected_memory_subkeys: HashMap::new(),
                include_cache: true,
                heavy_dir_overrides: custom_heavy_ov,
                install_root_overrides: HashMap::new(),
                memory_dir_overrides: HashMap::new(),
                link_relocated_paths: false,
                conflict_policy: ConflictPolicy::MergeNewer,
                update_env: false,
                rebuild_shortcuts: false,
                run_health_checks: false,
                app_layer_selections: HashMap::new(),
                turbo_mode: true,
                archive_cleanup_mode: crate::models::ArchiveCleanupMode::Keep,
                create_system_restore_point: false,
                backup_env_before_restore: false,
                apply_os_contracts: false,
            },
            None,
            None,
        )
        .expect("cache_merge restore ok");
        assert!(merge_res.success);
        assert_eq!(
            fs::read(custom_dir.join("cache/dx.cache")).unwrap(),
            b"NEWER_LOCAL_CACHE"
        );
    }

    #[test]
    fn pack_and_restore_tokenizes_saved_games_and_documents_and_supports_memory_overrides() {
        struct CleanupDir(PathBuf);
        impl Drop for CleanupDir {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }

        let std_env = tokens::collect_current_standard_env();
        let sg_root = PathBuf::from(
            std_env
                .get("SAVED_GAMES")
                .expect("SAVED_GAMES present in standard env"),
        );
        let docs_root = PathBuf::from(
            std_env
                .get("DOCUMENTS")
                .expect("DOCUMENTS present in standard env"),
        );
        let locallow_root = PathBuf::from(
            std_env
                .get("LOCALAPPDATA_LOW")
                .expect("LOCALAPPDATA_LOW present in standard env"),
        );

        let uid = uuid::Uuid::new_v4().to_string();
        let sg_dir = sg_root.join(format!("_cbx_test_{}", uid));
        let docs_dir = docs_root.join(format!("_cbx_test_{}", uid));
        let locallow_dir = locallow_root.join(format!("_cbx_test_{}", uid));
        fs::create_dir_all(&sg_dir).unwrap();
        let _sg_guard = CleanupDir(sg_dir.clone());
        fs::create_dir_all(&docs_dir).unwrap();
        let _docs_guard = CleanupDir(docs_dir.clone());
        fs::create_dir_all(&locallow_dir).unwrap();
        let _ll_guard = CleanupDir(locallow_dir.clone());

        fs::write(sg_dir.join("save0.dat"), b"SAVED_GAMES_PAYLOAD").unwrap();
        fs::write(
            docs_dir.join("game.ini"),
            format!("SaveDir={}\n", sg_dir.display()).as_bytes(),
        )
        .unwrap();
        fs::write(locallow_dir.join("unity.prefs"), b"LOCALLOW_PAYLOAD").unwrap();

        let tmp = TempDirGuard::new("sg_docs_tokens");
        let pkg_path = tmp.0.join("sg_docs.clonebox");

        let fp = AppFootprint {
            app_id: "sg_game".to_string(),
            app_name: "SavedGames Game".to_string(),
            version: Some("1.0".to_string()),
            icon_base64: None,
            install_location: None,
            runtime_size_bytes: 0,
            memory_items: vec![
                MemorySubItem {
                    subkey: "SavedGames_sg".to_string(),
                    label: "Saved Games".to_string(),
                    path: sg_dir.to_string_lossy().to_string(),
                    size_bytes: 19,
                    selected_by_default: true,
                    confidence: None,
                    reason: None,
                },
                MemorySubItem {
                    subkey: "Documents_sg".to_string(),
                    label: "Documents".to_string(),
                    path: docs_dir.to_string_lossy().to_string(),
                    size_bytes: 32,
                    selected_by_default: true,
                    confidence: None,
                    reason: None,
                },
                MemorySubItem {
                    subkey: "LocalLow_sg".to_string(),
                    label: "LocalLow".to_string(),
                    path: locallow_dir.to_string_lossy().to_string(),
                    size_bytes: 16,
                    selected_by_default: true,
                    confidence: None,
                    reason: None,
                },
            ],
            cache_paths: Vec::new(),
            registry_keys: Vec::new(),
            shortcuts: Vec::new(),
            env_vars: Vec::new(),
            linked_app_ids: Vec::new(),
            total_size_bytes: 67,
            relocation_items: Vec::new(),
            portability: None,
        };

        let pack_cfg = PackConfig {
            package_name: "SavedGamesBundle".to_string(),
            output_path: pkg_path.to_string_lossy().to_string(),
            app_ids: vec!["sg_game".to_string()],
            extra_paths: Vec::new(),
            extra_registry_keys: Vec::new(),
            extra_env_vars: Vec::new(),
            include_runtime: false,
            selected_memory_subkeys: HashMap::new(),
            include_cache: false,
            include_linked_components: false,
            compression_level: 6,
            password: None,
            export_sfx_exe: false,
            output_mode: Some(crate::models::PackOutputMode::CloneboxOnly),
            exclusion_globs: Vec::new(),
            include_runtime_snapshot: false,
            footprint_overrides: HashMap::new(),
            app_layer_selections: HashMap::new(),
            turbo_mode: true,
            create_system_restore_point: false,
            sfx_icon_base64: None,
            backup_env_before_pack: false,
            browser_password_csv_paths: HashMap::new(),
            compression_policy: crate::models::CompressionPolicy::FastSkip,
            compute_backend: crate::models::ComputeBackend::Cpu,
            priority: crate::models::JobPriority::Normal,
            max_workers: None,
            job_id: None,
            post_pack_cleanup_mode: crate::models::PostPackCleanupMode::None,
        };
        pack_bundle_sync(&pack_cfg, &[fp], None, None).expect("pack sg/docs bundle");

        // Verify stored archive manifest + block root metadata contain portable tokens (not raw machine paths)
        let mut raw_file = File::open(&pkg_path).unwrap();
        let (header, index) = format::read_archive_metadata(&mut raw_file).unwrap();
        let man_idx = index
            .blocks
            .iter()
            .position(|b| b.layer == "manifest")
            .unwrap();
        let man_bytes =
            format::read_block_verified(&mut raw_file, &header, man_idx, &index.blocks[man_idx], None)
                .unwrap();
        let raw_manifest: crate::models::PackageManifest =
            serde_json::from_slice(&man_bytes).unwrap();
        let raw_mem_paths = &raw_manifest.apps[0].memory_paths;
        assert!(
            raw_mem_paths
                .iter()
                .any(|m| m.subkey == "SavedGames_sg" && m.path.starts_with("{{SAVED_GAMES}}")),
            "expected {{{{SAVED_GAMES}}}} token in stored manifest memory_paths: {:?}",
            raw_mem_paths
        );
        assert!(
            raw_mem_paths
                .iter()
                .any(|m| m.subkey == "Documents_sg" && m.path.starts_with("{{DOCUMENTS}}")),
            "expected {{{{DOCUMENTS}}}} token in stored manifest memory_paths: {:?}",
            raw_mem_paths
        );
        assert!(
            raw_mem_paths
                .iter()
                .any(|m| m.subkey == "LocalLow_sg" && m.path.starts_with("{{LOCALAPPDATA_LOW}}")),
            "expected {{{{LOCALAPPDATA_LOW}}}} token in stored manifest memory_paths: {:?}",
            raw_mem_paths
        );

        let docs_blk_idx = index
            .blocks
            .iter()
            .position(|b| b.key == "sg_game.memory.Documents_sg")
            .unwrap();
        let docs_blk_bytes = format::read_block_verified(
            &mut raw_file,
            &header,
            docs_blk_idx,
            &index.blocks[docs_blk_idx],
            None,
        )
        .unwrap();
        let docs_entries = format::decode_entries(&docs_blk_bytes).unwrap();
        let docs_ini = docs_entries
            .iter()
            .find(|e| e.rel_path == "game.ini")
            .unwrap();
        assert!(
            String::from_utf8_lossy(&docs_ini.data).contains("SaveDir={{SAVED_GAMES}}\\"),
            "expected tokenized Saved Games path in game.ini: {}",
            String::from_utf8_lossy(&docs_ini.data)
        );

        // inspect_package_sync detokenizes preview paths for current host
        let insp = inspect_package_sync(&pkg_path.to_string_lossy(), None).expect("inspect");
        let preview_manifest = insp.manifest.expect("manifest");
        assert!(preview_manifest.apps[0]
            .memory_paths
            .iter()
            .any(|m| m.subkey == "SavedGames_sg" && m.path == sg_dir.to_string_lossy()));

        // 1. Default detokenized restore (no memory_dir_overrides) restores into Saved Games / Documents / LocalLow
        fs::remove_dir_all(&sg_dir).unwrap();
        fs::remove_dir_all(&docs_dir).unwrap();
        fs::remove_dir_all(&locallow_dir).unwrap();

        let default_res = restore_bundle_sync(
            &RestoreConfig {
                package_path: pkg_path.to_string_lossy().to_string(),
                password: None,
                mode: RestoreMode::MemoryOnly,
                selected_app_ids: vec!["sg_game".to_string()],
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
                turbo_mode: true,
                archive_cleanup_mode: crate::models::ArchiveCleanupMode::Keep,
                create_system_restore_point: false,
                backup_env_before_restore: false,
                apply_os_contracts: false,
            },
            None,
            None,
        )
        .expect("default detokenized restore");
        assert!(default_res.success, "restore failed: {:?}", default_res.error);
        assert_eq!(fs::read(sg_dir.join("save0.dat")).unwrap(), b"SAVED_GAMES_PAYLOAD");
        assert_eq!(fs::read(locallow_dir.join("unity.prefs")).unwrap(), b"LOCALLOW_PAYLOAD");
        assert_eq!(
            fs::read_to_string(docs_dir.join("game.ini")).unwrap(),
            format!("SaveDir={}\n", sg_dir.display())
        );

        // 2. Relocated restore with memory_dir_overrides + link_relocated_paths
        fs::remove_dir_all(&sg_dir).unwrap();
        fs::remove_dir_all(&docs_dir).unwrap();
        fs::remove_dir_all(&locallow_dir).unwrap();

        let dst_sg = tmp.0.join("restored_sg");
        let dst_docs = tmp.0.join("restored_docs");
        let dst_ll = tmp.0.join("restored_locallow");
        let mut mem_ov = HashMap::new();
        mem_ov.insert(
            "sg_game.SavedGames_sg".to_string(),
            dst_sg.to_string_lossy().to_string(),
        );
        mem_ov.insert(
            "sg_game.Documents_sg".to_string(),
            dst_docs.to_string_lossy().to_string(),
        );
        mem_ov.insert(
            "sg_game.LocalLow_sg".to_string(),
            dst_ll.to_string_lossy().to_string(),
        );

        let res = restore_bundle_sync(
            &RestoreConfig {
                package_path: pkg_path.to_string_lossy().to_string(),
                password: None,
                mode: RestoreMode::MemoryOnly,
                selected_app_ids: vec!["sg_game".to_string()],
                include_runtime: false,
                selected_memory_subkeys: HashMap::new(),
                include_cache: false,
                heavy_dir_overrides: HashMap::new(),
                install_root_overrides: HashMap::new(),
                memory_dir_overrides: mem_ov,
                link_relocated_paths: true,
                conflict_policy: ConflictPolicy::OverwriteWithBackup,
                update_env: false,
                rebuild_shortcuts: false,
                run_health_checks: false,
                app_layer_selections: HashMap::new(),
                turbo_mode: true,
                archive_cleanup_mode: crate::models::ArchiveCleanupMode::Keep,
                create_system_restore_point: false,
                backup_env_before_restore: false,
                apply_os_contracts: false,
            },
            None,
            None,
        )
        .expect("restore sg/docs with memory overrides");
        assert!(res.success, "restore failed: {:?}", res.error);
        assert_eq!(fs::read(dst_sg.join("save0.dat")).unwrap(), b"SAVED_GAMES_PAYLOAD");
        assert_eq!(fs::read(dst_ll.join("unity.prefs")).unwrap(), b"LOCALLOW_PAYLOAD");
        assert!(dst_docs.join("game.ini").is_file());
        #[cfg(target_os = "windows")]
        {
            assert!(res.created_junctions_count >= 3);
            assert_eq!(fs::read(sg_dir.join("save0.dat")).unwrap(), b"SAVED_GAMES_PAYLOAD");
            assert_eq!(fs::read(locallow_dir.join("unity.prefs")).unwrap(), b"LOCALLOW_PAYLOAD");
            // Remove NTFS junctions explicitly before TempDirGuard cleans dst_*
            let _ = crate::mover::remove_path_robust(&sg_dir);
            let _ = crate::mover::remove_path_robust(&docs_dir);
            let _ = crate::mover::remove_path_robust(&locallow_dir);
        }
    }

    #[test]
    fn per_app_layer_selections_pack_mixed_bundle_and_custom_restore_with_preflight() {
        let tmp = TempDirGuard::new("per_app_layers");

        // App 1: Full (Runtime + Memory + Cache)
        let app1_install = tmp.0.join("Program Files/AppOne");
        let app1_mem_a = tmp.0.join("AppData/AppOne/settings");
        let app1_mem_b = tmp.0.join("AppData/AppOne/plugins");
        let app1_cache = tmp.0.join("Cache/AppOne");
        fs::create_dir_all(&app1_install).unwrap();
        fs::create_dir_all(&app1_mem_a).unwrap();
        fs::create_dir_all(&app1_mem_b).unwrap();
        fs::create_dir_all(&app1_cache).unwrap();
        fs::write(app1_install.join("one.exe"), b"APP1_RUNTIME").unwrap();
        fs::write(app1_mem_a.join("cfg.json"), b"{\"ok\":true}").unwrap();
        fs::write(app1_mem_b.join("ext.dat"), b"PLUGIN_DATA").unwrap();
        fs::write(app1_cache.join("shader.bin"), b"APP1_CACHE").unwrap();

        // App 2: Has Runtime + Memory + Cache on disk, but we pack Memory Only!
        let app2_install = tmp.0.join("Program Files/AppTwo");
        let app2_mem_save = app2_install.join("saves");
        let app2_cache = tmp.0.join("Cache/AppTwo");
        fs::create_dir_all(&app2_mem_save).unwrap();
        fs::create_dir_all(&app2_cache).unwrap();
        fs::write(app2_install.join("two.exe"), b"APP2_RUNTIME_MUST_BE_EXCLUDED").unwrap();
        fs::write(app2_mem_save.join("slot0.sav"), b"APP2_SAVE_DATA").unwrap();
        fs::write(app2_cache.join("temp.cache"), b"APP2_CACHE_MUST_BE_EXCLUDED").unwrap();

        let fp1 = AppFootprint {
            app_id: "app_one".to_string(),
            app_name: "App One".to_string(),
            version: Some("1.0".to_string()),
            icon_base64: None,
            install_location: Some(app1_install.to_string_lossy().to_string()),
            runtime_size_bytes: 12,
            memory_items: vec![
                MemorySubItem {
                    subkey: "settings".to_string(),
                    label: "Settings".to_string(),
                    path: app1_mem_a.to_string_lossy().to_string(),
                    size_bytes: 11,
                    selected_by_default: true,
                    confidence: None,
                    reason: None,
                },
                MemorySubItem {
                    subkey: "plugins".to_string(),
                    label: "Plugins".to_string(),
                    path: app1_mem_b.to_string_lossy().to_string(),
                    size_bytes: 11,
                    selected_by_default: true,
                    confidence: None,
                    reason: None,
                },
            ],
            cache_paths: vec![HeavyDirInfo {
                id: "app1_cache".to_string(),
                label: "App1 Cache".to_string(),
                path: app1_cache.to_string_lossy().to_string(),
                size_bytes: 10,
                safety: RelocationSafety::Relocatable,
                env_var_name: None,
                description: None,
                confidence: None,
                reason: None,
            }],
            registry_keys: Vec::new(),
            shortcuts: Vec::new(),
            env_vars: Vec::new(),
            linked_app_ids: Vec::new(),
            total_size_bytes: 44,
            relocation_items: vec![HeavyDirInfo {
                id: "app_one_install".to_string(),
                label: "App One Install".to_string(),
                path: app1_install.to_string_lossy().to_string(),
                size_bytes: 12,
                safety: RelocationSafety::Relocatable,
                env_var_name: None,
                description: None,
                confidence: None,
                reason: None,
            }],
            portability: None,
        };

        let fp2 = AppFootprint {
            app_id: "app_two".to_string(),
            app_name: "App Two".to_string(),
            version: Some("2.0".to_string()),
            icon_base64: None,
            install_location: Some(app2_install.to_string_lossy().to_string()),
            runtime_size_bytes: 29,
            memory_items: vec![MemorySubItem {
                subkey: "InFolder_saves".to_string(),
                label: "Saves".to_string(),
                path: app2_mem_save.to_string_lossy().to_string(),
                size_bytes: 14,
                selected_by_default: true,
                confidence: None,
                reason: None,
            }],
            cache_paths: vec![HeavyDirInfo {
                id: "app2_cache".to_string(),
                label: "App2 Cache".to_string(),
                path: app2_cache.to_string_lossy().to_string(),
                size_bytes: 26,
                safety: RelocationSafety::Relocatable,
                env_var_name: None,
                description: None,
                confidence: None,
                reason: None,
            }],
            registry_keys: Vec::new(),
            shortcuts: Vec::new(),
            env_vars: Vec::new(),
            linked_app_ids: Vec::new(),
            total_size_bytes: 69,
            relocation_items: vec![HeavyDirInfo {
                id: "app_two_install".to_string(),
                label: "App Two Install".to_string(),
                path: app2_install.to_string_lossy().to_string(),
                size_bytes: 29,
                safety: RelocationSafety::Relocatable,
                env_var_name: None,
                description: None,
                confidence: None,
                reason: None,
            }],
            portability: None,
        };

        let mut pack_layers = HashMap::new();
        pack_layers.insert(
            "app_one".to_string(),
            crate::models::AppLayerSelection {
                include_runtime: true,
                include_cache: true,
                include_registry: true,
                include_shortcuts: true,
                selected_memory_subkeys: Some(vec!["settings".to_string()]),
            },
        );
        pack_layers.insert(
            "app_two".to_string(),
            crate::models::AppLayerSelection {
                include_runtime: false,
                include_cache: false,
                include_registry: false,
                include_shortcuts: false,
                selected_memory_subkeys: Some(vec!["InFolder_saves".to_string()]),
            },
        );

        let pkg_path = tmp.0.join("mixed_layers.clonebox");
        let pack_cfg = PackConfig {
            package_name: "MixedLayers".to_string(),
            output_path: pkg_path.to_string_lossy().to_string(),
            app_ids: vec!["app_one".to_string(), "app_two".to_string()],
            extra_paths: Vec::new(),
            extra_registry_keys: Vec::new(),
            extra_env_vars: Vec::new(),
            include_runtime: true,
            selected_memory_subkeys: HashMap::new(),
            include_cache: true,
            include_linked_components: false,
            compression_level: 6,
            password: None,
            export_sfx_exe: false,
            output_mode: Some(crate::models::PackOutputMode::CloneboxOnly),
            exclusion_globs: Vec::new(),
            include_runtime_snapshot: false,
            footprint_overrides: HashMap::new(),
            app_layer_selections: pack_layers,
            turbo_mode: true,
            create_system_restore_point: false,
            sfx_icon_base64: None,
            backup_env_before_pack: false,
            browser_password_csv_paths: HashMap::new(),
            compression_policy: crate::models::CompressionPolicy::FastSkip,
            compute_backend: crate::models::ComputeBackend::Cpu,
            priority: crate::models::JobPriority::Normal,
            max_workers: None,
            job_id: None,
            post_pack_cleanup_mode: crate::models::PostPackCleanupMode::None,
        };
        pack_bundle_sync(&pack_cfg, &[fp1, fp2], None, None).expect("pack mixed bundle");

        let insp = inspect_package_sync(&pkg_path.to_string_lossy(), None).expect("inspect");
        assert!(insp.blocks.iter().any(|b| b.key == "app_one.runtime"));
        assert!(insp.blocks.iter().any(|b| b.key == "app_one.memory.settings"));
        assert!(!insp.blocks.iter().any(|b| b.key == "app_one.memory.plugins"));
        assert!(insp.blocks.iter().any(|b| b.key == "app_one.cache"));
        assert!(!insp.blocks.iter().any(|b| b.key == "app_two.runtime"));
        assert!(!insp.blocks.iter().any(|b| b.key == "app_two.cache"));
        assert!(insp
            .blocks
            .iter()
            .any(|b| b.key == "app_two.memory.InFolder_saves"));

        let manifest = insp.manifest.expect("manifest");
        assert!(
            !manifest.heavy_dirs.iter().any(|hd| hd.id == "app2_cache" || hd.id == "app_two_install"),
            "app_two runtime/cache heavy dirs must not be emitted when not packed: {:?}",
            manifest.heavy_dirs
        );

        // Now test Custom restore + preflight:
        // Select app_one Memory ONLY (include_runtime=false, include_cache=false) + app_two Memory ONLY
        let mut restore_layers = HashMap::new();
        restore_layers.insert(
            "app_one".to_string(),
            crate::models::AppLayerSelection {
                include_runtime: false,
                include_cache: false,
                include_registry: false,
                include_shortcuts: false,
                selected_memory_subkeys: Some(vec!["settings".to_string()]),
            },
        );
        restore_layers.insert(
            "app_two".to_string(),
            crate::models::AppLayerSelection {
                include_runtime: false,
                include_cache: false,
                include_registry: false,
                include_shortcuts: false,
                selected_memory_subkeys: Some(vec!["InFolder_saves".to_string()]),
            },
        );

        let dst_app1_mem = tmp.0.join("Restored/AppOne/settings");
        let dst_app2_mem = tmp.0.join("Restored/AppTwo/saves");
        let dst_app1_install = tmp.0.join("Restored/AppOne/Program Files");
        let mut mem_ov = HashMap::new();
        mem_ov.insert(
            "app_one.settings".to_string(),
            dst_app1_mem.to_string_lossy().to_string(),
        );
        mem_ov.insert(
            "app_two.InFolder_saves".to_string(),
            dst_app2_mem.to_string_lossy().to_string(),
        );
        let mut install_ov = HashMap::new();
        install_ov.insert(
            "app_one".to_string(),
            dst_app1_install.to_string_lossy().to_string(),
        );
        let mut heavy_ov = HashMap::new();
        heavy_ov.insert(
            "app1_cache".to_string(),
            tmp.0.join("Restored/AppOne/Cache").to_string_lossy().to_string(),
        );

        let mem_only_custom_cfg = RestoreConfig {
            package_path: pkg_path.to_string_lossy().to_string(),
            password: None,
            mode: RestoreMode::Custom,
            selected_app_ids: vec!["app_one".to_string(), "app_two".to_string()],
            include_runtime: true,
            selected_memory_subkeys: HashMap::new(),
            include_cache: true,
            heavy_dir_overrides: heavy_ov.clone(),
            install_root_overrides: install_ov.clone(),
            memory_dir_overrides: mem_ov.clone(),
            link_relocated_paths: false,
            conflict_policy: ConflictPolicy::OverwriteWithBackup,
            update_env: false,
            rebuild_shortcuts: false,
            run_health_checks: false,
            app_layer_selections: restore_layers.clone(),
            turbo_mode: true,
            archive_cleanup_mode: crate::models::ArchiveCleanupMode::Keep,
            create_system_restore_point: false,
            backup_env_before_restore: false,
            apply_os_contracts: false,
        };

        // Preflight must NOT require Admin for Program Files when app_one runtime is disabled!
        let preflight = preflight_restore_sync(&mem_only_custom_cfg).expect("preflight");
        assert!(
            !preflight.requires_admin,
            "Memory-only per-app selection must not flag Program Files UAC admin requirement"
        );
        let target_paths = restorer::collect_preflight_target_paths(&mem_only_custom_cfg, &manifest);
        assert!(
            target_paths.is_empty(),
            "runtime/cache overrides must not be checked when runtime+cache are off: {:?}",
            target_paths
        );

        let res_mem = restore_bundle_sync(&mem_only_custom_cfg, None, None).expect("restore mem only");
        assert!(res_mem.success);
        assert_eq!(fs::read(dst_app1_mem.join("cfg.json")).unwrap(), b"{\"ok\":true}");
        assert_eq!(fs::read(dst_app2_mem.join("slot0.sav")).unwrap(), b"APP2_SAVE_DATA");
        assert!(!dst_app1_install.exists());
        assert!(!tmp.0.join("Restored/AppOne/Cache").exists());

        // Now switch app_one to Runtime Only (no memory, no cache) in Custom mode
        restore_layers.insert(
            "app_one".to_string(),
            crate::models::AppLayerSelection {
                include_runtime: true,
                include_cache: false,
                include_registry: false,
                include_shortcuts: false,
                selected_memory_subkeys: Some(Vec::new()),
            },
        );
        let runtime_only_cfg = RestoreConfig {
            selected_app_ids: vec!["app_one".to_string()],
            app_layer_selections: restore_layers,
            turbo_mode: true,
            memory_dir_overrides: HashMap::new(),
            ..mem_only_custom_cfg
        };
        let target_paths_rt = restorer::collect_preflight_target_paths(&runtime_only_cfg, &manifest);
        assert!(target_paths_rt.iter().any(|p| p.contains("Program Files")));
        let res_rt = restore_bundle_sync(&runtime_only_cfg, None, None).expect("restore app_one runtime");
        assert!(res_rt.success);
        assert_eq!(fs::read(dst_app1_install.join("one.exe")).unwrap(), b"APP1_RUNTIME");
        assert!(!tmp.0.join("Restored/AppOne/Cache").exists());
    }

    #[test]
    fn streaming_multipart_pack_splits_large_layers_verifies_and_restores_cleanly() {
        let tmp = TempDirGuard::new("streaming_multipart");
        let rt_dir = tmp.0.join("BigGame/Install");
        let mem_dir = tmp.0.join("BigGame/Saves");
        let cache_dir = tmp.0.join("BigGame/Shaders");
        let out_dir = tmp.0.join("Output");
        fs::create_dir_all(&rt_dir).unwrap();
        fs::create_dir_all(&mem_dir).unwrap();
        fs::create_dir_all(&cache_dir).unwrap();
        fs::create_dir_all(&out_dir).unwrap();

        // Write 4 files per layer (> 16 KB each) so 32 KB limit produces >= 3 parts per layer
        let mut expected_rt = Vec::new();
        let mut expected_mem = Vec::new();
        let mut expected_cache = Vec::new();
        for i in 0..4u8 {
            let rt_bytes = vec![0x10 + i; 20 * 1024];
            let mem_bytes = vec![0x40 + i; 20 * 1024];
            let cache_bytes = vec![0x80 + i; 20 * 1024];
            fs::write(rt_dir.join(format!("pak_{}.bin", i)), &rt_bytes).unwrap();
            fs::write(mem_dir.join(format!("slot_{}.sav", i)), &mem_bytes).unwrap();
            fs::write(cache_dir.join(format!("dx_{}.cache", i)), &cache_bytes).unwrap();
            expected_rt.push((format!("pak_{}.bin", i), rt_bytes));
            expected_mem.push((format!("slot_{}.sav", i), mem_bytes));
            expected_cache.push((format!("dx_{}.cache", i), cache_bytes));
        }

        let fp = AppFootprint {
            app_id: "big_game".to_string(),
            app_name: "Big Game".to_string(),
            version: Some("1.0".to_string()),
            icon_base64: None,
            install_location: Some(rt_dir.to_string_lossy().to_string()),
            runtime_size_bytes: 80 * 1024,
            memory_items: vec![MemorySubItem {
                subkey: "Saves".to_string(),
                label: "Saves".to_string(),
                path: mem_dir.to_string_lossy().to_string(),
                size_bytes: 80 * 1024,
                selected_by_default: true,
                confidence: None,
                reason: None,
            }],
            cache_paths: vec![HeavyDirInfo {
                id: "shaders".to_string(),
                label: "Shaders".to_string(),
                path: cache_dir.to_string_lossy().to_string(),
                size_bytes: 80 * 1024,
                safety: RelocationSafety::Relocatable,
                env_var_name: None,
                description: None,
                confidence: None,
                reason: None,
            }],
            registry_keys: Vec::new(),
            shortcuts: Vec::new(),
            env_vars: Vec::new(),
            linked_app_ids: Vec::new(),
            total_size_bytes: 240 * 1024,
            relocation_items: Vec::new(),
            portability: None,
        };

        let pkg_path = out_dir.join("multipart.clonebox");
        let pack_cfg = PackConfig {
            package_name: "MultiPartBundle".to_string(),
            output_path: pkg_path.to_string_lossy().to_string(),
            app_ids: vec!["big_game".to_string()],
            extra_paths: Vec::new(),
            extra_registry_keys: Vec::new(),
            extra_env_vars: Vec::new(),
            include_runtime: true,
            selected_memory_subkeys: HashMap::new(),
            include_cache: true,
            include_linked_components: false,
            compression_level: 6,
            password: Some("StreamPart#2026".to_string()),
            export_sfx_exe: false,
            output_mode: Some(crate::models::PackOutputMode::CloneboxOnly),
            exclusion_globs: Vec::new(),
            include_runtime_snapshot: false,
            footprint_overrides: HashMap::new(),
            app_layer_selections: HashMap::new(),
            turbo_mode: true,
            create_system_restore_point: false,
            sfx_icon_base64: None,
            backup_env_before_pack: false,
            browser_password_csv_paths: HashMap::new(),
            compression_policy: crate::models::CompressionPolicy::FastSkip,
            compute_backend: crate::models::ComputeBackend::Cpu,
            priority: crate::models::JobPriority::Normal,
            max_workers: None,
            job_id: None,
            post_pack_cleanup_mode: crate::models::PostPackCleanupMode::None,
        };

        let res = packer::pack_bundle_with_options(
            &pack_cfg,
            &[fp],
            None,
            None,
            "test-multipart",
            32 * 1024, // force splitting every ~32 KiB
            None,
        )
        .expect("multipart encrypted streaming pack succeeds");

        // Zero leftover .tmp files in output directory
        for entry in fs::read_dir(&out_dir).unwrap().flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            assert!(!name.contains(".tmp."), "unexpected leftover temp file: {}", name);
        }

        let insp = inspect_package_sync(&res.package_path, Some("StreamPart#2026")).expect("inspect");
        let rt_parts: Vec<_> = insp
            .blocks
            .iter()
            .filter(|b| b.app_id == "big_game" && b.layer == "runtime")
            .collect();
        let mem_parts: Vec<_> = insp
            .blocks
            .iter()
            .filter(|b| b.app_id == "big_game" && b.layer == "memory")
            .collect();
        let cache_parts: Vec<_> = insp
            .blocks
            .iter()
            .filter(|b| b.app_id == "big_game" && b.layer == "cache")
            .collect();
        assert!(rt_parts.len() >= 3, "expected >=3 runtime parts, got {}", rt_parts.len());
        assert!(mem_parts.len() >= 3, "expected >=3 memory parts, got {}", mem_parts.len());
        assert!(cache_parts.len() >= 3, "expected >=3 cache parts, got {}", cache_parts.len());
        assert!(mem_parts.iter().all(|b| b.subkey.as_deref() == Some("Saves")));

        let verify_res = verify_package_integrity_sync(&res.package_path, Some("StreamPart#2026"), None, None)
            .expect("verify multipart");
        assert!(verify_res.valid);
        assert!(verify_res.failed_blocks.is_empty());

        // Restore in MemoryOnly mode first (verify memory parts restore cleanly to override path)
        let dst_mem_only = tmp.0.join("RestoreMemOnly");
        let mut mem_ov_only = HashMap::new();
        mem_ov_only.insert(
            "big_game.Saves".to_string(),
            dst_mem_only.to_string_lossy().to_string(),
        );
        let mem_res = restore_bundle_sync(
            &RestoreConfig {
                package_path: res.package_path.clone(),
                password: Some("StreamPart#2026".to_string()),
                mode: RestoreMode::MemoryOnly,
                selected_app_ids: vec!["big_game".to_string()],
                include_runtime: false,
                selected_memory_subkeys: HashMap::new(),
                include_cache: false,
                heavy_dir_overrides: HashMap::new(),
                install_root_overrides: HashMap::new(),
                memory_dir_overrides: mem_ov_only,
                link_relocated_paths: false,
                conflict_policy: ConflictPolicy::OverwriteWithBackup,
                update_env: false,
                rebuild_shortcuts: false,
                run_health_checks: false,
                app_layer_selections: HashMap::new(),
                turbo_mode: true,
                archive_cleanup_mode: crate::models::ArchiveCleanupMode::Keep,
                create_system_restore_point: false,
                backup_env_before_restore: false,
                apply_os_contracts: false,
            },
            None,
            None,
        )
        .expect("memory_only multipart restore");
        assert!(mem_res.success);
        for (name, bytes) in &expected_mem {
            assert_eq!(fs::read(dst_mem_only.join(name)).unwrap(), *bytes);
        }

        // Restore in Full mode (all runtime + memory + cache parts)
        let dst_rt = tmp.0.join("RestoreFull/Install");
        let dst_mem = tmp.0.join("RestoreFull/Saves");
        let dst_cache = tmp.0.join("RestoreFull/Shaders");
        let mut install_ov = HashMap::new();
        install_ov.insert("big_game".to_string(), dst_rt.to_string_lossy().to_string());
        let mut mem_ov = HashMap::new();
        mem_ov.insert("big_game.Saves".to_string(), dst_mem.to_string_lossy().to_string());
        let mut heavy_ov = HashMap::new();
        heavy_ov.insert("shaders".to_string(), dst_cache.to_string_lossy().to_string());

        let full_res = restore_bundle_sync(
            &RestoreConfig {
                package_path: res.package_path,
                password: Some("StreamPart#2026".to_string()),
                mode: RestoreMode::Full,
                selected_app_ids: vec!["big_game".to_string()],
                include_runtime: true,
                selected_memory_subkeys: HashMap::new(),
                include_cache: true,
                heavy_dir_overrides: heavy_ov,
                install_root_overrides: install_ov,
                memory_dir_overrides: mem_ov,
                link_relocated_paths: false,
                conflict_policy: ConflictPolicy::OverwriteWithBackup,
                update_env: false,
                rebuild_shortcuts: false,
                run_health_checks: false,
                app_layer_selections: HashMap::new(),
                turbo_mode: true,
                archive_cleanup_mode: crate::models::ArchiveCleanupMode::Keep,
                create_system_restore_point: false,
                backup_env_before_restore: false,
                apply_os_contracts: false,
            },
            None,
            None,
        )
        .expect("full multipart restore");
        assert!(full_res.success);
        for (name, bytes) in &expected_rt {
            assert_eq!(fs::read(dst_rt.join(name)).unwrap(), *bytes);
        }
        for (name, bytes) in &expected_mem {
            assert_eq!(fs::read(dst_mem.join(name)).unwrap(), *bytes);
        }
        for (name, bytes) in &expected_cache {
            assert_eq!(fs::read(dst_cache.join(name)).unwrap(), *bytes);
        }
    }

    #[test]
    fn pre_pack_drive_free_space_guard_aborts_before_creating_temp_files() {
        let tmp = TempDirGuard::new("disk_guard");
        let src_dir = tmp.0.join("src");
        let out_dir = tmp.0.join("out_never_created");
        fs::create_dir_all(&src_dir).unwrap();
        fs::write(src_dir.join("game.bin"), vec![0xAB; 512 * 1024]).unwrap();

        let fp = AppFootprint {
            app_id: "huge_game".to_string(),
            app_name: "Huge Game".to_string(),
            version: None,
            icon_base64: None,
            install_location: Some(src_dir.to_string_lossy().to_string()),
            runtime_size_bytes: 512 * 1024,
            memory_items: Vec::new(),
            cache_paths: Vec::new(),
            registry_keys: Vec::new(),
            shortcuts: Vec::new(),
            env_vars: Vec::new(),
            linked_app_ids: Vec::new(),
            total_size_bytes: 512 * 1024,
            relocation_items: Vec::new(),
            portability: None,
        };

        let pkg_path = out_dir.join("huge.clonebox");
        let pack_cfg = PackConfig {
            package_name: "HugeGuard".to_string(),
            output_path: pkg_path.to_string_lossy().to_string(),
            app_ids: vec!["huge_game".to_string()],
            extra_paths: Vec::new(),
            extra_registry_keys: Vec::new(),
            extra_env_vars: Vec::new(),
            include_runtime: true,
            selected_memory_subkeys: HashMap::new(),
            include_cache: false,
            include_linked_components: false,
            compression_level: 6,
            password: None,
            export_sfx_exe: false,
            output_mode: Some(crate::models::PackOutputMode::Both),
            exclusion_globs: Vec::new(),
            include_runtime_snapshot: false,
            footprint_overrides: HashMap::new(),
            app_layer_selections: HashMap::new(),
            turbo_mode: true,
            create_system_restore_point: false,
            sfx_icon_base64: None,
            backup_env_before_pack: false,
            browser_password_csv_paths: HashMap::new(),
            compression_policy: crate::models::CompressionPolicy::FastSkip,
            compute_backend: crate::models::ComputeBackend::Cpu,
            priority: crate::models::JobPriority::Normal,
            max_workers: None,
            job_id: None,
            post_pack_cleanup_mode: crate::models::PostPackCleanupMode::None,
        };

        let err = packer::pack_bundle_with_options(
            &pack_cfg,
            &[fp],
            None,
            None,
            "test-guard",
            packer::DEFAULT_STREAMING_PART_RAW_LIMIT,
            Some(("D:", 1024)), // simulate 1 KB free space
        )
        .expect_err("must abort when free disk space is insufficient");

        assert!(
            err.starts_with("[INSUFFICIENT_DISK_SPACE]"),
            "expected [INSUFFICIENT_DISK_SPACE] error, got: {}",
            err
        );
        assert!(err.contains("D:"));
        assert!(
            !out_dir.exists(),
            "output directory and .tmp files must NOT be created when disk guard aborts"
        );
        assert!(!pkg_path.exists());
    }

    #[test]
    fn turbo_parallel_pack_and_restore_preserves_integrity_and_enforces_restore_disk_guard() {
        let tmp = TempDirGuard::new("turbo_parallel");
        let src_dir = tmp.0.join("src_app");
        let out_dir = tmp.0.join("pkg_out");
        let restore_dir = tmp.0.join("restored_app");
        fs::create_dir_all(&src_dir).unwrap();
        fs::create_dir_all(&out_dir).unwrap();

        let text_payload = b"CloneBox parallel engine line 1234567890!\n".repeat(4_000);
        fs::write(src_dir.join("readme.txt"), &text_payload).unwrap();

        // High-entropy random buffer exercises CODEC_RAW incompressible skip across worker pool
        let mut rand_payload = Vec::with_capacity(320 * 1024);
        let mut st: u64 = 0xCAFE_BABE_1234_5678;
        for _ in 0..(320 * 1024) {
            st = st.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            rand_payload.push((st >> 32) as u8);
        }
        fs::write(src_dir.join("assets.pak"), &rand_payload).unwrap();

        let fp = AppFootprint {
            app_id: "turbo_app".to_string(),
            app_name: "Turbo App".to_string(),
            version: None,
            icon_base64: None,
            install_location: Some(src_dir.to_string_lossy().to_string()),
            runtime_size_bytes: (text_payload.len() + rand_payload.len()) as u64,
            memory_items: Vec::new(),
            cache_paths: Vec::new(),
            registry_keys: Vec::new(),
            shortcuts: Vec::new(),
            env_vars: Vec::new(),
            linked_app_ids: Vec::new(),
            total_size_bytes: (text_payload.len() + rand_payload.len()) as u64,
            relocation_items: Vec::new(),
            portability: None,
        };

        let pkg_path = out_dir.join("turbo.clonebox");
        let pack_cfg = PackConfig {
            package_name: "TurboApp".to_string(),
            output_path: pkg_path.to_string_lossy().to_string(),
            app_ids: vec!["turbo_app".to_string()],
            extra_paths: Vec::new(),
            extra_registry_keys: Vec::new(),
            extra_env_vars: Vec::new(),
            include_runtime: true,
            selected_memory_subkeys: HashMap::new(),
            include_cache: false,
            include_linked_components: false,
            compression_level: 15,
            password: Some("TurboPass!123".to_string()),
            export_sfx_exe: false,
            output_mode: Some(crate::models::PackOutputMode::CloneboxOnly),
            exclusion_globs: Vec::new(),
            include_runtime_snapshot: false,
            footprint_overrides: HashMap::new(),
            app_layer_selections: HashMap::new(),
            turbo_mode: true,
            create_system_restore_point: false,
            sfx_icon_base64: None,
            backup_env_before_pack: false,
            browser_password_csv_paths: HashMap::new(),
            compression_policy: crate::models::CompressionPolicy::FastSkip,
            compute_backend: crate::models::ComputeBackend::Cpu,
            priority: crate::models::JobPriority::Normal,
            max_workers: None,
            job_id: None,
            post_pack_cleanup_mode: crate::models::PostPackCleanupMode::None,
        };

        let pack_res = packer::pack_bundle_with_options(
            &pack_cfg,
            &[fp],
            None,
            None,
            "test-turbo-pack",
            96 * 1024, // force multiple parallel compressed parts
            None,
        )
        .expect("parallel pack succeeds");
        assert!(pack_res.block_count >= 3);
        assert!(pkg_path.exists());

        let mut install_ov = HashMap::new();
        install_ov.insert(
            "turbo_app".to_string(),
            restore_dir.to_string_lossy().to_string(),
        );
        let target_drv = format!(
            "{}:",
            restore_dir
                .to_string_lossy()
                .chars()
                .next()
                .unwrap_or('C')
                .to_ascii_uppercase()
        );

        let restore_cfg = RestoreConfig {
            package_path: pkg_path.to_string_lossy().to_string(),
            password: Some("TurboPass!123".to_string()),
            mode: RestoreMode::Full,
            conflict_policy: ConflictPolicy::OverwriteWithBackup,
            selected_app_ids: vec!["turbo_app".to_string()],
            selected_memory_subkeys: HashMap::new(),
            app_layer_selections: HashMap::new(),
            include_runtime: true,
            include_cache: false,
            heavy_dir_overrides: HashMap::new(),
            install_root_overrides: install_ov,
            memory_dir_overrides: HashMap::new(),
            link_relocated_paths: false,
            update_env: false,
            rebuild_shortcuts: false,
            run_health_checks: false,
            turbo_mode: true,
            archive_cleanup_mode: crate::models::ArchiveCleanupMode::Keep,
            create_system_restore_point: false,
            backup_env_before_restore: false,
            apply_os_contracts: false,
        };

        // 1) Insufficient disk space must abort BEFORE creating target directory or restoring files
        let guard_err = restorer::restore_bundle_with_options(
            &restore_cfg,
            None,
            None,
            "test-restore-guard",
            None,
            Some((target_drv.as_str(), 1024)),
        )
        .expect_err("restore must reject insufficient free space");
        assert!(
            guard_err.starts_with("[INSUFFICIENT_DISK_SPACE]"),
            "expected [INSUFFICIENT_DISK_SPACE], got: {}",
            guard_err
        );
        assert!(
            !restore_dir.exists(),
            "restore target directory must not be created when disk guard fails"
        );

        // 2) Full parallel restore verifies integrity across all parts
        let restore_res = restorer::restore_bundle_with_options(
            &restore_cfg,
            None,
            None,
            "test-turbo-restore",
            None,
            None,
        )
        .expect("parallel restore succeeds");
        assert!(restore_res.success);
        assert_eq!(restore_res.restored_files_count, 2);
        assert_eq!(fs::read(restore_dir.join("readme.txt")).unwrap(), text_payload);
        assert_eq!(fs::read(restore_dir.join("assets.pak")).unwrap(), rand_payload);
    }

    fn make_simple_footprint(app_id: &str, app_name: &str, install_dir: &Path) -> AppFootprint {
        AppFootprint {
            app_id: app_id.to_string(),
            app_name: app_name.to_string(),
            version: Some("1.0.0".to_string()),
            icon_base64: None,
            install_location: Some(install_dir.to_string_lossy().to_string()),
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
        }
    }

    #[test]
    fn streaming_large_file_chunks_pack_verify_restore_and_rollback() {
        let tmp = TempDirGuard::new("large_file_chunks");
        let src_dir = tmp.0.join("src");
        let dst_dir = tmp.0.join("dst");
        let pkg_path = tmp.0.join("large_chunk.clonebox");
        fs::create_dir_all(&src_dir).unwrap();

        // 18 MiB + 12345 bytes -> strictly exceeds 16 MiB LARGE_FILE_CHUNK_BYTES
        let total_len = 18 * 1024 * 1024 + 12345;
        let mut big_data = vec![0u8; total_len];
        for (i, b) in big_data.iter_mut().enumerate() {
            *b = ((i * 31) ^ (i >> 8)) as u8;
        }
        let expected_sha = format::sha256_hex(&big_data);
        fs::write(src_dir.join("huge.bin"), &big_data).unwrap();
        drop(big_data);

        let fp = make_simple_footprint("chunk_app", "Chunk App", &src_dir);
        let pack_cfg = PackConfig {
            package_name: "LargeChunkTest".to_string(),
            output_path: pkg_path.to_string_lossy().to_string(),
            app_ids: vec!["chunk_app".to_string()],
            extra_paths: Vec::new(),
            extra_registry_keys: Vec::new(),
            extra_env_vars: Vec::new(),
            include_runtime: true,
            selected_memory_subkeys: HashMap::new(),
            include_cache: false,
            include_linked_components: false,
            compression_level: 3,
            password: None,
            export_sfx_exe: false,
            output_mode: Some(crate::models::PackOutputMode::CloneboxOnly),
            exclusion_globs: Vec::new(),
            include_runtime_snapshot: false,
            footprint_overrides: HashMap::new(),
            app_layer_selections: HashMap::new(),
            turbo_mode: true,
            create_system_restore_point: false,
            sfx_icon_base64: None,
            backup_env_before_pack: false,
            browser_password_csv_paths: HashMap::new(),
            compression_policy: crate::models::CompressionPolicy::FastSkip,
            compute_backend: crate::models::ComputeBackend::Cpu,
            priority: crate::models::JobPriority::Normal,
            max_workers: None,
            job_id: None,
            post_pack_cleanup_mode: crate::models::PostPackCleanupMode::None,
        };
        pack_bundle_sync(&pack_cfg, &[fp], None, None).expect("pack >16 MiB file");

        let insp = inspect_package_sync(&pkg_path.to_string_lossy(), None).expect("inspect");
        let rt_parts: Vec<_> = insp
            .blocks
            .iter()
            .filter(|b| b.app_id == "chunk_app" && b.layer == "runtime")
            .collect();
        assert!(rt_parts.len() >= 2, "expected >=2 chunk parts, got {}", rt_parts.len());

        let verify = verify_package_integrity_sync(&pkg_path.to_string_lossy(), None, None, None)
            .expect("verify");
        assert!(verify.valid);

        let mut install_ov = HashMap::new();
        install_ov.insert("chunk_app".to_string(), dst_dir.to_string_lossy().to_string());
        let restore_cfg = RestoreConfig {
            package_path: pkg_path.to_string_lossy().to_string(),
            password: None,
            mode: RestoreMode::Full,
            selected_app_ids: vec!["chunk_app".to_string()],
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
            archive_cleanup_mode: crate::models::ArchiveCleanupMode::Keep,
            create_system_restore_point: false,
            backup_env_before_restore: false,
            apply_os_contracts: false,
        };

        let res = restore_bundle_sync(&restore_cfg, None, None).expect("restore chunked file");
        assert!(res.success, "restore failed: {:?}", res.error);
        let restored_bytes = fs::read(dst_dir.join("huge.bin")).unwrap();
        assert_eq!(restored_bytes.len(), total_len);
        assert_eq!(format::sha256_hex(&restored_bytes), expected_sha);

        // Rollback check on pre-existing file
        fs::write(dst_dir.join("huge.bin"), b"PRE_EXISTING_SMALL").unwrap();
        let rb_res = restorer::restore_bundle_with_hook(
            &restore_cfg,
            None,
            None,
            "chunk-rb",
            Some(&|| Err("Simulated post-chunk failure".to_string())),
        )
        .expect("rollback returns RestoreResult");
        assert!(!rb_res.success);
        assert!(rb_res.rolled_back);
        assert_eq!(fs::read(dst_dir.join("huge.bin")).unwrap(), b"PRE_EXISTING_SMALL");
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn internal_relative_symlinks_and_junctions_preserved_while_external_skipped() {
        let tmp = TempDirGuard::new("internal_symlinks");
        let src_dir = tmp.0.join("app_src");
        let outside_dir = tmp.0.join("outside_secret");
        let dst_dir = tmp.0.join("app_restored");
        let pkg_path = tmp.0.join("symlink_pkg.clonebox");

        fs::create_dir_all(src_dir.join("data")).unwrap();
        fs::create_dir_all(&outside_dir).unwrap();
        fs::write(src_dir.join("data/mods.txt"), b"MOD_PAYLOAD_V1").unwrap();
        fs::write(outside_dir.join("secret.txt"), b"OUTSIDE_MUST_NOT_PACK").unwrap();

        let internal_link = src_dir.join("active_mods");
        let external_link = src_dir.join("external_escape");
        crate::mover::create_ntfs_junction(&internal_link, &src_dir.join("data"))
            .expect("create internal junction");
        crate::mover::create_ntfs_junction(&external_link, &outside_dir)
            .expect("create external junction");

        let fp = make_simple_footprint("sym_app", "Sym App", &src_dir);
        let pack_cfg = PackConfig {
            package_name: "SymTest".to_string(),
            output_path: pkg_path.to_string_lossy().to_string(),
            app_ids: vec!["sym_app".to_string()],
            extra_paths: Vec::new(),
            extra_registry_keys: Vec::new(),
            extra_env_vars: Vec::new(),
            include_runtime: true,
            selected_memory_subkeys: HashMap::new(),
            include_cache: false,
            include_linked_components: false,
            compression_level: 6,
            password: None,
            export_sfx_exe: false,
            output_mode: Some(crate::models::PackOutputMode::CloneboxOnly),
            exclusion_globs: Vec::new(),
            include_runtime_snapshot: false,
            footprint_overrides: HashMap::new(),
            app_layer_selections: HashMap::new(),
            turbo_mode: true,
            create_system_restore_point: false,
            sfx_icon_base64: None,
            backup_env_before_pack: false,
            browser_password_csv_paths: HashMap::new(),
            compression_policy: crate::models::CompressionPolicy::FastSkip,
            compute_backend: crate::models::ComputeBackend::Cpu,
            priority: crate::models::JobPriority::Normal,
            max_workers: None,
            job_id: None,
            post_pack_cleanup_mode: crate::models::PostPackCleanupMode::None,
        };
        pack_bundle_sync(&pack_cfg, &[fp], None, None).expect("pack internal junction");

        // Remove source links cleanly and restore to a brand-new location
        let _ = crate::mover::remove_path_robust(&internal_link);
        let _ = crate::mover::remove_path_robust(&external_link);
        fs::remove_dir_all(&src_dir).unwrap();

        let mut install_ov = HashMap::new();
        install_ov.insert("sym_app".to_string(), dst_dir.to_string_lossy().to_string());
        let res = restore_bundle_sync(
            &RestoreConfig {
                package_path: pkg_path.to_string_lossy().to_string(),
                password: None,
                mode: RestoreMode::Full,
                selected_app_ids: vec!["sym_app".to_string()],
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
                archive_cleanup_mode: crate::models::ArchiveCleanupMode::Keep,
                create_system_restore_point: false,
                backup_env_before_restore: false,
                apply_os_contracts: false,
            },
            None,
            None,
        )
        .expect("restore internal junction");
        assert!(res.success, "restore failed: {:?}", res.error);
        assert!(
            !dst_dir.join("external_escape").exists(),
            "external junction must not be packed"
        );
        assert!(
            fs::symlink_metadata(dst_dir.join("active_mods"))
                .map(|m| m.file_type().is_symlink())
                .unwrap_or(false),
            "internal link must be restored as symlink/junction"
        );
        assert_eq!(
            fs::read(dst_dir.join("active_mods/mods.txt")).unwrap(),
            b"MOD_PAYLOAD_V1"
        );
        let _ = crate::mover::remove_path_robust(&dst_dir.join("active_mods"));
    }

    #[test]
    fn pe_import_dll_diagnostic_detects_missing_vcruntime140() {
        let tmp = TempDirGuard::new("pe_dll_diag");
        let exe_path = tmp.0.join("sample_game.exe");

        // Build minimal PE32+ image with 1 `.idata` section containing 1 import descriptor
        let mut pe = vec![0u8; 0x600];
        pe[0..2].copy_from_slice(b"MZ");
        pe[0x3C..0x40].copy_from_slice(&0x80u32.to_le_bytes()); // e_lfanew
        pe[0x80..0x84].copy_from_slice(b"PE\0\0");
        // COFF Header at 0x84: Machine = x64 (0x8664), NumberOfSections = 1, SizeOfOptionalHeader = 0xF0
        pe[0x84..0x86].copy_from_slice(&0x8664u16.to_le_bytes());
        pe[0x86..0x88].copy_from_slice(&1u16.to_le_bytes());
        pe[0x94..0x96].copy_from_slice(&0xF0u16.to_le_bytes());
        // OptionalHeader at 0x98: Magic = 0x020B (PE32+), Import DataDirectory at +112 + 8 = 0x110
        pe[0x98..0x9A].copy_from_slice(&0x020Bu16.to_le_bytes());
        pe[0x110..0x114].copy_from_slice(&0x2000u32.to_le_bytes()); // Import RVA
        pe[0x114..0x118].copy_from_slice(&40u32.to_le_bytes()); // Import Size
        // Section Header at 0x188: VirtualAddress=0x2000, SizeOfRawData=0x200, PointerToRawData=0x400
        pe[0x188..0x190].copy_from_slice(b".idata\0\0");
        pe[0x194..0x198].copy_from_slice(&0x2000u32.to_le_bytes());
        pe[0x198..0x19C].copy_from_slice(&0x200u32.to_le_bytes());
        pe[0x19C..0x1A0].copy_from_slice(&0x400u32.to_le_bytes());
        // IMAGE_IMPORT_DESCRIPTOR[0] at file offset 0x400 -> Name RVA at +12 = 0x2028
        pe[0x40C..0x410].copy_from_slice(&0x2028u32.to_le_bytes());
        let dll_name = b"VCRUNTIME140_MISSING_PROBE.dll\0";
        pe[0x428..0x428 + dll_name.len()].copy_from_slice(dll_name);
        fs::write(&exe_path, &pe).unwrap();

        let (is_64, dlls) =
            restorer::parse_pe_imported_dlls(&exe_path).expect("parse synthetic PE");
        assert!(is_64);
        assert_eq!(dlls, vec!["VCRUNTIME140_MISSING_PROBE.dll".to_string()]);

        let diags = restorer::verify_restored_dlls(&[("game".to_string(), exe_path.clone())]);
        assert_eq!(diags.len(), 1);
        assert_eq!(diags[0].app_id, "game");
        assert_eq!(
            diags[0].missing_dlls,
            vec!["VCRUNTIME140_MISSING_PROBE.dll".to_string()]
        );
        assert_eq!(
            diags[0].suggested_runtime.as_deref(),
            Some("Microsoft Visual C++ 2015-2022 Redistributable")
        );
    }

    #[test]
    fn package_editor_raw_copies_untouched_encrypted_blocks_and_edits_sfx() {
        let tmp = TempDirGuard::new("pkg_editor");
        let app_a_dir = tmp.0.join("src/AppA");
        let app_b_dir = tmp.0.join("src/AppB");
        let app_c_dir = tmp.0.join("src/AppC");
        fs::create_dir_all(&app_a_dir).unwrap();
        fs::create_dir_all(&app_b_dir).unwrap();
        fs::create_dir_all(&app_c_dir).unwrap();

        fs::write(app_a_dir.join("a.bin"), b"APP_A_UNTOUCHED_PAYLOAD_0123456789").unwrap();
        fs::write(app_b_dir.join("b.bin"), b"APP_B_REMOVED_PAYLOAD").unwrap();
        fs::write(app_c_dir.join("c.bin"), b"APP_C_ADDED_PAYLOAD_XYZ").unwrap();

        let fp_a = make_simple_footprint("app_a", "App A", &app_a_dir);
        let fp_b = make_simple_footprint("app_b", "App B", &app_b_dir);
        let fp_c = make_simple_footprint("app_c", "App C", &app_c_dir);

        let pkg_path = tmp.0.join("bundle.clonebox");
        let pack_cfg = PackConfig {
            package_name: "EditableBundle".to_string(),
            output_path: pkg_path.to_string_lossy().to_string(),
            app_ids: vec!["app_a".to_string(), "app_b".to_string()],
            extra_paths: Vec::new(),
            extra_registry_keys: Vec::new(),
            extra_env_vars: Vec::new(),
            include_runtime: true,
            selected_memory_subkeys: HashMap::new(),
            include_cache: false,
            include_linked_components: false,
            compression_level: 6,
            password: Some("EditPass!99".to_string()),
            export_sfx_exe: false,
            output_mode: Some(crate::models::PackOutputMode::CloneboxOnly),
            exclusion_globs: Vec::new(),
            include_runtime_snapshot: false,
            footprint_overrides: HashMap::new(),
            app_layer_selections: HashMap::new(),
            turbo_mode: true,
            create_system_restore_point: false,
            sfx_icon_base64: None,
            backup_env_before_pack: false,
            browser_password_csv_paths: HashMap::new(),
            compression_policy: crate::models::CompressionPolicy::FastSkip,
            compute_backend: crate::models::ComputeBackend::Cpu,
            priority: crate::models::JobPriority::Normal,
            max_workers: None,
            job_id: None,
            post_pack_cleanup_mode: crate::models::PostPackCleanupMode::None,
        };
        pack_bundle_sync(&pack_cfg, &[fp_a, fp_b], None, None).expect("initial pack");
        let before_insp =
            inspect_package_sync(&pkg_path.to_string_lossy(), Some("EditPass!99")).unwrap();
        let before_a_rt = before_insp
            .blocks
            .iter()
            .find(|b| b.key == "app_a.runtime")
            .unwrap()
            .clone();

        // 1. In-place encrypted edit: remove app_b, add app_c, raw-copy app_a
        let edit_cfg = EditPackageConfig {
            package_path: pkg_path.to_string_lossy().to_string(),
            output_path: None,
            password: Some("EditPass!99".to_string()),
            new_password: None,
            compression_level: None,
            output_mode: None,
            remove_app_ids: vec!["app_b".to_string()],
            remove_block_keys: Vec::new(),
            add_app_ids: vec!["app_c".to_string()],
            app_layer_selections: HashMap::new(),
            footprint_overrides: HashMap::new(),
            extra_paths: Vec::new(),
            extra_registry_keys: Vec::new(),
            extra_env_vars: Vec::new(),
            exclusion_globs: Vec::new(),
            include_linked_components: false,
        };
        let edit_res = editor::edit_package_bundle_with_footprints(
            &edit_cfg,
            &[fp_c],
            None,
            None,
            "test-edit-inplace",
            None,
        )
        .expect("edit encrypted archive in-place");
        assert!(edit_res.encrypted);
        assert_eq!(edit_res.blocks_copied_raw, 1); // app_a.runtime copied raw!
        assert_eq!(edit_res.blocks_recompressed, 0);
        assert_eq!(edit_res.blocks_removed, 1); // app_b.runtime removed!
        assert_eq!(edit_res.blocks_added, 1); // app_c.runtime added!

        let after_insp =
            inspect_package_sync(&pkg_path.to_string_lossy(), Some("EditPass!99")).unwrap();
        assert!(after_insp.blocks.iter().any(|b| b.key == "app_a.runtime"));
        assert!(!after_insp.blocks.iter().any(|b| b.key == "app_b.runtime"));
        assert!(after_insp.blocks.iter().any(|b| b.key == "app_c.runtime"));

        let after_a_rt = after_insp
            .blocks
            .iter()
            .find(|b| b.key == "app_a.runtime")
            .unwrap();
        assert_eq!(after_a_rt.nonce_id, before_a_rt.nonce_id);
        assert_eq!(after_a_rt.blake3, before_a_rt.blake3);

        // Verify all encrypted nonces are strictly distinct
        let mut seen_nonces = HashSet::new();
        for (idx, b) in after_insp.blocks.iter().enumerate() {
            let nid = b.nonce_id.unwrap_or(idx as u64);
            assert!(seen_nonces.insert(nid), "duplicate nonce_id {}", nid);
        }

        let verify = verify_package_integrity_sync(
            &pkg_path.to_string_lossy(),
            Some("EditPass!99"),
            None,
            None,
        )
        .expect("verify edited encrypted archive");
        assert!(verify.valid);

        let restore_out = tmp.0.join("restored");
        let mut install_ov = HashMap::new();
        install_ov.insert(
            "app_a".to_string(),
            restore_out.join("A").to_string_lossy().to_string(),
        );
        install_ov.insert(
            "app_c".to_string(),
            restore_out.join("C").to_string_lossy().to_string(),
        );
        let rest_res = restore_bundle_sync(
            &RestoreConfig {
                package_path: pkg_path.to_string_lossy().to_string(),
                password: Some("EditPass!99".to_string()),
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
                archive_cleanup_mode: crate::models::ArchiveCleanupMode::Keep,
                create_system_restore_point: false,
                backup_env_before_restore: false,
                apply_os_contracts: false,
            },
            None,
            None,
        )
        .expect("restore edited package");
        assert!(rest_res.success);
        assert_eq!(
            fs::read(restore_out.join("A/a.bin")).unwrap(),
            b"APP_A_UNTOUCHED_PAYLOAD_0123456789"
        );
        assert_eq!(
            fs::read(restore_out.join("C/c.bin")).unwrap(),
            b"APP_C_ADDED_PAYLOAD_XYZ"
        );

        // 2. Save-As SFX .exe conversion & verify trailer
        let sfx_out = tmp.0.join("edited_save_as.exe");
        let sfx_edit_cfg = EditPackageConfig {
            package_path: pkg_path.to_string_lossy().to_string(),
            output_path: Some(sfx_out.to_string_lossy().to_string()),
            password: Some("EditPass!99".to_string()),
            new_password: None,
            compression_level: None,
            output_mode: Some(crate::models::PackOutputMode::ExeOnly),
            remove_app_ids: vec!["app_a".to_string()],
            remove_block_keys: Vec::new(),
            add_app_ids: Vec::new(),
            app_layer_selections: HashMap::new(),
            footprint_overrides: HashMap::new(),
            extra_paths: Vec::new(),
            extra_registry_keys: Vec::new(),
            extra_env_vars: Vec::new(),
            exclusion_globs: Vec::new(),
            include_linked_components: false,
        };
        let sfx_res = editor::edit_package_bundle_with_footprints(
            &sfx_edit_cfg,
            &[],
            None,
            None,
            "test-edit-sfx",
            None,
        )
        .expect("edit and export Save-As SFX");
        assert_eq!(
            sfx_res.sfx_path.as_deref(),
            Some(sfx_out.to_string_lossy().as_ref())
        );
        assert!(sfx::is_sfx_executable(&sfx_out));
        let sfx_verify = verify_package_integrity_sync(
            &sfx_out.to_string_lossy(),
            Some("EditPass!99"),
            None,
            None,
        )
        .expect("verify edited SFX");
        assert!(sfx_verify.valid);
        let sfx_insp =
            inspect_package_sync(&sfx_out.to_string_lossy(), Some("EditPass!99")).unwrap();
        assert!(!sfx_insp.blocks.iter().any(|b| b.key == "app_a.runtime"));
        assert!(sfx_insp.blocks.iter().any(|b| b.key == "app_c.runtime"));
    }

    #[test]
    fn edit_package_bundle_adds_cache_layer_to_existing_app_keeping_runtime_and_memory_raw() {
        let tmp = TempDirGuard::new("edit_add_layer");
        let rt_dir = tmp.0.join("src/App/Install");
        let mem_dir = tmp.0.join("src/App/Mem");
        let cache_dir = tmp.0.join("src/App/Cache");
        fs::create_dir_all(&rt_dir).unwrap();
        fs::create_dir_all(&mem_dir).unwrap();
        fs::create_dir_all(&cache_dir).unwrap();
        fs::write(rt_dir.join("app.exe"), b"RUNTIME_BYTES_UNTOUCHED").unwrap();
        fs::write(mem_dir.join("cfg.json"), b"{\"theme\":\"light\"}").unwrap();
        fs::write(cache_dir.join("shader.bin"), b"NEWLY_ADDED_CACHE_BYTES").unwrap();

        let fp_full = AppFootprint {
            app_id: "existing_app".to_string(),
            app_name: "Existing App".to_string(),
            version: Some("1.0".to_string()),
            icon_base64: None,
            install_location: Some(rt_dir.to_string_lossy().to_string()),
            runtime_size_bytes: 23,
            memory_items: vec![MemorySubItem {
                subkey: "settings".to_string(),
                label: "Settings".to_string(),
                path: mem_dir.to_string_lossy().to_string(),
                size_bytes: 17,
                selected_by_default: true,
                confidence: None,
                reason: None,
            }],
            cache_paths: vec![HeavyDirInfo {
                id: "app_cache".to_string(),
                label: "App Cache".to_string(),
                path: cache_dir.to_string_lossy().to_string(),
                size_bytes: 23,
                safety: RelocationSafety::Relocatable,
                env_var_name: None,
                description: None,
                confidence: None,
                reason: None,
            }],
            registry_keys: Vec::new(),
            shortcuts: Vec::new(),
            env_vars: Vec::new(),
            linked_app_ids: Vec::new(),
            total_size_bytes: 63,
            relocation_items: Vec::new(),
            portability: None,
        };

        let pkg_path = tmp.0.join("partial_add.clonebox");
        let pack_cfg = PackConfig {
            package_name: "PartialAdd".to_string(),
            output_path: pkg_path.to_string_lossy().to_string(),
            app_ids: vec!["existing_app".to_string()],
            extra_paths: Vec::new(),
            extra_registry_keys: Vec::new(),
            extra_env_vars: Vec::new(),
            include_runtime: true,
            selected_memory_subkeys: HashMap::new(),
            include_cache: false, // initially packed WITHOUT cache
            include_linked_components: false,
            compression_level: 6,
            password: Some("LayerPass!1".to_string()),
            export_sfx_exe: false,
            output_mode: Some(crate::models::PackOutputMode::CloneboxOnly),
            exclusion_globs: Vec::new(),
            include_runtime_snapshot: false,
            footprint_overrides: HashMap::new(),
            app_layer_selections: HashMap::new(),
            turbo_mode: true,
            create_system_restore_point: false,
            sfx_icon_base64: None,
            backup_env_before_pack: false,
            browser_password_csv_paths: HashMap::new(),
            compression_policy: crate::models::CompressionPolicy::FastSkip,
            compute_backend: crate::models::ComputeBackend::Cpu,
            priority: crate::models::JobPriority::Normal,
            max_workers: None,
            job_id: None,
            post_pack_cleanup_mode: crate::models::PostPackCleanupMode::None,
        };
        pack_bundle_sync(&pack_cfg, &[fp_full.clone()], None, None).expect("initial pack");

        // PackageEditorModal flow: add Cache only while keeping Runtime & Memory raw
        let mut layer_sel = HashMap::new();
        layer_sel.insert(
            "existing_app".to_string(),
            crate::models::AppLayerSelection {
                include_runtime: false,
                include_cache: true,
                include_registry: false,
                include_shortcuts: false,
                selected_memory_subkeys: Some(Vec::new()),
            },
        );
        let edit_cfg = EditPackageConfig {
            package_path: pkg_path.to_string_lossy().to_string(),
            output_path: None,
            password: Some("LayerPass!1".to_string()),
            new_password: None,
            compression_level: None,
            output_mode: None,
            remove_app_ids: Vec::new(),
            remove_block_keys: Vec::new(),
            add_app_ids: vec!["existing_app".to_string()],
            app_layer_selections: layer_sel,
            footprint_overrides: HashMap::new(),
            extra_paths: Vec::new(),
            extra_registry_keys: Vec::new(),
            extra_env_vars: Vec::new(),
            exclusion_globs: Vec::new(),
            include_linked_components: false,
        };

        let edit_res = editor::edit_package_bundle_with_footprints(
            &edit_cfg,
            &[fp_full],
            None,
            None,
            "test-add-cache-only",
            None,
        )
        .expect("incremental add cache succeeds");
        assert_eq!(edit_res.blocks_copied_raw, 2); // runtime + memory.settings kept raw!
        assert_eq!(edit_res.blocks_recompressed, 0);
        assert_eq!(edit_res.blocks_removed, 0);
        assert_eq!(edit_res.blocks_added, 1); // cache added!

        let insp =
            inspect_package_sync(&pkg_path.to_string_lossy(), Some("LayerPass!1")).unwrap();
        assert!(insp.blocks.iter().any(|b| b.key == "existing_app.runtime"));
        assert!(insp
            .blocks
            .iter()
            .any(|b| b.key == "existing_app.memory.settings"));
        assert!(insp.blocks.iter().any(|b| b.key == "existing_app.cache"));

        let man = insp.manifest.expect("manifest");
        assert_eq!(man.app_ids, vec!["existing_app".to_string()]);
        assert_eq!(man.apps.len(), 1);
        assert!(man.apps[0].original_install_location.is_some());
        assert_eq!(man.apps[0].memory_paths.len(), 1);

        let verify = verify_package_integrity_sync(
            &pkg_path.to_string_lossy(),
            Some("LayerPass!1"),
            None,
            None,
        )
        .expect("verify");
        assert!(verify.valid);

        // Full restore must recover untouched runtime + memory + newly added cache
        let restore_rt = tmp.0.join("restored/Install");
        let restore_mem = tmp.0.join("restored/Mem");
        let restore_cache = tmp.0.join("restored/Cache");
        let mut install_ov = HashMap::new();
        install_ov.insert(
            "existing_app".to_string(),
            restore_rt.to_string_lossy().to_string(),
        );
        let mut mem_ov = HashMap::new();
        mem_ov.insert(
            "existing_app.settings".to_string(),
            restore_mem.to_string_lossy().to_string(),
        );
        let mut heavy_ov = HashMap::new();
        heavy_ov.insert(
            "app_cache".to_string(),
            restore_cache.to_string_lossy().to_string(),
        );
        let res = restore_bundle_sync(
            &RestoreConfig {
                package_path: pkg_path.to_string_lossy().to_string(),
                password: Some("LayerPass!1".to_string()),
                mode: RestoreMode::Full,
                selected_app_ids: Vec::new(),
                include_runtime: true,
                selected_memory_subkeys: HashMap::new(),
                include_cache: true,
                heavy_dir_overrides: heavy_ov,
                install_root_overrides: install_ov,
                memory_dir_overrides: mem_ov,
                link_relocated_paths: false,
                conflict_policy: ConflictPolicy::OverwriteWithBackup,
                update_env: false,
                rebuild_shortcuts: false,
                run_health_checks: false,
                app_layer_selections: HashMap::new(),
                turbo_mode: true,
                archive_cleanup_mode: crate::models::ArchiveCleanupMode::Keep,
                create_system_restore_point: false,
                backup_env_before_restore: false,
                apply_os_contracts: false,
            },
            None,
            None,
        )
        .expect("restore partial-edited package");
        assert!(res.success, "restore failed: {:?}", res.error);
        assert_eq!(fs::read(restore_rt.join("app.exe")).unwrap(), b"RUNTIME_BYTES_UNTOUCHED");
        assert_eq!(fs::read(restore_mem.join("cfg.json")).unwrap(), b"{\"theme\":\"light\"}");
        assert_eq!(fs::read(restore_cache.join("shader.bin")).unwrap(), b"NEWLY_ADDED_CACHE_BYTES");
    }

    #[test]
    fn sampled_size_estimator_distinguishes_compressible_pak_across_policies() {
        let g = TempDirGuard::new("sampled_estimator");
        let pak_path = g.0.join("fake_compressible.pak");
        let data = vec![b'X'; 200 * 1024];
        fs::write(&pak_path, &data).unwrap();

        let roots = vec![g.0.clone()];
        let fast = estimate_compression_profile_with_options_sync(
            data.len() as u64,
            Some(data.len() as u64),
            Some(0),
            Some(0),
            6,
            false,
            Some(false),
            CompressionPolicy::FastSkip,
            ComputeBackend::Cpu,
            &roots,
            &[],
        );
        let force = estimate_compression_profile_with_options_sync(
            data.len() as u64,
            Some(data.len() as u64),
            Some(0),
            Some(0),
            6,
            false,
            Some(false),
            CompressionPolicy::ForceCompressAll,
            ComputeBackend::Cpu,
            &roots,
            &[],
        );

        assert_eq!(fast.basis, "sampled");
        assert_eq!(force.basis, "sampled");
        assert!(fast.sampled_files >= 1);
        assert!(
            force.selected.estimated_output_bytes < fast.selected.estimated_output_bytes,
            "force={} should be smaller than fast={}",
            force.selected.estimated_output_bytes,
            fast.selected.estimated_output_bytes
        );
        assert!(force.selected.estimated_min_bytes <= force.selected.estimated_output_bytes);
        assert!(force.selected.estimated_max_bytes >= force.selected.estimated_output_bytes);
    }

    #[test]
    fn mixed_live_switched_blocks_archive_roundtrip() {
        let g = TempDirGuard::new("live_switch_blocks");
        let archive_path = g.0.join("mixed.clonebox");
        let reg = JobRegistry::new();
        let ctrl = reg
            .register_with_options("pack-mix", "pack", JobPriority::Normal, None, 0, None)
            .expect("register");

        let payloads: Vec<(String, Vec<u8>, i32, CompressionPolicy)> = vec![
            (
                "block_ultra".to_string(),
                b"CloneBox ultra block content! ".repeat(8192),
                17,
                CompressionPolicy::ForceCompressAll,
            ),
            (
                "block_fast".to_string(),
                b"CloneBox fast switched content! ".repeat(8192),
                3,
                CompressionPolicy::FastSkip,
            ),
            (
                "block_balanced".to_string(),
                b"CloneBox balanced block content! ".repeat(8192),
                9,
                CompressionPolicy::SmartProbeAll,
            ),
        ];

        let file = fs::File::create(&archive_path).unwrap();
        let mut writer = format::StreamingArchiveWriter::begin(file, 0, false, None).unwrap();
        for (key, data, lvl, pol) in &payloads {
            reg.set_compression("pack-mix", Some(*lvl), Some(*pol));
            let active_lvl = ctrl.compression_level();
            let active_pol = ctrl.compression_policy();
            assert_eq!(active_lvl, *lvl);
            assert_eq!(active_pol, *pol);
            let comp = format::compress_payload_with_policy_and_progress(
                data,
                Some(key),
                active_lvl,
                active_pol,
                None,
                &|| false,
                &|| true,
                |_, _| {},
            )
            .expect("compress block");
            let sha = format::sha256_hex(data);
            writer
                .write_prepared_block(&format::PreparedBlock {
                    key: key.clone(),
                    app_id: "test-app".to_string(),
                    layer: "runtime".to_string(),
                    subkey: None,
                    uncompressed_size: data.len() as u64,
                    sha256_hex: sha,
                    encrypted: false,
                    nonce_id: None,
                    payload_on_disk: comp,
                })
                .expect("write block");
        }
        let (_, _) = writer.finish().expect("finish archive");
        reg.finish("pack-mix");

        // Verify & decompress every block cleanly despite mixed Zstd levels/LDM/policies
        let mut reader = fs::File::open(&archive_path).unwrap();
        let (header, index) = format::read_archive_metadata(&mut reader).unwrap();
        assert!(!header.is_encrypted());
        assert_eq!(index.blocks.len(), payloads.len());
        for (block_idx, (block_meta, (_, expected, _, _))) in
            index.blocks.iter().zip(payloads.iter()).enumerate()
        {
            let decomp =
                format::read_block_verified(&mut reader, &header, block_idx, block_meta, None)
                    .unwrap();
            assert_eq!(&decomp, expected);
            assert_eq!(format::sha256_hex(&decomp), block_meta.blake3);
        }
    }

    #[test]
    fn sampled_estimator_matches_actual_packed_size() {
        let g = TempDirGuard::new("estimator_accuracy");
        // Mix of ~512 KiB compressible JSON + ~512 KiB high-entropy random data (~1 MiB total)
        let json_path = g.0.join("config.json");
        let mut json_buf = Vec::with_capacity(512 * 1024);
        let line = b"{\"module\":\"clonebox\",\"enabled\":true,\"path\":\"C:\\\\Apps\\\\Demo\\\\bin\\\\app.dll\"}\n";
        while json_buf.len() < 512 * 1024 {
            let take = (512 * 1024 - json_buf.len()).min(line.len());
            json_buf.extend_from_slice(&line[..take]);
        }
        fs::write(&json_path, &json_buf).unwrap();

        let bin_path = g.0.join("random.bin");
        let mut rng_buf = Vec::with_capacity(512 * 1024);
        let mut s: u64 = 0x9E37_79B9_7F4A_7C15;
        for _ in 0..(512 * 1024) {
            s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            rng_buf.push((s >> 32) as u8);
        }
        fs::write(&bin_path, &rng_buf).unwrap();

        let total_bytes = (json_buf.len() + rng_buf.len()) as u64;
        let roots = vec![g.0.clone()];
        let est = estimate_compression_profile_with_options_sync(
            total_bytes,
            Some(total_bytes),
            Some(0),
            Some(0),
            9,
            false,
            Some(false),
            CompressionPolicy::SmartProbeAll,
            ComputeBackend::Cpu,
            &roots,
            &[],
        );
        assert_eq!(est.basis, "sampled");

        let c_json = format::compress_payload_with_policy_and_progress(
            &json_buf,
            Some("config.json"),
            9,
            CompressionPolicy::SmartProbeAll,
            None,
            &|| false,
            &|| true,
            |_, _| {},
        )
        .unwrap();
        let c_bin = format::compress_payload_with_policy_and_progress(
            &rng_buf,
            Some("random.bin"),
            9,
            CompressionPolicy::SmartProbeAll,
            None,
            &|| false,
            &|| true,
            |_, _| {},
        )
        .unwrap();
        let actual_total = (c_json.len() + c_bin.len()) as f64;
        let predicted = est.selected.estimated_output_bytes as f64;
        let rel_err = ((predicted - actual_total).abs()) / actual_total;
        assert!(
            rel_err <= 0.25,
            "Estimator predicted {} vs actual {} (rel_err={:.1}% > 25%)",
            predicted,
            actual_total,
            rel_err * 100.0
        );
    }

    #[test]
    fn post_pack_cleanup_packed_only_verifies_and_deletes_source() {
        let g = TempDirGuard::new("cleanup_packed_only");
        let rt_dir = g.0.join("src_app");
        let mem_dir = g.0.join("src_mem");
        let out_pkg = g.0.join("vault").join("clean_packed.clonebox");
        fs::create_dir_all(&rt_dir).unwrap();
        fs::create_dir_all(&mem_dir).unwrap();
        fs::create_dir_all(out_pkg.parent().unwrap()).unwrap();

        fs::write(rt_dir.join("app.exe"), b"RUNTIME_CLEANUP_TEST_BYTES").unwrap();
        fs::write(mem_dir.join("save.dat"), b"MEMORY_CLEANUP_TEST_BYTES").unwrap();

        let fp = AppFootprint {
            app_id: "cleanup-test-1".to_string(),
            app_name: "CleanupApp".to_string(),
            version: Some("1.0.0".to_string()),
            icon_base64: None,
            install_location: Some(rt_dir.to_string_lossy().to_string()),
            runtime_size_bytes: 26,
            memory_items: vec![MemorySubItem {
                subkey: "saves".to_string(),
                label: "Saves".to_string(),
                path: mem_dir.to_string_lossy().to_string(),
                size_bytes: 25,
                selected_by_default: true,
                confidence: None,
                reason: None,
            }],
            cache_paths: vec![],
            registry_keys: vec![],
            env_vars: vec![],
            shortcuts: vec![],
            linked_app_ids: vec![],
            total_size_bytes: 51,
            relocation_items: vec![],
            portability: None,
        };

        let cfg = PackConfig {
            package_name: "CleanupPacked".to_string(),
            output_path: out_pkg.to_string_lossy().to_string(),
            app_ids: vec![fp.app_id.clone()],
            extra_paths: vec![],
            extra_registry_keys: vec![],
            extra_env_vars: vec![],
            include_runtime: true,
            selected_memory_subkeys: HashMap::new(),
            include_cache: false,
            include_linked_components: false,
            compression_level: 3,
            password: None,
            export_sfx_exe: false,
            output_mode: Some(crate::models::PackOutputMode::CloneboxOnly),
            exclusion_globs: vec![],
            include_runtime_snapshot: false,
            footprint_overrides: HashMap::new(),
            app_layer_selections: HashMap::new(),
            turbo_mode: true,
            create_system_restore_point: false,
            sfx_icon_base64: None,
            backup_env_before_pack: false,
            browser_password_csv_paths: HashMap::new(),
            compression_policy: CompressionPolicy::SmartProbeAll,
            compute_backend: ComputeBackend::Cpu,
            priority: JobPriority::Normal,
            max_workers: None,
            job_id: None,
            post_pack_cleanup_mode: crate::models::PostPackCleanupMode::PackedOnly,
        };

        let res = pack_bundle_sync(&cfg, &[fp], None, None).expect("pack with packed_only cleanup");
        let report = res.cleanup_report.expect("cleanup report present");
        assert!(report.verified_before_delete);
        assert!(report.executed);
        assert!(report.freed_bytes > 0);
        assert!(report.error.is_none());
        assert!(!rt_dir.exists(), "runtime source should be deleted");
        assert!(!mem_dir.exists(), "selected memory source should be deleted");
        assert!(out_pkg.exists(), "produced .clonebox archive must remain intact");
    }

    #[test]
    fn post_pack_cleanup_runtime_only_preserves_memory() {
        let g = TempDirGuard::new("cleanup_runtime_only");
        let rt_dir = g.0.join("src_rt");
        let mem_dir = g.0.join("src_mem_keep");
        let out_pkg = g.0.join("vault").join("clean_rt.clonebox");
        fs::create_dir_all(&rt_dir).unwrap();
        fs::create_dir_all(&mem_dir).unwrap();
        fs::create_dir_all(out_pkg.parent().unwrap()).unwrap();

        fs::write(rt_dir.join("bin.exe"), b"RUNTIME_ONLY_DELETE_ME").unwrap();
        fs::write(mem_dir.join("profile.json"), b"{\"keep\":true}").unwrap();

        let fp = AppFootprint {
            app_id: "cleanup-rt-1".to_string(),
            app_name: "CleanupRtApp".to_string(),
            version: Some("1.0.0".to_string()),
            icon_base64: None,
            install_location: Some(rt_dir.to_string_lossy().to_string()),
            runtime_size_bytes: 22,
            memory_items: vec![MemorySubItem {
                subkey: "profile".to_string(),
                label: "Profile".to_string(),
                path: mem_dir.to_string_lossy().to_string(),
                size_bytes: 13,
                selected_by_default: true,
                confidence: None,
                reason: None,
            }],
            cache_paths: vec![],
            registry_keys: vec![],
            env_vars: vec![],
            shortcuts: vec![],
            linked_app_ids: vec![],
            total_size_bytes: 35,
            relocation_items: vec![],
            portability: None,
        };

        let cfg = PackConfig {
            package_name: "CleanupRuntimeOnly".to_string(),
            output_path: out_pkg.to_string_lossy().to_string(),
            app_ids: vec![fp.app_id.clone()],
            extra_paths: vec![],
            extra_registry_keys: vec![],
            extra_env_vars: vec![],
            include_runtime: true,
            selected_memory_subkeys: HashMap::new(),
            include_cache: false,
            include_linked_components: false,
            compression_level: 3,
            password: None,
            export_sfx_exe: false,
            output_mode: Some(crate::models::PackOutputMode::CloneboxOnly),
            exclusion_globs: vec![],
            include_runtime_snapshot: false,
            footprint_overrides: HashMap::new(),
            app_layer_selections: HashMap::new(),
            turbo_mode: true,
            create_system_restore_point: false,
            sfx_icon_base64: None,
            backup_env_before_pack: false,
            browser_password_csv_paths: HashMap::new(),
            compression_policy: CompressionPolicy::SmartProbeAll,
            compute_backend: ComputeBackend::Cpu,
            priority: JobPriority::Normal,
            max_workers: None,
            job_id: None,
            post_pack_cleanup_mode: crate::models::PostPackCleanupMode::RuntimeOnly,
        };

        let res = pack_bundle_sync(&cfg, &[fp], None, None).expect("pack with runtime_only cleanup");
        let report = res.cleanup_report.expect("cleanup report present");
        assert!(report.verified_before_delete);
        assert!(report.executed);
        assert!(!rt_dir.exists(), "runtime folder should be deleted");
        assert!(mem_dir.exists(), "memory folder MUST be preserved in runtime_only mode");
        assert!(out_pkg.exists(), "archive must remain intact");
    }
}
