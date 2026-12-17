use crate::models::{DriveInfo, FileAssociationStatus, UacStatus};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Mutex, OnceLock};
use tauri::{Emitter, Manager};

pub const APP_USER_MODEL_ID: &str = "com.clonebox.desktop";
const NOTIFICATION_TOAST_GROUP: &str = "clonebox-notifications";
const PROG_ID: &str = "CloneBox.Package";
const UAC_RESUME_ARG_PREFIX: &str = "--uac-resume=";

pub static IS_QUITTING: AtomicBool = AtomicBool::new(false);
static MAIN_WINDOW_HWND: AtomicIsize = AtomicIsize::new(0);
static PENDING_UAC_RESUME: Mutex<Option<serde_json::Value>> = Mutex::new(None);

pub fn parse_uac_resume_arg_from_iter<I, S>(args: I) -> Option<PathBuf>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut iter = args.into_iter().skip(1);
    while let Some(arg) = iter.next() {
        let s = arg.as_ref().trim().trim_matches('"');
        if let Some(val) = s.strip_prefix(UAC_RESUME_ARG_PREFIX) {
            let clean = val.trim().trim_matches('"');
            if !clean.is_empty() {
                return Some(PathBuf::from(clean));
            }
        } else if s == "--uac-resume" {
            if let Some(next_val) = iter.next() {
                let clean = next_val.as_ref().trim().trim_matches('"');
                if !clean.is_empty() {
                    return Some(PathBuf::from(clean));
                }
            }
        }
    }
    None
}

pub fn load_and_consume_uac_resume_file(path: &Path) -> Option<serde_json::Value> {
    let raw = std::fs::read_to_string(path).ok();
    let _ = std::fs::remove_file(path);
    let parsed = raw
        .as_deref()
        .and_then(|txt| serde_json::from_str::<serde_json::Value>(txt).ok());
    if let Some(ref val) = parsed {
        let mut guard = match PENDING_UAC_RESUME.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        *guard = Some(val.clone());
    }
    parsed
}

pub fn load_and_consume_uac_resume_from_args() -> bool {
    let Some(path) = parse_uac_resume_arg_from_iter(std::env::args()) else {
        return false;
    };
    let _ = load_and_consume_uac_resume_file(&path);
    true
}

pub fn take_pending_uac_resume() -> Option<serde_json::Value> {
    let mut guard = match PENDING_UAC_RESUME.lock() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    };
    guard.take()
}

pub fn write_temp_uac_resume_file(state: &serde_json::Value) -> Result<PathBuf, String> {
    let resume_path = std::env::temp_dir().join(format!(
        "clonebox_uac_resume_{}_{}.json",
        std::process::id(),
        uuid::Uuid::new_v4()
    ));
    let json_text = serde_json::to_string(state)
        .map_err(|e| format!("Failed to serialize UAC resume state: {}", e))?;
    std::fs::write(&resume_path, json_text)
        .map_err(|e| format!("Failed to persist temporary UAC resume state: {}", e))?;
    Ok(resume_path)
}

#[tauri::command]
pub fn get_uac_resume_state() -> Result<Option<serde_json::Value>, String> {
    Ok(take_pending_uac_resume())
}

#[cfg(target_os = "windows")]
static APP_ICON_PATH_ONCE: OnceLock<Option<std::path::PathBuf>> = OnceLock::new();

pub fn set_main_window_hwnd(hwnd: isize) {
    MAIN_WINDOW_HWND.store(hwnd, Ordering::SeqCst);
}

pub fn get_main_window_hwnd() -> isize {
    MAIN_WINDOW_HWND.load(Ordering::SeqCst)
}

pub fn reveal_and_focus_main_window_now(app: &tauri::AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_always_on_top(true);
        let _ = window.set_always_on_top(false);
        let _ = window.set_focus();
    }
}

pub fn reveal_and_focus_main_window(app: &tauri::AppHandle) {
    let app_clone = app.clone();
    let _ = app.run_on_main_thread(move || {
        reveal_and_focus_main_window_now(&app_clone);
    });
}

#[cfg(target_os = "windows")]
pub fn ensure_app_id_and_icon() -> Option<std::path::PathBuf> {
    use winreg::enums::*;
    use winreg::RegKey;

    let local_app_data = std::env::var("LOCALAPPDATA").ok()?;
    let cb_dir = std::path::PathBuf::from(local_app_data).join("CloneBox");
    let _ = std::fs::create_dir_all(&cb_dir);

    let icon_path = cb_dir.join("clonebox_icon.png");
    let icon_bytes = include_bytes!("../icons/128x128.png");
    let _ = std::fs::write(&icon_path, icon_bytes);

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let subkey_path = format!(r"Software\Classes\AppUserModelId\{}", APP_USER_MODEL_ID);
    if let Ok((key, _)) = hkcu.create_subkey(&subkey_path) {
        let _ = key.set_value("DisplayName", &"CloneBox");
        let _ = key.set_value("ShowInSettings", &1u32);
        let _ = key.set_value("IconUri", &icon_path.to_string_lossy().as_ref());
        let _ = key.set_value("IconBackgroundColor", &"00000000");
    }

    let notif_settings_path = format!(
        r"Software\Microsoft\Windows\CurrentVersion\Notifications\Settings\{}",
        APP_USER_MODEL_ID
    );
    if let Ok((notif_key, _)) = hkcu.create_subkey(&notif_settings_path) {
        let user_disabled = notif_key
            .get_value::<u32, _>("Enabled")
            .map(|v| v == 0)
            .unwrap_or(false);
        if !user_disabled {
            let _ = notif_key.set_value("ShowInActionCenter", &1u32);
            let _ = notif_key.set_value("AllowUrgentNotifications", &1u32);
        }
    }

    Some(icon_path)
}

#[cfg(target_os = "windows")]
pub fn get_cached_app_icon_path() -> Option<std::path::PathBuf> {
    APP_ICON_PATH_ONCE.get_or_init(ensure_app_id_and_icon).clone()
}

#[cfg(target_os = "windows")]
struct WinrtComMtaGuard(bool);

#[cfg(target_os = "windows")]
impl WinrtComMtaGuard {
    fn enter() -> Self {
        use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        Self(hr.is_ok())
    }
}

#[cfg(target_os = "windows")]
impl Drop for WinrtComMtaGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe {
                windows::Win32::System::Com::CoUninitialize();
            }
        }
    }
}

#[cfg(target_os = "windows")]
fn build_windows_toast_xml(
    title: &str,
    body: &str,
    icon_path: &Option<std::path::PathBuf>,
) -> Result<windows::Data::Xml::Dom::XmlDocument, String> {
    use windows::core::{h, HSTRING};
    use windows::Data::Xml::Dom::XmlDocument;

    let xml_doc = XmlDocument::new().map_err(|e| format!("XmlDocument error: {}", e))?;
    let toast_el = xml_doc.CreateElement(h!("toast")).map_err(|e| e.to_string())?;
    let _ = toast_el.SetAttribute(h!("duration"), h!("short"));

    let visual_el = xml_doc.CreateElement(h!("visual")).map_err(|e| e.to_string())?;
    let binding_el = xml_doc.CreateElement(h!("binding")).map_err(|e| e.to_string())?;
    let _ = binding_el.SetAttribute(h!("template"), h!("ToastGeneric"));

    if let Some(ref path) = icon_path {
        let img_el = xml_doc.CreateElement(h!("image")).map_err(|e| e.to_string())?;
        let _ = img_el.SetAttribute(h!("id"), h!("1"));
        let src = format!("file:///{}", path.display());
        let _ = img_el.SetAttribute(h!("src"), &HSTRING::from(src));
        let _ = img_el.SetAttribute(h!("placement"), h!("appLogoOverride"));
        let _ = img_el.SetAttribute(h!("alt"), h!("CloneBox"));
        let _ = binding_el.AppendChild(&img_el);
    }

    let text1 = xml_doc.CreateElement(h!("text")).map_err(|e| e.to_string())?;
    let _ = text1.SetAttribute(h!("id"), h!("1"));
    let _ = text1.SetInnerText(&HSTRING::from(title));
    let _ = binding_el.AppendChild(&text1);

    let text2 = xml_doc.CreateElement(h!("text")).map_err(|e| e.to_string())?;
    let _ = text2.SetAttribute(h!("id"), h!("2"));
    let _ = text2.SetInnerText(&HSTRING::from(body));
    let _ = binding_el.AppendChild(&text2);

    let _ = visual_el.AppendChild(&binding_el);
    let _ = toast_el.AppendChild(&visual_el);

    let audio_el = xml_doc.CreateElement(h!("audio")).map_err(|e| e.to_string())?;
    let _ = audio_el.SetAttribute(h!("silent"), h!("true"));
    let _ = toast_el.AppendChild(&audio_el);

    let _ = xml_doc.AppendChild(&toast_el);
    Ok(xml_doc)
}

#[cfg(target_os = "windows")]
fn show_windows_toast(
    app: &tauri::AppHandle,
    title: &str,
    body: &str,
    route: Option<&str>,
) -> Result<(), String> {
    use windows::core::{IInspectable, HSTRING};
    use windows::Foundation::TypedEventHandler;
    use windows::UI::Notifications::{
        ToastNotification, ToastNotificationManager, ToastNotificationPriority,
    };

    let _com_guard = WinrtComMtaGuard::enter();
    let icon_path = get_cached_app_icon_path();
    let app_handle_click = app.clone();
    let toast_route = route.map(|r| r.to_string());

    let xml_doc = build_windows_toast_xml(title, body, &icon_path)?;

    let toast = ToastNotification::CreateToastNotification(&xml_doc)
        .map_err(|e| format!("Failed to create Windows Toast: {}", e))?;

    let epoch_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() % 1_000_000_000)
        .unwrap_or(1);
    let _ = toast.SetTag(&HSTRING::from(format!("cb-notif-{}", epoch_ms)));
    let _ = toast.SetGroup(&HSTRING::from(NOTIFICATION_TOAST_GROUP));
    let _ = toast.SetSuppressPopup(false);
    let _ = toast.SetPriority(ToastNotificationPriority::Default);

    let handler: TypedEventHandler<ToastNotification, IInspectable> =
        TypedEventHandler::new(move |_, _| {
            let app_mt = app_handle_click.clone();
            let route_mt = toast_route.clone();
            let _ = app_handle_click.run_on_main_thread(move || {
                reveal_and_focus_main_window_now(&app_mt);
                if let Some(ref r) = route_mt {
                    if !r.is_empty() {
                        let _ = app_mt.emit("clonebox://navigate", r.clone());
                    }
                }
            });
            Ok(())
        });
    let _ = toast.Activated(&handler);

    let notifier =
        ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(APP_USER_MODEL_ID))
            .map_err(|e| format!("CreateToastNotifierWithId error: {}", e))?;
    notifier
        .Show(&toast)
        .map_err(|e| format!("Failed to show Windows Toast: {}", e))
}

pub fn send_desktop_notification_internal(
    app: &tauri::AppHandle,
    title: &str,
    body: &str,
    route: Option<&str>,
) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        return show_windows_toast(app, title, body, route);
    }

    #[cfg(not(target_os = "windows"))]
    {
        use tauri_plugin_notification::NotificationExt;
        let _ = route;
        app.notification()
            .builder()
            .title(title)
            .body(body)
            .show()
            .map_err(|e| format!("Failed to send desktop notification: {}", e))?;
        Ok(())
    }
}

#[tauri::command]
pub async fn send_desktop_notification(
    app: tauri::AppHandle,
    title: String,
    body: String,
    route: Option<String>,
) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        send_desktop_notification_internal(&app, &title, &body, route.as_deref())
    })
    .await
    .map_err(|e| format!("Notification task failed: {}", e))?
}

/// Updates Windows Taskbar progress (`ITaskbarList3`) for a given HWND.
/// - `percent = None`: clears progress (`TBPF_NOPROGRESS`).
/// - `is_error = true`: sets `TBPF_ERROR`.
/// - `percent = Some(p)`: sets `TBPF_NORMAL` and `SetProgressValue(p, 100)`.
#[cfg(target_os = "windows")]
pub fn set_taskbar_progress(hwnd: isize, percent: Option<f64>, is_error: bool) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
        COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::UI::Shell::{
        ITaskbarList3, TaskbarList, TBPF_ERROR, TBPF_NOPROGRESS, TBPF_NORMAL,
    };

    if hwnd == 0 {
        return;
    }

    unsafe {
        let co_hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let hwnd_win = HWND(hwnd as *mut std::ffi::c_void);
        if let Ok(taskbar) = CoCreateInstance::<_, ITaskbarList3>(&TaskbarList, None, CLSCTX_INPROC_SERVER) {
            if taskbar.HrInit().is_ok() {
                match percent {
                    None => {
                        let _ = taskbar.SetProgressState(hwnd_win, TBPF_NOPROGRESS);
                    }
                    Some(p) => {
                        let clamped = p.clamp(0.0, 100.0).round() as u64;
                        let state = if is_error { TBPF_ERROR } else { TBPF_NORMAL };
                        let _ = taskbar.SetProgressState(hwnd_win, state);
                        let _ = taskbar.SetProgressValue(hwnd_win, clamped, 100);
                    }
                }
            }
        }
        if co_hr.is_ok() {
            CoUninitialize();
        }
    }
}

#[cfg(not(target_os = "windows"))]
pub fn set_taskbar_progress(_hwnd: isize, _percent: Option<f64>, _is_error: bool) {}

pub fn update_taskbar_progress_for_app(
    app: &tauri::AppHandle,
    percent: Option<f64>,
    is_error: bool,
) {
    let hwnd = get_main_window_hwnd();
    if hwnd == 0 {
        return;
    }
    let _ = app.run_on_main_thread(move || {
        set_taskbar_progress(hwnd, percent, is_error);
    });
}

#[tauri::command]
pub fn get_file_association_status() -> Result<FileAssociationStatus, String> {
    #[cfg(target_os = "windows")]
    {
        use winreg::enums::*;
        use winreg::RegKey;

        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let ext_ok = hkcu
            .open_subkey(r"Software\Classes\.clonebox")
            .and_then(|k| k.get_value::<String, _>(""))
            .map(|v| v == PROG_ID)
            .unwrap_or(false);

        let cmd_val = hkcu
            .open_subkey(format!(r"Software\Classes\{}\shell\open\command", PROG_ID))
            .and_then(|k| k.get_value::<String, _>(""))
            .ok();

        let current_exe = std::env::current_exe()
            .ok()
            .map(|p| p.to_string_lossy().to_string());

        let enabled = ext_ok
            && match (&cmd_val, &current_exe) {
                (Some(cmd), Some(cur_exe)) => cmd
                    .to_ascii_lowercase()
                    .contains(&cur_exe.to_ascii_lowercase()),
                (Some(_), None) => true,
                _ => false,
            };

        Ok(FileAssociationStatus {
            enabled,
            registered_command: cmd_val,
        })
    }

    #[cfg(not(target_os = "windows"))]
    {
        Ok(FileAssociationStatus {
            enabled: false,
            registered_command: None,
        })
    }
}

#[tauri::command]
pub fn set_file_association(enabled: bool) -> Result<FileAssociationStatus, String> {
    #[cfg(target_os = "windows")]
    {
        use windows::Win32::UI::Shell::{SHChangeNotify, SHCNE_ASSOCCHANGED, SHCNF_IDLIST};
        use winreg::enums::*;
        use winreg::RegKey;

        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        if enabled {
            let exe_path = std::env::current_exe()
                .map_err(|e| format!("Failed to locate current executable: {}", e))?
                .to_string_lossy()
                .to_string();

            let (ext_key, _) = hkcu
                .create_subkey(r"Software\Classes\.clonebox")
                .map_err(|e| format!("Failed to register .clonebox key: {}", e))?;
            ext_key
                .set_value("", &PROG_ID)
                .map_err(|e| format!("Failed to set .clonebox ProgID: {}", e))?;
            let _ = ext_key.set_value("Content Type", &"application/x-clonebox");

            let (prog_key, _) = hkcu
                .create_subkey(format!(r"Software\Classes\{}", PROG_ID))
                .map_err(|e| format!("Failed to create ProgID key: {}", e))?;
            let _ = prog_key.set_value("", &"CloneBox Package");

            let (icon_key, _) = hkcu
                .create_subkey(format!(r"Software\Classes\{}\DefaultIcon", PROG_ID))
                .map_err(|e| format!("Failed to create DefaultIcon key: {}", e))?;
            let _ = icon_key.set_value("", &format!("\"{}\",0", exe_path));

            let (cmd_key, _) = hkcu
                .create_subkey(format!(r"Software\Classes\{}\shell\open\command", PROG_ID))
                .map_err(|e| format!("Failed to create open command key: {}", e))?;
            cmd_key
                .set_value("", &format!("\"{}\" \"%1\"", exe_path))
                .map_err(|e| format!("Failed to write open command: {}", e))?;
        } else {
            let _ = hkcu.delete_subkey_all(r"Software\Classes\.clonebox");
            let _ = hkcu.delete_subkey_all(format!(r"Software\Classes\{}", PROG_ID));
        }

        unsafe {
            SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None);
        }

        return get_file_association_status();
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = enabled;
        get_file_association_status()
    }
}

#[cfg(target_os = "windows")]
pub fn is_running_as_admin() -> bool {
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::Security::{
        GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY,
    };
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let mut elevation = TOKEN_ELEVATION::default();
        let mut ret_len: u32 = 0;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            Some(&mut elevation as *mut _ as *mut std::ffi::c_void),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut ret_len,
        )
        .is_ok();
        let _ = CloseHandle(token);
        ok && elevation.TokenIsElevated != 0
    }
}

#[cfg(not(target_os = "windows"))]
pub fn is_running_as_admin() -> bool {
    false
}

#[tauri::command]
pub fn get_uac_status() -> Result<UacStatus, String> {
    Ok(UacStatus {
        is_admin: is_running_as_admin(),
        can_elevate: cfg!(target_os = "windows"),
    })
}

fn ensure_elevation_safe(
    jobs: &crate::models::JobRegistry,
    force: Option<bool>,
) -> Result<(), String> {
    if !force.unwrap_or(false) && jobs.has_active_jobs() {
        return Err(
            "[ACTIVE_JOB_RUNNING] A pack/restore/move operation is currently running. Finish or cancel it before switching privileges."
                .to_string(),
        );
    }
    Ok(())
}

#[tauri::command]
pub fn restart_as_admin(
    app: tauri::AppHandle,
    jobs: tauri::State<'_, crate::models::JobRegistry>,
    args: Vec<String>,
    force: Option<bool>,
    resume_state: Option<serde_json::Value>,
) -> Result<(), String> {
    ensure_elevation_safe(&jobs, force)?;

    #[cfg(target_os = "windows")]
    {
        use windows::core::{HSTRING, PCWSTR};
        use windows::Win32::System::Com::{
            CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
        };
        use windows::Win32::UI::Shell::ShellExecuteW;
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

        let exe_path = std::env::current_exe()
            .map_err(|e| format!("Failed to resolve current executable: {}", e))?;
        let exe_str = exe_path.to_string_lossy().to_string();

        let mut launch_args = args;
        let temp_resume_path = match resume_state {
            Some(ref val) if !val.is_null() => {
                let p = write_temp_uac_resume_file(val)?;
                launch_args.push(format!("{}{}", UAC_RESUME_ARG_PREFIX, p.to_string_lossy()));
                Some(p)
            }
            _ => None,
        };

        let params_str = launch_args
            .iter()
            .map(|a| {
                if a.contains(' ') || a.contains('\t') {
                    format!("\"{}\"", a.replace('"', "\\\""))
                } else {
                    a.clone()
                }
            })
            .collect::<Vec<_>>()
            .join(" ");

        unsafe {
            let co_hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
            let op = HSTRING::from("runas");
            let file = HSTRING::from(exe_str);
            let params_h = HSTRING::from(params_str.as_str());
            let params_pcw = if params_str.is_empty() {
                PCWSTR::null()
            } else {
                PCWSTR(params_h.as_ptr())
            };

            let res = ShellExecuteW(
                None,
                &op,
                &file,
                params_pcw,
                PCWSTR::null(),
                SW_SHOWNORMAL,
            );

            if co_hr.is_ok() {
                CoUninitialize();
            }

            if (res.0 as isize) <= 32 {
                if let Some(ref p) = temp_resume_path {
                    let _ = std::fs::remove_file(p);
                }
                return Err(format!(
                    "UAC elevation was cancelled or failed (ShellExecuteW code={}).",
                    res.0 as isize
                ));
            }
        }

        IS_QUITTING.store(true, Ordering::SeqCst);
        app.exit(0);
        Ok(())
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = (app, args, resume_state);
        Err("UAC elevation is only supported on Windows.".to_string())
    }
}

#[tauri::command]
pub fn open_in_explorer(path: String) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        let clean_path = path.replace('/', "\\");
        std::process::Command::new("explorer")
            .args(["/select,", &clean_path])
            .spawn()
            .map_err(|e| format!("Failed to open Windows Explorer: {}", e))?;
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .args(["-R", &path])
            .spawn()
            .map_err(|e| format!("Failed to reveal file: {}", e))?;
    }
    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open")
            .arg(&path)
            .spawn()
            .map_err(|e| format!("Failed to open file: {}", e))?;
    }
    Ok(())
}

/// Resolves the target drive/mount label and free bytes available for any file or directory path
/// (including non-existent files/subfolders by walking up to the nearest existing ancestor).
pub fn get_free_space_for_path(path: &Path) -> Option<(String, u64)> {
    #[cfg(target_os = "windows")]
    {
        use windows::core::PCWSTR;
        use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;

        let trimmed = path.to_string_lossy().trim().to_string();
        if trimmed.is_empty() {
            return None;
        }
        let abs = if Path::new(&trimmed).is_absolute() {
            PathBuf::from(&trimmed)
        } else {
            std::env::current_dir().ok()?.join(&trimmed)
        };
        let norm_str = abs.to_string_lossy().replace('/', "\\");
        let label = if norm_str.len() >= 2 && norm_str.as_bytes()[1] == b':' {
            format!("{}:", norm_str.chars().next()?.to_ascii_uppercase())
        } else if norm_str.starts_with(r"\\") {
            let trimmed_unc = norm_str.trim_start_matches('\\');
            let mut parts = trimmed_unc.split('\\');
            match (parts.next(), parts.next()) {
                (Some(srv), Some(share)) if !srv.is_empty() && !share.is_empty() => {
                    format!(r"\\{}\{}", srv, share)
                }
                _ => norm_str.clone(),
            }
        } else {
            norm_str.clone()
        };

        let mut probe: Option<&Path> = Some(abs.as_path());
        while let Some(cur) = probe {
            if cur.exists() {
                let mut query_str = cur.to_string_lossy().replace('/', "\\");
                if !query_str.ends_with('\\') {
                    query_str.push('\\');
                }
                let wide: Vec<u16> = query_str.encode_utf16().chain(std::iter::once(0)).collect();
                let mut free_avail: u64 = 0;
                if unsafe {
                    GetDiskFreeSpaceExW(
                        PCWSTR(wide.as_ptr()),
                        Some(&mut free_avail),
                        None,
                        None,
                    )
                    .is_ok()
                } {
                    return Some((label, free_avail));
                }
            }
            probe = cur.parent();
        }

        if label.len() == 2 && label.ends_with(':') {
            let root = format!("{}\\", label);
            let wide: Vec<u16> = root.encode_utf16().chain(std::iter::once(0)).collect();
            let mut free_avail: u64 = 0;
            if unsafe {
                GetDiskFreeSpaceExW(PCWSTR(wide.as_ptr()), Some(&mut free_avail), None, None).is_ok()
            } {
                return Some((label, free_avail));
            }
        }
        None
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = path;
        None
    }
}

#[tauri::command]
pub fn get_system_drives() -> Result<Vec<DriveInfo>, String> {
    #[cfg(target_os = "windows")]
    {
        use windows::core::{PCWSTR, PWSTR};
        use windows::Win32::Storage::FileSystem::{
            GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW,
        };

        // Win32 drive type constants: 2 = REMOVABLE, 3 = FIXED, 4 = REMOTE, 6 = RAMDISK
        const DRIVE_REMOVABLE: u32 = 2;
        const DRIVE_FIXED: u32 = 3;
        const DRIVE_REMOTE: u32 = 4;
        const DRIVE_RAMDISK: u32 = 6;

        let mask = unsafe { GetLogicalDrives() };
        let mut drives = Vec::new();

        for i in 0..26u32 {
            if (mask & (1 << i)) == 0 {
                continue;
            }
            let letter_char = (b'A' + i as u8) as char;
            let root = format!("{}:\\", letter_char);
            let root_wide: Vec<u16> = root.encode_utf16().chain(std::iter::once(0)).collect();

            let drive_type = unsafe { GetDriveTypeW(PCWSTR(root_wide.as_ptr())) };
            if !matches!(
                drive_type,
                DRIVE_FIXED | DRIVE_REMOVABLE | DRIVE_REMOTE | DRIVE_RAMDISK
            ) {
                continue;
            }

            let mut free_bytes_available: u64 = 0;
            let mut total_bytes: u64 = 0;
            let mut total_free_bytes: u64 = 0;
            let space_ok = unsafe {
                GetDiskFreeSpaceExW(
                    PCWSTR(root_wide.as_ptr()),
                    Some(&mut free_bytes_available),
                    Some(&mut total_bytes),
                    Some(&mut total_free_bytes),
                )
                .is_ok()
            };
            if !space_ok {
                continue;
            }

            let mut vol_name_buf = [0u16; 261];
            let mut fs_name_buf = [0u16; 65];
            let vol_ok = unsafe {
                GetVolumeInformationW(
                    PCWSTR(root_wide.as_ptr()),
                    Some(&mut vol_name_buf),
                    None,
                    None,
                    None,
                    Some(&mut fs_name_buf),
                )
                .is_ok()
            };

            let (label, file_system) = if vol_ok {
                let vol_len = vol_name_buf
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(vol_name_buf.len());
                let fs_len = fs_name_buf
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(fs_name_buf.len());
                (
                    String::from_utf16_lossy(&vol_name_buf[..vol_len]),
                    String::from_utf16_lossy(&fs_name_buf[..fs_len]),
                )
            } else {
                (String::new(), String::new())
            };

            // Keep `PWSTR` import clean by suppressing if unused on some targets
            let _ = PWSTR::null();

            drives.push(DriveInfo {
                letter: format!("{}:", letter_char),
                label,
                file_system,
                total_bytes,
                free_bytes: free_bytes_available,
            });
        }

        Ok(drives)
    }

    #[cfg(not(target_os = "windows"))]
    {
        Ok(Vec::new())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::JobRegistry;

    #[test]
    fn elevation_guard_blocks_when_job_running_unless_forced() {
        let jobs = JobRegistry::new();
        assert!(ensure_elevation_safe(&jobs, None).is_ok());
        assert!(ensure_elevation_safe(&jobs, Some(false)).is_ok());

        let _flag = jobs.register("pack-test-1");
        let err = ensure_elevation_safe(&jobs, None).unwrap_err();
        assert!(err.starts_with("[ACTIVE_JOB_RUNNING]"));
        assert!(ensure_elevation_safe(&jobs, Some(false)).is_err());
        assert!(ensure_elevation_safe(&jobs, Some(true)).is_ok());

        jobs.finish("pack-test-1");
        assert!(ensure_elevation_safe(&jobs, None).is_ok());
    }

    #[test]
    fn uac_resume_state_roundtrip_writes_and_deletes_temp_file() {
        let payload = serde_json::json!({
            "route": "/restore",
            "restoreWizard": {
                "packagePath": "D:\\Apps\\Zajil.exe",
                "currentStep": 3,
                "mode": "custom",
                "autoRunPreflight": true
            }
        });
        let temp_path = write_temp_uac_resume_file(&payload).expect("write temp resume");
        assert!(temp_path.is_file());

        let args = vec![
            "clonebox.exe".to_string(),
            format!("--uac-resume={}", temp_path.to_string_lossy()),
        ];
        assert_eq!(parse_uac_resume_arg_from_iter(&args).as_deref(), Some(temp_path.as_path()));

        let loaded = load_and_consume_uac_resume_file(&temp_path).expect("load resume");
        assert_eq!(loaded["route"], "/restore");
        assert_eq!(loaded["restoreWizard"]["currentStep"], 3);
        // File must be removed immediately after consumption
        assert!(!temp_path.exists());

        let taken = take_pending_uac_resume().expect("pending state populated");
        assert_eq!(taken["restoreWizard"]["packagePath"], "D:\\Apps\\Zajil.exe");
        // Second call returns None (one-shot)
        assert!(take_pending_uac_resume().is_none());
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn get_free_space_for_path_resolves_nonexistent_nested_target() {
        let probe = std::env::temp_dir()
            .join("cbx_nonexistent_subdir_level1")
            .join("level2")
            .join("bundle.clonebox");
        let (label, free) = get_free_space_for_path(&probe).expect("resolve Windows drive free space");
        assert!(label.ends_with(':') || label.starts_with(r"\\"));
        assert!(free > 0);
    }
}
