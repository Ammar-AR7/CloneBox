use crate::archive::compute;
use crate::archive::format::{
    self, ArchiveEntry, BlockRootMeta, EmaSpeedEstimator, ParallelBudgetPermit, ParallelByteBudget,
    ParallelWorkQueue, PreparedBlock, StreamingArchiveWriter, ENTRY_TYPE_DIR, ENTRY_TYPE_FILE,
    ENTRY_TYPE_FILE_CHUNK, ENTRY_TYPE_META, ENTRY_TYPE_SYMLINK, ROOTS_META_PATH,
};
use crate::archive::sfx;
use crate::archive::tokens::{
    tokenize_config_bytes, tokenize_path, tokenize_registry_dump, tokenize_string, TokenContext,
};
use crate::desktop::get_free_space_for_path;
use crate::discovery::footprint::apply_footprint_override;
use crate::discovery::recipes::{collect_runtime_snapshot, resolve_dependency_order};
use crate::discovery::registry::{export_registry_subtree, read_env_vars, RegistryKeyDump};
use crate::models::{
    emit_job_progress, AppFootprint, CompressionPolicy, ComputeBackend, EnvVarEntry, HeavyDirInfo,
    JobControl, JobProgressEvent, MemorySubItem, PackConfig, PackOutputMode, PackResult,
    PackageAppSummary, PackageManifest, PostPackCleanupMode, PostPackCleanupReport, ShortcutEntry,
};
use glob::Pattern;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, File};
use std::io::{BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, UNIX_EPOCH};
use walkdir::WalkDir;

pub const DEFAULT_STREAMING_PART_RAW_LIMIT: u64 = 16 * 1024 * 1024;
pub const LARGE_FILE_CHUNK_BYTES: usize = 16 * 1024 * 1024;

pub(crate) struct TempFileGuard {
    path: PathBuf,
    armed: bool,
}

impl TempFileGuard {
    pub(crate) fn new(path: PathBuf) -> Self {
        Self { path, armed: true }
    }

    pub(crate) fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        if self.armed {
            let _ = fs::remove_file(&self.path);
        }
    }
}

pub(crate) struct CompiledGlob {
    pattern: Pattern,
    no_slash: bool,
    stripped_star_slash: Option<Pattern>,
}

pub(crate) fn compile_globs(globs: &[String]) -> Vec<CompiledGlob> {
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

fn open_file_once_shared(path: &Path) -> std::io::Result<File> {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // FILE_SHARE_READ (0x1) | FILE_SHARE_WRITE (0x2) | FILE_SHARE_DELETE (0x4)
        fs::OpenOptions::new()
            .read(true)
            .share_mode(0x1 | 0x2 | 0x4)
            .open(path)
    }
    #[cfg(not(target_os = "windows"))]
    {
        File::open(path)
    }
}

fn open_file_shared_live(path: &Path) -> std::io::Result<File> {
    match open_file_once_shared(path) {
        Ok(file) => Ok(file),
        Err(err) if is_locked_or_denied_error(&err) => {
            std::thread::sleep(Duration::from_millis(30));
            open_file_once_shared(path)
        }
        Err(err) => Err(err),
    }
}

fn read_once_shared(path: &Path) -> std::io::Result<Vec<u8>> {
    let mut file = open_file_once_shared(path)?;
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
    let mut list = skipped_locked.lock().unwrap_or_else(|p| p.into_inner());
    if list.len() < MAX_SKIPPED_LOCKED_REPORTED {
        let display = path.display().to_string();
        if !list.contains(&display) {
            list.push(display);
        }
    }
}

fn record_skipped_with_reason(skipped_locked: &Mutex<Vec<String>>, path: &Path, reason: &str) {
    let mut list = skipped_locked.lock().unwrap_or_else(|p| p.into_inner());
    if list.len() < MAX_SKIPPED_LOCKED_REPORTED {
        let entry = format!("{} ({})", path.display(), reason);
        if !list.contains(&entry) {
            list.push(entry);
        }
    }
}

pub(crate) struct StreamingProgressCtx<'a> {
    app: Option<&'a tauri::AppHandle>,
    job_id: &'a str,
    start: Instant,
    estimated_total_bytes: u64,
    collected_bytes: AtomicU64,
    compressed_raw_bytes: AtomicU64,
    compressed_out_bytes: AtomicU64,
    collected_files: AtomicU64,
    last_emit_ms: AtomicU64,
    speed_ema: Mutex<EmaSpeedEstimator>,
    job_ctrl: Option<&'a JobControl>,
    package_name: Option<String>,
    compression_policy: Option<String>,
    compute_backend: Option<String>,
}

impl<'a> StreamingProgressCtx<'a> {
    pub(crate) fn new(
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
            compressed_raw_bytes: AtomicU64::new(0),
            compressed_out_bytes: AtomicU64::new(0),
            collected_files: AtomicU64::new(0),
            last_emit_ms: AtomicU64::new(0),
            speed_ema: Mutex::new(EmaSpeedEstimator::new(10.0)),
            job_ctrl: None,
            package_name: None,
            compression_policy: None,
            compute_backend: None,
        }
    }

    pub(crate) fn with_pack_metadata(
        mut self,
        job_ctrl: Option<&'a JobControl>,
        package_name: String,
        compression_policy: CompressionPolicy,
        compute_backend_label: String,
    ) -> Self {
        self.job_ctrl = job_ctrl;
        self.package_name = Some(package_name);
        self.compression_policy = Some(compression_policy.as_str().to_string());
        self.compute_backend = Some(compute_backend_label);
        self
    }

    fn emit_throttled(
        &self,
        stage: String,
        current_block: Option<String>,
        current_item: Option<String>,
        force: bool,
    ) {
        let Some(handle) = self.app else {
            return;
        };
        let now_ms = self.start.elapsed().as_millis() as u64;
        if !force {
            let last_ms = self.last_emit_ms.load(Ordering::Relaxed);
            if now_ms.saturating_sub(last_ms) < 120 {
                return;
            }
            if self
                .last_emit_ms
                .compare_exchange(last_ms, now_ms, Ordering::SeqCst, Ordering::Relaxed)
                .is_err()
            {
                return;
            }
        } else {
            self.last_emit_ms.store(now_ms, Ordering::Relaxed);
        }

        let collected = self.collected_bytes.load(Ordering::Relaxed);
        let comp_raw = self.compressed_raw_bytes.load(Ordering::Relaxed);
        let comp_out = self.compressed_out_bytes.load(Ordering::Relaxed);
        let done_files = self.collected_files.load(Ordering::Relaxed);

        let total = self.estimated_total_bytes.max(collected).max(comp_raw);
        let weighted_done = (collected.saturating_mul(35) + comp_raw.saturating_mul(65)) / 100;
        let frac = if total > 0 {
            (weighted_done as f64 / total as f64).clamp(0.0, 1.0)
        } else {
            1.0 - (1.0 / (1.0 + (done_files as f64) / 200.0))
        };
        let pct = (5.0 + frac * 89.0).min(94.0);
        let elapsed = self.start.elapsed().as_secs_f64().max(0.001);
        let speed_bps = self
            .speed_ema
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .sample(elapsed, weighted_done);
        let speed_mbps = speed_bps / (1024.0 * 1024.0);
        let compression_ratio = if comp_raw > 0 && comp_out > 0 {
            Some((1.0 - (comp_out as f64 / comp_raw as f64)).clamp(0.0, 0.99))
        } else {
            None
        };
        let remaining_bytes = total.saturating_sub(weighted_done);
        let eta_seconds = if total > 0 && remaining_bytes == 0 {
            Some(0)
        } else if total > 0 && speed_bps > 1.0 {
            Some(((remaining_bytes as f64) / speed_bps).ceil().max(1.0) as u64)
        } else {
            None
        };

        emit_job_progress(
            handle,
            JobProgressEvent {
                job_id: self.job_id.to_string(),
                job_type: "pack".to_string(),
                stage,
                current_block,
                current_item,
                percent: pct,
                processed_bytes: weighted_done,
                compressed_bytes: if comp_out > 0 { Some(comp_out) } else { None },
                total_bytes: total,
                speed_mbps,
                compression_ratio,
                eta_seconds,
                done: false,
                cancelled: false,
                error: None,
                paused: self.job_ctrl.map(|c| c.is_paused()).unwrap_or(false),
                priority: self.job_ctrl.map(|c| c.priority()),
                allocated_workers: self.job_ctrl.map(|c| c.allocated_workers()),
                compute_backend: self.compute_backend.clone(),
                compression_policy: self
                    .job_ctrl
                    .map(|c| c.compression_policy().as_str().to_string())
                    .or_else(|| self.compression_policy.clone()),
                compression_level: self.job_ctrl.map(|c| c.compression_level()),
                package_name: self.package_name.clone(),
            },
        );
    }

    fn on_file_read(&self, bytes: u64, current_item: &str) {
        self.on_file_chunk_read(bytes, current_item, true);
    }

    fn on_file_chunk_read(&self, bytes: u64, current_item: &str, count_file: bool) {
        self.collected_bytes.fetch_add(bytes, Ordering::Relaxed);
        let done_files = if count_file {
            self.collected_files.fetch_add(1, Ordering::Relaxed) + 1
        } else {
            self.collected_files.load(Ordering::Relaxed)
        };
        self.emit_throttled(
            format!("Streaming & packing ({} files)", done_files),
            None,
            Some(current_item.to_string()),
            false,
        );
    }

    fn on_non_file_payload(&self, bytes: u64) {
        self.collected_bytes.fetch_add(bytes, Ordering::Relaxed);
    }

    fn on_compress_chunk(&self, block_key: &str, chunk_raw: u64, comp_delta: u64) {
        self.compressed_raw_bytes
            .fetch_add(chunk_raw, Ordering::Relaxed);
        if comp_delta > 0 {
            self.compressed_out_bytes
                .fetch_add(comp_delta, Ordering::Relaxed);
        }
        self.emit_throttled(
            format!("Compressing {}", block_key),
            Some(block_key.to_string()),
            None,
            false,
        );
    }

    fn adjust_compressed_out(&self, add: u64, sub: u64) {
        if add > 0 {
            self.compressed_out_bytes.fetch_add(add, Ordering::Relaxed);
        }
        if sub > 0 {
            let _ = self.compressed_out_bytes.try_update(
                Ordering::Relaxed,
                Ordering::Relaxed,
                |cur| Some(cur.saturating_sub(sub)),
            );
        }
    }
}

struct PackTask {
    seq: usize,
    nonce_id: u64,
    key: String,
    app_id: String,
    layer: String,
    subkey: Option<String>,
    path_hint: Option<String>,
    raw_payload: Vec<u8>,
    encrypted: bool,
    permit: ParallelBudgetPermit,
}

struct CompletedPackBlock {
    seq: usize,
    key: String,
    raw_len: u64,
    comp_len: u64,
    prepared: PreparedBlock,
    _permit: ParallelBudgetPermit,
}

fn record_pack_error(slot: &Mutex<Option<String>>, err: String) {
    let mut guard = slot.lock().unwrap_or_else(|p| p.into_inner());
    if guard.is_none() {
        *guard = Some(err);
    }
}

pub(crate) struct StreamingPackSink<'a> {
    next_seq: usize,
    initial_nonce_id: u64,
    encrypted: bool,
    cancel_flag: Option<&'a Arc<AtomicBool>>,
    job_ctrl: Option<&'a JobControl>,
    progress: &'a StreamingProgressCtx<'a>,
    budget: Arc<ParallelByteBudget>,
    task_queue: Arc<ParallelWorkQueue<PackTask>>,
    abort_flag: Arc<AtomicBool>,
    first_error: Arc<Mutex<Option<String>>>,
}

impl<'a> StreamingPackSink<'a> {
    fn check_abort_or_err(&self) -> Result<(), String> {
        if let Some(ctrl) = self.job_ctrl {
            if !ctrl.wait_if_paused() {
                return Err("Pack operation cancelled by user".to_string());
            }
        }
        if let Some(err) = self
            .first_error
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
        {
            return Err(err);
        }
        if self
            .cancel_flag
            .map(|f| f.load(Ordering::SeqCst))
            .unwrap_or(false)
            || self.abort_flag.load(Ordering::SeqCst)
        {
            return Err("Pack operation cancelled by user".to_string());
        }
        Ok(())
    }

    pub(crate) fn write_block(
        &mut self,
        key: String,
        app_id: String,
        layer: String,
        subkey: Option<String>,
        raw_payload: Vec<u8>,
        count_as_non_file: bool,
    ) -> Result<(), String> {
        self.write_block_with_hint(
            key,
            app_id,
            layer,
            subkey,
            None,
            raw_payload,
            count_as_non_file,
        )
    }

    pub(crate) fn write_block_with_hint(
        &mut self,
        key: String,
        app_id: String,
        layer: String,
        subkey: Option<String>,
        path_hint: Option<String>,
        raw_payload: Vec<u8>,
        count_as_non_file: bool,
    ) -> Result<(), String> {
        self.check_abort_or_err()?;

        let raw_len = raw_payload.len() as u64;
        if count_as_non_file {
            self.progress.on_non_file_payload(raw_len);
        }

        let Some(permit) = self.budget.acquire(raw_len.max(4096)) else {
            return Err(self
                .first_error
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .clone()
                .unwrap_or_else(|| "Pack operation cancelled by user".to_string()));
        };

        self.check_abort_or_err()?;

        let seq = self.next_seq;
        self.next_seq += 1;
        let nonce_id = self.initial_nonce_id.saturating_add(seq as u64);

        let task = PackTask {
            seq,
            nonce_id,
            key,
            app_id,
            layer,
            subkey,
            path_hint,
            raw_payload,
            encrypted: self.encrypted,
            permit,
        };
        if !self.task_queue.push(task) {
            return Err(self
                .first_error
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .clone()
                .unwrap_or_else(|| "Pack operation cancelled by user".to_string()));
        }
        Ok(())
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn run_parallel_pack_scope<'a, W, F>(
    archive_writer: StreamingArchiveWriter<W>,
    compression_level: i32,
    turbo_mode: bool,
    encrypted: bool,
    initial_nonce_id: u64,
    derived_key: Option<&'a [u8; 32]>,
    base_nonce: Option<&'a [u8; format::NONCE_LEN]>,
    cancel_flag: Option<&'a Arc<AtomicBool>>,
    progress: &'a StreamingProgressCtx<'a>,
    produce: F,
) -> Result<(W, format::ArchiveIndex, u64, u64, usize), String>
where
    W: Write + Seek + Send,
    F: FnOnce(&mut StreamingPackSink<'a>) -> Result<(), String>,
{
    run_parallel_pack_scope_with_control(
        archive_writer,
        compression_level,
        turbo_mode,
        CompressionPolicy::FastSkip,
        ComputeBackend::Cpu,
        None,
        encrypted,
        initial_nonce_id,
        derived_key,
        base_nonce,
        cancel_flag,
        None,
        progress,
        produce,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn run_parallel_pack_scope_with_control<'a, W, F>(
    archive_writer: StreamingArchiveWriter<W>,
    compression_level: i32,
    turbo_mode: bool,
    compression_policy: CompressionPolicy,
    compute_backend: ComputeBackend,
    max_workers_override: Option<usize>,
    encrypted: bool,
    initial_nonce_id: u64,
    derived_key: Option<&'a [u8; 32]>,
    base_nonce: Option<&'a [u8; format::NONCE_LEN]>,
    cancel_flag: Option<&'a Arc<AtomicBool>>,
    job_ctrl: Option<&'a JobControl>,
    progress: &'a StreamingProgressCtx<'a>,
    produce: F,
) -> Result<(W, format::ArchiveIndex, u64, u64, usize), String>
where
    W: Write + Seek + Send,
    F: FnOnce(&mut StreamingPackSink<'a>) -> Result<(), String>,
{
    let base_workers = format::resolve_parallel_workers(turbo_mode);
    let worker_count = max_workers_override
        .filter(|&c| c > 0)
        .map(|c| c.clamp(1, 32))
        .unwrap_or(base_workers);
    let budget = ParallelByteBudget::new(worker_count);
    let task_queue = ParallelWorkQueue::<PackTask>::new();
    let done_queue = ParallelWorkQueue::<CompletedPackBlock>::new();
    let abort_flag = Arc::new(AtomicBool::new(false));
    let first_error = Arc::new(Mutex::new(None::<String>));
    let remaining_workers = Arc::new(AtomicUsize::new(worker_count));

    std::thread::scope(|scope| {
        let mut worker_handles = Vec::with_capacity(worker_count);
        for worker_idx in 0..worker_count {
            let tq = Arc::clone(&task_queue);
            let dq = Arc::clone(&done_queue);
            let bg = Arc::clone(&budget);
            let af = Arc::clone(&abort_flag);
            let fe = Arc::clone(&first_error);
            let rem = Arc::clone(&remaining_workers);

            let handle = scope.spawn(move || {
                let fail_all = |msg: String| {
                    record_pack_error(&fe, msg);
                    af.store(true, Ordering::SeqCst);
                    bg.abort();
                    tq.abort();
                    dq.abort();
                };

                loop {
                    if let Some(ctrl) = job_ctrl {
                        if !ctrl.wait_if_paused() {
                            fail_all("Pack operation cancelled by user".to_string());
                            break;
                        }
                        // Yield smoothly when ResourceScheduler prioritizes another concurrent pack job.
                        // worker_idx == 0 always runs so deadlock is impossible.
                        while worker_idx > 0
                            && !af.load(Ordering::SeqCst)
                            && !ctrl.is_cancelled()
                            && worker_idx >= ctrl.allocated_workers()
                        {
                            if !ctrl.wait_if_paused() {
                                break;
                            }
                            std::thread::sleep(Duration::from_millis(30));
                        }
                    }

                    let Some(task) = tq.pop() else {
                        break;
                    };

                    if af.load(Ordering::SeqCst)
                        || cancel_flag.map(|f| f.load(Ordering::SeqCst)).unwrap_or(false)
                    {
                        fail_all("Pack operation cancelled by user".to_string());
                        break;
                    }

                    let raw_len = task.raw_payload.len() as u64;
                    let sha_hex = format::sha256_hex(&task.raw_payload);
                    let mut reported_comp: usize = 0;

                    let active_level = job_ctrl
                        .map(|c| c.compression_level())
                        .unwrap_or(compression_level);
                    let active_policy = job_ctrl
                        .map(|c| c.compression_policy())
                        .unwrap_or(compression_policy);

                    let gpu_hint = if active_policy != CompressionPolicy::ForceCompressAll
                        && compute_backend != ComputeBackend::Cpu
                        && task.raw_payload.len() >= compute::GPU_HISTOGRAM_MIN_BYTES
                    {
                        let ent = compute::analyze_entropy_with_backend(
                            &task.raw_payload,
                            compute_backend,
                        );
                        if ent.likely_incompressible {
                            Some(true)
                        } else if ent.entropy_bits_per_byte < 6.60 {
                            // Definitely compressible — skip redundant CPU slice probe!
                            Some(false)
                        } else {
                            None
                        }
                    } else {
                        None
                    };

                    let comp_res = format::compress_payload_with_policy_and_progress(
                        &task.raw_payload,
                        task.path_hint.as_deref(),
                        active_level,
                        active_policy,
                        gpu_hint,
                        &|| {
                            af.load(Ordering::SeqCst)
                                || cancel_flag
                                    .map(|f| f.load(Ordering::SeqCst))
                                    .unwrap_or(false)
                        },
                        &|| job_ctrl.map(|c| c.wait_if_paused()).unwrap_or(true),
                        |chunk_raw_len, comp_so_far| {
                            let delta = comp_so_far.saturating_sub(reported_comp);
                            reported_comp = comp_so_far;
                            progress.on_compress_chunk(
                                &task.key,
                                chunk_raw_len as u64,
                                delta as u64,
                            );
                        },
                    );
                    drop(task.raw_payload);

                    let compressed = match comp_res {
                        Ok(c) => c,
                        Err(e) => {
                            fail_all(e);
                            break;
                        }
                    };

                    let payload_on_disk = if let (Some(k), Some(bn)) = (derived_key, base_nonce) {
                        match format::encrypt_block(k, bn, task.nonce_id, &task.key, &compressed) {
                            Ok(ct) => {
                                drop(compressed);
                                ct
                            }
                            Err(e) => {
                                fail_all(e);
                                break;
                            }
                        }
                    } else {
                        compressed
                    };

                    let comp_len = payload_on_disk.len() as u64;
                    let reported_u64 = reported_comp as u64;
                    if comp_len >= reported_u64 {
                        progress.adjust_compressed_out(comp_len - reported_u64, 0);
                    } else {
                        progress.adjust_compressed_out(0, reported_u64 - comp_len);
                    }

                    let prepared = PreparedBlock {
                        key: task.key.clone(),
                        app_id: task.app_id,
                        layer: task.layer,
                        subkey: task.subkey,
                        uncompressed_size: raw_len,
                        sha256_hex: sha_hex,
                        payload_on_disk,
                        encrypted: task.encrypted,
                        nonce_id: if task.encrypted {
                            Some(task.nonce_id)
                        } else {
                            None
                        },
                    };

                    if !dq.push(CompletedPackBlock {
                        seq: task.seq,
                        key: task.key,
                        raw_len,
                        comp_len,
                        prepared,
                        _permit: task.permit,
                    }) {
                        break;
                    }
                }

                if rem.fetch_sub(1, Ordering::SeqCst) == 1 {
                    dq.close();
                }
            });
            worker_handles.push(handle);
        }

        let writer_handle = {
            let dq = Arc::clone(&done_queue);
            let bg = Arc::clone(&budget);
            let af = Arc::clone(&abort_flag);
            let fe = Arc::clone(&first_error);
            let tq = Arc::clone(&task_queue);

            scope.spawn(
                move || -> Result<(W, format::ArchiveIndex, u64, u64, usize), String> {
                    let mut writer = archive_writer;
                    let mut next_write_seq: usize = 0;
                    let mut pending: BTreeMap<usize, CompletedPackBlock> = BTreeMap::new();
                    let mut total_uncomp: u64 = 0;
                    let mut total_comp: u64 = 0;
                    let mut block_count: usize = 0;

                    while let Some(item) = dq.pop() {
                        if af.load(Ordering::SeqCst) {
                            return Err(fe
                                .lock()
                                .unwrap_or_else(|p| p.into_inner())
                                .clone()
                                .unwrap_or_else(|| "Pack operation cancelled by user".to_string()));
                        }
                        pending.insert(item.seq, item);
                        while let Some(ready) = pending.remove(&next_write_seq) {
                            if let Err(e) = writer.write_prepared_block(&ready.prepared) {
                                record_pack_error(&fe, e.clone());
                                af.store(true, Ordering::SeqCst);
                                bg.abort();
                                tq.abort();
                                dq.abort();
                                return Err(e);
                            }
                            let key_label = ready.key.clone();
                            total_uncomp = total_uncomp.saturating_add(ready.raw_len);
                            total_comp = total_comp.saturating_add(ready.comp_len);
                            block_count += 1;
                            drop(ready);
                            next_write_seq += 1;

                            progress.emit_throttled(
                                format!("Packed {}", key_label),
                                Some(key_label),
                                None,
                                false,
                            );
                        }
                    }

                    if af.load(Ordering::SeqCst) {
                        return Err(fe
                            .lock()
                            .unwrap_or_else(|p| p.into_inner())
                            .clone()
                            .unwrap_or_else(|| "Pack operation cancelled by user".to_string()));
                    }

                    while let Some(ready) = pending.remove(&next_write_seq) {
                        writer.write_prepared_block(&ready.prepared)?;
                        total_uncomp = total_uncomp.saturating_add(ready.raw_len);
                        total_comp = total_comp.saturating_add(ready.comp_len);
                        block_count += 1;
                        drop(ready);
                        next_write_seq += 1;
                    }

                    if !pending.is_empty() {
                        return Err("Parallel pack sequence mismatch while flushing blocks".to_string());
                    }

                    let (raw_writer, index) = writer.finish()?;
                    Ok((raw_writer, index, total_uncomp, total_comp, block_count))
                },
            )
        };

        let mut sink = StreamingPackSink {
            next_seq: 0,
            initial_nonce_id,
            encrypted,
            cancel_flag,
            job_ctrl,
            progress,
            budget: Arc::clone(&budget),
            task_queue: Arc::clone(&task_queue),
            abort_flag: Arc::clone(&abort_flag),
            first_error: Arc::clone(&first_error),
        };

        let produce_res = produce(&mut sink);
        if let Err(ref e) = produce_res {
            record_pack_error(&first_error, e.clone());
            abort_flag.store(true, Ordering::SeqCst);
            budget.abort();
            task_queue.abort();
            done_queue.abort();
        } else {
            task_queue.close();
        }

        for h in worker_handles {
            if h.join().is_err() {
                record_pack_error(
                    &first_error,
                    "Compression worker thread panicked unexpectedly".to_string(),
                );
                abort_flag.store(true, Ordering::SeqCst);
                budget.abort();
                done_queue.abort();
            }
        }

        let writer_res = match writer_handle.join() {
            Ok(res) => res,
            Err(_) => Err("Archive writer thread panicked unexpectedly".to_string()),
        };

        if let Err(e) = produce_res {
            return Err(e);
        }
        if let Some(e) = first_error.lock().unwrap_or_else(|p| p.into_inner()).clone() {
            return Err(e);
        }
        writer_res
    })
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
    let s = p
        .to_string_lossy()
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_ascii_lowercase();
    s.strip_prefix(r"\\?\").unwrap_or(&s).to_string()
}

fn path_matches_or_inside(candidate_lower: &str, prefix_lower: &str) -> bool {
    if candidate_lower == prefix_lower {
        return true;
    }
    candidate_lower
        .strip_prefix(prefix_lower)
        .is_some_and(|rest| rest.starts_with('\\'))
}

pub(crate) fn resolve_app_layers_from_map<'a>(
    app_layer_selections: &'a HashMap<String, crate::models::AppLayerSelection>,
    selected_memory_subkeys: &'a HashMap<String, Vec<String>>,
    default_include_runtime: bool,
    default_include_cache: bool,
    app_id: &str,
) -> (bool, bool, bool, bool, Option<&'a [String]>) {
    if let Some(sel) = app_layer_selections.get(app_id) {
        let mem_subkeys = sel
            .selected_memory_subkeys
            .as_deref()
            .or_else(|| selected_memory_subkeys.get(app_id).map(|v| v.as_slice()));
        (
            sel.include_runtime,
            sel.include_cache,
            sel.include_registry,
            sel.include_shortcuts,
            mem_subkeys,
        )
    } else {
        (
            default_include_runtime,
            default_include_cache,
            true,
            true,
            selected_memory_subkeys.get(app_id).map(|v| v.as_slice()),
        )
    }
}

fn resolve_pack_app_layers<'a>(
    config: &'a PackConfig,
    app_id: &str,
) -> (bool, bool, bool, bool, Option<&'a [String]>) {
    resolve_app_layers_from_map(
        &config.app_layer_selections,
        &config.selected_memory_subkeys,
        config.include_runtime,
        config.include_cache,
        app_id,
    )
}

fn resolve_excluded_subpath_for_root(
    base_path: &Path,
    base_norm: &str,
    candidate_path: &Path,
) -> Option<String> {
    let cand_norm = norm_win_path_lower(candidate_path);
    if cand_norm != base_norm && path_matches_or_inside(&cand_norm, base_norm) {
        return Some(cand_norm);
    }
    if let (Ok(base_canon), Ok(cand_canon)) =
        (fs::canonicalize(base_path), fs::canonicalize(candidate_path))
    {
        if let Ok(rel) = cand_canon.strip_prefix(&base_canon) {
            if !rel.as_os_str().is_empty() {
                return Some(norm_win_path_lower(&base_path.join(rel)));
            }
        }
    }
    None
}

fn format_bytes_human(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{} B", bytes)
    }
}

pub(crate) fn estimate_extra_paths_raw_bytes(extra_paths: &[String]) -> u64 {
    let mut sum = 0u64;
    for raw in extra_paths {
        let p = Path::new(raw.trim());
        let Ok(meta) = fs::symlink_metadata(p) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_file() {
            sum = sum.saturating_add(meta.len());
        } else if meta.is_dir() {
            for entry in WalkDir::new(p).follow_links(false).into_iter().flatten() {
                if entry.file_type().is_file() {
                    if let Ok(md) = entry.metadata() {
                        sum = sum.saturating_add(md.len());
                    }
                }
            }
        }
    }
    sum
}

pub fn estimate_required_pack_output_bytes(
    output_mode: PackOutputMode,
    compression_level: i32,
    estimated_raw_bytes: u64,
    stub_bytes_hint: u64,
) -> u64 {
    let lvl = compression_level.clamp(1, 19);
    let ratio = if lvl <= 5 {
        0.72
    } else if lvl <= 12 {
        0.62
    } else {
        0.52
    };
    let est_payload = if estimated_raw_bytes == 0 {
        64 * 1024
    } else {
        ((estimated_raw_bytes as f64) * ratio)
            .ceil()
            .max(1024.0) as u64
    };
    let overhead = (est_payload / 100).clamp(64 * 1024, 4 * 1024 * 1024);
    let archive_est = if estimated_raw_bytes > 0 {
        est_payload
            .saturating_add(overhead)
            .min(estimated_raw_bytes.max(64 * 1024))
    } else {
        est_payload.saturating_add(overhead)
    };
    match output_mode {
        PackOutputMode::CloneboxOnly => archive_est,
        PackOutputMode::ExeOnly | PackOutputMode::InstallerFolder => {
            archive_est.saturating_add(stub_bytes_hint)
        }
        PackOutputMode::Both => archive_est
            .saturating_mul(2)
            .saturating_add(stub_bytes_hint),
    }
}

pub(crate) fn extract_stem_preserving_dots(path: &Path, fallback_name: &str) -> String {
    let raw_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let base = match raw_name {
        Some(name) => {
            let lower = name.to_ascii_lowercase();
            if lower.ends_with(".clonebox") && name.len() > ".clonebox".len() {
                &name[..name.len() - ".clonebox".len()]
            } else if lower.ends_with(".exe") && name.len() > ".exe".len() {
                &name[..name.len() - ".exe".len()]
            } else {
                name
            }
        }
        None => fallback_name,
    };
    sfx::sanitize_package_file_stem(base)
}

pub(crate) fn resolve_installer_folder_targets(
    requested_out: &Path,
    package_name: &str,
) -> (PathBuf, String, PathBuf, PathBuf) {
    let stem = extract_stem_preserving_dots(requested_out, package_name);
    let parent = requested_out
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let folder_dir = if parent
        .file_name()
        .and_then(|n| n.to_str())
        .map(|n| n.eq_ignore_ascii_case(&stem))
        .unwrap_or(false)
    {
        parent.to_path_buf()
    } else {
        parent.join(&stem)
    };
    let cbx_path = folder_dir.join(format!("{}.clonebox", stem));
    let setup_exe_path = folder_dir.join(format!("{}-Setup.exe", stem));
    (folder_dir, stem, cbx_path, setup_exe_path)
}

fn finalize_installer_folder_artifacts(
    folder_dir: &Path,
    setup_exe_path: &Path,
    stub_path: &Path,
    package_name: &str,
    icon_uri: Option<&str>,
    vsconfig_json: Option<&str>,
    cancel_flag: Option<&Arc<AtomicBool>>,
) -> Result<u64, String> {
    fs::create_dir_all(folder_dir).map_err(|e| {
        format!(
            "Failed to create installer folder '{}': {}",
            folder_dir.display(),
            e
        )
    })?;

    let setup_len = sfx::write_lightweight_setup_stub(
        stub_path,
        setup_exe_path,
        icon_uri,
        cancel_flag,
    )?;

    let ico_path = folder_dir.join("package.ico");
    let ico_opt = match icon_uri {
        Some(uri) if sfx::write_ico_file_from_data_uri(uri, &ico_path).is_ok() => Some(ico_path),
        _ => None,
    };

    if let Err(err) = sfx::apply_folder_icon_and_desktop_ini(
        folder_dir,
        ico_opt.as_deref(),
        Some(package_name),
    ) {
        let _ = err; // Fail-safe: folder icon metadata is best-effort and never blocks package completion
    }

    if let Some(vsc) = vsconfig_json {
        let _ = fs::write(folder_dir.join("visual_studio.vsconfig"), vsc.as_bytes());
    }

    Ok(setup_len)
}

pub(crate) fn check_target_drive_free_space(
    output_path: &Path,
    required_bytes: u64,
    free_space_override: Option<(&str, u64)>,
) -> Result<(), String> {
    let resolved = match free_space_override {
        Some((lbl, free)) => Some((lbl.to_string(), free)),
        None => get_free_space_for_path(output_path),
    };
    let Some((drive_label, free_bytes)) = resolved else {
        return Ok(());
    };
    if free_bytes < required_bytes {
        return Err(format!(
            "[INSUFFICIENT_DISK_SPACE] Insufficient free disk space on drive {} (required ~{}, available {}). Free up space or select another output drive. | مساحة القرص غير كافية على المحرك {} (المطلوب تقريباً {}، المتاح {}).",
            drive_label,
            format_bytes_human(required_bytes),
            format_bytes_human(free_bytes),
            drive_label,
            format_bytes_human(required_bytes),
            format_bytes_human(free_bytes),
        ));
    }
    Ok(())
}

fn strip_win_device_prefix(raw: &str) -> &str {
    if let Some(rest) = raw.strip_prefix(r"\\?\UNC\") {
        return rest;
    }
    if let Some(rest) = raw.strip_prefix(r"\\?\") {
        return rest;
    }
    if let Some(rest) = raw.strip_prefix(r"\??\") {
        return rest;
    }
    raw
}

fn norm_win_path_display_slash(p: &Path) -> String {
    let raw = p.to_string_lossy().replace('/', "\\");
    strip_win_device_prefix(&raw)
        .trim_end_matches('\\')
        .to_string()
}

fn relative_components_between(from_segs: &[&str], to_segs: &[&str]) -> String {
    let mut common = 0usize;
    while common < from_segs.len()
        && common < to_segs.len()
        && from_segs[common].eq_ignore_ascii_case(to_segs[common])
    {
        common += 1;
    }
    let mut out = Vec::new();
    for _ in common..from_segs.len() {
        out.push("..");
    }
    for seg in &to_segs[common..] {
        out.push(seg);
    }
    if out.is_empty() {
        ".".to_string()
    } else {
        out.join("/")
    }
}

fn resolve_internal_symlink_entry(
    base: &Path,
    entry_path: &Path,
    rel_slash: &str,
    full_rel: &str,
    md: &fs::Metadata,
) -> Result<Option<ArchiveEntry>, String> {
    let target = fs::read_link(entry_path).map_err(|e| format!("read_link failed: {}", e))?;
    let target_raw = target.to_string_lossy().to_string();
    let target_clean = strip_win_device_prefix(&target_raw).replace('\\', "/");

    let parent_rel = rel_slash.rsplit_once('/').map(|(p, _)| p).unwrap_or("");
    let parent_segs: Vec<&str> = if parent_rel.is_empty() {
        Vec::new()
    } else {
        parent_rel.split('/').filter(|s| !s.is_empty()).collect()
    };

    let rel_target: String = if target.is_relative()
        && !target_raw.starts_with(r"\\?\")
        && !target_raw.starts_with(r"\??\")
    {
        // Verify lexically that target never escapes root `base`
        let mut stack: Vec<String> = parent_segs.iter().map(|s| (*s).to_string()).collect();
        for seg in target_clean.split('/') {
            match seg {
                "" | "." => continue,
                ".." => {
                    if stack.pop().is_none() {
                        return Ok(None);
                    }
                }
                other => stack.push(other.to_string()),
            }
        }
        let cleaned = target_clean.trim_matches('/').to_string();
        if cleaned.is_empty() {
            ".".to_string()
        } else {
            cleaned
        }
    } else {
        // Windows junctions store absolute targets (often `\??\C:\...`); convert internal ones to relative
        let base_slash = norm_win_path_display_slash(base).replace('\\', "/");
        let target_slash = target_clean.trim_end_matches('/').to_string();
        let base_lower = base_slash.to_ascii_lowercase();
        let target_lower = target_slash.to_ascii_lowercase();
        let inside_base = target_lower == base_lower
            || target_lower
                .strip_prefix(&base_lower)
                .is_some_and(|rest| rest.starts_with('/'));
        if !inside_base {
            return Ok(None);
        }
        let target_rel_from_base = target_slash[base_slash.len()..].trim_start_matches('/');
        let to_segs: Vec<&str> = if target_rel_from_base.is_empty() {
            Vec::new()
        } else {
            target_rel_from_base
                .split('/')
                .filter(|s| !s.is_empty())
                .collect()
        };
        relative_components_between(&parent_segs, &to_segs)
    };

    #[cfg(target_os = "windows")]
    let target_is_dir = {
        use std::os::windows::fs::MetadataExt;
        (md.file_attributes() & 0x10) != 0
            || fs::metadata(entry_path).map(|m| m.is_dir()).unwrap_or(false)
    };
    #[cfg(not(target_os = "windows"))]
    let target_is_dir = fs::metadata(entry_path).map(|m| m.is_dir()).unwrap_or(false);

    let mut data = Vec::with_capacity(1 + rel_target.len());
    data.push(if target_is_dir { 1 } else { 0 });
    data.extend_from_slice(rel_target.as_bytes());
    Ok(Some(ArchiveEntry {
        entry_type: ENTRY_TYPE_SYMLINK,
        mtime_secs: file_mtime_secs(md),
        rel_path: full_rel.to_string(),
        data,
    }))
}

fn read_chunk_until_full_or_eof(
    file: &mut File,
    buf: &mut [u8],
    start_offset: usize,
) -> std::io::Result<usize> {
    let mut filled = start_offset;
    while filled < buf.len() {
        match file.read(&mut buf[filled..]) {
            Ok(0) => break,
            Ok(n) => filled += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
    Ok(filled)
}

#[allow(clippy::too_many_arguments)]
fn stream_large_file_chunks<F>(
    src_path: &Path,
    display_rel: &str,
    full_rel: &str,
    mtime_secs: u64,
    is_single_file_root: bool,
    meta_bytes: &[u8],
    part_idx: &mut usize,
    part_raw_bytes: &mut u64,
    entries: &mut Vec<ArchiveEntry>,
    any_part_emitted: &mut bool,
    part_hint: &mut Option<String>,
    reusable_chunk_buf: &mut Vec<u8>,
    cancel_flag: Option<&Arc<AtomicBool>>,
    skipped_locked: &Mutex<Vec<String>>,
    progress: Option<&StreamingProgressCtx<'_>>,
    on_part: &mut F,
) -> Result<(), String>
where
    F: FnMut(usize, bool, Vec<u8>, Option<&str>) -> Result<(), String>,
{
    let mut file = match open_file_shared_live(src_path) {
        Ok(f) => f,
        Err(e) if is_locked_or_denied_error(&e) => {
            record_skipped_locked(skipped_locked, src_path);
            return Ok(());
        }
        Err(e) => {
            if is_single_file_root {
                return Err(format!("Failed to open file '{}': {}", src_path.display(), e));
            }
            record_skipped_with_reason(skipped_locked, src_path, &e.to_string());
            return Ok(());
        }
    };

    if !entries.is_empty() {
        let taken = std::mem::take(entries);
        let hint = part_hint.take();
        *part_raw_bytes = 0;
        let mut final_entries = Vec::with_capacity(taken.len() + 1);
        final_entries.push(ArchiveEntry {
            entry_type: ENTRY_TYPE_META,
            mtime_secs: 0,
            rel_path: ROOTS_META_PATH.to_string(),
            data: meta_bytes.to_vec(),
        });
        final_entries.extend(taken);
        let encoded = format::encode_entries(&final_entries)?;
        on_part(*part_idx, true, encoded, hint.as_deref())?;
        *part_idx += 1;
        *any_part_emitted = true;
    }

    if reusable_chunk_buf.len() != LARGE_FILE_CHUNK_BYTES {
        reusable_chunk_buf.resize(LARGE_FILE_CHUNK_BYTES, 0);
    }

    let mut offset: u64 = 0;
    let mut carry_byte: Option<u8> = None;
    let mut chunk_num: usize = 0;

    loop {
        if cancel_flag.map(|f| f.load(Ordering::SeqCst)).unwrap_or(false) {
            return Err("Pack operation cancelled by user".to_string());
        }

        let start_pos = if let Some(b) = carry_byte.take() {
            reusable_chunk_buf[0] = b;
            1
        } else {
            0
        };

        let n = match read_chunk_until_full_or_eof(&mut file, reusable_chunk_buf, start_pos) {
            Ok(bytes_read) => bytes_read,
            Err(e) => {
                if chunk_num == 0 {
                    if is_locked_or_denied_error(&e) {
                        record_skipped_locked(skipped_locked, src_path);
                        return Ok(());
                    }
                    if !is_single_file_root {
                        record_skipped_with_reason(skipped_locked, src_path, &e.to_string());
                        return Ok(());
                    }
                }
                return Err(format!(
                    "Failed streaming large file '{}' at offset {}: {}",
                    src_path.display(),
                    offset,
                    e
                ));
            }
        };

        if n == 0 {
            if chunk_num == 0 {
                *part_hint = Some(display_rel.to_string());
                *part_raw_bytes = part_raw_bytes.saturating_add(25 + full_rel.len() as u64);
                entries.push(ArchiveEntry {
                    entry_type: ENTRY_TYPE_FILE,
                    mtime_secs,
                    rel_path: full_rel.to_string(),
                    data: Vec::new(),
                });
                if let Some(p) = progress {
                    p.on_file_read(0, display_rel);
                }
            }
            break;
        }

        let is_final = if n < LARGE_FILE_CHUNK_BYTES {
            true
        } else {
            let mut peek = [0u8; 1];
            loop {
                match file.read(&mut peek) {
                    Ok(0) => break true,
                    Ok(_) => {
                        carry_byte = Some(peek[0]);
                        break false;
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(e) => {
                        return Err(format!(
                            "Failed peeking next chunk for '{}' at offset {}: {}",
                            src_path.display(),
                            offset + n as u64,
                            e
                        ));
                    }
                }
            }
        };

        let mut data = Vec::with_capacity(9 + n);
        data.extend_from_slice(&offset.to_le_bytes());
        data.push(if is_final { 1 } else { 0 });
        data.extend_from_slice(&reusable_chunk_buf[..n]);

        let chunk_entry = ArchiveEntry {
            entry_type: ENTRY_TYPE_FILE_CHUNK,
            mtime_secs,
            rel_path: full_rel.to_string(),
            data,
        };
        let mut final_entries = Vec::with_capacity(2);
        final_entries.push(ArchiveEntry {
            entry_type: ENTRY_TYPE_META,
            mtime_secs: 0,
            rel_path: ROOTS_META_PATH.to_string(),
            data: meta_bytes.to_vec(),
        });
        final_entries.push(chunk_entry);
        let encoded = format::encode_entries(&final_entries)?;
        drop(final_entries);

        let has_more_parts = !is_final || *part_idx > 0;
        on_part(*part_idx, has_more_parts, encoded, Some(display_rel))?;
        *part_idx += 1;
        *any_part_emitted = true;

        if let Some(p) = progress {
            p.on_file_chunk_read(n as u64, display_rel, chunk_num == 0);
        }

        offset = offset.saturating_add(n as u64);
        chunk_num += 1;

        if is_final {
            break;
        }
    }

    Ok(())
}

fn stream_roots_into_parts<F>(
    roots: &[RootSource<'_>],
    globs: &[CompiledGlob],
    ctx: &TokenContext,
    cancel_flag: Option<&Arc<AtomicBool>>,
    skipped_locked: &Mutex<Vec<String>>,
    progress: Option<&StreamingProgressCtx<'_>>,
    part_raw_limit: u64,
    mut on_part: F,
) -> Result<(), String>
where
    F: FnMut(usize, bool, Vec<u8>, Option<&str>) -> Result<(), String>,
{
    let effective_limit = part_raw_limit.max(1024);
    let multi_root = roots.len() > 1;

    // Collect metadata for all existing roots upfront (just root descriptions, tiny)
    let mut active_roots: Vec<(&RootSource<'_>, BlockRootMeta, bool /*is_file*/, u64 /*mtime*/)> =
        Vec::new();
    for root in roots {
        if cancel_flag.map(|f| f.load(Ordering::SeqCst)).unwrap_or(false) {
            return Err("Pack operation cancelled by user".to_string());
        }
        let meta = match fs::symlink_metadata(root.source_path) {
            Ok(m) => m,
            Err(e) => {
                if is_locked_or_denied_error(&e) {
                    record_skipped_locked(skipped_locked, root.source_path);
                } else if e.kind() != std::io::ErrorKind::NotFound {
                    record_skipped_with_reason(skipped_locked, root.source_path, &e.to_string());
                }
                continue;
            }
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_file() {
            active_roots.push((
                root,
                BlockRootMeta {
                    id: root.id.clone(),
                    tokenized_root: root.tokenized_root.clone(),
                    dir_id: root.dir_id.clone(),
                    app_id: root.app_id.clone(),
                    is_single_file: true,
                },
                true,
                file_mtime_secs(&meta),
            ));
        } else if meta.is_dir() {
            active_roots.push((
                root,
                BlockRootMeta {
                    id: root.id.clone(),
                    tokenized_root: root.tokenized_root.clone(),
                    dir_id: root.dir_id.clone(),
                    app_id: root.app_id.clone(),
                    is_single_file: false,
                },
                false,
                0,
            ));
        }
    }

    if active_roots.is_empty() {
        return Ok(());
    }

    let root_metas: Vec<BlockRootMeta> = active_roots.iter().map(|(_, rm, _, _)| rm.clone()).collect();
    let meta_bytes = serde_json::to_vec(&root_metas)
        .map_err(|e| format!("Failed to serialize block root metadata: {}", e))?;

    let mut part_idx: usize = 0;
    let mut part_raw_bytes: u64 = 0;
    let mut entries: Vec<ArchiveEntry> = Vec::new();
    let mut any_part_emitted = false;
    let mut part_hint: Option<String> = None;
    let mut reusable_chunk_buf: Vec<u8> = Vec::new();

    let flush_part = |part_idx: &mut usize,
                      part_raw_bytes: &mut u64,
                      entries: &mut Vec<ArchiveEntry>,
                      any_part_emitted: &mut bool,
                      part_hint: &mut Option<String>,
                      has_more_parts: bool,
                      on_part: &mut F|
     -> Result<(), String> {
        let taken = std::mem::take(entries);
        let hint = part_hint.take();
        *part_raw_bytes = 0;
        let mut final_entries = Vec::with_capacity(taken.len() + 1);
        final_entries.push(ArchiveEntry {
            entry_type: ENTRY_TYPE_META,
            mtime_secs: 0,
            rel_path: ROOTS_META_PATH.to_string(),
            data: meta_bytes.clone(),
        });
        final_entries.extend(taken);
        let encoded = format::encode_entries(&final_entries)?;
        drop(final_entries);
        on_part(*part_idx, has_more_parts, encoded, hint.as_deref())?;
        *part_idx += 1;
        *any_part_emitted = true;
        Ok(())
    };

    for (root, _, is_file, single_mtime) in active_roots {
        if cancel_flag.map(|f| f.load(Ordering::SeqCst)).unwrap_or(false) {
            return Err("Pack operation cancelled by user".to_string());
        }

        if is_file {
            let file_name = root
                .source_path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("file")
                .to_string();
            if should_exclude(&file_name, &file_name, false, globs) {
                continue;
            }
            let rel_path = if multi_root {
                format!("{}/{}", root.id, file_name)
            } else {
                file_name.clone()
            };
            let file_len = fs::metadata(root.source_path).map(|m| m.len()).unwrap_or(0);
            if file_len > LARGE_FILE_CHUNK_BYTES as u64 {
                stream_large_file_chunks(
                    root.source_path,
                    &file_name,
                    &rel_path,
                    single_mtime,
                    true,
                    &meta_bytes,
                    &mut part_idx,
                    &mut part_raw_bytes,
                    &mut entries,
                    &mut any_part_emitted,
                    &mut part_hint,
                    &mut reusable_chunk_buf,
                    cancel_flag,
                    skipped_locked,
                    progress,
                    &mut on_part,
                )?;
                continue;
            }
            if !entries.is_empty()
                && (part_raw_bytes >= effective_limit
                    || part_raw_bytes.saturating_add(file_len) > effective_limit)
            {
                flush_part(
                    &mut part_idx,
                    &mut part_raw_bytes,
                    &mut entries,
                    &mut any_part_emitted,
                    &mut part_hint,
                    true,
                    &mut on_part,
                )?;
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
            let raw_len = bytes.len() as u64;
            let processed = tokenize_config_bytes(&file_name, &bytes, ctx);
            drop(bytes);
            if let Some(p) = progress {
                p.on_file_read(raw_len, &file_name);
            }
            if entries.is_empty() {
                part_hint = Some(file_name);
            } else {
                part_hint = None;
            }
            part_raw_bytes =
                part_raw_bytes.saturating_add(25 + rel_path.len() as u64 + processed.len() as u64);
            entries.push(ArchiveEntry {
                entry_type: ENTRY_TYPE_FILE,
                mtime_secs: single_mtime,
                rel_path,
                data: processed,
            });
            continue;
        }

        let base = root.source_path;
        let excluded_subpaths = &root.excluded_subpaths;
        let walker = WalkDir::new(base)
            .follow_links(false)
            .into_iter()
            .filter_entry(|e| {
                if e.depth() == 0 {
                    return true;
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
                let is_dir_check = e.file_type().is_dir() && !e.path_is_symlink();
                !should_exclude(&rel_slash, &fname, is_dir_check, globs)
            });

        for item in walker {
            if cancel_flag.map(|f| f.load(Ordering::SeqCst)).unwrap_or(false) {
                return Err("Pack operation cancelled by user".to_string());
            }
            let entry = match item {
                Ok(e) => e,
                Err(walk_err) => {
                    let target_p = walk_err.path().unwrap_or(base);
                    if let Some(io_err) = walk_err.io_error() {
                        if is_locked_or_denied_error(io_err) {
                            record_skipped_locked(skipped_locked, target_p);
                        } else {
                            record_skipped_with_reason(
                                skipped_locked,
                                target_p,
                                &io_err.to_string(),
                            );
                        }
                    } else {
                        record_skipped_with_reason(
                            skipped_locked,
                            target_p,
                            &walk_err.to_string(),
                        );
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
            let md = match entry.metadata() {
                Ok(m) => m,
                Err(e) => {
                    if e.io_error().is_some_and(is_locked_or_denied_error) {
                        record_skipped_locked(skipped_locked, entry.path());
                    } else {
                        record_skipped_with_reason(skipped_locked, entry.path(), &e.to_string());
                    }
                    continue;
                }
            };

            if md.file_type().is_symlink() {
                match resolve_internal_symlink_entry(base, entry.path(), &rel_slash, &full_rel, &md)
                {
                    Ok(Some(sym_entry)) => {
                        if !entries.is_empty() && part_raw_bytes >= effective_limit {
                            flush_part(
                                &mut part_idx,
                                &mut part_raw_bytes,
                                &mut entries,
                                &mut any_part_emitted,
                                &mut part_hint,
                                true,
                                &mut on_part,
                            )?;
                        }
                        part_hint = None;
                        part_raw_bytes = part_raw_bytes.saturating_add(
                            25 + sym_entry.rel_path.len() as u64 + sym_entry.data.len() as u64,
                        );
                        entries.push(sym_entry);
                    }
                    Ok(None) => {}
                    Err(e) => {
                        record_skipped_with_reason(skipped_locked, entry.path(), &e);
                    }
                }
            } else if md.is_dir() {
                if !entries.is_empty() && part_raw_bytes >= effective_limit {
                    flush_part(
                        &mut part_idx,
                        &mut part_raw_bytes,
                        &mut entries,
                        &mut any_part_emitted,
                        &mut part_hint,
                        true,
                        &mut on_part,
                    )?;
                }
                part_raw_bytes = part_raw_bytes.saturating_add(25 + full_rel.len() as u64);
                entries.push(ArchiveEntry {
                    entry_type: ENTRY_TYPE_DIR,
                    mtime_secs: file_mtime_secs(&md),
                    rel_path: full_rel,
                    data: Vec::new(),
                });
            } else if md.is_file() {
                let file_len = md.len();
                if file_len > LARGE_FILE_CHUNK_BYTES as u64 {
                    stream_large_file_chunks(
                        entry.path(),
                        &rel_slash,
                        &full_rel,
                        file_mtime_secs(&md),
                        false,
                        &meta_bytes,
                        &mut part_idx,
                        &mut part_raw_bytes,
                        &mut entries,
                        &mut any_part_emitted,
                        &mut part_hint,
                        &mut reusable_chunk_buf,
                        cancel_flag,
                        skipped_locked,
                        progress,
                        &mut on_part,
                    )?;
                    continue;
                }
                if !entries.is_empty()
                    && (part_raw_bytes >= effective_limit
                        || part_raw_bytes.saturating_add(file_len) > effective_limit)
                {
                    flush_part(
                        &mut part_idx,
                        &mut part_raw_bytes,
                        &mut entries,
                        &mut any_part_emitted,
                        &mut part_hint,
                        true,
                        &mut on_part,
                    )?;
                }
                let raw_bytes = match read_file_shared_live(entry.path()) {
                    Ok(b) => b,
                    Err(e) if is_locked_or_denied_error(&e) => {
                        record_skipped_locked(skipped_locked, entry.path());
                        continue;
                    }
                    Err(e) => {
                        record_skipped_with_reason(skipped_locked, entry.path(), &e.to_string());
                        continue;
                    }
                };
                let raw_len = raw_bytes.len() as u64;
                let processed = tokenize_config_bytes(&rel_slash, &raw_bytes, ctx);
                drop(raw_bytes);
                if let Some(p) = progress {
                    p.on_file_read(raw_len, &rel_slash);
                }
                if entries.iter().all(|e| e.entry_type == ENTRY_TYPE_DIR) {
                    part_hint = Some(rel_slash.clone());
                } else {
                    part_hint = None;
                }
                part_raw_bytes = part_raw_bytes
                    .saturating_add(25 + full_rel.len() as u64 + processed.len() as u64);
                entries.push(ArchiveEntry {
                    entry_type: ENTRY_TYPE_FILE,
                    mtime_secs: file_mtime_secs(&md),
                    rel_path: full_rel,
                    data: processed,
                });
            }
        }
    }

    if !entries.is_empty() || !any_part_emitted {
        let has_more_parts = part_idx > 0;
        flush_part(
            &mut part_idx,
            &mut part_raw_bytes,
            &mut entries,
            &mut any_part_emitted,
            &mut part_hint,
            has_more_parts,
            &mut on_part,
        )?;
    }

    Ok(())
}

#[cfg(test)]
fn collect_roots_block_entries(
    roots: &[RootSource<'_>],
    globs: &[CompiledGlob],
    ctx: &TokenContext,
    cancel_flag: Option<&Arc<AtomicBool>>,
    skipped_locked: &Mutex<Vec<String>>,
    progress: Option<&StreamingProgressCtx<'_>>,
) -> Result<Option<Vec<u8>>, String> {
    let mut out = None;
    stream_roots_into_parts(
        roots,
        globs,
        ctx,
        cancel_flag,
        skipped_locked,
        progress,
        u64::MAX,
        |_, _, payload, _| {
            out = Some(payload);
            Ok(())
        },
    )?;
    Ok(out)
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

fn tokenize_root_for_path(path: &Path, ctx: &TokenContext) -> String {
    if path.is_file() {
        let parent = path
            .parent()
            .map(|par| par.to_string_lossy().to_string())
            .unwrap_or_default();
        tokenize_path(&parent, ctx)
    } else {
        tokenize_path(&path.to_string_lossy(), ctx)
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn pack_single_footprint_into_sink(
    fp: &AppFootprint,
    app_include_runtime: bool,
    app_include_cache: bool,
    app_include_registry: bool,
    app_include_shortcuts: bool,
    selected_subkeys: Option<&[String]>,
    globs: &[CompiledGlob],
    ctx: &TokenContext,
    standard_ctx: &TokenContext,
    cancel_flag: Option<&Arc<AtomicBool>>,
    skipped_locked: &Mutex<Vec<String>>,
    progress: &StreamingProgressCtx<'_>,
    part_raw_limit: u64,
    sink: &mut StreamingPackSink<'_>,
    app_summaries: &mut Vec<PackageAppSummary>,
    all_heavy_dirs: &mut Vec<HeavyDirInfo>,
    seen_heavy_ids: &mut HashSet<String>,
    all_env_vars: &mut Vec<EnvVarEntry>,
    seen_env_keys: &mut HashSet<(String, String)>,
) -> Result<(), String> {
    let memory_paths: Vec<MemorySubItem> = fp
        .memory_items
        .iter()
        .filter(|mem| match selected_subkeys {
            Some(list) => list.iter().any(|s| s == &mem.subkey),
            None => mem.selected_by_default,
        })
        .map(|mem| {
            let mut cloned = mem.clone();
            cloned.path = tokenize_path(&cloned.path, standard_ctx);
            cloned
        })
        .collect();

    let has_in_folder_selected_mem = fp.install_location.as_deref().is_some_and(|inst| {
        let inst_path = Path::new(inst);
        let inst_norm = norm_win_path_lower(inst_path);
        fp.memory_items.iter().any(|mem| {
            let is_selected = match selected_subkeys {
                Some(list) => list.iter().any(|s| s == &mem.subkey),
                None => mem.selected_by_default,
            };
            if !is_selected {
                return false;
            }
            let mem_norm = norm_win_path_lower(Path::new(&mem.path));
            path_matches_or_inside(&mem_norm, &inst_norm)
                || resolve_excluded_subpath_for_root(inst_path, &inst_norm, Path::new(&mem.path))
                    .is_some()
        })
    });

    app_summaries.push(PackageAppSummary {
        id: fp.app_id.clone(),
        name: fp.app_name.clone(),
        version: fp.version.clone(),
        icon_base64: fp.icon_base64.clone(),
        recipe_id: None,
        linked_app_ids: fp.linked_app_ids.clone(),
        original_install_location: if app_include_runtime || has_in_folder_selected_mem {
            fp.install_location
                .as_ref()
                .map(|p| tokenize_path(p, standard_ctx))
        } else {
            None
        },
        memory_paths: memory_paths.clone(),
        is_store_app: fp.app_id.starts_with("msstore::"),
        package_family_name: fp.app_id.strip_prefix("msstore::").map(|s| s.to_string()),
        winget_hint: None,
        store_product_id: None,
    });

    if app_include_cache {
        for hd in &fp.cache_paths {
            if seen_heavy_ids.insert(hd.id.clone()) {
                let mut tokenized_hd = hd.clone();
                tokenized_hd.path = tokenize_path(&hd.path, standard_ctx);
                all_heavy_dirs.push(tokenized_hd);
            }
        }
    }
    let install_reloc_id = format!("{}_install", fp.app_id);
    for hd in &fp.relocation_items {
        let is_install_reloc = hd.id == install_reloc_id;
        let include_reloc = if is_install_reloc {
            app_include_runtime
        } else {
            app_include_cache
        };
        if include_reloc && seen_heavy_ids.insert(hd.id.clone()) {
            let mut tokenized_hd = hd.clone();
            tokenized_hd.path = tokenize_path(&hd.path, standard_ctx);
            all_heavy_dirs.push(tokenized_hd);
        }
    }

    // Icon block
    if let Some(ref icon_b64) = fp.icon_base64 {
        if !icon_b64.is_empty() {
            sink.write_block(
                format!("icon.{}", fp.app_id),
                fp.app_id.clone(),
                "icon".to_string(),
                None,
                icon_b64.as_bytes().to_vec(),
                true,
            )?;
        }
    }

    // Runtime block (automatically excluding any in-folder memory/cache subpaths, streamed in bounded parts)
    if app_include_runtime {
        if let Some(ref install_loc) = fp.install_location {
            let install_path = Path::new(install_loc);
            if install_path.exists() {
                let install_norm = norm_win_path_lower(install_path);
                let mut runtime_excluded: Vec<String> = Vec::new();
                for mem in &fp.memory_items {
                    if let Some(sub) = resolve_excluded_subpath_for_root(
                        install_path,
                        &install_norm,
                        Path::new(&mem.path),
                    ) {
                        if !runtime_excluded.contains(&sub) {
                            runtime_excluded.push(sub);
                        }
                    }
                }
                for hd in fp.cache_paths.iter().chain(fp.relocation_items.iter()) {
                    if let Some(sub) = resolve_excluded_subpath_for_root(
                        install_path,
                        &install_norm,
                        Path::new(&hd.path),
                    ) {
                        if !runtime_excluded.contains(&sub) {
                            runtime_excluded.push(sub);
                        }
                    }
                }

                let root = RootSource {
                    id: "0".to_string(),
                    tokenized_root: format!("{{{{INSTALL_ROOT:{}}}}}", fp.app_id),
                    dir_id: None,
                    app_id: Some(fp.app_id.clone()),
                    source_path: install_path,
                    excluded_subpaths: runtime_excluded,
                };
                let base_key = format!("{}.runtime", fp.app_id);
                stream_roots_into_parts(
                    &[root],
                    globs,
                    ctx,
                    cancel_flag,
                    skipped_locked,
                    Some(progress),
                    part_raw_limit,
                    |part_idx, has_more_parts, payload, hint| {
                        let part_key = if part_idx == 0 && !has_more_parts {
                            base_key.clone()
                        } else {
                            format!("{}.part_{:04}", base_key, part_idx + 1)
                        };
                        sink.write_block_with_hint(
                            part_key,
                            fp.app_id.clone(),
                            "runtime".to_string(),
                            None,
                            hint.map(|s| s.to_string()),
                            payload,
                            false,
                        )
                    },
                )?;
            }
        }
    }

    // Memory subkey blocks (excluding descendant cache/reloc/more-specific memory dirs, streamed in bounded parts)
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
            if let Some(sub) =
                resolve_excluded_subpath_for_root(mem_path, &mem_norm, Path::new(&hd.path))
            {
                if !excluded_subpaths.contains(&sub) {
                    excluded_subpaths.push(sub);
                }
            }
        }
        for (other_idx, other_mem) in fp.memory_items.iter().enumerate() {
            if other_idx == mem_idx {
                continue;
            }
            if let Some(sub) = resolve_excluded_subpath_for_root(
                mem_path,
                &mem_norm,
                Path::new(&other_mem.path),
            ) {
                if !excluded_subpaths.contains(&sub) {
                    excluded_subpaths.push(sub);
                }
            }
        }
        let tokenized_root = tokenize_root_for_path(mem_path, ctx);
        let root = RootSource {
            id: "0".to_string(),
            tokenized_root,
            dir_id: None,
            app_id: Some(fp.app_id.clone()),
            source_path: mem_path,
            excluded_subpaths,
        };
        let base_key = format!("{}.memory.{}", fp.app_id, mem.subkey);
        stream_roots_into_parts(
            &[root],
            globs,
            ctx,
            cancel_flag,
            skipped_locked,
            Some(progress),
            part_raw_limit,
            |part_idx, has_more_parts, payload, hint| {
                let part_key = if part_idx == 0 && !has_more_parts {
                    base_key.clone()
                } else {
                    format!("{}.part_{:04}", base_key, part_idx + 1)
                };
                sink.write_block_with_hint(
                    part_key,
                    fp.app_id.clone(),
                    "memory".to_string(),
                    Some(mem.subkey.clone()),
                    hint.map(|s| s.to_string()),
                    payload,
                    false,
                )
            },
        )?;
    }

    // Cache block (streamed in bounded parts)
    if app_include_cache && !fp.cache_paths.is_empty() {
        let roots: Vec<RootSource<'_>> = fp
            .cache_paths
            .iter()
            .enumerate()
            .filter(|(_, hd)| Path::new(&hd.path).exists())
            .map(|(idx, hd)| {
                let hd_path = Path::new(&hd.path);
                let tokenized_root = if hd_path.is_file() {
                    tokenize_root_for_path(hd_path, ctx)
                } else {
                    format!("{{{{HEAVY_DIR:{}}}}}", hd.id)
                };
                RootSource {
                    id: idx.to_string(),
                    tokenized_root,
                    dir_id: Some(hd.id.clone()),
                    app_id: Some(fp.app_id.clone()),
                    source_path: hd_path,
                    excluded_subpaths: Vec::new(),
                }
            })
            .collect();
        if !roots.is_empty() {
            let base_key = format!("{}.cache", fp.app_id);
            stream_roots_into_parts(
                &roots,
                globs,
                ctx,
                cancel_flag,
                skipped_locked,
                Some(progress),
                part_raw_limit,
                |part_idx, has_more_parts, payload, hint| {
                    let part_key = if part_idx == 0 && !has_more_parts {
                        base_key.clone()
                    } else {
                        format!("{}.part_{:04}", base_key, part_idx + 1)
                    };
                    sink.write_block_with_hint(
                        part_key,
                        fp.app_id.clone(),
                        "cache".to_string(),
                        None,
                        hint.map(|s| s.to_string()),
                        payload,
                        false,
                    )
                },
            )?;
        }
    }

    // Registry block
    if app_include_registry && !fp.registry_keys.is_empty() {
        let mut dumps: Vec<RegistryKeyDump> = Vec::new();
        for entry in &fp.registry_keys {
            if let Ok(mut dump) = export_registry_subtree(&entry.hive, &entry.key_path) {
                tokenize_registry_dump(&mut dump, ctx);
                dumps.push(dump);
            }
        }
        if !dumps.is_empty() {
            let bytes = serde_json::to_vec(&dumps)
                .map_err(|e| format!("Failed to serialize registry dump: {}", e))?;
            sink.write_block(
                format!("{}.registry", fp.app_id),
                fp.app_id.clone(),
                "registry".to_string(),
                None,
                bytes,
                true,
            )?;
        }
    }

    // Env vars block
    if !fp.env_vars.is_empty()
        && (app_include_runtime || app_include_registry || !memory_paths.is_empty())
    {
        let mut tokenized_envs = Vec::with_capacity(fp.env_vars.len());
        for env in &fp.env_vars {
            let mut e = env.clone();
            e.value = tokenize_string(&env.value, ctx);
            if seen_env_keys.insert((e.scope.to_ascii_lowercase(), e.name.to_ascii_uppercase())) {
                all_env_vars.push(e.clone());
            }
            tokenized_envs.push(e);
        }
        let bytes = serde_json::to_vec(&tokenized_envs)
            .map_err(|e| format!("Failed to serialize env vars: {}", e))?;
        sink.write_block(
            format!("{}.env", fp.app_id),
            fp.app_id.clone(),
            "env".to_string(),
            None,
            bytes,
            true,
        )?;
    }

    // Shortcuts block
    if app_include_shortcuts && !fp.shortcuts.is_empty() {
        let tokenized_shortcuts: Vec<ShortcutEntry> = fp
            .shortcuts
            .iter()
            .map(|s| ShortcutEntry {
                name: s.name.clone(),
                location: s.location.clone(),
                lnk_path: tokenize_path(&s.lnk_path, ctx),
                target_path: tokenize_path(&s.target_path, ctx),
                arguments: s.arguments.as_ref().map(|a| tokenize_string(a, ctx)),
                icon_path: s.icon_path.as_ref().map(|i| tokenize_path(i, ctx)),
            })
            .collect();
        let bytes = serde_json::to_vec(&tokenized_shortcuts)
            .map_err(|e| format!("Failed to serialize shortcuts: {}", e))?;
        sink.write_block(
            format!("{}.shortcuts", fp.app_id),
            fp.app_id.clone(),
            "shortcuts".to_string(),
            None,
            bytes,
            true,
        )?;
    }

    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn pack_extra_items_into_sink(
    extra_paths: &[String],
    extra_registry_keys: &[String],
    extra_env_vars: &[String],
    key_suffix: Option<&str>,
    globs: &[CompiledGlob],
    ctx: &TokenContext,
    cancel_flag: Option<&Arc<AtomicBool>>,
    skipped_locked: &Mutex<Vec<String>>,
    progress: &StreamingProgressCtx<'_>,
    part_raw_limit: u64,
    sink: &mut StreamingPackSink<'_>,
    all_env_vars: &mut Vec<EnvVarEntry>,
    seen_env_keys: &mut HashSet<(String, String)>,
) -> Result<(), String> {
    let suffix = key_suffix
        .filter(|s| !s.is_empty())
        .map(|s| format!(".{}", s))
        .unwrap_or_default();
    if !extra_paths.is_empty() {
        let extra_roots: Vec<RootSource<'_>> = extra_paths
            .iter()
            .enumerate()
            .filter(|(_, p)| Path::new(p.trim()).exists())
            .map(|(idx, p)| {
                let path_obj = Path::new(p.trim());
                let tokenized = tokenize_root_for_path(path_obj, ctx);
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
            let base_key = format!("extra.memory.extra_paths{}", suffix);
            stream_roots_into_parts(
                &extra_roots,
                globs,
                ctx,
                cancel_flag,
                skipped_locked,
                Some(progress),
                part_raw_limit,
                |part_idx, has_more_parts, payload, hint| {
                    let part_key = if part_idx == 0 && !has_more_parts {
                        base_key.clone()
                    } else {
                        format!("{}.part_{:04}", base_key, part_idx + 1)
                    };
                    sink.write_block_with_hint(
                        part_key,
                        "extra".to_string(),
                        "memory".to_string(),
                        Some("extra_paths".to_string()),
                        hint.map(|s| s.to_string()),
                        payload,
                        false,
                    )
                },
            )?;
        }
    }

    if !extra_registry_keys.is_empty() {
        let mut extra_dumps = Vec::new();
        for raw_key in extra_registry_keys {
            if let Some((hive, subkey)) = parse_registry_spec(raw_key) {
                if let Ok(mut dump) = export_registry_subtree(&hive, &subkey) {
                    tokenize_registry_dump(&mut dump, ctx);
                    extra_dumps.push(dump);
                }
            }
        }
        if !extra_dumps.is_empty() {
            let bytes = serde_json::to_vec(&extra_dumps)
                .map_err(|e| format!("Failed to serialize extra registry keys: {}", e))?;
            sink.write_block(
                format!("extra.registry{}", suffix),
                "extra".to_string(),
                "registry".to_string(),
                None,
                bytes,
                true,
            )?;
        }
    }

    if !extra_env_vars.is_empty() {
        let system_envs = read_env_vars();
        let mut extra_envs = Vec::new();
        for name in extra_env_vars {
            let clean_name = name.trim();
            if clean_name.is_empty() {
                continue;
            }
            if let Some(found) = system_envs
                .iter()
                .find(|e| e.name.eq_ignore_ascii_case(clean_name))
            {
                let mut e = found.clone();
                e.value = tokenize_string(&found.value, ctx);
                if seen_env_keys.insert((e.scope.to_ascii_lowercase(), e.name.to_ascii_uppercase()))
                {
                    all_env_vars.push(e.clone());
                }
                extra_envs.push(e);
            } else if let Ok(val) = std::env::var(clean_name) {
                let e = EnvVarEntry {
                    scope: "user".to_string(),
                    name: clean_name.to_string(),
                    value: tokenize_string(&val, ctx),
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
            sink.write_block(
                format!("extra.env{}", suffix),
                "extra".to_string(),
                "env".to_string(),
                None,
                bytes,
                true,
            )?;
        }
    }

    Ok(())
}

pub fn pack_bundle_with_control(
    config: &PackConfig,
    footprints: &[AppFootprint],
    app: Option<&tauri::AppHandle>,
    job_ctrl: Option<&JobControl>,
    job_id: &str,
    reserved_bytes_other_jobs: u64,
) -> Result<PackResult, String> {
    let cancel_ref = job_ctrl.map(|c| &c.cancel);
    pack_bundle_with_control_and_limits(
        config,
        footprints,
        app,
        cancel_ref,
        job_ctrl,
        job_id,
        DEFAULT_STREAMING_PART_RAW_LIMIT,
        None,
        sfx::MAX_EMBEDDED_SFX_BYTES,
        None,
        reserved_bytes_other_jobs,
    )
}

pub fn pack_bundle_with_job(
    config: &PackConfig,
    footprints: &[AppFootprint],
    app: Option<&tauri::AppHandle>,
    cancel_flag: Option<&Arc<AtomicBool>>,
    job_id: &str,
) -> Result<PackResult, String> {
    pack_bundle_with_options(
        config,
        footprints,
        app,
        cancel_flag,
        job_id,
        DEFAULT_STREAMING_PART_RAW_LIMIT,
        None,
    )
}

pub fn pack_bundle_with_options(
    config: &PackConfig,
    footprints: &[AppFootprint],
    app: Option<&tauri::AppHandle>,
    cancel_flag: Option<&Arc<AtomicBool>>,
    job_id: &str,
    part_raw_limit: u64,
    free_space_override: Option<(&str, u64)>,
) -> Result<PackResult, String> {
    pack_bundle_with_limits(
        config,
        footprints,
        app,
        cancel_flag,
        job_id,
        part_raw_limit,
        free_space_override,
        sfx::MAX_EMBEDDED_SFX_BYTES,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn pack_bundle_with_limits(
    config: &PackConfig,
    footprints: &[AppFootprint],
    app: Option<&tauri::AppHandle>,
    cancel_flag: Option<&Arc<AtomicBool>>,
    job_id: &str,
    part_raw_limit: u64,
    free_space_override: Option<(&str, u64)>,
    sfx_limit_bytes: u64,
    stub_override: Option<&Path>,
) -> Result<PackResult, String> {
    pack_bundle_with_control_and_limits(
        config,
        footprints,
        app,
        cancel_flag,
        None,
        job_id,
        part_raw_limit,
        free_space_override,
        sfx_limit_bytes,
        stub_override,
        0,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn pack_bundle_with_control_and_limits(
    config: &PackConfig,
    footprints: &[AppFootprint],
    app: Option<&tauri::AppHandle>,
    cancel_flag: Option<&Arc<AtomicBool>>,
    job_ctrl: Option<&JobControl>,
    job_id: &str,
    part_raw_limit: u64,
    free_space_override: Option<(&str, u64)>,
    sfx_limit_bytes: u64,
    stub_override: Option<&Path>,
    reserved_bytes_other_jobs: u64,
) -> Result<PackResult, String> {
    let start = Instant::now();

    if footprints.is_empty()
        && config.extra_paths.is_empty()
        && config.extra_registry_keys.is_empty()
        && config.extra_env_vars.is_empty()
    {
        return Err("Nothing selected to pack: no footprints or extra items provided".to_string());
    }

    let mut effective_footprints: Vec<AppFootprint> = footprints
        .iter()
        .map(|fp| {
            let mut cloned = fp.clone();
            if let Some(ov) = config.footprint_overrides.get(&fp.app_id) {
                apply_footprint_override(&mut cloned, None, Some(ov));
            }
            cloned
        })
        .collect();

    let requested_mode = config.effective_output_mode();
    let requested_out = PathBuf::from(&config.output_path);
    let requested_is_exe = requested_out
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("exe"))
        .unwrap_or(false);

    let estimated_footprints_bytes: u64 = effective_footprints
        .iter()
        .map(|fp| {
            let (app_include_runtime, app_include_cache, _, _, selected_subkeys) =
                resolve_pack_app_layers(config, &fp.app_id);
            let mut sum = 0u64;
            if app_include_runtime {
                sum = sum.saturating_add(fp.runtime_size_bytes);
            }
            for mem in &fp.memory_items {
                let is_selected = match selected_subkeys {
                    Some(list) => list.iter().any(|s| s == &mem.subkey),
                    None => mem.selected_by_default,
                };
                if is_selected {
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
        .sum();
    let estimated_extra_bytes = estimate_extra_paths_raw_bytes(&config.extra_paths);
    let estimated_collect_bytes = estimated_footprints_bytes.saturating_add(estimated_extra_bytes);

    let stub_bytes_hint = if requested_mode == PackOutputMode::CloneboxOnly {
        0
    } else if let Some(stub) = stub_override {
        fs::metadata(stub).map(|m| m.len()).unwrap_or(8 * 1024 * 1024)
    } else {
        sfx::find_sfx_stub_exe()
            .ok()
            .and_then(|p| fs::metadata(p).ok())
            .map(|m| m.len())
            .unwrap_or(8 * 1024 * 1024)
    };

    // Enforce Windows PE 4 GiB ceiling upfront: reroute ExeOnly/Both to icon-branded InstallerFolder
    let mut oversize_sfx_rerouted = false;
    let mut output_mode = if matches!(requested_mode, PackOutputMode::ExeOnly | PackOutputMode::Both) {
        let est_exe_bytes = estimate_required_pack_output_bytes(
            PackOutputMode::ExeOnly,
            config.compression_level,
            estimated_collect_bytes,
            stub_bytes_hint,
        );
        if est_exe_bytes > sfx_limit_bytes {
            oversize_sfx_rerouted = true;
            PackOutputMode::InstallerFolder
        } else {
            requested_mode
        }
    } else {
        requested_mode
    };

    let (installer_folder_dir, installer_stem, installer_cbx_path, installer_setup_exe) =
        resolve_installer_folder_targets(&requested_out, &config.package_name);

    let mut primary_out = match output_mode {
        PackOutputMode::ExeOnly => {
            if requested_is_exe {
                requested_out.clone()
            } else {
                requested_out.with_extension("exe")
            }
        }
        PackOutputMode::CloneboxOnly | PackOutputMode::Both => {
            if requested_is_exe {
                requested_out.with_extension("clonebox")
            } else {
                requested_out.clone()
            }
        }
        PackOutputMode::InstallerFolder => installer_cbx_path.clone(),
    };

    let required_disk_bytes = estimate_required_pack_output_bytes(
        output_mode,
        config.compression_level,
        estimated_collect_bytes,
        stub_bytes_hint,
    )
    .saturating_add(reserved_bytes_other_jobs);
    let backend_label = compute::effective_backend_label(config.compute_backend);
    if let Err(err) =
        check_target_drive_free_space(&primary_out, required_disk_bytes, free_space_override)
    {
        if let Some(handle) = app {
            emit_job_progress(
                handle,
                JobProgressEvent {
                    job_id: job_id.to_string(),
                    job_type: "pack".to_string(),
                    stage: "Insufficient disk space".to_string(),
                    current_block: None,
                    current_item: Some(primary_out.to_string_lossy().to_string()),
                    percent: 0.0,
                    processed_bytes: 0,
                    compressed_bytes: None,
                    total_bytes: estimated_collect_bytes,
                    speed_mbps: 0.0,
                    compression_ratio: None,
                    eta_seconds: None,
                    done: true,
                    cancelled: false,
                    error: Some(err.clone()),
                    paused: false,
                    priority: job_ctrl.map(|c| c.priority()),
                    allocated_workers: job_ctrl.map(|c| c.allocated_workers()),
                    compute_backend: Some(backend_label.clone()),
                    compression_policy: Some(config.compression_policy.as_str().to_string()),
                    compression_level: Some(config.compression_level.clamp(1, 19)),
                    package_name: Some(config.package_name.clone()),
                },
            );
        }
        return Err(err);
    }

    let globs = compile_globs(&config.exclusion_globs);
    let ctx = TokenContext::from_current_env(&effective_footprints, &HashMap::new(), &HashMap::new());
    let progress = StreamingProgressCtx::new(app, job_id, start, estimated_collect_bytes)
        .with_pack_metadata(
            job_ctrl,
            config.package_name.clone(),
            config.compression_policy,
            backend_label.clone(),
        );

    if config.backup_env_before_pack {
        let _ = crate::safety::backup_env_vars(&format!("Before pack: {}", config.package_name));
    }
    if config.create_system_restore_point {
        let _ = crate::safety::create_system_restore_point(&format!(
            "CloneBox before pack: {}",
            config.package_name
        ));
    }

    if let Some(handle) = app {
        let stage_msg = if oversize_sfx_rerouted {
            "Package exceeds Windows 4 GB .exe limit — routing to Icon-Branded Installer Folder"
        } else {
            "Streaming files directly to archive"
        };
        emit_job_progress(
            handle,
            JobProgressEvent {
                job_id: job_id.to_string(),
                job_type: "pack".to_string(),
                stage: stage_msg.to_string(),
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
                paused: job_ctrl.map(|c| c.is_paused()).unwrap_or(false),
                priority: job_ctrl.map(|c| c.priority()),
                allocated_workers: job_ctrl.map(|c| c.allocated_workers()),
                compute_backend: Some(backend_label.clone()),
                compression_policy: Some(config.compression_policy.as_str().to_string()),
                compression_level: Some(
                    job_ctrl
                        .map(|c| c.compression_level())
                        .unwrap_or(config.compression_level)
                        .clamp(1, 19),
                ),
                package_name: Some(config.package_name.clone()),
            },
        );
    }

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
    let key_ref = derived_key.as_deref();
    let nonce_ref = salt_nonce.as_ref().map(|(_, n)| n);

    if let Some(parent) = primary_out.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create output directory: {}", e))?;
        }
    }

    // If footprints lack an icon (e.g., Dev Stack packages), apply the frontend-supplied
    // rasterized brand icon so the Setup .exe, taskbar, and manifest all display it.
    let fallback_sfx_icon = config
        .sfx_icon_base64
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && sfx::decode_icon_data_uri_to_rgba(s).is_some())
        .map(|s| s.to_string());
    if let Some(ref fallback_uri) = fallback_sfx_icon {
        if sfx::select_sfx_icon_from_footprints(&effective_footprints).is_none() {
            if let Some(first_fp) = effective_footprints.first_mut() {
                first_fp.icon_base64 = Some(fallback_uri.clone());
            }
        }
    }

    let sfx_icon_uri =
        sfx::select_sfx_icon_from_footprints(&effective_footprints).or(fallback_sfx_icon);
    let tmp_path = match output_mode {
        PackOutputMode::ExeOnly => {
            primary_out.with_extension(format!("exe.tmp.{}", uuid::Uuid::new_v4()))
        }
        PackOutputMode::CloneboxOnly | PackOutputMode::Both | PackOutputMode::InstallerFolder => {
            primary_out.with_extension(format!("clonebox.tmp.{}", uuid::Uuid::new_v4()))
        }
    };

    // Keep TempPatchedStub alive until ExeOnly tmp file finishes writing; staged on target drive
    let prepared_stub_opt = if output_mode == PackOutputMode::ExeOnly {
        let stub = match stub_override {
            Some(s) => s.to_path_buf(),
            None => sfx::find_sfx_stub_exe()?,
        };
        Some(sfx::TempPatchedStub::prepare_in_dir(
            &stub,
            sfx_icon_uri.as_deref(),
            primary_out.parent(),
        )?)
    } else {
        None
    };

    let mut tmp_guard = TempFileGuard::new(tmp_path.clone());
    let skipped_locked: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let captured_vsconfig: Mutex<Option<String>> = Mutex::new(None);
    let mut post_rerouted_from_exe = false;

    let stream_res = (|| -> Result<(u64, u64, usize), String> {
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
        let mut buf_writer = BufWriter::with_capacity(4 * 1024 * 1024, file);

        let base_offset = if let Some(ref prepared_stub) = prepared_stub_opt {
            sfx::copy_stub_to_writer(prepared_stub.path(), &mut buf_writer, cancel_flag)?
        } else {
            0
        };

        let archive_writer =
            StreamingArchiveWriter::begin(buf_writer, base_offset, encrypted, salt_nonce)?;

        let (mut writer, _index, total_uncomp, total_comp, block_count) =
            run_parallel_pack_scope_with_control(
                archive_writer,
                config.compression_level,
                config.turbo_mode,
                config.compression_policy,
                config.compute_backend,
                config.max_workers,
                encrypted,
                0,
                key_ref,
                nonce_ref,
                cancel_flag,
                job_ctrl,
                &progress,
                |sink| -> Result<(), String> {
                let mut app_summaries: Vec<PackageAppSummary> = Vec::new();
                let mut all_heavy_dirs: Vec<HeavyDirInfo> = Vec::new();
                let mut seen_heavy_ids: HashSet<String> = HashSet::new();
                let mut all_env_vars: Vec<EnvVarEntry> = Vec::new();
                let mut seen_env_keys: HashSet<(String, String)> = HashSet::new();
                let mut dep_graph: HashMap<String, Vec<String>> = HashMap::new();
                let mut app_ids: Vec<String> = Vec::new();

                let standard_ctx = TokenContext::from_current_env(&[], &HashMap::new(), &HashMap::new());

                for fp in &effective_footprints {
                    if cancel_flag.map(|f| f.load(Ordering::SeqCst)).unwrap_or(false) {
                        return Err("Pack operation cancelled by user".to_string());
                    }
                    app_ids.push(fp.app_id.clone());
                    dep_graph.insert(fp.app_id.clone(), fp.linked_app_ids.clone());
                    let (
                        app_include_runtime,
                        app_include_cache,
                        app_include_registry,
                        app_include_shortcuts,
                        selected_subkeys,
                    ) = resolve_pack_app_layers(config, &fp.app_id);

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
                        part_raw_limit,
                        sink,
                        &mut app_summaries,
                        &mut all_heavy_dirs,
                        &mut seen_heavy_ids,
                        &mut all_env_vars,
                        &mut seen_env_keys,
                    )?;
                }

                // Enrich any Microsoft Store apps with winget/product hints (single discovery call)
                if app_summaries.iter().any(|s| s.is_store_app) {
                    let store_entries = crate::discovery::store_apps::discover_store_apps();
                    for summary in &mut app_summaries {
                        if !summary.is_store_app {
                            continue;
                        }
                        let pfn = summary
                            .package_family_name
                            .as_deref()
                            .or_else(|| summary.id.strip_prefix("msstore::"));
                        if let Some(matched) = store_entries.iter().find(|e| {
                            pfn.is_some_and(|p| e.package_family_name.eq_ignore_ascii_case(p))
                                || e.display_name.eq_ignore_ascii_case(&summary.name)
                                || e.name.eq_ignore_ascii_case(&summary.name)
                        }) {
                            summary.package_family_name = Some(matched.package_family_name.clone());
                            summary.winget_hint = matched.winget_hint.clone();
                            summary.store_product_id = matched.store_product_id.clone();
                        }
                    }
                }

                pack_extra_items_into_sink(
                    &config.extra_paths,
                    &config.extra_registry_keys,
                    &config.extra_env_vars,
                    None,
                    &globs,
                    &ctx,
                    cancel_flag,
                    &skipped_locked,
                    &progress,
                    part_raw_limit,
                    sink,
                    &mut all_env_vars,
                    &mut seen_env_keys,
                )?;

                // Attach Visual Studio `.vsconfig` if `visual_studio` stack is included
                let has_visual_studio = effective_footprints.iter().any(|fp| {
                    fp.app_id == "visual_studio" || fp.app_id.starts_with("visual_studio")
                });
                let vsconfig_json = if has_visual_studio {
                    crate::discovery::recipes::build_vsconfig_json_for_visual_studio()
                } else {
                    None
                };
                if let Some(ref vsc) = vsconfig_json {
                    *captured_vsconfig.lock().unwrap_or_else(|p| p.into_inner()) =
                        Some(vsc.clone());
                    sink.write_block(
                        "visual_studio.vsconfig".to_string(),
                        "visual_studio".to_string(),
                        "vsconfig".to_string(),
                        Some(".vsconfig".to_string()),
                        vsc.as_bytes().to_vec(),
                        true,
                    )?;
                }

                // Attach optional user-supplied browser password CSV exports inside the archive
                for (family_key, csv_path_str) in &config.browser_password_csv_paths {
                    let trimmed_path = csv_path_str.trim();
                    if trimmed_path.is_empty() {
                        continue;
                    }
                    let csv_path = Path::new(trimmed_path);
                    if !csv_path.is_file() {
                        continue;
                    }
                    if let Ok(csv_bytes) = read_file_shared_live(csv_path) {
                        let safe_key = family_key
                            .trim()
                            .to_ascii_lowercase()
                            .replace(|c: char| !c.is_ascii_alphanumeric() && c != '_', "_");
                        if !safe_key.is_empty() {
                            sink.write_block(
                                format!("browser_passwords.{}", safe_key),
                                safe_key.clone(),
                                "browser_passwords".to_string(),
                                Some(format!("{}.csv", safe_key)),
                                csv_bytes,
                                true,
                            )?;
                        }
                    }
                }

                // Dependency order & manifest block (written last, always tiny)
        let dependency_order = resolve_dependency_order(&app_ids, &dep_graph);
        let runtime_snapshot = if config.include_runtime_snapshot {
            Some(collect_runtime_snapshot())
        } else {
            None
        };

        let mut contract_recipe_ids: Vec<String> = Vec::new();
        for s in &app_summaries {
            if let Some(ref rid) = s.recipe_id {
                if !rid.trim().is_empty() {
                    contract_recipe_ids.push(rid.trim().to_string());
                }
            }
            if !s.id.trim().is_empty() {
                contract_recipe_ids.push(s.id.trim().to_string());
            }
        }
        let os_contracts = crate::archive::contracts::build_default_contracts_for_recipes(
            &contract_recipe_ids,
            &HashMap::new(),
        );
        let matched_browser_families: HashSet<crate::discovery::browsers::BrowserFamily> =
            effective_footprints
                .iter()
                .filter_map(|fp| {
                    crate::discovery::browsers::detect_browser_family(
                        &fp.app_name,
                        fp.install_location.as_deref(),
                        None,
                    )
                })
                .collect();
        let browser_profiles: Vec<crate::discovery::browsers::BrowserProfileInfo> =
            if matched_browser_families.is_empty() {
                Vec::new()
            } else {
                crate::discovery::browsers::discover_all_browsers()
                    .into_iter()
                    .filter(|res| matched_browser_families.contains(&res.browser))
                    .flat_map(|res| res.profiles)
                    .collect()
            };
        let source_machine_fingerprint =
            crate::discovery::browsers::current_windows_machine_fingerprint();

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
            vsconfig_json,
            os_contracts,
            browser_profiles,
            source_machine_fingerprint,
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
        writer
            .flush()
            .map_err(|e| format!("Failed to flush output archive: {}", e))?;

        if prepared_stub_opt.is_some() {
            let current_len = writer
                .seek(SeekFrom::End(0))
                .map_err(|e| format!("Failed to measure SFX output length: {}", e))?;
            if current_len.saturating_add(sfx::SFX_TRAILER_SIZE as u64) > sfx_limit_bytes {
                // Post-compression actual size exceeded PE safe ceiling: strip stub cleanly into InstallerFolder .clonebox!
                drop(writer);
                fs::create_dir_all(&installer_folder_dir).map_err(|e| {
                    format!(
                        "Failed to create installer folder '{}': {}",
                        installer_folder_dir.display(),
                        e
                    )
                })?;
                let cbx_tmp = installer_cbx_path
                    .with_extension(format!("clonebox.tmp.{}", uuid::Uuid::new_v4()));
                let mut cbx_tmp_guard = TempFileGuard::new(cbx_tmp.clone());
                {
                    let mut src_file = File::open(&tmp_path).map_err(|e| {
                        format!("Failed to reopen temp SFX for folder extraction: {}", e)
                    })?;
                    src_file
                        .seek(SeekFrom::Start(base_offset))
                        .map_err(|e| format!("Failed to seek payload start: {}", e))?;
                    let dst_file = File::create(&cbx_tmp)
                        .map_err(|e| format!("Failed to create .clonebox output: {}", e))?;
                    let mut dst_writer = BufWriter::with_capacity(4 * 1024 * 1024, dst_file);
                    let mut buf = vec![0u8; 1024 * 1024];
                    loop {
                        let n = src_file
                            .read(&mut buf)
                            .map_err(|e| format!("Failed copying payload to folder: {}", e))?;
                        if n == 0 {
                            break;
                        }
                        dst_writer
                            .write_all(&buf[..n])
                            .map_err(|e| format!("Failed writing folder .clonebox: {}", e))?;
                    }
                    dst_writer
                        .flush()
                        .map_err(|e| format!("Failed flushing folder .clonebox: {}", e))?;
                }
                if installer_cbx_path.exists() {
                    let _ = fs::remove_file(&installer_cbx_path);
                }
                fs::rename(&cbx_tmp, &installer_cbx_path).map_err(|e| {
                    format!(
                        "Failed to finalize folder archive '{}': {}",
                        installer_cbx_path.display(),
                        e
                    )
                })?;
                cbx_tmp_guard.disarm();
                post_rerouted_from_exe = true;
            } else {
                sfx::write_sfx_trailer(&mut writer, base_offset)?;
                writer
                    .flush()
                    .map_err(|e| format!("Failed to flush SFX trailer: {}", e))?;
            }
        }
        Ok((total_uncomp, total_comp, block_count))
    })();

    drop(prepared_stub_opt);

    let (total_uncompressed_bytes, total_compressed_bytes, total_blocks) = match stream_res {
        Ok(vals) => vals,
        Err(err) => {
            drop(tmp_guard);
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
                            "Pack failed".to_string()
                        },
                        current_block: None,
                        current_item: None,
                        percent: 0.0,
                        processed_bytes: 0,
                        compressed_bytes: None,
                        total_bytes: estimated_collect_bytes,
                        speed_mbps: 0.0,
                        compression_ratio: None,
                        eta_seconds: None,
                        done: true,
                        cancelled,
                        error: Some(err.clone()),
                        paused: false,
                        priority: job_ctrl.map(|c| c.priority()),
                        allocated_workers: job_ctrl.map(|c| c.allocated_workers()),
                        compute_backend: Some(backend_label.clone()),
                        compression_policy: Some(
                            job_ctrl
                                .map(|c| c.compression_policy().as_str().to_string())
                                .unwrap_or_else(|| config.compression_policy.as_str().to_string()),
                        ),
                        compression_level: Some(
                            job_ctrl
                                .map(|c| c.compression_level())
                                .unwrap_or(config.compression_level)
                                .clamp(1, 19),
                        ),
                        package_name: Some(config.package_name.clone()),
                    },
                );
            }
            return Err(err);
        }
    };

    if post_rerouted_from_exe {
        oversize_sfx_rerouted = true;
        output_mode = PackOutputMode::InstallerFolder;
        primary_out = installer_cbx_path.clone();
        drop(tmp_guard); // removes temp .exe.tmp file cleanly
    } else {
        if primary_out.exists() {
            let _ = fs::remove_file(&primary_out);
        }
        fs::rename(&tmp_path, &primary_out).map_err(|e| {
            format!(
                "Failed to finalize package '{}': {}",
                primary_out.display(),
                e
            )
        })?;
        tmp_guard.disarm();
    }

    let vsconfig_opt = captured_vsconfig
        .into_inner()
        .unwrap_or_else(|p| p.into_inner());

    let (primary_package_path, sfx_path, installer_dir_path, output_file_bytes, sfx_file_bytes) =
        match output_mode {
            PackOutputMode::ExeOnly => {
                sfx::notify_explorer_path_updated(&primary_out);
                let exe_len = fs::metadata(&primary_out)
                    .map(|m| m.len())
                    .unwrap_or(total_compressed_bytes);
                let exe_str = primary_out.to_string_lossy().to_string();
                (exe_str.clone(), Some(exe_str), None, exe_len, Some(exe_len))
            }
            PackOutputMode::CloneboxOnly => {
                let cbx_len = fs::metadata(&primary_out)
                    .map(|m| m.len())
                    .unwrap_or(total_compressed_bytes);
                (
                    primary_out.to_string_lossy().to_string(),
                    None,
                    None,
                    cbx_len,
                    None,
                )
            }
            PackOutputMode::InstallerFolder => {
                let cbx_len = fs::metadata(&primary_out)
                    .map(|m| m.len())
                    .unwrap_or(total_compressed_bytes);
                let cbx_str = primary_out.to_string_lossy().to_string();
                let stub = match stub_override {
                    Some(s) => s.to_path_buf(),
                    None => sfx::find_sfx_stub_exe()?,
                };
                if let Some(handle) = app {
                    let elapsed = start.elapsed().as_secs_f64().max(0.001);
                    let speed_mbps =
                        (total_uncompressed_bytes as f64 / (1024.0 * 1024.0)) / elapsed;
                    emit_job_progress(
                        handle,
                        JobProgressEvent {
                            job_id: job_id.to_string(),
                            job_type: "pack".to_string(),
                            stage: "Creating icon-branded Installer Folder".to_string(),
                            current_block: None,
                            current_item: Some(
                                installer_folder_dir.to_string_lossy().to_string(),
                            ),
                            percent: 97.0,
                            processed_bytes: total_uncompressed_bytes,
                            compressed_bytes: Some(total_compressed_bytes),
                            total_bytes: total_uncompressed_bytes,
                            speed_mbps,
                            compression_ratio: None,
                            eta_seconds: Some(1),
                            done: false,
                            cancelled: false,
                            error: None, paused: false, priority: None, allocated_workers: None, compute_backend: None, compression_policy: None, compression_level: None, package_name: None,
                        },
                    );
                }
                let setup_len = finalize_installer_folder_artifacts(
                    &installer_folder_dir,
                    &installer_setup_exe,
                    &stub,
                    &config.package_name,
                    sfx_icon_uri.as_deref(),
                    vsconfig_opt.as_deref(),
                    cancel_flag,
                )?;
                (
                    cbx_str,
                    Some(installer_setup_exe.to_string_lossy().to_string()),
                    Some(installer_folder_dir.to_string_lossy().to_string()),
                    cbx_len,
                    Some(setup_len),
                )
            }
            PackOutputMode::Both => {
                let cbx_len = fs::metadata(&primary_out)
                    .map(|m| m.len())
                    .unwrap_or(total_compressed_bytes);
                let stub = match stub_override {
                    Some(s) => s.to_path_buf(),
                    None => sfx::find_sfx_stub_exe()?,
                };
                let stub_len = fs::metadata(&stub).map(|m| m.len()).unwrap_or(8 * 1024 * 1024);
                let projected_sfx = cbx_len
                    .saturating_add(stub_len)
                    .saturating_add(sfx::SFX_TRAILER_SIZE as u64);

                if projected_sfx > sfx_limit_bytes {
                    oversize_sfx_rerouted = true;
                    fs::create_dir_all(&installer_folder_dir).map_err(|e| {
                        format!(
                            "Failed to create installer folder '{}': {}",
                            installer_folder_dir.display(),
                            e
                        )
                    })?;
                    if primary_out != installer_cbx_path {
                        if installer_cbx_path.exists() {
                            let _ = fs::remove_file(&installer_cbx_path);
                        }
                        if fs::rename(&primary_out, &installer_cbx_path).is_err() {
                            fs::copy(&primary_out, &installer_cbx_path).map_err(|e| {
                                format!("Failed moving .clonebox into installer folder: {}", e)
                            })?;
                            let _ = fs::remove_file(&primary_out);
                        }
                    }
                    let setup_len = finalize_installer_folder_artifacts(
                        &installer_folder_dir,
                        &installer_setup_exe,
                        &stub,
                        &config.package_name,
                        sfx_icon_uri.as_deref(),
                        vsconfig_opt.as_deref(),
                        cancel_flag,
                    )?;
                    (
                        installer_cbx_path.to_string_lossy().to_string(),
                        Some(installer_setup_exe.to_string_lossy().to_string()),
                        Some(installer_folder_dir.to_string_lossy().to_string()),
                        cbx_len,
                        Some(setup_len),
                    )
                } else {
                    let cbx_str = primary_out.to_string_lossy().to_string();
                    if let Some(handle) = app {
                        let elapsed = start.elapsed().as_secs_f64().max(0.001);
                        let speed_mbps =
                            (total_uncompressed_bytes as f64 / (1024.0 * 1024.0)) / elapsed;
                        emit_job_progress(
                            handle,
                            JobProgressEvent {
                                job_id: job_id.to_string(),
                                job_type: "pack".to_string(),
                                stage: "Building standalone .exe installer".to_string(),
                                current_block: None,
                                current_item: Some(
                                    primary_out.with_extension("exe").to_string_lossy().to_string(),
                                ),
                                percent: 97.0,
                                processed_bytes: total_uncompressed_bytes,
                                compressed_bytes: Some(total_compressed_bytes),
                                total_bytes: total_uncompressed_bytes,
                                speed_mbps,
                                compression_ratio: None,
                                eta_seconds: Some(1),
                                done: false,
                                cancelled: false,
                                error: None, paused: false, priority: None, allocated_workers: None, compute_backend: None, compression_policy: None, compression_level: None, package_name: None,
                            },
                        );
                    }
                    let exe_out = primary_out.with_extension("exe");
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
                    (cbx_str, Some(created), None, cbx_len, exe_len)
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
                error: None, paused: false, priority: None, allocated_workers: None, compute_backend: None, compression_policy: None, compression_level: None, package_name: None,
            },
        );
    }

    let skipped_locked_files = skipped_locked
        .into_inner()
        .unwrap_or_else(|p| p.into_inner());

    let cleanup_report = if config.post_pack_cleanup_mode != PostPackCleanupMode::None {
        Some(execute_verified_post_pack_cleanup(
            config,
            &effective_footprints,
            &primary_package_path,
            installer_dir_path.as_deref(),
            &skipped_locked_files,
            app,
            job_id,
        ))
    } else {
        None
    };

    let _ = &installer_stem;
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
        installer_dir_path,
        oversize_sfx_rerouted,
        cleanup_report,
    })
}

fn norm_cleanup_cmp(p: &Path) -> String {
    p.to_string_lossy()
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_ascii_lowercase()
}

fn is_safe_cleanup_path(path: &Path, protected_outputs: &[PathBuf]) -> bool {
    let raw = norm_cleanup_cmp(path);
    if raw.len() <= 3 {
        // Refuses drive roots like "c:" / "d:\"
        return false;
    }
    // Never delete anything that equals or contains a newly produced archive/SFX/folder
    for out in protected_outputs {
        let out_norm = norm_cleanup_cmp(out);
        if out_norm.is_empty() {
            continue;
        }
        if raw == out_norm || out_norm.starts_with(&format!("{}\\", raw)) {
            return false;
        }
    }
    let blocked_exact: Vec<String> = [
        std::env::var("SystemRoot").ok(),
        std::env::var("WINDIR").ok(),
        std::env::var("ProgramFiles").ok(),
        std::env::var("ProgramFiles(x86)").ok(),
        std::env::var("ProgramData").ok(),
        std::env::var("USERPROFILE").ok(),
        std::env::var("APPDATA").ok(),
        std::env::var("LOCALAPPDATA").ok(),
        std::env::var("TEMP").ok(),
        std::env::var("TMP").ok(),
    ]
    .into_iter()
    .flatten()
    .map(|v| v.replace('/', "\\").trim_end_matches('\\').to_ascii_lowercase())
    .collect();
    if blocked_exact.iter().any(|b| !b.is_empty() && raw == *b) {
        return false;
    }
    // Refuse top-level system directories (e.g., C:\Windows, C:\Users, C:\Program Files)
    if let Some(rest) = raw.get(3..) {
        let parts: Vec<&str> = rest.split('\\').filter(|s| !s.is_empty()).collect();
        if parts.is_empty() {
            return false;
        }
        let first = parts[0];
        if parts.len() == 1
            && matches!(
                first,
                "windows"
                    | "users"
                    | "program files"
                    | "program files (x86)"
                    | "programdata"
                    | "system volume information"
                    | "$recycle.bin"
            )
        {
            return false;
        }
        if first == "windows" {
            return false;
        }
    }
    true
}

fn compute_cleanup_path_bytes(path: &Path) -> u64 {
    let Ok(md) = fs::symlink_metadata(path) else {
        return 0;
    };
    if md.file_type().is_file() {
        return md.len();
    }
    if md.file_type().is_symlink() {
        return 0;
    }
    let mut total = 0u64;
    for entry in walkdir::WalkDir::new(path)
        .follow_links(false)
        .into_iter()
        .flatten()
    {
        if entry.file_type().is_file() {
            if let Ok(m) = entry.metadata() {
                total = total.saturating_add(m.len());
            }
        }
    }
    total
}

fn is_safe_cleanup_registry_key(raw_key: &str) -> bool {
    let k = raw_key
        .trim()
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_ascii_uppercase();
    let (hive, rest) = if let Some(r) = k.strip_prefix("HKEY_CURRENT_USER\\").or_else(|| k.strip_prefix("HKCU\\")) {
        ("HKCU", r)
    } else if let Some(r) = k.strip_prefix("HKEY_LOCAL_MACHINE\\").or_else(|| k.strip_prefix("HKLM\\")) {
        ("HKLM", r)
    } else {
        return false;
    };
    let parts: Vec<&str> = rest.split('\\').filter(|s| !s.is_empty()).collect();
    if parts.len() < 3 {
        return false;
    }
    // Never remove broad OS/Microsoft/Uninstall container keys
    let joined = parts.join("\\");
    if hive == "HKLM"
        && (joined.starts_with("SYSTEM\\")
            || joined.starts_with("HARDWARE\\")
            || joined.starts_with("SECURITY\\")
            || joined.starts_with("SAM\\")
            || joined == "SOFTWARE\\MICROSOFT\\WINDOWS\\CURRENTVERSION\\UNINSTALL"
            || joined == "SOFTWARE\\WOW6432NODE\\MICROSOFT\\WINDOWS\\CURRENTVERSION\\UNINSTALL")
    {
        return false;
    }
    if joined.starts_with("SOFTWARE\\MICROSOFT\\WINDOWS\\CURRENTVERSION\\RUN") {
        return false;
    }
    true
}

#[cfg(target_os = "windows")]
fn delete_registry_key_tree_safe(raw_key: &str) -> Result<bool, String> {
    use winreg::enums::*;
    use winreg::RegKey;
    let trimmed = raw_key.trim().replace('/', "\\");
    let (root, sub) = if let Some(r) = trimmed
        .strip_prefix("HKEY_CURRENT_USER\\")
        .or_else(|| trimmed.strip_prefix("HKCU\\"))
    {
        (RegKey::predef(HKEY_CURRENT_USER), r)
    } else if let Some(r) = trimmed
        .strip_prefix("HKEY_LOCAL_MACHINE\\")
        .or_else(|| trimmed.strip_prefix("HKLM\\"))
    {
        (RegKey::predef(HKEY_LOCAL_MACHINE), r)
    } else {
        return Err("Unsupported registry hive".to_string());
    };
    match root.delete_subkey_all(sub) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.to_string()),
    }
}

#[cfg(not(target_os = "windows"))]
fn delete_registry_key_tree_safe(_raw_key: &str) -> Result<bool, String> {
    Ok(false)
}

fn execute_verified_post_pack_cleanup(
    config: &PackConfig,
    footprints: &[AppFootprint],
    primary_package_path: &str,
    installer_dir_path: Option<&str>,
    skipped_locked_files: &[String],
    app: Option<&tauri::AppHandle>,
    job_id: &str,
) -> PostPackCleanupReport {
    let mode = config.post_pack_cleanup_mode;
    let mut report = PostPackCleanupReport {
        mode,
        ..Default::default()
    };

    // Gate 1: Never delete source if any file was locked/skipped during packing
    if !skipped_locked_files.is_empty() {
        report.error = Some(format!(
            "Source cleanup aborted: {} file(s) were locked/skipped during packing.",
            skipped_locked_files.len()
        ));
        return report;
    }

    // Gate 2: Full BLAKE3 integrity verification of the produced archive/SFX
    if let Some(handle) = app {
        emit_job_progress(
            handle,
            JobProgressEvent {
                job_id: job_id.to_string(),
                job_type: "pack".to_string(),
                stage: "Verifying archive integrity (BLAKE3) before source cleanup".to_string(),
                current_block: None,
                current_item: Some(primary_package_path.to_string()),
                percent: 98.0,
                processed_bytes: 0,
                compressed_bytes: None,
                total_bytes: 0,
                speed_mbps: 0.0,
                compression_ratio: None,
                eta_seconds: None,
                done: false,
                cancelled: false,
                error: None,
                paused: false,
                priority: None,
                allocated_workers: None,
                compute_backend: None,
                compression_policy: None,
                compression_level: None,
                package_name: Some(config.package_name.clone()),
            },
        );
    }

    match super::verifier::verify_package_integrity_sync(
        primary_package_path,
        config.password.as_deref(),
        None,
        None,
    ) {
        Ok(res) if res.valid => {
            report.verified_before_delete = true;
        }
        Ok(res) => {
            report.error = Some(format!(
                "Source cleanup aborted: archive integrity verification failed ({} corrupted block(s)).",
                res.failed_blocks.len()
            ));
            return report;
        }
        Err(e) => {
            report.error = Some(format!(
                "Source cleanup aborted: archive verification error ({}).",
                e
            ));
            return report;
        }
    }

    // Gate 3: Scoped & protected deletion
    if let Some(handle) = app {
        emit_job_progress(
            handle,
            JobProgressEvent {
                job_id: job_id.to_string(),
                job_type: "pack".to_string(),
                stage: "Cleaning up original source files".to_string(),
                current_block: None,
                current_item: None,
                percent: 99.0,
                processed_bytes: 0,
                compressed_bytes: None,
                total_bytes: 0,
                speed_mbps: 0.0,
                compression_ratio: None,
                eta_seconds: None,
                done: false,
                cancelled: false,
                error: None,
                paused: false,
                priority: None,
                allocated_workers: None,
                compute_backend: None,
                compression_policy: None,
                compression_level: None,
                package_name: Some(config.package_name.clone()),
            },
        );
    }

    let mut protected_outputs: Vec<PathBuf> = vec![PathBuf::from(primary_package_path)];
    if let Some(dir) = installer_dir_path {
        protected_outputs.push(PathBuf::from(dir));
    }
    protected_outputs.push(PathBuf::from(&config.output_path));

    let mut candidates: Vec<PathBuf> = Vec::new();
    let mut reg_candidates: Vec<String> = Vec::new();

    for fp in footprints {
        let (app_inc_rt, app_inc_cache, app_inc_reg, _, selected_subs) =
            resolve_pack_app_layers(config, &fp.app_id);

        match mode {
            PostPackCleanupMode::None => {}
            PostPackCleanupMode::RuntimeOnly => {
                if app_inc_rt {
                    if let Some(ref loc) = fp.install_location {
                        if !loc.trim().is_empty() {
                            candidates.push(PathBuf::from(loc));
                        }
                    }
                }
            }
            PostPackCleanupMode::PackedOnly => {
                if app_inc_rt {
                    if let Some(ref loc) = fp.install_location {
                        if !loc.trim().is_empty() {
                            candidates.push(PathBuf::from(loc));
                        }
                    }
                }
                for mem in &fp.memory_items {
                    let included = match selected_subs {
                        Some(list) => list.iter().any(|s| s == &mem.subkey),
                        None => mem.selected_by_default,
                    };
                    if included && !mem.path.trim().is_empty() {
                        candidates.push(PathBuf::from(&mem.path));
                    }
                }
                if app_inc_cache {
                    for c in &fp.cache_paths {
                        if !c.path.trim().is_empty() {
                            candidates.push(PathBuf::from(&c.path));
                        }
                    }
                }
            }
            PostPackCleanupMode::FullPurge => {
                if let Some(ref loc) = fp.install_location {
                    if !loc.trim().is_empty() {
                        candidates.push(PathBuf::from(loc));
                    }
                }
                for mem in &fp.memory_items {
                    if !mem.path.trim().is_empty() {
                        candidates.push(PathBuf::from(&mem.path));
                    }
                }
                for c in &fp.cache_paths {
                    if !c.path.trim().is_empty() {
                        candidates.push(PathBuf::from(&c.path));
                    }
                }
                if app_inc_reg {
                    for rk in &fp.registry_keys {
                        reg_candidates.push(format!("{}\\{}", rk.hive, rk.key_path));
                    }
                }
            }
        }
    }

    if matches!(
        mode,
        PostPackCleanupMode::PackedOnly | PostPackCleanupMode::FullPurge
    ) {
        for extra in &config.extra_paths {
            if !extra.trim().is_empty() {
                candidates.push(PathBuf::from(extra));
            }
        }
    }
    if mode == PostPackCleanupMode::FullPurge {
        for rk in &config.extra_registry_keys {
            reg_candidates.push(rk.clone());
        }
    }

    // Deduplicate paths (normalized case-insensitive)
    let mut seen_paths = HashSet::new();
    let mut unique_paths = Vec::new();
    for p in candidates {
        let key = norm_cleanup_cmp(&p);
        if !key.is_empty() && seen_paths.insert(key) {
            unique_paths.push(p);
        }
    }

    for p in unique_paths {
        if !p.exists() {
            continue;
        }
        if !is_safe_cleanup_path(&p, &protected_outputs) {
            report
                .skipped_or_protected
                .push(format!("{} (protected)", p.display()));
            continue;
        }
        let est_bytes = compute_cleanup_path_bytes(&p);
        let del_res = if p.is_dir() {
            fs::remove_dir_all(&p)
        } else {
            fs::remove_file(&p)
        };
        match del_res {
            Ok(()) => {
                report.freed_bytes = report.freed_bytes.saturating_add(est_bytes);
                report.deleted_paths.push(p.to_string_lossy().to_string());
            }
            Err(e) => {
                report
                    .skipped_or_protected
                    .push(format!("{} ({})", p.display(), e));
            }
        }
    }

    if mode == PostPackCleanupMode::FullPurge {
        let mut seen_rk = HashSet::new();
        for rk in reg_candidates {
            let norm = rk.trim().to_ascii_uppercase();
            if norm.is_empty() || !seen_rk.insert(norm) {
                continue;
            }
            if !is_safe_cleanup_registry_key(&rk) {
                report
                    .skipped_or_protected
                    .push(format!("{} (protected registry key)", rk));
                continue;
            }
            match delete_registry_key_tree_safe(&rk) {
                Ok(true) => report.deleted_registry_keys.push(rk),
                Ok(false) => {}
                Err(e) => report
                    .skipped_or_protected
                    .push(format!("{} ({})", rk, e)),
            }
        }
    }

    report.executed = true;
    report
}

pub fn convert_package_to_installer_folder_with_job(
    package_path: &str,
    output_dir: Option<&str>,
    app: Option<&tauri::AppHandle>,
    cancel_flag: Option<&Arc<AtomicBool>>,
    job_id: &str,
) -> Result<PackResult, String> {
    let stub = sfx::find_sfx_stub_exe()?;
    convert_package_to_installer_folder_with_stub(
        &stub,
        package_path,
        output_dir,
        app,
        cancel_flag,
        job_id,
    )
}

pub(crate) fn convert_package_to_installer_folder_with_stub(
    stub_path: &Path,
    package_path: &str,
    output_dir: Option<&str>,
    app: Option<&tauri::AppHandle>,
    cancel_flag: Option<&Arc<AtomicBool>>,
    job_id: &str,
) -> Result<PackResult, String> {
    let start = Instant::now();
    let src_path = Path::new(package_path.trim());
    if !src_path.is_file() {
        return Err(format!("Source package does not exist: {}", package_path));
    }
    if !stub_path.is_file() {
        return Err(format!("SFX stub binary does not exist: {}", stub_path.display()));
    }

    let (mut meta_reader, src_file_size, src_is_sfx) = sfx::open_package_reader(src_path)?;
    let (header, index) = format::read_archive_metadata(&mut meta_reader)?;
    let payload_len = meta_reader
        .seek(SeekFrom::End(0))
        .map_err(|e| format!("Failed to measure payload length: {}", e))?;
    let encrypted = header.is_encrypted();
    let total_uncompressed_bytes: u64 = index.blocks.iter().map(|b| b.uncompressed_size).sum();
    let total_compressed_bytes: u64 = index.blocks.iter().map(|b| b.compressed_size).sum();
    let block_count = index.blocks.len();

    let (manifest_pkg_name, vsconfig_json) = if !encrypted {
        if let Some((m_idx, m_blk)) = index
            .blocks
            .iter()
            .enumerate()
            .find(|(_, b)| b.key == "manifest.json" || b.layer == "manifest")
        {
            if let Ok(bytes) = format::read_block_verified(&mut meta_reader, &header, m_idx, m_blk, None) {
                if let Ok(m) = serde_json::from_slice::<PackageManifest>(&bytes) {
                    (Some(m.package_name), m.vsconfig_json)
                } else {
                    (None, None)
                }
            } else {
                (None, None)
            }
        } else {
            (None, None)
        }
    } else {
        (None, None)
    };

    let icon_uri = if !encrypted {
        sfx::extract_primary_icon_from_archive(&mut meta_reader, &header, &index)
    } else {
        None
    };
    drop(meta_reader);

    let fallback_stem = extract_stem_preserving_dots(src_path, "CloneBoxPackage");
    let pkg_name = manifest_pkg_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&fallback_stem)
        .to_string();
    let stem = sfx::sanitize_package_file_stem(&pkg_name);

    let base_dir = output_dir
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            src_path
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or_else(|| Path::new("."))
                .to_path_buf()
        });
    let folder_dir = if base_dir
        .file_name()
        .and_then(|n| n.to_str())
        .map(|n| n.eq_ignore_ascii_case(&stem))
        .unwrap_or(false)
    {
        base_dir
    } else {
        base_dir.join(&stem)
    };

    let target_cbx = folder_dir.join(format!("{}.clonebox", stem));
    let target_setup_exe = folder_dir.join(format!("{}-Setup.exe", stem));
    let stub_len_hint = fs::metadata(stub_path).map(|m| m.len()).unwrap_or(8 * 1024 * 1024);

    let same_target_cbx = !src_is_sfx
        && target_cbx.is_file()
        && fs::canonicalize(src_path).ok() == fs::canonicalize(&target_cbx).ok();
    let required_bytes = if same_target_cbx {
        stub_len_hint.saturating_add(1024 * 1024)
    } else {
        payload_len.saturating_add(stub_len_hint).saturating_add(1024 * 1024)
    };
    check_target_drive_free_space(&target_cbx, required_bytes, None)?;

    fs::create_dir_all(&folder_dir).map_err(|e| {
        format!(
            "Failed to create installer folder '{}': {}",
            folder_dir.display(),
            e
        )
    })?;

    if !same_target_cbx {
        let tmp_cbx = target_cbx.with_extension(format!("clonebox.tmp.{}", uuid::Uuid::new_v4()));
        let mut tmp_guard = TempFileGuard::new(tmp_cbx.clone());
        let (mut payload_reader, _, _) = sfx::open_package_reader(src_path)?;
        let out_file = File::create(&tmp_cbx).map_err(|e| {
            format!(
                "Failed to create target archive '{}': {}",
                tmp_cbx.display(),
                e
            )
        })?;
        let mut writer = BufWriter::with_capacity(4 * 1024 * 1024, out_file);
        let mut buf = vec![0u8; 1024 * 1024];
        let mut copied = 0u64;
        let mut last_emit = Instant::now();

        loop {
            if cancel_flag.map(|f| f.load(Ordering::SeqCst)).unwrap_or(false) {
                return Err("Conversion to Installer Folder cancelled by user".to_string());
            }
            let n = payload_reader
                .read(&mut buf)
                .map_err(|e| format!("Failed reading source payload: {}", e))?;
            if n == 0 {
                break;
            }
            writer
                .write_all(&buf[..n])
                .map_err(|e| format!("Failed writing target .clonebox: {}", e))?;
            copied = copied.saturating_add(n as u64);

            if let Some(handle) = app {
                if last_emit.elapsed() >= Duration::from_millis(120) {
                    last_emit = Instant::now();
                    let elapsed = start.elapsed().as_secs_f64().max(0.001);
                    let speed_mbps = (copied as f64 / (1024.0 * 1024.0)) / elapsed;
                    let pct = if payload_len > 0 {
                        ((copied as f64 / payload_len as f64) * 92.0).min(92.0)
                    } else {
                        50.0
                    };
                    let remaining = payload_len.saturating_sub(copied);
                    let eta_seconds = if speed_mbps > 0.01 {
                        Some(((remaining as f64 / (1024.0 * 1024.0)) / speed_mbps).ceil() as u64)
                    } else {
                        None
                    };
                    emit_job_progress(
                        handle,
                        JobProgressEvent {
                            job_id: job_id.to_string(),
                            job_type: "convert".to_string(),
                            stage: "Stream-copying package payload to Installer Folder".to_string(),
                            current_block: None,
                            current_item: Some(target_cbx.to_string_lossy().to_string()),
                            percent: pct,
                            processed_bytes: copied,
                            compressed_bytes: Some(copied),
                            total_bytes: payload_len,
                            speed_mbps,
                            compression_ratio: None,
                            eta_seconds,
                            done: false,
                            cancelled: false,
                            error: None, paused: false, priority: None, allocated_workers: None, compute_backend: None, compression_policy: None, compression_level: None, package_name: None,
                        },
                    );
                }
            }
        }
        writer
            .flush()
            .map_err(|e| format!("Failed flushing target .clonebox: {}", e))?;
        drop(writer);
        if target_cbx.exists() {
            let _ = fs::remove_file(&target_cbx);
        }
        fs::rename(&tmp_cbx, &target_cbx).map_err(|e| {
            format!(
                "Failed to finalize target .clonebox '{}': {}",
                target_cbx.display(),
                e
            )
        })?;
        tmp_guard.disarm();
    }

    let setup_len = finalize_installer_folder_artifacts(
        &folder_dir,
        &target_setup_exe,
        stub_path,
        &pkg_name,
        icon_uri.as_deref(),
        vsconfig_json.as_deref(),
        cancel_flag,
    )?;

    let cbx_len = fs::metadata(&target_cbx)
        .map(|m| m.len())
        .unwrap_or(payload_len);
    let compression_ratio = if total_uncompressed_bytes > 0 {
        1.0 - (total_compressed_bytes as f64 / total_uncompressed_bytes as f64)
    } else {
        0.0
    };
    let duration_ms = start.elapsed().as_millis() as u64;
    let oversize_sfx_rerouted = src_is_sfx && sfx::is_oversize_sfx_bytes(src_file_size);

    if let Some(handle) = app {
        let elapsed = start.elapsed().as_secs_f64().max(0.001);
        let speed_mbps = (payload_len as f64 / (1024.0 * 1024.0)) / elapsed;
        emit_job_progress(
            handle,
            JobProgressEvent {
                job_id: job_id.to_string(),
                job_type: "convert".to_string(),
                stage: "Installer Folder ready".to_string(),
                current_block: None,
                current_item: Some(folder_dir.to_string_lossy().to_string()),
                percent: 100.0,
                processed_bytes: payload_len,
                compressed_bytes: Some(cbx_len),
                total_bytes: payload_len,
                speed_mbps,
                compression_ratio: Some(compression_ratio),
                eta_seconds: Some(0),
                done: true,
                cancelled: false,
                error: None, paused: false, priority: None, allocated_workers: None, compute_backend: None, compression_policy: None, compression_level: None, package_name: None,
            },
        );
    }

    Ok(PackResult {
        package_path: target_cbx.to_string_lossy().to_string(),
        sfx_path: Some(target_setup_exe.to_string_lossy().to_string()),
        total_uncompressed_bytes,
        total_compressed_bytes,
        output_file_bytes: cbx_len,
        sfx_file_bytes: Some(setup_len),
        compression_ratio,
        block_count,
        duration_ms,
        encrypted,
        skipped_locked_files: Vec::new(),
        installer_dir_path: Some(folder_dir.to_string_lossy().to_string()),
        oversize_sfx_rerouted,
        cleanup_report: None,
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

    fn make_fake_stub_and_icon(root: &Path) -> (PathBuf, String) {
        let fake_stub = root.join("fake_stub.exe");
        fs::write(&fake_stub, vec![b'M', b'Z', 0x90, 0x00, 0x03, 0x00, 0x00, 0x00]).unwrap();
        let mut rgba = Vec::with_capacity(16 * 16 * 4);
        for _ in 0..(16 * 16) {
            rgba.extend_from_slice(&[0, 160, 255, 255]);
        }
        let mut png_bytes = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut png_bytes, 16, 16);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            let mut w = enc.write_header().unwrap();
            w.write_image_data(&rgba).unwrap();
        }
        use base64::Engine as _;
        let icon_uri = format!(
            "data:image/png;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(png_bytes)
        );
        (fake_stub, icon_uri)
    }

    fn make_test_footprint(app_id: &str, install_dir: &Path, icon_uri: &str) -> AppFootprint {
        AppFootprint {
            app_id: app_id.to_string(),
            app_name: "Sample Studio".to_string(),
            version: Some("1.2.0".to_string()),
            icon_base64: Some(icon_uri.to_string()),
            install_location: Some(install_dir.to_string_lossy().to_string()),
            runtime_size_bytes: 64,
            memory_items: Vec::new(),
            cache_paths: Vec::new(),
            registry_keys: Vec::new(),
            shortcuts: Vec::new(),
            env_vars: Vec::new(),
            linked_app_ids: Vec::new(),
            total_size_bytes: 64,
            relocation_items: Vec::new(),
            portability: None,
        }
    }

    #[test]
    fn installer_folder_pack_creates_branded_folder_and_converts_sfx() {
        let root = std::env::temp_dir().join(format!("cbx_inst_folder_{}", uuid::Uuid::new_v4()));
        let src_dir = root.join("src_app");
        let out_base = root.join("exports");
        fs::create_dir_all(&src_dir).unwrap();
        fs::create_dir_all(&out_base).unwrap();
        fs::write(src_dir.join("main.bin"), vec![0x42u8; 2048]).unwrap();

        let (fake_stub, icon_uri) = make_fake_stub_and_icon(&root);
        let fp = make_test_footprint("sample_studio", &src_dir, &icon_uri);

        // 1. Explicit InstallerFolder mode
        let cfg = PackConfig {
            package_name: "Flutter.SDK".to_string(),
            output_path: out_base.join("Flutter.SDK").to_string_lossy().to_string(),
            app_ids: vec!["sample_studio".to_string()],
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
            output_mode: Some(PackOutputMode::InstallerFolder),
            exclusion_globs: Vec::new(),
            include_runtime_snapshot: false,
            footprint_overrides: HashMap::new(),
            app_layer_selections: HashMap::new(),
            turbo_mode: false,
            create_system_restore_point: false,
            sfx_icon_base64: None,
            backup_env_before_pack: false,
            browser_password_csv_paths: HashMap::new(),
            compression_policy: CompressionPolicy::FastSkip,
            compute_backend: ComputeBackend::Cpu,
            priority: crate::models::JobPriority::Normal,
            max_workers: None,
            job_id: None,
            post_pack_cleanup_mode: PostPackCleanupMode::None,
        };

        let res = pack_bundle_with_limits(
            &cfg,
            &[fp.clone()],
            None,
            None,
            "test-folder",
            DEFAULT_STREAMING_PART_RAW_LIMIT,
            None,
            sfx::MAX_EMBEDDED_SFX_BYTES,
            Some(&fake_stub),
        )
        .expect("installer folder pack succeeds");

        assert!(!res.oversize_sfx_rerouted);
        let folder = PathBuf::from(res.installer_dir_path.as_ref().expect("installer_dir_path"));
        assert_eq!(folder, out_base.join("Flutter.SDK"));
        assert!(folder.join("Flutter.SDK.clonebox").is_file());
        let setup_exe = folder.join("Flutter.SDK-Setup.exe");
        assert!(setup_exe.is_file());
        assert!(!sfx::is_sfx_executable(&setup_exe));
        assert_eq!(
            sfx::find_companion_clonebox(&setup_exe).as_deref(),
            Some(folder.join("Flutter.SDK.clonebox").as_path())
        );
        assert!(folder.join("package.ico").is_file());
        assert!(folder.join("desktop.ini").is_file());

        // 2. Pre-pack & post-pack oversize SFX rerouting for ExeOnly
        let exe_target = out_base.join("OversizeApp.exe");
        let exe_cfg = PackConfig {
            output_path: exe_target.to_string_lossy().to_string(),
            package_name: "OversizeApp".to_string(),
            output_mode: Some(PackOutputMode::ExeOnly),
            ..cfg.clone()
        };
        // Limit = 128 bytes forces post-compression reroute when est_exe_bytes is ~60 bytes? Use limit=10 for upfront reroute:
        let rerouted_upfront = pack_bundle_with_limits(
            &exe_cfg,
            &[fp.clone()],
            None,
            None,
            "test-reroute-upfront",
            DEFAULT_STREAMING_PART_RAW_LIMIT,
            None,
            10,
            Some(&fake_stub),
        )
        .expect("upfront reroute succeeds");
        assert!(rerouted_upfront.oversize_sfx_rerouted);
        assert!(!exe_target.exists());
        assert!(out_base.join("OversizeApp").join("OversizeApp.clonebox").is_file());
        assert!(out_base.join("OversizeApp").join("OversizeApp-Setup.exe").is_file());

        // 3. Build small valid CBXSFX01 .exe, then convert it via convert_package_to_installer_folder_with_stub
        let small_sfx_target = out_base.join("SmallSfx.exe");
        let small_sfx_cfg = PackConfig {
            output_path: small_sfx_target.to_string_lossy().to_string(),
            package_name: "SmallSfx".to_string(),
            output_mode: Some(PackOutputMode::ExeOnly),
            ..cfg
        };
        let sfx_res = pack_bundle_with_limits(
            &small_sfx_cfg,
            &[fp],
            None,
            None,
            "test-small-sfx",
            DEFAULT_STREAMING_PART_RAW_LIMIT,
            None,
            sfx::MAX_EMBEDDED_SFX_BYTES,
            Some(&fake_stub),
        )
        .expect("small sfx pack succeeds");
        assert!(!sfx_res.oversize_sfx_rerouted);
        assert!(sfx::is_sfx_executable(&small_sfx_target));

        let rescue_dir = root.join("rescued");
        let conv_res = convert_package_to_installer_folder_with_stub(
            &fake_stub,
            &small_sfx_target.to_string_lossy(),
            Some(&rescue_dir.to_string_lossy()),
            None,
            None,
            "test-convert",
        )
        .expect("convert sfx to folder succeeds");
        let conv_folder = PathBuf::from(conv_res.installer_dir_path.unwrap());
        assert_eq!(conv_folder, rescue_dir.join("SmallSfx"));
        assert!(conv_folder.join("SmallSfx.clonebox").is_file());
        assert!(conv_folder.join("SmallSfx-Setup.exe").is_file());
        assert!(conv_folder.join("desktop.ini").is_file());
        let verify = crate::archive::verify_package_integrity_sync(
            &conv_res.package_path,
            None,
            None,
            None,
        )
        .expect("verify converted .clonebox");
        assert!(verify.valid);

        // 4. Post-compression reroute for ExeOnly and Both (understated footprint estimate < limit < actual output)
        let mut high_entropy = vec![0u8; 100 * 1024];
        let mut state: u64 = 0x9e37_79b9_7f4a_7c15;
        for b in &mut high_entropy {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            *b = (state >> 33) as u8;
        }
        let post_src = root.join("post_src");
        fs::create_dir_all(&post_src).unwrap();
        fs::write(post_src.join("blob.bin"), &high_entropy).unwrap();
        let post_fp = make_test_footprint("post_app", &post_src, &icon_uri); // understated runtime_size_bytes=64 -> est ~65 KB
        let post_limit = 80 * 1024; // > est (~65 KB), < actual (~100 KB)

        let post_exe_target = out_base.join("PostExeReroute.exe");
        let post_exe_cfg = PackConfig {
            package_name: "PostExeReroute".to_string(),
            output_path: post_exe_target.to_string_lossy().to_string(),
            app_ids: vec!["post_app".to_string()],
            output_mode: Some(PackOutputMode::ExeOnly),
            ..small_sfx_cfg.clone()
        };
        let post_exe_res = pack_bundle_with_limits(
            &post_exe_cfg,
            &[post_fp.clone()],
            None,
            None,
            "test-post-exe-reroute",
            DEFAULT_STREAMING_PART_RAW_LIMIT,
            None,
            post_limit,
            Some(&fake_stub),
        )
        .expect("post-compression ExeOnly reroute succeeds");
        assert!(post_exe_res.oversize_sfx_rerouted);
        assert!(!post_exe_target.exists());
        assert!(post_exe_res.installer_dir_path.is_some());
        let post_exe_verify = crate::archive::verify_package_integrity_sync(
            &post_exe_res.package_path,
            None,
            None,
            None,
        )
        .expect("verify post-rerouted ExeOnly .clonebox");
        assert!(post_exe_verify.valid);

        let post_both_target = out_base.join("PostBothReroute.clonebox");
        let post_both_cfg = PackConfig {
            package_name: "PostBothReroute".to_string(),
            output_path: post_both_target.to_string_lossy().to_string(),
            app_ids: vec!["post_app".to_string()],
            output_mode: Some(PackOutputMode::Both),
            ..small_sfx_cfg
        };
        let post_both_res = pack_bundle_with_limits(
            &post_both_cfg,
            &[post_fp],
            None,
            None,
            "test-post-both-reroute",
            DEFAULT_STREAMING_PART_RAW_LIMIT,
            None,
            post_limit,
            Some(&fake_stub),
        )
        .expect("post-compression Both reroute succeeds");
        assert!(post_both_res.oversize_sfx_rerouted);
        assert!(!out_base.join("PostBothReroute.exe").exists());
        assert!(out_base
            .join("PostBothReroute")
            .join("PostBothReroute.clonebox")
            .is_file());
        assert!(out_base
            .join("PostBothReroute")
            .join("PostBothReroute-Setup.exe")
            .is_file());

        let _ = fs::remove_dir_all(&root);
    }
}
