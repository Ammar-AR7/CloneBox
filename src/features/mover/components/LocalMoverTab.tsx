import React, { useEffect, useMemo, useRef, useState } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { open } from '@tauri-apps/plugin-dialog';
import {
  AlertTriangle,
  ArrowRightLeft,
  CheckCircle2,
  ChevronDown,
  Cpu,
  FolderOpen,
  FolderOutput,
  HardDrive,
  Info,
  KeyRound,
  Layers,
  Link2,
  Package,
  Play,
  Plus,
  RefreshCw,
  RotateCcw,
  Search,
  ShieldAlert,
  ShieldCheck,
  Skull,
  Terminal,
  Trash2,
  X,
  XCircle,
} from 'lucide-react';
import { Badge, Button, Card, Input, PlainTechHint, ProgressBar } from '@/shared/ui';
import { cloneboxApi } from '@/core/ipc/cloneboxApi';
import { useUIStore } from '@/core/store/useUIStore';
import { useJobStore } from '@/core/store/useJobStore';
import type {
  DevStack,
  DriveInfo,
  HeavyDirInfo,
  InstalledApp,
  LockingProcessInfo,
  MoveLocalResult,
  MoveStrategy,
} from '@/types/clonebox';
import { DevStackIcon } from '@/features/explorer/devStackIcons';
import {
  CATALOG_STALE_TIME_MS,
  DEV_STACKS_QUERY_KEY,
  INSTALLED_APPS_QUERY_KEY,
  fetchInstalledAppsCatalog,
} from '@/features/explorer/utils';
import { AppIconBadge } from './AppIconBadge';
import { BidiBytes, BidiDuration, BidiRatio, BidiSpeed, BidiValue } from '@/shared/utils/format';
import {
  extractDriveLetter,
  formatBytes,
  isSubOrEqualPath,
  normalizeTargetSuggestion,
  parseMoverHandoff,
} from '../utils/format';

export interface LocalMoverTabProps {
  drives: DriveInfo[];
  externalTargetDrive?: string;
}

type SourcePickMode = 'apps' | 'stacks' | 'custom';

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

export const LocalMoverTab: React.FC<LocalMoverTabProps> = ({
  drives,
  externalTargetDrive,
}) => {
  const language = useUIStore((s) => s.language);
  const isRtl = language === 'ar';
  const queryClient = useQueryClient();
  const activeJob = useJobStore((s) => s.activeJob);
  const addToast = useJobStore((s) => s.addToast);
  const isAdmin = useJobStore((s) => s.isAdmin);

  const appSelectSeqRef = useRef(0);
  const lockCheckSeqRef = useRef(0);
  const [isElevating, setIsElevating] = useState(false);

  const [sourceMode, setSourceMode] = useState<SourcePickMode>('apps');
  const [searchTerm, setSearchTerm] = useState('');
  const [selectedAppId, setSelectedAppId] = useState<string | undefined>(undefined);
  const [sourceLabel, setSourceLabel] = useState<string>('');
  const [sourceSizeBytes, setSourceSizeBytes] = useState<number>(0);
  const [sourcePath, setSourcePath] = useState<string>('');
  const [targetPath, setTargetPath] = useState<string>('');
  const [strategy, setStrategy] = useState<MoveStrategy>('junction');
  const [registryKeys, setRegistryKeys] = useState<string[]>([]);
  const [envVarNames, setEnvVarNames] = useState<string[]>([]);
  const [newRegKey, setNewRegKey] = useState('');
  const [newEnvVar, setNewEnvVar] = useState('');
  const [handoffBanner, setHandoffBanner] = useState<string | null>(null);

  // Process Guard state
  const [lockingProcesses, setLockingProcesses] = useState<LockingProcessInfo[]>([]);
  const [hasCheckedLocks, setHasCheckedLocks] = useState(false);

  // Move Result
  const [moveResult, setMoveResult] = useState<MoveLocalResult | null>(null);

  // Read Explorer -> Mover handoff once on mount
  useEffect(() => {
    try {
      const raw = sessionStorage.getItem('clonebox:mover-handoff');
      const parsed = parseMoverHandoff(raw);
      if (parsed) {
        setSourcePath(parsed.sourcePath);
        setSelectedAppId(parsed.appId);
        setSourceLabel(parsed.appName || parsed.label || parsed.sourcePath);
        if (parsed.targetPath) setTargetPath(parsed.targetPath);
        if (parsed.registryKeys?.length) setRegistryKeys(parsed.registryKeys);
        if (parsed.envVarNames?.length) setEnvVarNames(parsed.envVarNames);
        setSourceMode('custom');
        setHandoffBanner(parsed.appName || parsed.label || parsed.sourcePath);
        sessionStorage.removeItem('clonebox:mover-handoff');
      }
    } catch {
      // Ignore storage errors
    }
  }, []);

  // Respond when user clicks a drive in top DiskOverviewBar
  useEffect(() => {
    if (!externalTargetDrive) return;
    if (sourcePath.trim()) {
      setTargetPath(normalizeTargetSuggestion(sourcePath, externalTargetDrive));
    } else {
      setTargetPath(`${externalTargetDrive.replace(/[\\/]+$/, '')}\\CloneBoxMoved`);
    }
  }, [externalTargetDrive]);

  const {
    data: installedApps = [],
    isLoading: appsLoading,
    error: appsError,
    refetch: refetchApps,
  } = useQuery({
    queryKey: INSTALLED_APPS_QUERY_KEY,
    queryFn: () => fetchInstalledAppsCatalog(queryClient, false),
    enabled: sourceMode === 'apps',
    staleTime: CATALOG_STALE_TIME_MS,
    placeholderData: (prev) => prev,
    retry: 1,
  });

  const {
    data: devStacks = [],
    isLoading: stacksLoading,
    error: stacksError,
    refetch: refetchStacks,
  } = useQuery({
    queryKey: DEV_STACKS_QUERY_KEY,
    queryFn: () => cloneboxApi.scanDevStacks(),
    enabled: sourceMode === 'stacks',
    staleTime: CATALOG_STALE_TIME_MS,
    placeholderData: (prev) => prev,
    retry: 1,
  });

  const filteredApps = useMemo(() => {
    const q = searchTerm.trim().toLowerCase();
    const withPath = installedApps.filter((a) => Boolean(a.installLocation?.trim()));
    if (!q) return withPath.slice(0, 60);
    return withPath
      .filter(
        (a) =>
          a.name.toLowerCase().includes(q) ||
          a.publisher.toLowerCase().includes(q) ||
          a.installLocation.toLowerCase().includes(q)
      )
      .slice(0, 60);
  }, [installedApps, searchTerm]);

  const filteredStackDirs = useMemo(() => {
    const q = searchTerm.trim().toLowerCase();
    const list: Array<{ stack: DevStack; dir: HeavyDirInfo }> = [];
    for (const stack of devStacks) {
      for (const dir of stack.heavyDirs || []) {
        if (
          !q ||
          stack.name.toLowerCase().includes(q) ||
          dir.label.toLowerCase().includes(q) ||
          dir.path.toLowerCase().includes(q)
        ) {
          list.push({ stack, dir });
        }
      }
    }
    return list;
  }, [devStacks, searchTerm]);

  const handleSelectApp = async (app: InstalledApp) => {
    const seq = ++appSelectSeqRef.current;
    lockCheckSeqRef.current += 1;

    setSelectedAppId(app.id);
    setSourcePath(app.installLocation);
    setSourceLabel(app.name);
    setSourceSizeBytes(app.estimatedSizeBytes || 0);
    setMoveResult(null);
    setHasCheckedLocks(false);
    setLockingProcesses([]);

    const baseReg = app.registryKey ? [app.registryKey] : [];
    setRegistryKeys(baseReg);
    setEnvVarNames([]);

    // Auto-suggest another drive if available
    const srcDrive = extractDriveLetter(app.installLocation);
    const otherDrive = drives.find((d) => !d.letter.toUpperCase().startsWith(srcDrive));
    if (otherDrive && !targetPath.trim()) {
      setTargetPath(normalizeTargetSuggestion(app.installLocation, otherDrive.letter));
    }

    // Inspect footprint to enrich registry keys & env vars
    try {
      const footprints = await cloneboxApi.inspectAppFootprint({ appIds: [app.id] });
      if (seq !== appSelectSeqRef.current) return;
      const footprint = footprints.find((item) => item.appId === app.id) ?? footprints[0];
      if (footprint && footprint.appId === app.id) {
        const regList = Array.from(
          new Set([
            ...baseReg,
            ...footprint.registryKeys.map((r) => `${r.hive}\\${r.keyPath}`),
          ])
        );
        const envList = Array.from(new Set(footprint.envVars.map((e) => e.name)));
        setRegistryKeys(regList);
        setEnvVarNames(envList);
        if (footprint.runtimeSizeBytes > 0) {
          setSourceSizeBytes(footprint.runtimeSizeBytes);
        }
      }
    } catch {
      // Non-fatal: app selection still works with basic info
    }
  };

  const handleSelectStackDir = (stack: DevStack, dir: HeavyDirInfo) => {
    appSelectSeqRef.current += 1;
    lockCheckSeqRef.current += 1;
    setSelectedAppId(stack.id);
    setSourcePath(dir.path);
    setSourceLabel(`${stack.name} — ${dir.label}`);
    setSourceSizeBytes(dir.sizeBytes || 0);
    setMoveResult(null);
    setHasCheckedLocks(false);
    setLockingProcesses([]);

    const envs = new Set<string>();
    if (dir.envVarName) envs.add(dir.envVarName);
    stack.envVars.forEach((e) => envs.add(e.name));
    setEnvVarNames(Array.from(envs));
    setRegistryKeys([]);

    if (dir.safety === 'relocatable_with_remap') {
      setStrategy('remap');
    } else if (dir.safety === 'relocatable') {
      setStrategy('junction');
    }

    const srcDrive = extractDriveLetter(dir.path);
    const otherDrive = drives.find((d) => !d.letter.toUpperCase().startsWith(srcDrive));
    if (otherDrive) {
      setTargetPath(normalizeTargetSuggestion(dir.path, otherDrive.letter));
    }
  };

  const handleBrowseSource = async () => {
    try {
      const selected = await open({
        directory: true,
        multiple: false,
        title: isRtl ? 'اختر المجلد المصدر للنقل' : 'Select Source Folder to Move',
      });
      if (typeof selected === 'string' && selected.trim()) {
        setSourcePath(selected);
        setSelectedAppId(undefined);
        setSourceLabel(selected);
        setSourceSizeBytes(0);
        setHasCheckedLocks(false);
        setLockingProcesses([]);
        setMoveResult(null);
      }
    } catch (err) {
      addToast({
        title: isRtl ? 'تعذر فتح مستعرض المجلدات' : 'Failed to open folder picker',
        description: err instanceof Error ? err.message : String(err),
        variant: 'warning',
      });
    }
  };

  const handleBrowseTarget = async () => {
    try {
      const selected = await open({
        directory: true,
        multiple: false,
        title: isRtl ? 'اختر المجلد الهدف' : 'Select Target Folder',
      });
      if (typeof selected === 'string' && selected.trim()) {
        setTargetPath(selected);
      }
    } catch (err) {
      addToast({
        title: isRtl ? 'تعذر فتح مستعرض المجلدات' : 'Failed to open folder picker',
        description: err instanceof Error ? err.message : String(err),
        variant: 'warning',
      });
    }
  };

  // Running Process Guard
  const checkLocksMutation = useMutation({
    mutationFn: async (pathToCheck: string) => {
      const seq = ++lockCheckSeqRef.current;
      const procs = await cloneboxApi.checkLockingProcesses({ paths: [pathToCheck] });
      return { seq, procs };
    },
    onSuccess: ({ seq, procs }) => {
      if (seq !== lockCheckSeqRef.current) return;
      setLockingProcesses(procs);
      setHasCheckedLocks(true);
      if (procs.length === 0) {
        addToast({
          title: isRtl ? 'المسار آمن للنقل' : 'Path Clear for Move',
          description: isRtl
            ? 'لا توجد عمليات قيد التشغيل تقفل هذا المجلد حالياً.'
            : 'No running processes are locking this folder.',
          variant: 'success',
        });
      } else {
        addToast({
          title: isRtl ? 'تم رصد عمليات تقفل المجلد' : 'Locking Processes Detected',
          description: isRtl
            ? `يوجد ${procs.length} عملية نشطة يجب إغلاقها قبل النقل.`
            : `${procs.length} active process(es) are locking the source folder.`,
          variant: 'warning',
        });
      }
    },
    onError: (err) => {
      addToast({
        title: isRtl ? 'تعذر فحص العمليات' : 'Process Check Failed',
        description: err instanceof Error ? err.message : String(err),
        variant: 'danger',
      });
    },
  });

  const terminateMutation = useMutation({
    mutationFn: (pids: number[]) => cloneboxApi.terminateProcesses({ pids }),
    onSuccess: async (killedPids) => {
      addToast({
        title: isRtl ? 'تم إنهاء العمليات' : 'Processes Terminated',
        description: isRtl
          ? `تم إغلاق ${killedPids.length} عملية بنجاح.`
          : `Terminated ${killedPids.length} process(es).`,
        variant: 'success',
      });
      if (sourcePath.trim()) {
        const seq = ++lockCheckSeqRef.current;
        const remaining = await cloneboxApi.checkLockingProcesses({
          paths: [sourcePath.trim()],
        });
        if (seq !== lockCheckSeqRef.current) return;
        setLockingProcesses(remaining);
        setHasCheckedLocks(true);
      }
    },
    onError: (err) => {
      addToast({
        title: isRtl ? 'فشل إنهاء العمليات' : 'Failed to Terminate Processes',
        description: err instanceof Error ? err.message : String(err),
        variant: 'danger',
      });
    },
  });

  const handleRestartAsAdmin = async () => {
    const state = useJobStore.getState();
    const resumeState = { route: '/mover', moverTab: 'mover' as const };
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

  const moveMutation = useMutation({
    mutationFn: async () => {
      const cleanSrc = sourcePath.trim();
      const cleanDst = targetPath.trim();
      return cloneboxApi.moveLocalApp({
        config: {
          appId: selectedAppId,
          sourcePath: cleanSrc,
          targetPath: cleanDst,
          strategy,
          registryKeys,
          envVarNames,
        },
      });
    },
    onSuccess: (res) => {
      setMoveResult(res);
      void queryClient.invalidateQueries({ queryKey: ['system-drives'] });
      void queryClient.invalidateQueries({ queryKey: ['activity-logs'] });
      if (res.success) {
        addToast({
          title: isRtl ? 'اكتمل النقل بنجاح' : 'Move Completed Successfully',
          description: isRtl
            ? `تم نقل ${formatBytes(res.movedBytes, true)} (${res.filesMoved} ملف).`
            : `Moved ${formatBytes(res.movedBytes, false)} (${res.filesMoved} files).`,
          variant: 'success',
        });
      } else {
        addToast({
          title: res.rolledBack
            ? isRtl
              ? 'فشل النقل وتم التراجع بأمان'
              : 'Move Failed — Rolled Back Safely'
            : isRtl
              ? 'فشل تنفيذ النقل'
              : 'Move Failed',
          description: res.error || '',
          variant: 'danger',
        });
      }
    },
    onError: (err) => {
      const msg = err instanceof Error ? err.message : String(err);
      setMoveResult({
        success: false,
        sourcePath: sourcePath.trim(),
        targetPath: targetPath.trim(),
        strategy,
        movedBytes: 0,
        filesMoved: 0,
        rolledBack: false,
        error: msg,
        durationMs: 0,
      });
      addToast({
        title: isRtl ? 'خطأ أثناء النقل' : 'Move Error',
        description: msg,
        variant: 'danger',
      });
    },
  });

  const targetDriveLetter = extractDriveLetter(targetPath);
  const targetDriveInfo = drives.find((d) =>
    d.letter.toUpperCase().startsWith(targetDriveLetter)
  );
  const insufficientSpace =
    Boolean(targetDriveInfo) &&
    sourceSizeBytes > 0 &&
    targetDriveInfo!.freeBytes < sourceSizeBytes;

  const pathConflictError = useMemo(() => {
    if (!sourcePath.trim() || !targetPath.trim()) return null;
    if (isSubOrEqualPath(sourcePath, targetPath)) {
      return isRtl
        ? 'المسار الهدف لا يمكن أن يكون نفس المسار المصدر أو متداخلاً معه.'
        : 'Target path cannot be identical to or nested inside the source path.';
    }
    return null;
  }, [sourcePath, targetPath, isRtl]);

  const requiresAdmin = useMemo(
    () => pathRequiresAdmin([sourcePath, targetPath], registryKeys),
    [sourcePath, targetPath, registryKeys]
  );

  const canExecuteMove =
    Boolean(sourcePath.trim()) &&
    Boolean(targetPath.trim()) &&
    !pathConflictError &&
    !insufficientSpace &&
    lockingProcesses.length === 0 &&
    !moveMutation.isPending;

  const isMoveJobRunning =
    moveMutation.isPending ||
    (activeJob?.jobType === 'move' && !activeJob.done && !activeJob.cancelled);

  const handleAddRegistryKey = () => {
    const val = newRegKey.trim();
    if (!val) return;
    if (!registryKeys.includes(val)) {
      setRegistryKeys([...registryKeys, val]);
    }
    setNewRegKey('');
  };

  const handleAddEnvVar = () => {
    const val = newEnvVar.trim();
    if (!val) return;
    if (!envVarNames.includes(val)) {
      setEnvVarNames([...envVarNames, val]);
    }
    setNewEnvVar('');
  };

  return (
    <div className="space-y-4">
      {handoffBanner && (
        <div className="rounded-2xl border border-[#00A0FF]/35 bg-[#00A0FF]/10 px-4 py-3 flex items-center justify-between gap-3">
          <div className="flex items-center gap-2.5 min-w-0">
            <Info className="w-4 h-4 text-[var(--color-primary,#00A0FF)] shrink-0" />
            <p className="text-xs font-semibold text-[var(--color-title,#0E284D)] truncate">
              {isRtl
                ? `تم استلام المسار من المستكشف: ${handoffBanner}`
                : `Loaded handoff from Explorer: ${handoffBanner}`}
            </p>
          </div>
          <button
            type="button"
            onClick={() => setHandoffBanner(null)}
            className="p-1 rounded-lg hover:bg-slate-500/15 text-[var(--color-muted,#475E7A)] shrink-0"
            aria-label="Dismiss"
          >
            <X className="w-4 h-4" />
          </button>
        </div>
      )}

      {/* Step 1: Source Picker */}
      <Card className="p-4 sm:p-5 space-y-4">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="min-w-0">
            <h3 className="text-sm font-bold text-[var(--color-title,#0E284D)]">
              {isRtl ? '1. اختيار البرنامج أو المجلد الثقيل (المصدر)' : '1. Select Source App or Heavy Folder'}
            </h3>
            <p className="text-xs text-[var(--color-muted,#475E7A)]">
              {isRtl
                ? 'اختر برنامجاً مثبتاً، مجلد كاش لبيئة تطوير، أو استعرض أي مجلد محلي.'
                : 'Pick an installed app, a dev stack heavy cache folder, or browse any local folder.'}
            </p>
          </div>

          <div className="flex flex-wrap items-center gap-1.5 bg-[var(--background,#F3F7FC)]/80 dark:bg-slate-900/70 p-1 rounded-xl border border-[var(--surface-border,#DDE7F3)]">
            {(
              [
                { id: 'apps', icon: Package, ar: 'البرامج المثبتة', en: 'Installed Apps' },
                { id: 'stacks', icon: Layers, ar: 'بيئات التطوير', en: 'Dev Stacks' },
                { id: 'custom', icon: FolderOpen, ar: 'مجلد مخصص', en: 'Custom Path' },
              ] as const
            ).map((tab) => {
              const Icon = tab.icon;
              const active = sourceMode === tab.id;
              return (
                <button
                  key={tab.id}
                  type="button"
                  onClick={() => setSourceMode(tab.id)}
                  className={`inline-flex items-center gap-1.5 px-2.5 py-1.5 rounded-lg text-xs font-bold transition-all ${
                    active
                      ? 'bg-[var(--color-primary,#00A0FF)] text-white shadow-xs'
                      : 'text-[var(--color-muted,#475E7A)] hover:text-[var(--color-title,#0E284D)]'
                  }`}
                >
                  <Icon className="w-3.5 h-3.5 shrink-0" />
                  <span>{isRtl ? tab.ar : tab.en}</span>
                </button>
              );
            })}
          </div>
        </div>

        {sourceMode !== 'custom' && (
          <div className="space-y-3">
            <div className="flex flex-wrap items-center gap-2">
              <div className="relative flex-1 min-w-[200px]">
                <Search className="w-4 h-4 text-[var(--color-muted,#475E7A)] absolute top-3 start-3 pointer-events-none" />
                <Input
                  value={searchTerm}
                  onChange={(e) => setSearchTerm(e.target.value)}
                  placeholder={
                    isRtl
                      ? 'ابحث بالاسم أو المسار...'
                      : 'Search by name or path...'
                  }
                  className="ps-9"
                />
              </div>
              <Button
                variant="outline"
                size="sm"
                onClick={() => {
                  void Promise.resolve(cloneboxApi.invalidateDiscoveryCache?.())
                    .catch(() => {})
                    .finally(() => {
                      if (sourceMode === 'apps') {
                        void refetchApps();
                      } else {
                        void refetchStacks();
                      }
                    });
                }}
                loading={appsLoading || stacksLoading}
                className="h-10"
              >
                {!(appsLoading || stacksLoading) && <RefreshCw className="w-3.5 h-3.5" />}
                <span>{isRtl ? 'تحديث' : 'Refresh'}</span>
              </Button>
            </div>

            {sourceMode === 'apps' && (
              <>
                {appsError ? (
                  <p className="text-xs text-amber-600 dark:text-amber-400">
                    {appsError instanceof Error ? appsError.message : String(appsError)}
                  </p>
                ) : appsLoading ? (
                  <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
                    {[1, 2, 3, 4].map((n) => (
                      <div
                        key={n}
                        className="h-16 rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-slate-500/5 animate-pulse"
                      />
                    ))}
                  </div>
                ) : filteredApps.length === 0 ? (
                  <p className="text-xs text-[var(--color-muted,#475E7A)] py-2">
                    {isRtl ? 'لا توجد برامج مطابقة.' : 'No matching installed apps found.'}
                  </p>
                ) : (
                  <div className="grid grid-cols-1 sm:grid-cols-2 gap-2 max-h-60 overflow-y-auto pe-1">
                    {filteredApps.map((app) => {
                      const active =
                        selectedAppId === app.id && sourcePath === app.installLocation;
                      return (
                        <button
                          key={app.id}
                          type="button"
                          onClick={() => void handleSelectApp(app)}
                          className={`text-start rounded-xl border p-2.5 transition-all flex items-center justify-between gap-2 min-w-0 ${
                            active
                              ? 'border-[var(--color-primary,#00A0FF)] bg-[#00A0FF]/10'
                              : 'border-[var(--surface-border,#DDE7F3)] hover:border-[var(--color-primary,#00A0FF)]/50 bg-[var(--background,#F3F7FC)]/40 dark:bg-slate-900/40'
                          }`}
                        >
                          <div className="flex items-center gap-2.5 min-w-0 flex-1">
                            <AppIconBadge iconBase64={app.iconBase64} name={app.name} />
                            <div className="min-w-0 flex-1">
                              <p className="text-xs font-bold text-[var(--color-title,#0E284D)] truncate">
                                {app.name}
                              </p>
                              <p className="text-[11px] text-[var(--color-muted,#475E7A)] truncate selectable-text">
                                {app.installLocation}
                              </p>
                            </div>
                          </div>
                          <Badge variant="neutral" className="text-[10px] shrink-0 tabular-nums">
                            <BidiBytes bytes={app.estimatedSizeBytes} lang={language} />
                          </Badge>
                        </button>
                      );
                    })}
                  </div>
                )}
              </>
            )}

            {sourceMode === 'stacks' && (
              <>
                {stacksError ? (
                  <p className="text-xs text-amber-600 dark:text-amber-400">
                    {stacksError instanceof Error ? stacksError.message : String(stacksError)}
                  </p>
                ) : stacksLoading ? (
                  <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
                    {[1, 2, 3, 4].map((n) => (
                      <div
                        key={n}
                        className="h-16 rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-slate-500/5 animate-pulse"
                      />
                    ))}
                  </div>
                ) : filteredStackDirs.length === 0 ? (
                  <p className="text-xs text-[var(--color-muted,#475E7A)] py-2">
                    {isRtl ? 'لا توجد مجلدات بيئات تطوير ثقيلة.' : 'No dev stack heavy directories found.'}
                  </p>
                ) : (
                  <div className="grid grid-cols-1 sm:grid-cols-2 gap-2 max-h-60 overflow-y-auto pe-1">
                    {filteredStackDirs.map(({ stack, dir }) => {
                      const active = sourcePath === dir.path;
                      return (
                        <button
                          key={`${stack.id}-${dir.id}`}
                          type="button"
                          onClick={() => handleSelectStackDir(stack, dir)}
                          className={`text-start rounded-xl border p-2.5 transition-all space-y-1 min-w-0 ${
                            active
                              ? 'border-[var(--color-primary,#00A0FF)] bg-[#00A0FF]/10'
                              : 'border-[var(--surface-border,#DDE7F3)] hover:border-[var(--color-primary,#00A0FF)]/50 bg-[var(--background,#F3F7FC)]/40 dark:bg-slate-900/40'
                          }`}
                        >
                          <div className="flex items-center justify-between gap-2">
                            <div className="flex items-center gap-2 min-w-0 flex-1">
                              <div className="w-7 h-7 rounded-lg border border-[var(--surface-border,#DDE7F3)] bg-[var(--surface-card,#FFFFFF)] flex items-center justify-center p-1 shrink-0">
                                <DevStackIcon
                                  iconKey={stack.iconKey || stack.recipeId}
                                  className="w-5 h-5"
                                />
                              </div>
                              <span className="text-xs font-bold text-[var(--color-title,#0E284D)] truncate">
                                {stack.name} • {dir.label}
                              </span>
                            </div>
                            <Badge variant="primary" className="text-[10px] shrink-0 tabular-nums">
                              <BidiBytes bytes={dir.sizeBytes} lang={language} />
                            </Badge>
                          </div>
                          <p className="text-[11px] text-[var(--color-muted,#475E7A)] truncate selectable-text">
                            {dir.path}
                          </p>
                          <div className="flex items-center gap-1.5 flex-wrap">
                            <Badge
                              variant={
                                dir.safety === 'relocatable'
                                  ? 'success'
                                  : dir.safety === 'relocatable_with_remap'
                                    ? 'warning'
                                    : 'danger'
                              }
                              className="text-[10px]"
                            >
                              {dir.safety === 'relocatable'
                                ? isRtl
                                  ? 'آمن للنقل'
                                  : 'Relocatable'
                                : dir.safety === 'relocatable_with_remap'
                                  ? isRtl
                                    ? 'يتطلب تحديث ENV'
                                    : 'Needs Remap'
                                  : isRtl
                                    ? 'مثبّت (حذر)'
                                    : 'Pinned'}
                            </Badge>
                            {dir.envVarName && (
                              <Badge variant="neutral" className="text-[10px]">
                                {dir.envVarName}
                              </Badge>
                            )}
                          </div>
                        </button>
                      );
                    })}
                  </div>
                )}
              </>
            )}
          </div>
        )}

        {/* Source & Target Inputs */}
        <div className="grid grid-cols-1 lg:grid-cols-2 gap-3 pt-2 border-t border-[var(--surface-border,#DDE7F3)]">
          <div className="space-y-1.5 min-w-0">
            <div className="flex items-end gap-2">
              <div className="flex-1 min-w-0">
                <Input
                  label={isRtl ? 'المسار المصدر (Source Path)' : 'Source Path'}
                  value={sourcePath}
                  onChange={(e) => {
                    setSourcePath(e.target.value);
                    setHasCheckedLocks(false);
                    setLockingProcesses([]);
                  }}
                  placeholder="C:\Program Files\MyApp"
                  className="font-mono text-xs"
                />
              </div>
              <Button variant="outline" size="md" onClick={() => void handleBrowseSource()} className="h-10">
                <FolderOpen className="w-4 h-4" />
                <span>{isRtl ? 'استعراض' : 'Browse'}</span>
              </Button>
            </div>
            {sourceLabel && (
              <p className="text-[11px] text-[var(--color-muted,#475E7A)] truncate">
                {isRtl ? 'المحدد:' : 'Selected:'}{' '}
                <span className="font-semibold text-[var(--color-title,#0E284D)]">{sourceLabel}</span>
                {sourceSizeBytes > 0 && (
                  <>
                    {' '}(<BidiBytes bytes={sourceSizeBytes} lang={language} />)
                  </>
                )}
              </p>
            )}
          </div>

          <div className="space-y-1.5 min-w-0">
            <div className="flex items-end gap-2">
              <div className="flex-1 min-w-0">
                <Input
                  label={isRtl ? 'المسار الهدف (Target Drive / Folder)' : 'Target Drive / Folder'}
                  value={targetPath}
                  onChange={(e) => setTargetPath(e.target.value)}
                  placeholder="D:\CloneBoxMoved\MyApp"
                  error={pathConflictError ?? undefined}
                  className="font-mono text-xs"
                />
              </div>
              <Button variant="outline" size="md" onClick={() => void handleBrowseTarget()} className="h-10">
                <FolderOutput className="w-4 h-4" />
                <span>{isRtl ? 'استعراض' : 'Browse'}</span>
              </Button>
            </div>

            {drives.length > 0 && (
              <div className="flex flex-wrap items-center gap-1.5">
                <span className="text-[11px] text-[var(--color-muted,#475E7A)]">
                  {isRtl ? 'اختيار سريع للقرص:' : 'Quick drive:'}
                </span>
                {drives.map((d) => {
                  const srcDrive = extractDriveLetter(sourcePath);
                  const isSourceDrive = srcDrive && d.letter.toUpperCase().startsWith(srcDrive);
                  return (
                    <button
                      key={d.letter}
                      type="button"
                      onClick={() =>
                        setTargetPath(
                          sourcePath.trim()
                            ? normalizeTargetSuggestion(sourcePath, d.letter)
                            : `${d.letter.replace(/[\\/]+$/, '')}\\CloneBoxMoved`
                        )
                      }
                      className={`px-2 py-0.5 rounded-lg text-[11px] font-bold border transition-colors ${
                        targetDriveLetter && d.letter.toUpperCase().startsWith(targetDriveLetter)
                          ? 'border-[var(--color-primary,#00A0FF)] bg-[#00A0FF]/12 text-[var(--color-primary,#00A0FF)]'
                          : 'border-[var(--surface-border,#DDE7F3)] text-[var(--color-muted,#475E7A)] hover:text-[var(--color-title,#0E284D)]'
                      } ${isSourceDrive ? 'opacity-60' : ''}`}
                    >
                      <span dir="ltr">{d.letter}</span>{' '}
                      <span>(<BidiBytes bytes={d.freeBytes} lang={language} />)</span>
                    </button>
                  );
                })}
              </div>
            )}

            {insufficientSpace && targetDriveInfo && (
              <p className="text-xs font-semibold text-rose-500 flex items-center gap-1">
                <AlertTriangle className="w-3.5 h-3.5 shrink-0" />
                <span>
                  {isRtl ? (
                    <>
                      المساحة المتاحة على <span dir="ltr">{targetDriveInfo.letter}</span> غير كافية (
                      <BidiBytes bytes={targetDriveInfo.freeBytes} lang={language} />).
                    </>
                  ) : (
                    <>
                      Insufficient free space on {targetDriveInfo.letter} (
                      <BidiBytes bytes={targetDriveInfo.freeBytes} lang={language} />).
                    </>
                  )}
                </span>
              </p>
            )}
          </div>
        </div>
      </Card>

      {/* Step 2: Strategy & Registry/ENV Remap */}
      <Card className="p-4 sm:p-5 space-y-4">
        <div>
          <h3 className="text-sm font-bold text-[var(--color-title,#0E284D)]">
            {isRtl ? '2. استراتيجية النقل وتحديث المسارات' : '2. Move Strategy & Path Remapping'}
          </h3>
          <p className="text-xs text-[var(--color-muted,#475E7A)]">
            {isRtl
              ? 'كيف تريد أن ينقل CloneBox المجلد دون أن يتعطل البرنامج؟'
              : 'How should CloneBox relocate the folder without breaking your app?'}
          </p>
        </div>

        <PlainTechHint
          isRtl={isRtl}
          plain={
            isRtl
              ? 'الخيار الأول (الاختصار الذكي Junction) هو الأسهل لمعظم البرامج: ينقل الملفات الثقيلة إلى القرص الجديد ويترك «باباً سرياً» في المكان القديم، فيظن البرنامج والويندوز أن الملفات ما زالت في مكانها. الخيار الثاني ينقل المجلد ويحدّث عناوين البرنامج والنظام الرسمية مباشرة (ممتاز لبيئات التطوير مثل Android SDK وGradle).'
              : 'Smart Link (Junction) is easiest for normal apps: files physically move to your larger drive while leaving a transparent doorway at the old path so nothing breaks. Remap moves the folder and updates official Windows/SDK addresses directly.'
          }
          tech="NTFS Junction uses CreateFileW + FSCTL_SET_REPARSE_POINT (IO_REPARSE_TAG_MOUNT_POINT) transparently at filesystem level. Clean Remap rewrites Windows Registry string values (HKCU/HKLM) and User/System ENV paths pointing to the moved folder."
        />

        <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
          <button
            type="button"
            onClick={() => setStrategy('junction')}
            className={`text-start rounded-xl border p-3.5 transition-all space-y-1.5 ${
              strategy === 'junction'
                ? 'border-[var(--color-primary,#00A0FF)] bg-[#00A0FF]/10 ring-2 ring-[#00A0FF]/20'
                : 'border-[var(--surface-border,#DDE7F3)] hover:border-[var(--color-primary,#00A0FF)]/50'
            }`}
          >
            <div className="flex items-center justify-between gap-2">
              <div className="flex items-center gap-2">
                <Link2 className="w-4 h-4 text-[var(--color-primary,#00A0FF)] shrink-0" />
                <span className="text-xs sm:text-sm font-bold text-[var(--color-title,#0E284D)]">
                  {isRtl ? 'نقل مع اختصار ذكي (NTFS Junction)' : 'Smart Link (Auto NTFS Junction)'}
                </span>
              </div>
              <Badge variant="success" className="text-[10px]">
                {isRtl ? 'آمن لمعظم البرامج' : 'Safe for Hardcoded Paths'}
              </Badge>
            </div>
            <p className="text-[11px] text-[var(--color-muted,#475E7A)] leading-relaxed">
              {isRtl
                ? 'يوفر مساحة القرص فوراً: ينقل الملفات للقرص الجديد ويترك رابطاً خفياً في المسار القديم حتى تشتغل الاختصارات والبرنامج كأن شيئاً لم يتغير.'
                : 'Frees drive space immediately: moves files to the new drive and leaves a transparent NTFS Junction at the old path so shortcuts & apps keep working.'}
            </p>
          </button>

          <button
            type="button"
            onClick={() => setStrategy('remap')}
            className={`text-start rounded-xl border p-3.5 transition-all space-y-1.5 ${
              strategy === 'remap'
                ? 'border-[var(--color-primary,#00A0FF)] bg-[#00A0FF]/10 ring-2 ring-[#00A0FF]/20'
                : 'border-[var(--surface-border,#DDE7F3)] hover:border-[var(--color-primary,#00A0FF)]/50'
            }`}
          >
            <div className="flex items-center justify-between gap-2">
              <div className="flex items-center gap-2">
                <ArrowRightLeft className="w-4 h-4 text-[var(--color-primary,#00A0FF)] shrink-0" />
                <span className="text-xs sm:text-sm font-bold text-[var(--color-title,#0E284D)]">
                  {isRtl ? 'نقل مباشر وتحديث العناوين (Registry وENV)' : 'Direct Move + Remap Registry & ENV'}
                </span>
              </div>
              <Badge variant="primary" className="text-[10px]">
                {isRtl ? 'نقل نظيف' : 'Clean Remap'}
              </Badge>
            </div>
            <p className="text-[11px] text-[var(--color-muted,#475E7A)] leading-relaxed">
              {isRtl
                ? 'ينقل المجلد بدون ترك رابط قديم، ويقوم بتحديث مسارات الإعدادات ومتغيرات البيئة الرسمية ليشير النظام للقرص الجديد مباشرة.'
                : 'Moves the directory cleanly without a junction and updates the listed Windows Registry keys & Environment Variables to point straight to the new path.'}
            </p>
          </button>
        </div>

        {/* Editable Registry Keys & ENV Vars */}
        <div className="grid grid-cols-1 lg:grid-cols-2 gap-4 pt-2 border-t border-[var(--surface-border,#DDE7F3)]">
          {/* Registry Keys */}
          <div className="space-y-2 min-w-0">
            <label className="flex items-center gap-1.5 text-xs font-bold text-[var(--color-title,#0E284D)]">
              <KeyRound className="w-3.5 h-3.5 text-[var(--color-primary,#00A0FF)]" />
              <span>
                {isRtl
                  ? `مفاتيح الريجستري للتحديث (${registryKeys.length})`
                  : `Registry Keys to Remap (${registryKeys.length})`}
              </span>
            </label>
            <div className="flex gap-2">
              <Input
                value={newRegKey}
                onChange={(e) => setNewRegKey(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === 'Enter') {
                    e.preventDefault();
                    handleAddRegistryKey();
                  }
                }}
                placeholder="HKCU\Software\AppName"
                className="font-mono text-xs"
              />
              <Button variant="outline" size="md" onClick={handleAddRegistryKey} className="h-10">
                <Plus className="w-4 h-4" />
              </Button>
            </div>
            {registryKeys.length > 0 && (
              <div className="space-y-1.5 max-h-32 overflow-y-auto">
                {registryKeys.map((key) => (
                  <div
                    key={key}
                    className="flex items-center justify-between gap-2 px-2.5 py-1.5 rounded-lg border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/50 dark:bg-slate-900/50 text-[11px] font-mono"
                  >
                    <span className="truncate selectable-text">{key}</span>
                    <button
                      type="button"
                      onClick={() =>
                        setRegistryKeys(registryKeys.filter((item) => item !== key))
                      }
                      className="text-rose-500 hover:bg-rose-500/10 p-1 rounded shrink-0"
                      aria-label="Remove registry key"
                    >
                      <Trash2 className="w-3.5 h-3.5" />
                    </button>
                  </div>
                ))}
              </div>
            )}
          </div>

          {/* ENV Var Names */}
          <div className="space-y-2 min-w-0">
            <label className="flex items-center gap-1.5 text-xs font-bold text-[var(--color-title,#0E284D)]">
              <Terminal className="w-3.5 h-3.5 text-[var(--color-primary,#00A0FF)]" />
              <span>
                {isRtl
                  ? `متغيرات البيئة للتحديث (${envVarNames.length})`
                  : `Environment Variables to Update (${envVarNames.length})`}
              </span>
            </label>
            <div className="flex gap-2">
              <Input
                value={newEnvVar}
                onChange={(e) => setNewEnvVar(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === 'Enter') {
                    e.preventDefault();
                    handleAddEnvVar();
                  }
                }}
                placeholder="PUB_CACHE / CARGO_HOME"
                className="font-mono text-xs"
              />
              <Button variant="outline" size="md" onClick={handleAddEnvVar} className="h-10">
                <Plus className="w-4 h-4" />
              </Button>
            </div>
            {envVarNames.length > 0 && (
              <div className="flex flex-wrap gap-1.5">
                {envVarNames.map((env) => (
                  <Badge key={env} variant="primary" className="gap-1.5 font-mono text-[11px]">
                    <span>{env}</span>
                    <button
                      type="button"
                      onClick={() =>
                        setEnvVarNames(envVarNames.filter((item) => item !== env))
                      }
                      className="hover:text-rose-500"
                      aria-label={`Remove ${env}`}
                    >
                      <X className="w-3 h-3" />
                    </button>
                  </Badge>
                ))}
              </div>
            )}
          </div>
        </div>
      </Card>

      {/* Step 3: Running Process Guard & Execute */}
      <Card className="p-4 sm:p-5 space-y-4">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex items-center gap-2 min-w-0">
            {lockingProcesses.length > 0 ? (
              <ShieldAlert className="w-5 h-5 text-rose-500 shrink-0" />
            ) : hasCheckedLocks ? (
              <ShieldCheck className="w-5 h-5 text-emerald-500 shrink-0" />
            ) : (
              <Cpu className="w-5 h-5 text-[var(--color-primary,#00A0FF)] shrink-0" />
            )}
            <div className="min-w-0">
              <h3 className="text-sm font-bold text-[var(--color-title,#0E284D)]">
                {isRtl ? '3. حارس العمليات النشطة والتنفيذ' : '3. Running Process Guard & Execute'}
              </h3>
              <p className="text-xs text-[var(--color-muted,#475E7A)]">
                {isRtl
                  ? 'افحص ما إذا كانت هناك عمليات تقفل المجلد المصدر قبل بدء النقل.'
                  : 'Check whether active Windows processes are locking the source path before moving.'}
              </p>
            </div>
          </div>

          <div className="flex flex-wrap items-center gap-2">
            <Button
              variant="outline"
              size="sm"
              disabled={!sourcePath.trim() || checkLocksMutation.isPending}
              loading={checkLocksMutation.isPending}
              onClick={() => checkLocksMutation.mutate(sourcePath.trim())}
            >
              <ShieldCheck className="w-4 h-4" />
              <span>{isRtl ? 'فحص العمليات المقفلة' : 'Check Locking Processes'}</span>
            </Button>

            <Button
              variant="primary"
              size="md"
              disabled={!canExecuteMove}
              loading={isMoveJobRunning}
              onClick={() => moveMutation.mutate()}
            >
              {!isMoveJobRunning && <Play className="w-4 h-4" />}
              <span>{isRtl ? 'بدء النقل الآن' : 'Execute Drive Move'}</span>
            </Button>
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
                    ? 'يتطلب النقل صلاحيات المسؤول (UAC)'
                    : 'Administrator Privileges Required (UAC)'}
                </p>
                <p className="text-[11px] text-amber-700 dark:text-amber-300 mt-0.5 leading-relaxed">
                  {isRtl
                    ? 'المسار المصدر/الهدف يقع ضمن Program Files أو النظام، أو يتضمن مفاتيح HKLM. يُنصح بإعادة التشغيل كمسؤول لتفادي فشل الصلاحيات.'
                    : 'Source/target paths touch Program Files or System folders, or include HKLM keys. Restart as Administrator to avoid permission errors.'}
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

        {/* Locking Processes Alert List */}
        {lockingProcesses.length > 0 && (
          <div className="rounded-xl border border-rose-500/35 bg-rose-500/10 p-3.5 space-y-3">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <p className="text-xs font-bold text-rose-600 dark:text-rose-400">
                {isRtl
                  ? `تم رصد ${lockingProcesses.length} عملية تقفل المجلد المصدر:`
                  : `${lockingProcesses.length} locking process(es) detected:`}
              </p>
              <Button
                variant="danger"
                size="sm"
                loading={terminateMutation.isPending}
                onClick={() =>
                  terminateMutation.mutate(lockingProcesses.map((p) => p.pid))
                }
              >
                <Skull className="w-3.5 h-3.5" />
                <span>{isRtl ? 'إنهاء العمليات المقفلة' : 'Terminate Locking Processes'}</span>
              </Button>
            </div>

            <div className="space-y-1.5">
              {lockingProcesses.map((proc) => (
                <div
                  key={proc.pid}
                  className="flex flex-wrap items-center justify-between gap-2 rounded-lg bg-[var(--surface-card,#FFFFFF)]/80 dark:bg-slate-900/70 border border-rose-500/20 px-3 py-2 text-xs"
                >
                  <div className="min-w-0 flex-1">
                    <span className="font-bold text-[var(--color-title,#0E284D)]">
                      {proc.name}
                    </span>{' '}
                    <span className="text-[var(--color-muted,#475E7A)] font-mono">
                      (PID {proc.pid})
                    </span>
                    <p className="text-[11px] text-[var(--color-muted,#475E7A)] truncate selectable-text">
                      {proc.exePath}
                    </p>
                  </div>
                  <Button
                    variant="outline"
                    size="sm"
                    onClick={() => terminateMutation.mutate([proc.pid])}
                    loading={terminateMutation.isPending}
                    className="h-7 text-[11px] border-rose-500/30 text-rose-600 dark:text-rose-400"
                  >
                    {isRtl ? 'إنهاء' : 'Kill'}
                  </Button>
                </div>
              ))}
            </div>
          </div>
        )}

        {/* Live Progress */}
        {isMoveJobRunning && (
          <div className="rounded-xl border border-[#00A0FF]/30 bg-[#00A0FF]/8 p-3.5 space-y-2">
            <ProgressBar
              value={activeJob?.jobType === 'move' ? activeJob.percent : 35}
              label={
                activeJob?.jobType === 'move'
                  ? activeJob.currentItem || activeJob.stage
                  : isRtl
                    ? 'جاري نقل الملفات وتحديث الروابط...'
                    : 'Moving files and applying links...'
              }
              animated
            />
            {activeJob?.jobType === 'move' && (
              <div className="flex flex-wrap items-center justify-between gap-2 text-[11px] text-[var(--color-muted,#475E7A)] tabular-nums">
                <BidiRatio
                  processed={activeJob.processedBytes}
                  total={activeJob.totalBytes}
                  lang={isRtl}
                />
                <BidiSpeed mbps={activeJob.speedMbps} lang={isRtl} />
              </div>
            )}
          </div>
        )}

        {/* Completion / Rollback Report */}
        {moveResult && (
          <div
            className={`rounded-xl border p-4 space-y-3 ${
              moveResult.success
                ? 'border-emerald-500/35 bg-emerald-500/10'
                : 'border-rose-500/35 bg-rose-500/10'
            }`}
          >
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div className="flex items-center gap-2">
                {moveResult.success ? (
                  <CheckCircle2 className="w-5 h-5 text-emerald-500 shrink-0" />
                ) : moveResult.rolledBack ? (
                  <RotateCcw className="w-5 h-5 text-amber-500 shrink-0" />
                ) : (
                  <XCircle className="w-5 h-5 text-rose-500 shrink-0" />
                )}
                <h4 className="text-sm font-bold text-[var(--color-title,#0E284D)]">
                  {moveResult.success
                    ? isRtl
                      ? 'تقرير نجاح النقل'
                      : 'Move Completion Report'
                    : moveResult.rolledBack
                      ? isRtl
                        ? 'فشل النقل — تم التراجع التلقائي بأمان'
                        : 'Move Failed — Automatic Rollback Completed'
                      : isRtl
                        ? 'تعذر إتمام النقل'
                        : 'Move Failed'}
                </h4>
              </div>
              <Badge variant={moveResult.success ? 'success' : 'danger'}>
                {moveResult.strategy === 'junction' ? 'NTFS Junction' : 'Registry/ENV Remap'}
              </Badge>
            </div>

            <div className="grid grid-cols-1 sm:grid-cols-3 gap-2 text-xs">
              <div className="rounded-lg bg-[var(--surface-card,#FFFFFF)]/70 dark:bg-slate-900/60 p-2.5 border border-[var(--surface-border,#DDE7F3)]">
                <span className="text-[11px] text-[var(--color-muted,#475E7A)] block">
                  {isRtl ? 'البيانات المنقولة' : 'Bytes Moved'}
                </span>
                <span className="font-bold tabular-nums">
                  <BidiBytes bytes={moveResult.movedBytes} lang={language} />
                </span>
              </div>
              <div className="rounded-lg bg-[var(--surface-card,#FFFFFF)]/70 dark:bg-slate-900/60 p-2.5 border border-[var(--surface-border,#DDE7F3)]">
                <span className="text-[11px] text-[var(--color-muted,#475E7A)] block">
                  {isRtl ? 'عدد الملفات' : 'Files Moved'}
                </span>
                <span className="font-bold tabular-nums">
                  <BidiValue>{moveResult.filesMoved}</BidiValue>
                </span>
              </div>
              <div className="rounded-lg bg-[var(--surface-card,#FFFFFF)]/70 dark:bg-slate-900/60 p-2.5 border border-[var(--surface-border,#DDE7F3)]">
                <span className="text-[11px] text-[var(--color-muted,#475E7A)] block">
                  {isRtl ? 'المدة الزمنية' : 'Duration'}
                </span>
                <span className="font-bold tabular-nums">
                  <BidiDuration ms={moveResult.durationMs} decimalUnderMinute lang={language} />
                </span>
              </div>
            </div>

            {!moveResult.success && isAdminRequiredError(moveResult.error) && (
              <div className="rounded-xl border border-amber-500/35 bg-amber-500/10 p-3 flex flex-col sm:flex-row sm:items-center justify-between gap-3">
                <p className="text-xs text-amber-800 dark:text-amber-200 leading-relaxed">
                  {isRtl
                    ? 'فشل النقل بسبب نقص صلاحيات المسؤول (UAC) عند الوصول إلى Program Files أو إنشاء وصلة NTFS Junction أو تعديل الريجستري. أعد التشغيل كمسؤول ثم حاول مجدداً.'
                    : 'Move failed due to missing Administrator privileges (UAC) when accessing Program Files, creating NTFS Junction, or updating HKLM registry. Restart as Administrator and retry.'}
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

            {moveResult.error && (
              isAdminRequiredError(moveResult.error) ? (
                <details className="text-xs">
                  <summary className="cursor-pointer font-semibold text-rose-700 dark:text-rose-300 inline-flex items-center gap-1 select-none">
                    <ChevronDown className="w-3.5 h-3.5" />
                    <span>{isRtl ? 'عرض التفاصيل التقنية للخطأ' : 'Show technical error details'}</span>
                  </summary>
                  <pre className="mt-2 p-2.5 rounded-lg bg-slate-950/10 dark:bg-slate-950/40 font-mono text-[11px] whitespace-pre-wrap break-words text-rose-700 dark:text-rose-300 selectable-text">
                    {moveResult.error}
                  </pre>
                </details>
              ) : (
                <p className="text-xs text-rose-600 dark:text-rose-400 break-words">
                  {moveResult.error}
                </p>
              )
            )}

            {moveResult.success && (
              <div className="flex flex-wrap items-center justify-between gap-2 pt-1">
                <span className="text-[11px] font-mono text-[var(--color-muted,#475E7A)] truncate max-w-full">
                  {moveResult.sourcePath} → {moveResult.targetPath}
                </span>
                <Button
                  variant="outline"
                  size="sm"
                  onClick={() =>
                    void cloneboxApi.openInExplorer({ path: moveResult.targetPath })
                  }
                >
                  <HardDrive className="w-3.5 h-3.5" />
                  <span>{isRtl ? 'فتح الوجهة في المستكشف' : 'Open Target in Explorer'}</span>
                </Button>
              </div>
            )}
          </div>
        )}
      </Card>
    </div>
  );
};
