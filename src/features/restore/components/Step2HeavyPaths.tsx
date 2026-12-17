import React, { useMemo } from 'react';
import { open as openDialog } from '@tauri-apps/plugin-dialog';
import {
  ArrowLeftRight,
  Database,
  FolderOpen,
  HardDrive,
  Link2,
  RotateCcw,
  Sparkles,
  Terminal,
} from 'lucide-react';
import { Badge, Button, Card, Input, PlainTechHint, Switch, cn } from '@/shared/ui';
import type { SupportedLanguage } from '@/core/store/useUIStore';
import type {
  AppLayerSelection,
  DriveInfo,
  HeavyDirInfo,
  MemorySubItem,
  PackageInspection,
  RelocationSafety,
  RestoreMode,
} from '@/types/clonebox';
import { BidiBytes } from '@/shared/utils/format';
import {
  computeRemappedEnvValue,
  extractDriveLetter,
  getTokenFriendlyBadges,
  restoreTexts,
} from '../restoreI18n';
import { getTranslations } from '@/core/i18n/translations';

interface Step2HeavyPathsProps {
  language: SupportedLanguage;
  inspection: PackageInspection;
  drives: DriveInfo[];
  selectedAppIds: string[];
  mode?: RestoreMode;
  includeRuntime?: boolean;
  includeCache?: boolean;
  selectedMemorySubkeys?: Record<string, string[]>;
  appLayerSelections?: Record<string, AppLayerSelection>;
  heavyDirOverrides: Record<string, string>;
  installRootOverrides: Record<string, string>;
  memoryDirOverrides?: Record<string, string>;
  updateEnv: boolean;
  rebuildShortcuts: boolean;
  linkRelocatedPaths?: boolean;
  onHeavyDirOverrideChange: (dirId: string, nextPath: string) => void;
  onInstallRootOverrideChange: (appId: string, nextPath: string) => void;
  onMemoryDirOverrideChange?: (memKey: string, nextPath: string) => void;
  onUpdateEnvChange: (val: boolean) => void;
  onRebuildShortcutsChange: (val: boolean) => void;
  onLinkRelocatedPathsChange?: (val: boolean) => void;
  onApplyQuickRelocate?: (baseFolder: string) => void;
  onResetAllRelocations?: () => void;
}

const SAFETY_ORDER: RelocationSafety[] = ['relocatable', 'relocatable_with_remap', 'pinned'];

export const Step2HeavyPaths: React.FC<Step2HeavyPathsProps> = ({
  language,
  inspection,
  drives,
  selectedAppIds,
  mode,
  includeRuntime = true,
  includeCache = true,
  selectedMemorySubkeys,
  appLayerSelections,
  heavyDirOverrides,
  installRootOverrides,
  memoryDirOverrides = {},
  updateEnv,
  rebuildShortcuts,
  linkRelocatedPaths = true,
  onHeavyDirOverrideChange,
  onInstallRootOverrideChange,
  onMemoryDirOverrideChange,
  onUpdateEnvChange,
  onRebuildShortcutsChange,
  onLinkRelocatedPathsChange,
  onApplyQuickRelocate,
  onResetAllRelocations,
}) => {
  const txt = restoreTexts[language].step2;
  const common = getTranslations(language).common;
  const manifest = inspection.manifest;
  const [quickBaseEdited, setQuickBaseEdited] = React.useState(false);
  const [quickBaseInput, setQuickBaseInput] = React.useState<string>(() => {
    const nonC = drives.find((d) => !d.letter.toUpperCase().startsWith('C'));
    if (nonC) {
      const drv = nonC.letter.replace(/\\+$/, '');
      return `${drv}\\CloneBoxApps`;
    }
    return 'D:\\CloneBoxApps';
  });

  React.useEffect(() => {
    if (quickBaseEdited || drives.length === 0) return;
    const nonC = drives.find((d) => !d.letter.toUpperCase().startsWith('C'));
    if (nonC) {
      const drv = nonC.letter.replace(/\\+$/, '');
      setQuickBaseInput(`${drv}\\CloneBoxApps`);
    }
  }, [drives, quickBaseEdited]);

  const drivesByLetter = useMemo(() => {
    const map = new Map<string, DriveInfo>();
    for (const d of drives) {
      const normalized = d.letter.toUpperCase().endsWith('\\')
        ? d.letter.toUpperCase()
        : `${d.letter.toUpperCase()}\\`;
      map.set(normalized, d);
    }
    return map;
  }, [drives]);

  const filteredHeavyDirs = useMemo(() => {
    const allDirs = manifest?.heavyDirs ?? [];
    if (!mode || mode === 'full' || mode === 'cache_merge') return allDirs;
    if (mode === 'memory_only') return [];

    const selectedSet = new Set(selectedAppIds);
    const cacheBlocks = inspection.blocks.filter((b) => b.layer === 'cache');
    const anyCacheSelected = selectedAppIds.some(
      (id) => appLayerSelections?.[id]?.includeCache ?? includeCache
    );
    if (!anyCacheSelected) return [];

    return allDirs.filter((dir) => {
      const matchingBlocks = cacheBlocks.filter(
        (b) => b.subkey === dir.id || b.key.includes(dir.id)
      );
      if (matchingBlocks.length === 0) return true;
      return matchingBlocks.some(
        (b) =>
          selectedSet.has(b.appId) &&
          (appLayerSelections?.[b.appId]?.includeCache ?? includeCache)
      );
    });
  }, [manifest?.heavyDirs, mode, selectedAppIds, inspection.blocks, appLayerSelections, includeCache]);

  const groupedHeavyDirs = useMemo(() => {
    const groups: Record<RelocationSafety, HeavyDirInfo[]> = {
      relocatable: [],
      relocatable_with_remap: [],
      pinned: [],
    };
    for (const dir of filteredHeavyDirs) {
      groups[dir.safety].push(dir);
    }
    return groups;
  }, [filteredHeavyDirs]);

  const envPreviewRows = useMemo(() => {
    if (!manifest) return [];
    const baseRows = manifest.envVars.map((env) => {
      const { remapped, changed } = computeRemappedEnvValue(
        env,
        manifest.heavyDirs,
        heavyDirOverrides,
        installRootOverrides
      );
      return { env, remapped, changed, synthesized: false };
    });

    const existingUpper = new Set(manifest.envVars.map((e) => e.name.toUpperCase()));
    for (const dir of manifest.heavyDirs) {
      if (!dir.envVarName || !dir.envVarName.trim()) continue;
      const override = heavyDirOverrides[dir.id]?.trim();
      if (!override) continue;
      if (existingUpper.has(dir.envVarName.toUpperCase())) continue;
      existingUpper.add(dir.envVarName.toUpperCase());
      baseRows.push({
        env: {
          scope: 'user',
          name: dir.envVarName,
          value: dir.path,
          isPathList: false,
          matchedTokens: [],
        },
        remapped: override,
        changed: override !== dir.path,
        synthesized: true,
      });
    }

    return baseRows;
  }, [manifest, heavyDirOverrides, installRootOverrides]);

  const memorySubdirRows = useMemo(() => {
    if (!manifest) return [];
    const rows: Array<{
      key: string;
      appId: string;
      appName: string;
      item: MemorySubItem;
    }> = [];
    for (const app of manifest.apps) {
      if (!selectedAppIds.includes(app.id)) continue;
      const allowedSubkeys =
        mode === 'custom' && selectedMemorySubkeys && app.id in selectedMemorySubkeys
          ? new Set(selectedMemorySubkeys[app.id])
          : null;
      const memList = app.memoryPaths ?? [];
      if (memList.length > 0) {
        for (const item of memList) {
          if (allowedSubkeys && !allowedSubkeys.has(item.subkey)) continue;
          rows.push({
            key: `${app.id}.${item.subkey}`,
            appId: app.id,
            appName: app.name,
            item,
          });
        }
      } else {
        // Fallback for legacy packages without app.memoryPaths metadata
        const memBlocks = inspection.blocks.filter(
          (b) => b.appId === app.id && b.layer === 'memory' && b.subkey
        );
        for (const blk of memBlocks) {
          if (allowedSubkeys && !allowedSubkeys.has(blk.subkey!)) continue;
          rows.push({
            key: `${app.id}.${blk.subkey}`,
            appId: app.id,
            appName: app.name,
            item: {
              subkey: blk.subkey!,
              label: blk.subkey!,
              path: '',
              sizeBytes: blk.uncompressedSize,
              selectedByDefault: true,
            },
          });
        }
      }
    }
    return rows;
  }, [manifest, selectedAppIds, inspection.blocks, mode, selectedMemorySubkeys]);

  const browseDirectory = async (currentPath: string, onPick: (picked: string) => void) => {
    try {
      const selected = await openDialog({
        directory: true,
        multiple: false,
        defaultPath: currentPath || undefined,
      });
      if (typeof selected === 'string' && selected.trim()) {
        onPick(selected);
      }
    } catch {
      // Fallback: user can still type path directly in the Input field
    }
  };

  const selectedApps = useMemo(
    () => (manifest?.apps ?? []).filter((a) => selectedAppIds.includes(a.id)),
    [manifest?.apps, selectedAppIds]
  );

  const runtimeApps = useMemo(() => {
    if (!mode || mode === 'full') return selectedApps;
    if (mode === 'memory_only' || mode === 'cache_merge') return [];
    return selectedApps.filter(
      (a) => appLayerSelections?.[a.id]?.includeRuntime ?? includeRuntime
    );
  }, [selectedApps, mode, appLayerSelections, includeRuntime]);

  if (!manifest) return null;

  return (
    <div className="space-y-5">
      {/* Header & Available Drives Strip */}
      <Card className="space-y-3">
        <div>
          <h2 className="text-sm font-extrabold text-[var(--color-title,#0E284D)]">{txt.title}</h2>
          <p className="text-xs text-[var(--color-muted,#475E7A)] mt-1">{txt.subtitle}</p>
        </div>

        <PlainTechHint
          isRtl={language === 'ar'}
          plain={
            language === 'ar'
              ? 'إذا كان قرص C ممتلئاً، اختر هنا أي قرص أكبر (مثل D أو E) لحفظ المجلدات الثقيلة فيه؛ الإشارة الخضراء تعني حرية نقل كاملة، والصفراء تعني أن CloneBox سيُحدث العناوين تلقائياً، والحمراء يُفضّل إبقاؤها كما هي.'
              : 'If drive C: is short on space, pick a roomier drive (e.g. D: or E:) for bulky folders. Green means zero risk, Yellow auto-updates system addresses, and Red should usually stay in place.'
          }
          tech="RelocationSafety taxonomy: Relocatable (green, free override), RelocatableWithRemap (yellow, updates HKCU/User ENV variables such as PUB_CACHE / GRADLE_USER_HOME / ANDROID_HOME), Pinned (red, system/hardcoded paths kept unless overridden)."
        />

        {drives.length > 0 && (
          <div className="space-y-2 pt-2 border-t border-[var(--surface-border,#DDE7F3)]">
            <span className="text-xs font-bold text-[var(--color-title,#0E284D)] flex items-center gap-1.5">
              <HardDrive className="w-3.5 h-3.5 text-[var(--color-primary,#00A0FF)]" />
              {txt.drivesFreeTitle}
            </span>
            <div className="grid grid-cols-2 sm:grid-cols-3 lg:grid-cols-4 gap-2">
              {drives.map((d) => {
                const usedPercent =
                  d.totalBytes > 0
                    ? Math.round(((d.totalBytes - d.freeBytes) / d.totalBytes) * 100)
                    : 0;
                return (
                  <div
                    key={d.letter}
                    className="p-2.5 rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/70 dark:bg-slate-900/50 space-y-1.5 min-w-0"
                  >
                    <div className="flex items-center justify-between gap-1 text-xs">
                      <span className="font-extrabold truncate" dir="ltr">
                        {d.letter} {d.label ? `(${d.label})` : ''}
                      </span>
                      <Badge variant={d.freeBytes < 5 * 1024 ** 3 ? 'warning' : 'success'}>
                        <BidiBytes bytes={d.freeBytes} lang={language} /> {txt.freeLabel}
                      </Badge>
                    </div>
                    <div className="h-1.5 rounded-full bg-slate-200 dark:bg-slate-800 overflow-hidden">
                      <div
                        className={cn(
                          'h-full rounded-full',
                          usedPercent > 90 ? 'bg-rose-500' : 'bg-[var(--color-primary,#00A0FF)]'
                        )}
                        style={{ width: `${Math.min(100, Math.max(2, usedPercent))}%` }}
                      />
                    </div>
                  </div>
                );
              })}
            </div>
          </div>
        )}
        {onApplyQuickRelocate && (
          <div className="space-y-2.5 pt-3 border-t border-[var(--surface-border,#DDE7F3)]">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div>
                <h3 className="text-xs font-extrabold text-[var(--color-title,#0E284D)] flex items-center gap-1.5">
                  <Sparkles className="w-3.5 h-3.5 text-[var(--color-primary,#00A0FF)]" />
                  {txt.quickRelocateTitle}
                </h3>
                <p className="text-[11px] text-[var(--color-muted,#475E7A)] mt-0.5">
                  {txt.quickRelocateDesc}
                </p>
              </div>
              {onResetAllRelocations && (
                <Button size="sm" variant="ghost" onClick={onResetAllRelocations}>
                  <RotateCcw className="w-3.5 h-3.5" />
                  {txt.quickRelocateReset}
                </Button>
              )}
            </div>
            {drives.length > 0 && (
              <div className="flex flex-wrap items-center gap-1.5">
                {drives.map((d) => {
                  const cleanDrv = d.letter.replace(/\\+$/, '');
                  const suggested = `${cleanDrv}\\CloneBoxApps`;
                  return (
                    <Button
                      key={d.letter}
                      size="sm"
                      variant={
                        quickBaseInput.toUpperCase().startsWith(cleanDrv.toUpperCase())
                          ? 'primary'
                          : 'outline'
                      }
                      onClick={() => {
                        setQuickBaseEdited(true);
                        setQuickBaseInput(suggested);
                        onApplyQuickRelocate(suggested);
                      }}
                    >
                      <span dir="ltr">{cleanDrv}\</span>
                      <span className="opacity-80">
                        (<BidiBytes bytes={d.freeBytes} lang={language} />)
                      </span>
                    </Button>
                  );
                })}
              </div>
            )}
            <div className="flex flex-col sm:flex-row items-stretch sm:items-center gap-2">
              <div className="flex-1 min-w-0">
                <Input
                  value={quickBaseInput}
                  onChange={(e) => {
                    setQuickBaseEdited(true);
                    setQuickBaseInput(e.target.value);
                  }}
                  placeholder={txt.quickRelocatePlaceholder}
                  dir="ltr"
                  className="font-mono text-xs h-9"
                />
              </div>
              <div className="flex items-center gap-1.5 shrink-0">
                <Button
                  size="sm"
                  variant="secondary"
                  onClick={() =>
                    void browseDirectory(quickBaseInput, (picked) => {
                      setQuickBaseEdited(true);
                      setQuickBaseInput(picked);
                      onApplyQuickRelocate(picked);
                    })
                  }
                >
                  <FolderOpen className="w-3.5 h-3.5" />
                  {common.browse}
                </Button>
                <Button
                  size="sm"
                  variant="primary"
                  disabled={!quickBaseInput.trim()}
                  onClick={() => onApplyQuickRelocate(quickBaseInput.trim())}
                >
                  {txt.quickRelocateApply}
                </Button>
              </div>
            </div>
          </div>
        )}
      </Card>

      {/* Heavy Directories Grouped by Safety */}
      <Card className="space-y-4">
        <h3 className="text-sm font-extrabold text-[var(--color-title,#0E284D)]">
          {txt.heavyDirsTitle} ({filteredHeavyDirs.length})
        </h3>

        {filteredHeavyDirs.length === 0 ? (
          <p className="text-xs text-[var(--color-muted,#475E7A)]">{txt.noHeavyDirs}</p>
        ) : (
          <div className="space-y-4">
            {SAFETY_ORDER.map((safety) => {
              const items = groupedHeavyDirs[safety];
              if (items.length === 0) return null;
              const groupCopy = txt.safetyGroups[safety];
              const isPinned = safety === 'pinned';

              return (
                <div key={safety} className="space-y-2.5">
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <Badge
                      variant={
                        safety === 'relocatable'
                          ? 'success'
                          : safety === 'relocatable_with_remap'
                            ? 'warning'
                            : 'danger'
                      }
                    >
                      {groupCopy.badge}
                    </Badge>
                    <span className="text-[11px] text-[var(--color-muted,#475E7A)]">
                      {groupCopy.hint}
                    </span>
                  </div>

                  <div className="space-y-2.5">
                    {items.map((dir) => {
                      const overrideVal = heavyDirOverrides[dir.id] ?? '';
                      const effectivePath = overrideVal.trim() || dir.path;
                      const driveKey = extractDriveLetter(effectivePath);
                      const matchedDrive = driveKey ? drivesByLetter.get(driveKey) : undefined;
                      const hasEnoughSpace = matchedDrive
                        ? matchedDrive.freeBytes >= dir.sizeBytes
                        : true;

                      return (
                        <div
                          key={dir.id}
                          className="p-3.5 rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/50 dark:bg-slate-900/40 space-y-2.5"
                        >
                          <div className="flex flex-wrap items-center justify-between gap-2">
                            <div className="flex flex-wrap items-center gap-2 min-w-0">
                              <span className="text-xs font-extrabold text-[var(--color-title,#0E284D)]">
                                {dir.label}
                              </span>
                              {dir.envVarName && (
                                <Badge variant="primary" className="font-mono text-[10px]">
                                  {dir.envVarName}
                                </Badge>
                              )}
                            </div>
                            <div className="flex items-center gap-2">
                              <Badge variant="neutral">
                                <BidiBytes bytes={dir.sizeBytes} lang={language} />
                              </Badge>
                              {matchedDrive && (
                                <Badge variant={hasEnoughSpace ? 'success' : 'danger'}>
                                  <span dir="ltr">{driveKey}</span>{' '}
                                  <BidiBytes bytes={matchedDrive.freeBytes} lang={language} />{' '}
                                  {txt.freeLabel}
                                </Badge>
                              )}
                            </div>
                          </div>

                          <div className="text-[11px] text-[var(--color-muted,#475E7A)] flex flex-wrap items-center gap-1.5">
                            <span className="font-semibold shrink-0">{txt.originalPath}:</span>
                            <code className="font-mono break-all selectable-text" dir="ltr">
                              {dir.path}
                            </code>
                          </div>

                          {!isPinned && (
                            <div className="flex flex-col sm:flex-row items-stretch sm:items-end gap-2">
                              <div className="flex-1 min-w-0">
                                <Input
                                  label={txt.targetPath}
                                  value={overrideVal}
                                  placeholder={dir.path}
                                  dir="ltr"
                                  className="font-mono text-xs h-9"
                                  onChange={(e) =>
                                    onHeavyDirOverrideChange(dir.id, e.target.value)
                                  }
                                />
                              </div>
                              <div className="flex items-center gap-1.5 shrink-0">
                                <Button
                                  size="sm"
                                  variant="secondary"
                                  onClick={() =>
                                    void browseDirectory(effectivePath, (picked) =>
                                      onHeavyDirOverrideChange(dir.id, picked)
                                    )
                                  }
                                >
                                  <FolderOpen className="w-3.5 h-3.5" />
                                  {common.browse}
                                </Button>
                                {overrideVal && (
                                  <Button
                                    size="sm"
                                    variant="ghost"
                                    onClick={() => onHeavyDirOverrideChange(dir.id, '')}
                                    title={txt.resetPath}
                                  >
                                    <RotateCcw className="w-3.5 h-3.5" />
                                  </Button>
                                )}
                              </div>
                            </div>
                          )}
                        </div>
                      );
                    })}
                  </div>
                </div>
              );
            })}
          </div>
        )}
      </Card>

      {/* Install Root Overrides per App */}
      {runtimeApps.length > 0 && (
        <Card className="space-y-3">
          <h3 className="text-sm font-extrabold text-[var(--color-title,#0E284D)]">
            {txt.installRootsTitle}
          </h3>
          <div className="space-y-2.5">
            {runtimeApps.map((app) => {
              const val = installRootOverrides[app.id] ?? '';
              const driveKey = val ? extractDriveLetter(val) : '';
              const matchedDrive = driveKey ? drivesByLetter.get(driveKey) : undefined;
              return (
                <div
                  key={app.id}
                  className="p-3 rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/40 dark:bg-slate-900/40 space-y-2"
                >
                  <div className="flex items-center justify-between gap-2">
                    <div className="min-w-0">
                      <span className="text-xs font-bold truncate block">{app.name}</span>
                      {app.originalInstallLocation && (
                        <code
                          dir="ltr"
                          className="text-[10px] font-mono text-[var(--color-muted,#475E7A)] truncate block"
                        >
                          {app.originalInstallLocation}
                        </code>
                      )}
                    </div>
                    {matchedDrive && (
                      <Badge variant="success">
                        <span dir="ltr">{driveKey}</span>{' '}
                        <BidiBytes bytes={matchedDrive.freeBytes} lang={language} /> {txt.freeLabel}
                      </Badge>
                    )}
                  </div>
                  <div className="flex flex-col sm:flex-row items-stretch sm:items-center gap-2">
                    <div className="flex-1 min-w-0">
                      <Input
                        value={val}
                        placeholder={txt.installRootPlaceholder}
                        dir="ltr"
                        className="font-mono text-xs h-9"
                        onChange={(e) => onInstallRootOverrideChange(app.id, e.target.value)}
                      />
                    </div>
                    <div className="flex items-center gap-1.5 shrink-0">
                      <Button
                        size="sm"
                        variant="secondary"
                        onClick={() =>
                          void browseDirectory(val, (picked) =>
                            onInstallRootOverrideChange(app.id, picked)
                          )
                        }
                      >
                        <FolderOpen className="w-3.5 h-3.5" />
                        {common.browse}
                      </Button>
                      {val && (
                        <Button
                          size="sm"
                          variant="ghost"
                          onClick={() => onInstallRootOverrideChange(app.id, '')}
                        >
                          <RotateCcw className="w-3.5 h-3.5" />
                        </Button>
                      )}
                    </div>
                  </div>
                </div>
              );
            })}
          </div>
      </Card>
      )}

      {/* Per-App Memory & Settings Directory Overrides */}
      {onMemoryDirOverrideChange && (
        <Card className="space-y-3">
          <div className="flex items-center gap-2">
            <Database className="w-4 h-4 text-[var(--color-primary,#00A0FF)]" />
            <h3 className="text-sm font-extrabold text-[var(--color-title,#0E284D)]">
              {txt.memoryDirsTitle}
            </h3>
          </div>
          {memorySubdirRows.length === 0 ? (
            <p className="text-xs text-[var(--color-muted,#475E7A)]">{txt.noMemoryDirs}</p>
          ) : (
            <div className="space-y-2.5">
              {memorySubdirRows.map(({ key, appName, item }) => {
                const val = memoryDirOverrides[key] ?? '';
                const driveKey = val ? extractDriveLetter(val) : '';
                const matchedDrive = driveKey ? drivesByLetter.get(driveKey) : undefined;
                const tokenBadges = getTokenFriendlyBadges(item.path, language);
                return (
                  <div
                    key={key}
                    className="p-3 rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/40 dark:bg-slate-900/40 space-y-2"
                  >
                    <div className="flex flex-wrap items-center justify-between gap-2">
                      <div className="flex flex-wrap items-center gap-1.5 min-w-0">
                        <span className="text-xs font-bold truncate">{appName}</span>
                        <Badge variant="neutral" className="text-[10px]">
                          {item.label} ({item.subkey})
                        </Badge>
                        {tokenBadges.map((lbl) => (
                          <Badge key={lbl} variant="primary" className="text-[10px]">
                            {lbl}
                          </Badge>
                        ))}
                      </div>
                      <div className="flex items-center gap-1.5">
                        {item.sizeBytes > 0 && (
                          <Badge variant="neutral">
                            <BidiBytes bytes={item.sizeBytes} lang={language} />
                          </Badge>
                        )}
                        {matchedDrive && (
                          <Badge variant="success">
                            <span dir="ltr">{driveKey}</span>{' '}
                            <BidiBytes bytes={matchedDrive.freeBytes} lang={language} />{' '}
                            {txt.freeLabel}
                          </Badge>
                        )}
                      </div>
                    </div>
                    {item.path && (
                      <div className="text-[10px] text-[var(--color-muted,#475E7A)] flex flex-wrap items-center gap-1.5">
                        <span className="font-semibold shrink-0">{txt.originalPath}:</span>
                        <code className="font-mono break-all" dir="ltr">
                          {item.path}
                        </code>
                      </div>
                    )}
                    <div className="flex flex-col sm:flex-row items-stretch sm:items-center gap-2">
                      <div className="flex-1 min-w-0">
                        <Input
                          value={val}
                          placeholder={item.path || txt.memoryDirPlaceholder}
                          dir="ltr"
                          className="font-mono text-xs h-9"
                          onChange={(e) => onMemoryDirOverrideChange(key, e.target.value)}
                        />
                      </div>
                      <div className="flex items-center gap-1.5 shrink-0">
                        <Button
                          size="sm"
                          variant="secondary"
                          onClick={() =>
                            void browseDirectory(val || item.path, (picked) =>
                              onMemoryDirOverrideChange(key, picked)
                            )
                          }
                        >
                          <FolderOpen className="w-3.5 h-3.5" />
                          {common.browse}
                        </Button>
                        {val && (
                          <Button
                            size="sm"
                            variant="ghost"
                            onClick={() => onMemoryDirOverrideChange(key, '')}
                            title={txt.resetPath}
                          >
                            <RotateCcw className="w-3.5 h-3.5" />
                          </Button>
                        )}
                      </div>
                    </div>
                  </div>
                );
              })}
            </div>
          )}
        </Card>
      )}

      {/* Live ENV Preview + Integration Switches */}
      <Card className="space-y-4">
        <div className="flex items-center justify-between gap-2">
          <h3 className="text-sm font-extrabold text-[var(--color-title,#0E284D)] flex items-center gap-2">
            <Terminal className="w-4 h-4 text-[var(--color-primary,#00A0FF)]" />
            {txt.envPreviewTitle}
          </h3>
          {envPreviewRows.some((r) => r.changed) && (
            <Badge variant="primary">
              <ArrowLeftRight className="w-3 h-3" />
              {envPreviewRows.filter((r) => r.changed).length} {txt.envUpdated}
            </Badge>
          )}
        </div>

        {envPreviewRows.length === 0 ? (
          <p className="text-xs text-[var(--color-muted,#475E7A)]">{txt.noEnvVars}</p>
        ) : (
          <div className="space-y-2 max-h-64 overflow-y-auto pe-1">
            {envPreviewRows.map(({ env, remapped, changed, synthesized }, idx) => (
              <div
                key={`${env.scope}-${env.name}-${idx}`}
                className={cn(
                  'p-3 rounded-xl border text-xs space-y-1.5',
                  changed
                    ? 'border-[var(--color-primary,#00A0FF)]/50 bg-[#00A0FF]/[0.06]'
                    : 'border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/40 dark:bg-slate-900/40'
                )}
              >
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div className="flex items-center gap-2 min-w-0">
                    <Badge variant="neutral" className="text-[10px] uppercase">
                      {env.scope}
                    </Badge>
                    <code className="font-mono font-bold text-[var(--color-title,#0E284D)] truncate">
                      {env.name}
                    </code>
                  </div>
                  <Badge variant={synthesized ? 'success' : changed ? 'primary' : 'neutral'}>
                    {synthesized
                      ? txt.envSynthesized
                      : changed
                        ? txt.envUpdated
                        : txt.envUnchanged}
                  </Badge>
                </div>
                <div className="grid grid-cols-1 md:grid-cols-2 gap-2 pt-1">
                  <div className="min-w-0">
                    <span className="text-[10px] text-[var(--color-muted,#475E7A)] block">
                      {txt.envOriginal}
                    </span>
                    <code
                      className="block font-mono text-[11px] break-all opacity-80 selectable-text"
                      dir="ltr"
                    >
                      {env.value}
                    </code>
                  </div>
                  <div className="min-w-0">
                    <span className="text-[10px] text-[var(--color-muted,#475E7A)] block">
                      {txt.envRemapped}
                    </span>
                    <code
                      className={cn(
                        'block font-mono text-[11px] break-all selectable-text',
                        changed
                          ? 'text-[var(--color-primary,#00A0FF)] font-semibold'
                          : 'opacity-80'
                      )}
                      dir="ltr"
                    >
                      {remapped}
                    </code>
                  </div>
                </div>
              </div>
            ))}
          </div>
        )}

        <div className="grid grid-cols-1 md:grid-cols-3 gap-3 pt-3 border-t border-[var(--surface-border,#DDE7F3)]">
          {onLinkRelocatedPathsChange && (
            <div className="p-3 rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/40 dark:bg-slate-900/40">
              <div className="flex items-start gap-2">
                <Link2 className="w-4 h-4 text-[var(--color-primary,#00A0FF)] shrink-0 mt-0.5" />
                <Switch
                  checked={linkRelocatedPaths}
                  onChange={onLinkRelocatedPathsChange}
                  label={txt.linkRelocated}
                  description={txt.linkRelocatedDesc}
                />
              </div>
            </div>
          )}
          <div className="p-3 rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/40 dark:bg-slate-900/40">
            <Switch
              checked={updateEnv}
              onChange={onUpdateEnvChange}
              label={txt.updateEnv}
              description={txt.updateEnvDesc}
            />
          </div>
          <div className="p-3 rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/40 dark:bg-slate-900/40">
            <Switch
              checked={rebuildShortcuts}
              onChange={onRebuildShortcutsChange}
              label={txt.rebuildShortcuts}
              description={txt.rebuildShortcutsDesc}
            />
          </div>
        </div>
      </Card>
    </div>
  );
};
