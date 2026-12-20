import React, { useState } from 'react';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { useNavigate } from '@tanstack/react-router';
import {
  AlertTriangle,
  AppWindow,
  ChevronDown,
  ChevronUp,
  Code2,
  Cpu,
  Database,
  FolderGit2,
  FolderOpen,
  HardDrive,
  Info,
  KeyRound,
  Link2,
  PackagePlus,
  RefreshCw,
  ShieldCheck,
  Terminal,
  ExternalLink,
} from 'lucide-react';
import { Badge, Button, Modal } from '@/shared/ui';
import { cloneboxApi } from '@/core/ipc/cloneboxApi';
import { useUIStore } from '@/core/store/useUIStore';
import {
  getPortabilityContainerClasses,
  getPortabilityCopyBundle,
  getPortabilityVerdictMeta,
  localizePortabilityWarnings,
  resolvePortabilityTone,
} from '@/core/i18n/portabilityMessages';
import type { AppFootprint } from '@/types/clonebox';
import { BidiBytes } from '@/shared/utils/format';
import {
  getConfidenceMeta,
  getExplorerCopy,
  getPortabilityFlags,
  getPortabilityTierMeta,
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
  const queryClient = useQueryClient();
  const copy = getExplorerCopy(language);
  const portCopy = getPortabilityCopyBundle(language);
  const [rescanning, setRescanning] = useState(false);
  const [expandedTechTargetId, setExpandedTechTargetId] = useState<string | null>(null);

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

  const handleForceRescan = async () => {
    if (!target) return;
    setRescanning(true);
    try {
      const list =
        typeof cloneboxApi.inspectAppFootprintWithOptions === 'function'
          ? await cloneboxApi.inspectAppFootprintWithOptions({
              appIds: [target.id],
              forceRefresh: true,
            })
          : await cloneboxApi.inspectAppFootprint({ appIds: [target.id] });
      if (Array.isArray(list)) {
        queryClient.setQueryData(['explorer', 'footprint', target.id], list[0] ?? null);
      } else {
        await footprintQuery.refetch();
      }
    } catch {
      await footprintQuery.refetch();
    } finally {
      setRescanning(false);
    }
  };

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
            <div className="flex flex-wrap items-center gap-2">
              <Button
                variant="ghost"
                size="sm"
                onClick={() => void handleForceRescan()}
                loading={rescanning}
              >
                {!rescanning && <RefreshCw className="w-3.5 h-3.5" />}
                <span>{copy.inspector.refreshFootprint}</span>
              </Button>
              <Button variant="ghost" size="sm" onClick={onClose}>
                {language === 'ar' ? 'إغلاق' : 'Close'}
              </Button>
            </div>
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

          {/* Portability Assessment & Warnings */}
          {(() => {
            const portFlags = getPortabilityFlags(footprint.portability, language);
            const tierMeta = getPortabilityTierMeta(footprint.portability, language);
            const verdict = footprint.portability?.verdict;
            const verdictMeta = getPortabilityVerdictMeta(verdict, language);
            const localizedWarnings = localizePortabilityWarnings(
              footprint.portability?.warnings,
              language
            );
            if (portFlags.length === 0 && localizedWarnings.length === 0 && !tierMeta && !verdictMeta) {
              return null;
            }

            const tone = resolvePortabilityTone(footprint.portability, tierMeta?.tier);
            const styles = getPortabilityContainerClasses(tone);
            const hasAndroidCalmDriver = localizedWarnings.some(
              (w) => w.code.toLowerCase() === 'android_emulator_driver'
            );
            const displayFlags =
              tone !== 'danger' && hasAndroidCalmDriver
                ? portFlags.filter((f) => f.key !== 'drivers')
                : portFlags;
            const isTechOpen = expandedTechTargetId === target.id;

            return (
              <div className={`rounded-xl border p-3.5 space-y-2.5 ${styles.container}`}>
                <div className={`flex flex-wrap items-center gap-2 text-xs font-bold ${styles.headerText}`}>
                  {tone === 'info' ? (
                    <Info className={`w-4 h-4 shrink-0 ${styles.iconText}`} />
                  ) : tone === 'portable' ? (
                    <ShieldCheck className={`w-4 h-4 shrink-0 ${styles.iconText}`} />
                  ) : (
                    <AlertTriangle className={`w-4 h-4 shrink-0 ${styles.iconText}`} />
                  )}
                  <span>{copy.inspector.portabilitySection}</span>
                  {tierMeta && (
                    <Badge
                      variant={
                        tone !== 'danger' && tierMeta.variant === 'danger'
                          ? 'warning'
                          : tierMeta.variant
                      }
                    >
                      {tierMeta.label}
                    </Badge>
                  )}
                  {verdictMeta && (
                    <Badge variant={verdictMeta.badgeVariant} className="text-[10px]">
                      {verdictMeta.confidenceLabel} • {verdictMeta.recommendationLabel}
                    </Badge>
                  )}
                </div>
                {verdict && verdictMeta && (
                  verdict.willWorkItems.length > 0 || verdict.limitationsItems.length > 0
                ) && (
                  <div className="grid grid-cols-1 sm:grid-cols-2 gap-2.5 rounded-lg border border-[var(--surface-border,#DDE7F3)] bg-[var(--surface-card,#FFFFFF)]/70 dark:bg-slate-900/50 p-2.5 text-[11px]">
                    {verdict.willWorkItems.length > 0 && (
                      <div className="space-y-1">
                        <p className="font-bold text-emerald-700 dark:text-emerald-300">
                          {verdictMeta.willWorkTitle}
                        </p>
                        <ul className="space-y-0.5 text-[var(--color-muted,#475E7A)]">
                          {verdict.willWorkItems.map((item, idx) => (
                            <li key={`vw-${idx}`} className="flex items-start gap-1.5">
                              <span className="text-emerald-500 shrink-0">✓</span>
                              <span>{item}</span>
                            </li>
                          ))}
                        </ul>
                      </div>
                    )}
                    {verdict.limitationsItems.length > 0 && (
                      <div className="space-y-1">
                        <p className="font-bold text-amber-700 dark:text-amber-300">
                          {verdictMeta.limitationsTitle}
                        </p>
                        <ul className="space-y-0.5 text-[var(--color-muted,#475E7A)]">
                          {verdict.limitationsItems.map((item, idx) => (
                            <li key={`vl-${idx}`} className="flex items-start gap-1.5">
                              <span className="text-amber-500 shrink-0">•</span>
                              <span>{item}</span>
                            </li>
                          ))}
                        </ul>
                      </div>
                    )}
                  </div>
                )}
                {displayFlags.length > 0 && (
                  <div className="flex flex-wrap gap-1.5">
                    {displayFlags.map((flag) => (
                      <Badge key={flag.key} variant={flag.variant}>
                        {flag.label}
                      </Badge>
                    ))}
                  </div>
                )}
                {localizedWarnings.length > 0 && (
                  <div className={`space-y-2 text-[11px] leading-relaxed ${styles.bodyText}`}>
                    <p className="font-semibold flex items-start gap-1.5">
                      <ShieldCheck className="w-3.5 h-3.5 shrink-0 mt-0.5 text-emerald-600 dark:text-emerald-400" />
                      <span>{portCopy.reassuringHeader}</span>
                    </p>
                    <ul className="space-y-1.5">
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
                          setExpandedTechTargetId((prev) =>
                            prev === target.id ? null : target.id
                          )
                        }
                        className={`inline-flex items-center gap-1 text-[11px] font-bold hover:underline focus:outline-none ${styles.techButton}`}
                      >
                        <Code2 className="w-3.5 h-3.5" />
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
              </div>
            );
          })()}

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
                {footprint.memoryItems.map((item) => {
                  const conf = getConfidenceMeta(item.confidence, language);
                  return (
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
                          {conf && <Badge variant={conf.variant}>{conf.label}</Badge>}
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
                        {item.reason && (
                          <p className="text-[11px] text-[var(--color-muted,#475E7A)] mt-0.5">
                            {item.reason}
                          </p>
                        )}
                      </div>
                      <Badge variant="neutral" className="self-start sm:self-center shrink-0 tabular-nums">
                        <BidiBytes bytes={item.sizeBytes} lang={language} />
                      </Badge>
                    </div>
                  );
                })}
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
                  const conf = getConfidenceMeta(dir.confidence, language);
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
                          {conf && <Badge variant={conf.variant}>{conf.label}</Badge>}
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
                        {dir.reason && (
                          <p className="text-[11px] text-[var(--color-muted,#475E7A)] mt-0.5">
                            {dir.reason}
                          </p>
                        )}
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
                {footprint.registryKeys.map((reg, idx) => {
                  const conf = getConfidenceMeta(reg.confidence, language);
                  return (
                    <div
                      key={`${reg.hive}-${reg.keyPath}-${idx}`}
                      className="rounded-xl border border-[var(--surface-border,#DDE7F3)] px-3 py-2 flex flex-wrap items-center justify-between gap-2"
                    >
                      <div className="min-w-0 flex-1 space-y-0.5">
                        <div className="flex flex-wrap items-center gap-2 min-w-0">
                          <Badge variant={reg.hive === 'HKLM' ? 'warning' : 'primary'}>
                            {reg.hive}
                          </Badge>
                          {conf && <Badge variant={conf.variant}>{conf.label}</Badge>}
                          <span
                            dir="ltr"
                            className="text-[11px] font-mono text-[var(--color-title,#0E284D)] break-all selectable-text"
                          >
                            {reg.keyPath}
                          </span>
                        </div>
                        {reg.reason && (
                          <p className="text-[10px] text-[var(--color-muted,#475E7A)]">
                            {reg.reason}
                          </p>
                        )}
                      </div>
                      <span className="text-[11px] text-[var(--color-muted,#475E7A)] shrink-0">
                        {copy.inspector.valuesCount(reg.valueCount)}
                      </span>
                    </div>
                  );
                })}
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
