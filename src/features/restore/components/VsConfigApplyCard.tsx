import React, { useEffect, useMemo, useState } from 'react';
import { save as saveDialog } from '@tauri-apps/plugin-dialog';
import { writeTextFile } from '@tauri-apps/plugin-fs';
import { Check, CheckCircle2, Copy, Download, Play, Wrench, XCircle } from 'lucide-react';
import { Badge, Button, Card } from '@/shared/ui';
import { cloneboxApi } from '@/core/ipc/cloneboxApi';
import type { SupportedLanguage } from '@/core/store/useUIStore';
import type { VsConfigApplyResult, VsInstallerStatus } from '@/types/clonebox';

interface VsConfigApplyCardProps {
  vsconfigJson: string;
  language: SupportedLanguage;
}

export const VsConfigApplyCard: React.FC<VsConfigApplyCardProps> = ({
  vsconfigJson,
  language,
}) => {
  const isRtl = language === 'ar';
  const [status, setStatus] = useState<VsInstallerStatus | null>(null);
  const [selectedInstallPath, setSelectedInstallPath] = useState<string>('');
  const [applying, setApplying] = useState(false);
  const [result, setResult] = useState<VsConfigApplyResult | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);

  const componentCount = useMemo(() => {
    try {
      const parsed = JSON.parse(vsconfigJson) as { components?: unknown };
      return Array.isArray(parsed.components) ? parsed.components.length : 0;
    } catch {
      return 0;
    }
  }, [vsconfigJson]);

  useEffect(() => {
    if (typeof cloneboxApi.detectVsInstallerStatus !== 'function') return;
    let active = true;
    void cloneboxApi
      .detectVsInstallerStatus()
      .then((res) => {
        if (!active || !res) return;
        setStatus(res);
        if (res.instances.length > 0) {
          setSelectedInstallPath(res.instances[0].installationPath);
        }
      })
      .catch(() => {});
    return () => {
      active = false;
    };
  }, []);

  const commandPreview = useMemo(() => {
    const inst = status?.installerPath || 'C:\\Program Files (x86)\\Microsoft Visual Studio\\Installer\\vs_installer.exe';
    const targetArg = selectedInstallPath
      ? `--installPath "${selectedInstallPath}"`
      : '--all';
    return `"${inst}" modify ${targetArg} --config visual_studio.vsconfig --norestart`;
  }, [status?.installerPath, selectedInstallPath]);

  const handleApply = async () => {
    setApplying(true);
    setError(null);
    setResult(null);
    try {
      const res = await cloneboxApi.applyVsconfigWorkload({
        vsconfigJson,
        installPath: selectedInstallPath || undefined,
        passive: false,
      });
      setResult(res);
      if (res.error) setError(res.error);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setApplying(false);
    }
  };

  const handleExport = async () => {
    try {
      const target = await saveDialog({
        defaultPath: 'visual_studio.vsconfig',
        filters: [{ name: 'VS Config', extensions: ['vsconfig', 'json'] }],
      });
      if (typeof target === 'string' && target.trim()) {
        await writeTextFile(target, vsconfigJson);
      }
    } catch {
      // Cancelled
    }
  };

  const handleCopy = async () => {
    try {
      await navigator.clipboard.writeText(commandPreview);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1800);
    } catch {
      // Ignore
    }
  };

  return (
    <Card className="space-y-3 border-[#00A0FF]/25 bg-[#00A0FF]/[0.03]" data-testid="vsconfig-apply-card">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-2">
          <Wrench className="w-4 h-4 text-[var(--color-primary,#00A0FF)] shrink-0" />
          <span className="text-xs sm:text-sm font-extrabold text-[var(--color-title,#0E284D)]">
            {isRtl
              ? 'إعدادات مكونات Visual Studio (.vsconfig)'
              : 'Visual Studio Workloads (.vsconfig)'}
          </span>
          <Badge variant="primary" className="text-[10px]">
            {isRtl ? `${componentCount} مكون` : `${componentCount} component(s)`}
          </Badge>
        </div>
        {status && (
          <Badge variant={status.installed ? 'success' : 'warning'} className="text-[10px]">
            {status.installed ? (
              <CheckCircle2 className="w-3 h-3" />
            ) : (
              <XCircle className="w-3 h-3" />
            )}
            {status.installed
              ? isRtl
                ? 'VS Installer متوفر'
                : 'VS Installer Ready'
              : isRtl
                ? 'VS Installer غير مثبت'
                : 'VS Installer Missing'}
          </Badge>
        )}
      </div>

      <p className="text-xs text-[var(--color-muted,#475E7A)] leading-relaxed">
        {isRtl
          ? 'تحتوي الحزمة على قائمة Workloads ومكونات Visual Studio. يمكنك تطبيقها بنقرة واحدة عبر مثبت Microsoft الرسمي أو تصدير الملف.'
          : 'This package includes your Visual Studio workloads manifest. Apply it directly via Microsoft’s official installer or export the file.'}
      </p>

      {status && status.instances.length > 1 && (
        <div className="space-y-1">
          <label className="text-[11px] font-bold text-[var(--color-muted,#475E7A)]">
            {isRtl ? 'اختر نسخة Visual Studio المستهدفة:' : 'Select target Visual Studio instance:'}
          </label>
          <select
            value={selectedInstallPath}
            onChange={(e) => setSelectedInstallPath(e.target.value)}
            className="w-full h-9 rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--surface-card,#FFFFFF)] px-2.5 text-xs text-[var(--color-title,#0E284D)]"
          >
            {status.instances.map((inst) => (
              <option key={inst.installationPath} value={inst.installationPath}>
                {inst.displayName} ({inst.installationVersion}) — {inst.installationPath}
              </option>
            ))}
          </select>
        </div>
      )}

      <div className="flex flex-wrap items-center gap-2">
        <Button
          size="sm"
          variant="primary"
          loading={applying}
          disabled={!status?.installed || componentCount === 0}
          onClick={() => void handleApply()}
        >
          <Play className="w-3.5 h-3.5" />
          <span>
            {isRtl
              ? 'تطبيق المكونات عبر VS Installer'
              : 'Apply via VS Installer'}
          </span>
        </Button>
        <Button size="sm" variant="outline" onClick={() => void handleExport()}>
          <Download className="w-3.5 h-3.5" />
          <span>{isRtl ? 'تصدير .vsconfig' : 'Export .vsconfig'}</span>
        </Button>
        <Button size="sm" variant="ghost" onClick={() => void handleCopy()}>
          {copied ? <Check className="w-3.5 h-3.5 text-emerald-500" /> : <Copy className="w-3.5 h-3.5" />}
          <span>{copied ? (isRtl ? 'تم النسخ' : 'Copied') : (isRtl ? 'نسخ الأمر' : 'Copy command')}</span>
        </Button>
      </div>

      {result?.launched && (
        <p className="text-xs font-semibold text-emerald-600 dark:text-emerald-400">
          {isRtl
            ? 'تم تشغيل Visual Studio Installer بنجاح. أكمل التعديل من نافذة المثبّت.'
            : 'Visual Studio Installer launched. Complete modification in the installer window.'}
        </p>
      )}
      {error && <p className="text-xs font-semibold text-rose-600 dark:text-rose-400">{error}</p>}
    </Card>
  );
};
