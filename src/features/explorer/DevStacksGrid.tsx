import React, { useState } from 'react';
import {
  AlertTriangle,
  Boxes,
  Braces,
  ChevronDown,
  ChevronUp,
  Code2,
  Container,
  Cpu,
  Database,
  FileCode2,
  FolderOpen,
  Gamepad2,
  GitBranch,
  Globe,
  HardDrive,
  Info,
  Layers,
  Link2,
  PackagePlus,
  Plus,
  RefreshCw,
  ScanSearch,
  ShieldCheck,
  Smartphone,
  Terminal,
  Trash2,
  Wrench,
} from 'lucide-react';
import { Badge, Button, Card, EmptyState } from '@/shared/ui';
import { useUIStore } from '@/core/store/useUIStore';
import {
  getPortabilityContainerClasses,
  getPortabilityCopyBundle,
  getPortabilityVerdictMeta,
  localizePortabilityWarnings,
  resolvePortabilityTone,
} from '@/core/i18n/portabilityMessages';
import type { DevStack } from '@/types/clonebox';
import type { InspectTarget } from './FootprintInspectorModal';
import { BidiBytes } from '@/shared/utils/format';
import { getExplorerCopy, getPortabilityFlags, getPortabilityTierMeta, getSafetyMeta } from './utils';

interface DevStacksGridProps {
  stacks: DevStack[];
  isLoading: boolean;
  isError: boolean;
  error: unknown;
  isDesktopRuntime: boolean;
  onRetry: () => void;
  onPackStack: (stack: DevStack) => void;
  onInspectStack: (target: InspectTarget) => void;
  onMoveStack: (stack: DevStack) => void;
  onOpenAddCustom: () => void;
  onRemoveCustomStack: (id: string) => void;
}

function getStackIcon(iconKey: string): React.ComponentType<{ className?: string }> {
  const key = iconKey.toLowerCase();
  if (key.includes('flutter') || key.includes('android')) return Smartphone;
  if (key.includes('node') || key.includes('vscode') || key.includes('cursor')) return Code2;
  if (key.includes('dotnet') || key.includes('visual_studio')) return Layers;
  if (key.includes('java') || key.includes('jetbrains')) return Braces;
  if (key.includes('docker')) return Container;
  if (key.includes('git')) return GitBranch;
  if (key.includes('php')) return Globe;
  if (key.includes('cpp')) return Wrench;
  if (key.includes('database') || key.includes('postgres') || key.includes('mysql') || key.includes('mongo')) return Database;
  if (key.includes('gamedev') || key.includes('unity') || key.includes('godot') || key.includes('unreal')) return Gamepad2;
  if (key.includes('python') || key.includes('rust') || key.includes('golang') || key.includes('ruby')) return Cpu;
  if (key.includes('dotfile') || key.includes('config')) return FileCode2;
  return Terminal;
}

export const DevStacksGrid: React.FC<DevStacksGridProps> = ({
  stacks,
  isLoading,
  isError,
  error,
  isDesktopRuntime,
  onRetry,
  onPackStack,
  onInspectStack,
  onMoveStack,
  onOpenAddCustom,
  onRemoveCustomStack,
}) => {
  const language = useUIStore((s) => s.language);
  const isRtl = language === 'ar';
  const copy = getExplorerCopy(language);
  const portCopy = getPortabilityCopyBundle(language);
  const [expandedTechByStackId, setExpandedTechByStackId] = useState<Record<string, boolean>>({});

  if (isLoading) {
    return (
      <Card className="p-10 flex flex-col items-center justify-center gap-3 text-center">
        <div className="w-8 h-8 rounded-full border-2 border-[#00A0FF] border-t-transparent animate-spin" />
        <p className="text-xs font-semibold text-[var(--color-muted,#475E7A)]">
          {copy.states.scanningStacks}
        </p>
      </Card>
    );
  }

  if (isError) {
    return (
      <Card className="p-6 flex flex-col items-center justify-center gap-3 text-center border-rose-500/30">
        <AlertTriangle className="w-8 h-8 text-rose-500" />
        <div className="space-y-1 max-w-md">
          <h3 className="text-sm font-bold text-[var(--color-title,#0E284D)]">
            {copy.states.scanFailed}
          </h3>
          <p className="text-xs text-[var(--color-muted,#475E7A)] break-all">
            {error instanceof Error ? error.message : String(error)}
          </p>
          {!isDesktopRuntime && (
            <p className="text-[11px] text-amber-600 dark:text-amber-400 pt-1">
              {copy.states.desktopNotice}
            </p>
          )}
        </div>
        <Button variant="outline" size="sm" onClick={onRetry}>
          <RefreshCw className="w-3.5 h-3.5" />
          <span>{copy.states.retry}</span>
        </Button>
      </Card>
    );
  }

  if (stacks.length === 0) {
    return (
      <div className="space-y-3">
        <div className="flex justify-end">
          <Button variant="primary" size="sm" onClick={onOpenAddCustom}>
            <Plus className="w-3.5 h-3.5" />
            <span>{isRtl ? 'إضافة بيئة تطوير مخصصة' : 'Add Custom Dev Stack'}</span>
          </Button>
        </div>
        <EmptyState
          icon={Boxes}
          title={copy.states.emptyStacksTitle}
          description={copy.states.emptyStacksDesc}
          action={
            <Button variant="outline" size="sm" onClick={onRetry}>
              <RefreshCw className="w-3.5 h-3.5" />
              <span>{copy.toolbar.refresh}</span>
            </Button>
          }
        />
      </div>
    );
  }

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-2 rounded-2xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--surface-card,#FFFFFF)] px-4 py-3">
        <p className="text-xs text-[var(--color-muted,#475E7A)]">
          {isRtl
            ? 'البيئات المترابطة (مثل Flutter + Android Studio + Gradle + Android SDK) تُجمع وتُنقل تلقائياً كمنظومة واحدة، ويمكنك أيضاً إضافة بيئتك الخاصة.'
            : 'Interlinked toolchains (Flutter + Android Studio + Gradle + Android SDK) bundle together automatically, or add your own custom stack.'}
        </p>
        <Button variant="primary" size="sm" onClick={onOpenAddCustom} className="shrink-0">
          <Plus className="w-3.5 h-3.5" />
          <span>{isRtl ? 'إضافة بيئة تطوير مخصصة' : 'Add Custom Dev Stack'}</span>
        </Button>
      </div>

      <div className="grid grid-cols-1 lg:grid-cols-2 gap-4">
      {stacks.map((stack) => {
        const Icon = getStackIcon(stack.iconKey || stack.recipeId);
        const totalHeavyBytes = stack.heavyDirs.reduce((acc, d) => acc + (d.sizeBytes || 0), 0);
        const tierMeta = getPortabilityTierMeta(stack.portability, language);
        const verdictMeta = getPortabilityVerdictMeta(stack.portability?.verdict, language);
        const portFlags = getPortabilityFlags(stack.portability, language);
        const localizedWarnings = localizePortabilityWarnings(stack.portability?.warnings, language);
        const tone = resolvePortabilityTone(stack.portability, tierMeta?.tier);
        const styles = getPortabilityContainerClasses(tone);
        const hasAndroidCalmDriver = localizedWarnings.some(
          (w) => w.code.toLowerCase() === 'android_emulator_driver'
        );
        const displayFlags =
          tone !== 'danger' && hasAndroidCalmDriver
            ? portFlags.filter((f) => f.key !== 'drivers')
            : portFlags;
        const isTechOpen = Boolean(expandedTechByStackId[stack.id]);

        return (
          <Card
            key={stack.id}
            hoverEffect
            className="flex flex-col justify-between gap-4 p-4 sm:p-5 min-w-0"
          >
            <div className="space-y-3 min-w-0">
              {/* Stack Header */}
              <div className="flex items-start justify-between gap-3">
                <div className="flex items-start gap-3 min-w-0">
                  <div
                    className={`w-11 h-11 rounded-xl border flex items-center justify-center shrink-0 ${
                      stack.detected
                        ? 'bg-[#00A0FF]/12 border-[#00A0FF]/30 text-[var(--color-primary,#00A0FF)]'
                        : 'bg-slate-100 dark:bg-slate-800/70 border-[var(--surface-border,#DDE7F3)] text-[var(--color-muted,#475E7A)]'
                    }`}
                  >
                    <Icon className="w-5 h-5" />
                  </div>
                  <div className="min-w-0">
                    <div className="flex flex-wrap items-center gap-1.5">
                      <h3 className="text-sm font-extrabold text-[var(--color-title,#0E284D)] truncate">
                        {stack.name}
                      </h3>
                      <Badge variant={stack.detected ? 'success' : 'neutral'}>
                        {stack.detected ? copy.stacks.detected : copy.stacks.notDetected}
                      </Badge>
                      {stack.isCustom && (
                        <Badge variant="warning">
                          {isRtl ? 'مخصصة' : 'Custom'}
                        </Badge>
                      )}
                      {stack.version && <Badge variant="primary">v{stack.version}</Badge>}
                      {stack.detected && tierMeta && (
                        <Badge variant={tierMeta.variant}>{tierMeta.label}</Badge>
                      )}
                      {stack.detected && verdictMeta && (
                        <Badge variant={verdictMeta.badgeVariant} className="text-[10px]">
                          {verdictMeta.confidenceLabel} • {verdictMeta.recommendationLabel}
                        </Badge>
                      )}
                    </div>
                    <p className="text-xs text-[var(--color-muted,#475E7A)] mt-1 leading-relaxed">
                      {stack.description}
                    </p>
                  </div>
                </div>

                {totalHeavyBytes > 0 && (
                  <Badge variant="neutral" className="shrink-0 tabular-nums">
                    <BidiBytes bytes={totalHeavyBytes} lang={language} />
                  </Badge>
                )}
              </div>

              {/* Honest Portability Verdict Details */}
              {stack.detected && stack.portability?.verdict && verdictMeta && (
                stack.portability.verdict.willWorkItems.length > 0 ||
                stack.portability.verdict.limitationsItems.length > 0
              ) && (
                <div className="rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/60 dark:bg-slate-900/45 p-3 space-y-2 text-[11px]">
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <span className="font-extrabold text-[var(--color-title,#0E284D)]">
                      {verdictMeta.verdictHeader}
                    </span>
                    <Badge variant={verdictMeta.badgeVariant} className="text-[10px]">
                      {verdictMeta.rangeLabel || verdictMeta.confidenceLabel}
                    </Badge>
                  </div>
                  <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
                    {stack.portability.verdict.willWorkItems.length > 0 && (
                      <div className="space-y-1">
                        <p className="font-bold text-emerald-700 dark:text-emerald-300">
                          {verdictMeta.willWorkTitle}
                        </p>
                        <ul className="space-y-0.5 text-[var(--color-muted,#475E7A)]">
                          {stack.portability.verdict.willWorkItems.map((item, idx) => (
                            <li key={`w-${idx}`} className="flex items-start gap-1.5">
                              <span className="text-emerald-500 shrink-0">✓</span>
                              <span>{item}</span>
                            </li>
                          ))}
                        </ul>
                      </div>
                    )}
                    {stack.portability.verdict.limitationsItems.length > 0 && (
                      <div className="space-y-1">
                        <p className="font-bold text-amber-700 dark:text-amber-300">
                          {verdictMeta.limitationsTitle}
                        </p>
                        <ul className="space-y-0.5 text-[var(--color-muted,#475E7A)]">
                          {stack.portability.verdict.limitationsItems.map((item, idx) => (
                            <li key={`l-${idx}`} className="flex items-start gap-1.5">
                              <span className="text-amber-500 shrink-0">•</span>
                              <span>{item}</span>
                            </li>
                          ))}
                        </ul>
                      </div>
                    )}
                  </div>
                </div>
              )}

              {/* Portability Guarantee Notice */}
              {stack.detected && localizedWarnings.length > 0 && (
                <div className={`rounded-xl border p-3 space-y-2 ${styles.container}`}>
                  <div className="flex flex-wrap items-center gap-1.5">
                    {tone === 'info' ? (
                      <Info className={`w-3.5 h-3.5 shrink-0 ${styles.iconText}`} />
                    ) : (
                      <AlertTriangle className={`w-3.5 h-3.5 shrink-0 ${styles.iconText}`} />
                    )}
                    <span className={`text-[11px] font-bold ${styles.headerText}`}>
                      {isRtl ? 'ضمان النقل والحزم:' : 'Portability & Guarantee:'}
                    </span>
                    {displayFlags.slice(0, 3).map((flag) => (
                      <Badge key={flag.key} variant={flag.variant} className="text-[10px]">
                        {flag.label}
                      </Badge>
                    ))}
                  </div>
                  <p className={`text-[11px] font-semibold leading-relaxed flex items-start gap-1.5 ${styles.bodyText}`}>
                    <ShieldCheck className="w-3.5 h-3.5 shrink-0 mt-0.5 text-emerald-600 dark:text-emerald-400" />
                    <span>{portCopy.reassuringHeader}</span>
                  </p>
                  <ul className={`space-y-1 text-[11px] leading-relaxed ${styles.bodyText}`}>
                    {localizedWarnings.map((w, idx) => (
                      <li key={`${w.code}-${idx}`} className="flex items-start gap-1.5">
                        <span className="mt-1.5 w-1.5 h-1.5 rounded-full bg-current opacity-60 shrink-0" />
                        <span>{w.plainSummary}</span>
                      </li>
                    ))}
                  </ul>
                  <div>
                    <button
                      type="button"
                      aria-expanded={isTechOpen}
                      onClick={() =>
                        setExpandedTechByStackId((prev) => ({
                          ...prev,
                          [stack.id]: !prev[stack.id],
                        }))
                      }
                      className={`inline-flex items-center gap-1 text-[10px] font-bold hover:underline focus:outline-none ${styles.techButton}`}
                    >
                      <Code2 className="w-3 h-3" />
                      <span>{isTechOpen ? portCopy.hideTechLabel : portCopy.showTechLabel}</span>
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

              {/* Root Path */}
              {stack.rootPath && (
                <div className="rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/60 dark:bg-slate-900/50 px-3 py-2 flex items-center gap-2 min-w-0">
                  <FolderOpen className="w-3.5 h-3.5 text-[var(--color-primary,#00A0FF)] shrink-0" />
                  <div className="min-w-0 flex-1">
                    <span className="text-[10px] font-semibold text-[var(--color-muted,#475E7A)] block">
                      {copy.stacks.rootPath}
                    </span>
                    <p
                      dir="ltr"
                      className="text-[11px] font-mono text-[var(--color-title,#0E284D)] truncate selectable-text"
                      title={stack.rootPath}
                    >
                      {stack.rootPath}
                    </p>
                  </div>
                </div>
              )}

              {/* Heavy Dirs with Relocation Safety Badges */}
              <div className="space-y-1.5">
                <p className="text-[11px] font-bold text-[var(--color-title,#0E284D)]">
                  {copy.stacks.heavyDirs} ({stack.heavyDirs.length})
                </p>
                {stack.heavyDirs.length === 0 ? (
                  <p className="text-[11px] text-[var(--color-muted,#475E7A)]">
                    {copy.stacks.noHeavyDirs}
                  </p>
                ) : (
                  <div className="space-y-1.5">
                    {stack.heavyDirs.map((dir) => {
                      const safety = getSafetyMeta(dir.safety, language);
                      return (
                        <div
                          key={dir.id}
                          className="rounded-xl border border-[var(--surface-border,#DDE7F3)] px-2.5 py-2 flex flex-col sm:flex-row sm:items-center justify-between gap-1.5"
                        >
                          <div className="min-w-0 flex-1">
                            <div className="flex flex-wrap items-center gap-1.5">
                              <span className="text-xs font-semibold text-[var(--color-title,#0E284D)] truncate">
                                {dir.label}
                              </span>
                              <Badge variant={safety.variant}>{safety.label}</Badge>
                              {dir.envVarName && (
                                <Badge variant="neutral" className="font-mono">
                                  {dir.envVarName}
                                </Badge>
                              )}
                            </div>
                            <p
                              dir="ltr"
                              className="text-[10px] font-mono text-[var(--color-muted,#475E7A)] truncate mt-0.5 selectable-text"
                              title={dir.path}
                            >
                              {dir.path}
                            </p>
                          </div>
                          <span className="text-[11px] font-bold tabular-nums text-[var(--color-muted,#475E7A)] shrink-0">
                            <BidiBytes bytes={dir.sizeBytes} lang={language} />
                          </span>
                        </div>
                      );
                    })}
                  </div>
                )}
              </div>

              {/* ENV Vars & Linked Stacks */}
              <div className="grid grid-cols-1 sm:grid-cols-2 gap-2.5">
                <div className="rounded-xl border border-[var(--surface-border,#DDE7F3)] p-2.5 space-y-1.5 min-w-0">
                  <p className="text-[11px] font-bold text-[var(--color-title,#0E284D)] flex items-center gap-1.5">
                    <Terminal className="w-3.5 h-3.5 text-[var(--color-primary,#00A0FF)]" />
                    <span>
                      {copy.stacks.envVars} ({stack.envVars.length})
                    </span>
                  </p>
                  {stack.envVars.length === 0 ? (
                    <p className="text-[11px] text-[var(--color-muted,#475E7A)]">
                      {copy.stacks.noEnvVars}
                    </p>
                  ) : (
                    <div className="flex flex-wrap gap-1">
                      {stack.envVars.slice(0, 5).map((env, i) => (
                        <Badge
                          key={`${env.scope}-${env.name}-${i}`}
                          variant={env.scope === 'system' ? 'warning' : 'neutral'}
                          className="font-mono max-w-full truncate"
                          title={`${env.name}=${env.value}`}
                        >
                          {env.name}
                        </Badge>
                      ))}
                      {stack.envVars.length > 5 && (
                        <Badge variant="neutral">+{stack.envVars.length - 5}</Badge>
                      )}
                    </div>
                  )}
                </div>

                <div className="rounded-xl border border-[var(--surface-border,#DDE7F3)] p-2.5 space-y-1.5 min-w-0">
                  <p className="text-[11px] font-bold text-[var(--color-title,#0E284D)] flex items-center gap-1.5">
                    <Link2 className="w-3.5 h-3.5 text-[var(--color-primary,#00A0FF)]" />
                    <span>
                      {copy.stacks.linkedStacks} ({stack.linkedStackIds.length})
                    </span>
                  </p>
                  {stack.linkedStackIds.length === 0 ? (
                    <p className="text-[11px] text-[var(--color-muted,#475E7A)]">
                      {copy.table.noDeps}
                    </p>
                  ) : (
                    <div className="flex flex-wrap gap-1">
                      {stack.linkedStackIds.map((linkedId) => (
                        <Badge key={linkedId} variant="primary">
                          {linkedId}
                        </Badge>
                      ))}
                    </div>
                  )}
                </div>
              </div>
            </div>

            {/* Footer Actions */}
            <div className="pt-2 border-t border-[var(--surface-border,#DDE7F3)] flex flex-wrap items-center justify-between gap-2">
              <div>
                {stack.isCustom && (
                  <Button
                    variant="ghost"
                    size="sm"
                    onClick={() => onRemoveCustomStack(stack.id)}
                    className="text-rose-500 hover:text-rose-600"
                  >
                    <Trash2 className="w-3.5 h-3.5" />
                    <span>{isRtl ? 'حذف' : 'Remove'}</span>
                  </Button>
                )}
              </div>
              <div className="flex flex-wrap items-center justify-end gap-2">
                {stack.rootPath && (
                  <Button
                    variant="outline"
                    size="sm"
                    onClick={() => onMoveStack(stack)}
                  >
                    <HardDrive className="w-3.5 h-3.5" />
                    <span>{copy.actions.moveDrive}</span>
                  </Button>
                )}
                <Button
                  variant="outline"
                  size="sm"
                  onClick={() =>
                    onInspectStack({
                      id: stack.id,
                      name: stack.name,
                      version: stack.version,
                      installLocation: stack.rootPath,
                    })
                  }
                >
                  <ScanSearch className="w-3.5 h-3.5" />
                  <span>{copy.actions.inspectFootprint}</span>
                </Button>
                <Button
                  variant="primary"
                  size="sm"
                  disabled={!stack.detected}
                  onClick={() => onPackStack(stack)}
                >
                  <PackagePlus className="w-3.5 h-3.5" />
                  <span>{copy.actions.packStack}</span>
                </Button>
              </div>
            </div>
          </Card>
        );
      })}
      </div>
    </div>
  );
};
