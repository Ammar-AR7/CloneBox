import { create } from 'zustand';
import { persist, createJSONStorage } from 'zustand/middleware';
import type { TourDefinition, TourMode } from '../types';
import { getCloneBoxTour } from '../constants/tourDefinitions';

const safeStorage = {
  getItem: (name: string): string | null => {
    if (typeof window === 'undefined') return null;
    try {
      return window.localStorage.getItem(name);
    } catch {
      return null;
    }
  },
  setItem: (name: string, value: string): void => {
    if (typeof window === 'undefined') return;
    try {
      window.localStorage.setItem(name, value);
    } catch {
      // Ignore storage errors
    }
  },
  removeItem: (name: string): void => {
    if (typeof window === 'undefined') return;
    try {
      window.localStorage.removeItem(name);
    } catch {
      // Ignore storage errors
    }
  },
};

export interface TourState {
  completedAt: string | null;
  skippedAt: string | null;
  isOpen: boolean;
  activeTour: TourDefinition | null;
  activeMode: TourMode;
  currentStepIndex: number;
  isPromptOpen: boolean;
  isGuideModalOpen: boolean;

  checkFirstLaunchPrompt: () => boolean;
  startTour: (mode?: TourMode) => void;
  nextStep: () => void;
  prevStep: () => void;
  goToStep: (index: number) => void;
  skipTour: () => void;
  completeTour: () => void;
  dismissPrompt: (permanently?: boolean) => void;
  replayTour: (mode?: TourMode) => void;
  openGuideModal: () => void;
  closeGuideModal: () => void;
}

export const useTourStore = create<TourState>()(
  persist(
    (set, get) => ({
      completedAt: null,
      skippedAt: null,
      isOpen: false,
      activeTour: null,
      activeMode: 'full',
      currentStepIndex: 0,
      isPromptOpen: false,
      isGuideModalOpen: false,

      checkFirstLaunchPrompt: () => {
        const { completedAt, skippedAt, isOpen, isPromptOpen, isGuideModalOpen } = get();
        if (completedAt || skippedAt || isOpen || isPromptOpen || isGuideModalOpen) {
          return false;
        }
        set({ isPromptOpen: true });
        return true;
      },

      startTour: (mode = 'full') => {
        const tour = getCloneBoxTour(mode);
        set({
          activeTour: tour,
          activeMode: mode,
          isOpen: true,
          currentStepIndex: 0,
          isPromptOpen: false,
          isGuideModalOpen: false,
        });
      },

      nextStep: () => {
        const { activeTour, currentStepIndex } = get();
        if (!activeTour) return;
        if (currentStepIndex < activeTour.steps.length - 1) {
          set({ currentStepIndex: currentStepIndex + 1 });
        } else {
          get().completeTour();
        }
      },

      prevStep: () => {
        const { currentStepIndex } = get();
        if (currentStepIndex > 0) {
          set({ currentStepIndex: currentStepIndex - 1 });
        }
      },

      goToStep: (index) => {
        const { activeTour } = get();
        if (!activeTour) return;
        if (index >= 0 && index < activeTour.steps.length) {
          set({ currentStepIndex: index });
        }
      },

      skipTour: () => {
        set({
          isOpen: false,
          activeTour: null,
          currentStepIndex: 0,
          skippedAt: new Date().toISOString(),
        });
      },

      completeTour: () => {
        set({
          isOpen: false,
          activeTour: null,
          currentStepIndex: 0,
          completedAt: new Date().toISOString(),
        });
      },

      dismissPrompt: (permanently = true) => {
        set((state) => ({
          isPromptOpen: false,
          skippedAt: permanently ? state.skippedAt || new Date().toISOString() : state.skippedAt,
        }));
      },

      replayTour: (mode = 'full') => {
        set({
          completedAt: null,
          skippedAt: null,
          isPromptOpen: false,
          isGuideModalOpen: false,
        });
        get().startTour(mode);
      },

      openGuideModal: () => {
        set({ isGuideModalOpen: true, isPromptOpen: false });
      },

      closeGuideModal: () => {
        set({ isGuideModalOpen: false });
      },
    }),
    {
      name: 'clonebox-tour-state',
      storage: createJSONStorage(() => safeStorage),
      partialize: (state) => ({
        completedAt: state.completedAt,
        skippedAt: state.skippedAt,
      }),
    }
  )
);
