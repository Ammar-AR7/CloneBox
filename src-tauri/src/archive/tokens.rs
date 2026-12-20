use crate::discovery::registry::RegistryKeyDump;
use crate::models::AppFootprint;
use std::collections::HashMap;
use std::path::Path;

#[derive(Debug, Clone)]
pub struct TokenContext {
    /// Ordered replacement pairs `(token, concrete_path)`.
    /// On tokenization, concrete paths are matched longest-first.
    pub pairs: Vec<(String, String)>,
}

fn expand_env_vars(raw: &str, env_map: &HashMap<String, String>) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        if let Some(end) = after.find('%') {
            let var_name = &after[..end];
            if !var_name.is_empty() {
                if let Some(val) = env_map
                    .iter()
                    .find(|(k, _)| k.eq_ignore_ascii_case(var_name))
                    .map(|(_, v)| v.clone())
                    .or_else(|| std::env::var(var_name).ok())
                {
                    out.push_str(&val);
                    rest = &after[end + 1..];
                    continue;
                }
            }
            out.push('%');
            out.push_str(var_name);
            out.push('%');
            rest = &after[end + 1..];
        } else {
            out.push('%');
            out.push_str(after);
            rest = "";
        }
    }
    out.push_str(rest);
    out
}

#[cfg(target_os = "windows")]
fn read_shell_folder_path(
    hkcu_or_hklm: winreg::HKEY,
    val_name: &str,
    env_map: &HashMap<String, String>,
) -> Option<String> {
    use winreg::enums::KEY_READ;
    use winreg::RegKey;

    let root = RegKey::predef(hkcu_or_hklm);
    for sub in [
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders",
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\Shell Folders",
    ] {
        if let Ok(key) = root.open_subkey_with_flags(sub, KEY_READ) {
            if let Ok(raw) = key.get_value::<String, _>(val_name) {
                let expanded = expand_env_vars(raw.trim(), env_map);
                let clean = normalize_dir_str(&expanded);
                if !clean.is_empty() && !clean.contains('%') {
                    return Some(clean);
                }
            }
        }
    }
    None
}

/// Collects standard Windows environment + Known Folder paths for tokenization & restoration.
pub fn collect_current_standard_env() -> HashMap<String, String> {
    let mut standard_env = HashMap::new();
    for key in [
        "USERPROFILE",
        "APPDATA",
        "LOCALAPPDATA",
        "PROGRAMDATA",
        "ProgramFiles",
        "ProgramFiles(x86)",
        "PUBLIC",
    ] {
        if let Ok(val) = std::env::var(key) {
            standard_env.insert(key.to_string(), val);
        }
    }

    // Fallbacks when running in minimal environments
    if !standard_env.contains_key("USERPROFILE") {
        if let Ok(home) = std::env::var("HOME") {
            standard_env.insert("USERPROFILE".to_string(), home);
        }
    }
    if let Some(user_profile) = standard_env.get("USERPROFILE").cloned() {
        standard_env
            .entry("APPDATA".to_string())
            .or_insert_with(|| format!("{}\\AppData\\Roaming", user_profile));
        standard_env
            .entry("LOCALAPPDATA".to_string())
            .or_insert_with(|| format!("{}\\AppData\\Local", user_profile));
    }
    standard_env
        .entry("PROGRAMDATA".to_string())
        .or_insert_with(|| "C:\\ProgramData".to_string());
    standard_env
        .entry("ProgramFiles".to_string())
        .or_insert_with(|| "C:\\Program Files".to_string());
    standard_env
        .entry("ProgramFiles(x86)".to_string())
        .or_insert_with(|| "C:\\Program Files (x86)".to_string());

    #[cfg(target_os = "windows")]
    {
        use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
        if let Some(saved_games) = read_shell_folder_path(
            HKEY_CURRENT_USER,
            "{4C5C32FF-BB9D-43B0-B5B4-2D72E54EAAA4}",
            &standard_env,
        ) {
            standard_env.insert("SAVED_GAMES".to_string(), saved_games);
        }
        if let Some(docs) =
            read_shell_folder_path(HKEY_CURRENT_USER, "Personal", &standard_env)
        {
            standard_env.insert("DOCUMENTS".to_string(), docs);
        }
        if let Some(pub_docs) =
            read_shell_folder_path(HKEY_LOCAL_MACHINE, "Common Documents", &standard_env)
        {
            standard_env.insert("PUBLIC_DOCUMENTS".to_string(), pub_docs);
        }
        if let Some(local_low) = read_shell_folder_path(
            HKEY_CURRENT_USER,
            "{A520A1A4-1780-4FF6-BD18-167343C5AF16}",
            &standard_env,
        ) {
            standard_env.insert("LOCALAPPDATA_LOW".to_string(), local_low);
        }
    }

    ensure_derived_standard_env(&mut standard_env);
    standard_env
}

fn find_env_ci(env: &HashMap<String, String>, key: &str) -> Option<String> {
    env.get(key).cloned().or_else(|| {
        env.iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(key))
            .map(|(_, v)| v.clone())
    })
}

fn ensure_derived_standard_env(standard_env: &mut HashMap<String, String>) {
    let user_profile = find_env_ci(standard_env, "USERPROFILE");
    let local_appdata = find_env_ci(standard_env, "LOCALAPPDATA");
    let public_dir = find_env_ci(standard_env, "PUBLIC");

    if find_env_ci(standard_env, "LOCALAPPDATA_LOW").is_none() {
        if let Some(ref up) = user_profile {
            let clean = normalize_dir_str(up);
            if !clean.is_empty() {
                standard_env.insert(
                    "LOCALAPPDATA_LOW".to_string(),
                    format!("{}\\AppData\\LocalLow", clean),
                );
            }
        } else if let Some(ref la) = local_appdata {
            if let Some(parent) = Path::new(la).parent() {
                standard_env.insert(
                    "LOCALAPPDATA_LOW".to_string(),
                    parent.join("LocalLow").to_string_lossy().to_string(),
                );
            }
        }
    }

    if find_env_ci(standard_env, "SAVED_GAMES").is_none() {
        if let Some(ref up) = user_profile {
            let clean = normalize_dir_str(up);
            if !clean.is_empty() {
                standard_env.insert(
                    "SAVED_GAMES".to_string(),
                    format!("{}\\Saved Games", clean),
                );
            }
        }
    }

    if find_env_ci(standard_env, "DOCUMENTS").is_none() {
        if let Some(ref up) = user_profile {
            let clean = normalize_dir_str(up);
            if !clean.is_empty() {
                standard_env.insert("DOCUMENTS".to_string(), format!("{}\\Documents", clean));
            }
        }
    }

    if find_env_ci(standard_env, "PUBLIC_DOCUMENTS").is_none() {
        if let Some(ref pub_root) = public_dir {
            let clean = normalize_dir_str(pub_root);
            if !clean.is_empty() {
                standard_env.insert(
                    "PUBLIC_DOCUMENTS".to_string(),
                    format!("{}\\Documents", clean),
                );
            }
        } else {
            standard_env.insert(
                "PUBLIC_DOCUMENTS".to_string(),
                "C:\\Users\\Public\\Documents".to_string(),
            );
        }
    }
}

impl TokenContext {
    pub fn with_roots(
        standard_env: &HashMap<String, String>,
        install_roots: &HashMap<String, String>,
        heavy_dirs: &HashMap<String, String>,
    ) -> Self {
        let mut effective_env = standard_env.clone();
        ensure_derived_standard_env(&mut effective_env);

        let mut pairs: Vec<(String, String)> = Vec::new();

        for (dir_id, path) in heavy_dirs {
            let clean = normalize_dir_str(path);
            if !clean.is_empty() {
                pairs.push((format!("{{{{HEAVY_DIR:{}}}}}", dir_id), clean));
            }
        }
        for (app_id, path) in install_roots {
            let clean = normalize_dir_str(path);
            if !clean.is_empty() {
                pairs.push((format!("{{{{INSTALL_ROOT:{}}}}}", app_id), clean));
            }
        }

        let standard_keys = [
            ("{{LOCALAPPDATA_LOW}}", "LOCALAPPDATA_LOW"),
            ("{{SAVED_GAMES}}", "SAVED_GAMES"),
            ("{{DOCUMENTS}}", "DOCUMENTS"),
            ("{{PUBLIC_DOCUMENTS}}", "PUBLIC_DOCUMENTS"),
            ("{{APPDATA}}", "APPDATA"),
            ("{{LOCALAPPDATA}}", "LOCALAPPDATA"),
            ("{{PROGRAMDATA}}", "PROGRAMDATA"),
            ("{{PROGRAM_FILES_X86}}", "ProgramFiles(x86)"),
            ("{{PROGRAM_FILES}}", "ProgramFiles"),
            ("{{USER_PROFILE}}", "USERPROFILE"),
        ];
        for (token, env_key) in standard_keys {
            if let Some(val) = find_env_ci(&effective_env, env_key) {
                let clean = normalize_dir_str(&val);
                if !clean.is_empty() {
                    pairs.push((token.to_string(), clean));
                }
            }
        }

        // Longest concrete paths first so nested paths like APPDATA / LOCALAPPDATA_LOW / SAVED_GAMES / DOCUMENTS win over USERPROFILE
        pairs.sort_by(|a, b| {
            b.1.len()
                .cmp(&a.1.len())
                .then_with(|| token_priority(&a.0).cmp(&token_priority(&b.0)))
                .then_with(|| a.0.cmp(&b.0))
        });

        Self { pairs }
    }

    pub fn from_current_env(
        footprints: &[AppFootprint],
        install_root_overrides: &HashMap<String, String>,
        heavy_dir_overrides: &HashMap<String, String>,
    ) -> Self {
        let standard_env = collect_current_standard_env();

        let mut install_roots = HashMap::new();
        let mut heavy_dirs = HashMap::new();

        for fp in footprints {
            if let Some(ref loc) = fp.install_location {
                if !loc.trim().is_empty() {
                    install_roots.insert(fp.app_id.clone(), loc.clone());
                }
            }
            for dir in fp.cache_paths.iter().chain(fp.relocation_items.iter()) {
                if !dir.path.trim().is_empty() {
                    heavy_dirs.insert(dir.id.clone(), dir.path.clone());
                }
            }
        }

        for (app_id, ov) in install_root_overrides {
            if !ov.trim().is_empty() {
                install_roots.insert(app_id.clone(), ov.clone());
            }
        }
        for (dir_id, ov) in heavy_dir_overrides {
            if !ov.trim().is_empty() {
                heavy_dirs.insert(dir_id.clone(), ov.clone());
            }
        }

        Self::with_roots(&standard_env, &install_roots, &heavy_dirs)
    }

    pub fn resolve_token_map(&self) -> HashMap<String, String> {
        let mut map = HashMap::with_capacity(self.pairs.len());
        for (tok, val) in &self.pairs {
            map.insert(tok.clone(), val.clone());
        }
        map
    }
}

fn token_priority(token: &str) -> u8 {
    if token.starts_with("{{HEAVY_DIR:") {
        0
    } else if token.starts_with("{{INSTALL_ROOT:") {
        1
    } else {
        2
    }
}

fn normalize_dir_str(raw: &str) -> String {
    let mut s = raw.trim().replace('/', "\\");
    while s.ends_with('\\') && s.len() > 3 {
        s.pop();
    }
    s
}

/// Normalizes path separators (`/` -> `\`) before tokenizing a filesystem path
/// so mixed-slash Windows paths still match longest-first tokens like `{{INSTALL_ROOT:...}}`.
pub fn tokenize_path(input: &str, ctx: &TokenContext) -> String {
    let clean = normalize_dir_str(input);
    if clean.is_empty() {
        return String::new();
    }
    tokenize_string(&clean, ctx)
}

/// Tokenizes concrete paths inside arbitrary text (plain paths, JSON-escaped `\\`, and `/`).
pub fn tokenize_string(input: &str, ctx: &TokenContext) -> String {
    if input.is_empty() || ctx.pairs.is_empty() {
        return input.to_string();
    }

    let mut out = input.to_string();
    for (token, concrete) in &ctx.pairs {
        if concrete.len() < 3 {
            continue;
        }
        let escaped = concrete.replace('\\', "\\\\");
        let forward = concrete.replace('\\', "/");

        // Try escaped (longest) first so `C:\\Foo` isn't partially matched as `C:\Foo`.
        if escaped != *concrete {
            out = replace_path_prefix_case_insensitive(&out, &escaped, token);
        }
        out = replace_path_prefix_case_insensitive(&out, concrete, token);
        if forward != *concrete {
            out = replace_path_prefix_case_insensitive(&out, &forward, token);
        }
    }
    out
}

/// Detokenizes `{{...}}` placeholders back into concrete paths.
/// When `json_escaped` is true, backslashes inside the replacement path are escaped as `\\`.
pub fn detokenize_string(input: &str, ctx: &TokenContext, json_escaped: bool) -> String {
    if !input.contains("{{") {
        return input.to_string();
    }
    let mut out = input.to_string();
    for (token, concrete) in &ctx.pairs {
        if out.contains(token) {
            let replacement = if json_escaped {
                concrete.replace('\\', "\\\\")
            } else {
                concrete.clone()
            };
            out = out.replace(token, &replacement);
        }
    }
    out
}

/// Detokenizes only standard OS tokens (`{{USER_PROFILE}}`, `{{APPDATA}}`, etc.)
/// while leaving `{{HEAVY_DIR:...}}` / `{{INSTALL_ROOT:...}}` intact if not present in `ctx`.
pub fn detokenize_standard_only(input: &str, ctx: &TokenContext) -> String {
    if !input.contains("{{") {
        return input.to_string();
    }
    let mut out = input.to_string();
    for (token, concrete) in &ctx.pairs {
        if !token.starts_with("{{HEAVY_DIR:") && !token.starts_with("{{INSTALL_ROOT:") {
            if out.contains(token) {
                out = out.replace(token, concrete);
            }
        }
    }
    out
}

/// Direct text remapper replacing concrete old paths -> new paths across raw, JSON-escaped (`\\`),
/// and forward-slash (`/`) forms.
pub fn remap_text_config(content: &str, replacements: &[(String, String)]) -> String {
    if content.is_empty() || replacements.is_empty() {
        return content.to_string();
    }
    let mut sorted: Vec<(&str, &str)> = replacements
        .iter()
        .filter(|(old, new)| !old.trim().is_empty() && !old.eq_ignore_ascii_case(new))
        .map(|(o, n)| (o.as_str(), n.as_str()))
        .collect();
    sorted.sort_by(|a, b| b.0.len().cmp(&a.0.len()));

    let mut out = content.to_string();
    for (old_raw, new_raw) in sorted {
        let old_norm = normalize_dir_str(old_raw);
        let new_norm = normalize_dir_str(new_raw);
        if old_norm.is_empty() {
            continue;
        }
        let old_esc = old_norm.replace('\\', "\\\\");
        let new_esc = new_norm.replace('\\', "\\\\");
        if old_esc != old_norm {
            out = replace_path_prefix_case_insensitive(&out, &old_esc, &new_esc);
        }
        out = replace_path_prefix_case_insensitive(&out, &old_norm, &new_norm);
        let old_fwd = old_norm.replace('\\', "/");
        let new_fwd = new_norm.replace('\\', "/");
        if old_fwd != old_norm {
            out = replace_path_prefix_case_insensitive(&out, &old_fwd, &new_fwd);
        }
    }
    out
}

fn is_path_boundary_char(b: u8) -> bool {
    matches!(
        b,
        b'\\' | b'/' | b'"' | b'\'' | b';' | b',' | b' ' | b'\t' | b'\r' | b'\n' | b'=' | b')'
            | b']' | b'}' | b'<' | b'>' | b':'
    )
}

fn replace_path_prefix_case_insensitive(haystack: &str, needle: &str, replacement: &str) -> String {
    if needle.is_empty() || haystack.len() < needle.len() {
        return haystack.to_string();
    }

    let hay_lower = haystack.to_ascii_lowercase();
    let needle_lower = needle.to_ascii_lowercase();
    if hay_lower.len() != haystack.len() {
        // Non-ASCII lowercase changed byte lengths; fall back to exact char-by-char search
        return replace_unicode_case_insensitive(haystack, needle, replacement);
    }

    let hay_bytes = haystack.as_bytes();
    let mut result = String::with_capacity(haystack.len());
    let mut last = 0usize;

    while let Some(rel_idx) = hay_lower[last..].find(&needle_lower) {
        let idx = last + rel_idx;
        let end = idx + needle.len();
        let after_ok = end == hay_bytes.len() || is_path_boundary_char(hay_bytes[end]);
        let before_ok = idx == 0 || !hay_bytes[idx - 1].is_ascii_alphanumeric();
        if after_ok && before_ok {
            result.push_str(&haystack[last..idx]);
            result.push_str(replacement);
            last = end;
        } else {
            let step = haystack[idx..]
                .chars()
                .next()
                .map(|c| c.len_utf8())
                .unwrap_or(1);
            result.push_str(&haystack[last..idx + step]);
            last = idx + step;
        }
    }
    result.push_str(&haystack[last..]);
    result
}

fn replace_unicode_case_insensitive(haystack: &str, needle: &str, replacement: &str) -> String {
    let needle_chars: Vec<char> = needle.chars().flat_map(|c| c.to_lowercase()).collect();
    if needle_chars.is_empty() {
        return haystack.to_string();
    }
    let char_indices: Vec<(usize, char)> = haystack.char_indices().collect();
    let mut out = String::with_capacity(haystack.len());
    let mut i = 0usize;
    while i < char_indices.len() {
        let mut matched_end_char = None;
        if i + needle_chars.len() <= char_indices.len() {
            let mut ok = true;
            for (offset, expected) in needle_chars.iter().enumerate() {
                let mut lower_it = char_indices[i + offset].1.to_lowercase();
                if lower_it.next() != Some(*expected) || lower_it.next().is_some() {
                    ok = false;
                    break;
                }
            }
            if ok {
                let end_idx = i + needle_chars.len();
                let before_ok = i == 0 || !char_indices[i - 1].1.is_alphanumeric();
                let after_ok = end_idx == char_indices.len()
                    || char_indices[end_idx]
                        .1
                        .is_ascii()
                        && is_path_boundary_char(char_indices[end_idx].1 as u8);
                if before_ok && after_ok {
                    matched_end_char = Some(end_idx);
                }
            }
        }
        if let Some(end_idx) = matched_end_char {
            out.push_str(replacement);
            i = end_idx;
        } else {
            out.push(char_indices[i].1);
            i += 1;
        }
    }
    out
}

pub fn is_remappable_config_file(rel_path: &str) -> bool {
    let path = Path::new(rel_path);
    if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
        let lower_name = name.to_ascii_lowercase();
        if matches!(
            lower_name.as_str(),
            ".npmrc" | ".gitconfig" | ".env" | ".bashrc" | ".zshrc" | ".flutter_settings"
        ) {
            return true;
        }
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    matches!(
        ext.as_str(),
        "json" | "ini" | "cfg" | "xml" | "npmrc" | "toml" | "env" | "properties" | "config"
    )
}

pub fn is_json_like_file(rel_path: &str) -> bool {
    Path::new(rel_path)
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.eq_ignore_ascii_case("json"))
        .unwrap_or(false)
}

fn is_utf16_le_candidate_ext(rel_path: &str) -> bool {
    let ext = Path::new(rel_path)
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    matches!(ext.as_str(), "ini" | "xml" | "cfg")
}

fn decode_utf16_le(bytes: &[u8]) -> Option<String> {
    if !bytes.len().is_multiple_of(2) {
        return None;
    }
    let units: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    let text = String::from_utf16(&units).ok()?;
    if text.contains('\0') {
        return None;
    }
    Some(text)
}

fn looks_like_bomless_utf16_le(bytes: &[u8]) -> bool {
    if bytes.len() < 4 || !bytes.len().is_multiple_of(2) {
        return false;
    }
    if bytes.starts_with(&[0xFF, 0xFE]) || bytes.starts_with(&[0xFE, 0xFF]) {
        return false;
    }
    let sample_pairs = (bytes.len() / 2).min(128);
    let mut ascii_le_count = 0usize;
    for pair in bytes.chunks_exact(2).take(sample_pairs) {
        if pair[0] == 0 && pair[1] == 0 {
            return false;
        }
        if pair[1] == 0 && pair[0] != 0 {
            ascii_le_count += 1;
        }
    }
    // Windows UTF-16 LE .ini/.xml/.cfg files overwhelmingly consist of ASCII markup/keys
    ascii_le_count * 10 >= sample_pairs * 4
}

fn encode_utf16_le(text: &str, with_bom: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity((if with_bom { 2 } else { 0 }) + text.len() * 2);
    if with_bom {
        out.extend_from_slice(&[0xFF, 0xFE]);
    }
    for u in text.encode_utf16() {
        out.extend_from_slice(&u.to_le_bytes());
    }
    out
}

fn transform_config_bytes<F>(rel_path: &str, data: &[u8], transform: F) -> Vec<u8>
where
    F: FnOnce(&str) -> String,
{
    const MAX_REMAP_BYTES: usize = 8 * 1024 * 1024;
    if data.len() > MAX_REMAP_BYTES || !is_remappable_config_file(rel_path) {
        return data.to_vec();
    }

    if data.starts_with(&[0xFF, 0xFE]) {
        if let Some(text) = decode_utf16_le(&data[2..]) {
            return encode_utf16_le(&transform(&text), true);
        }
        return data.to_vec();
    }

    if is_utf16_le_candidate_ext(rel_path) && looks_like_bomless_utf16_le(data) {
        if let Some(text) = decode_utf16_le(data) {
            return encode_utf16_le(&transform(&text), false);
        }
    }

    let Ok(text) = std::str::from_utf8(data) else {
        return data.to_vec();
    };
    transform(text).into_bytes()
}

pub fn tokenize_config_bytes(rel_path: &str, data: &[u8], ctx: &TokenContext) -> Vec<u8> {
    if is_android_avd_ini(rel_path) {
        return transform_config_bytes(rel_path, data, |text| tokenize_android_avd_ini(text, ctx));
    }
    if is_pyvenv_cfg(rel_path) {
        return transform_config_bytes(rel_path, data, |text| tokenize_pyvenv_cfg(text, ctx));
    }
    if is_vscode_extensions_json(rel_path) {
        return transform_config_bytes(rel_path, data, |text| {
            tokenize_vscode_extensions_json(text, ctx)
        });
    }
    if is_local_properties(rel_path) {
        return transform_config_bytes(rel_path, data, |text| {
            tokenize_local_properties(text, ctx)
        });
    }
    if is_flutter_settings_json(rel_path) {
        return transform_config_bytes(rel_path, data, |text| {
            tokenize_flutter_settings(text, ctx)
        });
    }
    if is_php_ini(rel_path) {
        return transform_config_bytes(rel_path, data, |text| tokenize_php_ini(text, ctx));
    }
    if is_nuget_config(rel_path) {
        return transform_config_bytes(rel_path, data, |text| tokenize_nuget_config(text, ctx));
    }
    if is_maven_settings_xml(rel_path) {
        return transform_config_bytes(rel_path, data, |text| {
            tokenize_maven_settings_xml(text, ctx)
        });
    }
    transform_config_bytes(rel_path, data, |text| tokenize_string(text, ctx))
}

pub fn detokenize_config_bytes(rel_path: &str, data: &[u8], ctx: &TokenContext) -> Vec<u8> {
    if is_android_avd_ini(rel_path) {
        return transform_config_bytes(rel_path, data, |text| {
            detokenize_android_avd_ini(text, ctx)
        });
    }
    if is_pyvenv_cfg(rel_path) {
        return transform_config_bytes(rel_path, data, |text| detokenize_pyvenv_cfg(text, ctx));
    }
    if is_vscode_extensions_json(rel_path) {
        return transform_config_bytes(rel_path, data, |text| {
            detokenize_vscode_extensions_json(text, ctx)
        });
    }
    if is_local_properties(rel_path) {
        return transform_config_bytes(rel_path, data, |text| {
            detokenize_local_properties(text, ctx)
        });
    }
    if is_flutter_settings_json(rel_path) {
        return transform_config_bytes(rel_path, data, |text| {
            detokenize_flutter_settings(text, ctx)
        });
    }
    if is_php_ini(rel_path) {
        return transform_config_bytes(rel_path, data, |text| detokenize_php_ini(text, ctx));
    }
    if is_nuget_config(rel_path) {
        return transform_config_bytes(rel_path, data, |text| detokenize_nuget_config(text, ctx));
    }
    if is_maven_settings_xml(rel_path) {
        return transform_config_bytes(rel_path, data, |text| {
            detokenize_maven_settings_xml(text, ctx)
        });
    }
    let json_escaped = is_json_like_file(rel_path);
    transform_config_bytes(rel_path, data, |text| {
        detokenize_string(text, ctx, json_escaped)
    })
}

/// Returns `true` if `rel_path` refers to an Android Emulator AVD descriptor `.ini`
/// file under `.android/avd/` (or `avd/`).
pub fn is_android_avd_ini(rel_path: &str) -> bool {
    let norm = rel_path.replace('\\', "/").to_ascii_lowercase();
    norm.ends_with(".ini")
        && (norm.contains("/.android/avd/")
            || norm.starts_with(".android/avd/")
            || norm.contains("/avd/")
            || norm.starts_with("avd/"))
}

/// Returns `true` if `rel_path` refers to a Python virtual environment `pyvenv.cfg` file.
pub fn is_pyvenv_cfg(rel_path: &str) -> bool {
    Path::new(rel_path)
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case("pyvenv.cfg"))
}

/// Returns `true` if `rel_path` refers to a VS Code or Cursor `extensions.json` manifest.
pub fn is_vscode_extensions_json(rel_path: &str) -> bool {
    let norm = rel_path.replace('\\', "/").to_ascii_lowercase();
    norm.ends_with("/extensions.json")
        && (norm.contains("/.vscode/extensions/")
            || norm.contains("/.vscode-insiders/extensions/")
            || norm.contains("/.cursor/extensions/")
            || norm.contains("/vscode/extensions/")
            || norm.starts_with(".vscode/extensions/")
            || norm.starts_with(".vscode-insiders/extensions/")
            || norm.starts_with(".cursor/extensions/"))
}

fn split_line_and_ending(line: &str) -> (&str, &str) {
    if let Some(stripped) = line.strip_suffix("\r\n") {
        (stripped, "\r\n")
    } else if let Some(stripped) = line.strip_suffix('\n') {
        (stripped, "\n")
    } else {
        (line, "")
    }
}

fn rewrite_key_value_lines<F>(content: &str, target_keys_lc: &[&str], mut transform_value: F) -> String
where
    F: FnMut(&str) -> String,
{
    let mut out = String::with_capacity(content.len());
    for raw_line in content.split_inclusive('\n') {
        let (line, ending) = split_line_and_ending(raw_line);
        let trimmed_start = line.trim_start();
        if trimmed_start.is_empty()
            || trimmed_start.starts_with('#')
            || trimmed_start.starts_with(';')
            || trimmed_start.starts_with('[')
        {
            out.push_str(raw_line);
            continue;
        }
        if let Some(eq_idx) = line.find('=') {
            let key_part = &line[..eq_idx];
            let key_lc = key_part.trim().to_ascii_lowercase();
            if target_keys_lc.contains(&key_lc.as_str()) {
                let after_eq = &line[eq_idx + 1..];
                let ws_len = after_eq.len() - after_eq.trim_start().len();
                let leading_ws = &after_eq[..ws_len];
                let value = &after_eq[ws_len..];
                out.push_str(key_part);
                out.push('=');
                out.push_str(leading_ws);
                out.push_str(&transform_value(value));
                out.push_str(ending);
                continue;
            }
        }
        out.push_str(raw_line);
    }
    out
}

const ANDROID_AVD_INI_KEYS: &[&str] = &["path", "path.rel"];
const PYVENV_CFG_KEYS: &[&str] = &["home", "executable", "command"];

/// Tokenizes `path=` and `path.rel=` entries inside `.android/avd/*.ini` while preserving
/// unrelated keys, comments, whitespace, and line endings.
pub fn tokenize_android_avd_ini(content: &str, ctx: &TokenContext) -> String {
    rewrite_key_value_lines(content, ANDROID_AVD_INI_KEYS, |val| tokenize_string(val, ctx))
}

/// Detokenizes `path=` and `path.rel=` entries inside `.android/avd/*.ini`.
pub fn detokenize_android_avd_ini(content: &str, ctx: &TokenContext) -> String {
    rewrite_key_value_lines(content, ANDROID_AVD_INI_KEYS, |val| {
        detokenize_string(val, ctx, false)
    })
}

/// Directly remaps `path=` and `path.rel=` entries inside `.android/avd/*.ini`.
pub fn remap_android_avd_ini(content: &str, replacements: &[(String, String)]) -> String {
    rewrite_key_value_lines(content, ANDROID_AVD_INI_KEYS, |val| {
        remap_text_config(val, replacements)
    })
}

/// Tokenizes `home =`, `executable =`, and `command =` entries inside `pyvenv.cfg` while
/// preserving unrelated keys, comments, whitespace, and line endings.
pub fn tokenize_pyvenv_cfg(content: &str, ctx: &TokenContext) -> String {
    rewrite_key_value_lines(content, PYVENV_CFG_KEYS, |val| tokenize_string(val, ctx))
}

/// Detokenizes `home =`, `executable =`, and `command =` entries inside `pyvenv.cfg`.
pub fn detokenize_pyvenv_cfg(content: &str, ctx: &TokenContext) -> String {
    rewrite_key_value_lines(content, PYVENV_CFG_KEYS, |val| {
        detokenize_string(val, ctx, false)
    })
}

/// Directly remaps `home =`, `executable =`, and `command =` entries inside `pyvenv.cfg`.
pub fn remap_pyvenv_cfg(content: &str, replacements: &[(String, String)]) -> String {
    rewrite_key_value_lines(content, PYVENV_CFG_KEYS, |val| {
        remap_text_config(val, replacements)
    })
}

fn percent_decode_uri(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex_nibble(bytes[i + 1]), hex_nibble(bytes[i + 2])) {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| input.to_string())
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn normalize_vscode_uri_drive(path_fwd: &str) -> String {
    let bytes = path_fwd.as_bytes();
    if bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && bytes[2] == b'/' {
        let drive = (bytes[0] as char).to_ascii_lowercase();
        format!("{}{}", drive, &path_fwd[1..])
    } else {
        path_fwd.to_string()
    }
}

fn format_vscode_file_uri(win_or_fwd_path: &str, encode_drive_colon: bool) -> String {
    let normalized = normalize_vscode_uri_drive(&win_or_fwd_path.replace('\\', "/"));
    let trimmed = normalized.trim_start_matches('/');
    let mut encoded = String::with_capacity(trimmed.len() + 12);
    encoded.push_str("file:///");

    let bytes = trimmed.as_bytes();
    let start_idx = if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        encoded.push((bytes[0] as char).to_ascii_lowercase());
        if encode_drive_colon {
            encoded.push_str("%3A");
        } else {
            encoded.push(':');
        }
        2
    } else {
        0
    };

    for &b in &bytes[start_idx..] {
        if b == b' ' {
            encoded.push_str("%20");
        } else {
            encoded.push(b as char);
        }
    }
    encoded
}

fn rewrite_vscode_location_path(raw: &str, op: &VscodeRewriteOp<'_>) -> String {
    let has_leading_win_slash = {
        let b = raw.as_bytes();
        (b.len() >= 4 && b[0] == b'/' && b[1].is_ascii_alphabetic() && b[2] == b':' && b[3] == b'/')
            || (raw.starts_with("/{{"))
    };
    let inner = if has_leading_win_slash {
        &raw[1..]
    } else {
        raw
    };
    match op {
        VscodeRewriteOp::Tokenize(ctx) => {
            let tok = tokenize_string(inner, ctx);
            if has_leading_win_slash && !tok.starts_with('/') {
                format!("/{}", tok.replace('\\', "/"))
            } else {
                tok
            }
        }
        VscodeRewriteOp::Detokenize(ctx) => {
            let detok = detokenize_string(inner, ctx, false);
            if has_leading_win_slash {
                format!("/{}", normalize_vscode_uri_drive(&detok.replace('\\', "/")))
            } else {
                detok
            }
        }
        VscodeRewriteOp::Remap(reps) => {
            let remapped = remap_text_config(inner, reps);
            if has_leading_win_slash {
                format!(
                    "/{}",
                    normalize_vscode_uri_drive(&remapped.replace('\\', "/"))
                )
            } else {
                remapped
            }
        }
    }
}

fn rewrite_vscode_location_external(raw: &str, op: &VscodeRewriteOp<'_>) -> String {
    let lower = raw.to_ascii_lowercase();
    if let Some(rest) = lower
        .starts_with("file:///")
        .then(|| &raw[8..])
    {
        let encode_colon = rest.len() >= 4 && rest[1..4].eq_ignore_ascii_case("%3a");
        let decoded = percent_decode_uri(rest);
        match op {
            VscodeRewriteOp::Tokenize(ctx) => {
                let tok = tokenize_string(&decoded, ctx);
                format_vscode_file_uri(&tok, false)
            }
            VscodeRewriteOp::Detokenize(ctx) => {
                let detok = detokenize_string(&decoded, ctx, false);
                format_vscode_file_uri(&detok, true)
            }
            VscodeRewriteOp::Remap(reps) => {
                let remapped = remap_text_config(&decoded, reps);
                format_vscode_file_uri(&remapped, encode_colon)
            }
        }
    } else {
        rewrite_vscode_location_path(raw, op)
    }
}

enum VscodeRewriteOp<'a> {
    Tokenize(&'a TokenContext),
    Detokenize(&'a TokenContext),
    Remap(&'a [(String, String)]),
}

fn rewrite_vscode_extensions_json(content: &str, op: VscodeRewriteOp<'_>) -> String {
    let Ok(mut root) = serde_json::from_str::<serde_json::Value>(content) else {
        return content.to_string();
    };
    let Some(items) = root.as_array_mut() else {
        return content.to_string();
    };

    let mut changed = false;
    for item in items.iter_mut() {
        let Some(location) = item.get_mut("location").and_then(|v| v.as_object_mut()) else {
            continue;
        };

        if let Some(val) = location.get_mut("path") {
            if let Some(s) = val.as_str() {
                let updated = rewrite_vscode_location_path(s, &op);
                if updated != s {
                    *val = serde_json::Value::String(updated);
                    changed = true;
                }
            }
        }
        if let Some(val) = location.get_mut("fsPath") {
            if let Some(s) = val.as_str() {
                let updated = match &op {
                    VscodeRewriteOp::Tokenize(ctx) => tokenize_string(s, ctx),
                    VscodeRewriteOp::Detokenize(ctx) => detokenize_string(s, ctx, false),
                    VscodeRewriteOp::Remap(reps) => remap_text_config(s, reps),
                };
                if updated != s {
                    *val = serde_json::Value::String(updated);
                    changed = true;
                }
            }
        }
        if let Some(val) = location.get_mut("external") {
            if let Some(s) = val.as_str() {
                let updated = rewrite_vscode_location_external(s, &op);
                if updated != s {
                    *val = serde_json::Value::String(updated);
                    changed = true;
                }
            }
        }
    }

    if !changed {
        return content.to_string();
    }
    serde_json::to_string_pretty(&root).unwrap_or_else(|_| content.to_string())
}

/// Tokenizes VS Code / Cursor `extensions.json` `location.path`, `location.fsPath`, and
/// `location.external` (`file:///`) fields while preserving all unrelated JSON fields.
pub fn tokenize_vscode_extensions_json(content: &str, ctx: &TokenContext) -> String {
    rewrite_vscode_extensions_json(content, VscodeRewriteOp::Tokenize(ctx))
}

/// Detokenizes VS Code / Cursor `extensions.json` `location.path`, `location.fsPath`, and
/// `location.external` (`file:///`) fields while preserving all unrelated JSON fields.
pub fn detokenize_vscode_extensions_json(content: &str, ctx: &TokenContext) -> String {
    rewrite_vscode_extensions_json(content, VscodeRewriteOp::Detokenize(ctx))
}

/// Directly remaps VS Code / Cursor `extensions.json` `location.path`, `location.fsPath`, and
/// `location.external` (`file:///`) fields while preserving all unrelated JSON fields.
pub fn remap_vscode_extensions_json(content: &str, replacements: &[(String, String)]) -> String {
    rewrite_vscode_extensions_json(content, VscodeRewriteOp::Remap(replacements))
}

// ---------------------------------------------------------------------------
// v2.1.0 Toolchain Config Rewriters (local.properties, .flutter_settings,
// php.ini, NuGet.Config, Maven settings.xml)
// ---------------------------------------------------------------------------

pub fn is_local_properties(rel_path: &str) -> bool {
    Path::new(rel_path)
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case("local.properties"))
}

pub fn is_flutter_settings_json(rel_path: &str) -> bool {
    Path::new(rel_path)
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case(".flutter_settings"))
}

pub fn is_php_ini(rel_path: &str) -> bool {
    Path::new(rel_path)
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case("php.ini"))
}

pub fn is_nuget_config(rel_path: &str) -> bool {
    Path::new(rel_path)
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case("nuget.config"))
}

pub fn is_maven_settings_xml(rel_path: &str) -> bool {
    let norm = rel_path.replace('\\', "/").to_ascii_lowercase();
    norm.ends_with("/.m2/settings.xml")
        || norm.starts_with(".m2/settings.xml")
        || norm.ends_with("/maven/settings.xml")
}

const LOCAL_PROPERTIES_KEYS: &[&str] = &["sdk.dir", "flutter.sdk", "ndk.dir"];
const FLUTTER_SETTINGS_KEYS: &[&str] = &["android-sdk", "jdk-dir", "android-studio-dir"];
const PHP_INI_KEYS: &[&str] = &["extension_dir", "include_path"];

/// Decodes Java `.properties` escaping (`\\` -> `\`, `\:` -> `:`).
fn unescape_java_properties_value(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('\\') => out.push('\\'),
                Some(':') => out.push(':'),
                Some('=') => out.push('='),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(ch);
        }
    }
    out
}

/// Encodes a Windows path for Java `.properties` (`\` -> `\\`, `:` -> `\:`).
fn escape_java_properties_value(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 4);
    for ch in raw.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            ':' => out.push_str("\\:"),
            _ => out.push(ch),
        }
    }
    out
}

fn transform_local_properties<F>(content: &str, mut f: F) -> String
where
    F: FnMut(&str) -> String,
{
    rewrite_key_value_lines(content, LOCAL_PROPERTIES_KEYS, |val| {
        let trimmed = val.trim();
        let unescaped = unescape_java_properties_value(trimmed);
        let replaced = f(&unescaped);
        if replaced.contains("{{") && !replaced.contains('\\') {
            replaced
        } else {
            escape_java_properties_value(&replaced)
        }
    })
}

pub fn tokenize_local_properties(content: &str, ctx: &TokenContext) -> String {
    transform_local_properties(content, |val| tokenize_string(val, ctx))
}

pub fn detokenize_local_properties(content: &str, ctx: &TokenContext) -> String {
    transform_local_properties(content, |val| detokenize_string(val, ctx, false))
}

pub fn remap_local_properties(content: &str, replacements: &[(String, String)]) -> String {
    transform_local_properties(content, |val| remap_text_config(val, replacements))
}

fn transform_flutter_settings<F>(content: &str, mut f: F) -> String
where
    F: FnMut(&str) -> String,
{
    let Ok(mut root) = serde_json::from_str::<serde_json::Value>(content) else {
        return content.to_string();
    };
    let Some(obj) = root.as_object_mut() else {
        return content.to_string();
    };
    let mut changed = false;
    for key in FLUTTER_SETTINGS_KEYS {
        if let Some(serde_json::Value::String(val)) = obj.get_mut(*key) {
            let next = f(val);
            if next != *val {
                *val = next;
                changed = true;
            }
        }
    }
    if changed {
        serde_json::to_string_pretty(&root).unwrap_or_else(|_| content.to_string())
    } else {
        content.to_string()
    }
}

pub fn tokenize_flutter_settings(content: &str, ctx: &TokenContext) -> String {
    transform_flutter_settings(content, |val| tokenize_string(val, ctx))
}

pub fn detokenize_flutter_settings(content: &str, ctx: &TokenContext) -> String {
    transform_flutter_settings(content, |val| detokenize_string(val, ctx, false))
}

pub fn remap_flutter_settings(content: &str, replacements: &[(String, String)]) -> String {
    transform_flutter_settings(content, |val| remap_text_config(val, replacements))
}

fn transform_php_ini<F>(content: &str, mut f: F) -> String
where
    F: FnMut(&str) -> String,
{
    rewrite_key_value_lines(content, PHP_INI_KEYS, |val| {
        let trimmed = val.trim();
        let (quote, inner) = if trimmed.len() >= 2
            && ((trimmed.starts_with('"') && trimmed.ends_with('"'))
                || (trimmed.starts_with('\'') && trimmed.ends_with('\'')))
        {
            (Some(trimmed.as_bytes()[0] as char), &trimmed[1..trimmed.len() - 1])
        } else {
            (None, trimmed)
        };
        let next = f(inner);
        match quote {
            Some(q) => format!("{}{}{}", q, next, q),
            None => next,
        }
    })
}

pub fn tokenize_php_ini(content: &str, ctx: &TokenContext) -> String {
    transform_php_ini(content, |val| tokenize_string(val, ctx))
}

pub fn detokenize_php_ini(content: &str, ctx: &TokenContext) -> String {
    transform_php_ini(content, |val| detokenize_string(val, ctx, false))
}

pub fn remap_php_ini(content: &str, replacements: &[(String, String)]) -> String {
    transform_php_ini(content, |val| remap_text_config(val, replacements))
}

fn transform_xml_attr_for_key<F>(content: &str, key_name: &str, mut f: F) -> String
where
    F: FnMut(&str) -> String,
{
    let needle_key = format!("key=\"{}\"", key_name);
    let mut out = String::with_capacity(content.len());
    for line in content.split_inclusive('\n') {
        if line
            .to_ascii_lowercase()
            .contains(&needle_key.to_ascii_lowercase())
        {
            if let Some(val_start_rel) = line.to_ascii_lowercase().find("value=\"") {
                let abs_start = val_start_rel + "value=\"".len();
                if let Some(val_end_rel) = line[abs_start..].find('"') {
                    let abs_end = abs_start + val_end_rel;
                    let old_val = &line[abs_start..abs_end];
                    let new_val = f(old_val);
                    out.push_str(&line[..abs_start]);
                    out.push_str(&new_val);
                    out.push_str(&line[abs_end..]);
                    continue;
                }
            }
        }
        out.push_str(line);
    }
    out
}

pub fn tokenize_nuget_config(content: &str, ctx: &TokenContext) -> String {
    transform_xml_attr_for_key(content, "globalPackagesFolder", |val| {
        tokenize_string(val, ctx)
    })
}

pub fn detokenize_nuget_config(content: &str, ctx: &TokenContext) -> String {
    transform_xml_attr_for_key(content, "globalPackagesFolder", |val| {
        detokenize_string(val, ctx, false)
    })
}

pub fn remap_nuget_config(content: &str, replacements: &[(String, String)]) -> String {
    transform_xml_attr_for_key(content, "globalPackagesFolder", |val| {
        remap_text_config(val, replacements)
    })
}

fn transform_xml_tag_body<F>(content: &str, tag: &str, mut f: F) -> String
where
    F: FnMut(&str) -> String,
{
    let open = format!("<{}>", tag);
    let close = format!("</{}>", tag);
    let lower_content = content.to_ascii_lowercase();
    let open_lc = open.to_ascii_lowercase();
    let close_lc = close.to_ascii_lowercase();

    let mut out = String::with_capacity(content.len());
    let mut cursor = 0usize;
    while let Some(open_rel) = lower_content[cursor..].find(&open_lc) {
        let body_start = cursor + open_rel + open.len();
        if let Some(close_rel) = lower_content[body_start..].find(&close_lc) {
            let body_end = body_start + close_rel;
            out.push_str(&content[cursor..body_start]);
            let inner = &content[body_start..body_end];
            out.push_str(&f(inner));
            out.push_str(&content[body_end..body_end + close.len()]);
            cursor = body_end + close.len();
        } else {
            break;
        }
    }
    out.push_str(&content[cursor..]);
    out
}

pub fn tokenize_maven_settings_xml(content: &str, ctx: &TokenContext) -> String {
    transform_xml_tag_body(content, "localRepository", |val| tokenize_string(val, ctx))
}

pub fn detokenize_maven_settings_xml(content: &str, ctx: &TokenContext) -> String {
    transform_xml_tag_body(content, "localRepository", |val| {
        detokenize_string(val, ctx, false)
    })
}

pub fn remap_maven_settings_xml(content: &str, replacements: &[(String, String)]) -> String {
    transform_xml_tag_body(content, "localRepository", |val| {
        remap_text_config(val, replacements)
    })
}

pub fn tokenize_registry_dump(dump: &mut RegistryKeyDump, ctx: &TokenContext) {
    for val in &mut dump.values {
        if let Some(ref s) = val.string_value {
            val.string_value = Some(tokenize_string(s, ctx));
        }
        if let Some(ref mut multi) = val.multi_strings {
            for item in multi.iter_mut() {
                *item = tokenize_string(item, ctx);
            }
        }
    }
    for sub in &mut dump.subkeys {
        tokenize_registry_dump(sub, ctx);
    }
}

pub fn build_detokenize_replacements(ctx: &TokenContext) -> Vec<(String, String)> {
    ctx.pairs.clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_ctx(user_dir: &str, pub_cache: &str) -> TokenContext {
        let mut env = HashMap::new();
        env.insert("USERPROFILE".to_string(), user_dir.to_string());
        env.insert("APPDATA".to_string(), format!("{}\\AppData\\Roaming", user_dir));
        env.insert("LOCALAPPDATA".to_string(), format!("{}\\AppData\\Local", user_dir));
        env.insert("PROGRAMDATA".to_string(), "C:\\ProgramData".to_string());
        env.insert("ProgramFiles".to_string(), "C:\\Program Files".to_string());
        env.insert(
            "ProgramFiles(x86)".to_string(),
            "C:\\Program Files (x86)".to_string(),
        );

        let mut installs = HashMap::new();
        installs.insert("vscode".to_string(), "C:\\Program Files\\Microsoft VS Code".to_string());

        let mut heavy = HashMap::new();
        heavy.insert("pub_cache".to_string(), pub_cache.to_string());

        TokenContext::with_roots(&env, &installs, &heavy)
    }

    #[test]
    fn longest_prefix_wins_and_roundtrips() {
        let src_ctx = sample_ctx("C:\\Users\\Alice", "C:\\Users\\Alice\\AppData\\Local\\Pub\\Cache");
        let dst_ctx = sample_ctx("D:\\Profiles\\Bob", "E:\\DevCache\\PubCache");

        let original_ini = "cache=C:\\Users\\Alice\\AppData\\Local\\Pub\\Cache\\hosted\nuser=C:\\Users\\Alice\\docs\n";
        let tokenized = tokenize_string(original_ini, &src_ctx);
        assert!(tokenized.contains("{{HEAVY_DIR:pub_cache}}\\hosted"));
        assert!(tokenized.contains("{{USER_PROFILE}}\\docs"));

        let restored = detokenize_string(&tokenized, &dst_ctx, false);
        assert_eq!(
            restored,
            "cache=E:\\DevCache\\PubCache\\hosted\nuser=D:\\Profiles\\Bob\\docs\n"
        );
    }

    #[test]
    fn json_escaped_backslashes_roundtrip_and_direct_remap() {
        let src_ctx = sample_ctx("C:\\Users\\Alice", "C:\\Old\\Path");
        let dst_ctx = sample_ctx("C:\\Users\\Bob", "D:\\New\\Path");

        let json_in = br#"{"sdk":"C:\\Old\\Path\\bin","roaming":"c:\\users\\alice\\appdata\\roaming\\app"}"#;
        let tok = tokenize_config_bytes("settings.json", json_in, &src_ctx);
        let tok_str = String::from_utf8(tok.clone()).unwrap();
        assert!(tok_str.contains("{{HEAVY_DIR:pub_cache}}\\\\bin"));
        assert!(tok_str.contains("{{APPDATA}}\\\\app"));

        let detok = detokenize_config_bytes("settings.json", &tok, &dst_ctx);
        let detok_str = String::from_utf8(detok).unwrap();
        assert_eq!(
            detok_str,
            r#"{"sdk":"D:\\New\\Path\\bin","roaming":"C:\\Users\\Bob\\AppData\\Roaming\\app"}"#
        );

        let direct = remap_text_config(
            r#"{"p":"C:\\Old\\Path\\sub","q":"C:/Old/Path/sub"}"#,
            &[("C:\\Old\\Path".to_string(), "D:\\New\\Path".to_string())],
        );
        assert_eq!(direct, r#"{"p":"D:\\New\\Path\\sub","q":"D:/New/Path/sub"}"#);
    }

    #[test]
    fn boundary_check_prevents_partial_folder_name_corruption() {
        let ctx = sample_ctx("C:\\Users\\Al", "C:\\App");
        let input = "C:\\Users\\Alice\\file.txt;C:\\Apple\\bin";
        let tok = tokenize_string(input, &ctx);
        assert_eq!(tok, input);
    }

    #[test]
    fn game_and_documents_tokens_win_over_user_profile_and_roundtrip() {
        let mut src_env = HashMap::new();
        src_env.insert("USERPROFILE".to_string(), "C:\\Users\\PlayerOne".to_string());
        src_env.insert("SAVED_GAMES".to_string(), "C:\\Users\\PlayerOne\\Saved Games".to_string());
        src_env.insert("DOCUMENTS".to_string(), "D:\\OneDrive\\Documents".to_string());
        src_env.insert("PUBLIC_DOCUMENTS".to_string(), "C:\\Users\\Public\\Documents".to_string());
        src_env.insert(
            "LOCALAPPDATA_LOW".to_string(),
            "C:\\Users\\PlayerOne\\AppData\\LocalLow".to_string(),
        );
        let src_ctx = TokenContext::with_roots(&src_env, &HashMap::new(), &HashMap::new());

        let mut dst_env = HashMap::new();
        dst_env.insert("USERPROFILE".to_string(), "C:\\Users\\PlayerTwo".to_string());
        dst_env.insert("SAVED_GAMES".to_string(), "E:\\Games\\Saved Games".to_string());
        dst_env.insert("DOCUMENTS".to_string(), "E:\\Users\\PlayerTwo\\Documents".to_string());
        dst_env.insert("PUBLIC_DOCUMENTS".to_string(), "D:\\Public\\Documents".to_string());
        dst_env.insert(
            "LOCALAPPDATA_LOW".to_string(),
            "C:\\Users\\PlayerTwo\\AppData\\LocalLow".to_string(),
        );
        let dst_ctx = TokenContext::with_roots(&dst_env, &HashMap::new(), &HashMap::new());

        assert_eq!(
            tokenize_string("C:\\Users\\PlayerOne\\Saved Games\\Respawn\\Apex", &src_ctx),
            "{{SAVED_GAMES}}\\Respawn\\Apex"
        );
        assert_eq!(
            tokenize_string("D:\\OneDrive\\Documents\\My Games\\Skyrim", &src_ctx),
            "{{DOCUMENTS}}\\My Games\\Skyrim"
        );
        assert_eq!(
            tokenize_string("C:\\Users\\Public\\Documents\\Steam\\CODEX\\12345", &src_ctx),
            "{{PUBLIC_DOCUMENTS}}\\Steam\\CODEX\\12345"
        );
        assert_eq!(
            tokenize_string("C:\\Users\\PlayerOne\\AppData\\LocalLow\\Studio\\Game", &src_ctx),
            "{{LOCALAPPDATA_LOW}}\\Studio\\Game"
        );

        let tok_cfg = tokenize_string(
            "sg=C:\\Users\\PlayerOne\\Saved Games\\Game\ndoc=D:\\OneDrive\\Documents\\Save\npub=C:\\Users\\Public\\Documents\\CODEX\nll=C:\\Users\\PlayerOne\\AppData\\LocalLow\\UnityGame",
            &src_ctx,
        );
        assert_eq!(
            detokenize_string(&tok_cfg, &dst_ctx, false),
            "sg=E:\\Games\\Saved Games\\Game\ndoc=E:\\Users\\PlayerTwo\\Documents\\Save\npub=D:\\Public\\Documents\\CODEX\nll=C:\\Users\\PlayerTwo\\AppData\\LocalLow\\UnityGame"
        );
    }

    #[test]
    fn current_env_context_orders_game_docs_tokens_before_user_profile_and_normalizes_mixed_slashes() {
        let std_env = collect_current_standard_env();
        for key in ["SAVED_GAMES", "DOCUMENTS", "PUBLIC_DOCUMENTS", "LOCALAPPDATA_LOW"] {
            assert!(
                std_env.get(key).is_some_and(|v| !v.trim().is_empty()),
                "expected {} in collect_current_standard_env",
                key
            );
        }

        let ctx = TokenContext::from_current_env(&[], &HashMap::new(), &HashMap::new());
        let sg = std_env.get("SAVED_GAMES").unwrap();
        let docs = std_env.get("DOCUMENTS").unwrap();
        let pub_docs = std_env.get("PUBLIC_DOCUMENTS").unwrap();
        let local_low = std_env.get("LOCALAPPDATA_LOW").unwrap();

        assert_eq!(
            tokenize_path(&format!("{}/Respawn/Titanfall2", sg), &ctx),
            "{{SAVED_GAMES}}\\Respawn\\Titanfall2"
        );
        assert_eq!(
            tokenize_path(&format!("{}/My Games/Hades", docs), &ctx),
            "{{DOCUMENTS}}\\My Games\\Hades"
        );
        assert_eq!(
            tokenize_path(&format!("{}/Steam/RUNE/123", pub_docs), &ctx),
            "{{PUBLIC_DOCUMENTS}}\\Steam\\RUNE\\123"
        );
        assert_eq!(
            tokenize_path(&format!("{}/TeamCherry/Hollow Knight", local_low), &ctx),
            "{{LOCALAPPDATA_LOW}}\\TeamCherry\\Hollow Knight"
        );
    }

    #[test]
    fn utf16_le_bom_and_bomless_config_bytes_roundtrip() {
        let mut src_env = HashMap::new();
        src_env.insert("DOCUMENTS".to_string(), "C:\\Users\\Alice\\Documents".to_string());
        let src_ctx = TokenContext::with_roots(&src_env, &HashMap::new(), &HashMap::new());

        let mut dst_env = HashMap::new();
        dst_env.insert("DOCUMENTS".to_string(), "D:\\PlayerTwo\\Docs".to_string());
        let dst_ctx = TokenContext::with_roots(&dst_env, &HashMap::new(), &HashMap::new());

        let ini_text = "[Paths]\r\nSaveDir=C:\\Users\\Alice\\Documents\\MyGame\\Saves\r\n";

        // 1. With UTF-16 LE BOM (0xFF 0xFE)
        let mut bom_bytes = vec![0xFFu8, 0xFEu8];
        for u in ini_text.encode_utf16() {
            bom_bytes.extend_from_slice(&u.to_le_bytes());
        }
        let tok_bom = tokenize_config_bytes("Config/Engine.ini", &bom_bytes, &src_ctx);
        assert!(tok_bom.starts_with(&[0xFF, 0xFE]));
        let tok_str = decode_utf16_le(&tok_bom[2..]).expect("valid utf16-le");
        assert!(tok_str.contains("{{DOCUMENTS}}\\MyGame\\Saves"));

        let detok_bom = detokenize_config_bytes("Config/Engine.ini", &tok_bom, &dst_ctx);
        assert!(detok_bom.starts_with(&[0xFF, 0xFE]));
        let detok_str = decode_utf16_le(&detok_bom[2..]).expect("valid utf16-le");
        assert_eq!(
            detok_str,
            "[Paths]\r\nSaveDir=D:\\PlayerTwo\\Docs\\MyGame\\Saves\r\n"
        );

        // 2. BOM-less UTF-16 LE .xml
        let xml_text = "<Config><Save>C:\\Users\\Alice\\Documents\\Game</Save></Config>";
        let mut bomless_bytes = Vec::new();
        for u in xml_text.encode_utf16() {
            bomless_bytes.extend_from_slice(&u.to_le_bytes());
        }
        let tok_bomless = tokenize_config_bytes("settings.xml", &bomless_bytes, &src_ctx);
        assert!(!tok_bomless.starts_with(&[0xFF, 0xFE]));
        let tok_xml = decode_utf16_le(&tok_bomless).expect("valid bomless utf16-le");
        assert_eq!(
            tok_xml,
            "<Config><Save>{{DOCUMENTS}}\\Game</Save></Config>"
        );
        let detok_bomless = detokenize_config_bytes("settings.xml", &tok_bomless, &dst_ctx);
        let detok_xml = decode_utf16_le(&detok_bomless).expect("valid bomless utf16-le");
        assert_eq!(
            detok_xml,
            "<Config><Save>D:\\PlayerTwo\\Docs\\Game</Save></Config>"
        );
    }

    #[test]
    fn android_avd_ini_tokenize_detokenize_and_remap_preserve_comments_and_other_keys() {
        let src_ctx = sample_ctx("C:\\Users\\Alice", "C:\\Pub");
        let dst_ctx = sample_ctx("D:\\Users\\Bob", "E:\\Pub");

        let input = "\
# Android AVD descriptor\r\n\
avd.ini.encoding=UTF-8\r\n\
path=C:\\Users\\Alice\\.android\\avd\\Pixel_7.avd\r\n\
path.rel=avd/Pixel_7.avd\r\n\
target=android-34\r\n\
path.extra=C:\\Users\\Alice\\leave_untouched\r\n";

        assert!(is_android_avd_ini(".android\\avd\\Pixel_7.ini"));
        assert!(is_android_avd_ini("Users/Alice/.android/avd/Pixel_7.ini"));

        let tok = tokenize_config_bytes(".android/avd/Pixel_7.ini", input.as_bytes(), &src_ctx);
        let tok_str = String::from_utf8(tok.clone()).unwrap();
        assert!(tok_str.contains("path={{USER_PROFILE}}\\.android\\avd\\Pixel_7.avd\r\n"));
        assert!(tok_str.contains("path.rel=avd/Pixel_7.avd\r\n"));
        assert!(tok_str.contains("# Android AVD descriptor\r\n"));
        assert!(tok_str.contains("target=android-34\r\n"));
        assert!(tok_str.contains("path.extra=C:\\Users\\Alice\\leave_untouched\r\n"));

        let detok = detokenize_config_bytes(".android/avd/Pixel_7.ini", &tok, &dst_ctx);
        let detok_str = String::from_utf8(detok).unwrap();
        assert!(detok_str.contains("path=D:\\Users\\Bob\\.android\\avd\\Pixel_7.avd\r\n"));
        assert!(detok_str.contains("path.rel=avd/Pixel_7.avd\r\n"));

        // Direct remap with forward slash normalization on path.rel holding absolute path
        let abs_rel = "path.rel=C:/Users/Alice/.android/avd/Pixel_7.avd\n";
        let remapped = remap_android_avd_ini(
            abs_rel,
            &[(
                "C:\\Users\\Alice\\.android\\avd".to_string(),
                "E:\\Android\\avd".to_string(),
            )],
        );
        assert_eq!(remapped, "path.rel=E:/Android/avd/Pixel_7.avd\n");
    }

    #[test]
    fn pyvenv_cfg_tokenize_detokenize_and_remap_preserve_unrelated_keys() {
        let mut src_env = HashMap::new();
        src_env.insert("USERPROFILE".to_string(), "C:\\Users\\Alice".to_string());
        let mut src_installs = HashMap::new();
        src_installs.insert("python".to_string(), "C:\\Python311".to_string());
        let src_ctx = TokenContext::with_roots(&src_env, &src_installs, &HashMap::new());

        let mut dst_env = HashMap::new();
        dst_env.insert("USERPROFILE".to_string(), "D:\\Profiles\\Bob".to_string());
        let mut dst_installs = HashMap::new();
        dst_installs.insert("python".to_string(), "E:\\Dev\\Python311".to_string());
        let dst_ctx = TokenContext::with_roots(&dst_env, &dst_installs, &HashMap::new());

        let input = "\
# Created by venv\n\
home = C:\\Python311\n\
include-system-site-packages = false\n\
version = 3.11.8\n\
executable = C:/Python311/python.exe\n\
command = C:\\Python311\\python.exe -m venv C:\\Users\\Alice\\projects\\demo\\.venv\n\
note = C:\\Users\\Alice\\unchanged\n";

        assert!(is_pyvenv_cfg("projects/demo/.venv/pyvenv.cfg"));

        let tok = tokenize_config_bytes("demo/.venv/pyvenv.cfg", input.as_bytes(), &src_ctx);
        let tok_str = String::from_utf8(tok.clone()).unwrap();
        assert!(tok_str.contains("home = {{INSTALL_ROOT:python}}\n"));
        assert!(tok_str.contains("executable = {{INSTALL_ROOT:python}}/python.exe\n"));
        assert!(tok_str.contains(
            "command = {{INSTALL_ROOT:python}}\\python.exe -m venv {{USER_PROFILE}}\\projects\\demo\\.venv\n"
        ));
        assert!(tok_str.contains("# Created by venv\n"));
        assert!(tok_str.contains("include-system-site-packages = false\n"));
        assert!(tok_str.contains("note = C:\\Users\\Alice\\unchanged\n"));

        let detok = detokenize_config_bytes("demo/.venv/pyvenv.cfg", &tok, &dst_ctx);
        let detok_str = String::from_utf8(detok).unwrap();
        assert!(detok_str.contains("home = E:\\Dev\\Python311\n"));
        assert!(detok_str.contains("executable = E:\\Dev\\Python311/python.exe\n"));
        assert!(detok_str.contains(
            "command = E:\\Dev\\Python311\\python.exe -m venv D:\\Profiles\\Bob\\projects\\demo\\.venv\n"
        ));

        let remapped = remap_pyvenv_cfg(
            "home = C:\\Python311\n",
            &[("C:\\Python311".to_string(), "F:\\Py311".to_string())],
        );
        assert_eq!(remapped, "home = F:\\Py311\n");
    }

    #[test]
    fn vscode_extensions_json_rewrites_path_fspath_and_file_uri() {
        let src_ctx = sample_ctx("C:\\Users\\Alice Smith", "C:\\Pub");
        let dst_ctx = sample_ctx("D:\\Users\\Bob Jones", "E:\\Pub");

        let input = r#"[
  {
    "identifier": { "id": "ms-python.python" },
    "version": "2024.10.0",
    "relativeLocation": "ms-python.python-2024.10.0",
    "location": {
      "$mid": 1,
      "fsPath": "c:\\Users\\Alice Smith\\.vscode\\extensions\\ms-python.python-2024.10.0",
      "external": "file:///c%3A/Users/Alice%20Smith/.vscode/extensions/ms-python.python-2024.10.0",
      "path": "/c:/Users/Alice Smith/.vscode/extensions/ms-python.python-2024.10.0",
      "scheme": "file"
    },
    "metadata": { "pinned": true }
  }
]"#;

        assert!(is_vscode_extensions_json(".vscode/extensions/extensions.json"));
        assert!(is_vscode_extensions_json(".cursor\\extensions\\extensions.json"));
        assert!(!is_vscode_extensions_json("Mozilla/Firefox/Profiles/abc/extensions.json"));

        let tok = tokenize_config_bytes(
            ".vscode/extensions/extensions.json",
            input.as_bytes(),
            &src_ctx,
        );
        let tok_val: serde_json::Value = serde_json::from_slice(&tok).unwrap();
        let loc = &tok_val[0]["location"];
        assert_eq!(
            loc["path"],
            "/{{USER_PROFILE}}/.vscode/extensions/ms-python.python-2024.10.0"
        );
        assert_eq!(
            loc["fsPath"],
            "{{USER_PROFILE}}\\.vscode\\extensions\\ms-python.python-2024.10.0"
        );
        assert_eq!(
            loc["external"],
            "file:///{{USER_PROFILE}}/.vscode/extensions/ms-python.python-2024.10.0"
        );
        assert_eq!(tok_val[0]["metadata"]["pinned"], true);
        assert_eq!(tok_val[0]["identifier"]["id"], "ms-python.python");

        let detok = detokenize_config_bytes(".vscode/extensions/extensions.json", &tok, &dst_ctx);
        let detok_val: serde_json::Value = serde_json::from_slice(&detok).unwrap();
        let dloc = &detok_val[0]["location"];
        assert_eq!(
            dloc["path"],
            "/d:/Users/Bob Jones/.vscode/extensions/ms-python.python-2024.10.0"
        );
        assert_eq!(
            dloc["fsPath"],
            "D:\\Users\\Bob Jones\\.vscode\\extensions\\ms-python.python-2024.10.0"
        );
        assert_eq!(
            dloc["external"],
            "file:///d%3A/Users/Bob%20Jones/.vscode/extensions/ms-python.python-2024.10.0"
        );

        // Direct remap preserves unencoded colon in file:///c:/ URIs
        let plain_uri_input = r#"[{"location":{"external":"file:///c:/Users/Alice%20Smith/.cursor/extensions/foo","path":"/c:/Users/Alice Smith/.cursor/extensions/foo"}}]"#;
        let remapped = remap_vscode_extensions_json(
            plain_uri_input,
            &[(
                "C:\\Users\\Alice Smith".to_string(),
                "E:\\Profiles\\Dev".to_string(),
            )],
        );
        let rval: serde_json::Value = serde_json::from_str(&remapped).unwrap();
        assert_eq!(
            rval[0]["location"]["external"],
            "file:///e:/Profiles/Dev/.cursor/extensions/foo"
        );
        assert_eq!(
            rval[0]["location"]["path"],
            "/e:/Profiles/Dev/.cursor/extensions/foo"
        );
    }

    #[test]
    fn local_properties_tokenize_detokenize_and_remap_preserves_escaping() {
        let src_ctx = TokenContext {
            pairs: vec![("{{USER_PROFILE}}".into(), "C:\\Users\\Alice".into())],
        };
        let dst_ctx = TokenContext {
            pairs: vec![("{{USER_PROFILE}}".into(), "D:\\Dev\\Bob".into())],
        };
        let input = "# Android Studio generated\r\nsdk.dir=C\\:\\\\Users\\\\Alice\\\\AppData\\\\Local\\\\Android\\\\Sdk\r\nflutter.sdk=C\\:\\\\Users\\\\Alice\\\\flutter\r\nflutter.versionName=1.0.0\r\n";
        assert!(is_local_properties("android/local.properties"));
        let tok = tokenize_config_bytes("android/local.properties", input.as_bytes(), &src_ctx);
        let tok_str = String::from_utf8(tok.clone()).unwrap();
        assert!(tok_str.contains("sdk.dir={{USER_PROFILE}}\\\\AppData\\\\Local\\\\Android\\\\Sdk"));
        assert!(tok_str.contains("flutter.sdk={{USER_PROFILE}}\\\\flutter"));
        assert!(tok_str.contains("flutter.versionName=1.0.0"));

        let detok = detokenize_config_bytes("android/local.properties", &tok, &dst_ctx);
        let detok_str = String::from_utf8(detok).unwrap();
        assert!(detok_str.contains("sdk.dir=D\\:\\\\Dev\\\\Bob\\\\AppData\\\\Local\\\\Android\\\\Sdk"));
        assert!(detok_str.contains("flutter.sdk=D\\:\\\\Dev\\\\Bob\\\\flutter"));
        assert!(detok_str.contains("# Android Studio generated\r\n"));

        let remapped = remap_local_properties(
            input,
            &[("C:\\Users\\Alice".into(), "E:\\SDKRoot".into())],
        );
        assert!(remapped.contains("flutter.sdk=E\\:\\\\SDKRoot\\\\flutter"));
    }

    #[test]
    fn flutter_settings_json_rewrites_toolchain_keys_only() {
        let src_ctx = TokenContext {
            pairs: vec![("{{USER_PROFILE}}".into(), "C:\\Users\\Alice".into())],
        };
        let dst_ctx = TokenContext {
            pairs: vec![("{{USER_PROFILE}}".into(), "D:\\Users\\Bob".into())],
        };
        let input = r#"{
  "android-sdk": "C:\\Users\\Alice\\Android\\Sdk",
  "jdk-dir": "C:\\Users\\Alice\\Android Studio\\jbr",
  "android-studio-dir": "C:\\Users\\Alice\\Android Studio",
  "enable-windows-desktop": true
}"#;
        assert!(is_flutter_settings_json("C:\\Users\\Alice\\.flutter_settings"));
        let tok = tokenize_config_bytes(".flutter_settings", input.as_bytes(), &src_ctx);
        let tok_val: serde_json::Value = serde_json::from_slice(&tok).unwrap();
        assert_eq!(tok_val["android-sdk"], "{{USER_PROFILE}}\\Android\\Sdk");
        assert_eq!(tok_val["jdk-dir"], "{{USER_PROFILE}}\\Android Studio\\jbr");
        assert_eq!(tok_val["enable-windows-desktop"], true);

        let detok = detokenize_config_bytes(".flutter_settings", &tok, &dst_ctx);
        let detok_val: serde_json::Value = serde_json::from_slice(&detok).unwrap();
        assert_eq!(detok_val["android-sdk"], "D:\\Users\\Bob\\Android\\Sdk");
        assert_eq!(detok_val["android-studio-dir"], "D:\\Users\\Bob\\Android Studio");
    }

    #[test]
    fn php_ini_nuget_config_and_maven_settings_rewriters() {
        let src_ctx = TokenContext {
            pairs: vec![("{{USER_PROFILE}}".into(), "C:\\Users\\Alice".into())],
        };
        let dst_ctx = TokenContext {
            pairs: vec![("{{USER_PROFILE}}".into(), "D:\\Users\\Bob".into())],
        };

        // php.ini
        let php = "; PHP config\r\nextension_dir = \"C:\\Users\\Alice\\php\\ext\"\r\ninclude_path = \"C:\\Users\\Alice\\php\\pear\"\r\nmemory_limit = 512M\r\n";
        assert!(is_php_ini("php/php.ini"));
        let php_tok = tokenize_config_bytes("php/php.ini", php.as_bytes(), &src_ctx);
        let php_detok = String::from_utf8(detokenize_config_bytes("php/php.ini", &php_tok, &dst_ctx)).unwrap();
        assert!(php_detok.contains("extension_dir = \"D:\\Users\\Bob\\php\\ext\""));
        assert!(php_detok.contains("include_path = \"D:\\Users\\Bob\\php\\pear\""));
        assert!(php_detok.contains("memory_limit = 512M"));

        // NuGet.Config
        let nuget = "<configuration>\r\n  <config>\r\n    <add key=\"globalPackagesFolder\" value=\"C:\\Users\\Alice\\.nuget\\packages\" />\r\n    <add key=\"other\" value=\"C:\\Users\\Alice\\keep\" />\r\n  </config>\r\n</configuration>\r\n";
        assert!(is_nuget_config("AppData/Roaming/NuGet/NuGet.Config"));
        let nu_tok = tokenize_config_bytes("NuGet/NuGet.Config", nuget.as_bytes(), &src_ctx);
        let nu_detok = String::from_utf8(detokenize_config_bytes("NuGet/NuGet.Config", &nu_tok, &dst_ctx)).unwrap();
        assert!(nu_detok.contains("value=\"D:\\Users\\Bob\\.nuget\\packages\""));
        assert!(nu_detok.contains("value=\"C:\\Users\\Alice\\keep\""));

        // Maven settings.xml
        let mvn = "<settings>\r\n  <localRepository>C:\\Users\\Alice\\.m2\\repository</localRepository>\r\n  <offline>true</offline>\r\n</settings>\r\n";
        assert!(is_maven_settings_xml(".m2/settings.xml"));
        let mvn_tok = tokenize_config_bytes(".m2/settings.xml", mvn.as_bytes(), &src_ctx);
        let mvn_detok = String::from_utf8(detokenize_config_bytes(".m2/settings.xml", &mvn_tok, &dst_ctx)).unwrap();
        assert!(mvn_detok.contains("<localRepository>D:\\Users\\Bob\\.m2\\repository</localRepository>"));
        assert!(mvn_detok.contains("<offline>true</offline>"));
    }
}
