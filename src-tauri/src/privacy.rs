//! Local policy for outgoing text. Store settings, never the identity map.
use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs,
    hash::{BuildHasher, RandomState},
    path::PathBuf,
    sync::LazyLock,
};

#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
pub struct Policy {
    pub enabled: bool,
    pub categories: Vec<String>,
    pub custom: String,
    pub history: bool,
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            enabled: true,
            categories: [
                "credentials",
                "account",
                "device",
                "contact",
                "identity",
                "bank",
            ]
            .map(String::from)
            .to_vec(),
            custom: String::new(),
            history: true,
        }
    }
}

pub fn home() -> Result<PathBuf, String> {
    Ok(dirs::home_dir().ok_or("找不到用户目录。")?.join(".apkdev"))
}

impl Policy {
    pub fn load() -> Result<Self, String> {
        let path = home()?.join("privacy.json");
        match fs::read(path) {
            Ok(data) => serde_json::from_slice(&data)
                .map_err(|_| "隐私设置无法解析，请在设置中重新保存。".into()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(format!("无法读取隐私设置。{e}")),
        }
    }
}

#[tauri::command]
pub fn privacy_settings() -> Result<Policy, String> {
    Policy::load()
}

#[tauri::command]
pub fn save_privacy(
    policy: Policy,
    chats: tauri::State<'_, crate::analysis::AnalysisState>,
) -> Result<(), String> {
    Redactor::new(policy.clone())?;
    let base = home()?;
    fs::create_dir_all(&base).map_err(|e| e.to_string())?;
    crate::analysis::write_atomic(
        &base.join("privacy.json"),
        &serde_json::to_string_pretty(&policy).map_err(|e| e.to_string())?,
    )?;
    if !policy.history {
        chats.pause_history(None);
    }
    Ok(())
}

#[tauri::command]
pub async fn test_redaction(policy: Policy, text: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || Ok(Redactor::new(policy)?.apply(&text)))
        .await
        .map_err(|e| e.to_string())?
}

struct Rule {
    category: &'static str,
    label: &'static str,
    re: Regex,
}
fn pattern(category: &'static str, label: &'static str, expr: &str) -> Rule {
    Rule {
        category,
        label,
        re: Regex::new(expr).expect("invalid built-in rule"),
    }
}
fn field(category: &'static str, label: &'static str, keys: &str, header: bool) -> Rule {
    let bare = if header {
        r#"[^\r\n"']+"#
    } else {
        r#"[^\s,"';&}\]，。；！？]+"#
    };
    pattern(
        category,
        label,
        &format!(
            r#"(?i)(?:^|[^a-z0-9_])(?:{keys})["']?[ \t]*[:=：][ \t]*(?:"(?P<dq>(?:\\[^\r\n]|[^"\\\r\n])*)"|'(?P<sq>(?:\\[^\r\n]|[^'\\\r\n])*)'|(?P<bare>{bare}))"#
        ),
    )
}
static RULES: LazyLock<Vec<Rule>> = LazyLock::new(|| {
    vec![
        field(
            "credentials",
            "认证",
            r"authorization|proxy-authorization|(?:set-)?cookie",
            true,
        ),
        field(
            "credentials",
            "密钥",
            r"password|passwd|pwd|(?:access|refresh|id|auth)?[_-]?token|api[_-]?key|app[_-]?key|(?:app|client)?[_-]?secret|session[_-]?id|密码",
            false,
        ),
        field(
            "account",
            "用户",
            r"user[_-]?id|uid|account|user[_-]?name|账号|用户名|用户(?:ID|编号)",
            false,
        ),
        field(
            "device",
            "设备",
            r"imei[12]?|imsi|oaid|android[_-]?id|device[_-]?id|mac(?:[_-]?address)?|gaid|idfa",
            false,
        ),
        field(
            "contact",
            "手机",
            r"手机号|手机号码|mobile|phone(?:[_-]?number)?",
            false,
        ),
        field("contact", "邮箱", r"e[_-]?mail|邮箱", false),
        field(
            "identity",
            "身份证",
            r"身份证(?:号码?)?|id[_-]?card(?:[_-]?(?:no|number))?",
            false,
        ),
        field(
            "bank",
            "银行卡",
            r"银行卡号?|bank[_-]?card(?:[_-]?(?:no|number))?|card[_-]?(?:no|number)",
            false,
        ),
        pattern(
            "credentials",
            "密钥",
            r"(?i-u:\bsk-[a-z0-9_-]{12,}\b)|(?-u:\beyJ[\w-]+\.[\w-]+\.[\w-]+\b)",
        ),
        pattern(
            "device",
            "设备",
            r"(?i-u:\b(?:[0-9a-f]{2}[:-]){5}[0-9a-f]{2}\b)",
        ),
        pattern(
            "contact",
            "邮箱",
            r"(?i-u:\b[a-z0-9._%+-]+@[a-z0-9.-]+\.[a-z]{2,}\b)",
        ),
        pattern("contact", "手机", r"(?-u:\b1[3-9][0-9]{9}\b)"),
        pattern(
            "identity",
            "身份证",
            r"(?-u:\b[1-9]\d{5}(?:19|20)\d{2}(?:0[1-9]|1[0-2])(?:0[1-9]|[12]\d|3[01])\d{3}[\dXx]\b)",
        ),
        pattern("bank", "银行卡", r"(?-u:\b[1-9]\d{15,18}\b)"),
    ]
});

static MARK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\[(认证|密钥|用户|设备|手机|邮箱|身份证|银行卡|自定义)_([0-9]+)\]").unwrap()
});

#[derive(Clone, Default)]
pub struct Aliases {
    seed: RandomState,
    lookup: HashMap<u64, u64>,
    counts: HashMap<String, u64>,
}

impl Aliases {
    // Reserve previously assigned numbers on restore without saving original values.
    pub fn reserve(&mut self, text: &str) {
        for cap in MARK.captures_iter(text) {
            if let Ok(n) = cap[2].parse::<u32>() {
                let count = self.counts.entry(cap[1].to_owned()).or_default();
                *count = (*count).max(n.into());
            }
        }
    }
    fn replace(&mut self, kind: &str, value: &str) -> String {
        let key = self.seed.hash_one((kind, value));
        let index = self.lookup.entry(key).or_insert_with(|| {
            let n = self.counts.entry(kind.to_owned()).or_default();
            *n += 1;
            *n
        });
        format!("[{kind}_{index}]")
    }
}

#[derive(Clone)]
pub struct Redactor {
    pub policy: Policy,
    pub aliases: Aliases,
    custom: Vec<Regex>,
}

impl Redactor {
    pub fn new(policy: Policy) -> Result<Self, String> {
        let mut custom = Vec::new();
        for (i, expr) in policy.custom.lines().enumerate().filter(|_| policy.enabled) {
            let expr = expr.trim();
            if expr.is_empty() {
                continue;
            }
            if custom.len() >= 20 || expr.len() > 1024 {
                return Err("最多 20 条规则，每条最多 1024 字节。".into());
            }
            let re = RegexBuilder::new(expr)
                .size_limit(512 * 1024)
                .build()
                .map_err(|e| format!("第 {} 行的正则表达式无效。{e}", i + 1))?;
            if re.is_match("") {
                return Err(format!("第 {} 行会匹配空文本，请调整规则。", i + 1));
            }
            custom.push(re);
        }
        if policy.enabled && policy.categories.is_empty() && custom.is_empty() {
            return Err("请至少选择一类信息或添加自定义规则。".into());
        }
        Ok(Self {
            policy,
            custom,
            aliases: Aliases::default(),
        })
    }

    pub fn apply(&mut self, input: &str) -> String {
        if !self.policy.enabled {
            return input.to_owned();
        }
        self.aliases.reserve(input);
        let mut spans = Vec::new();
        for rule in RULES
            .iter()
            .filter(|r| self.policy.categories.iter().any(|g| g == r.category))
        {
            for cap in rule.re.captures_iter(input) {
                let m = cap
                    .name("dq")
                    .or_else(|| cap.name("sq"))
                    .or_else(|| cap.name("bare"))
                    .unwrap_or_else(|| cap.get(0).unwrap());
                if !m.is_empty() {
                    spans.push((m.start(), m.end(), rule.label));
                }
            }
        }
        for re in &self.custom {
            for cap in re.captures_iter(input) {
                let m = cap.name("value").unwrap_or_else(|| cap.get(0).unwrap());
                if !m.is_empty() {
                    spans.push((m.start(), m.end(), "自定义"));
                }
            }
        }
        // Merge overlaps on the original input. A custom rule must never hide
        // a field name first and thereby prevent its value from being masked.
        spans.sort_by_key(|s| s.0);
        let mut merged: Vec<(usize, usize, &str)> = vec![];
        for (a, b, kind) in spans {
            if let Some(last) = merged.last_mut().filter(|s| a < s.1) {
                last.1 = last.1.max(b);
            } else {
                merged.push((a, b, kind));
            }
        }
        let mut output = String::with_capacity(input.len());
        let mut marks = MARK.find_iter(input).peekable();
        let mut pos = 0;
        for (a, b, kind) in merged {
            while marks.peek().is_some_and(|m| m.end() <= a) {
                marks.next();
            }
            if marks.peek().is_some_and(|m| m.start() <= a && m.end() >= b) {
                continue;
            }
            output.push_str(&input[pos..a]);
            output.push_str(&self.aliases.replace(kind, &input[a..b]));
            pos = b;
        }
        output.push_str(&input[pos..]);
        output
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn consistent_across_fields_and_calls_without_renumbering_placeholders() {
        let mut mask = Redactor::new(Policy::default()).unwrap();
        let text = mask.apply(r#"uid=Alice userId=Bob {"account":"Alice","appSecret":"API-key!"}"#);
        assert_eq!(
            text,
            r#"uid=[用户_1] userId=[用户_2] {"account":"[用户_1]","appSecret":"[密钥_1]"}"#
        );
        assert_eq!(mask.apply(&text), text);
        assert_eq!(mask.apply("uid=Bob"), "uid=[用户_2]");
        let mut restored = Redactor::new(Policy::default()).unwrap();
        restored.apply(&text);
        assert_eq!(restored.apply("uid=Alice"), "uid=[用户_3]");
    }

    #[test]
    fn credentials_contacts_and_identifiers_are_covered() {
        let mut r = Redactor::new(Policy::default()).unwrap();
        let input="Authorization: Basic old-value\nCookie: sid=old-a; auth=old-b\nSet-Cookie: id=old-c; Secure\npassword=\"old pwd\" appKey=old-k clientSecret=old-s\nimei=old-i oaid=old-o Android_ID=old-d aa:bb:cc:dd:ee:00\n13812345678 name@example.org 110101199901011234 6212345678901234\neyJabc.def.ghi sk-abcdefghijkl";
        let out = r.apply(input);
        for v in [
            "old",
            "aa:bb",
            "138123",
            "example.org",
            "110101",
            "621234",
            "eyJabc",
            "sk-",
        ] {
            assert!(!out.contains(v), "{out}");
        }
        assert!(out.contains("[身份证_1]") && out.contains("[银行卡_1]"));
        assert_eq!(r.apply(&out), out);
    }

    #[test]
    fn custom_rules_and_disabled_categories() {
        let mut p = Policy {
            categories: vec!["account".into()],
            custom: r"orderNo=(?P<value>ORD-\d+)".into(),
            ..Default::default()
        };
        let input = "uid=test token=visible orderNo=ORD-12";
        let mut r = Redactor::new(p.clone()).unwrap();
        assert_eq!(
            r.apply(input),
            "uid=[用户_1] token=visible orderNo=[自定义_1]"
        );
        p.enabled = false;
        assert_eq!(Redactor::new(p.clone()).unwrap().apply(input), input);
        p.enabled = true;
        for bad in ["(", ".*", r"(?=x)"] {
            p.custom = bad.into();
            assert!(Redactor::new(p.clone()).is_err());
        }
    }
}
