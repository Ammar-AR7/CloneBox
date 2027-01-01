import { create } from 'zustand';
import type {
  CompressionPolicy,
  ComputeBackend,
  JobPriority,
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
  jobId?: string;
  inProgress: boolean;
  paused?: boolean;
  pausedAtMs?: number;
  accumulatedPausedMs?: number;
  priority?: JobPriority;
  allocatedWorkers?: number;
  compressionPolicy?: CompressionPolicy;
  compressionLevel?: number;
  computeBackend?: ComputeBackend;
  progress?: JobProgressEvent | null;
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
  activeJobs?: Record<string, JobProgressEvent>;
  packSession: PackJobSession | null;
  packSessions?: Record<string, PackJobSession>;
  restoreSession: RestoreJobSession | null;
}): boolean {
  if (state.packSession?.inProgress) return true;
  if (state.packSessions && Object.values(state.packSessions).some((s) => s.inProgress)) {
    return true;
  }
  if (state.restoreSession?.inProgress) return true;
  if (
    state.activeJob &&
    !state.activeJob.done &&
    !state.activeJob.cancelled &&
    !state.activeJob.error
  ) {
    return true;
  }
  if (
    state.activeJobs &&
    Object.values(state.activeJobs).some((j) => !j.done && !j.cancelled && !j.error)
  ) {
    return true;
  }
  return false;
}

let activeUacResumeProvider: (() => Partial<UacResumeState>) | null = null;

export interface PendingPackDrop {
  appIds: string[];
  extraPaths: string[];
  nonce: number;
}

interface JobState {
  activeJob: JobProgressEvent | null;
  activeJobs: Record<string, JobProgressEvent>;
  recentJobs: JobProgressEvent[];
  jobStartedAtMs: Record<string, number>;
  toasts: ToastItem[];
  pendingPackagePath: string | null;
  pendingPackDrop: PendingPackDrop | null;
  pendingExplorerHighlightId: string | null;
  isAdmin: boolean;
  packSession: PackJobSession | null;
  packSessions: Record<string, PackJobSession>;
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
  setPendingPackDrop: (drop: PendingPackDrop | null) => void;
  setPendingExplorerHighlightId: (id: string | null) => void;
  setIsAdmin: (isAdmin: boolean) => void;
  setPackSession: (session: PackJobSession | null) => void;
  upsertPackSession: (jobId: string, session: PackJobSession) => void;
  patchPackSession: (jobId: string, patch: Partial<PackJobSession>) => void;
  removePackSession: (jobId: string) => void;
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
  activeJobs: {},
  recentJobs: [],
  jobStartedAtMs: {},
  toasts: [],
  pendingPackagePath: null,
  pendingPackDrop: null,
  pendingExplorerHighlightId: null,
  isAdmin: false,
  packSession: null,
  packSessions: {},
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
      const nextActiveJobs = { ...state.activeJobs };
      if (isFinished) {
        delete nextActiveJobs[event.jobId];
      } else {
        nextActiveJobs[event.jobId] = event;
      }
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
            ? (state.packSessions[event.jobId]?.startedAtMs ??
              (baseJobId ? state.packSessions[baseJobId]?.startedAtMs : undefined) ??
              (state.packSession?.inProgress ? state.packSession.startedAtMs : undefined))
            : event.jobType === 'restore' || event.jobType === 'cache_merge'
              ? state.restoreSession?.inProgress
                ? state.restoreSession.startedAtMs
                : undefined
              : undefined);
        nextJobStartedAtMs[event.jobId] = parentStart ?? Date.now();
      }

      const nextPackSessions = { ...state.packSessions };
      const targetPackId = event.jobId.endsWith('-sfx')
        ? event.jobId.slice(0, -4)
        : event.jobId;
      if (event.jobType === 'pack' || event.jobType === 'sfx') {
        const existing = nextPackSessions[targetPackId];
        if (existing) {
          const nextPaused =
            event.paused !== undefined ? event.paused : existing.paused;
          let pausedAtMs = existing.pausedAtMs;
          let accumulatedPausedMs = existing.accumulatedPausedMs ?? 0;
          if (event.paused === true && !existing.paused) {
            pausedAtMs = existing.pausedAtMs ?? Date.now();
          } else if (event.paused === false && existing.paused) {
            if (existing.pausedAtMs !== undefined) {
              accumulatedPausedMs += Math.max(0, Date.now() - existing.pausedAtMs);
            }
            pausedAtMs = undefined;
          }
          nextPackSessions[targetPackId] = {
            ...existing,
            progress: event,
            ...(nextPaused !== undefined ? { paused: nextPaused } : {}),
            pausedAtMs,
            accumulatedPausedMs,
            ...(event.priority ? { priority: event.priority } : {}),
            ...(event.allocatedWorkers !== undefined
              ? { allocatedWorkers: event.allocatedWorkers }
              : {}),
            ...(event.compressionLevel !== undefined
              ? { compressionLevel: event.compressionLevel }
              : {}),
            ...(event.compressionPolicy === 'fast_skip' ||
            event.compressionPolicy === 'smart_probe_all' ||
            event.compressionPolicy === 'force_compress_all'
              ? { compressionPolicy: event.compressionPolicy }
              : {}),
            ...(event.cancelled && !existing.result
              ? { inProgress: false, paused: false }
              : {}),
          };
        }
      }

      const remainingActiveList = Object.values(nextActiveJobs);
      const nextPrimaryActive = isFinished
        ? remainingActiveList[0] ?? null
        : event;

      const nextPrimaryPack =
        state.packSession?.jobId && nextPackSessions[state.packSession.jobId]
          ? nextPackSessions[state.packSession.jobId]
          : state.packSession;

      return {
        activeJob: nextPrimaryActive,
        activeJobs: nextActiveJobs,
        recentJobs: nextRecent,
        jobStartedAtMs: nextJobStartedAtMs,
        packSessions: nextPackSessions,
        packSession: nextPrimaryPack,
        cancellingJobId:
          isFinished && state.cancellingJobId === event.jobId ? null : state.cancellingJobId,
      };
    }),

  clearActiveJob: () => set({ activeJob: null, activeJobs: {}, cancellingJobId: null }),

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

  setPendingPackDrop: (pendingPackDrop) => set({ pendingPackDrop }),

  setPendingExplorerHighlightId: (pendingExplorerHighlightId) =>
    set({ pendingExplorerHighlightId }),

  setIsAdmin: (isAdmin) => set({ isAdmin }),

  setPackSession: (packSession) =>
    set((state) => {
      if (!packSession) return { packSession: null };
      const startedAtMs = packSession.inProgress
        ? packSession.startedAtMs ?? state.packSession?.startedAtMs ?? Date.now()
        : packSession.startedAtMs ?? state.packSession?.startedAtMs;
      const normalized: PackJobSession = {
        ...packSession,
        ...(startedAtMs !== undefined ? { startedAtMs } : {}),
      };
      const nextPackSessions = { ...state.packSessions };
      if (normalized.jobId) {
        nextPackSessions[normalized.jobId] = {
          ...(nextPackSessions[normalized.jobId] ?? {}),
          ...normalized,
        };
      }
      return {
        packSession: normalized,
        packSessions: nextPackSessions,
      };
    }),

  upsertPackSession: (jobId, session) =>
    set((state) => {
      const existing = state.packSessions[jobId];
      const startedAtMs = session.inProgress
        ? session.startedAtMs ?? existing?.startedAtMs ?? Date.now()
        : session.startedAtMs ?? existing?.startedAtMs;
      const normalized: PackJobSession = {
        ...existing,
        ...session,
        jobId,
        ...(startedAtMs !== undefined ? { startedAtMs } : {}),
      };
      return {
        packSessions: {
          ...state.packSessions,
          [jobId]: normalized,
        },
        packSession: normalized,
      };
    }),

  patchPackSession: (jobId, patch) =>
    set((state) => {
      const existing = state.packSessions[jobId];
      if (!existing) return state;
      let pausedAtMs = patch.pausedAtMs !== undefined ? patch.pausedAtMs : existing.pausedAtMs;
      let accumulatedPausedMs =
        patch.accumulatedPausedMs !== undefined
          ? patch.accumulatedPausedMs
          : existing.accumulatedPausedMs ?? 0;
      if (patch.paused === true && !existing.paused) {
        pausedAtMs = patch.pausedAtMs ?? existing.pausedAtMs ?? Date.now();
      } else if (patch.paused === false && existing.paused) {
        if (existing.pausedAtMs !== undefined && patch.accumulatedPausedMs === undefined) {
          accumulatedPausedMs += Math.max(0, Date.now() - existing.pausedAtMs);
        }
        pausedAtMs = undefined;
      }
      const updated: PackJobSession = {
        ...existing,
        ...patch,
        pausedAtMs,
        accumulatedPausedMs,
        jobId,
      };
      return {
        packSessions: { ...state.packSessions, [jobId]: updated },
        packSession: state.packSession?.jobId === jobId ? updated : state.packSession,
      };
    }),

  removePackSession: (jobId) =>
    set((state) => {
      const next = { ...state.packSessions };
      delete next[jobId];
      const remaining = Object.values(next);
      return {
        packSessions: next,
        packSession:
          remaining.length === 0
            ? null
            : state.packSession?.jobId === jobId
              ? remaining.find((s) => s.inProgress) ?? remaining[remaining.length - 1] ?? null
              : state.packSession,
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
