use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU8, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use tauri::Emitter;

/// Controls how CloneBox handles already-compressed or high-entropy files during packing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum CompressionPolicy {
    /// Skips known compressed extensions (>= 4 KiB) and runs a fast 3-slice probe.
    #[default]
    FastSkip,
    /// Removes the fixed extension skip list and probes every file via 5-slice / GPU entropy scoring.
    SmartProbeAll,
    /// Attempts real lossless compression on every file, keeping raw storage only if output >= input.
    ForceCompressAll,
}

impl CompressionPolicy {
    pub fn as_str(self) -> &'static str {
        match self {
            CompressionPolicy::FastSkip => "fast_skip",
            CompressionPolicy::SmartProbeAll => "smart_probe_all",
            CompressionPolicy::ForceCompressAll => "force_compress_all",
        }
    }

    pub fn as_u8(self) -> u8 {
        match self {
            CompressionPolicy::FastSkip => 0,
            CompressionPolicy::SmartProbeAll => 1,
            CompressionPolicy::ForceCompressAll => 2,
        }
    }

    pub fn from_u8(v: u8) -> Self {
        match v {
            0 => CompressionPolicy::FastSkip,
            2 => CompressionPolicy::ForceCompressAll,
            _ => CompressionPolicy::SmartProbeAll,
        }
    }
}

/// Selects which compute hardware assists compressibility scanning and parallel packing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ComputeBackend {
    Cpu,
    Gpu,
    #[default]
    Hybrid,
}

impl ComputeBackend {
    pub fn as_str(self) -> &'static str {
        match self {
            ComputeBackend::Cpu => "cpu",
            ComputeBackend::Gpu => "gpu",
            ComputeBackend::Hybrid => "hybrid",
        }
    }
}

/// Scheduling priority for concurrent pack jobs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum JobPriority {
    Low,
    #[default]
    Normal,
    High,
}

impl JobPriority {
    pub fn as_u8(self) -> u8 {
        match self {
            JobPriority::Low => 0,
            JobPriority::Normal => 1,
            JobPriority::High => 2,
        }
    }

    pub fn from_u8(v: u8) -> Self {
        match v {
            0 => JobPriority::Low,
            2 => JobPriority::High,
            _ => JobPriority::Normal,
        }
    }

    pub fn weight(self) -> usize {
        match self {
            JobPriority::Low => 1,
            JobPriority::Normal => 2,
            JobPriority::High => 4,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            JobPriority::Low => "low",
            JobPriority::Normal => "normal",
            JobPriority::High => "high",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ComputeBackendStatus {
    pub gpu_available: bool,
    pub adapter_name: Option<String>,
    pub backend_name: String,
    pub vram_mb: u64,
    pub fallback_reason: Option<String>,
    pub logical_cores: u32,
    pub supported_backends: Vec<ComputeBackend>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DriveReservationSnapshot {
    pub drive: String,
    pub reserved_bytes: u64,
    pub active_jobs: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JobResourceSnapshot {
    pub job_id: String,
    pub job_type: String,
    pub priority: JobPriority,
    pub paused: bool,
    pub allocated_workers: usize,
    pub output_drive: Option<String>,
    pub reserved_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResourcePlanReport {
    pub total_threads: usize,
    pub active_jobs: usize,
    pub paused_jobs: usize,
    pub drive_reservations: Vec<DriveReservationSnapshot>,
    pub jobs: Vec<JobResourceSnapshot>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppCategory {
    App,
    DevStack,
    Portable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RelocationSafety {
    Relocatable,
    RelocatableWithRemap,
    Pinned,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RestoreMode {
    Full,
    Custom,
    MemoryOnly,
    CacheMerge,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConflictPolicy {
    Skip,
    OverwriteWithBackup,
    MergeNewer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MoveStrategy {
    Junction,
    Remap,
}

fn default_app_group() -> String {
    "apps".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledApp {
    pub id: String,
    pub name: String,
    pub version: String,
    pub publisher: String,
    pub install_location: String,
    pub display_icon: String,
    pub icon_base64: Option<String>,
    pub uninstall_string: Option<String>,
    pub estimated_size_bytes: u64,
    pub install_date: Option<String>,
    pub category: AppCategory,
    pub registry_key: Option<String>,
    pub linked_app_ids: Vec<String>,
    pub recipe_id: Option<String>,
    #[serde(default = "default_app_group")]
    pub app_group: String,
    #[serde(default)]
    pub is_running: bool,
    #[serde(default)]
    pub is_custom: bool,
    #[serde(default)]
    pub executable_path: Option<String>,
    #[serde(default)]
    pub protection: Option<crate::safety::AppProtectionVerdict>,
    #[serde(default)]
    pub browser_family: Option<crate::discovery::browsers::BrowserFamily>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomLayerPath {
    #[serde(default)]
    pub subkey: Option<String>,
    pub label: String,
    pub path: String,
    pub kind: String, // "memory" | "cache"
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomAppEntry {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub executable_path: Option<String>,
    pub install_location: String,
    #[serde(default)]
    pub publisher: String,
    #[serde(default)]
    pub version: String,
    #[serde(default = "default_app_group")]
    pub app_group: String,
    #[serde(default)]
    pub steam_app_id: Option<String>,
    #[serde(default)]
    pub engine_hint: Option<String>,
    #[serde(default)]
    pub icon_base64: Option<String>,
    #[serde(default)]
    pub custom_memory_paths: Vec<CustomLayerPath>,
    #[serde(default)]
    pub excluded_auto_paths: Vec<String>,
    #[serde(default)]
    pub extra_registry_keys: Vec<String>,
    #[serde(default)]
    pub extra_env_vars: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomAppProbeResult {
    pub suggested_app: CustomAppEntry,
    pub detected_exes: Vec<String>,
    pub preview_footprint: AppFootprint,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppFootprintOverride {
    #[serde(default)]
    pub memory_path_edits: HashMap<String, String>,
    #[serde(default)]
    pub custom_paths: Vec<CustomLayerPath>,
    #[serde(default)]
    pub excluded_paths: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConfidenceLevel {
    Confirmed,
    Probable,
    Possible,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PortabilityWarning {
    pub code: String,
    pub severity: String,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SuccessConfidence {
    High,
    Medium,
    Low,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PortabilityRecommendation {
    Recommended,
    RecommendedWithNotes,
    NotRecommendedRaw,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PortabilityVerdict {
    pub success_confidence: SuccessConfidence,
    pub success_range_label: String,
    pub recommendation: PortabilityRecommendation,
    #[serde(default)]
    pub will_work_items: Vec<String>,
    #[serde(default)]
    pub limitations_items: Vec<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ArchiveCleanupMode {
    #[default]
    Keep,
    DeleteAfterSuccess,
    StreamingReclaim,
}

fn default_portability_tier() -> String {
    "portable".to_string()
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PortabilityAssessment {
    #[serde(default)]
    pub warnings: Vec<PortabilityWarning>,
    #[serde(default)]
    pub requires_admin: bool,
    #[serde(default)]
    pub has_dpapi: bool,
    #[serde(default)]
    pub has_services: bool,
    #[serde(default)]
    pub has_com: bool,
    #[serde(default)]
    pub is_uwp: bool,
    #[serde(default)]
    pub has_drivers: bool,
    #[serde(default)]
    pub is_msi_bound: bool,
    #[serde(default = "default_portability_tier")]
    pub portability_tier: String,
    #[serde(default)]
    pub verdict: Option<PortabilityVerdict>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogScanMeta {
    pub scan_timestamp: String,
    pub last_scan_ms: u64,
    pub from_cache: bool,
    pub total_apps: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogScanResult {
    pub apps: Vec<InstalledApp>,
    pub meta: CatalogScanMeta,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HeavyDirInfo {
    pub id: String,
    pub label: String,
    pub path: String,
    pub size_bytes: u64,
    pub safety: RelocationSafety,
    pub env_var_name: Option<String>,
    pub description: Option<String>,
    #[serde(default)]
    pub confidence: Option<ConfidenceLevel>,
    #[serde(default)]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnvVarEntry {
    pub scope: String,
    pub name: String,
    pub value: String,
    pub is_path_list: bool,
    pub matched_tokens: Vec<String>,
}

fn default_detection_status() -> String {
    "not_detected".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DevStack {
    pub id: String,
    pub recipe_id: String,
    pub name: String,
    pub description: String,
    pub detected: bool,
    #[serde(default = "default_detection_status")]
    pub detection_status: String, // "detected" | "partial" | "not_detected"
    #[serde(default)]
    pub detection_note: Option<String>,
    pub version: Option<String>,
    pub root_path: Option<String>,
    pub heavy_dirs: Vec<HeavyDirInfo>,
    pub env_vars: Vec<EnvVarEntry>,
    pub linked_stack_ids: Vec<String>,
    pub icon_key: String,
    #[serde(default)]
    pub is_custom: bool,
    #[serde(default)]
    pub portability: Option<PortabilityAssessment>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomDevStack {
    pub id: String,
    pub name: String,
    pub description: String,
    pub root_path: String,
    #[serde(default)]
    pub heavy_dirs: Vec<HeavyDirInfo>,
    #[serde(default)]
    pub env_var_names: Vec<String>,
    #[serde(default)]
    pub registry_keys: Vec<String>,
    #[serde(default)]
    pub linked_stack_ids: Vec<String>,
    #[serde(default)]
    pub icon_key: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemorySubItem {
    pub subkey: String,
    pub label: String,
    pub path: String,
    pub size_bytes: u64,
    pub selected_by_default: bool,
    #[serde(default)]
    pub confidence: Option<ConfidenceLevel>,
    #[serde(default)]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RegistryEntry {
    pub hive: String,
    pub key_path: String,
    pub value_count: u32,
    pub tokenized_path: Option<String>,
    #[serde(default)]
    pub confidence: Option<ConfidenceLevel>,
    #[serde(default)]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShortcutEntry {
    pub name: String,
    pub location: String,
    pub lnk_path: String,
    pub target_path: String,
    pub arguments: Option<String>,
    pub icon_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppFootprint {
    pub app_id: String,
    pub app_name: String,
    pub version: Option<String>,
    pub icon_base64: Option<String>,
    pub install_location: Option<String>,
    pub runtime_size_bytes: u64,
    pub memory_items: Vec<MemorySubItem>,
    pub cache_paths: Vec<HeavyDirInfo>,
    pub registry_keys: Vec<RegistryEntry>,
    pub shortcuts: Vec<ShortcutEntry>,
    pub env_vars: Vec<EnvVarEntry>,
    pub linked_app_ids: Vec<String>,
    pub total_size_bytes: u64,
    pub relocation_items: Vec<HeavyDirInfo>,
    #[serde(default)]
    pub portability: Option<PortabilityAssessment>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PackOutputMode {
    CloneboxOnly,
    ExeOnly,
    Both,
    InstallerFolder,
}

fn default_true_val() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppLayerSelection {
    #[serde(default = "default_true_val")]
    pub include_runtime: bool,
    #[serde(default = "default_true_val")]
    pub include_cache: bool,
    #[serde(default = "default_true_val")]
    pub include_registry: bool,
    #[serde(default = "default_true_val")]
    pub include_shortcuts: bool,
    #[serde(default)]
    pub selected_memory_subkeys: Option<Vec<String>>,
}

/// Controls optional verified deletion of original source files after packing succeeds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PostPackCleanupMode {
    /// Keep all original source files untouched (recommended default).
    #[default]
    None,
    /// Delete only the exact layers/paths that were included in the package.
    PackedOnly,
    /// Delete only the main runtime/install folder(s), preserving memory/saves/cache.
    RuntimeOnly,
    /// Delete install folder, all detected memory/cache paths, and safe app registry keys.
    FullPurge,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct PostPackCleanupReport {
    pub mode: PostPackCleanupMode,
    pub verified_before_delete: bool,
    pub executed: bool,
    #[serde(default)]
    pub deleted_paths: Vec<String>,
    #[serde(default)]
    pub deleted_registry_keys: Vec<String>,
    pub freed_bytes: u64,
    #[serde(default)]
    pub skipped_or_protected: Vec<String>,
    #[serde(default)]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackConfig {
    pub package_name: String,
    pub output_path: String,
    pub app_ids: Vec<String>,
    pub extra_paths: Vec<String>,
    pub extra_registry_keys: Vec<String>,
    pub extra_env_vars: Vec<String>,
    pub include_runtime: bool,
    pub selected_memory_subkeys: HashMap<String, Vec<String>>,
    pub include_cache: bool,
    pub include_linked_components: bool,
    pub compression_level: i32,
    pub password: Option<String>,
    pub export_sfx_exe: bool,
    #[serde(default)]
    pub output_mode: Option<PackOutputMode>,
    pub exclusion_globs: Vec<String>,
    pub include_runtime_snapshot: bool,
    #[serde(default)]
    pub footprint_overrides: HashMap<String, AppFootprintOverride>,
    #[serde(default)]
    pub app_layer_selections: HashMap<String, AppLayerSelection>,
    #[serde(default = "default_true_val")]
    pub turbo_mode: bool,
    #[serde(default)]
    pub create_system_restore_point: bool,
    #[serde(default)]
    pub sfx_icon_base64: Option<String>,
    #[serde(default)]
    pub backup_env_before_pack: bool,
    #[serde(default)]
    pub browser_password_csv_paths: HashMap<String, String>,
    #[serde(default)]
    pub compression_policy: CompressionPolicy,
    #[serde(default)]
    pub compute_backend: ComputeBackend,
    #[serde(default)]
    pub priority: JobPriority,
    #[serde(default)]
    pub max_workers: Option<usize>,
    #[serde(default)]
    pub job_id: Option<String>,
    #[serde(default)]
    pub post_pack_cleanup_mode: PostPackCleanupMode,
}

impl PackConfig {
    pub fn effective_output_mode(&self) -> PackOutputMode {
        if let Some(mode) = self.output_mode {
            mode
        } else if self.export_sfx_exe {
            PackOutputMode::Both
        } else {
            PackOutputMode::CloneboxOnly
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackResult {
    pub package_path: String,
    pub sfx_path: Option<String>,
    pub total_uncompressed_bytes: u64,
    pub total_compressed_bytes: u64,
    #[serde(default)]
    pub output_file_bytes: u64,
    #[serde(default)]
    pub sfx_file_bytes: Option<u64>,
    pub compression_ratio: f64,
    pub block_count: usize,
    pub duration_ms: u64,
    pub encrypted: bool,
    #[serde(default)]
    pub skipped_locked_files: Vec<String>,
    #[serde(default)]
    pub installer_dir_path: Option<String>,
    #[serde(default)]
    pub oversize_sfx_rerouted: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cleanup_report: Option<PostPackCleanupReport>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompressionTierEstimate {
    pub tier: String, // "fast" | "balanced" | "ultra"
    pub level: u32,
    pub estimated_output_bytes: u64,
    #[serde(default)]
    pub estimated_min_bytes: u64,
    #[serde(default)]
    pub estimated_max_bytes: u64,
    pub savings_percent: u32,
    pub estimated_seconds: u64,
    pub throughput_mbps: f64,
    #[serde(default)]
    pub codec_label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompressionEstimateReport {
    pub cpu_name: String,
    pub logical_cores: u32,
    pub cpu_mhz: u32,
    pub benchmark_ran: bool,
    pub selected: CompressionTierEstimate,
    pub presets: Vec<CompressionTierEstimate>, // Fast L3, Balanced L9, Ultra L17
    #[serde(default)]
    pub compression_policy: CompressionPolicy,
    #[serde(default)]
    pub compute_backend: ComputeBackend,
    #[serde(default)]
    pub basis: String, // "sampled" | "heuristic"
    #[serde(default)]
    pub sampled_files: usize,
    #[serde(default)]
    pub sampled_bytes: u64,
    #[serde(default)]
    pub incompressible_share: f64,
    #[serde(default)]
    pub gpu_available: bool,
    #[serde(default)]
    pub gpu_adapter_name: Option<String>,
    #[serde(default)]
    pub gpu_backend_used: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackageBlockInfo {
    pub key: String,
    pub app_id: String,
    pub layer: String,
    pub subkey: Option<String>,
    pub offset: u64,
    pub compressed_size: u64,
    pub uncompressed_size: u64,
    pub blake3: String,
    pub encrypted: bool,
    #[serde(default)]
    pub nonce_id: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackageAppSummary {
    pub id: String,
    pub name: String,
    pub version: Option<String>,
    pub icon_base64: Option<String>,
    pub recipe_id: Option<String>,
    pub linked_app_ids: Vec<String>,
    #[serde(default)]
    pub original_install_location: Option<String>,
    #[serde(default)]
    pub memory_paths: Vec<MemorySubItem>,
    #[serde(default)]
    pub is_store_app: bool,
    #[serde(default)]
    pub package_family_name: Option<String>,
    #[serde(default)]
    pub winget_hint: Option<String>,
    #[serde(default)]
    pub store_product_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeSnapshot {
    pub winget_json: Option<String>,
    pub npm_globals: Option<Vec<String>>,
    pub pip_freeze: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackageManifest {
    pub format_version: u32,
    pub package_name: String,
    pub created_at: String,
    pub machine_name: String,
    pub os_arch: String,
    pub app_ids: Vec<String>,
    pub apps: Vec<PackageAppSummary>,
    pub heavy_dirs: Vec<HeavyDirInfo>,
    pub env_vars: Vec<EnvVarEntry>,
    pub dependency_order: Vec<String>,
    pub runtime_snapshot: Option<RuntimeSnapshot>,
    #[serde(default)]
    pub vsconfig_json: Option<String>,
    #[serde(default)]
    pub os_contracts: Vec<crate::archive::contracts::OsContract>,
    #[serde(default)]
    pub browser_profiles: Vec<crate::discovery::browsers::BrowserProfileInfo>,
    #[serde(default)]
    pub source_machine_fingerprint: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackageInspection {
    pub path: String,
    pub file_size_bytes: u64,
    pub encrypted: bool,
    pub requires_password: bool,
    pub manifest: Option<PackageManifest>,
    pub blocks: Vec<PackageBlockInfo>,
    #[serde(default)]
    pub oversize_sfx: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LockingProcessInfo {
    pub pid: u32,
    pub name: String,
    pub exe_path: String,
    pub locked_paths: Vec<String>,
    #[serde(default)]
    pub is_critical: bool,
    #[serde(default = "default_true_val")]
    pub can_terminate: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConflictItem {
    pub path_or_key: String,
    pub kind: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DriveCheck {
    pub drive: String,
    pub required_bytes: u64,
    pub free_bytes: u64,
    pub sufficient: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeCheck {
    pub name: String,
    pub installed: bool,
    pub version: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum VersionComparison {
    Newer,
    Same,
    Older,
    #[default]
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum UpgradeSafetyTier {
    #[default]
    SafePortable,
    SystemManagedWarning,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExistingAppStatus {
    pub app_id: String,
    pub app_name: String,
    pub already_installed: bool,
    pub installed_version: Option<String>,
    pub install_location: Option<String>,
    pub is_running: bool,
    #[serde(default)]
    pub is_store_app: bool,
    #[serde(default)]
    pub package_family_name: Option<String>,
    #[serde(default)]
    pub winget_hint: Option<String>,
    #[serde(default)]
    pub store_product_id: Option<String>,
    #[serde(default)]
    pub package_version: Option<String>,
    #[serde(default)]
    pub version_comparison: VersionComparison,
    #[serde(default)]
    pub upgrade_safety: UpgradeSafetyTier,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoreInstallLogEvent {
    pub app_id: String,
    pub line: String,
    pub stream: String,
    pub done: bool,
    #[serde(default)]
    pub success: Option<bool>,
    #[serde(default)]
    pub exit_code: Option<i32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoreInstallResult {
    pub app_id: String,
    pub success: bool,
    #[serde(default)]
    pub exit_code: Option<i32>,
    pub command_preview: String,
    pub output: String,
    #[serde(default)]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreflightReport {
    pub os_arch: String,
    pub target_arch: String,
    pub arch_compatible: bool,
    pub requires_admin: bool,
    pub is_admin: bool,
    pub drive_checks: Vec<DriveCheck>,
    pub runtimes: Vec<RuntimeCheck>,
    pub locking_processes: Vec<LockingProcessInfo>,
    pub conflicts: Vec<ConflictItem>,
    pub warnings: Vec<String>,
    pub can_proceed: bool,
    #[serde(default)]
    pub existing_apps: Vec<ExistingAppStatus>,
    #[serde(default)]
    pub supports_sparse_reclaim: bool,
    #[serde(default)]
    pub sparse_reclaim_reason: Option<String>,
    #[serde(default)]
    pub streaming_peak_required_bytes: Option<u64>,
    #[serde(default)]
    pub streaming_savings_bytes: Option<u64>,
}

fn default_link_relocated_paths() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RestoreConfig {
    pub package_path: String,
    pub password: Option<String>,
    pub mode: RestoreMode,
    pub selected_app_ids: Vec<String>,
    pub include_runtime: bool,
    pub selected_memory_subkeys: HashMap<String, Vec<String>>,
    pub include_cache: bool,
    pub heavy_dir_overrides: HashMap<String, String>,
    pub install_root_overrides: HashMap<String, String>,
    #[serde(default)]
    pub memory_dir_overrides: HashMap<String, String>,
    #[serde(default = "default_link_relocated_paths")]
    pub link_relocated_paths: bool,
    pub conflict_policy: ConflictPolicy,
    pub update_env: bool,
    pub rebuild_shortcuts: bool,
    pub run_health_checks: bool,
    #[serde(default)]
    pub app_layer_selections: HashMap<String, AppLayerSelection>,
    #[serde(default = "default_true_val")]
    pub turbo_mode: bool,
    #[serde(default)]
    pub archive_cleanup_mode: ArchiveCleanupMode,
    #[serde(default)]
    pub create_system_restore_point: bool,
    #[serde(default)]
    pub backup_env_before_restore: bool,
    #[serde(default = "default_true_val")]
    pub apply_os_contracts: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HealthCheckItem {
    pub label: String,
    pub command: String,
    pub args: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HealthCheckResult {
    pub label: String,
    pub command: String,
    pub passed: bool,
    pub output: String,
    pub exit_code: Option<i32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RestoredDllDiagnostic {
    pub app_id: String,
    pub executable_path: String,
    pub missing_dlls: Vec<String>,
    #[serde(default)]
    pub suggested_runtime: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RestoreResult {
    pub success: bool,
    pub restored_files_count: u64,
    pub restored_registry_count: u64,
    pub updated_env_count: u64,
    #[serde(default)]
    pub created_junctions_count: u64,
    #[serde(default)]
    pub junction_warnings: Vec<String>,
    pub rolled_back: bool,
    pub rollback_message: Option<String>,
    pub error: Option<String>,
    pub duration_ms: u64,
    pub health_checks: Vec<HealthCheckResult>,
    #[serde(default)]
    pub dll_diagnostics: Vec<RestoredDllDiagnostic>,
    #[serde(default)]
    pub archive_deleted: bool,
    #[serde(default)]
    pub reclaimed_bytes: u64,
    #[serde(default)]
    pub contract_report: Option<crate::archive::contracts::ContractApplyReport>,
    #[serde(default)]
    pub smoke_tests: Vec<crate::archive::contracts::SmokeTestCheckResult>,
    #[serde(default)]
    pub browser_verifications: Vec<crate::discovery::browsers::BrowserVerificationResult>,
    #[serde(default)]
    pub env_backup_id: Option<String>,
    #[serde(default)]
    pub restore_point_status: Option<crate::safety::SystemRestorePointResult>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VerifyBlockResult {
    pub key: String,
    pub expected_blake3: String,
    pub actual_blake3: Option<String>,
    pub passed: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VerifyPackageResult {
    pub package_path: String,
    pub valid: bool,
    pub checked_blocks: usize,
    pub failed_blocks: Vec<VerifyBlockResult>,
    pub duration_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MoveLocalConfig {
    pub app_id: Option<String>,
    pub source_path: String,
    pub target_path: String,
    pub strategy: MoveStrategy,
    pub registry_keys: Vec<String>,
    pub env_var_names: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MoveLocalResult {
    pub success: bool,
    pub source_path: String,
    pub target_path: String,
    pub strategy: MoveStrategy,
    pub moved_bytes: u64,
    pub files_moved: u64,
    pub rolled_back: bool,
    pub error: Option<String>,
    pub duration_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PurgeConfig {
    pub app_id: String,
    pub install_location: Option<String>,
    pub memory_paths: Vec<String>,
    pub cache_paths: Vec<String>,
    pub registry_keys: Vec<String>,
    pub env_var_names: Vec<String>,
    pub create_backup_snapshot: bool,
    #[serde(default)]
    pub backup_output_dir: Option<String>,
    #[serde(default = "default_true_val")]
    pub use_vault_backup: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchPurgeConfig {
    pub apps: Vec<PurgeConfig>,
    #[serde(default)]
    pub single_archive_path: Option<String>,
    #[serde(default)]
    pub backup_output_dir: Option<String>,
    #[serde(default = "default_true_val")]
    pub create_backup_snapshot: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchPurgeAppResult {
    pub app_id: String,
    pub success: bool,
    pub removed_paths: Vec<String>,
    pub removed_registry_keys: Vec<String>,
    pub freed_bytes: u64,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchPurgeResult {
    pub success: bool,
    pub results: Vec<BatchPurgeAppResult>,
    pub total_freed_bytes: u64,
    pub backup_path: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EditPackageConfig {
    pub package_path: String,
    #[serde(default)]
    pub output_path: Option<String>,
    #[serde(default)]
    pub password: Option<String>,
    #[serde(default)]
    pub new_password: Option<String>,
    #[serde(default)]
    pub compression_level: Option<i32>,
    #[serde(default)]
    pub output_mode: Option<PackOutputMode>,
    #[serde(default)]
    pub remove_app_ids: Vec<String>,
    #[serde(default)]
    pub remove_block_keys: Vec<String>,
    #[serde(default)]
    pub add_app_ids: Vec<String>,
    #[serde(default)]
    pub app_layer_selections: HashMap<String, AppLayerSelection>,
    #[serde(default)]
    pub footprint_overrides: HashMap<String, AppFootprintOverride>,
    #[serde(default)]
    pub extra_paths: Vec<String>,
    #[serde(default)]
    pub extra_registry_keys: Vec<String>,
    #[serde(default)]
    pub extra_env_vars: Vec<String>,
    #[serde(default)]
    pub exclusion_globs: Vec<String>,
    #[serde(default = "default_true_val")]
    pub include_linked_components: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EditPackageResult {
    pub package_path: String,
    pub sfx_path: Option<String>,
    pub blocks_copied_raw: usize,
    pub blocks_recompressed: usize,
    pub blocks_added: usize,
    pub blocks_removed: usize,
    pub total_uncompressed_bytes: u64,
    pub total_compressed_bytes: u64,
    pub output_file_bytes: u64,
    pub duration_ms: u64,
    pub encrypted: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PurgeResult {
    pub success: bool,
    pub removed_paths: Vec<String>,
    pub removed_registry_keys: Vec<String>,
    pub freed_bytes: u64,
    pub backup_path: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultPackageSummary {
    pub path: String,
    pub file_name: String,
    pub package_name: String,
    pub file_size_bytes: u64,
    pub created_at: String,
    pub encrypted: bool,
    pub app_count: usize,
    pub app_names: Vec<String>,
    pub total_layer_count: usize,
    pub has_sfx_sibling: bool,
    #[serde(default)]
    pub is_standalone_sfx: bool,
    #[serde(default)]
    pub oversize_sfx: bool,
    #[serde(default)]
    pub is_installer_folder: bool,
    #[serde(default)]
    pub icon_base64: Option<String>,
    #[serde(default)]
    pub app_icons: Vec<Option<String>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DroppedPathKind {
    CloneboxPackage,
    CloneboxInstallerFolder,
    AppSource,
    ExtraFolder,
    Unsupported,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DroppedPathClassification {
    pub original_path: String,
    pub kind: DroppedPathKind,
    pub resolved_path: String,
    #[serde(default)]
    pub vault_dir_to_register: Option<String>,
    #[serde(default)]
    pub existing_app_id: Option<String>,
    #[serde(default)]
    pub existing_app_name: Option<String>,
    #[serde(default)]
    pub probe_result: Option<CustomAppProbeResult>,
    #[serde(default)]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivityLogEntry {
    pub id: String,
    pub timestamp: String,
    pub action: String,
    pub title: String,
    pub status: String,
    pub details: String,
    pub bytes_processed: u64,
    pub duration_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DriveInfo {
    pub letter: String,
    pub label: String,
    pub file_system: String,
    pub total_bytes: u64,
    pub free_bytes: u64,
}

fn default_update_check_interval_minutes() -> u32 {
    30
}

fn default_settings_compression_policy() -> CompressionPolicy {
    CompressionPolicy::SmartProbeAll
}

fn default_settings_compute_backend() -> ComputeBackend {
    ComputeBackend::Hybrid
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    pub vault_dir: String,
    pub extra_vault_dirs: Vec<String>,
    pub default_compression_level: i32,
    pub close_to_tray: bool,
    pub enable_notifications: bool,
    pub custom_exclusion_globs: Vec<String>,
    #[serde(default)]
    pub custom_dev_stacks: Vec<CustomDevStack>,
    #[serde(default)]
    pub custom_apps: Vec<CustomAppEntry>,
    #[serde(default)]
    pub app_path_overrides: HashMap<String, AppFootprintOverride>,
    #[serde(default = "default_true_val")]
    pub auto_check_updates: bool,
    #[serde(default = "default_update_check_interval_minutes")]
    pub update_check_interval_minutes: u32,
    #[serde(default)]
    pub last_update_check_at: Option<String>,
    #[serde(default)]
    pub skipped_update_version: Option<String>,
    #[serde(default = "default_settings_compression_policy")]
    pub default_compression_policy: CompressionPolicy,
    #[serde(default = "default_settings_compute_backend")]
    pub default_compute_backend: ComputeBackend,
    #[serde(default)]
    pub max_workers: Option<usize>,
}

impl Default for AppSettings {
    fn default() -> Self {
        let vault_dir = std::env::var("USERPROFILE")
            .map(|p| {
                std::path::PathBuf::from(p)
                    .join("Documents")
                    .join("CloneBox Vault")
                    .to_string_lossy()
                    .to_string()
            })
            .unwrap_or_else(|_| "C:\\CloneBox Vault".to_string());
        Self {
            vault_dir,
            extra_vault_dirs: Vec::new(),
            default_compression_level: 6,
            close_to_tray: false,
            enable_notifications: true,
            custom_exclusion_globs: vec![
                "*.tmp".to_string(),
                "*.log".to_string(),
                "CrashDumps/**".to_string(),
            ],
            custom_dev_stacks: Vec::new(),
            custom_apps: Vec::new(),
            app_path_overrides: HashMap::new(),
            auto_check_updates: true,
            update_check_interval_minutes: 30,
            last_update_check_at: None,
            skipped_update_version: None,
            default_compression_policy: CompressionPolicy::SmartProbeAll,
            default_compute_backend: ComputeBackend::Hybrid,
            max_workers: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JobProgressEvent {
    pub job_id: String,
    pub job_type: String,
    pub stage: String,
    pub current_block: Option<String>,
    pub current_item: Option<String>,
    pub percent: f64,
    pub processed_bytes: u64,
    #[serde(default)]
    pub compressed_bytes: Option<u64>,
    pub total_bytes: u64,
    pub speed_mbps: f64,
    pub compression_ratio: Option<f64>,
    pub eta_seconds: Option<u64>,
    pub done: bool,
    pub cancelled: bool,
    pub error: Option<String>,
    #[serde(default)]
    pub paused: bool,
    #[serde(default)]
    pub priority: Option<JobPriority>,
    #[serde(default)]
    pub allocated_workers: Option<usize>,
    #[serde(default)]
    pub compute_backend: Option<String>,
    #[serde(default)]
    pub compression_policy: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compression_level: Option<i32>,
    #[serde(default)]
    pub package_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UacStatus {
    pub is_admin: bool,
    pub can_elevate: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileAssociationStatus {
    pub enabled: bool,
    pub registered_command: Option<String>,
}

/// Normalizes a Windows path prefix to `C:` for drive-level resource accounting.
pub fn extract_drive_prefix(path: &str) -> Option<String> {
    let trimmed = path.trim();
    let bytes = trimmed.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        Some(format!("{}:", (bytes[0] as char).to_ascii_uppercase()))
    } else {
        None
    }
}

fn normalize_output_conflict_key(path: &str) -> String {
    let cleaned = path
        .trim()
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_ascii_lowercase();
    cleaned
        .strip_suffix(".clonebox")
        .or_else(|| cleaned.strip_suffix(".exe"))
        .unwrap_or(&cleaned)
        .to_string()
}

/// Live control handle for a single running CloneBox job (supports cancel, zero-spin pause, priority & dynamic threads).
#[derive(Clone)]
pub struct JobControl {
    pub job_id: String,
    pub job_type: String,
    pub cancel: Arc<AtomicBool>,
    pub paused: Arc<AtomicBool>,
    pause_state: Arc<(Mutex<bool>, Condvar)>,
    pub priority: Arc<AtomicU8>,
    pub allocated_workers: Arc<AtomicUsize>,
    pub compression_level: Arc<AtomicI32>,
    pub compression_policy: Arc<AtomicU8>,
    pub max_workers_cap: Option<usize>,
    pub output_path: Option<String>,
    pub output_drive: Option<String>,
    pub reserved_bytes: u64,
}

impl JobControl {
    pub fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }

    pub fn is_paused(&self) -> bool {
        self.paused.load(Ordering::SeqCst)
    }

    pub fn priority(&self) -> JobPriority {
        JobPriority::from_u8(self.priority.load(Ordering::SeqCst))
    }

    pub fn allocated_workers(&self) -> usize {
        self.allocated_workers.load(Ordering::Relaxed).max(1)
    }

    pub fn compression_level(&self) -> i32 {
        self.compression_level.load(Ordering::Relaxed).clamp(1, 19)
    }

    pub fn compression_policy(&self) -> CompressionPolicy {
        CompressionPolicy::from_u8(self.compression_policy.load(Ordering::Relaxed))
    }

    pub fn set_compression(&self, level: Option<i32>, policy: Option<CompressionPolicy>) {
        if let Some(lvl) = level {
            self.compression_level
                .store(lvl.clamp(1, 19), Ordering::Release);
        }
        if let Some(pol) = policy {
            self.compression_policy
                .store(pol.as_u8(), Ordering::Release);
        }
    }

    /// Blocks with zero CPU usage while the job is paused; returns `false` if cancelled.
    pub fn wait_if_paused(&self) -> bool {
        if self.is_cancelled() {
            return false;
        }
        if !self.is_paused() {
            return true;
        }
        let (lock, cv) = &*self.pause_state;
        let mut paused = lock.lock().unwrap_or_else(|p| p.into_inner());
        while *paused && !self.cancel.load(Ordering::SeqCst) {
            paused = cv.wait(paused).unwrap_or_else(|p| p.into_inner());
        }
        !self.cancel.load(Ordering::SeqCst)
    }

    pub fn set_paused(&self, next_paused: bool) {
        let (lock, cv) = &*self.pause_state;
        let mut guard = lock.lock().unwrap_or_else(|p| p.into_inner());
        *guard = next_paused;
        self.paused.store(next_paused, Ordering::SeqCst);
        cv.notify_all();
    }

    pub fn trigger_cancel(&self) {
        self.cancel.store(true, Ordering::SeqCst);
        let (lock, cv) = &*self.pause_state;
        let mut guard = lock.lock().unwrap_or_else(|p| p.into_inner());
        *guard = false;
        self.paused.store(false, Ordering::SeqCst);
        cv.notify_all();
    }
}

/// Shared registry & dynamic ResourceScheduler for concurrent pack/restore/move/verify jobs.
#[derive(Clone, Default)]
pub struct JobRegistry {
    jobs: Arc<Mutex<HashMap<String, JobControl>>>,
}

impl JobRegistry {
    pub fn new() -> Self {
        Self {
            jobs: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    fn total_scheduler_threads(jobs: &HashMap<String, JobControl>) -> usize {
        let hw = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4)
            .clamp(1, 32);
        let explicit_cap = jobs
            .values()
            .filter_map(|j| j.max_workers_cap)
            .filter(|&c| c > 0)
            .min();
        explicit_cap.map(|c| c.min(hw).max(1)).unwrap_or(hw)
    }

    fn rebalance_locked(jobs: &mut HashMap<String, JobControl>) {
        let total = Self::total_scheduler_threads(jobs);
        let active_pack_ids: Vec<(String, usize)> = jobs
            .iter()
            .filter(|(_, j)| j.job_type == "pack" && !j.is_paused() && !j.is_cancelled())
            .map(|(id, j)| (id.clone(), j.priority().weight()))
            .collect();

        let weight_sum: usize = active_pack_ids.iter().map(|(_, w)| *w).sum();
        if weight_sum == 0 {
            for j in jobs.values() {
                if j.job_type == "pack" {
                    j.allocated_workers.store(1, Ordering::Relaxed);
                }
            }
            return;
        }

        let mut assigned_total = 0usize;
        let mut allocations: Vec<(String, usize, usize)> = active_pack_ids
            .iter()
            .map(|(id, w)| {
                let exact = total.saturating_mul(*w);
                let share = (exact / weight_sum).max(1);
                let rem = exact % weight_sum;
                assigned_total += share;
                (id.clone(), share, rem)
            })
            .collect();

        // Distribute leftover threads to highest-weight / largest-remainder jobs
        if assigned_total < total {
            let mut leftover = total - assigned_total;
            allocations.sort_by(|a, b| b.2.cmp(&a.2));
            let alloc_len = allocations.len();
            let mut idx = 0usize;
            while leftover > 0 && alloc_len > 0 {
                allocations[idx % alloc_len].1 += 1;
                leftover -= 1;
                idx += 1;
            }
        } else if assigned_total > total {
            // Only happens if active_pack_ids.len() > total; clamp gently to 1 min each
            for item in &mut allocations {
                item.1 = item.1.max(1);
            }
        }

        for (id, share, _) in allocations {
            if let Some(j) = jobs.get(&id) {
                let capped = j
                    .max_workers_cap
                    .filter(|&c| c > 0)
                    .map(|c| share.min(c).max(1))
                    .unwrap_or(share);
                j.allocated_workers.store(capped.max(1), Ordering::Relaxed);
            }
        }

        for j in jobs.values() {
            if j.job_type == "pack" && (j.is_paused() || j.is_cancelled()) {
                j.allocated_workers.store(0, Ordering::Relaxed);
            }
        }
    }

    pub fn register_with_options(
        &self,
        job_id: &str,
        job_type: &str,
        priority: JobPriority,
        output_path: Option<String>,
        reserved_bytes: u64,
        max_workers_cap: Option<usize>,
    ) -> Result<JobControl, String> {
        let mut guard = self.jobs.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(ref out) = output_path {
            let norm = normalize_output_conflict_key(out);
            if !norm.is_empty() {
                for existing in guard.values() {
                    if let Some(ref ex_out) = existing.output_path {
                        if normalize_output_conflict_key(ex_out) == norm {
                            return Err(format!(
                                "Output path conflict: another active job ('{}') is already writing to '{}'",
                                existing.job_id, out
                            ));
                        }
                    }
                }
            }
        }

        let ctrl = JobControl {
            job_id: job_id.to_string(),
            job_type: job_type.to_string(),
            cancel: Arc::new(AtomicBool::new(false)),
            paused: Arc::new(AtomicBool::new(false)),
            pause_state: Arc::new((Mutex::new(false), Condvar::new())),
            priority: Arc::new(AtomicU8::new(priority.as_u8())),
            allocated_workers: Arc::new(AtomicUsize::new(1)),
            compression_level: Arc::new(AtomicI32::new(9)),
            compression_policy: Arc::new(AtomicU8::new(CompressionPolicy::SmartProbeAll.as_u8())),
            max_workers_cap: max_workers_cap.filter(|&c| c > 0),
            output_drive: output_path.as_deref().and_then(extract_drive_prefix),
            output_path,
            reserved_bytes,
        };
        guard.insert(job_id.to_string(), ctrl.clone());
        Self::rebalance_locked(&mut guard);
        Ok(ctrl)
    }

    pub fn register(&self, job_id: &str) -> Arc<AtomicBool> {
        let job_type = job_id.split('-').next().unwrap_or("job");
        let ctrl = self
            .register_with_options(job_id, job_type, JobPriority::Normal, None, 0, None)
            .expect("register without output path cannot conflict");
        ctrl.cancel
    }

    pub fn cancel(&self, job_id: &str) -> bool {
        let mut guard = self.jobs.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(ctrl) = guard.get(job_id) {
            ctrl.trigger_cancel();
            Self::rebalance_locked(&mut guard);
            true
        } else {
            false
        }
    }

    pub fn pause(&self, job_id: &str) -> bool {
        let mut guard = self.jobs.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(ctrl) = guard.get(job_id) {
            ctrl.set_paused(true);
            Self::rebalance_locked(&mut guard);
            true
        } else {
            false
        }
    }

    pub fn resume(&self, job_id: &str) -> bool {
        let mut guard = self.jobs.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(ctrl) = guard.get(job_id) {
            ctrl.set_paused(false);
            Self::rebalance_locked(&mut guard);
            true
        } else {
            false
        }
    }

    pub fn is_paused(&self, job_id: &str) -> bool {
        let guard = self.jobs.lock().unwrap_or_else(|p| p.into_inner());
        guard.get(job_id).map(|c| c.is_paused()).unwrap_or(false)
    }

    pub fn set_priority(&self, job_id: &str, priority: JobPriority) -> bool {
        let mut guard = self.jobs.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(ctrl) = guard.get(job_id) {
            ctrl.priority.store(priority.as_u8(), Ordering::SeqCst);
            Self::rebalance_locked(&mut guard);
            true
        } else {
            false
        }
    }

    pub fn set_compression(
        &self,
        job_id: &str,
        level: Option<i32>,
        policy: Option<CompressionPolicy>,
    ) -> bool {
        let guard = self.jobs.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(ctrl) = guard.get(job_id) {
            ctrl.set_compression(level, policy);
            true
        } else {
            false
        }
    }

    pub fn is_cancelled(&self, job_id: &str) -> bool {
        let guard = self.jobs.lock().unwrap_or_else(|p| p.into_inner());
        guard
            .get(job_id)
            .map(|c| c.is_cancelled())
            .unwrap_or(false)
    }

    pub fn finish(&self, job_id: &str) {
        let mut guard = self.jobs.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(ctrl) = guard.remove(job_id) {
            // Wake anything still blocked on pause condvar
            ctrl.set_paused(false);
        }
        Self::rebalance_locked(&mut guard);
    }

    pub fn reserved_bytes_for_drive(&self, drive_prefix: &str, exclude_job_id: Option<&str>) -> u64 {
        let target = extract_drive_prefix(drive_prefix)
            .unwrap_or_else(|| drive_prefix.trim().to_ascii_uppercase());
        let guard = self.jobs.lock().unwrap_or_else(|p| p.into_inner());
        guard
            .values()
            .filter(|j| exclude_job_id != Some(j.job_id.as_str()))
            .filter(|j| j.output_drive.as_deref() == Some(target.as_str()))
            .map(|j| j.reserved_bytes)
            .fold(0u64, |acc, v| acc.saturating_add(v))
    }

    pub fn active_drive_job_count(&self, drive_prefix: &str) -> usize {
        let target = extract_drive_prefix(drive_prefix)
            .unwrap_or_else(|| drive_prefix.trim().to_ascii_uppercase());
        let guard = self.jobs.lock().unwrap_or_else(|p| p.into_inner());
        guard
            .values()
            .filter(|j| j.output_drive.as_deref() == Some(target.as_str()) && !j.is_paused())
            .count()
    }

    pub fn resource_plan(&self) -> ResourcePlanReport {
        let guard = self.jobs.lock().unwrap_or_else(|p| p.into_inner());
        let total_threads = Self::total_scheduler_threads(&guard);
        let mut drive_map: HashMap<String, (u64, usize)> = HashMap::new();
        let mut paused_jobs = 0usize;
        let mut jobs: Vec<JobResourceSnapshot> = guard
            .values()
            .map(|j| {
                let is_p = j.is_paused();
                if is_p {
                    paused_jobs += 1;
                }
                if let Some(ref drv) = j.output_drive {
                    let entry = drive_map.entry(drv.clone()).or_insert((0, 0));
                    entry.0 = entry.0.saturating_add(j.reserved_bytes);
                    entry.1 += 1;
                }
                JobResourceSnapshot {
                    job_id: j.job_id.clone(),
                    job_type: j.job_type.clone(),
                    priority: j.priority(),
                    paused: is_p,
                    allocated_workers: j.allocated_workers.load(Ordering::Relaxed),
                    output_drive: j.output_drive.clone(),
                    reserved_bytes: j.reserved_bytes,
                }
            })
            .collect();
        jobs.sort_by(|a, b| a.job_id.cmp(&b.job_id));
        let mut drive_reservations: Vec<DriveReservationSnapshot> = drive_map
            .into_iter()
            .map(|(drive, (reserved_bytes, active_jobs))| DriveReservationSnapshot {
                drive,
                reserved_bytes,
                active_jobs,
            })
            .collect();
        drive_reservations.sort_by(|a, b| a.drive.cmp(&b.drive));
        ResourcePlanReport {
            total_threads,
            active_jobs: jobs.len().saturating_sub(paused_jobs),
            paused_jobs,
            drive_reservations,
            jobs,
        }
    }

    pub fn active_count(&self) -> usize {
        let guard = self.jobs.lock().unwrap_or_else(|p| p.into_inner());
        guard.len()
    }

    pub fn has_active_jobs(&self) -> bool {
        self.active_count() > 0
    }
}

/// Emits a `clonebox://progress` event to the frontend and synchronizes Windows Taskbar progress.
pub fn emit_job_progress(app: &tauri::AppHandle, event: JobProgressEvent) {
    let pct = event.percent.clamp(0.0, 100.0);
    if event.done {
        if event.error.is_some() {
            crate::desktop::update_taskbar_progress_for_app(app, Some(pct), true);
        } else {
            crate::desktop::update_taskbar_progress_for_app(app, None, false);
        }
    } else {
        crate::desktop::update_taskbar_progress_for_app(app, Some(pct), false);
    }
    let _ = app.emit("clonebox://progress", event);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn job_registry_supports_pause_resume_cancel_while_paused_and_conflicts() {
        let reg = JobRegistry::new();
        let c1 = reg
            .register_with_options(
                "pack-1",
                "pack",
                JobPriority::High,
                Some("D:\\Vault\\Alpha.clonebox".to_string()),
                1000,
                Some(8),
            )
            .expect("register pack-1");
        let c2 = reg
            .register_with_options(
                "pack-2",
                "pack",
                JobPriority::Low,
                Some("D:\\Vault\\Beta.clonebox".to_string()),
                500,
                Some(8),
            )
            .expect("register pack-2");

        // Same output path conflict (even with .exe suffix) must be rejected
        assert!(reg
            .register_with_options(
                "pack-conflict",
                "pack",
                JobPriority::Normal,
                Some("d:/vault/alpha.exe".to_string()),
                200,
                None,
            )
            .is_err());

        // Shared drive reservation sums active jobs
        assert_eq!(reg.reserved_bytes_for_drive("D:\\", None), 1500);
        assert_eq!(reg.reserved_bytes_for_drive("D:", Some("pack-2")), 1000);
        assert_eq!(reg.active_drive_job_count("D:\\"), 2);

        // High priority gets >= Low priority threads
        assert!(c1.allocated_workers() >= c2.allocated_workers());

        // Pausing pack-1 gives pack-1 0 workers and unblocks on cancel-while-paused
        assert!(reg.pause("pack-1"));
        assert!(reg.is_paused("pack-1"));
        assert_eq!(reg.active_drive_job_count("D:\\"), 1);

        let c1_thread = c1.clone();
        let waiter = std::thread::spawn(move || c1_thread.wait_if_paused());
        std::thread::sleep(std::time::Duration::from_millis(25));
        assert!(reg.cancel("pack-1"));
        assert!(!waiter.join().expect("waiter joined"));

        reg.finish("pack-1");
        reg.finish("pack-2");
        assert_eq!(reg.active_count(), 0);
    }

    #[test]
    fn job_registry_set_compression_updates_atomically_and_clamps() {
        let reg = JobRegistry::new();
        let ctrl = reg
            .register_with_options(
                "pack-live-comp",
                "pack",
                JobPriority::Normal,
                None,
                0,
                None,
            )
            .expect("register job");
        assert_eq!(ctrl.compression_level(), 9);
        assert_eq!(ctrl.compression_policy(), CompressionPolicy::SmartProbeAll);

        assert!(reg.set_compression("pack-live-comp", Some(99), Some(CompressionPolicy::FastSkip)));
        assert_eq!(ctrl.compression_level(), 19);
        assert_eq!(ctrl.compression_policy(), CompressionPolicy::FastSkip);

        assert!(reg.set_compression("pack-live-comp", Some(0), None));
        assert_eq!(ctrl.compression_level(), 1);
        assert_eq!(ctrl.compression_policy(), CompressionPolicy::FastSkip);

        assert!(reg.set_compression("pack-live-comp", None, Some(CompressionPolicy::ForceCompressAll)));
        assert_eq!(ctrl.compression_level(), 1);
        assert_eq!(ctrl.compression_policy(), CompressionPolicy::ForceCompressAll);

        assert!(!reg.set_compression("missing-job", Some(3), Some(CompressionPolicy::FastSkip)));
        reg.finish("pack-live-comp");
    }
}
