import { create } from 'zustand';
import type { JobProgressEvent } from '@/types/clonebox';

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

interface JobState {
  activeJob: JobProgressEvent | null;
  recentJobs: JobProgressEvent[];
  toasts: ToastItem[];
  pendingPackagePath: string | null;
  isAdmin: boolean;

  updateJobProgress: (event: JobProgressEvent) => void;
  clearActiveJob: () => void;
  addToast: (toast: Omit<ToastItem, 'id' | 'createdAt'>) => string;
  dismissToast: (id: string) => void;
  clearToasts: () => void;
  setPendingPackagePath: (path: string | null) => void;
  setIsAdmin: (isAdmin: boolean) => void;
}

export const useJobStore = create<JobState>((set) => ({
  activeJob: null,
  recentJobs: [],
  toasts: [],
  pendingPackagePath: null,
  isAdmin: false,

  updateJobProgress: (event) =>
    set((state) => {
      const isFinished = event.done || event.cancelled || Boolean(event.error);
      const nextRecent = isFinished
        ? [event, ...state.recentJobs.filter((j) => j.jobId !== event.jobId)].slice(0, 15)
        : state.recentJobs;
      return {
        activeJob: isFinished ? null : event,
        recentJobs: nextRecent,
      };
    }),

  clearActiveJob: () => set({ activeJob: null }),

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
}));
