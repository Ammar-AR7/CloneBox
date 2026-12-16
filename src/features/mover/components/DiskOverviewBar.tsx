import React from 'react';
import { useQuery } from '@tanstack/react-query';
import { HardDrive, RefreshCw, AlertTriangle, CheckCircle2 } from 'lucide-react';
import { Badge, Button, Card, ProgressBar } from '@/shared/ui';
import { cloneboxApi } from '@/core/ipc/cloneboxApi';
import { useUIStore } from '@/core/store/useUIStore';
import type { DriveInfo } from '@/types/clonebox';
import { BidiBytes, BidiValue } from '@/shared/utils/format';

export interface DiskOverviewBarProps {
  selectedTargetDrive?: string;
  onSelectDrive?: (drive: DriveInfo) => void;
}

export const DiskOverviewBar: React.FC<DiskOverviewBarProps> = ({
  selectedTargetDrive,
  onSelectDrive,
}) => {
  const language = useUIStore((s) => s.language);
  const isRtl = language === 'ar';

  const {
    data: drives = [],
    isLoading,
    isFetching,
    error,
    refetch,
  } = useQuery({
    queryKey: ['system-drives'],
    queryFn: () => cloneboxApi.getSystemDrives(),
    retry: 1,
  });

  return (
    <Card className="p-4 sm:p-5 space-y-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-2 min-w-0">
          <div className="w-8 h-8 rounded-xl bg-[#00A0FF]/12 border border-[#00A0FF]/25 flex items-center justify-center text-[var(--color-primary,#00A0FF)] shrink-0">
            <HardDrive className="w-4 h-4" />
          </div>
          <div className="min-w-0">
            <h2 className="text-sm font-bold text-[var(--color-title,#0E284D)] truncate">
              {isRtl ? 'نظرة عامة على أقراص النظام' : 'System Drives Overview'}
            </h2>
            <p className="text-[11px] text-[var(--color-muted,#475E7A)] truncate">
              {onSelectDrive
                ? isRtl
                  ? 'انقر على أي قرص لاختياره كوجهة نقل مقترحة'
                  : 'Click any drive to pre-fill it as the target drive'
                : isRtl
                  ? 'المساحة المستخدمة والمتاحة لكل قرص على ويندوز'
                  : 'Used and free capacity across Windows drives'}
            </p>
          </div>
        </div>

        <Button
          variant="outline"
          size="sm"
          onClick={() => void refetch()}
          loading={isFetching}
          className="h-8 text-xs"
        >
          {!isFetching && <RefreshCw className="w-3.5 h-3.5" />}
          <span>{isRtl ? 'تحديث الأقراص' : 'Refresh Drives'}</span>
        </Button>
      </div>

      {isLoading ? (
        <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-3">
          {[1, 2, 3].map((i) => (
            <div
              key={i}
              className="h-24 rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-slate-500/5 animate-pulse"
            />
          ))}
        </div>
      ) : error ? (
        <div className="rounded-xl border border-amber-500/30 bg-amber-500/10 p-3 flex flex-wrap items-center justify-between gap-2 text-xs text-amber-800 dark:text-amber-200">
          <div className="flex items-center gap-2 min-w-0">
            <AlertTriangle className="w-4 h-4 shrink-0" />
            <span className="break-words">
              {error instanceof Error ? error.message : String(error)}
            </span>
          </div>
          <Button variant="outline" size="sm" onClick={() => void refetch()} className="h-7 text-xs">
            {isRtl ? 'إعادة المحاولة' : 'Retry'}
          </Button>
        </div>
      ) : drives.length === 0 ? (
        <p className="text-xs text-[var(--color-muted,#475E7A)] py-2">
          {isRtl ? 'لم يتم اكتشاف أقراص محلية.' : 'No local drives detected.'}
        </p>
      ) : (
        <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-3">
          {drives.map((drive) => {
            const total = Math.max(0, drive.totalBytes);
            const free = Math.max(0, drive.freeBytes);
            const used = Math.max(0, total - free);
            const usedPct = total > 0 ? Math.min(100, Math.round((used / total) * 100)) : 0;
            const freePct = 100 - usedPct;
            const isLow = freePct < 15 || (total > 0 && free < 10 * 1024 * 1024 * 1024);
            const isSelected =
              selectedTargetDrive &&
              drive.letter.toUpperCase().startsWith(selectedTargetDrive.toUpperCase());

            const variant =
              usedPct >= 90
                ? 'danger'
                : usedPct >= 75
                  ? 'warning'
                  : 'primary';

            return (
              <button
                key={drive.letter}
                type="button"
                onClick={() => onSelectDrive?.(drive)}
                disabled={!onSelectDrive}
                className={`text-start rounded-xl border p-3 transition-all min-w-0 ${
                  onSelectDrive ? 'cursor-pointer hover:border-[var(--color-primary,#00A0FF)]/60' : 'cursor-default'
                } ${
                  isSelected
                    ? 'border-[var(--color-primary,#00A0FF)] bg-[#00A0FF]/8 ring-2 ring-[#00A0FF]/20'
                    : 'border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/45 dark:bg-slate-900/40'
                }`}
              >
                <div className="flex items-center justify-between gap-2 mb-2">
                  <div className="flex items-center gap-2 min-w-0">
                    <span className="px-2 py-0.5 rounded-lg text-xs font-black bg-[#00A0FF]/12 text-[var(--color-primary,#00A0FF)] border border-[#00A0FF]/25 shrink-0">
                      {drive.letter}
                    </span>
                    <span className="text-xs font-bold text-[var(--color-title,#0E284D)] truncate">
                      {drive.label || (isRtl ? 'قرص محلي' : 'Local Disk')}
                    </span>
                  </div>
                  <div className="flex items-center gap-1 shrink-0">
                    <Badge variant="neutral" className="text-[10px] px-1.5 py-0">
                      {drive.fileSystem || 'NTFS'}
                    </Badge>
                    {isSelected && <CheckCircle2 className="w-3.5 h-3.5 text-[var(--color-primary,#00A0FF)]" />}
                  </div>
                </div>

                <ProgressBar value={usedPct} variant={variant} size="sm" showPercent={false} />

                <div className="flex items-center justify-between gap-2 mt-2 text-[11px] tabular-nums">
                  <span
                    className={
                      isLow
                        ? 'font-bold text-amber-600 dark:text-amber-400'
                        : 'font-semibold text-[var(--color-title,#0E284D)]'
                    }
                  >
                    {isRtl ? (
                      <>
                        متاح <BidiBytes bytes={free} lang={true} />
                      </>
                    ) : (
                      <>
                        <BidiBytes bytes={free} lang={false} /> free
                      </>
                    )}
                  </span>
                  <span className="text-[var(--color-muted,#475E7A)]">
                    {isRtl ? (
                      <>
                        من <BidiBytes bytes={total} lang={true} /> <BidiValue>({usedPct}%)</BidiValue>
                      </>
                    ) : (
                      <>
                        of <BidiBytes bytes={total} lang={false} /> <BidiValue>({usedPct}%)</BidiValue>
                      </>
                    )}
                  </span>
                </div>
              </button>
            );
          })}
        </div>
      )}
    </Card>
  );
};
