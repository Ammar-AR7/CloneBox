use clonebox_lib::archive::format::{
    self, BlockRootMeta, ENTRY_TYPE_DIR, ENTRY_TYPE_FILE, ENTRY_TYPE_META, ROOTS_META_PATH,
};
use clonebox_lib::archive::sfx;
use clonebox_lib::archive::tokens::{detokenize_config_bytes, detokenize_string, TokenContext};
use clonebox_lib::models::PackageManifest;
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};

struct PayloadSliceReader {
    file: File,
    start: u64,
    len: u64,
    pos: u64,
}

impl PayloadSliceReader {
    fn new(file: File, start: u64, len: u64) -> Self {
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

struct CliArgs {
    target: Option<PathBuf>,
    password: Option<String>,
    verify_only: bool,
    help: bool,
}

fn parse_args() -> Result<CliArgs, String> {
    let mut target = None;
    let mut password = None;
    let mut verify_only = false;
    let mut help = false;

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--help" || arg == "-h" {
            help = true;
        } else if arg == "--verify-only" {
            verify_only = true;
        } else if let Some(val) = arg.strip_prefix("--target=") {
            target = Some(PathBuf::from(val));
        } else if arg == "--target" {
            let val = args
                .next()
                .ok_or_else(|| "--target requires a directory path".to_string())?;
            target = Some(PathBuf::from(val));
        } else if let Some(val) = arg.strip_prefix("--password=") {
            password = Some(val.to_string());
        } else if arg == "--password" {
            let val = args
                .next()
                .ok_or_else(|| "--password requires a value".to_string())?;
            password = Some(val);
        } else {
            return Err(format!("Unknown argument: {}", arg));
        }
    }

    Ok(CliArgs {
        target,
        password,
        verify_only,
        help,
    })
}

fn sanitize_rel_path(rel: &str) -> Result<PathBuf, String> {
    let mut out = PathBuf::new();
    for comp in Path::new(&rel.replace('\\', "/")).components() {
        match comp {
            Component::Normal(p) => out.push(p),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(format!("Unsafe relative path rejected: {}", rel));
            }
        }
    }
    Ok(out)
}

fn run() -> Result<(), String> {
    let cli = parse_args()?;
    if cli.help {
        println!(
            "CloneBox Self-Extracting Package\n\
             Usage: <sfx.exe> [--target <dir>] [--password <pw>] [--verify-only]"
        );
        return Ok(());
    }

    let exe_path = std::env::current_exe()
        .map_err(|e| format!("Failed to locate running executable: {}", e))?;
    let exe_file =
        File::open(&exe_path).map_err(|e| format!("Failed to open self executable: {}", e))?;
    let mut trailer_reader = BufReader::new(&exe_file);
    let (payload_offset, trailer_offset) = sfx::read_sfx_trailer(&mut trailer_reader)?;

    let payload_file =
        File::open(&exe_path).map_err(|e| format!("Failed to reopen self executable: {}", e))?;
    let mut reader = PayloadSliceReader::new(
        payload_file,
        payload_offset,
        trailer_offset - payload_offset,
    );

    let (header, index) = format::read_archive_metadata(&mut reader)?;

    let key = if header.is_encrypted() {
        let pw = match cli.password {
            Some(p) if !p.is_empty() => p,
            _ => {
                print!("Enter archive password: ");
                let _ = io::stdout().flush();
                let mut line = String::new();
                io::stdin()
                    .read_line(&mut line)
                    .map_err(|e| format!("Failed to read password from stdin: {}", e))?;
                let trimmed = line.trim_end_matches(&['\r', '\n'][..]).to_string();
                if trimmed.is_empty() {
                    return Err("Password is required for encrypted SFX archive".to_string());
                }
                trimmed
            }
        };
        let salt = header
            .salt
            .as_ref()
            .ok_or_else(|| "Encrypted SFX payload missing salt".to_string())?;
        Some(format::derive_key(salt, &pw))
    } else {
        None
    };

    // Verify & display manifest
    if let Some((idx, blk)) = index
        .blocks
        .iter()
        .enumerate()
        .find(|(_, b)| b.key == "manifest.json" || b.layer == "manifest")
    {
        let manifest_bytes =
            format::read_block_verified(&mut reader, &header, idx, blk, key.as_deref())?;
        let manifest: PackageManifest = serde_json::from_slice(&manifest_bytes)
            .map_err(|e| format!("Failed to parse manifest.json: {}", e))?;
        println!(
            "CloneBox SFX: '{}' ({} app(s), {} block(s))",
            manifest.package_name,
            manifest.apps.len(),
            index.blocks.len()
        );
    }

    let ctx = TokenContext::from_current_env(&[], &HashMap::new(), &HashMap::new());
    let mut extracted_files = 0u64;

    for (idx, blk) in index.blocks.iter().enumerate() {
        let plain = format::read_block_verified(&mut reader, &header, idx, blk, key.as_deref())?;
        if cli.verify_only {
            continue;
        }
        if !matches!(blk.layer.as_str(), "runtime" | "memory" | "cache") {
            continue;
        }

        let entries = format::decode_entries(&plain)?;
        let roots_meta: Vec<BlockRootMeta> = entries
            .iter()
            .find(|e| e.entry_type == ENTRY_TYPE_META && e.rel_path == ROOTS_META_PATH)
            .map(|e| serde_json::from_slice(&e.data).unwrap_or_default())
            .unwrap_or_default();
        let multi_root = roots_meta.len() > 1;

        let mut root_map: HashMap<String, PathBuf> = HashMap::new();
        for rm in &roots_meta {
            let dest_root = if let Some(ref base_target) = cli.target {
                let layer_folder = match &blk.subkey {
                    Some(sub) => format!("{}_{}", blk.layer, sub),
                    None => blk.layer.clone(),
                };
                let app_dir = base_target.join(&blk.app_id).join(layer_folder);
                if multi_root {
                    app_dir.join(&rm.id)
                } else {
                    app_dir
                }
            } else {
                let resolved = detokenize_string(&rm.tokenized_root, &ctx, false);
                PathBuf::from(resolved)
            };
            root_map.insert(rm.id.clone(), dest_root);
        }

        for entry in entries {
            if entry.entry_type == ENTRY_TYPE_META {
                continue;
            }
            let (dest_root, sub_rel) = if multi_root {
                let norm = entry.rel_path.replace('\\', "/");
                let Some((id_part, rest)) = norm.split_once('/') else {
                    continue;
                };
                let Some(r) = root_map.get(id_part) else {
                    continue;
                };
                (r.clone(), rest.to_string())
            } else {
                let Some(r) = roots_meta.first().and_then(|rm| root_map.get(&rm.id)) else {
                    continue;
                };
                (r.clone(), entry.rel_path.clone())
            };

            let safe_rel = sanitize_rel_path(&sub_rel)?;
            let dest_path = dest_root.join(&safe_rel);
            if entry.entry_type == ENTRY_TYPE_DIR {
                fs::create_dir_all(&dest_path)
                    .map_err(|e| format!("Failed to create dir '{}': {}", dest_path.display(), e))?;
            } else if entry.entry_type == ENTRY_TYPE_FILE {
                if let Some(parent) = dest_path.parent() {
                    fs::create_dir_all(parent).map_err(|e| {
                        format!("Failed to create parent '{}': {}", parent.display(), e)
                    })?;
                }
                let data = detokenize_config_bytes(&sub_rel, &entry.data, &ctx);
                fs::write(&dest_path, &data)
                    .map_err(|e| format!("Failed to write '{}': {}", dest_path.display(), e))?;
                extracted_files += 1;
            }
        }
    }

    if cli.verify_only {
        println!("Verified {} block(s) successfully.", index.blocks.len());
    } else {
        println!(
            "Extraction complete: {} file(s) restored across {} block(s).",
            extracted_files,
            index.blocks.len()
        );
    }

    Ok(())
}

fn main() {
    if let Err(err) = run() {
        eprintln!("CloneBox SFX Error: {}", err);
        std::process::exit(1);
    }
}
