import { beforeEach, describe, expect, it } from 'vitest';
import { getRouteForJobType, useJobStore } from '@/core/store/useJobStore';
import type { JobProgressEvent, PackResult, RestoreResult } from '@/types/clonebox';

function makeJobEvent(overrides: Partial<JobProgressEvent> = {}): JobProgressEvent {
  return {
    jobId: 'job-1',
    jobType: 'pack',
    stage: 'Compressing',
    percent: 45,
    processedBytes: 450,
    totalBytes: 1000,
    speedMbps: 120.5,
    done: false,
    cancelled: false,
    ...overrides,
  };
}

describe('useJobStore', () => {
  beforeEach(() => {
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
      jobStartedAtMs: {},
    });
  });

  it('tracks activeJob and moves finished jobs to recentJobs on done, cancelled, or error', () => {
    const store = useJobStore.getState();

    // Active progress
    const runningEvt = makeJobEvent({ jobId: 'job-done', percent: 50 });
    store.updateJobProgress(runningEvt);
    expect(useJobStore.getState().activeJob).toEqual(runningEvt);
    expect(useJobStore.getState().recentJobs).toHaveLength(0);

    // Done event -> clears activeJob and records in recentJobs
    const doneEvt = makeJobEvent({ jobId: 'job-done', percent: 100, done: true });
    store.updateJobProgress(doneEvt);
    expect(useJobStore.getState().activeJob).toBeNull();
    expect(useJobStore.getState().recentJobs).toHaveLength(1);
    expect(useJobStore.getState().recentJobs[0].jobId).toBe('job-done');

    // Cancelled event
    const cancelEvt = makeJobEvent({ jobId: 'job-cancel', cancelled: true });
    store.updateJobProgress(cancelEvt);
    expect(useJobStore.getState().activeJob).toBeNull();
    expect(useJobStore.getState().recentJobs[0].jobId).toBe('job-cancel');

    // Error event
    const errorEvt = makeJobEvent({ jobId: 'job-err', error: 'Disk full' });
    store.updateJobProgress(errorEvt);
    expect(useJobStore.getState().activeJob).toBeNull();
    expect(useJobStore.getState().recentJobs).toHaveLength(3);
    expect(useJobStore.getState().recentJobs[0].jobId).toBe('job-err');

    // Updating same jobId again deduplicates recentJobs and caps at 15
    for (let i = 1; i <= 20; i += 1) {
      store.updateJobProgress(makeJobEvent({ jobId: `batch-${i}`, done: true }));
    }
    expect(useJobStore.getState().recentJobs).toHaveLength(15);
    expect(useJobStore.getState().recentJobs[0].jobId).toBe('batch-20');
  });

  it('caps toast queue at 5 items and supports dismissToast / clearToasts', () => {
    const store = useJobStore.getState();

    const ids: string[] = [];
    for (let i = 1; i <= 7; i += 1) {
      ids.push(
        store.addToast({
          title: `Toast ${i}`,
          description: `Details ${i}`,
          variant: 'info',
        })
      );
    }

    const toasts = useJobStore.getState().toasts;
    expect(toasts).toHaveLength(5);
    expect(toasts.map((t) => t.title)).toEqual([
      'Toast 3',
      'Toast 4',
      'Toast 5',
      'Toast 6',
      'Toast 7',
    ]);

    store.dismissToast(ids[4]);
    expect(useJobStore.getState().toasts).toHaveLength(4);
    expect(useJobStore.getState().toasts.some((t) => t.id === ids[4])).toBe(false);

    store.clearToasts();
    expect(useJobStore.getState().toasts).toHaveLength(0);
  });

  it('manages pendingPackagePath and isAdmin flags', () => {
    const store = useJobStore.getState();

    expect(store.pendingPackagePath).toBeNull();
    expect(store.isAdmin).toBe(false);

    store.setPendingPackagePath('D:\\Vault\\flutter-stack.clonebox');
    expect(useJobStore.getState().pendingPackagePath).toBe('D:\\Vault\\flutter-stack.clonebox');

    store.setPendingPackagePath(null);
    expect(useJobStore.getState().pendingPackagePath).toBeNull();

    store.setIsAdmin(true);
    expect(useJobStore.getState().isAdmin).toBe(true);
  });

  it('maps jobType to the correct route via getRouteForJobType', () => {
    expect(getRouteForJobType('pack')).toBe('/pack');
    expect(getRouteForJobType('sfx')).toBe('/pack');
    expect(getRouteForJobType('restore')).toBe('/restore');
    expect(getRouteForJobType('cache_merge')).toBe('/restore');
    expect(getRouteForJobType('move')).toBe('/mover');
    expect(getRouteForJobType('purge')).toBe('/mover');
  });

  it('persists and clears packSession, restoreSession, and cancellingJobId', () => {
    const store = useJobStore.getState();

    const mockPackResult: PackResult = {
      packagePath: 'D:\\Vault\\dev.clonebox',
      totalUncompressedBytes: 2048,
      totalCompressedBytes: 1024,
      compressionRatio: 0.5,
      blockCount: 2,
      durationMs: 500,
      encrypted: false,
    };

    const mockRestoreResult: RestoreResult = {
      success: true,
      restoredFilesCount: 10,
      restoredRegistryCount: 1,
      updatedEnvCount: 1,
      rolledBack: false,
      durationMs: 300,
      healthChecks: [],
    };

    store.setPackSession({
      inProgress: true,
      packageName: 'dev',
      outputPath: 'D:\\Vault\\dev.clonebox',
      result: null,
      error: null,
    });
    expect(useJobStore.getState().packSession?.inProgress).toBe(true);

    store.setPackSession({
      inProgress: false,
      packageName: 'dev',
      outputPath: 'D:\\Vault\\dev.clonebox',
      result: mockPackResult,
      error: null,
    });
    expect(useJobStore.getState().packSession?.result?.packagePath).toBe('D:\\Vault\\dev.clonebox');

    store.setRestoreSession({
      inProgress: true,
      packagePath: 'D:\\Vault\\dev.clonebox',
      result: null,
      error: null,
    });
    expect(useJobStore.getState().restoreSession?.inProgress).toBe(true);

    store.setRestoreSession({
      inProgress: false,
      packagePath: 'D:\\Vault\\dev.clonebox',
      result: mockRestoreResult,
      error: null,
    });
    expect(useJobStore.getState().restoreSession?.result?.restoredFilesCount).toBe(10);

    store.setCancellingJobId('job-99');
    expect(useJobStore.getState().cancellingJobId).toBe('job-99');

    store.setPackSession(null);
    store.setRestoreSession(null);
    expect(useJobStore.getState().packSession).toBeNull();
    expect(useJobStore.getState().restoreSession).toBeNull();
  });

  it('guards UAC elevation with pendingElevationArgs only when a job or session is running', () => {
    const store = useJobStore.getState();

    // Idle state: does not set pendingElevationArgs
    store.requestAdminElevation(['--from-idle']);
    expect(useJobStore.getState().pendingElevationArgs).toBeNull();

    // Active job running
    store.updateJobProgress(makeJobEvent({ jobId: 'job-active', jobType: 'pack' }));
    store.requestAdminElevation(['--arg1']);
    expect(useJobStore.getState().pendingElevationArgs).toEqual(['--arg1']);
    store.clearElevationRequest();
    expect(useJobStore.getState().pendingElevationArgs).toBeNull();

    // Pack session inProgress
    store.clearActiveJob();
    store.setPackSession({
      inProgress: true,
      packageName: 'bundle',
      outputPath: 'D:\\Vault\\bundle.clonebox',
      result: null,
      error: null,
    });
    store.requestAdminElevation([]);
    expect(useJobStore.getState().pendingElevationArgs).toEqual([]);
    store.clearElevationRequest();
    store.setPackSession(null);

    // Restore session inProgress
    store.setRestoreSession({
      inProgress: true,
      packagePath: 'D:\\Vault\\bundle.clonebox',
      result: null,
      error: null,
    });
    store.requestAdminElevation(['D:\\Vault\\bundle.clonebox']);
    expect(useJobStore.getState().pendingElevationArgs).toEqual(['D:\\Vault\\bundle.clonebox']);
    store.clearElevationRequest();
    expect(useJobStore.getState().pendingElevationArgs).toBeNull();
  });

  it('stamps startedAtMs on packSession/restoreSession and preserves parent start time for nested -sfx jobs', () => {
    const store = useJobStore.getState();

    const fixedStart = Date.now() - 45_000;
    store.setPackSession({
      inProgress: true,
      packageName: 'bundle',
      outputPath: 'D:\\Vault\\bundle.clonebox',
      result: null,
      error: null,
      startedAtMs: fixedStart,
    });
    expect(useJobStore.getState().packSession?.startedAtMs).toBe(fixedStart);

    // Calling setPackSession again while inProgress preserves initial startedAtMs
    store.setPackSession({
      inProgress: true,
      packageName: 'bundle',
      outputPath: 'D:\\Vault\\bundle.clonebox',
      result: null,
      error: null,
    });
    expect(useJobStore.getState().packSession?.startedAtMs).toBe(fixedStart);

    // Active pack job + nested -sfx subjob inherit parent startedAtMs
    store.updateJobProgress(makeJobEvent({ jobId: 'pack-99', jobType: 'pack', percent: 50 }));
    store.updateJobProgress(makeJobEvent({ jobId: 'pack-99-sfx', jobType: 'sfx', percent: 80 }));
    expect(useJobStore.getState().jobStartedAtMs['pack-99']).toBe(fixedStart);
    expect(useJobStore.getState().jobStartedAtMs['pack-99-sfx']).toBe(fixedStart);

    // Done clears jobStartedAtMs entry
    store.updateJobProgress(makeJobEvent({ jobId: 'pack-99-sfx', jobType: 'sfx', done: true, percent: 100 }));
    expect(useJobStore.getState().jobStartedAtMs['pack-99-sfx']).toBeUndefined();
  });
});
