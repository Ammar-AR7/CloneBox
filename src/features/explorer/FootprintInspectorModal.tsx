import React from 'react';
import { useQuery } from '@tanstack/react-query';
import { useNavigate } from '@tanstack/react-router';
import {
  AlertTriangle,
  AppWindow,
  Cpu,
  Database,
  FolderGit2,
  FolderOpen,
  HardDrive,
  KeyRound,
  Link2,
  PackagePlus,
  RefreshCw,
  Terminal,
  ExternalLink,
} from 'lucide-react';
import { Badge, Button, Modal } from '@/shared/ui';
import { cloneboxApi } from '@/core/ipc/cloneboxApi';
import { useUIStore } from '@/core/store/useUIStore';
import type { AppFootprint } from '@/types/clonebox';
import { BidiBytes } from '@/shared/utils/format';
import {
  getExplorerCopy,
  getSafetyMeta,
  normalizeIconSrc,
  writeMoverHandoff,
  writePackHandoff,
} from './utils';

export interface InspectTarget {
  id: string;
  name: string;
  version?: string;
  iconBase64?: string;
  installLocation?: string;
  registryKey?: string;
}

interface FootprintInspectorModalProps {
  target: InspectTarget | null;
  onClose: () => void;
  appNameById: Map<string, string>;
}

export const FootprintInspectorModal: React.FC<FootprintInspectorModalProps> = ({
  target,
  onClose,
  appNameById,
}) => {
  const language = useUIStore((s) => s.language);
  const navigate = useNavigate();
  const copy = getExplorerCopy(language);

  const footprintQuery = useQuery({
    queryKey: ['explorer', 'footprint', target?.id],
    queryFn: async () => {
      if (!target) return null;
      const list = await cloneboxApi.inspectAppFootprint({ appIds: [target.id] });
      return list[0] ?? null;
    },
    enabled: Boolean(target),
    staleTime: 1000 * 60 * 3,
  });

  const footprint: AppFootprint | null | undefined = footprintQuery.data;
  const iconSrc = normalizeIconSrc(footprint?.iconBase64 ?? target?.iconBase64);

  const handlePack = (mode: 'full' | 'memory_only') => {
    if (!target) return;
    writePackHandoff({ appIds: [target.id], mode });
    onClose();
    void navigate({ to: '/pack' });
  };

  const handleMoveDrive = () => {
    if (!target) return;
    const sourcePath = footprint?.installLocation || target.installLocation || '';
    const regKeys = footprint?.registryKeys.map((r) => `${r.hive}\\${r.keyPath}`) ??
      (target.registryKey ? [target.registryKey] : []);
    const envVarNames = footprint?.envVars.map((e) => e.name) ?? [];
    writeMoverHandoff({
      appId: target.id,
      sourcePath,
      registryKeys: regKeys,
      envVarNames,
    });
    onClose();
    void navigate({ to: '/mover' });
  };

  return (
    <Modal
      open={Boolean(target)}
      onClose={onClose}
      size="xl"
      title={target ? `${copy.inspector.title}: ${target.name}` : copy.inspector.title}
      description={copy.inspector.subtitle}
      footer={
        target ? (
          <div className="flex flex-wrap items-center justify-between gap-2 w-full">
            <Button variant="ghost" size="sm" onClick={onClose}>
              {language === 'ar' ? 'إغلاق' : 'Close'}
            </Button>
            <div className="flex flex-wrap items-center gap-2">
              <Button
                variant="outline"
                size="sm"
                onClick={handleMoveDrive}
                disabled={!footprint?.installLocation && !target.installLocation}
              >
                <HardDrive className="w-3.5 h-3.5" />
                <span>{copy.actions.moveDrive}</span>
              </Button>
              <Button variant="secondary" size="sm" onClick={() => handlePack('memory_only')}>
                <Database className="w-3.5 h-3.5" />
                <span>{copy.actions.packMemory}</span>
              </Button>
              <Button variant="primary" size="sm" onClick={() => handlePack('full')}>
                <PackagePlus className="w-3.5 h-3.5" />
                <span>{copy.actions.packFull}</span>
              </Button>
            </div>
          </div>
        ) : undefined
      }
    >
      {!target ? null : footprintQuery.isPending ? (
        <div className="py-12 flex flex-col items-center justify-center gap-3 text-center">
          <div className="w-9 h-9 rounded-full border-2 border-[#00A0FF] border-t-transparent animate-spin" />
          <p className="text-xs font-semibold text-[var(--color-muted,#475E7A)]">
            {copy.inspector.loading}
          </p>
        </div>
      ) : footprintQuery.isError ? (
        <div className="rounded-xl border border-rose-500/30 bg-rose-500/5 p-5 flex flex-col items-center text-center gap-3">
          <AlertTriangle className="w-7 h-7 text-rose-500" />
          <div className="space-y-1">
            <p className="text-sm font-bold text-[var(--color-title,#0E284D)]">
              {copy.inspector.errorTitle}
            </p>
            <p className="text-xs text-[var(--color-muted,#475E7A)] break-all">
              {footprintQuery.error instanceof Error
                ? footprintQuery.error.message
                : String(footprintQuery.error)}
            </p>
          </div>
          <Button variant="outline" size="sm" onClick={() => void footprintQuery.refetch()}>
            <RefreshCw className="w-3.5 h-3.5" />
            <span>{copy.inspector.retry}</span>
          </Button>
        </div>
      ) : !footprint ? (
        <div className="py-10 text-center text-xs text-[var(--color-muted,#475E7A)]">
          {copy.inspector.emptySection}
        </div>
      ) : (
        <div className="space-y-4">
          {/* Summary Header */}
          <div className="rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/60 dark:bg-slate-900/50 p-3.5 flex flex-col sm:flex-row sm:items-center justify-between gap-3">
            <div className="flex items-center gap-3 min-w-0">
              <div className="w-11 h-11 rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--surface-card,#FFFFFF)] flex items-center justify-center shrink-0 overflow-hidden">
                {iconSrc ? (
                  <img
                    src={iconSrc}
                    alt={footprint.appName}
                    className="w-8 h-8 object-contain"
                  />
                ) : (
                  <AppWindow className="w-5 h-5 text-[var(--color-primary,#00A0FF)]" />
                )}
              </div>
              <div className="min-w-0">
                <div className="flex flex-wrap items-center gap-2">
                  <h3 className="text-sm font-bold text-[var(--color-title,#0E284D)] truncate">
                    {footprint.appName}
                  </h3>
                  {(footprint.version || target.version) && (
                    <Badge variant="neutral">v{footprint.version || target.version}</Badge>
                  )}
                </div>
                <p
                  dir="ltr"
                  className="text-[11px] text-[var(--color-muted,#475E7A)] font-mono truncate mt-0.5 selectable-text"
                  title={footprint.installLocation || copy.inspector.notAvailable}
                >
                  {footprint.installLocation || copy.inspector.notAvailable}
                </p>
              </div>
            </div>

            <div className="flex flex-wrap items-center gap-2 shrink-0">
              <div className="px-3 py-1.5 rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--surface-card,#FFFFFF)] text-center">
                <p className="text-[10px] text-[var(--color-muted,#475E7A)]">
                  {copy.inspector.runtimeSize}
                </p>
                <p className="text-xs font-extrabold tabular-nums text-[var(--color-title,#0E284D)]">
                  <BidiBytes bytes={footprint.runtimeSizeBytes} lang={language} />
                </p>
              </div>
              <div className="px-3 py-1.5 rounded-xl border border-[#00A0FF]/30 bg-[#00A0FF]/10 text-center">
                <p className="text-[10px] text-[var(--color-primary,#00A0FF)] font-semibold">
                  {copy.inspector.totalSize}
                </p>
                <p className="text-xs font-extrabold tabular-nums text-[var(--color-primary,#00A0FF)]">
                  <BidiBytes bytes={footprint.totalSizeBytes} lang={language} />
                </p>
              </div>
            </div>
          </div>

          {/* Install Location */}
          <SectionBlock
            icon={<FolderOpen className="w-4 h-4 text-[var(--color-primary,#00A0FF)]" />}
            title={copy.inspector.installLocation}
          >
            <p
              dir="ltr"
              className="text-xs font-mono break-all text-[var(--color-title,#0E284D)] bg-[var(--background,#F3F7FC)]/70 dark:bg-slate-900/60 px-3 py-2 rounded-lg border border-[var(--surface-border,#DDE7F3)] selectable-text"
            >
              {footprint.installLocation || copy.inspector.notAvailable}
            </p>
          </SectionBlock>

          {/* Memory Items */}
          <SectionBlock
            icon={<Database className="w-4 h-4 text-[var(--color-primary,#00A0FF)]" />}
            title={`${copy.inspector.memorySection} (${footprint.memoryItems.length})`}
          >
            {footprint.memoryItems.length === 0 ? (
              <EmptyHint text={copy.inspector.emptySection} />
            ) : (
              <div className="space-y-2">
                {footprint.memoryItems.map((item) => (
                  <div
                    key={item.subkey}
                    className="rounded-xl border border-[var(--surface-border,#DDE7F3)] p-2.5 flex flex-col sm:flex-row sm:items-center justify-between gap-2"
                  >
                    <div className="min-w-0 flex-1">
                      <div className="flex flex-wrap items-center gap-1.5">
                        <span className="text-xs font-bold text-[var(--color-title,#0E284D)]">
                          {item.label}
                        </span>
                        <Badge variant="neutral">{item.subkey}</Badge>
                        {item.selectedByDefault && (
                          <Badge variant="primary">{copy.inspector.defaultSelected}</Badge>
                        )}
                      </div>
                      <p
                        dir="ltr"
                        className="text-[11px] font-mono text-[var(--color-muted,#475E7A)] break-all mt-1 selectable-text"
                      >
                        {item.path}
                      </p>
                    </div>
                    <Badge variant="neutral" className="self-start sm:self-center shrink-0 tabular-nums">
                      <BidiBytes bytes={item.sizeBytes} lang={language} />
                    </Badge>
                  </div>
                ))}
              </div>
            )}
          </SectionBlock>

          {/* Cache & Relocation Safety */}
          <SectionBlock
            icon={<FolderGit2 className="w-4 h-4 text-[var(--color-primary,#00A0FF)]" />}
            title={`${copy.inspector.cacheSection} (${footprint.cachePaths.length})`}
          >
            {footprint.cachePaths.length === 0 ? (
              <EmptyHint text={copy.inspector.emptySection} />
            ) : (
              <div className="space-y-2">
                {footprint.cachePaths.map((dir) => {
                  const safety = getSafetyMeta(dir.safety, language);
                  return (
                    <div
                      key={dir.id}
                      className="rounded-xl border border-[var(--surface-border,#DDE7F3)] p-2.5 flex flex-col sm:flex-row sm:items-center justify-between gap-2"
                    >
                      <div className="min-w-0 flex-1">
                        <div className="flex flex-wrap items-center gap-1.5">
                          <span className="text-xs font-bold text-[var(--color-title,#0E284D)]">
                            {dir.label}
                          </span>
                          <Badge variant={safety.variant}>{safety.label}</Badge>
                          {dir.envVarName && (
                            <Badge variant="neutral" className="font-mono">
                              %{dir.envVarName}%
                            </Badge>
                          )}
                        </div>
                        <p
                          dir="ltr"
                          className="text-[11px] font-mono text-[var(--color-muted,#475E7A)] break-all mt-1 selectable-text"
                        >
                          {dir.path}
                        </p>
                      </div>
                      <Badge variant="neutral" className="self-start sm:self-center shrink-0 tabular-nums">
                        <BidiBytes bytes={dir.sizeBytes} lang={language} />
                      </Badge>
                    </div>
                  );
                })}
              </div>
            )}
          </SectionBlock>

          {/* Registry Keys */}
          <SectionBlock
            icon={<KeyRound className="w-4 h-4 text-[var(--color-primary,#00A0FF)]" />}
            title={`${copy.inspector.registrySection} (${footprint.registryKeys.length})`}
          >
            {footprint.registryKeys.length === 0 ? (
              <EmptyHint text={copy.inspector.emptySection} />
            ) : (
              <div className="space-y-1.5">
                {footprint.registryKeys.map((reg, idx) => (
                  <div
                    key={`${reg.hive}-${reg.keyPath}-${idx}`}
                    className="rounded-xl border border-[var(--surface-border,#DDE7F3)] px-3 py-2 flex flex-wrap items-center justify-between gap-2"
                  >
                    <div className="flex items-center gap-2 min-w-0 flex-1">
                      <Badge variant={reg.hive === 'HKLM' ? 'warning' : 'primary'}>
                        {reg.hive}
                      </Badge>
                      <span
                        dir="ltr"
                        className="text-[11px] font-mono text-[var(--color-title,#0E284D)] break-all selectable-text"
                      >
                        {reg.keyPath}
                      </span>
                    </div>
                    <span className="text-[11px] text-[var(--color-muted,#475E7A)] shrink-0">
                      {copy.inspector.valuesCount(reg.valueCount)}
                    </span>
                  </div>
                ))}
              </div>
            )}
          </SectionBlock>

          {/* Shortcuts & ENV Vars Grid */}
          <div className="grid grid-cols-1 md:grid-cols-2 gap-3">
            <SectionBlock
              icon={<ExternalLink className="w-4 h-4 text-[var(--color-primary,#00A0FF)]" />}
              title={`${copy.inspector.shortcutsSection} (${footprint.shortcuts.length})`}
            >
              {footprint.shortcuts.length === 0 ? (
                <EmptyHint text={copy.inspector.emptySection} />
              ) : (
                <div className="space-y-1.5 max-h-44 overflow-y-auto pr-1">
                  {footprint.shortcuts.map((sc, idx) => (
                    <div
                      key={`${sc.lnkPath}-${idx}`}
                      className="rounded-lg border border-[var(--surface-border,#DDE7F3)] p-2 space-y-1"
                    >
                      <div className="flex items-center justify-between gap-2">
                        <span className="text-xs font-semibold truncate">{sc.name}</span>
                        <Badge variant="neutral">
                          {sc.location === 'desktop'
                            ? copy.inspector.desktop
                            : copy.inspector.startMenu}
                        </Badge>
                      </div>
                      <p
                        dir="ltr"
                        className="text-[10px] font-mono text-[var(--color-muted,#475E7A)] break-all selectable-text"
                      >
                        {sc.targetPath}
                      </p>
                    </div>
                  ))}
                </div>
              )}
            </SectionBlock>

            <SectionBlock
              icon={<Terminal className="w-4 h-4 text-[var(--color-primary,#00A0FF)]" />}
              title={`${copy.inspector.envSection} (${footprint.envVars.length})`}
            >
              {footprint.envVars.length === 0 ? (
                <EmptyHint text={copy.inspector.emptySection} />
              ) : (
                <div className="space-y-1.5 max-h-44 overflow-y-auto pr-1">
                  {footprint.envVars.map((env, idx) => (
                    <div
                      key={`${env.scope}-${env.name}-${idx}`}
                      className="rounded-lg border border-[var(--surface-border,#DDE7F3)] p-2 space-y-1"
                    >
                      <div className="flex items-center justify-between gap-2">
                        <span dir="ltr" className="text-xs font-mono font-bold truncate">
                          {env.name}
                        </span>
                        <Badge variant={env.scope === 'system' ? 'warning' : 'primary'}>
                          {env.scope.toUpperCase()}
                        </Badge>
                      </div>
                      <p
                        dir="ltr"
                        className="text-[10px] font-mono text-[var(--color-muted,#475E7A)] break-all selectable-text"
                      >
                        {env.value}
                      </p>
                    </div>
                  ))}
                </div>
              )}
            </SectionBlock>
          </div>

          {/* Dependency Links */}
          <SectionBlock
            icon={<Link2 className="w-4 h-4 text-[var(--color-primary,#00A0FF)]" />}
            title={`${copy.inspector.depsSection} (${footprint.linkedAppIds.length})`}
          >
            {footprint.linkedAppIds.length === 0 ? (
              <EmptyHint text={copy.inspector.emptySection} />
            ) : (
              <div className="flex flex-wrap gap-1.5">
                {footprint.linkedAppIds.map((depId) => (
                  <Badge key={depId} variant="primary">
                    <Cpu className="w-3 h-3" />
                    <span>{appNameById.get(depId) || depId}</span>
                  </Badge>
                ))}
              </div>
            )}
          </SectionBlock>
        </div>
      )}
    </Modal>
  );
};

function SectionBlock({
  icon,
  title,
  children,
}: {
  icon: React.ReactNode;
  title: string;
  children: React.ReactNode;
}) {
  return (
    <div className="rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--surface-card,#FFFFFF)] p-3.5 space-y-2.5">
      <div className="flex items-center gap-2">
        {icon}
        <h4 className="text-xs font-bold text-[var(--color-title,#0E284D)]">{title}</h4>
      </div>
      {children}
    </div>
  );
}

function EmptyHint({ text }: { text: string }) {
  return <p className="text-xs text-[var(--color-muted,#475E7A)] italic">{text}</p>;
}
