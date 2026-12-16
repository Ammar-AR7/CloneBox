import React, { useMemo, useState } from 'react';
import { useMutation, useQuery } from '@tanstack/react-query';
import { save } from '@tauri-apps/plugin-dialog';
import {
  Activity,
  CheckCircle2,
  Clock,
  Download,
  Eye,
  FileJson,
  FileSpreadsheet,
  Filter,
  HardDrive,
  RefreshCw,
  Search,
  Slash,
  XCircle,
} from 'lucide-react';
import { Badge, Button, Card, EmptyState, Input, Modal } from '@/shared/ui';
import { cloneboxApi } from '@/core/ipc/cloneboxApi';
import { useUIStore } from '@/core/store/useUIStore';
import { useJobStore } from '@/core/store/useJobStore';
import type { ActivityAction, ActivityLogEntry } from '@/types/clonebox';
import { BidiBytes, BidiDuration } from '@/shared/utils/format';
import { formatDateTime } from '../utils/format';

const ACTION_OPTIONS: Array<{ value: 'all' | ActivityAction; ar: string; en: string }> = [
  { value: 'all', ar: 'جميع العمليات', en: 'All Actions' },
  { value: 'pack', ar: 'تغليف', en: 'Pack' },
  { value: 'restore', ar: 'استعادة', en: 'Restore' },
  { value: 'cache_merge', ar: 'دمج الكاش', en: 'Cache Merge' },
  { value: 'verify', ar: 'تحقق BLAKE3', en: 'Verify' },
  { value: 'move', ar: 'نقل أقراص', en: 'Move' },
  { value: 'purge', ar: 'حذف نظيف', en: 'Purge' },
  { value: 'sfx', ar: 'تصدير EXE', en: 'SFX EXE' },
];

const STATUS_OPTIONS: Array<{
  value: 'all' | ActivityLogEntry['status'];
  ar: string;
  en: string;
}> = [
  { value: 'all', ar: 'كل الحالات', en: 'All Statuses' },
  { value: 'success', ar: 'ناجحة', en: 'Success' },
  { value: 'failed', ar: 'فاشلة', en: 'Failed' },
  { value: 'cancelled', ar: 'ملغاة', en: 'Cancelled' },
];

export const ActivityLogsTab: React.FC = () => {
  const language = useUIStore((s) => s.language);
  const isRtl = language === 'ar';
  const addToast = useJobStore((s) => s.addToast);

  const [actionFilter, setActionFilter] = useState<'all' | ActivityAction>('all');
  const [statusFilter, setStatusFilter] = useState<'all' | ActivityLogEntry['status']>('all');
  const [searchQuery, setSearchQuery] = useState('');
  const [selectedEntry, setSelectedEntry] = useState<ActivityLogEntry | null>(null);

  const {
    data: logs = [],
    isLoading,
    isFetching,
    error,
    refetch,
  } = useQuery({
    queryKey: ['activity-logs'],
    queryFn: () => cloneboxApi.getActivityLogs(),
    retry: 1,
  });

  const filteredLogs = useMemo(() => {
    const q = searchQuery.trim().toLowerCase();
    return logs.filter((entry) => {
      if (actionFilter !== 'all' && entry.action !== actionFilter) return false;
      if (statusFilter !== 'all' && entry.status !== statusFilter) return false;
      if (!q) return true;
      return (
        entry.title.toLowerCase().includes(q) ||
        entry.details.toLowerCase().includes(q) ||
        entry.action.toLowerCase().includes(q) ||
        entry.id.toLowerCase().includes(q)
      );
    });
  }, [logs, actionFilter, statusFilter, searchQuery]);

  const exportMutation = useMutation({
    mutationFn: async (format: 'json' | 'csv') => {
      const targetPath = await save({
        title:
          format === 'json'
            ? isRtl
              ? 'حفظ سجل العمليات كـ JSON'
              : 'Export Activity Logs as JSON'
            : isRtl
              ? 'حفظ سجل العمليات كـ CSV'
              : 'Export Activity Logs as CSV',
        defaultPath: `clonebox-activity-logs.${format}`,
        filters: [
          {
            name: format.toUpperCase(),
            extensions: [format],
          },
        ],
      });
      if (!targetPath) return null;
      return cloneboxApi.exportActivityLogs({ format, targetPath });
    },
    onSuccess: (exportedPath) => {
      if (!exportedPath) return;
      addToast({
        title: isRtl ? 'تم تصدير السجل بنجاح' : 'Activity Logs Exported',
        description: exportedPath,
        variant: 'success',
      });
    },
    onError: (err) => {
      addToast({
        title: isRtl ? 'فشل تصدير السجل' : 'Export Failed',
        description: err instanceof Error ? err.message : String(err),
        variant: 'danger',
      });
    },
  });

  const getActionLabel = (action: ActivityAction) => {
    const found = ACTION_OPTIONS.find((a) => a.value === action);
    return found ? (isRtl ? found.ar : found.en) : action;
  };

  const renderStatusBadge = (status: ActivityLogEntry['status']) => {
    if (status === 'success') {
      return (
        <Badge variant="success" className="text-[10px]">
          <CheckCircle2 className="w-3 h-3" />
          <span>{isRtl ? 'ناجحة' : 'Success'}</span>
        </Badge>
      );
    }
    if (status === 'failed') {
      return (
        <Badge variant="danger" className="text-[10px]">
          <XCircle className="w-3 h-3" />
          <span>{isRtl ? 'فاشلة' : 'Failed'}</span>
        </Badge>
      );
    }
    return (
      <Badge variant="warning" className="text-[10px]">
        <Slash className="w-3 h-3" />
        <span>{isRtl ? 'ملغاة' : 'Cancelled'}</span>
      </Badge>
    );
  };

  return (
    <div className="space-y-4">
      {/* Filter & Export Controls */}
      <Card className="p-4 sm:p-5 space-y-3">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex items-center gap-2 min-w-0">
            <Activity className="w-4 h-4 text-[var(--color-primary,#00A0FF)] shrink-0" />
            <h3 className="text-sm font-bold text-[var(--color-title,#0E284D)] truncate">
              {isRtl
                ? `سجل العمليات (${filteredLogs.length} / ${logs.length})`
                : `Activity Logs (${filteredLogs.length} / ${logs.length})`}
            </h3>
          </div>

          <div className="flex flex-wrap items-center gap-2">
            <Button
              variant="outline"
              size="sm"
              onClick={() => void refetch()}
              loading={isFetching}
            >
              {!isFetching && <RefreshCw className="w-3.5 h-3.5" />}
              <span>{isRtl ? 'تحديث' : 'Refresh'}</span>
            </Button>
            <Button
              variant="outline"
              size="sm"
              disabled={exportMutation.isPending}
              onClick={() => exportMutation.mutate('json')}
            >
              <FileJson className="w-3.5 h-3.5 text-[var(--color-primary,#00A0FF)]" />
              <span>{isRtl ? 'تصدير JSON' : 'Export JSON'}</span>
            </Button>
            <Button
              variant="outline"
              size="sm"
              disabled={exportMutation.isPending}
              onClick={() => exportMutation.mutate('csv')}
            >
              <FileSpreadsheet className="w-3.5 h-3.5 text-emerald-500" />
              <span>{isRtl ? 'تصدير CSV' : 'Export CSV'}</span>
            </Button>
          </div>
        </div>

        {/* Search + Dropdowns */}
        <div className="grid grid-cols-1 sm:grid-cols-12 gap-2.5">
          <div className="sm:col-span-6 relative">
            <Search className="w-4 h-4 text-[var(--color-muted,#475E7A)] absolute top-3 start-3 pointer-events-none" />
            <Input
              value={searchQuery}
              onChange={(e) => setSearchQuery(e.target.value)}
              placeholder={
                isRtl
                  ? 'ابحث في عنوان العملية أو التفاصيل...'
                  : 'Search operation title or details...'
              }
              className="ps-9"
            />
          </div>

          <div className="sm:col-span-3">
            <div className="relative">
              <Filter className="w-3.5 h-3.5 text-[var(--color-muted,#475E7A)] absolute top-3.5 start-3 pointer-events-none" />
              <select
                aria-label={isRtl ? 'تصفية حسب نوع العملية' : 'Filter by action'}
                value={actionFilter}
                onChange={(e) => setActionFilter(e.target.value as 'all' | ActivityAction)}
                className="h-10 w-full rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/70 dark:bg-slate-900/70 ps-8 pe-3 text-xs font-semibold text-[var(--color-title,#0E284D)] focus:border-[var(--color-primary,#00A0FF)] focus:outline-none"
              >
                {ACTION_OPTIONS.map((opt) => (
                  <option key={opt.value} value={opt.value}>
                    {isRtl ? opt.ar : opt.en}
                  </option>
                ))}
              </select>
            </div>
          </div>

          <div className="sm:col-span-3">
            <select
              aria-label={isRtl ? 'تصفية حسب الحالة' : 'Filter by status'}
              value={statusFilter}
              onChange={(e) =>
                setStatusFilter(e.target.value as 'all' | ActivityLogEntry['status'])
              }
              className="h-10 w-full rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/70 dark:bg-slate-900/70 px-3 text-xs font-semibold text-[var(--color-title,#0E284D)] focus:border-[var(--color-primary,#00A0FF)] focus:outline-none"
            >
              {STATUS_OPTIONS.map((opt) => (
                <option key={opt.value} value={opt.value}>
                  {isRtl ? opt.ar : opt.en}
                </option>
              ))}
            </select>
          </div>
        </div>
      </Card>

      {/* Logs List */}
      {isLoading ? (
        <div className="space-y-2.5">
          {[1, 2, 3].map((n) => (
            <div
              key={n}
              className="h-20 rounded-2xl border border-[var(--surface-border,#DDE7F3)] bg-slate-500/5 animate-pulse"
            />
          ))}
        </div>
      ) : error ? (
        <Card className="p-4 border-amber-500/35 bg-amber-500/10 text-xs text-amber-800 dark:text-amber-200 flex flex-wrap items-center justify-between gap-2">
          <span>{error instanceof Error ? error.message : String(error)}</span>
          <Button variant="outline" size="sm" onClick={() => void refetch()}>
            {isRtl ? 'إعادة المحاولة' : 'Retry'}
          </Button>
        </Card>
      ) : filteredLogs.length === 0 ? (
        <Card>
          <EmptyState
            icon={Download}
            title={isRtl ? 'لا توجد سجلات مطابقة' : 'No Matching Activity Logs'}
            description={
              isRtl
                ? 'ستظهر هنا جميع عمليات التغليف والاستعادة والنقل والحذف النظيف فور تنفيذها.'
                : 'Pack, restore, move, verify, and clean purge operations will appear here once executed.'
            }
          />
        </Card>
      ) : (
        <div className="space-y-2.5">
          {filteredLogs.map((entry) => (
            <Card
              key={entry.id}
              className="p-3.5 sm:p-4 hover:border-[var(--color-primary,#00A0FF)]/50 transition-colors"
            >
              <div className="flex flex-col sm:flex-row sm:items-center justify-between gap-3">
                <div className="min-w-0 flex-1 space-y-1">
                  <div className="flex flex-wrap items-center gap-1.5">
                    <Badge variant="primary" className="text-[10px]">
                      {getActionLabel(entry.action)}
                    </Badge>
                    {renderStatusBadge(entry.status)}
                    <span className="text-[11px] text-[var(--color-muted,#475E7A)] inline-flex items-center gap-1">
                      <Clock className="w-3 h-3" />
                      {formatDateTime(entry.timestamp, isRtl)}
                    </span>
                  </div>
                  <h4 className="text-xs sm:text-sm font-bold text-[var(--color-title,#0E284D)] truncate">
                    {entry.title}
                  </h4>
                  {entry.details && (
                    <p className="text-[11px] text-[var(--color-muted,#475E7A)] line-clamp-2 break-words">
                      {entry.details}
                    </p>
                  )}
                </div>

                <div className="flex sm:flex-col items-center sm:items-end justify-between gap-2 shrink-0">
                  <div className="flex items-center gap-3 text-[11px] font-semibold tabular-nums text-[var(--color-muted,#475E7A)]">
                    <span className="inline-flex items-center gap-1">
                      <HardDrive className="w-3 h-3" />
                      <BidiBytes bytes={entry.bytesProcessed} lang={language} />
                    </span>
                    <BidiDuration ms={entry.durationMs} decimalUnderMinute lang={language} />
                  </div>
                  <Button
                    variant="outline"
                    size="sm"
                    onClick={() => setSelectedEntry(entry)}
                    className="h-7 text-[11px]"
                  >
                    <Eye className="w-3.5 h-3.5" />
                    <span>{isRtl ? 'التفاصيل' : 'Details'}</span>
                  </Button>
                </div>
              </div>
            </Card>
          ))}
        </div>
      )}

      {/* Detail Modal */}
      <Modal
        open={Boolean(selectedEntry)}
        onClose={() => setSelectedEntry(null)}
        title={selectedEntry?.title || (isRtl ? 'تفاصيل العملية' : 'Activity Detail')}
        description={
          selectedEntry
            ? `${getActionLabel(selectedEntry.action)} • ${formatDateTime(
                selectedEntry.timestamp,
                isRtl
              )}`
            : undefined
        }
        size="lg"
        footer={
          <Button variant="primary" size="sm" onClick={() => setSelectedEntry(null)}>
            {isRtl ? 'إغلاق' : 'Close'}
          </Button>
        }
      >
        {selectedEntry && (
          <div className="space-y-3 text-xs">
            <div className="grid grid-cols-2 sm:grid-cols-4 gap-2">
              <div className="rounded-xl border border-[var(--surface-border,#DDE7F3)] p-2.5">
                <span className="text-[10px] text-[var(--color-muted,#475E7A)] block">
                  {isRtl ? 'الحالة' : 'Status'}
                </span>
                <div className="mt-1">{renderStatusBadge(selectedEntry.status)}</div>
              </div>
              <div className="rounded-xl border border-[var(--surface-border,#DDE7F3)] p-2.5">
                <span className="text-[10px] text-[var(--color-muted,#475E7A)] block">
                  {isRtl ? 'الحجم المعالج' : 'Bytes Processed'}
                </span>
                <span className="font-bold tabular-nums mt-1 block">
                  <BidiBytes bytes={selectedEntry.bytesProcessed} lang={language} />
                </span>
              </div>
              <div className="rounded-xl border border-[var(--surface-border,#DDE7F3)] p-2.5">
                <span className="text-[10px] text-[var(--color-muted,#475E7A)] block">
                  {isRtl ? 'المدة' : 'Duration'}
                </span>
                <span className="font-bold tabular-nums mt-1 block">
                  <BidiDuration ms={selectedEntry.durationMs} decimalUnderMinute lang={language} />
                </span>
              </div>
              <div className="rounded-xl border border-[var(--surface-border,#DDE7F3)] p-2.5">
                <span className="text-[10px] text-[var(--color-muted,#475E7A)] block">
                  {isRtl ? 'المعرّف' : 'Log ID'}
                </span>
                <span className="font-mono text-[10px] mt-1 block truncate selectable-text">
                  {selectedEntry.id}
                </span>
              </div>
            </div>

            <div className="rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/60 dark:bg-slate-900/60 p-3 space-y-1">
              <span className="text-[11px] font-bold text-[var(--color-title,#0E284D)] block">
                {isRtl ? 'التفاصيل الكاملة:' : 'Full Details:'}
              </span>
              <pre className="whitespace-pre-wrap break-words font-mono text-[11px] text-[var(--color-muted,#475E7A)] selectable-text">
                {selectedEntry.details || (isRtl ? 'لا توجد تفاصيل إضافية.' : 'No additional details.')}
              </pre>
            </div>
          </div>
        )}
      </Modal>
    </div>
  );
};
