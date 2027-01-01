import React, { useEffect, useRef, useState } from 'react';
import { useNavigate } from '@tanstack/react-router';
import {
  AlertTriangle,
  Archive,
  ArrowLeft,
  CheckCircle2,
  ChevronDown,
  ChevronUp,
  Clock,
  Cpu,
  FolderCheck,
  FolderOpen,
  Gauge,
  HardDrive,
  Layers,
  Lock,
  PackagePlus,
  Pause,
  Play,
  Plus,
  RefreshCw,
  Square,
  X,
  XCircle,
  Zap,
} from 'lucide-react';
import { Badge, Button, Card, ProgressBar } from '@/shared/ui';
import { cloneboxApi } from '@/core/ipc/cloneboxApi';
import { useUIStore } from '@/core/store/useUIStore';
import { type PackJobSession, useJobStore } from '@/core/store/useJobStore';
import { BidiBytes, BidiDuration, BidiRatio, BidiSpeed, BidiValue } from '@/shared/utils/format';
import type {
  CompressionPolicy,
  JobPriority,
  JobProgressEvent,
  PackResult,
} from '@/types/clonebox';
import { formatDigitalClock, getPackCopy } from './utils';

interface StepProgressProps {
  isPacking: boolean;
  liveProgress: JobProgressEvent | null;
  packResult: PackResult | null;
  packError: string | null;
  packageName?: string;
  outputPath?: string;
  sessions?: PackJobSession[];
  onRetry: () => void;
  onBackToSettings: () => void;
  onResetWizard: () => void;
  onStartNewParallelPack?: () => void;
  onDismissSession?: (jobId: string) => void;
}

export const StepProgress: React.FC<StepProgressProps> = ({
  isPacking,
  liveProgress,
  packResult,
  packError,
  packageName,
  outputPath,
  sessions,
  onRetry,
  onBackToSettings,
  onResetWizard,
  onStartNewParallelPack,
  onDismissSession,
}) => {
  const language = useUIStore((s) => s.language);
  const addToast = useJobStore((s) => s.addToast);
  const navigate = useNavigate();
  const copy = getPackCopy(language);

  const sessionList: PackJobSession[] =
    sessions !== undefined
      ? sessions
      : [
          {
            jobId: liveProgress?.jobId ?? 'single',
            inProgress: isPacking,
            packageName: packageName ?? '',
            outputPath: outputPath ?? '',
            progress: liveProgress,
            result: packResult,
            error: packError,
          },
        ];

  if (sessionList.length === 0 && !isPacking && !packResult && !packError) {
    return (
      <Card
        data-testid="pack-queue-empty"
        className="p-6 text-center space-y-3"
      >
        <p className="text-sm font-bold text-[var(--color-title,#0E284D)]">
          {language === 'ar'
            ? 'لا توجد عمليات تغليف نشطة حالياً'
            : 'No active pack jobs'}
        </p>
        <Button variant="primary" size="sm" onClick={onResetWizard}>
          <Plus className="w-3.5 h-3.5" />
          <span>{language === 'ar' ? 'بدء تغليف جديد' : 'Start New Pack'}</span>
        </Button>
      </Card>
    );
  }

  const activeCount = sessionList.filter((s) => s.inProgress).length;

  return (
    <div className="space-y-4">
      {(onStartNewParallelPack || sessionList.length > 1) && (
        <div className="flex flex-wrap items-center justify-between gap-2 px-1">
          <div className="flex items-center gap-2 text-xs font-bold text-[var(--color-title,#0E284D)]">
            <Layers className="w-4 h-4 text-[var(--color-primary,#00A0FF)]" />
            <span>
              {language === 'ar'
                ? `قائمة التغليف (${activeCount} نشط من أصل ${sessionList.length})`
                : `Pack Queue (${activeCount} active / ${sessionList.length} total)`}
            </span>
          </div>
          {onStartNewParallelPack && (
            <Button
              variant="primary"
              size="sm"
              data-testid="start-new-parallel-pack-btn"
              onClick={onStartNewParallelPack}
            >
              <Plus className="w-3.5 h-3.5" />
              <span>{language === 'ar' ? '+ تغليف حزمة جديدة بالتوازي' : '+ Pack Another Bundle'}</span>
            </Button>
          )}
        </div>
      )}

      <div
        data-testid="pack-queue-cards"
        className={`space-y-4 ${sessionList.length > 1 ? 'max-h-[68vh] overflow-y-auto pe-1' : ''}`}
      >
        {sessionList.map((sess, idx) => (
          <PackJobCard
            key={sess.jobId ?? `${sess.packageName}-${idx}`}
            session={sess}
            isSingle={sessionList.length === 1}
            language={language}
            copy={copy}
            addToast={addToast}
            onNavigateVault={() => void navigate({ to: '/vault' })}
            onRetry={onRetry}
            onBackToSettings={onBackToSettings}
            onResetWizard={onResetWizard}
            onDismiss={
              sess.jobId && onDismissSession && !sess.inProgress
                ? () => onDismissSession(sess.jobId!)
                : undefined
            }
          />
        ))}
      </div>
    </div>
  );
};

interface PackJobCardProps {
  session: PackJobSession;
  isSingle: boolean;
  language: 'ar' | 'en';
  copy: ReturnType<typeof getPackCopy>;
  addToast: ReturnType<typeof useJobStore.getState>['addToast'];
  onNavigateVault: () => void;
  onRetry: () => void;
  onBackToSettings: () => void;
  onResetWizard: () => void;
  onDismiss?: () => void;
}

const PackJobCard: React.FC<PackJobCardProps> = ({
  session,
  isSingle,
  language,
  copy,
  addToast,
  onNavigateVault,
  onRetry,
  onBackToSettings,
  onResetWizard,
  onDismiss,
}) => {
  const isAr = language === 'ar';
  const cancellingJobId = useJobStore((s) => s.cancellingJobId);
  const setCancellingJobId = useJobStore((s) => s.setCancellingJobId);
  const patchPackSession = useJobStore((s) => s.patchPackSession);
  const jobStartedAtMs = useJobStore((s) => s.jobStartedAtMs ?? {});
  const fallbackSessionStart = useJobStore((s) => s.packSession?.startedAtMs);

  const [cancelling, setCancelling] = useState(false);
  const [togglingPause, setTogglingPause] = useState(false);
  const [updatingPriority, setUpdatingPriority] = useState(false);
  const [updatingCompression, setUpdatingCompression] = useState(false);
  const [showSkippedFiles, setShowSkippedFiles] = useState(false);
  const [elapsedSeconds, setElapsedSeconds] = useState(0);
  const fallbackStartRef = useRef<number | null>(null);
  const fallbackPausedAtRef = useRef<number | null>(null);
  const fallbackAccumPausedRef = useRef<number>(0);

  const liveProgress = session.progress ?? null;
  const packResult = session.result;
  const effectiveError = session.error || liveProgress?.error || null;
  const isCancelled = Boolean(liveProgress?.cancelled);
  const isRunning =
    session.inProgress ||
    Boolean(
      !packResult &&
        !effectiveError &&
        !isCancelled &&
        liveProgress &&
        liveProgress.jobType === 'pack' &&
        liveProgress.jobId === session.jobId &&
        !liveProgress.done &&
        !liveProgress.cancelled &&
        !liveProgress.error
    );
  const isPaused = Boolean(session.paused || liveProgress?.paused);
  const effectivePriority: JobPriority =
    session.priority ?? liveProgress?.priority ?? 'normal';
  const effectiveCompressionLevel: number =
    session.compressionLevel ?? liveProgress?.compressionLevel ?? 9;
  const rawLivePolicy = liveProgress?.compressionPolicy;
  const effectiveCompressionPolicy: CompressionPolicy =
    session.compressionPolicy ??
    (rawLivePolicy === 'fast_skip' ||
    rawLivePolicy === 'smart_probe_all' ||
    rawLivePolicy === 'force_compress_all'
      ? rawLivePolicy
      : 'smart_probe_all');
  const activeTier: 'fast' | 'balanced' | 'ultra' =
    effectiveCompressionLevel <= 5
      ? 'fast'
      : effectiveCompressionLevel <= 12
        ? 'balanced'
        : 'ultra';
  const allocatedWorkers = session.allocatedWorkers ?? liveProgress?.allocatedWorkers;
  const jobId = session.jobId && session.jobId !== 'single' ? session.jobId : liveProgress?.jobId;

  const storeStartedAtMs =
    session.startedAtMs ??
    (jobId ? jobStartedAtMs[jobId] : undefined) ??
    fallbackSessionStart;

  useEffect(() => {
    if (!isRunning) {
      fallbackStartRef.current = null;
      fallbackPausedAtRef.current = null;
      fallbackAccumPausedRef.current = 0;
      setElapsedSeconds(0);
      return;
    }
    const originMs = storeStartedAtMs ?? fallbackStartRef.current ?? Date.now();
    if (storeStartedAtMs === undefined && fallbackStartRef.current === null) {
      fallbackStartRef.current = originMs;
    }

    const computeElapsed = (nowMs: number): number => {
      const storeAccum = session.accumulatedPausedMs ?? 0;
      const useFallbackPause =
        session.pausedAtMs === undefined && session.accumulatedPausedMs === undefined;
      const totalPaused = useFallbackPause ? fallbackAccumPausedRef.current : storeAccum;
      const refNow = isPaused
        ? (session.pausedAtMs ?? fallbackPausedAtRef.current ?? nowMs)
        : nowMs;
      return Math.max(0, Math.floor((refNow - originMs - totalPaused) / 1000));
    };

    if (isPaused) {
      if (session.pausedAtMs === undefined && fallbackPausedAtRef.current === null) {
        fallbackPausedAtRef.current = Date.now();
      }
      setElapsedSeconds(computeElapsed(Date.now()));
      // Completely freeze timer while paused — do not start interval
      return;
    }

    if (fallbackPausedAtRef.current !== null) {
      fallbackAccumPausedRef.current += Math.max(0, Date.now() - fallbackPausedAtRef.current);
      fallbackPausedAtRef.current = null;
    }

    setElapsedSeconds(computeElapsed(Date.now()));
    const id = window.setInterval(() => {
      setElapsedSeconds(computeElapsed(Date.now()));
    }, 1000);
    return () => window.clearInterval(id);
  }, [isRunning, isPaused, storeStartedAtMs, session.pausedAtMs, session.accumulatedPausedMs]);

  const isCancelling = cancelling || Boolean(jobId && cancellingJobId === jobId);

  const handleSafeCancel = async () => {
    if (!jobId) return;
    setCancelling(true);
    setCancellingJobId(jobId);
    try {
      await cloneboxApi.cancelJob({ jobId });
    } catch (err) {
      setCancellingJobId(null);
      addToast({
        title: isAr ? 'تعذر إرسال أمر الإلغاء' : 'Cancel failed',
        description: err instanceof Error ? err.message : String(err),
        variant: 'danger',
      });
    } finally {
      setCancelling(false);
    }
  };

  const handleTogglePause = async () => {
    if (!jobId) return;
    setTogglingPause(true);
    try {
      if (isPaused) {
        await cloneboxApi.resumeJob({ jobId });
        patchPackSession(jobId, { paused: false });
      } else {
        await cloneboxApi.pauseJob({ jobId });
        patchPackSession(jobId, { paused: true });
      }
    } catch (err) {
      addToast({
        title: isAr ? 'تعذر تغيير حالة الإيقاف المؤقت' : 'Pause/Resume failed',
        description: err instanceof Error ? err.message : String(err),
        variant: 'danger',
      });
    } finally {
      setTogglingPause(false);
    }
  };

  const handleChangePriority = async (next: JobPriority) => {
    if (!jobId || next === effectivePriority) return;
    setUpdatingPriority(true);
    try {
      await cloneboxApi.setJobPriority({ jobId, priority: next });
      patchPackSession(jobId, { priority: next });
    } catch (err) {
      addToast({
        title: isAr ? 'تعذر تغيير الأولوية' : 'Priority update failed',
        description: err instanceof Error ? err.message : String(err),
        variant: 'danger',
      });
    } finally {
      setUpdatingPriority(false);
    }
  };

  const handleChangeCompressionLevel = async (nextLevel: number, label: string) => {
    if (!jobId) return;
    setUpdatingCompression(true);
    try {
      await cloneboxApi.setJobCompression({ jobId, compressionLevel: nextLevel });
      patchPackSession(jobId, { compressionLevel: nextLevel });
      addToast({
        title: isAr ? `تم التبديل مباشرة إلى ${label}` : `Switched live to ${label}`,
        description: isAr
          ? 'يسري على الكتل القادمة فوراً — الأرشيف يبقى سليماً 100%'
          : 'Applies to upcoming blocks immediately — archive stays 100% valid',
        variant: 'info',
        durationMs: 3200,
      });
    } catch (err) {
      addToast({
        title: isAr ? 'تعذر تبديل مستوى الضغط' : 'Compression switch failed',
        description: err instanceof Error ? err.message : String(err),
        variant: 'danger',
      });
    } finally {
      setUpdatingCompression(false);
    }
  };

  const handleChangeCompressionPolicy = async (nextPolicy: CompressionPolicy) => {
    if (!jobId || nextPolicy === effectiveCompressionPolicy) return;
    setUpdatingCompression(true);
    try {
      await cloneboxApi.setJobCompression({ jobId, compressionPolicy: nextPolicy });
      patchPackSession(jobId, { compressionPolicy: nextPolicy });
      addToast({
        title: isAr ? 'تم تحديث سياسة الضغط مباشرة' : 'Compression policy updated live',
        description: isAr
          ? 'يسري على الكتل القادمة فوراً — الأرشيف يبقى سليماً 100%'
          : 'Applies to upcoming blocks immediately — archive stays 100% valid',
        variant: 'info',
        durationMs: 3200,
      });
    } catch (err) {
      addToast({
        title: isAr ? 'تعذر تحديث سياسة الضغط' : 'Policy update failed',
        description: err instanceof Error ? err.message : String(err),
        variant: 'danger',
      });
    } finally {
      setUpdatingCompression(false);
    }
  };

  const handleOpenInExplorer = async (targetPath: string) => {
    try {
      await cloneboxApi.openInExplorer({ path: targetPath });
    } catch (err) {
      addToast({
        title: isAr ? 'تعذر فتح المجلد' : 'Failed to open Explorer',
        description: err instanceof Error ? err.message : String(err),
        variant: 'danger',
      });
    }
  };

  // Completed State
  if (!isRunning && packResult) {
    const skippedLockedFiles =
      (packResult as PackResult & { skippedLockedFiles?: string[] }).skippedLockedFiles ?? [];
    const ratioPercent = Number.isFinite(packResult.compressionRatio)
      ? Math.round(packResult.compressionRatio * 100)
      : packResult.totalUncompressedBytes > 0
        ? Math.round(
            (1 - packResult.totalCompressedBytes / packResult.totalUncompressedBytes) * 100
          )
        : 0;

    return (
      <Card className="p-5 sm:p-6 space-y-5 border-emerald-500/35">
        <div className="flex flex-col sm:flex-row sm:items-center justify-between gap-3">
          <div className="flex items-center gap-3">
            <div className="w-12 h-12 rounded-2xl bg-emerald-500/15 border border-emerald-500/30 text-emerald-500 flex items-center justify-center shrink-0">
              <CheckCircle2 className="w-6 h-6" />
            </div>
            <div>
              <h2 className="text-base sm:text-lg font-extrabold text-[var(--color-title,#0E284D)]">
                {copy.step4.completedTitle}
                {session.packageName ? ` (${session.packageName})` : ''}
              </h2>
              <p
                dir="ltr"
                className="text-xs font-mono text-[var(--color-muted,#475E7A)] break-all mt-0.5 selectable-text"
              >
                {packResult.packagePath}
              </p>
            </div>
          </div>

          <div className="flex flex-wrap items-center gap-2">
            {(packResult.skippedLockedFiles?.length ?? 0) > 0 && (
              <Badge variant="warning" className="self-start sm:self-center">
                <AlertTriangle className="w-3 h-3" />
                <span>
                  {isAr
                    ? `${packResult.skippedLockedFiles!.length} ملف متخطى`
                    : `${packResult.skippedLockedFiles!.length} skipped`}
                </span>
              </Badge>
            )}
            {packResult.encrypted && (
              <Badge variant="primary" className="self-start sm:self-center">
                <Lock className="w-3 h-3" />
                <span>{copy.step4.encryptedBadge}</span>
              </Badge>
            )}
            {onDismiss && (
              <button
                type="button"
                aria-label={isAr ? 'إغلاق البطاقة' : 'Dismiss card'}
                onClick={onDismiss}
                className="p-1.5 rounded-lg text-[var(--color-muted,#475E7A)] hover:bg-slate-200/60 dark:hover:bg-slate-800"
              >
                <X className="w-4 h-4" />
              </button>
            )}
          </div>
        </div>

        <div className="grid grid-cols-2 lg:grid-cols-5 gap-3">
          <MetricBox
            icon={<HardDrive className="w-4 h-4 text-[var(--color-primary,#00A0FF)]" />}
            label={copy.step4.uncompressed}
            value={<BidiBytes bytes={packResult.totalUncompressedBytes} lang={language} />}
          />
          <MetricBox
            icon={<Archive className="w-4 h-4 text-emerald-500" />}
            label={copy.step4.compressed}
            value={
              <span className="inline-flex items-center gap-1">
                <BidiBytes bytes={packResult.totalCompressedBytes} lang={language} />
                <BidiValue className="text-emerald-600 dark:text-emerald-400">
                  ({ratioPercent}%)
                </BidiValue>
              </span>
            }
          />
          <MetricBox
            icon={<PackagePlus className="w-4 h-4 text-[var(--color-primary,#00A0FF)]" />}
            label={copy.step4.producedFileSize}
            value={
              <BidiBytes
                bytes={packResult.sfxFileBytes ?? packResult.outputFileBytes ?? packResult.totalCompressedBytes}
                lang={language}
              />
            }
          />
          <MetricBox
            icon={<Layers className="w-4 h-4 text-[var(--color-primary,#00A0FF)]" />}
            label={copy.step4.blocks}
            value={<BidiValue>{packResult.blockCount}</BidiValue>}
          />
          <MetricBox
            icon={<Clock className="w-4 h-4 text-[var(--color-primary,#00A0FF)]" />}
            label={copy.step4.duration}
            value={<BidiDuration ms={packResult.durationMs} lang={language} />}
          />
        </div>

        {packResult.cleanupReport && packResult.cleanupReport.mode !== 'none' && (
          <div
            data-testid="pack-cleanup-report-banner"
            className={`rounded-xl border px-3.5 py-2.5 flex items-start gap-2.5 text-xs ${
              packResult.cleanupReport.executed
                ? 'border-emerald-500/35 bg-emerald-500/10 text-emerald-800 dark:text-emerald-200'
                : 'border-amber-500/45 bg-amber-500/10 text-amber-800 dark:text-amber-200'
            }`}
          >
            {packResult.cleanupReport.executed ? (
              <CheckCircle2 className="w-4 h-4 text-emerald-600 dark:text-emerald-400 shrink-0 mt-0.5" />
            ) : (
              <AlertTriangle className="w-4 h-4 text-amber-500 shrink-0 mt-0.5" />
            )}
            <div className="min-w-0 flex-1 space-y-1">
              <p className="font-bold">
                {packResult.cleanupReport.executed
                  ? isAr
                    ? 'تم التحقق من سلامة الحزمة (BLAKE3) وحذف الأصل بنجاح'
                    : 'Archive verified (BLAKE3) & original source cleaned up'
                  : isAr
                    ? 'تم إلغاء حذف الأصل حفاظاً على ملفاتك'
                    : 'Source cleanup aborted to protect your files'}
              </p>
              {packResult.cleanupReport.executed ? (
                <p className="text-[11px] flex flex-wrap items-center gap-x-2 gap-y-0.5">
                  <span className="inline-flex items-center gap-1 font-semibold">
                    <span>{isAr ? 'المساحة المحررة:' : 'Freed:'}</span>
                    <BidiBytes bytes={packResult.cleanupReport.freedBytes} lang={language} />
                  </span>
                  <span>•</span>
                  <span>
                    {isAr
                      ? `${packResult.cleanupReport.deletedPaths.length} مسار`
                      : `${packResult.cleanupReport.deletedPaths.length} path(s)`}
                  </span>
                  {packResult.cleanupReport.deletedRegistryKeys.length > 0 && (
                    <>
                      <span>•</span>
                      <span>
                        {isAr
                          ? `${packResult.cleanupReport.deletedRegistryKeys.length} مفتاح سجل`
                          : `${packResult.cleanupReport.deletedRegistryKeys.length} registry key(s)`}
                      </span>
                    </>
                  )}
                  {packResult.cleanupReport.skippedOrProtected.length > 0 && (
                    <>
                      <span>•</span>
                      <span className="text-amber-700 dark:text-amber-300 font-semibold">
                        {isAr
                          ? `تم تخطي ${packResult.cleanupReport.skippedOrProtected.length} عنصر محمي/مقفول`
                          : `${packResult.cleanupReport.skippedOrProtected.length} protected/locked skipped`}
                      </span>
                    </>
                  )}
                </p>
              ) : (
                <p className="text-[11px] leading-relaxed">
                  {packResult.cleanupReport.error}
                </p>
              )}
            </div>
          </div>
        )}

        {packResult.oversizeSfxRerouted && (
          <div
            data-testid="pack-oversize-rerouted-banner"
            className="rounded-xl border border-amber-500/40 bg-amber-500/10 px-3.5 py-2.5 flex items-start gap-2.5 text-xs"
          >
            <AlertTriangle className="w-4 h-4 text-amber-500 shrink-0 mt-0.5" />
            <div className="min-w-0 space-y-0.5">
              <p className="font-bold text-amber-900 dark:text-amber-200">
                {copy.step4.oversizeReroutedTitle}
              </p>
              <p className="text-[11px] text-amber-800/90 dark:text-amber-300/90 leading-relaxed">
                {copy.step4.oversizeReroutedDesc}
              </p>
            </div>
          </div>
        )}

        {packResult.installerDirPath && (
          <div
            data-testid="pack-result-installer-dir-card"
            className="rounded-xl border border-sky-500/35 bg-sky-500/8 px-3.5 py-3 flex flex-col sm:flex-row sm:items-center justify-between gap-2.5"
          >
            <div className="min-w-0 space-y-1 flex-1">
              <p className="text-[11px] font-bold text-[var(--color-primary,#00A0FF)] flex items-center gap-1.5">
                <FolderCheck className="w-3.5 h-3.5 shrink-0" />
                <span>{copy.step4.installerDirGenerated}</span>
              </p>
              <p dir="ltr" className="text-xs font-mono truncate selectable-text">
                {packResult.installerDirPath}
              </p>
              <p className="text-[11px] text-[var(--color-muted,#475E7A)] leading-relaxed">
                {copy.step4.installerDirHint}
              </p>
            </div>
            <Button
              variant="outline"
              size="sm"
              className="shrink-0 self-start sm:self-center"
              onClick={() => void handleOpenInExplorer(packResult.installerDirPath!)}
            >
              <FolderOpen className="w-3.5 h-3.5" />
              <span>{copy.step4.openExplorer}</span>
            </Button>
          </div>
        )}

        {packResult.sfxPath && (
          <div className="rounded-xl border border-[#00A0FF]/30 bg-[#00A0FF]/5 px-3.5 py-2.5 flex flex-wrap items-center justify-between gap-2">
            <div className="min-w-0">
              <p className="text-[11px] font-bold text-[var(--color-primary,#00A0FF)] flex items-center gap-1.5">
                <span>{copy.step4.sfxGenerated}</span>
                {packResult.sfxFileBytes !== undefined && packResult.sfxPath !== packResult.packagePath && (
                  <Badge variant="neutral" className="text-[10px]">
                    <BidiBytes bytes={packResult.sfxFileBytes} lang={language} />
                  </Badge>
                )}
              </p>
              <p dir="ltr" className="text-xs font-mono truncate selectable-text">
                {packResult.sfxPath}
              </p>
            </div>
            <Button
              variant="outline"
              size="sm"
              onClick={() => void handleOpenInExplorer(packResult.sfxPath!)}
            >
              <FolderOpen className="w-3.5 h-3.5" />
              <span>{copy.step4.openExplorer}</span>
            </Button>
          </div>
        )}

        {skippedLockedFiles.length > 0 && (
          <div
            data-testid="pack-skipped-locked-warning"
            className="rounded-xl border-2 border-amber-500/45 bg-amber-500/12 p-3.5 space-y-2"
          >
            <div className="flex flex-wrap items-start justify-between gap-2">
              <div className="flex items-start gap-2.5 min-w-0 flex-1">
                <AlertTriangle className="w-4 h-4 text-amber-500 shrink-0 mt-0.5" />
                <div className="min-w-0 space-y-0.5">
                  <p className="text-xs font-extrabold text-amber-900 dark:text-amber-200">
                    {isAr
                      ? `تنبيه سلامة الحزمة: تم تخطي ${skippedLockedFiles.length} ملفاً مقفولاً من النظام أثناء التغليف`
                      : `Safety Notice: ${skippedLockedFiles.length} locked/unreadable file(s) were skipped during packing`}
                  </p>
                  <p className="text-[11px] text-amber-800/90 dark:text-amber-300/90 leading-relaxed">
                    {isAr
                      ? 'هذه الملفات كانت مقفولة حصرياً بواسطة النظام أو برنامج شغال (مثل قواعد بيانات SQLite). الحزمة صالحة لباقي الملفات، ولنقل مطابق 100% أغلق البرنامج ثم أعد التغليف.'
                      : 'These files held exclusive locks by the OS or a running process. The rest of the archive is intact; close the app and re-pack if required.'}
                  </p>
                </div>
              </div>
              <button
                type="button"
                onClick={() => setShowSkippedFiles((v) => !v)}
                className="inline-flex items-center gap-1 text-[11px] font-bold text-amber-800 dark:text-amber-200 hover:underline shrink-0"
              >
                <span>
                  {showSkippedFiles
                    ? isAr
                      ? 'إخفاء المسارات'
                      : 'Hide paths'
                    : isAr
                      ? 'عرض المسارات'
                      : 'Show paths'}
                </span>
                {showSkippedFiles ? (
                  <ChevronUp className="w-3.5 h-3.5" />
                ) : (
                  <ChevronDown className="w-3.5 h-3.5" />
                )}
              </button>
            </div>
            {(showSkippedFiles || skippedLockedFiles.length <= 5) && (
              <div
                dir="ltr"
                className="max-h-36 overflow-y-auto rounded-lg border border-amber-500/25 bg-[var(--surface-card,#FFFFFF)]/80 p-2 space-y-1 text-[11px] font-mono text-[var(--color-muted,#475E7A)] selectable-text"
              >
                {skippedLockedFiles.map((filePath, idx) => (
                  <div key={`${filePath}-${idx}`} className="truncate" title={filePath}>
                    {filePath}
                  </div>
                ))}
              </div>
            )}
          </div>
        )}

        <div className="pt-2 border-t border-[var(--surface-border,#DDE7F3)] flex flex-wrap items-center justify-between gap-2">
          {isSingle ? (
            <Button variant="ghost" size="sm" onClick={onResetWizard}>
              <PackagePlus className="w-3.5 h-3.5" />
              <span>{copy.step4.newPackage}</span>
            </Button>
          ) : (
            <span />
          )}

          <div className="flex flex-wrap items-center gap-2">
            <Button
              variant="outline"
              size="sm"
              onClick={() => void handleOpenInExplorer(packResult.packagePath)}
            >
              <FolderOpen className="w-3.5 h-3.5" />
              <span>{copy.step4.openExplorer}</span>
            </Button>
            <Button variant="primary" size="sm" onClick={onNavigateVault}>
              <Archive className="w-3.5 h-3.5" />
              <span>{copy.step4.viewVault}</span>
            </Button>
          </div>
        </div>
      </Card>
    );
  }

  // Cancelled or Error State
  if (!isRunning && (isCancelled || effectiveError)) {
    return (
      <Card
        className={`p-5 sm:p-6 space-y-4 ${
          isCancelled ? 'border-amber-500/35' : 'border-rose-500/35'
        }`}
      >
        <div className="flex items-start justify-between gap-3">
          <div className="flex items-start gap-3 min-w-0 flex-1">
            <div
              className={`w-11 h-11 rounded-2xl flex items-center justify-center shrink-0 ${
                isCancelled
                  ? 'bg-amber-500/15 text-amber-500'
                  : 'bg-rose-500/15 text-rose-500'
              }`}
            >
              <XCircle className="w-6 h-6" />
            </div>
            <div className="min-w-0 flex-1 space-y-1">
              <h2 className="text-base font-extrabold text-[var(--color-title,#0E284D)]">
                {isCancelled ? copy.step4.cancelledTitle : copy.step4.failedTitle}
                {session.packageName ? ` (${session.packageName})` : ''}
              </h2>
              {effectiveError && (
                <p className="text-xs text-[var(--color-muted,#475E7A)] break-all selectable-text">
                  {effectiveError}
                </p>
              )}
            </div>
          </div>
          {onDismiss && (
            <button
              type="button"
              aria-label={isAr ? 'إغلاق البطاقة' : 'Dismiss card'}
              onClick={onDismiss}
              className="p-1.5 rounded-lg text-[var(--color-muted,#475E7A)] hover:bg-slate-200/60 dark:hover:bg-slate-800"
            >
              <X className="w-4 h-4" />
            </button>
          )}
        </div>

        <div className="flex flex-wrap items-center justify-end gap-2 pt-2 border-t border-[var(--surface-border,#DDE7F3)]">
          {isSingle && (
            <>
              <Button variant="outline" size="sm" onClick={onBackToSettings}>
                <ArrowLeft className="w-3.5 h-3.5" />
                <span>{copy.step4.backToSettings}</span>
              </Button>
              <Button variant="primary" size="sm" onClick={onRetry}>
                <RefreshCw className="w-3.5 h-3.5" />
                <span>{copy.step4.retryBtn}</span>
              </Button>
            </>
          )}
        </div>
      </Card>
    );
  }

  // Running / Paused Live Progress State
  const percent = liveProgress?.percent ?? 0;
  const clampedPercent = Math.max(0, Math.min(100, Number.isFinite(percent) ? percent : 0));
  const ratioPct =
    liveProgress?.compressionRatio !== undefined
      ? `${Math.round(liveProgress.compressionRatio * 100)}%`
      : '--';

  return (
    <Card
      data-testid={`pack-job-card-${jobId ?? 'single'}`}
      className={`p-5 sm:p-6 space-y-4 ${isPaused ? 'border-amber-500/45' : ''}`}
    >
      <div className="flex flex-wrap items-start justify-between gap-2.5">
        <div className="flex items-center gap-2.5 min-w-0">
          <div
            className={`w-9 h-9 rounded-xl flex items-center justify-center shrink-0 ${
              isPaused
                ? 'bg-amber-500/15 text-amber-500'
                : 'bg-[#00A0FF]/12 text-[var(--color-primary,#00A0FF)]'
            }`}
          >
            {isPaused ? (
              <Pause className="w-4 h-4" />
            ) : (
              <div className="w-4 h-4 rounded-full border-2 border-current border-t-transparent animate-spin" />
            )}
          </div>
          <div className="min-w-0">
            <div className="flex flex-wrap items-center gap-1.5">
              <h2 className="text-sm sm:text-base font-extrabold text-[var(--color-title,#0E284D)]">
                {isPaused
                  ? isAr
                    ? 'متوقف مؤقتاً'
                    : 'Paused'
                  : copy.step4.packingTitle}
                {session.packageName ? ` (${session.packageName})` : ''}
              </h2>
              <Badge variant={isPaused ? 'warning' : 'primary'} className="tabular-nums font-extrabold">
                <BidiValue>{Math.round(clampedPercent)}%</BidiValue>
              </Badge>
              {allocatedWorkers !== undefined && allocatedWorkers > 0 && !isPaused && (
                <Badge variant="neutral" className="text-[10px] tabular-nums">
                  <Cpu className="w-3 h-3" />
                  <span>
                    {allocatedWorkers} {isAr ? 'خيوط' : 'thr'}
                  </span>
                </Badge>
              )}
              {(session.computeBackend || liveProgress?.computeBackend) && (
                <Badge variant="neutral" className="text-[10px] uppercase">
                  {liveProgress?.computeBackend ?? session.computeBackend}
                </Badge>
              )}
            </div>
            <p className="text-xs text-[var(--color-muted,#475E7A)]">
              {isPaused
                ? isAr
                  ? 'تم إيقاف القراءة والضغط مؤقتاً — 0% استهلاك معالج.'
                  : 'Paused cleanly — zero CPU usage until resumed.'
                : liveProgress?.stage || (isAr ? 'تهيئة التدفق...' : 'Initializing pipeline...')}
            </p>
            {session.outputPath && (
              <p
                dir="ltr"
                className="text-[11px] font-mono text-[var(--color-muted,#475E7A)] truncate max-w-md mt-0.5"
              >
                {session.outputPath}
              </p>
            )}
          </div>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          {jobId && (
            <select
              aria-label={isAr ? 'أولوية الحزمة' : 'Job priority'}
              value={effectivePriority}
              disabled={updatingPriority}
              onChange={(e) => void handleChangePriority(e.target.value as JobPriority)}
              className="h-8 rounded-lg border border-[var(--surface-border,#DDE7F3)] bg-[var(--surface-card,#FFFFFF)] px-2 text-[11px] font-bold text-[var(--color-title,#0E284D)]"
            >
              <option value="low">{isAr ? 'أولوية منخفضة' : 'Low Priority'}</option>
              <option value="normal">{isAr ? 'أولوية عادية' : 'Normal Priority'}</option>
              <option value="high">{isAr ? 'أولوية عالية' : 'High Priority'}</option>
            </select>
          )}

          {jobId && (
            <Button
              variant={isPaused ? 'primary' : 'outline'}
              size="sm"
              loading={togglingPause}
              onClick={() => void handleTogglePause()}
            >
              {!togglingPause && (isPaused ? <Play className="w-3.5 h-3.5" /> : <Pause className="w-3.5 h-3.5" />)}
              <span>{isPaused ? (isAr ? 'استئناف' : 'Resume') : isAr ? 'إيقاف مؤقت' : 'Pause'}</span>
            </Button>
          )}

          <Button
            variant="danger"
            size="sm"
            disabled={!jobId || isCancelling}
            loading={isCancelling}
            onClick={() => void handleSafeCancel()}
          >
            {!isCancelling && <Square className="w-3.5 h-3.5" />}
            <span>{isCancelling ? copy.step4.cancelling : copy.step4.cancelBtn}</span>
          </Button>
        </div>
      </div>

      <ProgressBar
        value={clampedPercent}
        label={liveProgress?.currentBlock || liveProgress?.currentItem || copy.step4.stage}
        showPercent
        size="lg"
        animated={isRunning && !isPaused}
      />

      {jobId && (
        <div
          data-testid={`live-compression-switcher-${jobId}`}
          className="flex flex-wrap items-center justify-between gap-2.5 rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/60 dark:bg-slate-900/40 px-3 py-2"
        >
          <div className="flex flex-wrap items-center gap-2">
            <span className="inline-flex items-center gap-1 text-[11px] font-bold text-[var(--color-muted,#475E7A)]">
              <Zap className="w-3.5 h-3.5 text-[var(--color-primary,#00A0FF)]" />
              <span>{isAr ? 'تبديل الضغط مباشرة:' : 'Live compression:'}</span>
            </span>
            <div className="inline-flex items-center rounded-lg border border-[var(--surface-border,#DDE7F3)] bg-[var(--surface-card,#FFFFFF)] p-0.5 gap-0.5">
              {(
                [
                  { tier: 'fast', level: 3, label: isAr ? 'سريع (L3)' : 'Fast (L3)' },
                  { tier: 'balanced', level: 9, label: isAr ? 'متوازن (L9)' : 'Balanced (L9)' },
                  { tier: 'ultra', level: 17, label: isAr ? 'فائق (L17)' : 'Ultra (L17)' },
                ] as const
              ).map((preset) => {
                const isActive = activeTier === preset.tier;
                return (
                  <button
                    key={preset.tier}
                    type="button"
                    disabled={updatingCompression}
                    aria-pressed={isActive}
                    onClick={() => void handleChangeCompressionLevel(preset.level, preset.label)}
                    className={`px-2.5 py-1 rounded-md text-[11px] font-bold transition-colors disabled:opacity-60 ${
                      isActive
                        ? 'bg-[var(--color-primary,#00A0FF)] text-white shadow-sm'
                        : 'text-[var(--color-title,#0E284D)] hover:bg-slate-200/60 dark:hover:bg-slate-800'
                    }`}
                  >
                    {preset.label}
                  </button>
                );
              })}
            </div>
            <select
              aria-label={isAr ? 'سياسة الضغط المباشرة' : 'Live compression policy'}
              value={effectiveCompressionPolicy}
              disabled={updatingCompression}
              onChange={(e) =>
                void handleChangeCompressionPolicy(e.target.value as CompressionPolicy)
              }
              className="h-7 rounded-lg border border-[var(--surface-border,#DDE7F3)] bg-[var(--surface-card,#FFFFFF)] px-2 text-[11px] font-bold text-[var(--color-title,#0E284D)]"
            >
              <option value="fast_skip">{isAr ? 'تخطي سريع' : 'Fast Skip'}</option>
              <option value="smart_probe_all">{isAr ? 'فحص ذكي' : 'Smart Probe'}</option>
              <option value="force_compress_all">{isAr ? 'ضغط الكل' : 'Compress All'}</option>
            </select>
          </div>
          <span className="text-[10px] font-medium text-[var(--color-muted,#475E7A)]">
            {isAr
              ? 'التبديل فوري للكتل القادمة — الأرشيف يبقى سليماً 100%'
              : 'Applies immediately to upcoming blocks — archive stays 100% valid'}
          </span>
        </div>
      )}

      <div className="grid grid-cols-2 lg:grid-cols-5 gap-3">
        <MetricBox
          icon={<HardDrive className="w-4 h-4 text-[var(--color-primary,#00A0FF)]" />}
          label={copy.step4.processed}
          value={
            <BidiRatio
              processed={liveProgress?.processedBytes}
              total={liveProgress?.totalBytes}
              lang={language}
            />
          }
        />
        <MetricBox
          icon={<PackagePlus className="w-4 h-4 text-emerald-500" />}
          label={copy.step4.compressedLive}
          value={
            liveProgress?.compressedBytes !== undefined ? (
              <BidiBytes bytes={liveProgress.compressedBytes} lang={language} />
            ) : (
              '--'
            )
          }
        />
        <MetricBox
          icon={<Gauge className="w-4 h-4 text-[var(--color-primary,#00A0FF)]" />}
          label={copy.step4.speed}
          value={
            liveProgress?.speedMbps !== undefined ? (
              <BidiSpeed mbps={liveProgress.speedMbps} lang={language} />
            ) : (
              '--'
            )
          }
        />
        <MetricBox
          icon={<Archive className="w-4 h-4 text-[var(--color-primary,#00A0FF)]" />}
          label={copy.step4.ratio}
          value={<BidiValue>{ratioPct}</BidiValue>}
        />
        <MetricBox
          icon={<Clock className="w-4 h-4 text-[var(--color-primary,#00A0FF)]" />}
          label={`${copy.step4.eta} • ${isAr ? 'المنقضي' : 'Elapsed'}`}
          value={
            <span
              dir={isAr ? 'rtl' : 'ltr'}
              style={{ direction: isAr ? 'rtl' : 'ltr', unicodeBidi: 'isolate' }}
              className="inline-flex items-center gap-1.5 [unicode-bidi:isolate] tabular-nums whitespace-nowrap"
            >
              <span
                dir="ltr"
                style={{ direction: 'ltr', unicodeBidi: 'isolate' }}
                className="inline-block [unicode-bidi:isolate] tabular-nums"
              >
                {formatDigitalClock(liveProgress?.etaSeconds)}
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
          }
        />
      </div>

      {liveProgress?.currentItem && (
        <div className="rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/60 dark:bg-slate-900/50 px-3 py-2">
          <span className="text-[10px] font-bold text-[var(--color-muted,#475E7A)] block">
            {copy.step4.currentBlock}
          </span>
          <p dir="ltr" className="text-xs font-mono truncate">
            {liveProgress.currentItem}
          </p>
        </div>
      )}
    </Card>
  );
};

function MetricBox({
  icon,
  label,
  value,
}: {
  icon: React.ReactNode;
  label: string;
  value: React.ReactNode;
}) {
  return (
    <div className="rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/50 dark:bg-slate-900/40 p-3 space-y-1 min-w-0">
      <div className="flex items-center gap-1.5">
        {icon}
        <span className="text-[11px] font-semibold text-[var(--color-muted,#475E7A)] truncate">
          {label}
        </span>
      </div>
      <p className="text-xs sm:text-sm font-extrabold tabular-nums text-[var(--color-title,#0E284D)] truncate">
        {value}
      </p>
    </div>
  );
}
