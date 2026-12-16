import type { SupportedLanguage } from '@/core/store/useUIStore';

export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return '0 B';
  const units = ['B', 'KB', 'MB', 'GB', 'TB'];
  const exp = Math.min(Math.floor(Math.log(bytes) / Math.log(1024)), units.length - 1);
  const val = bytes / Math.pow(1024, exp);
  return `${val >= 100 || exp === 0 ? Math.round(val) : val.toFixed(val >= 10 ? 1 : 2)} ${units[exp]}`;
}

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

export const vaultTexts = {
  ar: {
    vaultDirLabel: 'مجلد الخزنة الرئيسي',
    extraDirsSuffix: 'مجلدات إضافية',
    openVaultFolder: 'فتح مجلد الخزنة',
    packNewBtn: 'تغليف حزمة جديدة',
    stats: {
      totalPackages: 'إجمالي الحزم',
      totalStorage: 'الحجم الإجمالي',
      encryptedCount: 'حزم مشفّرة',
      multiAppCount: 'حزم متعددة البرامج',
    },
    searchPlaceholder: 'ابحث باسم الحزمة، الملف، أو البرنامج...',
    filters: {
      all: 'الكل',
      encrypted: 'مشفّرة',
      multi_app: 'متعددة البرامج',
    },
    empty: {
      title: 'لا توجد حزم .clonebox في الخزنة',
      desc: 'ابدأ بتغليف برامجك أو بيئات التطوير من معالج التغليف أو راجع مسار الخزنة في الإعدادات.',
      filteredTitle: 'لا توجد نتائج مطابقة للبحث أو الفلتر',
      filteredDesc: 'جرّب تعديل كلمات البحث أو إزالة الفلتر المحدد.',
    },
    card: {
      encrypted: 'مشفّرة',
      plain: 'عادية',
      sfxReady: 'يتوفر SFX .exe',
      standaloneSfx: 'SFX .exe مستقل',
      apps: 'برامج',
      layers: 'طبقات',
      actions: {
        inspect: 'فحص المحتوى',
        restore: 'استعادة',
        cacheMerge: 'دمج الكاش',
        verify: 'فحص BLAKE3',
        exportSfx: 'تصدير .exe ذاتي',
        openExplorer: 'فتح في المستكشف',
        delete: 'حذف',
      },
    },
    passwordModal: {
      title: 'أدخل كلمة مرور الحزمة',
      description: 'هذه الحزمة مشفّرة. أدخل كلمة المرور للمتابعة.',
      label: 'كلمة المرور',
      placeholder: 'كلمة مرور فك التشفير...',
      submit: 'متابعة',
      wrongPassword: 'كلمة المرور غير صحيحة أو تعذر فك التشفير.',
      required: 'يرجى إدخال كلمة المرور.',
    },
    inspectModal: {
      title: 'مفتّش الحزمة الطبقي',
      machine: 'الجهاز المصدر',
      arch: 'المعمارية',
      createdAt: 'تاريخ الإنشاء',
      fileSize: 'حجم الملف',
      apps: 'البرامج المضمّنة',
      blocksTitle: 'كتل الطبقات داخل الحزمة',
      layer: 'الطبقة',
      blockKey: 'المعرف / الكتلة',
      compressed: 'المضغوط',
      uncompressed: 'الأصلي',
      ratio: 'النسبة',
      blake3: 'بصمة BLAKE3',
      noBlocks: 'لا توجد كتل مفهرسة لعرضها.',
    },
    verifyModal: {
      title: 'تقرير فحص السلامة BLAKE3',
      validBadge: 'الحزمة سليمة 100%',
      invalidBadge: 'تم رصد تلف أو عدم تطابق',
      checkedBlocks: 'الكتل المفحوصة',
      failedCount: 'الكتل التالفة',
      duration: 'مدة الفحص',
      allPassedMsg: 'تطابقت بصمات BLAKE3 لجميع الكتل المفحوصة دون أي أخطاء أو تلف.',
      failedBlocksTitle: 'تفاصيل الكتل المخفقة',
      expected: 'المتوقع',
      actual: 'الفعلي',
      passedLabel: 'سليم',
      failedLabel: 'فشل',
    },
    deleteModal: {
      title: 'تأكيد حذف الحزمة',
      description: 'سيتم حذف ملف .clonebox نهائياً من القرص ولا يمكن التراجع عن هذه العملية.',
      confirmBtn: 'حذف نهائي',
      deletedToast: 'تم حذف الحزمة بنجاح',
    },
    sfx: {
      exportingTitle: 'جاري تصدير المثبّت الذاتي .exe...',
      exportedToast: 'تم تصدير المثبّت الذاتي .exe بنجاح',
    },
  },
  en: {
    vaultDirLabel: 'Primary Vault Directory',
    extraDirsSuffix: 'extra directories',
    openVaultFolder: 'Open Vault Folder',
    packNewBtn: 'Pack New Bundle',
    stats: {
      totalPackages: 'Total Packages',
      totalStorage: 'Total Storage',
      encryptedCount: 'Encrypted',
      multiAppCount: 'Multi-App Bundles',
    },
    searchPlaceholder: 'Search by package name, file name, or app...',
    filters: {
      all: 'All',
      encrypted: 'Encrypted',
      multi_app: 'Multi-App Bundle',
    },
    empty: {
      title: 'No .clonebox Packages Found',
      desc: 'Pack your first app or dev stack from the Pack Wizard, or check your vault directories in Settings.',
      filteredTitle: 'No Matching Packages',
      filteredDesc: 'Try adjusting your search query or switching the active filter.',
    },
    card: {
      encrypted: 'Encrypted',
      plain: 'Standard',
      sfxReady: 'SFX .exe Ready',
      standaloneSfx: 'Standalone .exe',
      apps: 'apps',
      layers: 'layers',
      actions: {
        inspect: 'Inspect',
        restore: 'Restore',
        cacheMerge: 'Cache Merge',
        verify: 'Verify BLAKE3',
        exportSfx: 'Export Self-Extracting .exe',
        openExplorer: 'Open in Explorer',
        delete: 'Delete',
      },
    },
    passwordModal: {
      title: 'Enter Package Password',
      description: 'This package is encrypted. Provide its password to continue.',
      label: 'Password',
      placeholder: 'Enter decryption password...',
      submit: 'Continue',
      wrongPassword: 'Incorrect password or failed to decrypt.',
      required: 'Please enter a password.',
    },
    inspectModal: {
      title: 'Package Layer Inspector',
      machine: 'Source Machine',
      arch: 'OS Arch',
      createdAt: 'Created At',
      fileSize: 'File Size',
      apps: 'Bundled Apps',
      blocksTitle: 'Indexed Layer Blocks',
      layer: 'Layer',
      blockKey: 'Block Key',
      compressed: 'Compressed',
      uncompressed: 'Original',
      ratio: 'Ratio',
      blake3: 'BLAKE3 Hash',
      noBlocks: 'No indexed blocks to display.',
    },
    verifyModal: {
      title: 'BLAKE3 Integrity Verification Report',
      validBadge: 'Integrity Verified (100% Valid)',
      invalidBadge: 'Integrity Check Failed',
      checkedBlocks: 'Checked Blocks',
      failedCount: 'Failed Blocks',
      duration: 'Duration',
      allPassedMsg: 'All inspected blocks matched their BLAKE3 checksums with zero corruption.',
      failedBlocksTitle: 'Failed Block Details',
      expected: 'Expected',
      actual: 'Actual',
      passedLabel: 'Valid',
      failedLabel: 'Failed',
    },
    deleteModal: {
      title: 'Confirm Package Deletion',
      description: 'This .clonebox file will be permanently removed from disk. This action cannot be undone.',
      confirmBtn: 'Delete Permanently',
      deletedToast: 'Package deleted successfully',
    },
    sfx: {
      exportingTitle: 'Exporting self-extracting .exe...',
      exportedToast: 'Self-extracting .exe exported successfully',
    },
  },
} as const;
