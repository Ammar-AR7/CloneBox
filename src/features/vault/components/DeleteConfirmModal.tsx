import React from 'react';
import { Trash2 } from 'lucide-react';
import { Button, Modal } from '@/shared/ui';
import type { SupportedLanguage } from '@/core/store/useUIStore';
import type { VaultPackageSummary } from '@/types/clonebox';
import { getTranslations } from '@/core/i18n/translations';
import { BidiBytes } from '@/shared/utils/format';
import { vaultTexts } from '../vaultI18n';

interface DeleteConfirmModalProps {
  open: boolean;
  language: SupportedLanguage;
  pkg: VaultPackageSummary | null;
  loading?: boolean;
  onConfirm: () => void;
  onClose: () => void;
}

export const DeleteConfirmModal: React.FC<DeleteConfirmModalProps> = ({
  open,
  language,
  pkg,
  loading = false,
  onConfirm,
  onClose,
}) => {
  const txt = vaultTexts[language].deleteModal;
  const common = getTranslations(language).common;

  return (
    <Modal
      open={open && Boolean(pkg)}
      onClose={onClose}
      title={txt.title}
      description={txt.description}
      size="sm"
      closeOnOverlayClick={!loading}
      footer={
        <>
          <Button variant="ghost" onClick={onClose} disabled={loading}>
            {common.cancel}
          </Button>
          <Button variant="danger" loading={loading} onClick={onConfirm}>
            <Trash2 className="w-4 h-4" />
            {txt.confirmBtn}
          </Button>
        </>
      }
    >
      {pkg && (
        <div className="p-3 rounded-xl border border-rose-500/30 bg-rose-500/10 space-y-1 text-xs">
          <p className="font-extrabold text-[var(--color-title,#0E284D)] flex flex-wrap items-center gap-1.5">
            <span>{pkg.packageName}</span>
            <span>(<BidiBytes bytes={pkg.fileSizeBytes} lang={language} />)</span>
          </p>
          <code className="block font-mono text-[11px] break-all text-[var(--color-muted,#475E7A)]" dir="ltr">
            {pkg.path}
          </code>
        </div>
      )}
    </Modal>
  );
};
