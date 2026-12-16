use crate::archive::format;
use crate::models::{emit_job_progress, JobProgressEvent};
use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;

pub const SFX_TRAILER_MAGIC: &[u8; 8] = b"CBXSFX01";
pub const SFX_TRAILER_SIZE: usize = 16;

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
    let start = Instant::now();
    let pkg_path = Path::new(package_path);
    if !pkg_path.is_file() {
        return Err(format!("Package file does not exist: {}", package_path));
    }
    if !stub_path.is_file() {
        return Err(format!("SFX stub binary does not exist: {}", stub_path.display()));
    }

    // Validate package header before wrapping (supports both .clonebox and already-wrapped SFX .exe without double-wrapping)
    let pkg_len = {
        let (mut check_reader, _, _) = open_package_reader(pkg_path)?;
        let _ = format::read_archive_metadata(&mut check_reader)?;
        check_reader
            .seek(SeekFrom::End(0))
            .map_err(|e| format!("Failed to measure package payload size: {}", e))?
    };

    let stub_len = fs::metadata(stub_path)
        .map_err(|e| format!("Failed to stat stub binary: {}", e))?
        .len();
    let total_bytes = stub_len.saturating_add(pkg_len);

    let out_path = PathBuf::from(output_exe_path);
    if let Some(parent) = out_path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create output directory: {}", e))?;
        }
    }

    let tmp_path = out_path.with_extension(format!("exe.tmp.{}", uuid::Uuid::new_v4()));

    let write_res = (|| -> Result<(), String> {
        let out_file = File::create(&tmp_path)
            .map_err(|e| format!("Failed to create temporary SFX output: {}", e))?;
        let mut writer = BufWriter::with_capacity(256 * 1024, out_file);
        let mut buf = vec![0u8; 256 * 1024];

        // 1. Copy stub binary
        let actual_stub_len = copy_stub_to_writer(stub_path, &mut writer, cancel_flag)?;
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
                        error: None,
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
                    error: Some(err.clone()),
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
                error: None,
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
