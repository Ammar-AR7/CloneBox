import { beforeEach, describe, expect, it } from 'vitest';
import { getCloneBoxTour, useTourStore } from '@/features/tour';

describe('useTourStore & Interactive Tour Definitions', () => {
  beforeEach(() => {
    localStorage.clear();
    useTourStore.setState({
      completedAt: null,
      skippedAt: null,
      isOpen: false,
      activeTour: null,
      activeMode: 'full',
      currentStepIndex: 0,
      isPromptOpen: false,
      isGuideModalOpen: false,
    });
  });

  it('opens first-launch prompt only once until completed or dismissed permanently', () => {
    expect(useTourStore.getState().checkFirstLaunchPrompt()).toBe(true);
    expect(useTourStore.getState().isPromptOpen).toBe(true);

    // Calling while already open returns false
    expect(useTourStore.getState().checkFirstLaunchPrompt()).toBe(false);

    // Dismissing permanently records skippedAt and stops future prompts
    useTourStore.getState().dismissPrompt(true);
    expect(useTourStore.getState().isPromptOpen).toBe(false);
    expect(useTourStore.getState().skippedAt).toBeTruthy();
    expect(useTourStore.getState().checkFirstLaunchPrompt()).toBe(false);
  });

  it('navigates cleanly through quick and full tour steps and marks completion', () => {
    const quickDef = getCloneBoxTour('quick');
    const fullDef = getCloneBoxTour('full');
    expect(quickDef.steps.length).toBe(5);
    expect(fullDef.steps.length).toBe(8);

    useTourStore.getState().startTour('quick');
    expect(useTourStore.getState().isOpen).toBe(true);
    expect(useTourStore.getState().activeMode).toBe('quick');
    expect(useTourStore.getState().currentStepIndex).toBe(0);

    // prevStep clamps at 0
    useTourStore.getState().prevStep();
    expect(useTourStore.getState().currentStepIndex).toBe(0);

    // Advance step-by-step and complete on final step
    useTourStore.getState().nextStep();
    expect(useTourStore.getState().currentStepIndex).toBe(1);
    useTourStore.getState().goToStep(4);
    expect(useTourStore.getState().currentStepIndex).toBe(4);
    useTourStore.getState().nextStep();

    expect(useTourStore.getState().isOpen).toBe(false);
    expect(useTourStore.getState().activeTour).toBeNull();
    expect(useTourStore.getState().completedAt).toBeTruthy();
  });

  it('supports skipping, replaying from Settings, and opening the In-App Guide modal', () => {
    useTourStore.getState().startTour('full');
    useTourStore.getState().nextStep();
    useTourStore.getState().skipTour();

    expect(useTourStore.getState().isOpen).toBe(false);
    expect(useTourStore.getState().skippedAt).toBeTruthy();

    useTourStore.getState().openGuideModal();
    expect(useTourStore.getState().isGuideModalOpen).toBe(true);

    // Replaying resets timestamps and launches tour while closing Guide modal
    useTourStore.getState().replayTour('full');
    expect(useTourStore.getState().isGuideModalOpen).toBe(false);
    expect(useTourStore.getState().completedAt).toBeNull();
    expect(useTourStore.getState().skippedAt).toBeNull();
    expect(useTourStore.getState().isOpen).toBe(true);
    expect(useTourStore.getState().activeTour?.steps.length).toBe(8);
  });
});
