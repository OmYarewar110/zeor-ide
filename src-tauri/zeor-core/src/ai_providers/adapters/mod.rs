pub mod anthropic;
pub mod cactus_needle;
pub mod gemini;
pub mod openai_compat;

use crate::error::{ZeorError, ZeorResult};
use futures_util::StreamExt;
use reqwest::Response;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ChatRole {
    System,
    User,
    Assistant,
    Tool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCallSpec {
    pub id: String,
    pub name: String,
    pub arguments: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatMessage {
    pub role: ChatRole,
    pub content: String,
    #[serde(default)]
    pub tool_calls: Vec<ToolCallSpec>,
    #[serde(default)]
    pub tool_call_id: Option<String>,
    #[serde(default)]
    pub tool_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolDefinition {
    pub name: String,
    pub description: String,
    pub parameters: Value,
}

#[derive(Debug, Clone, Copy)]
pub enum StreamChunk<'a> {
    Text(&'a str),
    Reasoning(usize),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompletionResponse {
    pub text: String,
    pub tool_calls: Vec<ToolCallSpec>,
    pub finish_reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionCheckResult {
    pub ok: bool,
    pub latency_ms: u64,
    pub available_models: Vec<String>,
    pub message: String,
}

/// Stream SSE frames safely over raw bytes so multi-byte UTF-8 characters
/// split across TCP packets are never corrupted.
pub async fn for_each_sse_event<F>(resp: Response, mut on_event: F) -> ZeorResult<()>
where
    F: FnMut(Option<&str>, &str),
{
    let mut stream = resp.bytes_stream();
    let mut raw_buf: Vec<u8> = Vec::with_capacity(4096);
    let mut current_event: Option<String> = None;

    while let Some(chunk) = stream.next().await {
        let bytes = chunk.map_err(|e| {
            ZeorError::new("STREAM_ERROR", format!("Stream interrupted: {e}"), true)
        })?;
        raw_buf.extend_from_slice(&bytes);

        while let Some(pos) = raw_buf.iter().position(|&b| b == b'\n') {
            let mut line_bytes = raw_buf.drain(..=pos).collect::<Vec<u8>>();
            if line_bytes.ends_with(b"\n") {
                line_bytes.pop();
            }
            if line_bytes.ends_with(b"\r") {
                line_bytes.pop();
            }
            let line = String::from_utf8_lossy(&line_bytes);
            let trimmed = line.trim();

            if trimmed.is_empty() {
                current_event = None;
                continue;
            }
            if let Some(ev_name) = trimmed.strip_prefix("event:") {
                current_event = Some(ev_name.trim().to_string());
                continue;
            }
            if let Some(data) = trimmed.strip_prefix("data:") {
                let data_trimmed = data.trim();
                if data_trimmed.is_empty() || data_trimmed == "[DONE]" {
                    continue;
                }
                on_event(current_event.as_deref(), data_trimmed);
            }
        }
    }

    if !raw_buf.is_empty() {
        let line = String::from_utf8_lossy(&raw_buf);
        if let Some(data) = line.trim().strip_prefix("data:") {
            let data_trimmed = data.trim();
            if !data_trimmed.is_empty() && data_trimmed != "[DONE]" {
                on_event(current_event.as_deref(), data_trimmed);
            }
        }
    }

    Ok(())
}
