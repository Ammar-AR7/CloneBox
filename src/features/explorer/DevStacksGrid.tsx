import React, { useState } from 'react';
import {
  AlertTriangle,
  Boxes,
  Braces,
  Code2,
  Container,
  Cpu,
  Database,
  FileCode2,
  Gamepad2,
  GitBranch,
  Globe,
  HardDrive,
  Info,
  Layers,
  PackagePlus,
  Plus,
  RefreshCw,
  ShieldCheck,
  Smartphone,
  Terminal,
  Trash2,
  Wrench,
} from 'lucide-react';
import { Badge, Button, Card, EmptyState } from '@/shared/ui';
import { useUIStore } from '@/core/store/useUIStore';
import {
  getLocalizedStackDescription,
  getPortabilityCopyBundle,
  getStackSingleStatusPill,
  localizeVerdictItem,
} from '@/core/i18n/portabilityMessages';
import type { DevStack } from '@/types/clonebox';
import type { InspectTarget } from './FootprintInspectorModal';
import { DevStackDetailsModal } from './DevStackDetailsModal';
import { BidiBytes } from '@/shared/utils/format';
import { getExplorerCopy } from './utils';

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
  const [detailsStack, setDetailsStack] = useState<DevStack | null>(null);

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
    <div className="space-y-3.5">
      {/* Single slim reassurance bar (shown ONCE instead of repeated on every card) */}
      <div
        data-testid="stacks-reassurance-bar"
        className="flex flex-wrap items-center justify-between gap-2 rounded-2xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--surface-card,#FFFFFF)] px-4 py-2.5"
      >
        <p className="text-xs text-[var(--color-muted,#475E7A)] flex items-center gap-2 min-w-0">
          <ShieldCheck className="w-4 h-4 text-emerald-500 shrink-0" />
          <span>{portCopy.reassuringHeader}</span>
        </p>
        <Button variant="primary" size="sm" onClick={onOpenAddCustom} className="shrink-0">
          <Plus className="w-3.5 h-3.5" />
          <span>{isRtl ? 'إضافة بيئة تطوير مخصصة' : 'Add Custom Dev Stack'}</span>
        </Button>
      </div>

      {/* Compact, Calm, Uncluttered Card Grid */}
      <div className="grid grid-cols-1 lg:grid-cols-2 gap-3">
        {stacks.map((stack) => {
          const Icon = getStackIcon(stack.iconKey || stack.recipeId);
          const totalHeavyBytes = stack.heavyDirs.reduce((acc, d) => acc + (d.sizeBytes || 0), 0);
          const statusPill = getStackSingleStatusPill(stack, language);
          const localizedDesc = getLocalizedStackDescription(
            stack.recipeId,
            stack.description,
            language
          );
          const isPartial = stack.detectionStatus === 'partial';
          const partialNote = isPartial && stack.detectionNote
            ? localizeVerdictItem(stack.detectionNote, language)
            : null;

          return (
            <Card
              key={stack.id}
              data-testid={`dev-stack-card-${stack.id}`}
              hoverEffect
              className="flex flex-col justify-between gap-3 p-4 min-w-0"
            >
              {/* Header */}
              <div className="space-y-2 min-w-0">
                <div className="flex items-start justify-between gap-2.5">
                  <div className="flex items-center gap-3 min-w-0">
                    <div
                      className={`w-10 h-10 rounded-xl border flex items-center justify-center shrink-0 ${
                        stack.detected
                          ? 'bg-[#00A0FF]/12 border-[#00A0FF]/30 text-[var(--color-primary,#00A0FF)]'
                          : isPartial
                            ? 'bg-amber-500/12 border-amber-500/30 text-amber-600 dark:text-amber-300'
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
                        {stack.version && (
                          <Badge variant="neutral" className="text-[10px] font-mono">
                            v{stack.version}
                          </Badge>
                        )}
                        {stack.isCustom && (
                          <Badge variant="warning" className="text-[10px]">
                            {isRtl ? 'مخصصة' : 'Custom'}
                          </Badge>
                        )}
                      </div>
                      <div className="flex flex-wrap items-center gap-1.5 mt-1">
                        <Badge variant={statusPill.variant} className="text-[10px]">
                          {statusPill.label}
                        </Badge>
                        {totalHeavyBytes > 0 && (
                          <Badge variant="neutral" className="text-[10px] tabular-nums">
                            <BidiBytes bytes={totalHeavyBytes} lang={language} />
                          </Badge>
                        )}
                      </div>
                    </div>
                  </div>
                </div>

                {/* Single concise description line (max 2 lines) */}
                <p className="text-xs text-[var(--color-muted,#475E7A)] line-clamp-2 leading-relaxed">
                  {localizedDesc}
                </p>

                {/* Single calm line if partial leftovers */}
                {partialNote && (
                  <p className="text-[11px] font-semibold text-amber-700 dark:text-amber-300 flex items-center gap-1.5 truncate">
                    <AlertTriangle className="w-3.5 h-3.5 shrink-0" />
                    <span className="truncate">{partialNote}</span>
                  </p>
                )}
              </div>

              {/* Footer Actions */}
              <div className="pt-2.5 border-t border-[var(--surface-border,#DDE7F3)] flex flex-wrap items-center justify-between gap-2">
                <div className="flex items-center gap-1.5">
                  <Button
                    variant="outline"
                    size="sm"
                    data-testid={`stack-details-btn-${stack.id}`}
                    onClick={() => setDetailsStack(stack)}
                  >
                    <Info className="w-3.5 h-3.5" />
                    <span>{isRtl ? 'التفاصيل' : 'Details'}</span>
                  </Button>
                  {stack.isCustom && (
                    <Button
                      variant="ghost"
                      size="sm"
                      onClick={() => onRemoveCustomStack(stack.id)}
                      className="text-rose-500 hover:text-rose-600"
                    >
                      <Trash2 className="w-3.5 h-3.5" />
                      <span className="sr-only">{isRtl ? 'حذف' : 'Remove'}</span>
                    </Button>
                  )}
                </div>

                <div className="flex items-center gap-1.5">
                  {stack.rootPath && (
                    <Button
                      variant="ghost"
                      size="sm"
                      onClick={() => onMoveStack(stack)}
                    >
                      <HardDrive className="w-3.5 h-3.5" />
                      <span>{copy.actions.moveDrive}</span>
                    </Button>
                  )}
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

      {/* Details Modal */}
      <DevStackDetailsModal
        stack={detailsStack}
        onClose={() => setDetailsStack(null)}
        onPackStack={onPackStack}
        onMoveStack={onMoveStack}
        onInspectFootprint={(stack) =>
          onInspectStack({
            id: stack.id,
            name: stack.name,
            version: stack.version,
            installLocation: stack.rootPath,
          })
        }
      />
    </div>
  );
};
