//! User-initiated, per-account installs. Only the pinned artifacts below are accepted
//! for automatic downloads; users can also manually import a local official package.
use crate::i18n::{tr, tr_owned};
use crate::proxy::{self, ProxyDirective};
use serde::Serialize;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use std::thread;
use std::time::{Duration, Instant};

const MAX_DOWNLOAD_ATTEMPTS: u8 = 3;

struct Package {
    url: &'static str,
    bytes: u64,
    digest: &'static str,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallProgress {
    pub name: String,
    pub stage: &'static str,
    pub downloaded: u64,
    pub total: u64,
    pub speed_bps: u64,
    pub attempt: u8,
    pub max_attempts: u8,
    pub message: String,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct InstallError {
    pub kind: &'static str,
    pub summary: String,
    pub detail: String,
}

impl InstallError {
    fn new(kind: &'static str, summary: impl Into<String>, detail: impl Into<String>) -> Self {
        Self {
            kind,
            summary: summary.into(),
            detail: detail.into(),
        }
    }

    fn cancelled() -> Self {
        Self::new(
            "cancelled",
            tr(
                "已取消下载，未改动本地环境。",
                "Download canceled. No local files were modified.",
            ),
            String::new(),
        )
    }
}

#[derive(Default)]
pub struct InstallState {
    active: Mutex<Option<Arc<AtomicBool>>>,
}

impl InstallState {
    pub fn is_active(&self) -> bool {
        self.active
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_some()
    }

    pub fn begin(&self) -> Result<Arc<AtomicBool>, InstallError> {
        let mut guard = self.active.lock().unwrap_or_else(|e| e.into_inner());
        if guard.is_some() {
            return Err(InstallError::new(
                "busy",
                tr(
                    "已有组件正在安装，请等待当前任务完成。",
                    "Another component installation is already in progress.",
                ),
                String::new(),
            ));
        }
        let flag = Arc::new(AtomicBool::new(false));
        *guard = Some(Arc::clone(&flag));
        Ok(flag)
    }

    pub fn cancel(&self) {
        if let Some(flag) = self
            .active
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
        {
            flag.store(true, Ordering::Relaxed);
        }
    }

    pub fn finish(&self, flag: &Arc<AtomicBool>) {
        let mut guard = self.active.lock().unwrap_or_else(|e| e.into_inner());
        if guard.as_ref().is_some_and(|cur| Arc::ptr_eq(cur, flag)) {
            *guard = None;
        }
    }
}

// Eclipse Adoptium release checksums, Apktool GitHub release digest, and Google's
// repository2-4.xml for build-tools;36.0.0 (Google publishes SHA-1 and length).
fn package(name: &str, os: &str, arch: &str) -> Option<Package> {
    let (url, bytes, digest) = match (name, os, arch) {
        ("java", "macos", "aarch64") => (
            "https://github.com/adoptium/temurin21-binaries/releases/download/jdk-21.0.13.1%2B2/OpenJDK21U-jre_aarch64_mac_hotspot_21.0.13.1_2.tar.gz",
            47_946_379,
            "848feb1906c7de79de4f8391636042193fbd46eff86e26299506c4656f62c260",
        ),
        ("java", "macos", "x86_64") => (
            "https://github.com/adoptium/temurin21-binaries/releases/download/jdk-21.0.13.1%2B2/OpenJDK21U-jre_x64_mac_hotspot_21.0.13.1_2.tar.gz",
            41_907_486,
            "10cee6ba4cd83fd4613a3f0bb3ef9dddd68c68d5f3ccfcc7e456707c9e1eafe0",
        ),
        ("java", "windows", "x86_64") => (
            "https://github.com/adoptium/temurin21-binaries/releases/download/jdk-21.0.13.1%2B2/OpenJDK21U-jre_x64_windows_hotspot_21.0.13.1_2.zip",
            49_108_427,
            "e15ee1e54a5a3b38027a09cedfa87bc3348d7dd3ce50866dd3d9671d7fffc6c1",
        ),
        ("apktool", "macos" | "windows", _) => (
            "https://github.com/iBotPeaches/Apktool/releases/download/v3.0.3/apktool_3.0.3.jar",
            15_478_013,
            "dbf930b076c6b9be08d57c449cacefc3bdd6b71ebd59b3066fc0e1f5b14f9423",
        ),
        ("platform-tools", "macos", "aarch64" | "x86_64") => (
            "https://dl.google.com/android/repository/platform-tools_r37.0.3-darwin.zip",
            16_597_626, "d48920e2650321710b4d15d3acd9e277d59cd55b",
        ),
        ("platform-tools", "windows", "x86_64") => (
            "https://dl.google.com/android/repository/platform-tools_r37.0.3-win.zip",
            8_188_601, "7fea85bc18d0480bc81d3603952d666f49496e5a",
        ),
        ("build-tools", "macos", "aarch64" | "x86_64") => (
            "https://dl.google.com/android/repository/build-tools_r36_macosx.zip",
            79_121_749,
            "199ae0047ee61e842f8ee0c6d3918e44fb9a1f83",
        ),
        ("build-tools", "windows", "x86_64") => (
            "https://dl.google.com/android/repository/build-tools_r36_windows.zip",
            58_699_878,
            "f16ccffd34de8790dede813a6c7d8e2c11a27b50",
        ),
        _ => return None,
    };
    Some(Package { url, bytes, digest })
}

pub fn component_download_page(name: &str) -> Result<&'static str, String> {
    match name {
        "java" => Ok("https://github.com/adoptium/temurin21-binaries/releases/tag/jdk-21.0.13.1%2B2"),
        "apktool" => Ok("https://github.com/iBotPeaches/Apktool/releases/tag/v3.0.3"),
        "platform-tools" => Ok("https://developer.android.com/tools/releases/platform-tools"),
        "build-tools" => Ok("https://developer.android.com/tools/releases/build-tools"),
        _ => Err(tr("不支持该组件", "Unsupported component.").into()),
    }
}

fn component_meta(name: &str) -> Option<(&'static str, &'static str)> {
    match name {
        "java" => Some(("runtime/java", "Java")),
        "apktool" => Some(("tools/apktool/apktool.jar", "Apktool")),
        "platform-tools" => Some(("tools/platform-tools", "Android Platform-Tools")),
        "build-tools" => Some(("tools/build-tools/36.0.0", "Android Build-Tools")),
        _ => None,
    }
}

pub(crate) fn system_tool(name: &str) -> Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
        let mut command = Command::new(
            Path::new(&root)
                .join("System32")
                .join(format!("{name}.exe")),
        );
        command.creation_flags(0x08000000); // CREATE_NO_WINDOW
        command
    }
    #[cfg(not(windows))]
    Command::new(Path::new("/usr/bin").join(name))
}

fn run(command: &mut Command) -> Result<String, String> {
    let tool = command.get_program().to_string_lossy().into_owned();
    let out = command.output().map_err(|e| {
        tr_owned(
            format!("无法执行 {tool}，{e}"),
            format!("Unable to run {tool}: {e}"),
        )
    })?;
    if !out.status.success() {
        return Err(tr_owned(
            format!(
                "{tool} 执行失败（{}） {}",
                out.status,
                String::from_utf8_lossy(&out.stderr).trim()
            ),
            format!(
                "{tool} failed ({}): {}",
                out.status,
                String::from_utf8_lossy(&out.stderr).trim()
            ),
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn is_retryable_curl_exit(code: Option<i32>) -> bool {
    matches!(code, Some(7 | 18 | 28 | 33 | 35 | 52 | 55 | 56 | 92))
}

fn proxy_curl_args(directive: &ProxyDirective) -> Vec<String> {
    match directive {
        ProxyDirective::Bypass => vec!["--noproxy".into(), "*".into()],
        ProxyDirective::Use(url) => vec!["--proxy".into(), url.clone()],
        ProxyDirective::InheritEnv => Vec::new(),
    }
}

fn classify_curl_failure(
    label: &str,
    url: &str,
    code: Option<i32>,
    stderr: &str,
    used_proxy: bool,
) -> InstallError {
    let detail = match code {
        Some(c) if !stderr.trim().is_empty() => format!("curl (exit {c}): {}", stderr.trim()),
        Some(c) => format!("curl (exit {c})"),
        None => stderr.trim().to_owned(),
    };
    let lower = stderr.to_ascii_lowercase();
    let is_github = proxy::endpoint_host(url)
        .is_some_and(|h| h.eq_ignore_ascii_case("github.com") || h.ends_with(".github.com"));

    if matches!(code, Some(5))
        || (used_proxy
            && (matches!(code, Some(7 | 56))
                || lower.contains("proxy")
                || lower.contains("connect tunnel failed")))
    {
        return InstallError::new(
            "proxy",
            tr_owned(
                format!("无法通过当前代理下载 {label}。请确认代理软件已启动，或在「网络代理设置」中调整代理配置后重试。"),
                format!("Unable to download {label} through the configured proxy. Make sure your proxy app is running or update Network Proxy settings and retry."),
            ),
            detail,
        );
    }

    if matches!(code, Some(6)) {
        return InstallError::new(
            "network",
            tr_owned(
                format!("下载 {label} 时无法解析服务器地址，请检查网络连接或「网络代理设置」后重试。"),
                format!("Could not resolve the download host for {label}. Check your internet connection or Network Proxy settings and retry."),
            ),
            detail,
        );
    }

    if matches!(code, Some(7 | 18 | 28 | 35 | 52 | 55 | 56 | 92)) {
        let summary = if is_github {
            tr_owned(
                format!("从 GitHub 下载 {label} 连接超时或被中断。建议开启系统代理或在「网络代理设置」中配置代理后重试，也可浏览器下载后点击「导入本地文件」。"),
                format!("Downloading {label} from GitHub timed out or was interrupted. Enable a proxy in Network Proxy settings and retry, or download it in your browser and click Import Local File."),
            )
        } else {
            tr_owned(
                format!("下载 {label} 时网络连接超时或被中断。请检查网络或「网络代理设置」后重试，也可手动下载后点击「导入本地文件」。"),
                format!("Network connection timed out or was interrupted while downloading {label}. Check your connection or Network Proxy settings and retry, or import a manually downloaded package."),
            )
        };
        return InstallError::new("network", summary, detail);
    }

    if matches!(code, Some(22 | 63)) {
        return InstallError::new(
            "network",
            tr_owned(
                format!("下载 {label} 时服务器返回异常响应。请稍后重试，或手动下载官方文件后点击「导入本地文件」。"),
                format!("The download server returned an unexpected response for {label}. Retry later or import the official package manually."),
            ),
            detail,
        );
    }

    InstallError::new(
        "network",
        tr_owned(
            format!("下载 {label} 失败。请检查网络或「网络代理设置」后重试，也可手动下载后点击「导入本地文件」。"),
            format!("Failed to download {label}. Check your network or Network Proxy settings and retry, or import a local package."),
        ),
        detail,
    )
}

fn verify(file: &Path, pkg: &Package) -> Result<(), InstallError> {
    let actual_len = fs::metadata(file)
        .map_err(|e| InstallError::new("other", e.to_string(), e.to_string()))?
        .len();
    if actual_len != pkg.bytes {
        return Err(InstallError::new(
            "verify",
            tr(
                "下载文件不完整，未执行安装。请点击「重试」，或手动下载后导入本地文件。",
                "Downloaded file is incomplete and was not installed. Retry or import a manually downloaded file.",
            ),
            format!("expected {} bytes, got {actual_len} bytes", pkg.bytes),
        ));
    }
    let sha256 = pkg.digest.len() == 64;
    #[cfg(windows)]
    let output = run(system_tool("certutil")
        .arg("-hashfile")
        .arg(file)
        .arg(if sha256 { "SHA256" } else { "SHA1" }))
    .map_err(|e| InstallError::new("verify", e.clone(), e))?;
    #[cfg(not(windows))]
    let output = run(system_tool("openssl")
        .args(["dgst", if sha256 { "-sha256" } else { "-sha1" }, "-r"])
        .arg(file))
    .map_err(|e| InstallError::new("verify", e.clone(), e))?;
    // Accept only the digest field, never a word from the printed filename.
    #[cfg(windows)]
    let digest = output.lines().nth(1).unwrap_or_default().trim();
    #[cfg(not(windows))]
    let digest = output.split_whitespace().next().unwrap_or_default();
    if !digest.eq_ignore_ascii_case(pkg.digest) {
        return Err(InstallError::new(
            "verify",
            tr(
                "下载文件校验未通过（可能因网络异常导致损坏），未安装组件。请重试或手动下载后导入。",
                "Downloaded file checksum mismatch (the transfer may have been corrupted). Retry or import a local file.",
            ),
            format!("expected digest {}, got {digest}", pkg.digest),
        ));
    }
    Ok(())
}

fn unpack(file: &Path, dir: &Path, name: &str) -> Result<PathBuf, InstallError> {
    fs::create_dir(dir)
        .map_err(|e| InstallError::new("other", e.to_string(), e.to_string()))?;
    // macOS and Windows 10 1803+ include bsdtar, which also handles zip files.
    run(system_tool("tar").arg("-xf").arg(file).arg("-C").arg(dir)).map_err(|e| {
        InstallError::new(
            "invalid_file",
            tr(
                "无法解压该安装包，请确认文件完整且为官方压缩包。",
                "Unable to extract the archive. Please make sure the file is intact and from the official release.",
            ),
            e,
        )
    })?;
    let required: &[&str] = match (name, cfg!(windows)) {
        ("platform-tools", true) => &["adb.exe", "AdbWinApi.dll", "AdbWinUsbApi.dll"],
        ("platform-tools", false) => &["adb"],
        ("java", true) => &["bin/java.exe"],
        ("java", false) => &["Contents/Home/bin/java"],
        (_, true) => &["aapt.exe", "zipalign.exe", "lib/apksigner.jar"],
        (_, false) => &["aapt", "zipalign", "apksigner", "lib/apksigner.jar"],
    };
    if required.iter().all(|path| dir.join(path).is_file()) {
        return Ok(dir.to_owned());
    }
    for entry in
        fs::read_dir(dir).map_err(|e| InstallError::new("other", e.to_string(), e.to_string()))?
    {
        let root = entry
            .map_err(|e| InstallError::new("other", e.to_string(), e.to_string()))?
            .path();
        if root.is_dir() && required.iter().all(|path| root.join(path).is_file()) {
            return Ok(root);
        }
    }
    Err(InstallError::new(
        "invalid_file",
        tr(
            "安装包中缺少必要的组件文件，请确认下载的是对应当前系统的官方版本。",
            "The package is missing required files. Please verify it matches your operating system and architecture.",
        ),
        format!("missing one of: {}", required.join(", ")),
    ))
}

fn download_with_progress(
    name: &str,
    label: &str,
    pkg: &Package,
    file: &Path,
    cancelled: &AtomicBool,
    on_progress: &dyn Fn(InstallProgress),
) -> Result<(), InstallError> {
    let directive = proxy::resolve_for_request("global", false, pkg.url);
    let used_proxy = matches!(directive, ProxyDirective::Use(_));
    let proxy_args = proxy_curl_args(&directive);

    let mut attempt: u8 = 1;
    let mut resume = false;
    let mut force_http11 = false;

    loop {
        if cancelled.load(Ordering::Relaxed) {
            return Err(InstallError::cancelled());
        }
        let existing_bytes = if resume {
            fs::metadata(file).map(|m| m.len()).unwrap_or(0)
        } else {
            let _ = fs::remove_file(file);
            0
        };
        if existing_bytes >= pkg.bytes {
            let _ = fs::remove_file(file);
            resume = false;
        }

        let mut cmd = system_tool("curl");
        cmd.args([
            "--disable",
            "--fail",
            "--silent",
            "--show-error",
            "--location",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--connect-timeout",
            "25",
            "--max-time",
            "600",
            "--speed-limit",
            "1024",
            "--speed-time",
            "30",
            "--max-filesize",
        ])
        .arg(pkg.bytes.to_string());
        cmd.args(&proxy_args);
        if force_http11 {
            cmd.arg("--http1.1");
        }
        if resume && existing_bytes > 0 && existing_bytes < pkg.bytes {
            cmd.args(["-C", "-"]);
        }
        cmd.arg("--output")
            .arg(file)
            .arg(pkg.url)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());

        on_progress(InstallProgress {
            name: name.to_owned(),
            stage: "downloading",
            downloaded: existing_bytes.min(pkg.bytes),
            total: pkg.bytes,
            speed_bps: 0,
            attempt,
            max_attempts: MAX_DOWNLOAD_ATTEMPTS,
            message: tr_owned(
                format!("正在下载 {label}…"),
                format!("Downloading {label}…"),
            ),
        });

        let mut child = cmd.spawn().map_err(|e| {
            InstallError::new(
                "other",
                tr_owned(
                    format!("无法启动下载工具 curl：{e}"),
                    format!("Unable to start curl: {e}"),
                ),
                e.to_string(),
            )
        })?;

        let stderr_handle = child.stderr.take().map(|mut pipe| {
            thread::spawn(move || {
                let mut buf = Vec::new();
                let _ = pipe.read_to_end(&mut buf);
                String::from_utf8_lossy(&buf).into_owned()
            })
        });

        let mut last_bytes = existing_bytes;
        let mut last_tick = Instant::now();
        let mut smoothed_speed: f64 = 0.0;

        let status = loop {
            if cancelled.load(Ordering::Relaxed) {
                let _ = child.kill();
                let _ = child.wait();
                if let Some(handle) = stderr_handle {
                    let _ = handle.join();
                }
                return Err(InstallError::cancelled());
            }
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) => {
                    thread::sleep(Duration::from_millis(160));
                    let current = fs::metadata(file).map(|m| m.len()).unwrap_or(last_bytes);
                    let elapsed = last_tick.elapsed().as_secs_f64();
                    if elapsed >= 0.15 {
                        let delta = current.saturating_sub(last_bytes) as f64;
                        let instant = delta / elapsed;
                        smoothed_speed = if smoothed_speed == 0.0 {
                            instant
                        } else {
                            smoothed_speed * 0.65 + instant * 0.35
                        };
                        last_bytes = current;
                        last_tick = Instant::now();
                        on_progress(InstallProgress {
                            name: name.to_owned(),
                            stage: "downloading",
                            downloaded: current.min(pkg.bytes),
                            total: pkg.bytes,
                            speed_bps: smoothed_speed.max(0.0) as u64,
                            attempt,
                            max_attempts: MAX_DOWNLOAD_ATTEMPTS,
                            message: tr_owned(
                                format!("正在下载 {label}…"),
                                format!("Downloading {label}…"),
                            ),
                        });
                    }
                }
                Err(e) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(InstallError::new("other", e.to_string(), e.to_string()));
                }
            }
        };

        let stderr = stderr_handle
            .and_then(|h| h.join().ok())
            .unwrap_or_default();

        if status.success() {
            on_progress(InstallProgress {
                name: name.to_owned(),
                stage: "downloading",
                downloaded: pkg.bytes,
                total: pkg.bytes,
                speed_bps: 0,
                attempt,
                max_attempts: MAX_DOWNLOAD_ATTEMPTS,
                message: tr_owned(
                    format!("{label} 下载完成"),
                    format!("Downloaded {label}"),
                ),
            });
            return Ok(());
        }

        let code = status.code();
        if attempt < MAX_DOWNLOAD_ATTEMPTS && (is_retryable_curl_exit(code) || (resume && code == Some(63))) {
            let partial = fs::metadata(file).map(|m| m.len()).unwrap_or(0);
            if matches!(code, Some(33 | 63)) {
                let _ = fs::remove_file(file);
                resume = false;
            } else {
                resume = partial > 0 && partial < pkg.bytes;
            }
            force_http11 = true;
            attempt += 1;
            on_progress(InstallProgress {
                name: name.to_owned(),
                stage: "retrying",
                downloaded: if resume { partial.min(pkg.bytes) } else { 0 },
                total: pkg.bytes,
                speed_bps: 0,
                attempt,
                max_attempts: MAX_DOWNLOAD_ATTEMPTS,
                message: tr_owned(
                    format!("连接波动，正在进行第 {attempt}/{MAX_DOWNLOAD_ATTEMPTS} 次尝试…"),
                    format!("Connection interrupted; retrying ({attempt}/{MAX_DOWNLOAD_ATTEMPTS})…"),
                ),
            });
            let backoff_ms = if attempt == 2 { 1200 } else { 2500 };
            for _ in 0..(backoff_ms / 100) {
                if cancelled.load(Ordering::Relaxed) {
                    return Err(InstallError::cancelled());
                }
                thread::sleep(Duration::from_millis(100));
            }
            continue;
        }

        return Err(classify_curl_failure(label, pkg.url, code, &stderr, used_proxy));
    }
}

fn install_at(
    name: &str,
    label: &str,
    pkg: &Package,
    dest: &Path,
    cancelled: &AtomicBool,
    on_progress: &dyn Fn(InstallProgress),
) -> Result<(), InstallError> {
    if dest.symlink_metadata().is_ok() {
        return Err(InstallError::new(
            "exists",
            tr_owned(
                format!("目标位置已存在 {label}，为防止覆盖未执行安装。请点击「重新检测」确认状态。"),
                format!("{label} already exists at destination and was not overwritten. Click Re-check to verify."),
            ),
            dest.display().to_string(),
        ));
    }
    if cancelled.load(Ordering::Relaxed) {
        return Err(InstallError::cancelled());
    }
    let parent = dest.parent().ok_or_else(|| {
        InstallError::new(
            "other",
            tr("安装目录无效", "Invalid installation directory."),
            dest.display().to_string(),
        )
    })?;
    fs::create_dir_all(parent)
        .map_err(|e| InstallError::new("other", e.to_string(), e.to_string()))?;
    let work = tempfile::tempdir_in(parent)
        .map_err(|e| InstallError::new("other", e.to_string(), e.to_string()))?;
    let file = work.path().join("download");

    download_with_progress(name, label, pkg, &file, cancelled, on_progress)?;

    if cancelled.load(Ordering::Relaxed) {
        return Err(InstallError::cancelled());
    }
    on_progress(InstallProgress {
        name: name.to_owned(),
        stage: "verifying",
        downloaded: pkg.bytes,
        total: pkg.bytes,
        speed_bps: 0,
        attempt: 1,
        max_attempts: MAX_DOWNLOAD_ATTEMPTS,
        message: tr("正在校验文件完整性…", "Verifying file checksum…").into(),
    });
    verify(&file, pkg)?;

    if cancelled.load(Ordering::Relaxed) {
        return Err(InstallError::cancelled());
    }
    let publish = if name == "apktool" {
        tempfile::TempPath::try_from_path(file)
            .and_then(|tmp| tmp.persist_noclobber(dest).map_err(|e| e.error))
    } else {
        on_progress(InstallProgress {
            name: name.to_owned(),
            stage: "extracting",
            downloaded: pkg.bytes,
            total: pkg.bytes,
            speed_bps: 0,
            attempt: 1,
            max_attempts: MAX_DOWNLOAD_ATTEMPTS,
            message: tr("正在解压组件…", "Extracting component…").into(),
        });
        let root = unpack(&file, &work.path().join("expanded"), name)?;
        fs::rename(root, dest)
    };
    publish.map_err(|e| {
        InstallError::new(
            "other",
            tr_owned(
                format!("无法写入安装目录，请检查目录权限后重试。"),
                format!("Unable to write to installation directory. Check permissions and retry."),
            ),
            format!("{}: {e}", dest.display()),
        )
    })?;

    on_progress(InstallProgress {
        name: name.to_owned(),
        stage: "done",
        downloaded: pkg.bytes,
        total: pkg.bytes,
        speed_bps: 0,
        attempt: 1,
        max_attempts: MAX_DOWNLOAD_ATTEMPTS,
        message: tr_owned(
            format!("{label} 已安装，正在验证可用性…"),
            format!("{label} installed. Verifying availability…"),
        ),
    });
    Ok(())
}

pub fn install(
    name: &str,
    accepted_android_license: bool,
    cancelled: &AtomicBool,
    on_progress: &dyn Fn(InstallProgress),
) -> Result<(), InstallError> {
    if matches!(name, "platform-tools" | "build-tools") && !accepted_android_license {
        return Err(InstallError::new(
            "license",
            tr(
                "请先阅读并同意 Android SDK 许可协议。",
                "Please read and accept the Android SDK License Agreement first.",
            ),
            String::new(),
        ));
    }
    let (relative, label) = component_meta(name).ok_or_else(|| {
        InstallError::new("other", tr("不支持该组件", "Unsupported component."), name)
    })?;
    let pkg = package(name, std::env::consts::OS, std::env::consts::ARCH).ok_or_else(|| {
        InstallError::new(
            "other",
            tr_owned(
                format!("当前系统架构暂不支持自动下载 {label}，请手动安装或导入本地文件。"),
                format!("Automatic download for {label} is not supported on this OS/arch. Please install manually or import a local package."),
            ),
            format!("{}/{}", std::env::consts::OS, std::env::consts::ARCH),
        )
    })?;
    let dest = dirs::home_dir()
        .ok_or_else(|| {
            InstallError::new(
                "other",
                tr("无法定位用户目录", "Unable to determine user home directory."),
                String::new(),
            )
        })?
        .join(".apkdev")
        .join(relative);
    install_at(name, label, &pkg, &dest, cancelled, on_progress)
}

fn validate_apktool_jar(source: &Path) -> Result<(), InstallError> {
    let meta = fs::metadata(source).map_err(|e| {
        InstallError::new(
            "invalid_file",
            tr("无法读取所选文件。", "Unable to read the selected file."),
            e.to_string(),
        )
    })?;
    if !meta.is_file() || meta.len() < 100_000 || meta.len() > 128 * 1024 * 1024 {
        return Err(InstallError::new(
            "invalid_file",
            tr(
                "所选文件大小异常，请确认选择的是官方 apktool_*.jar 文件。",
                "Unexpected file size. Please select an official apktool_*.jar file.",
            ),
            format!("size = {} bytes", meta.len()),
        ));
    }
    let archive = crate::apk_zip::read_archive(source).map_err(|e| {
        InstallError::new(
            "invalid_file",
            tr(
                "所选文件不是有效的 JAR 文件，请重新下载后导入。",
                "The selected file is not a valid JAR archive. Please re-download and try again.",
            ),
            e,
        )
    })?;
    let has_manifest = archive
        .entries
        .iter()
        .any(|e| e.path.eq_ignore_ascii_case("META-INF/MANIFEST.MF"));
    let has_apktool = archive
        .entries
        .iter()
        .any(|e| e.path.starts_with("brut/apktool/"));
    if !has_manifest || !has_apktool {
        return Err(InstallError::new(
            "invalid_file",
            tr(
                "所选 JAR 文件不包含 Apktool 主程序，请确认选择的是 apktool_*.jar。",
                "The selected JAR does not appear to be Apktool. Please select an official apktool_*.jar file.",
            ),
            String::new(),
        ));
    }
    Ok(())
}

fn import_local_at(name: &str, label: &str, source: &Path, dest: &Path) -> Result<(), InstallError> {
    if !source.is_file() {
        return Err(InstallError::new(
            "invalid_file",
            tr("所选路径不是有效文件。", "The selected path is not a valid file."),
            source.display().to_string(),
        ));
    }
    let parent = dest.parent().ok_or_else(|| {
        InstallError::new(
            "other",
            tr("安装目录无效", "Invalid installation directory."),
            dest.display().to_string(),
        )
    })?;
    fs::create_dir_all(parent)
        .map_err(|e| InstallError::new("other", e.to_string(), e.to_string()))?;
    let work = tempfile::tempdir_in(parent)
        .map_err(|e| InstallError::new("other", e.to_string(), e.to_string()))?;

    if name == "apktool" {
        validate_apktool_jar(source)?;
        let staged = work.path().join("apktool.jar");
        fs::copy(source, &staged).map_err(|e| {
            InstallError::new(
                "other",
                tr("无法复制所选文件到安装目录。", "Unable to copy the selected file."),
                e.to_string(),
            )
        })?;
        if dest.is_file() {
            let _ = fs::remove_file(dest);
        }
        fs::rename(&staged, dest).map_err(|e| {
            InstallError::new(
                "other",
                tr_owned(
                    format!("无法保存 {label} 到安装目录，请检查权限。"),
                    format!("Unable to save {label} to the installation directory."),
                ),
                format!("{}: {e}", dest.display()),
            )
        })?;
        return Ok(());
    }

    let extracted = unpack(source, &work.path().join("expanded"), name)?;
    if dest.symlink_metadata().is_ok() {
        return Err(InstallError::new(
            "exists",
            tr_owned(
                format!("目标位置已存在 {label}，为防止覆盖未执行导入。请点击「重新检测」确认状态。"),
                format!("{label} already exists at destination and was not overwritten. Click Re-check to verify."),
            ),
            dest.display().to_string(),
        ));
    }
    fs::rename(extracted, dest).map_err(|e| {
        InstallError::new(
            "other",
            tr_owned(
                format!("无法保存 {label} 到安装目录，请检查权限。"),
                format!("Unable to install {label} to destination."),
            ),
            format!("{}: {e}", dest.display()),
        )
    })?;
    Ok(())
}

pub fn import_local(name: &str, source: &Path) -> Result<(), InstallError> {
    let (relative, label) = component_meta(name).ok_or_else(|| {
        InstallError::new("other", tr("不支持该组件", "Unsupported component."), name)
    })?;
    let dest = dirs::home_dir()
        .ok_or_else(|| {
            InstallError::new(
                "other",
                tr("无法定位用户目录", "Unable to determine user home directory."),
                String::new(),
            )
        })?
        .join(".apkdev")
        .join(relative);
    import_local_at(name, label, source, &dest)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apk_zip::test_util::build_zip;

    #[test]
    fn rejects_unapproved_sdk_and_unknown_names_before_installation() {
        let cancel = AtomicBool::new(false);
        for name in [
            "build-tools",
            "platform-tools",
            "../java",
            "https://example.org",
        ] {
            assert!(install(name, false, &cancel, &|_| panic!("不得启动下载")).is_err());
        }
        assert!(package("java", "windows", "x86").is_none());
    }

    #[test]
    fn refuses_existing_destination_without_network_access() {
        let work = tempfile::tempdir().unwrap();
        let dest = work.path().join("apktool.jar");
        fs::write(&dest, b"user").unwrap();
        let pkg = package("apktool", "macos", "aarch64").unwrap();
        let cancel = AtomicBool::new(false);
        let err = install_at(
            "apktool",
            "Apktool",
            &pkg,
            &dest,
            &cancel,
            &|_| panic!("不得启动下载"),
        )
        .unwrap_err();
        assert_eq!(err.kind, "exists");
        assert_eq!(fs::read(dest).unwrap(), b"user");
    }

    #[test]
    fn cancellation_stops_install_before_download() {
        let work = tempfile::tempdir().unwrap();
        let dest = work.path().join("apktool.jar");
        let pkg = package("apktool", "macos", "aarch64").unwrap();
        let cancel = AtomicBool::new(true);
        let err = install_at(
            "apktool",
            "Apktool",
            &pkg,
            &dest,
            &cancel,
            &|_| panic!("取消后不得启动下载"),
        )
        .unwrap_err();
        assert_eq!(err.kind, "cancelled");
        assert!(!dest.exists());
    }

    #[test]
    fn checks_both_length_and_digest() {
        let work = tempfile::tempdir().unwrap();
        let file = work.path().join("下载 文件");
        fs::write(&file, b"abc").unwrap();
        for digest in [
            "a9993e364706816aba3e25717850c26c9cd0d89d",
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        ] {
            let pkg = Package {
                url: "",
                bytes: 3,
                digest,
            };
            verify(&file, &pkg).unwrap();
        }
        let pkg = Package {
            url: "",
            bytes: 3,
            digest: "a9993e364706816aba3e25717850c26c9cd0d89d",
        };
        fs::write(&file, b"abd").unwrap();
        assert_eq!(verify(&file, &pkg).unwrap_err().kind, "verify");
        fs::write(&file, b"ab").unwrap();
        assert_eq!(verify(&file, &pkg).unwrap_err().kind, "verify");
    }

    #[test]
    fn classifies_curl_errors_and_proxy_directives() {
        let github_reset = classify_curl_failure(
            "Apktool",
            "https://github.com/iBotPeaches/Apktool/releases/download/v3.0.3/apktool_3.0.3.jar",
            Some(56),
            "curl: (56) Failure when receiving data from the peer",
            false,
        );
        assert_eq!(github_reset.kind, "network");
        assert!(github_reset.summary.contains("GitHub"));
        assert!(github_reset.detail.contains("56"));

        let proxy_fail = classify_curl_failure(
            "Apktool",
            "https://github.com/iBotPeaches/Apktool/releases/download/v3.0.3/apktool_3.0.3.jar",
            Some(7),
            "Failed to connect to 127.0.0.1 port 7890",
            true,
        );
        assert_eq!(proxy_fail.kind, "proxy");

        assert!(is_retryable_curl_exit(Some(28)));
        assert!(is_retryable_curl_exit(Some(56)));
        assert!(!is_retryable_curl_exit(Some(22)));

        assert_eq!(
            proxy_curl_args(&ProxyDirective::Use("http://127.0.0.1:7890".into())),
            vec!["--proxy", "http://127.0.0.1:7890"]
        );
        assert_eq!(
            proxy_curl_args(&ProxyDirective::Bypass),
            vec!["--noproxy", "*"]
        );
        assert!(proxy_curl_args(&ProxyDirective::InheritEnv).is_empty());
    }

    #[test]
    fn imports_valid_apktool_jar_and_rejects_corrupt_files() {
        let work = tempfile::tempdir().unwrap();
        let bad = work.path().join("not-a-jar.jar");
        fs::write(&bad, vec![b'x'; 200_000]).unwrap();
        let dest = work.path().join("tools/apktool/apktool.jar");
        assert_eq!(
            import_local_at("apktool", "Apktool", &bad, &dest)
                .unwrap_err()
                .kind,
            "invalid_file"
        );
        assert!(!dest.exists());

        let wrong_jar = work.path().join("other.jar");
        let filler = vec![b'A'; 120_000];
        fs::write(
            &wrong_jar,
            build_zip(&[
                ("META-INF/MANIFEST.MF", b"Manifest-Version: 1.0\n", false),
                ("com/example/Main.class", &filler, false),
            ]),
        )
        .unwrap();
        assert_eq!(
            import_local_at("apktool", "Apktool", &wrong_jar, &dest)
                .unwrap_err()
                .kind,
            "invalid_file"
        );

        let good_jar = work.path().join("apktool_3.0.3.jar");
        fs::write(
            &good_jar,
            build_zip(&[
                ("META-INF/MANIFEST.MF", b"Manifest-Version: 1.0\n", false),
                ("brut/apktool/Main.class", &filler, false),
            ]),
        )
        .unwrap();
        import_local_at("apktool", "Apktool", &good_jar, &dest).unwrap();
        assert!(dest.is_file());
        assert_eq!(fs::read(&dest).unwrap(), fs::read(&good_jar).unwrap());
    }
}
