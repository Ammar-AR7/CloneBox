import React, { useMemo } from 'react';
import { open as openDialog } from '@tauri-apps/plugin-dialog';
import {
  ArrowLeftRight,
  FolderOpen,
  HardDrive,
  RotateCcw,
  Terminal,
} from 'lucide-react';
import { Badge, Button, Card, Input, PlainTechHint, Switch, cn } from '@/shared/ui';
import type { SupportedLanguage } from '@/core/store/useUIStore';
import type {
  DriveInfo,
  HeavyDirInfo,
  PackageInspection,
  RelocationSafety,
} from '@/types/clonebox';
import {
  computeRemappedEnvValue,
  extractDriveLetter,
  formatBytes,
  restoreTexts,
} from '../restoreI18n';
import { getTranslations } from '@/core/i18n/translations';

interface Step2HeavyPathsProps {
  language: SupportedLanguage;
  inspection: PackageInspection;
  drives: DriveInfo[];
  selectedAppIds: string[];
  heavyDirOverrides: Record<string, string>;
  installRootOverrides: Record<string, string>;
  updateEnv: boolean;
  rebuildShortcuts: boolean;
  onHeavyDirOverrideChange: (dirId: string, nextPath: string) => void;
  onInstallRootOverrideChange: (appId: string, nextPath: string) => void;
  onUpdateEnvChange: (val: boolean) => void;
  onRebuildShortcutsChange: (val: boolean) => void;
}

const SAFETY_ORDER: RelocationSafety[] = ['relocatable', 'relocatable_with_remap', 'pinned'];

export const Step2HeavyPaths: React.FC<Step2HeavyPathsProps> = ({
  language,
  inspection,
  drives,
  selectedAppIds,
  heavyDirOverrides,
  installRootOverrides,
  updateEnv,
  rebuildShortcuts,
  onHeavyDirOverrideChange,
  onInstallRootOverrideChange,
  onUpdateEnvChange,
  onRebuildShortcutsChange,
}) => {
  const txt = restoreTexts[language].step2;
  const common = getTranslations(language).common;
  const manifest = inspection.manifest;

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

  const groupedHeavyDirs = useMemo(() => {
    const groups: Record<RelocationSafety, HeavyDirInfo[]> = {
      relocatable: [],
      relocatable_with_remap: [],
      pinned: [],
    };
    for (const dir of manifest?.heavyDirs ?? []) {
      groups[dir.safety].push(dir);
    }
    return groups;
  }, [manifest?.heavyDirs]);

  const envPreviewRows = useMemo(() => {
    if (!manifest) return [];
    return manifest.envVars.map((env) => {
      const { remapped, changed } = computeRemappedEnvValue(
        env,
        manifest.heavyDirs,
        heavyDirOverrides,
        installRootOverrides
      );
      return { env, remapped, changed };
    });
  }, [manifest, heavyDirOverrides, installRootOverrides]);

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

  if (!manifest) return null;

  const selectedApps = manifest.apps.filter((a) => selectedAppIds.includes(a.id));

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
                        {formatBytes(d.freeBytes)} {txt.freeLabel}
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
      </Card>

      {/* Heavy Directories Grouped by Safety */}
      <Card className="space-y-4">
        <h3 className="text-sm font-extrabold text-[var(--color-title,#0E284D)]">
          {txt.heavyDirsTitle} ({manifest.heavyDirs.length})
        </h3>

        {manifest.heavyDirs.length === 0 ? (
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
                              <Badge variant="neutral">{formatBytes(dir.sizeBytes)}</Badge>
                              {matchedDrive && (
                                <Badge variant={hasEnoughSpace ? 'success' : 'danger'}>
                                  {driveKey} {formatBytes(matchedDrive.freeBytes)} {txt.freeLabel}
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
      {selectedApps.length > 0 && (
        <Card className="space-y-3">
          <h3 className="text-sm font-extrabold text-[var(--color-title,#0E284D)]">
            {txt.installRootsTitle}
          </h3>
          <div className="space-y-2.5">
            {selectedApps.map((app) => {
              const val = installRootOverrides[app.id] ?? '';
              const driveKey = val ? extractDriveLetter(val) : '';
              const matchedDrive = driveKey ? drivesByLetter.get(driveKey) : undefined;
              return (
                <div
                  key={app.id}
                  className="p-3 rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/40 dark:bg-slate-900/40 space-y-2"
                >
                  <div className="flex items-center justify-between gap-2">
                    <span className="text-xs font-bold truncate">{app.name}</span>
                    {matchedDrive && (
                      <Badge variant="success">
                        {driveKey} {formatBytes(matchedDrive.freeBytes)} {txt.freeLabel}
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
            {envPreviewRows.map(({ env, remapped, changed }, idx) => (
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
                  <Badge variant={changed ? 'primary' : 'neutral'}>
                    {changed ? txt.envUpdated : txt.envUnchanged}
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

        <div className="grid grid-cols-1 sm:grid-cols-2 gap-3 pt-3 border-t border-[var(--surface-border,#DDE7F3)]">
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
