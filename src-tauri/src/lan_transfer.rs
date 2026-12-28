//! Opt-in, PIN-protected LAN Vault package transfer using pure Rust `std::net`.
//!
//! Security guarantees:
//! - Disabled by default; started only on explicit user action.
//! - Serves ONLY the single canonicalized file selected by the user.
//! - Requires a random 6-digit PIN (`X-CloneBox-Pin` header or `?pin=` query).
//! - Automatically locks out after 5 failed PIN attempts or after 15 minutes.
//! - Receiver strictly allows private LAN IPv4 addresses only (blocks public IPs/domains).
//! - Writes to a `.part` temp file, verifies SHA-256 before atomic rename, and cleans up on failure/cancel.

use chrono::{Duration, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

pub const LAN_TRANSFER_PROGRESS_EVENT: &str = "clonebox://lan-transfer-progress";
const MAX_FAILED_PIN_ATTEMPTS: u32 = 5;
const SHARE_TTL_MINUTES: i64 = 15;
const TRANSFER_CHUNK_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LanShareStatus {
    pub active: bool,
    pub file_name: Option<String>,
    pub package_name: Option<String>,
    pub size_bytes: u64,
    pub sha256: Option<String>,
    pub port: Option<u16>,
    pub pin: Option<String>,
    pub local_ips: Vec<String>,
    pub expires_at: Option<String>,
    pub failed_attempts: u32,
    pub locked_out: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LanShareManifest {
    pub file_name: String,
    pub package_name: String,
    pub size_bytes: u64,
    pub sha256: String,
    pub expires_at: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LanTransferProgressEvent {
    pub direction: String, // "send" | "receive"
    pub file_name: String,
    pub transferred_bytes: u64,
    pub total_bytes: u64,
    pub percent: f64,
    pub speed_mbps: f64,
    pub stage: String, // "connecting" | "transferring" | "verifying" | "done" | "failed" | "cancelled"
    pub done: bool,
    pub error: Option<String>,
}

struct ActiveShareState {
    stop_flag: Arc<AtomicBool>,
    failed_attempts: Arc<AtomicU32>,
    locked_out: Arc<AtomicBool>,
    status: LanShareStatus,
}

static ACTIVE_SHARE: OnceLock<Mutex<Option<ActiveShareState>>> = OnceLock::new();
static CLIENT_CANCEL: OnceLock<Arc<AtomicBool>> = OnceLock::new();

fn active_share_slot() -> &'static Mutex<Option<ActiveShareState>> {
    ACTIVE_SHARE.get_or_init(|| Mutex::new(None))
}

fn client_cancel_flag() -> Arc<AtomicBool> {
    CLIENT_CANCEL
        .get_or_init(|| Arc::new(AtomicBool::new(false)))
        .clone()
}

pub fn cancel_lan_transfer() {
    client_cancel_flag().store(true, Ordering::SeqCst);
}

fn emit_lan_progress(app: Option<&tauri::AppHandle>, evt: LanTransferProgressEvent) {
    if let Some(handle) = app {
        use tauri::Emitter;
        let _ = handle.emit(LAN_TRANSFER_PROGRESS_EVENT, evt);
    }
}

/// Strictly allows loopback, RFC 1918 private LAN, and link-local IPv4 addresses only.
pub fn is_private_lan_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            v4.is_loopback() || v4.is_private() || v4.is_link_local()
        }
        IpAddr::V6(_) => false,
    }
}

pub fn parse_and_validate_lan_addr(raw: &str) -> Result<SocketAddr, String> {
    let trimmed = raw
        .trim()
        .trim_start_matches("http://")
        .trim_end_matches('/');
    let addr: SocketAddr = trimmed.parse().map_err(|_| {
        format!(
            "Invalid LAN address '{}'. Use format IP:PORT (e.g., 192.168.1.10:54321).",
            raw
        )
    })?;
    if !is_private_lan_ip(addr.ip()) {
        return Err(format!(
            "Refusing non-LAN address '{}'. Only local private network IPs are allowed.",
            addr.ip()
        ));
    }
    Ok(addr)
}

pub fn generate_random_pin() -> String {
    let bytes = *uuid::Uuid::new_v4().as_bytes();
    let raw = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    format!("{:06}", raw % 1_000_000)
}

fn compute_sha256_file(path: &Path) -> Result<String, String> {
    let mut f = File::open(path).map_err(|e| format!("Failed opening '{}': {}", path.display(), e))?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; TRANSFER_CHUNK_BYTES];
    loop {
        let n = f
            .read(&mut buf)
            .map_err(|e| format!("Failed reading '{}': {}", path.display(), e))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

fn detect_local_ipv4s() -> Vec<String> {
    let mut ips = Vec::new();
    if let Ok(sock) = UdpSocket::bind("0.0.0.0:0") {
        if sock.connect("192.168.1.1:80").is_ok() {
            if let Ok(SocketAddr::V4(local)) = sock.local_addr() {
                if is_private_lan_ip(IpAddr::V4(*local.ip())) && *local.ip() != Ipv4Addr::LOCALHOST {
                    ips.push(local.ip().to_string());
                }
            }
        }
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        if let Ok(out) = std::process::Command::new("ipconfig")
            .creation_flags(0x0800_0000)
            .output()
        {
            let text = String::from_utf8_lossy(&out.stdout);
            for line in text.lines() {
                if line.to_ascii_lowercase().contains("ipv4") {
                    if let Some((_, val)) = line.split_once(':') {
                        let cand = val.trim().trim_end_matches("(Preferred)").trim();
                        if let Ok(ip) = cand.parse::<Ipv4Addr>() {
                            if is_private_lan_ip(IpAddr::V4(ip)) && ip != Ipv4Addr::LOCALHOST {
                                let s = ip.to_string();
                                if !ips.contains(&s) {
                                    ips.push(s);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    if ips.is_empty() {
        ips.push("127.0.0.1".to_string());
    }
    ips
}

fn sanitize_received_filename(raw: &str) -> String {
    let base = raw.rsplit(['\\', '/']).next().unwrap_or("package.clonebox");
    let cleaned: String = base
        .chars()
        .map(|c| {
            if matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.');
    if trimmed.is_empty() {
        "received.clonebox".to_string()
    } else {
        trimmed.to_string()
    }
}

fn unique_dest_path(dir: &Path, filename: &str) -> PathBuf {
    let base = dir.join(filename);
    if !base.exists() {
        return base;
    }
    let stem = Path::new(filename)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("package");
    let ext = Path::new(filename)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("clonebox");
    for i in 2..=999 {
        let cand = dir.join(format!("{} ({}).{}", stem, i, ext));
        if !cand.exists() {
            return cand;
        }
    }
    dir.join(format!("{}-{}.{}", stem, uuid::Uuid::new_v4(), ext))
}

fn write_http_response(stream: &mut TcpStream, status: &str, content_type: &str, body: &[u8]) {
    let header = format!(
        "HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        status,
        content_type,
        body.len()
    );
    let _ = stream.write_all(header.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
}

fn extract_pin_from_request(target: &str, headers: &[String]) -> Option<String> {
    for h in headers {
        if let Some((k, v)) = h.split_once(':') {
            if k.trim().eq_ignore_ascii_case("x-clonebox-pin") {
                return Some(v.trim().to_string());
            }
        }
    }
    if let Some((_, query)) = target.split_once('?') {
        for pair in query.split('&') {
            if let Some((k, v)) = pair.split_once('=') {
                if k == "pin" {
                    return Some(v.trim().to_string());
                }
            }
        }
    }
    None
}

fn handle_share_connection(
    mut stream: TcpStream,
    file_path: &Path,
    manifest: &LanShareManifest,
    expected_pin: &str,
    failed_attempts: &AtomicU32,
    locked_out: &AtomicBool,
    stop_flag: &AtomicBool,
) {
    let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(10)));
    let _ = stream.set_write_timeout(Some(std::time::Duration::from_secs(60)));
    let mut reader = BufReader::new(match stream.try_clone() {
        Ok(s) => s,
        Err(_) => return,
    });

    let mut req_line = String::new();
    if reader.read_line(&mut req_line).ok().unwrap_or(0) == 0 {
        return;
    }
    let mut parts = req_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let target = parts.next().unwrap_or("");
    if method != "GET" {
        write_http_response(&mut stream, "405 Method Not Allowed", "text/plain", b"Method Not Allowed");
        return;
    }

    let mut headers = Vec::new();
    loop {
        let mut line = String::new();
        match reader.read_line(&mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {
                let t = line.trim_end_matches(&['\r', '\n'][..]);
                if t.is_empty() {
                    break;
                }
                if headers.len() < 32 {
                    headers.push(t.to_string());
                }
            }
        }
    }

    if locked_out.load(Ordering::SeqCst) {
        write_http_response(&mut stream, "423 Locked", "text/plain", b"Session locked due to too many failed PIN attempts.");
        return;
    }

    let supplied = extract_pin_from_request(target, &headers).unwrap_or_default();
    if supplied != expected_pin {
        let count = failed_attempts.fetch_add(1, Ordering::SeqCst) + 1;
        if count >= MAX_FAILED_PIN_ATTEMPTS {
            locked_out.store(true, Ordering::SeqCst);
            stop_flag.store(true, Ordering::SeqCst);
        }
        write_http_response(&mut stream, "403 Forbidden", "text/plain", b"Invalid PIN");
        return;
    }

    let route = target.split('?').next().unwrap_or("");
    if route == "/manifest" {
        if let Ok(json) = serde_json::to_vec(manifest) {
            write_http_response(&mut stream, "200 OK", "application/json", &json);
        }
        return;
    }

    if route == "/download" {
        let Ok(mut f) = File::open(file_path) else {
            write_http_response(&mut stream, "500 Internal Server Error", "text/plain", b"File unavailable");
            return;
        };
        let header = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nX-CloneBox-Sha256: {}\r\nConnection: close\r\n\r\n",
            manifest.size_bytes, manifest.sha256
        );
        if stream.write_all(header.as_bytes()).is_err() {
            return;
        }
        let mut buf = vec![0u8; TRANSFER_CHUNK_BYTES];
        loop {
            if stop_flag.load(Ordering::SeqCst) {
                break;
            }
            match f.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    if stream.write_all(&buf[..n]).is_err() {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
        let _ = stream.flush();
        return;
    }

    write_http_response(&mut stream, "404 Not Found", "text/plain", b"Not Found");
}

pub fn stop_lan_share() {
    let mut guard = match active_share_slot().lock() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    };
    if let Some(st) = guard.take() {
        st.stop_flag.store(true, Ordering::SeqCst);
    }
}

pub fn get_lan_share_status() -> LanShareStatus {
    let guard = match active_share_slot().lock() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    };
    if let Some(ref st) = *guard {
        let locked = st.locked_out.load(Ordering::SeqCst);
        let stopped = st.stop_flag.load(Ordering::SeqCst);
        let mut out = st.status.clone();
        out.failed_attempts = st.failed_attempts.load(Ordering::SeqCst);
        out.locked_out = locked;
        out.active = !stopped && !locked;
        out
    } else {
        LanShareStatus {
            active: false,
            file_name: None,
            package_name: None,
            size_bytes: 0,
            sha256: None,
            port: None,
            pin: None,
            local_ips: detect_local_ipv4s(),
            expires_at: None,
            failed_attempts: 0,
            locked_out: false,
        }
    }
}

pub fn start_lan_share(file_path: &str, package_name: Option<&str>) -> Result<LanShareStatus, String> {
    stop_lan_share();

    let canon = fs::canonicalize(file_path)
        .map_err(|e| format!("Shared package file not found '{}': {}", file_path, e))?;
    if !canon.is_file() {
        return Err("Only a single package file (.clonebox or .exe) can be shared directly.".to_string());
    }
    let meta = fs::metadata(&canon)
        .map_err(|e| format!("Failed reading file metadata: {}", e))?;
    let size_bytes = meta.len();
    let sha256 = compute_sha256_file(&canon)?;
    let file_name = canon
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("package.clonebox")
        .to_string();
    let pkg_name = package_name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .unwrap_or_else(|| {
            canon
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or(&file_name)
                .to_string()
        });

    let listener = TcpListener::bind("0.0.0.0:0")
        .map_err(|e| format!("Failed binding LAN listener: {}", e))?;
    let port = listener
        .local_addr()
        .map_err(|e| format!("Failed reading listener port: {}", e))?
        .port();
    let _ = listener.set_nonblocking(true);

    let pin = generate_random_pin();
    let expires_at_dt = Utc::now() + Duration::minutes(SHARE_TTL_MINUTES);
    let expires_at = expires_at_dt.to_rfc3339();
    let local_ips = detect_local_ipv4s();

    let manifest = LanShareManifest {
        file_name: file_name.clone(),
        package_name: pkg_name.clone(),
        size_bytes,
        sha256: sha256.clone(),
        expires_at: expires_at.clone(),
    };

    let stop_flag = Arc::new(AtomicBool::new(false));
    let failed_attempts = Arc::new(AtomicU32::new(0));
    let locked_out = Arc::new(AtomicBool::new(false));

    let status = LanShareStatus {
        active: true,
        file_name: Some(file_name),
        package_name: Some(pkg_name),
        size_bytes,
        sha256: Some(sha256),
        port: Some(port),
        pin: Some(pin.clone()),
        local_ips,
        expires_at: Some(expires_at),
        failed_attempts: 0,
        locked_out: false,
    };

    {
        let mut guard = match active_share_slot().lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        *guard = Some(ActiveShareState {
            stop_flag: stop_flag.clone(),
            failed_attempts: failed_attempts.clone(),
            locked_out: locked_out.clone(),
            status: status.clone(),
        });
    }

    let deadline = Instant::now() + std::time::Duration::from_secs((SHARE_TTL_MINUTES * 60) as u64);
    std::thread::spawn(move || {
        while !stop_flag.load(Ordering::SeqCst) && Instant::now() < deadline {
            match listener.accept() {
                Ok((stream, _peer)) => {
                    let f_clone = canon.clone();
                    let m_clone = manifest.clone();
                    let p_clone = pin.clone();
                    let fa = failed_attempts.clone();
                    let lo = locked_out.clone();
                    let sf = stop_flag.clone();
                    std::thread::spawn(move || {
                        handle_share_connection(stream, &f_clone, &m_clone, &p_clone, &fa, &lo, &sf);
                    });
                }
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(std::time::Duration::from_millis(80));
                }
                Err(_) => break,
            }
        }
        stop_flag.store(true, Ordering::SeqCst);
    });

    Ok(status)
}

fn read_http_response_headers(reader: &mut BufReader<TcpStream>) -> Result<(u16, String), String> {
    let mut status_line = String::new();
    reader
        .read_line(&mut status_line)
        .map_err(|e| format!("Failed reading response status: {}", e))?;
    let code = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .ok_or_else(|| format!("Invalid HTTP response: '{}'", status_line.trim()))?;
    let mut headers = String::new();
    loop {
        let mut line = String::new();
        let n = reader
            .read_line(&mut line)
            .map_err(|e| format!("Failed reading headers: {}", e))?;
        if n == 0 || line.trim().is_empty() {
            break;
        }
        headers.push_str(&line);
    }
    Ok((code, headers))
}

pub fn fetch_lan_share_info(address: &str, pin: &str) -> Result<LanShareManifest, String> {
    let sock_addr = parse_and_validate_lan_addr(address)?;
    let clean_pin = pin.trim();
    if clean_pin.is_empty() {
        return Err("PIN is required.".to_string());
    }
    let mut stream = TcpStream::connect_timeout(&sock_addr, std::time::Duration::from_secs(6))
        .map_err(|e| format!("Failed connecting to {}: {}", sock_addr, e))?;
    let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(10)));
    let req = format!(
        "GET /manifest HTTP/1.1\r\nHost: {}\r\nX-CloneBox-Pin: {}\r\nConnection: close\r\n\r\n",
        sock_addr, clean_pin
    );
    stream
        .write_all(req.as_bytes())
        .map_err(|e| format!("Failed sending request: {}", e))?;
    let mut reader = BufReader::new(stream);
    let (status, _) = read_http_response_headers(&mut reader)?;
    if status == 403 {
        return Err("Invalid PIN.".to_string());
    }
    if status == 423 {
        return Err("Sender locked this share session after too many wrong PIN attempts.".to_string());
    }
    if status != 200 {
        return Err(format!("Sender returned HTTP {}.", status));
    }
    let mut body = Vec::new();
    reader
        .take(256 * 1024)
        .read_to_end(&mut body)
        .map_err(|e| format!("Failed reading manifest: {}", e))?;
    serde_json::from_slice(&body).map_err(|e| format!("Invalid manifest JSON: {}", e))
}

pub fn download_from_lan_share(
    address: &str,
    pin: &str,
    target_dir: Option<&str>,
    app: Option<&tauri::AppHandle>,
) -> Result<String, String> {
    let cancel = client_cancel_flag();
    cancel.store(false, Ordering::SeqCst);

    let manifest = fetch_lan_share_info(address, pin)?;
    let sock_addr = parse_and_validate_lan_addr(address)?;
    let vault_dir = target_dir
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(crate::models::AppSettings::default().vault_dir));
    fs::create_dir_all(&vault_dir)
        .map_err(|e| format!("Failed creating vault dir '{}': {}", vault_dir.display(), e))?;

    let safe_name = sanitize_received_filename(&manifest.file_name);
    let final_path = unique_dest_path(&vault_dir, &safe_name);
    let part_path = final_path.with_extension("clonebox_part");

    emit_lan_progress(
        app,
        LanTransferProgressEvent {
            direction: "receive".to_string(),
            file_name: safe_name.clone(),
            transferred_bytes: 0,
            total_bytes: manifest.size_bytes,
            percent: 0.0,
            speed_mbps: 0.0,
            stage: "connecting".to_string(),
            done: false,
            error: None,
        },
    );

    let mut stream = TcpStream::connect_timeout(&sock_addr, std::time::Duration::from_secs(6))
        .map_err(|e| format!("Failed connecting to {}: {}", sock_addr, e))?;
    let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(30)));
    let req = format!(
        "GET /download HTTP/1.1\r\nHost: {}\r\nX-CloneBox-Pin: {}\r\nConnection: close\r\n\r\n",
        sock_addr,
        pin.trim()
    );
    stream
        .write_all(req.as_bytes())
        .map_err(|e| format!("Failed sending download request: {}", e))?;

    let mut reader = BufReader::new(stream);
    let (status, _) = read_http_response_headers(&mut reader)?;
    if status != 200 {
        return Err(format!("Sender returned HTTP {} on download.", status));
    }

    let mut out = File::create(&part_path)
        .map_err(|e| format!("Failed creating temp file '{}': {}", part_path.display(), e))?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; TRANSFER_CHUNK_BYTES];
    let mut received: u64 = 0;
    let started = Instant::now();
    let mut last_emit = Instant::now();

    loop {
        if cancel.load(Ordering::SeqCst) {
            drop(out);
            let _ = fs::remove_file(&part_path);
            let msg = "LAN transfer cancelled by user.".to_string();
            emit_lan_progress(
                app,
                LanTransferProgressEvent {
                    direction: "receive".to_string(),
                    file_name: safe_name,
                    transferred_bytes: received,
                    total_bytes: manifest.size_bytes,
                    percent: 0.0,
                    speed_mbps: 0.0,
                    stage: "cancelled".to_string(),
                    done: true,
                    error: Some(msg.clone()),
                },
            );
            return Err(msg);
        }
        let n = match reader.read(&mut buf) {
            Ok(n) => n,
            Err(e) => {
                drop(out);
                let _ = fs::remove_file(&part_path);
                return Err(format!("LAN download read error: {}", e));
            }
        };
        if n == 0 {
            break;
        }
        if let Err(e) = out.write_all(&buf[..n]) {
            drop(out);
            let _ = fs::remove_file(&part_path);
            return Err(format!("LAN download write error: {}", e));
        }
        hasher.update(&buf[..n]);
        received += n as u64;
        if last_emit.elapsed().as_millis() >= 100 || received >= manifest.size_bytes {
            let elapsed = started.elapsed().as_secs_f64().max(0.001);
            let speed = (received as f64 / (1024.0 * 1024.0)) / elapsed;
            let pct = if manifest.size_bytes > 0 {
                ((received as f64 / manifest.size_bytes as f64) * 100.0).min(100.0)
            } else {
                0.0
            };
            emit_lan_progress(
                app,
                LanTransferProgressEvent {
                    direction: "receive".to_string(),
                    file_name: safe_name.clone(),
                    transferred_bytes: received,
                    total_bytes: manifest.size_bytes,
                    percent: pct,
                    speed_mbps: speed,
                    stage: "transferring".to_string(),
                    done: false,
                    error: None,
                },
            );
            last_emit = Instant::now();
        }
    }

    let _ = out.flush();
    drop(out);

    let actual_sha = hex::encode(hasher.finalize());
    if actual_sha != manifest.sha256 {
        let _ = fs::remove_file(&part_path);
        let msg = format!(
            "SHA-256 mismatch on received package (expected {}, got {}). Temp file deleted.",
            manifest.sha256, actual_sha
        );
        emit_lan_progress(
            app,
            LanTransferProgressEvent {
                direction: "receive".to_string(),
                file_name: safe_name,
                transferred_bytes: received,
                total_bytes: manifest.size_bytes,
                percent: 0.0,
                speed_mbps: 0.0,
                stage: "failed".to_string(),
                done: true,
                error: Some(msg.clone()),
            },
        );
        return Err(msg);
    }

    fs::rename(&part_path, &final_path).map_err(|e| {
        let _ = fs::remove_file(&part_path);
        format!("Failed finalizing received file: {}", e)
    })?;

    emit_lan_progress(
        app,
        LanTransferProgressEvent {
            direction: "receive".to_string(),
            file_name: safe_name,
            transferred_bytes: received,
            total_bytes: received,
            percent: 100.0,
            speed_mbps: 0.0,
            stage: "done".to_string(),
            done: true,
            error: None,
        },
    );

    Ok(final_path.to_string_lossy().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_lan_ip_guard_blocks_public_addresses() {
        assert!(parse_and_validate_lan_addr("192.168.1.5:8080").is_ok());
        assert!(parse_and_validate_lan_addr("10.0.0.2:1234").is_ok());
        assert!(parse_and_validate_lan_addr("127.0.0.1:9000").is_ok());
        assert!(parse_and_validate_lan_addr("8.8.8.8:443").is_err());
        assert!(parse_and_validate_lan_addr("example.com:80").is_err());
    }

    #[test]
    fn end_to_end_local_transfer_and_pin_lockout() {
        let tmp = std::env::temp_dir().join(format!("cbx_lan_test_{}", uuid::Uuid::new_v4()));
        let recv_dir = tmp.join("recv");
        fs::create_dir_all(&tmp).unwrap();
        let src = tmp.join("sample.clonebox");
        fs::write(&src, b"CLONEBOX_LAN_TEST_PAYLOAD_123456").unwrap();

        let status = start_lan_share(&src.to_string_lossy(), Some("SamplePkg")).unwrap();
        assert!(status.active);
        let addr = format!("127.0.0.1:{}", status.port.unwrap());
        let pin = status.pin.clone().unwrap();

        let manifest = fetch_lan_share_info(&addr, &pin).unwrap();
        assert_eq!(manifest.package_name, "SamplePkg");

        let saved = download_from_lan_share(&addr, &pin, Some(&recv_dir.to_string_lossy()), None).unwrap();
        assert_eq!(fs::read(&saved).unwrap(), b"CLONEBOX_LAN_TEST_PAYLOAD_123456");

        // Trigger 5 wrong PIN attempts -> must lock out
        for _ in 0..MAX_FAILED_PIN_ATTEMPTS {
            let _ = fetch_lan_share_info(&addr, "000000");
        }
        assert!(get_lan_share_status().locked_out);
        stop_lan_share();
        let _ = fs::remove_dir_all(&tmp);
    }
}
