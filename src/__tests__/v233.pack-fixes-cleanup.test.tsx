import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { useJobStore } from '@/core/store/useJobStore';
import { useUIStore } from '@/core/store/useUIStore';
import { computePackRequiredOutputBytes } from '@/features/pack/utils';
import { StepProgress } from '@/features/pack/StepProgress';
import { StepSecurity } from '@/features/pack/StepSecurity';

const mockNavigate = vi.fn();
vi.mock('@tanstack/react-router', () => ({
  useNavigate: () => mockNavigate,
}));

vi.mock('@/core/ipc/cloneboxApi', () => ({
  isTauriRuntime: () => false,
  cloneboxApi: {
    getSystemDrives: vi.fn(async () => [
      { letter: 'D:\\', label: 'Data', fileSystem: 'NTFS', totalBytes: 500e9, freeBytes: 50e9 },
    ]),
    estimateCompressionProfile: vi.fn(),
    detectComputeBackends: vi.fn(async () => ({
      gpuAvailable: false,
      adapterName: null,
      backendName: 'CPU',
      vramMb: 0,
      logicalCores: 8,
      supportedBackends: ['cpu'],
    })),
    pauseJob: vi.fn(async () => true),
    resumeJob: vi.fn(async () => true),
    setJobPriority: vi.fn(async () => true),
    setJobCompression: vi.fn(async () => true),
    cancelJob: vi.fn(async () => true),
    openInExplorer: vi.fn(async () => {}),
    checkLockingProcesses: vi.fn(async () => []),
    terminateProcesses: vi.fn(async () => []),
  },
}));

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

describe('v2.3.3 pack fixes & verified post-pack source cleanup', () => {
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
      toasts: [],
      packSession: null,
      packSessions: {},
      restoreSession: null,
      cancellingJobId: null,
    });
  });

  afterEach(() => {
    vi.useRealTimers();
    act(() => {
      root.unmount();
    });
    container.remove();
    queryClient.clear();
  });

  it('caps clonebox_only required bytes at uncompressedTotalBytes and avoids doubling stub in both mode', () => {
    const raw = 100 * 1024 * 1024;
    const reqCbx = computePackRequiredOutputBytes({
      estimatedArchiveBytes: raw,
      outputMode: 'clonebox_only',
      uncompressedTotalBytes: raw,
    });
    expect(reqCbx).toBeLessThanOrEqual(raw);

    const reqBoth = computePackRequiredOutputBytes({
      estimatedArchiveBytes: raw,
      outputMode: 'both',
      uncompressedTotalBytes: raw,
    });
    const expectedStub = 7 * 1024 * 1024;
    const expectedMargin = Math.round(raw * 0.005);
    expect(reqBoth).toBe(raw * 2 + expectedStub + expectedMargin);
  });

  it('freezes elapsed timer while paused and resumes without jumping over paused time', async () => {
    vi.useFakeTimers();
    const t0 = new Date('2027-01-01T12:00:00Z').getTime();
    vi.setSystemTime(t0);

    const jobId = 'pack-timer-1';
    useJobStore.getState().upsertPackSession(jobId, {
      jobId,
      inProgress: true,
      paused: false,
      startedAtMs: t0 - 10_000,
      packageName: 'TimerApp',
      outputPath: 'D:\\Vault\\TimerApp.clonebox',
      result: null,
      error: null,
    });

    const renderSession = async () => {
      const sess = useJobStore.getState().packSessions[jobId]!;
      await act(async () => {
        root.render(
          <StepProgress
            isPacking
            liveProgress={null}
            packResult={null}
            packError={null}
            sessions={[sess]}
            onRetry={vi.fn()}
            onBackToSettings={vi.fn()}
            onResetWizard={vi.fn()}
          />
        );
      });
    };

    await renderSession();
    expect(container.textContent).toContain('00:10');

    // Pause the session at t0
    act(() => {
      useJobStore.getState().patchPackSession(jobId, { paused: true });
    });
    await renderSession();

    // Advance 30 seconds while paused -> timer MUST remain frozen at 00:10
    await act(async () => {
      vi.advanceTimersByTime(30_000);
    });
    expect(container.textContent).toContain('00:10');

    // Resume at t0 + 30s and advance 5s -> timer MUST show 00:15 (not 00:45)
    act(() => {
      useJobStore.getState().patchPackSession(jobId, { paused: false });
    });
    await renderSession();
    await act(async () => {
      vi.advanceTimersByTime(5_000);
    });
    expect(container.textContent).toContain('00:15');
  });

  it('shows empty state instead of ghost spinner card when sessions array is empty', async () => {
    const onResetWizard = vi.fn();
    await act(async () => {
      root.render(
        <StepProgress
          isPacking={false}
          liveProgress={{
            jobId: 'stale-job',
            jobType: 'pack',
            stage: 'Stale',
            percent: 100,
            processedBytes: 100,
            totalBytes: 100,
            speedMbps: 10,
            done: false,
            cancelled: false,
          }}
          packResult={null}
          packError={null}
          sessions={[]}
          onRetry={vi.fn()}
          onBackToSettings={vi.fn()}
          onResetWizard={onResetWizard}
        />
      );
    });

    expect(container.querySelector('[data-testid="pack-queue-empty"]')).not.toBeNull();
    expect(container.querySelector('[data-testid="pack-job-card-stale-job"]')).toBeNull();
  });

  it('renders post-pack cleanup selector with Not Recommended warning and updates mode', async () => {
    const onChangeCleanup = vi.fn();
    await act(async () => {
      root.render(
        <QueryClientProvider client={queryClient}>
          <StepSecurity
            packageName="Demo"
            onChangePackageName={vi.fn()}
            outputPath="D:\\Vault\\Demo.clonebox"
            onChangeOutputPath={vi.fn()}
            compressionLevel={9}
            onChangeCompressionLevel={vi.fn()}
            encryptWithPassword={false}
            onToggleEncryption={vi.fn()}
            password=""
            onChangePassword={vi.fn()}
            confirmPassword=""
            onChangeConfirmPassword={vi.fn()}
            outputMode="clonebox_only"
            onChangeOutputMode={vi.fn()}
            targetPathsForGuard={[]}
            uncompressedBreakdown={{
              totalBytes: 100_000_000,
              runtimeBytes: 80_000_000,
              memoryBytes: 20_000_000,
              cacheBytes: 0,
            }}
            postPackCleanupMode="packed_only"
            onChangePostPackCleanupMode={onChangeCleanup}
          />
        </QueryClientProvider>
      );
    });

    const card = container.querySelector('[data-testid="post-pack-cleanup-card"]');
    expect(card).not.toBeNull();
    expect(card!.textContent).toContain('غير منصوح به');
    expect(container.querySelector('[data-testid="post-pack-cleanup-warning"]')).not.toBeNull();

    const rtBtn = Array.from(card!.querySelectorAll('button')).find((b) =>
      b.textContent?.includes('حذف ملفات البرنامج فقط')
    );
    expect(rtBtn).toBeDefined();
    await act(async () => {
      rtBtn!.click();
    });
    expect(onChangeCleanup).toHaveBeenCalledWith('runtime_only');
  });
});
