use crate::ai_providers::adapters::{
    for_each_sse_event, ChatMessage, ChatRole, CompletionResponse, ConnectionCheckResult,
    StreamChunk, ToolCallSpec, ToolDefinition,
};
use crate::ai_providers::config::{ProviderConfig, ProviderKind};
use crate::error::{ZeorError, ZeorResult};
use reqwest::Client;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::time::Instant;

fn trim_trailing_slash(url: &str) -> &str {
    url.trim().trim_end_matches('/')
}

pub async fn list_models(client: &Client, cfg: &ProviderConfig) -> ZeorResult<ConnectionCheckResult> {
    let start = Instant::now();
    let url = format!("{}/models", trim_trailing_slash(&cfg.base_url));
    let mut req = client.get(&url);
    if let Some(key) = cfg.api_key.as_deref().map(str::trim).filter(|k| !k.is_empty()) {
        req = req.bearer_auth(key);
    }
    let resp = req.send().await.map_err(|e| {
        ZeorError::new("NETWORK_ERROR", format!("Connection failed to {}: {e}", cfg.base_url), true)
    })?;
    let status = resp.status();
    let latency_ms = start.elapsed().as_millis() as u64;
    if !status.is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Err(map_http_error(status.as_u16(), &body));
    }
    let json_body: Value = resp.json().await.map_err(|e| {
        ZeorError::new("PARSE_ERROR", format!("Invalid /models JSON: {e}"), false)
    })?;
    let raw_models = json_body
        .get("data")
        .and_then(|d| d.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|item| item.get("id").and_then(|v| v.as_str()).map(ToOwned::to_owned))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    let mut models: Vec<String> = raw_models
        .iter()
        .filter(|id| is_likely_chat_model(id))
        .cloned()
        .collect();
    if models.is_empty() {
        models = raw_models;
    }
    models.sort_by_key(|m| model_priority_key(m));

    let model_found = models.is_empty() || models.iter().any(|m| m == cfg.model_id.trim());
    let message = if model_found {
        format!("Connected ({} working models found)", models.len())
    } else {
        format!(
            "Endpoint reachable ({} working models listed; configured model '{}' not in list)",
            models.len(),
            cfg.model_id
        )
    };
    Ok(ConnectionCheckResult {
        ok: true,
        latency_ms,
        available_models: models,
        message,
    })
}

fn is_likely_chat_model(id: &str) -> bool {
    let lower = id.to_ascii_lowercase();
    let non_chat_markers = [
        "whisper",
        "tts-",
        "dall-e",
        "embedding",
        "embed-",
        "moderation",
        "rerank",
        "bge-",
        "nv-embed",
        "text-similarity",
        "image-gen",
        "imagen",
        "sora",
        "audio",
        "realtime",
        "transcribe",
    ];
    !non_chat_markers.iter().any(|m| lower.contains(m))
}

fn model_priority_key(id: &str) -> (u8, String) {
    let lower = id.to_ascii_lowercase();
    let tier = if lower.contains("coder") || lower.contains("code") || lower.contains("gpt-4.1") || lower.contains("claude-sonnet-4") {
        0
    } else if lower.contains("llama-3.3") || lower.contains("deepseek-chat") || lower.contains("deepseek-r1") || lower.contains("qwen2.5") || lower.contains("gpt-4o") {
        1
    } else {
        2
    };
    (tier, lower)
}

pub fn build_chat_payload(
    cfg: &ProviderConfig,
    messages: &[ChatMessage],
    tools: &[ToolDefinition],
    stream: bool,
) -> Value {
    let api_messages: Vec<Value> = messages
        .iter()
        .map(|msg| match msg.role {
            ChatRole::System => json!({ "role": "system", "content": msg.content }),
            ChatRole::User => json!({ "role": "user", "content": msg.content }),
            ChatRole::Assistant => {
                if msg.tool_calls.is_empty() {
                    json!({ "role": "assistant", "content": msg.content })
                } else {
                    let calls: Vec<Value> = msg
                        .tool_calls
                        .iter()
                        .map(|tc| {
                            json!({
                                "id": tc.id,
                                "type": "function",
                                "function": {
                                    "name": tc.name,
                                    "arguments": serde_json::to_string(&tc.arguments).unwrap_or_else(|_| "{}".to_string())
                                }
                            })
                        })
                        .collect();
                    json!({
                        "role": "assistant",
                        "content": if msg.content.is_empty() { Value::Null } else { json!(msg.content) },
                        "tool_calls": calls
                    })
                }
            }
            ChatRole::Tool => json!({
                "role": "tool",
                "tool_call_id": msg.tool_call_id.clone().unwrap_or_default(),
                "content": msg.content
            }),
        })
        .collect();

    let mut body = json!({
        "model": cfg.model_id.trim(),
        "messages": api_messages,
        "stream": stream
    });

    if cfg.kind == ProviderKind::Ollama {
        body["keep_alive"] = json!("10m");
    }

    if !tools.is_empty() {
        let mapped_tools: Vec<Value> = tools
            .iter()
            .map(|t| {
                json!({
                    "type": "function",
                    "function": {
                        "name": t.name,
                        "description": t.description,
                        "parameters": t.parameters
                    }
                })
            })
            .collect();
        body["tools"] = Value::Array(mapped_tools);
        body["tool_choice"] = json!("auto");
    }

    body
}

pub async fn stream_chat<F>(
    client: &Client,
    cfg: &ProviderConfig,
    messages: &[ChatMessage],
    tools: &[ToolDefinition],
    mut on_chunk: F,
) -> ZeorResult<CompletionResponse>
where
    F: FnMut(StreamChunk<'_>) + Send,
{
    let url = format!("{}/chat/completions", trim_trailing_slash(&cfg.base_url));
    let payload = build_chat_payload(cfg, messages, tools, true);

    let resp = send_chat_request(client, &url, cfg.api_key.as_deref(), &payload).await?;
    let status = resp.status();
    if !status.is_success() {
        let err_body = resp.text().await.unwrap_or_default();
        // Local/small models sometimes reject tool schemas; retry seamlessly without tools.
        if !tools.is_empty() && (status.as_u16() == 400 || status.as_u16() == 422) {
            let fallback_payload = build_chat_payload(cfg, messages, &[], true);
            let retry_resp =
                send_chat_request(client, &url, cfg.api_key.as_deref(), &fallback_payload).await?;
            if retry_resp.status().is_success() {
                return consume_chat_response(retry_resp, &mut on_chunk).await;
            }
        }
        return Err(map_http_error(status.as_u16(), &err_body));
    }

    consume_chat_response(resp, &mut on_chunk).await
}

async fn send_chat_request(
    client: &Client,
    url: &str,
    api_key: Option<&str>,
    payload: &Value,
) -> ZeorResult<reqwest::Response> {
    let mut req = client
        .post(url)
        .header(reqwest::header::ACCEPT_ENCODING, "identity")
        .json(payload);
    if let Some(key) = api_key.map(str::trim).filter(|k| !k.is_empty()) {
        req = req.bearer_auth(key);
    }
    req.send()
        .await
        .map_err(|e| ZeorError::new("NETWORK_ERROR", format!("Request failed: {e}"), true))
}

async fn consume_chat_response<F: FnMut(StreamChunk<'_>) + Send>(
    resp: reqwest::Response,
    on_chunk: &mut F,
) -> ZeorResult<CompletionResponse> {
    let content_type = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();

    if !content_type.contains("text/event-stream") {
        let body: Value = resp.json().await.map_err(|e| {
            ZeorError::new("PARSE_ERROR", format!("Invalid completion JSON: {e}"), false)
        })?;
        return parse_non_streaming_response(&body, &mut |delta| on_chunk(StreamChunk::Text(delta)));
    }

    let mut acc = SseStreamAcc::new();

    for_each_sse_event(resp, |_event, data| {
        if let Ok(parsed) = serde_json::from_str::<Value>(data) {
            acc.apply_chunk(&parsed, on_chunk);
        }
    })
    .await?;

    acc.finish(on_chunk)
}

struct SseStreamAcc {
    full_text: String,
    finish_reason: String,
    partial_calls: BTreeMap<usize, (String, String, String)>,
    last_call_idx: Option<usize>,
    reasoning_chars: usize,
    think_filter: ThinkTagFilter,
}

impl SseStreamAcc {
    fn new() -> Self {
        Self {
            full_text: String::new(),
            finish_reason: String::from("stop"),
            partial_calls: BTreeMap::new(),
            last_call_idx: None,
            reasoning_chars: 0,
            think_filter: ThinkTagFilter::default(),
        }
    }

    fn apply_chunk<F: FnMut(StreamChunk<'_>)>(&mut self, parsed: &Value, on_chunk: &mut F) {
        let Some(choice) = parsed.get("choices").and_then(|c| c.as_array()).and_then(|a| a.first()) else {
            return;
        };
        if let Some(reason) = choice.get("finish_reason").and_then(|r| r.as_str()) {
            self.finish_reason.clear();
            self.finish_reason.push_str(reason);
        }
        let Some(delta) = choice.get("delta") else {
            return;
        };
        if let Some(reasoning) = delta
            .get("reasoning_content")
            .or_else(|| delta.get("reasoning"))
            .and_then(|r| r.as_str())
        {
            if !reasoning.is_empty() {
                self.reasoning_chars += reasoning.chars().count();
                on_chunk(StreamChunk::Reasoning(self.reasoning_chars));
            }
        }
        if let Some(content) = delta.get("content").and_then(|c| c.as_str()) {
            if !content.is_empty() {
                self.think_filter.push(
                    content,
                    &mut self.full_text,
                    &mut self.reasoning_chars,
                    on_chunk,
                );
            }
        }
        if let Some(tcs) = delta.get("tool_calls").and_then(|t| t.as_array()) {
            for tc in tcs {
                let idx = tc
                    .get("index")
                    .and_then(|i| i.as_u64())
                    .map(|i| i as usize)
                    .unwrap_or_else(|| self.last_call_idx.unwrap_or(0));
                self.last_call_idx = Some(idx);
                let entry = self.partial_calls.entry(idx).or_insert_with(|| {
                    (format!("call_{idx}"), String::new(), String::new())
                });
                if let Some(id) = tc.get("id").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
                    entry.0 = id.to_string();
                }
                if let Some(func) = tc.get("function") {
                    if let Some(name) = func.get("name").and_then(|v| v.as_str()) {
                        entry.1.push_str(name);
                    }
                    match func.get("arguments") {
                        Some(Value::String(args)) => entry.2.push_str(args),
                        Some(obj) if !obj.is_null() => {
                            entry.2.push_str(&serde_json::to_string(obj).unwrap_or_default());
                        }
                        _ => {}
                    }
                }
            }
        }
        if let Some(fc) = delta.get("function_call") {
            let idx = self.last_call_idx.unwrap_or(0);
            self.last_call_idx = Some(idx);
            let entry = self.partial_calls.entry(idx).or_insert_with(|| {
                (format!("call_{idx}"), String::new(), String::new())
            });
            if let Some(name) = fc.get("name").and_then(|v| v.as_str()) {
                entry.1.push_str(name);
            }
            if let Some(args) = fc.get("arguments").and_then(|v| v.as_str()) {
                entry.2.push_str(args);
            }
        }
    }

    fn finish<F: FnMut(StreamChunk<'_>)>(mut self, on_chunk: &mut F) -> ZeorResult<CompletionResponse> {
        self.think_filter
            .flush(&mut self.full_text, &mut self.reasoning_chars, on_chunk);
        let tool_calls = finalize_tool_calls(self.partial_calls);
        Ok(CompletionResponse {
            text: self.full_text,
            tool_calls,
            finish_reason: self.finish_reason,
        })
    }
}

#[derive(Default)]
struct ThinkTagFilter {
    in_think: bool,
    pending: String,
}

impl ThinkTagFilter {
    fn push<F: FnMut(StreamChunk<'_>)>(
        &mut self,
        chunk: &str,
        full_text: &mut String,
        reasoning_chars: &mut usize,
        on_chunk: &mut F,
    ) {
        self.pending.push_str(chunk);
        loop {
            if self.in_think {
                if let Some(end_idx) = self.pending.find("</think>") {
                    *reasoning_chars += self.pending[..end_idx].chars().count();
                    on_chunk(StreamChunk::Reasoning(*reasoning_chars));
                    self.pending.drain(..end_idx + "</think>".len());
                    self.in_think = false;
                } else {
                    let safe_len = safe_prefix_len(&self.pending, "</think>".len() - 1);
                    if safe_len > 0 {
                        *reasoning_chars += self.pending[..safe_len].chars().count();
                        self.pending.drain(..safe_len);
                        on_chunk(StreamChunk::Reasoning(*reasoning_chars));
                    }
                    break;
                }
            } else if let Some(start_idx) = self.pending.find("<think>") {
                if start_idx > 0 {
                    let visible = &self.pending[..start_idx];
                    full_text.push_str(visible);
                    on_chunk(StreamChunk::Text(visible));
                }
                self.pending.drain(..start_idx + "<think>".len());
                self.in_think = true;
            } else {
                let safe_len = safe_prefix_len(&self.pending, "<think>".len() - 1);
                if safe_len > 0 {
                    let visible = &self.pending[..safe_len];
                    full_text.push_str(visible);
                    on_chunk(StreamChunk::Text(visible));
                    self.pending.drain(..safe_len);
                }
                break;
            }
        }
    }

    fn flush<F: FnMut(StreamChunk<'_>)>(
        &mut self,
        full_text: &mut String,
        reasoning_chars: &mut usize,
        on_chunk: &mut F,
    ) {
        if self.pending.is_empty() {
            return;
        }
        if self.in_think {
            *reasoning_chars += self.pending.chars().count();
            on_chunk(StreamChunk::Reasoning(*reasoning_chars));
        } else {
            let trimmed = self.pending.as_str();
            full_text.push_str(trimmed);
            on_chunk(StreamChunk::Text(trimmed));
        }
        self.pending.clear();
    }
}

fn safe_prefix_len(s: &str, keep_tail_bytes: usize) -> usize {
    if s.len() <= keep_tail_bytes {
        return 0;
    }
    let mut cut = s.len() - keep_tail_bytes;
    while cut > 0 && !s.is_char_boundary(cut) {
        cut -= 1;
    }
    cut
}

fn finalize_tool_calls(partial_calls: BTreeMap<usize, (String, String, String)>) -> Vec<ToolCallSpec> {
    partial_calls
        .into_values()
        .filter(|(_, name, _)| !name.is_empty())
        .map(|(id, name, args_raw)| {
            let arguments = serde_json::from_str::<Value>(&args_raw).unwrap_or_else(|_| json!({}));
            ToolCallSpec {
                id,
                name,
                arguments,
            }
        })
        .collect()
}

fn parse_non_streaming_response<F: FnMut(&str)>(
    body: &Value,
    on_delta: &mut F,
) -> ZeorResult<CompletionResponse> {
    let choice = body
        .get("choices")
        .and_then(|c| c.as_array())
        .and_then(|a| a.first())
        .ok_or_else(|| ZeorError::new("PARSE_ERROR", "Missing choices in provider response", false))?;
    let message = choice
        .get("message")
        .ok_or_else(|| ZeorError::new("PARSE_ERROR", "Missing message in provider response", false))?;
    let raw_text = message
        .get("content")
        .and_then(|c| c.as_str())
        .unwrap_or("");
    let text = strip_think_tags(raw_text);
    if !text.is_empty() {
        on_delta(&text);
    }
    let finish_reason = choice
        .get("finish_reason")
        .and_then(|r| r.as_str())
        .unwrap_or("stop")
        .to_string();
    let tool_calls = message
        .get("tool_calls")
        .and_then(|t| t.as_array())
        .map(|arr| {
            arr.iter()
                .enumerate()
                .filter_map(|(idx, tc)| {
                    let func = tc.get("function")?;
                    let name = func.get("name")?.as_str()?.to_string();
                    let id = tc
                        .get("id")
                        .and_then(|v| v.as_str())
                        .map(ToOwned::to_owned)
                        .unwrap_or_else(|| format!("call_{idx}"));
                    let arguments = match func.get("arguments") {
                        Some(Value::String(s)) => serde_json::from_str(s).unwrap_or_else(|_| json!({})),
                        Some(other) => other.clone(),
                        None => json!({}),
                    };
                    Some(ToolCallSpec {
                        id,
                        name,
                        arguments,
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    Ok(CompletionResponse {
        text,
        tool_calls,
        finish_reason,
    })
}

fn strip_think_tags(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest.find("<think>") {
        out.push_str(&rest[..start]);
        let after_start = &rest[start + "<think>".len()..];
        if let Some(end) = after_start.find("</think>") {
            rest = &after_start[end + "</think>".len()..];
        } else {
            rest = "";
            break;
        }
    }
    out.push_str(rest);
    out.trim().to_string()
}

pub fn map_http_error(status: u16, body: &str) -> ZeorError {
    let detail = serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|v| {
            v.get("error")
                .and_then(|e| e.get("message"))
                .and_then(|m| m.as_str())
                .map(ToOwned::to_owned)
                .or_else(|| v.get("message").and_then(|m| m.as_str()).map(ToOwned::to_owned))
        })
        .unwrap_or_else(|| format!("HTTP {status}"));
    match status {
        401 | 403 => ZeorError::new("AUTH_ERROR", format!("Authentication failed: {detail}"), false),
        404 => ZeorError::new("MODEL_OR_ENDPOINT_NOT_FOUND", format!("Not found: {detail}"), false),
        429 => ZeorError::new("RATE_LIMITED", format!("Rate limited: {detail}"), true),
        500..=599 => ZeorError::new("PROVIDER_SERVER_ERROR", format!("Provider error: {detail}"), true),
        _ => ZeorError::new("PROVIDER_HTTP_ERROR", format!("HTTP {status}: {detail}"), false),
    }
}
