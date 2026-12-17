export type AppCategory = 'app' | 'dev_stack' | 'portable';
export type SmartAppGroup = 'games' | 'system' | 'dev' | 'media_browsers' | 'apps';
export type RelocationSafety = 'relocatable' | 'relocatable_with_remap' | 'pinned';
export type RestoreMode = 'full' | 'custom' | 'memory_only' | 'cache_merge';
export type ConflictPolicy = 'skip' | 'overwrite_with_backup' | 'merge_newer';
export type MoveStrategy = 'junction' | 'remap';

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
}

export interface EnvVarEntry {
  scope: 'user' | 'system';
  name: string;
  value: string;
  isPathList: boolean;
  matchedTokens: string[];
}

export interface DevStack {
  id: string;
  recipeId: string;
  name: string;
  description: string;
  detected: boolean;
  version?: string;
  rootPath?: string;
  heavyDirs: HeavyDirInfo[];
  envVars: EnvVarEntry[];
  linkedStackIds: string[];
  iconKey: string;
  isCustom?: boolean;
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
}

export interface RegistryEntry {
  hive: 'HKCU' | 'HKLM';
  keyPath: string;
  valueCount: number;
  tokenizedPath?: string;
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
}

export interface AppLayerSelection {
  includeRuntime: boolean;
  includeCache: boolean;
  includeRegistry: boolean;
  includeShortcuts: boolean;
  selectedMemorySubkeys?: string[];
}

export type PackOutputMode = 'clonebox_only' | 'exe_only' | 'both';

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
}

export interface PackResult {
  packagePath: string;
  sfxPath?: string;
  totalUncompressedBytes: number;
  totalCompressedBytes: number;
  outputFileBytes?: number;
  sfxFileBytes?: number;
  compressionRatio: number;
  blockCount: number;
  durationMs: number;
  encrypted: boolean;
  skippedLockedFiles?: string[];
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
}

export interface PackageInspection {
  path: string;
  fileSizeBytes: number;
  encrypted: boolean;
  requiresPassword: boolean;
  manifest?: PackageManifest;
  blocks: PackageBlockInfo[];
}

export interface LockingProcessInfo {
  pid: number;
  name: string;
  exePath: string;
  lockedPaths: string[];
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

export interface ExistingAppStatus {
  appId: string;
  appName: string;
  alreadyInstalled: boolean;
  installedVersion?: string;
  installLocation?: string;
  isRunning: boolean;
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
}

export interface UacResumeState {
  route?: string;
  moverTab?: 'mover' | 'purge' | 'logs';
  restoreWizard?: UacRestoreWizardResumeState;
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
  savingsPercent: number;
  estimatedSeconds: number;
  throughputMbps: number;
}

export interface CompressionEstimateReport {
  cpuName: string;
  logicalCores: number;
  cpuMhz: number;
  benchmarkRan: boolean;
  selected: CompressionTierEstimate;
  presets: CompressionTierEstimate[];
}
