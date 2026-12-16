<div align="center">
  <img src="public/logo.png" alt="CloneBox Logo" width="128" />
  <h1>CloneBox</h1>
  <p>
    <strong>تطبيق سطح مكتب متكامل لتغليف واستنساخ ونقل واستعادة برامج Windows وبيئات التطوير البرمجية</strong><br />
    <em>Modular Windows Application &amp; Developer-Stack Packager, Migrator, and Restorer built with Tauri v2, Rust, and React 19</em>
  </p>

  <p>
    <img src="https://img.shields.io/badge/Platform-Windows%2010%20%2F%2011-00A0FF?style=flat-square&logo=windows" alt="Windows 10/11" />
    <img src="https://img.shields.io/badge/Core-Tauri%20v2%20%2B%20Rust-0E284D?style=flat-square&logo=rust" alt="Tauri v2 + Rust" />
    <img src="https://img.shields.io/badge/UI-React%2019%20%2B%20TanStack-00A0FF?style=flat-square&logo=react" alt="React 19 + TanStack" />
    <img src="https://img.shields.io/badge/Tests-56%20Passing%20(40%20Rust%20%2B%2016%20Vitest)-10B981?style=flat-square" alt="56 Tests Passing" />
  </p>
</div>

---

## 🎯 الرؤية والفوائد (Product Vision & Benefits)

**CloneBox** يحل جذرياً معاناة إعادة تهيئة الأجهزة ونقل البرامج وبيئات العمل البرمجية في نظام Windows عبر صيغة حزم مفهرسة ذكية (`.clonebox`) تفصل بين ملفات التشغيل، الذاكرة والإعدادات، الكاش، والريجستري، بدلاً من الحلول التقليدية الجامدة أو باهظة التكلفة.

### المشكلات التي يعالجها CloneBox
| المشكلة التقليدية | كيف يعالجها CloneBox |
| :--- | :--- |
| **تبعثر ملفات البرامج** بين `Program Files` و`AppData` و`ProgramData` والريجستري والاختصارات | **محلل البصمة العميقة (Deep Footprint Analyzer):** يجمع تلقائياً مجلد التثبيت، بيانات الذاكرة، مفاتيح `HKCU`/`HKLM`، الاختصارات `.lnk`، ومتغيرات البيئة في لقطة واحدة مترابطة. |
| **تشعب بيئات التطوير** (`Flutter`, `Android SDK`, `Node.js`, `Node-RED`, `Python`, `Rust`, `VS Code`) | **وصفات ذكية ومصفوفة ترابطات:** اكتشاف تلقائي عبر `PATH` و`ENV` مع اقتراح تغليف المكونات المرتبطة كحزمة متكاملة (**Bundle**) وإعادة تعيين `ENV` تلقائياً (`WM_SETTINGCHANGE`). |
| **جمود الحزم التقليدية** (فك الكل أو ترك الكل) | **التغليف والفك الطبقي (Modular Layers):** كتل مضغوطة ومفهرسة بشكل مستقل تسمح بفك التشغيل فقط، حقن الذاكرة فقط، تجاهل الكاش، أو **دمج الكاش فقط (Smart Cache Merge)**. |
| **مخاطر الفشل أو تلف الملفات أثناء النقل/الاستعادة** | **حماية شاملة قبل وأثناء وبعد التنفيذ:** `Preflight Guard`، `Dry-Run`، حارس العمليات المفتوحة، تراجع تلقائي (`Transactional Rollback`)، تحقق `SHA-256` لكل كتلة، وتشفير اختياري `AES-256-GCM`. |

---

## ✨ المميزات الأساسية (Core Features)

### 1. الاكتشاف الذكي وبيئات التطوير (`Smart Discovery Engine`)
- **مسح البرامج المثبتة:** قراءة مفاتيح `Uninstall` في `HKLM` و`WOW6432Node` و`HKCU` مع استخراج الأيقونات الحقيقية من `.exe`/`.ico`/`.dll` وتقدير الأحجام بدقة.
- **7 وصفات مدمجة لبيئات التطوير (`Dev Stack Recipes`):**
  - `Flutter` (SDK + `PUB_CACHE` + `.gradle` + الترابط مع Android SDK / JDK / Git)
  - `Node.js + Node-RED` (`node`, `npm`, `%APPDATA%\npm`, `~/.node-red`)
  - `Android SDK` (`ANDROID_HOME`, `ANDROID_SDK_ROOT`, `~/.android/debug.keystore`)
  - `Python` (`python`, `Scripts`, `pip` cache)
  - `Rust / Cargo` (`.cargo`, `.rustup`, `CARGO_HOME`, `RUSTUP_HOME`)
  - `VS Code` (`Code\User` settings/keybindings/snippets + `.vscode\extensions` + فصل الكاش)
  - `Dev Dotfiles & Shell Profile` (`.gitconfig`, `.npmrc`, `Windows Terminal`, PowerShell `$PROFILE`, ولقطة مرجعية لـ `winget` / `npm -g` / `pip freeze`)
- **تصنيف أمان نقل المسارات (`Relocation Safety Classifier`):**
  - 🟢 **آمن للنقل (`Relocatable`):** يمكن نقله لأي قرص بحرية.
  - 🟡 **آمن مع إعادة تعيين (`Relocatable with Remap`):** يحدث المحرك متغيرات البيئة والريجستري وملفات الإعدادات النصية تلقائياً.
  - 🔴 **ثابت المسار (`Pinned`):** مسارات حساسة يُنصح بإبقائها في موضعها الافتراضي.

### 2. التغليف الطبقي ومعالج "نكست نكست" (`Modular Packaging & Next-Next Wizard`)
- **فصل الطبقات داخل الحزمة:** `runtime`، `memory.<subkey>` (اختيار جزئي لعناصر الذاكرة)، `cache`، `registry`، `env`، `shortcuts`.
- **ضغط مرن ومتعدد المستويات:** مستويات `1–9` عبر `flate2` (سرعة عالية) ومستويات `10–19` عبر `brotli` (نسبة ضغط أعلى)، مع فلترة ذكية للملفات المؤقتة (`glob`) وحماية من حلقات `NTFS Junctions / Symlinks`.
- **تشفير اختياري قوي:** حماية الحزم بكلمة مرور عبر `AES-256-GCM` واشتقاق مفاتيح `PBKDF2-HMAC-SHA256` (100,000 دورة) مع مسح المفاتيح من الذاكرة (`zeroize`).
- **معالج التثبيت السهل (`Next-Next Wizard`):** تعديل مسارات المجلدات الثقيلة فقط مع معاينة فورية لتغييرات متغيرات البيئة (`ENV Preview`)، إعادة كتابة المسارات داخل `.json`/`.ini`/`.cfg`/`.xml`/`.npmrc`/`.toml`/`.env`، إعادة بناء اختصارات `.lnk`، وبث `WM_SETTINGCHANGE` لتفعيل `PATH` فوراً دون إعادة تشغيل.
- **دمج الكاش الذكي (`Smart Cache Merge`):** الوصول العشوائي لكتلة `.cache` فقط عبر `index.json` لتعويض الملفات المحذوفة دون الكتابة فوق الملفات الأحدث.
- **تصدير كمثبّت ذاتي (`Self-Extracting .exe`):** دمج الحزمة مع مشغل Rust مستقل (`clonebox-sfx-stub`) بلاحقة `CBXSFX01` لتعمل الحزمة على أي جهاز Windows حتى بدون تثبيت CloneBox.

### 3. الصيانة، ناقل الأقراص، وتكامل Windows الأصلي
- **ناقل الأقراص المحلي (`Local Drive Mover`):** نقل البرامج أو مجلدات الكاش الضخمة بين الأقراص (مثل `C:` ← `D:`) مع تحقق `SHA-256` لكل ملف عبر استراتيجيتين: إنشاء `NTFS Directory Junction` أو تحديث الريجستري و`ENV`.
- **الحذف النظيف (`Clean Purge`):** إزالة شاملة للبرنامج وآثاره في `AppData` والريجستري مع خيار أخذ نسخة احتياطية قبل الحذف.
- **تكامل Windows الاحترافي:**
  - **منع تكرار الفتح (`Single Instance IPC`):** عبر منفذ `127.0.0.1:47839` لرفع النافذة المفتوحة وتمرير ملف `.clonebox` عند النقر المزدوج عليه.
  - **ربط امتداد `.clonebox` في الريجستري (`File Association`)** لفتح الحزم مباشرة في معالج الاستعادة.
  - **حارس العمليات المفتوحة (`Running Process Guard`):** كشف العمليات التي تقفل المجلدات المستهدفة عبر `Toolhelp32` و`Windows Restart Manager` مع إغلاق آمن بضغطة زر.
  - **شريط التقدم على شريط المهام (`ITaskbarList3`)** + **صينية النظام (`System Tray`)** + **إشعارات WinRT Action Center الأصلية** + **الرفع الذكي لصلاحيات المسؤول (`UAC Elevation`)**.
- **واجهة حديثة بوضع فاتح افتراضي (`Light Mode`):** مبنية بألوان شعار CloneBox (`#00A0FF`) مع استوديو ألوان كامل، موازنة تباين تلقائية بمعيار `WCAG AAA/AA`، ودعم ثنائي اللغة (`العربية RTL` / `English LTR`) وخطوط `Cairo` / `Tajawal` / `Almarai` / `Inter` / `Roboto` / `Plus Jakarta Sans`.

---

## 🗂️ خريطة الشاشات (Application Screens)

1. **المستكشف (`/`):** تبويب البرامج المثبتة (`TanStack Table + Virtual`) وتبويب بيئات التطوير، تحديد متعدد، ومفتش البصمة العميق.
2. **معالج التغليف (`/pack`):** معالج من 4 خطوات (المكونات والترابطات ← الطبقات والمسارات ← الأمان والتشفير/SFX ← التقدم الحي).
3. **معالج الاستعادة و"نكست نكست" (`/restore`):** سحب وإفلات `.clonebox`، أوضاع الفك الأربعة، معاينة `ENV`، فحص `Preflight` و`Dry-Run`، التنفيذ مع `Rollback`، وفحص الجاهزية بعد الفك.
4. **خزنة الحزم (`/vault`):** إدارة الحزم المحلية، معاينة الطبقات، التحقق من سلامة `SHA-256`، والتصدير كـ `.exe`.
5. **ناقل الأقراص والسجلات (`/mover`):** مؤشر مساحة الأقراص، النقل المحلي، الحذف النظيف، وسجل العمليات الدائم مع التصدير (`JSON` / `CSV`).
6. **الإعدادات والمظهر (`/settings`):** استوديو الألوان والتباين، اللغة والخطوط، مسارات الخزنة، ضغط الحزم، فلاتر الاستبعاد، وربط امتداد `.clonebox`.

---

## 📦 مواصفات صيغة الحزمة `.clonebox`

```text
package.clonebox
├── Header (32 bytes)         # "CLONEBX1" + format_version + flags + index_offset + index_length
├── Crypto Header (optional)  # 16B PBKDF2 salt + 12B base AES-GCM nonce
├── Layer Blocks              # كتل مستقلة مضغوطة (flate2 / brotli) ومؤمنة بـ SHA-256 واختيارياً AES-256-GCM
│   ├── <app_id>.runtime
│   ├── <app_id>.memory.<subkey>
│   ├── <app_id>.cache
│   ├── <app_id>.registry     # مفاتيح HKCU/HKLM بمسارات مرمّزة ({{USER_PROFILE}}, {{INSTALL_ROOT:...}})
│   ├── <app_id>.env          # متغيرات البيئة (PATH, ANDROID_HOME, PUB_CACHE...)
│   ├── <app_id>.shortcuts    # تعريفات الاختصارات لإعادة بنائها نظيفاً
│   ├── icon.<app_id>
│   └── manifest.json
└── index.json                # فهرس الإزاحات (byte offsets) للوصول العشوائي لأي طبقة
```

---

## 🛠️ البنية التقنية (Tech Stack)

| الطبقة | التقنيات المستخدمة |
| :--- | :--- |
| **Desktop Core** | Tauri `2.x`, Rust (`edition 2021`), `windows 0.62`, `winreg 0.56`, `tokio` |
| **Archive & Security** | `flate2`, `brotli`, `ring` (`AES-256-GCM` + `PBKDF2-HMAC-SHA256`), `sha2`, `zeroize`, `walkdir`, `glob` |
| **Frontend Framework** | React `19`, TypeScript `5.7`, Vite `8`, Tailwind CSS `3.4`, Lucide Icons |
| **State & Data** | `@tanstack/react-router`, `@tanstack/react-query`, `@tanstack/react-table`, `@tanstack/react-virtual`, `zustand`, `zod` |
| **Testing** | `vitest` + `jsdom` (Frontend Unit & UI Flows), `cargo test` (Rust Unit + Isolated E2E Simulations) |

---

## 🚀 التشغيل، الاختبار، والبناء (Getting Started)

### المتطلبات
- **Windows 10 / 11** مع **Microsoft Edge WebView2**
- **Node.js 22+** و **Rust (`rustc` / `cargo`)**

### التثبيت والتشغيل التطويري
```powershell
npm install
npm run tauri dev
```

### تشغيل الاختبارات الشاملة (`56` اختباراً)
```powershell
# فحص الأنواع وبناء الواجهة
npm run type-check
npm run build

# اختبارات الواجهة وتدفقات المستخدم (16 اختباراً عبر Vitest)
npm run test

# اختبارات محرك Rust للوحدات + 7 اختبارات محاكاة End-to-End معزولة (40 اختباراً)
cd src-tauri
cargo test
```

### بناء النسخة النهائية (`Release Build`)
```powershell
# بناء مشغل التثبيت الذاتي SFX ثم بناء التطبيق التنفيذي الرئيسي
cd src-tauri
cargo build --release --bin clonebox-sfx-stub
cd ..
npx tauri build --no-bundle
```
تُنتج الملفات التنفيذية النهائية في:
- `src-tauri/target/release/clonebox.exe`
- `src-tauri/target/release/clonebox-sfx-stub.exe`
