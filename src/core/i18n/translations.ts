import type { SupportedLanguage } from '@/core/store/useUIStore';

export const translations = {
  ar: {
    brandName: 'CloneBox',
    brandTagline: 'استنساخ وتغليف واستعادة البرامج وبيئات التطوير',
    nav: {
      explorer: 'المستكشف',
      pack: 'معالج التغليف',
      restore: 'الاستعادة والتثبيت',
      vault: 'خزنة الحزم',
      mover: 'ناقل الأقراص والسجلات',
      settings: 'الإعدادات',
    },
    topbar: {
      adminBadge: 'صلاحيات المسؤول',
      standardBadge: 'مستخدم قياسي',
      elevateAction: 'تشغيل كمسؤول',
      lightMode: 'الوضع الفاتح',
      darkMode: 'الوضع الداكن',
      switchToEn: 'English',
      switchToAr: 'العربية',
      runningJob: 'عملية جارية',
      cancelJob: 'إلغاء',
      collapseSidebar: 'طي القائمة',
      expandSidebar: 'توسيع القائمة',
      guide: 'الدليل والجولة',
    },
    common: {
      loading: 'جاري التحميل...',
      save: 'حفظ',
      cancel: 'إلغاء',
      confirm: 'تأكيد',
      close: 'إغلاق',
      browse: 'استعراض',
      refresh: 'تحديث',
      search: 'بحث...',
      noData: 'لا توجد بيانات متاحة حالياً',
      back: 'رجوع',
      next: 'التالي',
      done: 'تم',
      error: 'حدث خطأ',
      success: 'تم بنجاح',
    },
    pages: {
      explorer: {
        title: 'مستكشف البرامج وبيئات التطوير',
        subtitle: 'اكتشف البرامج المثبتة وبيئات التطوير (Flutter، Node.js، Python، Rust) وحلّل بصمتها الكاملة.',
      },
      pack: {
        title: 'معالج التغليف الطبقي',
        subtitle: 'غلّف البرامج المختارة إلى حزمة .clonebox مفهرسة أو مثبّت ذاتي .exe مع تحكم كامل بالطبقات.',
      },
      restore: {
        title: 'معالج الاستعادة والتثبيت',
        subtitle: 'افحص حزم .clonebox، عدّل مسارات المجلدات الثقيلة، ونفّذ الاستعادة أو دمج الكاش بأمان.',
      },
      vault: {
        title: 'خزنة الحزم المحلية',
        subtitle: 'إدارة جميع حزم .clonebox المحفوظة محلياً وفحص بصمات BLAKE3 وتشغيل الاستعادة الفورية.',
      },
      mover: {
        title: 'ناقل الأقراص وسجل العمليات',
        subtitle: 'انقل البرامج ومجلدات الكاش بين الأقراص المحلية مع تحديث الريجستري أو Junction، وراجع سجل العمليات.',
      },
      settings: {
        title: 'إعدادات النظام والمظهر',
        subtitle: 'تخصيص الألوان والخطوط، مسارات الخزنة، ضغط Zstd، ارتباط الملفات .clonebox، وصلاحيات UAC.',
      },
    },
  },
  en: {
    brandName: 'CloneBox',
    brandTagline: 'App & Dev Stack Cloning, Packaging & Restoration',
    nav: {
      explorer: 'Explorer',
      pack: 'Pack Wizard',
      restore: 'Restore Wizard',
      vault: 'Box Vault',
      mover: 'Mover & Logs',
      settings: 'Settings',
    },
    topbar: {
      adminBadge: 'Administrator',
      standardBadge: 'Standard User',
      elevateAction: 'Run as Admin',
      lightMode: 'Light Mode',
      darkMode: 'Dark Mode',
      switchToEn: 'English',
      switchToAr: 'العربية',
      runningJob: 'Active Job',
      cancelJob: 'Cancel',
      collapseSidebar: 'Collapse Sidebar',
      expandSidebar: 'Expand Sidebar',
      guide: 'Guide & Tour',
    },
    common: {
      loading: 'Loading...',
      save: 'Save',
      cancel: 'Cancel',
      confirm: 'Confirm',
      close: 'Close',
      browse: 'Browse',
      refresh: 'Refresh',
      search: 'Search...',
      noData: 'No data available yet',
      back: 'Back',
      next: 'Next',
      done: 'Done',
      error: 'Error',
      success: 'Success',
    },
    pages: {
      explorer: {
        title: 'Apps & Dev Stacks Explorer',
        subtitle: 'Discover installed Windows apps and dev stacks (Flutter, Node.js, Python, Rust) and inspect their full footprint.',
      },
      pack: {
        title: 'Modular Pack Wizard',
        subtitle: 'Bundle selected apps into an indexed .clonebox package or self-extracting .exe with full layer control.',
      },
      restore: {
        title: 'Restore & Next-Next Wizard',
        subtitle: 'Inspect .clonebox bundles, remap heavy directories, and safely restore layers or merge cache.',
      },
      vault: {
        title: 'Local Box Vault',
        subtitle: 'Browse stored .clonebox packages, verify BLAKE3 integrity, and launch instant restores.',
      },
      mover: {
        title: 'Drive Mover & Activity Logs',
        subtitle: 'Move apps and heavy caches across local drives with Registry/ENV remap or NTFS Junctions, and review logs.',
      },
      settings: {
        title: 'System & Appearance Settings',
        subtitle: 'Customize themes, fonts, vault directories, Zstd compression, .clonebox file association, and UAC.',
      },
    },
  },
} as const;

export type TranslationDict = (typeof translations)['ar'];

export function getTranslations(lang: SupportedLanguage) {
  return translations[lang] ?? translations.ar;
}
