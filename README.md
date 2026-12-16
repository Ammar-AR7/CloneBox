<div align="center">
  <img src="public/logo.png" alt="CloneBox Logo" width="128" />
  <h1>CloneBox</h1>
  <p>
    <strong>تطبيق سطح مكتب متكامل لتغليف واستنساخ ونقل واستعادة برامج Windows وبيئات التطوير البرمجية</strong><br />
    <em>Modular Windows Application &amp; Developer-Stack Packager, Migrator, and Restorer built with Tauri v2, Rust, and React 19</em>
  </p>

  <p>
    <img src="https://img.shields.io/badge/Version-v1.0.0-00A0FF?style=flat-square" alt="Version 1.0.0" />
    <img src="https://img.shields.io/badge/Platform-Windows%2010%20%2F%2011-00A0FF?style=flat-square&logo=windows" alt="Windows 10/11" />
    <img src="https://img.shields.io/badge/Core-Tauri%20v2%20%2B%20Rust-0E284D?style=flat-square&logo=rust" alt="Tauri v2 + Rust" />
    <img src="https://img.shields.io/badge/UI-React%2019%20%2B%20TanStack-00A0FF?style=flat-square&logo=react" alt="React 19 + TanStack" />
    <img src="https://img.shields.io/badge/Tests-64%20Passing%20(44%20Rust%20%2B%2020%20Vitest)-10B981?style=flat-square" alt="64 Tests Passing" />
    <img src="https://img.shields.io/badge/Docs-DOCUMENTATION.md-10B981?style=flat-square" alt="Documentation" />
  </p>

  <p>
    <a href="DOCUMENTATION.md">📘 الدليل والتوثيق الشامل (DOCUMENTATION.md)</a>
  </p>
</div>

---

## 🎯 الرؤية والفوائد (Product Vision & Benefits)

**CloneBox** يحل جذرياً معاناة إعادة تهيئة الأجهزة ونقل البرامج وبيئات العمل البرمجية في نظام Windows عبر صيغة حزم مفهرسة ذكية (`.clonebox`) تفصل بين ملفات التشغيل، الذاكرة والإعدادات، الكاش، والريجستري، مع واجهة واضحة تجمع بين البساطة لأي مستخدم والدقة التقنية للمبرمجين.

### المشكلات التي يعالجها CloneBox
| المشكلة التقليدية | كيف يعالجها CloneBox |
| :--- | :--- |
| **تبعثر ملفات البرامج** بين `Program Files` و`AppData` و`ProgramData` والريجستري والاختصارات | **محلل البصمة العميقة (Deep Footprint Analyzer):** يجمع تلقائياً مجلد التثبيت، بيانات الذاكرة، مفاتيح `HKCU`/`HKLM`، الاختصارات `.lnk`، ومتغيرات البيئة في لقطة واحدة مترابطة. |
| **تشعب بيئات التطوير** (`Flutter`, `Android Studio`, `Android SDK`, `Gradle`, `Node.js`, `Python`, `Rust`, `VS Code`) | **تكامل مترابط ذكي + بيئات مخصصة:** يربط تلقائياً بين Flutter و`PUB_CACHE` و`~/.gradle` و`Android SDK` و`~/.android`، ويربط **Android Studio ديناميكياً عند وجوده** فقط، مع دعم إضافة **بيئات تطوير مخصصة (`Custom Dev Stacks`)** بالكامل. |
| **صعوبة الفهم والمصطلحات المعقدة** مثل `NTFS Junction` و`ENV Remap` و`Cache Merge` | **جولة إرشادية تفاعلية + شرح ثنائي المستوى:** جولة Spotlight خطوة بخطوة، ودليل داخلي مبسط، وتلميحات `PlainTechHint` تشرح لكل مستخدم ما الذي سيحدث بلغة بسيطة مع قسم تقني اختياري قابل للطي للمطورين والذكاء الاصطناعي. |
| **جمود الحزم التقليدية** (فك الكل أو ترك الكل) | **التغليف والفك الطبقي (Modular Layers):** كتل مضغوطة ومفهرسة بشكل مستقل تسمح بفك التشغيل فقط، حقن الذاكرة فقط، تجاهل الكاش، أو **دمج الكاش فقط (Smart Cache Merge)**. |
| **مخاطر الفشل أو تلف الملفات أثناء النقل/الاستعادة** | **حماية شاملة قبل وأثناء وبعد التنفيذ:** `Preflight Guard`، `Dry-Run`، حارس العمليات المفتوحة، تراجع تلقائي (`Transactional Rollback`)، تحقق `SHA-256` لكل كتلة، وتشفير اختياري `AES-256-GCM`. |

---

## ✨ المميزات الأساسية (Core Features)

### 1. المستكشف الذكي والفلاتر والأيقونات عالية الدقة (`Smart Discovery Engine`)
- **فلاتر ذكية للبرامج (`Smart App Filters`):** تصفية فورية بأزرار بعدّادات حية لعرض **الشغالة الآن (`Running Now`)** مع نقطة خضراء حية، **الألعاب (`Games`)**، **برامج النظام والتعريفات (`System`)**، **أدوات التطوير (`Dev Tools`)**، **المتصفحات والوسائط (`Browsers & Media`)**، و**البرامج الضخمة (`>500MB`)**.
- **أيقونات أوضح حتى `96×96` بكسل:** استخراج الأيقونات الحقيقية من `.png` / `.ico` (أعلى إطار دقة) وWin32 `PrivateExtractIconsW` (`96/64/48px`) مع تنعيم RGBA مسبق الضرب بألفا.
- **8 وصفات مدمجة لبيئات التطوير + بيئات مخصصة (`Custom Dev Stacks`):**
  - `Flutter Complete Ecosystem`: SDK + `PUB_CACHE` + `FVM` + `~/.gradle` (`GRADLE_USER_HOME`) + `Android SDK` (`ANDROID_HOME`) + `~/.android` (`AVDs` و`debug.keystore`) + الترابط الديناميكي مع **Android Studio** إن كان مثبتاً.
  - `Android Studio & JDK / AVD` (يرصد مجلدات `AndroidStudio*` تلقائياً دون خلط ملفات Chrome).
  - `Node.js & Node-RED` (`npm`, `%APPDATA%\npm`, `~/.node-red`, `pnpm`)، `Android SDK & Gradle`، `Python & Pip/uv`، `Rust & Cargo`، `Visual Studio Code`، و`Developer Dotfiles & Terminal`.
  - **بيئات التطوير المخصصة:** أضف أي بيئة عمل خاصة بك، عدّلها أو احذفها، انقلها بين الأقراص، أو غلّفها في `.clonebox`.
- **تصنيف أمان نقل المسارات (`Relocation Safety`):** 🟢 آمن للنقل | 🟡 آمن مع تحديث `ENV`/الريجستري | 🔴 مثبّت في مساره.

### 2. واجهة مريحة، قائمة جانبية ثابتة، وجولة تعريفية
- **قائمة جانبية وشريط علوي ثابتان:** التمرير يحدث داخل محتوى الصفحة فقط (`#clonebox-main-scroll`) دون تحرك القائمة الجانبية.
- **جولة إرشادية تفاعلية (`Guided Tour`) + الدليل المبسط:** جولة سريعة أو كاملة تسلط الضوء على كل شاشة مع إمكانية إعادة تشغيلها في أي وقت من الشريط العلوي أو الإعدادات، إضافةً إلى شروحات يومية مبسطة داخل المعالجات مع تفاصيل تقنية قابلة للفتح عند الحاجة.

### 3. التغليف الطبقي ومعالج "نكست نكست" وناقل الأقراص وتكامل Windows
- **التغليف الطبقي:** فصل `runtime`، `memory.<subkey>`، `cache`، `registry`، `env`، `shortcuts` بضغط `flate2` (`1–9`) و`brotli` (`10–19`)، تشفير اختياري `AES-256-GCM` (`PBKDF2-HMAC-SHA256` + `zeroize`)، وتصدير كمثبّت ذاتي **`.exe` (`CBXSFX01`)**.
- **ناقل الأقراص المحلي والحذف النظيف:** نقل البرامج ومجلدات الكاش الثقيلة بين الأقراص (`C:` ← `D:`) عبر `NTFS Directory Junction` أو تحديث الريجستري و`ENV` مع تحقق `SHA-256`، وحارس العمليات المقفولة (`Process Guard`).
- **تكامل Windows الأصلي:** منع فتح التطبيق أكثر من مرة (`Single Instance IPC 127.0.0.1:47839`)، ربط امتداد `.clonebox`، شريط التقدم على شريط المهام (`ITaskbarList3`)، صينية النظام (`System Tray`)، إشعارات `WinRT`، والرفع الذكي لصلاحيات `UAC`.

> للتفاصيل المعمارية الكاملة ومواصفات الصيغة الثنائية وجدول الـ 33 أمر IPC راجع [**DOCUMENTATION.md**](DOCUMENTATION.md).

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
