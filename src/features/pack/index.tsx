import React, { useEffect, useMemo, useRef, useState } from 'react';
import { useQuery } from '@tanstack/react-query';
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
import { useUIStore } from '@/core/store/useUIStore';
import { useJobStore } from '@/core/store/useJobStore';
import { getTranslations } from '@/core/i18n/translations';
import type { JobProgressEvent, PackConfig, PackOutputMode, PackResult } from '@/types/clonebox';
import { StepComponents } from './StepComponents';
import { StepLayers } from './StepLayers';
import { StepSecurity } from './StepSecurity';
import { StepProgress } from './StepProgress';
import {
  clearPackHandoff,
  DEFAULT_EXCLUSION_GLOBS,
  getPackCopy,
  joinWindowsPath,
  peekPackHandoff,
  sanitizePackageName,
} from './utils';

export const PackPage: React.FC = () => {
  const language = useUIStore((s) => s.language);
  const isRtl = language === 'ar';
  const t = getTranslations(language);
  const copy = getPackCopy(language);
  const addToast = useJobStore((s) => s.addToast);
  const globalActiveJob = useJobStore((s) => s.activeJob);
  const recentJobs = useJobStore((s) => s.recentJobs);
  const packSession = useJobStore((s) => s.packSession ?? null);
  const setPackSession = useJobStore((s) => s.setPackSession);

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
  const [exclusionGlobs, setExclusionGlobs] = useState<string[]>(DEFAULT_EXCLUSION_GLOBS);

  // Step 3 state
  const [packageName, setPackageName] = useState<string>('clonebox-bundle');
  const [outputPath, setOutputPath] = useState<string>('clonebox-bundle.clonebox');
  const [compressionLevel, setCompressionLevel] = useState<number>(9);
  const [encryptWithPassword, setEncryptWithPassword] = useState<boolean>(false);
  const [password, setPassword] = useState<string>('');
  const [confirmPassword, setConfirmPassword] = useState<string>('');
  const [outputMode, setOutputMode] = useState<PackOutputMode>('clonebox_only');
  const exportSfxExe = outputMode === 'exe_only' || outputMode === 'both';

  const applyOutputExtension = (rawPath: string, mode: PackOutputMode): string => {
    const trimmed = rawPath.trim();
    if (!trimmed) return trimmed;
    const desiredExt = mode === 'exe_only' ? '.exe' : '.clonebox';
    if (/\.(clonebox|exe)$/i.test(trimmed)) {
      return trimmed.replace(/\.(clonebox|exe)$/i, desiredExt);
    }
    return `${trimmed}${desiredExt}`;
  };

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
    queryKey: ['explorer', 'installed-apps'],
    queryFn: () => cloneboxApi.scanInstalledApps(),
  });

  const stacksQuery = useQuery({
    queryKey: ['explorer', 'dev-stacks'],
    queryFn: () => cloneboxApi.scanDevStacks(),
  });

  const installedApps = appsQuery.data ?? [];
  const devStacks = stacksQuery.data ?? [];
  const vaultDir = settingsQuery.data?.vaultDir || '';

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
    if (Array.isArray(settings.customExclusionGlobs) && settings.customExclusionGlobs.length > 0) {
      setExclusionGlobs(
        Array.from(new Set([...DEFAULT_EXCLUSION_GLOBS, ...settings.customExclusionGlobs]))
      );
    }
    if (settings.vaultDir && !userEditedPathRef.current) {
      const ext = outputMode === 'exe_only' ? 'exe' : 'clonebox';
      const fileName = `${sanitizePackageName(packageName)}.${ext}`;
      setOutputPath(joinWindowsPath(settings.vaultDir, fileName));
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
      const ext = outputMode === 'exe_only' ? 'exe' : 'clonebox';
      const fileName = `${nextName}.${ext}`;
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

  const footprintQuery = useQuery({
    queryKey: ['pack', 'footprint', effectiveAppIds],
    queryFn: () => cloneboxApi.inspectAppFootprint({ appIds: effectiveAppIds }),
    enabled: effectiveAppIds.length > 0,
    staleTime: 1000 * 60 * 3,
  });

  const footprints = footprintQuery.data ?? [];

  // Initialize default memory subkeys for newly inspected apps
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
  }, [footprints, handoffMode]);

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
      if (includeRuntime && fp.installLocation) set.add(fp.installLocation);
      const selectedSubs = new Set(selectedMemorySubkeys[fp.appId] ?? []);
      for (const mem of fp.memoryItems) {
        if (selectedSubs.has(mem.subkey) && mem.path) {
          set.add(mem.path);
        }
      }
      if (includeCache) {
        for (const c of fp.cachePaths) {
          if (c.path) set.add(c.path);
        }
      }
    }
    return Array.from(set);
  }, [footprints, extraPaths, includeRuntime, includeCache, selectedMemorySubkeys]);

  const uncompressedBreakdown = useMemo(() => {
    let runtimeBytes = 0;
    let memoryBytes = 0;
    let cacheBytes = 0;
    for (const fp of footprints) {
      if (includeRuntime) {
        runtimeBytes += fp.runtimeSizeBytes || 0;
      }
      const selectedSubs = new Set(selectedMemorySubkeys[fp.appId] ?? []);
      for (const mem of fp.memoryItems) {
        if (selectedSubs.has(mem.subkey)) {
          memoryBytes += mem.sizeBytes || 0;
        }
      }
      if (includeCache) {
        for (const c of fp.cachePaths) {
          cacheBytes += c.sizeBytes || 0;
        }
      }
    }
    const totalBytes = runtimeBytes + memoryBytes + cacheBytes;
    return { totalBytes, runtimeBytes, memoryBytes, cacheBytes };
  }, [footprints, includeRuntime, selectedMemorySubkeys, includeCache]);

  const isPackRunning = Boolean(packSession?.inProgress) || globalActiveJob?.jobType === 'pack';
  const packResult: PackResult | null = packSession?.result ?? null;
  const packError: string | null = packSession?.error ?? null;

  useEffect(() => {
    if (isPackRunning) {
      setCurrentStep(4);
    }
  }, [isPackRunning]);

  const handlePackageNameChange = (name: string) => {
    userEditedNameRef.current = true;
    setPackageName(name);
    if (!userEditedPathRef.current) {
      const ext = outputMode === 'exe_only' ? 'exe' : 'clonebox';
      const fileName = `${sanitizePackageName(name)}.${ext}`;
      setOutputPath(vaultDir ? joinWindowsPath(vaultDir, fileName) : fileName);
    }
  };

  const handleOutputPathChange = (path: string) => {
    userEditedPathRef.current = true;
    setOutputPath(path);
  };

  const handleOutputModeChange = (mode: PackOutputMode) => {
    setOutputMode(mode);
    setOutputPath((prev) => applyOutputExtension(prev, mode));
  };

  const canGoStep2 = selectedAppIds.length > 0 || extraPaths.length > 0;
  const isPasswordInvalid =
    encryptWithPassword && (password.trim().length === 0 || password !== confirmPassword);
  const canStartPack =
    canGoStep2 &&
    packageName.trim().length > 0 &&
    outputPath.trim().length > 0 &&
    !isPasswordInvalid;

  const startPacking = () => {
    if (!canStartPack) {
      addToast({
        title: t.common.error,
        description: copy.step3.validationMissingPath,
        variant: 'warning',
      });
      return;
    }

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
    };

    setLocalProgress(null);
    setCurrentStep(4);
    setPackSession?.({
      inProgress: true,
      packageName: config.packageName,
      outputPath: config.outputPath,
      result: null,
      error: null,
    });

    void cloneboxApi
      .packBundle({ config })
      .then((res) => {
        const store = useJobStore.getState();
        store.setPackSession?.({
          inProgress: false,
          packageName: config.packageName,
          outputPath: res.packagePath || config.outputPath,
          result: res,
          error: null,
        });
        store.addToast({
          title: copy.step4.completedTitle,
          description: res.packagePath,
          variant: 'success',
          route: '/pack',
        });
      })
      .catch((err) => {
        const msg = err instanceof Error ? err.message : String(err);
        const store = useJobStore.getState();
        store.setPackSession?.({
          inProgress: false,
          packageName: config.packageName,
          outputPath: config.outputPath,
          result: null,
          error: msg,
        });
        store.addToast({
          title: copy.step4.failedTitle,
          description: msg,
          variant: 'danger',
          route: '/pack',
        });
      });
  };

  const handleResetWizard = () => {
    setPackSession?.(null);
    setLocalProgress(null);
    setCurrentStep(1);
    setHandoffMode('full');
  };

  const effectiveLiveProgress =
    localProgress ??
    (globalActiveJob?.jobType === 'pack' ? globalActiveJob : null) ??
    (packSession && !packSession.inProgress && packSession.error
      ? recentJobs.find((j) => j.jobType === 'pack') ?? null
      : null);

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
        />
      )}

      {currentStep === 2 && (
        <StepLayers
          footprints={footprints}
          isLoadingFootprints={footprintQuery.isPending}
          includeRuntime={includeRuntime}
          onChangeIncludeRuntime={(v) => {
            setIncludeRuntime(v);
            setHandoffMode(v || includeCache ? 'full' : 'memory_only');
          }}
          includeCache={includeCache}
          onChangeIncludeCache={(v) => {
            setIncludeCache(v);
            setHandoffMode(includeRuntime || v ? 'full' : 'memory_only');
          }}
          includeLinkedComponents={includeLinkedComponents}
          onChangeIncludeLinked={setIncludeLinkedComponents}
          includeRuntimeSnapshot={includeRuntimeSnapshot}
          onChangeIncludeSnapshot={setIncludeRuntimeSnapshot}
          selectedMemorySubkeys={selectedMemorySubkeys}
          onChangeSelectedMemorySubkeys={setSelectedMemorySubkeys}
          exclusionGlobs={exclusionGlobs}
          onChangeExclusionGlobs={setExclusionGlobs}
          compressionLevel={compressionLevel}
        />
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
          targetPathsForGuard={targetPathsForGuard}
          uncompressedBreakdown={uncompressedBreakdown}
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
          onRetry={startPacking}
          onBackToSettings={() => {
            setPackSession?.(null);
            setLocalProgress(null);
            setCurrentStep(canGoStep2 ? 3 : 1);
          }}
          onResetWizard={handleResetWizard}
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
