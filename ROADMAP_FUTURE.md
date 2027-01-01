# 🗺️ CloneBox — خارطة الطريق والتحسينات المستقبلية (Roadmap)

هذا الملف يوثّق ما أُنجز حديثاً في **`v1.2.0 (Beta)`** و**`v1.3.0 → v2.0.0`** و**`v2.1.0`** وما هو مقترح للتطوير في الإصدارات القادمة.

---

## 1. تحسينات وضوح التنبيهات والتجربة — ✅ مكتمل في `v1.2.0 (Beta)`

### أ. تعريب نصوص تنبيهات القابلية للنقل بلغة يومية مبسطة ✅
- **ما تم تنفيذه:** إضافة [portabilityMessages.ts](src/core/i18n/portabilityMessages.ts) لربط جميع رموز التحذير الصادرة من نواة Rust (18 رمزاً منها `dpapi_machine_bound`، `dpapi_token`، `com_clsid`، `requires_admin`، `kernel_driver_anticheat`، `android_emulator_driver`، `vs_msi_instance_bound`، `vsconfig_available`، `wsl_hyperv_bound`، `wsl_export_hint`، `db_service_bound`، `python_venv_hardcoded`، `msvc_linker_dependency`، `ssh_device_trust`، `uwp_sandbox`، `windows_service`، `env_path_remap`) بنصوص عربية وإنجليزية يومية مبسطة داخل [StepLayers.tsx](src/features/pack/StepLayers.tsx)، [DevStacksGrid.tsx](src/features/explorer/DevStacksGrid.tsx)، و[FootprintInspectorModal.tsx](src/features/explorer/FootprintInspectorModal.tsx).
- **الطمأنة والتفاصيل:** أُضيف سطر طمأنة ثابت بأن **عملية التغليف آمنة وتقرأ الملفات فقط بدون أي تعديل على الجهاز** مع قسم تقني قابل للطي للمطورين (`[{code}] {rawMessage}`).

### ب. فصل تعريفات تسريع محاكي Android (`AEHD / HAXM`) عن تصنيف `Anti-Cheat` ✅
- **ما تم تنفيذه:** في [footprint.rs](src-tauri/src/discovery/footprint.rs)، تصنّف `assess_portability_with_recipe` الآن `aehd.sys` و`intelhaxm.sys` ومسارات `Android_Emulator_Hypervisor_Driver` / `Hardware_Accelerated_Execution_Manager` تحت `android_emulator_driver` (`severity: "info"`, `has_drivers: false`, `portability_tier: "relocatable_remap"`) باللون الهادئ بدلاً من `kernel_driver_anticheat` الأحمر.

### ج. تقليل الإيجابيات المحتملة غير المتعلقة ببيئة معينة (`dev_dotfiles`) ✅
- **ما تم تنفيذه:** إضافة استبعادات مديري الحزم والكاش (`composer`, `npm-cache`, `pip`, `nuget`...) في `is_broad_vendor_dir_name`، وإضافة `is_generic_subdir_name`، وتخطي الفحص العميق العام للبيئة التركيبية `dev_dotfiles` في [footprint.rs](src-tauri/src/discovery/footprint.rs) لمنع ظهور `Composer\files` دون المساس بالملفات الحقيقية مثل `.gitconfig` وWindows Terminal وkeystores.

---

## 2. ميزات `v1.2.0` المُنجزة (مكتملة في `v1.2.0 (Beta)`)

- **التصدير الذكي لإعدادات Visual Studio (`.vsconfig`) ✅:** استخراج `build_vsconfig_json_for_visual_studio()` في [recipes.rs](src-tauri/src/discovery/recipes.rs) وحفظه في `PackageManifest.vsconfig_json` وكتلة `visual_studio.vsconfig` داخل الأرشيف ومجلد المثبّت مع إشعار `vsconfig_available`.
- **إرشاد نقل وتصدير WSL2 / Docker (`wsl_export_hint`) ✅:** إضافة تلميح `wsl_export_hint` غير المعطِّل في وصفة `docker` لتوضيح أوامر `wsl --export` / `wsl --import` بوضوح بالعربية والإنجليزية.
- **حماية حد 4 جيجابايت في Windows PE ومجلد المثبّت بأيقونة الحزمة (`Icon-Branded Installer Folder`) ✅:** إضافة وضع `installer_folder` وإعادة التوجيه التلقائي فوق `3.5 GiB` (`3,758,096,384` بايت بالواجهة) / `3_800_000_000` بايت (`~3.54 GiB` بنواة Rust) إلى `<PackageName>/` بأيقونة مخصصة (`package.ico` + `desktop.ini`) ومثبّت مرافق `<PackageName>-Setup.exe` + `<PackageName>.clonebox`، إضافةً لأداة الإنقاذ بنقرة واحدة (`convert_package_to_installer_folder`) في الخزنة ومعالج الاستعادة.
- **توحيد الإصدار الديناميكي (`APP_VERSION`) واختبارات التوافق والاستجابة (`Regression Suite`) ✅:** حقن `__APP_VERSION__` عبر Vite في `AppShell` و`EngineIntegrationPanel`، وإضافة [v120.features.test.tsx](src/__tests__/v120.features.test.tsx) (`46` اختبار Vitest إجمالاً عبر `9` ملفات) و`sim_8_v120_installer_folder_companion_stub_and_rescue` في [simulation_e2e.rs](src-tauri/tests/simulation_e2e.rs) (`105` اختبارات Rust = `97` وحدة + `8` E2E).

---

## 3. حزمة `v1.3.0 → v2.0.0` المُنجزة — ✅ مكتمل ومُتحقَّق منه

- **مستعيد عقود النظام واختبارات الدخان الحقيقية (`archive/contracts.rs`) ✅:** إضافة `C:\ProgramData\Microsoft\VisualStudio\Setup` (كـ `Pinned`) لوصفة `visual_studio` في [recipes.rs](src-tauri/src/discovery/recipes.rs)، وتسجيل COM DLLs (`regsvr32.exe /s` لـ `x64`/`x86`)، والكتابة المزدوجة في الريجستري (`KEY_WOW64_64KEY` و`KEY_WOW64_32KEY`) لمفاتيح `KitsRoot10` و`Microsoft SDKs\Windows\v10.0` باكتشاف ديناميكي لأحدث SDK مكتمل (`um\x64\kernel32.lib`)، مع اختبارات دخان حقيقية (`rustc` compile+link، `vswhere`، `pip`، `node`، `flutter`...) وزر **`auto_repair_os_contracts`** لإصلاح العقود دون إعادة فك الأرشيف.
- **مراجعة الوصفات الـ 21 والحكم الصادق على القابلية للنقل (`PortabilityVerdict`) ومُعيدي كتابة `tokens.rs` ✅:** إضافة `PortabilityVerdict` (`high` / `medium` / `low`, `willWorkItems` / `limitationsItems`) لجميع الوصفات الـ 21 في [recipes.rs](src-tauri/src/discovery/recipes.rs) وعرضه في `DevStacksGrid` و`FootprintInspectorModal` و`StepComponents` و`StepLayers` مع ترجمات [portabilityMessages.ts](src/core/i18n/portabilityMessages.ts)، وإضافة إعادة كتابة المسارات لـ `.android\avd\*.ini` و`pyvenv.cfg` وVS Code/Cursor `extensions.json` في [tokens.rs](src-tauri/src/archive/tokens.rs).
- **إعادة تصميم الخطوة 2 في الاستعادة (`Runtime-First Step2HeavyPaths`) ✅:** إبراز مسارات تثبيت البرامج الأساسية أولاً ودائماً، ونقل التفاصيل العميقة والمتقدمة (`AppData`، الكاش الثقيل، `ENV`، `NTFS Junction`/الاختصارات) إلى Accordion قابل للطي (مطوي افتراضياً في `full`/`custom` ومفتوح تلقائياً في `memory_only`/`cache_merge`).
- **الفك والحذف الاختياري (`ArchiveCleanupMode` + `NTFS/ReFS Sparse`) ✅:** دعم `keep` و`delete_after_success` و`streaming_reclaim` (`FSCTL_SET_SPARSE` + `FSCTL_SET_ZERO_DATA` بحد `64 KiB` داخلي آمن في [format.rs](src-tauri/src/archive/format.rs) و[restorer.rs](src-tauri/src/archive/restorer.rs)) مع تعطيل تلقائي على `FAT32`/`exFAT`/SFX النشط وتحذير أحمر + تأكيد إلزامي.
- **محرك بروفايلات وحسابات المتصفحات (`discovery/browsers.rs`) وإصلاح `key4.db` ✅:** اكتشاف Chrome/Edge/Brave/Opera/Vivaldi/Firefox مع فصل الذاكرة والكاش، وإصلاح خطأ تصنيف `key4.db` كـ DPAPI في [footprint.rs](src-tauri/src/discovery/footprint.rs)، والتصنيف الصادق (`firefox_portable_nss` مقابل `chromium_dpapi_v10` / `chromium_app_bound_v20` بدون تجاوز)، وإرفاق `Passwords.csv` المشفر اختيارياً بـ `AES-256-GCM`، والتحقق بعد الاستعادة (`BrowserVerificationResult`).
- **درع الحذف النظيف وشبكة أمان النظام (`src-tauri/src/safety.rs`) ✅:** إخفاء ومنع حذف مكونات Windows والتعريفات والمكتبات الأساسية ومضادات الفيروسات و`CloneBox`، وقفل تطبيقات `system_bound` مع زر `launch_official_uninstaller`، وحظر الجذور غير الآمنة (`[SYSTEM_PROTECTED_APP]` / `[UNSAFE_DELETE_ROOT]`) في [mover.rs](src-tauri/src/mover.rs)، وإضافة `Windows Restore Point`، ولقطات `ENV Snapshots` الدائمة (`JSON` + `.reg` v5.00 مع الاحتفاظ بآخر 20 لقطة، `diff_env_backup`، `restore_env_backup` مع `WM_SETTINGCHANGE`، ومنقّي/مدمج `PATH`) في [EngineIntegrationPanel.tsx](src/features/settings/components/EngineIntegrationPanel.tsx).
- **إصلاح تغليف وفك الملفات المفردة (مثل `.gitconfig` و`.npmrc`) ✅:** إصلاح `tokenize_root_for_path` في [packer.rs](src-tauri/src/archive/packer.rs) وإضافة حارس توافق عكسي في [restorer.rs](src-tauri/src/archive/restorer.rs) لضمان استعادة الملفات المفردة كملفات حقيقية وليس مجلدات (مثال `.gitconfig/.gitconfig`)، مع تغطيته في `sim_9_v200_contracts_browsers_sparse_and_purge_shield`.
- **التحقق الشامل بالاختبارات (`56` أمر IPC، `v2.0.0`) ✅:** إضافة [v200.features.test.tsx](src/__tests__/v200.features.test.tsx) (`52` اختبار Vitest عبر `10` ملفات) و`sim_9_v200_contracts_browsers_sparse_and_purge_shield` في [simulation_e2e.rs](src-tauri/tests/simulation_e2e.rs) (`134` اختبار Rust = `125` وحدة + `9` E2E)، واجتياز `npx tsc --noEmit` و`npm run build` بصفر أخطاء.

---

## 4. حزمة `v2.1.0` المُنجزة — ✅ مكتمل ومُتحقَّق منه

- **أتمتة بيئة Flutter الكاملة + إصلاح Rust وPython وPHP/.NET/Java ✅:** إضافة `repair_flutter_ecosystem` و`smoke_check_flutter_doctor` (تحليل `flutter doctor -v`) و`repair_rust_ecosystem` و`repair_python_venv_launchers` في [contracts.rs](src-tauri/src/archive/contracts.rs)، واستدعاء `auto_repair_os_contracts_with_roots` تلقائياً في [restorer.rs](src-tauri/src/archive/restorer.rs)، وإضافة مُعيدي كتابة `local.properties` و`.flutter_settings` و`php.ini` و`NuGet.Config` وMaven `settings.xml` في [tokens.rs](src-tauri/src/archive/tokens.rs).
- **الكشف الثلاثي الصارم للبيئات الـ 21 (`detected` / `partial` / `not_detected`) ✅:** إزالة الإيجابيات الكاذبة (مثل `.android\debug.keystore` بدون SDK أو `dart` بدون Flutter) في [recipes.rs](src-tauri/src/discovery/recipes.rs) مع `detection_status` و`detection_note` في [models.rs](src-tauri/src/models.rs).
- **واجهة بيئات التطوير الهادئة + `DevStackDetailsModal` + برومبت الذكاء الاصطناعي ✅:** بطاقات مدمجة بشارة حالة واحدة ووصف عربي مختصر وفلتر `ملفات متبقية (ناقصة)` في [DevStacksGrid.tsx](src/features/explorer/DevStacksGrid.tsx)، ونافذة [DevStackDetailsModal.tsx](src/features/explorer/DevStackDetailsModal.tsx) مع خطوات PowerShell قابلة للنسخ وزر نسخ برومبت AI (وفي [Step4Execution.tsx](src/features/restore/components/Step4Execution.tsx) عند فشل أي اختبار دخان).
- **تمرير موحّد وكثافة عرض أعلى بـ 1.5× في المستكشف ✅:** ربط `useVirtualizer` مباشرةً بـ `#clonebox-main-scroll` مع ترويسة ثابتة وصفوف مدمجة (~`62px`) في [InstalledAppsTable.tsx](src/features/explorer/InstalledAppsTable.tsx).
- **فاحص التحديثات التلقائي الاختياري من GitHub ✅:** إضافة [updater.rs](src-tauri/src/updater.rs) (فحص `Ammar-AR7/CloneBox` عبر `curl.exe` + تحقق `SHA-256`) وربطه بـ `App.tsx` و`AppShell.tsx` و`EngineIntegrationPanel.tsx`.
- **اكتشاف وتثبيت تطبيقات Microsoft Store / MSIX / UWP بأمان ✅:** إضافة [store_apps.rs](src-tauri/src/discovery/store_apps.rs) ودمجه بدون تكرار في [discovery/mod.rs](src-tauri/src/discovery/mod.rs) و[footprint.rs](src-tauri/src/discovery/footprint.rs) مع عزل بيانات `%LOCALAPPDATA%\Packages\<PFN>` فقط واحترام `TrustedInstaller`/DRM، وإضافة أمر **`run_store_install_command`** الآمن (`winget` مع بث حي عبر `clonebox://store-install-log` داخل [Step3Preflight.tsx](src/features/restore/components/Step3Preflight.tsx)) — **`59` أمر IPC و`4` أحداث إجمالاً**.
- **التغطية العميقة لبرامج الذكاء الاصطناعي والـ IDEs وإضافاتها ✅:** إضافة `discover_ai_desktop_extra_layers` (Antigravity / Gemini Desktop / Claude Desktop & Code / ChatGPT & Codex / Cursor / Windsurf / Ollama / LM Studio) و`discover_ide_extra_layers` (VS Code / Insiders / VSCodium / Antigravity IDE / Zed / Sublime Text / JetBrains / Android Studio) في [footprint.rs](src-tauri/src/discovery/footprint.rs).
- **درع حماية مفاتيح الريجستري ✅:** إضافة `is_safe_delete_registry_key()` في [safety.rs](src-tauri/src/safety.rs) وتفعيله داخل `validate_purge_config_safety` وقبل `delete_registry_subtree` في [mover.rs](src-tauri/src/mover.rs) برمز `[SYSTEM_PROTECTED_APP] [UNSAFE_REGISTRY_KEY]`.
- **التحقق الشامل لـ `v2.1.0` ✅:** إضافة [v210.features.test.tsx](src/__tests__/v210.features.test.tsx) (`58` اختبار Vitest عبر `11` ملفاً) + `155` اختبار Rust (`145` وحدة في `clonebox_lib` + `1` اختبار `clonebox` + `9` E2E في `simulation_e2e`) = **`213`** اختباراً ناجحاً، `0` أخطاء، `0` تحذيرات.

- **تحسينات `v2.1.1` ✅:** إصلاح فلترة المجلدات الثقيلة ومتغيرات البيئة في [Step2HeavyPaths.tsx](src/features/restore/components/Step2HeavyPaths.tsx) للأوضاع غير الكاملة (`custom`/`cache_merge`/`memory_only`)، وإضافة أيقونات العلامات الرسمية الخفيفة لكل الـ 21 بيئة تطوير في [devStackIcons.tsx](src/features/explorer/devStackIcons.tsx)، وتعميم الحفظ والاستعادة التلقائية عند التبديل لصلاحيات المسؤول (`UAC`) عبر `uacResumeProvider` في [useJobStore.ts](src/core/store/useJobStore.ts) و[AppShell.tsx](src/components/layout/AppShell.tsx) (مع الاستعادة التلقائية لموضع التمرير وحالة الاستعادة/التغليف/المستكشف/ناقل الأقراص) — **`61` اختبار Vitest + `155` اختبار Rust = `216` اختباراً ناجحاً**.

---

## 5. حزمة `v2.2.0` المُنجزة — ✅ مكتمل ومُتحقَّق منه

- **تقوية أمان وأداء ناقل الأقراص (`Local Drive Mover` & `Process Guard`) ✅:**
  - قائمة حظر صريحة لعمليات النظام الحرجة (`is_critical_system_process`) مع `isCritical`/`canTerminate` في [process_guard.rs](src-tauri/src/process_guard.rs) وتعطيل زر `Kill` لها.
  - تطبيق درع البرامج المحمية (`is_system_protected_app`) والجذور غير الآمنة (`is_safe_delete_root`) وكشف المجلدات المشتركة (`is_shared_vendor_parent_dir`) في [safety.rs](src-tauri/src/safety.rs) و[mover.rs](src-tauri/src/mover.rs) و[LocalMoverTab.tsx](src/features/mover/components/LocalMoverTab.tsx).
  - بث التقدم والإلغاء **منتصف الملفات الضخمة** (نسخ `0–72%` + تحقق SHA-256 `72–90%`) وزر **إلغاء** في الواجهة وفحص العمليات القافلة المسبق وكشف تعارض المسارات لجميع عناصر النقل المتعدد.
- **الترقية الذكية حسب الإصدار (`Version-Aware Smart Upgrade`) ✅:**
  - `compare_app_versions` المرنة (حتى 4 أجزاء + `prerelease` + `unknown`) في [updater.rs](src-tauri/src/updater.rs) وتصنيف `VersionComparison` / `UpgradeSafetyTier` في [restorer.rs](src-tauri/src/archive/restorer.rs).
  - شارات واضحة وأزرار **`تحديث البرنامج فقط وحفظ بياناتي`** و**`تخطّي البرنامج (الذاكرة فقط)`** في [Step3Preflight.tsx](src/features/restore/components/Step3Preflight.tsx).
- **شريط التقدم الحي لتحميل التحديثات (`WinHTTP Download Progress Bar`) ✅:**
  - قراءة `Content-Length` وبث `clonebox://update-download-progress` مع أمر `cancel_update_download` في [updater.rs](src-tauri/src/updater.rs) و[AppShell.tsx](src/components/layout/AppShell.tsx) و[EngineIntegrationPanel.tsx](src/features/settings/components/EngineIntegrationPanel.tsx).
- **تطبيق `.vsconfig` التلقائي لـ Visual Studio ✅:**
  - أوامر `detect_vs_installer_status` و`apply_vsconfig_workload` (بدون shell) في [contracts.rs](src-tauri/src/archive/contracts.rs) ومكوّن [VsConfigApplyCard.tsx](src/features/restore/components/VsConfigApplyCard.tsx).
- **التكامل التفاعلي مع `WSL2` و`Docker Desktop` ✅:**
  - وحدة [wsl.rs](src-tauri/src/wsl.rs) (`decode_wsl_output` UTF-16LE/UTF-8، `list_wsl_distros`، `export_wsl_distro`، `import_wsl_distro`) ومكوّن [WslDistrosCard.tsx](src/features/pack/components/WslDistrosCard.tsx).
- **نقل الخزنة عبر الشبكة المحلية (`LAN Vault Transfer`) ✅:**
  - وحدة [lan_transfer.rs](src-tauri/src/lan_transfer.rs) (محمية برمز PIN عشوائي، قفل بعد 5 محاولات خاطئة، مهلة 15 دقيقة، حظر عناوين IP العامة، ملف `.clonebox_part` مؤقت + تحقق SHA-256) ونافذة [LanTransferModal.tsx](src/features/vault/components/LanTransferModal.tsx).
- **التحقق الشامل لـ `v2.2.0` ✅:** `153` اختبار Rust (`--lib`) + `65` اختبار Vitest (`12` ملفاً منها [v220.features.test.tsx](src/__tests__/v220.features.test.tsx)) = **`218`** اختباراً ناجحاً، و`npx tsc --noEmit` بصفر أخطاء.

---

## 6. حزمة `v2.3.0` المُنجزة — ✅ مكتمل ومُتحقَّق منه

- **سياسات الضغط الثلاث (`CompressionPolicy`) ✅:**
  - `fast_skip`: السلوك السريع السابق (تخطي الامتدادات المضغوطة مسبقاً ≥ 4 KiB + فحص 3 شرائح).
  - `smart_probe_all` *(الافتراضي الجديد)*: إلغاء قائمة تخطي الامتدادات الثابتة وفحص كل ملف عبر 5 شرائح + تحليل الإنتروبي على GPU/CPU حتى لا يتم تخطي ملفات `.pak` القابلة للضغط بالخطأ.
  - `force_compress_all` *(خيار صريح «ضغط حقيقي لكل أنواع الملفات»)*: يحاول ضغط كل ملف فعلياً بالترميز المختار (`Deflate L1–9` / `Brotli L10–19`) مع الحفاظ على السقوط التلقائي إلى `CODEC_RAW` فقط إذا لم يصغر الحجم (ضمان عدم تضخيم الأرشيف).
- **محرك الحوسبة المتوازي بكرت الشاشة (`Direct3D 11 Compute` — HLSL `cs_5_0`) في [compute.rs](src-tauri/src/archive/compute.rs) ✅:**
  - مبني بالكامل فوق حزمة `windows 0.62` المثبّتة مسبقاً (بدون أي اعتماديات خارجية أو تحميلات إضافية — `0 MB` عبء إضافي)، ويعمل عبر DXGI/D3D11 على جميع كروت NVIDIA/AMD/Intel مع سقوط تلقائي آمن لـ `CPU` عند غياب كرت شاشة مدعوم.
  - ينفّذ Shader حقيقي لحساب Histogram لـ 256 قيمة بايت بالتوازي ثم إنتروبي Shannon لتسريع التحليل في وضعي `gpu` و`hybrid` بالتزامن مع أنوية المعالج التي تنفّذ ترميز Deflate/Brotli والتشفير AES-256-GCM وSHA-256.
  - *ملاحظة تقنية شفافة:* لم يُضف `zstd` أو `wgpu` لأن سجل `crates.io` كان غير قابل للوصول أثناء البناء؛ واستُخدمت حزم `flate2` + `brotli` + `Direct3D 11 Compute` المتوفرة محلياً، مع تحديث واجهة الإعدادات ومعالج التغليف لتسمية الترميز بدقة (`Deflate L1–9 / Brotli L10–19`).
- **مُقدّر الحجم الواقعي المبني على فحص عينات حقيقية (`estimate_compression_profile`) في [archive/mod.rs](src-tauri/src/archive/mod.rs) ✅:**
  - يفحص عيّنات فعلية محدودة (حتى ~40 ملفاً / 4 MiB بوضع قراءة مشتركة لا تقفل البرامج) مصنّفة حسب نوع الملف، ويطبق **نفس السياسة ومستوى الضغط المختارين** عليها، ويعرض نطاقاً واقعياً (`estimatedMinBytes` – `estimatedMaxBytes`) وشارة `فحص حقيقي` مقابل `تقدير تقريبي` ونسبة الملفات غير القابلة للضغط.
- **طابور التغليف المتعدد المتزامن + الإيقاف المؤقت + الأولوية + مجدول الموارد الديناميكي ✅:**
  - ترقية `JobRegistry` في [models.rs](src-tauri/src/models.rs) إلى `JobControl` (`cancel`، `pause`/`resume` بـ `Condvar` باستهلاك 0% معالج عند الإيقاف المؤقت، واستيقاظ فوري عند الإلغاء، وأولوية `Low / Normal / High` تعيد توزيع خيوط المعالجة ديناميكياً).
  - حارس تعارض مسار المخرجات، وحساب مشترك لمساحة القرص المحجوزة (`reserved_bytes_for_drive`)، وتحذير تنافس I/O عند الكتابة المتزامنة على نفس القرص.
  - تحويل جلسة التغليف إلى `packSessions` متعددة في [useJobStore.ts](src/core/store/useJobStore.ts) مع بطاقات قابلة للتمرير في [StepProgress.tsx](src/features/pack/StepProgress.tsx) وزر **`+ تغليف حزمة جديدة بالتوازي`** وشريط متابعة في الخطوات 1–3 داخل [pack/index.tsx](src/features/pack/index.tsx).

---

## 7. حزمة `v2.3.1` المُنجزة — ✅ مكتمل ومُتحقَّق منه

- **الترقية إلى محرك الضغط الأصلي `Zstd v1.6.0` (`CODEC_ZSTD = 3`) + `zlib-rs` SIMD للتوافق الخلفي ✅:**
  - إضافة **`zstd = "0.14.6"`** (`libzstd 1.6.0`) كترميز أساسي لجميع المستويات `1–19` في [format.rs](src-tauri/src/archive/format.rs) (أسرع بعشرات المرات من `Brotli Q8–Q10` وأقوى من `Deflate` مع سرعة فك هائلة `~1–2 GB/s`).
  - ترقية `flate2` إلى **`zlib-rs` (SIMD AVX2/SSE4.2)** لفك الحزم القديمة (`CODEC_FLATE2`) بسرعة أعلى بـ `3×–5×`، والإبقاء على `CODEC_BROTLI` و`CODEC_RAW` لتوافق **100%** مع جميع الحزم السابقة.
- **إصلاح عنق زجاجة كرت الشاشة والفحص المزدوج والإعدادات ✅:**
  - تخصيص `in_buf` و`in_srv` مرة واحدة وإعادة استخدامهما داخل `Direct3D 11` في [compute.rs](src-tauri/src/archive/compute.rs) مع `try_lock()` غير المحجوب وسقوط فوري على مسح إنتروبي `CPU` خفيف (`< 20 µs`) عند انشغال الكرت.
  - إضافة فحص `Shannon entropy` السريع قبل أي `DeflateEncoder`، وإيقاف مبكر بعد أول `2 MiB` للبيانات التي لا تتقلص (`>= 101%`)، ورفع `chunk_size` للملفات الكبيرة إلى `2 MiB` و`BufWriter` إلى `4 MiB` و`[profile.release] opt-level = 3`.
- **إظهار أيقونات الحزم والبرامج داخل خزنة الحزم المحلية (`Vault`) ✅:**
  - إضافة `icon_base64` و`app_icons` في [models.rs](src-tauri/src/models.rs) و[clonebox.ts](src/types/clonebox.ts)، واستخراج الأيقونة في [vault.rs](src-tauri/src/vault.rs) من `manifest.apps` ← كتلة `icon` ← `package.ico` ← موارد `.exe` المدمجة (حتى للحزم المشفّرة و`.exe` المستقلة).
  - عرض الأيقونات الحقيقية في بطاقات الخزنة وشرائح البرامج داخل [index.tsx](src/features/vault/index.tsx) و[InspectModal.tsx](src/features/vault/components/InspectModal.tsx).
