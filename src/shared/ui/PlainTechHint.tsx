import React, { useState } from 'react';
import { ChevronDown, ChevronUp, Code2, Lightbulb } from 'lucide-react';
import { cn } from './cn';

export interface PlainTechHintProps {
  /** Friendly everyday explanation for non-technical users. */
  plain: string;
  /** Optional technical explanation for developers / AI assistants. */
  tech?: string;
  isRtl: boolean;
  className?: string;
}

/**
 * Dual-layer helper banner: always displays an everyday plain-language tip,
 * and offers a collapsible technical note for developers or AI troubleshooting.
 */
export const PlainTechHint: React.FC<PlainTechHintProps> = ({
  plain,
  tech,
  isRtl,
  className,
}) => {
  const [showTech, setShowTech] = useState(false);

  return (
    <div
      className={cn(
        'rounded-xl border border-[#00A0FF]/20 bg-[#00A0FF]/[0.05] px-3.5 py-2.5 space-y-2',
        className
      )}
    >
      <div className="flex items-start gap-2.5">
        <Lightbulb className="w-4 h-4 text-[var(--color-primary,#00A0FF)] shrink-0 mt-0.5" />
        <div className="min-w-0 flex-1 space-y-1.5">
          <p className="text-xs leading-relaxed text-[var(--color-text,#14315B)] dark:text-slate-200">
            <span className="font-bold text-[var(--color-title,#0E284D)] dark:text-white">
              {isRtl ? 'ببساطة: ' : 'In plain terms: '}
            </span>
            {plain}
          </p>

          {tech && (
            <div>
              <button
                type="button"
                aria-expanded={showTech}
                onClick={() => setShowTech((v) => !v)}
                className="inline-flex items-center gap-1 text-[11px] font-bold text-[var(--color-primary,#00A0FF)] hover:underline focus:outline-none"
              >
                <Code2 className="w-3.5 h-3.5" />
                <span>
                  {isRtl
                    ? showTech
                      ? 'إخفاء التفاصيل التقنية'
                      : 'تفاصيل تقنية (للمطورين والذكاء الاصطناعي)'
                    : showTech
                      ? 'Hide technical details'
                      : 'Technical details (for devs & AI)'}
                </span>
                {showTech ? (
                  <ChevronUp className="w-3 h-3" />
                ) : (
                  <ChevronDown className="w-3 h-3" />
                )}
              </button>

              {showTech && (
                <p className="mt-1.5 rounded-lg border border-[var(--surface-border,#DDE7F3)] bg-[var(--surface,#FFFFFF)]/80 dark:bg-slate-900/70 px-2.5 py-2 text-[11px] font-mono leading-relaxed text-[var(--color-muted,#475E7A)] selectable-text">
                  {tech}
                </p>
              )}
            </div>
          )}
        </div>
      </div>
    </div>
  );
};
