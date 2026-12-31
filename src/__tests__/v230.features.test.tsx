import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { useJobStore } from '@/core/store/useJobStore';
import { useUIStore } from '@/core/store/useUIStore';
import { buildFallbackCompressionEstimate } from '@/features/pack/utils';
import { StepSecurity } from '@/features/pack/StepSecurity';
import { StepProgress } from '@/features/pack/StepProgress';

const mockNavigate = vi.fn();
vi.mock('@tanstack/react-router', () => ({
  useNavigate: () => mockNavigate,
}));

const mockPauseJob = vi.fn(async (_args: unknown) => true);
const mockResumeJob = vi.fn(async (_args: unknown) => true);
const mockSetJobPriority = vi.fn(async (_args: unknown) => true);
const mockCancelJob = vi.fn(async (_args: unknown) => true);

vi.mock('@/core/ipc/cloneboxApi', () => ({
  isTauriRuntime: () => false,
  cloneboxApi: {
    getSystemDrives: vi.fn(async () => [
      { letter: 'D:\\', label: 'Data', fileSystem: 'NTFS', totalBytes: 500e9, freeBytes: 50e9 },
    ]),
    estimateCompressionProfile: vi.fn(),
    detectComputeBackends: vi.fn(async () => ({
      gpuAvailable: true,
      adapterName: 'RTX Mock',
      backendName: 'Direct3D 11 Compute',
      vramMb: 8192,
      logicalCores: 16,
      supportedBackends: ['cpu', 'gpu', 'hybrid'],
    })),
    pauseJob: (args: unknown) => mockPauseJob(args),
    resumeJob: (args: unknown) => mockResumeJob(args),
    setJobPriority: (args: unknown) => mockSetJobPriority(args),
    cancelJob: (args: unknown) => mockCancelJob(args),
    openInExplorer: vi.fn(async () => {}),
    checkLockingProcesses: vi.fn(async () => []),
    terminateProcesses: vi.fn(async () => []),
  },
}));

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

describe('v2.3.0 compression policy, estimator, and multi-pack queue', () => {
  let container: HTMLDivElement;
  let root: Root;
  let queryClient: QueryClient;

  beforeEach(() => {
    container = document.createElement('div');
    document.body.appendChild(container);
    root = createRoot(container);
    queryClient = new QueryClient({ defaultOptions: { queries: { retry: false } } });
    useUIStore.setState({ language: 'ar' });
    useJobStore.setState({
      activeJob: null,
      activeJobs: {},
      recentJobs: [],
      jobStartedAtMs: {},
      packSession: null,
      packSessions: {},
      restoreSession: null,
      cancellingJobId: null,
    });
    mockPauseJob.mockClear();
    mockResumeJob.mockClear();
    mockSetJobPriority.mockClear();
    mockCancelJob.mockClear();
  });

  afterEach(() => {
    act(() => {
      root.unmount();
    });
    container.remove();
    queryClient.clear();
  });

  it('produces policy-aware fallback estimates with min/max bounds and honest codec labels', () => {
    const fast = buildFallbackCompressionEstimate({
      totalBytes: 1_000_000_000,
      runtimeBytes: 800_000_000,
      memoryBytes: 100_000_000,
      cacheBytes: 100_000_000,
      level: 6,
      encrypted: false,
      compressionPolicy: 'fast_skip',
    });
    const force = buildFallbackCompressionEstimate({
      totalBytes: 1_000_000_000,
      runtimeBytes: 800_000_000,
      memoryBytes: 100_000_000,
      cacheBytes: 100_000_000,
      level: 6,
      encrypted: false,
      compressionPolicy: 'force_compress_all',
    });

    expect(fast.selected.codecLabel).toBe('Deflate');
    expect(force.selected.estimatedOutputBytes).toBeLessThan(fast.selected.estimatedOutputBytes);
    expect(force.selected.estimatedMinBytes).toBeLessThanOrEqual(force.selected.estimatedOutputBytes);
    expect(force.selected.estimatedMaxBytes).toBeGreaterThanOrEqual(force.selected.estimatedOutputBytes);
    expect(force.basis).toBe('heuristic');
  });

  it('tracks concurrent pack sessions independently in useJobStore', () => {
    const store = useJobStore.getState();
    store.upsertPackSession('pack-1', {
      jobId: 'pack-1',
      inProgress: true,
      packageName: 'GameA',
      outputPath: 'D:\\Vault\\GameA.clonebox',
      priority: 'high',
      result: null,
      error: null,
    });
    store.upsertPackSession('pack-2', {
      jobId: 'pack-2',
      inProgress: true,
      packageName: 'IDE-B',
      outputPath: 'E:\\Vault\\IDE-B.clonebox',
      priority: 'low',
      result: null,
      error: null,
    });

    store.updateJobProgress({
      jobId: 'pack-1',
      jobType: 'pack',
      stage: 'Compressing',
      percent: 42,
      processedBytes: 420,
      totalBytes: 1000,
      speedMbps: 120,
      done: false,
      cancelled: false,
      allocatedWorkers: 8,
    });
    store.updateJobProgress({
      jobId: 'pack-2',
      jobType: 'pack',
      stage: 'Paused',
      percent: 15,
      processedBytes: 150,
      totalBytes: 1000,
      speedMbps: 0,
      done: false,
      cancelled: false,
      paused: true,
      allocatedWorkers: 0,
    });

    const next = useJobStore.getState();
    expect(Object.keys(next.packSessions)).toHaveLength(2);
    expect(next.packSessions['pack-1']?.progress?.percent).toBe(42);
    expect(next.packSessions['pack-1']?.allocatedWorkers).toBe(8);
    expect(next.packSessions['pack-2']?.paused).toBe(true);

    next.removePackSession('pack-2');
    expect(Object.keys(useJobStore.getState().packSessions)).toEqual(['pack-1']);
  });

  it('renders StepSecurity force-compress-all checkbox, compute backend selector, and drive contention warning', () => {
    const onPolicy = vi.fn();
    const onBackend = vi.fn();
    const onPriority = vi.fn();

    act(() => {
      root.render(
        <QueryClientProvider client={queryClient}>
          <StepSecurity
            packageName="MyGame"
            onChangePackageName={() => {}}
            outputPath="D:\\Vault\\MyGame.clonebox"
            onChangeOutputPath={() => {}}
            compressionLevel={9}
            onChangeCompressionLevel={() => {}}
            encryptWithPassword={false}
            onToggleEncryption={() => {}}
            password=""
            onChangePassword={() => {}}
            confirmPassword=""
            onChangeConfirmPassword={() => {}}
            outputMode="clonebox_only"
            onChangeOutputMode={() => {}}
            targetPathsForGuard={[]}
            uncompressedBreakdown={{
              totalBytes: 10_000_000_000,
              runtimeBytes: 10_000_000_000,
              memoryBytes: 0,
              cacheBytes: 0,
            }}
            compressionPolicy="smart_probe_all"
            onChangeCompressionPolicy={onPolicy}
            computeBackend="hybrid"
            onChangeComputeBackend={onBackend}
            jobPriority="normal"
            onChangeJobPriority={onPriority}
            reservedBytesOnDrive={2_000_000_000}
            activeJobsOnSameDrive={1}
          />
        </QueryClientProvider>
      );
    });

    const cb = container.querySelector('[data-testid="force-compress-all-checkbox"]') as HTMLInputElement;
    expect(cb).not.toBeNull();
    act(() => {
      cb.click();
    });
    expect(onPolicy).toHaveBeenCalledWith('force_compress_all');
    expect(container.textContent).toContain('Deflate');
    expect(container.textContent).toContain('D:');
  });

  it('renders multiple concurrent pack cards with Pause/Resume, Priority switcher, and + new pack button', async () => {
    const onNewPack = vi.fn();
    const sessions = [
      {
        jobId: 'pack-a',
        inProgress: true,
        paused: false,
        priority: 'high' as const,
        allocatedWorkers: 6,
        packageName: 'BundleA',
        outputPath: 'D:\\Vault\\BundleA.clonebox',
        result: null,
        error: null,
        progress: {
          jobId: 'pack-a',
          jobType: 'pack',
          stage: 'Compressing',
          percent: 55,
          processedBytes: 550,
          totalBytes: 1000,
          speedMbps: 95,
          done: false,
          cancelled: false,
        },
      },
      {
        jobId: 'pack-b',
        inProgress: true,
        paused: true,
        priority: 'low' as const,
        allocatedWorkers: 0,
        packageName: 'BundleB',
        outputPath: 'E:\\Vault\\BundleB.clonebox',
        result: null,
        error: null,
        progress: {
          jobId: 'pack-b',
          jobType: 'pack',
          stage: 'Paused',
          percent: 20,
          processedBytes: 200,
          totalBytes: 1000,
          speedMbps: 0,
          done: false,
          cancelled: false,
          paused: true,
        },
      },
    ];

    act(() => {
      root.render(
        <QueryClientProvider client={queryClient}>
          <StepProgress
            isPacking
            liveProgress={sessions[0].progress}
            packResult={null}
            packError={null}
            sessions={sessions}
            onRetry={() => {}}
            onBackToSettings={() => {}}
            onResetWizard={() => {}}
            onStartNewParallelPack={onNewPack}
          />
        </QueryClientProvider>
      );
    });

    expect(container.querySelector('[data-testid="pack-job-card-pack-a"]')).not.toBeNull();
    expect(container.querySelector('[data-testid="pack-job-card-pack-b"]')).not.toBeNull();

    const newBtn = container.querySelector('[data-testid="start-new-parallel-pack-btn"]') as HTMLButtonElement;
    act(() => {
      newBtn.click();
    });
    expect(onNewPack).toHaveBeenCalledTimes(1);

    const cardA = container.querySelector('[data-testid="pack-job-card-pack-a"]')!;
    const pauseBtnA = Array.from(cardA.querySelectorAll('button')).find((b) =>
      b.textContent?.includes('إيقاف مؤقت')
    )!;
    await act(async () => {
      pauseBtnA.click();
    });
    expect(mockPauseJob).toHaveBeenCalledWith({ jobId: 'pack-a' });

    const cardB = container.querySelector('[data-testid="pack-job-card-pack-b"]')!;
    const resumeBtnB = Array.from(cardB.querySelectorAll('button')).find((b) =>
      b.textContent?.includes('استئناف')
    )!;
    await act(async () => {
      resumeBtnB.click();
    });
    expect(mockResumeJob).toHaveBeenCalledWith({ jobId: 'pack-b' });
  });
});
