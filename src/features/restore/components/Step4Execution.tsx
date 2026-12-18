import React, { useEffect, useRef, useState } from 'react';
import {
  Activity,
  Archive,
  CheckCircle2,
  Clock,
  Cpu,
  FileCheck2,
  KeyRound,
  Link2,
  Loader2,
  Play,
  RotateCcw,
  ShieldAlert,
  Terminal,
  XCircle,
} from 'lucide-react';
import { Badge, Button, Card, Input, ProgressBar, cn } from '@/shared/ui';
import type { SupportedLanguage } from '@/core/store/useUIStore';
import { useJobStore } from '@/core/store/useJobStore';
import { formatDigitalClock } from '@/features/pack/utils';
import type {
  HealthCheckItem,
  HealthCheckResult,
  JobProgressEvent,
  PackageManifest,
  RestoreResult,
} from '@/types/clonebox';
import { BidiDuration, BidiRatio, BidiSpeed, BidiValue } from '@/shared/utils/format';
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
}) => {
  const txt = restoreTexts[language].step4;
  const restoreSession = useJobStore((s) => s.restoreSession ?? null);
  const jobStartedAtMs = useJobStore((s) => s.jobStartedAtMs ?? {});
  const [customCmd, setCustomCmd] = useState('');
  const [checksList, setChecksList] = useState<HealthCheckResult[]>(healthCheckResults);
  const [elapsedSeconds, setElapsedSeconds] = useState(0);
  const fallbackStartRef = useRef<number | null>(null);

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
