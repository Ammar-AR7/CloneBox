# 🚀 CloneBox — الخطة الهندسية المتكاملة للنقلة النوعية (v1.3.0 → v2.0.0)
## الانتقال من "نقل الملفات والأمل أن تعمل" إلى "الاستعادة الحتمية المضمونة 100% (Deterministic Offline Portability)"

> **المرجع المعماري:** مبنية على تحليل حقيقي لهندسة **CloneBox v1.2.0 (Beta)** (`src-tauri/src/*` و`src/*`)، ونتائج الاختبار الميداني الحقيقي لاستعادة بيئة `Rust + Visual Studio 2022 + Windows 11 SDK` على نسخة ويندوز جديدة (أوفلاين).

---

## 📌 الفهرس التنفيذي
1. [النقد الهندسي الصريح: لماذا ما زال CloneBox "أنت وحظك" في البيئات العميقة؟](#1-النقد-الهندسي-الصريح)
2. [التشريح الجراحي لكارثة (Rust + Visual Studio + Windows SDK) والحل الجذري في الكود](#2-التشريح-الجراحي-لبيئة-rust--visual-studio--windows-sdk)
3. [طبقة الأمان القصوى: نقطة استعادة النظام + النسخ الاحتياطي لمتغيرات البيئة](#3-طبقة-الأمان-القصوى-نقطة-استعادة-النظام--نسخ-متغيرات-البيئة)
4. [درع حماية النظام في الحذف النظيف (`Clean Purge` & `Batch Purge`)](#4-درع-حماية-النظام-في-الحذف-النظيف)
5. [نقد وتدقيق بقية الـ 21 وصفة (`recipes.rs`) — أين سيفشل المستخدم القادم؟](#5-نقد-وتدقيق-بقية-الـ-21-وصفة)
6. [محرك "عقود النظام" الجديد (`OS Contract Restorer`) و`Post-Restore Smoke Test`](#6-محرك-عقود-النظام-والفحص-الصحي-الحقيقي)
7. [تحسينات صيغة الحزمة (`CLONEBX1` → `v2`) والتغليف والفك](#7-تحسينات-صيغة-الحزمة-والتغليف-والفك)
8. [تعديلات واجهة المستخدم وتجربة الاستخدام (`React / Tauri UI`)](#8-تعديلات-واجهة-المستخدم)
9. [خطة التنفيذ المرحلية ومعايير القبول (`Acceptance Criteria`)](#9-خطة-التنفيذ-المرحلية)

---

## 1. النقد الهندسي الصريح

يمتلك **CloneBox v1.2.0** بنية تحتية ممتازة في الضغط المتوازي (`Parallel Turbo Bounded-RAM`)، والبث الصفري للرام (`FILE_CHUNK`), وحماية سقف الـ 4GB (`Installer Folder`)، وفحص `Preflight` و`Rollback`، لكن عند اختباره في **أصعب سيناريو حقيقي (الفورمات واستعادة بيئة تطوير متجذرة في ويندوز)** ظهرت **5 ثغرات معمارية جوهرية**:

| # | الثغرة المعمارية في `v1.2.0` | الأثر الفعلي على المستخدم | الملفات المسؤولة في المشروع |
| :--- | :--- | :--- | :--- |
| **1** | **غياب طبقة "عقود النظام" (`OS Contracts`)**: المشروع ينقل الملفات ومفاتيح `Uninstall` و`ENV` فقط، ولا يسجّل مكتبات **COM** (`regsvr32`) ولا يكتب مفاتيح **SDK Dual-Registry** (`64-bit` + `WOW6432Node`). | الملفات موجودة 100% على القرص (`link.exe`, `kernel32.lib`) لكن `vswhere` و`cargo` عميان عنها تماماً! | `discovery/recipes.rs`, `archive/packer.rs`, `archive/restorer.rs` |
| **2** | **وهم `.vsconfig` في `ROADMAP_FUTURE.md`**: الاعتماد على تشغيل `setup.exe modify --config visual_studio.vsconfig` عند الاستعادة. | **فشل عملياً 100%**: المثبّت يغلق بكود `0` فور رؤية `_Instances` دون إصلاح، أو يفشل أوفلاين/بسبب جدار الحماية. | `discovery/recipes.rs`, `archive/packer.rs` |
| **3** | **غياب شبكة الأمان على مستوى النظام (`System Safety Net`)**: `RollbackState` الحالي مؤقت للعملية فقط ويُحذف بمجرد النجاح، ولا توجد نقطة استعادة ويندوز أو نسخة احتياطية دائمة لمتغيرات البيئة. | إذا تسببت استعادة حزمة في تخريب `PATH` أو تضارب متغيرات نظام، لا يستطيع المستخدم التراجع بعد إغلاق المعالج. | `archive/restorer.rs`, `archive/packer.rs`, `desktop.rs` |
| **4** | **خطورة الحذف النظيف (`Clean Purge`)**: عرض برامج النظام والتعريفات (`system` group) والبرامج المتجذرة (`system_bound`) داخل قائمة الحذف النظيف. | ضغطة خاطئة من مستخدم عادي لحذف `VC++ Redist` أو `.NET` أو تعريف أو مكون ويندوز قد **تضرب النظام بالكامل**. | `mover.rs`, `discovery/registry.rs`, `features/mover/*` |
| **5** | **فحص الجاهزية (`health_check_stack`) سطحي**: يكتفي أحياناً بـ `--version` ولا يختبر سلسلة العمل الفعلية (مثل ربط ملف C/Rust صغير بـ `link.exe`). | قد يخبرك `rustc --version` أنه سليم، بينما `cargo build` ينهار عند أول استخدام. | `archive/restorer.rs`, `main.rs` |

---

## 2. التشريح الجراحي لبيئة (Rust + Visual Studio + Windows SDK) والحل الجذري في الكود

ما حدث في الاختبار الميداني لـ `Rust-with-its-community` كشف **3 حلقات مفقودة دقيقة جداً** كانت سبب الفشل رغم سلامة جميع الملفات على القرص:

### الحلقة المفقودة 1: مكتبات COM الخاصة بـ Visual Studio (`vswhere.exe` = `[]`)
* **المشكلة:** `recipes.rs` حالياً يلتقط `C:\ProgramData\Microsoft\VisualStudio\Packages\_instances` لكنه **ينسى مجلد `C:\ProgramData\Microsoft\VisualStudio\Setup`** (حجمه < 2 MB)، والذي يحتوي على:
  * `C:\ProgramData\Microsoft\VisualStudio\Setup\x64\Microsoft.VisualStudio.Setup.Configuration.Native.dll`
  * `C:\ProgramData\Microsoft\VisualStudio\Setup\x86\Microsoft.VisualStudio.Setup.Configuration.Native.dll`
* **الأثر:** بدون تسجيل هذين الملفين في سجل COM عبر `regsvr32 /s`، فإن `vswhere.exe` يرجع `[]` وتفشل كل أدوات البناء (`cargo`, `cmake`, `node-gyp`, `msbuild`).

### الحلقة المفقودة 2: مفتاح `KitsRoot10` في سجل ويندوز (خطأ `link.exe not found` المضلّل)
* **المشكلة:** حتى بعد إصلاح `vswhere`، مكتبة البحث في Rust (`find-msvc-tools`) تبحث عن مفتاح `KitsRoot10` لإيجاد مكتبات `ucrt`. إذا لم تجده، تلغي البحث كله وتطبع `error: linker 'link.exe' not found`!
* **الحل الإلزامي (Dual-Write في 64-بت و32-بت):**
  * `HKLM\SOFTWARE\Microsoft\Windows Kits\Installed Roots` ← `KitsRoot10 = "C:\Program Files (x86)\Windows Kits\10\"`
  * `HKLM\SOFTWARE\WOW6432Node\Microsoft\Windows Kits\Installed Roots` ← `KitsRoot10 = "C:\Program Files (x86)\Windows Kits\10\"`

### الحلقة المفقودة 3: مفتاح `Microsoft SDKs\Windows\v10.0` (خطأ `LNK1181: cannot open input file 'kernel32.lib'`)
* **المشكلة:** بعد إضافة `KitsRoot10`، اشتغل `link.exe` أخيراً، لكنه فشل في إيجاد `kernel32.lib` رغم وجودها في `Windows Kits\10\Lib\10.0.22621.0\um\x64\kernel32.Lib`، لأن `find-msvc-tools` يقرأ مسار مكتبات `um` من مفتاح آخر تماماً!
* **الحل الإلزامي (Dynamic SDK Version Detection + Dual-Write):**
  * فحص المجلد `C:\Program Files (x86)\Windows Kits\10\Lib\` لاختيار أحدث مجلد إصدار موجود فعلياً (مثلاً `10.0.22621.0`) واستخراج أول 3 مقاطع (`10.0.22621`).
  * كتابة القيمتين في المسارين:
    * `HKLM\SOFTWARE\Microsoft\Microsoft SDKs\Windows\v10.0`
    * `HKLM\SOFTWARE\WOW6432Node\Microsoft\Microsoft SDKs\Windows\v10.0`
    * القيم: `InstallationFolder = "C:\Program Files (x86)\Windows Kits\10\"` و `ProductVersion = "10.0.22621"`.

### ✅ التعديل المباشر المطلوب في كود CloneBox:
1. **في `src-tauri/src/discovery/recipes.rs` (وصفة `visual_studio`):**
   - أضف `C:\ProgramData\Microsoft\VisualStudio\Setup` إلى مسارات التغليف الإجبارية (`Pinned`).
2. **في `src-tauri/src/archive/restorer.rs` (مرحلة `post_restore_os_contracts`):**
   - تنفيذ تسجيل COM تلقائياً (`regsvr32 /s` عبر `System32\regsvr32.exe` للـ x64 و`SysWOW64\regsvr32.exe` للـ x86).
   - إذا وُجد مجلد `Windows Kits\10\Lib\<ver>`، يتم حقن مفاتيح `KitsRoot10` و`Microsoft SDKs\Windows\v10.0` ديناميكياً في `HKLM\SOFTWARE` و`HKLM\SOFTWARE\WOW6432Node`.
   - **إلغاء الاعتماد على `setup.exe` أو الإنترنت تماماً** في هذه الخطوة لتصبح الاستعادة أوفلاين 100% وتستغرق أقل من ثانيتين!

---

## 3. طبقة الأمان القصوى: نقطة استعادة النظام + نسخ متغيرات البيئة

بناءً على طلبك، يجب تحويل **CloneBox** إلى أداة "آمنة ضد الكوارث" قبل أي عملية حساسة:

### أ. نقطة استعادة النظام الاختيارية (Windows System Restore Point)
* **أين تظهر؟**
  * خيار Checkbox واضح في **معالج التغليف (الخطوة 3)**، و**معالج الاستعادة (الخطوة 3 - Preflight)**، و**الحذف النظيف (`Clean Purge`)**.
  * الافتراضي: **مفعّل تلقائياً (`true`) في الاستعادة والحذف النظيف**، و**اختياري (`false`) في التغليف** (لأن التغليف للقراءة فقط).
* **التنفيذ التقني في Rust (`src-tauri/src/desktop.rs` أو ملف جديد `safety.rs`):**
  * استدعاء Win32 API مباشرة عبر `srclient.dll` (`SRSetRestorePointW`) أو عبر PowerShell/WMI (`Checkpoint-Computer -Description "CloneBox: Before Restore <PackageName>" -RestorePointType "MODIFY_SETTINGS"`).
  * **تنبيه مهم في ويندوز:** ويندوز يضع قيداً زمنياً (24 ساعة افتراضياً عبر `SystemRestorePointCreationFrequency`) يمنع إنشاء نقطتين متتاليتين؛ يجب فحص هذا القيد أو إظهار إشعار واضح للمستخدم إذا كانت خدمة `System Restore` معطلة على القرص `C:` مع زر لفتح إعدادات الحماية أو تفعيلها.
  * يتطلب صلاحيات المسؤول (`UAC`) — وإذا لم يكن التطبيق مرفوعاً كمسؤول يتم تنبيه المستخدم في `Preflight`.

### ب. النسخ الاحتياطي الدائم لمتغيرات البيئة (`Environment Variables Snapshot & Restore`)
* **لماذا هو ضروري جداً؟**
  * متغيرات البيئة (`PATH`, `JAVA_HOME`, `CARGO_HOME`, `ANDROID_HOME`, `PUB_CACHE`...) هي أكثر شيء يتخربط عند نقل بيئات التطوير، وضياع `PATH` يوقف النظام والأدوات عن العمل.
* **التنفيذ التقني (`src-tauri/src/env_backup.rs`):**
  * **قبل أي عملية استعادة أو نقل (`Mover`) أو تعديل `ENV` (واختيارياً عند التغليف):** يأخذ CloneBox لقطة كاملة تلقائية لـ:
    1. متغيرات المستخدم: `HKCU\Environment`
    2. متغيرات النظام: `HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Environment`
  * تُحفظ اللقطة في مجلد محلي دائم داخل بيانات التطبيق: `%LOCALAPPDATA%\CloneBox\env_backups\env_snapshot_<timestamp>_<reason>.json` (مع الاحتفاظ بآخر 20 نسخة تلقائياً + تصدير نسخة `.reg` جاهزة للنقر المزدوج للطوارئ!).
  * **إضافة واجهة "مدير النسخ الاحتياطية لمتغيرات النظام" في شاشة الإعدادات (`Settings`) أو `Vault`:**
    * عرض تاريخ كل لقطة والعملية التي سبقتها.
    * مقارنة (Diff) بين متغيرات البيئة الحالية والنسخة الاحتياطية.
    * زر **"استعادة متغيرات البيئة (1-Click Restore)"** يعيدها ويبث `WM_SETTINGCHANGE` فوراً.
  * **تنظيف `PATH` الذكي (`PATH Deduplicator & Sanitizer`):** عند دمج `PATH` أثناء الاستعادة، يجب إزالة المسارات المكررة، والتحقق من عدم تجاوز الحد الأقصى، وعدم مسح أي مسار موجود مسبقاً على الجهاز الجديد.

---

## 4. درع حماية النظام في الحذف النظيف (`Clean Purge` & `Batch Purge`)

الحذف النظيف ميزة خطيرة جداً إذا تُركت مفتوحة على كل البرامج. يجب بناء **درع حماية متعدد الطبقات (`System Protection Shield`)** في `src-tauri/src/discovery/registry.rs` و`src-tauri/src/mover.rs`:

### الطبقة 1: الإخفاء التام لبرامج ومكونات ويندوز (`Hard Exclusion Filter`)
في شاشة **الحذف النظيف (`Clean Purge`)**، لا يجوز أبداً إظهار العناصر التالية للمستخدم:
1. **برامج النظام الرسمية:** أي برنامج يحمل `SystemComponent = 1` أو `WindowsInstaller` لمكونات OS.
2. **مسارات ويندوز المحمية:** أي برنامج مساره داخل `C:\Windows\`, `C:\Windows\System32`, `C:\Program Files\WindowsApps`, `C:\Program Files\Common Files\Microsoft Shared`.
3. **حزم التشغيل الأساسية (Critical Runtimes):**
   * `Microsoft Visual C++ 20xx Redistributable`
   * `Microsoft .NET Runtime / Desktop Runtime / SDK` (الأساسية للنظام)
   * `Microsoft Edge` و `Microsoft Edge WebView2 Runtime` (حذف WebView2 سيكسر CloneBox نفسه وتطبيقات Tauri الأخرى!)
   * `DirectX`, `OpenAL`, `Vulkan Runtime`
4. **التعريفات ومكونات العتاد (Drivers):** أي برنامج من `NVIDIA`, `AMD`, `Intel`, `Realtek`, `Qualcomm`, `MediaTek`, `Synaptics`, `Bluetooth`, `Audio`, `Chipset`, `Graphics Driver`.
5. **برامج الحماية (Antivirus/EDR):** `Windows Defender`, `Avast`, `Kaspersky`, `Bitdefender`, `ESET`... (حذفها يدوياً يترك Kernel Drivers معلّقة قد تسبب شاشة زرقاء BSOD!).

### الطبقة 2: منع الحذف القسري للبرامج المتجذرة (`Deeply Integrated / System-Bound Block`)
* إذا كان البرنامج مصنّفاً في `footprint.rs` كـ **`system_bound`** أو يحتوي على:
  * **Windows Kernel Drivers (`.sys`)** (غير المحاكيات المعزولة)
  * **Active Windows Services** مرتبطة بالنظام
  * **MSI Core / Visual Studio Core / SQL Server / Hyper-V / WSL / VirtualBox / VMware**
* **السلوك الجديد الإلزامي في `mover.rs` والواجهة:**
  * يُمنع الحذف النظيف اليدوي (مسح الملفات والريجستري) نهائياً (`[SYSTEM_PROTECTED_APP]`).
  * يظهر للبرنامج شارة قفل 🔒 **"محمي — متجذر في النظام"**.
  * بدلاً من زر الحذف النظيف، يظهر زر **"إلغاء التثبيت عبر مثبّت ويندوز الرسمي"** (يقوم فقط بتشغيل `UninstallString` الرسمي للبرنامج بأمان دون لمس ملفاته يدوياً).

### الطبقة 3: حماية "لا تحذف نفسك" وحماية المجلدات المشتركة
* منع حذف `CloneBox` نفسه أو مجلدات جذرية عامة (`C:\Program Files`, `C:\ProgramData`, `C:\Users\...`) إذا كانت قيمة `InstallLocation` في الريجستري تالفة أو تشير لمجلد أب عام! (هذه ثغرة شائعة جداً في برامج Uninstaller وقد تمسح `Program Files` بالكامل إذا لم تُفحص `is_safe_delete_root()`).

---

## 5. نقد وتدقيق بقية الـ 21 وصفة (`recipes.rs`) — أين سيفشل المستخدم القادم؟

لكي لا نصلح Rust/VS فقط ثم نتفاجأ بفشل Python أو PostgreSQL أو Docker غداً، إليك تدقيقاً حقيقياً للثغرات الكامنة في بقية الوصفات:

| البيئة (`recipe_id`) | المشكلة الخفية عند النقل لجهاز جديد | الحل الهندسي المطلوب في CloneBox |
| :--- | :--- | :--- |
| **`python`** | ملفات `Scripts\pip.exe` و`venv` تحتوي على مسار `python.exe` **مدمجاً داخل الملف الثنائي (Hardcoded Shebang)**، وملف `pyvenv.cfg` يحتوي على مسار ثابت. | تحديث `pyvenv.cfg` عبر `tokens.rs` + إضافة خطوة Post-Restore اختيارية لتشغيل `python -m pip install --force-reinstall --no-deps --offline` أو تحديث `Scripts` عند تغيير اسم المستخدم/المسار. |
| **`databases`** (`PostgreSQL`, `MySQL`, `MongoDB`) | 1) نسخ `PGDATA` أثناء عمل الخدمة يؤدي لتلف قاعدة البيانات!<br>2) على الجهاز الجديد، لن تعمل القاعدة لأن **Windows Service غير مسجّلة**. | 1) في `Pack`: فحص وإيقاف خدمة قاعدة البيانات مؤقتاً (أو تحذير شديد + استخدام `VSS` إن أمكن).<br>2) في `Post-Restore`: إعادة تسجيل الخدمة تلقائياً (مثل `pg_ctl register -N postgresql -D <PGDATA>` أو `mysqld --install`). |
| **`docker`** | حاويات وصور Docker تعيش داخل قرص افتراضي `ext4.vhdx` مرتبط بـ WSL2؛ نسخه يدوياً لا يسجّل توزيعة `docker-desktop-data` في WSL. | تحويل `wsl_export_hint` إلى **تنفيذ فعلي اختياري** (`wsl --export` أثناء التغليف و`wsl --import` أثناء الاستعادة) مع فحص تفعيل ميزة WSL2 في `Preflight`. |
| **`android_sdk` & `flutter`** | 1) `android_emulator_driver` (`aehd.sys`) يحتاج تثبيتاً على الجهاز الجديد ليعمل المحاكي.<br>2) ملفات `local.properties` و`avd\*.ini` تحتوي على مسارات مطلقة لاسم المستخدم القديم (`C:\Users\OldUser\.android\avd`). | إضافة ملفات `.android\avd\*.ini` إلى محرك إعادة كتابة المسارات (`tokens.rs`) لتحديث `path=` تلقائياً لاسم المستخدم الجديد. |
| **`vscode` & `cursor_ide`** | بعض الإضافات تخزن مسارات مطلقة في `extensions.json`، وحسابات تسجيل الدخول (GitHub/Copilot) محمية بـ `DPAPI` المرتبط بالجهاز القديم. | تحديث المسارات داخل `.vscode\extensions\extensions.json` عبر `tokens.rs`، وتوضيح صريح للمستخدم أن الإضافات والإعدادات ستعمل 100% لكن سيحتاج فقط لإعادة تسجيل الدخول في حساب GitHub/Sync. |
| **`dotnet` & `java_jdk` & `golang`** | تعتمد بشكل شبه كامل على `ENV` (`DOTNET_ROOT`, `JAVA_HOME`, `GOROOT`, `GOPATH`) وإضافتها إلى `PATH`. | ضمان عدم تكرارها في `PATH`، وتحديث `NuGet.Config` و`settings.xml` إذا تم نقل مجلدات الكاش إلى قرص آخر (`D:`). |
| **`gamedev` (`Unity`, `Unreal`)** | تراخيص Unity وUnreal ومجلدات `UnrealEngine\Launcher` قد ترتبط بملفات تعريف الجهاز، وتعتمد على `VC++ Redist` و`DirectX`. | ربطها بفحص `System Runtimes Pre-flight` للتأكد من وجود `VC++ Redist` و`.NET` على الجهاز الجديد. |

---

## 6. محرك "عقود النظام" الجديد (`OS Contract Restorer`) و`Post-Restore Smoke Test`

بدلاً من كتابة حلول عشوائية لكل برنامج، نُنشئ في `src-tauri/src/archive/contracts.rs` محركاً موحداً يُنفّذ تلقائياً بعد فك الملفات:

### أ. أنواع العقود المدعومة (`OsContract` في `manifest.json`):
1. **`ComRegister`**: قائمة ملفات `.dll` / `.ocx` للتسجيل الصامت (`regsvr32 /s`) مع التفريق بين `x64` (`System32\regsvr32.exe`) و`x86` (`SysWOW64\regsvr32.exe`).
2. **`RegistryDualWrite`**: كتابة مفاتيح `HKLM\SOFTWARE` الحرجة في المسار الأصلي وفي `WOW6432Node` تلقائياً، مع دعم المتغيرات الديناميكية مثل `{{LATEST_WIN10_SDK_VERSION}}`.
3. **`WindowsServiceRegister`**: إعادة تسجيل خدمات ويندوز للبرامج التي تتطلبها (مثل قواعد البيانات).
4. **`RuntimePrereqCheck`**: فحص وجود `VC++ Redist x64/x86` و`.NET` و`WebView2` قبل تنفيذ `ComRegister` (لأن `regsvr32` يفشل إذا كان `VCRUNTIME140.dll` مفقوداً!).

### ب. ترقية `health_check_stack` إلى "اختبار دخان حقيقي" (`Real Smoke Test`)
بعد انتهاء الاستعادة، يشغّل CloneBox اختباراً سريعاً (2–5 ثوانٍ) ويعرض للمستخدم بطاقة تحقق خضراء/حمراء:
* **لبيئة Rust + Visual Studio:**
  1. `vswhere.exe -latest -property installationPath` ≠ فارغ ✅
  2. وجود `KitsRoot10` و`Microsoft SDKs\Windows\v10.0` في الـ Registry ✅
  3. اختبار تجميع وربط فعلي لملف مؤقت `fn main(){}` عبر `rustc` في `%TEMP%` للتحقق أن `link.exe` و`kernel32.lib` يعملان معاً فعلياً 100%! ✅
* **لبيئات أخرى:**
  * `Python`: `python --version` + `python -m pip --version`
  * `Node`: `node -v` + `npm -v`
  * `Flutter`: `flutter --version` (مع التحقق من `ANDROID_HOME` و`JAVA_HOME`)
* **زر "إصلاح تلقائي (Auto-Repair Contracts)"**: إذا فشل أي اختبار (مثلاً لأن المستخدم استعاد الحزمة بدون صلاحيات مسؤول ثم رفعها لاحقاً)، يضغط زراً واحداً لإعادة تطبيق `OS Contracts` دون إعادة فك الحزمة!

---

## 7. تحسينات صيغة الحزمة (`CLONEBX1`) والتغليف والفك

1. **تضمين `os_contracts` في `manifest.json`:**
   * حقل اختياري (`#[serde(default)]`) يحافظ على التوافق العكسي الكامل (Backward Compatibility) مع حزم `v1.0–v1.2`.
2. **التحقق من سلامة الحزمة قبل الفك (`Pre-Restore Quick Verify`):**
   * خيار فحص `SHA-256` للكتل الحرجة قبل بدء الكتابة على القرص حتى لا يكتشف المستخدم تلف ملف `.clonebox` في منتصف الاستعادة.
3. **حماية الملفات المقفولة أثناء التغليف (`Locked Files Transparency`):**
   * `v1.2.0` يسجل `skippedLockedFiles`، لكن يجب تصنيفها: إذا كان الملف المقفول ملفاً حرجاً (مثل قاعدة بيانات أو `.dll` في `runtime`) يُظهر تحذيراً بارزاً ويقترح إغلاق البرنامج عبر `Process Guard` وإعادة المحاولة، بدلاً من إنتاج حزمة ناقصة بصمت!
4. **عزل التراجع (`Rollback`) مع نقطة الاستعادة:**
   * ربط سجل `Rollback` في `restorer.rs` بلقطة `env_backup` التي أُخذت قبل البدء، بحيث لو فشل الفك يتم استعادة الملفات + الريجستري + متغيرات البيئة معاً بشكل ذري (Atomic).

---

## 8. تعديلات واجهة المستخدم (`React 19 / Tauri UI`)

1. **شاشة التغليف (`StepOptions` / `StepLayers`) وشاشة الاستعادة (`StepPreflight`):**
   * إضافة مفتاحين واضحين في قسم الأمان:
     * 🛡️ **"إنشاء نقطة استعادة للنظام (Windows Restore Point) قبل البدء"** (مفعّل افتراضياً في الاستعادة والحذف).
     * 💾 **"حفظ نسخة احتياطية من متغيرات البيئة (`ENV Snapshot`) تلقائياً"** (مفعّل افتراضياً).
2. **شاشة الحذف النظيف (`features/mover/`):**
   * إخفاء مكونات النظام وبرامج ويندوز والتعريفات تماماً من القائمة.
   * إظهار شارة 🔒 **"محمي — متجذر في النظام"** وتعطيل زر الحذف اليدوي للبرامج المصنفة `system_bound` مع توفير زر **"تشغيل مزيل ويندوز الرسمي"** بدلاً منه.
3. **شاشة الإعدادات (`Settings`) — تبويب "الأمان والاستعادة (System Safety)":**
   * جدول يعرض جميع لقطات **متغيرات البيئة (`ENV Snapshots`)** المحفوظة، مع زر **معاينة التغييرات (Diff)** وزر **استعادة فورية**.
   * زر لإنشاء نقطة استعادة للنظام يدوياً في أي وقت.
4. **بطاقة "نتيجة الفحص الصحي" بعد الاستعادة:**
   * عرض تفصيلي لكل فحص (`vswhere` ✅، `Windows SDK Registry` ✅، `Linker Test` ✅) مع زر **إصلاح تلقائي** في حال تعثر أي بند.

---

## 9. خطة التنفيذ المرحلية ومعايير القبول (`Acceptance Criteria`)

| المرحلة | الأولوية | المهام التنفيذية والملفات المستهدفة | معيار القبول الحاسم (Acceptance Criteria) |
| :--- | :--- | :--- | :--- |
| **Phase A: إصلاح Rust + VS + SDK جذرياً** | 🔴 قصوى (فوري) | • إضافة `ProgramData\Microsoft\VisualStudio\Setup` إلى `recipes.rs`.<br>• إنشاء `src-tauri/src/archive/contracts.rs` (`ComRegister` + `RegistryDualWrite` لـ `KitsRoot10` و`Microsoft SDKs\Windows\v10.0`).<br>• ربطها في `restorer.rs` و`models.rs`. | تغليف `Rust + VS 2022 + Windows 11 SDK` وفكها على ويندوز جديد **بدون إنترنت وبدون `vcvars64.bat`** ← نجاح `cargo check --offline` من أول محاولة! |
| **Phase B: درع الحذف النظيف (`Clean Purge Shield`)** | 🔴 قصوى | • بناء `is_system_protected_app()` و`is_safe_delete_root()` في `mover.rs` و`registry.rs`.<br>• فلترة قائمة الحذف النظيف في الواجهة ومنع حذف `system_bound` يدوياً. | اختفاء جميع مكونات ويندوز والتعريفات و`VC++`/`WebView2` من الحذف النظيف؛ وظهور قفل الحماية على البرامج المتجذرة. |
| **Phase C: شبكة الأمان (`Restore Point` + `ENV Backup`)** | 🟠 عالية | • إنشاء `src-tauri/src/safety.rs` (نقطة استعادة النظام + `env_backups/*.json` & `.reg`).<br>• إضافة أوامر IPC: `create_system_restore_point`, `backup_env_vars`, `list_env_backups`, `restore_env_backup`.<br>• ربطها في معالجات التغليف/الاستعادة/الإعدادات. | إنشاء نقطة استعادة بنجاح قبل الفك، وحفظ واستعادة متغيرات البيئة مع `Diff` وتحديث النظام بـ `WM_SETTINGCHANGE`. |
| **Phase D: محرك `Real Smoke Test` وتدقيق الوصفات** | 🟡 متوسطة | • ترقية `health_check_stack` لاختبار الربط الفعلي (`rustc` / `pip` / `node`).<br>• إصلاح مسارات `avd\*.ini` و`pyvenv.cfg` وخدمات قواعد البيانات في `recipes.rs` و`tokens.rs`. | ظهور تقرير فحص صحي حقيقي بعد الاستعادة، ونجاح اختبارات E2E في `simulation_e2e.rs` لتغطية جميع العقود الجديدة. |

---

> **الخلاصة:** بتنفيذ هذه المراحل الأربع (خصوصاً **Phase A + B + C**)، ينتقل **CloneBox** من أداة نسخ ذكية إلى **منصة هندسية موثوقة ومضمونة** قادرة على نقل أعقد بيئات التطوير أوفلاين بالكامل، مع حماية صارمة لنظام المستخدم من أي تلف أو خطأ بشري.