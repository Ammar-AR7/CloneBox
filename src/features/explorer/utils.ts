import type { QueryClient } from '@tanstack/react-query';
import type { SupportedLanguage } from '@/core/store/useUIStore';
import { cloneboxApi } from '@/core/ipc/cloneboxApi';
import type {
  ConfidenceLevel,
  InstalledApp,
  PortabilityAssessment,
  RelocationSafety,
  SmartAppGroup,
} from '@/types/clonebox';

export const INSTALLED_APPS_QUERY_KEY = ['explorer', 'installed-apps'] as const;
export const DEV_STACKS_QUERY_KEY = ['explorer', 'dev-stacks'] as const;
export const CATALOG_META_QUERY_KEY = ['explorer', 'catalog-meta'] as const;
export const CATALOG_STALE_TIME_MS = 5 * 60 * 1000;

export async function fetchInstalledAppsCatalog(
  queryClient: QueryClient,
  forceRefresh = false
): Promise<InstalledApp[]> {
  if (typeof cloneboxApi.scanInstalledAppsWithOptions === 'function') {
    const res = await cloneboxApi.scanInstalledAppsWithOptions({ forceRefresh });
    if (res && Array.isArray(res.apps)) {
      queryClient.setQueryData(CATALOG_META_QUERY_KEY, res.meta);
      return res.apps;
    }
  }
  return (await cloneboxApi.scanInstalledApps()) ?? [];
}

export async function refreshInstalledAppsCatalog(
  queryClient: QueryClient
): Promise<InstalledApp[]> {
  const apps = await fetchInstalledAppsCatalog(queryClient, true);
  queryClient.setQueryData(INSTALLED_APPS_QUERY_KEY, apps);
  return apps;
}

export function getConfidenceMeta(
  confidence: ConfidenceLevel | undefined,
  lang: SupportedLanguage
): {
  label: string;
  variant: 'success' | 'primary' | 'warning';
} | null {
  if (!confidence) return null;
  const isAr = lang === 'ar';
  if (confidence === 'confirmed') {
    return { label: isAr ? 'مؤكد' : 'Confirmed', variant: 'success' };
  }
  if (confidence === 'probable') {
    return { label: isAr ? 'مرجّح' : 'Probable', variant: 'primary' };
  }
  return { label: isAr ? 'محتمل' : 'Possible', variant: 'warning' };
}

export function getPortabilityFlags(
  portability: PortabilityAssessment | undefined,
  lang: SupportedLanguage
): Array<{ key: string; label: string; variant: 'warning' | 'danger' | 'primary' }> {
  if (!portability) return [];
  const isAr = lang === 'ar';
  const list: Array<{ key: string; label: string; variant: 'warning' | 'danger' | 'primary' }> = [];
  if (portability.hasDpapi) {
    list.push({
      key: 'dpapi',
      label: isAr ? 'تشفير DPAPI مرتبط بالجهاز' : 'DPAPI Machine-Bound',
      variant: 'warning',
    });
  }
  if (portability.hasServices) {
    list.push({
      key: 'services',
      label: isAr ? 'خدمات ويندوز (Services)' : 'Windows Services',
      variant: 'warning',
    });
  }
  if (portability.hasCom) {
    list.push({
      key: 'com',
      label: isAr ? 'مكونات COM / CLSID' : 'COM / CLSID',
      variant: 'primary',
    });
  }
  if (portability.isUwp) {
    list.push({
      key: 'uwp',
      label: isAr ? 'تطبيق متجر UWP' : 'UWP / Store App',
      variant: 'danger',
    });
  }
  if (portability.hasDrivers) {
    list.push({
      key: 'drivers',
      label: isAr ? 'تعريفات نواة / Anti-Cheat' : 'Kernel Driver / Anti-Cheat',
      variant: 'danger',
    });
  }
  if (portability.isMsiBound) {
    list.push({
      key: 'msi_bound',
      label: isAr ? 'مرتبط بـ MSI / المثبّت' : 'MSI / Installer-Bound',
      variant: 'danger',
    });
  }
  if (portability.requiresAdmin) {
    list.push({
      key: 'admin',
      label: isAr ? 'يتطلب صلاحيات مسؤول' : 'Admin Privileges',
      variant: 'warning',
    });
  }
  return list;
}

export function getPortabilityTierMeta(
  portability: PortabilityAssessment | undefined,
  lang: SupportedLanguage
): {
  tier: 'portable' | 'relocatable_remap' | 'system_bound';
  label: string;
  variant: 'success' | 'warning' | 'danger';
} | null {
  if (!portability) return null;
  const isAr = lang === 'ar';
  const tier =
    portability.portabilityTier ??
    (portability.isMsiBound || portability.isUwp || portability.hasDrivers || portability.hasServices
      ? 'system_bound'
      : portability.requiresAdmin || portability.hasCom
        ? 'relocatable_remap'
        : 'portable');

  if (tier === 'system_bound') {
    return {
      tier,
      label: isAr ? 'مرتبط بالنظام / المثبّت (تحذير نقل)' : 'System / MSI-Bound',
      variant: 'danger',
    };
  }
  if (tier === 'relocatable_remap') {
    return {
      tier,
      label: isAr ? 'نقل مضمون مع ربط ENV/Junction' : 'Portable with ENV Remap',
      variant: 'warning',
    };
  }
  return {
    tier,
    label: isAr ? 'نقل حر 100%' : '100% Portable',
    variant: 'success',
  };
}

export type SmartFilterKey =
  | 'all'
  | 'running'
  | 'games'
  | 'system'
  | 'dev'
  | 'media_browsers'
  | 'apps'
  | 'large';

export function resolveSmartAppGroup(app: InstalledApp): SmartAppGroup {
  if (app.appGroup) return app.appGroup;
  const hay = `${app.name} ${app.publisher} ${app.installLocation}`.toLowerCase();
  if (
    hay.includes('steam') ||
    hay.includes('epic games') ||
    hay.includes('riot') ||
    hay.includes('ubisoft') ||
    hay.includes('minecraft') ||
    hay.includes('roblox') ||
    hay.includes('valorant') ||
    hay.includes('counter-strike') ||
    hay.includes('\\games\\')
  ) {
    return 'games';
  }
  if (
    hay.includes('visual c++') ||
    hay.includes('.net') ||
    hay.includes('webview2') ||
    hay.includes('directx') ||
    hay.includes('driver') ||
    hay.includes('nvidia') ||
    hay.includes('realtek')
  ) {
    return 'system';
  }
  if (
    app.category === 'dev_stack' ||
    Boolean(app.recipeId) ||
    hay.includes('flutter') ||
    hay.includes('node') ||
    hay.includes('python') ||
    hay.includes('rust') ||
    hay.includes('android studio') ||
    hay.includes('visual studio') ||
    hay.includes('git') ||
    hay.includes('docker')
  ) {
    return 'dev';
  }
  if (
    hay.includes('chrome') ||
    hay.includes('edge') ||
    hay.includes('firefox') ||
    hay.includes('vlc') ||
    hay.includes('obs') ||
    hay.includes('discord') ||
    hay.includes('telegram') ||
    hay.includes('spotify')
  ) {
    return 'media_browsers';
  }
  return 'apps';
}

export function getSmartGroupLabel(group: SmartAppGroup, lang: SupportedLanguage): string {
  const isAr = lang === 'ar';
  switch (group) {
    case 'games':
      return isAr ? 'ألعاب' : 'Games';
    case 'system':
      return isAr ? 'النظام والتعريفات' : 'System';
    case 'dev':
      return isAr ? 'أدوات التطوير' : 'Dev Tools';
    case 'media_browsers':
      return isAr ? 'متصفحات ووسائط' : 'Media & Web';
    default:
      return isAr ? 'برامج عامة' : 'General';
  }
}

export const PACK_HANDOFF_KEY = 'clonebox:pack-handoff';
export const MOVER_HANDOFF_KEY = 'clonebox:mover-handoff';

export interface PackHandoffPayload {
  appIds: string[];
  mode: 'full' | 'memory_only';
}

export interface MoverHandoffPayload {
  appId: string;
  sourcePath: string;
  registryKeys: string[];
  envVarNames: string[];
}

export function writePackHandoff(payload: PackHandoffPayload): void {
  try {
    sessionStorage.setItem(PACK_HANDOFF_KEY, JSON.stringify(payload));
  } catch {
    // Ignore sessionStorage quota/availability errors
  }
}

export function writeMoverHandoff(payload: MoverHandoffPayload): void {
  try {
    sessionStorage.setItem(MOVER_HANDOFF_KEY, JSON.stringify(payload));
  } catch {
    // Ignore sessionStorage quota/availability errors
  }
}

export { formatBytes } from '@/shared/utils/format';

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
  dot: string;
} {
  if (safety === 'relocatable') {
    return {
      label: lang === 'ar' ? '🟢 ينقل لأي قرص بحرية' : '🟢 Safe to Move Anywhere',
      variant: 'success',
      dot: 'bg-emerald-500',
    };
  }
  if (safety === 'relocatable_with_remap') {
    return {
      label: lang === 'ar' ? '🟡 ينقل مع تحديث العنوان تلقائياً' : '🟡 Auto-Updates Paths on Move',
      variant: 'warning',
      dot: 'bg-amber-500',
    };
  }
  return {
    label: lang === 'ar' ? '🔴 يُفضل إبقاؤه في مكانه' : '🔴 Keep in Default Location',
    variant: 'danger',
    dot: 'bg-rose-500',
  };
}

export function getCategoryLabel(category: string, lang: SupportedLanguage): string {
  switch (category) {
    case 'dev_stack':
      return lang === 'ar' ? 'بيئة تطوير' : 'Dev Stack';
    case 'portable':
      return lang === 'ar' ? 'محمول' : 'Portable';
    default:
      return lang === 'ar' ? 'برنامج' : 'Desktop App';
  }
}

export function getExplorerCopy(lang: SupportedLanguage) {
  const isAr = lang === 'ar';
  return {
    tabs: {
      installedApps: isAr ? 'البرامج المثبتة' : 'Installed Apps',
      devStacks: isAr ? 'بيئات التطوير' : 'Dev Stacks',
    },
    smartFilters: {
      all: isAr ? 'الكل' : 'All',
      running: isAr ? 'الشغالة الآن' : 'Running Now',
      games: isAr ? 'الألعاب' : 'Games',
      system: isAr ? 'برامج النظام' : 'System',
      dev: isAr ? 'التطوير والبرمجة' : 'Dev Tools',
      media_browsers: isAr ? 'المتصفحات والوسائط' : 'Media & Web',
      apps: isAr ? 'برامج عامة' : 'General Apps',
      large: isAr ? 'حجم كبير (+500MB)' : 'Large (>500MB)',
    },
    tableRunningBadge: isAr ? 'شغال الآن' : 'Running',
    tableCustomBadge: isAr ? 'مضاف يدوياً' : 'Custom',
    addCustomAppBtn: isAr ? '+ إضافة لعبة أو برنامج من الجهاز' : '+ Add App or Game',
    removeCustomAppTitle: isAr ? 'إزالة من القائمة المضافة يدوياً' : 'Remove custom app',
    toolbar: {
      searchApps: isAr
        ? 'ابحث باسم البرنامج، الناشر، أو المسار...'
        : 'Search by app name, publisher, or path...',
      searchStacks: isAr
        ? 'ابحث في بيئات التطوير والمسارات...'
        : 'Search dev stacks or root paths...',
      allCategories: isAr ? 'كل الفئات' : 'All Categories',
      catApp: isAr ? 'برامج سطح المكتب' : 'Desktop Apps',
      catDevStack: isAr ? 'بيئات تطوير' : 'Dev Stacks',
      catPortable: isAr ? 'برامج محمولة' : 'Portable',
      allStacks: isAr ? 'كل البيئات المدعومة' : 'All Supported Stacks',
      detectedOnly: isAr ? 'المكتشفة على جهازك فقط' : 'Detected on This PC',
      notDetectedOnly: isAr ? 'غير المثبتة حالياً' : 'Not Installed Yet',
      sortNameAsc: isAr ? 'الاسم (أ - ي)' : 'Name (A - Z)',
      sortNameDesc: isAr ? 'الاسم (ي - أ)' : 'Name (Z - A)',
      sortSizeDesc: isAr ? 'الحجم (الأكبر أولاً)' : 'Size (Largest First)',
      sortSizeAsc: isAr ? 'الحجم (الأصغر أولاً)' : 'Size (Smallest First)',
      refresh: isAr ? 'تحديث' : 'Refresh',
      selectAllFiltered: isAr ? 'تحديد الكل' : 'Select All',
      showingCount: (shown: number, total: number) =>
        isAr ? `عرض ${shown} من ${total}` : `Showing ${shown} of ${total}`,
    },
    table: {
      app: isAr ? 'البرنامج' : 'Application',
      meta: isAr ? 'الإصدار والناشر' : 'Version & Publisher',
      size: isAr ? 'الحجم التقديري' : 'Est. Size',
      deps: isAr ? 'الترابطات' : 'Dependencies',
      actions: isAr ? 'إجراءات سريعة' : 'Quick Actions',
      noDeps: isAr ? 'مستقل' : 'Standalone',
      unknownPublisher: isAr ? 'ناشر غير محدد' : 'Unknown Publisher',
    },
    actions: {
      packFull: isAr ? 'تغليف كامل' : 'Full Pack',
      packMemory: isAr ? 'تغليف الذاكرة فقط' : 'Memory Only',
      moveDrive: isAr ? 'نقل لقرص آخر' : 'Move Drive',
      inspectFootprint: isAr ? 'فحص البصمة' : 'Inspect Footprint',
      packStack: isAr ? 'تغليف البيئة' : 'Pack Stack',
      clearSelection: isAr ? 'إلغاء التحديد' : 'Clear',
      bundleSelected: (n: number) =>
        isAr
          ? `تغليف المحدد كـ Bundle متكامل (${n})`
          : `Pack Selected as Bundle (${n})`,
      memorySelected: (n: number) =>
        isAr ? `الذاكرة فقط (${n})` : `Memory Only (${n})`,
    },
    stacks: {
      detected: isAr ? 'مكتشفة' : 'Detected',
      notDetected: isAr ? 'غير مكتشفة' : 'Not Detected',
      rootPath: isAr ? 'المسار الرئيسي' : 'Root Path',
      heavyDirs: isAr ? 'المجلدات الثقيلة والكاش' : 'Heavy Directories & Cache',
      envVars: isAr ? 'متغيرات البيئة (ENV)' : 'Environment Variables',
      linkedStacks: isAr ? 'بيئات مرتبطة' : 'Linked Stacks',
      noHeavyDirs: isAr ? 'لا توجد مجلدات ثقيلة مسجلة' : 'No heavy directories registered',
      noEnvVars: isAr ? 'لا توجد متغيرات بيئة مرتبطة' : 'No linked ENV variables',
    },
    inspector: {
      title: isAr ? 'فحص البصمة العميقة' : 'Deep Footprint Inspector',
      subtitle: isAr
        ? 'تحليل شامل لمسارات التثبيت، الذاكرة، الكاش، الريجستري، الاختصارات، ومتغيرات البيئة'
        : 'Full breakdown of install location, memory layers, caches, registry keys, shortcuts, and ENV vars',
      loading: isAr ? 'جاري فحص البصمة العميقة...' : 'Inspecting deep footprint...',
      errorTitle: isAr ? 'تعذر فحص البصمة' : 'Failed to inspect footprint',
      retry: isAr ? 'إعادة الفحص' : 'Retry',
      totalSize: isAr ? 'إجمالي البصمة' : 'Total Footprint',
      runtimeSize: isAr ? 'حجم البرنامج الأساسي' : 'Runtime Size',
      installLocation: isAr ? 'مسار التثبيت (InstallLocation)' : 'Install Location',
      notAvailable: isAr ? 'غير متوفر' : 'Not available',
      memorySection: isAr ? 'طبقات الذاكرة والإعدادات' : 'Memory & Settings Layers',
      cacheSection: isAr ? 'مجلدات الكاش وسلامة النقل' : 'Cache Folders & Relocation Safety',
      registrySection: isAr ? 'مفاتيح الريجستري' : 'Registry Keys',
      shortcutsSection: isAr ? 'الاختصارات (Shortcuts)' : 'Shortcuts',
      envSection: isAr ? 'متغيرات البيئة (ENV Vars)' : 'Environment Variables',
      depsSection: isAr ? 'المكونات والترابطات المكتشفة' : 'Detected Dependencies',
      defaultSelected: isAr ? 'محدد افتراضياً' : 'Default',
      valuesCount: (n: number) => (isAr ? `${n} قيمة` : `${n} values`),
      desktop: isAr ? 'سطح المكتب' : 'Desktop',
      startMenu: isAr ? 'قائمة ابدأ' : 'Start Menu',
      emptySection: isAr ? 'لا توجد عناصر مسجلة في هذا القسم' : 'No items found in this section',
      portabilitySection: isAr ? 'تقييم القابلية للنقل والتوافق' : 'Portability Health & Warnings',
      refreshFootprint: isAr ? 'إعادة فحص البصمة' : 'Rescan Footprint',
    },
    states: {
      scanningApps: isAr ? 'جاري مسح البرامج المثبتة...' : 'Scanning installed applications...',
      scanningStacks: isAr ? 'جاري اكتشاف بيئات التطوير...' : 'Scanning dev stacks...',
      scanFailed: isAr ? 'تعذر إتمام الفحص' : 'Scan failed',
      retry: isAr ? 'إعادة المحاولة' : 'Retry',
      emptyAppsTitle: isAr ? 'لا توجد برامج مطابقة' : 'No matching apps found',
      emptyAppsDesc: isAr
        ? 'جرّب تعديل كلمة البحث أو الفئة، أو اضغط تحديث لإعادة فحص النظام.'
        : 'Try adjusting your search query or category filter, or refresh the system scan.',
      emptyStacksTitle: isAr ? 'لا توجد بيئات تطوير مطابقة' : 'No matching dev stacks',
      emptyStacksDesc: isAr
        ? 'تأكد من عدم تصفية جميع البيئات أو اضغط تحديث لإعادة المسح.'
        : 'Try clearing the detection filter or click refresh to rescan.',
      desktopNotice: isAr
        ? 'ملاحظة: الفحص الفعلي يتطلب تشغيل CloneBox داخل بيئة سطح المكتب (Tauri).'
        : 'Note: Live system scanning requires running CloneBox in the Tauri desktop runtime.',
    },
  };
}
