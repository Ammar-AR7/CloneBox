import React, { useEffect, useMemo, useRef, useState } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import {
  ArrowLeft,
  ArrowRight,
  Check,
  Database,
  PackageCheck,
  PackagePlus,
} from 'lucide-react';
import { Badge, Button, Card } from '@/shared/ui';
import { cloneboxApi } from '@/core/ipc/cloneboxApi';
import { sendDesktopNotificationIfEnabled } from '@/core/utils/desktopNotify';
import { useUIStore } from '@/core/store/useUIStore';
import { useJobStore } from '@/core/store/useJobStore';
import { getTranslations } from '@/core/i18n/translations';
import type {
  AppFootprintOverride,
  AppLayerSelection,
  CompressionPolicy,
  ComputeBackend,
  CustomAppEntry,
  CustomLayerPath,
  JobPriority,
  JobProgressEvent,
  PackConfig,
  PackOutputMode,
  PackResult,
  PostPackCleanupMode,
} from '@/types/clonebox';
import { StepComponents } from './StepComponents';
import { StepLayers } from './StepLayers';
import { StepSecurity } from './StepSecurity';
import { StepProgress } from './StepProgress';
import { WslDistrosCard } from './components/WslDistrosCard';
import {
  CATALOG_STALE_TIME_MS,
  DEV_STACKS_QUERY_KEY,
  fetchInstalledAppsCatalog,
  INSTALLED_APPS_QUERY_KEY,
} from '@/features/explorer/utils';
import { renderDevStackIconToPngDataUri } from '@/features/explorer/devStackIcons';
import {
  applyFootprintOverride,
  applyOutputExtensionForMode,
  buildFallbackCompressionEstimate,
  clearPackHandoff,
  computePackRequiredOutputBytes,
  DEFAULT_EXCLUSION_GLOBS,
  getDefaultOutputFileName,
  getPackCopy,
  joinWindowsPath,
  matchDriveForPath,
  peekPackHandoff,
  sanitizePackageName,
  SFX_SAFE_CEILING_BYTES,
} from './utils';

export const PackPage: React.FC = () => {
  const language = useUIStore((s) => s.language);
  const isRtl = language === 'ar';
  const t = getTranslations(language);
  const copy = getPackCopy(language);
  const addToast = useJobStore((s) => s.addToast);
  const queryClient = useQueryClient();
  const globalActiveJob = useJobStore((s) => s.activeJob);
  const recentJobs = useJobStore((s) => s.recentJobs);
  const packSession = useJobStore((s) => s.packSession ?? null);
  const packSessions = useJobStore((s) => s.packSessions ?? {});
  const setPackSession = useJobStore((s) => s.setPackSession);
  const upsertPackSession = useJobStore((s) => s.upsertPackSession);
  const removePackSession = useJobStore((s) => s.removePackSession);

  const pendingUacResume = useJobStore((s) => s.pendingUacResume);
  const setPendingUacResume = useJobStore((s) => s.setPendingUacResume);
  const pendingPackDrop = useJobStore((s) => s.pendingPackDrop);
  const setPendingPackDrop = useJobStore((s) => s.setPendingPackDrop);

  const [initialHandoff] = useState(() => peekPackHandoff());

  const hasActiveOrFinishedPackSession =
    globalActiveJob?.jobType === 'pack' ||
    Boolean(packSession?.inProgress) ||
    (!initialHandoff && (Boolean(packSession?.result) || Boolean(packSession?.error)));

  useEffect(() => {
    clearPackHandoff();
    if (initialHandoff && !packSession?.inProgress && globalActiveJob?.jobType !== 'pack') {
      setPackSession?.(null);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // Restore Pack Wizard state after UAC elevation restart
  useEffect(() => {
    const resume = pendingUacResume?.packWizard;
    if (!resume) return;
    setPendingUacResume(null);
    userEditedNameRef.current = true;
    userEditedPathRef.current = true;
    settingsAppliedRef.current = true;
    setCurrentStep(resume.currentStep);
    setSelectedAppIds(resume.selectedAppIds ?? []);
    setIncludeLinkedComponents(resume.includeLinkedComponents);
    setExtraPaths(resume.extraPaths ?? []);
    setExtraRegistryKeys(resume.extraRegistryKeys ?? []);
    setExtraEnvVars(resume.extraEnvVars ?? []);
    setIncludeRuntime(resume.includeRuntime);
    setIncludeCache(resume.includeCache);
    setIncludeRuntimeSnapshot(resume.includeRuntimeSnapshot);
    setSelectedMemorySubkeys(resume.selectedMemorySubkeys ?? {});
    setAppLayerSelections(resume.appLayerSelections ?? {});
    setExclusionGlobs(resume.exclusionGlobs ?? DEFAULT_EXCLUSION_GLOBS);
    setFootprintOverrides(resume.footprintOverrides ?? {});
    setPackageName(resume.packageName);
    setOutputPath(resume.outputPath);
    setCompressionLevel(resume.compressionLevel);
    setTurboMode(resume.turboMode);
    if (resume.compressionPolicy) setCompressionPolicy(resume.compressionPolicy);
    if (resume.computeBackend) setComputeBackend(resume.computeBackend);
    if (resume.priority) setJobPriority(resume.priority);
    setCreateSystemRestorePoint(resume.createSystemRestorePoint);
    setBackupEnvBeforePack(resume.backupEnvBeforePack);
    setBrowserPasswordCsvPaths(resume.browserPasswordCsvPaths ?? {});
    setOutputMode(resume.outputMode);
  }, [pendingUacResume, setPendingUacResume]);

  const [currentStep, setCurrentStep] = useState<1 | 2 | 3 | 4>(() =>
    hasActiveOrFinishedPackSession ? 4 : 1
  );
  const [handoffMode, setHandoffMode] = useState<'full' | 'memory_only'>(
    initialHandoff?.mode ?? 'full'
  );

  // Step 1 state
  const [selectedAppIds, setSelectedAppIds] = useState<string[]>(
    () => initialHandoff?.appIds ?? []
  );
  const [includeLinkedComponents, setIncludeLinkedComponents] = useState<boolean>(
    initialHandoff?.mode !== 'memory_only'
  );
  const [extraPaths, setExtraPaths] = useState<string[]>([]);
  const [extraRegistryKeys, setExtraRegistryKeys] = useState<string[]>([]);
  const [extraEnvVars, setExtraEnvVars] = useState<string[]>([]);

  // Step 2 state
  const [includeRuntime, setIncludeRuntime] = useState<boolean>(
    initialHandoff?.mode !== 'memory_only'
  );
  const [includeCache, setIncludeCache] = useState<boolean>(
    initialHandoff?.mode !== 'memory_only'
  );
  const [includeRuntimeSnapshot, setIncludeRuntimeSnapshot] = useState<boolean>(
    initialHandoff?.mode !== 'memory_only'
  );
  const [selectedMemorySubkeys, setSelectedMemorySubkeys] = useState<Record<string, string[]>>({});
  const [appLayerSelections, setAppLayerSelections] = useState<Record<string, AppLayerSelection>>(
    {}
  );
  const [exclusionGlobs, setExclusionGlobs] = useState<string[]>(DEFAULT_EXCLUSION_GLOBS);
  const [footprintOverrides, setFootprintOverrides] = useState<
    Record<string, AppFootprintOverride>
  >({});
  const [measuredPathSizes, setMeasuredPathSizes] = useState<Record<string, number>>({});
  const [savingOverrideAppId, setSavingOverrideAppId] = useState<string | null>(null);

  // Step 3 state
  const [packageName, setPackageName] = useState<string>('clonebox-bundle');
  const [outputPath, setOutputPath] = useState<string>('clonebox-bundle.clonebox');
  const [compressionLevel, setCompressionLevel] = useState<number>(9);
  const [postPackCleanupMode, setPostPackCleanupMode] = useState<PostPackCleanupMode>('none');
  const [turboMode, setTurboMode] = useState<boolean>(true);
  const [compressionPolicy, setCompressionPolicy] = useState<CompressionPolicy>('smart_probe_all');
  const [computeBackend, setComputeBackend] = useState<ComputeBackend>('hybrid');
  const [jobPriority, setJobPriority] = useState<JobPriority>('normal');
  const [createSystemRestorePoint, setCreateSystemRestorePoint] = useState<boolean>(false);
  const [backupEnvBeforePack, setBackupEnvBeforePack] = useState<boolean>(false);
  const [browserPasswordCsvPaths, setBrowserPasswordCsvPaths] = useState<Record<string, string>>(
    {}
  );
  const [encryptWithPassword, setEncryptWithPassword] = useState<boolean>(false);
  const [password, setPassword] = useState<string>('');
  const [confirmPassword, setConfirmPassword] = useState<string>('');
  const [outputMode, setOutputMode] = useState<PackOutputMode>('clonebox_only');
  const [oversizeAutoSwitched, setOversizeAutoSwitched] = useState<boolean>(false);
  const exportSfxExe = outputMode === 'exe_only' || outputMode === 'both';

  // Register live Pack Wizard state so clicking top-bar Admin button preserves everything
  useEffect(() => {
    const register = useJobStore.getState().registerUacResumeProvider;
    if (typeof register !== 'function') return;
    return register(() => ({
      route: '/pack',
      packWizard: {
        currentStep,
        selectedAppIds,
        includeLinkedComponents,
        extraPaths,
        extraRegistryKeys,
        extraEnvVars,
        includeRuntime,
        includeCache,
        includeRuntimeSnapshot,
        selectedMemorySubkeys,
        appLayerSelections,
        exclusionGlobs,
        footprintOverrides,
        packageName,
        outputPath,
        compressionLevel,
        turboMode,
        compressionPolicy,
        computeBackend,
        priority: jobPriority,
        createSystemRestorePoint,
        backupEnvBeforePack,
        browserPasswordCsvPaths,
        outputMode,
      },
    }));
  }, [
    currentStep,
    selectedAppIds,
    includeLinkedComponents,
    extraPaths,
    extraRegistryKeys,
    extraEnvVars,
    includeRuntime,
    includeCache,
    includeRuntimeSnapshot,
    selectedMemorySubkeys,
    appLayerSelections,
    exclusionGlobs,
    footprintOverrides,
    packageName,
    outputPath,
    compressionLevel,
    turboMode,
    compressionPolicy,
    computeBackend,
    jobPriority,
    createSystemRestorePoint,
    backupEnvBeforePack,
    browserPasswordCsvPaths,
    outputMode,
  ]);

  const userEditedNameRef = useRef(false);
  const userEditedPathRef = useRef(false);
  const settingsAppliedRef = useRef(false);

  // Step 4 state
  const [localProgress, setLocalProgress] = useState<JobProgressEvent | null>(null);

  // Catalog & Settings queries
  const settingsQuery = useQuery({
    queryKey: ['pack', 'settings'],
    queryFn: () => cloneboxApi.getAppSettings(),
    staleTime: 1000 * 60 * 5,
  });

  const appsQuery = useQuery({
    queryKey: INSTALLED_APPS_QUERY_KEY,
    queryFn: () => fetchInstalledAppsCatalog(queryClient, false),
    staleTime: CATALOG_STALE_TIME_MS,
  });

  const stacksQuery = useQuery({
    queryKey: DEV_STACKS_QUERY_KEY,
    queryFn: () => cloneboxApi.scanDevStacks(),
    staleTime: CATALOG_STALE_TIME_MS,
  });

  const drivesQuery = useQuery({
    queryKey: ['pack', 'system-drives'],
    queryFn: async () => (await cloneboxApi.getSystemDrives()) ?? [],
    staleTime: 30_000,
    retry: false,
  });

  const installedApps = appsQuery.data ?? [];
  const devStacks = stacksQuery.data ?? [];
  const drives = Array.isArray(drivesQuery.data) ? drivesQuery.data : [];
  const vaultDir = settingsQuery.data?.vaultDir || '';

  const addCustomAppMutation = useMutation({
    mutationFn: (app: CustomAppEntry) => cloneboxApi.addCustomApp({ app }),
    onSuccess: (updated, app) => {
      queryClient.setQueryData(['explorer', 'installed-apps'], updated);
      setSelectedAppIds((prev) => (prev.includes(app.id) ? prev : [...prev, app.id]));
      addToast({
        title: language === 'ar' ? 'تمت إضافة البرنامج وتحديده للتغليف' : 'App/Game added and selected',
        variant: 'success',
      });
    },
    onError: (err) => {
      addToast({
        title: t.common.error,
        description: err instanceof Error ? err.message : String(err),
        variant: 'danger',
      });
    },
  });

  // Seed settings defaults once loaded
  useEffect(() => {
    const settings = settingsQuery.data;
    if (!settings || settingsAppliedRef.current) return;
    settingsAppliedRef.current = true;

    if (
      typeof settings.defaultCompressionLevel === 'number' &&
      settings.defaultCompressionLevel >= 1 &&
      settings.defaultCompressionLevel <= 19
    ) {
      setCompressionLevel(settings.defaultCompressionLevel);
    }
    if (settings.defaultCompressionPolicy) {
      setCompressionPolicy(settings.defaultCompressionPolicy);
    }
    if (settings.defaultComputeBackend) {
      setComputeBackend(settings.defaultComputeBackend);
    }
    if (Array.isArray(settings.customExclusionGlobs) && settings.customExclusionGlobs.length > 0) {
      setExclusionGlobs(
        Array.from(new Set([...DEFAULT_EXCLUSION_GLOBS, ...settings.customExclusionGlobs]))
      );
    }
    if (settings.vaultDir && !userEditedPathRef.current) {
      const fileName = getDefaultOutputFileName(packageName, outputMode);
      setOutputPath(joinWindowsPath(settings.vaultDir, fileName));
    }
    if (settings.appPathOverrides) {
      setFootprintOverrides((prev) => ({
        ...settings.appPathOverrides,
        ...prev,
      }));
    }
  }, [settingsQuery.data, packageName, outputMode]);

  // Suggest smart default packageName from first selected app if user hasn't edited it
  useEffect(() => {
    if (userEditedNameRef.current || selectedAppIds.length === 0) return;
    const firstId = selectedAppIds[0];
    const appMatch = installedApps.find((a) => a.id === firstId);
    const stackMatch = devStacks.find((s) => s.id === firstId);
    const baseName = appMatch?.name || stackMatch?.name || firstId;
    const nextName =
      selectedAppIds.length > 1
        ? `${sanitizePackageName(baseName)}-plus-${selectedAppIds.length - 1}`
        : sanitizePackageName(baseName);
    setPackageName(nextName);
    if (!userEditedPathRef.current) {
      const fileName = getDefaultOutputFileName(nextName, outputMode);
      setOutputPath(vaultDir ? joinWindowsPath(vaultDir, fileName) : fileName);
    }
  }, [selectedAppIds, installedApps, devStacks, vaultDir, outputMode]);

  // Compute suggested linked dependencies from selected catalog items
  const suggestedLinkedIds = useMemo(() => {
    const selectedSet = new Set(selectedAppIds);
    const linked = new Set<string>();
    for (const app of installedApps) {
      if (selectedSet.has(app.id)) {
        for (const dep of app.linkedAppIds || []) {
          if (!selectedSet.has(dep)) linked.add(dep);
        }
      }
    }
    for (const stack of devStacks) {
      if (selectedSet.has(stack.id)) {
        for (const dep of stack.linkedStackIds || []) {
          if (!selectedSet.has(dep)) linked.add(dep);
        }
      }
    }
    return Array.from(linked);
  }, [selectedAppIds, installedApps, devStacks]);

  const effectiveAppIds = useMemo(() => {
    if (!includeLinkedComponents) return selectedAppIds;
    return Array.from(new Set([...selectedAppIds, ...suggestedLinkedIds]));
  }, [selectedAppIds, includeLinkedComponents, suggestedLinkedIds]);

  const runningSelectedApps = useMemo(
    () =>
      installedApps.filter(
        (app) => effectiveAppIds.includes(app.id) && Boolean(app.isRunning)
      ),
    [installedApps, effectiveAppIds]
  );

  const hasSelectedBrowser = useMemo(() => {
    const browserNames = ['chrome', 'edge', 'brave', 'opera', 'vivaldi', 'firefox'];
    return installedApps.some((app) => {
      if (!effectiveAppIds.includes(app.id)) return false;
      if (app.browserFamily) return true;
      const lower = app.name.toLowerCase();
      if (lower.includes('webview2')) return false;
      return browserNames.some((b) => lower.includes(b));
    });
  }, [installedApps, effectiveAppIds]);

  const browserProfilesQuery = useQuery({
    queryKey: ['pack', 'browser-profiles'],
    queryFn: async () => {
      if (typeof cloneboxApi.inspectBrowserProfiles !== 'function') return [];
      try {
        return (await cloneboxApi.inspectBrowserProfiles()) ?? [];
      } catch {
        return [];
      }
    },
    enabled: hasSelectedBrowser && currentStep === 2,
    staleTime: 1000 * 60 * 3,
    retry: false,
  });

  const footprintQuery = useQuery({
    queryKey: ['pack', 'footprint', effectiveAppIds],
    queryFn: () => cloneboxApi.inspectAppFootprint({ appIds: effectiveAppIds }),
    enabled: effectiveAppIds.length > 0,
    staleTime: 1000 * 60 * 3,
  });

  const rawFootprints = footprintQuery.data ?? [];

  const footprints = useMemo(
    () =>
      rawFootprints.map((fp) =>
        applyFootprintOverride(fp, footprintOverrides[fp.appId], measuredPathSizes)
      ),
    [rawFootprints, footprintOverrides, measuredPathSizes]
  );

  const measureAndStorePathSize = (targetPath: string) => {
    const clean = targetPath.trim();
    if (!clean) return;
    void cloneboxApi
      .measurePathSize({ path: clean })
      .then((bytes) => {
        if (Number.isFinite(bytes)) {
          setMeasuredPathSizes((prev) => ({ ...prev, [clean]: bytes }));
        }
      })
      .catch(() => {});
  };

  const getOrInitOverride = (
    prev: Record<string, AppFootprintOverride>,
    appId: string
  ): AppFootprintOverride =>
    prev[appId] ?? {
      memoryPathEdits: {},
      customPaths: [],
      excludedPaths: [],
    };

  const handleEditMemoryPath = (appId: string, subkey: string, nextPath: string) => {
    const clean = nextPath.trim();
    if (!clean) return;
    setFootprintOverrides((prev) => {
      const curr = getOrInitOverride(prev, appId);
      const customIdx = curr.customPaths.findIndex((c) => c.subkey === subkey);
      if (customIdx >= 0) {
        const nextCustom = curr.customPaths.map((c, idx) =>
          idx === customIdx ? { ...c, path: clean } : c
        );
        return {
          ...prev,
          [appId]: { ...curr, customPaths: nextCustom },
        };
      }
      return {
        ...prev,
        [appId]: {
          ...curr,
          memoryPathEdits: { ...curr.memoryPathEdits, [subkey]: clean },
        },
      };
    });
    measureAndStorePathSize(clean);
  };

  const handleExcludeLayerPath = (appId: string, path: string, subkey?: string) => {
    const clean = path.trim();
    setFootprintOverrides((prev) => {
      const curr = getOrInitOverride(prev, appId);
      const isCustom = curr.customPaths.some(
        (cp) =>
          (subkey && cp.subkey === subkey) ||
          cp.path.trim().toLowerCase() === clean.toLowerCase()
      );
      if (isCustom) {
        return {
          ...prev,
          [appId]: {
            ...curr,
            customPaths: curr.customPaths.filter(
              (cp) =>
                !(subkey && cp.subkey === subkey) &&
                cp.path.trim().toLowerCase() !== clean.toLowerCase()
            ),
          },
        };
      }
      const alreadyExcluded = curr.excludedPaths.some(
        (p) => p.trim().toLowerCase() === clean.toLowerCase()
      );
      return {
        ...prev,
        [appId]: {
          ...curr,
          excludedPaths: alreadyExcluded ? curr.excludedPaths : [...curr.excludedPaths, clean],
        },
      };
    });
    if (subkey) {
      setSelectedMemorySubkeys((prev) => ({
        ...prev,
        [appId]: (prev[appId] ?? []).filter((s) => s !== subkey),
      }));
    }
  };

  const handleAddCustomLayerPath = (appId: string, item: CustomLayerPath) => {
    const subkey = item.subkey || `custom_${Date.now().toString(36)}`;
    const nextItem: CustomLayerPath = { ...item, subkey };
    setFootprintOverrides((prev) => {
      const curr = getOrInitOverride(prev, appId);
      return {
        ...prev,
        [appId]: {
          ...curr,
          customPaths: [...curr.customPaths, nextItem],
        },
      };
    });
    if (nextItem.kind === 'memory') {
      setSelectedMemorySubkeys((prev) => {
        const list = prev[appId] ?? [];
        if (list.includes(subkey)) return prev;
        return { ...prev, [appId]: [...list, subkey] };
      });
    }
    measureAndStorePathSize(nextItem.path);
  };

  const handleRestoreExcludedPaths = (appId: string) => {
    setFootprintOverrides((prev) => {
      const curr = getOrInitOverride(prev, appId);
      return {
        ...prev,
        [appId]: { ...curr, excludedPaths: [] },
      };
    });
  };

  const handleSaveAppPathOverride = async (appId: string) => {
    const overrideConfig = footprintOverrides[appId] ?? {
      memoryPathEdits: {},
      customPaths: [],
      excludedPaths: [],
    };
    setSavingOverrideAppId(appId);
    try {
      const updatedFp = await cloneboxApi.saveAppPathOverride({ appId, overrideConfig });
      queryClient.setQueryData(
        ['pack', 'footprint', effectiveAppIds],
        (prev: typeof rawFootprints | undefined) => {
          if (!prev) return prev;
          return prev.map((item) => (item.appId === appId ? updatedFp : item));
        }
      );
      addToast({
        title: language === 'ar' ? 'تم حفظ تعديلات المسارات' : 'Path overrides saved',
        variant: 'success',
      });
    } catch (err) {
      addToast({
        title: t.common.error,
        description: err instanceof Error ? err.message : String(err),
        variant: 'danger',
      });
    } finally {
      setSavingOverrideAppId(null);
    }
  };

  // Initialize default memory subkeys and per-app layer selections for newly inspected apps
  useEffect(() => {
    if (footprints.length === 0) return;
    setSelectedMemorySubkeys((prev) => {
      let changed = false;
      const next = { ...prev };
      for (const fp of footprints) {
        if (!(fp.appId in next)) {
          changed = true;
          next[fp.appId] = fp.memoryItems
            .filter((item) => item.selectedByDefault || handoffMode === 'memory_only')
            .map((item) => item.subkey);
        }
      }
      return changed ? next : prev;
    });
    setAppLayerSelections((prev) => {
      let changed = false;
      const next = { ...prev };
      for (const fp of footprints) {
        if (!(fp.appId in next)) {
          changed = true;
          next[fp.appId] = {
            includeRuntime,
            includeCache,
            includeRegistry: true,
            includeShortcuts: includeRuntime,
          };
        }
      }
      return changed ? next : prev;
    });
  }, [footprints, handoffMode, includeRuntime, includeCache]);

  // Listen to live progress events directly so we also catch final done/cancelled events
  useEffect(() => {
    let unlisten: (() => void) | undefined;
    void cloneboxApi
      .onJobProgress((evt) => {
        if (evt.jobType === 'pack' || currentStep === 4) {
          setLocalProgress(evt);
        }
      })
      .then((fn) => {
        unlisten = fn;
      });
    return () => {
      unlisten?.();
    };
  }, [currentStep]);

  const targetPathsForGuard = useMemo(() => {
    const set = new Set<string>(extraPaths);
    for (const fp of footprints) {
      const sel = appLayerSelections[fp.appId];
      const appRuntime = sel?.includeRuntime ?? includeRuntime;
      const appCache = sel?.includeCache ?? includeCache;
      if (appRuntime && fp.installLocation) set.add(fp.installLocation);
      const selectedSubs = new Set(selectedMemorySubkeys[fp.appId] ?? []);
      for (const mem of fp.memoryItems) {
        if (selectedSubs.has(mem.subkey) && mem.path) {
          set.add(mem.path);
        }
      }
      if (appCache) {
        for (const c of fp.cachePaths) {
          if (c.path) set.add(c.path);
        }
      }
    }
    return Array.from(set);
  }, [footprints, extraPaths, includeRuntime, includeCache, selectedMemorySubkeys, appLayerSelections]);

  const uncompressedBreakdown = useMemo(() => {
    let runtimeBytes = 0;
    let memoryBytes = 0;
    let cacheBytes = 0;
    for (const fp of footprints) {
      const sel = appLayerSelections[fp.appId];
      const appRuntime = sel?.includeRuntime ?? includeRuntime;
      const appCache = sel?.includeCache ?? includeCache;
      if (appRuntime) {
        runtimeBytes += fp.runtimeSizeBytes || 0;
      }
      const selectedSubs = new Set(selectedMemorySubkeys[fp.appId] ?? []);
      for (const mem of fp.memoryItems) {
        if (selectedSubs.has(mem.subkey)) {
          memoryBytes += mem.sizeBytes || 0;
        }
      }
      if (appCache) {
        for (const c of fp.cachePaths) {
          cacheBytes += c.sizeBytes || 0;
        }
      }
    }
    const totalBytes = runtimeBytes + memoryBytes + cacheBytes;
    return { totalBytes, runtimeBytes, memoryBytes, cacheBytes };
  }, [footprints, includeRuntime, selectedMemorySubkeys, includeCache, appLayerSelections]);

  const effectiveLiveProgress =
    localProgress ??
    (globalActiveJob?.jobType === 'pack' ? globalActiveJob : null) ??
    (packSession && !packSession.inProgress && packSession.error
      ? recentJobs.find((j) => j.jobType === 'pack') ?? null
      : null);

  const allPackSessions = useMemo(() => {
    const vals = Object.values(packSessions);
    if (vals.length > 0) {
      return [...vals].sort((a, b) => (b.startedAtMs ?? 0) - (a.startedAtMs ?? 0));
    }
    return packSession
      ? [{ ...packSession, progress: packSession.progress ?? effectiveLiveProgress }]
      : [];
  }, [packSessions, packSession, effectiveLiveProgress]);
  const runningPackCount = allPackSessions.filter((s) => s.inProgress).length;
  const isPackRunning =
    runningPackCount > 0 ||
    Boolean(packSession?.inProgress) ||
    globalActiveJob?.jobType === 'pack';
  const packResult: PackResult | null = packSession?.result ?? null;
  const packError: string | null = packSession?.error ?? null;

  const userStartedNewParallelWizardRef = useRef(false);
  useEffect(() => {
    if (isPackRunning && !userStartedNewParallelWizardRef.current) {
      setCurrentStep(4);
    }
  }, [isPackRunning]);

  const handlePackageNameChange = (name: string) => {
    userEditedNameRef.current = true;
    setPackageName(name);
    if (!userEditedPathRef.current) {
      const fileName = getDefaultOutputFileName(name, outputMode);
      setOutputPath(vaultDir ? joinWindowsPath(vaultDir, fileName) : fileName);
    }
  };

  const handleOutputPathChange = (path: string) => {
    userEditedPathRef.current = true;
    setOutputPath(path);
  };

  const handleOutputModeChange = (mode: PackOutputMode) => {
    setOversizeAutoSwitched(false);
    setOutputMode(mode);
    setOutputPath((prev) => applyOutputExtensionForMode(prev, mode));
  };

  const canGoStep2 = selectedAppIds.length > 0 || extraPaths.length > 0;
  const isPasswordInvalid =
    encryptWithPassword && (password.trim().length === 0 || password !== confirmPassword);

  const estimatedArchiveOutputBytes = useMemo(
    () =>
      buildFallbackCompressionEstimate({
        totalBytes: uncompressedBreakdown.totalBytes,
        runtimeBytes: uncompressedBreakdown.runtimeBytes,
        memoryBytes: uncompressedBreakdown.memoryBytes,
        cacheBytes: uncompressedBreakdown.cacheBytes,
        level: compressionLevel,
        encrypted: encryptWithPassword,
        exportSfx: exportSfxExe || outputMode === 'installer_folder',
        compressionPolicy,
        computeBackend,
      }).selected.estimatedOutputBytes,
    [
      uncompressedBreakdown,
      compressionLevel,
      encryptWithPassword,
      exportSfxExe,
      outputMode,
      compressionPolicy,
      computeBackend,
    ]
  );

  // Guard: auto-switch exe_only / both -> installer_folder when compressed output exceeds 3.5 GiB
  useEffect(() => {
    if (
      estimatedArchiveOutputBytes > SFX_SAFE_CEILING_BYTES &&
      (outputMode === 'exe_only' || outputMode === 'both')
    ) {
      setOutputMode('installer_folder');
      setOversizeAutoSwitched(true);
      setOutputPath((prev) => applyOutputExtensionForMode(prev, 'installer_folder'));
    } else if (estimatedArchiveOutputBytes <= SFX_SAFE_CEILING_BYTES && oversizeAutoSwitched) {
      setOversizeAutoSwitched(false);
    }
  }, [estimatedArchiveOutputBytes, outputMode, oversizeAutoSwitched]);

  const estimatedRequiredOutputBytes = useMemo(
    () =>
      computePackRequiredOutputBytes({
        estimatedArchiveBytes: estimatedArchiveOutputBytes,
        outputMode,
        uncompressedTotalBytes: uncompressedBreakdown.totalBytes,
      }),
    [estimatedArchiveOutputBytes, outputMode]
  );

  const matchedOutputDrive = useMemo(
    () => matchDriveForPath(outputPath, drives),
    [outputPath, drives]
  );

  const matchedDrivePrefix = matchedOutputDrive
    ? matchedOutputDrive.letter.trim().slice(0, 2).toUpperCase()
    : '';
  const activeDriveStats = useMemo(() => {
    if (!matchedDrivePrefix) return { reservedBytes: 0, activeCount: 0 };
    let activeCount = 0;
    let reservedBytes = 0;
    for (const s of allPackSessions) {
      if (!s.inProgress) continue;
      const prefix = s.outputPath?.trim().slice(0, 2).toUpperCase();
      if (prefix === matchedDrivePrefix) {
        activeCount += 1;
        reservedBytes += Math.max(0, (s.progress?.totalBytes ?? 0) - (s.progress?.compressedBytes ?? 0));
      }
    }
    return { reservedBytes, activeCount };
  }, [allPackSessions, matchedDrivePrefix]);

  const hasInsufficientDriveSpace = Boolean(
    matchedOutputDrive &&
      Number.isFinite(matchedOutputDrive.freeBytes) &&
      Math.max(0, matchedOutputDrive.freeBytes - activeDriveStats.reservedBytes) <
        estimatedRequiredOutputBytes
  );

  const canStartPack =
    canGoStep2 &&
    packageName.trim().length > 0 &&
    outputPath.trim().length > 0 &&
    !isPasswordInvalid &&
    !hasInsufficientDriveSpace;

  const startPacking = () => {
    if (hasInsufficientDriveSpace) {
      addToast({
        title:
          language === 'ar'
            ? 'مساحة القرص غير كافية في المسار المحدد'
            : 'Insufficient free space on target drive',
        description:
          language === 'ar'
            ? 'اختر قرصاً بمساحة حرة أكبر أو حرّر مساحة قبل بدء التغليف.'
            : 'Pick a drive with more free space or free up disk space before packing.',
        variant: 'danger',
      });
      return;
    }
    if (!canStartPack) {
      addToast({
        title: t.common.error,
        description: copy.step3.validationMissingPath,
        variant: 'warning',
      });
      return;
    }

    const activeOverrides: Record<string, AppFootprintOverride> = {};
    for (const [id, ov] of Object.entries(footprintOverrides)) {
      if (
        Object.keys(ov.memoryPathEdits ?? {}).length > 0 ||
        (ov.customPaths ?? []).length > 0 ||
        (ov.excludedPaths ?? []).length > 0
      ) {
        activeOverrides[id] = ov;
      }
    }

    const resolvedAppLayerSelections: Record<string, AppLayerSelection> = {};
    for (const appId of effectiveAppIds) {
      const baseSel = appLayerSelections[appId];
      resolvedAppLayerSelections[appId] = {
        includeRuntime: baseSel?.includeRuntime ?? includeRuntime,
        includeCache: baseSel?.includeCache ?? includeCache,
        includeRegistry: baseSel?.includeRegistry ?? true,
        includeShortcuts: baseSel?.includeShortcuts ?? (baseSel?.includeRuntime ?? includeRuntime),
        ...(selectedMemorySubkeys[appId] !== undefined
          ? { selectedMemorySubkeys: selectedMemorySubkeys[appId] }
          : baseSel?.selectedMemorySubkeys !== undefined
            ? { selectedMemorySubkeys: baseSel.selectedMemorySubkeys }
            : {}),
      };
    }

    const generatedJobId = `pack-${
      typeof crypto !== 'undefined' && typeof crypto.randomUUID === 'function'
        ? crypto.randomUUID()
        : `${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 8)}`
    }`;

    const config: PackConfig = {
      packageName: packageName.trim(),
      outputPath: outputPath.trim(),
      appIds: selectedAppIds,
      extraPaths,
      extraRegistryKeys,
      extraEnvVars,
      includeRuntime,
      selectedMemorySubkeys,
      includeCache,
      includeLinkedComponents,
      compressionLevel,
      password: encryptWithPassword ? password : undefined,
      exportSfxExe,
      outputMode,
      exclusionGlobs,
      includeRuntimeSnapshot,
      ...(Object.keys(activeOverrides).length > 0
        ? { footprintOverrides: activeOverrides }
        : {}),
      ...(Object.keys(resolvedAppLayerSelections).length > 0
        ? { appLayerSelections: resolvedAppLayerSelections }
        : {}),
      turboMode,
      compressionPolicy,
      computeBackend,
      priority: jobPriority,
      ...(settingsQuery.data?.maxWorkers ? { maxWorkers: settingsQuery.data.maxWorkers } : {}),
      jobId: generatedJobId,
      createSystemRestorePoint,
      backupEnvBeforePack,
      postPackCleanupMode,
      ...(Object.values(browserPasswordCsvPaths).some((v) => v.trim())
        ? {
            browserPasswordCsvPaths: Object.fromEntries(
              Object.entries(browserPasswordCsvPaths).filter(([, v]) => Boolean(v?.trim()))
            ),
          }
        : {}),
    };

    userStartedNewParallelWizardRef.current = false;
    setLocalProgress(null);
    setCurrentStep(4);
    const sessionInit = {
      jobId: generatedJobId,
      inProgress: true,
      paused: false,
      priority: jobPriority,
      compressionPolicy,
      compressionLevel,
      computeBackend,
      packageName: config.packageName,
      outputPath: config.outputPath,
      result: null,
      error: null,
      startedAtMs: Date.now(),
    };
    if (typeof upsertPackSession === 'function') {
      upsertPackSession(generatedJobId, sessionInit);
    } else {
      setPackSession?.(sessionInit);
    }

    const hasAppIcon = installedApps.some(
      (a) => selectedAppIds.includes(a.id) && Boolean(a.iconBase64?.trim())
    );
    const primaryStack = !hasAppIcon
      ? devStacks.find((s) => selectedAppIds.includes(s.id))
      : undefined;

    const invokePack = async () => {
      if (primaryStack) {
        const stackIconUri = await renderDevStackIconToPngDataUri(
          primaryStack.iconKey || primaryStack.recipeId || primaryStack.name
        );
        if (stackIconUri) {
          config.sfxIconBase64 = stackIconUri;
        }
      }
      return cloneboxApi.packBundle({ config });
    };

    void invokePack()
      .then((res) => {
        const store = useJobStore.getState();
        const donePayload = {
          jobId: generatedJobId,
          inProgress: false,
          paused: false,
          priority: jobPriority,
          compressionPolicy,
          compressionLevel,
          computeBackend,
          packageName: config.packageName,
          outputPath: res.packagePath || config.outputPath,
          result: res,
          error: null,
        };
        if (typeof store.upsertPackSession === 'function') {
          store.upsertPackSession(generatedJobId, donePayload);
        } else {
          store.setPackSession?.(donePayload);
        }
        store.addToast({
          title: copy.step4.completedTitle,
          description: res.packagePath,
          variant: 'success',
          route: '/pack',
        });
        sendDesktopNotificationIfEnabled({
          title: copy.step4.completedTitle,
          body: res.packagePath || config.packageName,
          route: '/pack',
        });
      })
      .catch((err) => {
        const msg = err instanceof Error ? err.message : String(err);
        const store = useJobStore.getState();
        const errPayload = {
          jobId: generatedJobId,
          inProgress: false,
          paused: false,
          priority: jobPriority,
          compressionPolicy,
          compressionLevel,
          computeBackend,
          packageName: config.packageName,
          outputPath: config.outputPath,
          result: null,
          error: msg,
        };
        if (typeof store.upsertPackSession === 'function') {
          store.upsertPackSession(generatedJobId, errPayload);
        } else {
          store.setPackSession?.(errPayload);
        }
        store.addToast({
          title: copy.step4.failedTitle,
          description: msg,
          variant: 'danger',
          route: '/pack',
        });
        sendDesktopNotificationIfEnabled({
          title: copy.step4.failedTitle,
          body: msg,
          route: '/pack',
        });
      });
  };

  const handleStartNewParallelPack = () => {
    // Keep existing running packs alive in packSessions while resetting the wizard form
    userStartedNewParallelWizardRef.current = true;
    userEditedNameRef.current = false;
    userEditedPathRef.current = false;
    setSelectedAppIds([]);
    setExtraPaths([]);
    setExtraRegistryKeys([]);
    setExtraEnvVars([]);
    setSelectedMemorySubkeys({});
    setAppLayerSelections({});
    setPostPackCleanupMode('none');
    setLocalProgress(null);
    setPackageName('clonebox-bundle');
    setOutputPath(
      vaultDir ? joinWindowsPath(vaultDir, 'clonebox-bundle.clonebox') : 'clonebox-bundle.clonebox'
    );
    setCurrentStep(1);
    setHandoffMode('full');
  };

  const handleResetWizard = () => {
    userStartedNewParallelWizardRef.current = false;
    setPackSession?.(null);
    setLocalProgress(null);
    setPostPackCleanupMode('none');
    setCurrentStep(1);
    setHandoffMode('full');
  };

  const handleDismissSession = (jobId: string) => {
    removePackSession?.(jobId);
    const st = useJobStore.getState();
    const remaining = Object.keys(st.packSessions).length;
    if (remaining === 0) {
      userStartedNewParallelWizardRef.current = false;
      setPackSession?.(null);
      setLocalProgress(null);
      setPostPackCleanupMode('none');
      if (st.activeJob?.jobType === 'pack' && st.activeJob.jobId === jobId) {
        st.clearActiveJob();
      }
      setCurrentStep(1);
    }
  };

  // Consume drag-and-drop apps/folders routed into Pack Wizard (including parallel pack when on Step 4)
  useEffect(() => {
    if (!pendingPackDrop) return;
    const drop = pendingPackDrop;
    setPendingPackDrop?.(null);
    if (drop.appIds.length === 0 && drop.extraPaths.length === 0) return;

    if (currentStep === 4) {
      userStartedNewParallelWizardRef.current = true;
      userEditedNameRef.current = false;
      userEditedPathRef.current = false;
      setSelectedAppIds(Array.from(new Set(drop.appIds)));
      setExtraPaths(Array.from(new Set(drop.extraPaths)));
      setExtraRegistryKeys([]);
      setExtraEnvVars([]);
      setSelectedMemorySubkeys({});
      setAppLayerSelections({});
      setLocalProgress(null);
      setPackageName('clonebox-bundle');
      setOutputPath(
        vaultDir ? joinWindowsPath(vaultDir, 'clonebox-bundle.clonebox') : 'clonebox-bundle.clonebox'
      );
      setCurrentStep(1);
      setHandoffMode('full');
    } else {
      if (drop.appIds.length > 0) {
        setSelectedAppIds((prev) => Array.from(new Set([...prev, ...drop.appIds])));
      }
      if (drop.extraPaths.length > 0) {
        setExtraPaths((prev) => Array.from(new Set([...prev, ...drop.extraPaths])));
      }
    }
  }, [pendingPackDrop, setPendingPackDrop, currentStep, vaultDir]);

  return (
    <div className="space-y-4 pb-8 min-w-0">
      {/* Header */}
      <div className="flex flex-col sm:flex-row sm:items-center justify-between gap-2">
        <div className="min-w-0">
          <h1 className="text-lg sm:text-xl font-extrabold text-[var(--color-title,#0E284D)] truncate">
            {t.pages.pack.title}
          </h1>
          <p className="text-xs sm:text-sm text-[var(--color-muted,#475E7A)] mt-1">
            {t.pages.pack.subtitle}
          </p>
        </div>

        <Badge variant={handoffMode === 'memory_only' ? 'warning' : 'primary'} className="self-start sm:self-center">
          {handoffMode === 'memory_only' ? (
            <>
              <Database className="w-3.5 h-3.5" />
              <span>{copy.nav.memoryModeBadge}</span>
            </>
          ) : (
            <>
              <PackagePlus className="w-3.5 h-3.5" />
              <span>{copy.nav.fullModeBadge}</span>
            </>
          )}
        </Badge>
      </div>

      {/* Active background packs strip when creating another bundle */}
      {currentStep < 4 && runningPackCount > 0 && (
        <Card className="p-3 border-[#00A0FF]/40 bg-[#00A0FF]/[0.06] flex flex-wrap items-center justify-between gap-2">
          <span className="text-xs font-bold text-[var(--color-title,#0E284D)]">
            {isRtl
              ? `تعمل حالياً ${runningPackCount} حزمة تغليف في الخلفية`
              : `${runningPackCount} pack job(s) running in the background`}
          </span>
          <Button
            variant="outline"
            size="sm"
            onClick={() => {
              userStartedNewParallelWizardRef.current = false;
              setCurrentStep(4);
            }}
          >
            <span>{isRtl ? 'عرض شاشة التقدم' : 'View Queue'}</span>
          </Button>
        </Card>
      )}

      {/* 4-Step Stepper */}
      <Card className="p-3 sm:p-4" data-tour="pack-stepper">
        <div className="grid grid-cols-2 sm:grid-cols-4 gap-2">
          {copy.steps.map((step) => {
            const stepNum = step.id as 1 | 2 | 3 | 4;
            const isActive = currentStep === stepNum;
            const isDone = currentStep > stepNum || (stepNum === 4 && Boolean(packResult));
            const isClickable =
              stepNum < currentStep && !isPackRunning && currentStep !== 4;

            return (
              <button
                key={step.id}
                type="button"
                disabled={!isClickable && !isActive}
                onClick={() => {
                  if (isClickable) setCurrentStep(stepNum);
                }}
                className={`flex items-center gap-2.5 px-3 py-2.5 rounded-xl border text-start transition-all min-w-0 ${
                  isActive
                    ? 'border-[var(--color-primary,#00A0FF)] bg-[#00A0FF]/10 text-[var(--color-title,#0E284D)] shadow-xs'
                    : isDone
                      ? 'border-emerald-500/35 bg-emerald-500/10 text-emerald-700 dark:text-emerald-300'
                      : 'border-[var(--surface-border,#DDE7F3)] text-[var(--color-muted,#475E7A)] opacity-75'
                }`}
              >
                <span
                  className={`w-6 h-6 rounded-lg flex items-center justify-center text-xs font-extrabold shrink-0 ${
                    isActive
                      ? 'bg-[var(--color-primary,#00A0FF)] text-white'
                      : isDone
                        ? 'bg-emerald-500 text-white'
                        : 'bg-slate-200 dark:bg-slate-800 text-[var(--color-muted,#475E7A)]'
                  }`}
                >
                  {isDone ? <Check className="w-3.5 h-3.5" /> : step.id}
                </span>
                <span className="text-xs font-bold truncate">{step.title}</span>
              </button>
            );
          })}
        </div>
      </Card>

      {/* Active Step Content */}
      {currentStep === 1 && (
        <StepComponents
          selectedAppIds={selectedAppIds}
          onChangeSelectedAppIds={setSelectedAppIds}
          includeLinkedComponents={includeLinkedComponents}
          onToggleIncludeLinked={setIncludeLinkedComponents}
          suggestedLinkedIds={suggestedLinkedIds}
          extraPaths={extraPaths}
          onChangeExtraPaths={setExtraPaths}
          extraRegistryKeys={extraRegistryKeys}
          onChangeExtraRegistryKeys={setExtraRegistryKeys}
          extraEnvVars={extraEnvVars}
          onChangeExtraEnvVars={setExtraEnvVars}
          installedApps={installedApps}
          devStacks={devStacks}
          isLoadingCatalog={appsQuery.isPending || stacksQuery.isPending}
          onAddCustomApp={async (app) => {
            await addCustomAppMutation.mutateAsync(app);
          }}
          isAddingCustomApp={addCustomAppMutation.isPending}
        />
      )}

      {currentStep === 2 && (
        <div className="space-y-4">
          <StepLayers
          footprints={footprints}
          isLoadingFootprints={footprintQuery.isPending}
          includeRuntime={includeRuntime}
          onChangeIncludeRuntime={(v) => {
            setIncludeRuntime(v);
            setAppLayerSelections((prev) => {
              const next: Record<string, AppLayerSelection> = {};
              const allIds = new Set([...effectiveAppIds, ...Object.keys(prev)]);
              for (const id of allIds) {
                const cur = prev[id];
                next[id] = {
                  includeRuntime: v,
                  includeCache: cur?.includeCache ?? includeCache,
                  includeRegistry: cur?.includeRegistry ?? true,
                  includeShortcuts: v,
                  ...(cur?.selectedMemorySubkeys !== undefined
                    ? { selectedMemorySubkeys: cur.selectedMemorySubkeys }
                    : {}),
                };
              }
              return next;
            });
            setHandoffMode(v || includeCache ? 'full' : 'memory_only');
          }}
          includeCache={includeCache}
          onChangeIncludeCache={(v) => {
            setIncludeCache(v);
            setAppLayerSelections((prev) => {
              const next: Record<string, AppLayerSelection> = {};
              const allIds = new Set([...effectiveAppIds, ...Object.keys(prev)]);
              for (const id of allIds) {
                const cur = prev[id];
                next[id] = {
                  includeRuntime: cur?.includeRuntime ?? includeRuntime,
                  includeCache: v,
                  includeRegistry: cur?.includeRegistry ?? true,
                  includeShortcuts: cur?.includeShortcuts ?? (cur?.includeRuntime ?? includeRuntime),
                  ...(cur?.selectedMemorySubkeys !== undefined
                    ? { selectedMemorySubkeys: cur.selectedMemorySubkeys }
                    : {}),
                };
              }
              return next;
            });
            setHandoffMode(includeRuntime || v ? 'full' : 'memory_only');
          }}
          includeLinkedComponents={includeLinkedComponents}
          onChangeIncludeLinked={setIncludeLinkedComponents}
          includeRuntimeSnapshot={includeRuntimeSnapshot}
          onChangeIncludeSnapshot={setIncludeRuntimeSnapshot}
          selectedMemorySubkeys={selectedMemorySubkeys}
          onChangeSelectedMemorySubkeys={setSelectedMemorySubkeys}
          appLayerSelections={appLayerSelections}
          onChangeAppLayerSelection={(appId, nextSel) =>
            setAppLayerSelections((prev) => ({ ...prev, [appId]: nextSel }))
          }
          exclusionGlobs={exclusionGlobs}
          onChangeExclusionGlobs={setExclusionGlobs}
          compressionLevel={compressionLevel}
          footprintOverrides={footprintOverrides}
          onEditMemoryPath={handleEditMemoryPath}
          onExcludeLayerPath={handleExcludeLayerPath}
          onAddCustomLayerPath={handleAddCustomLayerPath}
          onRestoreExcludedPaths={handleRestoreExcludedPaths}
          onSaveAppPathOverride={handleSaveAppPathOverride}
          savingOverrideAppId={savingOverrideAppId}
          browserDiscoveries={browserProfilesQuery.data ?? []}
          browserPasswordCsvPaths={browserPasswordCsvPaths}
          onBrowserPasswordCsvChange={(profileKey, csvPath) =>
            setBrowserPasswordCsvPaths((prev) => ({ ...prev, [profileKey]: csvPath }))
          }
        />
        {devStacks.some(
          (s) =>
            selectedAppIds.includes(s.id) &&
            (s.recipeId === 'docker' ||
              s.name.toLowerCase().includes('docker') ||
              s.name.toLowerCase().includes('wsl'))
        ) && <WslDistrosCard language={language} mode="export" />}
        </div>
      )}

      {currentStep === 3 && (
        <StepSecurity
          packageName={packageName}
          onChangePackageName={handlePackageNameChange}
          outputPath={outputPath}
          onChangeOutputPath={handleOutputPathChange}
          compressionLevel={compressionLevel}
          onChangeCompressionLevel={setCompressionLevel}
          encryptWithPassword={encryptWithPassword}
          onToggleEncryption={setEncryptWithPassword}
          password={password}
          onChangePassword={setPassword}
          confirmPassword={confirmPassword}
          onChangeConfirmPassword={setConfirmPassword}
          outputMode={outputMode}
          onChangeOutputMode={handleOutputModeChange}
          oversizeAutoSwitched={oversizeAutoSwitched}
          targetPathsForGuard={targetPathsForGuard}
          uncompressedBreakdown={uncompressedBreakdown}
          drives={drives}
          turboMode={turboMode}
          onToggleTurboMode={setTurboMode}
          compressionPolicy={compressionPolicy}
          onChangeCompressionPolicy={setCompressionPolicy}
          computeBackend={computeBackend}
          onChangeComputeBackend={setComputeBackend}
          jobPriority={jobPriority}
          onChangeJobPriority={setJobPriority}
          sampleAppIds={effectiveAppIds}
          sampleExtraPaths={extraPaths}
          includeRuntime={includeRuntime}
          includeCache={includeCache}
          exclusionGlobs={exclusionGlobs}
          reservedBytesOnDrive={activeDriveStats.reservedBytes}
          activeJobsOnSameDrive={activeDriveStats.activeCount}
          runningSelectedApps={runningSelectedApps}
          createSystemRestorePoint={createSystemRestorePoint}
          onToggleCreateSystemRestorePoint={setCreateSystemRestorePoint}
          backupEnvBeforePack={backupEnvBeforePack}
          onToggleBackupEnvBeforePack={setBackupEnvBeforePack}
          postPackCleanupMode={postPackCleanupMode}
          onChangePostPackCleanupMode={setPostPackCleanupMode}
        />
      )}

      {currentStep === 4 && (
        <StepProgress
          isPacking={isPackRunning}
          liveProgress={effectiveLiveProgress}
          packResult={packResult}
          packError={packError}
          packageName={packSession?.packageName}
          outputPath={packSession?.outputPath}
          sessions={allPackSessions}
          onRetry={startPacking}
          onBackToSettings={() => {
            setPackSession?.(null);
            setLocalProgress(null);
            setCurrentStep(canGoStep2 ? 3 : 1);
          }}
          onResetWizard={handleResetWizard}
          onStartNewParallelPack={handleStartNewParallelPack}
          onDismissSession={handleDismissSession}
        />
      )}

      {/* Wizard Footer Navigation (Steps 1-3) */}
      {currentStep < 4 && (
        <Card className="p-3.5 sm:p-4 flex items-center justify-between gap-3">
          <div>
            {currentStep > 1 && (
              <Button
                variant="outline"
                size="md"
                onClick={() => setCurrentStep((s) => (s > 1 ? ((s - 1) as 1 | 2 | 3) : s))}
              >
                {isRtl ? (
                  <ArrowRight className="w-4 h-4" />
                ) : (
                  <ArrowLeft className="w-4 h-4" />
                )}
                <span>{copy.nav.back}</span>
              </Button>
            )}
          </div>

          <div className="flex items-center gap-2">
            {currentStep < 3 ? (
              <Button
                variant="primary"
                size="md"
                disabled={currentStep === 1 && !canGoStep2}
                onClick={() => setCurrentStep((s) => (s < 3 ? ((s + 1) as 2 | 3) : s))}
              >
                <span>{copy.nav.next}</span>
                {isRtl ? (
                  <ArrowLeft className="w-4 h-4" />
                ) : (
                  <ArrowRight className="w-4 h-4" />
                )}
              </Button>
            ) : (
              <Button
                variant="primary"
                size="md"
                disabled={!canStartPack}
                onClick={startPacking}
              >
                <PackageCheck className="w-4 h-4" />
                <span>{copy.nav.startPack}</span>
              </Button>
            )}
          </div>
        </Card>
      )}
    </div>
  );
};

export default PackPage;
