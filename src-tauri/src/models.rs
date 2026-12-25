//! Shared, provider-scoped chat client. Supports curated built-in providers,
//! custom HTTPS OpenAI-compatible endpoints, and local loopback models (Ollama / LM Studio).
//! Credentials are strictly isolated per provider or normalized endpoint origin.
pub mod stream;
use crate::{
    proxy::{self, ProxyDirective},
    setup::system_tool,
    vault,
};
use serde::Serialize;
use serde_json::{json, Value};
use std::{io::Write, process::Stdio, time::Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Protocol {
    OpenAi,
    Anthropic,
}

#[derive(Serialize)]
pub struct Provider {
    pub id: &'static str,
    pub label: &'static str,
    pub group: &'static str,
    pub protocol: Protocol,
    models: &'static [&'static str],
    pub context_tokens: u64,
    pub endpoint: &'static str,
    pub docs: &'static str,
    #[serde(rename = "customEndpoint")]
    pub custom_endpoint: bool,
    #[serde(rename = "allowCustomModel")]
    pub allow_custom_model: bool,
    #[serde(rename = "keyOptional")]
    pub key_optional: bool,
    #[serde(skip)]
    pub stream_usage_opt: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct ResolvedProvider {
    pub id: String,
    pub label: String,
    pub group: String,
    pub protocol: Protocol,
    pub context_tokens: u64,
    pub endpoint: String,
    pub docs: String,
    #[serde(rename = "vaultAccount")]
    pub vault_account: String,
    #[serde(rename = "isLocal")]
    pub is_local: bool,
    #[serde(rename = "keyOptional")]
    pub key_optional: bool,
    #[serde(skip)]
    pub stream_usage_opt: bool,
}

const PROVIDERS: &[Provider] = &[
    // --- China Providers ---
    Provider {
        id: "deepseek",
        label: "DeepSeek",
        group: "china",
        protocol: Protocol::OpenAi,
        models: &[
            "deepseek-chat",
            "deepseek-reasoner",
            "deepseek-flash",
            "deepseek-v4-pro",
        ],
        context_tokens: 1_000_000,
        endpoint: "https://api.deepseek.com/chat/completions",
        docs: "https://api-docs.deepseek.com/",
        custom_endpoint: false,
        allow_custom_model: true,
        key_optional: false,
        stream_usage_opt: true,
    },
    Provider {
        id: "qwen",
        label: "Qwen (DashScope)",
        group: "china",
        protocol: Protocol::OpenAi,
        models: &["qwen-plus", "qwen-max", "qwen-turbo", "qwen3-coder-plus"],
        context_tokens: 131_072,
        endpoint: "https://dashscope.aliyuncs.com/compatible-mode/v1/chat/completions",
        docs: "https://help.aliyun.com/zh/model-studio/",
        custom_endpoint: false,
        allow_custom_model: true,
        key_optional: false,
        stream_usage_opt: true,
    },
    Provider {
        id: "zhipu",
        label: "Zhipu GLM",
        group: "china",
        protocol: Protocol::OpenAi,
        models: &["glm-4.5", "glm-4-plus", "glm-4-air", "glm-4-flash"],
        context_tokens: 128_000,
        endpoint: "https://open.bigmodel.cn/api/paas/v4/chat/completions",
        docs: "https://docs.bigmodel.cn/",
        custom_endpoint: false,
        allow_custom_model: true,
        key_optional: false,
        stream_usage_opt: true,
    },
    Provider {
        id: "moonshot",
        label: "Kimi (Moonshot)",
        group: "china",
        protocol: Protocol::OpenAi,
        models: &["kimi-k2-0711-preview", "moonshot-v1-128k", "moonshot-v1-32k"],
        context_tokens: 128_000,
        endpoint: "https://api.moonshot.cn/v1/chat/completions",
        docs: "https://platform.moonshot.cn/docs",
        custom_endpoint: false,
        allow_custom_model: true,
        key_optional: false,
        stream_usage_opt: true,
    },
    Provider {
        id: "volcengine",
        label: "Doubao (Volcengine Ark)",
        group: "china",
        protocol: Protocol::OpenAi,
        models: &[
            "doubao-seed-1-6-250615",
            "doubao-1-5-pro-32k-250115",
            "deepseek-v3-250324",
        ],
        context_tokens: 128_000,
        endpoint: "https://ark.cn-beijing.volces.com/api/v3/chat/completions",
        docs: "https://www.volcengine.com/docs/82379",
        custom_endpoint: false,
        allow_custom_model: true,
        key_optional: false,
        stream_usage_opt: true,
    },
    Provider {
        id: "siliconflow",
        label: "SiliconFlow",
        group: "china",
        protocol: Protocol::OpenAi,
        models: &[
            "deepseek-ai/DeepSeek-V3",
            "deepseek-ai/DeepSeek-R1",
            "Qwen/Qwen2.5-Coder-32B-Instruct",
        ],
        context_tokens: 128_000,
        endpoint: "https://api.siliconflow.cn/v1/chat/completions",
        docs: "https://docs.siliconflow.cn/",
        custom_endpoint: false,
        allow_custom_model: true,
        key_optional: false,
        stream_usage_opt: true,
    },
    Provider {
        id: "minimax",
        label: "MiniMax",
        group: "china",
        protocol: Protocol::OpenAi,
        models: &["MiniMax-Text-01", "MiniMax-M1", "abab6.5s-chat"],
        context_tokens: 200_000,
        endpoint: "https://api.minimaxi.com/v1/chat/completions",
        docs: "https://platform.minimaxi.com/document/ChatCompletion%20v2",
        custom_endpoint: false,
        allow_custom_model: true,
        key_optional: false,
        stream_usage_opt: true,
    },
    // --- International Providers ---
    Provider {
        id: "openai",
        label: "OpenAI",
        group: "global",
        protocol: Protocol::OpenAi,
        models: &["gpt-4.1-mini", "gpt-4.1", "gpt-4o-mini", "gpt-4o"],
        context_tokens: 128_000,
        endpoint: "https://api.openai.com/v1/chat/completions",
        docs: "https://platform.openai.com/docs/api-reference/chat",
        custom_endpoint: false,
        allow_custom_model: true,
        key_optional: false,
        stream_usage_opt: true,
    },
    Provider {
        id: "gemini",
        label: "Google Gemini",
        group: "global",
        protocol: Protocol::OpenAi,
        models: &[
            "gemini-3.5-flash-lite",
            "gemini-3.8-flash",
            "gemini-flash-latest",
            "gemini-pro-latest",
        ],
        context_tokens: 1_000_000,
        endpoint: "https://generativelanguage.googleapis.com/v1beta/openai/chat/completions",
        docs: "https://ai.google.dev/gemini-api/docs/openai",
        custom_endpoint: false,
        allow_custom_model: true,
        key_optional: false,
        stream_usage_opt: true,
    },
    Provider {
        id: "anthropic",
        label: "Anthropic Claude",
        group: "global",
        protocol: Protocol::Anthropic,
        models: &[
            "claude-sonnet-4-20250514",
            "claude-3-7-sonnet-latest",
            "claude-3-5-haiku-latest",
        ],
        context_tokens: 200_000,
        endpoint: "https://api.anthropic.com/v1/messages",
        docs: "https://docs.anthropic.com/en/api/messages",
        custom_endpoint: false,
        allow_custom_model: true,
        key_optional: false,
        stream_usage_opt: false,
    },
    Provider {
        id: "xai",
        label: "xAI (Grok)",
        group: "global",
        protocol: Protocol::OpenAi,
        models: &["grok-3-mini", "grok-3", "grok-2-latest"],
        context_tokens: 131_072,
        endpoint: "https://api.x.ai/v1/chat/completions",
        docs: "https://docs.x.ai/docs",
        custom_endpoint: false,
        allow_custom_model: true,
        key_optional: false,
        stream_usage_opt: true,
    },
    Provider {
        id: "mistral",
        label: "Mistral AI",
        group: "global",
        protocol: Protocol::OpenAi,
        models: &[
            "mistral-large-latest",
            "mistral-medium-latest",
            "codestral-latest",
        ],
        context_tokens: 128_000,
        endpoint: "https://api.mistral.ai/v1/chat/completions",
        docs: "https://docs.mistral.ai/",
        custom_endpoint: false,
        allow_custom_model: true,
        key_optional: false,
        stream_usage_opt: false,
    },
    Provider {
        id: "groq",
        label: "Groq",
        group: "global",
        protocol: Protocol::OpenAi,
        models: &[
            "llama-3.3-70b-versatile",
            "qwen-qwq-32b",
            "llama-3.1-8b-instant",
        ],
        context_tokens: 128_000,
        endpoint: "https://api.groq.com/openai/v1/chat/completions",
        docs: "https://console.groq.com/docs/openai",
        custom_endpoint: false,
        allow_custom_model: true,
        key_optional: false,
        stream_usage_opt: true,
    },
    Provider {
        id: "openrouter",
        label: "OpenRouter",
        group: "global",
        protocol: Protocol::OpenAi,
        models: &[
            "openai/gpt-4.1-mini",
            "anthropic/claude-sonnet-4",
            "google/gemini-2.5-flash",
        ],
        context_tokens: 128_000,
        endpoint: "https://openrouter.ai/api/v1/chat/completions",
        docs: "https://openrouter.ai/docs",
        custom_endpoint: false,
        allow_custom_model: true,
        key_optional: false,
        stream_usage_opt: true,
    },
    // --- Local & Custom ---
    Provider {
        id: "ollama",
        label: "Ollama (Local)",
        group: "local",
        protocol: Protocol::OpenAi,
        models: &["qwen2.5-coder:7b", "llama3.1:8b", "deepseek-r1:8b"],
        context_tokens: 32_768,
        endpoint: "http://127.0.0.1:11434/v1/chat/completions",
        docs: "https://ollama.com/docs",
        custom_endpoint: true,
        allow_custom_model: true,
        key_optional: true,
        stream_usage_opt: true,
    },
    Provider {
        id: "lmstudio",
        label: "LM Studio (Local)",
        group: "local",
        protocol: Protocol::OpenAi,
        models: &["qwen2.5-coder-7b-instruct", "llama-3.1-8b-instruct"],
        context_tokens: 32_768,
        endpoint: "http://127.0.0.1:1234/v1/chat/completions",
        docs: "https://lmstudio.ai/docs/app/api",
        custom_endpoint: true,
        allow_custom_model: true,
        key_optional: true,
        stream_usage_opt: true,
    },
    Provider {
        id: "custom",
        label: "OpenAI-Compatible",
        group: "local",
        protocol: Protocol::OpenAi,
        models: &[],
        context_tokens: 128_000,
        endpoint: "",
        docs: "https://platform.openai.com/docs/api-reference/chat",
        custom_endpoint: true,
        allow_custom_model: true,
        key_optional: true,
        stream_usage_opt: true,
    },
];

pub(crate) fn is_en(locale: Option<&str>) -> bool {
    locale.is_some_and(|l| l.eq_ignore_ascii_case("en") || l.to_ascii_lowercase().starts_with("en-"))
}

fn msg(locale: Option<&str>, zh: &str, en: &str) -> String {
    if is_en(locale) {
        en.to_owned()
    } else {
        zh.to_owned()
    }
}

pub(crate) fn provider(id: &str) -> Result<&'static Provider, String> {
    PROVIDERS
        .iter()
        .find(|p| p.id == id)
        .ok_or_else(|| "不支持该服务商，请检查设置。".into())
}

#[tauri::command]
pub fn model_providers() -> &'static [Provider] {
    PROVIDERS
}

fn is_loopback_host(host: &str) -> bool {
    let h = host.to_ascii_lowercase();
    h == "localhost" || h == "127.0.0.1" || h == "[::1]"
}

/// Normalize and strictly validate a custom OpenAI-compatible endpoint URL.
/// Returns (normalized_full_endpoint, canonical_origin, is_local_loopback).
pub fn normalize_endpoint(raw: &str, locale: Option<&str>) -> Result<(String, String, bool), String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 512 {
        return Err(msg(
            locale,
            "请输入有效的服务地址（Endpoint URL）。",
            "Please enter a valid endpoint URL.",
        ));
    }
    if trimmed.bytes().any(|b| b <= 0x20 || b == 0x7f)
        || trimmed.contains('?')
        || trimmed.contains('#')
        || trimmed.contains('@')
        || trimmed.contains('\\')
    {
        return Err(msg(
            locale,
            "服务地址格式无效，不能包含空格、查询参数或内嵌凭据。",
            "Invalid endpoint URL. Spaces, query strings, and embedded credentials are not allowed.",
        ));
    }
    let (scheme, rest) = if let Some(r) = trimmed.strip_prefix("https://") {
        ("https", r)
    } else if let Some(r) = trimmed.strip_prefix("http://") {
        ("http", r)
    } else {
        return Err(msg(
            locale,
            "服务地址必须以 https:// 开头（本机模型可使用 http://127.0.0.1 或 http://localhost）。",
            "Endpoint URL must start with https:// (http:// is only allowed for localhost / 127.0.0.1 / [::1]).",
        ));
    };

    let (authority, path_raw) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, ""),
    };
    if authority.is_empty() {
        return Err(msg(
            locale,
            "服务地址缺少主机名。",
            "Endpoint URL is missing a hostname.",
        ));
    }
    let (host, port) = if authority.starts_with('[') {
        let end = authority
            .find(']')
            .ok_or_else(|| msg(locale, "IPv6 主机格式无效。", "Invalid IPv6 host format."))?;
        let host = &authority[..=end];
        let after = &authority[end + 1..];
        if after.is_empty() {
            (host, None)
        } else if let Some(p) = after.strip_prefix(':') {
            let parsed = p
                .parse::<u16>()
                .ok()
                .filter(|&n| n > 0)
                .ok_or_else(|| msg(locale, "端口号无效。", "Invalid port number."))?;
            (host, Some(parsed))
        } else {
            return Err(msg(locale, "主机名格式无效。", "Invalid host format."));
        }
    } else if let Some((h, p)) = authority.rsplit_once(':') {
        let parsed = p
            .parse::<u16>()
            .ok()
            .filter(|&n| n > 0)
            .ok_or_else(|| msg(locale, "端口号无效。", "Invalid port number."))?;
        (h, Some(parsed))
    } else {
        (authority, None)
    };

    if host.is_empty()
        || !host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-:[]:".contains(&b))
    {
        return Err(msg(locale, "主机名包含非法字符。", "Hostname contains invalid characters."));
    }

    let local = is_loopback_host(host);
    if scheme == "http" && !local {
        return Err(msg(
            locale,
            "远程模型服务必须使用 HTTPS，仅本机回环地址（localhost / 127.0.0.1 / [::1]）允许 HTTP。",
            "Remote endpoints must use HTTPS. HTTP is only allowed for loopback hosts (localhost, 127.0.0.1, [::1]).",
        ));
    }

    let host_lower = host.to_ascii_lowercase();
    let default_port = if scheme == "https" { 443 } else { 80 };
    let origin = match port {
        Some(p) if p != default_port => format!("{scheme}://{host_lower}:{p}"),
        _ => format!("{scheme}://{host_lower}"),
    };

    let clean_path = path_raw.trim_end_matches('/');
    let full_path = if clean_path.is_empty() {
        "/v1/chat/completions".to_owned()
    } else if clean_path.ends_with("/chat/completions") {
        clean_path.to_owned()
    } else {
        format!("{clean_path}/chat/completions")
    };

    Ok((format!("{origin}{full_path}"), origin, local))
}

pub fn vault_account_for(
    id: &str,
    endpoint: Option<&str>,
    locale: Option<&str>,
) -> Result<(String, bool), String> {
    let base = provider(id)?;
    if !base.custom_endpoint {
        return Ok((base.id.to_owned(), false));
    }
    let raw = endpoint
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(base.endpoint);
    let (_, origin, is_local) = normalize_endpoint(raw, locale)?;
    Ok((format!("endpoint:{origin}"), is_local))
}

fn valid_model_name(model: &str) -> bool {
    let m = model.trim();
    !m.is_empty()
        && m.len() <= 128
        && m.bytes()
            .all(|b| (0x21..=0x7e).contains(&b) && !b"\"'\\".contains(&b))
}

pub fn resolve_provider(
    id: &str,
    model: &str,
    endpoint: Option<&str>,
    locale: Option<&str>,
) -> Result<ResolvedProvider, String> {
    let base = provider(id)?;
    if base.allow_custom_model {
        if !valid_model_name(model) {
            return Err(msg(
                locale,
                "模型名称无效，请填写非空且不含空格的模型 ID。",
                "Invalid model ID. Enter a non-empty model identifier without spaces.",
            ));
        }
    } else if !base.models.contains(&model) {
        return Err(msg(
            locale,
            "模型与服务商不匹配。",
            "Model does not belong to the selected provider.",
        ));
    }

    if !base.custom_endpoint {
        return Ok(ResolvedProvider {
            id: base.id.to_owned(),
            label: base.label.to_owned(),
            group: base.group.to_owned(),
            protocol: base.protocol,
            context_tokens: base.context_tokens,
            endpoint: base.endpoint.to_owned(),
            docs: base.docs.to_owned(),
            vault_account: base.id.to_owned(),
            is_local: false,
            key_optional: false,
            stream_usage_opt: base.stream_usage_opt,
        });
    }

    let raw = endpoint
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(base.endpoint);
    let (normalized, origin, is_local) = normalize_endpoint(raw, locale)?;
    let label = if base.id == "ollama" {
        "Ollama (Local)".to_owned()
    } else if base.id == "lmstudio" {
        "LM Studio (Local)".to_owned()
    } else if is_local {
        format!(
            "Local ({})",
            origin
                .trim_start_matches("http://")
                .trim_start_matches("https://")
        )
    } else {
        origin
            .trim_start_matches("https://")
            .trim_start_matches("http://")
            .to_owned()
    };

    Ok(ResolvedProvider {
        id: base.id.to_owned(),
        label,
        group: base.group.to_owned(),
        protocol: base.protocol,
        context_tokens: base.context_tokens,
        endpoint: normalized,
        docs: base.docs.to_owned(),
        vault_account: format!("endpoint:{origin}"),
        is_local,
        key_optional: is_local,
        stream_usage_opt: base.stream_usage_opt,
    })
}

#[tauri::command]
pub async fn has_api_key(id: String, endpoint: Option<String>) -> Result<bool, String> {
    let (account, _) = vault_account_for(&id, endpoint.as_deref(), None)?;
    tauri::async_runtime::spawn_blocking(move || vault::has(&account))
        .await
        .map_err(|e| e.to_string())?
}

fn valid_key(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= 1024
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.~+/=".contains(&b))
}

#[tauri::command]
pub async fn update_api_key(
    id: String,
    key: Option<String>,
    endpoint: Option<String>,
    locale: Option<String>,
) -> Result<(), String> {
    let (account, _) = vault_account_for(&id, endpoint.as_deref(), locale.as_deref())?;
    if key.as_ref().is_some_and(|s| !valid_key(s.trim())) {
        return Err(msg(
            locale.as_deref(),
            "API Key 不能为空，不能含空格或换行。",
            "API Key cannot be empty or contain spaces or line breaks.",
        ));
    }
    tauri::async_runtime::spawn_blocking(move || {
        vault::change(&account, key.as_deref().map(str::trim))
    })
    .await
    .map_err(|e| e.to_string())?
}

pub fn load_optional_key(
    provider: &ResolvedProvider,
    override_key: Option<&str>,
    locale: Option<&str>,
) -> Result<Option<String>, String> {
    if let Some(token) = override_key {
        let trimmed = token.trim();
        if trimmed.is_empty() {
            if provider.key_optional {
                return Ok(None);
            }
            return Err(msg(
                locale,
                "请填写有效的 API Key。",
                "Please enter a valid API Key.",
            ));
        }
        if !valid_key(trimmed) {
            return Err(msg(
                locale,
                "请填写有效的 API Key。",
                "Please enter a valid API Key.",
            ));
        }
        return Ok(Some(trimmed.to_owned()));
    }

    match vault::load(&provider.vault_account) {
        Ok(stored) => {
            if !valid_key(&stored) {
                return Err(msg(
                    locale,
                    "API Key 格式错误，请在设置中重新保存。",
                    "Stored API Key is invalid. Please re-save it in Settings.",
                ));
            }
            Ok(Some(stored))
        }
        Err(_) if provider.key_optional => Ok(None),
        Err(e) => Err(if is_en(locale) && e.contains("保存 API Key") {
            "Please save an API Key in Settings first.".into()
        } else {
            e
        }),
    }
}

fn body(provider: &ResolvedProvider, model: &str, messages: Value, budget: u32) -> Value {
    if provider.protocol == Protocol::Anthropic {
        let mut system_parts = Vec::new();
        let mut turns = Vec::new();
        if let Some(list) = messages.as_array() {
            for item in list {
                let role = item["role"].as_str().unwrap_or("");
                let content = item["content"].as_str().unwrap_or("");
                if role == "system" {
                    if !content.is_empty() {
                        system_parts.push(content.to_owned());
                    }
                } else {
                    turns.push(json!({"role": role, "content": content}));
                }
            }
        }
        let mut payload = json!({
            "model": model,
            "max_tokens": budget,
            "stream": false,
            "messages": turns,
        });
        if !system_parts.is_empty() {
            payload["system"] = json!(system_parts.join("\n\n"));
        }
        return payload;
    }
    let mut payload = if provider.id == "openai" {
        json!({"model":model,"stream":false,"max_completion_tokens":budget,"messages":messages})
    } else {
        json!({"model":model,"stream":false,"max_tokens":budget,"messages":messages})
    };
    if provider.id == "deepseek" {
        payload["thinking"] = json!({"type":"disabled"});
    }
    payload
}

fn test_connection(
    id: &str,
    model: &str,
    key: Option<&str>,
    endpoint: Option<&str>,
    locale: Option<&str>,
    transport: impl FnOnce(&ResolvedProvider, &Value, Option<&str>, &str, Option<&str>) -> Result<String, String>,
) -> Result<u64, String> {
    let selected = resolve_provider(id, model, endpoint, locale)?;
    let resolved_key = load_optional_key(&selected, key, locale)?;
    let (budget, timeout) = match selected.id.as_str() {
        "deepseek" => (16, "30"),
        "gemini" => (1024, "60"),
        "openai" => (512, "45"),
        _ => (128, "30"),
    };
    let mut payload = body(
        &selected,
        model.trim(),
        json!([{"role":"user","content":"Reply with OK."}]),
        budget,
    );
    if selected.id == "gemini" {
        payload["reasoning_effort"] = json!("low");
    }
    let start = Instant::now();
    transport(&selected, &payload, resolved_key.as_deref(), timeout, locale)?;
    Ok(start.elapsed().as_millis() as u64)
}

#[tauri::command]
pub async fn test_model_connection(
    id: String,
    model: String,
    key: Option<String>,
    endpoint: Option<String>,
    locale: Option<String>,
) -> Result<u64, String> {
    tauri::async_runtime::spawn_blocking(move || {
        test_connection(
            &id,
            &model,
            key.as_deref(),
            endpoint.as_deref(),
            locale.as_deref(),
            send_test,
        )
    })
    .await
    .map_err(|e| e.to_string())?
}

fn models_endpoint_for(provider: &ResolvedProvider) -> Option<String> {
    if provider.protocol == Protocol::Anthropic {
        provider
            .endpoint
            .strip_suffix("/messages")
            .map(|base| format!("{base}/models"))
    } else {
        provider
            .endpoint
            .strip_suffix("/chat/completions")
            .map(|base| format!("{base}/models"))
    }
}

fn is_non_chat_model(id: &str) -> bool {
    let lower = id.to_ascii_lowercase();
    [
        "embedding",
        "whisper",
        "tts-",
        "-tts",
        "dall-e",
        "moderation",
        "imagen",
        "veo-",
        "bge-",
        "rerank",
        "text-bison",
        "aqa",
        "lyria",
        "sora",
        "transcribe",
        "realtime",
        "audio-preview",
        "computer-use",
        "cogview",
        "cogvideo",
        "wanx",
        "paraformer",
        "cosyvoice",
        "speech-",
        "flux-",
        "stable-diffusion",
        "kolors",
        "janus",
        "ocr",
    ]
    .iter()
    .any(|kw| lower.contains(kw))
}

fn parse_model_list(
    raw: &str,
    key: Option<&str>,
    locale: Option<&str>,
) -> Result<Vec<String>, String> {
    let (body, status) = raw
        .trim_end()
        .rsplit_once('\n')
        .ok_or_else(|| {
            msg(
                locale,
                "服务响应不完整，请稍后重试。",
                "Incomplete response from server. Please retry.",
            )
        })?;
    let status_trimmed = status.trim();
    if let Err(base_err) = check_status(status_trimmed, body, locale) {
        if matches!(
            status_trimmed,
            "400" | "401" | "402" | "403" | "404" | "422" | "429" | "500" | "502" | "503" | "504"
        ) {
            if let Some(detail) = safe_test_error_detail(body, key) {
                return Err(if is_en(locale) {
                    format!("{base_err} Detail: {detail}")
                } else {
                    format!("{base_err} 详情：{detail}")
                });
            }
        }
        return Err(base_err);
    }
    let data: Value = serde_json::from_str(body).map_err(|_| {
        msg(
            locale,
            "服务返回的模型列表格式无效。",
            "Server returned an invalid model list format.",
        )
    })?;
    let items = data["data"]
        .as_array()
        .or_else(|| data["models"].as_array())
        .ok_or_else(|| {
            msg(
                locale,
                "该服务商暂不支持自动拉取模型列表，请手动填写模型 ID。",
                "This provider does not return a standard model list. Enter the model ID manually.",
            )
        })?;

    let mut parsed: Vec<(String, i64, usize)> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for (idx, item) in items.iter().enumerate() {
        let Some(raw_id) = item["id"].as_str().or_else(|| item["name"].as_str()) else {
            continue;
        };
        let cleaned = raw_id.trim().strip_prefix("models/").unwrap_or(raw_id.trim());
        if !valid_model_name(cleaned) {
            continue;
        }
        if !seen.insert(cleaned.to_owned()) {
            continue;
        }
        let created = item["created"]
            .as_i64()
            .or_else(|| item["created_at"].as_i64())
            .unwrap_or(0);
        parsed.push((cleaned.to_owned(), created, idx));
    }

    if parsed.is_empty() {
        return Err(msg(
            locale,
            "该服务商未返回可用模型，请手动填写模型 ID。",
            "This provider returned no models. Enter the model ID manually.",
        ));
    }

    let has_timestamps = parsed.iter().any(|(_, ts, _)| *ts > 0);
    if has_timestamps {
        parsed.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    } else {
        parsed.sort_by_key(|(_, _, idx)| *idx);
    }

    let filtered: Vec<String> = parsed
        .iter()
        .filter(|(id, _, _)| !is_non_chat_model(id))
        .map(|(id, _, _)| id.clone())
        .take(500)
        .collect();

    if !filtered.is_empty() {
        Ok(filtered)
    } else {
        Ok(parsed.into_iter().map(|(id, _, _)| id).take(500).collect())
    }
}

fn fetch_models_with(
    id: &str,
    key: Option<&str>,
    endpoint: Option<&str>,
    locale: Option<&str>,
    transport: impl FnOnce(&ResolvedProvider, &str, Option<&str>, &str, Option<&str>) -> Result<String, String>,
) -> Result<Vec<String>, String> {
    // Use a placeholder valid model ID solely to resolve provider & normalized endpoint.
    let selected = resolve_provider(id, "placeholder", endpoint, locale)?;
    let resolved_key = load_optional_key(&selected, key, locale)?;
    let models_url = models_endpoint_for(&selected).ok_or_else(|| {
        msg(
            locale,
            "无法推导该服务地址的模型列表接口，请手动填写模型 ID。",
            "Could not derive a /models endpoint for this URL. Enter the model ID manually.",
        )
    })?;
    let raw = transport(&selected, &models_url, resolved_key.as_deref(), "25", locale)?;
    parse_model_list(&raw, resolved_key.as_deref(), locale)
}

#[tauri::command]
pub async fn fetch_provider_models(
    id: String,
    key: Option<String>,
    endpoint: Option<String>,
    locale: Option<String>,
) -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        fetch_models_with(
            &id,
            key.as_deref(),
            endpoint.as_deref(),
            locale.as_deref(),
            send_get_raw,
        )
    })
    .await
    .map_err(|e| e.to_string())?
}

fn error_object(data: &Value) -> &Value {
    if data["error"].is_object() {
        &data["error"]
    } else if data[0]["error"].is_object() {
        &data[0]["error"]
    } else {
        &Value::Null
    }
}

fn extract_error_message(data: &Value) -> Option<&str> {
    error_object(data)["message"]
        .as_str()
        .or_else(|| data["error"].as_str())
        .or_else(|| data["message"].as_str())
        .or_else(|| data["detail"].as_str())
        .or_else(|| data[0]["error"].as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn is_quota_exceeded(body: &str) -> bool {
    let Ok(data) = serde_json::from_str::<Value>(body) else {
        return false;
    };
    let error = error_object(&data);
    let code = error["code"]
        .as_str()
        .or_else(|| data["code"].as_str())
        .unwrap_or_default();
    let kind = error["type"].as_str().unwrap_or_default();
    let message = extract_error_message(&data)
        .unwrap_or_default()
        .to_ascii_lowercase();
    code.eq_ignore_ascii_case("insufficient_quota")
        || kind.eq_ignore_ascii_case("insufficient_quota")
        || message.contains("exceeded your current quota")
        || message.contains("insufficient quota")
        || message.contains("check your plan and billing")
        || message.contains("doesn't have any credits")
}

fn exceeds_context(body: &str) -> bool {
    let Ok(data) = serde_json::from_str::<Value>(body) else {
        return false;
    };
    let error = error_object(&data);
    let message = extract_error_message(&data)
        .unwrap_or_default()
        .to_ascii_lowercase();
    error["code"] == "context_length_exceeded"
        || [
            "maximum context length",
            "context window",
            "too many tokens",
            "input is too long",
            "prompt is too long",
        ]
        .iter()
        .any(|phrase| message.contains(phrase))
}

fn safe_test_error_detail(body: &str, key: Option<&str>) -> Option<String> {
    let data = serde_json::from_str::<Value>(body).ok()?;
    let raw = extract_error_message(&data)?;
    if let Some(secret) = key.map(str::trim).filter(|s| s.len() >= 6) {
        if raw.contains(secret) {
            return None;
        }
    }
    let lower = raw.to_ascii_lowercase();
    if lower.contains("bearer ")
        || raw.contains("AIza")
        || raw.contains("sk-")
        || raw.contains("xai-")
    {
        return None;
    }
    let cleaned: String = raw
        .chars()
        .map(|ch| if ch.is_control() { ' ' } else { ch })
        .collect();
    let collapsed = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.is_empty() {
        return None;
    }
    let truncated: String = collapsed.chars().take(180).collect();
    if collapsed.chars().count() > 180 {
        Some(format!("{truncated}…"))
    } else {
        Some(truncated)
    }
}

fn test_response(
    raw: &str,
    protocol: Protocol,
    key: Option<&str>,
    locale: Option<&str>,
) -> Result<String, String> {
    let (body, status) = raw
        .trim_end()
        .rsplit_once('\n')
        .ok_or_else(|| {
            msg(
                locale,
                "服务响应不完整，请稍后重试。",
                "Incomplete response from server. Please retry.",
            )
        })?;
    let status_trimmed = status.trim();
    if let Err(base_err) = check_status(status_trimmed, body, locale) {
        if matches!(
            status_trimmed,
            "400" | "401" | "402" | "403" | "404" | "422" | "429" | "500" | "502" | "503" | "504"
        ) {
            if let Some(detail) = safe_test_error_detail(body, key) {
                return Err(if is_en(locale) {
                    format!("{base_err} Detail: {detail}")
                } else {
                    format!("{base_err} 详情：{detail}")
                });
            }
        }
        return Err(base_err);
    }
    if let Ok(ok) = response(raw, protocol, locale) {
        return Ok(ok);
    }
    // Thinking/reasoning models (e.g., Gemini 3, o-series) can spend the 16-token
    // connectivity test budget entirely on internal reasoning, returning HTTP 200
    // with an empty `content` string and `finish_reason: "length"`.
    let data: Value = serde_json::from_str(body).map_err(|_| {
        msg(
            locale,
            "服务返回的数据格式无效。",
            "Server returned invalid JSON.",
        )
    })?;
    let valid_thinking_reply = match protocol {
        Protocol::OpenAi => data["choices"]
            .as_array()
            .and_then(|list| list.first())
            .is_some_and(|c| {
                c["finish_reason"].is_string()
                    || c["message"]["reasoning_content"].is_string()
                    || c["message"]["reasoning"].is_string()
            }),
        Protocol::Anthropic => {
            data["content"].is_array()
                && (data["stop_reason"].is_string() || data["id"].is_string())
        }
    };
    if valid_thinking_reply {
        Ok("OK".into())
    } else {
        Err(msg(
            locale,
            "服务商未返回有效内容，请检查模型或稍后重试。",
            "Provider returned an empty response. Check the model or retry.",
        ))
    }
}

fn check_status(status: &str, body: &str, locale: Option<&str>) -> Result<(), String> {
    match status.trim() {
        "200" => {}
        "401" => {
            return Err(msg(
                locale,
                "认证失败（HTTP 401），请检查设置中的 API Key 是否正确或已过期。",
                "Authentication failed (HTTP 401). Check that your API Key is valid and not expired.",
            ))
        }
        "403" if is_quota_exceeded(body) => {
            return Err(msg(
                locale,
                "服务商账户余额不足或尚未开通额度（HTTP 403），请前往服务商控制台检查余额与计费。",
                "Account has no available credits or billing enabled (HTTP 403). Check your provider console.",
            ))
        }
        "403" => {
            return Err(msg(
                locale,
                "权限不足或请求被拒（HTTP 403），请检查模型权限、账户余额或代理节点地区限制。",
                "Access denied (HTTP 403). Check model permissions, account credits, or regional/IP restrictions.",
            ))
        }
        "402" => {
            return Err(msg(
                locale,
                "服务商账户余额不足，请检查账户。",
                "Insufficient provider balance. Check your account.",
            ))
        }
        "404" => {
            return Err(msg(
                locale,
                "接口或模型不存在（HTTP 404），请检查服务地址和模型名称。",
                "Endpoint or model not found (HTTP 404). Check the endpoint URL and model ID.",
            ))
        }
        "413" => {
            return Err(msg(
                locale,
                "请求超过服务商的大小限制，请在预览中精简内容后重试。",
                "Request exceeds the provider's payload limit. Trim the log in Preview and retry.",
            ))
        }
        "429" if is_quota_exceeded(body) => {
            return Err(msg(
                locale,
                "服务商账户额度不足或未开通 API 计费（HTTP 429），请前往服务商控制台检查余额与账单。",
                "Provider API quota exhausted or billing not active (HTTP 429). Check your credit balance and billing plan.",
            ))
        }
        "429" => {
            return Err(msg(
                locale,
                "请求过于频繁，请稍后重试。",
                "Rate limited (HTTP 429). Please wait and try again.",
            ))
        }
        "400" | "422" if exceeds_context(body) => {
            return Err(msg(
                locale,
                "内容超出模型的上下文长度，请在预览中精简内容或选择容量更大的模型。",
                "Input exceeds the model's context window. Trim the preview or choose a model with a larger context.",
            ))
        }
        "400" | "422" => {
            return Err(msg(
                locale,
                "服务商拒绝了请求，请检查模型和请求内容。",
                "The provider rejected the request. Check the model ID and request settings.",
            ))
        }
        "503" => {
            return Err(msg(
                locale,
                "服务商当前繁忙或暂时不可用（HTTP 503），请稍后重试或切换其他模型。",
                "Provider is temporarily overloaded or unavailable (HTTP 503). Please retry or switch models.",
            ))
        }
        code if code.len() == 3 && code.bytes().all(|b| b.is_ascii_digit()) => {
            return Err(if is_en(locale) {
                format!("Model request failed (HTTP {code}). Please try again.")
            } else {
                format!("模型请求失败（HTTP {code}），请稍后重试。")
            })
        }
        _ => {
            return Err(msg(
                locale,
                "无法识别服务响应。",
                "Unrecognized response from the model server.",
            ))
        }
    }
    Ok(())
}

fn response(raw: &str, protocol: Protocol, locale: Option<&str>) -> Result<String, String> {
    let (body, status) = raw
        .trim_end()
        .rsplit_once('\n')
        .ok_or_else(|| msg(locale, "服务响应不完整，请稍后重试。", "Incomplete response from server. Please retry."))?;
    check_status(status, body, locale)?;
    let data: Value = serde_json::from_str(body).map_err(|_| {
        msg(
            locale,
            "服务返回的数据格式无效。",
            "Server returned invalid JSON.",
        )
    })?;
    if protocol == Protocol::Anthropic {
        let mut text = String::new();
        if let Some(blocks) = data["content"].as_array() {
            for block in blocks {
                if block["type"] == "text" {
                    if let Some(s) = block["text"].as_str() {
                        text.push_str(s);
                    }
                }
            }
        }
        let answer = text.trim();
        if answer.is_empty() {
            return Err(msg(
                locale,
                "服务商未返回有效内容，请检查模型或稍后重试。",
                "Provider returned an empty response. Check the model or retry.",
            ));
        }
        return if data["stop_reason"] == "max_tokens" {
            Ok(format!(
                "{answer}\n\n> {}",
                msg(
                    locale,
                    "回复达到长度上限，内容可能不完整。",
                    "Response reached the token limit and may be truncated."
                )
            ))
        } else {
            Ok(answer.into())
        };
    }
    let choice = &data["choices"][0];
    let answer = choice["message"]["content"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            msg(
                locale,
                "服务商未返回有效内容，请检查模型或稍后重试。",
                "Provider returned an empty response. Check the model or retry.",
            )
        })?;
    if choice["finish_reason"] == "length" {
        Ok(format!(
            "{answer}\n\n> {}",
            msg(
                locale,
                "回复达到长度上限，内容可能不完整。",
                "Response reached the token limit and may be truncated."
            )
        ))
    } else {
        Ok(answer.into())
    }
}

fn curl_auth_config(
    protocol: Protocol,
    key: Option<&str>,
    locale: Option<&str>,
) -> Result<String, String> {
    let mut config = String::new();
    if let Some(key) = key {
        if !valid_key(key) {
            return Err(msg(
                locale,
                "API Key 格式错误，请在设置中重新保存。",
                "Invalid API Key format. Please re-save it in Settings.",
            ));
        }
        match protocol {
            Protocol::OpenAi => {
                config.push_str(&format!("header = \"Authorization: Bearer {key}\"\n"))
            }
            Protocol::Anthropic => {
                config.push_str(&format!("header = \"x-api-key: {key}\"\n"));
                config.push_str("header = \"anthropic-version: 2023-06-01\"\n");
            }
        }
    } else if protocol == Protocol::Anthropic {
        config.push_str("header = \"anthropic-version: 2023-06-01\"\n");
    }
    Ok(config)
}

// Both the authorization header and JSON are supplied via stdin, never argv.
// JSON string escaping also keeps log-controlled newlines inside the quoted curl value.
fn curl_config(
    protocol: Protocol,
    key: Option<&str>,
    body: &Value,
    locale: Option<&str>,
) -> Result<String, String> {
    let mut config = curl_auth_config(protocol, key, locale)?;
    let json = body.to_string();
    // Keep data-binary for older curl. For oversized config lines, curl 7.82+
    // concatenates repeated --json arguments verbatim into ONE HTTP request.
    let payload = serde_json::to_string(&json).map_err(|e| e.to_string())?;
    if "data-binary = ".len() + payload.len() + 1 <= 10 * 1024 * 1024 {
        config.push_str("data-binary = ");
        config.push_str(&payload);
        config.push('\n');
    } else {
        drop(payload);
        let mut rest = json.as_str();
        while !rest.is_empty() {
            // Quoting serialized JSON can at most double its UTF-8 size.
            let (part, tail) = rest.split_at(rest.floor_char_boundary(4 * 1024 * 1024));
            // Never let a log-controlled '@' tell curl to read a local file.
            let escaped;
            let part = if let Some(suffix) = part.strip_prefix('@') {
                escaped = format!("\\u0040{suffix}");
                &escaped
            } else {
                part
            };
            config.push_str("json = ");
            config.push_str(&serde_json::to_string(part).map_err(|e| e.to_string())?);
            config.push('\n');
            rest = tail;
        }
    }
    Ok(config)
}

fn start_curl_url(
    provider: &ResolvedProvider,
    url: &str,
    timeout: &str,
    capture_stderr: bool,
    locale: Option<&str>,
) -> Result<std::process::Child, String> {
    // Redirects are never followed. Only loopback hosts may use plain HTTP,
    // and local loopback traffic always bypasses proxies via --noproxy *.
    let mut cmd = system_tool("curl");
    cmd.args([
        "--disable",
        "--silent",
        "--no-buffer",
        "--show-error",
        "--proto",
        if provider.is_local {
            "=http,https"
        } else {
            "=https"
        },
        "--connect-timeout",
        "15",
        "--max-time",
        timeout,
        "--header",
        "Content-Type: application/json",
        "--header",
        concat!("User-Agent: APKDev/", env!("CARGO_PKG_VERSION")),
        "--write-out",
        "\n%{http_code}",
        "--config",
        "-",
    ]);
    match proxy::resolve_for_request(&provider.group, provider.is_local, url) {
        ProxyDirective::Bypass => {
            cmd.args(["--noproxy", "*"]);
        }
        ProxyDirective::Use(proxy_url) => {
            cmd.args(["--proxy", &proxy_url]);
        }
        ProxyDirective::InheritEnv => {}
    }
    cmd.arg(url)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(if capture_stderr {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .spawn()
        .map_err(|_| {
            msg(
                locale,
                "无法启动系统 curl，请检查系统环境。",
                "Unable to launch system curl.",
            )
        })
}

fn start_curl(
    provider: &ResolvedProvider,
    timeout: &str,
    capture_stderr: bool,
    locale: Option<&str>,
) -> Result<std::process::Child, String> {
    start_curl_url(provider, &provider.endpoint, timeout, capture_stderr, locale)
}

fn curl_error(code: Option<i32>, stderr: &str, config: &str, locale: Option<&str>) -> String {
    let en = is_en(locale);
    let lower_err = stderr.to_ascii_lowercase();
    match code {
        Some(2) if config.contains("json = ") => {
            if en {
                "Large requests require curl 7.82+. Upgrade curl or trim the preview log."
            } else {
                "发送超长请求需要 curl 7.82 或更高版本，请升级系统 curl 或精简预览内容。"
            }
        }
        Some(6) => {
            if en {
                "Could not resolve provider hostname. Check DNS or network."
            } else {
                "无法解析服务商域名，请检查 DNS 或网络。"
            }
        }
        Some(7) => {
            if en {
                "Could not connect to the model server. Check that it is running or verify your network/proxy."
            } else {
                "无法连接模型服务，请检查服务是否已启动，或检查网络与代理。"
            }
        }
        Some(28) => {
            let connect_timeout = lower_err.contains("connection timed out")
                || lower_err.contains("failed to connect")
                || lower_err.contains("resolving timed out")
                || lower_err.contains("ssl connection timeout");
            if connect_timeout {
                if en {
                    "Timed out connecting to the model server. Check your network or proxy settings."
                } else {
                    "连接模型服务器超时（未能建立连接），请检查网络或系统代理配置。"
                }
            } else if en {
                "Model response timed out. Please retry or try a faster model."
            } else {
                "模型响应超时，请稍后重试或切换响应更快的模型。"
            }
        }
        Some(35 | 60) => {
            if en {
                "TLS verification failed. Check your network, certificates, and system clock."
            } else {
                "与服务商的 TLS 连接校验失败，请检查网络和系统时间。"
            }
        }
        _ => {
            if en {
                "Could not connect to the model service. Check your network and proxy settings."
            } else {
                "无法连接模型服务，请检查网络和代理设置。"
            }
        }
    }
    .into()
}

fn send_raw(
    provider: &ResolvedProvider,
    body: &Value,
    key: Option<&str>,
    timeout: &str,
    locale: Option<&str>,
) -> Result<String, String> {
    let config = curl_config(provider.protocol, key, body, locale)?;
    let mut child = start_curl(provider, timeout, true, locale)?;
    let sent = child.stdin.take().unwrap().write_all(config.as_bytes());
    let out = child
        .wait_with_output()
        .map_err(|_| msg(locale, "无法读取服务响应。", "Failed to read server response."))?;
    if !out.status.success() || sent.is_err() {
        return Err(curl_error(
            out.status.code(),
            &String::from_utf8_lossy(&out.stderr),
            &config,
            locale,
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn send_get_raw(
    provider: &ResolvedProvider,
    url: &str,
    key: Option<&str>,
    timeout: &str,
    locale: Option<&str>,
) -> Result<String, String> {
    let config = curl_auth_config(provider.protocol, key, locale)?;
    let mut child = start_curl_url(provider, url, timeout, true, locale)?;
    let sent = child.stdin.take().unwrap().write_all(config.as_bytes());
    let out = child
        .wait_with_output()
        .map_err(|_| msg(locale, "无法读取服务响应。", "Failed to read server response."))?;
    if !out.status.success() || sent.is_err() {
        return Err(curl_error(
            out.status.code(),
            &String::from_utf8_lossy(&out.stderr),
            &config,
            locale,
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn send_test(
    provider: &ResolvedProvider,
    body: &Value,
    key: Option<&str>,
    timeout: &str,
    locale: Option<&str>,
) -> Result<String, String> {
    let raw = send_raw(provider, body, key, timeout, locale)?;
    test_response(&raw, provider.protocol, key, locale)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn oversized_requests_report_the_limit_without_echoing_private_data() {
        for status in ["400", "422"] {
            let raw = format!(
                r#"{{"error":{{"message":"Maximum context length exceeded: private"}}}}
{status}"#
            );
            let error = response(&raw, Protocol::OpenAi, None).unwrap_err();
            assert!(error.contains("上下文") && !error.contains("private"));
            let en = response(&raw, Protocol::OpenAi, Some("en")).unwrap_err();
            assert!(en.contains("context") && !en.contains("private"));
        }
        let claude_too_long = r#"{"type":"error","error":{"type":"invalid_request_error","message":"prompt is too long: 210000 tokens > 200000 maximum"}}
400"#;
        assert!(response(claude_too_long, Protocol::Anthropic, Some("en"))
            .unwrap_err()
            .contains("context"));
        let gemini_too_long = r#"[{"error":{"code":400,"message":"Input is too long: private","status":"INVALID_ARGUMENT"}}]
400"#;
        let gemini_err = response(gemini_too_long, Protocol::OpenAi, Some("en")).unwrap_err();
        assert!(gemini_err.contains("context") && !gemini_err.contains("private"));
        assert!(response("private\n413", Protocol::OpenAi, None)
            .unwrap_err()
            .contains("大小限制"));
        assert!(response("other\n400", Protocol::OpenAi, None)
            .unwrap_err()
            .contains("拒绝"));
    }

    #[test]
    fn test_response_handles_thinking_models_and_gemini_error_details_safely() {
        // Thinking model exhausting 16-token budget on internal reasoning still proves connectivity.
        let thinking_200 = r#"{"choices":[{"index":0,"message":{"role":"assistant","content":null},"finish_reason":"length"}]}
200"#;
        assert_eq!(
            test_response(thinking_200, Protocol::OpenAi, Some("demo-key-123"), None).unwrap(),
            "OK"
        );
        // Empty JSON object still fails.
        assert!(test_response("{}\n200", Protocol::OpenAi, None, None).is_err());

        // Gemini array-wrapped 404 surfaces the model-not-found detail during connectivity test.
        let gemini_404 = r#"[{"error":{"code":404,"message":"models/gemini-2.5-flash is not found for API version v1beta.","status":"NOT_FOUND"}}]
404"#;
        let err_zh =
            test_response(gemini_404, Protocol::OpenAi, Some("demo-key-123"), None).unwrap_err();
        assert!(err_zh.contains("HTTP 404") && err_zh.contains("models/gemini-2.5-flash"));
        let err_en =
            test_response(gemini_404, Protocol::OpenAi, Some("demo-key-123"), Some("en"))
                .unwrap_err();
        assert!(err_en.contains("HTTP 404") && err_en.contains("Detail: models/gemini-2.5-flash"));

        // Never echo back an API key if an upstream error includes it.
        let leaked = r#"{"error":{"message":"Invalid key demo-key-123456"}}
400"#;
        let safe_err =
            test_response(leaked, Protocol::OpenAi, Some("demo-key-123456"), Some("en"))
                .unwrap_err();
        assert!(!safe_err.contains("demo-key-123456"));

        // OpenAI 429 insufficient_quota is distinguished from transient rate limiting.
        let quota_429 = r#"{"error":{"message":"You exceeded your current quota, please check your plan and billing details.","type":"insufficient_quota","code":"insufficient_quota"}}
429"#;
        let quota_zh = test_response(quota_429, Protocol::OpenAi, None, None).unwrap_err();
        assert!(quota_zh.contains("额度不足") && quota_zh.contains("exceeded your current quota"));
        let quota_en = test_response(quota_429, Protocol::OpenAi, None, Some("en")).unwrap_err();
        assert!(quota_en.contains("quota exhausted"));
        // Normal response() still does not echo raw body text on 429.
        let prod_quota = response(quota_429, Protocol::OpenAi, None).unwrap_err();
        assert!(prod_quota.contains("额度不足") && !prod_quota.contains("plan and billing"));

        // xAI top-level string error on 403 (e.g., no team credits) is surfaced cleanly without leaking keys.
        let xai_403 = r#"{"code":"Some resource has been exhausted","error":"Your newly created team doesn't have any credits or licenses yet."}
403"#;
        let xai_err = test_response(xai_403, Protocol::OpenAi, Some("xai-secret-key"), None).unwrap_err();
        assert!(xai_err.contains("余额不足") && xai_err.contains("doesn't have any credits"));
        let xai_leaked = r#"{"error":"Bad key xai-secret-key"}
401"#;
        assert!(!test_response(xai_leaked, Protocol::OpenAi, Some("xai-secret-key"), None)
            .unwrap_err()
            .contains("xai-secret-key"));

        // OpenAI uses max_completion_tokens for compatibility with newer reasoning/GPT models.
        test_connection(
            "openai",
            "gpt-6-luna",
            Some("sk-demo-openai"),
            None,
            None,
            |p, body, _, timeout, locale| {
                assert_eq!(body["max_completion_tokens"], 512);
                assert!(body.get("max_tokens").is_none());
                assert_eq!(timeout, "45");
                test_response(
                    r#"{"choices":[{"message":{"content":"OK"}}]}
200"#,
                    p.protocol,
                    None,
                    locale,
                )
            },
        )
        .unwrap();
    }

    #[test]
    fn timeout_messages_and_gemini_reasoning_effort() {
        assert!(curl_error(
            Some(28),
            "curl: (28) Failed to connect to generativelanguage.googleapis.com port 443 after 15001 ms: Connection timed out",
            "",
            None
        )
        .contains("代理"));
        assert!(curl_error(
            Some(28),
            "curl: (28) Operation timed out after 30001 milliseconds with 0 bytes received",
            "",
            None
        )
        .contains("响应超时"));

        // Gemini connectivity test sets low reasoning effort, ample thinking budget, and 60s timeout.
        test_connection(
            "gemini",
            "gemini-flash-latest",
            Some("demo-gemini-key"),
            None,
            None,
            |p, body, _, timeout, locale| {
                assert_eq!(body["reasoning_effort"], "low");
                assert_eq!(body["max_tokens"], 1024);
                assert_eq!(timeout, "60");
                test_response(
                    r#"{"choices":[{"message":{"content":"OK"}}]}
200"#,
                    p.protocol,
                    None,
                    locale,
                )
            },
        )
        .unwrap();
    }

    #[test]
    fn large_json_config_roundtrips_across_utf8_and_file_reference_boundaries() {
        let prefix = "a".repeat(4 * 1024 * 1024 - r#"{"log":""#.len());
        let body = json!({"log": format!("{prefix}@file{}", "测".repeat(3 * 1024 * 1024))});
        let config = curl_config(Protocol::OpenAi, Some("sk-test"), &body, None).unwrap();
        let mut joined = String::new();
        for line in config.lines().skip(1) {
            assert!(line.len() < 10 * 1024 * 1024);
            let chunk: String =
                serde_json::from_str(line.strip_prefix("json = ").unwrap()).unwrap();
            assert!(!chunk.starts_with('@'));
            joined.push_str(&chunk);
        }
        assert!(joined.contains(r"\u0040file"));
        assert!(serde_json::from_str::<Value>(&joined).unwrap() == body);
    }

    #[test]
    fn connectivity_uses_selected_model_temporary_key_and_only_a_fixed_prompt() {
        test_connection(
            "deepseek",
            "deepseek-v4-pro",
            Some("  sk-fixture  "),
            None,
            None,
            |p, body, key, timeout, locale| {
                assert_eq!(key, Some("sk-fixture"));
                assert_eq!(p.endpoint, "https://api.deepseek.com/chat/completions");
                assert_eq!(body["model"], "deepseek-v4-pro");
                assert_eq!(
                    body["messages"],
                    json!([{"role":"user","content":"Reply with OK."}])
                );
                assert_eq!(body["max_tokens"], 16);
                assert_eq!(timeout, "30");
                assert!(!body.to_string().contains("sk-fixture"));
                response(
                    r#"{"choices":[{"message":{"content":"OK"}}]}
200"#,
                    p.protocol,
                    locale,
                )
            },
        )
        .unwrap();
        for (model, token) in [("bad model", "sk-demo"), ("deepseek-flash", "bad key")] {
            assert!(
                test_connection("deepseek", model, Some(token), None, None, |_, _, _, _, _| panic!())
                    .is_err()
            );
        }
        let failure = test_connection(
            "deepseek",
            "deepseek-flash",
            Some("sk-demo"),
            None,
            None,
            |p, _, _, _, locale| response("rejected\n401", p.protocol, locale),
        )
        .unwrap_err();
        assert!(failure.contains("认证失败"));
    }

    #[test]
    fn no_key_in_request_body_or_errors_and_no_curl_config_injection() {
        let body = json!({"input":"log\n\"url = https://example.org/\"\n中文\\r\\n"});
        let config = curl_config(Protocol::OpenAi, Some("sk-sample"), &body, None).unwrap();
        assert_eq!(config.lines().count(), 2);
        let payload = config
            .lines()
            .nth(1)
            .unwrap()
            .strip_prefix("data-binary = ")
            .unwrap();
        let decoded: String = serde_json::from_str(payload).unwrap();
        assert_eq!(serde_json::from_str::<Value>(&decoded).unwrap(), body);
        assert!(!decoded.contains("sk-sample"));
        assert!(!valid_key("sk-sample\nextra"));
        assert!(provider("https://example.org").is_err());
        for code in ["401", "402", "429", "500"] {
            assert!(!response(&format!("secret-message\n{code}"), Protocol::OpenAi, None)
                .unwrap_err()
                .contains("secret-message"));
        }
        assert!(response("{}\n200", Protocol::OpenAi, None).is_err());
    }

    #[test]
    fn anthropic_and_curated_providers_use_proper_protocols_and_headers() {
        // Anthropic splits system message, uses x-api-key + anthropic-version, and parses content blocks.
        let claude = resolve_provider("anthropic", "claude-sonnet-4-20250514", None, Some("en")).unwrap();
        assert_eq!(claude.protocol, Protocol::Anthropic);
        assert_eq!(claude.endpoint, "https://api.anthropic.com/v1/messages");
        assert!(!claude.stream_usage_opt);
        let req = body(
            &claude,
            "claude-sonnet-4-20250514",
            json!([
                {"role": "system", "content": "Diagnose Android logs."},
                {"role": "user", "content": "Why did it crash?"}
            ]),
            4096,
        );
        assert_eq!(req["system"], "Diagnose Android logs.");
        assert_eq!(req["messages"], json!([{"role": "user", "content": "Why did it crash?"}]));
        let cfg = curl_config(claude.protocol, Some("sk-ant-demo"), &req, Some("en")).unwrap();
        assert!(cfg.contains("x-api-key: sk-ant-demo"));
        assert!(cfg.contains("anthropic-version: 2023-06-01"));
        assert!(!cfg.contains("Authorization:"));
        let ok = response(
            r#"{"content":[{"type":"text","text":"OK"}],"stop_reason":"end_turn"}
200"#,
            Protocol::Anthropic,
            Some("en"),
        )
        .unwrap();
        assert_eq!(ok, "OK");

        // Mistral disables stream_options to avoid HTTP 422 on native endpoint.
        let mistral = resolve_provider("mistral", "mistral-large-latest", None, None).unwrap();
        assert!(!mistral.stream_usage_opt);

        // Curated CN/global/local providers resolve cleanly.
        for (id, model) in [
            ("qwen", "qwen-plus"),
            ("zhipu", "glm-4.5"),
            ("moonshot", "kimi-k2-0711-preview"),
            ("volcengine", "ep-custom-endpoint"),
            ("siliconflow", "deepseek-ai/DeepSeek-V3"),
            ("minimax", "MiniMax-Text-01"),
            ("gemini", "gemini-flash-latest"),
            ("xai", "grok-3-mini"),
            ("groq", "llama-3.3-70b-versatile"),
            ("lmstudio", "qwen2.5-coder-7b-instruct"),
        ] {
            let p = resolve_provider(id, model, None, None).unwrap();
            assert!(!p.endpoint.is_empty());
        }
    }

    #[test]
    fn custom_endpoints_enforce_https_allow_loopback_http_and_isolate_vault_accounts() {
        // Remote HTTPS auto-completes /chat/completions and isolates by origin.
        let (ep_a, origin_a, local_a) = normalize_endpoint("https://api.alpha.dev/v1/", None).unwrap();
        assert_eq!(ep_a, "https://api.alpha.dev/v1/chat/completions");
        assert_eq!(origin_a, "https://api.alpha.dev");
        assert!(!local_a);

        let (ep_b, origin_b, _) = normalize_endpoint("https://api.beta.dev/v1/chat/completions", None).unwrap();
        assert_eq!(ep_b, "https://api.beta.dev/v1/chat/completions");
        assert_ne!(origin_a, origin_b);

        let resolved_a = resolve_provider("custom", "my-model", Some("https://api.alpha.dev/v1"), None).unwrap();
        let resolved_b = resolve_provider("custom", "my-model", Some("https://api.beta.dev/v1"), None).unwrap();
        assert_ne!(resolved_a.vault_account, resolved_b.vault_account);
        assert!(!resolved_a.key_optional);

        // Non-loopback HTTP and embedded credentials are rejected.
        assert!(normalize_endpoint("http://api.alpha.dev/v1", None).is_err());
        assert!(normalize_endpoint("https://user:pass@api.alpha.dev/v1", None).is_err());
        assert!(normalize_endpoint("https://api.alpha.dev/v1?x=1", None).is_err());

        // Local Ollama / LM Studio loopback HTTP works with optional key.
        let ollama = resolve_provider("ollama", "qwen2.5-coder:7b", Some("http://127.0.0.1:11434"), None).unwrap();
        assert_eq!(ollama.endpoint, "http://127.0.0.1:11434/v1/chat/completions");
        assert!(ollama.is_local);
        assert!(ollama.key_optional);
        assert_eq!(ollama.vault_account, "endpoint:http://127.0.0.1:11434");

        // Local test_connection succeeds without any API key and without Authorization header.
        test_connection(
            "ollama",
            "qwen2.5-coder:7b",
            Some(""),
            Some("http://127.0.0.1:11434/v1"),
            Some("en"),
            |p, body, key, _, locale| {
                assert!(key.is_none());
                assert!(p.is_local);
                assert!(body.get("thinking").is_none());
                let cfg = curl_config(p.protocol, key, body, locale).unwrap();
                assert!(!cfg.contains("Authorization:"));
                response(
                    r#"{"choices":[{"message":{"content":"OK"}}]}
200"#,
                    p.protocol,
                    locale,
                )
            },
        )
        .unwrap();
    }

    #[test]
    fn fetches_and_filters_provider_model_lists_across_protocols() {
        // Gemini strips "models/" prefix and filters out embedding/imagen/veo models.
        let gemini_models = fetch_models_with(
            "gemini",
            Some("demo-key-123"),
            None,
            None,
            |p, url, key, _, _| {
                assert_eq!(
                    url,
                    "https://generativelanguage.googleapis.com/v1beta/openai/models"
                );
                assert_eq!(key, Some("demo-key-123"));
                assert_eq!(p.protocol, Protocol::OpenAi);
                Ok(r#"{"data":[{"id":"models/text-embedding-004"},{"id":"models/gemini-3.5-flash-lite"},{"id":"models/imagen-3.0"},{"id":"models/gemini-3.8-flash"}]}"#.to_owned() + "\n200")
            },
        )
        .unwrap();
        assert_eq!(
            gemini_models,
            vec!["gemini-3.5-flash-lite", "gemini-3.8-flash"]
        );

        // Anthropic uses /v1/models endpoint and sorts newest created first when timestamps exist.
        let claude_models = fetch_models_with(
            "anthropic",
            Some("sk-ant-demo"),
            None,
            Some("en"),
            |p, url, _, _, _| {
                assert_eq!(url, "https://api.anthropic.com/v1/models");
                assert_eq!(p.protocol, Protocol::Anthropic);
                Ok(r#"{"data":[{"id":"claude-haiku-5-5","created":100},{"id":"claude-sonnet-5-6","created":200}]}"#.to_owned() + "\n200")
            },
        )
        .unwrap();
        assert_eq!(claude_models, vec!["claude-sonnet-5-6", "claude-haiku-5-5"]);

        // Local Ollama fetches installed models without requiring an API key.
        let ollama_models = fetch_models_with(
            "ollama",
            Some(""),
            Some("http://127.0.0.1:11434/v1"),
            None,
            |p, url, key, _, _| {
                assert!(p.is_local);
                assert!(key.is_none());
                assert_eq!(url, "http://127.0.0.1:11434/v1/models");
                Ok(r#"{"data":[{"id":"llama3.2:latest"},{"id":"qwen2.5-coder:7b"}]}"#.to_owned()
                    + "\n200")
            },
        )
        .unwrap();
        assert_eq!(ollama_models, vec!["llama3.2:latest", "qwen2.5-coder:7b"]);
    }
}
