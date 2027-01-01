export type AppCategory = 'app' | 'dev_stack' | 'portable';
export type SmartAppGroup = 'games' | 'system' | 'dev' | 'media_browsers' | 'apps';
export type RelocationSafety = 'relocatable' | 'relocatable_with_remap' | 'pinned';
export type RestoreMode = 'full' | 'custom' | 'memory_only' | 'cache_merge';
export type ConflictPolicy = 'skip' | 'overwrite_with_backup' | 'merge_newer';
export type MoveStrategy = 'junction' | 'remap';
export type ConfidenceLevel = 'confirmed' | 'probable' | 'possible';

export interface PortabilityWarning {
  code: string;
  severity: string;
  message: string;
}

export type PortabilityTier = 'portable' | 'relocatable_remap' | 'system_bound';

export type SuccessConfidence = 'high' | 'medium' | 'low';

export type PortabilityRecommendation =
  | 'recommended'
  | 'recommended_with_notes'
  | 'not_recommended_raw';

export interface PortabilityVerdict {
  successConfidence: SuccessConfidence;
  successRangeLabel: string;
  recommendation: PortabilityRecommendation;
  willWorkItems: string[];
  limitationsItems: string[];
}

export type ArchiveCleanupMode = 'keep' | 'delete_after_success' | 'streaming_reclaim';

export type BrowserFamily = 'chrome' | 'edge' | 'brave' | 'opera' | 'vivaldi' | 'firefox';

export type BrowserCredentialMode =
  | 'firefox_portable_nss'
  | 'chromium_dpapi_v10'
  | 'chromium_app_bound_v20';

export interface BrowserProfileInfo {
  browser: BrowserFamily;
  browserName: string;
  profileDirName: string;
  displayName: string;
  accountEmail?: string;
  profilePath: string;
  userDataRoot: string;
  memorySizeBytes: number;
  cacheSizeBytes: number;
  cachePaths: string[];
  credentialMode: BrowserCredentialMode;
  hasBookmarks: boolean;
  hasHistory: boolean;
  hasExtensions: boolean;
  hasLogins: boolean;
  hasCookies: boolean;
  isDefault: boolean;
  exportPasswordsUrl: string;
  importPasswordsUrl: string;
}

export interface BrowserDiscoveryResult {
  browser: BrowserFamily;
  browserName: string;
  userDataRoot: string;
  localStatePath?: string;
  credentialMode: BrowserCredentialMode;
  profiles: BrowserProfileInfo[];
  totalMemoryBytes: number;
  totalCacheBytes: number;
  warnings: string[];
}

export interface BrowserPasswordsAttachmentMeta {
  browser: BrowserFamily;
  profileDirName: string;
  relativeArchivePath: string;
  sourceFileName: string;
  encrypted: boolean;
}

export type BrowserProfileVerificationStatus =
  | 'portable_ready'
  | 'same_machine_ready'
  | 'relogin_required'
  | 'missing_profile';

export interface BrowserVerificationResult {
  browser: BrowserFamily;
  browserName: string;
  profileDirName: string;
  displayName: string;
  accountEmail?: string;
  credentialMode: BrowserCredentialMode;
  status: BrowserProfileVerificationStatus;
  bookmarksRestored: boolean;
  extensionsRestored: boolean;
  historyRestored: boolean;
  cookiesPresent: boolean;
  loginsPresent: boolean;
  localStatePresent: boolean;
  messageAr: string;
  messageEn: string;
  actionUrl?: string;
}

export interface RegistryContractValue {
  name: string;
  value: string;
  valueType: string;
}

export type OsContract =
  | { kind: 'com_register'; dllPath: string; arch: string }
  | { kind: 'registry_dual_write'; subkeyPath: string; values: RegistryContractValue[] }
  | {
      kind: 'windows_service_register';
      serviceName: string;
      displayName: string;
      binPath: string;
      dataDir?: string;
      startType?: string;
    }
  | { kind: 'runtime_prereq_check'; runtimeId: string; label: string; requiredFor: string[] };

export interface ContractApplyItemResult {
  contractKind: string;
  target: string;
  success: boolean;
  skipped: boolean;
  message: string;
}

export interface ContractApplyReport {
  applied: number;
  failed: number;
  skipped: number;
  items: ContractApplyItemResult[];
  warnings: string[];
}

export interface SmokeTestCheckResult {
  id: string;
  label: string;
  passed: boolean;
  output: string;
  exitCode?: number;
  repairable: boolean;
}

export type SystemProtectionReason =
  | 'system_component'
  | 'protected_windows_path'
  | 'critical_runtime'
  | 'hardware_driver'
  | 'antivirus_security'
  | 'self_clone_box'
  | 'system_bound_app'
  | 'unsafe_root_path';

export interface AppProtectionVerdict {
  protected: boolean;
  hideFromPurge: boolean;
  blockManualPurge: boolean;
  reasons: SystemProtectionReason[];
  reasonAr?: string;
  reasonEn?: string;
  canLaunchOfficialUninstaller: boolean;
}

export interface SystemRestorePointResult {
  success: boolean;
  description: string;
  statusCode: string;
  messageAr: string;
  messageEn: string;
}

export interface EnvBackupSnapshot {
  id: string;
  filePath: string;
  regFilePath?: string;
  createdAt: string;
  reason: string;
  userVarCount: number;
  systemVarCount: number;
  fileSizeBytes: number;
}

export type EnvDiffKind = 'added' | 'removed' | 'modified';

export interface EnvDiffEntry {
  scope: 'user' | 'system' | string;
  name: string;
  kind: EnvDiffKind;
  currentValue?: string;
  snapshotValue?: string;
}

export interface EnvRestoreResult {
  success: boolean;
  restoredUserVars: number;
  restoredSystemVars: number;
  warnings: string[];
  messageAr: string;
  messageEn: string;
}

export interface PortabilityAssessment {
  warnings: PortabilityWarning[];
  requiresAdmin: boolean;
  hasDpapi: boolean;
  hasServices: boolean;
  hasCom: boolean;
  isUwp: boolean;
  hasDrivers: boolean;
  isMsiBound?: boolean;
  portabilityTier?: PortabilityTier;
  verdict?: PortabilityVerdict;
}

export interface CatalogScanMeta {
  scanTimestamp: string;
  lastScanMs: number;
  fromCache: boolean;
  totalApps: number;
}

export interface CatalogScanResult {
  apps: InstalledApp[];
  meta: CatalogScanMeta;
}

export interface InstalledApp {
  id: string;
  name: string;
  version: string;
  publisher: string;
  installLocation: string;
  displayIcon: string;
  iconBase64?: string;
  uninstallString?: string;
  estimatedSizeBytes: number;
  installDate?: string;
  category: AppCategory;
  registryKey?: string;
  linkedAppIds: string[];
  recipeId?: string;
  appGroup?: SmartAppGroup;
  isRunning?: boolean;
  isCustom?: boolean;
  executablePath?: string;
  protection?: AppProtectionVerdict;
  browserFamily?: BrowserFamily;
}

export interface CustomLayerPath {
  subkey?: string;
  label: string;
  path: string;
  kind: 'memory' | 'cache';
}

export interface CustomAppEntry {
  id: string;
  name: string;
  executablePath?: string;
  installLocation: string;
  publisher: string;
  version: string;
  appGroup: SmartAppGroup;
  steamAppId?: string;
  engineHint?: string;
  iconBase64?: string;
  customMemoryPaths: CustomLayerPath[];
  excludedAutoPaths: string[];
  extraRegistryKeys: string[];
  extraEnvVars: string[];
}

export interface CustomAppProbeResult {
  suggestedApp: CustomAppEntry;
  detectedExes: string[];
  previewFootprint: AppFootprint;
}

export type DroppedPathKind =
  | 'clonebox_package'
  | 'clonebox_installer_folder'
  | 'app_source'
  | 'extra_folder'
  | 'unsupported';

export interface DroppedPathClassification {
  originalPath: string;
  kind: DroppedPathKind;
  resolvedPath: string;
  vaultDirToRegister?: string;
  existingAppId?: string;
  existingAppName?: string;
  probeResult?: CustomAppProbeResult;
  reason?: string;
}

export interface AppFootprintOverride {
  memoryPathEdits: Record<string, string>;
  customPaths: CustomLayerPath[];
  excludedPaths: string[];
}

export interface HeavyDirInfo {
  id: string;
  label: string;
  path: string;
  sizeBytes: number;
  safety: RelocationSafety;
  envVarName?: string;
  description?: string;
  confidence?: ConfidenceLevel;
  reason?: string;
}

export interface EnvVarEntry {
  scope: 'user' | 'system';
  name: string;
  value: string;
  isPathList: boolean;
  matchedTokens: string[];
}

export type DevStackDetectionStatus = 'detected' | 'partial' | 'not_detected';

export interface DevStack {
  id: string;
  recipeId: string;
  name: string;
  description: string;
  detected: boolean;
  detectionStatus?: DevStackDetectionStatus;
  detectionNote?: string;
  version?: string;
  rootPath?: string;
  heavyDirs: HeavyDirInfo[];
  envVars: EnvVarEntry[];
  linkedStackIds: string[];
  iconKey: string;
  isCustom?: boolean;
  portability?: PortabilityAssessment;
}

export interface CustomDevStack {
  id: string;
  name: string;
  description: string;
  rootPath: string;
  heavyDirs: HeavyDirInfo[];
  envVarNames: string[];
  registryKeys: string[];
  linkedStackIds: string[];
  iconKey?: string;
}

export interface MemorySubItem {
  subkey: string;
  label: string;
  path: string;
  sizeBytes: number;
  selectedByDefault: boolean;
  confidence?: ConfidenceLevel;
  reason?: string;
}

export interface RegistryEntry {
  hive: 'HKCU' | 'HKLM';
  keyPath: string;
  valueCount: number;
  tokenizedPath?: string;
  confidence?: ConfidenceLevel;
  reason?: string;
}

export interface ShortcutEntry {
  name: string;
  location: 'desktop' | 'start_menu';
  lnkPath: string;
  targetPath: string;
  arguments?: string;
  iconPath?: string;
}

export interface AppFootprint {
  appId: string;
  appName: string;
  version?: string;
  iconBase64?: string;
  installLocation?: string;
  runtimeSizeBytes: number;
  memoryItems: MemorySubItem[];
  cachePaths: HeavyDirInfo[];
  registryKeys: RegistryEntry[];
  shortcuts: ShortcutEntry[];
  envVars: EnvVarEntry[];
  linkedAppIds: string[];
  totalSizeBytes: number;
  relocationItems: HeavyDirInfo[];
  portability?: PortabilityAssessment;
}

export interface AppLayerSelection {
  includeRuntime: boolean;
  includeCache: boolean;
  includeRegistry: boolean;
  includeShortcuts: boolean;
  selectedMemorySubkeys?: string[];
}

export type PackOutputMode =
  | 'clonebox_only'
  | 'exe_only'
  | 'both'
  | 'installer_folder';

export type CompressionPolicy = 'fast_skip' | 'smart_probe_all' | 'force_compress_all';
export type ComputeBackend = 'cpu' | 'gpu' | 'hybrid';
export type JobPriority = 'low' | 'normal' | 'high';

export interface ComputeBackendStatus {
  gpuAvailable: boolean;
  adapterName?: string;
  backendName: string;
  vramMb: number;
  fallbackReason?: string;
  logicalCores: number;
  supportedBackends: ComputeBackend[];
}

export interface DriveReservationSnapshot {
  drive: string;
  reservedBytes: number;
  activeJobs: number;
}

export interface JobResourceSnapshot {
  jobId: string;
  jobType: string;
  priority: JobPriority;
  paused: boolean;
  allocatedWorkers: number;
  outputDrive?: string;
  reservedBytes: number;
}

export interface ResourcePlanReport {
  totalThreads: number;
  activeJobs: number;
  pausedJobs: number;
  driveReservations: DriveReservationSnapshot[];
  jobs: JobResourceSnapshot[];
}

export type PostPackCleanupMode = 'none' | 'packed_only' | 'runtime_only' | 'full_purge';

export interface PostPackCleanupReport {
  mode: PostPackCleanupMode;
  verifiedBeforeDelete: boolean;
  executed: boolean;
  deletedPaths: string[];
  deletedRegistryKeys: string[];
  freedBytes: number;
  skippedOrProtected: string[];
  error?: string;
}

export interface PackConfig {
  packageName: string;
  outputPath: string;
  appIds: string[];
  extraPaths: string[];
  extraRegistryKeys: string[];
  extraEnvVars: string[];
  includeRuntime: boolean;
  selectedMemorySubkeys: Record<string, string[]>;
  includeCache: boolean;
  includeLinkedComponents: boolean;
  compressionLevel: number;
  password?: string;
  exportSfxExe: boolean;
  outputMode?: PackOutputMode;
  exclusionGlobs: string[];
  includeRuntimeSnapshot: boolean;
  footprintOverrides?: Record<string, AppFootprintOverride>;
  appLayerSelections?: Record<string, AppLayerSelection>;
  turboMode?: boolean;
  createSystemRestorePoint?: boolean;
  backupEnvBeforePack?: boolean;
  browserPasswordCsvPaths?: Record<string, string>;
  sfxIconBase64?: string;
  compressionPolicy?: CompressionPolicy;
  computeBackend?: ComputeBackend;
  priority?: JobPriority;
  maxWorkers?: number;
  jobId?: string;
  postPackCleanupMode?: PostPackCleanupMode;
}

export interface PackResult {
  packagePath: string;
  sfxPath?: string;
  installerDirPath?: string | null;
  totalUncompressedBytes: number;
  totalCompressedBytes: number;
  outputFileBytes?: number;
  sfxFileBytes?: number;
  oversizeSfxRerouted?: boolean;
  compressionRatio: number;
  blockCount: number;
  durationMs: number;
  encrypted: boolean;
  skippedLockedFiles?: string[];
  cleanupReport?: PostPackCleanupReport;
}

export type PackageLayerType =
  | 'runtime'
  | 'memory'
  | 'cache'
  | 'registry'
  | 'env'
  | 'shortcuts'
  | 'icon'
  | 'manifest';

export interface PackageBlockInfo {
  key: string;
  appId: string;
  layer: PackageLayerType;
  subkey?: string;
  offset: number;
  compressedSize: number;
  uncompressedSize: number;
  blake3: string;
  encrypted: boolean;
  nonceId?: number;
}

export interface PackageAppSummary {
  id: string;
  name: string;
  version?: string;
  iconBase64?: string;
  recipeId?: string;
  linkedAppIds: string[];
  originalInstallLocation?: string;
  memoryPaths?: MemorySubItem[];
  isStoreApp?: boolean;
  packageFamilyName?: string;
  wingetHint?: string;
  storeProductId?: string;
}

export interface RuntimeSnapshot {
  wingetJson?: string;
  npmGlobals?: string[];
  pipFreeze?: string[];
}

export interface PackageManifest {
  formatVersion: number;
  packageName: string;
  createdAt: string;
  machineName: string;
  osArch: string;
  appIds: string[];
  apps: PackageAppSummary[];
  heavyDirs: HeavyDirInfo[];
  envVars: EnvVarEntry[];
  dependencyOrder: string[];
  runtimeSnapshot?: RuntimeSnapshot;
  osContracts?: OsContract[];
  browserProfiles?: BrowserProfileInfo[];
  sourceMachineFingerprint?: string;
  vsconfigJson?: string;
}

export interface PackageInspection {
  path: string;
  fileSizeBytes: number;
  encrypted: boolean;
  requiresPassword: boolean;
  oversizeSfx?: boolean;
  manifest?: PackageManifest;
  blocks: PackageBlockInfo[];
}

export interface LockingProcessInfo {
  pid: number;
  name: string;
  exePath: string;
  lockedPaths: string[];
  isCritical?: boolean;
  canTerminate?: boolean;
}

export interface ConflictItem {
  pathOrKey: string;
  kind: 'file' | 'registry' | 'env';
  reason: string;
}

export interface DriveCheck {
  drive: string;
  requiredBytes: number;
  freeBytes: number;
  sufficient: boolean;
}

export interface RuntimeCheck {
  name: string;
  installed: boolean;
  version?: string;
}

export type VersionComparison = 'newer' | 'same' | 'older' | 'unknown';
export type UpgradeSafetyTier = 'safe_portable' | 'system_managed_warning';

export interface ExistingAppStatus {
  appId: string;
  appName: string;
  alreadyInstalled: boolean;
  installedVersion?: string;
  installLocation?: string;
  isRunning: boolean;
  isStoreApp?: boolean;
  packageFamilyName?: string;
  wingetHint?: string;
  storeProductId?: string;
  packageVersion?: string;
  versionComparison?: VersionComparison;
  upgradeSafety?: UpgradeSafetyTier;
}

export interface StoreInstallLogEvent {
  appId: string;
  line: string;
  stream: string;
  done: boolean;
  success?: boolean;
  exitCode?: number;
}

export interface StoreInstallResult {
  appId: string;
  success: boolean;
  exitCode?: number;
  commandPreview: string;
  output: string;
  error?: string;
}

export interface PreflightReport {
  osArch: string;
  targetArch: string;
  archCompatible: boolean;
  requiresAdmin: boolean;
  isAdmin: boolean;
  driveChecks: DriveCheck[];
  runtimes: RuntimeCheck[];
  lockingProcesses: LockingProcessInfo[];
  conflicts: ConflictItem[];
  warnings: string[];
  canProceed: boolean;
  existingApps?: ExistingAppStatus[];
  supportsSparseReclaim?: boolean;
  sparseReclaimReason?: string;
  streamingPeakRequiredBytes?: number;
  streamingSavingsBytes?: number;
}

export interface RestoreConfig {
  packagePath: string;
  password?: string;
  mode: RestoreMode;
  selectedAppIds: string[];
  includeRuntime: boolean;
  selectedMemorySubkeys: Record<string, string[]>;
  includeCache: boolean;
  heavyDirOverrides: Record<string, string>;
  installRootOverrides: Record<string, string>;
  memoryDirOverrides?: Record<string, string>;
  linkRelocatedPaths?: boolean;
  conflictPolicy: ConflictPolicy;
  updateEnv: boolean;
  rebuildShortcuts: boolean;
  runHealthChecks: boolean;
  appLayerSelections?: Record<string, AppLayerSelection>;
  turboMode?: boolean;
  archiveCleanupMode?: ArchiveCleanupMode;
  createSystemRestorePoint?: boolean;
  backupEnvBeforeRestore?: boolean;
  applyOsContracts?: boolean;
}

export interface HealthCheckItem {
  label: string;
  command: string;
  args: string[];
}

export interface HealthCheckResult {
  label: string;
  command: string;
  passed: boolean;
  output: string;
  exitCode?: number;
}

export interface RestoredDllDiagnostic {
  appId: string;
  executablePath: string;
  missingDlls: string[];
  suggestedRuntime?: string;
}

export interface RestoreResult {
  success: boolean;
  restoredFilesCount: number;
  restoredRegistryCount: number;
  updatedEnvCount: number;
  createdJunctionsCount?: number;
  junctionWarnings?: string[];
  rolledBack: boolean;
  rollbackMessage?: string;
  error?: string;
  durationMs: number;
  healthChecks: HealthCheckResult[];
  dllDiagnostics?: RestoredDllDiagnostic[];
  archiveDeleted?: boolean;
  reclaimedBytes?: number;
  contractReport?: ContractApplyReport;
  smokeTests?: SmokeTestCheckResult[];
  browserVerifications?: BrowserVerificationResult[];
  envBackupId?: string;
  restorePointStatus?: SystemRestorePointResult;
}

export interface VerifyBlockResult {
  key: string;
  expectedBlake3: string;
  actualBlake3?: string;
  passed: boolean;
  error?: string;
}

export interface VerifyPackageResult {
  packagePath: string;
  valid: boolean;
  checkedBlocks: number;
  failedBlocks: VerifyBlockResult[];
  durationMs: number;
}

export interface MoveLocalConfig {
  appId?: string;
  sourcePath: string;
  targetPath: string;
  strategy: MoveStrategy;
  registryKeys: string[];
  envVarNames: string[];
}

export interface MoveLocalResult {
  success: boolean;
  sourcePath: string;
  targetPath: string;
  strategy: MoveStrategy;
  movedBytes: number;
  filesMoved: number;
  rolledBack: boolean;
  error?: string;
  durationMs: number;
}

export interface PurgeConfig {
  appId: string;
  installLocation?: string;
  memoryPaths: string[];
  cachePaths: string[];
  registryKeys: string[];
  envVarNames: string[];
  createBackupSnapshot: boolean;
  backupOutputDir?: string;
  useVaultBackup?: boolean;
}

export interface BatchPurgeConfig {
  apps: PurgeConfig[];
  singleArchivePath?: string;
  backupOutputDir?: string;
  createBackupSnapshot?: boolean;
}

export interface BatchPurgeAppResult {
  appId: string;
  success: boolean;
  removedPaths: string[];
  removedRegistryKeys: string[];
  freedBytes: number;
  error?: string;
}

export interface BatchPurgeResult {
  success: boolean;
  results: BatchPurgeAppResult[];
  totalFreedBytes: number;
  backupPath?: string;
  error?: string;
}

export interface EditPackageConfig {
  packagePath: string;
  outputPath?: string;
  password?: string;
  newPassword?: string;
  compressionLevel?: number;
  outputMode?: PackOutputMode;
  removeAppIds?: string[];
  removeBlockKeys?: string[];
  addAppIds?: string[];
  appLayerSelections?: Record<string, AppLayerSelection>;
  footprintOverrides?: Record<string, AppFootprintOverride>;
  extraPaths?: string[];
  extraRegistryKeys?: string[];
  extraEnvVars?: string[];
  exclusionGlobs?: string[];
  includeLinkedComponents?: boolean;
}

export interface EditPackageResult {
  packagePath: string;
  sfxPath?: string;
  blocksCopiedRaw: number;
  blocksRecompressed: number;
  blocksAdded: number;
  blocksRemoved: number;
  totalUncompressedBytes: number;
  totalCompressedBytes: number;
  outputFileBytes: number;
  durationMs: number;
  encrypted: boolean;
}

export interface PurgeResult {
  success: boolean;
  removedPaths: string[];
  removedRegistryKeys: string[];
  freedBytes: number;
  backupPath?: string;
  error?: string;
}

export interface VaultPackageSummary {
  path: string;
  fileName: string;
  packageName: string;
  fileSizeBytes: number;
  createdAt: string;
  encrypted: boolean;
  appCount: number;
  appNames: string[];
  totalLayerCount: number;
  hasSfxSibling: boolean;
  isStandaloneSfx?: boolean;
  oversizeSfx?: boolean;
  isInstallerFolder?: boolean;
  iconBase64?: string;
  appIcons?: (string | null)[];
}

export type ActivityAction =
  | 'pack'
  | 'restore'
  | 'cache_merge'
  | 'verify'
  | 'move'
  | 'purge'
  | 'sfx';

export interface ActivityLogEntry {
  id: string;
  timestamp: string;
  action: ActivityAction;
  title: string;
  status: 'success' | 'failed' | 'cancelled';
  details: string;
  bytesProcessed: number;
  durationMs: number;
}

export interface DriveInfo {
  letter: string;
  label: string;
  fileSystem: string;
  totalBytes: number;
  freeBytes: number;
}

export interface AppSettings {
  vaultDir: string;
  extraVaultDirs: string[];
  defaultCompressionLevel: number;
  closeToTray: boolean;
  enableNotifications: boolean;
  customExclusionGlobs: string[];
  customDevStacks?: CustomDevStack[];
  customApps?: CustomAppEntry[];
  appPathOverrides?: Record<string, AppFootprintOverride>;
  autoCheckUpdates?: boolean;
  updateCheckIntervalMinutes?: number;
  lastUpdateCheckAt?: string;
  skippedUpdateVersion?: string;
  defaultCompressionPolicy?: CompressionPolicy;
  defaultComputeBackend?: ComputeBackend;
  maxWorkers?: number;
}

export interface UpdateAssetInfo {
  name: string;
  downloadUrl: string;
  sizeBytes: number;
  sha256Digest?: string;
  contentType?: string;
}

export interface UpdateCheckResult {
  checkedAt: string;
  currentVersion: string;
  latestVersion: string;
  updateAvailable: boolean;
  releaseName: string;
  releaseUrl: string;
  releaseNotes: string;
  publishedAt?: string;
  preferredAsset?: UpdateAssetInfo;
  assets: UpdateAssetInfo[];
  error?: string;
}

export interface UpdateDownloadResult {
  filePath: string;
  sizeBytes: number;
  verifiedSha256: boolean;
  sha256Actual: string;
  launched: boolean;
}

export interface JobProgressEvent {
  jobId: string;
  jobType: string;
  stage: string;
  currentBlock?: string;
  currentItem?: string;
  percent: number;
  processedBytes: number;
  compressedBytes?: number;
  totalBytes: number;
  speedMbps: number;
  compressionRatio?: number;
  etaSeconds?: number;
  done: boolean;
  cancelled: boolean;
  error?: string;
  paused?: boolean;
  priority?: JobPriority;
  allocatedWorkers?: number;
  computeBackend?: string;
  compressionPolicy?: string;
  compressionLevel?: number;
  packageName?: string;
}

export interface SfxBootstrapInfo {
  packagePath: string;
  packageName?: string;
  encrypted?: boolean;
}

export interface UacRestoreWizardResumeState {
  packagePath: string;
  packagePassword?: string;
  currentStep: 1 | 2 | 3 | 4;
  mode: RestoreMode;
  selectedAppIds: string[];
  includeRuntime: boolean;
  includeCache: boolean;
  selectedMemorySubkeys: Record<string, string[]>;
  heavyDirOverrides: Record<string, string>;
  installRootOverrides: Record<string, string>;
  memoryDirOverrides: Record<string, string>;
  linkRelocatedPaths: boolean;
  conflictPolicy: ConflictPolicy;
  updateEnv: boolean;
  rebuildShortcuts: boolean;
  autoRunPreflight?: boolean;
  appLayerSelections?: Record<string, AppLayerSelection>;
  archiveCleanupMode?: ArchiveCleanupMode;
  createSystemRestorePoint?: boolean;
  backupEnvBeforeRestore?: boolean;
}

export interface UacPackWizardResumeState {
  currentStep: 1 | 2 | 3 | 4;
  selectedAppIds: string[];
  includeLinkedComponents: boolean;
  extraPaths: string[];
  extraRegistryKeys: string[];
  extraEnvVars: string[];
  includeRuntime: boolean;
  includeCache: boolean;
  includeRuntimeSnapshot: boolean;
  selectedMemorySubkeys: Record<string, string[]>;
  appLayerSelections: Record<string, AppLayerSelection>;
  exclusionGlobs: string[];
  footprintOverrides: Record<string, AppFootprintOverride>;
  packageName: string;
  outputPath: string;
  compressionLevel: number;
  turboMode: boolean;
  createSystemRestorePoint: boolean;
  backupEnvBeforePack: boolean;
  browserPasswordCsvPaths: Record<string, string>;
  outputMode: PackOutputMode;
  compressionPolicy?: CompressionPolicy;
  computeBackend?: ComputeBackend;
  priority?: JobPriority;
}

export interface UacExplorerResumeState {
  activeTab: 'apps' | 'stacks';
  searchQuery: string;
  categoryFilter: 'all' | AppCategory;
  smartFilter: string;
  stackFilter: 'all' | 'detected' | 'partial' | 'not_detected';
  sortOption: 'name_asc' | 'name_desc' | 'size_desc' | 'size_asc';
  selectedIds: string[];
}

export interface UpdateDownloadProgressEvent {
  assetName: string;
  stage: 'connecting' | 'downloading' | 'verifying' | 'done' | 'failed' | 'cancelled';
  downloadedBytes: number;
  totalBytes: number;
  percent: number; // 0..=100 or -1 when totalBytes == 0
  speedMbps: number;
  done: boolean;
  error?: string;
}

export interface VsInstallerInstance {
  installationPath: string;
  displayName: string;
  installationVersion: string;
}

export interface VsInstallerStatus {
  installed: boolean;
  installerPath?: string;
  instances: VsInstallerInstance[];
}

export interface VsConfigApplyResult {
  launched: boolean;
  installerPath: string;
  vsconfigPath: string;
  commandPreview: string;
  error?: string;
}

export interface WslDistroInfo {
  name: string;
  state: string;
  version: number;
  isDefault: boolean;
  isDockerInternal: boolean;
}

export interface WslStatusResult {
  available: boolean;
  distros: WslDistroInfo[];
  error?: string;
}

export interface WslOpResult {
  success: boolean;
  distroName: string;
  outputPath?: string;
  sizeBytes?: number;
  error?: string;
}

export interface LanShareStatus {
  active: boolean;
  fileName?: string;
  packageName?: string;
  sizeBytes: number;
  sha256?: string;
  port?: number;
  pin?: string;
  localIps: string[];
  expiresAt?: string;
  failedAttempts: number;
  lockedOut: boolean;
}

export interface LanShareManifest {
  fileName: string;
  packageName: string;
  sizeBytes: number;
  sha256: string;
  expiresAt: string;
}

export interface LanTransferProgressEvent {
  direction: 'send' | 'receive';
  fileName: string;
  transferredBytes: number;
  totalBytes: number;
  percent: number;
  speedMbps: number;
  stage: 'connecting' | 'transferring' | 'verifying' | 'done' | 'failed' | 'cancelled';
  done: boolean;
  error?: string;
}

export interface UacResumeState {
  route?: string;
  scrollTop?: number;
  moverTab?: 'mover' | 'purge' | 'logs';
  restoreWizard?: UacRestoreWizardResumeState;
  packWizard?: UacPackWizardResumeState;
  explorerState?: UacExplorerResumeState;
}

export interface UacStatus {
  isAdmin: boolean;
}

export interface FileAssociationStatus {
  enabled: boolean;
  registeredCommand?: string;
}

export interface CompressionTierEstimate {
  tier: 'fast' | 'balanced' | 'ultra';
  level: number;
  estimatedOutputBytes: number;
  estimatedMinBytes?: number;
  estimatedMaxBytes?: number;
  savingsPercent: number;
  estimatedSeconds: number;
  throughputMbps: number;
  codecLabel?: string;
}

export interface CompressionEstimateReport {
  cpuName: string;
  logicalCores: number;
  cpuMhz: number;
  benchmarkRan: boolean;
  selected: CompressionTierEstimate;
  presets: CompressionTierEstimate[];
  compressionPolicy?: CompressionPolicy;
  computeBackend?: ComputeBackend;
  basis?: 'sampled' | 'heuristic';
  sampledFiles?: number;
  sampledBytes?: number;
  incompressibleShare?: number;
  gpuAvailable?: boolean;
  gpuAdapterName?: string;
  gpuBackendUsed?: string;
}
