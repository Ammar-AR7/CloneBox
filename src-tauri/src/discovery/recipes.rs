use crate::models::{
    ConfidenceLevel, CustomDevStack, DevStack, EnvVarEntry, HeavyDirInfo, PortabilityAssessment,
    PortabilityRecommendation, PortabilityVerdict, PortabilityWarning, RelocationSafety,
    RuntimeSnapshot, SuccessConfidence,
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

/// Returns all 21 built-in JSON-serializable Dev Stack recipes.
pub fn builtin_recipes() -> Vec<DevStackRecipe> {
    vec![
        DevStackRecipe {
            id: "flutter".to_string(),
            name: "Flutter Complete Ecosystem (SDK + Android + Gradle)".to_string(),
            description: "Flutter/Dart SDK, Pub Cache, Gradle caches, Android SDK/AVDs, and Android Studio linkage"
                .to_string(),
            icon_key: "flutter".to_string(),
            executable_probes: vec!["flutter".to_string()],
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
            linked_stack_ids: vec![
                "vscode".to_string(),
                "dev_dotfiles".to_string(),
                "cpp_toolchain".to_string(),
                "visual_studio".to_string(),
            ],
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
                r"C:\Python313".to_string(),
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
            linked_stack_ids: vec![
                "vscode".to_string(),
                "dev_dotfiles".to_string(),
                "cpp_toolchain".to_string(),
                "visual_studio".to_string(),
            ],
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
            linked_stack_ids: vec![
                "vscode".to_string(),
                "dev_dotfiles".to_string(),
                "cpp_toolchain".to_string(),
                "visual_studio".to_string(),
            ],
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
            candidate_root_paths: vec![],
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
        DevStackRecipe {
            id: "dotnet".to_string(),
            name: ".NET SDK & NuGet".to_string(),
            description: ".NET SDKs, global tools, and NuGet package & HTTP v3 caches"
                .to_string(),
            icon_key: "dotnet".to_string(),
            executable_probes: vec!["dotnet".to_string()],
            version_command: Some(("dotnet".to_string(), vec!["--version".to_string()])),
            root_env_vars: vec!["DOTNET_ROOT".to_string(), "DOTNET_ROOT(x86)".to_string()],
            candidate_root_paths: vec![
                r"%ProgramFiles%\dotnet".to_string(),
                r"%USERPROFILE%\.dotnet".to_string(),
            ],
            heavy_dirs: vec![
                HeavyDirRecipe {
                    id: "dotnet_nuget_packages".to_string(),
                    label: "NuGet Packages Cache".to_string(),
                    path_template: r"%USERPROFILE%\.nuget\packages".to_string(),
                    env_var_name: Some("NUGET_PACKAGES".to_string()),
                    safety: RelocationSafety::RelocatableWithRemap,
                    description: "Downloaded NuGet package cache".to_string(),
                    is_cache: true,
                },
                HeavyDirRecipe {
                    id: "dotnet_nuget_v3".to_string(),
                    label: "NuGet HTTP v3 Cache".to_string(),
                    path_template: r"%LOCALAPPDATA%\NuGet\v3-cache".to_string(),
                    env_var_name: None,
                    safety: RelocationSafety::Relocatable,
                    description: "NuGet feed HTTP v3 cache".to_string(),
                    is_cache: true,
                },
                HeavyDirRecipe {
                    id: "dotnet_tools".to_string(),
                    label: ".NET Global Tools".to_string(),
                    path_template: r"%USERPROFILE%\.dotnet\tools".to_string(),
                    env_var_name: Some("DOTNET_CLI_HOME".to_string()),
                    safety: RelocationSafety::RelocatableWithRemap,
                    description: "Globally installed dotnet CLI tools".to_string(),
                    is_cache: false,
                },
            ],
            env_var_names: vec![
                "DOTNET_ROOT".to_string(),
                "DOTNET_ROOT(x86)".to_string(),
                "NUGET_PACKAGES".to_string(),
                "DOTNET_CLI_HOME".to_string(),
                "DOTNET_CLI_TELEMETRY_OPTOUT".to_string(),
            ],
            linked_stack_ids: vec![
                "visual_studio".to_string(),
                "vscode".to_string(),
                "dev_dotfiles".to_string(),
            ],
            app_match_keywords: vec![
                ".net sdk".to_string(),
                "microsoft .net".to_string(),
                "dotnet".to_string(),
            ],
        },
        DevStackRecipe {
            id: "java_jdk".to_string(),
            name: "Java / JDK & Maven".to_string(),
            description: "Java Development Kits (Temurin/OpenJDK/Oracle), Maven local repo, and Gradle cache"
                .to_string(),
            icon_key: "java_jdk".to_string(),
            executable_probes: vec!["java".to_string(), "javac".to_string(), "mvn".to_string()],
            version_command: Some(("java".to_string(), vec!["-version".to_string()])),
            root_env_vars: vec![
                "JAVA_HOME".to_string(),
                "JDK_HOME".to_string(),
                "M2_HOME".to_string(),
                "MAVEN_HOME".to_string(),
            ],
            candidate_root_paths: vec![
                r"%ProgramFiles%\Java".to_string(),
                r"%ProgramFiles%\Eclipse Adoptium".to_string(),
                r"%ProgramFiles%\Microsoft".to_string(),
                r"%ProgramFiles%\Zulu".to_string(),
            ],
            heavy_dirs: vec![
                HeavyDirRecipe {
                    id: "maven_repo".to_string(),
                    label: "Maven Local Repository (~/.m2)".to_string(),
                    path_template: r"%USERPROFILE%\.m2\repository".to_string(),
                    env_var_name: Some("MAVEN_REPO_LOCAL".to_string()),
                    safety: RelocationSafety::RelocatableWithRemap,
                    description: "Maven downloaded JARs and POM artifacts".to_string(),
                    is_cache: true,
                },
                HeavyDirRecipe {
                    id: "java_gradle_cache".to_string(),
                    label: "Gradle Cache (~/.gradle)".to_string(),
                    path_template: r"%USERPROFILE%\.gradle".to_string(),
                    env_var_name: Some("GRADLE_USER_HOME".to_string()),
                    safety: RelocationSafety::RelocatableWithRemap,
                    description: "Gradle build wrappers and dependency cache".to_string(),
                    is_cache: true,
                },
            ],
            env_var_names: vec![
                "JAVA_HOME".to_string(),
                "JDK_HOME".to_string(),
                "M2_HOME".to_string(),
                "MAVEN_HOME".to_string(),
                "GRADLE_USER_HOME".to_string(),
            ],
            linked_stack_ids: vec![
                "flutter".to_string(),
                "android_sdk".to_string(),
                "android_studio".to_string(),
                "jetbrains".to_string(),
            ],
            app_match_keywords: vec![
                "jdk".to_string(),
                "openjdk".to_string(),
                "temurin".to_string(),
                "adoptium".to_string(),
                "zulu".to_string(),
                "java".to_string(),
                "maven".to_string(),
            ],
        },
        DevStackRecipe {
            id: "golang".to_string(),
            name: "Go (Golang)".to_string(),
            description: "Go compiler toolchain, module cache (GOMODCACHE), and build cache"
                .to_string(),
            icon_key: "golang".to_string(),
            executable_probes: vec!["go".to_string()],
            version_command: Some(("go".to_string(), vec!["version".to_string()])),
            root_env_vars: vec!["GOROOT".to_string(), "GOPATH".to_string()],
            candidate_root_paths: vec![r"%ProgramFiles%\Go".to_string(), r"C:\Go".to_string()],
            heavy_dirs: vec![
                HeavyDirRecipe {
                    id: "go_mod_cache".to_string(),
                    label: "Go Module Cache".to_string(),
                    path_template: r"%USERPROFILE%\go\pkg\mod".to_string(),
                    env_var_name: Some("GOMODCACHE".to_string()),
                    safety: RelocationSafety::RelocatableWithRemap,
                    description: "Downloaded Go module dependencies".to_string(),
                    is_cache: true,
                },
                HeavyDirRecipe {
                    id: "go_build_cache".to_string(),
                    label: "Go Build Cache".to_string(),
                    path_template: r"%LOCALAPPDATA%\go-build".to_string(),
                    env_var_name: Some("GOCACHE".to_string()),
                    safety: RelocationSafety::RelocatableWithRemap,
                    description: "Compiled Go build artifacts cache".to_string(),
                    is_cache: true,
                },
            ],
            env_var_names: vec![
                "GOROOT".to_string(),
                "GOPATH".to_string(),
                "GOMODCACHE".to_string(),
                "GOCACHE".to_string(),
                "GOBIN".to_string(),
            ],
            linked_stack_ids: vec![
                "vscode".to_string(),
                "dev_dotfiles".to_string(),
                "cpp_toolchain".to_string(),
                "visual_studio".to_string(),
            ],
            app_match_keywords: vec!["go programming language".to_string(), "golang".to_string()],
        },
        DevStackRecipe {
            id: "php_web".to_string(),
            name: "PHP / Composer / Laragon / XAMPP".to_string(),
            description: "PHP runtime, Composer global packages/cache, and local Laragon/XAMPP stacks"
                .to_string(),
            icon_key: "php_web".to_string(),
            executable_probes: vec!["php".to_string(), "composer".to_string()],
            version_command: Some(("php".to_string(), vec!["-v".to_string()])),
            root_env_vars: vec!["PHP_HOME".to_string(), "COMPOSER_HOME".to_string()],
            candidate_root_paths: vec![
                r"C:\laragon".to_string(),
                r"C:\xampp".to_string(),
                r"C:\php".to_string(),
            ],
            heavy_dirs: vec![
                HeavyDirRecipe {
                    id: "composer_home".to_string(),
                    label: "Composer Global Config".to_string(),
                    path_template: r"%APPDATA%\Composer".to_string(),
                    env_var_name: Some("COMPOSER_HOME".to_string()),
                    safety: RelocationSafety::RelocatableWithRemap,
                    description: "Global Composer packages and auth.json".to_string(),
                    is_cache: false,
                },
                HeavyDirRecipe {
                    id: "composer_cache".to_string(),
                    label: "Composer Package Cache".to_string(),
                    path_template: r"%LOCALAPPDATA%\Composer".to_string(),
                    env_var_name: Some("COMPOSER_CACHE_DIR".to_string()),
                    safety: RelocationSafety::RelocatableWithRemap,
                    description: "Cached PHP Composer archives".to_string(),
                    is_cache: true,
                },
            ],
            env_var_names: vec![
                "COMPOSER_HOME".to_string(),
                "COMPOSER_CACHE_DIR".to_string(),
                "PHP_HOME".to_string(),
            ],
            linked_stack_ids: vec![
                "node_nodered".to_string(),
                "vscode".to_string(),
                "databases".to_string(),
            ],
            app_match_keywords: vec![
                "laragon".to_string(),
                "xampp".to_string(),
                "wamp".to_string(),
                "php".to_string(),
                "composer".to_string(),
            ],
        },
        DevStackRecipe {
            id: "docker".to_string(),
            name: "Docker Desktop & Containers".to_string(),
            description: "Docker CLI config, plugins, and Docker Desktop WSL2 data stores"
                .to_string(),
            icon_key: "docker".to_string(),
            executable_probes: vec!["docker".to_string()],
            version_command: Some(("docker".to_string(), vec!["--version".to_string()])),
            root_env_vars: vec!["DOCKER_CONFIG".to_string()],
            candidate_root_paths: vec![r"%ProgramFiles%\Docker\Docker".to_string()],
            heavy_dirs: vec![
                HeavyDirRecipe {
                    id: "docker_config".to_string(),
                    label: "Docker Config (~/.docker)".to_string(),
                    path_template: r"%USERPROFILE%\.docker".to_string(),
                    env_var_name: Some("DOCKER_CONFIG".to_string()),
                    safety: RelocationSafety::RelocatableWithRemap,
                    description: "Docker CLI contexts, config.json, and CLI plugins"
                        .to_string(),
                    is_cache: false,
                },
                HeavyDirRecipe {
                    id: "docker_wsl_data".to_string(),
                    label: "Docker Desktop WSL Data".to_string(),
                    path_template: r"%LOCALAPPDATA%\Docker\wsl".to_string(),
                    env_var_name: None,
                    safety: RelocationSafety::Pinned,
                    description: "Docker Desktop WSL2 virtual disk images (vhdx)".to_string(),
                    is_cache: false,
                },
            ],
            env_var_names: vec!["DOCKER_CONFIG".to_string(), "DOCKER_HOST".to_string()],
            linked_stack_ids: vec!["dev_dotfiles".to_string()],
            app_match_keywords: vec!["docker desktop".to_string(), "docker".to_string()],
        },
        DevStackRecipe {
            id: "cpp_toolchain".to_string(),
            name: "C/C++ (CMake / MSYS2 / vcpkg)".to_string(),
            description: "CMake, MinGW/MSYS2 toolchains, and vcpkg package/binary caches"
                .to_string(),
            icon_key: "cpp_toolchain".to_string(),
            executable_probes: vec![
                "cmake".to_string(),
                "g++".to_string(),
                "gcc".to_string(),
                "vcpkg".to_string(),
            ],
            version_command: Some(("cmake".to_string(), vec!["--version".to_string()])),
            root_env_vars: vec!["VCPKG_ROOT".to_string(), "MINGW_HOME".to_string()],
            candidate_root_paths: vec![
                r"C:\msys64".to_string(),
                r"C:\vcpkg".to_string(),
                r"%ProgramFiles%\CMake".to_string(),
                r"%ProgramFiles%\LLVM".to_string(),
            ],
            heavy_dirs: vec![
                HeavyDirRecipe {
                    id: "vcpkg_cache".to_string(),
                    label: "vcpkg Binary Cache".to_string(),
                    path_template: r"%LOCALAPPDATA%\vcpkg".to_string(),
                    env_var_name: Some("VCPKG_DEFAULT_BINARY_CACHE".to_string()),
                    safety: RelocationSafety::RelocatableWithRemap,
                    description: "vcpkg compiled binary & archive cache".to_string(),
                    is_cache: true,
                },
                HeavyDirRecipe {
                    id: "vcpkg_root".to_string(),
                    label: "vcpkg Root".to_string(),
                    path_template: r"C:\vcpkg".to_string(),
                    env_var_name: Some("VCPKG_ROOT".to_string()),
                    safety: RelocationSafety::RelocatableWithRemap,
                    description: "vcpkg ports and installed packages".to_string(),
                    is_cache: false,
                },
                HeavyDirRecipe {
                    id: "msys2_root".to_string(),
                    label: "MSYS2 / MinGW64".to_string(),
                    path_template: r"C:\msys64".to_string(),
                    env_var_name: Some("MINGW_HOME".to_string()),
                    safety: RelocationSafety::RelocatableWithRemap,
                    description: "MSYS2 pacman packages and MinGW compilers".to_string(),
                    is_cache: false,
                },
            ],
            env_var_names: vec![
                "VCPKG_ROOT".to_string(),
                "MINGW_HOME".to_string(),
                "VCPKG_DEFAULT_BINARY_CACHE".to_string(),
                "CMAKE_PREFIX_PATH".to_string(),
            ],
            linked_stack_ids: vec!["visual_studio".to_string(), "vscode".to_string()],
            app_match_keywords: vec![
                "cmake".to_string(),
                "msys2".to_string(),
                "mingw".to_string(),
                "llvm".to_string(),
                "vcpkg".to_string(),
            ],
        },
        DevStackRecipe {
            id: "visual_studio".to_string(),
            name: "Visual Studio IDE & Build Tools".to_string(),
            description: "Microsoft Visual Studio 2022/2019 IDE & BuildTools, Windows Kits, MSI Packages _instances, and local cache"
                .to_string(),
            icon_key: "visual_studio".to_string(),
            executable_probes: vec![
                "devenv".to_string(),
                "vswhere".to_string(),
                "cl".to_string(),
            ],
            version_command: None,
            root_env_vars: vec!["VSINSTALLDIR".to_string(), "VCINSTALLDIR".to_string()],
            candidate_root_paths: vec![
                r"%ProgramFiles%\Microsoft Visual Studio\2022".to_string(),
                r"%ProgramFiles(x86)%\Microsoft Visual Studio\2022".to_string(),
                r"%ProgramFiles(x86)%\Microsoft Visual Studio\2022\BuildTools".to_string(),
                r"%ProgramFiles%\Microsoft Visual Studio\2019".to_string(),
                r"%ProgramFiles(x86)%\Microsoft Visual Studio\2019".to_string(),
            ],
            heavy_dirs: vec![
                HeavyDirRecipe {
                    id: "vs_local_data".to_string(),
                    label: "Visual Studio Local Cache".to_string(),
                    path_template: r"%LOCALAPPDATA%\Microsoft\VisualStudio".to_string(),
                    env_var_name: None,
                    safety: RelocationSafety::Relocatable,
                    description: "Visual Studio extensions metadata and component cache".to_string(),
                    is_cache: true,
                },
                HeavyDirRecipe {
                    id: "vs_roaming_data".to_string(),
                    label: "Visual Studio User Settings".to_string(),
                    path_template: r"%APPDATA%\Microsoft\VisualStudio".to_string(),
                    env_var_name: None,
                    safety: RelocationSafety::Relocatable,
                    description: "Visual Studio user preferences and window layouts".to_string(),
                    is_cache: false,
                },
                HeavyDirRecipe {
                    id: "vs_setup_com".to_string(),
                    label: "Visual Studio Setup COM Runtime".to_string(),
                    path_template: r"C:\ProgramData\Microsoft\VisualStudio\Setup".to_string(),
                    env_var_name: None,
                    safety: RelocationSafety::Pinned,
                    description: "Visual Studio Setup COM DLLs required by vswhere.exe, MSBuild, and Rust MSVC linker discovery".to_string(),
                    is_cache: false,
                },
            ],
            env_var_names: vec![
                "VSINSTALLDIR".to_string(),
                "VCINSTALLDIR".to_string(),
                "WindowsSdkDir".to_string(),
                "VCToolsInstallDir".to_string(),
            ],
            linked_stack_ids: vec!["dotnet".to_string(), "cpp_toolchain".to_string()],
            app_match_keywords: vec![
                "visual studio 2022".to_string(),
                "visual studio 2019".to_string(),
                "visual studio community".to_string(),
                "visual studio professional".to_string(),
                "visual studio enterprise".to_string(),
                "visual studio build tools".to_string(),
                "windows software development kit".to_string(),
            ],
        },
        DevStackRecipe {
            id: "jetbrains".to_string(),
            name: "JetBrains IDEs".to_string(),
            description: "IntelliJ IDEA, PyCharm, WebStorm, Rider, CLion, GoLand, and Toolbox"
                .to_string(),
            icon_key: "jetbrains".to_string(),
            executable_probes: vec![
                "idea64".to_string(),
                "pycharm64".to_string(),
                "webstorm64".to_string(),
                "clion64".to_string(),
                "rider64".to_string(),
                "goland64".to_string(),
            ],
            version_command: None,
            root_env_vars: vec![],
            candidate_root_paths: vec![r"%LOCALAPPDATA%\JetBrains\Toolbox".to_string()],
            heavy_dirs: vec![
                HeavyDirRecipe {
                    id: "jetbrains_config".to_string(),
                    label: "JetBrains IDE Config & Plugins".to_string(),
                    path_template: r"%APPDATA%\JetBrains".to_string(),
                    env_var_name: None,
                    safety: RelocationSafety::Relocatable,
                    description: "JetBrains IDE settings, keymaps, and plugins".to_string(),
                    is_cache: false,
                },
                HeavyDirRecipe {
                    id: "jetbrains_cache".to_string(),
                    label: "JetBrains IDE System Cache".to_string(),
                    path_template: r"%LOCALAPPDATA%\JetBrains".to_string(),
                    env_var_name: None,
                    safety: RelocationSafety::Relocatable,
                    description: "JetBrains IDE indexes, caches, and logs".to_string(),
                    is_cache: true,
                },
            ],
            env_var_names: vec!["JETBRAINS_CLIENT_JDK".to_string()],
            linked_stack_ids: vec![
                "java_jdk".to_string(),
                "python".to_string(),
                "dotnet".to_string(),
                "node_nodered".to_string(),
            ],
            app_match_keywords: vec![
                "jetbrains".to_string(),
                "intellij".to_string(),
                "pycharm".to_string(),
                "webstorm".to_string(),
                "clion".to_string(),
                "rider".to_string(),
                "goland".to_string(),
                "phpstorm".to_string(),
                "datagrip".to_string(),
            ],
        },
        DevStackRecipe {
            id: "git_cli".to_string(),
            name: "Git & GitHub CLI".to_string(),
            description: "Git for Windows, GitHub CLI (gh), .gitconfig, and SSH keys (~/.ssh)"
                .to_string(),
            icon_key: "git_cli".to_string(),
            executable_probes: vec!["git".to_string(), "gh".to_string()],
            version_command: Some(("git".to_string(), vec!["--version".to_string()])),
            root_env_vars: vec![],
            candidate_root_paths: vec![r"%ProgramFiles%\Git".to_string()],
            heavy_dirs: vec![
                HeavyDirRecipe {
                    id: "git_cli_gitconfig".to_string(),
                    label: "Global .gitconfig".to_string(),
                    path_template: r"%USERPROFILE%\.gitconfig".to_string(),
                    env_var_name: Some("GIT_CONFIG_GLOBAL".to_string()),
                    safety: RelocationSafety::Pinned,
                    description: "Global Git configuration and aliases".to_string(),
                    is_cache: false,
                },
                HeavyDirRecipe {
                    id: "gh_cli_config".to_string(),
                    label: "GitHub CLI Config".to_string(),
                    path_template: r"%APPDATA%\GitHub CLI".to_string(),
                    env_var_name: Some("GH_CONFIG_DIR".to_string()),
                    safety: RelocationSafety::Relocatable,
                    description: "GitHub CLI hosts and auth configuration".to_string(),
                    is_cache: false,
                },
                HeavyDirRecipe {
                    id: "git_ssh_keys".to_string(),
                    label: "SSH Keys & Config (~/.ssh)".to_string(),
                    path_template: r"%USERPROFILE%\.ssh".to_string(),
                    env_var_name: None,
                    safety: RelocationSafety::Pinned,
                    description: "SSH keys, config, and known_hosts".to_string(),
                    is_cache: false,
                },
            ],
            env_var_names: vec![
                "GIT_CONFIG_GLOBAL".to_string(),
                "GH_CONFIG_DIR".to_string(),
                "GIT_SSH".to_string(),
            ],
            linked_stack_ids: vec!["dev_dotfiles".to_string()],
            app_match_keywords: vec!["git for windows".to_string(), "github cli".to_string()],
        },
        DevStackRecipe {
            id: "cursor_ide".to_string(),
            name: "Cursor AI IDE".to_string(),
            description: "Cursor editor settings, rules, extensions, and local workspace state"
                .to_string(),
            icon_key: "cursor_ide".to_string(),
            executable_probes: vec!["cursor".to_string()],
            version_command: None,
            root_env_vars: vec![],
            candidate_root_paths: vec![r"%LOCALAPPDATA%\Programs\cursor".to_string()],
            heavy_dirs: vec![
                HeavyDirRecipe {
                    id: "cursor_user_data".to_string(),
                    label: "Cursor Settings & Profiles".to_string(),
                    path_template: r"%APPDATA%\Cursor\User".to_string(),
                    env_var_name: None,
                    safety: RelocationSafety::Relocatable,
                    description: "Cursor settings.json, keybindings, and profiles".to_string(),
                    is_cache: false,
                },
                HeavyDirRecipe {
                    id: "cursor_extensions".to_string(),
                    label: "Cursor Extensions".to_string(),
                    path_template: r"%USERPROFILE%\.cursor\extensions".to_string(),
                    env_var_name: None,
                    safety: RelocationSafety::Relocatable,
                    description: "Installed Cursor extensions".to_string(),
                    is_cache: false,
                },
            ],
            env_var_names: vec![],
            linked_stack_ids: vec![
                "vscode".to_string(),
                "dev_dotfiles".to_string(),
                "cpp_toolchain".to_string(),
                "visual_studio".to_string(),
            ],
            app_match_keywords: vec!["cursor".to_string()],
        },
        DevStackRecipe {
            id: "ruby".to_string(),
            name: "Ruby & Gems".to_string(),
            description: "RubyInstaller runtime, Bundler, and local RubyGems cache".to_string(),
            icon_key: "ruby".to_string(),
            executable_probes: vec!["ruby".to_string(), "gem".to_string(), "bundle".to_string()],
            version_command: Some(("ruby".to_string(), vec!["-v".to_string()])),
            root_env_vars: vec!["RUBY_HOME".to_string(), "GEM_HOME".to_string()],
            candidate_root_paths: vec![
                r"C:\Ruby33-x64".to_string(),
                r"C:\Ruby32-x64".to_string(),
                r"C:\Ruby31-x64".to_string(),
            ],
            heavy_dirs: vec![HeavyDirRecipe {
                id: "ruby_gems".to_string(),
                label: "Ruby Gems (~/.gem)".to_string(),
                path_template: r"%USERPROFILE%\.gem".to_string(),
                env_var_name: Some("GEM_HOME".to_string()),
                safety: RelocationSafety::RelocatableWithRemap,
                description: "Installed user Ruby gems and spec cache".to_string(),
                is_cache: true,
            }],
            env_var_names: vec![
                "GEM_HOME".to_string(),
                "GEM_PATH".to_string(),
                "RUBYOPT".to_string(),
            ],
            linked_stack_ids: vec!["vscode".to_string()],
            app_match_keywords: vec!["ruby".to_string(), "rubyinstaller".to_string()],
        },
        DevStackRecipe {
            id: "databases".to_string(),
            name: "Local DB Tools (Postgres / MySQL / MongoDB / SQLite)".to_string(),
            description: "Local database engines, CLI clients (psql/mysql/mongosh), and pgAdmin profiles"
                .to_string(),
            icon_key: "databases".to_string(),
            executable_probes: vec![
                "psql".to_string(),
                "mysql".to_string(),
                "mongosh".to_string(),
                "sqlite3".to_string(),
            ],
            version_command: Some(("psql".to_string(), vec!["--version".to_string()])),
            root_env_vars: vec!["PGDATA".to_string(), "MYSQL_HOME".to_string()],
            candidate_root_paths: vec![
                r"%ProgramFiles%\PostgreSQL".to_string(),
                r"%ProgramFiles%\MySQL".to_string(),
                r"%ProgramFiles%\MongoDB".to_string(),
            ],
            heavy_dirs: vec![HeavyDirRecipe {
                id: "pgadmin_data".to_string(),
                label: "pgAdmin Config & Servers".to_string(),
                path_template: r"%APPDATA%\pgAdmin".to_string(),
                env_var_name: None,
                safety: RelocationSafety::Relocatable,
                description: "Saved pgAdmin server connections and query history".to_string(),
                is_cache: false,
            }],
            env_var_names: vec![
                "PGDATA".to_string(),
                "MYSQL_HOME".to_string(),
                "MONGO_URI".to_string(),
            ],
            linked_stack_ids: vec![
                "docker".to_string(),
                "php_web".to_string(),
                "dotnet".to_string(),
            ],
            app_match_keywords: vec![
                "postgresql".to_string(),
                "pgadmin".to_string(),
                "mysql".to_string(),
                "mongodb".to_string(),
                "dbeaver".to_string(),
                "sqlite".to_string(),
            ],
        },
        DevStackRecipe {
            id: "gamedev".to_string(),
            name: "Game Dev Engines (Unity / Godot / Unreal)".to_string(),
            description: "Unity Hub, Unity asset/package caches, Godot templates, and Unreal Engine"
                .to_string(),
            icon_key: "gamedev".to_string(),
            executable_probes: vec!["godot".to_string(), "godot4".to_string()],
            version_command: None,
            root_env_vars: vec!["UE_ROOT".to_string()],
            candidate_root_paths: vec![
                r"%ProgramFiles%\Unity Hub".to_string(),
                r"%ProgramFiles%\Epic Games\UE_5.4".to_string(),
                r"%ProgramFiles%\Epic Games\UE_5.3".to_string(),
            ],
            heavy_dirs: vec![
                HeavyDirRecipe {
                    id: "unity_hub_data".to_string(),
                    label: "Unity Hub Config".to_string(),
                    path_template: r"%APPDATA%\UnityHub".to_string(),
                    env_var_name: None,
                    safety: RelocationSafety::Relocatable,
                    description: "Unity Hub editor registry and project history".to_string(),
                    is_cache: false,
                },
                HeavyDirRecipe {
                    id: "unity_cache".to_string(),
                    label: "Unity Asset & Package Cache".to_string(),
                    path_template: r"%LOCALAPPDATA%\Unity\cache".to_string(),
                    env_var_name: None,
                    safety: RelocationSafety::Relocatable,
                    description: "Unity UPM package and asset store cache".to_string(),
                    is_cache: true,
                },
                HeavyDirRecipe {
                    id: "godot_data".to_string(),
                    label: "Godot Settings & Templates".to_string(),
                    path_template: r"%APPDATA%\Godot".to_string(),
                    env_var_name: None,
                    safety: RelocationSafety::Relocatable,
                    description: "Godot editor settings and export templates".to_string(),
                    is_cache: false,
                },
            ],
            env_var_names: vec!["UE_ROOT".to_string()],
            linked_stack_ids: vec![
                "dotnet".to_string(),
                "visual_studio".to_string(),
                "cpp_toolchain".to_string(),
            ],
            app_match_keywords: vec![
                "unity hub".to_string(),
                "unity".to_string(),
                "godot".to_string(),
                "unreal engine".to_string(),
            ],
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
        || lower.contains(r"\.ssh")
        || lower.contains(r"\docker\wsl")
        || lower.contains(r"\microsoft visual studio\")
        || lower.contains(r"\microsoft\visualstudio\packages")
        || lower.contains(r"\windows kits\")
        || lower.contains(r"\postgresql\")
        || lower.contains(r"\mysql\")
        || lower.contains(r"\mongodb\")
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
        || lower.contains(r"\.nuget\packages")
        || lower.contains(r"\.m2\repository")
        || lower.contains(r"\go\pkg\mod")
        || lower.contains(r"\go-build")
        || lower.contains(r"\vcpkg")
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

/// Returns true only if `path` is an existing non-empty file or a directory containing at least one entry.
pub fn dir_has_real_content(path: &Path) -> bool {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return false;
    };
    if meta.is_file() {
        return meta.len() > 0;
    }
    if !meta.is_dir() {
        return false;
    }
    std::fs::read_dir(path)
        .map(|mut rd| rd.next().is_some())
        .unwrap_or(false)
}

fn is_windowsapps_alias_stub(candidate: &Path) -> bool {
    let lower = candidate.to_string_lossy().replace('/', "\\").to_ascii_lowercase();
    if lower.contains(r"\microsoft\windowsapps\") {
        if let Ok(meta) = std::fs::symlink_metadata(candidate) {
            if meta.len() == 0 {
                return true;
            }
        }
        // Python / wt / etc. App Execution Aliases live under WindowsApps; ignore python/python3 stubs there
        if let Some(fname) = candidate.file_name().and_then(|n| n.to_str()) {
            let f_lower = fname.to_ascii_lowercase();
            if f_lower.starts_with("python") || f_lower.starts_with("pip") {
                return true;
            }
        }
    }
    false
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
            if candidate.is_file() && !is_windowsapps_alias_stub(&candidate) {
                return Some(candidate);
            }
        }
    }
    None
}

fn run_exe_direct_with_timeout(program: &Path, args: &[&str], timeout_ms: u64) -> Option<String> {
    let mut cmd = Command::new(program);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let mut child = cmd.spawn().ok()?;
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let out_handle = stdout.map(|mut out| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = out.read_to_end(&mut buf);
            buf
        })
    });
    let err_handle = stderr.map(|mut err| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = err.read_to_end(&mut buf);
            buf
        })
    });

    let start = Instant::now();
    let timeout = Duration::from_millis(timeout_ms);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let out_bytes = out_handle.and_then(|h| h.join().ok()).unwrap_or_default();
                let err_bytes = err_handle.and_then(|h| h.join().ok()).unwrap_or_default();
                let primary = if !out_bytes.is_empty() {
                    out_bytes
                } else {
                    err_bytes
                };
                if status.success() || !primary.is_empty() {
                    return Some(String::from_utf8_lossy(&primary).trim().to_string());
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

fn find_vswhere_exe() -> Option<PathBuf> {
    for tmpl in [
        r"%ProgramFiles(x86)%\Microsoft Visual Studio\Installer\vswhere.exe",
        r"%ProgramFiles%\Microsoft Visual Studio\Installer\vswhere.exe",
    ] {
        let expanded = expand_path_template(tmpl);
        if !expanded.contains('%') {
            let p = PathBuf::from(expanded);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    find_executable_in_path("vswhere")
}

fn vs_instances_dir() -> Option<PathBuf> {
    let expanded = expand_path_template(r"%ProgramData%\Microsoft\VisualStudio\Packages\_instances");
    if expanded.contains('%') {
        return None;
    }
    let p = PathBuf::from(expanded);
    if p.is_dir() {
        Some(p)
    } else {
        None
    }
}

pub(crate) fn has_vs_state_json_on_disk() -> bool {
    let Some(dir) = vs_instances_dir() else {
        return false;
    };
    let Ok(entries) = std::fs::read_dir(dir) else {
        return false;
    };
    entries
        .flatten()
        .any(|ent| ent.path().is_dir() && ent.path().join("state.json").is_file())
}

fn extract_vsconfig_components_from_state_json(raw: &str) -> Vec<String> {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(raw) else {
        return Vec::new();
    };
    let mut workloads: Vec<String> = Vec::new();
    let mut components: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    let mut push_pkg = |id: &str, pkg_type: Option<&str>| {
        let clean = id.trim();
        if clean.is_empty() {
            return;
        }
        let is_workload = pkg_type.is_some_and(|t| t.eq_ignore_ascii_case("workload"))
            || clean.starts_with("Microsoft.VisualStudio.Workload.");
        let is_component = pkg_type.is_some_and(|t| t.eq_ignore_ascii_case("component"))
            || clean.starts_with("Microsoft.VisualStudio.Component.")
            || clean.starts_with("Microsoft.Net.Component.")
            || clean.starts_with("Microsoft.NetCore.Component.")
            || clean.starts_with("Component.");

        if is_workload {
            if seen.insert(clean.to_string()) {
                workloads.push(clean.to_string());
            }
        } else if is_component && seen.insert(clean.to_string()) {
            components.push(clean.to_string());
        }
    };

    for array_key in ["packages", "selectedPackages"] {
        if let Some(arr) = val.get(array_key).and_then(|v| v.as_array()) {
            for item in arr {
                if let Some(id_str) = item.as_str() {
                    push_pkg(id_str, None);
                } else if let Some(id_str) = item.get("id").and_then(|v| v.as_str()) {
                    let pkg_type = item.get("type").and_then(|v| v.as_str());
                    push_pkg(id_str, pkg_type);
                }
            }
        }
    }

    workloads.sort();
    components.sort();
    workloads.extend(components);
    workloads.truncate(500);
    workloads
}

fn build_vsconfig_json_from_sources(
    instances_dir: Option<&Path>,
    vswhere_json: Option<&str>,
) -> Option<String> {
    let mut preferred_instance_ids: Vec<String> = Vec::new();
    let mut vswhere_instances: Vec<(Option<String>, Option<String>)> = Vec::new();

    if let Some(raw_vswhere) = vswhere_json {
        if let Ok(serde_json::Value::Array(items)) = serde_json::from_str::<serde_json::Value>(raw_vswhere) {
            for item in items {
                if let Some(inst_id) = item.get("instanceId").and_then(|v| v.as_str()) {
                    let clean_id = inst_id.trim();
                    if !clean_id.is_empty() && !preferred_instance_ids.iter().any(|x| x.eq_ignore_ascii_case(clean_id)) {
                        preferred_instance_ids.push(clean_id.to_string());
                    }
                }
                let inst_path = item
                    .get("installationPath")
                    .and_then(|v| v.as_str())
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty());
                let product_id = item
                    .get("productId")
                    .and_then(|v| v.as_str())
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty());
                if inst_path.is_some() || product_id.is_some() {
                    vswhere_instances.push((inst_path, product_id));
                }
            }
        }
    }

    let mut collected_components: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    if let Some(dir) = instances_dir {
        if dir.is_dir() {
            let mut state_paths: Vec<PathBuf> = Vec::new();
            for id in &preferred_instance_ids {
                let candidate = dir.join(id).join("state.json");
                if candidate.is_file() {
                    state_paths.push(candidate);
                }
            }
            if let Ok(entries) = std::fs::read_dir(dir) {
                let mut rest: Vec<PathBuf> = entries
                    .flatten()
                    .map(|e| e.path().join("state.json"))
                    .filter(|p| p.is_file() && !state_paths.iter().any(|s| s == p))
                    .collect();
                rest.sort();
                state_paths.extend(rest);
            }

            for sp in state_paths {
                if let Ok(content) = std::fs::read_to_string(&sp) {
                    for comp in extract_vsconfig_components_from_state_json(&content) {
                        if seen.insert(comp.clone()) {
                            collected_components.push(comp);
                        }
                    }
                    if !collected_components.is_empty() {
                        break;
                    }
                }
            }
        }
    }

    if collected_components.is_empty() && !vswhere_instances.is_empty() {
        for (inst_path_opt, product_id_opt) in &vswhere_instances {
            if let Some(inst_path_str) = inst_path_opt {
                let p = Path::new(inst_path_str);
                if p.join("Common7").join("IDE").join("devenv.exe").is_file()
                    && seen.insert("Microsoft.VisualStudio.Workload.CoreEditor".to_string())
                {
                    collected_components.push("Microsoft.VisualStudio.Workload.CoreEditor".to_string());
                }
                if dir_has_real_content(&p.join("VC").join("Tools").join("MSVC")) {
                    for id in [
                        "Microsoft.VisualStudio.Workload.NativeDesktop",
                        "Microsoft.VisualStudio.Component.VC.Tools.x86.x64",
                    ] {
                        if seen.insert(id.to_string()) {
                            collected_components.push(id.to_string());
                        }
                    }
                }
                if dir_has_real_content(&p.join("MSBuild"))
                    && seen.insert("Microsoft.VisualStudio.Workload.MSBuildTools".to_string())
                {
                    collected_components.push("Microsoft.VisualStudio.Workload.MSBuildTools".to_string());
                }
            }
            if collected_components.is_empty() {
                if let Some(prod) = product_id_opt {
                    let fallback = if prod.to_ascii_lowercase().contains("buildtools") {
                        "Microsoft.VisualStudio.Workload.MSBuildTools"
                    } else {
                        "Microsoft.VisualStudio.Workload.CoreEditor"
                    };
                    if seen.insert(fallback.to_string()) {
                        collected_components.push(fallback.to_string());
                    }
                }
            }
        }
    }

    if collected_components.is_empty() {
        return None;
    }

    let payload = serde_json::json!({
        "version": "1.0",
        "components": collected_components,
    });
    serde_json::to_string_pretty(&payload).ok()
}

/// Builds a Visual Studio Installer `.vsconfig` JSON manifest from `vswhere.exe`
/// and/or `%ProgramData%\Microsoft\VisualStudio\Packages\_instances\*\state.json`.
/// Fail-safe and zero-panic; returns `None` when no Visual Studio instance/workloads are detected.
pub fn build_vsconfig_json_for_visual_studio() -> Option<String> {
    let vswhere_out = find_vswhere_exe().and_then(|exe| {
        run_exe_direct_with_timeout(&exe, &["-all", "-products", "*", "-format", "json"], 2500)
    });
    let instances = vs_instances_dir();
    build_vsconfig_json_from_sources(instances.as_deref(), vswhere_out.as_deref())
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
    let stderr = child.stderr.take();
    let out_handle = stdout.map(|mut out| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = out.read_to_end(&mut buf);
            buf
        })
    });
    let err_handle = stderr.map(|mut err| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = err.read_to_end(&mut buf);
            buf
        })
    });

    let start = Instant::now();
    let timeout = Duration::from_millis(timeout_ms);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let out_bytes = out_handle.and_then(|h| h.join().ok()).unwrap_or_default();
                let err_bytes = err_handle.and_then(|h| h.join().ok()).unwrap_or_default();
                let primary = if !out_bytes.is_empty() {
                    out_bytes
                } else {
                    err_bytes
                };
                if status.success() || !primary.is_empty() {
                    return Some(String::from_utf8_lossy(&primary).trim().to_string());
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

fn is_flutter_sdk_root(path: &Path) -> bool {
    path.join("bin").join("flutter.bat").is_file()
        || path.join("bin").join("flutter").is_file()
        || path.join("flutter.bat").is_file()
}

fn find_fvm_flutter_sdk(fvm_root: &Path) -> Option<PathBuf> {
    let versions = fvm_root.join("versions");
    if let Ok(rd) = std::fs::read_dir(&versions) {
        for entry in rd.flatten() {
            let p = entry.path();
            if p.is_dir() && is_flutter_sdk_root(&p) {
                return Some(p);
            }
        }
    }
    let default_link = fvm_root.join("default");
    if default_link.is_dir() && is_flutter_sdk_root(&default_link) {
        return Some(default_link);
    }
    None
}

fn is_android_sdk_root(path: &Path) -> bool {
    dir_has_real_content(&path.join("platforms"))
        || dir_has_real_content(&path.join("build-tools"))
        || dir_has_real_content(&path.join("platform-tools"))
        || path.join("platform-tools").join("adb.exe").is_file()
}

fn any_subdir_matches<F: Fn(&Path) -> bool>(parent: &Path, predicate: F) -> bool {
    std::fs::read_dir(parent)
        .map(|rd| {
            rd.flatten().any(|e| {
                let p = e.path();
                p.is_dir() && predicate(&p)
            })
        })
        .unwrap_or(false)
}

fn is_valid_candidate_root(recipe_id: &str, path: &Path) -> bool {
    if !dir_has_real_content(path) {
        return false;
    }
    match recipe_id {
        "flutter" => is_flutter_sdk_root(path) || find_fvm_flutter_sdk(path).is_some(),
        "android_sdk" => is_android_sdk_root(path),
        "android_studio" => {
            path.join("bin").join("studio64.exe").is_file()
                || path.join("bin").join("studio.exe").is_file()
        }
        "node_nodered" => {
            path.join("node.exe").is_file()
                || path.join("npm.cmd").is_file()
                || path.join("bin").join("node.exe").is_file()
        }
        "python" => {
            path.join("python.exe").is_file()
                || path.join("py.exe").is_file()
                || path.join("Scripts").join("pip.exe").is_file()
                || any_subdir_matches(path, |p| p.join("python.exe").is_file())
        }
        "rust_cargo" => {
            path.join("bin").join("rustc.exe").is_file()
                || path.join("bin").join("cargo.exe").is_file()
                || path.join("bin").join("rustup.exe").is_file()
                || path.join("rustc.exe").is_file()
                || path.join("cargo.exe").is_file()
                || dir_has_real_content(&path.join("toolchains"))
        }
        "dotnet" => {
            path.join("dotnet.exe").is_file() || dir_has_real_content(&path.join("sdk"))
        }
        "golang" => {
            path.join("bin").join("go.exe").is_file() || path.join("go.exe").is_file()
        }
        "php_web" => {
            let has_php = |p: &Path| {
                p.join("php.exe").is_file()
                    || p.join("composer.phar").is_file()
                    || p.join("composer.bat").is_file()
            };
            has_php(path) || any_subdir_matches(path, has_php)
        }
        "ruby" => {
            let has_ruby = |p: &Path| p.join("bin").join("ruby.exe").is_file();
            has_ruby(path) || any_subdir_matches(path, has_ruby)
        }
        "vscode" => {
            path.join("Code.exe").is_file() || path.join("bin").join("code.cmd").is_file()
        }
        "cursor_ide" => {
            path.join("Cursor.exe").is_file() || path.join("bin").join("cursor.cmd").is_file()
        }
        "docker" => {
            path.join("Docker Desktop.exe").is_file()
                || path.join("resources").join("bin").join("docker.exe").is_file()
        }
        "git_cli" => {
            path.join("cmd").join("git.exe").is_file()
                || path.join("bin").join("git.exe").is_file()
                || path.join("gh.exe").is_file()
                || path.join("bin").join("gh.exe").is_file()
        }
        "cpp_toolchain" => {
            path.join("vcpkg.exe").is_file()
                || path.join("msys2.exe").is_file()
                || path.join("usr").join("bin").join("bash.exe").is_file()
                || path.join("bin").join("cmake.exe").is_file()
                || path.join("bin").join("clang.exe").is_file()
                || path.join("bin").join("gcc.exe").is_file()
                || path.join("mingw64").join("bin").join("gcc.exe").is_file()
        }
        "gamedev" => {
            let has_engine = |p: &Path| {
                p.join("Unity Hub.exe").is_file()
                    || p.join("Unity.exe").is_file()
                    || p.join("Editor").join("Unity.exe").is_file()
                    || p.join("godot.exe").is_file()
                    || p.join("godot4.exe").is_file()
            };
            has_engine(path) || any_subdir_matches(path, has_engine)
        }
        "java_jdk" => {
            // `C:\Program Files\Microsoft` always exists; only count if it actually holds a `jdk*` dir with `bin/java.exe`
            let lower = path.to_string_lossy().to_ascii_lowercase();
            if lower.ends_with(r"\microsoft") {
                return std::fs::read_dir(path)
                    .map(|rd| {
                        rd.flatten().any(|e| {
                            let p = e.path();
                            let name = e.file_name().to_string_lossy().to_ascii_lowercase();
                            p.is_dir() && name.starts_with("jdk") && p.join("bin").join("java.exe").is_file()
                        })
                    })
                    .unwrap_or(false);
            }
            path.join("bin").join("java.exe").is_file()
                || any_subdir_matches(path, |p| p.join("bin").join("java.exe").is_file())
        }
        "visual_studio" => {
            let has_vs = |p: &Path| {
                p.join("Common7").join("IDE").join("devenv.exe").is_file()
                    || dir_has_real_content(&p.join("VC").join("Tools").join("MSVC"))
                    || p.join("MSBuild")
                        .join("Current")
                        .join("Bin")
                        .join("MSBuild.exe")
                        .is_file()
            };
            has_vs(path) || any_subdir_matches(path, has_vs)
        }
        "jetbrains" => {
            // Toolbox dir must contain real apps/bin, not just an empty folder
            dir_has_real_content(&path.join("apps")) || dir_has_real_content(&path.join("bin"))
        }
        "databases" => {
            let has_db = |p: &Path| {
                p.join("bin").join("postgres.exe").is_file()
                    || p.join("bin").join("mysqld.exe").is_file()
                    || p.join("bin").join("mongod.exe").is_file()
                    || p.join("bin").join("psql.exe").is_file()
                    || p.join("PG_VERSION").is_file()
            };
            has_db(path) || any_subdir_matches(path, has_db)
        }
        _ => true,
    }
}

fn partial_detection_note(recipe_id: &str) -> String {
    match recipe_id {
        "flutter" => "Found leftover cache/config files only; Flutter SDK (bin\\flutter.bat) is missing.".to_string(),
        "android_sdk" => "Found leftover ~/.android or cache files only; Android SDK (platforms/build-tools/platform-tools) is missing.".to_string(),
        "android_studio" => "Found leftover cache/config files only; Android Studio executable is missing.".to_string(),
        "python" => "Found leftover pip/cache files only; Python executable (python.exe) is missing.".to_string(),
        "node_nodered" => "Found leftover npm/pnpm/Node-RED cache files only; Node.js executable (node.exe) is missing.".to_string(),
        "rust_cargo" => "Found leftover .cargo/.rustup files only; Rust toolchain (rustc.exe/cargo.exe) is missing.".to_string(),
        "dotnet" => "Found leftover NuGet/tool cache files only; .NET SDK (dotnet.exe) is missing.".to_string(),
        "java_jdk" => "Found leftover .m2/.gradle cache files only; JDK (bin\\java.exe) is missing.".to_string(),
        "golang" => "Found leftover Go module/build cache only; Go compiler (go.exe) is missing.".to_string(),
        "php_web" => "Found leftover Composer cache/config only; PHP executable (php.exe) is missing.".to_string(),
        "ruby" => "Found leftover Ruby gem files only; Ruby executable (ruby.exe) is missing.".to_string(),
        "docker" => "Found leftover ~/.docker config or data only; Docker Desktop executable is missing.".to_string(),
        "cpp_toolchain" => "Found leftover C/C++ cache files only; compiler/MSYS2/vcpkg executable is missing.".to_string(),
        "visual_studio" => "Found leftover Visual Studio cache/config only; IDE/BuildTools instance is missing.".to_string(),
        "jetbrains" => "Found leftover JetBrains cache/config only; IDE installation is missing.".to_string(),
        "vscode" => "Found leftover VS Code settings/extensions only; VS Code executable (Code.exe) is missing.".to_string(),
        "cursor_ide" => "Found leftover Cursor settings/extensions only; Cursor executable is missing.".to_string(),
        "git_cli" => "Found leftover Git/SSH config files only; Git/GitHub CLI executable is missing.".to_string(),
        "databases" => "Found leftover client/pgAdmin config only; local database server is missing.".to_string(),
        "gamedev" => "Found leftover engine cache/project settings only; Unity/Godot executable is missing.".to_string(),
        _ => "Found leftover cache/config files only; main executable or SDK root is missing.".to_string(),
    }
}

fn finalize_detection_state(stack: &mut DevStack) {
    if stack.detected {
        stack.detection_status = "detected".to_string();
        stack.detection_note = None;
    } else if stack.heavy_dirs.iter().any(|hd| hd.size_bytes > 0) {
        stack.detection_status = "partial".to_string();
        if stack.detection_note.is_none() {
            stack.detection_note = Some(partial_detection_note(&stack.recipe_id));
        }
    } else {
        stack.detection_status = "not_detected".to_string();
        stack.detection_note = None;
    }
}

fn probe_single_recipe(recipe: &DevStackRecipe, all_env_vars: &[EnvVarEntry]) -> DevStack {
    // 1. Resolve root_path from env vars, candidate paths, or PATH executable
    let mut root_path: Option<String> = None;
    for env_name in &recipe.root_env_vars {
        if let Ok(val) = std::env::var(env_name) {
            let trimmed = val.trim().to_string();
            if !trimmed.is_empty() && is_valid_candidate_root(&recipe.id, Path::new(&trimmed)) {
                root_path = Some(trimmed);
                break;
            }
        }
    }

    if root_path.is_none() {
        for tmpl in &recipe.candidate_root_paths {
            let expanded = expand_path_template(tmpl);
            if !expanded.is_empty() && !expanded.contains('%') {
                let p = Path::new(&expanded);
                if is_valid_candidate_root(&recipe.id, p) {
                    root_path = Some(expanded);
                    break;
                }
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

    let root_found = root_path.is_some();

    // 2. Resolve heavy dirs & sizes (requiring real non-empty content for detection)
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
        let has_content = !resolved_path.contains('%') && dir_has_real_content(p);
        if has_content {
            any_heavy_exists = true;
        }
        let size_bytes = if has_content {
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
            confidence: Some(ConfidenceLevel::Confirmed),
            reason: Some(format!("Built-in dev stack recipe ({})", recipe.id)),
        });
    }

    // Strict detection: leftover cache/config folders NEVER mark a stack `detected = true`
    // (only `dev_dotfiles` is defined by its dotfiles existing). Refined further in `resolve_dynamic_stack_dirs`.
    let detected = if recipe.id == "dev_dotfiles" {
        any_heavy_exists
    } else {
        exe_found || root_found
    };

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

    // 4. Match ENV vars (for PATH, keep only segments belonging to `root_path`)
    let matched_env_vars: Vec<EnvVarEntry> = all_env_vars
        .iter()
        .filter_map(|ev| {
            if recipe
                .env_var_names
                .iter()
                .any(|n| n.eq_ignore_ascii_case(&ev.name))
            {
                return Some(ev.clone());
            }
            if ev.name.eq_ignore_ascii_case("PATH") {
                if let Some(ref rp) = root_path {
                    let scoped = super::registry::filter_matching_path_segments(&ev.value, rp);
                    if !scoped.is_empty() {
                        let mut cloned = ev.clone();
                        cloned.value = scoped;
                        return Some(cloned);
                    }
                }
            }
            None
        })
        .collect();

    let mut stack = DevStack {
        id: recipe.id.clone(),
        recipe_id: recipe.id.clone(),
        name: recipe.name.clone(),
        description: recipe.description.clone(),
        detected,
        detection_status: "not_detected".to_string(),
        detection_note: None,
        version,
        root_path,
        heavy_dirs,
        env_vars: matched_env_vars,
        linked_stack_ids: recipe.linked_stack_ids.clone(),
        icon_key: recipe.icon_key.clone(),
        is_custom: false,
        portability: None,
    };

    resolve_dynamic_stack_dirs(&mut stack, exe_found, root_found);
    finalize_detection_state(&mut stack);
    stack.portability = Some(assess_stack_portability(
        &stack.recipe_id,
        stack.root_path.as_deref(),
        &stack.heavy_dirs,
        stack.is_custom,
    ));
    stack
}

/// Narrow shared vendor parent directories (`%APPDATA%\Google`, `%APPDATA%\JetBrains`,
/// `%LOCALAPPDATA%\Microsoft\VisualStudio`, `PGDATA`) to concrete app-specific subdirectories
/// so unrelated apps (e.g. Chrome under `Google`) or empty leftover folders NEVER trigger false positives.
fn resolve_dynamic_stack_dirs(stack: &mut DevStack, exe_found: bool, root_found: bool) {
    match stack.recipe_id.as_str() {
        "flutter" => {
            let mut fvm_sdk_root: Option<PathBuf> = None;
            if let Some(fvm_hd) = stack.heavy_dirs.iter().find(|h| h.id == "flutter_fvm_cache") {
                if fvm_hd.size_bytes > 0 {
                    fvm_sdk_root = find_fvm_flutter_sdk(Path::new(&fvm_hd.path));
                }
            }
            let has_real_flutter = exe_found
                || stack
                    .root_path
                    .as_deref()
                    .is_some_and(|rp| is_flutter_sdk_root(Path::new(rp)))
                || fvm_sdk_root.is_some();
            if stack.root_path.is_none() {
                if let Some(sdk) = fvm_sdk_root {
                    stack.root_path = Some(sdk.to_string_lossy().to_string());
                }
            }
            stack.detected = has_real_flutter;
        }
        "android_sdk" => {
            let has_real_sdk = exe_found
                || stack
                    .root_path
                    .as_deref()
                    .is_some_and(|rp| is_android_sdk_root(Path::new(rp)))
                || stack
                    .heavy_dirs
                    .iter()
                    .any(|h| h.id == "android_sdk_dir" && is_android_sdk_root(Path::new(&h.path)));
            stack.detected = has_real_sdk;
        }
        "android_studio" => {
            let mut refined: Vec<HeavyDirInfo> = Vec::new();
            let mut found_studio_dir = false;
            for hd in &stack.heavy_dirs {
                if hd.id == "android_studio_config" || hd.id == "android_studio_cache" {
                    let parent = Path::new(&hd.path);
                    if parent.is_dir() {
                        if let Ok(entries) = std::fs::read_dir(parent) {
                            for entry in entries.flatten() {
                                let p = entry.path();
                                let fname = entry.file_name().to_string_lossy().to_string();
                                if p.is_dir()
                                    && fname.to_ascii_lowercase().starts_with("androidstudio")
                                    && dir_has_real_content(&p)
                                {
                                    refined.push(HeavyDirInfo {
                                        id: format!("{}_{}", hd.id, fname.to_ascii_lowercase()),
                                        label: format!("{} ({})", hd.label, fname),
                                        path: p.to_string_lossy().to_string(),
                                        size_bytes: super::footprint::dir_size_safe(&p),
                                        safety: hd.safety,
                                        env_var_name: hd.env_var_name.clone(),
                                        description: hd.description.clone(),
                                        confidence: Some(ConfidenceLevel::Confirmed),
                                        reason: Some("Android Studio versioned directory".to_string()),
                                    });
                                    found_studio_dir = true;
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
            stack.detected = exe_found || root_found || found_studio_dir;
        }
        "jetbrains" => {
            let mut refined: Vec<HeavyDirInfo> = Vec::new();
            let mut found_ide_dir = false;
            for hd in &stack.heavy_dirs {
                let parent = Path::new(&hd.path);
                if parent.is_dir() {
                    if let Ok(entries) = std::fs::read_dir(parent) {
                        for entry in entries.flatten() {
                            let p = entry.path();
                            let fname = entry.file_name().to_string_lossy().to_string();
                            let lower = fname.to_ascii_lowercase();
                            if !p.is_dir() || !dir_has_real_content(&p) {
                                continue;
                            }
                            if lower == "toolbox"
                                && !dir_has_real_content(&p.join("apps"))
                                && !dir_has_real_content(&p.join("bin"))
                            {
                                continue;
                            }
                            refined.push(HeavyDirInfo {
                                id: format!("{}_{}", hd.id, lower),
                                label: format!("{} ({})", hd.label, fname),
                                path: p.to_string_lossy().to_string(),
                                size_bytes: super::footprint::dir_size_safe(&p),
                                safety: hd.safety,
                                env_var_name: hd.env_var_name.clone(),
                                description: hd.description.clone(),
                                confidence: Some(ConfidenceLevel::Confirmed),
                                reason: Some("JetBrains IDE directory".to_string()),
                            });
                            found_ide_dir = true;
                        }
                    }
                }
            }
            if !refined.is_empty() {
                stack.heavy_dirs = refined;
            }
            stack.detected = exe_found || root_found || found_ide_dir;
        }
        "java_jdk" => {
            // `.gradle` & `.m2` caches alone do not prove a JDK is installed; require `java`/`javac`/`mvn` CLI or valid `root_path`.
            stack.detected = exe_found || root_found;
        }
        "visual_studio" => {
            let mut has_real_vs_instance = false;
            for hd in &stack.heavy_dirs {
                let p = Path::new(&hd.path);
                if p.is_dir() {
                    if let Ok(entries) = std::fs::read_dir(p) {
                        if entries.flatten().any(|e| {
                            let ep = e.path();
                            let name = e.file_name().to_string_lossy().to_ascii_lowercase();
                            ep.is_dir()
                                && (name.starts_with("17.") || name.starts_with("16.") || name.starts_with("15."))
                                && dir_has_real_content(&ep)
                        }) {
                            has_real_vs_instance = true;
                        }
                    }
                }
            }

            // Include critical system-bound VS dependencies if present on disk, explicitly marked Pinned.
            let extra_vs_dirs: [(&str, &str, &str, &str); 4] = [
                (
                    "vs_packages_instances",
                    "VS MSI Instance State (ProgramData)",
                    r"%ProgramData%\Microsoft\VisualStudio\Packages\_instances",
                    "Required by vswhere, MSBuild, and Visual Studio Installer (do not move freely)",
                ),
                (
                    "vs_shared_components",
                    "Visual Studio Shared Components",
                    r"%ProgramFiles(x86)%\Microsoft Visual Studio\Shared",
                    "Shared SDKs and NuGet fallback packages managed by VS Installer",
                ),
                (
                    "vs_installer_meta",
                    "Visual Studio Installer & vswhere",
                    r"%ProgramFiles(x86)%\Microsoft Visual Studio\Installer",
                    "Contains vswhere.exe and workload manifests",
                ),
                (
                    "vs_windows_kits_10",
                    "Windows SDK / Kits 10",
                    r"%ProgramFiles(x86)%\Windows Kits\10",
                    "Core C/C++ CRT & Windows headers/libs (ucrt.lib, kernel32.lib) required by link.exe",
                ),
            ];
            for (id, label, tmpl, desc) in extra_vs_dirs {
                let expanded = expand_path_template(tmpl);
                let p = Path::new(&expanded);
                if !expanded.contains('%') && dir_has_real_content(p) {
                    if id == "vs_packages_instances" {
                        has_real_vs_instance = true;
                    }
                    if !stack
                        .heavy_dirs
                        .iter()
                        .any(|d| d.path.eq_ignore_ascii_case(&expanded))
                    {
                        let size_bytes = super::footprint::dir_size_safe(p);
                        stack.heavy_dirs.push(HeavyDirInfo {
                            id: id.to_string(),
                            label: label.to_string(),
                            path: expanded,
                            size_bytes,
                            safety: RelocationSafety::Pinned,
                            env_var_name: None,
                            description: Some(desc.to_string()),
                            confidence: Some(ConfidenceLevel::Confirmed),
                            reason: Some(
                                "Visual Studio system/MSI dependency (pinned for toolchain stability)"
                                    .to_string(),
                            ),
                        });
                    }
                }
            }

            stack.detected = exe_found || root_found || has_real_vs_instance;
        }
        "databases" => {
            if let Ok(pgdata) = std::env::var("PGDATA") {
                let trimmed = pgdata.trim();
                let p = Path::new(trimmed);
                if !trimmed.is_empty() && dir_has_real_content(p) {
                    stack.heavy_dirs.push(HeavyDirInfo {
                        id: "pg_data_dir".to_string(),
                        label: "PostgreSQL Data (PGDATA)".to_string(),
                        path: trimmed.to_string(),
                        size_bytes: super::footprint::dir_size_safe(p),
                        safety: RelocationSafety::RelocatableWithRemap,
                        env_var_name: Some("PGDATA".to_string()),
                        description: Some("PostgreSQL database cluster directory".to_string()),
                        confidence: Some(ConfidenceLevel::Confirmed),
                        reason: Some("PGDATA environment variable".to_string()),
                    });
                    stack.detected = true;
                }
            }
        }
        _ => {}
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
                confidence: hd.confidence.or(Some(ConfidenceLevel::Confirmed)),
                reason: hd
                    .reason
                    .clone()
                    .or_else(|| Some("Custom dev stack configuration".to_string())),
            }
        })
        .collect();

    let matched_env_vars: Vec<EnvVarEntry> = all_env_vars
        .iter()
        .filter_map(|ev| {
            if custom
                .env_var_names
                .iter()
                .any(|n| n.eq_ignore_ascii_case(&ev.name))
            {
                return Some(ev.clone());
            }
            if ev.name.eq_ignore_ascii_case("PATH") && !expanded_root.is_empty() {
                let scoped =
                    super::registry::filter_matching_path_segments(&ev.value, &expanded_root);
                if !scoped.is_empty() {
                    let mut cloned = ev.clone();
                    cloned.value = scoped;
                    return Some(cloned);
                }
            }
            None
        })
        .collect();

    let mut stack = DevStack {
        id: custom.id.clone(),
        recipe_id: custom.id.clone(),
        name: custom.name.clone(),
        description: custom.description.clone(),
        detected: root_exists || any_heavy_exists,
        detection_status: if root_exists {
            "detected".to_string()
        } else if any_heavy_exists {
            "partial".to_string()
        } else {
            "not_detected".to_string()
        },
        detection_note: if !root_exists && any_heavy_exists {
            Some("Configured root path is missing; only secondary directories exist.".to_string())
        } else {
            None
        },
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
        portability: None,
    };
    stack.portability = Some(assess_stack_portability(
        &stack.recipe_id,
        stack.root_path.as_deref(),
        &stack.heavy_dirs,
        true,
    ));
    stack
}

/// Evaluates real-world relocation and cross-PC portability guarantees for a DevStack.
/// Prevents false confidence on MSI/Service/WSL-bound toolchains (e.g. Visual Studio, Docker,
/// local DB servers) while documenting clear ENV/Junction guarantees for portable SDKs.
pub fn assess_stack_portability(
    recipe_id: &str,
    root_path: Option<&str>,
    heavy_dirs: &[HeavyDirInfo],
    is_custom: bool,
) -> PortabilityAssessment {
    let mut warnings: Vec<PortabilityWarning> = Vec::new();
    let mut requires_admin = false;
    let mut has_services = false;
    let mut has_com = false;
    let mut is_msi_bound = false;
    let mut has_dpapi = false;

    let root_lower = root_path
        .map(|s| s.replace('/', "\\").to_ascii_lowercase())
        .unwrap_or_default();
    if root_lower.contains(r"\program files\") || root_lower.contains(r"\program files (x86)\") {
        requires_admin = true;
    }

    match recipe_id {
        "visual_studio" => {
            is_msi_bound = true;
            has_com = true;
            requires_admin = true;
            warnings.push(PortabilityWarning {
                code: "vs_msi_instance_bound".to_string(),
                severity: "danger".to_string(),
                message: "Visual Studio IDE/BuildTools and Windows Kits rely on MSI records, ProgramData\\_instances\\state.json, COM/SxS, and HKLM keys. Raw cloning across machines or arbitrary paths can break link.exe/MSBuild; use identical-path NTFS Junction (Admin) for disk moves, or Visual Studio Installer (.vsconfig) on a new PC.".to_string(),
            });
            let vs_detected = root_path.is_some_and(|p| !p.trim().is_empty())
                || heavy_dirs.iter().any(|h| h.size_bytes > 0)
                || has_vs_state_json_on_disk();
            if vs_detected {
                warnings.push(PortabilityWarning {
                    code: "vsconfig_available".to_string(),
                    severity: "info".to_string(),
                    message: "Visual Studio workloads can be exported as a portable .vsconfig manifest (via vswhere/state.json) and imported cleanly with Visual Studio Installer on a target PC.".to_string(),
                });
            }
            return PortabilityAssessment {
                warnings,
                requires_admin,
                has_dpapi,
                has_services,
                has_com,
                is_uwp: false,
                has_drivers: false,
                is_msi_bound,
                portability_tier: "system_bound".to_string(),
                verdict: Some(PortabilityVerdict {
                    success_confidence: SuccessConfidence::Medium,
                    success_range_label: "75–90%".to_string(),
                    recommendation: PortabilityRecommendation::RecommendedWithNotes,
                    will_work_items: vec![
                        "Visual Studio Setup COM DLLs (x64/x86) are packaged and re-registered automatically".to_string(),
                        "KitsRoot10 & Microsoft SDKs\\Windows\\v10.0 dual-registry (64/32-bit) contracts restore offline".to_string(),
                        "User settings, layouts, and .vsconfig workload manifest are preserved".to_string(),
                    ],
                    limitations_items: vec![
                        "MSI repair or adding new workloads on a fresh PC still requires Visual Studio Installer with .vsconfig".to_string(),
                        "Requires Administrator privileges to register COM DLLs and HKLM SDK contracts".to_string(),
                    ],
                }),
            };
        }
        "docker" => {
            has_services = true;
            requires_admin = true;
            warnings.push(PortabilityWarning {
                code: "wsl_hyperv_bound".to_string(),
                severity: "high".to_string(),
                message: "Docker Desktop stores containers/images inside WSL2 virtual disks (LocalAppData\\Docker\\wsl\\*.vhdx) and relies on Hyper-V & com.docker.service. Run `wsl --shutdown` before moving via NTFS Junction, or use `wsl --export` for cross-PC migration.".to_string(),
            });
            warnings.push(PortabilityWarning {
                code: "wsl_export_hint".to_string(),
                severity: "info".to_string(),
                message: "WSL2 migration tip: run `wsl --export docker-desktop-data docker-data.tar` on the source PC and `wsl --import docker-desktop-data <TargetDir> docker-data.tar` on the target PC for clean cross-PC transfer.".to_string(),
            });
            return PortabilityAssessment {
                warnings,
                requires_admin,
                has_dpapi,
                has_services,
                has_com,
                is_uwp: false,
                has_drivers: false,
                is_msi_bound,
                portability_tier: "system_bound".to_string(),
                verdict: Some(PortabilityVerdict {
                    success_confidence: SuccessConfidence::Low,
                    success_range_label: "30–50%".to_string(),
                    recommendation: PortabilityRecommendation::NotRecommendedRaw,
                    will_work_items: vec![
                        "Docker CLI configuration files (~/.docker) transfer cleanly".to_string(),
                    ],
                    limitations_items: vec![
                        "Containers, images, and volumes live inside WSL2 ext4.vhdx virtual disks".to_string(),
                        "Recommended: use `wsl --export` / `wsl --import` for reliable cross-PC migration".to_string(),
                        "Requires Hyper-V/WSL2 features and com.docker.service on the target PC".to_string(),
                    ],
                }),
            };
        }
        "databases" => {
            let has_db_server = !root_lower.is_empty()
                || heavy_dirs
                    .iter()
                    .any(|h| h.id == "pg_data_dir" && h.size_bytes > 0);
            if has_db_server {
                has_services = true;
                requires_admin = true;
                warnings.push(PortabilityWarning {
                    code: "db_service_bound".to_string(),
                    severity: "high".to_string(),
                    message: "Local database servers (PostgreSQL/MySQL/MongoDB) run as Windows Services bound to exact binPaths and NTFS service ACLs on PGDATA. Stop the Windows service before NTFS Junction drive moves, or export SQL dumps for cross-PC migration (pgAdmin configs remain portable).".to_string(),
                });
                return PortabilityAssessment {
                    warnings,
                    requires_admin,
                    has_dpapi,
                    has_services,
                    has_com,
                    is_uwp: false,
                    has_drivers: false,
                    is_msi_bound,
                    portability_tier: "system_bound".to_string(),
                    verdict: Some(PortabilityVerdict {
                        success_confidence: SuccessConfidence::Low,
                        success_range_label: "40–60%".to_string(),
                        recommendation: PortabilityRecommendation::NotRecommendedRaw,
                        will_work_items: vec![
                            "pgAdmin client configurations and saved connection lists transfer cleanly".to_string(),
                        ],
                        limitations_items: vec![
                            "Stop the database Windows service before packing to avoid corrupted data files".to_string(),
                            "Recommended: export a logical SQL Dump (pg_dump / mysqldump) for critical databases".to_string(),
                            "Windows Services and NTFS ACLs on data directories require manual verification on a new PC".to_string(),
                        ],
                    }),
                };
            }
        }
        "python" => {
            warnings.push(PortabilityWarning {
                code: "python_venv_hardcoded".to_string(),
                severity: "medium".to_string(),
                message: "Existing project virtual environments (venv) embed Python's path in pyvenv.cfg and Scripts\\*.exe. CloneBox rewrites pyvenv.cfg and patches Scripts\\*.exe launchers automatically, and captures a pip freeze snapshot as backup.".to_string(),
            });
            return PortabilityAssessment {
                warnings,
                requires_admin,
                has_dpapi,
                has_services,
                has_com,
                is_uwp: false,
                has_drivers: false,
                is_msi_bound,
                portability_tier: "relocatable_remap".to_string(),
                verdict: Some(PortabilityVerdict {
                    success_confidence: SuccessConfidence::High,
                    success_range_label: "85–95%".to_string(),
                    recommendation: PortabilityRecommendation::RecommendedWithNotes,
                    will_work_items: vec![
                        "Python runtime, PATH entries, pip/uv caches, and pip freeze snapshot restore cleanly".to_string(),
                        "pyvenv.cfg (home/executable/command) and Scripts\\*.exe shebang launchers are patched automatically".to_string(),
                    ],
                    limitations_items: vec![
                        "If a complex binary launcher cannot be patched, recreate the venv or run `pip install --force-reinstall`".to_string(),
                    ],
                }),
            };
        }
        "rust_cargo" => {
            warnings.push(PortabilityWarning {
                code: "msvc_linker_dependency".to_string(),
                severity: "info".to_string(),
                message: "Rust & Cargo toolchains relocate cleanly via CARGO_HOME/RUSTUP_HOME remapping. Note: Windows MSVC targets (x86_64-pc-windows-msvc) still require Visual C++ Build Tools + Windows SDK (link.exe) on the target PC.".to_string(),
            });
            let vs_present = has_vs_state_json_on_disk()
                || Path::new(r"C:\ProgramData\Microsoft\VisualStudio\Setup\x64\Microsoft.VisualStudio.Setup.Configuration.Native.dll").is_file();
            let limitations_items = if vs_present {
                vec![
                    "MSVC target linking depends on Visual Studio Build Tools & Windows SDK (detected locally)".to_string(),
                    "Offline rustc compile+link smoke test runs automatically after restore".to_string(),
                ]
            } else {
                vec![
                    "Windows MSVC targets require Visual C++ Build Tools + Windows SDK (link.exe) on the target PC".to_string(),
                    "Install VS Build Tools or package the Visual Studio stack alongside Rust for offline linking".to_string(),
                ]
            };
            return PortabilityAssessment {
                warnings,
                requires_admin,
                has_dpapi,
                has_services,
                has_com,
                is_uwp: false,
                has_drivers: false,
                is_msi_bound,
                portability_tier: "relocatable_remap".to_string(),
                verdict: Some(PortabilityVerdict {
                    success_confidence: SuccessConfidence::High,
                    success_range_label: "90–98%".to_string(),
                    recommendation: PortabilityRecommendation::RecommendedWithNotes,
                    will_work_items: vec![
                        "RUSTUP_HOME toolchains, CARGO_HOME crates/binaries, and PATH entries remap automatically".to_string(),
                        "Windows Kits dual-registry and VS Setup COM contracts restore when VS is included".to_string(),
                    ],
                    limitations_items,
                }),
            };
        }
        "git_cli" | "dev_dotfiles" => {
            has_dpapi = heavy_dirs
                .iter()
                .any(|h| h.path.to_ascii_lowercase().contains(".ssh"));
            warnings.push(PortabilityWarning {
                code: "ssh_device_trust".to_string(),
                severity: "low".to_string(),
                message: "Git credentials/SSH keys/keystore remain under %USERPROFILE% as pinned files for consistent repository signing and auth.".to_string(),
            });
            let verdict = if recipe_id == "git_cli" {
                PortabilityVerdict {
                    success_confidence: SuccessConfidence::High,
                    success_range_label: "95–100%".to_string(),
                    recommendation: PortabilityRecommendation::Recommended,
                    will_work_items: vec![
                        "Git config (.gitconfig), SSH keys, and GitHub CLI config restore cleanly".to_string(),
                    ],
                    limitations_items: vec![
                        "Git Credential Manager tokens stored in Windows Credential Manager require re-login on a new PC".to_string(),
                    ],
                }
            } else {
                PortabilityVerdict {
                    success_confidence: SuccessConfidence::High,
                    success_range_label: "95–100%".to_string(),
                    recommendation: PortabilityRecommendation::Recommended,
                    will_work_items: vec![
                        "Shell profiles, Windows Terminal settings, .gitconfig, .npmrc, and Android keystore restore cleanly".to_string(),
                    ],
                    limitations_items: vec![
                        "Protect exported archive with encryption since it includes signing keys and SSH configs".to_string(),
                    ],
                }
            };
            return PortabilityAssessment {
                warnings,
                requires_admin,
                has_dpapi,
                has_services,
                has_com,
                is_uwp: false,
                has_drivers: false,
                is_msi_bound,
                portability_tier: "portable".to_string(),
                verdict: Some(verdict),
            };
        }
        "vscode" | "cursor_ide" | "jetbrains" => {
            let (will_work, limitations) = match recipe_id {
                "jetbrains" => (
                    vec![
                        "IDE settings, plugins, keymaps, and project configs restore cleanly".to_string(),
                        "JetBrains caches separate safely from configuration data".to_string(),
                    ],
                    vec![
                        "JetBrains account licenses and cloud sync tokens require re-login on a new PC (DPAPI)".to_string(),
                    ],
                ),
                _ => (
                    vec![
                        "Settings, keybindings, snippets, and installed extensions transfer 100%".to_string(),
                        "extensions.json paths and file:/// URIs are rewritten automatically".to_string(),
                    ],
                    vec![
                        "Cloud logins (GitHub, Copilot, Settings Sync) require re-login on a new PC due to Windows DPAPI".to_string(),
                    ],
                ),
            };
            return PortabilityAssessment {
                warnings,
                requires_admin,
                has_dpapi,
                has_services,
                has_com,
                is_uwp: false,
                has_drivers: false,
                is_msi_bound,
                portability_tier: "portable".to_string(),
                verdict: Some(PortabilityVerdict {
                    success_confidence: SuccessConfidence::High,
                    success_range_label: "90–98%".to_string(),
                    recommendation: PortabilityRecommendation::RecommendedWithNotes,
                    will_work_items: will_work,
                    limitations_items: limitations,
                }),
            };
        }
        _ => {}
    }

    let has_remap = is_custom
        || heavy_dirs
            .iter()
            .any(|h| h.safety == RelocationSafety::RelocatableWithRemap);
    let tier = if has_remap {
        warnings.push(PortabilityWarning {
            code: "env_path_remap".to_string(),
            severity: "info".to_string(),
            message: "Portable with CloneBox auto-remapping: SDK ENV variables, PATH entries, config tokens, and optional NTFS Junctions update automatically.".to_string(),
        });
        "relocatable_remap"
    } else {
        "portable"
    };

    let verdict = build_default_stack_verdict(recipe_id, tier);

    PortabilityAssessment {
        warnings,
        requires_admin,
        has_dpapi,
        has_services,
        has_com,
        is_uwp: false,
        has_drivers: false,
        is_msi_bound,
        portability_tier: tier.to_string(),
        verdict: Some(verdict),
    }
}

fn build_default_stack_verdict(recipe_id: &str, tier: &str) -> PortabilityVerdict {
    match recipe_id {
        "flutter" => PortabilityVerdict {
            success_confidence: SuccessConfidence::High,
            success_range_label: "90–98%".to_string(),
            recommendation: PortabilityRecommendation::Recommended,
            will_work_items: vec![
                "Auto-repairs FLUTTER_ROOT, ANDROID_HOME, JAVA_HOME/JBR, PUB_CACHE, GRADLE_USER_HOME, and PATH".to_string(),
                "Runs git safe.directory, flutter config, local.properties, and .android\\avd\\*.ini rewrites automatically".to_string(),
                "Runs real flutter doctor -v verification after restore".to_string(),
            ],
            limitations_items: vec![
                "Android SDK licenses (flutter doctor --android-licenses) and emulator AEHD/WHPX may need one-time confirmation on a fresh PC".to_string(),
            ],
        },
        "android_sdk" | "android_studio" => PortabilityVerdict {
            success_confidence: SuccessConfidence::High,
            success_range_label: "85–95%".to_string(),
            recommendation: PortabilityRecommendation::RecommendedWithNotes,
            will_work_items: vec![
                "SDK, Pub/Gradle caches, IDE settings, and PATH/ANDROID_HOME variables remap automatically".to_string(),
                "Android emulator AVD descriptors (.android\\avd\\*.ini) and local.properties are rewritten automatically".to_string(),
            ],
            limitations_items: vec![
                "Emulator hardware acceleration (AEHD / Windows Hypervisor Platform) may need enabling on the target PC".to_string(),
            ],
        },
        "databases" => PortabilityVerdict {
            success_confidence: SuccessConfidence::High,
            success_range_label: "95–100%".to_string(),
            recommendation: PortabilityRecommendation::Recommended,
            will_work_items: vec![
                "pgAdmin configuration, server definitions, and preferences restore cleanly".to_string(),
            ],
            limitations_items: vec![
                "Saved database passwords protected by OS keyring may prompt on first connect".to_string(),
            ],
        },
        "dotnet" => PortabilityVerdict {
            success_confidence: SuccessConfidence::High,
            success_range_label: "90–98%".to_string(),
            recommendation: PortabilityRecommendation::RecommendedWithNotes,
            will_work_items: vec![
                ".NET SDK, NuGet caches, global tools, and DOTNET_ROOT/PATH remap automatically".to_string(),
            ],
            limitations_items: vec![
                "Windows Desktop/Visual Studio workload integrations may require .NET installer repair if missing".to_string(),
            ],
        },
        "java_jdk" => PortabilityVerdict {
            success_confidence: SuccessConfidence::High,
            success_range_label: "95–100%".to_string(),
            recommendation: PortabilityRecommendation::Recommended,
            will_work_items: vec![
                "JDK runtime, JAVA_HOME, PATH, Maven (.m2), and Gradle caches restore cleanly".to_string(),
            ],
            limitations_items: vec![],
        },
        "golang" => PortabilityVerdict {
            success_confidence: SuccessConfidence::High,
            success_range_label: "95–100%".to_string(),
            recommendation: PortabilityRecommendation::Recommended,
            will_work_items: vec![
                "Go toolchain, GOPATH/GOMODCACHE, build cache, and PATH remap automatically".to_string(),
            ],
            limitations_items: vec![
                "CGO builds require a matching C compiler (e.g. MinGW/MSYS2) on the target PC".to_string(),
            ],
        },
        "node_nodered" => PortabilityVerdict {
            success_confidence: SuccessConfidence::High,
            success_range_label: "92–98%".to_string(),
            recommendation: PortabilityRecommendation::Recommended,
            will_work_items: vec![
                "Node.js runtime, npm/pnpm caches, global modules, and Node-RED flows restore cleanly".to_string(),
            ],
            limitations_items: vec![
                "Native node-gyp addons compiled for a different CPU/Python version may need `npm rebuild`".to_string(),
            ],
        },
        "php_web" | "php" => PortabilityVerdict {
            success_confidence: SuccessConfidence::High,
            success_range_label: "88–96%".to_string(),
            recommendation: PortabilityRecommendation::RecommendedWithNotes,
            will_work_items: vec![
                "PHP binaries, Composer home/cache, and PATH entries remap automatically".to_string(),
            ],
            limitations_items: vec![
                "Verify absolute `extension_dir` paths inside custom php.ini files if changing drive letters".to_string(),
                "Required VC++ Redistributable runtime must be present on the target PC".to_string(),
            ],
        },
        "cpp_toolchain" => PortabilityVerdict {
            success_confidence: SuccessConfidence::High,
            success_range_label: "85–95%".to_string(),
            recommendation: PortabilityRecommendation::RecommendedWithNotes,
            will_work_items: vec![
                "MSYS2/MinGW, vcpkg root/cache, and CMake/LLVM toolchain files relocate via ENV/PATH remapping".to_string(),
            ],
            limitations_items: vec![
                "MSVC-ABI builds still require Visual Studio Build Tools & Windows SDK on the target PC".to_string(),
            ],
        },
        "ruby" => PortabilityVerdict {
            success_confidence: SuccessConfidence::Medium,
            success_range_label: "80–92%".to_string(),
            recommendation: PortabilityRecommendation::RecommendedWithNotes,
            will_work_items: vec![
                "Ruby runtime, GEM_HOME/Bundler caches, and PATH entries remap automatically".to_string(),
            ],
            limitations_items: vec![
                "Gems with native C extensions may need rebuilding if MSYS2/DevKit paths change".to_string(),
            ],
        },
        "gamedev" => PortabilityVerdict {
            success_confidence: SuccessConfidence::Medium,
            success_range_label: "80–92%".to_string(),
            recommendation: PortabilityRecommendation::RecommendedWithNotes,
            will_work_items: vec![
                "Unity Hub/Godot configs, templates, and engine caches restore cleanly".to_string(),
            ],
            limitations_items: vec![
                "Engine licenses, store logins, and large VC++/.NET prerequisites require verification on a new PC".to_string(),
            ],
        },
        _ => {
            if tier == "relocatable_remap" {
                PortabilityVerdict {
                    success_confidence: SuccessConfidence::High,
                    success_range_label: "85–95%".to_string(),
                    recommendation: PortabilityRecommendation::RecommendedWithNotes,
                    will_work_items: vec![
                        "Files, ENV variables, PATH entries, and tokenized configs remap automatically".to_string(),
                    ],
                    limitations_items: vec![
                        "Review app-specific absolute paths or OS prerequisites after restore".to_string(),
                    ],
                }
            } else {
                PortabilityVerdict {
                    success_confidence: SuccessConfidence::High,
                    success_range_label: "95–100%".to_string(),
                    recommendation: PortabilityRecommendation::Recommended,
                    will_work_items: vec![
                        "Portable files and settings transfer cleanly without machine-bound bindings".to_string(),
                    ],
                    limitations_items: vec![],
                }
            }
        }
    }
}

/// Dynamically links Android Studio with Flutter & Android SDK only when Android Studio is detected
/// on the machine; removes the link otherwise (and likewise strips absent `visual_studio` links)
/// so users aren't prompted for an absent IDE.
pub fn apply_dynamic_android_studio_links(stacks: &mut [DevStack]) {
    let is_fully_detected = |id: &str| {
        stacks
            .iter()
            .any(|s| s.recipe_id == id && s.detected && s.detection_status != "partial")
    };
    let android_studio_detected = is_fully_detected("android_studio");
    let flutter_detected = is_fully_detected("flutter");
    let android_sdk_detected = is_fully_detected("android_sdk");
    let vs_present_and_absent = stacks.iter().any(|s| s.recipe_id == "visual_studio")
        && !is_fully_detected("visual_studio");

    for stack in stacks.iter_mut() {
        if stack.recipe_id == "flutter" || stack.recipe_id == "android_sdk" {
            if android_studio_detected {
                if !stack
                    .linked_stack_ids
                    .iter()
                    .any(|id| id == "android_studio")
                {
                    stack.linked_stack_ids.push("android_studio".to_string());
                }
            } else {
                stack.linked_stack_ids.retain(|id| id != "android_studio");
            }
            if stack.recipe_id == "flutter" && !android_sdk_detected {
                stack.linked_stack_ids.retain(|id| id != "android_sdk");
            }
            if stack.recipe_id == "android_sdk" && !flutter_detected {
                stack.linked_stack_ids.retain(|id| id != "flutter");
            }
        } else if stack.recipe_id == "android_studio" {
            if flutter_detected {
                if !stack.linked_stack_ids.iter().any(|id| id == "flutter") {
                    stack.linked_stack_ids.push("flutter".to_string());
                }
            } else {
                stack.linked_stack_ids.retain(|id| id != "flutter");
            }
            if !android_sdk_detected {
                stack.linked_stack_ids.retain(|id| id != "android_sdk");
            }
        }
    }

    if vs_present_and_absent {
        for stack in stacks.iter_mut() {
            if matches!(
                stack.recipe_id.as_str(),
                "dotnet" | "cpp_toolchain" | "rust_cargo" | "gamedev"
            ) {
                stack.linked_stack_ids.retain(|id| id != "visual_studio");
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
                s.spawn(move || probe_single_recipe(recipe, env_ref))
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
    fn builtin_recipes_include_all_stacks_and_serialize_to_json() {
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
            "dotnet",
            "java_jdk",
            "golang",
            "php_web",
            "docker",
            "cpp_toolchain",
            "visual_studio",
            "jetbrains",
            "git_cli",
            "cursor_ide",
            "ruby",
            "databases",
            "gamedev",
        ] {
            assert!(ids.contains(&expected), "Missing recipe: {}", expected);
        }
        assert_eq!(recipes.len(), 21);

        let dotnet = recipes.iter().find(|r| r.id == "dotnet").unwrap();
        assert_eq!(dotnet.icon_key, "dotnet");
        assert!(dotnet.root_env_vars.contains(&"DOTNET_ROOT".to_string()));
        assert!(dotnet
            .heavy_dirs
            .iter()
            .any(|h| h.env_var_name.as_deref() == Some("NUGET_PACKAGES")));
        assert!(dotnet.linked_stack_ids.contains(&"visual_studio".to_string()));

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
        assert_eq!(parsed.len(), 21);
    }

    #[test]
    fn empty_parent_dirs_do_not_cause_false_positive_detection() {
        let dir = std::env::temp_dir().join(format!(
            "clonebox_empty_probe_test_{}",
            std::process::id()
        ));
        let empty_sub = dir.join("EmptyIDE");
        std::fs::create_dir_all(&empty_sub).unwrap();

        assert!(!dir_has_real_content(&empty_sub));
        assert!(!is_valid_candidate_root("jetbrains", &dir));
        assert!(!is_valid_candidate_root("java_jdk", &empty_sub));

        let fake_recipe = DevStackRecipe {
            id: "fake_stack".to_string(),
            name: "Fake Stack".to_string(),
            description: "Should not detect empty dirs".to_string(),
            icon_key: "fake".to_string(),
            executable_probes: vec!["__clonebox_nonexistent_exe_999__".to_string()],
            version_command: None,
            root_env_vars: vec![],
            candidate_root_paths: vec![empty_sub.to_string_lossy().to_string()],
            heavy_dirs: vec![HeavyDirRecipe {
                id: "empty_cache".to_string(),
                label: "Empty Cache".to_string(),
                path_template: empty_sub.to_string_lossy().to_string(),
                env_var_name: None,
                safety: RelocationSafety::Relocatable,
                description: "Empty".to_string(),
                is_cache: true,
            }],
            env_var_names: vec![],
            linked_stack_ids: vec![],
            app_match_keywords: vec![],
        };

        let probed = probe_single_recipe(&fake_recipe, &[]);
        assert!(!probed.detected);

        let _ = std::fs::remove_dir_all(&dir);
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
                confidence: None,
                reason: None,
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
            detection_status: if detected {
                "detected".to_string()
            } else {
                "not_detected".to_string()
            },
            detection_note: None,
            version: None,
            root_path: None,
            heavy_dirs: vec![],
            env_vars: vec![],
            linked_stack_ids: linked.iter().map(|s| s.to_string()).collect(),
            icon_key: id.to_string(),
            is_custom: false,
            portability: None,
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

    #[test]
    fn stack_portability_classifies_msi_wsl_db_and_portable_stacks() {
        let vs = assess_stack_portability(
            "visual_studio",
            Some(r"C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools"),
            &[],
            false,
        );
        assert_eq!(vs.portability_tier, "system_bound");
        assert!(vs.is_msi_bound);
        assert!(vs.requires_admin);
        assert!(vs.warnings.iter().any(|w| w.code == "vs_msi_instance_bound"));
        let vsconfig_hint = vs
            .warnings
            .iter()
            .find(|w| w.code == "vsconfig_available")
            .expect("vsconfig_available hint when Visual Studio is detected");
        assert_eq!(vsconfig_hint.severity, "info");

        let docker = assess_stack_portability("docker", None, &[], false);
        assert_eq!(docker.portability_tier, "system_bound");
        assert!(docker.has_services);
        assert!(docker.warnings.iter().any(|w| w.code == "wsl_hyperv_bound"));
        let wsl_hint = docker
            .warnings
            .iter()
            .find(|w| w.code == "wsl_export_hint")
            .expect("wsl_export_hint on docker recipe");
        assert_eq!(wsl_hint.severity, "info");
        assert!(wsl_hint.message.contains("wsl --export"));
        assert!(wsl_hint.message.contains("wsl --import"));

        let db = assess_stack_portability("databases", Some(r"C:\Program Files\PostgreSQL\16"), &[], false);
        assert_eq!(db.portability_tier, "system_bound");
        assert!(db.has_services);
        assert!(db.warnings.iter().any(|w| w.code == "db_service_bound"));

        let vs_code = assess_stack_portability("vscode", None, &[], false);
        assert_eq!(vs_code.portability_tier, "portable");
        assert!(!vs_code.is_msi_bound);

        let flutter_hd = HeavyDirInfo {
            id: "flutter_pub_cache".to_string(),
            label: "Pub Cache".to_string(),
            path: r"C:\Users\Amr\AppData\Local\Pub\Cache".to_string(),
            size_bytes: 100,
            safety: RelocationSafety::RelocatableWithRemap,
            env_var_name: Some("PUB_CACHE".to_string()),
            description: None,
            confidence: None,
            reason: None,
        };
        let flutter = assess_stack_portability("flutter", Some(r"C:\src\flutter"), &[flutter_hd], false);
        assert_eq!(flutter.portability_tier, "relocatable_remap");
        assert!(flutter.warnings.iter().any(|w| w.code == "env_path_remap"));

        assert_eq!(
            classify_relocation_safety(r"C:\Program Files (x86)\Windows Kits\10", None, false),
            RelocationSafety::Pinned
        );
        assert_eq!(
            classify_relocation_safety(r"C:\ProgramData\Microsoft\VisualStudio\Packages\_instances", None, false),
            RelocationSafety::Pinned
        );
    }

    #[test]
    fn vsconfig_builder_extracts_workloads_and_handles_missing_instances_safely() {
        assert!(build_vsconfig_json_from_sources(None, None).is_none());

        let tmp = std::env::temp_dir().join(format!("clonebox_vsconfig_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let inst_dir = tmp.join("abc12345");
        std::fs::create_dir_all(&inst_dir).unwrap();
        std::fs::write(
            inst_dir.join("state.json"),
            r#"{
                "installationVersion": "17.10.0",
                "packages": [
                    { "id": "Microsoft.VisualStudio.Workload.NativeDesktop", "type": "Workload" },
                    { "id": "Microsoft.VisualStudio.Component.VC.Tools.x86.x64", "type": "Component" },
                    { "id": "Some.Internal.Msi", "type": "Msi" }
                ]
            }"#,
        )
        .unwrap();

        let json_str = build_vsconfig_json_from_sources(Some(&tmp), None)
            .expect("state.json should produce valid .vsconfig JSON");
        let parsed: serde_json::Value = serde_json::from_str(&json_str).unwrap();
        assert_eq!(parsed["version"], "1.0");
        let comps = parsed["components"].as_array().unwrap();
        assert!(comps
            .iter()
            .any(|v| v == "Microsoft.VisualStudio.Workload.NativeDesktop"));
        assert!(comps
            .iter()
            .any(|v| v == "Microsoft.VisualStudio.Component.VC.Tools.x86.x64"));
        assert!(!comps.iter().any(|v| v == "Some.Internal.Msi"));

        let vswhere_only = build_vsconfig_json_from_sources(
            None,
            Some(r#"[{"instanceId":"def678","productId":"Microsoft.VisualStudio.Product.BuildTools"}]"#),
        )
        .expect("vswhere fallback should produce valid .vsconfig JSON");
        let parsed_fallback: serde_json::Value = serde_json::from_str(&vswhere_only).unwrap();
        assert_eq!(parsed_fallback["version"], "1.0");
        assert!(parsed_fallback["components"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v == "Microsoft.VisualStudio.Workload.MSBuildTools"));

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn visual_studio_includes_setup_com_and_all_21_recipes_have_verdicts() {
        let recipes = builtin_recipes();
        assert_eq!(recipes.len(), 21);

        let vs = recipes
            .iter()
            .find(|r| r.id == "visual_studio")
            .expect("visual_studio recipe");
        let setup_com = vs
            .heavy_dirs
            .iter()
            .find(|h| h.id == "vs_setup_com")
            .expect("vs_setup_com heavy dir");
        assert_eq!(setup_com.safety, RelocationSafety::Pinned);
        assert_eq!(setup_com.path_template, r"C:\ProgramData\Microsoft\VisualStudio\Setup");
        assert!(!setup_com.is_cache);

        for recipe in &recipes {
            let root = if recipe.id == "databases" {
                Some(r"C:\Program Files\PostgreSQL\16")
            } else {
                None
            };
            let assessment = assess_stack_portability(&recipe.id, root, &[], false);
            let verdict = assessment
                .verdict
                .unwrap_or_else(|| panic!("missing verdict for recipe {}", recipe.id));
            assert!(
                !verdict.success_range_label.is_empty(),
                "empty range label for {}",
                recipe.id
            );
            assert!(
                !verdict.will_work_items.is_empty(),
                "empty will_work_items for {}",
                recipe.id
            );
        }

        let db_cfg_only = assess_stack_portability("databases", None, &[], false);
        assert_eq!(
            db_cfg_only.verdict.unwrap().success_confidence,
            SuccessConfidence::High
        );
        let db_server =
            assess_stack_portability("databases", Some(r"C:\Program Files\PostgreSQL\16"), &[], false);
        assert_eq!(
            db_server.verdict.unwrap().recommendation,
            PortabilityRecommendation::NotRecommendedRaw
        );
        let docker = assess_stack_portability("docker", None, &[], false);
        assert_eq!(
            docker.verdict.unwrap().recommendation,
            PortabilityRecommendation::NotRecommendedRaw
        );

        let flutter = assess_stack_portability("flutter", None, &[], false)
            .verdict
            .unwrap();
        assert_eq!(flutter.success_confidence, SuccessConfidence::High);
        assert_eq!(flutter.success_range_label, "90–98%");
        assert_eq!(flutter.recommendation, PortabilityRecommendation::Recommended);

        let rust = assess_stack_portability("rust_cargo", None, &[], false)
            .verdict
            .unwrap();
        assert_eq!(rust.success_confidence, SuccessConfidence::High);
        assert_eq!(rust.success_range_label, "90–98%");

        let python = assess_stack_portability("python", None, &[], false)
            .verdict
            .unwrap();
        assert_eq!(python.success_confidence, SuccessConfidence::High);
        assert_eq!(python.success_range_label, "85–95%");
    }

    #[test]
    fn leftover_android_keystore_marks_flutter_and_android_sdk_partial_not_detected() {
        let root = std::env::temp_dir().join(format!(
            "clonebox_partial_android_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        let dot_android = root.join(".android");
        std::fs::create_dir_all(&dot_android).unwrap();
        std::fs::write(dot_android.join("debug.keystore"), vec![1u8; 2560]).unwrap();

        let flutter_recipe = DevStackRecipe {
            id: "flutter".to_string(),
            name: "Flutter & Dart SDK".to_string(),
            description: String::new(),
            icon_key: "flutter".to_string(),
            executable_probes: vec!["__clonebox_no_flutter_999__".to_string()],
            version_command: None,
            root_env_vars: vec![],
            candidate_root_paths: vec![root.join("missing_flutter").to_string_lossy().to_string()],
            heavy_dirs: vec![HeavyDirRecipe {
                id: "flutter_android_avd".to_string(),
                label: "Android AVD".to_string(),
                path_template: dot_android.to_string_lossy().to_string(),
                env_var_name: None,
                safety: RelocationSafety::Relocatable,
                description: String::new(),
                is_cache: false,
            }],
            env_var_names: vec![],
            linked_stack_ids: vec![],
            app_match_keywords: vec![],
        };
        let android_recipe = DevStackRecipe {
            id: "android_sdk".to_string(),
            name: "Android SDK".to_string(),
            description: String::new(),
            icon_key: "android_sdk".to_string(),
            executable_probes: vec!["__clonebox_no_adb_999__".to_string()],
            version_command: None,
            root_env_vars: vec![],
            candidate_root_paths: vec![root.join("missing_sdk").to_string_lossy().to_string()],
            heavy_dirs: vec![HeavyDirRecipe {
                id: "android_avd".to_string(),
                label: "Android AVD".to_string(),
                path_template: dot_android.to_string_lossy().to_string(),
                env_var_name: None,
                safety: RelocationSafety::Relocatable,
                description: String::new(),
                is_cache: false,
            }],
            env_var_names: vec![],
            linked_stack_ids: vec![],
            app_match_keywords: vec![],
        };

        let flutter_probed = probe_single_recipe(&flutter_recipe, &[]);
        assert!(!flutter_probed.detected);
        assert_eq!(flutter_probed.detection_status, "partial");
        assert!(flutter_probed
            .detection_note
            .as_deref()
            .is_some_and(|n| n.contains("flutter.bat")));

        let android_probed = probe_single_recipe(&android_recipe, &[]);
        assert!(!android_probed.detected);
        assert_eq!(android_probed.detection_status, "partial");
        assert!(android_probed
            .detection_note
            .as_deref()
            .is_some_and(|n| n.contains("platforms")));

        // Real mock Flutter SDK (`bin/flutter.bat`) -> detected
        let mock_flutter = root.join("flutter");
        std::fs::create_dir_all(mock_flutter.join("bin")).unwrap();
        std::fs::write(mock_flutter.join("bin").join("flutter.bat"), b"@echo off\r\n").unwrap();
        let mut flutter_real_recipe = flutter_recipe;
        flutter_real_recipe.candidate_root_paths = vec![mock_flutter.to_string_lossy().to_string()];
        let flutter_real = probe_single_recipe(&flutter_real_recipe, &[]);
        assert!(flutter_real.detected);
        assert_eq!(flutter_real.detection_status, "detected");
        assert!(flutter_real.detection_note.is_none());

        // Real mock Android SDK (`platforms/android-34`) -> detected
        let mock_sdk = root.join("Android").join("Sdk");
        std::fs::create_dir_all(mock_sdk.join("platforms").join("android-34")).unwrap();
        std::fs::write(
            mock_sdk.join("platforms").join("android-34").join("android.jar"),
            b"jar",
        )
        .unwrap();
        let mut android_real_recipe = android_recipe;
        android_real_recipe.candidate_root_paths = vec![mock_sdk.to_string_lossy().to_string()];
        let android_real = probe_single_recipe(&android_real_recipe, &[]);
        assert!(android_real.detected);
        assert_eq!(android_real.detection_status, "detected");
        assert!(android_real.detection_note.is_none());

        // Also ensure dynamic links ignore partial stacks
        let mut link_test = vec![
            make_stub_stack("flutter", true, &["android_sdk", "android_studio"]),
            {
                let mut s = make_stub_stack("android_sdk", false, &["flutter"]);
                s.detection_status = "partial".to_string();
                s
            },
            make_stub_stack("android_studio", false, &["flutter", "android_sdk"]),
        ];
        apply_dynamic_android_studio_links(&mut link_test);
        assert!(link_test[0].linked_stack_ids.is_empty());

        let _ = std::fs::remove_dir_all(&root);
    }
}
