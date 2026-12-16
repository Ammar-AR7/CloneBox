import React, { useEffect } from 'react';
import { useNavigate } from '@tanstack/react-router';
import { AlertTriangle, CheckCircle2, Info, X, XCircle } from 'lucide-react';
import { useJobStore, type ToastItem, type ToastVariant } from '@/core/store/useJobStore';
import { useUIStore, isDarkTheme } from '@/core/store/useUIStore';

const TOAST_ICONS: Record<ToastVariant, React.ReactNode> = {
  info: <Info className="w-4 h-4 text-[var(--color-primary,#00A0FF)]" />,
  success: <CheckCircle2 className="w-4 h-4 text-emerald-500" />,
  warning: <AlertTriangle className="w-4 h-4 text-amber-500" />,
  danger: <XCircle className="w-4 h-4 text-rose-500" />,
};

function ToastBanner({ toast }: { toast: ToastItem }) {
  const dismissToast = useJobStore((s) => s.dismissToast);
  const navigate = useNavigate();

  useEffect(() => {
    const duration = toast.durationMs ?? 5000;
    const timer = setTimeout(() => {
      dismissToast(toast.id);
    }, duration);
    return () => clearTimeout(timer);
  }, [toast.id, toast.durationMs, dismissToast]);

  const handleNavigate = () => {
    dismissToast(toast.id);
    if (toast.route) {
      void navigate({ to: toast.route });
    }
  };

  return (
    <div
      role="status"
      className="rounded-2xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--surface-card,#FFFFFF)] p-3.5 shadow-xl flex items-start gap-3 transition-all"
    >
      <div className="w-8 h-8 rounded-xl bg-[#00A0FF]/10 border border-[#00A0FF]/20 flex items-center justify-center shrink-0">
        {TOAST_ICONS[toast.variant]}
      </div>
      <div
        onClick={toast.route ? handleNavigate : undefined}
        className={`flex-1 min-w-0 ${toast.route ? 'cursor-pointer' : ''}`}
      >
        <p className="text-xs font-bold text-[var(--color-title,#0E284D)] truncate">
          {toast.title}
        </p>
        {toast.description && (
          <p className="text-[11px] text-[var(--color-muted,#475E7A)] mt-0.5 leading-relaxed line-clamp-2">
            {toast.description}
          </p>
        )}
      </div>
      <button
        type="button"
        onClick={() => dismissToast(toast.id)}
        aria-label="Dismiss notification"
        className="p-1 rounded-lg text-[var(--color-muted,#475E7A)] hover:text-[var(--color-title,#0E284D)] hover:bg-slate-500/10 transition-colors shrink-0"
      >
        <X className="w-3.5 h-3.5" />
      </button>
    </div>
  );
}

export const ToastContainer: React.FC = () => {
  const toasts = useJobStore((s) => s.toasts);
  const { language, theme, customColors } = useUIStore();
  const isRtl = language === 'ar';
  const isDark = isDarkTheme(theme, customColors?.canvasBg);

  if (toasts.length === 0) return null;

  return (
    <div
      dir={isRtl ? 'rtl' : 'ltr'}
      data-theme={isDark ? 'dark' : 'light'}
      className={`fixed top-20 z-[100] w-80 max-w-[calc(100vw-2rem)] flex flex-col gap-2 ${
        isRtl ? 'left-4 sm:left-6' : 'right-4 sm:right-6'
      }`}
    >
      {toasts.map((toast) => (
        <ToastBanner key={toast.id} toast={toast} />
      ))}
    </div>
  );
};
