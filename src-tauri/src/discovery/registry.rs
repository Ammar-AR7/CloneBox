use crate::models::{AppCategory, EnvVarEntry, InstalledApp, RegistryEntry};
use base64::{engine::general_purpose::STANDARD as BASE64_STANDARD, Engine as _};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RegistryValueDump {
    pub name: String,
    pub reg_type: String,
    pub data_base64: String,
    pub string_value: Option<String>,
    pub dword_value: Option<u32>,
    pub qword_value: Option<u64>,
    pub multi_strings: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RegistryKeyDump {
    pub hive: String,
    pub key_path: String,
    pub values: Vec<RegistryValueDump>,
    pub subkeys: Vec<RegistryKeyDump>,
}

/// Normalize hive aliases (`HKCU`, `HKEY_CURRENT_USER`, etc.) into canonical short form.
pub fn normalize_hive_name(hive: &str) -> Result<&'static str, String> {
    match hive.trim().to_ascii_uppercase().as_str() {
        "HKCU" | "HKEY_CURRENT_USER" => Ok("HKCU"),
        "HKLM" | "HKEY_LOCAL_MACHINE" => Ok("HKLM"),
        "HKCR" | "HKEY_CLASSES_ROOT" => Ok("HKCR"),
        "HKU" | "HKEY_USERS" => Ok("HKU"),
        other => Err(format!("Unsupported registry hive: {}", other)),
    }
}

/// Split a full key string like `HKCU\Software\Foo` into `(hive, subkey)`.
pub fn split_hive_and_path(full_key: &str) -> Result<(&'static str, String), String> {
    let trimmed = full_key.trim().replace('/', "\\");
    let mut parts = trimmed.splitn(2, '\\');
    let hive_raw = parts.next().unwrap_or_default();
    let subkey = parts.next().unwrap_or_default().trim_matches('\\').to_string();
    let hive = normalize_hive_name(hive_raw)?;
    Ok((hive, subkey))
}

fn apply_replacements(input: &str, replacements: &[(String, String)]) -> String {
    let mut out = input.to_string();
    for (from, to) in replacements {
        if !from.is_empty() && from != to {
            out = out.replace(from, to);
            // Also handle JSON/double-escaped backslashes or forward-slash variants if present
            let from_fwd = from.replace('\\', "/");
            let to_fwd = to.replace('\\', "/");
            if from_fwd != *from {
                out = out.replace(&from_fwd, &to_fwd);
            }
        }
    }
    out
}

fn encode_utf16_sz(s: &str) -> Vec<u8> {
    let mut bytes = Vec::with_capacity((s.len() + 1) * 2);
    for unit in s.encode_utf16().chain(std::iter::once(0u16)) {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    bytes
}

fn decode_utf16_sz(bytes: &[u8]) -> String {
    let mut units: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    while units.last() == Some(&0) {
        units.pop();
    }
    if let Some(nul_pos) = units.iter().position(|&u| u == 0) {
        units.truncate(nul_pos);
    }
    String::from_utf16_lossy(&units)
}

fn encode_utf16_multi_sz(items: &[String]) -> Vec<u8> {
    let mut bytes = Vec::new();
    for item in items {
        for unit in item.encode_utf16().chain(std::iter::once(0u16)) {
            bytes.extend_from_slice(&unit.to_le_bytes());
        }
    }
    bytes.extend_from_slice(&0u16.to_le_bytes());
    bytes
}

fn decode_utf16_multi_sz(bytes: &[u8]) -> Vec<String> {
    let units: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    let mut out = Vec::new();
    let mut start = 0usize;
    for (idx, &u) in units.iter().enumerate() {
        if u == 0 {
            if idx > start {
                out.push(String::from_utf16_lossy(&units[start..idx]));
            }
            start = idx + 1;
        }
    }
    out
}

/// Guard against deleting root or critical Windows system registry keys.
fn is_protected_registry_path(hive: &str, key_path: &str) -> bool {
    let norm = key_path
        .trim()
        .replace('/', "\\")
        .trim_matches('\\')
        .to_ascii_lowercase();
    if norm.is_empty() {
        return true;
    }
    let protected = [
        "software",
        "software\\microsoft",
        "software\\microsoft\\windows",
        "software\\microsoft\\windows\\currentversion",
        "software\\microsoft\\windows\\currentversion\\uninstall",
        "software\\wow6432node",
        "software\\wow6432node\\microsoft",
        "software\\wow6432node\\microsoft\\windows",
        "software\\wow6432node\\microsoft\\windows\\currentversion",
        "software\\wow6432node\\microsoft\\windows\\currentversion\\uninstall",
        "software\\classes",
        "system",
        "system\\currentcontrolset",
        "system\\currentcontrolset\\control",
        "system\\currentcontrolset\\control\\session manager",
        "system\\currentcontrolset\\control\\session manager\\environment",
        "environment",
    ];
    if protected.contains(&norm.as_str()) {
        return true;
    }
    if hive.eq_ignore_ascii_case("HKLM") && !norm.contains('\\') {
        return true;
    }
    false
}

#[cfg(target_os = "windows")]
fn open_predef_hive(hive: &str) -> Result<winreg::RegKey, String> {
    use winreg::enums::*;
    use winreg::RegKey;
    match normalize_hive_name(hive)? {
        "HKCU" => Ok(RegKey::predef(HKEY_CURRENT_USER)),
        "HKLM" => Ok(RegKey::predef(HKEY_LOCAL_MACHINE)),
        "HKCR" => Ok(RegKey::predef(HKEY_CLASSES_ROOT)),
        "HKU" => Ok(RegKey::predef(HKEY_USERS)),
        other => Err(format!("Unsupported hive: {}", other)),
    }
}

#[cfg(target_os = "windows")]
fn reg_type_to_str(t: &winreg::enums::RegType) -> &'static str {
    use winreg::enums::RegType::*;
    match t {
        REG_NONE => "REG_NONE",
        REG_SZ => "REG_SZ",
        REG_EXPAND_SZ => "REG_EXPAND_SZ",
        REG_BINARY => "REG_BINARY",
        REG_DWORD => "REG_DWORD",
        REG_DWORD_BIG_ENDIAN => "REG_DWORD_BIG_ENDIAN",
        REG_LINK => "REG_LINK",
        REG_MULTI_SZ => "REG_MULTI_SZ",
        REG_RESOURCE_LIST => "REG_RESOURCE_LIST",
        REG_FULL_RESOURCE_DESCRIPTOR => "REG_FULL_RESOURCE_DESCRIPTOR",
        REG_RESOURCE_REQUIREMENTS_LIST => "REG_RESOURCE_REQUIREMENTS_LIST",
        REG_QWORD => "REG_QWORD",
    }
}

#[cfg(target_os = "windows")]
fn str_to_reg_type(s: &str) -> winreg::enums::RegType {
    use winreg::enums::RegType::*;
    match s.trim().to_ascii_uppercase().as_str() {
        "REG_NONE" => REG_NONE,
        "REG_SZ" => REG_SZ,
        "REG_EXPAND_SZ" => REG_EXPAND_SZ,
        "REG_BINARY" => REG_BINARY,
        "REG_DWORD" => REG_DWORD,
        "REG_DWORD_BIG_ENDIAN" => REG_DWORD_BIG_ENDIAN,
        "REG_LINK" => REG_LINK,
        "REG_MULTI_SZ" => REG_MULTI_SZ,
        "REG_RESOURCE_LIST" => REG_RESOURCE_LIST,
        "REG_FULL_RESOURCE_DESCRIPTOR" => REG_FULL_RESOURCE_DESCRIPTOR,
        "REG_RESOURCE_REQUIREMENTS_LIST" => REG_RESOURCE_REQUIREMENTS_LIST,
        "REG_QWORD" => REG_QWORD,
        _ => REG_BINARY,
    }
}

#[cfg(target_os = "windows")]
fn dump_reg_key_recursive(
    root: &winreg::RegKey,
    hive: &str,
    key_path: &str,
    depth: usize,
) -> Result<RegistryKeyDump, String> {
    use winreg::enums::{RegType, KEY_READ};

    const MAX_REG_DEPTH: usize = 24;
    let key = root
        .open_subkey_with_flags(key_path, KEY_READ)
        .map_err(|e| format!("Failed to open {}\\{}: {}", hive, key_path, e))?;

    let mut values = Vec::new();
    for item in key.enum_values() {
        let Ok((name, reg_val)) = item else {
            continue;
        };
        let reg_type = reg_type_to_str(&reg_val.vtype).to_string();
        let data_base64 = BASE64_STANDARD.encode(&reg_val.bytes);

        let string_value = match reg_val.vtype {
            RegType::REG_SZ | RegType::REG_EXPAND_SZ => Some(decode_utf16_sz(&reg_val.bytes)),
            _ => None,
        };
        let dword_value = match reg_val.vtype {
            RegType::REG_DWORD if reg_val.bytes.len() >= 4 => Some(u32::from_le_bytes([
                reg_val.bytes[0],
                reg_val.bytes[1],
                reg_val.bytes[2],
                reg_val.bytes[3],
            ])),
            _ => None,
        };
        let qword_value = match reg_val.vtype {
            RegType::REG_QWORD if reg_val.bytes.len() >= 8 => Some(u64::from_le_bytes([
                reg_val.bytes[0],
                reg_val.bytes[1],
                reg_val.bytes[2],
                reg_val.bytes[3],
                reg_val.bytes[4],
                reg_val.bytes[5],
                reg_val.bytes[6],
                reg_val.bytes[7],
            ])),
            _ => None,
        };
        let multi_strings = match reg_val.vtype {
            RegType::REG_MULTI_SZ => Some(decode_utf16_multi_sz(&reg_val.bytes)),
            _ => None,
        };

        values.push(RegistryValueDump {
            name,
            reg_type,
            data_base64,
            string_value,
            dword_value,
            qword_value,
            multi_strings,
        });
    }

    let mut subkeys = Vec::new();
    if depth < MAX_REG_DEPTH {
        for sub_res in key.enum_keys() {
            let Ok(sub_name) = sub_res else {
                continue;
            };
            let child_path = if key_path.is_empty() {
                sub_name
            } else {
                format!("{}\\{}", key_path, sub_name)
            };
            if let Ok(child_dump) = dump_reg_key_recursive(root, hive, &child_path, depth + 1) {
                subkeys.push(child_dump);
            }
        }
    }

    Ok(RegistryKeyDump {
        hive: hive.to_string(),
        key_path: key_path.to_string(),
        values,
        subkeys,
    })
}

pub fn export_registry_subtree(hive: &str, key_path: &str) -> Result<RegistryKeyDump, String> {
    let norm_hive = normalize_hive_name(hive)?;
    let clean_path = key_path.trim().replace('/', "\\").trim_matches('\\').to_string();
    if clean_path.is_empty() {
        return Err("Registry key path cannot be empty".to_string());
    }

    #[cfg(target_os = "windows")]
    {
        let root = open_predef_hive(norm_hive)?;
        dump_reg_key_recursive(&root, norm_hive, &clean_path, 0)
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = (norm_hive, clean_path);
        Err("Registry export is only supported on Windows".to_string())
    }
}

fn build_reg_bytes_with_replacements(
    val: &RegistryValueDump,
    replacements: &[(String, String)],
) -> Result<Vec<u8>, String> {
    match val.reg_type.trim().to_ascii_uppercase().as_str() {
        "REG_SZ" | "REG_EXPAND_SZ" => {
            if let Some(ref s) = val.string_value {
                let remapped = apply_replacements(s, replacements);
                return Ok(encode_utf16_sz(&remapped));
            }
        }
        "REG_MULTI_SZ" => {
            if let Some(ref items) = val.multi_strings {
                let remapped: Vec<String> = items
                    .iter()
                    .map(|s| apply_replacements(s, replacements))
                    .collect();
                return Ok(encode_utf16_multi_sz(&remapped));
            }
        }
        "REG_DWORD" => {
            if let Some(v) = val.dword_value {
                return Ok(v.to_le_bytes().to_vec());
            }
        }
        "REG_QWORD" => {
            if let Some(v) = val.qword_value {
                return Ok(v.to_le_bytes().to_vec());
            }
        }
        _ => {}
    }

    BASE64_STANDARD
        .decode(val.data_base64.as_bytes())
        .map_err(|e| format!("Invalid base64 in registry value '{}': {}", val.name, e))
}

#[cfg(target_os = "windows")]
fn format_reg_io_err(context: &str, err: std::io::Error) -> String {
    if err.kind() == std::io::ErrorKind::PermissionDenied || err.raw_os_error() == Some(5) {
        format!("[ADMIN_REQUIRED] {}: {}", context, err)
    } else {
        format!("{}: {}", context, err)
    }
}

#[cfg(target_os = "windows")]
fn import_reg_key_recursive(
    root: &winreg::RegKey,
    dump: &RegistryKeyDump,
    replacements: &[(String, String)],
) -> Result<usize, String> {
    use winreg::RegValue;

    let remapped_path = apply_replacements(&dump.key_path, replacements)
        .replace('/', "\\")
        .trim_matches('\\')
        .to_string();
    if remapped_path.is_empty() {
        return Err("Cannot import into an empty registry key path".to_string());
    }

    let (key, _) = root
        .create_subkey(&remapped_path)
        .map_err(|e| format_reg_io_err(&format!("Failed to create {}\\{}", dump.hive, remapped_path), e))?;

    let mut count = 0usize;
    for val in &dump.values {
        let bytes = build_reg_bytes_with_replacements(val, replacements)?;
        let reg_val = RegValue {
            bytes: bytes.into(),
            vtype: str_to_reg_type(&val.reg_type),
        };
        key.set_raw_value(&val.name, &reg_val).map_err(|e| {
            format_reg_io_err(
                &format!(
                    "Failed to write value '{}' in {}\\{}",
                    val.name, dump.hive, remapped_path
                ),
                e,
            )
        })?;
        count += 1;
    }

    for sub in &dump.subkeys {
        count += import_reg_key_recursive(root, sub, replacements)?;
    }

    Ok(count)
}

pub fn import_registry_subtree(
    dump: &RegistryKeyDump,
    token_replacements: &[(String, String)],
) -> Result<usize, String> {
    let norm_hive = normalize_hive_name(&dump.hive)?;
    #[cfg(target_os = "windows")]
    {
        let root = open_predef_hive(norm_hive)?;
        import_reg_key_recursive(&root, dump, token_replacements)
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = (norm_hive, dump, token_replacements);
        Err("Registry import is only supported on Windows".to_string())
    }
}

pub fn delete_registry_subtree(hive: &str, key_path: &str) -> Result<(), String> {
    let norm_hive = normalize_hive_name(hive)?;
    let clean_path = key_path.trim().replace('/', "\\").trim_matches('\\').to_string();
    if is_protected_registry_path(norm_hive, &clean_path) {
        return Err(format!(
            "Refusing to delete protected registry path: {}\\{}",
            norm_hive, clean_path
        ));
    }

    #[cfg(target_os = "windows")]
    {
        let root = open_predef_hive(norm_hive)?;
        match root.delete_subkey_all(&clean_path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(format_reg_io_err(
                &format!("Failed to delete registry key {}\\{}", norm_hive, clean_path),
                e,
            )),
        }
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = (norm_hive, clean_path);
        Err("Registry deletion is only supported on Windows".to_string())
    }
}

fn detect_env_tokens(value: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let lower = value.to_ascii_lowercase();
    let check_vars = [
        ("USERPROFILE", "{{USER_PROFILE}}"),
        ("APPDATA", "{{APPDATA}}"),
        ("LOCALAPPDATA", "{{LOCALAPPDATA}}"),
        ("PROGRAMDATA", "{{PROGRAMDATA}}"),
        ("ProgramFiles", "{{PROGRAM_FILES}}"),
        ("ProgramFiles(x86)", "{{PROGRAM_FILES_X86}}"),
    ];
    for (env_name, token) in check_vars {
        if let Ok(env_val) = std::env::var(env_name) {
            if !env_val.is_empty() && lower.contains(&env_val.to_ascii_lowercase()) {
                tokens.push(token.to_string());
            }
        }
        let pct = format!("%{}%", env_name.to_ascii_lowercase());
        if lower.contains(&pct) && !tokens.contains(&token.to_string()) {
            tokens.push(token.to_string());
        }
    }
    tokens
}

pub fn read_env_vars() -> Vec<EnvVarEntry> {
    let mut entries = Vec::new();

    #[cfg(target_os = "windows")]
    {
        use winreg::enums::*;
        use winreg::RegKey;

        let sources = [
            ("user", HKEY_CURRENT_USER, "Environment"),
            (
                "system",
                HKEY_LOCAL_MACHINE,
                r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment",
            ),
        ];

        for (scope, predef, subkey) in sources {
            let root = RegKey::predef(predef);
            if let Ok(key) = root.open_subkey_with_flags(subkey, KEY_READ) {
                for item in key.enum_values() {
                    let Ok((name, reg_val)) = item else {
                        continue;
                    };
                    if !matches!(
                        reg_val.vtype,
                        RegType::REG_SZ | RegType::REG_EXPAND_SZ | RegType::REG_NONE
                    ) {
                        continue;
                    }
                    let value = decode_utf16_sz(&reg_val.bytes);
                    let is_path_list = value.contains(';')
                        || name.eq_ignore_ascii_case("PATH")
                        || name.eq_ignore_ascii_case("PATHEXT");
                    let matched_tokens = detect_env_tokens(&value);
                    entries.push(EnvVarEntry {
                        scope: scope.to_string(),
                        name,
                        value,
                        is_path_list,
                        matched_tokens,
                    });
                }
            }
        }
    }

    entries.sort_by(|a, b| {
        a.scope
            .cmp(&b.scope)
            .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
    });
    entries
}

pub fn write_env_var(scope: &str, name: &str, value: &str) -> Result<(), String> {
    let clean_name = name.trim();
    if clean_name.is_empty() {
        return Err("Environment variable name cannot be empty".to_string());
    }

    #[cfg(target_os = "windows")]
    {
        use winreg::enums::*;
        use winreg::{RegKey, RegValue};

        let (root, subkey) = match scope.trim().to_ascii_lowercase().as_str() {
            "system" | "machine" | "hklm" => (
                RegKey::predef(HKEY_LOCAL_MACHINE),
                r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment",
            ),
            _ => (RegKey::predef(HKEY_CURRENT_USER), "Environment"),
        };

        let (key, _) = root
            .create_subkey(subkey)
            .map_err(|e| format_reg_io_err(&format!("Failed to open {} environment key", scope), e))?;

        let vtype = if value.contains('%') {
            RegType::REG_EXPAND_SZ
        } else {
            RegType::REG_SZ
        };
        let reg_val = RegValue {
            bytes: encode_utf16_sz(value).into(),
            vtype,
        };
        key.set_raw_value(clean_name, &reg_val)
            .map_err(|e| format_reg_io_err(&format!("Failed to write env var '{}'", clean_name), e))?;

        broadcast_env_change();
        Ok(())
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = (scope, clean_name, value);
        Err("Writing environment variables is only supported on Windows".to_string())
    }
}

pub fn remove_env_var(scope: &str, name: &str) -> Result<(), String> {
    let clean_name = name.trim();
    if clean_name.is_empty() {
        return Err("Environment variable name cannot be empty".to_string());
    }

    #[cfg(target_os = "windows")]
    {
        use winreg::enums::*;
        use winreg::RegKey;

        let (root, subkey) = match scope.trim().to_ascii_lowercase().as_str() {
            "system" | "machine" | "hklm" => (
                RegKey::predef(HKEY_LOCAL_MACHINE),
                r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment",
            ),
            _ => (RegKey::predef(HKEY_CURRENT_USER), "Environment"),
        };

        let key = match root.open_subkey_with_flags(subkey, KEY_WRITE) {
            Ok(k) => k,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => {
                return Err(format_reg_io_err(
                    &format!("Failed to open {} environment key", scope),
                    e,
                ))
            }
        };

        match key.delete_value(clean_name) {
            Ok(()) => {
                broadcast_env_change();
                Ok(())
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(format_reg_io_err(
                &format!("Failed to delete env var '{}'", clean_name),
                e,
            )),
        }
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = (scope, clean_name);
        Err("Removing environment variables is only supported on Windows".to_string())
    }
}

pub fn broadcast_env_change() {
    #[cfg(target_os = "windows")]
    {
        use windows::Win32::Foundation::{LPARAM, WPARAM};
        use windows::Win32::UI::WindowsAndMessaging::{
            SendMessageTimeoutW, HWND_BROADCAST, SMTO_ABORTIFHUNG, WM_SETTINGCHANGE,
        };

        let wide_env: Vec<u16> = "Environment\0".encode_utf16().collect();
        let mut result: usize = 0;
        unsafe {
            let _ = SendMessageTimeoutW(
                HWND_BROADCAST,
                WM_SETTINGCHANGE,
                WPARAM(0),
                LPARAM(wide_env.as_ptr() as isize),
                SMTO_ABORTIFHUNG,
                5000,
                Some(&mut result),
            );
        }
    }
}

/// Sanitize a display name or registry key into a deterministic app identifier.
pub fn make_app_id(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut prev_dash = false;
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    if out.is_empty() {
        "app".to_string()
    } else {
        out
    }
}

fn classify_app_category(name: &str, publisher: &str, uninstall_str: Option<&str>) -> (AppCategory, Option<String>) {
    let hay = format!("{} {}", name, publisher).to_ascii_lowercase();
    let recipe_id = if hay.contains("flutter") {
        Some("flutter".to_string())
    } else if hay.contains("node.js") || hay.contains("nodejs") || hay.contains("node-red") {
        Some("node_nodered".to_string())
    } else if hay.contains("android studio") {
        Some("android_studio".to_string())
    } else if hay.contains("android sdk") {
        Some("android_sdk".to_string())
    } else if hay.contains("python") || hay.contains("anaconda") || hay.contains("miniconda") {
        Some("python".to_string())
    } else if hay.contains("rust") || hay.contains("cargo") || hay.contains("rustup") {
        Some("rust_cargo".to_string())
    } else if hay.contains("visual studio code") || hay.contains("vscode") {
        Some("vscode".to_string())
    } else if hay.contains(".net sdk") || hay.contains("dotnet") {
        Some("dotnet".to_string())
    } else if hay.contains("jdk") || hay.contains("openjdk") || hay.contains("temurin") || hay.contains("adoptium") {
        Some("java_jdk".to_string())
    } else if hay.contains("go programming language") || hay.contains("golang") {
        Some("golang".to_string())
    } else if hay.contains("laragon") || hay.contains("xampp") || hay.contains("composer") {
        Some("php_web".to_string())
    } else if hay.contains("docker") {
        Some("docker".to_string())
    } else if hay.contains("cmake") || hay.contains("msys2") || hay.contains("mingw") || hay.contains("vcpkg") {
        Some("cpp_toolchain".to_string())
    } else if hay.contains("visual studio 20") || hay.contains("visual studio community") || hay.contains("visual studio professional") || hay.contains("visual studio enterprise") {
        Some("visual_studio".to_string())
    } else if hay.contains("jetbrains") || hay.contains("intellij") || hay.contains("pycharm") || hay.contains("webstorm") || hay.contains("clion") || hay.contains("rider") || hay.contains("goland") {
        Some("jetbrains".to_string())
    } else if hay.contains("git for windows") || hay.contains("github cli") {
        Some("git_cli".to_string())
    } else if hay.contains("cursor") {
        Some("cursor_ide".to_string())
    } else if hay.contains("ruby") {
        Some("ruby".to_string())
    } else if hay.contains("postgresql") || hay.contains("pgadmin") || hay.contains("mysql") || hay.contains("mongodb") {
        Some("databases".to_string())
    } else if hay.contains("unity hub") || hay.contains("godot") {
        Some("gamedev".to_string())
    } else {
        None
    };

    if recipe_id.is_some()
        || hay.contains("git ")
        || hay == "git"
        || hay.contains("docker")
        || hay.contains("cmake")
        || hay.contains("jetbrains")
        || hay.contains("jdk")
        || hay.contains("openjdk")
        || hay.contains("temurin")
        || hay.contains("windows terminal")
        || hay.contains("powershell")
    {
        return (AppCategory::DevStack, recipe_id);
    }

    let is_portable = uninstall_str.map(|s| s.trim().is_empty()).unwrap_or(true);
    if is_portable {
        (AppCategory::Portable, recipe_id)
    } else {
        (AppCategory::App, recipe_id)
    }
}

/// Classify an installed Windows application into one of 5 smart explorer filter groups:
/// `"games"`, `"system"`, `"dev"`, `"media_browsers"`, or `"apps"`.
pub fn classify_app_group(
    name: &str,
    publisher: &str,
    install_location: &str,
    recipe_id: Option<&str>,
) -> String {
    let hay = format!("{} {} {}", name, publisher, install_location).to_ascii_lowercase();

    let game_markers = [
        "steam",
        "steamapps",
        "epic games",
        "riot games",
        "riot vanguard",
        "valorant",
        "league of legends",
        "blizzard",
        "battle.net",
        "ubisoft",
        "electronic arts",
        "ea app",
        "origin",
        "gog galaxy",
        "xbox",
        "minecraft",
        "roblox",
        "rockstar",
        "activision",
        "cd projekt",
        "hoyoverse",
        "genshin",
        "fortnite",
        "counter-strike",
        "dota 2",
        "grand theft auto",
        "unreal engine",
        "\\games\\",
    ];
    if game_markers.iter().any(|m| hay.contains(m)) {
        return "games".to_string();
    }

    let system_markers = [
        "visual c++",
        "c++ redistributable",
        "microsoft .net",
        ".net runtime",
        ".net desktop",
        ".net sdk",
        "windows sdk",
        "webview2",
        "directx",
        "driver",
        "nvidia",
        "amd ",
        "intel(r)",
        "realtek",
        "qualcomm",
        "vulkan",
        "openal",
        "bonjour",
        "microsoft update",
        "windows subsystem",
        "chipset",
        "physx",
    ];
    if system_markers.iter().any(|m| hay.contains(m)) {
        return "system".to_string();
    }

    let dev_markers = [
        "flutter",
        "dart",
        "node.js",
        "nodejs",
        "node-red",
        "android studio",
        "android sdk",
        "python",
        "anaconda",
        "miniconda",
        "rust",
        "cargo",
        "rustup",
        "visual studio code",
        "vscode",
        "visual studio",
        "jetbrains",
        "pycharm",
        "intellij",
        "webstorm",
        "clion",
        "rider",
        "goland",
        "docker",
        "cursor",
        "windsurf",
        "antigravity",
        "postman",
        "insomnia",
        "dbeaver",
        "mysql",
        "postgresql",
        "mongodb",
        "xampp",
        "wamp",
        "cmake",
        "llvm",
        "mingw",
        "msys2",
        "putty",
        "winscp",
        "wireshark",
        "figma",
        "golang",
        "go programming language",
        "laragon",
        "vcpkg",
        "github cli",
        "godot",
        "unity hub",
        "ruby",
        "git ",
        "git for windows",
        "jdk",
        "openjdk",
        "temurin",
        "windows terminal",
        "powershell",
        "wsl",
    ];
    if recipe_id.is_some()
        || hay.trim() == "git"
        || dev_markers.iter().any(|m| hay.contains(m))
    {
        return "dev".to_string();
    }

    let media_browser_markers = [
        "chrome",
        "edge",
        "firefox",
        "brave",
        "opera",
        "vivaldi",
        "arc ",
        "vlc",
        "obs studio",
        "spotify",
        "discord",
        "telegram",
        "whatsapp",
        "slack",
        "zoom",
        "microsoft teams",
        "adobe",
        "photoshop",
        "premiere",
        "illustrator",
        "after effects",
        "blender",
        "gimp",
        "audacity",
        "davinci",
        "sharex",
        "potplayer",
        "internet download manager",
        "qbittorrent",
    ];
    if media_browser_markers.iter().any(|m| hay.contains(m)) {
        return "media_browsers".to_string();
    }

    "apps".to_string()
}

fn is_too_broad_root_dir(norm_path: &str) -> bool {
    let trimmed = norm_path.trim().trim_end_matches('\\').to_ascii_lowercase();
    if trimmed.is_empty() || trimmed.len() <= 3 {
        return true;
    }
    matches!(
        trimmed.as_str(),
        "c:\\windows"
            | "c:\\windows\\system32"
            | "c:\\windows\\syswow64"
            | "c:\\program files"
            | "c:\\program files (x86)"
            | "c:\\programdata"
    )
}

fn extract_exe_filename_from_icon(display_icon: &str) -> Option<String> {
    let trimmed = display_icon.trim();
    if trimmed.is_empty() {
        return None;
    }
    let no_idx = match trimmed.rfind(',') {
        Some(idx) if trimmed[idx + 1..].trim().parse::<i32>().is_ok() => &trimmed[..idx],
        _ => trimmed,
    };
    let clean = no_idx.trim().trim_matches('"').trim();
    if clean.is_empty() {
        return None;
    }
    let fname = std::path::Path::new(clean)
        .file_name()
        .and_then(|n| n.to_str())
        .map(|s| s.to_ascii_lowercase())?;
    if !fname.ends_with(".exe") {
        return None;
    }
    let generic = [
        "msiexec.exe",
        "rundll32.exe",
        "cmd.exe",
        "powershell.exe",
        "pwsh.exe",
        "explorer.exe",
        "uninstall.exe",
        "setup.exe",
        "updater.exe",
        "update.exe",
    ];
    if generic.contains(&fname.as_str()) || fname.starts_with("unins") {
        return None;
    }
    Some(fname)
}

pub fn is_app_running(
    install_location: &str,
    display_icon: &str,
    running_paths: &HashSet<String>,
    running_names: &HashSet<String>,
) -> bool {
    let norm_loc = install_location
        .trim()
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_ascii_lowercase();
    if !norm_loc.is_empty() && !is_too_broad_root_dir(&norm_loc) {
        let prefix = format!("{}\\", norm_loc);
        if running_paths
            .iter()
            .any(|p| p == &norm_loc || p.starts_with(&prefix))
        {
            return true;
        }
    }
    if let Some(exe_name) = extract_exe_filename_from_icon(display_icon) {
        if running_names.contains(&exe_name) {
            return true;
        }
    }
    false
}

#[cfg(target_os = "windows")]
pub fn collect_running_process_snapshot() -> (HashSet<String>, HashSet<String>) {
    use windows::core::PWSTR;
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };
    use windows::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_FORMAT,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };

    let mut paths = HashSet::new();
    let mut names = HashSet::new();

    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return (paths, names);
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };

        if Process32FirstW(snapshot, &mut entry).is_ok() {
            loop {
                let end = entry
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szExeFile.len());
                let exe_name = String::from_utf16_lossy(&entry.szExeFile[..end])
                    .trim()
                    .to_ascii_lowercase();
                if !exe_name.is_empty() {
                    names.insert(exe_name);
                }

                if entry.th32ProcessID > 4 {
                    if let Ok(proc_handle) =
                        OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, entry.th32ProcessID)
                    {
                        let mut buf = [0u16; 1024];
                        let mut len = buf.len() as u32;
                        if QueryFullProcessImageNameW(
                            proc_handle,
                            PROCESS_NAME_FORMAT(0),
                            PWSTR(buf.as_mut_ptr()),
                            &mut len,
                        )
                        .is_ok()
                        {
                            let full_path = String::from_utf16_lossy(&buf[..len as usize])
                                .replace('/', "\\")
                                .to_ascii_lowercase();
                            if !full_path.is_empty() {
                                paths.insert(full_path);
                            }
                        }
                        let _ = CloseHandle(proc_handle);
                    }
                }

                if Process32NextW(snapshot, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snapshot);
    }

    (paths, names)
}

#[cfg(not(target_os = "windows"))]
pub fn collect_running_process_snapshot() -> (HashSet<String>, HashSet<String>) {
    (HashSet::new(), HashSet::new())
}

fn clean_install_location(raw: &str, display_icon: &str) -> String {
    let trimmed = raw.trim().trim_matches('"').trim();
    if !trimmed.is_empty() && std::path::Path::new(trimmed).exists() {
        return trimmed.to_string();
    }
    // Fallback: infer folder from DisplayIcon if it points to an existing file
    let icon_clean = display_icon.trim();
    if !icon_clean.is_empty() {
        let no_idx = match icon_clean.rfind(',') {
            Some(idx) if icon_clean[idx + 1..].trim().parse::<i32>().is_ok() => &icon_clean[..idx],
            _ => icon_clean,
        };
        let path_str = no_idx.trim().trim_matches('"');
        if !path_str.is_empty() {
            let p = std::path::Path::new(path_str);
            if let Some(parent) = p.parent() {
                if parent.exists() {
                    let s = parent.to_string_lossy().to_string();
                    // Avoid attributing C:\Windows\System32 or C:\Windows as an app's install location
                    let lower = s.to_ascii_lowercase();
                    if !lower.ends_with("\\system32")
                        && !lower.ends_with("\\syswow64")
                        && lower != "c:\\windows"
                    {
                        return s;
                    }
                }
            }
        }
    }
    trimmed.to_string()
}

/// Scan Windows Uninstall registry hives for installed desktop applications.
pub fn scan_uninstall_apps() -> Vec<InstalledApp> {
    let mut apps: Vec<InstalledApp> = Vec::new();

    #[cfg(target_os = "windows")]
    {
        use winreg::enums::*;

        let hives = [
            (
                "HKLM",
                HKEY_LOCAL_MACHINE,
                r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
            ),
            (
                "HKLM",
                HKEY_LOCAL_MACHINE,
                r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
            ),
            (
                "HKCU",
                HKEY_CURRENT_USER,
                r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
            ),
            (
                "HKCU",
                HKEY_CURRENT_USER,
                r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
            ),
        ];

        let (running_paths, running_names) = collect_running_process_snapshot();

        let mut seen_dedup: HashSet<String> = HashSet::new();
        let mut used_ids: HashSet<String> = HashSet::new();

        for (hive_label, predef, base_path) in hives {
            let root = winreg::RegKey::predef(predef);
            let Ok(uninstall_key) = root.open_subkey_with_flags(base_path, KEY_READ) else {
                continue;
            };

            for sub_res in uninstall_key.enum_keys() {
                let Ok(sub_name) = sub_res else {
                    continue;
                };
                let Ok(app_key) = uninstall_key.open_subkey_with_flags(&sub_name, KEY_READ) else {
                    continue;
                };

                let sys_comp: u32 = app_key.get_value("SystemComponent").unwrap_or(0);
                if sys_comp == 1 {
                    continue;
                }
                if app_key.get_value::<String, _>("ParentKeyName").is_ok() {
                    continue;
                }
                let release_type: String = app_key.get_value("ReleaseType").unwrap_or_default();
                if release_type.eq_ignore_ascii_case("Update")
                    || release_type.eq_ignore_ascii_case("Hotfix")
                    || release_type.eq_ignore_ascii_case("Security Update")
                {
                    continue;
                }

                let name: String = app_key
                    .get_value::<String, _>("DisplayName")
                    .unwrap_or_default()
                    .trim()
                    .to_string();
                if name.is_empty() {
                    continue;
                }

                let version: String = app_key
                    .get_value::<String, _>("DisplayVersion")
                    .unwrap_or_default()
                    .trim()
                    .to_string();
                let publisher: String = app_key
                    .get_value::<String, _>("Publisher")
                    .unwrap_or_default()
                    .trim()
                    .to_string();
                let display_icon: String = app_key
                    .get_value::<String, _>("DisplayIcon")
                    .unwrap_or_default()
                    .trim()
                    .to_string();
                let raw_install_loc: String = app_key
                    .get_value::<String, _>("InstallLocation")
                    .unwrap_or_default();
                let install_location = clean_install_location(&raw_install_loc, &display_icon);

                let uninstall_string: Option<String> = app_key
                    .get_value::<String, _>("UninstallString")
                    .ok()
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty());

                let estimated_kb: u32 = app_key.get_value("EstimatedSize").unwrap_or(0);
                let estimated_size_bytes = (estimated_kb as u64).saturating_mul(1024);

                let install_date: Option<String> = app_key
                    .get_value::<String, _>("InstallDate")
                    .ok()
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty());

                let dedup_key = format!(
                    "{}|{}",
                    name.to_ascii_lowercase(),
                    install_location.to_ascii_lowercase()
                );
                if !seen_dedup.insert(dedup_key) {
                    continue;
                }

                let mut id = make_app_id(&name);
                if !used_ids.insert(id.clone()) {
                    id = format!("{}-{}", id, make_app_id(&sub_name));
                    if !used_ids.insert(id.clone()) {
                        id = format!("{}-{}", id, apps.len() + 1);
                        used_ids.insert(id.clone());
                    }
                }

                let (category, recipe_id) =
                    classify_app_category(&name, &publisher, uninstall_string.as_deref());
                let app_group = classify_app_group(
                    &name,
                    &publisher,
                    &install_location,
                    recipe_id.as_deref(),
                );
                let is_running = is_app_running(
                    &install_location,
                    &display_icon,
                    &running_paths,
                    &running_names,
                );
                let full_reg_key = format!("{}\\{}\\{}", hive_label, base_path, sub_name);

                apps.push(InstalledApp {
                    id,
                    name,
                    version,
                    publisher,
                    install_location,
                    display_icon,
                    icon_base64: None,
                    uninstall_string,
                    estimated_size_bytes,
                    install_date,
                    category,
                    registry_key: Some(full_reg_key),
                    linked_app_ids: Vec::new(),
                    recipe_id,
                    app_group,
                    is_running,
                    is_custom: false,
                    executable_path: None,
                });
            }
        }
    }

    // Link related applications (e.g. Android Studio <-> Android SDK / Java, VS Code <-> Git/Node/Python)
    let id_by_lower_name: BTreeMap<String, String> = apps
        .iter()
        .map(|a| (a.name.to_ascii_lowercase(), a.id.clone()))
        .collect();

    for app in &mut apps {
        let lower = app.name.to_ascii_lowercase();
        let mut linked = Vec::new();
        if lower.contains("flutter") {
            for (other_name, other_id) in &id_by_lower_name {
                if other_id != &app.id
                    && (other_name.contains("android studio")
                        || other_name.contains("android sdk")
                        || other_name.contains("java")
                        || other_name.contains("jdk")
                        || other_name.contains("temurin")
                        || other_name == "git"
                        || other_name.starts_with("git ")
                        || other_name.contains("visual studio code"))
                {
                    linked.push(other_id.clone());
                }
            }
        } else if lower.contains("android studio") {
            for (other_name, other_id) in &id_by_lower_name {
                if other_id != &app.id
                    && (other_name.contains("flutter")
                        || other_name.contains("android sdk")
                        || other_name.contains("java")
                        || other_name.contains("jdk")
                        || other_name.contains("temurin")
                        || other_name.contains("git"))
                {
                    linked.push(other_id.clone());
                }
            }
        } else if lower.contains("visual studio code") {
            for (other_name, other_id) in &id_by_lower_name {
                if other_id != &app.id
                    && (other_name == "git"
                        || other_name.starts_with("git ")
                        || other_name.contains("node.js")
                        || other_name.contains("python"))
                {
                    linked.push(other_id.clone());
                }
            }
        }
        linked.sort();
        linked.dedup();
        app.linked_app_ids = linked;
    }

    // Extract icons in parallel using thread scope (cached in icons::extract_icon_base64)
    std::thread::scope(|s| {
        let chunk_size = (apps.len() / 4).max(1);
        for chunk in apps.chunks_mut(chunk_size) {
            s.spawn(move || {
                for app in chunk {
                    app.icon_base64 =
                        super::icons::extract_icon_base64(&app.display_icon, &app.install_location);
                }
            });
        }
    });

    apps.sort_by(|a, b| {
        a.name
            .to_ascii_lowercase()
            .cmp(&b.name.to_ascii_lowercase())
    });
    apps
}

fn is_broad_registry_candidate(sub: &str) -> bool {
    let norm = sub
        .trim()
        .replace('/', "\\")
        .trim_matches('\\')
        .to_ascii_lowercase();
    if norm.is_empty() {
        return true;
    }
    let last_seg = norm.rsplit('\\').next().unwrap_or(&norm);
    if matches!(
        last_seg,
        "software"
            | "microsoft"
            | "windows"
            | "classes"
            | "valve"
            | "steam"
            | "policies"
            | "registeredapplications"
            | "appdatalow"
            | "odbc"
            | "clients"
            | "wow6432node"
            | "google"
            | "mozilla"
            | "adobe"
            | "epic games"
            | "epicgames"
            | "unity"
            | "unity technologies"
    ) {
        return true;
    }
    false
}

/// Build deduplicated `(hive, subkey)` registry candidates for an app outside Uninstall hives.
pub fn build_software_registry_candidates(
    app_name: &str,
    publisher: &str,
    primary_reg_key: Option<&str>,
) -> Vec<(&'static str, String)> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut candidates: Vec<(&'static str, String)> = Vec::new();

    let mut push_candidate = |hive: &'static str, sub: String, allow_broad: bool| {
        let clean_sub = sub.trim().replace('/', "\\").trim_matches('\\').to_string();
        if clean_sub.is_empty() {
            return;
        }
        if !allow_broad && is_broad_registry_candidate(&clean_sub) {
            return;
        }
        let dedup = format!("{}\\{}", hive, clean_sub).to_ascii_lowercase();
        if seen.insert(dedup) {
            candidates.push((hive, clean_sub));
        }
    };

    if let Some(primary) = primary_reg_key {
        if let Ok((hive, sub)) = split_hive_and_path(primary) {
            push_candidate(hive, sub, true);
        }
    }

    let clean_name = app_name.trim();
    let short_name = clean_name
        .split(&['(', '['][..])
        .next()
        .unwrap_or(clean_name)
        .trim();
    let no_spaces: String = short_name.chars().filter(|c| !c.is_whitespace()).collect();
    let clean_pub = publisher.trim();
    let short_pub = clean_pub
        .split(&[',', '('][..])
        .next()
        .unwrap_or(clean_pub)
        .trim();
    let pub_no_spaces: String = short_pub.chars().filter(|c| !c.is_whitespace()).collect();

    for name_variant in [clean_name, short_name, no_spaces.as_str()] {
        if name_variant.len() < 3 {
            continue;
        }
        for pub_variant in [clean_pub, short_pub, pub_no_spaces.as_str()] {
            if pub_variant.len() >= 2 && !pub_variant.eq_ignore_ascii_case(name_variant) {
                push_candidate("HKCU", format!("Software\\{}\\{}", pub_variant, name_variant), false);
                push_candidate("HKLM", format!("SOFTWARE\\{}\\{}", pub_variant, name_variant), false);
                push_candidate(
                    "HKLM",
                    format!("SOFTWARE\\WOW6432Node\\{}\\{}", pub_variant, name_variant),
                    false,
                );
            }
        }
        push_candidate("HKCU", format!("Software\\{}", name_variant), false);
        push_candidate("HKLM", format!("SOFTWARE\\{}", name_variant), false);
        push_candidate("HKLM", format!("SOFTWARE\\WOW6432Node\\{}", name_variant), false);
    }

    candidates
}

/// Find registry entries likely belonging to an application for footprint inspection & packing.
pub fn find_matching_registry_keys(
    app_name: &str,
    publisher: &str,
    primary_reg_key: Option<&str>,
) -> Vec<RegistryEntry> {
    let mut results: Vec<RegistryEntry> = Vec::new();

    #[cfg(target_os = "windows")]
    {
        use winreg::enums::*;

        let candidates = build_software_registry_candidates(app_name, publisher, primary_reg_key);
        for (hive, sub) in candidates {
            let Ok(root) = open_predef_hive(hive) else {
                continue;
            };
            let Ok(key) = root.open_subkey_with_flags(&sub, KEY_READ) else {
                continue;
            };
            let value_count = key.enum_values().count() as u32;
            let has_subkeys = key.enum_keys().next().is_some();
            if value_count == 0 && !has_subkeys && primary_reg_key.is_none() {
                continue;
            }
            results.push(RegistryEntry {
                hive: hive.to_string(),
                key_path: sub.clone(),
                value_count,
                tokenized_path: Some(format!("{}\\{}", hive, sub)),
            });
        }
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = (app_name, publisher, primary_reg_key);
    }

    results
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_key_dump_json_roundtrip_preserves_all_types() {
        let dump = RegistryKeyDump {
            hive: "HKCU".to_string(),
            key_path: r"Software\CloneBoxTest\App".to_string(),
            values: vec![
                RegistryValueDump {
                    name: "InstallPath".to_string(),
                    reg_type: "REG_SZ".to_string(),
                    data_base64: BASE64_STANDARD.encode(encode_utf16_sz(r"C:\Tools\MyApp")),
                    string_value: Some(r"C:\Tools\MyApp".to_string()),
                    dword_value: None,
                    qword_value: None,
                    multi_strings: None,
                },
                RegistryValueDump {
                    name: "Enabled".to_string(),
                    reg_type: "REG_DWORD".to_string(),
                    data_base64: BASE64_STANDARD.encode(1u32.to_le_bytes()),
                    string_value: None,
                    dword_value: Some(1),
                    qword_value: None,
                    multi_strings: None,
                },
                RegistryValueDump {
                    name: "Quota".to_string(),
                    reg_type: "REG_QWORD".to_string(),
                    data_base64: BASE64_STANDARD.encode(4294967296u64.to_le_bytes()),
                    string_value: None,
                    dword_value: None,
                    qword_value: Some(4294967296),
                    multi_strings: None,
                },
                RegistryValueDump {
                    name: "SearchDirs".to_string(),
                    reg_type: "REG_MULTI_SZ".to_string(),
                    data_base64: BASE64_STANDARD.encode(encode_utf16_multi_sz(&[
                        r"C:\A".to_string(),
                        r"D:\B".to_string(),
                    ])),
                    string_value: None,
                    dword_value: None,
                    qword_value: None,
                    multi_strings: Some(vec![r"C:\A".to_string(), r"D:\B".to_string()]),
                },
            ],
            subkeys: vec![RegistryKeyDump {
                hive: "HKCU".to_string(),
                key_path: r"Software\CloneBoxTest\App\Nested".to_string(),
                values: vec![],
                subkeys: vec![],
            }],
        };

        let json = serde_json::to_string_pretty(&dump).expect("serialize dump");
        let parsed: RegistryKeyDump = serde_json::from_str(&json).expect("deserialize dump");
        assert_eq!(dump, parsed);
    }

    #[test]
    fn token_replacement_updates_string_and_multi_sz_values() {
        let str_val = RegistryValueDump {
            name: "SdkPath".to_string(),
            reg_type: "REG_EXPAND_SZ".to_string(),
            data_base64: String::new(),
            string_value: Some(r"{{USER_PROFILE}}\AppData\Local\Android\Sdk".to_string()),
            dword_value: None,
            qword_value: None,
            multi_strings: None,
        };
        let replacements = vec![("{{USER_PROFILE}}".to_string(), r"C:\Users\Amr".to_string())];
        let raw = build_reg_bytes_with_replacements(&str_val, &replacements).expect("encode");
        assert_eq!(decode_utf16_sz(&raw), r"C:\Users\Amr\AppData\Local\Android\Sdk");

        let multi_val = RegistryValueDump {
            name: "Paths".to_string(),
            reg_type: "REG_MULTI_SZ".to_string(),
            data_base64: String::new(),
            string_value: None,
            dword_value: None,
            qword_value: None,
            multi_strings: Some(vec![
                r"{{USER_PROFILE}}\bin".to_string(),
                r"D:\Custom".to_string(),
            ]),
        };
        let raw_multi =
            build_reg_bytes_with_replacements(&multi_val, &replacements).expect("encode multi");
        assert_eq!(
            decode_utf16_multi_sz(&raw_multi),
            vec![r"C:\Users\Amr\bin".to_string(), r"D:\Custom".to_string()]
        );
    }

    #[test]
    fn protected_registry_paths_are_rejected_for_delete() {
        assert!(delete_registry_subtree("HKCU", "").is_err());
        assert!(delete_registry_subtree("HKCU", "Software").is_err());
        assert!(delete_registry_subtree("HKLM", r"SOFTWARE\Microsoft\Windows").is_err());
        assert!(delete_registry_subtree("HKCU", "Environment").is_err());
    }

    #[test]
    fn split_hive_and_path_normalizes_aliases() {
        let (hive, sub) = split_hive_and_path(r"HKEY_CURRENT_USER/Software/CloneBox").unwrap();
        assert_eq!(hive, "HKCU");
        assert_eq!(sub, r"Software\CloneBox");
    }

    #[test]
    fn classify_app_group_detects_games_system_dev_media_and_general() {
        assert_eq!(
            classify_app_group("Counter-Strike 2", "Valve", r"D:\SteamLibrary\steamapps\common\CS2", None),
            "games"
        );
        assert_eq!(
            classify_app_group("Microsoft Visual C++ 2015-2022 Redistributable", "Microsoft", "", None),
            "system"
        );
        assert_eq!(
            classify_app_group("Visual Studio Code", "Microsoft", r"C:\Programs\VSCode", Some("vscode")),
            "dev"
        );
        assert_eq!(
            classify_app_group("OBS Studio", "OBS Project", r"C:\Program Files\obs-studio", None),
            "media_browsers"
        );
        assert_eq!(
            classify_app_group("Acme Accounting", "Acme", r"C:\Program Files\Acme", None),
            "apps"
        );
    }

    #[test]
    fn is_app_running_matches_install_dir_or_exe_and_ignores_broad_roots() {
        let mut paths = HashSet::new();
        paths.insert(r"c:\program files\mytool\mytool.exe".to_string());
        let mut names = HashSet::new();
        names.insert("mytool.exe".to_string());
        names.insert("msiexec.exe".to_string());

        assert!(is_app_running(r"C:\Program Files\MyTool", "", &paths, &names));
        assert!(is_app_running("", r"C:\Custom\mytool.exe,0", &paths, &names));
        assert!(!is_app_running(r"C:\Program Files", r"C:\Windows\System32\msiexec.exe", &paths, &names));
    }

    #[test]
    fn build_software_registry_candidates_includes_vendor_fallbacks_and_skips_broad_keys() {
        let candidates = build_software_registry_candidates("Hollow Knight", "Team Cherry", None);
        assert!(candidates
            .iter()
            .any(|(h, s)| *h == "HKCU" && s == r"Software\Team Cherry\Hollow Knight"));
        assert!(candidates
            .iter()
            .any(|(h, s)| *h == "HKCU" && s == r"Software\Hollow Knight"));
        assert!(candidates
            .iter()
            .any(|(h, s)| *h == "HKLM" && s == r"SOFTWARE\WOW6432Node\Hollow Knight"));

        let broad = build_software_registry_candidates("Steam", "Valve", None);
        assert!(!broad
            .iter()
            .any(|(_, s)| s.eq_ignore_ascii_case(r"Software\Steam") || s.eq_ignore_ascii_case(r"Software\Valve")));
    }
}
