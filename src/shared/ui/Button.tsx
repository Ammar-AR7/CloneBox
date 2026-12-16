import React from 'react';
import { cn } from './cn';

export interface ButtonProps extends React.ButtonHTMLAttributes<HTMLButtonElement> {
  variant?: 'primary' | 'secondary' | 'outline' | 'ghost' | 'danger';
  size?: 'sm' | 'md' | 'lg';
  loading?: boolean;
}

export const Button = React.forwardRef<HTMLButtonElement, ButtonProps>(
  (
    {
      children,
      className,
      variant = 'primary',
      size = 'md',
      loading = false,
      disabled,
      type = 'button',
      style,
      ...props
    },
    ref
  ) => {
    const baseStyles =
      'inline-flex items-center justify-center gap-2 font-semibold rounded-xl transition-all duration-150 focus:outline-none focus:ring-2 focus:ring-[#00A0FF]/40 disabled:opacity-50 disabled:cursor-not-allowed active:scale-[0.98] shrink-0 whitespace-nowrap';

    const variants = {
      primary:
        'bg-[var(--color-primary,#00A0FF)] hover:opacity-90 text-[var(--color-primary-foreground,#FFFFFF)] shadow-sm',
      secondary:
        'bg-slate-100 hover:bg-slate-200 text-slate-900 dark:bg-slate-800 dark:hover:bg-slate-700 dark:text-slate-100 border border-[var(--surface-border,#DDE7F3)]',
      outline:
        'border border-[var(--surface-border,#DDE7F3)] text-[var(--color-title,#0E284D)] hover:bg-slate-100/70 dark:hover:bg-slate-800/60 bg-transparent',
      ghost:
        'text-[var(--color-muted,#475E7A)] hover:text-[var(--color-title,#0E284D)] hover:bg-slate-100/70 dark:hover:bg-slate-800/50',
      danger: 'bg-rose-600 hover:bg-rose-500 text-white shadow-sm',
    };

    const sizes = {
      sm: 'px-3 py-1.5 text-xs',
      md: 'px-4 py-2 text-sm',
      lg: 'px-5 py-2.5 text-base',
    };

    return (
      <button
        ref={ref}
        type={type}
        disabled={disabled || loading}
        className={cn(baseStyles, variants[variant], sizes[size], className)}
        style={style}
        {...props}
      >
        {loading && (
          <span className="w-3.5 h-3.5 rounded-full border-2 border-current border-t-transparent animate-spin shrink-0" />
        )}
        {children}
      </button>
    );
  }
);

Button.displayName = 'Button';
