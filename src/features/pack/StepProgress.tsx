import React, { useState } from 'react';
import { useNavigate } from '@tanstack/react-router';
import {
  Archive,
  ArrowLeft,
  CheckCircle2,
  Clock,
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
import type { JobProgressEvent, PackResult } from '@/types/clonebox';
import { formatBytes, formatDurationMs, formatEta, getPackCopy } from './utils';

interface StepProgressProps {
  isPacking: boolean;
  liveProgress: JobProgressEvent | null;
  packResult: PackResult | null;
  packError: string | null;
  onRetry: () => void;
  onBackToSettings: () => void;
  onResetWizard: () => void;
}

export const StepProgress: React.FC<StepProgressProps> = ({
  isPacking,
  liveProgress,
  packResult,
  packError,
  onRetry,
  onBackToSettings,
  onResetWizard,
}) => {
  const language = useUIStore((s) => s.language);
  const addToast = useJobStore((s) => s.addToast);
  const navigate = useNavigate();
  const copy = getPackCopy(language);
  const [cancelling, setCancelling] = useState(false);

  const isCancelled = Boolean(liveProgress?.cancelled);
  const effectiveError = packError || liveProgress?.error || null;

  const handleSafeCancel = async () => {
    const jobId = liveProgress?.jobId;
    if (!jobId) return;
    setCancelling(true);
    try {
      await cloneboxApi.cancelJob({ jobId });
    } catch (err) {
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
  if (!isPacking && packResult) {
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

          {packResult.encrypted && (
            <Badge variant="primary" className="self-start sm:self-center">
              <Lock className="w-3 h-3" />
              <span>{copy.step4.encryptedBadge}</span>
            </Badge>
          )}
        </div>

        {/* Metrics Grid */}
        <div className="grid grid-cols-2 lg:grid-cols-4 gap-3">
          <MetricBox
            icon={<HardDrive className="w-4 h-4 text-[var(--color-primary,#00A0FF)]" />}
            label={copy.step4.uncompressed}
            value={formatBytes(packResult.totalUncompressedBytes)}
          />
          <MetricBox
            icon={<Archive className="w-4 h-4 text-emerald-500" />}
            label={copy.step4.compressed}
            value={`${formatBytes(packResult.totalCompressedBytes)} (${ratioPercent}%)`}
          />
          <MetricBox
            icon={<Layers className="w-4 h-4 text-[var(--color-primary,#00A0FF)]" />}
            label={copy.step4.blocks}
            value={String(packResult.blockCount)}
          />
          <MetricBox
            icon={<Clock className="w-4 h-4 text-[var(--color-primary,#00A0FF)]" />}
            label={copy.step4.duration}
            value={formatDurationMs(packResult.durationMs)}
          />
        </div>

        {packResult.sfxPath && (
          <div className="rounded-xl border border-[#00A0FF]/30 bg-[#00A0FF]/5 px-3.5 py-2.5 flex flex-wrap items-center justify-between gap-2">
            <div className="min-w-0">
              <p className="text-[11px] font-bold text-[var(--color-primary,#00A0FF)]">
                {copy.step4.sfxGenerated}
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
  if (!isPacking && (isCancelled || effectiveError)) {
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
  const ratioPct =
    liveProgress?.compressionRatio !== undefined
      ? `${Math.round(liveProgress.compressionRatio * 100)}%`
      : '--';

  return (
    <Card className="p-5 sm:p-6 space-y-5">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-2.5">
          <div className="w-9 h-9 rounded-xl bg-[#00A0FF]/12 text-[var(--color-primary,#00A0FF)] flex items-center justify-center shrink-0">
            <div className="w-4 h-4 rounded-full border-2 border-current border-t-transparent animate-spin" />
          </div>
          <div>
            <h2 className="text-sm sm:text-base font-extrabold text-[var(--color-title,#0E284D)]">
              {copy.step4.packingTitle}
            </h2>
            <p className="text-xs text-[var(--color-muted,#475E7A)]">
              {liveProgress?.stage || (language === 'ar' ? 'تهيئة التدفق...' : 'Initializing pipeline...')}
            </p>
          </div>
        </div>

        <Button
          variant="danger"
          size="sm"
          disabled={!liveProgress?.jobId || cancelling}
          loading={cancelling}
          onClick={() => void handleSafeCancel()}
        >
          {!cancelling && <Square className="w-3.5 h-3.5" />}
          <span>{cancelling ? copy.step4.cancelling : copy.step4.cancelBtn}</span>
        </Button>
      </div>

      <ProgressBar
        value={percent}
        label={liveProgress?.currentBlock || liveProgress?.currentItem || copy.step4.stage}
        size="lg"
        animated={isPacking}
      />

      <div className="grid grid-cols-2 lg:grid-cols-4 gap-3">
        <MetricBox
          icon={<HardDrive className="w-4 h-4 text-[var(--color-primary,#00A0FF)]" />}
          label={copy.step4.processed}
          value={`${formatBytes(liveProgress?.processedBytes)} / ${formatBytes(
            liveProgress?.totalBytes
          )}`}
        />
        <MetricBox
          icon={<Gauge className="w-4 h-4 text-[var(--color-primary,#00A0FF)]" />}
          label={copy.step4.speed}
          value={
            liveProgress?.speedMbps !== undefined
              ? `${liveProgress.speedMbps.toFixed(1)} MB/s`
              : '--'
          }
        />
        <MetricBox
          icon={<Archive className="w-4 h-4 text-[var(--color-primary,#00A0FF)]" />}
          label={copy.step4.ratio}
          value={ratioPct}
        />
        <MetricBox
          icon={<Clock className="w-4 h-4 text-[var(--color-primary,#00A0FF)]" />}
          label={copy.step4.eta}
          value={formatEta(liveProgress?.etaSeconds)}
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
  value: string;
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
