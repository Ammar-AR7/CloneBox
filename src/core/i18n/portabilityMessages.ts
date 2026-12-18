import type { SupportedLanguage } from '@/core/store/useUIStore';
import type { PortabilityAssessment, PortabilityWarning } from '@/types/clonebox';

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
