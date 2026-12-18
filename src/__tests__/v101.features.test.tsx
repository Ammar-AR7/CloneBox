import React, { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { useUIStore } from '@/core/store/useUIStore';
import { useJobStore } from '@/core/store/useJobStore';
import {
  BidiBytes,
  BidiDuration,
  BidiRatio,
  BidiSpeed,
  formatBytes,
  formatEtaSeconds,
  formatSpeedMbps,
} from '@/shared/utils/format';
import { formatDurationMs, formatDurationSeconds } from '@/features/pack/utils';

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
import { PackPage } from '@/features/pack';
import { RestoreWizardView } from '@/features/restore';
import { App } from '@/App';
import type {
  AppFootprint,
  AppSettings,
  DriveInfo,
  InstalledApp,
  PackageInspection,
  PreflightReport,
  RestoreResult,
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
  const handle = {
    container,
    unmount: () => {
      act(() => {
        root.unmount();
      });
      container.remove();
    },
  };
  mountedRoots.push({ root, container });
  return handle;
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
  return (btns.find((b) => (b.textContent || '').includes(text)) as HTMLButtonElement | undefined) ?? null;
}

describe('v1.0.1 Features: BiDi Formatting, EXE-Only Mode, Quick Relocator & Standalone Installer', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    vi.mocked(cloneboxApi.onJobProgress).mockResolvedValue(() => {});
    vi.mocked(cloneboxApi.onOpenPackage).mockResolvedValue(() => {});
    vi.mocked(cloneboxApi.onNavigate).mockResolvedValue(() => {});
    vi.mocked(cloneboxApi.checkLockingProcesses).mockResolvedValue([]);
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
    delete (window as unknown as { __CLONEBOX_SFX_BOOTSTRAP__?: unknown })
      .__CLONEBOX_SFX_BOOTSTRAP__;
  });

  it('formats localized byte, speed, duration, and ETA units with LTR BiDi isolation in RTL Arabic mode', () => {
    expect(formatBytes(1_280 * 1024 * 1024, 'en')).toBe('1.25 GB');
    expect(formatBytes(1_280 * 1024 * 1024, 'ar')).toBe('1.25 ج.ب');
    expect(formatSpeedMbps(10.0, 'en')).toBe('10.0 MB/s');
    expect(formatSpeedMbps(10.0, 'ar')).toBe('10.0 م.ب/ث');
    expect(formatDurationMs(65_000, 'en')).toBe('1m 5s');
    expect(formatDurationMs(65_000, 'ar')).toBe('1 د 5 ث');
    expect(formatDurationSeconds(75, 'en')).toBe('1m 15s');
    expect(formatDurationSeconds(75, 'ar')).toBe('1 د 15 ث');
    expect(formatEtaSeconds(42, 'en')).toBe('42s');
    expect(formatEtaSeconds(42, 'ar')).toBe('42 ث');

    const { container } = mountEl(
      <div dir="rtl">
        <BidiBytes bytes={599 * 1024 * 1024} lang="ar" />
        <BidiRatio processed={31.3 * 1024} total={1.2 * 1024 * 1024 * 1024} lang="ar" />
        <BidiSpeed mbps={10.0} lang="ar" />
        <BidiDuration seconds={207} prefix="~" lang="ar" />
      </div>,
      false
    );

    const bdis = Array.from(container.querySelectorAll('bdi'));
    expect(bdis.length).toBe(6);
    for (const bdi of bdis) {
      expect(bdi.getAttribute('dir')).toBe('ltr');
      expect(bdi.className).toContain('[unicode-bidi:isolate]');
    }
    expect(bdis.map((b) => b.textContent)).toEqual(['599', '31.3', '1.20', '10.0', '3', '27']);
    const isolatedContainers = Array.from(container.querySelectorAll('span[dir="rtl"]'));
    expect(isolatedContainers.length).toBeGreaterThanOrEqual(4);
    expect(container.textContent).toContain('599م.ب');
    expect(container.textContent).toContain('31.3ك.ب/1.20ج.ب');
    expect(container.textContent).toContain('10.0م.ب/ث');
    expect(container.textContent).toContain('~3د27ث');
  });

  it('supports Standalone .exe Only pack mode with auto .exe extension & Step 2 compressed preview', async () => {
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
        id: 'vscode',
        name: 'VS Code',
        version: '1.90',
        publisher: 'Microsoft',
        installLocation: 'C:\\Program Files\\Microsoft VS Code',
        displayIcon: '',
        estimatedSizeBytes: 500_000_000,
        category: 'app',
        linkedAppIds: [],
        appGroup: 'dev',
        isRunning: false,
      },
    ];
    const fp: AppFootprint = {
      appId: 'vscode',
      appName: 'VS Code',
      version: '1.90',
      installLocation: 'C:\\Program Files\\Microsoft VS Code',
      runtimeSizeBytes: 500_000_000,
      memoryItems: [],
      cachePaths: [],
      registryKeys: [],
      shortcuts: [],
      envVars: [],
      linkedAppIds: [],
      totalSizeBytes: 500_000_000,
      relocationItems: [],
    };

    api.getAppSettings.mockResolvedValue(settings);
    api.scanInstalledApps.mockResolvedValue(apps);
    api.scanDevStacks.mockResolvedValue([]);
    api.inspectAppFootprint.mockResolvedValue([fp]);
    api.packBundle.mockResolvedValue({
      packagePath: 'D:\\CloneBoxVault\\vs-code.exe',
      sfxPath: 'D:\\CloneBoxVault\\vs-code.exe',
      totalUncompressedBytes: 500_000_000,
      totalCompressedBytes: 210_000_000,
      outputFileBytes: 215_000_000,
      sfxFileBytes: 215_000_000,
      compressionRatio: 0.58,
      blockCount: 2,
      durationMs: 1200,
      encrypted: false,
    });

    sessionStorage.setItem(
      'clonebox:pack-handoff',
      JSON.stringify({ appIds: ['vscode'], mode: 'full' })
    );

    const { container } = mountEl(<PackPage />);
    await waitForCondition(() => {
      expect(container.textContent).toContain('Selected Apps & Dev Stacks (1)');
      expect(container.textContent).toContain('VS Code');
    });

    await waitForCondition(() => {
      const nextBtn = findBtn(container, 'Next');
      expect(nextBtn && !nextBtn.disabled).toBe(true);
    });
    clickEl(findBtn(container, 'Next'));

    await waitForCondition(() => {
      expect(container.textContent).toContain('Est. Compressed Output');
    });
    clickEl(findBtn(container, 'Next'));

    await waitForCondition(() => {
      expect(container.textContent).toContain('Standalone .exe Only');
    });
    clickEl(findBtn(container, 'Standalone .exe Only'));

    await waitForCondition(() => {
      const pathInput = container.querySelector('input[dir="ltr"]') as HTMLInputElement;
      expect(pathInput.value.toLowerCase()).toMatch(/\.exe$/);
      expect(container.textContent).toMatch(/\+\s*~6\.50?\s*MB\s*SFX GUI/i);
    });

    clickEl(findBtn(container, 'Start Packing Now'));
    await waitForCondition(() => {
      expect(api.packBundle).toHaveBeenCalledTimes(1);
    });

    const cfg = api.packBundle.mock.calls[0][0].config;
    expect(cfg.outputMode).toBe('exe_only');
    expect(cfg.exportSfxExe).toBe(true);
    expect(cfg.outputPath.toLowerCase()).toMatch(/\.exe$/);
  });

  it('applies Quick Base Drive Relocator across Apps, Memory, and Cache & renders Standalone SFX Frame without sidebar', async () => {
    const api = vi.mocked(cloneboxApi);
    const drives: DriveInfo[] = [
      { letter: 'C:', label: 'Windows', fileSystem: 'NTFS', totalBytes: 256e9, freeBytes: 20e9 },
      { letter: 'D:', label: 'Data', fileSystem: 'NTFS', totalBytes: 1024e9, freeBytes: 600e9 },
    ];
    const insp: PackageInspection = {
      path: 'D:\\Bundles\\PortableApp.exe',
      fileSizeBytes: 150_000_000,
      encrypted: false,
      requiresPassword: false,
      blocks: [
        {
          key: 'app1.runtime',
          appId: 'app1',
          layer: 'runtime',
          offset: 0,
          compressedSize: 100_000_000,
          uncompressedSize: 200_000_000,
          blake3: 'abc',
          encrypted: false,
        },
        {
          key: 'app1.memory.settings',
          appId: 'app1',
          layer: 'memory',
          subkey: 'settings',
          offset: 100,
          compressedSize: 1_000_000,
          uncompressedSize: 4_000_000,
          blake3: 'def',
          encrypted: false,
        },
        {
          key: 'app1.cache',
          appId: 'app1',
          layer: 'cache',
          offset: 200,
          compressedSize: 20_000_000,
          uncompressedSize: 50_000_000,
          blake3: 'ghi',
          encrypted: false,
        },
      ],
      manifest: {
        formatVersion: 1,
        packageName: 'PortableApp Setup',
        createdAt: '2026-12-16T00:00:00Z',
        machineName: 'DEV-PC',
        osArch: 'x86_64',
        appIds: ['app1'],
        apps: [
          {
            id: 'app1',
            name: 'PortableApp',
            version: '2.0',
            linkedAppIds: [],
            originalInstallLocation: 'C:\\Program Files\\PortableApp',
            memoryPaths: [
              {
                subkey: 'settings',
                label: 'User Settings',
                path: 'C:\\Users\\Dev\\AppData\\Roaming\\PortableApp',
                sizeBytes: 4_000_000,
                selectedByDefault: true,
              },
            ],
          },
        ],
        heavyDirs: [
          {
            id: 'npm_cache',
            label: 'NPM Cache',
            path: 'C:\\Users\\Dev\\AppData\\Local\\npm-cache',
            sizeBytes: 50_000_000,
            safety: 'relocatable_with_remap',
            envVarName: 'NPM_CONFIG_CACHE',
          },
        ],
        envVars: [],
        dependencyOrder: ['app1'],
      },
    };
    const preflight: PreflightReport = {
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
      existingApps: [],
      canProceed: true,
    };
    const restoreRes: RestoreResult = {
      success: true,
      restoredFilesCount: 120,
      restoredRegistryCount: 4,
      updatedEnvCount: 1,
      createdJunctionsCount: 3,
      junctionWarnings: [],
      rolledBack: false,
      durationMs: 2400,
      healthChecks: [],
    };

    api.inspectPackage.mockResolvedValue(insp);
    api.getSystemDrives.mockResolvedValue(drives);
    api.preflightRestore.mockResolvedValue(preflight);
    api.restoreBundle.mockResolvedValue(restoreRes);

    // 1. Render App with SFX bootstrap -> must render CloneBox Setup standalone frame, NOT main sidebar
    (window as unknown as { __CLONEBOX_SFX_BOOTSTRAP__?: unknown }).__CLONEBOX_SFX_BOOTSTRAP__ = {
      packagePath: 'D:\\Bundles\\PortableApp.exe',
      packageName: 'PortableApp Setup',
      encrypted: false,
    };
    const appRender = mountEl(<App />, false);
    await waitForCondition(() => {
      expect(appRender.container.textContent).toContain('CloneBox Setup');
      expect(appRender.container.textContent).toContain('Standalone Installer');
      expect(appRender.container.textContent).toContain('PortableApp Setup');
      expect(appRender.container.textContent).not.toContain('Box Vault');
      const sfxScroll = appRender.container.querySelector('#clonebox-sfx-scroll');
      expect(sfxScroll).not.toBeNull();
      expect(sfxScroll?.className).toContain('overflow-y-auto');
      const logoImg = appRender.container.querySelector('img[src="/logo.png"]');
      expect(logoImg).not.toBeNull();
    });
    appRender.unmount();

    // 2. Test RestoreWizardView Quick Relocator -> Memory + Install Root + Heavy Cache + Junction linking
    const wizard = mountEl(
      <RestoreWizardView
        standaloneSfxBootstrap={{
          packagePath: 'D:\\Bundles\\PortableApp.exe',
          packageName: 'PortableApp Setup',
          encrypted: false,
        }}
      />
    );

    await waitForCondition(() => {
      expect(wizard.container.textContent).toContain('Full Install');
      const nextBtn = findBtn(wizard.container, 'Next');
      expect(nextBtn && !nextBtn.disabled).toBe(true);
    });

    clickEl(findBtn(wizard.container, 'Next'));
    await waitForCondition(() => {
      expect(wizard.container.textContent).toContain('Quick Base Drive / Folder Relocator');
      expect(wizard.container.textContent).toContain('Memory & Settings Path Overrides');
      expect(wizard.container.textContent).toContain('Auto-Link Relocated Paths (NTFS Junctions)');
    });
    // Ensure Quick Base Drive Relocator is rendered once (not duplicated across cards)
    const relocatorMatches =
      wizard.container.textContent?.match(/Quick Base Drive \/ Folder Relocator/g) ?? [];
    expect(relocatorMatches.length).toBe(1);

    clickEl(findBtn(wizard.container, 'Apply to All'));
    await waitForCondition(() => {
      // Synthesized ENV preview row must appear for NPM_CONFIG_CACHE!
      expect(wizard.container.textContent).toContain('NPM_CONFIG_CACHE');
      expect(wizard.container.textContent).toContain('Synthesized');
    });

    clickEl(findBtn(wizard.container, 'Next'));
    await waitForCondition(() => {
      expect(api.preflightRestore).toHaveBeenCalledTimes(1);
    });

    const preflightCfg = api.preflightRestore.mock.calls[0][0].config;
    expect(preflightCfg.installRootOverrides).toEqual({
      app1: 'D:\\CloneBoxApps\\Apps\\PortableApp',
    });
    expect(preflightCfg.memoryDirOverrides).toEqual({
      'app1.settings': 'D:\\CloneBoxApps\\Memory\\PortableApp\\settings',
    });
    expect(preflightCfg.heavyDirOverrides).toEqual({
      npm_cache: 'D:\\CloneBoxApps\\Cache\\npm_cache',
    });
    expect(preflightCfg.linkRelocatedPaths).toBe(true);

    await waitForCondition(() => {
      const startBtn = findBtn(wizard.container, 'Start Restore Execution');
      expect(startBtn && !startBtn.disabled).toBe(true);
    });

    clickEl(findBtn(wizard.container, 'Start Restore Execution'));
    await waitForCondition(() => {
      expect(api.restoreBundle).toHaveBeenCalledTimes(1);
      expect(wizard.container.textContent).toContain('NTFS Links');
      expect(wizard.container.textContent).toContain('Close Installer');
    });
  });

  it('preserves Restore Wizard Step 3 state and overrides across UAC restart_as_admin', async () => {
    const api = vi.mocked(cloneboxApi);
    api.inspectPackage.mockReset();
    api.preflightRestore.mockReset();
    api.restartAsAdmin.mockReset().mockResolvedValue(undefined);

    const inspectionFixture: PackageInspection = {
      path: 'D:\\Zajil.exe',
      fileSizeBytes: 34_715_948,
      encrypted: false,
      requiresPassword: false,
      manifest: {
        formatVersion: 1,
        packageName: 'Zajil',
        createdAt: '2026-12-16T00:00:00Z',
        machineName: 'AMMAR',
        osArch: 'x86_64',
        appIds: ['zajil'],
        apps: [
          {
            id: 'zajil',
            name: 'Zajil',
            version: '1.0.0',
            linkedAppIds: [],
            originalInstallLocation: 'C:\\Apps\\Zajil',
            memoryPaths: [],
          },
        ],
        heavyDirs: [],
        envVars: [],
        dependencyOrder: ['zajil'],
      },
      blocks: [
        {
          key: 'zajil.runtime',
          appId: 'zajil',
          layer: 'runtime',
          offset: 0,
          compressedSize: 25_000_000,
          uncompressedSize: 60_000_000,
          blake3: 'abc123',
          encrypted: false,
        },
      ],
    };

    const preflightFixture: PreflightReport = {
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
      existingApps: [],
      canProceed: true,
    };

    api.inspectPackage.mockResolvedValue(inspectionFixture);
    api.getSystemDrives.mockResolvedValue([]);
    api.preflightRestore.mockResolvedValue(preflightFixture);

    // Seed pending UAC resume state (simulating post-elevation restart onto Step 3)
    const { useJobStore } = await import('@/core/store/useJobStore');
    useJobStore.getState().setPendingUacResume({
      route: '/restore',
      restoreWizard: {
        packagePath: 'D:\\Zajil.exe',
        currentStep: 3,
        mode: 'custom',
        selectedAppIds: ['zajil'],
        includeRuntime: true,
        includeCache: false,
        selectedMemorySubkeys: {},
        heavyDirOverrides: {},
        installRootOverrides: { zajil: 'D:\\Apps\\Zajil' },
        memoryDirOverrides: { 'zajil.roaming': 'D:\\Memory\\Zajil' },
        linkRelocatedPaths: true,
        conflictPolicy: 'overwrite_with_backup',
        updateEnv: true,
        rebuildShortcuts: false,
        autoRunPreflight: true,
      },
    });

    const wizard = mountEl(
      <RestoreWizardView
        standaloneSfxBootstrap={{
          packagePath: 'D:\\Zajil.exe',
          packageName: 'Zajil',
          encrypted: false,
        }}
      />
    );

    await waitForCondition(() => {
      expect(api.inspectPackage).toHaveBeenCalledTimes(1);
      expect(api.preflightRestore).toHaveBeenCalledTimes(1);
      expect(wizard.container.textContent).toContain('Start Restore Execution');
    });

    wizard.unmount();

    const preflightCfg = api.preflightRestore.mock.calls[0][0].config;
    expect(preflightCfg.mode).toBe('custom');
    expect(preflightCfg.includeCache).toBe(false);
    expect(preflightCfg.rebuildShortcuts).toBe(false);
    expect(preflightCfg.installRootOverrides).toEqual({ zajil: 'D:\\Apps\\Zajil' });
    expect(preflightCfg.memoryDirOverrides).toEqual({ 'zajil.roaming': 'D:\\Memory\\Zajil' });
  });
});
