//! Streaming chat completions. Only a complete SSE stream can commit a turn.
use super::{
    body, check_status, curl_config, curl_error, is_en, load_optional_key, start_curl, Protocol,
    ResolvedProvider,
};
use serde::Serialize;
use serde_json::{json, Value};
use std::{
    io::{BufRead, BufReader, Write},
    process::Child,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
};

#[derive(Default)]
pub struct Generation {
    active: Mutex<Option<Arc<Job>>>,
}

impl Generation {
    pub fn is_active(&self) -> bool {
        self.active
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_some()
    }
    pub fn begin(&self) -> Result<Arc<Job>, String> {
        let mut active = self.active.lock().unwrap();
        if active.is_some() {
            return Err("已有回答正在生成。".into());
        }
        let job = Arc::new(Job::default());
        *active = Some(job.clone());
        Ok(job)
    }
    pub fn finish(&self) {
        self.active.lock().unwrap().take();
    }
    pub fn stop(&self) {
        if let Some(job) = self.active.lock().unwrap().as_ref() {
            job.cancelled.store(true, Ordering::Release);
            if let Some(child) = job.child.lock().unwrap().as_mut() {
                let _ = child.kill();
            }
        }
    }
}

#[tauri::command]
pub fn stop_generation(state: tauri::State<'_, Generation>) {
    state.stop();
}

#[derive(Default)]
pub struct Job {
    cancelled: AtomicBool,
    child: Mutex<Option<Child>>,
}

#[derive(Clone, Debug, Serialize, serde::Deserialize)]
pub struct Usage {
    pub input: u64,
    pub output: u64,
    cached: Option<u64>,
}

impl Usage {
    fn parse(value: &Value) -> Option<Self> {
        Some(Self {
            input: value["prompt_tokens"].as_u64()?,
            output: value["completion_tokens"].as_u64()?,
            cached: value["prompt_cache_hit_tokens"]
                .as_u64()
                .or_else(|| value["prompt_tokens_details"]["cached_tokens"].as_u64()),
        })
    }
}

#[derive(Debug, Serialize)]
pub struct Reply {
    pub answer: String,
    pub usage: Option<Usage>,
}

fn read_stream(
    reader: impl BufRead,
    locale: Option<&str>,
    allow_missing_finish: bool,
    mut emit: impl FnMut(&str),
) -> Result<Reply, String> {
    let en = is_en(locale);
    let mut answer = String::new();
    let mut usage = None;
    let mut done = false;
    let mut finish = None;
    let mut error_body = String::new();
    let mut status = String::new();
    for line in reader.lines() {
        let line = line.map_err(|_| {
            if en {
                "Failed to read model stream."
            } else {
                "无法读取模型回复。"
            }
        })?;
        let line = line.trim();
        if line.is_empty() || line.starts_with(':') || line.starts_with("event:") {
            continue;
        }
        let Some(data) = line.strip_prefix("data:") else {
            // curl writes the HTTP status on a separate final line.
            if line.len() == 3 && line.bytes().all(|b| b.is_ascii_digit()) {
                status = line.to_owned();
            } else {
                error_body.push_str(line);
            }
            continue;
        };
        if data.trim() == "[DONE]" {
            done = true;
            continue;
        }
        let event: Value = serde_json::from_str(data).map_err(|_| {
            if en {
                "Malformed streaming chunk from model. Please retry."
            } else {
                "模型回复格式错误，请重试。"
            }
        })?;
        if done || !event["error"].is_null() {
            return Err(if en {
                "Generation interrupted. Please retry."
            } else {
                "生成中断，请重试。"
            }
            .into());
        }
        if let Some(counts) = Usage::parse(&event["usage"]) {
            usage = Some(counts);
        }
        let choice = &event["choices"][0];
        if let Some(text) = choice["delta"]["content"]
            .as_str()
            .filter(|s| !s.is_empty())
        {
            answer.push_str(text);
            emit(text);
        }
        if let Some(reason) = choice["finish_reason"].as_str() {
            finish = Some(reason.to_owned());
        }
    }
    check_status(&status, &error_body, locale)?;
    if !done || answer.trim().is_empty() {
        return Err(if en {
            "Incomplete reply received. Please retry."
        } else {
            "未收到完整回复，请重试。"
        }
        .into());
    }
    let finish_lower = finish.as_deref().map(str::to_ascii_lowercase);
    match finish_lower.as_deref() {
        Some("stop") => {}
        None if allow_missing_finish => {}
        Some("length") => answer.push_str(if en {
            "\n\n> Response reached the token limit and may be truncated."
        } else {
            "\n\n> 回复达到长度上限，内容可能不完整。"
        }),
        Some("content_filter") => {
            return Err(if en {
                "Response was blocked by the provider's content filter."
            } else {
                "回复触发了服务商的内容限制。"
            }
            .into())
        }
        _ => {
            return Err(if en {
                "Generation did not finish normally. Please retry."
            } else {
                "生成未正常结束，请重试。"
            }
            .into())
        }
    }
    Ok(Reply { answer, usage })
}

fn read_stream_anthropic(
    reader: impl BufRead,
    locale: Option<&str>,
    mut emit: impl FnMut(&str),
) -> Result<Reply, String> {
    let en = is_en(locale);
    let mut answer = String::new();
    let mut input_tokens: Option<u64> = None;
    let mut output_tokens: Option<u64> = None;
    let mut cached_tokens: Option<u64> = None;
    let mut done = false;
    let mut stop_reason: Option<String> = None;
    let mut error_body = String::new();
    let mut status = String::new();

    for line in reader.lines() {
        let line = line.map_err(|_| {
            if en {
                "Failed to read model stream."
            } else {
                "无法读取模型回复。"
            }
        })?;
        let line = line.trim();
        if line.is_empty() || line.starts_with(':') || line.starts_with("event:") {
            continue;
        }
        let Some(data) = line.strip_prefix("data:") else {
            if line.len() == 3 && line.bytes().all(|b| b.is_ascii_digit()) {
                status = line.to_owned();
            } else {
                error_body.push_str(line);
            }
            continue;
        };
        let event: Value = serde_json::from_str(data).map_err(|_| {
            if en {
                "Malformed streaming chunk from model. Please retry."
            } else {
                "模型回复格式错误，请重试。"
            }
        })?;
        if done {
            return Err(if en {
                "Generation interrupted. Please retry."
            } else {
                "生成中断，请重试。"
            }
            .into());
        }
        match event["type"].as_str().unwrap_or("") {
            "message_start" => {
                let u = &event["message"]["usage"];
                if let Some(n) = u["input_tokens"].as_u64() {
                    input_tokens = Some(n);
                }
                if let Some(n) = u["cache_read_input_tokens"].as_u64() {
                    cached_tokens = Some(n);
                }
            }
            "content_block_delta" => {
                let delta = &event["delta"];
                if delta["type"] == "text_delta" {
                    if let Some(text) = delta["text"].as_str().filter(|s| !s.is_empty()) {
                        answer.push_str(text);
                        emit(text);
                    }
                }
            }
            "message_delta" => {
                if let Some(reason) = event["delta"]["stop_reason"].as_str() {
                    stop_reason = Some(reason.to_owned());
                }
                if let Some(n) = event["usage"]["output_tokens"].as_u64() {
                    output_tokens = Some(n);
                }
            }
            "message_stop" => {
                done = true;
            }
            "error" => {
                return Err(if en {
                    "Generation interrupted. Please retry."
                } else {
                    "生成中断，请重试。"
                }
                .into());
            }
            _ => {}
        }
    }

    check_status(&status, &error_body, locale)?;
    if !done || answer.trim().is_empty() {
        return Err(if en {
            "Incomplete reply received. Please retry."
        } else {
            "未收到完整回复，请重试。"
        }
        .into());
    }
    match stop_reason.as_deref() {
        Some("end_turn" | "stop_sequence") => {}
        Some("max_tokens") => answer.push_str(if en {
            "\n\n> Response reached the token limit and may be truncated."
        } else {
            "\n\n> 回复达到长度上限，内容可能不完整。"
        }),
        Some("refusal") => {
            return Err(if en {
                "Response was blocked by the provider's content filter."
            } else {
                "回复触发了服务商的内容限制。"
            }
            .into())
        }
        _ => {
            return Err(if en {
                "Generation did not finish normally. Please retry."
            } else {
                "生成未正常结束，请重试。"
            }
            .into())
        }
    }
    let usage = match (input_tokens, output_tokens) {
        (Some(input), Some(output)) => Some(Usage {
            input,
            output,
            cached: cached_tokens,
        }),
        _ => None,
    };
    Ok(Reply { answer, usage })
}

impl Job {
    fn check(&self, locale: Option<&str>) -> Result<(), String> {
        if self.cancelled.load(Ordering::Acquire) {
            Err(if is_en(locale) {
                "Stopped generation."
            } else {
                "已停止生成。"
            }
            .into())
        } else {
            Ok(())
        }
    }
    pub fn run(
        &self,
        provider: &ResolvedProvider,
        model: &str,
        messages: Value,
        locale: Option<&str>,
        emit: impl FnMut(&str),
    ) -> Result<Reply, String> {
        self.check(locale)?;
        let key = load_optional_key(provider, None, locale)?;
        let budget = if matches!(provider.id.as_str(), "gemini" | "anthropic" | "openai") {
            8192
        } else {
            4096
        };
        let mut payload = body(provider, model, messages, budget);
        payload["stream"] = json!(true);
        if provider.protocol == Protocol::OpenAi && provider.stream_usage_opt {
            payload["stream_options"] = json!({"include_usage":true});
        }
        let config = curl_config(provider.protocol, key.as_deref(), &payload, locale)?;
        drop(payload);
        let (mut stdin, stdout) = {
            let mut slot = self.child.lock().unwrap();
            self.check(locale)?;
            let mut child = start_curl(provider, "180", false, locale)?;
            let pipes = (child.stdin.take().unwrap(), child.stdout.take().unwrap());
            *slot = Some(child);
            pipes
        };
        let sent = stdin.write_all(config.as_bytes());
        drop(stdin);
        let reply = match provider.protocol {
            Protocol::OpenAi => {
                read_stream(BufReader::new(stdout), locale, provider.is_local, emit)
            }
            Protocol::Anthropic => read_stream_anthropic(BufReader::new(stdout), locale, emit),
        };
        let mut child = self.child.lock().unwrap().take().unwrap();
        let status = child.wait().map_err(|_| {
            if is_en(locale) {
                "Failed to read model request exit status."
            } else {
                "无法获取模型请求状态。"
            }
        })?;
        self.check(locale)?;
        if !status.success() || sent.is_err() {
            return Err(curl_error(status.code(), "", &config, locale));
        }
        reply
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emits_in_order_and_counts_final_usage() {
        let data = r#": keep-alive

data: {"choices":[{"delta":{"content":"启动"}}]}
data: {"choices":[{"delta":{"content":"失败"},"finish_reason":"stop"}]}
data: {"choices":[],"usage":{"prompt_tokens":105,"completion_tokens":12,"prompt_cache_hit_tokens":66}}
data: [DONE]

200"#;
        let mut parts = vec![];
        let reply = read_stream(data.as_bytes(), None, false, |s| parts.push(s.to_owned())).unwrap();
        assert_eq!(parts, ["启动", "失败"]);
        assert_eq!(reply.answer, "启动失败");
        let counts = reply.usage.unwrap();
        assert_eq!(
            (counts.input, counts.output, counts.cached),
            (105, 12, Some(66))
        );
        assert!(read_stream(data.replace("data: [DONE]", "").as_bytes(), None, false, |_| {}).is_err());
        assert!(read_stream(
            data.replace("stop", "insufficient_system_resource")
                .as_bytes(),
            None,
            false,
            |_| {}
        )
        .is_err());
        assert!(read_stream(&b"secret\n401"[..], None, false, |_| {})
            .unwrap_err()
            .contains("认证失败"));
        assert!(read_stream(&b"secret\n401"[..], Some("en"), false, |_| {})
            .unwrap_err()
            .contains("Authentication failed"));
    }

    #[test]
    fn anthropic_sse_stream_emits_text_and_counts_usage() {
        let data = r#"event: message_start
data: {"type":"message_start","message":{"usage":{"input_tokens":220,"cache_read_input_tokens":40}}}

event: content_block_start
data: {"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}

event: ping
data: {"type":"ping"}

event: content_block_delta
data: {"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Crash "}}

event: content_block_delta
data: {"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"root cause"}}

event: message_delta
data: {"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":18}}

event: message_stop
data: {"type":"message_stop"}

200"#;
        let mut parts = vec![];
        let reply =
            read_stream_anthropic(data.as_bytes(), Some("en"), |s| parts.push(s.to_owned()))
                .unwrap();
        assert_eq!(parts, ["Crash ", "root cause"]);
        assert_eq!(reply.answer, "Crash root cause");
        let counts = reply.usage.unwrap();
        assert_eq!(
            (counts.input, counts.output, counts.cached),
            (220, 18, Some(40))
        );
        assert!(
            read_stream_anthropic(data.replace("message_stop", "ping").as_bytes(), Some("en"), |_| {})
                .is_err()
        );
        assert!(read_stream_anthropic(&b"denied\n401"[..], Some("en"), |_| {})
            .unwrap_err()
            .contains("Authentication failed"));
    }

    #[cfg(unix)]
    #[test]
    fn stop_terminates_a_live_child() {
        use std::time::Duration;
        use wait_timeout::ChildExt;
        let state = Generation::default();
        let job = state.begin().unwrap();
        let child = std::process::Command::new("/bin/sleep")
            .arg("10")
            .spawn()
            .unwrap();
        *job.child.lock().unwrap() = Some(child);
        state.stop();
        let mut child = job.child.lock().unwrap().take().unwrap();
        let status = child.wait_timeout(Duration::from_secs(2)).unwrap().unwrap();
        assert!(!status.success());
        assert!(job.check(None).is_err());
    }

    #[test]
    fn cancel_before_spawn_does_not_cancel_next_turn() {
        let state = Generation::default();
        let first = state.begin().unwrap();
        assert!(state.begin().is_err());
        state.stop();
        assert!(first.check(None).is_err());
        state.finish();
        assert!(state.begin().unwrap().check(None).is_ok());
    }
}
