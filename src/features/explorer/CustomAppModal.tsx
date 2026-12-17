import React, { useState } from 'react';
import { open } from '@tauri-apps/plugin-dialog';
import {
  AppWindow,
  Check,
  Database,
  FileCode2,
  FolderOpen,
  Gamepad2,
  KeyRound,
  Layers,
  Loader2,
  Plus,
  Search,
  Sparkles,
  Trash2,
  X,
} from 'lucide-react';
import { Badge, Button, Card, Input, Modal, PlainTechHint } from '@/shared/ui';
import { cloneboxApi } from '@/core/ipc/cloneboxApi';
import { useUIStore } from '@/core/store/useUIStore';
import { useJobStore } from '@/core/store/useJobStore';
import { BidiBytes } from '@/shared/utils/format';
import type {
  CustomAppEntry,
  CustomAppProbeResult,
  CustomLayerPath,
  SmartAppGroup,
} from '@/types/clonebox';
import { getSmartGroupLabel, normalizeIconSrc } from './utils';

export interface CustomAppModalProps {
  openModal: boolean;
  onClose: () => void;
  onSave: (app: CustomAppEntry) => Promise<void>;
  isSaving?: boolean;
}

const ENGINE_LABELS: Record<string, { ar: string; en: string }> = {
  steam: { ar: 'Steam', en: 'Steam' },
  goldberg: { ar: 'Goldberg Emu', en: 'Goldberg Emu' },
  codex: { ar: 'CODEX', en: 'CODEX' },
  rune: { ar: 'RUNE', en: 'RUNE' },
  empress: { ar: 'EMPRESS', en: 'EMPRESS' },
  tenoke: { ar: 'TENOKE', en: 'TENOKE' },
  flt: { ar: 'FLT', en: 'FLT' },
  onlinefix: { ar: 'OnlineFix', en: 'OnlineFix' },
  unreal: { ar: 'Unreal Engine', en: 'Unreal Engine' },
  unity: { ar: 'Unity Engine', en: 'Unity Engine' },
  portable: { ar: 'تطبيق محمول (Portable)', en: 'Portable App' },
};

export const CustomAppModal: React.FC<CustomAppModalProps> = ({
  openModal,
  onClose,
  onSave,
  isSaving = false,
}) => {
  const language = useUIStore((s) => s.language);
  const addToast = useJobStore((s) => s.addToast);
  const isRtl = language === 'ar';

  const [sourcePath, setSourcePath] = useState('');
  const [probing, setProbing] = useState(false);
  const [probeError, setProbeError] = useState<string | null>(null);
  const [probeResult, setProbeResult] = useState<CustomAppProbeResult | null>(null);

  // Editable draft fields populated from probeResult.suggestedApp
  const [draft, setDraft] = useState<CustomAppEntry | null>(null);
  const [customPathSizes, setCustomPathSizes] = useState<Record<string, number>>({});

  // Inline custom memory/cache path inputs
  const [newPathLabel, setNewPathLabel] = useState('');
  const [newPathValue, setNewPathValue] = useState('');
  const [newPathKind, setNewPathKind] = useState<'memory' | 'cache'>('memory');

  const resetModalState = () => {
    setSourcePath('');
    setProbing(false);
    setProbeError(null);
    setProbeResult(null);
    setDraft(null);
    setCustomPathSizes({});
    setNewPathLabel('');
    setNewPathValue('');
    setNewPathKind('memory');
  };

  const handleClose = () => {
    resetModalState();
    onClose();
  };

  const runProbe = async (targetPath: string) => {
    const clean = targetPath.trim();
    if (!clean) return;
    setProbing(true);
    setProbeError(null);
    try {
      const res = await cloneboxApi.probeCustomAppSource({ path: clean });
      setProbeResult(res);
      setDraft({
        ...res.suggestedApp,
        customMemoryPaths: [...(res.suggestedApp.customMemoryPaths ?? [])],
        excludedAutoPaths: [...(res.suggestedApp.excludedAutoPaths ?? [])],
        extraRegistryKeys: [...(res.suggestedApp.extraRegistryKeys ?? [])],
        extraEnvVars: [...(res.suggestedApp.extraEnvVars ?? [])],
      });
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      setProbeError(msg);
      addToast({
        title: isRtl ? 'تعذر فحص المصدر' : 'Source probe failed',
        description: msg,
        variant: 'danger',
      });
    } finally {
      setProbing(false);
    }
  };

  const handleSelectExe = async () => {
    try {
      const picked = await open({
        multiple: false,
        directory: false,
        filters: [{ name: 'Executable', extensions: ['exe'] }],
        title: isRtl ? 'اختر ملف التشغيل (.exe)' : 'Select Executable (.exe)',
      });
      if (typeof picked === 'string' && picked.trim()) {
        setSourcePath(picked.trim());
        await runProbe(picked.trim());
      }
    } catch {
      // Cancelled or unavailable outside Tauri
    }
  };

  const handleSelectFolder = async () => {
    try {
      const picked = await open({
        multiple: false,
        directory: true,
        title: isRtl ? 'اختر مجلد اللعبة / البرنامج' : 'Select App / Game Folder',
      });
      if (typeof picked === 'string' && picked.trim()) {
        setSourcePath(picked.trim());
        await runProbe(picked.trim());
      }
    } catch {
      // Cancelled or unavailable outside Tauri
    }
  };

  const handleBrowseExtraLayerPath = async () => {
    try {
      const picked = await open({
        multiple: false,
        directory: true,
        title: isRtl ? 'اختر مجلد الحفظ أو الكاش' : 'Select Save or Cache Folder',
      });
      if (typeof picked === 'string' && picked.trim()) {
        setNewPathValue(picked.trim());
        if (!newPathLabel.trim()) {
          const segments = picked.trim().split(/[\\/]/).filter(Boolean);
          setNewPathLabel(segments[segments.length - 1] || 'Custom Saves');
        }
      }
    } catch {
      // Cancelled or unavailable
    }
  };

  const handleAddCustomLayerPath = async () => {
    if (!draft) return;
    const cleanPath = newPathValue.trim();
    if (!cleanPath) return;
    const label =
      newPathLabel.trim() ||
      cleanPath.split(/[\\/]/).filter(Boolean).pop() ||
      (newPathKind === 'memory' ? 'Custom Saves' : 'Custom Cache');
    const slug = `${newPathKind}_${Date.now().toString(36)}`;
    const nextEntry: CustomLayerPath = {
      subkey: slug,
      label,
      path: cleanPath,
      kind: newPathKind,
    };

    setDraft((prev) =>
      prev
        ? {
            ...prev,
            customMemoryPaths: [...prev.customMemoryPaths, nextEntry],
          }
        : prev
    );
    setNewPathLabel('');
    setNewPathValue('');

    try {
      const bytes = await cloneboxApi.measurePathSize({ path: cleanPath });
      if (Number.isFinite(bytes)) {
        setCustomPathSizes((prev) => ({ ...prev, [cleanPath]: bytes }));
      }
    } catch {
      // Ignore size measurement errors in preview/mock
    }
  };

  const toggleExcludeAutoPath = (autoPath: string) => {
    if (!draft) return;
    const lower = autoPath.toLowerCase();
    const exists = draft.excludedAutoPaths.some((p) => p.toLowerCase() === lower);
    setDraft({
      ...draft,
      excludedAutoPaths: exists
        ? draft.excludedAutoPaths.filter((p) => p.toLowerCase() !== lower)
        : [...draft.excludedAutoPaths, autoPath],
    });
  };

  const handleRemoveCustomLayerPath = (idx: number) => {
    if (!draft) return;
    setDraft({
      ...draft,
      customMemoryPaths: draft.customMemoryPaths.filter((_, i) => i !== idx),
    });
  };

  const handleSave = async () => {
    if (!draft || !draft.name.trim() || !draft.installLocation.trim()) return;
    await onSave({
      ...draft,
      name: draft.name.trim(),
      publisher: draft.publisher.trim(),
      version: draft.version.trim(),
    });
    resetModalState();
    onClose();
  };

  const iconSrc = normalizeIconSrc(draft?.iconBase64 || probeResult?.previewFootprint.iconBase64);
  const engineKey = (draft?.engineHint || '').toLowerCase();
  const engineLabel =
    ENGINE_LABELS[engineKey]?.[isRtl ? 'ar' : 'en'] || draft?.engineHint || null;

  const autoMemoryItems = probeResult?.previewFootprint.memoryItems ?? [];
  const autoCacheItems = probeResult?.previewFootprint.cachePaths ?? [];
  const autoRegistryKeys = probeResult?.previewFootprint.registryKeys ?? [];

  return (
    <Modal
      open={openModal}
      onClose={handleClose}
      size="xl"
      title={isRtl ? 'إضافة لعبة أو برنامج من الجهاز' : 'Add App or Game from PC'}
      description={
        isRtl
          ? 'اختر ملف التشغيل (.exe) أو مجلد اللعبة/البرنامج المحمول ليفحصه CloneBox تلقائياً ويكتشف ملفات الحفظ والإعدادات والريجستري.'
          : 'Pick an .exe file or portable app/game folder to automatically probe its icon, engine, saves, caches, and registry footprint.'
      }
      footer={
        <div className="flex flex-wrap items-center justify-between gap-2 w-full">
          <Button variant="ghost" size="sm" onClick={handleClose}>
            {isRtl ? 'إلغاء' : 'Cancel'}
          </Button>
          <Button
            variant="primary"
            size="sm"
            loading={isSaving}
            disabled={!draft || !draft.name.trim() || probing}
            onClick={() => void handleSave()}
          >
            <Check className="w-3.5 h-3.5" />
            <span>{isRtl ? 'حفظ وإضافة للقائمة' : 'Save & Add to Catalog'}</span>
          </Button>
        </div>
      }
    >
      <div className="space-y-4">
        <PlainTechHint
          isRtl={isRtl}
          plain={
            isRtl
              ? 'مفيد للألعاب والتطبيقات المحمولة أو المثبتة يدوياً خارج سجل ويندوز: اختر ملف التشغيل أو المجلد، وسيتعرف CloneBox تلقائياً على مجلدات التخزين (مثل Documents و Saved Games و Goldberg/CODEX/RUNE).'
              : 'Great for portable apps or standalone games outside Windows Uninstall registry: pick the .exe or folder and CloneBox automatically locates Saved Games, Documents, LocalLow, and Steam/Emu save folders.'
          }
          tech="PE VersionInfo (ProductName/CompanyName/FileVersion) + high-res icon extraction + game INI/appid fingerprinting + deep path probing across Saved Games, Documents/My Games, Public Documents, Steam userdata, Scene/Emu, and in-folder save dirs."
        />

        {/* Dual Selection Buttons + Manual Path Input */}
        <Card className="p-3.5 space-y-3 bg-[var(--background,#F3F7FC)]/60 dark:bg-slate-900/40">
          <div className="flex flex-wrap gap-2">
            <Button
              type="button"
              variant="primary"
              size="sm"
              disabled={probing}
              onClick={() => void handleSelectExe()}
            >
              <FileCode2 className="w-4 h-4" />
              <span>{isRtl ? 'اختيار ملف تشغيل (.exe)' : 'Select Executable (.exe)'}</span>
            </Button>

            <Button
              type="button"
              variant="secondary"
              size="sm"
              disabled={probing}
              onClick={() => void handleSelectFolder()}
            >
              <FolderOpen className="w-4 h-4" />
              <span>{isRtl ? 'اختيار مجلد اللعبة / البرنامج' : 'Select App / Game Folder'}</span>
            </Button>
          </div>

          <div className="flex flex-col sm:flex-row items-stretch sm:items-center gap-2">
            <Input
              dir="ltr"
              value={sourcePath}
              onChange={(e) => setSourcePath(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'Enter') {
                  e.preventDefault();
                  void runProbe(sourcePath);
                }
              }}
              placeholder={
                isRtl
                  ? 'أو الصق مسار ملف .exe أو مجلد مثل D:\\Games\\MyGame'
                  : 'Or paste an .exe / folder path e.g. D:\\Games\\MyGame'
              }
              className="font-mono text-xs h-9"
            />
            <Button
              type="button"
              variant="outline"
              size="sm"
              loading={probing}
              disabled={!sourcePath.trim()}
              onClick={() => void runProbe(sourcePath)}
              className="shrink-0"
            >
              <Sparkles className="w-3.5 h-3.5" />
              <span>{isRtl ? 'فحص ذكي تلقائي' : 'Smart Auto-Probe'}</span>
            </Button>
          </div>

          {probeError && (
            <div className="rounded-xl border border-rose-500/35 bg-rose-500/10 px-3 py-2 text-xs text-rose-700 dark:text-rose-300 break-words">
              {probeError}
            </div>
          )}
        </Card>

        {probing && (
          <Card className="p-8 flex flex-col items-center justify-center gap-2.5 text-center">
            <Loader2 className="w-7 h-7 animate-spin text-[var(--color-primary,#00A0FF)]" />
            <p className="text-xs font-semibold text-[var(--color-muted,#475E7A)]">
              {isRtl
                ? 'جاري استخراج البيانات والبحث عن مسارات الحفظ والريجستري...'
                : 'Extracting metadata and probing save, cache & registry locations...'}
            </p>
          </Card>
        )}

        {/* Live Preview & Editable Metadata */}
        {!probing && draft && probeResult && (
          <div className="space-y-4">
            {/* App Summary & Engine Badges */}
            <Card className="p-4 space-y-3.5">
              <div className="flex flex-wrap items-start justify-between gap-3">
                <div className="flex items-center gap-3 min-w-0 flex-1">
                  <div className="w-12 h-12 rounded-2xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--surface-card,#FFFFFF)] flex items-center justify-center shrink-0 overflow-hidden p-1">
                    {iconSrc ? (
                      <img src={iconSrc} alt={draft.name} className="w-full h-full object-contain" />
                    ) : draft.appGroup === 'games' ? (
                      <Gamepad2 className="w-6 h-6 text-purple-500" />
                    ) : (
                      <AppWindow className="w-6 h-6 text-[var(--color-primary,#00A0FF)]" />
                    )}
                  </div>
                  <div className="min-w-0 flex-1">
                    <div className="flex flex-wrap items-center gap-1.5">
                      <span className="text-sm font-extrabold text-[var(--color-title,#0E284D)] truncate">
                        {draft.name}
                      </span>
                      {engineLabel && (
                        <Badge variant="primary">
                          <Sparkles className="w-3 h-3" />
                          <span>{engineLabel}</span>
                        </Badge>
                      )}
                      {draft.steamAppId && (
                        <Badge variant="neutral" className="font-mono">
                          Steam AppID: {draft.steamAppId}
                        </Badge>
                      )}
                      <Badge variant="success">
                        {getSmartGroupLabel(draft.appGroup, language)}
                      </Badge>
                    </div>
                    <p
                      dir="ltr"
                      className="text-[11px] font-mono text-[var(--color-muted,#475E7A)] truncate mt-1 selectable-text"
                      title={draft.installLocation}
                    >
                      {draft.installLocation}
                    </p>
                  </div>
                </div>

                <Badge variant="neutral" className="tabular-nums shrink-0">
                  <BidiBytes bytes={probeResult.previewFootprint.totalSizeBytes} lang={language} />
                </Badge>
              </div>

              {/* Editable Fields */}
              <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-4 gap-2.5 pt-2 border-t border-[var(--surface-border,#DDE7F3)]">
                <Input
                  label={isRtl ? 'الاسم *' : 'Name *'}
                  value={draft.name}
                  onChange={(e) => setDraft({ ...draft, name: e.target.value })}
                  className="h-9 text-xs"
                />
                <Input
                  label={isRtl ? 'الناشر / الاستوديو' : 'Publisher / Studio'}
                  value={draft.publisher}
                  onChange={(e) => setDraft({ ...draft, publisher: e.target.value })}
                  className="h-9 text-xs"
                />
                <Input
                  label={isRtl ? 'الإصدار' : 'Version'}
                  value={draft.version}
                  onChange={(e) => setDraft({ ...draft, version: e.target.value })}
                  className="h-9 text-xs"
                />
                <div className="space-y-1.5">
                  <label className="block text-xs font-semibold text-[var(--color-title,#0E284D)]">
                    {isRtl ? 'التصنيف' : 'Category Group'}
                  </label>
                  <select
                    value={draft.appGroup}
                    onChange={(e) =>
                      setDraft({ ...draft, appGroup: e.target.value as SmartAppGroup })
                    }
                    className="h-9 w-full rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/70 dark:bg-slate-900/70 px-3 text-xs font-semibold text-[var(--color-title,#0E284D)] focus:border-[var(--color-primary,#00A0FF)] focus:outline-none"
                  >
                    <option value="games">{isRtl ? 'الألعاب' : 'Games'}</option>
                    <option value="apps">{isRtl ? 'برامج عامة' : 'General Apps'}</option>
                    <option value="dev">{isRtl ? 'أدوات التطوير' : 'Dev Tools'}</option>
                    <option value="media_browsers">{isRtl ? 'متصفحات ووسائط' : 'Media & Web'}</option>
                    <option value="system">{isRtl ? 'برامج النظام' : 'System'}</option>
                  </select>
                </div>
              </div>

              {/* Primary EXE Dropdown if multiple EXEs detected */}
              {probeResult.detectedExes.length > 0 && (
                <div className="space-y-1.5">
                  <label className="block text-xs font-semibold text-[var(--color-title,#0E284D)]">
                    {isRtl
                      ? `ملف التشغيل الرئيسي (${probeResult.detectedExes.length} مكتشف)`
                      : `Primary Executable (${probeResult.detectedExes.length} detected)`}
                  </label>
                  <select
                    dir="ltr"
                    value={draft.executablePath || probeResult.detectedExes[0] || ''}
                    onChange={(e) => setDraft({ ...draft, executablePath: e.target.value })}
                    className="h-9 w-full rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/70 dark:bg-slate-900/70 px-3 font-mono text-xs text-[var(--color-title,#0E284D)] focus:border-[var(--color-primary,#00A0FF)] focus:outline-none"
                  >
                    {probeResult.detectedExes.map((exe) => (
                      <option key={exe} value={exe}>
                        {exe}
                      </option>
                    ))}
                  </select>
                </div>
              )}
            </Card>

            {/* Discovered Memory/Saves, Cache & Registry Breakdown */}
            <div className="grid grid-cols-1 lg:grid-cols-2 gap-3.5">
              {/* Memory / Saves */}
              <Card className="p-3.5 space-y-2.5 min-w-0">
                <div className="flex items-center justify-between gap-2">
                  <h4 className="text-xs font-bold text-[var(--color-title,#0E284D)] flex items-center gap-1.5">
                    <Database className="w-3.5 h-3.5 text-[var(--color-primary,#00A0FF)]" />
                    <span>
                      {isRtl ? 'مسارات الذاكرة والتخزين المكتشفة' : 'Discovered Memory & Saves'} (
                      {autoMemoryItems.length +
                        draft.customMemoryPaths.filter((p) => p.kind === 'memory').length}
                      )
                    </span>
                  </h4>
                </div>

                {autoMemoryItems.length === 0 &&
                draft.customMemoryPaths.filter((p) => p.kind === 'memory').length === 0 ? (
                  <p className="text-[11px] text-[var(--color-muted,#475E7A)] italic">
                    {isRtl
                      ? 'لم يتم العثور على مجلدات حفظ تلقائياً — يمكنك إضافة المسار يدوياً أدناه.'
                      : 'No automatic save folders found — add a custom path below if needed.'}
                  </p>
                ) : (
                  <div className="space-y-1.5 max-h-44 overflow-y-auto pe-1">
                    {autoMemoryItems.map((item) => {
                      const excluded = draft.excludedAutoPaths.some(
                        (p) => p.toLowerCase() === item.path.toLowerCase()
                      );
                      return (
                        <div
                          key={item.subkey}
                          className={`rounded-xl border p-2 flex items-center justify-between gap-2 ${
                            excluded
                              ? 'opacity-50 border-rose-500/30 bg-rose-500/5 line-through'
                              : 'border-[var(--surface-border,#DDE7F3)]'
                          }`}
                        >
                          <div className="min-w-0 flex-1">
                            <div className="flex items-center gap-1.5">
                              <span className="text-xs font-semibold truncate">{item.label}</span>
                              <Badge variant="neutral" className="text-[10px]">
                                {item.subkey}
                              </Badge>
                            </div>
                            <p
                              dir="ltr"
                              className="text-[10px] font-mono text-[var(--color-muted,#475E7A)] truncate"
                              title={item.path}
                            >
                              {item.path}
                            </p>
                          </div>
                          <div className="flex items-center gap-1.5 shrink-0">
                            <Badge variant="neutral" className="tabular-nums text-[10px]">
                              <BidiBytes bytes={item.sizeBytes} lang={language} />
                            </Badge>
                            <button
                              type="button"
                              onClick={() => toggleExcludeAutoPath(item.path)}
                              title={
                                excluded
                                  ? isRtl
                                    ? 'إعادة تضمين'
                                    : 'Restore path'
                                  : isRtl
                                    ? 'استبعاد'
                                    : 'Exclude path'
                              }
                              className="p-1 rounded hover:bg-rose-500/10 text-[var(--color-muted,#475E7A)] hover:text-rose-500"
                            >
                              {excluded ? <Plus className="w-3.5 h-3.5" /> : <X className="w-3.5 h-3.5" />}
                            </button>
                          </div>
                        </div>
                      );
                    })}

                    {draft.customMemoryPaths.map((cp, idx) =>
                      cp.kind === 'memory' ? (
                        <div
                          key={`${cp.path}-${idx}`}
                          className="rounded-xl border border-[#00A0FF]/40 bg-[#00A0FF]/[0.05] p-2 flex items-center justify-between gap-2"
                        >
                          <div className="min-w-0 flex-1">
                            <div className="flex items-center gap-1.5">
                              <span className="text-xs font-semibold truncate">{cp.label}</span>
                              <Badge variant="primary" className="text-[10px]">
                                {isRtl ? 'مضاف يدوياً' : 'Custom'}
                              </Badge>
                            </div>
                            <p dir="ltr" className="text-[10px] font-mono truncate" title={cp.path}>
                              {cp.path}
                            </p>
                          </div>
                          <div className="flex items-center gap-1.5 shrink-0">
                            {customPathSizes[cp.path] !== undefined && (
                              <Badge variant="neutral" className="tabular-nums text-[10px]">
                                <BidiBytes bytes={customPathSizes[cp.path]} lang={language} />
                              </Badge>
                            )}
                            <button
                              type="button"
                              onClick={() => handleRemoveCustomLayerPath(idx)}
                              className="p-1 rounded hover:bg-rose-500/10 text-rose-500"
                            >
                              <Trash2 className="w-3.5 h-3.5" />
                            </button>
                          </div>
                        </div>
                      ) : null
                    )}
                  </div>
                )}
              </Card>

              {/* Cache & Registry */}
              <Card className="p-3.5 space-y-2.5 min-w-0">
                <h4 className="text-xs font-bold text-[var(--color-title,#0E284D)] flex items-center gap-1.5">
                  <Layers className="w-3.5 h-3.5 text-[var(--color-primary,#00A0FF)]" />
                  <span>
                    {isRtl ? 'الكاش والريجستري المكتشف' : 'Discovered Cache & Registry'} (
                    {autoCacheItems.length + autoRegistryKeys.length})
                  </span>
                </h4>

                <div className="space-y-1.5 max-h-44 overflow-y-auto pe-1">
                  {autoCacheItems.map((c) => {
                    const excluded = draft.excludedAutoPaths.some(
                      (p) => p.toLowerCase() === c.path.toLowerCase()
                    );
                    return (
                      <div
                        key={c.id}
                        className={`rounded-xl border p-2 flex items-center justify-between gap-2 ${
                          excluded
                            ? 'opacity-50 border-rose-500/30 bg-rose-500/5 line-through'
                            : 'border-[var(--surface-border,#DDE7F3)]'
                        }`}
                      >
                        <div className="min-w-0 flex-1">
                          <span className="text-xs font-semibold truncate block">{c.label}</span>
                          <p dir="ltr" className="text-[10px] font-mono text-[var(--color-muted,#475E7A)] truncate">
                            {c.path}
                          </p>
                        </div>
                        <div className="flex items-center gap-1.5 shrink-0">
                          <Badge variant="neutral" className="tabular-nums text-[10px]">
                            <BidiBytes bytes={c.sizeBytes} lang={language} />
                          </Badge>
                          <button
                            type="button"
                            onClick={() => toggleExcludeAutoPath(c.path)}
                            className="p-1 rounded hover:bg-rose-500/10 text-[var(--color-muted,#475E7A)] hover:text-rose-500"
                          >
                            {excluded ? <Plus className="w-3.5 h-3.5" /> : <X className="w-3.5 h-3.5" />}
                          </button>
                        </div>
                      </div>
                    );
                  })}

                  {draft.customMemoryPaths.map((cp, idx) =>
                    cp.kind === 'cache' ? (
                      <div
                        key={`${cp.path}-${idx}`}
                        className="rounded-xl border border-[#00A0FF]/40 bg-[#00A0FF]/[0.05] p-2 flex items-center justify-between gap-2"
                      >
                        <div className="min-w-0 flex-1">
                          <div className="flex items-center gap-1.5">
                            <span className="text-xs font-semibold truncate">{cp.label}</span>
                            <Badge variant="primary" className="text-[10px]">
                              {isRtl ? 'كاش مضاف' : 'Custom Cache'}
                            </Badge>
                          </div>
                          <p dir="ltr" className="text-[10px] font-mono truncate">
                            {cp.path}
                          </p>
                        </div>
                        <button
                          type="button"
                          onClick={() => handleRemoveCustomLayerPath(idx)}
                          className="p-1 rounded hover:bg-rose-500/10 text-rose-500 shrink-0"
                        >
                          <Trash2 className="w-3.5 h-3.5" />
                        </button>
                      </div>
                    ) : null
                  )}

                  {autoRegistryKeys.map((reg, idx) => (
                    <div
                      key={`${reg.hive}-${reg.keyPath}-${idx}`}
                      className="rounded-lg border border-[var(--surface-border,#DDE7F3)] px-2.5 py-1.5 flex items-center gap-2"
                    >
                      <KeyRound className="w-3 h-3 text-purple-500 shrink-0" />
                      <Badge variant={reg.hive === 'HKLM' ? 'warning' : 'primary'} className="text-[10px]">
                        {reg.hive}
                      </Badge>
                      <span dir="ltr" className="text-[10px] font-mono truncate flex-1">
                        {reg.keyPath}
                      </span>
                    </div>
                  ))}

                  {autoCacheItems.length === 0 &&
                    autoRegistryKeys.length === 0 &&
                    draft.customMemoryPaths.filter((p) => p.kind === 'cache').length === 0 && (
                      <p className="text-[11px] text-[var(--color-muted,#475E7A)] italic">
                        {isRtl ? 'لا توجد مسارات كاش أو ريجستري إضافية.' : 'No extra cache or registry entries.'}
                      </p>
                    )}
                </div>
              </Card>
            </div>

            {/* Add Custom Memory / Cache Path Inline Form */}
            <Card className="p-3.5 space-y-2.5">
              <p className="text-xs font-bold text-[var(--color-title,#0E284D)] flex items-center gap-1.5">
                <Search className="w-3.5 h-3.5 text-[var(--color-primary,#00A0FF)]" />
                <span>
                  {isRtl
                    ? 'إضافة مسار حفظ / ذاكرة أو كاش يدوياً (اختياري)'
                    : 'Add Custom Save / Memory or Cache Path (Optional)'}
                </span>
              </p>

              <div className="grid grid-cols-1 sm:grid-cols-[120px_1fr_1.4fr_auto] gap-2 items-center">
                <select
                  value={newPathKind}
                  onChange={(e) => setNewPathKind(e.target.value as 'memory' | 'cache')}
                  className="h-9 rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/70 dark:bg-slate-900/70 px-2.5 text-xs font-semibold text-[var(--color-title,#0E284D)]"
                >
                  <option value="memory">{isRtl ? 'ذاكرة / حفظ' : 'Memory / Save'}</option>
                  <option value="cache">{isRtl ? 'كاش' : 'Cache'}</option>
                </select>
                <Input
                  value={newPathLabel}
                  onChange={(e) => setNewPathLabel(e.target.value)}
                  placeholder={isRtl ? 'الاسم (مثال: SaveData)' : 'Label (e.g. SaveData)'}
                  className="h-9 text-xs"
                />
                <div className="flex items-center gap-1.5 min-w-0">
                  <Input
                    dir="ltr"
                    value={newPathValue}
                    onChange={(e) => setNewPathValue(e.target.value)}
                    placeholder="C:\Users\...\Saved Games\MyGame"
                    className="h-9 text-xs font-mono"
                  />
                  <Button
                    type="button"
                    variant="outline"
                    size="sm"
                    onClick={() => void handleBrowseExtraLayerPath()}
                    title={isRtl ? 'استعراض' : 'Browse'}
                  >
                    <FolderOpen className="w-3.5 h-3.5" />
                  </Button>
                </div>
                <Button
                  type="button"
                  variant="secondary"
                  size="sm"
                  disabled={!newPathValue.trim()}
                  onClick={() => void handleAddCustomLayerPath()}
                >
                  <Plus className="w-3.5 h-3.5" />
                  <span>{isRtl ? 'إضافة' : 'Add'}</span>
                </Button>
              </div>
            </Card>
          </div>
        )}
      </div>
    </Modal>
  );
};
