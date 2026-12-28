import React, { useEffect, useState } from 'react';
import { QueryClientProvider } from '@tanstack/react-query';
import { RouterProvider } from '@tanstack/react-router';
import { Globe, Moon, Sun } from 'lucide-react';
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
import { Badge, Button, ToastContainer } from '@/shared/ui';
import { RestoreWizardView } from '@/features/restore';
import type { SfxBootstrapInfo } from '@/types/clonebox';

function getWindowSfxBootstrap(): SfxBootstrapInfo | null {
  if (typeof window === 'undefined') return null;
  const raw = (window as unknown as { __CLONEBOX_SFX_BOOTSTRAP__?: SfxBootstrapInfo })
    .__CLONEBOX_SFX_BOOTSTRAP__;
  if (raw && typeof raw.packagePath === 'string' && raw.packagePath.trim().length > 0) {
    return raw;
  }
  return null;
}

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

function DesktopRuntimeBridge({ isSfxInstaller }: { isSfxInstaller: boolean }) {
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
        .getUacResumeState()
        .then((resume) => {
          if (resume) {
            useJobStore.getState().setPendingUacResume(resume);
            if (!isSfxInstaller && typeof resume.route === 'string' && resume.route.startsWith('/')) {
              void router.navigate({ to: resume.route });
            }
            if (typeof resume.scrollTop === 'number' && resume.scrollTop > 0) {
              const targetScroll = resume.scrollTop;
              window.setTimeout(() => {
                const el = document.getElementById('clonebox-main-scroll');
                if (el) el.scrollTop = targetScroll;
              }, 350);
            }
          }
          if (!isSfxInstaller && !resume?.restoreWizard) {
            return cloneboxApi.getPendingOpenPackage().then((pkgPath) => {
              if (pkgPath) {
                useJobStore.getState().setPendingPackagePath(pkgPath);
                void router.navigate({ to: '/restore' });
              }
            });
          }
          return undefined;
        })
        .catch(() => {
          if (!isSfxInstaller) {
            void cloneboxApi
              .getPendingOpenPackage()
              .then((pkgPath) => {
                if (pkgPath) {
                  useJobStore.getState().setPendingPackagePath(pkgPath);
                  void router.navigate({ to: '/restore' });
                }
              })
              .catch(() => {});
          }
        });

      void cloneboxApi
        .onJobProgress((evt) => {
          useJobStore.getState().updateJobProgress(evt);
        })
        .then((unsub) => {
          unlistenProgress = unsub;
        });

      if (!isSfxInstaller) {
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
    }

    return () => {
      window.removeEventListener('dragstart', handleDragStart);
      window.removeEventListener('contextmenu', handleContextMenu);
      unlistenProgress?.();
      unlistenOpenPackage?.();
      unlistenNavigate?.();
    };
  }, [isSfxInstaller]);

  return null;
}

const SfxInstallerFrame: React.FC<{ bootstrap: SfxBootstrapInfo }> = ({ bootstrap }) => {
  const language = useUIStore((s) => s.language);
  const setLanguage = useUIStore((s) => s.setLanguage);
  const theme = useUIStore((s) => s.theme);
  const setTheme = useUIStore((s) => s.setTheme);
  const dark = isDarkTheme(theme);

  return (
    <div
      dir={language === 'ar' ? 'rtl' : 'ltr'}
      className="h-screen w-full max-w-full overflow-hidden bg-[var(--background,#F3F7FC)] text-[var(--foreground,#0E284D)] flex flex-col"
    >
      <header className="z-30 shrink-0 border-b border-[var(--surface-border,#DDE7F3)] bg-[var(--surface-card,#FFFFFF)]/95 backdrop-blur-md px-4 sm:px-6 py-3">
        <div className="max-w-5xl mx-auto flex flex-wrap items-center justify-between gap-3">
          <div className="flex items-center gap-2.5 min-w-0">
            <div className="w-9 h-9 rounded-xl flex items-center justify-center p-0.5 bg-[#00A0FF]/10 border border-[#00A0FF]/25 shrink-0">
              <img
                src="/logo.png"
                alt="CloneBox"
                draggable={false}
                className="w-full h-full object-contain"
              />
            </div>
            <div className="min-w-0">
              <div className="flex items-center gap-2">
                <span className="text-sm font-black tracking-tight text-[var(--color-title,#0E284D)]">
                  CloneBox Setup
                </span>
                <Badge variant="primary" className="text-[10px]">
                  {language === 'ar' ? 'مثبّت مستقل' : 'Standalone Installer'}
                </Badge>
              </div>
              {bootstrap.packageName && (
                <p className="text-[11px] text-[var(--color-muted,#475E7A)] truncate">
                  {bootstrap.packageName}
                </p>
              )}
            </div>
          </div>

          <div className="flex items-center gap-2">
            <Button
              size="sm"
              variant="outline"
              onClick={() => setLanguage(language === 'ar' ? 'en' : 'ar')}
            >
              <Globe className="w-3.5 h-3.5" />
              <span>{language === 'ar' ? 'EN' : 'عربي'}</span>
            </Button>
            <Button
              size="sm"
              variant="outline"
              aria-label="Toggle theme"
              onClick={() => setTheme(dark ? 'light' : 'dark')}
            >
              {dark ? <Sun className="w-3.5 h-3.5" /> : <Moon className="w-3.5 h-3.5" />}
            </Button>
          </div>
        </div>
      </header>

      <div
        id="clonebox-sfx-scroll"
        className="flex-1 min-h-0 overflow-y-auto overflow-x-hidden"
      >
        <main className="w-full max-w-5xl mx-auto p-4 sm:p-6 pb-10">
          <RestoreWizardView standaloneSfxBootstrap={bootstrap} />
        </main>
      </div>
    </div>
  );
};

function UpdateCheckerBridge({ isSfxInstaller }: { isSfxInstaller: boolean }) {
  useEffect(() => {
    if (isSfxInstaller || !isTauriRuntime()) return;
    if (typeof cloneboxApi.onUpdateDownloadProgress !== 'function') return;
    let active = true;
    let unlisten: (() => void) | null = null;
    void cloneboxApi
      .onUpdateDownloadProgress((evt) => {
        if (!active) return;
        useJobStore.getState().setUpdateDownloadProgress(evt);
      })
      .then((fn) => {
        unlisten = fn;
      })
      .catch(() => {});
    return () => {
      active = false;
      if (unlisten) unlisten();
    };
  }, [isSfxInstaller]);

  useEffect(() => {
    if (isSfxInstaller || !isTauriRuntime()) return;
    if (typeof cloneboxApi.checkForUpdates !== 'function') return;

    let cancelled = false;
    let startupTimer: number | null = null;
    let intervalTimer: number | null = null;

    const runCheck = async (enableNotifications: boolean, skippedVersion?: string) => {
      if (cancelled) return;
      try {
        const res = await cloneboxApi.checkForUpdates();
        if (cancelled || !res) return;
        if (
          res.updateAvailable &&
          res.latestVersion &&
          res.latestVersion !== skippedVersion
        ) {
          const store = useJobStore.getState();
          const alreadyKnown =
            store.availableUpdate?.latestVersion === res.latestVersion;
          store.setAvailableUpdate(res);
          if (!alreadyKnown) {
            const isAr = useUIStore.getState().language === 'ar';
            const title = isAr
              ? `تحديث جديد متوفر: v${res.latestVersion}`
              : `Update available: v${res.latestVersion}`;
            const body = res.releaseName || res.releaseUrl;
            store.addToast({
              title,
              description: body,
              variant: 'info',
              route: '/settings',
            });
            if (enableNotifications) {
              void cloneboxApi
                .sendDesktopNotification({ title, body, route: '/settings' })
                .catch(() => {});
            }
          }
        }
      } catch {
        // Silent background check; ignore offline errors
      }
    };

    void cloneboxApi
      .getAppSettings()
      .then((settings) => {
        if (cancelled) return;
        const enabled = settings?.autoCheckUpdates !== false;
        if (!enabled) return;
        const mins = Math.max(5, Number(settings?.updateCheckIntervalMinutes) || 30);
        const notify = settings?.enableNotifications !== false;
        const skipped = settings?.skippedUpdateVersion;
        startupTimer = window.setTimeout(() => {
          void runCheck(notify, skipped);
        }, 4000);
        intervalTimer = window.setInterval(() => {
          void runCheck(notify, skipped);
        }, mins * 60_000);
      })
      .catch(() => {});

    return () => {
      cancelled = true;
      if (startupTimer !== null) window.clearTimeout(startupTimer);
      if (intervalTimer !== null) window.clearInterval(intervalTimer);
    };
  }, [isSfxInstaller]);

  // Auto-launch queued update installer as soon as active pack/restore/move/purge job finishes
  const pendingUpdateInstallerPath = useJobStore((s) => s.pendingUpdateInstallerPath);
  const activeJob = useJobStore((s) => s.activeJob);
  const packInProgress = useJobStore((s) => Boolean(s.packSession?.inProgress));
  const restoreInProgress = useJobStore((s) => Boolean(s.restoreSession?.inProgress));

  useEffect(() => {
    if (isSfxInstaller || !pendingUpdateInstallerPath) return;
    const busy =
      packInProgress ||
      restoreInProgress ||
      Boolean(activeJob && !activeJob.done && !activeJob.cancelled && !activeJob.error);
    if (busy) return;

    const filePath = pendingUpdateInstallerPath;
    const store = useJobStore.getState();
    store.setPendingUpdateInstallerPath(null);
    const isAr = useUIStore.getState().language === 'ar';
    store.addToast({
      title: isAr ? 'انتهت العملية — جاري تثبيت التحديث' : 'Task Finished — Installing Update',
      description: isAr
        ? 'سيتم إغلاق CloneBox وتشغيل ملف التثبيت تلقائياً.'
        : 'CloneBox will close and launch the installer automatically.',
      variant: 'info',
    });

    const timer = window.setTimeout(() => {
      void cloneboxApi.launchUpdateInstallerAndExit({ filePath }).catch((err) => {
        useJobStore.getState().addToast({
          title: isAr ? 'تعذر تشغيل المثبّت' : 'Failed to Launch Installer',
          description: err instanceof Error ? err.message : String(err),
          variant: 'danger',
        });
      });
    }, 600);

    return () => window.clearTimeout(timer);
  }, [isSfxInstaller, pendingUpdateInstallerPath, activeJob, packInProgress, restoreInProgress]);

  return null;
}

export const App: React.FC = () => {
  const [queryClient] = useState(() => getAppQueryClient());
  const [sfxBootstrap, setSfxBootstrap] = useState<SfxBootstrapInfo | null>(() =>
    getWindowSfxBootstrap()
  );

  useEffect(() => {
    if (sfxBootstrap || !isTauriRuntime()) return;
    void cloneboxApi
      .getSfxBootstrapInfo()
      .then((info) => {
        if (info?.packagePath) {
          setSfxBootstrap(info);
        }
      })
      .catch(() => {});
  }, [sfxBootstrap]);

  return (
    <QueryClientProvider client={queryClient}>
      <ThemeLocaleSync />
      <DesktopRuntimeBridge isSfxInstaller={Boolean(sfxBootstrap)} />
      <UpdateCheckerBridge isSfxInstaller={Boolean(sfxBootstrap)} />
      {sfxBootstrap ? (
        <SfxInstallerFrame bootstrap={sfxBootstrap} />
      ) : (
        <RouterProvider router={router} />
      )}
      <ToastContainer />
    </QueryClientProvider>
  );
};

export default App;
