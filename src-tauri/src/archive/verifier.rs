use crate::archive::format;
use crate::archive::tokens::{detokenize_standard_only, TokenContext};
use crate::models::{
    emit_job_progress, JobProgressEvent, PackageInspection, PackageManifest, VerifyBlockResult,
    VerifyPackageResult,
};
use std::collections::HashMap;
use std::io::{Read, Seek};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;

pub fn inspect_reader<R: Read + Seek>(
    reader: &mut R,
    display_path: &str,
    file_size_bytes: u64,
    password: Option<&str>,
) -> Result<PackageInspection, String> {
    let (header, index) = format::read_archive_metadata(reader)?;
    let encrypted = header.is_encrypted();

    let manifest_entry = index
        .blocks
        .iter()
        .enumerate()
        .find(|(_, b)| b.key == "manifest.json" || b.layer == "manifest");

    if encrypted {
        let Some(pw) = password.filter(|p| !p.is_empty()) else {
            return Ok(PackageInspection {
                path: display_path.to_string(),
                file_size_bytes,
                encrypted: true,
                requires_password: true,
                manifest: None,
                blocks: index.blocks,
                oversize_sfx: false,
            });
        };

        let salt = header
            .salt
            .as_ref()
            .ok_or_else(|| "Encrypted archive missing salt".to_string())?;
        let key = format::derive_key(salt, pw);

        let manifest = if let Some((idx, blk)) = manifest_entry {
            let bytes = format::read_block_verified(reader, &header, idx, blk, Some(&*key))?;
            let mut m: PackageManifest = serde_json::from_slice(&bytes)
                .map_err(|e| format!("Failed to parse manifest.json: {}", e))?;
            detokenize_manifest_for_preview(&mut m);
            Some(m)
        } else {
            None
        };

        Ok(PackageInspection {
            path: display_path.to_string(),
            file_size_bytes,
            encrypted: true,
            requires_password: false,
            manifest,
            blocks: index.blocks,
            oversize_sfx: false,
        })
    } else {
        let manifest = if let Some((idx, blk)) = manifest_entry {
            let bytes = format::read_block_verified(reader, &header, idx, blk, None)?;
            let mut m: PackageManifest = serde_json::from_slice(&bytes)
                .map_err(|e| format!("Failed to parse manifest.json: {}", e))?;
            detokenize_manifest_for_preview(&mut m);
            Some(m)
        } else {
            None
        };

        Ok(PackageInspection {
            path: display_path.to_string(),
            file_size_bytes,
            encrypted: false,
            requires_password: false,
            manifest,
            blocks: index.blocks,
            oversize_sfx: false,
        })
    }
}

fn detokenize_manifest_for_preview(manifest: &mut PackageManifest) {
    let ctx = TokenContext::from_current_env(&[], &HashMap::new(), &HashMap::new());
    for app in &mut manifest.apps {
        if let Some(ref orig) = app.original_install_location {
            app.original_install_location = Some(detokenize_standard_only(orig, &ctx));
        }
        for mem in &mut app.memory_paths {
            mem.path = detokenize_standard_only(&mem.path, &ctx);
        }
    }
    for dir in &mut manifest.heavy_dirs {
        dir.path = detokenize_standard_only(&dir.path, &ctx);
    }
    for env in &mut manifest.env_vars {
        env.value = detokenize_standard_only(&env.value, &ctx);
    }
}

pub fn inspect_package_sync(
    path: &str,
    password: Option<&str>,
) -> Result<PackageInspection, String> {
    let (mut reader, file_size_bytes, is_sfx) =
        crate::archive::sfx::open_package_reader(Path::new(path))?;
    let mut inspection = inspect_reader(&mut reader, path, file_size_bytes, password)?;
    inspection.oversize_sfx = is_sfx && crate::archive::sfx::is_oversize_sfx_bytes(file_size_bytes);
    Ok(inspection)
}

pub fn verify_package_integrity_with_job(
    path: &str,
    password: Option<&str>,
    app: Option<&tauri::AppHandle>,
    cancel_flag: Option<&Arc<AtomicBool>>,
    job_id: &str,
) -> Result<VerifyPackageResult, String> {
    let start = Instant::now();
    let (mut reader, _file_size_bytes, _is_sfx) =
        crate::archive::sfx::open_package_reader(Path::new(path))?;
    let (header, index) = format::read_archive_metadata(&mut reader)?;

    let key = if header.is_encrypted() {
        let pw = password
            .filter(|p| !p.is_empty())
            .ok_or_else(|| "Encrypted package requires a password to verify".to_string())?;
        let salt = header
            .salt
            .as_ref()
            .ok_or_else(|| "Encrypted archive missing salt".to_string())?;
        let derived = format::derive_key(salt, pw);
        if let Some((idx, blk)) = index
            .blocks
            .iter()
            .enumerate()
            .find(|(_, b)| b.key == "manifest.json" || b.layer == "manifest")
        {
            format::read_block_unchecked(&mut reader, &header, idx, blk, Some(&*derived))
                .map_err(|_| "Decryption failed: invalid password or corrupted manifest".to_string())?;
        }
        Some(derived)
    } else {
        None
    };

    let total_bytes: u64 = index.blocks.iter().map(|b| b.uncompressed_size.max(1)).sum();
    let mut processed_bytes = 0u64;
    let mut failed_blocks = Vec::new();
    let total_blocks = index.blocks.len();

    for (idx, blk) in index.blocks.iter().enumerate() {
        if cancel_flag
            .map(|f| f.load(Ordering::SeqCst))
            .unwrap_or(false)
        {
            if let Some(handle) = app {
                emit_job_progress(
                    handle,
                    JobProgressEvent {
                        job_id: job_id.to_string(),
                        job_type: "verify".to_string(),
                        stage: "Cancelled".to_string(),
                        current_block: Some(blk.key.clone()),
                        current_item: None,
                        percent: 0.0,
                        processed_bytes,
                        compressed_bytes: None,
                        total_bytes,
                        speed_mbps: 0.0,
                        compression_ratio: None,
                        eta_seconds: None,
                        done: true,
                        cancelled: true,
                        error: Some("Verification cancelled by user".to_string()), paused: false, priority: None, allocated_workers: None, compute_backend: None, compression_policy: None, compression_level: None, package_name: None,
                    },
                );
            }
            return Err("Verification cancelled by user".to_string());
        }

        if let Some(handle) = app {
            let pct = if total_bytes > 0 {
                (processed_bytes as f64 / total_bytes as f64) * 100.0
            } else {
                (idx as f64 / total_blocks.max(1) as f64) * 100.0
            };
            let elapsed_secs = start.elapsed().as_secs_f64().max(0.001);
            let speed_mbps = (processed_bytes as f64 / (1024.0 * 1024.0)) / elapsed_secs;
            emit_job_progress(
                handle,
                JobProgressEvent {
                    job_id: job_id.to_string(),
                    job_type: "verify".to_string(),
                    stage: format!("Verifying block {}/{}", idx + 1, total_blocks),
                    current_block: Some(blk.key.clone()),
                    current_item: None,
                    percent: pct.min(99.0),
                    processed_bytes,
                    compressed_bytes: None,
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

        match format::read_block_unchecked(
            &mut reader,
            &header,
            idx,
            blk,
            key.as_deref(),
        ) {
            Ok(plain) => {
                let actual = format::sha256_hex(&plain);
                if actual != blk.blake3 {
                    failed_blocks.push(VerifyBlockResult {
                        key: blk.key.clone(),
                        expected_blake3: blk.blake3.clone(),
                        actual_blake3: Some(actual),
                        passed: false,
                        error: Some("SHA-256 checksum mismatch".to_string()),
                    });
                }
            }
            Err(err) => {
                failed_blocks.push(VerifyBlockResult {
                    key: blk.key.clone(),
                    expected_blake3: blk.blake3.clone(),
                    actual_blake3: None,
                    passed: false,
                    error: Some(err),
                });
            }
        }

        processed_bytes = processed_bytes.saturating_add(blk.uncompressed_size.max(1));
    }

    let valid = failed_blocks.is_empty();
    if let Some(handle) = app {
        let elapsed_secs = start.elapsed().as_secs_f64().max(0.001);
        let speed_mbps = (processed_bytes as f64 / (1024.0 * 1024.0)) / elapsed_secs;
        emit_job_progress(
            handle,
            JobProgressEvent {
                job_id: job_id.to_string(),
                job_type: "verify".to_string(),
                stage: if valid {
                    "Verification passed".to_string()
                } else {
                    "Verification failed".to_string()
                },
                current_block: None,
                current_item: None,
                percent: 100.0,
                processed_bytes: total_bytes,
                compressed_bytes: None,
                total_bytes,
                speed_mbps,
                compression_ratio: None,
                eta_seconds: Some(0),
                done: true,
                cancelled: false,
                error: if valid {
                    None
                } else {
                    Some(format!("{} block(s) failed integrity check", failed_blocks.len()))
                },
                paused: false,
                priority: None,
                allocated_workers: None,
                compute_backend: None,
                compression_policy: None,
                compression_level: None,
                package_name: None,
            },
        );
    }

    Ok(VerifyPackageResult {
        package_path: path.to_string(),
        valid,
        checked_blocks: total_blocks,
        failed_blocks,
        duration_ms: start.elapsed().as_millis() as u64,
    })
}

pub fn verify_package_integrity_sync(
    path: &str,
    password: Option<&str>,
    app: Option<&tauri::AppHandle>,
    cancel_flag: Option<&Arc<AtomicBool>>,
) -> Result<VerifyPackageResult, String> {
    let job_id = format!("verify-{}", uuid::Uuid::new_v4());
    verify_package_integrity_with_job(path, password, app, cancel_flag, &job_id)
}
