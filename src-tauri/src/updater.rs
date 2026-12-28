//! CloneBox Safe In-App Update Checker & Verified Installer Downloader.
//!
//! Offline-safe with ZERO extra crates: uses Windows' built-in in-process **WinHTTP** API
//! (`Win32_Networking_WinHttp`) directly inside `clonebox.exe` (no external `curl.exe` process
//! that firewalls can block independently), verifies optional SHA-256 digests, and launches
//! the downloaded installer detached after exiting CloneBox cleanly.

use chrono::Utc;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Instant;

pub const UPDATE_DOWNLOAD_PROGRESS_EVENT: &str = "clonebox://update-download-progress";

static UPDATE_DOWNLOAD_CANCEL: OnceLock<Arc<AtomicBool>> = OnceLock::new();

fn update_cancel_flag() -> Arc<AtomicBool> {
    UPDATE_DOWNLOAD_CANCEL
        .get_or_init(|| Arc::new(AtomicBool::new(false)))
        .clone()
}

pub fn cancel_update_download() {
    update_cancel_flag().store(true, Ordering::SeqCst);
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateDownloadProgressEvent {
    pub asset_name: String,
    pub stage: String, // "connecting" | "downloading" | "verifying" | "done" | "failed" | "cancelled"
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub percent: f64, // 0..=100, or -1.0 when total_bytes == 0
    pub speed_mbps: f64,
    pub done: bool,
    pub error: Option<String>,
}

pub fn compute_download_progress_percent(downloaded: u64, total: u64) -> f64 {
    if total == 0 {
        -1.0
    } else {
        ((downloaded as f64 / total as f64) * 100.0).clamp(0.0, 100.0)
    }
}

fn emit_update_progress(app: Option<&tauri::AppHandle>, evt: UpdateDownloadProgressEvent) {
    if let Some(handle) = app {
        use tauri::Emitter;
        let _ = handle.emit(UPDATE_DOWNLOAD_PROGRESS_EVENT, evt);
    }
}

pub const DEFAULT_GITHUB_REPO: &str = "Ammar-AR7/CloneBox";
pub const LATEST_RELEASE_API: &str =
    "https://api.github.com/repos/Ammar-AR7/CloneBox/releases/latest";
pub const RELEASES_PAGE_URL: &str = "https://github.com/Ammar-AR7/CloneBox/releases/latest";

const MAX_RELEASE_NOTES_CHARS: usize = 2_000;
const ALLOWED_DOWNLOAD_PREFIXES: &[&str] = &[
    "https://github.com/",
    "https://objects.githubusercontent.com/",
];

// ---------------------------------------------------------------------------
// Public Serde Types
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateAssetInfo {
    pub name: String,
    pub download_url: String,
    pub size_bytes: u64,
    pub sha256_digest: Option<String>,
    pub content_type: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheckResult {
    pub checked_at: String,
    pub current_version: String,
    pub latest_version: String,
    pub update_available: bool,
    pub release_name: String,
    pub release_url: String,
    pub release_notes: String,
    pub published_at: Option<String>,
    pub preferred_asset: Option<UpdateAssetInfo>,
    pub assets: Vec<UpdateAssetInfo>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateDownloadResult {
    pub file_path: String,
    pub size_bytes: u64,
    pub verified_sha256: bool,
    pub sha256_actual: String,
    pub launched: bool,
}

// ---------------------------------------------------------------------------
// GitHub Release JSON Deserialization Helpers (Private)
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
struct GithubReleaseAsset {
    #[serde(default)]
    name: String,
    #[serde(default)]
    browser_download_url: String,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    digest: Option<String>,
    #[serde(default)]
    content_type: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GithubReleasePayload {
    #[serde(default)]
    tag_name: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    html_url: Option<String>,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    assets: Vec<GithubReleaseAsset>,
}

// ---------------------------------------------------------------------------
// Pure Helpers: Semver, Asset Selection, Parsing, Validation
// ---------------------------------------------------------------------------

/// Parses a semver-like string (`"v2.1.0"`, `"2.0.0-beta.1"`, `"1.2"`) into
/// `(major, minor, patch, prerelease)`.
pub fn parse_semver(raw: &str) -> Option<(u64, u64, u64, Option<String>)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let no_prefix = trimmed
        .strip_prefix('v')
        .or_else(|| trimmed.strip_prefix('V'))
        .unwrap_or(trimmed);

    // Strip build metadata (`+build.123`) before parsing core/prerelease.
    let without_build = no_prefix.split('+').next().unwrap_or(no_prefix);
    let (core, pre) = match without_build.split_once('-') {
        Some((c, p)) => {
            let p_trim = p.trim();
            let pre_opt = if p_trim.is_empty() {
                None
            } else {
                Some(p_trim.to_string())
            };
            (c, pre_opt)
        }
        None => (without_build, None),
    };

    let mut parts = core.split('.');
    let major = parts.next()?.trim().parse::<u64>().ok()?;
    let minor = match parts.next() {
        Some(m) => m.trim().parse::<u64>().ok()?,
        None => 0,
    };
    let patch = match parts.next() {
        Some(p) => p.trim().parse::<u64>().ok()?,
        None => 0,
    };
    // Reject extra unexpected numeric segments like `1.2.3.4`
    if parts.next().is_some() {
        return None;
    }

    Some((major, minor, patch, pre))
}

fn compare_prerelease(a: &str, b: &str) -> std::cmp::Ordering {
    let a_parts: Vec<&str> = a.split('.').collect();
    let b_parts: Vec<&str> = b.split('.').collect();
    for (pa, pb) in a_parts.iter().zip(b_parts.iter()) {
        let ord = match (pa.parse::<u64>(), pb.parse::<u64>()) {
            (Ok(na), Ok(nb)) => na.cmp(&nb),
            (Ok(_), Err(_)) => std::cmp::Ordering::Less,
            (Err(_), Ok(_)) => std::cmp::Ordering::Greater,
            (Err(_), Err(_)) => pa.to_ascii_lowercase().cmp(&pb.to_ascii_lowercase()),
        };
        if ord != std::cmp::Ordering::Equal {
            return ord;
        }
    }
    a_parts.len().cmp(&b_parts.len())
}

/// Compares a package app version against a locally installed app version,
/// supporting 1- to 4-segment Windows versions (`13.4.3.0` == `13.4.3`), `v` prefixes,
/// build metadata, and prerelease suffixes. Returns `Unknown` if either side is missing
/// or non-numeric.
pub fn compare_app_versions(
    pkg_ver: Option<&str>,
    inst_ver: Option<&str>,
) -> crate::models::VersionComparison {
    use crate::models::VersionComparison;
    use std::cmp::Ordering;

    fn parse_flex_version(raw: &str) -> Option<([u64; 4], Option<String>)> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return None;
        }
        let no_prefix = trimmed
            .strip_prefix('v')
            .or_else(|| trimmed.strip_prefix('V'))
            .unwrap_or(trimmed);
        let without_build = no_prefix.split('+').next().unwrap_or(no_prefix);
        let (core, pre) = match without_build.split_once('-') {
            Some((c, p)) => {
                let p_trim = p.trim();
                (c, (!p_trim.is_empty()).then(|| p_trim.to_string()))
            }
            None => (without_build, None),
        };
        let parts: Vec<&str> = core.split('.').collect();
        if parts.is_empty() || parts.len() > 4 {
            return None;
        }
        let mut nums = [0u64; 4];
        for (idx, p) in parts.iter().enumerate() {
            nums[idx] = p.trim().parse::<u64>().ok()?;
        }
        Some((nums, pre))
    }

    let (Some(pv), Some(iv)) = (pkg_ver, inst_ver) else {
        return VersionComparison::Unknown;
    };
    let (Some((p_nums, p_pre)), Some((i_nums, i_pre))) =
        (parse_flex_version(pv), parse_flex_version(iv))
    else {
        return VersionComparison::Unknown;
    };

    match p_nums.cmp(&i_nums) {
        Ordering::Greater => VersionComparison::Newer,
        Ordering::Less => VersionComparison::Older,
        Ordering::Equal => match (p_pre, i_pre) {
            (None, None) => VersionComparison::Same,
            (None, Some(_)) => VersionComparison::Newer,
            (Some(_), None) => VersionComparison::Older,
            (Some(a), Some(b)) => match compare_prerelease(&a, &b) {
                Ordering::Greater => VersionComparison::Newer,
                Ordering::Less => VersionComparison::Older,
                Ordering::Equal => VersionComparison::Same,
            },
        },
    }
}

/// Returns `true` if `latest` is strictly newer than `current` under semver precedence
/// (where a stable release beats a prerelease of the same `major.minor.patch`).
pub fn is_newer_version(current: &str, latest: &str) -> bool {
    let (Some((cmaj, cmin, cpat, cpre)), Some((lmaj, lmin, lpat, lpre))) =
        (parse_semver(current), parse_semver(latest))
    else {
        return false;
    };

    let core_ord = (lmaj, lmin, lpat).cmp(&(cmaj, cmin, cpat));
    if core_ord != std::cmp::Ordering::Equal {
        return core_ord == std::cmp::Ordering::Greater;
    }

    match (cpre, lpre) {
        (Some(_), None) => true,  // stable beats prerelease
        (None, Some(_)) => false, // prerelease does not beat stable
        (None, None) => false,
        (Some(cp), Some(lp)) => compare_prerelease(&lp, &cp) == std::cmp::Ordering::Greater,
    }
}

/// Selects the best Windows installer asset:
/// 1. `x64-setup.exe` (or `setup.exe`) NSIS installer
/// 2. Any other `.exe`
/// 3. Any `.msi`
pub fn select_preferred_asset(assets: &[UpdateAssetInfo]) -> Option<UpdateAssetInfo> {
    if assets.is_empty() {
        return None;
    }

    if let Some(a) = assets.iter().find(|a| {
        let lower = a.name.to_ascii_lowercase();
        lower.ends_with("x64-setup.exe") || lower.contains("x64-setup") && lower.ends_with(".exe")
    }) {
        return Some(a.clone());
    }

    if let Some(a) = assets.iter().find(|a| {
        let lower = a.name.to_ascii_lowercase();
        lower.ends_with("-setup.exe") || lower.ends_with("_setup.exe")
    }) {
        return Some(a.clone());
    }

    if let Some(a) = assets
        .iter()
        .find(|a| a.name.to_ascii_lowercase().ends_with(".exe"))
    {
        return Some(a.clone());
    }

    assets
        .iter()
        .find(|a| a.name.to_ascii_lowercase().ends_with(".msi"))
        .cloned()
}

fn normalize_sha256_digest(raw: Option<String>) -> Option<String> {
    let s = raw?.trim().to_string();
    if s.is_empty() {
        return None;
    }
    let hex_part = s
        .strip_prefix("sha256:")
        .or_else(|| s.strip_prefix("SHA256:"))
        .unwrap_or(&s)
        .trim();
    if hex_part.len() == 64 && hex_part.bytes().all(|b| b.is_ascii_hexdigit()) {
        Some(hex_part.to_ascii_lowercase())
    } else {
        None
    }
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    let trimmed = text.trim();
    if trimmed.chars().count() <= max_chars {
        return trimmed.to_string();
    }
    let mut out: String = trimmed.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('…');
    out
}

fn is_allowed_download_url(url: &str) -> bool {
    let trimmed = url.trim();
    if trimmed.is_empty() || trimmed.contains('\r') || trimmed.contains('\n') {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    ALLOWED_DOWNLOAD_PREFIXES
        .iter()
        .any(|prefix| lower.starts_with(prefix))
}

fn sanitize_asset_filename(name: &str) -> Result<String, String> {
    let base = name
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("")
        .trim();
    if base.is_empty() || base == "." || base == ".." {
        return Err("Invalid update asset filename.".to_string());
    }
    let sanitized: String = base
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    if sanitized.is_empty() || sanitized.starts_with('.') {
        return Err("Sanitized update asset filename is invalid.".to_string());
    }
    Ok(sanitized)
}

/// Parses a GitHub Releases `/releases/latest` JSON payload into [`UpdateCheckResult`].
pub fn parse_github_release_json(
    json_str: &str,
    current_version: &str,
) -> Result<UpdateCheckResult, String> {
    let payload: GithubReleasePayload = serde_json::from_str(json_str)
        .map_err(|e| format!("Failed to parse GitHub release JSON: {}", e))?;

    let latest_version = payload.tag_name.trim().to_string();
    if latest_version.is_empty() {
        return Err("GitHub release JSON is missing tag_name.".to_string());
    }

    let update_available = is_newer_version(current_version, &latest_version);
    let assets: Vec<UpdateAssetInfo> = payload
        .assets
        .into_iter()
        .filter(|a| !a.name.trim().is_empty() && !a.browser_download_url.trim().is_empty())
        .map(|a| UpdateAssetInfo {
            name: a.name.trim().to_string(),
            download_url: a.browser_download_url.trim().to_string(),
            size_bytes: a.size,
            sha256_digest: normalize_sha256_digest(a.digest),
            content_type: a
                .content_type
                .map(|c| c.trim().to_string())
                .filter(|c| !c.is_empty()),
        })
        .collect();

    let preferred_asset = select_preferred_asset(&assets);
    let release_name = payload
        .name
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| latest_version.clone());
    let release_url = payload
        .html_url
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| RELEASES_PAGE_URL.to_string());
    let release_notes = payload
        .body
        .map(|b| truncate_chars(&b, MAX_RELEASE_NOTES_CHARS))
        .unwrap_or_default();

    Ok(UpdateCheckResult {
        checked_at: Utc::now().to_rfc3339(),
        current_version: current_version.trim().to_string(),
        latest_version,
        update_available,
        release_name,
        release_url,
        release_notes,
        published_at: payload
            .published_at
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty()),
        preferred_asset,
        assets,
        error: None,
    })
}

fn offline_error_result(current_version: &str, err_msg: String) -> UpdateCheckResult {
    UpdateCheckResult {
        checked_at: Utc::now().to_rfc3339(),
        current_version: current_version.trim().to_string(),
        latest_version: current_version.trim().to_string(),
        update_available: false,
        release_name: String::new(),
        release_url: RELEASES_PAGE_URL.to_string(),
        release_notes: String::new(),
        published_at: None,
        preferred_asset: None,
        assets: Vec::new(),
        error: Some(err_msg),
    }
}

#[cfg(not(target_os = "windows"))]
fn curl_binary() -> &'static str {
    "curl"
}

#[cfg(target_os = "windows")]
struct WinHttpHandle(*mut core::ffi::c_void);

#[cfg(target_os = "windows")]
impl Drop for WinHttpHandle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = windows::Win32::Networking::WinHttp::WinHttpCloseHandle(self.0);
            }
        }
    }
}

#[cfg(target_os = "windows")]
fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(target_os = "windows")]
fn parse_https_url(url: &str) -> Result<(String, u16, String, bool), String> {
    let trimmed = url.trim();
    let (is_https, rest) = if let Some(r) = trimmed.strip_prefix("https://") {
        (true, r)
    } else if let Some(r) = trimmed.strip_prefix("http://") {
        (false, r)
    } else {
        return Err(format!("Unsupported URL scheme: '{}'", trimmed));
    };
    let (host_port, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    if host_port.is_empty() {
        return Err(format!("Missing host in URL: '{}'", trimmed));
    }
    let (host, port) = match host_port.rsplit_once(':') {
        Some((h, p)) => {
            let port_num = p
                .parse::<u16>()
                .map_err(|_| format!("Invalid port in URL: '{}'", trimmed))?;
            (h.to_string(), port_num)
        }
        None => (host_port.to_string(), if is_https { 443 } else { 80 }),
    };
    Ok((host, port, path.to_string(), is_https))
}

#[cfg(target_os = "windows")]
fn winhttp_get_to_writer<W: std::io::Write>(
    url: &str,
    user_agent: &str,
    extra_headers: Option<&str>,
    timeout_ms: i32,
    writer: &mut W,
    cancel_flag: Option<&AtomicBool>,
    mut on_progress: Option<&mut dyn FnMut(u64, u64)>,
) -> Result<u64, String> {
    use windows::core::PCWSTR;
    use windows::Win32::Networking::WinHttp::{
        WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable,
        WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest,
        WinHttpSetOption, WinHttpSetTimeouts, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
        WINHTTP_FLAG_SECURE, WINHTTP_OPTION_REDIRECT_POLICY,
        WINHTTP_OPTION_REDIRECT_POLICY_ALWAYS, WINHTTP_QUERY_CONTENT_LENGTH,
        WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
    };

    let (host, port, path, is_https) = parse_https_url(url)?;
    let ua_w = to_wide_null(user_agent);
    let host_w = to_wide_null(&host);
    let path_w = to_wide_null(&path);
    let method_w = to_wide_null("GET");
    let headers_w = extra_headers.map(to_wide_null);

    unsafe {
        let session_ptr = WinHttpOpen(
            PCWSTR(ua_w.as_ptr()),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        );
        if session_ptr.is_null() {
            return Err(format!(
                "WinHttpOpen failed: {}",
                std::io::Error::last_os_error()
            ));
        }
        let session = WinHttpHandle(session_ptr);

        let _ = WinHttpSetTimeouts(session.0, timeout_ms, timeout_ms, timeout_ms, timeout_ms);
        let policy = WINHTTP_OPTION_REDIRECT_POLICY_ALWAYS;
        let _ = WinHttpSetOption(
            Some(session.0),
            WINHTTP_OPTION_REDIRECT_POLICY,
            Some(std::slice::from_raw_parts(
                (&policy as *const u32).cast::<u8>(),
                std::mem::size_of::<u32>(),
            )),
        );

        let conn_ptr = WinHttpConnect(session.0, PCWSTR(host_w.as_ptr()), port, 0);
        if conn_ptr.is_null() {
            return Err(format!(
                "WinHttpConnect({}) failed: {}",
                host,
                std::io::Error::last_os_error()
            ));
        }
        let conn = WinHttpHandle(conn_ptr);

        let flags = if is_https { WINHTTP_FLAG_SECURE } else { windows::Win32::Networking::WinHttp::WINHTTP_OPEN_REQUEST_FLAGS(0) };
        let req_ptr = WinHttpOpenRequest(
            conn.0,
            PCWSTR(method_w.as_ptr()),
            PCWSTR(path_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            flags,
        );
        if req_ptr.is_null() {
            return Err(format!(
                "WinHttpOpenRequest failed: {}",
                std::io::Error::last_os_error()
            ));
        }
        let req = WinHttpHandle(req_ptr);

        let header_slice = headers_w.as_deref().map(|h| &h[..h.len().saturating_sub(1)]);
        WinHttpSendRequest(req.0, header_slice, None, 0, 0, 0)
            .map_err(|e| format!("WinHttpSendRequest failed: {}", e))?;

        WinHttpReceiveResponse(req.0, std::ptr::null_mut())
            .map_err(|e| format!("WinHttpReceiveResponse failed: {}", e))?;

        let mut status_code: u32 = 0;
        let mut status_len: u32 = std::mem::size_of::<u32>() as u32;
        WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&mut status_code as *mut u32).cast()),
            &mut status_len,
            std::ptr::null_mut(),
        )
        .map_err(|e| format!("WinHttpQueryHeaders failed: {}", e))?;

        if !(200..300).contains(&status_code) {
            return Err(format!("GitHub returned HTTP {}", status_code));
        }

        // Read Content-Length header as UTF-16 string so >4 GiB responses never truncate.
        let mut content_length: u64 = 0;
        let mut cl_buf = [0u16; 64];
        let mut cl_bytes: u32 = (cl_buf.len() * std::mem::size_of::<u16>()) as u32;
        if WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_CONTENT_LENGTH,
            PCWSTR::null(),
            Some(cl_buf.as_mut_ptr().cast()),
            &mut cl_bytes,
            std::ptr::null_mut(),
        )
        .is_ok()
        {
            let chars = (cl_bytes as usize) / std::mem::size_of::<u16>();
            let text = String::from_utf16_lossy(&cl_buf[..chars.min(cl_buf.len())]);
            content_length = text.trim_matches('\0').trim().parse::<u64>().unwrap_or(0);
        }

        if let Some(cb) = on_progress.as_deref_mut() {
            cb(0, content_length);
        }

        let mut total: u64 = 0;
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            if cancel_flag.is_some_and(|f| f.load(Ordering::SeqCst)) {
                return Err("Update download cancelled by user.".to_string());
            }
            let mut avail: u32 = 0;
            WinHttpQueryDataAvailable(req.0, &mut avail)
                .map_err(|e| format!("WinHttpQueryDataAvailable failed: {}", e))?;
            if avail == 0 {
                break;
            }
            let want = (avail as usize).min(buf.len()) as u32;
            let mut read: u32 = 0;
            WinHttpReadData(req.0, buf.as_mut_ptr().cast(), want, &mut read)
                .map_err(|e| format!("WinHttpReadData failed: {}", e))?;
            if read == 0 {
                break;
            }
            writer
                .write_all(&buf[..read as usize])
                .map_err(|e| format!("Failed writing response data: {}", e))?;
            total += read as u64;
            if let Some(cb) = on_progress.as_deref_mut() {
                cb(total, content_length);
            }
        }
        Ok(total)
    }
}

#[cfg(not(target_os = "windows"))]
fn apply_hidden_window(_cmd: &mut std::process::Command) {}

fn compute_file_sha256_hex(path: &Path) -> Result<String, String> {
    let mut file = File::open(path)
        .map_err(|e| format!("Failed to open downloaded file for SHA-256: {}", e))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| format!("Failed to read downloaded file for SHA-256: {}", e))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

// ---------------------------------------------------------------------------
// Public Network / Download Functions
// ---------------------------------------------------------------------------

/// Checks GitHub Releases for a newer CloneBox version directly in-process via WinHTTP on Windows.
/// Never panics: offline or API failures return `update_available: false` with `error`.
pub fn check_for_updates(current_version: &str) -> UpdateCheckResult {
    let ua = format!("CloneBox/{}", current_version.trim());

    #[cfg(target_os = "windows")]
    let body = {
        let mut buf: Vec<u8> = Vec::with_capacity(16 * 1024);
        match winhttp_get_to_writer(
            LATEST_RELEASE_API,
            &ua,
            Some("Accept: application/vnd.github+json\r\n"),
            12_000,
            &mut buf,
            None,
            None,
        ) {
            Ok(_) => String::from_utf8_lossy(&buf).into_owned(),
            Err(e) => return offline_error_result(current_version, e),
        }
    };

    #[cfg(not(target_os = "windows"))]
    let body = {
        let mut cmd = std::process::Command::new(curl_binary());
        cmd.args([
            "-fsSL",
            "--max-time",
            "12",
            "-H",
            "Accept: application/vnd.github+json",
            "-H",
            &format!("User-Agent: {}", ua),
            LATEST_RELEASE_API,
        ]);
        apply_hidden_window(&mut cmd);

        let output = match cmd.output() {
            Ok(out) => out,
            Err(e) => {
                return offline_error_result(
                    current_version,
                    format!("Failed to run {}: {}", curl_binary(), e),
                );
            }
        };
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            let msg = if stderr.is_empty() {
                format!("Update check failed (exit {:?})", output.status.code())
            } else {
                stderr
            };
            return offline_error_result(current_version, msg);
        }
        String::from_utf8_lossy(&output.stdout).into_owned()
    };

    match parse_github_release_json(&body, current_version) {
        Ok(res) => res,
        Err(e) => offline_error_result(current_version, e),
    }
}

/// Validates that `asset.download_url` belongs to GitHub, downloads it to
/// `%TEMP%\CloneBoxUpdates\<sanitized_name>` in-process via WinHTTP on Windows, verifies
/// SHA-256 when provided (deleting the file on mismatch), and optionally launches the installer.
pub fn download_and_verify_update(
    asset: &UpdateAssetInfo,
    launch: bool,
) -> Result<UpdateDownloadResult, String> {
    download_and_verify_update_with_progress(asset, launch, None)
}

/// Same as `download_and_verify_update`, additionally emitting throttled
/// `clonebox://update-download-progress` events when `app` is provided.
pub fn download_and_verify_update_with_progress(
    asset: &UpdateAssetInfo,
    launch: bool,
    app: Option<&tauri::AppHandle>,
) -> Result<UpdateDownloadResult, String> {
    if !is_allowed_download_url(&asset.download_url) {
        return Err(format!(
            "Refusing untrusted update URL '{}'. Only GitHub HTTPS release URLs are allowed.",
            asset.download_url
        ));
    }

    let safe_name = sanitize_asset_filename(&asset.name)?;
    let updates_dir: PathBuf = std::env::temp_dir().join("CloneBoxUpdates");
    fs::create_dir_all(&updates_dir).map_err(|e| {
        format!(
            "Failed to create updates folder '{}': {}",
            updates_dir.display(),
            e
        )
    })?;

    let dest_path = updates_dir.join(&safe_name);
    let cancel_flag = update_cancel_flag();
    cancel_flag.store(false, Ordering::SeqCst);
    let started = Instant::now();
    let expected_total_hint = asset.size_bytes;

    emit_update_progress(
        app,
        UpdateDownloadProgressEvent {
            asset_name: safe_name.clone(),
            stage: "connecting".to_string(),
            downloaded_bytes: 0,
            total_bytes: expected_total_hint,
            percent: 0.0,
            speed_mbps: 0.0,
            done: false,
            error: None,
        },
    );

    #[cfg(target_os = "windows")]
    {
        use std::io::Write;
        let mut out_file = File::create(&dest_path)
            .map_err(|e| format!("Failed to create '{}': {}", dest_path.display(), e))?;
        let mut last_emit = Instant::now();
        let mut progress_cb = |downloaded: u64, content_len: u64| {
            let total = if content_len > 0 {
                content_len
            } else {
                expected_total_hint
            };
            if downloaded == 0 || last_emit.elapsed().as_millis() >= 100 || (total > 0 && downloaded >= total) {
                let elapsed = started.elapsed().as_secs_f64().max(0.001);
                let speed_mbps = (downloaded as f64 / (1024.0 * 1024.0)) / elapsed;
                emit_update_progress(
                    app,
                    UpdateDownloadProgressEvent {
                        asset_name: safe_name.clone(),
                        stage: "downloading".to_string(),
                        downloaded_bytes: downloaded,
                        total_bytes: total,
                        percent: compute_download_progress_percent(downloaded, total),
                        speed_mbps,
                        done: false,
                        error: None,
                    },
                );
                last_emit = Instant::now();
            }
        };
        let dl_res = winhttp_get_to_writer(
            &asset.download_url,
            "CloneBox-Updater",
            None,
            60_000,
            &mut out_file,
            Some(&cancel_flag),
            Some(&mut progress_cb),
        );
        if let Err(e) = dl_res {
            drop(out_file);
            let _ = fs::remove_file(&dest_path);
            let cancelled = e.to_lowercase().contains("cancel");
            emit_update_progress(
                app,
                UpdateDownloadProgressEvent {
                    asset_name: safe_name.clone(),
                    stage: if cancelled { "cancelled" } else { "failed" }.to_string(),
                    downloaded_bytes: 0,
                    total_bytes: expected_total_hint,
                    percent: 0.0,
                    speed_mbps: 0.0,
                    done: true,
                    error: Some(e.clone()),
                },
            );
            return Err(if cancelled {
                e
            } else {
                format!("Update download failed: {}", e)
            });
        }
        if let Err(e) = out_file.flush() {
            drop(out_file);
            let _ = fs::remove_file(&dest_path);
            return Err(format!("Failed flushing downloaded update: {}", e));
        }
    }

    #[cfg(not(target_os = "windows"))]
    {
        let mut cmd = std::process::Command::new(curl_binary());
        cmd.args([
            "-fsSL",
            "--max-time",
            "300",
            "-o",
            &dest_path.to_string_lossy(),
            &asset.download_url,
        ]);
        apply_hidden_window(&mut cmd);

        let output = cmd
            .output()
            .map_err(|e| format!("Failed to invoke {} for download: {}", curl_binary(), e))?;
        if !output.status.success() {
            let _ = fs::remove_file(&dest_path);
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            return Err(if stderr.is_empty() {
                format!("Update download failed (exit {:?})", output.status.code())
            } else {
                format!("Update download failed: {}", stderr)
            });
        }
    }

    let size_bytes = fs::metadata(&dest_path)
        .map_err(|e| format!("Failed to stat downloaded update: {}", e))?
        .len();
    if size_bytes == 0 {
        let _ = fs::remove_file(&dest_path);
        return Err("Downloaded update file is empty.".to_string());
    }

    emit_update_progress(
        app,
        UpdateDownloadProgressEvent {
            asset_name: safe_name.clone(),
            stage: "verifying".to_string(),
            downloaded_bytes: size_bytes,
            total_bytes: size_bytes,
            percent: 100.0,
            speed_mbps: 0.0,
            done: false,
            error: None,
        },
    );

    let sha256_actual = match compute_file_sha256_hex(&dest_path) {
        Ok(h) => h,
        Err(e) => {
            let _ = fs::remove_file(&dest_path);
            return Err(e);
        }
    };

    let verified_sha256 = if let Some(expected_raw) = &asset.sha256_digest {
        let expected = expected_raw
            .trim()
            .strip_prefix("sha256:")
            .or_else(|| expected_raw.trim().strip_prefix("SHA256:"))
            .unwrap_or(expected_raw.trim())
            .to_ascii_lowercase();
        if !expected.is_empty() && sha256_actual != expected {
            let _ = fs::remove_file(&dest_path);
            let msg = format!(
                "SHA-256 verification failed for '{}': expected {}, got {}. File was deleted.",
                safe_name, expected, sha256_actual
            );
            emit_update_progress(
                app,
                UpdateDownloadProgressEvent {
                    asset_name: safe_name.clone(),
                    stage: "failed".to_string(),
                    downloaded_bytes: size_bytes,
                    total_bytes: size_bytes,
                    percent: 0.0,
                    speed_mbps: 0.0,
                    done: true,
                    error: Some(msg.clone()),
                },
            );
            return Err(msg);
        }
        !expected.is_empty()
    } else {
        false
    };

    emit_update_progress(
        app,
        UpdateDownloadProgressEvent {
            asset_name: safe_name.clone(),
            stage: "done".to_string(),
            downloaded_bytes: size_bytes,
            total_bytes: size_bytes,
            percent: 100.0,
            speed_mbps: 0.0,
            done: true,
            error: None,
        },
    );

    let mut launched = false;
    if launch {
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            let mut start_cmd = std::process::Command::new("cmd.exe");
            start_cmd.raw_arg(format!("/C start \"\" \"{}\"", dest_path.display()));
            start_cmd.creation_flags(0x0800_0000);
            start_cmd
                .spawn()
                .map_err(|e| format!("Failed to launch installer '{}': {}", safe_name, e))?;
            launched = true;
        }
        #[cfg(not(target_os = "windows"))]
        {
            launched = false;
        }
    }

    Ok(UpdateDownloadResult {
        file_path: dest_path.to_string_lossy().to_string(),
        size_bytes,
        verified_sha256,
        sha256_actual,
        launched,
    })
}

/// Validates that `file_path` is an existing `.exe`/`.msi` installer inside
/// `%TEMP%\CloneBoxUpdates` and spawns it detached after a short delay so
/// CloneBox can exit cleanly without locking its own files during upgrade.
pub fn launch_verified_update_installer(file_path: &str) -> Result<(), String> {
    let trimmed = file_path.trim();
    if trimmed.is_empty() {
        return Err("Update installer path is empty.".to_string());
    }
    let candidate = Path::new(trimmed);
    if !candidate.is_file() {
        return Err(format!(
            "Downloaded update installer not found: '{}'.",
            trimmed
        ));
    }

    let ext = candidate
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    if ext != "exe" && ext != "msi" {
        return Err(format!(
            "Refusing to launch non-installer file '{}'.",
            trimmed
        ));
    }

    let updates_dir = std::env::temp_dir().join("CloneBoxUpdates");
    let canon_dir = fs::canonicalize(&updates_dir)
        .map_err(|e| format!("Failed to resolve updates folder: {}", e))?;
    let canon_file = fs::canonicalize(candidate)
        .map_err(|e| format!("Failed to resolve installer path: {}", e))?;
    if !canon_file.starts_with(&canon_dir) {
        return Err(
            "Refusing to launch installer outside CloneBoxUpdates temp directory.".to_string(),
        );
    }

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        // Strip extended-length verbatim prefix (`\\?\`) before passing to `cmd.exe /C start`.
        let raw_path = canon_file.to_string_lossy();
        let clean_path = raw_path.strip_prefix(r"\\?\").unwrap_or(&raw_path);
        let mut start_cmd = std::process::Command::new("cmd.exe");
        // Pass uppercase NSIS flags `/P /UPDATE` (passive progress bar + skip uninstall / preserve AppData).
        if ext == "exe" {
            start_cmd.raw_arg(format!(
                "/C timeout /t 2 /nobreak >nul & start \"\" \"{}\" /P /UPDATE",
                clean_path
            ));
        } else {
            start_cmd.raw_arg(format!(
                "/C timeout /t 2 /nobreak >nul & start \"\" \"{}\"",
                clean_path
            ));
        }
        start_cmd.creation_flags(0x0800_0000);
        start_cmd
            .spawn()
            .map_err(|e| format!("Failed to launch installer '{}': {}", clean_path, e))?;
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = canon_file;
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Unit Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_semver_handles_prefixes_prerelease_and_invalid() {
        assert_eq!(parse_semver("2.1.0"), Some((2, 1, 0, None)));
        assert_eq!(parse_semver("v2.1.3"), Some((2, 1, 3, None)));
        assert_eq!(parse_semver("V1.2"), Some((1, 2, 0, None)));
        assert_eq!(
            parse_semver("v2.1.0-beta.2+build.9"),
            Some((2, 1, 0, Some("beta.2".to_string())))
        );
        assert_eq!(parse_semver(""), None);
        assert_eq!(parse_semver("not-a-version"), None);
        assert_eq!(parse_semver("1.2.3.4"), None);
    }

    #[test]
    fn is_newer_version_respects_semver_and_prerelease_rules() {
        assert!(is_newer_version("2.0.0", "2.1.0"));
        assert!(is_newer_version("2.0.0", "v2.0.1"));
        assert!(is_newer_version("1.2.0", "2.0.0"));
        assert!(is_newer_version("2.1.0-beta.1", "2.1.0"));
        assert!(is_newer_version("2.1.0-beta.1", "2.1.0-beta.2"));
        assert!(is_newer_version("2.1.0-alpha.1", "2.1.0-beta.1"));

        assert!(!is_newer_version("2.1.0", "2.1.0"));
        assert!(!is_newer_version("2.1.0", "2.1.0-beta.1"));
        assert!(!is_newer_version("2.2.0", "2.1.9"));
        assert!(!is_newer_version("invalid", "2.1.0"));
    }

    #[test]
    fn select_preferred_asset_prefers_x64_setup_then_exe_then_msi() {
        let msi = UpdateAssetInfo {
            name: "CloneBox_2.1.0_x64_en-US.msi".to_string(),
            download_url: "https://github.com/Ammar-AR7/CloneBox/releases/download/v2.1.0/a.msi"
                .to_string(),
            size_bytes: 100,
            sha256_digest: None,
            content_type: None,
        };
        let portable = UpdateAssetInfo {
            name: "CloneBox-portable.exe".to_string(),
            download_url: "https://github.com/Ammar-AR7/CloneBox/releases/download/v2.1.0/p.exe"
                .to_string(),
            size_bytes: 110,
            sha256_digest: None,
            content_type: None,
        };
        let nsis = UpdateAssetInfo {
            name: "CloneBox_2.1.0_x64-setup.exe".to_string(),
            download_url: "https://github.com/Ammar-AR7/CloneBox/releases/download/v2.1.0/s.exe"
                .to_string(),
            size_bytes: 120,
            sha256_digest: None,
            content_type: None,
        };

        assert_eq!(
            select_preferred_asset(&[msi.clone(), portable.clone(), nsis.clone()])
                .unwrap()
                .name,
            nsis.name
        );
        assert_eq!(
            select_preferred_asset(&[msi.clone(), portable.clone()])
                .unwrap()
                .name,
            portable.name
        );
        assert_eq!(select_preferred_asset(&[msi.clone()]).unwrap().name, msi.name);
        assert!(select_preferred_asset(&[]).is_none());
    }

    #[test]
    fn parse_github_release_json_strips_sha256_prefix_and_truncates_notes() {
        let long_notes = "A".repeat(2_500);
        let digest_hex = "a".repeat(64);
        let json = format!(
            r#"{{
                "tag_name": "v2.1.0",
                "name": "CloneBox v2.1.0",
                "html_url": "https://github.com/Ammar-AR7/CloneBox/releases/tag/v2.1.0",
                "body": "{long_notes}",
                "published_at": "2026-12-20T12:00:00Z",
                "assets": [
                    {{
                        "name": "CloneBox_2.1.0_x64_en-US.msi",
                        "browser_download_url": "https://github.com/Ammar-AR7/CloneBox/releases/download/v2.1.0/CloneBox_2.1.0_x64_en-US.msi",
                        "size": 123456,
                        "digest": "sha256:{digest_hex}",
                        "content_type": "application/x-msi"
                    }},
                    {{
                        "name": "CloneBox_2.1.0_x64-setup.exe",
                        "browser_download_url": "https://github.com/Ammar-AR7/CloneBox/releases/download/v2.1.0/CloneBox_2.1.0_x64-setup.exe",
                        "size": 234567,
                        "digest": "SHA256:{digest_hex}",
                        "content_type": "application/vnd.microsoft.portable-executable"
                    }}
                ]
            }}"#
        );

        let parsed = parse_github_release_json(&json, "1.2.0").expect("valid release JSON");
        assert!(parsed.update_available);
        assert_eq!(parsed.latest_version, "v2.1.0");
        assert_eq!(parsed.current_version, "1.2.0");
        assert_eq!(parsed.assets.len(), 2);
        assert_eq!(parsed.release_notes.chars().count(), MAX_RELEASE_NOTES_CHARS);
        assert!(parsed.release_notes.ends_with('…'));

        let preferred = parsed.preferred_asset.expect("preferred asset selected");
        assert_eq!(preferred.name, "CloneBox_2.1.0_x64-setup.exe");
        assert_eq!(preferred.sha256_digest.as_deref(), Some(digest_hex.as_str()));
    }

    #[test]
    fn download_and_verify_update_rejects_untrusted_urls_and_bad_filenames() {
        let untrusted = UpdateAssetInfo {
            name: "CloneBox_2.1.0_x64-setup.exe".to_string(),
            download_url: "https://evil.example.com/CloneBox_setup.exe".to_string(),
            size_bytes: 100,
            sha256_digest: None,
            content_type: None,
        };
        let err = download_and_verify_update(&untrusted, false)
            .expect_err("non-GitHub URL must be rejected");
        assert!(err.contains("untrusted update URL"));

        let http_github = UpdateAssetInfo {
            name: "CloneBox_2.1.0_x64-setup.exe".to_string(),
            download_url: "http://github.com/Ammar-AR7/CloneBox/releases/download/v2.1.0/x.exe"
                .to_string(),
            size_bytes: 100,
            sha256_digest: None,
            content_type: None,
        };
        assert!(download_and_verify_update(&http_github, false).is_err());

        assert!(is_allowed_download_url(
            "https://objects.githubusercontent.com/github-production-release-asset/123"
        ));
        assert_eq!(sanitize_asset_filename("../evil/CloneBox Setup.exe").unwrap(), "CloneBox_Setup.exe");
        assert!(sanitize_asset_filename("..").is_err());
    }

    #[test]
    fn compare_app_versions_and_download_percent_handle_edge_cases() {
        use crate::models::VersionComparison;
        assert_eq!(compare_app_versions(Some("13.4.3.0"), Some("13.4.3")), VersionComparison::Same);
        assert_eq!(compare_app_versions(Some("v2.1.0"), Some("2.0.9")), VersionComparison::Newer);
        assert_eq!(compare_app_versions(Some("1.0.0-beta.1"), Some("1.0.0")), VersionComparison::Older);
        assert_eq!(compare_app_versions(Some("2.0"), Some("2.0.0.1")), VersionComparison::Older);
        assert_eq!(compare_app_versions(Some("latest"), Some("1.0.0")), VersionComparison::Unknown);
        assert_eq!(compare_app_versions(None, Some("1.0.0")), VersionComparison::Unknown);

        assert_eq!(compute_download_progress_percent(50, 100), 50.0);
        assert_eq!(compute_download_progress_percent(150, 100), 100.0);
        assert_eq!(compute_download_progress_percent(1024, 0), -1.0);
    }
}
