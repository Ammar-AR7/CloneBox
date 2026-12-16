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

impl TokenContext {
    pub fn with_roots(
        standard_env: &HashMap<String, String>,
        install_roots: &HashMap<String, String>,
        heavy_dirs: &HashMap<String, String>,
    ) -> Self {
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
            ("{{APPDATA}}", "APPDATA"),
            ("{{LOCALAPPDATA}}", "LOCALAPPDATA"),
            ("{{PROGRAMDATA}}", "PROGRAMDATA"),
            ("{{PROGRAM_FILES_X86}}", "ProgramFiles(x86)"),
            ("{{PROGRAM_FILES}}", "ProgramFiles"),
            ("{{USER_PROFILE}}", "USERPROFILE"),
        ];
        for (token, env_key) in standard_keys {
            if let Some(val) = standard_env.get(env_key).or_else(|| {
                standard_env
                    .iter()
                    .find(|(k, _)| k.eq_ignore_ascii_case(env_key))
                    .map(|(_, v)| v)
            }) {
                let clean = normalize_dir_str(val);
                if !clean.is_empty() {
                    pairs.push((token.to_string(), clean));
                }
            }
        }

        // Longest concrete paths first so nested paths like APPDATA win over USERPROFILE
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
        let mut standard_env = HashMap::new();
        for key in [
            "USERPROFILE",
            "APPDATA",
            "LOCALAPPDATA",
            "PROGRAMDATA",
            "ProgramFiles",
            "ProgramFiles(x86)",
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
            ".npmrc" | ".gitconfig" | ".env" | ".bashrc" | ".zshrc"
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
        "json" | "ini" | "cfg" | "xml" | "npmrc" | "toml" | "env"
    )
}

pub fn is_json_like_file(rel_path: &str) -> bool {
    Path::new(rel_path)
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.eq_ignore_ascii_case("json"))
        .unwrap_or(false)
}

pub fn tokenize_config_bytes(rel_path: &str, data: &[u8], ctx: &TokenContext) -> Vec<u8> {
    const MAX_REMAP_BYTES: usize = 8 * 1024 * 1024;
    if data.len() > MAX_REMAP_BYTES || !is_remappable_config_file(rel_path) {
        return data.to_vec();
    }
    let Ok(text) = std::str::from_utf8(data) else {
        return data.to_vec();
    };
    tokenize_string(text, ctx).into_bytes()
}

pub fn detokenize_config_bytes(rel_path: &str, data: &[u8], ctx: &TokenContext) -> Vec<u8> {
    const MAX_REMAP_BYTES: usize = 8 * 1024 * 1024;
    if data.len() > MAX_REMAP_BYTES || !is_remappable_config_file(rel_path) {
        return data.to_vec();
    }
    let Ok(text) = std::str::from_utf8(data) else {
        return data.to_vec();
    };
    let json_escaped = is_json_like_file(rel_path);
    detokenize_string(text, ctx, json_escaped).into_bytes()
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
}
