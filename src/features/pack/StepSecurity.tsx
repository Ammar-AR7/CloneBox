import React, { useState } from 'react';
import { save } from '@tauri-apps/plugin-dialog';
import {
  AlertTriangle,
  CheckCircle2,
  Eye,
  EyeOff,
  FileArchive,
  FolderOutput,
  Gauge,
  Lock,
  ShieldAlert,
  Skull,
  TerminalSquare,
} from 'lucide-react';
import { Badge, Button, Card, Input, PlainTechHint, Switch } from '@/shared/ui';
import { cloneboxApi, isTauriRuntime } from '@/core/ipc/cloneboxApi';
import { useUIStore } from '@/core/store/useUIStore';
import { useJobStore } from '@/core/store/useJobStore';
import type { LockingProcessInfo } from '@/types/clonebox';
import {
  evaluatePasswordStrength,
  getCompressionProfile,
  getPackCopy,
  sanitizePackageName,
} from './utils';

interface StepSecurityProps {
  packageName: string;
  onChangePackageName: (name: string) => void;
  outputPath: string;
  onChangeOutputPath: (path: string) => void;
  compressionLevel: number;
  onChangeCompressionLevel: (level: number) => void;
  encryptWithPassword: boolean;
  onToggleEncryption: (enabled: boolean) => void;
  password: string;
  onChangePassword: (pw: string) => void;
  confirmPassword: string;
  onChangeConfirmPassword: (pw: string) => void;
  exportSfxExe: boolean;
  onToggleExportSfx: (enabled: boolean) => void;
  targetPathsForGuard: string[];
}

export const StepSecurity: React.FC<StepSecurityProps> = ({
  packageName,
  onChangePackageName,
  outputPath,
  onChangeOutputPath,
  compressionLevel,
  onChangeCompressionLevel,
  encryptWithPassword,
  onToggleEncryption,
  password,
  onChangePassword,
  confirmPassword,
  onChangeConfirmPassword,
  exportSfxExe,
  onToggleExportSfx,
  targetPathsForGuard,
}) => {
  const language = useUIStore((s) => s.language);
  const addToast = useJobStore((s) => s.addToast);
  const copy = getPackCopy(language);

  const [showPw, setShowPw] = useState(false);
  const [checkingLocks, setCheckingLocks] = useState(false);
  const [terminatingLocks, setTerminatingLocks] = useState(false);
  const [lockChecked, setLockChecked] = useState(false);
  const [lockingProcesses, setLockingProcesses] = useState<LockingProcessInfo[]>([]);

  const compressionMeta = getCompressionProfile(compressionLevel, language);
  const pwStrength = evaluatePasswordStrength(password, language);
  const passwordMismatch =
    encryptWithPassword && confirmPassword.length > 0 && password !== confirmPassword;

  const handleChooseOutputPath = async () => {
    if (!isTauriRuntime()) {
      addToast({
        title: language === 'ar' ? 'بيئة سطح المكتب مطلوبة' : 'Desktop runtime required',
        description:
          language === 'ar'
            ? 'يمكنك تعديل مسار الحفظ يدوياً في الحقل عند المعاينة في المتصفح.'
            : 'Edit the output path manually when previewing outside Tauri.',
        variant: 'info',
      });
      return;
    }
    try {
      const defaultFile = `${sanitizePackageName(packageName)}.clonebox`;
      const picked = await save({
        title: copy.step3.browseSave,
        defaultPath: outputPath || defaultFile,
        filters: [{ name: 'CloneBox Package', extensions: ['clonebox'] }],
      });
      if (picked) {
        onChangeOutputPath(picked);
      }
    } catch (err) {
      addToast({
        title: language === 'ar' ? 'تعذر اختيار مسار الحفظ' : 'Save dialog failed',
        description: err instanceof Error ? err.message : String(err),
        variant: 'danger',
      });
    }
  };

  const handleCheckLocks = async () => {
    setCheckingLocks(true);
    try {
      const res = await cloneboxApi.checkLockingProcesses({ paths: targetPathsForGuard });
      setLockingProcesses(res);
      setLockChecked(true);
    } catch (err) {
      addToast({
        title: language === 'ar' ? 'تعذر فحص العمليات' : 'Process check failed',
        description: err instanceof Error ? err.message : String(err),
        variant: 'warning',
      });
    } finally {
      setCheckingLocks(false);
    }
  };

  const handleTerminateLocks = async () => {
    if (lockingProcesses.length === 0) return;
    setTerminatingLocks(true);
    try {
      const pids = lockingProcesses.map((p) => p.pid);
      await cloneboxApi.terminateProcesses({ pids });
      const recheck = await cloneboxApi.checkLockingProcesses({ paths: targetPathsForGuard });
      setLockingProcesses(recheck);
      setLockChecked(true);
      if (recheck.length === 0) {
        addToast({
          title: language === 'ar' ? 'تم إغلاق العمليات بأمان' : 'Processes terminated safely',
          variant: 'success',
        });
      }
    } catch (err) {
      addToast({
        title: language === 'ar' ? 'تعذر إنهاء العمليات' : 'Terminate failed',
        description: err instanceof Error ? err.message : String(err),
        variant: 'danger',
      });
    } finally {
      setTerminatingLocks(false);
    }
  };

  return (
    <div className="space-y-4">
      {/* Package Identity & Output Path */}
      <Card className="p-4 sm:p-5 space-y-4">
        <div className="flex items-center gap-2">
          <FileArchive className="w-4 h-4 text-[var(--color-primary,#00A0FF)]" />
          <h2 className="text-sm font-bold text-[var(--color-title,#0E284D)]">
            {copy.step3.packageInfoTitle}
          </h2>
        </div>

        <div className="grid grid-cols-1 md:grid-cols-2 gap-3.5">
          <Input
            label={copy.step3.packageName}
            value={packageName}
            onChange={(e) => onChangePackageName(e.target.value)}
            placeholder="my-dev-bundle"
          />

          <div className="space-y-1.5">
            <label className="block text-xs font-semibold text-[var(--color-title,#0E284D)]">
              {copy.step3.outputPath}
            </label>
            <div className="flex items-center gap-2">
              <Input
                dir="ltr"
                value={outputPath}
                onChange={(e) => onChangeOutputPath(e.target.value)}
                placeholder="C:\Users\...\CloneBox\Vault\bundle.clonebox"
                className="font-mono text-xs"
              />
              <Button
                variant="outline"
                size="md"
                onClick={() => void handleChooseOutputPath()}
                className="shrink-0"
              >
                <FolderOutput className="w-4 h-4" />
                <span>{copy.step3.browseSave}</span>
              </Button>
            </div>
          </div>
        </div>
      </Card>

      {/* Zstd Compression & SFX */}
      <div className="grid grid-cols-1 lg:grid-cols-2 gap-4">
        <Card className="p-4 sm:p-5 space-y-3.5">
          <div className="flex items-center justify-between gap-2">
            <div className="flex items-center gap-2">
              <Gauge className="w-4 h-4 text-[var(--color-primary,#00A0FF)]" />
              <h3 className="text-sm font-bold text-[var(--color-title,#0E284D)]">
                {copy.step3.compressionTitle}
              </h3>
            </div>
            <Badge variant="primary" className="tabular-nums">
              Zstd L{compressionLevel} • {compressionMeta.label}
            </Badge>
          </div>

          <input
            type="range"
            min={1}
            max={19}
            step={1}
            value={compressionLevel}
            onChange={(e) => onChangeCompressionLevel(Number(e.target.value))}
            className="w-full accent-[#00A0FF] cursor-pointer"
          />

          <div className="grid grid-cols-3 gap-2">
            <Button
              variant={compressionLevel <= 5 ? 'primary' : 'outline'}
              size="sm"
              onClick={() => onChangeCompressionLevel(3)}
            >
              {language === 'ar' ? 'سريع (3)' : 'Fast (3)'}
            </Button>
            <Button
              variant={compressionLevel > 5 && compressionLevel <= 12 ? 'primary' : 'outline'}
              size="sm"
              onClick={() => onChangeCompressionLevel(9)}
            >
              {language === 'ar' ? 'متوازن (9)' : 'Balanced (9)'}
            </Button>
            <Button
              variant={compressionLevel > 12 ? 'primary' : 'outline'}
              size="sm"
              onClick={() => onChangeCompressionLevel(17)}
            >
              {language === 'ar' ? 'فائق (17)' : 'Ultra (17)'}
            </Button>
          </div>

          <p className="text-xs text-[var(--color-muted,#475E7A)] leading-relaxed">
            {compressionMeta.description}
          </p>
        </Card>

        <Card className="p-4 sm:p-5 flex flex-col justify-between gap-4">
          <div className="space-y-3">
            <div className="flex items-center gap-2">
              <TerminalSquare className="w-4 h-4 text-[var(--color-primary,#00A0FF)]" />
              <h3 className="text-sm font-bold text-[var(--color-title,#0E284D)]">
                {copy.step3.sfxTitle}
              </h3>
            </div>
            <Switch
              checked={exportSfxExe}
              onChange={onToggleExportSfx}
              label={copy.step3.sfxTitle}
              description={copy.step3.sfxDesc}
              className="w-full"
            />
          </div>
          <div className="rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/60 dark:bg-slate-900/40 px-3 py-2 text-[11px] text-[var(--color-muted,#475E7A)]">
            {exportSfxExe
              ? language === 'ar'
                ? 'سيتم توليد ملف .exe بجانب ملف .clonebox تلقائياً.'
                : 'A companion .exe will be generated alongside the .clonebox file.'
              : language === 'ar'
                ? 'سيتم حفظ حزمة .clonebox فقط (يمكنك تصدير .exe لاحقاً من الخزنة).'
                : 'Only the .clonebox bundle will be written (SFX can be exported later from Vault).'}
          </div>
        </Card>
      </div>

      {/* Password Encryption */}
      <Card className="p-4 sm:p-5 space-y-4">
        <div className="flex items-center gap-2">
          <Lock className="w-4 h-4 text-[var(--color-primary,#00A0FF)]" />
          <h3 className="text-sm font-bold text-[var(--color-title,#0E284D)]">
            {copy.step3.securityTitle}
          </h3>
        </div>

        <PlainTechHint
          isRtl={language === 'ar'}
          plain={
            language === 'ar'
              ? 'وضع كلمة مرور يحمي إعداداتك وحساباتك بحيث لا يستطيع أحد فتح الحزمة بدونها. أما خيار SFX فيحول الحزمة إلى ملف .exe يشتغل بنقرتين على أي ويندوز حتى لو لم يكن CloneBox مثبتاً.'
              : 'Adding a password locks your settings & tokens so nobody else can inspect or unpack the bundle. Enabling SFX turns the archive into a standalone .exe installer that runs with a double-click.'
          }
          tech="Encryption uses PBKDF2-HMAC-SHA256 key derivation + authenticated AES-256-GCM (CBXE chunks). Self-Extracting .exe appends the .clonebox payload + magic trailer CBXSFX01 onto clonebox-sfx-stub.exe."
        />

        <Switch
          checked={encryptWithPassword}
          onChange={onToggleEncryption}
          label={copy.step3.enableEncryption}
          description={copy.step3.enableEncryptionDesc}
          className="w-full"
        />

        {encryptWithPassword && (
          <div className="pt-2 space-y-3 border-t border-[var(--surface-border,#DDE7F3)]">
            <div className="grid grid-cols-1 md:grid-cols-2 gap-3">
              <div className="relative">
                <Input
                  type={showPw ? 'text' : 'password'}
                  label={copy.step3.password}
                  value={password}
                  onChange={(e) => onChangePassword(e.target.value)}
                  error={password.length === 0 ? copy.step3.passwordRequired : undefined}
                  className="pe-10"
                />
                <button
                  type="button"
                  onClick={() => setShowPw((v) => !v)}
                  aria-label="Toggle password visibility"
                  className="absolute top-[30px] end-3 p-1 text-[var(--color-muted,#475E7A)] hover:text-[var(--color-title,#0E284D)]"
                >
                  {showPw ? <EyeOff className="w-4 h-4" /> : <Eye className="w-4 h-4" />}
                </button>
              </div>

              <Input
                type={showPw ? 'text' : 'password'}
                label={copy.step3.confirmPassword}
                value={confirmPassword}
                onChange={(e) => onChangeConfirmPassword(e.target.value)}
                error={passwordMismatch ? copy.step3.passwordMismatch : undefined}
              />
            </div>

            {/* Strength Meter */}
            <div className="space-y-1">
              <div className="flex items-center justify-between text-xs">
                <span className="text-[var(--color-muted,#475E7A)]">
                  {language === 'ar' ? 'قوة كلمة المرور' : 'Password Strength'}
                </span>
                <span className="font-bold text-[var(--color-title,#0E284D)]">
                  {pwStrength.label}
                </span>
              </div>
              <div className="grid grid-cols-4 gap-1.5 h-1.5">
                {[1, 2, 3, 4].map((bar) => (
                  <div
                    key={bar}
                    className={`rounded-full transition-colors ${
                      pwStrength.score >= bar
                        ? pwStrength.colorClass
                        : 'bg-slate-200 dark:bg-slate-800'
                    }`}
                  />
                ))}
              </div>
            </div>
          </div>
        )}
      </Card>

      {/* Running Process Guard */}
      <Card className="p-4 sm:p-5 space-y-3">
        <div className="flex flex-col sm:flex-row sm:items-center justify-between gap-2.5">
          <div className="flex items-start gap-2.5 min-w-0">
            <ShieldAlert className="w-4 h-4 text-amber-500 mt-0.5 shrink-0" />
            <div className="min-w-0">
              <h3 className="text-sm font-bold text-[var(--color-title,#0E284D)]">
                {copy.step3.processGuardTitle}
              </h3>
              <p className="text-xs text-[var(--color-muted,#475E7A)] mt-0.5">
                {copy.step3.processGuardDesc}
              </p>
            </div>
          </div>

          <Button
            variant="outline"
            size="sm"
            onClick={() => void handleCheckLocks()}
            loading={checkingLocks}
          >
            <span>{copy.step3.checkProcessesBtn}</span>
          </Button>
        </div>

        {lockChecked && lockingProcesses.length === 0 && (
          <div className="rounded-xl border border-emerald-500/30 bg-emerald-500/10 px-3.5 py-2.5 flex items-center gap-2 text-xs font-semibold text-emerald-700 dark:text-emerald-300">
            <CheckCircle2 className="w-4 h-4 shrink-0" />
            <span>{copy.step3.noLocks}</span>
          </div>
        )}

        {lockingProcesses.length > 0 && (
          <div className="rounded-xl border border-amber-500/35 bg-amber-500/5 p-3.5 space-y-3">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div className="flex items-center gap-2 text-xs font-bold text-amber-700 dark:text-amber-300">
                <AlertTriangle className="w-4 h-4 shrink-0" />
                <span>{copy.step3.locksFound(lockingProcesses.length)}</span>
              </div>
              <Button
                variant="danger"
                size="sm"
                onClick={() => void handleTerminateLocks()}
                loading={terminatingLocks}
              >
                <Skull className="w-3.5 h-3.5" />
                <span>{copy.step3.terminateAllBtn}</span>
              </Button>
            </div>

            <div className="space-y-2 max-h-48 overflow-y-auto pr-1">
              {lockingProcesses.map((proc) => (
                <div
                  key={proc.pid}
                  className="rounded-lg border border-[var(--surface-border,#DDE7F3)] bg-[var(--surface-card,#FFFFFF)] p-2.5 space-y-1"
                >
                  <div className="flex items-center justify-between gap-2">
                    <span className="text-xs font-bold text-[var(--color-title,#0E284D)]">
                      {proc.name}
                    </span>
                    <Badge variant="warning" className="font-mono">
                      PID {proc.pid}
                    </Badge>
                  </div>
                  <p dir="ltr" className="text-[10px] font-mono text-[var(--color-muted,#475E7A)] truncate">
                    {proc.exePath}
                  </p>
                </div>
              ))}
            </div>
          </div>
        )}
      </Card>
    </div>
  );
};
