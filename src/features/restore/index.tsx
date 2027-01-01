import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useNavigate } from '@tanstack/react-router';
import { useQuery } from '@tanstack/react-query';
import { open as openDialog } from '@tauri-apps/plugin-dialog';
import { getCurrentWebviewWindow } from '@tauri-apps/api/webviewWindow';
import {
  AlertTriangle,
  Archive,
  ArrowLeft,
  ArrowRight,
  Check,
  FileArchive,
  FolderCheck,
  FolderOpen,
  FolderSearch,
  Loader2,
  Lock,
  Play,
  UploadCloud,
} from 'lucide-react';
import { Badge, Button, Card, Input, cn } from '@/shared/ui';
import { useUIStore } from '@/core/store/useUIStore';
import { useJobStore } from '@/core/store/useJobStore';
import { getTranslations } from '@/core/i18n/translations';
import { cloneboxApi, isTauriRuntime } from '@/core/ipc/cloneboxApi';
import { sendDesktopNotificationIfEnabled } from '@/core/utils/desktopNotify';
import type {
  AppLayerSelection,
  ArchiveCleanupMode,
  ConflictPolicy,
  HealthCheckItem,
  HealthCheckResult,
  PackageAppSummary,
  PackageInspection,
  PreflightReport,
  RestoreConfig,
  RestoreMode,
  RestoreResult,
  SfxBootstrapInfo,
  UacRestoreWizardResumeState,
  UacResumeState,
} from '@/types/clonebox';
import { isPasswordErrorMessage, restoreTexts } from './restoreI18n';
import { PasswordModal } from './components/PasswordModal';
import { Step1PackageMode } from './components/Step1PackageMode';
import { Step2HeavyPaths } from './components/Step2HeavyPaths';
import { Step3Preflight } from './components/Step3Preflight';
import { Step4Execution } from './components/Step4Execution';

const RESTORE_HANDOFF_KEY = 'clonebox:restore-handoff';

interface RestoreHandoffPayload {
  path: string;
  mode?: RestoreMode;
}

export interface RestoreWizardViewProps {
  standaloneSfxBootstrap?: SfxBootstrapInfo;
  onNavigateToVault?: () => void;
}

export const RestoreWizardView: React.FC<RestoreWizardViewProps> = ({
  standaloneSfxBootstrap,
  onNavigateToVault,
}) => {
  const standaloneSfxMode = Boolean(standaloneSfxBootstrap?.packagePath);
  const language = useUIStore((s) => s.language);
  const t = getTranslations(language);
  const txt = restoreTexts[language];
  const isRtl = language === 'ar';

  const activeJob = useJobStore((s) => s.activeJob);
  const restoreSession = useJobStore((s) => s.restoreSession ?? null);
  const setRestoreSession = useJobStore((s) => s.setRestoreSession);
  const pendingPackagePath = useJobStore((s) => s.pendingPackagePath);
  const setPendingPackagePath = useJobStore((s) => s.setPendingPackagePath);
  const pendingUacResume = useJobStore((s) => s.pendingUacResume);
  const setPendingUacResume = useJobStore((s) => s.setPendingUacResume);
  const addToast = useJobStore((s) => s.addToast);

  // Package & inspection state
  const [pathInput, setPathInput] = useState('');
  const [packagePath, setPackagePath] = useState('');
  const [packagePassword, setPackagePassword] = useState<string>('');
  const [inspection, setInspection] = useState<PackageInspection | null>(null);
  const [inspecting, setInspecting] = useState(false);
  const [inspectError, setInspectError] = useState<string | null>(null);
  const [isDraggingOver, setIsDraggingOver] = useState(false);
  const [convertingOversize, setConvertingOversize] = useState(false);
  const [convertedFolderPath, setConvertedFolderPath] = useState<string | null>(null);

  // Password modal state
  const [passwordModalOpen, setPasswordModalOpen] = useState(false);
  const [pendingAuthPath, setPendingAuthPath] = useState('');
  const [pendingAuthMode, setPendingAuthMode] = useState<RestoreMode | undefined>(undefined);
  const [passwordError, setPasswordError] = useState<string | null>(null);
  const [unlocking, setUnlocking] = useState(false);

  // Wizard step & RestoreConfig state
  const [currentStep, setCurrentStep] = useState<1 | 2 | 3 | 4>(1);
  const [mode, setMode] = useState<RestoreMode>('full');
  const [selectedAppIds, setSelectedAppIds] = useState<string[]>([]);
  const [includeRuntime, setIncludeRuntime] = useState(true);
  const [includeCache, setIncludeCache] = useState(true);
  const [selectedMemorySubkeys, setSelectedMemorySubkeys] = useState<Record<string, string[]>>({});
  const [appLayerSelections, setAppLayerSelections] = useState<Record<string, AppLayerSelection>>(
    {}
  );
  const [heavyDirOverrides, setHeavyDirOverrides] = useState<Record<string, string>>({});
  const [installRootOverrides, setInstallRootOverrides] = useState<Record<string, string>>({});
  const [memoryDirOverrides, setMemoryDirOverrides] = useState<Record<string, string>>({});
  const [linkRelocatedPaths, setLinkRelocatedPaths] = useState(true);
  const [conflictPolicy, setConflictPolicy] = useState<ConflictPolicy>('overwrite_with_backup');
  const [updateEnv, setUpdateEnv] = useState(true);
  const [rebuildShortcuts, setRebuildShortcuts] = useState(true);
  const [archiveCleanupMode, setArchiveCleanupMode] = useState<ArchiveCleanupMode>('keep');
  const [streamingConfirmed, setStreamingConfirmed] = useState(false);
  const [createSystemRestorePoint, setCreateSystemRestorePoint] = useState(true);
  const [backupEnvBeforeRestore, setBackupEnvBeforeRestore] = useState(true);

  // Step 3 Preflight state
  const [preflightReport, setPreflightReport] = useState<PreflightReport | null>(null);
  const [preflightLoading, setPreflightLoading] = useState(false);
  const [preflightError, setPreflightError] = useState<string | null>(null);
  const [elevating, setElevating] = useState(false);
  const [terminating, setTerminating] = useState(false);

  // Step 4 Execution & Health Checks state
  const [restoring, setRestoring] = useState(false);
  const [cancelling, setCancelling] = useState(false);
  const [restoreResult, setRestoreResult] = useState<RestoreResult | null>(null);
  const [restoreError, setRestoreError] = useState<string | null>(null);
  const [healthCheckResults, setHealthCheckResults] = useState<HealthCheckResult[]>([]);
  const [runningHealthChecks, setRunningHealthChecks] = useState(false);
  const [autoRepairing, setAutoRepairing] = useState(false);

  const isRestoreJobActive =
    activeJob?.jobType === 'restore' || activeJob?.jobType === 'cache_merge';
  const isRestoringActive =
    restoring || Boolean(restoreSession?.inProgress) || isRestoreJobActive;
  const effectiveRestoreResult = restoreResult ?? restoreSession?.result ?? null;
  const effectiveRestoreError = restoreError ?? restoreSession?.error ?? null;
  const showPersistedExecutionView =
    !inspection?.manifest &&
    (isRestoringActive || Boolean(effectiveRestoreResult) || Boolean(effectiveRestoreError));

  useEffect(() => {
    if (isRestoringActive && inspection?.manifest) {
      setCurrentStep(4);
    }
  }, [isRestoringActive, inspection?.manifest]);

  const handoffConsumedRef = useRef(false);
  const pendingResumeRef = useRef<UacRestoreWizardResumeState | null>(null);

  const drivesQuery = useQuery({
    queryKey: ['clonebox-system-drives'],
    queryFn: () => cloneboxApi.getSystemDrives(),
    enabled: Boolean(inspection?.manifest),
    retry: false,
    staleTime: 30_000,
  });

  const buildDefaultAppSelections = useCallback(
    (
      apps: PackageAppSummary[],
      incRuntime: boolean,
      incCache: boolean,
      memMap: Record<string, string[]>,
      incRegistry = true,
      incShortcuts = incRuntime
    ): Record<string, AppLayerSelection> => {
      const next: Record<string, AppLayerSelection> = {};
      for (const app of apps) {
        next[app.id] = {
          includeRuntime: incRuntime,
          includeCache: incCache,
          includeRegistry: incRegistry,
          includeShortcuts: incShortcuts,
          ...(memMap[app.id] ? { selectedMemorySubkeys: memMap[app.id] } : {}),
        };
      }
      return next;
    },
    []
  );

  const applyModeDefaults = useCallback(
    (nextMode: RestoreMode) => {
      setMode(nextMode);
      const apps = inspection?.manifest?.apps ?? [];
      if (nextMode === 'full') {
        setIncludeRuntime(true);
        setIncludeCache(true);
        if (apps.length > 0) {
          setAppLayerSelections(
            buildDefaultAppSelections(apps, true, true, selectedMemorySubkeys, true, true)
          );
        }
      } else if (nextMode === 'memory_only') {
        setIncludeRuntime(false);
        setIncludeCache(false);
        if (apps.length > 0) {
          setAppLayerSelections(
            buildDefaultAppSelections(apps, false, false, selectedMemorySubkeys, true, false)
          );
        }
      } else if (nextMode === 'cache_merge') {
        setIncludeRuntime(false);
        setIncludeCache(true);
        if (apps.length > 0) {
          setAppLayerSelections(
            buildDefaultAppSelections(apps, false, true, selectedMemorySubkeys, false, false)
          );
        }
      } else if (apps.length > 0) {
        setAppLayerSelections((prev) => {
          const next = { ...prev };
          for (const app of apps) {
            if (!next[app.id]) {
              next[app.id] = {
                includeRuntime,
                includeCache,
                includeRegistry: true,
                includeShortcuts: includeRuntime,
                ...(selectedMemorySubkeys[app.id]
                  ? { selectedMemorySubkeys: selectedMemorySubkeys[app.id] }
                  : {}),
              };
            }
          }
          return next;
        });
      }
    },
    [
      buildDefaultAppSelections,
      includeCache,
      includeRuntime,
      inspection?.manifest?.apps,
      selectedMemorySubkeys,
    ]
  );

  const hydrateFromInspection = useCallback(
    (
      data: PackageInspection,
      passwordUsed: string,
      preferredMode?: RestoreMode,
      resumeOverride?: UacRestoreWizardResumeState
    ) => {
      setInspection(data);
      setPackagePath(data.path);
      setPathInput(data.path);
      setPackagePassword(passwordUsed);
      setInspectError(null);
      setConvertedFolderPath(null);
      setCurrentStep(resumeOverride?.currentStep ?? 1);
      setPreflightReport(null);
      setPreflightError(null);
      setRestoreResult(null);
      setRestoreError(null);
      setRestoreSession?.(null);
      setHealthCheckResults([]);
      setHeavyDirOverrides(resumeOverride?.heavyDirOverrides ?? {});
      setInstallRootOverrides(resumeOverride?.installRootOverrides ?? {});
      setMemoryDirOverrides(resumeOverride?.memoryDirOverrides ?? {});
      setLinkRelocatedPaths(resumeOverride?.linkRelocatedPaths ?? true);
      setUpdateEnv(resumeOverride?.updateEnv ?? true);
      setRebuildShortcuts(resumeOverride?.rebuildShortcuts ?? true);
      setArchiveCleanupMode(resumeOverride?.archiveCleanupMode ?? 'keep');
      setStreamingConfirmed(false);
      setCreateSystemRestorePoint(resumeOverride?.createSystemRestorePoint ?? true);
      setBackupEnvBeforeRestore(resumeOverride?.backupEnvBeforeRestore ?? true);

      const manifest = data.manifest;
      let resolvedMemMap: Record<string, string[]> = resumeOverride?.selectedMemorySubkeys ?? {};
      if (manifest) {
        setSelectedAppIds(
          resumeOverride?.selectedAppIds?.length
            ? resumeOverride.selectedAppIds
            : manifest.apps.map((a) => a.id)
        );

        const memMap: Record<string, string[]> = {};
        for (const blk of data.blocks) {
          if (blk.layer === 'memory' && blk.subkey) {
            if (!memMap[blk.appId]) memMap[blk.appId] = [];
            if (!memMap[blk.appId].includes(blk.subkey)) {
              memMap[blk.appId].push(blk.subkey);
            }
          }
        }
        resolvedMemMap = resumeOverride?.selectedMemorySubkeys ?? memMap;
        setSelectedMemorySubkeys(resolvedMemMap);
      } else {
        setSelectedAppIds(resumeOverride?.selectedAppIds ?? []);
        setSelectedMemorySubkeys(resolvedMemMap);
      }

      if (resumeOverride) {
        setMode(resumeOverride.mode);
        setIncludeRuntime(resumeOverride.includeRuntime);
        setIncludeCache(resumeOverride.includeCache);
        setConflictPolicy(resumeOverride.conflictPolicy);
        if (resumeOverride.appLayerSelections) {
          setAppLayerSelections(resumeOverride.appLayerSelections);
        } else if (manifest) {
          setAppLayerSelections(
            buildDefaultAppSelections(
              manifest.apps,
              resumeOverride.includeRuntime,
              resumeOverride.includeCache,
              resolvedMemMap
            )
          );
        } else {
          setAppLayerSelections({});
        }
      } else {
        const initialMode: RestoreMode = preferredMode ?? 'full';
        const initRuntime = initialMode === 'full';
        const initCache = initialMode === 'full' || initialMode === 'cache_merge';
        setMode(initialMode);
        setIncludeRuntime(initRuntime);
        setIncludeCache(initCache);
        setAppLayerSelections(
          manifest
            ? buildDefaultAppSelections(
                manifest.apps,
                initRuntime,
                initCache,
                resolvedMemMap,
                initialMode !== 'cache_merge',
                initRuntime
              )
            : {}
        );
        if (initialMode === 'cache_merge') {
          setConflictPolicy('merge_newer');
        } else {
          setConflictPolicy('overwrite_with_backup');
        }
      }
    },
    [buildDefaultAppSelections, setRestoreSession]
  );

  const loadAndInspectPackage = useCallback(
    async (
      targetPath: string,
      password?: string,
      preferredMode?: RestoreMode,
      resumeOverride?: UacRestoreWizardResumeState
    ) => {
      const cleanPath = targetPath.trim();
      if (!cleanPath) return;

      const isPasswordAttempt = password !== undefined && password !== '';
      if (isPasswordAttempt) {
        setUnlocking(true);
      } else {
        setInspecting(true);
        setInspectError(null);
      }

      try {
        const res = await cloneboxApi.inspectPackage({
          path: cleanPath,
          password: password || undefined,
        });

        if (res.requiresPassword || !res.manifest) {
          pendingResumeRef.current = resumeOverride ?? null;
          setPendingAuthPath(cleanPath);
          setPendingAuthMode(preferredMode ?? resumeOverride?.mode);
          setPasswordError(isPasswordAttempt ? txt.passwordModal.wrongPassword : null);
          setPasswordModalOpen(true);
          return;
        }

        pendingResumeRef.current = null;
        setPasswordModalOpen(false);
        setPasswordError(null);
        hydrateFromInspection(res, password ?? '', preferredMode, resumeOverride);

        if (
          resumeOverride &&
          (resumeOverride.currentStep === 3 || resumeOverride.autoRunPreflight)
        ) {
          const cleanHeavy: Record<string, string> = {};
          for (const [k, v] of Object.entries(resumeOverride.heavyDirOverrides ?? {})) {
            if (v && v.trim()) cleanHeavy[k] = v.trim();
          }
          const cleanRoots: Record<string, string> = {};
          for (const [k, v] of Object.entries(resumeOverride.installRootOverrides ?? {})) {
            if (v && v.trim()) cleanRoots[k] = v.trim();
          }
          const cleanMemory: Record<string, string> = {};
          for (const [k, v] of Object.entries(resumeOverride.memoryDirOverrides ?? {})) {
            if (v && v.trim()) cleanMemory[k] = v.trim();
          }
          const restoredMode = resumeOverride.mode;
          const resumeConfig: RestoreConfig = {
            packagePath: res.path,
            password: password || undefined,
            mode: restoredMode,
            selectedAppIds:
              restoredMode === 'custom'
                ? resumeOverride.selectedAppIds
                : res.manifest?.appIds ?? resumeOverride.selectedAppIds,
            includeRuntime:
              restoredMode === 'full'
                ? true
                : restoredMode === 'custom'
                  ? resumeOverride.includeRuntime
                  : false,
            selectedMemorySubkeys: resumeOverride.selectedMemorySubkeys ?? {},
            includeCache:
              restoredMode === 'full' || restoredMode === 'cache_merge'
                ? true
                : restoredMode === 'custom'
                  ? resumeOverride.includeCache
                  : false,
            heavyDirOverrides: cleanHeavy,
            installRootOverrides: cleanRoots,
            memoryDirOverrides: cleanMemory,
            linkRelocatedPaths: resumeOverride.linkRelocatedPaths,
            conflictPolicy: resumeOverride.conflictPolicy,
            updateEnv: resumeOverride.updateEnv,
            rebuildShortcuts: resumeOverride.rebuildShortcuts,
            runHealthChecks: true,
            archiveCleanupMode: resumeOverride.archiveCleanupMode ?? 'keep',
            createSystemRestorePoint: resumeOverride.createSystemRestorePoint ?? true,
            backupEnvBeforeRestore: resumeOverride.backupEnvBeforeRestore ?? true,
            applyOsContracts: true,
            ...(restoredMode === 'custom' && resumeOverride.appLayerSelections
              ? { appLayerSelections: resumeOverride.appLayerSelections }
              : {}),
          };

          setPreflightLoading(true);
          setPreflightError(null);
          try {
            const report = await cloneboxApi.preflightRestore({ config: resumeConfig });
            setPreflightReport(report);
          } catch (prefErr) {
            const pMsg = prefErr instanceof Error ? prefErr.message : String(prefErr);
            setPreflightError(pMsg);
          } finally {
            setPreflightLoading(false);
          }
        }
      } catch (err) {
        const msg = err instanceof Error ? err.message : String(err);
        if (isPasswordErrorMessage(msg)) {
          pendingResumeRef.current = resumeOverride ?? null;
          setPendingAuthPath(cleanPath);
          setPendingAuthMode(preferredMode ?? resumeOverride?.mode);
          setPasswordError(isPasswordAttempt ? txt.passwordModal.wrongPassword : null);
          setPasswordModalOpen(true);
        } else {
          setInspectError(msg);
          addToast({
            title: t.common.error,
            description: msg,
            variant: 'danger',
          });
        }
      } finally {
        setInspecting(false);
        setUnlocking(false);
      }
    },
    [addToast, hydrateFromInspection, t.common.error, txt.passwordModal.wrongPassword]
  );

  // Consume sessionStorage handoff on mount
  useEffect(() => {
    if (handoffConsumedRef.current) return;
    handoffConsumedRef.current = true;

    try {
      const raw = sessionStorage.getItem(RESTORE_HANDOFF_KEY);
      if (raw) {
        sessionStorage.removeItem(RESTORE_HANDOFF_KEY);
        const parsed = JSON.parse(raw) as RestoreHandoffPayload;
        if (parsed?.path) {
          if (!isRestoreJobActive && !restoreSession?.inProgress) {
            setRestoreSession?.(null);
          }
          setPathInput(parsed.path);
          void loadAndInspectPackage(parsed.path, undefined, parsed.mode);
        }
      }
    } catch {
      // Ignore malformed sessionStorage payload
    }
  }, [isRestoreJobActive, loadAndInspectPackage, restoreSession?.inProgress, setRestoreSession]);

  const sfxBootConsumedRef = useRef<string | null>(null);

  // Consume full UAC elevation resume payload (preserves Step 3 Preflight & all selections across admin restart)
  useEffect(() => {
    const resume = pendingUacResume?.restoreWizard;
    if (!resume?.packagePath) return;
    setPendingUacResume(null);
    sfxBootConsumedRef.current = resume.packagePath;
    if (!isRestoreJobActive && !restoreSession?.inProgress) {
      setRestoreSession?.(null);
    }
    setPathInput(resume.packagePath);
    void loadAndInspectPackage(
      resume.packagePath,
      resume.packagePassword ?? '',
      resume.mode,
      resume
    );
  }, [
    isRestoreJobActive,
    loadAndInspectPackage,
    pendingUacResume,
    restoreSession?.inProgress,
    setPendingUacResume,
    setRestoreSession,
  ]);

  // Auto-load embedded package when running as standalone SFX installer
  useEffect(() => {
    const pkgPath = standaloneSfxBootstrap?.packagePath;
    if (
      pendingUacResume?.restoreWizard?.packagePath ||
      !pkgPath ||
      sfxBootConsumedRef.current === pkgPath
    ) {
      return;
    }
    sfxBootConsumedRef.current = pkgPath;
    setPathInput(pkgPath);
    void loadAndInspectPackage(pkgPath);
  }, [
    standaloneSfxBootstrap?.packagePath,
    pendingUacResume?.restoreWizard?.packagePath,
    loadAndInspectPackage,
  ]);

  // Consume useJobStore.pendingPackagePath (from double-clicking .clonebox or IPC event)
  useEffect(() => {
    if (standaloneSfxMode || !pendingPackagePath) return;
    const target = pendingPackagePath;
    setPendingPackagePath(null);
    if (!isRestoreJobActive && !restoreSession?.inProgress) {
      setRestoreSession?.(null);
    }
    setPathInput(target);
    void loadAndInspectPackage(target);
  }, [
    isRestoreJobActive,
    pendingPackagePath,
    restoreSession?.inProgress,
    setPendingPackagePath,
    setRestoreSession,
    loadAndInspectPackage,
  ]);

  // Listen to Tauri native drag-drop events in standalone SFX mode (normal app uses GlobalDropController)
  useEffect(() => {
    if (!isTauriRuntime() || !standaloneSfxMode) return;
    let unlisten: (() => void) | undefined;
    let active = true;

    const attach = async () => {
      try {
        const webview = getCurrentWebviewWindow();
        const unsub = await webview.onDragDropEvent((event) => {
          if (!active) return;
          if (event.payload.type === 'enter' || event.payload.type === 'over') {
            setIsDraggingOver(true);
          } else if (event.payload.type === 'leave') {
            setIsDraggingOver(false);
          } else if (event.payload.type === 'drop') {
            setIsDraggingOver(false);
            const paths = event.payload.paths ?? [];
            const cloneboxFile =
              paths.find((p) => {
                const low = p.toLowerCase();
                return low.endsWith('.clonebox') || low.endsWith('.exe');
              }) ?? paths[0];
            if (cloneboxFile) {
              setPathInput(cloneboxFile);
              void loadAndInspectPackage(cloneboxFile);
            }
          }
        });
        if (active) {
          unlisten = unsub;
        } else {
          unsub();
        }
      } catch {
        // Optional Tauri listener; HTML5 drop zone remains active
      }
    };

    void attach();
    return () => {
      active = false;
      try {
        unlisten?.();
      } catch {
        // Ignore cleanup errors
      }
    };
  }, [loadAndInspectPackage]);

  const buildRestoreConfig = useCallback((): RestoreConfig => {
    const cleanHeavy: Record<string, string> = {};
    for (const [k, v] of Object.entries(heavyDirOverrides)) {
      if (v.trim()) cleanHeavy[k] = v.trim();
    }

    const cleanRoots: Record<string, string> = {};
    for (const [k, v] of Object.entries(installRootOverrides)) {
      if (v.trim()) cleanRoots[k] = v.trim();
    }

    const cleanMemory: Record<string, string> = {};
    for (const [k, v] of Object.entries(memoryDirOverrides)) {
      if (v.trim()) cleanMemory[k] = v.trim();
    }

    const resolvedSelectedApps =
      mode === 'custom' ? selectedAppIds : inspection?.manifest?.appIds ?? selectedAppIds;

    let resolvedAppLayerSelections: Record<string, AppLayerSelection> | undefined;
    if (mode === 'custom' && resolvedSelectedApps.length > 0) {
      resolvedAppLayerSelections = {};
      for (const appId of resolvedSelectedApps) {
        const cur = appLayerSelections[appId];
        const appRuntime = cur?.includeRuntime ?? includeRuntime;
        const appCache = cur?.includeCache ?? includeCache;
        const subs = selectedMemorySubkeys[appId] ?? cur?.selectedMemorySubkeys;
        resolvedAppLayerSelections[appId] = {
          includeRuntime: appRuntime,
          includeCache: appCache,
          includeRegistry: cur?.includeRegistry ?? true,
          includeShortcuts: cur?.includeShortcuts ?? appRuntime,
          ...(subs !== undefined ? { selectedMemorySubkeys: subs } : {}),
        };
      }
    }

    return {
      packagePath,
      password: packagePassword || undefined,
      mode,
      selectedAppIds: resolvedSelectedApps,
      includeRuntime: mode === 'full' ? true : mode === 'custom' ? includeRuntime : false,
      selectedMemorySubkeys,
      includeCache:
        mode === 'full' || mode === 'cache_merge'
          ? true
          : mode === 'custom'
            ? includeCache
            : false,
      heavyDirOverrides: cleanHeavy,
      installRootOverrides: cleanRoots,
      memoryDirOverrides: cleanMemory,
      linkRelocatedPaths,
      conflictPolicy,
      updateEnv,
      rebuildShortcuts,
      runHealthChecks: true,
      turboMode: true,
      archiveCleanupMode,
      createSystemRestorePoint,
      backupEnvBeforeRestore,
      applyOsContracts: true,
      ...(resolvedAppLayerSelections
        ? { appLayerSelections: resolvedAppLayerSelections }
        : {}),
    };
  }, [
    appLayerSelections,
    archiveCleanupMode,
    backupEnvBeforeRestore,
    conflictPolicy,
    createSystemRestorePoint,
    heavyDirOverrides,
    includeCache,
    includeRuntime,
    inspection?.manifest?.appIds,
    installRootOverrides,
    linkRelocatedPaths,
    memoryDirOverrides,
    mode,
    packagePassword,
    packagePath,
    rebuildShortcuts,
    selectedAppIds,
    selectedMemorySubkeys,
    updateEnv,
  ]);

  const runPreflight = useCallback(async () => {
    setPreflightLoading(true);
    setPreflightError(null);
    try {
      const config = buildRestoreConfig();
      const report = await cloneboxApi.preflightRestore({ config });
      setPreflightReport(report);
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      setPreflightError(msg);
      addToast({
        title: t.common.error,
        description: msg,
        variant: 'danger',
      });
    } finally {
      setPreflightLoading(false);
    }
  }, [addToast, buildRestoreConfig, t.common.error]);

  const executeRestore = useCallback(async () => {
    setRestoring(true);
    setCancelling(false);
    setRestoreResult(null);
    setRestoreError(null);
    setHealthCheckResults([]);

    const config = buildRestoreConfig();
    setRestoreSession?.({
      inProgress: true,
      packagePath: config.packagePath,
      result: null,
      error: null,
    });

    try {
      const res = await cloneboxApi.restoreBundle({ config });
      setRestoreResult(res);
      setHealthCheckResults(res.healthChecks ?? []);
      const store = useJobStore.getState();
      store.setRestoreSession?.({
        inProgress: false,
        packagePath: config.packagePath,
        result: res,
        error: null,
      });
      if (res.success) {
        const desc = `${res.restoredFilesCount} ${txt.step4.filesRestored}`;
        store.addToast({
          title: txt.step4.completedSuccess,
          description: desc,
          variant: 'success',
          route: '/restore',
        });
        sendDesktopNotificationIfEnabled({
          title: txt.step4.completedSuccess,
          body: desc,
          route: '/restore',
        });
      } else {
        const desc = res.rollbackMessage || res.error;
        store.addToast({
          title: txt.step4.completedFailed,
          description: desc,
          variant: res.rolledBack ? 'warning' : 'danger',
          route: '/restore',
        });
        sendDesktopNotificationIfEnabled({
          title: txt.step4.completedFailed,
          body: desc,
          route: '/restore',
        });
      }
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      setRestoreError(msg);
      const store = useJobStore.getState();
      store.setRestoreSession?.({
        inProgress: false,
        packagePath: config.packagePath,
        result: null,
        error: msg,
      });
      store.addToast({
        title: t.common.error,
        description: msg,
        variant: 'danger',
        route: '/restore',
      });
      sendDesktopNotificationIfEnabled({
        title: t.common.error,
        body: msg,
        route: '/restore',
      });
    } finally {
      setRestoring(false);
      setCancelling(false);
    }
  }, [
    buildRestoreConfig,
    setRestoreSession,
    t.common.error,
    txt.step4.completedFailed,
    txt.step4.completedSuccess,
    txt.step4.filesRestored,
  ]);

  const handleBrowsePackage = async () => {
    try {
      const picked = await openDialog({
        multiple: false,
        directory: false,
        filters: [{ name: 'CloneBox Package', extensions: ['clonebox', 'exe'] }],
      });
      if (typeof picked === 'string' && picked.trim()) {
        setPathInput(picked);
        void loadAndInspectPackage(picked);
      }
    } catch (err) {
      addToast({
        title: t.common.error,
        description: err instanceof Error ? err.message : String(err),
        variant: 'danger',
      });
    }
  };

  const handleHtmlDrop = (e: React.DragEvent<HTMLDivElement>) => {
    e.preventDefault();
    e.stopPropagation();
    setIsDraggingOver(false);

    const file = e.dataTransfer?.files?.[0] as (File & { path?: string }) | undefined;
    if (file?.path) {
      setPathInput(file.path);
      void loadAndInspectPackage(file.path);
    } else if (file?.name) {
      setPathInput(file.name);
      if (isTauriRuntime()) {
        void loadAndInspectPackage(file.name);
      }
    }
  };

  const buildRestoreResumeState = useCallback((): UacResumeState | undefined => {
    if (!packagePath) return undefined;
    return {
      route: '/restore',
      restoreWizard: {
        packagePath,
        ...(packagePassword ? { packagePassword } : {}),
        currentStep,
        mode,
        selectedAppIds,
        includeRuntime,
        includeCache,
        selectedMemorySubkeys,
        heavyDirOverrides,
        installRootOverrides,
        memoryDirOverrides,
        linkRelocatedPaths,
        conflictPolicy,
        updateEnv,
        rebuildShortcuts,
        autoRunPreflight: currentStep === 3,
        archiveCleanupMode,
        createSystemRestorePoint,
        backupEnvBeforeRestore,
        ...(mode === 'custom' && Object.keys(appLayerSelections).length > 0
          ? { appLayerSelections }
          : {}),
      },
    };
  }, [
    packagePath,
    packagePassword,
    currentStep,
    mode,
    selectedAppIds,
    includeRuntime,
    includeCache,
    selectedMemorySubkeys,
    heavyDirOverrides,
    installRootOverrides,
    memoryDirOverrides,
    linkRelocatedPaths,
    conflictPolicy,
    updateEnv,
    rebuildShortcuts,
    archiveCleanupMode,
    createSystemRestorePoint,
    backupEnvBeforeRestore,
    appLayerSelections,
  ]);

  // Register live Restore Wizard state so clicking the top-bar Admin button preserves everything
  useEffect(() => {
    const register = useJobStore.getState().registerUacResumeProvider;
    if (typeof register !== 'function') return;
    return register(() => buildRestoreResumeState() ?? { route: '/restore' });
  }, [buildRestoreResumeState]);

  const handleElevateAdmin = async () => {
    const state = useJobStore.getState();
    const args = !standaloneSfxMode && packagePath ? [packagePath] : [];
    const resumeState = buildRestoreResumeState();

    if (state.activeJob || state.packSession?.inProgress || state.restoreSession?.inProgress) {
      state.requestAdminElevation(args, resumeState);
      return;
    }
    setElevating(true);
    try {
      await cloneboxApi.restartAsAdmin({ args, resumeState });
    } catch (err) {
      addToast({
        title: t.common.error,
        description: err instanceof Error ? err.message : String(err),
        variant: 'warning',
      });
    } finally {
      setElevating(false);
    }
  };

  const handleKillLockingProcesses = async (pids: number[]) => {
    if (pids.length === 0) return;
    setTerminating(true);
    try {
      await cloneboxApi.terminateProcesses({ pids });
      await runPreflight();
    } catch (err) {
      addToast({
        title: t.common.error,
        description: err instanceof Error ? err.message : String(err),
        variant: 'danger',
      });
    } finally {
      setTerminating(false);
    }
  };

  const handleSkipExistingApps = async () => {
    const installedIds = new Set(
      (preflightReport?.existingApps ?? [])
        .filter((a) => a.alreadyInstalled)
        .map((a) => a.appId)
    );
    const allIds = inspection?.manifest?.apps.map((a) => a.id) ?? selectedAppIds;
    const remainingIds = allIds.filter((id) => !installedIds.has(id));
    if (remainingIds.length === 0) {
      addToast({
        title: txt.step3.existingAppsTitle,
        description: txt.step3.allAppsSkippedWarning,
        variant: 'warning',
      });
      return;
    }

    setMode('custom');
    setSelectedAppIds(remainingIds);
    setPreflightLoading(true);
    setPreflightError(null);
    try {
      const base = buildRestoreConfig();
      const report = await cloneboxApi.preflightRestore({
        config: {
          ...base,
          mode: 'custom',
          selectedAppIds: remainingIds,
        },
      });
      setPreflightReport(report);
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      setPreflightError(msg);
      addToast({
        title: t.common.error,
        description: msg,
        variant: 'danger',
      });
    } finally {
      setPreflightLoading(false);
    }
  };

  const handleSafeCancel = async () => {
    if (!activeJob?.jobId) return;
    setCancelling(true);
    try {
      await cloneboxApi.cancelJob({ jobId: activeJob.jobId });
    } catch (err) {
      setCancelling(false);
      addToast({
        title: t.common.error,
        description: err instanceof Error ? err.message : String(err),
        variant: 'danger',
      });
    }
  };

  const handleRunHealthChecks = async (checks: HealthCheckItem[]) => {
    setRunningHealthChecks(true);
    try {
      const results = await cloneboxApi.healthCheckStack({ checks });
      setHealthCheckResults((prev) => {
        const merged = [...results];
        for (const existing of prev) {
          if (!merged.some((r) => r.command === existing.command && r.label === existing.label)) {
            merged.push(existing);
          }
        }
        return merged;
      });
    } catch (err) {
      addToast({
        title: t.common.error,
        description: err instanceof Error ? err.message : String(err),
        variant: 'danger',
      });
    } finally {
      setRunningHealthChecks(false);
    }
  };

  const handleAutoRepairContracts = async () => {
    setAutoRepairing(true);
    try {
      const recipeIds = Array.from(
        new Set(
          (inspection?.manifest?.apps ?? [])
            .map((a) => a.recipeId)
            .filter((r): r is string => Boolean(r && r.trim()))
        )
      );
      const report = await cloneboxApi.autoRepairOsContracts({
        recipeIds,
        customContracts: inspection?.manifest?.osContracts ?? [],
      });
      addToast({
        title: txt.step4.autoRepairDone,
        description:
          language === 'ar'
            ? `تم تطبيق ${report.applied} • تخطي ${report.skipped} • فشل ${report.failed}`
            : `Applied ${report.applied} • Skipped ${report.skipped} • Failed ${report.failed}`,
        variant: report.failed > 0 ? 'warning' : 'success',
      });
    } catch (err) {
      addToast({
        title: t.common.error,
        description: err instanceof Error ? err.message : String(err),
        variant: 'danger',
      });
    } finally {
      setAutoRepairing(false);
    }
  };

  const handleToggleApp = (appId: string) => {
    setSelectedAppIds((prev) =>
      prev.includes(appId) ? prev.filter((id) => id !== appId) : [...prev, appId]
    );
  };

  const handleSelectAllApps = (selectAll: boolean) => {
    if (!inspection?.manifest) return;
    setSelectedAppIds(selectAll ? inspection.manifest.apps.map((a) => a.id) : []);
  };

  const handleToggleMemorySubkey = (appId: string, subkey: string) => {
    const current = selectedMemorySubkeys[appId] ?? [];
    const next = current.includes(subkey)
      ? current.filter((k) => k !== subkey)
      : [...current, subkey];
    setSelectedMemorySubkeys((prev) => ({ ...prev, [appId]: next }));
    setAppLayerSelections((prevSel) => {
      const curSel = prevSel[appId];
      if (!curSel) return prevSel;
      return {
        ...prevSel,
        [appId]: { ...curSel, selectedMemorySubkeys: next },
      };
    });
  };

  const handleGlobalIncludeRuntimeChange = (val: boolean) => {
    setIncludeRuntime(val);
    setAppLayerSelections((prev) => {
      const next: Record<string, AppLayerSelection> = {};
      const allIds = new Set([
        ...(inspection?.manifest?.apps.map((a) => a.id) ?? []),
        ...Object.keys(prev),
      ]);
      for (const appId of allIds) {
        const cur = prev[appId];
        next[appId] = {
          includeRuntime: val,
          includeCache: cur?.includeCache ?? includeCache,
          includeRegistry: cur?.includeRegistry ?? true,
          includeShortcuts: val,
          ...(cur?.selectedMemorySubkeys !== undefined
            ? { selectedMemorySubkeys: cur.selectedMemorySubkeys }
            : selectedMemorySubkeys[appId] !== undefined
              ? { selectedMemorySubkeys: selectedMemorySubkeys[appId] }
              : {}),
        };
      }
      return next;
    });
  };

  const handleGlobalIncludeCacheChange = (val: boolean) => {
    setIncludeCache(val);
    setAppLayerSelections((prev) => {
      const next: Record<string, AppLayerSelection> = {};
      const allIds = new Set([
        ...(inspection?.manifest?.apps.map((a) => a.id) ?? []),
        ...Object.keys(prev),
      ]);
      for (const appId of allIds) {
        const cur = prev[appId];
        next[appId] = {
          includeRuntime: cur?.includeRuntime ?? includeRuntime,
          includeCache: val,
          includeRegistry: cur?.includeRegistry ?? true,
          includeShortcuts: cur?.includeShortcuts ?? (cur?.includeRuntime ?? includeRuntime),
          ...(cur?.selectedMemorySubkeys !== undefined
            ? { selectedMemorySubkeys: cur.selectedMemorySubkeys }
            : selectedMemorySubkeys[appId] !== undefined
              ? { selectedMemorySubkeys: selectedMemorySubkeys[appId] }
              : {}),
        };
      }
      return next;
    });
  };

  const handleAppLayerSelectionChange = (appId: string, nextSel: AppLayerSelection) => {
    setAppLayerSelections((prev) => ({ ...prev, [appId]: nextSel }));
    if (nextSel.selectedMemorySubkeys !== undefined) {
      setSelectedMemorySubkeys((prev) => ({
        ...prev,
        [appId]: nextSel.selectedMemorySubkeys!,
      }));
    }
  };

  const canProceedFromStep1 = useMemo(() => {
    if (!inspection?.manifest) return false;
    if (mode === 'custom' && selectedAppIds.length === 0) return false;
    return true;
  }, [inspection?.manifest, mode, selectedAppIds.length]);

  useEffect(() => {
    for (const id of ['clonebox-sfx-scroll', 'clonebox-main-scroll']) {
      const el = document.getElementById(id);
      if (el) {
        if (typeof el.scrollTo === 'function') {
          el.scrollTo({ top: 0, behavior: 'smooth' });
        } else {
          el.scrollTop = 0;
        }
      }
    }
  }, [currentStep]);

  const handleNextStep = () => {
    if (currentStep === 1) {
      if (!canProceedFromStep1) return;
      setCurrentStep(2);
    } else if (currentStep === 2) {
      setCurrentStep(3);
      void runPreflight();
    } else if (currentStep === 3) {
      if (preflightReport && !preflightReport.canProceed) return;
      if (archiveCleanupMode === 'streaming_reclaim' && !streamingConfirmed) return;
      setCurrentStep(4);
      void executeRestore();
    }
  };

  const handlePrevStep = () => {
    if (isRestoringActive) return;
    if (currentStep === 2) setCurrentStep(1);
    else if (currentStep === 3) setCurrentStep(2);
    else if (currentStep === 4) setCurrentStep(3);
  };

  const resetPackageSelection = () => {
    if (isRestoringActive) return;
    setInspection(null);
    setPackagePath('');
    setPackagePassword('');
    setInspectError(null);
    setConvertedFolderPath(null);
    setCurrentStep(1);
    setPreflightReport(null);
    setRestoreResult(null);
    setRestoreError(null);
    setRestoreSession?.(null);
  };

  const isOversizeSfxPackage = Boolean(
    inspection &&
      (inspection.oversizeSfx ||
        (inspection.path.toLowerCase().endsWith('.exe') &&
          inspection.fileSizeBytes > 3_800_000_000))
  );

  const handleConvertOversizeExe = async () => {
    if (!inspection?.path) return;
    setConvertingOversize(true);
    try {
      const res = await cloneboxApi.convertPackageToInstallerFolder({
        packagePath: inspection.path,
      });
      const targetDir = res.installerDirPath || res.packagePath;
      setConvertedFolderPath(targetDir);
      addToast({
        title: txt.oversizeSfx.convertedTitle,
        description: targetDir,
        variant: 'success',
      });
    } catch (err) {
      addToast({
        title: t.common.error,
        description: err instanceof Error ? err.message : String(err),
        variant: 'danger',
      });
    } finally {
      setConvertingOversize(false);
    }
  };

  const handleApplyQuickRelocate = useCallback(
    (baseFolder: string) => {
      const base = baseFolder.trim().replace(/[\\/]+$/, '');
      if (!base || !inspection?.manifest) return;
      const activeAppIds =
        mode === 'custom' ? selectedAppIds : inspection.manifest.apps.map((a) => a.id);
      const nextRoots: Record<string, string> = {};
      const nextMemory: Record<string, string> = {};
      const nextHeavy: Record<string, string> = {};

      for (const app of inspection.manifest.apps) {
        if (!activeAppIds.includes(app.id)) continue;
        const safeApp = app.name.replace(/[<>:"/\\|?*]+/g, '_').trim() || app.id;
        const appRuntimeEnabled =
          mode === 'full'
            ? true
            : mode === 'custom'
              ? (appLayerSelections[app.id]?.includeRuntime ?? includeRuntime)
              : false;
        if (appRuntimeEnabled) {
          nextRoots[app.id] = `${base}\\Apps\\${safeApp}`;
        }
        const memList = app.memoryPaths ?? [];
        if (memList.length > 0) {
          for (const item of memList) {
            nextMemory[`${app.id}.${item.subkey}`] = `${base}\\Memory\\${safeApp}\\${item.subkey}`;
          }
        } else {
          const memBlocks = inspection.blocks.filter(
            (b) => b.appId === app.id && b.layer === 'memory' && b.subkey
          );
          for (const blk of memBlocks) {
            nextMemory[`${app.id}.${blk.subkey}`] = `${base}\\Memory\\${safeApp}\\${blk.subkey}`;
          }
        }
      }

      const anyCacheEnabled =
        mode === 'full' || mode === 'cache_merge'
          ? true
          : mode === 'custom'
            ? activeAppIds.some((id) => appLayerSelections[id]?.includeCache ?? includeCache)
            : false;

      if (anyCacheEnabled) {
        for (const dir of inspection.manifest.heavyDirs) {
          if (dir.safety !== 'pinned') {
            nextHeavy[dir.id] = `${base}\\Cache\\${dir.id}`;
          }
        }
      }

      setInstallRootOverrides(nextRoots);
      setMemoryDirOverrides(nextMemory);
      setHeavyDirOverrides(nextHeavy);
    },
    [appLayerSelections, includeCache, includeRuntime, inspection, mode, selectedAppIds]
  );

  const handleResetAllRelocations = useCallback(() => {
    setInstallRootOverrides({});
    setMemoryDirOverrides({});
    setHeavyDirOverrides({});
  }, []);

  const handleCloseInstaller = useCallback(() => {
    if (!isTauriRuntime()) return;
    void getCurrentWebviewWindow()
      .close()
      .catch(() => {});
  }, []);

  const NextArrow = isRtl ? ArrowLeft : ArrowRight;
  const BackArrow = isRtl ? ArrowRight : ArrowLeft;

  return (
    <div className="space-y-5 min-w-0">
      {/* Page Header */}
      <div className="flex flex-wrap items-start justify-between gap-3" data-tour="restore-header">
        <div className="min-w-0">
          <h1 className="text-lg sm:text-xl font-extrabold text-[var(--color-title,#0E284D)]">
            {standaloneSfxMode
              ? inspection?.manifest?.packageName || standaloneSfxBootstrap?.packageName || t.pages.restore.title
              : t.pages.restore.title}
          </h1>
          <p className="text-xs sm:text-sm text-[var(--color-muted,#475E7A)] mt-1">
            {t.pages.restore.subtitle}
          </p>
        </div>

        {!standaloneSfxMode && (inspection?.manifest || showPersistedExecutionView) && !isRestoringActive && (
          <Button size="sm" variant="outline" onClick={resetPackageSelection}>
            <FolderSearch className="w-3.5 h-3.5" />
            {txt.picker.changePackage}
          </Button>
        )}
      </div>

      {/* Persisted Live / Completed Restore View (when returning via route navigation) */}
      {showPersistedExecutionView && (
        <div className="space-y-4">
          {restoreSession?.packagePath && (
            <Card className="px-4 py-3 flex flex-wrap items-center justify-between gap-2">
              <div className="flex items-center gap-2 min-w-0">
                <FileArchive className="w-4 h-4 text-[var(--color-primary,#00A0FF)] shrink-0" />
                <span
                  dir="ltr"
                  className="text-xs font-mono text-[var(--color-title,#0E284D)] truncate selectable-text"
                >
                  {restoreSession.packagePath}
                </span>
              </div>
              <Badge variant="primary">{txt.steps[3].short}</Badge>
            </Card>
          )}
          <Step4Execution
            language={language}
            running={isRestoringActive}
            cancelling={cancelling}
            activeJob={isRestoreJobActive ? activeJob : null}
            result={effectiveRestoreResult}
            error={effectiveRestoreError}
            healthCheckResults={
              healthCheckResults.length > 0
                ? healthCheckResults
                : effectiveRestoreResult?.healthChecks ?? []
            }
            runningHealthChecks={runningHealthChecks}
            onSafeCancel={() => void handleSafeCancel()}
            onRunHealthChecks={(checks) => void handleRunHealthChecks(checks)}
            onRestoreAnother={resetPackageSelection}
            onGoToVault={() => onNavigateToVault?.()}
            standaloneSfxMode={standaloneSfxMode}
            onCloseInstaller={handleCloseInstaller}
            onAutoRepairContracts={() => void handleAutoRepairContracts()}
            autoRepairing={autoRepairing}
          />
        </div>
      )}

      {/* Standalone SFX initial loading indicator */}
      {standaloneSfxMode && !inspection?.manifest && !showPersistedExecutionView && (
        <Card className="p-6 space-y-3 text-center">
          {inspecting ? (
            <div className="flex flex-col items-center gap-2 py-6">
              <Loader2 className="w-7 h-7 animate-spin text-[var(--color-primary,#00A0FF)]" />
              <p className="text-sm font-bold text-[var(--color-title,#0E284D)]">
                {language === 'ar' ? 'جاري قراءة حزمة التثبيت...' : 'Reading installer package...'}
              </p>
            </div>
          ) : inspectError ? (
            <div className="p-3 rounded-xl border border-rose-500/35 bg-rose-500/10 text-xs text-rose-700 dark:text-rose-300 break-words">
              {inspectError}
            </div>
          ) : (
            <div className="py-4 text-xs text-[var(--color-muted,#475E7A)]">
              {language === 'ar' ? 'الحزمة محمية بكلمة مرور — أدخل كلمة المرور للمتابعة.' : 'Package is encrypted — enter password to continue.'}
            </div>
          )}
        </Card>
      )}

      {/* Package Picker & Drag-Drop Zone (shown when no manifest loaded yet) */}
      {!standaloneSfxMode && !inspection?.manifest && !showPersistedExecutionView && (
        <Card className="space-y-4">
          <div
            onDragOver={(e) => {
              e.preventDefault();
              setIsDraggingOver(true);
            }}
            onDragLeave={() => setIsDraggingOver(false)}
            onDrop={handleHtmlDrop}
            className={cn(
              'rounded-2xl border-2 border-dashed p-6 sm:p-8 text-center transition-all flex flex-col items-center justify-center gap-3',
              isDraggingOver
                ? 'border-[var(--color-primary,#00A0FF)] bg-[#00A0FF]/10 scale-[0.995]'
                : 'border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/60 dark:bg-slate-900/40'
            )}
          >
            <div className="w-14 h-14 rounded-2xl bg-[#00A0FF]/12 border border-[#00A0FF]/25 flex items-center justify-center text-[var(--color-primary,#00A0FF)]">
              {inspecting ? (
                <Loader2 className="w-7 h-7 animate-spin" />
              ) : (
                <UploadCloud className="w-7 h-7" />
              )}
            </div>

            <div className="space-y-1 max-w-lg">
              <h2 className="text-sm sm:text-base font-extrabold text-[var(--color-title,#0E284D)]">
                {inspecting
                  ? txt.picker.inspecting
                  : isDraggingOver
                    ? txt.picker.dropActive
                    : txt.picker.title}
              </h2>
              <p className="text-xs text-[var(--color-muted,#475E7A)] leading-relaxed">
                {txt.picker.subtitle}
              </p>
            </div>

            <div className="flex flex-wrap items-center justify-center gap-2 pt-1">
              <Button variant="primary" onClick={handleBrowsePackage} loading={inspecting}>
                <FileArchive className="w-4 h-4" />
                {txt.picker.browseBtn}
              </Button>
              {!standaloneSfxMode && (
                <Button
                  variant="outline"
                  onClick={() => onNavigateToVault?.()}
                  disabled={inspecting}
                >
                  <Archive className="w-4 h-4" />
                  {txt.picker.vaultShortcut}
                </Button>
              )}
            </div>
          </div>

          {/* Direct Path Input */}
          <form
            onSubmit={(e) => {
              e.preventDefault();
              void loadAndInspectPackage(pathInput);
            }}
            className="flex flex-col sm:flex-row items-stretch sm:items-end gap-2"
          >
            <div className="flex-1 min-w-0">
              <Input
                value={pathInput}
                onChange={(e) => setPathInput(e.target.value)}
                placeholder={txt.picker.pathPlaceholder}
                dir="ltr"
                className="font-mono text-xs"
              />
            </div>
            <Button
              type="submit"
              variant="secondary"
              loading={inspecting}
              disabled={!pathInput.trim()}
            >
              {txt.picker.loadBtn}
            </Button>
          </form>

          {inspectError && (
            <div className="p-3 rounded-xl border border-rose-500/35 bg-rose-500/10 text-xs text-rose-700 dark:text-rose-300 break-words">
              {inspectError}
            </div>
          )}
        </Card>
      )}

      {/* 4-Step Wizard Content */}
      {inspection?.manifest && (
        <>
          {isOversizeSfxPackage && (
            <Card
              data-testid="restore-oversize-sfx-banner"
              className="p-3.5 sm:p-4 border-amber-500/45 bg-amber-500/10 space-y-2.5"
            >
              <div className="flex flex-col sm:flex-row sm:items-center justify-between gap-3">
                <div className="flex items-start gap-2.5 min-w-0">
                  <AlertTriangle className="w-4 h-4 text-amber-500 shrink-0 mt-0.5" />
                  <div className="min-w-0 space-y-1">
                    <div className="flex flex-wrap items-center gap-2">
                      <p className="text-xs sm:text-sm font-extrabold text-amber-900 dark:text-amber-200">
                        {txt.oversizeSfx.title}
                      </p>
                      <Badge variant="warning" className="text-[10px]">
                        {txt.oversizeSfx.badge}
                      </Badge>
                    </div>
                    <p className="text-xs text-amber-800/90 dark:text-amber-300/90 leading-relaxed">
                      {txt.oversizeSfx.desc}
                    </p>
                  </div>
                </div>

                <Button
                  size="sm"
                  variant="primary"
                  loading={convertingOversize}
                  onClick={() => void handleConvertOversizeExe()}
                  className="shrink-0 self-start sm:self-center"
                >
                  <FolderCheck className="w-3.5 h-3.5" />
                  <span>
                    {convertingOversize
                      ? txt.oversizeSfx.convertingBtn
                      : txt.oversizeSfx.convertBtn}
                  </span>
                </Button>
              </div>

              {convertedFolderPath && (
                <div className="pt-2 border-t border-amber-500/30 flex flex-wrap items-center justify-between gap-2 text-xs">
                  <div className="min-w-0 flex-1">
                    <span className="font-bold text-emerald-700 dark:text-emerald-300">
                      {txt.oversizeSfx.convertedTitle}:{' '}
                    </span>
                    <span dir="ltr" className="font-mono break-all selectable-text">
                      {convertedFolderPath}
                    </span>
                  </div>
                  <Button
                    size="sm"
                    variant="outline"
                    onClick={() =>
                      void cloneboxApi.openInExplorer({ path: convertedFolderPath }).catch(() => {})
                    }
                  >
                    <FolderOpen className="w-3.5 h-3.5" />
                    <span>{txt.oversizeSfx.openFolderBtn}</span>
                  </Button>
                </div>
              )}
            </Card>
          )}

          {/* Stepper Bar */}
          <Card className="p-3 sm:p-4">
            <div className="grid grid-cols-2 lg:grid-cols-4 gap-2">
              {txt.steps.map((step) => {
                const isActive = currentStep === step.id;
                const isCompleted = currentStep > step.id;
                const clickable = !restoring && step.id < currentStep;
                return (
                  <button
                    key={step.id}
                    type="button"
                    disabled={!clickable && !isActive}
                    onClick={() => {
                      if (clickable) setCurrentStep(step.id as 1 | 2 | 3 | 4);
                    }}
                    className={cn(
                      'flex items-center gap-2.5 px-3 py-2 rounded-xl border text-start transition-all min-w-0',
                      isActive
                        ? 'border-[var(--color-primary,#00A0FF)] bg-[#00A0FF]/12 text-[var(--color-title,#0E284D)]'
                        : isCompleted
                          ? 'border-emerald-500/35 bg-emerald-500/10 text-emerald-800 dark:text-emerald-300 hover:bg-emerald-500/15'
                          : 'border-[var(--surface-border,#DDE7F3)] bg-transparent text-[var(--color-muted,#475E7A)] opacity-75'
                    )}
                  >
                    <span
                      className={cn(
                        'w-6 h-6 rounded-lg text-xs font-black flex items-center justify-center shrink-0',
                        isActive
                          ? 'bg-[var(--color-primary,#00A0FF)] text-white'
                          : isCompleted
                            ? 'bg-emerald-500 text-white'
                            : 'bg-slate-200 dark:bg-slate-800 text-slate-600 dark:text-slate-300'
                      )}
                    >
                      {isCompleted ? <Check className="w-3.5 h-3.5" /> : step.id}
                    </span>
                    <div className="min-w-0 flex-1">
                      <span className="block text-xs font-bold truncate">{step.short}</span>
                    </div>
                    {packagePassword && step.id === 1 && (
                      <Lock className="w-3.5 h-3.5 text-amber-500 shrink-0" />
                    )}
                  </button>
                );
              })}
            </div>
          </Card>

          {/* Active Step Body */}
          {currentStep === 1 && (
            <Step1PackageMode
              language={language}
              inspection={inspection}
              mode={mode}
              selectedAppIds={selectedAppIds}
              includeRuntime={includeRuntime}
              includeCache={includeCache}
              selectedMemorySubkeys={selectedMemorySubkeys}
              appLayerSelections={appLayerSelections}
              onModeChange={applyModeDefaults}
              onToggleApp={handleToggleApp}
              onSelectAllApps={handleSelectAllApps}
              onIncludeRuntimeChange={handleGlobalIncludeRuntimeChange}
              onIncludeCacheChange={handleGlobalIncludeCacheChange}
              onToggleMemorySubkey={handleToggleMemorySubkey}
              onAppLayerSelectionChange={handleAppLayerSelectionChange}
            />
          )}

          {currentStep === 2 && (
            <Step2HeavyPaths
              language={language}
              inspection={inspection}
              drives={drivesQuery.data ?? []}
              selectedAppIds={
                mode === 'custom' ? selectedAppIds : inspection.manifest.apps.map((a) => a.id)
              }
              mode={mode}
              includeRuntime={includeRuntime}
              includeCache={includeCache}
              selectedMemorySubkeys={selectedMemorySubkeys}
              appLayerSelections={appLayerSelections}
              heavyDirOverrides={heavyDirOverrides}
              installRootOverrides={installRootOverrides}
              memoryDirOverrides={memoryDirOverrides}
              updateEnv={updateEnv}
              rebuildShortcuts={rebuildShortcuts}
              linkRelocatedPaths={linkRelocatedPaths}
              onHeavyDirOverrideChange={(dirId, val) =>
                setHeavyDirOverrides((prev) => ({ ...prev, [dirId]: val }))
              }
              onInstallRootOverrideChange={(appId, val) =>
                setInstallRootOverrides((prev) => ({ ...prev, [appId]: val }))
              }
              onMemoryDirOverrideChange={(memKey, val) =>
                setMemoryDirOverrides((prev) => ({ ...prev, [memKey]: val }))
              }
              onUpdateEnvChange={setUpdateEnv}
              onRebuildShortcutsChange={setRebuildShortcuts}
              onLinkRelocatedPathsChange={setLinkRelocatedPaths}
              onApplyQuickRelocate={handleApplyQuickRelocate}
              onResetAllRelocations={handleResetAllRelocations}
            />
          )}

          {currentStep === 3 && (
            <Step3Preflight
              language={language}
              report={preflightReport}
              loading={preflightLoading}
              error={preflightError}
              elevating={elevating}
              terminating={terminating}
              conflictPolicy={conflictPolicy}
              onConflictPolicyChange={setConflictPolicy}
              onRerunPreflight={() => void runPreflight()}
              onElevateAdmin={() => void handleElevateAdmin()}
              onKillLockingProcesses={(pids) => void handleKillLockingProcesses(pids)}
              onSkipExistingApps={() => void handleSkipExistingApps()}
              onUpgradeRuntimeOnly={(appId) => {
                setMode('custom');
                setSelectedAppIds((prev) => (prev.includes(appId) ? prev : [...prev, appId]));
                setConflictPolicy('overwrite_with_backup');
                setAppLayerSelections((prev) => ({
                  ...prev,
                  [appId]: {
                    includeRuntime: true,
                    includeMemory: false,
                    includeCache: false,
                    includeRegistry: true,
                    includeShortcuts: true,
                  },
                }));
                addToast({
                  title:
                    language === 'ar'
                      ? 'تم ضبط التحديث الذكي'
                      : 'Smart Upgrade Configured',
                  description:
                    language === 'ar'
                      ? 'سيتم تحديث ملفات البرنامج فقط مع الحفاظ على بياناتك وإعداداتك الحالية.'
                      : 'Only app binaries/runtime will update while keeping your current data.',
                  variant: 'success',
                });
              }}
              onSkipAppRuntime={(appId) => {
                setMode('custom');
                setSelectedAppIds((prev) => (prev.includes(appId) ? prev : [...prev, appId]));
                setAppLayerSelections((prev) => ({
                  ...prev,
                  [appId]: {
                    includeRuntime: false,
                    includeMemory: true,
                    includeCache: false,
                    includeRegistry: false,
                    includeShortcuts: false,
                  },
                }));
                addToast({
                  title:
                    language === 'ar'
                      ? 'تم تخطّي ملفات البرنامج'
                      : 'App Runtime Skipped',
                  description:
                    language === 'ar'
                      ? 'سيتم استعادة الذاكرة والبيانات فقط مع إبقاء النسخة المثبتة الحالية.'
                      : 'Only memory/data will restore while keeping your installed version.',
                  variant: 'info',
                });
              }}
              archiveCleanupMode={archiveCleanupMode}
              onArchiveCleanupModeChange={setArchiveCleanupMode}
              streamingConfirmed={streamingConfirmed}
              onStreamingConfirmedChange={setStreamingConfirmed}
              createSystemRestorePoint={createSystemRestorePoint}
              onCreateSystemRestorePointChange={setCreateSystemRestorePoint}
              backupEnvBeforeRestore={backupEnvBeforeRestore}
              onBackupEnvBeforeRestoreChange={setBackupEnvBeforeRestore}
              isRunningSfxExe={standaloneSfxMode || packagePath.toLowerCase().endsWith('.exe')}
              manifestApps={inspection.manifest.apps}
              vsconfigJson={inspection.manifest.vsconfigJson}
            />
          )}

          {currentStep === 4 && (
            <Step4Execution
              language={language}
              manifest={inspection.manifest}
              running={isRestoringActive}
              cancelling={cancelling}
              activeJob={isRestoreJobActive ? activeJob : null}
              result={effectiveRestoreResult}
              error={effectiveRestoreError}
              healthCheckResults={
                healthCheckResults.length > 0
                  ? healthCheckResults
                  : effectiveRestoreResult?.healthChecks ?? []
              }
              runningHealthChecks={runningHealthChecks}
              onSafeCancel={() => void handleSafeCancel()}
              onRunHealthChecks={(checks) => void handleRunHealthChecks(checks)}
              onRestoreAnother={resetPackageSelection}
              onGoToVault={() => onNavigateToVault?.()}
              standaloneSfxMode={standaloneSfxMode}
              onCloseInstaller={handleCloseInstaller}
              onAutoRepairContracts={() => void handleAutoRepairContracts()}
              autoRepairing={autoRepairing}
            />
          )}

          {/* Wizard Footer Navigation */}
          {currentStep < 4 && (
            <Card className="sticky bottom-2 z-20 p-3.5 flex flex-wrap items-center justify-between gap-3 shadow-lg backdrop-blur-md bg-[var(--surface-card,#FFFFFF)]/95">
              <div>
                {currentStep > 1 && (
                  <Button variant="outline" onClick={handlePrevStep}>
                    <BackArrow className="w-4 h-4" />
                    {t.common.back}
                  </Button>
                )}
              </div>

              <div className="flex items-center gap-2">
                {currentStep === 3 && preflightReport && !preflightReport.canProceed && (
                  <Badge variant="warning">{txt.step3.blockedBadge}</Badge>
                )}

                {currentStep < 3 ? (
                  <Button
                    variant="primary"
                    disabled={currentStep === 1 && !canProceedFromStep1}
                    onClick={handleNextStep}
                  >
                    {t.common.next}
                    <NextArrow className="w-4 h-4" />
                  </Button>
                ) : (
                  <Button
                    variant="primary"
                    disabled={
                      preflightLoading ||
                      Boolean(preflightReport && !preflightReport.canProceed) ||
                      (archiveCleanupMode === 'streaming_reclaim' && !streamingConfirmed)
                    }
                    onClick={handleNextStep}
                  >
                    <Play className="w-4 h-4" />
                    {txt.step3.startRestoreBtn}
                  </Button>
                )}
              </div>
            </Card>
          )}
        </>
      )}

      {/* Password Unlock Modal */}
      <PasswordModal
        open={passwordModalOpen}
        language={language}
        packagePath={pendingAuthPath}
        loading={unlocking}
        error={passwordError}
        onSubmit={(pwd) =>
          void loadAndInspectPackage(
            pendingAuthPath,
            pwd,
            pendingAuthMode,
            pendingResumeRef.current ?? undefined
          )
        }
        onClose={() => {
          pendingResumeRef.current = null;
          setPasswordModalOpen(false);
          setPasswordError(null);
        }}
      />
    </div>
  );
};

export const RestorePage: React.FC = () => {
  const navigate = useNavigate();
  return <RestoreWizardView onNavigateToVault={() => void navigate({ to: '/vault' })} />;
};

export default RestorePage;
