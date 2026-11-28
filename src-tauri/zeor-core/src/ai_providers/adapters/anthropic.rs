use crate::ai_providers::adapters::openai_compat::map_http_error;
use crate::ai_providers::adapters::{
    for_each_sse_event, ChatMessage, ChatRole, CompletionResponse, ConnectionCheckResult,
    ToolCallSpec, ToolDefinition,
};
use crate::ai_providers::config::ProviderConfig;
use crate::error::{ZeorError, ZeorResult};
use reqwest::Client;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::time::Instant;

fn trim_trailing_slash(url: &str) -> &str {
    url.trim().trim_end_matches('/')
}

pub async fn check_connection(client: &Client, cfg: &ProviderConfig) -> ZeorResult<ConnectionCheckResult> {
    let start = Instant::now();
    let base = trim_trailing_slash(&cfg.base_url);
    let url = format!("{base}/v1/models");
    let key = cfg.api_key.as_deref().unwrap_or("").trim();
    let resp = client
        .get(&url)
        .header("x-api-key", key)
        .header("anthropic-version", "2023-06-01")
        .send()
        .await
        .map_err(|e| ZeorError::new("NETWORK_ERROR", format!("Anthropic connection failed: {e}"), true))?;
    let latency_ms = start.elapsed().as_millis() as u64;
    let status = resp.status();
    if !status.is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Err(map_http_error(status.as_u16(), &body));
    }
    let json_body: Value = resp.json().await.map_err(|e| {
        ZeorError::new("PARSE_ERROR", format!("Invalid Anthropic /v1/models JSON: {e}"), false)
    })?;
    let models = json_body
        .get("data")
        .and_then(|d| d.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|m| m.get("id").and_then(|v| v.as_str()).map(ToOwned::to_owned))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    Ok(ConnectionCheckResult {
        ok: true,
        latency_ms,
        available_models: models.clone(),
        message: format!("Connected to Anthropic ({} models)", models.len()),
    })
}

pub async fn send_messages<F>(
    client: &Client,
    cfg: &ProviderConfig,
    messages: &[ChatMessage],
    tools: &[ToolDefinition],
    mut on_delta: F,
) -> ZeorResult<CompletionResponse>
where
    F: FnMut(&str) + Send,
{
    let base = trim_trailing_slash(&cfg.base_url);
    let url = format!("{base}/v1/messages");
    let key = cfg.api_key.as_deref().unwrap_or("").trim();

    let system_prompt: String = messages
        .iter()
        .filter(|m| m.role == ChatRole::System)
        .map(|m| m.content.as_str())
        .collect::<Vec<_>>()
        .join("\n\n");

    let anthropic_messages: Vec<Value> = messages
        .iter()
        .filter(|m| m.role != ChatRole::System)
        .map(|m| match m.role {
            ChatRole::User => json!({ "role": "user", "content": m.content }),
            ChatRole::Assistant => {
                if m.tool_calls.is_empty() {
                    json!({ "role": "assistant", "content": m.content })
                } else {
                    let mut blocks = Vec::new();
                    if !m.content.is_empty() {
                        blocks.push(json!({ "type": "text", "text": m.content }));
                    }
                    for tc in &m.tool_calls {
                        blocks.push(json!({
                            "type": "tool_use",
                            "id": tc.id,
                            "name": tc.name,
                            "input": tc.arguments
                        }));
                    }
                    json!({ "role": "assistant", "content": blocks })
                }
            }
            ChatRole::Tool => json!({
                "role": "user",
                "content": [{
                    "type": "tool_result",
                    "tool_use_id": m.tool_call_id.clone().unwrap_or_default(),
                    "content": m.content
                }]
            }),
            ChatRole::System => json!({}),
        })
        .collect();

    let mut body = json!({
        "model": cfg.model_id.trim(),
        "max_tokens": 4096,
        "stream": true,
        "messages": anthropic_messages
    });
    if !system_prompt.is_empty() {
        body["system"] = json!(system_prompt);
    }
    if !tools.is_empty() {
        let mapped: Vec<Value> = tools
            .iter()
            .map(|t| {
                json!({
                    "name": t.name,
                    "description": t.description,
                    "input_schema": t.parameters
                })
            })
            .collect();
        body["tools"] = Value::Array(mapped);
    }

    let resp = client
        .post(&url)
        .header("x-api-key", key)
        .header("anthropic-version", "2023-06-01")
        .header(reqwest::header::ACCEPT_ENCODING, "identity")
        .json(&body)
        .send()
        .await
        .map_err(|e| ZeorError::new("NETWORK_ERROR", format!("Anthropic request failed: {e}"), true))?;
    let status = resp.status();
    if !status.is_success() {
        let err_body = resp.text().await.unwrap_or_default();
        return Err(map_http_error(status.as_u16(), &err_body));
    }

    let content_type = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();

    if !content_type.contains("text/event-stream") {
        let parsed: Value = resp.json().await.map_err(|e| {
            ZeorError::new("PARSE_ERROR", format!("Invalid Anthropic response JSON: {e}"), false)
        })?;
        return parse_non_streaming_anthropic(&parsed, &mut on_delta);
    }

    let mut text = String::new();
    let mut finish_reason = String::from("end_turn");
    let mut partial_tools: BTreeMap<usize, (String, String, String)> = BTreeMap::new();

    for_each_sse_event(resp, |_event, data| {
        let Ok(parsed) = serde_json::from_str::<Value>(data) else {
            return;
        };
        let ev_type = parsed.get("type").and_then(|t| t.as_str()).unwrap_or("");
        match ev_type {
            "content_block_start" => {
                let idx = parsed.get("index").and_then(|i| i.as_u64()).unwrap_or(0) as usize;
                if let Some(block) = parsed.get("content_block") {
                    if block.get("type").and_then(|t| t.as_str()) == Some("tool_use") {
                        let id = block
                            .get("id")
                            .and_then(|v| v.as_str())
                            .unwrap_or("toolu_0")
                            .to_string();
                        let name = block
                            .get("name")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string();
                        partial_tools.insert(idx, (id, name, String::new()));
                    }
                }
            }
            "content_block_delta" => {
                let idx = parsed.get("index").and_then(|i| i.as_u64()).unwrap_or(0) as usize;
                if let Some(delta) = parsed.get("delta") {
                    match delta.get("type").and_then(|t| t.as_str()) {
                        Some("text_delta") => {
                            if let Some(chunk) = delta.get("text").and_then(|v| v.as_str()) {
                                if !chunk.is_empty() {
                                    text.push_str(chunk);
                                    on_delta(chunk);
                                }
                            }
                        }
                        Some("input_json_delta") => {
                            if let Some(part) = delta.get("partial_json").and_then(|v| v.as_str()) {
                                if let Some(entry) = partial_tools.get_mut(&idx) {
                                    entry.2.push_str(part);
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
            "message_delta" => {
                if let Some(reason) = parsed
                    .get("delta")
                    .and_then(|d| d.get("stop_reason"))
                    .and_then(|r| r.as_str())
                {
                    finish_reason = reason.to_string();
                }
            }
            _ => {}
        }
    })
    .await?;

    let tool_calls = partial_tools
        .into_values()
        .filter(|(_, name, _)| !name.is_empty())
        .map(|(id, name, raw_args)| ToolCallSpec {
            id,
            name,
            arguments: serde_json::from_str(&raw_args).unwrap_or_else(|_| json!({})),
        })
        .collect();

    Ok(CompletionResponse {
        text,
        tool_calls,
        finish_reason,
    })
}

fn parse_non_streaming_anthropic<F: FnMut(&str)>(
    parsed: &Value,
    on_delta: &mut F,
) -> ZeorResult<CompletionResponse> {
    let mut text = String::new();
    let mut tool_calls = Vec::new();
    if let Some(blocks) = parsed.get("content").and_then(|c| c.as_array()) {
        for block in blocks {
            match block.get("type").and_then(|t| t.as_str()) {
                Some("text") => {
                    if let Some(t) = block.get("text").and_then(|v| v.as_str()) {
                        text.push_str(t);
                        on_delta(t);
                    }
                }
                Some("tool_use") => {
                    let id = block
                        .get("id")
                        .and_then(|v| v.as_str())
                        .unwrap_or("toolu_0")
                        .to_string();
                    let name = block
                        .get("name")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    let input = block.get("input").cloned().unwrap_or_else(|| json!({}));
                    if !name.is_empty() {
                        tool_calls.push(ToolCallSpec {
                            id,
                            name,
                            arguments: input,
                        });
                    }
                }
                _ => {}
            }
        }
    }

    let finish_reason = parsed
        .get("stop_reason")
        .and_then(|r| r.as_str())
        .unwrap_or("end_turn")
        .to_string();

    Ok(CompletionResponse {
        text,
        tool_calls,
        finish_reason,
    })
}
