import React, { useEffect, useState } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { open } from '@tauri-apps/plugin-dialog';
import {
  Archive,
  Bell,
  BookOpen,
  CheckCircle2,
  Compass,
  Cpu,
  Download,
  FileCheck2,
  FolderOpen,
  FolderPlus,
  GitCompare,
  HardDrive,
  History,
  Info,
  MonitorDown,
  Plus,
  RefreshCw,
  RotateCcw,
  Save,
  ShieldAlert,
  ShieldCheck,
  SlidersHorizontal,
  Sparkles,
  Terminal,
  Trash2,
  X,
} from 'lucide-react';
import { Badge, Button, Card, Input, ProgressBar, Switch } from '@/shared/ui';
import { BidiRatio, BidiSpeed } from '@/shared/utils/format';
import { cloneboxApi } from '@/core/ipc/cloneboxApi';
import { useUIStore } from '@/core/store/useUIStore';
import { APP_VERSION } from '@/core/i18n/translations';
import { useJobStore, isCloneBoxJobBusy } from '@/core/store/useJobStore';
import { useTourStore } from '@/features/tour';
import type {
  AppSettings,
  CompressionPolicy,
  ComputeBackend,
  EnvDiffEntry,
  UpdateCheckResult,
} from '@/types/clonebox';

const DEFAULT_FALLBACK_SETTINGS: AppSettings = {
  vaultDir: 'C:\\CloneBoxVault',
  extraVaultDirs: [],
  defaultCompressionLevel: 9,
  closeToTray: true,
  enableNotifications: true,
  customExclusionGlobs: [
    '*.tmp',
    '*.log',
    '**/Crashpad/**',
    '**/Cache/**',
    '**/Code Cache/**',
    '**/GPUCache/**',
  ],
  defaultCompressionPolicy: 'smart_probe_all',
  defaultComputeBackend: 'hybrid',
};

const SUGGESTED_EXCLUSION_GLOBS = [
  '*.tmp',
  '*.dmp',
  '**/*.log',
  '**/Crashpad/**',
  '**/GPUCache/**',
  '**/Code Cache/**',
  '**/node_modules/.cache/**',
  '**/__pycache__/**',
];

export const EngineIntegrationPanel: React.FC = () => {
  const language = useUIStore((s) => s.language);
  const isRtl = language === 'ar';
  const queryClient = useQueryClient();
  const addToast = useJobStore((s) => s.addToast);
  const setIsAdmin = useJobStore((s) => s.setIsAdmin);

  const [draft, setDraft] = useState<AppSettings>(DEFAULT_FALLBACK_SETTINGS);
  const [isDirty, setIsDirty] = useState(false);
  const [newGlob, setNewGlob] = useState('');
  const [newExtraVault, setNewExtraVault] = useState('');
  const [diffSnapshotId, setDiffSnapshotId] = useState<string | null>(null);
  const [diffEntries, setDiffEntries] = useState<EnvDiffEntry[] | null>(null);
  const [diffLoading, setDiffLoading] = useState(false);
  const [updateResult, setUpdateResult] = useState<UpdateCheckResult | null>(null);
  const [checkingUpdates, setCheckingUpdates] = useState(false);
  const [downloadingUpdate, setDownloadingUpdate] = useState(false);
  const updateDownloadProgress = useJobStore((s) => s.updateDownloadProgress);

  const handleCheckUpdatesNow = async () => {
    if (typeof cloneboxApi.checkForUpdates !== 'function') return;
    setCheckingUpdates(true);
    try {
      const res = await cloneboxApi.checkForUpdates();
      setUpdateResult(res);
      updateDraft({ lastUpdateCheckAt: res.checkedAt });
      if (res.updateAvailable) {
        useJobStore.getState().setAvailableUpdate(res);
      }
      addToast({
        title: res.error
          ? isRtl
            ? 'تعذر فحص التحديثات'
            : 'Update Check Failed'
          : res.updateAvailable
            ? isRtl
              ? `تحديث جديد متوفر: v${res.latestVersion}`
              : `Update Available: v${res.latestVersion}`
            : isRtl
              ? 'أنت تستخدم أحدث إصدار'
              : 'You are up to date',
        description: res.error || (res.updateAvailable ? res.releaseName : `v${res.currentVersion}`),
        variant: res.error ? 'warning' : res.updateAvailable ? 'info' : 'success',
      });
    } catch (err) {
      addToast({
        title: isRtl ? 'تعذر فحص التحديثات' : 'Update Check Failed',
        description: err instanceof Error ? err.message : String(err),
        variant: 'danger',
      });
    } finally {
      setCheckingUpdates(false);
    }
  };

  const handleDownloadSettingsUpdate = async () => {
    if (!updateResult?.preferredAsset || typeof cloneboxApi.downloadUpdateInstaller !== 'function') {
      if (updateResult?.releaseUrl) {
        window.open(updateResult.releaseUrl, '_blank', 'noopener,noreferrer');
      }
      return;
    }
    setDownloadingUpdate(true);
    try {
      const dl = await cloneboxApi.downloadUpdateInstaller({
        asset: updateResult.preferredAsset,
        launch: false,
      });
      const jobState = useJobStore.getState();
      if (isCloneBoxJobBusy(jobState)) {
        jobState.setPendingUpdateInstallerPath(dl.filePath);
        addToast({
          title: isRtl
            ? 'تم تحميل التحديث — بانتظار انتهاء العملية الحالية'
            : 'Update Downloaded — Waiting for Active Task',
          description: isRtl
            ? 'سيتم تشغيل ملف التثبيت وإغلاق CloneBox تلقائياً فور انتهاء التغليف أو الفك أو الحذف.'
            : 'The installer will launch and close CloneBox automatically once the current task finishes.',
          variant: 'warning',
        });
      } else {
        addToast({
          title: isRtl
            ? 'تم تحميل التحديث — جاري التشغيل'
            : 'Update Downloaded — Launching Installer',
          description: dl.filePath,
          variant: 'success',
        });
        if (typeof cloneboxApi.launchUpdateInstallerAndExit === 'function') {
          await cloneboxApi.launchUpdateInstallerAndExit({ filePath: dl.filePath });
        }
      }
    } catch (err) {
      addToast({
        title: isRtl ? 'فشل تحميل التحديث' : 'Update Download Failed',
        description: err instanceof Error ? err.message : String(err),
        variant: 'danger',
      });
    } finally {
      setDownloadingUpdate(false);
    }
  };

  // ENV Backups Query
  const {
    data: envBackups = [],
    isLoading: envBackupsLoading,
    refetch: refetchEnvBackups,
  } = useQuery({
    queryKey: ['env-backups'],
    queryFn: async () => {
      if (typeof cloneboxApi.listEnvBackups !== 'function') return [];
      try {
        return (await cloneboxApi.listEnvBackups()) ?? [];
      } catch {
        return [];
      }
    },
    retry: false,
  });

  const createRestorePointMutation = useMutation({
    mutationFn: () =>
      cloneboxApi.createSystemRestorePoint({
        description: `CloneBox Manual Safety Point (${new Date().toISOString().slice(0, 10)})`,
      }),
    onSuccess: (res) => {
      addToast({
        title: res.success
          ? isRtl
            ? 'تم إنشاء نقطة استعادة للنظام'
            : 'System Restore Point Created'
          : isRtl
            ? 'ملاحظة حول نقطة الاستعادة'
            : 'Restore Point Notice',
        description: isRtl ? res.messageAr : res.messageEn,
        variant: res.success ? 'success' : 'warning',
      });
    },
    onError: (err) => {
      addToast({
        title: isRtl ? 'تعذر إنشاء نقطة الاستعادة' : 'Restore Point Failed',
        description: err instanceof Error ? err.message : String(err),
        variant: 'danger',
      });
    },
  });

  const backupEnvMutation = useMutation({
    mutationFn: () => cloneboxApi.backupEnvVars({ reason: 'Manual Snapshot from Settings' }),
    onSuccess: (snap) => {
      void refetchEnvBackups();
      addToast({
        title: isRtl ? 'تم حفظ لقطة متغيرات البيئة' : 'ENV Snapshot Saved',
        description: snap.id,
        variant: 'success',
      });
    },
    onError: (err) => {
      addToast({
        title: isRtl ? 'فشل حفظ لقطة ENV' : 'ENV Backup Failed',
        description: err instanceof Error ? err.message : String(err),
        variant: 'danger',
      });
    },
  });

  const restoreEnvMutation = useMutation({
    mutationFn: (snapshotId: string) =>
      cloneboxApi.restoreEnvBackup({
        snapshotId,
        restoreSystem: Boolean(uacStatus?.isAdmin),
      }),
    onSuccess: (res) => {
      addToast({
        title: res.success
          ? isRtl
            ? 'تمت استعادة متغيرات البيئة بنجاح'
            : 'Environment Variables Restored'
          : isRtl
            ? 'تعذر إكمال استعادة متغيرات البيئة'
            : 'ENV Restore Incomplete',
        description: isRtl ? res.messageAr : res.messageEn,
        variant: res.success ? 'success' : 'warning',
      });
    },
    onError: (err) => {
      addToast({
        title: isRtl ? 'فشلت استعادة متغيرات البيئة' : 'ENV Restore Failed',
        description: err instanceof Error ? err.message : String(err),
        variant: 'danger',
      });
    },
  });

  const handleToggleDiff = async (snapshotId: string) => {
    if (diffSnapshotId === snapshotId) {
      setDiffSnapshotId(null);
      setDiffEntries(null);
      return;
    }
    setDiffSnapshotId(snapshotId);
    setDiffLoading(true);
    try {
      const entries = await cloneboxApi.diffEnvBackup({ snapshotId });
      setDiffEntries(entries ?? []);
    } catch (err) {
      setDiffEntries(null);
      addToast({
        title: isRtl ? 'تعذر حساب الفروقات' : 'Failed to Compute Diff',
        description: err instanceof Error ? err.message : String(err),
        variant: 'danger',
      });
    } finally {
      setDiffLoading(false);
    }
  };

  // App Settings Query
  const {
    data: fetchedSettings,
    isLoading: settingsLoading,
    error: settingsError,
    refetch: refetchSettings,
  } = useQuery({
    queryKey: ['app-settings'],
    queryFn: () => cloneboxApi.getAppSettings(),
    retry: 1,
  });

  useEffect(() => {
    if (fetchedSettings) {
      setDraft(fetchedSettings);
      setIsDirty(false);
    }
  }, [fetchedSettings]);

  // File Association Status
  const {
    data: assocStatus,
    isLoading: assocLoading,
    error: assocError,
    refetch: refetchAssoc,
  } = useQuery({
    queryKey: ['file-association-status'],
    queryFn: () => cloneboxApi.getFileAssociationStatus(),
    retry: 1,
  });

  // UAC Status
  const {
    data: uacStatus,
    isLoading: uacLoading,
    error: uacError,
    refetch: refetchUac,
  } = useQuery({
    queryKey: ['uac-status'],
    queryFn: () => cloneboxApi.getUacStatus(),
    retry: 1,
  });

  // Compute Backend Status (D3D11 GPU / CPU)
  const { data: computeStatus } = useQuery({
    queryKey: ['compute-backends'],
    queryFn: async () => {
      if (typeof cloneboxApi.detectComputeBackends !== 'function') return null;
      try {
        return await cloneboxApi.detectComputeBackends();
      } catch {
        return null;
      }
    },
    staleTime: 60_000,
    retry: false,
  });

  useEffect(() => {
    if (uacStatus) {
      setIsAdmin(Boolean(uacStatus.isAdmin));
    }
  }, [uacStatus, setIsAdmin]);

  const updateDraft = (patch: Partial<AppSettings>) => {
    setDraft((prev) => ({ ...prev, ...patch }));
    setIsDirty(true);
  };

  // Save Settings Mutation
  const saveMutation = useMutation({
    mutationFn: (settings: AppSettings) =>
      cloneboxApi.saveAppSettings({ settings }),
    onSuccess: (saved) => {
      setDraft(saved);
      setIsDirty(false);
      void queryClient.setQueryData(['app-settings'], saved);
      void queryClient.invalidateQueries({ queryKey: ['vault-packages'] });
      addToast({
        title: isRtl ? 'تم حفظ إعدادات المحرك' : 'Engine Settings Saved',
        description: isRtl
          ? 'تم تطبيق المسارات وإعدادات الضغط بنجاح.'
          : 'Vault paths and compression settings saved.',
        variant: 'success',
      });
    },
    onError: (err) => {
      addToast({
        title: isRtl ? 'فشل حفظ الإعدادات' : 'Failed to Save Settings',
        description: err instanceof Error ? err.message : String(err),
        variant: 'danger',
      });
    },
  });

  // File Association Toggle Mutation
  const assocMutation = useMutation({
    mutationFn: (enabled: boolean) =>
      cloneboxApi.setFileAssociation({ enabled }),
    onSuccess: (res) => {
      void queryClient.setQueryData(['file-association-status'], res);
      addToast({
        title: res.enabled
          ? isRtl
            ? 'تم ربط امتداد .clonebox في ويندوز'
            : 'Registered .clonebox File Association'
          : isRtl
            ? 'تم إلغاء ربط امتداد .clonebox'
            : 'Unregistered .clonebox File Association',
        variant: 'success',
      });
    },
    onError: (err) => {
      addToast({
        title: isRtl ? 'فشل تحديث ارتباط الملفات' : 'File Association Update Failed',
        description: err instanceof Error ? err.message : String(err),
        variant: 'danger',
      });
    },
  });

  // Restart as Admin Mutation
  const elevateMutation = useMutation({
    mutationFn: () => cloneboxApi.restartAsAdmin({ args: [] }),
    onError: (err) => {
      addToast({
        title: isRtl ? 'تعذر إعادة التشغيل كمسؤول' : 'Elevation Failed',
        description: err instanceof Error ? err.message : String(err),
        variant: 'warning',
      });
    },
  });

  const handleBrowseVaultDir = async () => {
    try {
      const selected = await open({
        directory: true,
        multiple: false,
        defaultPath: draft.vaultDir || undefined,
        title: isRtl ? 'اختر مجلد خزنة Box Vault الافتراضي' : 'Select Default Box Vault Folder',
      });
      if (typeof selected === 'string' && selected.trim()) {
        updateDraft({ vaultDir: selected.trim() });
      }
    } catch (err) {
      addToast({
        title: isRtl ? 'تعذر فتح مستعرض المجلدات' : 'Folder Picker Error',
        description: err instanceof Error ? err.message : String(err),
        variant: 'warning',
      });
    }
  };

  const handleBrowseExtraVault = async () => {
    try {
      const selected = await open({
        directory: true,
        multiple: false,
        title: isRtl ? 'إضافة مجلد خزنة إضافي' : 'Add Extra Vault Folder',
      });
      if (typeof selected === 'string' && selected.trim()) {
        const clean = selected.trim();
        if (!draft.extraVaultDirs.includes(clean) && clean !== draft.vaultDir) {
          updateDraft({ extraVaultDirs: [...draft.extraVaultDirs, clean] });
        }
      }
    } catch (err) {
      addToast({
        title: isRtl ? 'تعذر فتح مستعرض المجلدات' : 'Folder Picker Error',
        description: err instanceof Error ? err.message : String(err),
        variant: 'warning',
      });
    }
  };

  const handleAddExtraVaultManual = () => {
    const clean = newExtraVault.trim();
    if (!clean) return;
    if (!draft.extraVaultDirs.includes(clean) && clean !== draft.vaultDir) {
      updateDraft({ extraVaultDirs: [...draft.extraVaultDirs, clean] });
    }
    setNewExtraVault('');
  };

  const handleAddGlob = (pattern?: string) => {
    const clean = (pattern ?? newGlob).trim();
    if (!clean) return;
    if (!draft.customExclusionGlobs.includes(clean)) {
      updateDraft({
        customExclusionGlobs: [...draft.customExclusionGlobs, clean],
      });
    }
    if (!pattern) setNewGlob('');
  };

  const compressionHint =
    draft.defaultCompressionLevel <= 5
      ? isRtl
        ? 'سريع جداً (ضغط خفيف)'
        : 'Ultra Fast (Light Ratio)'
      : draft.defaultCompressionLevel <= 12
        ? isRtl
          ? 'متوازن (موصى به)'
          : 'Balanced (Recommended)'
        : isRtl
          ? 'أقصى ضغط (حجم أصغر)'
          : 'Maximum Compression';

  return (
    <div className="space-y-4">
      {/* Unsaved Save Bar */}
      <Card className="p-4 sm:p-5 space-y-4">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex items-center gap-2.5 min-w-0">
            <div className="w-9 h-9 rounded-xl bg-[#00A0FF]/12 border border-[#00A0FF]/25 flex items-center justify-center text-[var(--color-primary,#00A0FF)] shrink-0">
              <Archive className="w-4 h-4" />
            </div>
            <div className="min-w-0">
              <h2 className="text-sm sm:text-base font-bold text-[var(--color-title,#0E284D)] truncate">
                {isRtl ? 'خزنة الحزم ومحرك الضغط (Vault & Engine)' : 'Box Vault & Compression Engine'}
              </h2>
              <p className="text-xs text-[var(--color-muted,#475E7A)] truncate">
                {isRtl
                  ? 'تحكم بمسار حفظ حزم .clonebox ومستوى ضغط Deflate/Brotli وسياسة الضغط وكرت الشاشة.'
                  : 'Configure .clonebox storage locations, Deflate/Brotli compression policy, and CPU/GPU compute.'}
              </p>
            </div>
          </div>

          <div className="flex flex-wrap items-center gap-2">
            {isDirty && (
              <Badge variant="warning">
                {isRtl ? 'تعديلات غير محفوظة' : 'Unsaved Changes'}
              </Badge>
            )}
            <Button
              variant="outline"
              size="sm"
              onClick={() => void refetchSettings()}
              loading={settingsLoading}
            >
              {!settingsLoading && <RefreshCw className="w-3.5 h-3.5" />}
              <span>{isRtl ? 'إعادة تحميل' : 'Reload'}</span>
            </Button>
            <Button
              variant="primary"
              size="sm"
              disabled={saveMutation.isPending}
              loading={saveMutation.isPending}
              onClick={() => saveMutation.mutate(draft)}
            >
              {!saveMutation.isPending && <Save className="w-3.5 h-3.5" />}
              <span>{isRtl ? 'حفظ الإعدادات' : 'Save Settings'}</span>
            </Button>
          </div>
        </div>

        {settingsError && (
          <div className="rounded-xl border border-amber-500/30 bg-amber-500/10 p-3 text-xs text-amber-800 dark:text-amber-200">
            {settingsError instanceof Error ? settingsError.message : String(settingsError)}
          </div>
        )}

        {/* Default Vault Dir */}
        <div className="space-y-2 pt-2 border-t border-[var(--surface-border,#DDE7F3)]">
          <div className="flex flex-col sm:flex-row sm:items-end gap-2">
            <div className="flex-1 min-w-0">
              <Input
                label={isRtl ? 'مجلد الخزنة الافتراضي (Default Box Vault)' : 'Default Box Vault Folder'}
                value={draft.vaultDir}
                onChange={(e) => updateDraft({ vaultDir: e.target.value })}
                placeholder="C:\CloneBoxVault"
                className="font-mono text-xs"
              />
            </div>
            <div className="flex items-center gap-2 shrink-0">
              <Button variant="outline" size="md" onClick={() => void handleBrowseVaultDir()} className="h-10">
                <FolderOpen className="w-4 h-4" />
                <span>{isRtl ? 'استعراض' : 'Browse'}</span>
              </Button>
              <Button
                variant="outline"
                size="md"
                onClick={() => void cloneboxApi.openInExplorer({ path: draft.vaultDir })}
                disabled={!draft.vaultDir.trim()}
                className="h-10"
              >
                <HardDrive className="w-4 h-4" />
                <span>{isRtl ? 'فتح' : 'Open'}</span>
              </Button>
            </div>
          </div>
        </div>

        {/* Extra Vault Dirs */}
        <div className="space-y-2">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <label className="text-xs font-bold text-[var(--color-title,#0E284D)]">
              {isRtl
                ? `مجلدات الخزنة الإضافية (${draft.extraVaultDirs.length})`
                : `Extra Vault Folders (${draft.extraVaultDirs.length})`}
            </label>
            <Button variant="outline" size="sm" onClick={() => void handleBrowseExtraVault()} className="h-8 text-xs">
              <FolderPlus className="w-3.5 h-3.5" />
              <span>{isRtl ? 'اختيار مجلد إضافي' : 'Browse Extra Folder'}</span>
            </Button>
          </div>

          <div className="flex gap-2">
            <Input
              value={newExtraVault}
              onChange={(e) => setNewExtraVault(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'Enter') {
                  e.preventDefault();
                  handleAddExtraVaultManual();
                }
              }}
              placeholder="D:\Backups\CloneBox"
              className="font-mono text-xs"
            />
            <Button variant="outline" size="md" onClick={handleAddExtraVaultManual} className="h-10">
              <Plus className="w-4 h-4" />
            </Button>
          </div>

          {draft.extraVaultDirs.length > 0 && (
            <div className="space-y-1.5">
              {draft.extraVaultDirs.map((dir) => (
                <div
                  key={dir}
                  className="flex items-center justify-between gap-2 px-3 py-2 rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/45 dark:bg-slate-900/40 text-xs font-mono"
                >
                  <span className="truncate selectable-text">{dir}</span>
                  <button
                    type="button"
                    onClick={() =>
                      updateDraft({
                        extraVaultDirs: draft.extraVaultDirs.filter((d) => d !== dir),
                      })
                    }
                    className="text-rose-500 hover:bg-rose-500/10 p-1 rounded shrink-0"
                    aria-label="Remove extra vault folder"
                  >
                    <Trash2 className="w-3.5 h-3.5" />
                  </button>
                </div>
              ))}
            </div>
          )}
        </div>

        {/* Deflate/Brotli Compression Slider */}
        <div className="space-y-3 pt-3 border-t border-[var(--surface-border,#DDE7F3)]">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <label className="text-xs font-bold text-[var(--color-title,#0E284D)] flex items-center gap-1.5">
              <SlidersHorizontal className="w-3.5 h-3.5 text-[var(--color-primary,#00A0FF)]" />
              <span>
                {isRtl
                  ? 'مستوى الضغط الافتراضي: Deflate (1–9) / Brotli (10–19)'
                  : 'Default Compression Level: Deflate (1–9) / Brotli (10–19)'}
              </span>
            </label>
            <div className="flex items-center gap-2">
              <Badge variant="primary" className="tabular-nums">
                {draft.defaultCompressionLevel <= 9 ? 'Deflate' : 'Brotli'} L{draft.defaultCompressionLevel}
              </Badge>
              <Badge variant="neutral">{compressionHint}</Badge>
            </div>
          </div>
          <input
            type="range"
            min={1}
            max={19}
            step={1}
            value={draft.defaultCompressionLevel}
            onChange={(e) =>
              updateDraft({ defaultCompressionLevel: Number(e.target.value) })
            }
            aria-label="Compression level"
            className="w-full accent-[var(--color-primary,#00A0FF)] cursor-pointer"
          />
          <div className="flex justify-between text-[10px] text-[var(--color-muted,#475E7A)] tabular-nums">
            <span>1 ({isRtl ? 'أسرع' : 'Fastest'})</span>
            <span>9 ({isRtl ? 'متوازن' : 'Balanced'})</span>
            <span>19 ({isRtl ? 'أقصى ضغط' : 'Ultra'})</span>
          </div>

          {/* Default Compression Policy */}
          <div className="grid grid-cols-1 md:grid-cols-2 gap-3 pt-2">
            <div className="space-y-1.5">
              <label className="text-xs font-bold text-[var(--color-title,#0E284D)] block">
                {isRtl ? 'سياسة التعامل مع الملفات المضغوطة افتراضياً' : 'Default Compression Policy'}
              </label>
              <select
                aria-label="Default compression policy"
                value={draft.defaultCompressionPolicy ?? 'smart_probe_all'}
                onChange={(e) =>
                  updateDraft({ defaultCompressionPolicy: e.target.value as CompressionPolicy })
                }
                className="w-full h-10 rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--surface-card,#FFFFFF)] px-3 text-xs font-semibold text-[var(--color-title,#0E284D)]"
              >
                <option value="smart_probe_all">
                  {isRtl
                    ? 'فحص ذكي لكل الملفات (بدون تخطي الامتدادات — موصى به)'
                    : 'Smart Probe All (No extension skip — Recommended)'}
                </option>
                <option value="force_compress_all">
                  {isRtl
                    ? 'ضغط حقيقي لكل أنواع الملفات (الأقوى — أبطأ)'
                    : 'Force Compress All Files (Strongest — Slower)'}
                </option>
                <option value="fast_skip">
                  {isRtl
                    ? 'تخطي سريع للملفات المضغوطة مسبقاً (الأسرع)'
                    : 'Fast Skip Known Compressed (Fastest)'}
                </option>
              </select>
            </div>

            <div className="space-y-1.5">
              <div className="flex items-center justify-between gap-2">
                <label className="text-xs font-bold text-[var(--color-title,#0E284D)]">
                  {isRtl ? 'وحدة المعالجة الافتراضية (CPU / GPU)' : 'Default Compute Backend'}
                </label>
                {computeStatus && (
                  <Badge
                    variant={computeStatus.gpuAvailable ? 'success' : 'warning'}
                    className="text-[10px]"
                  >
                    <Cpu className="w-3 h-3" />
                    <span>
                      {computeStatus.gpuAvailable
                        ? computeStatus.adapterName || 'GPU Ready'
                        : isRtl
                          ? 'CPU فقط (لا يوجد GPU مدعوم)'
                          : 'CPU Fallback'}
                    </span>
                  </Badge>
                )}
              </div>
              <select
                aria-label="Default compute backend"
                value={draft.defaultComputeBackend ?? 'hybrid'}
                onChange={(e) =>
                  updateDraft({ defaultComputeBackend: e.target.value as ComputeBackend })
                }
                className="w-full h-10 rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--surface-card,#FFFFFF)] px-3 text-xs font-semibold text-[var(--color-title,#0E284D)]"
              >
                <option value="hybrid">
                  {isRtl
                    ? 'مدمج (CPU + GPU Direct3D 11 معاً — موصى به)'
                    : 'Hybrid (CPU + D3D11 GPU Together — Recommended)'}
                </option>
                <option value="gpu">
                  {isRtl
                    ? 'كرت الشاشة للتحليل المتوازي + المعالج للضغط (GPU)'
                    : 'GPU-Assisted Analysis + CPU Codec (GPU)'}
                </option>
                <option value="cpu">
                  {isRtl ? 'المعالج فقط (CPU)' : 'CPU Only'}
                </option>
              </select>
            </div>
          </div>

          <div className="flex flex-wrap items-center justify-between gap-2 pt-1">
            <label className="text-[11px] text-[var(--color-muted,#475E7A)]">
              {isRtl
                ? 'حد أقصى لخيوط المعالجة المشتركة بين الحزم المتزامنة (اتركه فارغاً للتلقائي)'
                : 'Max shared worker threads across concurrent packs (blank = auto)'}
            </label>
            <input
              type="number"
              min={1}
              max={32}
              value={draft.maxWorkers ?? ''}
              placeholder={isRtl ? 'تلقائي' : 'Auto'}
              onChange={(e) => {
                const raw = e.target.value.trim();
                if (!raw) {
                  updateDraft({ maxWorkers: undefined });
                } else {
                  const n = Math.max(1, Math.min(32, Math.floor(Number(raw) || 1)));
                  updateDraft({ maxWorkers: n });
                }
              }}
              className="w-24 h-8 rounded-lg border border-[var(--surface-border,#DDE7F3)] bg-[var(--surface-card,#FFFFFF)] px-2.5 text-xs font-mono text-[var(--color-title,#0E284D)]"
            />
          </div>
        </div>

        {/* System Tray & Native Notifications Switches */}
        <div className="grid grid-cols-1 md:grid-cols-2 gap-3 pt-3 border-t border-[var(--surface-border,#DDE7F3)]">
          <div className="p-3 rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/40 dark:bg-slate-900/40">
            <div className="flex items-start gap-2.5">
              <MonitorDown className="w-4 h-4 text-[var(--color-primary,#00A0FF)] mt-0.5 shrink-0" />
              <div className="flex-1 min-w-0">
                <Switch
                  checked={draft.closeToTray}
                  onChange={(val) => updateDraft({ closeToTray: val })}
                  label={isRtl ? 'التصغير إلى شريط النظام (Tray)' : 'Close to System Tray'}
                  description={
                    isRtl
                      ? 'إبقاء CloneBox يعمل بالخلفية عند إغلاق النافذة.'
                      : 'Keep CloneBox running in the Windows tray when closing the window.'
                  }
                />
              </div>
            </div>
          </div>

          <div className="p-3 rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/40 dark:bg-slate-900/40">
            <div className="flex items-start gap-2.5">
              <Bell className="w-4 h-4 text-[var(--color-primary,#00A0FF)] mt-0.5 shrink-0" />
              <div className="flex-1 min-w-0">
                <Switch
                  checked={draft.enableNotifications}
                  onChange={(val) => updateDraft({ enableNotifications: val })}
                  label={isRtl ? 'إشعارات ويندوز الأصلية' : 'Native Windows Notifications'}
                  description={
                    isRtl
                      ? 'إظهار إشعار سطح مكتب عند اكتمال التغليف أو الاستعادة.'
                      : 'Send native Windows toast notifications when pack/restore jobs finish.'
                  }
                />
              </div>
            </div>
          </div>
        </div>
      </Card>

      {/* Windows Integration: File Association & UAC */}
      <div className="grid grid-cols-1 lg:grid-cols-2 gap-4">
        {/* File Association Card */}
        <Card className="p-4 sm:p-5 space-y-3">
          <div className="flex items-start justify-between gap-2">
            <div className="flex items-center gap-2.5 min-w-0">
              <div className="w-9 h-9 rounded-xl bg-[#00A0FF]/12 border border-[#00A0FF]/25 flex items-center justify-center text-[var(--color-primary,#00A0FF)] shrink-0">
                <FileCheck2 className="w-4 h-4" />
              </div>
              <div className="min-w-0">
                <h3 className="text-sm font-bold text-[var(--color-title,#0E284D)] truncate">
                  {isRtl ? 'ربط امتداد .clonebox في ويندوز' : 'Windows .clonebox File Association'}
                </h3>
                <p className="text-[11px] text-[var(--color-muted,#475E7A)]">
                  {isRtl
                    ? 'افتح أي حزمة .clonebox بنقرة مزدوجة مباشرة داخل معالج الاستعادة.'
                    : 'Double-click any .clonebox bundle in Explorer to open it in Restore Wizard.'}
                </p>
              </div>
            </div>

            {assocLoading ? (
              <Badge variant="neutral">{isRtl ? 'فحص...' : 'Checking...'}</Badge>
            ) : assocStatus?.enabled ? (
              <Badge variant="success">
                <CheckCircle2 className="w-3 h-3" />
                <span>{isRtl ? 'مرتبط' : 'Registered'}</span>
              </Badge>
            ) : (
              <Badge variant="warning">{isRtl ? 'غير مرتبط' : 'Not Registered'}</Badge>
            )}
          </div>

          {assocError && (
            <p className="text-xs text-amber-600 dark:text-amber-400 break-words">
              {assocError instanceof Error ? assocError.message : String(assocError)}
            </p>
          )}

          {assocStatus?.registeredCommand && (
            <p className="text-[11px] font-mono text-[var(--color-muted,#475E7A)] bg-[var(--background,#F3F7FC)]/60 dark:bg-slate-900/50 rounded-lg p-2 break-all selectable-text">
              {assocStatus.registeredCommand}
            </p>
          )}

          <div className="flex flex-wrap items-center gap-2 pt-1">
            <Button
              variant={assocStatus?.enabled ? 'outline' : 'primary'}
              size="sm"
              loading={assocMutation.isPending}
              onClick={() => assocMutation.mutate(!assocStatus?.enabled)}
            >
              {assocStatus?.enabled
                ? isRtl
                  ? 'إلغاء ربط الامتداد'
                  : 'Unregister .clonebox'
                : isRtl
                  ? 'ربط امتداد .clonebox الآن'
                  : 'Register .clonebox Now'}
            </Button>
            <Button variant="ghost" size="sm" onClick={() => void refetchAssoc()}>
              <RefreshCw className="w-3.5 h-3.5" />
            </Button>
          </div>
        </Card>

        {/* UAC Elevation Status Card */}
        <Card className="p-4 sm:p-5 space-y-3">
          <div className="flex items-start justify-between gap-2">
            <div className="flex items-center gap-2.5 min-w-0">
              <div
                className={`w-9 h-9 rounded-xl border flex items-center justify-center shrink-0 ${
                  uacStatus?.isAdmin
                    ? 'bg-emerald-500/12 border-emerald-500/25 text-emerald-500'
                    : 'bg-amber-500/12 border-amber-500/25 text-amber-500'
                }`}
              >
                {uacStatus?.isAdmin ? (
                  <ShieldCheck className="w-4 h-4" />
                ) : (
                  <ShieldAlert className="w-4 h-4" />
                )}
              </div>
              <div className="min-w-0">
                <h3 className="text-sm font-bold text-[var(--color-title,#0E284D)] truncate">
                  {isRtl ? 'صلاحيات النظام (UAC Elevation)' : 'UAC Elevation Status'}
                </h3>
                <p className="text-[11px] text-[var(--color-muted,#475E7A)]">
                  {isRtl
                    ? 'مطلوبة لنقل مجلدات Program Files أو كتابة مفاتيح HKLM في الريجستري.'
                    : 'Required when modifying Program Files, HKLM registry, or system ENV vars.'}
                </p>
              </div>
            </div>

            {uacLoading ? (
              <Badge variant="neutral">{isRtl ? 'فحص...' : 'Checking...'}</Badge>
            ) : uacStatus?.isAdmin ? (
              <Badge variant="success">{isRtl ? 'مسؤول (Admin)' : 'Administrator'}</Badge>
            ) : (
              <Badge variant="warning">{isRtl ? 'مستخدم قياسي' : 'Standard User'}</Badge>
            )}
          </div>

          {uacError && (
            <p className="text-xs text-amber-600 dark:text-amber-400 break-words">
              {uacError instanceof Error ? uacError.message : String(uacError)}
            </p>
          )}

          <div className="flex flex-wrap items-center gap-2 pt-1">
            <Button
              variant={uacStatus?.isAdmin ? 'outline' : 'primary'}
              size="sm"
              disabled={Boolean(uacStatus?.isAdmin) || elevateMutation.isPending}
              loading={elevateMutation.isPending}
              onClick={() => elevateMutation.mutate()}
            >
              <ShieldCheck className="w-3.5 h-3.5" />
              <span>
                {uacStatus?.isAdmin
                  ? isRtl
                    ? 'يعمل بصلاحيات المسؤول بالفعل'
                    : 'Running as Administrator'
                  : isRtl
                    ? 'إعادة التشغيل كمسؤول'
                    : 'Restart as Administrator'}
              </span>
            </Button>
            <Button variant="ghost" size="sm" onClick={() => void refetchUac()}>
              <RefreshCw className="w-3.5 h-3.5" />
            </Button>
          </div>
        </Card>
      </div>

      {/* Smart Exclusion Globs Editor */}
      <Card className="p-4 sm:p-5 space-y-3">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex items-center gap-2">
            <Sparkles className="w-4 h-4 text-[var(--color-primary,#00A0FF)]" />
            <div>
              <h3 className="text-sm font-bold text-[var(--color-title,#0E284D)]">
                {isRtl
                  ? `استثناءات التغليف الذكية (Smart Exclusion Globs — ${draft.customExclusionGlobs.length})`
                  : `Smart Exclusion Globs (${draft.customExclusionGlobs.length})`}
              </h3>
              <p className="text-xs text-[var(--color-muted,#475E7A)]">
                {isRtl
                  ? 'أنماط الملفات المؤقتة وغير الضرورية التي يتجاهلها محرك التغليف لتقليص حجم الحزمة.'
                  : 'Junk and temporary file patterns excluded automatically during packaging.'}
              </p>
            </div>
          </div>
        </div>

        <div className="flex gap-2">
          <Input
            value={newGlob}
            onChange={(e) => setNewGlob(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Enter') {
                e.preventDefault();
                handleAddGlob();
              }
            }}
            placeholder="*.tmp / **/Crashpad/**"
            className="font-mono text-xs"
          />
          <Button variant="outline" size="md" onClick={() => handleAddGlob()} className="h-10">
            <Plus className="w-4 h-4" />
            <span>{isRtl ? 'إضافة' : 'Add'}</span>
          </Button>
        </div>

        {/* Active Globs */}
        {draft.customExclusionGlobs.length > 0 && (
          <div className="flex flex-wrap gap-1.5">
            {draft.customExclusionGlobs.map((glob) => (
              <Badge key={glob} variant="primary" className="gap-1.5 font-mono text-[11px]">
                <span>{glob}</span>
                <button
                  type="button"
                  onClick={() =>
                    updateDraft({
                      customExclusionGlobs: draft.customExclusionGlobs.filter((g) => g !== glob),
                    })
                  }
                  aria-label={`Remove ${glob}`}
                  className="hover:text-rose-500"
                >
                  <X className="w-3 h-3" />
                </button>
              </Badge>
            ))}
          </div>
        )}

        {/* Quick Suggested Globs */}
        <div className="flex flex-wrap items-center gap-1.5 pt-2 border-t border-[var(--surface-border,#DDE7F3)]">
          <span className="text-[11px] text-[var(--color-muted,#475E7A)]">
            {isRtl ? 'أنماط مقترحة:' : 'Quick add:'}
          </span>
          {SUGGESTED_EXCLUSION_GLOBS.filter(
            (g) => !draft.customExclusionGlobs.includes(g)
          ).map((glob) => (
            <button
              key={glob}
              type="button"
              onClick={() => handleAddGlob(glob)}
              className="px-2 py-0.5 rounded-lg border border-[var(--surface-border,#DDE7F3)] text-[11px] font-mono text-[var(--color-muted,#475E7A)] hover:border-[var(--color-primary,#00A0FF)] hover:text-[var(--color-primary,#00A0FF)] transition-colors"
            >
              + {glob}
            </button>
          ))}
        </div>
      </Card>

      {/* System Safety Net: Restore Point & ENV Snapshots */}
      <Card data-testid="settings-system-safety-card" className="p-4 sm:p-5 space-y-4">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div className="flex items-center gap-2.5 min-w-0">
            <div className="w-9 h-9 rounded-xl bg-emerald-500/12 border border-emerald-500/25 flex items-center justify-center text-emerald-500 shrink-0">
              <History className="w-4 h-4" />
            </div>
            <div className="min-w-0">
              <h3 className="text-sm font-bold text-[var(--color-title,#0E284D)] truncate">
                {isRtl
                  ? 'الأمان واستعادة متغيرات البيئة (System Safety)'
                  : 'System Safety Net & ENV Snapshots'}
              </h3>
              <p className="text-xs text-[var(--color-muted,#475E7A)]">
                {isRtl
                  ? 'أنشئ نقطة استعادة للنظام أو لقطة دائمة من متغيرات البيئة وقارن الفروقات أو استرجعها بنقرة واحدة.'
                  : 'Capture a Windows Restore Point or permanent ENV snapshot, inspect diffs, and restore in one click.'}
              </p>
            </div>
          </div>

          <div className="flex flex-wrap items-center gap-2 shrink-0">
            <Button
              variant="outline"
              size="sm"
              loading={createRestorePointMutation.isPending}
              onClick={() => createRestorePointMutation.mutate()}
            >
              <ShieldCheck className="w-3.5 h-3.5" />
              <span>
                {isRtl ? 'نقطة استعادة للنظام' : 'Create Restore Point'}
              </span>
            </Button>
            <Button
              variant="primary"
              size="sm"
              loading={backupEnvMutation.isPending}
              onClick={() => backupEnvMutation.mutate()}
            >
              <Terminal className="w-3.5 h-3.5" />
              <span>{isRtl ? 'لقطة ENV جديدة' : 'New ENV Snapshot'}</span>
            </Button>
            <Button
              variant="ghost"
              size="sm"
              onClick={() => void refetchEnvBackups()}
              loading={envBackupsLoading}
              aria-label="Refresh ENV backups"
            >
              {!envBackupsLoading && <RefreshCw className="w-3.5 h-3.5" />}
            </Button>
          </div>
        </div>

        {envBackups.length === 0 ? (
          <div className="rounded-xl border border-dashed border-[var(--surface-border,#DDE7F3)] p-4 text-center text-xs text-[var(--color-muted,#475E7A)]">
            {isRtl
              ? 'لا توجد لقطات ENV محفوظة بعد — اضغط «لقطة ENV جديدة» لحفظ نسخة JSON و.reg.'
              : 'No ENV snapshots saved yet — click "New ENV Snapshot" to save a JSON + .reg backup.'}
          </div>
        ) : (
          <div className="space-y-2 max-h-80 overflow-y-auto pe-1">
            {envBackups.map((snap) => {
              const isExpanded = diffSnapshotId === snap.id;
              return (
                <div
                  key={snap.id}
                  className="rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/45 dark:bg-slate-900/40 p-3 space-y-2"
                >
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <div className="min-w-0 space-y-0.5">
                      <div className="flex flex-wrap items-center gap-1.5">
                        <span className="text-xs font-extrabold text-[var(--color-title,#0E284D)] truncate">
                          {snap.reason || snap.id}
                        </span>
                        <Badge variant="neutral" className="font-mono text-[10px]">
                          User: {snap.userVarCount} • Sys: {snap.systemVarCount}
                        </Badge>
                        {snap.regFilePath && (
                          <Badge variant="success" className="font-mono text-[10px]">
                            .reg
                          </Badge>
                        )}
                      </div>
                      <p dir="ltr" className="text-[10px] font-mono text-[var(--color-muted,#475E7A)]">
                        {snap.createdAt} • {snap.id}
                      </p>
                    </div>

                    <div className="flex flex-wrap items-center gap-1.5 shrink-0">
                      <Button
                        variant="outline"
                        size="sm"
                        onClick={() => void handleToggleDiff(snap.id)}
                        loading={isExpanded && diffLoading}
                        className="h-7 text-[11px]"
                      >
                        <GitCompare className="w-3 h-3" />
                        <span>{isRtl ? 'معاينة الفروقات' : 'Diff'}</span>
                      </Button>
                      <Button
                        variant="secondary"
                        size="sm"
                        loading={restoreEnvMutation.isPending}
                        onClick={() => restoreEnvMutation.mutate(snap.id)}
                        className="h-7 text-[11px]"
                      >
                        <RotateCcw className="w-3 h-3" />
                        <span>{isRtl ? 'استعادة فورية' : 'Restore'}</span>
                      </Button>
                    </div>
                  </div>

                  {isExpanded && !diffLoading && diffEntries !== null && (
                    <div className="pt-2 border-t border-[var(--surface-border,#DDE7F3)] space-y-1.5">
                      {diffEntries.length === 0 ? (
                        <p className="text-[11px] text-emerald-700 dark:text-emerald-300 font-semibold">
                          {isRtl
                            ? 'لا توجد فروقات بين متغيرات البيئة الحالية وهذه اللقطة.'
                            : 'Current environment variables match this snapshot identically.'}
                        </p>
                      ) : (
                        <div className="space-y-1 max-h-40 overflow-y-auto pe-1">
                          {diffEntries.map((entry, idx) => (
                            <div
                              key={`${entry.scope}-${entry.name}-${idx}`}
                              className="rounded-lg border border-[var(--surface-border,#DDE7F3)] bg-[var(--surface-card,#FFFFFF)] p-2 text-[10px] font-mono space-y-0.5"
                              dir="ltr"
                            >
                              <div className="flex items-center justify-between gap-2">
                                <span className="font-bold">
                                  [{entry.scope}] {entry.name}
                                </span>
                                <Badge
                                  variant={
                                    entry.kind === 'added'
                                      ? 'success'
                                      : entry.kind === 'removed'
                                        ? 'danger'
                                        : 'warning'
                                  }
                                  className="text-[9px] uppercase"
                                >
                                  {entry.kind}
                                </Badge>
                              </div>
                              {entry.snapshotValue !== undefined && (
                                <p className="text-emerald-700 dark:text-emerald-300 break-all">
                                  snap: {entry.snapshotValue}
                                </p>
                              )}
                              {entry.currentValue !== undefined && (
                                <p className="text-[var(--color-muted,#475E7A)] break-all">
                                  now: {entry.currentValue}
                                </p>
                              )}
                            </div>
                          ))}
                        </div>
                      )}
                    </div>
                  )}
                </div>
              );
            })}
          </div>
        )}
      </Card>

      {/* Auto-Update Checker (GitHub Releases) */}
      <Card data-testid="settings-auto-update-card" className="p-4 sm:p-5 space-y-3.5">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div className="flex items-center gap-2.5 min-w-0">
            <div className="w-9 h-9 rounded-xl bg-[#00A0FF]/12 border border-[#00A0FF]/25 flex items-center justify-center text-[var(--color-primary,#00A0FF)] shrink-0">
              <Download className="w-4 h-4" />
            </div>
            <div className="min-w-0">
              <h3 className="text-sm font-bold text-[var(--color-title,#0E284D)] truncate">
                {isRtl
                  ? 'التحديثات التلقائية (GitHub Releases)'
                  : 'Automatic Updates (GitHub Releases)'}
              </h3>
              <p className="text-xs text-[var(--color-muted,#475E7A)]">
                {isRtl
                  ? 'يفحص مستودع Ammar-AR7/CloneBox في الخلفية وينبّهك عند صدور نسخة جديدة.'
                  : 'Silently checks Ammar-AR7/CloneBox releases and notifies you when a new version is available.'}
              </p>
            </div>
          </div>

          <Button
            variant="primary"
            size="sm"
            data-testid="check-updates-now-btn"
            loading={checkingUpdates}
            onClick={() => void handleCheckUpdatesNow()}
          >
            <RefreshCw className="w-3.5 h-3.5" />
            <span>{isRtl ? 'فحص التحديثات الآن' : 'Check for Updates Now'}</span>
          </Button>
        </div>

        <div className="grid grid-cols-1 md:grid-cols-2 gap-3 pt-1">
          <div className="p-3 rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/40 dark:bg-slate-900/40">
            <Switch
              checked={draft.autoCheckUpdates !== false}
              onChange={(val) => updateDraft({ autoCheckUpdates: val })}
              label={isRtl ? 'تفعيل الفحص التلقائي عن التحديثات' : 'Enable automatic update checks'}
              description={
                draft.lastUpdateCheckAt
                  ? isRtl
                    ? `آخر فحص: ${draft.lastUpdateCheckAt}`
                    : `Last checked: ${draft.lastUpdateCheckAt}`
                  : isRtl
                    ? 'لم يتم إجراء فحص يدوي بعد'
                    : 'Not checked yet'
              }
            />
          </div>

          <div className="p-3 rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/40 dark:bg-slate-900/40 flex flex-col justify-center gap-1.5">
            <label className="text-xs font-bold text-[var(--color-title,#0E284D)]">
              {isRtl ? 'فترة الفحص التلقائي' : 'Check interval'}
            </label>
            <select
              value={draft.updateCheckIntervalMinutes ?? 30}
              onChange={(e) =>
                updateDraft({ updateCheckIntervalMinutes: Number(e.target.value) })
              }
              disabled={draft.autoCheckUpdates === false}
              className="h-9 rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--surface-card,#FFFFFF)] px-3 text-xs font-semibold text-[var(--color-title,#0E284D)] disabled:opacity-50"
            >
              <option value={15}>{isRtl ? 'كل 15 دقيقة' : 'Every 15 minutes'}</option>
              <option value={30}>{isRtl ? 'كل 30 دقيقة (الافتراضي)' : 'Every 30 minutes (default)'}</option>
              <option value={60}>{isRtl ? 'كل ساعة' : 'Every hour'}</option>
              <option value={360}>{isRtl ? 'كل 6 ساعات' : 'Every 6 hours'}</option>
              <option value={1440}>{isRtl ? 'يومياً' : 'Daily'}</option>
            </select>
          </div>
        </div>

        {updateResult && (
          <div
            data-testid="settings-update-result"
            className={`rounded-xl border p-3.5 space-y-2 text-xs ${
              updateResult.error
                ? 'border-amber-500/35 bg-amber-500/10'
                : updateResult.updateAvailable
                  ? 'border-[#00A0FF]/40 bg-[#00A0FF]/[0.07]'
                  : 'border-emerald-500/35 bg-emerald-500/10'
            }`}
          >
            {updateResult.error ? (
              <p className="font-semibold text-amber-800 dark:text-amber-200">
                {updateResult.error}
              </p>
            ) : updateResult.updateAvailable ? (
              <>
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div className="flex items-center gap-2">
                    <Badge variant="primary">v{updateResult.latestVersion}</Badge>
                    <span className="font-bold text-[var(--color-title,#0E284D)]">
                      {updateResult.releaseName}
                    </span>
                  </div>
                  <Button
                    size="sm"
                    variant="primary"
                    loading={downloadingUpdate}
                    onClick={() => void handleDownloadSettingsUpdate()}
                  >
                    <Download className="w-3.5 h-3.5" />
                    <span>
                      {updateResult.preferredAsset
                        ? isRtl
                          ? 'تحميل وتثبيت'
                          : 'Download & Install'
                        : isRtl
                          ? 'فتح صفحة الإصدار'
                          : 'Open Release'}
                    </span>
                  </Button>
                </div>
                {downloadingUpdate && updateDownloadProgress && !updateDownloadProgress.done && (
                  <div className="rounded-xl border border-[#00A0FF]/30 bg-[#00A0FF]/8 p-2.5 space-y-1.5">
                    <div className="flex items-center gap-2">
                      <div className="flex-1 min-w-0">
                        <ProgressBar
                          value={
                            updateDownloadProgress.percent >= 0
                              ? updateDownloadProgress.percent
                              : 40
                          }
                          label={
                            updateDownloadProgress.stage === 'verifying'
                              ? isRtl
                                ? 'جاري التحقق من SHA-256...'
                                : 'Verifying SHA-256...'
                              : updateDownloadProgress.stage === 'connecting'
                                ? isRtl
                                  ? 'جاري الاتصال بخادم GitHub...'
                                  : 'Connecting to GitHub...'
                                : isRtl
                                  ? `جاري تحميل ${updateDownloadProgress.assetName}...`
                                  : `Downloading ${updateDownloadProgress.assetName}...`
                          }
                          animated
                        />
                      </div>
                      <Button
                        size="sm"
                        variant="ghost"
                        className="h-7 px-2 text-[11px] text-rose-600 dark:text-rose-400"
                        onClick={() => void cloneboxApi.cancelUpdateDownload?.()}
                      >
                        {isRtl ? 'إلغاء' : 'Cancel'}
                      </Button>
                    </div>
                    <div className="flex items-center justify-between text-[10.5px] text-[var(--color-muted,#475E7A)] tabular-nums">
                      <BidiRatio
                        processed={updateDownloadProgress.downloadedBytes}
                        total={updateDownloadProgress.totalBytes}
                        lang={isRtl}
                      />
                      <BidiSpeed mbps={updateDownloadProgress.speedMbps} lang={isRtl} />
                    </div>
                  </div>
                )}
                {updateResult.releaseNotes && (
                  <pre className="text-[11px] font-mono whitespace-pre-wrap break-words max-h-32 overflow-y-auto bg-[var(--surface-card,#FFFFFF)]/70 dark:bg-slate-900/50 rounded-lg p-2 text-[var(--color-muted,#475E7A)]">
                    {updateResult.releaseNotes}
                  </pre>
                )}
              </>
            ) : (
              <div className="flex items-center gap-2 font-semibold text-emerald-700 dark:text-emerald-300">
                <CheckCircle2 className="w-4 h-4 shrink-0" />
                <span>
                  {isRtl
                    ? `أنت تستخدم أحدث إصدار (v${updateResult.currentVersion})`
                    : `CloneBox is up to date (v${updateResult.currentVersion})`}
                </span>
              </div>
            )}
          </div>
        )}
      </Card>

      {/* Guided Tour & Simple Guide Card */}
      <Card className="p-4 sm:p-5 space-y-3" data-tour="settings-tour-card">
        <div className="flex flex-col sm:flex-row sm:items-center justify-between gap-3">
          <div className="flex items-start gap-3 min-w-0">
            <div className="w-10 h-10 rounded-xl bg-[#00A0FF]/12 border border-[#00A0FF]/25 flex items-center justify-center text-[var(--color-primary,#00A0FF)] shrink-0">
              <Compass className="w-5 h-5" />
            </div>
            <div className="min-w-0">
              <h3 className="text-sm font-extrabold text-[var(--color-title,#0E284D)]">
                {isRtl ? 'الجولة الإرشادية والدليل المبسط' : 'Guided Tour & Simple Guide'}
              </h3>
              <p className="text-xs text-[var(--color-muted,#475E7A)] mt-0.5 leading-relaxed">
                {isRtl
                  ? 'شاهد شرحاً خطوة بخطوة لكل شاشات CloneBox بلغة سهلة بدون تعقيد تقني، مع إمكانية فتح الدليل المصوّر في أي وقت.'
                  : 'Replay the interactive step-by-step spotlight tour or open the plain-language guide anytime.'}
              </p>
            </div>
          </div>

          <div className="flex flex-wrap items-center gap-2 shrink-0">
            <Button
              size="sm"
              variant="outline"
              onClick={() => useTourStore.getState().openGuideModal()}
            >
              <BookOpen className="w-3.5 h-3.5" />
              <span>{isRtl ? 'الدليل المبسط' : 'Simple Guide'}</span>
            </Button>
            <Button
              size="sm"
              variant="secondary"
              onClick={() => useTourStore.getState().replayTour('quick')}
            >
              <Compass className="w-3.5 h-3.5" />
              <span>{isRtl ? 'جولة سريعة' : 'Quick Tour'}</span>
            </Button>
            <Button
              size="sm"
              variant="primary"
              onClick={() => useTourStore.getState().replayTour('full')}
            >
              <Sparkles className="w-3.5 h-3.5" />
              <span>{isRtl ? 'الجولة الكاملة' : 'Full Tour'}</span>
            </Button>
          </div>
        </div>
      </Card>

      {/* About CloneBox Card */}
      <Card className="p-4 sm:p-5">
        <div className="flex flex-col sm:flex-row sm:items-center justify-between gap-3">
          <div className="flex items-center gap-3 min-w-0">
            <div className="w-11 h-11 rounded-2xl bg-[#00A0FF]/12 border border-[#00A0FF]/25 flex items-center justify-center p-1.5 shrink-0">
              <img
                src="/logo.png"
                alt="CloneBox"
                draggable={false}
                className="w-full h-full object-contain"
              />
            </div>
            <div className="min-w-0">
              <div className="flex flex-wrap items-center gap-2">
                <h3 className="text-sm font-extrabold text-[var(--color-title,#0E284D)]">
                  CloneBox Desktop
                </h3>
                <Badge variant="primary">v{APP_VERSION}</Badge>
              </div>
              <p className="text-xs text-[var(--color-muted,#475E7A)] mt-0.5">
                {isRtl
                  ? 'محرك استنساخ ونقل وتغليف البرامج وبيئات التطوير لنظام ويندوز.'
                  : 'App & Dev Stack Cloning, Packaging, Drive Moving & Restoration for Windows.'}
              </p>
            </div>
          </div>

          <div className="flex flex-wrap items-center gap-1.5 shrink-0">
            <Badge variant="neutral">
              <Cpu className="w-3 h-3" />
              <span>Tauri v2 + Rust</span>
            </Badge>
            <Badge variant="neutral">React 19</Badge>
            <Badge variant="neutral">TanStack</Badge>
            <Badge variant="neutral">
              <Info className="w-3 h-3" />
              <span>.clonebox</span>
            </Badge>
          </div>
        </div>
      </Card>
    </div>
  );
};
