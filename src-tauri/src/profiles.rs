//! Signing profile resolution is shared by the preview and the signing command.
use crate::{
    i18n,
    paths::{expand, tool_path},
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

const TEMPLATE: &str = include_str!("../../profiles.example.json");

#[derive(Default, Deserialize)]
pub struct Profile {
    pub keystore: PathBuf,
    pub alias: String,
    pub store_pass_env: Option<String>,
    pub key_pass_env: Option<String>,
}

impl Profile {
    pub fn validate(&self) -> Result<(), String> {
        if self.alias.trim().is_empty() || self.alias.contains('\0') {
            return Err(i18n::tr("请填写密钥别名 alias。", "Please specify a key alias.").into());
        }
        if !self.keystore.is_file() {
            return Err(i18n::tr_owned(
                format!("找不到密钥库文件 {}", tool_path(&self.keystore).display()),
                format!("Keystore file not found: {}", tool_path(&self.keystore).display()),
            ));
        }
        Ok(())
    }
}

fn config_path(config: &str) -> Result<PathBuf, String> {
    let path = if config.is_empty() {
        std::env::var("APKDEV_CONFIG").unwrap_or_else(|_| "~/.apkdev/profiles.json".into())
    } else {
        config.to_owned()
    };
    std::path::absolute(expand(&path)).map_err(|e| e.to_string())
}

fn read(file: &Path) -> Result<Map<String, Value>, String> {
    if !file.is_file() {
        return Err(i18n::tr_owned(
            format!("请选择有效的 JSON 配置文件。{}", tool_path(file).display()),
            format!("Select a valid JSON profile file: {}", tool_path(file).display()),
        ));
    }
    let text = fs::read_to_string(file).map_err(|e| {
        i18n::tr_owned(
            format!("无法读取配置，请检查文件权限和 UTF-8 编码。{e}"),
            format!("Failed to read profile JSON (check permissions and UTF-8 encoding): {e}"),
        )
    })?;
    let mut root: Value =
        serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| {
            i18n::tr_owned(
                format!(
                    "JSON 格式错误，请检查第 {} 行、第 {} 列附近的内容。",
                    e.line(),
                    e.column()
                ),
                format!(
                    "Invalid JSON syntax near line {}, column {}.",
                    e.line(),
                    e.column()
                ),
            )
        })?;
    let entries = root
        .get_mut("profiles")
        .and_then(Value::as_object_mut)
        .filter(|entries| !entries.is_empty())
        .ok_or_else(|| {
            i18n::tr(
                "配置文件需要包含 profiles 对象，且至少有一个签名配置。",
                "Config file must contain a non-empty 'profiles' object.",
            )
        })?;
    if entries.keys().any(|s| s.trim().is_empty()) {
        return Err(i18n::tr(
            "profiles 中的配置名不能为空。",
            "Profile names inside 'profiles' cannot be empty.",
        )
        .into());
    }
    Ok(std::mem::take(entries))
}

fn resolve(file: &Path, value: Value) -> Result<Profile, String> {
    let mut profile: Profile = serde_json::from_value(value).map_err(|_| {
        i18n::tr(
            "请检查 keystore、alias 和可选的口令环境变量名，字段值应为字符串。",
            "Check keystore, alias, and optional password env var fields; all values must be strings.",
        )
    })?;
    let key = profile
        .keystore
        .to_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| i18n::tr("请填写密钥库路径 keystore。", "Missing keystore path."))?;
    profile.keystore = file.parent().unwrap_or(Path::new(".")).join(expand(key));
    for name in [&profile.store_pass_env, &profile.key_pass_env]
        .into_iter()
        .flatten()
    {
        if name.trim().is_empty() || name.contains(['=', '\0']) {
            return Err(i18n::tr(
                "口令环境变量名无效，请检查 store_pass_env 和 key_pass_env。",
                "Invalid password env var name. Check store_pass_env and key_pass_env.",
            )
            .into());
        }
    }
    Ok(profile)
}

pub fn selected(config: &str, name: &str) -> Result<Profile, String> {
    let file = config_path(config)?;
    let name = if name.is_empty() { "release" } else { name };
    let value = read(&file)?.remove(name).ok_or_else(|| {
        i18n::tr_owned(
            format!("找不到签名配置 {name}，请刷新配置。"),
            format!("Signing profile '{name}' not found. Refresh the config file."),
        )
    })?;
    resolve(&file, value).map_err(|e| {
        i18n::tr_owned(
            format!("配置 {name} 无效。{e}"),
            format!("Invalid profile '{name}': {e}"),
        )
    })
}

#[derive(Deserialize)]
pub struct ExpectedKey {
    pub keystore: String,
    pub alias: String,
}

// Send an allowlist of display fields, never the original JSON or environment values.
#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
struct Preview {
    name: String,
    keystore: String,
    alias: String,
    store_env: Option<bool>,
    key_env: Option<bool>,
    error: Option<String>,
}

#[derive(Serialize)]
pub struct ConfigPreview {
    path: String,
    profiles: Vec<Preview>,
}

fn env_ready(key: Option<&str>) -> Option<bool> {
    key.map(|name| std::env::var_os(name).is_some_and(|s| !s.is_empty()))
}

pub fn preview(config: &str) -> Result<ConfigPreview, String> {
    let file = config_path(config)?;
    let path = tool_path(&file).to_string_lossy().into_owned();
    if config.is_empty() && !file.try_exists().map_err(|e| e.to_string())? {
        return Ok(ConfigPreview {
            path,
            profiles: Vec::new(),
        });
    }
    let profiles = read(&file)?
        .into_iter()
        .map(|(name, value)| match resolve(&file, value) {
            Ok(profile) => Preview {
                name,
                keystore: tool_path(&profile.keystore).to_string_lossy().into_owned(),
                error: profile.validate().err(),
                alias: profile.alias,
                store_env: env_ready(profile.store_pass_env.as_deref()),
                key_env: env_ready(profile.key_pass_env.as_deref()),
            },
            Err(error) => Preview {
                name,
                error: Some(error),
                ..Preview::default()
            },
        })
        .collect();
    Ok(ConfigPreview { path, profiles })
}

pub fn save_template(path: &Path) -> Result<String, String> {
    let mut dest = path.to_owned();
    if dest.extension().is_none() {
        dest.set_extension("json");
    }
    if !dest.is_absolute()
        || !dest
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("json"))
    {
        return Err("请选择 .json 文件作为保存位置。".into());
    }
    let mut tmp = tempfile::NamedTempFile::new_in(dest.parent().ok_or("请选择保存目录。")?)
        .map_err(|e| format!("无法创建模板。{e}"))?;
    tmp.write_all(TEMPLATE.as_bytes())
        .map_err(|e| e.to_string())?;
    tmp.persist_noclobber(&dest)
        .map_err(|e| match e.error.kind() {
            std::io::ErrorKind::AlreadyExists => "文件已存在，未覆盖。请换一个文件名。".to_string(),
            _ => format!("无法保存模板。{}", e.error),
        })?;
    Ok(tool_path(&dest).to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn template_is_loadable_and_never_overwrites_an_existing_file() {
        let dir = tempdir().unwrap();
        let dest = dir.path().join("签名 模板");
        let saved = save_template(&dest).unwrap();
        let file = dest.with_extension("json");
        assert_eq!(fs::read_to_string(&file).unwrap(), TEMPLATE);
        let entries = preview(&saved).unwrap().profiles;
        assert_eq!(entries.len(), 2);
        assert!(entries.iter().any(|entry| entry.name == "release"));
        assert_eq!(selected(&saved, "").unwrap().alias, "release");
        fs::write(&file, "existing").unwrap();
        assert!(save_template(&file).unwrap_err().contains("未覆盖"));
        assert_eq!(fs::read_to_string(file).unwrap(), "existing");
        assert!(save_template(&dest.with_extension("jks")).is_err());
    }

    #[test]
    fn preview_is_per_profile_and_uses_the_same_paths_as_signing() {
        let dir = tempdir().unwrap();
        let file = dir.path().join("config.json");
        let key = dir.path().join("游戏 1.jks");
        fs::write(&key, b"fixture").unwrap();
        fs::write(&file, concat!("\u{feff}", r#"{"profiles":{
            "valid":{"keystore":"游戏 1.jks","alias":"game","store_pass_env":"PATH","password":"never-return-this"},
            "missing":{"keystore":"lost.jks","alias":"other"},
            "wrong":{"keystore":42,"alias":"other"},
            "empty":{"keystore":"游戏 1.jks","alias":" "}
        }}"#)).unwrap();
        let path = file.to_str().unwrap();
        let data = preview(path).unwrap();
        let row = |name: &str| data.profiles.iter().find(|item| item.name == name).unwrap();
        assert_eq!(data.profiles.len(), 4);
        assert_eq!(row("valid").error, None);
        assert_eq!(row("valid").store_env, Some(true));
        assert_eq!(row("valid").keystore, tool_path(&key).to_string_lossy());
        let actual = selected(path, "valid").unwrap();
        assert_eq!(actual.keystore, key);
        assert_eq!(actual.alias, row("valid").alias);
        assert!(row("missing").error.as_ref().unwrap().contains("lost.jks"));
        assert!(row("wrong").error.is_some());
        assert!(row("empty").error.as_ref().unwrap().contains("alias"));
        let json = serde_json::to_string(&data).unwrap();
        assert!(!json.contains("never-return-this"));
        assert!(!json.contains("PATH"));
        assert!(!json.contains(&std::env::var("PATH").unwrap()));
        assert!(selected(path, "absent").is_err());
    }

    #[test]
    fn reports_file_structure_and_syntax_errors() {
        let dir = tempdir().unwrap();
        let file = dir.path().join("bad.json");
        let path = file.to_str().unwrap();
        assert!(preview(path).is_err());
        for invalid in [
            "{}",
            r#"{"profiles":{}}"#,
            r#"{"profiles":[]}"#,
            r#"{"profiles":{" ":{}}}"#,
        ] {
            fs::write(&file, invalid).unwrap();
            assert!(preview(path).is_err());
        }
        fs::write(&file, "{\n  invalid}").unwrap();
        assert!(preview(path).err().unwrap().contains("第 2 行"));
    }
}
