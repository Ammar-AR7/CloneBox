import type { SupportedLanguage } from '@/core/store/useUIStore';
import type {
  CompressionEstimateReport,
  CompressionTierEstimate,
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

export function formatEta(seconds: number | undefined | null): string {
  if (seconds === undefined || seconds === null || !Number.isFinite(seconds) || seconds < 0) {
    return '--:--';
  }
  const s = Math.round(seconds);
  const mins = Math.floor(s / 60);
  const rem = s % 60;
  return `${String(mins).padStart(2, '0')}:${String(rem).padStart(2, '0')}`;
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
}): CompressionEstimateReport {
  const totalBytes = Math.max(0, params.totalBytes || 0);
  const memoryBytes = Math.max(0, params.memoryBytes || 0);
  const cacheBytes = Math.max(0, params.cacheBytes || 0);
  const runtimeBytes =
    params.runtimeBytes !== undefined
      ? Math.max(0, params.runtimeBytes)
      : Math.max(0, totalBytes - memoryBytes - cacheBytes);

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
    const memRatio = 0.42 - t * 0.07;
    const cacheRatio = 0.58 - t * 0.1;
    const runRatio = 0.68 - t * 0.1;

    const estimatedOutputBytes =
      totalBytes > 0
        ? Math.max(
            1,
            Math.round(memoryBytes * memRatio + cacheBytes * cacheRatio + runtimeBytes * runRatio)
          )
        : 0;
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
    const effectiveMbps = Math.max(12, Math.min(480, baseSingleCoreMbps * scale));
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
      savingsPercent,
      estimatedSeconds,
      throughputMbps: Number(effectiveMbps.toFixed(1)),
    };
  };

  return {
    cpuName: 'Local Processor',
    logicalCores: cores,
    cpuMhz: 0,
    benchmarkRan: false,
    selected: estimateTier(params.level),
    presets: [estimateTier(3), estimateTier(9), estimateTier(17)],
  };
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
    },
    step3: {
      packageInfoTitle: isAr ? 'هوية الحزمة ومكان الحفظ' : 'Package Identity & Destination',
      packageName: isAr ? 'اسم الحزمة' : 'Package Name',
      outputPath: isAr ? 'مسار حفظ الحزمة' : 'Output File Path',
      browseSave: isAr ? 'اختيار المسار' : 'Choose Path',
      compressionTitle: isAr ? 'ضغط Zstd ومستوى الأداء' : 'Zstd Compression Level',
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
        ? 'اختر هل تريد حزمة .clonebox أو مثبّت .exe مستقل فقط (يوفر ~50% من المساحة) أو كليهما.'
        : 'Choose whether to export .clonebox only, a standalone .exe only (saves ~50% disk space), or both.',
      modeCloneboxTitle: isAr ? 'حزمة .clonebox فقط' : '.clonebox Bundle Only',
      modeCloneboxDesc: isAr
        ? 'الأرشيف القياسي مضغوط بأصغر حجم (يُفتح عبر CloneBox).'
        : 'Compact archive file opened inside CloneBox.',
      modeExeOnlyTitle: isAr ? 'مثبّت .exe مستقل فقط' : 'Standalone .exe Only',
      modeExeOnlyDesc: isAr
        ? 'ملف تثبيت ذاتي يعمل مباشرة على أي جهاز بدون CloneBox — يوفر ~50% من المساحة دون ملف مكرر.'
        : 'Single self-installing GUI executable working on any PC — saves ~50% space without duplicate file.',
      modeBothTitle: isAr ? 'كلاهما (.clonebox + .exe)' : 'Both (.clonebox + .exe)',
      modeBothDesc: isAr
        ? 'إنشاء أرشيف .clonebox وبجانبه مثبّت .exe ذاتي التشغيل.'
        : 'Generate both .clonebox archive and standalone .exe installer.',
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
    },
  };
}
