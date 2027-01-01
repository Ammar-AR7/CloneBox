import React, { useMemo, useState } from 'react';
import { useQuery } from '@tanstack/react-query';
import { open as openDialog, save } from '@tauri-apps/plugin-dialog';
import {
  AlertTriangle,
  CheckCircle2,
  Clock,
  Cpu,
  Eye,
  EyeOff,
  FileArchive,
  FolderCheck,
  FolderOutput,
  Gauge,
  HardDrive,
  Layers,
  Lock,
  PauseCircle,
  ShieldAlert,
  ShieldCheck,
  Skull,
  Sparkles,
  TerminalSquare,
  Zap,
} from 'lucide-react';
import { Badge, Button, Card, Input, PlainTechHint, Switch } from '@/shared/ui';
import { cloneboxApi, isTauriRuntime } from '@/core/ipc/cloneboxApi';
import { useUIStore } from '@/core/store/useUIStore';
import { useJobStore } from '@/core/store/useJobStore';
import { BidiBytes, BidiDuration, BidiSpeed, BidiValue } from '@/shared/utils/format';
import type {
  CompressionPolicy,
  ComputeBackend,
  DriveInfo,
  InstalledApp,
  JobPriority,
  LockingProcessInfo,
  PackOutputMode,
  PostPackCleanupMode,
} from '@/types/clonebox';
import {
  buildFallbackCompressionEstimate,
  computePackRequiredOutputBytes,
  evaluatePasswordStrength,
  getCompressionProfile,
  getDefaultOutputFileName,
  getPackCopy,
  joinWindowsPath,
  matchDriveForPath,
  sanitizePackageName,
  SFX_SAFE_CEILING_BYTES,
} from './utils';

export interface UncompressedBreakdown {
  totalBytes: number;
  runtimeBytes: number;
  memoryBytes: number;
  cacheBytes: number;
}

interface StepSecurityProps {
  packageName: string;
  onChangePackageName: (name: string) => void;
  outputPath: string;
  onChangeOutputPath: (path: string) => void;
  compressionLevel: number;
  onChangeCompressionLevel: (level: number) => void;
  encryptWithPassword: boolean;
  onToggleEncryption: (enabled: boolean) => void;
  password: string;
  onChangePassword: (pw: string) => void;
  confirmPassword: string;
  onChangeConfirmPassword: (pw: string) => void;
  outputMode: PackOutputMode;
  onChangeOutputMode: (mode: PackOutputMode) => void;
  oversizeAutoSwitched?: boolean;
  targetPathsForGuard: string[];
  uncompressedBreakdown?: UncompressedBreakdown;
  drives?: DriveInfo[];
  turboMode?: boolean;
  onToggleTurboMode?: (enabled: boolean) => void;
  compressionPolicy?: CompressionPolicy;
  onChangeCompressionPolicy?: (policy: CompressionPolicy) => void;
  computeBackend?: ComputeBackend;
  onChangeComputeBackend?: (backend: ComputeBackend) => void;
  jobPriority?: JobPriority;
  onChangeJobPriority?: (priority: JobPriority) => void;
  sampleAppIds?: string[];
  sampleExtraPaths?: string[];
  includeRuntime?: boolean;
  includeCache?: boolean;
  exclusionGlobs?: string[];
  reservedBytesOnDrive?: number;
  activeJobsOnSameDrive?: number;
  runningSelectedApps?: InstalledApp[];
  createSystemRestorePoint?: boolean;
  onToggleCreateSystemRestorePoint?: (enabled: boolean) => void;
  backupEnvBeforePack?: boolean;
  onToggleBackupEnvBeforePack?: (enabled: boolean) => void;
  postPackCleanupMode?: PostPackCleanupMode;
  onChangePostPackCleanupMode?: (mode: PostPackCleanupMode) => void;
}

export const StepSecurity: React.FC<StepSecurityProps> = ({
  packageName,
  onChangePackageName,
  outputPath,
  onChangeOutputPath,
  compressionLevel,
  onChangeCompressionLevel,
  encryptWithPassword,
  onToggleEncryption,
  password,
  onChangePassword,
  confirmPassword,
  onChangeConfirmPassword,
  outputMode,
  onChangeOutputMode,
  oversizeAutoSwitched = false,
  targetPathsForGuard,
  uncompressedBreakdown,
  drives: drivesProp,
  turboMode = true,
  onToggleTurboMode,
  compressionPolicy = 'smart_probe_all',
  onChangeCompressionPolicy,
  computeBackend = 'hybrid',
  onChangeComputeBackend,
  jobPriority = 'normal',
  onChangeJobPriority,
  sampleAppIds = [],
  sampleExtraPaths = [],
  includeRuntime = true,
  includeCache = true,
  exclusionGlobs = [],
  reservedBytesOnDrive = 0,
  activeJobsOnSameDrive = 0,
  runningSelectedApps = [],
  createSystemRestorePoint = false,
  onToggleCreateSystemRestorePoint,
  backupEnvBeforePack = false,
  onToggleBackupEnvBeforePack,
  postPackCleanupMode = 'none',
  onChangePostPackCleanupMode,
}) => {
  const exportSfxExe = outputMode === 'exe_only' || outputMode === 'both';
  const hasCompanionStub = exportSfxExe || outputMode === 'installer_folder';
  const language = useUIStore((s) => s.language);
  const addToast = useJobStore((s) => s.addToast);
  const copy = getPackCopy(language);

  const [showPw, setShowPw] = useState(false);
  const [checkingLocks, setCheckingLocks] = useState(false);
  const [terminatingLocks, setTerminatingLocks] = useState(false);
  const [lockChecked, setLockChecked] = useState(false);
  const [lockingProcesses, setLockingProcesses] = useState<LockingProcessInfo[]>([]);

  const compressionMeta = getCompressionProfile(compressionLevel, language);
  const pwStrength = evaluatePasswordStrength(password, language);
  const passwordMismatch =
    encryptWithPassword && confirmPassword.length > 0 && password !== confirmPassword;

  const totalBytes = uncompressedBreakdown?.totalBytes ?? 0;
  const runtimeBytes = uncompressedBreakdown?.runtimeBytes ?? 0;
  const memoryBytes = uncompressedBreakdown?.memoryBytes ?? 0;
  const cacheBytes = uncompressedBreakdown?.cacheBytes ?? 0;

  const fallbackEstimate = useMemo(
    () =>
      buildFallbackCompressionEstimate({
        totalBytes,
        runtimeBytes,
        memoryBytes,
        cacheBytes,
        level: compressionLevel,
        encrypted: encryptWithPassword,
        exportSfx: exportSfxExe,
        compressionPolicy,
        computeBackend,
      }),
    [
      totalBytes,
      runtimeBytes,
      memoryBytes,
      cacheBytes,
      compressionLevel,
      encryptWithPassword,
      exportSfxExe,
      compressionPolicy,
      computeBackend,
    ]
  );

  const computeStatusQuery = useQuery({
    queryKey: ['compute-backends'],
    queryFn: async () => {
      if (typeof cloneboxApi.detectComputeBackends !== 'function') return null;
      try {
        return await cloneboxApi.detectComputeBackends();
      } catch {
        return null;
      }
    },
    enabled: isTauriRuntime(),
    staleTime: 60_000,
    retry: false,
  });
  const computeStatus = computeStatusQuery.data ?? null;

  const estimateQuery = useQuery({
    queryKey: [
      'pack',
      'compression-estimate',
      totalBytes,
      runtimeBytes,
      memoryBytes,
      cacheBytes,
      compressionLevel,
      encryptWithPassword,
      exportSfxExe,
      compressionPolicy,
      computeBackend,
      sampleAppIds.join(','),
      sampleExtraPaths.join('|'),
      targetPathsForGuard.join('|'),
      includeRuntime,
      includeCache,
      exclusionGlobs.join('|'),
    ],
    queryFn: () =>
      cloneboxApi.estimateCompressionProfile({
        totalBytes,
        runtimeBytes,
        memoryBytes,
        cacheBytes,
        level: compressionLevel,
        encrypted: encryptWithPassword,
        exportSfx: exportSfxExe,
        compressionPolicy,
        computeBackend,
        ...(sampleAppIds.length > 0 ? { appIds: sampleAppIds } : {}),
        ...(sampleExtraPaths.length > 0 ? { extraPaths: sampleExtraPaths } : {}),
        ...(targetPathsForGuard.length > 0 ? { targetPaths: targetPathsForGuard } : {}),
        includeRuntime,
        includeCache,
        exclusionGlobs,
      }),
    enabled: isTauriRuntime(),
    placeholderData: fallbackEstimate,
    staleTime: 1000 * 30,
  });

  const estimate = estimateQuery.data ?? fallbackEstimate;
  const clampToTotal = (v: number) => (totalBytes > 0 ? Math.min(v, totalBytes) : v);
  const displayEstOutputBytes = clampToTotal(estimate.selected.estimatedOutputBytes);
  const displayEstMinBytes =
    estimate.selected.estimatedMinBytes !== undefined
      ? clampToTotal(estimate.selected.estimatedMinBytes)
      : undefined;
  const displayEstMaxBytes =
    estimate.selected.estimatedMaxBytes !== undefined
      ? clampToTotal(estimate.selected.estimatedMaxBytes)
      : undefined;
  const displaySavingsPercent =
    totalBytes > 0
      ? Math.max(0, Math.min(99, Math.round((1 - displayEstOutputBytes / totalBytes) * 100)))
      : estimate.selected.savingsPercent;
  const isOversizeForExe = displayEstOutputBytes > SFX_SAFE_CEILING_BYTES;
  const showOversizeGuard =
    isOversizeForExe &&
    (exportSfxExe || (oversizeAutoSwitched && outputMode === 'installer_folder'));
  const fastPreset = estimate.presets.find((p) => p.tier === 'fast') ?? estimate.presets[0];
  const balancedPreset = estimate.presets.find((p) => p.tier === 'balanced') ?? estimate.presets[1];
  const ultraPreset = estimate.presets.find((p) => p.tier === 'ultra') ?? estimate.presets[2];

  const drivesQuery = useQuery({
    queryKey: ['pack', 'system-drives'],
    queryFn: async () => (await cloneboxApi.getSystemDrives()) ?? [],
    enabled: drivesProp === undefined,
    staleTime: 30_000,
    retry: false,
  });

  const drives = drivesProp ?? (Array.isArray(drivesQuery.data) ? drivesQuery.data : []);
  const matchedDrive = useMemo(
    () => matchDriveForPath(outputPath, drives),
    [outputPath, drives]
  );
  const requiredOutputBytes = useMemo(
    () =>
      computePackRequiredOutputBytes({
        estimatedArchiveBytes: displayEstOutputBytes,
        outputMode,
        uncompressedTotalBytes: totalBytes,
      }),
    [displayEstOutputBytes, outputMode, totalBytes]
  );
  const effectiveFreeBytes = matchedDrive
    ? Math.max(0, matchedDrive.freeBytes - reservedBytesOnDrive)
    : 0;
  const hasInsufficientDriveSpace = Boolean(
    matchedDrive &&
      Number.isFinite(matchedDrive.freeBytes) &&
      effectiveFreeBytes < requiredOutputBytes
  );
  const targetDriveLabel = matchedDrive
    ? matchedDrive.letter.replace(/\\+$/, '')
    : outputPath.trim().match(/^([A-Za-z]:)/)?.[1]?.toUpperCase() || '';

  const handleChooseOutputPath = async () => {
    if (!isTauriRuntime()) {
      addToast({
        title: language === 'ar' ? 'بيئة سطح المكتب مطلوبة' : 'Desktop runtime required',
        description:
          language === 'ar'
            ? 'يمكنك تعديل مسار الحفظ يدوياً في الحقل عند المعاينة في المتصفح.'
            : 'Edit the output path manually when previewing outside Tauri.',
        variant: 'info',
      });
      return;
    }
    try {
      if (outputMode === 'installer_folder') {
        const picked = await openDialog({
          directory: true,
          multiple: false,
          title: copy.step3.browseSave,
        });
        if (typeof picked === 'string' && picked.trim()) {
          const cleanName = sanitizePackageName(packageName);
          const trimmed = picked.trim().replace(/[\\/]+$/, '');
          const alreadyNamed = trimmed.toLowerCase().endsWith(cleanName.toLowerCase());
          onChangeOutputPath(alreadyNamed ? trimmed : joinWindowsPath(trimmed, cleanName));
        }
        return;
      }
      const isExeOnly = outputMode === 'exe_only';
      const defaultFile = getDefaultOutputFileName(packageName, outputMode);
      const picked = await save({
        title: copy.step3.browseSave,
        defaultPath: outputPath || defaultFile,
        filters: isExeOnly
          ? [{ name: 'CloneBox Self-Extracting Installer', extensions: ['exe'] }]
          : [{ name: 'CloneBox Package', extensions: ['clonebox'] }],
      });
      if (picked) {
        onChangeOutputPath(picked);
      }
    } catch (err) {
      addToast({
        title: language === 'ar' ? 'تعذر اختيار مسار الحفظ' : 'Save dialog failed',
        description: err instanceof Error ? err.message : String(err),
        variant: 'danger',
      });
    }
  };

  const handleCheckLocks = async () => {
    setCheckingLocks(true);
    try {
      const res = await cloneboxApi.checkLockingProcesses({ paths: targetPathsForGuard });
      setLockingProcesses(res);
      setLockChecked(true);
    } catch (err) {
      addToast({
        title: language === 'ar' ? 'تعذر فحص العمليات' : 'Process check failed',
        description: err instanceof Error ? err.message : String(err),
        variant: 'warning',
      });
    } finally {
      setCheckingLocks(false);
    }
  };

  const handleTerminateLocks = async () => {
    if (lockingProcesses.length === 0) return;
    setTerminatingLocks(true);
    try {
      const pids = lockingProcesses.map((p) => p.pid);
      const terminatedPids = await cloneboxApi.terminateProcesses({ pids });
      const recheck = await cloneboxApi.checkLockingProcesses({ paths: targetPathsForGuard });
      setLockingProcesses(recheck);
      setLockChecked(true);
      if (recheck.length === 0) {
        addToast({
          title: language === 'ar' ? 'تم إغلاق العمليات بأمان' : 'Processes terminated safely',
          variant: 'success',
        });
      } else {
        const closedCount = Array.isArray(terminatedPids) ? terminatedPids.length : 0;
        addToast({
          title:
            language === 'ar'
              ? 'بعض العمليات محمية من الإغلاق — يمكنك المتابعة بأمان'
              : 'Protected processes refused termination — safe to proceed',
          description:
            language === 'ar'
              ? `${
                  closedCount > 0 ? `تم إغلاق ${closedCount} من أصل ${pids.length} عملية. ` : ''
                }برامج النظام ومكافحات الفيروسات تمنع إغلاقها لحماية نفسها. التغليف للقراءة فقط ولن يضر البرنامج أو يفسد الحزمة؛ سيتخطى CloneBox أي ملف مقفول ويعرض لك تقريره بعد الانتهاء.`
              : `${
                  closedCount > 0 ? `Closed ${closedCount} of ${pids.length} processes. ` : ''
                }System and antivirus self-defense processes refuse force-close. Packing is read-only and safe to continue — any strictly locked files will be cleanly skipped and reported at the end.`,
          variant: 'info',
        });
      }
    } catch {
      addToast({
        title:
          language === 'ar'
            ? 'تعذّر إغلاق العمليات المحمية — يمكنك المتابعة بأمان'
            : 'Could not close protected processes — safe to proceed',
        description:
          language === 'ar'
            ? 'التغليف للقراءة فقط ولا يضر البرنامج الشغال ولا يفسد الحزمة. يمكنك متابعة التغليف وسيتخطى CloneBox أي ملف مقفول بأمان مع عرض تقريره عند الانتهاء.'
            : 'Packing is read-only and will not harm running apps or corrupt the bundle. You can safely proceed and CloneBox will skip and report any strictly locked files.',
        variant: 'warning',
      });
    } finally {
      setTerminatingLocks(false);
    }
  };

  return (
    <div className="space-y-4">
      {/* Package Identity & Output Path */}
      <Card className="p-4 sm:p-5 space-y-4">
        <div className="flex items-center gap-2">
          <FileArchive className="w-4 h-4 text-[var(--color-primary,#00A0FF)]" />
          <h2 className="text-sm font-bold text-[var(--color-title,#0E284D)]">
            {copy.step3.packageInfoTitle}
          </h2>
        </div>

        <div className="grid grid-cols-1 md:grid-cols-2 gap-3.5">
          <Input
            label={copy.step3.packageName}
            value={packageName}
            onChange={(e) => onChangePackageName(e.target.value)}
            placeholder="my-dev-bundle"
          />

          <div className="space-y-1.5">
            <label className="block text-xs font-semibold text-[var(--color-title,#0E284D)]">
              {copy.step3.outputPath}
            </label>
            <div className="flex items-center gap-2">
              <Input
                dir="ltr"
                value={outputPath}
                onChange={(e) => onChangeOutputPath(e.target.value)}
                placeholder="C:\Users\...\CloneBox\Vault\bundle.clonebox"
                className="font-mono text-xs"
              />
              <Button
                variant="outline"
                size="md"
                onClick={() => void handleChooseOutputPath()}
                className="shrink-0"
              >
                <FolderOutput className="w-4 h-4" />
                <span>{copy.step3.browseSave}</span>
              </Button>
            </div>
          </div>
        </div>

        {/* Pre-Pack Streaming & Drive Free-Space Guard */}
        {outputPath.trim() && (
          <div
            data-testid="pack-drive-space-banner"
            className={`rounded-xl border px-3.5 py-2.5 flex flex-wrap items-center justify-between gap-2 text-xs ${
              hasInsufficientDriveSpace
                ? 'border-rose-500/45 bg-rose-500/10 text-rose-700 dark:text-rose-300'
                : 'border-emerald-500/35 bg-emerald-500/10 text-emerald-800 dark:text-emerald-200'
            }`}
          >
            <div className="flex items-start gap-2 min-w-0 flex-1">
              {hasInsufficientDriveSpace ? (
                <AlertTriangle className="w-4 h-4 text-rose-500 shrink-0 mt-0.5" />
              ) : (
                <HardDrive className="w-4 h-4 text-emerald-600 dark:text-emerald-400 shrink-0 mt-0.5" />
              )}
              <div className="min-w-0 space-y-0.5">
                <p className="font-bold">
                  {hasInsufficientDriveSpace
                    ? language === 'ar'
                      ? `مساحة القرص غير كافية على ${targetDriveLabel || 'القرص المختار'}`
                      : `Insufficient disk space on ${targetDriveLabel || 'target drive'}`
                    : language === 'ar'
                      ? `تدفق ضغط مباشر نحو القرص ${targetDriveLabel || 'الهدف'} بذاكرة RAM محدودة (~256 MB) دون ملء C:\\Temp`
                      : `Streams directly to ${targetDriveLabel || 'target drive'} with bounded RAM (~256 MB) without filling C:\\Temp`}
                </p>
                {matchedDrive && (
                  <p className="text-[11px] opacity-90 flex flex-wrap items-center gap-x-2 gap-y-0.5">
                    <span className="inline-flex items-center gap-1">
                      <span>{language === 'ar' ? 'المتاح:' : 'Free:'}</span>
                      <BidiBytes bytes={matchedDrive.freeBytes} lang={language} />
                    </span>
                    <span>•</span>
                    <span className="inline-flex items-center gap-1">
                      <span>{language === 'ar' ? 'المطلوب التقديري:' : 'Est. Required:'}</span>
                      <BidiBytes bytes={requiredOutputBytes} lang={language} />
                    </span>
                    {reservedBytesOnDrive > 0 && (
                      <>
                        <span>•</span>
                        <span className="inline-flex items-center gap-1 text-amber-700 dark:text-amber-300 font-semibold">
                          <span>
                            {language === 'ar' ? 'محجوز لحزم نشطة أخرى:' : 'Reserved by active packs:'}
                          </span>
                          <BidiBytes bytes={reservedBytesOnDrive} lang={language} />
                        </span>
                      </>
                    )}
                    {activeJobsOnSameDrive > 0 && (
                      <span className="block w-full text-amber-700 dark:text-amber-300 font-semibold pt-0.5">
                        {language === 'ar'
                          ? `⚠ توجد ${activeJobsOnSameDrive} حزمة نشطة تكتب حالياً على نفس القرص (${targetDriveLabel}) — قد تتقاسم سرعة القراءة/الكتابة.`
                          : `⚠ ${activeJobsOnSameDrive} active pack(s) are already writing to ${targetDriveLabel} — disk I/O throughput will be shared.`}
                      </span>
                    )}
                  </p>
                )}
              </div>
            </div>

            {matchedDrive && (
              <Badge
                variant={hasInsufficientDriveSpace ? 'danger' : 'success'}
                className="shrink-0 tabular-nums"
              >
                <span dir="ltr">{targetDriveLabel}</span>{' '}
                <BidiBytes bytes={matchedDrive.freeBytes} lang={language} />
              </Badge>
            )}
          </div>
        )}
      </Card>

      {/* Deflate/Brotli Compression, Policy, GPU & SFX */}
      <div className="grid grid-cols-1 lg:grid-cols-2 gap-4">
        <Card className="p-4 sm:p-5 space-y-3.5">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex items-center gap-2">
              <Gauge className="w-4 h-4 text-[var(--color-primary,#00A0FF)]" />
              <h3 className="text-sm font-bold text-[var(--color-title,#0E284D)]">
                {copy.step3.compressionTitle}
              </h3>
            </div>
            <Badge variant="primary" className="tabular-nums">
              Zstd L{compressionLevel} • {compressionMeta.label}
            </Badge>
          </div>

          <div className="flex flex-wrap items-center gap-2 text-[11px] text-[var(--color-muted,#475E7A)]">
            <span className="inline-flex items-center gap-1.5 px-2.5 py-1 rounded-lg border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/70 dark:bg-slate-900/50 font-semibold text-[var(--color-title,#0E284D)]">
              <Cpu className="w-3.5 h-3.5 text-[var(--color-primary,#00A0FF)] shrink-0" />
              <span className="truncate max-w-[230px]" title={estimate.cpuName}>
                {estimate.cpuName}
              </span>
              <span className="opacity-60">•</span>
              <span className="tabular-nums">
                {estimate.logicalCores} {language === 'ar' ? 'خيوط معالجة' : 'Threads'}
              </span>
            </span>
          </div>

          <input
            type="range"
            min={1}
            max={19}
            step={1}
            value={compressionLevel}
            onChange={(e) => onChangeCompressionLevel(Number(e.target.value))}
            className="w-full accent-[#00A0FF] cursor-pointer"
          />

          <div className="grid grid-cols-3 gap-2">
            <Button
              variant={compressionLevel <= 5 ? 'primary' : 'outline'}
              size="sm"
              className="flex-col h-auto py-2 gap-0.5"
              onClick={() => onChangeCompressionLevel(3)}
            >
              <span>{language === 'ar' ? 'سريع (3)' : 'Fast (3)'}</span>
              {fastPreset && (
                <span className="text-[10px] font-normal opacity-90 tabular-nums inline-flex items-center gap-1">
                  <BidiBytes bytes={clampToTotal(fastPreset.estimatedOutputBytes)} prefix="~" lang={language} />
                  <span>•</span>
                  <BidiDuration seconds={fastPreset.estimatedSeconds} prefix="~" lang={language} />
                </span>
              )}
            </Button>
            <Button
              variant={compressionLevel > 5 && compressionLevel <= 12 ? 'primary' : 'outline'}
              size="sm"
              className="flex-col h-auto py-2 gap-0.5"
              onClick={() => onChangeCompressionLevel(9)}
            >
              <span>{language === 'ar' ? 'متوازن (9)' : 'Balanced (9)'}</span>
              {balancedPreset && (
                <span className="text-[10px] font-normal opacity-90 tabular-nums inline-flex items-center gap-1">
                  <BidiBytes bytes={clampToTotal(balancedPreset.estimatedOutputBytes)} prefix="~" lang={language} />
                  <span>•</span>
                  <BidiDuration seconds={balancedPreset.estimatedSeconds} prefix="~" lang={language} />
                </span>
              )}
            </Button>
            <Button
              variant={compressionLevel > 12 ? 'primary' : 'outline'}
              size="sm"
              className="flex-col h-auto py-2 gap-0.5"
              onClick={() => onChangeCompressionLevel(17)}
            >
              <span>{language === 'ar' ? 'فائق (17)' : 'Ultra (17)'}</span>
              {ultraPreset && (
                <span className="text-[10px] font-normal opacity-90 tabular-nums inline-flex items-center gap-1">
                  <BidiBytes bytes={clampToTotal(ultraPreset.estimatedOutputBytes)} prefix="~" lang={language} />
                  <span>•</span>
                  <BidiDuration seconds={ultraPreset.estimatedSeconds} prefix="~" lang={language} />
                </span>
              )}
            </Button>
          </div>

          {/* Highlighted Live Forecast Card (Sample-Backed) */}
          <div
            data-testid="compression-estimate-card"
            className="rounded-xl border border-[#00A0FF]/30 bg-[#00A0FF]/[0.05] p-3 space-y-2.5"
          >
            <div className="flex flex-wrap items-center justify-between gap-1.5 text-[10px]">
              <Badge
                variant={estimate.basis === 'sampled' ? 'success' : 'warning'}
                className="text-[10px]"
              >
                <Sparkles className="w-3 h-3" />
                <span>
                  {estimate.basis === 'sampled'
                    ? language === 'ar'
                      ? `فحص حقيقي (${estimate.sampledFiles ?? 0} عينة)`
                      : `Real file sample (${estimate.sampledFiles ?? 0} files)`
                    : language === 'ar'
                      ? 'تقدير تقريبي احتياطي'
                      : 'Heuristic estimate'}
                </span>
              </Badge>
              {estimate.incompressibleShare !== undefined && estimate.incompressibleShare > 0 && (
                <span className="text-[var(--color-muted,#475E7A)] font-semibold tabular-nums">
                  {language === 'ar'
                    ? `نسبة الملفات غير القابلة للضغط: ${Math.round(estimate.incompressibleShare * 100)}%`
                    : `Incompressible share: ${Math.round(estimate.incompressibleShare * 100)}%`}
                </span>
              )}
            </div>

            <div className="grid grid-cols-1 sm:grid-cols-2 gap-2.5">
              <div className="flex items-start gap-2 min-w-0">
                <HardDrive className="w-4 h-4 text-[var(--color-primary,#00A0FF)] mt-0.5 shrink-0" />
                <div className="min-w-0">
                  <p className="text-[11px] font-semibold text-[var(--color-muted,#475E7A)]">
                    {language === 'ar' ? 'الحجم المتوقع بعد الضغط' : 'Est. Output Size'}
                  </p>
                  <p className="text-xs sm:text-sm font-extrabold tabular-nums text-[var(--color-title,#0E284D)] flex flex-wrap items-center gap-1.5">
                    <BidiBytes bytes={displayEstOutputBytes} lang={language} />
                    {totalBytes > 0 && (
                      <span className="text-[11px] font-semibold text-[var(--color-muted,#475E7A)] inline-flex items-center gap-1">
                        <BidiValue className="text-emerald-600 dark:text-emerald-400">
                          {`(~${displaySavingsPercent}%)`}
                        </BidiValue>
                      </span>
                    )}
                    {hasCompanionStub && (
                      <span className="text-[10px] font-semibold text-[var(--color-primary,#00A0FF)] inline-flex items-center gap-1">
                        <span>+</span>
                        <BidiBytes bytes={Math.round(6.5 * 1024 * 1024)} prefix="~" lang={language} />
                        <span>{language === 'ar' ? 'واجهة SFX' : 'SFX GUI'}</span>
                      </span>
                    )}
                  </p>
                  {totalBytes > 0 &&
                    displayEstMinBytes !== undefined &&
                    displayEstMaxBytes !== undefined && (
                      <p className="text-[10px] text-[var(--color-muted,#475E7A)] tabular-nums mt-0.5 flex flex-wrap items-center gap-1">
                        <span>{language === 'ar' ? 'النطاق الواقعي:' : 'Range:'}</span>
                        <BidiBytes bytes={displayEstMinBytes} lang={language} />
                        <span>–</span>
                        <BidiBytes bytes={displayEstMaxBytes} lang={language} />
                      </p>
                    )}
                </div>
              </div>

              <div className="flex items-start gap-2 min-w-0">
                <Clock className="w-4 h-4 text-[var(--color-primary,#00A0FF)] mt-0.5 shrink-0" />
                <div className="min-w-0">
                  <p className="text-[11px] font-semibold text-[var(--color-muted,#475E7A)]">
                    {language === 'ar' ? 'الوقت التقريبي المتوقع' : 'Est. Duration'}
                  </p>
                  <p className="text-xs sm:text-sm font-extrabold tabular-nums text-[var(--color-title,#0E284D)] flex flex-wrap items-center gap-1.5">
                    <BidiDuration
                      seconds={estimate.selected.estimatedSeconds}
                      prefix="~"
                      lang={language}
                    />
                    <span className="text-[11px] font-semibold text-[var(--color-muted,#475E7A)] inline-flex items-center gap-0.5">
                      <span>(</span>
                      <BidiSpeed mbps={estimate.selected.throughputMbps} lang={language} />
                      <span>)</span>
                    </span>
                  </p>
                </div>
              </div>
            </div>
          </div>

          {/* Compression Policy Selector + Force All Checkbox */}
          {onChangeCompressionPolicy && (
            <div className="space-y-2 pt-2 border-t border-[var(--surface-border,#DDE7F3)]">
              <label className="text-xs font-bold text-[var(--color-title,#0E284D)] block">
                {language === 'ar' ? 'سياسة الضغط للملفات' : 'Compression Policy'}
              </label>
              <label className="flex items-start gap-2.5 p-2.5 rounded-xl border border-[#00A0FF]/35 bg-[#00A0FF]/[0.04] cursor-pointer">
                <input
                  type="checkbox"
                  data-testid="force-compress-all-checkbox"
                  checked={compressionPolicy === 'force_compress_all'}
                  onChange={(e) =>
                    onChangeCompressionPolicy(
                      e.target.checked ? 'force_compress_all' : 'smart_probe_all'
                    )
                  }
                  className="mt-0.5 h-4 w-4 accent-[#00A0FF] shrink-0"
                />
                <div className="min-w-0">
                  <span className="block text-xs font-bold text-[var(--color-title,#0E284D)]">
                    {language === 'ar'
                      ? 'ضغط حقيقي لكل أنواع الملفات (بما فيها .pak وملفات الألعاب)'
                      : 'Force real compression for all file types (incl. .pak & game assets)'}
                  </span>
                  <span className="block text-[10px] text-[var(--color-muted,#475E7A)] leading-snug">
                    {language === 'ar'
                      ? 'يُلغي تخطي الامتدادات تماماً ويختبر كل ملف فعلياً؛ الملفات المشفّرة أو المضغوطة مسبقاً تُحفظ خاماً تلقائياً فقط إذا كان الضغط سيزيد حجمها.'
                      : 'Disables skipping completely and tries real compression on every file; keeps raw bytes only if compressed output >= input.'}
                  </span>
                </div>
              </label>
              <div className="grid grid-cols-3 gap-1.5" role="radiogroup" aria-label="Compression policy">
                {(
                  [
                    {
                      id: 'smart_probe_all' as CompressionPolicy,
                      label: language === 'ar' ? 'فحص ذكي' : 'Smart Probe',
                    },
                    {
                      id: 'force_compress_all' as CompressionPolicy,
                      label: language === 'ar' ? 'ضغط الكل' : 'Force All',
                    },
                    {
                      id: 'fast_skip' as CompressionPolicy,
                      label: language === 'ar' ? 'تخطي سريع' : 'Fast Skip',
                    },
                  ] as const
                ).map((item) => (
                  <button
                    key={item.id}
                    type="button"
                    role="radio"
                    aria-checked={compressionPolicy === item.id}
                    onClick={() => onChangeCompressionPolicy(item.id)}
                    className={`rounded-lg border px-2 py-1.5 text-[11px] font-bold transition-all ${
                      compressionPolicy === item.id
                        ? 'border-[#00A0FF] bg-[#00A0FF]/12 text-[var(--color-title,#0E284D)]'
                        : 'border-[var(--surface-border,#DDE7F3)] text-[var(--color-muted,#475E7A)] hover:border-[#00A0FF]/40'
                    }`}
                  >
                    {item.label}
                  </button>
                ))}
              </div>
            </div>
          )}

          {/* Compute Backend (CPU / GPU / Hybrid) & Job Priority */}
          {(onChangeComputeBackend || onChangeJobPriority) && (
            <div className="space-y-2.5 pt-2 border-t border-[var(--surface-border,#DDE7F3)]">
              {onChangeComputeBackend && (
                <div className="space-y-1.5">
                  <div className="flex flex-wrap items-center justify-between gap-1.5">
                    <label className="text-xs font-bold text-[var(--color-title,#0E284D)] flex items-center gap-1.5">
                      <Zap className="w-3.5 h-3.5 text-[var(--color-primary,#00A0FF)]" />
                      <span>{language === 'ar' ? 'عتاد المعالجة (CPU / GPU)' : 'Compute Backend'}</span>
                    </label>
                    <Badge
                      variant={computeStatus?.gpuAvailable ? 'success' : 'neutral'}
                      className="text-[10px]"
                    >
                      {computeStatus?.gpuAvailable
                        ? `${computeStatus.adapterName ?? 'GPU'}${computeStatus.vramMb ? ` • ${computeStatus.vramMb} MB` : ''}`
                        : language === 'ar'
                          ? 'تحويل تلقائي لـ CPU'
                          : 'Auto CPU fallback'}
                    </Badge>
                  </div>
                  <div className="grid grid-cols-3 gap-1.5" role="radiogroup" aria-label="Compute backend">
                    {(
                      [
                        { id: 'hybrid' as ComputeBackend, label: language === 'ar' ? 'مدمج (CPU+GPU)' : 'Hybrid' },
                        { id: 'gpu' as ComputeBackend, label: language === 'ar' ? 'كرت الشاشة (GPU)' : 'GPU Assist' },
                        { id: 'cpu' as ComputeBackend, label: language === 'ar' ? 'المعالج (CPU)' : 'CPU Only' },
                      ] as const
                    ).map((b) => (
                      <button
                        key={b.id}
                        type="button"
                        role="radio"
                        aria-checked={computeBackend === b.id}
                        onClick={() => onChangeComputeBackend(b.id)}
                        className={`rounded-lg border px-2 py-1.5 text-[11px] font-bold transition-all ${
                          computeBackend === b.id
                            ? 'border-[#00A0FF] bg-[#00A0FF]/12 text-[var(--color-title,#0E284D)]'
                            : 'border-[var(--surface-border,#DDE7F3)] text-[var(--color-muted,#475E7A)] hover:border-[#00A0FF]/40'
                        }`}
                      >
                        {b.label}
                      </button>
                    ))}
                  </div>
                  <p className="text-[10px] text-[var(--color-muted,#475E7A)] leading-snug">
                    {language === 'ar'
                      ? 'يستخدم Zstd (v1.6) للضغط والفك الفائق بسرعة وقوة أعلى، مع توافق كامل لفك الحزم القديمة (Deflate SIMD / Brotli). ويسرّع Direct3D 11 Compute فحص العشوائية.'
                      : 'Powered by Zstd (v1.6) for fast, high-ratio compression with full backward compatibility for older Deflate/Brotli archives. Direct3D 11 Compute assists entropy pre-scanning.'}
                  </p>
                </div>
              )}

              {onChangeJobPriority && (
                <div className="space-y-1.5">
                  <label className="text-xs font-bold text-[var(--color-title,#0E284D)] flex items-center gap-1.5">
                    <PauseCircle className="w-3.5 h-3.5 text-[var(--color-primary,#00A0FF)]" />
                    <span>{language === 'ar' ? 'أولوية الحزمة عند التغليف المتعدد' : 'Queue Priority'}</span>
                  </label>
                  <div className="grid grid-cols-3 gap-1.5" role="radiogroup" aria-label="Pack priority">
                    {(
                      [
                        { id: 'low' as JobPriority, label: language === 'ar' ? 'منخفضة' : 'Low' },
                        { id: 'normal' as JobPriority, label: language === 'ar' ? 'عادية' : 'Normal' },
                        { id: 'high' as JobPriority, label: language === 'ar' ? 'عالية' : 'High' },
                      ] as const
                    ).map((p) => (
                      <button
                        key={p.id}
                        type="button"
                        role="radio"
                        aria-checked={jobPriority === p.id}
                        onClick={() => onChangeJobPriority(p.id)}
                        className={`rounded-lg border px-2 py-1.5 text-[11px] font-bold transition-all ${
                          jobPriority === p.id
                            ? 'border-[#00A0FF] bg-[#00A0FF]/12 text-[var(--color-title,#0E284D)]'
                            : 'border-[var(--surface-border,#DDE7F3)] text-[var(--color-muted,#475E7A)] hover:border-[#00A0FF]/40'
                        }`}
                      >
                        {p.label}
                      </button>
                    ))}
                  </div>
                </div>
              )}
            </div>
          )}

          <div className="pt-1 border-t border-[var(--surface-border,#DDE7F3)]">
            <Switch
              checked={turboMode}
              onChange={(checked) => onToggleTurboMode?.(checked)}
              label={
                language === 'ar'
                  ? `الوضع التوربيني (100% من المعالج — ${estimate.logicalCores} خيوط)`
                  : `Turbo CPU Boost (100% All Cores — ${estimate.logicalCores} Threads)`
              }
              description={
                language === 'ar'
                  ? 'يضغط ويُشفّر الأجزاء 16 م.ب بالتوازي على كافة أنوية المعالج مع تجاوز تلقائي للملفات غير القابلة للضغط وذاكرة محدودة.'
                  : 'Compresses & encrypts 16 MB chunks in parallel across all CPU cores, auto-skipping incompressible media with bounded RAM.'
              }
              className="w-full"
            />
          </div>

          <p className="text-xs text-[var(--color-muted,#475E7A)] leading-relaxed">
            {compressionMeta.description}
          </p>
        </Card>

        <Card className="p-4 sm:p-5 flex flex-col justify-between gap-3">
          <div className="space-y-2.5">
            <div className="flex items-center gap-2">
              <TerminalSquare className="w-4 h-4 text-[var(--color-primary,#00A0FF)]" />
              <h3 className="text-sm font-bold text-[var(--color-title,#0E284D)]">
                {copy.step3.sfxTitle}
              </h3>
            </div>
            <p className="text-xs text-[var(--color-muted,#475E7A)]">{copy.step3.sfxDesc}</p>

            <div className="grid grid-cols-1 gap-2" role="radiogroup" aria-label={copy.step3.sfxTitle}>
              {(
                [
                  {
                    mode: 'clonebox_only' as PackOutputMode,
                    title: copy.step3.modeCloneboxTitle,
                    desc: copy.step3.modeCloneboxDesc,
                    icon: <FileArchive className="w-4 h-4 text-[var(--color-primary,#00A0FF)] shrink-0" />,
                  },
                  {
                    mode: 'exe_only' as PackOutputMode,
                    title: copy.step3.modeExeOnlyTitle,
                    desc: copy.step3.modeExeOnlyDesc,
                    icon: <TerminalSquare className="w-4 h-4 text-emerald-500 shrink-0" />,
                    warnOversize: isOversizeForExe,
                  },
                  {
                    mode: 'both' as PackOutputMode,
                    title: copy.step3.modeBothTitle,
                    desc: copy.step3.modeBothDesc,
                    icon: <Layers className="w-4 h-4 text-amber-500 shrink-0" />,
                    warnOversize: isOversizeForExe,
                  },
                  {
                    mode: 'installer_folder' as PackOutputMode,
                    title: copy.step3.modeInstallerFolderTitle,
                    desc: copy.step3.modeInstallerFolderDesc,
                    badge: copy.step3.modeInstallerFolderBadge,
                    icon: <FolderCheck className="w-4 h-4 text-sky-500 shrink-0" />,
                  },
                ]
              ).map((opt) => {
                const active = outputMode === opt.mode;
                return (
                  <button
                    key={opt.mode}
                    type="button"
                    role="radio"
                    aria-checked={active}
                    onClick={() => onChangeOutputMode(opt.mode)}
                    className={`text-start rounded-xl border p-2.5 transition-all flex items-start gap-2.5 ${
                      active
                        ? 'border-[var(--color-primary,#00A0FF)] bg-[#00A0FF]/[0.07] ring-1 ring-[var(--color-primary,#00A0FF)]'
                        : 'border-[var(--surface-border,#DDE7F3)] hover:border-[#00A0FF]/40'
                    }`}
                  >
                    <div className="mt-0.5">{opt.icon}</div>
                    <div className="min-w-0 flex-1">
                      <div className="flex flex-wrap items-center gap-1.5">
                        <p className="text-xs font-bold text-[var(--color-title,#0E284D)]">
                          {opt.title}
                        </p>
                        {opt.badge && (
                          <Badge variant="success" className="text-[10px] px-1.5 py-0">
                            {opt.badge}
                          </Badge>
                        )}
                        {opt.warnOversize && (
                          <Badge variant="warning" className="text-[10px] px-1.5 py-0">
                            {language === 'ar' ? 'حد 4 ج.ب' : '> 3.5 GB Limit'}
                          </Badge>
                        )}
                      </div>
                      <p className="text-[11px] text-[var(--color-muted,#475E7A)] leading-snug">
                        {opt.desc}
                      </p>
                    </div>
                  </button>
                );
              })}
            </div>

            {showOversizeGuard && (
              <div
                data-testid="pack-oversize-sfx-guard"
                className="rounded-xl border border-amber-500/45 bg-amber-500/10 p-3 space-y-2"
              >
                <div className="flex items-start gap-2">
                  <AlertTriangle className="w-4 h-4 text-amber-500 shrink-0 mt-0.5" />
                  <div className="min-w-0 flex-1 space-y-1">
                    <div className="flex flex-wrap items-center gap-1.5">
                      <p className="text-xs font-extrabold text-amber-900 dark:text-amber-200">
                        {copy.step3.oversizeGuard.title}
                      </p>
                      {oversizeAutoSwitched && (
                        <Badge variant="success" className="text-[10px] px-1.5 py-0">
                          {copy.step3.oversizeGuard.autoSwitchedBadge}
                        </Badge>
                      )}
                    </div>
                    <p className="text-[11px] text-amber-800/90 dark:text-amber-300/90 leading-relaxed">
                      {oversizeAutoSwitched
                        ? copy.step3.oversizeGuard.descAutoSwitched
                        : copy.step3.oversizeGuard.descExeSelected}
                    </p>
                  </div>
                </div>
                <div className="flex flex-wrap items-center gap-2 pt-0.5">
                  {outputMode !== 'installer_folder' && (
                    <Button
                      size="sm"
                      variant="primary"
                      onClick={() => onChangeOutputMode('installer_folder')}
                    >
                      <FolderCheck className="w-3.5 h-3.5" />
                      <span>{copy.step3.oversizeGuard.switchToFolderBtn}</span>
                    </Button>
                  )}
                  <Button
                    size="sm"
                    variant="outline"
                    onClick={() => onChangeOutputMode('clonebox_only')}
                  >
                    <FileArchive className="w-3.5 h-3.5" />
                    <span>{copy.step3.oversizeGuard.switchToCloneboxBtn}</span>
                  </Button>
                </div>
              </div>
            )}
          </div>
        </Card>
      </div>

      {/* Password Encryption */}
      <Card className="p-4 sm:p-5 space-y-4">
        <div className="flex items-center gap-2">
          <Lock className="w-4 h-4 text-[var(--color-primary,#00A0FF)]" />
          <h3 className="text-sm font-bold text-[var(--color-title,#0E284D)]">
            {copy.step3.securityTitle}
          </h3>
        </div>

        <PlainTechHint
          isRtl={language === 'ar'}
          plain={
            language === 'ar'
              ? 'وضع كلمة مرور يحمي إعداداتك وحساباتك بحيث لا يستطيع أحد فتح الحزمة بدونها. أما خيار SFX فيحول الحزمة إلى ملف .exe يشتغل بنقرتين على أي ويندوز حتى لو لم يكن CloneBox مثبتاً.'
              : 'Adding a password locks your settings & tokens so nobody else can inspect or unpack the bundle. Enabling SFX turns the archive into a standalone .exe installer that runs with a double-click.'
          }
          tech="Encryption uses PBKDF2-HMAC-SHA256 key derivation + authenticated AES-256-GCM (CBXE chunks). Self-Extracting .exe appends the .clonebox payload + magic trailer CBXSFX01 onto clonebox-sfx-stub.exe."
        />

        <Switch
          checked={encryptWithPassword}
          onChange={onToggleEncryption}
          label={copy.step3.enableEncryption}
          description={copy.step3.enableEncryptionDesc}
          className="w-full"
        />

        {encryptWithPassword && (
          <div className="pt-2 space-y-3 border-t border-[var(--surface-border,#DDE7F3)]">
            <div className="grid grid-cols-1 md:grid-cols-2 gap-3">
              <div className="relative">
                <Input
                  type={showPw ? 'text' : 'password'}
                  label={copy.step3.password}
                  value={password}
                  onChange={(e) => onChangePassword(e.target.value)}
                  error={password.length === 0 ? copy.step3.passwordRequired : undefined}
                  className="pe-10"
                />
                <button
                  type="button"
                  onClick={() => setShowPw((v) => !v)}
                  aria-label="Toggle password visibility"
                  className="absolute top-[30px] end-3 p-1 text-[var(--color-muted,#475E7A)] hover:text-[var(--color-title,#0E284D)]"
                >
                  {showPw ? <EyeOff className="w-4 h-4" /> : <Eye className="w-4 h-4" />}
                </button>
              </div>

              <Input
                type={showPw ? 'text' : 'password'}
                label={copy.step3.confirmPassword}
                value={confirmPassword}
                onChange={(e) => onChangeConfirmPassword(e.target.value)}
                error={passwordMismatch ? copy.step3.passwordMismatch : undefined}
              />
            </div>

            {/* Strength Meter */}
            <div className="space-y-1">
              <div className="flex items-center justify-between text-xs">
                <span className="text-[var(--color-muted,#475E7A)]">
                  {language === 'ar' ? 'قوة كلمة المرور' : 'Password Strength'}
                </span>
                <span className="font-bold text-[var(--color-title,#0E284D)]">
                  {pwStrength.label}
                </span>
              </div>
              <div className="grid grid-cols-4 gap-1.5 h-1.5">
                {[1, 2, 3, 4].map((bar) => (
                  <div
                    key={bar}
                    className={`rounded-full transition-colors ${
                      pwStrength.score >= bar
                        ? pwStrength.colorClass
                        : 'bg-slate-200 dark:bg-slate-800'
                    }`}
                  />
                ))}
              </div>
            </div>
          </div>
        )}
      </Card>

      {/* Optional Safety Net Before Packing (Read-Only Default Off) */}
      {(onToggleCreateSystemRestorePoint || onToggleBackupEnvBeforePack) && (
        <Card data-testid="pack-safety-net-card" className="p-4 sm:p-5 space-y-3">
          <div className="flex items-center gap-2">
            <ShieldCheck className="w-4 h-4 text-emerald-500" />
            <div>
              <h3 className="text-sm font-bold text-[var(--color-title,#0E284D)]">
                {language === 'ar'
                  ? 'خيارات أمان إضافية قبل التغليف (اختياري)'
                  : 'Optional Pre-Pack Safety Options'}
              </h3>
              <p className="text-xs text-[var(--color-muted,#475E7A)]">
                {language === 'ar'
                  ? 'التغليف عملية قراءة فقط لا تعدّل نظامك — هذه الخيارات معطّلة افتراضياً ومتاحة للاطمئنان الإضافي.'
                  : 'Packing is read-only and never modifies your PC — these optional safeguards are off by default.'}
              </p>
            </div>
          </div>

          <div className="grid grid-cols-1 md:grid-cols-2 gap-2.5">
            {onToggleCreateSystemRestorePoint && (
              <label className="flex items-start gap-2.5 p-3 rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/40 dark:bg-slate-900/40 cursor-pointer">
                <input
                  type="checkbox"
                  checked={createSystemRestorePoint}
                  onChange={(e) => onToggleCreateSystemRestorePoint(e.target.checked)}
                  className="mt-0.5 h-4 w-4 accent-[var(--color-primary,#00A0FF)] shrink-0"
                />
                <div className="min-w-0 space-y-0.5">
                  <span className="block text-xs font-bold text-[var(--color-title,#0E284D)]">
                    {language === 'ar'
                      ? 'إنشاء نقطة استعادة للنظام (اختياري)'
                      : 'Create Windows Restore Point (optional)'}
                  </span>
                  <span className="block text-[11px] text-[var(--color-muted,#475E7A)]">
                    {language === 'ar'
                      ? 'يتطلب صلاحيات المسؤول (Admin) لحفظ نقطة رجوع قبل التغليف.'
                      : 'Requires Administrator privileges to create a restore point before packing.'}
                  </span>
                </div>
              </label>
            )}
            {onToggleBackupEnvBeforePack && (
              <label className="flex items-start gap-2.5 p-3 rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/40 dark:bg-slate-900/40 cursor-pointer">
                <input
                  type="checkbox"
                  checked={backupEnvBeforePack}
                  onChange={(e) => onToggleBackupEnvBeforePack(e.target.checked)}
                  className="mt-0.5 h-4 w-4 accent-[var(--color-primary,#00A0FF)] shrink-0"
                />
                <div className="min-w-0 space-y-0.5">
                  <span className="block text-xs font-bold text-[var(--color-title,#0E284D)]">
                    {language === 'ar'
                      ? 'حفظ نسخة احتياطية من متغيرات البيئة (ENV Snapshot)'
                      : 'Save Environment Variables backup (ENV Snapshot)'}
                  </span>
                  <span className="block text-[11px] text-[var(--color-muted,#475E7A)]">
                    {language === 'ar'
                      ? 'يحفظ لقطة JSON وملف .reg من متغيرات المستخدم والنظام الحالية.'
                      : 'Stores a JSON snapshot and .reg export of current user & system ENV.'}
                  </span>
                </div>
              </label>
            )}
          </div>
        </Card>
      )}

      {/* Running Process Guard */}
      <Card className="p-4 sm:p-5 space-y-3">
        <div className="flex flex-col sm:flex-row sm:items-center justify-between gap-2.5">
          <div className="flex items-start gap-2.5 min-w-0">
            <ShieldAlert className="w-4 h-4 text-amber-500 mt-0.5 shrink-0" />
            <div className="min-w-0">
              <h3 className="text-sm font-bold text-[var(--color-title,#0E284D)]">
                {copy.step3.processGuardTitle}
              </h3>
              <p className="text-xs text-[var(--color-muted,#475E7A)] mt-0.5">
                {copy.step3.processGuardDesc}
              </p>
            </div>
          </div>

          <Button
            variant="outline"
            size="sm"
            onClick={() => void handleCheckLocks()}
            loading={checkingLocks}
          >
            <span>{copy.step3.checkProcessesBtn}</span>
          </Button>
        </div>

        {runningSelectedApps.length > 0 && (
          <div
            data-testid="pack-running-wal-warning"
            className="rounded-xl border border-amber-500/45 bg-amber-500/10 p-3.5 flex flex-col sm:flex-row sm:items-center justify-between gap-3"
          >
            <div className="flex items-start gap-2.5 min-w-0">
              <AlertTriangle className="w-4 h-4 text-amber-500 shrink-0 mt-0.5" />
              <div className="min-w-0 space-y-1">
                <p className="text-xs font-bold text-amber-800 dark:text-amber-200">
                  {language === 'ar'
                    ? `تنبيه: توجد ${runningSelectedApps.length} برامج قيد التشغيل الآن (${runningSelectedApps.map((a) => a.name).join('، ')})`
                    : `Warning: ${runningSelectedApps.length} selected app(s) are currently running (${runningSelectedApps.map((a) => a.name).join(', ')})`}
                </p>
                <p className="text-[11px] text-amber-700/90 dark:text-amber-300/90 leading-relaxed">
                  {language === 'ar'
                    ? 'ترك قواعد البيانات مثل SQLite (.wal / .shm) أو المتصفحات مفتوحة أثناء التغليف قد يؤدي لتخطي ملفات مقفولة أو عدم تطابق الجلسات المفتوحة. يُفضل فحص وإغلاق البرامج قبل التغليف.'
                    : 'Leaving apps with active SQLite WAL journals or locked session files open during packing can skip locked files or capture mid-write state. Inspect & close running processes before packing.'}
                </p>
              </div>
            </div>
            <Button
              variant="outline"
              size="sm"
              loading={checkingLocks}
              onClick={() => void handleCheckLocks()}
              className="shrink-0 border-amber-500/50 bg-amber-500/15 text-amber-800 dark:text-amber-200 hover:bg-amber-500/25"
            >
              <span>
                {language === 'ar' ? 'فحص العمليات القافلة' : 'Inspect Running Locks'}
              </span>
            </Button>
          </div>
        )}

        <div className="rounded-xl border border-sky-500/25 bg-sky-500/5 px-3.5 py-2.5 flex items-start gap-2.5 text-xs leading-relaxed text-[var(--color-muted,#475E7A)]">
          <ShieldCheck className="w-4 h-4 text-[var(--color-primary,#00A0FF)] mt-0.5 shrink-0" />
          <div className="space-y-1 min-w-0">
            <p className="font-semibold text-[var(--color-title,#0E284D)]">
              {language === 'ar'
                ? 'التغليف آمن وللقراءة فقط: لا يضر البرنامج الشغال ولا يفسد الحزمة حتى لو تعذّر إغلاق برنامج محمي (مثل مكافح الفيروسات).'
                : 'Packing is safe & read-only: it will not harm running apps or corrupt the bundle even if a protected app (such as an antivirus) cannot be closed.'}
            </p>
            <p>
              {language === 'ar'
                ? 'إغلاق البرامج المفتوحة اختياري للحصول على لقطة مطابقة 100%؛ وإذا تعذّر إغلاق عملية محمية سيتخطى CloneBox أي ملف مقفول من النظام بأمان ويعرض لك تقريره بعد الانتهاء.'
                : 'Closing open apps is optional for a 100% consistent snapshot; if a protected process cannot be closed, CloneBox safely skips any strictly system-locked files and shows you a report when finished.'}
            </p>
          </div>
        </div>

        {lockChecked && lockingProcesses.length === 0 && (
          <div className="rounded-xl border border-emerald-500/30 bg-emerald-500/10 px-3.5 py-2.5 flex items-center gap-2 text-xs font-semibold text-emerald-700 dark:text-emerald-300">
            <CheckCircle2 className="w-4 h-4 shrink-0" />
            <span>{copy.step3.noLocks}</span>
          </div>
        )}

        {lockingProcesses.length > 0 && (
          <div className="rounded-xl border border-amber-500/35 bg-amber-500/5 p-3.5 space-y-3">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div className="flex items-center gap-2 text-xs font-bold text-amber-700 dark:text-amber-300">
                <AlertTriangle className="w-4 h-4 shrink-0" />
                <span>{copy.step3.locksFound(lockingProcesses.length)}</span>
              </div>
              <Button
                variant="danger"
                size="sm"
                onClick={() => void handleTerminateLocks()}
                loading={terminatingLocks}
              >
                <Skull className="w-3.5 h-3.5" />
                <span>{copy.step3.terminateAllBtn}</span>
              </Button>
            </div>

            <div className="space-y-2 max-h-48 overflow-y-auto pr-1">
              {lockingProcesses.map((proc) => (
                <div
                  key={proc.pid}
                  className="rounded-lg border border-[var(--surface-border,#DDE7F3)] bg-[var(--surface-card,#FFFFFF)] p-2.5 space-y-1"
                >
                  <div className="flex items-center justify-between gap-2">
                    <span className="text-xs font-bold text-[var(--color-title,#0E284D)]">
                      {proc.name}
                    </span>
                    <Badge variant="warning" className="font-mono">
                      PID {proc.pid}
                    </Badge>
                  </div>
                  <p dir="ltr" className="text-[10px] font-mono text-[var(--color-muted,#475E7A)] truncate">
                    {proc.exePath}
                  </p>
                </div>
              ))}
            </div>
          </div>
        )}
      </Card>

      {/* Verified Post-Pack Source Cleanup (Optional / Not Recommended) */}
      {onChangePostPackCleanupMode && (
        <Card
          data-testid="post-pack-cleanup-card"
          className={`p-4 sm:p-5 space-y-3 ${
            postPackCleanupMode !== 'none' ? 'border-amber-500/45 bg-amber-500/[0.03]' : ''
          }`}
        >
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex items-center gap-2">
              <AlertTriangle
                className={`w-4 h-4 ${
                  postPackCleanupMode !== 'none'
                    ? 'text-amber-500'
                    : 'text-[var(--color-muted,#475E7A)]'
                }`}
              />
              <h3 className="text-sm font-bold text-[var(--color-title,#0E284D)]">
                {language === 'ar'
                  ? 'حذف الأصل بعد التغليف (توفير المساحة)'
                  : 'Delete Source After Packing (Save Space)'}
              </h3>
            </div>
            <Badge variant="warning" className="text-[10px]">
              {language === 'ar' ? 'غير منصوح به' : 'Not Recommended'}
            </Badge>
          </div>
          <p className="text-xs text-[var(--color-muted,#475E7A)] leading-relaxed">
            {language === 'ar'
              ? 'خيار متقدم لتحرير المساحة بعد التغليف. لا يتم الحذف إلا كخطوة لاحقة بعد نجاح التغليف بدون ملفات مقفولة وبعد فحص سلامة الحزمة بالكامل عبر بصمة BLAKE3.'
              : 'Advanced space-saving option. Deletion runs ONLY after packing finishes with zero skipped files AND full BLAKE3 archive integrity verification passes.'}
          </p>

          <div
            className="grid grid-cols-1 sm:grid-cols-2 gap-2"
            role="radiogroup"
            aria-label={language === 'ar' ? 'حذف الأصل بعد التغليف' : 'Post-pack source cleanup'}
          >
            {(
              [
                {
                  id: 'none' as PostPackCleanupMode,
                  title: language === 'ar' ? 'الاحتفاظ بكل شيء (الافتراضي)' : 'Keep Everything (Default)',
                  desc:
                    language === 'ar'
                      ? 'لا يتم حذف أي ملف أصلي — الأكثر أماناً.'
                      : 'No original files are touched — safest choice.',
                },
                {
                  id: 'packed_only' as PostPackCleanupMode,
                  title:
                    language === 'ar' ? 'حذف العناصر المغلَّفة فقط' : 'Delete Packed Layers Only',
                  desc:
                    language === 'ar'
                      ? 'يحذف الطبقات والمسارات التي دخلت داخل الحزمة فقط.'
                      : 'Removes only the exact folders/layers included in the archive.',
                },
                {
                  id: 'runtime_only' as PostPackCleanupMode,
                  title:
                    language === 'ar' ? 'حذف ملفات البرنامج فقط (Runtime)' : 'Delete Runtime Only',
                  desc:
                    language === 'ar'
                      ? 'يحذف مجلد التثبيت الأساسي ويُبقي الذاكرة والحفظ والإعدادات.'
                      : 'Removes main install folder while keeping saves/memory/config.',
                },
                {
                  id: 'full_purge' as PostPackCleanupMode,
                  title:
                    language === 'ar' ? 'حذف كامل لجميع المتعلقات' : 'Full Source Purge',
                  desc:
                    language === 'ar'
                      ? 'يحذف التثبيت والذاكرة والكاش ومفاتيح الريجستري الآمنة للبرنامج.'
                      : 'Removes install, memory, cache, and safe app registry keys.',
                },
              ] as const
            ).map((opt) => {
              const active = postPackCleanupMode === opt.id;
              return (
                <button
                  key={opt.id}
                  type="button"
                  role="radio"
                  aria-checked={active}
                  onClick={() => onChangePostPackCleanupMode(opt.id)}
                  className={`text-start rounded-xl border p-2.5 transition-all space-y-0.5 ${
                    active
                      ? opt.id === 'none'
                        ? 'border-emerald-500/60 bg-emerald-500/10 ring-1 ring-emerald-500/50'
                        : 'border-amber-500/60 bg-amber-500/10 ring-1 ring-amber-500/50'
                      : 'border-[var(--surface-border,#DDE7F3)] hover:border-amber-500/40'
                  }`}
                >
                  <p className="text-xs font-bold text-[var(--color-title,#0E284D)]">{opt.title}</p>
                  <p className="text-[11px] text-[var(--color-muted,#475E7A)] leading-snug">
                    {opt.desc}
                  </p>
                </button>
              );
            })}
          </div>

          {postPackCleanupMode !== 'none' && (
            <div
              data-testid="post-pack-cleanup-warning"
              className="rounded-xl border border-rose-500/40 bg-rose-500/10 px-3.5 py-2.5 flex items-start gap-2 text-xs text-rose-800 dark:text-rose-200"
            >
              <ShieldAlert className="w-4 h-4 text-rose-500 shrink-0 mt-0.5" />
              <p className="leading-relaxed font-medium">
                {language === 'ar'
                  ? 'تحذير: سيُلغى الحذف تلقائياً إذا تخطى التغليف أي ملف مقفول أو إذا فشل فحص سلامة الأرشيف (BLAKE3). وتُحفظ ملفات الحزمة الجديدة ونظام التشغيل من الحذف دائماً.'
                  : 'Warning: Deletion automatically aborts if any file was locked/skipped or if BLAKE3 integrity verification fails. The output archive and system folders are always protected.'}
              </p>
            </div>
          )}
        </Card>
      )}
    </div>
  );
};
