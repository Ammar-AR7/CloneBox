import React, { useState } from 'react';
import {
  Database,
  Filter,
  FolderGit2,
  Layers,
  Plus,
  ShieldCheck,
  X,
} from 'lucide-react';
import { Badge, Button, Card, Input, PlainTechHint, Switch } from '@/shared/ui';
import { useUIStore } from '@/core/store/useUIStore';
import type { AppFootprint } from '@/types/clonebox';
import { BidiBytes } from '@/shared/utils/format';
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
  exclusionGlobs: string[];
  onChangeExclusionGlobs: (globs: string[]) => void;
  compressionLevel?: number;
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
  exclusionGlobs,
  onChangeExclusionGlobs,
  compressionLevel = 9,
}) => {
  const language = useUIStore((s) => s.language);
  const copy = getPackCopy(language);
  const [globInput, setGlobInput] = useState('');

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

  const { runtimeBytes, memoryBytes, cacheBytes, estimatedBytes } = footprints.reduce(
    (acc, fp) => {
      if (includeRuntime) {
        acc.runtimeBytes += fp.runtimeSizeBytes || 0;
      }
      const selectedSubs = new Set(selectedMemorySubkeys[fp.appId] ?? []);
      for (const mem of fp.memoryItems) {
        if (selectedSubs.has(mem.subkey)) {
          acc.memoryBytes += mem.sizeBytes || 0;
        }
      }
      if (includeCache) {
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
    const seen = new Set<string>();
    return [...fp.cachePaths, ...fp.relocationItems]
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
              ? 'فكّر بالبرنامج كثلاثة أجزاء: (1) البرنامج نفسه لكي يعمل، (2) إعداداتك وحساباتك المسجلة لكي يفتح وكأنه جهازك القديم، (3) الملفات المؤقتة الثقيلة التي توفر عليك إعادة التحميل.'
              : 'Think of any app in 3 parts: (1) the program itself so it launches, (2) your saved settings & logins so it remembers everything, and (3) downloaded caches to avoid re-downloading gigabytes.'
          }
          tech="Layers split capture into RUNTIME (installDir), MEMORY (AppData/HKCU subkeys & ENV tokens), CACHE (pub-cache/Gradle/npm heavy dirs), and LINKED sibling SDKs with glob exclusions applied pre-compression."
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

      {/* Per-App Granular Memory Subkeys */}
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
              return (
                <div
                  key={fp.appId}
                  className="rounded-xl border border-[var(--surface-border,#DDE7F3)] p-3.5 space-y-2.5"
                >
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <div className="flex items-center gap-2 min-w-0">
                      <span className="text-xs sm:text-sm font-bold text-[var(--color-title,#0E284D)] truncate">
                        {fp.appName}
                      </span>
                      <Badge variant="neutral" className="tabular-nums">
                        {selectedSet.size}/{fp.memoryItems.length}
                      </Badge>
                    </div>
                    {fp.memoryItems.length > 0 && (
                      <div className="flex items-center gap-1.5">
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
                      </div>
                    )}
                  </div>

                  {fp.memoryItems.length === 0 ? (
                    <p className="text-xs text-[var(--color-muted,#475E7A)]">
                      {copy.step2.noMemoryItems}
                    </p>
                  ) : (
                    <div className="grid grid-cols-1 md:grid-cols-2 gap-2">
                      {fp.memoryItems.map((item) => {
                        const checked = selectedSet.has(item.subkey);
                        return (
                          <label
                            key={`${fp.appId}-${item.subkey}`}
                            className={`flex items-start justify-between gap-2.5 p-2.5 rounded-xl border cursor-pointer transition-colors ${
                              checked
                                ? 'border-[#00A0FF]/45 bg-[#00A0FF]/[0.06]'
                                : 'border-[var(--surface-border,#DDE7F3)] hover:bg-slate-500/5'
                            }`}
                          >
                            <div className="flex items-start gap-2 min-w-0 flex-1">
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
                                </div>
                                <p
                                  dir="ltr"
                                  className="text-[10px] font-mono text-[var(--color-muted,#475E7A)] truncate mt-0.5"
                                  title={item.path}
                                >
                                  {item.path}
                                </p>
                              </div>
                            </div>
                            <span className="text-[11px] font-bold tabular-nums text-[var(--color-muted,#475E7A)] shrink-0">
                              <BidiBytes bytes={item.sizeBytes} lang={language} />
                            </span>
                          </label>
                        );
                      })}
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
