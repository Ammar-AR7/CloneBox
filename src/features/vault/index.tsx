import React, { useMemo, useState } from 'react';
import { useNavigate } from '@tanstack/react-router';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { save as saveDialog } from '@tauri-apps/plugin-dialog';
import {
  AlertTriangle,
  Archive,
  Box,
  Calendar,
  ExternalLink,
  FileArchive,
  FileOutput,
  FolderCheck,
  FolderOpen,
  FolderSync,
  HardDrive,
  Layers,
  Lock,
  PackagePlus,
  Pencil,
  RefreshCw,
  Search,
  ShieldCheck,
  Sparkles,
  Trash2,
  Wifi,
} from 'lucide-react';
import { Badge, Button, Card, EmptyState, Input, PlainTechHint, cn } from '@/shared/ui';
import { useUIStore } from '@/core/store/useUIStore';
import { useJobStore } from '@/core/store/useJobStore';
import { getTranslations } from '@/core/i18n/translations';
import { cloneboxApi } from '@/core/ipc/cloneboxApi';
import type {
  PackageInspection,
  RestoreMode,
  VaultPackageSummary,
  VerifyPackageResult,
} from '@/types/clonebox';
import { BidiBytes } from '@/shared/utils/format';
import { normalizeIconSrc } from '@/features/explorer/utils';
import {
  formatDateTime,
  isPasswordErrorMessage,
  vaultTexts,
} from './vaultI18n';
import { InspectModal } from './components/InspectModal';
import { VerifyReportModal } from './components/VerifyReportModal';
import { VaultPasswordModal } from './components/VaultPasswordModal';
import { DeleteConfirmModal } from './components/DeleteConfirmModal';
import { PackageEditorModal } from './components/PackageEditorModal';
import { LanTransferModal } from './components/LanTransferModal';

type VaultFilter = 'all' | 'encrypted' | 'multi_app';
type PendingPasswordAction =
  | { kind: 'inspect'; pkg: VaultPackageSummary }
  | { kind: 'verify'; pkg: VaultPackageSummary }
  | { kind: 'edit'; pkg: VaultPackageSummary };

const RESTORE_HANDOFF_KEY = 'clonebox:restore-handoff';

const VaultPackageIcon: React.FC<{
  iconBase64?: string | null;
  name: string;
  sizeClass?: string;
  roundedClass?: string;
  fallbackIconClass?: string;
}> = ({
  iconBase64,
  name,
  sizeClass = 'w-11 h-11',
  roundedClass = 'rounded-2xl',
  fallbackIconClass = 'w-5 h-5',
}) => {
  const [failed, setFailed] = useState(false);
  const src = normalizeIconSrc(iconBase64 ?? undefined);
  React.useEffect(() => {
    setFailed(false);
  }, [src]);

  if (!src || failed) {
    return (
      <div
        className={`${sizeClass} ${roundedClass} bg-[#00A0FF]/12 border border-[#00A0FF]/25 flex items-center justify-center text-[var(--color-primary,#00A0FF)] shrink-0`}
      >
        <FileArchive className={fallbackIconClass} />
      </div>
    );
  }

  return (
    <div
      className={`${sizeClass} ${roundedClass} bg-[var(--surface-card,#FFFFFF)] border border-[var(--surface-border,#DDE7F3)] flex items-center justify-center overflow-hidden p-1 shrink-0 shadow-xs`}
    >
      <img
        src={src}
        alt={name}
        loading="lazy"
        decoding="async"
        className="w-full h-full object-contain"
        onError={() => setFailed(true)}
      />
    </div>
  );
};

export const VaultPage: React.FC = () => {
  const language = useUIStore((s) => s.language);
  const t = getTranslations(language);
  const txt = vaultTexts[language];
  const navigate = useNavigate();
  const queryClient = useQueryClient();
  const addToast = useJobStore((s) => s.addToast);

  const [searchQuery, setSearchQuery] = useState('');
  const [filter, setFilter] = useState<VaultFilter>('all');

  // Action loading states keyed by package path
  const [busyAction, setBusyAction] = useState<{ path: string; kind: string } | null>(null);

  // Modals state
  const [inspectResult, setInspectResult] = useState<PackageInspection | null>(null);
  const [editTarget, setEditTarget] = useState<{
    pkg: VaultPackageSummary;
    inspection: PackageInspection;
    password?: string;
  } | null>(null);
  const [verifyResult, setVerifyResult] = useState<VerifyPackageResult | null>(null);
  const [deleteTarget, setDeleteTarget] = useState<VaultPackageSummary | null>(null);
  const [deleting, setDeleting] = useState(false);
  const [lanOpen, setLanOpen] = useState(false);
  const [lanSharePkg, setLanSharePkg] = useState<VaultPackageSummary | null>(null);

  // Password prompt for encrypted inspect / verify
  const [pendingAction, setPendingAction] = useState<PendingPasswordAction | null>(null);
  const [passwordLoading, setPasswordLoading] = useState(false);
  const [passwordError, setPasswordError] = useState<string | null>(null);
  const [cachedPasswords, setCachedPasswords] = useState<Record<string, string>>({});

  const packagesQuery = useQuery({
    queryKey: ['clonebox-vault-packages'],
    queryFn: () => cloneboxApi.listVaultPackages(),
    retry: false,
  });

  const settingsQuery = useQuery({
    queryKey: ['clonebox-app-settings'],
    queryFn: () => cloneboxApi.getAppSettings(),
    retry: false,
  });

  const packages = packagesQuery.data ?? [];
  const settings = settingsQuery.data;

  const stats = useMemo(() => {
    let totalBytes = 0;
    let encryptedCount = 0;
    let multiAppCount = 0;
    for (const pkg of packages) {
      totalBytes += pkg.fileSizeBytes;
      if (pkg.encrypted) encryptedCount += 1;
      if (pkg.appCount > 1) multiAppCount += 1;
    }
    return {
      totalPackages: packages.length,
      totalBytes,
      encryptedCount,
      multiAppCount,
    };
  }, [packages]);

  const filteredPackages = useMemo(() => {
    const q = searchQuery.trim().toLowerCase();
    return packages.filter((pkg) => {
      if (filter === 'encrypted' && !pkg.encrypted) return false;
      if (filter === 'multi_app' && pkg.appCount <= 1) return false;
      if (!q) return true;
      const inName = pkg.packageName.toLowerCase().includes(q);
      const inFile = pkg.fileName.toLowerCase().includes(q);
      const inApps = pkg.appNames.some((n) => n.toLowerCase().includes(q));
      return inName || inFile || inApps;
    });
  }, [filter, packages, searchQuery]);

  const handleRefresh = async () => {
    await Promise.all([packagesQuery.refetch(), settingsQuery.refetch()]);
  };

  const handleOpenFolder = async (folderPath: string) => {
    try {
      await cloneboxApi.openInExplorer({ path: folderPath });
    } catch (err) {
      addToast({
        title: t.common.error,
        description: err instanceof Error ? err.message : String(err),
        variant: 'danger',
      });
    }
  };

  const handleRestoreHandoff = (pkgPath: string, mode: RestoreMode) => {
    try {
      sessionStorage.setItem(
        RESTORE_HANDOFF_KEY,
        JSON.stringify({ path: pkgPath, mode })
      );
    } catch {
      // Fallback to pendingPackagePath if sessionStorage is unavailable
      useJobStore.getState().setPendingPackagePath(pkgPath);
    }
    void navigate({ to: '/restore' });
  };

  const runInspect = async (pkg: VaultPackageSummary, password?: string) => {
    const isPasswordRetry = password !== undefined;
    if (isPasswordRetry) {
      setPasswordLoading(true);
    } else {
      setBusyAction({ path: pkg.path, kind: 'inspect' });
    }

    try {
      const pwdToUse = password ?? cachedPasswords[pkg.path];
      const res = await cloneboxApi.inspectPackage({
        path: pkg.path,
        password: pwdToUse || undefined,
      });

      if (res.requiresPassword || !res.manifest) {
        setPendingAction({ kind: 'inspect', pkg });
        setPasswordError(isPasswordRetry ? txt.passwordModal.wrongPassword : null);
        return;
      }

      if (pwdToUse) {
        setCachedPasswords((prev) => ({ ...prev, [pkg.path]: pwdToUse }));
      }
      setPendingAction(null);
      setPasswordError(null);
      setInspectResult(res);
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      if (isPasswordErrorMessage(msg)) {
        setPendingAction({ kind: 'inspect', pkg });
        setPasswordError(isPasswordRetry ? txt.passwordModal.wrongPassword : null);
      } else {
        addToast({
          title: t.common.error,
          description: msg,
          variant: 'danger',
        });
      }
    } finally {
      setBusyAction(null);
      setPasswordLoading(false);
    }
  };

  const runEdit = async (pkg: VaultPackageSummary, password?: string) => {
    const isPasswordRetry = password !== undefined;
    if (isPasswordRetry) {
      setPasswordLoading(true);
    } else {
      setBusyAction({ path: pkg.path, kind: 'edit' });
    }

    try {
      const pwdToUse = password ?? cachedPasswords[pkg.path];
      const res = await cloneboxApi.inspectPackage({
        path: pkg.path,
        password: pwdToUse || undefined,
      });

      if (res.requiresPassword || !res.manifest) {
        setPendingAction({ kind: 'edit', pkg });
        setPasswordError(isPasswordRetry ? txt.passwordModal.wrongPassword : null);
        return;
      }

      if (pwdToUse) {
        setCachedPasswords((prev) => ({ ...prev, [pkg.path]: pwdToUse }));
      }
      setPendingAction(null);
      setPasswordError(null);
      setEditTarget({ pkg, inspection: res, password: pwdToUse });
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      if (isPasswordErrorMessage(msg)) {
        setPendingAction({ kind: 'edit', pkg });
        setPasswordError(isPasswordRetry ? txt.passwordModal.wrongPassword : null);
      } else {
        addToast({
          title: t.common.error,
          description: msg,
          variant: 'danger',
        });
      }
    } finally {
      setBusyAction(null);
      setPasswordLoading(false);
    }
  };

  const runVerify = async (pkg: VaultPackageSummary, password?: string) => {
    const pwdToUse = password ?? cachedPasswords[pkg.path];
    if (pkg.encrypted && !pwdToUse) {
      setPendingAction({ kind: 'verify', pkg });
      setPasswordError(null);
      return;
    }

    const isPasswordRetry = password !== undefined;
    if (isPasswordRetry) {
      setPasswordLoading(true);
    } else {
      setBusyAction({ path: pkg.path, kind: 'verify' });
    }

    try {
      const res = await cloneboxApi.verifyPackageIntegrity({
        path: pkg.path,
        password: pwdToUse || undefined,
      });
      if (pwdToUse) {
        setCachedPasswords((prev) => ({ ...prev, [pkg.path]: pwdToUse }));
      }
      setPendingAction(null);
      setPasswordError(null);
      setVerifyResult(res);
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      if (isPasswordErrorMessage(msg)) {
        setPendingAction({ kind: 'verify', pkg });
        setPasswordError(isPasswordRetry ? txt.passwordModal.wrongPassword : null);
      } else {
        addToast({
          title: t.common.error,
          description: msg,
          variant: 'danger',
        });
      }
    } finally {
      setBusyAction(null);
      setPasswordLoading(false);
    }
  };

  const handleExportSfx = async (pkg: VaultPackageSummary) => {
    try {
      const defaultExePath = pkg.path.replace(/\.clonebox$/i, '.exe');
      const outputExePath = await saveDialog({
        defaultPath: defaultExePath,
        filters: [{ name: 'Windows Executable', extensions: ['exe'] }],
      });
      if (!outputExePath) return;

      setBusyAction({ path: pkg.path, kind: 'sfx' });
      const createdPath = await cloneboxApi.exportSfxExe({
        packagePath: pkg.path,
        outputExePath,
      });
      addToast({
        title: txt.sfx.exportedToast,
        description: createdPath,
        variant: 'success',
      });
      await queryClient.invalidateQueries({ queryKey: ['clonebox-vault-packages'] });
    } catch (err) {
      addToast({
        title: t.common.error,
        description: err instanceof Error ? err.message : String(err),
        variant: 'danger',
      });
    } finally {
      setBusyAction(null);
    }
  };

  const handleConvertToInstallerFolder = async (pkg: VaultPackageSummary) => {
    setBusyAction({ path: pkg.path, kind: 'convert_folder' });
    try {
      const res = await cloneboxApi.convertPackageToInstallerFolder({
        packagePath: pkg.path,
      });
      addToast({
        title: txt.installerFolder.convertedToast,
        description: res.installerDirPath || res.packagePath,
        variant: 'success',
      });
      await queryClient.invalidateQueries({ queryKey: ['clonebox-vault-packages'] });
      await packagesQuery.refetch();
    } catch (err) {
      addToast({
        title: t.common.error,
        description: err instanceof Error ? err.message : String(err),
        variant: 'danger',
      });
    } finally {
      setBusyAction(null);
    }
  };

  const handleDeleteConfirm = async () => {
    if (!deleteTarget) return;
    setDeleting(true);
    try {
      await cloneboxApi.deleteVaultPackage({ path: deleteTarget.path });
      addToast({
        title: txt.deleteModal.deletedToast,
        description: deleteTarget.fileName,
        variant: 'success',
      });
      setDeleteTarget(null);
      await queryClient.invalidateQueries({ queryKey: ['clonebox-vault-packages'] });
    } catch (err) {
      addToast({
        title: t.common.error,
        description: err instanceof Error ? err.message : String(err),
        variant: 'danger',
      });
    } finally {
      setDeleting(false);
    }
  };

  return (
    <div className="space-y-5 min-w-0">
      {/* Page Header */}
      <div className="flex flex-wrap items-start justify-between gap-3" data-tour="vault-header">
        <div className="min-w-0">
          <h1 className="text-lg sm:text-xl font-extrabold text-[var(--color-title,#0E284D)]">
            {t.pages.vault.title}
          </h1>
          <p className="text-xs sm:text-sm text-[var(--color-muted,#475E7A)] mt-1">
            {t.pages.vault.subtitle}
          </p>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <Button
            size="sm"
            variant="outline"
            onClick={() => {
              setLanSharePkg(null);
              setLanOpen(true);
            }}
          >
            <Wifi className="w-3.5 h-3.5" />
            {language === 'ar' ? 'نقل عبر LAN' : 'LAN Transfer'}
          </Button>
          <Button
            size="sm"
            variant="outline"
            loading={packagesQuery.isFetching}
            onClick={() => void handleRefresh()}
          >
            <RefreshCw className="w-3.5 h-3.5" />
            {t.common.refresh}
          </Button>
          <Button
            size="sm"
            variant="primary"
            onClick={() => void navigate({ to: '/pack' })}
          >
            <PackagePlus className="w-3.5 h-3.5" />
            {txt.packNewBtn}
          </Button>
        </div>
      </div>

      {/* Vault Directory & Stats Header Card */}
      <PlainTechHint
        isRtl={language === 'ar'}
        plain={
          language === 'ar'
            ? 'خزنتك هي مكتبة النسخ المحفوظة: يمكنك هنا فحص أي حزمة للتأكد أنها لم تتلف، أو تصديرها كملف تثبيت مستقل (.exe) ترسله لأي جهاز ويندوز فيفتح مباشرة بنقرتين.'
            : 'Your Vault is your library of saved app & stack bundles: verify any bundle is intact before formatting, or export a standalone .exe installer that opens on any Windows PC with a double-click.'
        }
        tech="Verify reads every block in the CLONEBX1 footer index and checks its SHA-256 digest (and AES-GCM auth tag when encrypted). SFX Export appends the .clonebox payload + 16-byte CBXSFX01 magic trailer onto clonebox-sfx-stub.exe."
      />
      <Card className="space-y-4">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div className="flex items-center gap-3 min-w-0 flex-1">
            <div className="w-10 h-10 rounded-xl bg-[#00A0FF]/12 border border-[#00A0FF]/25 flex items-center justify-center text-[var(--color-primary,#00A0FF)] shrink-0">
              <Archive className="w-5 h-5" />
            </div>
            <div className="min-w-0 flex-1">
              <div className="flex flex-wrap items-center gap-2">
                <span className="text-xs font-bold text-[var(--color-title,#0E284D)]">
                  {txt.vaultDirLabel}
                </span>
                {(settings?.extraVaultDirs?.length ?? 0) > 0 && (
                  <Badge variant="neutral">
                    +{settings?.extraVaultDirs.length} {txt.extraDirsSuffix}
                  </Badge>
                )}
              </div>
              <p
                className="text-xs font-mono text-[var(--color-muted,#475E7A)] truncate selectable-text mt-0.5"
                dir="ltr"
                title={settings?.vaultDir}
              >
                {settings?.vaultDir || '—'}
              </p>
            </div>
          </div>

          {settings?.vaultDir && (
            <Button
              size="sm"
              variant="secondary"
              onClick={() => void handleOpenFolder(settings.vaultDir)}
            >
              <FolderOpen className="w-3.5 h-3.5" />
              {txt.openVaultFolder}
            </Button>
          )}
        </div>

        {/* Summary Stats */}
        <div className="grid grid-cols-2 lg:grid-cols-4 gap-2.5 pt-2 border-t border-[var(--surface-border,#DDE7F3)]">
          <div className="p-3 rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/60 dark:bg-slate-900/40">
            <span className="text-[11px] text-[var(--color-muted,#475E7A)] flex items-center gap-1.5">
              <FileArchive className="w-3.5 h-3.5 text-[var(--color-primary,#00A0FF)]" />
              {txt.stats.totalPackages}
            </span>
            <p className="text-base font-black mt-1 tabular-nums">{stats.totalPackages}</p>
          </div>
          <div className="p-3 rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/60 dark:bg-slate-900/40">
            <span className="text-[11px] text-[var(--color-muted,#475E7A)] flex items-center gap-1.5">
              <HardDrive className="w-3.5 h-3.5 text-emerald-500" />
              {txt.stats.totalStorage}
            </span>
            <p className="text-base font-black mt-1 tabular-nums">
              <BidiBytes bytes={stats.totalBytes} lang={language} />
            </p>
          </div>
          <div className="p-3 rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/60 dark:bg-slate-900/40">
            <span className="text-[11px] text-[var(--color-muted,#475E7A)] flex items-center gap-1.5">
              <Lock className="w-3.5 h-3.5 text-amber-500" />
              {txt.stats.encryptedCount}
            </span>
            <p className="text-base font-black mt-1 tabular-nums">{stats.encryptedCount}</p>
          </div>
          <div className="p-3 rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/60 dark:bg-slate-900/40">
            <span className="text-[11px] text-[var(--color-muted,#475E7A)] flex items-center gap-1.5">
              <Box className="w-3.5 h-3.5 text-indigo-500" />
              {txt.stats.multiAppCount}
            </span>
            <p className="text-base font-black mt-1 tabular-nums">{stats.multiAppCount}</p>
          </div>
        </div>
      </Card>

      {/* Search & Filter Bar */}
      <Card className="p-3.5 flex flex-col sm:flex-row items-stretch sm:items-center justify-between gap-3">
        <div className="relative flex-1 min-w-0">
          <Search className="w-4 h-4 text-[var(--color-muted,#475E7A)] absolute start-3 top-1/2 -translate-y-1/2 pointer-events-none" />
          <Input
            value={searchQuery}
            onChange={(e) => setSearchQuery(e.target.value)}
            placeholder={txt.searchPlaceholder}
            className="ps-9 h-9 text-xs"
          />
        </div>

        <div className="flex flex-wrap items-center gap-1.5 shrink-0">
          {(['all', 'encrypted', 'multi_app'] as VaultFilter[]).map((key) => {
            const active = filter === key;
            return (
              <button
                key={key}
                type="button"
                onClick={() => setFilter(key)}
                className={cn(
                  'px-3 py-1.5 rounded-xl text-xs font-bold border transition-colors',
                  active
                    ? 'bg-[var(--color-primary,#00A0FF)] text-white border-transparent'
                    : 'border-[var(--surface-border,#DDE7F3)] text-[var(--color-muted,#475E7A)] hover:text-[var(--color-title,#0E284D)]'
                )}
              >
                {txt.filters[key]}
              </button>
            );
          })}
        </div>
      </Card>

      {/* Error State */}
      {packagesQuery.isError && (
        <Card className="border-rose-500/35 bg-rose-500/[0.04] text-xs text-rose-700 dark:text-rose-300">
          {packagesQuery.error instanceof Error
            ? packagesQuery.error.message
            : String(packagesQuery.error)}
        </Card>
      )}

      {/* Package Cards List */}
      {packagesQuery.isLoading ? (
        <Card className="p-10 flex items-center justify-center">
          <div className="w-7 h-7 rounded-full border-2 border-[var(--color-primary,#00A0FF)] border-t-transparent animate-spin" />
        </Card>
      ) : filteredPackages.length === 0 ? (
        <EmptyState
          icon={Archive}
          title={packages.length === 0 ? txt.empty.title : txt.empty.filteredTitle}
          description={packages.length === 0 ? txt.empty.desc : txt.empty.filteredDesc}
          action={
            packages.length === 0 ? (
              <Button size="sm" variant="primary" onClick={() => void navigate({ to: '/pack' })}>
                <PackagePlus className="w-4 h-4" />
                {txt.packNewBtn}
              </Button>
            ) : undefined
          }
        />
      ) : (
        <div className="grid grid-cols-1 gap-3.5">
          {filteredPackages.map((pkg) => {
            const isInspecting =
              busyAction?.path === pkg.path && busyAction.kind === 'inspect';
            const isEditing =
              busyAction?.path === pkg.path && busyAction.kind === 'edit';
            const isVerifying =
              busyAction?.path === pkg.path && busyAction.kind === 'verify';
            const isExportingSfx =
              busyAction?.path === pkg.path && busyAction.kind === 'sfx';
            const isConvertingFolder =
              busyAction?.path === pkg.path && busyAction.kind === 'convert_folder';
            const isOversizeSfx = Boolean(
              pkg.oversizeSfx || (pkg.isStandaloneSfx && pkg.fileSizeBytes > 3_800_000_000)
            );
            const isInstallerFolder = Boolean(pkg.isInstallerFolder);

            return (
              <Card key={pkg.path} hoverEffect className="space-y-3.5 min-w-0">
                {/* Top Row: Name, Badges, Size & Timestamp */}
                <div className="flex flex-wrap items-start justify-between gap-3">
                  <div className="flex items-start gap-3 min-w-0 flex-1">
                    <VaultPackageIcon
                      iconBase64={pkg.iconBase64}
                      name={pkg.packageName}
                    />
                    <div className="min-w-0 flex-1">
                      <div className="flex flex-wrap items-center gap-2">
                        <h2 className="text-sm sm:text-base font-extrabold text-[var(--color-title,#0E284D)] truncate">
                          {pkg.packageName}
                        </h2>
                        <Badge variant={pkg.encrypted ? 'warning' : 'neutral'}>
                          {pkg.encrypted && <Lock className="w-3 h-3" />}
                          {pkg.encrypted ? txt.card.encrypted : txt.card.plain}
                        </Badge>
                        {isInstallerFolder && (
                          <Badge
                            variant="primary"
                            data-testid="vault-installer-folder-badge"
                            className="bg-sky-500/12 text-sky-700 dark:text-sky-300 border-sky-500/30"
                          >
                            <FolderCheck className="w-3 h-3" />
                            {txt.card.installerFolder}
                          </Badge>
                        )}
                        {pkg.isStandaloneSfx ? (
                          <Badge variant="primary" className="bg-emerald-500/12 text-emerald-700 dark:text-emerald-300 border-emerald-500/30">
                            {txt.card.standaloneSfx}
                          </Badge>
                        ) : (
                          pkg.hasSfxSibling && (
                            <Badge variant="success">{txt.card.sfxReady}</Badge>
                          )
                        )}
                        {isOversizeSfx && (
                          <Badge variant="warning" data-testid="vault-oversize-sfx-badge">
                            <AlertTriangle className="w-3 h-3" />
                            {txt.card.oversizeSfxWarning}
                          </Badge>
                        )}
                      </div>
                      <p
                        className="text-[11px] font-mono text-[var(--color-muted,#475E7A)] truncate selectable-text mt-0.5"
                        dir="ltr"
                        title={pkg.path}
                      >
                        {pkg.fileName} • {pkg.path}
                      </p>
                    </div>
                  </div>

                  <div className="flex flex-wrap items-center gap-2 text-xs shrink-0">
                    <Badge variant="primary" className="tabular-nums">
                      <BidiBytes bytes={pkg.fileSizeBytes} lang={language} />
                    </Badge>
                    <Badge variant="neutral">
                      <Layers className="w-3 h-3" />
                      {pkg.totalLayerCount} {txt.card.layers}
                    </Badge>
                    <span className="inline-flex items-center gap-1 text-[11px] text-[var(--color-muted,#475E7A)]">
                      <Calendar className="w-3 h-3 shrink-0" />
                      {formatDateTime(pkg.createdAt, language)}
                    </span>
                  </div>
                </div>

                {/* App Chips */}
                <div className="flex flex-wrap items-center gap-1.5">
                  <Badge variant="neutral">
                    <Box className="w-3 h-3" />
                    {pkg.appCount} {txt.card.apps}
                  </Badge>
                  {pkg.appNames.map((name, idx) => {
                    const chipIconSrc = normalizeIconSrc(pkg.appIcons?.[idx] ?? undefined);
                    return (
                      <span
                        key={`${pkg.path}-app-${idx}`}
                        className="inline-flex items-center gap-1.5 px-2.5 py-0.5 rounded-lg text-[11px] font-semibold border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/80 dark:bg-slate-900/50 text-[var(--color-title,#0E284D)]"
                      >
                        {chipIconSrc && (
                          <img
                            src={chipIconSrc}
                            alt=""
                            loading="lazy"
                            decoding="async"
                            className="w-3.5 h-3.5 object-contain rounded-sm shrink-0"
                            onError={(e) => {
                              e.currentTarget.style.display = 'none';
                            }}
                          />
                        )}
                        <span>{name}</span>
                      </span>
                    );
                  })}
                </div>

                {/* Action Toolbar */}
                <div className="flex flex-wrap items-center justify-between gap-2 pt-3 border-t border-[var(--surface-border,#DDE7F3)]">
                  <div className="flex flex-wrap items-center gap-1.5">
                    <Button
                      size="sm"
                      variant="primary"
                      onClick={() => handleRestoreHandoff(pkg.path, 'full')}
                    >
                      <FolderSync className="w-3.5 h-3.5" />
                      {txt.card.actions.restore}
                    </Button>

                    <Button
                      size="sm"
                      variant="secondary"
                      onClick={() => handleRestoreHandoff(pkg.path, 'cache_merge')}
                    >
                      <Sparkles className="w-3.5 h-3.5" />
                      {txt.card.actions.cacheMerge}
                    </Button>

                    <Button
                      size="sm"
                      variant="outline"
                      loading={isInspecting}
                      onClick={() => void runInspect(pkg)}
                    >
                      <Layers className="w-3.5 h-3.5" />
                      {txt.card.actions.inspect}
                    </Button>

                    <Button
                      size="sm"
                      variant="outline"
                      loading={isEditing}
                      onClick={() => void runEdit(pkg)}
                    >
                      <Pencil className="w-3.5 h-3.5" />
                      {txt.card.actions.edit}
                    </Button>

                    <Button
                      size="sm"
                      variant="outline"
                      loading={isVerifying}
                      onClick={() => void runVerify(pkg)}
                    >
                      <ShieldCheck className="w-3.5 h-3.5" />
                      {txt.card.actions.verify}
                    </Button>
                  </div>

                  <div className="flex flex-wrap items-center gap-1.5">
                    {isOversizeSfx && (
                      <Button
                        size="sm"
                        variant="secondary"
                        data-testid="vault-convert-folder-btn"
                        loading={isConvertingFolder}
                        onClick={() => void handleConvertToInstallerFolder(pkg)}
                        className="border-amber-500/45 bg-amber-500/15 text-amber-900 dark:text-amber-200 hover:bg-amber-500/25"
                      >
                        <FolderCheck className="w-3.5 h-3.5" />
                        <span>{txt.card.actions.convertToSafeFolder}</span>
                      </Button>
                    )}

                    {!pkg.isStandaloneSfx && !isInstallerFolder && (
                      <Button
                        size="sm"
                        variant="ghost"
                        data-testid="vault-convert-folder-btn"
                        loading={isConvertingFolder}
                        onClick={() => void handleConvertToInstallerFolder(pkg)}
                        title={txt.card.actions.convertToFolder}
                      >
                        <FolderCheck className="w-3.5 h-3.5" />
                        <span className="hidden sm:inline">{txt.card.actions.convertToFolder}</span>
                      </Button>
                    )}

                    {!pkg.isStandaloneSfx && pkg.fileSizeBytes <= 3_758_096_384 && (
                      <Button
                        size="sm"
                        variant="ghost"
                        loading={isExportingSfx}
                        onClick={() => void handleExportSfx(pkg)}
                        title={txt.card.actions.exportSfx}
                      >
                        <FileOutput className="w-3.5 h-3.5" />
                        <span className="hidden sm:inline">{txt.card.actions.exportSfx}</span>
                      </Button>
                    )}

                    <Button
                      size="sm"
                      variant="ghost"
                      onClick={() => void handleOpenFolder(pkg.path)}
                      title={txt.card.actions.openExplorer}
                    >
                      <ExternalLink className="w-3.5 h-3.5" />
                      <span className="hidden lg:inline">{txt.card.actions.openExplorer}</span>
                    </Button>

                      <Button
                        size="sm"
                        variant="ghost"
                        onClick={() => {
                          setLanSharePkg(pkg);
                          setLanOpen(true);
                        }}
                        title={language === 'ar' ? 'مشاركة عبر الشبكة المحلية' : 'Share over LAN'}
                      >
                        <Wifi className="w-3.5 h-3.5" />
                      </Button>
                      <Button
                        size="sm"
                        variant="ghost"
                        className="text-rose-600 dark:text-rose-400 hover:bg-rose-500/10"
                        onClick={() => setDeleteTarget(pkg)}
                        title={txt.card.actions.delete}
                      >
                      <Trash2 className="w-3.5 h-3.5" />
                    </Button>
                  </div>
                </div>
              </Card>
            );
          })}
        </div>
      )}

      {/* Inspector Modal */}
      <InspectModal
        open={Boolean(inspectResult)}
        language={language}
        inspection={inspectResult}
        onClose={() => setInspectResult(null)}
        onRestore={(path, mode) => {
          setInspectResult(null);
          handleRestoreHandoff(path, mode);
        }}
      />

      {/* BLAKE3 Verification Report Modal */}
      <VerifyReportModal
        open={Boolean(verifyResult)}
        language={language}
        report={verifyResult}
        onClose={() => setVerifyResult(null)}
      />

      {/* Password Prompt Modal */}
      <VaultPasswordModal
        open={Boolean(pendingAction)}
        language={language}
        packageName={pendingAction?.pkg.packageName ?? ''}
        loading={passwordLoading}
        error={passwordError}
        onSubmit={(pwd) => {
          if (!pendingAction) return;
          if (pendingAction.kind === 'inspect') {
            void runInspect(pendingAction.pkg, pwd);
          } else if (pendingAction.kind === 'edit') {
            void runEdit(pendingAction.pkg, pwd);
          } else {
            void runVerify(pendingAction.pkg, pwd);
          }
        }}
        onClose={() => {
          setPendingAction(null);
          setPasswordError(null);
        }}
      />

      {/* Incremental Package Editor Modal */}
      <PackageEditorModal
        open={Boolean(editTarget)}
        language={language}
        pkg={editTarget?.pkg ?? null}
        inspection={editTarget?.inspection ?? null}
        initialPassword={editTarget?.password}
        onClose={() => setEditTarget(null)}
      />

      {/* Delete Confirmation Modal */}
      <DeleteConfirmModal
        open={Boolean(deleteTarget)}
        language={language}
        pkg={deleteTarget}
        loading={deleting}
        onConfirm={() => void handleDeleteConfirm()}
        onClose={() => setDeleteTarget(null)}
      />

      <LanTransferModal
        open={lanOpen}
        onClose={() => setLanOpen(false)}
        language={language}
        packages={packages}
        initialSharePackage={lanSharePkg}
        vaultDir={settings?.vaultDir}
        onReceived={() => {
          void queryClient.invalidateQueries({ queryKey: ['clonebox-vault-packages'] });
        }}
      />
    </div>
  );
};

export default VaultPage;
