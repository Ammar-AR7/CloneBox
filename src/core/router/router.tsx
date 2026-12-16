import { Suspense } from 'react';
import {
  createHashHistory,
  createRootRoute,
  createRoute,
  createRouter,
  Outlet,
  type ErrorComponentProps,
} from '@tanstack/react-router';
import { AppShell } from '@/components/layout/AppShell';
import ExplorerPage from '@/features/explorer';
import PackPage from '@/features/pack';
import RestorePage from '@/features/restore';
import VaultPage from '@/features/vault';
import MoverPage from '@/features/mover';
import SettingsPage from '@/features/settings';

function RouteContentFallback() {
  return (
    <div className="min-h-[50vh] flex items-center justify-center">
      <div className="w-7 h-7 rounded-full border-2 border-[#00A0FF] border-t-transparent animate-spin" />
    </div>
  );
}

function RouterErrorFallback({ error, reset }: ErrorComponentProps) {
  console.error('[RouterErrorFallback]', error);
  return (
    <div className="min-h-[60vh] flex items-center justify-center p-6">
      <div className="max-w-sm w-full rounded-2xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--surface-card,#FFFFFF)] p-6 text-center space-y-3 shadow-lg">
        <h2 className="text-base font-bold text-[var(--color-title,#0E284D)]">
          تعذر عرض هذه الصفحة
        </h2>
        <p className="text-xs text-[var(--color-muted,#475E7A)]">
          {error instanceof Error ? error.message : 'Unexpected route error'}
        </p>
        <button
          type="button"
          onClick={() => (typeof reset === 'function' ? reset() : window.location.reload())}
          className="px-4 py-2 rounded-xl text-xs font-bold bg-[#00A0FF] text-white hover:opacity-90 transition-opacity"
        >
          إعادة المحاولة
        </button>
      </div>
    </div>
  );
}

function RouterNotFoundFallback() {
  return (
    <div className="min-h-[60vh] flex items-center justify-center p-6">
      <div className="max-w-sm w-full rounded-2xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--surface-card,#FFFFFF)] p-6 text-center space-y-3 shadow-lg">
        <h2 className="text-base font-bold text-[var(--color-title,#0E284D)]">
          الصفحة غير موجودة
        </h2>
        <a
          href="#/"
          className="inline-block px-4 py-2 rounded-xl text-xs font-bold bg-[#00A0FF] text-white hover:opacity-90 transition-opacity"
        >
          العودة للمستكشف
        </a>
      </div>
    </div>
  );
}

const rootRoute = createRootRoute({
  component: function RootLayout() {
    return (
      <AppShell>
        <Suspense fallback={<RouteContentFallback />}>
          <Outlet />
        </Suspense>
      </AppShell>
    );
  },
});

const explorerRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: '/',
  component: ExplorerPage,
});

const packRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: '/pack',
  component: PackPage,
});

const restoreRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: '/restore',
  component: RestorePage,
});

const vaultRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: '/vault',
  component: VaultPage,
});

const moverRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: '/mover',
  component: MoverPage,
});

const settingsRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: '/settings',
  component: SettingsPage,
});

export const routeTree = rootRoute.addChildren([
  explorerRoute,
  packRoute,
  restoreRoute,
  vaultRoute,
  moverRoute,
  settingsRoute,
]);

// Hash history guarantees static Tauri `dist/` asset loading without server-side rewrites
const hashHistory = createHashHistory();

export const router = createRouter({
  routeTree,
  history: hashHistory,
  defaultPreload: 'intent',
  defaultErrorComponent: RouterErrorFallback,
  defaultNotFoundComponent: RouterNotFoundFallback,
});

declare module '@tanstack/react-router' {
  interface Register {
    router: typeof router;
  }
}
