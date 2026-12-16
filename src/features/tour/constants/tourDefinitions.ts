import type { TourDefinition, TourMode, TourStep } from '../types';

const FULL_STEPS: TourStep[] = [
  {
    id: 'sidebar-nav',
    route: '/',
    targetSelector: '[data-tour="sidebar-nav"]',
    placement: 'auto',
    highlightPadding: 6,
    chapterTitleAr: 'التنقل السريع',
    chapterTitleEn: 'Navigation',
    titleAr: 'القائمة الجانبية الثابتة — مركز التحكم في CloneBox',
    titleEn: 'Fixed Sidebar — Your CloneBox Control Hub',
    descriptionAr:
      'من هنا تتنقل فوراً بين الشاشات الست: المستكشف، معالج التغليف، الاستعادة، خزنة الحزم، ناقل الأقراص، والإعدادات. القائمة ثابتة دائماً بينما التمرير يتم داخل المحتوى فقط.',
    descriptionEn:
      'Switch instantly across all 6 screens: Explorer, Pack Wizard, Restore, Box Vault, Drive Mover, and Settings. The sidebar stays anchored while page content scrolls.',
    tipAr: 'يمكنك طي القائمة الجانبية لتوسيع مساحة الجدول على الشاشات الصغيرة.',
    tipEn: 'Collapse the sidebar anytime to expand table width on smaller windows.',
  },
  {
    id: 'explorer-filters',
    route: '/',
    targetSelector: '[data-tour="explorer-filters"]',
    placement: 'bottom',
    highlightPadding: 8,
    chapterTitleAr: 'المستكشف والفلاتر',
    chapterTitleEn: 'Explorer & Filters',
    titleAr: 'تصنيف ذكي: الشغالة الآن، الألعاب، النظام، والتطوير',
    titleEn: 'Smart Filters: Running Now, Games, System & Dev Tools',
    descriptionAr:
      'استخدم أزرار التصفية الذكية لعزل البرامج التي تعمل حالياً بالخلفية، أو حصر الألعاب، برامج النظام والتعريفات، أدوات التطوير، أو البرامج كبيرة الحجم (>500MB) بضغطة واحدة.',
    descriptionEn:
      'Use smart filter pills to isolate currently running apps, games, system runtimes/drivers, developer tools, browsers/media, or large programs (>500MB) in one click.',
    tipAr: 'يتم استخراج أيقونات البرامج بدقة عالية مع نقطة خضراء حية لأي برنامج يعمل الآن.',
    tipEn: 'Crisp high-res icons display a live pulsing green indicator when running.',
  },
  {
    id: 'explorer-tabs',
    route: '/',
    targetSelector: '[data-tour="explorer-tabs"]',
    placement: 'bottom',
    highlightPadding: 8,
    chapterTitleAr: 'البرامج وبيئات التطوير',
    chapterTitleEn: 'Apps & Dev Stacks',
    titleAr: 'مسح البرامج وبيئات التطوير + فحص البصمة العميقة',
    titleEn: 'Installed Apps, Dev Stacks & Deep Footprint Inspector',
    descriptionAr:
      'انتقل بين البرامج المثبتة وبيئات التطوير (Flutter, Node.js, Node-RED, Python, Rust, VS Code)، وحدد عدة برامج لتغليفها كحزمة واحدة مترابطة (Bundle) أو افحص بصمتها في الريجستري وAppData.',
    descriptionEn:
      'Switch between installed apps and dev stacks (Flutter, Node.js, Node-RED, Python, Rust, VS Code), multi-select apps into a single bundle, or inspect their full footprint.',
    tipAr: 'فحص البصمة يعرض مسارات التثبيت والذاكرة والكاش والريجستري والاختصارات ومتغيرات ENV.',
    tipEn: 'Inspect reveals install paths, memory layers, caches, registry keys, shortcuts, and ENV vars.',
  },
  {
    id: 'pack-wizard',
    route: '/pack',
    targetSelector: '[data-tour="pack-stepper"], main',
    placement: 'bottom',
    highlightPadding: 8,
    chapterTitleAr: 'التغليف الطبقي',
    chapterTitleEn: 'Modular Packaging',
    titleAr: 'معالج التغليف من 4 خطوات (.clonebox / .exe ذاتي)',
    titleEn: '4-Step Pack Wizard (.clonebox / Self-Extracting .exe)',
    descriptionAr:
      'قسّم الحزمة إلى طبقات مستقلة: التشغيل، عناصر الذاكرة الجزئية، الكاش، والريجستري، مع ضغط متعدد المستويات وتشفير AES-256-GCM وفحص العمليات المقفولة، أو تصديرها كملف .exe يعمل على أي جهاز.',
    descriptionEn:
      'Split bundles into independent blocks (Runtime, Memory subkeys, Cache, Registry), apply compression & AES-256-GCM encryption, check locking processes, or export a standalone .exe.',
    tipAr: 'الكتل المفهرسة تتيح لاحقاً استعادة الذاكرة فقط أو دمج الكاش دون فك كامل الحزمة.',
    tipEn: 'Indexed blocks let you later restore memory-only or merge cache without full extraction.',
  },
  {
    id: 'restore-wizard',
    route: '/restore',
    targetSelector: '[data-tour="restore-header"], main',
    placement: 'bottom',
    highlightPadding: 8,
    chapterTitleAr: 'الاستعادة ودمج الكاش',
    chapterTitleEn: 'Restore & Cache Merge',
    titleAr: 'معالج الاستعادة وتوجيه المسارات + دمج الكاش والتراجع الآمن',
    titleEn: 'Guided Restore, Path Relocation & Smart Cache Merge',
    descriptionAr:
      'اسحب أي ملف .clonebox أو افتحه بالنقر المزدوج من ويندوز، اختر الوضع المناسب (كامل، مخصص، الذاكرة فقط، أو دمج الكاش فقط)، غيّر مسارات المجلدات الثقيلة، وشاهد معاينة ENV وفحص Preflight مع حماية Rollback التلقائية.',
    descriptionEn:
      'Drop or double-click any .clonebox file, pick Full/Custom/Memory-Only/Smart Cache Merge, relocate heavy directories with live ENV preview, run Preflight Guard, and enjoy automatic Rollback.',
    tipAr: 'دمج الكاش يعوّض الملفات المحذوفة من كاش Flutter/Gradle دون مسح الملفات الأحدث.',
    tipEn: 'Smart Cache Merge restores deleted cache files without overwriting newer ones.',
  },
  {
    id: 'vault-screen',
    route: '/vault',
    targetSelector: '[data-tour="vault-header"], main',
    placement: 'bottom',
    highlightPadding: 8,
    chapterTitleAr: 'خزنة الحزم',
    chapterTitleEn: 'Box Vault',
    titleAr: 'خزنة الحزم — إدارة وفحص سلامة SHA-256',
    titleEn: 'Box Vault — Manage Packages & Verify Integrity',
    descriptionAr:
      'استعرض كل حزم .clonebox المحفوظة على جهازك، تحقق من سلامة الكتل وعدم تلفها على الفلاشة أو الهارد الخارجي، صدّرها إلى .exe ذاتي، أو أطلق الاستعادة ودمج الكاش مباشرة.',
    descriptionEn:
      'Browse stored .clonebox packages, run per-block SHA-256 integrity checks before formatting or transfer, export standalone .exe installers, or launch restore directly.',
    tipAr: 'تحقق من سلامة الحزمة دائماً قبل الاعتماد عليها كنسخة احتياطية قبل الفورمات.',
    tipEn: 'Always run Integrity Verify before relying on a package across machines.',
  },
  {
    id: 'mover-screen',
    route: '/mover',
    targetSelector: '[data-tour="mover-header"], main',
    placement: 'bottom',
    highlightPadding: 8,
    chapterTitleAr: 'ناقل الأقراص والسجلات',
    chapterTitleEn: 'Drive Mover & Logs',
    titleAr: 'تحرير مساحة قرص C: + الحذف النظيف + سجل العمليات',
    titleEn: 'Free C: Space, Clean Purge & Exportable Activity Logs',
    descriptionAr:
      'انقل البرامج ومجلدات الكاش الضخمة إلى قرص آخر عبر NTFS Junction تلقائي أو تحديث الريجستري وENV دون كسر البرامج، أو نفّذ حذفاً نظيفاً مع نسخة احتياطية، وراجع سجل كل العمليات.',
    descriptionEn:
      'Move heavy apps or caches to another drive via automatic NTFS Junction or Registry/ENV remap, cleanly purge leftovers with optional snapshots, and export JSON/CSV logs.',
    tipAr: 'حارس العمليات يتأكد من عدم وجود ملفات مقفولة قبل بدء النقل.',
    tipEn: 'Running Process Guard checks for locked files before moving directories.',
  },
  {
    id: 'settings-guide',
    route: '/settings',
    targetSelector: '[data-tour="topbar-guide"]',
    placement: 'bottom',
    highlightPadding: 6,
    chapterTitleAr: 'الدليل والمظهر',
    chapterTitleEn: 'Guide & Settings',
    titleAr: 'استوديو الألوان + ربط .clonebox + الدليل في أي وقت',
    titleEn: 'Theme Studio, .clonebox Association & Anytime Guide',
    descriptionAr:
      'خصص الألوان والخطوط واللغة من الإعدادات، وفعّل ربط امتداد .clonebox في ويندوز. وللعودة إلى شرح أي ميزة أو إعادة هذه الجولة في أي لحظة اضغط على زر "الدليل والجولة" في الشريط العلوي.',
    descriptionEn:
      'Customize themes, contrast, fonts, and Windows .clonebox file association in Settings. Click "Guide & Tour" in the topbar anytime to reopen documentation or replay this tour.',
    tipAr: 'أنت الآن جاهز لاستخدام CloneBox بكامل قدراته!',
    tipEn: 'You are all set to get the most out of CloneBox!',
  },
];

export function getCloneBoxTour(mode: TourMode = 'full'): TourDefinition {
  if (mode === 'quick') {
    const quickIds = new Set(['sidebar-nav', 'explorer-filters', 'pack-wizard', 'restore-wizard', 'settings-guide']);
    return {
      id: 'clonebox-quick-tour',
      mode: 'quick',
      steps: FULL_STEPS.filter((s) => quickIds.has(s.id)),
    };
  }
  return {
    id: 'clonebox-full-tour',
    mode: 'full',
    steps: FULL_STEPS,
  };
}
