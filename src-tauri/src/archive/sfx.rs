use crate::archive::format;
use crate::models::{
    emit_job_progress, AppFootprint, JobProgressEvent, PackageBlockInfo, PackageManifest,
};
use base64::{engine::general_purpose::STANDARD as BASE64_STANDARD, Engine as _};
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Cursor, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;

pub const SFX_TRAILER_MAGIC: &[u8; 8] = b"CBXSFX01";
pub const SFX_TRAILER_SIZE: usize = 16;
/// Safe Windows PE executable ceiling (~3.54 GiB) below the 4 GiB PE limit
/// ("This app can't run on your PC" when an SFX .exe exceeds 4 GiB).
pub const MAX_EMBEDDED_SFX_BYTES: u64 = 3_800_000_000;

pub fn is_oversize_sfx_bytes(size_bytes: u64) -> bool {
    size_bytes > MAX_EMBEDDED_SFX_BYTES
}

pub fn sanitize_package_file_stem(name: &str) -> String {
    let mut cleaned: String = name
        .trim()
        .chars()
        .map(|c| {
            if matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    while cleaned.ends_with('.') || cleaned.ends_with(' ') {
        cleaned.pop();
    }
    let cleaned = cleaned.trim().to_string();
    if cleaned.is_empty() {
        return "CloneBoxPackage".to_string();
    }
    let upper = cleaned.to_ascii_uppercase();
    if matches!(
        upper.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    ) {
        return format!("{}_Pkg", cleaned);
    }
    cleaned
}

/// Resolves a companion `.clonebox` archive sitting alongside an un-bundled Setup `.exe` stub.
/// Checks `<stem>.clonebox`, `<stem without -Setup/_Setup>.clonebox`, or a single `*.clonebox` in the directory.
pub fn find_companion_clonebox(exe_path: &Path) -> Option<PathBuf> {
    let dir = exe_path.parent()?;
    let stem = exe_path.file_stem()?.to_str()?;

    let mut candidate_stems = vec![stem.to_string()];
    let lower = stem.to_ascii_lowercase();
    for suffix in ["-setup", "_setup", " setup"] {
        if lower.ends_with(suffix) && stem.len() > suffix.len() {
            let trimmed = stem[..stem.len() - suffix.len()].trim();
            if !trimmed.is_empty() {
                candidate_stems.push(trimmed.to_string());
            }
        }
    }

    for cand_stem in candidate_stems {
        let cand = dir.join(format!("{}.clonebox", cand_stem));
        if cand.is_file() && has_clonebox_magic(&cand) {
            return Some(cand);
        }
    }

    let entries = fs::read_dir(dir).ok()?;
    let mut found: Vec<PathBuf> = Vec::new();
    for entry in entries.flatten() {
        let p = entry.path();
        if !p.is_file() {
            continue;
        }
        let is_cbx = p
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("clonebox"))
            .unwrap_or(false);
        if is_cbx && has_clonebox_magic(&p) {
            found.push(p);
            if found.len() > 1 {
                return None;
            }
        }
    }

    if found.len() == 1 {
        found.into_iter().next()
    } else {
        None
    }
}

fn has_clonebox_magic(path: &Path) -> bool {
    let Ok(mut f) = File::open(path) else {
        return false;
    };
    let mut magic = [0u8; 8];
    f.read_exact(&mut magic).is_ok() && &magic == format::MAGIC
}

pub trait ReadSeek: Read + Seek + Send {}
impl<T: Read + Seek + Send> ReadSeek for T {}

/// Bounded reader over an embedded `.clonebox` payload inside an SFX `.exe`.
pub struct PayloadSliceReader {
    file: File,
    start: u64,
    len: u64,
    pos: u64,
}

impl PayloadSliceReader {
    pub fn new(file: File, start: u64, len: u64) -> Self {
        Self {
            file,
            start,
            len,
            pos: 0,
        }
    }
}

impl Read for PayloadSliceReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.pos >= self.len {
            return Ok(0);
        }
        let remaining = (self.len - self.pos) as usize;
        let to_read = buf.len().min(remaining);
        self.file.seek(SeekFrom::Start(self.start + self.pos))?;
        let n = self.file.read(&mut buf[..to_read])?;
        self.pos += n as u64;
        Ok(n)
    }
}

impl Seek for PayloadSliceReader {
    fn seek(&mut self, style: SeekFrom) -> io::Result<u64> {
        let next: i128 = match style {
            SeekFrom::Start(offset) => offset as i128,
            SeekFrom::End(delta) => (self.len as i128) + (delta as i128),
            SeekFrom::Current(delta) => (self.pos as i128) + (delta as i128),
        };
        if next < 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Negative seek position",
            ));
        }
        self.pos = next as u64;
        Ok(self.pos)
    }
}

/// Returns true if `path` is a valid CloneBox SFX executable containing a `CBXSFX01` trailer.
pub fn is_sfx_executable(path: &Path) -> bool {
    let Ok(file) = File::open(path) else {
        return false;
    };
    let mut reader = BufReader::new(file);
    read_sfx_trailer(&mut reader).is_ok()
}

/// Opens either a `.clonebox` archive or a CloneBox SFX `.exe` transparently,
/// returning `(reader, total_file_size_bytes, is_sfx)`.
pub fn open_package_reader(path: &Path) -> Result<(Box<dyn ReadSeek>, u64, bool), String> {
    let mut file = File::open(path)
        .map_err(|e| format!("Failed to open package '{}': {}", path.display(), e))?;
    let file_size_bytes = file
        .metadata()
        .map(|m| m.len())
        .map_err(|e| format!("Failed to read metadata for '{}': {}", path.display(), e))?;

    if let Ok((payload_offset, trailer_offset)) = read_sfx_trailer(&mut file) {
        let payload_len = trailer_offset.saturating_sub(payload_offset);
        let slice = PayloadSliceReader::new(file, payload_offset, payload_len);
        return Ok((Box::new(BufReader::new(slice)), file_size_bytes, true));
    }

    file.seek(SeekFrom::Start(0))
        .map_err(|e| format!("Failed to rewind package '{}': {}", path.display(), e))?;
    Ok((Box::new(BufReader::new(file)), file_size_bytes, false))
}

fn stub_binary_names() -> &'static [&'static str] {
    if cfg!(target_os = "windows") {
        &["clonebox-sfx-stub.exe", "clonebox_sfx_stub.exe"]
    } else {
        &["clonebox-sfx-stub", "clonebox_sfx_stub"]
    }
}

pub fn find_sfx_stub_exe() -> Result<PathBuf, String> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    let names = stub_binary_names();

    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            for name in names {
                candidates.push(dir.join(name));
            }
            if let Some(parent) = dir.parent() {
                for name in names {
                    candidates.push(parent.join(name));
                }
            }
        }
    }

    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    for profile in ["release", "debug"] {
        for name in names {
            candidates.push(manifest_dir.join("target").join(profile).join(name));
        }
    }

    if let Ok(cwd) = std::env::current_dir() {
        for profile in ["release", "debug"] {
            for name in names {
                candidates.push(cwd.join("target").join(profile).join(name));
                candidates.push(cwd.join("src-tauri").join("target").join(profile).join(name));
            }
        }
    }

    for candidate in &candidates {
        if candidate.is_file() {
            return Ok(candidate.clone());
        }
    }

    Err(format!(
        "Could not locate clonebox-sfx-stub binary. Build it with `cargo build --offline --bin clonebox-sfx-stub`. Searched: {}",
        candidates
            .iter()
            .take(6)
            .map(|p| p.display().to_string())
            .collect::<Vec<_>>()
            .join(", ")
    ))
}

pub fn read_sfx_trailer<R: Read + Seek>(reader: &mut R) -> Result<(u64, u64), String> {
    let total_len = reader
        .seek(SeekFrom::End(0))
        .map_err(|e| format!("Failed to seek SFX file end: {}", e))?;
    if total_len < (SFX_TRAILER_SIZE + format::HEADER_SIZE) as u64 {
        return Err("Executable does not contain an embedded CloneBox SFX payload".to_string());
    }

    let trailer_offset = total_len - SFX_TRAILER_SIZE as u64;
    reader
        .seek(SeekFrom::Start(trailer_offset))
        .map_err(|e| format!("Failed to seek SFX trailer: {}", e))?;

    let mut trailer = [0u8; SFX_TRAILER_SIZE];
    reader
        .read_exact(&mut trailer)
        .map_err(|e| format!("Failed to read SFX trailer: {}", e))?;

    if &trailer[8..16] != SFX_TRAILER_MAGIC {
        return Err("Missing CBXSFX01 trailer magic in executable".to_string());
    }

    let payload_offset = u64::from_le_bytes(trailer[0..8].try_into().unwrap());
    if payload_offset == 0 || payload_offset >= trailer_offset {
        return Err(format!(
            "Invalid SFX payload offset {} (trailer at {})",
            payload_offset, trailer_offset
        ));
    }

    Ok((payload_offset, trailer_offset))
}

pub fn copy_stub_to_writer<W: Write>(
    stub_path: &Path,
    writer: &mut W,
    cancel_flag: Option<&Arc<AtomicBool>>,
) -> Result<u64, String> {
    if !stub_path.is_file() {
        return Err(format!("SFX stub binary does not exist: {}", stub_path.display()));
    }
    let mut stub_reader = BufReader::new(
        File::open(stub_path).map_err(|e| format!("Failed to open SFX stub: {}", e))?,
    );
    let mut buf = vec![0u8; 256 * 1024];
    let mut actual_stub_len = 0u64;
    loop {
        if cancel_flag.map(|f| f.load(Ordering::SeqCst)).unwrap_or(false) {
            return Err("SFX export cancelled by user".to_string());
        }
        let n = stub_reader
            .read(&mut buf)
            .map_err(|e| format!("Failed reading SFX stub: {}", e))?;
        if n == 0 {
            break;
        }
        writer
            .write_all(&buf[..n])
            .map_err(|e| format!("Failed writing SFX stub bytes: {}", e))?;
        actual_stub_len += n as u64;
    }
    Ok(actual_stub_len)
}

pub fn write_sfx_trailer<W: Write>(writer: &mut W, payload_offset: u64) -> Result<(), String> {
    writer
        .write_all(&payload_offset.to_le_bytes())
        .map_err(|e| format!("Failed to write SFX payload offset: {}", e))?;
    writer
        .write_all(SFX_TRAILER_MAGIC)
        .map_err(|e| format!("Failed to write SFX trailer magic: {}", e))?;
    Ok(())
}

pub fn export_sfx_exe_with_stub(
    stub_path: &Path,
    package_path: &str,
    output_exe_path: &str,
    app: Option<&tauri::AppHandle>,
    cancel_flag: Option<&Arc<AtomicBool>>,
    job_id: &str,
) -> Result<String, String> {
    export_sfx_exe_with_stub_and_icon(
        stub_path,
        package_path,
        output_exe_path,
        None,
        app,
        cancel_flag,
        job_id,
    )
}

pub fn export_sfx_exe_with_stub_and_icon(
    stub_path: &Path,
    package_path: &str,
    output_exe_path: &str,
    icon_override_uri: Option<&str>,
    app: Option<&tauri::AppHandle>,
    cancel_flag: Option<&Arc<AtomicBool>>,
    job_id: &str,
) -> Result<String, String> {
    let start = Instant::now();
    let pkg_path = Path::new(package_path);
    if !pkg_path.is_file() {
        return Err(format!("Package file does not exist: {}", package_path));
    }
    if !stub_path.is_file() {
        return Err(format!("SFX stub binary does not exist: {}", stub_path.display()));
    }

    // Validate package header before wrapping and resolve primary/largest app icon when unencrypted
    let (pkg_len, resolved_icon_uri) = {
        let (mut check_reader, _, _) = open_package_reader(pkg_path)?;
        let (header, index) = format::read_archive_metadata(&mut check_reader)?;
        let len = check_reader
            .seek(SeekFrom::End(0))
            .map_err(|e| format!("Failed to measure package payload size: {}", e))?;

        let icon_uri = if let Some(explicit) = icon_override_uri {
            let trimmed = explicit.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        } else if !header.is_encrypted() {
            extract_primary_icon_from_archive(&mut check_reader, &header, &index)
        } else {
            None
        };

        (len, icon_uri)
    };

    let out_path = PathBuf::from(output_exe_path);
    if let Some(parent) = out_path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create output directory: {}", e))?;
        }
    }

    // Prepare stub on the target output drive (with Win32 PE icon resource patched before measuring stub length & writing CBXSFX01 trailer)
    let prepared_stub = TempPatchedStub::prepare_in_dir(
        stub_path,
        resolved_icon_uri.as_deref(),
        out_path.parent(),
    )?;
    let effective_stub_path = prepared_stub.path();

    let stub_len = fs::metadata(effective_stub_path)
        .map_err(|e| format!("Failed to stat stub binary: {}", e))?
        .len();
    let total_bytes = stub_len.saturating_add(pkg_len);
    let final_sfx_bytes = total_bytes.saturating_add(SFX_TRAILER_SIZE as u64);
    if final_sfx_bytes > MAX_EMBEDDED_SFX_BYTES {
        return Err(format!(
            "[OVERSIZE_SFX_LIMIT] Standalone SFX .exe size ({} bytes) exceeds Windows PE safe limit ({} bytes). Windows refuses to execute .exe files above 4 GiB. Use Installer Folder mode (convert_package_to_installer_folder) instead.",
            final_sfx_bytes, MAX_EMBEDDED_SFX_BYTES
        ));
    }

    let tmp_path = out_path.with_extension(format!("exe.tmp.{}", uuid::Uuid::new_v4()));

    let write_res = (|| -> Result<(), String> {
        let out_file = File::create(&tmp_path)
            .map_err(|e| format!("Failed to create temporary SFX output: {}", e))?;
        let mut writer = BufWriter::with_capacity(256 * 1024, out_file);
        let mut buf = vec![0u8; 256 * 1024];

        // 1. Copy (potentially icon-patched) stub binary
        let actual_stub_len = copy_stub_to_writer(effective_stub_path, &mut writer, cancel_flag)?;
        let mut copied = actual_stub_len;

        // 2. Copy .clonebox payload (if source is already SFX .exe, open_package_reader yields only the inner payload slice)
        let (mut pkg_reader, _, _) = open_package_reader(pkg_path)?;
        loop {
            if cancel_flag.map(|f| f.load(Ordering::SeqCst)).unwrap_or(false) {
                return Err("SFX export cancelled by user".to_string());
            }
            let n = pkg_reader
                .read(&mut buf)
                .map_err(|e| format!("Failed reading package payload: {}", e))?;
            if n == 0 {
                break;
            }
            writer
                .write_all(&buf[..n])
                .map_err(|e| format!("Failed writing package payload to SFX: {}", e))?;
            copied += n as u64;

            if let Some(handle) = app {
                let pct = if total_bytes > 0 {
                    (copied as f64 / total_bytes as f64) * 98.0
                } else {
                    50.0
                };
                let elapsed = start.elapsed().as_secs_f64().max(0.001);
                let speed_mbps = (copied as f64 / (1024.0 * 1024.0)) / elapsed;
                emit_job_progress(
                    handle,
                    JobProgressEvent {
                        job_id: job_id.to_string(),
                        job_type: "sfx".to_string(),
                        stage: "Embedding .clonebox payload into SFX executable".to_string(),
                        current_block: None,
                        current_item: Some(output_exe_path.to_string()),
                        percent: pct.min(98.0),
                        processed_bytes: copied,
                        compressed_bytes: Some(copied),
                        total_bytes,
                        speed_mbps,
                        compression_ratio: None,
                        eta_seconds: None,
                        done: false,
                        cancelled: false,
                        error: None, paused: false, priority: None, allocated_workers: None, compute_backend: None, compression_policy: None, compression_level: None, package_name: None,
                    },
                );
            }
        }

        // 3. Append 16-byte trailer: [u64 payload_offset LE][b"CBXSFX01"]
        write_sfx_trailer(&mut writer, actual_stub_len)?;
        writer
            .flush()
            .map_err(|e| format!("Failed to flush SFX executable: {}", e))?;
        Ok(())
    })();

    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp_path);
        if let Some(handle) = app {
            let cancelled = cancel_flag.map(|f| f.load(Ordering::SeqCst)).unwrap_or(false);
            emit_job_progress(
                handle,
                JobProgressEvent {
                    job_id: job_id.to_string(),
                    job_type: "sfx".to_string(),
                    stage: "SFX export failed".to_string(),
                    current_block: None,
                    current_item: None,
                    percent: 0.0,
                    processed_bytes: 0,
                    compressed_bytes: None,
                    total_bytes,
                    speed_mbps: 0.0,
                    compression_ratio: None,
                    eta_seconds: None,
                    done: true,
                    cancelled,
                    error: Some(err.clone()), paused: false, priority: None, allocated_workers: None, compute_backend: None, compression_policy: None, compression_level: None, package_name: None,
                },
            );
        }
        return Err(err);
    }

    if out_path.exists() {
        let _ = fs::remove_file(&out_path);
    }
    fs::rename(&tmp_path, &out_path).map_err(|e| {
        let _ = fs::remove_file(&tmp_path);
        format!("Failed to finalize SFX executable '{}': {}", output_exe_path, e)
    })?;

    notify_explorer_path_updated(&out_path);

    if let Some(handle) = app {
        let elapsed = start.elapsed().as_secs_f64().max(0.001);
        let speed_mbps = (total_bytes as f64 / (1024.0 * 1024.0)) / elapsed;
        emit_job_progress(
            handle,
            JobProgressEvent {
                job_id: job_id.to_string(),
                job_type: "sfx".to_string(),
                stage: "SFX executable ready".to_string(),
                current_block: None,
                current_item: Some(output_exe_path.to_string()),
                percent: 100.0,
                processed_bytes: total_bytes,
                compressed_bytes: Some(total_bytes + 16),
                total_bytes,
                speed_mbps,
                compression_ratio: None,
                eta_seconds: Some(0),
                done: true,
                cancelled: false,
                error: None, paused: false, priority: None, allocated_workers: None, compute_backend: None, compression_policy: None, compression_level: None, package_name: None,
            },
        );
    }

    Ok(out_path.to_string_lossy().to_string())
}

pub fn export_sfx_exe_sync(package_path: &str, output_exe_path: &str) -> Result<String, String> {
    let stub = find_sfx_stub_exe()?;
    let job_id = format!("sfx-{}", uuid::Uuid::new_v4());
    export_sfx_exe_with_stub(&stub, package_path, output_exe_path, None, None, &job_id)
}

/// Select the SFX icon from `AppFootprint` items: if 1 app -> its icon;
/// if multiple apps -> the icon of the largest app (by `total_size_bytes`) with a valid icon.
pub fn select_sfx_icon_from_footprints(footprints: &[AppFootprint]) -> Option<String> {
    footprints
        .iter()
        .filter(|fp| {
            fp.icon_base64
                .as_deref()
                .map(|uri| !uri.trim().is_empty() && decode_icon_data_uri_to_rgba(uri).is_some())
                .unwrap_or(false)
        })
        .max_by_key(|fp| fp.total_size_bytes)
        .and_then(|fp| fp.icon_base64.clone())
}

/// Select the SFX icon from an already-created archive's `PackageManifest` and blocks.
pub fn select_sfx_icon_from_manifest(
    manifest: &PackageManifest,
    blocks: &[PackageBlockInfo],
    extra_icons: &HashMap<String, String>,
) -> Option<String> {
    let mut size_by_app: HashMap<&str, u64> = HashMap::new();
    for blk in blocks {
        if blk.layer != "icon" && blk.layer != "manifest" {
            *size_by_app.entry(blk.app_id.as_str()).or_insert(0) += blk.uncompressed_size;
        }
    }

    manifest
        .apps
        .iter()
        .filter_map(|app| {
            let candidate = app
                .icon_base64
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .or_else(|| extra_icons.get(&app.id).map(|s| s.as_str()))?;
            if decode_icon_data_uri_to_rgba(candidate).is_some() {
                let sz = size_by_app.get(app.id.as_str()).copied().unwrap_or(0);
                Some((sz, candidate.to_string()))
            } else {
                None
            }
        })
        .max_by_key(|(sz, _)| *sz)
        .map(|(_, uri)| uri)
}

pub(crate) fn extract_primary_icon_from_archive<R: Read + Seek>(
    reader: &mut R,
    header: &format::ArchiveHeader,
    index: &format::ArchiveIndex,
) -> Option<String> {
    let (m_idx, m_blk) = index
        .blocks
        .iter()
        .enumerate()
        .find(|(_, b)| b.key == "manifest.json" || b.layer == "manifest")?;
    let m_bytes = format::read_block_verified(reader, header, m_idx, m_blk, None).ok()?;
    let manifest: PackageManifest = serde_json::from_slice(&m_bytes).ok()?;

    let mut extra_icons: HashMap<String, String> = HashMap::new();
    for (idx, blk) in index.blocks.iter().enumerate() {
        if blk.layer == "icon" {
            if let Ok(bytes) = format::read_block_verified(reader, header, idx, blk, None) {
                if let Ok(text) = String::from_utf8(bytes) {
                    if !text.trim().is_empty() {
                        extra_icons.insert(blk.app_id.clone(), text);
                    }
                }
            }
        }
    }

    select_sfx_icon_from_manifest(&manifest, &index.blocks, &extra_icons)
}

pub fn decode_icon_data_uri_to_rgba(uri: &str) -> Option<(u32, u32, Vec<u8>)> {
    let trimmed = uri.trim();
    if trimmed.is_empty() {
        return None;
    }
    let b64 = match trimmed.find(";base64,") {
        Some(pos) => &trimmed[pos + ";base64,".len()..],
        None => trimmed,
    };
    let raw = BASE64_STANDARD.decode(b64.trim()).ok()?;
    if raw.len() < 8 {
        return None;
    }

    if raw.starts_with(b"\x89PNG\r\n\x1a\n") {
        let mut decoder = png::Decoder::new(Cursor::new(&raw));
        decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::ALPHA);
        let mut reader = decoder.read_info().ok()?;
        let mut buf = vec![0u8; reader.output_buffer_size()];
        let info = reader.next_frame(&mut buf).ok()?;
        let data = &buf[..info.buffer_size()];
        let rgba = match info.color_type {
            png::ColorType::Rgba => data.to_vec(),
            png::ColorType::Rgb => {
                let mut out = Vec::with_capacity((info.width * info.height * 4) as usize);
                for ch in data.chunks_exact(3) {
                    out.extend_from_slice(&[ch[0], ch[1], ch[2], 255]);
                }
                out
            }
            png::ColorType::GrayscaleAlpha => {
                let mut out = Vec::with_capacity((info.width * info.height * 4) as usize);
                for ch in data.chunks_exact(2) {
                    out.extend_from_slice(&[ch[0], ch[0], ch[0], ch[1]]);
                }
                out
            }
            png::ColorType::Grayscale => {
                let mut out = Vec::with_capacity((info.width * info.height * 4) as usize);
                for &g in data {
                    out.extend_from_slice(&[g, g, g, 255]);
                }
                out
            }
            png::ColorType::Indexed => return None,
        };
        if info.width == 0 || info.height == 0 {
            return None;
        }
        return Some((info.width, info.height, rgba));
    }

    // Fallback for embedded `.ico` data URIs
    if raw.starts_with(&[0, 0, 1, 0]) {
        let icon_dir = ico::IconDir::read(Cursor::new(&raw)).ok()?;
        let best = icon_dir
            .entries()
            .iter()
            .max_by_key(|e| (e.bits_per_pixel(), e.width()))?;
        let image = best.decode().ok()?;
        return Some((image.width(), image.height(), image.rgba_data().to_vec()));
    }

    None
}

fn resize_rgba_bilinear(
    src: &[u8],
    src_w: u32,
    src_h: u32,
    dst_w: u32,
    dst_h: u32,
) -> Vec<u8> {
    if src_w == dst_w && src_h == dst_h {
        return src.to_vec();
    }
    let mut dst = vec![0u8; (dst_w * dst_h * 4) as usize];
    let x_scale = src_w as f32 / dst_w as f32;
    let y_scale = src_h as f32 / dst_h as f32;

    for dy in 0..dst_h {
        let sy = ((dy as f32 + 0.5) * y_scale - 0.5).clamp(0.0, (src_h - 1) as f32);
        let y0 = sy.floor() as u32;
        let y1 = (y0 + 1).min(src_h - 1);
        let wy = sy - y0 as f32;

        for dx in 0..dst_w {
            let sx = ((dx as f32 + 0.5) * x_scale - 0.5).clamp(0.0, (src_w - 1) as f32);
            let x0 = sx.floor() as u32;
            let x1 = (x0 + 1).min(src_w - 1);
            let wx = sx - x0 as f32;

            let i00 = ((y0 * src_w + x0) * 4) as usize;
            let i10 = ((y0 * src_w + x1) * 4) as usize;
            let i01 = ((y1 * src_w + x0) * 4) as usize;
            let i11 = ((y1 * src_w + x1) * 4) as usize;
            let di = ((dy * dst_w + dx) * 4) as usize;

            for c in 0..4 {
                let p00 = src[i00 + c] as f32;
                let p10 = src[i10 + c] as f32;
                let p01 = src[i01 + c] as f32;
                let p11 = src[i11 + c] as f32;
                let top = p00 * (1.0 - wx) + p10 * wx;
                let bot = p01 * (1.0 - wx) + p11 * wx;
                dst[di + c] = (top * (1.0 - wy) + bot * wy).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    dst
}

fn encode_icon_dib_32bpp(rgba: &[u8], w: u32, h: u32) -> Vec<u8> {
    let mask_stride = ((w as usize + 31) / 32) * 4;
    let xor_size = (w as usize) * (h as usize) * 4;
    let and_size = mask_stride * (h as usize);
    let mut out = Vec::with_capacity(40 + xor_size + and_size);

    // BITMAPINFOHEADER (40 bytes); biHeight MUST be 2 * h in RT_ICON resources
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(w as i32).to_le_bytes());
    out.extend_from_slice(&((h * 2) as i32).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // biPlanes
    out.extend_from_slice(&32u16.to_le_bytes()); // biBitCount
    out.extend_from_slice(&0u32.to_le_bytes()); // BI_RGB
    out.extend_from_slice(&((xor_size + and_size) as u32).to_le_bytes());
    out.extend_from_slice(&[0u8; 16]);

    // Bottom-up BGRA XOR bitmap
    for y in (0..h as usize).rev() {
        let row_start = y * (w as usize) * 4;
        for x in 0..w as usize {
            let px = row_start + x * 4;
            out.push(rgba[px + 2]);
            out.push(rgba[px + 1]);
            out.push(rgba[px]);
            out.push(rgba[px + 3]);
        }
    }

    // Bottom-up 1bpp AND mask
    for y in (0..h as usize).rev() {
        let mut row = vec![0u8; mask_stride];
        let row_start = y * (w as usize) * 4;
        for x in 0..w as usize {
            let alpha = rgba[row_start + x * 4 + 3];
            if alpha == 0 {
                row[x / 8] |= 1 << (7 - (x % 8));
            }
        }
        out.extend_from_slice(&row);
    }

    out
}

fn encode_icon_png(rgba: &[u8], w: u32, h: u32) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, w, h);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder
            .write_header()
            .map_err(|e| format!("PNG icon header error: {}", e))?;
        writer
            .write_image_data(rgba)
            .map_err(|e| format!("PNG icon write error: {}", e))?;
    }
    Ok(out)
}

/// Build `(grp_icon_dir_bytes, Vec<(size_px, icon_resource_bytes)>)` ready for `RT_GROUP_ICON` & `RT_ICON`.
pub fn build_win32_icon_resources(icon_data_uri: &str) -> Result<(Vec<u8>, Vec<Vec<u8>>), String> {
    let (src_w, src_h, src_rgba) = decode_icon_data_uri_to_rgba(icon_data_uri)
        .ok_or_else(|| "Unable to decode icon data URI to RGBA".to_string())?;

    let sizes: &[u32] = &[16, 32, 48, 64, 128, 256];
    let mut entries: Vec<(u32, Vec<u8>)> = Vec::with_capacity(sizes.len());

    for &sz in sizes {
        let resized = resize_rgba_bilinear(&src_rgba, src_w, src_h, sz, sz);
        let payload = if sz <= 48 {
            encode_icon_dib_32bpp(&resized, sz, sz)
        } else {
            encode_icon_png(&resized, sz, sz)?
        };
        entries.push((sz, payload));
    }

    let mut grp = Vec::with_capacity(6 + entries.len() * 14);
    grp.extend_from_slice(&0u16.to_le_bytes()); // idReserved
    grp.extend_from_slice(&1u16.to_le_bytes()); // idType = 1 (Icon)
    grp.extend_from_slice(&(entries.len() as u16).to_le_bytes());

    let mut payloads = Vec::with_capacity(entries.len());
    for (idx, (sz, data)) in entries.into_iter().enumerate() {
        let wh_byte: u8 = if sz >= 256 { 0 } else { sz as u8 };
        grp.push(wh_byte); // bWidth
        grp.push(wh_byte); // bHeight
        grp.push(0); // bColorCount
        grp.push(0); // bReserved
        grp.extend_from_slice(&1u16.to_le_bytes()); // wPlanes
        grp.extend_from_slice(&32u16.to_le_bytes()); // wBitCount
        grp.extend_from_slice(&(data.len() as u32).to_le_bytes()); // dwBytesInRes
        grp.extend_from_slice(&((idx + 1) as u16).to_le_bytes()); // nID (1..=N)
        payloads.push(data);
    }

    Ok((grp, payloads))
}

/// Writes a standard multi-resolution `.ico` file (`16..=256` px) decoded from an app icon data URI.
pub fn write_ico_file_from_data_uri(icon_data_uri: &str, out_ico_path: &Path) -> Result<(), String> {
    let (grp, payloads) = build_win32_icon_resources(icon_data_uri)?;
    if grp.len() < 6 {
        return Err("Invalid icon resource group header".to_string());
    }
    let count = u16::from_le_bytes([grp[4], grp[5]]) as usize;
    if count == 0 || count != payloads.len() || grp.len() < 6 + count * 14 {
        return Err("Mismatched icon frame count while building .ico".to_string());
    }

    if let Some(parent) = out_ico_path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create .ico parent directory: {}", e))?;
        }
    }

    let mut out = Vec::with_capacity(6 + count * 16 + payloads.iter().map(|p| p.len()).sum::<usize>());
    out.extend_from_slice(&0u16.to_le_bytes()); // idReserved
    out.extend_from_slice(&1u16.to_le_bytes()); // idType = 1 (Icon)
    out.extend_from_slice(&(count as u16).to_le_bytes());

    let mut image_offset = (6 + count * 16) as u32;
    for (idx, payload) in payloads.iter().enumerate() {
        let entry_off = 6 + idx * 14;
        // First 12 bytes match ICONDIRENTRY (bWidth, bHeight, bColorCount, bReserved, wPlanes, wBitCount, dwBytesInRes)
        out.extend_from_slice(&grp[entry_off..entry_off + 12]);
        out.extend_from_slice(&image_offset.to_le_bytes());
        image_offset = image_offset
            .checked_add(payload.len() as u32)
            .ok_or_else(|| "Icon payload exceeds 4 GiB".to_string())?;
    }
    for payload in &payloads {
        out.extend_from_slice(payload);
    }

    clear_hidden_system_readonly_attrs(out_ico_path);
    fs::write(out_ico_path, &out)
        .map_err(|e| format!("Failed to write '{}': {}", out_ico_path.display(), e))?;
    Ok(())
}

/// Copies the lightweight icon-patched `clonebox-sfx-stub` executable WITHOUT appending any payload
/// or `CBXSFX01` trailer (for companion `.clonebox` installer folders).
pub fn write_lightweight_setup_stub(
    stub_path: &Path,
    output_exe_path: &Path,
    icon_override_uri: Option<&str>,
    cancel_flag: Option<&Arc<AtomicBool>>,
) -> Result<u64, String> {
    if !stub_path.is_file() {
        return Err(format!("SFX stub binary does not exist: {}", stub_path.display()));
    }
    if let Some(parent) = output_exe_path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create output directory: {}", e))?;
        }
    }

    let prepared_stub = TempPatchedStub::prepare_in_dir(
        stub_path,
        icon_override_uri,
        output_exe_path.parent(),
    )?;
    let effective_stub = prepared_stub.path();
    let tmp_path = output_exe_path.with_extension(format!("exe.tmp.{}", uuid::Uuid::new_v4()));

    let write_res = (|| -> Result<u64, String> {
        let out_file = File::create(&tmp_path)
            .map_err(|e| format!("Failed to create temporary Setup stub: {}", e))?;
        let mut writer = BufWriter::with_capacity(256 * 1024, out_file);
        let written = copy_stub_to_writer(effective_stub, &mut writer, cancel_flag)?;
        writer
            .flush()
            .map_err(|e| format!("Failed to flush Setup stub: {}", e))?;
        Ok(written)
    })();

    let written = match write_res {
        Ok(n) => n,
        Err(e) => {
            let _ = fs::remove_file(&tmp_path);
            return Err(e);
        }
    };

    if output_exe_path.exists() {
        let _ = fs::remove_file(output_exe_path);
    }
    fs::rename(&tmp_path, output_exe_path).map_err(|e| {
        let _ = fs::remove_file(&tmp_path);
        format!(
            "Failed to finalize Setup executable '{}': {}",
            output_exe_path.display(),
            e
        )
    })?;
    notify_explorer_path_updated(output_exe_path);
    Ok(written)
}

#[cfg(target_os = "windows")]
fn clear_hidden_system_readonly_attrs(path: &Path) {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{
        GetFileAttributesW, SetFileAttributesW, FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_NORMAL,
        FILE_ATTRIBUTE_READONLY, FILE_ATTRIBUTE_SYSTEM, INVALID_FILE_ATTRIBUTES,
    };
    if !path.exists() {
        return;
    }
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    unsafe {
        let attrs = GetFileAttributesW(PCWSTR(wide.as_ptr()));
        if attrs != INVALID_FILE_ATTRIBUTES {
            let cleared = attrs
                & !(FILE_ATTRIBUTE_HIDDEN.0 | FILE_ATTRIBUTE_SYSTEM.0 | FILE_ATTRIBUTE_READONLY.0);
            let target = if cleared == 0 {
                FILE_ATTRIBUTE_NORMAL.0
            } else {
                cleared
            };
            let _ = SetFileAttributesW(PCWSTR(wide.as_ptr()), windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES(target));
        }
    }
}

#[cfg(not(target_os = "windows"))]
fn clear_hidden_system_readonly_attrs(_path: &Path) {}

/// Applies a custom folder icon (`package.ico` + `desktop.ini`) to `folder_dir` so Windows Explorer
/// displays the package icon directly on the folder. Fail-safe on non-Windows/tests.
pub fn apply_folder_icon_and_desktop_ini(
    folder_dir: &Path,
    icon_path: Option<&Path>,
    label: Option<&str>,
) -> Result<(), String> {
    fs::create_dir_all(folder_dir)
        .map_err(|e| format!("Failed to create folder '{}': {}", folder_dir.display(), e))?;

    let target_ico = folder_dir.join("package.ico");
    let mut icon_resource = None;

    if let Some(src_ico) = icon_path {
        if src_ico.is_file() {
            if src_ico != target_ico {
                clear_hidden_system_readonly_attrs(&target_ico);
                fs::copy(src_ico, &target_ico).map_err(|e| {
                    format!(
                        "Failed to copy icon '{}' to '{}': {}",
                        src_ico.display(),
                        target_ico.display(),
                        e
                    )
                })?;
            }
            icon_resource = Some("package.ico,0".to_string());
        }
    } else if target_ico.is_file() {
        icon_resource = Some("package.ico,0".to_string());
    }

    if icon_resource.is_none() {
        // Fallback to any Setup.exe / .exe inside folder_dir so folder still gets CloneBox icon
        if let Ok(entries) = fs::read_dir(folder_dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_file()
                    && p.extension()
                        .and_then(|e| e.to_str())
                        .map(|e| e.eq_ignore_ascii_case("exe"))
                        .unwrap_or(false)
                {
                    if let Some(fname) = p.file_name().and_then(|n| n.to_str()) {
                        icon_resource = Some(format!("{},0", fname));
                        break;
                    }
                }
            }
        }
    }

    let Some(icon_res) = icon_resource else {
        return Ok(());
    };

    let desktop_ini_path = folder_dir.join("desktop.ini");
    clear_hidden_system_readonly_attrs(&desktop_ini_path);

    let mut content = format!(
        "[.ShellClassInfo]\r\nIconResource={}\r\nConfirmFileOp=0\r\n",
        icon_res
    );
    if let Some(lbl) = label.map(str::trim).filter(|s| !s.is_empty()) {
        let safe_lbl = lbl.replace(['\r', '\n'], " ");
        content.push_str(&format!("InfoTip={}\r\n", safe_lbl));
    }

    fs::write(&desktop_ini_path, content.as_bytes()).map_err(|e| {
        format!(
            "Failed to write '{}': {}",
            desktop_ini_path.display(),
            e
        )
    })?;

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        use windows::Win32::Storage::FileSystem::{
            GetFileAttributesW, SetFileAttributesW, FILE_ATTRIBUTE_HIDDEN,
            FILE_ATTRIBUTE_READONLY, FILE_ATTRIBUTE_SYSTEM, FILE_FLAGS_AND_ATTRIBUTES,
            INVALID_FILE_ATTRIBUTES,
        };

        let hidden_sys = FILE_FLAGS_AND_ATTRIBUTES(FILE_ATTRIBUTE_HIDDEN.0 | FILE_ATTRIBUTE_SYSTEM.0);
        let ini_wide: Vec<u16> = desktop_ini_path
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        unsafe {
            let _ = SetFileAttributesW(PCWSTR(ini_wide.as_ptr()), hidden_sys);
        }

        if target_ico.is_file() {
            let ico_wide: Vec<u16> = target_ico
                .as_os_str()
                .encode_wide()
                .chain(std::iter::once(0))
                .collect();
            unsafe {
                let _ = SetFileAttributesW(PCWSTR(ico_wide.as_ptr()), hidden_sys);
            }
        }

        let dir_wide: Vec<u16> = folder_dir
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        unsafe {
            let cur = GetFileAttributesW(PCWSTR(dir_wide.as_ptr()));
            let next = if cur == INVALID_FILE_ATTRIBUTES {
                FILE_ATTRIBUTE_READONLY.0
            } else {
                cur | FILE_ATTRIBUTE_READONLY.0
            };
            let _ = SetFileAttributesW(PCWSTR(dir_wide.as_ptr()), FILE_FLAGS_AND_ATTRIBUTES(next));
        }

        notify_explorer_path_updated(folder_dir);
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = label;
    }

    Ok(())
}

/// RAII handle for a temporary stub copy (possibly PE-icon-patched) so callers never mutate
/// the shared `clonebox-sfx-stub.exe` and always clean up temp files on exit.
pub struct TempPatchedStub {
    effective_path: PathBuf,
    temp_path: Option<PathBuf>,
}

impl TempPatchedStub {
    pub fn prepare(stub_path: &Path, icon_data_uri: Option<&str>) -> Result<Self, String> {
        Self::prepare_in_dir(stub_path, icon_data_uri, None)
    }

    pub fn prepare_in_dir(
        stub_path: &Path,
        icon_data_uri: Option<&str>,
        staging_dir: Option<&Path>,
    ) -> Result<Self, String> {
        let Some(uri) = icon_data_uri.map(str::trim).filter(|s| !s.is_empty()) else {
            return Ok(Self {
                effective_path: stub_path.to_path_buf(),
                temp_path: None,
            });
        };

        let tmp_stub = match staging_dir.filter(|p| !p.as_os_str().is_empty()) {
            Some(dir) if fs::create_dir_all(dir).is_ok() => {
                dir.join(format!("cbx_sfx_stub_{}.exe", uuid::Uuid::new_v4()))
            }
            _ => std::env::temp_dir().join(format!("cbx_sfx_stub_{}.exe", uuid::Uuid::new_v4())),
        };
        fs::copy(stub_path, &tmp_stub).map_err(|e| {
            format!(
                "Failed to stage temporary SFX stub '{}': {}",
                tmp_stub.display(),
                e
            )
        })?;

        // Fail-safe: if PE icon resource patching fails, fall back cleanly to the default stub icon
        if patch_pe_executable_icon(&tmp_stub, uri).is_err() {
            let _ = fs::remove_file(&tmp_stub);
            return Ok(Self {
                effective_path: stub_path.to_path_buf(),
                temp_path: None,
            });
        }

        Ok(Self {
            effective_path: tmp_stub.clone(),
            temp_path: Some(tmp_stub),
        })
    }

    pub fn path(&self) -> &Path {
        &self.effective_path
    }
}

impl Drop for TempPatchedStub {
    fn drop(&mut self) {
        if let Some(ref p) = self.temp_path {
            let _ = fs::remove_file(p);
        }
    }
}

#[cfg(target_os = "windows")]
pub fn patch_pe_executable_icon(exe_path: &Path, icon_data_uri: &str) -> Result<(), String> {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;

    const LOAD_LIBRARY_AS_DATAFILE: u32 = 0x0000_0002;
    const RT_ICON: usize = 3;
    const RT_GROUP_ICON: usize = 14;
    const DEFAULT_GROUP_ID: u16 = 32512;
    const LANG_EN_US: u16 = 0x0409;

    #[derive(Clone)]
    enum ResId {
        Int(u16),
        Str(Vec<u16>),
    }

    struct EnumState {
        res_type: usize,
        items: Vec<(ResId, u16)>,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn LoadLibraryExW(lpLibFileName: *const u16, hFile: *mut c_void, dwFlags: u32) -> *mut c_void;
        fn FreeLibrary(hLibModule: *mut c_void) -> i32;
        fn EnumResourceNamesW(
            hModule: *mut c_void,
            lpType: *const u16,
            lpEnumFunc: extern "system" fn(*mut c_void, *const u16, *mut u16, isize) -> i32,
            lParam: isize,
        ) -> i32;
        fn EnumResourceLanguagesW(
            hModule: *mut c_void,
            lpType: *const u16,
            lpName: *const u16,
            lpEnumFunc: extern "system" fn(*mut c_void, *const u16, *const u16, u16, isize) -> i32,
            lParam: isize,
        ) -> i32;
        fn BeginUpdateResourceW(pFileName: *const u16, bDeleteExistingResources: i32) -> *mut c_void;
        fn UpdateResourceW(
            hUpdate: *mut c_void,
            lpType: *const u16,
            lpName: *const u16,
            wLanguage: u16,
            lpData: *const c_void,
            cb: u32,
        ) -> i32;
        fn EndUpdateResourceW(hUpdate: *mut c_void, fDiscard: i32) -> i32;
    }

    extern "system" fn on_enum_lang(
        _hmod: *mut c_void,
        _lptype: *const u16,
        lpname: *mut u16,
        wlang: u16,
        lparam: isize,
    ) -> i32 {
        let state = unsafe { &mut *(lparam as *mut (usize, ResId, Vec<(ResId, u16)>)) };
        let _ = lpname;
        state.2.push((state.1.clone(), wlang));
        1
    }

    extern "system" fn on_enum_name(
        hmod: *mut c_void,
        _lptype: *const u16,
        lpname: *mut u16,
        lparam: isize,
    ) -> i32 {
        let state = unsafe { &mut *(lparam as *mut EnumState) };
        let raw = lpname as usize;
        let id = if raw <= 0xFFFF {
            ResId::Int(raw as u16)
        } else {
            let mut len = 0usize;
            unsafe {
                while *lpname.add(len) != 0 {
                    len += 1;
                }
                let mut wide = std::slice::from_raw_parts(lpname, len).to_vec();
                wide.push(0);
                ResId::Str(wide)
            }
        };

        let mut lang_ctx = (state.res_type, id, Vec::<(ResId, u16)>::new());
        let name_ptr = match &lang_ctx.1 {
            ResId::Int(n) => (*n as usize) as *const u16,
            ResId::Str(v) => v.as_ptr(),
        };
        unsafe {
            EnumResourceLanguagesW(
                hmod,
                state.res_type as *const u16,
                name_ptr,
                std::mem::transmute(on_enum_lang as extern "system" fn(*mut c_void, *const u16, *mut u16, u16, isize) -> i32),
                (&mut lang_ctx as *mut _) as isize,
            );
        }
        state.items.extend(lang_ctx.2);
        1
    }

    let (grp_bytes, icon_payloads) = build_win32_icon_resources(icon_data_uri)?;
    let wide_path: Vec<u16> = exe_path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    // Enumerate existing RT_GROUP_ICON & RT_ICON resources + language IDs
    let mut existing_groups: Vec<(ResId, u16)> = Vec::new();
    let mut existing_icons: Vec<(ResId, u16)> = Vec::new();
    unsafe {
        let hmod = LoadLibraryExW(wide_path.as_ptr(), std::ptr::null_mut(), LOAD_LIBRARY_AS_DATAFILE);
        if !hmod.is_null() {
            let mut grp_state = EnumState {
                res_type: RT_GROUP_ICON,
                items: Vec::new(),
            };
            EnumResourceNamesW(
                hmod,
                RT_GROUP_ICON as *const u16,
                on_enum_name,
                (&mut grp_state as *mut EnumState) as isize,
            );
            existing_groups = grp_state.items;

            let mut ico_state = EnumState {
                res_type: RT_ICON,
                items: Vec::new(),
            };
            EnumResourceNamesW(
                hmod,
                RT_ICON as *const u16,
                on_enum_name,
                (&mut ico_state as *mut EnumState) as isize,
            );
            existing_icons = ico_state.items;

            FreeLibrary(hmod);
        }
    }

    let primary_group_id = existing_groups
        .iter()
        .find_map(|(id, _)| match id {
            ResId::Int(n) => Some(*n),
            ResId::Str(_) => None,
        })
        .unwrap_or(DEFAULT_GROUP_ID);

    let target_lang = existing_groups
        .first()
        .map(|(_, lang)| *lang)
        .unwrap_or(LANG_EN_US);

    unsafe {
        let hupd = BeginUpdateResourceW(wide_path.as_ptr(), 0);
        if hupd.is_null() {
            return Err("BeginUpdateResourceW failed".to_string());
        }

        let res = (|| -> Result<(), String> {
            // Remove existing icon groups & icon frames across all discovered languages
            for (id, lang) in existing_groups {
                let ptr = match &id {
                    ResId::Int(n) => (*n as usize) as *const u16,
                    ResId::Str(v) => v.as_ptr(),
                };
                if UpdateResourceW(
                    hupd,
                    RT_GROUP_ICON as *const u16,
                    ptr,
                    lang,
                    std::ptr::null(),
                    0,
                ) == 0
                {
                    return Err("Failed to remove existing RT_GROUP_ICON".to_string());
                }
            }
            for (id, lang) in existing_icons {
                let ptr = match &id {
                    ResId::Int(n) => (*n as usize) as *const u16,
                    ResId::Str(v) => v.as_ptr(),
                };
                if UpdateResourceW(hupd, RT_ICON as *const u16, ptr, lang, std::ptr::null(), 0) == 0 {
                    return Err("Failed to remove existing RT_ICON".to_string());
                }
            }

            // Write replacement RT_ICON entries (#1..=N)
            for (idx, payload) in icon_payloads.iter().enumerate() {
                let icon_id = (idx + 1) as u16;
                if UpdateResourceW(
                    hupd,
                    RT_ICON as *const u16,
                    (icon_id as usize) as *const u16,
                    target_lang,
                    payload.as_ptr() as *const c_void,
                    payload.len() as u32,
                ) == 0
                {
                    return Err(format!("UpdateResourceW failed for RT_ICON #{}", icon_id));
                }
            }

            // Write replacement RT_GROUP_ICON (#32512 or preserved primary ID)
            if UpdateResourceW(
                hupd,
                RT_GROUP_ICON as *const u16,
                (primary_group_id as usize) as *const u16,
                target_lang,
                grp_bytes.as_ptr() as *const c_void,
                grp_bytes.len() as u32,
            ) == 0
            {
                return Err("UpdateResourceW failed for RT_GROUP_ICON".to_string());
            }

            Ok(())
        })();

        if res.is_err() {
            EndUpdateResourceW(hupd, 1);
            return res;
        }
        if EndUpdateResourceW(hupd, 0) == 0 {
            return Err("EndUpdateResourceW failed".to_string());
        }
    }

    Ok(())
}

#[cfg(not(target_os = "windows"))]
pub fn patch_pe_executable_icon(_exe_path: &Path, _icon_data_uri: &str) -> Result<(), String> {
    Ok(())
}

#[cfg(target_os = "windows")]
pub fn notify_explorer_path_updated(path: &Path) {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    const SHCNE_UPDATEITEM: u32 = 0x0000_2000;
    const SHCNF_PATHW: u32 = 0x0005;
    #[link(name = "shell32")]
    extern "system" {
        fn SHChangeNotify(wEventId: u32, uFlags: u32, dwItem1: *const c_void, dwItem2: *const c_void);
    }
    let wide: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    unsafe {
        SHChangeNotify(
            SHCNE_UPDATEITEM,
            SHCNF_PATHW,
            wide.as_ptr() as *const c_void,
            std::ptr::null(),
        );
    }
}

    #[cfg(not(target_os = "windows"))]
pub fn notify_explorer_path_updated(_path: &Path) {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{AppFootprint, PackageAppSummary, PackageBlockInfo, PackageManifest};

    fn make_test_png_data_uri(r: u8, g: u8, b: u8) -> String {
        let mut rgba = Vec::with_capacity(16 * 16 * 4);
        for _ in 0..(16 * 16) {
            rgba.extend_from_slice(&[r, g, b, 255]);
        }
        let png_bytes = encode_icon_png(&rgba, 16, 16).expect("png encode");
        format!("data:image/png;base64,{}", BASE64_STANDARD.encode(png_bytes))
    }

    fn dummy_footprint(id: &str, total_bytes: u64, icon: Option<String>) -> AppFootprint {
        AppFootprint {
            app_id: id.to_string(),
            app_name: id.to_string(),
            version: None,
            icon_base64: icon,
            install_location: None,
            runtime_size_bytes: total_bytes,
            memory_items: Vec::new(),
            cache_paths: Vec::new(),
            registry_keys: Vec::new(),
            shortcuts: Vec::new(),
            env_vars: Vec::new(),
            linked_app_ids: Vec::new(),
            total_size_bytes: total_bytes,
            relocation_items: Vec::new(),
            portability: None,
        }
    }

    #[test]
    fn select_sfx_icon_single_and_largest_app() {
        let small_icon = make_test_png_data_uri(255, 0, 0);
        let large_icon = make_test_png_data_uri(0, 128, 255);

        // Single app selects its own icon
        let single = vec![dummy_footprint("one", 10_000, Some(small_icon.clone()))];
        assert_eq!(select_sfx_icon_from_footprints(&single).as_deref(), Some(small_icon.as_str()));

        // Multi-app selects largest app's valid icon
        let multi = vec![
            dummy_footprint("small", 5_000, Some(small_icon.clone())),
            dummy_footprint("huge_no_icon", 999_999, None),
            dummy_footprint("large", 500_000, Some(large_icon.clone())),
        ];
        assert_eq!(select_sfx_icon_from_footprints(&multi).as_deref(), Some(large_icon.as_str()));
    }

    #[test]
    fn select_sfx_icon_from_manifest_uses_largest_block_sum() {
        let small_icon = make_test_png_data_uri(10, 200, 10);
        let big_icon = make_test_png_data_uri(0, 160, 255);
        let manifest = PackageManifest {
            format_version: 1,
            package_name: "Bundle".to_string(),
            created_at: "2026-12-16T00:00:00Z".to_string(),
            machine_name: "PC".to_string(),
            os_arch: "x86_64".to_string(),
            app_ids: vec!["a1".into(), "a2".into()],
            apps: vec![
                PackageAppSummary {
                    id: "a1".into(),
                    name: "Small".into(),
                    version: None,
                    icon_base64: Some(small_icon),
                    recipe_id: None,
                    linked_app_ids: vec![],
                    original_install_location: None,
                    memory_paths: vec![],
                    is_store_app: false,
                    package_family_name: None,
                    winget_hint: None,
                    store_product_id: None,
                },
                PackageAppSummary {
                    id: "a2".into(),
                    name: "Big".into(),
                    version: None,
                    icon_base64: None,
                    recipe_id: None,
                    linked_app_ids: vec![],
                    original_install_location: None,
                    memory_paths: vec![],
                    is_store_app: false,
                    package_family_name: None,
                    winget_hint: None,
                    store_product_id: None,
                },
            ],
            heavy_dirs: vec![],
            env_vars: vec![],
            dependency_order: vec![],
            runtime_snapshot: None,
            vsconfig_json: None,
            os_contracts: vec![],
            browser_profiles: vec![],
            source_machine_fingerprint: None,
        };
        let blocks = vec![
            PackageBlockInfo {
                key: "a1.runtime".into(),
                app_id: "a1".into(),
                layer: "runtime".into(),
                subkey: None,
                offset: 0,
                compressed_size: 100,
                uncompressed_size: 1_000,
                blake3: "x".into(),
                encrypted: false,
                nonce_id: None,
            },
            PackageBlockInfo {
                key: "a2.runtime".into(),
                app_id: "a2".into(),
                layer: "runtime".into(),
                subkey: None,
                offset: 100,
                compressed_size: 200,
                uncompressed_size: 50_000,
                blake3: "y".into(),
                encrypted: false,
                nonce_id: None,
            },
        ];
        let mut extra = HashMap::new();
        extra.insert("a2".to_string(), big_icon.clone());
        assert_eq!(
            select_sfx_icon_from_manifest(&manifest, &blocks, &extra).as_deref(),
            Some(big_icon.as_str())
        );
    }

    #[test]
    fn builds_valid_win32_icon_group_and_patches_pe_without_breaking_sfx_trailer() {
        let icon_uri = make_test_png_data_uri(0, 160, 255);
        let (grp, frames) = build_win32_icon_resources(&icon_uri).expect("build icon resources");
        assert_eq!(frames.len(), 6);
        assert_eq!(grp.len(), 6 + 6 * 14);
        assert!(frames[0].len() > 40);
        // First 3 frames (16, 32, 48) are 32bpp DIBs with biHeight == 2 * sz
        assert_eq!(u32::from_le_bytes(frames[0][0..4].try_into().unwrap()), 40);
        assert_eq!(i32::from_le_bytes(frames[0][8..12].try_into().unwrap()), 32);
        // 256px frame is embedded PNG
        assert!(frames[5].starts_with(b"\x89PNG\r\n\x1a\n"));

        #[cfg(target_os = "windows")]
        {
            // Clone current test runner PE binary and verify PE resource patching + trailer integrity
            let cur_exe = std::env::current_exe().expect("current_exe");
            let patched = TempPatchedStub::prepare(&cur_exe, Some(&icon_uri)).expect("TempPatchedStub");
            assert_ne!(patched.path(), cur_exe.as_path());
            let stub_len = fs::metadata(patched.path()).unwrap().len();
            let tmp_sfx = std::env::temp_dir().join(format!("cbx_test_icon_sfx_{}.exe", uuid::Uuid::new_v4()));
            {
                let mut f = File::create(&tmp_sfx).unwrap();
                copy_stub_to_writer(patched.path(), &mut f, None).unwrap();
                f.write_all(&[0u8; 64]).unwrap();
                write_sfx_trailer(&mut f, stub_len).unwrap();
            }
            let mut r = BufReader::new(File::open(&tmp_sfx).unwrap());
            let (off, trailer_off) = read_sfx_trailer(&mut r).expect("read trailer after PE icon patch");
            assert_eq!(off, stub_len);
            assert_eq!(trailer_off, stub_len + 64);
            let _ = fs::remove_file(&tmp_sfx);
        }
    }

    #[test]
    fn ico_and_desktop_ini_folder_branding_and_companion_resolution() {
        let root = std::env::temp_dir().join(format!("cbx_folder_brand_{}", uuid::Uuid::new_v4()));
        let folder = root.join("Flutter_SDK");
        fs::create_dir_all(&folder).unwrap();

        let icon_uri = make_test_png_data_uri(0, 160, 255);
        let ico_path = folder.join("package.ico");
        write_ico_file_from_data_uri(&icon_uri, &ico_path).expect("write package.ico");
        assert!(ico_path.is_file());
        let parsed_ico = ico::IconDir::read(File::open(&ico_path).unwrap()).expect("valid ico");
        assert_eq!(parsed_ico.entries().len(), 6);

        apply_folder_icon_and_desktop_ini(&folder, Some(&ico_path), Some("Flutter SDK"))
            .expect("apply folder icon");
        let desktop_ini = folder.join("desktop.ini");
        assert!(desktop_ini.is_file());
        let ini_txt = fs::read_to_string(&desktop_ini).unwrap();
        assert!(ini_txt.contains("[.ShellClassInfo]"));
        assert!(ini_txt.contains("IconResource=package.ico,0"));
        assert!(ini_txt.contains("ConfirmFileOp=0"));

        #[cfg(target_os = "windows")]
        {
            use std::os::windows::ffi::OsStrExt;
            use windows::core::PCWSTR;
            use windows::Win32::Storage::FileSystem::{
                GetFileAttributesW, FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_READONLY,
                FILE_ATTRIBUTE_SYSTEM,
            };
            let ini_w: Vec<u16> = desktop_ini.as_os_str().encode_wide().chain(Some(0)).collect();
            let dir_w: Vec<u16> = folder.as_os_str().encode_wide().chain(Some(0)).collect();
            unsafe {
                let ini_attr = GetFileAttributesW(PCWSTR(ini_w.as_ptr()));
                assert_ne!(ini_attr & FILE_ATTRIBUTE_HIDDEN.0, 0);
                assert_ne!(ini_attr & FILE_ATTRIBUTE_SYSTEM.0, 0);
                let dir_attr = GetFileAttributesW(PCWSTR(dir_w.as_ptr()));
                assert_ne!(dir_attr & FILE_ATTRIBUTE_READONLY.0, 0);
            }
        }

        // Companion .clonebox resolution for <Name>-Setup.exe
        let cbx_path = folder.join("Flutter_SDK.clonebox");
        let setup_exe = folder.join("Flutter_SDK-Setup.exe");
        fs::write(&cbx_path, b"CLONEBX1restofarchive").unwrap();
        fs::write(&setup_exe, b"MZ-stub").unwrap();
        assert_eq!(find_companion_clonebox(&setup_exe).as_deref(), Some(cbx_path.as_path()));
        assert!(!is_sfx_executable(&setup_exe));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn oversize_sfx_ceiling_check() {
        assert!(!is_oversize_sfx_bytes(3_800_000_000));
        assert!(is_oversize_sfx_bytes(3_800_000_001));
    }
}
