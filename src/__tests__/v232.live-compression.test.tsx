import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { useJobStore } from '@/core/store/useJobStore';
import { useUIStore } from '@/core/store/useUIStore';
import { StepProgress } from '@/features/pack/StepProgress';

const mockNavigate = vi.fn();
vi.mock('@tanstack/react-router', () => ({
  useNavigate: () => mockNavigate,
}));

const mockSetJobCompression = vi.fn(async (_args: unknown) => true);

vi.mock('@/core/ipc/cloneboxApi', () => ({
  isTauriRuntime: () => false,
  cloneboxApi: {
    pauseJob: vi.fn(async () => true),
    resumeJob: vi.fn(async () => true),
    setJobPriority: vi.fn(async () => true),
    setJobCompression: (args: unknown) => mockSetJobCompression(args),
    cancelJob: vi.fn(async () => true),
    openInExplorer: vi.fn(async () => {}),
  },
}));

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

describe('v2.3.2 live mid-pack compression switching', () => {
  let container: HTMLDivElement;
  let root: Root;

  beforeEach(() => {
    container = document.createElement('div');
    document.body.appendChild(container);
    root = createRoot(container);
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
    mockSetJobCompression.mockClear();
  });

  afterEach(() => {
    act(() => {
      root.unmount();
    });
    container.remove();
  });

  it('switches compression preset and policy live for an active pack job', async () => {
    const jobId = 'job-live-1';
    const session = {
      jobId,
      inProgress: true,
      paused: false,
      priority: 'normal' as const,
      compressionLevel: 17,
      compressionPolicy: 'smart_probe_all' as const,
      computeBackend: 'hybrid' as const,
      packageName: 'LiveBundle',
      outputPath: 'D:\\Vault\\LiveBundle.clonebox',
      result: null,
      error: null,
      startedAtMs: Date.now() - 5000,
      progress: {
        jobId,
        jobType: 'pack',
        stage: 'Compressing block_1',
        percent: 32,
        processedBytes: 320_000_000,
        compressedBytes: 180_000_000,
        totalBytes: 1_000_000_000,
        speedMbps: 42,
        done: false,
        cancelled: false,
        compressionLevel: 17,
        compressionPolicy: 'smart_probe_all',
      },
    };

    useJobStore.getState().upsertPackSession(jobId, session);

    await act(async () => {
      root.render(
        <StepProgress
          isPacking
          liveProgress={session.progress}
          packResult={null}
          packError={null}
          sessions={[session]}
          onRetry={vi.fn()}
          onBackToSettings={vi.fn()}
          onResetWizard={vi.fn()}
        />
      );
    });

    const switcher = container.querySelector(`[data-testid="live-compression-switcher-${jobId}"]`);
    expect(switcher).not.toBeNull();

    const fastBtn = Array.from(switcher!.querySelectorAll('button')).find((b) =>
      b.textContent?.includes('سريع (L3)')
    );
    expect(fastBtn).toBeDefined();

    await act(async () => {
      fastBtn!.click();
    });

    expect(mockSetJobCompression).toHaveBeenCalledWith({
      jobId,
      compressionLevel: 3,
    });
    expect(useJobStore.getState().packSessions[jobId]?.compressionLevel).toBe(3);

    const policySelect = switcher!.querySelector('select');
    expect(policySelect).not.toBeNull();

    await act(async () => {
      const setter = Object.getOwnPropertyDescriptor(
        HTMLSelectElement.prototype,
        'value'
      )?.set;
      setter?.call(policySelect, 'fast_skip');
      policySelect!.dispatchEvent(new Event('change', { bubbles: true }));
    });

    expect(mockSetJobCompression).toHaveBeenCalledWith({
      jobId,
      compressionPolicy: 'fast_skip',
    });
    expect(useJobStore.getState().packSessions[jobId]?.compressionPolicy).toBe('fast_skip');
  });

  it('syncs compressionLevel and compressionPolicy from incoming JobProgressEvent', () => {
    const jobId = 'job-sync-2';
    useJobStore.getState().upsertPackSession(jobId, {
      jobId,
      inProgress: true,
      compressionLevel: 17,
      compressionPolicy: 'force_compress_all',
      packageName: 'SyncBundle',
      outputPath: 'D:\\Vault\\SyncBundle.clonebox',
      result: null,
      error: null,
    });

    useJobStore.getState().updateJobProgress({
      jobId,
      jobType: 'pack',
      stage: 'Compressing block_2',
      percent: 55,
      processedBytes: 550,
      totalBytes: 1000,
      speedMbps: 120,
      done: false,
      cancelled: false,
      compressionLevel: 3,
      compressionPolicy: 'fast_skip',
    });

    const updated = useJobStore.getState().packSessions[jobId];
    expect(updated?.compressionLevel).toBe(3);
    expect(updated?.compressionPolicy).toBe('fast_skip');
  });
});
