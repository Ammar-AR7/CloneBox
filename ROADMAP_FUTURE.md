# 🗺️ CloneBox — خارطة الطريق والتحسينات المستقبلية (Roadmap)

هذا الملف يوثّق ما أُنجز حديثاً في **`v1.2.0 (Beta)`** و**`v1.3.0 → v2.0.0`** وما هو مقترح للتطوير في الإصدارات القادمة.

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

## 4. أفكار مستقبلية مقترحة (لما بعد `v2.0.0`)
- **تنفيذ تلقائي لاختيار `.vsconfig` في VS Installer عند الاستعادة:** تشغيل `vs_installer.exe modify --config visual_studio.vsconfig` اختيارياً بنقرة واحدة عند غياب Workloads Visual Studio على الجهاز الجديد.
- **تكامل تنفيذ `wsl --export` / `wsl --import` التلقائي:** خيار تفاعلي داخل معالج التغليف والاستعادة لتصدير واستيراد توزيعات `WSL2` مباشرةً مع خطة استعادة `Docker Desktop`.
- **دعم التزامن عبر الشبكة المحلية أو التخزين السحابي (`LAN / Cloud Vault Sync`):** إمكانية نقل حزم `.clonebox` ومجلدات المثبّت مباشرةً عبر الشبكة المحلية (`LAN Transfer`) أو مزامنة الفهرس مع مخازن سحابية مشفّرة.
