import React, { useMemo } from 'react';
import {
  Box,
  Check,
  CheckCircle2,
  Cpu,
  Database,
  FileArchive,
  FolderCog,
  HardDrive,
  Layers,
  Lock,
  Monitor,
  Package,
  Settings2,
  Sliders,
  Sparkles,
} from 'lucide-react';
import { Badge, Button, Card, PlainTechHint, Switch, cn } from '@/shared/ui';
import type { SupportedLanguage } from '@/core/store/useUIStore';
import type {
  AppLayerSelection,
  PackageBlockInfo,
  PackageInspection,
  PackageLayerType,
  RestoreMode,
} from '@/types/clonebox';
import { BidiBytes, BidiRatio } from '@/shared/utils/format';
import { formatDateTime, restoreTexts } from '../restoreI18n';

interface Step1PackageModeProps {
  language: SupportedLanguage;
  inspection: PackageInspection;
  mode: RestoreMode;
  selectedAppIds: string[];
  includeRuntime: boolean;
  includeCache: boolean;
  selectedMemorySubkeys: Record<string, string[]>;
  appLayerSelections?: Record<string, AppLayerSelection>;
  onModeChange: (mode: RestoreMode) => void;
  onToggleApp: (appId: string) => void;
  onSelectAllApps: (selectAll: boolean) => void;
  onIncludeRuntimeChange: (val: boolean) => void;
  onIncludeCacheChange: (val: boolean) => void;
  onToggleMemorySubkey: (appId: string, subkey: string) => void;
  onAppLayerSelectionChange?: (appId: string, next: AppLayerSelection) => void;
}

const LAYER_LABELS: Record<PackageLayerType, { ar: string; en: string; color: string }> = {
  runtime: { ar: 'ملفات التشغيل (Runtime)', en: 'Runtime', color: 'bg-[#00A0FF]' },
  memory: { ar: 'ذاكرة البرامج (Memory)', en: 'App Memory', color: 'bg-indigo-500' },
  cache: { ar: 'الكاش الثقيل (Cache)', en: 'Heavy Cache', color: 'bg-amber-500' },
  registry: { ar: 'الريجستري (Registry)', en: 'Registry', color: 'bg-purple-500' },
  env: { ar: 'متغيرات البيئة (ENV)', en: 'ENV Vars', color: 'bg-emerald-500' },
  shortcuts: { ar: 'الاختصارات (Shortcuts)', en: 'Shortcuts', color: 'bg-sky-500' },
  icon: { ar: 'الأيقونات (Icons)', en: 'Icons', color: 'bg-slate-400' },
  manifest: { ar: 'الفهرس (Manifest)', en: 'Manifest', color: 'bg-slate-500' },
};

export const Step1PackageMode: React.FC<Step1PackageModeProps> = ({
  language,
  inspection,
  mode,
  selectedAppIds,
  includeRuntime,
  includeCache,
  selectedMemorySubkeys,
  appLayerSelections = {},
  onModeChange,
  onToggleApp,
  onSelectAllApps,
  onIncludeRuntimeChange,
  onIncludeCacheChange,
  onToggleMemorySubkey,
  onAppLayerSelectionChange,
}) => {
  const txt = restoreTexts[language].step1;
  const manifest = inspection.manifest;

  const blockStats = useMemo(() => {
    const byLayer = new Map<
      PackageLayerType,
      { layer: PackageLayerType; count: number; compressed: number; uncompressed: number }
    >();
    let totalCompressed = 0;
    let totalUncompressed = 0;

    for (const block of inspection.blocks) {
      totalCompressed += block.compressedSize;
      totalUncompressed += block.uncompressedSize;
      const existing = byLayer.get(block.layer) ?? {
        layer: block.layer,
        count: 0,
        compressed: 0,
        uncompressed: 0,
      };
      existing.count += 1;
      existing.compressed += block.compressedSize;
      existing.uncompressed += block.uncompressedSize;
      byLayer.set(block.layer, existing);
    }

    return {
      layers: Array.from(byLayer.values()).sort((a, b) => b.uncompressed - a.uncompressed),
      totalCompressed,
      totalUncompressed,
    };
  }, [inspection.blocks]);

  const memorySubkeysByApp = useMemo(() => {
    const map = new Map<string, PackageBlockInfo[]>();
    for (const block of inspection.blocks) {
      if (block.layer === 'memory' && block.subkey) {
        const list = map.get(block.appId) ?? [];
        list.push(block);
        map.set(block.appId, list);
      }
    }
    return map;
  }, [inspection.blocks]);

  const layerBytesByApp = useMemo(() => {
    const map = new Map<string, { runtime: number; cache: number; memory: number }>();
    for (const block of inspection.blocks) {
      const cur = map.get(block.appId) ?? { runtime: 0, cache: 0, memory: 0 };
      if (block.layer === 'runtime') cur.runtime += block.uncompressedSize;
      else if (block.layer === 'cache') cur.cache += block.uncompressedSize;
      else if (block.layer === 'memory') cur.memory += block.uncompressedSize;
      map.set(block.appId, cur);
    }
    return map;
  }, [inspection.blocks]);

  const resolveAppSel = (appId: string): AppLayerSelection =>
    appLayerSelections[appId] ?? {
      includeRuntime,
      includeCache,
      includeRegistry: true,
      includeShortcuts: includeRuntime,
      selectedMemorySubkeys: selectedMemorySubkeys[appId],
    };

  const applyAppPreset = (appId: string, preset: 'full' | 'memory_only' | 'runtime_only') => {
    const subBlocks = memorySubkeysByApp.get(appId) ?? [];
    const allSubkeys = subBlocks.map((b) => b.subkey || b.key);
    if (preset === 'full') {
      onAppLayerSelectionChange?.(appId, {
        includeRuntime: true,
        includeCache: true,
        includeRegistry: true,
        includeShortcuts: true,
        selectedMemorySubkeys: allSubkeys,
      });
    } else if (preset === 'memory_only') {
      onAppLayerSelectionChange?.(appId, {
        includeRuntime: false,
        includeCache: false,
        includeRegistry: true,
        includeShortcuts: false,
        selectedMemorySubkeys: allSubkeys,
      });
    } else {
      onAppLayerSelectionChange?.(appId, {
        includeRuntime: true,
        includeCache: false,
        includeRegistry: true,
        includeShortcuts: true,
        selectedMemorySubkeys: [],
      });
    }
  };

  const modeCards: Array<{
    id: RestoreMode;
    icon: React.ComponentType<{ className?: string }>;
    badge?: string;
  }> = [
    { id: 'full', icon: Package },
    { id: 'custom', icon: Sliders },
    { id: 'memory_only', icon: Settings2 },
    { id: 'cache_merge', icon: Sparkles, badge: 'Smart' },
  ];

  if (!manifest) return null;

  return (
    <div className="space-y-5">
      {/* Manifest Summary Card */}
      <Card className="space-y-4">
        <div className="flex flex-wrap items-start justify-between gap-3">
          <div className="flex items-center gap-3 min-w-0">
            <div className="w-11 h-11 rounded-2xl bg-[#00A0FF]/12 border border-[#00A0FF]/25 flex items-center justify-center text-[var(--color-primary,#00A0FF)] shrink-0">
              <FileArchive className="w-5 h-5" />
            </div>
            <div className="min-w-0">
              <div className="flex flex-wrap items-center gap-2">
                <h2 className="text-base font-extrabold text-[var(--color-title,#0E284D)] truncate">
                  {manifest.packageName}
                </h2>
                <Badge variant={inspection.encrypted ? 'warning' : 'success'}>
                  {inspection.encrypted && <Lock className="w-3 h-3" />}
                  {inspection.encrypted
                    ? restoreTexts[language].picker.encryptedBadge
                    : restoreTexts[language].picker.plainBadge}
                </Badge>
              </div>
              <p className="text-xs text-[var(--color-muted,#475E7A)] mt-0.5 font-mono truncate selectable-text" dir="ltr">
                {inspection.path}
              </p>
            </div>
          </div>

          <div className="flex flex-wrap items-center gap-2 text-xs">
            <Badge variant="neutral">
              <Layers className="w-3 h-3" />
              {inspection.blocks.length} {txt.blocksCount}
            </Badge>
            <Badge variant="primary">
              <span>{txt.fileSize}:</span>{' '}
              <BidiBytes bytes={inspection.fileSizeBytes} lang={language} />
            </Badge>
          </div>
        </div>

        {/* Metadata Grid */}
        <div className="grid grid-cols-2 sm:grid-cols-3 lg:grid-cols-5 gap-2.5">
          <div className="p-2.5 rounded-xl bg-[var(--background,#F3F7FC)]/80 dark:bg-slate-900/50 border border-[var(--surface-border,#DDE7F3)] min-w-0">
            <span className="flex items-center gap-1.5 text-[11px] text-[var(--color-muted,#475E7A)]">
              <Monitor className="w-3.5 h-3.5 shrink-0" />
              {txt.machine}
            </span>
            <p className="text-xs font-bold mt-1 truncate">{manifest.machineName || '—'}</p>
          </div>
          <div className="p-2.5 rounded-xl bg-[var(--background,#F3F7FC)]/80 dark:bg-slate-900/50 border border-[var(--surface-border,#DDE7F3)] min-w-0">
            <span className="flex items-center gap-1.5 text-[11px] text-[var(--color-muted,#475E7A)]">
              <Cpu className="w-3.5 h-3.5 shrink-0" />
              {txt.arch}
            </span>
            <p className="text-xs font-bold mt-1 truncate">{manifest.osArch || 'x64'}</p>
          </div>
          <div className="p-2.5 rounded-xl bg-[var(--background,#F3F7FC)]/80 dark:bg-slate-900/50 border border-[var(--surface-border,#DDE7F3)] min-w-0">
            <span className="flex items-center gap-1.5 text-[11px] text-[var(--color-muted,#475E7A)]">
              <HardDrive className="w-3.5 h-3.5 shrink-0" />
              {txt.totalUncompressed}
            </span>
            <p className="text-xs font-bold mt-1 truncate">
              <BidiBytes bytes={blockStats.totalUncompressed} lang={language} />
            </p>
          </div>
          <div className="p-2.5 rounded-xl bg-[var(--background,#F3F7FC)]/80 dark:bg-slate-900/50 border border-[var(--surface-border,#DDE7F3)] min-w-0">
            <span className="flex items-center gap-1.5 text-[11px] text-[var(--color-muted,#475E7A)]">
              <Database className="w-3.5 h-3.5 shrink-0" />
              {txt.formatVersion}
            </span>
            <p className="text-xs font-bold mt-1 truncate">v{manifest.formatVersion}</p>
          </div>
          <div className="p-2.5 rounded-xl bg-[var(--background,#F3F7FC)]/80 dark:bg-slate-900/50 border border-[var(--surface-border,#DDE7F3)] col-span-2 sm:col-span-1 min-w-0">
            <span className="text-[11px] text-[var(--color-muted,#475E7A)] block">
              {txt.createdAt}
            </span>
            <p className="text-xs font-bold mt-1 truncate">
              {formatDateTime(manifest.createdAt, language)}
            </p>
          </div>
        </div>

        {/* Bundled Apps + Layer Breakdown */}
        <div className="grid grid-cols-1 lg:grid-cols-2 gap-4 pt-1">
          {/* Apps List */}
          <div className="space-y-2 min-w-0">
            <h3 className="text-xs font-bold text-[var(--color-title,#0E284D)] flex items-center gap-1.5">
              <Box className="w-3.5 h-3.5 text-[var(--color-primary,#00A0FF)]" />
              {txt.appsIncluded} ({manifest.apps.length})
            </h3>
            <div className="space-y-2 max-h-52 overflow-y-auto pe-1">
              {manifest.apps.map((app) => (
                <div
                  key={app.id}
                  className="flex items-center gap-2.5 p-2.5 rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/50 dark:bg-slate-900/40 min-w-0"
                >
                  {app.iconBase64 ? (
                    <img
                      src={
                        app.iconBase64.startsWith('data:')
                          ? app.iconBase64
                          : `data:image/png;base64,${app.iconBase64}`
                      }
                      alt={app.name}
                      className="w-8 h-8 rounded-lg object-contain shrink-0 bg-white/80 p-0.5 border border-[var(--surface-border,#DDE7F3)]"
                    />
                  ) : (
                    <div className="w-8 h-8 rounded-lg bg-[#00A0FF]/12 text-[var(--color-primary,#00A0FF)] flex items-center justify-center shrink-0">
                      <Package className="w-4 h-4" />
                    </div>
                  )}
                  <div className="min-w-0 flex-1">
                    <div className="flex items-center gap-1.5 min-w-0">
                      <span className="text-xs font-bold truncate">{app.name}</span>
                      {app.version && (
                        <Badge variant="neutral" className="text-[10px] px-1.5 py-0">
                          v{app.version}
                        </Badge>
                      )}
                    </div>
                    <p className="text-[11px] text-[var(--color-muted,#475E7A)] truncate font-mono">
                      {app.recipeId ? `${app.recipeId} • ` : ''}
                      {app.id}
                    </p>
                  </div>
                </div>
              ))}
            </div>
          </div>

          {/* Block / Layer Breakdown */}
          <div className="space-y-2 min-w-0">
            <h3 className="text-xs font-bold text-[var(--color-title,#0E284D)] flex items-center gap-1.5">
              <Layers className="w-3.5 h-3.5 text-[var(--color-primary,#00A0FF)]" />
              {txt.layerBreakdown}
            </h3>
            <div className="space-y-2 max-h-52 overflow-y-auto pe-1">
              {blockStats.layers.map((item) => {
                const meta = LAYER_LABELS[item.layer] || {
                  ar: item.layer,
                  en: item.layer,
                  color: 'bg-slate-400',
                };
                const ratio =
                  blockStats.totalUncompressed > 0
                    ? Math.max(4, Math.round((item.uncompressed / blockStats.totalUncompressed) * 100))
                    : 0;
                return (
                  <div
                    key={item.layer}
                    className="p-2.5 rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/50 dark:bg-slate-900/40 space-y-1.5"
                  >
                    <div className="flex items-center justify-between gap-2 text-xs">
                      <div className="flex items-center gap-2 min-w-0">
                        <span className={cn('w-2.5 h-2.5 rounded-full shrink-0', meta.color)} />
                        <span className="font-semibold truncate">
                          {language === 'ar' ? meta.ar : meta.en}
                        </span>
                        <span className="text-[11px] text-[var(--color-muted,#475E7A)] shrink-0">
                          ({item.count})
                        </span>
                      </div>
                      <span className="text-[11px] font-bold tabular-nums shrink-0">
                        <BidiRatio
                          processed={item.compressed}
                          total={item.uncompressed}
                          lang={language}
                        />
                      </span>
                    </div>
                    <div className="h-1.5 w-full rounded-full bg-slate-200/80 dark:bg-slate-800 overflow-hidden">
                      <div
                        className={cn('h-full rounded-full', meta.color)}
                        style={{ width: `${ratio}%` }}
                      />
                    </div>
                  </div>
                );
              })}
            </div>
          </div>
        </div>

        {/* Optional Runtime Snapshot Summary */}
        {manifest.runtimeSnapshot &&
          (manifest.runtimeSnapshot.wingetJson ||
            (manifest.runtimeSnapshot.npmGlobals?.length ?? 0) > 0 ||
            (manifest.runtimeSnapshot.pipFreeze?.length ?? 0) > 0) && (
            <div className="flex flex-wrap items-center gap-2 pt-2 border-t border-[var(--surface-border,#DDE7F3)] text-xs">
              <span className="font-semibold text-[var(--color-muted,#475E7A)]">
                {txt.runtimeSnapshot}:
              </span>
              {manifest.runtimeSnapshot.wingetJson && <Badge variant="primary">Winget JSON</Badge>}
              {(manifest.runtimeSnapshot.npmGlobals?.length ?? 0) > 0 && (
                <Badge variant="neutral">
                  npm globals ({manifest.runtimeSnapshot.npmGlobals?.length})
                </Badge>
              )}
              {(manifest.runtimeSnapshot.pipFreeze?.length ?? 0) > 0 && (
                <Badge variant="neutral">
                  pip freeze ({manifest.runtimeSnapshot.pipFreeze?.length})
                </Badge>
              )}
            </div>
          )}
      </Card>

      {/* Restore Mode Cards */}
      <div className="space-y-3">
        <h2 className="text-sm font-extrabold text-[var(--color-title,#0E284D)] flex items-center gap-2">
          <FolderCog className="w-4 h-4 text-[var(--color-primary,#00A0FF)]" />
          {txt.modeTitle}
        </h2>

        <PlainTechHint
          isRtl={language === 'ar'}
          plain={
            language === 'ar'
              ? 'اختر «تثبيت كامل» لجهاز جديد بالكامل، «استعادة الذاكرة فقط» إذا كان البرنامج مثبتاً مسبقاً وتريد نقل إعداداتك وحساباتك فقط، أو «دمج الكاش» لتسريع التطوير بدون إعادة تنزيل الحزم.'
              : 'Pick Full Install on a fresh PC, Memory Only when apps are already installed and you only want your settings back, or Smart Cache Merge to copy heavy package caches without overwriting binaries.'
          }
          tech="Modes filter extracted .clonebox archive blocks by layer: FULL (all 8 layers), CUSTOM (per-app + layer toggle), MEMORY_ONLY (memory/registry/env layers), CACHE_MERGE (non-destructive merge into existing PUB_CACHE / GRADLE_USER_HOME / npm dirs)."
        />

        <div className="rounded-xl border border-[#00A0FF]/25 bg-[#00A0FF]/[0.05] px-3.5 py-2.5 flex items-center gap-2 text-xs text-[var(--color-title,#0E284D)]">
          <Sliders className="w-4 h-4 text-[var(--color-primary,#00A0FF)] shrink-0" />
          <span>{txt.customModeHint}</span>
        </div>

        <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
          {modeCards.map(({ id, icon: Icon, badge }) => {
            const selected = mode === id;
            const modeCopy = txt.modes[id];
            return (
              <button
                key={id}
                type="button"
                onClick={() => onModeChange(id)}
                className={cn(
                  'text-start rounded-2xl border p-4 transition-all duration-150 flex items-start gap-3 min-w-0',
                  selected
                    ? 'border-[var(--color-primary,#00A0FF)] bg-[#00A0FF]/10 shadow-sm ring-2 ring-[#00A0FF]/20'
                    : 'border-[var(--surface-border,#DDE7F3)] bg-[var(--surface-card,#FFFFFF)] hover:border-[var(--color-primary,#00A0FF)]/50'
                )}
              >
                <div
                  className={cn(
                    'w-10 h-10 rounded-xl flex items-center justify-center shrink-0 border transition-colors',
                    selected
                      ? 'bg-[var(--color-primary,#00A0FF)] text-white border-transparent'
                      : 'bg-[var(--background,#F3F7FC)] dark:bg-slate-800 text-[var(--color-primary,#00A0FF)] border-[var(--surface-border,#DDE7F3)]'
                  )}
                >
                  <Icon className="w-5 h-5" />
                </div>
                <div className="min-w-0 flex-1">
                  <div className="flex items-center justify-between gap-2">
                    <div className="flex items-center gap-1.5 min-w-0">
                      <span className="text-sm font-extrabold text-[var(--color-title,#0E284D)] truncate">
                        {modeCopy.title}
                      </span>
                      {badge && (
                        <Badge variant="primary" className="text-[10px] px-1.5 py-0">
                          {badge}
                        </Badge>
                      )}
                    </div>
                    {selected && (
                      <CheckCircle2 className="w-4 h-4 text-[var(--color-primary,#00A0FF)] shrink-0" />
                    )}
                  </div>
                  <p className="text-xs text-[var(--color-muted,#475E7A)] mt-1 leading-relaxed">
                    {modeCopy.desc}
                  </p>
                </div>
              </button>
            );
          })}
        </div>
      </div>

      {/* Custom Mode Granular Options */}
      {mode === 'custom' && (
        <Card className="space-y-4 border-[#00A0FF]/35 bg-[#00A0FF]/[0.03]">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <h3 className="text-sm font-bold text-[var(--color-title,#0E284D)]">
              {txt.customOptionsTitle}
            </h3>
            <div className="flex items-center gap-2">
              <Button size="sm" variant="outline" onClick={() => onSelectAllApps(true)}>
                {txt.selectAll}
              </Button>
              <Button size="sm" variant="ghost" onClick={() => onSelectAllApps(false)}>
                {txt.deselectAll}
              </Button>
            </div>
          </div>

          {/* Apps Selection */}
          <div className="space-y-2">
            <p className="text-xs font-semibold text-[var(--color-muted,#475E7A)]">
              {txt.selectApps}
            </p>
            <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
              {manifest.apps.map((app) => {
                const checked = selectedAppIds.includes(app.id);
                return (
                  <button
                    key={app.id}
                    type="button"
                    onClick={() => onToggleApp(app.id)}
                    className={cn(
                      'flex items-center gap-2.5 p-2.5 rounded-xl border text-start transition-colors min-w-0',
                      checked
                        ? 'border-[var(--color-primary,#00A0FF)] bg-[var(--surface-card,#FFFFFF)]'
                        : 'border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/60 opacity-75'
                    )}
                  >
                    <span
                      className={cn(
                        'w-4 h-4 rounded flex items-center justify-center border shrink-0',
                        checked
                          ? 'bg-[var(--color-primary,#00A0FF)] border-[var(--color-primary,#00A0FF)] text-white'
                          : 'border-slate-400 bg-transparent'
                      )}
                    >
                      {checked && <Check className="w-3 h-3" />}
                    </span>
                    <span className="text-xs font-bold truncate flex-1">{app.name}</span>
                    {app.version && (
                      <span className="text-[11px] text-[var(--color-muted,#475E7A)] shrink-0">
                        v{app.version}
                      </span>
                    )}
                  </button>
                );
              })}
            </div>
            {selectedAppIds.length === 0 && (
              <p className="text-xs font-semibold text-rose-600 dark:text-rose-400">
                {txt.noAppsSelectedError}
              </p>
            )}
          </div>

          {/* Runtime & Cache Switches */}
          <div className="grid grid-cols-1 sm:grid-cols-2 gap-3 pt-2 border-t border-[var(--surface-border,#DDE7F3)]">
            <div className="p-3 rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--surface-card,#FFFFFF)]">
              <Switch
                checked={includeRuntime}
                onChange={onIncludeRuntimeChange}
                label={txt.includeRuntime}
                description={txt.includeRuntimeDesc}
              />
            </div>
            <div className="p-3 rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--surface-card,#FFFFFF)]">
              <Switch
                checked={includeCache}
                onChange={onIncludeCacheChange}
                label={txt.includeCache}
                description={txt.includeCacheDesc}
              />
            </div>
          </div>

          {/* Per-App Granular Layer & Memory Subkey Cards */}
          <div className="space-y-2 pt-2 border-t border-[var(--surface-border,#DDE7F3)]">
            <p className="text-xs font-semibold text-[var(--color-muted,#475E7A)]">
              {txt.memorySubkeysTitle}
            </p>
            {selectedAppIds.length === 0 ? (
              <p className="text-xs text-[var(--color-muted,#475E7A)] italic">
                {txt.noMemorySubkeys}
              </p>
            ) : (
              <div className="space-y-2.5">
                {selectedAppIds.map((appId) => {
                  const subBlocks = memorySubkeysByApp.get(appId) ?? [];
                  const appName = manifest.apps.find((a) => a.id === appId)?.name ?? appId;
                  const activeSubkeys = selectedMemorySubkeys[appId] ?? [];
                  const appSel = resolveAppSel(appId);
                  const bytesInfo = layerBytesByApp.get(appId) ?? {
                    runtime: 0,
                    cache: 0,
                    memory: 0,
                  };
                  const allSubsSelected =
                    subBlocks.length > 0 && activeSubkeys.length === subBlocks.length;
                  const isFullPreset =
                    appSel.includeRuntime &&
                    appSel.includeCache &&
                    (subBlocks.length === 0 || allSubsSelected);
                  const isMemoryPreset =
                    !appSel.includeRuntime &&
                    !appSel.includeCache &&
                    (subBlocks.length === 0 || activeSubkeys.length > 0);
                  const isRuntimePreset =
                    appSel.includeRuntime && !appSel.includeCache && activeSubkeys.length === 0;

                  return (
                    <div
                      key={appId}
                      data-testid={`restore-app-card-${appId}`}
                      className="p-3 rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--surface-card,#FFFFFF)] space-y-2.5"
                    >
                      <div className="flex flex-wrap items-center justify-between gap-2">
                        <p className="text-xs font-bold text-[var(--color-title,#0E284D)]">
                          {appName}
                        </p>

                        {onAppLayerSelectionChange && (
                          <div className="flex flex-wrap items-center gap-1.5">
                            <button
                              type="button"
                              onClick={() => applyAppPreset(appId, 'full')}
                              className={cn(
                                'px-2 py-0.5 rounded-lg text-[11px] font-bold border transition-colors',
                                isFullPreset
                                  ? 'border-[var(--color-primary,#00A0FF)] bg-[#00A0FF]/15 text-[var(--color-primary,#00A0FF)]'
                                  : 'border-[var(--surface-border,#DDE7F3)] text-[var(--color-muted,#475E7A)] hover:border-[#00A0FF]/40'
                              )}
                            >
                              {txt.presetFull}
                            </button>
                            <button
                              type="button"
                              onClick={() => applyAppPreset(appId, 'memory_only')}
                              className={cn(
                                'px-2 py-0.5 rounded-lg text-[11px] font-bold border transition-colors',
                                isMemoryPreset
                                  ? 'border-[var(--color-primary,#00A0FF)] bg-[#00A0FF]/15 text-[var(--color-primary,#00A0FF)]'
                                  : 'border-[var(--surface-border,#DDE7F3)] text-[var(--color-muted,#475E7A)] hover:border-[#00A0FF]/40'
                              )}
                            >
                              {txt.presetMemoryOnly}
                            </button>
                            <button
                              type="button"
                              onClick={() => applyAppPreset(appId, 'runtime_only')}
                              className={cn(
                                'px-2 py-0.5 rounded-lg text-[11px] font-bold border transition-colors',
                                isRuntimePreset
                                  ? 'border-[var(--color-primary,#00A0FF)] bg-[#00A0FF]/15 text-[var(--color-primary,#00A0FF)]'
                                  : 'border-[var(--surface-border,#DDE7F3)] text-[var(--color-muted,#475E7A)] hover:border-[#00A0FF]/40'
                              )}
                            >
                              {txt.presetRuntimeOnly}
                            </button>
                          </div>
                        )}
                      </div>

                      {onAppLayerSelectionChange && (
                        <div className="flex flex-wrap items-center gap-3 rounded-lg border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/60 dark:bg-slate-900/40 px-2.5 py-1.5">
                          <label className="inline-flex items-center gap-1.5 text-xs font-semibold text-[var(--color-title,#0E284D)] cursor-pointer select-none">
                            <input
                              type="checkbox"
                              checked={appSel.includeRuntime}
                              onChange={(e) =>
                                onAppLayerSelectionChange(appId, {
                                  ...appSel,
                                  includeRuntime: e.target.checked,
                                  includeShortcuts: e.target.checked,
                                })
                              }
                              className="w-3.5 h-3.5 accent-[#00A0FF]"
                            />
                            <span>{txt.appRuntimeToggle}</span>
                            {bytesInfo.runtime > 0 && (
                              <span className="text-[10px] text-[var(--color-muted,#475E7A)] tabular-nums">
                                (<BidiBytes bytes={bytesInfo.runtime} lang={language} />)
                              </span>
                            )}
                          </label>
                          <label className="inline-flex items-center gap-1.5 text-xs font-semibold text-[var(--color-title,#0E284D)] cursor-pointer select-none">
                            <input
                              type="checkbox"
                              checked={appSel.includeCache}
                              onChange={(e) =>
                                onAppLayerSelectionChange(appId, {
                                  ...appSel,
                                  includeCache: e.target.checked,
                                })
                              }
                              className="w-3.5 h-3.5 accent-[#00A0FF]"
                            />
                            <span>{txt.appCacheToggle}</span>
                            {bytesInfo.cache > 0 && (
                              <span className="text-[10px] text-[var(--color-muted,#475E7A)] tabular-nums">
                                (<BidiBytes bytes={bytesInfo.cache} lang={language} />)
                              </span>
                            )}
                          </label>
                        </div>
                      )}

                      {subBlocks.length === 0 ? (
                        <p className="text-[11px] text-[var(--color-muted,#475E7A)] italic">
                          {txt.noMemorySubkeys}
                        </p>
                      ) : (
                        <div className="flex flex-wrap gap-2">
                          {subBlocks.map((blk) => {
                            const sub = blk.subkey || blk.key;
                            const isChecked = activeSubkeys.includes(sub);
                            return (
                              <button
                                key={blk.key}
                                type="button"
                                onClick={() => onToggleMemorySubkey(appId, sub)}
                                className={cn(
                                  'inline-flex items-center gap-1.5 px-2.5 py-1 rounded-lg border text-xs font-semibold transition-colors',
                                  isChecked
                                    ? 'border-[var(--color-primary,#00A0FF)] bg-[#00A0FF]/12 text-[var(--color-primary,#00A0FF)]'
                                    : 'border-[var(--surface-border,#DDE7F3)] text-[var(--color-muted,#475E7A)]'
                                )}
                              >
                                <span
                                  className={cn(
                                    'w-3.5 h-3.5 rounded flex items-center justify-center border',
                                    isChecked
                                      ? 'bg-[var(--color-primary,#00A0FF)] border-[var(--color-primary,#00A0FF)] text-white'
                                      : 'border-slate-400'
                                  )}
                                >
                                  {isChecked && <Check className="w-2.5 h-2.5" />}
                                </span>
                                <span>{sub}</span>
                                <span className="opacity-70 tabular-nums">
                                  (<BidiBytes bytes={blk.uncompressedSize} lang={language} />)
                                </span>
                              </button>
                            );
                          })}
                        </div>
                      )}
                    </div>
                  );
                })}
              </div>
            )}
          </div>
        </Card>
      )}
    </div>
  );
};
