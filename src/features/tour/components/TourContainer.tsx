import React, { useCallback, useEffect, useRef, useState } from 'react';
import { useRouterState } from '@tanstack/react-router';
import { router } from '@/core/router/router';
import { isDarkTheme, useUIStore } from '@/core/store/useUIStore';
import { useTourStore } from '../store/useTourStore';
import {
  findTargetElement,
  getElementHighlightRect,
  scrollElementIntoViewIfNeeded,
  type HighlightRect,
} from '../lib/targetFinder';
import { TourSpotlightOverlay } from './TourSpotlightOverlay';
import { TourTooltipCard } from './TourTooltipCard';
import { TourWelcomePrompt } from './TourWelcomePrompt';
import { InAppGuideModal } from './InAppGuideModal';

export const TourContainer: React.FC = () => {
  const pathname = useRouterState({
    select: (state) => state.location.pathname || '/',
  });

  const { theme, language, customColors } = useUIStore();
  const isRtl = language === 'ar';
  const isDark = isDarkTheme(theme, customColors?.canvasBg);

  const {
    isOpen,
    activeTour,
    currentStepIndex,
    isPromptOpen,
    checkFirstLaunchPrompt,
    startTour,
    nextStep,
    prevStep,
    skipTour,
    dismissPrompt,
    openGuideModal,
  } = useTourStore();

  const [highlightRect, setHighlightRect] = useState<HighlightRect | null>(null);
  const targetRef = useRef<HTMLElement | null>(null);

  // Non-intrusive first-launch welcome tour prompt
  useEffect(() => {
    if (typeof window === 'undefined') return;
    const timer = setTimeout(() => {
      if (pathname === '/') {
        checkFirstLaunchPrompt();
      }
    }, 900);
    return () => clearTimeout(timer);
  }, [pathname, checkFirstLaunchPrompt]);

  const currentStep = activeTour?.steps[currentStepIndex];

  // Auto-navigate between screens during active guided tour
  useEffect(() => {
    if (!isOpen || !currentStep?.route) return;
    if (pathname !== currentStep.route) {
      void router.navigate({ to: currentStep.route });
    }
  }, [isOpen, currentStep?.route, pathname]);

  const updateHighlight = useCallback(() => {
    if (!isOpen || !activeTour) {
      setHighlightRect(null);
      targetRef.current = null;
      return;
    }
    const step = activeTour.steps[currentStepIndex];
    if (!step) return;

    const el = findTargetElement(step.targetSelector);
    targetRef.current = el;
    if (el) {
      scrollElementIntoViewIfNeeded(el);
      setHighlightRect(getElementHighlightRect(el, step.highlightPadding ?? 8));
    } else {
      setHighlightRect(null);
    }
  }, [isOpen, activeTour, currentStepIndex]);

  useEffect(() => {
    if (!isOpen) return;
    updateHighlight();

    const rafId = requestAnimationFrame(updateHighlight);
    const t1 = setTimeout(updateHighlight, 120);
    const t2 = setTimeout(updateHighlight, 360);

    const handleViewportChange = () => {
      if (targetRef.current) {
        setHighlightRect(
          getElementHighlightRect(
            targetRef.current,
            activeTour?.steps[currentStepIndex]?.highlightPadding ?? 8
          )
        );
      }
    };

    window.addEventListener('scroll', handleViewportChange, true);
    window.addEventListener('resize', handleViewportChange);
    return () => {
      cancelAnimationFrame(rafId);
      clearTimeout(t1);
      clearTimeout(t2);
      window.removeEventListener('scroll', handleViewportChange, true);
      window.removeEventListener('resize', handleViewportChange);
    };
  }, [isOpen, currentStepIndex, pathname, activeTour, updateHighlight]);

  // Keyboard navigation during active tour
  useEffect(() => {
    if (!isOpen) return;
    const onKeyDown = (e: KeyboardEvent) => {
      const target = e.target as HTMLElement | null;
      if (
        target &&
        (target.tagName === 'INPUT' ||
          target.tagName === 'TEXTAREA' ||
          target.isContentEditable)
      ) {
        return;
      }
      if (e.key === 'Escape') {
        e.preventDefault();
        skipTour();
      } else if (e.key === 'ArrowRight') {
        if (isRtl) prevStep();
        else nextStep();
      } else if (e.key === 'ArrowLeft') {
        if (isRtl) nextStep();
        else prevStep();
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [isOpen, isRtl, nextStep, prevStep, skipTour]);

  return (
    <>
      {isOpen && activeTour && currentStep && (
        <>
          <TourSpotlightOverlay
            highlightRect={highlightRect}
            customColors={customColors}
            isDark={isDark}
            onBackdropClick={skipTour}
          />
          <TourTooltipCard
            step={currentStep}
            currentStepIndex={currentStepIndex}
            totalSteps={activeTour.steps.length}
            highlightRect={highlightRect}
            customColors={customColors}
            isDark={isDark}
            isRtl={isRtl}
            onNext={nextStep}
            onPrev={prevStep}
            onSkip={skipTour}
          />
        </>
      )}

      {!isOpen && isPromptOpen && (
        <TourWelcomePrompt
          customColors={customColors}
          isDark={isDark}
          isRtl={isRtl}
          onStart={(mode) => startTour(mode)}
          onOpenGuide={openGuideModal}
          onDismiss={() => dismissPrompt(true)}
        />
      )}

      <InAppGuideModal />
    </>
  );
};
