import React from 'react';
import { BookOpen, Compass, Sparkles, X, Zap } from 'lucide-react';
import type { CustomColorPalette } from '@/core/store/useUIStore';
import type { TourMode } from '../types';

interface TourWelcomePromptProps {
  customColors?: CustomColorPalette;
  isDark: boolean;
  isRtl: boolean;
  onStart: (mode: TourMode) => void;
  onOpenGuide: () => void;
  onDismiss: () => void;
}

export const TourWelcomePrompt: React.FC<TourWelcomePromptProps> = ({
  customColors,
  isDark,
  isRtl,
  onStart,
  onOpenGuide,
  onDismiss,
}) => {
  const accent = customColors?.primaryAccent || '#00A0FF';
  const cardBg = customColors?.cardBg || (isDark ? '#0E1C30' : '#FFFFFF');
  const cardBorder = customColors?.cardBorder || (isDark ? '#1C3252' : '#DDE7F3');
  const titleColor = customColors?.titleColor || (isDark ? '#F0F7FF' : '#0E284D');
  const mutedColor = customColors?.mutedColor || (isDark ? '#7FB5E6' : '#475E7A');

  return (
    <div
      role="dialog"
      aria-label={isRtl ? 'جولة تعريفية في CloneBox' : 'CloneBox Welcome Tour'}
      className="fixed bottom-16 md:bottom-5 end-4 z-[9980] w-[calc(100%-2rem)] max-w-sm rounded-2xl border shadow-2xl p-4 space-y-3 transition-all"
      style={{
        backgroundColor: cardBg,
        borderColor: cardBorder,
      }}
    >
      <div className="flex items-start justify-between gap-2">
        <div className="flex items-center gap-2.5 min-w-0">
          <div
            className="w-9 h-9 rounded-xl flex items-center justify-center shrink-0"
            style={{ backgroundColor: `${accent}18`, color: accent }}
          >
            <Sparkles className="w-4 h-4" />
          </div>
          <div className="min-w-0">
            <h4 className="text-sm font-extrabold truncate" style={{ color: titleColor }}>
              {isRtl ? 'مرحباً بك في CloneBox!' : 'Welcome to CloneBox!'}
            </h4>
            <p className="text-[11px]" style={{ color: mutedColor }}>
              {isRtl
                ? 'هل تحب جولة سريعة وبسيطة تشرح لك فكرة البرنامج؟'
                : 'Want a simple walkthrough of how everything works?'}
            </p>
          </div>
        </div>

        <button
          type="button"
          onClick={onDismiss}
          aria-label={isRtl ? 'إغلاق' : 'Close'}
          className="p-1 rounded-lg hover:bg-slate-500/10 transition-colors"
          style={{ color: mutedColor }}
        >
          <X className="w-4 h-4" />
        </button>
      </div>

      <p className="text-xs leading-relaxed" style={{ color: mutedColor }}>
        {isRtl
          ? 'نشرح لك بلغة واضحة كيف تحفظ برامجك وبيئات التطوير (مثل Flutter والأندرويد)، وتنقلها لقرص آخر أو لجهاز جديد بدون تعقيد.'
          : 'Learn in plain language how to package apps & dev stacks (like Flutter + Android), move drives, and restore safely.'}
      </p>

      <div className="grid grid-cols-2 gap-2">
        <button
          type="button"
          onClick={() => onStart('quick')}
          className="flex items-center justify-center gap-1.5 px-3 py-2 rounded-xl text-xs font-bold text-white shadow-sm hover:opacity-90 transition-opacity"
          style={{ backgroundColor: accent }}
        >
          <Zap className="w-3.5 h-3.5" />
          <span>{isRtl ? 'جولة سريعة (5)' : 'Quick Tour (5)'}</span>
        </button>

        <button
          type="button"
          onClick={() => onStart('full')}
          className="flex items-center justify-center gap-1.5 px-3 py-2 rounded-xl text-xs font-bold border border-slate-500/20 hover:bg-slate-500/10 transition-colors"
          style={{ color: titleColor }}
        >
          <Compass className="w-3.5 h-3.5" style={{ color: accent }} />
          <span>{isRtl ? 'الجولة الكاملة (8)' : 'Full Tour (8)'}</span>
        </button>
      </div>

      <div className="flex items-center justify-between pt-1 border-t border-slate-500/10">
        <button
          type="button"
          onClick={onOpenGuide}
          className="inline-flex items-center gap-1.5 text-[11px] font-bold hover:underline"
          style={{ color: accent }}
        >
          <BookOpen className="w-3.5 h-3.5" />
          <span>{isRtl ? 'افتح الشرح المبسط الكامل' : 'Open Simple Guide'}</span>
        </button>

        <button
          type="button"
          onClick={onDismiss}
          className="text-[11px] font-semibold hover:underline"
          style={{ color: mutedColor }}
        >
          {isRtl ? 'لا شكراً' : 'No thanks'}
        </button>
      </div>
    </div>
  );
};
