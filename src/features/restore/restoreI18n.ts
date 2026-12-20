import type { SupportedLanguage } from '@/core/store/useUIStore';
import type { EnvVarEntry, HeavyDirInfo } from '@/types/clonebox';

export { formatBytes } from '@/shared/utils/format';

export function formatDuration(ms: number, lang: SupportedLanguage): string {
  if (!Number.isFinite(ms) || ms <= 0) return lang === 'ar' ? '0 ث' : '0s';
  if (ms < 1000) return `${Math.round(ms)} ms`;
  const totalSec = Math.round(ms / 1000);
  const min = Math.floor(totalSec / 60);
  const sec = totalSec % 60;
  if (min === 0) return lang === 'ar' ? `${sec} ث` : `${sec}s`;
  return lang === 'ar' ? `${min} د ${sec} ث` : `${min}m ${sec}s`;
}

export function formatDateTime(iso: string, lang: SupportedLanguage): string {
  if (!iso) return '—';
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso;
  return d.toLocaleString(lang === 'ar' ? 'ar-EG' : 'en-US', {
    dateStyle: 'medium',
    timeStyle: 'short',
  });
}

export function isPasswordErrorMessage(message: string): boolean {
  const lower = message.toLowerCase();
  return (
    lower.includes('password') ||
    lower.includes('decrypt') ||
    lower.includes('cipher') ||
    lower.includes('encrypted') ||
    lower.includes('كلمة المرور') ||
    lower.includes('تشفير')
  );
}

export function extractDriveLetter(path: string): string {
  const match = path.trim().match(/^([A-Za-z]:)/);
  return match ? `${match[1].toUpperCase()}\\` : '';
}

export function getTokenFriendlyBadges(
  rawPath: string | undefined,
  lang: SupportedLanguage
): string[] {
  if (!rawPath) return [];
  const upper = rawPath.toUpperCase();
  const isAr = lang === 'ar';
  const labels: string[] = [];
  if (upper.includes('{{SAVED_GAMES}}')) {
    labels.push(isAr ? 'الألعاب المحفوظة (Saved Games)' : 'Saved Games');
  }
  if (upper.includes('{{DOCUMENTS}}')) {
    labels.push(isAr ? 'المستندات (Documents)' : 'Documents');
  }
  if (upper.includes('{{PUBLIC_DOCUMENTS}}')) {
    labels.push(isAr ? 'المستندات العامة (Public)' : 'Public Documents');
  }
  if (upper.includes('{{LOCALAPPDATA_LOW}}')) {
    labels.push(isAr ? 'AppData LocalLow' : 'AppData LocalLow');
  }
  if (upper.includes('{{INSTALL_ROOT:')) {
    labels.push(isAr ? 'داخل مجلد اللعبة/البرنامج' : 'In-Folder Save');
  }
  return labels;
}

function escapeRegExp(str: string): string {
  return str.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
}

/**
 * Computes a preview of how an environment variable value changes
 * when heavy directory overrides or install root overrides are applied.
 */
export function computeRemappedEnvValue(
  env: EnvVarEntry,
  heavyDirs: HeavyDirInfo[],
  heavyDirOverrides: Record<string, string>,
  installRootOverrides: Record<string, string>
): { remapped: string; changed: boolean } {
  let nextValue = env.value;

  // 1. Direct envVarName match from heavyDirs
  for (const dir of heavyDirs) {
    const override = heavyDirOverrides[dir.id]?.trim();
    if (!override || override === dir.path) continue;

    if (dir.envVarName && dir.envVarName.toUpperCase() === env.name.toUpperCase()) {
      if (!env.isPathList) {
        nextValue = override;
      } else {
        const re = new RegExp(escapeRegExp(dir.path), 'gi');
        nextValue = nextValue.replace(re, override);
      }
    } else if (dir.path) {
      const re = new RegExp(escapeRegExp(dir.path), 'gi');
      nextValue = nextValue.replace(re, override);
    }
  }

  // 2. Replace any matched token path prefixes if install root overrides exist
  const rootEntries = Object.values(installRootOverrides).filter((v) => Boolean(v?.trim()));
  if (rootEntries.length > 0 && env.matchedTokens.length > 0) {
    for (const token of env.matchedTokens) {
      const matchingOverride = heavyDirs.find(
        (d) =>
          heavyDirOverrides[d.id]?.trim() &&
          (d.path.toLowerCase() === token.toLowerCase() ||
            token.toLowerCase().includes(d.path.toLowerCase()))
      );
      if (matchingOverride && heavyDirOverrides[matchingOverride.id]) {
        const re = new RegExp(escapeRegExp(token), 'gi');
        nextValue = nextValue.replace(re, heavyDirOverrides[matchingOverride.id].trim());
      }
    }
  }

  return {
    remapped: nextValue,
    changed: nextValue !== env.value,
  };
}

export const restoreTexts = {
  ar: {
    steps: [
      { id: 1, title: 'معاينة الحزمة ووضع الاستعادة', short: 'المعاينة والوضع' },
      { id: 2, title: 'توجيه المسارات والبيئة', short: 'المسارات الثقيلة' },
      { id: 3, title: 'فحص التوافق والتعارضات', short: 'فحص الجاهزية' },
      { id: 4, title: 'التنفيذ وفحص الجاهزية', short: 'التنفيذ والفحص' },
    ],
    picker: {
      title: 'اختر حزمة .clonebox أو .exe للاستعادة',
      subtitle: 'اسحب ملف .clonebox أو المثبّت الذاتي .exe وأفلته هنا، أو استعرض جهازك، أو أدخل المسار مباشرة.',
      dropActive: 'أفلت الحزمة (.clonebox / .exe) هنا لفتحها فوراً',
      browseBtn: 'استعراض ملف .clonebox / .exe',
      loadBtn: 'فحص الحزمة',
      pathPlaceholder: 'مثال: D:\\CloneBoxVault\\flutter-dev-stack.clonebox',
      changePackage: 'تغيير الحزمة',
      inspecting: 'جاري قراءة فهرس الحزمة...',
      vaultShortcut: 'أو اختر من خزنة الحزم',
      encryptedBadge: 'مشفّرة AES-256',
      plainBadge: 'غير مشفّرة',
      handoffLoaded: 'تم تحميل الحزمة المطلوبة بنجاح',
    },
    oversizeSfx: {
      badge: 'ملف .exe أكبر من 3.8 ج.ب',
      title: 'تنبيه: ملف .exe يتجاوز حد ويندوز التنفيذي (4 ج.ب)',
      desc: 'نظام ويندوز لا يستطيع تشغيل ملفات .exe أكبر من 4 ج.ب مباشرة ("This app can\'t run on your PC"). يقرأ CloneBox حزمتك من داخله مباشرة بدون أي فقدان، ويمكنك تحويله الآن بضغطة واحدة إلى مجلد مثبّت بأيقونة الحزمة يعمل على أي جهاز.',
      convertBtn: 'تحويل إلى مجلد مثبّت آمن',
      convertingBtn: 'جاري التحويل...',
      convertedTitle: 'تم إنشاء مجلد المثبّت الآمن بنجاح',
      openFolderBtn: 'فتح المجلد الناتج',
    },
    passwordModal: {
      title: 'حزمة محمية بكلمة مرور',
      description: 'هذه الحزمة مشفّرة. أدخل كلمة المرور لفك فهرس الطبقات والبدء بالاستعادة.',
      label: 'كلمة المرور',
      placeholder: 'أدخل كلمة مرور الحزمة...',
      unlock: 'فتح الحزمة',
      wrongPassword: 'كلمة المرور غير صحيحة أو تعذر فك التشفير. حاول مرة أخرى.',
      required: 'يرجى إدخال كلمة المرور أولاً.',
    },
    step1: {
      manifestTitle: 'بيانات الحزمة والبيئة المصدر',
      machine: 'الجهاز المصدر',
      arch: 'المعمارية',
      createdAt: 'تاريخ الإنشاء',
      formatVersion: 'إصدار الصيغة',
      fileSize: 'حجم الملف',
      totalUncompressed: 'الحجم الأصلي',
      appsIncluded: 'البرامج المضمّنة',
      layerBreakdown: 'توزيع الطبقات والكتل',
      compressed: 'مضغوط',
      uncompressed: 'أصلي',
      blocksCount: 'كتلة',
      runtimeSnapshot: 'لقطة مديري الحزم المرفقة',
      modeTitle: 'اختر وضع الاستعادة',
      customModeHint: 'تلميح: يمكنك اختيار «فك مخصص» في أي وقت لإلغاء تحديد الكاش أو ملفات التشغيل أو مفاتيح الذاكرة الفرعية أو برامج محددة قبل الاستعادة.',
      modes: {
        full: {
          title: 'تثبيت كامل',
          desc: 'استعادة البرامج، ملفات التشغيل، الذاكرة، الكاش، الريجستري، متغيرات البيئة، والاختصارات.',
        },
        custom: {
          title: 'فك مخصص',
          desc: 'تحكم دقيق في البرامج المطلوبة، تضمين ملفات التشغيل أو الكاش، واختيار مفاتيح الذاكرة الفرعية.',
        },
        memory_only: {
          title: 'استعادة الذاكرة فقط',
          desc: 'استعادة الإعدادات وملفات المستخدم والريجستري ومتغيرات البيئة فقط دون نسخ ملفات البرامج الثقيلة.',
        },
        cache_merge: {
          title: 'دمج الكاش فقط (Smart Cache Merge)',
          desc: 'دمج ذكي لمجلدات الكاش والحزم (مثل pub-cache وGradle وnpm) مع البيئة الحالية دون استبدال البرامج.',
        },
      },
      customOptionsTitle: 'تخصيص محتويات الفك المخصص',
      selectApps: 'البرامج المختارة للاستعادة',
      includeRuntime: 'تضمين ملفات التشغيل الأساسية (Runtime)',
      includeRuntimeDesc: 'استعادة المجلدات التنفيذية للبرامج والأدوات.',
      includeCache: 'تضمين مجلدات الكاش الثقيلة (Cache)',
      includeCacheDesc: 'استعادة كاش الحزم والمكتبات لتفادي إعادة التحميل.',
      memorySubkeysTitle: 'مفاتيح الذاكرة الفرعية لكل برنامج',
      noMemorySubkeys: 'لا توجد مفاتيح ذاكرة فرعية مفصّلة لهذه البرامج.',
      selectAll: 'تحديد الكل',
      deselectAll: 'إلغاء الكل',
      noAppsSelectedError: 'يجب اختيار برنامج واحد على الأقل للاستعادة.',
      presetFull: 'كامل',
      presetMemoryOnly: 'ذاكرة فقط',
      presetRuntimeOnly: 'تشغيل فقط',
      appRuntimeToggle: 'ملفات التشغيل',
      appCacheToggle: 'الكاش',
    },
    step2: {
      title: 'توجيه المسارات الثقيلة وإعادة الربط التلقائي',
      subtitle: 'وجّه المجلدات الثقيلة وجذور التثبيت إلى أقراص ذات مساحة أكبر مع تحديث تلقائي لمتغيرات البيئة.',
      drivesFreeTitle: 'مساحة الأقراص المتاحة',
      freeLabel: 'متاح',
      heavyDirsTitle: 'المجلدات الثقيلة في الحزمة',
      noHeavyDirs: 'لا توجد مجلدات ثقيلة مسجلة في هذه الحزمة.',
      safetyGroups: {
        relocatable: {
          badge: '🟢 آمن للنقل (Relocatable)',
          hint: 'يمكن نقله لأي قرص بحرية تامة دون كسر البرنامج.',
        },
        relocatable_with_remap: {
          badge: '🟡 نقل مع إعادة توجيه (Remap)',
          hint: 'ينقل بأمان مع تحديث متغيرات البيئة أو الروابط تلقائياً.',
        },
        pinned: {
          badge: '🔴 مثبّت في مساره (Pinned)',
          hint: 'يُفضّل إبقاؤه في المسار الأصلي لتفادي تعطل الريجستري أو النظام.',
        },
      },
      originalPath: 'المسار الأصلي',
      targetPath: 'المسار الهدف',
      resetPath: 'إعادة للأصلي',
      installRootsTitle: 'تخصيص جذور التثبيت للبرامج (اختياري)',
      installRootPlaceholder: 'اتركه فارغاً للاستعادة في المسار الأصلي...',
      quickRelocateTitle: 'نقل شامل سريع (تحرير قرص C بنقرة واحدة)',
      quickRelocateDesc: 'اختر قرصاً أو مجلداً رئيسياً ليتم توجيه البرامج والذاكرة والكاش إليه تلقائياً مع الحفاظ على ربطها بالنظام.',
      quickRelocatePlaceholder: 'مثال: D:\\CloneBoxApps',
      quickRelocateApply: 'تطبيق على الكل',
      quickRelocateReset: 'إعادة للأصلي',
      memoryDirsTitle: 'تخصيص مسارات الذاكرة والإعدادات (AppData / Settings)',
      memoryDirPlaceholder: 'اتركه فارغاً للاستعادة في المسار الأصلي...',
      noMemoryDirs: 'لا توجد مسارات ذاكرة مخصصة في هذه الحزمة.',
      linkRelocated: 'ربط المسارات المنقولة تلقائياً (NTFS Junctions)',
      linkRelocatedDesc: 'إنشاء روابط نظام شفافة من المسارات الأصلية إلى المسارات الجديدة حتى تتعرف البرامج عليها فوراً.',
      envSynthesized: 'جديد (تلقائي)',
      envPreviewTitle: 'معاينة حية لمتغيرات البيئة (ENV Preview)',
      envScope: 'النطاق',
      envName: 'المتغير',
      envOriginal: 'القيمة الأصلية',
      envRemapped: 'القيمة بعد التوجيه',
      envUpdated: 'محدّث',
      envUnchanged: 'بدون تغيير',
      noEnvVars: 'لا توجد متغيرات بيئة مسجلة في هذه الحزمة.',
      optionsTitle: 'خيارات تكامل النظام',
      updateEnv: 'تحديث متغيرات البيئة (ENV) تلقائياً',
      updateEnvDesc: 'تحديث متغيرات مثل PUB_CACHE وANDROID_HOME وPATH بالمسارات الجديدة.',
      rebuildShortcuts: 'إعادة بناء الاختصارات (Shortcuts)',
      rebuildShortcutsDesc: 'إنشاء اختصارات سطح المكتب وقائمة ابدأ وتوجيهها للمسارات المستعادة.',
      mainRuntimePathsTitle: 'مسارات تثبيت البرامج الأساسية',
      mainRuntimePathsDesc: 'حدد مكان تثبيت كل برنامج أساسي مباشرةً، مع مؤشر فوري للمساحة المتاحة على القرص الهدف.',
      runtimeSizeLabel: 'حجم التشغيل',
      versionPrefix: 'الإصدار',
      deepDetailsTitle: 'التفاصيل العميقة والمتقدمة',
      deepDetailsHint: 'مسارات الذاكرة، المجلدات الثقيلة/الكاش، متغيرات البيئة، وروابط النظام المتقدمة.',
      deepDetailsShow: 'عرض التفاصيل',
      deepDetailsHide: 'إخفاء التفاصيل',
      memoryCountUnit: 'مسارات ذاكرة',
      heavyCountUnit: 'مجلدات ثقيلة',
      envCountUnit: 'متغيرات بيئة',
      activeOverridesUnit: 'تعديلات نشطة',
    },
    step3: {
      title: 'فحص التوافق والتعارضات (Preflight Guard)',
      subtitle: 'نتحقق من المعمارية، المساحة الحرة، حزم التشغيل، صلاحيات المسؤول، والعمليات القافلة قبل لمس القرص.',
      rerunBtn: 'إعادة الفحص',
      runningPreflight: 'جاري فحص النظام والملفات المتعارضة...',
      archCheck: 'فحص المعمارية',
      sourceArch: 'معمارية الحزمة',
      targetArch: 'معمارية الجهاز',
      compatible: 'متوافقة',
      incompatible: 'غير متوافقة',
      uacTitle: 'مطلوب صلاحيات المسؤول (UAC)',
      uacDesc: 'تتضمن هذه الاستعادة كتابة في مفاتيح HKLM أو Program Files. أعد التشغيل كمسؤول لتفادي فشل الصلاحيات.',
      elevateBtn: 'إعادة التشغيل بصلاحيات المسؤول',
      drivesTitle: 'فحص المساحة المطلوبة على الأقراص',
      required: 'المطلوب',
      available: 'المتاح',
      sufficient: 'كافٍ',
      insufficient: 'غير كافٍ',
      runtimesTitle: 'حزم التشغيل الأساسية (Runtimes)',
      installed: 'مثبّت',
      missing: 'غير مثبّت',
      lockingTitle: 'عمليات قافلة للملفات (Process Guard)',
      lockingDesc: 'هذه البرامج تعمل حالياً وقد تمنع استبدال الملفات المستهدفة:',
      killProcessesBtn: 'إغلاق العمليات بأمان',
      noLocking: 'لا توجد عمليات قافلة للمسارات المستهدفة.',
      conflictsTitle: 'شجرة التعارضات (Dry-Run Conflict Tree)',
      noConflicts: 'لم يتم رصد أي تعارضات حالية على القرص أو الريجستري.',
      conflictPolicyTitle: 'سياسة حل التعارضات',
      policies: {
        skip: {
          title: 'تخطي الموجود (Skip)',
          desc: 'الاحتفاظ بالملفات الموجودة حالياً واستعادة المفقود فقط.',
        },
        overwrite_with_backup: {
          title: 'استبدال مع نسخة احتياطية (Overwrite + Backup)',
          desc: 'حفظ نسخة احتياطية من الملفات المتعارضة قبل استبدالها.',
        },
        merge_newer: {
          title: 'دمج الأحدث (Merge Newer)',
          desc: 'استبدال الملفات فقط إذا كانت نسخة الحزمة أحدث (مثالي لدمج الكاش).',
        },
      },
      warningsTitle: 'تحذيرات النظام',
      existingAppsTitle: 'برامج موجودة مسبقاً أو قيد التشغيل على هذا الجهاز',
      existingAppsDesc: 'تم اكتشاف برامج من هذه الحزمة مثبّتة أو شغّالة حالياً على جهازك. يمكنك تخطي المثبتة مسبقاً لحمايتها من الاستبدال:',
      alreadyInstalledBadge: 'موجود مسبقاً',
      runningNowBadge: 'شغال الآن',
      skipExistingBtn: 'تخطي البرامج المثبتة مسبقاً',
      allAppsSkippedWarning: 'جميع البرامج في هذه الحزمة مثبتة مسبقاً — يمكنك استخدام وضع «استعادة الذاكرة فقط» أو إلغاء تحديد ملفات التشغيل في «فك مخصص».',
      canProceedBadge: 'جاهز للتنفيذ',
      blockedBadge: 'توجد عوائق يجب معالجتها',
      startRestoreBtn: 'بدء التنفيذ والاستعادة',
      safetyNetTitle: 'شبكة الأمان قبل الاستعادة',
      safetyNetDesc: 'خيارات حماية اختيارية لتمكين التراجع الكامل عن تغييرات النظام أو متغيرات البيئة لاحقاً.',
      createRestorePointLabel: 'إنشاء نقطة استعادة للنظام (Windows Restore Point) قبل الاستعادة',
      createRestorePointDesc: 'موصى به — يتطلب صلاحيات المسؤول (Admin) لحفظ نقطة رجوع على مستوى ويندوز.',
      backupEnvLabel: 'حفظ نسخة احتياطية دائمة من متغيرات البيئة (ENV Snapshot)',
      backupEnvDesc: 'يحفظ ملف JSON وملف .reg للاسترجاع الفوري لمتغيرات المستخدم والنظام.',
      archiveCleanupTitle: 'الفك والحذف لتوفير المساحة (اختياري)',
      archiveCleanupDesc: 'تحكّم في مصير ملف الحزمة الأصلي بعد أو أثناء الاستعادة إذا كانت المساحة الحرة محدودة.',
      archiveCleanupModes: {
        keep: {
          title: 'الإبقاء على ملف الحزمة (الافتراضي)',
          desc: 'الطريقة الأكثر أماناً — يبقى ملف الحزمة سليماً ويمكن إعادة استخدامه أو التراجع.',
        },
        delete_after_success: {
          title: 'الحذف التلقائي بعد النجاح والتحقق',
          desc: 'يحذف الحزمة فقط بعد اكتمال الفك والتحقق بنجاح — آمن ويبقي التراجع (Rollback) سليماً أثناء التنفيذ.',
        },
        streaming_reclaim: {
          title: 'الفك والحذف المتوازي التدريجي (NTFS Sparse)',
          desc: 'يحرر المساحة تدريجياً أثناء الفك بتفريغ الكتل المستعادة لتقليل ذروة المساحة المطلوبة.',
        },
      },
      streamingDisabledBadge: 'غير متاح لهذه الحزمة',
      streamingDisabledFallback: 'غير متاح: إما أن القرص لا يدعم NTFS Sparse أو أن الحزمة تعمل كملف .exe ذاتي التنفيذ قيد التشغيل.',
      streamingWarningTitle: 'تحذير حرج: وضع تدميري للملف الأصلي',
      streamingWarningDesc: 'في هذا الوضع سيتم مسح كتل الحزمة الأصلية أثناء الفك. أي انقطاع للتيار أو خطأ غير متوقع سيتلف الأرشيف الأصلي ويُعطّل ميزة التراجع التلقائي (Rollback)!',
      streamingConfirmLabel: 'أفهم وأوافق على أن أي خطأ أو انقطاع كهرباء سيدمّر ملف الحزمة الأصلي ويعطّل Rollback.',
      streamingPeakLabel: 'ذروة المساحة المطلوبة',
      streamingSavedLabel: 'المساحة الموفّرة',
      storeAppsTitle: 'تطبيقات Microsoft Store داخل الحزمة',
      storeAppsDesc: 'تطبيقات المتجر تُثبَّت بأمان عبر winget ثم يستعيد CloneBox بياناتك وإعداداتك تلقائياً دون لمس ملفات WindowsApps المحمية.',
      storeAppInstalledBadge: 'مثبّت بالفعل — سيتم استعادة البيانات والإعدادات فقط',
      storeAppInstalledRunningNote: 'التطبيق يعمل حالياً وسيُطلب إغلاقه قبل استعادة البيانات.',
      storeAppMissingBadge: 'غير مثبّت على هذا الجهاز',
      storeAppInstallBtn: 'تثبيت تلقائي الآن (winget)',
      storeAppInstallingBtn: 'جاري التثبيت...',
      storeAppCopyCmdBtn: 'نسخ الأمر',
      storeAppCopied: 'تم النسخ ✓',
      storeAppRescanBtn: 'إعادة الفحص',
      storeAppInstallSuccess: 'تم التثبيت بنجاح — جاري إعادة الفحص تلقائياً...',
      storeAppInstallFailed: 'تعذر إكمال التثبيت عبر winget',
    },
    step4: {
      title: 'تنفيذ الاستعادة وفحص الجاهزية',
      runningTitle: 'جاري تنفيذ الاستعادة...',
      safeCancel: 'إلغاء آمن',
      cancelling: 'جاري الإلغاء الآمن والتراجع...',
      stageLabel: 'المرحلة الحالية',
      blockLabel: 'الكتلة',
      itemLabel: 'العنصر',
      speedLabel: 'السرعة',
      etaLabel: 'الوقت المتبقي',
      elapsedLabel: 'المنقضي',
      completedSuccess: 'تمت الاستعادة بنجاح',
      completedFailed: 'تعذّر إكمال الاستعادة',
      rollbackTitle: 'تم تفعيل التراجع التلقائي (Rollback)',
      rollbackDesc: 'أعاد CloneBox النظام لحالته السابقة بأمان لحماية ملفاتك من التلف.',
      filesRestored: 'ملفات مستعادة',
      registryRestored: 'مفاتيح ريجستري',
      envUpdated: 'متغيرات بيئة',
      junctionsCreated: 'روابط ربط (Junctions)',
      duration: 'المدة الزمنية',
      closeInstaller: 'إغلاق المثبّت',
      healthTitle: 'فحص الجاهزية بعد الاستعادة (Post-Restore Health Check)',
      healthSubtitle: 'تحقق من أن الأدوات والأوامر تعمل بشكل سليم بعد الاستعادة أو إعادة التوجيه.',
      runChecksBtn: 'تشغيل فحص الجاهزية',
      customCmdLabel: 'تشغيل أمر فحص سريع مخصص',
      customCmdPlaceholder: 'مثال: flutter --version أو node -v',
      runCustomBtn: 'تنفيذ الأمر',
      passed: 'ناجح',
      failed: 'فشل',
      noHealthChecks: 'اضغط "تشغيل فحص الجاهزية" أو اختر أمراً سريعاً لاختبار البيئة.',
      restoreAnother: 'استعادة حزمة أخرى',
      goToVault: 'فتح خزنة الحزم',
      archiveDeletedBadge: 'تم حذف ملف الحزمة تلقائياً بعد النجاح',
      reclaimedSpaceLabel: 'المساحة المستردة',
      envSnapshotLabel: 'لقطة ENV المحفوظة',
      restorePointLabel: 'نقطة استعادة ويندوز',
      smokeTestsTitle: 'اختبارات التشغيل الحقيقية (Real Smoke Tests)',
      smokeTestsSubtitle: 'تحقق فعلي من عمل الأدوات والروابط وعقود النظام بعد الاستعادة.',
      autoRepairBtn: 'إصلاح تلقائي لعقود النظام',
      autoRepairingBtn: 'جاري الإصلاح...',
      autoRepairDone: 'تم تطبيق إصلاح عقود النظام',
      repairableBadge: 'قابل للإصلاح',
      browserVerificationTitle: 'التحقق من حسابات وبيانات المتصفحات',
      browserVerificationSubtitle: 'حالة الجلسات والمفضلة والإضافات وكلمات المرور لكل بروفايل مستعاد.',
      browserStatus: {
        portable_ready: 'الحسابات والجلسات جاهزة 100%',
        same_machine_ready: 'جاهز على نفس الجهاز',
        relogin_required: 'البروفايل مستعاد — يلزم تسجيل الدخول',
        missing_profile: 'البروفايل غير مكتمل',
      },
      browserItems: {
        bookmarks: 'المفضلة',
        extensions: 'الإضافات',
        history: 'السجل',
        cookies: 'الكوكيز',
        logins: 'كلمات المرور',
      },
      browserOpenAction: 'فتح صفحة الإعدادات',
      browserCopyAction: 'نسخ الرابط',
      browserCopied: 'تم النسخ',
    },
  },
  en: {
    steps: [
      { id: 1, title: 'Package Preview & Restore Mode', short: 'Preview & Mode' },
      { id: 2, title: 'Heavy Path & ENV Routing', short: 'Heavy Paths' },
      { id: 3, title: 'Compatibility & Conflict Preflight', short: 'Preflight Guard' },
      { id: 4, title: 'Execution, Rollback & Health Check', short: 'Execute & Verify' },
    ],
    picker: {
      title: 'Select a .clonebox or .exe Package to Restore',
      subtitle: 'Drag & drop a .clonebox archive or CloneBox .exe installer here, browse from disk, or paste its path.',
      dropActive: 'Drop the .clonebox / .exe package here to inspect',
      browseBtn: 'Browse .clonebox File',
      loadBtn: 'Inspect Package',
      pathPlaceholder: 'e.g. D:\\CloneBoxVault\\flutter-dev-stack.clonebox',
      changePackage: 'Change Package',
      inspecting: 'Inspecting package index...',
      vaultShortcut: 'Or pick from Box Vault',
      encryptedBadge: 'AES-256 Encrypted',
      plainBadge: 'Unencrypted',
      handoffLoaded: 'Target package loaded automatically',
    },
    oversizeSfx: {
      badge: 'Oversize .exe (> 3.8 GB)',
      title: 'Notice: .exe Exceeds Windows 4 GB PE Limit',
      desc: 'Windows cannot launch .exe files over 4 GiB directly ("This app can\'t run on your PC"). CloneBox reads your bundle directly from inside it with zero data loss, and you can rescue it in one click into an icon-branded installer folder.',
      convertBtn: 'Convert to Safe Installer Folder',
      convertingBtn: 'Converting...',
      convertedTitle: 'Safe Installer Folder Created',
      openFolderBtn: 'Open Result Folder',
    },
    passwordModal: {
      title: 'Encrypted Package',
      description: 'This .clonebox bundle is password-protected. Enter the password to unlock its manifest and layers.',
      label: 'Package Password',
      placeholder: 'Enter decryption password...',
      unlock: 'Unlock Package',
      wrongPassword: 'Incorrect password or failed to decrypt package. Please try again.',
      required: 'Please enter a password first.',
    },
    step1: {
      manifestTitle: 'Package Manifest & Source Info',
      machine: 'Source Machine',
      arch: 'OS Arch',
      createdAt: 'Created At',
      formatVersion: 'Format',
      fileSize: 'Archive Size',
      totalUncompressed: 'Original Size',
      appsIncluded: 'Bundled Apps',
      layerBreakdown: 'Layer & Block Breakdown',
      compressed: 'Compressed',
      uncompressed: 'Original',
      blocksCount: 'blocks',
      runtimeSnapshot: 'Attached Package Manager Snapshot',
      modeTitle: 'Choose Restore Mode',
      customModeHint: 'Tip: Switch to Custom Unpack anytime to uncheck Cache, Runtime, individual Memory subkeys, or specific apps before restoring.',
      modes: {
        full: {
          title: 'Full Install',
          desc: 'Restore runtimes, user memory, cache, registry keys, environment variables, and shortcuts.',
        },
        custom: {
          title: 'Custom Unpack',
          desc: 'Granularly choose specific apps, runtime/cache layers, and per-app memory subkeys.',
        },
        memory_only: {
          title: 'Memory Only',
          desc: 'Restore user configs, app memory, registry, and ENV without heavy binaries or caches.',
        },
        cache_merge: {
          title: 'Smart Cache Merge',
          desc: 'Intelligently merge portable caches (pub-cache, Gradle, npm, pip) without overwriting apps.',
        },
      },
      customOptionsTitle: 'Custom Unpack Selection',
      selectApps: 'Selected Apps to Restore',
      includeRuntime: 'Include Application Runtimes',
      includeRuntimeDesc: 'Restore executable directories and core application binaries.',
      includeCache: 'Include Heavy Cache Directories',
      includeCacheDesc: 'Restore package & dependency caches to avoid re-downloading.',
      memorySubkeysTitle: 'Per-App Memory Subkeys',
      noMemorySubkeys: 'No granular memory subkeys found for the selected apps.',
      selectAll: 'Select All',
      deselectAll: 'Clear All',
      noAppsSelectedError: 'Please select at least one app to continue.',
      presetFull: 'Full',
      presetMemoryOnly: 'Memory Only',
      presetRuntimeOnly: 'Runtime Only',
      appRuntimeToggle: 'Runtime',
      appCacheToggle: 'Cache',
    },
    step2: {
      title: 'Heavy Directory & Path Relocation Wizard',
      subtitle: 'Redirect heavy directories and install roots to drives with free space while auto-updating ENV.',
      drivesFreeTitle: 'Available Drive Free Space',
      freeLabel: 'free',
      heavyDirsTitle: 'Heavy Directories in Package',
      noHeavyDirs: 'No heavy directories registered in this package.',
      safetyGroups: {
        relocatable: {
          badge: '🟢 Relocatable',
          hint: 'Safely movable to any drive without breaking app functionality.',
        },
        relocatable_with_remap: {
          badge: '🟡 RelocatableWithRemap',
          hint: 'Movable with automatic ENV variable or path remapping.',
        },
        pinned: {
          badge: '🔴 Pinned',
          hint: 'Recommended to keep at its original path to avoid registry/system issues.',
        },
      },
      originalPath: 'Original Path',
      targetPath: 'Target Override Path',
      resetPath: 'Reset',
      installRootsTitle: 'App Install Root Overrides (Optional)',
      installRootPlaceholder: 'Leave empty to restore to original install location...',
      quickRelocateTitle: 'Quick Base Drive / Folder Relocator (Move Off C:)',
      quickRelocateDesc: 'Pick a roomy drive or base folder to redirect Apps, Memory, and Caches together while keeping everything linked.',
      quickRelocatePlaceholder: 'e.g. D:\\CloneBoxApps',
      quickRelocateApply: 'Apply to All',
      quickRelocateReset: 'Reset All',
      memoryDirsTitle: 'Memory & Settings Path Overrides (AppData / Profiles)',
      memoryDirPlaceholder: 'Leave empty to restore to default user profile path...',
      noMemoryDirs: 'No memory subdirectories detected in this package.',
      linkRelocated: 'Auto-Link Relocated Paths (NTFS Junctions)',
      linkRelocatedDesc: 'Creates transparent NTFS junctions from original Windows paths to relocated drives so apps detect moved files.',
      envSynthesized: 'Synthesized',
      envPreviewTitle: 'Live ENV Preview',
      envScope: 'Scope',
      envName: 'Variable',
      envOriginal: 'Original Value',
      envRemapped: 'Remapped Value',
      envUpdated: 'Remapped',
      envUnchanged: 'Unchanged',
      noEnvVars: 'No environment variables recorded in this package.',
      optionsTitle: 'System Integration Options',
      updateEnv: 'Automatically Update Environment Variables',
      updateEnvDesc: 'Updates variables such as PUB_CACHE, ANDROID_HOME, and PATH to match new locations.',
      rebuildShortcuts: 'Rebuild Desktop & Start Menu Shortcuts',
      rebuildShortcutsDesc: 'Re-creates .lnk shortcuts pointing to restored executable targets.',
      mainRuntimePathsTitle: 'Main App Runtime Install Paths',
      mainRuntimePathsDesc: 'Set where each primary app installs right up front, with live free-space feedback for the target drive.',
      runtimeSizeLabel: 'Runtime',
      versionPrefix: 'v',
      deepDetailsTitle: 'Deep & Advanced Details',
      deepDetailsHint: 'Memory AppData paths, heavy/cache folders, ENV preview, and advanced system link switches.',
      deepDetailsShow: 'Show Details',
      deepDetailsHide: 'Hide Details',
      memoryCountUnit: 'memory paths',
      heavyCountUnit: 'heavy dirs',
      envCountUnit: 'ENV vars',
      activeOverridesUnit: 'active overrides',
    },
    step3: {
      title: 'Compatibility & Conflict Preflight Guard',
      subtitle: 'Checks OS architecture, drive space, runtimes, UAC privileges, and locking processes before touching disk.',
      rerunBtn: 'Re-run Preflight',
      runningPreflight: 'Running preflight checks and dry-run conflict analysis...',
      archCheck: 'Architecture Check',
      sourceArch: 'Package Arch',
      targetArch: 'Target OS Arch',
      compatible: 'Compatible',
      incompatible: 'Incompatible',
      uacTitle: 'Administrator Privileges Required (UAC)',
      uacDesc: 'This restore writes to HKLM registry keys or Program Files. Restart as Administrator to prevent access errors.',
      elevateBtn: 'Restart as Administrator',
      drivesTitle: 'Per-Drive Free Space Check',
      required: 'Required',
      available: 'Free',
      sufficient: 'Sufficient',
      insufficient: 'Insufficient Space',
      runtimesTitle: 'Required System Runtimes',
      installed: 'Installed',
      missing: 'Missing',
      lockingTitle: 'Running Process Guard',
      lockingDesc: 'These running processes currently lock target files and may block restoration:',
      killProcessesBtn: 'Safely Close Processes',
      noLocking: 'No running processes are locking the target paths.',
      conflictsTitle: 'Dry-Run Conflict Tree',
      noConflicts: 'No file, registry, or ENV conflicts detected.',
      conflictPolicyTitle: 'Conflict Resolution Policy',
      policies: {
        skip: {
          title: 'Skip Existing',
          desc: 'Preserve existing files/keys on disk and restore only missing items.',
        },
        overwrite_with_backup: {
          title: 'Overwrite with Backup',
          desc: 'Snapshot conflicting targets into a backup before overwriting.',
        },
        merge_newer: {
          title: 'Merge Newer',
          desc: 'Replace targets only when the packaged copy is newer (ideal for caches).',
        },
      },
      warningsTitle: 'Preflight Warnings',
      existingAppsTitle: 'Already Installed or Running Apps Detected',
      existingAppsDesc: 'Some apps in this bundle are already installed or running on this PC. Skip installed apps to avoid overwriting them:',
      alreadyInstalledBadge: 'Already Installed',
      runningNowBadge: 'Currently Running',
      skipExistingBtn: 'Skip Already Installed Apps',
      allAppsSkippedWarning: 'All apps in this bundle are already installed — try Memory Only mode or uncheck Runtime in Custom Unpack.',
      canProceedBadge: 'Ready to Restore',
      blockedBadge: 'Action Required Before Proceed',
      startRestoreBtn: 'Start Restore Execution',
      safetyNetTitle: 'System Safety Net',
      safetyNetDesc: 'Optional safeguards to revert system or environment variable changes later if needed.',
      createRestorePointLabel: 'Create Windows System Restore Point before restoring',
      createRestorePointDesc: 'Recommended — requires Administrator privileges to capture a Windows rollback point.',
      backupEnvLabel: 'Save permanent Environment Variables backup (ENV Snapshot)',
      backupEnvDesc: 'Writes both a JSON snapshot and a ready-to-import .reg file for user & system ENV.',
      archiveCleanupTitle: 'Optional Archive Cleanup (Reclaim Disk Space)',
      archiveCleanupDesc: 'Choose what happens to the source package during or after restoration when disk space is tight.',
      archiveCleanupModes: {
        keep: {
          title: 'Keep Package Archive (Default)',
          desc: 'Safest option — leaves the original archive untouched for future re-use or rollback.',
        },
        delete_after_success: {
          title: 'Delete Automatically After Success & Verification',
          desc: 'Deletes the package only after extraction and checks succeed — safe and keeps Rollback intact during restore.',
        },
        streaming_reclaim: {
          title: 'Streaming Reclaim While Extracting (NTFS Sparse)',
          desc: 'Gradually punches holes in the archive as blocks extract to reduce peak free-space requirements.',
        },
      },
      streamingDisabledBadge: 'Unavailable for this archive',
      streamingDisabledFallback: 'Disabled: either the target filesystem lacks NTFS Sparse support or a self-executing .exe SFX is currently running.',
      streamingWarningTitle: 'Critical Warning: Destructive Streaming Mode',
      streamingWarningDesc: 'This mode wipes extracted archive blocks in-place while restoring. Any power loss or error will destroy the original archive and disable automatic Rollback!',
      streamingConfirmLabel: 'I understand that a power loss or error will permanently destroy the original archive and disable Rollback.',
      streamingPeakLabel: 'Peak space required',
      streamingSavedLabel: 'Estimated savings',
      storeAppsTitle: 'Microsoft Store Apps in This Bundle',
      storeAppsDesc: 'Store apps install safely via winget, then CloneBox restores your user data & settings automatically without touching protected WindowsApps binaries.',
      storeAppInstalledBadge: 'Already installed — only data & settings will be restored',
      storeAppInstalledRunningNote: 'App is currently running and will be closed before restoring data.',
      storeAppMissingBadge: 'Not installed on this PC',
      storeAppInstallBtn: 'Auto-Install Now (winget)',
      storeAppInstallingBtn: 'Installing...',
      storeAppCopyCmdBtn: 'Copy Command',
      storeAppCopied: 'Copied ✓',
      storeAppRescanBtn: 'Re-scan',
      storeAppInstallSuccess: 'Installed cleanly — re-running preflight...',
      storeAppInstallFailed: 'Failed to install via winget',
    },
    step4: {
      title: 'Restore Execution & Post-Restore Health Check',
      runningTitle: 'Restoring package...',
      safeCancel: 'Safe Cancel',
      cancelling: 'Safely cancelling & rolling back...',
      stageLabel: 'Stage',
      blockLabel: 'Block',
      itemLabel: 'Item',
      speedLabel: 'Speed',
      etaLabel: 'ETA',
      elapsedLabel: 'Elapsed',
      completedSuccess: 'Restore Completed Successfully',
      completedFailed: 'Restore Did Not Complete',
      rollbackTitle: 'Automatic Rollback Triggered',
      rollbackDesc: 'CloneBox safely reverted changes to protect your system state.',
      filesRestored: 'Files Restored',
      registryRestored: 'Registry Keys',
      envUpdated: 'ENV Updated',
      junctionsCreated: 'NTFS Links',
      duration: 'Duration',
      closeInstaller: 'Close Installer',
      healthTitle: 'Post-Restore Health Check',
      healthSubtitle: 'Verify that restored tools and remapped paths respond cleanly.',
      runChecksBtn: 'Run Stack Health Checks',
      customCmdLabel: 'Run Custom Quick Verification Command',
      customCmdPlaceholder: 'e.g. flutter --version or node -v',
      runCustomBtn: 'Run Command',
      passed: 'Passed',
      failed: 'Failed',
      noHealthChecks: 'Click "Run Stack Health Checks" or execute a quick command below.',
      restoreAnother: 'Restore Another Package',
      goToVault: 'Open Box Vault',
      archiveDeletedBadge: 'Source archive deleted automatically after success',
      reclaimedSpaceLabel: 'Reclaimed space',
      envSnapshotLabel: 'ENV Snapshot saved',
      restorePointLabel: 'Windows Restore Point',
      smokeTestsTitle: 'Real Smoke Tests',
      smokeTestsSubtitle: 'Live checks verifying restored compilers, CLIs, and OS contracts.',
      autoRepairBtn: 'Auto-Repair OS Contracts',
      autoRepairingBtn: 'Repairing...',
      autoRepairDone: 'OS contracts repair completed',
      repairableBadge: 'Repairable',
      browserVerificationTitle: 'Browser Accounts & Profile Verification',
      browserVerificationSubtitle: 'Session, bookmark, extension, cookie, and login status for each restored browser profile.',
      browserStatus: {
        portable_ready: 'Accounts & Sessions 100% Ready',
        same_machine_ready: 'Ready on Same Machine',
        relogin_required: 'Profile Restored — Sign-In Required',
        missing_profile: 'Incomplete Profile',
      },
      browserItems: {
        bookmarks: 'Bookmarks',
        extensions: 'Extensions',
        history: 'History',
        cookies: 'Cookies',
        logins: 'Logins',
      },
      browserOpenAction: 'Open Settings',
      browserCopyAction: 'Copy Link',
      browserCopied: 'Copied',
    },
  },
} as const;
