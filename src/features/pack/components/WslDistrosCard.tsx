import React, { useEffect, useState } from 'react';
import { open as openDialog, save as saveDialog } from '@tauri-apps/plugin-dialog';
import {
  AlertTriangle,
  CheckCircle2,
  Container,
  Download,
  RefreshCw,
  Upload,
} from 'lucide-react';
import { Badge, Button, Card, Input } from '@/shared/ui';
import { cloneboxApi } from '@/core/ipc/cloneboxApi';
import type { SupportedLanguage } from '@/core/store/useUIStore';
import type { WslDistroInfo, WslStatusResult } from '@/types/clonebox';
import { BidiBytes } from '@/shared/utils/format';

interface WslDistrosCardProps {
  language: SupportedLanguage;
  mode: 'export' | 'import';
}

export const WslDistrosCard: React.FC<WslDistrosCardProps> = ({ language, mode }) => {
  const isRtl = language === 'ar';
  const [status, setStatus] = useState<WslStatusResult | null>(null);
  const [loading, setLoading] = useState(false);
  const [busyDistro, setBusyDistro] = useState<string | null>(null);
  const [stopRunningConfirmed, setStopRunningConfirmed] = useState(false);
  const [message, setMessage] = useState<{ type: 'ok' | 'err'; text: string } | null>(null);

  // Import state
  const [importName, setImportName] = useState('');
  const [importTar, setImportTar] = useState('');
  const [importDir, setImportDir] = useState('');
  const [importVersion, setImportVersion] = useState<1 | 2>(2);

  const loadDistros = async () => {
    if (typeof cloneboxApi.listWslDistros !== 'function') return;
    setLoading(true);
    try {
      const res = await cloneboxApi.listWslDistros();
      setStatus(res);
    } catch (err) {
      setStatus({
        available: false,
        distros: [],
        error: err instanceof Error ? err.message : String(err),
      });
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    void loadDistros();
  }, []);

  const handleExport = async (distro: WslDistroInfo) => {
    if (distro.state.toLowerCase() === 'running' && !stopRunningConfirmed) {
      setMessage({
        type: 'err',
        text: isRtl
          ? 'التوزيعة قيد التشغيل. فعّل خيار «إيقاف التوزيعة قبل التصدير» ثم أعد المحاولة.'
          : 'Distribution is running. Enable "Stop running distro before export" and retry.',
      });
      return;
    }
    try {
      const outPath = await saveDialog({
        defaultPath: `${distro.name}.tar`,
        filters: [{ name: 'WSL Archive', extensions: ['tar'] }],
      });
      if (typeof outPath !== 'string' || !outPath.trim()) return;
      setBusyDistro(distro.name);
      setMessage(null);
      const res = await cloneboxApi.exportWslDistro({
        distroName: distro.name,
        outputTarPath: outPath,
        stopIfRunning: stopRunningConfirmed,
      });
      if (res.success) {
        setMessage({
          type: 'ok',
          text: isRtl
            ? `تم تصدير ${distro.name} بنجاح إلى ${res.outputPath}`
            : `Exported ${distro.name} to ${res.outputPath}`,
        });
      } else {
        setMessage({
          type: 'err',
          text: res.error || (isRtl ? 'فشل تصدير التوزيعة' : 'WSL export failed'),
        });
      }
    } catch (err) {
      setMessage({ type: 'err', text: err instanceof Error ? err.message : String(err) });
    } finally {
      setBusyDistro(null);
    }
  };

  const handleImport = async () => {
    if (!importName.trim() || !importTar.trim() || !importDir.trim()) {
      setMessage({
        type: 'err',
        text: isRtl
          ? 'يرجى تحديد الاسم وملف .tar ومجلد التثبيت الفارغ.'
          : 'Please specify distro name, .tar file, and empty target folder.',
      });
      return;
    }
    setBusyDistro('import');
    setMessage(null);
    try {
      const res = await cloneboxApi.importWslDistro({
        distroName: importName.trim(),
        installDir: importDir.trim(),
        tarPath: importTar.trim(),
        version: importVersion,
      });
      if (res.success) {
        setMessage({
          type: 'ok',
          text: isRtl
            ? `تم استيراد التوزيعة ${res.distroName} بنجاح.`
            : `Successfully imported ${res.distroName}.`,
        });
        void loadDistros();
      } else {
        setMessage({
          type: 'err',
          text: res.error || (isRtl ? 'فشل استيراد التوزيعة' : 'WSL import failed'),
        });
      }
    } catch (err) {
      setMessage({ type: 'err', text: err instanceof Error ? err.message : String(err) });
    } finally {
      setBusyDistro(null);
    }
  };

  return (
    <Card className="space-y-3 border-cyan-500/25 bg-cyan-500/[0.03]" data-testid="wsl-distros-card">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-2">
          <Container className="w-4 h-4 text-cyan-600 dark:text-cyan-400 shrink-0" />
          <span className="text-xs sm:text-sm font-extrabold text-[var(--color-title,#0E284D)]">
            {mode === 'export'
              ? isRtl
                ? 'تصدير توزيعات WSL2 / Docker (اختياري)'
                : 'Export WSL2 / Docker Distros (Optional)'
              : isRtl
                ? 'استيراد توزيعة WSL2 من ملف .tar'
                : 'Import WSL2 Distro from .tar'}
          </span>
        </div>
        <Button size="sm" variant="ghost" loading={loading} onClick={() => void loadDistros()} className="h-7 text-[11px]">
          <RefreshCw className="w-3.5 h-3.5" />
          <span>{isRtl ? 'تحديث' : 'Refresh'}</span>
        </Button>
      </div>

      {status && !status.available && (
        <p className="text-xs text-amber-700 dark:text-amber-300 flex items-center gap-1.5">
          <AlertTriangle className="w-3.5 h-3.5 shrink-0" />
          <span>
            {isRtl
              ? 'WSL2 غير متاح على هذا الجهاز حالياً.'
              : 'WSL2 is not available on this machine.'}
          </span>
        </p>
      )}

      {mode === 'export' && status?.available && (
        <>
          <label className="flex items-center gap-2 text-[11px] font-semibold text-[var(--color-muted,#475E7A)] cursor-pointer select-none">
            <input
              type="checkbox"
              checked={stopRunningConfirmed}
              onChange={(e) => setStopRunningConfirmed(e.target.checked)}
              className="rounded accent-[#00A0FF]"
            />
            <span>
              {isRtl
                ? 'السماح بإيقاف التوزيعة مؤقتاً قبل التصدير (يُصدَّر كملف .tar خارجي لتفادي حد 3.5 GB)'
                : 'Allow terminating running distro before export (saved as external .tar outside 3.5 GB EXE limit)'}
            </span>
          </label>
          {status.distros.length === 0 ? (
            <p className="text-xs text-[var(--color-muted,#475E7A)]">
              {isRtl ? 'لا توجد توزيعات WSL مثبّتة.' : 'No WSL distributions installed.'}
            </p>
          ) : (
            <div className="space-y-1.5">
              {status.distros.map((d) => (
                <div
                  key={d.name}
                  className="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--surface-card,#FFFFFF)] px-3 py-2 text-xs"
                >
                  <div className="flex flex-wrap items-center gap-1.5 min-w-0">
                    <span className="font-bold text-[var(--color-title,#0E284D)]">{d.name}</span>
                    <Badge variant={d.state.toLowerCase() === 'running' ? 'warning' : 'neutral'} className="text-[10px]">
                      {d.state}
                    </Badge>
                    <Badge variant="primary" className="text-[10px]">
                      WSL {d.version}
                    </Badge>
                    {d.isDockerInternal && (
                      <Badge variant="warning" className="text-[10px]">
                        {isRtl ? 'داخلي لـ Docker' : 'Docker internal'}
                      </Badge>
                    )}
                  </div>
                  <Button
                    size="sm"
                    variant="outline"
                    loading={busyDistro === d.name}
                    onClick={() => void handleExport(d)}
                    className="h-7 px-2.5 text-[11px]"
                  >
                    <Download className="w-3 h-3" />
                    <span>{isRtl ? 'تصدير .tar' : 'Export .tar'}</span>
                  </Button>
                </div>
              ))}
            </div>
          )}
        </>
      )}

      {mode === 'import' && status?.available && (
        <div className="space-y-2.5">
          <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
            <Input
              label={isRtl ? 'اسم التوزيعة الجديدة' : 'New Distro Name'}
              value={importName}
              onChange={(e) => setImportName(e.target.value)}
              placeholder="Ubuntu-Restored"
              className="text-xs"
            />
            <div className="space-y-1">
              <label className="block text-[11px] font-bold text-[var(--color-muted,#475E7A)]">
                {isRtl ? 'إصدار WSL' : 'WSL Version'}
              </label>
              <select
                value={importVersion}
                onChange={(e) => setImportVersion(Number(e.target.value) === 1 ? 1 : 2)}
                className="w-full h-9 rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--surface-card,#FFFFFF)] px-2.5 text-xs"
              >
                <option value={2}>WSL 2 ({isRtl ? 'موصى به' : 'Recommended'})</option>
                <option value={1}>WSL 1</option>
              </select>
            </div>
          </div>
          <div className="flex items-end gap-2">
            <div className="flex-1 min-w-0">
              <Input
                label={isRtl ? 'ملف النسخة (.tar)' : 'Archive File (.tar)'}
                value={importTar}
                onChange={(e) => setImportTar(e.target.value)}
                placeholder="D:\Backups\Ubuntu.tar"
                className="font-mono text-xs"
              />
            </div>
            <Button
              size="sm"
              variant="outline"
              className="h-9"
              onClick={() => {
                void openDialog({
                  multiple: false,
                  filters: [{ name: 'WSL Archive', extensions: ['tar'] }],
                }).then((p) => {
                  if (typeof p === 'string') setImportTar(p);
                });
              }}
            >
              {isRtl ? 'استعراض' : 'Browse'}
            </Button>
          </div>
          <div className="flex items-end gap-2">
            <div className="flex-1 min-w-0">
              <Input
                label={isRtl ? 'مجلد التثبيت الفارغ' : 'Empty Target Install Folder'}
                value={importDir}
                onChange={(e) => setImportDir(e.target.value)}
                placeholder="D:\WSL\Ubuntu-Restored"
                className="font-mono text-xs"
              />
            </div>
            <Button
              size="sm"
              variant="outline"
              className="h-9"
              onClick={() => {
                void openDialog({ directory: true, multiple: false }).then((p) => {
                  if (typeof p === 'string') setImportDir(p);
                });
              }}
            >
              {isRtl ? 'استعراض' : 'Browse'}
            </Button>
          </div>
          <Button
            size="sm"
            variant="primary"
            loading={busyDistro === 'import'}
            onClick={() => void handleImport()}
          >
            <Upload className="w-3.5 h-3.5" />
            <span>{isRtl ? 'استيراد التوزيعة الآن' : 'Import Distro Now'}</span>
          </Button>
        </div>
      )}

      {message && (
        <p
          className={`text-xs font-semibold flex items-center gap-1.5 ${
            message.type === 'ok'
              ? 'text-emerald-600 dark:text-emerald-400'
              : 'text-rose-600 dark:text-rose-400'
          }`}
        >
          {message.type === 'ok' ? (
            <CheckCircle2 className="w-3.5 h-3.5 shrink-0" />
          ) : (
            <AlertTriangle className="w-3.5 h-3.5 shrink-0" />
          )}
          <span className="break-words">{message.text}</span>
        </p>
      )}
    </Card>
  );
};

// Keep BidiBytes imported cleanly if needed later
void BidiBytes;
