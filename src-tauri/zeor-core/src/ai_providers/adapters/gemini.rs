use crate::ai_providers::adapters::openai_compat::map_http_error;
use crate::ai_providers::adapters::{
    for_each_sse_event, ChatMessage, ChatRole, CompletionResponse, ConnectionCheckResult,
    ToolCallSpec, ToolDefinition,
};
use crate::ai_providers::config::ProviderConfig;
use crate::error::{ZeorError, ZeorResult};
use reqwest::Client;
use serde_json::{json, Value};
use std::time::Instant;

fn trim_trailing_slash(url: &str) -> &str {
    url.trim().trim_end_matches('/')
}

pub async fn check_connection(client: &Client, cfg: &ProviderConfig) -> ZeorResult<ConnectionCheckResult> {
    let start = Instant::now();
    let base = trim_trailing_slash(&cfg.base_url);
    let key = cfg.api_key.as_deref().unwrap_or("").trim();
    let url = format!("{base}/models?key={key}");
    let resp = client
        .get(&url)
        .send()
        .await
        .map_err(|e| ZeorError::new("NETWORK_ERROR", format!("Gemini connection failed: {e}"), true))?;
    let latency_ms = start.elapsed().as_millis() as u64;
    let status = resp.status();
    if !status.is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Err(map_http_error(status.as_u16(), &body));
    }
    let json_body: Value = resp.json().await.map_err(|e| {
        ZeorError::new("PARSE_ERROR", format!("Invalid Gemini models JSON: {e}"), false)
    })?;
    let mut models = json_body
        .get("models")
        .and_then(|m| m.as_array())
        .map(|arr| {
            arr.iter()
                .filter(|item| {
                    match item.get("supportedGenerationMethods").and_then(|m| m.as_array()) {
                        Some(methods) => methods
                            .iter()
                            .any(|v| v.as_str() == Some("generateContent")),
                        None => true,
                    }
                })
                .filter_map(|item| {
                    item.get("name")
                        .and_then(|n| n.as_str())
                        .map(|s| s.trim_start_matches("models/").to_string())
                })
                .filter(|id| {
                    let lower = id.to_ascii_lowercase();
                    !lower.contains("embedding") && !lower.contains("aqa") && !lower.contains("imagen")
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    models.sort_by_key(|m| {
        let lower = m.to_ascii_lowercase();
        let tier = if lower.contains("2.5-flash") || lower.contains("2.5-pro") {
            0
        } else if lower.contains("2.0-flash") {
            1
        } else {
            2
        };
        (tier, lower)
    });

    Ok(ConnectionCheckResult {
        ok: true,
        latency_ms,
        available_models: models.clone(),
        message: format!("Connected to Gemini ({} working models)", models.len()),
    })
}

pub async fn generate_content<F>(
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
    let key = cfg.api_key.as_deref().unwrap_or("").trim();
    let model = cfg.model_id.trim().trim_start_matches("models/");
    let url = format!("{base}/models/{model}:streamGenerateContent?alt=sse&key={key}");

    let system_text: String = messages
        .iter()
        .filter(|m| m.role == ChatRole::System)
        .map(|m| m.content.as_str())
        .collect::<Vec<_>>()
        .join("\n\n");

    let contents: Vec<Value> = messages
        .iter()
        .filter(|m| m.role != ChatRole::System)
        .map(|m| match m.role {
            ChatRole::User => json!({ "role": "user", "parts": [{ "text": m.content }] }),
            ChatRole::Assistant => {
                let mut parts = Vec::new();
                if !m.content.is_empty() {
                    parts.push(json!({ "text": m.content }));
                }
                for tc in &m.tool_calls {
                    parts.push(json!({
                        "functionCall": {
                            "name": tc.name,
                            "args": tc.arguments
                        }
                    }));
                }
                json!({ "role": "model", "parts": parts })
            }
            ChatRole::Tool => json!({
                "role": "user",
                "parts": [{
                    "functionResponse": {
                        "name": m.tool_name.clone().unwrap_or_else(|| "tool".to_string()),
                        "response": { "result": m.content }
                    }
                }]
            }),
            ChatRole::System => json!({}),
        })
        .collect();

    let mut body = json!({ "contents": contents });
    if !system_text.is_empty() {
        body["systemInstruction"] = json!({ "parts": [{ "text": system_text }] });
    }
    if !tools.is_empty() {
        let decls: Vec<Value> = tools
            .iter()
            .map(|t| {
                json!({
                    "name": t.name,
                    "description": t.description,
                    "parameters": t.parameters
                })
            })
            .collect();
        body["tools"] = json!([{ "functionDeclarations": decls }]);
    }

    let resp = client
        .post(&url)
        .header(reqwest::header::ACCEPT_ENCODING, "identity")
        .json(&body)
        .send()
        .await
        .map_err(|e| ZeorError::new("NETWORK_ERROR", format!("Gemini request failed: {e}"), true))?;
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
            ZeorError::new("PARSE_ERROR", format!("Invalid Gemini response JSON: {e}"), false)
        })?;
        let mut text = String::new();
        let mut tool_calls = Vec::new();
        let mut finish_reason = String::from("STOP");
        extract_gemini_candidate(&parsed, &mut text, &mut tool_calls, &mut finish_reason, &mut on_delta);
        return Ok(CompletionResponse {
            text,
            tool_calls,
            finish_reason,
        });
    }

    let mut text = String::new();
    let mut tool_calls = Vec::new();
    let mut finish_reason = String::from("STOP");

    for_each_sse_event(resp, |_event, data| {
        if let Ok(parsed) = serde_json::from_str::<Value>(data) {
            extract_gemini_candidate(
                &parsed,
                &mut text,
                &mut tool_calls,
                &mut finish_reason,
                &mut on_delta,
            );
        }
    })
    .await?;

    Ok(CompletionResponse {
        text,
        tool_calls,
        finish_reason,
    })
}

fn extract_gemini_candidate<F: FnMut(&str)>(
    parsed: &Value,
    text: &mut String,
    tool_calls: &mut Vec<ToolCallSpec>,
    finish_reason: &mut String,
    on_delta: &mut F,
) {
    let candidate = parsed
        .get("candidates")
        .and_then(|c| c.as_array())
        .and_then(|a| a.first());

    if let Some(parts) = candidate
        .and_then(|c| c.get("content"))
        .and_then(|c| c.get("parts"))
        .and_then(|p| p.as_array())
    {
        for part in parts {
            if let Some(t) = part.get("text").and_then(|v| v.as_str()) {
                if !t.is_empty() {
                    text.push_str(t);
                    on_delta(t);
                }
            }
            if let Some(fc) = part.get("functionCall") {
                if let Some(name) = fc.get("name").and_then(|n| n.as_str()) {
                    let args = fc.get("args").cloned().unwrap_or_else(|| json!({}));
                    let call_idx = tool_calls.len();
                    tool_calls.push(ToolCallSpec {
                        id: format!("gemini_call_{call_idx}"),
                        name: name.to_string(),
                        arguments: args,
                    });
                }
            }
        }
    }

    if let Some(reason) = candidate
        .and_then(|c| c.get("finishReason"))
        .and_then(|r| r.as_str())
    {
        finish_reason.clear();
        finish_reason.push_str(reason);
    }
}
