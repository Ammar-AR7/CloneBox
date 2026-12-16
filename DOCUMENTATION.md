# 📘 CloneBox v1.0.0 Technical & User Documentation (التوثيق الشامل لمشروع CloneBox)

> **توثيق مزدوج المستوى (Dual-Layer Documentation):**  
> يشرح هذا الدليل **كل ميزة في CloneBox بلغة عربية/إنجليزية مبسطة** تناسب أي مستخدم، متبوعةً بـ **المواصفات التقنية الكاملة** (البنية المعمارية، أوامر IPC، صيغة الملفات الثنائية `.clonebox`، ووصفات التطوير) للمبرمجين ووكلاء الذكاء الاصطناعي.

---

## 1. نظرة عامة وهندسة المشروع (Architecture Overview)

يتكوّن **CloneBox** من طبقتين رئيسيتين تفصلان منطق النظام والملفات الحساسة (Rust Backend) عن واجهة المستخدم التفاعلية (React 19 + TypeScript Frontend) عبر جسر Tauri v2 الآمن:

```text
e:\Projects\Desktop\CloneBox
├── src-tauri/                         # نواة Rust وخدمات Windows الأصلية
│   ├── Cargo.toml                     # clonebox_lib + clonebox + clonebox-sfx-stub
│   └── src/
│       ├── main.rs                    # التهيئة، Single Instance (127.0.0.1:47839)، System Tray، 33 أمر IPC
│       ├── models.rs                  # النماذج المشتركة (InstalledApp, DevStack, CustomDevStack, PackConfig...)
│       ├── desktop.rs                 # Win32: ITaskbarList3, UAC, File Association, WinRT Toast, Single-Instance
│       ├── process_guard.rs           # Toolhelp32 + Windows Restart Manager + إغلاق العمليات المقفولة
│       ├── mover.rs                   # نقل الأقراص عبر NTFS Directory Junction أو Registry/ENV Remap + Clean Purge
│       ├── vault.rs                   # فهرسة الخزنة، سجل النشاط الدائم JSON/CSV، الإعدادات والبيئات المخصصة
│       ├── bin/clonebox_sfx_stub.rs   # مشغل التثبيت الذاتي المستقل (.exe) بلاحقة CBXSFX01
│       ├── discovery/                 # محرك الاكتشاف الذكي
│       │   ├── registry.rs            # مسح Uninstall (HKLM/WOW6432Node/HKCU)، التصنيف الذكي، رصد التشغيل الحي
│       │   ├── icons.rs               # استخراج الأيقونات بدقة تصل إلى 96×96 RGBA PNG
│       │   ├── recipes.rs             # 8 وصفات مدمجة + الترابط الديناميكي + probe_custom_stack
│       │   └── footprint.rs           # تحليل البصمة العميقة (Runtime / Memory / Cache / Registry / ENV / Shortcuts)
│       └── archive/                   # محرك صيغة .clonebox
│           ├── format.rs              # CLONEBX1 Header + AES-256-GCM (PBKDF2) + SHA-256 Block Index
│           ├── tokens.rs              # ترميز وفك ترميز المسارات ({{USER_PROFILE}}, {{INSTALL_ROOT:...}}) وإعادة كتابة الإعدادات
│           ├── packer.rs              # التغليف الطبقي متعدد الخيوط + Glob Exclusions + حماية Symlink Loops
│           ├── restorer.rs            # 4 أوضاع فك + Preflight Dry-Run + Transactional Rollback + WM_SETTINGCHANGE
│           ├── verifier.rs            # التحقق من سلامة كل كتلة (SHA-256 & AES-GCM Tag)
│           └── sfx.rs                 # بناء حزم .exe ذاتية الفك
│
└── src/                               # واجهة المستخدم (React 19 + Vite 8 + TanStack + Tailwind CSS)
    ├── components/layout/AppShell.tsx # الشريط العلوي والقائمة الجانبية الثابتة + التمرير المستقل (#clonebox-main-scroll)
    ├── core/
    │   ├── i18n/translations.ts       # التعريب الكامل (العربية RTL / الإنجليزية LTR) مع تكافؤ المفاتيح
    │   ├── ipc/cloneboxApi.ts         # عميل Type-Safe لكافة أوامر Tauri والمستمعات
    │   ├── router/router.tsx          # المسارات الستة (/، /pack، /restore، /vault، /mover، /settings)
    │   └── store/                     # useUIStore (الألوان، التباين WCAG، الخطوط) + useJobStore
    ├── shared/ui/
    │   ├── PlainTechHint.tsx          # مكون "ببساطة + تفاصيل تقنية قابلة للطي" الموحد في كل الشاشات
    │   └── ...                        # Button, Card, Badge, Modal, Switch, Input, ProgressBar, ToastContainer
    └── features/
        ├── explorer/                  # المستكشف، الفلاتر الذكية، الأيقونات عالية الدقة، وبيئات التطوير المخصصة
        ├── pack/                      # معالج التغليف من 4 خطوات
        ├── restore/                   # معالج الاستعادة "نكست نكست" + Preflight + Rollback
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
- **التلميحات الثنائية (`PlainTechHint`):** داخل شاشات التغليف، الاستعادة، الخزنة، وناقل الأقراص يظهر لك مربع نصي يشرح أولاً ما سيحدث **«ببساطة»** بلغة يومية واضحة، وبضغطة زر اختيارية يكشف **«التفاصيل التقنية»** الخاصة بالمتخصصين أو للمساعدة عبر الذكاء الاصطناعي.

### 🔹 2. مستكشف البرامج والفلاتر الذكية (`/`)
- **الفلاتر الذكية الفورية:** بدلاً من البحث وسط مئات البرامج، اختر مباشرة:
  - 🟢 **الشغالة الآن (`Running Now`)**: البرامج المفتوحة حالياً في نظامك (تظهر مع نقطة خضراء حية).
  - 🎮 **الألعاب (`Games`)**: ألعاب ومنصات الألعاب (Steam، Epic، Riot، Unity...).
  - ⚙️ **برامج النظام والتعريفات (`System & Drivers`)**: مكتبات VC++، .NET، التعريفات، ومكونات Windows.
  - 💻 **أدوات التطوير (`Dev Tools`)**: SDKs ومحررات الأكواد وأدوات البرمجة.
  - 🌐 **المتصفحات والوسائط (`Browsers & Media`)**: المتصفحات ومشغلات الصوت والفيديو.
  - 📦 **كبيرة الحجم (`>500MB`)**: للعثور فوراً على أضخم البرامج التي تستهلك قرص `C:`.
- **وضوح الأيقونات:** يستخرج المحرك الأيقونات الحقيقية بجودة عالية تصل إلى **96×96 بكسل** وتظهر بإطار نظيف وواضح.
- **بيئات التطوير المخصصة:** في تبويب **بيئات التطوير**، تستطيع عبر زر **«إضافة بيئة تطوير مخصصة»** تعريف أي بيئة عمل خاصة بك (مثل Go أو PHP أو محرك ألعاب مخصص) بتحديد مسارها ومجلدات الكاش ومتغيرات البيئة ليتم تغليفها ونقلها تماماً كالبيئات المدمجة.

### 🔹 3. معالج التغليف الطبقي (`/pack`)
يحوّل أي برنامج أو مجموعة برامج مترابطة إلى ملف واحد مضغوط `.clonebox` مقسّم إلى 4 طبقات يمكن فصلها عند الاستعادة:
1. **ملفات التشغيل (Runtime):** ملفات البرنامج الرئيسية ليشتغل.
2. **ذاكرة البرنامج وإعداداته (Memory):** حساباتك، إضافاتك، إعدادات `AppData` ومفاتيح الريجستري، مع إمكانية اختيار العناصر الفرعية بالاسم.
3. **الملفات الثقيلة المؤقتة (Cache):** مثل كاش Pub وGradle وnpm لتوفير ساعات من إعادة التحميل.
4. **مكونات الترابط (Linked Components):** عندما تختار Flutter مثلاً يقترح عليك ضم Gradle وAndroid SDK (وAndroid Studio إن كان مثبتاً) في حزمة واحدة متكاملة.

### 🔹 4. الاستعادة ودمج الكاش السريع (`/restore`)
- **4 أوضاع استعادة:**
  1. **تثبيت كامل (`full`):** لجهاز جديد أو بعد الفورمات.
  2. **فك مخصص (`custom`):** لاختيار برامج أو طبقات محددة.
  3. **استعادة الذاكرة فقط (`memory_only`):** لنقل إعداداتك وحساباتك فقط دون نسخ البرنامج الثقيل.
  4. **دمج الكاش فقط (`cache_merge`):** يعوض فقط الملفات الناقصة من مجلدات الكاش دون الكتابة فوق ملفاتك الأحدث.
- **إعادة توجيه المسارات (`Next-Next`):** وجّه المجلدات الكبيرة (مثل Android SDK أو `.gradle` أو كاش الألعاب) إلى قرص أكبر مثل `D:` مع معاينة ألوان الأمان:
  - 🟢 آمن تماماً للنقل لأي قرص.
  - 🟡 يُنقل مع تحديث عناوين النظام ومتغيرات البيئة تلقائياً.
  - 🔴 يُفضّل إبقاء مساره الافتراضي لتجنب أعطال المسارات الصلبة.
- **حماية Preflight وRollback:** يفحص البرنامج المساحة المتاحة، صلاحية المسؤول (UAC)، والعمليات المقفولة قبل التنفيذ، ويتراجع تلقائياً لاستعادة النسخة السابقة إذا حدث أي عطل غير متوقع.

### 🔹 5. ناقل الأقراص المحلي (`/mover`)
لتحرير مساحة قرص `C:` دون حذف البرامج:
- **نقل مع اختصار ذكي (`NTFS Junction`):** ينقل المجلد للقرص الجديد ويترك رابطاً شفافاً في مكانه القديم فتستمر الاختصارات بالعمل طبيعياً.
- **نقل مباشر وتحديث العناوين (`Remap`):** ينقل المجلد ويحدث مفاتيح Windows Registry ومتغيرات البيئة الرسمية.
- **الحذف النظيف (`Clean Purge`):** يمسح البرنامج وآثاره في الريجستري و`AppData` مع خيار حفظ نسخة احتياطية قبل الحذف.

---

## 3. المواصفات التقنية الكاملة (Technical Specifications)

### أ. محرك اكتشاف بيئات التطوير والترابطات (`src-tauri/src/discovery/recipes.rs`)

يدعم المحرك **8 وصفات مدمجة** بالإضافة إلى أي بيئات مخصصة يضيفها المستخدم (`CustomDevStack`):

| المعرّف (`recipe_id`) | الاسم | المجلدات الثقيلة المرصودة | متغيرات البيئة المرتبطة (`ENV`) | الترابطات التلقائية (`linked_stack_ids`) |
| :--- | :--- | :--- | :--- | :--- |
| `flutter` | Flutter Complete Ecosystem | `Pub\Cache`, `fvm`, `.gradle`, `Local\Android\Sdk`, `.android`, `.flutter-devtools`, `.dart-tool` | `FLUTTER_ROOT`, `FLUTTER_HOME`, `PUB_CACHE`, `FVM_CACHE_PATH`, `GRADLE_USER_HOME`, `ANDROID_HOME`, `ANDROID_SDK_ROOT`, `JAVA_HOME`, `CHROME_EXECUTABLE` | `android_sdk`, `java`, `git`, `vscode` + **`android_studio` ديناميكياً إذا كان مثبتاً** |
| `android_studio` | Android Studio & JDK / AVD | مجلدات `AndroidStudio*` داخل `%APPDATA%\Google` و`%LOCALAPPDATA%\Google`, `.android`, `.gradle` | `ANDROID_STUDIO`, `ANDROID_HOME`, `ANDROID_SDK_ROOT`, `GRADLE_USER_HOME`, `JAVA_HOME` | `android_sdk`, `java`, `flutter` (عند توفر Flutter) |
| `android_sdk` | Android SDK & Gradle | `Local\Android\Sdk`, `.android`, `.gradle` | `ANDROID_HOME`, `ANDROID_SDK_ROOT`, `ANDROID_USER_HOME`, `GRADLE_USER_HOME`, `JAVA_HOME` | `flutter`, `java` + **`android_studio` ديناميكياً إذا كان مثبتاً** |
| `node_nodered` | Node.js & Node-RED | `npm-cache`, `Roaming\npm`, `.node-red`, `pnpm\store` | `NODE_PATH`, `NPM_CONFIG_CACHE`, `NPM_CONFIG_PREFIX`, `PNPM_HOME`, `NODERED_HOME` | `vscode`, `dev_dotfiles` |
| `python` | Python & Pip / Venv | `Local\pip\cache`, `Roaming\Python`, `Local\uv\cache` | `PYTHONPATH`, `PYTHONHOME`, `PIP_CACHE_DIR`, `UV_CACHE_DIR` | `vscode`, `dev_dotfiles` |
| `rust_cargo` | Rust & Cargo Toolchain | `.cargo`, `.rustup` | `CARGO_HOME`, `RUSTUP_HOME` | `vscode`, `dev_dotfiles` |
| `vscode` | Visual Studio Code | `.vscode\extensions`, `Roaming\Code\User`, `Roaming\Code\Cache` | `VSCODE_EXTENSIONS`, `VSCODE_APPDATA` | `flutter`, `node_nodered`, `python`, `rust_cargo` |
| `dev_dotfiles` | Developer Dotfiles & Terminal | `.gitconfig`, `.npmrc`, `Windows Terminal settings.json`, `PowerShell 5 & 7 $PROFILE`, `.android\debug.keystore` | — | — |

> **الترابط الديناميكي مع Android Studio (`apply_dynamic_android_studio_links`):**  
> يتحقق المحرك بعد فحص جميع الوصفات: إذا عُثر على Android Studio (`detected == true`) يربطه ثنائياً بـ Flutter وAndroid SDK؛ وإذا لم يكن Android Studio موجوداً على الجهاز يزيل `android_studio` تلقائياً من قائمة الترابطات حتى لا يربك المستخدم.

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
- **المثبّت الذاتي (`Self-Extracting .exe`):** يجمع بين `clonebox-sfx-stub.exe` وبيانات `.clonebox` مع تذييل بطول 16 بايت يحمل البصمة `"CBXSFX01"` وطول الحمولة لاستخراجها وتشغيل التثبيت تلقائياً.

### د. مرجع أوامر Tauri IPC والأحداث (33 Command + 3 Events)

المسجّلة في `src-tauri/src/main.rs` والمغلّفة في `src/core/ipc/cloneboxApi.ts`:

- **الاكتشاف والبيئات المخصصة (5):** `scan_installed_apps`, `scan_dev_stacks`, `inspect_app_footprint`, `add_custom_dev_stack`, `remove_custom_dev_stack`.
- **الأرشفة والاستعادة والتحقق (8):** `pack_bundle`, `inspect_package`, `verify_package_integrity`, `export_sfx_exe`, `preflight_restore`, `restore_bundle`, `health_check_stack`, `cancel_job`.
- **النقل والحذف وحارس العمليات (4):** `move_local_app`, `purge_app`, `check_locking_processes`, `terminate_processes`.
- **الخزنة والسجلات والإعدادات (6):** `list_vault_packages`, `delete_vault_package`, `get_activity_logs`, `export_activity_logs`, `get_app_settings`, `save_app_settings`.
- **تكامل Windows وإدارة النافذة (10):** `get_system_drives`, `get_uac_status`, `restart_as_admin`, `get_file_association_status`, `set_file_association`, `send_desktop_notification`, `open_in_explorer`, `get_pending_open_package`, `show_main_window`, `hide_to_tray`.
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

# 2. اختبارات الواجهة وتدفقات المستخدم (Vitest + jsdom)
npm run test

# 3. بناء الواجهة (Vite)
npm run build

# 4. اختبارات Rust للوحدات + محاكاة E2E المعزولة (37 unit + 7 E2E = 44)
cd src-tauri
cargo test --offline

# 5. بناء مشغل SFX ثم بناء النسخة التنفيذية النهائية دون إنترنت
cargo build --offline --release --bin clonebox-sfx-stub
cd ..
npx tauri build --no-bundle -- --offline
```

> **ملاحظة بيئة البناء المغلقة (Offline Cargo):**  
> جميع التبعيات مخزنة ومقفلة محلياً في `src-tauri/Cargo.lock`. تمرير العلم `--offline` لـ `cargo` (و`npx tauri build --no-bundle -- --offline`) يمنع فشل الاتصال بـ `index.crates.io` في البيئات غير المتصلة أو المقيدة بالشبكة.

### حل المشكلات الشائعة
- **قفل الملفات أثناء النقل أو الاستعادة:** استخدم زر فحص العمليات المقفولة داخل معالج التغليف أو ناقل الأقراص لإغلاق العملية المستهلكة للمجلد عبر `Process Guard`.
- **الكتابة داخل `Program Files` أو `HKLM`:** إذا أظهر فحص `Preflight` طلب صلاحية المسؤول، اضغط زر **"إعادة التشغيل كمسؤول (UAC)"** لإعادة تشغيل CloneBox بامتيازات مرتفعة تلقائياً.
- **إعادة عرض الشرح أو الجولة الإرشادية:** اضغط **"الدليل والجولة"** في الشريط العلوي أو انتقل إلى **الإعدادات ← الجولة الإرشادية والدليل المبسط**.
