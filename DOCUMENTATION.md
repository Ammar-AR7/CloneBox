# 📘 CloneBox v1.2.0 (Beta) Technical & User Documentation (التوثيق الشامل لمشروع CloneBox)

<div align="center">
  <img src="docs/images/clonebox-hero-banner.jpg" alt="CloneBox Hero Banner" width="100%" />
</div>

> **توثيق مزدوج المستوى (Dual-Layer Documentation):**  
> يشرح هذا الدليل **كل ميزة في CloneBox بلغة عربية/إنجليزية مبسطة** تناسب أي مستخدم، متبوعةً بـ **المواصفات التقنية الكاملة** (البنية المعمارية، أوامر IPC الـ 47، صيغة الملفات الثنائية `.clonebox`، مجلد المثبّت الآمن فوق حد الـ 4 جيجابايت، ومقدّر الضغط المعايَر بالمعالج) للمبرمجين ووكلاء الذكاء الاصطناعي.

- [🖼️ شعار النظام ومخطط المميزات (Features Showcase)](docs/images/clonebox-features-showcase.jpg)
- [🖼️ الغلاف التعريفي (Hero Banner)](docs/images/clonebox-hero-banner.jpg)

---

## 1. نظرة عامة وهندسة المشروع (Architecture Overview)

يتكوّن **CloneBox** من طبقتين رئيسيتين تفصلان منطق النظام والملفات الحساسة (Rust Backend) عن واجهة المستخدم التفاعلية (React 19 + TypeScript Frontend) عبر جسر Tauri v2 الآمن:

```text
e:\Projects\Desktop\CloneBox
├── src-tauri/                         # نواة Rust وخدمات Windows الأصلية
│   ├── Cargo.toml                     # clonebox_lib + clonebox + clonebox-sfx-stub
│   └── src/
│       ├── main.rs                    # التهيئة، Single Instance (127.0.0.1:47839 + انتظار UAC Resume)، System Tray، 47 أمر IPC
│       ├── models.rs                  # النماذج المشتركة (InstalledApp, DevStack, PackOutputMode::InstallerFolder, PackConfig...)
│       ├── desktop.rs                 # Win32: ITaskbarList3, UAC, File Association, WinRT Toast, Single-Instance
│       ├── process_guard.rs           # Toolhelp32 + Windows Restart Manager + إغلاق العمليات المقفولة
│       ├── mover.rs                   # نقل الأقراص عبر NTFS Directory Junction أو Registry/ENV Remap + Clean Purge + Batch Purge
│       ├── vault.rs                   # فهرسة الخزنة (بما في ذلك مجلدات المثبّت الفرعية وحزم oversizeSfx)، السجل JSON/CSV، الإعدادات
│       ├── bin/clonebox_sfx_stub.rs   # مشغل التثبيت الذاتي المستقل (CBXSFX01) + وضع .clonebox المرافق (companion)
│       ├── discovery/                 # محرك الاكتشاف الذكي
│       │   ├── cache.rs               # كاش الفهرس والبصمات على القرص + توقيع التحديثات (catalog_cache.json)
│       │   ├── games_db.rs            # قاعدة بيانات محلية لحفظ الألعاب الشائعة ومساراتها
│       │   ├── registry.rs            # مسح Uninstall (HKLM/WOW6432Node/HKCU) + RegQueryInfoKeyW Diff + رصد التشغيل الحي
│       │   ├── icons.rs               # استخراج الأيقونات بدقة تصل إلى 96×96 RGBA PNG
│       │   ├── recipes.rs             # 21 وصفة + build_vsconfig_json_for_visual_studio + wsl_export_hint + فحص بدون إيجابيات كاذبة
│       │   └── footprint.rs           # البصمة العميقة + فصل android_emulator_driver عن anti-cheat + إزالة ضجيج dev_dotfiles
│       └── archive/                   # محرك صيغة .clonebox
│           ├── format.rs              # CLONEBX1 + CODEC_RAW + AES-256-GCM (PBKDF2) + SHA-256 + 10s EMA
│           ├── tokens.rs              # ترميز UTF-8 / UTF-16 LE وإعادة كتابة الإعدادات والريجستري
│           ├── packer.rs              # بث FILE_CHUNK/SYMLINK + visual_studio.vsconfig + إعادة توجيه >3.8 GB لمجلد المثبّت
│           ├── mod.rs                 # أوامر التغليف ومقدّر الضغط + convert_package_to_installer_folder
│           ├── editor.rs              # التعديل التدريجي على الحزم (edit_package_bundle) دون إعادة تغليف كاملة
│           ├── restorer.rs            # 4 أوضاع فك + Preflight + Rollback + RestoredDllDiagnostic (PE IAT check)
│           ├── verifier.rs            # التحقق من سلامة كل كتلة (SHA-256 & AES-GCM Tag)
│           └── sfx.rs                 # بناء .exe + سقف 3_800_000_000 بايت + package.ico / desktop.ini + find_companion_clonebox
│
└── src/                               # واجهة المستخدم (React 19 + Vite 8 + TanStack + Tailwind CSS)
    ├── vite-env.d.ts                  # تعريف __APP_VERSION__ المحقون من package.json عبر Vite
    ├── components/layout/AppShell.tsx # الشريط العلوي والقائمة الجانبية الثابتة + التمرير المستقل + CloneBox v{APP_VERSION}
    ├── core/
    │   ├── i18n/translations.ts       # التعريب الكامل (العربية RTL / الإنجليزية LTR) + APP_VERSION الديناميكي
    │   ├── i18n/portabilityMessages.ts # ترجمة تنبيهات القابلية للنقل بلغة يومية + رسالة الطمأنة + تفاصيل المطورين
    │   ├── ipc/cloneboxApi.ts         # عميل Type-Safe لكافة أوامر Tauri والمستمعات (بما في ذلك convertPackageToInstallerFolder)
    │   ├── router/router.tsx          # المسارات الستة (/، /pack، /restore، /vault، /mover، /settings)
    │   └── store/                     # useUIStore (الألوان، التباين WCAG، الخطوط) + useJobStore
    ├── shared/ui/
    │   ├── PlainTechHint.tsx          # مكون "ببساطة + تفاصيل تقنية قابلة للطي" الموحد في كل الشاشات
    │   └── ...                        # Button, Card, Badge, Modal, Switch, Input, ProgressBar, ToastContainer
    └── features/
        ├── explorer/                  # المستكشف، الفلاتر الذكية، الأيقونات عالية الدقة، وبيئات التطوير المخصصة
        ├── pack/                      # معالج التغليف من 4 خطوات
        ├── restore/                   # معالج الاستعادة وتوجيه المسارات + Preflight + Rollback
        ├── vault/                     # خزنة الحزم وفحص السلامة وتصدير .exe
        ├── mover/                     # ناقل الأقراص، الحذف النظيف، وسجل العمليات
        ├── settings/                  # استوديو الهوية البصرية، الإعدادات، الدليل، وربط .clonebox
        └── tour/                      # الجولة الإرشادية التفاعلية (Spotlight + Welcome Prompt + Simple Guide Modal)
```

---

## 2. دليل الاستخدام المبسط للمستخدمين (Plain-Language Guide)

### 🔹 1. القائمة الثابتة والتنقل المريح
- **ماذا تفعل؟** تبقى القائمة الجانبية والشريط العلوي ثابتين في مكانهما دائماً بينما يتحرك المحتوى الداخلي فقط (`#clonebox-main-scroll`)، مما يمنحك وصولاً فورياً إلى أي شاشة دون الحاجة للصعود لأعلى الصفحة.
- **الجولة الإرشادية والدليل في أي وقت:** اضغط على **"الدليل والجولة"** في الشريط العلوي (أو من شاشة **الإعدادات**) لإعادة تشغيل **الجولة السريعة** (5 محطات)، **الجولة الكاملة** (8 محطات تسلط الضوء مباشرة على العناصر)، أو فتح **الدليل المبسط** الذي يشرح كل المصطلحات دون أي تعقيد.
- **مؤشر العمليات الحي، الإصدار الديناميكي (`v1.2.0`)، وجلسات التغليف/الاستعادة المستمرة:** عند بدء التغليف أو الاستعادة، يمكنك التنقل لأي صفحة أخرى دون فقدان التقدم؛ انقر على شريط النسبة المئوية في الشريط العلوي للعودة مباشرةً لمتابعة العملية (`getRouteForJobType`) أو اضغط زر **إلغاء** لإيقافها بأمان. وإذا ضغطت على التبديل لوضع المسؤول (`UAC`) أثناء عمل عملية نشطة، تظهر نافذة تحذير تحميك من إغلاق العملية الجارية بالخطأ. كما يظهر رقم الإصدار (`APP_VERSION` المحقون تلقائياً من `package.json`) بشكل موحّد في `AppShell` ولوحة الإعدادات (`EngineIntegrationPanel`).
- **التلميحات الثنائية وتنبيهات القابلية للنقل المبسطة (`PlainTechHint` + `portabilityMessages.ts` — `v1.2.0`):** داخل شاشات التغليف، الاستعادة، الخزنة، وناقل الأقراص يظهر لك مربع نصي يشرح أولاً ما سيحدث **«ببساطة»** بلغة يومية واضحة، وبضغطة زر اختيارية يكشف **«التفاصيل التقنية»** الخاصة بالمتخصصين أو للمساعدة عبر الذكاء الاصطناعي. وفي `v1.2.0`، جرى تعريب جميع رموز تنبيهات القابلية للنقل (18 رمزاً) إلى صياغة يومية مطمئنة مع ترويسة تؤكد أن **عملية التغليف آمنة وتقرأ الملفات فقط بدون أي تعديل على جهازك** وقسم قابل للطي يعرض الرمز الفني الخام للمطورين.

### 🔹 2. مستكشف البرامج والفلاتر الذكية (`/`)
- **الفلاتر الذكية الفورية:** بدلاً من البحث وسط مئات البرامج، اختر مباشرة:
  - 🟢 **الشغالة الآن (`Running Now`)**: البرامج المفتوحة حالياً في نظامك (تظهر مع نقطة خضراء حية).
  - 🎮 **الألعاب (`Games`)**: ألعاب ومنصات الألعاب (Steam، Epic، Riot، Unity...).
  - ⚙️ **برامج النظام والتعريفات (`System & Drivers`)**: مكتبات VC++، .NET، التعريفات، ومكونات Windows.
  - 💻 **أدوات التطوير (`Dev Tools`)**: SDKs ومحررات الأكواد وأدوات البرمجة.
  - 🌐 **المتصفحات والوسائط (`Browsers & Media`)**: المتصفحات ومشغلات الصوت والفيديو.
  - 📦 **كبيرة الحجم (`>500MB`)**: للعثور فوراً على أضخم البرامج التي تستهلك قرص `C:`.
- **وضوح الأيقونات:** يستخرج المحرك الأيقونات الحقيقية بجودة عالية تصل إلى **96×96 بكسل** وتظهر بإطار نظيف وواضح.
- **بيئات التطوير المكتشفة فقط افتراضياً، تنقية الضجيج، وفصل محاكي Android (`v1.2.0`):** يعرض تبويب **بيئات التطوير** افتراضياً البيئات المثبتة فعلياً على جهازك (`stackFilter === 'detected'`) مع إمكانية التبديل لعرض كل الـ 21 بيئة المدعومة أو غير المثبتة، إضافةً لزر **«إضافة بيئة تطوير مخصصة»** لتعريف أي بيئة خاصة بك. في `v1.2.0`:
  - جرى فصل تعريفات مسرّع محاكي Android (`aehd.sys` و`intelhaxm.sys`) في تصنيف `android_emulator_driver` بمستوى `info` هادئ (`relocatable_remap`) بدلاً من `kernel_driver_anticheat` الأحمر.
  - جرى تنقية مسح `dev_dotfiles` من مجلدات الكاش غير المرتبطة مثل `Composer\files` عبر قوائم استبعاد مديري الحزم والمجلدات العامة.
  - عند رصد `visual_studio` يُعرض تلميح `vsconfig_available` مع استخراج تلقائي لملف `visual_studio.vsconfig` أثناء التغليف، كما يعرض `docker` تلميح `wsl_export_hint` الإرشادي (`wsl --export` / `wsl --import`).

### 🔹 3. معالج التغليف الطبقي (`/pack`)
يحوّل أي برنامج أو مجموعة برامج مترابطة إلى ملف واحد مضغوط `.clonebox` مقسّم إلى 4 طبقات يمكن فصلها عند الاستعادة:
1. **ملفات التشغيل (Runtime):** ملفات البرنامج الرئيسية ليشتغل.
2. **ذاكرة البرنامج وإعداداته (Memory):** حساباتك، إضافاتك، إعدادات `AppData` ومفاتيح الريجستري، مع إمكانية اختيار العناصر الفرعية بالاسم.
3. **الملفات الثقيلة المؤقتة (Cache):** مثل كاش Pub وGradle وnpm لتوفير ساعات من إعادة التحميل.
- **الالتقاط الكامل لذاكرة البرامج، دعم الألعاب المحمولة، التخصيص لكل برنامج، والبث المباشر منخفض الرام (`v1.0.2–v1.0.4`):**
  - إضافة أي لعبة منقولة أو برنامج محمول عبر **الاختيار المزدوج (`EXE` أو `مجلد`)** مع استخراج Win32 `VersionInfo` و`Steam AppID` وبصمات الألعاب (`Unreal`, `Unity`, `Goldberg`, `CODEX/RUNE`, `EMPRESS`, `TENOKE`, `FLT`, `OnlineFix`) والبحث في **`Saved Games` و`Documents`/`My Games` و`OneDrive` و`LocalLow` و`Public\Documents` ومجلدات الحفظ المحلية داخل اللعبة** ومفاتيح الريجستري في `HKCU\Software` و`HKLM\Software`.
  - محرر مسارات تفاعلي في الخطوة 2 لتعديل مسارات الذاكرة/الكاش أو استبعادها أو إضافة مسارات متعددة (`save_app_path_override`)، مع تخصيص مستقل **لكل برنامج (`AppLayerSelection`)** أثناء التغليف والاستعادة (كامل | ذاكرة فقط | تشغيل فقط).
  - **محرك الضغط والفك المتوازي بـ 100% من المعالج (`Parallel Turbo Bounded-RAM` — `v1.0.4`):** يقسم `stream_roots_into_parts` الكتل إلى أجزاء (`<= 16 MiB`) يضغطها ويشفرها فريق من الخيوط بعدد كامل أنوية المعالج (`turboMode = true`, `opt-level = 3`) مع كشف سريع بالـ `64 KB` للملفات غير القابلة للضغط (`CODEC_RAW`) ومراقبة ذاكرة `ParallelByteBudget` وكتابة متسلسلة حتمية على القرص المختار دون `C:\Temp`، مع فحص مسبق للمساحة الحرة (`[INSUFFICIENT_DISK_SPACE]`) ومؤقت رقمي ثابت (`MM:SS` / `HH:MM:SS`) محفوظ في الجلسة.
- **التغليف للقراءة فقط، أوضاع الإخراج الأربعة، ومجلد المثبّت بأيقونة الحزمة (`v1.2.0`):** يستخدم CloneBox ضغطاً غير فاقد (`Lossless`: `flate2` / `brotli`) ويقرأ ملفات البرامج المفتوحة بصيغة مشاركة آمنة (`FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE`) مع تسجيل أي ملفات مقفولة في `skippedLockedFiles`. يدعم المعالج **4 أوضاع إخراج (`PackOutputMode`)**:
  1. **`.clonebox` فقط (`clonebox_only`)**
  2. **`.exe` ذاتي التشغيل فقط (`exe_only`)** (يكتب المشغّل والبيانات بتمريرة واحدة مباشرة عبر `write_archive` إلى ملف `.exe` دون ملف `.clonebox` وسيط لتوفير **50% من المساحة**)
  3. **كلاهما (`both`)**
  4. **مجلد مثبّت بأيقونة الحزمة (`installer_folder` — جديد في `v1.2.0`)**: ينشئ مجلداً باسم الحزمة (`<PackageName>/`) يحمل أيقونة البرنامج عبر `package.ico` + `desktop.ini` ويحتوي على مشغل خفيف `<PackageName>-Setup.exe` بجانب `<PackageName>.clonebox` (و`visual_studio.vsconfig` عند تغليف Visual Studio).
  - **حارس حد 4 جيجابايت في Windows PE (`MAX_EMBEDDED_SFX_BYTES`):** لأن ملفات `.exe` في Windows تفشل في التشغيل إذا تجاوزت سقف الـ 4 GB PE، يقوم CloneBox تلقائياً (في التقدير المسبق بالواجهة فوق `3.5 GiB` = `3,758,096,384` بايت، وفي التنفيذ الفعلي داخل Rust فوق `3,800,000,000` بايت ≈ `3.54 GiB`) بإعادة توجيه `exe_only` و`both` بأمان (`oversizeSfxRerouted`) إلى **مجلد المثبّت بأيقونة الحزمة** دون فشل أو فقدان أي ملف.
- **مقدّر الضغط المعايَر بالمعالج، وضوح الحجم الناتج، وبث التقدم الحي:** يقيس `estimate_compression_profile` سرعة معالجك ونوى CPU لتقدير **الحجم المضغوط المتوقع ونسبة التوفير والزمن التقريبي** قبل البدء. كما تقسّم دالة `compress_payload_with_progress` ضغط الكتل الكبيرة على دفعات (`~512 KB`) ليتحرك العداد فوق `25%` لحظياً مع إظهار **الحجم المضغوط الناتج** وعزل كل جزء رقمي ووحدة زمنية (`<BidiBytes>` / `<BidiDuration>` / `<BidiRatio>` / `<BidiSpeed>`) بدقة تامة في العربية (`RTL`) والإنجليزية (`LTR`).
- **نافذة المثبّت المستقل، الأيقونة التلقائية، وتقليص الحجم (`v1.0.2–v1.0.3`):** تعتمد نافذة `CloneBox Setup` شعار المشروع الرسمي `/logo.png` ومنطقة تمرير مستقلة `#clonebox-sfx-scroll` مع أزرار تنقل مثبتة في الأسفل، مع تفعيل `[profile.release]` (`opt-level = "s"`, `lto = "thin"`, `strip = true`, `panic = "abort"`) لتقليص الحجم. كما يحدد `packer.rs` و`sfx.rs` تلقائياً **أيقونة البرنامج المغلّف** (أو **أكبر برنامج من حيث الحجم** عند تغليف عدة برامج) ويحقنها في موارد `RT_GROUP_ICON #32512` و`RT_ICON` الخاصة بـ `clonebox-sfx-stub` قبل ذيل `CBXSFX01` مع إخطار `Windows Explorer` وتفادي سباق أصول `tauri-codegen` عبر `build.rs`.

### 🔹 4. الاستعادة ودمج الكاش السريع (`/restore`) ومعالج `.exe` الموحد
- **4 أوضاع استعادة:**
  1. **تثبيت كامل (`full`):** لجهاز جديد أو بعد الفورمات.
  2. **فك مخصص (`custom`):** لاختيار برامج أو طبقات محددة.
  3. **استعادة الذاكرة فقط (`memory_only`):** لنقل إعداداتك وحساباتك فقط دون نسخ البرنامج الثقيل.
  4. **دمج الكاش فقط (`cache_merge`):** يعوض فقط الملفات الناقصة من مجلدات الكاش دون الكتابة فوق ملفاتك الأحدث.
- **إعادة توجيه التثبيت والذاكرة والكاش إلى أي قرص + الربط التلقائي (`Auto NTFS Junction + ENV`):** وجّه **مجلد تثبيت البرنامج** و**مجلدات الذاكرة (`AppData`)** و**المجلدات الثقيلة/الكاش** إلى أي قرص آخر (`D:` / `E:`) أو عبر أداة **إعادة التوجيه السريعة للقرص البديل**؛ وعند تفعيل الربط التلقائي (`linkMovedPathsWithJunction`), ينشئ المحرك وصلات `NTFS Junction` شفافة ويحدّث متغيرات البيئة (`ENV`) والريجستري تلقائياً حتى تتعرف البرامج على ملفاتها دون أن تشغل قرص `C:`.
- **حماية Preflight وRollback ومساحة القرص الهدف وفك التشفير المتوازي (`v1.0.4`):** يفحص البرنامج المساحة المتاحة على القرص الوجهة (بما في ذلك عند إعادة التوجيه إلى قرص آخر) ويمنع تنفيذ الاستعادة برمجياً (`[INSUFFICIENT_DISK_SPACE]`) وفي الواجهة (`!preflightReport.canProceed`) عند نقص المساحة أو تعارض المعمارية. كما يفك الخوارزمي الكتل (`decode_and_verify_raw_block` + `decode_entries`) **بالتوازي على كافة أنوية المعالج** مع استخراج متسلسل حتمي وتخزين نسخ التراجع الاحتياطية (`RollbackState`) على قرص الوجهة نفسه دون ملء `C:\Temp`. كما يرصد صلاحية المسؤول (UAC)، العمليات المقفولة، وما إذا كان أي برنامج داخل الحزمة **مثبتاً مسبقاً أو شغالاً حالياً** (`existingApps` مع زر **«تخطي البرامج المثبتة مسبقاً»** للتبديل التلقائي إلى الفك المخصص دون الكتابة فوق النسخة الحالية)، ويتراجع تلقائياً لاستعادة النسخة السابقة إذا حدث أي عطل غير متوقع.
- **المثبّت المرئي الموحد والإنقاذ بنقرة واحدة (`Standalone Setup + Companion & 1-Click Rescue` — `v1.2.0`):** عند النقر المزدوج على أي ملف `.exe` مصدّر أو على **`<PackageName>-Setup.exe` المرافق** داخل مجلد المثبّت (دون شاشة سوداء عبر `windows_subsystem = "windows"`)، يكتشف المشغل وجود `<PackageName>.clonebox` المرافق (`find_companion_clonebox`) ليطلق CloneBox المثبّت على الجهاز مباشرةً على معالج الاستعادة أو يفتح **نافذة تثبيت مستقلة خاصة بالبرنامج فقط** تعرض واجهة معالج الاستعادة الكاملة (`CloneBox Setup`) بتفاصيل التخصيص والكاش والذاكرة والربط التلقائي **حتى لو لم يكن CloneBox مثبتاً على الجهاز** (مع معالج Win32 احتياطي عند غياب WebView2). وعند طلب **«إعادة التشغيل بصلاحيات المسؤول» (`UAC`)** في خطوة فحص الجاهزية أو `Mover`، يمرّر `--uac-resume` ملف حالة مؤقت يُحذف فور قراءته (`get_uac_resume_state`) لإعادة الفتح مباشرةً في الخطوة 3 بكافة المسارات والاختيارات وتشغيل `Preflight` تلقائياً. كما تتعرف **خزنة الحزم (`Box Vault`)** ومعالج الاستعادة على ملفات `CBXSFX01` `.exe` المستقلة (`isStandaloneSfx`)، ومجلدات المثبّت الفرعية ذات المستوى الواحد (`isInstallerFolder`)، والحزم المتضخمة (`oversizeSfx` > `3.8 GB`) مع زر **«تحويل إلى مجلد مثبّت آمن»** بنقرة واحدة (`convert_package_to_installer_folder`) ينقل البيانات بالبث المباشر دون إعادة ضغط.

### 🔹 5. ناقل الأقراص المحلي (`/mover`)
لتحرير مساحة قرص `C:` دون حذف البرامج:
- **نقل مع اختصار ذكي (`NTFS Junction`):** ينقل المجلد للقرص الجديد ويترك رابطاً شفافاً في مكانه القديم فتستمر الاختصارات بالعمل طبيعياً.
- **نقل مباشر وتحديث العناوين (`Remap`):** ينقل المجلد ويحدث مفاتيح Windows Registry ومتغيرات البيئة الرسمية.
- **الحذف النظيف (`Clean Purge`) وحماية السباق + UAC:** يمسح البرنامج وآثاره في الريجستري و`AppData` مع خيار حفظ نسخة احتياطية قبل الحذف. مزوّد بحارس تسلسل رتيب (`inspectSeqRef`) يمنع تداخل نتائج الفحص عند النقر السريع بين البرامج، وفحص مسبق لمجلدات `Program Files` / `ProgramData` / `HKLM` يتيح رفع الصلاحيات كمسؤول (UAC) بنقرة واحدة عند ظهور `[ADMIN_REQUIRED]`.

---

## 3. المواصفات التقنية الكاملة (Technical Specifications)

### أ. محرك اكتشاف بيئات التطوير والترابطات (`src-tauri/src/discovery/recipes.rs`)

يدعم المحرك **21 وصفة مدمجة** بالإضافة إلى أي بيئات مخصصة يضيفها المستخدم (`CustomDevStack`) مع تحقق صارم يمنع الإيجابيات الكاذبة للمجلدات الفارغة أو المشتركة (`dir_has_real_content` وتجاهل WindowsApps stubs لـ Python):

| المعرّف (`recipe_id`) | الاسم | المجلدات الثقيلة المرصودة | متغيرات البيئة المرتبطة (`ENV`) | الترابطات التلقائية (`linked_stack_ids`) |
| :--- | :--- | :--- | :--- | :--- |
| `flutter` | Flutter Complete Ecosystem | `Pub\Cache`, `fvm`, `.gradle`, `Local\Android\Sdk`, `.android`, `.flutter-devtools`, `.dart-tool` | `FLUTTER_ROOT`, `FLUTTER_HOME`, `PUB_CACHE`, `FVM_CACHE_PATH`, `GRADLE_USER_HOME`, `ANDROID_HOME`, `ANDROID_SDK_ROOT`, `JAVA_HOME`, `CHROME_EXECUTABLE` | `android_sdk`, `java_jdk`, `git_cli`, `vscode` + **`android_studio` ديناميكياً** |
| `android_studio` | Android Studio & JDK / AVD | مجلدات `AndroidStudio*` داخل `%APPDATA%\Google` و`%LOCALAPPDATA%\Google`, `.android`, `.gradle` | `ANDROID_STUDIO`, `ANDROID_HOME`, `ANDROID_SDK_ROOT`, `GRADLE_USER_HOME`, `JAVA_HOME` | `android_sdk`, `java_jdk`, `flutter` (عند توفر Flutter) |
| `android_sdk` | Android SDK & Gradle | `Local\Android\Sdk`, `.android`, `.gradle` | `ANDROID_HOME`, `ANDROID_SDK_ROOT`, `ANDROID_USER_HOME`, `GRADLE_USER_HOME`, `JAVA_HOME` | `flutter`, `java_jdk` + **`android_studio` ديناميكياً** |
| `dotnet` | .NET SDK & NuGet | `Program Files\dotnet`, `.nuget\packages`, `Local\NuGet\v3-cache`, `.dotnet\tools` | `DOTNET_ROOT`, `NUGET_PACKAGES` | `visual_studio`, `vscode`, `dev_dotfiles` |
| `java_jdk` | Java / JDK & Maven | `Java` / `Eclipse Adoptium` / `Microsoft` / `Zulu`, `.m2\repository`, `.gradle` | `JAVA_HOME`, `M2_HOME`, `MAVEN_HOME` | `flutter`, `android_sdk`, `android_studio`, `jetbrains` |
| `golang` | Go (Golang) | `Program Files\Go`, `go\pkg\mod`, `Local\go-build` | `GOROOT`, `GOPATH`, `GOMODCACHE`, `GOCACHE` | `vscode`, `dev_dotfiles` |
| `php_web` | PHP / Composer / Laragon / XAMPP | `C:\laragon`, `C:\xampp`, `C:\php`, `Roaming\Composer`, `Local\Composer` | `COMPOSER_HOME`, `COMPOSER_CACHE_DIR` | `node_nodered`, `vscode`, `databases` |
| `docker` | Docker Desktop & Containers | `Program Files\Docker\Docker`, `.docker`, `Local\Docker\wsl` | `DOCKER_CONFIG` | `dev_dotfiles` |
| `cpp_toolchain` | C/C++ (CMake / MinGW / MSYS2 / vcpkg) | `C:\msys64`, `C:\vcpkg`, `Program Files\CMake`, `Local\vcpkg` | `VCPKG_ROOT`, `MINGW_HOME` | `visual_studio`, `vscode` |
| `visual_studio` | Visual Studio IDE & Build Tools | `Microsoft Visual Studio\2022` (بما فيها `BuildTools`) & `2019`، `ProgramData\...\Packages\_instances` (`Pinned`)، `Windows Kits\10` (`Pinned`)، `Installer`، `Shared`، `Local/Roaming\VisualStudio` | `VSINSTALLDIR`, `VCINSTALLDIR`, `WindowsSdkDir`, `VCToolsInstallDir` | `dotnet`, `cpp_toolchain` + **تحذير `system_bound` (MSI)** |
| `jetbrains` | JetBrains IDEs | المجلدات الفعلية داخل `%APPDATA%\JetBrains\*` و`%LOCALAPPDATA%\JetBrains\*` و`Toolbox` | — | `java_jdk`, `python`, `dotnet`, `node_nodered` |
| `git_cli` | Git & GitHub CLI | `Program Files\Git`, `.gitconfig`, `Roaming\GitHub CLI`, `.ssh` | — | `dev_dotfiles` |
| `cursor_ide` | Cursor AI IDE | `Local\Programs\cursor`, `Roaming\Cursor\User`, `.cursor\extensions` | — | `vscode`, `dev_dotfiles` |
| `ruby` | Ruby & Gems | `C:\Ruby33-x64`, `C:\Ruby32-x64`, `.gem` | `GEM_HOME` | `vscode` |
| `databases` | Local DB Tools (PostgreSQL/MySQL/MongoDB/SQLite) | `Program Files\PostgreSQL`, `Program Files\MySQL`, `Roaming\pgAdmin` | `PGDATA` | `docker`, `php_web`, `dotnet` |
| `gamedev` | Game Dev Engines (Unity / Godot / Unreal) | `Program Files\Unity Hub`, `Roaming\UnityHub`, `Local\Unity\cache`, `Roaming\Godot` | — | `dotnet`, `visual_studio`, `cpp_toolchain` |
| `node_nodered` | Node.js & Node-RED | `npm-cache`, `Roaming\npm`, `.node-red`, `pnpm\store` | `NODE_PATH`, `NPM_CONFIG_CACHE`, `NPM_CONFIG_PREFIX`, `PNPM_HOME`, `NODERED_HOME` | `vscode`, `dev_dotfiles` |
| `python` | Python & Pip / Venv | `Local\pip\cache`, `Roaming\Python`, `Local\uv\cache` | `PYTHONPATH`, `PYTHONHOME`, `PIP_CACHE_DIR`, `UV_CACHE_DIR` | `vscode`, `dev_dotfiles` |
| `rust_cargo` | Rust & Cargo Toolchain | `.cargo`, `.rustup` | `CARGO_HOME`, `RUSTUP_HOME` | `vscode`, `dev_dotfiles` |
| `vscode` | Visual Studio Code | `.vscode\extensions`, `Roaming\Code\User`, `Roaming\Code\Cache` | `VSCODE_EXTENSIONS`, `VSCODE_APPDATA` | `flutter`, `node_nodered`, `python`, `rust_cargo` |
| `dev_dotfiles` | Developer Dotfiles & Terminal | `.gitconfig`, `.npmrc`, `Windows Terminal settings.json`, `PowerShell 5 & 7 $PROFILE`, `.android\debug.keystore` | — | — |

> **الترابط الديناميكي وضمانات النقل للبيئات (`apply_dynamic_android_studio_links` & `assess_stack_portability`):**  
> يتحقق المحرك بعد فحص جميع الوصفات: يربط `android_studio` و`visual_studio` بالبيئات الأخرى فقط إذا كانت مثبتة فعلياً على الجهاز؛ كما يحسب `assess_stack_portability` مستوى القابلية للنقل (`portable` | `relocatable_remap` | `system_bound`) ويحذر مبكراً من الحزم المرتبطة بـ MSI/Installer (`Visual Studio / Windows Kits` مع استخراج `visual_studio.vsconfig` عبر `build_vsconfig_json_for_visual_studio`)، أو `WSL2 vhdx` (`Docker Desktop` مع تلميح `wsl_export_hint`)، أو خدمات النظام (`PostgreSQL/MySQL/MongoDB`)، أو مسارات `pyvenv.cfg` (`Python venv`)، بينما يفصل تعريفات محاكي Android (`aehd.sys` / `intelhaxm.sys`) في تصنيف `android_emulator_driver` (`info` / `relocatable_remap`) عن `kernel_driver_anticheat` (`high` / `system_bound`)، ويستبعد مجلدات كاش مديري الحزم (مثل `Composer\files`) من `dev_dotfiles`.

### ب. التصنيف الذكي والأيقونات ورصد التشغيل الحي (`registry.rs` & `icons.rs`)
- **استخراج الأيقونات (`icons.rs`):**
  - استخراج مباشر لملفات `.png` عالية الدقة.
  - قراءة أعلى إطار دقة من ملفات `.ico` عبر مكتبة `ico` قبل التحويل إلى PNG.
  - استدعاء Win32 `PrivateExtractIconsW` بطلب أحجام متدرجة (`96px → 64px → 48px`) ثم `ExtractIconExW` كبديل احتياطي، مع تصغير مسبق الضرب بألفا (`resize_rgba_premultiplied`) لضمان حواف حادة بحد أقصى `96×96`.
- **رصد البرامج الشغالة (`collect_running_process_snapshot`):**  
  يلتقط قائمة العمليات النشطة لحظياً عبر `CreateToolhelp32Snapshot` و`QueryFullProcessImageNameW` ومطابقة اسم الملف التنفيذي أو مجلد التثبيت لتعيين `isRunning: true`.
- **التصنيف التلقائي (`classify_app_group`):**  
  يصنف كل برنامج مكتشف إلى: `games` | `system` | `dev` | `media_browsers` | `apps`.

### ج. مواصفات صيغة الحزمة الثنائية (`.clonebox` & `.exe` SFX)
- **الترويسة (`Header - 32 bytes`):** السلسلة السحرية `"CLONEBX1"`، رقم إصدار الصيغة، الأعلام (`FLAGS` للتشفير والضغط)، موقع وطول فهرس الكتل `index.json`.
- **ترويسة التشفير الاختيارية:** الملح (`16B PBKDF2 salt`) والـ Base Nonce (`12B`)؛ اشتقاق المفتاح يتم بـ **100,000 دورة `PBKDF2-HMAC-SHA256`** والتشفير بخوارزمية **`AES-256-GCM`** داخل كتل `CBXE` مع مسح المفاتيح من الذاكرة (`zeroize`).
- **الفهرس العشوائي (`index.json`):** يحفظ إزاحة البايت (`offset`) والطول المضغوط والأصلي والـ `SHA-256` لكل طبقة (`runtime`, `memory.<subkey>`, `cache`, `registry`, `env`, `shortcuts`, `icon`, `manifest.json`)، مما يتيح فك طبقة الكاش أو الذاكرة فقط دون قراءة كامل الأرشيف.
- **المثبّت الذاتي ومجلد المثبّت بأيقونة الحزمة (`Self-Extracting .exe` — `CBXSFX01` & `Installer Folder` — `v1.2.0`):**
  - يجمع `.exe` ذاتي التشغيل بين `clonebox-sfx-stub.exe` وبيانات `CLONEBX1` عبر `open_package_reader` و`PayloadSliceReader` ضمن سقف أمان **`MAX_EMBEDDED_SFX_BYTES = 3_800_000_000`** بايت (~`3.54 GiB`) لتفادي حد Windows PE (4 GB).
  - عند تجاوز هذا الحد (أو اختيار وضع `installer_folder`)، يُنتج المحرك مجلداً `<PackageName>/` مزوداً بأيقونة الحزمة (`package.ico` + `desktop.ini` بسمات Win32 `HIDDEN | SYSTEM` والمجلد `READONLY` عبر `apply_folder_icon_and_desktop_ini`) ويحتوي على `<PackageName>-Setup.exe` الخفيف + `<PackageName>.clonebox` (مع `visual_studio.vsconfig` عند تغليف Visual Studio).
  - يبحث `clonebox_sfx_stub.rs` و`main.rs` عن الملف المرافق (`find_companion_clonebox`) ليطلق CloneBox المثبّت على معالج الاستعادة أو يشغّل واجهة `CloneBox Setup` المستقلة مباشرةً، كما تتعرف `vault.rs` على مجلدات المثبّت الفرعية (`isInstallerFolder: true`) والحزم المتضخمة (`oversizeSfx: true`) وتتيح تحويلها بالبث المباشر دون إعادة ضغط عبر `convert_package_to_installer_folder`.

### د. مرجع أوامر Tauri IPC والأحداث (47 Command + 3 Events)

المسجّلة في `src-tauri/src/main.rs` والمغلّفة في `src/core/ipc/cloneboxApi.ts`:

- **الاكتشاف والبيئات والألعاب المخصصة (13):** `scan_installed_apps`, `scan_installed_apps_with_options`, `scan_dev_stacks`, `inspect_app_footprint`, `inspect_app_footprint_with_options`, `invalidate_discovery_cache`, `add_custom_dev_stack`, `remove_custom_dev_stack`, `probe_custom_app_source`, `add_custom_app`, `remove_custom_app`, `save_app_path_override`, `measure_path_size`.
- **الأرشفة والاستعادة والتحقق ومقدّر الضغط ومجلد المثبّت (11):** `pack_bundle`, `estimate_compression_profile` (يحسب `CompressionEstimateReport` و`CompressionTierEstimate` عبر اختبار معالج محلي مخزّن مؤقتاً بـ `OnceLock`), `inspect_package`, `verify_package_integrity`, `export_sfx_exe`, `convert_package_to_installer_folder`, `edit_package_bundle`, `preflight_restore`, `restore_bundle`, `health_check_stack`, `cancel_job`.
- **النقل والحذف وحارس العمليات (5):** `move_local_app`, `purge_app`, `purge_apps_batch`, `check_locking_processes`, `terminate_processes`.
- **الخزنة والسجلات والإعدادات (6):** `list_vault_packages`, `delete_vault_package`, `get_activity_logs`, `export_activity_logs`, `get_app_settings`, `save_app_settings`.
- **تكامل Windows وإدارة النافذة وSFX (12):** `get_system_drives`, `get_uac_status`, `restart_as_admin`, `get_uac_resume_state`, `get_file_association_status`, `set_file_association`, `send_desktop_notification`, `open_in_explorer`, `get_pending_open_package`, `get_sfx_bootstrap_info`, `show_main_window`, `hide_to_tray`.
- **أحداث البث المباشر (Events):**
  - `clonebox://progress` (`JobProgressEvent`) — بث حي لنسبة التقدم والسرعة والوقت المتبقي وشريط مهام Windows.
  - `clonebox://open-package` (`string`) — عند فتح حزمة `.clonebox` عبر النقر المزدوج أو سطر الأوامر وإيقاظ النسخة المفتوحة عبر `127.0.0.1:47839`.
  - `clonebox://navigate` (`string`) — للتنقل بين المسارات من الأحداث الأصلية.

---

## 4. البناء، الاختبار، واستكشاف الأخطاء (Build, Test & Troubleshooting)

### أوامر التحقق الكاملة
```powershell
# 1. فحص TypeScript
npx tsc --noEmit

# 2. اختبارات الواجهة وتدفقات المستخدم (Vitest + jsdom — 46 اختباراً عبر 9 ملفات في v1.2.0)
npm run test

# 3. بناء الواجهة (Vite)
npm run build

# 4. اختبارات Rust للوحدات + محاكاة E2E المعزولة (97 unit + 8 E2E = 105 اختبارات في v1.2.0)
cd src-tauri
cargo test --offline

# 5. تنظيف أصول الكود وتجهيز مشغل SFX منفرداً ثم بناء الحزمة النهائية والمثبتات (NSIS Setup + MSI) دون إنترنت
cargo clean --release -p clonebox
cargo build --offline --release --bin clonebox-sfx-stub
cd ..
npx tauri build -- --offline
```

> **ملاحظة بيئة البناء المغلقة (Offline Cargo):**  
> جميع التبعيات مخزنة ومقفلة محلياً في `src-tauri/Cargo.lock`. تمرير العلم `--offline` لـ `cargo` (و`npx tauri build --no-bundle -- --offline`) يمنع فشل الاتصال بـ `index.crates.io` في البيئات غير المتصلة أو المقيدة بالشبكة.

### حل المشكلات الشائعة
- **قفل الملفات أثناء النقل أو الاستعادة:** استخدم زر فحص العمليات المقفولة داخل معالج التغليف أو ناقل الأقراص لإغلاق العملية المستهلكة للمجلد عبر `Process Guard`.
- **الكتابة داخل `Program Files` أو `HKLM`:** إذا أظهر فحص `Preflight` طلب صلاحية المسؤول، اضغط زر **"إعادة التشغيل بصلاحيات المسؤول"** لإعادة تشغيل CloneBox أو CloneBox Setup بامتيازات مرتفعة واستئناف المعالج تلقائياً في الخطوة 3 بنفس المسارات والاختيارات.
- **إعادة عرض الشرح أو الجولة الإرشادية:** اضغط **"الدليل والجولة"** في الشريط العلوي أو انتقل إلى **الإعدادات ← الجولة الإرشادية والدليل المبسط**.
