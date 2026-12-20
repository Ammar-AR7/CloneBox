import React, { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { useUIStore } from '@/core/store/useUIStore';
import { useJobStore } from '@/core/store/useJobStore';

vi.mock('@tanstack/react-router', async () => {
  const actual = await vi.importActual<typeof import('@tanstack/react-router')>(
    '@tanstack/react-router'
  );
  return {
    ...actual,
    useNavigate: () => vi.fn(),
    useRouterState: (opts?: {
      select?: (state: { location: { pathname: string } }) => unknown;
    }) => {
      const state = { location: { pathname: '/' } };
      return opts?.select ? opts.select(state) : state;
    },
    Link: ({
      children,
      to,
      ...rest
    }: {
      children?: React.ReactNode;
      to?: string;
      [key: string]: unknown;
    }) => (
      <a href={typeof to === 'string' ? to : '#'} {...rest}>
        {children}
      </a>
    ),
  };
});

vi.mock('@tauri-apps/plugin-dialog', () => ({
  open: vi.fn(),
  save: vi.fn(),
}));

vi.mock('@tauri-apps/api/webviewWindow', () => ({
  getCurrentWebviewWindow: () => ({
    onDragDropEvent: vi.fn().mockResolvedValue(() => {}),
    close: vi.fn().mockResolvedValue(undefined),
  }),
}));

vi.mock('@/core/ipc/cloneboxApi', () => ({
  isTauriRuntime: () => false,
  cloneboxApi: {
    scanInstalledApps: vi.fn(),
    scanInstalledAppsWithOptions: vi.fn(),
    scanDevStacks: vi.fn(),
    inspectAppFootprint: vi.fn(),
    inspectAppFootprintWithOptions: vi.fn(),
    invalidateDiscoveryCache: vi.fn(),
    getAppSettings: vi.fn(),
    saveAppSettings: vi.fn(),
    getSystemDrives: vi.fn(),
    getUacStatus: vi.fn(),
    getFileAssociationStatus: vi.fn(),
    setFileAssociation: vi.fn(),
    restartAsAdmin: vi.fn(),
    openInExplorer: vi.fn(),
    createSystemRestorePoint: vi.fn(),
    backupEnvVars: vi.fn(),
    listEnvBackups: vi.fn(),
    diffEnvBackup: vi.fn(),
    restoreEnvBackup: vi.fn(),
    autoRepairOsContracts: vi.fn(),
    launchOfficialUninstaller: vi.fn(),
    inspectBrowserProfiles: vi.fn(),
    onJobProgress: vi.fn().mockResolvedValue(() => {}),
    onOpenPackage: vi.fn().mockResolvedValue(() => {}),
    onNavigate: vi.fn().mockResolvedValue(() => {}),
  },
}));

import { cloneboxApi } from '@/core/ipc/cloneboxApi';
import { Step2HeavyPaths } from '@/features/restore/components/Step2HeavyPaths';
import { Step3Preflight } from '@/features/restore/components/Step3Preflight';
import { Step4Execution } from '@/features/restore/components/Step4Execution';
import { DevStacksGrid } from '@/features/explorer/DevStacksGrid';
import { StepLayers } from '@/features/pack/StepLayers';
import { CleanPurgeTab } from '@/features/mover/components/CleanPurgeTab';
import { EngineIntegrationPanel } from '@/features/settings/components/EngineIntegrationPanel';
import type {
  AppFootprint,
  DevStack,
  EnvBackupSnapshot,
  InstalledApp,
  PackageInspection,
  PreflightReport,
} from '@/types/clonebox';

const mountedRoots: Array<{ root: Root; container: HTMLDivElement }> = [];

function mountEl(node: React.ReactElement) {
  const container = document.createElement('div');
  document.body.appendChild(container);
  const queryClient = new QueryClient({
    defaultOptions: {
      queries: { retry: false },
      mutations: { retry: false },
    },
  });
  const root = createRoot(container);
  act(() => {
    root.render(<QueryClientProvider client={queryClient}>{node}</QueryClientProvider>);
  });
  const handle = {
    container,
    root,
    queryClient,
    unmount: () => {
      act(() => root.unmount());
      container.remove();
    },
  };
  mountedRoots.push({ root, container });
  return handle;
}

function clickEl(el: Element | null | undefined) {
  expect(el).toBeTruthy();
  act(() => {
    (el as HTMLElement).click();
  });
}

function findBtnByText(root: ParentNode, text: string): HTMLButtonElement | null {
  const buttons = Array.from(root.querySelectorAll('button'));
  return (
    buttons.find((b) => (b.textContent ?? '').trim().includes(text)) ?? null
  );
}

async function waitForCondition(fn: () => void, timeoutMs = 4000) {
  const start = Date.now();
  let lastErr: unknown;
  while (Date.now() - start < timeoutMs) {
    try {
      fn();
      return;
    } catch (err) {
      lastErr = err;
      await act(async () => {
        await new Promise((r) => setTimeout(r, 25));
      });
    }
  }
  throw lastErr ?? new Error('Timed out waiting for condition');
}

describe('v2.0.0 Features: Step2 Accordion, Safety Net, Archive Cleanup, Verdict, Purge Shield & ENV Snapshots', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    useUIStore.setState({ language: 'en', theme: 'light' });
    useJobStore.setState({ toasts: [], activeJob: null, recentJobs: [], isAdmin: false });
  });

  afterEach(() => {
    while (mountedRoots.length > 0) {
      const item = mountedRoots.pop()!;
      try {
        act(() => item.root.unmount());
      } catch {
        // Already unmounted
      }
      item.container.remove();
    }
  });

  it('Step2HeavyPaths renders runtime paths prominently first, collapses deep accordion in full mode, and auto-expands in memory_only mode', () => {
    const inspection: PackageInspection = {
      path: 'D:\\Bundle.clonebox',
      fileSizeBytes: 500_000_000,
      encrypted: false,
      requiresPassword: false,
      manifest: {
        formatVersion: 2,
        packageName: 'DevBundle',
        createdAt: '2026-12-20T00:00:00Z',
        machineName: 'PC1',
        osArch: 'x86_64',
        appIds: ['app1'],
        apps: [
          {
            id: 'app1',
            name: 'Code Studio',
            version: '2.1.0',
            linkedAppIds: [],
            originalInstallLocation: 'C:\\Apps\\CodeStudio',
            memoryPaths: [
              {
                subkey: 'settings',
                label: 'User Settings',
                path: 'C:\\Users\\Alice\\AppData\\Roaming\\CodeStudio',
                sizeBytes: 2_048_000,
                selectedByDefault: true,
              },
            ],
          },
        ],
        heavyDirs: [
          {
            id: 'cache_1',
            label: 'Package Cache',
            path: 'C:\\Users\\Alice\\.cache\\codestudio',
            sizeBytes: 100_000_000,
            safety: 'relocatable',
          },
        ],
        envVars: [],
        dependencyOrder: ['app1'],
      },
      blocks: [
        {
          key: 'app1.runtime',
          appId: 'app1',
          layer: 'runtime',
          offset: 0,
          compressedSize: 100_000,
          uncompressedSize: 250_000_000,
          blake3: 'abc',
          encrypted: false,
        },
      ],
    };

    const fullView = mountEl(
      <Step2HeavyPaths
        language="en"
        inspection={inspection}
        drives={[
          {
            letter: 'C:\\',
            label: 'OS',
            fileSystem: 'NTFS',
            totalBytes: 200_000_000_000,
            freeBytes: 20_000_000_000,
          },
          {
            letter: 'D:\\',
            label: 'Data',
            fileSystem: 'NTFS',
            totalBytes: 500_000_000_000,
            freeBytes: 300_000_000_000,
          },
        ]}
        selectedAppIds={['app1']}
        mode="full"
        heavyDirOverrides={{}}
        installRootOverrides={{}}
        memoryDirOverrides={{}}
        updateEnv={true}
        rebuildShortcuts={true}
        onHeavyDirOverrideChange={vi.fn()}
        onInstallRootOverrideChange={vi.fn()}
        onMemoryDirOverrideChange={vi.fn()}
        onUpdateEnvChange={vi.fn()}
        onRebuildShortcutsChange={vi.fn()}
      />
    );

    const runtimeCard = fullView.container.querySelector('[data-testid="step2-runtime-card-app1"]');
    const toggleBtn = fullView.container.querySelector(
      '[data-testid="step2-deep-accordion-toggle"]'
    ) as HTMLButtonElement | null;
    const panel = fullView.container.querySelector('[data-testid="step2-deep-accordion-panel"]');

    expect(runtimeCard).not.toBeNull();
    expect(runtimeCard!.textContent).toContain('Code Studio');
    expect(runtimeCard!.textContent).toContain('v2.1.0');
    expect(toggleBtn?.getAttribute('aria-expanded')).toBe('false');
    expect(panel?.className).toContain('hidden');

    // Expand accordion on click
    clickEl(toggleBtn);
    expect(toggleBtn?.getAttribute('aria-expanded')).toBe('true');
    expect(panel?.className).not.toContain('hidden');
    fullView.unmount();

    // Auto-expand when mode is memory_only
    const memView = mountEl(
      <Step2HeavyPaths
        language="en"
        inspection={inspection}
        drives={[]}
        selectedAppIds={['app1']}
        mode="memory_only"
        heavyDirOverrides={{}}
        installRootOverrides={{}}
        memoryDirOverrides={{}}
        updateEnv={true}
        rebuildShortcuts={true}
        onHeavyDirOverrideChange={vi.fn()}
        onInstallRootOverrideChange={vi.fn()}
        onMemoryDirOverrideChange={vi.fn()}
        onUpdateEnvChange={vi.fn()}
        onRebuildShortcutsChange={vi.fn()}
      />
    );
    const memToggle = memView.container.querySelector(
      '[data-testid="step2-deep-accordion-toggle"]'
    );
    const memPanel = memView.container.querySelector('[data-testid="step2-deep-accordion-panel"]');
    expect(memToggle?.getAttribute('aria-expanded')).toBe('true');
    expect(memPanel?.className).not.toContain('hidden');
  });

  it('Step3Preflight renders safety defaults, disables streaming_reclaim when unsupported, and shows critical warning + confirmation checkbox when supported', () => {
    const unsupportedReport: PreflightReport = {
      osArch: 'x86_64',
      targetArch: 'x86_64',
      archCompatible: true,
      requiresAdmin: false,
      isAdmin: true,
      driveChecks: [],
      runtimes: [],
      lockingProcesses: [],
      conflicts: [],
      warnings: [],
      canProceed: true,
      supportsSparseReclaim: false,
      sparseReclaimReason: 'Target volume is FAT32 (no NTFS sparse support)',
    };

    const disabledView = mountEl(
      <Step3Preflight
        language="en"
        report={unsupportedReport}
        loading={false}
        error={null}
        elevating={false}
        terminating={false}
        conflictPolicy="overwrite_with_backup"
        onConflictPolicyChange={vi.fn()}
        onRerunPreflight={vi.fn()}
        onElevateAdmin={vi.fn()}
        onKillLockingProcesses={vi.fn()}
        archiveCleanupMode="keep"
        onArchiveCleanupModeChange={vi.fn()}
        streamingConfirmed={false}
        onStreamingConfirmedChange={vi.fn()}
        createSystemRestorePoint={true}
        onCreateSystemRestorePointChange={vi.fn()}
        backupEnvBeforeRestore={true}
        onBackupEnvBeforeRestoreChange={vi.fn()}
      />
    );

    const safetyCard = disabledView.container.querySelector('[data-testid="step3-safety-net-card"]');
    const safetyCheckboxes = Array.from(
      safetyCard?.querySelectorAll('input[type="checkbox"]') ?? []
    ) as HTMLInputElement[];
    expect(safetyCheckboxes).toHaveLength(2);
    expect(safetyCheckboxes.every((cb) => cb.checked)).toBe(true);

    const streamingBtn = disabledView.container.querySelector(
      '[data-testid="cleanup-mode-streaming_reclaim"]'
    ) as HTMLButtonElement | null;
    expect(streamingBtn?.disabled).toBe(true);
    expect(streamingBtn?.textContent).toContain('FAT32');
    disabledView.unmount();

    const onConfirmChange = vi.fn();
    const supportedReport: PreflightReport = {
      ...unsupportedReport,
      supportsSparseReclaim: true,
      sparseReclaimReason: undefined,
      streamingPeakRequiredBytes: 1_000_000_000,
      streamingSavingsBytes: 700_000_000,
    };

    const enabledView = mountEl(
      <Step3Preflight
        language="en"
        report={supportedReport}
        loading={false}
        error={null}
        elevating={false}
        terminating={false}
        conflictPolicy="overwrite_with_backup"
        onConflictPolicyChange={vi.fn()}
        onRerunPreflight={vi.fn()}
        onElevateAdmin={vi.fn()}
        onKillLockingProcesses={vi.fn()}
        archiveCleanupMode="streaming_reclaim"
        onArchiveCleanupModeChange={vi.fn()}
        streamingConfirmed={false}
        onStreamingConfirmedChange={onConfirmChange}
        createSystemRestorePoint={true}
        onCreateSystemRestorePointChange={vi.fn()}
        backupEnvBeforeRestore={true}
        onBackupEnvBeforeRestoreChange={vi.fn()}
      />
    );

    const warning = enabledView.container.querySelector('[data-testid="step3-streaming-warning"]');
    expect(warning).not.toBeNull();
    expect(warning?.textContent).toContain('Rollback');
    const confirmCheckbox = enabledView.container.querySelector(
      '[data-testid="step3-streaming-confirm-checkbox"]'
    ) as HTMLInputElement | null;
    expect(confirmCheckbox).not.toBeNull();
    clickEl(confirmCheckbox);
    expect(onConfirmChange).toHaveBeenCalledWith(true);
  });

  it('renders PortabilityVerdict (willWorkItems & limitationsItems) in DevStacksGrid and StepLayers', () => {
    const stack: DevStack = {
      id: 'visual_studio',
      recipeId: 'visual_studio',
      name: 'Visual Studio 2022',
      description: 'C++ Build Tools & IDE',
      detected: true,
      rootPath: 'C:\\Program Files\\Microsoft Visual Studio\\2022',
      heavyDirs: [],
      envVars: [],
      linkedStackIds: [],
      iconKey: 'visual_studio',
      portability: {
        warnings: [],
        requiresAdmin: true,
        hasDpapi: false,
        hasServices: false,
        hasCom: true,
        isUwp: false,
        hasDrivers: false,
        portabilityTier: 'relocatable_remap',
        verdict: {
          successConfidence: 'medium',
          successRangeLabel: '75–90%',
          recommendation: 'recommended_with_notes',
          willWorkItems: ['COM Setup DLLs re-registered offline'],
          limitationsItems: ['New workloads require VS Installer'],
        },
      },
    };

    const grid = mountEl(
      <DevStacksGrid
        stacks={[stack]}
        isLoading={false}
        isError={false}
        error={null}
        isDesktopRuntime={true}
        onRetry={vi.fn()}
        onPackStack={vi.fn()}
        onInspectStack={vi.fn()}
        onMoveStack={vi.fn()}
        onOpenAddCustom={vi.fn()}
        onRemoveCustomStack={vi.fn()}
      />
    );

    expect(grid.container.textContent).toContain('Detected • Auto-remap');
    clickEl(grid.container.querySelector('[data-testid="stack-details-btn-visual_studio"]'));
    expect(document.body.textContent).toContain('COM Setup DLLs re-registered offline');
    expect(document.body.textContent).toContain('New workloads require VS Installer');
    grid.unmount();

    const fp: AppFootprint = {
      appId: 'visual_studio',
      appName: 'Visual Studio 2022',
      installLocation: 'C:\\Program Files\\Microsoft Visual Studio\\2022',
      runtimeSizeBytes: 5_000_000_000,
      memoryItems: [],
      cachePaths: [],
      registryKeys: [],
      shortcuts: [],
      envVars: [],
      linkedAppIds: [],
      totalSizeBytes: 5_000_000_000,
      relocationItems: [],
      portability: stack.portability,
    };

    const layers = mountEl(
      <StepLayers
        footprints={[fp]}
        isLoadingFootprints={false}
        includeRuntime={true}
        onChangeIncludeRuntime={vi.fn()}
        includeCache={false}
        onChangeIncludeCache={vi.fn()}
        includeLinkedComponents={false}
        onChangeIncludeLinked={vi.fn()}
        includeRuntimeSnapshot={false}
        onChangeIncludeSnapshot={vi.fn()}
        selectedMemorySubkeys={{}}
        onChangeSelectedMemorySubkeys={vi.fn()}
        exclusionGlobs={[]}
        onChangeExclusionGlobs={vi.fn()}
      />
    );
    clickEl(findBtnByText(layers.container, 'Show auto-fix & notes'));
    expect(layers.container.textContent).toContain('COM Setup DLLs re-registered offline');
    expect(layers.container.textContent).toContain('New workloads require VS Installer');
  });

  it('CleanPurgeTab hides hideFromPurge apps and locks blockManualPurge apps with Launch Official Uninstaller button', async () => {
    const api = vi.mocked(cloneboxApi);
    const apps: InstalledApp[] = [
      {
        id: 'webview2',
        name: 'Microsoft Edge WebView2 Runtime',
        version: '130',
        publisher: 'Microsoft',
        installLocation: 'C:\\Program Files (x86)\\Microsoft\\EdgeWebView',
        displayIcon: '',
        estimatedSizeBytes: 300_000_000,
        category: 'app',
        linkedAppIds: [],
        protection: {
          protected: true,
          hideFromPurge: true,
          blockManualPurge: true,
          reasons: ['critical_runtime'],
          reasonEn: 'Critical Windows runtime',
          canLaunchOfficialUninstaller: false,
        },
      },
      {
        id: 'sql_server',
        name: 'Microsoft SQL Server 2022',
        version: '16',
        publisher: 'Microsoft',
        installLocation: 'C:\\Program Files\\Microsoft SQL Server',
        displayIcon: '',
        uninstallString: 'C:\\Program Files\\Microsoft SQL Server\\Setup\\setup.exe /ACTION=Uninstall',
        estimatedSizeBytes: 1_200_000_000,
        category: 'app',
        linkedAppIds: [],
        protection: {
          protected: true,
          hideFromPurge: false,
          blockManualPurge: true,
          reasons: ['system_bound_app'],
          reasonEn: 'System-bound database service',
          canLaunchOfficialUninstaller: true,
        },
      },
      {
        id: 'vlc',
        name: 'VLC Media Player',
        version: '3.0.21',
        publisher: 'VideoLAN',
        installLocation: 'C:\\Program Files\\VideoLAN\\VLC',
        displayIcon: '',
        estimatedSizeBytes: 120_000_000,
        category: 'app',
        linkedAppIds: [],
      },
    ];

    api.scanInstalledAppsWithOptions.mockResolvedValue({
      apps,
      meta: { scanTimestamp: '2026-12-20T00:00:00Z', lastScanMs: 12, fromCache: true, totalApps: 3 },
    });
    api.getAppSettings.mockResolvedValue({
      vaultDir: 'D:\\Vault',
      extraVaultDirs: [],
      defaultCompressionLevel: 9,
      closeToTray: false,
      enableNotifications: false,
      customExclusionGlobs: [],
    });
    api.launchOfficialUninstaller.mockResolvedValue(true);

    const view = mountEl(<CleanPurgeTab />);
    await waitForCondition(() => {
      expect(view.container.textContent).toContain('VLC Media Player');
      expect(view.container.textContent).toContain('Microsoft SQL Server 2022');
    });

    // Hidden system component must NOT appear
    expect(view.container.textContent).not.toContain('Microsoft Edge WebView2 Runtime');

    // Locked system-bound row must have disabled checkbox + lock badge + uninstaller button
    const sqlRow = view.container.querySelector('[data-testid="purge-app-row-sql_server"]');
    expect(sqlRow).not.toBeNull();
    const sqlCheckbox = sqlRow?.querySelector('input[type="checkbox"]') as HTMLInputElement | null;
    expect(sqlCheckbox?.disabled).toBe(true);
    expect(sqlRow?.textContent).toContain('Protected — System Bound');

    const launchBtn = sqlRow?.querySelector(
      '[data-testid="launch-uninstaller-sql_server"]'
    ) as HTMLButtonElement | null;
    expect(launchBtn).not.toBeNull();
    clickEl(launchBtn);
    await waitForCondition(() => {
      expect(api.launchOfficialUninstaller).toHaveBeenCalledWith({
        uninstallString:
          'C:\\Program Files\\Microsoft SQL Server\\Setup\\setup.exe /ACTION=Uninstall',
      });
    });
  });

  it('EngineIntegrationPanel renders System Safety ENV snapshots, Diff viewer, Restore button, and Restore Point action', async () => {
    const api = vi.mocked(cloneboxApi);
    const snapshot: EnvBackupSnapshot = {
      id: 'env_snap_20261220_1000',
      filePath: 'C:\\Users\\Alice\\AppData\\Local\\CloneBox\\env_backups\\env_snap_20261220_1000.json',
      regFilePath: 'C:\\Users\\Alice\\AppData\\Local\\CloneBox\\env_backups\\env_snap_20261220_1000.reg',
      createdAt: '2026-12-20T10:00:00Z',
      reason: 'Before Restore',
      userVarCount: 12,
      systemVarCount: 18,
      fileSizeBytes: 4096,
    };

    api.getAppSettings.mockResolvedValue({
      vaultDir: 'D:\\Vault',
      extraVaultDirs: [],
      defaultCompressionLevel: 9,
      closeToTray: false,
      enableNotifications: false,
      customExclusionGlobs: [],
    });
    api.getFileAssociationStatus.mockResolvedValue({ enabled: true });
    api.getUacStatus.mockResolvedValue({ isAdmin: true });
    api.listEnvBackups.mockResolvedValue([snapshot]);
    api.diffEnvBackup.mockResolvedValue([
      {
        scope: 'user',
        name: 'PUB_CACHE',
        kind: 'modified',
        snapshotValue: 'C:\\PubCache',
        currentValue: 'D:\\PubCache',
      },
    ]);
    api.restoreEnvBackup.mockResolvedValue({
      success: true,
      restoredUserVars: 12,
      restoredSystemVars: 18,
      warnings: [],
      messageAr: 'تمت الاستعادة',
      messageEn: 'Restored cleanly',
    });
    api.createSystemRestorePoint.mockResolvedValue({
      success: true,
      description: 'CloneBox Manual Safety Point',
      statusCode: 'created',
      messageAr: 'تم الإنشاء',
      messageEn: 'Restore point created',
    });

    const view = mountEl(<EngineIntegrationPanel />);
    await waitForCondition(() => {
      expect(view.container.querySelector('[data-testid="settings-system-safety-card"]')).not.toBeNull();
      expect(view.container.textContent).toContain('Before Restore');
      expect(view.container.textContent).toContain('.reg');
    });

    const safetyCard = view.container.querySelector('[data-testid="settings-system-safety-card"]')!;
    clickEl(findBtnByText(safetyCard, 'Diff'));
    await waitForCondition(() => {
      expect(api.diffEnvBackup).toHaveBeenCalledWith({ snapshotId: snapshot.id });
      expect(safetyCard.textContent).toContain('PUB_CACHE');
      expect(safetyCard.textContent).toContain('C:\\PubCache');
    });

    const restoreBtn = Array.from(safetyCard.querySelectorAll('button')).find(
      (b) => (b.textContent ?? '').trim() === 'Restore'
    ) ?? null;
    clickEl(restoreBtn);
    await waitForCondition(() => {
      expect(api.restoreEnvBackup).toHaveBeenCalledWith({
        snapshotId: snapshot.id,
        restoreSystem: true,
      });
    });

    clickEl(findBtnByText(safetyCard, 'Create Restore Point'));
    await waitForCondition(() => {
      expect(api.createSystemRestorePoint).toHaveBeenCalledTimes(1);
    });
  });

  it('Step4Execution displays smoke tests with Auto-Repair button, browser verification cards, and archive cleanup outcome badge', () => {
    const onAutoRepair = vi.fn();
    const view = mountEl(
      <Step4Execution
        language="en"
        running={false}
        cancelling={false}
        activeJob={null}
        result={{
          success: true,
          restoredFilesCount: 25,
          restoredRegistryCount: 4,
          updatedEnvCount: 2,
          rolledBack: false,
          durationMs: 1200,
          archiveDeleted: true,
          reclaimedBytes: 2_500_000_000,
          envBackupId: 'env_snap_99',
          healthChecks: [],
          smokeTests: [
            {
              id: 'rustc_compile',
              label: 'Rust Linker Smoke Test',
              passed: false,
              output: 'link.exe missing Windows Kits path',
              exitCode: 1,
              repairable: true,
            },
          ],
          browserVerifications: [
            {
              browser: 'firefox',
              browserName: 'Mozilla Firefox',
              profileDirName: 'default-release',
              displayName: 'Personal',
              accountEmail: 'alice@example.com',
              credentialMode: 'firefox_portable_nss',
              status: 'portable_ready',
              bookmarksRestored: true,
              extensionsRestored: true,
              historyRestored: true,
              cookiesPresent: true,
              loginsPresent: true,
              localStatePresent: true,
              messageAr: 'الحسابات والجلسات جاهزة 100%',
              messageEn: 'Accounts and sessions are 100% ready',
              actionUrl: 'about:logins',
            },
          ],
        }}
        error={null}
        healthCheckResults={[]}
        runningHealthChecks={false}
        onSafeCancel={vi.fn()}
        onRunHealthChecks={vi.fn()}
        onRestoreAnother={vi.fn()}
        onGoToVault={vi.fn()}
        onAutoRepairContracts={onAutoRepair}
      />
    );

    expect(view.container.querySelector('[data-testid="restore-outcome-badges"]')?.textContent).toContain(
      'env_snap_99'
    );
    expect(view.container.querySelector('[data-testid="step4-smoke-tests-card"]')?.textContent).toContain(
      'Rust Linker Smoke Test'
    );
    clickEl(view.container.querySelector('[data-testid="step4-auto-repair-btn"]'));
    expect(onAutoRepair).toHaveBeenCalledTimes(1);

    const browserCard = view.container.querySelector(
      '[data-testid="step4-browser-verification-card"]'
    );
    expect(browserCard?.textContent).toContain('Mozilla Firefox');
    expect(browserCard?.textContent).toContain('alice@example.com');
    expect(browserCard?.textContent).toContain('Accounts & Sessions 100% Ready');
  });
});
