import React, { useMemo, useState } from 'react';
import { open } from '@tauri-apps/plugin-dialog';
import {
  AppWindow,
  Boxes,
  Check,
  FolderPlus,
  KeyRound,
  Link2,
  PackagePlus,
  Plus,
  Search,
  Terminal,
  Trash2,
  X,
} from 'lucide-react';
import { Badge, Button, Card, EmptyState, Input, Modal, Switch } from '@/shared/ui';
import { isTauriRuntime } from '@/core/ipc/cloneboxApi';
import { useUIStore } from '@/core/store/useUIStore';
import { useJobStore } from '@/core/store/useJobStore';
import type {
  CustomAppEntry,
  DevStack,
  InstalledApp,
  PortabilityAssessment,
} from '@/types/clonebox';
import { BidiBytes } from '@/shared/utils/format';
import { CustomAppModal } from '@/features/explorer/CustomAppModal';
import { getPortabilityVerdictMeta } from '@/core/i18n/portabilityMessages';
import { getPortabilityTierMeta } from '@/features/explorer/utils';
import { getPackCopy, normalizeIconSrc } from './utils';

export interface CatalogItem {
  id: string;
  name: string;
  version?: string;
  subtitle: string;
  sizeBytes: number;
  iconBase64?: string;
  kind: 'app' | 'stack';
  linkedIds: string[];
  portability?: PortabilityAssessment;
}

interface StepComponentsProps {
  selectedAppIds: string[];
  onChangeSelectedAppIds: (ids: string[]) => void;
  includeLinkedComponents: boolean;
  onToggleIncludeLinked: (val: boolean) => void;
  suggestedLinkedIds: string[];
  extraPaths: string[];
  onChangeExtraPaths: (paths: string[]) => void;
  extraRegistryKeys: string[];
  onChangeExtraRegistryKeys: (keys: string[]) => void;
  extraEnvVars: string[];
  onChangeExtraEnvVars: (vars: string[]) => void;
  installedApps: InstalledApp[];
  devStacks: DevStack[];
  isLoadingCatalog: boolean;
  onAddCustomApp?: (app: CustomAppEntry) => Promise<void>;
  isAddingCustomApp?: boolean;
}

export const StepComponents: React.FC<StepComponentsProps> = ({
  selectedAppIds,
  onChangeSelectedAppIds,
  includeLinkedComponents,
  onToggleIncludeLinked,
  suggestedLinkedIds,
  extraPaths,
  onChangeExtraPaths,
  extraRegistryKeys,
  onChangeExtraRegistryKeys,
  extraEnvVars,
  onChangeExtraEnvVars,
  installedApps,
  devStacks,
  isLoadingCatalog,
  onAddCustomApp,
  isAddingCustomApp = false,
}) => {
  const language = useUIStore((s) => s.language);
  const addToast = useJobStore((s) => s.addToast);
  const copy = getPackCopy(language);

  const [pickerOpen, setPickerOpen] = useState(false);
  const [customAppOpen, setCustomAppOpen] = useState(false);
  const [pickerTab, setPickerTab] = useState<'apps' | 'stacks'>('apps');
  const [pickerSearch, setPickerSearch] = useState('');

  const [folderInput, setFolderInput] = useState('');
  const [regInput, setRegInput] = useState('');
  const [envInput, setEnvInput] = useState('');

  const catalogMap = useMemo(() => {
    const map = new Map<string, CatalogItem>();
    for (const app of installedApps) {
      map.set(app.id, {
        id: app.id,
        name: app.name,
        version: app.version,
        subtitle: app.installLocation || app.publisher || '',
        sizeBytes: app.estimatedSizeBytes || 0,
        iconBase64: app.iconBase64,
        kind: 'app',
        linkedIds: app.linkedAppIds || [],
      });
    }
    for (const stack of devStacks) {
      const sizeBytes = stack.heavyDirs.reduce((acc, d) => acc + (d.sizeBytes || 0), 0);
      map.set(stack.id, {
        id: stack.id,
        name: stack.name,
        version: stack.version,
        subtitle: stack.rootPath || stack.description,
        sizeBytes,
        kind: 'stack',
        linkedIds: stack.linkedStackIds || [],
        portability: stack.portability,
      });
    }
    return map;
  }, [installedApps, devStacks]);

  const toggleAppId = (id: string) => {
    if (selectedAppIds.includes(id)) {
      onChangeSelectedAppIds(selectedAppIds.filter((item) => item !== id));
    } else {
      onChangeSelectedAppIds([...selectedAppIds, id]);
    }
  };

  const handleBrowseFolder = async () => {
    if (!isTauriRuntime()) {
      addToast({
        title: language === 'ar' ? 'بيئة سطح المكتب مطلوبة' : 'Desktop runtime required',
        description:
          language === 'ar'
            ? 'يمكنك كتابة مسار المجلد يدوياً في الحقل المجاور عند المعاينة في المتصفح.'
            : 'Type the folder path manually when previewing outside Tauri.',
        variant: 'info',
      });
      return;
    }
    try {
      const result = await open({
        directory: true,
        multiple: true,
        title: copy.step1.browseFolder,
      });
      if (!result) return;
      const picked = Array.isArray(result) ? result : [result];
      const merged = Array.from(new Set([...extraPaths, ...picked.map((p) => p.trim()).filter(Boolean)]));
      onChangeExtraPaths(merged);
    } catch (err) {
      addToast({
        title: language === 'ar' ? 'تعذر اختيار المجلد' : 'Folder picker failed',
        description: err instanceof Error ? err.message : String(err),
        variant: 'danger',
      });
    }
  };

  const addManualItem = (
    value: string,
    list: string[],
    onUpdate: (next: string[]) => void,
    clear: () => void
  ) => {
    const trimmed = value.trim();
    if (!trimmed) return;
    if (!list.includes(trimmed)) {
      onUpdate([...list, trimmed]);
    }
    clear();
  };

  const filteredPickerApps = useMemo(() => {
    const q = pickerSearch.trim().toLowerCase();
    return installedApps.filter(
      (a) =>
        !q ||
        a.name.toLowerCase().includes(q) ||
        a.publisher.toLowerCase().includes(q) ||
        a.installLocation.toLowerCase().includes(q)
    );
  }, [installedApps, pickerSearch]);

  const filteredPickerStacks = useMemo(() => {
    const q = pickerSearch.trim().toLowerCase();
    return devStacks.filter(
      (s) =>
        !q ||
        s.name.toLowerCase().includes(q) ||
        s.description.toLowerCase().includes(q) ||
        (s.rootPath ?? '').toLowerCase().includes(q)
    );
  }, [devStacks, pickerSearch]);

  return (
    <div className="space-y-4">
      {/* Selected Apps & Stacks Card */}
      <Card className="p-4 sm:p-5 space-y-4">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex items-center gap-2">
            <PackagePlus className="w-4 h-4 text-[var(--color-primary,#00A0FF)]" />
            <h2 className="text-sm font-bold text-[var(--color-title,#0E284D)]">
              {copy.step1.selectedAppsTitle} ({selectedAppIds.length})
            </h2>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            {onAddCustomApp && (
              <Button variant="outline" size="sm" onClick={() => setCustomAppOpen(true)}>
                <Plus className="w-3.5 h-3.5" />
                <span>{copy.step1.addCustomAppBtn}</span>
              </Button>
            )}
            <Button variant="primary" size="sm" onClick={() => setPickerOpen(true)}>
              <Plus className="w-3.5 h-3.5" />
              <span>{copy.step1.addAppsBtn}</span>
            </Button>
          </div>
        </div>

        {selectedAppIds.length === 0 ? (
          <EmptyState
            icon={PackagePlus}
            title={copy.step1.noSelectedTitle}
            description={copy.step1.noSelectedDesc}
            action={
              <div className="flex flex-wrap items-center justify-center gap-2">
                <Button variant="outline" size="sm" onClick={() => setPickerOpen(true)}>
                  <Plus className="w-3.5 h-3.5" />
                  <span>{copy.step1.addAppsBtn}</span>
                </Button>
                {onAddCustomApp && (
                  <Button variant="primary" size="sm" onClick={() => setCustomAppOpen(true)}>
                    <Plus className="w-3.5 h-3.5" />
                    <span>{copy.step1.addCustomAppBtn}</span>
                  </Button>
                )}
              </div>
            }
          />
        ) : (
          <div className="grid grid-cols-1 md:grid-cols-2 gap-2.5">
            {selectedAppIds.map((id) => {
              const info = catalogMap.get(id);
              const iconSrc = normalizeIconSrc(info?.iconBase64);
              return (
                <div
                  key={id}
                  className="rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/50 dark:bg-slate-900/40 p-3 flex items-center justify-between gap-2.5 min-w-0"
                >
                  <div className="flex items-center gap-2.5 min-w-0 flex-1">
                    <div className="w-9 h-9 rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--surface-card,#FFFFFF)] flex items-center justify-center shrink-0 overflow-hidden p-1">
                      {iconSrc ? (
                        <img src={iconSrc} alt={info?.name || id} className="w-full h-full object-contain" />
                      ) : info?.kind === 'stack' ? (
                        <Boxes className="w-4 h-4 text-[var(--color-primary,#00A0FF)]" />
                      ) : (
                        <AppWindow className="w-4 h-4 text-[var(--color-primary,#00A0FF)]" />
                      )}
                    </div>
                    <div className="min-w-0 flex-1">
                      <div className="flex flex-wrap items-center gap-1.5 min-w-0">
                        <span className="text-xs font-bold text-[var(--color-title,#0E284D)] truncate">
                          {info?.name || id}
                        </span>
                        {info?.version && <Badge variant="neutral">v{info.version}</Badge>}
                        {(() => {
                          const tierMeta = getPortabilityTierMeta(info?.portability, language);
                          const verdictMeta = getPortabilityVerdictMeta(
                            info?.portability?.verdict,
                            language
                          );
                          return (
                            <>
                              {tierMeta && (
                                <Badge variant={tierMeta.variant} className="text-[10px]">
                                  {tierMeta.label}
                                </Badge>
                              )}
                              {verdictMeta && (
                                <Badge variant={verdictMeta.badgeVariant} className="text-[10px]">
                                  {verdictMeta.recommendationLabel}
                                  {verdictMeta.rangeLabel ? ` (${verdictMeta.rangeLabel})` : ''}
                                </Badge>
                              )}
                            </>
                          );
                        })()}
                      </div>
                      <p
                        dir="ltr"
                        className="text-[10px] font-mono text-[var(--color-muted,#475E7A)] truncate mt-0.5"
                      >
                        {info?.subtitle || id}
                      </p>
                    </div>
                  </div>

                  <div className="flex items-center gap-2 shrink-0">
                    {info && info.sizeBytes > 0 && (
                      <Badge variant="neutral" className="tabular-nums">
                        <BidiBytes bytes={info.sizeBytes} lang={language} />
                      </Badge>
                    )}
                    <button
                      type="button"
                      onClick={() => toggleAppId(id)}
                      aria-label={`Remove ${info?.name || id}`}
                      className="p-1.5 rounded-lg text-[var(--color-muted,#475E7A)] hover:text-rose-500 hover:bg-rose-500/10 transition-colors"
                    >
                      <Trash2 className="w-3.5 h-3.5" />
                    </button>
                  </div>
                </div>
              );
            })}
          </div>
        )}
      </Card>

      {/* Auto-suggested Linked Dependencies */}
      {suggestedLinkedIds.length > 0 && (
        <Card className="p-4 sm:p-5 border-[#00A0FF]/35 bg-[#00A0FF]/[0.04] space-y-3">
          <div className="flex flex-col sm:flex-row sm:items-center justify-between gap-3">
            <div className="flex items-start gap-2.5 min-w-0">
              <div className="w-8 h-8 rounded-xl bg-[#00A0FF]/15 text-[var(--color-primary,#00A0FF)] flex items-center justify-center shrink-0">
                <Link2 className="w-4 h-4" />
              </div>
              <div className="min-w-0">
                <h3 className="text-xs sm:text-sm font-bold text-[var(--color-title,#0E284D)]">
                  {copy.step1.linkedTitle} ({suggestedLinkedIds.length})
                </h3>
                <p className="text-xs text-[var(--color-muted,#475E7A)] mt-0.5">
                  {copy.step1.linkedDesc}
                </p>
              </div>
            </div>

            <Switch
              checked={includeLinkedComponents}
              onChange={onToggleIncludeLinked}
              label={copy.step1.includeLinkedToggle}
              className="shrink-0"
            />
          </div>

          <div className="flex flex-wrap gap-2">
            {suggestedLinkedIds.map((depId) => {
              const info = catalogMap.get(depId);
              const iconSrc = normalizeIconSrc(info?.iconBase64);
              return (
                <div
                  key={depId}
                  className="inline-flex items-center gap-1.5 px-2.5 py-1 rounded-xl border border-[#00A0FF]/30 bg-[var(--surface-card,#FFFFFF)] text-xs"
                >
                  <span className="w-5 h-5 rounded-md border border-[var(--surface-border,#DDE7F3)] flex items-center justify-center overflow-hidden bg-[var(--surface-card,#FFFFFF)] shrink-0 p-0.5">
                    {iconSrc ? (
                      <img src={iconSrc} alt={info?.name || depId} className="w-full h-full object-contain" />
                    ) : info?.kind === 'stack' ? (
                      <Boxes className="w-3 h-3 text-[var(--color-primary,#00A0FF)]" />
                    ) : (
                      <AppWindow className="w-3 h-3 text-[var(--color-primary,#00A0FF)]" />
                    )}
                  </span>
                  <span className="font-semibold text-[var(--color-title,#0E284D)]">
                    {info?.name || depId}
                  </span>
                  <button
                    type="button"
                    onClick={() => toggleAppId(depId)}
                    className="text-[11px] font-bold text-[var(--color-primary,#00A0FF)] hover:underline"
                  >
                    + {copy.step1.addSuggested}
                  </button>
                </div>
              );
            })}
          </div>
        </Card>
      )}

      {/* Manual Extra Additions: Folders, Registry Keys, ENV Vars */}
      <div className="grid grid-cols-1 lg:grid-cols-3 gap-4">
        {/* Extra Folders */}
        <Card className="p-4 space-y-3 min-w-0">
          <div className="flex items-center justify-between gap-2">
            <div className="flex items-center gap-2 min-w-0">
              <FolderPlus className="w-4 h-4 text-[var(--color-primary,#00A0FF)] shrink-0" />
              <h3 className="text-xs font-bold text-[var(--color-title,#0E284D)] truncate">
                {copy.step1.extraFoldersTitle}
              </h3>
            </div>
            <Button variant="outline" size="sm" onClick={() => void handleBrowseFolder()}>
              {copy.step1.browseFolder}
            </Button>
          </div>

          <div className="flex items-center gap-1.5">
            <Input
              dir="ltr"
              value={folderInput}
              onChange={(e) => setFolderInput(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'Enter') {
                  e.preventDefault();
                  addManualItem(folderInput, extraPaths, onChangeExtraPaths, () =>
                    setFolderInput('')
                  );
                }
              }}
              placeholder={copy.step1.addFolderPlaceholder}
              className="h-9 text-xs font-mono"
            />
            <Button
              variant="secondary"
              size="sm"
              onClick={() =>
                addManualItem(folderInput, extraPaths, onChangeExtraPaths, () =>
                  setFolderInput('')
                )
              }
            >
              {copy.step1.addBtn}
            </Button>
          </div>

          <ChipList
            items={extraPaths}
            onRemove={(idx) =>
              onChangeExtraPaths(extraPaths.filter((_, i) => i !== idx))
            }
          />
        </Card>

        {/* Extra Registry Keys */}
        <Card className="p-4 space-y-3 min-w-0">
          <div className="flex items-center gap-2">
            <KeyRound className="w-4 h-4 text-[var(--color-primary,#00A0FF)] shrink-0" />
            <h3 className="text-xs font-bold text-[var(--color-title,#0E284D)] truncate">
              {copy.step1.extraRegistryTitle}
            </h3>
          </div>

          <div className="flex items-center gap-1.5">
            <Input
              dir="ltr"
              value={regInput}
              onChange={(e) => setRegInput(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'Enter') {
                  e.preventDefault();
                  addManualItem(regInput, extraRegistryKeys, onChangeExtraRegistryKeys, () =>
                    setRegInput('')
                  );
                }
              }}
              placeholder={copy.step1.registryPlaceholder}
              className="h-9 text-xs font-mono"
            />
            <Button
              variant="secondary"
              size="sm"
              onClick={() =>
                addManualItem(regInput, extraRegistryKeys, onChangeExtraRegistryKeys, () =>
                  setRegInput('')
                )
              }
            >
              {copy.step1.addBtn}
            </Button>
          </div>

          <ChipList
            items={extraRegistryKeys}
            onRemove={(idx) =>
              onChangeExtraRegistryKeys(extraRegistryKeys.filter((_, i) => i !== idx))
            }
          />
        </Card>

        {/* Extra ENV Vars */}
        <Card className="p-4 space-y-3 min-w-0">
          <div className="flex items-center gap-2">
            <Terminal className="w-4 h-4 text-[var(--color-primary,#00A0FF)] shrink-0" />
            <h3 className="text-xs font-bold text-[var(--color-title,#0E284D)] truncate">
              {copy.step1.extraEnvTitle}
            </h3>
          </div>

          <div className="flex items-center gap-1.5">
            <Input
              dir="ltr"
              value={envInput}
              onChange={(e) => setEnvInput(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'Enter') {
                  e.preventDefault();
                  addManualItem(envInput, extraEnvVars, onChangeExtraEnvVars, () =>
                    setEnvInput('')
                  );
                }
              }}
              placeholder={copy.step1.envPlaceholder}
              className="h-9 text-xs font-mono"
            />
            <Button
              variant="secondary"
              size="sm"
              onClick={() =>
                addManualItem(envInput, extraEnvVars, onChangeExtraEnvVars, () =>
                  setEnvInput('')
                )
              }
            >
              {copy.step1.addBtn}
            </Button>
          </div>

          <ChipList
            items={extraEnvVars}
            onRemove={(idx) =>
              onChangeExtraEnvVars(extraEnvVars.filter((_, i) => i !== idx))
            }
          />
        </Card>
      </div>

      {/* App / Stack Picker Modal */}
      <Modal
        open={pickerOpen}
        onClose={() => setPickerOpen(false)}
        size="lg"
        title={copy.step1.pickerTitle}
        footer={
          <Button variant="primary" size="sm" onClick={() => setPickerOpen(false)}>
            <Check className="w-3.5 h-3.5" />
            <span>
              {copy.step1.donePicking} ({selectedAppIds.length})
            </span>
          </Button>
        }
      >
        <div className="space-y-3">
          <div className="flex flex-col sm:flex-row sm:items-center gap-2">
            <div className="relative flex-1">
              <Search className="w-4 h-4 text-[var(--color-muted,#475E7A)] absolute top-1/2 -translate-y-1/2 start-3 pointer-events-none" />
              <Input
                value={pickerSearch}
                onChange={(e) => setPickerSearch(e.target.value)}
                placeholder={copy.step1.pickerSearch}
                className="ps-9 h-9 text-xs"
              />
            </div>
            <div className="inline-flex p-1 rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)] shrink-0">
              <button
                type="button"
                onClick={() => setPickerTab('apps')}
                className={`px-3 py-1 rounded-lg text-xs font-bold ${
                  pickerTab === 'apps'
                    ? 'bg-[var(--color-primary,#00A0FF)] text-white'
                    : 'text-[var(--color-muted,#475E7A)]'
                }`}
              >
                {copy.step1.pickerAppsTab} ({installedApps.length})
              </button>
              <button
                type="button"
                onClick={() => setPickerTab('stacks')}
                className={`px-3 py-1 rounded-lg text-xs font-bold ${
                  pickerTab === 'stacks'
                    ? 'bg-[var(--color-primary,#00A0FF)] text-white'
                    : 'text-[var(--color-muted,#475E7A)]'
                }`}
              >
                {copy.step1.pickerStacksTab} ({devStacks.length})
              </button>
            </div>
          </div>

          {isLoadingCatalog ? (
            <div className="py-10 flex items-center justify-center">
              <div className="w-7 h-7 rounded-full border-2 border-[#00A0FF] border-t-transparent animate-spin" />
            </div>
          ) : pickerTab === 'apps' ? (
            <div className="max-h-80 overflow-y-auto space-y-1.5 pr-1">
              {filteredPickerApps.map((app) => {
                const selected = selectedAppIds.includes(app.id);
                const iconSrc = normalizeIconSrc(app.iconBase64);
                return (
                  <label
                    key={app.id}
                    className={`flex items-center justify-between gap-2.5 p-2.5 rounded-xl border cursor-pointer transition-colors ${
                      selected
                        ? 'border-[#00A0FF]/50 bg-[#00A0FF]/10'
                        : 'border-[var(--surface-border,#DDE7F3)] hover:bg-slate-500/5'
                    }`}
                  >
                    <div className="flex items-center gap-2.5 min-w-0">
                      <input
                        type="checkbox"
                        checked={selected}
                        onChange={() => toggleAppId(app.id)}
                        className="w-4 h-4 accent-[#00A0FF] shrink-0"
                      />
                      <div className="w-8 h-8 rounded-lg border border-[var(--surface-border,#DDE7F3)] bg-[var(--surface-card,#FFFFFF)] flex items-center justify-center overflow-hidden p-0.5 shrink-0">
                        {iconSrc ? (
                          <img src={iconSrc} alt={app.name} className="w-full h-full object-contain" />
                        ) : (
                          <AppWindow className="w-4 h-4 text-[#00A0FF]" />
                        )}
                      </div>
                      <div className="min-w-0">
                        <p className="text-xs font-bold truncate">{app.name}</p>
                        <p className="text-[10px] text-[var(--color-muted,#475E7A)] truncate">
                          {app.publisher} {app.version ? `• v${app.version}` : ''}
                        </p>
                      </div>
                    </div>
                    <Badge variant="neutral" className="shrink-0 tabular-nums">
                      <BidiBytes bytes={app.estimatedSizeBytes} lang={language} />
                    </Badge>
                  </label>
                );
              })}
              {filteredPickerApps.length === 0 && (
                <p className="py-8 text-center text-xs text-[var(--color-muted,#475E7A)]">
                  {language === 'ar' ? 'لا توجد برامج مطابقة' : 'No matching apps'}
                </p>
              )}
            </div>
          ) : (
            <div className="max-h-80 overflow-y-auto space-y-1.5 pr-1">
              {filteredPickerStacks.map((stack) => {
                const selected = selectedAppIds.includes(stack.id);
                return (
                  <label
                    key={stack.id}
                    className={`flex items-center justify-between gap-2.5 p-2.5 rounded-xl border cursor-pointer transition-colors ${
                      selected
                        ? 'border-[#00A0FF]/50 bg-[#00A0FF]/10'
                        : 'border-[var(--surface-border,#DDE7F3)] hover:bg-slate-500/5'
                    }`}
                  >
                    <div className="flex items-center gap-2.5 min-w-0">
                      <input
                        type="checkbox"
                        checked={selected}
                        onChange={() => toggleAppId(stack.id)}
                        className="w-4 h-4 accent-[#00A0FF] shrink-0"
                      />
                      <div className="w-8 h-8 rounded-lg border border-[var(--surface-border,#DDE7F3)] bg-[var(--surface-card,#FFFFFF)] flex items-center justify-center overflow-hidden p-0.5 shrink-0">
                        <Boxes className="w-4 h-4 text-[#00A0FF]" />
                      </div>
                      <div className="min-w-0">
                        <p className="text-xs font-bold truncate">{stack.name}</p>
                        <p className="text-[10px] text-[var(--color-muted,#475E7A)] truncate">
                          {stack.rootPath || stack.description}
                        </p>
                      </div>
                    </div>
                    <div className="flex flex-wrap items-center justify-end gap-1.5 shrink-0">
                      {(() => {
                        const tierMeta = getPortabilityTierMeta(stack.portability, language);
                        const verdictMeta = getPortabilityVerdictMeta(
                          stack.portability?.verdict,
                          language
                        );
                        return stack.detected ? (
                          <>
                            {tierMeta && (
                              <Badge variant={tierMeta.variant}>{tierMeta.label}</Badge>
                            )}
                            {verdictMeta && (
                              <Badge variant={verdictMeta.badgeVariant} className="text-[10px]">
                                {verdictMeta.recommendationLabel}
                              </Badge>
                            )}
                          </>
                        ) : null;
                      })()}
                      <Badge variant={stack.detected ? 'success' : 'neutral'} className="shrink-0">
                        {stack.detected
                          ? language === 'ar'
                            ? 'مكتشفة'
                            : 'Detected'
                          : language === 'ar'
                            ? 'غير مكتشفة'
                            : 'Not Detected'}
                      </Badge>
                    </div>
                  </label>
                );
              })}
            </div>
          )}
        </div>
      </Modal>

      {onAddCustomApp && (
        <CustomAppModal
          openModal={customAppOpen}
          onClose={() => setCustomAppOpen(false)}
          onSave={onAddCustomApp}
          isSaving={isAddingCustomApp}
        />
      )}
    </div>
  );
};

function ChipList({
  items,
  onRemove,
}: {
  items: string[];
  onRemove: (idx: number) => void;
}) {
  if (items.length === 0) return null;
  return (
    <div className="flex flex-wrap gap-1.5 pt-1">
      {items.map((item, idx) => (
        <span
          key={`${item}-${idx}`}
          dir="ltr"
          className="inline-flex items-center gap-1.5 px-2.5 py-1 rounded-lg border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/80 dark:bg-slate-900/60 text-[11px] font-mono text-[var(--color-title,#0E284D)] max-w-full"
        >
          <span className="truncate max-w-[220px]" title={item}>
            {item}
          </span>
          <button
            type="button"
            onClick={() => onRemove(idx)}
            className="text-[var(--color-muted,#475E7A)] hover:text-rose-500 shrink-0"
          >
            <X className="w-3 h-3" />
          </button>
        </span>
      ))}
    </div>
  );
}
