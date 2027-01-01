import type { SupportedLanguage } from '@/core/store/useUIStore';
import type {
  AppFootprint,
  AppFootprintOverride,
  CompressionEstimateReport,
  CompressionPolicy,
  CompressionTierEstimate,
  ComputeBackend,
  DriveInfo,
  HeavyDirInfo,
  MemorySubItem,
  PackOutputMode,
  RelocationSafety,
} from '@/types/clonebox';

export const PACK_HANDOFF_KEY = 'clonebox:pack-handoff';

export interface PackHandoffPayload {
  appIds: string[];
  mode: 'full' | 'memory_only';
}

export function peekPackHandoff(): PackHandoffPayload | null {
  try {
    const raw = sessionStorage.getItem(PACK_HANDOFF_KEY);
    if (!raw) return null;
    const parsed = JSON.parse(raw) as Partial<PackHandoffPayload>;
    if (!parsed || !Array.isArray(parsed.appIds)) return null;
    const appIds = parsed.appIds.filter((id): id is string => typeof id === 'string' && id.trim().length > 0);
    if (appIds.length === 0) return null;
    const mode = parsed.mode === 'memory_only' ? 'memory_only' : 'full';
    return { appIds: Array.from(new Set(appIds)), mode };
  } catch {
    return null;
  }
}

export function clearPackHandoff(): void {
  try {
    sessionStorage.removeItem(PACK_HANDOFF_KEY);
  } catch {
    // Ignore errors
  }
}

import { resolveFormatLang } from '@/shared/utils/format';

export { formatBytes } from '@/shared/utils/format';

export function formatDurationMs(
  ms: number | undefined | null,
  lang?: SupportedLanguage | boolean
): string {
  const isAr = resolveFormatLang(lang) === 'ar';
  if (!ms || !Number.isFinite(ms) || ms <= 0) return isAr ? '0 ث' : '0s';
  const totalSec = Math.max(1, Math.round(ms / 1000));
  const mins = Math.floor(totalSec / 60);
  const secs = totalSec % 60;
  if (mins === 0) return isAr ? `${secs} ث` : `${secs}s`;
  return isAr ? `${mins} د ${secs} ث` : `${mins}m ${secs}s`;
}

export function formatDigitalClock(seconds?: number | null): string {
  if (seconds === undefined || seconds === null || !Number.isFinite(seconds) || seconds < 0) {
    return '--:--';
  }
  const total = Math.round(seconds);
  const hours = Math.floor(total / 3600);
  const mins = Math.floor((total % 3600) / 60);
  const secs = total % 60;
  const mm = String(mins).padStart(2, '0');
  const ss = String(secs).padStart(2, '0');
  if (hours > 0) {
    const hh = String(hours).padStart(2, '0');
    return `${hh}:${mm}:${ss}`;
  }
  return `${mm}:${ss}`;
}

export function formatEta(seconds: number | undefined | null): string {
  return formatDigitalClock(seconds);
}

export function formatDurationSeconds(
  seconds: number | undefined | null,
  lang?: SupportedLanguage | boolean
): string {
  const isAr = resolveFormatLang(lang) === 'ar';
  if (seconds === undefined || seconds === null || !Number.isFinite(seconds) || seconds < 0) {
    return '--';
  }
  const rounded = Math.round(seconds);
  if (rounded <= 0) return isAr ? '<1 ث' : '<1s';
  if (rounded < 60) return isAr ? `${rounded} ث` : `${rounded}s`;
  const mins = Math.floor(rounded / 60);
  const secs = rounded % 60;
  if (mins < 60) {
    if (isAr) return secs > 0 ? `${mins} د ${secs} ث` : `${mins} د`;
    return secs > 0 ? `${mins}m ${secs}s` : `${mins}m`;
  }
  const hours = Math.floor(mins / 60);
  const remMins = mins % 60;
  if (isAr) return remMins > 0 ? `${hours} س ${remMins} د` : `${hours} س`;
  return remMins > 0 ? `${hours}h ${remMins}m` : `${hours}h`;
}

export function buildFallbackCompressionEstimate(params: {
  totalBytes: number;
  runtimeBytes?: number;
  memoryBytes?: number;
  cacheBytes?: number;
  level: number;
  encrypted: boolean;
  exportSfx?: boolean;
  compressionPolicy?: CompressionPolicy;
  computeBackend?: ComputeBackend;
}): CompressionEstimateReport {
  const totalBytes = Math.max(0, params.totalBytes || 0);
  const memoryBytes = Math.max(0, params.memoryBytes || 0);
  const cacheBytes = Math.max(0, params.cacheBytes || 0);
  const runtimeBytes =
    params.runtimeBytes !== undefined
      ? Math.max(0, params.runtimeBytes)
      : Math.max(0, totalBytes - memoryBytes - cacheBytes);
  const policy: CompressionPolicy = params.compressionPolicy ?? 'smart_probe_all';
  const backend: ComputeBackend = params.computeBackend ?? 'hybrid';
  const policyBias =
    policy === 'fast_skip' ? 0.08 : policy === 'force_compress_all' ? -0.02 : 0.02;

  const cores =
    typeof navigator !== 'undefined' && Number.isFinite(navigator.hardwareConcurrency)
      ? Math.max(1, navigator.hardwareConcurrency)
      : 4;
  const scale = Math.min(cores, 4) * 0.72;

  const estimateTier = (lvl: number): CompressionTierEstimate => {
    const clampedLevel = Math.max(1, Math.min(19, Math.round(lvl)));
    const tier: CompressionTierEstimate['tier'] =
      clampedLevel <= 5 ? 'fast' : clampedLevel <= 12 ? 'balanced' : 'ultra';

    const t = (clampedLevel - 1) / 18;
    const memRatio = Math.max(0.25, Math.min(0.95, 0.48 - t * 0.08 + policyBias * 0.5));
    const cacheRatio = Math.max(0.35, Math.min(0.99, 0.72 - t * 0.1 + policyBias));
    const runRatio = Math.max(0.45, Math.min(0.99, 0.80 - t * 0.12 + policyBias));

    const estimatedOutputBytes =
      totalBytes > 0
        ? Math.min(
            totalBytes,
            Math.max(
              1,
              Math.round(memoryBytes * memRatio + cacheBytes * cacheRatio + runtimeBytes * runRatio)
            )
          )
        : 0;
    const estimatedMinBytes = Math.round(estimatedOutputBytes * 0.85);
    const estimatedMaxBytes = Math.min(totalBytes, Math.round(estimatedOutputBytes * 1.15));
    const savingsPercent =
      totalBytes > 0
        ? Math.max(0, Math.min(99, Math.round((1 - estimatedOutputBytes / totalBytes) * 100)))
        : 0;

    const baseSingleCoreMbps =
      clampedLevel <= 5
        ? 145 - (clampedLevel - 1) * 8
        : clampedLevel <= 12
          ? 105 - (clampedLevel - 5) * 6.5
          : 55 - (clampedLevel - 12) * 4.5;
    const policySpeedMult =
      policy === 'fast_skip' ? 1.3 : policy === 'force_compress_all' ? 0.72 : 1.05;
    const effectiveMbps = Math.max(12, Math.min(520, baseSingleCoreMbps * scale * policySpeedMult));
    const encFactor = params.encrypted ? 1.15 : 1.0;
    const sfxSeconds = params.exportSfx ? 1 : 0;
    const totalMb = totalBytes / (1024 * 1024);
    const estimatedSeconds =
      totalBytes > 0
        ? Math.max(1, Math.ceil((totalMb / effectiveMbps) * encFactor) + sfxSeconds)
        : sfxSeconds;

    return {
      tier,
      level: clampedLevel,
      estimatedOutputBytes,
      estimatedMinBytes,
      estimatedMaxBytes,
      savingsPercent,
      estimatedSeconds,
      throughputMbps: Number(effectiveMbps.toFixed(1)),
      codecLabel: 'Zstd',
    };
  };

  return {
    cpuName: 'Local Processor',
    logicalCores: cores,
    cpuMhz: 0,
    benchmarkRan: false,
    selected: estimateTier(params.level),
    presets: [estimateTier(3), estimateTier(9), estimateTier(17)],
    compressionPolicy: policy,
    computeBackend: backend,
    basis: 'heuristic',
    sampledFiles: 0,
    sampledBytes: 0,
    incompressibleShare: policy === 'fast_skip' ? 0.35 : 0.22,
    gpuAvailable: false,
    gpuBackendUsed: backend === 'cpu' ? 'cpu' : 'cpu (fallback)',
  };
}

export const SFX_SAFE_CEILING_BYTES = 3_758_096_384; // 3.5 GiB safe guard before Windows 4 GiB PE limit

export function getDefaultOutputFileName(packageName: string, mode: PackOutputMode): string {
  const base = sanitizePackageName(packageName);
  if (mode === 'exe_only') return `${base}.exe`;
  if (mode === 'installer_folder') return base;
  return `${base}.clonebox`;
}

export function applyOutputExtensionForMode(rawPath: string, mode: PackOutputMode): string {
  const trimmed = rawPath.trim();
  if (!trimmed) return trimmed;
  const base = trimmed.replace(/\.(clonebox|exe)$/i, '');
  if (mode === 'exe_only') return `${base}.exe`;
  if (mode === 'installer_folder') return base;
  return `${base}.clonebox`;
}

export function computePackRequiredOutputBytes(params: {
  estimatedArchiveBytes: number;
  outputMode: PackOutputMode;
  uncompressedTotalBytes?: number;
}): number {
  const rawArchive = Math.max(0, params.estimatedArchiveBytes || 0);
  const rawCap =
    params.uncompressedTotalBytes !== undefined && params.uncompressedTotalBytes > 0
      ? params.uncompressedTotalBytes
      : undefined;
  const archive = rawCap !== undefined ? Math.min(rawArchive, rawCap) : rawArchive;
  const hasStub =
    params.outputMode === 'exe_only' ||
    params.outputMode === 'both' ||
    params.outputMode === 'installer_folder';
  const stubBytes = hasStub ? 7 * 1024 * 1024 : 0;
  // Realistic small container framing margin (~0.5%, capped at 4 MiB)
  const margin = archive > 0 ? Math.min(4 * 1024 * 1024, Math.round(archive * 0.005)) : 0;

  if (params.outputMode === 'clonebox_only') {
    const req = archive + margin;
    return rawCap !== undefined ? Math.min(req, rawCap) : req;
  }
  if (params.outputMode === 'both') {
    return archive * 2 + stubBytes + margin;
  }
  return archive + stubBytes + margin;
}

export function matchDriveForPath(
  targetPath: string,
  drives: DriveInfo[] | undefined | null
): DriveInfo | undefined {
  if (!Array.isArray(drives) || drives.length === 0) return undefined;
  const match = targetPath.trim().match(/^([A-Za-z]:)/);
  if (!match) return undefined;
  const targetPrefix = match[1].toUpperCase();
  return drives.find((d) => d.letter.trim().slice(0, 2).toUpperCase() === targetPrefix);
}

export function sanitizePackageName(name: string): string {
  const cleaned = name
    .trim()
    .replace(/[<>:"/\\|?*\x00-\x1F]/g, '-')
    .replace(/\s+/g, '-')
    .replace(/-+/g, '-')
    .replace(/^-|-$/g, '');
  return cleaned || 'clonebox-bundle';
}

export function joinWindowsPath(dir: string, fileName: string): string {
  const cleanDir = dir.trim().replace(/[\\/]+$/, '');
  const cleanFile = fileName.trim().replace(/^[\\/]+/, '');
  if (!cleanDir) return cleanFile;
  const sep = cleanDir.includes('/') && !cleanDir.includes('\\') ? '/' : '\\';
  return `${cleanDir}${sep}${cleanFile}`;
}

export function normalizeIconSrc(iconBase64?: string): string | null {
  if (!iconBase64 || typeof iconBase64 !== 'string') return null;
  const trimmed = iconBase64.trim();
  if (!trimmed) return null;
  if (trimmed.startsWith('data:')) return trimmed;
  return `data:image/png;base64,${trimmed}`;
}

export function getSafetyMeta(
  safety: RelocationSafety,
  lang: SupportedLanguage
): {
  label: string;
  variant: 'success' | 'warning' | 'danger';
} {
  if (safety === 'relocatable') {
    return {
      label: lang === 'ar' ? '🟢 آمن للنقل' : '🟢 Safe to Move',
      variant: 'success',
    };
  }
  if (safety === 'relocatable_with_remap') {
    return {
      label: lang === 'ar' ? '🟡 يحتاج تحديث ENV' : '🟡 Needs ENV Remap',
      variant: 'warning',
    };
  }
  return {
    label: lang === 'ar' ? '🔴 ثابت' : '🔴 Pinned',
    variant: 'danger',
  };
}

export function getCompressionProfile(
  level: number,
  lang: SupportedLanguage
): {
  tier: 'fast' | 'balanced' | 'ultra';
  label: string;
  description: string;
} {
  const isAr = lang === 'ar';
  if (level <= 5) {
    return {
      tier: 'fast',
      label: isAr ? 'سريع (Fast)' : 'Fast',
      description: isAr
        ? 'ضغط سريع جداً بأقل استهلاك للمعالج — مثالي للحزم الكبيرة المؤقتة.'
        : 'Ultra-fast compression with minimal CPU usage — ideal for large quick snapshots.',
    };
  }
  if (level <= 12) {
    return {
      tier: 'balanced',
      label: isAr ? 'متوازن (Balanced)' : 'Balanced',
      description: isAr
        ? 'توازن مثالي بين سرعة التغليف ونسبة توفير المساحة.'
        : 'Optimal balance between packaging speed and space savings.',
    };
  }
  return {
    tier: 'ultra',
    label: isAr ? 'فائق (Ultra)' : 'Ultra',
    description: isAr
      ? 'أقصى نسبة ضغط ممكنة للأرشفة والنقل عبر الشبكة (يستهلك وقتاً أطول).'
      : 'Maximum compression ratio for archiving and network transfer (slower).',
  };
}

export function evaluatePasswordStrength(
  password: string,
  lang: SupportedLanguage
): {
  score: 0 | 1 | 2 | 3 | 4;
  label: string;
  colorClass: string;
} {
  const isAr = lang === 'ar';
  if (!password) {
    return { score: 0, label: isAr ? 'فارغة' : 'Empty', colorClass: 'bg-slate-300' };
  }
  let pts = 0;
  if (password.length >= 8) pts += 1;
  if (password.length >= 12) pts += 1;
  if (/[A-Z]/.test(password) && /[a-z]/.test(password)) pts += 1;
  if (/\d/.test(password) && /[^A-Za-z0-9]/.test(password)) pts += 1;

  if (pts <= 1) {
    return { score: 1, label: isAr ? 'ضعيفة' : 'Weak', colorClass: 'bg-rose-500' };
  }
  if (pts === 2) {
    return { score: 2, label: isAr ? 'متوسطة' : 'Fair', colorClass: 'bg-amber-500' };
  }
  if (pts === 3) {
    return { score: 3, label: isAr ? 'قوية' : 'Strong', colorClass: 'bg-emerald-500' };
  }
  return { score: 4, label: isAr ? 'قوية جداً' : 'Very Strong', colorClass: 'bg-[#00A0FF]' };
}

export function applyFootprintOverride(
  fp: AppFootprint,
  override?: AppFootprintOverride,
  measuredSizes: Record<string, number> = {}
): AppFootprint {
  if (!override) return fp;

  const excludedSet = new Set(
    (override.excludedPaths ?? []).map((p) => p.trim().toLowerCase()).filter(Boolean)
  );
  const edits = override.memoryPathEdits ?? {};

  const memoryItems: MemorySubItem[] = [];
  const seenMemSubkeys = new Set<string>();
  const seenMemPaths = new Set<string>();

  for (const item of fp.memoryItems) {
    const editedPath = edits[item.subkey]?.trim();
    const effectivePath = editedPath || item.path;
    const normOrig = item.path.trim().toLowerCase();
    const normEff = effectivePath.trim().toLowerCase();
    if (excludedSet.has(normOrig) || excludedSet.has(normEff)) {
      continue;
    }
    const measured = editedPath ? measuredSizes[editedPath] : measuredSizes[effectivePath];
    const nextSize =
      editedPath && measured !== undefined
        ? measured
        : item.sizeBytes === 0 && measured !== undefined
          ? measured
          : item.sizeBytes;
    seenMemSubkeys.add(item.subkey.trim().toLowerCase());
    if (normEff) seenMemPaths.add(normEff);
    memoryItems.push({
      ...item,
      path: effectivePath,
      sizeBytes: nextSize,
    });
  }

  const cachePaths: HeavyDirInfo[] = [];
  const seenCacheIds = new Set<string>();
  const seenCachePaths = new Set<string>();
  for (const dir of fp.cachePaths) {
    const normPath = dir.path.trim().toLowerCase();
    if (excludedSet.has(normPath)) continue;
    seenCacheIds.add(dir.id.trim().toLowerCase());
    if (normPath) seenCachePaths.add(normPath);
    cachePaths.push(dir);
  }

  const relocationItems: HeavyDirInfo[] = [];
  const seenRelocIds = new Set<string>();
  const seenRelocPaths = new Set<string>();
  for (const dir of fp.relocationItems) {
    const normPath = dir.path.trim().toLowerCase();
    if (excludedSet.has(normPath)) continue;
    seenRelocIds.add(dir.id.trim().toLowerCase());
    if (normPath) seenRelocPaths.add(normPath);
    relocationItems.push(dir);
  }

  for (const [idx, cp] of (override.customPaths ?? []).entries()) {
    const cleanPath = cp.path.trim();
    if (!cleanPath) continue;
    const normPath = cleanPath.toLowerCase();
    if (excludedSet.has(normPath)) continue;
    const measured = measuredSizes[cleanPath];
    const sizeBytes = measured ?? 0;

    if (cp.kind === 'cache') {
      const id = cp.subkey?.trim() || `custom_cache_${idx}`;
      const normId = id.toLowerCase();
      if (seenCachePaths.has(normPath) || seenCacheIds.has(normId)) {
        if (measured !== undefined) {
          const existing = cachePaths.find(
            (d) => d.path.trim().toLowerCase() === normPath || d.id.trim().toLowerCase() === normId
          );
          if (existing && existing.sizeBytes === 0) {
            existing.sizeBytes = measured;
          }
        }
      } else {
        seenCacheIds.add(normId);
        seenCachePaths.add(normPath);
        cachePaths.push({
          id,
          label: cp.label.trim() || 'Custom Cache',
          path: cleanPath,
          sizeBytes,
          safety: 'relocatable',
        });
      }

      if (seenRelocPaths.has(normPath) || seenRelocIds.has(normId)) {
        if (measured !== undefined) {
          const existing = relocationItems.find(
            (d) => d.path.trim().toLowerCase() === normPath || d.id.trim().toLowerCase() === normId
          );
          if (existing && existing.sizeBytes === 0) {
            existing.sizeBytes = measured;
          }
        }
      } else {
        seenRelocIds.add(normId);
        seenRelocPaths.add(normPath);
        relocationItems.push({
          id,
          label: cp.label.trim() || 'Custom Cache',
          path: cleanPath,
          sizeBytes,
          safety: 'relocatable',
        });
      }
    } else {
      const subkey = cp.subkey?.trim() || `custom_mem_${idx}`;
      const normSub = subkey.toLowerCase();
      if (seenMemPaths.has(normPath) || seenMemSubkeys.has(normSub)) {
        if (measured !== undefined) {
          const existing = memoryItems.find(
            (m) =>
              m.path.trim().toLowerCase() === normPath || m.subkey.trim().toLowerCase() === normSub
          );
          if (existing && existing.sizeBytes === 0) {
            existing.sizeBytes = measured;
          }
        }
      } else {
        seenMemSubkeys.add(normSub);
        seenMemPaths.add(normPath);
        memoryItems.push({
          subkey,
          label: cp.label.trim() || 'Custom Memory',
          path: cleanPath,
          sizeBytes,
          selectedByDefault: true,
        });
      }
    }
  }

  const totalSizeBytes =
    (fp.runtimeSizeBytes || 0) +
    memoryItems.reduce((sum, m) => sum + (m.sizeBytes || 0), 0) +
    cachePaths.reduce((sum, c) => sum + (c.sizeBytes || 0), 0);

  return {
    ...fp,
    memoryItems,
    cachePaths,
    relocationItems,
    totalSizeBytes,
  };
}

export const DEFAULT_EXCLUSION_GLOBS = [
  '*.tmp',
  '*.log',
  '**/node_modules/.cache/**',
  '**/Crashpad/**',
];

export function getPackCopy(lang: SupportedLanguage) {
  const isAr = lang === 'ar';
  return {
    steps: [
      { id: 1, title: isAr ? 'المكونات والترابطات' : 'Components & Links' },
      { id: 2, title: isAr ? 'الطبقات والمسارات الثقيلة' : 'Layers & Heavy Paths' },
      { id: 3, title: isAr ? 'إعدادات الحزمة والأمان' : 'Package & Security' },
      { id: 4, title: isAr ? 'التنفيذ الحي' : 'Live Execution' },
    ],
    nav: {
      back: isAr ? 'السابق' : 'Back',
      next: isAr ? 'التالي' : 'Next',
      startPack: isAr ? 'بدء التغليف الآن' : 'Start Packing Now',
      memoryModeBadge: isAr ? 'وضع الذاكرة فقط' : 'Memory Only Mode',
      fullModeBadge: isAr ? 'تغليف متكامل' : 'Full Bundle Mode',
    },
    step1: {
      selectedAppsTitle: isAr ? 'البرامج وبيئات التطوير المحددة' : 'Selected Apps & Dev Stacks',
      addAppsBtn: isAr ? 'إضافة برامج أو بيئات' : 'Add Apps / Stacks',
      addCustomAppBtn: isAr ? '+ إضافة لعبة أو برنامج من الجهاز' : '+ Add App or Game',
      noSelectedTitle: isAr ? 'لم يتم تحديد أي برنامج بعد' : 'No apps selected yet',
      noSelectedDesc: isAr
        ? 'اختر برنامجاً أو بيئة تطوير من القائمة أو أضف مجلداً يدوياً للبدء.'
        : 'Pick an app or dev stack from the catalog, or add a custom folder to begin.',
      linkedTitle: isAr ? 'الترابطات والمكونات المقترحة تلقائياً' : 'Auto-Suggested Linked Dependencies',
      linkedDesc: isAr
        ? 'تم اكتشاف مكونات مرتبطة بالبرامج المحددة لضمان عملها على الجهاز الهدف.'
        : 'Dependencies linked to your selected apps were detected for seamless portability.',
      includeLinkedToggle: isAr ? 'تضمين الترابطات' : 'Include Linked Dependencies',
      addSuggested: isAr ? 'إضافة للقائمة' : 'Add to List',
      extraFoldersTitle: isAr ? 'مجلدات إضافية مخصصة' : 'Extra Custom Folders',
      browseFolder: isAr ? 'استعراض مجلد' : 'Browse Folder',
      addFolderPlaceholder: isAr ? 'أدخل مسار مجلد مثل C:\\Tools\\MySDK' : 'Enter folder path e.g. C:\\Tools\\MySDK',
      extraRegistryTitle: isAr ? 'مفاتيح ريجستري إضافية' : 'Extra Registry Keys',
      registryPlaceholder: 'HKCU\\Software\\MyApp',
      extraEnvTitle: isAr ? 'متغيرات بيئة إضافية (ENV)' : 'Extra ENV Variables',
      envPlaceholder: 'FLUTTER_HOME',
      addBtn: isAr ? 'إضافة' : 'Add',
      pickerTitle: isAr ? 'اختيار البرامج وبيئات التطوير' : 'Select Apps & Dev Stacks',
      pickerSearch: isAr ? 'ابحث بالاسم أو المسار...' : 'Search by name or path...',
      pickerAppsTab: isAr ? 'البرامج المثبتة' : 'Installed Apps',
      pickerStacksTab: isAr ? 'بيئات التطوير' : 'Dev Stacks',
      donePicking: isAr ? 'اعتماد الاختيار' : 'Apply Selection',
    },
    step2: {
      layersTitle: isAr ? 'التحكم بالطبقات (Layers)' : 'Layer Controls',
      includeRuntime: isAr ? 'ملفات التشغيل الأساسية (Runtime)' : 'Application Runtime Binaries',
      includeRuntimeDesc: isAr
        ? 'تضمين مجلد التثبيت الرئيسي والملفات التنفيذية للبرنامج.'
        : 'Include the main installation directory and executables.',
      includeCache: isAr ? 'مجلدات الكاش والمسارات الثقيلة (Cache)' : 'Cache & Heavy Directories',
      includeCacheDesc: isAr
        ? 'تضمين مجلدات الكاش مثل Gradle، pub-cache، npm cache.'
        : 'Include heavy cache folders such as Gradle, pub-cache, or npm cache.',
      includeLinked: isAr ? 'تضمين المكونات والترابطات المرتبطة' : 'Include Linked Components',
      includeLinkedDesc: isAr
        ? 'دمج المكتبات والبيئات المرتبطة داخل نفس الحزمة.'
        : 'Bundle linked runtimes and shared dependencies together.',
      includeSnapshot: isAr ? 'لقطة بيئة التطوير (Runtime Snapshot)' : 'Dev Runtime Snapshot',
      includeSnapshotDesc: isAr
        ? 'حفظ قائمة حزم winget و npm -g و pip freeze داخل الـ Manifest.'
        : 'Capture winget, npm -g, and pip freeze inventory inside the manifest.',
      memoryTitle: isAr ? 'طبقات الذاكرة والإعدادات لكل برنامج' : 'Per-App Memory & Settings Subkeys',
      selectAll: isAr ? 'تحديد الكل' : 'Select All',
      deselectAll: isAr ? 'إلغاء الكل' : 'Clear All',
      noMemoryItems: isAr ? 'لا توجد طبقات ذاكرة مكتشفة لهذا العنصر.' : 'No memory items discovered.',
      safetyTitle: isAr ? 'معاينة سلامة النقل للمسارات الثقيلة' : 'Relocation Safety Preview',
      noHeavyDirs: isAr ? 'لا توجد مسارات ثقيلة مكتشفة.' : 'No heavy directories detected.',
      exclusionsTitle: isAr ? 'أنماط الاستثناء (Exclusion Globs)' : 'Exclusion Globs',
      exclusionPlaceholder: isAr ? 'مثال: **/*.bak أو **/dist/**' : 'e.g. **/*.bak or **/dist/**',
      inspectingFootprint: isAr ? 'جاري تحليل البصمة والطبقات...' : 'Inspecting layers & footprint...',
      estTotal: isAr ? 'الحجم التقديري غير المضغوط' : 'Estimated Uncompressed Size',
      estCompressed: isAr ? 'الحجم المضغوط المتوقع' : 'Est. Compressed Output',
      editPath: isAr ? 'تعديل المسار' : 'Edit Path',
      excludePath: isAr ? 'استبعاد' : 'Exclude',
      addMemoryPath: isAr ? '+ إضافة مسار ذاكرة / حفظ' : '+ Add Memory / Save Path',
      addCachePath: isAr ? '+ إضافة مسار كاش' : '+ Add Cache Path',
      saveOverridesBtn: isAr ? 'حفظ التعديلات في الإعدادات' : 'Save Path Edits',
      restoreExcludedBtn: isAr ? 'استعادة المسارات المستبعدة' : 'Restore Excluded Paths',
      cacheSubTitle: isAr ? 'مسارات الكاش المرتبطة' : 'Linked Cache Folders',
      customBadge: isAr ? 'مخصص' : 'Custom',
      editedBadge: isAr ? 'معدّل' : 'Edited',
      pathLabelPlaceholder: isAr ? 'الاسم (مثال: SaveGames)' : 'Label (e.g. SaveGames)',
      pathValuePlaceholder: isAr ? 'أدخل المسار أو استعرض مجلداً...' : 'Enter path or browse folder...',
      presetFull: isAr ? 'كامل' : 'Full',
      presetMemoryOnly: isAr ? 'ذاكرة فقط' : 'Memory Only',
      presetRuntimeOnly: isAr ? 'تشغيل فقط' : 'Runtime Only',
      appRuntimeToggle: isAr ? 'ملفات التشغيل' : 'Runtime',
      appCacheToggle: isAr ? 'الكاش' : 'Cache',
      layerModeHint: isAr ? 'تخصيص طبقات البرنامج' : 'Per-App Layer Controls',
    },
    step3: {
      packageInfoTitle: isAr ? 'هوية الحزمة ومكان الحفظ' : 'Package Identity & Destination',
      packageName: isAr ? 'اسم الحزمة' : 'Package Name',
      outputPath: isAr ? 'مسار حفظ الحزمة' : 'Output File Path',
      browseSave: isAr ? 'اختيار المسار' : 'Choose Path',
      compressionTitle: isAr ? 'ضغط Zstd (الأسرع والأقوى) والسياسة' : 'Zstd Compression Engine & Policy',
      securityTitle: isAr ? 'التشفير والحماية (AES-256-GCM + Argon2id)' : 'Encryption (AES-256-GCM + Argon2id)',
      enableEncryption: isAr ? 'تشفير الحزمة بكلمة مرور' : 'Encrypt package with password',
      enableEncryptionDesc: isAr
        ? 'تشفير كل الكتل بـ AES-256-GCM واشتقاق المفتاح عبر Argon2id.'
        : 'Encrypt all data blocks with AES-256-GCM and Argon2id key derivation.',
      password: isAr ? 'كلمة المرور' : 'Password',
      confirmPassword: isAr ? 'تأكيد كلمة المرور' : 'Confirm Password',
      passwordMismatch: isAr ? 'كلمتا المرور غير متطابقتين' : 'Passwords do not match',
      passwordRequired: isAr ? 'أدخل كلمة المرور لإتمام التشفير' : 'Enter a password to enable encryption',
      sfxTitle: isAr ? 'صيغة التصدير والمخرجات' : 'Export Output Format',
      sfxDesc: isAr
        ? 'اختر صيغة الحفظ: أرشيف .clonebox، مثبّت .exe مستقل (أقل من 3.5 ج.ب)، كلاهما، أو مجلد مثبّت بأيقونة الحزمة (يدعم أي حجم > 4 ج.ب).'
        : 'Choose export format: .clonebox archive, standalone .exe (< 3.5 GB), both, or icon-branded installer folder (works > 4 GB).',
      modeCloneboxTitle: isAr ? 'حزمة .clonebox فقط' : '.clonebox Bundle Only',
      modeCloneboxDesc: isAr
        ? 'الأرشيف القياسي مضغوط بأصغر حجم (يُفتح عبر CloneBox).'
        : 'Compact archive file opened inside CloneBox.',
      modeExeOnlyTitle: isAr ? 'مثبّت .exe مستقل فقط' : 'Standalone .exe Only',
      modeExeOnlyDesc: isAr
        ? 'ملف تثبيت ذاتي يعمل مباشرة على أي جهاز بدون CloneBox — مثالي للحزم أقل من 3.5 ج.ب.'
        : 'Single self-installing GUI executable working on any PC — ideal for bundles under 3.5 GB.',
      modeBothTitle: isAr ? 'كلاهما (.clonebox + .exe)' : 'Both (.clonebox + .exe)',
      modeBothDesc: isAr
        ? 'إنشاء أرشيف .clonebox وبجانبه مثبّت .exe ذاتي التشغيل (للحزم أقل من 3.5 ج.ب).'
        : 'Generate both .clonebox archive and standalone .exe installer (under 3.5 GB).',
      modeInstallerFolderTitle: isAr
        ? 'مجلد مثبّت بأيقونة الحزمة (Setup + .clonebox)'
        : 'Icon-Branded Installer Folder (Setup + .clonebox)',
      modeInstallerFolderBadge: isAr ? 'آمن > 4 ج.ب' : '> 4 GB Safe',
      modeInstallerFolderDesc: isAr
        ? 'مجلد باسم الحزمة وبأيقونتها يحتوي على <Name>-Setup.exe (يفتح بنقرة واحدة) + <Name>.clonebox — يعمل لأي حجم > 4 ج.ب.'
        : 'Package-named folder with custom folder icon containing <Name>-Setup.exe (1-click launch) + <Name>.clonebox — supports > 4 GB.',
      oversizeGuard: {
        title: isAr
          ? 'تنبيه حد ويندوز (4 ج.ب للملفات التنفيذية .exe)'
          : 'Windows 4 GB .exe Limit Guard',
        autoSwitchedBadge: isAr ? 'تحويل تلقائي آمن' : 'Auto-Switched Safely',
        descExeSelected: isAr
          ? 'الحجم المضغوط المتوقع يتجاوز 3.5 ج.ب، ونظام ويندوز يرفض تشغيل أي ملف .exe أكبر من 4 ج.ب ("This app can\'t run on your PC"). استخدم مجلد المثبّت بأيقونة الحزمة (Setup.exe + .clonebox) الآمن لأي حجم.'
          : 'Estimated compressed output exceeds 3.5 GB, and Windows refuses to launch .exe files above 4 GiB ("This app can\'t run on your PC"). Switch to the Icon-Branded Installer Folder (Setup.exe + .clonebox) for > 4 GB safety.',
        descAutoSwitched: isAr
          ? 'تم التحويل تلقائياً من .exe إلى مجلد مثبّت بأيقونة الحزمة لأن الحجم المتوقع يتجاوز 3.5 ج.ب (حد ويندوز 4 ج.ب للملفات التنفيذية). سيعمل Setup.exe بنقرة واحدة بدون أخطاء.'
          : 'Auto-switched from .exe to Icon-Branded Installer Folder because estimated output exceeds 3.5 GB (Windows 4 GiB PE .exe limit). Setup.exe launches cleanly in 1 click at any size.',
        switchToFolderBtn: isAr
          ? 'التحويل إلى مجلد مثبّت بأيقونة الحزمة (مستحسن)'
          : 'Switch to Installer Folder (Recommended)',
        switchToCloneboxBtn: isAr ? 'استخدام .clonebox فقط' : 'Use .clonebox Only',
      },
      processGuardTitle: isAr ? 'حارس العمليات النشطة (Running Process Guard)' : 'Running Process Guard',
      processGuardDesc: isAr
        ? 'تحقق من وجود برامج مفتوحة تقفل الملفات قبل التغليف لتفادي فشل القراءة.'
        : 'Check for open processes locking target files before packing.',
      checkProcessesBtn: isAr ? 'فحص العمليات الآن' : 'Check Locking Processes',
      noLocks: isAr ? 'لا توجد عمليات تقفل الملفات المستهدفة — جاهز للتغليف.' : 'No locking processes found — safe to pack.',
      locksFound: (n: number) =>
        isAr ? `تم رصد ${n} عملية تقفل المسارات:` : `Detected ${n} locking process(es):`,
      terminateAllBtn: isAr ? 'إنهاء العمليات المقفلة بأمان' : 'Safely Terminate Locking Processes',
      validationMissingPath: isAr ? 'يرجى تحديد اسم ومسار الحزمة أولاً.' : 'Please enter package name and output path.',
    },
    step4: {
      packingTitle: isAr ? 'جاري تغليف وبناء الحزمة...' : 'Packing & Compressing Bundle...',
      completedTitle: isAr ? 'تم إنشاء الحزمة بنجاح!' : 'Package Created Successfully!',
      failedTitle: isAr ? 'تعذر إتمام عملية التغليف' : 'Packaging Failed',
      cancelledTitle: isAr ? 'تم إلغاء العملية بأمان' : 'Packaging Cancelled Safely',
      stage: isAr ? 'المرحلة الحالية' : 'Current Stage',
      currentBlock: isAr ? 'الكتلة / العنصر' : 'Block / Item',
      speed: isAr ? 'السرعة' : 'Speed',
      ratio: isAr ? 'نسبة الضغط' : 'Compression Ratio',
      eta: isAr ? 'الوقت المتبقي' : 'ETA',
      processed: isAr ? 'المعالج' : 'Processed',
      cancelBtn: isAr ? 'إلغاء آمن' : 'Safe Cancel',
      cancelling: isAr ? 'جاري الإلغاء...' : 'Cancelling...',
      openExplorer: isAr ? 'فتح في المستكشف' : 'Open in Explorer',
      viewVault: isAr ? 'عرض في الخزنة' : 'View in Vault',
      newPackage: isAr ? 'إنشاء حزمة جديدة' : 'New Package',
      retryBtn: isAr ? 'إعادة المحاولة' : 'Retry',
      backToSettings: isAr ? 'العودة للإعدادات' : 'Back to Settings',
      uncompressed: isAr ? 'الحجم الأصلي' : 'Uncompressed',
      compressed: isAr ? 'الحجم المضغوط الناتج' : 'Compressed Output',
      producedFileSize: isAr ? 'حجم الملف الناتج' : 'Output File Size',
      compressedLive: isAr ? 'المخرج المضغوط حتى الآن' : 'Compressed So Far',
      blocks: isAr ? 'عدد الكتل' : 'Blocks',
      duration: isAr ? 'المدة المستغرقة' : 'Duration',
      encryptedBadge: isAr ? 'مشفّرة AES-256-GCM' : 'AES-256-GCM Encrypted',
      sfxGenerated: isAr ? 'مسار المثبّت الذاتي (.exe)' : 'Self-Extracting .exe Path',
      installerDirGenerated: isAr
        ? 'مجلد المثبّت بأيقونة الحزمة (Setup + .clonebox)'
        : 'Icon-Branded Installer Folder (Setup + .clonebox)',
      installerDirHint: isAr
        ? 'انقل هذا المجلد كاملاً (يحمل أيقونة الحزمة مباشرة عبر desktop.ini) وشغّل Setup.exe بنقرة واحدة لبدء الاستعادة فوراً — يعمل لأي حجم > 4 ج.ب.'
        : 'Copy this icon-branded folder and launch Setup.exe in 1 click to start restoring immediately — works cleanly for > 4 GB bundles.',
      oversizeReroutedTitle: isAr
        ? 'تم تفعيل الحماية التلقائية من حد ويندوز (4 ج.ب .exe)'
        : 'Windows 4 GB .exe Limit Protection Applied',
      oversizeReroutedDesc: isAr
        ? 'تجاوز حجم الحزمة سقف الأمان لملفات .exe (3.8 ج.ب)، لذا أنشأ CloneBox مجلد مثبّت بأيقونة الحزمة يحتوي على Setup.exe + .clonebox ليعمل على كل أجهزة ويندوز بدون أخطاء.'
        : 'The bundle exceeded Windows\' safe 3.8 GB executable ceiling, so CloneBox automatically created an icon-branded installer folder (Setup.exe + .clonebox) that runs cleanly on every Windows PC.',
    },
  };
}
