import React, { useEffect, useState } from 'react';
import {
  AlertTriangle,
  CheckCircle2,
  Copy,
  Download,
  Lock,
  Radio,
  ShieldCheck,
  Square,
  Wifi,
  XCircle,
} from 'lucide-react';
import { Badge, Button, Input, Modal, ProgressBar } from '@/shared/ui';
import { cloneboxApi } from '@/core/ipc/cloneboxApi';
import type { SupportedLanguage } from '@/core/store/useUIStore';
import type {
  LanShareManifest,
  LanShareStatus,
  LanTransferProgressEvent,
  VaultPackageSummary,
} from '@/types/clonebox';
import { BidiBytes, BidiRatio, BidiSpeed } from '@/shared/utils/format';

interface LanTransferModalProps {
  open: boolean;
  onClose: () => void;
  language: SupportedLanguage;
  packages: VaultPackageSummary[];
  initialSharePackage?: VaultPackageSummary | null;
  vaultDir?: string;
  onReceived?: () => void;
}

export const LanTransferModal: React.FC<LanTransferModalProps> = ({
  open,
  onClose,
  language,
  packages,
  initialSharePackage,
  vaultDir,
  onReceived,
}) => {
  const isRtl = language === 'ar';
  const [tab, setTab] = useState<'send' | 'receive'>(initialSharePackage ? 'send' : 'receive');
  const [selectedPkgPath, setSelectedPkgPath] = useState<string>(
    initialSharePackage?.path ?? packages[0]?.path ?? ''
  );
  const [shareStatus, setShareStatus] = useState<LanShareStatus | null>(null);
  const [shareBusy, setShareBusy] = useState(false);
  const [shareError, setShareError] = useState<string | null>(null);

  // Receive state
  const [address, setAddress] = useState('');
  const [pin, setPin] = useState('');
  const [manifest, setManifest] = useState<LanShareManifest | null>(null);
  const [checkingInfo, setCheckingInfo] = useState(false);
  const [downloading, setDownloading] = useState(false);
  const [progress, setProgress] = useState<LanTransferProgressEvent | null>(null);
  const [recvMsg, setRecvMsg] = useState<{ type: 'ok' | 'err'; text: string } | null>(null);

  useEffect(() => {
    if (!open) return;
    if (initialSharePackage) {
      setTab('send');
      setSelectedPkgPath(initialSharePackage.path);
    }
    if (typeof cloneboxApi.getLanShareStatus === 'function') {
      void cloneboxApi.getLanShareStatus().then(setShareStatus).catch(() => {});
    }
    if (typeof cloneboxApi.onLanTransferProgress !== 'function') return;
    let active = true;
    let unlisten: (() => void) | null = null;
    void Promise.resolve(
      cloneboxApi.onLanTransferProgress((evt) => {
        if (!active) return;
        setProgress(evt);
      })
    )
      .then((fn) => {
        if (typeof fn === 'function') unlisten = fn;
      })
      .catch(() => {});
    return () => {
      active = false;
      if (unlisten) unlisten();
    };
  }, [open, initialSharePackage]);

  const handleStartShare = async () => {
    if (!selectedPkgPath) return;
    setShareBusy(true);
    setShareError(null);
    try {
      const pkg = packages.find((p) => p.path === selectedPkgPath);
      const st = await cloneboxApi.startLanShare({
        filePath: selectedPkgPath,
        packageName: pkg?.packageName,
      });
      setShareStatus(st);
    } catch (err) {
      setShareError(err instanceof Error ? err.message : String(err));
    } finally {
      setShareBusy(false);
    }
  };

  const handleStopShare = async () => {
    setShareBusy(true);
    try {
      await cloneboxApi.stopLanShare();
      setShareStatus((prev) => (prev ? { ...prev, active: false } : null));
    } finally {
      setShareBusy(false);
    }
  };

  const handleFetchInfo = async () => {
    setCheckingInfo(true);
    setRecvMsg(null);
    setManifest(null);
    try {
      const info = await cloneboxApi.fetchLanShareInfo({ address: address.trim(), pin: pin.trim() });
      setManifest(info);
    } catch (err) {
      setRecvMsg({ type: 'err', text: err instanceof Error ? err.message : String(err) });
    } finally {
      setCheckingInfo(false);
    }
  };

  const handleDownload = async () => {
    setDownloading(true);
    setRecvMsg(null);
    setProgress(null);
    try {
      const savedPath = await cloneboxApi.downloadFromLanShare({
        address: address.trim(),
        pin: pin.trim(),
        targetDir: vaultDir,
      });
      setRecvMsg({
        type: 'ok',
        text: isRtl
          ? `تم استقبال الحزمة والتحقق من بصمة SHA-256 وحفظها في: ${savedPath}`
          : `Package received, SHA-256 verified, and saved to: ${savedPath}`,
      });
      onReceived?.();
    } catch (err) {
      setRecvMsg({ type: 'err', text: err instanceof Error ? err.message : String(err) });
    } finally {
      setDownloading(false);
    }
  };

  return (
    <Modal
      open={open}
      onClose={onClose}
      title={isRtl ? 'نقل الحزم عبر الشبكة المحلية (LAN)' : 'LAN Vault Transfer'}
      size="lg"
    >
      <div className="space-y-4">
        <div className="flex items-center gap-1.5 p-1 rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/60">
          <button
            type="button"
            onClick={() => setTab('send')}
            className={`flex-1 py-2 rounded-lg text-xs font-bold flex items-center justify-center gap-1.5 transition-colors ${
              tab === 'send'
                ? 'bg-[var(--color-primary,#00A0FF)] text-white shadow-xs'
                : 'text-[var(--color-muted,#475E7A)]'
            }`}
          >
            <Radio className="w-3.5 h-3.5" />
            <span>{isRtl ? 'إرسال (مشاركة حزمة)' : 'Send (Share Package)'}</span>
          </button>
          <button
            type="button"
            onClick={() => setTab('receive')}
            className={`flex-1 py-2 rounded-lg text-xs font-bold flex items-center justify-center gap-1.5 transition-colors ${
              tab === 'receive'
                ? 'bg-[var(--color-primary,#00A0FF)] text-white shadow-xs'
                : 'text-[var(--color-muted,#475E7A)]'
            }`}
          >
            <Download className="w-3.5 h-3.5" />
            <span>{isRtl ? 'استقبال (من جهاز آخر)' : 'Receive (From Another PC)'}</span>
          </button>
        </div>

        {tab === 'send' ? (
          <div className="space-y-3">
            <div className="rounded-xl border border-amber-500/30 bg-amber-500/10 p-2.5 text-[11px] text-amber-800 dark:text-amber-200 flex items-start gap-2">
              <ShieldCheck className="w-4 h-4 shrink-0 mt-0.5" />
              <span>
                {isRtl
                  ? 'المشاركة تعمل على الشبكة المحلية فقط برمز PIN مؤقت لمرة واحدة، وتُغلق تلقائياً بعد 15 دقيقة أو بعد 5 محاولات خاطئة.'
                  : 'LAN sharing works on private networks only with a one-time 6-digit PIN. Auto-expires after 15 minutes or 5 wrong PIN attempts.'}
              </span>
            </div>

            <div className="space-y-1">
              <label className="text-[11px] font-bold text-[var(--color-muted,#475E7A)]">
                {isRtl ? 'اختر الحزمة المراد مشاركتها:' : 'Select package to share:'}
              </label>
              <select
                value={selectedPkgPath}
                onChange={(e) => setSelectedPkgPath(e.target.value)}
                disabled={Boolean(shareStatus?.active)}
                className="w-full h-9 rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--surface-card,#FFFFFF)] px-2.5 text-xs"
              >
                {packages.map((p) => (
                  <option key={p.path} value={p.path}>
                    {p.packageName} — {p.fileName}
                  </option>
                ))}
              </select>
            </div>

            {shareStatus?.active && shareStatus.port && shareStatus.pin ? (
              <div className="rounded-xl border border-emerald-500/35 bg-emerald-500/10 p-3.5 space-y-2.5">
                <div className="flex items-center justify-between gap-2">
                  <Badge variant="success" className="text-[10.5px]">
                    <Wifi className="w-3 h-3" />
                    {isRtl ? 'المشاركة نشطة الآن' : 'Sharing Active'}
                  </Badge>
                  <Button
                    size="sm"
                    variant="danger"
                    loading={shareBusy}
                    onClick={() => void handleStopShare()}
                    className="h-7 text-[11px]"
                  >
                    <Square className="w-3 h-3" />
                    <span>{isRtl ? 'إيقاف المشاركة' : 'Stop Sharing'}</span>
                  </Button>
                </div>
                <div className="grid grid-cols-1 sm:grid-cols-2 gap-2 text-xs">
                  <div className="rounded-lg bg-[var(--surface-card,#FFFFFF)] p-2 border border-[var(--surface-border,#DDE7F3)]">
                    <span className="text-[10px] text-[var(--color-muted,#475E7A)] block">
                      {isRtl ? 'العنوان (أدخله في الجهاز الآخر):' : 'Address (enter on receiver):'}
                    </span>
                    <div className="flex items-center justify-between gap-1 mt-0.5">
                      <span dir="ltr" className="font-mono font-bold text-[var(--color-title,#0E284D)] selectable-text">
                        {shareStatus.localIps[0] || '127.0.0.1'}:{shareStatus.port}
                      </span>
                      <button
                        type="button"
                        onClick={() =>
                          void navigator.clipboard.writeText(
                            `${shareStatus.localIps[0] || '127.0.0.1'}:${shareStatus.port}`
                          )
                        }
                        className="p-1 rounded hover:bg-slate-500/10"
                      >
                        <Copy className="w-3.5 h-3.5" />
                      </button>
                    </div>
                  </div>
                  <div className="rounded-lg bg-[var(--surface-card,#FFFFFF)] p-2 border border-[var(--surface-border,#DDE7F3)]">
                    <span className="text-[10px] text-[var(--color-muted,#475E7A)] block">
                      {isRtl ? 'رمز PIN السري:' : 'Secret PIN:'}
                    </span>
                    <div className="flex items-center justify-between gap-1 mt-0.5">
                      <span dir="ltr" className="font-mono font-extrabold text-lg tracking-widest text-[var(--color-primary,#00A0FF)] selectable-text">
                        {shareStatus.pin}
                      </span>
                      <Lock className="w-4 h-4 text-[var(--color-primary,#00A0FF)]" />
                    </div>
                  </div>
                </div>
                {shareStatus.localIps.length > 1 && (
                  <p className="text-[10.5px] font-mono text-[var(--color-muted,#475E7A)]" dir="ltr">
                    All local IPs: {shareStatus.localIps.map((ip) => `${ip}:${shareStatus.port}`).join(', ')}
                  </p>
                )}
              </div>
            ) : (
              <Button
                variant="primary"
                size="sm"
                loading={shareBusy}
                disabled={!selectedPkgPath}
                onClick={() => void handleStartShare()}
              >
                <Radio className="w-3.5 h-3.5" />
                <span>{isRtl ? 'بدء المشاركة المحلية' : 'Start LAN Share'}</span>
              </Button>
            )}

            {shareStatus?.lockedOut && (
              <p className="text-xs font-semibold text-rose-600 dark:text-rose-400 flex items-center gap-1.5">
                <AlertTriangle className="w-4 h-4" />
                <span>
                  {isRtl
                    ? 'تم قفل الجلسة تلقائياً بعد 5 محاولات PIN خاطئة.'
                    : 'Session locked automatically after 5 wrong PIN attempts.'}
                </span>
              </p>
            )}
            {shareError && (
              <p className="text-xs font-semibold text-rose-600 dark:text-rose-400">{shareError}</p>
            )}
          </div>
        ) : (
          <div className="space-y-3">
            <div className="grid grid-cols-1 sm:grid-cols-[1fr_140px] gap-2">
              <Input
                label={isRtl ? 'عنوان الجهاز المرسل (IP:PORT)' : 'Sender Address (IP:PORT)'}
                value={address}
                onChange={(e) => setAddress(e.target.value)}
                placeholder="192.168.1.10:54321"
                className="font-mono text-xs"
              />
              <Input
                label={isRtl ? 'رمز PIN' : 'PIN'}
                value={pin}
                onChange={(e) => setPin(e.target.value.replace(/\D/g, '').slice(0, 6))}
                placeholder="123456"
                className="font-mono text-xs text-center tracking-widest"
              />
            </div>

            <Button
              variant="outline"
              size="sm"
              loading={checkingInfo}
              disabled={!address.trim() || pin.trim().length < 6}
              onClick={() => void handleFetchInfo()}
            >
              <Wifi className="w-3.5 h-3.5" />
              <span>{isRtl ? 'معاينة الحزمة المتاحة' : 'Check Available Package'}</span>
            </Button>

            {manifest && (
              <div className="rounded-xl border border-[#00A0FF]/30 bg-[#00A0FF]/8 p-3 space-y-2.5 text-xs">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div>
                    <p className="font-extrabold text-[var(--color-title,#0E284D)]">
                      {manifest.packageName}
                    </p>
                    <p dir="ltr" className="font-mono text-[11px] text-[var(--color-muted,#475E7A)]">
                      {manifest.fileName}
                    </p>
                  </div>
                  <Badge variant="primary">
                    <BidiBytes bytes={manifest.sizeBytes} lang={language} />
                  </Badge>
                </div>
                <p dir="ltr" className="text-[10.5px] font-mono text-[var(--color-muted,#475E7A)] truncate">
                  SHA-256: {manifest.sha256}
                </p>
                <div className="flex items-center gap-2">
                  <Button
                    variant="primary"
                    size="sm"
                    loading={downloading}
                    onClick={() => void handleDownload()}
                  >
                    <Download className="w-3.5 h-3.5" />
                    <span>{isRtl ? 'تحميل إلى الخزنة الآن' : 'Download to Vault'}</span>
                  </Button>
                  {downloading && (
                    <Button
                      variant="ghost"
                      size="sm"
                      className="text-rose-600"
                      onClick={() => void cloneboxApi.cancelLanTransfer()}
                    >
                      <XCircle className="w-3.5 h-3.5" />
                      <span>{isRtl ? 'إلغاء' : 'Cancel'}</span>
                    </Button>
                  )}
                </div>
              </div>
            )}

            {downloading && progress && !progress.done && (
              <div className="space-y-1">
                <ProgressBar
                  value={progress.percent}
                  label={
                    isRtl
                      ? `جاري استقبال ${progress.fileName}...`
                      : `Receiving ${progress.fileName}...`
                  }
                  animated
                />
                <div className="flex justify-between text-[10.5px] text-[var(--color-muted,#475E7A)] tabular-nums">
                  <BidiRatio
                    processed={progress.transferredBytes}
                    total={progress.totalBytes}
                    lang={isRtl}
                  />
                  <BidiSpeed mbps={progress.speedMbps} lang={isRtl} />
                </div>
              </div>
            )}

            {recvMsg && (
              <p
                className={`text-xs font-semibold flex items-start gap-1.5 ${
                  recvMsg.type === 'ok'
                    ? 'text-emerald-600 dark:text-emerald-400'
                    : 'text-rose-600 dark:text-rose-400'
                }`}
              >
                {recvMsg.type === 'ok' ? (
                  <CheckCircle2 className="w-4 h-4 shrink-0 mt-0.5" />
                ) : (
                  <AlertTriangle className="w-4 h-4 shrink-0 mt-0.5" />
                )}
                <span className="break-words">{recvMsg.text}</span>
              </p>
            )}
          </div>
        )}
      </div>
    </Modal>
  );
};
