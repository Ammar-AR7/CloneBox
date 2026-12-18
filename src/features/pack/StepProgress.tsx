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
  FolderCheck,
  FolderOpen,
  Gauge,
  HardDrive,
  Layers,
  Lock,
  PackagePlus,
  RefreshCw,
  Square,
  XCircle,
} from 'lucide-react';
import { Badge, Button, Card, ProgressBar } from '@/shared/ui';
import { cloneboxApi } from '@/core/ipc/cloneboxApi';
import { useUIStore } from '@/core/store/useUIStore';
import { useJobStore } from '@/core/store/useJobStore';
import { BidiBytes, BidiDuration, BidiRatio, BidiSpeed, BidiValue } from '@/shared/utils/format';
import type { JobProgressEvent, PackResult } from '@/types/clonebox';
import {
  formatDigitalClock,
  getPackCopy,
} from './utils';

interface StepProgressProps {
  isPacking: boolean;
  liveProgress: JobProgressEvent | null;
  packResult: PackResult | null;
  packError: string | null;
  packageName?: string;
  outputPath?: string;
  onRetry: () => void;
  onBackToSettings: () => void;
  onResetWizard: () => void;
}

export const StepProgress: React.FC<StepProgressProps> = ({
  isPacking,
  liveProgress,
  packResult,
  packError,
  packageName,
  outputPath,
  onRetry,
  onBackToSettings,
  onResetWizard,
}) => {
  const language = useUIStore((s) => s.language);
  const addToast = useJobStore((s) => s.addToast);
  const packSession = useJobStore((s) => s.packSession ?? null);
  const jobStartedAtMs = useJobStore((s) => s.jobStartedAtMs ?? {});
  const cancellingJobId = useJobStore((s) => s.cancellingJobId);
  const setCancellingJobId = useJobStore((s) => s.setCancellingJobId);
  const navigate = useNavigate();
  const copy = getPackCopy(language);
  const [cancelling, setCancelling] = useState(false);
  const [showSkippedFiles, setShowSkippedFiles] = useState(false);
  const [elapsedSeconds, setElapsedSeconds] = useState(0);
  const fallbackStartRef = useRef<number | null>(null);

  const isCancelled = Boolean(liveProgress?.cancelled);
  const effectiveError = packError || liveProgress?.error || null;
  const isRunning =
    isPacking ||
    Boolean(
      liveProgress &&
        !liveProgress.done &&
        !liveProgress.cancelled &&
        !liveProgress.error
    );

  const storeStartedAtMs =
    packSession?.startedAtMs ??
    (liveProgress?.jobId ? jobStartedAtMs[liveProgress.jobId] : undefined);

  useEffect(() => {
    if (!isRunning) {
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
  }, [isRunning, storeStartedAtMs]);
  const isCancelling =
    cancelling || Boolean(liveProgress?.jobId && cancellingJobId === liveProgress.jobId);

  const handleSafeCancel = async () => {
    const jobId = liveProgress?.jobId;
    if (!jobId) return;
    setCancelling(true);
    setCancellingJobId(jobId);
    try {
      await cloneboxApi.cancelJob({ jobId });
    } catch (err) {
      setCancellingJobId(null);
      addToast({
        title: language === 'ar' ? 'تعذر إرسال أمر الإلغاء' : 'Cancel failed',
        description: err instanceof Error ? err.message : String(err),
        variant: 'danger',
      });
    } finally {
      setCancelling(false);
    }
  };

  const handleOpenInExplorer = async (targetPath: string) => {
    try {
      await cloneboxApi.openInExplorer({ path: targetPath });
    } catch (err) {
      addToast({
        title: language === 'ar' ? 'تعذر فتح المجلد' : 'Failed to open Explorer',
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
                    {language === 'ar'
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
            </div>
        </div>

        {/* Metrics Grid */}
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
                    {language === 'ar'
                      ? `تنبيه سلامة الحزمة: تم تخطي ${skippedLockedFiles.length} ملفاً مقفولاً من النظام أثناء التغليف`
                      : `Safety Notice: ${skippedLockedFiles.length} locked/unreadable file(s) were skipped during packing`}
                  </p>
                  <p className="text-[11px] text-amber-800/90 dark:text-amber-300/90 leading-relaxed">
                    {language === 'ar'
                      ? 'هذه الملفات كانت مقفولة حصرياً بواسطة النظام أو برنامج شغال (مثل قواعد بيانات SQLite). الحزمة صالحة لباقي الملفات، ولنقل مطابق 100% أغلق البرنامج ثم أعد التغليف.'
                      : 'These files held exclusive locks by the OS or a running process (such as open SQLite/browser files). The rest of the archive is intact; close the app and re-pack if these files are required.'}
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
                    ? language === 'ar'
                      ? 'إخفاء المسارات'
                      : 'Hide paths'
                    : language === 'ar'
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
          <Button variant="ghost" size="sm" onClick={onResetWizard}>
            <PackagePlus className="w-3.5 h-3.5" />
            <span>{copy.step4.newPackage}</span>
          </Button>

          <div className="flex flex-wrap items-center gap-2">
            <Button
              variant="outline"
              size="sm"
              onClick={() => void handleOpenInExplorer(packResult.packagePath)}
            >
              <FolderOpen className="w-3.5 h-3.5" />
              <span>{copy.step4.openExplorer}</span>
            </Button>
            <Button
              variant="primary"
              size="sm"
              onClick={() => void navigate({ to: '/vault' })}
            >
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
        <div className="flex items-start gap-3">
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
            </h2>
            {effectiveError && (
              <p className="text-xs text-[var(--color-muted,#475E7A)] break-all selectable-text">
                {effectiveError}
              </p>
            )}
          </div>
        </div>

        <div className="flex flex-wrap items-center justify-end gap-2 pt-2 border-t border-[var(--surface-border,#DDE7F3)]">
          <Button variant="outline" size="sm" onClick={onBackToSettings}>
            <ArrowLeft className="w-3.5 h-3.5" />
            <span>{copy.step4.backToSettings}</span>
          </Button>
          <Button variant="primary" size="sm" onClick={onRetry}>
            <RefreshCw className="w-3.5 h-3.5" />
            <span>{copy.step4.retryBtn}</span>
          </Button>
        </div>
      </Card>
    );
  }

  // Running Live Progress State
  const percent = liveProgress?.percent ?? 0;
  const clampedPercent = Math.max(0, Math.min(100, Number.isFinite(percent) ? percent : 0));
  const ratioPct =
    liveProgress?.compressionRatio !== undefined
      ? `${Math.round(liveProgress.compressionRatio * 100)}%`
      : '--';

  return (
    <Card className="p-5 sm:p-6 space-y-5">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-2.5 min-w-0">
          <div className="w-9 h-9 rounded-xl bg-[#00A0FF]/12 text-[var(--color-primary,#00A0FF)] flex items-center justify-center shrink-0">
            <div className="w-4 h-4 rounded-full border-2 border-current border-t-transparent animate-spin" />
          </div>
          <div className="min-w-0">
            <div className="flex flex-wrap items-center gap-2">
              <h2 className="text-sm sm:text-base font-extrabold text-[var(--color-title,#0E284D)]">
                {copy.step4.packingTitle}
                {packageName ? ` (${packageName})` : ''}
              </h2>
              <Badge variant="primary" className="tabular-nums font-extrabold">
                <BidiValue>{Math.round(clampedPercent)}%</BidiValue>
              </Badge>
            </div>
            <p className="text-xs text-[var(--color-muted,#475E7A)]">
              {liveProgress?.stage ||
                (language === 'ar' ? 'تهيئة التدفق...' : 'Initializing pipeline...')}
            </p>
            {outputPath && (
              <p
                dir="ltr"
                className="text-[11px] font-mono text-[var(--color-muted,#475E7A)] truncate max-w-md mt-0.5"
              >
                {outputPath}
              </p>
            )}
          </div>
        </div>

        <Button
          variant="danger"
          size="sm"
          disabled={!liveProgress?.jobId || isCancelling}
          loading={isCancelling}
          onClick={() => void handleSafeCancel()}
        >
          {!isCancelling && <Square className="w-3.5 h-3.5" />}
          <span>{isCancelling ? copy.step4.cancelling : copy.step4.cancelBtn}</span>
        </Button>
      </div>

      <ProgressBar
        value={clampedPercent}
        label={liveProgress?.currentBlock || liveProgress?.currentItem || copy.step4.stage}
        showPercent
        size="lg"
        animated={isRunning}
      />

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
          label={`${copy.step4.eta} • ${language === 'ar' ? 'المنقضي' : 'Elapsed'}`}
          value={
            <span
              dir={language === 'ar' ? 'rtl' : 'ltr'}
              style={{ direction: language === 'ar' ? 'rtl' : 'ltr', unicodeBidi: 'isolate' }}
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
