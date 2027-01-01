import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import type {
  ActivityLogEntry,
  AppFootprint,
  AppFootprintOverride,
  AppSettings,
  BatchPurgeConfig,
  BatchPurgeResult,
  BrowserDiscoveryResult,
  CatalogScanResult,
  CompressionEstimateReport,
  CompressionPolicy,
  ComputeBackend,
  ComputeBackendStatus,
  ContractApplyReport,
  CustomAppEntry,
  CustomAppProbeResult,
  CustomDevStack,
  DevStack,
  DriveInfo,
  DroppedPathClassification,
  EditPackageConfig,
  EditPackageResult,
  EnvBackupSnapshot,
  EnvDiffEntry,
  EnvRestoreResult,
  FileAssociationStatus,
  HealthCheckItem,
  HealthCheckResult,
  InstalledApp,
  JobPriority,
  JobProgressEvent,
  LockingProcessInfo,
  MoveLocalConfig,
  MoveLocalResult,
  OsContract,
  PackConfig,
  PackResult,
  PackageInspection,
  PreflightReport,
  PurgeConfig,
  PurgeResult,
  ResourcePlanReport,
  RestoreConfig,
  RestoreResult,
  SfxBootstrapInfo,
  StoreInstallLogEvent,
  StoreInstallResult,
  SystemRestorePointResult,
  UacResumeState,
  UacStatus,
  UpdateAssetInfo,
  UpdateCheckResult,
  UpdateDownloadProgressEvent,
  UpdateDownloadResult,
  VsConfigApplyResult,
  VsInstallerStatus,
  WslOpResult,
  WslStatusResult,
  LanShareManifest,
  LanShareStatus,
  LanTransferProgressEvent,
  VaultPackageSummary,
  VerifyPackageResult,
} from '@/types/clonebox';

export function isTauriRuntime(): boolean {
  if (typeof window === 'undefined') return false;
  const win = window as unknown as {
    __TAURI__?: unknown;
    __TAURI_INTERNALS__?: unknown;
  };
  return Boolean(win.__TAURI_INTERNALS__ || win.__TAURI__);
}

async function safeInvoke<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  if (!isTauriRuntime()) {
    throw new Error(`Tauri IPC "${command}" is only available inside the CloneBox desktop runtime.`);
  }
  return invoke<T>(command, args);
}

async function safeListen<T>(
  eventName: string,
  handler: (payload: T) => void
): Promise<() => void> {
  if (!isTauriRuntime()) {
    return () => {};
  }
  try {
    const unlisten: UnlistenFn = await listen<T>(eventName, (event) => {
      handler(event.payload);
    });
    return () => {
      try {
        unlisten();
      } catch {
        // Ignore cleanup errors
      }
    };
  } catch {
    return () => {};
  }
}

export const cloneboxApi = {
  // Discovery & Footprint
  scanInstalledApps: (): Promise<InstalledApp[]> =>
    safeInvoke<InstalledApp[]>('scan_installed_apps'),

  scanInstalledAppsWithOptions: (params?: { forceRefresh?: boolean }): Promise<CatalogScanResult> =>
    safeInvoke<CatalogScanResult>('scan_installed_apps_with_options', {
      forceRefresh: params?.forceRefresh ?? false,
    }),

  scanDevStacks: (): Promise<DevStack[]> =>
    safeInvoke<DevStack[]>('scan_dev_stacks'),

  inspectAppFootprint: (params: { appIds: string[] }): Promise<AppFootprint[]> =>
    safeInvoke<AppFootprint[]>('inspect_app_footprint', params),

  inspectAppFootprintWithOptions: (params: {
    appIds: string[];
    forceRefresh?: boolean;
  }): Promise<AppFootprint[]> =>
    safeInvoke<AppFootprint[]>('inspect_app_footprint_with_options', {
      appIds: params.appIds,
      forceRefresh: params.forceRefresh ?? false,
    }),

  invalidateDiscoveryCache: (): Promise<void> =>
    safeInvoke<void>('invalidate_discovery_cache'),

  addCustomDevStack: (params: { stack: CustomDevStack }): Promise<DevStack[]> =>
    safeInvoke<DevStack[]>('add_custom_dev_stack', params),

  removeCustomDevStack: (params: { id: string }): Promise<DevStack[]> =>
    safeInvoke<DevStack[]>('remove_custom_dev_stack', params),

  probeCustomAppSource: (params: { path: string }): Promise<CustomAppProbeResult> =>
    safeInvoke<CustomAppProbeResult>('probe_custom_app_source', params),

  addCustomApp: (params: { app: CustomAppEntry }): Promise<InstalledApp[]> =>
    safeInvoke<InstalledApp[]>('add_custom_app', params),

  removeCustomApp: (params: { id: string }): Promise<InstalledApp[]> =>
    safeInvoke<InstalledApp[]>('remove_custom_app', params),

  saveAppPathOverride: (params: {
    appId: string;
    overrideConfig: AppFootprintOverride;
  }): Promise<AppFootprint> =>
    safeInvoke<AppFootprint>('save_app_path_override', params),

  measurePathSize: (params: { path: string }): Promise<number> =>
    safeInvoke<number>('measure_path_size', params),

  classifyDroppedPaths: (params: { paths: string[] }): Promise<DroppedPathClassification[]> =>
    safeInvoke<DroppedPathClassification[]>('classify_dropped_paths', params),

  // Packaging & Verification
  packBundle: (params: { config: PackConfig }): Promise<PackResult> =>
    safeInvoke<PackResult>('pack_bundle', params),

  estimateCompressionProfile: (params: {
    totalBytes: number;
    runtimeBytes?: number;
    memoryBytes?: number;
    cacheBytes?: number;
    level: number;
    encrypted: boolean;
    exportSfx?: boolean;
    compressionPolicy?: CompressionPolicy;
    computeBackend?: ComputeBackend;
    appIds?: string[];
    extraPaths?: string[];
    targetPaths?: string[];
    includeRuntime?: boolean;
    includeCache?: boolean;
    exclusionGlobs?: string[];
  }): Promise<CompressionEstimateReport> =>
    safeInvoke<CompressionEstimateReport>('estimate_compression_profile', params),

  inspectPackage: (params: { path: string; password?: string }): Promise<PackageInspection> =>
    safeInvoke<PackageInspection>('inspect_package', params),

  verifyPackageIntegrity: (params: {
    path: string;
    password?: string;
  }): Promise<VerifyPackageResult> =>
    safeInvoke<VerifyPackageResult>('verify_package_integrity', params),

  exportSfxExe: (params: { packagePath: string; outputExePath: string }): Promise<string> =>
    safeInvoke<string>('export_sfx_exe', params),

  convertPackageToInstallerFolder: (params: {
    packagePath: string;
    outputDir?: string;
  }): Promise<PackResult> =>
    safeInvoke<PackResult>('convert_package_to_installer_folder', params),

  editPackageBundle: (params: { config: EditPackageConfig }): Promise<EditPackageResult> =>
    safeInvoke<EditPackageResult>('edit_package_bundle', params),

  // Restoration & Health Checks
  preflightRestore: (params: { config: RestoreConfig }): Promise<PreflightReport> =>
    safeInvoke<PreflightReport>('preflight_restore', params),

  restoreBundle: (params: { config: RestoreConfig }): Promise<RestoreResult> =>
    safeInvoke<RestoreResult>('restore_bundle', params),

  healthCheckStack: (params: { checks: HealthCheckItem[] }): Promise<HealthCheckResult[]> =>
    safeInvoke<HealthCheckResult[]>('health_check_stack', params),

  cancelJob: (params: { jobId: string }): Promise<boolean> =>
    safeInvoke<boolean>('cancel_job', params),

  pauseJob: (params: { jobId: string }): Promise<boolean> =>
    safeInvoke<boolean>('pause_job', params),

  resumeJob: (params: { jobId: string }): Promise<boolean> =>
    safeInvoke<boolean>('resume_job', params),

  setJobPriority: (params: { jobId: string; priority: JobPriority }): Promise<boolean> =>
    safeInvoke<boolean>('set_job_priority', params),

  setJobCompression: (params: {
    jobId: string;
    compressionLevel?: number;
    compressionPolicy?: CompressionPolicy;
  }): Promise<boolean> =>
    safeInvoke<boolean>('set_job_compression', params),

  detectComputeBackends: (): Promise<ComputeBackendStatus> =>
    safeInvoke<ComputeBackendStatus>('detect_compute_backends'),

  getActiveResourcePlan: (): Promise<ResourcePlanReport> =>
    safeInvoke<ResourcePlanReport>('get_active_resource_plan'),

  // Local Drive Mover & Purge
  moveLocalApp: (params: { config: MoveLocalConfig }): Promise<MoveLocalResult> =>
    safeInvoke<MoveLocalResult>('move_local_app', params),

  purgeApp: (params: { config: PurgeConfig }): Promise<PurgeResult> =>
    safeInvoke<PurgeResult>('purge_app', params),

  purgeAppsBatch: (params: { config: BatchPurgeConfig }): Promise<BatchPurgeResult> =>
    safeInvoke<BatchPurgeResult>('purge_apps_batch', params),

  // Process Guard
  checkLockingProcesses: (params: { paths: string[] }): Promise<LockingProcessInfo[]> =>
    safeInvoke<LockingProcessInfo[]>('check_locking_processes', params),

  terminateProcesses: (params: { pids: number[] }): Promise<number[]> =>
    safeInvoke<number[]>('terminate_processes', params),

  // Vault & Activity Logs
  listVaultPackages: (): Promise<VaultPackageSummary[]> =>
    safeInvoke<VaultPackageSummary[]>('list_vault_packages'),

  deleteVaultPackage: (params: { path: string }): Promise<boolean> =>
    safeInvoke<boolean>('delete_vault_package', params),

  getActivityLogs: (): Promise<ActivityLogEntry[]> =>
    safeInvoke<ActivityLogEntry[]>('get_activity_logs'),

  exportActivityLogs: (params: { format: 'json' | 'csv'; targetPath: string }): Promise<string> =>
    safeInvoke<string>('export_activity_logs', params),

  // Settings & System Integration
  getAppSettings: (): Promise<AppSettings> =>
    safeInvoke<AppSettings>('get_app_settings'),

  saveAppSettings: (params: { settings: AppSettings }): Promise<AppSettings> =>
    safeInvoke<AppSettings>('save_app_settings', params),

  registerVaultDir: (params: { dirPath: string }): Promise<AppSettings> =>
    safeInvoke<AppSettings>('register_vault_dir', { dirPath: params.dirPath }),

  getSystemDrives: (): Promise<DriveInfo[]> =>
    safeInvoke<DriveInfo[]>('get_system_drives'),

  getUacStatus: (): Promise<UacStatus> =>
    safeInvoke<UacStatus>('get_uac_status'),

  restartAsAdmin: (params?: {
    args?: string[];
    force?: boolean;
    resumeState?: UacResumeState;
  }): Promise<void> =>
    safeInvoke<void>('restart_as_admin', {
      args: params?.args ?? [],
      ...(params?.force !== undefined ? { force: params.force } : {}),
      ...(params?.resumeState !== undefined ? { resumeState: params.resumeState } : {}),
    }),

  getUacResumeState: (): Promise<UacResumeState | null> =>
    safeInvoke<UacResumeState | null>('get_uac_resume_state'),

  getFileAssociationStatus: (): Promise<FileAssociationStatus> =>
    safeInvoke<FileAssociationStatus>('get_file_association_status'),

  setFileAssociation: (params: { enabled: boolean }): Promise<FileAssociationStatus> =>
    safeInvoke<FileAssociationStatus>('set_file_association', params),

  sendDesktopNotification: (params: {
    title: string;
    body: string;
    route?: string;
  }): Promise<void> =>
    safeInvoke<void>('send_desktop_notification', params),

  openInExplorer: (params: { path: string }): Promise<void> =>
    safeInvoke<void>('open_in_explorer', params),

  getPendingOpenPackage: (): Promise<string | null> =>
    safeInvoke<string | null>('get_pending_open_package'),

  getSfxBootstrapInfo: (): Promise<SfxBootstrapInfo | null> =>
    safeInvoke<SfxBootstrapInfo | null>('get_sfx_bootstrap_info'),

  // v2.0.0 Safety Net, OS Contracts & Browsers
  createSystemRestorePoint: (params: { description: string }): Promise<SystemRestorePointResult> =>
    safeInvoke<SystemRestorePointResult>('create_system_restore_point', params),

  backupEnvVars: (params: { reason: string }): Promise<EnvBackupSnapshot> =>
    safeInvoke<EnvBackupSnapshot>('backup_env_vars', params),

  listEnvBackups: (): Promise<EnvBackupSnapshot[]> =>
    safeInvoke<EnvBackupSnapshot[]>('list_env_backups'),

  diffEnvBackup: (params: { snapshotId: string }): Promise<EnvDiffEntry[]> =>
    safeInvoke<EnvDiffEntry[]>('diff_env_backup', params),

  restoreEnvBackup: (params: {
    snapshotId: string;
    restoreSystem?: boolean;
  }): Promise<EnvRestoreResult> =>
    safeInvoke<EnvRestoreResult>('restore_env_backup', {
      snapshotId: params.snapshotId,
      restoreSystem: params.restoreSystem ?? false,
    }),

  autoRepairOsContracts: (params: {
    recipeIds: string[];
    customContracts?: OsContract[];
  }): Promise<ContractApplyReport> =>
    safeInvoke<ContractApplyReport>('auto_repair_os_contracts', {
      recipeIds: params.recipeIds,
      customContracts: params.customContracts ?? [],
    }),

  launchOfficialUninstaller: (params: { uninstallString: string }): Promise<boolean> =>
    safeInvoke<boolean>('launch_official_uninstaller', params),

  inspectBrowserProfiles: (): Promise<BrowserDiscoveryResult[]> =>
    safeInvoke<BrowserDiscoveryResult[]>('inspect_browser_profiles'),

  // v2.1.0 Auto-Updater (GitHub Releases)
  checkForUpdates: (): Promise<UpdateCheckResult> =>
    safeInvoke<UpdateCheckResult>('check_for_updates'),

  downloadUpdateInstaller: (params: {
    asset: UpdateAssetInfo;
    launch?: boolean;
  }): Promise<UpdateDownloadResult> =>
    safeInvoke<UpdateDownloadResult>('download_update_installer', {
      asset: params.asset,
      launch: params.launch ?? true,
    }),

  launchUpdateInstallerAndExit: (params: { filePath: string }): Promise<void> =>
    safeInvoke<void>('launch_update_installer_and_exit', {
      filePath: params.filePath,
    }),

  cancelUpdateDownload: (): Promise<void> =>
    safeInvoke<void>('cancel_update_download'),

  // v2.2.0 Visual Studio .vsconfig Auto-Apply
  detectVsInstallerStatus: (): Promise<VsInstallerStatus> =>
    safeInvoke<VsInstallerStatus>('detect_vs_installer_status'),

  applyVsconfigWorkload: (params: {
    vsconfigJson: string;
    installPath?: string;
    passive?: boolean;
  }): Promise<VsConfigApplyResult> =>
    safeInvoke<VsConfigApplyResult>('apply_vsconfig_workload', {
      vsconfigJson: params.vsconfigJson,
      installPath: params.installPath,
      passive: params.passive ?? false,
    }),

  // v2.2.0 WSL2 / Docker Export & Import
  listWslDistros: (): Promise<WslStatusResult> =>
    safeInvoke<WslStatusResult>('list_wsl_distros'),

  exportWslDistro: (params: {
    distroName: string;
    outputTarPath: string;
    stopIfRunning?: boolean;
  }): Promise<WslOpResult> =>
    safeInvoke<WslOpResult>('export_wsl_distro', {
      distroName: params.distroName,
      outputTarPath: params.outputTarPath,
      stopIfRunning: params.stopIfRunning ?? false,
    }),

  importWslDistro: (params: {
    distroName: string;
    installDir: string;
    tarPath: string;
    version?: number;
  }): Promise<WslOpResult> =>
    safeInvoke<WslOpResult>('import_wsl_distro', {
      distroName: params.distroName,
      installDir: params.installDir,
      tarPath: params.tarPath,
      version: params.version ?? 2,
    }),

  // v2.2.0 LAN Vault Transfer (opt-in, PIN-protected)
  startLanShare: (params: { filePath: string; packageName?: string }): Promise<LanShareStatus> =>
    safeInvoke<LanShareStatus>('start_lan_share', {
      filePath: params.filePath,
      packageName: params.packageName,
    }),

  stopLanShare: (): Promise<void> =>
    safeInvoke<void>('stop_lan_share'),

  getLanShareStatus: (): Promise<LanShareStatus> =>
    safeInvoke<LanShareStatus>('get_lan_share_status'),

  fetchLanShareInfo: (params: { address: string; pin: string }): Promise<LanShareManifest> =>
    safeInvoke<LanShareManifest>('fetch_lan_share_info', {
      address: params.address,
      pin: params.pin,
    }),

  downloadFromLanShare: (params: {
    address: string;
    pin: string;
    targetDir?: string;
  }): Promise<string> =>
    safeInvoke<string>('download_from_lan_share', {
      address: params.address,
      pin: params.pin,
      targetDir: params.targetDir,
    }),

  cancelLanTransfer: (): Promise<void> =>
    safeInvoke<void>('cancel_lan_transfer'),

  runStoreInstallCommand: (params: {
    appId: string;
    packageName?: string;
    storeProductId?: string;
    wingetHint?: string;
  }): Promise<StoreInstallResult> =>
    safeInvoke<StoreInstallResult>('run_store_install_command', {
      appId: params.appId,
      packageName: params.packageName,
      storeProductId: params.storeProductId,
      wingetHint: params.wingetHint,
    }),

  // Tauri Event Listeners
  onJobProgress: (handler: (event: JobProgressEvent) => void): Promise<() => void> =>
    safeListen<JobProgressEvent>('clonebox://progress', handler),

  onOpenPackage: (handler: (path: string) => void): Promise<() => void> =>
    safeListen<string>('clonebox://open-package', handler),

  onNavigate: (handler: (route: string) => void): Promise<() => void> =>
    safeListen<string>('clonebox://navigate', handler),

  onStoreInstallLog: (handler: (event: StoreInstallLogEvent) => void): Promise<() => void> =>
    safeListen<StoreInstallLogEvent>('clonebox://store-install-log', handler),

  onUpdateDownloadProgress: (
    handler: (event: UpdateDownloadProgressEvent) => void
  ): Promise<() => void> =>
    safeListen<UpdateDownloadProgressEvent>('clonebox://update-download-progress', handler),

  onLanTransferProgress: (
    handler: (event: LanTransferProgressEvent) => void
  ): Promise<() => void> =>
    safeListen<LanTransferProgressEvent>('clonebox://lan-transfer-progress', handler),
};
