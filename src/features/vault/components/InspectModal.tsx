import React from 'react';
import {
  Box,
  Cpu,
  FolderSync,
  Hash,
  Layers,
  Lock,
  Monitor,
  Sparkles,
} from 'lucide-react';
import { Badge, Button, Modal } from '@/shared/ui';
import type { SupportedLanguage } from '@/core/store/useUIStore';
import type { PackageInspection, PackageLayerType } from '@/types/clonebox';
import { getTranslations } from '@/core/i18n/translations';
import { BidiBytes, BidiRatio, BidiValue } from '@/shared/utils/format';
import { normalizeIconSrc } from '@/features/explorer/utils';
import { formatDateTime, vaultTexts } from '../vaultI18n';

interface InspectModalProps {
  open: boolean;
  language: SupportedLanguage;
  inspection: PackageInspection | null;
  onClose: () => void;
  onRestore: (path: string, mode: 'full' | 'cache_merge') => void;
}

const LAYER_BADGE_VARIANT: Record<
  PackageLayerType,
  'primary' | 'success' | 'warning' | 'danger' | 'neutral'
> = {
  runtime: 'primary',
  memory: 'primary',
  cache: 'warning',
  registry: 'danger',
  env: 'success',
  shortcuts: 'neutral',
  icon: 'neutral',
  manifest: 'neutral',
};

export const InspectModal: React.FC<InspectModalProps> = ({
  open,
  language,
  inspection,
  onClose,
  onRestore,
}) => {
  const txt = vaultTexts[language].inspectModal;
  const cardTxt = vaultTexts[language].card;
  const common = getTranslations(language).common;
  const manifest = inspection?.manifest;

  return (
    <Modal
      open={open && Boolean(inspection)}
      onClose={onClose}
      title={manifest ? `${txt.title}: ${manifest.packageName}` : txt.title}
      description={inspection?.path}
      size="xl"
      footer={
        inspection && (
          <div className="flex flex-wrap items-center justify-end gap-2 w-full">
            <Button variant="ghost" onClick={onClose}>
              {common.close}
            </Button>
            <Button
              variant="secondary"
              onClick={() => onRestore(inspection.path, 'cache_merge')}
            >
              <Sparkles className="w-4 h-4" />
              {cardTxt.actions.cacheMerge}
            </Button>
            <Button
              variant="primary"
              onClick={() => onRestore(inspection.path, 'full')}
            >
              <FolderSync className="w-4 h-4" />
              {cardTxt.actions.restore}
            </Button>
          </div>
        )
      }
    >
      {inspection && (
        <div className="space-y-4">
          {manifest && (
            <>
              {/* Metadata Row */}
              <div className="grid grid-cols-2 sm:grid-cols-4 gap-2.5 text-xs">
                <div className="p-2.5 rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/70 dark:bg-slate-900/50">
                  <span className="text-[11px] text-[var(--color-muted,#475E7A)] flex items-center gap-1">
                    <Monitor className="w-3 h-3" />
                    {txt.machine}
                  </span>
                  <p className="font-bold mt-1 truncate">{manifest.machineName}</p>
                </div>
                <div className="p-2.5 rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/70 dark:bg-slate-900/50">
                  <span className="text-[11px] text-[var(--color-muted,#475E7A)] flex items-center gap-1">
                    <Cpu className="w-3 h-3" />
                    {txt.arch}
                  </span>
                  <p className="font-bold mt-1 truncate">{manifest.osArch}</p>
                </div>
                <div className="p-2.5 rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/70 dark:bg-slate-900/50">
                  <span className="text-[11px] text-[var(--color-muted,#475E7A)] block">
                    {txt.fileSize}
                  </span>
                  <p className="font-bold mt-1">
                    <BidiBytes bytes={inspection.fileSizeBytes} lang={language} />
                  </p>
                </div>
                <div className="p-2.5 rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/70 dark:bg-slate-900/50">
                  <span className="text-[11px] text-[var(--color-muted,#475E7A)] block">
                    {txt.createdAt}
                  </span>
                  <p className="font-bold mt-1 truncate">
                    {formatDateTime(manifest.createdAt, language)}
                  </p>
                </div>
              </div>

              {/* Apps Chips */}
              <div className="space-y-1.5">
                <p className="text-xs font-bold text-[var(--color-title,#0E284D)] flex items-center gap-1.5">
                  <Box className="w-3.5 h-3.5 text-[var(--color-primary,#00A0FF)]" />
                  {txt.apps} ({manifest.apps.length})
                </p>
                <div className="flex flex-wrap gap-1.5">
                  {manifest.apps.map((app) => {
                    const iconSrc = normalizeIconSrc(app.iconBase64);
                    return (
                      <Badge key={app.id} variant="neutral" className="inline-flex items-center gap-1.5">
                        {iconSrc && (
                          <img
                            src={iconSrc}
                            alt=""
                            loading="lazy"
                            decoding="async"
                            className="w-3.5 h-3.5 object-contain rounded-sm shrink-0"
                            onError={(e) => {
                              e.currentTarget.style.display = 'none';
                            }}
                          />
                        )}
                        <span>
                          {app.name}
                          {app.version ? ` v${app.version}` : ''}
                        </span>
                      </Badge>
                    );
                  })}
                </div>
              </div>
            </>
          )}

          {/* Layer Blocks List */}
          <div className="space-y-2">
            <div className="flex items-center justify-between gap-2">
              <p className="text-xs font-bold text-[var(--color-title,#0E284D)] flex items-center gap-1.5">
                <Layers className="w-3.5 h-3.5 text-[var(--color-primary,#00A0FF)]" />
                {txt.blocksTitle} ({inspection.blocks.length})
              </p>
              {inspection.encrypted && (
                <Badge variant="warning">
                  <Lock className="w-3 h-3" />
                  AES-256
                </Badge>
              )}
            </div>

            {inspection.blocks.length === 0 ? (
              <p className="text-xs text-[var(--color-muted,#475E7A)]">{txt.noBlocks}</p>
            ) : (
              <div className="space-y-2 max-h-80 overflow-y-auto pe-1">
                {inspection.blocks.map((blk) => {
                  const ratio =
                    blk.uncompressedSize > 0
                      ? Math.round((blk.compressedSize / blk.uncompressedSize) * 100)
                      : 100;
                  return (
                    <div
                      key={blk.key}
                      className="p-3 rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/60 dark:bg-slate-900/40 text-xs space-y-1.5"
                    >
                      <div className="flex flex-wrap items-center justify-between gap-2">
                        <div className="flex flex-wrap items-center gap-1.5 min-w-0">
                          <Badge variant={LAYER_BADGE_VARIANT[blk.layer] || 'neutral'}>
                            {blk.layer}
                          </Badge>
                          <code className="font-mono font-bold text-[var(--color-title,#0E284D)] break-all" dir="ltr">
                            {blk.key}
                          </code>
                          {blk.subkey && (
                            <Badge variant="neutral" className="text-[10px]">
                              {blk.subkey}
                            </Badge>
                          )}
                        </div>
                        <span className="font-bold tabular-nums shrink-0 inline-flex items-center gap-1.5">
                          <BidiRatio
                            processed={blk.compressedSize}
                            total={blk.uncompressedSize}
                            lang={language}
                          />
                          <BidiValue>({ratio}%)</BidiValue>
                        </span>
                      </div>

                      <div className="flex flex-wrap items-center justify-between gap-2 text-[11px] text-[var(--color-muted,#475E7A)]">
                        <span className="flex items-center gap-1 font-mono selectable-text" dir="ltr">
                          <Hash className="w-3 h-3 shrink-0 text-[var(--color-primary,#00A0FF)]" />
                          {blk.blake3 ? `${blk.blake3.slice(0, 24)}…` : '—'}
                        </span>
                        <span className="font-mono tabular-nums" dir="ltr">
                          offset: {blk.offset}
                        </span>
                      </div>
                    </div>
                  );
                })}
              </div>
            )}
          </div>
        </div>
      )}
    </Modal>
  );
};
