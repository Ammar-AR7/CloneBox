import React, { useEffect, useState } from 'react';
import { Eye, EyeOff, KeyRound, Lock } from 'lucide-react';
import { Button, Input, Modal } from '@/shared/ui';
import type { SupportedLanguage } from '@/core/store/useUIStore';
import { getTranslations } from '@/core/i18n/translations';
import { vaultTexts } from '../vaultI18n';

interface VaultPasswordModalProps {
  open: boolean;
  language: SupportedLanguage;
  packageName: string;
  loading?: boolean;
  error?: string | null;
  onSubmit: (password: string) => void;
  onClose: () => void;
}

export const VaultPasswordModal: React.FC<VaultPasswordModalProps> = ({
  open,
  language,
  packageName,
  loading = false,
  error,
  onSubmit,
  onClose,
}) => {
  const txt = vaultTexts[language].passwordModal;
  const common = getTranslations(language).common;
  const [password, setPassword] = useState('');
  const [showPassword, setShowPassword] = useState(false);
  const [localError, setLocalError] = useState<string | null>(null);

  useEffect(() => {
    if (open) {
      setLocalError(null);
      setShowPassword(false);
    } else {
      setPassword('');
    }
  }, [open]);

  const handleSubmit = (e: React.FormEvent) => {
    e.preventDefault();
    if (!password.trim()) {
      setLocalError(txt.required);
      return;
    }
    setLocalError(null);
    onSubmit(password);
  };

  return (
    <Modal
      open={open}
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
          <Button variant="primary" loading={loading} onClick={handleSubmit}>
            <KeyRound className="w-4 h-4" />
            {txt.submit}
          </Button>
        </>
      }
    >
      <form onSubmit={handleSubmit} className="space-y-4">
        <div className="flex items-center gap-2 p-2.5 rounded-xl bg-amber-500/10 border border-amber-500/25 text-xs">
          <Lock className="w-4 h-4 text-amber-500 shrink-0" />
          <span className="font-bold truncate">{packageName}</span>
        </div>

        <div className="relative">
          <Input
            type={showPassword ? 'text' : 'password'}
            label={txt.label}
            placeholder={txt.placeholder}
            value={password}
            onChange={(e) => {
              setPassword(e.target.value);
              if (localError) setLocalError(null);
            }}
            error={localError || error || undefined}
            autoFocus
            className="pe-10"
          />
          <button
            type="button"
            onClick={() => setShowPassword((v) => !v)}
            aria-label={showPassword ? 'Hide password' : 'Show password'}
            className="absolute end-2.5 top-[30px] p-1.5 rounded-lg text-[var(--color-muted,#475E7A)] hover:text-[var(--color-title,#0E284D)] transition-colors"
          >
            {showPassword ? <EyeOff className="w-4 h-4" /> : <Eye className="w-4 h-4" />}
          </button>
        </div>
      </form>
    </Modal>
  );
};
