import { create } from 'zustand';
import type {
  JobProgressEvent,
  PackResult,
  RestoreResult,
  UacResumeState,
  UpdateCheckResult,
  UpdateDownloadProgressEvent,
} from '@/types/clonebox';

function readInitialWindowUacResume(): UacResumeState | null {
  if (typeof window === 'undefined') return null;
  const win = window as unknown as { __CLONEBOX_UAC_RESUME__?: UacResumeState };
  const payload = win.__CLONEBOX_UAC_RESUME__;
  if (payload && typeof payload === 'object') {
    delete win.__CLONEBOX_UAC_RESUME__;
    return payload;
  }
  return null;
}

export type ToastVariant = 'info' | 'success' | 'warning' | 'danger';

export interface ToastItem {
  id: string;
  title: string;
  description?: string;
  variant: ToastVariant;
  route?: string;
  durationMs?: number;
  createdAt: number;
}

export interface PackJobSession {
  inProgress: boolean;
  packageName: string;
  outputPath: string;
  result: PackResult | null;
  error: string | null;
  startedAtMs?: number;
}

export interface RestoreJobSession {
  inProgress: boolean;
  packagePath: string;
  result: RestoreResult | null;
  error: string | null;
  startedAtMs?: number;
}

export function getRouteForJobType(jobType: string): '/pack' | '/restore' | '/mover' {
  if (jobType === 'restore' || jobType === 'cache_merge') return '/restore';
  if (jobType === 'move' || jobType === 'purge') return '/mover';
  return '/pack';
}

export function isCloneBoxJobBusy(state: {
  activeJob: JobProgressEvent | null;
  packSession: PackJobSession | null;
  restoreSession: RestoreJobSession | null;
}): boolean {
  if (state.packSession?.inProgress) return true;
  if (state.restoreSession?.inProgress) return true;
  if (
    state.activeJob &&
    !state.activeJob.done &&
    !state.activeJob.cancelled &&
    !state.activeJob.error
  ) {
    return true;
  }
  return false;
}

let activeUacResumeProvider: (() => Partial<UacResumeState>) | null = null;

interface JobState {
  activeJob: JobProgressEvent | null;
  recentJobs: JobProgressEvent[];
  jobStartedAtMs: Record<string, number>;
  toasts: ToastItem[];
  pendingPackagePath: string | null;
  isAdmin: boolean;
  packSession: PackJobSession | null;
  restoreSession: RestoreJobSession | null;
  cancellingJobId: string | null;
  pendingElevationArgs: string[] | null;
  pendingElevationResumeState: UacResumeState | null;
  pendingUacResume: UacResumeState | null;
  availableUpdate: UpdateCheckResult | null;
  updateDismissed: boolean;
  pendingUpdateInstallerPath: string | null;
  updateDownloadProgress: UpdateDownloadProgressEvent | null;

  updateJobProgress: (event: JobProgressEvent) => void;
  clearActiveJob: () => void;
  addToast: (toast: Omit<ToastItem, 'id' | 'createdAt'>) => string;
  dismissToast: (id: string) => void;
  clearToasts: () => void;
  setPendingPackagePath: (path: string | null) => void;
  setIsAdmin: (isAdmin: boolean) => void;
  setPackSession: (session: PackJobSession | null) => void;
  setRestoreSession: (session: RestoreJobSession | null) => void;
  setCancellingJobId: (jobId: string | null) => void;
  setPendingUacResume: (resume: UacResumeState | null) => void;
  registerUacResumeProvider: (
    provider: () => Partial<UacResumeState>
  ) => () => void;
  captureUacResumeState: () => Partial<UacResumeState>;
  requestAdminElevation: (args?: string[], resumeState?: UacResumeState) => void;
  clearElevationRequest: () => void;
  setAvailableUpdate: (update: UpdateCheckResult | null) => void;
  dismissUpdateBanner: () => void;
  setPendingUpdateInstallerPath: (path: string | null) => void;
  setUpdateDownloadProgress: (progress: UpdateDownloadProgressEvent | null) => void;
}

export const useJobStore = create<JobState>((set) => ({
  activeJob: null,
  recentJobs: [],
  jobStartedAtMs: {},
  toasts: [],
  pendingPackagePath: null,
  isAdmin: false,
  packSession: null,
  restoreSession: null,
  cancellingJobId: null,
  pendingElevationArgs: null,
  pendingElevationResumeState: null,
  pendingUacResume: readInitialWindowUacResume(),
  availableUpdate: null,
  updateDismissed: false,
  pendingUpdateInstallerPath: null,
  updateDownloadProgress: null,

  updateJobProgress: (event) =>
    set((state) => {
      const isFinished = event.done || event.cancelled || Boolean(event.error);
      const nextRecent = isFinished
        ? [event, ...state.recentJobs.filter((j) => j.jobId !== event.jobId)].slice(0, 15)
        : state.recentJobs;
      const nextJobStartedAtMs = { ...state.jobStartedAtMs };
      if (isFinished) {
        delete nextJobStartedAtMs[event.jobId];
      } else if (nextJobStartedAtMs[event.jobId] === undefined) {
        const baseJobId = event.jobId.endsWith('-sfx')
          ? event.jobId.slice(0, -4)
          : null;
        const parentStart =
          (baseJobId ? nextJobStartedAtMs[baseJobId] : undefined) ??
          (event.jobType === 'pack' || event.jobType === 'sfx'
            ? state.packSession?.inProgress
              ? state.packSession.startedAtMs
              : undefined
            : event.jobType === 'restore' || event.jobType === 'cache_merge'
              ? state.restoreSession?.inProgress
                ? state.restoreSession.startedAtMs
                : undefined
              : undefined);
        nextJobStartedAtMs[event.jobId] = parentStart ?? Date.now();
      }
      return {
        activeJob: isFinished ? null : event,
        recentJobs: nextRecent,
        jobStartedAtMs: nextJobStartedAtMs,
        cancellingJobId:
          isFinished && state.cancellingJobId === event.jobId ? null : state.cancellingJobId,
      };
    }),

  clearActiveJob: () => set({ activeJob: null, cancellingJobId: null }),

  addToast: (toast) => {
    const id = `toast_${Date.now()}_${Math.random().toString(36).slice(2, 7)}`;
    const item: ToastItem = {
      ...toast,
      id,
      createdAt: Date.now(),
    };
    set((state) => ({
      toasts: [...state.toasts.slice(-4), item],
    }));
    return id;
  },

  dismissToast: (id) =>
    set((state) => ({
      toasts: state.toasts.filter((t) => t.id !== id),
    })),

  clearToasts: () => set({ toasts: [] }),

  setPendingPackagePath: (pendingPackagePath) => set({ pendingPackagePath }),

  setIsAdmin: (isAdmin) => set({ isAdmin }),

  setPackSession: (packSession) =>
    set((state) => {
      if (!packSession) return { packSession: null };
      const startedAtMs = packSession.inProgress
        ? packSession.startedAtMs ?? state.packSession?.startedAtMs ?? Date.now()
        : packSession.startedAtMs ?? state.packSession?.startedAtMs;
      return {
        packSession: {
          ...packSession,
          ...(startedAtMs !== undefined ? { startedAtMs } : {}),
        },
      };
    }),

  setRestoreSession: (restoreSession) =>
    set((state) => {
      if (!restoreSession) return { restoreSession: null };
      const startedAtMs = restoreSession.inProgress
        ? restoreSession.startedAtMs ?? state.restoreSession?.startedAtMs ?? Date.now()
        : restoreSession.startedAtMs ?? state.restoreSession?.startedAtMs;
      return {
        restoreSession: {
          ...restoreSession,
          ...(startedAtMs !== undefined ? { startedAtMs } : {}),
        },
      };
    }),

  setCancellingJobId: (cancellingJobId) => set({ cancellingJobId }),

  setPendingUacResume: (pendingUacResume) => set({ pendingUacResume }),

  registerUacResumeProvider: (provider) => {
    activeUacResumeProvider = provider;
    return () => {
      if (activeUacResumeProvider === provider) {
        activeUacResumeProvider = null;
      }
    };
  },

  captureUacResumeState: () => {
    const provider = activeUacResumeProvider;
    if (!provider) return {};
    try {
      return provider() ?? {};
    } catch {
      return {};
    }
  },

  requestAdminElevation: (args = [], resumeState) =>
    set((state) => {
      const hasRunning = Boolean(
        state.activeJob || state.packSession?.inProgress || state.restoreSession?.inProgress
      );
      if (!hasRunning) return state;
      return {
        pendingElevationArgs: args,
        pendingElevationResumeState: resumeState ?? null,
      };
    }),

  clearElevationRequest: () =>
    set({ pendingElevationArgs: null, pendingElevationResumeState: null }),

  setAvailableUpdate: (availableUpdate) =>
    set((state) => ({
      availableUpdate,
      updateDismissed:
        availableUpdate &&
        state.availableUpdate?.latestVersion === availableUpdate.latestVersion
          ? state.updateDismissed
          : false,
    })),

  dismissUpdateBanner: () => set({ updateDismissed: true }),

  setPendingUpdateInstallerPath: (pendingUpdateInstallerPath) =>
    set({ pendingUpdateInstallerPath }),

  setUpdateDownloadProgress: (updateDownloadProgress) =>
    set({ updateDownloadProgress }),
}));
