import React, { useState } from 'react';
import { open } from '@tauri-apps/plugin-dialog';
import {
  AlertTriangle,
  Check,
  ChevronDown,
  ChevronUp,
  Code2,
  Copy,
  Database,
  FileKey2,
  Filter,
  FolderGit2,
  FolderOpen,
  Globe,
  Info,
  Layers,
  Pencil,
  Plus,
  RotateCcw,
  Save,
  ShieldCheck,
  Trash2,
  X,
} from 'lucide-react';
import { Badge, Button, Card, Input, PlainTechHint, Switch } from '@/shared/ui';
import { useUIStore } from '@/core/store/useUIStore';
import {
  getPortabilityContainerClasses,
  getPortabilityCopyBundle,
  getPortabilityVerdictMeta,
  localizePortabilityWarnings,
  localizeVerdictItem,
  resolvePortabilityTone,
} from '@/core/i18n/portabilityMessages';
import type {
  AppFootprint,
  AppFootprintOverride,
  AppLayerSelection,
  BrowserDiscoveryResult,
  BrowserFamily,
  CustomLayerPath,
} from '@/types/clonebox';
import { BidiBytes } from '@/shared/utils/format';
import {
  getConfidenceMeta,
  getPortabilityFlags,
  getPortabilityTierMeta,
} from '@/features/explorer/utils';
import { buildFallbackCompressionEstimate, getPackCopy, getSafetyMeta } from './utils';

interface StepLayersProps {
  footprints: AppFootprint[];
  isLoadingFootprints: boolean;
  includeRuntime: boolean;
  onChangeIncludeRuntime: (v: boolean) => void;
  includeCache: boolean;
  onChangeIncludeCache: (v: boolean) => void;
  includeLinkedComponents: boolean;
  onChangeIncludeLinked: (v: boolean) => void;
  includeRuntimeSnapshot: boolean;
  onChangeIncludeSnapshot: (v: boolean) => void;
  selectedMemorySubkeys: Record<string, string[]>;
  onChangeSelectedMemorySubkeys: (next: Record<string, string[]>) => void;
  appLayerSelections?: Record<string, AppLayerSelection>;
  onChangeAppLayerSelection?: (appId: string, next: AppLayerSelection) => void;
  exclusionGlobs: string[];
  onChangeExclusionGlobs: (globs: string[]) => void;
  compressionLevel?: number;
  footprintOverrides?: Record<string, AppFootprintOverride>;
  onEditMemoryPath?: (appId: string, subkey: string, nextPath: string) => void;
  onExcludeLayerPath?: (appId: string, path: string, subkey?: string) => void;
  onAddCustomLayerPath?: (appId: string, item: CustomLayerPath) => void;
  onRestoreExcludedPaths?: (appId: string) => void;
  onSaveAppPathOverride?: (appId: string) => Promise<void>;
  savingOverrideAppId?: string | null;
  browserDiscoveries?: BrowserDiscoveryResult[];
  browserPasswordCsvPaths?: Record<string, string>;
  onBrowserPasswordCsvChange?: (profileKey: string, csvPath: string) => void;
}

function guessBrowserFamilyFromName(appName: string): BrowserFamily | null {
  const lower = appName.toLowerCase();
  if (lower.includes('webview2')) return null;
  if (lower.includes('firefox') || lower.includes('mozilla firefox')) return 'firefox';
  if (lower.includes('google chrome') || /\bchrome\b/.test(lower)) return 'chrome';
  if (lower.includes('microsoft edge') || /\bedge\b/.test(lower)) return 'edge';
  if (lower.includes('brave')) return 'brave';
  if (lower.includes('opera')) return 'opera';
  if (lower.includes('vivaldi')) return 'vivaldi';
  return null;
}

export const StepLayers: React.FC<StepLayersProps> = ({
  footprints,
  isLoadingFootprints,
  includeRuntime,
  onChangeIncludeRuntime,
  includeCache,
  onChangeIncludeCache,
  includeLinkedComponents,
  onChangeIncludeLinked,
  includeRuntimeSnapshot,
  onChangeIncludeSnapshot,
  selectedMemorySubkeys,
  onChangeSelectedMemorySubkeys,
  appLayerSelections = {},
  onChangeAppLayerSelection,
  exclusionGlobs,
  onChangeExclusionGlobs,
  compressionLevel = 9,
  footprintOverrides = {},
  onEditMemoryPath,
  onExcludeLayerPath,
  onAddCustomLayerPath,
  onRestoreExcludedPaths,
  onSaveAppPathOverride,
  savingOverrideAppId = null,
  browserDiscoveries = [],
  browserPasswordCsvPaths = {},
  onBrowserPasswordCsvChange,
}) => {
  const language = useUIStore((s) => s.language);
  const copy = getPackCopy(language);
  const [globInput, setGlobInput] = useState('');
  const [copiedBrowserUrl, setCopiedBrowserUrl] = useState<string | null>(null);

  const browseCsvFile = async (defaultPath: string | undefined, onPicked: (picked: string) => void) => {
    try {
      const picked = await open({
        directory: false,
        multiple: false,
        defaultPath: defaultPath || undefined,
        filters: [{ name: 'CSV Passwords', extensions: ['csv'] }],
      });
      if (typeof picked === 'string' && picked.trim()) {
        onPicked(picked.trim());
      }
    } catch {
      // Cancelled or non-Tauri preview
    }
  };

  const handleCopyExportUrl = (url: string) => {
    try {
      void navigator.clipboard?.writeText(url);
      setCopiedBrowserUrl(url);
      window.setTimeout(() => {
        setCopiedBrowserUrl((prev) => (prev === url ? null : prev));
      }, 2000);
    } catch {
      // Ignore clipboard failures
    }
  };

  // Inline edit state for an existing memory item: key = `${appId}:${subkey}`
  const [editingKey, setEditingKey] = useState<string | null>(null);
  const [editPathValue, setEditPathValue] = useState('');

  // Inline add form state keyed by appId
  const [addingForApp, setAddingForApp] = useState<{
    appId: string;
    kind: 'memory' | 'cache';
  } | null>(null);
  const [newLayerLabel, setNewLayerLabel] = useState('');
  const [newLayerPath, setNewLayerPath] = useState('');
  const [expandedTechByAppId, setExpandedTechByAppId] = useState<Record<string, boolean>>({});
  const [expandedVerdictByAppId, setExpandedVerdictByAppId] = useState<Record<string, boolean>>({});
  const portCopy = getPortabilityCopyBundle(language);

  const toggleSubkey = (appId: string, subkey: string) => {
    const current = selectedMemorySubkeys[appId] ?? [];
    const nextList = current.includes(subkey)
      ? current.filter((s) => s !== subkey)
      : [...current, subkey];
    onChangeSelectedMemorySubkeys({
      ...selectedMemorySubkeys,
      [appId]: nextList,
    });
  };

  const setAllSubkeysForApp = (app: AppFootprint, selectAll: boolean) => {
    onChangeSelectedMemorySubkeys({
      ...selectedMemorySubkeys,
      [app.appId]: selectAll ? app.memoryItems.map((m) => m.subkey) : [],
    });
  };

  const handleAddGlob = () => {
    const trimmed = globInput.trim();
    if (!trimmed) return;
    if (!exclusionGlobs.includes(trimmed)) {
      onChangeExclusionGlobs([...exclusionGlobs, trimmed]);
    }
    setGlobInput('');
  };

  const browseFolder = async (defaultPath: string | undefined, onPicked: (picked: string) => void) => {
    try {
      const picked = await open({
        directory: true,
        multiple: false,
        defaultPath: defaultPath || undefined,
      });
      if (typeof picked === 'string' && picked.trim()) {
        onPicked(picked.trim());
      }
    } catch {
      // Cancelled or non-Tauri preview
    }
  };

  const startEditItem = (appId: string, subkey: string, currentPath: string) => {
    setEditingKey(`${appId}:${subkey}`);
    setEditPathValue(currentPath);
  };

  const commitEditItem = (appId: string, subkey: string) => {
    const trimmed = editPathValue.trim();
    if (trimmed && onEditMemoryPath) {
      onEditMemoryPath(appId, subkey, trimmed);
    }
    setEditingKey(null);
    setEditPathValue('');
  };

  const openAddForm = (appId: string, kind: 'memory' | 'cache') => {
    setAddingForApp({ appId, kind });
    setNewLayerLabel('');
    setNewLayerPath('');
  };

  const commitAddForm = () => {
    if (!addingForApp || !onAddCustomLayerPath) return;
    const cleanPath = newLayerPath.trim();
    if (!cleanPath) return;
    const label =
      newLayerLabel.trim() ||
      cleanPath.split(/[\\/]/).filter(Boolean).pop() ||
      (addingForApp.kind === 'memory' ? 'Custom Saves' : 'Custom Cache');
    const prefix = addingForApp.kind === 'memory' ? 'custom_mem' : 'custom_cache';
    onAddCustomLayerPath(addingForApp.appId, {
      subkey: `${prefix}_${Date.now().toString(36)}`,
      label,
      path: cleanPath,
      kind: addingForApp.kind,
    });
    setAddingForApp(null);
    setNewLayerLabel('');
    setNewLayerPath('');
  };

  const resolveAppSel = (appId: string): AppLayerSelection =>
    appLayerSelections[appId] ?? {
      includeRuntime,
      includeCache,
      includeRegistry: true,
      includeShortcuts: true,
    };

  const applyAppPreset = (
    fp: AppFootprint,
    preset: 'full' | 'memory_only' | 'runtime_only'
  ) => {
    const allSubs = fp.memoryItems.map((m) => m.subkey);
    if (preset === 'full') {
      onChangeAppLayerSelection?.(fp.appId, {
        includeRuntime: true,
        includeCache: true,
        includeRegistry: true,
        includeShortcuts: true,
        selectedMemorySubkeys: allSubs,
      });
      onChangeSelectedMemorySubkeys({
        ...selectedMemorySubkeys,
        [fp.appId]: allSubs,
      });
    } else if (preset === 'memory_only') {
      onChangeAppLayerSelection?.(fp.appId, {
        includeRuntime: false,
        includeCache: false,
        includeRegistry: true,
        includeShortcuts: false,
        selectedMemorySubkeys: allSubs,
      });
      onChangeSelectedMemorySubkeys({
        ...selectedMemorySubkeys,
        [fp.appId]: allSubs,
      });
    } else {
      onChangeAppLayerSelection?.(fp.appId, {
        includeRuntime: true,
        includeCache: false,
        includeRegistry: true,
        includeShortcuts: true,
        selectedMemorySubkeys: [],
      });
      onChangeSelectedMemorySubkeys({
        ...selectedMemorySubkeys,
        [fp.appId]: [],
      });
    }
  };

  const { runtimeBytes, memoryBytes, cacheBytes, estimatedBytes } = footprints.reduce(
    (acc, fp) => {
      const appSel = appLayerSelections[fp.appId];
      const appRuntime = appSel?.includeRuntime ?? includeRuntime;
      const appCache = appSel?.includeCache ?? includeCache;

      if (appRuntime) {
        acc.runtimeBytes += fp.runtimeSizeBytes || 0;
      }
      const selectedSubs = new Set(selectedMemorySubkeys[fp.appId] ?? []);
      for (const mem of fp.memoryItems) {
        if (selectedSubs.has(mem.subkey)) {
          acc.memoryBytes += mem.sizeBytes || 0;
        }
      }
      if (appCache) {
        for (const c of fp.cachePaths) {
          acc.cacheBytes += c.sizeBytes || 0;
        }
      }
      acc.estimatedBytes = acc.runtimeBytes + acc.memoryBytes + acc.cacheBytes;
      return acc;
    },
    { runtimeBytes: 0, memoryBytes: 0, cacheBytes: 0, estimatedBytes: 0 }
  );

  const estimatedCompressedBytes = buildFallbackCompressionEstimate({
    totalBytes: estimatedBytes,
    runtimeBytes,
    memoryBytes,
    cacheBytes,
    level: compressionLevel,
    encrypted: false,
    exportSfx: false,
  }).selected.estimatedOutputBytes;

  const allHeavyItems = footprints.flatMap((fp) => {
    const appSel = appLayerSelections[fp.appId];
    const appRuntime = appSel?.includeRuntime ?? includeRuntime;
    const appCache = appSel?.includeCache ?? includeCache;
    const seen = new Set<string>();
    const rawItems = [
      ...(appCache ? fp.cachePaths : []),
      ...(appRuntime || appCache ? fp.relocationItems : []),
    ];
    return rawItems
      .filter((item) => {
        const key = `${item.id}:${item.path}`;
        if (seen.has(key)) return false;
        seen.add(key);
        return true;
      })
      .map((item) => ({ appName: fp.appName, item }));
  });

  return (
    <div className="space-y-4">
      {/* Layer Toggles */}
      <Card className="p-4 sm:p-5 space-y-4">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex items-center gap-2">
            <Layers className="w-4 h-4 text-[var(--color-primary,#00A0FF)]" />
            <h2 className="text-sm font-bold text-[var(--color-title,#0E284D)]">
              {copy.step2.layersTitle}
            </h2>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <Badge variant="neutral" className="tabular-nums">
              <span>{copy.step2.estTotal}:</span>{' '}
              <BidiBytes bytes={estimatedBytes} lang={language} />
            </Badge>
            <Badge variant="success" className="tabular-nums">
              <span>{copy.step2.estCompressed}:</span>{' '}
              <span>~</span>
              <BidiBytes bytes={estimatedCompressedBytes} lang={language} />
            </Badge>
          </div>
        </div>

        <PlainTechHint
          isRtl={language === 'ar'}
          plain={
            language === 'ar'
              ? 'فكّر بالبرنامج كثلاثة أجزاء: (1) البرنامج نفسه لكي يعمل، (2) إعداداتك وحساباتك المسجلة لكي يفتح وكأنه جهازك القديم، (3) الملفات المؤقتة الثقيلة التي توفر عليك إعادة التحميل. يمكنك تعديل أو إضافة أي مسار حفظ أو كاش هنا.'
              : 'Think of any app in 3 parts: (1) the program itself so it launches, (2) your saved settings & logins so it remembers everything, and (3) downloaded caches to avoid re-downloading gigabytes. You can also edit, exclude, or add custom save/cache paths below.'
          }
          tech="Layers split capture into RUNTIME (installDir), MEMORY (AppData/Saved Games/Documents/HKCU subkeys & ENV tokens), CACHE (pub-cache/Gradle/npm heavy dirs), and LINKED sibling SDKs with per-app FootprintOverrides applied pre-compression."
        />

        <div className="grid grid-cols-1 md:grid-cols-2 gap-3">
          <div className="rounded-xl border border-[var(--surface-border,#DDE7F3)] p-3.5">
            <Switch
              checked={includeRuntime}
              onChange={onChangeIncludeRuntime}
              label={copy.step2.includeRuntime}
              description={copy.step2.includeRuntimeDesc}
              className="w-full"
            />
          </div>

          <div className="rounded-xl border border-[var(--surface-border,#DDE7F3)] p-3.5">
            <Switch
              checked={includeCache}
              onChange={onChangeIncludeCache}
              label={copy.step2.includeCache}
              description={copy.step2.includeCacheDesc}
              className="w-full"
            />
          </div>

          <div className="rounded-xl border border-[var(--surface-border,#DDE7F3)] p-3.5">
            <Switch
              checked={includeLinkedComponents}
              onChange={onChangeIncludeLinked}
              label={copy.step2.includeLinked}
              description={copy.step2.includeLinkedDesc}
              className="w-full"
            />
          </div>

          <div className="rounded-xl border border-[var(--surface-border,#DDE7F3)] p-3.5">
            <Switch
              checked={includeRuntimeSnapshot}
              onChange={onChangeIncludeSnapshot}
              label={copy.step2.includeSnapshot}
              description={copy.step2.includeSnapshotDesc}
              className="w-full"
            />
          </div>
        </div>
      </Card>

      {/* Per-App Granular Memory Subkeys & Interactive Path Editor */}
      <Card className="p-4 sm:p-5 space-y-3">
        <div className="flex items-center gap-2">
          <Database className="w-4 h-4 text-[var(--color-primary,#00A0FF)]" />
          <h2 className="text-sm font-bold text-[var(--color-title,#0E284D)]">
            {copy.step2.memoryTitle}
          </h2>
        </div>

        {isLoadingFootprints ? (
          <div className="py-8 flex items-center justify-center gap-2.5 text-xs text-[var(--color-muted,#475E7A)]">
            <div className="w-5 h-5 rounded-full border-2 border-[#00A0FF] border-t-transparent animate-spin" />
            <span>{copy.step2.inspectingFootprint}</span>
          </div>
        ) : footprints.length === 0 ? (
          <p className="text-xs text-[var(--color-muted,#475E7A)]">
            {copy.step2.noMemoryItems}
          </p>
        ) : (
          <div className="space-y-3">
            {footprints.map((fp) => {
              const selectedSet = new Set(selectedMemorySubkeys[fp.appId] ?? []);
              const appOverride = footprintOverrides[fp.appId];
              const hasOverrides = Boolean(
                appOverride &&
                  (Object.keys(appOverride.memoryPathEdits ?? {}).length > 0 ||
                    (appOverride.customPaths ?? []).length > 0 ||
                    (appOverride.excludedPaths ?? []).length > 0)
              );
              const excludedCount = appOverride?.excludedPaths?.length ?? 0;

              const appSel = resolveAppSel(fp.appId);
              const allMemSelected =
                fp.memoryItems.length > 0 && selectedSet.size === fp.memoryItems.length;
              const isFullPreset =
                appSel.includeRuntime &&
                appSel.includeCache &&
                (fp.memoryItems.length === 0 || allMemSelected);
              const isMemoryPreset =
                !appSel.includeRuntime &&
                !appSel.includeCache &&
                (fp.memoryItems.length === 0 || selectedSet.size > 0);
              const isRuntimePreset =
                appSel.includeRuntime && !appSel.includeCache && selectedSet.size === 0;
              const appCacheTotalBytes = fp.cachePaths.reduce((s, c) => s + (c.sizeBytes || 0), 0);

              return (
                <div
                  key={fp.appId}
                  data-testid={`pack-app-card-${fp.appId}`}
                  className="rounded-xl border border-[var(--surface-border,#DDE7F3)] p-3.5 space-y-3"
                >
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <div className="flex flex-wrap items-center gap-2 min-w-0">
                      <span className="text-xs sm:text-sm font-bold text-[var(--color-title,#0E284D)] truncate">
                        {fp.appName}
                      </span>
                      <Badge variant="neutral" className="tabular-nums">
                        {selectedSet.size}/{fp.memoryItems.length}
                      </Badge>
                    </div>
                    <div className="flex flex-wrap items-center gap-1.5">
                      {fp.memoryItems.length > 0 && (
                        <>
                          <Button
                            variant="ghost"
                            size="sm"
                            onClick={() => setAllSubkeysForApp(fp, true)}
                          >
                            {copy.step2.selectAll}
                          </Button>
                          <Button
                            variant="ghost"
                            size="sm"
                            onClick={() => setAllSubkeysForApp(fp, false)}
                          >
                            {copy.step2.deselectAll}
                          </Button>
                        </>
                      )}
                      {onAddCustomLayerPath && (
                        <>
                          <Button
                            variant="outline"
                            size="sm"
                            onClick={() => openAddForm(fp.appId, 'memory')}
                          >
                            <Plus className="w-3.5 h-3.5" />
                            <span>{copy.step2.addMemoryPath}</span>
                          </Button>
                          <Button
                            variant="outline"
                            size="sm"
                            onClick={() => openAddForm(fp.appId, 'cache')}
                          >
                            <Plus className="w-3.5 h-3.5" />
                            <span>{copy.step2.addCachePath}</span>
                          </Button>
                        </>
                      )}
                      {excludedCount > 0 && onRestoreExcludedPaths && (
                        <Button
                          variant="ghost"
                          size="sm"
                          onClick={() => onRestoreExcludedPaths(fp.appId)}
                        >
                          <RotateCcw className="w-3.5 h-3.5" />
                          <span>
                            {copy.step2.restoreExcludedBtn} ({excludedCount})
                          </span>
                        </Button>
                      )}
                      {hasOverrides && onSaveAppPathOverride && (
                        <Button
                          variant="secondary"
                          size="sm"
                          loading={savingOverrideAppId === fp.appId}
                          onClick={() => void onSaveAppPathOverride(fp.appId)}
                        >
                          <Save className="w-3.5 h-3.5" />
                          <span>{copy.step2.saveOverridesBtn}</span>
                        </Button>
                      )}
                    </div>
                  </div>

                  {/* Per-App Granular Presets & Runtime/Cache Toggles */}
                  {onChangeAppLayerSelection && (
                    <div className="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/60 dark:bg-slate-900/40 px-2.5 py-2">
                      <div className="flex flex-wrap items-center gap-1.5">
                        <button
                          type="button"
                          onClick={() => applyAppPreset(fp, 'full')}
                          className={`px-2.5 py-1 rounded-lg text-[11px] font-bold border transition-colors ${
                            isFullPreset
                              ? 'border-[var(--color-primary,#00A0FF)] bg-[#00A0FF]/15 text-[var(--color-primary,#00A0FF)]'
                              : 'border-[var(--surface-border,#DDE7F3)] bg-[var(--surface-card,#FFFFFF)] text-[var(--color-muted,#475E7A)] hover:border-[#00A0FF]/40'
                          }`}
                        >
                          {copy.step2.presetFull}
                        </button>
                        <button
                          type="button"
                          onClick={() => applyAppPreset(fp, 'memory_only')}
                          className={`px-2.5 py-1 rounded-lg text-[11px] font-bold border transition-colors ${
                            isMemoryPreset
                              ? 'border-[var(--color-primary,#00A0FF)] bg-[#00A0FF]/15 text-[var(--color-primary,#00A0FF)]'
                              : 'border-[var(--surface-border,#DDE7F3)] bg-[var(--surface-card,#FFFFFF)] text-[var(--color-muted,#475E7A)] hover:border-[#00A0FF]/40'
                          }`}
                        >
                          {copy.step2.presetMemoryOnly}
                        </button>
                        <button
                          type="button"
                          onClick={() => applyAppPreset(fp, 'runtime_only')}
                          className={`px-2.5 py-1 rounded-lg text-[11px] font-bold border transition-colors ${
                            isRuntimePreset
                              ? 'border-[var(--color-primary,#00A0FF)] bg-[#00A0FF]/15 text-[var(--color-primary,#00A0FF)]'
                              : 'border-[var(--surface-border,#DDE7F3)] bg-[var(--surface-card,#FFFFFF)] text-[var(--color-muted,#475E7A)] hover:border-[#00A0FF]/40'
                          }`}
                        >
                          {copy.step2.presetRuntimeOnly}
                        </button>
                      </div>

                      <div className="flex flex-wrap items-center gap-3">
                        <label className="inline-flex items-center gap-1.5 text-xs font-semibold text-[var(--color-title,#0E284D)] cursor-pointer select-none">
                          <input
                            type="checkbox"
                            checked={appSel.includeRuntime}
                            onChange={(e) =>
                              onChangeAppLayerSelection(fp.appId, {
                                ...appSel,
                                includeRuntime: e.target.checked,
                              })
                            }
                            className="w-3.5 h-3.5 accent-[#00A0FF]"
                          />
                          <span>{copy.step2.appRuntimeToggle}</span>
                          {fp.runtimeSizeBytes > 0 && (
                            <span className="text-[10px] text-[var(--color-muted,#475E7A)] tabular-nums">
                              (<BidiBytes bytes={fp.runtimeSizeBytes} lang={language} />)
                            </span>
                          )}
                        </label>
                        <label className="inline-flex items-center gap-1.5 text-xs font-semibold text-[var(--color-title,#0E284D)] cursor-pointer select-none">
                          <input
                            type="checkbox"
                            checked={appSel.includeCache}
                            onChange={(e) =>
                              onChangeAppLayerSelection(fp.appId, {
                                ...appSel,
                                includeCache: e.target.checked,
                              })
                            }
                            className="w-3.5 h-3.5 accent-[#00A0FF]"
                          />
                          <span>{copy.step2.appCacheToggle}</span>
                          {appCacheTotalBytes > 0 && (
                            <span className="text-[10px] text-[var(--color-muted,#475E7A)] tabular-nums">
                              (<BidiBytes bytes={appCacheTotalBytes} lang={language} />)
                            </span>
                          )}
                        </label>
                      </div>
                    </div>
                  )}

                  {/* Portability Warnings (Localized Plain Arabic/English + Collapsible Tech Details) */}
                  {(() => {
                    const portFlags = getPortabilityFlags(fp.portability, language);
                    const tierMeta = getPortabilityTierMeta(fp.portability, language);
                    const verdict = fp.portability?.verdict;
                    const verdictMeta = getPortabilityVerdictMeta(verdict, language);
                    const localizedWarnings = localizePortabilityWarnings(
                      fp.portability?.warnings,
                      language
                    );
                    if (
                      portFlags.length === 0 &&
                      localizedWarnings.length === 0 &&
                      !tierMeta &&
                      !verdictMeta
                    ) {
                      return null;
                    }
                    const tone = resolvePortabilityTone(fp.portability, tierMeta?.tier);
                    const styles = getPortabilityContainerClasses(tone);
                    const hasAndroidCalmDriver = localizedWarnings.some(
                      (w) => w.code.toLowerCase() === 'android_emulator_driver'
                    );
                    const displayFlags =
                      tone !== 'danger' && hasAndroidCalmDriver
                        ? portFlags.filter((f) => f.key !== 'drivers')
                        : portFlags;
                    const isTechOpen = Boolean(expandedTechByAppId[fp.appId]);

                    return (
                      <div className={`rounded-xl border p-3 space-y-2 ${styles.container}`}>
                        <div className="flex flex-wrap items-center gap-1.5">
                          {tone === 'info' ? (
                            <Info className={`w-3.5 h-3.5 shrink-0 ${styles.iconText}`} />
                          ) : tone === 'portable' ? (
                            <ShieldCheck className={`w-3.5 h-3.5 shrink-0 ${styles.iconText}`} />
                          ) : (
                            <AlertTriangle className={`w-3.5 h-3.5 shrink-0 ${styles.iconText}`} />
                          )}
                          <span className={`text-[11px] font-bold ${styles.headerText}`}>
                            {language === 'ar'
                              ? 'تنبيهات وضمان القابلية للنقل:'
                              : 'Portability & Guarantee:'}
                          </span>
                          {tierMeta && (
                            <Badge
                              variant={
                                tone !== 'danger' && tierMeta.variant === 'danger'
                                  ? 'warning'
                                  : tierMeta.variant
                              }
                              className="text-[10px]"
                            >
                              {tierMeta.label}
                            </Badge>
                          )}
                          {verdictMeta && (
                            <Badge variant={verdictMeta.badgeVariant} className="text-[10px]">
                              {verdictMeta.confidenceLabel} • {verdictMeta.recommendationLabel}
                            </Badge>
                          )}
                          {displayFlags.map((flag) => (
                            <Badge key={flag.key} variant={flag.variant} className="text-[10px]">
                              {flag.label}
                            </Badge>
                          ))}
                        </div>

                        {verdict && verdictMeta && (
                          verdict.willWorkItems.length > 0 || verdict.limitationsItems.length > 0
                        ) && (
                          <div className="space-y-1.5">
                            <button
                              type="button"
                              aria-expanded={Boolean(expandedVerdictByAppId[fp.appId])}
                              onClick={() =>
                                setExpandedVerdictByAppId((prev) => ({
                                  ...prev,
                                  [fp.appId]: !prev[fp.appId],
                                }))
                              }
                              className="inline-flex items-center gap-1 text-[11px] font-bold text-[var(--color-primary,#00A0FF)] hover:underline"
                            >
                              <span>
                                {expandedVerdictByAppId[fp.appId]
                                  ? language === 'ar'
                                    ? 'إخفاء تفاصيل النقل'
                                    : 'Hide transfer details'
                                  : language === 'ar'
                                    ? 'عرض تفاصيل النقل التلقائي والملاحظات'
                                    : 'Show auto-fix & notes'}
                              </span>
                              {expandedVerdictByAppId[fp.appId] ? (
                                <ChevronUp className="w-3 h-3" />
                              ) : (
                                <ChevronDown className="w-3 h-3" />
                              )}
                            </button>

                            {expandedVerdictByAppId[fp.appId] && (
                              <div className="grid grid-cols-1 sm:grid-cols-2 gap-2 rounded-lg border border-[var(--surface-border,#DDE7F3)] bg-[var(--surface-card,#FFFFFF)]/70 dark:bg-slate-900/50 p-2.5 text-[11px]">
                                {verdict.willWorkItems.length > 0 && (
                                  <div className="space-y-0.5">
                                    <p className="font-bold text-emerald-700 dark:text-emerald-300">
                                      {verdictMeta.willWorkTitle}
                                    </p>
                                    <ul className="space-y-0.5 text-[var(--color-muted,#475E7A)]">
                                      {verdict.willWorkItems.map((item, idx) => (
                                        <li key={`lv-w-${idx}`} className="flex items-start gap-1">
                                          <span className="text-emerald-500 shrink-0">✓</span>
                                          <span>{localizeVerdictItem(item, language)}</span>
                                        </li>
                                      ))}
                                    </ul>
                                  </div>
                                )}
                                {verdict.limitationsItems.length > 0 && (
                                  <div className="space-y-0.5">
                                    <p className="font-bold text-amber-700 dark:text-amber-300">
                                      {verdictMeta.limitationsTitle}
                                    </p>
                                    <ul className="space-y-0.5 text-[var(--color-muted,#475E7A)]">
                                      {verdict.limitationsItems.map((item, idx) => (
                                        <li key={`lv-l-${idx}`} className="flex items-start gap-1">
                                          <span className="text-amber-500 shrink-0">•</span>
                                          <span>{localizeVerdictItem(item, language)}</span>
                                        </li>
                                      ))}
                                    </ul>
                                  </div>
                                )}
                              </div>
                            )}
                          </div>
                        )}

                        {localizedWarnings.length > 0 && (
                          <div className={`space-y-1.5 text-[11px] leading-relaxed ${styles.bodyText}`}>
                            <p className="font-semibold opacity-95 flex items-start gap-1.5">
                              <ShieldCheck className="w-3.5 h-3.5 shrink-0 mt-0.5 text-emerald-600 dark:text-emerald-400" />
                              <span>{portCopy.reassuringHeader}</span>
                            </p>
                            <ul className="space-y-1 ps-1">
                              {localizedWarnings.map((w, idx) => (
                                <li key={`${w.code}-${idx}`} className="flex items-start gap-1.5">
                                  <span className="mt-1.5 w-1.5 h-1.5 rounded-full bg-current opacity-60 shrink-0" />
                                  <span>{w.plainSummary}</span>
                                </li>
                              ))}
                            </ul>

                            <div className="pt-0.5">
                              <button
                                type="button"
                                aria-expanded={isTechOpen}
                                onClick={() =>
                                  setExpandedTechByAppId((prev) => ({
                                    ...prev,
                                    [fp.appId]: !prev[fp.appId],
                                  }))
                                }
                                className={`inline-flex items-center gap-1 text-[10px] font-bold hover:underline focus:outline-none ${styles.techButton}`}
                              >
                                <Code2 className="w-3 h-3" />
                                <span>
                                  {isTechOpen ? portCopy.hideTechLabel : portCopy.showTechLabel}
                                </span>
                                {isTechOpen ? (
                                  <ChevronUp className="w-3 h-3" />
                                ) : (
                                  <ChevronDown className="w-3 h-3" />
                                )}
                              </button>

                              {isTechOpen && (
                                <div
                                  dir="ltr"
                                  className="mt-1.5 rounded-lg border border-[var(--surface-border,#DDE7F3)] bg-[var(--surface-card,#FFFFFF)]/80 dark:bg-slate-900/70 px-2.5 py-2 space-y-1 text-[10px] font-mono text-[var(--color-muted,#475E7A)] selectable-text text-left"
                                >
                                  {localizedWarnings.map((w, idx) => (
                                    <p key={`tech-${w.code}-${idx}`} className="break-words">
                                      <span className="font-bold">[{w.code}]</span> {w.rawMessage}
                                    </p>
                                  ))}
                                </div>
                              )}
                            </div>
                          </div>
                        )}
                      </div>
                    );
                  })()}

                  {/* Browser Profiles & Optional Encrypted Passwords.csv Attachment */}
                  {(() => {
                    const family = guessBrowserFamilyFromName(fp.appName);
                    if (!family || browserDiscoveries.length === 0) return null;
                    const discovery = browserDiscoveries.find((d) => d.browser === family);
                    if (!discovery || discovery.profiles.length === 0) return null;
                    const isAr = language === 'ar';
                    return (
                      <div
                        data-testid={`browser-profiles-panel-${fp.appId}`}
                        className="rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/60 dark:bg-slate-900/45 p-3 space-y-2.5"
                      >
                        <div className="flex flex-wrap items-center justify-between gap-2">
                          <div className="flex items-center gap-2">
                            <Globe className="w-4 h-4 text-[var(--color-primary,#00A0FF)] shrink-0" />
                            <span className="text-xs font-extrabold text-[var(--color-title,#0E284D)]">
                              {isAr
                                ? `بروفايلات ${discovery.browserName} (${discovery.profiles.length})`
                                : `${discovery.browserName} Profiles (${discovery.profiles.length})`}
                            </span>
                          </div>
                          <Badge
                            variant={
                              discovery.credentialMode === 'firefox_portable_nss'
                                ? 'success'
                                : 'warning'
                            }
                            className="text-[10px]"
                          >
                            {discovery.credentialMode === 'firefox_portable_nss'
                              ? isAr
                                ? '🟢 Firefox NSS — محمول 100%'
                                : '🟢 Firefox NSS — 100% Portable'
                              : discovery.credentialMode === 'chromium_app_bound_v20'
                                ? isAr
                                  ? '🟡 Chromium App-Bound v20'
                                  : '🟡 Chromium App-Bound v20'
                                : isAr
                                  ? '🟡 Chromium DPAPI v10'
                                  : '🟡 Chromium DPAPI v10'}
                          </Badge>
                        </div>

                        <div className="space-y-2">
                          {discovery.profiles.map((prof) => {
                            const csvKey = `${prof.browser}:${prof.profileDirName}`;
                            const attachedCsv = browserPasswordCsvPaths[csvKey] ?? '';
                            const isChromium = prof.credentialMode !== 'firefox_portable_nss';

                            return (
                              <div
                                key={csvKey}
                                className="rounded-lg border border-[var(--surface-border,#DDE7F3)] bg-[var(--surface-card,#FFFFFF)] p-2.5 space-y-2 text-xs"
                              >
                                <div className="flex flex-wrap items-center justify-between gap-2">
                                  <div className="min-w-0">
                                    <span className="font-bold text-[var(--color-title,#0E284D)]">
                                      {prof.displayName}
                                    </span>
                                    {prof.accountEmail && (
                                      <span
                                        dir="ltr"
                                        className="block text-[11px] font-mono text-[var(--color-muted,#475E7A)] truncate"
                                      >
                                        {prof.accountEmail}
                                      </span>
                                    )}
                                  </div>
                                  <div className="flex flex-wrap items-center gap-1.5 text-[10px]">
                                    <Badge variant="neutral">
                                      {isAr ? 'الذاكرة' : 'Memory'}:{' '}
                                      <BidiBytes bytes={prof.memorySizeBytes} lang={language} />
                                    </Badge>
                                    <Badge variant="neutral">
                                      {isAr ? 'الكاش' : 'Cache'}:{' '}
                                      <BidiBytes bytes={prof.cacheSizeBytes} lang={language} />
                                    </Badge>
                                  </div>
                                </div>

                                {isChromium && onBrowserPasswordCsvChange && (
                                  <div className="space-y-1.5 pt-1.5 border-t border-[var(--surface-border,#DDE7F3)]">
                                    <div className="flex flex-wrap items-center justify-between gap-2 text-[10px]">
                                      <span className="font-semibold text-[var(--color-muted,#475E7A)] flex items-center gap-1">
                                        <FileKey2 className="w-3.5 h-3.5 text-amber-500 shrink-0" />
                                        {isAr
                                          ? 'إرفاق Passwords.csv المصدّر (اختياري — يُشفّر AES-256-GCM)'
                                          : 'Attach exported Passwords.csv (optional — AES-256-GCM encrypted)'}
                                      </span>
                                      <button
                                        type="button"
                                        onClick={() => handleCopyExportUrl(prof.exportPasswordsUrl)}
                                        className="inline-flex items-center gap-1 font-mono text-[var(--color-primary,#00A0FF)] hover:underline"
                                      >
                                        <Copy className="w-3 h-3" />
                                        <span dir="ltr">{prof.exportPasswordsUrl}</span>
                                        {copiedBrowserUrl === prof.exportPasswordsUrl && (
                                          <span className="text-emerald-600">
                                            ({isAr ? 'تم النسخ' : 'Copied'})
                                          </span>
                                        )}
                                      </button>
                                    </div>
                                    <div className="flex flex-col sm:flex-row items-stretch sm:items-center gap-1.5">
                                      <Input
                                        dir="ltr"
                                        value={attachedCsv}
                                        onChange={(e) =>
                                          onBrowserPasswordCsvChange(csvKey, e.target.value)
                                        }
                                        placeholder={
                                          isAr
                                            ? 'مسار ملف Passwords.csv (اختياري)...'
                                            : 'Path to exported Passwords.csv (optional)...'
                                        }
                                        className="h-8 text-[11px] font-mono flex-1"
                                      />
                                      <div className="flex items-center gap-1 shrink-0">
                                        <Button
                                          type="button"
                                          variant="outline"
                                          size="sm"
                                          onClick={() =>
                                            void browseCsvFile(attachedCsv, (picked) =>
                                              onBrowserPasswordCsvChange(csvKey, picked)
                                            )
                                          }
                                        >
                                          <FolderOpen className="w-3.5 h-3.5" />
                                          <span>{isAr ? 'استعراض CSV' : 'Attach CSV'}</span>
                                        </Button>
                                        {attachedCsv && (
                                          <Button
                                            type="button"
                                            variant="ghost"
                                            size="sm"
                                            onClick={() => onBrowserPasswordCsvChange(csvKey, '')}
                                          >
                                            <X className="w-3.5 h-3.5" />
                                          </Button>
                                        )}
                                      </div>
                                    </div>
                                  </div>
                                )}
                              </div>
                            );
                          })}
                        </div>
                      </div>
                    );
                  })()}

                  {/* Memory Items */}
                  {fp.memoryItems.length === 0 ? (
                    <p className="text-xs text-[var(--color-muted,#475E7A)]">
                      {copy.step2.noMemoryItems}
                    </p>
                  ) : (
                    <div className="grid grid-cols-1 md:grid-cols-2 gap-2">
                      {fp.memoryItems.map((item) => {
                        const checked = selectedSet.has(item.subkey);
                        const itemEditKey = `${fp.appId}:${item.subkey}`;
                        const isEditing = editingKey === itemEditKey;
                        const isCustom = appOverride?.customPaths?.some(
                          (cp) => cp.subkey === item.subkey || cp.path === item.path
                        );
                        const isEdited = Boolean(appOverride?.memoryPathEdits?.[item.subkey]);

                        return (
                          <div
                            key={`${fp.appId}-${item.subkey}`}
                            className={`rounded-xl border p-2.5 space-y-2 transition-colors ${
                              checked
                                ? 'border-[#00A0FF]/45 bg-[#00A0FF]/[0.06]'
                                : 'border-[var(--surface-border,#DDE7F3)] hover:bg-slate-500/5'
                            }`}
                          >
                            <div className="flex items-start justify-between gap-2">
                              <label className="flex items-start gap-2 min-w-0 flex-1 cursor-pointer">
                                <input
                                  type="checkbox"
                                  checked={checked}
                                  onChange={() => toggleSubkey(fp.appId, item.subkey)}
                                  className="mt-0.5 w-4 h-4 accent-[#00A0FF] shrink-0"
                                />
                                <div className="min-w-0 flex-1">
                                  <div className="flex flex-wrap items-center gap-1.5">
                                    <span className="text-xs font-semibold text-[var(--color-title,#0E284D)]">
                                      {item.label}
                                    </span>
                                    <Badge variant="neutral" className="text-[10px]">
                                      {item.subkey}
                                    </Badge>
                                    {(() => {
                                      const conf = getConfidenceMeta(item.confidence, language);
                                      return conf ? (
                                        <Badge variant={conf.variant} className="text-[10px]">
                                          {conf.label}
                                        </Badge>
                                      ) : null;
                                    })()}
                                    {isCustom && (
                                      <Badge variant="primary" className="text-[10px]">
                                        {copy.step2.customBadge}
                                      </Badge>
                                    )}
                                    {isEdited && (
                                      <Badge variant="warning" className="text-[10px]">
                                        {copy.step2.editedBadge}
                                      </Badge>
                                    )}
                                  </div>
                                  <p
                                    dir="ltr"
                                    className="text-[10px] font-mono text-[var(--color-muted,#475E7A)] truncate mt-0.5 selectable-text"
                                    title={item.path}
                                  >
                                    {item.path}
                                  </p>
                                  {item.reason && (
                                    <p className="text-[10px] text-[var(--color-muted,#475E7A)] truncate mt-0.5">
                                      {item.reason}
                                    </p>
                                  )}
                                </div>
                              </label>

                              <div className="flex items-center gap-1 shrink-0">
                                <span className="text-[11px] font-bold tabular-nums text-[var(--color-muted,#475E7A)] me-1">
                                  <BidiBytes bytes={item.sizeBytes} lang={language} />
                                </span>
                                {onEditMemoryPath && (
                                  <button
                                    type="button"
                                    onClick={() => startEditItem(fp.appId, item.subkey, item.path)}
                                    title={copy.step2.editPath}
                                    aria-label={`${copy.step2.editPath} ${item.label}`}
                                    className="p-1 rounded-lg text-[var(--color-muted,#475E7A)] hover:text-[var(--color-primary,#00A0FF)] hover:bg-[#00A0FF]/10 transition-colors"
                                  >
                                    <Pencil className="w-3.5 h-3.5" />
                                  </button>
                                )}
                                {onExcludeLayerPath && (
                                  <button
                                    type="button"
                                    onClick={() => onExcludeLayerPath(fp.appId, item.path, item.subkey)}
                                    title={copy.step2.excludePath}
                                    aria-label={`${copy.step2.excludePath} ${item.label}`}
                                    className="p-1 rounded-lg text-[var(--color-muted,#475E7A)] hover:text-rose-500 hover:bg-rose-500/10 transition-colors"
                                  >
                                    <Trash2 className="w-3.5 h-3.5" />
                                  </button>
                                )}
                              </div>
                            </div>

                            {isEditing && (
                              <div className="flex flex-wrap sm:flex-nowrap items-center gap-1.5 pt-1 border-t border-[var(--surface-border,#DDE7F3)]">
                                <Input
                                  dir="ltr"
                                  value={editPathValue}
                                  onChange={(e) => setEditPathValue(e.target.value)}
                                  onKeyDown={(e) => {
                                    if (e.key === 'Enter') {
                                      e.preventDefault();
                                      commitEditItem(fp.appId, item.subkey);
                                    }
                                  }}
                                  placeholder={copy.step2.pathValuePlaceholder}
                                  className="h-8 text-[11px] font-mono"
                                />
                                <Button
                                  type="button"
                                  variant="outline"
                                  size="sm"
                                  onClick={() =>
                                    void browseFolder(editPathValue, (picked) =>
                                      setEditPathValue(picked)
                                    )
                                  }
                                  title={copy.step1.browseFolder}
                                >
                                  <FolderOpen className="w-3.5 h-3.5" />
                                </Button>
                                <Button
                                  type="button"
                                  variant="primary"
                                  size="sm"
                                  onClick={() => commitEditItem(fp.appId, item.subkey)}
                                >
                                  <Check className="w-3.5 h-3.5" />
                                </Button>
                                <Button
                                  type="button"
                                  variant="ghost"
                                  size="sm"
                                  onClick={() => {
                                    setEditingKey(null);
                                    setEditPathValue('');
                                  }}
                                >
                                  <X className="w-3.5 h-3.5" />
                                </Button>
                              </div>
                            )}
                          </div>
                        );
                      })}
                    </div>
                  )}

                  {/* Per-App Cache Paths (with Exclude) */}
                  {fp.cachePaths.length > 0 && (
                    <div
                      className={`pt-2 border-t border-[var(--surface-border,#DDE7F3)] space-y-1.5 transition-opacity ${
                        appSel.includeCache ? '' : 'opacity-50'
                      }`}
                    >
                      <p className="text-[11px] font-bold text-[var(--color-muted,#475E7A)]">
                        {copy.step2.cacheSubTitle} ({fp.cachePaths.length})
                      </p>
                      <div className="grid grid-cols-1 md:grid-cols-2 gap-2">
                        {fp.cachePaths.map((c) => {
                          const safety = getSafetyMeta(c.safety, language);
                          return (
                            <div
                              key={`${fp.appId}-cache-${c.id}-${c.path}`}
                              className="rounded-xl border border-[var(--surface-border,#DDE7F3)] p-2 flex items-center justify-between gap-2"
                            >
                              <div className="min-w-0 flex-1">
                                <div className="flex flex-wrap items-center gap-1.5">
                                  <span className="text-xs font-semibold truncate">{c.label}</span>
                                  <Badge variant={safety.variant} className="text-[10px]">
                                    {safety.label}
                                  </Badge>
                                  {(() => {
                                    const conf = getConfidenceMeta(c.confidence, language);
                                    return conf ? (
                                      <Badge variant={conf.variant} className="text-[10px]">
                                        {conf.label}
                                      </Badge>
                                    ) : null;
                                  })()}
                                </div>
                                <p
                                  dir="ltr"
                                  className="text-[10px] font-mono text-[var(--color-muted,#475E7A)] truncate"
                                  title={c.path}
                                >
                                  {c.path}
                                </p>
                                {c.reason && (
                                  <p className="text-[10px] text-[var(--color-muted,#475E7A)] truncate">
                                    {c.reason}
                                  </p>
                                )}
                              </div>
                              <div className="flex items-center gap-1 shrink-0">
                                <Badge variant="neutral" className="tabular-nums text-[10px]">
                                  <BidiBytes bytes={c.sizeBytes} lang={language} />
                                </Badge>
                                {onExcludeLayerPath && (
                                  <button
                                    type="button"
                                    onClick={() => onExcludeLayerPath(fp.appId, c.path)}
                                    title={copy.step2.excludePath}
                                    aria-label={`${copy.step2.excludePath} ${c.label}`}
                                    className="p-1 rounded-lg text-[var(--color-muted,#475E7A)] hover:text-rose-500 hover:bg-rose-500/10 transition-colors"
                                  >
                                    <Trash2 className="w-3.5 h-3.5" />
                                  </button>
                                )}
                              </div>
                            </div>
                          );
                        })}
                      </div>
                    </div>
                  )}

                  {/* Inline Add Custom Memory or Cache Path Form */}
                  {addingForApp?.appId === fp.appId && (
                    <div className="rounded-xl border border-[#00A0FF]/40 bg-[#00A0FF]/[0.05] p-3 space-y-2">
                      <div className="flex items-center justify-between gap-2">
                        <span className="text-xs font-bold text-[var(--color-title,#0E284D)]">
                          {addingForApp.kind === 'memory'
                            ? copy.step2.addMemoryPath
                            : copy.step2.addCachePath}
                        </span>
                        <button
                          type="button"
                          onClick={() => setAddingForApp(null)}
                          className="p-1 rounded text-[var(--color-muted,#475E7A)] hover:text-[var(--color-title,#0E284D)]"
                        >
                          <X className="w-3.5 h-3.5" />
                        </button>
                      </div>

                      <div className="grid grid-cols-1 sm:grid-cols-[1fr_1.6fr_auto] gap-2 items-center">
                        <Input
                          value={newLayerLabel}
                          onChange={(e) => setNewLayerLabel(e.target.value)}
                          placeholder={copy.step2.pathLabelPlaceholder}
                          className="h-9 text-xs"
                        />
                        <div className="flex items-center gap-1.5 min-w-0">
                          <Input
                            dir="ltr"
                            value={newLayerPath}
                            onChange={(e) => setNewLayerPath(e.target.value)}
                            onKeyDown={(e) => {
                              if (e.key === 'Enter') {
                                e.preventDefault();
                                commitAddForm();
                              }
                            }}
                            placeholder={copy.step2.pathValuePlaceholder}
                            className="h-9 text-xs font-mono"
                          />
                          <Button
                            type="button"
                            variant="outline"
                            size="sm"
                            onClick={() =>
                              void browseFolder(fp.installLocation, (picked) => {
                                setNewLayerPath(picked);
                                if (!newLayerLabel.trim()) {
                                  const seg = picked.split(/[\\/]/).filter(Boolean).pop();
                                  if (seg) setNewLayerLabel(seg);
                                }
                              })
                            }
                            title={copy.step1.browseFolder}
                          >
                            <FolderOpen className="w-3.5 h-3.5" />
                          </Button>
                        </div>
                        <Button
                          type="button"
                          variant="primary"
                          size="sm"
                          disabled={!newLayerPath.trim()}
                          onClick={commitAddForm}
                        >
                          <Plus className="w-3.5 h-3.5" />
                          <span>{copy.step1.addBtn}</span>
                        </Button>
                      </div>
                    </div>
                  )}
                </div>
              );
            })}
          </div>
        )}
      </Card>

      {/* Relocation Safety Preview + Exclusion Globs */}
      <div className="grid grid-cols-1 lg:grid-cols-2 gap-4">
        <Card className="p-4 sm:p-5 space-y-3 min-w-0">
          <div className="flex items-center gap-2">
            <ShieldCheck className="w-4 h-4 text-[var(--color-primary,#00A0FF)]" />
            <h3 className="text-sm font-bold text-[var(--color-title,#0E284D)]">
              {copy.step2.safetyTitle} ({allHeavyItems.length})
            </h3>
          </div>

          {allHeavyItems.length === 0 ? (
            <p className="text-xs text-[var(--color-muted,#475E7A)]">
              {copy.step2.noHeavyDirs}
            </p>
          ) : (
            <div className="space-y-2 max-h-60 overflow-y-auto pr-1">
              {allHeavyItems.map(({ appName, item }) => {
                const safety = getSafetyMeta(item.safety, language);
                return (
                  <div
                    key={`${appName}-${item.id}-${item.path}`}
                    className="rounded-xl border border-[var(--surface-border,#DDE7F3)] p-2.5 flex items-center justify-between gap-2"
                  >
                    <div className="min-w-0 flex-1">
                      <div className="flex flex-wrap items-center gap-1.5">
                        <span className="text-xs font-bold truncate">{item.label}</span>
                        <Badge variant={safety.variant}>{safety.label}</Badge>
                        {item.envVarName && (
                          <Badge variant="neutral" className="font-mono text-[10px]">
                            %{item.envVarName}%
                          </Badge>
                        )}
                      </div>
                      <p
                        dir="ltr"
                        className="text-[10px] font-mono text-[var(--color-muted,#475E7A)] truncate mt-0.5"
                        title={item.path}
                      >
                        {item.path}
                      </p>
                    </div>
                    <Badge variant="neutral" className="shrink-0 tabular-nums">
                      <BidiBytes bytes={item.sizeBytes} lang={language} />
                    </Badge>
                  </div>
                );
              })}
            </div>
          )}
        </Card>

        <Card className="p-4 sm:p-5 space-y-3 min-w-0">
          <div className="flex items-center gap-2">
            <Filter className="w-4 h-4 text-[var(--color-primary,#00A0FF)]" />
            <h3 className="text-sm font-bold text-[var(--color-title,#0E284D)]">
              {copy.step2.exclusionsTitle} ({exclusionGlobs.length})
            </h3>
          </div>

          <div className="flex items-center gap-1.5">
            <Input
              dir="ltr"
              value={globInput}
              onChange={(e) => setGlobInput(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'Enter') {
                  e.preventDefault();
                  handleAddGlob();
                }
              }}
              placeholder={copy.step2.exclusionPlaceholder}
              className="h-9 text-xs font-mono"
            />
            <Button variant="secondary" size="sm" onClick={handleAddGlob}>
              <Plus className="w-3.5 h-3.5" />
              <span>{copy.step1.addBtn}</span>
            </Button>
          </div>

          <div className="flex flex-wrap gap-1.5 pt-1">
            {exclusionGlobs.map((glob, idx) => (
              <span
                key={`${glob}-${idx}`}
                dir="ltr"
                className="inline-flex items-center gap-1.5 px-2.5 py-1 rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/80 dark:bg-slate-900/60 text-xs font-mono"
              >
                <FolderGit2 className="w-3 h-3 text-[var(--color-primary,#00A0FF)]" />
                <span>{glob}</span>
                <button
                  type="button"
                  onClick={() =>
                    onChangeExclusionGlobs(exclusionGlobs.filter((_, i) => i !== idx))
                  }
                  className="text-[var(--color-muted,#475E7A)] hover:text-rose-500"
                >
                  <X className="w-3 h-3" />
                </button>
              </span>
            ))}
          </div>
        </Card>
      </div>
    </div>
  );
};
