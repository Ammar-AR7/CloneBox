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

  // Multi-Move Queue state (allows moving multiple apps & dev stacks with individual target paths)
  interface MoveQueueItem {
    key: string;
    kind: 'app' | 'stack';
    id: string;
    label: string;
    sourcePath: string;
    targetPath: string;
    sizeBytes: number;
    iconBase64?: string;
    iconKey?: string;
    strategy: MoveStrategy;
    registryKeys: string[];
    envVarNames: string[];
    status: 'pending' | 'moving' | 'done' | 'failed' | 'cancelled';
    error?: string;
  }
  const [moveQueue, setMoveQueue] = useState<MoveQueueItem[]>([]);
  const [isRunningQueue, setIsRunningQueue] = useState(false);
  const queueCancelRef = useRef(false);

  const isSharedVendorDirPath = (raw: string): boolean => {
    const norm = raw.trim().replace(/\//g, '\\').replace(/\\+$/, '').toLowerCase();
    const parts = norm.split('\\').filter(Boolean);
    const segs = parts[0]?.endsWith(':') ? parts.slice(1) : parts;
    if (segs.length === 2 && ['program files', 'program files (x86)', 'programdata'].includes(segs[0])) {
      return [
        'adobe',
        'google',
        'microsoft',
        'microsoft office',
        'common files',
        'autodesk',
        'jetbrains',
        'nvidia corporation',
        'amd',
        'intel',
        'oracle',
        'dotnet',
        'java',
        'mozilla',
        'windowsapps',
      ].includes(segs[1]);
    }
    const last = segs[segs.length - 1];
    return last === 'steamapps' || (last === 'common' && segs[segs.length - 2] === 'steamapps');
  };

  const suggestTargetForSource = (src: string, preferredLabel?: string): string => {
    const srcDrive = extractDriveLetter(src);
    const otherDrive =
      drives.find((d) => !d.letter.toUpperCase().startsWith(srcDrive)) ?? drives[0];
    if (!otherDrive) return '';
    return normalizeTargetSuggestion(src, otherDrive.letter, preferredLabel);
  };

  const toggleAppInQueue = async (app: InstalledApp) => {
    const key = app.installLocation.trim().toLowerCase();
    if (!key) return;
    const exists = moveQueue.some((item) => item.key === key);
    if (exists) {
      setMoveQueue((prev) => prev.filter((item) => item.key !== key));
      return;
    }
    const baseReg = app.registryKey ? [app.registryKey] : [];
    const newItem: MoveQueueItem = {
      key,
      kind: 'app',
      id: app.id,
      label: app.name,
      sourcePath: app.installLocation,
      targetPath: suggestTargetForSource(app.installLocation, app.name),
      sizeBytes: app.estimatedSizeBytes || 0,
      iconBase64: app.iconBase64,
      strategy,
      registryKeys: baseReg,
      envVarNames: [],
      status: 'pending',
    };
    setMoveQueue((prev) => [...prev, newItem]);
    try {
      const footprints = await cloneboxApi.inspectAppFootprint({ appIds: [app.id] });
      const fp = footprints.find((item) => item.appId === app.id) ?? footprints[0];
      if (fp && fp.appId === app.id) {
        const regList = Array.from(
          new Set([
            ...baseReg,
            ...fp.registryKeys.map((r) => `${r.hive}\\${r.keyPath}`),
          ])
        );
        const envList = Array.from(new Set(fp.envVars.map((e) => e.name)));
        setMoveQueue((prev) =>
          prev.map((it) =>
            it.key === key
              ? {
                  ...it,
                  registryKeys: regList,
                  envVarNames: envList,
                  sizeBytes: fp.runtimeSizeBytes > 0 ? fp.runtimeSizeBytes : it.sizeBytes,
                }
              : it
          )
        );
      }
    } catch {
      // Non-fatal
    }
  };

  const toggleStackInQueue = (stack: DevStack, dir: HeavyDirInfo) => {
    const key = dir.path.trim().toLowerCase();
    if (!key) return;
    const exists = moveQueue.some((item) => item.key === key);
    if (exists) {
      setMoveQueue((prev) => prev.filter((item) => item.key !== key));
      return;
    }
    const envs = new Set<string>();
    if (dir.envVarName) envs.add(dir.envVarName);
    stack.envVars.forEach((e) => envs.add(e.name));
    const itemStrategy: MoveStrategy =
      dir.safety === 'relocatable_with_remap' ? 'remap' : 'junction';
    setMoveQueue((prev) => [
      ...prev,
      {
        key,
        kind: 'stack',
        id: stack.id,
        label: `${stack.name} • ${dir.label}`,
        sourcePath: dir.path,
        targetPath: suggestTargetForSource(dir.path, `${stack.name} - ${dir.label}`),
        sizeBytes: dir.sizeBytes || 0,
        iconKey: stack.iconKey || stack.recipeId,
        strategy: itemStrategy,
        registryKeys: [],
        envVarNames: Array.from(envs),
        status: 'pending',
      },
    ]);
  };

  const updateQueueItemTarget = (key: string, nextTarget: string) => {
    setMoveQueue((prev) =>
      prev.map((it) => (it.key === key ? { ...it, targetPath: nextTarget } : it))
    );
  };

  const browseQueueItemTarget = async (key: string) => {
    try {
      const selected = await open({
        directory: true,
        multiple: false,
        title: isRtl ? 'اختر المجلد الهدف لهذا العنصر' : 'Select Target Folder for Item',
      });
      if (typeof selected === 'string' && selected.trim()) {
        updateQueueItemTarget(key, selected);
      }
    } catch {
      // User cancelled
    }
  };

  const applyDriveToAllQueueItems = (driveLetter: string) => {
    setMoveQueue((prev) =>
      prev.map((it) =>
        it.status === 'done'
          ? it
          : {
              ...it,
              targetPath: normalizeTargetSuggestion(it.sourcePath, driveLetter, it.label),
            }
      )
    );
  };

  const handleRunMoveQueue = async () => {
    const pending = moveQueue.filter(
      (it) => it.status === 'pending' || it.status === 'failed' || it.status === 'cancelled'
    );
    if (pending.length === 0 || isRunningQueue) return;

    // Upfront UAC guard — avoid wasting disk I/O copying Program Files/HKLM apps without Admin
    if (!isAdmin) {
      const adminBlocked = pending.filter((it) =>
        pathRequiresAdmin([it.sourcePath, it.targetPath], it.registryKeys)
      );
      if (adminBlocked.length > 0) {
        addToast({
          title: isRtl
            ? 'يتطلب النقل صلاحيات المسؤول (UAC)'
            : 'Administrator Privileges Required (UAC)',
          description: isRtl
            ? `العناصر التالية (${adminBlocked.map((a) => a.label).join('، ')}) تقع داخل Program Files أو النظام. أعد تشغيل CloneBox كمسؤول أولاً قبل النقل.`
            : `These item(s) (${adminBlocked.map((a) => a.label).join(', ')}) reside in Program Files or protected system folders. Restart CloneBox as Administrator first.`,
          variant: 'warning',
        });
        return;
      }
    }

    // Detect duplicate/nested target paths inside the batch queue before touching disk.
    const seenTargets = new Set<string>();
    for (const item of pending) {
      const dstNorm = item.targetPath.trim().replace(/\//g, '\\').replace(/\\+$/, '').toLowerCase();
      if (!dstNorm) {
        addToast({
          title: isRtl ? 'مسار هدف ناقص' : 'Missing Target Path',
          description: isRtl
            ? `يرجى تحديد المسار الهدف لـ ${item.label}`
            : `Please set a target path for ${item.label}.`,
          variant: 'warning',
        });
        return;
      }
      if (seenTargets.has(dstNorm)) {
        addToast({
          title: isRtl ? 'تعارض في المسارات الهدف' : 'Duplicate Target Path',
          description: isRtl
            ? `أكثر من عنصر يشير إلى نفس المجلد الهدف: ${item.targetPath}`
            : `Multiple items share the same target folder: ${item.targetPath}`,
          variant: 'danger',
        });
        return;
      }
      seenTargets.add(dstNorm);
    }

    // Pre-flight locking process check across ALL queued paths before starting any move.
    try {
      const allLocks = await cloneboxApi.checkLockingProcesses({
        paths: pending.map((it) => it.sourcePath.trim()),
      });
      if (allLocks.length > 0) {
        setLockingProcesses(allLocks);
        setHasCheckedLocks(true);
        addToast({
          title: isRtl ? 'توجد عمليات قيد التشغيل' : 'Running Processes Detected',
          description: isRtl
            ? `تم رصد ${allLocks.length} عملية تقفل أحد العناصر المحددة. أغلقها قبل بدء النقل المتعدد.`
            : `${allLocks.length} process(es) are locking queued item(s). Close them before starting batch move.`,
          variant: 'warning',
        });
        return;
      }
    } catch {
      // Non-fatal: each move still validates locks individually in Rust
    }

    queueCancelRef.current = false;
    setIsRunningQueue(true);
    let okCount = 0;
    let failCount = 0;
    let cancelledCount = 0;
    for (const item of pending) {
      if (queueCancelRef.current) {
        cancelledCount += 1;
        setMoveQueue((prev) =>
          prev.map((it) => (it.key === item.key ? { ...it, status: 'cancelled' } : it))
        );
        continue;
      }
      const cleanDst = item.targetPath.trim();
      setMoveQueue((prev) =>
        prev.map((it) => (it.key === item.key ? { ...it, status: 'moving', error: undefined } : it))
      );
      try {
        const res = await cloneboxApi.moveLocalApp({
          config: {
            appId: item.id,
            sourcePath: item.sourcePath.trim(),
            targetPath: cleanDst,
            strategy: item.strategy,
            registryKeys: item.registryKeys,
            envVarNames: item.envVarNames,
          },
        });
        if (res.success) {
          okCount += 1;
          setMoveQueue((prev) =>
            prev.map((it) => (it.key === item.key ? { ...it, status: 'done' } : it))
          );
        } else {
          failCount += 1;
          setMoveQueue((prev) =>
            prev.map((it) =>
              it.key === item.key
                ? { ...it, status: 'failed', error: res.error || (isRtl ? 'فشل النقل' : 'Move failed') }
                : it
            )
          );
        }
      } catch (err) {
        const msg = err instanceof Error ? err.message : String(err);
        if (msg.toLowerCase().includes('cancel')) {
          cancelledCount += 1;
          setMoveQueue((prev) =>
            prev.map((it) => (it.key === item.key ? { ...it, status: 'cancelled', error: undefined } : it))
          );
        } else {
          failCount += 1;
          setMoveQueue((prev) =>
            prev.map((it) =>
              it.key === item.key ? { ...it, status: 'failed', error: msg } : it
            )
          );
        }
      }
    }
    setIsRunningQueue(false);
    void queryClient.invalidateQueries({ queryKey: ['system-drives'] });
    addToast({
      title:
        cancelledCount > 0
          ? isRtl
            ? 'تم إلغاء النقل المتعدد'
            : 'Batch Move Cancelled'
          : isRtl
            ? 'اكتمل النقل المتعدد'
            : 'Batch Move Finished',
      description: isRtl
        ? `نجح: ${okCount} • فشل: ${failCount}${cancelledCount > 0 ? ` • ملغى: ${cancelledCount}` : ''}`
        : `Succeeded: ${okCount} • Failed: ${failCount}${cancelledCount > 0 ? ` • Cancelled: ${cancelledCount}` : ''}`,
      variant: failCount === 0 && cancelledCount === 0 ? 'success' : okCount > 0 ? 'warning' : 'danger',
    });
  };

  const handleCancelActiveMove = async () => {
    queueCancelRef.current = true;
    const jobId = activeJob?.jobType === 'move' ? activeJob.jobId : null;
    if (jobId && typeof cloneboxApi.cancelJob === 'function') {
      try {
        await cloneboxApi.cancelJob({ jobId });
      } catch {
        // Ignore if job already ended
      }
    }
  };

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
      setTargetPath(normalizeTargetSuggestion(app.installLocation, otherDrive.letter, app.name));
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
      setTargetPath(
        normalizeTargetSuggestion(dir.path, otherDrive.letter, `${stack.name} - ${dir.label}`)
      );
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
    mutationFn: async (pathsToCheck: string[]) => {
      const seq = ++lockCheckSeqRef.current;
      const procs = await cloneboxApi.checkLockingProcesses({ paths: pathsToCheck });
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
      if (lockCheckPaths.length > 0) {
        const seq = ++lockCheckSeqRef.current;
        const remaining = await cloneboxApi.checkLockingProcesses({
          paths: lockCheckPaths,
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

  const pendingQueueItems = useMemo(
    () =>
      moveQueue.filter(
        (it) => it.status === 'pending' || it.status === 'failed' || it.status === 'cancelled'
      ),
    [moveQueue]
  );
  const hasQueuedItems = pendingQueueItems.length > 0;
  const lockCheckPaths = useMemo(() => {
    const set = new Set<string>();
    for (const it of pendingQueueItems) {
      if (it.sourcePath.trim()) set.add(it.sourcePath.trim());
    }
    if (sourcePath.trim()) set.add(sourcePath.trim());
    return Array.from(set);
  }, [pendingQueueItems, sourcePath]);

  const requiresAdmin = useMemo(() => {
    const allPaths = [
      sourcePath,
      targetPath,
      ...pendingQueueItems.flatMap((it) => [it.sourcePath, it.targetPath]),
    ];
    const allRegs = [
      ...registryKeys,
      ...pendingQueueItems.flatMap((it) => it.registryKeys),
    ];
    return pathRequiresAdmin(allPaths, allRegs);
  }, [sourcePath, targetPath, registryKeys, pendingQueueItems]);

  const canExecuteMove =
    Boolean(sourcePath.trim()) &&
    Boolean(targetPath.trim()) &&
    !pathConflictError &&
    !insufficientSpace &&
    lockingProcesses.length === 0 &&
    !moveMutation.isPending;

  const isMoveJobRunning =
    moveMutation.isPending ||
    isRunningQueue ||
    (activeJob?.jobType === 'move' && !activeJob.done && !activeJob.cancelled);

  const canRunBottomAction = hasQueuedItems
    ? !isRunningQueue && !isMoveJobRunning
    : canExecuteMove && !isMoveJobRunning;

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
                      const isProtectedApp = Boolean(app.protection?.protected);
                      return (
                        <button
                          key={app.id}
                          type="button"
                          onClick={() => void handleSelectApp(app)}
                          className={`text-start rounded-xl border p-2.5 transition-all flex items-center justify-between gap-2 min-w-0 ${
                            active
                              ? 'border-[var(--color-primary,#00A0FF)] bg-[#00A0FF]/10'
                              : isProtectedApp
                                ? 'border-amber-500/35 bg-amber-500/5'
                                : 'border-[var(--surface-border,#DDE7F3)] hover:border-[var(--color-primary,#00A0FF)]/50 bg-[var(--background,#F3F7FC)]/40 dark:bg-slate-900/40'
                          }`}
                        >
                          <div className="flex items-center gap-2.5 min-w-0 flex-1">
                            <AppIconBadge iconBase64={app.iconBase64} name={app.name} />
                            <div className="min-w-0 flex-1">
                              <div className="flex items-center gap-1.5 min-w-0">
                                <p className="text-xs font-bold text-[var(--color-title,#0E284D)] truncate">
                                  {app.name}
                                </p>
                                {isProtectedApp && (
                                  <Badge variant="warning" className="text-[9px] shrink-0">
                                    {isRtl ? 'محمي' : 'Protected'}
                                  </Badge>
                                )}
                              </div>
                              <p className="text-[11px] text-[var(--color-muted,#475E7A)] truncate selectable-text">
                                {app.installLocation}
                              </p>
                            </div>
                          </div>
                          <Badge variant="neutral" className="text-[10px] shrink-0 tabular-nums">
                            <BidiBytes bytes={app.estimatedSizeBytes} lang={language} />
                          </Badge>
                          <span
                            role="checkbox"
                            aria-disabled={isProtectedApp}
                            aria-checked={moveQueue.some(
                              (q) => q.key === app.installLocation.trim().toLowerCase()
                            )}
                            title={
                              isProtectedApp
                                ? isRtl
                                  ? 'برنامج نظام محمي — لا يُنصح بنقله'
                                  : 'Protected system app — moving is blocked'
                                : isRtl
                                  ? 'إضافة/إزالة من النقل المتعدد'
                                  : 'Toggle in batch queue'
                            }
                            onClick={(e) => {
                              e.stopPropagation();
                              if (isProtectedApp) {
                                addToast({
                                  title: isRtl ? 'برنامج محمي' : 'Protected App',
                                  description: isRtl
                                    ? 'لا يمكن إضافة برامج النظام أو التعريفات إلى قائمة النقل.'
                                    : 'System apps and drivers cannot be added to batch move.',
                                  variant: 'warning',
                                });
                                return;
                              }
                              void toggleAppInQueue(app);
                            }}
                            className={`w-6 h-6 rounded-lg border flex items-center justify-center shrink-0 transition-colors ${
                              isProtectedApp
                                ? 'opacity-40 cursor-not-allowed border-amber-500/40 text-amber-600'
                                : moveQueue.some(
                                    (q) => q.key === app.installLocation.trim().toLowerCase()
                                  )
                                  ? 'bg-[var(--color-primary,#00A0FF)] border-[var(--color-primary,#00A0FF)] text-white'
                                  : 'border-[var(--surface-border,#DDE7F3)] text-[var(--color-muted,#475E7A)] hover:border-[var(--color-primary,#00A0FF)]'
                            }`}
                          >
                            {isProtectedApp ? (
                              <ShieldAlert className="w-3.5 h-3.5" />
                            ) : moveQueue.some(
                                (q) => q.key === app.installLocation.trim().toLowerCase()
                              ) ? (
                              <CheckCircle2 className="w-3.5 h-3.5" />
                            ) : (
                              <Plus className="w-3.5 h-3.5" />
                            )}
                          </span>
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
                            <span
                              role="checkbox"
                              aria-checked={moveQueue.some(
                                (q) => q.key === dir.path.trim().toLowerCase()
                              )}
                              title={isRtl ? 'إضافة/إزالة من النقل المتعدد' : 'Toggle in batch queue'}
                              onClick={(e) => {
                                e.stopPropagation();
                                toggleStackInQueue(stack, dir);
                              }}
                              className={`w-6 h-6 rounded-lg border flex items-center justify-center shrink-0 transition-colors ${
                                moveQueue.some((q) => q.key === dir.path.trim().toLowerCase())
                                  ? 'bg-[var(--color-primary,#00A0FF)] border-[var(--color-primary,#00A0FF)] text-white'
                                  : 'border-[var(--surface-border,#DDE7F3)] text-[var(--color-muted,#475E7A)] hover:border-[var(--color-primary,#00A0FF)]'
                              }`}
                            >
                              {moveQueue.some((q) => q.key === dir.path.trim().toLowerCase()) ? (
                                <CheckCircle2 className="w-3.5 h-3.5" />
                              ) : (
                                <Plus className="w-3.5 h-3.5" />
                              )}
                            </span>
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

        {/* Multi-Move Queue Panel (each item has its own editable target path) */}
        {moveQueue.length > 0 && (
          <div className="rounded-2xl border border-[var(--color-primary,#00A0FF)]/35 bg-[#00A0FF]/[0.04] p-3.5 space-y-3">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div className="flex items-center gap-2">
                <Layers className="w-4 h-4 text-[var(--color-primary,#00A0FF)]" />
                <span className="text-xs sm:text-sm font-extrabold text-[var(--color-title,#0E284D)]">
                  {isRtl
                    ? `قائمة النقل المتعدد (${moveQueue.length})`
                    : `Batch Move Queue (${moveQueue.length})`}
                </span>
                <Badge variant="primary" className="text-[10px] tabular-nums">
                  <BidiBytes
                    bytes={moveQueue.reduce((sum, it) => sum + (it.sizeBytes || 0), 0)}
                    lang={language}
                  />
                </Badge>
              </div>
              <div className="flex flex-wrap items-center gap-1.5">
                {drives.map((d) => (
                  <button
                    key={d.letter}
                    type="button"
                    onClick={() => applyDriveToAllQueueItems(d.letter)}
                    className="px-2 py-0.5 rounded-lg text-[10.5px] font-bold border border-[var(--surface-border,#DDE7F3)] bg-[var(--surface-card,#FFFFFF)] text-[var(--color-title,#0E284D)] hover:border-[var(--color-primary,#00A0FF)]"
                    title={isRtl ? `تطبيق ${d.letter} على الكل` : `Apply ${d.letter} to all`}
                  >
                    {isRtl ? `الكل → ${d.letter}` : `All → ${d.letter}`}
                  </button>
                ))}
                <Button
                  variant="ghost"
                  size="sm"
                  onClick={() => setMoveQueue([])}
                  disabled={isRunningQueue}
                  className="h-7 px-2 text-[11px]"
                >
                  <Trash2 className="w-3.5 h-3.5" />
                  <span>{isRtl ? 'مسح' : 'Clear'}</span>
                </Button>
                <Button
                  variant="primary"
                  size="sm"
                  loading={isRunningQueue}
                  disabled={
                    isRunningQueue ||
                    !moveQueue.some((it) => it.status === 'pending' || it.status === 'failed')
                  }
                  onClick={() => void handleRunMoveQueue()}
                  className="h-8 px-3 text-xs"
                >
                  <Play className="w-3.5 h-3.5" />
                  <span>
                    {isRtl
                      ? `نقل الكل (${moveQueue.filter((it) => it.status !== 'done').length})`
                      : `Move All (${moveQueue.filter((it) => it.status !== 'done').length})`}
                  </span>
                </Button>
              </div>
            </div>

            <div className="space-y-2 max-h-72 overflow-y-auto pe-1">
              {moveQueue.map((item) => (
                <div
                  key={item.key}
                  className="rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--surface-card,#FFFFFF)] p-2.5 space-y-2"
                >
                  <div className="flex items-center justify-between gap-2">
                    <div className="flex items-center gap-2 min-w-0 flex-1">
                      {item.kind === 'app' ? (
                        <AppIconBadge iconBase64={item.iconBase64} name={item.label} />
                      ) : (
                        <div className="w-8 h-8 rounded-lg border border-[var(--surface-border,#DDE7F3)] bg-[var(--surface-card,#FFFFFF)] flex items-center justify-center p-1 shrink-0">
                          <DevStackIcon iconKey={item.iconKey || ''} className="w-5 h-5" />
                        </div>
                      )}
                      <div className="min-w-0 flex-1">
                        <p className="text-xs font-bold text-[var(--color-title,#0E284D)] truncate">
                          {item.label}
                        </p>
                        <p
                          dir="ltr"
                          className="text-[10.5px] font-mono text-[var(--color-muted,#475E7A)] truncate text-start"
                        >
                          {item.sourcePath}
                        </p>
                      </div>
                    </div>
                    <div className="flex items-center gap-1.5 shrink-0">
                      <Badge variant="neutral" className="text-[10px] tabular-nums">
                        <BidiBytes bytes={item.sizeBytes} lang={language} />
                      </Badge>
                      {item.status === 'moving' && (
                        <Badge variant="primary" className="text-[10px]">
                          {isRtl ? 'جاري النقل...' : 'Moving...'}
                        </Badge>
                      )}
                      {item.status === 'done' && (
                        <Badge variant="success" className="text-[10px]">
                          {isRtl ? 'تم' : 'Done'}
                        </Badge>
                      )}
                      {item.status === 'failed' && (
                        <Badge variant="danger" className="text-[10px]">
                          {isRtl ? 'فشل' : 'Failed'}
                        </Badge>
                      )}
                      {item.status === 'cancelled' && (
                        <Badge variant="warning" className="text-[10px]">
                          {isRtl ? 'ملغى' : 'Cancelled'}
                        </Badge>
                      )}
                      <button
                        type="button"
                        disabled={isRunningQueue}
                        onClick={() =>
                          setMoveQueue((prev) => prev.filter((it) => it.key !== item.key))
                        }
                        className="p-1 rounded-lg text-[var(--color-muted,#475E7A)] hover:text-rose-500 hover:bg-rose-500/10 disabled:opacity-40"
                        aria-label={isRtl ? 'إزالة' : 'Remove'}
                      >
                        <X className="w-3.5 h-3.5" />
                      </button>
                    </div>
                  </div>

                  <div className="flex items-center gap-2">
                    <div className="flex-1 min-w-0">
                      <Input
                        value={item.targetPath}
                        disabled={isRunningQueue || item.status === 'done'}
                        onChange={(e) => updateQueueItemTarget(item.key, e.target.value)}
                        placeholder={
                          isRtl ? 'المسار الهدف لهذا العنصر...' : 'Target path for this item...'
                        }
                        className="font-mono text-[11px] h-8"
                      />
                    </div>
                    <Button
                      variant="outline"
                      size="sm"
                      disabled={isRunningQueue || item.status === 'done'}
                      onClick={() => void browseQueueItemTarget(item.key)}
                      className="h-8 px-2.5 text-[11px] shrink-0"
                    >
                      <FolderOutput className="w-3.5 h-3.5" />
                      <span>{isRtl ? 'استعراض' : 'Browse'}</span>
                    </Button>
                  </div>
                  {item.error && (
                    <div className="space-y-1.5 rounded-lg border border-rose-500/30 bg-rose-500/8 px-2.5 py-2">
                      <p className="text-[11px] font-semibold text-rose-600 dark:text-rose-400 break-words">
                        {isAdminRequiredError(item.error)
                          ? isRtl
                            ? 'يتطلب نقل هذا المجلد صلاحيات المسؤول (UAC) لأن موقعه محمي داخل النظام.'
                            : 'Moving this folder requires Administrator privileges (UAC).'
                          : item.error}
                      </p>
                      {isAdminRequiredError(item.error) && !isAdmin && (
                        <Button
                          variant="outline"
                          size="sm"
                          loading={isElevating}
                          onClick={() => void handleRestartAsAdmin()}
                          className="h-7 px-2.5 text-[11px] border-amber-500/50 bg-amber-500/15 text-amber-800 dark:text-amber-200 hover:bg-amber-500/25"
                        >
                          <ShieldCheck className="w-3 h-3" />
                          <span>
                            {isRtl ? 'إعادة التشغيل كمسؤول (UAC)' : 'Restart as Admin (UAC)'}
                          </span>
                        </Button>
                      )}
                    </div>
                  )}
                </div>
              ))}
            </div>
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
            {sourcePath.trim() && isSharedVendorDirPath(sourcePath) && (
              <p className="text-[11px] font-semibold text-amber-700 dark:text-amber-300 flex items-start gap-1.5 rounded-lg border border-amber-500/35 bg-amber-500/10 px-2.5 py-1.5">
                <AlertTriangle className="w-3.5 h-3.5 shrink-0 mt-0.5" />
                <span>
                  {isRtl
                    ? 'تنبيه: هذا المجلد يبدو مشتركاً بين عدة برامج (مثل Adobe أو Steam). حدّد مجلد البرنامج الفرعي وحده لتجنّب نقل برامج أخرى بالخطأ.'
                    : 'Warning: this looks like a shared parent folder (e.g., Adobe or Steam). Select the specific app subfolder instead.'}
                </span>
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
            onClick={() => {
              setStrategy('junction');
              setMoveQueue((prev) =>
                prev.map((it) =>
                  it.status === 'pending' && it.kind === 'app'
                    ? { ...it, strategy: 'junction' }
                    : it
                )
              );
            }}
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
            onClick={() => {
              setStrategy('remap');
              setMoveQueue((prev) =>
                prev.map((it) =>
                  it.status === 'pending' && it.kind === 'app'
                    ? { ...it, strategy: 'remap' }
                    : it
                )
              );
            }}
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
              disabled={lockCheckPaths.length === 0 || checkLocksMutation.isPending}
              loading={checkLocksMutation.isPending}
              onClick={() => checkLocksMutation.mutate(lockCheckPaths)}
            >
              <ShieldCheck className="w-4 h-4" />
              <span>{isRtl ? 'فحص العمليات المقفلة' : 'Check Locking Processes'}</span>
            </Button>

            <Button
              variant="primary"
              size="md"
              data-testid="mover-bottom-execute-btn"
              disabled={!canRunBottomAction}
              loading={isMoveJobRunning}
              onClick={() => {
                if (hasQueuedItems) {
                  void handleRunMoveQueue();
                } else {
                  moveMutation.mutate();
                }
              }}
            >
              {!isMoveJobRunning && <Play className="w-4 h-4" />}
              <span>
                {hasQueuedItems
                  ? isRtl
                    ? `بدء النقل الآن (${pendingQueueItems.length})`
                    : `Execute Move (${pendingQueueItems.length})`
                  : isRtl
                    ? 'بدء النقل الآن'
                    : 'Execute Drive Move'}
              </span>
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
                disabled={lockingProcesses.every((p) => p.isCritical || p.canTerminate === false)}
                onClick={() =>
                  terminateMutation.mutate(
                    lockingProcesses
                      .filter((p) => !p.isCritical && p.canTerminate !== false)
                      .map((p) => p.pid)
                  )
                }
              >
                <Skull className="w-3.5 h-3.5" />
                <span>{isRtl ? 'إنهاء العمليات المقفلة' : 'Terminate Locking Processes'}</span>
              </Button>
            </div>

            <div className="space-y-1.5">
              {lockingProcesses.map((proc) => {
                const blockedCritical = Boolean(proc.isCritical || proc.canTerminate === false);
                return (
                  <div
                    key={proc.pid}
                    className="flex flex-wrap items-center justify-between gap-2 rounded-lg bg-[var(--surface-card,#FFFFFF)]/80 dark:bg-slate-900/70 border border-rose-500/20 px-3 py-2 text-xs"
                  >
                    <div className="min-w-0 flex-1">
                      <div className="flex flex-wrap items-center gap-1.5">
                        <span className="font-bold text-[var(--color-title,#0E284D)]">
                          {proc.name}
                        </span>
                        <span className="text-[var(--color-muted,#475E7A)] font-mono">
                          (PID {proc.pid})
                        </span>
                        {blockedCritical && (
                          <Badge variant="warning" className="text-[10px]">
                            {isRtl ? 'محمية — عملية نظام' : 'Protected OS Process'}
                          </Badge>
                        )}
                      </div>
                      <p className="text-[11px] text-[var(--color-muted,#475E7A)] truncate selectable-text">
                        {proc.exePath}
                      </p>
                    </div>
                    <Button
                      variant="outline"
                      size="sm"
                      disabled={blockedCritical}
                      onClick={() => terminateMutation.mutate([proc.pid])}
                      loading={terminateMutation.isPending}
                      className="h-7 text-[11px] border-rose-500/30 text-rose-600 dark:text-rose-400"
                    >
                      {blockedCritical
                        ? isRtl
                          ? 'مقفلة'
                          : 'Protected'
                        : isRtl
                          ? 'إنهاء'
                          : 'Kill'}
                    </Button>
                  </div>
                );
              })}
            </div>
          </div>
        )}

        {/* Live Progress */}
        {isMoveJobRunning && (
          <div className="rounded-xl border border-[#00A0FF]/30 bg-[#00A0FF]/8 p-3.5 space-y-2">
            <div className="flex items-start justify-between gap-2">
              <div className="flex-1 min-w-0">
                <ProgressBar
                  value={activeJob?.jobType === 'move' ? activeJob.percent : 35}
                  label={
                    activeJob?.jobType === 'move'
                      ? `${
                          activeJob.stage === 'verifying'
                            ? isRtl
                              ? 'تحقق SHA-256: '
                              : 'Verifying SHA-256: '
                            : ''
                        }${activeJob.currentItem || activeJob.stage}`
                      : isRtl
                        ? 'جاري نقل الملفات وتحديث الروابط...'
                        : 'Moving files and applying links...'
                  }
                  animated
                />
              </div>
              <Button
                variant="outline"
                size="sm"
                onClick={() => void handleCancelActiveMove()}
                className="h-8 px-2.5 text-xs border-rose-500/35 text-rose-600 dark:text-rose-400 shrink-0"
              >
                <XCircle className="w-3.5 h-3.5" />
                <span>{isRtl ? 'إلغاء' : 'Cancel'}</span>
              </Button>
            </div>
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
