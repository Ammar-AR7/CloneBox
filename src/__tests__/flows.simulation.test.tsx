import React, { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type {
  ActivityLogEntry,
  AppFootprint,
  AppSettings,
  CompressionEstimateReport,
  CustomAppEntry,
  CustomAppProbeResult,
  DevStack,
  DriveInfo,
  FileAssociationStatus,
  HealthCheckResult,
  InstalledApp,
  LockingProcessInfo,
  MoveLocalResult,
  PackResult,
  PackageInspection,
  PreflightReport,
  PurgeResult,
  RestoreResult,
  UacStatus,
  VaultPackageSummary,
  VerifyPackageResult,
} from '@/types/clonebox';

const mockNavigate = vi.fn();

vi.mock('@tanstack/react-router', async () => {
  const actual = await vi.importActual<typeof import('@tanstack/react-router')>(
    '@tanstack/react-router'
  );
  return {
    ...actual,
    useNavigate: () => mockNavigate,
  };
});

vi.mock('@tauri-apps/plugin-dialog', () => ({
  open: vi.fn(),
  save: vi.fn(),
}));

vi.mock('@tauri-apps/api/webviewWindow', () => ({
  getCurrentWebviewWindow: () => ({
    onDragDropEvent: vi.fn().mockResolvedValue(() => {}),
  }),
}));

vi.mock('@/core/ipc/cloneboxApi', () => ({
  isTauriRuntime: vi.fn(() => true),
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
    getUacResumeState: vi.fn(),
    onJobProgress: vi.fn().mockResolvedValue(() => {}),
    onOpenPackage: vi.fn().mockResolvedValue(() => {}),
    onNavigate: vi.fn().mockResolvedValue(() => {}),
  },
}));

import { open as openDialog, save as saveDialog } from '@tauri-apps/plugin-dialog';
import { cloneboxApi } from '@/core/ipc/cloneboxApi';
import { useUIStore } from '@/core/store/useUIStore';
import { useJobStore } from '@/core/store/useJobStore';
import { ExplorerPage } from '@/features/explorer';
import { PackPage } from '@/features/pack';
import { RestorePage } from '@/features/restore';
import { VaultPage } from '@/features/vault';
import { MoverPage } from '@/features/mover';
import { SettingsPage } from '@/features/settings';

// ---------------- Fixtures ----------------

const MOCK_APPS: InstalledApp[] = [
  {
    id: 'flutter-app',
    name: 'Flutter',
    version: '3.24.0',
    publisher: 'Google LLC',
    installLocation: 'C:\\src\\flutter',
    displayIcon: '',
    estimatedSizeBytes: 1_500_000_000,
    category: 'dev_stack',
    registryKey: 'HKCU\\Software\\Flutter',
    linkedAppIds: ['dart-sdk'],
    recipeId: 'flutter',
  },
  {
    id: 'nodered-app',
    name: 'Node-RED',
    version: '4.0.2',
    publisher: 'OpenJS Foundation',
    installLocation: 'C:\\Program Files\\Node-RED',
    displayIcon: '',
    estimatedSizeBytes: 320_000_000,
    category: 'app',
    registryKey: 'HKCU\\Software\\Node-RED',
    linkedAppIds: [],
    recipeId: 'nodered',
  },
];

const MOCK_STACKS: DevStack[] = [
  {
    id: 'stack-flutter',
    recipeId: 'flutter',
    name: 'Flutter',
    description: 'Flutter SDK, Dart & Pub Cache',
    detected: true,
    version: '3.24.0',
    rootPath: 'C:\\src\\flutter',
    heavyDirs: [
      {
        id: 'pub-cache',
        label: 'Pub Cache',
        path: 'C:\\Users\\Dev\\AppData\\Local\\Pub\\Cache',
        sizeBytes: 950_000_000,
        safety: 'relocatable_with_remap',
        envVarName: 'PUB_CACHE',
      },
    ],
    envVars: [
      {
        scope: 'user',
        name: 'PUB_CACHE',
        value: 'C:\\Users\\Dev\\AppData\\Local\\Pub\\Cache',
        isPathList: false,
        matchedTokens: ['C:\\Users\\Dev\\AppData\\Local\\Pub\\Cache'],
      },
    ],
    linkedStackIds: ['android-sdk'],
    iconKey: 'flutter',
  },
  {
    id: 'stack-nodered',
    recipeId: 'nodered',
    name: 'Node-RED',
    description: 'Flow-based programming for IoT & Node.js',
    detected: true,
    version: '4.0.2',
    rootPath: 'C:\\Users\\Dev\\.node-red',
    heavyDirs: [
      {
        id: 'nodered-modules',
        label: 'Node-RED Flows & Modules',
        path: 'C:\\Users\\Dev\\.node-red\\node_modules',
        sizeBytes: 180_000_000,
        safety: 'relocatable',
      },
    ],
    envVars: [],
    linkedStackIds: [],
    iconKey: 'nodejs',
  },
];

const MOCK_FOOTPRINTS: Record<string, AppFootprint> = {
  'flutter-app': {
    appId: 'flutter-app',
    appName: 'Flutter',
    version: '3.24.0',
    installLocation: 'C:\\src\\flutter',
    runtimeSizeBytes: 900_000_000,
    memoryItems: [
      {
        subkey: 'settings',
        label: 'Flutter Settings',
        path: 'C:\\Users\\Dev\\.flutter',
        sizeBytes: 12_000,
        selectedByDefault: true,
      },
    ],
    cachePaths: [
      {
        id: 'pub-cache',
        label: 'Pub Cache',
        path: 'C:\\Users\\Dev\\AppData\\Local\\Pub\\Cache',
        sizeBytes: 600_000_000,
        safety: 'relocatable_with_remap',
        envVarName: 'PUB_CACHE',
      },
    ],
    registryKeys: [
      { hive: 'HKCU', keyPath: 'Software\\Flutter', valueCount: 3 },
    ],
    shortcuts: [],
    envVars: [
      {
        scope: 'user',
        name: 'PUB_CACHE',
        value: 'C:\\Users\\Dev\\AppData\\Local\\Pub\\Cache',
        isPathList: false,
        matchedTokens: ['C:\\Users\\Dev\\AppData\\Local\\Pub\\Cache'],
      },
    ],
    linkedAppIds: [],
    totalSizeBytes: 1_500_012_000,
    relocationItems: [],
  },
  'nodered-app': {
    appId: 'nodered-app',
    appName: 'Node-RED',
    version: '4.0.2',
    installLocation: 'C:\\Program Files\\Node-RED',
    runtimeSizeBytes: 220_000_000,
    memoryItems: [
      {
        subkey: 'flows',
        label: 'Flows & Credentials',
        path: 'C:\\Users\\Dev\\.node-red',
        sizeBytes: 4_500_000,
        selectedByDefault: true,
      },
    ],
    cachePaths: [
      {
        id: 'npm-cache',
        label: 'NPM Cache',
        path: 'C:\\Users\\Dev\\AppData\\Local\\npm-cache',
        sizeBytes: 100_000_000,
        safety: 'relocatable',
      },
    ],
    registryKeys: [
      { hive: 'HKCU', keyPath: 'Software\\Node-RED', valueCount: 2 },
    ],
    shortcuts: [],
    envVars: [],
    linkedAppIds: [],
    totalSizeBytes: 324_500_000,
    relocationItems: [],
  },
};

const MOCK_SETTINGS: AppSettings = {
  vaultDir: 'D:\\CloneBoxVault',
  extraVaultDirs: ['E:\\ArchiveVault'],
  defaultCompressionLevel: 9,
  closeToTray: true,
  enableNotifications: true,
  customExclusionGlobs: ['*.tmp', '*.log'],
};

const MOCK_DRIVES: DriveInfo[] = [
  {
    letter: 'C:\\',
    label: 'System',
    fileSystem: 'NTFS',
    totalBytes: 256 * 1024 ** 3,
    freeBytes: 42 * 1024 ** 3,
  },
  {
    letter: 'D:\\',
    label: 'Projects',
    fileSystem: 'NTFS',
    totalBytes: 1024 * 1024 ** 3,
    freeBytes: 640 * 1024 ** 3,
  },
];

const MOCK_INSPECTION: PackageInspection = {
  path: 'D:\\CloneBoxVault\\flutter-nodered.clonebox',
  fileSizeBytes: 412_000_000,
  encrypted: true,
  requiresPassword: false,
  manifest: {
    formatVersion: 2,
    packageName: 'flutter-nodered',
    createdAt: '2026-12-16T09:00:00Z',
    machineName: 'DEV-WORKSTATION',
    osArch: 'x64',
    appIds: ['flutter-app', 'nodered-app'],
    apps: [
      {
        id: 'flutter-app',
        name: 'Flutter',
        version: '3.24.0',
        recipeId: 'flutter',
        linkedAppIds: [],
      },
      {
        id: 'nodered-app',
        name: 'Node-RED',
        version: '4.0.2',
        recipeId: 'nodered',
        linkedAppIds: [],
      },
    ],
    heavyDirs: [
      {
        id: 'pub-cache',
        label: 'Pub Cache',
        path: 'C:\\Users\\Dev\\AppData\\Local\\Pub\\Cache',
        sizeBytes: 600_000_000,
        safety: 'relocatable_with_remap',
        envVarName: 'PUB_CACHE',
      },
      {
        id: 'npm-cache',
        label: 'NPM Cache',
        path: 'C:\\Users\\Dev\\AppData\\Local\\npm-cache',
        sizeBytes: 100_000_000,
        safety: 'relocatable',
      },
    ],
    envVars: [
      {
        scope: 'user',
        name: 'PUB_CACHE',
        value: 'C:\\Users\\Dev\\AppData\\Local\\Pub\\Cache',
        isPathList: false,
        matchedTokens: ['C:\\Users\\Dev\\AppData\\Local\\Pub\\Cache'],
      },
    ],
    dependencyOrder: ['flutter-app', 'nodered-app'],
  },
  blocks: [
    {
      key: 'flutter-app:runtime',
      appId: 'flutter-app',
      layer: 'runtime',
      offset: 128,
      compressedSize: 280_000_000,
      uncompressedSize: 900_000_000,
      blake3: 'abcdef1234567890abcdef1234567890',
      encrypted: true,
    },
    {
      key: 'flutter-app:memory:settings',
      appId: 'flutter-app',
      layer: 'memory',
      subkey: 'settings',
      offset: 280_000_128,
      compressedSize: 4_000,
      uncompressedSize: 12_000,
      blake3: '11112222333344445555666677778888',
      encrypted: true,
    },
    {
      key: 'flutter-app:cache',
      appId: 'flutter-app',
      layer: 'cache',
      offset: 280_004_128,
      compressedSize: 130_000_000,
      uncompressedSize: 600_000_000,
      blake3: '9999aaaabbbbccccddddeeeeffff0000',
      encrypted: true,
    },
  ],
};

// ---------------- DOM Test Helpers ----------------

interface RenderHandle {
  container: HTMLDivElement;
  unmount: () => void;
}

const activeHandles: RenderHandle[] = [];

function renderWithQuery(ui: React.ReactElement): RenderHandle {
  const container = document.createElement('div');
  document.body.appendChild(container);
  const queryClient = new QueryClient({
    defaultOptions: {
      queries: { retry: false, gcTime: 0 },
      mutations: { retry: false },
    },
  });
  let root: Root;
  act(() => {
    root = createRoot(container);
    root.render(<QueryClientProvider client={queryClient}>{ui}</QueryClientProvider>);
  });
  const handle: RenderHandle = {
    container,
    unmount: () => {
      act(() => {
        root.unmount();
      });
      container.remove();
      queryClient.clear();
    },
  };
  activeHandles.push(handle);
  return handle;
}

async function flushUi(ticks = 4): Promise<void> {
  for (let i = 0; i < ticks; i += 1) {
    await act(async () => {
      await new Promise<void>((resolve) => setTimeout(resolve, 10));
    });
  }
}

async function waitForCondition(assertion: () => void, timeoutMs = 2500): Promise<void> {
  const start = Date.now();
  let lastErr: unknown;
  await flushUi(1);
  while (Date.now() - start < timeoutMs) {
    try {
      assertion();
      return;
    } catch (err) {
      lastErr = err;
      await flushUi(1);
    }
  }
  throw lastErr;
}

function clickEl(el: Element): void {
  act(() => {
    (el as HTMLElement).click();
  });
}

function setInputValue(el: HTMLInputElement, value: string): void {
  act(() => {
    const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set;
    setter?.call(el, value);
    el.dispatchEvent(new Event('input', { bubbles: true }));
    el.dispatchEvent(new Event('change', { bubbles: true }));
  });
}

function setSelectValue(el: HTMLSelectElement, value: string): void {
  act(() => {
    const setter = Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, 'value')?.set;
    setter?.call(el, value);
    el.dispatchEvent(new Event('change', { bubbles: true }));
  });
}

function findButtonByText(root: ParentNode, text: string): HTMLButtonElement {
  const buttons = Array.from(root.querySelectorAll('button'));
  const found = buttons.find((b) => b.textContent?.includes(text));
  if (!found) {
    const available = buttons.map((b) => b.textContent?.trim()).join(' | ');
    throw new Error(`Button containing "${text}" not found. Available: ${available}`);
  }
  return found;
}

function findInputByPlaceholder(root: ParentNode, placeholderSubstr: string): HTMLInputElement {
  const inputs = Array.from(root.querySelectorAll('input'));
  const found = inputs.find((i) => i.placeholder?.includes(placeholderSubstr));
  if (!found) {
    throw new Error(`Input with placeholder "${placeholderSubstr}" not found.`);
  }
  return found;
}

function findSwitchByLabel(root: ParentNode, labelText: string): HTMLButtonElement {
  const labels = Array.from(root.querySelectorAll('label'));
  const target = labels.find((l) => l.textContent?.includes(labelText));
  const sw = target?.querySelector('button[role="switch"]') as HTMLButtonElement | null;
  if (!sw) {
    throw new Error(`Switch for label "${labelText}" not found.`);
  }
  return sw;
}

describe('CloneBox E2E & Integration UI Flow Simulations', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    sessionStorage.clear();
    useUIStore.getState().resetUIStore();
    useUIStore.getState().setLanguage('en');
    useJobStore.setState({
      activeJob: null,
      recentJobs: [],
      toasts: [],
      pendingPackagePath: null,
      isAdmin: false,
      packSession: null,
      restoreSession: null,
      cancellingJobId: null,
      pendingElevationArgs: null,
    });

    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};

    const api = vi.mocked(cloneboxApi);
    api.scanInstalledApps.mockResolvedValue(MOCK_APPS);
    api.scanDevStacks.mockResolvedValue(MOCK_STACKS);
    api.estimateCompressionProfile.mockResolvedValue({
      cpuName: 'AMD Ryzen 9 7950X',
      logicalCores: 32,
      cpuMhz: 4500,
      benchmarkRan: true,
      selected: {
        tier: 'balanced',
        level: 9,
        estimatedOutputBytes: 912_000_000,
        savingsPercent: 50,
        estimatedSeconds: 14,
        throughputMbps: 130.5,
      },
      presets: [
        {
          tier: 'fast',
          level: 3,
          estimatedOutputBytes: 1_050_000_000,
          savingsPercent: 42,
          estimatedSeconds: 6,
          throughputMbps: 290.0,
        },
        {
          tier: 'balanced',
          level: 9,
          estimatedOutputBytes: 912_000_000,
          savingsPercent: 50,
          estimatedSeconds: 14,
          throughputMbps: 130.5,
        },
        {
          tier: 'ultra',
          level: 17,
          estimatedOutputBytes: 780_000_000,
          savingsPercent: 57,
          estimatedSeconds: 32,
          throughputMbps: 55.2,
        },
      ],
    } satisfies CompressionEstimateReport);
    api.inspectAppFootprint.mockImplementation(async ({ appIds }) =>
      appIds.map((id) => MOCK_FOOTPRINTS[id]).filter(Boolean)
    );
    api.getAppSettings.mockResolvedValue(MOCK_SETTINGS);
    api.saveAppSettings.mockImplementation(async ({ settings }) => settings);
    api.getSystemDrives.mockResolvedValue(MOCK_DRIVES);
    api.getUacStatus.mockResolvedValue({ isAdmin: false } satisfies UacStatus);
    api.getUacResumeState.mockResolvedValue(null);
    api.getFileAssociationStatus.mockResolvedValue({
      enabled: false,
    } satisfies FileAssociationStatus);
    api.setFileAssociation.mockImplementation(async ({ enabled }) => ({
      enabled,
      registeredCommand: enabled ? '"C:\\Program Files\\CloneBox\\clonebox.exe" "%1"' : undefined,
    }));
    api.onJobProgress.mockResolvedValue(() => {});
    api.onOpenPackage.mockResolvedValue(() => {});
    api.onNavigate.mockResolvedValue(() => {});
    api.openInExplorer.mockResolvedValue(undefined);
  });

  afterEach(() => {
    while (activeHandles.length > 0) {
      activeHandles.pop()?.unmount();
    }
  });

  it('simulates Explorer -> Inspect Footprint -> Multi-Select -> Pack Wizard (Steps 1-4)', async () => {
    const api = vi.mocked(cloneboxApi);

    // Process Guard: first returns 1 locking process, then empty after termination
    api.checkLockingProcesses
      .mockResolvedValueOnce([
        {
          pid: 9012,
          name: 'dart.exe',
          exePath: 'C:\\src\\flutter\\bin\\cache\\dart-sdk\\bin\\dart.exe',
          lockedPaths: ['C:\\src\\flutter'],
        },
      ] satisfies LockingProcessInfo[])
      .mockResolvedValueOnce([]);
    api.terminateProcesses.mockResolvedValue([9012]);

    const packResult: PackResult = {
      packagePath: 'D:\\CloneBoxVault\\flutter-bundle.clonebox',
      sfxPath: 'D:\\CloneBoxVault\\flutter-bundle.exe',
      totalUncompressedBytes: 1_824_512_000,
      totalCompressedBytes: 412_000_000,
      compressionRatio: 0.77,
      blockCount: 8,
      durationMs: 4200,
      encrypted: true,
    };
    api.packBundle.mockResolvedValue(packResult);

    // 1. Render ExplorerPage
    const explorer = renderWithQuery(<ExplorerPage />);

    await waitForCondition(() => {
      expect(explorer.container.textContent).toContain('Flutter');
      expect(explorer.container.textContent).toContain('Node-RED');
    });

    // Switch to Dev Stacks tab and verify both stacks render
    clickEl(findButtonByText(explorer.container, 'Dev Stacks'));
    await waitForCondition(() => {
      expect(explorer.container.textContent).toContain('Flutter & Dart SDK');
      expect(explorer.container.textContent).toContain('Flow-based programming for IoT & Node.js');
    });

    // Click Details -> Inspect Full Footprint on Flutter stack -> modal opens
    const detailsBtns = Array.from(explorer.container.querySelectorAll('button')).filter((b) =>
      b.textContent?.includes('Details')
    );
    expect(detailsBtns.length).toBeGreaterThan(0);
    clickEl(detailsBtns[0]);
    const inspectBtns = Array.from(document.body.querySelectorAll('button')).filter((b) =>
      b.textContent?.includes('Inspect Full Footprint') || b.textContent?.includes('Inspect Footprint')
    );
    expect(inspectBtns.length).toBeGreaterThan(0);
    clickEl(inspectBtns[0]);

    await waitForCondition(() => {
      const dialog = document.body.querySelector('[role="dialog"]');
      expect(dialog).not.toBeNull();
      expect(dialog?.textContent).toContain('Deep Footprint Inspector');
    });

    // Close modal
    clickEl(findButtonByText(document.body.querySelector('[role="dialog"]')!, 'Close'));
    await waitForCondition(() => {
      expect(explorer.container.querySelector('[role="dialog"]')).toBeNull();
    });

    // Switch back to Installed Apps and multi-select Flutter + Node-RED
    clickEl(findButtonByText(explorer.container, 'Installed Apps'));
    await waitForCondition(() => {
      expect(explorer.container.querySelector('input[aria-label="Flutter"]')).not.toBeNull();
      expect(explorer.container.querySelector('input[aria-label="Node-RED"]')).not.toBeNull();
    });

    clickEl(explorer.container.querySelector('input[aria-label="Flutter"]')!);
    clickEl(explorer.container.querySelector('input[aria-label="Node-RED"]')!);

    await waitForCondition(() => {
      expect(explorer.container.textContent).toContain('Pack Selected as Bundle (2)');
    });

    // Trigger Pack handoff
    clickEl(findButtonByText(explorer.container, 'Pack Selected as Bundle (2)'));
    expect(mockNavigate).toHaveBeenCalledWith({ to: '/pack' });
    const rawHandoff = sessionStorage.getItem('clonebox:pack-handoff');
    expect(rawHandoff).not.toBeNull();
    expect(JSON.parse(rawHandoff!)).toEqual({
      appIds: ['flutter-app', 'nodered-app'],
      mode: 'full',
    });

    explorer.unmount();

    // 2. Render PackPage consuming handoff
    const pack = renderWithQuery(<PackPage />);

    await waitForCondition(() => {
      expect(pack.container.textContent).toContain('Selected Apps & Dev Stacks (2)');
      expect(pack.container.textContent).toContain('Flutter');
      expect(pack.container.textContent).toContain('Node-RED');
    });

    // Step 1 -> Step 2
    clickEl(findButtonByText(pack.container, 'Next'));
    await waitForCondition(() => {
      expect(pack.container.textContent).toContain('Layer Controls');
      expect(pack.container.textContent).toContain('Per-App Memory & Settings Subkeys');
    });

    // Step 2 -> Step 3
    clickEl(findButtonByText(pack.container, 'Next'));
    await waitForCondition(() => {
      expect(pack.container.textContent).toContain('Package Identity & Destination');
      expect(pack.container.textContent).toContain('AMD Ryzen 9 7950X');
      expect(pack.container.textContent).toContain('32 Threads');
      expect(pack.container.textContent).toContain('Est. Output Size');
      expect(pack.container.textContent).toContain('Fast (3)');
      expect(pack.container.textContent).toContain('Balanced (9)');
      expect(pack.container.textContent).toContain('Ultra (17)');
    });

    // Enable password encryption & fill passwords
    clickEl(findSwitchByLabel(pack.container, 'Encrypt package with password'));
    await waitForCondition(() => {
      expect(pack.container.querySelectorAll('input[type="password"]').length).toBe(2);
    });
    const pwInputs = Array.from(
      pack.container.querySelectorAll('input[type="password"]')
    ) as HTMLInputElement[];
    setInputValue(pwInputs[0], 'StrongPass#2026');
    setInputValue(pwInputs[1], 'StrongPass#2026');
    expect(pack.container.textContent).toContain('Very Strong');

    // Select Both (.clonebox + .exe) output mode
    clickEl(findButtonByText(pack.container, 'Both (.clonebox + .exe)'));

    // Run Process Guard -> detect dart.exe -> terminate all -> verify clean
    clickEl(findButtonByText(pack.container, 'Check Locking Processes'));
    await waitForCondition(() => {
      expect(pack.container.textContent).toContain('dart.exe');
      expect(pack.container.textContent).toContain('PID 9012');
    });

    clickEl(findButtonByText(pack.container, 'Safely Terminate Locking Processes'));
    await waitForCondition(() => {
      expect(api.terminateProcesses).toHaveBeenCalledWith({ pids: [9012] });
      expect(pack.container.textContent).toContain('No locking processes found');
    });

    // Step 3 -> Step 4: Submit packBundle
    clickEl(findButtonByText(pack.container, 'Start Packing Now'));

    await waitForCondition(() => {
      expect(api.packBundle).toHaveBeenCalledTimes(1);
      expect(pack.container.textContent).toContain('Package Created Successfully!');
      expect(pack.container.textContent).toContain('D:\\CloneBoxVault\\flutter-bundle.clonebox');
      expect(pack.container.textContent).toContain('D:\\CloneBoxVault\\flutter-bundle.exe');
    });

    const submittedConfig = api.packBundle.mock.calls[0][0].config;
    expect(submittedConfig.appIds).toEqual(['flutter-app', 'nodered-app']);
    expect(submittedConfig.password).toBe('StrongPass#2026');
    expect(submittedConfig.exportSfxExe).toBe(true);
    expect(submittedConfig.includeRuntime).toBe(true);
    expect(submittedConfig.includeCache).toBe(true);
    expect(submittedConfig.turboMode).toBe(true);
  });

  it('simulates Restore Next-Next & Smart Cache Merge with password unlock, ENV remap, UAC/Process Guard & Health Check', async () => {
    const api = vi.mocked(cloneboxApi);
    const pkgPath = 'D:\\CloneBoxVault\\flutter-nodered.clonebox';

    // First inspectPackage requires password; second with password returns full manifest
    api.inspectPackage
      .mockResolvedValueOnce({
        path: pkgPath,
        fileSizeBytes: 412_000_000,
        encrypted: true,
        requiresPassword: true,
        blocks: [],
      })
      .mockResolvedValueOnce(MOCK_INSPECTION);

    const preflightInitial: PreflightReport = {
      osArch: 'x64',
      targetArch: 'x64',
      archCompatible: true,
      requiresAdmin: true,
      isAdmin: false,
      driveChecks: [
        {
          drive: 'D:\\',
          requiredBytes: 700_000_000,
          freeBytes: 640 * 1024 ** 3,
          sufficient: true,
        },
      ],
      runtimes: [{ name: 'Git', installed: true, version: '2.47.0' }],
      lockingProcesses: [
        {
          pid: 4321,
          name: 'flutter.exe',
          exePath: 'C:\\src\\flutter\\bin\\flutter.exe',
          lockedPaths: ['C:\\Users\\Dev\\AppData\\Local\\Pub\\Cache'],
        },
      ],
      conflicts: [
        {
          pathOrKey: 'C:\\Users\\Dev\\.node-red\\settings.js',
          kind: 'file',
          reason: 'File already exists on target disk',
        },
      ],
      warnings: ['UAC elevation recommended for HKLM registry keys.'],
      canProceed: false,
    };

    const preflightCleared: PreflightReport = {
      ...preflightInitial,
      lockingProcesses: [],
      canProceed: true,
    };

    api.preflightRestore
      .mockResolvedValueOnce(preflightInitial)
      .mockResolvedValueOnce(preflightCleared);
    api.terminateProcesses.mockResolvedValue([4321]);

    const restoreRes: RestoreResult = {
      success: true,
      restoredFilesCount: 1420,
      restoredRegistryCount: 5,
      updatedEnvCount: 1,
      rolledBack: false,
      durationMs: 3100,
      healthChecks: [
        {
          label: 'Flutter SDK',
          command: 'flutter',
          passed: true,
          output: 'Flutter 3.24.0 • channel stable',
          exitCode: 0,
        },
      ],
    };
    api.restoreBundle.mockResolvedValue(restoreRes);

    const extraChecks: HealthCheckResult[] = [
      {
        label: 'Node.js',
        command: 'node',
        passed: true,
        output: 'v22.12.0',
        exitCode: 0,
      },
    ];
    api.healthCheckStack.mockResolvedValue(extraChecks);

    const restore = renderWithQuery(<RestorePage />);

    // Enter path & inspect encrypted package
    const pathInput = findInputByPlaceholder(restore.container, 'flutter-dev-stack.clonebox');
    setInputValue(pathInput, pkgPath);
    clickEl(findButtonByText(restore.container, 'Inspect Package'));

    // Password modal opens
    await waitForCondition(() => {
      const dialog = restore.container.querySelector('[role="dialog"]');
      expect(dialog).not.toBeNull();
      expect(dialog?.textContent).toContain('Encrypted Package');
    });

    const pwdInput = findInputByPlaceholder(
      restore.container.querySelector('[role="dialog"]')!,
      'Enter decryption password'
    );
    setInputValue(pwdInput, 'SecretUnlock#99');
    clickEl(findButtonByText(restore.container.querySelector('[role="dialog"]')!, 'Unlock Package'));

    await waitForCondition(() => {
      expect(restore.container.textContent).toContain('flutter-nodered');
      expect(restore.container.textContent).toContain('Smart Cache Merge');
    });

    // Test selecting Smart Cache Merge mode, then Full Install mode
    clickEl(findButtonByText(restore.container, 'Smart Cache Merge'));
    expect(restore.container.textContent).toContain('Smart Cache Merge');

    clickEl(findButtonByText(restore.container, 'Full Install'));
    clickEl(findButtonByText(restore.container, 'Next'));

    // Step 2: Heavy directory override + Live ENV Preview
    await waitForCondition(() => {
      expect(restore.container.textContent).toContain('Heavy Directory & Path Relocation Wizard');
      expect(restore.container.textContent).toContain('Live ENV Preview');
    });

    const pubCacheInput = findInputByPlaceholder(
      restore.container,
      'C:\\Users\\Dev\\AppData\\Local\\Pub\\Cache'
    );
    setInputValue(pubCacheInput, 'D:\\DevCache\\pub-cache');

    await waitForCondition(() => {
      expect(restore.container.textContent).toContain('D:\\DevCache\\pub-cache');
      expect(restore.container.textContent).toContain('1 Remapped');
    });

    // Step 2 -> Step 3 (triggers preflightRestore with canProceed: false)
    clickEl(findButtonByText(restore.container, 'Next'));
    await waitForCondition(() => {
      expect(restore.container.textContent).toContain('Administrator Privileges Required (UAC)');
      expect(restore.container.textContent).toContain('flutter.exe');
      expect(restore.container.textContent).toContain('PID: 4321');
    });
    expect(findButtonByText(restore.container, 'Start Restore Execution').disabled).toBe(true);

    // Close locking process -> re-runs preflight -> ready
    clickEl(findButtonByText(restore.container, 'Safely Close Processes'));
    await waitForCondition(() => {
      expect(api.terminateProcesses).toHaveBeenCalledWith({ pids: [4321] });
      expect(restore.container.textContent).toContain('Ready to Restore');
      expect(findButtonByText(restore.container, 'Start Restore Execution').disabled).toBe(false);
    });

    // Step 3 -> Step 4: Execute restoreBundle
    clickEl(findButtonByText(restore.container, 'Start Restore Execution'));
    await waitForCondition(() => {
      expect(api.restoreBundle).toHaveBeenCalledTimes(1);
      expect(restore.container.textContent).toContain('Restore Completed Successfully');
      expect(restore.container.textContent).toContain('1420');
      expect(restore.container.textContent).toContain('Flutter 3.24.0');
    });

    const restoreConfig = api.restoreBundle.mock.calls[0][0].config;
    expect(restoreConfig.mode).toBe('full');
    expect(restoreConfig.heavyDirOverrides).toEqual({
      'pub-cache': 'D:\\DevCache\\pub-cache',
    });

    // Run additional stack health check
    clickEl(findButtonByText(restore.container, 'node -v'));
    await waitForCondition(() => {
      expect(api.healthCheckStack).toHaveBeenCalledWith({
        checks: [{ label: 'Node.js', command: 'node', args: ['-v'] }],
      });
      expect(restore.container.textContent).toContain('v22.12.0');
    });
  });

  it('simulates Box Vault (Inspect, BLAKE3 Verify, Delete), Mover & Purge & Logs, and Settings', async () => {
    const api = vi.mocked(cloneboxApi);

    // ---- 1. VaultPage ----
    const vaultPkg: VaultPackageSummary = {
      path: 'D:\\CloneBoxVault\\flutter-nodered.clonebox',
      fileName: 'flutter-nodered.clonebox',
      packageName: 'flutter-nodered',
      fileSizeBytes: 412_000_000,
      createdAt: '2026-12-16T09:00:00Z',
      encrypted: false,
      appCount: 2,
      appNames: ['Flutter', 'Node-RED'],
      totalLayerCount: 3,
      hasSfxSibling: false,
    };
    const standaloneExePkg: VaultPackageSummary = {
      path: 'D:\\CloneBoxVault\\portable-tools.exe',
      fileName: 'portable-tools.exe',
      packageName: 'portable-tools',
      fileSizeBytes: 185_000_000,
      createdAt: '2026-12-16T10:00:00Z',
      encrypted: false,
      appCount: 1,
      appNames: ['Node-RED'],
      totalLayerCount: 2,
      hasSfxSibling: true,
      isStandaloneSfx: true,
    };
    api.listVaultPackages.mockResolvedValue([vaultPkg, standaloneExePkg]);
    api.inspectPackage.mockResolvedValue({ ...MOCK_INSPECTION, encrypted: false });
    api.verifyPackageIntegrity.mockResolvedValue({
      packagePath: vaultPkg.path,
      valid: true,
      checkedBlocks: 3,
      failedBlocks: [],
      durationMs: 240,
    } satisfies VerifyPackageResult);
    api.deleteVaultPackage.mockResolvedValue(true);

    const vault = renderWithQuery(<VaultPage />);
    await waitForCondition(() => {
      expect(vault.container.textContent).toContain('flutter-nodered');
      expect(vault.container.textContent).toContain('portable-tools');
      expect(vault.container.textContent).toContain('Standalone .exe');
      expect(vault.container.textContent).toContain('D:\\CloneBoxVault');
    });

    // Inspect Modal
    clickEl(findButtonByText(vault.container, 'Inspect'));
    await waitForCondition(() => {
      const dialog = vault.container.querySelector('[role="dialog"]');
      expect(dialog?.textContent).toContain('Package Layer Inspector');
      expect(dialog?.textContent).toContain('flutter-app:runtime');
    });
    clickEl(findButtonByText(vault.container.querySelector('[role="dialog"]')!, 'Close'));
    await waitForCondition(() => {
      expect(vault.container.querySelector('[role="dialog"]')).toBeNull();
    });

    // Verify BLAKE3 Modal
    clickEl(findButtonByText(vault.container, 'Verify BLAKE3'));
    await waitForCondition(() => {
      const dialog = vault.container.querySelector('[role="dialog"]');
      expect(dialog?.textContent).toContain('Integrity Verified (100% Valid)');
    });
    clickEl(findButtonByText(vault.container.querySelector('[role="dialog"]')!, 'Close'));
    await waitForCondition(() => {
      expect(vault.container.querySelector('[role="dialog"]')).toBeNull();
    });

    // Delete Confirm Modal
    const deleteBtn = vault.container.querySelector('button[title="Delete"]')!;
    clickEl(deleteBtn);
    await waitForCondition(() => {
      const dialog = vault.container.querySelector('[role="dialog"]');
      expect(dialog?.textContent).toContain('Confirm Package Deletion');
    });
    clickEl(
      findButtonByText(vault.container.querySelector('[role="dialog"]')!, 'Delete Permanently')
    );
    await waitForCondition(() => {
      expect(api.deleteVaultPackage).toHaveBeenCalledWith({ path: vaultPkg.path });
    });
    vault.unmount();

    // ---- 2. MoverPage (Local Mover + Clean Purge + Activity Logs) ----
    api.checkLockingProcesses.mockResolvedValue([]);
    api.moveLocalApp.mockResolvedValue({
      success: true,
      sourcePath: 'C:\\Program Files\\Node-RED',
      targetPath: 'D:\\CloneBoxMoved\\Node-RED',
      strategy: 'remap',
      movedBytes: 320_000_000,
      filesMoved: 410,
      rolledBack: false,
      durationMs: 1850,
    } satisfies MoveLocalResult);
    api.purgeApp.mockResolvedValue({
      success: true,
      removedPaths: ['C:\\Program Files\\Node-RED'],
      removedRegistryKeys: ['HKCU\\Software\\Node-RED'],
      freedBytes: 324_500_000,
      backupPath: 'D:\\CloneBoxVault\\nodered-backup.clonebox',
    } satisfies PurgeResult);

    const logs: ActivityLogEntry[] = [
      {
        id: 'log-1',
        timestamp: '2026-12-16T09:10:00Z',
        action: 'pack',
        title: 'Packed Flutter Bundle',
        status: 'success',
        details: '8 blocks written',
        bytesProcessed: 412_000_000,
        durationMs: 4200,
      },
      {
        id: 'log-2',
        timestamp: '2026-12-16T09:20:00Z',
        action: 'move',
        title: 'Moved Node-RED to D:\\',
        status: 'success',
        details: 'Remapped registry & ENV',
        bytesProcessed: 320_000_000,
        durationMs: 1850,
      },
    ];
    api.getActivityLogs.mockResolvedValue(logs);
    vi.mocked(saveDialog).mockResolvedValue('D:\\logs\\clonebox-activity.json');
    api.exportActivityLogs.mockResolvedValue('D:\\logs\\clonebox-activity.json');
    vi.mocked(openDialog).mockResolvedValue('D:\\CustomTarget');

    const mover = renderWithQuery(<MoverPage />);
    await waitForCondition(() => {
      expect(mover.container.textContent).toContain('System Drives Overview');
      expect(mover.container.textContent).toContain('Node-RED');
    });

    // Pick Node-RED, switch strategy to remap, execute move
    clickEl(findButtonByText(mover.container, 'Node-RED'));
    await waitForCondition(() => {
      expect(mover.container.textContent).toContain('Selected: Node-RED');
    });
    clickEl(findButtonByText(mover.container, 'Move + Remap Registry & ENV'));
    clickEl(findButtonByText(mover.container, 'Execute Drive Move'));
    await waitForCondition(() => {
      expect(api.moveLocalApp).toHaveBeenCalledTimes(1);
      expect(mover.container.textContent).toContain('Move Completion Report');
    });
    expect(api.moveLocalApp.mock.calls[0][0].config.strategy).toBe('remap');

    // Clean Purge Tab
    clickEl(findButtonByText(mover.container, 'Clean Purge'));
    await waitForCondition(() => {
      expect(mover.container.textContent).toContain('Pick an App to Inspect Footprint');
    });
    clickEl(findButtonByText(mover.container, 'Node-RED'));
    await waitForCondition(() => {
      expect(mover.container.textContent).toContain('Select Footprint Items — Node-RED');
    });
    clickEl(findButtonByText(mover.container, 'Run Clean Purge'));
    await waitForCondition(() => {
      expect(mover.container.querySelector('[role="dialog"]')?.textContent).toContain(
        'Confirm Clean Purge'
      );
    });
    clickEl(findButtonByText(mover.container.querySelector('[role="dialog"]')!, 'Confirm Purge'));
    await waitForCondition(() => {
      expect(api.purgeApp).toHaveBeenCalledTimes(1);
      expect(mover.container.textContent).toContain('1 paths • 1 keys');
    });

    // Activity Logs Tab: filter & export
    clickEl(findButtonByText(mover.container, 'Activity Logs'));
    await waitForCondition(() => {
      expect(mover.container.textContent).toContain('Packed Flutter Bundle');
      expect(mover.container.textContent).toContain('Moved Node-RED to D:\\');
    });

    const actionSelect = mover.container.querySelector(
      'select[aria-label="Filter by action"]'
    ) as HTMLSelectElement;
    setSelectValue(actionSelect, 'move');
    await waitForCondition(() => {
      expect(mover.container.textContent).not.toContain('Packed Flutter Bundle');
      expect(mover.container.textContent).toContain('Moved Node-RED to D:\\');
    });

    clickEl(findButtonByText(mover.container, 'Export JSON'));
    await waitForCondition(() => {
      expect(api.exportActivityLogs).toHaveBeenCalledWith({
        format: 'json',
        targetPath: 'D:\\logs\\clonebox-activity.json',
      });
    });
    mover.unmount();

    // ---- 3. SettingsPage (Theme Switch, Preset Click, File Association Toggle) ----
    const settings = renderWithQuery(<SettingsPage />);
    await waitForCondition(() => {
      expect(settings.container.textContent).toContain('Visual Identity & Color Studio');
    });

    clickEl(findButtonByText(settings.container, 'Dark Mode'));
    expect(useUIStore.getState().theme).toBe('dark');

    clickEl(findButtonByText(settings.container, 'Emerald Forest'));
    expect(useUIStore.getState().primaryColor).toBe('emerald');
    expect(useUIStore.getState().customColors.primaryAccent).toBe('#10B981');

    clickEl(findButtonByText(settings.container, 'Engine, Vault & Windows'));
    await waitForCondition(() => {
      expect(settings.container.textContent).toContain('Register .clonebox Now');
    });

    clickEl(findButtonByText(settings.container, 'Register .clonebox Now'));
    await waitForCondition(() => {
      expect(api.setFileAssociation).toHaveBeenCalledWith({ enabled: true });
      expect(settings.container.textContent).toContain('Unregister .clonebox');
    });
  });

  it('simulates Explorer Smart App Filters (Running Now, Games, System) and Custom Dev Stack creation', async () => {
    const api = vi.mocked(cloneboxApi);
    const smartApps: InstalledApp[] = [
      {
        id: 'app-game-1',
        name: 'Steam Client',
        version: '2.10',
        publisher: 'Valve',
        installLocation: 'D:\\Games\\Steam',
        displayIcon: '',
        estimatedSizeBytes: 850_000_000,
        category: 'app',
        linkedAppIds: [],
        appGroup: 'games',
        isRunning: true,
      },
      {
        id: 'app-sys-1',
        name: 'Microsoft Visual C++ 2022 Redistributable',
        version: '14.40',
        publisher: 'Microsoft Corporation',
        installLocation: 'C:\\Windows\\System32',
        displayIcon: '',
        estimatedSizeBytes: 65_000_000,
        category: 'app',
        linkedAppIds: [],
        appGroup: 'system',
        isRunning: false,
      },
      {
        id: 'app-dev-1',
        name: 'Android Studio',
        version: '2024.2',
        publisher: 'Google LLC',
        installLocation: 'C:\\Program Files\\Android\\Android Studio',
        displayIcon: '',
        estimatedSizeBytes: 2_100_000_000,
        category: 'dev_stack',
        linkedAppIds: ['flutter-app'],
        recipeId: 'android_studio',
        appGroup: 'dev',
        isRunning: false,
      },
    ];

    const createdCustomStack: DevStack = {
      id: 'custom-go-workspace',
      recipeId: 'custom-go-workspace',
      name: 'Go Workspace',
      description: 'Go toolchain, GOPATH, and module cache',
      detected: true,
      rootPath: 'C:\\Program Files\\Go',
      heavyDirs: [],
      envVars: [
        {
          scope: 'user',
          name: 'GOPATH',
          value: 'C:\\Users\\Dev\\go',
          isPathList: false,
          matchedTokens: [],
        },
      ],
      linkedStackIds: ['vscode', 'dev_dotfiles'],
      iconKey: 'custom',
      isCustom: true,
    };

    api.scanInstalledApps.mockResolvedValue(smartApps);
    api.addCustomDevStack.mockResolvedValue([...MOCK_STACKS, createdCustomStack]);
    api.removeCustomDevStack.mockResolvedValue(MOCK_STACKS);

    const explorer = renderWithQuery(<ExplorerPage />);

    await waitForCondition(() => {
      expect(explorer.container.textContent).toContain('Steam Client');
      expect(explorer.container.textContent).toContain('Microsoft Visual C++');
      expect(explorer.container.textContent).toContain('Android Studio');
    });

    const filtersBar = explorer.container.querySelector('[data-tour="explorer-filters"]')!;

    // Smart Filter: Running Now -> isolates Steam Client only
    clickEl(findButtonByText(filtersBar, 'Running Now'));
    await waitForCondition(() => {
      expect(explorer.container.textContent).toContain('Steam Client');
      expect(explorer.container.textContent).not.toContain('Microsoft Visual C++');
      expect(explorer.container.textContent).not.toContain('Android Studio');
    });

    // Smart Filter: Games -> isolates Steam Client
    clickEl(findButtonByText(filtersBar, 'Games'));
    await waitForCondition(() => {
      expect(explorer.container.textContent).toContain('Steam Client');
      expect(explorer.container.textContent).not.toContain('Microsoft Visual C++');
    });

    // Smart Filter: System -> isolates Microsoft Visual C++
    clickEl(findButtonByText(filtersBar, 'System'));
    await waitForCondition(() => {
      expect(explorer.container.textContent).toContain('Microsoft Visual C++');
      expect(explorer.container.textContent).not.toContain('Steam Client');
    });

    // Reset filter via All pill & switch to Dev Stacks tab to add a Custom Dev Stack
    clickEl(findButtonByText(filtersBar, 'All'));
    await waitForCondition(() => {
      expect(explorer.container.textContent).toContain('Steam Client');
      expect(explorer.container.textContent).toContain('Android Studio');
    });
    clickEl(findButtonByText(explorer.container, 'Dev Stacks'));
    await waitForCondition(() => {
      expect(explorer.container.textContent).toContain('Add Custom Dev Stack');
    });

    clickEl(findButtonByText(explorer.container, 'Add Custom Dev Stack'));
    await waitForCondition(() => {
      const dialog = explorer.container.querySelector('[role="dialog"]');
      expect(dialog?.textContent).toContain('Add Custom Dev Stack');
    });

    const dialog = explorer.container.querySelector('[role="dialog"]')!;
    clickEl(findButtonByText(dialog, '+ Go SDK'));
    clickEl(findButtonByText(dialog, 'Save Custom Stack'));

    await waitForCondition(() => {
      expect(api.addCustomDevStack).toHaveBeenCalledTimes(1);
      expect(explorer.container.textContent).toContain('Go Workspace');
    });

    const submitted = api.addCustomDevStack.mock.calls[0][0].stack;
    expect(submitted.name).toBe('Go Workspace');
    expect(submitted.envVarNames).toEqual(['GOPATH', 'GOROOT', 'GOMODCACHE']);
  });

  it('guards CleanPurge against rapid-click race condition and shows UAC warning for Program Files / HKLM', async () => {
    const api = vi.mocked(cloneboxApi);
    const illustratorApp: InstalledApp = {
      id: 'illustrator-app',
      name: 'Adobe Illustrator',
      version: '28.0',
      publisher: 'Adobe',
      installLocation: 'C:\\Program Files\\Adobe\\Adobe Illustrator',
      displayIcon: '',
      estimatedSizeBytes: 3_200_000_000,
      category: 'app',
      registryKey: 'HKLM\\SOFTWARE\\Adobe\\Illustrator',
      linkedAppIds: [],
    };
    const gameApp: InstalledApp = {
      id: 'away-out-app',
      name: 'A Way Out',
      version: '1.0',
      publisher: 'EA',
      installLocation: 'D:\\Games\\AWayOut',
      displayIcon: '',
      estimatedSizeBytes: 22_000_000_000,
      category: 'app',
      registryKey: 'HKCU\\Software\\Hazelight\\AWayOut',
      linkedAppIds: [],
    };

    const illustratorFp: AppFootprint = {
      appId: 'illustrator-app',
      appName: 'Adobe Illustrator',
      installLocation: 'C:\\Program Files\\Adobe\\Adobe Illustrator',
      runtimeSizeBytes: 3_200_000_000,
      memoryItems: [],
      cachePaths: [],
      registryKeys: [{ hive: 'HKLM', keyPath: 'SOFTWARE\\Adobe\\Illustrator', valueCount: 5 }],
      shortcuts: [],
      envVars: [],
      linkedAppIds: [],
      totalSizeBytes: 3_200_000_000,
      relocationItems: [],
    };
    const gameFp: AppFootprint = {
      appId: 'away-out-app',
      appName: 'A Way Out',
      installLocation: 'D:\\Games\\AWayOut',
      runtimeSizeBytes: 22_000_000_000,
      memoryItems: [],
      cachePaths: [],
      registryKeys: [{ hive: 'HKCU', keyPath: 'Software\\Hazelight\\AWayOut', valueCount: 2 }],
      shortcuts: [],
      envVars: [],
      linkedAppIds: [],
      totalSizeBytes: 22_000_000_000,
      relocationItems: [],
    };

    let resolveSlowIllustrator!: (fps: AppFootprint[]) => void;
    api.scanInstalledApps.mockResolvedValue([illustratorApp, gameApp]);
    api.inspectAppFootprint.mockImplementation(({ appIds }) => {
      if (appIds[0] === 'illustrator-app') {
        return new Promise<AppFootprint[]>((resolve) => {
          resolveSlowIllustrator = resolve;
        });
      }
      return Promise.resolve([gameFp]);
    });

    const mover = renderWithQuery(<MoverPage />);
    clickEl(findButtonByText(mover.container, 'Clean Purge'));

    await waitForCondition(() => {
      expect(mover.container.textContent).toContain('Adobe Illustrator');
      expect(mover.container.textContent).toContain('A Way Out');
    });

    // Rapidly click Illustrator (slow), then A Way Out (fast)
    clickEl(findButtonByText(mover.container, 'Adobe Illustrator'));
    clickEl(findButtonByText(mover.container, 'A Way Out'));

    await waitForCondition(() => {
      expect(mover.container.textContent).toContain('Select Footprint Items — A Way Out');
      expect(mover.container.textContent).toContain('D:\\Games\\AWayOut');
    });

    // Now resolve the stale slow Illustrator response -> MUST NOT contaminate A Way Out!
    await act(async () => {
      resolveSlowIllustrator([illustratorFp]);
      await Promise.resolve();
    });
    await flushUi(2);

    expect(mover.container.textContent).toContain('Select Footprint Items — A Way Out');
    expect(mover.container.textContent).toContain('D:\\Games\\AWayOut');
    expect(mover.container.textContent).not.toContain('SOFTWARE\\Adobe\\Illustrator');
    expect(mover.container.textContent).not.toContain('C:\\Program Files\\Adobe\\Adobe Illustrator');

    // Now select Adobe Illustrator -> triggers UAC Administrator warning banner
    api.inspectAppFootprint.mockResolvedValueOnce([illustratorFp]);
    clickEl(findButtonByText(mover.container, 'Adobe Illustrator'));

    await waitForCondition(() => {
      expect(mover.container.textContent).toContain('Select Footprint Items — Adobe Illustrator');
      expect(mover.container.textContent).toContain('Administrator Privileges Required (UAC)');
      expect(mover.container.textContent).toContain('Restart as Admin (UAC)');
    });
  });

  it('shows only detected Dev Stacks by default in Explorer and restores live PackPage Step 4 session', async () => {
    const api = vi.mocked(cloneboxApi);
    const undetectedDocker: DevStack = {
      id: 'stack-docker',
      recipeId: 'docker',
      name: 'Docker Desktop & Containers',
      description: 'Docker CLI and local container data',
      detected: false,
      heavyDirs: [],
      envVars: [],
      linkedStackIds: ['dev_dotfiles'],
      iconKey: 'docker',
    };

    api.scanDevStacks.mockResolvedValue([...MOCK_STACKS, undetectedDocker]);

    const explorer = renderWithQuery(<ExplorerPage />);
    await waitForCondition(() => {
      expect(explorer.container.textContent).toContain('Dev Stacks');
    });

    clickEl(findButtonByText(explorer.container, 'Dev Stacks'));
    await waitForCondition(() => {
      expect(explorer.container.textContent).toContain('Flutter');
    });
    expect(explorer.container.textContent).not.toContain('Docker Desktop & Containers');
    explorer.unmount();

    // Simulate returning to /pack while a pack job is actively running
    api.cancelJob.mockResolvedValue(true);
    useJobStore.setState({
      activeJob: {
        jobId: 'pack-live-1',
        jobType: 'pack',
        stage: 'Compressing layer',
        percent: 62,
        processedBytes: 620_000_000,
        totalBytes: 1_000_000_000,
        speedMbps: 145.2,
        done: false,
        cancelled: false,
      },
      packSession: {
        inProgress: true,
        packageName: 'live-bundle',
        outputPath: 'D:\\CloneBoxVault\\live-bundle.clonebox',
        result: null,
        error: null,
      },
    });

    const pack = renderWithQuery(<PackPage />);
    await waitForCondition(() => {
      expect(pack.container.textContent).toContain('Compressing layer');
      expect(pack.container.textContent).toContain('62%');
      expect(pack.container.textContent).toContain('live-bundle');
    });

    clickEl(findButtonByText(pack.container, 'Cancel'));
    await waitForCondition(() => {
      expect(api.cancelJob).toHaveBeenCalledWith({ jobId: 'pack-live-1' });
    });
    pack.unmount();

    // Verify Restore Step 3 existingApps card & Skip Already Installed Apps button + Standalone .exe Restore handoff
    useJobStore.setState({
      activeJob: null,
      packSession: null,
      restoreSession: null,
      pendingPackagePath: null,
    });

    const standaloneExePkg: VaultPackageSummary = {
      path: 'D:\\CloneBoxVault\\portable-tools.exe',
      fileName: 'portable-tools.exe',
      packageName: 'portable-tools',
      fileSizeBytes: 185_000_000,
      createdAt: '2026-12-16T10:00:00Z',
      encrypted: false,
      appCount: 1,
      appNames: ['Node-RED'],
      totalLayerCount: 2,
      hasSfxSibling: true,
      isStandaloneSfx: true,
    };
    api.listVaultPackages.mockResolvedValueOnce([standaloneExePkg]);
    const vaultStandalone = renderWithQuery(<VaultPage />);
    await waitForCondition(() => {
      expect(vaultStandalone.container.textContent).toContain('Standalone .exe');
    });
    clickEl(findButtonByText(vaultStandalone.container, 'Restore'));
    expect(mockNavigate).toHaveBeenCalledWith({ to: '/restore' });
    expect(sessionStorage.getItem('clonebox:restore-handoff')).toContain('portable-tools.exe');
    vaultStandalone.unmount();

    api.inspectPackage.mockResolvedValueOnce({ ...MOCK_INSPECTION, encrypted: false });
    api.preflightRestore
      .mockResolvedValueOnce({
        osArch: 'x64',
        targetArch: 'x64',
        archCompatible: true,
        requiresAdmin: false,
        isAdmin: true,
        driveChecks: [],
        runtimes: [],
        lockingProcesses: [],
        conflicts: [],
        warnings: ['Node-RED is already installed and running.'],
        existingApps: [
          {
            appId: 'nodered-app',
            appName: 'Node-RED',
            alreadyInstalled: true,
            installedVersion: '4.0.2',
            installLocation: 'C:\\Program Files\\Node-RED',
            isRunning: true,
          },
        ],
        canProceed: true,
      } satisfies PreflightReport)
      .mockResolvedValueOnce({
        osArch: 'x64',
        targetArch: 'x64',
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
      } satisfies PreflightReport);

    const restoreExisting = renderWithQuery(<RestorePage />);
    await waitForCondition(() => {
      expect(restoreExisting.container.textContent).toContain('flutter-nodered');
    });
    clickEl(findButtonByText(restoreExisting.container, 'Next'));
    await waitForCondition(() => {
      expect(restoreExisting.container.textContent).toContain('Heavy Directory & Path Relocation Wizard');
    });
    clickEl(findButtonByText(restoreExisting.container, 'Next'));
    await waitForCondition(() => {
      expect(restoreExisting.container.textContent).toContain('Already Installed or Running Apps Detected');
      expect(restoreExisting.container.textContent).toContain('Already Installed v4.0.2');
      expect(restoreExisting.container.textContent).toContain('Currently Running');
      expect(restoreExisting.container.textContent).toContain('Skip Already Installed Apps');
    });
    clickEl(findButtonByText(restoreExisting.container, 'Skip Already Installed Apps'));
    await waitForCondition(() => {
      expect(api.preflightRestore).toHaveBeenCalledTimes(2);
    });
    expect(api.preflightRestore.mock.calls[1][0].config.selectedAppIds).toEqual(['flutter-app']);
  });

  it('supports Dual EXE/Folder Custom App/Game probing in Explorer & Pack Step 2 interactive Memory/Cache Path Editor', async () => {
    const api = vi.mocked(cloneboxApi);
    const customGameId = 'custom-elden-ring';
    const suggestedGame: CustomAppEntry = {
      id: customGameId,
      name: 'Elden Ring',
      executablePath: 'D:\\Games\\EldenRing\\Game\\eldenring.exe',
      installLocation: 'D:\\Games\\EldenRing',
      publisher: 'FromSoftware',
      version: '1.12',
      appGroup: 'games',
      steamAppId: '1245620',
      engineHint: 'goldberg',
      customMemoryPaths: [],
      excludedAutoPaths: [],
      extraRegistryKeys: [],
      extraEnvVars: [],
    };
    const gameFootprint: AppFootprint = {
      appId: customGameId,
      appName: 'Elden Ring',
      version: '1.12',
      installLocation: 'D:\\Games\\EldenRing',
      runtimeSizeBytes: 50_000_000_000,
      memoryItems: [
        {
          subkey: 'AppData_EldenRing',
          label: 'Roaming Saves',
          path: 'C:\\Users\\Dev\\AppData\\Roaming\\EldenRing\\76561198000000000',
          sizeBytes: 12_000_000,
          selectedByDefault: true,
        },
        {
          subkey: 'WrongGuess',
          label: 'Wrong Temp Config',
          path: 'C:\\Users\\Dev\\AppData\\Local\\WrongGuess',
          sizeBytes: 500_000,
          selectedByDefault: true,
        },
      ],
      cachePaths: [
        {
          id: 'shader-cache',
          label: 'Shader Cache',
          path: 'C:\\Users\\Dev\\AppData\\Local\\D3DSCache',
          sizeBytes: 40_000_000,
          safety: 'relocatable',
        },
      ],
      registryKeys: [{ hive: 'HKCU', keyPath: 'Software\\FromSoftware\\EldenRing', valueCount: 2 }],
      shortcuts: [],
      envVars: [],
      linkedAppIds: [],
      totalSizeBytes: 50_052_500_000,
      relocationItems: [],
    };
    const probeRes: CustomAppProbeResult = {
      suggestedApp: suggestedGame,
      detectedExes: ['D:\\Games\\EldenRing\\Game\\eldenring.exe'],
      previewFootprint: gameFootprint,
    };
    const customInstalledGame: InstalledApp = {
      id: customGameId,
      name: 'Elden Ring',
      version: '1.12',
      publisher: 'FromSoftware',
      installLocation: 'D:\\Games\\EldenRing',
      displayIcon: '',
      estimatedSizeBytes: 50_000_000_000,
      category: 'portable',
      linkedAppIds: [],
      appGroup: 'games',
      isCustom: true,
      executablePath: 'D:\\Games\\EldenRing\\Game\\eldenring.exe',
    };

    vi.mocked(openDialog).mockResolvedValueOnce('D:\\Games\\EldenRing\\Game\\eldenring.exe');
    api.probeCustomAppSource.mockResolvedValue(probeRes);
    api.addCustomApp.mockResolvedValue([...MOCK_APPS, customInstalledGame]);
    api.removeCustomApp.mockResolvedValue(MOCK_APPS);
    api.measurePathSize.mockResolvedValue(25_000_000);
    api.saveAppPathOverride.mockImplementation(async ({ overrideConfig }) => ({
      ...gameFootprint,
      memoryItems: [
        {
          subkey: 'AppData_EldenRing',
          label: 'Roaming Saves',
          path:
            overrideConfig.memoryPathEdits?.AppData_EldenRing ??
            'C:\\Users\\Dev\\AppData\\Roaming\\EldenRing\\76561198000000000',
          sizeBytes: 25_000_000,
          selectedByDefault: true,
        },
        ...(overrideConfig.customPaths ?? [])
          .filter((cp) => cp.kind === 'memory')
          .map((cp, idx) => ({
            subkey: cp.subkey || `custom_mem_${idx}`,
            label: cp.label,
            path: cp.path,
            sizeBytes: 25_000_000,
            selectedByDefault: true,
          })),
      ],
    }));
    api.inspectAppFootprint.mockImplementation(async ({ appIds }) => {
      if (appIds.includes(customGameId)) return [gameFootprint];
      return appIds.map((id) => MOCK_FOOTPRINTS[id]).filter(Boolean);
    });
    api.packBundle.mockResolvedValue({
      packagePath: 'D:\\CloneBoxVault\\Elden-Ring.clonebox',
      totalUncompressedBytes: 50_037_000_000,
      totalCompressedBytes: 24_000_000_000,
      compressionRatio: 0.52,
      blockCount: 4,
      durationMs: 2500,
      encrypted: false,
    });

    // 1. ExplorerPage: Add Custom App via .exe selection -> appears with Custom badge -> remove
    const explorer = renderWithQuery(<ExplorerPage />);
    await waitForCondition(() => {
      expect(explorer.container.textContent).toContain('+ Add App or Game');
    });
    clickEl(findButtonByText(explorer.container, '+ Add App or Game'));
    await waitForCondition(() => {
      expect(explorer.container.querySelector('[role="dialog"]')?.textContent).toContain(
        'Select Executable (.exe)'
      );
    });

    const dialog = explorer.container.querySelector('[role="dialog"]')!;
    clickEl(findButtonByText(dialog, 'Select Executable (.exe)'));
    await waitForCondition(() => {
      expect(api.probeCustomAppSource).toHaveBeenCalledWith({
        path: 'D:\\Games\\EldenRing\\Game\\eldenring.exe',
      });
      expect(dialog.textContent).toContain('Goldberg Emu');
      expect(dialog.textContent).toContain('Steam AppID: 1245620');
      expect(dialog.textContent).toContain('Roaming Saves');
    });

    clickEl(findButtonByText(dialog, 'Save & Add to Catalog'));
    await waitForCondition(() => {
      expect(api.addCustomApp).toHaveBeenCalledTimes(1);
      expect(explorer.container.textContent).toContain('Elden Ring');
      expect(explorer.container.textContent).toContain('Custom');
    });

    const removeBtn = explorer.container.querySelector(
      'button[title="Remove custom app"]'
    ) as HTMLButtonElement;
    expect(removeBtn).not.toBeNull();
    clickEl(removeBtn);
    await waitForCondition(() => {
      expect(api.removeCustomApp).toHaveBeenCalledWith({ id: customGameId });
    });
    explorer.unmount();

    // 2. PackPage: Add custom game in Step 1 -> Step 2 Edit/Exclude/Add Memory & Cache paths -> Pack
    vi.mocked(openDialog).mockResolvedValueOnce('D:\\Games\\EldenRing\\Game\\eldenring.exe');
    const pack = renderWithQuery(<PackPage />);
    await waitForCondition(() => {
      expect(pack.container.textContent).toContain('+ Add App or Game');
    });

    clickEl(findButtonByText(pack.container, '+ Add App or Game'));
    await waitForCondition(() => {
      expect(pack.container.querySelector('[role="dialog"]')).not.toBeNull();
    });
    const packDialog = pack.container.querySelector('[role="dialog"]')!;
    clickEl(findButtonByText(packDialog, 'Select Executable (.exe)'));
    await waitForCondition(() => {
      expect(packDialog.textContent).toContain('Elden Ring');
    });
    clickEl(findButtonByText(packDialog, 'Save & Add to Catalog'));
    await waitForCondition(() => {
      expect(pack.container.textContent).toContain('Selected Apps & Dev Stacks (1)');
      expect(pack.container.textContent).toContain('Elden Ring');
    });

    // Step 1 -> Step 2
    clickEl(findButtonByText(pack.container, 'Next'));
    await waitForCondition(() => {
      expect(pack.container.textContent).toContain('Roaming Saves');
      expect(pack.container.textContent).toContain('Wrong Temp Config');
    });

    // Edit memory path for Roaming Saves
    const editBtn = pack.container.querySelector(
      'button[aria-label="Edit Path Roaming Saves"]'
    ) as HTMLButtonElement;
    clickEl(editBtn);
    const editInput = findInputByPlaceholder(pack.container, 'Enter path or browse folder...');
    setInputValue(editInput, 'D:\\Games\\EldenRing\\SavesOverride');
    // Click check button inside the inline edit container
    const editCheckBtn = editInput.parentElement?.parentElement?.querySelectorAll('button')[1];
    expect(editCheckBtn).toBeTruthy();
    clickEl(editCheckBtn!);
    await waitForCondition(() => {
      expect(pack.container.textContent).toContain('D:\\Games\\EldenRing\\SavesOverride');
      expect(api.measurePathSize).toHaveBeenCalledWith({
        path: 'D:\\Games\\EldenRing\\SavesOverride',
      });
    });

    // Exclude Wrong Temp Config
    const excludeBtn = pack.container.querySelector(
      'button[aria-label="Exclude Wrong Temp Config"]'
    ) as HTMLButtonElement;
    clickEl(excludeBtn);
    await waitForCondition(() => {
      expect(pack.container.textContent).not.toContain('Wrong Temp Config');
      expect(pack.container.textContent).toContain('Restore Excluded Paths (1)');
    });

    // Add Custom Memory Path
    clickEl(findButtonByText(pack.container, '+ Add Memory / Save Path'));
    await waitForCondition(() => {
      expect(pack.container.querySelector('input[placeholder*="SaveGames"]')).not.toBeNull();
    });
    const lblInput = findInputByPlaceholder(pack.container, 'SaveGames');
    const pathValInput = findInputByPlaceholder(pack.container, 'Enter path or browse folder...');
    setInputValue(lblInput, 'Goldberg Saves');
    setInputValue(pathValInput, 'C:\\Users\\Dev\\AppData\\Roaming\\GSE Saves\\1245620');
    const exactAddBtn = Array.from(pack.container.querySelectorAll('button')).find(
      (b) => b.textContent?.trim() === 'Add'
    );
    expect(exactAddBtn).toBeTruthy();
    clickEl(exactAddBtn!);
    await waitForCondition(() => {
      expect(pack.container.textContent).toContain('Goldberg Saves');
      expect(pack.container.textContent).toContain('GSE Saves\\1245620');
    });

    // Save Path Edits to settings (returns footprint already containing custom paths -> must NOT duplicate)
    clickEl(findButtonByText(pack.container, 'Save Path Edits'));
    await waitForCondition(() => {
      expect(api.saveAppPathOverride).toHaveBeenCalledTimes(1);
    });
    const goldbergMatches = pack.container.textContent?.match(/Goldberg Saves/g) ?? [];
    expect(goldbergMatches.length).toBe(1);

    // Step 2 -> Step 3 -> Step 4
    clickEl(findButtonByText(pack.container, 'Next'));
    await waitForCondition(() => {
      expect(pack.container.textContent).toContain('Start Packing Now');
    });
    clickEl(findButtonByText(pack.container, 'Start Packing Now'));
    await waitForCondition(() => {
      expect(api.packBundle).toHaveBeenCalledTimes(1);
      expect(pack.container.textContent).toContain('Package Created Successfully!');
    });

    const submittedConfig = api.packBundle.mock.calls[0][0].config;
    expect(submittedConfig.footprintOverrides?.[customGameId]).toEqual({
      memoryPathEdits: {
        AppData_EldenRing: 'D:\\Games\\EldenRing\\SavesOverride',
      },
      customPaths: [
        expect.objectContaining({
          label: 'Goldberg Saves',
          path: 'C:\\Users\\Dev\\AppData\\Roaming\\GSE Saves\\1245620',
          kind: 'memory',
        }),
      ],
      excludedPaths: ['C:\\Users\\Dev\\AppData\\Local\\WrongGuess'],
    });
  }, 15000);
});
