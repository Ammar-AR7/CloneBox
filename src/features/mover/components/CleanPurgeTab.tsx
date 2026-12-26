import React, { useEffect, useMemo, useRef, useState } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { open as openDialog } from '@tauri-apps/plugin-dialog';
import {
  AlertTriangle,
  Archive,
  CheckCircle2,
  CheckSquare,
  ChevronDown,
  Database,
  ExternalLink,
  FolderOpen,
  FolderX,
  KeyRound,
  Lock,
  PackageX,
  RefreshCw,
  Search,
  ShieldAlert,
  ShieldCheck,
  Sparkles,
  Terminal,
  Trash2,
  X,
} from 'lucide-react';
import { Badge, Button, Card, Input, Modal, Switch } from '@/shared/ui';
import { cloneboxApi, isTauriRuntime } from '@/core/ipc/cloneboxApi';
import { useUIStore } from '@/core/store/useUIStore';
import { useJobStore } from '@/core/store/useJobStore';
import type {
  AppFootprint,
  BatchPurgeResult,
  CatalogScanMeta,
  InstalledApp,
  PurgeConfig,
  PurgeResult,
} from '@/types/clonebox';
import { AppIconBadge } from './AppIconBadge';
import { BidiBytes } from '@/shared/utils/format';
import { formatBytes } from '../utils/format';
import {
  CATALOG_META_QUERY_KEY,
  CATALOG_STALE_TIME_MS,
  fetchInstalledAppsCatalog,
  getPortabilityFlags,
  INSTALLED_APPS_QUERY_KEY,
  refreshInstalledAppsCatalog,
} from '@/features/explorer/utils';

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

function formatPurgeErrorFeedback(
  errText: string,
  isRtl: boolean,
  isBatch = false
): { title: string; description: string } {
  const upper = errText.toUpperCase();
  const keyMatch = errText.match(/'([^']*HK[^']*)'/i);
  const pathMatch = errText.match(/directory '([^']+)'/i);

  if (isAdminRequiredError(errText)) {
    return {
      title: isRtl
        ? 'يتطلب الحذف صلاحيات المسؤول (UAC)'
        : 'Administrator Privileges Required (UAC)',
      description: isRtl
        ? 'رفض ويندوز الوصول لبعض الملفات أو مفاتيح السجل. أعد تشغيل CloneBox كمسؤول ثم حاول مجدداً.'
        : 'Windows denied access to some files or registry keys. Restart CloneBox as Administrator and retry.',
    };
  }

  if (upper.includes('[UNSAFE_REGISTRY_KEY]')) {
    const keyLabel = keyMatch?.[1] ?? '';
    return {
      title: isRtl
        ? 'تم إيقاف الحذف لحماية مفتاح سجل (ريجستري)'
        : 'Purge Paused — Protected Registry Key',
      description: isRtl
        ? keyLabel
          ? `رفضت طبقة الأمان حذف المفتاح المحمي أو الواسع (${keyLabel}). ألغِ تحديد هذا المفتاح من القائمة أو استخدم مزيل ويندوز الرسمي لإكمال العملية بأمان.`
          : 'رفضت طبقة الأمان حذف مفتاح سجل محمي أو واسع. ألغِ تحديد المفتاح المحمي ثم أعد المحاولة.'
        : keyLabel
          ? `Safety shield refused to delete protected or broad registry key (${keyLabel}). Uncheck this key or use the official uninstaller to proceed safely.`
          : 'Safety shield refused to delete a protected or broad registry key. Uncheck it and retry.',
    };
  }

  if (upper.includes('[UNSAFE_DELETE_ROOT]')) {
    const pathLabel = pathMatch?.[1] ?? '';
    return {
      title: isRtl
        ? 'تم إيقاف الحذف لحماية مسار مشترك أو جذري'
        : 'Purge Paused — Protected or Shared Path',
      description: isRtl
        ? pathLabel
          ? `رفضت طبقة الأمان حذف المجلد (${pathLabel}) لأنه مسار جذري أو مشترك بين عدة برامج. ألغِ تحديده أو استخدم مزيل ويندوز الرسمي.`
          : 'رفضت طبقة الأمان حذف مجلد جذري أو مشترك بين عدة برامج. ألغِ تحديده ثم أعد المحاولة.'
        : pathLabel
          ? `Safety shield refused to delete (${pathLabel}) because it is a root or shared folder. Uncheck it or use the official uninstaller.`
          : 'Safety shield refused to delete a root or shared folder. Uncheck it and retry.',
    };
  }

  if (upper.includes('[SYSTEM_PROTECTED_APP]')) {
    return {
      title: isRtl
        ? 'تعذر الحذف — برنامج محمي أو متجذر بالنظام'
        : 'Cannot Purge — Protected System App',
      description: isRtl
        ? 'هذا البرنامج أو أحد عناصره محمي لحماية استقرار ويندوز. يُنصح باستخدام «مزيل ويندوز الرسمي» بدلاً من الحذف المباشر.'
        : 'This app or one of its items is protected to keep Windows stable. Use the official uninstaller instead.',
    };
  }

  return {
    title: isBatch
      ? isRtl
        ? 'خطأ في الحذف الجماعي'
        : 'Batch Purge Error'
      : isRtl
        ? 'خطأ أثناء الحذف النظيف'
        : 'Clean Purge Error',
    description: errText,
  };
}

const PROTECTED_ENV_NAMES = new Set([
  'PATH',
  'PATHEXT',
  'COMSPEC',
  'SYSTEMROOT',
  'SYSTEMDRIVE',
  'WINDIR',
  'OS',
  'TEMP',
  'TMP',
  'USERPROFILE',
  'USERNAME',
  'USERDOMAIN',
  'HOMEDRIVE',
  'HOMEPATH',
  'APPDATA',
  'LOCALAPPDATA',
  'PROGRAMDATA',
  'PROGRAMFILES',
  'PROGRAMFILES(X86)',
  'PSMODULEPATH',
]);

function isProtectedEnvName(name: string): boolean {
  return PROTECTED_ENV_NAMES.has(name.trim().toUpperCase());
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
  const [backupOutputDir, setBackupOutputDir] = useState('');

  // Batch Multi-Select Purge state
  const [batchSelectedIds, setBatchSelectedIds] = useState<Set<string>>(() => new Set());
  const [batchFootprints, setBatchFootprints] = useState<Record<string, AppFootprint>>({});
  const [batchInspecting, setBatchInspecting] = useState(false);
  const [batchConfirmOpen, setBatchConfirmOpen] = useState(false);
  const [batchResult, setBatchResult] = useState<BatchPurgeResult | null>(null);
  const batchSeqRef = useRef(0);

  const [confirmOpen, setConfirmOpen] = useState(false);
  const [purgeResult, setPurgeResult] = useState<PurgeResult | null>(null);
  const [forceRefreshing, setForceRefreshing] = useState(false);

  const settingsQuery = useQuery({
    queryKey: ['pack', 'settings'],
    queryFn: async () => (await cloneboxApi.getAppSettings()) ?? null,
    staleTime: CATALOG_STALE_TIME_MS,
    retry: false,
  });

  const {
    data: installedApps = [],
    isLoading: appsLoading,
    isFetching: appsFetching,
    error: appsError,
    refetch: refetchApps,
  } = useQuery({
    queryKey: INSTALLED_APPS_QUERY_KEY,
    queryFn: () => fetchInstalledAppsCatalog(queryClient, false),
    staleTime: CATALOG_STALE_TIME_MS,
    retry: 1,
  });

  const catalogMetaQuery = useQuery<CatalogScanMeta | null>({
    queryKey: CATALOG_META_QUERY_KEY,
    queryFn: () =>
      queryClient.getQueryData<CatalogScanMeta>(CATALOG_META_QUERY_KEY) ?? null,
    enabled: false,
  });

  const catalogMeta = catalogMetaQuery.data;
  const vaultDir = settingsQuery.data?.vaultDir || '';

  const visibleApps = useMemo(
    () => installedApps.filter((a) => !a.protection?.hideFromPurge),
    [installedApps]
  );

  const filteredApps = useMemo(() => {
    const q = searchTerm.trim().toLowerCase();
    if (!q) return visibleApps;
    return visibleApps.filter(
      (a) =>
        a.name.toLowerCase().includes(q) ||
        a.publisher.toLowerCase().includes(q) ||
        a.installLocation.toLowerCase().includes(q) ||
        a.id.toLowerCase().includes(q)
    );
  }, [visibleApps, searchTerm]);

  const selectableFilteredApps = useMemo(
    () => filteredApps.filter((a) => !a.protection?.blockManualPurge),
    [filteredApps]
  );

  const batchSelectedApps = useMemo(
    () => visibleApps.filter((a) => batchSelectedIds.has(a.id) && !a.protection?.blockManualPurge),
    [visibleApps, batchSelectedIds]
  );

  // Inspect footprints whenever 2+ apps are selected for batch purge
  useEffect(() => {
    const ids = Array.from(batchSelectedIds);
    if (ids.length < 2) {
      setBatchInspecting(false);
      return;
    }
    const missing = ids.filter((id) => !batchFootprints[id]);
    if (missing.length === 0) return;

    const seq = ++batchSeqRef.current;
    setBatchInspecting(true);
    void cloneboxApi
      .inspectAppFootprint({ appIds: missing })
      .then((fps) => {
        if (seq !== batchSeqRef.current) return;
        setBatchFootprints((prev) => {
          const next = { ...prev };
          for (const fp of fps ?? []) {
            next[fp.appId] = fp;
          }
          return next;
        });
      })
      .catch(() => {})
      .finally(() => {
        if (seq === batchSeqRef.current) setBatchInspecting(false);
      });
  }, [batchSelectedIds, batchFootprints]);

  const handleRefreshApps = async () => {
    setForceRefreshing(true);
    try {
      await refreshInstalledAppsCatalog(queryClient);
    } catch {
      await refetchApps();
    } finally {
      setForceRefreshing(false);
    }
  };

  const toggleBatchSelect = (appId: string) => {
    setBatchResult(null);
    setBatchSelectedIds((prev) => {
      const next = new Set(prev);
      if (next.has(appId)) next.delete(appId);
      else next.add(appId);
      return next;
    });
  };

  const handleSelectAllFiltered = () => {
    setBatchResult(null);
    setBatchSelectedIds((prev) => {
      const next = new Set(prev);
      const allSelected =
        selectableFilteredApps.length > 0 &&
        selectableFilteredApps.every((a) => next.has(a.id));
      if (allSelected) {
        for (const a of selectableFilteredApps) next.delete(a.id);
      } else {
        for (const a of selectableFilteredApps) next.add(a.id);
      }
      return next;
    });
  };

  const handleLaunchOfficialUninstaller = async (app: InstalledApp) => {
    const cmd = app.uninstallString?.trim();
    if (!cmd) return;
    try {
      await cloneboxApi.launchOfficialUninstaller({ uninstallString: cmd });
      addToast({
        title: isRtl ? 'تم تشغيل مزيل ويندوز الرسمي' : 'Official Uninstaller Launched',
        description: app.name,
        variant: 'info',
      });
    } catch (err) {
      addToast({
        title: isRtl ? 'تعذر تشغيل المزيل الرسمي' : 'Failed to Launch Uninstaller',
        description: err instanceof Error ? err.message : String(err),
        variant: 'danger',
      });
    }
  };

  const handleBrowseBackupDir = async () => {
    if (!isTauriRuntime()) return;
    try {
      const picked = await openDialog({
        directory: true,
        multiple: false,
        defaultPath: backupOutputDir || vaultDir || undefined,
      });
      if (typeof picked === 'string' && picked.trim()) {
        setBackupOutputDir(picked.trim());
      }
    } catch {
      // Cancelled
    }
  };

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
        setSelectedEnvVars(
          fp.envVars.map((e) => e.name).filter((name) => !isProtectedEnvName(name))
        );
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
      const cleanBackupDir = backupOutputDir.trim() || undefined;
      return cloneboxApi.purgeApp({
        config: {
          appId: selectedApp.id,
          installLocation: installLoc,
          memoryPaths: selectedMemoryPaths,
          cachePaths: selectedCachePaths,
          registryKeys: selectedRegKeys,
          envVarNames: selectedEnvVars,
          createBackupSnapshot,
          ...(cleanBackupDir ? { backupOutputDir: cleanBackupDir } : {}),
          useVaultBackup: !cleanBackupDir,
        },
      });
    },
    onSuccess: (res) => {
      setConfirmOpen(false);
      setPurgeResult(res);
      void queryClient.invalidateQueries({ queryKey: ['system-drives'] });
      void queryClient.invalidateQueries({ queryKey: ['activity-logs'] });
      void queryClient.invalidateQueries({ queryKey: INSTALLED_APPS_QUERY_KEY });
      void queryClient.invalidateQueries({ queryKey: ['clonebox-vault-packages'] });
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
      const feedback = formatPurgeErrorFeedback(msg, isRtl, false);
      addToast({
        title: feedback.title,
        description: feedback.description,
        variant: 'danger',
      });
    },
  });

  const batchTargetsSummary = useMemo(() => {
    let totalBytes = 0;
    const allPaths: string[] = [];
    const allRegKeys: string[] = [];
    const cleanBackupDir = backupOutputDir.trim() || undefined;
    const appConfigs: PurgeConfig[] = batchSelectedApps.map((app) => {
      const fp = batchFootprints[app.id];
      const installLocation = fp?.installLocation || app.installLocation || undefined;
      const memoryPaths = fp?.memoryItems.map((m) => m.path) ?? [];
      const cachePaths = fp?.cachePaths.map((c) => c.path) ?? [];
      const registryKeys = fp
        ? fp.registryKeys.map((r) => `${r.hive}\\${r.keyPath}`)
        : app.registryKey
          ? [app.registryKey]
          : [];
      const envVarNames = (fp?.envVars.map((e) => e.name) ?? []).filter(
        (name) => !isProtectedEnvName(name)
      );
      totalBytes += fp?.totalSizeBytes ?? (app.estimatedSizeBytes || 0);
      if (installLocation) allPaths.push(installLocation);
      allPaths.push(...memoryPaths, ...cachePaths);
      allRegKeys.push(...registryKeys);
      return {
        appId: app.id,
        installLocation,
        memoryPaths,
        cachePaths,
        registryKeys,
        envVarNames,
        createBackupSnapshot,
        ...(cleanBackupDir ? { backupOutputDir: cleanBackupDir } : {}),
        useVaultBackup: !cleanBackupDir,
      };
    });
    return {
      totalBytes,
      requiresAdmin: pathRequiresAdmin(allPaths, allRegKeys),
      appConfigs,
    };
  }, [batchSelectedApps, batchFootprints, backupOutputDir, createBackupSnapshot]);

  const batchPurgeMutation = useMutation({
    mutationFn: () => {
      if (batchTargetsSummary.appConfigs.length === 0) {
        throw new Error('No apps selected for batch purge');
      }
      const cleanBackupDir = backupOutputDir.trim() || undefined;
      return cloneboxApi.purgeAppsBatch({
        config: {
          apps: batchTargetsSummary.appConfigs,
          ...(cleanBackupDir ? { backupOutputDir: cleanBackupDir } : {}),
          createBackupSnapshot,
        },
      });
    },
    onSuccess: (res) => {
      setBatchConfirmOpen(false);
      setBatchResult(res);
      void queryClient.invalidateQueries({ queryKey: ['system-drives'] });
      void queryClient.invalidateQueries({ queryKey: ['activity-logs'] });
      void queryClient.invalidateQueries({ queryKey: INSTALLED_APPS_QUERY_KEY });
      void queryClient.invalidateQueries({ queryKey: ['clonebox-vault-packages'] });
      if (res.success) {
        setBatchSelectedIds(new Set());
        addToast({
          title: isRtl ? 'تم الحذف النظيف الجماعي بنجاح' : 'Batch Clean Purge Completed',
          description: isRtl
            ? `تم تحرير ${formatBytes(res.totalFreedBytes, true)}.`
            : `Freed ${formatBytes(res.totalFreedBytes, false)}.`,
          variant: 'success',
        });
      } else {
        addToast({
          title: isAdminRequiredError(res.error)
            ? isRtl
              ? 'يتطلب الحذف صلاحيات المسؤول (UAC)'
              : 'Administrator Privileges Required (UAC)'
            : isRtl
              ? 'تعذر إكمال بعض عناصر الحذف الجماعي'
              : 'Batch Clean Purge Partial/Failed',
          description: res.error || '',
          variant: 'danger',
        });
      }
    },
    onError: (err) => {
      setBatchConfirmOpen(false);
      const msg = err instanceof Error ? err.message : String(err);
      setBatchResult({
        success: false,
        results: [],
        totalFreedBytes: 0,
        error: msg,
      });
      const feedback = formatPurgeErrorFeedback(msg, isRtl, true);
      addToast({
        title: feedback.title,
        description: feedback.description,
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
          <div className="flex flex-wrap items-center gap-2">
            {catalogMeta && (
              <Badge
                variant={catalogMeta.fromCache ? 'neutral' : 'success'}
                className="text-[10px] tabular-nums"
              >
                {catalogMeta.fromCache
                  ? isRtl
                    ? `مخزن مؤقت • ${catalogMeta.lastScanMs}ms`
                    : `Cached • ${catalogMeta.lastScanMs}ms`
                  : isRtl
                    ? `محدّث • ${catalogMeta.lastScanMs}ms`
                    : `Fresh • ${catalogMeta.lastScanMs}ms`}
              </Badge>
            )}
            <Badge variant="neutral" className="text-[10px] tabular-nums">
              {isRtl
                ? `عرض ${filteredApps.length} من ${visibleApps.length}`
                : `${filteredApps.length} / ${visibleApps.length}`}
            </Badge>
            <Button
              variant="outline"
              size="sm"
              onClick={handleSelectAllFiltered}
              disabled={selectableFilteredApps.length === 0}
            >
              <CheckSquare className="w-3.5 h-3.5" />
              <span>
                {isRtl
                  ? `تحديد الكل (${selectableFilteredApps.length})`
                  : `Select All Filtered (${selectableFilteredApps.length})`}
              </span>
            </Button>
            {batchSelectedIds.size > 0 && (
              <Button
                variant="ghost"
                size="sm"
                onClick={() => setBatchSelectedIds(new Set())}
              >
                <X className="w-3.5 h-3.5" />
                <span>
                  {isRtl
                    ? `إلغاء (${batchSelectedIds.size})`
                    : `Clear (${batchSelectedIds.size})`}
                </span>
              </Button>
            )}
            <Button
              variant="outline"
              size="sm"
              onClick={() => void handleRefreshApps()}
              loading={appsLoading || appsFetching || forceRefreshing}
            >
              {!(appsLoading || appsFetching || forceRefreshing) && (
                <RefreshCw className="w-3.5 h-3.5" />
              )}
              <span>{isRtl ? 'تحديث القائمة' : 'Refresh Apps'}</span>
            </Button>
          </div>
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
          <div className="grid grid-cols-1 sm:grid-cols-2 gap-2 max-h-72 overflow-y-auto pe-1">
            {filteredApps.map((app) => {
              const active = selectedApp?.id === app.id;
              const isBatchChecked = batchSelectedIds.has(app.id);
              const isProtectedLocked = Boolean(app.protection?.blockManualPurge);
              const protectionReason = isRtl
                ? app.protection?.reasonAr || app.protection?.reasonEn
                : app.protection?.reasonEn || app.protection?.reasonAr;
              const canLaunchOfficial = Boolean(
                isProtectedLocked && app.uninstallString?.trim()
              );
              return (
                <div
                  key={app.id}
                  data-testid={`purge-app-row-${app.id}`}
                  className={`rounded-xl border p-2.5 transition-all flex flex-col gap-2 min-w-0 ${
                    isProtectedLocked
                      ? 'border-amber-500/40 bg-amber-500/[0.06]'
                      : active || isBatchChecked
                        ? 'border-rose-500 bg-rose-500/10'
                        : 'border-[var(--surface-border,#DDE7F3)] hover:border-[var(--color-primary,#00A0FF)]/50 bg-[var(--background,#F3F7FC)]/40 dark:bg-slate-900/40'
                  }`}
                >
                  <div className="flex items-center gap-2 min-w-0">
                    <input
                      type="checkbox"
                      checked={isBatchChecked}
                      disabled={isProtectedLocked}
                      onChange={() => {
                        if (!isProtectedLocked) toggleBatchSelect(app.id);
                      }}
                      aria-label={
                        isRtl
                          ? `تحديد ${app.name} للحذف الجماعي`
                          : `Select ${app.name} for batch purge`
                      }
                      className="w-4 h-4 accent-rose-500 shrink-0 cursor-pointer disabled:opacity-40 disabled:cursor-not-allowed"
                    />
                    <button
                      type="button"
                      disabled={isProtectedLocked}
                      onClick={() => {
                        if (!isProtectedLocked) void handlePickApp(app);
                      }}
                      title={isProtectedLocked ? protectionReason : undefined}
                      className={`text-start flex items-center justify-between gap-2 min-w-0 flex-1 ${
                        isProtectedLocked ? 'cursor-not-allowed opacity-90' : ''
                      }`}
                    >
                      <AppIconBadge iconBase64={app.iconBase64} name={app.name} />
                      <div className="min-w-0 flex-1">
                        <div className="flex flex-wrap items-center gap-1.5 min-w-0">
                          <p className="text-xs font-bold text-[var(--color-title,#0E284D)] truncate">
                            {app.name}
                          </p>
                          {isProtectedLocked && (
                            <Badge variant="warning" className="text-[9px] px-1.5 py-0 shrink-0">
                              <Lock className="w-2.5 h-2.5" />
                              <span>
                                {isRtl
                                  ? 'محمي — متجذر في النظام'
                                  : 'Protected — System Bound'}
                              </span>
                            </Badge>
                          )}
                          {app.isCustom && (
                            <Badge variant="warning" className="text-[9px] px-1.5 py-0 shrink-0">
                              {isRtl ? 'مضاف' : 'Custom'}
                            </Badge>
                          )}
                          {app.isRunning && (
                            <Badge variant="success" className="text-[9px] px-1.5 py-0 shrink-0">
                              {isRtl ? 'شغال' : 'Running'}
                            </Badge>
                          )}
                        </div>
                        <p className="text-[11px] text-[var(--color-muted,#475E7A)] truncate">
                          {isProtectedLocked && protectionReason
                            ? protectionReason
                            : app.publisher || app.installLocation || app.version}
                        </p>
                      </div>
                      <Badge variant="neutral" className="text-[10px] shrink-0 tabular-nums">
                        <BidiBytes bytes={app.estimatedSizeBytes} lang={language} />
                      </Badge>
                    </button>
                  </div>

                  {canLaunchOfficial && (
                    <div className="flex justify-end pt-1 border-t border-amber-500/25">
                      <Button
                        type="button"
                        variant="outline"
                        size="sm"
                        data-testid={`launch-uninstaller-${app.id}`}
                        onClick={() => void handleLaunchOfficialUninstaller(app)}
                        className="h-7 text-[11px]"
                      >
                        <ExternalLink className="w-3 h-3" />
                        <span>
                          {isRtl ? 'تشغيل مزيل ويندوز الرسمي' : 'Launch Official Uninstaller'}
                        </span>
                      </Button>
                    </div>
                  )}
                </div>
              );
            })}
          </div>
        )}
      </Card>

      {/* Batch Multi-Select Purge Panel (when 2+ apps checked) */}
      {batchSelectedApps.length >= 2 && (
        <Card
          data-testid="batch-purge-panel"
          className="p-4 sm:p-5 space-y-4 border-rose-500/35 bg-rose-500/[0.03]"
        >
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex items-center gap-2 min-w-0">
              <PackageX className="w-5 h-5 text-rose-500 shrink-0" />
              <div className="min-w-0">
                <h3 className="text-sm font-bold text-[var(--color-title,#0E284D)]">
                  {isRtl
                    ? `حذف نظيف جماعي لعدد ${batchSelectedApps.length} برامج`
                    : `Batch Clean Purge (${batchSelectedApps.length} Apps Selected)`}
                </h3>
                <p className="text-xs text-[var(--color-muted,#475E7A)]">
                  {isRtl ? 'إجمالي المساحة التقديرية:' : 'Total estimated space to free:'}{' '}
                  <BidiBytes bytes={batchTargetsSummary.totalBytes} lang={language} className="font-bold" />
                </p>
              </div>
            </div>

            {batchInspecting && (
              <Badge variant="primary">
                <Sparkles className="w-3 h-3 animate-spin" />
                <span>{isRtl ? 'جاري فحص بصمات المحدد...' : 'Inspecting selected footprints...'}</span>
              </Badge>
            )}
          </div>

          <div className="flex flex-wrap gap-1.5">
            {batchSelectedApps.map((app) => (
              <Badge key={app.id} variant="neutral" className="gap-1.5 py-1">
                <span>{app.name}</span>
                <button
                  type="button"
                  onClick={() => toggleBatchSelect(app.id)}
                  className="hover:text-rose-500"
                  aria-label={`Remove ${app.name}`}
                >
                  <X className="w-3 h-3" />
                </button>
              </Badge>
            ))}
          </div>

          {batchTargetsSummary.requiresAdmin && !isAdmin && (
            <div className="rounded-xl border border-amber-500/40 bg-amber-500/12 p-3 flex flex-col sm:flex-row sm:items-center justify-between gap-3">
              <div className="flex items-start gap-2 min-w-0">
                <ShieldAlert className="w-4 h-4 text-amber-500 shrink-0 mt-0.5" />
                <p className="text-xs text-amber-800 dark:text-amber-200">
                  {isRtl
                    ? 'تتضمن البرامج المحددة مسارات نظام محمية أو مفاتيح HKLM وتحتاج صلاحيات المسؤول.'
                    : 'Selected apps include protected Program Files paths or HKLM keys and require Administrator privileges.'}
                </p>
              </div>
              <Button
                variant="outline"
                size="sm"
                loading={isElevating}
                onClick={() => void handleRestartAsAdmin()}
                className="shrink-0"
              >
                <ShieldCheck className="w-3.5 h-3.5" />
                <span>{isRtl ? 'إعادة التشغيل كمسؤول (UAC)' : 'Restart as Admin (UAC)'}</span>
              </Button>
            </div>
          )}

          {/* Vault .clonebox Backup Snapshot Options */}
          <div className="rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--surface-card,#FFFFFF)] p-3 space-y-2.5">
            <Switch
              checked={createBackupSnapshot}
              onChange={setCreateBackupSnapshot}
              label={
                isRtl
                  ? 'حفظ نسخة احتياطية مجمعة بصيغة .clonebox في خزنة Box Vault قبل الحذف'
                  : 'Package combined .clonebox Backup Snapshot into Box Vault before purging'
              }
              description={
                isRtl
                  ? `يتم تغليف البرامج المحددة معاً في حزمة واحدة داخل ${backupOutputDir.trim() || vaultDir || 'Box Vault'}، ويلغى الحذف تماماً إذا فشل التغليف.`
                  : `Bundles all selected apps into one .clonebox archive inside ${backupOutputDir.trim() || vaultDir || 'Box Vault'}; purge aborts safely if packing fails.`
              }
            />
            {createBackupSnapshot && (
              <div className="flex flex-col sm:flex-row items-stretch sm:items-center gap-2 pt-1">
                <Input
                  dir="ltr"
                  value={backupOutputDir}
                  onChange={(e) => setBackupOutputDir(e.target.value)}
                  placeholder={vaultDir || (isRtl ? 'مسار الخزنة الافتراضي (Box Vault)' : 'Default Box Vault directory')}
                  className="font-mono text-xs h-8 flex-1"
                />
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  onClick={() => void handleBrowseBackupDir()}
                >
                  <FolderOpen className="w-3.5 h-3.5" />
                  <span>{isRtl ? 'تغيير مجلد الحفظ' : 'Browse Folder'}</span>
                </Button>
              </div>
            )}
          </div>

          <div className="flex justify-end">
            <Button
              variant="danger"
              size="md"
              disabled={batchInspecting || batchPurgeMutation.isPending}
              loading={batchPurgeMutation.isPending}
              onClick={() => setBatchConfirmOpen(true)}
            >
              <Trash2 className="w-4 h-4" />
              <span>
                {isRtl
                  ? `حذف المحدد نظيفاً (${batchSelectedApps.length})`
                  : `Batch Clean Purge (${batchSelectedApps.length})`}
              </span>
            </Button>
          </div>
        </Card>
      )}

      {/* Batch Purge Result */}
      {batchResult && (
        <Card
          data-testid="batch-purge-result"
          className={`p-4 space-y-3 border ${
            batchResult.success
              ? 'border-emerald-500/35 bg-emerald-500/10'
              : 'border-rose-500/35 bg-rose-500/10'
          }`}
        >
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex items-center gap-2">
              <CheckCircle2
                className={`w-5 h-5 ${batchResult.success ? 'text-emerald-500' : 'text-rose-500'}`}
              />
              <span className="text-sm font-bold">
                {batchResult.success
                  ? isRtl
                    ? `تم إتمام الحذف الجماعي وتحرير ${formatBytes(batchResult.totalFreedBytes, true)}`
                    : `Batch Purge Complete — Freed ${formatBytes(batchResult.totalFreedBytes, false)}`
                  : isRtl
                    ? 'تعذر إتمام بعض عمليات الحذف الجماعي'
                    : 'Batch Clean Purge Completed with Errors'}
              </span>
            </div>
            <Badge variant={batchResult.success ? 'success' : 'danger'}>
              {batchResult.results.filter((r) => r.success).length}/{batchResult.results.length}
            </Badge>
          </div>
          {batchResult.backupPath && (
            <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
              <span dir="ltr" className="font-mono text-[var(--color-muted,#475E7A)] break-all">
                {batchResult.backupPath}
              </span>
              <Button
                variant="outline"
                size="sm"
                onClick={() => void cloneboxApi.openInExplorer({ path: batchResult.backupPath! })}
              >
                {isRtl ? 'عرض في المستكشف' : 'Show in Explorer'}
              </Button>
            </div>
          )}
          {batchResult.error && (
            <p className="text-xs text-rose-600 dark:text-rose-400 break-words">{batchResult.error}</p>
          )}
        </Card>
      )}

      {/* Footprint Selection */}
      {selectedApp && batchSelectedApps.length < 2 && (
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

          {(() => {
            const portFlags = getPortabilityFlags(footprint?.portability, language);
            if (portFlags.length === 0) return null;
            return (
              <div className="rounded-xl border border-amber-500/30 bg-amber-500/10 p-3 flex flex-wrap items-center gap-1.5">
                <AlertTriangle className="w-3.5 h-3.5 text-amber-500 shrink-0" />
                <span className="text-[11px] font-bold text-amber-800 dark:text-amber-200">
                  {isRtl ? 'مؤشرات النظام:' : 'System Indicators:'}
                </span>
                {portFlags.map((flag) => (
                  <Badge key={flag.key} variant={flag.variant} className="text-[10px]">
                    {flag.label}
                  </Badge>
                ))}
              </div>
            );
          })()}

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
          <div className="pt-3 border-t border-[var(--surface-border,#DDE7F3)] flex flex-col gap-3">
            <div className="flex flex-col sm:flex-row sm:items-center justify-between gap-4">
              <div className="flex-1 min-w-0">
                <Switch
                  checked={createBackupSnapshot}
                  onChange={setCreateBackupSnapshot}
                  label={
                    isRtl
                      ? 'إنشاء نسخة احتياطية .clonebox حقيقية في Box Vault قبل الحذف (موصى به)'
                      : 'Create real .clonebox Vault Backup Snapshot before purging (Recommended)'
                  }
                  description={
                    isRtl
                      ? `يتم التغليف داخل ${backupOutputDir.trim() || vaultDir || 'Box Vault'}، ويُمنع الحذف إذا فشل إنشاء النسخة الاحتياطية.`
                      : `Packs into ${backupOutputDir.trim() || vaultDir || 'Box Vault'} before deleting anything; purge aborts if backup fails.`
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

            {createBackupSnapshot && (
              <div className="flex flex-col sm:flex-row items-stretch sm:items-center gap-2">
                <Input
                  dir="ltr"
                  value={backupOutputDir}
                  onChange={(e) => setBackupOutputDir(e.target.value)}
                  placeholder={vaultDir || (isRtl ? 'مجلد Box Vault الافتراضي' : 'Default Box Vault directory')}
                  className="font-mono text-xs h-8 flex-1"
                />
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  onClick={() => void handleBrowseBackupDir()}
                >
                  <FolderOpen className="w-3.5 h-3.5" />
                  <span>{isRtl ? 'تغيير مجلد النسخة' : 'Browse Backup Dir'}</span>
                </Button>
              </div>
            )}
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

          {purgeResult.error && (() => {
            const fb = formatPurgeErrorFeedback(purgeResult.error, isRtl, false);
            return (
              <div className="space-y-2">
                {!isAdminRequiredError(purgeResult.error) && (
                  <p className="text-xs font-semibold text-rose-700 dark:text-rose-300 leading-relaxed">
                    {fb.description}
                  </p>
                )}
                <details className="text-xs">
                  <summary className="cursor-pointer font-semibold text-rose-700 dark:text-rose-300 inline-flex items-center gap-1 select-none">
                    <ChevronDown className="w-3.5 h-3.5" />
                    <span>{isRtl ? 'عرض التفاصيل التقنية للخطأ' : 'Show technical error details'}</span>
                  </summary>
                  <pre className="mt-2 p-2.5 rounded-lg bg-slate-950/10 dark:bg-slate-950/40 font-mono text-[11px] whitespace-pre-wrap break-words text-rose-700 dark:text-rose-300 selectable-text">
                    {purgeResult.error}
                  </pre>
                </details>
              </div>
            );
          })()}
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
      {/* Batch Confirmation Modal */}
      <Modal
        open={batchConfirmOpen}
        onClose={() => setBatchConfirmOpen(false)}
        title={isRtl ? 'تأكيد الحذف النظيف الجماعي' : 'Confirm Batch Clean Purge'}
        description={
          isRtl
            ? `سيتم حذف ${batchSelectedApps.length} برامج وبصماتها من القرص والريجستري.`
            : `${batchSelectedApps.length} selected apps and their footprints will be permanently removed.`
        }
        footer={
          <>
            <Button variant="outline" onClick={() => setBatchConfirmOpen(false)}>
              {isRtl ? 'إلغاء' : 'Cancel'}
            </Button>
            <Button
              variant="danger"
              loading={batchPurgeMutation.isPending}
              onClick={() => batchPurgeMutation.mutate()}
            >
              <Trash2 className="w-4 h-4" />
              <span>{isRtl ? 'تأكيد الحذف الجماعي' : 'Confirm Batch Purge'}</span>
            </Button>
          </>
        }
      >
        <div className="space-y-3 text-xs">
          <p className="font-semibold">
            {isRtl
              ? `النسخة الاحتياطية .clonebox: ${createBackupSnapshot ? 'مفعّلة (حزمة موحدة في Box Vault)' : 'معطّلة ⚠️'}`
              : `.clonebox Vault Backup: ${createBackupSnapshot ? 'Enabled (Single Combined Bundle)' : 'Disabled ⚠️'}`}
          </p>
          <ul className="list-disc list-inside space-y-0.5 text-[var(--color-muted,#475E7A)]">
            {batchSelectedApps.map((a) => (
              <li key={a.id}>{a.name}</li>
            ))}
          </ul>
        </div>
      </Modal>
    </div>
  );
};
