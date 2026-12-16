import React from 'react';
import { Link, useRouterState } from '@tanstack/react-router';
import {
  Archive,
  BookOpen,
  Compass,
  FolderSync,
  HardDrive,
  Languages,
  Loader2,
  Moon,
  PackagePlus,
  PanelLeft,
  PanelLeftClose,
  Settings,
  ShieldAlert,
  ShieldCheck,
  Sun,
  X,
} from 'lucide-react';
import { useUIStore, isDarkTheme } from '@/core/store/useUIStore';
import { useJobStore } from '@/core/store/useJobStore';
import { getTranslations } from '@/core/i18n/translations';
import { cloneboxApi } from '@/core/ipc/cloneboxApi';
import { TourContainer, useTourStore } from '@/features/tour';

interface NavItem {
  to: '/' | '/pack' | '/restore' | '/vault' | '/mover' | '/settings';
  label: string;
  icon: React.ComponentType<{ className?: string }>;
}

export const AppShell: React.FC<{ children: React.ReactNode }> = ({ children }) => {
  const {
    theme,
    language,
    customColors,
    sidebarCollapsed,
    toggleTheme,
    toggleLanguage,
    toggleSidebarCollapsed,
  } = useUIStore();

  const { activeJob, isAdmin, addToast } = useJobStore();
  const openGuideModal = useTourStore((s) => s.openGuideModal);
  const isRtl = language === 'ar';
  const isDark = isDarkTheme(theme, customColors?.canvasBg);
  const t = getTranslations(language);

  const pathname = useRouterState({
    select: (state) => state.location.pathname || '/',
  });

  const navItems: NavItem[] = [
    { to: '/', label: t.nav.explorer, icon: Compass },
    { to: '/pack', label: t.nav.pack, icon: PackagePlus },
    { to: '/restore', label: t.nav.restore, icon: FolderSync },
    { to: '/vault', label: t.nav.vault, icon: Archive },
    { to: '/mover', label: t.nav.mover, icon: HardDrive },
    { to: '/settings', label: t.nav.settings, icon: Settings },
  ];

  const isRouteActive = (to: string) => {
    if (to === '/') return pathname === '/';
    return pathname === to || pathname.startsWith(`${to}/`);
  };

  const activeNav = navItems.find((item) => isRouteActive(item.to)) ?? navItems[0];
  const ActiveIcon = activeNav.icon;
  const accent = customColors?.primaryAccent || '#00A0FF';

  const handleElevate = async () => {
    try {
      await cloneboxApi.restartAsAdmin({ args: [] });
    } catch (err) {
      addToast({
        title: t.common.error,
        description: err instanceof Error ? err.message : String(err),
        variant: 'warning',
      });
    }
  };

  const handleCancelActiveJob = async () => {
    if (!activeJob) return;
    try {
      await cloneboxApi.cancelJob({ jobId: activeJob.jobId });
    } catch (err) {
      addToast({
        title: t.common.error,
        description: err instanceof Error ? err.message : String(err),
        variant: 'danger',
      });
    }
  };

  return (
    <div
      dir={isRtl ? 'rtl' : 'ltr'}
      className="h-screen w-full max-w-full flex flex-col overflow-hidden transition-colors duration-150"
      style={{
        backgroundColor: customColors?.canvasBg || (isDark ? '#07111F' : '#F3F7FC'),
        color: customColors?.titleColor || (isDark ? '#F0F7FF' : '#0E284D'),
      }}
    >
      {/* Fixed Topbar */}
      <header
        className="z-40 h-14 sm:h-16 w-full shrink-0 border-b backdrop-blur-md px-3 sm:px-5 flex items-center justify-between gap-2 transition-colors duration-150"
        style={{
          borderColor: customColors?.cardBorder || (isDark ? '#1C3252' : '#DDE7F3'),
          backgroundColor: customColors?.cardBg
            ? `${customColors.cardBg}F2`
            : isDark
              ? 'rgba(14, 28, 48, 0.94)'
              : 'rgba(255, 255, 255, 0.94)',
        }}
      >
        {/* Start: Logo + Page Indicator */}
        <div className="flex items-center gap-2 sm:gap-3 min-w-0 flex-1">
          <Link
            to="/"
            draggable={false}
            className="flex items-center gap-2 min-w-0 shrink-0 select-none"
          >
            <div className="w-8 h-8 rounded-xl flex items-center justify-center p-0.5 bg-[#00A0FF]/10 border border-[#00A0FF]/25 shrink-0">
              <img
                src="/logo.png"
                alt="CloneBox"
                draggable={false}
                className="w-full h-full object-contain"
              />
            </div>
            <span className="text-sm sm:text-base font-black tracking-tight truncate">
              {t.brandName}
            </span>
          </Link>

          <div className="h-5 w-px bg-[var(--surface-border,#DDE7F3)] hidden xs:block shrink-0" />

          <div
            className="flex items-center gap-1.5 px-2.5 py-1 rounded-xl text-xs font-bold border min-w-0 truncate"
            style={{
              backgroundColor: `${accent}14`,
              borderColor: `${accent}35`,
              color: accent,
            }}
          >
            <ActiveIcon className="w-3.5 h-3.5 shrink-0" />
            <span className="truncate">{activeNav.label}</span>
          </div>
        </div>

        {/* End: Live Job Pill + Admin Badge + Theme + Language */}
        <div className="flex items-center gap-1.5 sm:gap-2 shrink-0">
          {activeJob && (
            <div
              className="flex items-center gap-1.5 px-2.5 py-1 rounded-xl border text-xs font-semibold max-w-[190px]"
              style={{
                backgroundColor: `${accent}14`,
                borderColor: `${accent}35`,
                color: accent,
              }}
              title={`${activeJob.stage} (${Math.round(activeJob.percent)}%)`}
            >
              <Loader2 className="w-3.5 h-3.5 animate-spin shrink-0" />
              <span className="truncate hidden sm:inline">{activeJob.stage}</span>
              <span className="tabular-nums font-bold shrink-0">
                {Math.round(activeJob.percent)}%
              </span>
              <button
                type="button"
                onClick={handleCancelActiveJob}
                title={t.topbar.cancelJob}
                aria-label={t.topbar.cancelJob}
                className="p-0.5 rounded hover:bg-rose-500/20 text-rose-500 transition-colors shrink-0"
              >
                <X className="w-3 h-3" />
              </button>
            </div>
          )}

          {isAdmin ? (
            <span
              className="inline-flex items-center gap-1 px-2.5 py-1 rounded-xl text-[11px] font-bold border bg-emerald-500/10 text-emerald-600 dark:text-emerald-400 border-emerald-500/25 shrink-0"
              title={t.topbar.adminBadge}
            >
              <ShieldCheck className="w-3.5 h-3.5 shrink-0" />
              <span className="hidden sm:inline">{t.topbar.adminBadge}</span>
            </span>
          ) : (
            <button
              type="button"
              onClick={handleElevate}
              title={t.topbar.elevateAction}
              className="inline-flex items-center gap-1 px-2.5 py-1 rounded-xl text-[11px] font-bold border border-amber-500/30 bg-amber-500/10 text-amber-700 dark:text-amber-300 hover:bg-amber-500/20 transition-colors shrink-0"
            >
              <ShieldAlert className="w-3.5 h-3.5 shrink-0" />
              <span className="hidden sm:inline">{t.topbar.standardBadge}</span>
            </button>
          )}

          <button
            type="button"
            data-tour="topbar-guide"
            onClick={openGuideModal}
            title={t.topbar.guide}
            className="inline-flex items-center gap-1.5 h-8 px-2.5 rounded-xl border text-xs font-bold transition-colors shrink-0 hover:opacity-90"
            style={{
              backgroundColor: `${accent}14`,
              borderColor: `${accent}35`,
              color: accent,
            }}
          >
            <BookOpen className="w-3.5 h-3.5 shrink-0" />
            <span className="hidden sm:inline">{t.topbar.guide}</span>
          </button>

          <button
            type="button"
            onClick={toggleTheme}
            title={isDark ? t.topbar.lightMode : t.topbar.darkMode}
            aria-label={isDark ? t.topbar.lightMode : t.topbar.darkMode}
            className="inline-flex items-center justify-center w-8 h-8 rounded-xl border border-[var(--surface-border,#DDE7F3)] hover:bg-slate-500/10 transition-colors shrink-0"
          >
            {isDark ? <Sun className="w-4 h-4 text-amber-400" /> : <Moon className="w-4 h-4" />}
          </button>

          <button
            type="button"
            onClick={toggleLanguage}
            title={language === 'ar' ? t.topbar.switchToEn : t.topbar.switchToAr}
            className="inline-flex items-center gap-1 h-8 px-2.5 rounded-xl border border-[var(--surface-border,#DDE7F3)] text-xs font-bold hover:bg-slate-500/10 transition-colors shrink-0"
          >
            <Languages className="w-3.5 h-3.5 shrink-0" />
            <span>{language === 'ar' ? 'EN' : 'عربي'}</span>
          </button>
        </div>
      </header>

      {/* Body: Fixed Non-Scrolling Sidebar + Independent Scrollable Content Pane */}
      <div className="flex flex-1 min-h-0 min-w-0 w-full overflow-hidden">
        {/* Desktop / Tablet Fixed Sidebar (>= 768px) */}
        <aside
          aria-label="Primary Sidebar"
          data-tour="sidebar-nav"
          className={`hidden md:flex shrink-0 h-full overflow-hidden flex-col justify-between p-2.5 border-e transition-all duration-200 ${
            sidebarCollapsed ? 'w-16 items-center' : 'w-52 lg:w-60'
          }`}
          style={{
            borderColor: customColors?.cardBorder || (isDark ? '#1C3252' : '#DDE7F3'),
            backgroundColor: customColors?.cardBg
              ? `${customColors.cardBg}F5`
              : isDark
                ? '#0E1C30'
                : '#FFFFFF',
          }}
        >
          <div className="flex flex-col gap-2 w-full min-h-0 flex-1 overflow-hidden">
            <div
              className={`flex items-center ${
                sidebarCollapsed ? 'justify-center' : 'justify-between'
              } px-1.5 py-1`}
            >
              {!sidebarCollapsed && (
                <span className="text-[10px] font-bold uppercase tracking-wider text-[var(--color-muted,#475E7A)]">
                  {isRtl ? 'التنقل' : 'NAVIGATION'}
                </span>
              )}
              <button
                type="button"
                onClick={toggleSidebarCollapsed}
                title={sidebarCollapsed ? t.topbar.expandSidebar : t.topbar.collapseSidebar}
                aria-label={sidebarCollapsed ? t.topbar.expandSidebar : t.topbar.collapseSidebar}
                className="p-1.5 rounded-lg text-[var(--color-muted,#475E7A)] hover:text-[var(--color-title,#0E284D)] hover:bg-slate-500/10 transition-colors"
              >
                {sidebarCollapsed ? (
                  <PanelLeft className="w-4 h-4" />
                ) : (
                  <PanelLeftClose className="w-4 h-4" />
                )}
              </button>
            </div>

            <nav aria-label="Main Navigation" className="flex flex-col gap-1 w-full overflow-y-auto pr-0.5">
              {navItems.map((item) => {
                const Icon = item.icon;
                const active = isRouteActive(item.to);
                return (
                  <Link
                    key={item.to}
                    to={item.to}
                    draggable={false}
                    title={sidebarCollapsed ? item.label : undefined}
                    className={`flex items-center gap-2.5 px-3 py-2.5 rounded-xl text-xs font-semibold transition-all border ${
                      sidebarCollapsed ? 'justify-center w-10 h-10 p-0 mx-auto' : ''
                    } ${
                      active
                        ? 'shadow-xs'
                        : 'border-transparent text-[var(--color-muted,#475E7A)] hover:text-[var(--color-title,#0E284D)] hover:bg-slate-500/5'
                    }`}
                    style={
                      active
                        ? {
                            backgroundColor: `${accent}16`,
                            borderColor: `${accent}38`,
                            color: accent,
                          }
                        : undefined
                    }
                  >
                    <Icon className="w-4 h-4 shrink-0" />
                    {!sidebarCollapsed && <span className="truncate">{item.label}</span>}
                  </Link>
                );
              })}
            </nav>
          </div>

          {!sidebarCollapsed && (
            <div className="px-2 pt-2 border-t border-[var(--surface-border,#DDE7F3)] text-[11px] text-[var(--color-muted,#475E7A)]">
              <p className="font-bold text-[var(--color-title,#0E284D)] truncate">
                CloneBox v1.0.0
              </p>
              <p className="truncate opacity-80">.clonebox • Windows</p>
            </div>
          )}
        </aside>

        {/* Independent Scrollable Main Content Area */}
        <main
          id="clonebox-main-scroll"
          className="flex-1 min-w-0 min-h-0 h-full overflow-y-auto overflow-x-hidden p-3 sm:p-5 lg:p-6 pb-20 md:pb-6"
        >
          <div className="w-full max-w-7xl mx-auto min-w-0">{children}</div>
        </main>
      </div>

      <TourContainer />

      {/* Compact Bottom Nav for narrow windows (< 768px) */}
      <nav
        aria-label="Compact Navigation"
        className="md:hidden fixed bottom-0 left-0 right-0 z-40 border-t backdrop-blur-xl px-1 py-1.5 flex items-center justify-around"
        style={{
          borderColor: customColors?.cardBorder || (isDark ? '#1C3252' : '#DDE7F3'),
          backgroundColor: customColors?.cardBg
            ? `${customColors.cardBg}F2`
            : isDark
              ? 'rgba(14, 28, 48, 0.96)'
              : 'rgba(255, 255, 255, 0.96)',
        }}
      >
        {navItems.map((item) => {
          const Icon = item.icon;
          const active = isRouteActive(item.to);
          return (
            <Link
              key={item.to}
              to={item.to}
              draggable={false}
              className="flex flex-col items-center justify-center py-1 px-1.5 rounded-lg min-w-0"
              style={{
                color: active ? accent : customColors?.mutedColor || '#475E7A',
              }}
            >
              <Icon className="w-4 h-4 mb-0.5 shrink-0" />
              <span className="text-[10px] font-semibold truncate max-w-[60px]">
                {item.label}
              </span>
            </Link>
          );
        })}
      </nav>
    </div>
  );
};
