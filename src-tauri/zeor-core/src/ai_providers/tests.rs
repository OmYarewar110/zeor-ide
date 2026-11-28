use super::adapters::{ChatMessage, ChatRole, StreamChunk, ToolDefinition};
use super::config::{builtin_presets, validate_provider_input, ProviderConfig, ProviderKind};
use super::AiProviderManager;
use serde_json::json;
use tempfile::tempdir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

async fn spawn_mock_http_server(
    status_line: &str,
    content_type: &str,
    body: Vec<u8>,
) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let status = status_line.to_string();
    let ct = content_type.to_string();

    tokio::spawn(async move {
        if let Ok((mut socket, _)) = listener.accept().await {
            let mut buf = [0u8; 4096];
            let _ = socket.read(&mut buf).await;
            let header = format!(
                "HTTP/1.1 {status}\r\nContent-Type: {ct}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = socket.write_all(header.as_bytes()).await;
            let _ = socket.write_all(&body).await;
            let _ = socket.shutdown().await;
        }
    });

    format!("http://{addr}")
}

async fn spawn_chunked_sse_server(chunks: Vec<Vec<u8>>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    tokio::spawn(async move {
        if let Ok((mut socket, _)) = listener.accept().await {
            let mut buf = [0u8; 4096];
            let _ = socket.read(&mut buf).await;
            let header = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n";
            let _ = socket.write_all(header.as_bytes()).await;
            for part in chunks {
                let _ = socket.write_all(&part).await;
                let _ = socket.flush().await;
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            }
            let _ = socket.shutdown().await;
        }
    });

    format!("http://{addr}")
}

#[test]
fn presets_include_cloud_and_local_providers() {
    let presets = builtin_presets();
    let kinds: Vec<ProviderKind> = presets.iter().map(|p| p.kind).collect();
    assert!(kinds.contains(&ProviderKind::Openai));
    assert!(kinds.contains(&ProviderKind::Anthropic));
    assert!(kinds.contains(&ProviderKind::NvidiaNim));
    assert!(kinds.contains(&ProviderKind::Gemini));
    assert!(kinds.contains(&ProviderKind::Ollama));
    assert!(kinds.contains(&ProviderKind::LmStudio));
    assert!(kinds.contains(&ProviderKind::CustomLocal));
}

#[test]
fn local_provider_allows_empty_api_key_with_model_id() {
    let cfg = ProviderConfig {
        id: "local-1".to_string(),
        kind: ProviderKind::Ollama,
        display_name: "Local Qwen".to_string(),
        base_url: "http://127.0.0.1:11434/v1".to_string(),
        api_key: None,
        model_id: "qwen2.5-coder:14b".to_string(),
        enabled: true,
    };
    assert!(validate_provider_input(&cfg).is_ok());

    let cloud_without_key = ProviderConfig {
        id: "nim-1".to_string(),
        kind: ProviderKind::NvidiaNim,
        display_name: "NVIDIA NIM".to_string(),
        base_url: "https://integrate.api.nvidia.com/v1".to_string(),
        api_key: None,
        model_id: "meta/llama-3.3-70b-instruct".to_string(),
        enabled: true,
    };
    assert!(validate_provider_input(&cloud_without_key).is_err());
}

#[test]
fn debug_format_redacts_api_key_and_persists_multiple_providers() {
    let dir = tempdir().unwrap();
    let mgr = AiProviderManager::new(dir.path()).unwrap();

    let nim = ProviderConfig {
        id: "nim".to_string(),
        kind: ProviderKind::NvidiaNim,
        display_name: "NVIDIA NIM".to_string(),
        base_url: "https://integrate.api.nvidia.com/v1".to_string(),
        api_key: Some("nvapi-super-secret-123456".to_string()),
        model_id: "meta/llama-3.3-70b-instruct".to_string(),
        enabled: true,
    };
    let debug_str = format!("{nim:?}");
    assert!(!debug_str.contains("nvapi-super-secret-123456"));
    assert!(debug_str.contains("[REDACTED]"));

    mgr.save_provider(nim, true).unwrap();
    mgr.save_provider(
        ProviderConfig {
            id: "ollama".to_string(),
            kind: ProviderKind::Ollama,
            display_name: "Local Ollama".to_string(),
            base_url: "http://127.0.0.1:11434/v1".to_string(),
            api_key: None,
            model_id: "deepseek-r1:8b".to_string(),
            enabled: true,
        },
        false,
    )
    .unwrap();

    let reloaded = AiProviderManager::new(dir.path()).unwrap();
    let (summaries, active) = reloaded.list_summaries();
    assert_eq!(summaries.len(), 2);
    assert_eq!(active.as_deref(), Some("nim"));
    assert_eq!(summaries[0].masked_key.as_deref(), Some("nvap••••3456"));
}

#[tokio::test]
async fn openai_compat_lists_models_and_parses_split_utf8_sse_tool_calls() {
    let dir = tempdir().unwrap();
    let mgr = AiProviderManager::new(dir.path()).unwrap();

    let models_body = json!({
        "data": [
            { "id": "qwen2.5-coder:14b" },
            { "id": "llama3.2:latest" }
        ]
    })
    .to_string()
    .into_bytes();
    let models_url = spawn_mock_http_server("200 OK", "application/json", models_body).await;

    let cfg = ProviderConfig {
        id: "local-test".to_string(),
        kind: ProviderKind::CustomLocal,
        display_name: "Local Server".to_string(),
        base_url: models_url,
        api_key: None,
        model_id: "qwen2.5-coder:14b".to_string(),
        enabled: true,
    };
    let check = mgr.test_connection(&cfg).await.unwrap();
    assert!(check.ok);
    assert_eq!(check.available_models, vec!["qwen2.5-coder:14b", "llama3.2:latest"]);

    // Split a multi-byte UTF-8 emoji across two TCP packets + reasoning_content delta
    let sse_full = concat!(
        "data: {\"choices\":[{\"delta\":{\"reasoning_content\":\"Analyzing workspace...\"},\"finish_reason\":null}]}\n\n",
        "data: {\"choices\":[{\"delta\":{\"content\":\"Hi 👋 \"},\"finish_reason\":null}]}\n\n",
        "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_1\",\"function\":{\"name\":\"read_file\",\"arguments\":\"{\\\"path\\\":\\\"src/main.rs\\\"}\"}}]},\"finish_reason\":\"tool_calls\"}]}\n\n",
        "data: [DONE]\n\n"
    )
    .as_bytes()
    .to_vec();
    let split_at = sse_full.windows(4).position(|w| w == "👋".as_bytes()).unwrap() + 2;
    let chat_url = spawn_chunked_sse_server(vec![
        sse_full[..split_at].to_vec(),
        sse_full[split_at..].to_vec(),
    ])
    .await;

    mgr.save_provider(
        ProviderConfig {
            base_url: chat_url,
            ..cfg
        },
        true,
    )
    .unwrap();

    let mut streamed = String::new();
    let mut reasoning_seen = 0usize;
    let resp = mgr
        .complete_with_tools(
            None,
            &[ChatMessage {
                role: ChatRole::User,
                content: "Inspect main".to_string(),
                tool_calls: vec![],
                tool_call_id: None,
                tool_name: None,
            }],
            &[ToolDefinition {
                name: "read_file".to_string(),
                description: "Read file".to_string(),
                parameters: json!({ "type": "object" }),
            }],
            |chunk| match chunk {
                StreamChunk::Text(delta) => streamed.push_str(delta),
                StreamChunk::Reasoning(chars) => reasoning_seen = chars,
            },
        )
        .await
        .unwrap();

    assert!(reasoning_seen > 0);
    assert_eq!(streamed, "Hi 👋 ");
    assert_eq!(resp.text, "Hi 👋 ");
    assert_eq!(resp.tool_calls.len(), 1);
    assert_eq!(resp.tool_calls[0].name, "read_file");
    assert_eq!(resp.tool_calls[0].arguments["path"], "src/main.rs");
}

#[tokio::test]
async fn anthropic_adapter_streams_text_and_tool_use() {
    let dir = tempdir().unwrap();
    let mgr = AiProviderManager::new(dir.path()).unwrap();

    let sse = concat!(
        "event: content_block_start\n",
        "data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\n",
        "event: content_block_delta\n",
        "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"Let me inspect that.\"}}\n\n",
        "event: content_block_start\n",
        "data: {\"type\":\"content_block_start\",\"index\":1,\"content_block\":{\"type\":\"tool_use\",\"id\":\"toolu_42\",\"name\":\"list_dir\"}}\n\n",
        "event: content_block_delta\n",
        "data: {\"type\":\"content_block_delta\",\"index\":1,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"path\\\":\\\".\\\"}\"}}\n\n",
        "event: message_delta\n",
        "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"tool_use\"}}\n\n"
    )
    .as_bytes()
    .to_vec();
    let url = spawn_chunked_sse_server(vec![sse]).await;

    mgr.save_provider(
        ProviderConfig {
            id: "ant-1".to_string(),
            kind: ProviderKind::Anthropic,
            display_name: "Anthropic".to_string(),
            base_url: url,
            api_key: Some("sk-ant-test-key".to_string()),
            model_id: "claude-sonnet-4-5-20250929".to_string(),
            enabled: true,
        },
        true,
    )
    .unwrap();

    let mut deltas = Vec::new();
    let resp = mgr
        .complete_with_tools(
            Some("ant-1"),
            &[ChatMessage {
                role: ChatRole::User,
                content: "List root".to_string(),
                tool_calls: vec![],
                tool_call_id: None,
                tool_name: None,
            }],
            &[],
            |chunk| {
                if let StreamChunk::Text(d) = chunk {
                    deltas.push(d.to_string());
                }
            },
        )
        .await
        .unwrap();

    assert_eq!(deltas, vec!["Let me inspect that."]);
    assert_eq!(resp.text, "Let me inspect that.");
    assert_eq!(resp.tool_calls.len(), 1);
    assert_eq!(resp.tool_calls[0].id, "toolu_42");
    assert_eq!(resp.tool_calls[0].name, "list_dir");
    assert_eq!(resp.tool_calls[0].arguments["path"], ".");
}

#[tokio::test]
async fn gemini_adapter_streams_text_and_function_call() {
    let dir = tempdir().unwrap();
    let mgr = AiProviderManager::new(dir.path()).unwrap();

    let sse = concat!(
        "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"Running check.\"}]}}]}\n\n",
        "data: {\"candidates\":[{\"content\":{\"parts\":[{\"functionCall\":{\"name\":\"run_command\",\"args\":{\"command\":\"cargo test\"}}}]},\"finishReason\":\"STOP\"}]}\n\n"
    )
    .as_bytes()
    .to_vec();
    let url = spawn_chunked_sse_server(vec![sse]).await;

    mgr.save_provider(
        ProviderConfig {
            id: "gem-1".to_string(),
            kind: ProviderKind::Gemini,
            display_name: "Gemini".to_string(),
            base_url: url,
            api_key: Some("AIza-test-key".to_string()),
            model_id: "gemini-2.5-flash".to_string(),
            enabled: true,
        },
        true,
    )
    .unwrap();

    let mut deltas = Vec::new();
    let resp = mgr
        .complete_with_tools(
            Some("gem-1"),
            &[ChatMessage {
                role: ChatRole::User,
                content: "Run tests".to_string(),
                tool_calls: vec![],
                tool_call_id: None,
                tool_name: None,
            }],
            &[],
            |chunk| {
                if let StreamChunk::Text(d) = chunk {
                    deltas.push(d.to_string());
                }
            },
        )
        .await
        .unwrap();

    assert_eq!(deltas, vec!["Running check."]);
    assert_eq!(resp.text, "Running check.");
    assert_eq!(resp.tool_calls.len(), 1);
    assert_eq!(resp.tool_calls[0].name, "run_command");
    assert_eq!(resp.tool_calls[0].arguments["command"], "cargo test");
}
