//! Interactive WSL2 / Docker Desktop distribution helper.
//!
//! Uses Windows' built-in `wsl.exe` directly via `Command::args` (zero shell invocation)
//! with safe UTF-16LE/UTF-8 decoding, strict distro allowlists, and non-destructive guards.

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;
use std::process::Command;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WslDistroInfo {
    pub name: String,
    pub state: String, // "Running" | "Stopped" | ...
    pub version: u8,   // 1 or 2
    pub is_default: bool,
    pub is_docker_internal: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WslStatusResult {
    pub available: bool,
    pub distros: Vec<WslDistroInfo>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WslOpResult {
    pub success: bool,
    pub distro_name: String,
    pub output_path: Option<String>,
    pub size_bytes: Option<u64>,
    pub error: Option<String>,
}

fn apply_hidden_window(cmd: &mut Command) {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = cmd;
    }
}

/// Decodes raw bytes from `wsl.exe`, transparently handling UTF-16LE (with or without BOM)
/// as well as plain UTF-8 output.
pub fn decode_wsl_output(bytes: &[u8]) -> String {
    if bytes.is_empty() {
        return String::new();
    }
    if bytes.len() >= 2 && bytes[0] == 0xFF && bytes[1] == 0xFE {
        let units: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        return String::from_utf16_lossy(&units)
            .trim_matches('\0')
            .to_string();
    }
    // Heuristic: `wsl.exe` emits UTF-16LE without BOM where odd bytes are mostly 0x00 for ASCII.
    let odd_zeros = bytes.iter().skip(1).step_by(2).filter(|&&b| b == 0).count();
    let pairs = bytes.len() / 2;
    if pairs > 0 && odd_zeros * 2 >= pairs {
        let units: Vec<u16> = bytes
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        return String::from_utf16_lossy(&units)
            .trim_matches('\0')
            .to_string();
    }
    String::from_utf8_lossy(bytes).replace('\0', "")
}

/// Parses `wsl.exe --list --verbose` table output into structured entries.
pub fn parse_wsl_list_verbose(output: &str) -> Vec<WslDistroInfo> {
    let mut distros = Vec::new();
    for raw_line in output.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let is_default = trimmed.starts_with('*');
        let line = trimmed.trim_start_matches('*').trim();
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() < 3 {
            continue;
        }
        // Skip header row (`NAME STATE VERSION`).
        let name_lc = cols[0].to_ascii_lowercase();
        if name_lc == "name" && cols[2].eq_ignore_ascii_case("version") {
            continue;
        }
        let version = match cols[cols.len() - 1].parse::<u8>() {
            Ok(v @ (1 | 2)) => v,
            _ => continue,
        };
        let state = cols[cols.len() - 2].to_string();
        let name = cols[..cols.len() - 2].join(" ");
        if name.is_empty() {
            continue;
        }
        let nl = name.to_ascii_lowercase();
        let is_docker_internal = nl == "docker-desktop" || nl == "docker-desktop-data";
        distros.push(WslDistroInfo {
            name,
            state,
            version,
            is_default,
            is_docker_internal,
        });
    }
    distros
}

pub fn is_valid_wsl_distro_name(name: &str) -> bool {
    let trimmed = name.trim();
    !trimmed.is_empty()
        && trimmed.len() <= 64
        && !trimmed.starts_with('-')
        && !trimmed.chars().any(|c| c.is_control() || matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|'))
}

pub fn list_wsl_distros() -> WslStatusResult {
    #[cfg(not(target_os = "windows"))]
    {
        return WslStatusResult {
            available: false,
            distros: Vec::new(),
            error: Some("WSL2 is only available on Windows.".to_string()),
        };
    }

    #[cfg(target_os = "windows")]
    {
        let mut cmd = Command::new("wsl.exe");
        cmd.args(["--list", "--verbose"]);
        apply_hidden_window(&mut cmd);

        let output = match cmd.output() {
            Ok(o) => o,
            Err(e) => {
                return WslStatusResult {
                    available: false,
                    distros: Vec::new(),
                    error: Some(format!("WSL is not installed or unavailable: {}", e)),
                };
            }
        };

        let stdout = decode_wsl_output(&output.stdout);
        let stderr = decode_wsl_output(&output.stderr);
        if !output.status.success() {
            let combined = format!("{}\n{}", stdout, stderr).trim().to_string();
            let lc = combined.to_ascii_lowercase();
            // Exit non-zero with "no installed distributions" still means WSL itself IS available.
            if lc.contains("no installed distributions") || lc.contains("has no installed") {
                return WslStatusResult {
                    available: true,
                    distros: Vec::new(),
                    error: None,
                };
            }
            return WslStatusResult {
                available: false,
                distros: Vec::new(),
                error: Some(if combined.is_empty() {
                    format!("wsl.exe exited with {:?}", output.status.code())
                } else {
                    combined
                }),
            };
        }

        WslStatusResult {
            available: true,
            distros: parse_wsl_list_verbose(&stdout),
            error: None,
        }
    }
}

pub fn export_wsl_distro(
    distro_name: &str,
    output_tar_path: &str,
    stop_if_running: bool,
) -> Result<WslOpResult, String> {
    let clean_name = distro_name.trim();
    let clean_tar = output_tar_path.trim();
    if !is_valid_wsl_distro_name(clean_name) {
        return Err(format!("Invalid WSL distribution name: '{}'", clean_name));
    }
    if clean_tar.is_empty() || clean_tar.chars().any(|c| c.is_control()) {
        return Err("Output .tar path is required.".to_string());
    }
    let tar_path = Path::new(clean_tar);
    let ext = tar_path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    if ext != "tar" && ext != "vhdx" {
        return Err("Export output file must end with .tar or .vhdx.".to_string());
    }

    // Strict allowlist check against currently installed WSL distributions.
    let status = list_wsl_distros();
    if !status.available {
        return Err(status
            .error
            .unwrap_or_else(|| "WSL2 is not available on this machine.".to_string()));
    }
    let Some(target) = status
        .distros
        .iter()
        .find(|d| d.name.eq_ignore_ascii_case(clean_name))
    else {
        return Err(format!(
            "WSL distribution '{}' was not found on this machine.",
            clean_name
        ));
    };

    if target.state.eq_ignore_ascii_case("running") {
        if !stop_if_running {
            return Err(format!(
                "Distribution '{}' is currently running. Confirm stopping it before export.",
                target.name
            ));
        }
        let mut stop_cmd = Command::new("wsl.exe");
        stop_cmd.args(["--terminate", &target.name]);
        apply_hidden_window(&mut stop_cmd);
        let stop_out = stop_cmd
            .output()
            .map_err(|e| format!("Failed terminating WSL distro '{}': {}", target.name, e))?;
        if !stop_out.status.success() {
            return Err(format!(
                "Failed terminating '{}': {}",
                target.name,
                decode_wsl_output(&stop_out.stderr).trim()
            ));
        }
    }

    if let Some(parent) = tar_path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed creating export folder '{}': {}", parent.display(), e))?;
        }
    }

    let mut cmd = Command::new("wsl.exe");
    cmd.args(["--export", &target.name, clean_tar]);
    apply_hidden_window(&mut cmd);
    let out = cmd
        .output()
        .map_err(|e| format!("Failed running wsl.exe --export: {}", e))?;
    if !out.status.success() {
        let _ = fs::remove_file(tar_path);
        let stderr = decode_wsl_output(&out.stderr);
        let stdout = decode_wsl_output(&out.stdout);
        return Ok(WslOpResult {
            success: false,
            distro_name: target.name.clone(),
            output_path: None,
            size_bytes: None,
            error: Some(format!("{}\n{}", stdout, stderr).trim().to_string()),
        });
    }

    let size_bytes = fs::metadata(tar_path).map(|m| m.len()).ok();
    Ok(WslOpResult {
        success: true,
        distro_name: target.name.clone(),
        output_path: Some(clean_tar.to_string()),
        size_bytes,
        error: None,
    })
}

pub fn import_wsl_distro(
    distro_name: &str,
    install_dir: &str,
    tar_path: &str,
    version: u8,
) -> Result<WslOpResult, String> {
    let clean_name = distro_name.trim();
    let clean_dir = install_dir.trim();
    let clean_tar = tar_path.trim();
    let wsl_ver = if version == 1 { "1" } else { "2" };

    if !is_valid_wsl_distro_name(clean_name) {
        return Err(format!("Invalid WSL distribution name: '{}'", clean_name));
    }
    if clean_dir.is_empty() || clean_dir.chars().any(|c| c.is_control()) {
        return Err("Target install directory is required.".to_string());
    }
    if !Path::new(clean_tar).is_file() {
        return Err(format!("WSL export archive not found: '{}'", clean_tar));
    }

    let status = list_wsl_distros();
    if !status.available {
        return Err(status
            .error
            .unwrap_or_else(|| "WSL2 is not available on this machine.".to_string()));
    }
    if status
        .distros
        .iter()
        .any(|d| d.name.eq_ignore_ascii_case(clean_name))
    {
        return Err(format!(
            "A WSL distribution named '{}' already exists. Choose a different name to protect existing data.",
            clean_name
        ));
    }

    let dir_path = Path::new(clean_dir);
    if dir_path.exists() {
        let non_empty = fs::read_dir(dir_path)
            .map(|mut rd| rd.next().is_some())
            .unwrap_or(true);
        if non_empty {
            return Err(format!(
                "Target WSL install folder '{}' is not empty.",
                clean_dir
            ));
        }
    } else {
        fs::create_dir_all(dir_path)
            .map_err(|e| format!("Failed creating install dir '{}': {}", clean_dir, e))?;
    }

    let mut cmd = Command::new("wsl.exe");
    cmd.args(["--import", clean_name, clean_dir, clean_tar, "--version", wsl_ver]);
    apply_hidden_window(&mut cmd);
    let out = cmd
        .output()
        .map_err(|e| format!("Failed running wsl.exe --import: {}", e))?;
    if !out.status.success() {
        let combined = format!(
            "{}\n{}",
            decode_wsl_output(&out.stdout),
            decode_wsl_output(&out.stderr)
        )
        .trim()
        .to_string();
        let friendly = if combined.to_ascii_lowercase().contains("virtual")
            || combined.to_ascii_lowercase().contains("0x80370102")
        {
            format!(
                "Virtualization / Hyper-V is disabled. Enable VirtualMachinePlatform and BIOS Virtualization, then retry.\n{}",
                combined
            )
        } else {
            combined
        };
        return Ok(WslOpResult {
            success: false,
            distro_name: clean_name.to_string(),
            output_path: None,
            size_bytes: None,
            error: Some(friendly),
        });
    }

    Ok(WslOpResult {
        success: true,
        distro_name: clean_name.to_string(),
        output_path: Some(clean_dir.to_string()),
        size_bytes: None,
        error: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_wsl_output_handles_utf16le_bom_no_bom_and_utf8() {
        let sample = "  NAME   STATE   VERSION\r\n* Ubuntu-22.04 Running 2\r\n";
        let mut with_bom = vec![0xFF, 0xFE];
        for u in sample.encode_utf16() {
            with_bom.extend_from_slice(&u.to_le_bytes());
        }
        assert!(decode_wsl_output(&with_bom).contains("Ubuntu-22.04"));

        let no_bom = &with_bom[2..];
        assert!(decode_wsl_output(no_bom).contains("Ubuntu-22.04"));
        assert!(decode_wsl_output(sample.as_bytes()).contains("Ubuntu-22.04"));
    }

    #[test]
    fn parse_wsl_list_verbose_flags_default_and_docker_internal() {
        let text = "\
  NAME                   STATE           VERSION
* Ubuntu-22.04           Running         2
  docker-desktop         Stopped         2
  docker-desktop-data    Stopped         2
  Debian                 Stopped         1
";
        let parsed = parse_wsl_list_verbose(text);
        assert_eq!(parsed.len(), 4);
        assert!(parsed[0].is_default && parsed[0].name == "Ubuntu-22.04" && parsed[0].version == 2);
        assert!(!parsed[0].is_docker_internal);
        assert!(parsed[1].is_docker_internal && parsed[2].is_docker_internal);
        assert_eq!(parsed[3].version, 1);
    }

    #[test]
    fn wsl_name_validation_rejects_flags_and_traversal() {
        assert!(is_valid_wsl_distro_name("Ubuntu-22.04"));
        assert!(!is_valid_wsl_distro_name(""));
        assert!(!is_valid_wsl_distro_name("--unregister"));
        assert!(!is_valid_wsl_distro_name("../evil"));
        assert!(!is_valid_wsl_distro_name("bad:name"));
    }
}
