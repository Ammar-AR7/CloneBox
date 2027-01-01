import React, { useState } from 'react';
import { Link, useNavigate, useRouterState } from '@tanstack/react-router';
import {
  Archive,
  BookOpen,
  Compass,
  Download,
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
import { getRouteForJobType, isCloneBoxJobBusy, useJobStore } from '@/core/store/useJobStore';
import { APP_VERSION, getTranslations } from '@/core/i18n/translations';
import { cloneboxApi } from '@/core/ipc/cloneboxApi';
import { Button, Modal, ProgressBar } from '@/shared/ui';
import { BidiRatio, BidiSpeed } from '@/shared/utils/format';
import { TourContainer, useTourStore } from '@/features/tour';
import { GlobalDropController } from './GlobalDropController';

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

  const {
    activeJob,
    isAdmin,
    packSession,
    restoreSession,
    cancellingJobId,
    pendingElevationArgs,
    pendingElevationResumeState,
    availableUpdate,
    updateDismissed,
    setCancellingJobId,
    requestAdminElevation,
    clearElevationRequest,
    setAvailableUpdate,
    dismissUpdateBanner,
    addToast,
  } = useJobStore();
  const [isSwitchingElevation, setIsSwitchingElevation] = useState(false);
  const [isDownloadingUpdate, setIsDownloadingUpdate] = useState(false);
  const updateDownloadProgress = useJobStore((s) => s.updateDownloadProgress);
  const navigate = useNavigate();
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

  const hasActiveExecution = Boolean(
    activeJob || packSession?.inProgress || restoreSession?.inProgress
  );

  const runningJobRoute = getRouteForJobType(
    activeJob?.jobType || (restoreSession?.inProgress ? 'restore' : 'pack')
  );

  const handleElevate = async () => {
    const extraState = useJobStore.getState().captureUacResumeState?.() ?? {};
    const scrollEl = document.getElementById('clonebox-main-scroll');
    const scrollTop = scrollEl && scrollEl.scrollTop > 0 ? Math.round(scrollEl.scrollTop) : 0;
    const baseRoute = pathname && pathname.startsWith('/') ? pathname : undefined;
    const hasPayload = Boolean(baseRoute || Object.keys(extraState).length > 0);
    const resumeState = hasPayload
      ? {
          ...(baseRoute ? { route: baseRoute } : {}),
          ...(scrollTop > 0 ? { scrollTop } : {}),
          ...extraState,
        }
      : undefined;
    const args =
      !hasActiveExecution && extraState.restoreWizard?.packagePath
        ? [extraState.restoreWizard.packagePath]
        : [];
    if (hasActiveExecution) {
      requestAdminElevation(args, resumeState);
      return;
    }
    try {
      await cloneboxApi.restartAsAdmin({ args, resumeState });
    } catch (err) {
      addToast({
        title: t.common.error,
        description: err instanceof Error ? err.message : String(err),
        variant: 'warning',
      });
    }
  };

  const handleStayAndFinishJob = () => {
    clearElevationRequest();
    void navigate({ to: runningJobRoute });
  };

  const handleCancelAndSwitchAdmin = async () => {
    const args = pendingElevationArgs ?? [];
    const resumeState = pendingElevationResumeState ?? undefined;
    setIsSwitchingElevation(true);
    try {
      if (activeJob?.jobId) {
        setCancellingJobId(activeJob.jobId);
        try {
          await cloneboxApi.cancelJob({ jobId: activeJob.jobId });
        } catch {
          // Best-effort cancel before forced restart
        }
        await new Promise<void>((resolve) => setTimeout(resolve, 250));
      }
      clearElevationRequest();
      await cloneboxApi.restartAsAdmin({ args, force: true, resumeState });
    } catch (err) {
      setCancellingJobId(null);
      addToast({
        title: t.common.error,
        description: err instanceof Error ? err.message : String(err),
        variant: 'warning',
      });
    } finally {
      setIsSwitchingElevation(false);
    }
  };

  const handleOpenActiveJob = () => {
    if (!activeJob) return;
    void navigate({ to: getRouteForJobType(activeJob.jobType) });
  };

  const handleCancelActiveJob = async (e: React.MouseEvent) => {
    e.stopPropagation();
    if (!activeJob) return;
    setCancellingJobId(activeJob.jobId);
    try {
      await cloneboxApi.cancelJob({ jobId: activeJob.jobId });
      addToast({
        title: t.topbar.cancellingJob,
        description: activeJob.stage,
        variant: 'info',
      });
    } catch (err) {
      setCancellingJobId(null);
      addToast({
        title: t.common.error,
        description: err instanceof Error ? err.message : String(err),
        variant: 'danger',
      });
    }
  };

  const handleDownloadUpdate = async () => {
    if (!availableUpdate) return;
    if (availableUpdate.preferredAsset && typeof cloneboxApi.downloadUpdateInstaller === 'function') {
      setIsDownloadingUpdate(true);
      try {
        const dl = await cloneboxApi.downloadUpdateInstaller({
          asset: availableUpdate.preferredAsset,
          launch: false,
        });
        const jobState = useJobStore.getState();
        if (isCloneBoxJobBusy(jobState)) {
          jobState.setPendingUpdateInstallerPath(dl.filePath);
          addToast({
            title: isRtl
              ? 'تم تحميل التحديث — بانتظار انتهاء العملية الحالية'
              : 'Update Downloaded — Waiting for Active Task',
            description: isRtl
              ? 'سيتم تشغيل ملف التثبيت وإغلاق CloneBox تلقائياً فور انتهاء التغليف أو الفك أو الحذف.'
              : 'The installer will launch and close CloneBox automatically once the current task finishes.',
            variant: 'warning',
          });
        } else {
          addToast({
            title: isRtl
              ? 'تم تحميل التحديث — جاري التشغيل'
              : 'Update Downloaded — Launching Installer',
            description: dl.verifiedSha256
              ? isRtl
                ? `تم التحقق من SHA-256 وسيتم إغلاق البرنامج للتحديث: ${dl.filePath}`
                : `SHA-256 verified. Closing CloneBox to update: ${dl.filePath}`
              : dl.filePath,
            variant: 'success',
          });
          if (typeof cloneboxApi.launchUpdateInstallerAndExit === 'function') {
            await cloneboxApi.launchUpdateInstallerAndExit({ filePath: dl.filePath });
          }
        }
      } catch (err) {
        addToast({
          title: t.common.error,
          description: err instanceof Error ? err.message : String(err),
          variant: 'danger',
        });
      } finally {
        setIsDownloadingUpdate(false);
      }
      return;
    }
    if (availableUpdate.releaseUrl) {
      window.open(availableUpdate.releaseUrl, '_blank', 'noopener,noreferrer');
    }
  };

  const handleSkipUpdateVersion = async () => {
    if (!availableUpdate) return;
    const version = availableUpdate.latestVersion;
    dismissUpdateBanner();
    setAvailableUpdate(null);
    try {
      const current = await cloneboxApi.getAppSettings();
      if (current) {
        await cloneboxApi.saveAppSettings({
          settings: { ...current, skippedUpdateVersion: version },
        });
      }
    } catch {
      // Non-fatal in preview/tests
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
              className="flex items-center rounded-xl border text-xs font-semibold max-w-[260px] overflow-hidden shadow-2xs"
              style={{
                backgroundColor: `${accent}14`,
                borderColor: `${accent}35`,
                color: accent,
              }}
            >
              <button
                type="button"
                onClick={handleOpenActiveJob}
                title={`${t.topbar.openActiveJob}: ${activeJob.stage} (${Math.round(activeJob.percent)}%)`}
                className="flex items-center gap-1.5 px-2.5 py-1 min-w-0 hover:bg-white/10 transition-colors cursor-pointer"
              >
                <Loader2 className="w-3.5 h-3.5 animate-spin shrink-0" />
                <span className="truncate hidden sm:inline max-w-[110px]">
                  {activeJob.stage}
                </span>
                <span className="tabular-nums font-bold shrink-0">
                  {Math.round(activeJob.percent)}%
                </span>
              </button>
              <button
                type="button"
                disabled={cancellingJobId === activeJob.jobId}
                onClick={handleCancelActiveJob}
                title={t.topbar.cancelJob}
                aria-label={t.topbar.cancelJob}
                className="flex items-center gap-1 px-2 py-1 border-s border-current/20 text-rose-500 hover:bg-rose-500/15 transition-colors shrink-0 disabled:opacity-50 cursor-pointer"
              >
                <X className="w-3 h-3 shrink-0" />
                <span className="hidden sm:inline text-[11px] font-bold">
                  {cancellingJobId === activeJob.jobId
                    ? t.topbar.cancellingJob
                    : t.topbar.cancelJob}
                </span>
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

      {/* Sleek Auto-Update Banner */}
      {availableUpdate?.updateAvailable && !updateDismissed && (
        <div
          data-testid="app-update-banner"
          className="shrink-0 z-30 px-3 sm:px-5 py-2 border-b border-[#00A0FF]/30 bg-[#00A0FF]/10 flex flex-wrap items-center justify-between gap-2 text-xs"
        >
          <div className="flex items-center gap-2 min-w-0">
            <Download className="w-4 h-4 text-[var(--color-primary,#00A0FF)] shrink-0" />
            <span className="font-bold text-[var(--color-title,#0E284D)] truncate">
              {isRtl
                ? `إصدار جديد متوفر: v${availableUpdate.latestVersion}`
                : `New CloneBox update available: v${availableUpdate.latestVersion}`}
            </span>
            {availableUpdate.releaseName && (
              <span className="hidden sm:inline text-[var(--color-muted,#475E7A)] truncate">
                — {availableUpdate.releaseName}
              </span>
            )}
          </div>
          {isDownloadingUpdate && updateDownloadProgress && !updateDownloadProgress.done && (
            <div className="w-full basis-full order-last pt-1.5 space-y-1">
              <div className="flex items-center gap-2">
                <div className="flex-1 min-w-0">
                  <ProgressBar
                    value={updateDownloadProgress.percent >= 0 ? updateDownloadProgress.percent : 40}
                    label={
                      updateDownloadProgress.stage === 'verifying'
                        ? isRtl
                          ? 'جاري التحقق من SHA-256...'
                          : 'Verifying SHA-256...'
                        : updateDownloadProgress.stage === 'connecting'
                          ? isRtl
                            ? 'جاري الاتصال بخادم GitHub...'
                            : 'Connecting to GitHub...'
                          : isRtl
                            ? `جاري تحميل ${updateDownloadProgress.assetName}...`
                            : `Downloading ${updateDownloadProgress.assetName}...`
                    }
                    animated
                  />
                </div>
                <Button
                  size="sm"
                  variant="ghost"
                  className="h-7 px-2 text-[11px] text-rose-600 dark:text-rose-400"
                  onClick={() => void cloneboxApi.cancelUpdateDownload?.()}
                >
                  {isRtl ? 'إلغاء' : 'Cancel'}
                </Button>
              </div>
              <div className="flex items-center justify-between text-[10.5px] text-[var(--color-muted,#475E7A)] tabular-nums">
                <BidiRatio
                  processed={updateDownloadProgress.downloadedBytes}
                  total={updateDownloadProgress.totalBytes}
                  lang={isRtl}
                />
                <BidiSpeed mbps={updateDownloadProgress.speedMbps} lang={isRtl} />
              </div>
            </div>
          )}
          <div className="flex items-center gap-1.5 shrink-0">
            <Button
              size="sm"
              variant="primary"
              loading={isDownloadingUpdate}
              onClick={() => void handleDownloadUpdate()}
              className="h-7 text-[11px]"
            >
              <Download className="w-3 h-3" />
              <span>
                {availableUpdate.preferredAsset
                  ? isRtl
                    ? 'تحميل وتثبيت'
                    : 'Download & Install'
                  : isRtl
                    ? 'فتح الإصدار'
                    : 'Open Release'}
              </span>
            </Button>
            <Button
              size="sm"
              variant="ghost"
              onClick={() => void handleSkipUpdateVersion()}
              className="h-7 text-[11px]"
            >
              {isRtl ? 'تجاهل هذا الإصدار' : 'Skip version'}
            </Button>
            <button
              type="button"
              onClick={dismissUpdateBanner}
              aria-label={isRtl ? 'إغلاق إشعار التحديث' : 'Dismiss update banner'}
              className="p-1 rounded-lg hover:bg-black/10 dark:hover:bg-white/10"
            >
              <X className="w-3.5 h-3.5" />
            </button>
          </div>
        </div>
      )}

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
                CloneBox v{APP_VERSION}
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
      <GlobalDropController />

      {/* Active Job UAC Elevation Guard Modal */}
      <Modal
        open={pendingElevationArgs !== null}
        onClose={() => {
          if (!isSwitchingElevation) clearElevationRequest();
        }}
        title={t.topbar.elevationWarningTitle}
        size="md"
        footer={
          <div className="flex flex-wrap items-center justify-end gap-2 w-full">
            <Button
              variant="danger"
              size="sm"
              loading={isSwitchingElevation}
              onClick={() => void handleCancelAndSwitchAdmin()}
            >
              <ShieldAlert className="w-4 h-4" />
              <span>{t.topbar.elevationCancelAndSwitch}</span>
            </Button>
            <Button
              variant="primary"
              size="sm"
              disabled={isSwitchingElevation}
              onClick={handleStayAndFinishJob}
            >
              <span>{t.topbar.elevationStayAndFinish}</span>
            </Button>
          </div>
        }
      >
        <div className="space-y-3 text-xs">
          <div className="rounded-xl border border-amber-500/35 bg-amber-500/10 p-3.5 flex items-start gap-2.5 text-amber-800 dark:text-amber-200">
            <ShieldAlert className="w-5 h-5 text-amber-500 shrink-0 mt-0.5" />
            <div className="space-y-1.5 min-w-0">
              <p className="leading-relaxed">{t.topbar.elevationWarningBody}</p>
              {(activeJob?.stage || packSession?.packageName || restoreSession?.packagePath) && (
                <p className="font-mono text-[11px] font-bold truncate">
                  {activeJob?.stage
                    ? `${activeJob.stage} (${Math.round(activeJob.percent)}%)`
                    : packSession?.inProgress
                      ? packSession.packageName
                      : restoreSession?.packagePath}
                </p>
              )}
            </div>
          </div>
        </div>
      </Modal>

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
