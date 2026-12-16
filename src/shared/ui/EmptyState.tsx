import React from 'react';
import type { LucideIcon } from 'lucide-react';
import { cn } from './cn';

export interface EmptyStateProps {
  icon: LucideIcon;
  title: string;
  description?: string;
  action?: React.ReactNode;
  className?: string;
}

export const EmptyState: React.FC<EmptyStateProps> = ({
  icon: Icon,
  title,
  description,
  action,
  className,
}) => {
  return (
    <div
      className={cn(
        'rounded-2xl border border-dashed border-[var(--surface-border,#DDE7F3)] bg-[var(--surface-card,#FFFFFF)]/60 p-8 sm:p-10 flex flex-col items-center justify-center text-center gap-3',
        className
      )}
    >
      <div className="w-12 h-12 rounded-2xl bg-[#00A0FF]/10 border border-[#00A0FF]/25 flex items-center justify-center text-[var(--color-primary,#00A0FF)]">
        <Icon className="w-6 h-6" />
      </div>
      <div className="space-y-1 max-w-md">
        <h3 className="text-sm font-bold text-[var(--color-title,#0E284D)]">{title}</h3>
        {description && (
          <p className="text-xs text-[var(--color-muted,#475E7A)] leading-relaxed">
            {description}
          </p>
        )}
      </div>
      {action && <div className="pt-1">{action}</div>}
    </div>
  );
};
