import React, { useEffect, useMemo, useState } from 'react';
import {
  AlertTriangle,
  Check,
  CheckCircle2,
  Copy,
  Cpu,
  Download,
  FileWarning,
  HardDrive,
  KeyRound,
  Layers,
  Loader2,
  RefreshCw,
  ShieldAlert,
  ShieldCheck,
  Skull,
  Store,
  Terminal,
  Trash2,
  XCircle,
} from 'lucide-react';
import { Badge, Button, Card, PlainTechHint, ProgressBar, cn } from '@/shared/ui';
import { cloneboxApi } from '@/core/ipc/cloneboxApi';
import type { SupportedLanguage } from '@/core/store/useUIStore';
import type {
  ArchiveCleanupMode,
  ConflictPolicy,
  PackageAppSummary,
  PreflightReport,
  StoreInstallLogEvent,
  StoreInstallResult,
} from '@/types/clonebox';
import { BidiBytes } from '@/shared/utils/format';
import { restoreTexts } from '../restoreI18n';
import { VsConfigApplyCard } from './VsConfigApplyCard';
import { WslDistrosCard } from '@/features/pack/components/WslDistrosCard';

interface StoreAppEntryView {
  appId: string;
  appName: string;
  alreadyInstalled: boolean;
  installedVersion?: string;
  isRunning: boolean;
  storeProductId?: string;
  wingetHint?: string;
}

function buildWingetCopyCommand(entry: StoreAppEntryView): string {
  const safeId = entry.storeProductId?.trim();
  if (safeId) {
    return `winget install --id "${safeId}" --source msstore --accept-package-agreements --accept-source-agreements`;
  }
  const cleanName = entry.appName.replace(/"/g, '').trim();
  return `winget install --name "${cleanName}" --source msstore --accept-package-agreements --accept-source-agreements`;
}

interface Step3PreflightProps {
  language: SupportedLanguage;
  report: PreflightReport | null;
  loading: boolean;
  error: string | null;
  elevating: boolean;
  terminating: boolean;
  conflictPolicy: ConflictPolicy;
  onConflictPolicyChange: (policy: ConflictPolicy) => void;
  onRerunPreflight: () => void;
  onElevateAdmin: () => void;
  onKillLockingProcesses: (pids: number[]) => void;
  onSkipExistingApps?: () => void;
  onUpgradeRuntimeOnly?: (appId: string) => void;
  onSkipAppRuntime?: (appId: string) => void;
  archiveCleanupMode?: ArchiveCleanupMode;
  onArchiveCleanupModeChange?: (mode: ArchiveCleanupMode) => void;
  streamingConfirmed?: boolean;
  onStreamingConfirmedChange?: (val: boolean) => void;
  createSystemRestorePoint?: boolean;
  onCreateSystemRestorePointChange?: (val: boolean) => void;
  backupEnvBeforeRestore?: boolean;
  onBackupEnvBeforeRestoreChange?: (val: boolean) => void;
  isRunningSfxExe?: boolean;
  manifestApps?: PackageAppSummary[];
  vsconfigJson?: string;
}

export const Step3Preflight: React.FC<Step3PreflightProps> = ({
  language,
  report,
  loading,
  error,
  elevating,
  terminating,
  conflictPolicy,
  onConflictPolicyChange,
  onRerunPreflight,
  onElevateAdmin,
  onKillLockingProcesses,
  onSkipExistingApps,
  onUpgradeRuntimeOnly,
  onSkipAppRuntime,
  archiveCleanupMode = 'keep',
  onArchiveCleanupModeChange,
  streamingConfirmed = false,
  onStreamingConfirmedChange,
  createSystemRestorePoint = true,
  onCreateSystemRestorePointChange,
  backupEnvBeforeRestore = true,
  onBackupEnvBeforeRestoreChange,
  isRunningSfxExe = false,
  manifestApps = [],
  vsconfigJson,
}) => {
  const txt = restoreTexts[language].step3;
  const [installingStoreId, setInstallingStoreId] = useState<string | null>(null);
  const [storeLogsByAppId, setStoreLogsByAppId] = useState<Record<string, string[]>>({});
  const [storeResultByAppId, setStoreResultByAppId] = useState<Record<string, StoreInstallResult>>({});
  const [copiedStoreId, setCopiedStoreId] = useState<string | null>(null);

  useEffect(() => {
    if (typeof cloneboxApi.onStoreInstallLog !== 'function') return;
    let unlisten: (() => void) | undefined;
    let active = true;
    void Promise.resolve(
      cloneboxApi.onStoreInstallLog((evt: StoreInstallLogEvent) => {
        if (!active || !evt?.appId) return;
        if (evt.line) {
          setStoreLogsByAppId((prev) => ({
            ...prev,
            [evt.appId]: [...(prev[evt.appId] ?? []), evt.line],
          }));
        }
      })
    )
      .then((fn) => {
        if (typeof fn !== 'function') return;
        if (active) unlisten = fn;
        else fn();
      })
      .catch(() => {});
    return () => {
      active = false;
      unlisten?.();
    };
  }, []);

  const storeApps = useMemo<StoreAppEntryView[]>(() => {
    const byId = new Map<string, StoreAppEntryView>();
    for (const app of manifestApps) {
      if (app.isStoreApp || app.id.startsWith('msstore::')) {
        byId.set(app.id, {
          appId: app.id,
          appName: app.name,
          alreadyInstalled: false,
          isRunning: false,
          storeProductId: app.storeProductId,
          wingetHint: app.wingetHint,
        });
      }
    }
    for (const ex of report?.existingApps ?? []) {
      if (ex.isStoreApp || ex.appId.startsWith('msstore::')) {
        const prev = byId.get(ex.appId);
        byId.set(ex.appId, {
          appId: ex.appId,
          appName: ex.appName || prev?.appName || ex.appId,
          alreadyInstalled: ex.alreadyInstalled,
          installedVersion: ex.installedVersion,
          isRunning: ex.isRunning,
          storeProductId: ex.storeProductId ?? prev?.storeProductId,
          wingetHint: ex.wingetHint ?? prev?.wingetHint,
        });
      }
    }
    return Array.from(byId.values());
  }, [manifestApps, report?.existingApps]);

  const handleInstallStoreApp = async (entry: StoreAppEntryView) => {
    if (typeof cloneboxApi.runStoreInstallCommand !== 'function') return;
    setInstallingStoreId(entry.appId);
    setStoreLogsByAppId((prev) => ({ ...prev, [entry.appId]: [] }));
    try {
      const res = await cloneboxApi.runStoreInstallCommand({
        appId: entry.appId,
        packageName: entry.appName,
        storeProductId: entry.storeProductId,
        wingetHint: entry.wingetHint,
      });
      setStoreResultByAppId((prev) => ({ ...prev, [entry.appId]: res }));
      if (res.output) {
        setStoreLogsByAppId((prev) => {
          const existing = prev[entry.appId] ?? [];
          if (existing.length > 0) return prev;
          return { ...prev, [entry.appId]: res.output.split(/\r?\n/).filter(Boolean) };
        });
      }
      if (res.success) {
        onRerunPreflight();
      }
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      setStoreResultByAppId((prev) => ({
        ...prev,
        [entry.appId]: {
          appId: entry.appId,
          success: false,
          commandPreview: buildWingetCopyCommand(entry),
          output: '',
          error: msg,
        },
      }));
      setStoreLogsByAppId((prev) => ({
        ...prev,
        [entry.appId]: [...(prev[entry.appId] ?? []), msg],
      }));
    } finally {
      setInstallingStoreId(null);
    }
  };

  const handleCopyStoreCommand = (entry: StoreAppEntryView) => {
    const cmd = buildWingetCopyCommand(entry);
    try {
      void navigator.clipboard?.writeText(cmd);
    } catch {
      // Ignore clipboard errors in restricted envs
    }
    setCopiedStoreId(entry.appId);
    window.setTimeout(() => {
      setCopiedStoreId((prev) => (prev === entry.appId ? null : prev));
    }, 2000);
  };

  if (loading && !report) {
    return (
      <Card className="p-8 flex flex-col items-center justify-center text-center gap-3">
        <Loader2 className="w-8 h-8 animate-spin text-[var(--color-primary,#00A0FF)]" />
        <p className="text-sm font-bold text-[var(--color-title,#0E284D)]">
          {txt.runningPreflight}
        </p>
      </Card>
    );
  }

  if (error && !report) {
    return (
      <Card className="p-6 border-rose-500/40 bg-rose-500/5 space-y-3">
        <div className="flex items-start gap-3">
          <XCircle className="w-5 h-5 text-rose-500 shrink-0 mt-0.5" />
          <div className="min-w-0 flex-1">
            <h3 className="text-sm font-bold text-rose-700 dark:text-rose-300">{txt.title}</h3>
            <p className="text-xs text-rose-600 dark:text-rose-400 mt-1 break-words">{error}</p>
          </div>
          <Button size="sm" variant="outline" onClick={onRerunPreflight} loading={loading}>
            <RefreshCw className="w-3.5 h-3.5" />
            {txt.rerunBtn}
          </Button>
        </div>
      </Card>
    );
  }

  if (!report) return null;

  const conflictPolicyOptions: ConflictPolicy[] = [
    'skip',
    'overwrite_with_backup',
    'merge_newer',
  ];

  const cleanupModeOptions: ArchiveCleanupMode[] = [
    'keep',
    'delete_after_success',
    'streaming_reclaim',
  ];

  const streamingAllowed = Boolean(report.supportsSparseReclaim) && !isRunningSfxExe;
  const streamingDisableReason =
    report.sparseReclaimReason?.trim() || txt.streamingDisabledFallback;

  const flaggedExistingApps = (report.existingApps ?? []).filter(
    (app) => app.alreadyInstalled || app.isRunning
  );
  const hasAlreadyInstalled = flaggedExistingApps.some((app) => app.alreadyInstalled);

  const getConflictKindIcon = (kind: 'file' | 'registry' | 'env') => {
    if (kind === 'registry') return KeyRound;
    if (kind === 'env') return Terminal;
    return FileWarning;
  };

  return (
    <div className="space-y-4">
      {/* Header + Re-run */}
      <Card className="flex flex-wrap items-center justify-between gap-3">
        <div className="min-w-0 flex-1">
          <div className="flex flex-wrap items-center gap-2">
            <h2 className="text-sm font-extrabold text-[var(--color-title,#0E284D)]">{txt.title}</h2>
            <Badge variant={report.canProceed ? 'success' : 'warning'}>
              {report.canProceed ? (
                <ShieldCheck className="w-3 h-3" />
              ) : (
                <ShieldAlert className="w-3 h-3" />
              )}
              {report.canProceed ? txt.canProceedBadge : txt.blockedBadge}
            </Badge>
          </div>
          <p className="text-xs text-[var(--color-muted,#475E7A)] mt-1">{txt.subtitle}</p>
        </div>
        <Button size="sm" variant="secondary" onClick={onRerunPreflight} loading={loading}>
          <RefreshCw className="w-3.5 h-3.5" />
          {txt.rerunBtn}
        </Button>
      </Card>

      <PlainTechHint
        isRtl={language === 'ar'}
        plain={
          language === 'ar'
            ? 'هذا الفحص التجريبي يتأكد قبل أن يلمس أي ملف أن القرص يكفي، وأن البرامج غير مفتوحة، وهل تحتاج صلاحية مسؤول أم لا — تماماً مثل فحص أمان قبل بدء العمل.'
            : 'This dry-run safety check verifies free disk space, ensures no target app is currently running, and checks if Admin permission is needed — before a single file is touched.'
        }
        tech="Dry-run preflight audits CPU arch compatibility, per-drive required vs free bytes, open process file locks via CreateToolhelp32Snapshot + QueryFullProcessImageNameW, UAC token privilege elevation, and atomic rollback policy (Skip / OverwriteWithBackup / MergeNewer)."
      />

      {/* UAC Admin Warning Banner */}
      {report.requiresAdmin && !report.isAdmin && (
        <div className="rounded-2xl border-2 border-amber-500/45 bg-amber-500/10 p-4 flex flex-col sm:flex-row sm:items-center justify-between gap-3">
          <div className="flex items-start gap-3 min-w-0">
            <div className="w-10 h-10 rounded-xl bg-amber-500/20 text-amber-600 dark:text-amber-300 flex items-center justify-center shrink-0">
              <ShieldAlert className="w-5 h-5" />
            </div>
            <div className="min-w-0">
              <h3 className="text-sm font-extrabold text-amber-900 dark:text-amber-200">
                {txt.uacTitle}
              </h3>
              <p className="text-xs text-amber-800/90 dark:text-amber-300/90 mt-0.5 leading-relaxed">
                {txt.uacDesc}
              </p>
            </div>
          </div>
          <Button
            variant="primary"
            size="sm"
            loading={elevating}
            onClick={onElevateAdmin}
            className="bg-amber-600 hover:bg-amber-500 text-white shrink-0"
          >
            <ShieldCheck className="w-4 h-4" />
            {txt.elevateBtn}
          </Button>
        </div>
      )}

      {/* Already Installed / Currently Running Apps Card */}
      {flaggedExistingApps.length > 0 && (
        <div className="rounded-2xl border-2 border-amber-500/45 bg-amber-500/10 p-4 space-y-3">
          <div className="flex flex-col sm:flex-row sm:items-center justify-between gap-3">
            <div className="flex items-start gap-3 min-w-0">
              <div className="w-10 h-10 rounded-xl bg-amber-500/20 text-amber-600 dark:text-amber-300 flex items-center justify-center shrink-0">
                <AlertTriangle className="w-5 h-5" />
              </div>
              <div className="min-w-0">
                <h3 className="text-sm font-extrabold text-amber-900 dark:text-amber-200">
                  {txt.existingAppsTitle} ({flaggedExistingApps.length})
                </h3>
                <p className="text-xs text-amber-800/90 dark:text-amber-300/90 mt-0.5 leading-relaxed">
                  {txt.existingAppsDesc}
                </p>
              </div>
            </div>

            {hasAlreadyInstalled && onSkipExistingApps && (
              <Button
                variant="primary"
                size="sm"
                loading={loading}
                onClick={onSkipExistingApps}
                className="bg-amber-600 hover:bg-amber-500 text-white shrink-0"
              >
                <ShieldCheck className="w-4 h-4" />
                {txt.skipExistingBtn}
              </Button>
            )}
          </div>

          <div className="grid grid-cols-1 md:grid-cols-2 gap-2">
            {flaggedExistingApps.map((app) => {
              const cmp = app.versionComparison ?? 'unknown';
              const isSystemWarn = app.upgradeSafety === 'system_managed_warning';
              return (
                <div
                  key={app.appId}
                  className="rounded-xl border border-amber-500/30 bg-[var(--surface-card,#FFFFFF)] p-2.5 space-y-1.5 min-w-0"
                >
                  <div className="flex flex-wrap items-center justify-between gap-1.5">
                    <span className="text-xs font-extrabold text-[var(--color-title,#0E284D)] truncate">
                      {app.appName}
                    </span>
                    <div className="flex flex-wrap items-center gap-1">
                      {app.alreadyInstalled && (
                        <Badge variant="warning">
                          {txt.alreadyInstalledBadge}
                          {app.installedVersion ? ` v${app.installedVersion}` : ''}
                        </Badge>
                      )}
                      {cmp === 'newer' && (
                        <Badge variant={isSystemWarn ? 'warning' : 'success'}>
                          {language === 'ar'
                            ? `الحزمة أحدث${app.packageVersion ? ` (v${app.packageVersion})` : ''}`
                            : `Package Newer${app.packageVersion ? ` (v${app.packageVersion})` : ''}`}
                        </Badge>
                      )}
                      {cmp === 'older' && (
                        <Badge variant="neutral">
                          {language === 'ar'
                            ? `نسختك أحدث${app.packageVersion ? ` (الحزمة v${app.packageVersion})` : ''}`
                            : `Installed Newer${app.packageVersion ? ` (pkg v${app.packageVersion})` : ''}`}
                        </Badge>
                      )}
                      {cmp === 'same' && (
                        <Badge variant="primary">
                          {language === 'ar' ? 'نفس الإصدار' : 'Same Version'}
                        </Badge>
                      )}
                      {app.isRunning && (
                        <Badge variant="danger">{txt.runningNowBadge}</Badge>
                      )}
                    </div>
                  </div>
                  {app.alreadyInstalled && cmp === 'newer' && isSystemWarn && (
                    <p className="text-[10.5px] font-semibold text-amber-700 dark:text-amber-300 leading-relaxed">
                      {language === 'ar'
                        ? 'هذا البرنامج مرتبط بنظام MSI/المتجر أو خدمات النظام — يُنصح بتحديثه عبر المثبّت الرسمي بدلاً من استبدال الملفات.'
                        : 'This app is MSI/Store/system-managed. Using the official installer or winget is safer than overwriting files.'}
                    </p>
                  )}
                  {app.installLocation && (
                    <p
                      dir="ltr"
                      className="text-[11px] font-mono text-[var(--color-muted,#475E7A)] truncate selectable-text"
                      title={app.installLocation}
                    >
                      {app.installLocation}
                    </p>
                  )}
                  {app.alreadyInstalled && (onUpgradeRuntimeOnly || onSkipAppRuntime) && (
                    <div className="flex flex-wrap items-center gap-1.5 pt-1">
                      {cmp === 'newer' && !isSystemWarn && onUpgradeRuntimeOnly && (
                        <Button
                          variant="primary"
                          size="sm"
                          className="h-7 px-2 text-[10.5px]"
                          onClick={() => onUpgradeRuntimeOnly(app.appId)}
                        >
                          {language === 'ar'
                            ? 'تحديث البرنامج فقط وحفظ بياناتي'
                            : 'Upgrade App Only (Keep My Data)'}
                        </Button>
                      )}
                      {(cmp === 'older' || cmp === 'same' || isSystemWarn) && onSkipAppRuntime && (
                        <Button
                          variant="outline"
                          size="sm"
                          className="h-7 px-2 text-[10.5px]"
                          onClick={() => onSkipAppRuntime(app.appId)}
                        >
                          {language === 'ar'
                            ? 'تخطّي البرنامج (الذاكرة فقط)'
                            : 'Skip App (Memory Only)'}
                        </Button>
                      )}
                    </div>
                  )}
                </div>
              );
            })}
          </div>
        </div>
      )}

      {/* Arch + Runtimes Grid */}
      <div className="grid grid-cols-1 lg:grid-cols-2 gap-4">
        {/* Arch Check */}
        <Card className="space-y-3">
          <div className="flex items-center justify-between gap-2">
            <h3 className="text-xs font-extrabold text-[var(--color-title,#0E284D)] flex items-center gap-1.5">
              <Cpu className="w-4 h-4 text-[var(--color-primary,#00A0FF)]" />
              {txt.archCheck}
            </h3>
            <Badge variant={report.archCompatible ? 'success' : 'danger'}>
              {report.archCompatible ? (
                <CheckCircle2 className="w-3 h-3" />
              ) : (
                <XCircle className="w-3 h-3" />
              )}
              {report.archCompatible ? txt.compatible : txt.incompatible}
            </Badge>
          </div>
          <div className="grid grid-cols-2 gap-2 text-xs">
            <div className="p-2.5 rounded-xl bg-[var(--background,#F3F7FC)]/70 dark:bg-slate-900/50 border border-[var(--surface-border,#DDE7F3)]">
              <span className="text-[11px] text-[var(--color-muted,#475E7A)] block">
                {txt.sourceArch}
              </span>
              <span className="font-bold font-mono">{report.osArch}</span>
            </div>
            <div className="p-2.5 rounded-xl bg-[var(--background,#F3F7FC)]/70 dark:bg-slate-900/50 border border-[var(--surface-border,#DDE7F3)]">
              <span className="text-[11px] text-[var(--color-muted,#475E7A)] block">
                {txt.targetArch}
              </span>
              <span className="font-bold font-mono">{report.targetArch}</span>
            </div>
          </div>
        </Card>

        {/* System Runtimes */}
        <Card className="space-y-3">
          <h3 className="text-xs font-extrabold text-[var(--color-title,#0E284D)] flex items-center gap-1.5">
            <Layers className="w-4 h-4 text-[var(--color-primary,#00A0FF)]" />
            {txt.runtimesTitle}
          </h3>
          {report.runtimes.length === 0 ? (
            <p className="text-xs text-[var(--color-muted,#475E7A)]">—</p>
          ) : (
            <div className="flex flex-wrap gap-2">
              {report.runtimes.map((rt) => (
                <div
                  key={rt.name}
                  className={cn(
                    'flex items-center gap-2 px-3 py-1.5 rounded-xl border text-xs',
                    rt.installed
                      ? 'border-emerald-500/30 bg-emerald-500/10 text-emerald-800 dark:text-emerald-300'
                      : 'border-amber-500/35 bg-amber-500/10 text-amber-800 dark:text-amber-300'
                  )}
                >
                  {rt.installed ? (
                    <CheckCircle2 className="w-3.5 h-3.5 shrink-0" />
                  ) : (
                    <AlertTriangle className="w-3.5 h-3.5 shrink-0" />
                  )}
                  <span className="font-bold">{rt.name}</span>
                  <span className="opacity-80">
                    {rt.installed ? rt.version || txt.installed : txt.missing}
                  </span>
                </div>
              ))}
            </div>
          )}
        </Card>
      </div>

      {/* Per-Drive Space Bars */}
      {report.driveChecks.length > 0 && (
        <Card className="space-y-3">
          <h3 className="text-xs font-extrabold text-[var(--color-title,#0E284D)] flex items-center gap-1.5">
            <HardDrive className="w-4 h-4 text-[var(--color-primary,#00A0FF)]" />
            {txt.drivesTitle}
          </h3>
          <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
            {report.driveChecks.map((dc) => {
              const ratio =
                dc.freeBytes > 0
                  ? Math.min(100, Math.round((dc.requiredBytes / dc.freeBytes) * 100))
                  : 100;
              return (
                <div
                  key={dc.drive}
                  className="p-3 rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/60 dark:bg-slate-900/40 space-y-2"
                >
                  <div className="flex items-center justify-between gap-2 text-xs">
                    <span className="font-extrabold font-mono" dir="ltr">
                      {dc.drive}
                    </span>
                    <Badge variant={dc.sufficient ? 'success' : 'danger'}>
                      {dc.sufficient ? txt.sufficient : txt.insufficient}
                    </Badge>
                  </div>
                  <ProgressBar
                    value={ratio}
                    variant={dc.sufficient ? (ratio > 80 ? 'warning' : 'primary') : 'danger'}
                    size="sm"
                    showPercent={false}
                  />
                  <div className="flex items-center justify-between text-[11px] text-[var(--color-muted,#475E7A)] tabular-nums">
                    <span>
                      {txt.required}:{' '}
                      <strong className="text-[var(--color-title,#0E284D)]">
                        <BidiBytes bytes={dc.requiredBytes} lang={language} />
                      </strong>
                    </span>
                    <span>
                      {txt.available}:{' '}
                      <strong className="text-[var(--color-title,#0E284D)]">
                        <BidiBytes bytes={dc.freeBytes} lang={language} />
                      </strong>
                    </span>
                  </div>
                </div>
              );
            })}
          </div>
        </Card>
      )}

      {/* Running Process Guard */}
      <Card
        className={cn(
          'space-y-3',
          report.lockingProcesses.length > 0 && 'border-rose-500/40 bg-rose-500/[0.04]'
        )}
      >
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="min-w-0">
            <h3 className="text-xs font-extrabold text-[var(--color-title,#0E284D)] flex items-center gap-1.5">
              <Skull
                className={cn(
                  'w-4 h-4',
                  report.lockingProcesses.length > 0 ? 'text-rose-500' : 'text-emerald-500'
                )}
              />
              {txt.lockingTitle} ({report.lockingProcesses.length})
            </h3>
            {report.lockingProcesses.length > 0 && (
              <p className="text-xs text-[var(--color-muted,#475E7A)] mt-0.5">{txt.lockingDesc}</p>
            )}
          </div>
          {report.lockingProcesses.length > 0 && (
            <Button
              size="sm"
              variant="danger"
              loading={terminating}
              onClick={() => onKillLockingProcesses(report.lockingProcesses.map((p) => p.pid))}
            >
              <Skull className="w-3.5 h-3.5" />
              {txt.killProcessesBtn}
            </Button>
          )}
        </div>

        {report.lockingProcesses.length === 0 ? (
          <div className="flex items-center gap-2 text-xs text-emerald-700 dark:text-emerald-400">
            <CheckCircle2 className="w-4 h-4 shrink-0" />
            <span>{txt.noLocking}</span>
          </div>
        ) : (
          <div className="space-y-2 max-h-48 overflow-y-auto pe-1">
            {report.lockingProcesses.map((proc) => (
              <div
                key={proc.pid}
                className="p-2.5 rounded-xl border border-rose-500/25 bg-[var(--surface-card,#FFFFFF)] flex flex-col gap-1 text-xs"
              >
                <div className="flex items-center justify-between gap-2">
                  <span className="font-bold text-[var(--color-title,#0E284D)]">{proc.name}</span>
                  <Badge variant="danger">PID: {proc.pid}</Badge>
                </div>
                {proc.exePath && (
                  <code className="text-[11px] font-mono text-[var(--color-muted,#475E7A)] break-all" dir="ltr">
                    {proc.exePath}
                  </code>
                )}
                {proc.lockedPaths.length > 0 && (
                  <p className="text-[11px] text-rose-600 dark:text-rose-400 font-mono break-all" dir="ltr">
                    {proc.lockedPaths[0]}
                    {proc.lockedPaths.length > 1 ? ` (+${proc.lockedPaths.length - 1})` : ''}
                  </p>
                )}
              </div>
            ))}
          </div>
        )}
      </Card>

      {/* Dry-Run Conflict Tree + Conflict Policy */}
      <Card className="space-y-4">
        <div className="space-y-2">
          <h3 className="text-xs font-extrabold text-[var(--color-title,#0E284D)] flex items-center gap-1.5">
            <FileWarning className="w-4 h-4 text-[var(--color-primary,#00A0FF)]" />
            {txt.conflictsTitle} ({report.conflicts.length})
          </h3>

          {report.conflicts.length === 0 ? (
            <div className="flex items-center gap-2 text-xs text-emerald-700 dark:text-emerald-400 p-2.5 rounded-xl bg-emerald-500/10 border border-emerald-500/25">
              <CheckCircle2 className="w-4 h-4 shrink-0" />
              <span>{txt.noConflicts}</span>
            </div>
          ) : (
            <div className="space-y-1.5 max-h-52 overflow-y-auto pe-1">
              {report.conflicts.map((conflict, idx) => {
                const KindIcon = getConflictKindIcon(conflict.kind);
                return (
                  <div
                    key={`${conflict.kind}-${conflict.pathOrKey}-${idx}`}
                    className="p-2.5 rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/60 dark:bg-slate-900/40 flex items-start gap-2.5 text-xs"
                  >
                    <KindIcon className="w-4 h-4 text-amber-500 shrink-0 mt-0.5" />
                    <div className="min-w-0 flex-1">
                      <div className="flex flex-wrap items-center gap-1.5">
                        <Badge variant="neutral" className="text-[10px] uppercase">
                          {conflict.kind}
                        </Badge>
                        <code className="font-mono text-[11px] break-all selectable-text" dir="ltr">
                          {conflict.pathOrKey}
                        </code>
                      </div>
                      <p className="text-[11px] text-[var(--color-muted,#475E7A)] mt-1">
                        {conflict.reason}
                      </p>
                    </div>
                  </div>
                );
              })}
            </div>
          )}
        </div>

        {/* Conflict Policy Radio Cards */}
        <div className="space-y-2.5 pt-3 border-t border-[var(--surface-border,#DDE7F3)]">
          <h4 className="text-xs font-extrabold text-[var(--color-title,#0E284D)]">
            {txt.conflictPolicyTitle}
          </h4>
          <div className="grid grid-cols-1 md:grid-cols-3 gap-2.5">
            {conflictPolicyOptions.map((policy) => {
              const selected = conflictPolicy === policy;
              const copy = txt.policies[policy];
              return (
                <button
                  key={policy}
                  type="button"
                  onClick={() => onConflictPolicyChange(policy)}
                  className={cn(
                    'text-start p-3 rounded-xl border transition-all space-y-1',
                    selected
                      ? 'border-[var(--color-primary,#00A0FF)] bg-[#00A0FF]/10 ring-2 ring-[#00A0FF]/20'
                      : 'border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/40 dark:bg-slate-900/40 hover:border-[var(--color-primary,#00A0FF)]/50'
                  )}
                >
                  <div className="flex items-center justify-between gap-2">
                    <span className="text-xs font-bold text-[var(--color-title,#0E284D)]">
                      {copy.title}
                    </span>
                    <span
                      className={cn(
                        'w-4 h-4 rounded-full border-2 flex items-center justify-center shrink-0',
                        selected
                          ? 'border-[var(--color-primary,#00A0FF)]'
                          : 'border-slate-400'
                      )}
                    >
                      {selected && (
                        <span className="w-2 h-2 rounded-full bg-[var(--color-primary,#00A0FF)]" />
                      )}
                    </span>
                  </div>
                  <p className="text-[11px] text-[var(--color-muted,#475E7A)] leading-relaxed">
                    {copy.desc}
                  </p>
                </button>
              );
            })}
          </div>
        </div>
      </Card>

      {/* Microsoft Store / MSIX Apps Auto-Install Card */}
      {storeApps.length > 0 && (
        <Card data-testid="step3-store-apps-card" className="space-y-3 border-[#00A0FF]/35">
          <div>
            <h3 className="text-xs font-extrabold text-[var(--color-title,#0E284D)] flex items-center gap-1.5">
              <Store className="w-4 h-4 text-[var(--color-primary,#00A0FF)]" />
              {txt.storeAppsTitle} ({storeApps.length})
            </h3>
            <p className="text-[11px] text-[var(--color-muted,#475E7A)] mt-0.5 leading-relaxed">
              {txt.storeAppsDesc}
            </p>
          </div>

          <div className="space-y-2.5">
            {storeApps.map((entry) => {
              const isInstalling = installingStoreId === entry.appId;
              const logs = storeLogsByAppId[entry.appId] ?? [];
              const installRes = storeResultByAppId[entry.appId];
              const isCopied = copiedStoreId === entry.appId;

              return (
                <div
                  key={entry.appId}
                  data-testid={`store-app-row-${entry.appId}`}
                  className={cn(
                    'rounded-xl border p-3 space-y-2.5',
                    entry.alreadyInstalled
                      ? 'border-emerald-500/35 bg-emerald-500/[0.06]'
                      : 'border-amber-500/40 bg-amber-500/[0.07]'
                  )}
                >
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <div className="min-w-0 space-y-0.5">
                      <div className="flex flex-wrap items-center gap-1.5">
                        <span className="text-xs font-extrabold text-[var(--color-title,#0E284D)]">
                          {entry.appName}
                        </span>
                        {entry.installedVersion && (
                          <Badge variant="neutral" className="font-mono text-[10px]">
                            v{entry.installedVersion}
                          </Badge>
                        )}
                      </div>
                      {entry.alreadyInstalled && entry.isRunning && (
                        <p className="text-[11px] text-amber-700 dark:text-amber-300">
                          {txt.storeAppInstalledRunningNote}
                        </p>
                      )}
                    </div>

                    {entry.alreadyInstalled ? (
                      <Badge variant="success" className="text-[10px]">
                        <CheckCircle2 className="w-3 h-3" />
                        <span>{txt.storeAppInstalledBadge}</span>
                      </Badge>
                    ) : (
                      <Badge variant="warning" className="text-[10px]">
                        <AlertTriangle className="w-3 h-3" />
                        <span>{txt.storeAppMissingBadge}</span>
                      </Badge>
                    )}
                  </div>

                  {!entry.alreadyInstalled && (
                    <div className="flex flex-wrap items-center gap-2">
                      <Button
                        size="sm"
                        variant="primary"
                        data-testid={`store-install-btn-${entry.appId}`}
                        loading={isInstalling}
                        disabled={Boolean(installingStoreId && !isInstalling)}
                        onClick={() => void handleInstallStoreApp(entry)}
                        className="h-8 text-xs"
                      >
                        <Download className="w-3.5 h-3.5" />
                        <span>
                          {isInstalling ? txt.storeAppInstallingBtn : txt.storeAppInstallBtn}
                        </span>
                      </Button>
                      <Button
                        size="sm"
                        variant="outline"
                        data-testid={`store-copy-btn-${entry.appId}`}
                        onClick={() => handleCopyStoreCommand(entry)}
                        className="h-8 text-xs"
                      >
                        {isCopied ? (
                          <Check className="w-3.5 h-3.5 text-emerald-500" />
                        ) : (
                          <Copy className="w-3.5 h-3.5" />
                        )}
                        <span>{isCopied ? txt.storeAppCopied : txt.storeAppCopyCmdBtn}</span>
                      </Button>
                      <Button
                        size="sm"
                        variant="ghost"
                        data-testid={`store-rescan-btn-${entry.appId}`}
                        loading={loading}
                        onClick={onRerunPreflight}
                        className="h-8 text-xs"
                      >
                        <RefreshCw className="w-3.5 h-3.5" />
                        <span>{txt.storeAppRescanBtn}</span>
                      </Button>
                    </div>
                  )}

                  {installRes && (
                    <p
                      className={cn(
                        'text-[11px] font-semibold',
                        installRes.success
                          ? 'text-emerald-700 dark:text-emerald-300'
                          : 'text-rose-700 dark:text-rose-300'
                      )}
                    >
                      {installRes.success
                        ? txt.storeAppInstallSuccess
                        : installRes.error || txt.storeAppInstallFailed}
                    </p>
                  )}

                  {(isInstalling || logs.length > 0) && (
                    <pre
                      dir="ltr"
                      data-testid={`store-install-console-${entry.appId}`}
                      className="rounded-lg bg-slate-950 text-slate-100 font-mono text-[11px] p-2.5 max-h-40 overflow-y-auto whitespace-pre-wrap break-all selectable-text"
                    >
                      {logs.length > 0 ? logs.join('\n') : 'Starting winget...'}
                    </pre>
                  )}
                </div>
              );
            })}
          </div>
        </Card>
      )}

      {/* System Safety Net (Windows Restore Point + ENV Snapshot) */}
      {(onCreateSystemRestorePointChange || onBackupEnvBeforeRestoreChange) && (
        <Card data-testid="step3-safety-net-card" className="space-y-3">
          <div>
            <h3 className="text-xs font-extrabold text-[var(--color-title,#0E284D)] flex items-center gap-1.5">
              <ShieldCheck className="w-4 h-4 text-emerald-500" />
              {txt.safetyNetTitle}
            </h3>
            <p className="text-[11px] text-[var(--color-muted,#475E7A)] mt-0.5">
              {txt.safetyNetDesc}
            </p>
          </div>
          <div className="grid grid-cols-1 md:grid-cols-2 gap-2.5">
            {onCreateSystemRestorePointChange && (
              <label className="flex items-start gap-2.5 p-3 rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/40 dark:bg-slate-900/40 cursor-pointer hover:border-[var(--color-primary,#00A0FF)]/50 transition-colors">
                <input
                  type="checkbox"
                  checked={createSystemRestorePoint}
                  onChange={(e) => onCreateSystemRestorePointChange(e.target.checked)}
                  className="mt-0.5 h-4 w-4 accent-[var(--color-primary,#00A0FF)] rounded shrink-0"
                />
                <div className="min-w-0 space-y-0.5">
                  <span className="block text-xs font-bold text-[var(--color-title,#0E284D)]">
                    {txt.createRestorePointLabel}
                  </span>
                  <span className="block text-[11px] text-[var(--color-muted,#475E7A)] leading-relaxed">
                    {txt.createRestorePointDesc}
                  </span>
                </div>
              </label>
            )}
            {onBackupEnvBeforeRestoreChange && (
              <label className="flex items-start gap-2.5 p-3 rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/40 dark:bg-slate-900/40 cursor-pointer hover:border-[var(--color-primary,#00A0FF)]/50 transition-colors">
                <input
                  type="checkbox"
                  checked={backupEnvBeforeRestore}
                  onChange={(e) => onBackupEnvBeforeRestoreChange(e.target.checked)}
                  className="mt-0.5 h-4 w-4 accent-[var(--color-primary,#00A0FF)] rounded shrink-0"
                />
                <div className="min-w-0 space-y-0.5">
                  <span className="block text-xs font-bold text-[var(--color-title,#0E284D)]">
                    {txt.backupEnvLabel}
                  </span>
                  <span className="block text-[11px] text-[var(--color-muted,#475E7A)] leading-relaxed">
                    {txt.backupEnvDesc}
                  </span>
                </div>
              </label>
            )}
          </div>
        </Card>
      )}

      {/* Optional Archive Cleanup Selector */}
      {onArchiveCleanupModeChange && (
        <Card data-testid="step3-archive-cleanup-card" className="space-y-3">
          <div>
            <h3 className="text-xs font-extrabold text-[var(--color-title,#0E284D)] flex items-center gap-1.5">
              <Trash2 className="w-4 h-4 text-[var(--color-primary,#00A0FF)]" />
              {txt.archiveCleanupTitle}
            </h3>
            <p className="text-[11px] text-[var(--color-muted,#475E7A)] mt-0.5">
              {txt.archiveCleanupDesc}
            </p>
          </div>

          <div className="grid grid-cols-1 md:grid-cols-3 gap-2.5">
            {cleanupModeOptions.map((opt) => {
              const isStreaming = opt === 'streaming_reclaim';
              const disabled = isStreaming && !streamingAllowed;
              const selected = archiveCleanupMode === opt;
              const copy = txt.archiveCleanupModes[opt];

              return (
                <button
                  key={opt}
                  type="button"
                  disabled={disabled}
                  data-testid={`cleanup-mode-${opt}`}
                  onClick={() => {
                    if (disabled) return;
                    onArchiveCleanupModeChange(opt);
                    if (opt !== 'streaming_reclaim' && onStreamingConfirmedChange) {
                      onStreamingConfirmedChange(false);
                    }
                  }}
                  className={cn(
                    'text-start p-3 rounded-xl border transition-all space-y-1.5 flex flex-col justify-between',
                    disabled
                      ? 'opacity-60 cursor-not-allowed border-[var(--surface-border,#DDE7F3)] bg-slate-100/60 dark:bg-slate-900/30'
                      : selected
                        ? isStreaming
                          ? 'border-rose-500 bg-rose-500/10 ring-2 ring-rose-500/20'
                          : 'border-[var(--color-primary,#00A0FF)] bg-[#00A0FF]/10 ring-2 ring-[#00A0FF]/20'
                        : 'border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/40 dark:bg-slate-900/40 hover:border-[var(--color-primary,#00A0FF)]/50'
                  )}
                >
                  <div className="space-y-1">
                    <div className="flex items-start justify-between gap-2">
                      <span className="text-xs font-bold text-[var(--color-title,#0E284D)]">
                        {copy.title}
                      </span>
                      <span
                        className={cn(
                          'w-4 h-4 rounded-full border-2 flex items-center justify-center shrink-0 mt-0.5',
                          selected
                            ? isStreaming
                              ? 'border-rose-500'
                              : 'border-[var(--color-primary,#00A0FF)]'
                            : 'border-slate-400'
                        )}
                      >
                        {selected && (
                          <span
                            className={cn(
                              'w-2 h-2 rounded-full',
                              isStreaming
                                ? 'bg-rose-500'
                                : 'bg-[var(--color-primary,#00A0FF)]'
                            )}
                          />
                        )}
                      </span>
                    </div>
                    <p className="text-[11px] text-[var(--color-muted,#475E7A)] leading-relaxed">
                      {copy.desc}
                    </p>
                  </div>

                  {disabled && (
                    <div className="pt-1 space-y-1">
                      <Badge variant="warning" className="text-[10px]">
                        {txt.streamingDisabledBadge}
                      </Badge>
                      <p className="text-[10px] text-amber-700 dark:text-amber-300 leading-snug">
                        {streamingDisableReason}
                      </p>
                    </div>
                  )}
                </button>
              );
            })}
          </div>

          {/* Streaming Reclaim Space Savings + Mandatory Red Warning */}
          {archiveCleanupMode === 'streaming_reclaim' && streamingAllowed && (
            <div className="space-y-2.5 pt-1">
              {(report.streamingPeakRequiredBytes !== undefined ||
                report.streamingSavingsBytes !== undefined) && (
                <div className="flex flex-wrap items-center gap-2 text-xs p-2.5 rounded-xl border border-emerald-500/30 bg-emerald-500/10 text-emerald-800 dark:text-emerald-200">
                  {report.streamingPeakRequiredBytes !== undefined && (
                    <Badge variant="neutral">
                      {txt.streamingPeakLabel}:{' '}
                      <BidiBytes bytes={report.streamingPeakRequiredBytes} lang={language} />
                    </Badge>
                  )}
                  {report.streamingSavingsBytes !== undefined &&
                    report.streamingSavingsBytes > 0 && (
                      <Badge variant="success">
                        {txt.streamingSavedLabel}:{' '}
                        <BidiBytes bytes={report.streamingSavingsBytes} lang={language} />
                      </Badge>
                    )}
                </div>
              )}

              <div
                data-testid="step3-streaming-warning"
                className="rounded-xl border-2 border-rose-500/60 bg-rose-500/10 p-3.5 space-y-2.5"
              >
                <div className="flex items-start gap-2.5">
                  <AlertTriangle className="w-5 h-5 text-rose-600 dark:text-rose-400 shrink-0 mt-0.5" />
                  <div className="min-w-0 space-y-0.5">
                    <h4 className="text-xs font-black text-rose-800 dark:text-rose-200">
                      {txt.streamingWarningTitle}
                    </h4>
                    <p className="text-[11px] font-semibold text-rose-700 dark:text-rose-300 leading-relaxed">
                      {txt.streamingWarningDesc}
                    </p>
                  </div>
                </div>
                {onStreamingConfirmedChange && (
                  <label className="flex items-start gap-2 pt-2 border-t border-rose-500/30 cursor-pointer">
                    <input
                      type="checkbox"
                      data-testid="step3-streaming-confirm-checkbox"
                      checked={streamingConfirmed}
                      onChange={(e) => onStreamingConfirmedChange(e.target.checked)}
                      className="mt-0.5 h-4 w-4 accent-rose-600 rounded shrink-0"
                    />
                    <span className="text-xs font-bold text-rose-900 dark:text-rose-100 leading-snug">
                      {txt.streamingConfirmLabel}
                    </span>
                  </label>
                )}
              </div>
            </div>
          )}
        </Card>
      )}

      {/* Optional Visual Studio .vsconfig auto-apply & WSL2 import helpers */}
      {vsconfigJson && vsconfigJson.trim().length > 0 && (
        <VsConfigApplyCard vsconfigJson={vsconfigJson} language={language} />
      )}
      {manifestApps.some(
        (a) =>
          a.recipeId === 'docker' ||
          a.name.toLowerCase().includes('docker') ||
          a.name.toLowerCase().includes('wsl')
      ) && <WslDistrosCard language={language} mode="import" />}

      {/* Warnings */}
      {report.warnings.length > 0 && (
        <Card className="border-amber-500/35 bg-amber-500/[0.05] space-y-2">
          <h3 className="text-xs font-extrabold text-amber-800 dark:text-amber-300 flex items-center gap-1.5">
            <AlertTriangle className="w-4 h-4 shrink-0" />
            {txt.warningsTitle}
          </h3>
          <ul className="space-y-1 text-xs text-amber-800/90 dark:text-amber-200/90 list-disc list-inside">
            {report.warnings.map((w, i) => (
              <li key={i}>{w}</li>
            ))}
          </ul>
        </Card>
      )}
    </div>
  );
};
