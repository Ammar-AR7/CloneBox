import React, { useMemo, useRef, useState } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import {
  AlertTriangle,
  Archive,
  CheckCircle2,
  ChevronDown,
  Database,
  FolderX,
  KeyRound,
  PackageX,
  RefreshCw,
  Search,
  ShieldAlert,
  ShieldCheck,
  Sparkles,
  Terminal,
  Trash2,
} from 'lucide-react';
import { Badge, Button, Card, Input, Modal, Switch } from '@/shared/ui';
import { cloneboxApi } from '@/core/ipc/cloneboxApi';
import { useUIStore } from '@/core/store/useUIStore';
import { useJobStore } from '@/core/store/useJobStore';
import type { AppFootprint, InstalledApp, PurgeResult } from '@/types/clonebox';
import { BidiBytes } from '@/shared/utils/format';
import { formatBytes } from '../utils/format';

function pathRequiresAdmin(paths: string[], regKeys: string[]): boolean {
  const protectedRoots = [
    '\\program files (x86)',
    '\\program files',
    '\\programdata',
    '\\windows',
  ];
  const hasProtectedPath = paths.some((raw) => {
    const normalized = raw.trim().replace(/\//g, '\\').toLowerCase();
    return protectedRoots.some((root) => normalized.includes(root));
  });
  const hasHklmKey = regKeys.some((raw) => {
    const upper = raw.trim().toUpperCase();
    return upper.startsWith('HKLM\\') || upper.startsWith('HKEY_LOCAL_MACHINE\\');
  });
  return hasProtectedPath || hasHklmKey;
}

function isAdminRequiredError(errText?: string | null): boolean {
  if (!errText) return false;
  const lower = errText.toLowerCase();
  return (
    lower.includes('[admin_required]') ||
    lower.includes('access is denied') ||
    lower.includes('os error 5') ||
    lower.includes('permissiondenied')
  );
}

export const CleanPurgeTab: React.FC = () => {
  const language = useUIStore((s) => s.language);
  const isRtl = language === 'ar';
  const queryClient = useQueryClient();
  const addToast = useJobStore((s) => s.addToast);
  const isAdmin = useJobStore((s) => s.isAdmin);

  const inspectSeqRef = useRef(0);

  const [searchTerm, setSearchTerm] = useState('');
  const [selectedApp, setSelectedApp] = useState<InstalledApp | null>(null);
  const [footprint, setFootprint] = useState<AppFootprint | null>(null);
  const [isInspecting, setIsInspecting] = useState(false);
  const [inspectError, setInspectError] = useState<string | null>(null);
  const [isElevating, setIsElevating] = useState(false);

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
    const seq = ++inspectSeqRef.current;

    setSelectedApp(app);
    setFootprint(null);
    setPurgeResult(null);
    setInspectError(null);
    setIsInspecting(true);
    setPurgeInstallDir(false);
    setSelectedMemoryPaths([]);
    setSelectedCachePaths([]);
    setSelectedRegKeys([]);
    setSelectedEnvVars([]);

    try {
      const footprints = await cloneboxApi.inspectAppFootprint({ appIds: [app.id] });
      if (seq !== inspectSeqRef.current) return;

      const fp = footprints.find((item) => item.appId === app.id) ?? footprints[0];
      if (fp && fp.appId !== app.id) {
        return;
      }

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
      if (seq !== inspectSeqRef.current) return;
      setInspectError(err instanceof Error ? err.message : String(err));
      setPurgeInstallDir(Boolean(app.installLocation));
      setSelectedRegKeys(app.registryKey ? [app.registryKey] : []);
    } finally {
      if (seq === inspectSeqRef.current) {
        setIsInspecting(false);
      }
    }
  };

  const handleRestartAsAdmin = async () => {
    const state = useJobStore.getState();
    const resumeState = { route: '/mover', moverTab: 'purge' as const };
    if (
      state.activeJob ||
      state.packSession?.inProgress ||
      state.restoreSession?.inProgress
    ) {
      state.requestAdminElevation([], resumeState);
      return;
    }
    setIsElevating(true);
    try {
      await cloneboxApi.restartAsAdmin({ args: [], resumeState });
    } catch (err) {
      addToast({
        title: isRtl ? 'تعذر إعادة التشغيل كمسؤول' : 'Elevation Failed',
        description: err instanceof Error ? err.message : String(err),
        variant: 'warning',
      });
    } finally {
      setIsElevating(false);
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
      if (isInspecting) throw new Error('Footprint inspection is still running');
      if (footprint && footprint.appId !== selectedApp.id) {
        throw new Error('Footprint mismatch detected for selected app');
      }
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
          title: isAdminRequiredError(res.error)
            ? isRtl
              ? 'يتطلب الحذف صلاحيات المسؤول (UAC)'
              : 'Administrator Privileges Required (UAC)'
            : isRtl
              ? 'فشل الحذف النظيف'
              : 'Clean Purge Failed',
          description: res.error || '',
          variant: 'danger',
        });
      }
    },
    onError: (err) => {
      setConfirmOpen(false);
      const msg = err instanceof Error ? err.message : String(err);
      setPurgeResult({
        success: false,
        removedPaths: [],
        removedRegistryKeys: [],
        freedBytes: 0,
        error: msg,
      });
      addToast({
        title: isAdminRequiredError(msg)
          ? isRtl
            ? 'يتطلب الحذف صلاحيات المسؤول (UAC)'
            : 'Administrator Privileges Required (UAC)'
          : isRtl
            ? 'خطأ أثناء الحذف النظيف'
            : 'Clean Purge Error',
        description: msg,
        variant: 'danger',
      });
    },
  });

  const footprintMatchesSelected =
    Boolean(selectedApp) && (!footprint || footprint.appId === selectedApp!.id);

  const selectedPathsForUac = useMemo(() => {
    const list = [...selectedMemoryPaths, ...selectedCachePaths];
    if (purgeInstallDir) {
      const loc = footprint?.installLocation || selectedApp?.installLocation;
      if (loc) list.push(loc);
    }
    return list;
  }, [purgeInstallDir, footprint, selectedApp, selectedMemoryPaths, selectedCachePaths]);

  const requiresAdmin = useMemo(
    () => pathRequiresAdmin(selectedPathsForUac, selectedRegKeys),
    [selectedPathsForUac, selectedRegKeys]
  );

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
                    <BidiBytes bytes={app.estimatedSizeBytes} lang={language} />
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
                  {isRtl ? 'المساحة المتوقع تحريرها:' : 'Estimated space to free:'}{' '}
                  <BidiBytes bytes={estimatedPurgeBytes} lang={language} className="font-bold" />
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
                    <BidiBytes
                      bytes={footprint?.runtimeSizeBytes ?? selectedApp.estimatedSizeBytes}
                      lang={language}
                    />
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
                            <BidiBytes bytes={item.sizeBytes} lang={language} />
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
                            <BidiBytes bytes={cache.sizeBytes} lang={language} />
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

          {/* UAC Pre-Check Banner */}
          {requiresAdmin && !isAdmin && (
            <div className="rounded-xl border border-amber-500/40 bg-amber-500/12 p-3.5 flex flex-col sm:flex-row sm:items-center justify-between gap-3">
              <div className="flex items-start gap-2.5 min-w-0">
                <ShieldAlert className="w-5 h-5 text-amber-500 shrink-0 mt-0.5" />
                <div className="min-w-0">
                  <p className="text-xs font-bold text-amber-800 dark:text-amber-200">
                    {isRtl
                      ? 'يتطلب الحذف صلاحيات المسؤول (UAC)'
                      : 'Administrator Privileges Required (UAC)'}
                  </p>
                  <p className="text-[11px] text-amber-700 dark:text-amber-300 mt-0.5 leading-relaxed">
                    {isRtl
                      ? 'تحتوي العناصر المحددة على مجلدات محمية داخل Program Files أو النظام أو مفاتيح HKLM. أعد التشغيل كمسؤول لتفادي خطأ رفض الوصول.'
                      : 'Selected items include protected paths under Program Files / System or HKLM registry keys. Restart as Administrator to avoid Access Denied errors.'}
                  </p>
                </div>
              </div>
              <Button
                variant="outline"
                size="sm"
                loading={isElevating}
                onClick={() => void handleRestartAsAdmin()}
                className="border-amber-500/50 bg-amber-500/15 text-amber-800 dark:text-amber-200 hover:bg-amber-500/25 shrink-0"
              >
                <ShieldCheck className="w-3.5 h-3.5" />
                <span>
                  {isRtl ? 'إعادة التشغيل كمسؤول (UAC)' : 'Restart as Admin (UAC)'}
                </span>
              </Button>
            </div>
          )}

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
              disabled={
                isInspecting ||
                !footprintMatchesSelected ||
                totalSelectedTargets === 0 ||
                purgeMutation.isPending
              }
              loading={purgeMutation.isPending}
              onClick={() => {
                if (!isInspecting && footprintMatchesSelected) {
                  setConfirmOpen(true);
                }
              }}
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
          className={`p-4 space-y-3 border ${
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
                  : isAdminRequiredError(purgeResult.error)
                    ? isRtl
                      ? 'تعذر الحذف — يلزم تشغيل البرنامج بصلاحيات المسؤول'
                      : 'Purge Blocked — Administrator Privileges Required'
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

          {!purgeResult.success && isAdminRequiredError(purgeResult.error) && (
            <div className="rounded-xl border border-amber-500/35 bg-amber-500/10 p-3 flex flex-col sm:flex-row sm:items-center justify-between gap-3">
              <p className="text-xs text-amber-800 dark:text-amber-200 leading-relaxed">
                {isRtl
                  ? 'رفض نظام ويندوز الوصول إلى بعض الملفات أو مفاتيح الريجستري المحمية لأن التطبيق يعمل بصلاحيات مستخدم قياسي. اضغط على الزر لإعادة التشغيل كمسؤول ثم أعد المحاولة.'
                  : 'Windows denied access to protected files or registry keys because CloneBox is running as a standard user. Restart as Administrator and retry.'}
              </p>
              <Button
                variant="primary"
                size="sm"
                loading={isElevating}
                onClick={() => void handleRestartAsAdmin()}
                className="shrink-0"
              >
                <ShieldCheck className="w-4 h-4" />
                <span>{isRtl ? 'إعادة التشغيل كمسؤول الآن' : 'Restart as Admin Now'}</span>
              </Button>
            </div>
          )}

          {purgeResult.error && (
            isAdminRequiredError(purgeResult.error) ? (
              <details className="text-xs">
                <summary className="cursor-pointer font-semibold text-rose-700 dark:text-rose-300 inline-flex items-center gap-1 select-none">
                  <ChevronDown className="w-3.5 h-3.5" />
                  <span>{isRtl ? 'عرض التفاصيل التقنية للخطأ' : 'Show technical error details'}</span>
                </summary>
                <pre className="mt-2 p-2.5 rounded-lg bg-slate-950/10 dark:bg-slate-950/40 font-mono text-[11px] whitespace-pre-wrap break-words text-rose-700 dark:text-rose-300 selectable-text">
                  {purgeResult.error}
                </pre>
              </details>
            ) : (
              <p className="text-xs text-rose-600 dark:text-rose-400 break-words">
                {purgeResult.error}
              </p>
            )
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
