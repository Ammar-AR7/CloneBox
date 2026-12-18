import React, { useEffect, useMemo, useState } from 'react';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { save as saveDialog } from '@tauri-apps/plugin-dialog';
import {
  AlertTriangle,
  AppWindow,
  Archive,
  Box,
  Check,
  CheckCircle2,
  Cpu,
  Database,
  Eye,
  EyeOff,
  FileArchive,
  FileOutput,
  FolderOpen,
  HardDrive,
  KeyRound,
  Layers,
  Lock,
  Pencil,
  Plus,
  RotateCcw,
  Save,
  Search,
  Sparkles,
  Trash2,
  Zap,
} from 'lucide-react';
import { Badge, Button, Card, Input, Modal, ProgressBar, Switch, cn } from '@/shared/ui';
import type { SupportedLanguage } from '@/core/store/useUIStore';
import { getTranslations } from '@/core/i18n/translations';
import { cloneboxApi } from '@/core/ipc/cloneboxApi';
import { useJobStore } from '@/core/store/useJobStore';
import { BidiBytes, BidiDuration } from '@/shared/utils/format';
import { matchDriveForPath } from '@/features/pack/utils';
import { normalizeIconSrc } from '@/features/explorer/utils';
import type {
  AppFootprint,
  AppLayerSelection,
  DevStack,
  EditPackageConfig,
  EditPackageResult,
  InstalledApp,
  JobProgressEvent,
  PackOutputMode,
  PackageBlockInfo,
  PackageInspection,
  PackageLayerType,
  VaultPackageSummary,
} from '@/types/clonebox';
import { vaultTexts } from '../vaultI18n';

export interface PackageEditorModalProps {
  open: boolean;
  language: SupportedLanguage;
  pkg: VaultPackageSummary | null;
  inspection: PackageInspection | null;
  initialPassword?: string;
  onClose: () => void;
  onEdited?: (result: EditPackageResult) => void;
}

type EditableLayerKey = 'runtime' | 'memory' | 'cache' | 'registry' | 'shortcuts';
type InspectableLayerKey = EditableLayerKey | 'env';

const INSPECTABLE_LAYERS: InspectableLayerKey[] = [
  'runtime',
  'memory',
  'cache',
  'registry',
  'env',
  'shortcuts',
];

const ADDABLE_LAYERS: EditableLayerKey[] = [
  'runtime',
  'memory',
  'cache',
  'registry',
  'shortcuts',
];

const LAYER_BADGE_VARIANT: Record<
  PackageLayerType,
  'primary' | 'success' | 'warning' | 'danger' | 'neutral'
> = {
  runtime: 'primary',
  memory: 'primary',
  cache: 'warning',
  registry: 'danger',
  env: 'success',
  shortcuts: 'neutral',
  icon: 'neutral',
  manifest: 'neutral',
};

function buildDefaultSaveAsPath(sourcePath: string, mode: PackOutputMode): string {
  const ext = mode === 'exe_only' ? '.exe' : '.clonebox';
  if (/\.(clonebox|exe)$/i.test(sourcePath)) {
    return sourcePath.replace(/\.(clonebox|exe)$/i, `-edited${ext}`);
  }
  return `${sourcePath}-edited${ext}`;
}

function replacePathExtension(path: string, mode: PackOutputMode): string {
  const ext = mode === 'exe_only' ? '.exe' : '.clonebox';
  if (/\.(clonebox|exe)$/i.test(path)) {
    return path.replace(/\.(clonebox|exe)$/i, ext);
  }
  return `${path}${ext}`;
}

export const PackageEditorModal: React.FC<PackageEditorModalProps> = ({
  open,
  language,
  pkg,
  inspection,
  initialPassword,
  onClose,
  onEdited,
}) => {
  const txt = vaultTexts[language].editorModal;
  const pwdTxt = vaultTexts[language].passwordModal;
  const common = getTranslations(language).common;
  const queryClient = useQueryClient();
  const addToast = useJobStore((s) => s.addToast);

  // Removal state
  const [removedAppIds, setRemovedAppIds] = useState<Set<string>>(() => new Set());
  const [removedBlockKeys, setRemovedBlockKeys] = useState<Set<string>>(() => new Set());

  // Existing app layer additions (missing or refreshed layers from live PC)
  const [existingAppAddLayers, setExistingAppAddLayers] = useState<
    Record<string, Partial<Record<EditableLayerKey, boolean>>>
  >({});
  const [existingAppMemorySubkeys, setExistingAppMemorySubkeys] = useState<
    Record<string, string[]>
  >({});

  // Newly added apps / stacks from Explorer catalog
  const [catalogTab, setCatalogTab] = useState<'apps' | 'stacks'>('apps');
  const [catalogSearch, setCatalogSearch] = useState('');
  const [addedCatalogItems, setAddedCatalogItems] = useState<Record<string, AppLayerSelection>>(
    {}
  );
  const [includeLinkedComponents, setIncludeLinkedComponents] = useState(false);
  const [extraPathsText, setExtraPathsText] = useState('');

  // Optional live footprint inspection cache for existing or newly added apps
  const [footprintsByApp, setFootprintsByApp] = useState<Record<string, AppFootprint>>({});
  const [loadingFootprintId, setLoadingFootprintId] = useState<string | null>(null);

  // Save, compression & password state
  const [saveMode, setSaveMode] = useState<'in_place' | 'save_as'>('in_place');
  const [outputMode, setOutputMode] = useState<PackOutputMode>('clonebox_only');
  const [outputPath, setOutputPath] = useState('');
  const [compressionLevel, setCompressionLevel] = useState<number>(6);
  const [password, setPassword] = useState('');
  const [showPassword, setShowPassword] = useState(false);
  const [changePassword, setChangePassword] = useState(false);
  const [newPassword, setNewPassword] = useState('');
  const [confirmNewPassword, setConfirmNewPassword] = useState('');

  // Execution state
  const [saving, setSaving] = useState(false);
  const [liveProgress, setLiveProgress] = useState<JobProgressEvent | null>(null);
  const [editResult, setEditResult] = useState<EditPackageResult | null>(null);
  const [submitError, setSubmitError] = useState<string | null>(null);

  // Reset modal state whenever opened for a package
  useEffect(() => {
    if (!open || !pkg || !inspection) return;
    const defaultMode: PackOutputMode = pkg.isStandaloneSfx ? 'exe_only' : 'clonebox_only';
    setRemovedAppIds(new Set());
    setRemovedBlockKeys(new Set());
    setExistingAppAddLayers({});
    setExistingAppMemorySubkeys({});
    setCatalogTab('apps');
    setCatalogSearch('');
    setAddedCatalogItems({});
    setIncludeLinkedComponents(false);
    setExtraPathsText('');
    setFootprintsByApp({});
    setLoadingFootprintId(null);
    setSaveMode('in_place');
    setOutputMode(defaultMode);
    setOutputPath(buildDefaultSaveAsPath(pkg.path, defaultMode));
    setCompressionLevel(6);
    setPassword(initialPassword ?? '');
    setShowPassword(false);
    setChangePassword(false);
    setNewPassword('');
    setConfirmNewPassword('');
    setSaving(false);
    setLiveProgress(null);
    setEditResult(null);
    setSubmitError(null);
  }, [open, pkg?.path, inspection?.path, initialPassword]);

  // Unified Explorer catalog queries
  const appsQuery = useQuery({
    queryKey: ['explorer', 'installed-apps'],
    queryFn: async (): Promise<InstalledApp[]> => {
      if (typeof cloneboxApi.scanInstalledAppsWithOptions === 'function') {
        const res = await cloneboxApi.scanInstalledAppsWithOptions({ forceRefresh: false });
        if (res && Array.isArray(res.apps)) return res.apps;
      }
      if (typeof cloneboxApi.scanInstalledApps === 'function') {
        return (await cloneboxApi.scanInstalledApps()) ?? [];
      }
      return [];
    },
    enabled: open,
    staleTime: 5 * 60 * 1000,
    retry: false,
  });

  const stacksQuery = useQuery({
    queryKey: ['explorer', 'dev-stacks'],
    queryFn: async (): Promise<DevStack[]> => {
      if (typeof cloneboxApi.scanDevStacks === 'function') {
        return (await cloneboxApi.scanDevStacks()) ?? [];
      }
      return [];
    },
    enabled: open,
    staleTime: 5 * 60 * 1000,
    retry: false,
  });

  const drivesQuery = useQuery({
    queryKey: ['vault', 'system-drives'],
    queryFn: async () => {
      if (typeof cloneboxApi.getSystemDrives === 'function') {
        return (await cloneboxApi.getSystemDrives()) ?? [];
      }
      return [];
    },
    enabled: open,
    staleTime: 30_000,
    retry: false,
  });

  const manifestApps = inspection?.manifest?.apps ?? [];
  const existingAppIdSet = useMemo(
    () => new Set(manifestApps.map((a) => a.id)),
    [manifestApps]
  );

  // Group blocks by appId
  const blocksByApp = useMemo(() => {
    const map = new Map<string, PackageBlockInfo[]>();
    for (const blk of inspection?.blocks ?? []) {
      if (blk.layer === 'manifest' || blk.layer === 'icon') continue;
      const list = map.get(blk.appId) ?? [];
      list.push(blk);
      map.set(blk.appId, list);
    }
    return map;
  }, [inspection?.blocks]);

  const orphanBlocks = useMemo(() => {
    const list: PackageBlockInfo[] = [];
    for (const [appId, blks] of blocksByApp.entries()) {
      if (!existingAppIdSet.has(appId)) {
        list.push(...blks);
      }
    }
    return list;
  }, [blocksByApp, existingAppIdSet]);

  const catalogApps = appsQuery.data ?? [];
  const catalogStacks = stacksQuery.data ?? [];

  const catalogNameMap = useMemo(() => {
    const map = new Map<
      string,
      { name: string; sizeBytes?: number; subtitle?: string; iconBase64?: string }
    >();
    for (const app of catalogApps) {
      map.set(app.id, {
        name: app.name,
        sizeBytes: app.estimatedSizeBytes,
        subtitle: app.version || app.publisher,
        iconBase64: app.iconBase64,
      });
    }
    for (const stack of catalogStacks) {
      if (!map.has(stack.id)) {
        const sizeBytes = stack.heavyDirs.reduce((acc, d) => acc + (d.sizeBytes || 0), 0);
        map.set(stack.id, {
          name: stack.name,
          sizeBytes,
          subtitle: stack.version || stack.description,
        });
      }
    }
    return map;
  }, [catalogApps, catalogStacks]);

  const filteredCatalogApps = useMemo(() => {
    const q = catalogSearch.trim().toLowerCase();
    return catalogApps.filter((app) => {
      if (!q) return true;
      return (
        app.name.toLowerCase().includes(q) ||
        app.id.toLowerCase().includes(q) ||
        app.publisher.toLowerCase().includes(q)
      );
    });
  }, [catalogApps, catalogSearch]);

  const filteredCatalogStacks = useMemo(() => {
    const q = catalogSearch.trim().toLowerCase();
    return catalogStacks.filter((stack) => {
      if (!stack.detected && !stack.isCustom) return false;
      if (!q) return true;
      return (
        stack.name.toLowerCase().includes(q) ||
        stack.id.toLowerCase().includes(q) ||
        stack.description.toLowerCase().includes(q)
      );
    });
  }, [catalogStacks, catalogSearch]);

  // Estimate space required on target drive
  const drives = drivesQuery.data ?? [];
  const effectiveTargetPath =
    saveMode === 'save_as' && outputPath.trim() ? outputPath.trim() : pkg?.path ?? '';
  const matchedDrive = useMemo(
    () => matchDriveForPath(effectiveTargetPath, drives),
    [effectiveTargetPath, drives]
  );

  const estimatedRequiredBytes = useMemo(() => {
    let base = inspection?.fileSizeBytes ?? pkg?.fileSizeBytes ?? 0;
    for (const blk of inspection?.blocks ?? []) {
      if (removedAppIds.has(blk.appId) || removedBlockKeys.has(blk.key)) {
        base = Math.max(0, base - blk.compressedSize);
      }
    }
    for (const appId of Object.keys(addedCatalogItems)) {
      const fp = footprintsByApp[appId];
      const cat = catalogNameMap.get(appId);
      const rawEst = fp ? fp.totalSizeBytes : cat?.sizeBytes ?? 0;
      base += Math.round(rawEst * 0.65);
    }
    const effectiveMode =
      saveMode === 'save_as' ? outputMode : pkg?.isStandaloneSfx ? 'exe_only' : 'clonebox_only';
    const sfxOverhead =
      effectiveMode === 'exe_only' || effectiveMode === 'both' ? 7 * 1024 * 1024 : 0;
    const multiplier = effectiveMode === 'both' ? 2 : 1;
    // Include temp staging margin for atomic in-place replace
    const atomicMargin = saveMode === 'in_place' ? 1.05 : 1.02;
    return Math.max(1024, Math.round((base + sfxOverhead) * multiplier * atomicMargin));
  }, [
    inspection?.fileSizeBytes,
    inspection?.blocks,
    pkg?.fileSizeBytes,
    pkg?.isStandaloneSfx,
    removedAppIds,
    removedBlockKeys,
    addedCatalogItems,
    footprintsByApp,
    catalogNameMap,
    saveMode,
    outputMode,
  ]);

  const hasInsufficientSpace = Boolean(
    matchedDrive &&
      Number.isFinite(matchedDrive.freeBytes) &&
      matchedDrive.freeBytes < estimatedRequiredBytes
  );

  const parsedExtraPaths = useMemo(
    () =>
      extraPathsText
        .split(/\r?\n/)
        .map((s) => s.trim())
        .filter(Boolean),
    [extraPathsText]
  );

  const hasExistingLayerAdditions = useMemo(
    () =>
      Object.entries(existingAppAddLayers).some(
        ([appId, layers]) =>
          !removedAppIds.has(appId) && Object.values(layers).some(Boolean)
      ),
    [existingAppAddLayers, removedAppIds]
  );

  const hasChanges = Boolean(
    removedAppIds.size > 0 ||
      removedBlockKeys.size > 0 ||
      Object.keys(addedCatalogItems).length > 0 ||
      hasExistingLayerAdditions ||
      parsedExtraPaths.length > 0 ||
      saveMode === 'save_as' ||
      (changePassword && newPassword.trim().length > 0)
  );

  const passwordMismatch =
    changePassword && confirmNewPassword.length > 0 && newPassword !== confirmNewPassword;

  // Helpers to mutate state cleanly
  const toggleRemoveApp = (appId: string) => {
    setRemovedAppIds((prev) => {
      const next = new Set(prev);
      if (next.has(appId)) next.delete(appId);
      else next.add(appId);
      return next;
    });
  };

  const toggleRemoveBlockKeys = (keys: string[]) => {
    if (keys.length === 0) return;
    setRemovedBlockKeys((prev) => {
      const next = new Set(prev);
      const allMarked = keys.every((k) => next.has(k));
      for (const k of keys) {
        if (allMarked) next.delete(k);
        else next.add(k);
      }
      return next;
    });
  };

  const toggleRemoveLayerForApp = (appBlocks: PackageBlockInfo[], layer: InspectableLayerKey) => {
    const keys = appBlocks.filter((b) => b.layer === layer).map((b) => b.key);
    toggleRemoveBlockKeys(keys);
  };

  const toggleExistingAppAddLayer = (appId: string, layer: EditableLayerKey) => {
    setExistingAppAddLayers((prev) => {
      const cur = prev[appId] ?? {};
      return {
        ...prev,
        [appId]: {
          ...cur,
          [layer]: !cur[layer],
        },
      };
    });
  };

  const loadFootprint = async (appId: string) => {
    if (footprintsByApp[appId]) return;
    setLoadingFootprintId(appId);
    try {
      const list =
        typeof cloneboxApi.inspectAppFootprintWithOptions === 'function'
          ? await cloneboxApi.inspectAppFootprintWithOptions({ appIds: [appId], forceRefresh: false })
          : await cloneboxApi.inspectAppFootprint({ appIds: [appId] });
      const fp = list?.[0];
      if (fp) {
        setFootprintsByApp((prev) => ({ ...prev, [appId]: fp }));
        const defaultSubs = fp.memoryItems.filter((m) => m.selectedByDefault).map((m) => m.subkey);
        setExistingAppMemorySubkeys((prev) => ({
          ...prev,
          [appId]: prev[appId] ?? (defaultSubs.length > 0 ? defaultSubs : fp.memoryItems.map((m) => m.subkey)),
        }));
      }
    } catch {
      // Non-fatal if app is not installed locally
    } finally {
      setLoadingFootprintId(null);
    }
  };

  const toggleExistingMemorySubkey = (appId: string, subkey: string) => {
    setExistingAppMemorySubkeys((prev) => {
      const cur = prev[appId] ?? [];
      const next = cur.includes(subkey) ? cur.filter((s) => s !== subkey) : [...cur, subkey];
      return { ...prev, [appId]: next };
    });
  };

  const handleAddCatalogItem = (id: string) => {
    setAddedCatalogItems((prev) => {
      if (prev[id]) {
        const next = { ...prev };
        delete next[id];
        return next;
      }
      return {
        ...prev,
        [id]: {
          includeRuntime: true,
          includeCache: false,
          includeRegistry: true,
          includeShortcuts: true,
        },
      };
    });
  };

  const updateAddedItemLayer = (
    id: string,
    patch: Partial<AppLayerSelection>
  ) => {
    setAddedCatalogItems((prev) => {
      const cur = prev[id];
      if (!cur) return prev;
      return {
        ...prev,
        [id]: {
          ...cur,
          ...patch,
        },
      };
    });
  };

  const handleBrowseOutputPath = async () => {
    try {
      const isExe = outputMode === 'exe_only';
      const picked = await saveDialog({
        defaultPath: outputPath || buildDefaultSaveAsPath(pkg?.path ?? 'package.clonebox', outputMode),
        filters: isExe
          ? [{ name: 'Windows Executable', extensions: ['exe'] }]
          : [{ name: 'CloneBox Package', extensions: ['clonebox'] }],
      });
      if (typeof picked === 'string' && picked.trim()) {
        setOutputPath(picked.trim());
      }
    } catch (err) {
      addToast({
        title: common.error,
        description: err instanceof Error ? err.message : String(err),
        variant: 'danger',
      });
    }
  };

  const handleOutputModeChange = (mode: PackOutputMode) => {
    setOutputMode(mode);
    if (outputPath.trim()) {
      setOutputPath(replacePathExtension(outputPath.trim(), mode));
    }
  };

  const handleSave = async () => {
    if (!pkg || !inspection) return;
    setSubmitError(null);

    if (inspection.encrypted && !password.trim()) {
      setSubmitError(pwdTxt.required);
      return;
    }
    if (changePassword && newPassword !== confirmNewPassword) {
      setSubmitError(txt.passwordMismatch);
      return;
    }
    if (saveMode === 'save_as' && !outputPath.trim()) {
      setSubmitError(
        language === 'ar' ? 'يرجى تحديد مسار الملف الجديد.' : 'Please specify a destination path.'
      );
      return;
    }

    const addAppIdsSet = new Set<string>(Object.keys(addedCatalogItems));
    const appLayerSelections: Record<string, AppLayerSelection> = {};

    for (const [appId, sel] of Object.entries(addedCatalogItems)) {
      appLayerSelections[appId] = sel;
    }

    for (const [appId, layers] of Object.entries(existingAppAddLayers)) {
      if (removedAppIds.has(appId)) continue;
      const anySelected = Object.values(layers).some(Boolean);
      if (!anySelected) continue;
      addAppIdsSet.add(appId);
      const wantMemory = Boolean(layers.memory);
      appLayerSelections[appId] = {
        includeRuntime: Boolean(layers.runtime),
        includeCache: Boolean(layers.cache),
        includeRegistry: Boolean(layers.registry),
        includeShortcuts: Boolean(layers.shortcuts),
        selectedMemorySubkeys: wantMemory
          ? existingAppMemorySubkeys[appId]
          : [],
      };
    }

    const effectiveRemoveBlockKeys = Array.from(removedBlockKeys).filter((key) => {
      const blk = inspection.blocks.find((b) => b.key === key);
      return blk ? !removedAppIds.has(blk.appId) : true;
    });

    const effectiveOutputMode: PackOutputMode =
      saveMode === 'save_as'
        ? outputMode
        : pkg.isStandaloneSfx
          ? 'exe_only'
          : 'clonebox_only';

    const config: EditPackageConfig = {
      packagePath: pkg.path,
      outputPath: saveMode === 'save_as' ? outputPath.trim() : undefined,
      password: inspection.encrypted ? password : password.trim() || undefined,
      newPassword: changePassword && newPassword.trim() ? newPassword.trim() : undefined,
      compressionLevel,
      outputMode: effectiveOutputMode,
      removeAppIds: Array.from(removedAppIds),
      removeBlockKeys: effectiveRemoveBlockKeys,
      addAppIds: Array.from(addAppIdsSet),
      appLayerSelections,
      extraPaths: parsedExtraPaths,
      includeLinkedComponents,
    };

    setSaving(true);
    setLiveProgress(null);
    let unlisten: (() => void) | undefined;

    try {
      unlisten = await cloneboxApi.onJobProgress((ev) => {
        if (
          ev.jobType === 'edit' ||
          ev.jobType === 'pack' ||
          ev.jobType === 'sfx' ||
          !ev.jobType
        ) {
          setLiveProgress(ev);
        }
      });

      const res = await cloneboxApi.editPackageBundle({ config });
      setEditResult(res);
      await queryClient.invalidateQueries({ queryKey: ['clonebox-vault-packages'] });
      addToast({
        title: txt.successToast,
        description: res.packagePath,
        variant: 'success',
      });
      onEdited?.(res);
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      setSubmitError(msg);
      addToast({
        title: common.error,
        description: msg,
        variant: 'danger',
      });
    } finally {
      unlisten?.();
      setSaving(false);
    }
  };

  return (
    <Modal
      open={open && Boolean(pkg) && Boolean(inspection)}
      onClose={saving ? () => {} : onClose}
      closeOnOverlayClick={!saving}
      title={pkg ? `${txt.title}: ${pkg.packageName}` : txt.title}
      description={txt.subtitle}
      size="xl"
      footer={
        editResult ? (
          <div className="flex flex-wrap items-center justify-end gap-2 w-full">
            <Button
              variant="secondary"
              onClick={() => {
                void cloneboxApi
                  .openInExplorer({ path: editResult.packagePath })
                  .catch((err) => {
                    addToast({
                      title: common.error,
                      description: err instanceof Error ? err.message : String(err),
                      variant: 'danger',
                    });
                  });
              }}
            >
              <FolderOpen className="w-4 h-4" />
              {txt.openOutputFolder}
            </Button>
            <Button variant="primary" onClick={onClose}>
              {txt.doneCloseBtn}
            </Button>
          </div>
        ) : (
          <div className="flex flex-wrap items-center justify-between gap-2 w-full">
            <span className="text-[11px] text-[var(--color-muted,#475E7A)]">
              {!hasChanges ? txt.noChangesHint : ''}
            </span>
            <div className="flex flex-wrap items-center gap-2">
              <Button variant="ghost" onClick={onClose} disabled={saving}>
                {common.cancel}
              </Button>
              <Button
                variant="primary"
                loading={saving}
                disabled={saving || !hasChanges || Boolean(passwordMismatch)}
                onClick={() => void handleSave()}
              >
                <Save className="w-4 h-4" />
                {saving ? txt.savingBtn : txt.saveChangesBtn}
              </Button>
            </div>
          </div>
        )
      }
    >
      {pkg && inspection && (
        <div className="space-y-5 min-w-0">
          {/* Edit Result Summary View */}
          {editResult ? (
            <div className="space-y-4">
              <div className="p-4 rounded-2xl border border-emerald-500/35 bg-emerald-500/10 flex items-center gap-3">
                <CheckCircle2 className="w-7 h-7 text-emerald-500 shrink-0" />
                <div className="min-w-0 flex-1">
                  <h3 className="text-sm font-extrabold text-[var(--color-title,#0E284D)]">
                    {txt.resultTitle}
                  </h3>
                  <p className="text-xs font-mono text-[var(--color-muted,#475E7A)] truncate mt-0.5" dir="ltr">
                    {editResult.packagePath}
                  </p>
                  {editResult.sfxPath && (
                    <p className="text-xs font-mono text-emerald-700 dark:text-emerald-300 truncate mt-0.5" dir="ltr">
                      SFX: {editResult.sfxPath}
                    </p>
                  )}
                </div>
                {editResult.encrypted && (
                  <Badge variant="warning">
                    <Lock className="w-3 h-3" />
                    AES-256
                  </Badge>
                )}
              </div>

              <div className="grid grid-cols-2 sm:grid-cols-3 lg:grid-cols-6 gap-2.5 text-xs">
                <div className="p-3 rounded-xl border border-emerald-500/30 bg-emerald-500/[0.05]">
                  <span className="text-[11px] text-[var(--color-muted,#475E7A)] block">
                    {txt.blocksCopiedRaw}
                  </span>
                  <p className="text-base font-black mt-1 tabular-nums text-emerald-600 dark:text-emerald-400">
                    {editResult.blocksCopiedRaw}
                  </p>
                </div>
                <div className="p-3 rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/60 dark:bg-slate-900/40">
                  <span className="text-[11px] text-[var(--color-muted,#475E7A)] block">
                    {txt.blocksRecompressed}
                  </span>
                  <p className="text-base font-black mt-1 tabular-nums">
                    {editResult.blocksRecompressed}
                  </p>
                </div>
                <div className="p-3 rounded-xl border border-[#00A0FF]/30 bg-[#00A0FF]/[0.05]">
                  <span className="text-[11px] text-[var(--color-muted,#475E7A)] block">
                    {txt.blocksAdded}
                  </span>
                  <p className="text-base font-black mt-1 tabular-nums text-[var(--color-primary,#00A0FF)]">
                    +{editResult.blocksAdded}
                  </p>
                </div>
                <div className="p-3 rounded-xl border border-rose-500/30 bg-rose-500/[0.05]">
                  <span className="text-[11px] text-[var(--color-muted,#475E7A)] block">
                    {txt.blocksRemoved}
                  </span>
                  <p className="text-base font-black mt-1 tabular-nums text-rose-600 dark:text-rose-400">
                    -{editResult.blocksRemoved}
                  </p>
                </div>
                <div className="p-3 rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/60 dark:bg-slate-900/40">
                  <span className="text-[11px] text-[var(--color-muted,#475E7A)] block">
                    {txt.outputBytes}
                  </span>
                  <p className="text-sm font-black mt-1 tabular-nums">
                    <BidiBytes bytes={editResult.outputFileBytes} lang={language} />
                  </p>
                </div>
                <div className="p-3 rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/60 dark:bg-slate-900/40">
                  <span className="text-[11px] text-[var(--color-muted,#475E7A)] block">
                    {txt.duration}
                  </span>
                  <p className="text-sm font-black mt-1 tabular-nums">
                    <BidiDuration ms={editResult.durationMs} decimalUnderMinute lang={language} />
                  </p>
                </div>
              </div>
            </div>
          ) : (
            <>
              {/* Raw Copy Highlight Banner */}
              <div className="p-3 rounded-xl border border-[#00A0FF]/30 bg-[#00A0FF]/[0.06] flex flex-wrap items-center justify-between gap-2 text-xs">
                <div className="flex items-center gap-2 min-w-0">
                  <Zap className="w-4 h-4 text-[var(--color-primary,#00A0FF)] shrink-0" />
                  <span className="font-semibold text-[var(--color-title,#0E284D)]">
                    {txt.rawCopyBanner}
                  </span>
                </div>
                <div className="flex items-center gap-1.5 shrink-0">
                  {pkg.isStandaloneSfx && (
                    <Badge variant="success">.exe SFX</Badge>
                  )}
                  {inspection.encrypted && (
                    <Badge variant="warning">
                      <Lock className="w-3 h-3" />
                      AES-256
                    </Badge>
                  )}
                </div>
              </div>

              {/* Section 1: Existing Apps & Layers */}
              <div className="space-y-2.5">
                <h3 className="text-xs font-extrabold text-[var(--color-title,#0E284D)] flex items-center gap-1.5">
                  <Layers className="w-4 h-4 text-[var(--color-primary,#00A0FF)]" />
                  {txt.existingTitle} ({manifestApps.length})
                </h3>

                {manifestApps.length === 0 ? (
                  <p className="text-xs text-[var(--color-muted,#475E7A)]">{txt.noApps}</p>
                ) : (
                  <div className="space-y-2.5">
                    {manifestApps.map((app) => {
                      const appBlocks = blocksByApp.get(app.id) ?? [];
                      const isRemoved = removedAppIds.has(app.id);
                      const addMap = existingAppAddLayers[app.id] ?? {};
                      const runtimeBlocks = appBlocks.filter((b) => b.layer === 'runtime');
                      const runtimeUntouched =
                        !isRemoved &&
                        runtimeBlocks.length > 0 &&
                        runtimeBlocks.every((b) => !removedBlockKeys.has(b.key)) &&
                        !addMap.runtime &&
                        !(changePassword && newPassword.trim().length > 0);
                      const fp = footprintsByApp[app.id];
                      const appIconSrc = normalizeIconSrc(
                        app.iconBase64 ?? catalogNameMap.get(app.id)?.iconBase64
                      );
                      const groupedBlocks = (() => {
                        const groups = new Map<
                          string,
                          { label: string; blocks: PackageBlockInfo[] }
                        >();
                        for (const blk of appBlocks) {
                          const label = blk.subkey || blk.layer;
                          const groupKey = `${blk.layer}::${label}`;
                          const existing = groups.get(groupKey);
                          if (existing) {
                            existing.blocks.push(blk);
                          } else {
                            groups.set(groupKey, { label, blocks: [blk] });
                          }
                        }
                        return Array.from(groups.entries());
                      })();

                      const presentLayers = INSPECTABLE_LAYERS.filter((layer) =>
                        appBlocks.some((b) => b.layer === layer)
                      );
                      const missingLayers = ADDABLE_LAYERS.filter(
                        (layer) => !appBlocks.some((b) => b.layer === layer) || layer === 'memory' || layer === 'cache'
                      );

                      return (
                        <Card
                          key={app.id}
                          className={cn(
                            'p-3.5 space-y-3 transition-opacity',
                            isRemoved && 'opacity-65 border-rose-500/40 bg-rose-500/[0.04]'
                          )}
                        >
                          <div className="flex flex-wrap items-center justify-between gap-2">
                            <div className="flex flex-wrap items-center gap-2 min-w-0">
                              <div className="w-7 h-7 rounded-lg border border-[var(--surface-border,#DDE7F3)] bg-[var(--surface-card,#FFFFFF)] flex items-center justify-center overflow-hidden p-0.5 shrink-0">
                                {appIconSrc ? (
                                  <img
                                    src={appIconSrc}
                                    alt={app.name}
                                    className="w-full h-full object-contain"
                                  />
                                ) : (
                                  <Box className="w-4 h-4 text-[var(--color-primary,#00A0FF)]" />
                                )}
                              </div>
                              <span
                                className={cn(
                                  'text-sm font-extrabold truncate',
                                  isRemoved && 'line-through text-rose-600 dark:text-rose-400'
                                )}
                              >
                                {app.name}
                              </span>
                              {app.version && (
                                <Badge variant="neutral">v{app.version}</Badge>
                              )}
                              <Badge variant="neutral">
                                {appBlocks.length} {txt.blocksCount}
                              </Badge>
                              {isRemoved && (
                                <Badge variant="danger">{txt.removedBadge}</Badge>
                              )}
                              {runtimeUntouched && (
                                <Badge variant="success">
                                  <Zap className="w-3 h-3" />
                                  {txt.untouchedRawHint}
                                </Badge>
                              )}
                            </div>

                            <div className="flex flex-wrap items-center gap-1.5">
                              {!isRemoved && !fp && (
                                <Button
                                  size="sm"
                                  variant="ghost"
                                  loading={loadingFootprintId === app.id}
                                  onClick={() => void loadFootprint(app.id)}
                                >
                                  <Search className="w-3.5 h-3.5" />
                                  {txt.inspectLiveBtn}
                                </Button>
                              )}
                              <Button
                                size="sm"
                                variant={isRemoved ? 'secondary' : 'outline'}
                                className={
                                  isRemoved
                                    ? ''
                                    : 'text-rose-600 dark:text-rose-400 border-rose-500/30 hover:bg-rose-500/10'
                                }
                                onClick={() => toggleRemoveApp(app.id)}
                              >
                                {isRemoved ? (
                                  <>
                                    <RotateCcw className="w-3.5 h-3.5" />
                                    {txt.undoRemoveApp}
                                  </>
                                ) : (
                                  <>
                                    <Trash2 className="w-3.5 h-3.5" />
                                    {txt.removeApp}
                                  </>
                                )}
                              </Button>
                            </div>
                          </div>

                          {!isRemoved && (
                            <>
                              {/* Present Layers (toggle removal) */}
                              {presentLayers.length > 0 && (
                                <div className="space-y-1.5">
                                  <p className="text-[11px] font-semibold text-[var(--color-muted,#475E7A)]">
                                    {txt.presentLayersLabel}
                                  </p>
                                  <div className="flex flex-wrap gap-1.5">
                                    {presentLayers.map((layer) => {
                                      const layerBlocks = appBlocks.filter((b) => b.layer === layer);
                                      const allRemoved = layerBlocks.every((b) =>
                                        removedBlockKeys.has(b.key)
                                      );
                                      const totalLayerBytes = layerBlocks.reduce(
                                        (s, b) => s + b.compressedSize,
                                        0
                                      );
                                      return (
                                        <button
                                          key={`${app.id}-present-${layer}`}
                                          type="button"
                                          onClick={() =>
                                            toggleRemoveLayerForApp(appBlocks, layer)
                                          }
                                          className={cn(
                                            'inline-flex items-center gap-1.5 px-2.5 py-1 rounded-xl text-xs font-semibold border transition-colors',
                                            allRemoved
                                              ? 'border-rose-500/45 bg-rose-500/10 text-rose-700 dark:text-rose-300 line-through'
                                              : 'border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/80 dark:bg-slate-900/50 text-[var(--color-title,#0E284D)] hover:border-rose-400'
                                          )}
                                        >
                                          <Badge
                                            variant={
                                              allRemoved
                                                ? 'danger'
                                                : LAYER_BADGE_VARIANT[layer]
                                            }
                                          >
                                            {txt.layers[layer]}
                                          </Badge>
                                          <span className="text-[11px] tabular-nums">
                                            <BidiBytes bytes={totalLayerBytes} lang={language} />
                                          </span>
                                          <span className="text-[10px] opacity-75">
                                            {allRemoved ? txt.removeLayerHint : txt.keepLabel}
                                          </span>
                                        </button>
                                      );
                                    })}
                                  </div>
                                </div>
                              )}

                              {/* Individual blocks compact chips (grouped across multipart chunks for clean UX) */}
                              {appBlocks.length > 1 && (
                                <div className="flex flex-wrap gap-1">
                                  {groupedBlocks.map(([groupKey, { label, blocks }]) => {
                                    const keys = blocks.map((b) => b.key);
                                    const allRemoved = keys.every((k) => removedBlockKeys.has(k));
                                    return (
                                      <button
                                        key={groupKey}
                                        type="button"
                                        onClick={() => toggleRemoveBlockKeys(keys)}
                                        title={keys.join(', ')}
                                        className={cn(
                                          'inline-flex items-center gap-1 px-2 py-0.5 rounded-lg text-[10px] font-mono border transition-colors',
                                          allRemoved
                                            ? 'border-rose-500/40 bg-rose-500/10 text-rose-600 line-through'
                                            : 'border-[var(--surface-border,#DDE7F3)] text-[var(--color-muted,#475E7A)] hover:border-rose-400'
                                        )}
                                        dir="ltr"
                                      >
                                        <span>
                                          {label}
                                          {blocks.length > 1 ? ` ×${blocks.length}` : ''}
                                        </span>
                                        <span>({allRemoved ? '×' : '✓'})</span>
                                      </button>
                                    );
                                  })}
                                </div>
                              )}

                              {/* Add / Update Missing Layers */}
                              <div className="space-y-1.5 pt-2 border-t border-[var(--surface-border,#DDE7F3)]">
                                <p className="text-[11px] font-semibold text-[var(--color-muted,#475E7A)]">
                                  {txt.missingLayersLabel}
                                </p>
                                <div className="flex flex-wrap gap-1.5">
                                  {missingLayers.map((layer) => {
                                    const checked = Boolean(addMap[layer]);
                                    return (
                                      <label
                                        key={`${app.id}-add-${layer}`}
                                        className={cn(
                                          'inline-flex items-center gap-1.5 px-2.5 py-1 rounded-xl text-xs font-semibold border cursor-pointer transition-colors',
                                          checked
                                            ? 'border-[#00A0FF] bg-[#00A0FF]/10 text-[var(--color-primary,#00A0FF)]'
                                            : 'border-[var(--surface-border,#DDE7F3)] text-[var(--color-muted,#475E7A)] hover:text-[var(--color-title,#0E284D)]'
                                        )}
                                      >
                                        <input
                                          type="checkbox"
                                          className="sr-only"
                                          checked={checked}
                                          onChange={() =>
                                            toggleExistingAppAddLayer(app.id, layer)
                                          }
                                        />
                                        {checked ? (
                                          <Check className="w-3.5 h-3.5" />
                                        ) : (
                                          <Plus className="w-3.5 h-3.5" />
                                        )}
                                        <span>
                                          {txt.addLayerPrefix} {txt.layers[layer]}
                                        </span>
                                      </label>
                                    );
                                  })}
                                </div>

                                {/* Optional live memory subkeys picker if footprint loaded & memory checked */}
                                {addMap.memory && fp && fp.memoryItems.length > 0 && (
                                  <div className="mt-2 p-2.5 rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/60 dark:bg-slate-900/40 space-y-1.5">
                                    <p className="text-[11px] font-bold">
                                      {txt.memorySubkeysLabel}
                                    </p>
                                    <div className="flex flex-wrap gap-1.5">
                                      {fp.memoryItems.map((m) => {
                                        const subChecked = (
                                          existingAppMemorySubkeys[app.id] ?? []
                                        ).includes(m.subkey);
                                        return (
                                          <label
                                            key={m.subkey}
                                            className={cn(
                                              'inline-flex items-center gap-1.5 px-2 py-1 rounded-lg text-[11px] border cursor-pointer',
                                              subChecked
                                                ? 'border-[#00A0FF] bg-[#00A0FF]/10 font-semibold'
                                                : 'border-[var(--surface-border,#DDE7F3)] opacity-75'
                                            )}
                                          >
                                            <input
                                              type="checkbox"
                                              className="sr-only"
                                              checked={subChecked}
                                              onChange={() =>
                                                toggleExistingMemorySubkey(app.id, m.subkey)
                                              }
                                            />
                                            <span>{m.label}</span>
                                            <BidiBytes bytes={m.sizeBytes} lang={language} />
                                          </label>
                                        );
                                      })}
                                    </div>
                                  </div>
                                )}
                              </div>
                            </>
                          )}
                        </Card>
                      );
                    })}
                  </div>
                )}

                {orphanBlocks.length > 0 && (
                  <div className="flex flex-wrap gap-1.5 pt-1">
                    {orphanBlocks.map((blk) => {
                      const blkRemoved = removedBlockKeys.has(blk.key);
                      return (
                        <button
                          key={blk.key}
                          type="button"
                          onClick={() => toggleRemoveBlockKeys([blk.key])}
                          className={cn(
                            'inline-flex items-center gap-1.5 px-2.5 py-1 rounded-lg text-xs border',
                            blkRemoved
                              ? 'border-rose-500/40 bg-rose-500/10 text-rose-600 line-through'
                              : 'border-[var(--surface-border,#DDE7F3)]'
                          )}
                        >
                          <code className="font-mono text-[11px]" dir="ltr">
                            {blk.key}
                          </code>
                        </button>
                      );
                    })}
                  </div>
                )}
              </div>

              {/* Section 2: Add Apps or Dev Stacks from Explorer Catalog */}
              <div className="space-y-3 pt-2 border-t border-[var(--surface-border,#DDE7F3)]">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <h3 className="text-xs font-extrabold text-[var(--color-title,#0E284D)] flex items-center gap-1.5">
                    <Sparkles className="w-4 h-4 text-[var(--color-primary,#00A0FF)]" />
                    {txt.addCatalogTitle}
                  </h3>
                  <div className="flex items-center gap-1.5">
                    <button
                      type="button"
                      onClick={() => setCatalogTab('apps')}
                      className={cn(
                        'px-2.5 py-1 rounded-lg text-xs font-bold border transition-colors',
                        catalogTab === 'apps'
                          ? 'bg-[var(--color-primary,#00A0FF)] text-white border-transparent'
                          : 'border-[var(--surface-border,#DDE7F3)] text-[var(--color-muted,#475E7A)]'
                      )}
                    >
                      {txt.appsTab}
                    </button>
                    <button
                      type="button"
                      onClick={() => setCatalogTab('stacks')}
                      className={cn(
                        'px-2.5 py-1 rounded-lg text-xs font-bold border transition-colors',
                        catalogTab === 'stacks'
                          ? 'bg-[var(--color-primary,#00A0FF)] text-white border-transparent'
                          : 'border-[var(--surface-border,#DDE7F3)] text-[var(--color-muted,#475E7A)]'
                      )}
                    >
                      {txt.stacksTab}
                    </button>
                  </div>
                </div>

                <div className="relative">
                  <Search className="w-3.5 h-3.5 text-[var(--color-muted,#475E7A)] absolute start-3 top-1/2 -translate-y-1/2 pointer-events-none" />
                  <Input
                    value={catalogSearch}
                    onChange={(e) => setCatalogSearch(e.target.value)}
                    placeholder={txt.searchCatalogPlaceholder}
                    className="ps-9 h-9 text-xs"
                  />
                </div>

                {(appsQuery.isLoading || stacksQuery.isLoading) && (
                  <p className="text-xs text-[var(--color-muted,#475E7A)]">
                    {txt.loadingCatalog}
                  </p>
                )}

                <div className="max-h-44 overflow-y-auto space-y-1.5 pe-1">
                  {catalogTab === 'apps' ? (
                    filteredCatalogApps.length === 0 ? (
                      <p className="text-xs text-[var(--color-muted,#475E7A)]">
                        {txt.noCatalogMatches}
                      </p>
                    ) : (
                      filteredCatalogApps.map((app) => {
                        const inPkg = existingAppIdSet.has(app.id);
                        const isAdded = Boolean(addedCatalogItems[app.id]);
                        const appIconSrc = normalizeIconSrc(app.iconBase64);
                        return (
                          <div
                            key={app.id}
                            className="flex flex-wrap items-center justify-between gap-2 p-2.5 rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/60 dark:bg-slate-900/40 text-xs"
                          >
                            <div className="flex items-center gap-2.5 min-w-0 flex-1">
                              <div className="w-8 h-8 rounded-lg border border-[var(--surface-border,#DDE7F3)] bg-[var(--surface-card,#FFFFFF)] flex items-center justify-center overflow-hidden p-0.5 shrink-0">
                                {appIconSrc ? (
                                  <img
                                    src={appIconSrc}
                                    alt={app.name}
                                    className="w-full h-full object-contain"
                                  />
                                ) : (
                                  <AppWindow className="w-4 h-4 text-[var(--color-primary,#00A0FF)]" />
                                )}
                              </div>
                              <div className="min-w-0 flex-1">
                                <div className="flex flex-wrap items-center gap-1.5">
                                  <span className="font-bold truncate">{app.name}</span>
                                  {app.version && (
                                    <span className="text-[10px] text-[var(--color-muted,#475E7A)]">
                                      v{app.version}
                                    </span>
                                  )}
                                  {app.isCustom && (
                                    <Badge variant="primary">Custom</Badge>
                                  )}
                                </div>
                                <p className="text-[11px] text-[var(--color-muted,#475E7A)] truncate">
                                  {app.publisher || app.installLocation}
                                </p>
                              </div>
                            </div>
                            <div className="flex items-center gap-2 shrink-0">
                              <span className="text-[11px] font-bold tabular-nums">
                                <BidiBytes bytes={app.estimatedSizeBytes} lang={language} />
                              </span>
                              {inPkg ? (
                                <Badge variant="neutral">{txt.alreadyInPackage}</Badge>
                              ) : (
                                <Button
                                  size="sm"
                                  variant={isAdded ? 'secondary' : 'outline'}
                                  onClick={() => handleAddCatalogItem(app.id)}
                                >
                                  {isAdded ? (
                                    <>
                                      <Check className="w-3.5 h-3.5 text-emerald-500" />
                                      {txt.addedBadge}
                                    </>
                                  ) : (
                                    <>
                                      <Plus className="w-3.5 h-3.5" />
                                      {txt.addBtn}
                                    </>
                                  )}
                                </Button>
                              )}
                            </div>
                          </div>
                        );
                      })
                    )
                  ) : filteredCatalogStacks.length === 0 ? (
                    <p className="text-xs text-[var(--color-muted,#475E7A)]">
                      {txt.noCatalogMatches}
                    </p>
                  ) : (
                    filteredCatalogStacks.map((stack) => {
                      const inPkg = existingAppIdSet.has(stack.id);
                      const isAdded = Boolean(addedCatalogItems[stack.id]);
                      const stackBytes = stack.heavyDirs.reduce(
                        (sum, d) => sum + (d.sizeBytes || 0),
                        0
                      );
                      return (
                        <div
                          key={stack.id}
                          className="flex flex-wrap items-center justify-between gap-2 p-2.5 rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/60 dark:bg-slate-900/40 text-xs"
                        >
                          <div className="flex items-center gap-2.5 min-w-0 flex-1">
                            <div className="w-8 h-8 rounded-lg border border-[var(--surface-border,#DDE7F3)] bg-[var(--surface-card,#FFFFFF)] flex items-center justify-center overflow-hidden p-0.5 shrink-0">
                              <Database className="w-4 h-4 text-[var(--color-primary,#00A0FF)]" />
                            </div>
                            <div className="min-w-0 flex-1">
                              <div className="flex flex-wrap items-center gap-1.5">
                                <span className="font-bold truncate">{stack.name}</span>
                                {stack.version && (
                                  <Badge variant="neutral">{stack.version}</Badge>
                                )}
                              </div>
                              <p className="text-[11px] text-[var(--color-muted,#475E7A)] truncate">
                                {stack.description}
                              </p>
                            </div>
                          </div>
                          <div className="flex items-center gap-2 shrink-0">
                            <span className="text-[11px] font-bold tabular-nums">
                              <BidiBytes bytes={stackBytes} lang={language} />
                            </span>
                            {inPkg ? (
                              <Badge variant="neutral">{txt.alreadyInPackage}</Badge>
                            ) : (
                              <Button
                                size="sm"
                                variant={isAdded ? 'secondary' : 'outline'}
                                onClick={() => handleAddCatalogItem(stack.id)}
                              >
                                {isAdded ? (
                                  <>
                                    <Check className="w-3.5 h-3.5 text-emerald-500" />
                                    {txt.addedBadge}
                                  </>
                                ) : (
                                  <>
                                    <Plus className="w-3.5 h-3.5" />
                                    {txt.addBtn}
                                  </>
                                )}
                              </Button>
                            )}
                          </div>
                        </div>
                      );
                    })
                  )}
                </div>

                {/* Selected New Apps Layer Options */}
                {Object.keys(addedCatalogItems).length > 0 && (
                  <div className="space-y-2">
                    <p className="text-[11px] font-bold text-[var(--color-title,#0E284D)]">
                      {txt.selectedAddedTitle} ({Object.keys(addedCatalogItems).length})
                    </p>
                    <div className="space-y-2">
                      {Object.entries(addedCatalogItems).map(([id, sel]) => {
                        const info = catalogNameMap.get(id);
                        const addedIconSrc = normalizeIconSrc(info?.iconBase64);
                        return (
                          <div
                            key={`queued-${id}`}
                            className="p-2.5 rounded-xl border border-[#00A0FF]/35 bg-[#00A0FF]/[0.04] space-y-2 text-xs"
                          >
                            <div className="flex flex-wrap items-center justify-between gap-2">
                              <div className="flex items-center gap-2 min-w-0">
                                <div className="w-8 h-8 rounded-lg border border-[var(--surface-border,#DDE7F3)] bg-[var(--surface-card,#FFFFFF)] flex items-center justify-center overflow-hidden p-0.5 shrink-0">
                                  {addedIconSrc ? (
                                    <img
                                      src={addedIconSrc}
                                      alt={info?.name || id}
                                      className="w-full h-full object-contain"
                                    />
                                  ) : (
                                    <AppWindow className="w-4 h-4 text-[var(--color-primary,#00A0FF)]" />
                                  )}
                                </div>
                                <span className="font-bold truncate">{info?.name || id}</span>
                              </div>
                              <Button
                                size="sm"
                                variant="ghost"
                                className="text-rose-600 dark:text-rose-400"
                                onClick={() => handleAddCatalogItem(id)}
                              >
                                <Trash2 className="w-3 h-3" />
                                {txt.removeAdded}
                              </Button>
                            </div>
                            <div className="flex flex-wrap gap-1.5">
                              {(
                                [
                                  ['runtime', 'includeRuntime'],
                                  ['cache', 'includeCache'],
                                  ['registry', 'includeRegistry'],
                                  ['shortcuts', 'includeShortcuts'],
                                ] as const
                              ).map(([labelKey, propKey]) => {
                                const active = Boolean(sel[propKey]);
                                return (
                                  <button
                                    key={`${id}-${propKey}`}
                                    type="button"
                                    onClick={() =>
                                      updateAddedItemLayer(id, { [propKey]: !active })
                                    }
                                    className={cn(
                                      'px-2 py-1 rounded-lg text-[11px] font-semibold border transition-colors',
                                      active
                                        ? 'border-[#00A0FF] bg-[#00A0FF]/12 text-[var(--color-primary,#00A0FF)]'
                                        : 'border-[var(--surface-border,#DDE7F3)] text-[var(--color-muted,#475E7A)]'
                                    )}
                                  >
                                    {txt.layers[labelKey]}
                                  </button>
                                );
                              })}
                              {(() => {
                                const memoryActive =
                                  sel.selectedMemorySubkeys === undefined ||
                                  sel.selectedMemorySubkeys.length > 0;
                                return (
                                  <button
                                    key={`${id}-memory`}
                                    type="button"
                                    onClick={() =>
                                      updateAddedItemLayer(id, {
                                        selectedMemorySubkeys: memoryActive ? [] : undefined,
                                      })
                                    }
                                    className={cn(
                                      'px-2 py-1 rounded-lg text-[11px] font-semibold border transition-colors',
                                      memoryActive
                                        ? 'border-[#00A0FF] bg-[#00A0FF]/12 text-[var(--color-primary,#00A0FF)]'
                                        : 'border-[var(--surface-border,#DDE7F3)] text-[var(--color-muted,#475E7A)]'
                                    )}
                                  >
                                    {txt.layers.memory}
                                  </button>
                                );
                              })()}
                            </div>
                          </div>
                        );
                      })}
                    </div>

                    <Switch
                      checked={includeLinkedComponents}
                      onChange={setIncludeLinkedComponents}
                      label={txt.includeLinkedLabel}
                    />
                  </div>
                )}

                <div>
                  <label className="block text-[11px] font-semibold text-[var(--color-title,#0E284D)] mb-1">
                    {txt.extraPathsLabel}
                  </label>
                  <textarea
                    rows={2}
                    value={extraPathsText}
                    onChange={(e) => setExtraPathsText(e.target.value)}
                    placeholder={txt.extraPathsPlaceholder}
                    dir="ltr"
                    className="w-full rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/70 dark:bg-slate-900/70 px-3 py-2 text-xs font-mono focus:border-[var(--color-primary,#00A0FF)] focus:outline-none"
                  />
                </div>
              </div>

              {/* Section 3: Save Mode, Drive Space, Compression & Password */}
              <div className="space-y-3 pt-2 border-t border-[var(--surface-border,#DDE7F3)]">
                <h3 className="text-xs font-extrabold text-[var(--color-title,#0E284D)] flex items-center gap-1.5">
                  <Archive className="w-4 h-4 text-[var(--color-primary,#00A0FF)]" />
                  {txt.saveOptionsTitle}
                </h3>

                <div className="grid grid-cols-1 sm:grid-cols-2 gap-2.5">
                  <button
                    type="button"
                    onClick={() => setSaveMode('in_place')}
                    className={cn(
                      'p-3 rounded-xl border text-start transition-colors space-y-1',
                      saveMode === 'in_place'
                        ? 'border-[#00A0FF] bg-[#00A0FF]/10'
                        : 'border-[var(--surface-border,#DDE7F3)] hover:border-slate-400'
                    )}
                  >
                    <p className="text-xs font-extrabold flex items-center gap-1.5">
                      <Pencil className="w-3.5 h-3.5 text-[var(--color-primary,#00A0FF)]" />
                      {txt.saveModeInPlace}
                    </p>
                    <p className="text-[11px] text-[var(--color-muted,#475E7A)]">
                      {txt.saveModeInPlaceDesc}
                    </p>
                  </button>

                  <button
                    type="button"
                    onClick={() => setSaveMode('save_as')}
                    className={cn(
                      'p-3 rounded-xl border text-start transition-colors space-y-1',
                      saveMode === 'save_as'
                        ? 'border-[#00A0FF] bg-[#00A0FF]/10'
                        : 'border-[var(--surface-border,#DDE7F3)] hover:border-slate-400'
                    )}
                  >
                    <p className="text-xs font-extrabold flex items-center gap-1.5">
                      <FileOutput className="w-3.5 h-3.5 text-[var(--color-primary,#00A0FF)]" />
                      {txt.saveModeSaveAs}
                    </p>
                    <p className="text-[11px] text-[var(--color-muted,#475E7A)]">
                      {txt.saveModeSaveAsDesc}
                    </p>
                  </button>
                </div>

                {saveMode === 'save_as' && (
                  <div className="space-y-2.5 p-3 rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/60 dark:bg-slate-900/40">
                    <div className="flex flex-wrap items-center gap-2">
                      <span className="text-[11px] font-bold">{txt.outputFormatLabel}:</span>
                      {(
                        [
                          ['clonebox_only', txt.formatClonebox],
                          ['exe_only', txt.formatExe],
                          ['both', txt.formatBoth],
                        ] as const
                      ).map(([mode, label]) => (
                        <button
                          key={mode}
                          type="button"
                          onClick={() => handleOutputModeChange(mode)}
                          className={cn(
                            'px-2.5 py-1 rounded-lg text-xs font-semibold border transition-colors',
                            outputMode === mode
                              ? 'bg-[var(--color-primary,#00A0FF)] text-white border-transparent'
                              : 'border-[var(--surface-border,#DDE7F3)] text-[var(--color-muted,#475E7A)]'
                          )}
                        >
                          {label}
                        </button>
                      ))}
                    </div>

                    <div className="flex flex-col sm:flex-row items-stretch sm:items-end gap-2">
                      <div className="flex-1 min-w-0">
                        <Input
                          label={txt.outputPathLabel}
                          value={outputPath}
                          onChange={(e) => setOutputPath(e.target.value)}
                          dir="ltr"
                          className="font-mono text-xs h-9"
                        />
                      </div>
                      <Button
                        size="sm"
                        variant="secondary"
                        onClick={() => void handleBrowseOutputPath()}
                      >
                        <FolderOpen className="w-3.5 h-3.5" />
                        {txt.browseBtn}
                      </Button>
                    </div>
                  </div>
                )}

                {/* Drive Free Space Check */}
                <div
                  className={cn(
                    'p-3 rounded-xl border flex flex-wrap items-center justify-between gap-2 text-xs',
                    hasInsufficientSpace
                      ? 'border-rose-500/45 bg-rose-500/10 text-rose-700 dark:text-rose-300'
                      : 'border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/60 dark:bg-slate-900/40'
                  )}
                >
                  <div className="flex flex-wrap items-center gap-3">
                    <span className="inline-flex items-center gap-1.5 font-bold">
                      <HardDrive className="w-3.5 h-3.5 text-[var(--color-primary,#00A0FF)]" />
                      {txt.driveSpaceLabel}:{' '}
                      <code className="font-mono" dir="ltr">
                        {matchedDrive?.letter || effectiveTargetPath.slice(0, 2) || '—'}
                      </code>
                    </span>
                    {matchedDrive && (
                      <span>
                        {txt.driveFreeLabel}:{' '}
                        <strong>
                          <BidiBytes bytes={matchedDrive.freeBytes} lang={language} />
                        </strong>
                      </span>
                    )}
                    <span>
                      {txt.estimatedSizeLabel}:{' '}
                      <strong>
                        <BidiBytes bytes={estimatedRequiredBytes} lang={language} />
                      </strong>
                    </span>
                  </div>
                  {hasInsufficientSpace && (
                    <span className="inline-flex items-center gap-1 font-bold">
                      <AlertTriangle className="w-3.5 h-3.5 shrink-0" />
                      {txt.insufficientSpaceWarning}
                    </span>
                  )}
                </div>

                {/* Compression Level & Password */}
                <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
                  <div className="p-3 rounded-xl border border-[var(--surface-border,#DDE7F3)] space-y-2">
                    <div className="flex items-center justify-between gap-2 text-xs">
                      <span className="font-bold flex items-center gap-1.5">
                        <Cpu className="w-3.5 h-3.5 text-[var(--color-primary,#00A0FF)]" />
                        {txt.compressionLabel}
                      </span>
                      <Badge variant="primary" className="tabular-nums">
                        Zstd {compressionLevel}
                      </Badge>
                    </div>
                    <div className="flex flex-wrap gap-1.5">
                      {(
                        [
                          [3, txt.presets.fast],
                          [6, txt.presets.balanced],
                          [17, txt.presets.ultra],
                        ] as const
                      ).map(([lvl, label]) => (
                        <button
                          key={lvl}
                          type="button"
                          onClick={() => setCompressionLevel(lvl)}
                          className={cn(
                            'px-2.5 py-1 rounded-lg text-[11px] font-semibold border transition-colors',
                            compressionLevel === lvl
                              ? 'bg-[var(--color-primary,#00A0FF)] text-white border-transparent'
                              : 'border-[var(--surface-border,#DDE7F3)] text-[var(--color-muted,#475E7A)]'
                          )}
                        >
                          {label}
                        </button>
                      ))}
                    </div>
                  </div>

                  <div className="p-3 rounded-xl border border-[var(--surface-border,#DDE7F3)] space-y-2.5">
                    {inspection.encrypted && (
                      <div className="relative">
                        <Input
                          type={showPassword ? 'text' : 'password'}
                          label={txt.passwordLabel}
                          placeholder={txt.passwordPlaceholder}
                          value={password}
                          onChange={(e) => setPassword(e.target.value)}
                          className="pe-10 h-9 text-xs"
                        />
                        <button
                          type="button"
                          onClick={() => setShowPassword((v) => !v)}
                          aria-label={showPassword ? 'Hide password' : 'Show password'}
                          className="absolute end-2 top-[28px] p-1 rounded-lg text-[var(--color-muted,#475E7A)]"
                        >
                          {showPassword ? (
                            <EyeOff className="w-3.5 h-3.5" />
                          ) : (
                            <Eye className="w-3.5 h-3.5" />
                          )}
                        </button>
                      </div>
                    )}

                    <Switch
                      checked={changePassword}
                      onChange={setChangePassword}
                      label={txt.changePasswordLabel}
                    />

                    {changePassword && (
                      <div className="space-y-2">
                        <p className="text-[11px] text-amber-600 dark:text-amber-400 flex items-center gap-1">
                          <KeyRound className="w-3 h-3 shrink-0" />
                          {txt.reencryptHint}
                        </p>
                        <Input
                          type={showPassword ? 'text' : 'password'}
                          label={txt.newPasswordLabel}
                          placeholder={txt.newPasswordPlaceholder}
                          value={newPassword}
                          onChange={(e) => setNewPassword(e.target.value)}
                          className="h-9 text-xs"
                        />
                        <Input
                          type={showPassword ? 'text' : 'password'}
                          label={txt.confirmPasswordLabel}
                          value={confirmNewPassword}
                          onChange={(e) => setConfirmNewPassword(e.target.value)}
                          error={passwordMismatch ? txt.passwordMismatch : undefined}
                          className="h-9 text-xs"
                        />
                      </div>
                    )}
                  </div>
                </div>
              </div>

              {/* Live Progress */}
              {saving && (
                <div className="p-3.5 rounded-xl border border-[#00A0FF]/35 bg-[#00A0FF]/[0.05] space-y-2">
                  <div className="flex items-center justify-between gap-2 text-xs">
                    <span className="font-bold flex items-center gap-1.5">
                      <FileArchive className="w-4 h-4 text-[var(--color-primary,#00A0FF)]" />
                      {txt.progressTitle}
                    </span>
                    <span className="text-[11px] text-[var(--color-muted,#475E7A)] truncate">
                      {liveProgress?.currentBlock || liveProgress?.currentItem || liveProgress?.stage || ''}
                    </span>
                  </div>
                  <ProgressBar
                    value={liveProgress?.percent ?? 15}
                    label={liveProgress?.stage || txt.savingBtn}
                    animated={!liveProgress}
                  />
                </div>
              )}

              {/* Inline Error */}
              {submitError && (
                <div className="p-3 rounded-xl border border-rose-500/40 bg-rose-500/10 text-xs text-rose-700 dark:text-rose-300 flex items-center gap-2">
                  <AlertTriangle className="w-4 h-4 shrink-0" />
                  <span className="break-words">{submitError}</span>
                </div>
              )}
            </>
          )}
        </div>
      )}
    </Modal>
  );
};
