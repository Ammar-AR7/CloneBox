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

vi.mock('@/core/ipc/cloneboxApi', () => ({
  isTauriRuntime: () => false,
  cloneboxApi: {
    scanInstalledApps: vi.fn().mockResolvedValue([]),
    scanInstalledAppsWithOptions: vi.fn().mockResolvedValue({
      apps: [],
      meta: { scanTimestamp: '2026-12-20T00:00:00Z', lastScanMs: 5, fromCache: true, totalApps: 0 },
    }),
    scanDevStacks: vi.fn().mockResolvedValue([]),
    inspectAppFootprint: vi.fn().mockResolvedValue([]),
    inspectAppFootprintWithOptions: vi.fn().mockResolvedValue([]),
    getAppSettings: vi.fn().mockResolvedValue({
      vaultDir: 'D:\\Vault',
      extraVaultDirs: [],
      defaultCompressionLevel: 9,
      closeToTray: false,
      enableNotifications: true,
      customExclusionGlobs: [],
      autoCheckUpdates: true,
      updateCheckIntervalMinutes: 30,
    }),
    saveAppSettings: vi.fn(),
    getFileAssociationStatus: vi.fn().mockResolvedValue({ enabled: true }),
    getUacStatus: vi.fn().mockResolvedValue({ isAdmin: true }),
    listEnvBackups: vi.fn().mockResolvedValue([]),
    checkForUpdates: vi.fn(),
    downloadUpdateInstaller: vi.fn(),
    runStoreInstallCommand: vi.fn(),
    onStoreInstallLog: vi.fn().mockResolvedValue(() => {}),
    onJobProgress: vi.fn().mockResolvedValue(() => {}),
    onOpenPackage: vi.fn().mockResolvedValue(() => {}),
    onNavigate: vi.fn().mockResolvedValue(() => {}),
  },
}));

import { cloneboxApi } from '@/core/ipc/cloneboxApi';
import { ExplorerPage } from '@/features/explorer';
import { DevStacksGrid } from '@/features/explorer/DevStacksGrid';
import { InstalledAppsTable } from '@/features/explorer/InstalledAppsTable';
import { Step4Execution } from '@/features/restore/components/Step4Execution';
import { Step3Preflight } from '@/features/restore/components/Step3Preflight';
import { Step2HeavyPaths } from '@/features/restore/components/Step2HeavyPaths';
import { SUPPORTED_DEVSTACK_ICON_KEYS, hasDevStackBrandIcon } from '@/features/explorer/devStackIcons';
import { EngineIntegrationPanel } from '@/features/settings/components/EngineIntegrationPanel';
import { AppShell } from '@/components/layout/AppShell';
import type { DevStack, InstalledApp, PreflightReport } from '@/types/clonebox';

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

describe('v2.1.0 Calm UI: Compact DevStacksGrid, Details Modal, Partial Filter & Smoke Test AI Prompt', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    const api = vi.mocked(cloneboxApi);
    api.onStoreInstallLog.mockResolvedValue(() => {});
    api.getAppSettings.mockResolvedValue({
      vaultDir: 'D:\\Vault',
      extraVaultDirs: [],
      defaultCompressionLevel: 9,
      closeToTray: false,
      enableNotifications: true,
      customExclusionGlobs: [],
      autoCheckUpdates: true,
      updateCheckIntervalMinutes: 30,
    });
    api.getFileAssociationStatus.mockResolvedValue({ enabled: true });
    api.getUacStatus.mockResolvedValue({ isAdmin: true });
    api.listEnvBackups.mockResolvedValue([]);
    useUIStore.setState({ language: 'ar', theme: 'light' });
    useJobStore.setState({ toasts: [], activeJob: null, recentJobs: [], isAdmin: false });
    Object.defineProperty(navigator, 'clipboard', {
      value: { writeText: vi.fn().mockResolvedValue(undefined) },
      configurable: true,
    });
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

  it('renders compact DevStacksGrid card with single status pill, Arabic description, no repeated boilerplate, and opens DevStackDetailsModal with AI prompt', () => {
    const flutterStack: DevStack = {
      id: 'flutter',
      recipeId: 'flutter',
      name: 'Flutter SDK',
      description: 'Flutter & Dart SDK raw English description',
      detected: true,
      detectionStatus: 'detected',
      version: '3.27.0',
      rootPath: 'C:\\src\\flutter',
      heavyDirs: [
        {
          id: 'pub_cache',
          label: 'Pub Cache',
          path: 'C:\\Users\\Alice\\AppData\\Local\\Pub\\Cache',
          sizeBytes: 1_500_000_000,
          safety: 'relocatable_with_remap',
          envVarName: 'PUB_CACHE',
        },
        {
          id: 'empty_cache',
          label: 'Empty Cache',
          path: 'C:\\Users\\Alice\\.empty',
          sizeBytes: 0,
          safety: 'relocatable',
        },
      ],
      envVars: [{ scope: 'user', name: 'PUB_CACHE', value: 'C:\\Pub', isPathList: false, matchedTokens: [] }],
      linkedStackIds: ['android_sdk'],
      iconKey: 'flutter',
      portability: {
        warnings: [],
        requiresAdmin: false,
        hasDpapi: false,
        hasServices: false,
        hasCom: false,
        isUwp: false,
        hasDrivers: false,
        portabilityTier: 'portable',
        verdict: {
          successConfidence: 'high',
          successRangeLabel: '90–98%',
          recommendation: 'recommended',
          willWorkItems: ['FLUTTER_ROOT configured automatically'],
          limitationsItems: ['Run flutter doctor --android-licenses on new PC'],
        },
      },
    };

    const view = mountEl(
      <DevStacksGrid
        stacks={[flutterStack]}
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

    // Reassurance note appears ONCE in top slim bar, NOT inside card
    expect(view.container.querySelector('[data-testid="stacks-reassurance-bar"]')).not.toBeNull();
    const card = view.container.querySelector('[data-testid="dev-stack-card-flutter"]');
    expect(card).not.toBeNull();
    expect(card!.textContent).toContain('مكتشفة • جاهزة للنقل');
    expect(card!.textContent).toContain('إطار Flutter وDart');
    expect(card!.textContent).not.toContain('التغليف آمن ويقرأ الملفات فقط');
    expect(card!.textContent).not.toContain('Empty Cache');

    // Open Details Modal
    clickEl(view.container.querySelector('[data-testid="stack-details-btn-flutter"]'));
    const modal = document.body.querySelector('[data-testid="dev-stack-details-modal"]');
    expect(modal).not.toBeNull();
    expect(modal!.querySelector('[data-testid="flutter-automation-strip"]')).not.toBeNull();
    expect(modal!.textContent).not.toContain('Empty Cache');

    // Toggle empty dirs visible
    clickEl(modal!.querySelector('[data-testid="toggle-empty-dirs-btn"]'));
    expect(modal!.textContent).toContain('Empty Cache');

    // Copy AI prompt button
    const copyAiBtn = modal!.querySelector('[data-testid="copy-ai-prompt-btn"]');
    expect(copyAiBtn).not.toBeNull();
    clickEl(copyAiBtn);
    expect(navigator.clipboard.writeText).toHaveBeenCalledTimes(1);
    const copiedPrompt = vi.mocked(navigator.clipboard.writeText).mock.calls[0][0];
    expect(copiedPrompt).toContain('Flutter SDK');
    expect(copyAiBtn!.textContent).toContain('تم النسخ');
  });

  it('Explorer separates partial leftover stacks under ملفات متبقية (ناقصة) filter pill', async () => {
    const api = vi.mocked(cloneboxApi);
    const detectedNode: DevStack = {
      id: 'node_nodered',
      recipeId: 'node_nodered',
      name: 'Node.js',
      description: 'Node runtime',
      detected: true,
      detectionStatus: 'detected',
      heavyDirs: [],
      envVars: [],
      linkedStackIds: [],
      iconKey: 'node',
    };
    const partialAndroid: DevStack = {
      id: 'android_sdk',
      recipeId: 'android_sdk',
      name: 'Android SDK & Gradle',
      description: 'Android SDK',
      detected: false,
      detectionStatus: 'partial',
      detectionNote: 'Found leftover ~/.android or cache files only; Android SDK (platforms/build-tools/platform-tools) is missing',
      heavyDirs: [],
      envVars: [],
      linkedStackIds: [],
      iconKey: 'android_sdk',
    };
    const missingDocker: DevStack = {
      id: 'docker',
      recipeId: 'docker',
      name: 'Docker Desktop',
      description: 'Docker',
      detected: false,
      detectionStatus: 'not_detected',
      heavyDirs: [],
      envVars: [],
      linkedStackIds: [],
      iconKey: 'docker',
    };

    api.scanDevStacks.mockResolvedValue([detectedNode, partialAndroid, missingDocker]);

    const explorer = mountEl(<ExplorerPage />);
    await waitForCondition(() => {
      expect(explorer.container.textContent).toContain('بيئات التطوير');
    });

    const stacksTab = Array.from(explorer.container.querySelectorAll('button')).find((b) =>
      b.textContent?.includes('بيئات التطوير')
    );
    clickEl(stacksTab);

    await waitForCondition(() => {
      expect(explorer.container.textContent).toContain('Node.js');
    });
    // Default "مكتشفة" excludes partial & not_detected
    expect(explorer.container.textContent).not.toContain('Android SDK & Gradle');
    expect(explorer.container.textContent).not.toContain('Docker Desktop');

    // Switch to "ملفات متبقية (ناقصة)"
    clickEl(explorer.container.querySelector('[data-testid="stack-filter-partial"]'));
    await waitForCondition(() => {
      expect(explorer.container.querySelector('[data-testid="dev-stack-card-android_sdk"]')).not.toBeNull();
      expect(explorer.container.querySelector('[data-testid="dev-stack-card-node_nodered"]')).toBeNull();
      expect(explorer.container.querySelector('[data-testid="dev-stack-card-docker"]')).toBeNull();
    });

    // Switch to "الكل"
    clickEl(explorer.container.querySelector('[data-testid="stack-filter-all"]'));
    await waitForCondition(() => {
      expect(explorer.container.querySelector('[data-testid="dev-stack-card-node_nodered"]')).not.toBeNull();
      expect(explorer.container.querySelector('[data-testid="dev-stack-card-android_sdk"]')).not.toBeNull();
      expect(explorer.container.querySelector('[data-testid="dev-stack-card-docker"]')).not.toBeNull();
    });
  });

  it('Step4Execution shows Auto-Repair + Fix Guide + Copy AI Prompt when flutter doctor smoke check fails', () => {
    const onAutoRepair = vi.fn();
    const view = mountEl(
      <Step4Execution
        language="ar"
        running={false}
        cancelling={false}
        activeJob={null}
        result={{
          success: true,
          restoredFilesCount: 15,
          restoredRegistryCount: 2,
          updatedEnvCount: 3,
          rolledBack: false,
          durationMs: 900,
          healthChecks: [],
          smokeTests: [
            {
              id: 'flutter_doctor',
              label: 'Flutter Doctor Check',
              passed: false,
              output: '[!] Android toolchain - Android license status unknown',
              exitCode: 1,
              repairable: true,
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

    clickEl(view.container.querySelector('[data-testid="step4-auto-repair-btn"]'));
    expect(onAutoRepair).toHaveBeenCalledTimes(1);

    clickEl(view.container.querySelector('[data-testid="smoke-guide-toggle-flutter_doctor"]'));
    expect(view.container.textContent).toContain('flutter doctor --android-licenses');

    const copyBtn = view.container.querySelector('[data-testid="smoke-copy-ai-flutter_doctor"]');
    clickEl(copyBtn);
    expect(navigator.clipboard.writeText).toHaveBeenCalledTimes(1);
    const prompt = vi.mocked(navigator.clipboard.writeText).mock.calls[0][0];
    expect(prompt).toContain('Flutter Doctor Check');
    expect(prompt).toContain('Android license status unknown');
  });

  it('InstalledAppsTable removes nested fixed-height scroll box and uses compact row density', () => {
    const sampleApps: InstalledApp[] = [
      {
        id: 'app-1',
        name: 'Visual Studio Code',
        version: '1.96.0',
        publisher: 'Microsoft',
        installLocation: 'C:\\Program Files\\Microsoft VS Code',
        displayIcon: '',
        estimatedSizeBytes: 350_000_000,
        category: 'dev_stack',
        linkedAppIds: [],
      },
      {
        id: 'app-2',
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

    const view = mountEl(
      <InstalledAppsTable
        apps={sampleApps}
        selectedIds={new Set()}
        appNameById={new Map()}
        isLoading={false}
        isError={false}
        error={null}
        isDesktopRuntime={true}
        onRetry={vi.fn()}
        onToggleSelect={vi.fn()}
        onToggleSelectAllFiltered={vi.fn()}
        onPackFull={vi.fn()}
        onPackMemory={vi.fn()}
        onMoveDrive={vi.fn()}
        onInspect={vi.fn()}
      />
    );

    expect(view.container.innerHTML).not.toContain('max-h-[640px]');
    expect(view.container.innerHTML).not.toContain('h-[calc(100vh-350px)]');
    expect(view.container.querySelector('[data-testid="installed-apps-rows"]')?.innerHTML).toContain(
      'py-1.5'
    );
    expect(view.container.textContent).toContain('Visual Studio Code');
    expect(view.container.textContent).toContain('VLC Media Player');
  });

  it('EngineIntegrationPanel renders auto-update controls and AppShell shows sleek update banner', async () => {
    const api = vi.mocked(cloneboxApi);
    api.checkForUpdates.mockResolvedValue({
      checkedAt: '2026-12-20T12:00:00Z',
      currentVersion: '2.0.0',
      latestVersion: '2.1.0',
      updateAvailable: true,
      releaseName: 'CloneBox v2.1.0 Calm UI',
      releaseUrl: 'https://github.com/Ammar-AR7/CloneBox/releases/tag/v2.1.0',
      releaseNotes: 'Added Flutter full auto-repair and compact Explorer.',
      preferredAsset: {
        name: 'CloneBox_2.1.0_x64-setup.exe',
        downloadUrl: 'https://github.com/Ammar-AR7/CloneBox/releases/download/v2.1.0/CloneBox_2.1.0_x64-setup.exe',
        sizeBytes: 12_000_000,
      },
      assets: [],
    });

    const settingsView = mountEl(<EngineIntegrationPanel />);
    await waitForCondition(() => {
      expect(settingsView.container.querySelector('[data-testid="settings-auto-update-card"]')).not.toBeNull();
    });

    clickEl(settingsView.container.querySelector('[data-testid="check-updates-now-btn"]'));
    await waitForCondition(() => {
      expect(api.checkForUpdates).toHaveBeenCalledTimes(1);
      expect(settingsView.container.querySelector('[data-testid="settings-update-result"]')?.textContent).toContain(
        'v2.1.0'
      );
    });
    settingsView.unmount();

    // AppShell displays sleek update banner from store
    const shell = mountEl(
      <AppShell>
        <div>Body</div>
      </AppShell>
    );
    await waitForCondition(() => {
      const banner = shell.container.querySelector('[data-testid="app-update-banner"]');
      expect(banner).not.toBeNull();
      expect(banner?.textContent).toContain('v2.1.0');
      expect(banner?.textContent).toContain('تحميل وتثبيت');
    });
  });

  it('Step3Preflight renders Microsoft Store apps card with installed badge, winget auto-install, copy command, re-scan, and live console', async () => {
    const api = vi.mocked(cloneboxApi);
    const onRerunPreflight = vi.fn();
    api.runStoreInstallCommand.mockResolvedValue({
      appId: 'msstore::WhatsApp',
      success: true,
      exitCode: 0,
      commandPreview: 'winget install --id "9NKSQGP7F2NH" --source msstore --accept-package-agreements --accept-source-agreements',
      output: 'Found WhatsApp [9NKSQGP7F2NH]\nSuccessfully installed',
    });

    const report: PreflightReport = {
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
      existingApps: [
        {
          appId: 'msstore::Spotify',
          appName: 'Spotify',
          alreadyInstalled: true,
          installedVersion: '1.2.50',
          isRunning: false,
          isStoreApp: true,
          packageFamilyName: 'SpotifyAB.SpotifyMusic_zpdnekdrzrea0',
        },
        {
          appId: 'msstore::WhatsApp',
          appName: 'WhatsApp',
          alreadyInstalled: false,
          isRunning: false,
          isStoreApp: true,
          packageFamilyName: '5319275A.WhatsAppDesktop_cv1g1gvanyjgm',
          storeProductId: '9NKSQGP7F2NH',
        },
      ],
    };

    const view = mountEl(
      <Step3Preflight
        language="ar"
        report={report}
        loading={false}
        error={null}
        elevating={false}
        terminating={false}
        conflictPolicy="overwrite_with_backup"
        onConflictPolicyChange={vi.fn()}
        onRerunPreflight={onRerunPreflight}
        onElevateAdmin={vi.fn()}
        onKillLockingProcesses={vi.fn()}
      />
    );

    const card = view.container.querySelector('[data-testid="step3-store-apps-card"]');
    expect(card).not.toBeNull();

    const spotifyRow = card!.querySelector('[data-testid="store-app-row-msstore::Spotify"]');
    expect(spotifyRow?.textContent).toContain('مثبّت بالفعل');

    const waRow = card!.querySelector('[data-testid="store-app-row-msstore::WhatsApp"]');
    expect(waRow?.textContent).toContain('تثبيت تلقائي الآن (winget)');
    expect(waRow?.textContent).toContain('نسخ الأمر');
    expect(waRow?.textContent).toContain('إعادة الفحص');

    // Copy command
    clickEl(waRow?.querySelector('[data-testid="store-copy-btn-msstore::WhatsApp"]'));
    expect(navigator.clipboard.writeText).toHaveBeenCalledWith(
      expect.stringContaining('winget install --id "9NKSQGP7F2NH" --source msstore')
    );

    // Auto-Install triggers winget command, renders console output, and auto re-runs preflight
    clickEl(waRow?.querySelector('[data-testid="store-install-btn-msstore::WhatsApp"]'));
    await waitForCondition(() => {
      expect(api.runStoreInstallCommand).toHaveBeenCalledWith({
        appId: 'msstore::WhatsApp',
        packageName: 'WhatsApp',
        storeProductId: '9NKSQGP7F2NH',
        wingetHint: undefined,
      });
      const consoleEl = waRow?.querySelector('[data-testid="store-install-console-msstore::WhatsApp"]');
      expect(consoleEl?.textContent).toContain('Successfully installed');
      expect(onRerunPreflight).toHaveBeenCalledTimes(1);
    });
  });

  it('Step2HeavyPaths hides unrelated heavy dirs and ENV vars in custom restore mode', () => {
    const view = mountEl(
      <Step2HeavyPaths
        language="ar"
        inspection={{
          path: 'C:\\Vault\\dev.clonebox',
          fileSizeBytes: 5_000_000_000,
          encrypted: false,
          requiresPassword: false,
          manifest: {
            formatVersion: 1,
            packageName: 'DevBundle',
            createdAt: '2026-12-22T00:00:00Z',
            machineName: 'PC',
            osArch: 'x86_64',
            appIds: ['flutter', 'android_studio', 'android_sdk'],
            apps: [
              {
                id: 'flutter',
                name: 'Flutter SDK',
                recipeId: 'flutter',
                linkedAppIds: [],
                originalInstallLocation: 'C:\\src\\flutter',
                memoryPaths: [],
              },
              {
                id: 'android_studio',
                name: 'Android Studio',
                recipeId: 'android_studio',
                linkedAppIds: [],
                originalInstallLocation: 'C:\\Program Files\\Android\\Android Studio',
                memoryPaths: [],
              },
              {
                id: 'android_sdk',
                name: 'Android SDK & Gradle',
                recipeId: 'android_sdk',
                linkedAppIds: [],
                originalInstallLocation: 'C:\\Users\\AMMAR\\AppData\\Local\\Android\\Sdk',
                memoryPaths: [
                  {
                    subkey: 'android_avd',
                    label: 'Android AVDs & Config',
                    path: 'C:\\Users\\AMMAR\\.android',
                    sizeBytes: 62_000_000,
                    selectedByDefault: true,
                  },
                ],
              },
            ],
            heavyDirs: [
              {
                id: 'flutter_install',
                label: 'Flutter Complete Ecosystem (Install Root)',
                path: 'C:\\src\\flutter',
                sizeBytes: 3_190_000_000,
                safety: 'relocatable',
              },
              {
                id: 'flutter_pub_cache',
                label: 'Pub Cache',
                path: 'C:\\Users\\AMMAR\\AppData\\Local\\Pub\\Cache',
                sizeBytes: 1_550_000_000,
                safety: 'relocatable_with_remap',
                envVarName: 'PUB_CACHE',
              },
              {
                id: 'android_studio_config',
                label: 'Android Studio Settings & Plugins',
                path: 'C:\\Users\\AMMAR\\AppData\\Roaming\\Google\\AndroidStudio2025.1.3',
                sizeBytes: 206_000_000,
                safety: 'relocatable',
              },
              {
                id: 'android_studio_cache',
                label: 'Android Studio System Cache',
                path: 'C:\\Users\\AMMAR\\AppData\\Local\\Google\\AndroidStudio2025.1.3',
                sizeBytes: 517_000_000,
                safety: 'relocatable',
              },
              {
                id: 'android_avd',
                label: 'Android AVDs & Config',
                path: 'C:\\Users\\AMMAR\\.android',
                sizeBytes: 62_000_000,
                safety: 'relocatable_with_remap',
                envVarName: 'ANDROID_USER_HOME',
              },
            ],
            envVars: [
              {
                scope: 'user',
                name: 'PUB_CACHE',
                value: 'C:\\Users\\AMMAR\\AppData\\Local\\Pub\\Cache',
                isPathList: false,
                matchedTokens: [],
              },
              {
                scope: 'user',
                name: 'ANDROID_USER_HOME',
                value: 'C:\\Users\\AMMAR\\.android',
                isPathList: false,
                matchedTokens: [],
              },
            ],
            dependencyOrder: ['flutter', 'android_studio', 'android_sdk'],
          },
          blocks: [
            {
              key: 'flutter.runtime',
              appId: 'flutter',
              layer: 'runtime',
              offset: 0,
              compressedSize: 100,
              uncompressedSize: 3_190_000_000,
              blake3: 'b1',
              encrypted: false,
            },
            {
              key: 'flutter.cache',
              appId: 'flutter',
              layer: 'cache',
              offset: 100,
              compressedSize: 100,
              uncompressedSize: 1_550_000_000,
              blake3: 'b2',
              encrypted: false,
            },
            {
              key: 'android_sdk.memory.android_avd',
              appId: 'android_sdk',
              layer: 'memory',
              subkey: 'android_avd',
              offset: 200,
              compressedSize: 100,
              uncompressedSize: 62_000_000,
              blake3: 'b3',
              encrypted: false,
            },
          ],
        }}
        drives={[]}
        selectedAppIds={['android_sdk']}
        mode="custom"
        includeRuntime={false}
        includeCache={false}
        selectedMemorySubkeys={{ android_sdk: ['android_avd'] }}
        appLayerSelections={{
          android_sdk: {
            includeRuntime: false,
            includeCache: false,
            includeRegistry: false,
            includeShortcuts: false,
            selectedMemorySubkeys: ['android_avd'],
          },
        }}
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

    const text = view.container.textContent ?? '';
    expect(text).toContain('android_avd');
    expect(text).toContain('0 مجلدات ثقيلة');
    expect(text).toContain('1 متغيرات بيئة');
    expect(text).toContain('ANDROID_USER_HOME');
    expect(text).not.toContain('Flutter Complete Ecosystem (Install Root)');
    expect(text).not.toContain('Android Studio Settings & Plugins');
    expect(text).not.toContain('Android Studio System Cache');
    expect(text).not.toContain('C:\\Users\\AMMAR\\AppData\\Local\\Pub\\Cache');
  });

  it('DevStacksGrid renders brand SVG icons for all 21 supported dev stacks', () => {
    expect(SUPPORTED_DEVSTACK_ICON_KEYS.length).toBe(21);
    for (const key of SUPPORTED_DEVSTACK_ICON_KEYS) {
      expect(hasDevStackBrandIcon(key)).toBe(true);
    }

    const view = mountEl(
      <DevStacksGrid
        stacks={[
          {
            id: 'flutter',
            recipeId: 'flutter',
            name: 'Flutter',
            description: 'Flutter SDK',
            detected: true,
            heavyDirs: [],
            envVars: [],
            linkedStackIds: [],
            iconKey: 'flutter',
            detectionStatus: 'detected',
          },
          {
            id: 'java_jdk',
            recipeId: 'java_jdk',
            name: 'Java / JDK',
            description: 'Java JDK',
            detected: true,
            heavyDirs: [],
            envVars: [],
            linkedStackIds: [],
            iconKey: 'java_jdk',
            detectionStatus: 'detected',
          },
        ]}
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

    expect(view.container.querySelector('[data-devstack-icon="flutter"]')).not.toBeNull();
    expect(view.container.querySelector('[data-devstack-icon="java_jdk"]')).not.toBeNull();
  });

  it('AppShell captures full page state from uacResumeProvider when elevating to Admin', async () => {
    const api = cloneboxApi as unknown as {
      restartAsAdmin: ReturnType<typeof vi.fn>;
    };
    api.restartAsAdmin = vi.fn().mockResolvedValue(undefined);
    useJobStore.getState().setIsAdmin(false);

    const unregister = useJobStore.getState().registerUacResumeProvider(() => ({
      route: '/restore',
      restoreWizard: {
        packagePath: 'D:\\Backups\\App.clonebox',
        currentStep: 2,
        mode: 'custom',
        selectedAppIds: ['android_sdk'],
        includeRuntime: false,
        includeCache: false,
        selectedMemorySubkeys: { android_sdk: ['android_avd'] },
        heavyDirOverrides: {},
        installRootOverrides: {},
        memoryDirOverrides: {},
        linkRelocatedPaths: true,
        conflictPolicy: 'overwrite_with_backup',
        updateEnv: true,
        rebuildShortcuts: true,
      },
    }));

    const view = mountEl(
      <AppShell>
        <div>workspace</div>
      </AppShell>
    );

    const adminBtn = view.container.querySelector(
      'button[title="تشغيل كمسؤول"]'
    ) as HTMLButtonElement | null ?? Array.from(view.container.querySelectorAll('button')).find((b) =>
      /(مسؤول|Admin|Elevate)/i.test(b.getAttribute('title') || b.textContent || '')
    );
    expect(adminBtn).toBeDefined();
    await act(async () => {
      adminBtn?.click();
    });

    expect(api.restartAsAdmin).toHaveBeenCalledTimes(1);
    const callArgs = api.restartAsAdmin.mock.calls[0][0];
    expect(callArgs.resumeState?.restoreWizard?.packagePath).toBe('D:\\Backups\\App.clonebox');
    expect(callArgs.resumeState?.restoreWizard?.currentStep).toBe(2);
    expect(callArgs.args).toEqual(['D:\\Backups\\App.clonebox']);
    unregister();
  });
});
