import React, { act } from 'react';
import { createRoot } from 'react-dom/client';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { useUIStore } from '@/core/store/useUIStore';
import { useJobStore } from '@/core/store/useJobStore';
import { formatDigitalClock } from '@/features/pack/utils';

vi.mock('@tanstack/react-router', async () => {
  const actual = await vi.importActual<typeof import('@tanstack/react-router')>(
    '@tanstack/react-router'
  );
  return {
    ...actual,
    useNavigate: () => vi.fn(),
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
    addCustomDevStack: vi.fn(),
    removeCustomDevStack: vi.fn(),
    probeCustomAppSource: vi.fn(),
    addCustomApp: vi.fn(),
    removeCustomApp: vi.fn(),
    saveAppPathOverride: vi.fn(),
    measurePathSize: vi.fn(),
    packBundle: vi.fn(),
    estimateCompressionProfile: vi.fn(),
    inspectPackage: vi.fn(),
    verifyPackageIntegrity: vi.fn(),
    exportSfxExe: vi.fn(),
    editPackageBundle: vi.fn(),
    preflightRestore: vi.fn(),
    restoreBundle: vi.fn(),
    healthCheckStack: vi.fn(),
    cancelJob: vi.fn(),
    moveLocalApp: vi.fn(),
    purgeApp: vi.fn(),
    purgeAppsBatch: vi.fn(),
    checkLockingProcesses: vi.fn(),
    terminateProcesses: vi.fn(),
    listVaultPackages: vi.fn(),
    deleteVaultPackage: vi.fn(),
    getActivityLogs: vi.fn(),
    exportActivityLogs: vi.fn(),
    getAppSettings: vi.fn(),
    saveAppSettings: vi.fn(),
    getSystemDrives: vi.fn(),
    getUacStatus: vi.fn(),
    restartAsAdmin: vi.fn(),
    getFileAssociationStatus: vi.fn(),
    setFileAssociation: vi.fn(),
    sendDesktopNotification: vi.fn(),
    openInExplorer: vi.fn(),
    getPendingOpenPackage: vi.fn(),
    getSfxBootstrapInfo: vi.fn(),
    getUacResumeState: vi.fn().mockResolvedValue(null),
    onJobProgress: vi.fn().mockResolvedValue(() => {}),
    onOpenPackage: vi.fn().mockResolvedValue(() => {}),
    onNavigate: vi.fn().mockResolvedValue(() => {}),
  },
}));

import { cloneboxApi } from '@/core/ipc/cloneboxApi';
import { ExplorerPage } from '@/features/explorer';
import { CleanPurgeTab } from '@/features/mover/components/CleanPurgeTab';
import { PackPage } from '@/features/pack';
import { StepProgress } from '@/features/pack/StepProgress';
import { RestoreWizardView } from '@/features/restore';
import { Step4Execution } from '@/features/restore/components/Step4Execution';
import type {
  AppFootprint,
  AppSettings,
  InstalledApp,
  JobProgressEvent,
  PackageInspection,
  PreflightReport,
  RestoreResult,
} from '@/types/clonebox';

const mountedRoots: Array<{ container: HTMLElement; unmount: () => void }> = [];

function mountEl(ui: React.ReactElement) {
  const container = document.createElement('div');
  document.body.appendChild(container);
  const root = createRoot(container);
  const qc = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  });
  act(() => {
    root.render(<QueryClientProvider client={qc}>{ui}</QueryClientProvider>);
  });
  const handle = {
    container,
    unmount: () => {
      act(() => {
        root.unmount();
      });
      container.remove();
    },
  };
  mountedRoots.push(handle);
  return handle;
}

async function waitForCondition(check: () => void, timeoutMs = 4500) {
  const start = Date.now();
  let lastError: unknown;
  while (Date.now() - start < timeoutMs) {
    try {
      await act(async () => {
        await new Promise((r) => setTimeout(r, 15));
      });
      check();
      return;
    } catch (err) {
      lastError = err;
    }
  }
  throw lastError ?? new Error('Timed out waiting for condition');
}

function findBtn(root: ParentNode, text: string): HTMLButtonElement | undefined {
  return Array.from(root.querySelectorAll('button')).find((b) =>
    b.textContent?.toLowerCase().includes(text.toLowerCase())
  );
}

function findExactBtn(root: ParentNode, text: string): HTMLButtonElement | undefined {
  return Array.from(root.querySelectorAll('button')).find(
    (b) => b.textContent?.trim().toLowerCase() === text.trim().toLowerCase()
  );
}

function clickEl(el: HTMLElement | undefined) {
  expect(el).toBeDefined();
  act(() => {
    el!.click();
  });
}

describe('Phase 2 Features: Digital Timer Persistence & Per-App Granular Pack/Restore', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    const api = vi.mocked(cloneboxApi);
    api.onJobProgress.mockResolvedValue(() => {});
    api.onOpenPackage.mockResolvedValue(() => {});
    api.onNavigate.mockResolvedValue(() => {});
    api.getUacResumeState.mockResolvedValue(null);
    api.getSystemDrives.mockResolvedValue([]);
    sessionStorage.clear();
    useUIStore.setState({ language: 'en' });
    useJobStore.setState({
      activeJob: null,
      recentJobs: [],
      jobStartedAtMs: {},
      toasts: [],
      pendingPackagePath: null,
      isAdmin: true,
      packSession: null,
      restoreSession: null,
      cancellingJobId: null,
      pendingElevationArgs: null,
      pendingElevationResumeState: null,
      pendingUacResume: null,
    });
  });

  afterEach(() => {
    while (mountedRoots.length > 0) {
      mountedRoots.pop()?.unmount();
    }
    vi.useRealTimers();
  });

  it('formats digital clocks cleanly (MM:SS / HH:MM:SS) and preserves Elapsed across unmount/remount & -sfx jobId changes', () => {
    expect(formatDigitalClock(null)).toBe('--:--');
    expect(formatDigitalClock(undefined)).toBe('--:--');
    expect(formatDigitalClock(-5)).toBe('--:--');
    expect(formatDigitalClock(0)).toBe('00:00');
    expect(formatDigitalClock(231)).toBe('03:51');
    expect(formatDigitalClock(3600)).toBe('01:00:00');
    expect(formatDigitalClock(11151)).toBe('03:05:51');
    expect(formatDigitalClock(11151)).not.toMatch(/[a-zA-Z\u0600-\u06FF]/);

    // Stamp startedAtMs 3m 51s ago (231s)
    const startedAtMs = Date.now() - 231_000;
    useJobStore.getState().setPackSession({
      inProgress: true,
      packageName: 'big-bundle',
      outputPath: 'D:\\Vault\\big-bundle.clonebox',
      result: null,
      error: null,
      startedAtMs,
    });

    const jobEvt: JobProgressEvent = {
      jobId: 'pack-1',
      jobType: 'pack',
      stage: 'Compressing blocks',
      percent: 42,
      processedBytes: 500_000_000,
      totalBytes: 1_200_000_000,
      speedMbps: 85,
      etaSeconds: 11151,
      done: false,
      cancelled: false,
    };
    useJobStore.getState().updateJobProgress(jobEvt);

    // Render in Arabic RTL to verify LTR clock isolation & digital format (no letters)
    useUIStore.setState({ language: 'ar' });
    const firstMount = mountEl(
      <StepProgress
        isPacking
        liveProgress={jobEvt}
        packResult={null}
        packError={null}
        packageName="big-bundle"
        onRetry={() => {}}
        onBackToSettings={() => {}}
        onResetWizard={() => {}}
      />
    );

    expect(firstMount.container.textContent).toContain('03:05:51');
    expect(firstMount.container.textContent).toContain('03:51');
    expect(firstMount.container.textContent).not.toContain('03:51 ث');

    const ltrSpans = firstMount.container.querySelectorAll('span[dir="ltr"]');
    const clockTexts = Array.from(ltrSpans).map((el) => el.textContent?.trim());
    expect(clockTexts).toContain('03:05:51');
    expect(clockTexts).toContain('03:51');

    // Simulate navigating away and back (unmount & remount) AND subjob ID changing to -sfx
    firstMount.unmount();

    const sfxEvt: JobProgressEvent = {
      ...jobEvt,
      jobId: 'pack-1-sfx',
      jobType: 'sfx',
      stage: 'Building SFX',
      percent: 88,
      etaSeconds: 12,
    };
    useJobStore.getState().updateJobProgress(sfxEvt);

    const secondMount = mountEl(
      <StepProgress
        isPacking
        liveProgress={sfxEvt}
        packResult={null}
        packError={null}
        packageName="big-bundle"
        onRetry={() => {}}
        onBackToSettings={() => {}}
        onResetWizard={() => {}}
      />
    );

    expect(secondMount.container.textContent).toContain('00:12');
    expect(secondMount.container.textContent).toContain('03:51');
    expect(secondMount.container.textContent).not.toContain('00:00');
  });

  it('supports Per-App Granular Layer Customization in Pack Step 2 (mixed Full + Memory Only) & updates estimated bytes + packBundle config', async () => {
    const api = vi.mocked(cloneboxApi);
    const settings: AppSettings = {
      vaultDir: 'D:\\CloneBoxVault',
      extraVaultDirs: [],
      defaultCompressionLevel: 9,
      closeToTray: false,
      enableNotifications: true,
      customExclusionGlobs: [],
    };
    const apps: InstalledApp[] = [
      {
        id: 'app-a',
        name: 'App Alpha',
        version: '1.0',
        publisher: 'Pub A',
        installLocation: 'C:\\Apps\\Alpha',
        displayIcon: '',
        estimatedSizeBytes: 1_000_000_000,
        category: 'app',
        linkedAppIds: [],
      },
      {
        id: 'app-b',
        name: 'App Beta',
        version: '2.0',
        publisher: 'Pub B',
        installLocation: 'C:\\Apps\\Beta',
        displayIcon: '',
        estimatedSizeBytes: 2_000_000_000,
        category: 'app',
        linkedAppIds: [],
      },
    ];
    const fpA: AppFootprint = {
      appId: 'app-a',
      appName: 'App Alpha',
      installLocation: 'C:\\Apps\\Alpha',
      runtimeSizeBytes: 100 * 1024 * 1024,
      memoryItems: [
        {
          subkey: 'alpha_cfg',
          label: 'Alpha Config',
          path: 'C:\\Users\\Dev\\AppData\\Roaming\\Alpha',
          sizeBytes: 10 * 1024 * 1024,
          selectedByDefault: true,
        },
      ],
      cachePaths: [
        {
          id: 'alpha_cache',
          label: 'Alpha Cache',
          path: 'C:\\Users\\Dev\\AppData\\Local\\AlphaCache',
          sizeBytes: 50 * 1024 * 1024,
          safety: 'relocatable',
        },
      ],
      registryKeys: [],
      shortcuts: [],
      envVars: [],
      linkedAppIds: [],
      totalSizeBytes: 160 * 1024 * 1024,
      relocationItems: [],
    };
    const fpB: AppFootprint = {
      appId: 'app-b',
      appName: 'App Beta',
      installLocation: 'C:\\Apps\\Beta',
      runtimeSizeBytes: 2_000 * 1024 * 1024, // 2000 MB
      memoryItems: [
        {
          subkey: 'beta_saves',
          label: 'Beta Saves',
          path: 'C:\\Users\\Dev\\Saved Games\\Beta',
          sizeBytes: 20 * 1024 * 1024,
          selectedByDefault: true,
        },
      ],
      cachePaths: [
        {
          id: 'beta_cache',
          label: 'Beta Shader Cache',
          path: 'C:\\Users\\Dev\\AppData\\Local\\BetaCache',
          sizeBytes: 500 * 1024 * 1024,
          safety: 'relocatable',
        },
      ],
      registryKeys: [],
      shortcuts: [],
      envVars: [],
      linkedAppIds: [],
      totalSizeBytes: 2520 * 1024 * 1024,
      relocationItems: [],
    };

    api.getAppSettings.mockResolvedValue(settings);
    api.scanInstalledApps.mockResolvedValue(apps);
    api.scanDevStacks.mockResolvedValue([]);
    api.inspectAppFootprint.mockResolvedValue([fpA, fpB]);
    api.packBundle.mockResolvedValue({
      packagePath: 'D:\\CloneBoxVault\\mixed.clonebox',
      totalUncompressedBytes: 180 * 1024 * 1024,
      totalCompressedBytes: 90 * 1024 * 1024,
      compressionRatio: 0.5,
      blockCount: 5,
      durationMs: 900,
      encrypted: false,
    });

    sessionStorage.setItem(
      'clonebox:pack-handoff',
      JSON.stringify({ appIds: ['app-a', 'app-b'], mode: 'full' })
    );

    const pack = mountEl(<PackPage />);
    await waitForCondition(() => {
      expect(pack.container.textContent).toContain('App Alpha');
      expect(pack.container.textContent).toContain('App Beta');
    });

    // Step 1 -> Step 2
    clickEl(findBtn(pack.container, 'Next'));
    await waitForCondition(() => {
      expect(pack.container.querySelector('[data-testid="pack-app-card-app-b"]')).not.toBeNull();
      // Initially full for both (~2.62 GB)
      expect(pack.container.textContent).toMatch(/2\.62\s*GB/);
    });

    // Switch App Beta only to "Memory Only" preset!
    const betaCard = pack.container.querySelector('[data-testid="pack-app-card-app-b"]')!;
    clickEl(findExactBtn(betaCard, 'Memory Only'));

    await waitForCondition(() => {
      // Total drops from 2.62 GB to 160 MB (App A) + 20 MB (App B Memory) = 180 MB!
      expect(pack.container.textContent).toMatch(/180\s*MB/);
    });

    // Step 2 -> Step 3 -> Start Packing Now
    clickEl(findBtn(pack.container, 'Next'));
    await waitForCondition(() => {
      expect(pack.container.textContent).toContain('Start Packing Now');
    });
    clickEl(findBtn(pack.container, 'Start Packing Now'));

    await waitForCondition(() => {
      expect(api.packBundle).toHaveBeenCalledTimes(1);
    });

    const submitted = api.packBundle.mock.calls[0][0].config;
    expect(submitted.appLayerSelections?.['app-a']).toEqual({
      includeRuntime: true,
      includeCache: true,
      includeRegistry: true,
      includeShortcuts: true,
      selectedMemorySubkeys: ['alpha_cfg'],
    });
    expect(submitted.appLayerSelections?.['app-b']).toEqual({
      includeRuntime: false,
      includeCache: false,
      includeRegistry: true,
      includeShortcuts: false,
      selectedMemorySubkeys: ['beta_saves'],
    });
  });

  it('displays Pre-Pack Drive Free-Space Guard warning and blocks Start Packing when target drive free space is insufficient', async () => {
    const api = vi.mocked(cloneboxApi);
    api.getAppSettings.mockResolvedValue({
      vaultDir: 'D:\\CloneBoxVault',
      extraVaultDirs: [],
      defaultCompressionLevel: 9,
      closeToTray: false,
      enableNotifications: true,
      customExclusionGlobs: [],
    });
    api.scanInstalledApps.mockResolvedValue([
      {
        id: 'huge-game',
        name: 'Huge Game',
        version: '1.0',
        publisher: 'Studio',
        installLocation: 'C:\\Games\\HugeGame',
        displayIcon: '',
        estimatedSizeBytes: 10_000_000_000,
        category: 'app',
        linkedAppIds: [],
      },
    ]);
    api.scanDevStacks.mockResolvedValue([]);
    api.inspectAppFootprint.mockResolvedValue([
      {
        appId: 'huge-game',
        appName: 'Huge Game',
        installLocation: 'C:\\Games\\HugeGame',
        runtimeSizeBytes: 2_000_000_000,
        memoryItems: [],
        cachePaths: [],
        registryKeys: [],
        shortcuts: [],
        envVars: [],
        linkedAppIds: [],
        totalSizeBytes: 2_000_000_000,
        relocationItems: [],
      },
    ]);
    api.getSystemDrives.mockResolvedValue([
      {
        letter: 'D:',
        label: 'Data',
        fileSystem: 'NTFS',
        totalBytes: 500_000_000_000,
        freeBytes: 50_000_000, // Only 50 MB free vs ~1.2+ GB output
      },
      {
        letter: 'E:',
        label: 'Backup',
        fileSystem: 'NTFS',
        totalBytes: 2_000_000_000_000,
        freeBytes: 500_000_000_000, // 500 GB free
      },
    ]);

    sessionStorage.setItem(
      'clonebox:pack-handoff',
      JSON.stringify({ appIds: ['huge-game'], mode: 'full' })
    );

    const pack = mountEl(<PackPage />);
    await waitForCondition(() => {
      expect(pack.container.textContent).toContain('Huge Game');
    });

    // Step 1 -> Step 2 -> Step 3
    clickEl(findBtn(pack.container, 'Next'));
    await waitForCondition(() => {
      expect(pack.container.textContent).toContain('Layer Controls');
    });
    clickEl(findBtn(pack.container, 'Next'));

    await waitForCondition(() => {
      expect(pack.container.textContent).toContain('Insufficient disk space on D:');
      const startBtn = findBtn(pack.container, 'Start Packing Now');
      expect(startBtn?.disabled).toBe(true);
    });

    // Switch outputPath to E: -> banner turns green & Start Packing enables!
    const pathInput = pack.container.querySelector('input[dir="ltr"]') as HTMLInputElement;
    act(() => {
      const setter = Object.getOwnPropertyDescriptor(window.HTMLInputElement.prototype, 'value')?.set;
      setter?.call(pathInput, 'E:\\Backups\\huge-game.clonebox');
      pathInput.dispatchEvent(new Event('input', { bubbles: true }));
      pathInput.dispatchEvent(new Event('change', { bubbles: true }));
    });

    await waitForCondition(() => {
      expect(pack.container.textContent).toContain('Streams directly to E:');
      expect(pack.container.textContent).toContain('bounded RAM');
      const startBtn = findBtn(pack.container, 'Start Packing Now');
      expect(startBtn?.disabled).toBe(false);
    });
  });

  it('supports Per-App Granular Restore Custom Mode across Step 1, Step 2, Preflight, Restore, and UAC Resume', async () => {
    const api = vi.mocked(cloneboxApi);
    api.restartAsAdmin.mockResolvedValue(undefined);

    const insp: PackageInspection = {
      path: 'D:\\Bundles\\MixedBundle.clonebox',
      fileSizeBytes: 300_000_000,
      encrypted: false,
      requiresPassword: false,
      manifest: {
        formatVersion: 1,
        packageName: 'MixedBundle',
        createdAt: '2026-12-17T00:00:00Z',
        machineName: 'SRC',
        osArch: 'x64',
        appIds: ['app-a', 'app-b'],
        apps: [
          {
            id: 'app-a',
            name: 'App Alpha',
            version: '1.0',
            linkedAppIds: [],
            originalInstallLocation: 'C:\\Apps\\Alpha',
            memoryPaths: [
              {
                subkey: 'alpha_cfg',
                label: 'Alpha Config',
                path: '{{APPDATA}}\\Alpha',
                sizeBytes: 5_000_000,
                selectedByDefault: true,
              },
            ],
          },
          {
            id: 'app-b',
            name: 'App Beta',
            version: '2.0',
            linkedAppIds: [],
            originalInstallLocation: 'C:\\Apps\\Beta',
            memoryPaths: [
              {
                subkey: 'beta_saves',
                label: 'Beta Saves',
                path: '{{SAVED_GAMES}}\\Beta',
                sizeBytes: 12_000_000,
                selectedByDefault: true,
              },
            ],
          },
        ],
        heavyDirs: [
          {
            id: 'alpha_cache',
            label: 'Alpha Cache',
            path: 'C:\\Cache\\Alpha',
            sizeBytes: 40_000_000,
            safety: 'relocatable',
          },
          {
            id: 'beta_cache',
            label: 'Beta Cache',
            path: 'C:\\Cache\\Beta',
            sizeBytes: 200_000_000,
            safety: 'relocatable',
          },
        ],
        envVars: [],
        dependencyOrder: ['app-a', 'app-b'],
      },
      blocks: [
        {
          key: 'app-a.runtime',
          appId: 'app-a',
          layer: 'runtime',
          offset: 0,
          compressedSize: 40_000_000,
          uncompressedSize: 80_000_000,
          blake3: 'h1',
          encrypted: false,
        },
        {
          key: 'app-a.memory.alpha_cfg',
          appId: 'app-a',
          layer: 'memory',
          subkey: 'alpha_cfg',
          offset: 1,
          compressedSize: 2_000_000,
          uncompressedSize: 5_000_000,
          blake3: 'h2',
          encrypted: false,
        },
        {
          key: 'app-a.cache.alpha_cache',
          appId: 'app-a',
          layer: 'cache',
          subkey: 'alpha_cache',
          offset: 2,
          compressedSize: 20_000_000,
          uncompressedSize: 40_000_000,
          blake3: 'h3',
          encrypted: false,
        },
        {
          key: 'app-b.runtime',
          appId: 'app-b',
          layer: 'runtime',
          offset: 3,
          compressedSize: 300_000_000,
          uncompressedSize: 600_000_000,
          blake3: 'h4',
          encrypted: false,
        },
        {
          key: 'app-b.memory.beta_saves',
          appId: 'app-b',
          layer: 'memory',
          subkey: 'beta_saves',
          offset: 4,
          compressedSize: 6_000_000,
          uncompressedSize: 12_000_000,
          blake3: 'h5',
          encrypted: false,
        },
        {
          key: 'app-b.cache.beta_cache',
          appId: 'app-b',
          layer: 'cache',
          subkey: 'beta_cache',
          offset: 5,
          compressedSize: 100_000_000,
          uncompressedSize: 200_000_000,
          blake3: 'h6',
          encrypted: false,
        },
      ],
    };

    const preflightReport: PreflightReport = {
      osArch: 'x64',
      targetArch: 'x64',
      archCompatible: true,
      requiresAdmin: true,
      isAdmin: false,
      driveChecks: [],
      runtimes: [],
      lockingProcesses: [],
      conflicts: [],
      warnings: [],
      canProceed: true,
    };

    const restoreRes: RestoreResult = {
      success: true,
      restoredFilesCount: 55,
      restoredRegistryCount: 2,
      updatedEnvCount: 0,
      rolledBack: false,
      durationMs: 700,
      healthChecks: [],
    };

    api.inspectPackage.mockResolvedValue(insp);
    api.getSystemDrives.mockResolvedValue([]);
    api.preflightRestore.mockResolvedValue(preflightReport);
    api.restoreBundle.mockResolvedValue(restoreRes);

    sessionStorage.setItem(
      'clonebox:restore-handoff',
      JSON.stringify({ path: insp.path, mode: 'full' })
    );

    const wizard = mountEl(<RestoreWizardView />);
    await waitForCondition(() => {
      expect(wizard.container.textContent).toContain('Custom Unpack');
    });

    // Switch to Custom Unpack
    clickEl(findBtn(wizard.container, 'Custom Unpack'));
    await waitForCondition(() => {
      expect(wizard.container.querySelector('[data-testid="restore-app-card-app-b"]')).not.toBeNull();
    });

    // Set App Beta to Memory Only
    const betaCard = wizard.container.querySelector('[data-testid="restore-app-card-app-b"]')!;
    clickEl(findExactBtn(betaCard, 'Memory Only'));

    // Next -> Step 2: verify Beta's Cache & Install Root are filtered out while Alpha stays!
    clickEl(findBtn(wizard.container, 'Next'));
    await waitForCondition(() => {
      expect(wizard.container.textContent).toContain('Alpha Cache');
      expect(wizard.container.textContent).not.toContain('Beta Cache');
      expect(wizard.container.textContent).toContain('C:\\Apps\\Alpha');
      expect(wizard.container.textContent).not.toContain('C:\\Apps\\Beta');
    });

    // Next -> Step 3: triggers preflightRestore with per-app appLayerSelections
    clickEl(findBtn(wizard.container, 'Next'));
    await waitForCondition(() => {
      expect(api.preflightRestore).toHaveBeenCalledTimes(1);
      expect(wizard.container.textContent).toContain('Restart as Administrator');
    });

    const preflightCfg = api.preflightRestore.mock.calls[0][0].config;
    expect(preflightCfg.mode).toBe('custom');
    expect(preflightCfg.appLayerSelections?.['app-a']).toEqual({
      includeRuntime: true,
      includeCache: true,
      includeRegistry: true,
      includeShortcuts: true,
      selectedMemorySubkeys: ['alpha_cfg'],
    });
    expect(preflightCfg.appLayerSelections?.['app-b']).toEqual({
      includeRuntime: false,
      includeCache: false,
      includeRegistry: true,
      includeShortcuts: false,
      selectedMemorySubkeys: ['beta_saves'],
    });

    // Trigger UAC Elevation -> verify resumeState preserves appLayerSelections
    clickEl(findBtn(wizard.container, 'Restart as Administrator'));
    await waitForCondition(() => {
      expect(api.restartAsAdmin).toHaveBeenCalledTimes(1);
    });
    const savedResume = api.restartAsAdmin.mock.calls[0]?.[0]?.resumeState?.restoreWizard;
    expect(savedResume).toBeDefined();
    expect(savedResume?.appLayerSelections?.['app-b']?.includeRuntime).toBe(false);

    // Execute Restore -> verify restoreBundle receives exact appLayerSelections
    clickEl(findBtn(wizard.container, 'Start Restore Execution'));
    await waitForCondition(() => {
      expect(api.restoreBundle).toHaveBeenCalledTimes(1);
    });
    const restoreCfg = api.restoreBundle.mock.calls[0]![0].config;
    expect(restoreCfg.appLayerSelections).toEqual(preflightCfg.appLayerSelections);

    wizard.unmount();

    // Also verify UAC resume hydration passes saved appLayerSelections to preflightRestore
    api.inspectPackage.mockClear();
    api.preflightRestore.mockClear();
    useJobStore.getState().setPendingUacResume({
      route: '/restore',
      restoreWizard: savedResume!,
    });

    const resumedWizard = mountEl(<RestoreWizardView />);
    await waitForCondition(() => {
      expect(api.preflightRestore).toHaveBeenCalledTimes(1);
    });
    expect(api.preflightRestore.mock.calls[0][0].config.appLayerSelections).toEqual(
      savedResume?.appLayerSelections
    );
    resumedWizard.unmount();
  });

  it('supports v1.1.0 cached catalog refresh, Confidence/Portability badges, SQLite WAL & Skipped warnings, Batch Purge (>60 apps), and DLL Diagnostics', async () => {
    const api = vi.mocked(cloneboxApi);

    // 1. Unified Cached Catalog + Force Refresh in Explorer
    api.scanInstalledAppsWithOptions
      .mockResolvedValueOnce({
        apps: [
          {
            id: 'sqlitebrowser',
            name: 'DB Browser for SQLite',
            version: '3.13',
            publisher: 'sqlitebrowser',
            installLocation: 'C:\\Program Files\\DB Browser',
            displayIcon: '',
            estimatedSizeBytes: 85_000_000,
            category: 'app',
            linkedAppIds: [],
            isRunning: true,
          },
        ],
        meta: {
          scanTimestamp: '2026-12-18T06:00:00Z',
          lastScanMs: 8,
          fromCache: true,
          totalApps: 1,
        },
      })
      .mockResolvedValue({
        apps: [
          {
            id: 'sqlitebrowser',
            name: 'DB Browser for SQLite',
            version: '3.13',
            publisher: 'sqlitebrowser',
            installLocation: 'C:\\Program Files\\DB Browser',
            displayIcon: '',
            estimatedSizeBytes: 85_000_000,
            category: 'app',
            linkedAppIds: [],
            isRunning: true,
          },
        ],
        meta: {
          scanTimestamp: '2026-12-18T06:01:00Z',
          lastScanMs: 210,
          fromCache: false,
          totalApps: 1,
        },
      });
    api.scanDevStacks.mockResolvedValue([]);
    api.inspectAppFootprint.mockResolvedValue([
      {
        appId: 'sqlitebrowser',
        appName: 'DB Browser for SQLite',
        installLocation: 'C:\\Program Files\\DB Browser',
        runtimeSizeBytes: 85_000_000,
        memoryItems: [
          {
            subkey: 'cfg_confirmed',
            label: 'SQLiteBrowser Config',
            path: 'C:\\Users\\Dev\\AppData\\Roaming\\sqlitebrowser',
            sizeBytes: 4_000_000,
            selectedByDefault: true,
            confidence: 'confirmed',
            reason: 'Matched PE InternalName sqlitebrowser',
          },
          {
            subkey: 'cfg_possible',
            label: 'Legacy Temp Match',
            path: 'C:\\Users\\Dev\\AppData\\Local\\sqlite-tmp',
            sizeBytes: 500_000,
            selectedByDefault: false,
            confidence: 'possible',
            reason: 'Fuzzy name match',
          },
        ],
        cachePaths: [],
        registryKeys: [],
        shortcuts: [],
        envVars: [],
        linkedAppIds: [],
        totalSizeBytes: 89_500_000,
        relocationItems: [],
        portability: {
          warnings: [
            {
              code: 'DPAPI_TOKEN',
              severity: 'warning',
              message: 'Contains Windows DPAPI encrypted credentials tied to current machine.',
            },
          ],
          requiresAdmin: true,
          hasDpapi: true,
          hasServices: false,
          hasCom: false,
          isUwp: false,
          hasDrivers: false,
        },
      },
    ]);

    const explorer = mountEl(<ExplorerPage />);
    await waitForCondition(() => {
      expect(explorer.container.textContent).toContain('Cached • 8ms');
      expect(explorer.container.textContent).toContain('DB Browser for SQLite');
    });

    // Click Refresh -> calls scanInstalledAppsWithOptions({ forceRefresh: true })
    clickEl(findBtn(explorer.container, 'Refresh'));
    await waitForCondition(() => {
      expect(api.scanInstalledAppsWithOptions).toHaveBeenCalledWith({ forceRefresh: true });
      expect(explorer.container.textContent).toContain('Fresh • 210ms');
    });

    // Open Footprint Inspector -> Confidence + Reason + Portability Health
    clickEl(findBtn(explorer.container, 'Inspect Footprint'));
    await waitForCondition(() => {
      const dialog = explorer.container.querySelector('[role="dialog"]');
      expect(dialog).not.toBeNull();
      expect(dialog?.textContent).toContain('Confirmed');
      expect(dialog?.textContent).toContain('Possible');
      expect(dialog?.textContent).toContain('Matched PE InternalName sqlitebrowser');
      expect(dialog?.textContent).toContain('DPAPI Machine-Bound');
    });
    explorer.unmount();

    // 2. Pack Step 2 & Step 3 & Step 4: Confidence/Portability, Running SQLite WAL Warning, Skipped Locked Warning
    api.getAppSettings.mockResolvedValue({
      vaultDir: 'D:\\CloneBoxVault',
      extraVaultDirs: [],
      defaultCompressionLevel: 9,
      closeToTray: false,
      enableNotifications: true,
      customExclusionGlobs: [],
    });
    api.packBundle.mockResolvedValue({
      packagePath: 'D:\\CloneBoxVault\\sqlite.clonebox',
      totalUncompressedBytes: 89_000_000,
      totalCompressedBytes: 30_000_000,
      compressionRatio: 0.66,
      blockCount: 2,
      durationMs: 500,
      encrypted: false,
      skippedLockedFiles: ['C:\\Users\\Dev\\AppData\\Roaming\\sqlitebrowser\\sessions.db-wal'],
    });

    sessionStorage.setItem(
      'clonebox:pack-handoff',
      JSON.stringify({ appIds: ['sqlitebrowser'], mode: 'full' })
    );
    const pack = mountEl(<PackPage />);
    await waitForCondition(() => {
      expect(pack.container.textContent).toContain('DB Browser for SQLite');
    });
    clickEl(findBtn(pack.container, 'Next'));
    await waitForCondition(() => {
      expect(pack.container.textContent).toContain('DPAPI Machine-Bound');
      expect(pack.container.textContent).toContain('Confirmed');
      expect(pack.container.textContent).toContain('Possible');
    });

    clickEl(findBtn(pack.container, 'Next'));
    await waitForCondition(() => {
      expect(pack.container.querySelector('[data-testid="pack-running-wal-warning"]')).not.toBeNull();
      expect(pack.container.textContent).toContain('SQLite WAL');
    });

    clickEl(findBtn(pack.container, 'Start Packing Now'));
    await waitForCondition(() => {
      expect(pack.container.querySelector('[data-testid="pack-skipped-locked-warning"]')).not.toBeNull();
      expect(pack.container.textContent).toContain('sessions.db-wal');
    });
    pack.unmount();

    // 3. Clean Purge (>60 apps visible + Batch Multi-Select Purge with Vault Backup)
    const manyApps: InstalledApp[] = Array.from({ length: 75 }, (_, i) => ({
      id: `app-${i + 1}`,
      name: `Sample App ${i + 1}`,
      version: '1.0',
      publisher: 'Vendor',
      installLocation: `C:\\Apps\\App${i + 1}`,
      displayIcon: '',
      estimatedSizeBytes: 10_000_000,
      category: 'app',
      linkedAppIds: [],
    }));
    api.scanInstalledAppsWithOptions.mockResolvedValue({
      apps: manyApps,
      meta: { scanTimestamp: '2026-12-18T06:05:00Z', lastScanMs: 5, fromCache: true, totalApps: 75 },
    });
    api.inspectAppFootprint.mockImplementation(async ({ appIds }) =>
      appIds.map((id) => ({
        appId: id,
        appName: id,
        installLocation: `C:\\Apps\\${id}`,
        runtimeSizeBytes: 10_000_000,
        memoryItems: [],
        cachePaths: [],
        registryKeys: [],
        shortcuts: [],
        envVars: [],
        linkedAppIds: [],
        totalSizeBytes: 10_000_000,
        relocationItems: [],
      }))
    );
    api.purgeAppsBatch.mockResolvedValue({
      success: true,
      results: [
        { appId: 'app-1', success: true, removedPaths: ['C:\\Apps\\App1'], removedRegistryKeys: [], freedBytes: 10_000_000 },
        { appId: 'app-75', success: true, removedPaths: ['C:\\Apps\\App75'], removedRegistryKeys: [], freedBytes: 10_000_000 },
      ],
      totalFreedBytes: 20_000_000,
      backupPath: 'D:\\CloneBoxVault\\batch_backup.clonebox',
    });

    const purge = mountEl(<CleanPurgeTab />);
    await waitForCondition(() => {
      // App #75 MUST render (previously capped at 60)
      expect(purge.container.textContent).toContain('Sample App 75');
    });

    const cb1 = purge.container.querySelector(
      'input[aria-label="Select Sample App 1 for batch purge"]'
    ) as HTMLInputElement;
    const cb75 = purge.container.querySelector(
      'input[aria-label="Select Sample App 75 for batch purge"]'
    ) as HTMLInputElement;
    clickEl(cb1);
    clickEl(cb75);

    await waitForCondition(() => {
      expect(purge.container.querySelector('[data-testid="batch-purge-panel"]')).not.toBeNull();
    });
    clickEl(findBtn(purge.container, 'Batch Clean Purge (2)'));
    await waitForCondition(() => {
      expect(document.body.textContent).toContain('Confirm Batch Clean Purge');
    });
    clickEl(findBtn(document.body, 'Confirm Batch Purge'));

    await waitForCondition(() => {
      expect(api.purgeAppsBatch).toHaveBeenCalledTimes(1);
      expect(purge.container.querySelector('[data-testid="batch-purge-result"]')).not.toBeNull();
      expect(purge.container.textContent).toContain('D:\\CloneBoxVault\\batch_backup.clonebox');
    });
    purge.unmount();

    // 4. Restore Step 4 PE DLL Diagnostics
    const dllExec = mountEl(
      <Step4Execution
        language="en"
        running={false}
        cancelling={false}
        activeJob={null}
        result={{
          success: true,
          restoredFilesCount: 12,
          restoredRegistryCount: 1,
          updatedEnvCount: 0,
          rolledBack: false,
          durationMs: 420,
          healthChecks: [],
          dllDiagnostics: [
            {
              appId: 'sqlitebrowser',
              executablePath: 'D:\\Apps\\DB Browser\\DB Browser for SQLite.exe',
              missingDlls: ['VCRUNTIME140.dll', 'MSVCP140.dll'],
              suggestedRuntime: 'Microsoft Visual C++ 2015–2022 Redistributable (x64)',
            },
          ],
        }}
        error={null}
        healthCheckResults={[]}
        runningHealthChecks={false}
        onSafeCancel={() => {}}
        onRunHealthChecks={() => {}}
        onRestoreAnother={() => {}}
        onGoToVault={() => {}}
      />
    );
    expect(dllExec.container.querySelector('[data-testid="restore-dll-diagnostics"]')).not.toBeNull();
    expect(dllExec.container.textContent).toContain('VCRUNTIME140.dll');
    expect(dllExec.container.textContent).toContain(
      'Microsoft Visual C++ 2015–2022 Redistributable (x64)'
    );
    dllExec.unmount();

    // 5. DevStacks Portability Guarantees: Visual Studio MSI-bound danger warning vs VS Code 100% Portable
    const { DevStacksGrid } = await import('@/features/explorer/DevStacksGrid');
    const stacksUi = mountEl(
      <DevStacksGrid
        stacks={[
          {
            id: 'visual_studio',
            recipeId: 'visual_studio',
            name: 'Visual Studio IDE & Build Tools',
            description: 'Microsoft Visual Studio 2022 IDE & BuildTools',
            detected: true,
            rootPath: 'C:\\Program Files (x86)\\Microsoft Visual Studio\\2022\\BuildTools',
            heavyDirs: [],
            envVars: [],
            linkedStackIds: ['dotnet'],
            iconKey: 'visual_studio',
            portability: {
              warnings: [
                {
                  code: 'vs_msi_instance_bound',
                  severity: 'danger',
                  message: 'Visual Studio relies on MSI records and Windows Kits.',
                },
              ],
              requiresAdmin: true,
              hasDpapi: false,
              hasServices: false,
              hasCom: true,
              isUwp: false,
              hasDrivers: false,
              isMsiBound: true,
              portabilityTier: 'system_bound',
            },
          },
          {
            id: 'vscode',
            recipeId: 'vscode',
            name: 'Visual Studio Code',
            description: 'VS Code settings & extensions',
            detected: true,
            heavyDirs: [],
            envVars: [],
            linkedStackIds: [],
            iconKey: 'vscode',
            portability: {
              warnings: [],
              requiresAdmin: false,
              hasDpapi: false,
              hasServices: false,
              hasCom: false,
              isUwp: false,
              hasDrivers: false,
              isMsiBound: false,
              portabilityTier: 'portable',
            },
          },
        ]}
        isLoading={false}
        isError={false}
        error={null}
        isDesktopRuntime={false}
        onRetry={() => {}}
        onPackStack={() => {}}
        onInspectStack={() => {}}
        onMoveStack={() => {}}
        onOpenAddCustom={() => {}}
        onRemoveCustomStack={() => {}}
      />
    );
    expect(stacksUi.container.textContent).toContain('Needs extra steps');
    expect(stacksUi.container.textContent).toContain('Detected • Ready');
    // Verify technical MSI warning stays inside Details modal
    clickEl(
      stacksUi.container.querySelector('[data-testid="stack-details-btn-visual_studio"]') as HTMLElement | null ?? undefined
    );
    await waitForCondition(() => {
      expect(document.body.textContent).toContain('Visual Studio is tied to Windows installer records');
    });
    stacksUi.unmount();
  });
});
