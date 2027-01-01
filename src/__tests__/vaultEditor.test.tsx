import React, { act } from 'react';
import { createRoot } from 'react-dom/client';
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

import { save as saveDialog } from '@tauri-apps/plugin-dialog';
import { cloneboxApi } from '@/core/ipc/cloneboxApi';
import { VaultPage } from '@/features/vault';
import { StepComponents } from '@/features/pack/StepComponents';
import type {
  AppSettings,
  DevStack,
  DriveInfo,
  EditPackageResult,
  InstalledApp,
  JobProgressEvent,
  PackageInspection,
  VaultPackageSummary,
} from '@/types/clonebox';

const mountedRoots: Array<{ container: HTMLElement; unmount: () => void }> = [];

function mountEl(ui: React.ReactElement, existingQueryClient?: QueryClient) {
  const container = document.createElement('div');
  document.body.appendChild(container);
  const root = createRoot(container);
  const qc =
    existingQueryClient ??
    new QueryClient({
      defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
    });
  act(() => {
    root.render(<QueryClientProvider client={qc}>{ui}</QueryClientProvider>);
  });
  const handle = {
    container,
    queryClient: qc,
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

function findBtns(root: ParentNode, text: string): HTMLButtonElement[] {
  return Array.from(root.querySelectorAll('button')).filter((b) =>
    (b.textContent || '').toLowerCase().includes(text.toLowerCase())
  );
}

function findBtn(root: ParentNode, text: string): HTMLButtonElement | undefined {
  return findBtns(root, text)[0];
}

function clickEl(el: HTMLElement | undefined) {
  expect(el).toBeDefined();
  act(() => {
    el!.click();
  });
}

function setInputValue(input: HTMLInputElement, value: string) {
  const setter = Object.getOwnPropertyDescriptor(window.HTMLInputElement.prototype, 'value')?.set;
  act(() => {
    setter?.call(input, value);
    input.dispatchEvent(new Event('input', { bubbles: true }));
    input.dispatchEvent(new Event('change', { bubbles: true }));
  });
}

const DEFAULT_SETTINGS: AppSettings = {
  vaultDir: 'C:\\CloneBox Vault',
  extraVaultDirs: [],
  defaultCompressionLevel: 6,
  closeToTray: false,
  enableNotifications: true,
  customExclusionGlobs: [],
};

const SAMPLE_PACKAGES: VaultPackageSummary[] = [
  {
    path: 'C:\\CloneBox Vault\\DevBundle.clonebox',
    fileName: 'DevBundle.clonebox',
    packageName: 'DevBundle',
    fileSizeBytes: 500 * 1024 * 1024,
    createdAt: '2026-12-18T00:00:00Z',
    encrypted: false,
    appCount: 2,
    appNames: ['VS Code', 'Git'],
    totalLayerCount: 5,
    hasSfxSibling: false,
    isStandaloneSfx: false,
  },
  {
    path: 'C:\\CloneBox Vault\\HollowKnight.exe',
    fileName: 'HollowKnight.exe',
    packageName: 'HollowKnightSFX',
    fileSizeBytes: 800 * 1024 * 1024,
    createdAt: '2026-12-18T01:00:00Z',
    encrypted: true,
    appCount: 1,
    appNames: ['Hollow Knight'],
    totalLayerCount: 3,
    hasSfxSibling: false,
    isStandaloneSfx: true,
  },
];

const SAMPLE_INSPECTION: PackageInspection = {
  path: 'C:\\CloneBox Vault\\DevBundle.clonebox',
  fileSizeBytes: 500 * 1024 * 1024,
  encrypted: false,
  requiresPassword: false,
  manifest: {
    formatVersion: 2,
    packageName: 'DevBundle',
    createdAt: '2026-12-18T00:00:00Z',
    machineName: 'WORKSTATION',
    osArch: 'x86_64',
    appIds: ['vscode', 'git'],
    apps: [
      {
        id: 'vscode',
        name: 'VS Code',
        version: '1.95.0',
        linkedAppIds: [],
      },
      {
        id: 'git',
        name: 'Git',
        version: '2.47.0',
        linkedAppIds: [],
      },
    ],
    heavyDirs: [],
    envVars: [],
    dependencyOrder: ['git', 'vscode'],
  },
  blocks: [
    {
      key: 'vscode/runtime',
      appId: 'vscode',
      layer: 'runtime',
      offset: 1024,
      compressedSize: 250 * 1024 * 1024,
      uncompressedSize: 550 * 1024 * 1024,
      blake3: 'aaaa1111',
      encrypted: false,
    },
    {
      key: 'vscode/memory/userdata',
      appId: 'vscode',
      layer: 'memory',
      subkey: 'userdata',
      offset: 250_001_024,
      compressedSize: 50 * 1024 * 1024,
      uncompressedSize: 120 * 1024 * 1024,
      blake3: 'bbbb2222',
      encrypted: false,
    },
    {
      key: 'vscode/registry',
      appId: 'vscode',
      layer: 'registry',
      offset: 300_001_024,
      compressedSize: 1024,
      uncompressedSize: 4096,
      blake3: 'cccc3333',
      encrypted: false,
    },
    {
      key: 'git/runtime',
      appId: 'git',
      layer: 'runtime',
      offset: 300_002_048,
      compressedSize: 180 * 1024 * 1024,
      uncompressedSize: 380 * 1024 * 1024,
      blake3: 'dddd4444',
      encrypted: false,
    },
    {
      key: 'git/env',
      appId: 'git',
      layer: 'env',
      offset: 480_002_048,
      compressedSize: 512,
      uncompressedSize: 1024,
      blake3: 'eeee5555',
      encrypted: false,
    },
  ],
};

const CATALOG_APPS: InstalledApp[] = [
  {
    id: 'vscode',
    name: 'VS Code',
    version: '1.95.0',
    publisher: 'Microsoft',
    installLocation: 'C:\\Program Files\\VSCode',
    displayIcon: '',
    estimatedSizeBytes: 550 * 1024 * 1024,
    category: 'app',
    linkedAppIds: [],
  },
  {
    id: 'node_app',
    name: 'Node.js LTS',
    version: '22.11.0',
    publisher: 'OpenJS',
    installLocation: 'C:\\Program Files\\nodejs',
    displayIcon: '',
    estimatedSizeBytes: 120 * 1024 * 1024,
    category: 'app',
    linkedAppIds: [],
  },
];

const CATALOG_STACKS: DevStack[] = [
  {
    id: 'stack_flutter',
    recipeId: 'flutter',
    name: 'Flutter SDK',
    description: 'Cross-platform UI toolkit',
    detected: true,
    version: '3.27.0',
    rootPath: 'C:\\src\\flutter',
    heavyDirs: [
      {
        id: 'pub_cache',
        label: 'Pub Cache',
        path: 'C:\\Users\\Dev\\AppData\\Local\\Pub\\Cache',
        sizeBytes: 300 * 1024 * 1024,
        safety: 'relocatable_with_remap',
      },
    ],
    envVars: [],
    linkedStackIds: [],
    iconKey: 'flutter',
  },
];

const SYSTEM_DRIVES: DriveInfo[] = [
  {
    letter: 'C:\\',
    label: 'System',
    fileSystem: 'NTFS',
    totalBytes: 500 * 1024 * 1024 * 1024,
    freeBytes: 50 * 1024 * 1024 * 1024,
  },
  {
    letter: 'D:\\',
    label: 'TightDrive',
    fileSystem: 'NTFS',
    totalBytes: 100 * 1024 * 1024 * 1024,
    freeBytes: 10 * 1024 * 1024, // 10 MiB only -> insufficient!
  },
];

describe('Phase 5: Incremental Package Editor UI in Vault', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    useUIStore.setState({ language: 'en' });
    useJobStore.setState({ toasts: [] });

    const api = vi.mocked(cloneboxApi);
    api.listVaultPackages.mockResolvedValue(SAMPLE_PACKAGES);
    api.getAppSettings.mockResolvedValue(DEFAULT_SETTINGS);
    api.scanInstalledAppsWithOptions.mockResolvedValue({
      apps: CATALOG_APPS,
      meta: {
        scanTimestamp: '2026-12-18T00:00:00Z',
        lastScanMs: 12,
        fromCache: true,
        totalApps: CATALOG_APPS.length,
      },
    });
    api.scanDevStacks.mockResolvedValue(CATALOG_STACKS);
    api.getSystemDrives.mockResolvedValue(SYSTEM_DRIVES);
    api.onJobProgress.mockResolvedValue(() => {});
  });

  afterEach(() => {
    while (mountedRoots.length > 0) {
      mountedRoots.pop()?.unmount();
    }
  });

  it('renders Edit Package button on both .clonebox and standalone .exe SFX cards (EN & AR)', async () => {
    const { container } = mountEl(<VaultPage />);

    await waitForCondition(() => {
      expect(container.textContent).toContain('DevBundle');
      expect(container.textContent).toContain('HollowKnightSFX');
    });

    const editBtnsEn = findBtns(container, 'Edit Package');
    expect(editBtnsEn).toHaveLength(2);

    // Switch to Arabic and verify bilingual button text
    act(() => {
      useUIStore.setState({ language: 'ar' });
    });

    await waitForCondition(() => {
      const editBtnsAr = findBtns(container, 'تعديل الحزمة');
      expect(editBtnsAr).toHaveLength(2);
    });
  });

  it('prompts password for encrypted standalone .exe SFX and opens PackageEditorModal after unlock', async () => {
    const api = vi.mocked(cloneboxApi);
    api.inspectPackage
      .mockResolvedValueOnce({
        path: 'C:\\CloneBox Vault\\HollowKnight.exe',
        fileSizeBytes: 800 * 1024 * 1024,
        encrypted: true,
        requiresPassword: true,
        blocks: [],
      })
      .mockResolvedValueOnce({
        path: 'C:\\CloneBox Vault\\HollowKnight.exe',
        fileSizeBytes: 800 * 1024 * 1024,
        encrypted: true,
        requiresPassword: false,
        manifest: {
          formatVersion: 2,
          packageName: 'HollowKnightSFX',
          createdAt: '2026-12-18T01:00:00Z',
          machineName: 'GAMING-PC',
          osArch: 'x86_64',
          appIds: ['hollow_knight'],
          apps: [{ id: 'hollow_knight', name: 'Hollow Knight', linkedAppIds: [] }],
          heavyDirs: [],
          envVars: [],
          dependencyOrder: ['hollow_knight'],
        },
        blocks: [
          {
            key: 'hollow_knight/runtime',
            appId: 'hollow_knight',
            layer: 'runtime',
            offset: 1024,
            compressedSize: 700 * 1024 * 1024,
            uncompressedSize: 1200 * 1024 * 1024,
            blake3: 'hk111',
            encrypted: true,
          },
        ],
      });

    const { container } = mountEl(<VaultPage />);

    await waitForCondition(() => {
      expect(findBtns(container, 'Edit Package')).toHaveLength(2);
    });

    // Click Edit Package on the second card (HollowKnight.exe standalone SFX)
    clickEl(findBtns(container, 'Edit Package')[1]);

    await waitForCondition(() => {
      expect(container.textContent).toContain('Enter Package Password');
    });

    const pwInput = container.querySelector('input[type="password"]') as HTMLInputElement;
    setInputValue(pwInput, 'secret-hk');
    clickEl(findBtn(container, 'Continue'));

    await waitForCondition(() => {
      expect(container.textContent).toContain('Incremental Package Editor: HollowKnightSFX');
      expect(container.textContent).toContain('.exe SFX');
      expect(container.textContent).toContain('Copied raw — zero re-compression');
    });

    expect(api.inspectPackage).toHaveBeenLastCalledWith({
      path: 'C:\\CloneBox Vault\\HollowKnight.exe',
      password: 'secret-hk',
    });
  });

  it('supports incremental layer removal, adding missing Cache layer, adding Explorer catalog app/stack, Save As + free space guard, and live progress/result', async () => {
    const api = vi.mocked(cloneboxApi);
    api.inspectPackage.mockResolvedValue(SAMPLE_INSPECTION);
    vi.mocked(saveDialog).mockResolvedValue('D:\\Backups\\DevBundle-v2.exe');

    let progressCb: ((ev: JobProgressEvent) => void) | null = null;
    api.onJobProgress.mockImplementation(async (cb) => {
      progressCb = cb;
      return () => {};
    });

    const mockResult: EditPackageResult = {
      packagePath: 'D:\\Backups\\DevBundle-v2.exe',
      sfxPath: 'D:\\Backups\\DevBundle-v2.exe',
      blocksCopiedRaw: 2,
      blocksRecompressed: 0,
      blocksAdded: 3,
      blocksRemoved: 2,
      totalUncompressedBytes: 1000 * 1024 * 1024,
      totalCompressedBytes: 520 * 1024 * 1024,
      outputFileBytes: 527 * 1024 * 1024,
      durationMs: 1450,
      encrypted: false,
    };

    api.editPackageBundle.mockImplementation(async () => {
      progressCb?.({
        jobId: 'edit-1',
        jobType: 'edit',
        stage: 'copying_raw',
        currentBlock: 'vscode/runtime',
        percent: 55,
        processedBytes: 250_000_000,
        totalBytes: 500_000_000,
        speedMbps: 420,
        done: false,
        cancelled: false,
      });
      return mockResult;
    });

    const qc = new QueryClient({
      defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
    });
    const invalidateSpy = vi.spyOn(qc, 'invalidateQueries');

    const { container } = mountEl(<VaultPage />, qc);

    await waitForCondition(() => {
      expect(findBtns(container, 'Edit Package')).toHaveLength(2);
    });

    clickEl(findBtns(container, 'Edit Package')[0]);

    await waitForCondition(() => {
      expect(container.textContent).toContain('Incremental Package Editor: DevBundle');
      expect(container.textContent).toContain('VS Code');
      expect(container.textContent).toContain('Git');
    });

    // 1. Remove Registry layer from VS Code (leaves Runtime untouched!)
    const registryRemoveBtn = findBtn(container, 'Registry');
    clickEl(registryRemoveBtn);

    // 2. Remove Git app entirely
    const removeAppBtns = findBtns(container, 'Remove App');
    expect(removeAppBtns).toHaveLength(2);
    clickEl(removeAppBtns[1]); // Git

    // 3. Check "+ Add Cache" on VS Code (without touching Runtime!)
    const addCacheLabels = Array.from(container.querySelectorAll('label')).filter((l) =>
      (l.textContent || '').includes('+ Add Cache')
    );
    expect(addCacheLabels.length).toBeGreaterThanOrEqual(1);
    const cacheCheckbox = addCacheLabels[0].querySelector('input[type="checkbox"]') as HTMLInputElement;
    act(() => {
      cacheCheckbox.click();
    });

    // 4. Add Node.js LTS from Explorer catalog & Flutter SDK from Dev Stacks
    await waitForCondition(() => {
      expect(container.textContent).toContain('Node.js LTS');
    });
    const addNodeBtn = findBtn(container, 'Add to Package');
    clickEl(addNodeBtn);

    clickEl(findBtn(container, 'Dev Stacks'));
    await waitForCondition(() => {
      expect(container.textContent).toContain('Flutter SDK');
    });
    clickEl(findBtn(container, 'Add to Package'));

    // 5. Switch to Save As + Standalone .exe SFX + Browse to D: (triggers insufficient space warning!)
    clickEl(findBtn(container, 'Save As new file'));
    clickEl(findBtn(container, 'Standalone .exe SFX'));
    clickEl(findBtn(container, 'Browse'));

    await waitForCondition(() => {
      expect(container.textContent).toContain('Target drive free space may be insufficient');
    });

    // Select Ultra compression preset (17)
    clickEl(findBtn(container, 'Ultra (17)'));

    // 6. Execute editPackageBundle
    clickEl(findBtn(container, 'Apply Edits & Save Package'));

    await waitForCondition(() => {
      expect(container.textContent).toContain('Package Updated Successfully');
      expect(container.textContent).toContain('Copied Raw');
    });

    expect(api.editPackageBundle).toHaveBeenCalledTimes(1);
    const passedConfig = api.editPackageBundle.mock.calls[0][0].config;

    expect(passedConfig.packagePath).toBe('C:\\CloneBox Vault\\DevBundle.clonebox');
    expect(passedConfig.outputPath).toBe('D:\\Backups\\DevBundle-v2.exe');
    expect(passedConfig.outputMode).toBe('exe_only');
    expect(passedConfig.compressionLevel).toBe(17);
    expect(passedConfig.removeAppIds).toEqual(['git']);
    // Git's blocks are excluded from removeBlockKeys because git is in removeAppIds, only vscode/registry remains
    expect(passedConfig.removeBlockKeys).toEqual(['vscode/registry']);
    expect(passedConfig.addAppIds).toEqual(
      expect.arrayContaining(['node_app', 'stack_flutter', 'vscode'])
    );
    // Crucial check: VS Code adding Cache MUST keep includeRuntime: false and selectedMemorySubkeys: []
    expect(passedConfig.appLayerSelections?.vscode).toEqual({
      includeRuntime: false,
      includeCache: true,
      includeRegistry: false,
      includeShortcuts: false,
      selectedMemorySubkeys: [],
    });
    expect(passedConfig.appLayerSelections?.node_app?.includeRuntime).toBe(true);

    // Check query invalidation & success toast
    expect(invalidateSpy).toHaveBeenCalledWith({
      queryKey: ['clonebox-vault-packages'],
    });
    const toasts = useJobStore.getState().toasts;
    expect(toasts.some((t) => t.variant === 'success')).toBe(true);
  });

  it('shows inline error and danger toast when editPackageBundle fails', async () => {
    const api = vi.mocked(cloneboxApi);
    api.inspectPackage.mockResolvedValue(SAMPLE_INSPECTION);
    api.editPackageBundle.mockRejectedValue(new Error('[INSUFFICIENT_DISK_SPACE] Drive C: full'));

    const { container } = mountEl(<VaultPage />);

    await waitForCondition(() => {
      expect(findBtns(container, 'Edit Package')).toHaveLength(2);
    });

    clickEl(findBtns(container, 'Edit Package')[0]);

    await waitForCondition(() => {
      expect(container.textContent).toContain('Incremental Package Editor: DevBundle');
    });

    clickEl(findBtn(container, 'Remove App'));
    clickEl(findBtn(container, 'Apply Edits & Save Package'));

    await waitForCondition(() => {
      expect(container.textContent).toContain('[INSUFFICIENT_DISK_SPACE] Drive C: full');
    });

    const toasts = useJobStore.getState().toasts;
    expect(toasts.some((t) => t.variant === 'danger')).toBe(true);
  });

  it('groups repeated multipart block chips in PackageEditorModal and renders real app icons in editor & Pack picker', async () => {
    const api = vi.mocked(cloneboxApi);
    const samplePngBase64 =
      'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==';

    api.inspectPackage.mockResolvedValue({
      ...SAMPLE_INSPECTION,
      manifest: {
        ...SAMPLE_INSPECTION.manifest!,
        apps: [
          {
            id: 'vscode',
            name: 'VS Code',
            version: '1.95.0',
            iconBase64: samplePngBase64,
            linkedAppIds: [],
          },
        ],
      },
      blocks: [
        {
          key: 'vscode/runtime#part0',
          appId: 'vscode',
          layer: 'runtime',
          offset: 1024,
          compressedSize: 100 * 1024 * 1024,
          uncompressedSize: 200 * 1024 * 1024,
          blake3: 'p0',
          encrypted: false,
        },
        {
          key: 'vscode/runtime#part1',
          appId: 'vscode',
          layer: 'runtime',
          offset: 100_001_024,
          compressedSize: 100 * 1024 * 1024,
          uncompressedSize: 200 * 1024 * 1024,
          blake3: 'p1',
          encrypted: false,
        },
        {
          key: 'vscode/runtime#part2',
          appId: 'vscode',
          layer: 'runtime',
          offset: 200_001_024,
          compressedSize: 50 * 1024 * 1024,
          uncompressedSize: 100 * 1024 * 1024,
          blake3: 'p2',
          encrypted: false,
        },
        {
          key: 'vscode/registry',
          appId: 'vscode',
          layer: 'registry',
          offset: 250_001_024,
          compressedSize: 1024,
          uncompressedSize: 4096,
          blake3: 'reg1',
          encrypted: false,
        },
      ],
    });

    api.scanInstalledAppsWithOptions.mockResolvedValue({
      apps: [
        {
          ...CATALOG_APPS[1],
          iconBase64: samplePngBase64,
        },
      ],
      meta: {
        scanTimestamp: '2026-12-18T00:00:00Z',
        lastScanMs: 8,
        fromCache: true,
        totalApps: 1,
      },
    });

    api.editPackageBundle.mockResolvedValue({
      packagePath: 'C:\\CloneBox Vault\\DevBundle.clonebox',
      blocksCopiedRaw: 1,
      blocksRecompressed: 0,
      blocksAdded: 0,
      blocksRemoved: 3,
      totalUncompressedBytes: 4096,
      totalCompressedBytes: 1024,
      outputFileBytes: 4096,
      durationMs: 120,
      encrypted: false,
    });

    const { container } = mountEl(<VaultPage />);

    await waitForCondition(() => {
      expect(findBtns(container, 'Edit Package')).toHaveLength(2);
    });

    clickEl(findBtns(container, 'Edit Package')[0]);

    await waitForCondition(() => {
      expect(container.textContent).toContain('runtime ×3');
      expect(container.textContent).toContain('Node.js LTS');
    });

    // Both manifest app (VS Code) and catalog app (Node.js LTS) render <img> icons
    const editorImgs = Array.from(container.querySelectorAll('img'));
    expect(editorImgs.some((img) => img.getAttribute('alt') === 'VS Code')).toBe(true);
    expect(editorImgs.some((img) => img.getAttribute('alt') === 'Node.js LTS')).toBe(true);

    // Clicking the grouped runtime ×3 chip toggles all 3 part block keys at once
    const groupedChipBtn = findBtn(container, 'runtime ×3');
    expect(groupedChipBtn?.textContent).toContain('(✓)');
    clickEl(groupedChipBtn);
    expect(groupedChipBtn?.textContent).toContain('(×)');

    clickEl(findBtn(container, 'Apply Edits & Save Package'));

    await waitForCondition(() => {
      expect(api.editPackageBundle).toHaveBeenCalledTimes(1);
    });

    const passedConfig = api.editPackageBundle.mock.calls[0][0].config;
    expect(passedConfig.removeBlockKeys).toEqual([
      'vscode/runtime#part0',
      'vscode/runtime#part1',
      'vscode/runtime#part2',
    ]);

    // Also verify StepComponents renders real app icons in suggested dependencies & picker modal
    const { container: packContainer } = mountEl(
      <StepComponents
        selectedAppIds={[]}
        onChangeSelectedAppIds={vi.fn()}
        includeLinkedComponents={false}
        onToggleIncludeLinked={vi.fn()}
        suggestedLinkedIds={['node_app']}
        extraPaths={[]}
        onChangeExtraPaths={vi.fn()}
        extraRegistryKeys={[]}
        onChangeExtraRegistryKeys={vi.fn()}
        extraEnvVars={[]}
        onChangeExtraEnvVars={vi.fn()}
        installedApps={[{ ...CATALOG_APPS[1], iconBase64: samplePngBase64 }]}
        devStacks={CATALOG_STACKS}
        isLoadingCatalog={false}
      />
    );

    const suggestedImgs = Array.from(packContainer.querySelectorAll('img'));
    expect(suggestedImgs.some((img) => img.getAttribute('alt') === 'Node.js LTS')).toBe(true);

    clickEl(findBtn(packContainer, 'Add Apps / Stacks'));
    await waitForCondition(() => {
      expect(packContainer.textContent).toContain('Node.js LTS');
      const pickerImgs = Array.from(packContainer.querySelectorAll('img'));
      expect(pickerImgs.length).toBeGreaterThanOrEqual(2);
    });
  });

  it('renders embedded package and app chip icons directly on Vault cards', async () => {
    const samplePng = 'data:image/png;base64,iVBORw0KGgo=';
    const api = vi.mocked(cloneboxApi);
    api.listVaultPackages.mockResolvedValue([
      {
        ...SAMPLE_PACKAGES[0],
        iconBase64: samplePng,
        appIcons: [samplePng, null],
      },
    ]);
    const qc = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    });
    const { container } = mountEl(<VaultPage />, qc);
    await waitForCondition(() => {
      const imgs = Array.from(container.querySelectorAll('img'));
      expect(imgs.some((img) => img.getAttribute('alt') === 'DevBundle')).toBe(true);
      expect(imgs.filter((img) => img.getAttribute('src') === samplePng).length).toBeGreaterThanOrEqual(2);
    });
  });
});
