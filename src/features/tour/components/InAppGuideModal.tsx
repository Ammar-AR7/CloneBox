import React, { useState } from 'react';
import {
  Archive,
  BookOpen,
  Code2,
  Compass,
  FolderSync,
  HardDrive,
  HelpCircle,
  Layers,
  PackagePlus,
  Settings,
  ShieldCheck,
  Smartphone,
  Sparkles,
  Zap,
} from 'lucide-react';
import { Badge, Button, Card, Modal } from '@/shared/ui';
import { useUIStore } from '@/core/store/useUIStore';
import { useTourStore } from '../store/useTourStore';

type GuideTab = 'overview' | 'screens' | 'concepts' | 'scenarios';

export const InAppGuideModal: React.FC = () => {
  const { language } = useUIStore();
  const isRtl = language === 'ar';
  const { isGuideModalOpen, closeGuideModal, replayTour } = useTourStore();
  const [activeTab, setActiveTab] = useState<GuideTab>('overview');
  const [showTechGlossary, setShowTechGlossary] = useState(false);

  const tabs: Array<{ id: GuideTab; label: string; icon: React.ComponentType<{ className?: string }> }> = [
    { id: 'overview', label: isRtl ? 'الفكرة ببساطة' : 'Simple Overview', icon: Sparkles },
    { id: 'screens', label: isRtl ? 'شرح الشاشات' : '6 Screens', icon: Compass },
    { id: 'concepts', label: isRtl ? 'معاني المصطلحات' : 'Plain Glossary', icon: HelpCircle },
    { id: 'scenarios', label: isRtl ? 'أمثلة عملية' : 'Real Scenarios', icon: Zap },
  ];

  const handleStartTour = (mode: 'quick' | 'full') => {
    closeGuideModal();
    replayTour(mode);
  };

  return (
    <Modal
      open={isGuideModalOpen}
      onClose={closeGuideModal}
      size="xl"
      title={isRtl ? 'الدليل المبسط والجولة الإرشادية في CloneBox' : 'CloneBox Simple Guide & Guided Tour'}
      description={
        isRtl
          ? 'شرح واضح ومباشر للجميع — مع خيار عرض التفاصيل التقنية عند الحاجة.'
          : 'Clear everyday explanations for everyone — with optional technical notes.'
      }
      footer={
        <div className="flex flex-wrap items-center justify-between gap-2 w-full">
          <button
            type="button"
            onClick={() => setShowTechGlossary((v) => !v)}
            className="inline-flex items-center gap-1.5 text-xs font-bold text-[var(--color-primary,#00A0FF)] hover:underline"
          >
            <Code2 className="w-3.5 h-3.5" />
            <span>
              {showTechGlossary
                ? isRtl
                  ? 'إخفاء التفاصيل التقنية المتقدمة'
                  : 'Hide Advanced Tech Details'
                : isRtl
                  ? 'إظهار التفاصيل التقنية للمطورين والذكاء الاصطناعي'
                  : 'Show Tech Details (For Devs & AI)'}
            </span>
          </button>

          <div className="flex flex-wrap items-center gap-2">
            <Button variant="secondary" size="sm" onClick={() => handleStartTour('quick')}>
              <Zap className="w-3.5 h-3.5" />
              <span>{isRtl ? 'جولة سريعة (5 خطوات)' : 'Quick Tour (5)'}</span>
            </Button>
            <Button variant="primary" size="sm" onClick={() => handleStartTour('full')}>
              <Compass className="w-3.5 h-3.5" />
              <span>{isRtl ? 'ابدأ الجولة التفاعلية الكاملة' : 'Start Full Guided Tour'}</span>
            </Button>
          </div>
        </div>
      }
    >
      <div className="space-y-4">
        {/* Tabs */}
        <div className="flex flex-wrap gap-1.5 p-1 rounded-2xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/70 dark:bg-slate-900/50">
          {tabs.map((tab) => {
            const Icon = tab.icon;
            const active = activeTab === tab.id;
            return (
              <button
                key={tab.id}
                type="button"
                onClick={() => setActiveTab(tab.id)}
                className={`inline-flex items-center gap-1.5 px-3 py-1.5 rounded-xl text-xs font-bold transition-all ${
                  active
                    ? 'bg-[var(--color-primary,#00A0FF)] text-white shadow-sm'
                    : 'text-[var(--color-muted,#475E7A)] hover:text-[var(--color-title,#0E284D)]'
                }`}
              >
                <Icon className="w-3.5 h-3.5" />
                <span>{tab.label}</span>
              </button>
            );
          })}
        </div>

        {/* Tab 1: Simple Overview */}
        {activeTab === 'overview' && (
          <div className="space-y-3">
            <Card className="p-4 space-y-2 bg-[#00A0FF]/[0.05] border-[#00A0FF]/25">
              <div className="flex items-center gap-2">
                <BookOpen className="w-4 h-4 text-[var(--color-primary,#00A0FF)]" />
                <h3 className="text-sm font-extrabold text-[var(--color-title,#0E284D)]">
                  {isRtl ? 'ما فائدة CloneBox في جملة واحدة؟' : 'What does CloneBox do in one sentence?'}
                </h3>
              </div>
              <p className="text-xs leading-relaxed text-[var(--color-muted,#475E7A)]">
                {isRtl
                  ? 'بدل أن تعيد تثبيت برامجك وضبط إعداداتها وتحميل أدوات البرمجة من الصفر بعد الفرمتة أو عند شراء لابتوب جديد، يأخذ CloneBox نسخة ذكية كاملة من البرنامج (تشغيله + إعداداته + ملفاته المؤقتة + ارتباطاته) في ملف واحد اسمه .clonebox، أو ينقله لك من قرص ممتلئ إلى قرص آخر بضغطة زر.'
                  : 'Instead of reinstalling apps and redownloading dev SDKs from scratch after a PC reset or on a new laptop, CloneBox packs an app (program files, settings, caches, and dependencies) into a single .clonebox file—or moves it cleanly between drives.'}
              </p>
            </Card>

            <div className="grid grid-cols-1 sm:grid-cols-3 gap-3">
              <Card className="p-3.5 space-y-1.5">
                <Badge variant="primary">1. {isRtl ? 'تغليف ذكي' : 'Smart Packing'}</Badge>
                <p className="text-xs font-bold text-[var(--color-title,#0E284D)]">
                  {isRtl ? 'احفظ ما تحتاجه فقط' : 'Keep only what you want'}
                </p>
                <p className="text-[11px] leading-relaxed text-[var(--color-muted,#475E7A)]">
                  {isRtl
                    ? 'يمكنك حفظ البرنامج كاملاً أو حفظ إعداداتك وملفاتك فقط أو تضمين بيئة Flutter مع Android Studio وGradle معاً.'
                    : 'Save the whole app, just your settings, or an interconnected stack like Flutter + Android Studio + Gradle.'}
                </p>
              </Card>

              <Card className="p-3.5 space-y-1.5">
                <Badge variant="success">2. {isRtl ? 'فك سهل وآمن' : 'Safe Restore'}</Badge>
                <p className="text-xs font-bold text-[var(--color-title,#0E284D)]">
                  {isRtl ? 'تعديل المسارات تلقائياً' : 'Automatic path updates'}
                </p>
                <p className="text-[11px] leading-relaxed text-[var(--color-muted,#475E7A)]">
                  {isRtl
                    ? 'إذا أردت وضع الملفات الكبيرة في قرص D: بدلاً من C:، يغيّر البرنامج المسارات وإعدادات النظام تلقائياً ولو تعثّر يتراجع بأمان.'
                    : 'Move heavy folders to D: during restore and CloneBox updates paths automatically—with instant rollback if anything fails.'}
                </p>
              </Card>

              <Card className="p-3.5 space-y-1.5">
                <Badge variant="warning">3. {isRtl ? 'توفير مساحة القرص' : 'Free Disk Space'}</Badge>
                <p className="text-xs font-bold text-[var(--color-title,#0E284D)]">
                  {isRtl ? 'انقل من C: إلى D: فوراً' : 'Move C: to D: safely'}
                </p>
                <p className="text-[11px] leading-relaxed text-[var(--color-muted,#475E7A)]">
                  {isRtl
                    ? 'إذا امتلأ قرص النظام C: يمكنك نقل الألعاب أو البرامج الكبيرة لقرص آخر بدون أن تتعطل.'
                    : 'When C: gets full, move big apps or caches to another drive without breaking shortcuts or settings.'}
                </p>
              </Card>
            </div>
          </div>
        )}

        {/* Tab 2: 6 Screens */}
        {activeTab === 'screens' && (
          <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
            {[
              {
                icon: Compass,
                title: isRtl ? '1. المستكشف' : '1. Explorer',
                plain: isRtl
                  ? 'يعرض كل برامجك المثبتة وأدوات البرمجة، مع أزرار تصفية سريعة (الشغالة الآن، الألعاب، النظام، التطوير) ومعاينة حجم ومكان كل برنامج.'
                  : 'Lists installed apps and dev stacks with smart filters (Running, Games, System, Dev) and footprint inspection.',
              },
              {
                icon: PackagePlus,
                title: isRtl ? '2. معالج التغليف' : '2. Pack Wizard',
                plain: isRtl
                  ? '4 خطوات سهلة لاختيار البرامج، تحديد إن كنت تريد حفظ الإعدادات أو الكاش، وضع كلمة مرور اختيارية، أو صنع ملف تثبيت .exe يعمل لوحده.'
                  : '4 guided steps to pick apps, layers, optional password encryption, or export a standalone .exe installer.',
              },
              {
                icon: FolderSync,
                title: isRtl ? '3. الاستعادة والتثبيت' : '3. Restore Wizard',
                plain: isRtl
                  ? 'افتح أي ملف .clonebox لاستعادته بالكامل، أو استعادة إعداداتك فقط، أو تعويض الملفات المحذوفة من الكاش بدون مسح ملفاتك الحديثة.'
                  : 'Open any .clonebox package for Full install, Memory-only injection, or Smart Cache Merge.',
              },
              {
                icon: Archive,
                title: isRtl ? '4. خزنة الحزم' : '4. Box Vault',
                plain: isRtl
                  ? 'مكتبة تعرض كل الحزم المحفوظة على جهازك مع زر فحص للتأكد من سلامة الحزمة قبل نقلها لفلاشة أو قبل فرمتة الجهاز.'
                  : 'Browse local packages, verify integrity before formatting/transfer, and launch restore with one click.',
              },
              {
                icon: HardDrive,
                title: isRtl ? '5. ناقل الأقراص والسجلات' : '5. Mover & Logs',
                plain: isRtl
                  ? 'لنقل برنامج ضخم لقرص آخر، أو حذف برنامج وآثاره بشكل نظيف مع نسخة احتياطية، ومتابعة سجل كل العمليات السابقة.'
                  : 'Relocate heavy folders between drives, cleanly purge old apps with backups, and export activity logs.',
              },
              {
                icon: Settings,
                title: isRtl ? '6. الإعدادات والمظهر' : '6. Settings',
                plain: isRtl
                  ? 'تغيير الألوان والخطوط واللغة، اختيار مجلد الحفظ، تفعيل فتح ملفات .clonebox بالنقر المزدوج من ويندوز، وإعادة تشغيل الجولة الإرشادية.'
                  : 'Customize theme colors, fonts, vault path, Windows .clonebox double-click association, and tour controls.',
              },
            ].map((item) => {
              const Icon = item.icon;
              return (
                <Card key={item.title} className="p-3.5 space-y-1.5">
                  <div className="flex items-center gap-2">
                    <Icon className="w-4 h-4 text-[var(--color-primary,#00A0FF)]" />
                    <h4 className="text-xs font-extrabold text-[var(--color-title,#0E284D)]">
                      {item.title}
                    </h4>
                  </div>
                  <p className="text-[11px] leading-relaxed text-[var(--color-muted,#475E7A)]">
                    {item.plain}
                  </p>
                </Card>
              );
            })}
          </div>
        )}

        {/* Tab 3: Plain Language Glossary (+ Optional Technical Detail) */}
        {activeTab === 'concepts' && (
          <div className="space-y-2.5">
            {[
              {
                title: isRtl
                  ? 'النقل عبر وصلة اختصار ذكية (بدل مصطلح NTFS Junction)'
                  : 'Smart Folder Link (NTFS Junction)',
                plain: isRtl
                  ? 'ننقل ملفات البرنامج الفعلية من القرص C: إلى القرص D: لتوفير المساحة، ثم نترك في C: "بوابة مخفية" توهم ويندوز والبرنامج أن الملفات ما زالت في مكانها الأصلي — ممتاز للبرامج التي ترفض تغيير مكانها!'
                  : 'Moves actual files from C: to D: to free space while leaving a transparent pointer on C: so Windows and the app still find everything normally.',
                tech: 'Uses Windows NTFS Directory Junction (`mklink /J`) with SHA-256 pre-verification and transactional `.clonebox_bak` rollback.',
              },
              {
                title: isRtl
                  ? 'النقل مع تحديث الإعدادات (بدل مصطلح Remap)'
                  : 'Move & Update Paths (Remap)',
                plain: isRtl
                  ? 'ننقل المجلد للقرص الجديد ثم نحدّث تلقائياً عنوانه داخل إعدادات النظام والريجستري وملفات الإعدادات بدون ترك أي وصلة في القرص القديم.'
                  : 'Relocates files cleanly and automatically rewrites Windows ENV variables, registry paths, and `.json`/`.ini`/`.npmrc` config files.',
                tech: 'Updates HKCU/HKLM Environment + Registry strings + broadcasts `WM_SETTINGCHANGE` so terminals pick up changes without reboot.',
              },
              {
                title: isRtl
                  ? 'دمج الكاش فقط (تعويض الملفات المحذوفة)'
                  : 'Smart Cache Merge',
                plain: isRtl
                  ? 'لو حذفت بالغلط ملفات تحميل قديمة (مثل مكتبات Flutter أو Gradle)، تسترجع الناقص فقط من حزمتك المحفوظة بدون أن تمسح الملفات الأحدث الموجودة عندك.'
                  : 'Extracts ONLY the `.cache` block via `index.json` byte offset, restoring deleted files without overwriting newer ones.',
                tech: 'Seeks directly to cache block offset in CLONEBX1 format, compares mtime timestamps, and skips newer target entries.',
              },
              {
                title: isRtl
                  ? 'تراجع آمن عند أي خطأ (بدل مصطلح Transactional Rollback)'
                  : 'Safe Auto-Undo (Transactional Rollback)',
                plain: isRtl
                  ? 'قبل أن يكتب CloneBox أو يعدّل أي ملف على جهازك، يحفظ نسخة احتياطية مؤقتة؛ إذا انقطع التيار أو ضغطت إلغاء أو حدث خطأ، يرجّع جهازك كما كان تماماً.'
                  : 'Snapshots overwritten files, registry values, and ENV variables before applying changes, restoring everything automatically if interrupted.',
                tech: 'Maintains a staging rollback state (`RollbackState`) covering overwritten files, HKCU/HKLM dumps, and ENV restore hooks.',
              },
              {
                title: isRtl
                  ? 'درجات أمان نقل المجلدات (🟢 / 🟡 / 🔴)'
                  : 'Path Safety Colors (🟢 / 🟡 / 🔴)',
                plain: isRtl
                  ? '🟢 أخضر: انقله لأي قرص بأمان تام. 🟡 أصفر: انقله وسيقوم البرنامج بتحديث عناوينه تلقائياً. 🔴 أحمر: ملف حساس يُفضّل إبقاؤه في مكانه.'
                  : '🟢 Move anywhere freely. 🟡 Move anywhere and CloneBox remaps ENV/config paths. 🔴 Sensitive path best kept in default location.',
                tech: 'Maps to `RelocationSafety::{Relocatable, RelocatableWithRemap, Pinned}`.',
              },
              {
                title: isRtl
                  ? 'حارس العمليات المفتوحة وفحص ما قبل التثبيت'
                  : 'Running Process Guard & Preflight',
                plain: isRtl
                  ? 'يتأكد قبل البدء أن البرنامج المطلوب نقله أو تغليفه ليس مفتوحاً الآن (كي لا تفشل العملية بسبب ملف مقفول)، ويتحقق من وجود مساحة كافية وصلاحيات ويندوز.'
                  : 'Checks for running processes locking target files (and lets you close them safely), free disk space, OS architecture, and UAC permissions.',
                tech: 'Uses `CreateToolhelp32Snapshot` + Windows Restart Manager (`RmStartSession`/`RmGetList`) + `GetDiskFreeSpaceExW` + `TokenElevation`.',
              },
            ].map((item) => (
              <Card key={item.title} className="p-3.5 space-y-1.5">
                <h4 className="text-xs font-extrabold text-[var(--color-title,#0E284D)] flex items-center gap-1.5">
                  <ShieldCheck className="w-3.5 h-3.5 text-[var(--color-primary,#00A0FF)] shrink-0" />
                  <span>{item.title}</span>
                </h4>
                <p className="text-[11px] leading-relaxed text-[var(--color-muted,#475E7A)]">
                  {item.plain}
                </p>
                {showTechGlossary && (
                  <p
                    dir="ltr"
                    className="text-[10px] font-mono px-2.5 py-1.5 rounded-lg bg-slate-500/10 text-[var(--color-title,#0E284D)]"
                  >
                    {item.tech}
                  </p>
                )}
              </Card>
            ))}
          </div>
        )}

        {/* Tab 4: Practical Scenarios */}
        {activeTab === 'scenarios' && (
          <div className="space-y-3">
            <Card className="p-3.5 space-y-1.5">
              <div className="flex items-center gap-2">
                <Smartphone className="w-4 h-4 text-[var(--color-primary,#00A0FF)]" />
                <h4 className="text-xs font-extrabold text-[var(--color-title,#0E284D)]">
                  {isRtl
                    ? 'نقل بيئة Flutter الكاملة (SDK + Android Studio + Android SDK + Gradle)'
                    : 'Migrate Complete Flutter Stack (SDK + Android Studio + Android SDK + Gradle)'}
                </h4>
              </div>
              <p className="text-[11px] leading-relaxed text-[var(--color-muted,#475E7A)]">
                {isRtl
                  ? 'افتح المستكشف ← تبويب بيئات التطوير ← اضغط "تغليف البيئة" على Flutter. سيكتشف تلقائياً Pub Cache وGradle وAndroid SDK وAndroid Studio المرتبطة به، وفي معالج الاستعادة اختر وضع "نكست نكست" لتوجيه المجلدات الكبيرة لقرص D: مع تحديث كل المسارات تلقائياً.'
                  : 'Go to Explorer → Dev Stacks → Pack Stack on Flutter. CloneBox links Pub Cache, ~/.gradle, Android SDK, and Android Studio together and lets you relocate heavy folders to D: during Next-Next Restore.'}
              </p>
            </Card>

            <Card className="p-3.5 space-y-1.5">
              <div className="flex items-center gap-2">
                <Layers className="w-4 h-4 text-emerald-500" />
                <h4 className="text-xs font-extrabold text-[var(--color-title,#0E284D)]">
                  {isRtl ? 'إضافة بيئة تطوير خاصة بك' : 'Add Your Own Custom Dev Environment'}
                </h4>
              </div>
              <p className="text-[11px] leading-relaxed text-[var(--color-muted,#475E7A)]">
                {isRtl
                  ? 'في تبويب "بيئات التطوير" اضغط "+ إضافة بيئة مخصصة"، حدد اسمها ومجلدها الرئيسي وأي مجلدات كاش أو متغيرات نظام تابعة لها، وستظهر فوراً مع الباقي لتتمكن من فحصها أو تغليفها أو نقلها لقرص آخر.'
                  : 'In Explorer → Dev Stacks, click "+ Add Custom Stack", pick its folder, caches, and ENV variables, and it integrates immediately for inspection, packing, and drive moving.'}
              </p>
            </Card>

            <Card className="p-3.5 space-y-1.5">
              <div className="flex items-center gap-2">
                <HardDrive className="w-4 h-4 text-amber-500" />
                <h4 className="text-xs font-extrabold text-[var(--color-title,#0E284D)]">
                  {isRtl ? 'قرص C: امتلأ وتريد نقل لعبة أو برنامج كبير إلى D:' : 'C: Drive Full? Move a Heavy App/Game to D:'}
                </h4>
              </div>
              <p className="text-[11px] leading-relaxed text-[var(--color-muted,#475E7A)]">
                {isRtl
                  ? 'من المستكشف اضغط زر "نقل لقرص آخر" بجانب البرنامج أو اللعبة، اختر قرص D: واترك خيار "وصلة اختصار ذكية" مفعلاً — سينقل CloneBox الملفات ويتحقق منها بدون أن يلاحظ النظام أو البرنامج أي فرق.'
                  : 'Click "Move Drive" on any app in Explorer, choose D: with Smart Folder Link enabled, and CloneBox moves + verifies every file safely.'}
              </p>
            </Card>
          </div>
        )}
      </div>
    </Modal>
  );
};
