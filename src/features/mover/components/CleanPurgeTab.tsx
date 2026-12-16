import React, { useMemo, useState } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import {
  AlertTriangle,
  Archive,
  CheckCircle2,
  Database,
  FolderX,
  KeyRound,
  PackageX,
  RefreshCw,
  Search,
  ShieldAlert,
  Sparkles,
  Terminal,
  Trash2,
} from 'lucide-react';
import { Badge, Button, Card, Input, Modal, Switch } from '@/shared/ui';
import { cloneboxApi } from '@/core/ipc/cloneboxApi';
import { useUIStore } from '@/core/store/useUIStore';
import { useJobStore } from '@/core/store/useJobStore';
import type { AppFootprint, InstalledApp, PurgeResult } from '@/types/clonebox';
import { formatBytes } from '../utils/format';

export const CleanPurgeTab: React.FC = () => {
  const language = useUIStore((s) => s.language);
  const isRtl = language === 'ar';
  const queryClient = useQueryClient();
  const addToast = useJobStore((s) => s.addToast);

  const [searchTerm, setSearchTerm] = useState('');
  const [selectedApp, setSelectedApp] = useState<InstalledApp | null>(null);
  const [footprint, setFootprint] = useState<AppFootprint | null>(null);
  const [isInspecting, setIsInspecting] = useState(false);
  const [inspectError, setInspectError] = useState<string | null>(null);

  // Selected purge targets
  const [purgeInstallDir, setPurgeInstallDir] = useState(true);
  const [selectedMemoryPaths, setSelectedMemoryPaths] = useState<string[]>([]);
  const [selectedCachePaths, setSelectedCachePaths] = useState<string[]>([]);
  const [selectedRegKeys, setSelectedRegKeys] = useState<string[]>([]);
  const [selectedEnvVars, setSelectedEnvVars] = useState<string[]>([]);
  const [createBackupSnapshot, setCreateBackupSnapshot] = useState(true);

  const [confirmOpen, setConfirmOpen] = useState(false);
  const [purgeResult, setPurgeResult] = useState<PurgeResult | null>(null);

  const {
    data: installedApps = [],
    isLoading: appsLoading,
    error: appsError,
    refetch: refetchApps,
  } = useQuery({
    queryKey: ['installed-apps'],
    queryFn: () => cloneboxApi.scanInstalledApps(),
    retry: 1,
  });

  const filteredApps = useMemo(() => {
    const q = searchTerm.trim().toLowerCase();
    if (!q) return installedApps.slice(0, 60);
    return installedApps
      .filter(
        (a) =>
          a.name.toLowerCase().includes(q) ||
          a.publisher.toLowerCase().includes(q) ||
          a.installLocation.toLowerCase().includes(q)
      )
      .slice(0, 60);
  }, [installedApps, searchTerm]);

  const handlePickApp = async (app: InstalledApp) => {
    setSelectedApp(app);
    setFootprint(null);
    setPurgeResult(null);
    setInspectError(null);
    setIsInspecting(true);

    try {
      const [fp] = await cloneboxApi.inspectAppFootprint({ appIds: [app.id] });
      if (fp) {
        setFootprint(fp);
        setPurgeInstallDir(Boolean(fp.installLocation || app.installLocation));
        setSelectedMemoryPaths(fp.memoryItems.map((m) => m.path));
        setSelectedCachePaths(fp.cachePaths.map((c) => c.path));
        setSelectedRegKeys(fp.registryKeys.map((r) => `${r.hive}\\${r.keyPath}`));
        setSelectedEnvVars(fp.envVars.map((e) => e.name));
      } else {
        setPurgeInstallDir(Boolean(app.installLocation));
        setSelectedMemoryPaths([]);
        setSelectedCachePaths([]);
        setSelectedRegKeys(app.registryKey ? [app.registryKey] : []);
        setSelectedEnvVars([]);
      }
    } catch (err) {
      setInspectError(err instanceof Error ? err.message : String(err));
      setPurgeInstallDir(Boolean(app.installLocation));
      setSelectedRegKeys(app.registryKey ? [app.registryKey] : []);
    } finally {
      setIsInspecting(false);
    }
  };

  const toggleItem = (list: string[], setList: (v: string[]) => void, value: string) => {
    if (list.includes(value)) {
      setList(list.filter((item) => item !== value));
    } else {
      setList([...list, value]);
    }
  };

  const estimatedPurgeBytes = useMemo(() => {
    if (!footprint) return selectedApp?.estimatedSizeBytes || 0;
    let total = 0;
    if (purgeInstallDir) total += footprint.runtimeSizeBytes;
    for (const m of footprint.memoryItems) {
      if (selectedMemoryPaths.includes(m.path)) total += m.sizeBytes;
    }
    for (const c of footprint.cachePaths) {
      if (selectedCachePaths.includes(c.path)) total += c.sizeBytes;
    }
    return total;
  }, [footprint, selectedApp, purgeInstallDir, selectedMemoryPaths, selectedCachePaths]);

  const purgeMutation = useMutation({
    mutationFn: () => {
      if (!selectedApp) throw new Error('No app selected');
      const installLoc = purgeInstallDir
        ? footprint?.installLocation || selectedApp.installLocation || undefined
        : undefined;
      return cloneboxApi.purgeApp({
        config: {
          appId: selectedApp.id,
          installLocation: installLoc,
          memoryPaths: selectedMemoryPaths,
          cachePaths: selectedCachePaths,
          registryKeys: selectedRegKeys,
          envVarNames: selectedEnvVars,
          createBackupSnapshot,
        },
      });
    },
    onSuccess: (res) => {
      setConfirmOpen(false);
      setPurgeResult(res);
      void queryClient.invalidateQueries({ queryKey: ['system-drives'] });
      void queryClient.invalidateQueries({ queryKey: ['activity-logs'] });
      void queryClient.invalidateQueries({ queryKey: ['installed-apps'] });
      if (res.success) {
        addToast({
          title: isRtl ? 'تم الحذف النظيف بنجاح' : 'Clean Purge Completed',
          description: isRtl
            ? `تم تحرير ${formatBytes(res.freedBytes, true)}.`
            : `Freed ${formatBytes(res.freedBytes, false)}.`,
          variant: 'success',
        });
      } else {
        addToast({
          title: isRtl ? 'فشل الحذف النظيف' : 'Clean Purge Failed',
          description: res.error || '',
          variant: 'danger',
        });
      }
    },
    onError: (err) => {
      setConfirmOpen(false);
      addToast({
        title: isRtl ? 'خطأ أثناء الحذف النظيف' : 'Clean Purge Error',
        description: err instanceof Error ? err.message : String(err),
        variant: 'danger',
      });
    },
  });

  const totalSelectedTargets =
    (purgeInstallDir && (footprint?.installLocation || selectedApp?.installLocation) ? 1 : 0) +
    selectedMemoryPaths.length +
    selectedCachePaths.length +
    selectedRegKeys.length +
    selectedEnvVars.length;

  return (
    <div className="space-y-4">
      {/* App Selector */}
      <Card className="p-4 sm:p-5 space-y-3">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div>
            <h3 className="text-sm font-bold text-[var(--color-title,#0E284D)]">
              {isRtl ? '1. اختر البرنامج لتحليل بصمته الكاملة' : '1. Pick an App to Inspect Footprint'}
            </h3>
            <p className="text-xs text-[var(--color-muted,#475E7A)]">
              {isRtl
                ? 'يفحص الحذف النظيف مجلد التثبيت، بقايا الذاكرة في AppData، الكاش، الريجستري، ومتغيرات البيئة.'
                : 'Clean Purge inspects runtime files, AppData memory remnants, caches, registry keys, and ENV vars.'}
            </p>
          </div>
          <Button
            variant="outline"
            size="sm"
            onClick={() => void refetchApps()}
            loading={appsLoading}
          >
            {!appsLoading && <RefreshCw className="w-3.5 h-3.5" />}
            <span>{isRtl ? 'تحديث القائمة' : 'Refresh Apps'}</span>
          </Button>
        </div>

        <div className="relative">
          <Search className="w-4 h-4 text-[var(--color-muted,#475E7A)] absolute top-3 start-3 pointer-events-none" />
          <Input
            value={searchTerm}
            onChange={(e) => setSearchTerm(e.target.value)}
            placeholder={isRtl ? 'ابحث عن البرنامج المراد حذفه نظيفاً...' : 'Search app to purge cleanly...'}
            className="ps-9"
          />
        </div>

        {appsError ? (
          <p className="text-xs text-amber-600 dark:text-amber-400">
            {appsError instanceof Error ? appsError.message : String(appsError)}
          </p>
        ) : appsLoading ? (
          <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
            {[1, 2, 3, 4].map((n) => (
              <div
                key={n}
                className="h-14 rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-slate-500/5 animate-pulse"
              />
            ))}
          </div>
        ) : (
          <div className="grid grid-cols-1 sm:grid-cols-2 gap-2 max-h-56 overflow-y-auto pe-1">
            {filteredApps.map((app) => {
              const active = selectedApp?.id === app.id;
              return (
                <button
                  key={app.id}
                  type="button"
                  onClick={() => void handlePickApp(app)}
                  className={`text-start rounded-xl border p-2.5 transition-all flex items-center justify-between gap-2 min-w-0 ${
                    active
                      ? 'border-rose-500 bg-rose-500/10'
                      : 'border-[var(--surface-border,#DDE7F3)] hover:border-[var(--color-primary,#00A0FF)]/50 bg-[var(--background,#F3F7FC)]/40 dark:bg-slate-900/40'
                  }`}
                >
                  <div className="min-w-0 flex-1">
                    <p className="text-xs font-bold text-[var(--color-title,#0E284D)] truncate">
                      {app.name}
                    </p>
                    <p className="text-[11px] text-[var(--color-muted,#475E7A)] truncate">
                      {app.publisher || app.installLocation || app.version}
                    </p>
                  </div>
                  <Badge variant="neutral" className="text-[10px] shrink-0 tabular-nums">
                    {formatBytes(app.estimatedSizeBytes, isRtl)}
                  </Badge>
                </button>
              );
            })}
          </div>
        )}
      </Card>

      {/* Footprint Selection */}
      {selectedApp && (
        <Card className="p-4 sm:p-5 space-y-4">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex items-center gap-2 min-w-0">
              <PackageX className="w-5 h-5 text-rose-500 shrink-0" />
              <div className="min-w-0">
                <h3 className="text-sm font-bold text-[var(--color-title,#0E284D)] truncate">
                  {isRtl ? `2. تحديد العناصر المراد إزالتها — ${selectedApp.name}` : `2. Select Footprint Items — ${selectedApp.name}`}
                </h3>
                <p className="text-xs text-[var(--color-muted,#475E7A)]">
                  {isRtl
                    ? `المساحة المتوقع تحريرها: ${formatBytes(estimatedPurgeBytes, true)}`
                    : `Estimated space to free: ${formatBytes(estimatedPurgeBytes, false)}`}
                </p>
              </div>
            </div>

            {isInspecting && (
              <Badge variant="primary">
                <Sparkles className="w-3 h-3 animate-spin" />
                <span>{isRtl ? 'جاري فحص البصمة...' : 'Inspecting footprint...'}</span>
              </Badge>
            )}
          </div>

          {inspectError && (
            <div className="rounded-xl border border-amber-500/30 bg-amber-500/10 p-3 text-xs text-amber-700 dark:text-amber-300">
              {inspectError}
            </div>
          )}

          {/* Install Location */}
          {(footprint?.installLocation || selectedApp.installLocation) && (
            <label className="flex items-start gap-3 p-3 rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/45 dark:bg-slate-900/40 cursor-pointer">
              <input
                type="checkbox"
                checked={purgeInstallDir}
                onChange={(e) => setPurgeInstallDir(e.target.checked)}
                className="mt-1 accent-rose-500"
              />
              <div className="min-w-0 flex-1">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <span className="text-xs font-bold text-[var(--color-title,#0E284D)] flex items-center gap-1.5">
                    <FolderX className="w-3.5 h-3.5 text-rose-500" />
                    <span>{isRtl ? 'مجلد التثبيت الرئيسي (Install Folder)' : 'Main Install Folder'}</span>
                  </span>
                  <Badge variant="danger" className="text-[10px] tabular-nums">
                    {formatBytes(footprint?.runtimeSizeBytes ?? selectedApp.estimatedSizeBytes, isRtl)}
                  </Badge>
                </div>
                <p className="text-[11px] font-mono text-[var(--color-muted,#475E7A)] break-all mt-1 selectable-text">
                  {footprint?.installLocation || selectedApp.installLocation}
                </p>
              </div>
            </label>
          )}

          <div className="grid grid-cols-1 lg:grid-cols-2 gap-4">
            {/* Memory Paths */}
            <div className="space-y-2 min-w-0">
              <h4 className="text-xs font-bold text-[var(--color-title,#0E284D)] flex items-center gap-1.5">
                <Database className="w-3.5 h-3.5 text-[var(--color-primary,#00A0FF)]" />
                <span>
                  {isRtl
                    ? `ملفات الذاكرة والإعدادات (${selectedMemoryPaths.length}/${footprint?.memoryItems.length ?? 0})`
                    : `Memory & Config Paths (${selectedMemoryPaths.length}/${footprint?.memoryItems.length ?? 0})`}
                </span>
              </h4>
              <div className="space-y-1.5 max-h-48 overflow-y-auto">
                {footprint?.memoryItems.length ? (
                  footprint.memoryItems.map((item) => (
                    <label
                      key={item.path}
                      className="flex items-start gap-2.5 p-2 rounded-lg border border-[var(--surface-border,#DDE7F3)] text-xs cursor-pointer"
                    >
                      <input
                        type="checkbox"
                        checked={selectedMemoryPaths.includes(item.path)}
                        onChange={() =>
                          toggleItem(selectedMemoryPaths, setSelectedMemoryPaths, item.path)
                        }
                        className="mt-0.5 accent-rose-500"
                      />
                      <div className="min-w-0 flex-1">
                        <div className="flex items-center justify-between gap-2">
                          <span className="font-semibold truncate">{item.label}</span>
                          <span className="text-[10px] tabular-nums text-[var(--color-muted,#475E7A)] shrink-0">
                            {formatBytes(item.sizeBytes, isRtl)}
                          </span>
                        </div>
                        <p className="text-[10px] font-mono text-[var(--color-muted,#475E7A)] truncate">
                          {item.path}
                        </p>
                      </div>
                    </label>
                  ))
                ) : (
                  <p className="text-[11px] text-[var(--color-muted,#475E7A)]">
                    {isRtl ? 'لا توجد مسارات ذاكرة مرصودة.' : 'No memory paths detected.'}
                  </p>
                )}
              </div>
            </div>

            {/* Cache Paths */}
            <div className="space-y-2 min-w-0">
              <h4 className="text-xs font-bold text-[var(--color-title,#0E284D)] flex items-center gap-1.5">
                <Archive className="w-3.5 h-3.5 text-amber-500" />
                <span>
                  {isRtl
                    ? `مجلدات الكاش (${selectedCachePaths.length}/${footprint?.cachePaths.length ?? 0})`
                    : `Cache Paths (${selectedCachePaths.length}/${footprint?.cachePaths.length ?? 0})`}
                </span>
              </h4>
              <div className="space-y-1.5 max-h-48 overflow-y-auto">
                {footprint?.cachePaths.length ? (
                  footprint.cachePaths.map((cache) => (
                    <label
                      key={cache.path}
                      className="flex items-start gap-2.5 p-2 rounded-lg border border-[var(--surface-border,#DDE7F3)] text-xs cursor-pointer"
                    >
                      <input
                        type="checkbox"
                        checked={selectedCachePaths.includes(cache.path)}
                        onChange={() =>
                          toggleItem(selectedCachePaths, setSelectedCachePaths, cache.path)
                        }
                        className="mt-0.5 accent-rose-500"
                      />
                      <div className="min-w-0 flex-1">
                        <div className="flex items-center justify-between gap-2">
                          <span className="font-semibold truncate">{cache.label}</span>
                          <span className="text-[10px] tabular-nums text-[var(--color-muted,#475E7A)] shrink-0">
                            {formatBytes(cache.sizeBytes, isRtl)}
                          </span>
                        </div>
                        <p className="text-[10px] font-mono text-[var(--color-muted,#475E7A)] truncate">
                          {cache.path}
                        </p>
                      </div>
                    </label>
                  ))
                ) : (
                  <p className="text-[11px] text-[var(--color-muted,#475E7A)]">
                    {isRtl ? 'لا توجد مجلدات كاش مرصودة.' : 'No cache paths detected.'}
                  </p>
                )}
              </div>
            </div>

            {/* Registry Keys */}
            <div className="space-y-2 min-w-0">
              <h4 className="text-xs font-bold text-[var(--color-title,#0E284D)] flex items-center gap-1.5">
                <KeyRound className="w-3.5 h-3.5 text-purple-500" />
                <span>
                  {isRtl
                    ? `مفاتيح الريجستري (${selectedRegKeys.length})`
                    : `Registry Keys (${selectedRegKeys.length})`}
                </span>
              </h4>
              <div className="space-y-1.5 max-h-40 overflow-y-auto">
                {(footprint?.registryKeys.length ?? 0) > 0 ? (
                  footprint!.registryKeys.map((reg) => {
                    const fullKey = `${reg.hive}\\${reg.keyPath}`;
                    return (
                      <label
                        key={fullKey}
                        className="flex items-center gap-2 p-2 rounded-lg border border-[var(--surface-border,#DDE7F3)] text-[11px] font-mono cursor-pointer"
                      >
                        <input
                          type="checkbox"
                          checked={selectedRegKeys.includes(fullKey)}
                          onChange={() =>
                            toggleItem(selectedRegKeys, setSelectedRegKeys, fullKey)
                          }
                          className="accent-rose-500"
                        />
                        <span className="truncate flex-1">{fullKey}</span>
                      </label>
                    );
                  })
                ) : selectedRegKeys.length > 0 ? (
                  selectedRegKeys.map((k) => (
                    <label
                      key={k}
                      className="flex items-center gap-2 p-2 rounded-lg border border-[var(--surface-border,#DDE7F3)] text-[11px] font-mono cursor-pointer"
                    >
                      <input
                        type="checkbox"
                        checked
                        onChange={() => toggleItem(selectedRegKeys, setSelectedRegKeys, k)}
                        className="accent-rose-500"
                      />
                      <span className="truncate flex-1">{k}</span>
                    </label>
                  ))
                ) : (
                  <p className="text-[11px] text-[var(--color-muted,#475E7A)]">
                    {isRtl ? 'لا توجد مفاتيح ريجستري.' : 'No registry keys detected.'}
                  </p>
                )}
              </div>
            </div>

            {/* ENV Vars */}
            <div className="space-y-2 min-w-0">
              <h4 className="text-xs font-bold text-[var(--color-title,#0E284D)] flex items-center gap-1.5">
                <Terminal className="w-3.5 h-3.5 text-emerald-500" />
                <span>
                  {isRtl
                    ? `متغيرات البيئة (${selectedEnvVars.length})`
                    : `Environment Variables (${selectedEnvVars.length})`}
                </span>
              </h4>
              <div className="space-y-1.5 max-h-40 overflow-y-auto">
                {footprint?.envVars.length ? (
                  footprint.envVars.map((env) => (
                    <label
                      key={`${env.scope}-${env.name}`}
                      className="flex items-center gap-2 p-2 rounded-lg border border-[var(--surface-border,#DDE7F3)] text-xs cursor-pointer"
                    >
                      <input
                        type="checkbox"
                        checked={selectedEnvVars.includes(env.name)}
                        onChange={() =>
                          toggleItem(selectedEnvVars, setSelectedEnvVars, env.name)
                        }
                        className="accent-rose-500"
                      />
                      <span className="font-mono font-bold">{env.name}</span>
                      <Badge variant="neutral" className="text-[10px]">
                        {env.scope}
                      </Badge>
                    </label>
                  ))
                ) : (
                  <p className="text-[11px] text-[var(--color-muted,#475E7A)]">
                    {isRtl ? 'لا توجد متغيرات بيئة مرتبطة.' : 'No linked environment variables.'}
                  </p>
                )}
              </div>
            </div>
          </div>

          {/* Safety Snapshot Toggle & Execute */}
          <div className="pt-3 border-t border-[var(--surface-border,#DDE7F3)] flex flex-col sm:flex-row sm:items-center justify-between gap-4">
            <div className="flex-1 min-w-0">
              <Switch
                checked={createBackupSnapshot}
                onChange={setCreateBackupSnapshot}
                label={
                  isRtl
                    ? 'إنشاء نسخة احتياطية .clonebox قبل الحذف (موصى به)'
                    : 'Create .clonebox Backup Snapshot before purging (Recommended)'
                }
                description={
                  isRtl
                    ? 'يحفظ الحزمة في خزنة Box Vault للرجوع إليها عند الحاجة.'
                    : 'Saves an instant recovery snapshot inside your Box Vault before deletion.'
                }
              />
            </div>

            <Button
              variant="danger"
              size="md"
              disabled={totalSelectedTargets === 0 || purgeMutation.isPending}
              loading={purgeMutation.isPending}
              onClick={() => setConfirmOpen(true)}
            >
              <Trash2 className="w-4 h-4" />
              <span>{isRtl ? 'تنفيذ الحذف النظيف' : 'Run Clean Purge'}</span>
            </Button>
          </div>
        </Card>
      )}

      {/* Result Banner */}
      {purgeResult && (
        <Card
          className={`p-4 space-y-2.5 border ${
            purgeResult.success
              ? 'border-emerald-500/35 bg-emerald-500/10'
              : 'border-rose-500/35 bg-rose-500/10'
          }`}
        >
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex items-center gap-2">
              <CheckCircle2
                className={`w-5 h-5 ${purgeResult.success ? 'text-emerald-500' : 'text-rose-500'}`}
              />
              <span className="text-sm font-bold">
                {purgeResult.success
                  ? isRtl
                    ? `تم تحرير ${formatBytes(purgeResult.freedBytes, true)} بنجاح`
                    : `Successfully freed ${formatBytes(purgeResult.freedBytes, false)}`
                  : isRtl
                    ? 'تعذر إتمام الحذف النظيف'
                    : 'Clean Purge Failed'}
              </span>
            </div>
            <Badge variant={purgeResult.success ? 'success' : 'danger'}>
              {isRtl
                ? `${purgeResult.removedPaths.length} مسار • ${purgeResult.removedRegistryKeys.length} مفتاح`
                : `${purgeResult.removedPaths.length} paths • ${purgeResult.removedRegistryKeys.length} keys`}
            </Badge>
          </div>

          {purgeResult.backupPath && (
            <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
              <span className="font-mono text-[var(--color-muted,#475E7A)] break-all selectable-text">
                {isRtl ? 'مسار النسخة الاحتياطية:' : 'Backup snapshot:'} {purgeResult.backupPath}
              </span>
              <Button
                variant="outline"
                size="sm"
                onClick={() => void cloneboxApi.openInExplorer({ path: purgeResult.backupPath! })}
              >
                {isRtl ? 'عرض في المستكشف' : 'Show in Explorer'}
              </Button>
            </div>
          )}

          {purgeResult.error && (
            <p className="text-xs text-rose-600 dark:text-rose-400 break-words">
              {purgeResult.error}
            </p>
          )}
        </Card>
      )}

      {/* Safety Confirmation Modal */}
      <Modal
        open={confirmOpen}
        onClose={() => setConfirmOpen(false)}
        title={isRtl ? 'تأكيد الحذف النظيف النهائي' : 'Confirm Clean Purge'}
        description={
          isRtl
            ? `سيتم حذف بيانات "${selectedApp?.name ?? ''}" المحددة من القرص والريجستري.`
            : `Selected files, caches, and registry entries for "${selectedApp?.name ?? ''}" will be permanently removed.`
        }
        footer={
          <>
            <Button variant="outline" onClick={() => setConfirmOpen(false)}>
              {isRtl ? 'إلغاء' : 'Cancel'}
            </Button>
            <Button
              variant="danger"
              loading={purgeMutation.isPending}
              onClick={() => purgeMutation.mutate()}
            >
              <Trash2 className="w-4 h-4" />
              <span>{isRtl ? 'تأكيد الحذف الآن' : 'Confirm Purge'}</span>
            </Button>
          </>
        }
      >
        <div className="space-y-3 text-xs">
          <div className="rounded-xl border border-amber-500/35 bg-amber-500/10 p-3 flex items-start gap-2.5 text-amber-800 dark:text-amber-200">
            <ShieldAlert className="w-4 h-4 shrink-0 mt-0.5" />
            <div className="space-y-1">
              <p className="font-bold">
                {isRtl ? 'ملخص العملية قبل التنفيذ:' : 'Operation Summary:'}
              </p>
              <ul className="list-disc list-inside space-y-0.5">
                <li>
                  {isRtl
                    ? `مجلد التثبيت الرئيسي: ${purgeInstallDir ? 'نعم' : 'لا'}`
                    : `Main install folder: ${purgeInstallDir ? 'Yes' : 'No'}`}
                </li>
                <li>
                  {isRtl
                    ? `مسارات الذاكرة: ${selectedMemoryPaths.length} | الكاش: ${selectedCachePaths.length}`
                    : `Memory paths: ${selectedMemoryPaths.length} | Cache paths: ${selectedCachePaths.length}`}
                </li>
                <li>
                  {isRtl
                    ? `مفاتيح الريجستري: ${selectedRegKeys.length} | متغيرات البيئة: ${selectedEnvVars.length}`
                    : `Registry keys: ${selectedRegKeys.length} | ENV vars: ${selectedEnvVars.length}`}
                </li>
                <li>
                  {isRtl
                    ? `إنشاء نسخة احتياطية .clonebox: ${createBackupSnapshot ? 'مفعّل ✅' : 'معطّل ⚠️'}`
                    : `Backup .clonebox snapshot: ${createBackupSnapshot ? 'Enabled ✅' : 'Disabled ⚠️'}`}
                </li>
              </ul>
            </div>
          </div>

          {!createBackupSnapshot && (
            <div className="rounded-xl border border-rose-500/35 bg-rose-500/10 p-3 flex items-center gap-2 text-rose-700 dark:text-rose-300 font-semibold">
              <AlertTriangle className="w-4 h-4 shrink-0" />
              <span>
                {isRtl
                  ? 'تنبيه: النسخ الاحتياطي معطّل — لا يمكن التراجع عن الحذف بعد التنفيذ.'
                  : 'Warning: Backup snapshot is OFF — deletion cannot be undone.'}
              </span>
            </div>
          )}
        </div>
      </Modal>
    </div>
  );
};
