import React, { useState } from 'react';
import { open } from '@tauri-apps/plugin-dialog';
import { FolderOpen, Plus, Sparkles, Terminal, Trash2 } from 'lucide-react';
import { Badge, Button, Card, Input, Modal } from '@/shared/ui';
import { useUIStore } from '@/core/store/useUIStore';
import type { CustomDevStack, HeavyDirInfo, RelocationSafety } from '@/types/clonebox';

interface CustomDevStackModalProps {
  openModal: boolean;
  onClose: () => void;
  onSave: (stack: CustomDevStack) => Promise<void>;
  isSaving: boolean;
}

interface HeavyDirDraft {
  label: string;
  path: string;
  safety: RelocationSafety;
  envVarName: string;
}

const TEMPLATES: Array<{
  id: string;
  labelAr: string;
  labelEn: string;
  name: string;
  descAr: string;
  descEn: string;
  rootPath: string;
  envVarNames: string[];
  linkedStackIds: string[];
}> = [
  {
    id: 'go',
    labelAr: 'بيئة Go',
    labelEn: 'Go SDK',
    name: 'Go Workspace',
    descAr: 'لغة Go وحزم العمل المحلية والكاش',
    descEn: 'Go toolchain, GOPATH, and module cache',
    rootPath: 'C:\\Program Files\\Go',
    envVarNames: ['GOPATH', 'GOROOT', 'GOMODCACHE'],
    linkedStackIds: ['vscode', 'dev_dotfiles'],
  },
  {
    id: 'laragon',
    labelAr: 'بيئة PHP / Laragon',
    labelEn: 'Laragon / PHP',
    name: 'Laragon Full Stack',
    descAr: 'بيئة تطوير ويب محلية مع PHP وApache وMySQL',
    descEn: 'Local PHP, Apache, Nginx, and MySQL dev environment',
    rootPath: 'C:\\laragon',
    envVarNames: ['LARAGON_ROOT'],
    linkedStackIds: ['node_nodered', 'vscode'],
  },
  {
    id: 'dotnet',
    labelAr: 'بيئة .NET SDK',
    labelEn: '.NET SDK',
    name: '.NET & NuGet Cache',
    descAr: 'حزمة .NET للتطوير ومخزن حزم NuGet',
    descEn: '.NET SDKs and NuGet global package cache',
    rootPath: 'C:\\Program Files\\dotnet',
    envVarNames: ['DOTNET_ROOT', 'NUGET_PACKAGES'],
    linkedStackIds: ['vscode'],
  },
];

export const CustomDevStackModal: React.FC<CustomDevStackModalProps> = ({
  openModal,
  onClose,
  onSave,
  isSaving,
}) => {
  const language = useUIStore((s) => s.language);
  const isRtl = language === 'ar';

  const [name, setName] = useState('');
  const [description, setDescription] = useState('');
  const [rootPath, setRootPath] = useState('');
  const [envVarsText, setEnvVarsText] = useState('');
  const [linkedIds, setLinkedIds] = useState<string[]>([]);
  const [heavyDirs, setHeavyDirs] = useState<HeavyDirDraft[]>([]);
  const [formError, setFormError] = useState<string | null>(null);

  const applyTemplate = (tpl: (typeof TEMPLATES)[number]) => {
    setName(tpl.name);
    setDescription(isRtl ? tpl.descAr : tpl.descEn);
    setRootPath(tpl.rootPath);
    setEnvVarsText(tpl.envVarNames.join(', '));
    setLinkedIds(tpl.linkedStackIds);
    setFormError(null);
  };

  const handleBrowseRoot = async () => {
    try {
      const picked = await open({ directory: true, multiple: false });
      if (typeof picked === 'string' && picked.trim()) {
        setRootPath(picked.trim());
      }
    } catch {
      // Ignore cancel/non-tauri
    }
  };

  const handleBrowseHeavyDir = async (idx: number) => {
    try {
      const picked = await open({ directory: true, multiple: false });
      if (typeof picked === 'string' && picked.trim()) {
        setHeavyDirs((prev) =>
          prev.map((d, i) => (i === idx ? { ...d, path: picked.trim() } : d))
        );
      }
    } catch {
      // Ignore cancel
    }
  };

  const handleAddHeavyDir = () => {
    setHeavyDirs((prev) => [
      ...prev,
      {
        label: isRtl ? 'مجلد بيانات أو كاش' : 'Cache / Data Folder',
        path: '',
        safety: 'relocatable_with_remap',
        envVarName: '',
      },
    ]);
  };

  const toggleLinked = (id: string) => {
    setLinkedIds((prev) =>
      prev.includes(id) ? prev.filter((x) => x !== id) : [...prev, id]
    );
  };

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!name.trim()) {
      setFormError(isRtl ? 'يرجى إدخال اسم بيئة التطوير.' : 'Please enter a stack name.');
      return;
    }
    if (!rootPath.trim() && heavyDirs.every((d) => !d.path.trim())) {
      setFormError(
        isRtl
          ? 'حدد المجلد الرئيسي أو مجلد بيانات واحد على الأقل.'
          : 'Provide a root folder or at least one data folder.'
      );
      return;
    }
    setFormError(null);

    const slug =
      name
        .trim()
        .toLowerCase()
        .replace(/[^a-z0-9]+/g, '-')
        .replace(/(^-|-$)/g, '') || `stack-${Date.now()}`;

    const builtHeavyDirs: HeavyDirInfo[] = heavyDirs
      .filter((d) => d.path.trim().length > 0)
      .map((d, idx) => ({
        id: `custom-${slug}-dir-${idx}`,
        label: d.label.trim() || `Folder ${idx + 1}`,
        path: d.path.trim(),
        sizeBytes: 0,
        safety: d.safety,
        envVarName: d.envVarName.trim() || undefined,
      }));

    const envVarNames = envVarsText
      .split(',')
      .map((s) => s.trim())
      .filter(Boolean);

    const stack: CustomDevStack = {
      id: `custom-${slug}`,
      name: name.trim(),
      description:
        description.trim() ||
        (isRtl ? 'بيئة تطوير مخصصة مضافة بواسطة المستخدم' : 'User-defined custom dev stack'),
      rootPath: rootPath.trim(),
      heavyDirs: builtHeavyDirs,
      envVarNames,
      registryKeys: [],
      linkedStackIds: linkedIds,
      iconKey: 'custom',
    };

    await onSave(stack);
    setName('');
    setDescription('');
    setRootPath('');
    setEnvVarsText('');
    setLinkedIds([]);
    setHeavyDirs([]);
    onClose();
  };

  return (
    <Modal
      open={openModal}
      onClose={onClose}
      size="lg"
      title={isRtl ? 'إضافة بيئة تطوير مخصصة' : 'Add Custom Dev Stack'}
      description={
        isRtl
          ? 'عرّف بيئتك البرمجية الخاصة (مسارها، مجلدات الكاش، ومتغيرات النظام) لتغليفها أو نقلها بضغطة زر.'
          : 'Define your own dev environment (folder, cache dirs, and ENV vars) to pack or move across drives.'
      }
      footer={
        <div className="flex items-center justify-end gap-2">
          <Button variant="ghost" size="sm" onClick={onClose}>
            {isRtl ? 'إلغاء' : 'Cancel'}
          </Button>
          <Button
            variant="primary"
            size="sm"
            loading={isSaving}
            onClick={(e) => void handleSubmit(e)}
          >
            <Plus className="w-3.5 h-3.5" />
            <span>{isRtl ? 'حفظ البيئة المخصصة' : 'Save Custom Stack'}</span>
          </Button>
        </div>
      }
    >
      <form onSubmit={(e) => void handleSubmit(e)} className="space-y-4">
        {/* Quick Templates */}
        <div className="space-y-1.5">
          <p className="text-[11px] font-bold text-[var(--color-muted,#475E7A)] flex items-center gap-1.5">
            <Sparkles className="w-3.5 h-3.5 text-[var(--color-primary,#00A0FF)]" />
            <span>{isRtl ? 'قوالب سريعة جاهزة (اختياري):' : 'Quick starter templates (optional):'}</span>
          </p>
          <div className="flex flex-wrap gap-1.5">
            {TEMPLATES.map((tpl) => (
              <button
                key={tpl.id}
                type="button"
                onClick={() => applyTemplate(tpl)}
                className="px-2.5 py-1 rounded-xl border border-[var(--surface-border,#DDE7F3)] text-xs font-bold hover:border-[#00A0FF] hover:text-[#00A0FF] transition-colors"
              >
                + {isRtl ? tpl.labelAr : tpl.labelEn}
              </button>
            ))}
          </div>
        </div>

        <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
          <div className="space-y-1">
            <label className="text-xs font-bold text-[var(--color-title,#0E284D)]">
              {isRtl ? 'اسم البيئة *' : 'Environment Name *'}
            </label>
            <Input
              value={name}
              onChange={(e) => setName(e.target.value)}
              placeholder={isRtl ? 'مثال: بيئة Go أو Laragon' : 'e.g., Go Workspace or Laragon'}
            />
          </div>

          <div className="space-y-1">
            <label className="text-xs font-bold text-[var(--color-title,#0E284D)]">
              {isRtl ? 'وصف مختصر' : 'Short Description'}
            </label>
            <Input
              value={description}
              onChange={(e) => setDescription(e.target.value)}
              placeholder={isRtl ? 'ماذا تحتوي هذه البيئة؟' : 'What does this stack include?'}
            />
          </div>
        </div>

        {/* Root Path */}
        <div className="space-y-1">
          <label className="text-xs font-bold text-[var(--color-title,#0E284D)]">
            {isRtl ? 'المجلد الرئيسي للبيئة' : 'Main Root Folder'}
          </label>
          <div className="flex gap-2">
            <Input
              dir="ltr"
              value={rootPath}
              onChange={(e) => setRootPath(e.target.value)}
              placeholder="C:\Dev\MyStack"
              className="font-mono text-xs"
            />
            <Button type="button" variant="outline" size="sm" onClick={() => void handleBrowseRoot()}>
              <FolderOpen className="w-4 h-4" />
              <span>{isRtl ? 'استعراض' : 'Browse'}</span>
            </Button>
          </div>
        </div>

        {/* Heavy Dirs / Cache */}
        <Card className="p-3 space-y-2.5">
          <div className="flex items-center justify-between gap-2">
            <span className="text-xs font-bold text-[var(--color-title,#0E284D)]">
              {isRtl ? 'مجلدات إضافية أو كاش مرتبطة (اختياري)' : 'Extra Data / Cache Folders (Optional)'}
            </span>
            <Button type="button" variant="secondary" size="sm" onClick={handleAddHeavyDir}>
              <Plus className="w-3.5 h-3.5" />
              <span>{isRtl ? 'إضافة مجلد' : 'Add Folder'}</span>
            </Button>
          </div>

          {heavyDirs.map((dir, idx) => (
            <div
              key={idx}
              className="p-2.5 rounded-xl border border-[var(--surface-border,#DDE7F3)] space-y-2"
            >
              <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
                <Input
                  value={dir.label}
                  onChange={(e) =>
                    setHeavyDirs((prev) =>
                      prev.map((d, i) => (i === idx ? { ...d, label: e.target.value } : d))
                    )
                  }
                  placeholder={isRtl ? 'اسم المجلد' : 'Folder Label'}
                  className="text-xs"
                />
                <Input
                  dir="ltr"
                  value={dir.envVarName}
                  onChange={(e) =>
                    setHeavyDirs((prev) =>
                      prev.map((d, i) => (i === idx ? { ...d, envVarName: e.target.value } : d))
                    )
                  }
                  placeholder="ENV Var (e.g. GOPATH)"
                  className="text-xs font-mono"
                />
              </div>

              <div className="flex gap-2 items-center">
                <Input
                  dir="ltr"
                  value={dir.path}
                  onChange={(e) =>
                    setHeavyDirs((prev) =>
                      prev.map((d, i) => (i === idx ? { ...d, path: e.target.value } : d))
                    )
                  }
                  placeholder="C:\Users\...\cache"
                  className="font-mono text-xs"
                />
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  onClick={() => void handleBrowseHeavyDir(idx)}
                >
                  <FolderOpen className="w-3.5 h-3.5" />
                </Button>
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  onClick={() => setHeavyDirs((prev) => prev.filter((_, i) => i !== idx))}
                >
                  <Trash2 className="w-3.5 h-3.5 text-rose-500" />
                </Button>
              </div>
            </div>
          ))}
        </Card>

        {/* ENV Vars & Linked Stacks */}
        <div className="space-y-1">
          <label className="text-xs font-bold text-[var(--color-title,#0E284D)] flex items-center gap-1.5">
            <Terminal className="w-3.5 h-3.5 text-[var(--color-primary,#00A0FF)]" />
            <span>{isRtl ? 'متغيرات النظام المرتبطة (مفصولة بفاصلة)' : 'Linked ENV Variables (comma-separated)'}</span>
          </label>
          <Input
            dir="ltr"
            value={envVarsText}
            onChange={(e) => setEnvVarsText(e.target.value)}
            placeholder="GOPATH, GOROOT, MY_SDK_HOME"
            className="font-mono text-xs"
          />
        </div>

        <div className="space-y-1.5">
          <span className="text-xs font-bold text-[var(--color-title,#0E284D)] block">
            {isRtl ? 'ربط مع بيئات أخرى (اختياري):' : 'Link with existing stacks (optional):'}
          </span>
          <div className="flex flex-wrap gap-1.5">
            {['flutter', 'android_sdk', 'android_studio', 'node_nodered', 'python', 'rust_cargo', 'vscode'].map(
              (id) => {
                const active = linkedIds.includes(id);
                return (
                  <button
                    key={id}
                    type="button"
                    onClick={() => toggleLinked(id)}
                    className={`px-2.5 py-1 rounded-xl text-[11px] font-bold border transition-colors ${
                      active
                        ? 'bg-[#00A0FF] text-white border-[#00A0FF]'
                        : 'border-[var(--surface-border,#DDE7F3)] text-[var(--color-muted,#475E7A)]'
                    }`}
                  >
                    {id}
                  </button>
                );
              }
            )}
          </div>
        </div>

        {formError && (
          <Badge variant="danger" className="w-full justify-center py-1.5">
            {formError}
          </Badge>
        )}
      </form>
    </Modal>
  );
};
