//! Read-only Android development environment & project compatibility doctor.
//! Scans local JDKs, Android Studio, Android SDK/NDK, and optionally parses a project's
//! Gradle / AGP / Kotlin / compileSdk / local.properties configuration against official matrices.
use crate::{
    environment::probe_output,
    i18n::{tr, tr_owned},
};
use regex::Regex;
use serde::Serialize;
use std::{
    cmp::Reverse,
    collections::{BTreeMap, HashSet},
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JdkInstallation {
    pub version: String,
    pub major: u32,
    pub path: String,
    pub source: String,
    pub is_java_home: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AndroidStudioInfo {
    pub name: String,
    pub version: String,
    pub path: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SdkInfo {
    pub root: String,
    pub source: String,
    pub platforms: Vec<u32>,
    pub build_tools: Vec<String>,
    pub ndks: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MachineEnv {
    pub java_home: Option<String>,
    pub android_home: Option<String>,
    pub jdks: Vec<JdkInstallation>,
    pub studios: Vec<AndroidStudioInfo>,
    pub sdks: Vec<SdkInfo>,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectConfig {
    pub root: String,
    pub gradle_version: Option<String>,
    pub agp_version: Option<String>,
    pub kotlin_version: Option<String>,
    pub compile_sdk: Option<u32>,
    pub target_sdk: Option<u32>,
    pub min_sdk: Option<u32>,
    pub ndk_version: Option<String>,
    pub local_sdk_dir: Option<String>,
    pub local_sdk_exists: Option<bool>,
    pub modules_scanned: Vec<String>,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CheckFinding {
    pub status: &'static str, // "ok" | "warn" | "error" | "info"
    pub category: &'static str,
    pub title: String,
    pub detail: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub suggestion: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectDoctorReport {
    pub machine: MachineEnv,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project: Option<ProjectConfig>,
    pub findings: Vec<CheckFinding>,
}

fn expand_home(path: PathBuf) -> PathBuf {
    if let (Ok(tail), Some(home)) = (path.strip_prefix("~"), dirs::home_dir()) {
        return home.join(tail);
    }
    path
}

fn env_path(var: &str) -> Option<PathBuf> {
    env::var_os(var)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .map(expand_home)
}

fn sorted_subdirs(base: &Path, prefix: &str) -> Vec<PathBuf> {
    let mut dirs: Vec<_> = fs::read_dir(base)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| {
            e.file_name().to_string_lossy().starts_with(prefix)
                && e.file_type().is_ok_and(|t| t.is_dir() || t.is_symlink())
        })
        .map(|e| e.path())
        .collect();
    dirs.sort_by_cached_key(|p| {
        let name = p.file_name().unwrap_or_default().to_string_lossy().to_ascii_lowercase();
        let nums: Vec<u32> = name
            .split(|c: char| !c.is_ascii_digit())
            .filter_map(|s| s.parse().ok())
            .collect();
        Reverse((nums, name))
    });
    dirs
}

pub(crate) fn parse_semver(raw: &str) -> Option<(u32, u32, u32)> {
    let cleaned = raw.trim().trim_start_matches('v');
    let core = cleaned.split(['-', '+', ' ']).next()?;
    let mut parts = core.split('.').map(|p| p.parse::<u32>().ok());
    let major = parts.next()??;
    let minor = parts.next().unwrap_or(Some(0))?;
    let patch = parts.next().unwrap_or(Some(0))?;
    Some((major, minor, patch))
}

fn format_ver((a, b, c): (u32, u32, u32)) -> String {
    if c == 0 {
        format!("{a}.{b}")
    } else {
        format!("{a}.{b}.{c}")
    }
}

fn parse_java_major(output: &str) -> Option<(String, u32)> {
    let first = output
        .lines()
        .find(|l| l.contains("version") || l.contains("openjdk") || l.contains("java"))
        .or_else(|| output.lines().find(|l| !l.trim().is_empty()))?
        .trim()
        .to_owned();
    let re = Regex::new(r#""([0-9]+(?:\.[0-9]+)?(?:\.[0-9_]+)?[^"]*)""#).ok()?;
    let raw = re.captures(&first).and_then(|c| c.get(1)).map(|m| m.as_str())?;
    let mut parts = raw.split(['.', '_', '-']);
    let first_num: u32 = parts.next()?.parse().ok()?;
    let major = if first_num == 1 {
        parts.next()?.parse().ok()?
    } else {
        first_num
    };
    Some((raw.to_owned(), major))
}

fn probe_jdk(home: &Path, source: &str, is_java_home: bool) -> Option<JdkInstallation> {
    let bin = home.join("bin").join(format!("java{}", env::consts::EXE_SUFFIX));
    if !bin.is_file() {
        return None;
    }
    let mut cmd = Command::new(&bin);
    cmd.arg("-version");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let (status, out) = probe_output(cmd).ok()?;
    if !status.success() {
        return None;
    }
    let (version, major) = parse_java_major(&out)?;
    Some(JdkInstallation {
        version,
        major,
        path: home.to_string_lossy().into_owned(),
        source: source.to_owned(),
        is_java_home,
    })
}

fn scan_jdks(java_home: Option<&Path>) -> Vec<JdkInstallation> {
    let mut candidates: Vec<(PathBuf, &str)> = Vec::new();
    if let Some(jh) = java_home {
        candidates.push((jh.to_owned(), "JAVA_HOME"));
    }
    if let Some(home) = dirs::home_dir() {
        candidates.push((home.join(".apkdev/runtime/java/Contents/Home"), "APKDev"));
        candidates.push((home.join(".apkdev/runtime/java"), "APKDev"));
        if cfg!(target_os = "macos") {
            for base in [PathBuf::from("/Applications"), home.join("Applications")] {
                for app in sorted_subdirs(&base, "Android Studio") {
                    candidates.push((app.join("Contents/jbr/Contents/Home"), "Android Studio JBR"));
                }
            }
            for base in [PathBuf::from("/Library"), home.join("Library")] {
                for jvm in sorted_subdirs(&base.join("Java/JavaVirtualMachines"), "") {
                    candidates.push((jvm.join("Contents/Home"), "System JDK"));
                }
            }
            for root in ["/opt/homebrew/opt", "/usr/local/opt"] {
                for dir in sorted_subdirs(Path::new(root), "openjdk") {
                    candidates.push((dir.join("libexec/openjdk.jdk/Contents/Home"), "Homebrew"));
                }
            }
        }
    }
    if cfg!(windows) {
        for base in ["ProgramFiles", "LOCALAPPDATA"].into_iter().filter_map(env_path) {
            candidates.push((base.join("Android/Android Studio/jbr"), "Android Studio JBR"));
            candidates.push((base.join("Programs/Android Studio/jbr"), "Android Studio JBR"));
            for vendor in ["Java", "Eclipse Adoptium", "Microsoft", "Zulu"] {
                for dir in sorted_subdirs(&base.join(vendor), "jdk") {
                    candidates.push((dir, vendor));
                }
            }
        }
    }

    let java_home_canon = java_home.and_then(|p| p.canonicalize().ok());
    let mut seen = HashSet::new();
    let mut found = Vec::new();
    for (path, source) in candidates {
        let Ok(canon) = path.canonicalize() else {
            continue;
        };
        if !seen.insert(canon.clone()) {
            continue;
        }
        let is_jh = java_home_canon.as_ref().is_some_and(|j| j == &canon);
        if let Some(jdk) = probe_jdk(&canon, source, is_jh) {
            found.push(jdk);
        }
    }
    found.sort_by(|a, b| b.is_java_home.cmp(&a.is_java_home).then(b.major.cmp(&a.major)));
    found
}

fn scan_studios() -> Vec<AndroidStudioInfo> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    if cfg!(target_os = "macos") {
        let mut bases = vec![PathBuf::from("/Applications")];
        if let Some(home) = dirs::home_dir() {
            bases.push(home.join("Applications"));
        }
        let ver_re = Regex::new(
            r"<key>CFBundleShortVersionString</key>\s*<string>([^<]+)</string>",
        )
        .ok();
        for base in bases {
            for app in sorted_subdirs(&base, "Android Studio") {
                let Ok(canon) = app.canonicalize() else { continue };
                if !seen.insert(canon.clone()) {
                    continue;
                }
                let name = app
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                let plist = fs::read_to_string(app.join("Contents/Info.plist")).unwrap_or_default();
                let version = ver_re
                    .as_ref()
                    .and_then(|re| re.captures(&plist))
                    .and_then(|c| c.get(1))
                    .map(|m| m.as_str().trim().to_owned())
                    .unwrap_or_default();
                out.push(AndroidStudioInfo {
                    name,
                    version,
                    path: canon.to_string_lossy().into_owned(),
                });
            }
        }
    } else if cfg!(windows) {
        for base in ["ProgramFiles", "LOCALAPPDATA"].into_iter().filter_map(env_path) {
            for candidate in [
                base.join("Android/Android Studio"),
                base.join("Programs/Android Studio"),
            ] {
                let Ok(canon) = candidate.canonicalize() else { continue };
                if !seen.insert(canon.clone()) {
                    continue;
                }
                let mut version = String::new();
                if let Ok(raw) = fs::read_to_string(canon.join("product-info.json")) {
                    if let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) {
                        if let Some(v) = val["version"].as_str() {
                            version = v.to_owned();
                        }
                    }
                }
                out.push(AndroidStudioInfo {
                    name: "Android Studio".into(),
                    version,
                    path: canon.to_string_lossy().into_owned(),
                });
            }
        }
    }
    out
}

fn inspect_sdk_dir(root: &Path, source: &str) -> Option<SdkInfo> {
    if !root.is_dir() {
        return None;
    }
    let mut platforms: Vec<u32> = sorted_subdirs(&root.join("platforms"), "android-")
        .into_iter()
        .filter_map(|p| {
            p.file_name()?
                .to_str()?
                .strip_prefix("android-")?
                .split(['.', '-'])
                .next()?
                .parse::<u32>()
                .ok()
        })
        .collect();
    platforms.sort_by(|a, b| b.cmp(a));
    platforms.dedup();

    let build_tools: Vec<String> = sorted_subdirs(&root.join("build-tools"), "")
        .into_iter()
        .filter_map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
        .take(12)
        .collect();

    let ndks: Vec<String> = sorted_subdirs(&root.join("ndk"), "")
        .into_iter()
        .filter_map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
        .take(12)
        .collect();

    if platforms.is_empty()
        && build_tools.is_empty()
        && ndks.is_empty()
        && !root.join("platform-tools").is_dir()
    {
        return None;
    }

    Some(SdkInfo {
        root: root.to_string_lossy().into_owned(),
        source: source.to_owned(),
        platforms,
        build_tools,
        ndks,
    })
}

fn scan_sdks(extra_project_sdk: Option<&Path>) -> Vec<SdkInfo> {
    let mut candidates: Vec<(PathBuf, &str)> = Vec::new();
    if let Some(p) = extra_project_sdk {
        candidates.push((p.to_owned(), "local.properties"));
    }
    if let Some(p) = env_path("ANDROID_HOME") {
        candidates.push((p, "ANDROID_HOME"));
    }
    if let Some(p) = env_path("ANDROID_SDK_ROOT") {
        candidates.push((p, "ANDROID_SDK_ROOT"));
    }
    if let Some(home) = dirs::home_dir() {
        candidates.push((home.join("Library/Android/sdk"), "macOS Default SDK"));
        if let Some(local) = env_path("LOCALAPPDATA") {
            candidates.push((local.join("Android/Sdk"), "Windows Default SDK"));
        }
        candidates.push((home.join("Android/Sdk"), "Default SDK"));
        candidates.push((home.join(".apkdev/tools"), "APKDev"));
    }

    let mut seen = HashSet::new();
    let mut found = Vec::new();
    for (dir, source) in candidates {
        let Ok(canon) = dir.canonicalize() else {
            continue;
        };
        if !seen.insert(canon.clone()) {
            continue;
        }
        if let Some(info) = inspect_sdk_dir(&canon, source) {
            found.push(info);
        }
    }
    found
}

fn parse_local_properties(project: &Path) -> Option<String> {
    let text = fs::read_to_string(project.join("local.properties")).ok()?;
    let unescape = Regex::new(r"\\([\\: =])").ok()?;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('#') || trimmed.is_empty() {
            continue;
        }
        if let Some((k, v)) = trimmed.split_once('=') {
            if k.trim() == "sdk.dir" && !v.trim().is_empty() {
                let raw = unescape.replace_all(v.trim(), "$1");
                return Some(raw.into_owned());
            }
        }
    }
    None
}

fn parse_gradle_wrapper(project: &Path) -> Option<String> {
    let text =
        fs::read_to_string(project.join("gradle/wrapper/gradle-wrapper.properties")).ok()?;
    let re = Regex::new(r"gradle-([0-9]+\.[0-9]+(?:\.[0-9]+)?)(?:-[a-zA-Z0-9.]+)?-(?:bin|all)\.zip")
        .ok()?;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('#') {
            continue;
        }
        if let Some(cap) = re.captures(trimmed) {
            return Some(cap[1].to_owned());
        }
    }
    None
}

fn parse_version_catalog(project: &Path) -> (Option<String>, Option<String>, Option<u32>, Option<u32>, Option<u32>) {
    let Ok(text) = fs::read_to_string(project.join("gradle/libs.versions.toml")) else {
        return (None, None, None, None, None);
    };
    let mut section = String::new();
    let mut versions: BTreeMap<String, String> = BTreeMap::new();
    let mut agp = None;
    let mut kotlin = None;
    let quote_val = Regex::new(r#"^([A-Za-z0-9_.-]+)\s*=\s*["']([^"']+)["']"#).unwrap();
    let version_ref = Regex::new(r#"version\.ref\s*=\s*["']([^"']+)["']"#).unwrap();
    let inline_ver = Regex::new(r#"version\s*=\s*["']([^"']+)["']"#).unwrap();

    for raw in text.lines() {
        let line = raw.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            section = line[1..line.len() - 1].trim().to_owned();
            continue;
        }
        if section == "versions" {
            if let Some(cap) = quote_val.captures(line) {
                versions.insert(cap[1].to_owned(), cap[2].to_owned());
            }
        } else if section == "plugins" || section == "libraries" {
            let resolve = |s: &str| -> Option<String> {
                if let Some(r) = version_ref.captures(s) {
                    versions.get(&r[1]).cloned()
                } else {
                    inline_ver.captures(s).map(|c| c[1].to_owned())
                }
            };
            if agp.is_none()
                && (line.contains("com.android.application")
                    || line.contains("com.android.library")
                    || line.contains("com.android.tools.build:gradle"))
            {
                agp = resolve(line);
            }
            if kotlin.is_none()
                && (line.contains("org.jetbrains.kotlin.android")
                    || line.contains("kotlin-gradle-plugin"))
            {
                kotlin = resolve(line);
            }
        }
    }

    if agp.is_none() {
        agp = versions
            .get("agp")
            .or_else(|| versions.get("androidGradlePlugin"))
            .or_else(|| versions.get("android-gradle-plugin"))
            .cloned();
    }
    if kotlin.is_none() {
        kotlin = versions.get("kotlin").cloned();
    }
    let pick_u32 = |keys: &[&str]| -> Option<u32> {
        keys.iter()
            .find_map(|k| versions.get(*k).and_then(|v| v.parse::<u32>().ok()))
    };
    let compile_sdk = pick_u32(&["compileSdk", "compile-sdk"]);
    let target_sdk = pick_u32(&["targetSdk", "target-sdk"]);
    let min_sdk = pick_u32(&["minSdk", "min-sdk"]);
    (agp, kotlin, compile_sdk, target_sdk, min_sdk)
}

fn scan_gradle_file(
    text: &str,
    agp: &mut Option<String>,
    kotlin: &mut Option<String>,
    compile_sdk: &mut Option<u32>,
    target_sdk: &mut Option<u32>,
    min_sdk: &mut Option<u32>,
    ndk_version: &mut Option<String>,
) {
    let agp_cp = Regex::new(r#"com\.android\.tools\.build:gradle:([0-9]+\.[0-9]+(?:\.[0-9]+)?(?:-[0-9A-Za-z.]+)?)"#).unwrap();
    let agp_id = Regex::new(r#"id\s*\(?\s*["']com\.android\.(?:application|library)["']\s*\)?\s*(?:version|\s+version\s*)\s*\(?\s*["']([0-9]+\.[0-9]+(?:\.[0-9]+)?(?:-[0-9A-Za-z.]+)?)["']"#).unwrap();
    let kt_cp = Regex::new(r#"org\.jetbrains\.kotlin:kotlin-gradle-plugin:([0-9]+\.[0-9]+(?:\.[0-9]+)?)"#).unwrap();
    let kt_id = Regex::new(r#"id\s*\(?\s*["']org\.jetbrains\.kotlin\.android["']\s*\)?\s*version\s*\(?\s*["']([0-9]+\.[0-9]+(?:\.[0-9]+)?)["']"#).unwrap();
    let compile_re = Regex::new(r"\bcompileSdk(?:Version)?\s*(?:=|\(|\s)\s*([0-9]{2})\b").unwrap();
    let target_re = Regex::new(r"\btargetSdk(?:Version)?\s*(?:=|\(|\s)\s*([0-9]{2})\b").unwrap();
    let min_re = Regex::new(r"\bminSdk(?:Version)?\s*(?:=|\(|\s)\s*([0-9]{2})\b").unwrap();
    let ndk_re = Regex::new(r#"\bndkVersion\s*(?:=|\s)\s*["']([0-9]+\.[0-9]+\.[0-9]+)["']"#).unwrap();

    if agp.is_none() {
        *agp = agp_cp
            .captures(text)
            .or_else(|| agp_id.captures(text))
            .map(|c| c[1].to_owned());
    }
    if kotlin.is_none() {
        *kotlin = kt_cp
            .captures(text)
            .or_else(|| kt_id.captures(text))
            .map(|c| c[1].to_owned());
    }
    if let Some(v) = compile_re.captures(text).and_then(|c| c[1].parse::<u32>().ok()) {
        *compile_sdk = Some((*compile_sdk).map_or(v, |prev| prev.max(v)));
    }
    if let Some(v) = target_re.captures(text).and_then(|c| c[1].parse::<u32>().ok()) {
        *target_sdk = Some((*target_sdk).map_or(v, |prev| prev.max(v)));
    }
    if let Some(v) = min_re.captures(text).and_then(|c| c[1].parse::<u32>().ok()) {
        *min_sdk = Some((*min_sdk).map_or(v, |prev| prev.min(v)));
    }
    if ndk_version.is_none() {
        *ndk_version = ndk_re.captures(text).map(|c| c[1].to_owned());
    }
}

pub(crate) fn parse_project(project_dir: &Path) -> Result<ProjectConfig, String> {
    if !project_dir.is_dir() {
        return Err(tr("请选择有效的 Android 工程目录。", "Please select a valid Android project folder.").into());
    }
    let gradle_version = parse_gradle_wrapper(project_dir);
    let (mut agp_version, mut kotlin_version, mut compile_sdk, mut target_sdk, mut min_sdk) =
        parse_version_catalog(project_dir);
    let mut ndk_version = None;
    let mut modules_scanned = Vec::new();

    for file in [
        "settings.gradle.kts",
        "settings.gradle",
        "build.gradle.kts",
        "build.gradle",
    ] {
        if let Ok(text) = fs::read_to_string(project_dir.join(file)) {
            scan_gradle_file(
                &text,
                &mut agp_version,
                &mut kotlin_version,
                &mut compile_sdk,
                &mut target_sdk,
                &mut min_sdk,
                &mut ndk_version,
            );
        }
    }

    let mut subdirs: Vec<PathBuf> = fs::read_dir(project_dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            !name.starts_with('.')
                && !matches!(name.as_str(), "build" | "gradle" | "node_modules" | "target")
                && e.file_type().is_ok_and(|t| t.is_dir())
        })
        .map(|e| e.path())
        .collect();
    subdirs.sort();

    for sub in subdirs.into_iter().take(24) {
        let mut read_any = false;
        for file in ["build.gradle.kts", "build.gradle"] {
            if let Ok(text) = fs::read_to_string(sub.join(file)) {
                read_any = true;
                scan_gradle_file(
                    &text,
                    &mut agp_version,
                    &mut kotlin_version,
                    &mut compile_sdk,
                    &mut target_sdk,
                    &mut min_sdk,
                    &mut ndk_version,
                );
            }
        }
        if read_any {
            if let Some(name) = sub.file_name() {
                modules_scanned.push(name.to_string_lossy().into_owned());
            }
        }
    }

    let local_sdk_dir = parse_local_properties(project_dir);
    let local_sdk_exists = local_sdk_dir.as_deref().map(|raw| {
        let p = expand_home(PathBuf::from(raw));
        let resolved = if p.is_absolute() { p } else { project_dir.join(p) };
        resolved.is_dir()
    });

    Ok(ProjectConfig {
        root: project_dir.to_string_lossy().into_owned(),
        gradle_version,
        agp_version,
        kotlin_version,
        compile_sdk,
        target_sdk,
        min_sdk,
        ndk_version,
        local_sdk_dir,
        local_sdk_exists,
        modules_scanned,
    })
}

/// Official Android Gradle Plugin compatibility requirements:
/// returns (min_gradle, min_jdk, max_tested_compile_sdk).
pub(crate) fn agp_requirements((major, minor, _patch): (u32, u32, u32)) -> Option<((u32, u32, u32), u32, u32)> {
    match (major, minor) {
        (9, _) => Some(((9, 0, 0), 17, 36)),
        (8, 10..=99) => Some(((8, 11, 1), 17, 36)),
        (8, 9) => Some(((8, 11, 1), 17, 36)),
        (8, 8) => Some(((8, 10, 2), 17, 35)),
        (8, 7) => Some(((8, 9, 0), 17, 35)),
        (8, 6) => Some(((8, 7, 0), 17, 35)),
        (8, 5) => Some(((8, 7, 0), 17, 35)),
        (8, 4) => Some(((8, 6, 0), 17, 34)),
        (8, 3) => Some(((8, 4, 0), 17, 34)),
        (8, 2) => Some(((8, 2, 0), 17, 34)),
        (8, 1) => Some(((8, 0, 0), 17, 34)),
        (8, 0) => Some(((8, 0, 0), 17, 33)),
        (7, 4) => Some(((7, 5, 0), 11, 33)),
        (7, 3) => Some(((7, 4, 0), 11, 33)),
        (7, 2) => Some(((7, 3, 3), 11, 32)),
        (7, 1) => Some(((7, 2, 0), 11, 32)),
        (7, 0) => Some(((7, 0, 0), 11, 31)),
        _ => None,
    }
}

/// Official Gradle JVM compatibility range: returns (min_jdk, max_jdk).
pub(crate) fn gradle_jdk_range((major, minor, _patch): (u32, u32, u32)) -> Option<(u32, u32)> {
    match (major, minor) {
        (9, _) => Some((17, 25)),
        (8, 14..=99) => Some((8, 24)),
        (8, 10..=13) => Some((8, 23)),
        (8, 8..=9) => Some((8, 22)),
        (8, 5..=7) => Some((8, 21)),
        (8, 3..=4) => Some((8, 20)),
        (8, 0..=2) => Some((8, 19)),
        (7, 6) => Some((8, 19)),
        (7, 5) => Some((8, 18)),
        (7, 3..=4) => Some((8, 17)),
        (7, 0..=2) => Some((8, 16)),
        _ => None,
    }
}

pub(crate) fn evaluate_findings(machine: &MachineEnv, project: Option<&ProjectConfig>) -> Vec<CheckFinding> {
    let mut findings = Vec::new();

    if let Some(proj) = project {
        let agp_parsed = proj.agp_version.as_deref().and_then(parse_semver);
        let gradle_parsed = proj.gradle_version.as_deref().and_then(parse_semver);
        let agp_req = agp_parsed.and_then(agp_requirements);
        let gradle_jdk = gradle_parsed.and_then(gradle_jdk_range);

        // 1. AGP <-> Gradle compatibility
        if let (Some(agp_s), Some((min_gradle, _, _))) = (proj.agp_version.as_deref(), agp_req) {
            if let (Some(g_s), Some(g_ver)) = (proj.gradle_version.as_deref(), gradle_parsed) {
                if g_ver < min_gradle {
                    let target_g = format_ver(min_gradle);
                    findings.push(CheckFinding {
                        status: "error",
                        category: "gradle",
                        title: tr("AGP 与 Gradle 版本不兼容", "AGP and Gradle versions are incompatible").into(),
                        detail: tr_owned(
                            format!("工程使用 AGP {agp_s}，最低要求 Gradle {target_g}，但 gradle-wrapper.properties 配置为 Gradle {g_s}。"),
                            format!("Project uses AGP {agp_s}, which requires Gradle {target_g}+, but gradle-wrapper.properties specifies Gradle {g_s}."),
                        ),
                        suggestion: Some(format!("./gradlew wrapper --gradle-version {target_g}")),
                    });
                } else {
                    findings.push(CheckFinding {
                        status: "ok",
                        category: "gradle",
                        title: tr("AGP 与 Gradle 版本匹配", "AGP & Gradle versions match").into(),
                        detail: tr_owned(
                            format!("AGP {agp_s} 与 Gradle {g_s} 兼容（最低要求 Gradle {}）。", format_ver(min_gradle)),
                            format!("AGP {agp_s} is compatible with Gradle {g_s} (minimum Gradle {}).", format_ver(min_gradle)),
                        ),
                        suggestion: None,
                    });
                }
            } else {
                findings.push(CheckFinding {
                    status: "warn",
                    category: "gradle",
                    title: tr("未检测到 Gradle Wrapper 版本", "Gradle Wrapper version not found").into(),
                    detail: tr_owned(
                        format!("工程声明了 AGP {agp_s}，但未找到 gradle/wrapper/gradle-wrapper.properties。"),
                        format!("Project declares AGP {agp_s}, but gradle/wrapper/gradle-wrapper.properties was not found."),
                    ),
                    suggestion: Some(tr_owned(
                        format!("建议补充 Gradle Wrapper，版本不低于 Gradle {}。", format_ver(min_gradle)),
                        format!("Add a Gradle Wrapper with version {} or newer.", format_ver(min_gradle)),
                    )),
                });
            }
        } else if proj.agp_version.is_none() && proj.gradle_version.is_none() {
            findings.push(CheckFinding {
                status: "warn",
                category: "gradle",
                title: tr("未识别到 Android Gradle 工程配置", "No Android Gradle configuration detected").into(),
                detail: tr(
                    "该目录未包含常见的 build.gradle(.kts) 或 gradle-wrapper.properties，请选择包含工程根目录的文件夹。",
                    "No build.gradle(.kts) or gradle-wrapper.properties found. Please select the Android project root directory.",
                )
                .into(),
                suggestion: None,
            });
        }

        // 2. JDK compatibility with both AGP (min) and Gradle (max/min)
        let req_min_jdk = match (agp_req, gradle_jdk) {
            (Some((_, a_min, _)), Some((g_min, _))) => Some(a_min.max(g_min)),
            (Some((_, a_min, _)), None) => Some(a_min),
            (None, Some((g_min, _))) => Some(g_min),
            (None, None) => None,
        };
        let req_max_jdk = gradle_jdk.map(|(_, g_max)| g_max);
        if let Some(min_jdk) = req_min_jdk {
            let max_jdk = req_max_jdk.unwrap_or(99);
            let range_text = if req_max_jdk.is_some() {
                format!("JDK {min_jdk} – {max_jdk}")
            } else {
                format!("JDK {min_jdk}+")
            };
            let matches_range = |m: u32| m >= min_jdk && m <= max_jdk;
            let active_jdk = machine.jdks.iter().find(|j| j.is_java_home);
            let best_compatible = machine.jdks.iter().find(|j| matches_range(j.major));

            if let Some(active) = active_jdk {
                if matches_range(active.major) {
                    findings.push(CheckFinding {
                        status: "ok",
                        category: "jdk",
                        title: tr("JAVA_HOME 与工程兼容", "JAVA_HOME is compatible with this project").into(),
                        detail: tr_owned(
                            format!("当前 JAVA_HOME 为 JDK {}（{}），满足工程要求（{range_text}）。", active.major, active.version),
                            format!("Active JAVA_HOME is JDK {} ({}), matching project requirement ({range_text}).", active.major, active.version),
                        ),
                        suggestion: None,
                    });
                } else {
                    let tip = if let Some(compat) = best_compatible {
                        tr_owned(
                            format!("本机已安装兼容的 JDK {}（{}），请在 Android Studio 的 Gradle JDK 中切换为：{}", compat.major, compat.source, compat.path),
                            format!("A compatible JDK {} ({}) is already installed. Select it as Gradle JDK in Android Studio: {}", compat.major, compat.source, compat.path),
                        )
                    } else {
                        tr_owned(
                            format!("请安装 {range_text}（推荐 Eclipse Temurin JDK {min_jdk}）并在 Android Studio 的 Gradle JDK 中选中。"),
                            format!("Install {range_text} (e.g. Eclipse Temurin JDK {min_jdk}) and select it as Gradle JDK in Android Studio."),
                        )
                    };
                    findings.push(CheckFinding {
                        status: "error",
                        category: "jdk",
                        title: tr("JAVA_HOME 与 Gradle / AGP 版本不匹配", "JAVA_HOME does not match Gradle / AGP requirements").into(),
                        detail: tr_owned(
                            format!("当前 JAVA_HOME 为 JDK {}（{}），而该工程要求 {range_text}。", active.major, active.version),
                            format!("Active JAVA_HOME is JDK {} ({}), while this project requires {range_text}.", active.major, active.version),
                        ),
                        suggestion: Some(tip),
                    });
                }
            } else if let Some(compat) = best_compatible {
                findings.push(CheckFinding {
                    status: "ok",
                    category: "jdk",
                    title: tr("本机已有兼容的 JDK", "Compatible JDK available locally").into(),
                    detail: tr_owned(
                        format!("检测到兼容的 JDK {}（{}，{}），满足工程要求（{range_text}）。", compat.major, compat.version, compat.source),
                        format!("Found compatible JDK {} ({}, {}), matching project requirement ({range_text}).", compat.major, compat.version, compat.source),
                    ),
                    suggestion: None,
                });
            } else {
                findings.push(CheckFinding {
                    status: "error",
                    category: "jdk",
                    title: tr("缺少工程所需的 JDK 版本", "Required JDK version is missing").into(),
                    detail: tr_owned(
                        format!("该工程需要 {range_text}，但本机未检测到兼容的 JDK。"),
                        format!("This project requires {range_text}, but no compatible JDK was detected locally."),
                    ),
                    suggestion: Some(tr_owned(
                        format!("建议安装 Eclipse Temurin JDK {min_jdk}（或切换到「工具组件」安装内置 Java 21，前提是不超过 Gradle 上限）。"),
                        format!("Install Eclipse Temurin JDK {min_jdk} and configure it in Android Studio → Gradle JDK."),
                    )),
                });
            }
        }

        // 3. local.properties sdk.dir
        if let Some(ref sdk_dir) = proj.local_sdk_dir {
            if proj.local_sdk_exists == Some(false) {
                let fix = machine.sdks.first().map(|s| {
                    tr_owned(
                        format!("本机可用 SDK 路径为：sdk.dir={}", s.root.replace('\\', "\\\\")),
                        format!("Detected local SDK path: sdk.dir={}", s.root.replace('\\', "\\\\")),
                    )
                });
                findings.push(CheckFinding {
                    status: "error",
                    category: "sdk",
                    title: tr("local.properties 中的 sdk.dir 无效", "Invalid sdk.dir in local.properties").into(),
                    detail: tr_owned(
                        format!("local.properties 指向的 SDK 目录在本机不存在：{sdk_dir}"),
                        format!("The sdk.dir path in local.properties does not exist on this machine: {sdk_dir}"),
                    ),
                    suggestion: fix,
                });
            } else {
                findings.push(CheckFinding {
                    status: "ok",
                    category: "sdk",
                    title: tr("local.properties SDK 路径有效", "local.properties sdk.dir is valid").into(),
                    detail: sdk_dir.clone(),
                    suggestion: None,
                });
            }
        } else if machine.android_home.is_none() {
            let fix = machine.sdks.first().map(|s| {
                tr_owned(
                    format!("可在工程根目录创建 local.properties 并写入：sdk.dir={}", s.root),
                    format!("Create local.properties in the project root with: sdk.dir={}", s.root),
                )
            });
            findings.push(CheckFinding {
                status: "warn",
                category: "sdk",
                title: tr("缺少 local.properties 且未设置 ANDROID_HOME", "Missing local.properties and ANDROID_HOME").into(),
                detail: tr(
                    "命令行执行 ./gradlew 时可能因找不到 Android SDK 而失败。",
                    "Running ./gradlew from the terminal may fail without sdk.dir or ANDROID_HOME.",
                )
                .into(),
                suggestion: fix,
            });
        }

        // 4. compileSdk vs installed SDK Platforms & AGP max tested compileSdk
        if let Some(api) = proj.compile_sdk {
            let has_platform = machine.sdks.iter().any(|s| s.platforms.contains(&api));
            if has_platform {
                findings.push(CheckFinding {
                    status: "ok",
                    category: "sdk",
                    title: tr_owned(
                        format!("已安装 Android API {api} 平台"),
                        format!("Android API {api} platform is installed"),
                    ),
                    detail: tr_owned(
                        format!("本机 Android SDK 已包含 platforms/android-{api}。"),
                        format!("Local Android SDK includes platforms/android-{api}."),
                    ),
                    suggestion: None,
                });
            } else {
                findings.push(CheckFinding {
                    status: "error",
                    category: "sdk",
                    title: tr_owned(
                        format!("缺少 Android API {api} SDK 平台"),
                        format!("Missing Android API {api} SDK platform"),
                    ),
                    detail: tr_owned(
                        format!("工程配置 compileSdk = {api}，但本机 Android SDK 中未找到 platforms/android-{api}。"),
                        format!("Project sets compileSdk = {api}, but platforms/android-{api} was not found in local Android SDKs."),
                    ),
                    suggestion: Some(format!("sdkmanager \"platforms;android-{api}\"")),
                });
            }

            if let (Some(agp_s), Some((_, _, max_api))) = (proj.agp_version.as_deref(), agp_req) {
                if api > max_api {
                    findings.push(CheckFinding {
                        status: "warn",
                        category: "sdk",
                        title: tr("compileSdk 高于当前 AGP 官方测试上限", "compileSdk exceeds AGP's tested maximum").into(),
                        detail: tr_owned(
                            format!("AGP {agp_s} 官方最高测试至 API {max_api}，工程当前 compileSdk = {api}，构建可能触发警告或编译异常。"),
                            format!("AGP {agp_s} is officially tested up to API {max_api}, while compileSdk is {api}."),
                        ),
                        suggestion: Some(tr(
                            "建议在 Android Studio 中通过 AGP Upgrade Assistant 升级 AGP 版本。",
                            "Consider upgrading AGP using Android Studio's AGP Upgrade Assistant.",
                        )
                        .into()),
                    });
                }
            }
        }

        // 5. Project NDK & 16 KB alignment readiness
        if let Some(ref ndk) = proj.ndk_version {
            let installed = machine.sdks.iter().any(|s| s.ndks.iter().any(|n| n == ndk));
            let major = parse_semver(ndk).map(|(m, _, _)| m).unwrap_or(0);
            if !installed {
                findings.push(CheckFinding {
                    status: "error",
                    category: "ndk",
                    title: tr("缺少工程指定的 NDK 版本", "Declared NDK version is not installed").into(),
                    detail: tr_owned(
                        format!("工程指定 ndkVersion = \"{ndk}\"，但本机 SDK 中未找到对应版本。"),
                        format!("Project specifies ndkVersion = \"{ndk}\", which is not installed in local Android SDKs."),
                    ),
                    suggestion: Some(format!("sdkmanager \"ndk;{ndk}\"")),
                });
            } else if major > 0 && major < 27 {
                findings.push(CheckFinding {
                    status: "warn",
                    category: "ndk",
                    title: tr("当前 NDK 版本不支持默认 16 KB 页对齐", "NDK version predates 16 KB page-size support").into(),
                    detail: tr_owned(
                        format!("工程使用 NDK {ndk}（< r27）。如面向 Google Play 发版，原生 .so 需支持 16 KB 内存页。"),
                        format!("Project uses NDK {ndk} (< r27). Google Play requires 16 KB ELF page-size alignment for 64-bit native libraries."),
                    ),
                    suggestion: Some(tr(
                        "建议升级至 NDK r28+（默认 16 KB 对齐），或 NDK r27 并开启 -Wl,-z,max-page-size=16384。",
                        "Upgrade to NDK r28+ (16 KB aligned by default) or NDK r27 with -Wl,-z,max-page-size=16384.",
                    )
                    .into()),
                });
            } else {
                findings.push(CheckFinding {
                    status: "ok",
                    category: "ndk",
                    title: tr("NDK 已安装且支持 16 KB 对齐", "NDK is installed and 16 KB ready").into(),
                    detail: tr_owned(
                        format!("已安装 NDK {ndk}（{}）。", if major >= 28 { "默认启用 16 KB 对齐" } else { "支持 16 KB 链接选项" }),
                        format!("NDK {ndk} is installed ({}).", if major >= 28 { "16 KB aligned by default" } else { "supports 16 KB linker flag" }),
                    ),
                    suggestion: None,
                });
            }
        }
    } else {
        // Machine-only summary checks
        if machine.jdks.iter().any(|j| j.major >= 17) {
            let best = &machine.jdks[0];
            findings.push(CheckFinding {
                status: "ok",
                category: "jdk",
                title: tr("本机已具备现代 Android 开发所需 JDK", "Modern JDK (17+) available").into(),
                detail: tr_owned(
                    format!("共检测到 {} 个 JDK，最高为 JDK {}（{}）。", machine.jdks.len(), best.major, best.version),
                    format!("Detected {} JDK(s), newest is JDK {} ({}).", machine.jdks.len(), best.major, best.version),
                ),
                suggestion: None,
            });
        } else {
            findings.push(CheckFinding {
                status: "warn",
                category: "jdk",
                title: tr("未检测到 JDK 17 或更新版本", "No JDK 17+ detected").into(),
                detail: tr(
                    "AGP 8.0+ 与主流 Gradle 8.x 均要求 JDK 17+。",
                    "AGP 8.0+ and modern Gradle 8.x require JDK 17 or newer.",
                )
                .into(),
                suggestion: Some(tr(
                    "建议安装 Android Studio（内置 JBR）或 Eclipse Temurin JDK 17 / 21。",
                    "Install Android Studio (bundled JBR) or Eclipse Temurin JDK 17 / 21.",
                )
                .into()),
            });
        }

        if let Some(sdk) = machine.sdks.first() {
            let top_api = sdk.platforms.first().copied();
            findings.push(CheckFinding {
                status: if top_api.is_some_and(|a| a >= 35) { "ok" } else { "warn" },
                category: "sdk",
                title: tr("已检测到本机 Android SDK", "Local Android SDK detected").into(),
                detail: tr_owned(
                    format!(
                        "路径：{}（{} 个平台、{} 个 Build-Tools、{} 个 NDK）",
                        sdk.root,
                        sdk.platforms.len(),
                        sdk.build_tools.len(),
                        sdk.ndks.len()
                    ),
                    format!(
                        "Root: {} ({} platforms, {} Build-Tools, {} NDKs)",
                        sdk.root,
                        sdk.platforms.len(),
                        sdk.build_tools.len(),
                        sdk.ndks.len()
                    ),
                ),
                suggestion: if top_api.is_none_or(|a| a < 35) {
                    Some(tr(
                        "Google Play 新应用要求 targetSdk 35+，建议在 SDK Manager 安装 Android API 35/36。",
                        "Google Play requires targetSdk 35+; consider installing Android API 35/36 via SDK Manager.",
                    )
                    .into())
                } else {
                    None
                },
            });
        } else {
            findings.push(CheckFinding {
                status: "warn",
                category: "sdk",
                title: tr("未检测到完整 Android SDK 目录", "No full Android SDK directory detected").into(),
                detail: tr(
                    "如需在本地编译 Android 工程，需通过 Android Studio 安装 Android SDK 并配置 ANDROID_HOME。",
                    "To build Android projects locally, install the Android SDK via Android Studio and set ANDROID_HOME.",
                )
                .into(),
                suggestion: None,
            });
        }

        if machine.studios.is_empty() {
            findings.push(CheckFinding {
                status: "info",
                category: "studio",
                title: tr("未检测到 Android Studio", "Android Studio not detected").into(),
                detail: tr(
                    "如仅做 APK 检查、浏览、对比、签名或日志排查，无需安装 Android Studio。",
                    "Android Studio is optional if you only inspect, browse, diff, sign APKs, or capture logs.",
                )
                .into(),
                suggestion: None,
            });
        } else {
            let names: Vec<String> = machine
                .studios
                .iter()
                .map(|s| {
                    if s.version.is_empty() {
                        s.name.clone()
                    } else {
                        format!("{} ({})", s.name, s.version)
                    }
                })
                .collect();
            findings.push(CheckFinding {
                status: "ok",
                category: "studio",
                title: tr("已检测到 Android Studio", "Android Studio detected").into(),
                detail: names.join(" · "),
                suggestion: None,
            });
        }
    }

    findings
}

fn run_doctor(project_path: Option<PathBuf>) -> Result<ProjectDoctorReport, String> {
    let project = match project_path {
        Some(path) => Some(parse_project(&path)?),
        None => None,
    };
    let project_sdk_path = project.as_ref().and_then(|p| {
        let raw = p.local_sdk_dir.as_deref()?;
        let parsed = expand_home(PathBuf::from(raw));
        let full = if parsed.is_absolute() {
            parsed
        } else {
            Path::new(&p.root).join(parsed)
        };
        full.is_dir().then_some(full)
    });

    let java_home = env_path("JAVA_HOME");
    let android_home = env_path("ANDROID_HOME").or_else(|| env_path("ANDROID_SDK_ROOT"));
    let machine = MachineEnv {
        java_home: java_home.as_ref().map(|p| p.to_string_lossy().into_owned()),
        android_home: android_home.as_ref().map(|p| p.to_string_lossy().into_owned()),
        jdks: scan_jdks(java_home.as_deref()),
        studios: scan_studios(),
        sdks: scan_sdks(project_sdk_path.as_deref()),
    };
    let findings = evaluate_findings(&machine, project.as_ref());
    Ok(ProjectDoctorReport {
        machine,
        project,
        findings,
    })
}

#[tauri::command]
pub async fn inspect_android_project(path: Option<String>) -> Result<ProjectDoctorReport, String> {
    let target = path.filter(|s| !s.trim().is_empty()).map(PathBuf::from);
    tauri::async_runtime::spawn_blocking(move || run_doctor(target))
        .await
        .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn parses_gradle_wrapper_version_catalog_and_module_sdk_levels() {
        let dir = tempdir().unwrap();
        let root = dir.path();
        fs::create_dir_all(root.join("gradle/wrapper")).unwrap();
        fs::create_dir_all(root.join("app")).unwrap();
        fs::write(
            root.join("gradle/wrapper/gradle-wrapper.properties"),
            "distributionUrl=https\\://services.gradle.org/distributions/gradle-8.9-bin.zip\n",
        )
        .unwrap();
        fs::write(
            root.join("gradle/libs.versions.toml"),
            "[versions]\nagp = \"8.7.3\"\nkotlin = \"2.0.21\"\n[plugins]\nandroid-app = { id = \"com.android.application\", version.ref = \"agp\" }\n",
        )
        .unwrap();
        fs::write(
            root.join("app/build.gradle.kts"),
            "android {\n  compileSdk = 35\n  ndkVersion = \"28.0.12674087\"\n  defaultConfig {\n    minSdk = 24\n    targetSdk = 35\n  }\n}\n",
        )
        .unwrap();
        fs::write(root.join("local.properties"), "sdk.dir=/nonexistent/android-sdk\n").unwrap();

        let cfg = parse_project(root).unwrap();
        assert_eq!(cfg.gradle_version.as_deref(), Some("8.9"));
        assert_eq!(cfg.agp_version.as_deref(), Some("8.7.3"));
        assert_eq!(cfg.kotlin_version.as_deref(), Some("2.0.21"));
        assert_eq!(cfg.compile_sdk, Some(35));
        assert_eq!(cfg.target_sdk, Some(35));
        assert_eq!(cfg.min_sdk, Some(24));
        assert_eq!(cfg.ndk_version.as_deref(), Some("28.0.12674087"));
        assert_eq!(cfg.local_sdk_exists, Some(false));
    }

    #[test]
    fn detects_agp_gradle_jdk_and_platform_mismatches() {
        let machine = MachineEnv {
            java_home: Some("/jdk/21".into()),
            android_home: Some("/sdk".into()),
            jdks: vec![
                JdkInstallation {
                    version: "21.0.5".into(),
                    major: 21,
                    path: "/jdk/21".into(),
                    source: "JAVA_HOME".into(),
                    is_java_home: true,
                },
                JdkInstallation {
                    version: "17.0.12".into(),
                    major: 17,
                    path: "/jdk/17".into(),
                    source: "System JDK".into(),
                    is_java_home: false,
                },
            ],
            studios: vec![],
            sdks: vec![SdkInfo {
                root: "/sdk".into(),
                source: "ANDROID_HOME".into(),
                platforms: vec![34],
                build_tools: vec!["35.0.0".into()],
                ndks: vec!["26.3.11579264".into()],
            }],
        };

        // Case 1: AGP 8.7 + Gradle 8.5 (too old) + compileSdk 35 (missing) + NDK 26 (pre-16KB)
        let proj = ProjectConfig {
            root: "/proj".into(),
            gradle_version: Some("8.5".into()),
            agp_version: Some("8.7.0".into()),
            kotlin_version: None,
            compile_sdk: Some(35),
            target_sdk: Some(35),
            min_sdk: Some(24),
            ndk_version: Some("26.3.11579264".into()),
            local_sdk_dir: Some("/sdk".into()),
            local_sdk_exists: Some(true),
            modules_scanned: vec!["app".into()],
        };
        let findings = evaluate_findings(&machine, Some(&proj));
        assert!(findings.iter().any(|f| f.category == "gradle" && f.status == "error"));
        assert!(findings.iter().any(|f| f.category == "sdk" && f.status == "error" && f.suggestion.as_deref() == Some("sdkmanager \"platforms;android-35\"")));
        assert!(findings.iter().any(|f| f.category == "ndk" && f.status == "warn"));

        // Case 2: Gradle 7.6 + AGP 7.4 with JAVA_HOME=JDK 21 (exceeds max JDK 19) recommends installed JDK 17
        let legacy = ProjectConfig {
            root: "/legacy".into(),
            gradle_version: Some("7.6".into()),
            agp_version: Some("7.4.2".into()),
            kotlin_version: None,
            compile_sdk: Some(33),
            target_sdk: Some(33),
            min_sdk: Some(21),
            ndk_version: None,
            local_sdk_dir: Some("/sdk".into()),
            local_sdk_exists: Some(true),
            modules_scanned: vec!["app".into()],
        };
        let legacy_findings = evaluate_findings(&machine, Some(&legacy));
        let jdk_err = legacy_findings
            .iter()
            .find(|f| f.category == "jdk" && f.status == "error")
            .unwrap();
        assert!(jdk_err.suggestion.as_deref().unwrap().contains("/jdk/17"));
    }
}
