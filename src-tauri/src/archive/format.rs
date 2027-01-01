use crate::models::{CompressionPolicy, PackageBlockInfo};
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM};
use ring::pbkdf2;
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::VecDeque;
use std::io::{Read, Seek, SeekFrom, Write};
use std::num::NonZeroU32;
use std::sync::{Arc, Condvar, Mutex};
use zeroize::Zeroizing;

pub const MAGIC: &[u8; 8] = b"CLONEBX1";
pub const FORMAT_VERSION: u32 = 1;
pub const HEADER_SIZE: usize = 32;
pub const FLAG_ENCRYPTED: u32 = 1 << 0;
pub const SALT_LEN: usize = 16;
pub const NONCE_LEN: usize = 12;
pub const ENCRYPTION_HEADER_SIZE: usize = SALT_LEN + NONCE_LEN;
pub const PBKDF2_ITERATIONS: u32 = 100_000;

pub const CODEC_RAW: u8 = 0;
pub const CODEC_FLATE2: u8 = 1;
pub const CODEC_BROTLI: u8 = 2;
pub const CODEC_ZSTD: u8 = 3;

pub const ENTRY_MAGIC: &[u8; 4] = b"CBXE";
pub const ENTRY_TYPE_FILE: u8 = 0;
pub const ENTRY_TYPE_DIR: u8 = 1;
pub const ENTRY_TYPE_META: u8 = 2;
pub const ENTRY_TYPE_FILE_CHUNK: u8 = 3;
pub const ENTRY_TYPE_SYMLINK: u8 = 4;
pub const ROOTS_META_PATH: &str = "__cbx_roots__.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveIndex {
    pub version: u32,
    pub encrypted: bool,
    pub blocks: Vec<PackageBlockInfo>,
    #[serde(default)]
    pub next_nonce_id: Option<u64>,
    #[serde(default)]
    pub min_reader_version: Option<u32>,
}

#[derive(Debug, Clone)]
pub struct ArchiveHeader {
    pub version: u32,
    pub flags: u32,
    pub index_offset: u64,
    pub index_length: u64,
    pub salt: Option<[u8; SALT_LEN]>,
    pub base_nonce: Option<[u8; NONCE_LEN]>,
}

impl ArchiveHeader {
    pub fn is_encrypted(&self) -> bool {
        (self.flags & FLAG_ENCRYPTED) != 0
    }

    pub fn data_start_offset(&self) -> u64 {
        if self.is_encrypted() {
            (HEADER_SIZE + ENCRYPTION_HEADER_SIZE) as u64
        } else {
            HEADER_SIZE as u64
        }
    }

    pub fn to_bytes(&self) -> [u8; HEADER_SIZE] {
        let mut buf = [0u8; HEADER_SIZE];
        buf[0..8].copy_from_slice(MAGIC);
        buf[8..12].copy_from_slice(&self.version.to_le_bytes());
        buf[12..16].copy_from_slice(&self.flags.to_le_bytes());
        buf[16..24].copy_from_slice(&self.index_offset.to_le_bytes());
        buf[24..32].copy_from_slice(&self.index_length.to_le_bytes());
        buf
    }

    pub fn from_bytes(buf: &[u8; HEADER_SIZE]) -> Result<Self, String> {
        if &buf[0..8] != MAGIC {
            return Err("Invalid .clonebox archive magic header".to_string());
        }
        let version = u32::from_le_bytes(buf[8..12].try_into().unwrap());
        if version != FORMAT_VERSION {
            return Err(format!("Unsupported .clonebox format version: {}", version));
        }
        let flags = u32::from_le_bytes(buf[12..16].try_into().unwrap());
        let index_offset = u64::from_le_bytes(buf[16..24].try_into().unwrap());
        let index_length = u64::from_le_bytes(buf[24..32].try_into().unwrap());

        Ok(Self {
            version,
            flags,
            index_offset,
            index_length,
            salt: None,
            base_nonce: None,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchiveEntry {
    pub entry_type: u8,
    pub mtime_secs: u64,
    pub rel_path: String,
    pub data: Vec<u8>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlockRootMeta {
    pub id: String,
    pub tokenized_root: String,
    pub dir_id: Option<String>,
    pub app_id: Option<String>,
    pub is_single_file: bool,
}

pub fn sha256_hex(data: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data);
    hex::encode(hasher.finalize())
}

pub fn generate_salt_and_nonce() -> Result<([u8; SALT_LEN], [u8; NONCE_LEN]), String> {
    let rng = SystemRandom::new();
    let mut salt = [0u8; SALT_LEN];
    let mut base_nonce = [0u8; NONCE_LEN];
    rng.fill(&mut salt)
        .map_err(|_| "Failed to generate cryptographic salt".to_string())?;
    rng.fill(&mut base_nonce)
        .map_err(|_| "Failed to generate cryptographic nonce".to_string())?;
    Ok((salt, base_nonce))
}

pub fn derive_key(salt: &[u8; SALT_LEN], password: &str) -> Zeroizing<[u8; 32]> {
    let mut key = Zeroizing::new([0u8; 32]);
    let iterations = NonZeroU32::new(PBKDF2_ITERATIONS).expect("non-zero iterations");
    pbkdf2::derive(
        pbkdf2::PBKDF2_HMAC_SHA256,
        iterations,
        salt,
        password.as_bytes(),
        &mut *key,
    );
    key
}

pub fn compute_block_nonce(base_nonce: &[u8; NONCE_LEN], block_index: u64) -> [u8; NONCE_LEN] {
    let mut nonce = *base_nonce;
    let idx_bytes = block_index.to_le_bytes();
    for i in 0..8 {
        nonce[4 + i] ^= idx_bytes[i];
    }
    nonce
}

pub fn encrypt_block(
    key: &[u8; 32],
    base_nonce: &[u8; NONCE_LEN],
    block_index: u64,
    block_key: &str,
    plaintext: &[u8],
) -> Result<Vec<u8>, String> {
    let unbound = UnboundKey::new(&AES_256_GCM, key)
        .map_err(|_| "Failed to initialize AES-256-GCM encryption key".to_string())?;
    let less_safe = LessSafeKey::new(unbound);
    let nonce_bytes = compute_block_nonce(base_nonce, block_index);
    let nonce = Nonce::assume_unique_for_key(nonce_bytes);
    let mut in_out = plaintext.to_vec();
    less_safe
        .seal_in_place_append_tag(nonce, Aad::from(block_key.as_bytes()), &mut in_out)
        .map_err(|_| "AES-256-GCM block encryption failed".to_string())?;
    Ok(in_out)
}

pub fn decrypt_block(
    key: &[u8; 32],
    base_nonce: &[u8; NONCE_LEN],
    block_index: u64,
    block_key: &str,
    ciphertext: &[u8],
) -> Result<Vec<u8>, String> {
    let unbound = UnboundKey::new(&AES_256_GCM, key)
        .map_err(|_| "Failed to initialize AES-256-GCM decryption key".to_string())?;
    let less_safe = LessSafeKey::new(unbound);
    let nonce_bytes = compute_block_nonce(base_nonce, block_index);
    let nonce = Nonce::assume_unique_for_key(nonce_bytes);
    let mut in_out = ciphertext.to_vec();
    let plain_len = less_safe
        .open_in_place(nonce, Aad::from(block_key.as_bytes()), &mut in_out)
        .map_err(|_| {
            format!(
                "Decryption failed for block '{}': invalid password or corrupted ciphertext",
                block_key
            )
        })?
        .len();
    in_out.truncate(plain_len);
    Ok(in_out)
}

struct TrackedVecWriter<'a> {
    buf: &'a mut Vec<u8>,
    written: &'a std::sync::atomic::AtomicUsize,
}

impl<'a> Write for TrackedVecWriter<'a> {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        self.buf.extend_from_slice(data);
        self.written
            .store(self.buf.len(), std::sync::atomic::Ordering::Relaxed);
        Ok(data.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn raw_payload_block(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(1 + data.len());
    out.push(CODEC_RAW);
    out.extend_from_slice(data);
    out
}

/// Returns `true` if `rel_path` has a file extension known to already use high-entropy
/// compression/container encoding (skips zlib probe/compression overhead directly into `CODEC_RAW`).
pub fn has_incompressible_extension(rel_path: &str) -> bool {
    let ext = std::path::Path::new(rel_path)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    matches!(
        ext.as_str(),
        "pak"
            | "bdt"
            | "mp4"
            | "bik"
            | "wem"
            | "bank"
            | "zip"
            | "7z"
            | "png"
            | "ogg"
            | "webm"
            | "rar"
    )
}

fn slice_shannon_entropy(slice: &[u8]) -> (f64, u32) {
    if slice.is_empty() {
        return (0.0, 0);
    }
    let mut hist = [0u32; 256];
    for &b in slice {
        hist[b as usize] = hist[b as usize].wrapping_add(1);
    }
    let total_f = slice.len() as f64;
    let mut entropy = 0.0f64;
    let mut unique = 0u32;
    for &c in &hist {
        if c > 0 {
            unique += 1;
            let p = c as f64 / total_f;
            entropy -= p * p.log2();
        }
    }
    (entropy.clamp(0.0, 8.0), unique)
}

/// Fast 3-offset probe (start/middle/end, 16 KiB each) using zero-alloc Shannon entropy first,
/// falling back to a single SIMD Deflate probe only for borderline entropy (`6.60..7.90`).
fn is_likely_incompressible(data: &[u8]) -> bool {
    const PROBE_THRESHOLD: usize = 256 * 1024;
    const SLICE_LEN: usize = 16 * 1024;
    if data.len() < PROBE_THRESHOLD {
        return false;
    }
    let mid_start = (data.len() / 2).saturating_sub(SLICE_LEN / 2);
    let end_start = data.len().saturating_sub(SLICE_LEN);
    let slices = [
        &data[..SLICE_LEN.min(data.len())],
        &data[mid_start..(mid_start + SLICE_LEN).min(data.len())],
        &data[end_start..],
    ];

    let mut high_entropy_slices = 0usize;
    let mut low_entropy_slices = 0usize;
    let mut borderline_indices = [false; 3];
    for (idx, slice) in slices.iter().enumerate() {
        let (ent, unique) = slice_shannon_entropy(slice);
        if ent >= 7.88 && unique >= 245 {
            high_entropy_slices += 1;
        } else if ent < 6.60 {
            low_entropy_slices += 1;
        } else {
            borderline_indices[idx] = true;
        }
    }
    if high_entropy_slices >= 2 {
        return true;
    }
    if low_entropy_slices >= 2 {
        return false;
    }

    let mut incompressible_slices = high_entropy_slices;
    for (idx, slice) in slices.iter().enumerate() {
        if !borderline_indices[idx] {
            continue;
        }
        let mut slice_out = Vec::with_capacity(slice.len() + 64);
        let mut enc =
            flate2::write::DeflateEncoder::new(&mut slice_out, flate2::Compression::fast());
        if enc.write_all(slice).is_ok()
            && enc.finish().is_ok()
            && slice_out.len() >= (slice.len() * 98) / 100
        {
            incompressible_slices += 1;
            if incompressible_slices >= 2 {
                return true;
            }
        }
    }
    false
}

/// Improved 5-offset probe (0%, 25%, 50%, 75%, end — 16 KiB each) used by `smart_probe_all`.
/// Uses zero-alloc Shannon entropy first and only invokes Deflate on borderline slices.
pub fn is_likely_incompressible_smart(data: &[u8]) -> bool {
    const PROBE_THRESHOLD: usize = 256 * 1024;
    const SLICE_LEN: usize = 16 * 1024;
    if data.len() < PROBE_THRESHOLD {
        return false;
    }
    let max_start = data.len().saturating_sub(SLICE_LEN);
    let offsets = [0, max_start / 4, max_start / 2, (max_start * 3) / 4, max_start];

    let mut high_entropy_slices = 0usize;
    let mut compressible_slices = 0usize;
    let mut borderline_starts = [0usize; 5];
    let mut borderline_len = 0usize;

    for start in offsets {
        let end = (start + SLICE_LEN).min(data.len());
        let slice = &data[start..end];
        let (ent, unique) = slice_shannon_entropy(slice);
        if ent >= 7.90 && unique >= 248 {
            high_entropy_slices += 1;
        } else if ent < 6.60 {
            compressible_slices += 1;
        } else {
            borderline_starts[borderline_len] = start;
            borderline_len += 1;
        }
    }
    if high_entropy_slices >= 4 {
        return true;
    }
    if compressible_slices >= 2 {
        return false;
    }

    let mut incompressible_slices = high_entropy_slices;
    for &start in &borderline_starts[..borderline_len] {
        let end = (start + SLICE_LEN).min(data.len());
        let slice = &data[start..end];
        let mut slice_out = Vec::with_capacity(slice.len() + 64);
        let mut enc =
            flate2::write::DeflateEncoder::new(&mut slice_out, flate2::Compression::fast());
        if enc.write_all(slice).is_ok()
            && enc.finish().is_ok()
            && slice_out.len() >= (slice.len() * 97) / 100
        {
            incompressible_slices += 1;
            if incompressible_slices >= 4 {
                return true;
            }
        }
    }
    false
}

pub fn compress_payload_for_path_with_progress<F>(
    data: &[u8],
    path_hint: Option<&str>,
    level: i32,
    cancel_check: &dyn Fn() -> bool,
    on_chunk: F,
) -> Result<Vec<u8>, String>
where
    F: FnMut(usize, usize),
{
    compress_payload_with_policy_and_progress(
        data,
        path_hint,
        level,
        CompressionPolicy::FastSkip,
        None,
        cancel_check,
        &|| true,
        on_chunk,
    )
}

/// Maps CloneBox UI compression levels `1..=19` to calibrated `libzstd` settings:
/// - Fast (`1..=5`): Zstd `1..=3` (no LDM, ~300–600 MB/s per core)
/// - Balanced (`6..=12`): Zstd `5..=9` + 8 MiB window + LDM for payloads >= 512 KiB
/// - Ultra (`13..=19`): Zstd `10..=14` + Long Distance Matching + 16–32 MiB window
///   (dramatically faster than raw `btultra2` L17–19 while achieving stronger ratios
///   on apps, dev stacks, Electron bundles, and duplicate game assets).
/// All frames decompress natively with zero decoder changes (windowLog <= 25 < default max 27).
pub fn configure_zstd_encoder<'a, W: Write>(
    writer: W,
    ui_level: i32,
    raw_len: usize,
) -> Result<zstd::stream::Encoder<'a, W>, String> {
    let lvl = ui_level.clamp(1, 19);
    let (zstd_lvl, use_ldm, window_log) = match lvl {
        1 => (1, false, None),
        2..=3 => (2, false, None),
        4..=5 => (3, false, None),
        6..=7 => (5, raw_len >= 512 * 1024, Some(23u32)),
        8..=9 => (6, raw_len >= 512 * 1024, Some(23u32)),
        10..=11 => (8, raw_len >= 512 * 1024, Some(23u32)),
        12 => (9, raw_len >= 512 * 1024, Some(23u32)),
        13..=14 => (10, true, Some(24u32)),
        15..=16 => (11, true, Some(24u32)),
        17 => (12, true, Some(25u32)),
        18 => (13, true, Some(25u32)),
        _ => (14, true, Some(25u32)),
    };

    let mut encoder = zstd::stream::Encoder::new(writer, zstd_lvl)
        .map_err(|e| format!("Zstd encoder initialization failed: {}", e))?;
    let _ = encoder.set_pledged_src_size(Some(raw_len as u64));
    if use_ldm {
        let _ = encoder.long_distance_matching(true);
    }
    if let Some(wlog) = window_log {
        let _ = encoder.window_log(wlog);
    }
    Ok(encoder)
}

#[allow(clippy::too_many_arguments)]
pub fn compress_payload_with_policy_and_progress<F>(
    data: &[u8],
    path_hint: Option<&str>,
    level: i32,
    policy: CompressionPolicy,
    gpu_incompressible_hint: Option<bool>,
    cancel_check: &dyn Fn() -> bool,
    wait_if_paused: &dyn Fn() -> bool,
    mut on_chunk: F,
) -> Result<Vec<u8>, String>
where
    F: FnMut(usize, usize),
{
    const FAST_SKIP_MIN_BYTES: usize = 4 * 1024;
    const EARLY_ABORT_MIN_BYTES: usize = 4 * 1024 * 1024;
    const EARLY_ABORT_CHECK_BYTES: usize = 2 * 1024 * 1024;
    let chunk_size: usize = if data.len() >= EARLY_ABORT_MIN_BYTES {
        2 * 1024 * 1024
    } else {
        512 * 1024
    };
    let lvl = level.clamp(1, 19);

    if !wait_if_paused() || cancel_check() {
        return Err("Job cancelled by user".to_string());
    }

    let should_skip_raw = match policy {
        CompressionPolicy::FastSkip => {
            let ext_skip = path_hint
                .map(|hint| data.len() >= FAST_SKIP_MIN_BYTES && has_incompressible_extension(hint))
                .unwrap_or(false);
            ext_skip || gpu_incompressible_hint.unwrap_or_else(|| is_likely_incompressible(data))
        }
        CompressionPolicy::SmartProbeAll => {
            // No extension blacklist — only skip if GPU entropy or 5-slice probe confirms incompressible
            gpu_incompressible_hint.unwrap_or_else(|| is_likely_incompressible_smart(data))
        }
        CompressionPolicy::ForceCompressAll => false,
    };

    if should_skip_raw {
        if cancel_check() {
            return Err("Job cancelled by user".to_string());
        }
        let out = raw_payload_block(data);
        on_chunk(data.len(), out.len());
        return Ok(out);
    }

    let written = std::sync::atomic::AtomicUsize::new(1);

    // All new packing uses calibrated libzstd (CODEC_ZSTD = 3) with LDM + larger windows
    // on Balanced/Ultra tiers. Older CODEC_FLATE2 / CODEC_BROTLI archives remain 100%
    // readable via `decompress_payload`.
    let mut out = Vec::with_capacity(1 + (data.len() / 2).max(64));
    out.push(CODEC_ZSTD);
    let mut consumed = 0usize;
    {
        let tracked = TrackedVecWriter {
            buf: &mut out,
            written: &written,
        };
        let mut encoder = configure_zstd_encoder(tracked, lvl, data.len())?;
        for chunk in data.chunks(chunk_size) {
            if !wait_if_paused() || cancel_check() {
                return Err("Job cancelled by user".to_string());
            }
            encoder
                .write_all(chunk)
                .map_err(|e| format!("Zstd compression write failed: {}", e))?;
            consumed += chunk.len();
            let w = written.load(std::sync::atomic::Ordering::Relaxed);
            on_chunk(chunk.len(), w);
            if data.len() >= EARLY_ABORT_MIN_BYTES
                && consumed >= EARLY_ABORT_CHECK_BYTES
                && w > consumed.saturating_add(consumed / 100)
            {
                let raw = raw_payload_block(data);
                on_chunk(data.len().saturating_sub(consumed), raw.len());
                return Ok(raw);
            }
        }
        encoder
            .finish()
            .map_err(|e| format!("Zstd compression finish failed: {}", e))?;
    }
    if out.len() >= data.len() + 1 {
        return Ok(raw_payload_block(data));
    }
    Ok(out)
}

pub fn compress_payload_with_progress<F>(
    data: &[u8],
    level: i32,
    cancel_check: &dyn Fn() -> bool,
    on_chunk: F,
) -> Result<Vec<u8>, String>
where
    F: FnMut(usize, usize),
{
    compress_payload_with_policy_and_progress(
        data,
        None,
        level,
        CompressionPolicy::FastSkip,
        None,
        cancel_check,
        &|| true,
        on_chunk,
    )
}

pub fn compress_payload(data: &[u8], level: i32) -> Result<Vec<u8>, String> {
    compress_payload_with_progress(data, level, &|| false, |_, _| {})
}

pub fn decompress_payload(encoded: &[u8]) -> Result<Vec<u8>, String> {
    if encoded.is_empty() {
        return Err("Empty compressed block payload".to_string());
    }
    match encoded[0] {
        CODEC_RAW => Ok(encoded[1..].to_vec()),
        CODEC_FLATE2 => {
            let mut decoder = flate2::read::ZlibDecoder::new(&encoded[1..]);
            let mut out = Vec::new();
            decoder
                .read_to_end(&mut out)
                .map_err(|e| format!("Flate2 decompression failed: {}", e))?;
            Ok(out)
        }
        CODEC_BROTLI => {
            let mut decoder = brotli::Decompressor::new(&encoded[1..], 4096);
            let mut out = Vec::new();
            decoder
                .read_to_end(&mut out)
                .map_err(|e| format!("Brotli decompression failed: {}", e))?;
            Ok(out)
        }
        CODEC_ZSTD => {
            let mut decoder = zstd::stream::Decoder::new(&encoded[1..])
                .map_err(|e| format!("Zstd decoder initialization failed: {}", e))?;
            let mut out = Vec::new();
            decoder
                .read_to_end(&mut out)
                .map_err(|e| format!("Zstd decompression failed: {}", e))?;
            Ok(out)
        }
        other => Err(format!("Unknown compression codec byte: {}", other)),
    }
}

pub fn encode_entries(entries: &[ArchiveEntry]) -> Result<Vec<u8>, String> {
    let total_hint: usize = entries
        .iter()
        .map(|e| 25 + e.rel_path.len() + e.data.len())
        .sum();
    let mut out = Vec::with_capacity(total_hint);
    for entry in entries {
        let path_bytes = entry.rel_path.as_bytes();
        let path_len = u32::try_from(path_bytes.len())
            .map_err(|_| format!("Entry path too long: {}", entry.rel_path))?;
        let data_len = u64::try_from(entry.data.len())
            .map_err(|_| format!("Entry data too large: {}", entry.rel_path))?;

        out.extend_from_slice(ENTRY_MAGIC);
        out.push(entry.entry_type);
        out.extend_from_slice(&entry.mtime_secs.to_le_bytes());
        out.extend_from_slice(&path_len.to_le_bytes());
        out.extend_from_slice(path_bytes);
        out.extend_from_slice(&data_len.to_le_bytes());
        out.extend_from_slice(&entry.data);
    }
    Ok(out)
}

pub fn decode_entries(buf: &[u8]) -> Result<Vec<ArchiveEntry>, String> {
    let mut entries = Vec::new();
    let mut pos = 0usize;
    while pos < buf.len() {
        if pos + 25 > buf.len() {
            return Err("Truncated CBXE entry header".to_string());
        }
        if &buf[pos..pos + 4] != ENTRY_MAGIC {
            return Err(format!("Invalid CBXE entry magic at byte {}", pos));
        }
        let entry_type = buf[pos + 4];
        let mtime_secs = u64::from_le_bytes(buf[pos + 5..pos + 13].try_into().unwrap());
        let path_len = u32::from_le_bytes(buf[pos + 13..pos + 17].try_into().unwrap()) as usize;
        pos += 17;

        if pos.checked_add(path_len).is_none() || pos + path_len + 8 > buf.len() {
            return Err("Truncated CBXE entry path".to_string());
        }
        let rel_path = std::str::from_utf8(&buf[pos..pos + path_len])
            .map_err(|e| format!("Invalid UTF-8 path in CBXE entry: {}", e))?
            .to_string();
        pos += path_len;

        let data_len_u64 = u64::from_le_bytes(buf[pos..pos + 8].try_into().unwrap());
        pos += 8;
        let data_len = usize::try_from(data_len_u64)
            .map_err(|_| "CBXE entry data length exceeds addressable memory".to_string())?;
        if pos.checked_add(data_len).is_none() || pos + data_len > buf.len() {
            return Err(format!("Truncated CBXE entry payload for '{}'", rel_path));
        }
        let data = buf[pos..pos + data_len].to_vec();
        pos += data_len;

        entries.push(ArchiveEntry {
            entry_type,
            mtime_secs,
            rel_path,
            data,
        });
    }
    Ok(entries)
}

pub fn read_archive_metadata<R: Read + Seek>(
    reader: &mut R,
) -> Result<(ArchiveHeader, ArchiveIndex), String> {
    let total_len = reader
        .seek(SeekFrom::End(0))
        .map_err(|e| format!("Failed to determine archive size: {}", e))?;
    if total_len < HEADER_SIZE as u64 {
        return Err("File is too small to be a valid .clonebox archive".to_string());
    }
    reader
        .seek(SeekFrom::Start(0))
        .map_err(|e| format!("Failed to seek to archive header: {}", e))?;

    let mut hdr_buf = [0u8; HEADER_SIZE];
    reader
        .read_exact(&mut hdr_buf)
        .map_err(|e| format!("Failed to read archive header: {}", e))?;
    let mut header = ArchiveHeader::from_bytes(&hdr_buf)?;

    if header.is_encrypted() {
        if total_len < (HEADER_SIZE + ENCRYPTION_HEADER_SIZE) as u64 {
            return Err("Truncated encryption header in .clonebox archive".to_string());
        }
        let mut salt = [0u8; SALT_LEN];
        let mut base_nonce = [0u8; NONCE_LEN];
        reader
            .read_exact(&mut salt)
            .map_err(|e| format!("Failed to read encryption salt: {}", e))?;
        reader
            .read_exact(&mut base_nonce)
            .map_err(|e| format!("Failed to read encryption nonce: {}", e))?;
        header.salt = Some(salt);
        header.base_nonce = Some(base_nonce);
    }

    if header.index_offset < header.data_start_offset()
        || header
            .index_offset
            .checked_add(header.index_length)
            .map(|end| end > total_len)
            .unwrap_or(true)
    {
        return Err("Corrupted archive index bounds in header".to_string());
    }
    if header.index_length > 128 * 1024 * 1024 {
        return Err("Archive index exceeds 128 MB safety limit".to_string());
    }

    reader
        .seek(SeekFrom::Start(header.index_offset))
        .map_err(|e| format!("Failed to seek to archive index: {}", e))?;
    let mut idx_bytes = vec![0u8; header.index_length as usize];
    reader
        .read_exact(&mut idx_bytes)
        .map_err(|e| format!("Failed to read archive index: {}", e))?;

    let index: ArchiveIndex = serde_json::from_slice(&idx_bytes)
        .map_err(|e| format!("Failed to parse archive index.json: {}", e))?;

    Ok((header, index))
}

pub fn read_block_raw<R: Read + Seek + ?Sized>(
    reader: &mut R,
    block: &PackageBlockInfo,
) -> Result<Vec<u8>, String> {
    if block.compressed_size > 2 * 1024 * 1024 * 1024 {
        return Err(format!("Block '{}' size exceeds safety limit", block.key));
    }
    reader
        .seek(SeekFrom::Start(block.offset))
        .map_err(|e| format!("Failed to seek to block '{}': {}", block.key, e))?;
    let mut raw_bytes = vec![0u8; block.compressed_size as usize];
    reader
        .read_exact(&mut raw_bytes)
        .map_err(|e| format!("Failed to read block '{}': {}", block.key, e))?;
    Ok(raw_bytes)
}

pub fn decode_and_verify_raw_block(
    raw_bytes: Vec<u8>,
    header: &ArchiveHeader,
    block_index: usize,
    block: &PackageBlockInfo,
    key: Option<&[u8; 32]>,
    verify_hash: bool,
) -> Result<Vec<u8>, String> {
    let compressed = if header.is_encrypted() || block.encrypted {
        let k = key.ok_or_else(|| {
            format!(
                "Encrypted block '{}' requires a password to decrypt",
                block.key
            )
        })?;
        let base_nonce = header
            .base_nonce
            .as_ref()
            .ok_or_else(|| "Archive missing base nonce for encrypted block".to_string())?;
        let effective_nonce_id = block.nonce_id.unwrap_or(block_index as u64);
        decrypt_block(k, base_nonce, effective_nonce_id, &block.key, &raw_bytes)?
    } else {
        raw_bytes
    };

    let plain = decompress_payload(&compressed)?;
    if verify_hash {
        let actual = sha256_hex(&plain);
        if actual != block.blake3 {
            return Err(format!(
                "Integrity check failed for block '{}': expected {}, got {}",
                block.key, block.blake3, actual
            ));
        }
    }
    Ok(plain)
}

pub fn read_block_unchecked<R: Read + Seek>(
    reader: &mut R,
    header: &ArchiveHeader,
    block_index: usize,
    block: &PackageBlockInfo,
    key: Option<&[u8; 32]>,
) -> Result<Vec<u8>, String> {
    let raw_bytes = read_block_raw(reader, block)?;
    decode_and_verify_raw_block(raw_bytes, header, block_index, block, key, false)
}

pub fn read_block_verified<R: Read + Seek>(
    reader: &mut R,
    header: &ArchiveHeader,
    block_index: usize,
    block: &PackageBlockInfo,
    key: Option<&[u8; 32]>,
) -> Result<Vec<u8>, String> {
    let raw_bytes = read_block_raw(reader, block)?;
    decode_and_verify_raw_block(raw_bytes, header, block_index, block, key, true)
}

#[derive(Debug, Clone)]
pub struct PreparedBlock {
    pub key: String,
    pub app_id: String,
    pub layer: String,
    pub subkey: Option<String>,
    pub uncompressed_size: u64,
    pub sha256_hex: String,
    pub payload_on_disk: Vec<u8>,
    pub encrypted: bool,
    pub nonce_id: Option<u64>,
}

pub struct StreamingArchiveWriter<W: Write + Seek> {
    writer: W,
    base_offset: u64,
    encrypted: bool,
    header: ArchiveHeader,
    cursor: u64,
    index_blocks: Vec<PackageBlockInfo>,
    next_block_index: u64,
    next_nonce_id: u64,
}

impl<W: Write + Seek> StreamingArchiveWriter<W> {
    pub fn begin(
        mut writer: W,
        base_offset: u64,
        encrypted: bool,
        salt_nonce: Option<([u8; SALT_LEN], [u8; NONCE_LEN])>,
    ) -> Result<Self, String> {
        let flags = if encrypted { FLAG_ENCRYPTED } else { 0 };
        let (salt, base_nonce) = match (encrypted, salt_nonce) {
            (true, Some((s, n))) => (Some(s), Some(n)),
            (true, None) => {
                return Err("Encrypted archive writer requires salt and base nonce".to_string());
            }
            (false, _) => (None, None),
        };

        let header = ArchiveHeader {
            version: FORMAT_VERSION,
            flags,
            index_offset: 0,
            index_length: 0,
            salt,
            base_nonce,
        };

        writer
            .seek(SeekFrom::Start(base_offset))
            .map_err(|e| format!("Failed to seek archive start: {}", e))?;
        writer
            .write_all(&header.to_bytes())
            .map_err(|e| format!("Failed to write placeholder header: {}", e))?;

        if let (Some(ref s), Some(ref n)) = (header.salt, header.base_nonce) {
            writer
                .write_all(s)
                .map_err(|e| format!("Failed to write archive salt: {}", e))?;
            writer
                .write_all(n)
                .map_err(|e| format!("Failed to write archive nonce: {}", e))?;
        }

        let cursor = header.data_start_offset();
        Ok(Self {
            writer,
            base_offset,
            encrypted,
            header,
            cursor,
            index_blocks: Vec::new(),
            next_block_index: 0,
            next_nonce_id: 0,
        })
    }

    pub fn set_initial_next_nonce_id(&mut self, next_nonce_id: u64) {
        self.next_nonce_id = next_nonce_id;
    }

    pub fn next_block_index(&self) -> u64 {
        self.next_block_index
    }

    pub fn write_prepared_block(&mut self, blk: &PreparedBlock) -> Result<u64, String> {
        let compressed_size = blk.payload_on_disk.len() as u64;
        self.writer
            .write_all(&blk.payload_on_disk)
            .map_err(|e| format!("Failed to write block '{}': {}", blk.key, e))?;

        let nonce_id = if blk.encrypted || self.encrypted {
            let nid = blk.nonce_id.unwrap_or(self.next_block_index);
            if nid >= self.next_nonce_id {
                self.next_nonce_id = nid + 1;
            }
            Some(nid)
        } else {
            blk.nonce_id
        };

        self.index_blocks.push(PackageBlockInfo {
            key: blk.key.clone(),
            app_id: blk.app_id.clone(),
            layer: blk.layer.clone(),
            subkey: blk.subkey.clone(),
            offset: self.cursor,
            compressed_size,
            uncompressed_size: blk.uncompressed_size,
            blake3: blk.sha256_hex.clone(),
            encrypted: blk.encrypted,
            nonce_id,
        });
        self.cursor = self
            .cursor
            .checked_add(compressed_size)
            .ok_or_else(|| "Archive size overflow".to_string())?;
        self.next_block_index += 1;
        Ok(compressed_size)
    }

    pub fn finish(mut self) -> Result<(W, ArchiveIndex), String> {
        let next_nonce = if self.encrypted {
            Some(self.next_nonce_id.max(self.index_blocks.len() as u64))
        } else {
            None
        };
        let index = ArchiveIndex {
            version: FORMAT_VERSION,
            encrypted: self.encrypted,
            blocks: self.index_blocks,
            next_nonce_id: next_nonce,
            min_reader_version: Some(FORMAT_VERSION),
        };
        let idx_bytes = serde_json::to_vec(&index)
            .map_err(|e| format!("Failed to serialize archive index: {}", e))?;

        self.header.index_offset = self.cursor;
        self.header.index_length = idx_bytes.len() as u64;
        let archive_end = self
            .base_offset
            .checked_add(self.header.index_offset)
            .and_then(|v| v.checked_add(self.header.index_length))
            .ok_or_else(|| "Archive end offset overflow".to_string())?;

        self.writer
            .write_all(&idx_bytes)
            .map_err(|e| format!("Failed to write archive index: {}", e))?;
        self.writer
            .seek(SeekFrom::Start(self.base_offset))
            .map_err(|e| format!("Failed to seek header for finalization: {}", e))?;
        self.writer
            .write_all(&self.header.to_bytes())
            .map_err(|e| format!("Failed to write finalized archive header: {}", e))?;
        self.writer
            .seek(SeekFrom::Start(archive_end))
            .map_err(|e| format!("Failed to seek archive end: {}", e))?;
        self.writer
            .flush()
            .map_err(|e| format!("Failed to flush archive writer: {}", e))?;

        Ok((self.writer, index))
    }
}

pub fn write_archive<W: Write + Seek>(
    writer: &mut W,
    encrypted: bool,
    salt_nonce: Option<([u8; SALT_LEN], [u8; NONCE_LEN])>,
    blocks: &[PreparedBlock],
) -> Result<ArchiveIndex, String> {
    write_archive_at_offset(writer, 0, encrypted, salt_nonce, blocks)
}

/// Write an archive beginning at `base_offset` inside `writer`.
/// All stored block offsets and `index_offset` are recorded relative to `base_offset`
/// so slice readers (e.g. SFX executables) can open the payload transparently.
/// On success, seeks `writer` to the byte immediately following the archive index.
pub fn write_archive_at_offset<W: Write + Seek>(
    writer: &mut W,
    base_offset: u64,
    encrypted: bool,
    salt_nonce: Option<([u8; SALT_LEN], [u8; NONCE_LEN])>,
    blocks: &[PreparedBlock],
) -> Result<ArchiveIndex, String> {
    let flags = if encrypted { FLAG_ENCRYPTED } else { 0 };
    let (salt, base_nonce) = match (encrypted, salt_nonce) {
        (true, Some((s, n))) => (Some(s), Some(n)),
        (true, None) => {
            return Err("Encrypted archive writer requires salt and base nonce".to_string());
        }
        (false, _) => (None, None),
    };

    let mut header = ArchiveHeader {
        version: FORMAT_VERSION,
        flags,
        index_offset: 0,
        index_length: 0,
        salt,
        base_nonce,
    };

    writer
        .seek(SeekFrom::Start(base_offset))
        .map_err(|e| format!("Failed to seek archive start: {}", e))?;
    writer
        .write_all(&header.to_bytes())
        .map_err(|e| format!("Failed to write placeholder header: {}", e))?;

    if let (Some(ref s), Some(ref n)) = (header.salt, header.base_nonce) {
        writer
            .write_all(s)
            .map_err(|e| format!("Failed to write archive salt: {}", e))?;
        writer
            .write_all(n)
            .map_err(|e| format!("Failed to write archive nonce: {}", e))?;
    }

    let mut cursor = header.data_start_offset();
    let mut index_blocks = Vec::with_capacity(blocks.len());

    let mut next_nonce = 0u64;
    for (idx, blk) in blocks.iter().enumerate() {
        let compressed_size = blk.payload_on_disk.len() as u64;
        writer
            .write_all(&blk.payload_on_disk)
            .map_err(|e| format!("Failed to write block '{}': {}", blk.key, e))?;

        let nonce_id = if blk.encrypted || encrypted {
            let nid = blk.nonce_id.unwrap_or(idx as u64);
            if nid >= next_nonce {
                next_nonce = nid + 1;
            }
            Some(nid)
        } else {
            blk.nonce_id
        };

        index_blocks.push(PackageBlockInfo {
            key: blk.key.clone(),
            app_id: blk.app_id.clone(),
            layer: blk.layer.clone(),
            subkey: blk.subkey.clone(),
            offset: cursor,
            compressed_size,
            uncompressed_size: blk.uncompressed_size,
            blake3: blk.sha256_hex.clone(),
            encrypted: blk.encrypted,
            nonce_id,
        });
        cursor = cursor
            .checked_add(compressed_size)
            .ok_or_else(|| "Archive size overflow".to_string())?;
    }

    let index = ArchiveIndex {
        version: FORMAT_VERSION,
        encrypted,
        blocks: index_blocks,
        next_nonce_id: if encrypted { Some(next_nonce) } else { None },
        min_reader_version: Some(FORMAT_VERSION),
    };
    let idx_bytes = serde_json::to_vec(&index)
        .map_err(|e| format!("Failed to serialize archive index: {}", e))?;

    header.index_offset = cursor;
    header.index_length = idx_bytes.len() as u64;
    let archive_end = base_offset
        .checked_add(header.index_offset)
        .and_then(|v| v.checked_add(header.index_length))
        .ok_or_else(|| "Archive end offset overflow".to_string())?;

    writer
        .write_all(&idx_bytes)
        .map_err(|e| format!("Failed to write archive index: {}", e))?;
    writer
        .seek(SeekFrom::Start(base_offset))
        .map_err(|e| format!("Failed to seek header for finalization: {}", e))?;
    writer
        .write_all(&header.to_bytes())
        .map_err(|e| format!("Failed to write finalized archive header: {}", e))?;
    writer
        .seek(SeekFrom::Start(archive_end))
        .map_err(|e| format!("Failed to seek archive end: {}", e))?;
    writer
        .flush()
        .map_err(|e| format!("Failed to flush archive writer: {}", e))?;

    Ok(index)
}

/// Computes the worker thread count based on hardware logical cores and Turbo CPU mode.
pub fn resolve_parallel_workers(turbo_mode: bool) -> usize {
    let cores = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);
    if turbo_mode {
        cores.clamp(1, 32)
    } else {
        (cores / 2).max(1)
    }
}

struct BudgetState {
    in_flight_bytes: u64,
    in_flight_count: usize,
    aborted: bool,
}

/// Bounded in-flight RAM controller with fast wakeup on abort/cancellation.
pub struct ParallelByteBudget {
    max_bytes: u64,
    max_slots: usize,
    state: Mutex<BudgetState>,
    cv: Condvar,
}

/// RAII permit releasing its reserved byte/slot quota back to [`ParallelByteBudget`].
pub struct ParallelBudgetPermit {
    budget: Arc<ParallelByteBudget>,
    bytes: u64,
}

impl Drop for ParallelBudgetPermit {
    fn drop(&mut self) {
        self.budget.release(self.bytes);
    }
}

impl ParallelByteBudget {
    /// Creates a new in-flight memory budget scaled to CPU concurrency.
    pub fn new(worker_count: usize) -> Arc<Self> {
        let max_bytes = ((worker_count as u64) * 32 * 1024 * 1024)
            .clamp(192 * 1024 * 1024, 768 * 1024 * 1024);
        let max_slots = (worker_count.saturating_mul(2).max(4)).min(48);
        Arc::new(Self {
            max_bytes,
            max_slots,
            state: Mutex::new(BudgetState {
                in_flight_bytes: 0,
                in_flight_count: 0,
                aborted: false,
            }),
            cv: Condvar::new(),
        })
    }

    /// Acquires capacity for an item of `bytes`; allows at least 1 large block at a time to avoid deadlock.
    pub fn acquire(self: &Arc<Self>, bytes: u64) -> Option<ParallelBudgetPermit> {
        let mut st = self.state.lock().unwrap_or_else(|p| p.into_inner());
        loop {
            if st.aborted {
                return None;
            }
            let fits_slots = st.in_flight_count < self.max_slots;
            let fits_bytes = st.in_flight_bytes.saturating_add(bytes) <= self.max_bytes;
            if st.in_flight_count == 0 || (fits_slots && fits_bytes) {
                st.in_flight_bytes = st.in_flight_bytes.saturating_add(bytes);
                st.in_flight_count += 1;
                return Some(ParallelBudgetPermit {
                    budget: Arc::clone(self),
                    bytes,
                });
            }
            st = self.cv.wait(st).unwrap_or_else(|p| p.into_inner());
        }
    }

    /// Signals abort and wakes all blocked acquirers immediately.
    pub fn abort(&self) {
        let mut st = self.state.lock().unwrap_or_else(|p| p.into_inner());
        st.aborted = true;
        self.cv.notify_all();
    }

    fn release(&self, bytes: u64) {
        let mut st = self.state.lock().unwrap_or_else(|p| p.into_inner());
        st.in_flight_bytes = st.in_flight_bytes.saturating_sub(bytes);
        st.in_flight_count = st.in_flight_count.saturating_sub(1);
        self.cv.notify_all();
    }
}

struct QueueInner<T> {
    items: VecDeque<T>,
    closed: bool,
    aborted: bool,
}

/// Multi-producer, multi-consumer thread-safe queue built purely on `std::sync`.
pub struct ParallelWorkQueue<T> {
    inner: Mutex<QueueInner<T>>,
    cv: Condvar,
}

impl<T> ParallelWorkQueue<T> {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            inner: Mutex::new(QueueInner {
                items: VecDeque::new(),
                closed: false,
                aborted: false,
            }),
            cv: Condvar::new(),
        })
    }

    pub fn push(&self, item: T) -> bool {
        let mut g = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        if g.closed || g.aborted {
            return false;
        }
        g.items.push_back(item);
        self.cv.notify_one();
        true
    }

    pub fn pop(&self) -> Option<T> {
        let mut g = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        loop {
            if g.aborted {
                return None;
            }
            if let Some(item) = g.items.pop_front() {
                return Some(item);
            }
            if g.closed {
                return None;
            }
            g = self.cv.wait(g).unwrap_or_else(|p| p.into_inner());
        }
    }

    pub fn close(&self) {
        let mut g = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        g.closed = true;
        self.cv.notify_all();
    }

    pub fn abort(&self) {
        let mut g = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        g.aborted = true;
        g.closed = true;
        g.items.clear();
        self.cv.notify_all();
    }
}

/// 10-second exponential moving average (EMA) speed estimator for smooth ETA reporting.
pub struct EmaSpeedEstimator {
    tau_secs: f64,
    last_elapsed_secs: f64,
    last_bytes: u64,
    ema_bps: f64,
}

impl EmaSpeedEstimator {
    pub fn new(tau_secs: f64) -> Self {
        Self {
            tau_secs: tau_secs.max(0.5),
            last_elapsed_secs: 0.0,
            last_bytes: 0,
            ema_bps: 0.0,
        }
    }

    /// Updates the EMA throughput (bytes/sec) at `elapsed_secs` with cumulative `total_bytes`.
    pub fn sample(&mut self, elapsed_secs: f64, total_bytes: u64) -> f64 {
        let elapsed = elapsed_secs.max(0.001);
        let dt = elapsed - self.last_elapsed_secs;
        if dt >= 0.2 {
            let delta_bytes = total_bytes.saturating_sub(self.last_bytes);
            let inst_bps = (delta_bytes as f64) / dt;
            if self.ema_bps <= 0.0 {
                self.ema_bps = inst_bps;
            } else {
                let alpha = 1.0 - (-dt / self.tau_secs).exp();
                self.ema_bps += alpha * (inst_bps - self.ema_bps);
            }
            self.last_elapsed_secs = elapsed;
            self.last_bytes = total_bytes;
        }
        if self.ema_bps > 0.0 {
            self.ema_bps
        } else {
            (total_bytes as f64) / elapsed
        }
    }
}

pub const SPARSE_BLOCK_ALIGN: u64 = 65_536;

/// Computes a 64 KiB-aligned range strictly inside `[offset, offset + length)`.
/// Aligns start UP and end DOWN so adjacent blocks or headers are never touched.
pub fn align_sparse_hole_inner(offset: u64, length: u64) -> Option<(u64, u64)> {
    let end = offset.checked_add(length)?;
    let rem = offset % SPARSE_BLOCK_ALIGN;
    let aligned_start = if rem == 0 {
        offset
    } else {
        offset.checked_add(SPARSE_BLOCK_ALIGN - rem)?
    };
    let aligned_end = (end / SPARSE_BLOCK_ALIGN) * SPARSE_BLOCK_ALIGN;
    if aligned_end > aligned_start {
        Some((aligned_start, aligned_end - aligned_start))
    } else {
        None
    }
}

#[cfg(target_os = "windows")]
fn volume_root_for_path(path: &std::path::Path) -> String {
    let abs = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let s = abs.to_string_lossy();
    let stripped = s.strip_prefix(r"\\?\").unwrap_or(&s);
    if let Some(unc) = stripped.strip_prefix(r"UNC\") {
        let mut parts = unc.split('\\');
        if let (Some(server), Some(share)) = (parts.next(), parts.next()) {
            return format!(r"\\{}\{}\", server, share);
        }
    }
    let bytes = stripped.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return format!("{}\\", &stripped[..2]);
    }
    stripped.to_string()
}

/// Checks whether the filesystem volume hosting `path` supports sparse files (NTFS/ReFS).
pub fn check_volume_supports_sparse(path: &std::path::Path) -> (bool, Option<String>) {
    #[cfg(target_os = "windows")]
    {
        const FILE_SUPPORTS_SPARSE_FILES: u32 = 0x0000_0040;
        #[link(name = "kernel32")]
        extern "system" {
            fn GetVolumeInformationW(
                lpRootPathName: *const u16,
                lpVolumeNameBuffer: *mut u16,
                nVolumeNameSize: u32,
                lpVolumeSerialNumber: *mut u32,
                lpMaximumComponentLength: *mut u32,
                lpFileSystemFlags: *mut u32,
                lpFileSystemNameBuffer: *mut u16,
                nFileSystemNameSize: u32,
            ) -> i32;
        }

        let root = volume_root_for_path(path);
        let root_w: Vec<u16> = root.encode_utf16().chain(std::iter::once(0)).collect();
        let mut fs_flags: u32 = 0;
        let mut fs_name_buf = [0u16; 64];

        let ok = unsafe {
            GetVolumeInformationW(
                root_w.as_ptr(),
                std::ptr::null_mut(),
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &mut fs_flags,
                fs_name_buf.as_mut_ptr(),
                fs_name_buf.len() as u32,
            )
        };
        if ok == 0 {
            let err = std::io::Error::last_os_error();
            return (
                false,
                Some(format!(
                    "Could not inspect filesystem for '{}': {}",
                    root, err
                )),
            );
        }
        let fs_len = fs_name_buf
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(fs_name_buf.len());
        let fs_name = String::from_utf16_lossy(&fs_name_buf[..fs_len]);
        if (fs_flags & FILE_SUPPORTS_SPARSE_FILES) != 0 {
            (true, None)
        } else {
            (
                false,
                Some(format!(
                    "Volume {} ({}) does not support sparse file reclamation (requires NTFS/ReFS)",
                    root, fs_name
                )),
            )
        }
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = path;
        (
            false,
            Some("Sparse reclaim is only supported on Windows NTFS/ReFS".to_string()),
        )
    }
}

/// Marks an open writable file as NTFS/ReFS sparse via `FSCTL_SET_SPARSE`.
pub fn set_file_sparse(file: &std::fs::File) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::io::AsRawHandle;
        const FSCTL_SET_SPARSE: u32 = 0x0009_00C4;
        #[link(name = "kernel32")]
        extern "system" {
            fn DeviceIoControl(
                hDevice: *mut std::ffi::c_void,
                dwIoControlCode: u32,
                lpInBuffer: *const std::ffi::c_void,
                nInBufferSize: u32,
                lpOutBuffer: *mut std::ffi::c_void,
                nOutBufferSize: u32,
                lpBytesReturned: *mut u32,
                lpOverlapped: *mut std::ffi::c_void,
            ) -> i32;
        }

        let mut bytes_returned: u32 = 0;
        let ok = unsafe {
            DeviceIoControl(
                file.as_raw_handle(),
                FSCTL_SET_SPARSE,
                std::ptr::null(),
                0,
                std::ptr::null_mut(),
                0,
                &mut bytes_returned,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 {
            return Err(format!(
                "FSCTL_SET_SPARSE failed: {}",
                std::io::Error::last_os_error()
            ));
        }
        Ok(())
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = file;
        Err("Sparse reclaim is only supported on Windows NTFS/ReFS".to_string())
    }
}

/// Deallocates a 64 KiB-aligned sparse hole strictly inside `[offset, offset + length)`
/// using `FSCTL_SET_ZERO_DATA`. Returns the number of reclaimed bytes.
pub fn punch_sparse_hole(file: &std::fs::File, offset: u64, length: u64) -> Result<u64, String> {
    let Some((aligned_start, aligned_len)) = align_sparse_hole_inner(offset, length) else {
        return Ok(0);
    };

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::io::AsRawHandle;
        const FSCTL_SET_ZERO_DATA: u32 = 0x0009_80C8;
        #[repr(C)]
        struct FileZeroDataInformation {
            file_offset: i64,
            beyond_final_zero: i64,
        }
        #[link(name = "kernel32")]
        extern "system" {
            fn DeviceIoControl(
                hDevice: *mut std::ffi::c_void,
                dwIoControlCode: u32,
                lpInBuffer: *const std::ffi::c_void,
                nInBufferSize: u32,
                lpOutBuffer: *mut std::ffi::c_void,
                nOutBufferSize: u32,
                lpBytesReturned: *mut u32,
                lpOverlapped: *mut std::ffi::c_void,
            ) -> i32;
        }

        let beyond_end = aligned_start
            .checked_add(aligned_len)
            .ok_or_else(|| "Sparse hole range overflow".to_string())?;
        let info = FileZeroDataInformation {
            file_offset: aligned_start as i64,
            beyond_final_zero: beyond_end as i64,
        };
        let mut bytes_returned: u32 = 0;
        let ok = unsafe {
            DeviceIoControl(
                file.as_raw_handle(),
                FSCTL_SET_ZERO_DATA,
                &info as *const FileZeroDataInformation as *const std::ffi::c_void,
                std::mem::size_of::<FileZeroDataInformation>() as u32,
                std::ptr::null_mut(),
                0,
                &mut bytes_returned,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 {
            return Err(format!(
                "FSCTL_SET_ZERO_DATA failed for [{}..{}): {}",
                aligned_start,
                beyond_end,
                std::io::Error::last_os_error()
            ));
        }
        Ok(aligned_len)
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = file;
        Ok(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn header_roundtrip_and_magic_validation() {
        let hdr = ArchiveHeader {
            version: FORMAT_VERSION,
            flags: FLAG_ENCRYPTED,
            index_offset: 123456,
            index_length: 789,
            salt: None,
            base_nonce: None,
        };
        let bytes = hdr.to_bytes();
        assert_eq!(&bytes[0..8], b"CLONEBX1");
        let parsed = ArchiveHeader::from_bytes(&bytes).expect("valid header");
        assert!(parsed.is_encrypted());
        assert_eq!(parsed.index_offset, 123456);
        assert_eq!(parsed.index_length, 789);

        let mut bad = bytes;
        bad[0] = b'X';
        assert!(ArchiveHeader::from_bytes(&bad).is_err());
    }

    #[test]
    fn flate2_and_brotli_roundtrip() {
        let sample = b"CloneBox test payload repeated! ".repeat(200);

        // New primary codec: Zstd (CODEC_ZSTD = 3)
        let c_zstd_6 = compress_payload(&sample, 6).expect("zstd L6 compress");
        assert_eq!(c_zstd_6[0], CODEC_ZSTD);
        assert_eq!(decompress_payload(&c_zstd_6).expect("zstd L6 decompress"), sample);

        let c_zstd_15 = compress_payload(&sample, 15).expect("zstd L15 compress");
        assert_eq!(c_zstd_15[0], CODEC_ZSTD);
        assert_eq!(decompress_payload(&c_zstd_15).expect("zstd L15 decompress"), sample);

        // Backward compatibility: legacy CODEC_FLATE2 (via SIMD zlib-rs) & CODEC_BROTLI decode
        let mut legacy_flate = vec![CODEC_FLATE2];
        {
            let mut enc = flate2::write::ZlibEncoder::new(&mut legacy_flate, flate2::Compression::default());
            enc.write_all(&sample).unwrap();
            enc.finish().unwrap();
        }
        assert_eq!(decompress_payload(&legacy_flate).expect("legacy flate2 decode"), sample);

        let mut legacy_brotli = vec![CODEC_BROTLI];
        {
            let mut enc = brotli::CompressorWriter::new(&mut legacy_brotli, 4096, 4, 20);
            enc.write_all(&sample).unwrap();
            enc.flush().unwrap();
        }
        assert_eq!(decompress_payload(&legacy_brotli).expect("legacy brotli decode"), sample);

        // High-entropy random-like buffer must fast-skip into CODEC_RAW without expanding
        let mut rng_buf = Vec::with_capacity(300 * 1024);
        let mut state: u64 = 0xDEAD_BEEF_CAFE_BABE;
        for _ in 0..(300 * 1024) {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            rng_buf.push((state >> 32) as u8);
        }
        let c_raw = compress_payload(&rng_buf, 17).expect("incompressible raw fast-path");
        assert_eq!(c_raw[0], CODEC_RAW);
        assert_eq!(decompress_payload(&c_raw).expect("raw decompress"), rng_buf);
    }

    #[test]
    fn cbxe_entry_codec_unicode_roundtrip() {
        let entries = vec![
            ArchiveEntry {
                entry_type: ENTRY_TYPE_DIR,
                mtime_secs: 1700000000,
                rel_path: "مجلد/sub_dir".to_string(),
                data: Vec::new(),
            },
            ArchiveEntry {
                entry_type: ENTRY_TYPE_FILE,
                mtime_secs: 1700000123,
                rel_path: "مجلد/sub_dir/ملف_تجريبي_🚀.json".to_string(),
                data: r#"{"hello":"مرحبا"}"#.as_bytes().to_vec(),
            },
        ];
        let encoded = encode_entries(&entries).expect("encode cbxe");
        let decoded = decode_entries(&encoded).expect("decode cbxe");
        assert_eq!(decoded, entries);
    }

    #[test]
    fn encrypted_archive_write_read_and_wrong_password() {
        let (salt, base_nonce) = generate_salt_and_nonce().expect("rng");
        let key = derive_key(&salt, "SecretPass#2026");
        let plain = b"Sensitive application configuration payload";
        let compressed = compress_payload(plain, 12).expect("compress");
        let cipher = encrypt_block(&key, &base_nonce, 0, "app.memory.settings", &compressed)
            .expect("encrypt");

        let prepared = vec![PreparedBlock {
            key: "app.memory.settings".to_string(),
            app_id: "app".to_string(),
            layer: "memory".to_string(),
            subkey: Some("settings".to_string()),
            uncompressed_size: plain.len() as u64,
            sha256_hex: sha256_hex(plain),
            payload_on_disk: cipher,
            encrypted: true,
            nonce_id: Some(0),
        }];

        let mut cursor = Cursor::new(Vec::new());
        let idx = write_archive(&mut cursor, true, Some((salt, base_nonce)), &prepared)
            .expect("write archive");
        assert_eq!(idx.blocks.len(), 1);

        let (hdr, read_idx) = read_archive_metadata(&mut cursor).expect("read metadata");
        assert!(hdr.is_encrypted());
        assert_eq!(read_idx.blocks.len(), 1);

        let read_plain =
            read_block_verified(&mut cursor, &hdr, 0, &read_idx.blocks[0], Some(&*key))
                .expect("decrypt & verify");
        assert_eq!(read_plain, plain);

        let wrong_key = derive_key(&salt, "WrongPassword");
        let wrong_res =
            read_block_verified(&mut cursor, &hdr, 0, &read_idx.blocks[0], Some(&*wrong_key));
        assert!(wrong_res.is_err());
    }

    #[test]
    fn chunked_compression_reports_progress_and_supports_cancellation() {
        let payload = vec![b'A'; 1_200_000];
        let mut chunks_seen = 0usize;
        let mut total_chunk_bytes = 0usize;
        let compressed = compress_payload_with_progress(
            &payload,
            6,
            &|| false,
            |chunk_bytes, _compressed_so_far| {
                chunks_seen += 1;
                total_chunk_bytes += chunk_bytes;
            },
        )
        .expect("chunked flate2 compress");
        assert!(chunks_seen >= 3);
        assert_eq!(total_chunk_bytes, payload.len());
        assert_eq!(decompress_payload(&compressed).expect("decompress"), payload);

        let mut brotli_chunks = 0usize;
        let br = compress_payload_with_progress(&payload, 12, &|| false, |_, _| {
            brotli_chunks += 1;
        })
        .expect("chunked brotli compress");
        assert!(brotli_chunks >= 3);
        assert_eq!(decompress_payload(&br).expect("decompress brotli"), payload);

        let calls = std::sync::atomic::AtomicUsize::new(0);
        let cancelled = compress_payload_with_progress(
            &payload,
            6,
            &|| calls.fetch_add(1, std::sync::atomic::Ordering::Relaxed) >= 1,
            |_, _| {},
        );
        assert!(cancelled.is_err());
    }

    #[test]
    fn write_archive_at_offset_uses_relative_offsets_and_positions_at_end() {
        let plain = b"SFX offset payload bytes";
        let compressed = compress_payload(plain, 6).expect("compress");
        let prepared = vec![PreparedBlock {
            key: "app.runtime".to_string(),
            app_id: "app".to_string(),
            layer: "runtime".to_string(),
            subkey: None,
            uncompressed_size: plain.len() as u64,
            sha256_hex: sha256_hex(plain),
            payload_on_disk: compressed,
            encrypted: false,
            nonce_id: None,
        }];

        let prefix = b"FAKE_STUB_EXE_BINARY_PREFIX_1234";
        let base_offset = prefix.len() as u64;
        let mut buf = Cursor::new(prefix.to_vec());
        let idx = write_archive_at_offset(&mut buf, base_offset, false, None, &prepared)
            .expect("write at offset");
        let end_pos = buf.position();
        assert_eq!(end_pos, buf.get_ref().len() as u64);
        assert_eq!(idx.blocks[0].offset, HEADER_SIZE as u64);
    }

    #[test]
    fn incompressible_three_offset_probe_and_extension_fast_skip() {
        assert!(has_incompressible_extension("Content/Paks/game.PAK"));
        assert!(has_incompressible_extension("movies/intro.bik"));
        assert!(has_incompressible_extension("sound/voice.wem"));
        assert!(!has_incompressible_extension("config/settings.ini"));

        // Repeatable payload > 4 KiB with .pak hint skips directly to CODEC_RAW
        let repeated = vec![b'Z'; 16 * 1024];
        let fast = compress_payload_for_path_with_progress(
            &repeated,
            Some("Content/Paks/chunk0.pak"),
            17,
            &|| false,
            |_, _| {},
        )
        .expect("fast-skip raw");
        assert_eq!(fast[0], CODEC_RAW);
        assert_eq!(decompress_payload(&fast).expect("decompress"), repeated);

        // Compressible 64 KiB header followed by 256 KiB pseudo-random middle+tail -> caught by 3-offset probe
        let mut mixed = vec![0u8; 320 * 1024];
        let mut state: u64 = 0xDEAD_BEEF_CAFE_BABEu64;
        for b in mixed.iter_mut().skip(64 * 1024) {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            *b = (state >> 32) as u8;
        }
        assert!(is_likely_incompressible(&mixed));
    }

    #[test]
    fn encrypted_archive_preserves_custom_nonce_id_and_next_nonce_id() {
        let (salt, base_nonce) = generate_salt_and_nonce().expect("rng");
        let key = derive_key(&salt, "EditKey#1");
        let plain = b"custom nonce payload";
        let compressed = compress_payload(plain, 6).expect("compress");
        let nonce_id = 42u64;
        let cipher = encrypt_block(&key, &base_nonce, nonce_id, "app.runtime", &compressed)
            .expect("encrypt");

        let prepared = vec![PreparedBlock {
            key: "app.runtime".to_string(),
            app_id: "app".to_string(),
            layer: "runtime".to_string(),
            subkey: None,
            uncompressed_size: plain.len() as u64,
            sha256_hex: sha256_hex(plain),
            payload_on_disk: cipher,
            encrypted: true,
            nonce_id: Some(nonce_id),
        }];

        let mut cursor = Cursor::new(Vec::new());
        let idx = write_archive(&mut cursor, true, Some((salt, base_nonce)), &prepared)
            .expect("write archive");
        assert_eq!(idx.blocks[0].nonce_id, Some(42));
        assert_eq!(idx.next_nonce_id, Some(43));

        let (hdr, read_idx) = read_archive_metadata(&mut cursor).expect("read metadata");
        let read_plain =
            read_block_verified(&mut cursor, &hdr, 0, &read_idx.blocks[0], Some(&*key))
                .expect("decrypt with nonce_id");
        assert_eq!(read_plain, plain);
    }

    #[test]
    fn sparse_hole_inner_alignment_never_crosses_block_boundaries() {
        // Too small to contain a full 64 KiB aligned interior chunk
        assert_eq!(align_sparse_hole_inner(0, 65_535), None);
        assert_eq!(align_sparse_hole_inner(100, 100_000), None);
        // Starts at 100, ends at 140_000 -> inner [65536, 131072) = len 65536
        let (s, l) = align_sparse_hole_inner(100, 139_900).expect("aligned range");
        assert_eq!(s, 65_536);
        assert_eq!(l, 65_536);
        assert!(s >= 100);
        assert!(s + l <= 140_000);
        assert_eq!(s % SPARSE_BLOCK_ALIGN, 0);
        assert_eq!(l % SPARSE_BLOCK_ALIGN, 0);
        // Exactly aligned 128 KiB block
        assert_eq!(
            align_sparse_hole_inner(65_536 * 3, 65_536 * 2),
            Some((65_536 * 3, 65_536 * 2))
        );
        // Unaligned start & exact end
        assert_eq!(
            align_sparse_hole_inner(65_536 + 1, 65_536 * 2 - 1),
            Some((65_536 * 2, 65_536))
        );
        // Overflow guard
        assert_eq!(align_sparse_hole_inner(u64::MAX - 10, 100), None);
    }

    #[test]
    fn compression_policies_smart_probe_and_force_compress_all() {
        // Compressible payload disguised with a .pak extension
        let repeated_pak = vec![b'P'; 32 * 1024];

        let fast = compress_payload_with_policy_and_progress(
            &repeated_pak,
            Some("game/data.pak"),
            6,
            CompressionPolicy::FastSkip,
            None,
            &|| false,
            &|| true,
            |_, _| {},
        )
        .expect("fast skip");
        assert_eq!(fast[0], CODEC_RAW);

        let smart = compress_payload_with_policy_and_progress(
            &repeated_pak,
            Some("game/data.pak"),
            6,
            CompressionPolicy::SmartProbeAll,
            None,
            &|| false,
            &|| true,
            |_, _| {},
        )
        .expect("smart probe");
        assert_eq!(smart[0], CODEC_ZSTD);
        assert!(smart.len() < repeated_pak.len() / 4);
        assert_eq!(decompress_payload(&smart).unwrap(), repeated_pak);

        // Truly random data under ForceCompressAll must still fall back to CODEC_RAW rather than bloat
        let mut rng = Vec::with_capacity(64 * 1024);
        let mut s: u64 = 0x1234_5678_9ABC_DEF0;
        for _ in 0..(64 * 1024) {
            s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            rng.push((s >> 32) as u8);
        }
        let forced_raw = compress_payload_with_policy_and_progress(
            &rng,
            Some("game/encrypted.pak"),
            6,
            CompressionPolicy::ForceCompressAll,
            None,
            &|| false,
            &|| true,
            |_, _| {},
        )
        .expect("force compress random");
        assert_eq!(forced_raw[0], CODEC_RAW);
        assert_eq!(decompress_payload(&forced_raw).unwrap(), rng);
    }

    #[test]
    fn zstd_ldm_ultra_beats_fast_and_roundtrips() {
        // Build a ~4 MiB buffer with two identical 768 KiB pseudo-random blocks separated
        // by a 2.5 MiB gap (> Fast L3's default 2 MiB window, well inside Ultra+LDM's 32 MiB
        // window) — simulates duplicated assets across files inside a 16 MiB CBXE solid block.
        let mut base = Vec::with_capacity(768 * 1024);
        let mut s: u64 = 0xCAFE_BABE_1234_5678;
        for i in 0..(768 * 1024) {
            s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            base.push(((s >> 33) as u8) ^ ((i & 0x0F) as u8));
        }
        let mut gap = Vec::with_capacity(2560 * 1024);
        let mut g_state: u64 = 0xDEAD_BEEF_9988_7766;
        for i in 0..(2560 * 1024) {
            g_state = g_state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            // Moderately compressible structured gap so early-abort doesn't trigger
            if (i & 3) == 0 {
                gap.push((g_state >> 33) as u8);
            } else {
                gap.push(((g_state >> 33) as u8) & 0x0F);
            }
        }
        let mut payload = Vec::with_capacity(base.len() * 2 + gap.len());
        payload.extend_from_slice(&base);
        payload.extend_from_slice(&gap);
        payload.extend_from_slice(&base);

        let fast = compress_payload_with_policy_and_progress(
            &payload,
            Some("bundle/assets.bin"),
            3,
            CompressionPolicy::ForceCompressAll,
            None,
            &|| false,
            &|| true,
            |_, _| {},
        )
        .expect("compress fast L3");
        let ultra = compress_payload_with_policy_and_progress(
            &payload,
            Some("bundle/assets.bin"),
            17,
            CompressionPolicy::ForceCompressAll,
            None,
            &|| false,
            &|| true,
            |_, _| {},
        )
        .expect("compress ultra L17 + LDM");

        assert_eq!(fast[0], CODEC_ZSTD);
        assert_eq!(ultra[0], CODEC_ZSTD);
        assert_eq!(decompress_payload(&fast).unwrap(), payload);
        assert_eq!(decompress_payload(&ultra).unwrap(), payload);
        assert!(
            ultra.len() < fast.len(),
            "Expected Zstd Ultra+LDM ({} bytes) to beat Fast L3 ({} bytes) on long-distance repeats",
            ultra.len(),
            fast.len()
        );
    }
}
