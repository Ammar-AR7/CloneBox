use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tauri::Emitter;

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
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompressionTierEstimate {
    pub tier: String, // "fast" | "balanced" | "ultra"
    pub level: u32,
    pub estimated_output_bytes: u64,
    pub savings_percent: u32,
    pub estimated_seconds: u64,
    pub throughput_mbps: f64,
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

/// Shared cancellation registry for long-running pack/restore/move/verify jobs.
#[derive(Clone, Default)]
pub struct JobRegistry {
    jobs: Arc<Mutex<HashMap<String, Arc<AtomicBool>>>>,
}

impl JobRegistry {
    pub fn new() -> Self {
        Self {
            jobs: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub fn register(&self, job_id: &str) -> Arc<AtomicBool> {
        let flag = Arc::new(AtomicBool::new(false));
        let mut guard = match self.jobs.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        guard.insert(job_id.to_string(), flag.clone());
        flag
    }

    pub fn cancel(&self, job_id: &str) -> bool {
        let guard = match self.jobs.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        if let Some(flag) = guard.get(job_id) {
            flag.store(true, Ordering::SeqCst);
            true
        } else {
            false
        }
    }

    pub fn is_cancelled(&self, job_id: &str) -> bool {
        let guard = match self.jobs.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        guard
            .get(job_id)
            .map(|f| f.load(Ordering::SeqCst))
            .unwrap_or(false)
    }

    pub fn finish(&self, job_id: &str) {
        let mut guard = match self.jobs.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        guard.remove(job_id);
    }

    pub fn active_count(&self) -> usize {
        let guard = match self.jobs.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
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
