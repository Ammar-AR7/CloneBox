import React, { useEffect, useState } from 'react';
import { Eye, EyeOff, KeyRound, Lock } from 'lucide-react';
import { Button, Input, Modal } from '@/shared/ui';
import type { SupportedLanguage } from '@/core/store/useUIStore';
import { restoreTexts } from '../restoreI18n';
import { getTranslations } from '@/core/i18n/translations';

interface PasswordModalProps {
  open: boolean;
  language: SupportedLanguage;
  packagePath: string;
  loading?: boolean;
  error?: string | null;
  onSubmit: (password: string) => void;
  onClose: () => void;
}

export const PasswordModal: React.FC<PasswordModalProps> = ({
  open,
  language,
  packagePath,
  loading = false,
  error,
  onSubmit,
  onClose,
}) => {
  const txt = restoreTexts[language].passwordModal;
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

  const handleFormSubmit = (e: React.FormEvent) => {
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
          <Button
            variant="primary"
            loading={loading}
            onClick={handleFormSubmit}
          >
            <KeyRound className="w-4 h-4" />
            {txt.unlock}
          </Button>
        </>
      }
    >
      <form onSubmit={handleFormSubmit} className="space-y-4">
        <div className="flex items-center gap-2.5 p-3 rounded-xl bg-amber-500/10 border border-amber-500/25 text-xs text-amber-800 dark:text-amber-200 min-w-0">
          <Lock className="w-4 h-4 shrink-0 text-amber-500" />
          <span className="truncate font-mono selectable-text" dir="ltr" title={packagePath}>
            {packagePath}
          </span>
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
