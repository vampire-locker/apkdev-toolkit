// Keep canonical paths for filesystem operations and overlap checks. Java NIO
// and several Windows command-line tools reject the verbatim prefix.
use std::path::{Path, PathBuf};

pub(crate) fn expand(value: &str) -> PathBuf {
    let path = Path::new(value);
    match (path.strip_prefix("~"), dirs::home_dir()) {
        (Ok(rest), Some(home)) => home.join(rest),
        _ => path.to_owned(),
    }
}

pub(crate) fn tool_path(path: &Path) -> PathBuf {
    if cfg!(windows) {
        if let Some(converted) = path.to_str().and_then(windows_path) {
            return converted;
        }
    }
    path.to_owned()
}

fn windows_path(path: &str) -> Option<PathBuf> {
    let rest = path.strip_prefix(r"\\?\")?;
    match rest.as_bytes() {
        [drive, b':', b'\\', ..] if drive.is_ascii_alphabetic() => Some(rest.into()),
        [u, n, c, b'\\', ..] if [*u, *n, *c].eq_ignore_ascii_case(b"UNC") => {
            let unc = &rest[4..];
            let (server, share) = unc.split_once('\\')?;
            if server.is_empty() || share.is_empty() || share.starts_with('\\') {
                return None;
            }
            Some(format!(r"\\{unc}").into())
        }
        // Device and volume namespaces have no equivalent ordinary path.
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drive_paths_for_apktool_include_both_input_and_staged_output() {
        for plain in [
            r"C:\Users\Example\Android Projects\demo.apk",
            r"C:\Users\Example\Android Projects\.apkdev-123\output\游戏 A",
            r"d:\构建 目录\.apkdev-123\project",
            r"D:\keys\正式 签名.jks",
        ] {
            let extended = format!(r"\\?\{plain}");
            assert_eq!(windows_path(&extended).unwrap().as_os_str(), plain);
            let expected = if cfg!(windows) {
                plain
            } else {
                extended.as_str()
            };
            assert_eq!(tool_path(Path::new(&extended)).as_os_str(), expected);
        }
    }

    #[test]
    fn unc_paths_keep_both_leading_separators() {
        for marker in ["UNC", "unc"] {
            let extended = format!(r"\\?\{marker}\server\共享 目录\game.apk");
            assert_eq!(
                windows_path(&extended).unwrap().as_os_str(),
                r"\\server\共享 目录\game.apk"
            );
        }
    }

    #[test]
    fn normal_paths_and_other_namespaces_stay_unchanged() {
        for value in [
            r"C:\Users\Example\Android Projects\demo.apk",
            r"\\server\share\game.apk",
            r"\\.\COM1",
            r"\\?\Volume{abc}\file",
            r"\\?\C:relative",
            r"\\?\UNC\server",
            "/tmp/测试 ?.apk",
        ] {
            assert_eq!(windows_path(value), None);
            assert_eq!(tool_path(Path::new(value)).as_os_str(), value);
        }
    }
}
