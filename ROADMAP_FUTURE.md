# 🗺️ CloneBox — خارطة الطريق والتحسينات المستقبلية (Roadmap)

هذا الملف يوثّق ما أُنجز حديثاً في **`v1.2.0 (Beta)`** وما هو مقترح للتطوير في الإصدارات القادمة.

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

## 3. أفكار مستقبلية مقترحة (لما بعد `v1.2.0`)
- **تنفيذ تلقائي لاختيار `.vsconfig` في VS Installer عند الاستعادة:** تشغيل `vs_installer.exe modify --config visual_studio.vsconfig` اختيارياً بنقرة واحدة عند غياب Workloads Visual Studio على الجهاز الجديد.
- **تكامل تنفيذ `wsl --export` / `wsl --import` التلقائي:** خيار تفاعلي داخل معالج التغليف والاستعادة لتصدير واستيراد توزيعات `WSL2` مباشرةً مع خطة استعادة `Docker Desktop`.
- **دعم التزامن عبر الشبكة المحلية أو التخزين السحابي (`LAN / Cloud Vault Sync`):** إمكانية نقل حزم `.clonebox` ومجلدات المثبّت مباشرةً عبر الشبكة المحلية (`LAN Transfer`) أو مزامنة الفهرس مع مخازن سحابية مشفّرة.
