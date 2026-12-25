//! User-initiated, per-account installs. Only the pinned artifacts below are accepted.
use crate::i18n::{tr, tr_owned};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

struct Package {
    url: &'static str,
    bytes: u64,
    digest: &'static str,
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

fn verify(file: &Path, pkg: &Package) -> Result<(), String> {
    if fs::metadata(file).map_err(|e| e.to_string())?.len() != pkg.bytes {
        return Err(tr(
            "下载文件长度与官方发布信息不符",
            "Downloaded file size does not match the official release manifest.",
        )
        .into());
    }
    let sha256 = pkg.digest.len() == 64;
    #[cfg(windows)]
    let output = run(system_tool("certutil")
        .arg("-hashfile")
        .arg(file)
        .arg(if sha256 { "SHA256" } else { "SHA1" }))?;
    #[cfg(not(windows))]
    let output = run(system_tool("openssl")
        .args(["dgst", if sha256 { "-sha256" } else { "-sha1" }, "-r"])
        .arg(file))?;
    // Accept only the digest field, never a word from the printed filename.
    #[cfg(windows)]
    let digest = output.lines().nth(1).unwrap_or_default().trim();
    #[cfg(not(windows))]
    let digest = output.split_whitespace().next().unwrap_or_default();
    if !digest.eq_ignore_ascii_case(pkg.digest) {
        return Err(tr(
            "下载文件校验失败，未安装组件",
            "Downloaded file checksum mismatch; component not installed.",
        )
        .into());
    }
    Ok(())
}

fn unpack(file: &Path, dir: &Path, name: &str) -> Result<PathBuf, String> {
    fs::create_dir(dir).map_err(|e| e.to_string())?;
    // macOS and Windows 10 1803+ include bsdtar, which also handles zip files.
    run(system_tool("tar").arg("-xf").arg(file).arg("-C").arg(dir))?;
    let required: &[&str] = match (name, cfg!(windows)) {
        ("platform-tools", true) => &["adb.exe", "AdbWinApi.dll", "AdbWinUsbApi.dll"],
        ("platform-tools", false) => &["adb"],
        ("java", true) => &["bin/java.exe"],
        ("java", false) => &["Contents/Home/bin/java"],
        (_, true) => &["aapt.exe", "zipalign.exe", "lib/apksigner.jar"],
        (_, false) => &["aapt", "zipalign", "apksigner", "lib/apksigner.jar"],
    };
    for entry in fs::read_dir(dir).map_err(|e| e.to_string())? {
        let root = entry.map_err(|e| e.to_string())?.path();
        if required.iter().all(|path| root.join(path).is_file()) {
            return Ok(root);
        }
    }
    Err(tr(
        "下载包中缺少必要的组件",
        "Downloaded archive is missing required files.",
    )
    .into())
}

fn install_at(name: &str, pkg: &Package, dest: &Path, log: &dyn Fn(&str)) -> Result<(), String> {
    if dest.symlink_metadata().is_ok() {
        return Err(tr_owned(
            format!("安装位置已存在，未覆盖 {}", dest.display()),
            format!("Destination already exists; not overwriting {}", dest.display()),
        ));
    }
    let parent = dest
        .parent()
        .ok_or_else(|| tr("安装目录无效", "Invalid installation directory."))?;
    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let work = tempfile::tempdir_in(parent).map_err(|e| e.to_string())?;
    let file = work.path().join("download");
    log(&tr_owned(
        format!(
            "正在下载 {name}（约 {} MB）",
            pkg.bytes.div_ceil(1_000_000)
        ),
        format!(
            "Downloading {name} (~{} MB)…",
            pkg.bytes.div_ceil(1_000_000)
        ),
    ));
    run(system_tool("curl")
        .args([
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
            "20",
            "--max-time",
            "600",
            "--retry",
            "1",
            "--max-filesize",
        ])
        .arg(pkg.bytes.to_string())
        .arg("--output")
        .arg(&file)
        .arg(pkg.url))?;
    log(tr("正在校验下载文件", "Verifying downloaded checksum…"));
    verify(&file, pkg)?;
    let publish = if name == "apktool" {
        tempfile::TempPath::try_from_path(file)
            .and_then(|tmp| tmp.persist_noclobber(dest).map_err(|e| e.error))
    } else {
        log(tr("正在解压组件", "Extracting component…"));
        let root = unpack(&file, &work.path().join("expanded"), name)?;
        fs::rename(root, dest)
    };
    publish.map_err(|e| {
        tr_owned(
            format!("无法安装到 {}，{e}", dest.display()),
            format!("Unable to install to {}: {e}", dest.display()),
        )
    })?;
    log(&tr_owned(
        format!("已安装到 {}", dest.display()),
        format!("Installed to {}", dest.display()),
    ));
    Ok(())
}

pub fn install(
    name: &str,
    accepted_android_license: bool,
    log: &dyn Fn(&str),
) -> Result<(), String> {
    let (relative, hint) = match name {
        "java" => (
            "runtime/java",
            tr(
                "可手动安装 JDK 17 或更新版本。",
                "You can install JDK 17 or newer manually.",
            ),
        ),
        "apktool" => (
            "tools/apktool/apktool.jar",
            tr(
                "可从 apktool.org 下载并设置 APKDEV_APKTOOL。",
                "You can download it from apktool.org and set APKDEV_APKTOOL.",
            ),
        ),
        "platform-tools" | "build-tools" if !accepted_android_license => {
            return Err(tr(
                "请先阅读并同意 Android SDK 许可协议。",
                "Please read and accept the Android SDK License Agreement first.",
            )
            .into())
        }
        "platform-tools" => (
            "tools/platform-tools",
            tr(
                "可在 Android Studio 的 SDK Manager 中安装 Android SDK Platform-Tools。",
                "You can install Android SDK Platform-Tools via Android Studio SDK Manager.",
            ),
        ),
        "build-tools" => (
            "tools/build-tools/36.0.0",
            tr(
                "可在 Android Studio 的 SDK Manager 中安装 Android SDK Build-Tools 35 或更新版本。",
                "You can install Android SDK Build-Tools 35 or newer via Android Studio SDK Manager.",
            ),
        ),
        _ => return Err(tr("不支持该组件", "Unsupported component.").into()),
    };
    let pkg = package(name, std::env::consts::OS, std::env::consts::ARCH).ok_or_else(|| {
        tr_owned(
            format!("当前系统暂不支持自动安装。{hint}"),
            format!("Automatic installation is not supported on this OS/arch. {hint}"),
        )
    })?;
    let dest = dirs::home_dir()
        .ok_or_else(|| tr("无法定位用户目录", "Unable to determine user home directory."))?
        .join(".apkdev")
        .join(relative);
    install_at(name, &pkg, &dest, log)
        .map_err(|e| tr_owned(format!("{e}。{hint}"), format!("{e} {hint}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_unapproved_sdk_and_unknown_names_before_installation() {
        for name in [
            "build-tools",
            "platform-tools",
            "../java",
            "https://example.org",
        ] {
            assert!(install(name, false, &|_| panic!("不得启动下载")).is_err());
        }
        assert!(package("java", "windows", "x86").is_none());
    }

    #[test]
    fn refuses_existing_destination_without_network_access() {
        let work = tempfile::tempdir().unwrap();
        let dest = work.path().join("apktool.jar");
        fs::write(&dest, b"user").unwrap();
        let pkg = package("apktool", "macos", "aarch64").unwrap();
        assert!(install_at("apktool", &pkg, &dest, &|_| panic!("不得启动下载")).is_err());
        assert_eq!(fs::read(dest).unwrap(), b"user");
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
        assert!(verify(&file, &pkg).is_err());
        fs::write(&file, b"ab").unwrap();
        assert!(verify(&file, &pkg).is_err());
    }
}
