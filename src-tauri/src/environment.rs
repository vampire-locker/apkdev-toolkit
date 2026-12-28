//! Resolve and probe tools on demand. Only child processes receive the selected Java settings.
mod signer;
use crate::{command_log::format_command, i18n, paths::tool_path};
use regex::Regex;
pub use signer::SignerAlignment;
use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::env;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;
use wait_timeout::ChildExt;

#[derive(Debug)]
pub struct ToolError(pub String);
impl std::fmt::Display for ToolError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for ToolError {}

type Candidate = (PathBuf, &'static str);

struct Tool {
    path: PathBuf,
    detail: String,
}

#[derive(Default)]
pub struct Environment<'a> {
    log: Option<&'a (dyn Fn(&str) + Sync)>,
    tools: HashMap<String, Tool>,
}

fn expand(path: PathBuf) -> PathBuf {
    if let (Ok(tail), Some(home)) = (path.strip_prefix("~"), dirs::home_dir()) {
        return home.join(tail);
    }
    path
}

fn setting(name: &str) -> Option<PathBuf> {
    env::var_os(name)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .map(expand)
}

fn executable(name: &str) -> String {
    format!("{name}{}", env::consts::EXE_SUFFIX)
}

fn search_path() -> Vec<PathBuf> {
    env::split_paths(&env::var_os("PATH").unwrap_or_default())
        .filter(|path| path.is_absolute())
        .collect()
}

fn extension(path: &Path) -> String {
    path.extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase()
}

// Numeric ordering (36 > 9), with stable revisions before release candidates.
fn entries(base: &Path, prefix: &str) -> Vec<PathBuf> {
    let mut paths: Vec<_> = fs::read_dir(base)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().starts_with(prefix))
        .map(|entry| entry.path())
        .collect();
    paths.sort_by_cached_key(|path| {
        let name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_ascii_lowercase();
        let stable = !["rc", "beta", "alpha", "preview"]
            .iter()
            .any(|tag| name.contains(*tag));
        let numbers: Vec<_> = name
            .split(|c: char| !c.is_ascii_digit())
            .filter_map(|s| s.parse::<u32>().ok())
            .collect();
        Reverse((stable, numbers, name))
    });
    paths
}

fn project_sdk(cwd: &Path) -> Option<PathBuf> {
    let text = fs::read_to_string(cwd.join("local.properties")).ok()?;
    let unescape = Regex::new(r"\\([\\: =])").unwrap();
    for line in text.lines() {
        if let Some((key, value)) = line.split_once('=') {
            if key.trim() == "sdk.dir" && !value.trim().is_empty() {
                let raw = unescape.replace_all(value.trim(), "$1");
                return Some(cwd.join(expand(PathBuf::from(raw.as_ref()))));
            }
        }
    }
    None
}

fn studio_sdks(base: &Path, home: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for folder in entries(base, "AndroidStudio") {
        let Ok(xml) = fs::read_to_string(folder.join("options/jdk.table.xml")) else {
            continue;
        };
        let Ok(doc) = roxmltree::Document::parse(&xml) else {
            continue;
        };
        for entry in doc.descendants().filter(|n| n.has_tag_name("jdk")) {
            let get = |tag: &str| {
                entry
                    .children()
                    .find(|n| n.has_tag_name(tag))?
                    .attribute("value")
            };
            if get("type") == Some("Android SDK") {
                if let Some(value) = get("homePath").filter(|s| !s.is_empty()) {
                    found.push(expand(PathBuf::from(
                        value.replace("$USER_HOME$", &home.to_string_lossy()),
                    )));
                }
            }
        }
    }
    found
}

fn isolated_env() -> bool {
    env::var("APKDEV_ISOLATED_ENV")
        .is_ok_and(|v| matches!(v.trim(), "1" | "true" | "TRUE" | "yes"))
}

fn sdk_roots() -> Vec<Candidate> {
    if isolated_env() {
        return dirs::home_dir()
            .map(|home| {
                vec![
                    (home.join(".apkdev/tools"), "APKDev"),
                    (home.join(".apkdev"), "APKDev"),
                ]
            })
            .unwrap_or_default();
    }
    let mut roots = Vec::new();
    for var in ["ANDROID_HOME", "ANDROID_SDK_ROOT"] {
        if let Some(path) = setting(var) {
            roots.push((path, var));
        }
    }
    if let Some(path) = env::current_dir().ok().and_then(|cwd| project_sdk(&cwd)) {
        roots.push((path, "local.properties"));
    }
    for path in search_path() {
        if let Ok(adb) = path.join(executable("adb")).canonicalize() {
            if let Some(bin) = adb.parent().filter(|p| p.ends_with("platform-tools")) {
                if let Some(root) = bin.parent() {
                    roots.push((root.to_owned(), "adb 所在 SDK"));
                }
            }
        }
    }
    if let Some(home) = dirs::home_dir() {
        roots.push((home.join(".apkdev/tools"), "APKDev"));
        roots.push((home.join(".apkdev"), "APKDev"));
        let prefs = [
            home.join("Library/Application Support/Google"),
            setting("APPDATA")
                .unwrap_or_else(|| home.join("AppData/Roaming"))
                .join("Google"),
        ];
        for base in prefs {
            roots.extend(
                studio_sdks(&base, &home)
                    .into_iter()
                    .map(|p| (p, "Android Studio")),
            );
        }
        let local = setting("LOCALAPPDATA").unwrap_or_else(|| home.join("AppData/Local"));
        roots.push((local.join("Android/Sdk"), "Windows 默认 SDK"));
        roots.push((home.join("Library/Android/sdk"), "macOS 默认 SDK"));
        roots.push((home.join("Android/Sdk"), "默认 SDK"));
    }
    roots
}

fn java_homes() -> Vec<Candidate> {
    let mut homes = Vec::new();
    if let Some(home) = dirs::home_dir() {
        homes.push((home.join(".apkdev/runtime/java"), "APKDev"));
        homes.push((home.join(".apkdev/runtime/java/Contents/Home"), "APKDev"));
        if isolated_env() {
            return homes;
        }
        if cfg!(target_os = "macos") {
            for base in [PathBuf::from("/Applications"), home.join("Applications")] {
                for app in entries(&base, "Android Studio") {
                    homes.push((app.join("Contents/jbr/Contents/Home"), "Android Studio JBR"));
                }
            }
            for dir in [PathBuf::from("/Library"), home.join("Library")] {
                for jdk in entries(&dir.join("Java/JavaVirtualMachines"), "") {
                    homes.push((jdk.join("Contents/Home"), "已安装 JDK"));
                }
            }
            // Finder does not inherit the interactive shell's Homebrew PATH.
            for root in ["/opt/homebrew/opt", "/usr/local/opt"] {
                for jdk in entries(Path::new(root), "openjdk") {
                    homes.push((jdk.join("libexec/openjdk.jdk/Contents/Home"), "Homebrew"));
                }
            }
        }
    }
    if cfg!(windows) {
        for base in ["ProgramFiles", "LOCALAPPDATA"]
            .into_iter()
            .filter_map(setting)
        {
            homes.push((
                base.join("Android/Android Studio/jbr"),
                "Android Studio JBR",
            ));
            homes.push((
                base.join("Programs/Android Studio/jbr"),
                "Android Studio JBR",
            ));
            for vendor in ["Java", "Eclipse Adoptium", "Microsoft"] {
                for dir in entries(&base.join(vendor), "jdk") {
                    homes.push((dir, "已安装 JDK"));
                }
            }
        }
    }
    homes
}

fn apktool_folders() -> Vec<PathBuf> {
    if isolated_env() {
        return dirs::home_dir()
            .map(|home| vec![home.join(".apkdev/tools/apktool")])
            .unwrap_or_default();
    }
    let mut dirs = Vec::new();
    if let Ok(exe) = env::current_exe() {
        if let Some(base) = exe.parent() {
            dirs.push(base.join("tools"));
        }
    }
    if let Some(home) = dirs::home_dir() {
        dirs.push(home.join(".apkdev/tools/apktool"));
        dirs.push(home.join("bin"));
        if cfg!(windows) {
            dirs.push(home.join("scoop/apps/apktool/current"));
        }
    }
    if cfg!(windows) {
        dirs.push(setting("SystemRoot").unwrap_or_else(|| PathBuf::from("C:/Windows")));
        dirs.push(PathBuf::from("C:/apktool"));
    } else {
        dirs.push(PathBuf::from("/opt/homebrew/opt/apktool/libexec"));
        dirs.push(PathBuf::from("/usr/local/opt/apktool/libexec"));
        dirs.push(PathBuf::from("/usr/local/bin"));
    }
    dirs
}

// Do not run .bat/.cmd files. Use their companion JARs without shell argument expansion.
fn companion(dir: &Path, name: &str) -> PathBuf {
    dir.join(if name == "apksigner" {
        "lib/apksigner.jar"
    } else {
        "apktool.jar"
    })
}

fn candidates(name: &str) -> Vec<Candidate> {
    let mut paths = Vec::new();
    let exe = executable(name);
    let isolated = isolated_env();
    if !isolated {
        if name == "apktool" {
            if let Some(mut path) = setting("APKDEV_APKTOOL") {
                if cfg!(windows) && matches!(extension(&path).as_str(), "bat" | "cmd") {
                    path.set_file_name("apktool.jar");
                }
                return vec![(path, "APKDEV_APKTOOL")];
            }
        }
        if name == "java" {
            if let Some(home) = setting("JAVA_HOME") {
                paths.push((home.join("bin").join(&exe), "JAVA_HOME"));
            }
        }
        for dir in search_path() {
            let path = dir.join(&exe);
            // The macOS system launcher may open an installation prompt. Prefer real JVMs.
            if cfg!(target_os = "macos") && path == Path::new("/usr/bin/java") {
                continue;
            }
            paths.push((path, "PATH"));
            if cfg!(windows) && matches!(name, "apksigner" | "apktool") {
                paths.push((companion(&dir, name), "PATH"));
            }
        }
    }
    match name {
        "adb" => {
            for (root, source) in sdk_roots() {
                paths.push((root.join("platform-tools").join(&exe), source));
            }
            if !isolated {
                for prefix in ["/opt/homebrew/bin", "/usr/local/bin"] {
                    if cfg!(target_os = "macos") {
                        paths.push((Path::new(prefix).join("adb"), "Homebrew"));
                    }
                }
            }
        }
        "java" => {
            for (home, source) in java_homes() {
                paths.push((home.join("bin").join(&exe), source));
            }
        }
        "apktool" => {
            for dir in apktool_folders() {
                let source = if dir.ends_with(".apkdev/tools/apktool") {
                    "APKDev"
                } else {
                    "常用目录"
                };
                paths.push((dir.join("apktool.jar"), source));
                for jar in entries(&dir, "apktool")
                    .into_iter()
                    .filter(|p| extension(p) == "jar")
                {
                    paths.push((jar, source));
                }
            }
        }
        _ => {
            for (root, source) in sdk_roots() {
                for folder in entries(&root.join("build-tools"), "") {
                    paths.push((folder.join(&exe), source));
                    if name == "apksigner" {
                        paths.push((companion(&folder, name), source));
                    }
                }
            }
        }
    }
    paths
}

fn hint(name: &str) -> &'static str {
    match name {
        "adb" => i18n::tr(
            "可在运行环境一键安装 Android SDK Platform-Tools，或将 adb 加入 PATH。",
            "Install Android SDK Platform-Tools in Environment, or add adb to PATH.",
        ),
        "java" => i18n::tr(
            "可在运行环境一键安装 Java，或手动安装 JDK 17+ / 设置 JAVA_HOME。",
            "Install Java in Environment, install JDK 17+ manually, or set JAVA_HOME.",
        ),
        "apktool" => i18n::tr(
            "可在运行环境一键安装或导入本地 apktool.jar，也可放置到 ~/.apkdev/tools/apktool/。",
            "Install Apktool or import a local apktool.jar in Environment, or place it in ~/.apkdev/tools/apktool/.",
        ),
        _ => i18n::tr(
            "可在运行环境一键安装 Android Build-Tools，或在 SDK Manager 安装 35.0.0+。",
            "Install Android SDK Build-Tools 35.0.0+ in Environment or SDK Manager, or set ANDROID_HOME.",
        ),
    }
}

// sign --help is larger than a Windows pipe buffer. Drain both streams
// while waiting, rather than allowing a full pipe to block the child.
fn read_probe(
    mut stream: impl Read + Send + 'static,
) -> std::thread::JoinHandle<std::io::Result<Vec<u8>>> {
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes)?;
        Ok(bytes)
    })
}

pub(crate) fn probe_output(mut cmd: Command) -> Result<(std::process::ExitStatus, String), String> {
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|err| err.to_string())?;
    let stdout = read_probe(child.stdout.take().unwrap());
    let stderr = read_probe(child.stderr.take().unwrap());
    let status = match child.wait_timeout(Duration::from_secs(12)) {
        Ok(Some(status)) => status,
        result => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(result.err().map_or_else(
                || i18n::tr("探测超时", "Probe timed out").to_string(),
                |err| err.to_string(),
            ));
        }
    };
    let mut text = String::new();
    for stream in [stdout, stderr] {
        let bytes = stream
            .join()
            .map_err(|_| "读取工具输出失败")?
            .map_err(|err| err.to_string())?;
        text.push_str(&String::from_utf8_lossy(&bytes));
        text.push('\n');
    }
    Ok((status, text))
}

fn probe(env: &Environment, mut cmd: Command, name: &str) -> Result<String, String> {
    match name {
        "zipalign" => {}
        "java" => {
            cmd.arg("-version");
        }
        "apktool" => {
            cmd.arg("--version");
        }
        _ => {
            cmd.arg("version");
        }
    }
    env.trace(&cmd, "检测");
    let (status, text) = probe_output(cmd)?;
    let first = text.trim().lines().next().unwrap_or_default();
    if name == "zipalign" {
        // Running zipalign without arguments prints usage and exits nonzero.
        if text.contains("-P <pagesize_kb>") {
            return Ok(i18n::tr("支持 16 KB 对齐", "Supports 16 KB alignment").to_string());
        }
        return Err(i18n::tr("不支持 -P 16", "Does not support -P 16").to_string());
    }
    if !status.success() || first.is_empty() {
        return Err(format!("{status} {first}"));
    }
    if name == "java" {
        return text
            .lines()
            .find(|s| s.contains("version \""))
            .map(str::to_owned)
            .ok_or_else(|| i18n::tr("无法读取 Java 版本", "Unable to parse Java version").to_string());
    }
    Ok(first.to_owned())
}

fn java_major(version: &str) -> Option<u32> {
    let value = version.split_once("version \"")?.1;
    let value = value.strip_prefix("1.").unwrap_or(value);
    value
        .split(|c: char| !c.is_ascii_digit())
        .next()?
        .parse()
        .ok()
}

impl<'a> Environment<'a> {
    #[cfg(all(test, unix))]
    pub fn fake_adb(path: PathBuf) -> Self {
        let mut env = Self::default();
        env.fake_tool("adb", path);
        env
    }

    #[cfg(all(test, unix))]
    pub fn fake_tool(&mut self, name: &str, path: PathBuf) {
        self.tools.insert(
            name.into(),
            Tool {
                path,
                detail: "test".into(),
            },
        );
    }

    pub fn with_log(log: &'a (dyn Fn(&str) + Sync)) -> Self {
        Self {
            log: Some(log),
            ..Self::default()
        }
    }

    pub fn trace(&self, command: &Command, label: &str) {
        if let Some(log) = self.log {
            let localized = match label {
                "命令" => i18n::tr("命令", "CMD"),
                "检测" => i18n::tr("检测", "CHECK"),
                other => other,
            };
            log(&format!("[{localized}] {}", format_command(command)));
        }
    }

    pub fn new() -> Self {
        Self::default()
    }

    pub fn detail(&self, name: &str) -> String {
        self.tools
            .get(name)
            .map(|tool| tool.detail.clone())
            .unwrap_or_default()
    }

    fn command(&self, path: &Path) -> Result<Command, String> {
        let java = self.tools.get("java");
        let mut cmd = if extension(path) == "jar" {
            let mut cmd = Command::new(&java.ok_or_else(|| i18n::tr("缺少 Java", "Java is missing"))?.path);
            cmd.arg("-jar").arg(tool_path(path));
            cmd
        } else {
            Command::new(path)
        };
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
        }
        if let Some(java) = java {
            let actual = if cfg!(windows) {
                tool_path(&java.path)
            } else {
                java.path
                    .canonicalize()
                    .unwrap_or_else(|_| java.path.clone())
            };
            if let Some(bin) = actual.parent() {
                let path = env::join_paths(std::iter::once(bin.to_owned()).chain(search_path()))
                    .map_err(|err| err.to_string())?;
                cmd.env("PATH", path);
                if let Some(home) = bin
                    .parent()
                    .filter(|_| bin.ends_with("bin") && bin != Path::new("/usr/bin"))
                {
                    cmd.env("JAVA_HOME", home);
                } else {
                    cmd.env_remove("JAVA_HOME");
                }
            }
        }
        Ok(cmd)
    }

    pub fn require(&mut self, name: &str) -> Result<Command, ToolError> {
        self.resolve(name).map_err(ToolError)
    }

    fn resolve(&mut self, name: &str) -> Result<Command, String> {
        if let Some(tool) = self.tools.get(name) {
            return self.command(&tool.path);
        }
        match name {
            "apktool" | "apksigner" => {
                self.resolve("java")?;
            }
            "java" | "zipalign" | "aapt" | "adb" => {}
            _ => {
                return Err(i18n::tr_owned(
                    format!("不支持的工具 {name}"),
                    format!("Unsupported tool: {name}"),
                ))
            }
        }
        self.select(name, candidates(name))
    }

    fn select(&mut self, name: &str, paths: Vec<Candidate>) -> Result<Command, String> {
        let mut seen = HashSet::new();
        let mut failed = Vec::new();
        let mut selected = None;
        for (path, source) in paths {
            if source == "APKDEV_APKTOOL" && !path.is_file() {
                return Err(i18n::tr_owned(
                    format!("APKDEV_APKTOOL 指定的文件不存在，请修改或移除该变量。{}", path.display()),
                    format!("File specified by APKDEV_APKTOOL does not exist: {}", path.display()),
                ));
            }
            if !seen.insert(path.clone()) || !path.is_file() {
                continue;
            }
            match probe(self, self.command(&path)?, name) {
                Ok(version) => {
                    let legacy = name == "java" && java_major(&version).unwrap_or(0) < 17;
                    let sep = i18n::tr("，", ", ");
                    let detail = format!("{} [{source}{sep}{version}]", path.display());
                    if !legacy || selected.is_none() {
                        selected = Some(Tool { path, detail });
                    }
                    if !legacy {
                        break;
                    }
                }
                Err(error) => failed.push(format!("{} ({error})", path.display())),
            }
        }
        if let Some(tool) = selected {
            self.tools.insert(name.to_owned(), tool);
            return self.command(&self.tools[name].path);
        }
        let attempts = if failed.is_empty() {
            String::new()
        } else if i18n::is_en() {
            format!(" Tried: {}", failed.join(", "))
        } else {
            format!(" 已尝试 {}", failed.join("、"))
        };
        if i18n::is_en() {
            Err(format!("{name} is unavailable. {}{attempts}", hint(name)))
        } else {
            Err(format!("{name} 不可用。{}{attempts}", hint(name)))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn stable_build_tools_before_previews() {
        let base = tempdir().unwrap();
        for name in ["9.0.0", "36.0.0-rc1", "35.0.0"] {
            fs::create_dir(base.path().join(name)).unwrap();
        }
        let folders = entries(base.path(), "");
        assert!(folders[0].ends_with("35.0.0"));
        assert!(folders[1].ends_with("9.0.0"));
        assert!(folders[2].ends_with("36.0.0-rc1"));
    }

    #[test]
    fn sdk_from_properties_and_studio() {
        let root = tempdir().unwrap();
        let home = root.path();
        fs::write(home.join("local.properties"), r"sdk.dir = Android\ SDK").unwrap();
        assert_eq!(project_sdk(home), Some(home.join("Android SDK")));
        let dir = home.join("AndroidStudio2025.1/options");
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("jdk.table.xml"),
            r#"<application>
            <jdk><type value="JavaSDK"/><homePath value="ignored"/></jdk>
            <jdk><type value="Android SDK"/><homePath value="$USER_HOME$/custom"/></jdk>
            </application>"#,
        )
        .unwrap();
        assert_eq!(studio_sdks(home, home), vec![home.join("custom")]);
    }

    #[test]
    fn jars_use_selected_java_without_shell_or_global_changes() {
        let dir = tempdir().unwrap();
        let jdk = dir.path().join("Android Studio/jbr");
        let java = jdk.join("bin").join(executable("java"));
        let jar = companion(&dir.path().join("build tools"), "apksigner");
        let mut tools = Environment::new();
        tools.tools.insert(
            "java".into(),
            Tool {
                path: java.clone(),
                detail: "JBR".into(),
            },
        );
        let cmd = tools.command(&jar).unwrap();
        assert_eq!(cmd.get_program(), java.as_os_str());
        assert_eq!(
            cmd.get_args().collect::<Vec<_>>(),
            [std::ffi::OsStr::new("-jar"), jar.as_os_str()]
        );
        assert!(cmd
            .get_envs()
            .any(|(k, v)| k == "JAVA_HOME" && v == Some(jdk.as_os_str())));
        assert!(tools.require("other").is_err());
    }

    #[cfg(unix)]
    pub(super) fn mock_tool(dir: &Path, name: &str, script: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let path = dir.join(name);
        fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    #[cfg(unix)]
    #[test]
    fn falls_back_from_old_zipalign_and_caches_result() {
        let dir = tempdir().unwrap();
        let old = mock_tool(dir.path(), "old", "echo 'usage: zipalign [-p]' >&2; exit 1");
        let new = mock_tool(
            dir.path(),
            "new",
            "echo 'usage: zipalign [-P <pagesize_kb>]' >&2; exit 1",
        );
        let mut env = Environment::new();
        env.select("zipalign", vec![(old, "PATH"), (new.clone(), "SDK")])
            .unwrap();
        assert!(env.detail("zipalign").contains("16 KB"));
        assert_eq!(
            env.require("zipalign").unwrap().get_program(),
            new.as_os_str()
        );
    }

    #[cfg(unix)]
    #[test]
    fn prefers_java_17_or_newer() {
        let dir = tempdir().unwrap();
        let old = mock_tool(dir.path(), "java8", r#"echo 'java version "1.8.0"' >&2"#);
        let new = mock_tool(
            dir.path(),
            "java21",
            r#"echo 'openjdk version "21.0.10"' >&2"#,
        );
        assert_eq!(java_major(r#"java version "1.8.0""#), Some(8));
        let mut env = Environment::new();
        let cmd = env
            .select("java", vec![(old, "PATH"), (new.clone(), "JBR")])
            .unwrap();
        assert_eq!(cmd.get_program(), new.as_os_str());
        assert!(env.detail("java").contains("JBR"));
    }
}
