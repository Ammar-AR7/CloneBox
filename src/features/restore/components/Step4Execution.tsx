import React, { useEffect, useRef, useState } from 'react';
import {
  Activity,
  Archive,
  Check,
  CheckCircle2,
  Clock,
  Copy,
  Cpu,
  FileCheck2,
  Globe,
  KeyRound,
  Link2,
  Loader2,
  Play,
  RotateCcw,
  ShieldAlert,
  ShieldCheck,
  Sparkles,
  Terminal,
  Trash2,
  Wrench,
  XCircle,
} from 'lucide-react';
import { Badge, Button, Card, Input, ProgressBar, cn } from '@/shared/ui';
import type { SupportedLanguage } from '@/core/store/useUIStore';
import { useJobStore } from '@/core/store/useJobStore';
import { formatDigitalClock } from '@/features/pack/utils';
import { buildManualGuideAndAiPrompt } from '@/core/i18n/portabilityMessages';
import type {
  BrowserFamily,
  BrowserProfileVerificationStatus,
  HealthCheckItem,
  HealthCheckResult,
  JobProgressEvent,
  PackageManifest,
  RestoreResult,
} from '@/types/clonebox';
import { BidiBytes, BidiDuration, BidiRatio, BidiSpeed, BidiValue } from '@/shared/utils/format';
import { restoreTexts } from '../restoreI18n';

interface Step4ExecutionProps {
  language: SupportedLanguage;
  manifest?: PackageManifest;
  running: boolean;
  cancelling: boolean;
  activeJob: JobProgressEvent | null;
  result: RestoreResult | null;
  error: string | null;
  healthCheckResults: HealthCheckResult[];
  runningHealthChecks: boolean;
  onSafeCancel: () => void;
  onRunHealthChecks: (checks: HealthCheckItem[]) => void;
  onRestoreAnother: () => void;
  onGoToVault: () => void;
  standaloneSfxMode?: boolean;
  onCloseInstaller?: () => void;
  onAutoRepairContracts?: () => void;
  autoRepairing?: boolean;
}

const DEFAULT_QUICK_CHECKS: HealthCheckItem[] = [
  { label: 'Flutter SDK', command: 'flutter', args: ['--version'] },
  { label: 'Node.js', command: 'node', args: ['-v'] },
  { label: 'Python', command: 'python', args: ['--version'] },
  { label: 'Rust / Cargo', command: 'cargo', args: ['--version'] },
  { label: 'Git', command: 'git', args: ['--version'] },
];

function parseCommandInput(raw: string): HealthCheckItem | null {
  const trimmed = raw.trim();
  if (!trimmed) return null;
  const parts = trimmed.match(/(?:[^\s"]+|"[^"]*")+/g);
  if (!parts || parts.length === 0) return null;
  const clean = parts.map((p) => p.replace(/^"|"$/g, ''));
  return {
    label: trimmed,
    command: clean[0],
    args: clean.slice(1),
  };
}

export const Step4Execution: React.FC<Step4ExecutionProps> = ({
  language,
  manifest,
  running,
  cancelling,
  activeJob,
  result,
  error,
  healthCheckResults,
  runningHealthChecks,
  onSafeCancel,
  onRunHealthChecks,
  onRestoreAnother,
  onGoToVault,
  standaloneSfxMode = false,
  onCloseInstaller,
  onAutoRepairContracts,
  autoRepairing = false,
}) => {
  const txt = restoreTexts[language].step4;
  const restoreSession = useJobStore((s) => s.restoreSession ?? null);
  const jobStartedAtMs = useJobStore((s) => s.jobStartedAtMs ?? {});
  const [customCmd, setCustomCmd] = useState('');
  const [checksList, setChecksList] = useState<HealthCheckResult[]>(healthCheckResults);
  const [elapsedSeconds, setElapsedSeconds] = useState(0);
  const [copiedUrl, setCopiedUrl] = useState<string | null>(null);
  const [expandedSmokeGuideId, setExpandedSmokeGuideId] = useState<string | null>(null);
  const fallbackStartRef = useRef<number | null>(null);

  const handleCopyActionUrl = (url: string) => {
    try {
      void navigator.clipboard?.writeText(url);
      setCopiedUrl(url);
      window.setTimeout(() => {
        setCopiedUrl((prev) => (prev === url ? null : prev));
      }, 2000);
    } catch {
      // Ignore clipboard failures in restricted environments
    }
  };

  const getBrowserAccent = (family: BrowserFamily) => {
    switch (family) {
      case 'firefox':
        return 'bg-orange-500/15 text-orange-600 dark:text-orange-300 border-orange-500/30';
      case 'edge':
        return 'bg-sky-500/15 text-sky-600 dark:text-sky-300 border-sky-500/30';
      case 'brave':
        return 'bg-amber-500/15 text-amber-600 dark:text-amber-300 border-amber-500/30';
      case 'opera':
        return 'bg-rose-500/15 text-rose-600 dark:text-rose-300 border-rose-500/30';
      case 'vivaldi':
        return 'bg-red-500/15 text-red-600 dark:text-red-300 border-red-500/30';
      default:
        return 'bg-emerald-500/15 text-emerald-600 dark:text-emerald-300 border-emerald-500/30';
    }
  };

  const getBrowserStatusBadge = (status: BrowserProfileVerificationStatus) => {
    if (status === 'portable_ready') {
      return {
        variant: 'success' as const,
        label: `✅ ${txt.browserStatus.portable_ready}`,
      };
    }
    if (status === 'same_machine_ready') {
      return {
        variant: 'success' as const,
        label: `✅ ${txt.browserStatus.same_machine_ready}`,
      };
    }
    if (status === 'relogin_required') {
      return {
        variant: 'warning' as const,
        label: `🔑 ${txt.browserStatus.relogin_required}`,
      };
    }
    return {
      variant: 'danger' as const,
      label: txt.browserStatus.missing_profile,
    };
  };

  const hasRepairableSmokeFailure = Boolean(
    result?.smokeTests?.some((s) => !s.passed && s.repairable)
  );

  const storeStartedAtMs =
    restoreSession?.startedAtMs ??
    (activeJob?.jobId ? jobStartedAtMs[activeJob.jobId] : undefined);

  useEffect(() => {
    if (!running) {
      fallbackStartRef.current = null;
      setElapsedSeconds(0);
      return;
    }
    const originMs = storeStartedAtMs ?? fallbackStartRef.current ?? Date.now();
    if (storeStartedAtMs === undefined && fallbackStartRef.current === null) {
      fallbackStartRef.current = originMs;
    }
    setElapsedSeconds(Math.max(0, Math.floor((Date.now() - originMs) / 1000)));
    const id = window.setInterval(() => {
      setElapsedSeconds(Math.max(0, Math.floor((Date.now() - originMs) / 1000)));
    }, 1000);
    return () => window.clearInterval(id);
  }, [running, storeStartedAtMs]);

  useEffect(() => {
    setChecksList(healthCheckResults);
  }, [healthCheckResults]);

  const suggestedStackChecks: HealthCheckItem[] = React.useMemo(() => {
    if (!manifest) return DEFAULT_QUICK_CHECKS.slice(0, 3);
    const matches: HealthCheckItem[] = [];
    const text = manifest.apps
      .map((a) => `${a.name} ${a.recipeId ?? ''} ${a.id}`)
      .join(' ')
      .toLowerCase();
    if (text.includes('flutter') || text.includes('dart')) {
      matches.push({ label: 'Flutter SDK', command: 'flutter', args: ['--version'] });
    }
    if (text.includes('node') || text.includes('npm')) {
      matches.push({ label: 'Node.js', command: 'node', args: ['-v'] });
    }
    if (text.includes('python') || text.includes('pip')) {
      matches.push({ label: 'Python', command: 'python', args: ['--version'] });
    }
    if (text.includes('rust') || text.includes('cargo')) {
      matches.push({ label: 'Rust / Cargo', command: 'cargo', args: ['--version'] });
    }
    if (text.includes('git')) {
      matches.push({ label: 'Git', command: 'git', args: ['--version'] });
    }
    return matches.length > 0 ? matches : DEFAULT_QUICK_CHECKS.slice(0, 3);
  }, [manifest]);

  const handleRunCustom = (e: React.FormEvent) => {
    e.preventDefault();
    const parsed = parseCommandInput(customCmd);
    if (!parsed) return;
    onRunHealthChecks([parsed]);
  };

  return (
    <div className="space-y-5">
      {/* Live Execution Progress Card */}
      {running && (
        <Card className="space-y-4 border-[var(--color-primary,#00A0FF)]/40">
          <div className="flex flex-wrap items-center justify-between gap-3">
            <div className="flex items-center gap-3 min-w-0">
              <div className="w-10 h-10 rounded-xl bg-[#00A0FF]/15 text-[var(--color-primary,#00A0FF)] flex items-center justify-center shrink-0">
                <Loader2 className="w-5 h-5 animate-spin" />
              </div>
              <div className="min-w-0">
                <h2 className="text-sm font-extrabold text-[var(--color-title,#0E284D)]">
                  {cancelling ? txt.cancelling : txt.runningTitle}
                </h2>
                <p className="text-xs text-[var(--color-muted,#475E7A)] truncate">
                  {activeJob?.stage || '...'}
                </p>
              </div>
            </div>

            <Button
              size="sm"
              variant="danger"
              loading={cancelling}
              disabled={!activeJob?.jobId || cancelling}
              onClick={onSafeCancel}
            >
              {txt.safeCancel}
            </Button>
          </div>

          <ProgressBar
            value={activeJob?.percent ?? 12}
            label={`${txt.stageLabel}: ${activeJob?.stage || 'Preparing...'}`}
            size="lg"
            animated
          />

          {activeJob && (
            <div className="grid grid-cols-2 sm:grid-cols-4 gap-2 text-xs">
              <div className="p-2.5 rounded-xl bg-[var(--background,#F3F7FC)]/70 dark:bg-slate-900/50 border border-[var(--surface-border,#DDE7F3)]">
                <span className="text-[11px] text-[var(--color-muted,#475E7A)] block">
                  {txt.blockLabel}
                </span>
                <span className="font-bold font-mono truncate block">
                  {activeJob.currentBlock || '—'}
                </span>
              </div>
              <div className="p-2.5 rounded-xl bg-[var(--background,#F3F7FC)]/70 dark:bg-slate-900/50 border border-[var(--surface-border,#DDE7F3)]">
                <span className="text-[11px] text-[var(--color-muted,#475E7A)] block">
                  {txt.speedLabel}
                </span>
                <span className="font-bold tabular-nums">
                  {activeJob.speedMbps > 0 ? (
                    <BidiSpeed mbps={activeJob.speedMbps} lang={language} />
                  ) : (
                    '—'
                  )}
                </span>
              </div>
              <div className="p-2.5 rounded-xl bg-[var(--background,#F3F7FC)]/70 dark:bg-slate-900/50 border border-[var(--surface-border,#DDE7F3)]">
                <span className="text-[11px] text-[var(--color-muted,#475E7A)] block">
                  {language === 'ar' ? 'التقدم' : 'Progress'}
                </span>
                <span className="font-bold tabular-nums">
                  <BidiRatio
                    processed={activeJob.processedBytes}
                    total={activeJob.totalBytes}
                    lang={language}
                  />
                </span>
              </div>
              <div className="p-2.5 rounded-xl bg-[var(--background,#F3F7FC)]/70 dark:bg-slate-900/50 border border-[var(--surface-border,#DDE7F3)]">
                <span className="text-[11px] text-[var(--color-muted,#475E7A)] block">
                  {`${txt.etaLabel} • ${txt.elapsedLabel}`}
                </span>
                <span
                  dir={language === 'ar' ? 'rtl' : 'ltr'}
                  style={{ direction: language === 'ar' ? 'rtl' : 'ltr', unicodeBidi: 'isolate' }}
                  className="font-bold inline-flex items-center gap-1.5 [unicode-bidi:isolate] tabular-nums whitespace-nowrap"
                >
                  <span
                    dir="ltr"
                    style={{ direction: 'ltr', unicodeBidi: 'isolate' }}
                    className="inline-block [unicode-bidi:isolate] tabular-nums"
                  >
                    {formatDigitalClock(activeJob.etaSeconds)}
                  </span>
                  <span aria-hidden="true">•</span>
                  <span
                    dir="ltr"
                    style={{ direction: 'ltr', unicodeBidi: 'isolate' }}
                    className="inline-block [unicode-bidi:isolate] tabular-nums"
                  >
                    {formatDigitalClock(elapsedSeconds)}
                  </span>
                </span>
              </div>
            </div>
          )}

          {activeJob?.currentItem && (
            <p className="text-[11px] font-mono text-[var(--color-muted,#475E7A)] truncate" dir="ltr">
              {txt.itemLabel}: {activeJob.currentItem}
            </p>
          )}
        </Card>
      )}

      {/* Rollback Status Banner */}
      {!running && result?.rolledBack && (
        <div className="rounded-2xl border-2 border-amber-500/50 bg-amber-500/12 p-4 flex items-start gap-3">
          <RotateCcw className="w-5 h-5 text-amber-600 dark:text-amber-300 shrink-0 mt-0.5" />
          <div className="min-w-0 flex-1 space-y-1">
            <h3 className="text-sm font-extrabold text-amber-900 dark:text-amber-200">
              {txt.rollbackTitle}
            </h3>
            <p className="text-xs text-amber-800 dark:text-amber-300 leading-relaxed">
              {result.rollbackMessage || txt.rollbackDesc}
            </p>
            {result.error && (
              <p className="text-xs font-mono text-rose-700 dark:text-rose-300 break-words pt-1">
                {result.error}
              </p>
            )}
          </div>
        </div>
      )}

      {/* Completion Summary Card */}
      {!running && (result || error) && (
        <Card
          className={cn(
            'space-y-4',
            result?.success
              ? 'border-emerald-500/40 bg-emerald-500/[0.04]'
              : 'border-rose-500/40 bg-rose-500/[0.04]'
          )}
        >
          <div className="flex flex-wrap items-start justify-between gap-3">
            <div className="flex items-center gap-3 min-w-0">
              {result?.success ? (
                <CheckCircle2 className="w-8 h-8 text-emerald-500 shrink-0" />
              ) : (
                <XCircle className="w-8 h-8 text-rose-500 shrink-0" />
              )}
              <div className="min-w-0">
                <h2 className="text-base font-extrabold text-[var(--color-title,#0E284D)]">
                  {result?.success ? txt.completedSuccess : txt.completedFailed}
                </h2>
                {(error || result?.error) && (
                  <p className="text-xs text-rose-600 dark:text-rose-400 mt-0.5 break-words">
                    {error || result?.error}
                  </p>
                )}
              </div>
            </div>

            <div className="flex flex-wrap items-center gap-2">
              {standaloneSfxMode ? (
                <Button size="sm" variant="primary" onClick={onCloseInstaller}>
                  {txt.closeInstaller}
                </Button>
              ) : (
                <>
                  <Button size="sm" variant="outline" onClick={onGoToVault}>
                    <Archive className="w-3.5 h-3.5" />
                    {txt.goToVault}
                  </Button>
                  <Button size="sm" variant="primary" onClick={onRestoreAnother}>
                    {txt.restoreAnother}
                  </Button>
                </>
              )}
            </div>
          </div>

          {result && (
            <div className="space-y-2.5">
              <div className="grid grid-cols-2 sm:grid-cols-5 gap-2.5">
                <div className="p-3 rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--surface-card,#FFFFFF)] flex items-center gap-2.5">
                  <FileCheck2 className="w-4 h-4 text-[var(--color-primary,#00A0FF)] shrink-0" />
                  <div className="min-w-0">
                    <p className="text-sm font-black tabular-nums">
                      <BidiValue>{result.restoredFilesCount}</BidiValue>
                    </p>
                    <p className="text-[11px] text-[var(--color-muted,#475E7A)] truncate">
                      {txt.filesRestored}
                    </p>
                  </div>
                </div>
                <div className="p-3 rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--surface-card,#FFFFFF)] flex items-center gap-2.5">
                  <KeyRound className="w-4 h-4 text-purple-500 shrink-0" />
                  <div className="min-w-0">
                    <p className="text-sm font-black tabular-nums">
                      <BidiValue>{result.restoredRegistryCount}</BidiValue>
                    </p>
                    <p className="text-[11px] text-[var(--color-muted,#475E7A)] truncate">
                      {txt.registryRestored}
                    </p>
                  </div>
                </div>
                <div className="p-3 rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--surface-card,#FFFFFF)] flex items-center gap-2.5">
                  <Terminal className="w-4 h-4 text-emerald-500 shrink-0" />
                  <div className="min-w-0">
                    <p className="text-sm font-black tabular-nums">
                      <BidiValue>{result.updatedEnvCount}</BidiValue>
                    </p>
                    <p className="text-[11px] text-[var(--color-muted,#475E7A)] truncate">
                      {txt.envUpdated}
                    </p>
                  </div>
                </div>
                <div className="p-3 rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--surface-card,#FFFFFF)] flex items-center gap-2.5">
                  <Link2 className="w-4 h-4 text-sky-500 shrink-0" />
                  <div className="min-w-0">
                    <p className="text-sm font-black tabular-nums">
                      <BidiValue>{result.createdJunctionsCount ?? 0}</BidiValue>
                    </p>
                    <p className="text-[11px] text-[var(--color-muted,#475E7A)] truncate">
                      {txt.junctionsCreated}
                    </p>
                  </div>
                </div>
                <div className="p-3 rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--surface-card,#FFFFFF)] flex items-center gap-2.5">
                  <Clock className="w-4 h-4 text-amber-500 shrink-0" />
                  <div className="min-w-0">
                    <p className="text-sm font-black tabular-nums">
                      <BidiDuration ms={result.durationMs} decimalUnderMinute lang={language} />
                    </p>
                    <p className="text-[11px] text-[var(--color-muted,#475E7A)] truncate">
                      {txt.duration}
                    </p>
                  </div>
                </div>
              </div>
              {result.junctionWarnings && result.junctionWarnings.length > 0 && (
                <div className="rounded-xl border border-amber-500/35 bg-amber-500/10 p-3 text-[11px] text-amber-800 dark:text-amber-200 space-y-1">
                  {result.junctionWarnings.map((w, idx) => (
                    <p key={idx} className="break-words">
                      • {w}
                    </p>
                  ))}
                </div>
              )}

              {/* Outcome Badges: Archive Cleanup, ENV Snapshot, Restore Point */}
              {(result.archiveDeleted ||
                (result.reclaimedBytes ?? 0) > 0 ||
                result.envBackupId ||
                result.restorePointStatus) && (
                <div
                  data-testid="restore-outcome-badges"
                  className="flex flex-wrap items-center gap-2 pt-1"
                >
                  {(result.archiveDeleted || (result.reclaimedBytes ?? 0) > 0) && (
                    <Badge variant="success" className="gap-1.5">
                      <Trash2 className="w-3 h-3" />
                      <span>
                        {txt.archiveDeletedBadge}
                        {(result.reclaimedBytes ?? 0) > 0 ? (
                          <>
                            {' • '}
                            {txt.reclaimedSpaceLabel}:{' '}
                            <BidiBytes bytes={result.reclaimedBytes!} lang={language} />
                          </>
                        ) : null}
                      </span>
                    </Badge>
                  )}
                  {result.envBackupId && (
                    <Badge variant="primary" className="gap-1.5 font-mono text-[10px]">
                      <Terminal className="w-3 h-3" />
                      <span>
                        {txt.envSnapshotLabel}: {result.envBackupId}
                      </span>
                    </Badge>
                  )}
                  {result.restorePointStatus && (
                    <Badge
                      variant={result.restorePointStatus.success ? 'success' : 'warning'}
                      className="gap-1.5"
                    >
                      <ShieldCheck className="w-3 h-3" />
                      <span>
                        {txt.restorePointLabel}:{' '}
                        {language === 'ar'
                          ? result.restorePointStatus.messageAr
                          : result.restorePointStatus.messageEn}
                      </span>
                    </Badge>
                  )}
                </div>
              )}

              {/* Post-Restore PE DLL Dependency Diagnostics */}
              {(result.dllDiagnostics?.length ?? 0) > 0 && (
                <div
                  data-testid="restore-dll-diagnostics"
                  className="rounded-xl border border-amber-500/40 bg-amber-500/10 p-3.5 space-y-2.5"
                >
                  <div className="flex items-center gap-2 text-xs font-extrabold text-amber-900 dark:text-amber-200">
                    <Cpu className="w-4 h-4 text-amber-500 shrink-0" />
                    <span>
                      {language === 'ar'
                        ? 'تشخيص مكتبات التشغيل المفقودة (Missing DLL Diagnostics)'
                        : 'Missing Runtime DLL Diagnostics'}
                    </span>
                  </div>
                  <p className="text-[11px] text-amber-800 dark:text-amber-300 leading-relaxed">
                    {language === 'ar'
                      ? 'تم استعادة الملفات بنجاح، لكن البرامج التالية تحتاج إلى حزم تشغيل إضافية على هذا الجهاز لتعمل دون أخطاء DLL:'
                      : 'Files were restored cleanly, but the executables below require additional system runtime DLLs on this PC:'}
                  </p>
                  <div className="space-y-2">
                    {result.dllDiagnostics!.map((diag, idx) => (
                      <div
                        key={`${diag.appId}-${idx}`}
                        className="rounded-lg border border-amber-500/30 bg-[var(--surface-card,#FFFFFF)] p-2.5 space-y-1.5"
                      >
                        <div className="flex flex-wrap items-center justify-between gap-2">
                          <span className="text-xs font-bold text-[var(--color-title,#0E284D)]">
                            {manifest?.apps.find((a) => a.id === diag.appId)?.name ?? diag.appId}
                          </span>
                          {diag.suggestedRuntime && (
                            <Badge variant="warning" className="text-[10px]">
                              {language === 'ar' ? 'الحزمة المقترحة:' : 'Install:'}{' '}
                              {diag.suggestedRuntime}
                            </Badge>
                          )}
                        </div>
                        <p
                          dir="ltr"
                          className="text-[10px] font-mono text-[var(--color-muted,#475E7A)] truncate"
                        >
                          {diag.executablePath}
                        </p>
                        <div className="flex flex-wrap gap-1.5" dir="ltr">
                          {diag.missingDlls.map((dll) => (
                            <Badge key={dll} variant="danger" className="font-mono text-[10px]">
                              {dll}
                            </Badge>
                          ))}
                        </div>
                      </div>
                    ))}
                  </div>
                </div>
              )}
            </div>
          )}
        </Card>
      )}

      {/* Real Smoke Tests Card */}
      {!running && (result?.smokeTests?.length ?? 0) > 0 && (
        <Card data-testid="step4-smoke-tests-card" className="space-y-3">
          <div className="flex flex-wrap items-center justify-between gap-3">
            <div className="min-w-0">
              <h3 className="text-sm font-extrabold text-[var(--color-title,#0E284D)] flex items-center gap-2">
                <Wrench className="w-4 h-4 text-[var(--color-primary,#00A0FF)]" />
                {txt.smokeTestsTitle} ({result!.smokeTests!.length})
              </h3>
              <p className="text-xs text-[var(--color-muted,#475E7A)] mt-0.5">
                {txt.smokeTestsSubtitle}
              </p>
            </div>
            {hasRepairableSmokeFailure && onAutoRepairContracts && (
              <Button
                size="sm"
                variant="primary"
                data-testid="step4-auto-repair-btn"
                loading={autoRepairing}
                onClick={onAutoRepairContracts}
              >
                <Wrench className="w-3.5 h-3.5" />
                {autoRepairing ? txt.autoRepairingBtn : txt.autoRepairBtn}
              </Button>
            )}
          </div>

          <div className="space-y-2">
            {result!.smokeTests!.map((st) => (
              <div
                key={st.id}
                className={cn(
                  'p-3 rounded-xl border space-y-1.5',
                  st.passed
                    ? 'border-emerald-500/30 bg-emerald-500/[0.04]'
                    : 'border-rose-500/35 bg-rose-500/[0.04]'
                )}
              >
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div className="flex items-center gap-2 min-w-0">
                    {st.passed ? (
                      <CheckCircle2 className="w-4 h-4 text-emerald-500 shrink-0" />
                    ) : (
                      <XCircle className="w-4 h-4 text-rose-500 shrink-0" />
                    )}
                    <span className="text-xs font-bold text-[var(--color-title,#0E284D)]">
                      {st.label}
                    </span>
                  </div>
                  <div className="flex flex-wrap items-center gap-1.5">
                    {!st.passed && st.repairable && (
                      <Badge variant="warning" className="text-[10px]">
                        {txt.repairableBadge}
                      </Badge>
                    )}
                    {st.exitCode !== undefined && (
                      <Badge variant="neutral" className="font-mono text-[10px]">
                        exit {st.exitCode}
                      </Badge>
                    )}
                    <Badge variant={st.passed ? 'success' : 'danger'}>
                      {st.passed ? txt.passed : txt.failed}
                    </Badge>
                  </div>
                </div>
                {st.output && (
                  <pre
                    dir="ltr"
                    className="text-[11px] font-mono p-2.5 rounded-lg bg-slate-950/90 text-slate-100 overflow-x-auto max-h-28 whitespace-pre-wrap break-all selectable-text"
                  >
                    {st.output}
                  </pre>
                )}

                {!st.passed && (() => {
                  const guide = buildManualGuideAndAiPrompt(
                    { kind: 'smoke', check: st, stackName: manifest?.packageName },
                    language
                  );
                  const isGuideOpen = expandedSmokeGuideId === st.id;
                  const aiCopiedKey = `smoke-ai-${st.id}`;
                  return (
                    <div className="pt-1.5 space-y-2 border-t border-rose-500/20">
                      <div className="flex flex-wrap items-center gap-2">
                        <Button
                          size="sm"
                          variant="outline"
                          data-testid={`smoke-guide-toggle-${st.id}`}
                          onClick={() =>
                            setExpandedSmokeGuideId((prev) =>
                              prev === st.id ? null : st.id
                            )
                          }
                          className="h-7 text-[11px]"
                        >
                          <Sparkles className="w-3 h-3" />
                          <span>
                            {language === 'ar'
                              ? 'دليل الإصلاح + برومبت AI'
                              : 'Fix Guide + AI Prompt'}
                          </span>
                        </Button>
                        <Button
                          size="sm"
                          variant="secondary"
                          data-testid={`smoke-copy-ai-${st.id}`}
                          onClick={() => {
                            try {
                              void navigator.clipboard?.writeText(guide.aiPrompt);
                            } catch {
                              // Ignore clipboard errors in restricted environments
                            }
                            setCopiedUrl(aiCopiedKey);
                            window.setTimeout(() => {
                              setCopiedUrl((prev) => (prev === aiCopiedKey ? null : prev));
                            }, 2000);
                          }}
                          className="h-7 text-[11px]"
                        >
                          {copiedUrl === aiCopiedKey ? (
                            <>
                              <Check className="w-3 h-3 text-emerald-500" />
                              <span>{language === 'ar' ? 'تم النسخ ✓' : 'Copied ✓'}</span>
                            </>
                          ) : (
                            <>
                              <Copy className="w-3 h-3" />
                              <span>
                                {language === 'ar'
                                  ? 'نسخ برومبت AI'
                                  : 'Copy AI Prompt'}
                              </span>
                            </>
                          )}
                        </Button>
                      </div>

                      {isGuideOpen && (
                        <div className="rounded-lg border border-[var(--surface-border,#DDE7F3)] bg-[var(--surface-card,#FFFFFF)] p-2.5 space-y-1.5 text-[11px]">
                          {guide.manualSteps.map((step, idx) => (
                            <div key={`sg-${st.id}-${idx}`} className="space-y-1">
                              <p className="font-bold text-[var(--color-title,#0E284D)]">
                                {idx + 1}. {step.title}
                              </p>
                              {step.command && (
                                <pre
                                  dir="ltr"
                                  className="font-mono text-[10px] bg-slate-950/90 text-slate-100 rounded px-2 py-1 overflow-x-auto whitespace-pre-wrap break-all selectable-text"
                                >
                                  {step.command}
                                </pre>
                              )}
                            </div>
                          ))}
                        </div>
                      )}
                    </div>
                  );
                })()}
              </div>
            ))}
          </div>
        </Card>
      )}

      {/* Browser Account Verification Card */}
      {!running && (result?.browserVerifications?.length ?? 0) > 0 && (
        <Card data-testid="step4-browser-verification-card" className="space-y-3">
          <div>
            <h3 className="text-sm font-extrabold text-[var(--color-title,#0E284D)] flex items-center gap-2">
              <Globe className="w-4 h-4 text-[var(--color-primary,#00A0FF)]" />
              {txt.browserVerificationTitle} ({result!.browserVerifications!.length})
            </h3>
            <p className="text-xs text-[var(--color-muted,#475E7A)] mt-0.5">
              {txt.browserVerificationSubtitle}
            </p>
          </div>

          <div className="grid grid-cols-1 md:grid-cols-2 gap-3">
            {result!.browserVerifications!.map((bv) => {
              const badge = getBrowserStatusBadge(bv.status);
              const checks = [
                { key: 'bookmarks', label: txt.browserItems.bookmarks, ok: bv.bookmarksRestored },
                { key: 'extensions', label: txt.browserItems.extensions, ok: bv.extensionsRestored },
                { key: 'history', label: txt.browserItems.history, ok: bv.historyRestored },
                { key: 'cookies', label: txt.browserItems.cookies, ok: bv.cookiesPresent },
                { key: 'logins', label: txt.browserItems.logins, ok: bv.loginsPresent },
              ];
              return (
                <div
                  key={`${bv.browser}-${bv.profileDirName}`}
                  className="p-3.5 rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/45 dark:bg-slate-900/40 space-y-2.5"
                >
                  <div className="flex flex-wrap items-start justify-between gap-2">
                    <div className="flex items-center gap-2.5 min-w-0">
                      <div
                        className={cn(
                          'w-8 h-8 rounded-lg border flex items-center justify-center text-xs font-black shrink-0 uppercase',
                          getBrowserAccent(bv.browser)
                        )}
                      >
                        {bv.browserName.slice(0, 2)}
                      </div>
                      <div className="min-w-0">
                        <div className="text-xs font-extrabold text-[var(--color-title,#0E284D)] truncate">
                          {bv.browserName} — {bv.displayName}
                        </div>
                        {bv.accountEmail && (
                          <div
                            dir="ltr"
                            className="text-[11px] font-mono text-[var(--color-muted,#475E7A)] truncate"
                          >
                            {bv.accountEmail}
                          </div>
                        )}
                      </div>
                    </div>
                    <Badge variant={badge.variant} className="text-[10px]">
                      {badge.label}
                    </Badge>
                  </div>

                  <p className="text-[11px] text-[var(--color-muted,#475E7A)] leading-relaxed">
                    {language === 'ar' ? bv.messageAr : bv.messageEn}
                  </p>

                  <div className="flex flex-wrap gap-1.5">
                    {checks.map((c) => (
                      <span
                        key={c.key}
                        className={cn(
                          'inline-flex items-center gap-1 px-2 py-0.5 rounded-md border text-[10px] font-semibold',
                          c.ok
                            ? 'border-emerald-500/30 bg-emerald-500/10 text-emerald-700 dark:text-emerald-300'
                            : 'border-[var(--surface-border,#DDE7F3)] bg-transparent text-[var(--color-muted,#475E7A)] opacity-70'
                        )}
                      >
                        {c.ok ? (
                          <CheckCircle2 className="w-3 h-3 shrink-0" />
                        ) : (
                          <XCircle className="w-3 h-3 shrink-0" />
                        )}
                        {c.label}
                      </span>
                    ))}
                  </div>

                  {bv.actionUrl && (
                    <div className="flex items-center justify-between gap-2 pt-1 border-t border-[var(--surface-border,#DDE7F3)]">
                      <code
                        dir="ltr"
                        className="text-[10px] font-mono text-[var(--color-muted,#475E7A)] truncate selectable-text"
                      >
                        {bv.actionUrl}
                      </code>
                      <Button
                        size="sm"
                        variant="ghost"
                        onClick={() => handleCopyActionUrl(bv.actionUrl!)}
                        className="shrink-0 h-7 px-2 text-[11px]"
                      >
                        <Copy className="w-3 h-3" />
                        {copiedUrl === bv.actionUrl ? txt.browserCopied : txt.browserCopyAction}
                      </Button>
                    </div>
                  )}
                </div>
              );
            })}
          </div>
        </Card>
      )}

      {/* Post-Restore Health Check Runner */}
      {!running && (
        <Card className="space-y-4">
          <div className="flex flex-wrap items-center justify-between gap-3">
            <div className="min-w-0">
              <h3 className="text-sm font-extrabold text-[var(--color-title,#0E284D)] flex items-center gap-2">
                <Activity className="w-4 h-4 text-[var(--color-primary,#00A0FF)]" />
                {txt.healthTitle}
              </h3>
              <p className="text-xs text-[var(--color-muted,#475E7A)] mt-0.5">{txt.healthSubtitle}</p>
            </div>
            <Button
              size="sm"
              variant="secondary"
              loading={runningHealthChecks}
              onClick={() => onRunHealthChecks(suggestedStackChecks)}
            >
              <Play className="w-3.5 h-3.5" />
              {txt.runChecksBtn}
            </Button>
          </div>

          {/* Preset Quick Checks + Custom Command */}
          <div className="flex flex-wrap gap-1.5">
            {DEFAULT_QUICK_CHECKS.map((item) => (
              <button
                key={item.label}
                type="button"
                disabled={runningHealthChecks}
                onClick={() => onRunHealthChecks([item])}
                className="inline-flex items-center gap-1.5 px-2.5 py-1 rounded-lg text-xs font-mono border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/70 dark:bg-slate-900/50 hover:border-[var(--color-primary,#00A0FF)] transition-colors disabled:opacity-50"
                dir="ltr"
              >
                <Terminal className="w-3 h-3 text-[var(--color-primary,#00A0FF)]" />
                {item.command} {item.args.join(' ')}
              </button>
            ))}
          </div>

          <form onSubmit={handleRunCustom} className="flex flex-col sm:flex-row gap-2 items-stretch sm:items-end">
            <div className="flex-1 min-w-0">
              <Input
                label={txt.customCmdLabel}
                placeholder={txt.customCmdPlaceholder}
                value={customCmd}
                onChange={(e) => setCustomCmd(e.target.value)}
                dir="ltr"
                className="font-mono text-xs h-9"
              />
            </div>
            <Button
              type="submit"
              size="sm"
              variant="primary"
              loading={runningHealthChecks}
              disabled={!customCmd.trim()}
            >
              <Play className="w-3.5 h-3.5" />
              {txt.runCustomBtn}
            </Button>
          </form>

          {/* Results List */}
          {checksList.length === 0 ? (
            <div className="p-4 rounded-xl border border-dashed border-[var(--surface-border,#DDE7F3)] text-center text-xs text-[var(--color-muted,#475E7A)]">
              {txt.noHealthChecks}
            </div>
          ) : (
            <div className="space-y-2">
              {checksList.map((hc, idx) => (
                <div
                  key={`${hc.command}-${idx}`}
                  className={cn(
                    'p-3 rounded-xl border space-y-1.5',
                    hc.passed
                      ? 'border-emerald-500/30 bg-emerald-500/[0.04]'
                      : 'border-rose-500/35 bg-rose-500/[0.04]'
                  )}
                >
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <div className="flex items-center gap-2 min-w-0">
                      {hc.passed ? (
                        <CheckCircle2 className="w-4 h-4 text-emerald-500 shrink-0" />
                      ) : (
                        <ShieldAlert className="w-4 h-4 text-rose-500 shrink-0" />
                      )}
                      <span className="text-xs font-bold">{hc.label}</span>
                      <code className="text-[11px] font-mono text-[var(--color-muted,#475E7A)]" dir="ltr">
                        ({hc.command})
                      </code>
                    </div>
                    <div className="flex items-center gap-1.5">
                      {hc.exitCode !== undefined && (
                        <Badge variant="neutral" className="font-mono text-[10px]">
                          exit {hc.exitCode}
                        </Badge>
                      )}
                      <Badge variant={hc.passed ? 'success' : 'danger'}>
                        {hc.passed ? txt.passed : txt.failed}
                      </Badge>
                    </div>
                  </div>
                  {hc.output && (
                    <pre
                      dir="ltr"
                      className="text-[11px] font-mono p-2.5 rounded-lg bg-slate-950/90 text-slate-100 overflow-x-auto max-h-32 whitespace-pre-wrap break-all selectable-text"
                    >
                      {hc.output}
                    </pre>
                  )}
                </div>
              ))}
            </div>
          )}
        </Card>
      )}
    </div>
  );
};
