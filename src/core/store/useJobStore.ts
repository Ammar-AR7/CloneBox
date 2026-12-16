import { create } from 'zustand';
import type { JobProgressEvent, PackResult, RestoreResult } from '@/types/clonebox';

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
}

export interface RestoreJobSession {
  inProgress: boolean;
  packagePath: string;
  result: RestoreResult | null;
  error: string | null;
}

export function getRouteForJobType(jobType: string): '/pack' | '/restore' | '/mover' {
  if (jobType === 'restore' || jobType === 'cache_merge') return '/restore';
  if (jobType === 'move' || jobType === 'purge') return '/mover';
  return '/pack';
}

interface JobState {
  activeJob: JobProgressEvent | null;
  recentJobs: JobProgressEvent[];
  toasts: ToastItem[];
  pendingPackagePath: string | null;
  isAdmin: boolean;
  packSession: PackJobSession | null;
  restoreSession: RestoreJobSession | null;
  cancellingJobId: string | null;
  pendingElevationArgs: string[] | null;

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
  requestAdminElevation: (args?: string[]) => void;
  clearElevationRequest: () => void;
}

export const useJobStore = create<JobState>((set) => ({
  activeJob: null,
  recentJobs: [],
  toasts: [],
  pendingPackagePath: null,
  isAdmin: false,
  packSession: null,
  restoreSession: null,
  cancellingJobId: null,
  pendingElevationArgs: null,

  updateJobProgress: (event) =>
    set((state) => {
      const isFinished = event.done || event.cancelled || Boolean(event.error);
      const nextRecent = isFinished
        ? [event, ...state.recentJobs.filter((j) => j.jobId !== event.jobId)].slice(0, 15)
        : state.recentJobs;
      return {
        activeJob: isFinished ? null : event,
        recentJobs: nextRecent,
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

  setPackSession: (packSession) => set({ packSession }),

  setRestoreSession: (restoreSession) => set({ restoreSession }),

  setCancellingJobId: (cancellingJobId) => set({ cancellingJobId }),

  requestAdminElevation: (args = []) =>
    set((state) => {
      const hasRunning = Boolean(
        state.activeJob || state.packSession?.inProgress || state.restoreSession?.inProgress
      );
      if (!hasRunning) return state;
      return { pendingElevationArgs: args };
    }),

  clearElevationRequest: () => set({ pendingElevationArgs: null }),
}));
