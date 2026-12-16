import React, { useEffect, useMemo, useRef, useState } from 'react';
import {
  Check,
  ChevronLeft,
  ChevronRight,
  Code2,
  Layers,
  Sparkles,
  X,
} from 'lucide-react';
import type { HighlightRect } from '../lib/targetFinder';
import type { TourStep } from '../types';
import type { CustomColorPalette } from '@/core/store/useUIStore';

interface TourTooltipCardProps {
  step: TourStep;
  currentStepIndex: number;
  totalSteps: number;
  highlightRect: HighlightRect | null;
  customColors?: CustomColorPalette;
  isDark: boolean;
  isRtl: boolean;
  onNext: () => void;
  onPrev: () => void;
  onSkip: () => void;
}

export const TourTooltipCard: React.FC<TourTooltipCardProps> = ({
  step,
  currentStepIndex,
  totalSteps,
  highlightRect,
  customColors,
  isDark,
  isRtl,
  onNext,
  onPrev,
  onSkip,
}) => {
  const accentColor = customColors?.primaryAccent || '#00A0FF';
  const cardBg = customColors?.cardBg || (isDark ? '#0E1C30' : '#FFFFFF');
  const cardBorder = customColors?.cardBorder || (isDark ? '#1C3252' : '#DDE7F3');
  const titleColor = customColors?.titleColor || (isDark ? '#F0F7FF' : '#0E284D');
  const mutedColor = customColors?.mutedColor || (isDark ? '#7FB5E6' : '#475E7A');

  const [windowSize, setWindowSize] = useState({ width: 1200, height: 800 });
  const [cardHeight, setCardHeight] = useState(260);
  const [showTechNote, setShowTechNote] = useState(false);
  const cardRef = useRef<HTMLElement>(null);

  useEffect(() => {
    setShowTechNote(false);
  }, [currentStepIndex]);

  useEffect(() => {
    if (typeof window === 'undefined') return;
    const handleResize = () => {
      setWindowSize({ width: window.innerWidth, height: window.innerHeight });
    };
    handleResize();
    window.addEventListener('resize', handleResize);
    return () => window.removeEventListener('resize', handleResize);
  }, []);

  useEffect(() => {
    if (cardRef.current) {
      const rect = cardRef.current.getBoundingClientRect();
      if (rect.height > 0) setCardHeight(rect.height);
    }
  }, [step, currentStepIndex, showTechNote]);

  const cardWidth = Math.min(410, windowSize.width - 24);

  const stylePosition = useMemo<React.CSSProperties>(() => {
    if (!highlightRect) {
      return {
        position: 'fixed',
        top: '50%',
        left: '50%',
        transform: 'translate(-50%, -50%)',
        width: `${cardWidth}px`,
        maxWidth: 'calc(100vw - 24px)',
        maxHeight: 'calc(100vh - 24px)',
      };
    }

    const margin = 12;
    const effectiveCardHeight = Math.min(cardHeight, windowSize.height - margin * 2);
    const spaceBelow = windowSize.height - highlightRect.bottom;
    const spaceAbove = highlightRect.top;

    let top: number;
    if (
      step.placement === 'top' ||
      (spaceBelow < effectiveCardHeight + margin && spaceAbove > spaceBelow)
    ) {
      top = Math.max(margin, highlightRect.top - effectiveCardHeight - margin);
    } else {
      top = Math.min(
        windowSize.height - effectiveCardHeight - margin,
        highlightRect.bottom + margin
      );
    }

    top = Math.max(margin, Math.min(windowSize.height - effectiveCardHeight - margin, top));

    const elementCenter = highlightRect.left + highlightRect.width / 2;
    let left = elementCenter - cardWidth / 2;
    left = Math.max(margin, Math.min(windowSize.width - cardWidth - margin, left));

    return {
      position: 'fixed',
      top: `${top}px`,
      left: `${left}px`,
      width: `${cardWidth}px`,
      maxWidth: 'calc(100vw - 24px)',
      maxHeight: 'calc(100vh - 24px)',
    };
  }, [highlightRect, step.placement, cardWidth, cardHeight, windowSize]);

  const progressPercent = Math.round(((currentStepIndex + 1) / totalSteps) * 100);
  const isLastStep = currentStepIndex === totalSteps - 1;
  const chapterTitle = isRtl ? step.chapterTitleAr : step.chapterTitleEn;
  const tipText = isRtl ? step.tipAr : step.tipEn;

  return (
    <aside
      ref={cardRef}
      aria-label={isRtl ? 'الجولة الإرشادية التفاعلية' : 'Interactive Guided Tour'}
      className="z-[9995] rounded-2xl shadow-2xl border transition-all duration-200 pointer-events-auto p-4 sm:p-5 flex flex-col gap-3 overflow-y-auto"
      style={{
        ...stylePosition,
        backgroundColor: cardBg,
        borderColor: cardBorder,
      }}
    >
      <div className="flex items-center justify-between gap-2">
        <div className="flex items-center gap-1.5 flex-wrap">
          <div
            className="flex items-center gap-1 px-2.5 py-0.5 rounded-full text-[11px] font-bold"
            style={{ backgroundColor: `${accentColor}18`, color: accentColor }}
          >
            <Sparkles className="w-3 h-3 shrink-0" />
            <span>
              {isRtl
                ? `خطوة ${currentStepIndex + 1} من ${totalSteps}`
                : `Step ${currentStepIndex + 1} of ${totalSteps}`}
            </span>
          </div>

          <span
            className="inline-flex items-center gap-1 px-2 py-0.5 rounded-full text-[10px] font-semibold bg-slate-500/10"
            style={{ color: mutedColor }}
          >
            <Layers className="w-3 h-3 opacity-70" />
            <span>{chapterTitle}</span>
          </span>
        </div>

        <button
          type="button"
          onClick={onSkip}
          title={isRtl ? 'إنهاء الجولة' : 'Close tour'}
          className="text-slate-400 hover:text-slate-600 dark:hover:text-slate-200 p-1 rounded-lg hover:bg-slate-500/10 transition-colors"
        >
          <X className="w-4 h-4" />
        </button>
      </div>

      <div className="w-full h-1.5 bg-slate-500/15 rounded-full overflow-hidden">
        <div
          className="h-full rounded-full transition-all duration-300"
          style={{ width: `${progressPercent}%`, backgroundColor: accentColor }}
        />
      </div>

      <div className="space-y-1.5">
        <h3 className="text-sm sm:text-base font-extrabold leading-snug" style={{ color: titleColor }}>
          {isRtl ? step.titleAr : step.titleEn}
        </h3>
        <p className="text-xs sm:text-[13px] leading-relaxed" style={{ color: mutedColor }}>
          {isRtl ? step.descriptionAr : step.descriptionEn}
        </p>

        {tipText && (
          <div className="pt-1">
            <button
              type="button"
              onClick={() => setShowTechNote((v) => !v)}
              className="inline-flex items-center gap-1.5 text-[11px] font-semibold hover:underline"
              style={{ color: accentColor }}
            >
              <Code2 className="w-3.5 h-3.5" />
              <span>
                {showTechNote
                  ? isRtl
                    ? 'إخفاء التفاصيل التقنية'
                    : 'Hide technical details'
                  : isRtl
                    ? 'تفاصيل تقنية وملاحظة إضافية'
                    : 'Technical details & tip'}
              </span>
            </button>

            {showTechNote && (
              <div
                className="mt-1.5 px-3 py-2 rounded-xl text-[11px] leading-relaxed border"
                style={{
                  backgroundColor: `${accentColor}0D`,
                  borderColor: `${accentColor}28`,
                  color: titleColor,
                }}
              >
                {tipText}
              </div>
            )}
          </div>
        )}
      </div>

      <div className="flex items-center justify-between gap-2 pt-2 border-t border-slate-500/15">
        <button
          type="button"
          onClick={onSkip}
          className="text-xs font-semibold px-2.5 py-1.5 rounded-xl hover:bg-slate-500/10 transition-colors"
          style={{ color: mutedColor }}
        >
          {isRtl ? 'تخطي' : 'Skip'}
        </button>

        <div className="flex items-center gap-2">
          {currentStepIndex > 0 && (
            <button
              type="button"
              onClick={onPrev}
              className="flex items-center gap-1 text-xs font-semibold px-3 py-1.5 rounded-xl border border-slate-500/20 hover:bg-slate-500/10 transition-colors"
              style={{ color: titleColor }}
            >
              {isRtl ? <ChevronRight className="w-3.5 h-3.5" /> : <ChevronLeft className="w-3.5 h-3.5" />}
              <span>{isRtl ? 'السابق' : 'Prev'}</span>
            </button>
          )}

          <button
            type="button"
            onClick={onNext}
            className="flex items-center gap-1.5 text-xs font-bold px-3.5 py-1.5 rounded-xl text-white shadow-md transition-all active:scale-95"
            style={{ backgroundColor: accentColor }}
          >
            <span>
              {isLastStep
                ? isRtl
                  ? 'إنهاء الجولة'
                  : 'Finish'
                : isRtl
                  ? 'التالي'
                  : 'Next'}
            </span>
            {isLastStep ? (
              <Check className="w-3.5 h-3.5" />
            ) : isRtl ? (
              <ChevronLeft className="w-3.5 h-3.5" />
            ) : (
              <ChevronRight className="w-3.5 h-3.5" />
            )}
          </button>
        </div>
      </div>
    </aside>
  );
};
