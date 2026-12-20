// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use clonebox_lib::models::JobRegistry;
use clonebox_lib::{archive, desktop, discovery, mover, process_guard, safety, vault};
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::Ordering;
use std::sync::Mutex;
use std::time::Duration;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{Emitter, Manager};
use tauri_plugin_autostart::MacosLauncher;

const SINGLE_INSTANCE_PORT: u16 = 47839;

static PENDING_OPEN_PACKAGE: Mutex<Option<String>> = Mutex::new(None);

fn find_clonebox_arg() -> Option<String> {
    for arg in std::env::args().skip(1) {
        let trimmed = arg.trim().trim_matches('"');
        if trimmed.is_empty() || trimmed.starts_with('-') {
            continue;
        }
        let lower = trimmed.to_ascii_lowercase();
        if lower.ends_with(".clonebox") {
            return Some(trimmed.to_string());
        }
        let p = std::path::Path::new(trimmed);
        if lower.ends_with(".exe") && p.is_file() {
            if archive::sfx::is_sfx_executable(p) {
                return Some(trimmed.to_string());
            }
            if let Some(companion) = archive::sfx::find_companion_clonebox(p) {
                return Some(companion.to_string_lossy().to_string());
            }
        }
        if p.is_dir() {
            if let Ok(entries) = std::fs::read_dir(p) {
                let mut found: Vec<std::path::PathBuf> = entries
                    .flatten()
                    .map(|e| e.path())
                    .filter(|cand| {
                        cand.is_file()
                            && cand
                                .extension()
                                .and_then(|e| e.to_str())
                                .map(|ext| ext.eq_ignore_ascii_case("clonebox"))
                                .unwrap_or(false)
                    })
                    .collect();
                if found.len() == 1 {
                    return Some(found.remove(0).to_string_lossy().to_string());
                }
            }
        }
    }
    None
}

fn set_pending_open_package(path: String) {
    let mut guard = match PENDING_OPEN_PACKAGE.lock() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    };
    *guard = Some(path);
}

#[tauri::command]
fn get_pending_open_package() -> Result<Option<String>, String> {
    let mut guard = match PENDING_OPEN_PACKAGE.lock() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    };
    Ok(guard.take())
}

#[tauri::command]
fn get_sfx_bootstrap_info() -> Option<serde_json::Value> {
    None
}

#[tauri::command]
fn show_main_window(app: tauri::AppHandle) -> Result<(), String> {
    desktop::reveal_and_focus_main_window(&app);
    Ok(())
}

#[tauri::command]
fn hide_to_tray(app: tauri::AppHandle) -> Result<(), String> {
    let app_clone = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Some(window) = app_clone.get_webview_window("main") {
            let _ = window.hide();
        }
    });
    Ok(())
}

#[tauri::command]
async fn create_system_restore_point(
    description: String,
) -> Result<safety::SystemRestorePointResult, String> {
    tauri::async_runtime::spawn_blocking(move || Ok(safety::create_system_restore_point(&description)))
        .await
        .map_err(|e| format!("System restore point task panicked: {}", e))?
}

#[tauri::command]
async fn backup_env_vars(reason: String) -> Result<safety::EnvBackupSnapshot, String> {
    tauri::async_runtime::spawn_blocking(move || safety::backup_env_vars(&reason))
        .await
        .map_err(|e| format!("ENV backup task panicked: {}", e))?
}

#[tauri::command]
async fn list_env_backups() -> Result<Vec<safety::EnvBackupSnapshot>, String> {
    tauri::async_runtime::spawn_blocking(safety::list_env_backups)
        .await
        .map_err(|e| format!("List ENV backups task panicked: {}", e))?
}

#[tauri::command]
async fn diff_env_backup(snapshot_id_or_path: String) -> Result<Vec<safety::EnvDiffEntry>, String> {
    tauri::async_runtime::spawn_blocking(move || safety::diff_env_backup(&snapshot_id_or_path))
        .await
        .map_err(|e| format!("Diff ENV backup task panicked: {}", e))?
}

#[tauri::command]
async fn restore_env_backup(
    snapshot_id_or_path: String,
    restore_system: bool,
) -> Result<safety::EnvRestoreResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        safety::restore_env_backup(&snapshot_id_or_path, restore_system)
    })
    .await
    .map_err(|e| format!("Restore ENV backup task panicked: {}", e))?
}

#[tauri::command]
async fn launch_official_uninstaller(uninstall_string: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || mover::launch_official_uninstaller(&uninstall_string))
        .await
        .map_err(|e| format!("Launch uninstaller task panicked: {}", e))?
}

#[tauri::command]
async fn inspect_browser_profiles(
    family: Option<String>,
) -> Result<Vec<discovery::browsers::BrowserDiscoveryResult>, String> {
    tauri::async_runtime::spawn_blocking(move || match family {
        Some(raw) if !raw.trim().is_empty() => {
            let norm = raw.trim().to_ascii_lowercase();
            let fam = discovery::browsers::BrowserFamily::all()
                .iter()
                .copied()
                .find(|f| format!("{:?}", f).eq_ignore_ascii_case(&norm))
                .ok_or_else(|| format!("Unknown browser family '{}'", raw))?;
            Ok(discovery::browsers::discover_browser_profiles(fam)
                .into_iter()
                .collect())
        }
        _ => Ok(discovery::browsers::discover_all_browsers()),
    })
    .await
    .map_err(|e| format!("Inspect browser profiles task panicked: {}", e))?
}

fn write_structured_crash_log(event_kind: &str, details: &str) {
    let log_path = std::env::temp_dir().join("clonebox_crash.log");
    let ts = chrono::Utc::now().to_rfc3339();
    let payload = format!(
        "{{\"timestamp\":\"{}\",\"appVersion\":\"{}\",\"kind\":\"{}\",\"details\":{}}}\n",
        ts,
        env!("CARGO_PKG_VERSION"),
        event_kind,
        serde_json::to_string(details).unwrap_or_else(|_| "\"<unserializable>\"".to_string())
    );
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_path)
    {
        let _ = f.write_all(payload.as_bytes());
    }
}

fn main() {
    std::panic::set_hook(Box::new(|info| {
        let loc = info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
            .unwrap_or_else(|| "unknown".to_string());
        let msg = format!("{} @ {}", info, loc);
        write_structured_crash_log("panic", &msg);
    }));

    #[cfg(target_os = "windows")]
    unsafe {
        #[link(name = "shell32")]
        extern "system" {
            fn SetCurrentProcessExplicitAppUserModelID(AppID: *const u16) -> i32;
        }

        let app_id: Vec<u16> = "com.clonebox.desktop\0".encode_utf16().collect();
        let _ = SetCurrentProcessExplicitAppUserModelID(app_id.as_ptr());
    }

    let is_uac_resume = desktop::load_and_consume_uac_resume_from_args();
    let startup_package = find_clonebox_arg();

    let single_instance_listener = if is_uac_resume {
        // Wait briefly for the exiting non-elevated instance to release SINGLE_INSTANCE_PORT
        let mut bound = None;
        for _ in 0..24 {
            match TcpListener::bind(("127.0.0.1", SINGLE_INSTANCE_PORT)) {
                Ok(listener) => {
                    bound = Some(listener);
                    break;
                }
                Err(_) => std::thread::sleep(Duration::from_millis(75)),
            }
        }
        bound
    } else {
        match TcpListener::bind(("127.0.0.1", SINGLE_INSTANCE_PORT)) {
            Ok(listener) => Some(listener),
            Err(_) => {
                if let Ok(mut stream) = TcpStream::connect(("127.0.0.1", SINGLE_INSTANCE_PORT)) {
                    let msg = if let Some(ref pkg) = startup_package {
                        format!("OPEN:{}\n", pkg)
                    } else {
                        "FOCUS\n".to_string()
                    };
                    let _ = stream.write_all(msg.as_bytes());
                    let _ = stream.flush();
                    return;
                }
                None
            }
        }
    };

    if let Some(pkg) = startup_package {
        set_pending_open_package(pkg);
    }

    let job_registry = JobRegistry::new();
    let job_registry_setup = job_registry.clone();
    let job_registry_run = job_registry.clone();

    let builder = tauri::Builder::default()
        .manage(job_registry)
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_os::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            Some(vec!["--minimized"]),
        ))
        .invoke_handler(tauri::generate_handler![
            discovery::scan_installed_apps,
            discovery::scan_installed_apps_with_options,
            discovery::scan_dev_stacks,
            discovery::inspect_app_footprint,
            discovery::inspect_app_footprint_with_options,
            discovery::invalidate_discovery_cache,
            discovery::add_custom_dev_stack,
            discovery::remove_custom_dev_stack,
            discovery::probe_custom_app_source,
            discovery::add_custom_app,
            discovery::remove_custom_app,
            discovery::save_app_path_override,
            discovery::measure_path_size,
            archive::pack_bundle,
            archive::estimate_compression_profile,
            archive::inspect_package,
            archive::verify_package_integrity,
            archive::export_sfx_exe,
            archive::convert_package_to_installer_folder,
            archive::edit_package_bundle,
            archive::preflight_restore,
            archive::restore_bundle,
            archive::health_check_stack,
            archive::auto_repair_os_contracts,
            archive::run_smoke_tests,
            archive::cancel_job,
            mover::move_local_app,
            mover::purge_app,
            mover::purge_apps_batch,
            launch_official_uninstaller,
            create_system_restore_point,
            backup_env_vars,
            list_env_backups,
            diff_env_backup,
            restore_env_backup,
            inspect_browser_profiles,
            process_guard::check_locking_processes,
            process_guard::terminate_processes,
            vault::list_vault_packages,
            vault::delete_vault_package,
            vault::get_activity_logs,
            vault::export_activity_logs,
            vault::get_app_settings,
            vault::save_app_settings,
            desktop::get_system_drives,
            desktop::get_uac_status,
            desktop::restart_as_admin,
            desktop::get_uac_resume_state,
            desktop::get_file_association_status,
            desktop::set_file_association,
            desktop::send_desktop_notification,
            desktop::open_in_explorer,
            get_pending_open_package,
            get_sfx_bootstrap_info,
            show_main_window,
            hide_to_tray
        ])
        .setup(move |app| {
            #[cfg(target_os = "windows")]
            let _ = desktop::get_cached_app_icon_path();

            // Single-instance IPC listener thread
            if let Some(listener) = single_instance_listener {
                let app_handle_ipc = app.handle().clone();
                std::thread::spawn(move || {
                    for stream in listener.incoming() {
                        if let Ok(stream) = stream {
                            let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                            let mut reader = BufReader::new(stream);
                            let mut line = String::new();
                            if reader.read_line(&mut line).is_ok() {
                                let trimmed = line.trim();
                                if let Some(pkg_path) = trimmed.strip_prefix("OPEN:") {
                                    let pkg = pkg_path.trim().to_string();
                                    if !pkg.is_empty() {
                                        set_pending_open_package(pkg.clone());
                                        let _ =
                                            app_handle_ipc.emit("clonebox://open-package", pkg);
                                    }
                                }
                            }
                            desktop::reveal_and_focus_main_window(&app_handle_ipc);
                        }
                    }
                });
            }

            let is_minimized = std::env::args().any(|arg| arg == "--minimized");

            if let Some(win) = app.get_webview_window("main") {
                #[cfg(target_os = "windows")]
                if let Ok(hwnd) = win.hwnd() {
                    desktop::set_main_window_hwnd(hwnd.0 as isize);
                }

                if is_minimized {
                    let _ = win.hide();
                } else {
                    desktop::reveal_and_focus_main_window_now(app.handle());
                }

                let window_clone = win.clone();
                let app_handle_close = app.handle().clone();
                let jobs_close = job_registry_setup.clone();
                win.on_window_event(move |event| {
                    if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                        if desktop::IS_QUITTING.load(Ordering::SeqCst) {
                            return;
                        }
                        let should_hide_to_tray = jobs_close.has_active_jobs()
                            || vault::load_settings_sync(&app_handle_close).close_to_tray;
                        if should_hide_to_tray {
                            api.prevent_close();
                            let _ = window_clone.hide();
                        } else {
                            desktop::IS_QUITTING.store(true, Ordering::SeqCst);
                        }
                    }
                });
            }

            // Build System Tray Menu
            let open_item =
                MenuItem::with_id(app, "open_app", "فتح CloneBox", true, None::<&str>)?;
            let status_item = MenuItem::with_id(
                app,
                "status_item",
                "CloneBox: جاهز في الخلفية",
                false,
                None::<&str>,
            )?;
            let quit_item =
                MenuItem::with_id(app, "quit_app", "إغلاق نهائي", true, None::<&str>)?;
            let tray_menu = Menu::with_items(app, &[&open_item, &status_item, &quit_item])?;

            let mut tray_builder = TrayIconBuilder::with_id("main_tray")
                .menu(&tray_menu)
                .show_menu_on_left_click(false)
                .tooltip("CloneBox — مدير تغليف ونقل البرامج")
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "open_app" => {
                        desktop::reveal_and_focus_main_window(app);
                    }
                    "quit_app" => {
                        desktop::IS_QUITTING.store(true, Ordering::SeqCst);
                        app.exit(0);
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        desktop::reveal_and_focus_main_window(tray.app_handle());
                    }
                });

            if let Some(default_icon) = app.default_window_icon() {
                tray_builder = tray_builder.icon(default_icon.clone());
            } else if let Ok(icon) = tauri::image::Image::from_app_icon_resource(32) {
                tray_builder = tray_builder.icon(icon);
            }

            if let Err(e) = tray_builder.build(app) {
                write_structured_crash_log("tray_build_error", &format!("{:?}", e));
            }

            Ok(())
        });

    let app = match builder.build(tauri::generate_context!()) {
        Ok(app) => app,
        Err(e) => {
            write_structured_crash_log("app_build_error", &format!("{:?}", e));
            return;
        }
    };

    app.run(move |_app_handle, event| {
        if let tauri::RunEvent::ExitRequested { api, .. } = event {
            if !desktop::IS_QUITTING.load(Ordering::SeqCst) && job_registry_run.has_active_jobs() {
                api.prevent_exit();
            }
        }
    });
}
