import { beforeEach, describe, expect, it } from 'vitest';
import { useJobStore } from '@/core/store/useJobStore';
import type { JobProgressEvent } from '@/types/clonebox';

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
});
