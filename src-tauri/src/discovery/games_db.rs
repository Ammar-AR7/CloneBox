use super::footprint::DiscoveryRoots;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy)]
pub struct GameSaveRule {
    pub steam_app_id: Option<&'static str>,
    pub titles: &'static [&'static str],
    pub save_paths: &'static [&'static str],
    pub registry_keys: &'static [&'static str],
    pub engine_hint: Option<&'static str>,
}

/// Curated offline PCGamingWiki / Ludusavi-style save & registry database for popular studios and engines.
pub const GAMES_DB: &[GameSaveRule] = &[
    // --- Team Cherry ---
    GameSaveRule {
        steam_app_id: Some("367520"),
        titles: &["Hollow Knight"],
        save_paths: &[r"%LOCALLOW%\Team Cherry\Hollow Knight"],
        registry_keys: &[r"HKCU\Software\Team Cherry\Hollow Knight"],
        engine_hint: Some("unity"),
    },
    GameSaveRule {
        steam_app_id: Some("1030300"),
        titles: &["Hollow Knight: Silksong", "Hollow Knight Silksong"],
        save_paths: &[r"%LOCALLOW%\Team Cherry\Hollow Knight Silksong"],
        registry_keys: &[r"HKCU\Software\Team Cherry\Hollow Knight Silksong"],
        engine_hint: Some("unity"),
    },
    // --- FromSoftware ---
    GameSaveRule {
        steam_app_id: Some("1245620"),
        titles: &["ELDEN RING", "Elden Ring"],
        save_paths: &[r"%APPDATA%\EldenRing"],
        registry_keys: &[],
        engine_hint: None,
    },
    GameSaveRule {
        steam_app_id: Some("814380"),
        titles: &["Sekiro: Shadows Die Twice", "Sekiro Shadows Die Twice", "Sekiro"],
        save_paths: &[r"%APPDATA%\Sekiro"],
        registry_keys: &[],
        engine_hint: None,
    },
    GameSaveRule {
        steam_app_id: Some("374320"),
        titles: &["DARK SOULS III", "Dark Souls III", "Dark Souls 3"],
        save_paths: &[r"%APPDATA%\DarkSoulsIII"],
        registry_keys: &[],
        engine_hint: None,
    },
    GameSaveRule {
        steam_app_id: Some("335300"),
        titles: &[
            "DARK SOULS II: Scholar of the First Sin",
            "DARK SOULS II",
            "Dark Souls 2",
        ],
        save_paths: &[r"%APPDATA%\DarkSoulsII"],
        registry_keys: &[],
        engine_hint: None,
    },
    GameSaveRule {
        steam_app_id: Some("570940"),
        titles: &["DARK SOULS: REMASTERED", "Dark Souls Remastered"],
        save_paths: &[r"%DOCUMENTS%\NBGI\DARK SOULS REMASTERED"],
        registry_keys: &[],
        engine_hint: None,
    },
    GameSaveRule {
        steam_app_id: Some("1888160"),
        titles: &[
            "ARMORED CORE VI FIRES OF RUBICON",
            "Armored Core VI",
            "Armored Core 6",
        ],
        save_paths: &[r"%APPDATA%\ArmoredCore6"],
        registry_keys: &[],
        engine_hint: None,
    },
    // --- Larian Studios ---
    GameSaveRule {
        steam_app_id: Some("1086940"),
        titles: &["Baldur's Gate 3", "Baldurs Gate 3"],
        save_paths: &[r"%LOCALAPPDATA%\Larian Studios\Baldur's Gate 3"],
        registry_keys: &[r"HKCU\Software\Larian Studios\Baldur's Gate 3"],
        engine_hint: None,
    },
    GameSaveRule {
        steam_app_id: Some("435150"),
        titles: &[
            "Divinity: Original Sin 2",
            "Divinity: Original Sin 2 - Definitive Edition",
            "Divinity Original Sin 2",
        ],
        save_paths: &[
            r"%DOCUMENTS%\Larian Studios\Divinity Original Sin 2 Definitive Edition",
            r"%DOCUMENTS%\Larian Studios\Divinity Original Sin 2",
        ],
        registry_keys: &[],
        engine_hint: None,
    },
    // --- CD PROJEKT RED ---
    GameSaveRule {
        steam_app_id: Some("1091500"),
        titles: &["Cyberpunk 2077"],
        save_paths: &[
            r"%SAVEDGAMES%\CD Projekt Red\Cyberpunk 2077",
            r"%LOCALAPPDATA%\CD Projekt Red\Cyberpunk 2077",
        ],
        registry_keys: &[r"HKCU\Software\CD Projekt Red\Cyberpunk 2077"],
        engine_hint: None,
    },
    GameSaveRule {
        steam_app_id: Some("292030"),
        titles: &[
            "The Witcher 3: Wild Hunt",
            "The Witcher 3 Wild Hunt",
            "The Witcher 3",
        ],
        save_paths: &[r"%DOCUMENTS%\The Witcher 3"],
        registry_keys: &[r"HKCU\Software\CD Projekt Red\The Witcher 3"],
        engine_hint: None,
    },
    // --- Capcom ---
    GameSaveRule {
        steam_app_id: Some("2050650"),
        titles: &["Resident Evil 4", "Resident Evil 4 Remake", "BIOHAZARD RE:4"],
        save_paths: &[r"%LOCALAPPDATA%\CAPCOM\RESIDENT EVIL 4"],
        registry_keys: &[],
        engine_hint: None,
    },
    GameSaveRule {
        steam_app_id: Some("1196590"),
        titles: &["Resident Evil Village", "BIOHAZARD VILLAGE"],
        save_paths: &[r"%LOCALAPPDATA%\CAPCOM\Resident Evil Village"],
        registry_keys: &[],
        engine_hint: None,
    },
    GameSaveRule {
        steam_app_id: Some("883710"),
        titles: &["Resident Evil 2", "RESIDENT EVIL 2 / BIOHAZARD RE:2"],
        save_paths: &[r"%LOCALAPPDATA%\CAPCOM\RESIDENT EVIL 2"],
        registry_keys: &[],
        engine_hint: None,
    },
    GameSaveRule {
        steam_app_id: Some("582010"),
        titles: &["Monster Hunter: World", "Monster Hunter World"],
        save_paths: &[r"%LOCALAPPDATA%\CAPCOM\MONSTER HUNTER WORLD"],
        registry_keys: &[],
        engine_hint: None,
    },
    GameSaveRule {
        steam_app_id: Some("1446780"),
        titles: &["MONSTER HUNTER RISE", "Monster Hunter Rise"],
        save_paths: &[r"%LOCALAPPDATA%\CAPCOM\MONSTER HUNTER RISE"],
        registry_keys: &[],
        engine_hint: None,
    },
    GameSaveRule {
        steam_app_id: Some("601150"),
        titles: &["Devil May Cry 5"],
        save_paths: &[r"%LOCALAPPDATA%\CAPCOM\DEVIL MAY CRY 5"],
        registry_keys: &[],
        engine_hint: None,
    },
    // --- Bethesda ---
    GameSaveRule {
        steam_app_id: Some("489830"),
        titles: &[
            "The Elder Scrolls V: Skyrim Special Edition",
            "Skyrim Special Edition",
        ],
        save_paths: &[
            r"%DOCUMENTS%\My Games\Skyrim Special Edition",
            r"%LOCALAPPDATA%\Skyrim Special Edition",
        ],
        registry_keys: &[r"HKLM\SOFTWARE\WOW6432Node\Bethesda Softworks\Skyrim Special Edition"],
        engine_hint: None,
    },
    GameSaveRule {
        steam_app_id: Some("377160"),
        titles: &["Fallout 4"],
        save_paths: &[
            r"%DOCUMENTS%\My Games\Fallout4",
            r"%LOCALAPPDATA%\Fallout4",
        ],
        registry_keys: &[r"HKLM\SOFTWARE\WOW6432Node\Bethesda Softworks\Fallout4"],
        engine_hint: None,
    },
    GameSaveRule {
        steam_app_id: Some("1716740"),
        titles: &["Starfield"],
        save_paths: &[
            r"%DOCUMENTS%\My Games\Starfield",
            r"%LOCALAPPDATA%\Starfield",
        ],
        registry_keys: &[],
        engine_hint: None,
    },
    // --- Rockstar ---
    GameSaveRule {
        steam_app_id: Some("271590"),
        titles: &["Grand Theft Auto V", "GTA V", "GTAV"],
        save_paths: &[
            r"%DOCUMENTS%\Rockstar Games\GTA V",
            r"%PROGRAMDATA%\Rockstar Games\Social Club",
        ],
        registry_keys: &[r"HKLM\SOFTWARE\WOW6432Node\Rockstar Games\Grand Theft Auto V"],
        engine_hint: None,
    },
    GameSaveRule {
        steam_app_id: Some("1174180"),
        titles: &["Red Dead Redemption 2", "RDR2"],
        save_paths: &[
            r"%DOCUMENTS%\Rockstar Games\Red Dead Redemption 2",
            r"%LOCALAPPDATA%\Rockstar Games\Red Dead Redemption 2",
        ],
        registry_keys: &[r"HKLM\SOFTWARE\WOW6432Node\Rockstar Games\Red Dead Redemption 2"],
        engine_hint: None,
    },
    // --- Indie & Popular Studios ---
    GameSaveRule {
        steam_app_id: Some("413150"),
        titles: &["Stardew Valley"],
        save_paths: &[r"%APPDATA%\StardewValley"],
        registry_keys: &[],
        engine_hint: None,
    },
    GameSaveRule {
        steam_app_id: Some("105600"),
        titles: &["Terraria"],
        save_paths: &[r"%DOCUMENTS%\My Games\Terraria"],
        registry_keys: &[],
        engine_hint: None,
    },
    GameSaveRule {
        steam_app_id: None,
        titles: &["Minecraft", "Minecraft Launcher"],
        save_paths: &[r"%APPDATA%\.minecraft"],
        registry_keys: &[],
        engine_hint: None,
    },
    GameSaveRule {
        steam_app_id: Some("1145360"),
        titles: &["Hades"],
        save_paths: &[r"%DOCUMENTS%\Saved Games\Hades", r"%SAVEDGAMES%\Hades"],
        registry_keys: &[],
        engine_hint: None,
    },
    GameSaveRule {
        steam_app_id: Some("1145350"),
        titles: &["Hades II", "Hades 2"],
        save_paths: &[r"%SAVEDGAMES%\Hades II", r"%DOCUMENTS%\Saved Games\Hades II"],
        registry_keys: &[],
        engine_hint: None,
    },
    GameSaveRule {
        steam_app_id: Some("892970"),
        titles: &["Valheim"],
        save_paths: &[r"%LOCALLOW%\IronGate\Valheim"],
        registry_keys: &[r"HKCU\Software\IronGate\Valheim"],
        engine_hint: Some("unity"),
    },
    GameSaveRule {
        steam_app_id: Some("264710"),
        titles: &["Subnautica"],
        save_paths: &[r"%LOCALLOW%\Unknown Worlds\Subnautica"],
        registry_keys: &[r"HKCU\Software\Unknown Worlds\Subnautica"],
        engine_hint: Some("unity"),
    },
    GameSaveRule {
        steam_app_id: Some("294100"),
        titles: &["RimWorld"],
        save_paths: &[r"%LOCALLOW%\Ludeon Studios\RimWorld by Ludeon Studios"],
        registry_keys: &[r"HKCU\Software\Ludeon Studios\RimWorld by Ludeon Studios"],
        engine_hint: Some("unity"),
    },
    GameSaveRule {
        steam_app_id: Some("427520"),
        titles: &["Factorio"],
        save_paths: &[r"%APPDATA%\Factorio"],
        registry_keys: &[],
        engine_hint: None,
    },
    GameSaveRule {
        steam_app_id: Some("1623730"),
        titles: &["Palworld"],
        save_paths: &[r"%LOCALAPPDATA%\Pal\Saved"],
        registry_keys: &[],
        engine_hint: Some("unreal"),
    },
    GameSaveRule {
        steam_app_id: Some("1904540"),
        titles: &["Football Manager 2024"],
        save_paths: &[
            r"%DOCUMENTS%\Sports Interactive\Football Manager 2024",
            r"%LOCALAPPDATA%\Sports Interactive\Football Manager 2024",
        ],
        registry_keys: &[],
        engine_hint: None,
    },
    GameSaveRule {
        steam_app_id: Some("2215430"),
        titles: &[
            "Ghost of Tsushima DIRECTOR'S CUT",
            "Ghost of Tsushima",
        ],
        save_paths: &[r"%DOCUMENTS%\Ghost of Tsushima DIRECTOR'S CUT"],
        registry_keys: &[r"HKCU\Software\Sucker Punch Productions\Ghost of Tsushima DIRECTOR'S CUT"],
        engine_hint: None,
    },
    GameSaveRule {
        steam_app_id: Some("1190460"),
        titles: &["DEATH STRANDING", "DEATH STRANDING DIRECTOR'S CUT", "Death Stranding"],
        save_paths: &[
            r"%LOCALAPPDATA%\KojimaProductions\DeathStranding",
            r"%LOCALAPPDATA%\KojimaProductions\DeathStrandingDC",
        ],
        registry_keys: &[],
        engine_hint: None,
    },
    GameSaveRule {
        steam_app_id: Some("870780"),
        titles: &["Control", "Control Ultimate Edition"],
        save_paths: &[r"%LOCALAPPDATA%\Remedy\Control"],
        registry_keys: &[],
        engine_hint: None,
    },
    GameSaveRule {
        steam_app_id: None,
        titles: &["Alan Wake 2", "Alan Wake II"],
        save_paths: &[r"%LOCALAPPDATA%\Remedy\AlanWake2"],
        registry_keys: &[],
        engine_hint: None,
    },
    GameSaveRule {
        steam_app_id: Some("504230"),
        titles: &["Celeste"],
        save_paths: &[r"%LOCALAPPDATA%\Celeste"],
        registry_keys: &[],
        engine_hint: None,
    },
    GameSaveRule {
        steam_app_id: Some("2379780"),
        titles: &["Balatro"],
        save_paths: &[r"%APPDATA%\Balatro"],
        registry_keys: &[],
        engine_hint: None,
    },
    GameSaveRule {
        steam_app_id: Some("1794680"),
        titles: &["Vampire Survivors"],
        save_paths: &[r"%APPDATA%\Vampire_Survivors"],
        registry_keys: &[],
        engine_hint: None,
    },
    GameSaveRule {
        steam_app_id: Some("1145360"),
        titles: &["No Man's Sky"],
        save_paths: &[r"%APPDATA%\HelloGames\NMS"],
        registry_keys: &[],
        engine_hint: None,
    },
    GameSaveRule {
        steam_app_id: Some("227300"),
        titles: &["Euro Truck Simulator 2"],
        save_paths: &[r"%DOCUMENTS%\Euro Truck Simulator 2"],
        registry_keys: &[],
        engine_hint: None,
    },
    GameSaveRule {
        steam_app_id: Some("394360"),
        titles: &["Hearts of Iron IV"],
        save_paths: &[r"%DOCUMENTS%\Paradox Interactive\Hearts of Iron IV"],
        registry_keys: &[],
        engine_hint: None,
    },
    GameSaveRule {
        steam_app_id: Some("1158310"),
        titles: &["Crusader Kings III"],
        save_paths: &[r"%DOCUMENTS%\Paradox Interactive\Crusader Kings III"],
        registry_keys: &[],
        engine_hint: None,
    },
];

/// Normalize a game title for resilient fuzzy comparison against `GAMES_DB`.
pub fn normalize_game_title(raw: &str) -> String {
    let cleaned = raw
        .replace('™', " ")
        .replace('®', " ")
        .replace('©', " ")
        .replace('’', "'");
    let mut out = String::with_capacity(cleaned.len());
    let mut last_space = true;
    for ch in cleaned.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            last_space = false;
        } else if !last_space {
            out.push(' ');
            last_space = true;
        }
    }
    let trimmed = out.trim();
    trimmed.to_string()
}

/// Look up matching curated rules by Steam AppID first, then normalized title.
pub fn lookup_game_saves(steam_app_id: Option<&str>, app_name: &str) -> Vec<&'static GameSaveRule> {
    let mut matches: Vec<&'static GameSaveRule> = Vec::new();
    let app_id_clean = steam_app_id.map(str::trim).filter(|s| !s.is_empty());
    let norm_input = normalize_game_title(app_name);

    for rule in GAMES_DB {
        let id_hit = app_id_clean
            .zip(rule.steam_app_id)
            .is_some_and(|(a, b)| a == b);
        let title_hit = !norm_input.is_empty()
            && rule
                .titles
                .iter()
                .any(|t| normalize_game_title(t) == norm_input);
        if id_hit || title_hit {
            matches.push(rule);
        }
    }
    matches
}

/// Expand a tokenized save template (`%APPDATA%`, `%LOCALAPPDATA%`, `%LOCALLOW%`, `%DOCUMENTS%`, `%SAVEDGAMES%`, etc.)
/// into concrete `PathBuf`s using `DiscoveryRoots`.
pub fn resolve_save_template(template: &str, roots: &DiscoveryRoots) -> Vec<(&'static str, PathBuf)> {
    let trimmed = template.trim().replace('/', "\\");
    if trimmed.is_empty() {
        return Vec::new();
    }

    let (token, rest) = if let Some(after) = trimmed.strip_prefix("%APPDATA%\\") {
        ("%APPDATA%", after)
    } else if let Some(after) = trimmed.strip_prefix("%LOCALAPPDATA%\\") {
        ("%LOCALAPPDATA%", after)
    } else if let Some(after) = trimmed.strip_prefix("%LOCALLOW%\\") {
        ("%LOCALLOW%", after)
    } else if let Some(after) = trimmed.strip_prefix("%LOCALAPPDATA%Low\\") {
        ("%LOCALLOW%", after)
    } else if let Some(after) = trimmed.strip_prefix("%PROGRAMDATA%\\") {
        ("%PROGRAMDATA%", after)
    } else if let Some(after) = trimmed.strip_prefix("%SAVEDGAMES%\\") {
        ("%SAVEDGAMES%", after)
    } else if let Some(after) = trimmed.strip_prefix("%DOCUMENTS%\\") {
        ("%DOCUMENTS%", after)
    } else if let Some(after) = trimmed.strip_prefix("%PUBLICDOCUMENTS%\\") {
        ("%PUBLICDOCUMENTS%", after)
    } else {
        return Vec::new();
    };

    let mut out = Vec::new();
    match token {
        "%APPDATA%" => {
            if let Some(ref p) = roots.appdata {
                out.push(("Roaming", p.join(rest)));
            }
        }
        "%LOCALAPPDATA%" => {
            if let Some(ref p) = roots.localappdata {
                out.push(("Local", p.join(rest)));
            }
        }
        "%LOCALLOW%" => {
            if let Some(ref p) = roots.locallow {
                out.push(("LocalLow", p.join(rest)));
            }
        }
        "%PROGRAMDATA%" => {
            if let Some(ref p) = roots.programdata {
                out.push(("ProgramData", p.join(rest)));
            }
        }
        "%SAVEDGAMES%" => {
            if let Some(ref p) = roots.saved_games {
                out.push(("SavedGames", p.join(rest)));
            }
        }
        "%DOCUMENTS%" => {
            for doc in &roots.documents {
                out.push(("Documents", doc.join(rest)));
            }
        }
        "%PUBLICDOCUMENTS%" => {
            if let Some(ref p) = roots.public_documents {
                out.push(("PublicDocs", p.join(rest)));
            }
        }
        _ => {}
    }
    out
}

/// Returns Godot `app_userdata` save directory candidates under `%APPDATA%\Godot\app_userdata\<Name>`.
pub fn godot_save_candidates(
    app_name: &str,
    project_name: Option<&str>,
    roots: &DiscoveryRoots,
) -> Vec<(String, PathBuf)> {
    let Some(ref appdata) = roots.appdata else {
        return Vec::new();
    };
    let godot_base = appdata.join("Godot").join("app_userdata");
    if !godot_base.is_dir() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut names = Vec::new();
    if let Some(proj) = project_name.map(str::trim).filter(|s| !s.is_empty()) {
        names.push(proj.to_string());
    }
    let clean_app = app_name.trim();
    if !clean_app.is_empty() && !names.iter().any(|n| n.eq_ignore_ascii_case(clean_app)) {
        names.push(clean_app.to_string());
    }
    for n in names {
        let candidate = godot_base.join(&n);
        if candidate.is_dir() {
            out.push((n, candidate));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn games_db_resolves_by_steam_appid_and_normalized_title() {
        let by_id = lookup_game_saves(Some("1245620"), "Random Name");
        assert_eq!(by_id.len(), 1);
        assert!(by_id[0].save_paths.contains(&r"%APPDATA%\EldenRing"));

        let by_title = lookup_game_saves(None, "Hollow Knight™");
        assert_eq!(by_title.len(), 1);
        assert!(by_title[0]
            .save_paths
            .contains(&r"%LOCALLOW%\Team Cherry\Hollow Knight"));
        assert!(by_title[0]
            .registry_keys
            .contains(&r"HKCU\Software\Team Cherry\Hollow Knight"));

        let bg3 = lookup_game_saves(None, "Baldur's Gate 3");
        assert_eq!(bg3.len(), 1);
        assert!(bg3[0]
            .save_paths
            .contains(&r"%LOCALAPPDATA%\Larian Studios\Baldur's Gate 3"));

        let cp = lookup_game_saves(Some("1091500"), "Cyberpunk 2077");
        assert_eq!(cp.len(), 1);
        assert!(cp[0]
            .save_paths
            .contains(&r"%SAVEDGAMES%\CD Projekt Red\Cyberpunk 2077"));
    }

    #[test]
    fn resolve_save_template_expands_tokens_using_roots() {
        let roots = DiscoveryRoots {
            appdata: Some(PathBuf::from(r"C:\Test\Roaming")),
            localappdata: Some(PathBuf::from(r"C:\Test\Local")),
            locallow: Some(PathBuf::from(r"C:\Test\LocalLow")),
            saved_games: Some(PathBuf::from(r"C:\Test\Saved Games")),
            documents: vec![PathBuf::from(r"C:\Test\Documents")],
            ..Default::default()
        };
        let er = resolve_save_template(r"%APPDATA%\EldenRing", &roots);
        assert_eq!(er.len(), 1);
        assert_eq!(er[0].1, PathBuf::from(r"C:\Test\Roaming\EldenRing"));

        let hk = resolve_save_template(r"%LOCALLOW%\Team Cherry\Hollow Knight", &roots);
        assert_eq!(hk.len(), 1);
        assert_eq!(
            hk[0].1,
            PathBuf::from(r"C:\Test\LocalLow\Team Cherry\Hollow Knight")
        );
    }
}
