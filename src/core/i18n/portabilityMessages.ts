import type { SupportedLanguage } from '@/core/store/useUIStore';
import type {
  DevStack,
  PortabilityAssessment,
  PortabilityRecommendation,
  PortabilityVerdict,
  PortabilityWarning,
  SmokeTestCheckResult,
  SuccessConfidence,
} from '@/types/clonebox';

export type PortabilityNoticeTone = 'danger' | 'warning' | 'info' | 'portable';

export interface LocalizedPortabilityWarning {
  code: string;
  severity: string;
  plainSummary: string;
  rawMessage: string;
  tone: Exclude<PortabilityNoticeTone, 'portable'>;
}

export interface PortabilityCopyBundle {
  reassuringHeader: string;
  showTechLabel: string;
  hideTechLabel: string;
  techSectionLabel: string;
}

interface WarningMessageEntry {
  ar: string;
  en: string;
  tone: Exclude<PortabilityNoticeTone, 'portable'>;
}

const PORTABILITY_WARNING_MAP: Record<string, WarningMessageEntry> = {
  dpapi_machine_bound: {
    ar: 'كلمات المرور والحسابات المسجّلة داخل هذا البرنامج مشفّرة باسم هذا الجهاز؛ قد يُطلب منك تسجيل الدخول مجدداً عند الاستعادة على جهاز جديد.',
    en: 'Saved logins and tokens inside this app are encrypted to this PC, so you may simply need to sign in again on a new computer.',
    tone: 'warning',
  },
  dpapi_token: {
    ar: 'كلمات المرور والحسابات المسجّلة داخل هذا البرنامج مشفّرة باسم هذا الجهاز؛ قد يُطلب منك تسجيل الدخول مجدداً عند الاستعادة على جهاز جديد.',
    en: 'Saved logins and tokens inside this app are encrypted to this PC, so you may simply need to sign in again on a new computer.',
    tone: 'warning',
  },
  com_clsid: {
    ar: 'يستخدم البرنامج روابط تكامل مع نظام ويندوز؛ سيعمل CloneBox على تحديث مساراتها تلقائياً عند النقل.',
    en: 'This app uses Windows system integration links; CloneBox automatically updates their paths when moved.',
    tone: 'warning',
  },
  requires_admin: {
    ar: 'هذا البرنامج مثبّت في مجلدات النظام، لذا ستحتاج للضغط على "تشغيل كمسؤول" عند استعادته أو إزالته.',
    en: 'This app lives in system folders, so Administrator permission ("Run as Admin") is needed when restoring or removing it.',
    tone: 'warning',
  },
  kernel_driver_anticheat: {
    ar: 'يحتوي على تعريف نظام أو برنامج حماية ألعاب مرتبط بنواة ويندوز، ويُفضّل تثبيته من المثبّت الأصلي على أي جهاز جديد.',
    en: 'Includes a low-level Windows system driver or game Anti-Cheat module that should be installed cleanly from its original installer on a new PC.',
    tone: 'danger',
  },
  android_emulator_driver: {
    ar: 'أدوات Android SDK و adb و Gradle تنتقل وتعمل مباشرة! الملاحظة فقط حول تعريف تسريع المحاكي، ويمكنك تثبيته بضغطة زر من داخل SDK Manager على الجهاز الجديد.',
    en: 'Android SDK, adb, and Gradle tools migrate and work right away! Only the emulator acceleration driver needs a quick one-click install from SDK Manager on a new PC.',
    tone: 'info',
  },
  vs_msi_instance_bound: {
    ar: 'برنامج Visual Studio يرتبط بسجلات التثبيت الخاصة بويندوز؛ يمكنك نقله لأي قرص آخر على نفس الجهاز بأمان عبر "ناقل الأقراص"، أما على جهاز جديد فيُفضّل استيراد إعدادات المكونات (.vsconfig).',
    en: 'Visual Studio is tied to Windows installer records. Moving it to another drive on this PC works safely via Drive Mover, while a new PC works best with Visual Studio Installer (.vsconfig).',
    tone: 'danger',
  },
  vsconfig_available: {
    ar: 'سيرفق CloneBox ملف إعدادات المكونات (.vsconfig) تلقائياً لتتمكن من إعادة تثبيت نفس أدوات Visual Studio بنقرة واحدة على أي جهاز جديد.',
    en: 'CloneBox automatically bundles a component list (.vsconfig) so you can reinstall the exact same Visual Studio tools in one click on a new PC.',
    tone: 'info',
  },
  wsl_hyperv_bound: {
    ar: 'يحتفظ Docker بصور وحاويات العمل داخل قرص افتراضي خاص بالنظام؛ أوقف Docker قبل النقل على نفس الجهاز، أو استخدم التصدير عند الانتقال لجهاز جديد.',
    en: 'Docker stores containers inside a virtual system disk. Stop Docker before moving drives on this PC, or use export when migrating to a new PC.',
    tone: 'danger',
  },
  wsl_export_hint: {
    ar: 'لأفضل نتيجة عند نقل بيئات Docker أو WSL2 لجهاز جديد، يمكنك تصدير القرص الافتراضي واستيراده بسهولة عبر أوامر WSL.',
    en: 'For the cleanest Docker/WSL2 transfer to a new PC, you can export and import the virtual disk directly using WSL commands.',
    tone: 'info',
  },
  db_service_bound: {
    ar: 'قاعدة البيانات المحلية تعمل كخدمة خلفية في ويندوز؛ أوقفها قبل نقلها لقرص آخر، أو خذ نسخة احتياطية لملفات البيانات عند النقل لجهاز جديد (بينما إعدادات برامج الإدارة تنتقل بسهولة).',
    en: 'This local database runs as a Windows background service. Stop it before moving drives, or export a database backup for a new PC (admin tools remain portable).',
    tone: 'danger',
  },
  python_venv_hardcoded: {
    ar: 'بيئات المشاريع الجاهزة (venv) تحفظ مسار Python القديم داخلها؛ حافظ على المسار نفسه عند نقل القرص أو اعتمد على قائمة المكتبات المحفوظة على الجهاز الجديد.',
    en: 'Existing project virtual environments (venv) remember Python’s folder path. Keep the path via Drive Mover, or recreate them from the saved package list on a new PC.',
    tone: 'warning',
  },
  msvc_linker_dependency: {
    ar: 'أدوات Rust و Cargo تنتقل وتعمل فوراً! فقط تأكد من وجود أدوات البناء C++ Build Tools على الجهاز الجديد إذا أردت بناء برامج ويندوز.',
    en: 'Rust & Cargo migrate and run immediately! Just ensure C++ Build Tools are installed on a new PC if you compile Windows native binaries.',
    tone: 'info',
  },
  ssh_device_trust: {
    ar: 'مفاتيح SSH وإعدادات Git تبقى محفوظة في مجلد المستخدم لحماية اتصالاتك ومستودعاتك، وتُستعاد بأمان مع الحزمة.',
    en: 'Your Git settings and SSH keys stay safely tucked inside your user folder and restore cleanly with your package.',
    tone: 'info',
  },
  uwp_sandbox: {
    ar: 'هذا التطبيق من متجر Microsoft Store ومحمي بصلاحيات نظام خاصة؛ قد لا يسمح ويندوز بنسخ جميع ملفاته مباشرة.',
    en: 'This is a protected Microsoft Store app; Windows restricts copying some of its internal folders directly.',
    tone: 'danger',
  },
  windows_service: {
    ar: 'يشغّل البرنامج خدمة خلفية مرتبطة بمسار التثبيت في ويندوز، وقد يحتاج إعادة تشغيل أو صلاحيات مسؤول عند الاستعادة.',
    en: 'This app runs a Windows background service tied to its install folder and may need Administrator rights when restored.',
    tone: 'danger',
  },
  env_path_remap: {
    ar: 'ينتقل بمرونة! يقوم CloneBox تلقائياً بتحديث مسارات التشغيل ومتغيرات البيئة عند النقل أو الاستعادة.',
    en: 'Moves flexibly! CloneBox automatically updates runtime paths and environment settings during transfer or restore.',
    tone: 'info',
  },
  firefox_portable_nss: {
    ar: 'متصفح Firefox يستخدم مخزن مفاتيح محمول (NSS key4.db)، لذا تنتقل كلمات المرور والجلسات والمفضلة بنسبة 100% بين أي جهازين.',
    en: 'Firefox uses a portable NSS key store (key4.db), so saved passwords, sessions, and bookmarks transfer 100% across any PCs.',
    tone: 'info',
  },
  chromium_dpapi_v10: {
    ar: 'هذا المتصفح يحمي كلمات المرور بمفتاح DPAPI (v10) المرتبط بنفس مستخدم ويندوز؛ على جهاز جديد قد تحتاج تسجيل الدخول أو إرفاق ملف Passwords.csv المصدّر.',
    en: 'This Chromium browser encrypts passwords with Windows DPAPI (v10) tied to this PC user; on a new PC sign in again or attach an exported Passwords.csv file.',
    tone: 'warning',
  },
  chromium_app_bound_v20: {
    ar: 'يستخدم هذا المتصفح تشفير App-Bound v20 (Chromium 127+) المرتبط بالجهاز لحماية كلمات المرور. لن يحاول CloneBox تجاوز هذا التشفير أبداً — يمكنك إرفاق ملف Passwords.csv المصدّر يدوياً عند الرغبة.',
    en: 'This browser uses Chromium v127+ App-Bound Encryption (v20). CloneBox strictly never bypasses it — optionally attach a manually exported Passwords.csv file.',
    tone: 'warning',
  },
  vs_setup_com_included: {
    ar: 'سيدرج CloneBox عقود تسجيل COM الخاصة بـ Visual Studio ومفاتيح Windows Kits تلقائياً لإعادة ربط المترجم وأداة vswhere دون إنترنت.',
    en: 'CloneBox includes Visual Studio Setup COM registration and Windows Kits dual-registry contracts to re-link linkers and vswhere offline.',
    tone: 'info',
  },
  db_service_stop_warning: {
    ar: 'تأكد من إيقاف خدمة قاعدة البيانات مؤقتاً قبل التغليف أو النقل لتجنب تلف ملفات السجل المفتوحة (WAL/ibdata).',
    en: 'Stop the database service briefly before packing or relocating to keep open journal files consistent.',
    tone: 'warning',
  },
};

const FALLBACK_WARNING: WarningMessageEntry = {
  ar: 'ملاحظة توافق: قد يعتمد هذا البرنامج على إعدادات خاصة بالجهاز عند الاستعادة على كمبيوتر آخر (راجع التفاصيل التقنية للمزيد).',
  en: 'Compatibility note: this app may rely on PC-specific settings when restored to another computer (see technical details for specifics).',
  tone: 'warning',
};

const SYSTEM_BOUND_CODES = new Set([
  'vs_msi_instance_bound',
  'uwp_sandbox',
  'kernel_driver_anticheat',
  'windows_service',
  'wsl_hyperv_bound',
  'db_service_bound',
]);

export function getPortabilityCopyBundle(lang: SupportedLanguage): PortabilityCopyBundle {
  if (lang === 'ar') {
    return {
      reassuringHeader:
        'عملية التغليف آمنة وتقرأ الملفات فقط بدون أي تعديل على جهازك؛ هذه الملاحظات تخص فقط عند الاستعادة أو النقل لجهاز آخر.',
      showTechLabel: 'عرض التفاصيل التقنية للمطورين',
      hideTechLabel: 'إخفاء التفاصيل التقنية للمطورين',
      techSectionLabel: 'التفاصيل التقنية (للمطورين):',
    };
  }
  return {
    reassuringHeader:
      'Packing is read-only and completely safe—it makes zero changes to your PC. These notes only apply when restoring or moving to another device.',
    showTechLabel: 'Technical details',
    hideTechLabel: 'Hide technical details',
    techSectionLabel: 'Technical details (for developers):',
  };
}

export function localizePortabilityWarning(
  warning: PortabilityWarning,
  lang: SupportedLanguage
): LocalizedPortabilityWarning {
  const normalizedCode = warning.code.trim().toLowerCase();
  const entry = PORTABILITY_WARNING_MAP[normalizedCode] ?? FALLBACK_WARNING;
  const fallbackTone: Exclude<PortabilityNoticeTone, 'portable'> =
    warning.severity === 'danger'
      ? 'danger'
      : warning.severity === 'info' || warning.severity === 'low'
        ? 'info'
        : entry.tone;

  return {
    code: warning.code,
    severity: warning.severity,
    plainSummary: lang === 'ar' ? entry.ar : entry.en,
    rawMessage: warning.message,
    tone: PORTABILITY_WARNING_MAP[normalizedCode] ? entry.tone : fallbackTone,
  };
}

export function localizePortabilityWarnings(
  warnings: PortabilityWarning[] | undefined,
  lang: SupportedLanguage
): LocalizedPortabilityWarning[] {
  if (!warnings || warnings.length === 0) return [];
  return warnings.map((w) => localizePortabilityWarning(w, lang));
}

/**
 * Resolves the overall visual tone for a portability assessment box.
 * Ensures `android_emulator_driver` and other calm/info notes stay amber or info,
 * never red `system_bound` unless a true system-bound blocker is also present.
 */
export function resolvePortabilityTone(
  portability: PortabilityAssessment | undefined,
  resolvedTier?: 'portable' | 'relocatable_remap' | 'system_bound'
): PortabilityNoticeTone {
  if (!portability) return 'portable';
  const warnings = portability.warnings ?? [];
  const normalizedCodes = warnings.map((w) => w.code.trim().toLowerCase());

  const hasTrueSystemBoundCode = normalizedCodes.some((c) => SYSTEM_BOUND_CODES.has(c));
  const hasSystemBoundFlags = Boolean(
    portability.isMsiBound || portability.isUwp || portability.hasServices
  );
  const hasOnlyCalmAndroidDriver =
    normalizedCodes.includes('android_emulator_driver') &&
    !hasTrueSystemBoundCode &&
    !hasSystemBoundFlags;

  if (hasOnlyCalmAndroidDriver) {
    return resolvedTier === 'portable' ? 'info' : 'warning';
  }

  if (
    resolvedTier === 'system_bound' ||
    hasTrueSystemBoundCode ||
    hasSystemBoundFlags
  ) {
    return 'danger';
  }

  if (resolvedTier === 'portable' && warnings.length === 0) {
    return 'portable';
  }

  const hasWarningTone = warnings.some((w) => {
    const entry = PORTABILITY_WARNING_MAP[w.code.trim().toLowerCase()];
    const t = entry?.tone ?? (w.severity === 'high' || w.severity === 'medium' ? 'warning' : 'info');
    return t === 'warning' || t === 'danger';
  });

  if (hasWarningTone || resolvedTier === 'relocatable_remap') {
    return 'warning';
  }

  return 'info';
}

export interface PortabilityVerdictMeta {
  confidenceLabel: string;
  recommendationLabel: string;
  badgeVariant: 'success' | 'warning' | 'danger';
  rangeLabel: string;
  willWorkTitle: string;
  limitationsTitle: string;
  verdictHeader: string;
}

export function getSuccessConfidenceLabel(
  confidence: SuccessConfidence,
  lang: SupportedLanguage
): string {
  if (lang === 'ar') {
    if (confidence === 'high') return 'ثقة عالية (95–100%)';
    if (confidence === 'medium') return 'ثقة متوسطة (75–90%)';
    return 'ثقة منخفضة (<50%)';
  }
  if (confidence === 'high') return 'High confidence (95–100%)';
  if (confidence === 'medium') return 'Medium confidence (75–90%)';
  return 'Low confidence (<50%)';
}

export function getRecommendationLabel(
  recommendation: PortabilityRecommendation,
  lang: SupportedLanguage
): string {
  if (lang === 'ar') {
    if (recommendation === 'recommended') return 'موصى به';
    if (recommendation === 'recommended_with_notes') return 'موصى به مع ملاحظات';
    return 'غير موصى به خام';
  }
  if (recommendation === 'recommended') return 'Recommended';
  if (recommendation === 'recommended_with_notes') return 'Recommended with notes';
  return 'Not recommended raw';
}

export function getPortabilityVerdictMeta(
  verdict: PortabilityVerdict | undefined,
  lang: SupportedLanguage
): PortabilityVerdictMeta | null {
  if (!verdict) return null;
  const badgeVariant: 'success' | 'warning' | 'danger' =
    verdict.successConfidence === 'high'
      ? 'success'
      : verdict.successConfidence === 'medium'
        ? 'warning'
        : 'danger';
  return {
    confidenceLabel: getSuccessConfidenceLabel(verdict.successConfidence, lang),
    recommendationLabel: getRecommendationLabel(verdict.recommendation, lang),
    badgeVariant,
    rangeLabel: verdict.successRangeLabel,
    willWorkTitle: lang === 'ar' ? 'ما سيعمل تلقائياً' : 'Works automatically',
    limitationsTitle: lang === 'ar' ? 'ما قد يحتاج خطوة إضافية' : 'May need an extra step',
    verdictHeader: lang === 'ar' ? 'تقييم قابلية النقل الصريح' : 'Honest Portability Verdict',
  };
}

export function getPortabilityContainerClasses(tone: PortabilityNoticeTone): {
  container: string;
  headerText: string;
  bodyText: string;
  iconText: string;
  techButton: string;
} {
  switch (tone) {
    case 'danger':
      return {
        container: 'border-rose-500/40 bg-rose-500/10',
        headerText: 'text-rose-800 dark:text-rose-200',
        bodyText: 'text-rose-900 dark:text-rose-100',
        iconText: 'text-rose-500',
        techButton: 'text-rose-700 dark:text-rose-300',
      };
    case 'portable':
      return {
        container: 'border-emerald-500/30 bg-emerald-500/5',
        headerText: 'text-emerald-800 dark:text-emerald-200',
        bodyText: 'text-emerald-900 dark:text-emerald-100',
        iconText: 'text-emerald-500',
        techButton: 'text-emerald-700 dark:text-emerald-300',
      };
    case 'info':
      return {
        container: 'border-sky-500/35 bg-sky-500/[0.08]',
        headerText: 'text-sky-900 dark:text-sky-200',
        bodyText: 'text-sky-950 dark:text-sky-100',
        iconText: 'text-sky-500',
        techButton: 'text-sky-700 dark:text-sky-300',
      };
    case 'warning':
    default:
      return {
        container: 'border-amber-500/35 bg-amber-500/10',
        headerText: 'text-amber-800 dark:text-amber-200',
        bodyText: 'text-amber-900 dark:text-amber-100',
        iconText: 'text-amber-500',
        techButton: 'text-amber-700 dark:text-amber-300',
      };
  }
}

/* -------------------------------------------------------------------------- */
/*  v2.1.0 Calm UI: Recipe Descriptions, Verdict Localization & AI Prompts    */
/* -------------------------------------------------------------------------- */

const STACK_DESCRIPTIONS: Record<string, { ar: string; en: string }> = {
  flutter: {
    ar: 'إطار Flutter وDart مع Pub Cache وأدوات Android المرتبطة تلقائياً.',
    en: 'Flutter & Dart SDK with Pub Cache and auto-linked Android tooling.',
  },
  android_sdk: {
    ar: 'أدوات Android SDK (adb وbuild-tools) وذاكرة Gradle والمحاكيات.',
    en: 'Android SDK (adb, build-tools), Gradle caches, and emulator AVDs.',
  },
  android_studio: {
    ar: 'بيئة Android Studio وإعداداتها وملحقاتها وبيئة Java المدمجة (JBR).',
    en: 'Android Studio IDE configs, plugins, and bundled JBR runtime.',
  },
  node_nodered: {
    ar: 'بيئة Node.js وnpm/pnpm/yarn وذاكرة الحزم وأدوات Node-RED.',
    en: 'Node.js runtime, npm/pnpm/yarn global packages, caches, and Node-RED.',
  },
  python: {
    ar: 'بيئة Python وpip وبيئات venv مع إعادة كتابة المسارات تلقائياً.',
    en: 'Python, pip cache, and virtual environments with auto path rewriting.',
  },
  rust_cargo: {
    ar: 'أدوات Rust وCargo وRustup مع ربط تلقائي بمترجم MSVC ومكتبات ويندوز.',
    en: 'Rust, Cargo, and Rustup with automatic MSVC/Windows Kits contract linking.',
  },
  dotnet: {
    ar: 'حزمة .NET SDK وذاكرة حزم NuGet وأدوات سطر الأوامر.',
    en: '.NET SDK, global NuGet package cache, and CLI tools.',
  },
  java_jdk: {
    ar: 'بيئة Java JDK وذاكرة Maven/Gradle وإعدادات JAVA_HOME.',
    en: 'Java JDK runtime, Maven/Gradle caches, and JAVA_HOME settings.',
  },
  golang: {
    ar: 'بيئة Go وذاكرة الوحدات (GOMODCACHE) وإعدادات GOPATH.',
    en: 'Go toolchain, module cache (GOMODCACHE), and GOPATH workspace.',
  },
  php_web: {
    ar: 'بيئة PHP وComposer وذاكرة الحزم وخوادم الويب المحلية.',
    en: 'PHP runtime, Composer caches, and local web tooling.',
  },
  ruby: {
    ar: 'بيئة Ruby وGem/Bundler وإعداداتها.',
    en: 'Ruby runtime, Gem/Bundler caches, and configuration.',
  },
  cpp_toolchain: {
    ar: 'أدوات بناء C/C++ (CMake وMinGW وMSVC) وملفات الربط.',
    en: 'C/C++ build toolchains (CMake, MinGW, MSVC) and linker tools.',
  },
  visual_studio: {
    ar: 'Visual Studio وBuild Tools مع عقود COM ومفاتيح Windows Kits دون إنترنت.',
    en: 'Visual Studio & Build Tools with offline COM and Windows Kits contracts.',
  },
  vscode: {
    ar: 'إعدادات وإضافات VS Code مع إعادة توجيه مسارات extensions.json.',
    en: 'VS Code settings and extensions with automatic extensions.json remap.',
  },
  cursor_ide: {
    ar: 'إعدادات وإضافات محرر Cursor مع إعادة ربط مسارات الإضافات.',
    en: 'Cursor IDE settings and extensions with automatic path remapping.',
  },
  jetbrains: {
    ar: 'إعدادات وإضافات برامج JetBrains (IntelliJ, PyCharm, WebStorm).',
    en: 'JetBrains IDEs (IntelliJ, PyCharm, WebStorm) settings and plugins.',
  },
  git_cli: {
    ar: 'أداة Git وإعدادات المستخدم العالمية وبيانات المستودعات.',
    en: 'Git CLI, global config, and repository helper settings.',
  },
  docker: {
    ar: 'أداة Docker Desktop وبيانات WSL2 (يُنصح بتصدير VHDX للجهاز الجديد).',
    en: 'Docker Desktop & WSL2 data (use wsl --export for new PC transfers).',
  },
  databases: {
    ar: 'قواعد البيانات المحلية (PostgreSQL/MySQL/MongoDB) وأدوات الإدارة.',
    en: 'Local databases (PostgreSQL/MySQL/MongoDB) and admin tools.',
  },
  gamedev: {
    ar: 'محركات تطوير الألعاب (Unity/Unreal/Godot) وإعداداتها وملحقاتها.',
    en: 'Game engines (Unity/Unreal/Godot) configs, caches, and templates.',
  },
  dev_dotfiles: {
    ar: 'ملفات الإعدادات الشخصية للمطور (.gitconfig, .ssh, .npmrc, .env).',
    en: 'Developer dotfiles (.gitconfig, .ssh, .npmrc, profiles).',
  },
};

export function getLocalizedStackDescription(
  recipeId: string,
  fallback: string,
  lang: SupportedLanguage
): string {
  const key = recipeId.trim().toLowerCase();
  const entry = STACK_DESCRIPTIONS[key];
  if (entry) return lang === 'ar' ? entry.ar : entry.en;
  return fallback;
}

const VERDICT_ITEM_RULES: Array<{ match: RegExp; ar: string; en?: string }> = [
  {
    match: /com.*setup|regsvr32|vswhere/i,
    ar: 'يتم إعادة تسجيل عقود Visual Studio COM (x64/x86) تلقائياً دون إنترنت.',
  },
  {
    match: /kitsroot10|windows kits|microsoft sdks/i,
    ar: 'يتم تحديث مفاتيح Windows Kits وSDK (64-bit & 32-bit) تلقائياً.',
  },
  {
    match: /new workloads|vs installer|\.vsconfig/i,
    ar: 'إضافة مكونات جديدة مستقبلاً أو إصلاح MSI يتم عبر Visual Studio Installer (.vsconfig).',
  },
  {
    match: /msvc linker|c\+\+ build tools/i,
    ar: 'إذا لم تُضمّن أدوات C++ Build Tools فقد تحتاجها لربط برامج ويندوز الأصلية.',
  },
  {
    match: /cargo_home|rustup_home|cargo/i,
    ar: 'يتم ضبط CARGO_HOME وRUSTUP_HOME وتحديث PATH وفحص rustc تلقائياً.',
  },
  {
    match: /flutter_root|flutter config/i,
    ar: 'يتم ضبط FLUTTER_ROOT وتشغيل أوامر flutter config وgit safe.directory تلقائياً.',
  },
  {
    match: /android_home|android_sdk_root|local\.properties/i,
    ar: 'يتم ضبط ANDROID_HOME وتحديث local.properties ومسارات avd/*.ini تلقائياً.',
  },
  {
    match: /java_home|jbr|jdk/i,
    ar: 'يتم اكتشاف JAVA_HOME (أو JBR المدمج مع Android Studio) وضبطه تلقائياً.',
  },
  {
    match: /license|android-licenses/i,
    ar: 'قد يلزم قبول التراخيص على جهاز جديد عبر الأمر flutter doctor --android-licenses.',
  },
  {
    match: /aehd|whpx|haxm|emulator accel/i,
    ar: 'قد يلزم تفعيل تسريع المحاكي (WHPX/AEHD) من SDK Manager أو ميزات ويندوز.',
  },
  {
    match: /pyvenv\.cfg/i,
    ar: 'يتم تحديث مسارات pyvenv.cfg تلقائياً.',
  },
  {
    match: /scripts\\?\*\.exe|shebang|launcher/i,
    ar: 'يتم ترقيع مشغّلات Scripts\\*.exe داخل بيئات venv تلقائياً عند النقل.',
  },
  {
    match: /pip freeze/i,
    ar: 'يتم حفظ قائمة مكتبات pip freeze للرجوع إليها عند الحاجة.',
  },
  {
    match: /extensions\.json/i,
    ar: 'يتم إعادة كتابة مسارات extensions.json للإضافات تلقائياً.',
  },
  {
    match: /dpapi|re-login|cloud login|sign.?in/i,
    ar: 'بسبب تشفير ويندوز المرتبط بالجهاز (DPAPI) قد تحتاج تسجيل الدخول مجدداً للحسابات السحابية.',
  },
  {
    match: /ext4\.vhdx|wsl --export|wsl2/i,
    ar: 'حاويات Docker مخزنة داخل قرص WSL2 الافتراضي؛ استخدم wsl --export / --import للنقل النظيف لجهاز جديد.',
  },
  {
    match: /sql dump|stop.*service|database.*service/i,
    ar: 'أوقف خدمة قاعدة البيانات قبل النقل، واستخدم نسخة SQL Dump لضمان سلامة البيانات الحساسة.',
  },
  {
    match: /pgadmin/i,
    ar: 'إعدادات pgAdmin محمولة وتنتقل مباشرة.',
  },
  {
    match: /nuget\.config|globalpackagesfolder/i,
    ar: 'يتم تحديث globalPackagesFolder داخل NuGet.Config تلقائياً.',
  },
  {
    match: /settings\.xml|localrepository/i,
    ar: 'يتم تحديث localRepository داخل Maven settings.xml تلقائياً.',
  },
  {
    match: /php\.ini|extension_dir/i,
    ar: 'يتم تحديث مسارات extension_dir وinclude_path داخل php.ini تلقائياً.',
  },
  {
    match: /leftover.*android|android sdk.*missing/i,
    ar: 'عُثر على بقايا ملفات فقط داخل ~/.android؛ حزمة Android SDK الأساسية غير موجودة.',
  },
  {
    match: /leftover.*flutter|flutter\.bat.*missing/i,
    ar: 'عُثر على بقايا ملفات أو كاش فقط؛ حزمة Flutter SDK الأساسية غير موجودة.',
  },
  {
    match: /leftover|cache\/config files only/i,
    ar: 'عُثر على بقايا كاش أو إعدادات فقط؛ ملفات التشغيل الأساسية غير مثبتة.',
  },
  {
    match: /bookmarks|history|extensions|settings/i,
    ar: 'تنتقل المفضلة والسجل والإضافات والإعدادات بنسبة 100%.',
  },
  {
    match: /passwords\.csv|app-bound/i,
    ar: 'على جهاز جديد يلزم تسجيل الدخول أو إرفاق ملف Passwords.csv المصدّر يدوياً.',
  },
  {
    match: /firefox.*nss|key4\.db/i,
    ar: 'تنتقل كلمات المرور والجلسات في Firefox بنسبة 100% عبر مخزن NSS المحمول.',
  },
  {
    match: /ssh|dotfiles|gitconfig/i,
    ar: 'تنتقل ملفات الإعدادات ومفاتيح SSH بأمان مع مسار المستخدم الجديد.',
  },
];

export function localizeVerdictItem(text: string, lang: SupportedLanguage): string {
  const clean = text.trim();
  if (!clean) return '';
  if (lang !== 'ar') return clean;
  // Already predominantly Arabic
  if (/[\u0600-\u06FF]/.test(clean) && !/[A-Za-z]{4,}.*[A-Za-z]{4,}.*[A-Za-z]{4,}/.test(clean)) {
    return clean;
  }
  for (const rule of VERDICT_ITEM_RULES) {
    if (rule.match.test(clean)) {
      return rule.ar;
    }
  }
  return clean;
}

export interface StackSingleStatusPill {
  label: string;
  variant: 'success' | 'warning' | 'danger' | 'neutral';
  tone: 'portable' | 'partial' | 'remap' | 'system_bound' | 'not_detected';
}

export function getStackSingleStatusPill(
  stack: DevStack,
  lang: SupportedLanguage
): StackSingleStatusPill {
  const isAr = lang === 'ar';
  const status = stack.detectionStatus ?? (stack.detected ? 'detected' : 'not_detected');

  if (status === 'partial') {
    return {
      label: isAr ? 'ملفات متبقية (ناقصة)' : 'Leftover files (partial)',
      variant: 'warning',
      tone: 'partial',
    };
  }
  if (status === 'not_detected' || !stack.detected) {
    return {
      label: isAr ? 'غير مثبتة' : 'Not detected',
      variant: 'neutral',
      tone: 'not_detected',
    };
  }

  const tier = stack.portability?.portabilityTier;
  const recommendation = stack.portability?.verdict?.recommendation;
  if (recommendation === 'not_recommended_raw' || tier === 'system_bound') {
    return {
      label: isAr ? 'تحتاج خطوات إضافية' : 'Needs extra steps',
      variant: 'danger',
      tone: 'system_bound',
    };
  }
  if (tier === 'relocatable_remap' || recommendation === 'recommended_with_notes') {
    return {
      label: isAr ? 'مكتشفة • ربط تلقائي' : 'Detected • Auto-remap',
      variant: 'warning',
      tone: 'remap',
    };
  }
  return {
    label: isAr ? 'مكتشفة • جاهزة للنقل' : 'Detected • Ready',
    variant: 'success',
    tone: 'portable',
  };
}

export interface ManualGuideStep {
  title: string;
  command?: string;
  note?: string;
}

export interface ManualGuideBundle {
  manualSteps: ManualGuideStep[];
  aiPrompt: string;
}

export function buildManualGuideAndAiPrompt(
  input:
    | { kind: 'stack'; stack: DevStack }
    | { kind: 'smoke'; check: SmokeTestCheckResult; stackName?: string },
  lang: SupportedLanguage
): ManualGuideBundle {
  const isAr = lang === 'ar';

  if (input.kind === 'smoke') {
    const { check, stackName } = input;
    const isFlutter = check.id.toLowerCase().includes('flutter') || check.label.toLowerCase().includes('flutter');
    const isRust = check.id.toLowerCase().includes('rust') || check.label.toLowerCase().includes('rust');
    const manualSteps: ManualGuideStep[] = isFlutter
      ? [
          {
            title: isAr ? 'السماح بمجلد Flutter في Git' : 'Mark Flutter directory safe in Git',
            command: 'git config --global --add safe.directory "*"',
          },
          {
            title: isAr ? 'ربط مسار Android SDK بـ Flutter' : 'Link Android SDK path to Flutter',
            command: 'flutter config --android-sdk "$env:LOCALAPPDATA\\Android\\Sdk"',
          },
          {
            title: isAr ? 'قبول تراخيص Android (إن لزم)' : 'Accept Android licenses (if needed)',
            command: 'flutter doctor --android-licenses',
          },
          {
            title: isAr ? 'إعادة فحص جاهزية Flutter' : 'Re-verify Flutter environment',
            command: 'flutter doctor -v',
          },
        ]
      : isRust
        ? [
            {
              title: isAr ? 'التأكد من إصدار Rust وCargo' : 'Verify Rust & Cargo toolchain',
              command: 'rustc --version; cargo --version',
            },
            {
              title: isAr ? 'التحقق من ارتباط Visual Studio Build Tools' : 'Verify Visual Studio Build Tools link',
              command: '& "${env:ProgramFiles(x86)}\\Microsoft Visual Studio\\Installer\\vswhere.exe" -latest -property installationPath',
            },
            {
              title: isAr ? 'اختبار ترجمة وربط برنامج صغير' : 'Run minimal compile+link test',
              command: 'echo "fn main(){}" > $env:TEMP\\cb_test.rs; rustc $env:TEMP\\cb_test.rs -o $env:TEMP\\cb_test.exe',
            },
          ]
        : [
            {
              title: isAr ? 'التحقق من تنفيذ الأمر يدوياً' : 'Run the failing check manually',
              command: check.id,
              note: check.output.slice(0, 200),
            },
          ];

    const aiPrompt = isAr
      ? [
          'أحتاج مساعدة في إصلاح مشكلة بعد استعادة بيئة التطوير باستخدام CloneBox على Windows:',
          stackName ? `- البيئة: ${stackName}` : null,
          `- الفحص الفاشل: ${check.label} (${check.id})`,
          check.exitCode !== undefined ? `- رمز الخروج: ${check.exitCode}` : null,
          check.output ? `- المخرجات:\n${check.output}` : null,
          '',
          'أعطني أوامر PowerShell الدقيقة والآمنة لإصلاح المشكلة خطوة بخطوة دون حذف أي بيانات أو مشاريع.',
        ]
          .filter(Boolean)
          .join('\n')
      : [
          'Please help fix a post-restore smoke test failure from CloneBox on Windows:',
          stackName ? `- Stack: ${stackName}` : null,
          `- Failed check: ${check.label} (${check.id})`,
          check.exitCode !== undefined ? `- Exit code: ${check.exitCode}` : null,
          check.output ? `- Output:\n${check.output}` : null,
          '',
          'Give me exact, safe step-by-step PowerShell commands to fix it without deleting user projects or data.',
        ]
          .filter(Boolean)
          .join('\n');

    return { manualSteps, aiPrompt };
  }

  const { stack } = input;
  const recipe = stack.recipeId.toLowerCase();
  const root = stack.rootPath || '';
  const rootForward = root.replace(/\\/g, '/');

  let manualSteps: ManualGuideStep[] = [];
  if (recipe === 'flutter' || recipe === 'android_sdk' || recipe === 'android_studio') {
    manualSteps = [
      {
        title: isAr ? 'إضافة مجلد Flutter إلى Git safe.directory' : 'Allow Flutter folder in Git safe.directory',
        command: rootForward
          ? `git config --global --add safe.directory "${rootForward}"`
          : 'git config --global --add safe.directory "C:/src/flutter"',
      },
      {
        title: isAr ? 'توجيه Flutter إلى Android SDK' : 'Configure Flutter Android SDK path',
        command: 'flutter config --android-sdk "$env:LOCALAPPDATA\\Android\\Sdk"',
      },
      {
        title: isAr ? 'توجيه Flutter إلى Java/JBR (إن لم يُكتشف)' : 'Configure Flutter JDK/JBR path',
        command: 'flutter config --jdk-dir "C:\\Program Files\\Android\\Android Studio\\jbr"',
      },
      {
        title: isAr ? 'قبول تراخيص Android SDK' : 'Accept Android SDK licenses',
        command: 'flutter doctor --android-licenses',
      },
      {
        title: isAr ? 'التحقق النهائي' : 'Final verification',
        command: 'flutter doctor -v',
      },
    ];
  } else if (recipe === 'rust_cargo' || recipe === 'visual_studio') {
    manualSteps = [
      {
        title: isAr ? 'التحقق من وجود Visual Studio عبر vswhere' : 'Verify Visual Studio via vswhere',
        command: '& "${env:ProgramFiles(x86)}\\Microsoft Visual Studio\\Installer\\vswhere.exe" -latest -property installationPath',
      },
      {
        title: isAr ? 'فحص متغيري CARGO_HOME وRUSTUP_HOME' : 'Verify CARGO_HOME & RUSTUP_HOME',
        command: 'Write-Host "CARGO_HOME=$env:CARGO_HOME"; Write-Host "RUSTUP_HOME=$env:RUSTUP_HOME"',
      },
      {
        title: isAr ? 'تحديث أو اختبار أداة البناء' : 'Verify Rust compile & link',
        command: 'rustc --version; cargo --version',
      },
    ];
  } else if (recipe === 'docker') {
    manualSteps = [
      {
        title: isAr ? 'تصدير حاويات WSL2 قبل نقل الجهاز' : 'Export WSL2 containers before migrating',
        command: 'wsl --export docker-desktop-data D:\\docker-data.tar',
      },
      {
        title: isAr ? 'استيرادها على الجهاز الجديد' : 'Import on the target PC',
        command: 'wsl --import docker-desktop-data D:\\DockerData D:\\docker-data.tar --version 2',
      },
    ];
  } else if (recipe === 'databases') {
    manualSteps = [
      {
        title: isAr ? 'إيقاف خدمة قاعدة البيانات قبل التغليف' : 'Stop database service before packing',
        command: 'Get-Service *postgres*,*mysql*,*mongo* | Where-Object Status -eq "Running"',
      },
      {
        title: isAr ? 'أخذ نسخة SQL Dump احتياطية' : 'Create a safe SQL dump backup',
        command: 'pg_dumpall -U postgres > D:\\all_databases.sql',
      },
    ];
  } else if (recipe === 'python') {
    manualSteps = [
      {
        title: isAr ? 'التحقق من Python وpip' : 'Verify Python & pip',
        command: 'python --version; python -m pip --version',
      },
      {
        title: isAr ? 'إعادة إنشاء venv إذا فشل مشغّل Scripts' : 'Recreate venv if needed',
        command: 'python -m venv .venv; .\\.venv\\Scripts\\pip install -r requirements.txt',
      },
    ];
  } else {
    manualSteps = [
      {
        title: isAr ? 'فحص البيئة من سطر الأوامر' : 'Verify stack CLI in PowerShell',
        command: root ? `dir "${root}"` : `where.exe ${recipe.split('_')[0]}`,
      },
    ];
  }

  const aiPrompt = isAr
    ? [
        `أستخدم تطبيق CloneBox على Windows وأريد إكمال إعداد أو إصلاح بيئة التطوير التالية:`,
        `- الاسم: ${stack.name} (${stack.recipeId})`,
        stack.version ? `- الإصدار: ${stack.version}` : null,
        `- الحالة: ${stack.detectionStatus ?? (stack.detected ? 'detected' : 'not_detected')}`,
        root ? `- المسار: ${root}` : null,
        stack.detectionNote ? `- ملاحظة الفحص: ${localizeVerdictItem(stack.detectionNote, 'ar')}` : null,
        stack.portability?.verdict?.limitationsItems?.length
          ? `- الملاحظات: ${stack.portability.verdict.limitationsItems.map((i) => localizeVerdictItem(i, 'ar')).join(' | ')}`
          : null,
        '',
        'أعطني خطوات PowerShell واضحة وآمنة للتحقق وإكمال الإعداد دون حذف أي مشاريع أو ملفات مستخدم.',
      ]
        .filter(Boolean)
        .join('\n')
    : [
        `I am using CloneBox on Windows and need help setting up or repairing this dev stack:`,
        `- Stack: ${stack.name} (${stack.recipeId})`,
        stack.version ? `- Version: ${stack.version}` : null,
        `- Status: ${stack.detectionStatus ?? (stack.detected ? 'detected' : 'not_detected')}`,
        root ? `- Root path: ${root}` : null,
        stack.detectionNote ? `- Detection note: ${stack.detectionNote}` : null,
        stack.portability?.verdict?.limitationsItems?.length
          ? `- Notes: ${stack.portability.verdict.limitationsItems.join(' | ')}`
          : null,
        '',
        'Please provide clear, safe PowerShell commands step by step without deleting user projects or files.',
      ]
        .filter(Boolean)
        .join('\n');

  return { manualSteps, aiPrompt };
}
