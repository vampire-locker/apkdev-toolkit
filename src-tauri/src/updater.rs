//! In-app check for updates via the public GitHub Releases API.
//! Manual user-triggered only; respects configured network proxy settings
//! and validates all returned URLs against the repository allowlist.
use crate::{
    i18n::{tr, tr_owned},
    proxy::{self, ProxyDirective},
    setup::system_tool,
};
use serde::{Deserialize, Serialize};
use std::process::Stdio;

pub const REPO_URL_PREFIX: &str = "https://github.com/vampire-locker/apkdev-toolkit/";
pub const RELEASES_PAGE_URL: &str = "https://github.com/vampire-locker/apkdev-toolkit/releases";
const LATEST_RELEASE_API: &str =
    "https://api.github.com/repos/vampire-locker/apkdev-toolkit/releases/latest";
const LATEST_RELEASE_WEB: &str =
    "https://github.com/vampire-locker/apkdev-toolkit/releases/latest";
const MAX_NOTES_BYTES: usize = 16 * 1024;

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct UpdateAsset {
    pub name: String,
    pub size: u64,
    pub download_url: String,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    pub current_version: String,
    pub latest_version: String,
    pub has_update: bool,
    pub release_url: String,
    pub published_at: String,
    pub notes: String,
    pub recommended_asset: Option<UpdateAsset>,
    pub checksums_url: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GithubRelease {
    #[serde(default)]
    tag_name: String,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    published_at: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    assets: Vec<GithubAsset>,
}

#[derive(Debug, Deserialize)]
struct GithubAsset {
    #[serde(default)]
    name: String,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    browser_download_url: String,
}

pub fn is_allowed_release_url(url: &str) -> bool {
    let trimmed = url.trim();
    if trimmed.is_empty()
        || trimmed.bytes().any(|b| b <= 0x20 || b == 0x7f)
        || !trimmed.starts_with(REPO_URL_PREFIX)
    {
        return false;
    }
    let rest = &trimmed[REPO_URL_PREFIX.len()..];
    rest == "releases" || rest.starts_with("releases/")
}

fn parse_semver(raw: &str) -> Option<((u64, u64, u64), Option<Vec<String>>)> {
    let cleaned = raw
        .trim()
        .trim_start_matches(['v', 'V'])
        .split('+')
        .next()
        .unwrap_or("")
        .trim();
    if cleaned.is_empty() {
        return None;
    }
    let (core, pre) = match cleaned.split_once('-') {
        Some((c, p)) => (
            c,
            Some(
                p.split('.')
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .collect::<Vec<_>>(),
            ),
        ),
        None => (cleaned, None),
    };
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some(((major, minor, patch), pre))
}

pub fn is_newer_version(current: &str, latest: &str) -> bool {
    let (Some((cur_core, cur_pre)), Some((lat_core, lat_pre))) =
        (parse_semver(current), parse_semver(latest))
    else {
        return false;
    };
    match lat_core.cmp(&cur_core) {
        std::cmp::Ordering::Greater => return true,
        std::cmp::Ordering::Less => return false,
        std::cmp::Ordering::Equal => {}
    }
    match (cur_pre, lat_pre) {
        (None, None) => false,
        (Some(_), None) => true,
        (None, Some(_)) => false,
        (Some(cur_ids), Some(lat_ids)) => {
            for (c, l) in cur_ids.iter().zip(lat_ids.iter()) {
                let ord = match (c.parse::<u64>(), l.parse::<u64>()) {
                    (Ok(cn), Ok(ln)) => ln.cmp(&cn),
                    (Ok(_), Err(_)) => std::cmp::Ordering::Greater,
                    (Err(_), Ok(_)) => std::cmp::Ordering::Less,
                    (Err(_), Err(_)) => l.cmp(c),
                };
                if ord != std::cmp::Ordering::Equal {
                    return ord == std::cmp::Ordering::Greater;
                }
            }
            lat_ids.len() > cur_ids.len()
        }
    }
}

fn truncate_utf8(input: &str, max_bytes: usize) -> String {
    if input.len() <= max_bytes {
        return input.to_owned();
    }
    let mut end = max_bytes;
    while end > 0 && !input.is_char_boundary(end) {
        end -= 1;
    }
    let mut out = input[..end].trim_end().to_owned();
    out.push_str("\n\n...");
    out
}

fn select_assets(
    assets: &[GithubAsset],
    os: &str,
    arch: &str,
) -> (Option<UpdateAsset>, Option<String>) {
    let checksums_url = assets
        .iter()
        .find(|a| {
            a.name.eq_ignore_ascii_case("SHA256SUMS")
                && is_allowed_release_url(&a.browser_download_url)
        })
        .map(|a| a.browser_download_url.clone());

    let valid_assets: Vec<&GithubAsset> = assets
        .iter()
        .filter(|a| !a.name.is_empty() && is_allowed_release_url(&a.browser_download_url))
        .collect();

    let pick = match (os, arch) {
        ("macos", "aarch64") => valid_assets
            .iter()
            .find(|a| {
                let n = a.name.to_ascii_lowercase();
                n.contains("macos") && n.contains("arm64") && n.ends_with(".zip")
            })
            .or_else(|| {
                valid_assets.iter().find(|a| {
                    let n = a.name.to_ascii_lowercase();
                    n.contains("macos") && (n.ends_with(".zip") || n.ends_with(".dmg"))
                })
            }),
        ("macos", _) => valid_assets.iter().find(|a| {
            let n = a.name.to_ascii_lowercase();
            n.contains("macos") && (n.ends_with(".zip") || n.ends_with(".dmg"))
        }),
        ("windows", _) => valid_assets
            .iter()
            .find(|a| {
                let n = a.name.to_ascii_lowercase();
                n.contains("windows") && n.ends_with("-setup.exe")
            })
            .or_else(|| {
                valid_assets.iter().find(|a| {
                    let n = a.name.to_ascii_lowercase();
                    n.contains("windows") && n.ends_with(".zip")
                })
            }),
        _ => None,
    };

    let recommended = pick.map(|a| UpdateAsset {
        name: a.name.clone(),
        size: a.size,
        download_url: a.browser_download_url.clone(),
    });

    (recommended, checksums_url)
}

pub fn parse_release_json(
    current_version: &str,
    body: &str,
    os: &str,
    arch: &str,
) -> Result<UpdateInfo, String> {
    let release: GithubRelease = serde_json::from_str(body).map_err(|_| {
        tr(
            "无法解析 GitHub Release 返回数据，请稍后重试。",
            "Unable to parse GitHub Release metadata. Please try again later.",
        )
    })?;
    let latest_version = release
        .tag_name
        .trim()
        .trim_start_matches(['v', 'V'])
        .to_owned();
    if latest_version.is_empty() {
        return Err(tr(
            "未检测到有效的发布版本号。",
            "No valid release version tag was returned.",
        )
        .into());
    }
    let release_url = if is_allowed_release_url(&release.html_url) {
        release.html_url
    } else {
        RELEASES_PAGE_URL.to_owned()
    };
    let (recommended_asset, checksums_url) = select_assets(&release.assets, os, arch);
    let has_update = is_newer_version(current_version, &latest_version);

    Ok(UpdateInfo {
        current_version: current_version.trim_start_matches(['v', 'V']).to_owned(),
        latest_version,
        has_update,
        release_url,
        published_at: release.published_at,
        notes: truncate_utf8(release.body.trim(), MAX_NOTES_BYTES),
        recommended_asset,
        checksums_url,
    })
}

#[derive(Debug, Deserialize)]
struct GithubWebRelease {
    #[serde(default)]
    tag_name: String,
}

fn default_asset_for_tag(tag: &str, os: &str) -> Option<UpdateAsset> {
    let name = match os {
        "macos" => "APKDev-macOS-arm64.zip",
        "windows" => "APKDev-Windows-x64-Setup.exe",
        _ => return None,
    };
    let download_url = format!("{REPO_URL_PREFIX}releases/download/{tag}/{name}");
    if !is_allowed_release_url(&download_url) {
        return None;
    }
    Some(UpdateAsset {
        name: name.to_owned(),
        size: 0,
        download_url,
    })
}

pub fn parse_web_latest_fallback(
    current_version: &str,
    effective_url: &str,
    body: &str,
    os: &str,
) -> Result<UpdateInfo, String> {
    let tag_from_json = serde_json::from_str::<GithubWebRelease>(body)
        .ok()
        .map(|r| r.tag_name.trim().to_owned())
        .filter(|t| !t.is_empty());

    let tag_prefix = format!("{REPO_URL_PREFIX}releases/tag/");
    let tag_from_url = effective_url
        .trim()
        .strip_prefix(&tag_prefix)
        .and_then(|rest| rest.split(['?', '#', '/']).next())
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(str::to_owned);

    let Some(raw_tag) = tag_from_json.or(tag_from_url) else {
        return Err(tr(
            "尚未在 GitHub Releases 发现已发布的正式版本。",
            "No published release was found on GitHub Releases yet.",
        )
        .into());
    };

    let latest_version = raw_tag.trim_start_matches(['v', 'V']).to_owned();
    if latest_version.is_empty() {
        return Err(tr(
            "未检测到有效的发布版本号。",
            "No valid release version tag was returned.",
        )
        .into());
    }
    let release_url = format!("{REPO_URL_PREFIX}releases/tag/{raw_tag}");
    let release_url = if is_allowed_release_url(&release_url) {
        release_url
    } else {
        RELEASES_PAGE_URL.to_owned()
    };
    let checksums_url = format!("{REPO_URL_PREFIX}releases/download/{raw_tag}/SHA256SUMS");
    let checksums_url = is_allowed_release_url(&checksums_url).then_some(checksums_url);

    Ok(UpdateInfo {
        current_version: current_version.trim_start_matches(['v', 'V']).to_owned(),
        has_update: is_newer_version(current_version, &latest_version),
        latest_version,
        release_url,
        published_at: String::new(),
        notes: String::new(),
        recommended_asset: default_asset_for_tag(&raw_tag, os),
        checksums_url,
    })
}

fn apply_proxy(cmd: &mut std::process::Command, url: &str) -> bool {
    let directive = proxy::resolve_for_request("global", false, url);
    let used_proxy = matches!(directive, ProxyDirective::Use(_));
    match directive {
        ProxyDirective::Bypass => {
            cmd.args(["--noproxy", "*"]);
        }
        ProxyDirective::Use(proxy_url) => {
            cmd.args(["--proxy", &proxy_url]);
        }
        ProxyDirective::InheritEnv => {}
    }
    used_proxy
}

fn format_curl_error(code: Option<i32>, stderr: &str, used_proxy: bool) -> String {
    if matches!(code, Some(5)) || (used_proxy && matches!(code, Some(7 | 56))) {
        return tr(
            "无法通过当前代理连接 GitHub。请确认代理软件已运行，或在「设置 → 通用 → 网络代理」中调整配置后重试。",
            "Unable to reach GitHub through the configured proxy. Make sure your proxy app is running or update Network Proxy settings.",
        )
        .into();
    }
    if matches!(code, Some(6 | 7 | 28 | 35 | 52 | 56)) {
        return tr(
            "连接 GitHub 超时或网络中断。请检查网络连接，或在「设置 → 通用 → 网络代理」中配置代理后重试。",
            "Connection to GitHub timed out or was interrupted. Check your network or configure Network Proxy settings and retry.",
        )
        .into();
    }
    let detail = stderr.trim();
    tr_owned(
        format!("检查更新失败：{detail}"),
        format!("Failed to check for updates: {detail}"),
    )
}

fn fetch_web_latest_release(current_version: &str, os: &str) -> Result<UpdateInfo, String> {
    let mut cmd = system_tool("curl");
    cmd.args([
        "-sS",
        "-L",
        "--proto",
        "=https",
        "--tlsv1.2",
        "--connect-timeout",
        "15",
        "--max-time",
        "25",
        "-H",
        "Accept: application/json",
        "-A",
        &format!("APKDev/{}", env!("CARGO_PKG_VERSION")),
        "-w",
        "\n%{http_code}\n%{url_effective}",
    ]);
    let used_proxy = apply_proxy(&mut cmd, LATEST_RELEASE_WEB);
    cmd.arg(LATEST_RELEASE_WEB)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let out = cmd.output().map_err(|e| {
        tr_owned(
            format!("无法调用系统网络工具检查更新：{e}"),
            format!("Unable to launch curl to check for updates: {e}"),
        )
    })?;
    if !out.status.success() {
        return Err(format_curl_error(
            out.status.code(),
            &String::from_utf8_lossy(&out.stderr),
            used_proxy,
        ));
    }

    let raw = String::from_utf8_lossy(&out.stdout);
    let (rest, effective_url) = raw.rsplit_once('\n').unwrap_or((raw.as_ref(), ""));
    let (body, status_line) = rest.rsplit_once('\n').unwrap_or((rest, ""));
    let status = status_line.trim().parse::<u16>().unwrap_or(0);
    if status != 200 {
        return Err(tr_owned(
            format!("GitHub 返回异常状态（HTTP {status}），请稍后重试或直接前往 Releases 页面查看。"),
            format!("GitHub returned an unexpected status (HTTP {status}). Please try again later or open the Releases page."),
        ));
    }
    parse_web_latest_fallback(current_version, effective_url, body, os)
}

enum ApiResult {
    Body(String),
    RateLimited,
}

fn fetch_latest_release_api() -> Result<ApiResult, String> {
    let mut cmd = system_tool("curl");
    cmd.args([
        "-sS",
        "-L",
        "--proto",
        "=https",
        "--tlsv1.2",
        "--connect-timeout",
        "15",
        "--max-time",
        "25",
        "-H",
        "Accept: application/vnd.github+json",
        "-H",
        "X-GitHub-Api-Version: 2022-11-28",
        "-A",
        &format!("APKDev/{}", env!("CARGO_PKG_VERSION")),
        "-w",
        "\n%{http_code}",
    ]);
    let used_proxy = apply_proxy(&mut cmd, LATEST_RELEASE_API);
    cmd.arg(LATEST_RELEASE_API)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let out = cmd.output().map_err(|e| {
        tr_owned(
            format!("无法调用系统网络工具检查更新：{e}"),
            format!("Unable to launch curl to check for updates: {e}"),
        )
    })?;

    if !out.status.success() {
        return Err(format_curl_error(
            out.status.code(),
            &String::from_utf8_lossy(&out.stderr),
            used_proxy,
        ));
    }

    let raw = String::from_utf8_lossy(&out.stdout);
    let (body, status_line) = raw.rsplit_once('\n').unwrap_or((raw.as_ref(), ""));
    let status = status_line.trim().parse::<u16>().unwrap_or(0);
    match status {
        200 => Ok(ApiResult::Body(body.to_owned())),
        403 | 429 => Ok(ApiResult::RateLimited),
        404 => Err(tr(
            "尚未在 GitHub Releases 发现已发布的正式版本。",
            "No published release was found on GitHub Releases yet.",
        )
        .into()),
        _ => Err(tr_owned(
            format!("GitHub 返回异常状态（HTTP {status}），请稍后重试。"),
            format!("GitHub returned an unexpected status (HTTP {status}). Please try again later."),
        )),
    }
}

fn resolve_current_version(override_ver: Option<&str>) -> String {
    if let Some(raw) = override_ver {
        let trimmed = raw.trim().trim_start_matches(['v', 'V']);
        if parse_semver(trimmed).is_some() {
            return trimmed.to_owned();
        }
    }
    env!("CARGO_PKG_VERSION").to_owned()
}

fn effective_current_version() -> String {
    let env_val = std::env::var("APKDEV_TEST_CURRENT_VERSION").ok();
    resolve_current_version(env_val.as_deref())
}

#[tauri::command]
pub async fn check_for_updates() -> Result<UpdateInfo, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let current = effective_current_version();
        match fetch_latest_release_api()? {
            ApiResult::Body(body) => parse_release_json(
                &current,
                &body,
                std::env::consts::OS,
                std::env::consts::ARCH,
            ),
            // Fall back to github.com/releases/latest when api.github.com IP quota (60/hr) is exhausted.
            ApiResult::RateLimited => fetch_web_latest_release(&current, std::env::consts::OS),
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn open_release_url(url: String) -> Result<(), String> {
    let trimmed = url.trim();
    if !is_allowed_release_url(trimmed) {
        return Err(tr(
            "仅允许打开 APKDev 官方 GitHub Releases 链接。",
            "Only official APKDev GitHub Releases URLs may be opened.",
        )
        .into());
    }
    crate::open_target(trimmed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_semver_and_prerelease_versions() {
        assert!(is_newer_version("1.0.0", "1.0.1"));
        assert!(is_newer_version("1.0.1", "1.1.0"));
        assert!(is_newer_version("1.2.9", "1.10.0"));
        assert!(is_newer_version("1.1.0-rc.1", "1.1.0"));
        assert!(is_newer_version("1.1.0-beta.2", "1.1.0-beta.10"));
        assert!(!is_newer_version("1.0.1", "1.0.1"));
        assert!(!is_newer_version("1.1.0", "1.0.9"));
        assert!(!is_newer_version("1.1.0", "1.1.0-rc.1"));
        assert!(!is_newer_version("1.0.1", "invalid"));
    }

    #[test]
    fn selects_platform_asset_and_validates_release_urls() {
        let json = r###"{
          "tag_name": "v1.1.0",
          "html_url": "https://github.com/vampire-locker/apkdev-toolkit/releases/tag/v1.1.0",
          "published_at": "2026-12-28T10:00:00Z",
          "body": "## What's New\n- AI Diff Analysis\n- Project Doctor",
          "assets": [
            {
              "name": "APKDev-macOS-arm64.zip",
              "size": 5600000,
              "browser_download_url": "https://github.com/vampire-locker/apkdev-toolkit/releases/download/v1.1.0/APKDev-macOS-arm64.zip"
            },
            {
              "name": "APKDev-Windows-x64-Setup.exe",
              "size": 3950000,
              "browser_download_url": "https://github.com/vampire-locker/apkdev-toolkit/releases/download/v1.1.0/APKDev-Windows-x64-Setup.exe"
            },
            {
              "name": "SHA256SUMS",
              "size": 273,
              "browser_download_url": "https://github.com/vampire-locker/apkdev-toolkit/releases/download/v1.1.0/SHA256SUMS"
            }
          ]
        }"###;

        let mac = parse_release_json("1.0.1", json, "macos", "aarch64").unwrap();
        assert!(mac.has_update);
        assert_eq!(mac.latest_version, "1.1.0");
        assert_eq!(
            mac.recommended_asset.as_ref().map(|a| a.name.as_str()),
            Some("APKDev-macOS-arm64.zip")
        );
        assert!(mac.checksums_url.is_some());

        let win = parse_release_json("1.1.0", json, "windows", "x86_64").unwrap();
        assert!(!win.has_update);
        assert_eq!(
            win.recommended_asset.as_ref().map(|a| a.name.as_str()),
            Some("APKDev-Windows-x64-Setup.exe")
        );
    }

    #[test]
    fn parses_web_latest_fallback_from_json_or_redirect_url() {
        let via_json = parse_web_latest_fallback(
            "1.0.1",
            "https://github.com/vampire-locker/apkdev-toolkit/releases/tag/v1.1.0",
            r#"{"id":123,"tag_name":"v1.1.0"}"#,
            "macos",
        )
        .unwrap();
        assert!(via_json.has_update);
        assert_eq!(via_json.latest_version, "1.1.0");
        assert_eq!(
            via_json.release_url,
            "https://github.com/vampire-locker/apkdev-toolkit/releases/tag/v1.1.0"
        );
        assert_eq!(
            via_json.recommended_asset.as_ref().map(|a| a.name.as_str()),
            Some("APKDev-macOS-arm64.zip")
        );

        let via_url = parse_web_latest_fallback(
            "1.0.1",
            "https://github.com/vampire-locker/apkdev-toolkit/releases/tag/v1.0.1",
            "<html></html>",
            "windows",
        )
        .unwrap();
        assert!(!via_url.has_update);
        assert_eq!(via_url.latest_version, "1.0.1");

        let no_release = parse_web_latest_fallback(
            "1.0.1",
            "https://github.com/vampire-locker/apkdev-toolkit/releases",
            "<html></html>",
            "macos",
        );
        assert!(no_release.is_err());
    }

    #[test]
    fn resolves_optional_test_version_override_safely() {
        assert_eq!(resolve_current_version(Some("v1.0.0")), "1.0.0");
        assert_eq!(resolve_current_version(Some(" 0.9.5 ")), "0.9.5");
        assert_eq!(resolve_current_version(Some("not-semver")), env!("CARGO_PKG_VERSION"));
        assert_eq!(resolve_current_version(None), env!("CARGO_PKG_VERSION"));
    }

    #[test]
    fn rejects_disallowed_release_urls() {
        assert!(is_allowed_release_url(RELEASES_PAGE_URL));
        assert!(is_allowed_release_url(
            "https://github.com/vampire-locker/apkdev-toolkit/releases/tag/v1.1.0"
        ));
        assert!(!is_allowed_release_url("https://evil.example.com/releases"));
        assert!(!is_allowed_release_url(
            "https://github.com/vampire-locker/apkdev-toolkit/issues/1"
        ));
        assert!(!is_allowed_release_url(
            "https://github.com/vampire-locker/apkdev-toolkit/releases\nfoo"
        ));
    }
}
