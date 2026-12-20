use crate::discovery::cache::UninstallHiveSnapshot;
use crate::models::{AppCategory, ConfidenceLevel, EnvVarEntry, InstalledApp, RegistryEntry};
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
        "system\\currentcontrolset\\services",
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

pub fn is_protected_env_var(name: &str) -> bool {
    let upper = name.trim().to_ascii_uppercase();
    matches!(
        upper.as_str(),
        "PATH"
            | "PATHEXT"
            | "COMSPEC"
            | "SYSTEMROOT"
            | "SYSTEMDRIVE"
            | "WINDIR"
            | "OS"
            | "TEMP"
            | "TMP"
            | "USERPROFILE"
            | "USERNAME"
            | "USERDOMAIN"
            | "HOMEDRIVE"
            | "HOMEPATH"
            | "APPDATA"
            | "LOCALAPPDATA"
            | "PROGRAMDATA"
            | "PROGRAMFILES"
            | "PROGRAMFILES(X86)"
            | "PROGRAMW6432"
            | "COMMONPROGRAMFILES"
            | "COMMONPROGRAMFILES(X86)"
            | "PUBLIC"
            | "ALLUSERSPROFILE"
            | "PSMODULEPATH"
            | "NUMBER_OF_PROCESSORS"
            | "PROCESSOR_ARCHITECTURE"
    )
}

pub fn is_path_list_env_name(name: &str) -> bool {
    let upper = name.trim().to_ascii_uppercase();
    matches!(upper.as_str(), "PATH" | "PATHEXT" | "PSMODULEPATH")
}

fn norm_path_segment_key(seg: &str) -> String {
    let mut s = seg.trim().trim_matches('"').replace('/', "\\");
    while s.ends_with('\\') && s.len() > 3 {
        s.pop();
    }
    s.to_ascii_lowercase()
}

/// Extracts only the `;`-separated segments of `path_list` that fall inside `dir_root`.
pub fn filter_matching_path_segments(path_list: &str, dir_root: &str) -> String {
    let norm_root = norm_path_segment_key(dir_root);
    if norm_root.len() <= 3 {
        return String::new();
    }
    let root_prefix = format!("{}\\", norm_root);
    let mut kept = Vec::new();
    let mut seen = HashSet::new();
    for raw_seg in path_list.split(';') {
        let trimmed = raw_seg.trim();
        if trimmed.is_empty() {
            continue;
        }
        let seg_key = norm_path_segment_key(trimmed);
        if (seg_key == norm_root || seg_key.starts_with(&root_prefix)) && seen.insert(seg_key) {
            kept.push(trimmed.to_string());
        }
    }
    kept.join(";")
}

/// Safely appends missing `;`-separated segments from `additions` into `existing`
/// while preserving all existing segments in order.
pub fn merge_semicolon_path_list(existing: &str, additions: &str) -> (String, bool) {
    let mut result: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for seg in existing.split(';') {
        let trimmed = seg.trim();
        if trimmed.is_empty() {
            continue;
        }
        let key = norm_path_segment_key(trimmed);
        if seen.insert(key) {
            result.push(trimmed.to_string());
        }
    }
    let mut changed = false;
    for seg in additions.split(';') {
        let trimmed = seg.trim();
        if trimmed.is_empty() {
            continue;
        }
        let key = norm_path_segment_key(trimmed);
        if !key.is_empty() && seen.insert(key) {
            result.push(trimmed.to_string());
            changed = true;
        }
    }
    (result.join(";"), changed)
}

/// Removes ONLY `;`-separated segments from `existing` that belong to `removed_roots`,
/// preserving every other Windows/user PATH entry untouched.
pub fn filter_out_path_segments(existing: &str, removed_roots: &[String]) -> (String, bool) {
    let norm_roots: Vec<String> = removed_roots
        .iter()
        .map(|r| norm_path_segment_key(r))
        .filter(|r| r.len() > 3)
        .collect();
    if norm_roots.is_empty() {
        return (existing.to_string(), false);
    }

    let mut kept: Vec<String> = Vec::new();
    let mut changed = false;
    for seg in existing.split(';') {
        let trimmed = seg.trim();
        if trimmed.is_empty() {
            continue;
        }
        let seg_key = norm_path_segment_key(trimmed);
        let matches_removed = norm_roots.iter().any(|root| {
            seg_key == *root || seg_key.starts_with(&format!("{}\\", root))
        });
        if matches_removed {
            changed = true;
        } else {
            kept.push(trimmed.to_string());
        }
    }
    if !changed {
        return (existing.to_string(), false);
    }
    (kept.join(";"), true)
}

pub fn write_env_var(scope: &str, name: &str, value: &str) -> Result<(), String> {
    let clean_name = name.trim();
    if clean_name.is_empty() {
        return Err("Environment variable name cannot be empty".to_string());
    }
    if is_path_list_env_name(clean_name) && value.trim().is_empty() {
        return Err(format!(
            "Refusing to overwrite protected list variable '{}' with an empty value",
            clean_name
        ));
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

        let existing_is_expand = key
            .get_raw_value(clean_name)
            .map(|rv| rv.vtype == RegType::REG_EXPAND_SZ)
            .unwrap_or(false);

        let vtype = if existing_is_expand || value.contains('%') || is_path_list_env_name(clean_name) {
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

pub fn merge_path_env_segments(scope: &str, name: &str, additions: &str) -> Result<bool, String> {
    let clean_name = name.trim();
    if clean_name.is_empty() || additions.trim().is_empty() {
        return Ok(false);
    }
    let current = read_env_vars()
        .into_iter()
        .find(|e| e.scope.eq_ignore_ascii_case(scope) && e.name.eq_ignore_ascii_case(clean_name))
        .map(|e| e.value)
        .unwrap_or_default();
    let (merged, changed) = merge_semicolon_path_list(&current, additions);
    if !changed || merged.trim().is_empty() {
        return Ok(false);
    }
    write_env_var(scope, clean_name, &merged)?;
    Ok(true)
}

pub fn remove_path_env_segments(
    scope: &str,
    name: &str,
    removed_roots: &[String],
) -> Result<bool, String> {
    let clean_name = name.trim();
    if clean_name.is_empty() || removed_roots.is_empty() {
        return Ok(false);
    }
    let Some(current) = read_env_vars()
        .into_iter()
        .find(|e| e.scope.eq_ignore_ascii_case(scope) && e.name.eq_ignore_ascii_case(clean_name))
        .map(|e| e.value)
    else {
        return Ok(false);
    };
    let (filtered, changed) = filter_out_path_segments(&current, removed_roots);
    if !changed || filtered.trim().is_empty() {
        return Ok(false);
    }
    write_env_var(scope, clean_name, &filtered)?;
    Ok(true)
}

pub fn remove_env_var(scope: &str, name: &str) -> Result<(), String> {
    let clean_name = name.trim();
    if clean_name.is_empty() {
        return Err("Environment variable name cannot be empty".to_string());
    }
    if is_protected_env_var(clean_name) {
        return Err(format!(
            "Refusing to delete protected Windows system environment variable '{}'",
            clean_name
        ));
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

#[cfg(target_os = "windows")]
const HKEY_LM_RAW: isize = 0x8000_0002u32 as i32 as isize;
#[cfg(target_os = "windows")]
const HKEY_CU_RAW: isize = 0x8000_0001u32 as i32 as isize;

#[cfg(target_os = "windows")]
const UNINSTALL_HIVE_DEFS: [(&str, isize, &str); 4] = [
    (
        "HKLM",
        HKEY_LM_RAW,
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
    ),
    (
        "HKLM",
        HKEY_LM_RAW,
        r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
    ),
    (
        "HKCU",
        HKEY_CU_RAW,
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
    ),
    (
        "HKCU",
        HKEY_CU_RAW,
        r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
    ),
];

#[cfg(target_os = "windows")]
#[repr(C)]
struct FileTimeRaw {
    low: u32,
    high: u32,
}

#[cfg(target_os = "windows")]
#[link(name = "advapi32")]
extern "system" {
    fn RegOpenKeyExW(
        h_key: isize,
        lp_sub_key: *const u16,
        ul_options: u32,
        sam_desired: u32,
        phk_result: *mut isize,
    ) -> i32;
    fn RegQueryInfoKeyW(
        h_key: isize,
        lp_class: *mut u16,
        lpcch_class: *mut u32,
        lp_reserved: *mut u32,
        lpc_sub_keys: *mut u32,
        lpcb_max_sub_key_len: *mut u32,
        lpcb_max_class_len: *mut u32,
        lpc_values: *mut u32,
        lpcb_max_value_name_len: *mut u32,
        lpcb_max_value_len: *mut u32,
        lpcb_security_descriptor: *mut u32,
        lpft_last_write_time: *mut FileTimeRaw,
    ) -> i32;
    fn RegCloseKey(h_key: isize) -> i32;
}

/// Fast (<0.2ms) snapshot of the 4 Windows Uninstall hives (subkey counts + last write times)
/// used to validate the persistent catalog cache without enumerating subkeys.
pub fn collect_uninstall_hive_snapshots() -> Vec<UninstallHiveSnapshot> {
    let mut snapshots = Vec::new();
    #[cfg(target_os = "windows")]
    {
        use winreg::enums::KEY_READ;
        for (hive_label, raw_predef, base_path) in UNINSTALL_HIVE_DEFS {
            let full = format!("{}\\{}", hive_label, base_path);
            let wide: Vec<u16> = base_path.encode_utf16().chain(std::iter::once(0)).collect();
            let mut handle: isize = 0;
            let mut subkey_count: u32 = 0;
            let mut ft = FileTimeRaw { low: 0, high: 0 };
            unsafe {
                if RegOpenKeyExW(raw_predef, wide.as_ptr(), 0, KEY_READ, &mut handle) == 0 {
                    let status = RegQueryInfoKeyW(
                        handle,
                        std::ptr::null_mut(),
                        std::ptr::null_mut(),
                        std::ptr::null_mut(),
                        &mut subkey_count,
                        std::ptr::null_mut(),
                        std::ptr::null_mut(),
                        std::ptr::null_mut(),
                        std::ptr::null_mut(),
                        std::ptr::null_mut(),
                        std::ptr::null_mut(),
                        &mut ft,
                    );
                    let _ = RegCloseKey(handle);
                    if status == 0 {
                        let ts = ((ft.high as u64) << 32) | (ft.low as u64);
                        snapshots.push(UninstallHiveSnapshot {
                            key_path: full,
                            subkey_count,
                            last_write_time_100ns: ts,
                        });
                    }
                }
            }
        }
    }
    snapshots
}

/// Updates `is_running` on a cached app slice using a fresh process snapshot.
pub fn overlay_running_status(apps: &mut [InstalledApp]) {
    let (running_paths, running_names) = collect_running_process_snapshot();
    for app in apps.iter_mut() {
        let exe_or_icon = app
            .executable_path
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(app.display_icon.as_str());
        app.is_running = is_app_running(
            &app.install_location,
            exe_or_icon,
            &running_paths,
            &running_names,
        );
    }
}

/// Scan Windows Uninstall registry hives incrementally: unchanged registry entries reuse
/// cached `InstalledApp` records (including extracted Base64 icons), only parsing/extracting
/// icons for newly added or modified entries.
pub fn scan_uninstall_apps_incremental(cached_apps: &[InstalledApp]) -> Vec<InstalledApp> {
    let mut apps: Vec<InstalledApp> = Vec::new();

    #[cfg(target_os = "windows")]
    {
        use std::collections::HashMap;
        use winreg::enums::*;

        let cached_by_reg: HashMap<String, &InstalledApp> = cached_apps
            .iter()
            .filter(|a| !a.is_custom)
            .filter_map(|a| {
                a.registry_key
                    .as_ref()
                    .map(|rk| (rk.to_ascii_lowercase(), a))
            })
            .collect();

        let (running_paths, running_names) = collect_running_process_snapshot();

        let mut seen_dedup: HashSet<String> = HashSet::new();
        let mut used_ids: HashSet<String> = HashSet::new();
        let mut new_icon_indices: Vec<usize> = Vec::new();

        let uninstall_hives = [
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

        for (hive_label, predef, base_path) in uninstall_hives {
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

                let dedup_key = format!(
                    "{}|{}",
                    name.to_ascii_lowercase(),
                    install_location.to_ascii_lowercase()
                );
                if !seen_dedup.insert(dedup_key) {
                    continue;
                }

                let full_reg_key = format!("{}\\{}\\{}", hive_label, base_path, sub_name);
                let full_reg_lower = full_reg_key.to_ascii_lowercase();

                if let Some(prev) = cached_by_reg.get(&full_reg_lower) {
                    if prev.name == name
                        && prev.version == version
                        && prev.install_location == install_location
                        && prev.display_icon == display_icon
                    {
                        let mut reused = (*prev).clone();
                        if !used_ids.insert(reused.id.clone()) {
                            let mut id = make_app_id(&name);
                            if !used_ids.insert(id.clone()) {
                                id = format!("{}-{}", id, make_app_id(&sub_name));
                                if !used_ids.insert(id.clone()) {
                                    id = format!("{}-{}", id, apps.len() + 1);
                                    used_ids.insert(id.clone());
                                }
                            }
                            reused.id = id;
                        }
                        reused.is_running = is_app_running(
                            &reused.install_location,
                            &reused.display_icon,
                            &running_paths,
                            &running_names,
                        );
                        reused.browser_family = crate::discovery::browsers::detect_browser_family(
                            &reused.name,
                            if reused.install_location.is_empty() {
                                None
                            } else {
                                Some(reused.install_location.as_str())
                            },
                            reused.executable_path.as_deref(),
                        );
                        reused.protection = Some(crate::safety::is_system_protected_app(
                            &reused.name,
                            &reused.publisher,
                            &reused.install_location,
                            &reused.app_group,
                            None,
                            false,
                            reused.uninstall_string.as_deref(),
                        ));
                        apps.push(reused);
                        continue;
                    }
                }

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

                let browser_family = crate::discovery::browsers::detect_browser_family(
                    &name,
                    if install_location.is_empty() {
                        None
                    } else {
                        Some(install_location.as_str())
                    },
                    None,
                );
                let protection = Some(crate::safety::is_system_protected_app(
                    &name,
                    &publisher,
                    &install_location,
                    &app_group,
                    None,
                    sys_comp == 1,
                    uninstall_string.as_deref(),
                ));

                new_icon_indices.push(apps.len());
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
                    protection,
                    browser_family,
                });
            }
        }

        if !new_icon_indices.is_empty() {
            // Extract icons only for new/changed apps
            let pairs: Vec<(usize, String, String)> = new_icon_indices
                .iter()
                .map(|&idx| {
                    (
                        idx,
                        apps[idx].display_icon.clone(),
                        apps[idx].install_location.clone(),
                    )
                })
                .collect();
            let extracted: Vec<(usize, Option<String>)> = std::thread::scope(|s| {
                let chunk_size = (pairs.len() / 4).max(1);
                let handles: Vec<_> = pairs
                    .chunks(chunk_size)
                    .map(|chunk| {
                        s.spawn(move || {
                            chunk
                                .iter()
                                .map(|(idx, icon, loc)| {
                                    (*idx, super::icons::extract_icon_base64(icon, loc))
                                })
                                .collect::<Vec<_>>()
                        })
                    })
                    .collect();
                handles
                    .into_iter()
                    .filter_map(|h| h.join().ok())
                    .flatten()
                    .collect()
            });
            for (idx, icon_b64) in extracted {
                apps[idx].icon_base64 = icon_b64;
            }
        }
    }

    #[cfg(not(target_os = "windows"))]
    let _ = cached_apps;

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

    apps.sort_by(|a, b| {
        a.name
            .to_ascii_lowercase()
            .cmp(&b.name.to_ascii_lowercase())
    });
    apps
}

/// Scan Windows Uninstall registry hives for installed desktop applications.
pub fn scan_uninstall_apps() -> Vec<InstalledApp> {
    scan_uninstall_apps_incremental(&[])
}

fn is_broad_vendor_reg_parent(seg_lower: &str) -> bool {
    matches!(
        seg_lower,
        "microsoft"
            | "windows"
            | "classes"
            | "policies"
            | "registeredapplications"
            | "appdatalow"
            | "odbc"
            | "clients"
            | "wow6432node"
            | "wow6432node\\microsoft"
            | "currentversion"
    )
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
    build_software_registry_candidates_with_aliases(app_name, publisher, primary_reg_key, &[])
        .into_iter()
        .map(|(h, s, _, _)| (h, s))
        .collect()
}

pub fn build_software_registry_candidates_with_aliases(
    app_name: &str,
    publisher: &str,
    primary_reg_key: Option<&str>,
    extra_aliases: &[String],
) -> Vec<(&'static str, String, ConfidenceLevel, String)> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut candidates: Vec<(&'static str, String, ConfidenceLevel, String)> = Vec::new();

    let mut push_candidate = |hive: &'static str,
                                sub: String,
                                allow_broad: bool,
                                conf: ConfidenceLevel,
                                reason: String| {
        let clean_sub = sub.trim().replace('/', "\\").trim_matches('\\').to_string();
        if clean_sub.is_empty() {
            return;
        }
        if !allow_broad && is_broad_registry_candidate(&clean_sub) {
            return;
        }
        let dedup = format!("{}\\{}", hive, clean_sub).to_ascii_lowercase();
        if seen.insert(dedup) {
            candidates.push((hive, clean_sub, conf, reason));
        }
    };

    if let Some(primary) = primary_reg_key {
        if let Ok((hive, sub)) = split_hive_and_path(primary) {
            push_candidate(
                hive,
                sub,
                true,
                ConfidenceLevel::Confirmed,
                "Windows Uninstall registry entry".to_string(),
            );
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

    let mut name_variants: Vec<String> = Vec::new();
    for v in [clean_name, short_name, no_spaces.as_str()] {
        if v.len() >= 3 && !name_variants.iter().any(|x| x.eq_ignore_ascii_case(v)) {
            name_variants.push(v.to_string());
        }
    }
    for alias in extra_aliases {
        let trimmed = alias.trim();
        if trimmed.len() >= 3
            && !name_variants
                .iter()
                .any(|x| x.eq_ignore_ascii_case(trimmed))
        {
            name_variants.push(trimmed.to_string());
        }
    }

    for name_variant in &name_variants {
        for pub_variant in [clean_pub, short_pub, pub_no_spaces.as_str()] {
            if pub_variant.len() >= 2 && !pub_variant.eq_ignore_ascii_case(name_variant) {
                let reason = format!("Publisher/App registry key ({}\\{})", pub_variant, name_variant);
                push_candidate(
                    "HKCU",
                    format!("Software\\{}\\{}", pub_variant, name_variant),
                    false,
                    ConfidenceLevel::Confirmed,
                    reason.clone(),
                );
                push_candidate(
                    "HKLM",
                    format!("SOFTWARE\\{}\\{}", pub_variant, name_variant),
                    false,
                    ConfidenceLevel::Confirmed,
                    reason.clone(),
                );
                push_candidate(
                    "HKLM",
                    format!("SOFTWARE\\WOW6432Node\\{}\\{}", pub_variant, name_variant),
                    false,
                    ConfidenceLevel::Confirmed,
                    reason,
                );
            }
        }
        let direct_reason = format!("Software registry key ({})", name_variant);
        push_candidate(
            "HKCU",
            format!("Software\\{}", name_variant),
            false,
            ConfidenceLevel::Probable,
            direct_reason.clone(),
        );
        push_candidate(
            "HKLM",
            format!("SOFTWARE\\{}", name_variant),
            false,
            ConfidenceLevel::Probable,
            direct_reason.clone(),
        );
        push_candidate(
            "HKLM",
            format!("SOFTWARE\\WOW6432Node\\{}", name_variant),
            false,
            ConfidenceLevel::Probable,
            direct_reason,
        );
    }

    candidates
}

#[cfg(target_os = "windows")]
fn path_starts_with_install_dir(raw_val: &str, install_lower: &str) -> bool {
    let cleaned = raw_val
        .trim()
        .trim_matches('"')
        .replace('/', "\\")
        .to_ascii_lowercase();
    if cleaned.is_empty() || install_lower.is_empty() {
        return false;
    }
    // Strip trailing command arguments (e.g. `"C:\Program Files\App\app.exe" "%1"`)
    let exe_part = if raw_val.trim().starts_with('"') {
        raw_val
            .trim()
            .strip_prefix('"')
            .and_then(|s| s.split('"').next())
            .unwrap_or(raw_val)
            .replace('/', "\\")
            .to_ascii_lowercase()
    } else if let Some(idx) = cleaned.find(".exe") {
        cleaned[..idx + 4].to_string()
    } else if let Some(idx) = cleaned.find(".dll") {
        cleaned[..idx + 4].to_string()
    } else {
        cleaned
    };

    if exe_part == install_lower {
        return true;
    }
    let prefix = if install_lower.ends_with('\\') {
        install_lower.to_string()
    } else {
        format!("{}\\", install_lower)
    };
    exe_part.starts_with(&prefix)
}

#[cfg(target_os = "windows")]
fn collect_registry_entry_if_present(
    hive: &str,
    sub: &str,
    conf: ConfidenceLevel,
    reason: String,
    allow_empty: bool,
    seen: &mut HashSet<String>,
    results: &mut Vec<RegistryEntry>,
) {
    use winreg::enums::KEY_READ;
    let dedup = format!("{}\\{}", hive, sub).to_ascii_lowercase();
    if seen.contains(&dedup) {
        return;
    }
    let Ok(root) = open_predef_hive(hive) else {
        return;
    };
    let Ok(key) = root.open_subkey_with_flags(sub, KEY_READ) else {
        return;
    };
    let value_count = key.enum_values().count() as u32;
    let has_subkeys = key.enum_keys().next().is_some();
    if value_count == 0 && !has_subkeys && !allow_empty {
        return;
    }
    seen.insert(dedup);
    results.push(RegistryEntry {
        hive: hive.to_string(),
        key_path: sub.to_string(),
        value_count,
        tokenized_path: Some(format!("{}\\{}", hive, sub)),
        confidence: Some(conf),
        reason: Some(reason),
    });
}

/// Find registry entries likely belonging to an application for footprint inspection & packing.
pub fn find_matching_registry_keys(
    app_name: &str,
    publisher: &str,
    primary_reg_key: Option<&str>,
) -> Vec<RegistryEntry> {
    find_matching_registry_keys_deep(app_name, publisher, primary_reg_key, None, &[], &[], &[])
}

/// Deep Revo/BCUninstaller-grade registry discovery:
/// - Uninstall & explicit (`app.info` / `games_db`) keys
/// - Software `<Vendor>\<App>` and 2-level vendor-nested scan across `HKCU\Software`, `HKLM\SOFTWARE`, `HKLM\SOFTWARE\WOW6432Node`
/// - Windows `App Paths\<exe>`, `Classes\Applications\<exe>`, install-linked `Services`, and install-linked `CLSID`/`ProgID`
pub fn find_matching_registry_keys_deep(
    app_name: &str,
    publisher: &str,
    primary_reg_key: Option<&str>,
    install_location: Option<&str>,
    exe_names: &[String],
    extra_aliases: &[String],
    explicit_keys: &[(String, String)],
) -> Vec<RegistryEntry> {
    let mut results: Vec<RegistryEntry> = Vec::new();

    #[cfg(target_os = "windows")]
    {
        use winreg::enums::*;

        let mut seen: HashSet<String> = HashSet::new();

        // 1. Explicit keys (e.g. Unity app.info or games_db.rs)
        for (raw_key, reason) in explicit_keys {
            if let Ok((hive, sub)) = split_hive_and_path(raw_key) {
                collect_registry_entry_if_present(
                    hive,
                    &sub,
                    ConfidenceLevel::Confirmed,
                    reason.clone(),
                    false,
                    &mut seen,
                    &mut results,
                );
            }
        }

        // 2. Standard Uninstall + Software candidates (including PE aliases)
        let candidates = build_software_registry_candidates_with_aliases(
            app_name,
            publisher,
            primary_reg_key,
            extra_aliases,
        );
        for (hive, sub, conf, reason) in candidates {
            collect_registry_entry_if_present(
                hive,
                &sub,
                conf,
                reason,
                primary_reg_key.is_some(),
                &mut seen,
                &mut results,
            );
        }

        // 3. 2-level vendor-nested scan (<HiveRoot>\<Vendor>\<App>) when Publisher is unknown or non-standard
        let mut match_tokens: Vec<String> = Vec::new();
        let clean_name = app_name.trim();
        let short_name = clean_name
            .split(&['(', '['][..])
            .next()
            .unwrap_or(clean_name)
            .trim();
        let no_spaces: String = short_name.chars().filter(|c| !c.is_whitespace()).collect();
        for tok in [clean_name, short_name, no_spaces.as_str()] {
            if tok.len() >= 3 && !match_tokens.iter().any(|t| t.eq_ignore_ascii_case(tok)) {
                match_tokens.push(tok.to_ascii_lowercase());
            }
        }
        for alias in extra_aliases {
            let t = alias.trim();
            if t.len() >= 3 && !match_tokens.iter().any(|x| x.eq_ignore_ascii_case(t)) {
                match_tokens.push(t.to_ascii_lowercase());
            }
        }

        let vendor_roots = [
            ("HKCU", "Software"),
            ("HKLM", "SOFTWARE"),
            ("HKLM", r"SOFTWARE\WOW6432Node"),
        ];
        for (hive, base) in vendor_roots {
            let Ok(root) = open_predef_hive(hive) else {
                continue;
            };
            let Ok(base_key) = root.open_subkey_with_flags(base, KEY_READ) else {
                continue;
            };
            for vendor_res in base_key.enum_keys() {
                let Ok(vendor) = vendor_res else {
                    continue;
                };
                let v_lower = vendor.to_ascii_lowercase();
                if is_broad_vendor_reg_parent(&v_lower) {
                    continue;
                }
                let Ok(vendor_key) = base_key.open_subkey_with_flags(&vendor, KEY_READ) else {
                    continue;
                };
                for app_res in vendor_key.enum_keys() {
                    let Ok(sub_app) = app_res else {
                        continue;
                    };
                    let app_lower = sub_app.to_ascii_lowercase();
                    let exact = match_tokens.iter().any(|t| *t == app_lower);
                    let fuzzy = !exact
                        && app_lower.len() >= 5
                        && match_tokens
                            .iter()
                            .any(|t| t.len() >= 5 && (app_lower.contains(t) || t.contains(&app_lower)));
                    if exact || fuzzy {
                        let full_sub = format!("{}\\{}\\{}", base, vendor, sub_app);
                        let (conf, reason) = if exact {
                            (
                                ConfidenceLevel::Probable,
                                format!("2-level vendor registry match ({}\\{})", vendor, sub_app),
                            )
                        } else {
                            (
                                ConfidenceLevel::Possible,
                                format!(
                                    "Possible 2-level vendor registry match ({}\\{})",
                                    vendor, sub_app
                                ),
                            )
                        };
                        collect_registry_entry_if_present(
                            hive,
                            &full_sub,
                            conf,
                            reason,
                            false,
                            &mut seen,
                            &mut results,
                        );
                    }
                }
            }
        }

        // 4. Windows App Paths & Classes\Applications\<exe>
        for exe in exe_names {
            let clean_exe = exe.trim();
            if clean_exe.is_empty() || !clean_exe.to_ascii_lowercase().ends_with(".exe") {
                continue;
            }
            for hive in ["HKLM", "HKCU"] {
                let app_path_sub = format!(
                    r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\{}",
                    clean_exe
                );
                let fixed_sub = if hive == "HKCU" {
                    format!(
                        r"Software\Microsoft\Windows\CurrentVersion\App Paths\{}",
                        clean_exe
                    )
                } else {
                    app_path_sub
                };
                collect_registry_entry_if_present(
                    hive,
                    &fixed_sub,
                    ConfidenceLevel::Confirmed,
                    format!("Windows App Paths registration ({})", clean_exe),
                    false,
                    &mut seen,
                    &mut results,
                );

                let apps_sub = if hive == "HKCU" {
                    format!(r"Software\Classes\Applications\{}", clean_exe)
                } else {
                    format!(r"SOFTWARE\Classes\Applications\{}", clean_exe)
                };
                collect_registry_entry_if_present(
                    hive,
                    &apps_sub,
                    ConfidenceLevel::Probable,
                    format!("Windows Applications registration ({})", clean_exe),
                    false,
                    &mut seen,
                    &mut results,
                );
            }
        }

        // 5. install_location-linked Windows Services & Classes/CLSID/ProgID
        if let Some(inst) = install_location
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let inst_lower = inst
                .replace('/', "\\")
                .trim_end_matches('\\')
                .to_ascii_lowercase();
            if inst_lower.len() > 3 && !is_broad_registry_candidate(&inst_lower) {
                // Services
                if let Ok(hklm) = open_predef_hive("HKLM") {
                    if let Ok(svcs) =
                        hklm.open_subkey_with_flags(r"SYSTEM\CurrentControlSet\Services", KEY_READ)
                    {
                        for svc_res in svcs.enum_keys() {
                            let Ok(svc_name) = svc_res else {
                                continue;
                            };
                            let Ok(svc_key) = svcs.open_subkey_with_flags(&svc_name, KEY_READ)
                            else {
                                continue;
                            };
                            let img: String = svc_key.get_value("ImagePath").unwrap_or_default();
                            if !img.is_empty() && path_starts_with_install_dir(&img, &inst_lower) {
                                let sub = format!(r"SYSTEM\CurrentControlSet\Services\{}", svc_name);
                                collect_registry_entry_if_present(
                                    "HKLM",
                                    &sub,
                                    ConfidenceLevel::Confirmed,
                                    format!("Windows Service ImagePath inside install directory ({})", svc_name),
                                    false,
                                    &mut seen,
                                    &mut results,
                                );
                            }
                        }
                    }

                    // ProgIDs in HKLM\SOFTWARE\Classes matching app/publisher tokens whose command points inside install_location
                    if let Ok(classes) = hklm.open_subkey_with_flags(r"SOFTWARE\Classes", KEY_READ) {
                        for cls_res in classes.enum_keys() {
                            let Ok(cls_name) = cls_res else {
                                continue;
                            };
                            let cls_lower = cls_name.to_ascii_lowercase();
                            if cls_lower == "clsid"
                                || cls_lower == "applications"
                                || cls_lower.starts_with('.')
                            {
                                continue;
                            }
                            if !match_tokens
                                .iter()
                                .any(|t| t.len() >= 4 && cls_lower.starts_with(t))
                            {
                                continue;
                            }
                            if let Ok(cmd_key) =
                                classes.open_subkey_with_flags(&format!(r"{}\shell\open\command", cls_name), KEY_READ)
                            {
                                let cmd: String = cmd_key.get_value("").unwrap_or_default();
                                if path_starts_with_install_dir(&cmd, &inst_lower) {
                                    collect_registry_entry_if_present(
                                        "HKLM",
                                        &format!(r"SOFTWARE\Classes\{}", cls_name),
                                        ConfidenceLevel::Confirmed,
                                        format!("ProgID command linked to install directory ({})", cls_name),
                                        false,
                                        &mut seen,
                                        &mut results,
                                    );
                                }
                            }
                        }
                    }
                }

                // HKCU\Software\Classes\CLSID (fast per-user COM scan)
                for (hive, clsid_base) in [
                    ("HKCU", r"Software\Classes\CLSID"),
                    ("HKLM", r"SOFTWARE\Classes\CLSID"),
                ] {
                    let Ok(root) = open_predef_hive(hive) else {
                        continue;
                    };
                    let Ok(clsids) = root.open_subkey_with_flags(clsid_base, KEY_READ) else {
                        continue;
                    };
                    for clsid_res in clsids.enum_keys() {
                        let Ok(clsid) = clsid_res else {
                            continue;
                        };
                        if !clsid.starts_with('{') {
                            continue;
                        }
                        let Ok(clsid_key) = clsids.open_subkey_with_flags(&clsid, KEY_READ) else {
                            continue;
                        };
                        let mut linked = false;
                        for server_sub in ["InprocServer32", "LocalServer32"] {
                            if let Ok(srv) = clsid_key.open_subkey_with_flags(server_sub, KEY_READ)
                            {
                                let srv_path: String = srv.get_value("").unwrap_or_default();
                                if !srv_path.is_empty()
                                    && path_starts_with_install_dir(&srv_path, &inst_lower)
                                {
                                    linked = true;
                                    break;
                                }
                            }
                        }
                        if linked {
                            collect_registry_entry_if_present(
                                hive,
                                &format!("{}\\{}", clsid_base, clsid),
                                ConfidenceLevel::Confirmed,
                                format!("COM CLSID server linked to install directory ({})", clsid),
                                false,
                                &mut seen,
                                &mut results,
                            );
                        }
                    }
                }
            }
        }
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = (
            app_name,
            publisher,
            primary_reg_key,
            install_location,
            exe_names,
            extra_aliases,
            explicit_keys,
        );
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

        let aliased = build_software_registry_candidates_with_aliases(
            "DB Browser for SQLite",
            "",
            None,
            &["sqlitebrowser".to_string()],
        );
        assert!(aliased
            .iter()
            .any(|(h, s, c, _)| *h == "HKCU"
                && s == r"Software\sqlitebrowser"
                && *c == ConfidenceLevel::Probable));
    }

    #[test]
    fn services_parent_key_is_protected_from_delete() {
        assert!(delete_registry_subtree("HKLM", r"SYSTEM\CurrentControlSet\Services").is_err());
    }

    #[test]
    fn protected_env_vars_and_path_segment_merge_filter_never_wipe_system_path() {
        assert!(is_protected_env_var("PATH"));
        assert!(is_protected_env_var("Path"));
        assert!(is_protected_env_var("PATHEXT"));
        assert!(remove_env_var("system", "PATH").is_err());
        assert!(write_env_var("system", "PATH", "").is_err());

        let base_path =
            r"C:\Windows\System32;C:\Windows\System32\WindowsPowerShell\v1.0\;C:\Program Files\nodejs";
        let (merged, changed) =
            merge_semicolon_path_list(base_path, r"C:\Windows\System32;D:\SDKs\flutter\bin");
        assert!(changed);
        assert!(merged.contains(r"C:\Windows\System32\WindowsPowerShell\v1.0\"));
        assert!(merged.contains(r"D:\SDKs\flutter\bin"));

        let (filtered, removed) = filter_out_path_segments(
            &merged,
            &[r"D:\SDKs\flutter".to_string()],
        );
        assert!(removed);
        assert!(filtered.contains(r"C:\Windows\System32\WindowsPowerShell\v1.0\"));
        assert!(filtered.contains(r"C:\Program Files\nodejs"));
        assert!(!filtered.contains(r"D:\SDKs\flutter\bin"));
    }
}
