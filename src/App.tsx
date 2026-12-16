import React, { useEffect, useState } from 'react';
import { QueryClientProvider } from '@tanstack/react-query';
import { RouterProvider } from '@tanstack/react-router';
import { getAppQueryClient } from '@/core/query/queryClient';
import { router } from '@/core/router/router';
import {
  useUIStore,
  isDarkTheme,
  ensureSmartPaletteContrast,
  getAccessibleTextOnBg,
} from '@/core/store/useUIStore';
import { useJobStore } from '@/core/store/useJobStore';
import { cloneboxApi, isTauriRuntime } from '@/core/ipc/cloneboxApi';
import { ToastContainer } from '@/shared/ui';

function normalizeStatusHex(hex: string | undefined, fallback: string): string {
  if (!hex || typeof hex !== 'string') return fallback;
  const clean = hex.trim().replace('#', '');
  if (/^[0-9A-Fa-f]{3}$/.test(clean)) {
    return `#${clean[0]}${clean[0]}${clean[1]}${clean[1]}${clean[2]}${clean[2]}`.toUpperCase();
  }
  if (/^[0-9A-Fa-f]{6}$/.test(clean)) {
    return `#${clean}`.toUpperCase();
  }
  return fallback;
}

function ThemeLocaleSync() {
  const { theme, language, fontSize, primaryColor, fontFamily, customColors } = useUIStore();

  useEffect(() => {
    const root = document.documentElement;
    const calibratedColors = customColors ? ensureSmartPaletteContrast(customColors) : undefined;
    const isThemeDark = isDarkTheme(theme, calibratedColors?.canvasBg);

    if (isThemeDark) {
      root.classList.add('dark');
      root.classList.remove('light');
    } else {
      root.classList.add('light');
      root.classList.remove('dark');
    }

    const resolvedCanvas = normalizeStatusHex(
      calibratedColors?.canvasBg || customColors?.canvasBg,
      isThemeDark ? '#07111F' : '#F3F7FC'
    );
    root.style.backgroundColor = resolvedCanvas;
    root.style.setProperty('--background', resolvedCanvas);
    root.style.colorScheme = isThemeDark ? 'dark' : 'light';

    root.setAttribute('lang', language);
    root.setAttribute('dir', language === 'ar' ? 'rtl' : 'ltr');
    root.setAttribute('data-accent', primaryColor);
    root.setAttribute('data-font-size', fontSize.toString());
    root.style.fontSize = `${fontSize}px`;

    const activeAccent = calibratedColors?.primaryAccent || '#00A0FF';
    const accentForeground = getAccessibleTextOnBg(activeAccent);
    root.style.setProperty('--color-primary', activeAccent);
    root.style.setProperty('--color-primary-hover', activeAccent);
    root.style.setProperty('--primary-color', activeAccent);
    root.style.setProperty('--color-primary-foreground', accentForeground);

    if (calibratedColors) {
      if (calibratedColors.canvasBg) {
        root.style.setProperty('--color-canvas-bg', calibratedColors.canvasBg);
        root.style.setProperty('--background', calibratedColors.canvasBg);
      }
      if (calibratedColors.cardBg) {
        root.style.setProperty('--color-card-bg', calibratedColors.cardBg);
        root.style.setProperty('--surface-card', calibratedColors.cardBg);
      }
      if (calibratedColors.cardBorder) {
        root.style.setProperty('--color-card-border', calibratedColors.cardBorder);
        root.style.setProperty('--surface-border', calibratedColors.cardBorder);
      }
      if (calibratedColors.titleColor) {
        root.style.setProperty('--color-title', calibratedColors.titleColor);
        root.style.setProperty('--foreground', calibratedColors.titleColor);
      }
      if (calibratedColors.mutedColor) {
        root.style.setProperty('--color-muted', calibratedColors.mutedColor);
        root.style.setProperty('--muted-text', calibratedColors.mutedColor);
      }
    }

    const fontMap: Record<string, string> = {
      Cairo: "'Cairo', system-ui, -apple-system, sans-serif",
      Tajawal: "'Tajawal', system-ui, -apple-system, sans-serif",
      Almarai: "'Almarai', system-ui, -apple-system, sans-serif",
      Inter: "'Inter', system-ui, -apple-system, sans-serif",
      Roboto: "'Roboto', system-ui, -apple-system, sans-serif",
      'Plus Jakarta Sans': "'Plus Jakarta Sans', system-ui, -apple-system, sans-serif",
    };
    const selectedFont = fontMap[fontFamily] || fontMap['Cairo'];
    root.style.setProperty('--font-family', selectedFont);
    root.style.fontFamily = selectedFont;
    if (document.body) {
      document.body.style.setProperty('font-family', selectedFont, 'important');
    }
  }, [theme, language, fontSize, primaryColor, fontFamily, customColors]);

  return null;
}

function DesktopRuntimeBridge() {
  useEffect(() => {
    const handleDragStart = (e: DragEvent) => {
      const target = e.target as HTMLElement | null;
      if (!target || typeof target.closest !== 'function') return;
      const draggableContainer = target.closest('[draggable="true"]');
      if (!draggableContainer) {
        e.preventDefault();
      }
    };

    const handleContextMenu = (e: MouseEvent) => {
      const target = e.target as HTMLElement | null;
      const isEditable =
        target?.matches?.('input, textarea, [contenteditable="true"]') ||
        target?.closest?.('input, textarea, [contenteditable="true"]');
      if (!isEditable) {
        e.preventDefault();
      }
    };

    window.addEventListener('dragstart', handleDragStart);
    window.addEventListener('contextmenu', handleContextMenu);

    let unlistenProgress: (() => void) | null = null;
    let unlistenOpenPackage: (() => void) | null = null;
    let unlistenNavigate: (() => void) | null = null;

    if (isTauriRuntime()) {
      void cloneboxApi
        .getUacStatus()
        .then((res) => useJobStore.getState().setIsAdmin(Boolean(res?.isAdmin)))
        .catch(() => {});

      void cloneboxApi
        .getPendingOpenPackage()
        .then((pkgPath) => {
          if (pkgPath) {
            useJobStore.getState().setPendingPackagePath(pkgPath);
            void router.navigate({ to: '/restore' });
          }
        })
        .catch(() => {});

      void cloneboxApi
        .onJobProgress((evt) => {
          useJobStore.getState().updateJobProgress(evt);
        })
        .then((unsub) => {
          unlistenProgress = unsub;
        });

      void cloneboxApi
        .onOpenPackage((pkgPath) => {
          if (pkgPath) {
            useJobStore.getState().setPendingPackagePath(pkgPath);
            void router.navigate({ to: '/restore' });
          }
        })
        .then((unsub) => {
          unlistenOpenPackage = unsub;
        });

      void cloneboxApi
        .onNavigate((route) => {
          if (typeof route === 'string' && route.startsWith('/')) {
            void router.navigate({ to: route });
          }
        })
        .then((unsub) => {
          unlistenNavigate = unsub;
        });
    }

    return () => {
      window.removeEventListener('dragstart', handleDragStart);
      window.removeEventListener('contextmenu', handleContextMenu);
      unlistenProgress?.();
      unlistenOpenPackage?.();
      unlistenNavigate?.();
    };
  }, []);

  return null;
}

export const App: React.FC = () => {
  const [queryClient] = useState(() => getAppQueryClient());

  return (
    <QueryClientProvider client={queryClient}>
      <ThemeLocaleSync />
      <DesktopRuntimeBridge />
      <RouterProvider router={router} />
      <ToastContainer />
    </QueryClientProvider>
  );
};

export default App;
