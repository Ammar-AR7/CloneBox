<div align="center">
  <img src="docs/images/clonebox-hero-banner.jpg" alt="CloneBox Hero Banner" width="100%" />
  <br /><br />
  <img src="public/logo.png" alt="CloneBox Logo" width="96" />
  <h1>CloneBox</h1>
  <p>
    <strong>تطبيق سطح مكتب متكامل لتغليف واستنساخ ونقل واستعادة برامج Windows وبيئات التطوير البرمجية</strong><br />
    <em>Modular Windows Application &amp; Developer-Stack Packager, Migrator, and Restorer built with Tauri v2, Rust, and React 19</em>
  </p>

  <p>
    <img src="https://img.shields.io/badge/Version-v2.1.1-00A0FF?style=flat-square" alt="Version v2.1.1" />
    <img src="https://img.shields.io/badge/Platform-Windows%2010%20%2F%2011-00A0FF?style=flat-square&logo=windows" alt="Windows 10/11" />
    <img src="https://img.shields.io/badge/Core-Tauri%20v2%20%2B%20Rust-0E284D?style=flat-square&logo=rust" alt="Tauri v2 + Rust" />
    <img src="https://img.shields.io/badge/UI-React%2019%20%2B%20TanStack-00A0FF?style=flat-square&logo=react" alt="React 19 + TanStack" />
    <img src="https://img.shields.io/badge/Tests-61%20Vitest%20%2B%20155%20Rust%20Pass-10B981?style=flat-square" alt="61 Vitest + 155 Rust Tests Passing" />
    <img src="https://img.shields.io/badge/Docs-DOCUMENTATION.md-10B981?style=flat-square" alt="Documentation" />
  </p>

  <p>
    <a href="https://github.com/Ammar-AR7/CloneBox/releases/latest">
      <img src="https://img.shields.io/badge/%E2%AC%87%EF%B8%8F%20Download%20Latest%20Installer%20(NSIS%20%2F%20MSI)-00A0FF?style=for-the-badge&logo=windows" alt="Download Latest Release" />
    </a>
    &nbsp;
    <a href="https://github.com/Ammar-AR7/CloneBox/releases/latest">
      <img src="https://img.shields.io/badge/%F0%9F%93%A6%20Portable%20%26%20SFX%20Releases-0E284D?style=for-the-badge" alt="GitHub Releases" />
    </a>
  </p>

  <p>
    <a href="DOCUMENTATION.md">📘 الدليل والتوثيق الشامل (DOCUMENTATION.md)</a> •
    <a href="https://github.com/Ammar-AR7/CloneBox/releases/latest">🚀 أحدث الإصدارات (Releases)</a>
  </p>
</div>

---

## 🎯 الرؤية والفوائد (Product Vision & Benefits)

**CloneBox** يحل جذرياً معاناة إعادة تهيئة الأجهزة ونقل البرامج وبيئات العمل البرمجية في نظام Windows عبر صيغة حزم مفهرسة ذكية (`.clonebox`) تفصل بين ملفات التشغيل، الذاكرة والإعدادات، الكاش، والريجستري، مع واجهة واضحة تجمع بين البساطة لأي مستخدم والدقة التقنية للمبرمجين.

### المشكلات التي يعالجها CloneBox
| المشكلة التقليدية | كيف يعالجها CloneBox |
| :--- | :--- |
| **تبعثر ملفات البرامج** بين `Program Files` و`AppData` و`ProgramData` والريجستري والاختصارات | **محلل البصمة العميقة (Deep Footprint Analyzer):** يجمع تلقائياً مجلد التثبيت، بيانات الذاكرة، مفاتيح `HKCU`/`HKLM`، الاختصارات `.lnk`، ومتغيرات البيئة في لقطة واحدة مترابطة. |
| **تشعب بيئات التطوير** (`.NET`, `Java`, `Go`, `PHP`, `Docker`, `Flutter`, `Android Studio`, `Python`, `Rust`, `VS Code`, `JetBrains`...) | **21 وصفة مدمجة + بيئات مخصصة:** رصد دقيق بدون إيجابيات كاذبة، عرض المكتشفة فعلياً على جهازك افتراضياً، ربط تلقائي للمسارات الثقيلة والـ `ENV`، ودعم كامل لـ **Custom Dev Stacks**. |
| **صعوبة الفهم والمصطلحات المعقدة** مثل `NTFS Junction` و`ENV Remap` و`Cache Merge` | **جولة إرشادية تفاعلية + شرح ثنائي المستوى:** جولة Spotlight خطوة بخطوة، ودليل داخلي مبسط، وتلميحات `PlainTechHint` تشرح لكل مستخدم ما الذي سيحدث بلغة بسيطة مع قسم تقني اختياري قابل للطي للمطورين والذكاء الاصطناعي. |
| **جمود الحزم التقليدية** (فك الكل أو ترك الكل) | **التغليف والفك الطبقي (Modular Layers):** كتل مضغوطة ومفهرسة بشكل مستقل تسمح بفك التشغيل فقط، حقن الذاكرة فقط، تجاهل الكاش، أو **دمج الكاش فقط (Smart Cache Merge)**. |
| **مخاطر الفشل أو تلف الملفات أثناء النقل/الاستعادة** | **حماية شاملة قبل وأثناء وبعد التنفيذ:** `Preflight Guard`، `Dry-Run`، حارس العمليات المفتوحة، تراجع تلقائي (`Transactional Rollback`)، تحقق `SHA-256` لكل كتلة، وتشفير اختياري `AES-256-GCM`. |

---

## 🖼️ نظرة بصرية على المنظومة (Features Showcase)

<div align="center">
  <img src="docs/images/clonebox-features-showcase.jpg" alt="CloneBox Features & Architecture Showcase" width="100%" />
</div>

---

## ✨ المميزات الأساسية (Core Features)

### 1. المستكشف الذكي والفلاتر والأيقونات عالية الدقة (`Smart Discovery Engine`)
- **فلاتر ذكية للبرامج (`Smart App Filters`):** تصفية فورية بأزرار بعدّادات حية لعرض **الشغالة الآن (`Running Now`)** مع نقطة خضراء حية، **الألعاب (`Games`)**، **برامج النظام والتعريفات (`System`)**، **أدوات التطوير (`Dev Tools`)**، **المتصفحات والوسائط (`Browsers & Media`)**، و**البرامج الضخمة (`>500MB`)**.
- **أيقونات أوضح حتى `96×96` بكسل:** استخراج الأيقونات الحقيقية من `.png` / `.ico` (أعلى إطار دقة) وWin32 `PrivateExtractIconsW` (`96/64/48px`) مع تنعيم RGBA مسبق الضرب بألفا.
- **21 وصفة مدمجة لبيئات التطوير + فحص ضمان النقل + بيئات مخصصة (`DevStacks & Portability Guarantees`):**
  - يعرض تبويب **بيئات التطوير** افتراضياً البيئات **المكتشفة فعلياً على جهازك فقط (`Detected on This PC`)** مع إمكانية التبديل لعرض كل الـ 21 بيئة المدعومة، وبيان **مستوى ضمان النقل** لكل بيئة (`نقل حر 100%` | `نقل مضمون مع ربط ENV/Junction` | `مرتبط بالنظام/المثبّت MSI/WSL/Services`) مع تنبيهات يومية معرّبة ومبسطة (`portabilityMessages.ts`) وعبارة طمأنة للقراءة فقط وتفاصيل تقنية قابلة للطي لحزم مثل **Visual Studio (`.vsconfig` تلقائي)** و**Docker WSL2 (`wsl_export_hint`)** وقواعد البيانات المحلية، وفصل تعريفات محاكي Android (`aehd.sys` / `intelhaxm.sys` -> `android_emulator_driver`) عن `Anti-Cheat`، واستبعاد ضجيج الكاش غير المرتبط مثل `Composer\files` في `dev_dotfiles`.
  - **البيئات الـ 21 المدعومة:** `Flutter Complete Ecosystem`، `Android Studio & JDK / AVD`، `Android SDK & Gradle`، `Node.js & Node-RED`، `Python & Pip/uv`، `Rust & Cargo`، `Visual Studio Code`، `Developer Dotfiles & Terminal`، إضافةً إلى **`.NET SDK & NuGet`**، **`Java / JDK & Maven`**، **`Go (Golang)`**، **`PHP / Composer / Laragon / XAMPP`**، **`Docker Desktop & Containers`**، **`C/C++ (CMake / MinGW / MSYS2 / vcpkg)`**، **`Visual Studio IDE & Build Tools`**، **`JetBrains IDEs & Toolbox`**، **`Git & GitHub CLI`**، **`Cursor AI IDE`**، **`Ruby & Gems`**، **`Local DB Tools (PostgreSQL/MySQL/MongoDB)`**، و**`Game Dev Engines (Unity/Godot/Unreal)`**.
  - **بيئات التطوير المخصصة:** أضف أي بيئة عمل خاصة بك، عدّلها أو احذفها، انقلها بين الأقراص، أو غلّفها في `.clonebox`.
- **تخزين مؤقت دائم وفحص بصمة عميق (`Catalog/Footprint Cache + Engine Parsers` — `v1.1.0`):** حفظ الفهرس والبصمة على القرص (`catalog_cache.json` / `footprint_cache.json`) مع Diff سريع عبر `RegQueryInfoKeyW`، وقراءة ملفات Unity (`app.info`) وUnreal وElectron (`app.asar`) وGodot وPE `InternalName` ومفاتيح `App Paths`/`Services`/`CLSID`/`VirtualStore` وقاعدة ألعاب محلية مدمجة، مع شارات الثقة (`Confirmed` / `Probable` / `Possible`) وتقييم القابلية للنقل (`DPAPI` / `UWP` / `Drivers` / `Services` / `COM` / `MSI-Bound`).
- **تصنيف أمان نقل المسارات (`Relocation Safety`):** 🟢 آمن للنقل | 🟡 آمن مع تحديث `ENV`/الريجستري | 🔴 مثبّت في مساره.

### 2. واجهة مريحة، جلسات عمل مستمرة، وجولة تعريفية
- **قائمة جانبية وشريط علوي ثابتان:** التمرير يحدث داخل محتوى الصفحة فقط (`#clonebox-main-scroll`) دون تحرك القائمة الجانبية.
- **شريط تقدم علوي قابل للنقر، إصدار ديناميكي (`v1.2.0`)، وجلسات مستمرة (`Persistent Job Sessions`):** تستمر عمليات التغليف والاستعادة في العمل بسلاسة عند التنقل بين الصفحات، ويمكنك النقر على مؤشر العملية في الشريط العلوي للعودة فوراً إلى شاشة التقدم أو الضغط مباشرةً على زر **إلغاء**، مع نافذة حماية (`UAC Guard Modal`) تمنع فقدان العملية الجارية إذا طلبت التبديل لصلاحيات المسؤول أثناء التنفيذ، وعرض موحّد للإصدار الديناميكي (`APP_VERSION`) في `AppShell` ولوحة الإعدادات.
- **جولة إرشادية تفاعلية (`Guided Tour`) + الدليل المبسط:** جولة سريعة أو كاملة تسلط الضوء على كل شاشة مع إمكانية إعادة تشغيلها في أي وقت من الشريط العلوي أو الإعدادات، إضافةً إلى شروحات يومية مبسطة داخل المعالجات مع تفاصيل تقنية قابلة للفتح عند الحاجة.

### 3. التغليف الطبقي الآمن ومعالج توجيه المسارات وناقل الأقراص وتكامل Windows
- **إضافة البرامج والألعاب المحمولة وفحص التخزينات العميق (`Portable App/Game Discovery` — `v1.0.4`):**
  - أضف أي لعبة منقولة أو برنامج محمول (Portable) غير مثبت عبر **الاختيار المزدوج (`EXE` أو `مجلد`)**، فيستخرج المحرك الأيقونة وبيانات Win32 `VersionInfo` وبصمات الألعاب (`Steam AppID`، `Unreal`، `Unity`، `Goldberg`، `CODEX/RUNE`، `EMPRESS`، `TENOKE`، `FLT`، `OnlineFix`)، ويبحث تلقائياً في **`Saved Games` و`Documents`/`My Games` و`OneDrive` و`LocalLow` و`Public\Documents` ومجلدات الحفظ المحلية داخل اللعبة ومفاتيح الريجستري** (`HKCU\Software` / `HKLM\Software`).
- **محرر مسارات الذاكرة والكاش التفاعلي والتخصيص المستقل لكل برنامج (`v1.0.4`):**
  - عدّل أي مسار ذاكرة خاطئ، أو استبعد مساراً تلقائياً، أو أضف عدة مسارات ذاكرة/حفظ/كاش لأي برنامج أو لعبة في الخطوة 2 (`StepLayers`) مع حفظ التعديلات وتمريرها للتوكنات (`{{SAVED_GAMES}}`، `{{DOCUMENTS}}`، `{{PUBLIC_DOCUMENTS}}`، `{{LOCALAPPDATA_LOW}}`) عند الفك.
  - تخصيص مستقل **لكل برنامج على حدة (`AppLayerSelection`)** في نفس الحزمة أو الاستعادة: يمكنك اختيار برنامج (1) **كامل (تشغيل + ذاكرة + كاش)** وبجانبه برنامج (2) **ذاكرة فقط** مع دقة حسابات المساحة وفحص الصلاحيات (`UAC`).
- **تغليف وفك متوازيان بنسبة 100% من المعالج + فحص مساحة القرص الهدف ومؤقت رقمي ثابت (`Parallel Turbo Bounded-RAM Pack & Restore` — `v1.0.4`):**
  - تقسيم الكتل الكبيرة تلقائياً إلى أجزاء (`<= 16 MiB`) تُضغط وتُشفّر (أو تُفك وتُتحقق `AES-GCM` + `SHA-256`) **بالتوازي على كافة أنوية المعالج (Turbo CPU Mode — 100% Cores)** مع تجاوز تلقائي ذكي للملفات غير القابلة للضغط (`64 KB` Probe -> `CODEC_RAW`) وتفعيل تحسين `opt-level = 3` لمكاتب الضغط والتشفير، مع حد ذاكرة RAM آمن (`ParallelByteBudget`) وكتابة متسلسلة حتمية للقرص دون استخدام `C:\Temp`.
  - **فحص مسبق صارم لمساحة القرص الهدف في التغليف والاستعادة (`[INSUFFICIENT_DISK_SPACE]`)**: يمنع البدء عند نقص المساحة، ويعطل زر بدء الاستعادة في الخطوة 3 تلقائياً، كما يخزن ملفات التراجع المؤقتة (`RollbackState`) على القرص الوجهة نفسه (بدلاً من ملء `C:\Temp`)، مع مؤقت رقمي ثابت (`MM:SS` / `HH:MM:SS`) لا ينعاد عند التنقل بين الصفحات.
- **الالتقاط الكامل لذاكرة البرامج (`Lossless AppData Memory Capture` — `v1.0.2`):** يفصل محرك الاكتشاف مجلدات الكاش والسجلات (`cache/`، `logs/`) في طبقة الكاش مع الاحتفاظ تلقائياً بجميع ملفات الإعدادات وقواعد البيانات الجذرية (`settings.ini`, `db.sqlite`, `.json`) والمجلدات المخصصة (`backup/`, `Mozilla/`) داخل طبقة الذاكرة دون إسقاط أو تكرار، كما يتعرف على الصيغ الخالية من المسافات وأسماء الناشرين المركبة.
- **التغليف الطبقي الآمن، مجلد المثبّت بأيقونة الحزمة، وحد الـ `.exe` الآمن (`v1.2.0`):** فصل `runtime`، `memory.<subkey>`، `cache`، `registry`، `env`، `shortcuts` بضغط غير فاقد (`Lossless`: `flate2` `1–9` و`brotli` `10–19`)، وتشفير اختياري `AES-256-GCM`. يتيح المعالج **4 أوضاع للإخراج (`PackOutputMode`)**: حزمة **`.clonebox` فقط** | ملف **`.exe` ذاتي التشغيل فقط** (تمريرة واحدة مباشرةً دون ملف `.clonebox` وسيط لتوفير **50% من مساحة القرص** المؤقتة وبحجم مثبّت مصغّر) | **كلاهما** | أو **مجلد مثبّت بأيقونة الحزمة (`installer_folder`)**. وعند تجاوز الحجم **سقف Windows PE الآمن (`3,800,000,000` بايت / ~`3.54 GiB`، وحارس مسبق عند `3.5 GiB` في الواجهة)**، يُعاد توجيه `exe_only` و`both` تلقائياً (`oversizeSfxRerouted`) إلى مجلد `<PackageName>/` مزوّد بأيقونة الحزمة (`package.ico` + `desktop.ini`) يضم `<PackageName>-Setup.exe` الخفيف + `<PackageName>.clonebox` المرافق (و`visual_studio.vsconfig` عند الحاجة). كما تتدفق نسبة التقدم الحي لحظياً داخل الكتل الضخمة (`~512 KB`) مع إظهار **الحجم المضغوط الناتج المتوقع والفعلي** وعزل كل جزء رقمي ووحدة زمنية (`RTL/BiDi`) بدقة تامة.
- **معالج التثبيت المرئي الموحد والإنقاذ بنقرة واحدة (`Standalone Setup + Companion & 1-Click Rescue` — `v1.2.0`):**
  - عند تشغيل ملف **`.exe` (`CBXSFX01`)** أو **`<PackageName>-Setup.exe` المرافق** لملف `.clonebox` بالنقر المزدوج (دون نافذة موجه أوامر سوداء!)، يفتح **كنافذة تثبيت مرئية مستقلة خاصة بالبرنامج فقط** بشعار CloneBox الرسمي ومنطقة تمرير مستقلة وأزرار تنقل مثبتة في الأسفل (أو يمرّر الحزمة مباشرة لمعالج الاستعادة عند توفر CloneBox)، مع تحديث أيقونة ملف الـ `.exe` والمجلد تلقائياً بـ **أيقونة البرنامج المغلّف** (أو **أكبر برنامج حجماً** عند تغليف عدة برامج) عبر موارد Win32 PE (`RT_GROUP_ICON` / `RT_ICON`) قبل ذيل `CBXSFX01` دون الحاجة لتثبيت CloneBox مسبقاً على الجهاز (مع بديل Win32 GUI عند غياب WebView2).
  - يتيح وضع **التثبيت الكامل السريع** أو **`تخصيص كامل (Customise)`** لتحديد/إلغاء تحديد التشغيل والذاكرة والكاش، وتغيير مسارات **مجلد التثبيت** و**ملفات الذاكرة (`AppData`)** و**الكاش الثقيل** إلى أي قرص (`D:` / `E:`) مع إنشاء **روابط `NTFS Junction` وتحديث `ENV` والريجستري تلقائياً** في كلٍ من المثبّت الذاتي والبرنامج الأساسي، وحماية البرامج المثبتة مسبقاً أو الشغالة حالياً (`existingApps`).
  - **استئناف تلقائي بعد إعادة التشغيل كمسؤول (`Seamless UAC Elevation Resume` — `v1.0.3`):** عند النقر على **«إعادة التشغيل بصلاحيات المسؤول»** داخل خطوة فحص الجاهزية (`Preflight`) في معالج الاستعادة أو `CloneBox Setup` (أو في ناقل الأقراص والحذف النظيف)، يتم حفظ الحالة كاملة واستئنافها فورياً في نفس الخطوة (`Step 3`) وبكافة المسارات والاختيارات مع تشغيل `Preflight` تلقائياً دون إعادة التعيين.
  - تتعرف **خزنة الحزم (`Box Vault`)** ومعالج الاستعادة على ملفات `.exe` المستقلة (`isStandaloneSfx`)، ومجلدات المثبّت الفرعية (`isInstallerFolder`)، والحزم المتضخمة (`oversizeSfx` > `3.8 GB`) مع زر **«تحويل إلى مجلد مثبّت آمن»** بنقرة واحدة (`convert_package_to_installer_folder`) دون إعادة ضغط.
- **مقدّر الضغط المعايَر بالمعالج وبث ETA/% الحي:** يقيس قدرات معالجك فعلياً عبر اختبار مصغّر (`estimate_compression_profile`) ليعرض قبل بدء التغليف **الحجم المضغوط المتوقع والوقت التقريبي** لكل من `Fast (3)` و`Balanced (9)` و`Ultra (17)`، مع بث حي لنسبة الإنجاز (`%`)، نسبة الضغط، الحجم المضغوط الناتج، والوقت المتبقي (`etaSeconds`).
- **محرر الحزم التدريجي بعد التغليف (`Incremental Package Editor` — `v1.1.0`):** عدّل أي حزمة `.clonebox` أو `.exe` ذاتي التشغيل مباشرةً من **خزنة الحزم** لإضافة أو إزالة أو استبدال طبقات الذاكرة والكاش والتشغيل والريجستري ومتغيرات البيئة (وإعادة تعيين التشفير)، مع نسخ الكتل غير المعدلة كما هي (`raw copy`) دون إعادة تغليف من الصفر.
- **بث ملفات صفري الاستهلاك للرام + حزم `.clonebox` قابلة للاستعادة بالكامل في الحذف المتعدد (`v1.1.0`):** تقطيع الملفات الضخمة (`>= 16 MiB`) على شكل `ENTRY_TYPE_FILE_CHUNK`، حفظ الروابط الرمزية الداخلية (`ENTRY_TYPE_SYMLINK`)، التحقق بعد الفك من مكتبات PE DLL المفقودة (`VCRUNTIME140.dll` إلخ)، ودعم الحذف النظيف المتعدد (`Batch Clean Purge`) لكل البرامج دون بتر القائمة مع إنشاء نسخة `.clonebox` احتياطية كاملة في مسار مخصص أو الخزنة.
- **ناقل الأقراص المحلي والحذف النظيف:** نقل البرامج ومجلدات الكاش الثقيلة بين الأقراص (`C:` ← `D:`) عبر `NTFS Directory Junction` أو تحديث الريجستري و`ENV` مع تحقق `SHA-256`، وحارس العمليات المقفولة (`Process Guard`). يتضمن **الحذف النظيف (`Clean Purge`)** وحماية التحديد المتعدد وفحص `UAC` + رصد `[ADMIN_REQUIRED]` مع زر رفع صلاحيات بنقرة واحدة.
- **تكامل Windows الأصلي:** منع فتح التطبيق أكثر من مرة (`Single Instance IPC 127.0.0.1:47839`)، ربط امتداد `.clonebox`، شريط التقدم على شريط المهام (`ITaskbarList3`)، صينية النظام (`System Tray`)، إشعارات `WinRT`، والرفع الذكي لصلاحيات `UAC` مع نافذة حماية تمنع مقاطعة العمليات النشطة.

### 4. منظومة `v1.3.0 → v2.0.0`: العقود، المتصفحات، الفك والحذف الذكي، ودرع الأمان
- **مستعيد عقود النظام واختبارات الدخان الحقيقية (`archive/contracts.rs`):**
  - استعادة أوفلاين كاملة لتكامل **`Rust + Visual Studio 2022 + Windows Kits/SDK`** عبر حفظ `C:\ProgramData\Microsoft\VisualStudio\Setup` (مصنّف `Pinned`)، وتسجيل COM DLLs (`regsvr32.exe /s` لـ `x64` و`x86` من `System32`/`SysWOW64`)، والكتابة المزدوجة في الريجستري (`KEY_WOW64_64KEY` و`KEY_WOW64_32KEY`) لمفاتيح `KitsRoot10` و`Microsoft SDKs\Windows\v10.0` باكتشاف ديناميكي لأحدث إصدار SDK فعلي يحتوي على `um\x64\kernel32.lib`.
  - **اختبارات دخان حقيقية (`run_smoke_tests`)** بعد الاستعادة: فحص فعلي لبناء وربط `rustc` (`fn main(){}` في `%TEMP%` مع تنظيف تلقائي)، فحص `vswhere.exe`، `python`/`pip`، `node`/`npm`، `flutter`+متغيرات البيئة، `dotnet`، `java`، و`go`.
  - زر **«إصلاح تلقائي لعقود النظام» (`auto_repair_os_contracts`)** بنقرة واحدة لإعادة تطبيق العقود دون إعادة فك الأرشيف.
- **مراجعة الوصفات الـ 21 والحكم الصادق على القابلية للنقل (`PortabilityVerdict` + `tokens.rs`):**
  - تقييم شفاف قبل التغليف لكل بيئة وبرامج مختارة يتضمن **مستوى الثقة** (`high` 95–100% | `medium` 75–90% | `low` <50%)، والتوصية (`recommended` / `recommended_with_notes` / `not_recommended_raw`)، وقائمة واضحة بـ **«ما سيعمل تلقائياً / القيود أو الخطوات الإضافية»**.
  - إعادة كتابة المسارات تلقائياً عند النقل في `archive/tokens.rs` لملفات **`.android\avd\*.ini`** (`path=`, `path.rel=`)، و**`pyvenv.cfg`** (`home`, `executable`, `command`)، وملف إضافات **VS Code / Cursor `extensions.json`** (`location.path`, `fsPath`, `external` مع ترميز `file:///`) مع استثناء Firefox `extensions.json`.
- **الخطوة 2 من معالج الاستعادة — المسارات الأساسية أولاً (`Step2HeavyPaths`):**
  - عرض **مسارات تثبيت البرامج الأساسية (Runtime Install Paths)** بارزةً ومفتوحة دائماً في أعلى الشاشة مع اختيار القرص والمساحة الحية، بينما جُمِعت التفاصيل العميقة والمتقدمة (`AppData`، مجلدات الكاش، معاينة `ENV`، مفاتيح `NTFS Junction`/الاختصارات) داخل قائمة قابلة للطي (`Accordion`) مطوية افتراضياً في وضعي `full` و`custom` ومفتوحة تلقائياً في `memory_only` و`cache_merge` مع شارات العدادات والتعديلات النشطة.
- **الفك والحذف الاختياري لتوفير المساحة (`ArchiveCleanupMode`):**
  - **`keep` (افتراضي):** الإبقاء على ملف الحزمة آمناً.
  - **`delete_after_success`:** حذف ملف `.clonebox` تلقائياً فقط بعد اكتمال الفك والتحقق بنجاح مع إبقاء التراجع (`Rollback`) سليماً وتجنب حذف ملفات `.exe` SFX النشطة.
  - **`streaming_reclaim` (NTFS/ReFS Sparse):** تحرير المساحة تدريجياً أثناء الفك عبر `FSCTL_SET_SPARSE` وتفريغ النطاقات المحاذاة داخلياً عند حد `64 KiB` (`FSCTL_SET_ZERO_DATA`) بعد استخراج والتحقق من كل كتلة — مع إظهار **ذروة المساحة المطلوبة والتوفير المتوقع**، وتحذير أحمر صريح + خانة تأكيد إجبارية (لأن انقطاع الكهرباء يتلف الأرشيف الأصلي ويعطّل `Rollback`)، وتعطيل تلقائي على `FAT32`/`exFAT` أو عند تشغيل `.exe` SFX.
- **محرك بروفايلات وحسابات المتصفحات (`discovery/browsers.rs`):**
  - دعم **Chrome وEdge وBrave وOpera / Opera GX وVivaldi وFirefox** بقراءة الأسماء الحقيقية وإيميلات الحسابات، وفصل **ملفات التشغيل / ذاكرة البروفايل / مجلدات الكاش** (وإزالة خطأ تصنيف `key4.db` كـ DPAPI في `footprint.rs`).
  - تصنيف صادق للتشفير دون أي محاولة لتجاوز أو فك App-Bound: **`firefox_portable_nss`** (محمول 100% بين الأجهزة) مقابل **`chromium_dpapi_v10`** و**`chromium_app_bound_v20`** (يعمل على نفس الجهاز، ويتطلب إعادة تسجيل دخول على جهاز جديد مع خيار إرفاق **`Passwords.csv`** مشفراً بـ `AES-256-GCM` وروابط التصدير السريعة).
  - **تحقق ما بعد الاستعادة (`BrowserVerificationResult`):** شارات واضحة (`PortableReady` / `SameMachineReady` / `ReloginRequired` / `MissingProfile`) وفحص وجود المفضلة والإضافات والسجل والكوكيز وبيانات الدخول.
- **درع الحذف النظيف وشبكة الأمان للنظام (`safety.rs`):**
  - **Clean Purge Shield:** إخفاء ومنع حذف مكونات نظام Windows والتعريفات (`NVIDIA`/`AMD`/`Intel`/`Realtek`...) والمكتبات الأساسية (`VC++ Redist`, `.NET Runtime`, `Edge`/`WebView2`, `DirectX`, `OpenAL`, `Vulkan`) وبرامج الحماية (`Defender`, `Avast`, `Kaspersky`...) وتطبيق `CloneBox` نفسه، وقفل تطبيقات `system_bound` (مثل `SQL Server`, `Hyper-V`, `WSL`, `VirtualBox`, `VMware`, `Visual Studio Core`) مع زر **«تشغيل مزيل ويندوز الرسمي»** (`launch_official_uninstaller`)، وحظر الجذور غير الآمنة (`C:\`, `C:\Windows*`, `C:\Program Files`, `Users\<user>`, `AppData`, `Documents`, `Desktop`, `Downloads`, `Public`, `WindowsApps`) برمز `[SYSTEM_PROTECTED_APP]` / `[UNSAFE_DELETE_ROOT]` قبل أي لمس للملفات.
  - **نقطة استعادة Windows (`create_system_restore_point`):** إنشاء اختياري قبل الاستعادة (أو يدوياً من الإعدادات) عبر `Checkpoint-Computer` مع رسائل عربية/إنجليزية لحالات عدم وجود صلاحية مسؤول أو حد الـ 24 ساعة أو تعطيل الخدمة.
  - **لقطات متغيرات البيئة الدائمة (`ENV Snapshots`):** حفظ تلقائي ويدوي في `%LOCALAPPDATA%\CloneBox\env_backups\` بصيغتي **JSON + ملف `.reg` v5.00** للاستعادة المزدوجة في الطوارئ (مع الاحتفاظ بآخر 20 لقطة)، وعارض فروقات (`diff_env_backup`) واستعادة بنقرة واحدة (`restore_env_backup`) مع `WM_SETTINGCHANGE` ومُنقّي/مدمج `PATH` (`deduplicate_and_sanitize_path` / `merge_path_lists`).

### 5. جديد `v2.1.0`: أتمتة Flutter الكاملة، الكشف الثلاثي الصارم، الواجهة الهادئة، التحديثات التلقائية، وتطبيقات المتجر
- **أتمتة بيئة Flutter الكاملة + إصلاح Rust وPython وPHP/.NET/Java (`archive/contracts.rs` + `tokens.rs`):**
  - `repair_flutter_ecosystem`: يكتشف تلقائياً `FLUTTER_ROOT` و`ANDROID_HOME`/`ANDROID_SDK_ROOT` و`JAVA_HOME` (مع بديل Android Studio `jbr`) و`PUB_CACHE` و`GRADLE_USER_HOME` و`ANDROID_USER_HOME` و`CHROME_EXECUTABLE`، ويحدّث `HKCU\Environment` و`PATH` (منقّى مع `WM_SETTINGCHANGE`)، وينفّذ `git config --global --add safe.directory` لتفادي خطأ `dubious ownership` بعد الفورمات، وأوامر `flutter config --android-sdk/--jdk-dir/--android-studio-dir`، ويتحقق من `licenses/` دون تزييف.
  - **`flutter doctor -v` المدمج:** يحلّل `smoke_check_flutter_doctor` مخرجات الفحص إلى نتائج `SmokeTestCheckResult` قابلة للإصلاح التلقائي.
  - **`repair_rust_ecosystem` و`repair_python_venv_launchers`:** إصلاح تلقائي لـ `CARGO_HOME`/`RUSTUP_HOME`/`PATH` وعقود VS COM/SDK، وترقيع ترويسات `#!` داخل `Scripts\*.exe` في بيئات Python venv.
  - **مُعيدو كتابة جدد في `tokens.rs`:** `local.properties` (بترميز Java `.properties` الهارب)، `.flutter_settings`، `php.ini`، `NuGet.Config`، وMaven `settings.xml`.
- **الكشف الثلاثي الصارم للبيئات الـ 21 (`discovery/recipes.rs` — صفر إيجابيات كاذبة):**
  - يفصل كل وصفة بدقة إلى **`detected`** (SDK/CLI حقيقي موجود فعلاً)، أو **`partial`** (ملفات متبقية/ناقصة فقط مثل `.android\debug.keystore` بدون Android SDK مع ملاحظة `detectionNote` واضحة)، أو **`not_detected`**.
- **واجهة بيئات التطوير الهادئة، نافذة التفاصيل، ودليل + برومبت AI (`DevStacksGrid` + `DevStackDetailsModal`):**
  - بطاقات مدمجة ومريحة بشارة حالة واحدة فقط، وصف عربي مختصر من سطر واحد، إخفاء صفوف `0 بايت`، وفلتر **`ملفات متبقية (ناقصة)`** مستقل عن **`مكتشفة`**.
  - نافذة **`DevStackDetailsModal`** تعرض شريط قائمة فحص Flutter الكاملة، وخطوات PowerShell قابلة للنسخ، وزر **«نسخ برومبت للذكاء الاصطناعي»** (متاح أيضاً داخل `Step4Execution` عند فشل أي اختبار دخان).
- **تمرير موحّد وكثافة عرض أعلى بـ 1.5× في جدول البرامج (`InstalledAppsTable.tsx`):**
  - إزالة حاوية التمرير الداخلية المزدوجة وربط `useVirtualizer` مباشرةً بالتمرير الرئيسي `#clonebox-main-scroll` مع ترويسة ثابتة (`sticky`) وصفوف مدمجة بارتفاع ~`62px` لعرض قرابة 1.5× عدد البرامج في نفس المساحة.
- **فاحص التحديثات التلقائي الاختياري من GitHub (`src-tauri/src/updater.rs`):**
  - فحص دوري بالخلفية لإصدارات `Ammar-AR7/CloneBox` (الافتراضي كل `30` دقيقة، قابل للتخصيص `15–1440` دقيقة أو التعطيل من الإعدادات)، عبر `curl.exe` المدمج في Windows بدون مكتبات إضافية، مع **التحقق من `SHA-256`** قبل تشغيل المثبّت، وشريط علوي رشيق + Toast + إشعار سطح مكتب.
- **اكتشاف وتثبيت تطبيقات Microsoft Store / MSIX / UWP بأمان (`discovery/store_apps.rs` + `run_store_install_command`):**
  - رصد تلقائي عبر `Get-AppxPackage` مع دمج ومنع تكرار في المستكشف، وفصل نظيف لبيانات المستخدم تحت `%LOCALAPPDATA%\Packages\<PFN>` (**الذاكرة:** `LocalState`/`RoamingState`/`LocalCache`/`Settings` مقابل **الكاش:** `AC`/`TempState`/`INetCache`)، دون المساس بصلاحيات `TrustedInstaller` أو `WindowsApps` DRM.
  - أثناء الاستعادة (`Step3Preflight.tsx`)، يُفحص وجود تطبيقات المتجر تلقائياً: إذا كان مثبّتاً تُستعاد بياناته وإعداداته فقط، وإذا كان غير مثبّت تظهر بطاقة **«تثبيت تلقائي الآن (`winget`)»** مع كونسول مخرجات حي (`clonebox://store-install-log`) وأمر آمن قابل للنسخ وإعادة فحص تلقائية عند النجاح.
- **التغطية العميقة لبرامج الذكاء الاصطناعي والـ IDEs وإضافاتها (`discovery/footprint.rs`):**
  - **`discover_ai_desktop_extra_layers`:** يلتقط المحادثات، `brain`، القواعد، السكربتات، المهارات، وإعدادات الـ MCP لـ **Antigravity** (`.gemini\antigravity` مع فصل `crashes/` ككاش + `.gemini\config` + `%APPDATA%\Antigravity`)، و**Gemini Desktop** (`%APPDATA%\Gemini` + `%LOCALAPPDATA%\Google\Gemini\Config` + `.gemini\config`)، و**Claude Desktop / Code** (`.claude` + `.claude.json` + `%APPDATA%\Claude`)، و**ChatGPT / Codex** (`.codex` + `ChatGPT`/`OpenAI`)، و**Cursor / Windsurf / Ollama / LM Studio** (شاملة نسخ Microsoft Store!).
  - **`discover_ide_extra_layers`:** عند اختيار أي IDE من جدول البرامج المثبتة يلتقط تلقائياً الإضافات والإعدادات واختصارات المفاتيح و`snippets` و`mcp.json` لـ **VS Code / Insiders / VSCodium** (`.vscode` + `Code\User`)، و**Antigravity IDE** (`.antigravity`)، و**JetBrains** (`PyCharm`/`IntelliJ`/`WebStorm`/`CLion`/`Rider`/`GoLand`/`PhpStorm`/`DataGrip`/`RustRover`/`RubyMine`)، و**Android Studio**، و**Zed**، و**Sublime Text**.
- **درع حماية مفاتيح الريجستري (`is_safe_delete_registry_key` في `safety.rs` و`mover.rs`):**
  - يحجب الحذف النظيف لأي مفتاح ريجستري نظامي أو مشترك حساس (جذور `HKLM`/`HKCU`/`SOFTWARE`/`Classes`/`Services`/`Control`/`Environment`/`Microsoft\Windows` — مع السماح فقط بمفاتيح البرامج المحددة مثل `Uninstall\<App>`) برمز `[SYSTEM_PROTECTED_APP] [UNSAFE_REGISTRY_KEY]`.

> للتفاصيل المعمارية الكاملة ومواصفات الصيغة الثنائية وجدول الـ 59 أمر IPC راجع [**DOCUMENTATION.md**](DOCUMENTATION.md).

- **تحسينات `v2.1.1`:**
  - **إصلاح فلترة المسارات في الخطوة 2 من الاستعادة (`Step2HeavyPaths.tsx`):** إخفاء المجلدات الثقيلة ومتغيرات البيئة غير المرتبطة بالبرامج أو الطبقات المختارة في الأوضاع غير الكاملة (`custom` / `cache_merge` / `memory_only`) مع منع تكرار مسارات الذاكرة وإضافة هامش سفلي `pb-24`.
  - **أيقونات العلامات الرسمية الخفيفة لكل الـ 21 بيئة تطوير (`devStackIcons.tsx`):** أيقونات SVG ملونة مدمجة محلياً في `DevStacksGrid` و`DevStackDetailsModal` بدون أي تحميل خارجي.
  - **استئناف تلقائي شامل عند التحويل لصلاحيات المسؤول (`UAC`):** ربط زر «صلاحيات المسؤول» في الشريط العلوي (`AppShell.tsx`) بمرجع `uacResumeProvider` في `useJobStore.ts` لحفظ كامل حالة معالج الاستعادة/التغليف/المستكشف/ناقل الأقراص وموضع التمرير واستعادتها تلقائياً بعد إعادة التشغيل كمسؤول.

> **سجل الاختبارات المُتحقَّق منها في `v2.1.1`:** **`216`** اختباراً ناجحاً بصفر أخطاء وصفر تحذيرات (`61` اختبار Vitest عبر `11` ملفاً + `155` اختبار Rust = `145` اختبار وحدة في `clonebox_lib` + `1` اختبار `clonebox` + `9` محاكاة E2E معزولة في `simulation_e2e`) مع اجتياز `npx tsc --noEmit` و`npm run build`.

---

## 🛠️ البنية التقنية (Tech Stack)

| الطبقة | التقنيات المستخدمة |
| :--- | :--- |
| **Desktop Core** | Tauri `2.x`, Rust (`edition 2021`), `windows 0.62`, `winreg 0.56`, `tokio` |
| **Discovery & Graphics** | Win32 Registry + `Toolhelp32` + `PrivateExtractIconsW`, `png`, `ico` |
| **Archive & Security** | `flate2`, `brotli`, `ring` (`AES-256-GCM` + `PBKDF2-HMAC-SHA256`), `sha2`, `zeroize`, `walkdir`, `glob` |
| **Frontend Framework** | React `19`, TypeScript `5.7`, Vite `8`, Tailwind CSS `3.4`, Lucide Icons |
| **State & Data** | `@tanstack/react-router`, `@tanstack/react-query`, `@tanstack/react-table`, `@tanstack/react-virtual`, `zustand`, `zod` |
| **Testing** | `vitest` + `jsdom` (Frontend Unit & Flow Simulations), `cargo test` (Rust Unit + Isolated E2E Simulations) |

---

## 🚀 التشغيل، الاختبار، والبناء (Getting Started)

```powershell
# التثبيت والتشغيل التطويري
npm install
npm run tauri dev

# التحقق من الأنواع، الاختبارات، والبناء
npx tsc --noEmit
npm run test
npm run build

# اختبارات Rust + بناء مشغل SFX وبناء النسخة التنفيذية (Offline-safe)
cd src-tauri
cargo test --offline
cargo build --offline --release --bin clonebox-sfx-stub
cd ..
npx tauri build --no-bundle -- --offline
```

تُنتج الملفات التنفيذية النهائية في:
- `src-tauri/target/release/clonebox.exe`
- `src-tauri/target/release/clonebox-sfx-stub.exe`
