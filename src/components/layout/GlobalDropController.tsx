import React, { useEffect, useRef, useState } from 'react';
import { useQueryClient, type QueryClient } from '@tanstack/react-query';
import { useNavigate, useRouterState } from '@tanstack/react-router';
import { getCurrentWebviewWindow } from '@tauri-apps/api/webviewWindow';
import { Loader2, UploadCloud } from 'lucide-react';
import { cloneboxApi, isTauriRuntime } from '@/core/ipc/cloneboxApi';
import { useJobStore } from '@/core/store/useJobStore';
import { useUIStore, type SupportedLanguage } from '@/core/store/useUIStore';
import { INSTALLED_APPS_QUERY_KEY } from '@/features/explorer/utils';
import type { DroppedPathClassification } from '@/types/clonebox';

export interface HandleDroppedPathsParams {
  paths: string[];
  pathname: string;
  queryClient: QueryClient;
  navigate: (opts: { to: string }) => void | Promise<void>;
  language?: SupportedLanguage;
}

export interface HandleDroppedPathsResult {
  handled: boolean;
  classified: DroppedPathClassification[];
  registeredVaultDirs: string[];
  addedAppIds: string[];
  openedPackagePath: string | null;
}

function uniqueNonEmpty(items: Array<string | undefined | null>): string[] {
  const seen = new Set<string>();
  const out: string[] = [];
  for (const raw of items) {
    const clean = typeof raw === 'string' ? raw.trim() : '';
    if (!clean) continue;
    const key = clean.replace(/\//g, '\\').replace(/\\+$/, '').toLowerCase();
    if (!seen.has(key)) {
      seen.add(key);
      out.push(clean);
    }
  }
  return out;
}

/**
 * Classifies dropped filesystem paths via Rust (path-only, zero file copying),
 * persists discovered apps/vault folders, and routes to the right screen.
 */
export async function handleDroppedPaths({
  paths,
  pathname,
  queryClient,
  navigate,
  language,
}: HandleDroppedPathsParams): Promise<HandleDroppedPathsResult> {
  const lang = language ?? useUIStore.getState().language;
  const isAr = lang === 'ar';
  const store = useJobStore.getState();

  const cleanPaths = uniqueNonEmpty(paths);
  if (cleanPaths.length === 0) {
    return {
      handled: false,
      classified: [],
      registeredVaultDirs: [],
      addedAppIds: [],
      openedPackagePath: null,
    };
  }

  let classified: DroppedPathClassification[] = [];
  try {
    classified = await cloneboxApi.classifyDroppedPaths({ paths: cleanPaths });
  } catch (err) {
    store.addToast({
      title: isAr ? 'تعذر فحص المسار المُسقَط' : 'Failed to inspect dropped path',
      description: err instanceof Error ? err.message : String(err),
      variant: 'danger',
    });
    return {
      handled: false,
      classified: [],
      registeredVaultDirs: [],
      addedAppIds: [],
      openedPackagePath: null,
    };
  }

  const pkgItems = classified.filter(
    (c) => c.kind === 'clonebox_package' || c.kind === 'clonebox_installer_folder'
  );
  const appItems = classified.filter((c) => c.kind === 'app_source');
  const extraFolders = classified.filter((c) => c.kind === 'extra_folder');
  const unsupported = classified.filter((c) => c.kind === 'unsupported');

  const registeredVaultDirs: string[] = [];
  const addedAppIds: string[] = [];
  let openedPackagePath: string | null = null;

  // 1) Handle CloneBox packages & installer folders
  if (pkgItems.length > 0) {
    if (pathname.startsWith('/vault')) {
      const dirs = uniqueNonEmpty(pkgItems.map((p) => p.vaultDirToRegister));
      for (const dirPath of dirs) {
        try {
          await cloneboxApi.registerVaultDir({ dirPath });
          registeredVaultDirs.push(dirPath);
        } catch (err) {
          store.addToast({
            title: isAr ? 'تعذر إضافة مجلد الخزنة' : 'Failed to register vault folder',
            description: err instanceof Error ? err.message : String(err),
            variant: 'danger',
          });
        }
      }
      if (registeredVaultDirs.length > 0) {
        void queryClient.invalidateQueries({ queryKey: ['clonebox-vault-packages'] });
        void queryClient.invalidateQueries({ queryKey: ['clonebox-app-settings'] });
        void queryClient.invalidateQueries({ queryKey: ['app-settings'] });
        store.addToast({
          title: isAr
            ? 'تمت إضافة الحزمة إلى الخزنة (بالمرجع بدون نسخ)'
            : 'Added package folder to Vault (by reference, no copy)',
          description: registeredVaultDirs[0],
          variant: 'success',
        });
      }
    } else {
      openedPackagePath = pkgItems[0].resolvedPath;
      store.setPendingPackagePath(openedPackagePath);
      if (!pathname.startsWith('/restore')) {
        await navigate({ to: '/restore' });
      }
      store.addToast({
        title: isAr
          ? 'تم التعرف على حزمة CloneBox وفتحها في الاستعادة'
          : 'CloneBox package detected and opened in Restore',
        description: openedPackagePath,
        variant: 'info',
      });
    }
  }

  // 2) Handle dropped apps/games (.exe or folder) — always persist in Explorer
  if (appItems.length > 0) {
    for (const item of appItems) {
      if (item.existingAppId) {
        if (!addedAppIds.includes(item.existingAppId)) {
          addedAppIds.push(item.existingAppId);
        }
        continue;
      }
      const suggested = item.probeResult?.suggestedApp;
      if (suggested) {
        try {
          const updatedApps = await cloneboxApi.addCustomApp({ app: suggested });
          queryClient.setQueryData(INSTALLED_APPS_QUERY_KEY, updatedApps);
          if (!addedAppIds.includes(suggested.id)) {
            addedAppIds.push(suggested.id);
          }
        } catch (err) {
          store.addToast({
            title: isAr ? 'تعذر حفظ البرنامج في المستكشف' : 'Failed to save app to Explorer',
            description: err instanceof Error ? err.message : String(err),
            variant: 'danger',
          });
        }
      }
    }

    if (addedAppIds.length > 0) {
      if (pathname === '/') {
        store.setPendingExplorerHighlightId(addedAppIds[0]);
        store.addToast({
          title: isAr
            ? 'تم فحص البصمة وحفظ البرنامج في المستكشف'
            : 'Footprint probed and app saved in Explorer',
          description:
            appItems[0].existingAppName ||
            appItems[0].probeResult?.suggestedApp.name ||
            appItems[0].resolvedPath,
          variant: 'success',
        });
      } else {
        store.setPendingPackDrop({
          appIds: addedAppIds,
          extraPaths: extraFolders.map((f) => f.resolvedPath),
          nonce: Date.now(),
        });
        if (!pathname.startsWith('/pack')) {
          await navigate({ to: '/pack' });
        }
        store.addToast({
          title: isAr
            ? 'تم حفظ البرنامج في المستكشف وإضافته لمعالج التغليف'
            : 'Saved to Explorer and added to Pack Wizard',
          description:
            appItems[0].existingAppName ||
            appItems[0].probeResult?.suggestedApp.name ||
            appItems[0].resolvedPath,
          variant: 'success',
        });
      }
    }
  } else if (extraFolders.length > 0 && pathname.startsWith('/pack')) {
    store.setPendingPackDrop({
      appIds: [],
      extraPaths: extraFolders.map((f) => f.resolvedPath),
      nonce: Date.now(),
    });
    store.addToast({
      title: isAr
        ? 'تمت إضافة المجلد الإضافي لمعالج التغليف'
        : 'Added extra folder to Pack Wizard',
      description: extraFolders[0].resolvedPath,
      variant: 'info',
    });
  } else if (pkgItems.length === 0 && unsupported.length > 0) {
    store.addToast({
      title: isAr ? 'مسار غير مدعوم' : 'Unsupported dropped item',
      description:
        unsupported[0].reason ||
        (isAr
          ? 'اسحب ملف .clonebox أو .exe أو مجلد برنامج/لعبة.'
          : 'Drop a .clonebox package, .exe, or app/game folder.'),
      variant: 'warning',
    });
  }

  return {
    handled:
      registeredVaultDirs.length > 0 ||
      addedAppIds.length > 0 ||
      openedPackagePath !== null ||
      (extraFolders.length > 0 && pathname.startsWith('/pack')),
    classified,
    registeredVaultDirs,
    addedAppIds,
    openedPackagePath,
  };
}

function getDropHint(pathname: string, isAr: boolean): { title: string; subtitle: string } {
  if (pathname.startsWith('/vault')) {
    return {
      title: isAr
        ? 'أفلت هنا لإضافة الحزمة إلى الخزنة'
        : 'Drop here to register package in Vault',
      subtitle: isAr
        ? 'يتم حفظ مرجع المجلد بدون نسخ الملفات • كما يمكنك إفلات .exe أو مجلد برنامج لتغليفه'
        : 'Registers folder reference with zero copying • Or drop an .exe/app folder to pack',
    };
  }
  if (pathname.startsWith('/restore')) {
    return {
      title: isAr
        ? 'أفلت حزمة .clonebox أو مجلد مثبّت أو .exe لبدء الاستعادة'
        : 'Drop a .clonebox, installer folder, or SFX .exe to restore',
      subtitle: isAr
        ? 'يتم التحقق من الترويسة فوراً دون فك الضغط مسبقاً'
        : 'Header verified immediately without extracting files first',
    };
  }
  if (pathname.startsWith('/pack')) {
    return {
      title: isAr
        ? 'أفلت برنامجاً أو لعبة (.exe أو مجلد) لإضافته للتغليف فوراً'
        : 'Drop an app or game (.exe or folder) to add to Pack Wizard',
      subtitle: isAr
        ? 'حتى أثناء تغليف حزمة أخرى سيُفتح مسار جديد بالتوازي ويُحفظ في المستكشف'
        : 'Works in parallel even during an active pack and saves to Explorer',
    };
  }
  return {
    title: isAr
      ? 'أفلت أي برنامج أو لعبة (.exe / مجلد) لحفظه وفحص بصمته'
      : 'Drop any app or game (.exe / folder) to probe and save',
    subtitle: isAr
      ? 'أو أفلت حزمة .clonebox / مجلد مثبّت لفتحها مباشرة في الاستعادة'
      : 'Or drop a .clonebox / installer folder to open directly in Restore',
  };
}

export const GlobalDropController: React.FC = () => {
  const language = useUIStore((s) => s.language);
  const isAr = language === 'ar';
  const queryClient = useQueryClient();
  const navigate = useNavigate();
  const pathname = useRouterState({
    select: (state) => state.location.pathname || '/',
  });

  const [isDraggingOver, setIsDraggingOver] = useState(false);
  const [isClassifying, setIsClassifying] = useState(false);
  const busyRef = useRef(false);
  const pathnameRef = useRef(pathname);
  pathnameRef.current = pathname;

  useEffect(() => {
    if (!isTauriRuntime()) return;
    let unlisten: (() => void) | undefined;
    let active = true;

    const attach = async () => {
      try {
        const webview = getCurrentWebviewWindow();
        if (!webview || typeof webview.onDragDropEvent !== 'function') return;
        const unsub = await webview.onDragDropEvent((event) => {
          if (!active) return;
          const payload = event.payload;
          if (payload.type === 'enter' || payload.type === 'over') {
            setIsDraggingOver(true);
          } else if (payload.type === 'leave') {
            setIsDraggingOver(false);
          } else if (payload.type === 'drop') {
            setIsDraggingOver(false);
            const droppedPaths = payload.paths ?? [];
            if (droppedPaths.length === 0 || busyRef.current) return;
            busyRef.current = true;
            setIsClassifying(true);
            void handleDroppedPaths({
              paths: droppedPaths,
              pathname: pathnameRef.current,
              queryClient,
              navigate: (opts) => navigate({ to: opts.to as '/' }),
            }).finally(() => {
              busyRef.current = false;
              if (active) setIsClassifying(false);
            });
          }
        });
        if (active) {
          unlisten = unsub;
        } else {
          unsub();
        }
      } catch {
        // Ignore if WebView drag-drop API is mocked/unavailable
      }
    };

    void attach();
    return () => {
      active = false;
      try {
        unlisten?.();
      } catch {
        // Ignore cleanup errors
      }
    };
  }, [navigate, queryClient]);

  const hint = getDropHint(pathname, isAr);

  return (
    <>
      {isDraggingOver && (
        <div
          data-testid="global-drop-overlay"
          className="pointer-events-none fixed inset-0 z-50 flex items-center justify-center bg-slate-950/35 backdrop-blur-[2px] p-6"
        >
          <div className="max-w-lg w-full rounded-3xl border-2 border-dashed border-[var(--color-primary,#00A0FF)] bg-[var(--surface-card,#FFFFFF)]/95 p-8 text-center shadow-2xl space-y-3">
            <div className="w-16 h-16 mx-auto rounded-2xl bg-[#00A0FF]/15 border border-[#00A0FF]/30 text-[var(--color-primary,#00A0FF)] flex items-center justify-center">
              <UploadCloud className="w-8 h-8" />
            </div>
            <h2 className="text-base sm:text-lg font-extrabold text-[var(--color-title,#0E284D)]">
              {hint.title}
            </h2>
            <p className="text-xs text-[var(--color-muted,#475E7A)] leading-relaxed">
              {hint.subtitle}
            </p>
          </div>
        </div>
      )}

      {isClassifying && (
        <div
          data-testid="global-drop-classifying"
          className="fixed bottom-4 end-4 z-50 flex items-center gap-2 rounded-2xl border border-[var(--color-primary,#00A0FF)]/40 bg-[var(--surface-card,#FFFFFF)]/95 px-4 py-2.5 shadow-xl text-xs font-bold text-[var(--color-title,#0E284D)]"
        >
          <Loader2 className="w-4 h-4 animate-spin text-[var(--color-primary,#00A0FF)]" />
          <span>{isAr ? 'جاري فحص المسار المُسقَط...' : 'Inspecting dropped path...'}</span>
        </div>
      )}
    </>
  );
};
