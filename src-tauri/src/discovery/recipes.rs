use crate::models::{
    CustomDevStack, DevStack, EnvVarEntry, HeavyDirInfo, RelocationSafety, RuntimeSnapshot,
};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x08000000;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HeavyDirRecipe {
    pub id: String,
    pub label: String,
    pub path_template: String,
    pub env_var_name: Option<String>,
    pub safety: RelocationSafety,
    pub description: String,
    pub is_cache: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DevStackRecipe {
    pub id: String,
    pub name: String,
    pub description: String,
    pub icon_key: String,
    pub executable_probes: Vec<String>,
    pub version_command: Option<(String, Vec<String>)>,
    pub root_env_vars: Vec<String>,
    pub candidate_root_paths: Vec<String>,
    pub heavy_dirs: Vec<HeavyDirRecipe>,
    pub env_var_names: Vec<String>,
    pub linked_stack_ids: Vec<String>,
    pub app_match_keywords: Vec<String>,
}

/// Returns all 7 built-in JSON-serializable Dev Stack recipes.
pub fn builtin_recipes() -> Vec<DevStackRecipe> {
    vec![
        DevStackRecipe {
            id: "flutter".to_string(),
            name: "Flutter Complete Ecosystem (SDK + Android + Gradle)".to_string(),
            description: "Flutter/Dart SDK, Pub Cache, Gradle caches, Android SDK/AVDs, and Android Studio linkage"
                .to_string(),
            icon_key: "flutter".to_string(),
            executable_probes: vec!["flutter".to_string(), "dart".to_string()],
            version_command: Some(("flutter".to_string(), vec!["--version".to_string()])),
            root_env_vars: vec!["FLUTTER_ROOT".to_string(), "FLUTTER_HOME".to_string()],
            candidate_root_paths: vec![
                r"C:\src\flutter".to_string(),
                r"C:\flutter".to_string(),
                r"%USERPROFILE%\flutter".to_string(),
                r"%USERPROFILE%\fvm\default".to_string(),
                r"%LOCALAPPDATA%\flutter".to_string(),
            ],
            heavy_dirs: vec![
                HeavyDirRecipe {
                    id: "flutter_pub_cache".to_string(),
                    label: "Pub Cache".to_string(),
                    path_template: r"%LOCALAPPDATA%\Pub\Cache".to_string(),
                    env_var_name: Some("PUB_CACHE".to_string()),
                    safety: RelocationSafety::RelocatableWithRemap,
                    description: "Dart & Flutter downloaded package cache".to_string(),
                    is_cache: true,
                },
                HeavyDirRecipe {
                    id: "flutter_fvm_cache".to_string(),
                    label: "FVM Versions".to_string(),
                    path_template: r"%USERPROFILE%\fvm".to_string(),
                    env_var_name: Some("FVM_CACHE_PATH".to_string()),
                    safety: RelocationSafety::RelocatableWithRemap,
                    description: "Flutter Version Management cached SDK versions".to_string(),
                    is_cache: false,
                },
                HeavyDirRecipe {
                    id: "flutter_gradle_cache".to_string(),
                    label: "Gradle Wrapper & Cache (~/.gradle)".to_string(),
                    path_template: r"%USERPROFILE%\.gradle".to_string(),
                    env_var_name: Some("GRADLE_USER_HOME".to_string()),
                    safety: RelocationSafety::RelocatableWithRemap,
                    description: "Gradle build wrappers and Android/Flutter dependency cache"
                        .to_string(),
                    is_cache: true,
                },
                HeavyDirRecipe {
                    id: "flutter_android_sdk".to_string(),
                    label: "Android SDK (Linked with Flutter)".to_string(),
                    path_template: r"%LOCALAPPDATA%\Android\Sdk".to_string(),
                    env_var_name: Some("ANDROID_HOME".to_string()),
                    safety: RelocationSafety::RelocatableWithRemap,
                    description: "Android platforms, build-tools, NDK, and platform-tools used by Flutter"
                        .to_string(),
                    is_cache: false,
                },
                HeavyDirRecipe {
                    id: "flutter_android_avd".to_string(),
                    label: "Android AVDs & Keystore (~/.android)".to_string(),
                    path_template: r"%USERPROFILE%\.android".to_string(),
                    env_var_name: Some("ANDROID_USER_HOME".to_string()),
                    safety: RelocationSafety::RelocatableWithRemap,
                    description: "Android emulators (AVDs) and debug signing keystore".to_string(),
                    is_cache: false,
                },
                HeavyDirRecipe {
                    id: "flutter_devtools".to_string(),
                    label: "Dart / Flutter Config".to_string(),
                    path_template: r"%USERPROFILE%\.flutter-devtools".to_string(),
                    env_var_name: None,
                    safety: RelocationSafety::Relocatable,
                    description: "Flutter DevTools preferences and state".to_string(),
                    is_cache: false,
                },
                HeavyDirRecipe {
                    id: "flutter_dart_tool".to_string(),
                    label: "Dart Tool Config".to_string(),
                    path_template: r"%USERPROFILE%\.dart-tool".to_string(),
                    env_var_name: None,
                    safety: RelocationSafety::Relocatable,
                    description: "Dart analytics and package config state".to_string(),
                    is_cache: false,
                },
            ],
            env_var_names: vec![
                "FLUTTER_ROOT".to_string(),
                "FLUTTER_HOME".to_string(),
                "PUB_CACHE".to_string(),
                "FVM_CACHE_PATH".to_string(),
                "ANDROID_HOME".to_string(),
                "ANDROID_SDK_ROOT".to_string(),
                "ANDROID_USER_HOME".to_string(),
                "GRADLE_USER_HOME".to_string(),
                "JAVA_HOME".to_string(),
                "CHROME_EXECUTABLE".to_string(),
            ],
            linked_stack_ids: vec![
                "android_sdk".to_string(),
                "android_studio".to_string(),
                "vscode".to_string(),
                "dev_dotfiles".to_string(),
            ],
            app_match_keywords: vec![
                "flutter".to_string(),
                "dart".to_string(),
                "android studio".to_string(),
                "gradle".to_string(),
            ],
        },
        DevStackRecipe {
            id: "android_studio".to_string(),
            name: "Android Studio & JDK / AVD".to_string(),
            description: "Android Studio IDE, plugins, JBR/JDK, AVD emulators, and Gradle linkage"
                .to_string(),
            icon_key: "android_studio".to_string(),
            executable_probes: vec!["studio64".to_string(), "studio".to_string()],
            version_command: None,
            root_env_vars: vec!["ANDROID_STUDIO_HOME".to_string(), "JAVA_HOME".to_string()],
            candidate_root_paths: vec![
                r"%ProgramFiles%\Android\Android Studio".to_string(),
                r"%LOCALAPPDATA%\Programs\Android Studio".to_string(),
                r"C:\Android\Android Studio".to_string(),
            ],
            heavy_dirs: vec![
                HeavyDirRecipe {
                    id: "android_studio_config".to_string(),
                    label: "Android Studio Settings & Plugins".to_string(),
                    path_template: r"%APPDATA%\Google".to_string(),
                    env_var_name: None,
                    safety: RelocationSafety::Relocatable,
                    description: "Android Studio IDE settings, keymaps, and installed plugins"
                        .to_string(),
                    is_cache: false,
                },
                HeavyDirRecipe {
                    id: "android_studio_cache".to_string(),
                    label: "Android Studio System Cache".to_string(),
                    path_template: r"%LOCALAPPDATA%\Google".to_string(),
                    env_var_name: None,
                    safety: RelocationSafety::Relocatable,
                    description: "Android Studio indexes, logs, and build system caches"
                        .to_string(),
                    is_cache: true,
                },
                HeavyDirRecipe {
                    id: "android_studio_avd".to_string(),
                    label: "Android AVDs & Keystore (~/.android)".to_string(),
                    path_template: r"%USERPROFILE%\.android".to_string(),
                    env_var_name: Some("ANDROID_USER_HOME".to_string()),
                    safety: RelocationSafety::RelocatableWithRemap,
                    description: "Emulator images and debug.keystore".to_string(),
                    is_cache: false,
                },
                HeavyDirRecipe {
                    id: "android_studio_gradle".to_string(),
                    label: "Gradle Cache (~/.gradle)".to_string(),
                    path_template: r"%USERPROFILE%\.gradle".to_string(),
                    env_var_name: Some("GRADLE_USER_HOME".to_string()),
                    safety: RelocationSafety::RelocatableWithRemap,
                    description: "Gradle dependencies and wrapper cache".to_string(),
                    is_cache: true,
                },
            ],
            env_var_names: vec![
                "JAVA_HOME".to_string(),
                "ANDROID_HOME".to_string(),
                "ANDROID_SDK_ROOT".to_string(),
                "ANDROID_USER_HOME".to_string(),
                "GRADLE_USER_HOME".to_string(),
            ],
            linked_stack_ids: vec![
                "android_sdk".to_string(),
                "flutter".to_string(),
                "dev_dotfiles".to_string(),
            ],
            app_match_keywords: vec![
                "android studio".to_string(),
                "android sdk".to_string(),
                "jdk".to_string(),
                "java".to_string(),
            ],
        },
        DevStackRecipe {
            id: "node_nodered".to_string(),
            name: "Node.js & Node-RED".to_string(),
            description: "Node.js runtime, npm global modules/cache, NVM, and Node-RED flows"
                .to_string(),
            icon_key: "node_nodered".to_string(),
            executable_probes: vec![
                "node".to_string(),
                "npm".to_string(),
                "node-red".to_string(),
            ],
            version_command: Some(("node".to_string(), vec!["--version".to_string()])),
            root_env_vars: vec!["NVM_HOME".to_string(), "NVM_SYMLINK".to_string()],
            candidate_root_paths: vec![
                r"%ProgramFiles%\nodejs".to_string(),
                r"%LOCALAPPDATA%\nvm".to_string(),
                r"%APPDATA%\nvm".to_string(),
            ],
            heavy_dirs: vec![
                HeavyDirRecipe {
                    id: "npm_cache".to_string(),
                    label: "npm Cache".to_string(),
                    path_template: r"%LOCALAPPDATA%\npm-cache".to_string(),
                    env_var_name: Some("NPM_CONFIG_CACHE".to_string()),
                    safety: RelocationSafety::RelocatableWithRemap,
                    description: "npm tarball and package cache".to_string(),
                    is_cache: true,
                },
                HeavyDirRecipe {
                    id: "npm_roaming".to_string(),
                    label: "npm Global Packages".to_string(),
                    path_template: r"%APPDATA%\npm".to_string(),
                    env_var_name: Some("NPM_CONFIG_PREFIX".to_string()),
                    safety: RelocationSafety::RelocatableWithRemap,
                    description: "Globally installed npm binaries & packages".to_string(),
                    is_cache: false,
                },
                HeavyDirRecipe {
                    id: "nodered_userdir".to_string(),
                    label: "Node-RED Flows & Nodes".to_string(),
                    path_template: r"%USERPROFILE%\.node-red".to_string(),
                    env_var_name: None,
                    safety: RelocationSafety::Relocatable,
                    description: "Node-RED flows.json, credentials, and installed nodes"
                        .to_string(),
                    is_cache: false,
                },
                HeavyDirRecipe {
                    id: "pnpm_store".to_string(),
                    label: "pnpm Store".to_string(),
                    path_template: r"%LOCALAPPDATA%\pnpm\store".to_string(),
                    env_var_name: Some("PNPM_HOME".to_string()),
                    safety: RelocationSafety::RelocatableWithRemap,
                    description: "Content-addressable pnpm package store".to_string(),
                    is_cache: true,
                },
            ],
            env_var_names: vec![
                "NVM_HOME".to_string(),
                "NVM_SYMLINK".to_string(),
                "NODE_PATH".to_string(),
                "NPM_CONFIG_CACHE".to_string(),
                "NPM_CONFIG_PREFIX".to_string(),
                "PNPM_HOME".to_string(),
            ],
            linked_stack_ids: vec!["vscode".to_string(), "dev_dotfiles".to_string()],
            app_match_keywords: vec![
                "node.js".to_string(),
                "nodejs".to_string(),
                "node-red".to_string(),
                "nvm".to_string(),
            ],
        },
        DevStackRecipe {
            id: "android_sdk".to_string(),
            name: "Android SDK & Gradle".to_string(),
            description: "Android SDK platforms/build-tools, AVD emulators, and Gradle caches"
                .to_string(),
            icon_key: "android_sdk".to_string(),
            executable_probes: vec!["adb".to_string(), "sdkmanager".to_string()],
            version_command: Some(("adb".to_string(), vec!["version".to_string()])),
            root_env_vars: vec![
                "ANDROID_HOME".to_string(),
                "ANDROID_SDK_ROOT".to_string(),
            ],
            candidate_root_paths: vec![
                r"%LOCALAPPDATA%\Android\Sdk".to_string(),
                r"C:\Android\Sdk".to_string(),
            ],
            heavy_dirs: vec![
                HeavyDirRecipe {
                    id: "android_sdk_dir".to_string(),
                    label: "Android SDK".to_string(),
                    path_template: r"%LOCALAPPDATA%\Android\Sdk".to_string(),
                    env_var_name: Some("ANDROID_HOME".to_string()),
                    safety: RelocationSafety::RelocatableWithRemap,
                    description: "Android platforms, NDK, and system images".to_string(),
                    is_cache: false,
                },
                HeavyDirRecipe {
                    id: "android_avd".to_string(),
                    label: "Android AVDs & Config".to_string(),
                    path_template: r"%USERPROFILE%\.android".to_string(),
                    env_var_name: Some("ANDROID_USER_HOME".to_string()),
                    safety: RelocationSafety::RelocatableWithRemap,
                    description: "Android emulator AVD images and debug.keystore".to_string(),
                    is_cache: false,
                },
                HeavyDirRecipe {
                    id: "gradle_home".to_string(),
                    label: "Gradle Cache & Wrapper".to_string(),
                    path_template: r"%USERPROFILE%\.gradle".to_string(),
                    env_var_name: Some("GRADLE_USER_HOME".to_string()),
                    safety: RelocationSafety::RelocatableWithRemap,
                    description: "Gradle dependencies cache and daemon files".to_string(),
                    is_cache: true,
                },
            ],
            env_var_names: vec![
                "ANDROID_HOME".to_string(),
                "ANDROID_SDK_ROOT".to_string(),
                "ANDROID_USER_HOME".to_string(),
                "GRADLE_USER_HOME".to_string(),
                "JAVA_HOME".to_string(),
            ],
            linked_stack_ids: vec![
                "flutter".to_string(),
                "android_studio".to_string(),
                "dev_dotfiles".to_string(),
            ],
            app_match_keywords: vec![
                "android studio".to_string(),
                "android sdk".to_string(),
                "gradle".to_string(),
            ],
        },
        DevStackRecipe {
            id: "python".to_string(),
            name: "Python & Pip / Venv".to_string(),
            description: "Python interpreters, pip wheel cache, Poetry/uv caches, and user packages"
                .to_string(),
            icon_key: "python".to_string(),
            executable_probes: vec!["python".to_string(), "py".to_string(), "pip".to_string()],
            version_command: Some(("python".to_string(), vec!["--version".to_string()])),
            root_env_vars: vec!["PYTHONHOME".to_string(), "PYENV".to_string()],
            candidate_root_paths: vec![
                r"%LOCALAPPDATA%\Programs\Python".to_string(),
                r"C:\Python312".to_string(),
                r"C:\Python311".to_string(),
            ],
            heavy_dirs: vec![
                HeavyDirRecipe {
                    id: "pip_cache".to_string(),
                    label: "pip Cache".to_string(),
                    path_template: r"%LOCALAPPDATA%\pip\Cache".to_string(),
                    env_var_name: Some("PIP_CACHE_DIR".to_string()),
                    safety: RelocationSafety::RelocatableWithRemap,
                    description: "Downloaded Python wheels and HTTP cache".to_string(),
                    is_cache: true,
                },
                HeavyDirRecipe {
                    id: "python_roaming".to_string(),
                    label: "User Site Packages".to_string(),
                    path_template: r"%APPDATA%\Python".to_string(),
                    env_var_name: Some("PYTHONUSERBASE".to_string()),
                    safety: RelocationSafety::RelocatableWithRemap,
                    description: "User-level pip packages and scripts".to_string(),
                    is_cache: false,
                },
                HeavyDirRecipe {
                    id: "uv_cache".to_string(),
                    label: "uv Cache".to_string(),
                    path_template: r"%LOCALAPPDATA%\uv\cache".to_string(),
                    env_var_name: Some("UV_CACHE_DIR".to_string()),
                    safety: RelocationSafety::RelocatableWithRemap,
                    description: "uv package resolver cache".to_string(),
                    is_cache: true,
                },
            ],
            env_var_names: vec![
                "PYTHONHOME".to_string(),
                "PYTHONPATH".to_string(),
                "PIP_CACHE_DIR".to_string(),
                "PYTHONUSERBASE".to_string(),
                "VIRTUAL_ENV".to_string(),
                "UV_CACHE_DIR".to_string(),
            ],
            linked_stack_ids: vec!["vscode".to_string(), "dev_dotfiles".to_string()],
            app_match_keywords: vec![
                "python".to_string(),
                "anaconda".to_string(),
                "miniconda".to_string(),
            ],
        },
        DevStackRecipe {
            id: "rust_cargo".to_string(),
            name: "Rust & Cargo Toolchain".to_string(),
            description: "Rustup toolchains, Cargo registry cache, and installed Cargo binaries"
                .to_string(),
            icon_key: "rust_cargo".to_string(),
            executable_probes: vec![
                "rustc".to_string(),
                "cargo".to_string(),
                "rustup".to_string(),
            ],
            version_command: Some(("rustc".to_string(), vec!["--version".to_string()])),
            root_env_vars: vec!["CARGO_HOME".to_string(), "RUSTUP_HOME".to_string()],
            candidate_root_paths: vec![
                r"%USERPROFILE%\.cargo".to_string(),
                r"%USERPROFILE%\.rustup".to_string(),
            ],
            heavy_dirs: vec![
                HeavyDirRecipe {
                    id: "cargo_home".to_string(),
                    label: "Cargo Home & Registry".to_string(),
                    path_template: r"%USERPROFILE%\.cargo".to_string(),
                    env_var_name: Some("CARGO_HOME".to_string()),
                    safety: RelocationSafety::RelocatableWithRemap,
                    description: "Installed cargo binaries, crate registry, and git cache"
                        .to_string(),
                    is_cache: true,
                },
                HeavyDirRecipe {
                    id: "rustup_home".to_string(),
                    label: "Rustup Toolchains".to_string(),
                    path_template: r"%USERPROFILE%\.rustup".to_string(),
                    env_var_name: Some("RUSTUP_HOME".to_string()),
                    safety: RelocationSafety::RelocatableWithRemap,
                    description: "Installed Rust compiler toolchains & targets".to_string(),
                    is_cache: false,
                },
            ],
            env_var_names: vec!["CARGO_HOME".to_string(), "RUSTUP_HOME".to_string()],
            linked_stack_ids: vec!["vscode".to_string(), "dev_dotfiles".to_string()],
            app_match_keywords: vec!["rust".to_string(), "cargo".to_string(), "rustup".to_string()],
        },
        DevStackRecipe {
            id: "vscode".to_string(),
            name: "Visual Studio Code".to_string(),
            description: "VS Code settings, keybindings, snippets, extensions, and workspace state"
                .to_string(),
            icon_key: "vscode".to_string(),
            executable_probes: vec!["code".to_string()],
            version_command: Some(("code".to_string(), vec!["--version".to_string()])),
            root_env_vars: vec![],
            candidate_root_paths: vec![
                r"%LOCALAPPDATA%\Programs\Microsoft VS Code".to_string(),
                r"%ProgramFiles%\Microsoft VS Code".to_string(),
            ],
            heavy_dirs: vec![
                HeavyDirRecipe {
                    id: "vscode_extensions".to_string(),
                    label: "VS Code Extensions".to_string(),
                    path_template: r"%USERPROFILE%\.vscode\extensions".to_string(),
                    env_var_name: None,
                    safety: RelocationSafety::Relocatable,
                    description: "Installed VS Code extensions".to_string(),
                    is_cache: false,
                },
                HeavyDirRecipe {
                    id: "vscode_user_data".to_string(),
                    label: "VS Code Settings & Profiles".to_string(),
                    path_template: r"%APPDATA%\Code\User".to_string(),
                    env_var_name: None,
                    safety: RelocationSafety::Relocatable,
                    description: "settings.json, keybindings.json, snippets, and profiles"
                        .to_string(),
                    is_cache: false,
                },
                HeavyDirRecipe {
                    id: "vscode_cache".to_string(),
                    label: "VS Code Cache".to_string(),
                    path_template: r"%APPDATA%\Code\CachedExtensionVSIXs".to_string(),
                    env_var_name: None,
                    safety: RelocationSafety::Relocatable,
                    description: "Cached extension VSIX installers and workspace cache"
                        .to_string(),
                    is_cache: true,
                },
            ],
            env_var_names: vec![],
            linked_stack_ids: vec!["dev_dotfiles".to_string()],
            app_match_keywords: vec!["visual studio code".to_string(), "vscode".to_string()],
        },
        DevStackRecipe {
            id: "dev_dotfiles".to_string(),
            name: "Developer Dotfiles & Terminal".to_string(),
            description:
                ".gitconfig, .npmrc, Windows Terminal settings.json, PowerShell $PROFILE, and .android/debug.keystore"
                    .to_string(),
            icon_key: "dev_dotfiles".to_string(),
            executable_probes: vec!["git".to_string(), "wt".to_string()],
            version_command: Some(("git".to_string(), vec!["--version".to_string()])),
            root_env_vars: vec![],
            candidate_root_paths: vec![r"%USERPROFILE%".to_string()],
            heavy_dirs: vec![
                HeavyDirRecipe {
                    id: "dotfile_gitconfig".to_string(),
                    label: ".gitconfig".to_string(),
                    path_template: r"%USERPROFILE%\.gitconfig".to_string(),
                    env_var_name: None,
                    safety: RelocationSafety::Pinned,
                    description: "Global Git user identity, aliases, and credentials helper"
                        .to_string(),
                    is_cache: false,
                },
                HeavyDirRecipe {
                    id: "dotfile_npmrc".to_string(),
                    label: ".npmrc".to_string(),
                    path_template: r"%USERPROFILE%\.npmrc".to_string(),
                    env_var_name: None,
                    safety: RelocationSafety::Pinned,
                    description: "npm registry & auth configuration".to_string(),
                    is_cache: false,
                },
                HeavyDirRecipe {
                    id: "dotfile_wt_settings".to_string(),
                    label: "Windows Terminal Settings".to_string(),
                    path_template: r"%LOCALAPPDATA%\Packages\Microsoft.WindowsTerminal_8wekyb3d8bbwe\LocalState\settings.json".to_string(),
                    env_var_name: None,
                    safety: RelocationSafety::Pinned,
                    description: "Windows Terminal profiles, color schemes, and keybindings"
                        .to_string(),
                    is_cache: false,
                },
                HeavyDirRecipe {
                    id: "dotfile_pwsh_profile".to_string(),
                    label: "PowerShell $PROFILE".to_string(),
                    path_template: r"%USERPROFILE%\Documents\WindowsPowerShell\Microsoft.PowerShell_profile.ps1".to_string(),
                    env_var_name: None,
                    safety: RelocationSafety::Pinned,
                    description: "PowerShell startup profile script".to_string(),
                    is_cache: false,
                },
                HeavyDirRecipe {
                    id: "dotfile_pwsh7_profile".to_string(),
                    label: "PowerShell 7 $PROFILE".to_string(),
                    path_template: r"%USERPROFILE%\Documents\PowerShell\Microsoft.PowerShell_profile.ps1".to_string(),
                    env_var_name: None,
                    safety: RelocationSafety::Pinned,
                    description: "PowerShell 7 startup profile script".to_string(),
                    is_cache: false,
                },
                HeavyDirRecipe {
                    id: "dotfile_android_keystore".to_string(),
                    label: "Android Debug Keystore".to_string(),
                    path_template: r"%USERPROFILE%\.android\debug.keystore".to_string(),
                    env_var_name: None,
                    safety: RelocationSafety::Pinned,
                    description: "Android debug signing key for consistent APK builds"
                        .to_string(),
                    is_cache: false,
                },
            ],
            env_var_names: vec!["GIT_CONFIG_GLOBAL".to_string()],
            linked_stack_ids: vec![],
            app_match_keywords: vec!["git".to_string(), "windows terminal".to_string()],
        },
    ]
}

/// Default dependency graph among built-in stacks (`node -> [dependencies]`).
pub fn default_dependency_graph() -> HashMap<String, Vec<String>> {
    let mut graph = HashMap::new();
    for recipe in builtin_recipes() {
        if !recipe.linked_stack_ids.is_empty() {
            graph.insert(recipe.id, recipe.linked_stack_ids);
        }
    }
    graph
}

/// Classify whether a directory/file can be safely relocated directly, needs ENV/registry
/// remapping, or should stay pinned in place.
pub fn classify_relocation_safety(
    path: &str,
    env_var_name: Option<&str>,
    pinned_hint: bool,
) -> RelocationSafety {
    if pinned_hint {
        return RelocationSafety::Pinned;
    }

    let lower = path.trim().replace('/', "\\").to_ascii_lowercase();
    if lower.starts_with(r"c:\windows")
        || lower.contains(r"\system32")
        || lower.contains(r"\syswow64")
        || lower.ends_with(".gitconfig")
        || lower.ends_with(".npmrc")
        || lower.ends_with("debug.keystore")
        || lower.ends_with("settings.json")
        || lower.ends_with("_profile.ps1")
    {
        return RelocationSafety::Pinned;
    }

    if env_var_name.map(|s| !s.trim().is_empty()).unwrap_or(false)
        || lower.contains(r"\pub\cache")
        || lower.contains(r"\.cargo")
        || lower.contains(r"\.rustup")
        || lower.contains(r"\android\sdk")
        || lower.contains(r"\.gradle")
        || lower.contains(r"\npm-cache")
        || lower.contains(r"\pip\cache")
        || lower.contains(r"\program files")
    {
        return RelocationSafety::RelocatableWithRemap;
    }

    RelocationSafety::Relocatable
}

/// Cycle-safe topological sort over `app_ids` given `graph` where `graph[A] = [deps of A]`.
/// Dependencies appear BEFORE dependents. Every unique ID in `app_ids` is preserved once,
/// and deterministic input order is used as tie-breaker.
pub fn resolve_dependency_order(
    app_ids: &[String],
    graph: &HashMap<String, Vec<String>>,
) -> Vec<String> {
    let mut unique_ids: Vec<String> = Vec::new();
    let mut index_of: HashMap<String, usize> = HashMap::new();
    for id in app_ids {
        if !index_of.contains_key(id) {
            index_of.insert(id.clone(), unique_ids.len());
            unique_ids.push(id.clone());
        }
    }

    let n = unique_ids.len();
    if n <= 1 {
        return unique_ids;
    }

    // Edge: dep -> dependent (so dep comes before dependent)
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut indegree: Vec<usize> = vec![0; n];

    for (u_idx, u_id) in unique_ids.iter().enumerate() {
        if let Some(deps) = graph.get(u_id) {
            let mut seen_deps = HashSet::new();
            for dep_id in deps {
                if let Some(&dep_idx) = index_of.get(dep_id) {
                    if dep_idx != u_idx && seen_deps.insert(dep_idx) {
                        adj[dep_idx].push(u_idx);
                        indegree[u_idx] += 1;
                    }
                }
            }
        }
    }

    // Kahn's algorithm with deterministic min-index tie-breaking and cycle breaking
    let mut placed = vec![false; n];
    let mut result = Vec::with_capacity(n);

    while result.len() < n {
        let mut ready = VecDeque::new();
        for i in 0..n {
            if !placed[i] && indegree[i] == 0 {
                ready.push_back(i);
            }
        }

        if ready.is_empty() {
            // Break cycle deterministically: pick unplaced node with smallest indegree, then lowest input index
            if let Some((best_idx, _)) = (0..n)
                .filter(|&i| !placed[i])
                .map(|i| (i, indegree[i]))
                .min_by_key(|&(i, deg)| (deg, i))
            {
                ready.push_back(best_idx);
            } else {
                break;
            }
        }

        while let Some(curr) = ready.pop_front() {
            if placed[curr] {
                continue;
            }
            placed[curr] = true;
            result.push(unique_ids[curr].clone());
            for &next in &adj[curr] {
                if !placed[next] {
                    indegree[next] = indegree[next].saturating_sub(1);
                    if indegree[next] == 0 {
                        ready.push_back(next);
                    }
                }
            }
        }
    }

    result
}

pub fn expand_path_template(template: &str) -> String {
    let mut out = template.to_string();
    let mut start = 0usize;
    while let Some(rel_open) = out[start..].find('%') {
        let open = start + rel_open;
        if let Some(rel_close) = out[open + 1..].find('%') {
            let close = open + 1 + rel_close;
            let var_name = &out[open + 1..close];
            if !var_name.is_empty() {
                if let Ok(val) = std::env::var(var_name) {
                    out.replace_range(open..=close, &val);
                    start = open + val.len();
                    continue;
                }
            }
            start = close + 1;
        } else {
            break;
        }
    }
    out
}

fn find_executable_in_path(exe: &str) -> Option<PathBuf> {
    let path_env = std::env::var_os("PATH")?;
    let exts: Vec<String> = if cfg!(target_os = "windows") {
        vec![
            "".to_string(),
            ".exe".to_string(),
            ".cmd".to_string(),
            ".bat".to_string(),
        ]
    } else {
        vec!["".to_string()]
    };

    for dir in std::env::split_paths(&path_env) {
        for ext in &exts {
            let candidate = dir.join(format!("{}{}", exe, ext));
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

fn run_command_with_timeout(program: &str, args: &[&str], timeout_ms: u64) -> Option<String> {
    let mut cmd = if cfg!(target_os = "windows") {
        let mut c = Command::new("cmd");
        c.arg("/C").arg(program).args(args);
        c
    } else {
        let mut c = Command::new(program);
        c.args(args);
        c
    };

    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let mut child = cmd.spawn().ok()?;
    let stdout = child.stdout.take();
    let reader_handle = stdout.map(|mut out| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = out.read_to_end(&mut buf);
            buf
        })
    });

    let start = Instant::now();
    let timeout = Duration::from_millis(timeout_ms);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let bytes = reader_handle
                    .and_then(|h| h.join().ok())
                    .unwrap_or_default();
                if status.success() || !bytes.is_empty() {
                    return Some(String::from_utf8_lossy(&bytes).trim().to_string());
                }
                return None;
            }
            Ok(None) => {
                if start.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(_) => {
                let _ = child.kill();
                return None;
            }
        }
    }
}

fn extract_clean_version(raw: &str) -> Option<String> {
    let first_line = raw.lines().next()?.trim();
    if first_line.is_empty() {
        return None;
    }
    for token in first_line.split_whitespace() {
        let cleaned = token.trim_start_matches('v').trim_matches(',');
        if cleaned.chars().next().is_some_and(|c| c.is_ascii_digit()) && cleaned.contains('.') {
            return Some(cleaned.to_string());
        }
    }
    Some(first_line.chars().take(32).collect())
}

fn probe_single_recipe(recipe: &DevStackRecipe, all_env_vars: &[EnvVarEntry]) -> DevStack {
    // 1. Resolve root_path from env vars, candidate paths, or PATH executable
    let mut root_path: Option<String> = None;
    for env_name in &recipe.root_env_vars {
        if let Ok(val) = std::env::var(env_name) {
            let trimmed = val.trim().to_string();
            if !trimmed.is_empty() && Path::new(&trimmed).exists() {
                root_path = Some(trimmed);
                break;
            }
        }
    }

    if root_path.is_none() {
        for tmpl in &recipe.candidate_root_paths {
            let expanded = expand_path_template(tmpl);
            if !expanded.is_empty() && Path::new(&expanded).exists() {
                root_path = Some(expanded);
                break;
            }
        }
    }

    let mut exe_found = false;
    for exe in &recipe.executable_probes {
        if let Some(exe_path) = find_executable_in_path(exe) {
            exe_found = true;
            if root_path.is_none() {
                if let Some(parent) = exe_path.parent() {
                    let root_candidate = if parent
                        .file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.eq_ignore_ascii_case("bin"))
                    {
                        parent.parent().unwrap_or(parent)
                    } else {
                        parent
                    };
                    root_path = Some(root_candidate.to_string_lossy().to_string());
                }
            }
            break;
        }
    }

    // 2. Resolve heavy dirs & sizes
    let mut heavy_dirs: Vec<HeavyDirInfo> = Vec::new();
    let mut any_heavy_exists = false;
    for hd in &recipe.heavy_dirs {
        let resolved_path = hd
            .env_var_name
            .as_deref()
            .and_then(|env_n| std::env::var(env_n).ok())
            .filter(|v| !v.trim().is_empty())
            .unwrap_or_else(|| expand_path_template(&hd.path_template));

        let p = Path::new(&resolved_path);
        let exists = p.exists();
        if exists {
            any_heavy_exists = true;
        }
        let size_bytes = if exists {
            super::footprint::dir_size_safe(p)
        } else {
            0
        };

        heavy_dirs.push(HeavyDirInfo {
            id: hd.id.clone(),
            label: hd.label.clone(),
            path: resolved_path,
            size_bytes,
            safety: hd.safety,
            env_var_name: hd.env_var_name.clone(),
            description: Some(hd.description.clone()),
        });
    }

    let detected = exe_found || root_path.is_some() || any_heavy_exists;

    // 3. Probe version only when executable/root is detected (with short timeout)
    let version = if exe_found {
        recipe.version_command.as_ref().and_then(|(prog, args)| {
            let arg_refs: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
            run_command_with_timeout(prog, &arg_refs, 1800)
                .as_deref()
                .and_then(extract_clean_version)
        })
    } else {
        None
    };

    // 4. Match ENV vars
    let matched_env_vars: Vec<EnvVarEntry> = all_env_vars
        .iter()
        .filter(|ev| {
            recipe
                .env_var_names
                .iter()
                .any(|n| n.eq_ignore_ascii_case(&ev.name))
                || (ev.name.eq_ignore_ascii_case("PATH")
                    && root_path.as_ref().is_some_and(|rp| {
                        !rp.is_empty()
                            && ev
                                .value
                                .to_ascii_lowercase()
                                .contains(&rp.to_ascii_lowercase())
                    }))
        })
        .cloned()
        .collect();

    DevStack {
        id: recipe.id.clone(),
        recipe_id: recipe.id.clone(),
        name: recipe.name.clone(),
        description: recipe.description.clone(),
        detected,
        version,
        root_path,
        heavy_dirs,
        env_vars: matched_env_vars,
        linked_stack_ids: recipe.linked_stack_ids.clone(),
        icon_key: recipe.icon_key.clone(),
        is_custom: false,
    }
}

/// Narrow `%APPDATA%\Google` / `%LOCALAPPDATA%\Google` specifically to `AndroidStudio*` folders when present
/// so we don't accidentally include Chrome user data inside the Android Studio stack.
fn resolve_android_studio_dirs(stack: &mut DevStack) {
    if stack.recipe_id != "android_studio" {
        return;
    }
    let mut refined: Vec<HeavyDirInfo> = Vec::new();
    for hd in &stack.heavy_dirs {
        if hd.id == "android_studio_config" || hd.id == "android_studio_cache" {
            let parent = Path::new(&hd.path);
            if parent.is_dir() {
                if let Ok(entries) = std::fs::read_dir(parent) {
                    for entry in entries.flatten() {
                        let p = entry.path();
                        let fname = entry.file_name().to_string_lossy().to_string();
                        if p.is_dir() && fname.to_ascii_lowercase().starts_with("androidstudio") {
                            refined.push(HeavyDirInfo {
                                id: format!("{}_{}", hd.id, fname.to_ascii_lowercase()),
                                label: format!("{} ({})", hd.label, fname),
                                path: p.to_string_lossy().to_string(),
                                size_bytes: super::footprint::dir_size_safe(&p),
                                safety: hd.safety,
                                env_var_name: hd.env_var_name.clone(),
                                description: hd.description.clone(),
                            });
                            stack.detected = true;
                        }
                    }
                }
            }
        } else {
            refined.push(hd.clone());
        }
    }
    if !refined.is_empty() {
        stack.heavy_dirs = refined;
    }
}

pub fn probe_custom_stack(custom: &CustomDevStack, all_env_vars: &[EnvVarEntry]) -> DevStack {
    let expanded_root = expand_path_template(custom.root_path.trim());
    let root_exists = !expanded_root.is_empty() && Path::new(&expanded_root).exists();
    let root_path = if expanded_root.is_empty() {
        None
    } else {
        Some(expanded_root.clone())
    };

    let mut any_heavy_exists = false;
    let heavy_dirs: Vec<HeavyDirInfo> = custom
        .heavy_dirs
        .iter()
        .map(|hd| {
            let resolved = expand_path_template(hd.path.trim());
            let p = Path::new(&resolved);
            let exists = !resolved.is_empty() && p.exists();
            if exists {
                any_heavy_exists = true;
            }
            let size_bytes = if exists {
                super::footprint::dir_size_safe(p)
            } else {
                0
            };
            HeavyDirInfo {
                id: hd.id.clone(),
                label: hd.label.clone(),
                path: resolved,
                size_bytes,
                safety: hd.safety,
                env_var_name: hd.env_var_name.clone(),
                description: hd.description.clone(),
            }
        })
        .collect();

    let matched_env_vars: Vec<EnvVarEntry> = all_env_vars
        .iter()
        .filter(|ev| {
            custom
                .env_var_names
                .iter()
                .any(|n| n.eq_ignore_ascii_case(&ev.name))
                || (!expanded_root.is_empty()
                    && ev.name.eq_ignore_ascii_case("PATH")
                    && ev
                        .value
                        .to_ascii_lowercase()
                        .contains(&expanded_root.to_ascii_lowercase()))
        })
        .cloned()
        .collect();

    DevStack {
        id: custom.id.clone(),
        recipe_id: custom.id.clone(),
        name: custom.name.clone(),
        description: custom.description.clone(),
        detected: root_exists || any_heavy_exists,
        version: None,
        root_path,
        heavy_dirs,
        env_vars: matched_env_vars,
        linked_stack_ids: custom.linked_stack_ids.clone(),
        icon_key: custom
            .icon_key
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "custom".to_string()),
        is_custom: true,
    }
}

/// Dynamically links Android Studio with Flutter & Android SDK only when Android Studio is detected
/// on the machine; removes the link otherwise so users aren't prompted for an absent IDE.
pub fn apply_dynamic_android_studio_links(stacks: &mut [DevStack]) {
    let android_studio_detected = stacks
        .iter()
        .any(|s| s.recipe_id == "android_studio" && s.detected);

    if android_studio_detected {
        let flutter_detected = stacks.iter().any(|s| s.recipe_id == "flutter" && s.detected);
        for stack in stacks.iter_mut() {
            if stack.recipe_id == "flutter" || stack.recipe_id == "android_sdk" {
                if !stack
                    .linked_stack_ids
                    .iter()
                    .any(|id| id == "android_studio")
                {
                    stack.linked_stack_ids.push("android_studio".to_string());
                }
            } else if stack.recipe_id == "android_studio" && flutter_detected {
                if !stack.linked_stack_ids.iter().any(|id| id == "flutter") {
                    stack.linked_stack_ids.push("flutter".to_string());
                }
            }
        }
    } else {
        for stack in stacks.iter_mut() {
            if stack.recipe_id == "flutter" || stack.recipe_id == "android_sdk" {
                stack
                    .linked_stack_ids
                    .retain(|id| id != "android_studio");
            }
        }
    }
}

/// Probe all built-in Dev Stack recipes plus user-defined custom Dev Stacks in parallel.
pub fn scan_dev_stacks_with_recipes() -> Vec<DevStack> {
    let recipes = builtin_recipes();
    let all_env = super::registry::read_env_vars();
    let custom_stacks = crate::vault::load_settings_default().custom_dev_stacks;

    let mut stacks: Vec<DevStack> = std::thread::scope(|s| {
        let handles: Vec<_> = recipes
            .iter()
            .map(|recipe| {
                let env_ref = &all_env;
                s.spawn(move || {
                    let mut st = probe_single_recipe(recipe, env_ref);
                    resolve_android_studio_dirs(&mut st);
                    st
                })
            })
            .collect();

        handles
            .into_iter()
            .filter_map(|h| h.join().ok())
            .collect()
    });

    apply_dynamic_android_studio_links(&mut stacks);

    for custom in &custom_stacks {
        stacks.push(probe_custom_stack(custom, &all_env));
    }

    stacks
}

/// Best-effort runtime snapshot capturing global npm, pip freeze, and winget summaries
/// with short timeouts so it never hangs.
pub fn collect_runtime_snapshot() -> RuntimeSnapshot {
    std::thread::scope(|s| {
        let npm_handle = s.spawn(|| {
            if find_executable_in_path("npm").is_none() {
                return None;
            }
            let out = run_command_with_timeout("npm", &["list", "-g", "--depth=0", "--json"], 2500)
                .or_else(|| run_command_with_timeout("npm", &["list", "-g", "--depth=0"], 2000))?;
            if out.trim().starts_with('{') {
                if let Ok(val) = serde_json::from_str::<serde_json::Value>(&out) {
                    if let Some(deps) = val.get("dependencies").and_then(|d| d.as_object()) {
                        let list: Vec<String> = deps
                            .iter()
                            .map(|(k, v)| {
                                let ver = v
                                    .get("version")
                                    .and_then(|s| s.as_str())
                                    .unwrap_or("latest");
                                format!("{}@{}", k, ver)
                            })
                            .collect();
                        return Some(list);
                    }
                }
            }
            let lines: Vec<String> = out
                .lines()
                .skip(1)
                .map(|l| l.trim().trim_start_matches(['├', '└', '─', '│', ' ']).to_string())
                .filter(|l| !l.is_empty())
                .collect();
            if lines.is_empty() {
                None
            } else {
                Some(lines)
            }
        });

        let pip_handle = s.spawn(|| {
            if find_executable_in_path("pip").is_none() {
                return None;
            }
            let out = run_command_with_timeout("pip", &["freeze", "--disable-pip-version-check"], 2500)?;
            let lines: Vec<String> = out
                .lines()
                .map(|l| l.trim().to_string())
                .filter(|l| !l.is_empty() && !l.starts_with('#'))
                .take(300)
                .collect();
            if lines.is_empty() {
                None
            } else {
                Some(lines)
            }
        });

        let winget_handle = s.spawn(|| {
            if find_executable_in_path("winget").is_none() {
                return None;
            }
            let tmp_path = std::env::temp_dir().join(format!(
                "clonebox_winget_{}.json",
                std::process::id()
            ));
            let tmp_str = tmp_path.to_string_lossy().to_string();
            let export_ok = run_command_with_timeout(
                "winget",
                &[
                    "export",
                    "-o",
                    &tmp_str,
                    "--accept-source-agreements",
                    "--disable-interactivity",
                ],
                3500,
            )
            .is_some();

            if export_ok && tmp_path.exists() {
                let content = std::fs::read_to_string(&tmp_path).ok();
                let _ = std::fs::remove_file(&tmp_path);
                if let Some(json_str) = content {
                    if !json_str.trim().is_empty() {
                        return Some(json_str);
                    }
                }
            }
            let _ = std::fs::remove_file(&tmp_path);
            None
        });

        RuntimeSnapshot {
            winget_json: winget_handle.join().ok().flatten(),
            npm_globals: npm_handle.join().ok().flatten(),
            pip_freeze: pip_handle.join().ok().flatten(),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_recipes_include_all_seven_stacks_and_serialize_to_json() {
        let recipes = builtin_recipes();
        let ids: Vec<&str> = recipes.iter().map(|r| r.id.as_str()).collect();
        for expected in [
            "flutter",
            "android_studio",
            "node_nodered",
            "android_sdk",
            "python",
            "rust_cargo",
            "vscode",
            "dev_dotfiles",
        ] {
            assert!(ids.contains(&expected), "Missing recipe: {}", expected);
        }
        assert_eq!(recipes.len(), 8);

        let flutter = recipes.iter().find(|r| r.id == "flutter").unwrap();
        let flutter_dir_ids: Vec<&str> = flutter.heavy_dirs.iter().map(|h| h.id.as_str()).collect();
        assert!(flutter_dir_ids.contains(&"flutter_pub_cache"));
        assert!(flutter_dir_ids.contains(&"flutter_gradle_cache"));
        assert!(flutter_dir_ids.contains(&"flutter_android_sdk"));
        assert!(flutter_dir_ids.contains(&"flutter_android_avd"));
        assert!(flutter.linked_stack_ids.contains(&"android_sdk".to_string()));
        assert!(flutter.linked_stack_ids.contains(&"android_studio".to_string()));

        let dotfiles = recipes.iter().find(|r| r.id == "dev_dotfiles").unwrap();
        let templates: Vec<&str> = dotfiles
            .heavy_dirs
            .iter()
            .map(|h| h.path_template.as_str())
            .collect();
        assert!(templates.iter().any(|t| t.contains(".gitconfig")));
        assert!(templates.iter().any(|t| t.contains(".npmrc")));
        assert!(templates.iter().any(|t| t.contains("settings.json")));
        assert!(templates.iter().any(|t| t.contains("Microsoft.PowerShell_profile.ps1")));
        assert!(templates.iter().any(|t| t.contains("debug.keystore")));

        let json = serde_json::to_string(&recipes).expect("serialize recipes");
        let parsed: Vec<DevStackRecipe> = serde_json::from_str(&json).expect("deserialize recipes");
        assert_eq!(parsed.len(), 8);
    }

    #[test]
    fn probe_custom_stack_detects_existing_dirs_and_sizes() {
        let dir = std::env::temp_dir().join(format!("clonebox_custom_stack_{}", std::process::id()));
        let cache = dir.join("pkg_cache");
        std::fs::create_dir_all(&cache).unwrap();
        std::fs::write(cache.join("mod.dat"), vec![7u8; 400]).unwrap();

        let custom = CustomDevStack {
            id: "custom-go-env".to_string(),
            name: "Go Workspace".to_string(),
            description: "Custom Go SDK & module cache".to_string(),
            root_path: dir.to_string_lossy().to_string(),
            heavy_dirs: vec![HeavyDirInfo {
                id: "go-mod-cache".to_string(),
                label: "Go Module Cache".to_string(),
                path: cache.to_string_lossy().to_string(),
                size_bytes: 0,
                safety: RelocationSafety::RelocatableWithRemap,
                env_var_name: Some("GOMODCACHE".to_string()),
                description: None,
            }],
            env_var_names: vec!["GOPATH".to_string()],
            registry_keys: vec![],
            linked_stack_ids: vec!["vscode".to_string()],
            icon_key: Some("custom".to_string()),
        };

        let probed = probe_custom_stack(&custom, &[]);
        assert!(probed.detected);
        assert!(probed.is_custom);
        assert_eq!(probed.heavy_dirs[0].size_bytes, 400);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn topological_dependency_order_places_dependencies_first() {
        let mut graph = HashMap::new();
        graph.insert(
            "flutter".to_string(),
            vec!["android_sdk".to_string(), "vscode".to_string()],
        );
        graph.insert("android_sdk".to_string(), vec!["dev_dotfiles".to_string()]);
        graph.insert("vscode".to_string(), vec!["dev_dotfiles".to_string()]);

        let input = vec![
            "flutter".to_string(),
            "vscode".to_string(),
            "android_sdk".to_string(),
            "dev_dotfiles".to_string(),
        ];
        let ordered = resolve_dependency_order(&input, &graph);
        assert_eq!(ordered.len(), 4);

        let pos = |id: &str| ordered.iter().position(|x| x == id).unwrap();
        assert!(pos("dev_dotfiles") < pos("android_sdk"));
        assert!(pos("dev_dotfiles") < pos("vscode"));
        assert!(pos("android_sdk") < pos("flutter"));
        assert!(pos("vscode") < pos("flutter"));
    }

    #[test]
    fn topological_dependency_order_is_cycle_safe_and_preserves_all_nodes() {
        let mut graph = HashMap::new();
        graph.insert("a".to_string(), vec!["b".to_string()]);
        graph.insert("b".to_string(), vec!["c".to_string()]);
        graph.insert("c".to_string(), vec!["a".to_string()]);

        let input = vec![
            "a".to_string(),
            "b".to_string(),
            "c".to_string(),
            "a".to_string(), // duplicate should be deduplicated
            "standalone".to_string(),
        ];
        let ordered = resolve_dependency_order(&input, &graph);
        assert_eq!(ordered.len(), 4);
        assert!(ordered.contains(&"a".to_string()));
        assert!(ordered.contains(&"b".to_string()));
        assert!(ordered.contains(&"c".to_string()));
        assert!(ordered.contains(&"standalone".to_string()));
    }

    #[test]
    fn relocation_safety_classification_handles_all_categories() {
        assert_eq!(
            classify_relocation_safety(r"C:\Users\Amr\.gitconfig", None, false),
            RelocationSafety::Pinned
        );
        assert_eq!(
            classify_relocation_safety(r"C:\Windows\System32", None, false),
            RelocationSafety::Pinned
        );
        assert_eq!(
            classify_relocation_safety(r"C:\Users\Amr\AppData\Local\Pub\Cache", Some("PUB_CACHE"), false),
            RelocationSafety::RelocatableWithRemap
        );
        assert_eq!(
            classify_relocation_safety(r"D:\Apps\PortableTool\Data", None, false),
            RelocationSafety::Relocatable
        );
    }

    fn make_stub_stack(id: &str, detected: bool, linked: &[&str]) -> DevStack {
        DevStack {
            id: id.to_string(),
            recipe_id: id.to_string(),
            name: id.to_string(),
            description: String::new(),
            detected,
            version: None,
            root_path: None,
            heavy_dirs: vec![],
            env_vars: vec![],
            linked_stack_ids: linked.iter().map(|s| s.to_string()).collect(),
            icon_key: id.to_string(),
            is_custom: false,
        }
    }

    #[test]
    fn dynamic_android_studio_links_detach_when_absent_and_attach_when_present() {
        let mut absent = vec![
            make_stub_stack("flutter", true, &["android_sdk", "android_studio", "java"]),
            make_stub_stack("android_sdk", true, &["flutter", "android_studio", "java"]),
            make_stub_stack("android_studio", false, &["android_sdk", "flutter"]),
        ];
        apply_dynamic_android_studio_links(&mut absent);
        assert!(!absent[0].linked_stack_ids.contains(&"android_studio".to_string()));
        assert!(absent[0].linked_stack_ids.contains(&"android_sdk".to_string()));
        assert!(!absent[1].linked_stack_ids.contains(&"android_studio".to_string()));

        let mut present = vec![
            make_stub_stack("flutter", true, &["android_sdk", "java"]),
            make_stub_stack("android_sdk", true, &["flutter", "java"]),
            make_stub_stack("android_studio", true, &["android_sdk"]),
        ];
        apply_dynamic_android_studio_links(&mut present);
        assert!(present[0].linked_stack_ids.contains(&"android_studio".to_string()));
        assert!(present[1].linked_stack_ids.contains(&"android_studio".to_string()));
        assert!(present[2].linked_stack_ids.contains(&"flutter".to_string()));
    }
}
