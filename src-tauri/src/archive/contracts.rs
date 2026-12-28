use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x08000000;

pub const TOKEN_LATEST_WIN10_SDK_VERSION: &str = "{{LATEST_WIN10_SDK_VERSION}}";
pub const DEFAULT_KITS_ROOT_10: &str = r"C:\Program Files (x86)\Windows Kits\10\";
pub const DEFAULT_VS_SETUP_X64_DLL: &str =
    r"C:\ProgramData\Microsoft\VisualStudio\Setup\x64\Microsoft.VisualStudio.Setup.Configuration.Native.dll";
pub const DEFAULT_VS_SETUP_X86_DLL: &str =
    r"C:\ProgramData\Microsoft\VisualStudio\Setup\x86\Microsoft.VisualStudio.Setup.Configuration.Native.dll";

const REG_WINDOWS_KITS_ROOTS: &str = r"SOFTWARE\Microsoft\Windows Kits\Installed Roots";
const REG_WINDOWS_SDKS_V10: &str = r"SOFTWARE\Microsoft\Microsoft SDKs\Windows\v10.0";
const REG_WEBVIEW2_CLIENT: &str =
    r"SOFTWARE\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}";

const CLI_TIMEOUT_SECS: u64 = 20;
const RUSTC_SMOKE_TIMEOUT_SECS: u64 = 45;

// ---------------------------------------------------------------------------
// Public Serde Types (camelCase fields to match TypeScript bindings)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RegistryContractValue {
    pub name: String,
    pub value: String,
    /// Value type: "sz" | "expand_sz" | "dword" | "qword" | "multi_sz"
    pub value_type: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum OsContract {
    #[serde(rename_all = "camelCase")]
    ComRegister {
        dll_path: String,
        /// Target architecture: "x64" | "x86" | "both"
        arch: String,
    },
    #[serde(rename_all = "camelCase")]
    RegistryDualWrite {
        subkey_path: String,
        values: Vec<RegistryContractValue>,
    },
    #[serde(rename_all = "camelCase")]
    WindowsServiceRegister {
        service_name: String,
        display_name: String,
        bin_path: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        data_dir: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        start_type: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    RuntimePrereqCheck {
        runtime_id: String,
        label: String,
        #[serde(default)]
        required_for: Vec<String>,
    },
}

impl OsContract {
    pub fn kind_str(&self) -> &'static str {
        match self {
            OsContract::ComRegister { .. } => "com_register",
            OsContract::RegistryDualWrite { .. } => "registry_dual_write",
            OsContract::WindowsServiceRegister { .. } => "windows_service_register",
            OsContract::RuntimePrereqCheck { .. } => "runtime_prereq_check",
        }
    }

    pub fn target_label(&self) -> String {
        match self {
            OsContract::ComRegister { dll_path, arch } => format!("{} ({})", dll_path, arch),
            OsContract::RegistryDualWrite { subkey_path, .. } => {
                format!("HKLM\\{}", normalize_hklm_subkey(subkey_path))
            }
            OsContract::WindowsServiceRegister { service_name, .. } => service_name.clone(),
            OsContract::RuntimePrereqCheck { runtime_id, .. } => runtime_id.clone(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ContractApplyItemResult {
    pub contract_kind: String,
    pub target: String,
    pub success: bool,
    pub skipped: bool,
    pub message: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ContractApplyReport {
    pub applied: usize,
    pub failed: usize,
    pub skipped: usize,
    pub items: Vec<ContractApplyItemResult>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SmokeTestCheckResult {
    pub id: String,
    pub label: String,
    pub passed: bool,
    pub output: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
    pub repairable: bool,
}

// ---------------------------------------------------------------------------
// SDK Detection & Token Expansion
// ---------------------------------------------------------------------------

/// Finds a child entry inside `dir` matching `name` case-insensitively.
fn find_child_ci(dir: &Path, name: &str) -> Option<PathBuf> {
    let exact = dir.join(name);
    if exact.exists() {
        return Some(exact);
    }
    let entries = std::fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        if let Some(file_name) = entry.file_name().to_str() {
            if file_name.eq_ignore_ascii_case(name) {
                return Some(entry.path());
            }
        }
    }
    None
}

/// Checks whether `<sdk_dir>\um\x64\kernel32.lib` exists (case-insensitive).
fn sdk_dir_has_kernel32_lib(sdk_dir: &Path) -> bool {
    let Some(um) = find_child_ci(sdk_dir, "um") else {
        return false;
    };
    let Some(x64) = find_child_ci(&um, "x64") else {
        return false;
    };
    find_child_ci(&x64, "kernel32.lib")
        .map(|p| p.is_file())
        .unwrap_or(false)
}

/// Parses a dot-separated numeric Windows SDK version (e.g. `"10.0.22621.0"`).
/// Requires at least 3 numeric components; rejects non-numeric tags.
fn parse_sdk_version(raw: &str) -> Option<Vec<u64>> {
    let parts: Vec<&str> = raw.trim().split('.').collect();
    if parts.len() < 3 {
        return None;
    }
    let mut nums = Vec::with_capacity(parts.len());
    for part in parts {
        if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        nums.push(part.parse::<u64>().ok()?);
    }
    Some(nums)
}

fn short_sdk_version(full: &str) -> String {
    let parts: Vec<&str> = full.trim().split('.').collect();
    if parts.len() >= 3 {
        format!("{}.{}.{}", parts[0], parts[1], parts[2])
    } else {
        full.trim().to_string()
    }
}

/// Scans `<kits_root>\Lib\<ver>` for valid Windows 10/11 SDK versions that
/// actually contain `um\x64\kernel32.lib` (case-insensitive), returning the
/// highest numeric version as `(full_version, short_version)`, e.g.
/// `("10.0.22621.0", "10.0.22621")`.
pub fn detect_latest_win10_sdk_version(kits_root: &Path) -> Option<(String, String)> {
    let lib_dir = find_child_ci(kits_root, "Lib")?;
    let entries = std::fs::read_dir(&lib_dir).ok()?;

    let mut best: Option<(Vec<u64>, String)> = None;
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let Some(name) = entry.file_name().to_str().map(|s| s.to_string()) else {
            continue;
        };
        let Some(parsed) = parse_sdk_version(&name) else {
            continue;
        };
        if !sdk_dir_has_kernel32_lib(&path) {
            continue;
        }

        let is_better = match &best {
            None => true,
            Some((best_parsed, _)) => parsed > *best_parsed,
        };
        if is_better {
            best = Some((parsed, name));
        }
    }

    best.map(|(_, full)| {
        let short = short_sdk_version(&full);
        (full, short)
    })
}

#[cfg(target_os = "windows")]
fn read_kits_root_from_registry() -> Option<PathBuf> {
    use winreg::enums::{KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY};
    use winreg::RegKey;

    let hklm = RegKey::predef(winreg::enums::HKEY_LOCAL_MACHINE);
    for view in [KEY_WOW64_64KEY, KEY_WOW64_32KEY] {
        if let Ok(key) = hklm.open_subkey_with_flags(REG_WINDOWS_KITS_ROOTS, KEY_READ | view) {
            if let Ok(val) = key.get_value::<String, _>("KitsRoot10") {
                let trimmed = val.trim();
                if !trimmed.is_empty() {
                    return Some(PathBuf::from(trimmed));
                }
            }
        }
    }
    None
}

#[cfg(not(target_os = "windows"))]
fn read_kits_root_from_registry() -> Option<PathBuf> {
    None
}

/// Expands `{{LATEST_WIN10_SDK_VERSION}}` in `input` using the highest valid
/// SDK found under `kits_root` (or the detected/default Windows Kits 10 root).
/// Expands to the 3-part `ProductVersion` form (e.g. `"10.0.22621"`).
/// If no valid SDK is detected, the token is left unchanged.
pub fn expand_contract_tokens(input: &str, kits_root: Option<&Path>) -> String {
    if !input.contains(TOKEN_LATEST_WIN10_SDK_VERSION) {
        return input.to_string();
    }

    let detected = match kits_root {
        Some(root) => detect_latest_win10_sdk_version(root),
        None => read_kits_root_from_registry()
            .and_then(|p| detect_latest_win10_sdk_version(&p))
            .or_else(|| detect_latest_win10_sdk_version(Path::new(DEFAULT_KITS_ROOT_10))),
    };

    if let Some((_full, short)) = detected {
        input.replace(TOKEN_LATEST_WIN10_SDK_VERSION, &short)
    } else {
        input.to_string()
    }
}

// ---------------------------------------------------------------------------
// Default Contract Generation
// ---------------------------------------------------------------------------

fn ensure_trailing_backslash(path: &str) -> String {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if trimmed.ends_with('\\') || trimmed.ends_with('/') {
        trimmed.to_string()
    } else {
        format!("{}\\", trimmed)
    }
}

fn lookup_install_root_ci(install_roots: &HashMap<String, String>, keys: &[&str]) -> Option<String> {
    for want in keys {
        for (k, v) in install_roots {
            if k.eq_ignore_ascii_case(want) && !v.trim().is_empty() {
                return Some(v.trim().to_string());
            }
        }
    }
    None
}

fn add_prereq_required_for(
    prereqs: &mut Vec<(String, String, Vec<String>)>,
    runtime_id: &str,
    label: &str,
    recipe_id: &str,
) {
    if let Some((_, _, req)) = prereqs
        .iter_mut()
        .find(|(id, _, _)| id.eq_ignore_ascii_case(runtime_id))
    {
        if !req.iter().any(|r| r.eq_ignore_ascii_case(recipe_id)) {
            req.push(recipe_id.to_string());
        }
    } else {
        prereqs.push((
            runtime_id.to_string(),
            label.to_string(),
            vec![recipe_id.to_string()],
        ));
    }
}

/// Builds the default set of OS contracts required by the selected recipe IDs.
/// Deduplicates overlapping toolchain requirements (e.g., `visual_studio` and
/// `rust_cargo` share the same `vswhere` COM and Windows Kits dual-write
/// contracts) and merges `required_for` lists on runtime prerequisite checks.
pub fn build_default_contracts_for_recipes(
    recipe_ids: &[String],
    install_roots: &HashMap<String, String>,
) -> Vec<OsContract> {
    let normalized: Vec<String> = {
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for raw in recipe_ids {
            let id = raw.trim().to_ascii_lowercase();
            if !id.is_empty() && seen.insert(id.clone()) {
                out.push(id);
            }
        }
        out
    };

    let kits_root_raw = lookup_install_root_ci(
        install_roots,
        &["kits_root", "kits_root_10", "kitsroot10", "windows_kits", "windows_sdk"],
    )
    .unwrap_or_else(|| DEFAULT_KITS_ROOT_10.to_string());
    let kits_root = ensure_trailing_backslash(&kits_root_raw);

    let vs_setup_root = lookup_install_root_ci(
        install_roots,
        &["vs_setup", "vs_setup_dir", "visual_studio_setup"],
    );
    let (vs_dll_x64, vs_dll_x86) = match vs_setup_root {
        Some(dir) => {
            let base = dir.trim_end_matches(['\\', '/']);
            (
                format!(
                    r"{}\x64\Microsoft.VisualStudio.Setup.Configuration.Native.dll",
                    base
                ),
                format!(
                    r"{}\x86\Microsoft.VisualStudio.Setup.Configuration.Native.dll",
                    base
                ),
            )
        }
        None => (
            DEFAULT_VS_SETUP_X64_DLL.to_string(),
            DEFAULT_VS_SETUP_X86_DLL.to_string(),
        ),
    };

    let mut contracts: Vec<OsContract> = Vec::new();
    let mut prereqs: Vec<(String, String, Vec<String>)> = Vec::new();

    let native_recipes: Vec<&str> = normalized
        .iter()
        .map(String::as_str)
        .filter(|id| matches!(*id, "visual_studio" | "rust_cargo" | "cpp_toolchain"))
        .collect();

    if !native_recipes.is_empty() {
        contracts.push(OsContract::ComRegister {
            dll_path: vs_dll_x64,
            arch: "x64".to_string(),
        });
        contracts.push(OsContract::ComRegister {
            dll_path: vs_dll_x86,
            arch: "x86".to_string(),
        });
        contracts.push(OsContract::RegistryDualWrite {
            subkey_path: REG_WINDOWS_KITS_ROOTS.to_string(),
            values: vec![RegistryContractValue {
                name: "KitsRoot10".to_string(),
                value: kits_root.clone(),
                value_type: "sz".to_string(),
            }],
        });
        contracts.push(OsContract::RegistryDualWrite {
            subkey_path: REG_WINDOWS_SDKS_V10.to_string(),
            values: vec![
                RegistryContractValue {
                    name: "InstallationFolder".to_string(),
                    value: kits_root,
                    value_type: "sz".to_string(),
                },
                RegistryContractValue {
                    name: "ProductVersion".to_string(),
                    value: TOKEN_LATEST_WIN10_SDK_VERSION.to_string(),
                    value_type: "sz".to_string(),
                },
            ],
        });

        for r in native_recipes {
            add_prereq_required_for(
                &mut prereqs,
                "vc_redist_x64",
                "Microsoft Visual C++ 2015–2022 Redistributable (x64)",
                r,
            );
            add_prereq_required_for(
                &mut prereqs,
                "vc_redist_x86",
                "Microsoft Visual C++ 2015–2022 Redistributable (x86)",
                r,
            );
        }
    }

    if normalized.iter().any(|id| id == "databases") {
        add_prereq_required_for(
            &mut prereqs,
            "vc_redist_x64",
            "Microsoft Visual C++ 2015–2022 Redistributable (x64)",
            "databases",
        );
    }

    if normalized.iter().any(|id| id == "gamedev") {
        add_prereq_required_for(
            &mut prereqs,
            "vc_redist_x64",
            "Microsoft Visual C++ 2015–2022 Redistributable (x64)",
            "gamedev",
        );
        add_prereq_required_for(
            &mut prereqs,
            "dotnet_runtime",
            "Microsoft .NET Runtime",
            "gamedev",
        );
    }

    for (runtime_id, label, required_for) in prereqs {
        contracts.push(OsContract::RuntimePrereqCheck {
            runtime_id,
            label,
            required_for,
        });
    }

    contracts
}

// ---------------------------------------------------------------------------
// Subprocess Helper (hidden window + timeout)
// ---------------------------------------------------------------------------

struct CmdOutput {
    exit_code: Option<i32>,
    stdout: String,
    stderr: String,
    timed_out: bool,
}

impl CmdOutput {
    fn combined_trimmed(&self) -> String {
        let out = self.stdout.trim();
        let err = self.stderr.trim();
        match (out.is_empty(), err.is_empty()) {
            (false, true) => out.to_string(),
            (true, false) => err.to_string(),
            (false, false) => format!("{}\n{}", out, err),
            (true, true) => String::new(),
        }
    }

    fn succeeded(&self) -> bool {
        !self.timed_out && self.exit_code == Some(0)
    }
}

fn spawn_and_wait(cmd: &mut Command, timeout: Duration) -> Result<CmdOutput, std::io::Error> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let mut child = cmd.spawn()?;
    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();

    let stdout_handle = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut s) = stdout_pipe {
            let _ = s.read_to_end(&mut buf);
        }
        String::from_utf8_lossy(&buf).into_owned()
    });
    let stderr_handle = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut s) = stderr_pipe {
            let _ = s.read_to_end(&mut buf);
        }
        String::from_utf8_lossy(&buf).into_owned()
    });

    let start = Instant::now();
    let mut timed_out = false;
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break Some(s),
            Ok(None) => {
                if start.elapsed() >= timeout {
                    timed_out = true;
                    let _ = child.kill();
                    let _ = child.wait();
                    break None;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(_) => {
                let _ = child.kill();
                break None;
            }
        }
    };

    let stdout = stdout_handle.join().unwrap_or_default();
    let stderr = stderr_handle.join().unwrap_or_default();

    Ok(CmdOutput {
        exit_code: status.and_then(|s| s.code()),
        stdout,
        stderr,
        timed_out,
    })
}

fn run_cli_tool(program: &str, args: &[&str], timeout: Duration) -> Result<CmdOutput, String> {
    let mut cmd = Command::new(program);
    cmd.args(args);
    match spawn_and_wait(&mut cmd, timeout) {
        Ok(out) => Ok(out),
        Err(e) if cfg!(target_os = "windows") && e.kind() == std::io::ErrorKind::NotFound => {
            for ext in [".cmd", ".bat", ".exe"] {
                if program.to_ascii_lowercase().ends_with(ext) {
                    continue;
                }
                let candidate = format!("{}{}", program, ext);
                let mut alt = Command::new(&candidate);
                alt.args(args);
                match spawn_and_wait(&mut alt, timeout) {
                    Ok(out) => return Ok(out),
                    Err(err2) if err2.kind() == std::io::ErrorKind::NotFound => continue,
                    Err(err2) => return Err(format!("Failed to run {}: {}", candidate, err2)),
                }
            }
            Err(format!("Executable '{}' not found on PATH", program))
        }
        Err(e) => Err(format!("Failed to run {}: {}", program, e)),
    }
}

#[cfg(target_os = "windows")]
fn system_root_dir() -> PathBuf {
    std::env::var_os("SystemRoot")
        .or_else(|| std::env::var_os("WINDIR"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
}

// ---------------------------------------------------------------------------
// COM Registration
// ---------------------------------------------------------------------------

#[cfg(target_os = "windows")]
fn regsvr32_path_for_arch(arch: &str) -> Result<PathBuf, String> {
    let root = system_root_dir();
    match arch.trim().to_ascii_lowercase().as_str() {
        "x64" => {
            if cfg!(target_arch = "x86") {
                let sysnative = root.join("Sysnative").join("regsvr32.exe");
                if sysnative.exists() {
                    return Ok(sysnative);
                }
            }
            Ok(root.join("System32").join("regsvr32.exe"))
        }
        "x86" => Ok(root.join("SysWOW64").join("regsvr32.exe")),
        other => Err(format!("Unsupported COM registration arch '{}'", other)),
    }
}

#[cfg(target_os = "windows")]
fn invoke_regsvr32(dll_path: &Path, single_arch: &str) -> Result<String, String> {
    let regsvr32 = regsvr32_path_for_arch(single_arch)?;
    if !regsvr32.exists() {
        return Err(format!("regsvr32 not found at {}", regsvr32.display()));
    }

    let mut cmd = Command::new(&regsvr32);
    cmd.arg("/s").arg(dll_path);
    let out = spawn_and_wait(&mut cmd, Duration::from_secs(CLI_TIMEOUT_SECS))
        .map_err(|e| format!("Failed to invoke {}: {}", regsvr32.display(), e))?;

    if out.timed_out {
        return Err(format!(
            "{} /s {} timed out after {}s",
            regsvr32.display(),
            dll_path.display(),
            CLI_TIMEOUT_SECS
        ));
    }
    if out.succeeded() {
        Ok(format!(
            "Registered {} via {} ({})",
            dll_path.display(),
            regsvr32.display(),
            single_arch
        ))
    } else {
        let detail = out.combined_trimmed();
        let code_str = out
            .exit_code
            .map(|c| format!("0x{:X} ({})", c as u32, c))
            .unwrap_or_else(|| "unknown".to_string());
        if detail.is_empty() {
            Err(format!(
                "{} /s {} failed with exit code {}",
                regsvr32.display(),
                dll_path.display(),
                code_str
            ))
        } else {
            Err(format!(
                "{} /s {} failed with exit code {}: {}",
                regsvr32.display(),
                dll_path.display(),
                code_str,
                detail
            ))
        }
    }
}

/// Registers a COM DLL using the explicit architecture-appropriate `regsvr32.exe`:
/// `System32\regsvr32.exe /s` for `"x64"`, `SysWOW64\regsvr32.exe /s` for `"x86"`,
/// or both for `"both"`. Never invokes bare `regsvr32`.
pub fn register_com_dll(dll_path: &Path, arch: &str) -> Result<String, String> {
    let arch_norm = arch.trim().to_ascii_lowercase();
    if !matches!(arch_norm.as_str(), "x64" | "x86" | "both") {
        return Err(format!(
            "Invalid arch '{}' for COM registration (expected x64, x86, or both)",
            arch
        ));
    }

    #[cfg(target_os = "windows")]
    {
        if !dll_path.exists() {
            return Err(format!("COM DLL not found: {}", dll_path.display()));
        }
        match arch_norm.as_str() {
            "x64" => invoke_regsvr32(dll_path, "x64"),
            "x86" => invoke_regsvr32(dll_path, "x86"),
            "both" => {
                let mut msgs = Vec::new();
                let mut errs = Vec::new();
                for a in ["x64", "x86"] {
                    match invoke_regsvr32(dll_path, a) {
                        Ok(m) => msgs.push(m),
                        Err(e) => errs.push(e),
                    }
                }
                if errs.is_empty() {
                    Ok(msgs.join("; "))
                } else {
                    Err(errs.join("; "))
                }
            }
            _ => unreachable!(),
        }
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = dll_path;
        Err("COM registration is only supported on Windows".to_string())
    }
}

// ---------------------------------------------------------------------------
// HKLM Dual-View Registry Writes (64-bit + 32-bit / WOW6432Node)
// ---------------------------------------------------------------------------

fn normalize_hklm_subkey(subkey_path: &str) -> String {
    let mut s = subkey_path.trim().trim_start_matches(['\\', '/']);
    for prefix in [r"HKEY_LOCAL_MACHINE\", r"HKLM\"] {
        if s.len() >= prefix.len() && s[..prefix.len()].eq_ignore_ascii_case(prefix) {
            s = &s[prefix.len()..];
            break;
        }
    }
    s.trim_start_matches(['\\', '/']).replace('/', "\\")
}

#[cfg(target_os = "windows")]
fn parse_u32_reg(raw: &str) -> Result<u32, String> {
    let s = raw.trim();
    if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        u32::from_str_radix(hex, 16).map_err(|e| format!("Invalid hex DWORD '{}': {}", raw, e))
    } else {
        s.parse::<u32>()
            .map_err(|e| format!("Invalid DWORD '{}': {}", raw, e))
    }
}

#[cfg(target_os = "windows")]
fn parse_u64_reg(raw: &str) -> Result<u64, String> {
    let s = raw.trim();
    if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        u64::from_str_radix(hex, 16).map_err(|e| format!("Invalid hex QWORD '{}': {}", raw, e))
    } else {
        s.parse::<u64>()
            .map_err(|e| format!("Invalid QWORD '{}': {}", raw, e))
    }
}

#[cfg(target_os = "windows")]
fn write_contract_value(key: &winreg::RegKey, name: &str, value: &str, value_type: &str) -> Result<(), String> {
    use winreg::enums::REG_EXPAND_SZ;
    use winreg::RegValue;

    match value_type.trim().to_ascii_lowercase().as_str() {
        "sz" | "reg_sz" | "string" => key
            .set_value(name, &value)
            .map_err(|e| format!("set REG_SZ '{}' failed: {}", name, e)),
        "expand_sz" | "reg_expand_sz" => {
            let bytes: Vec<u8> = value
                .encode_utf16()
                .chain(std::iter::once(0))
                .flat_map(|u| u.to_le_bytes())
                .collect();
            let reg_val = RegValue {
                vtype: REG_EXPAND_SZ,
                bytes: std::borrow::Cow::Owned(bytes),
            };
            key.set_raw_value(name, &reg_val)
                .map_err(|e| format!("set REG_EXPAND_SZ '{}' failed: {}", name, e))
        }
        "dword" | "reg_dword" | "u32" => {
            let num = parse_u32_reg(value)?;
            key.set_value(name, &num)
                .map_err(|e| format!("set REG_DWORD '{}' failed: {}", name, e))
        }
        "qword" | "reg_qword" | "u64" => {
            let num = parse_u64_reg(value)?;
            key.set_value(name, &num)
                .map_err(|e| format!("set REG_QWORD '{}' failed: {}", name, e))
        }
        "multi_sz" | "reg_multi_sz" => {
            let items: Vec<String> = value
                .split(['\n', '\0'])
                .map(|s| s.trim_end_matches('\r').to_string())
                .filter(|s| !s.is_empty())
                .collect();
            key.set_value(name, &items)
                .map_err(|e| format!("set REG_MULTI_SZ '{}' failed: {}", name, e))
        }
        other => Err(format!(
            "Unsupported registry value type '{}' for '{}'",
            other, name
        )),
    }
}

/// Writes `values` under `HKLM\<subkey_path>` in BOTH the 64-bit registry view
/// (`KEY_WOW64_64KEY`) and the 32-bit registry view (`KEY_WOW64_32KEY` / `WOW6432Node`).
/// Any `{{LATEST_WIN10_SDK_VERSION}}` tokens are expanded first; unresolved
/// tokens abort the write rather than writing literal placeholder strings.
pub fn apply_registry_dual_write(
    subkey_path: &str,
    values: &[RegistryContractValue],
    kits_root: Option<&Path>,
) -> Result<String, String> {
    let clean_subkey = normalize_hklm_subkey(subkey_path);
    if clean_subkey.is_empty() {
        return Err("Registry subkey path must not be empty".to_string());
    }
    if values.is_empty() {
        return Err(format!(
            "No registry values supplied for HKLM\\{}",
            clean_subkey
        ));
    }

    let mut expanded_values = Vec::with_capacity(values.len());
    for v in values {
        let expanded = expand_contract_tokens(&v.value, kits_root);
        if expanded.contains(TOKEN_LATEST_WIN10_SDK_VERSION) {
            return Err(format!(
                "Could not resolve {} for HKLM\\{}\\{} (no valid Windows Kits 10 SDK with um\\x64\\kernel32.lib found)",
                TOKEN_LATEST_WIN10_SDK_VERSION, clean_subkey, v.name
            ));
        }
        expanded_values.push((v.name.clone(), expanded, v.value_type.clone()));
    }

    #[cfg(target_os = "windows")]
    {
        use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_WOW64_32KEY, KEY_WOW64_64KEY, KEY_WRITE};
        use winreg::RegKey;

        let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
        let mut errors = Vec::new();
        let mut written_views = Vec::new();

        for (label, flag) in [("x64", KEY_WOW64_64KEY), ("x86/WOW6432Node", KEY_WOW64_32KEY)] {
            match hklm.create_subkey_with_flags(&clean_subkey, KEY_WRITE | flag) {
                Ok((key, _disp)) => {
                    let mut view_err = None;
                    for (name, val, vtype) in &expanded_values {
                        if let Err(e) = write_contract_value(&key, name, val, vtype) {
                            view_err = Some(format!("{}: {}", label, e));
                            break;
                        }
                    }
                    if let Some(err) = view_err {
                        errors.push(err);
                    } else {
                        written_views.push(label);
                    }
                }
                Err(e) => {
                    errors.push(format!("{}: open/create failed: {}", label, e));
                }
            }
        }

        if errors.is_empty() {
            Ok(format!(
                "Wrote {} value(s) to HKLM\\{} ({})",
                expanded_values.len(),
                clean_subkey,
                written_views.join(" + ")
            ))
        } else {
            Err(format!(
                "Dual-write partial/total failure on HKLM\\{}: {}",
                clean_subkey,
                errors.join("; ")
            ))
        }
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = expanded_values;
        Err("Registry dual-write is only supported on Windows".to_string())
    }
}

// ---------------------------------------------------------------------------
// Windows Service Registration (opt-in)
// ---------------------------------------------------------------------------

#[cfg(target_os = "windows")]
fn apply_windows_service_contract(
    service_name: &str,
    display_name: &str,
    bin_path: &str,
    _data_dir: Option<&str>,
    start_type: Option<&str>,
) -> Result<String, String> {
    let svc_name = service_name.trim();
    if svc_name.is_empty()
        || !svc_name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
    {
        return Err(format!("Invalid Windows service name '{}'", service_name));
    }
    if bin_path.trim().is_empty() {
        return Err(format!("Empty binPath for service '{}'", svc_name));
    }

    let start_arg = match start_type
        .unwrap_or("demand")
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "auto" | "automatic" => "auto",
        "delayed-auto" | "delayed_auto" => "delayed-auto",
        "disabled" => "disabled",
        "demand" | "manual" => "demand",
        other => {
            return Err(format!(
                "Unsupported start_type '{}' for service '{}'",
                other, svc_name
            ));
        }
    };

    let sc_exe = system_root_dir().join("System32").join("sc.exe");
    if !sc_exe.exists() {
        return Err(format!("sc.exe not found at {}", sc_exe.display()));
    }

    let mut query_cmd = Command::new(&sc_exe);
    query_cmd.args(["query", svc_name]);
    let exists = spawn_and_wait(&mut query_cmd, Duration::from_secs(CLI_TIMEOUT_SECS))
        .map(|o| o.succeeded())
        .unwrap_or(false);

    let mut cmd = Command::new(&sc_exe);
    let action = if exists { "config" } else { "create" };
    cmd.arg(action)
        .arg(svc_name)
        .arg("binPath=")
        .arg(bin_path.trim())
        .arg("start=")
        .arg(start_arg);
    if !display_name.trim().is_empty() {
        cmd.arg("DisplayName=").arg(display_name.trim());
    }

    let out = spawn_and_wait(&mut cmd, Duration::from_secs(CLI_TIMEOUT_SECS))
        .map_err(|e| format!("Failed to execute {}: {}", sc_exe.display(), e))?;
    if out.succeeded() {
        Ok(format!(
            "Service '{}' {}d (start={})",
            svc_name, action, start_arg
        ))
    } else {
        Err(format!(
            "sc.exe {} {} failed (code {:?}): {}",
            action,
            svc_name,
            out.exit_code,
            out.combined_trimmed()
        ))
    }
}

#[cfg(not(target_os = "windows"))]
fn apply_windows_service_contract(
    _service_name: &str,
    _display_name: &str,
    _bin_path: &str,
    _data_dir: Option<&str>,
    _start_type: Option<&str>,
) -> Result<String, String> {
    Err("Windows service registration is only supported on Windows".to_string())
}

// ---------------------------------------------------------------------------
// Contract Application & Auto-Repair
// ---------------------------------------------------------------------------

/// Applies a slice of OS contracts, returning a structured report with per-item
/// outcomes, counts, and actionable warnings. Missing COM DLLs are skipped
/// cleanly instead of failing. Windows service registration runs only when
/// `allow_service_register` is `true`.
pub fn apply_os_contracts(
    contracts: &[OsContract],
    kits_root: Option<&Path>,
    allow_service_register: bool,
) -> ContractApplyReport {
    let mut report = ContractApplyReport::default();

    for contract in contracts {
        let kind = contract.kind_str().to_string();
        let target = contract.target_label();

        match contract {
            OsContract::ComRegister { dll_path, arch } => {
                let path = Path::new(dll_path);
                if cfg!(target_os = "windows") && !path.exists() {
                    let msg = format!("Skipped missing COM DLL: {}", dll_path);
                    report.skipped += 1;
                    report.warnings.push(msg.clone());
                    report.items.push(ContractApplyItemResult {
                        contract_kind: kind,
                        target,
                        success: false,
                        skipped: true,
                        message: msg,
                    });
                    continue;
                }
                match register_com_dll(path, arch) {
                    Ok(msg) => {
                        report.applied += 1;
                        report.items.push(ContractApplyItemResult {
                            contract_kind: kind,
                            target,
                            success: true,
                            skipped: false,
                            message: msg,
                        });
                    }
                    Err(err) => {
                        report.failed += 1;
                        report.warnings.push(err.clone());
                        report.items.push(ContractApplyItemResult {
                            contract_kind: kind,
                            target,
                            success: false,
                            skipped: false,
                            message: err,
                        });
                    }
                }
            }
            OsContract::RegistryDualWrite {
                subkey_path,
                values,
            } => match apply_registry_dual_write(subkey_path, values, kits_root) {
                Ok(msg) => {
                    report.applied += 1;
                    report.items.push(ContractApplyItemResult {
                        contract_kind: kind,
                        target,
                        success: true,
                        skipped: false,
                        message: msg,
                    });
                }
                Err(err) => {
                    report.failed += 1;
                    report.warnings.push(err.clone());
                    report.items.push(ContractApplyItemResult {
                        contract_kind: kind,
                        target,
                        success: false,
                        skipped: false,
                        message: err,
                    });
                }
            },
            OsContract::WindowsServiceRegister {
                service_name,
                display_name,
                bin_path,
                data_dir,
                start_type,
            } => {
                if !allow_service_register {
                    let msg = format!(
                        "Skipped service registration for '{}' (allow_service_register=false)",
                        service_name
                    );
                    report.skipped += 1;
                    report.items.push(ContractApplyItemResult {
                        contract_kind: kind,
                        target,
                        success: false,
                        skipped: true,
                        message: msg,
                    });
                    continue;
                }
                match apply_windows_service_contract(
                    service_name,
                    display_name,
                    bin_path,
                    data_dir.as_deref(),
                    start_type.as_deref(),
                ) {
                    Ok(msg) => {
                        report.applied += 1;
                        report.items.push(ContractApplyItemResult {
                            contract_kind: kind,
                            target,
                            success: true,
                            skipped: false,
                            message: msg,
                        });
                    }
                    Err(err) => {
                        report.failed += 1;
                        report.warnings.push(err.clone());
                        report.items.push(ContractApplyItemResult {
                            contract_kind: kind,
                            target,
                            success: false,
                            skipped: false,
                            message: err,
                        });
                    }
                }
            }
            OsContract::RuntimePrereqCheck {
                runtime_id,
                label,
                required_for,
            } => {
                let res = check_runtime_prereq(runtime_id);
                if res.passed {
                    report.applied += 1;
                    report.items.push(ContractApplyItemResult {
                        contract_kind: kind,
                        target,
                        success: true,
                        skipped: false,
                        message: res.output,
                    });
                } else {
                    let req = if required_for.is_empty() {
                        String::new()
                    } else {
                        format!(" (required for: {})", required_for.join(", "))
                    };
                    let msg = format!("Missing prerequisite {}{}: {}", label, req, res.output);
                    report.failed += 1;
                    report.warnings.push(msg.clone());
                    report.items.push(ContractApplyItemResult {
                        contract_kind: kind,
                        target,
                        success: false,
                        skipped: false,
                        message: msg,
                    });
                }
            }
        }
    }

    report
}

fn push_item(
    report: &mut ContractApplyReport,
    contract_kind: &str,
    target: String,
    success: bool,
    skipped: bool,
    message: String,
    warn_on_issue: bool,
) {
    if success {
        report.applied += 1;
    } else if skipped {
        report.skipped += 1;
    } else {
        report.failed += 1;
    }
    if warn_on_issue && !success {
        report.warnings.push(message.clone());
    }
    report.items.push(ContractApplyItemResult {
        contract_kind: contract_kind.to_string(),
        target,
        success,
        skipped,
        message,
    });
}

fn find_flutter_root_auto(install_roots: &HashMap<String, String>) -> Option<PathBuf> {
    if let Some(p) = lookup_install_root_ci(
        install_roots,
        &["flutter", "flutter_root", "flutter_home", "flutter_sdk"],
    ) {
        let cand = PathBuf::from(&p);
        if cand.join("bin").join("flutter.bat").is_file() || cand.join("bin").join("flutter").is_file() {
            return Some(cand);
        }
    }
    for env_key in ["FLUTTER_ROOT", "FLUTTER_HOME"] {
        if let Some(val) = std::env::var_os(env_key).filter(|v| !v.is_empty()) {
            let cand = PathBuf::from(val);
            if cand.join("bin").join("flutter.bat").is_file() || cand.join("bin").join("flutter").is_file() {
                return Some(cand);
            }
        }
    }
    #[cfg(target_os = "windows")]
    if let Ok(out) = run_cli_tool("where.exe", &["flutter.bat"], Duration::from_secs(8)) {
        if out.succeeded() {
            for line in out.stdout.lines() {
                let p = Path::new(line.trim());
                if p.is_file() {
                    if let Some(root) = p.parent().and_then(|bin| bin.parent()) {
                        if root.join("bin").join("flutter.bat").is_file() {
                            return Some(root.to_path_buf());
                        }
                    }
                }
            }
        }
    }
    let mut fallbacks = vec![PathBuf::from(r"C:\src\flutter"), PathBuf::from(r"C:\flutter")];
    if let Some(profile) = std::env::var_os("USERPROFILE") {
        let prof = PathBuf::from(profile);
        fallbacks.push(prof.join("flutter"));
        fallbacks.push(prof.join("fvm").join("default"));
    }
    fallbacks.into_iter().find(|cand| {
        cand.join("bin").join("flutter.bat").is_file() || cand.join("bin").join("flutter").is_file()
    })
}

fn is_valid_android_sdk_dir(dir: &Path) -> bool {
    dir.is_dir()
        && (dir.join("platforms").is_dir()
            || dir.join("build-tools").is_dir()
            || dir.join("platform-tools").is_dir())
}

fn find_android_sdk_auto(install_roots: &HashMap<String, String>) -> Option<PathBuf> {
    if let Some(p) = lookup_install_root_ci(
        install_roots,
        &[
            "android_sdk",
            "android_home",
            "android_sdk_root",
            "flutter_android_sdk",
        ],
    ) {
        let cand = PathBuf::from(p);
        if is_valid_android_sdk_dir(&cand) {
            return Some(cand);
        }
    }
    for env_key in ["ANDROID_HOME", "ANDROID_SDK_ROOT"] {
        if let Some(val) = std::env::var_os(env_key).filter(|v| !v.is_empty()) {
            let cand = PathBuf::from(val);
            if is_valid_android_sdk_dir(&cand) {
                return Some(cand);
            }
        }
    }
    let mut fallbacks = vec![PathBuf::from(r"C:\Android\Sdk")];
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        fallbacks.push(PathBuf::from(local).join("Android").join("Sdk"));
    }
    fallbacks.into_iter().find(|c| is_valid_android_sdk_dir(c))
}

fn find_android_studio_dir_auto(install_roots: &HashMap<String, String>) -> Option<PathBuf> {
    if let Some(p) = lookup_install_root_ci(
        install_roots,
        &["android_studio", "android_studio_dir", "studio_dir"],
    ) {
        let cand = PathBuf::from(p);
        if cand.join("jbr").is_dir()
            || cand.join("jre").is_dir()
            || cand.join("bin").join("studio64.exe").is_file()
        {
            return Some(cand);
        }
    }
    let mut fallbacks = Vec::new();
    for env_key in ["ProgramFiles", "LOCALAPPDATA"] {
        if let Some(base) = std::env::var_os(env_key) {
            let b = PathBuf::from(base);
            fallbacks.push(b.join("Android").join("Android Studio"));
            fallbacks.push(b.join("Programs").join("Android Studio"));
        }
    }
    fallbacks.into_iter().find(|cand| {
        cand.join("jbr").is_dir()
            || cand.join("jre").is_dir()
            || cand.join("bin").join("studio64.exe").is_file()
    })
}

fn has_java_exe(dir: &Path) -> bool {
    dir.join("bin").join("java.exe").is_file() || dir.join("bin").join("java").is_file()
}

fn find_java_home_auto(
    install_roots: &HashMap<String, String>,
    studio_dir: Option<&Path>,
) -> Option<PathBuf> {
    if let Some(p) = lookup_install_root_ci(install_roots, &["java_home", "jdk_dir", "java_jdk"]) {
        let cand = PathBuf::from(p);
        if has_java_exe(&cand) {
            return Some(cand);
        }
    }
    if let Some(val) = std::env::var_os("JAVA_HOME").filter(|v| !v.is_empty()) {
        let cand = PathBuf::from(val);
        if has_java_exe(&cand) {
            return Some(cand);
        }
    }
    if let Some(studio) = studio_dir {
        for sub in ["jbr", "jre"] {
            let cand = studio.join(sub);
            if has_java_exe(&cand) {
                return Some(cand);
            }
        }
    }
    if let Some(pf) = std::env::var_os("ProgramFiles") {
        let java_parent = PathBuf::from(pf).join("Java");
        if let Ok(entries) = std::fs::read_dir(java_parent) {
            let mut jdks: Vec<PathBuf> = entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.is_dir() && has_java_exe(p))
                .collect();
            jdks.sort();
            if let Some(latest) = jdks.pop() {
                return Some(latest);
            }
        }
    }
    None
}

fn find_chrome_exe_auto() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    for env_key in ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"] {
        if let Some(base) = std::env::var_os(env_key) {
            let b = PathBuf::from(base);
            candidates.push(b.join("Google").join("Chrome").join("Application").join("chrome.exe"));
        }
    }
    for env_key in ["ProgramFiles(x86)", "ProgramFiles"] {
        if let Some(base) = std::env::var_os(env_key) {
            candidates.push(
                PathBuf::from(base)
                    .join("Microsoft")
                    .join("Edge")
                    .join("Application")
                    .join("msedge.exe"),
            );
        }
    }
    candidates.into_iter().find(|p| p.is_file())
}

#[cfg(target_os = "windows")]
fn set_hkcu_env_var(name: &str, value: &str) -> Result<(), String> {
    crate::discovery::registry::write_env_var("user", name, value)
}

#[cfg(not(target_os = "windows"))]
fn set_hkcu_env_var(_name: &str, _value: &str) -> Result<(), String> {
    Err("HKCU Environment update is only supported on Windows".to_string())
}

#[cfg(target_os = "windows")]
fn merge_hkcu_path_entries(entries: &[PathBuf]) -> Result<bool, String> {
    if entries.is_empty() {
        return Ok(false);
    }
    let existing = crate::discovery::registry::read_env_vars()
        .into_iter()
        .find(|e| e.scope.eq_ignore_ascii_case("user") && e.name.eq_ignore_ascii_case("PATH"))
        .map(|e| e.value)
        .unwrap_or_default();
    let incoming = entries
        .iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join(";");
    let merged = crate::safety::merge_path_lists(&existing, &incoming);
    let sanitized = crate::safety::deduplicate_and_sanitize_path(&merged, 4096);
    if sanitized != existing {
        set_hkcu_env_var("PATH", &sanitized)?;
        Ok(true)
    } else {
        Ok(false)
    }
}

#[cfg(not(target_os = "windows"))]
fn merge_hkcu_path_entries(_entries: &[PathBuf]) -> Result<bool, String> {
    Ok(false)
}

fn dir_is_non_empty(path: &Path) -> bool {
    std::fs::read_dir(path)
        .map(|mut it| it.next().is_some())
        .unwrap_or(false)
}

/// Automatically detects and configures the full Flutter development ecosystem
/// (`FLUTTER_ROOT`, `ANDROID_HOME`, `ANDROID_SDK_ROOT`, `JAVA_HOME`/JBR,
/// `PUB_CACHE`, `GRADLE_USER_HOME`, `ANDROID_USER_HOME`, `CHROME_EXECUTABLE`,
/// `HKCU\Environment\PATH`, `git safe.directory`, and `flutter config`).
/// Never fabricates Android licenses; reports actionable skipped status if missing.
pub fn repair_flutter_ecosystem(install_roots: &HashMap<String, String>) -> ContractApplyReport {
    let mut report = ContractApplyReport::default();
    let mut env_updated = false;

    let flutter_root = find_flutter_root_auto(install_roots);
    let android_home = find_android_sdk_auto(install_roots);
    let studio_dir = find_android_studio_dir_auto(install_roots);
    let java_home = find_java_home_auto(install_roots, studio_dir.as_deref());
    let chrome_exe = find_chrome_exe_auto();

    let pub_cache = lookup_install_root_ci(install_roots, &["pub_cache", "flutter_pub_cache"])
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("PUB_CACHE").filter(|v| !v.is_empty()).map(PathBuf::from))
        .or_else(|| std::env::var_os("LOCALAPPDATA").map(|l| PathBuf::from(l).join("Pub").join("Cache")))
        .filter(|p| p.is_dir());

    let gradle_home = lookup_install_root_ci(install_roots, &["gradle_home", "gradle_user_home"])
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("GRADLE_USER_HOME")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        })
        .or_else(|| std::env::var_os("USERPROFILE").map(|u| PathBuf::from(u).join(".gradle")))
        .filter(|p| p.is_dir());

    let android_user_home = lookup_install_root_ci(install_roots, &["android_user_home"])
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("ANDROID_USER_HOME")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        })
        .or_else(|| std::env::var_os("USERPROFILE").map(|u| PathBuf::from(u).join(".android")))
        .filter(|p| p.is_dir());

    let mut env_pairs: Vec<(&str, PathBuf)> = Vec::new();
    let mut path_bins: Vec<PathBuf> = Vec::new();

    if let Some(ref root) = flutter_root {
        env_pairs.push(("FLUTTER_ROOT", root.clone()));
        let bin = root.join("bin");
        if bin.is_dir() {
            path_bins.push(bin);
        }
    } else {
        push_item(
            &mut report,
            "flutter_env",
            "FLUTTER_ROOT".to_string(),
            false,
            true,
            "Flutter SDK (bin\\flutter.bat) not detected on disk".to_string(),
            false,
        );
    }
    if let Some(ref sdk) = android_home {
        env_pairs.push(("ANDROID_HOME", sdk.clone()));
        env_pairs.push(("ANDROID_SDK_ROOT", sdk.clone()));
        for sub in [
            sdk.join("platform-tools"),
            sdk.join("cmdline-tools").join("latest").join("bin"),
        ] {
            if sub.is_dir() {
                path_bins.push(sub);
            }
        }
    }
    if let Some(ref jdk) = java_home {
        env_pairs.push(("JAVA_HOME", jdk.clone()));
        let bin = jdk.join("bin");
        if bin.is_dir() {
            path_bins.push(bin);
        }
    }
    if let Some(ref pc) = pub_cache {
        env_pairs.push(("PUB_CACHE", pc.clone()));
        let bin = pc.join("bin");
        if bin.is_dir() {
            path_bins.push(bin);
        }
    }
    if let Some(ref gh) = gradle_home {
        env_pairs.push(("GRADLE_USER_HOME", gh.clone()));
    }
    if let Some(ref auh) = android_user_home {
        env_pairs.push(("ANDROID_USER_HOME", auh.clone()));
    }
    if let Some(ref chrome) = chrome_exe {
        env_pairs.push(("CHROME_EXECUTABLE", chrome.clone()));
    }

    for (name, val) in env_pairs {
        let val_str = val.to_string_lossy().into_owned();
        match set_hkcu_env_var(name, &val_str) {
            Ok(()) => {
                env_updated = true;
                push_item(
                    &mut report,
                    "flutter_env",
                    format!("HKCU\\Environment\\{}", name),
                    true,
                    false,
                    format!("Set {}={}", name, val_str),
                    false,
                );
            }
            Err(e) => push_item(
                &mut report,
                "flutter_env",
                format!("HKCU\\Environment\\{}", name),
                false,
                false,
                e,
                true,
            ),
        }
    }

    if !path_bins.is_empty() {
        match merge_hkcu_path_entries(&path_bins) {
            Ok(changed) => {
                if changed {
                    env_updated = true;
                }
                push_item(
                    &mut report,
                    "flutter_path",
                    "HKCU\\Environment\\PATH".to_string(),
                    true,
                    false,
                    if changed {
                        format!("Merged {} Flutter/Android/Java bin dir(s) into PATH", path_bins.len())
                    } else {
                        "Flutter/Android/Java bin dirs already present in PATH".to_string()
                    },
                    false,
                );
            }
            Err(e) => push_item(
                &mut report,
                "flutter_path",
                "HKCU\\Environment\\PATH".to_string(),
                false,
                false,
                e,
                true,
            ),
        }
    }

    #[cfg(target_os = "windows")]
    if env_updated {
        crate::discovery::registry::broadcast_env_change();
    }
    #[cfg(not(target_os = "windows"))]
    let _ = env_updated;

    if let Some(ref root) = flutter_root {
        let root_fwd = root.to_string_lossy().replace('\\', "/");
        match run_cli_tool(
            "git",
            &["config", "--global", "--add", "safe.directory", &root_fwd],
            Duration::from_secs(15),
        ) {
            Ok(out) if out.succeeded() => push_item(
                &mut report,
                "flutter_git_safe_dir",
                root_fwd,
                true,
                false,
                "Registered Flutter SDK as git safe.directory".to_string(),
                false,
            ),
            Ok(out) => push_item(
                &mut report,
                "flutter_git_safe_dir",
                root_fwd,
                false,
                false,
                format!("git safe.directory failed: {}", out.combined_trimmed()),
                true,
            ),
            Err(e) => push_item(
                &mut report,
                "flutter_git_safe_dir",
                root_fwd,
                false,
                true,
                format!("git unavailable for safe.directory: {}", e),
                true,
            ),
        }

        let flutter_bin = if cfg!(target_os = "windows") {
            root.join("bin").join("flutter.bat")
        } else {
            root.join("bin").join("flutter")
        };
        let flutter_prog = flutter_bin.to_string_lossy().into_owned();
        let mut flutter_configs: Vec<(&str, &Path)> = Vec::new();
        if let Some(ref sdk) = android_home {
            flutter_configs.push(("--android-sdk", sdk.as_path()));
        }
        if let Some(ref jdk) = java_home {
            flutter_configs.push(("--jdk-dir", jdk.as_path()));
        }
        if let Some(ref studio) = studio_dir {
            flutter_configs.push(("--android-studio-dir", studio.as_path()));
        }
        for (flag, path) in flutter_configs {
            let p_str = path.to_string_lossy().into_owned();
            let mut cmd = Command::new(&flutter_prog);
            cmd.args(["config", flag, &p_str]);
            cmd.env("FLUTTER_SUPPRESS_ANALYTICS", "true");
            match spawn_and_wait(&mut cmd, Duration::from_secs(15)) {
                Ok(out) if out.succeeded() => push_item(
                    &mut report,
                    "flutter_config",
                    format!("flutter config {}", flag),
                    true,
                    false,
                    format!("Configured {} {}", flag, p_str),
                    false,
                ),
                Ok(out) => push_item(
                    &mut report,
                    "flutter_config",
                    format!("flutter config {}", flag),
                    false,
                    false,
                    format!("flutter config {} failed: {}", flag, out.combined_trimmed()),
                    true,
                ),
                Err(e) => push_item(
                    &mut report,
                    "flutter_config",
                    format!("flutter config {}", flag),
                    false,
                    true,
                    format!("Could not invoke flutter config {}: {}", flag, e),
                    true,
                ),
            }
        }
    }

    if let Some(ref sdk) = android_home {
        let lic = sdk.join("licenses");
        if lic.is_dir() && dir_is_non_empty(&lic) {
            push_item(
                &mut report,
                "flutter_android_licenses",
                lic.to_string_lossy().into_owned(),
                true,
                false,
                "Android SDK licenses directory present".to_string(),
                false,
            );
        } else {
            push_item(
                &mut report,
                "flutter_android_licenses",
                lic.to_string_lossy().into_owned(),
                false,
                true,
                "Android SDK licenses missing — run `flutter doctor --android-licenses` to accept interactively".to_string(),
                true,
            );
        }
    }

    report
}

/// Automatically repairs Rust & Cargo environment variables (`CARGO_HOME`,
/// `RUSTUP_HOME`, `%CARGO_HOME%\bin` in `HKCU\Environment\PATH`) plus the
/// Visual Studio Setup COM & Windows Kits 10 dual-registry contracts.
pub fn repair_rust_ecosystem(
    install_roots: &HashMap<String, String>,
    kits_root: Option<&Path>,
) -> ContractApplyReport {
    let mut report = ContractApplyReport::default();
    let mut env_updated = false;

    let cargo_home = lookup_install_root_ci(install_roots, &["cargo_home", "rust_cargo"])
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("CARGO_HOME")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        })
        .or_else(|| std::env::var_os("USERPROFILE").map(|u| PathBuf::from(u).join(".cargo")))
        .filter(|p| p.is_dir());

    let rustup_home = lookup_install_root_ci(install_roots, &["rustup_home"])
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("RUSTUP_HOME")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        })
        .or_else(|| std::env::var_os("USERPROFILE").map(|u| PathBuf::from(u).join(".rustup")))
        .filter(|p| p.is_dir());

    if let Some(ref ch) = cargo_home {
        let ch_str = ch.to_string_lossy().into_owned();
        if set_hkcu_env_var("CARGO_HOME", &ch_str).is_ok() {
            env_updated = true;
            push_item(
                &mut report,
                "rust_env",
                "HKCU\\Environment\\CARGO_HOME".to_string(),
                true,
                false,
                format!("Set CARGO_HOME={}", ch_str),
                false,
            );
        }
        let bin = ch.join("bin");
        if bin.is_dir() {
            match merge_hkcu_path_entries(&[bin]) {
                Ok(changed) => {
                    if changed {
                        env_updated = true;
                    }
                    push_item(
                        &mut report,
                        "rust_path",
                        "HKCU\\Environment\\PATH".to_string(),
                        true,
                        false,
                        if changed {
                            "Added %CARGO_HOME%\\bin to PATH".to_string()
                        } else {
                            "%CARGO_HOME%\\bin already present in PATH".to_string()
                        },
                        false,
                    );
                }
                Err(e) => push_item(
                    &mut report,
                    "rust_path",
                    "HKCU\\Environment\\PATH".to_string(),
                    false,
                    false,
                    e,
                    true,
                ),
            }
        }
    }

    if let Some(ref rh) = rustup_home {
        let rh_str = rh.to_string_lossy().into_owned();
        if set_hkcu_env_var("RUSTUP_HOME", &rh_str).is_ok() {
            env_updated = true;
            push_item(
                &mut report,
                "rust_env",
                "HKCU\\Environment\\RUSTUP_HOME".to_string(),
                true,
                false,
                format!("Set RUSTUP_HOME={}", rh_str),
                false,
            );
        }
    }

    #[cfg(target_os = "windows")]
    if env_updated {
        crate::discovery::registry::broadcast_env_change();
    }
    #[cfg(not(target_os = "windows"))]
    let _ = env_updated;

    let vs_contracts =
        build_default_contracts_for_recipes(&["rust_cargo".to_string()], install_roots);
    let sub = apply_os_contracts(&vs_contracts, kits_root, false);
    report.applied += sub.applied;
    report.failed += sub.failed;
    report.skipped += sub.skipped;
    report.items.extend(sub.items);
    report.warnings.extend(sub.warnings);
    report
}

fn find_byte_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || needle.len() > haystack.len() {
        return None;
    }
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

/// Scans `venv_dir\Scripts\*.exe` for distlib/pip zip-app launcher shebangs
/// (`#!<old_python_exe>\r?\n`) and rewrites them to `#!<new_python_exe>`.
/// Returns the number of launcher executables successfully patched.
pub fn repair_python_venv_launchers(
    venv_dir: &Path,
    old_python_exe: Option<&str>,
    new_python_exe: &Path,
) -> Result<usize, String> {
    let scripts_dir = venv_dir.join("Scripts");
    if !scripts_dir.is_dir() {
        return Ok(0);
    }
    let new_exe_str = new_python_exe.to_string_lossy().into_owned();
    let new_shebang_prefix = format!("#!{}", new_exe_str);
    let old_prefix_lc = old_python_exe
        .map(|s| format!("#!{}", s.trim()).to_ascii_lowercase())
        .filter(|s| s.len() > 2);

    let entries = std::fs::read_dir(&scripts_dir)
        .map_err(|e| format!("Failed to read {}: {}", scripts_dir.display(), e))?;
    let mut patched = 0usize;

    for entry in entries.flatten() {
        let path = entry.path();
        let is_exe = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("exe"));
        if !is_exe || !path.is_file() {
            continue;
        }
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };

        let match_pos = if let Some(ref old_lc) = old_prefix_lc {
            let old_bytes = old_lc.as_bytes();
            bytes
                .windows(old_bytes.len())
                .position(|w| w.to_ascii_lowercase() == old_bytes)
        } else {
            find_byte_subslice(&bytes, b"#!")
        };
        let Some(pos) = match_pos else {
            continue;
        };
        // Find end of shebang line (\r\n or \n)
        let after = &bytes[pos..];
        let Some(nl_rel) = after.iter().position(|&b| b == b'\n') else {
            continue;
        };
        let line_len = nl_rel + 1;
        let has_crlf = nl_rel > 0 && after[nl_rel - 1] == b'\r';
        let old_shebang_raw = &after[..if has_crlf { nl_rel - 1 } else { nl_rel }];
        // Sanity check: only patch plausible python launcher shebangs
        let old_lc_str = String::from_utf8_lossy(old_shebang_raw).to_ascii_lowercase();
        if old_prefix_lc.is_none() && !old_lc_str.contains("python") {
            continue;
        }
        let eol = if has_crlf { "\r\n" } else { "\n" };
        let new_line = format!("{}{}", new_shebang_prefix, eol);
        if new_line.as_bytes() == &after[..line_len] {
            continue;
        }

        let mut updated = Vec::with_capacity(bytes.len() + new_line.len());
        updated.extend_from_slice(&bytes[..pos]);
        updated.extend_from_slice(new_line.as_bytes());
        updated.extend_from_slice(&bytes[pos + line_len..]);

        if std::fs::write(&path, &updated).is_ok() {
            patched += 1;
        }
    }

    Ok(patched)
}

/// Re-applies default contracts for `recipe_ids` (including automated Flutter
/// and Rust ecosystem repair) plus any `custom_contracts` without re-extracting
/// an archive.
pub fn auto_repair_os_contracts(
    recipe_ids: &[String],
    custom_contracts: &[OsContract],
    kits_root: Option<&Path>,
) -> ContractApplyReport {
    auto_repair_os_contracts_with_roots(recipe_ids, custom_contracts, kits_root, &HashMap::new())
}

/// Extended variant of `auto_repair_os_contracts` that accepts detected or
/// overridden `install_roots` so Flutter/Android/Java/Rust repairs target the
/// exact restored locations.
pub fn auto_repair_os_contracts_with_roots(
    recipe_ids: &[String],
    custom_contracts: &[OsContract],
    kits_root: Option<&Path>,
    extra_roots: &HashMap<String, String>,
) -> ContractApplyReport {
    let mut install_roots = extra_roots.clone();
    if let Some(root) = kits_root {
        install_roots.insert(
            "kits_root_10".to_string(),
            root.to_string_lossy().into_owned(),
        );
    }

    let mut report = ContractApplyReport::default();
    let lower_ids: HashSet<String> = recipe_ids
        .iter()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();

    let wants_flutter = lower_ids.contains("flutter")
        || lower_ids.contains("android_sdk")
        || lower_ids.contains("android_studio");
    let wants_rust = lower_ids.contains("rust_cargo");

    if wants_flutter {
        let fr = repair_flutter_ecosystem(&install_roots);
        report.applied += fr.applied;
        report.failed += fr.failed;
        report.skipped += fr.skipped;
        report.items.extend(fr.items);
        report.warnings.extend(fr.warnings);
    }

    if wants_rust {
        let rr = repair_rust_ecosystem(&install_roots, kits_root);
        report.applied += rr.applied;
        report.failed += rr.failed;
        report.skipped += rr.skipped;
        report.items.extend(rr.items);
        report.warnings.extend(rr.warnings);
    }

    let filtered_for_defaults: Vec<String> = if wants_rust {
        recipe_ids
            .iter()
            .filter(|id| {
                let l = id.trim().to_ascii_lowercase();
                l != "rust_cargo" && l != "visual_studio" && l != "cpp_toolchain"
            })
            .cloned()
            .collect()
    } else {
        recipe_ids.to_vec()
    };

    let mut merged = build_default_contracts_for_recipes(&filtered_for_defaults, &install_roots);
    for c in custom_contracts {
        if !merged.contains(c) {
            merged.push(c.clone());
        }
    }

    let sub = apply_os_contracts(&merged, kits_root, false);
    report.applied += sub.applied;
    report.failed += sub.failed;
    report.skipped += sub.skipped;
    report.items.extend(sub.items);
    report.warnings.extend(sub.warnings);
    report
}

// ---------------------------------------------------------------------------
// Runtime Prerequisite Checks
// ---------------------------------------------------------------------------

#[cfg(target_os = "windows")]
fn check_vc_redist(arch: &str) -> SmokeTestCheckResult {
    use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY};
    use winreg::RegKey;

    let is_x64 = arch.eq_ignore_ascii_case("x64");
    let id = if is_x64 {
        "vc_redist_x64"
    } else {
        "vc_redist_x86"
    };
    let label = if is_x64 {
        "VC++ 2015–2022 Redistributable (x64)"
    } else {
        "VC++ 2015–2022 Redistributable (x86)"
    };
    let subkey = if is_x64 {
        r"SOFTWARE\Microsoft\VisualStudio\14.0\VC\Runtimes\x64"
    } else {
        r"SOFTWARE\Microsoft\VisualStudio\14.0\VC\Runtimes\x86"
    };
    let view_flag = if is_x64 {
        KEY_WOW64_64KEY
    } else {
        KEY_WOW64_32KEY
    };
    let dll_path = if is_x64 {
        system_root_dir().join("System32").join("vcruntime140.dll")
    } else {
        system_root_dir().join("SysWOW64").join("vcruntime140.dll")
    };

    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let mut reg_installed = false;
    let mut reg_version: Option<String> = None;

    for flag in [view_flag, KEY_WOW64_32KEY] {
        if let Ok(key) = hklm.open_subkey_with_flags(subkey, KEY_READ | flag) {
            let installed: u32 = key.get_value("Installed").unwrap_or(0);
            if installed == 1 {
                reg_installed = true;
                reg_version = key.get_value::<String, _>("Version").ok();
                break;
            }
        }
        if !is_x64 {
            break;
        }
    }

    let dll_exists = dll_path.exists();
    let passed = reg_installed || dll_exists;
    let output = match (reg_installed, reg_version, dll_exists) {
        (true, Some(v), true) => format!("Installed ({}) and {} present", v, dll_path.display()),
        (true, None, true) => format!("Installed (registry) and {} present", dll_path.display()),
        (true, v, false) => format!(
            "Registry reports installed ({}) but {} is missing",
            v.unwrap_or_else(|| "unknown".to_string()),
            dll_path.display()
        ),
        (false, _, true) => format!(
            "{} present (registry key missing)",
            dll_path.display()
        ),
        (false, _, false) => format!(
            "Not detected: HKLM\\{} Installed!=1 and {} missing",
            subkey,
            dll_path.display()
        ),
    };

    SmokeTestCheckResult {
        id: id.to_string(),
        label: label.to_string(),
        passed,
        output,
        exit_code: None,
        repairable: false,
    }
}

#[cfg(target_os = "windows")]
fn check_dotnet_runtime() -> SmokeTestCheckResult {
    let mut notes = Vec::new();
    let mut passed = false;
    let mut exit_code = None;

    if let Ok(out) = run_cli_tool(
        "dotnet",
        &["--list-runtimes"],
        Duration::from_secs(CLI_TIMEOUT_SECS),
    ) {
        exit_code = out.exit_code;
        if out.succeeded()
            && (out.stdout.contains("Microsoft.NETCore.App")
                || out.stdout.contains("Microsoft.WindowsDesktop.App"))
        {
            passed = true;
            let count = out
                .stdout
                .lines()
                .filter(|l| !l.trim().is_empty())
                .count();
            notes.push(format!(".NET runtime(s) installed ({} entries)", count));
        } else {
            let detail = out.combined_trimmed();
            if !detail.is_empty() {
                notes.push(detail);
            }
        }
    }

    if !passed {
        use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_64KEY};
        use winreg::RegKey;
        let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
        if let Ok(key) = hklm.open_subkey_with_flags(
            r"SOFTWARE\Microsoft\NET Framework Setup\NDP\v4\Full",
            KEY_READ | KEY_WOW64_64KEY,
        ) {
            if let Ok(release) = key.get_value::<u32, _>("Release") {
                if release >= 528040 {
                    passed = true;
                    notes.push(format!(".NET Framework 4.8+ detected (Release={})", release));
                }
            }
        }
    }

    SmokeTestCheckResult {
        id: "dotnet_runtime".to_string(),
        label: "Microsoft .NET Runtime".to_string(),
        passed,
        output: if notes.is_empty() {
            "No .NET runtime detected".to_string()
        } else {
            notes.join("; ")
        },
        exit_code,
        repairable: false,
    }
}

#[cfg(target_os = "windows")]
fn check_webview2_runtime() -> SmokeTestCheckResult {
    use winreg::enums::{
        HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY,
    };
    use winreg::RegKey;

    let candidates = [
        (HKEY_LOCAL_MACHINE, KEY_WOW64_32KEY, "HKLM (x86)"),
        (HKEY_LOCAL_MACHINE, KEY_WOW64_64KEY, "HKLM (x64)"),
        (HKEY_CURRENT_USER, 0, "HKCU"),
    ];

    for (hive, view, hive_label) in candidates {
        let root = RegKey::predef(hive);
        if let Ok(key) = root.open_subkey_with_flags(REG_WEBVIEW2_CLIENT, KEY_READ | view) {
            if let Ok(pv) = key.get_value::<String, _>("pv") {
                let ver = pv.trim();
                if !ver.is_empty() && ver != "0.0.0.0" {
                    return SmokeTestCheckResult {
                        id: "webview2".to_string(),
                        label: "Microsoft Edge WebView2 Runtime".to_string(),
                        passed: true,
                        output: format!("WebView2 {} detected in {}", ver, hive_label),
                        exit_code: None,
                        repairable: false,
                    };
                }
            }
        }
    }

    SmokeTestCheckResult {
        id: "webview2".to_string(),
        label: "Microsoft Edge WebView2 Runtime".to_string(),
        passed: false,
        output: "WebView2 runtime not detected in HKLM/HKCU EdgeUpdate keys".to_string(),
        exit_code: None,
        repairable: false,
    }
}

/// Checks whether a required host runtime prerequisite is installed.
/// Supported IDs: `vc_redist_x64`, `vc_redist_x86`, `dotnet_runtime`, `webview2`.
pub fn check_runtime_prereq(runtime_id: &str) -> SmokeTestCheckResult {
    let norm = runtime_id.trim().to_ascii_lowercase();

    #[cfg(target_os = "windows")]
    match norm.as_str() {
        "vc_redist_x64" | "vcredist_x64" | "vc_redist" | "vcredist" => check_vc_redist("x64"),
        "vc_redist_x86" | "vcredist_x86" => check_vc_redist("x86"),
        "dotnet_runtime" | "dotnet" | "dotnet_sdk" => check_dotnet_runtime(),
        "webview2" | "edge_webview2" => check_webview2_runtime(),
        _ => SmokeTestCheckResult {
            id: norm,
            label: runtime_id.to_string(),
            passed: false,
            output: format!("Unknown runtime prerequisite '{}'", runtime_id),
            exit_code: None,
            repairable: false,
        },
    }

    #[cfg(not(target_os = "windows"))]
    {
        SmokeTestCheckResult {
            id: norm,
            label: runtime_id.to_string(),
            passed: false,
            output: "Runtime prerequisite checks are only supported on Windows".to_string(),
            exit_code: None,
            repairable: false,
        }
    }
}

// ---------------------------------------------------------------------------
// Real Smoke Tests
// ---------------------------------------------------------------------------

struct TempDirGuard(PathBuf);

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn make_temp_smoke_dir() -> Result<TempDirGuard, String> {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!("clonebox_smoke_{}_{}", std::process::id(), nanos));
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("Failed to create temp smoke-test dir {}: {}", dir.display(), e))?;
    Ok(TempDirGuard(dir))
}

fn cli_smoke_check(
    id: &str,
    label: &str,
    program: &str,
    args: &[&str],
    repairable: bool,
) -> SmokeTestCheckResult {
    match run_cli_tool(program, args, Duration::from_secs(CLI_TIMEOUT_SECS)) {
        Ok(out) => {
            let text = out.combined_trimmed();
            let output = if out.timed_out {
                format!("Timed out after {}s", CLI_TIMEOUT_SECS)
            } else if text.is_empty() {
                format!("Exit code {:?}", out.exit_code)
            } else {
                // Keep output concise (first 6 lines max)
                text.lines().take(6).collect::<Vec<_>>().join("\n")
            };
            SmokeTestCheckResult {
                id: id.to_string(),
                label: label.to_string(),
                passed: out.succeeded(),
                output,
                exit_code: out.exit_code,
                repairable,
            }
        }
        Err(err) => SmokeTestCheckResult {
            id: id.to_string(),
            label: label.to_string(),
            passed: false,
            output: err,
            exit_code: None,
            repairable,
        },
    }
}

#[cfg(target_os = "windows")]
fn find_vswhere_exe() -> Option<PathBuf> {
    for env_key in ["ProgramFiles(x86)", "ProgramFiles"] {
        if let Some(base) = std::env::var_os(env_key) {
            let candidate = PathBuf::from(base)
                .join("Microsoft Visual Studio")
                .join("Installer")
                .join("vswhere.exe");
            if candidate.exists() {
                return Some(candidate);
            }
        }
    }
    None
}

fn smoke_check_vswhere() -> SmokeTestCheckResult {
    #[cfg(target_os = "windows")]
    {
        let vswhere = find_vswhere_exe().unwrap_or_else(|| PathBuf::from("vswhere.exe"));
        let mut cmd = Command::new(&vswhere);
        cmd.args(["-latest", "-property", "installationPath"]);
        match spawn_and_wait(&mut cmd, Duration::from_secs(CLI_TIMEOUT_SECS)) {
            Ok(out) => {
                let path_str = out.stdout.trim();
                let passed = out.succeeded() && !path_str.is_empty() && Path::new(path_str).exists();
                let output = if out.timed_out {
                    format!("vswhere timed out after {}s", CLI_TIMEOUT_SECS)
                } else if passed {
                    path_str.to_string()
                } else if !path_str.is_empty() {
                    format!("vswhere returned missing path: {}", path_str)
                } else {
                    let combined = out.combined_trimmed();
                    if combined.is_empty() {
                        "vswhere returned no Visual Studio installationPath (COM registration may be missing)"
                            .to_string()
                    } else {
                        combined
                    }
                };
                SmokeTestCheckResult {
                    id: "vswhere_check".to_string(),
                    label: "Visual Studio vswhere.exe".to_string(),
                    passed,
                    output,
                    exit_code: out.exit_code,
                    repairable: true,
                }
            }
            Err(e) => SmokeTestCheckResult {
                id: "vswhere_check".to_string(),
                label: "Visual Studio vswhere.exe".to_string(),
                passed: false,
                output: format!("Failed to invoke {}: {}", vswhere.display(), e),
                exit_code: None,
                repairable: true,
            },
        }
    }

    #[cfg(not(target_os = "windows"))]
    SmokeTestCheckResult {
        id: "vswhere_check".to_string(),
        label: "Visual Studio vswhere.exe".to_string(),
        passed: false,
        output: "vswhere check is only supported on Windows".to_string(),
        exit_code: None,
        repairable: true,
    }
}

fn smoke_check_windows_kits_dual_reg() -> SmokeTestCheckResult {
    #[cfg(target_os = "windows")]
    {
        use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY};
        use winreg::RegKey;

        let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
        let mut issues = Vec::new();
        let mut details = Vec::new();

        for (label, flag) in [("x64", KEY_WOW64_64KEY), ("x86", KEY_WOW64_32KEY)] {
            match hklm.open_subkey_with_flags(REG_WINDOWS_KITS_ROOTS, KEY_READ | flag) {
                Ok(key) => match key.get_value::<String, _>("KitsRoot10") {
                    Ok(v) if !v.trim().is_empty() && Path::new(v.trim()).exists() => {
                        details.push(format!("{}:KitsRoot10={}", label, v.trim()));
                    }
                    Ok(v) => issues.push(format!("{}:KitsRoot10 points to missing path '{}'", label, v)),
                    Err(_) => issues.push(format!("{}:KitsRoot10 missing", label)),
                },
                Err(_) => issues.push(format!("{}:{} missing", label, REG_WINDOWS_KITS_ROOTS)),
            }

            match hklm.open_subkey_with_flags(REG_WINDOWS_SDKS_V10, KEY_READ | flag) {
                Ok(key) => {
                    match key.get_value::<String, _>("InstallationFolder") {
                        Ok(v) if !v.trim().is_empty() && Path::new(v.trim()).exists() => {
                            details.push(format!("{}:InstallationFolder={}", label, v.trim()));
                        }
                        Ok(v) => issues.push(format!(
                            "{}:InstallationFolder points to missing path '{}'",
                            label, v
                        )),
                        Err(_) => issues.push(format!("{}:InstallationFolder missing", label)),
                    }
                    match key.get_value::<String, _>("ProductVersion") {
                        Ok(v) if !v.trim().is_empty() && !v.contains("{{") => {
                            details.push(format!("{}:ProductVersion={}", label, v.trim()));
                        }
                        Ok(v) => issues.push(format!("{}:ProductVersion invalid '{}'", label, v)),
                        Err(_) => issues.push(format!("{}:ProductVersion missing", label)),
                    }
                }
                Err(_) => issues.push(format!("{}:{} missing", label, REG_WINDOWS_SDKS_V10)),
            }
        }

        let passed = issues.is_empty();
        SmokeTestCheckResult {
            id: "windows_kits_dual_reg".to_string(),
            label: "Windows Kits 10 Dual Registry".to_string(),
            passed,
            output: if passed {
                details.join("; ")
            } else {
                issues.join("; ")
            },
            exit_code: None,
            repairable: true,
        }
    }

    #[cfg(not(target_os = "windows"))]
    SmokeTestCheckResult {
        id: "windows_kits_dual_reg".to_string(),
        label: "Windows Kits 10 Dual Registry".to_string(),
        passed: false,
        output: "Windows Kits registry check is only supported on Windows".to_string(),
        exit_code: None,
        repairable: true,
    }
}

fn smoke_check_rustc_link() -> SmokeTestCheckResult {
    let guard = match make_temp_smoke_dir() {
        Ok(g) => g,
        Err(err) => {
            return SmokeTestCheckResult {
                id: "rustc_link_smoke".to_string(),
                label: "rustc Compile & Link (kernel32.lib)".to_string(),
                passed: false,
                output: err,
                exit_code: None,
                repairable: true,
            };
        }
    };

    let src = guard.0.join("main.rs");
    let exe_name = if cfg!(target_os = "windows") {
        "smoke_test.exe"
    } else {
        "smoke_test"
    };
    let out_bin = guard.0.join(exe_name);

    if let Err(e) = std::fs::write(&src, "fn main() {}\n") {
        return SmokeTestCheckResult {
            id: "rustc_link_smoke".to_string(),
            label: "rustc Compile & Link (kernel32.lib)".to_string(),
            passed: false,
            output: format!("Failed to write temp main.rs: {}", e),
            exit_code: None,
            repairable: true,
        };
    }

    let mut cmd = Command::new("rustc");
    cmd.arg(&src).arg("-o").arg(&out_bin);

    match spawn_and_wait(&mut cmd, Duration::from_secs(RUSTC_SMOKE_TIMEOUT_SECS)) {
        Ok(out) => {
            let passed = out.succeeded() && out_bin.exists();
            let output = if out.timed_out {
                format!("rustc smoke test timed out after {}s", RUSTC_SMOKE_TIMEOUT_SECS)
            } else if passed {
                "Compiled and linked fn main(){} successfully offline".to_string()
            } else {
                let detail = out.combined_trimmed();
                if detail.is_empty() {
                    format!("rustc failed with exit code {:?}", out.exit_code)
                } else {
                    detail.lines().take(10).collect::<Vec<_>>().join("\n")
                }
            };
            SmokeTestCheckResult {
                id: "rustc_link_smoke".to_string(),
                label: "rustc Compile & Link (kernel32.lib)".to_string(),
                passed,
                output,
                exit_code: out.exit_code,
                repairable: true,
            }
        }
        Err(e) => SmokeTestCheckResult {
            id: "rustc_link_smoke".to_string(),
            label: "rustc Compile & Link (kernel32.lib)".to_string(),
            passed: false,
            output: format!("Failed to invoke rustc: {}", e),
            exit_code: None,
            repairable: true,
        },
    }
    // `guard` drops here and removes the temp directory unconditionally.
}

fn smoke_check_flutter_env() -> SmokeTestCheckResult {
    let mut issues = Vec::new();
    let mut ok_parts = Vec::new();

    if let Some(android_home) = std::env::var_os("ANDROID_HOME")
        .or_else(|| std::env::var_os("ANDROID_SDK_ROOT"))
        .filter(|v| !v.is_empty())
    {
        let p = PathBuf::from(&android_home);
        if p.exists() {
            ok_parts.push(format!("ANDROID_HOME={}", p.display()));
        } else {
            issues.push(format!("ANDROID_HOME does not exist: {}", p.display()));
        }
    } else {
        ok_parts.push("ANDROID_HOME unset".to_string());
    }

    if let Some(java_home) = std::env::var_os("JAVA_HOME").filter(|v| !v.is_empty()) {
        let p = PathBuf::from(&java_home);
        if p.exists() {
            ok_parts.push(format!("JAVA_HOME={}", p.display()));
        } else {
            issues.push(format!("JAVA_HOME does not exist: {}", p.display()));
        }
    } else {
        ok_parts.push("JAVA_HOME unset".to_string());
    }

    let passed = issues.is_empty();
    SmokeTestCheckResult {
        id: "flutter_env_paths".to_string(),
        label: "Flutter ANDROID_HOME / JAVA_HOME".to_string(),
        passed,
        output: if passed {
            ok_parts.join("; ")
        } else {
            issues.join("; ")
        },
        exit_code: None,
        repairable: false,
    }
}

fn parse_flutter_doctor_sections(output: &str) -> Vec<SmokeTestCheckResult> {
    let mut results = Vec::new();
    let mut current_status: Option<char> = None;
    let mut current_label = String::new();
    let mut current_lines: Vec<String> = Vec::new();

    let flush = |results: &mut Vec<SmokeTestCheckResult>,
                 status: &mut Option<char>,
                 label: &mut String,
                 lines: &mut Vec<String>| {
        let Some(ch) = status.take() else {
            return;
        };
        let clean_label = label.trim().to_string();
        if clean_label.is_empty() {
            return;
        }
        let passed = ch == '√' || ch == '✓';
        let slug = clean_label
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() {
                    c.to_ascii_lowercase()
                } else {
                    '_'
                }
            })
            .collect::<String>();
        let lower_all = format!("{} {}", clean_label, lines.join(" ")).to_ascii_lowercase();
        let repairable = !passed
            && (lower_all.contains("android_home")
                || lower_all.contains("java_home")
                || lower_all.contains("jdk")
                || lower_all.contains("path")
                || lower_all.contains("safe.directory")
                || lower_all.contains("flutter config")
                || lower_all.contains("android-sdk")
                || lower_all.contains("studio"));
        let summary = if lines.is_empty() {
            format!("[{}] {}", ch, clean_label)
        } else {
            lines.iter().take(4).cloned().collect::<Vec<_>>().join("\n")
        };
        results.push(SmokeTestCheckResult {
            id: format!("flutter_doctor_{}", slug.trim_matches('_')),
            label: format!("flutter doctor: {}", clean_label),
            passed,
            output: summary,
            exit_code: Some(if passed { 0 } else { 1 }),
            repairable,
        });
        label.clear();
        lines.clear();
    };

    for raw in output.lines() {
        let trimmed = raw.trim();
        let header = trimmed
            .strip_prefix("[√] ")
            .map(|r| ('√', r))
            .or_else(|| trimmed.strip_prefix("[✓] ").map(|r| ('✓', r)))
            .or_else(|| trimmed.strip_prefix("[!] ").map(|r| ('!', r)))
            .or_else(|| trimmed.strip_prefix("[✗] ").map(|r| ('✗', r)))
            .or_else(|| trimmed.strip_prefix("[X] ").map(|r| ('X', r)));
        if let Some((ch, rest)) = header {
            flush(
                &mut results,
                &mut current_status,
                &mut current_label,
                &mut current_lines,
            );
            current_status = Some(ch);
            current_label = rest.split(" (").next().unwrap_or(rest).trim().to_string();
        } else if current_status.is_some() && !trimmed.is_empty() {
            current_lines.push(trimmed.to_string());
        }
    }
    flush(
        &mut results,
        &mut current_status,
        &mut current_label,
        &mut current_lines,
    );
    results
}

pub fn smoke_check_flutter_doctor() -> Vec<SmokeTestCheckResult> {
    let mut checks = Vec::new();
    let empty_roots = HashMap::new();
    let flutter_root = find_flutter_root_auto(&empty_roots);
    let android_home = find_android_sdk_auto(&empty_roots);
    let studio_dir = find_android_studio_dir_auto(&empty_roots);
    let java_home = find_java_home_auto(&empty_roots, studio_dir.as_deref());

    checks.push(cli_smoke_check(
        "flutter_version",
        "Flutter Version",
        "flutter",
        &["--version"],
        true,
    ));
    checks.push(cli_smoke_check(
        "flutter_git_version",
        "Git CLI (required by Flutter)",
        "git",
        &["--version"],
        false,
    ));

    // Check git dubious ownership on Flutter SDK root
    if let Some(ref root) = flutter_root {
        let mut git_cmd = Command::new("git");
        git_cmd.args(["-C", &root.to_string_lossy(), "rev-parse", "--short", "HEAD"]);
        match spawn_and_wait(&mut git_cmd, Duration::from_secs(10)) {
            Ok(out) => {
                let combined = out.combined_trimmed();
                let dubious = combined.to_ascii_lowercase().contains("dubious ownership");
                checks.push(SmokeTestCheckResult {
                    id: "flutter_safe_directory".to_string(),
                    label: "Flutter Git safe.directory".to_string(),
                    passed: out.succeeded() && !dubious,
                    output: if out.succeeded() && !dubious {
                        format!("Git trusts Flutter SDK ({})", combined)
                    } else {
                        combined
                    },
                    exit_code: out.exit_code,
                    repairable: true,
                });
            }
            Err(e) => checks.push(SmokeTestCheckResult {
                id: "flutter_safe_directory".to_string(),
                label: "Flutter Git safe.directory".to_string(),
                passed: false,
                output: format!("Failed to verify git trust: {}", e),
                exit_code: None,
                repairable: true,
            }),
        }
    }

    // Check Android SDK contents (platforms + build-tools + adb.exe)
    if let Some(ref sdk) = android_home {
        let has_platforms = sdk.join("platforms").is_dir() && dir_is_non_empty(&sdk.join("platforms"));
        let has_bt = sdk.join("build-tools").is_dir() && dir_is_non_empty(&sdk.join("build-tools"));
        let adb_name = if cfg!(target_os = "windows") { "adb.exe" } else { "adb" };
        let has_adb = sdk.join("platform-tools").join(adb_name).is_file();
        let passed = has_platforms && has_bt && has_adb;
        checks.push(SmokeTestCheckResult {
            id: "flutter_android_sdk".to_string(),
            label: "Android SDK (platforms/build-tools/adb)".to_string(),
            passed,
            output: format!(
                "{} (platforms={}, build-tools={}, adb={})",
                sdk.display(),
                has_platforms,
                has_bt,
                has_adb
            ),
            exit_code: None,
            repairable: !passed,
        });

        let lic = sdk.join("licenses");
        let lic_ok = lic.is_dir() && dir_is_non_empty(&lic);
        checks.push(SmokeTestCheckResult {
            id: "flutter_android_licenses".to_string(),
            label: "Android SDK Licenses".to_string(),
            passed: lic_ok,
            output: if lic_ok {
                format!("Licenses present in {}", lic.display())
            } else {
                "Missing licenses — run `flutter doctor --android-licenses` interactively".to_string()
            },
            exit_code: None,
            repairable: false,
        });
    } else {
        checks.push(SmokeTestCheckResult {
            id: "flutter_android_sdk".to_string(),
            label: "Android SDK (platforms/build-tools/adb)".to_string(),
            passed: false,
            output: "ANDROID_HOME not found or missing platforms/build-tools/platform-tools".to_string(),
            exit_code: None,
            repairable: true,
        });
    }

    // Check Java / Android Studio JBR
    if let Some(ref jdk) = java_home {
        let java_bin = jdk.join("bin").join(if cfg!(target_os = "windows") {
            "java.exe"
        } else {
            "java"
        });
        let mut jcmd = Command::new(&java_bin);
        jcmd.arg("-version");
        match spawn_and_wait(&mut jcmd, Duration::from_secs(10)) {
            Ok(out) => checks.push(SmokeTestCheckResult {
                id: "flutter_java_jbr".to_string(),
                label: "Java / Android Studio JBR".to_string(),
                passed: out.succeeded(),
                output: format!(
                    "{}\n{}",
                    jdk.display(),
                    out.combined_trimmed().lines().next().unwrap_or("")
                ),
                exit_code: out.exit_code,
                repairable: true,
            }),
            Err(e) => checks.push(SmokeTestCheckResult {
                id: "flutter_java_jbr".to_string(),
                label: "Java / Android Studio JBR".to_string(),
                passed: false,
                output: format!("Failed to run {}: {}", java_bin.display(), e),
                exit_code: None,
                repairable: true,
            }),
        }
    } else {
        checks.push(SmokeTestCheckResult {
            id: "flutter_java_jbr".to_string(),
            label: "Java / Android Studio JBR".to_string(),
            passed: false,
            output: "JAVA_HOME / Android Studio JBR not found".to_string(),
            exit_code: None,
            repairable: true,
        });
    }

    // Check PUB_CACHE
    let pub_cache = std::env::var_os("PUB_CACHE")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("LOCALAPPDATA").map(|l| PathBuf::from(l).join("Pub").join("Cache")));
    let pub_ok = pub_cache.as_ref().is_some_and(|p| p.is_dir());
    checks.push(SmokeTestCheckResult {
        id: "flutter_pub_cache".to_string(),
        label: "Flutter Pub Cache".to_string(),
        passed: pub_ok,
        output: pub_cache
            .map(|p| format!("{}", p.display()))
            .unwrap_or_else(|| "PUB_CACHE not found".to_string()),
        exit_code: None,
        repairable: true,
    });

    // Run real `flutter doctor -v` (25s timeout, analytics suppressed)
    let flutter_exe = flutter_root
        .as_ref()
        .map(|r| {
            r.join("bin").join(if cfg!(target_os = "windows") {
                "flutter.bat"
            } else {
                "flutter"
            })
        })
        .unwrap_or_else(|| PathBuf::from(if cfg!(target_os = "windows") { "flutter.bat" } else { "flutter" }));
    let mut doc_cmd = Command::new(&flutter_exe);
    doc_cmd.args(["doctor", "-v"]);
    doc_cmd.env("FLUTTER_SUPPRESS_ANALYTICS", "true");
    if let Ok(out) = spawn_and_wait(&mut doc_cmd, Duration::from_secs(25)) {
        let parsed = parse_flutter_doctor_sections(&out.combined_trimmed());
        if !parsed.is_empty() {
            checks.extend(parsed);
        }
    }

    checks
}

/// Runs real, offline-safe smoke tests for the given recipe IDs.
/// For `rust_cargo` / `visual_studio` / `cpp_toolchain`, verifies `vswhere.exe`,
/// dual-view Windows Kits 10 registry keys, and runs a temp `rustc` compile+link
/// test of `fn main(){}` (cleaned up immediately afterward).
pub fn run_real_smoke_tests(recipe_ids: &[String]) -> Vec<SmokeTestCheckResult> {
    let mut seen = HashSet::new();
    let mut results = Vec::new();
    let mut checked_native_toolchain = false;
    let mut checked_flutter_ecosystem = false;

    for raw in recipe_ids {
        let id = raw.trim().to_ascii_lowercase();
        if id.is_empty() || !seen.insert(id.clone()) {
            continue;
        }

        match id.as_str() {
            "rust_cargo" | "visual_studio" | "cpp_toolchain" => {
                if !checked_native_toolchain {
                    checked_native_toolchain = true;
                    results.push(smoke_check_vswhere());
                    results.push(smoke_check_windows_kits_dual_reg());
                    results.push(smoke_check_rustc_link());
                }
            }
            "python" => {
                results.push(cli_smoke_check(
                    "python_version",
                    "Python Version",
                    "python",
                    &["--version"],
                    false,
                ));
                results.push(cli_smoke_check(
                    "python_pip_version",
                    "Python pip Version",
                    "python",
                    &["-m", "pip", "--version"],
                    false,
                ));
            }
            "node_nodered" => {
                results.push(cli_smoke_check(
                    "node_version",
                    "Node.js Version",
                    "node",
                    &["-v"],
                    false,
                ));
                results.push(cli_smoke_check(
                    "npm_version",
                    "npm Version",
                    "npm",
                    &["-v"],
                    false,
                ));
            }
            "flutter" | "android_sdk" | "android_studio" => {
                if !checked_flutter_ecosystem {
                    checked_flutter_ecosystem = true;
                    results.push(smoke_check_flutter_env());
                    results.extend(smoke_check_flutter_doctor());
                }
            }
            "dotnet" => {
                results.push(cli_smoke_check(
                    "dotnet_version",
                    ".NET CLI Version",
                    "dotnet",
                    &["--version"],
                    false,
                ));
            }
            "java_jdk" => {
                results.push(cli_smoke_check(
                    "java_version",
                    "Java Version",
                    "java",
                    &["-version"],
                    false,
                ));
            }
            "golang" => {
                results.push(cli_smoke_check(
                    "go_version",
                    "Go Version",
                    "go",
                    &["version"],
                    false,
                ));
            }
            _ => {}
        }
    }

    results
}

// ---------------------------------------------------------------------------
// Visual Studio `.vsconfig` Detection & Direct Installer Launch (v2.2.0)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VsInstallerInstance {
    pub installation_path: String,
    pub display_name: String,
    pub installation_version: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VsInstallerStatus {
    pub installed: bool,
    pub installer_path: Option<String>,
    pub instances: Vec<VsInstallerInstance>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VsConfigApplyResult {
    pub launched: bool,
    pub installer_path: String,
    pub vsconfig_path: String,
    pub command_preview: String,
    pub error: Option<String>,
}

/// Validates `.vsconfig` JSON size and structure (must contain a non-empty `components` array of strings).
pub fn validate_vsconfig_json(raw: &str) -> Result<usize, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(".vsconfig JSON is empty.".to_string());
    }
    if trimmed.len() > 512 * 1024 {
        return Err(".vsconfig JSON exceeds the 512 KB safety limit.".to_string());
    }
    let val: serde_json::Value = serde_json::from_str(trimmed)
        .map_err(|e| format!("Invalid .vsconfig JSON: {}", e))?;
    let obj = val
        .as_object()
        .ok_or_else(|| ".vsconfig root must be a JSON object.".to_string())?;
    let comps = obj
        .get("components")
        .and_then(|v| v.as_array())
        .ok_or_else(|| ".vsconfig is missing a 'components' array.".to_string())?;
    if comps.is_empty() {
        return Err(".vsconfig contains zero components to install.".to_string());
    }
    let valid_count = comps
        .iter()
        .filter_map(|c| c.as_str())
        .filter(|s| {
            let t = s.trim();
            !t.is_empty() && !t.chars().any(|ch| ch.is_control())
        })
        .count();
    if valid_count != comps.len() {
        return Err(".vsconfig contains invalid component entries.".to_string());
    }
    Ok(valid_count)
}

pub fn detect_vs_installer_status() -> VsInstallerStatus {
    let mut installer_path: Option<PathBuf> = None;
    let mut vswhere_path: Option<PathBuf> = None;

    for env_key in ["ProgramFiles(x86)", "ProgramFiles"] {
        if let Ok(base) = std::env::var(env_key) {
            let dir = PathBuf::from(base)
                .join("Microsoft Visual Studio")
                .join("Installer");
            let inst = dir.join("vs_installer.exe");
            if installer_path.is_none() && inst.is_file() {
                installer_path = Some(inst);
            }
            let vsw = dir.join("vswhere.exe");
            if vswhere_path.is_none() && vsw.is_file() {
                vswhere_path = Some(vsw);
            }
        }
    }

    let mut instances = Vec::new();
    if let Some(vsw) = vswhere_path {
        let mut cmd = Command::new(&vsw);
        cmd.args(["-all", "-format", "json"]);
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        if let Ok(out) = cmd.output() {
            if out.status.success() {
                if let Ok(arr) = serde_json::from_slice::<Vec<serde_json::Value>>(&out.stdout) {
                    for item in arr {
                        let path = item
                            .get("installationPath")
                            .and_then(|v| v.as_str())
                            .unwrap_or_default()
                            .trim()
                            .to_string();
                        if path.is_empty() {
                            continue;
                        }
                        let name = item
                            .get("displayName")
                            .and_then(|v| v.as_str())
                            .unwrap_or("Visual Studio")
                            .to_string();
                        let version = item
                            .get("installationVersion")
                            .and_then(|v| v.as_str())
                            .unwrap_or_default()
                            .to_string();
                        instances.push(VsInstallerInstance {
                            installation_path: path,
                            display_name: name,
                            installation_version: version,
                        });
                    }
                }
            }
        }
    }

    VsInstallerStatus {
        installed: installer_path.is_some(),
        installer_path: installer_path.map(|p| p.to_string_lossy().to_string()),
        instances,
    }
}

pub fn apply_vsconfig_workload(
    vsconfig_json: &str,
    install_path: Option<&str>,
    passive: bool,
) -> Result<VsConfigApplyResult, String> {
    let _count = validate_vsconfig_json(vsconfig_json)?;
    let status = detect_vs_installer_status();
    let Some(installer_path) = status.installer_path else {
        return Err(
            "Visual Studio Installer (vs_installer.exe) was not found on this machine. Install Visual Studio first or export the .vsconfig file."
                .to_string(),
        );
    };

    if let Some(ip) = install_path.map(str::trim).filter(|s| !s.is_empty()) {
        if ip.chars().any(|c| c.is_control()) || !Path::new(ip).is_dir() {
            return Err(format!("Selected Visual Studio install path does not exist: '{}'", ip));
        }
    }

    let cfg_dir = std::env::temp_dir().join("CloneBoxVsConfig");
    std::fs::create_dir_all(&cfg_dir)
        .map_err(|e| format!("Failed creating temp vsconfig folder: {}", e))?;
    let cfg_path = cfg_dir.join(format!("clonebox-{}.vsconfig", uuid::Uuid::new_v4()));
    std::fs::write(&cfg_path, vsconfig_json.trim())
        .map_err(|e| format!("Failed writing .vsconfig temp file: {}", e))?;

    let mut args: Vec<String> = vec!["modify".to_string()];
    if let Some(ip) = install_path.map(str::trim).filter(|s| !s.is_empty()) {
        args.push("--installPath".to_string());
        args.push(ip.to_string());
    } else {
        args.push("--all".to_string());
    }
    args.push("--config".to_string());
    args.push(cfg_path.to_string_lossy().to_string());
    args.push("--norestart".to_string());
    if passive {
        args.push("--passive".to_string());
    }

    let preview = format!("\"{}\" {}", installer_path, args.join(" "));
    let spawn_res = Command::new(&installer_path).args(&args).spawn();
    match spawn_res {
        Ok(_) => Ok(VsConfigApplyResult {
            launched: true,
            installer_path,
            vsconfig_path: cfg_path.to_string_lossy().to_string(),
            command_preview: preview,
            error: None,
        }),
        Err(e) => Ok(VsConfigApplyResult {
            launched: false,
            installer_path,
            vsconfig_path: cfg_path.to_string_lossy().to_string(),
            command_preview: preview,
            error: Some(format!("Failed launching Visual Studio Installer: {}", e)),
        }),
    }
}

// ---------------------------------------------------------------------------
// Unit Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn make_unit_temp_dir(tag: &str) -> TempDirGuard {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "clonebox_contracts_test_{}_{}_{}",
            tag,
            std::process::id(),
            nanos
        ));
        std::fs::create_dir_all(&dir).expect("create temp test dir");
        TempDirGuard(dir)
    }

    fn create_fake_sdk(kits_root: &Path, version: &str, with_kernel32: bool) {
        let dir = kits_root.join("Lib").join(version).join("um").join("x64");
        std::fs::create_dir_all(&dir).expect("create fake sdk dir");
        if with_kernel32 {
            std::fs::write(dir.join("kernel32.lib"), b"fake").expect("write kernel32.lib");
        }
    }

    #[test]
    fn sdk_version_detection_picks_highest_numeric_with_kernel32() {
        let tmp = make_unit_temp_dir("sdk_pick");
        create_fake_sdk(&tmp.0, "10.0.9999.0", true);
        create_fake_sdk(&tmp.0, "10.0.19041.0", true);
        create_fake_sdk(&tmp.0, "10.0.22621.0", true);
        // Higher version number, but missing kernel32.lib -> must be ignored
        create_fake_sdk(&tmp.0, "10.0.26100.0", false);
        // Non-numeric suffix -> must be ignored
        create_fake_sdk(&tmp.0, "10.0.29999.0-preview", true);
        // Case-insensitive folder/file check
        let ci_dir = tmp.0.join("Lib").join("10.0.22631.0").join("UM").join("X64");
        std::fs::create_dir_all(&ci_dir).expect("create ci sdk dir");
        std::fs::write(ci_dir.join("Kernel32.LIB"), b"fake").expect("write Kernel32.LIB");

        let picked = detect_latest_win10_sdk_version(&tmp.0);
        assert_eq!(
            picked,
            Some(("10.0.22631.0".to_string(), "10.0.22631".to_string()))
        );
    }

    #[test]
    fn sdk_version_detection_returns_none_when_incomplete() {
        let tmp = make_unit_temp_dir("sdk_none");
        create_fake_sdk(&tmp.0, "10.0.22621.0", false);
        assert_eq!(detect_latest_win10_sdk_version(&tmp.0), None);
    }

    #[test]
    fn token_expansion_replaces_when_sdk_present_and_preserves_when_missing() {
        let tmp = make_unit_temp_dir("token_expand");
        let raw = format!("v={}", TOKEN_LATEST_WIN10_SDK_VERSION);
        assert_eq!(expand_contract_tokens(&raw, Some(&tmp.0)), raw);

        create_fake_sdk(&tmp.0, "10.0.22621.0", true);
        assert_eq!(expand_contract_tokens(&raw, Some(&tmp.0)), "v=10.0.22621");

        let plain = "no-tokens-here";
        assert_eq!(expand_contract_tokens(plain, Some(&tmp.0)), plain);
    }

    #[test]
    fn default_contracts_for_vs_and_rust_deduplicate_and_merge() {
        let recipes = vec![
            "visual_studio".to_string(),
            "rust_cargo".to_string(),
            "databases".to_string(),
            "gamedev".to_string(),
        ];
        let mut roots = HashMap::new();
        roots.insert("kits_root".to_string(), r"D:\Windows Kits\10".to_string());

        let contracts = build_default_contracts_for_recipes(&recipes, &roots);

        let com_count = contracts
            .iter()
            .filter(|c| matches!(c, OsContract::ComRegister { .. }))
            .count();
        assert_eq!(com_count, 2, "expected exactly x64 and x86 COM contracts");

        let reg_count = contracts
            .iter()
            .filter(|c| matches!(c, OsContract::RegistryDualWrite { .. }))
            .count();
        assert_eq!(reg_count, 2, "expected KitsRoot10 and SDK v10.0 dual-write");

        let has_custom_root = contracts.iter().any(|c| match c {
            OsContract::RegistryDualWrite {
                subkey_path,
                values,
            } => {
                subkey_path == REG_WINDOWS_KITS_ROOTS
                    && values.iter().any(|v| v.value == r"D:\Windows Kits\10\")
            }
            _ => false,
        });
        assert!(has_custom_root, "custom kits_root should be preserved");

        let has_token = contracts.iter().any(|c| match c {
            OsContract::RegistryDualWrite {
                subkey_path,
                values,
            } => {
                subkey_path == REG_WINDOWS_SDKS_V10
                    && values
                        .iter()
                        .any(|v| v.name == "ProductVersion" && v.value == TOKEN_LATEST_WIN10_SDK_VERSION)
            }
            _ => false,
        });
        assert!(has_token, "ProductVersion must use SDK version token");

        let vc64 = contracts.iter().find_map(|c| match c {
            OsContract::RuntimePrereqCheck {
                runtime_id,
                required_for,
                ..
            } if runtime_id == "vc_redist_x64" => Some(required_for.clone()),
            _ => None,
        });
        let vc64 = vc64.expect("expected vc_redist_x64 prereq");
        for r in ["visual_studio", "rust_cargo", "databases", "gamedev"] {
            assert!(vc64.contains(&r.to_string()), "missing {} in {:?}", r, vc64);
        }

        let has_dotnet = contracts.iter().any(|c| {
            matches!(
                c,
                OsContract::RuntimePrereqCheck { runtime_id, .. } if runtime_id == "dotnet_runtime"
            )
        });
        assert!(has_dotnet, "gamedev should require dotnet_runtime");
    }

    #[test]
    fn serde_round_trip_camel_case_fields_and_snake_case_kind() {
        let items = vec![
            OsContract::ComRegister {
                dll_path: DEFAULT_VS_SETUP_X64_DLL.to_string(),
                arch: "x64".to_string(),
            },
            OsContract::RegistryDualWrite {
                subkey_path: REG_WINDOWS_SDKS_V10.to_string(),
                values: vec![RegistryContractValue {
                    name: "ProductVersion".to_string(),
                    value: TOKEN_LATEST_WIN10_SDK_VERSION.to_string(),
                    value_type: "sz".to_string(),
                }],
            },
            OsContract::WindowsServiceRegister {
                service_name: "postgresql-x64-16".to_string(),
                display_name: "PostgreSQL 16".to_string(),
                bin_path: r"C:\Program Files\PostgreSQL\16\bin\pg_ctl.exe".to_string(),
                data_dir: Some(r"D:\pgdata".to_string()),
                start_type: Some("auto".to_string()),
            },
            OsContract::RuntimePrereqCheck {
                runtime_id: "vc_redist_x64".to_string(),
                label: "VC++ Redist (x64)".to_string(),
                required_for: vec!["rust_cargo".to_string()],
            },
        ];

        let json = serde_json::to_string(&items).expect("serialize OsContract vec");
        assert!(json.contains("\"kind\":\"com_register\""));
        assert!(json.contains("\"dllPath\""));
        assert!(json.contains("\"kind\":\"registry_dual_write\""));
        assert!(json.contains("\"subkeyPath\""));
        assert!(json.contains("\"valueType\""));
        assert!(json.contains("\"kind\":\"windows_service_register\""));
        assert!(json.contains("\"serviceName\""));
        assert!(json.contains("\"binPath\""));
        assert!(json.contains("\"dataDir\""));
        assert!(json.contains("\"startType\""));
        assert!(json.contains("\"kind\":\"runtime_prereq_check\""));
        assert!(json.contains("\"runtimeId\""));
        assert!(json.contains("\"requiredFor\""));

        let decoded: Vec<OsContract> = serde_json::from_str(&json).expect("deserialize OsContract");
        assert_eq!(decoded, items);

        let report = ContractApplyReport {
            applied: 1,
            failed: 0,
            skipped: 1,
            items: vec![ContractApplyItemResult {
                contract_kind: "com_register".to_string(),
                target: "foo.dll (x64)".to_string(),
                success: true,
                skipped: false,
                message: "ok".to_string(),
            }],
            warnings: vec![],
        };
        let rjson = serde_json::to_string(&report).expect("serialize report");
        assert!(rjson.contains("\"contractKind\""));
        let rdec: ContractApplyReport = serde_json::from_str(&rjson).expect("deserialize report");
        assert_eq!(rdec, report);

        let check = SmokeTestCheckResult {
            id: "rustc_link_smoke".to_string(),
            label: "rustc".to_string(),
            passed: true,
            output: "ok".to_string(),
            exit_code: Some(0),
            repairable: true,
        };
        let cjson = serde_json::to_string(&check).expect("serialize smoke check");
        assert!(cjson.contains("\"exitCode\":0"));
        let cdec: SmokeTestCheckResult =
            serde_json::from_str(&cjson).expect("deserialize smoke check");
        assert_eq!(cdec, check);
    }

    #[test]
    fn normalize_hklm_subkey_strips_prefixes() {
        assert_eq!(
            normalize_hklm_subkey(r"HKLM\SOFTWARE\Microsoft\Windows Kits\Installed Roots"),
            r"SOFTWARE\Microsoft\Windows Kits\Installed Roots"
        );
        assert_eq!(
            normalize_hklm_subkey(r"HKEY_LOCAL_MACHINE\SOFTWARE\Foo"),
            r"SOFTWARE\Foo"
        );
        assert_eq!(normalize_hklm_subkey(r"\SOFTWARE\Bar"), r"SOFTWARE\Bar");
    }

    #[test]
    fn python_venv_launcher_shebang_patch_rewrites_synthetic_exe() {
        let tmp = make_unit_temp_dir("venv_launcher");
        let scripts = tmp.0.join("Scripts");
        std::fs::create_dir_all(&scripts).expect("create Scripts");
        let exe_path = scripts.join("pip.exe");
        let payload = b"MZ\x90\x00FAKE_LAUNCHER_HEADER#!C:\\Users\\Alice\\Python311\\python.exe\r\nPK\x03\x04ZIPDATA";
        std::fs::write(&exe_path, payload).expect("write synthetic exe");

        let count = repair_python_venv_launchers(
            &tmp.0,
            Some(r"C:\Users\Alice\Python311\python.exe"),
            Path::new(r"D:\Dev\Py312\python.exe"),
        )
        .expect("patch launcher");
        assert_eq!(count, 1);

        let updated = std::fs::read(&exe_path).expect("read patched exe");
        assert!(find_byte_subslice(&updated, b"#!D:\\Dev\\Py312\\python.exe\r\n").is_some());
        assert!(find_byte_subslice(&updated, b"PK\x03\x04ZIPDATA").is_some());
    }

    #[test]
    fn flutter_doctor_section_parser_classifies_checks_and_repairability() {
        let sample = "\
[√] Flutter (Channel stable, 3.24.0, on Microsoft Windows)\n\
    • Flutter version 3.24.0 at C:\\src\\flutter\n\
[!] Android toolchain - develop for Android devices (Android SDK version 34.0.0)\n\
    • ANDROID_HOME = C:\\Android\\Sdk\n\
    ! Some Android licenses not accepted.\n\
[✗] Visual Studio - develop Windows apps\n\
    ✗ Visual Studio not installed\n";
        let checks = parse_flutter_doctor_sections(sample);
        assert_eq!(checks.len(), 3);
        assert!(checks[0].passed);
        assert!(!checks[1].passed);
        assert!(checks[1].repairable);
        assert!(!checks[2].passed);
    }

    #[test]
    fn validate_vsconfig_json_enforces_structure_and_non_empty_components() {
        assert_eq!(
            validate_vsconfig_json(
                r#"{"version":"1.0","components":["Microsoft.VisualStudio.Workload.NativeDesktop"]}"#
            )
            .unwrap(),
            1
        );
        assert!(validate_vsconfig_json("").is_err());
        assert!(validate_vsconfig_json(r#"{"version":"1.0","components":[]}"#).is_err());
        assert!(validate_vsconfig_json(r#"{"version":"1.0"}"#).is_err());
    }
}
