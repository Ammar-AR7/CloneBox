import React, { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { useUIStore } from '@/core/store/useUIStore';
import { useJobStore } from '@/core/store/useJobStore';
import { APP_VERSION } from '@/core/i18n/translations';
import {
  getPortabilityCopyBundle,
  localizePortabilityWarning,
  resolvePortabilityTone,
} from '@/core/i18n/portabilityMessages';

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
    convertPackageToInstallerFolder: vi.fn(),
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
import { AppShell } from '@/components/layout/AppShell';
import { EngineIntegrationPanel } from '@/features/settings/components/EngineIntegrationPanel';
import { DevStacksGrid } from '@/features/explorer/DevStacksGrid';
import { FootprintInspectorModal } from '@/features/explorer/FootprintInspectorModal';
import { StepLayers } from '@/features/pack/StepLayers';
import { StepProgress } from '@/features/pack/StepProgress';
import { PackPage } from '@/features/pack';
import { RestoreWizardView } from '@/features/restore';
import { VaultPage } from '@/features/vault';
import type {
  AppFootprint,
  AppSettings,
  DevStack,
  InstalledApp,
  PackageInspection,
  PackResult,
  VaultPackageSummary,
} from '@/types/clonebox';

const mountedRoots: Array<{ root: Root; container: HTMLElement }> = [];

function mountEl(ui: React.ReactElement, withQuery = true) {
  const container = document.createElement('div');
  document.body.appendChild(container);
  const root = createRoot(container);
  const qc = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  });
  act(() => {
    root.render(withQuery ? <QueryClientProvider client={qc}>{ui}</QueryClientProvider> : ui);
  });
  mountedRoots.push({ root, container });
  return { container };
}

async function waitForCondition(check: () => void, timeoutMs = 4000): Promise<void> {
  const start = Date.now();
  let lastError: unknown;
  while (Date.now() - start < timeoutMs) {
    try {
      check();
      return;
    } catch (err) {
      lastError = err;
      await act(async () => {
        await new Promise((r) => setTimeout(r, 20));
      });
    }
  }
  throw lastError instanceof Error ? lastError : new Error('Condition timed out');
}

function clickEl(el: Element | null | undefined) {
  if (!el) throw new Error('Expected clickable element');
  act(() => {
    el.dispatchEvent(new MouseEvent('click', { bubbles: true }));
  });
}

function findBtn(container: HTMLElement, text: string): HTMLButtonElement | null {
  const btns = Array.from(container.querySelectorAll('button'));
  return (
    (btns.find((b) => (b.textContent || '').includes(text)) as HTMLButtonElement | undefined) ??
    null
  );
}

describe('v1.2.0 Features: Dynamic Version, Localized Portability, Installer Folder & >3.8GB Guard', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    vi.mocked(cloneboxApi.openInExplorer).mockResolvedValue(undefined);
    vi.mocked(cloneboxApi.onJobProgress).mockResolvedValue(() => {});
    vi.mocked(cloneboxApi.onOpenPackage).mockResolvedValue(() => {});
    vi.mocked(cloneboxApi.onNavigate).mockResolvedValue(() => {});
    vi.mocked(cloneboxApi.checkLockingProcesses).mockResolvedValue([]);
    vi.mocked(cloneboxApi.getUacStatus).mockResolvedValue({ isAdmin: true });
    vi.mocked(cloneboxApi.getFileAssociationStatus).mockResolvedValue({
      enabled: true,
      registeredCommand: 'clonebox.exe "%1"',
    });
    vi.mocked(cloneboxApi.getAppSettings).mockResolvedValue({
      vaultDir: 'D:\\CloneBoxVault',
      extraVaultDirs: [],
      defaultCompressionLevel: 6,
      closeToTray: false,
      enableNotifications: true,
      customExclusionGlobs: [],
    });
    vi.mocked(cloneboxApi.getSystemDrives).mockResolvedValue([
      { letter: 'C:', label: 'System', fileSystem: 'NTFS', totalBytes: 512e9, freeBytes: 100e9 },
      { letter: 'D:', label: 'Data', fileSystem: 'NTFS', totalBytes: 2048e9, freeBytes: 1000e9 },
    ]);
    sessionStorage.clear();
    localStorage.clear();
    useUIStore.setState({
      language: 'en',
      theme: 'light',
      sidebarCollapsed: false,
    });
    useJobStore.setState({
      activeJob: null,
      toasts: [],
      isAdmin: true,
      pendingPackagePath: null,
      packSession: null,
      restoreSession: null,
    });
  });

  afterEach(() => {
    while (mountedRoots.length > 0) {
      const item = mountedRoots.pop()!;
      try {
        act(() => {
          item.root.unmount();
        });
      } catch {
        // Ignore already unmounted root
      }
      item.container.remove();
    }
  });

  it('renders dynamic APP_VERSION across AppShell and EngineIntegrationPanel (no stale v1.0.4)', async () => {
    expect(APP_VERSION).toBe('2.1.1');

    const shell = mountEl(
      <AppShell>
        <div>workspace</div>
      </AppShell>
    );
    await waitForCondition(() => {
      expect(shell.container.textContent).toContain(`CloneBox v${APP_VERSION}`);
      expect(shell.container.textContent).not.toContain('v1.0.4');
    });

    const settingsPanel = mountEl(<EngineIntegrationPanel />);
    await waitForCondition(() => {
      expect(settingsPanel.container.textContent).toContain(`v${APP_VERSION}`);
      expect(settingsPanel.container.textContent).not.toContain('v1.0.4');
    });
  });

  it('localizes all portability warnings into plain AR/EN and renders android_emulator_driver calmly with collapsible tech details', async () => {
    const allCodes = [
      'dpapi_machine_bound',
      'dpapi_token',
      'com_clsid',
      'requires_admin',
      'kernel_driver_anticheat',
      'android_emulator_driver',
      'vs_msi_instance_bound',
      'vsconfig_available',
      'wsl_hyperv_bound',
      'wsl_export_hint',
      'db_service_bound',
      'python_venv_hardcoded',
      'msvc_linker_dependency',
      'ssh_device_trust',
      'uwp_sandbox',
      'windows_service',
      'env_path_remap',
      'unknown_custom_code',
    ];

    for (const code of allCodes) {
      const arLoc = localizePortabilityWarning(
        { code, severity: 'info', message: `raw ${code}` },
        'ar'
      );
      const enLoc = localizePortabilityWarning(
        { code, severity: 'info', message: `raw ${code}` },
        'en'
      );
      expect(arLoc.plainSummary.trim().length).toBeGreaterThan(15);
      expect(enLoc.plainSummary.trim().length).toBeGreaterThan(15);
      expect(arLoc.plainSummary).not.toContain(`[${code}]`);
    }

    const androidPortability: DevStack['portability'] = {
      isMsiBound: false,
      isUwp: false,
      hasServices: false,
      hasDrivers: false,
      hasDpapi: false,
      hasCom: false,
      requiresAdmin: false,
      portabilityTier: 'relocatable_remap',
      warnings: [
        {
          code: 'android_emulator_driver',
          severity: 'info',
          message: 'Raw driver message: aehd.sys / intelhaxm.sys detected',
        },
      ],
    };

    // Must never resolve to red danger for android_emulator_driver
    expect(resolvePortabilityTone(androidPortability, 'relocatable_remap')).toBe('warning');

    useUIStore.setState({ language: 'ar' });
    const arCopy = getPortabilityCopyBundle('ar');

    const androidStack: DevStack = {
      id: 'android_sdk',
      recipeId: 'android_sdk',
      name: 'Android SDK & Emulator',
      description: 'SDK',
      detected: true,
      version: '35',
      rootPath: 'C:\\Android\\Sdk',
      heavyDirs: [],
      envVars: [],
      linkedStackIds: [],
      iconKey: 'android_sdk',
      isCustom: false,
      portability: androidPortability,
    };

    const grid = mountEl(
      <DevStacksGrid
        stacks={[androidStack]}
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

    await waitForCondition(() => {
      expect(grid.container.textContent).toContain(arCopy.reassuringHeader);
      expect(grid.container.textContent).toContain('Android SDK');
      expect(grid.container.textContent).not.toContain('aehd.sys / intelhaxm.sys detected');
    });

    // Calm container, NOT rose/red danger; open Details modal to inspect tech details
    expect(grid.container.innerHTML).not.toContain('border-rose-500');
    expect(grid.container.textContent).not.toContain('Drivers / Anti-Cheat');

    clickEl(grid.container.querySelector('[data-testid="stack-details-btn-android_sdk"]'));
    await waitForCondition(() => {
      expect(document.body.querySelector('[data-testid="dev-stack-details-modal"]')).not.toBeNull();
    });

    const techToggle = findBtn(document.body, arCopy.showTechLabel);
    expect(techToggle).not.toBeNull();
    clickEl(techToggle);

    await waitForCondition(() => {
      expect(document.body.textContent).toContain('[android_emulator_driver]');
      expect(document.body.textContent).toContain('aehd.sys / intelhaxm.sys detected');
    });

    // Also verify StepLayers & FootprintInspectorModal render calm notice + toggle
    const androidFp: AppFootprint = {
      appId: 'android_sdk',
      appName: 'Android SDK & Emulator',
      version: '35',
      installLocation: 'C:\\Android\\Sdk',
      runtimeSizeBytes: 1_000_000,
      memoryItems: [],
      cachePaths: [],
      registryKeys: [],
      shortcuts: [],
      envVars: [],
      linkedAppIds: [],
      totalSizeBytes: 1_000_000,
      relocationItems: [],
      portability: androidPortability,
    };

    const layersView = mountEl(
      <StepLayers
        footprints={[androidFp]}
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
        appLayerSelections={{}}
        onChangeAppLayerSelection={vi.fn()}
        exclusionGlobs={[]}
        onChangeExclusionGlobs={vi.fn()}
      />
    );
    expect(layersView.container.textContent).toContain(arCopy.reassuringHeader);
    expect(layersView.container.innerHTML).not.toContain('border-rose-500');

    const api = vi.mocked(cloneboxApi);
    api.inspectAppFootprint.mockResolvedValue([androidFp]);
    const inspector = mountEl(
      <FootprintInspectorModal
        target={{ id: 'android_sdk', name: 'Android SDK & Emulator' }}
        onClose={vi.fn()}
        appNameById={new Map([['android_sdk', 'Android SDK & Emulator']])}
      />
    );
    await waitForCondition(() => {
      expect(inspector.container.textContent).toContain(arCopy.reassuringHeader);
      expect(inspector.container.innerHTML).not.toContain('border-rose-500');
    });
  });

  it('auto-switches >3.5 GiB exe_only selection to installer_folder and renders StepProgress installerDirPath + BiDi RTL', async () => {
    const api = vi.mocked(cloneboxApi);
    const settings: AppSettings = {
      vaultDir: 'D:\\CloneBoxVault',
      extraVaultDirs: [],
      defaultCompressionLevel: 1,
      closeToTray: false,
      enableNotifications: true,
      customExclusionGlobs: [],
    };
    const hugeApp: InstalledApp = {
      id: 'flutter_sdk',
      name: 'Flutter SDK',
      version: '3.24',
      publisher: 'Google',
      installLocation: 'C:\\src\\flutter',
      displayIcon: '',
      estimatedSizeBytes: 25_000_000_000,
      category: 'dev_stack',
      linkedAppIds: [],
      appGroup: 'dev',
      isRunning: false,
    };
    const hugeFp: AppFootprint = {
      appId: 'flutter_sdk',
      appName: 'Flutter SDK',
      version: '3.24',
      installLocation: 'C:\\src\\flutter',
      runtimeSizeBytes: 25_000_000_000,
      memoryItems: [],
      cachePaths: [],
      registryKeys: [],
      shortcuts: [],
      envVars: [],
      linkedAppIds: [],
      totalSizeBytes: 25_000_000_000,
      relocationItems: [],
    };

    api.getAppSettings.mockResolvedValue(settings);
    api.scanInstalledApps.mockResolvedValue([hugeApp]);
    api.scanDevStacks.mockResolvedValue([]);
    api.inspectAppFootprint.mockResolvedValue([hugeFp]);
    api.packBundle.mockResolvedValue({
      packagePath: 'D:\\CloneBoxVault\\flutter-sdk\\flutter-sdk.clonebox',
      sfxPath: 'D:\\CloneBoxVault\\flutter-sdk\\flutter-sdk-Setup.exe',
      installerDirPath: 'D:\\CloneBoxVault\\flutter-sdk',
      oversizeSfxRerouted: true,
      totalUncompressedBytes: 25_000_000_000,
      totalCompressedBytes: 16_800_000_000,
      outputFileBytes: 16_800_000_000,
      sfxFileBytes: 7_500_000,
      compressionRatio: 0.33,
      blockCount: 16,
      durationMs: 4200,
      encrypted: false,
    });

    useUIStore.setState({ language: 'ar' });
    sessionStorage.setItem(
      'clonebox:pack-handoff',
      JSON.stringify({ appIds: ['flutter_sdk'], mode: 'full' })
    );

    const { container } = mountEl(<PackPage />);
    await waitForCondition(() => {
      expect(container.textContent).toContain('Flutter SDK');
    });

    await waitForCondition(() => {
      const nextBtn = findBtn(container, 'التالي');
      expect(nextBtn && !nextBtn.disabled).toBe(true);
    });
    clickEl(findBtn(container, 'التالي'));
    await waitForCondition(() => {
      expect(findBtn(container, 'التالي')).not.toBeNull();
    });
    clickEl(findBtn(container, 'التالي'));

    // Step 3: click exe_only -> smart >3.5 GB guard must auto-switch to installer_folder
    await waitForCondition(() => {
      expect(findBtn(container, 'مثبّت .exe مستقل فقط')).not.toBeNull();
    });
    clickEl(findBtn(container, 'مثبّت .exe مستقل فقط'));

    await waitForCondition(() => {
      const guard = container.querySelector('[data-testid="pack-oversize-sfx-guard"]');
      expect(guard).not.toBeNull();
      expect(guard?.textContent).toContain('تحويل تلقائي آمن');
      const pathInput = container.querySelector('input[dir="ltr"]') as HTMLInputElement;
      expect(pathInput.value).toBe('D:\\CloneBoxVault\\Flutter-SDK');
    });

    // Responsive check: output mode grid & cards keep min-w-0 / flex-wrap
    expect(container.querySelector('.grid-cols-1')).not.toBeNull();

    clickEl(findBtn(container, 'بدء التغليف الآن'));
    await waitForCondition(() => {
      expect(api.packBundle).toHaveBeenCalledTimes(1);
    });
    expect(api.packBundle.mock.calls[0][0].config.outputMode).toBe('installer_folder');

    // Verify StepProgress renders oversize reroute banner, installerDirPath card, Explorer button & BiDi
    const packRes: PackResult = {
      packagePath: 'D:\\CloneBoxVault\\flutter-sdk\\flutter-sdk.clonebox',
      sfxPath: 'D:\\CloneBoxVault\\flutter-sdk\\flutter-sdk-Setup.exe',
      installerDirPath: 'D:\\CloneBoxVault\\flutter-sdk',
      oversizeSfxRerouted: true,
      totalUncompressedBytes: 25_000_000_000,
      totalCompressedBytes: 16_800_000_000,
      outputFileBytes: 16_800_000_000,
      sfxFileBytes: 7_500_000,
      compressionRatio: 0.33,
      blockCount: 16,
      durationMs: 4200,
      encrypted: false,
    };

    const progressMount = mountEl(
      <StepProgress
        isPacking={false}
        liveProgress={null}
        packResult={packRes}
        packError={null}
        packageName="Flutter SDK"
        outputPath="D:\\CloneBoxVault\\flutter-sdk"
        onRetry={vi.fn()}
        onBackToSettings={vi.fn()}
        onResetWizard={vi.fn()}
      />
    );

    await waitForCondition(() => {
      expect(
        progressMount.container.querySelector('[data-testid="pack-oversize-rerouted-banner"]')
      ).not.toBeNull();
      const dirCard = progressMount.container.querySelector(
        '[data-testid="pack-result-installer-dir-card"]'
      );
      expect(dirCard).not.toBeNull();
      expect(dirCard?.textContent).toContain('D:\\CloneBoxVault\\flutter-sdk');
      // BiDi tabular-nums isolation intact
      expect(progressMount.container.querySelectorAll('bdi[dir="ltr"]').length).toBeGreaterThan(0);
    });

    const dirCardEl = progressMount.container.querySelector(
      '[data-testid="pack-result-installer-dir-card"]'
    ) as HTMLElement;
    const openBtn = findBtn(dirCardEl, 'فتح');
    clickEl(openBtn);
    await waitForCondition(() => {
      expect(api.openInExplorer).toHaveBeenCalledWith({
        path: 'D:\\CloneBoxVault\\flutter-sdk',
      });
    });
  });

  it('shows oversizeSfx rescue banner in RestoreWizardView and converts broken >3.8 GB .exe to Installer Folder', async () => {
    const api = vi.mocked(cloneboxApi);
    const oversizeInspection: PackageInspection = {
      path: 'D:\\Broken\\FlutterHuge.exe',
      fileSizeBytes: 16_800_000_000,
      encrypted: false,
      requiresPassword: false,
      oversizeSfx: true,
      blocks: [],
      manifest: {
        formatVersion: 1,
        packageName: 'FlutterHuge',
        createdAt: '2026-12-18T10:00:00Z',
        machineName: 'DEV-PC',
        osArch: 'x86_64',
        appIds: ['flutter_sdk'],
        apps: [
          {
            id: 'flutter_sdk',
            name: 'Flutter SDK',
            version: '3.24',
            linkedAppIds: [],
            originalInstallLocation: 'C:\\src\\flutter',
            memoryPaths: [],
          },
        ],
        heavyDirs: [],
        envVars: [],
        dependencyOrder: [],
      },
    };

    api.inspectPackage.mockResolvedValue(oversizeInspection);
    api.convertPackageToInstallerFolder.mockResolvedValue({
      packagePath: 'D:\\Broken\\FlutterHuge\\FlutterHuge.clonebox',
      sfxPath: 'D:\\Broken\\FlutterHuge\\FlutterHuge-Setup.exe',
      installerDirPath: 'D:\\Broken\\FlutterHuge',
      oversizeSfxRerouted: true,
      totalUncompressedBytes: 25_000_000_000,
      totalCompressedBytes: 16_800_000_000,
      compressionRatio: 0.33,
      blockCount: 16,
      durationMs: 3100,
      encrypted: false,
    });

    useUIStore.setState({ language: 'ar' });
    useJobStore.setState({ pendingPackagePath: 'D:\\Broken\\FlutterHuge.exe' });

    const { container } = mountEl(<RestoreWizardView />);

    await waitForCondition(() => {
      const banner = container.querySelector('[data-testid="restore-oversize-sfx-banner"]');
      expect(banner).not.toBeNull();
      expect(banner?.textContent).toContain('3.8 ج.ب');
    });

    const bannerEl = container.querySelector(
      '[data-testid="restore-oversize-sfx-banner"]'
    ) as HTMLElement;
    const convertBtn = findBtn(bannerEl, 'تحويل إلى مجلد مثبّت آمن');
    expect(convertBtn).not.toBeNull();
    clickEl(convertBtn);

    await waitForCondition(() => {
      expect(api.convertPackageToInstallerFolder).toHaveBeenCalledWith({
        packagePath: 'D:\\Broken\\FlutterHuge.exe',
      });
      expect(bannerEl.textContent).toContain('D:\\Broken\\FlutterHuge');
    });

    const openConvertedBtn = findBtn(bannerEl, 'فتح المجلد الناتج');
    clickEl(openConvertedBtn);
    await waitForCondition(() => {
      expect(api.openInExplorer).toHaveBeenCalledWith({
        path: 'D:\\Broken\\FlutterHuge',
      });
    });
  });

  it('displays Vault isInstallerFolder & oversizeSfx badges, hides unsafe exportSfx, and converts via convertPackageToInstallerFolder', async () => {
    const api = vi.mocked(cloneboxApi);
    const initialPackages: VaultPackageSummary[] = [
      {
        path: 'D:\\Vault\\FlutterBroken.exe',
        fileName: 'FlutterBroken.exe',
        packageName: 'FlutterBroken',
        createdAt: '2026-12-18T10:00:00Z',
        fileSizeBytes: 16_800_000_000,
        encrypted: false,
        appCount: 1,
        appNames: ['Flutter SDK'],
        totalLayerCount: 3,
        hasSfxSibling: true,
        isStandaloneSfx: true,
        oversizeSfx: true,
        isInstallerFolder: false,
      },
      {
        path: 'D:\\Vault\\SafeBundle\\SafeBundle.clonebox',
        fileName: 'SafeBundle.clonebox',
        packageName: 'SafeBundle',
        createdAt: '2026-12-18T11:00:00Z',
        fileSizeBytes: 4_200_000_000,
        encrypted: false,
        appCount: 1,
        appNames: ['Android Studio'],
        totalLayerCount: 4,
        hasSfxSibling: true,
        isStandaloneSfx: false,
        oversizeSfx: false,
        isInstallerFolder: true,
      },
    ];

    api.listVaultPackages.mockResolvedValue(initialPackages);
    api.convertPackageToInstallerFolder.mockResolvedValue({
      packagePath: 'D:\\Vault\\FlutterBroken\\FlutterBroken.clonebox',
      sfxPath: 'D:\\Vault\\FlutterBroken\\FlutterBroken-Setup.exe',
      installerDirPath: 'D:\\Vault\\FlutterBroken',
      oversizeSfxRerouted: true,
      totalUncompressedBytes: 25_000_000_000,
      totalCompressedBytes: 16_800_000_000,
      compressionRatio: 0.33,
      blockCount: 3,
      durationMs: 2500,
      encrypted: false,
    });

    useUIStore.setState({ language: 'ar' });
    const { container } = mountEl(<VaultPage />);

    await waitForCondition(() => {
      expect(container.querySelector('[data-testid="vault-oversize-sfx-badge"]')).not.toBeNull();
      expect(container.querySelector('[data-testid="vault-installer-folder-badge"]')).not.toBeNull();
      // Unsafe > 3.5 GiB standalone exportSfx button must not appear for either package
      expect(container.textContent).not.toContain('تصدير .exe ذاتي');
    });

    // Responsive check: card toolbar and path containers use flex-wrap + min-w-0 + truncate
    expect(container.querySelectorAll('.min-w-0').length).toBeGreaterThan(0);
    expect(container.querySelectorAll('.flex-wrap').length).toBeGreaterThan(0);

    const convertBtn = container.querySelector(
      '[data-testid="vault-convert-folder-btn"]'
    ) as HTMLButtonElement | null;
    expect(convertBtn).not.toBeNull();
    clickEl(convertBtn);

    await waitForCondition(() => {
      expect(api.convertPackageToInstallerFolder).toHaveBeenCalledWith({
        packagePath: 'D:\\Vault\\FlutterBroken.exe',
      });
      // Vault auto-refreshes after conversion
      expect(api.listVaultPackages.mock.calls.length).toBeGreaterThanOrEqual(2);
    });
  });
});
