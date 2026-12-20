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

/// Re-applies default contracts for `recipe_ids` plus any `custom_contracts`
/// without re-extracting an archive.
pub fn auto_repair_os_contracts(
    recipe_ids: &[String],
    custom_contracts: &[OsContract],
    kits_root: Option<&Path>,
) -> ContractApplyReport {
    let mut install_roots = HashMap::new();
    if let Some(root) = kits_root {
        install_roots.insert(
            "kits_root_10".to_string(),
            root.to_string_lossy().into_owned(),
        );
    }

    let mut merged = build_default_contracts_for_recipes(recipe_ids, &install_roots);
    for c in custom_contracts {
        if !merged.contains(c) {
            merged.push(c.clone());
        }
    }

    apply_os_contracts(&merged, kits_root, false)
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

/// Runs real, offline-safe smoke tests for the given recipe IDs.
/// For `rust_cargo` / `visual_studio` / `cpp_toolchain`, verifies `vswhere.exe`,
/// dual-view Windows Kits 10 registry keys, and runs a temp `rustc` compile+link
/// test of `fn main(){}` (cleaned up immediately afterward).
pub fn run_real_smoke_tests(recipe_ids: &[String]) -> Vec<SmokeTestCheckResult> {
    let mut seen = HashSet::new();
    let mut results = Vec::new();
    let mut checked_native_toolchain = false;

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
            "flutter" => {
                results.push(cli_smoke_check(
                    "flutter_version",
                    "Flutter Version",
                    "flutter",
                    &["--version"],
                    false,
                ));
                results.push(smoke_check_flutter_env());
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
}
