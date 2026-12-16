import React from 'react';
import { cn } from './cn';

export interface ProgressBarProps {
  value: number;
  label?: string;
  showPercent?: boolean;
  variant?: 'primary' | 'success' | 'warning' | 'danger';
  size?: 'sm' | 'md' | 'lg';
  animated?: boolean;
  className?: string;
}

export const ProgressBar: React.FC<ProgressBarProps> = ({
  value,
  label,
  showPercent = true,
  variant = 'primary',
  size = 'md',
  animated = false,
  className,
}) => {
  const clamped = Math.max(0, Math.min(100, Number.isFinite(value) ? value : 0));

  const trackHeights = {
    sm: 'h-1.5',
    md: 'h-2.5',
    lg: 'h-3.5',
  };

  const fillColors = {
    primary: 'bg-[var(--color-primary,#00A0FF)]',
    success: 'bg-emerald-500',
    warning: 'bg-amber-500',
    danger: 'bg-rose-500',
  };

  return (
    <div className={cn('w-full space-y-1.5', className)}>
      {(label || showPercent) && (
        <div className="flex items-center justify-between gap-2 text-xs">
          {label ? (
            <span className="font-medium text-[var(--color-title,#0E284D)] truncate">
              {label}
            </span>
          ) : (
            <span />
          )}
          {showPercent && (
            <bdi
              dir="ltr"
              className="font-bold tabular-nums [unicode-bidi:isolate] text-[var(--color-muted,#475E7A)] shrink-0"
            >
              {Math.round(clamped)}%
            </bdi>
          )}
        </div>
      )}
      <div
        role="progressbar"
        aria-valuenow={Math.round(clamped)}
        aria-valuemin={0}
        aria-valuemax={100}
        className={cn(
          'w-full rounded-full overflow-hidden bg-slate-200/80 dark:bg-slate-800/90',
          trackHeights[size]
        )}
      >
        <div
          className={cn(
            'h-full rounded-full transition-all duration-300 ease-out',
            fillColors[variant],
            animated && 'animate-pulse'
          )}
          style={{ width: `${clamped}%` }}
        />
      </div>
    </div>
  );
};
