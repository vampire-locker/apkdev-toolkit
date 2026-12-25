//! Cross-platform network proxy configuration for cloud model requests.
//! Local loopback models (Ollama / LM Studio) always bypass proxies.
use crate::{
    analysis::write_atomic,
    i18n::tr,
    privacy::home,
};
use serde::{Deserialize, Serialize};
use std::{fs, process::Stdio};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ProxyConfig {
    #[serde(default = "default_mode")]
    pub mode: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub bypass_china: bool,
}

fn default_mode() -> String {
    "system".to_owned()
}

impl Default for ProxyConfig {
    fn default() -> Self {
        Self {
            mode: default_mode(),
            url: String::new(),
            bypass_china: false,
        }
    }
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ProxyStatus {
    pub mode: String,
    pub url: String,
    pub bypass_china: bool,
    pub detected_system_proxy: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProxyDirective {
    Bypass,
    Use(String),
    InheritEnv,
}

impl ProxyConfig {
    pub fn load() -> Result<Self, String> {
        let path = home()?.join("proxy.json");
        match fs::read(path) {
            Ok(data) => {
                let mut cfg: Self = serde_json::from_slice(&data).map_err(|_| {
                    tr(
                        "网络代理设置无法解析，请在设置中重新保存。",
                        "Proxy settings could not be parsed. Please save them again in Settings.",
                    )
                })?;
                if !matches!(cfg.mode.as_str(), "system" | "direct" | "custom") {
                    cfg.mode = default_mode();
                }
                Ok(cfg)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(format!(
                "{}{e}",
                tr("无法读取网络代理设置。", "Unable to read proxy settings: ")
            )),
        }
    }

    pub fn validate(&mut self) -> Result<(), String> {
        if !matches!(self.mode.as_str(), "system" | "direct" | "custom") {
            return Err(tr("不支持的代理模式。", "Unsupported proxy mode.").into());
        }
        let trimmed = self.url.trim();
        if self.mode == "custom" {
            self.url = normalize_proxy_url(trimmed)?;
        } else if !trimmed.is_empty() {
            self.url = normalize_proxy_url(trimmed)?;
        } else {
            self.url.clear();
        }
        Ok(())
    }

    pub fn status(&self) -> ProxyStatus {
        ProxyStatus {
            mode: self.mode.clone(),
            url: self.url.clone(),
            bypass_china: self.bypass_china,
            detected_system_proxy: detect_system_proxy_display(),
        }
    }
}

#[tauri::command]
pub fn proxy_settings() -> Result<ProxyStatus, String> {
    Ok(ProxyConfig::load()?.status())
}

#[tauri::command]
pub fn save_proxy(mut config: ProxyConfig) -> Result<ProxyStatus, String> {
    config.validate()?;
    let base = home()?;
    fs::create_dir_all(&base).map_err(|e| e.to_string())?;
    write_atomic(
        &base.join("proxy.json"),
        &serde_json::to_string_pretty(&config).map_err(|e| e.to_string())?,
    )?;
    Ok(config.status())
}

pub fn endpoint_host(endpoint: &str) -> Option<&str> {
    let rest = endpoint
        .strip_prefix("https://")
        .or_else(|| endpoint.strip_prefix("http://"))?;
    let authority = rest.split('/').next()?;
    if authority.starts_with('[') {
        let end = authority.find(']')?;
        Some(&authority[..=end])
    } else {
        Some(authority.split(':').next().unwrap_or(authority))
    }
}

fn valid_proxy_host(host: &str) -> bool {
    !host.is_empty()
        && host.len() <= 255
        && host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-:[]:".contains(&b))
}

pub fn normalize_proxy_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() || trimmed.len() > 256 {
        return Err(tr(
            "请输入有效的代理地址，例如 http://127.0.0.1:7890 或 socks5://127.0.0.1:7891。",
            "Enter a valid proxy URL, e.g. http://127.0.0.1:7890 or socks5://127.0.0.1:7891.",
        )
        .into());
    }
    if trimmed.bytes().any(|b| b <= 0x20 || b == 0x7f)
        || trimmed.contains('?')
        || trimmed.contains('#')
        || trimmed.contains('@')
        || trimmed.contains('\\')
        || trimmed.contains('"')
        || trimmed.contains('\'')
    {
        return Err(tr(
            "代理地址格式无效，不能包含空格、路径参数或内嵌账号密码。",
            "Invalid proxy URL. Spaces, query parameters, and embedded credentials are not allowed.",
        )
        .into());
    }
    let Some((scheme_raw, rest)) = trimmed.split_once("://") else {
        return Err(tr(
            "代理地址需以 http://、https:// 或 socks5:// 开头。",
            "Proxy URL must start with http://, https://, or socks5://.",
        )
        .into());
    };
    let scheme = scheme_raw.to_ascii_lowercase();
    if !matches!(scheme.as_str(), "http" | "https" | "socks5" | "socks5h") {
        return Err(tr(
            "仅支持 http://、https://、socks5:// 或 socks5h:// 代理协议。",
            "Only http://, https://, socks5://, and socks5h:// proxy schemes are supported.",
        )
        .into());
    }
    if rest.is_empty() || rest.contains('/') {
        return Err(tr(
            "代理地址只需填写协议、主机和端口，例如 http://127.0.0.1:7890。",
            "Enter only scheme, host, and port (e.g. http://127.0.0.1:7890).",
        )
        .into());
    }
    let (host, port) = if rest.starts_with('[') {
        let end = rest
            .find(']')
            .ok_or_else(|| tr("IPv6 主机格式无效。", "Invalid IPv6 host format."))?;
        let host = &rest[..=end];
        let after = &rest[end + 1..];
        if after.is_empty() {
            (host, None)
        } else if let Some(p) = after.strip_prefix(':') {
            let parsed = p
                .parse::<u16>()
                .ok()
                .filter(|&n| n > 0)
                .ok_or_else(|| tr("代理端口号无效。", "Invalid proxy port number."))?;
            (host, Some(parsed))
        } else {
            return Err(tr("代理主机格式无效。", "Invalid proxy host format.").into());
        }
    } else if let Some((h, p)) = rest.rsplit_once(':') {
        let parsed = p
            .parse::<u16>()
            .ok()
            .filter(|&n| n > 0)
            .ok_or_else(|| tr("代理端口号无效。", "Invalid proxy port number."))?;
        (h, Some(parsed))
    } else {
        (rest, None)
    };
    if !valid_proxy_host(host) {
        return Err(tr("代理主机名包含非法字符。", "Proxy hostname contains invalid characters.").into());
    }
    let host_lower = host.to_ascii_lowercase();
    Ok(match port {
        Some(p) => format!("{scheme}://{host_lower}:{p}"),
        None => format!("{scheme}://{host_lower}"),
    })
}

fn to_curl_proxy_arg(url: &str) -> String {
    if let Some(rest) = url.strip_prefix("socks5://") {
        format!("socks5h://{rest}")
    } else {
        url.to_owned()
    }
}

fn mask_proxy_for_display(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Some((scheme, rest)) = trimmed.split_once("://") {
        if let Some((_, host_part)) = rest.rsplit_once('@') {
            return format!("{scheme}://{host_part}");
        }
    }
    trimmed.to_owned()
}

#[cfg(any(target_os = "macos", windows, test))]
fn wildcard_matches(host: &str, pattern: &str) -> bool {
    let h = host.to_ascii_lowercase();
    let p = pattern.trim().to_ascii_lowercase();
    if p.is_empty() {
        return false;
    }
    if p == "<local>" {
        return h == "localhost" || !h.contains('.');
    }
    if p == h {
        return true;
    }
    if let Some(suffix) = p.strip_prefix("*.") {
        return h == suffix || h.ends_with(&format!(".{suffix}"));
    }
    if let Some(suffix) = p.strip_prefix('.') {
        return h == suffix || h.ends_with(&format!(".{suffix}"));
    }
    if let Some(prefix) = p.strip_suffix('*') {
        return !prefix.is_empty() && h.starts_with(prefix);
    }
    false
}

#[cfg(any(target_os = "macos", test))]
pub(crate) fn parse_macos_scutil_proxy(output: &str, target_host: Option<&str>) -> Option<String> {
    let mut https_enabled = false;
    let mut https_host = String::new();
    let mut https_port: Option<u16> = None;
    let mut http_enabled = false;
    let mut http_host = String::new();
    let mut http_port: Option<u16> = None;
    let mut socks_enabled = false;
    let mut socks_host = String::new();
    let mut socks_port: Option<u16> = None;
    let mut in_exceptions = false;
    let mut exceptions = Vec::new();

    for raw_line in output.lines() {
        let line = raw_line.trim();
        if line.starts_with("ExceptionsList") && line.contains('{') {
            in_exceptions = true;
            continue;
        }
        if in_exceptions {
            if line == "}" {
                in_exceptions = false;
                continue;
            }
            if let Some((_, val)) = line.split_once(':') {
                exceptions.push(val.trim().to_owned());
            }
            continue;
        }
        let Some((key, val)) = line.split_once(':') else {
            continue;
        };
        let key = key.trim();
        let val = val.trim();
        match key {
            "HTTPSEnable" => https_enabled = val == "1",
            "HTTPSProxy" => https_host = val.to_owned(),
            "HTTPSPort" => https_port = val.parse::<u16>().ok().filter(|&p| p > 0),
            "HTTPEnable" => http_enabled = val == "1",
            "HTTPProxy" => http_host = val.to_owned(),
            "HTTPPort" => http_port = val.parse::<u16>().ok().filter(|&p| p > 0),
            "SOCKSEnable" => socks_enabled = val == "1",
            "SOCKSProxy" => socks_host = val.to_owned(),
            "SOCKSPort" => socks_port = val.parse::<u16>().ok().filter(|&p| p > 0),
            _ => {}
        }
    }

    if let Some(host) = target_host {
        if exceptions.iter().any(|p| wildcard_matches(host, p)) {
            return None;
        }
    }

    if https_enabled && valid_proxy_host(&https_host) {
        if let Some(port) = https_port {
            return Some(format!("http://{https_host}:{port}"));
        }
    }
    if socks_enabled && valid_proxy_host(&socks_host) {
        if let Some(port) = socks_port {
            return Some(format!("socks5h://{socks_host}:{port}"));
        }
    }
    if http_enabled && valid_proxy_host(&http_host) {
        if let Some(port) = http_port {
            return Some(format!("http://{http_host}:{port}"));
        }
    }
    None
}

#[cfg(any(windows, test))]
fn format_windows_proxy_entry(raw: &str, default_scheme: &str) -> Option<String> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return None;
    }
    let with_scheme = if trimmed.contains("://") {
        if let Some(rest) = trimmed.strip_prefix("socks://") {
            format!("socks5h://{rest}")
        } else {
            trimmed.to_owned()
        }
    } else {
        format!("{default_scheme}://{trimmed}")
    };
    normalize_proxy_url(&with_scheme)
        .ok()
        .map(|u| to_curl_proxy_arg(&u))
}

#[cfg(any(windows, test))]
pub(crate) fn parse_windows_reg_proxy(output: &str, target_host: Option<&str>) -> Option<String> {
    let mut enabled = false;
    let mut server = String::new();
    let mut overrides = String::new();

    for raw_line in output.lines() {
        let line = raw_line.trim();
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() < 3 {
            continue;
        }
        let name = parts[0];
        // Value starts after the REG_* type token.
        let value = parts[2..].join(" ");
        if name.eq_ignore_ascii_case("ProxyEnable") {
            let v = value.trim().to_ascii_lowercase();
            enabled = v == "0x1" || v == "1";
        } else if name.eq_ignore_ascii_case("ProxyServer") {
            server = value;
        } else if name.eq_ignore_ascii_case("ProxyOverride") {
            overrides = value;
        }
    }

    if !enabled || server.trim().is_empty() {
        return None;
    }

    if let Some(host) = target_host {
        if overrides
            .split(';')
            .any(|pattern| wildcard_matches(host, pattern))
        {
            return None;
        }
    }

    if server.contains('=') {
        let mut https_val = None;
        let mut socks_val = None;
        let mut http_val = None;
        for entry in server.split(';') {
            let Some((proto, addr)) = entry.split_once('=') else {
                continue;
            };
            match proto.trim().to_ascii_lowercase().as_str() {
                "https" => https_val = format_windows_proxy_entry(addr, "http"),
                "socks" | "socks5" => socks_val = format_windows_proxy_entry(addr, "socks5h"),
                "http" => http_val = format_windows_proxy_entry(addr, "http"),
                _ => {}
            }
        }
        https_val.or(socks_val).or(http_val)
    } else {
        format_windows_proxy_entry(&server, "http")
    }
}

fn env_proxy() -> Option<String> {
    for name in ["HTTPS_PROXY", "https_proxy", "ALL_PROXY", "all_proxy"] {
        if let Ok(val) = std::env::var(name) {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_owned());
            }
        }
    }
    None
}

#[cfg(target_os = "macos")]
fn os_system_proxy(target_host: Option<&str>) -> Option<String> {
    let out = std::process::Command::new("/usr/sbin/scutil")
        .arg("--proxy")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    parse_macos_scutil_proxy(&String::from_utf8_lossy(&out.stdout), target_host)
}

#[cfg(windows)]
fn os_system_proxy(target_host: Option<&str>) -> Option<String> {
    use std::os::windows::process::CommandExt;
    let mut cmd = std::process::Command::new("reg.exe");
    cmd.args([
        "query",
        r"HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings",
    ])
    .creation_flags(0x08000000) // CREATE_NO_WINDOW
    .stdin(Stdio::null())
    .stderr(Stdio::null());
    let out = cmd.output().ok()?;
    if !out.status.success() {
        return None;
    }
    parse_windows_reg_proxy(&String::from_utf8_lossy(&out.stdout), target_host)
}

#[cfg(not(any(target_os = "macos", windows)))]
fn os_system_proxy(_target_host: Option<&str>) -> Option<String> {
    None
}

fn detect_system_proxy_display() -> Option<String> {
    if let Some(env_val) = env_proxy() {
        return Some(mask_proxy_for_display(&env_val));
    }
    os_system_proxy(None).map(|u| mask_proxy_for_display(&u))
}

pub fn resolve_directive(
    provider_group: &str,
    is_local: bool,
    config: &ProxyConfig,
    env_present: bool,
    os_proxy: Option<String>,
) -> ProxyDirective {
    if is_local || config.mode == "direct" {
        return ProxyDirective::Bypass;
    }
    if config.bypass_china && provider_group == "china" {
        return ProxyDirective::Bypass;
    }
    if config.mode == "custom" {
        if let Ok(normalized) = normalize_proxy_url(&config.url) {
            return ProxyDirective::Use(to_curl_proxy_arg(&normalized));
        }
        return ProxyDirective::InheritEnv;
    }
    if env_present {
        return ProxyDirective::InheritEnv;
    }
    match os_proxy {
        Some(url) => ProxyDirective::Use(url),
        None => ProxyDirective::InheritEnv,
    }
}

pub fn resolve_for_request(provider_group: &str, is_local: bool, endpoint: &str) -> ProxyDirective {
    let config = ProxyConfig::load().unwrap_or_default();
    if is_local
        || config.mode == "direct"
        || (config.bypass_china && provider_group == "china")
    {
        return ProxyDirective::Bypass;
    }
    if config.mode == "custom" {
        return resolve_directive(provider_group, is_local, &config, false, None);
    }
    let env_present = env_proxy().is_some();
    let os_proxy = if env_present {
        None
    } else {
        os_system_proxy(endpoint_host(endpoint))
    };
    resolve_directive(provider_group, is_local, &config, env_present, os_proxy)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_and_validates_custom_proxy_urls() {
        assert_eq!(
            normalize_proxy_url("HTTP://127.0.0.1:7890/").unwrap(),
            "http://127.0.0.1:7890"
        );
        assert_eq!(
            normalize_proxy_url("socks5://127.0.0.1:7891").unwrap(),
            "socks5://127.0.0.1:7891"
        );
        assert_eq!(
            to_curl_proxy_arg("socks5://127.0.0.1:7891"),
            "socks5h://127.0.0.1:7891"
        );
        assert_eq!(
            normalize_proxy_url("http://[::1]:7890").unwrap(),
            "http://[::1]:7890"
        );
        assert!(normalize_proxy_url("127.0.0.1:7890").is_err());
        assert!(normalize_proxy_url("ftp://127.0.0.1:21").is_err());
        assert!(normalize_proxy_url("http://user:pass@127.0.0.1:7890").is_err());
        assert!(normalize_proxy_url("http://127.0.0.1:99999").is_err());
        assert!(normalize_proxy_url("http://127.0.0.1:7890/path").is_err());
    }

    #[test]
    fn parses_macos_scutil_proxy_and_exceptions() {
        let scutil_https = r#"<dictionary> {
  ExceptionsList : <array> {
    0 : *.local
    1 : internal.example.com
  }
  HTTPEnable : 1
  HTTPPort : 7890
  HTTPProxy : 127.0.0.1
  HTTPSEnable : 1
  HTTPSPort : 7890
  HTTPSProxy : 127.0.0.1
  SOCKSEnable : 1
  SOCKSPort : 7891
  SOCKSProxy : 127.0.0.1
}"#;
        assert_eq!(
            parse_macos_scutil_proxy(scutil_https, Some("generativelanguage.googleapis.com"))
                .as_deref(),
            Some("http://127.0.0.1:7890")
        );
        assert_eq!(
            parse_macos_scutil_proxy(scutil_https, Some("internal.example.com")),
            None
        );
        assert_eq!(
            parse_macos_scutil_proxy(scutil_https, Some("printer.local")),
            None
        );

        let scutil_socks_only = r#"<dictionary> {
  HTTPSEnable : 0
  SOCKSEnable : 1
  SOCKSPort : 1080
  SOCKSProxy : 127.0.0.1
}"#;
        assert_eq!(
            parse_macos_scutil_proxy(scutil_socks_only, Some("api.openai.com")).as_deref(),
            Some("socks5h://127.0.0.1:1080")
        );
    }

    #[test]
    fn parses_windows_registry_proxy_formats_and_overrides() {
        let win_simple = r#"
HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Internet Settings
    ProxyEnable    REG_DWORD    0x1
    ProxyServer    REG_SZ    127.0.0.1:7890
    ProxyOverride    REG_SZ    localhost;127.*;*.corp.local;<local>
"#;
        assert_eq!(
            parse_windows_reg_proxy(win_simple, Some("generativelanguage.googleapis.com"))
                .as_deref(),
            Some("http://127.0.0.1:7890")
        );
        assert_eq!(
            parse_windows_reg_proxy(win_simple, Some("api.corp.local")),
            None
        );
        assert_eq!(parse_windows_reg_proxy(win_simple, Some("intranet")), None);

        let win_per_proto = r#"
HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Internet Settings
    ProxyEnable    REG_DWORD    0x1
    ProxyServer    REG_SZ    http=127.0.0.1:8080;https=127.0.0.1:8443;socks=127.0.0.1:1080
"#;
        assert_eq!(
            parse_windows_reg_proxy(win_per_proto, Some("api.openai.com")).as_deref(),
            Some("http://127.0.0.1:8443")
        );

        let win_socks_only = r#"
HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Internet Settings
    ProxyEnable    REG_DWORD    0x1
    ProxyServer    REG_SZ    socks=127.0.0.1:1080
"#;
        assert_eq!(
            parse_windows_reg_proxy(win_socks_only, Some("api.openai.com")).as_deref(),
            Some("socks5h://127.0.0.1:1080")
        );

        let win_disabled = r#"
HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Internet Settings
    ProxyEnable    REG_DWORD    0x0
    ProxyServer    REG_SZ    127.0.0.1:7890
"#;
        assert_eq!(
            parse_windows_reg_proxy(win_disabled, Some("api.openai.com")),
            None
        );
    }

    #[test]
    fn resolves_local_direct_china_bypass_and_custom_proxy_modes() {
        let custom_with_china_bypass = ProxyConfig {
            mode: "custom".into(),
            url: "socks5://127.0.0.1:7891".into(),
            bypass_china: true,
        };
        assert_eq!(
            resolve_directive("local", true, &custom_with_china_bypass, false, None),
            ProxyDirective::Bypass
        );
        assert_eq!(
            resolve_directive("china", false, &custom_with_china_bypass, false, None),
            ProxyDirective::Bypass
        );
        assert_eq!(
            resolve_directive("global", false, &custom_with_china_bypass, false, None),
            ProxyDirective::Use("socks5h://127.0.0.1:7891".into())
        );

        let direct = ProxyConfig {
            mode: "direct".into(),
            url: String::new(),
            bypass_china: false,
        };
        assert_eq!(
            resolve_directive(
                "global",
                false,
                &direct,
                true,
                Some("http://127.0.0.1:7890".into())
            ),
            ProxyDirective::Bypass
        );
    }
}
