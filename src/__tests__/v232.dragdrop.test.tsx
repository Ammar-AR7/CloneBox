import { QueryClient } from '@tanstack/react-query';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { handleDroppedPaths } from '@/components/layout/GlobalDropController';
import { useJobStore } from '@/core/store/useJobStore';
import { useUIStore } from '@/core/store/useUIStore';
import type { CustomAppEntry, DroppedPathClassification, InstalledApp } from '@/types/clonebox';

const mockClassifyDroppedPaths = vi.fn();
const mockRegisterVaultDir = vi.fn();
const mockAddCustomApp = vi.fn();

vi.mock('@/core/ipc/cloneboxApi', () => ({
  isTauriRuntime: () => false,
  cloneboxApi: {
    classifyDroppedPaths: (args: unknown) => mockClassifyDroppedPaths(args),
    registerVaultDir: (args: unknown) => mockRegisterVaultDir(args),
    addCustomApp: (args: unknown) => mockAddCustomApp(args),
  },
}));

const SAMPLE_CUSTOM_APP: CustomAppEntry = {
  id: 'custom_my_game',
  name: 'My Game',
  executablePath: 'D:\\Games\\MyGame\\MyGame.exe',
  installLocation: 'D:\\Games\\MyGame',
  publisher: 'Studio',
  version: '1.2.3',
  appGroup: 'games',
  customMemoryPaths: [],
  excludedAutoPaths: [],
  extraRegistryKeys: [],
  extraEnvVars: [],
};

const SAMPLE_INSTALLED_APP: InstalledApp = {
  id: 'custom_my_game',
  name: 'My Game',
  version: '1.2.3',
  publisher: 'Studio',
  installLocation: 'D:\\Games\\MyGame',
  displayIcon: 'D:\\Games\\MyGame\\MyGame.exe',
  estimatedSizeBytes: 1024,
  category: 'portable',
  linkedAppIds: [],
  appGroup: 'games',
  isCustom: true,
  executablePath: 'D:\\Games\\MyGame\\MyGame.exe',
};

describe('v2.3.2 global smart drag-and-drop', () => {
  let queryClient: QueryClient;
  let navigate: ReturnType<typeof vi.fn>;

  beforeEach(() => {
    queryClient = new QueryClient({ defaultOptions: { queries: { retry: false } } });
    navigate = vi.fn();
    useUIStore.setState({ language: 'ar' });
    useJobStore.setState({
      activeJob: null,
      activeJobs: {},
      recentJobs: [],
      jobStartedAtMs: {},
      toasts: [],
      pendingPackagePath: null,
      pendingPackDrop: null,
      pendingExplorerHighlightId: null,
      packSession: null,
      packSessions: {},
      restoreSession: null,
    });
    mockClassifyDroppedPaths.mockReset();
    mockRegisterVaultDir.mockReset();
    mockAddCustomApp.mockReset();
  });

  it('registers Vault directory by reference without copying when dropping a package on /vault', async () => {
    const classified: DroppedPathClassification[] = [
      {
        originalPath: 'E:\\Drops\\Bundle.clonebox',
        kind: 'clonebox_package',
        resolvedPath: 'E:\\Drops\\Bundle.clonebox',
        vaultDirToRegister: 'E:\\Drops',
      },
    ];
    mockClassifyDroppedPaths.mockResolvedValue(classified);
    mockRegisterVaultDir.mockResolvedValue({
      vaultDir: 'D:\\CloneBox',
      extraVaultDirs: ['E:\\Drops'],
      defaultCompressionLevel: 6,
      closeToTray: false,
      enableNotifications: true,
      customExclusionGlobs: [],
    });
    const invalidateSpy = vi.spyOn(queryClient, 'invalidateQueries');

    const res = await handleDroppedPaths({
      paths: ['E:\\Drops\\Bundle.clonebox'],
      pathname: '/vault',
      queryClient,
      navigate,
    });

    expect(res.handled).toBe(true);
    expect(mockRegisterVaultDir).toHaveBeenCalledWith({ dirPath: 'E:\\Drops' });
    expect(res.registeredVaultDirs).toEqual(['E:\\Drops']);
    expect(invalidateSpy).toHaveBeenCalledWith({ queryKey: ['clonebox-vault-packages'] });
    expect(navigate).not.toHaveBeenCalled();
  });

  it('opens an installer folder directly in Restore on /restore', async () => {
    mockClassifyDroppedPaths.mockResolvedValue([
      {
        originalPath: 'F:\\Portables\\MyBundle',
        kind: 'clonebox_installer_folder',
        resolvedPath: 'F:\\Portables\\MyBundle\\MyBundle.clonebox',
        vaultDirToRegister: 'F:\\Portables\\MyBundle',
      },
    ]);

    const res = await handleDroppedPaths({
      paths: ['F:\\Portables\\MyBundle'],
      pathname: '/restore',
      queryClient,
      navigate,
    });

    expect(res.handled).toBe(true);
    expect(res.openedPackagePath).toBe('F:\\Portables\\MyBundle\\MyBundle.clonebox');
    expect(useJobStore.getState().pendingPackagePath).toBe(
      'F:\\Portables\\MyBundle\\MyBundle.clonebox'
    );
  });

  it('persists dropped app_source to Explorer and routes to Pack Wizard from non-Explorer screens', async () => {
    mockClassifyDroppedPaths.mockResolvedValue([
      {
        originalPath: 'D:\\Games\\MyGame\\MyGame.exe',
        kind: 'app_source',
        resolvedPath: 'D:\\Games\\MyGame',
        probeResult: {
          suggestedApp: SAMPLE_CUSTOM_APP,
          detectedExes: ['D:\\Games\\MyGame\\MyGame.exe'],
          previewFootprint: {
            appId: 'custom_my_game',
            appName: 'My Game',
            runtimeSizeBytes: 1024,
            memoryItems: [],
            cachePaths: [],
            registryKeys: [],
            shortcuts: [],
            envVars: [],
            linkedAppIds: [],
            totalSizeBytes: 1024,
            relocationItems: [],
          },
        },
      },
    ]);
    mockAddCustomApp.mockResolvedValue([SAMPLE_INSTALLED_APP]);

    const res = await handleDroppedPaths({
      paths: ['D:\\Games\\MyGame\\MyGame.exe'],
      pathname: '/vault',
      queryClient,
      navigate,
    });

    expect(res.handled).toBe(true);
    expect(mockAddCustomApp).toHaveBeenCalledWith({ app: SAMPLE_CUSTOM_APP });
    expect(useJobStore.getState().pendingPackDrop?.appIds).toEqual(['custom_my_game']);
    expect(navigate).toHaveBeenCalledWith({ to: '/pack' });
  });

  it('saves and highlights dropped app on Explorer without navigating away', async () => {
    mockClassifyDroppedPaths.mockResolvedValue([
      {
        originalPath: 'D:\\Games\\MyGame',
        kind: 'app_source',
        resolvedPath: 'D:\\Games\\MyGame',
        existingAppId: 'custom_my_game',
        existingAppName: 'My Game',
      },
    ]);

    const res = await handleDroppedPaths({
      paths: ['D:\\Games\\MyGame'],
      pathname: '/',
      queryClient,
      navigate,
    });

    expect(res.handled).toBe(true);
    expect(mockAddCustomApp).not.toHaveBeenCalled();
    expect(useJobStore.getState().pendingExplorerHighlightId).toBe('custom_my_game');
    expect(navigate).not.toHaveBeenCalled();
  });

  it('keeps active packSessions alive when dropping an app on /pack', async () => {
    useJobStore.getState().upsertPackSession('pack-running-1', {
      jobId: 'pack-running-1',
      inProgress: true,
      packageName: 'RunningGame',
      outputPath: 'D:\\Vault\\RunningGame.clonebox',
      result: null,
      error: null,
    });
    mockClassifyDroppedPaths.mockResolvedValue([
      {
        originalPath: 'D:\\Games\\MyGame\\MyGame.exe',
        kind: 'app_source',
        resolvedPath: 'D:\\Games\\MyGame',
        existingAppId: 'custom_my_game',
        existingAppName: 'My Game',
      },
    ]);

    await handleDroppedPaths({
      paths: ['D:\\Games\\MyGame\\MyGame.exe'],
      pathname: '/pack',
      queryClient,
      navigate,
    });

    expect(useJobStore.getState().pendingPackDrop?.appIds).toEqual(['custom_my_game']);
    expect(useJobStore.getState().packSessions['pack-running-1']?.inProgress).toBe(true);
    expect(navigate).not.toHaveBeenCalled();
  });
});
