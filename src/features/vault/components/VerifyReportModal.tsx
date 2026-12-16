import React from 'react';
import { CheckCircle2, Clock, Hash, Layers, ShieldAlert, XCircle } from 'lucide-react';
import { Badge, Button, Modal } from '@/shared/ui';
import type { SupportedLanguage } from '@/core/store/useUIStore';
import type { VerifyPackageResult } from '@/types/clonebox';
import { getTranslations } from '@/core/i18n/translations';
import { BidiValue } from '@/shared/utils/format';
import { formatDuration, vaultTexts } from '../vaultI18n';

interface VerifyReportModalProps {
  open: boolean;
  language: SupportedLanguage;
  report: VerifyPackageResult | null;
  onClose: () => void;
}

export const VerifyReportModal: React.FC<VerifyReportModalProps> = ({
  open,
  language,
  report,
  onClose,
}) => {
  const txt = vaultTexts[language].verifyModal;
  const common = getTranslations(language).common;

  return (
    <Modal
      open={open && Boolean(report)}
      onClose={onClose}
      title={txt.title}
      description={report?.packagePath}
      size="lg"
      footer={
        <Button variant="primary" onClick={onClose}>
          {common.close}
        </Button>
      }
    >
      {report && (
        <div className="space-y-4">
          {/* Status Banner */}
          <div
            className={`p-4 rounded-2xl border flex items-center justify-between gap-3 ${
              report.valid
                ? 'border-emerald-500/35 bg-emerald-500/10'
                : 'border-rose-500/40 bg-rose-500/10'
            }`}
          >
            <div className="flex items-center gap-3 min-w-0">
              {report.valid ? (
                <CheckCircle2 className="w-7 h-7 text-emerald-500 shrink-0" />
              ) : (
                <XCircle className="w-7 h-7 text-rose-500 shrink-0" />
              )}
              <div className="min-w-0">
                <h3 className="text-sm font-extrabold">
                  {report.valid ? txt.validBadge : txt.invalidBadge}
                </h3>
                {report.valid && (
                  <p className="text-xs text-[var(--color-muted,#475E7A)] mt-0.5">
                    {txt.allPassedMsg}
                  </p>
                )}
              </div>
            </div>
            <Badge variant={report.valid ? 'success' : 'danger'}>
              {report.valid ? txt.passedLabel : txt.failedLabel}
            </Badge>
          </div>

          {/* Metrics */}
          <div className="grid grid-cols-3 gap-2.5 text-xs">
            <div className="p-3 rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/60 dark:bg-slate-900/40">
              <span className="text-[11px] text-[var(--color-muted,#475E7A)] flex items-center gap-1">
                <Layers className="w-3.5 h-3.5" />
                {txt.checkedBlocks}
              </span>
              <p className="text-base font-black mt-1 tabular-nums">{report.checkedBlocks}</p>
            </div>
            <div className="p-3 rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/60 dark:bg-slate-900/40">
              <span className="text-[11px] text-[var(--color-muted,#475E7A)] flex items-center gap-1">
                <ShieldAlert className="w-3.5 h-3.5" />
                {txt.failedCount}
              </span>
              <p className="text-base font-black mt-1 tabular-nums text-rose-600 dark:text-rose-400">
                {report.failedBlocks.length}
              </p>
            </div>
            <div className="p-3 rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/60 dark:bg-slate-900/40">
              <span className="text-[11px] text-[var(--color-muted,#475E7A)] flex items-center gap-1">
                <Clock className="w-3.5 h-3.5" />
                {txt.duration}
              </span>
              <p className="text-base font-black mt-1 tabular-nums">
                <BidiValue>{formatDuration(report.durationMs, language)}</BidiValue>
              </p>
            </div>
          </div>

          {/* Failed Blocks Details */}
          {report.failedBlocks.length > 0 && (
            <div className="space-y-2">
              <p className="text-xs font-bold text-rose-700 dark:text-rose-300">
                {txt.failedBlocksTitle}
              </p>
              <div className="space-y-2 max-h-60 overflow-y-auto pe-1">
                {report.failedBlocks.map((blk) => (
                  <div
                    key={blk.key}
                    className="p-3 rounded-xl border border-rose-500/30 bg-rose-500/[0.04] text-xs space-y-1.5"
                  >
                    <div className="flex items-center justify-between gap-2">
                      <code className="font-mono font-bold break-all" dir="ltr">
                        {blk.key}
                      </code>
                      <Badge variant="danger">{txt.failedLabel}</Badge>
                    </div>
                    <div className="text-[11px] font-mono space-y-0.5 text-[var(--color-muted,#475E7A)]" dir="ltr">
                      <p className="break-all flex items-center gap-1">
                        <Hash className="w-3 h-3 shrink-0" />
                        {txt.expected}: {blk.expectedBlake3}
                      </p>
                      {blk.actualBlake3 && (
                        <p className="break-all text-rose-600 dark:text-rose-400">
                          {txt.actual}: {blk.actualBlake3}
                        </p>
                      )}
                      {blk.error && <p className="text-rose-600 dark:text-rose-400">{blk.error}</p>}
                    </div>
                  </div>
                ))}
              </div>
            </div>
          )}
        </div>
      )}
    </Modal>
  );
};
