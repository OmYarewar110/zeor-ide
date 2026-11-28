use super::modes::{evaluate_policy, AgentMode, PolicyDecision};
use super::{extract_fallback_tool_calls, needs_workspace_tools, AgentEvent, AgentOrchestrator};
use crate::ai_providers::adapters::{ChatMessage, ChatRole};
use crate::ai_providers::config::{ProviderConfig, ProviderKind};
use crate::ai_providers::AiProviderManager;
use crate::artifacts::ArtifactManager;
use crate::memory::MemoryManager;
use crate::skills::SkillManager;
use crate::workspace_fs::WorkspaceManager;
use serde_json::json;
use tempfile::tempdir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

#[test]
fn permission_modes_enforce_normal_sandbox_and_super_rules() {
    let root = tempdir().unwrap();

    // Normal: reads allowed, mutations require approval
    assert_eq!(
        evaluate_policy(AgentMode::Normal, "read_file", &json!({"path": "a.txt"}), root.path()),
        PolicyDecision::Allow
    );
    assert_eq!(
        evaluate_policy(AgentMode::Normal, "search_code", &json!({"query": "rust"}), root.path()),
        PolicyDecision::Allow
    );
    assert!(matches!(
        evaluate_policy(AgentMode::Normal, "write_file", &json!({"path": "a.txt"}), root.path()),
        PolicyDecision::RequireApproval { .. }
    ));
    assert!(matches!(
        evaluate_policy(AgentMode::Normal, "delete_file", &json!({"path": "a.txt"}), root.path()),
        PolicyDecision::RequireApproval { .. }
    ));

    // Sandbox: confines paths and blocks destructive commands and root delete
    assert!(matches!(
        evaluate_policy(AgentMode::Sandbox, "write_file", &json!({"path": "../escape.txt"}), root.path()),
        PolicyDecision::Deny { .. }
    ));
    assert!(matches!(
        evaluate_policy(AgentMode::Sandbox, "delete_file", &json!({"path": "."}), root.path()),
        PolicyDecision::Deny { .. }
    ));
    assert!(matches!(
        evaluate_policy(AgentMode::Sandbox, "run_command", &json!({"command": "rm -rf /"}), root.path()),
        PolicyDecision::Deny { .. }
    ));
    assert_eq!(
        evaluate_policy(AgentMode::Sandbox, "rename_file", &json!({"from": "a.txt", "to": "b.txt"}), root.path()),
        PolicyDecision::Allow
    );

    // Super-mode: never asks permission for writes, deletes, renames, or commands
    assert_eq!(
        evaluate_policy(AgentMode::Super, "write_file", &json!({"path": "a.txt"}), root.path()),
        PolicyDecision::Allow
    );
    assert_eq!(
        evaluate_policy(AgentMode::Super, "delete_file", &json!({"path": "a.txt"}), root.path()),
        PolicyDecision::Allow
    );
    assert_eq!(
        evaluate_policy(AgentMode::Super, "run_command", &json!({"command": "echo hi"}), root.path()),
        PolicyDecision::Allow
    );

    // Plan mode: read-only tools allowed, all mutations blocked cleanly
    assert_eq!(
        evaluate_policy(AgentMode::Plan, "read_file", &json!({"path": "a.txt"}), root.path()),
        PolicyDecision::Allow
    );
    assert!(matches!(
        evaluate_policy(AgentMode::Plan, "write_file", &json!({"path": "a.txt"}), root.path()),
        PolicyDecision::Deny { .. }
    ));
    assert!(matches!(
        evaluate_policy(AgentMode::Plan, "run_command", &json!({"command": "echo hi"}), root.path()),
        PolicyDecision::Deny { .. }
    ));

    // Greetings skip tool schemas; short build/game requests receive full agent tools
    assert!(!needs_workspace_tools(&[ChatMessage {
        role: ChatRole::User,
        content: "hii".to_string(),
        tool_calls: vec![],
        tool_call_id: None,
        tool_name: None,
    }]));
    assert!(needs_workspace_tools(&[ChatMessage {
        role: ChatRole::User,
        content: "make tic tac toe".to_string(),
        tool_calls: vec![],
        tool_call_id: None,
        tool_name: None,
    }]));
}

#[test]
fn fallback_tool_parser_extracts_zeor_and_tool_call_blocks() {
    let raw = "Creating the game now.\n<zeor_tool>{\"name\":\"write_file\",\"arguments\":{\"path\":\"index.html\",\"content\":\"<h1>Hi</h1>\"}}</zeor_tool>\n<tool_call>{\"name\":\"create_dir\",\"arguments\":{\"path\":\"assets\"}}</tool_call>";
    let (calls, cleaned) = extract_fallback_tool_calls(raw);
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].name, "write_file");
    assert_eq!(calls[0].arguments["path"], "index.html");
    assert_eq!(calls[1].name, "create_dir");
    assert_eq!(cleaned, "Creating the game now.");
}

#[tokio::test]
async fn super_mode_runs_tool_loop_without_approval_and_writes_file() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    tokio::spawn(async move {
        // Turn 1: model emits write_file tool call
        if let Ok((mut s1, _)) = listener.accept().await {
            let mut buf = [0u8; 8192];
            let _ = s1.read(&mut buf).await;
            let body1 = json!({
                "choices": [{
                    "message": {
                        "content": "",
                        "tool_calls": [{
                            "id": "call_write_1",
                            "type": "function",
                            "function": {
                                "name": "write_file",
                                "arguments": "{\"path\":\"hello.txt\",\"content\":\"hello zeor\"}"
                            }
                        }]
                    },
                    "finish_reason": "tool_calls"
                }]
            })
            .to_string();
            let resp1 = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body1}",
                body1.len()
            );
            let _ = s1.write_all(resp1.as_bytes()).await;
            let _ = s1.shutdown().await;
        }
        // Turn 2: model emits final answer
        if let Ok((mut s2, _)) = listener.accept().await {
            let mut buf = [0u8; 8192];
            let _ = s2.read(&mut buf).await;
            let body2 = json!({
                "choices": [{
                    "message": { "content": "Created hello.txt." },
                    "finish_reason": "stop"
                }]
            })
            .to_string();
            let resp2 = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body2}",
                body2.len()
            );
            let _ = s2.write_all(resp2.as_bytes()).await;
            let _ = s2.shutdown().await;
        }
    });

    let cfg_dir = tempdir().unwrap();
    let proj_dir = tempdir().unwrap();
    let providers = AiProviderManager::new(cfg_dir.path()).unwrap();
    providers
        .save_provider(
            ProviderConfig {
                id: "mock".to_string(),
                kind: ProviderKind::CustomLocal,
                display_name: "Mock Local".to_string(),
                base_url: format!("http://{addr}"),
                api_key: None,
                model_id: "local-test-model".to_string(),
                enabled: true,
            },
            true,
        )
        .unwrap();

    let workspace = WorkspaceManager::new(cfg_dir.path());
    workspace
        .open_workspace(proj_dir.path().to_str().unwrap(), || {})
        .unwrap();
    let skills = SkillManager::new(cfg_dir.path());
    let memory = MemoryManager::new(cfg_dir.path());
    let artifacts = ArtifactManager::new(cfg_dir.path());

    let orchestrator = AgentOrchestrator::new();
    orchestrator.set_mode(AgentMode::Super);

    let mut events = Vec::new();
    let reply = orchestrator
        .run_turn(
            "turn-1",
            None,
            vec![ChatMessage {
                role: ChatRole::User,
                content: "Create hello.txt".to_string(),
                tool_calls: vec![],
                tool_call_id: None,
                tool_name: None,
            }],
            &providers,
            &workspace,
            &skills,
            &memory,
            &artifacts,
            |ev| events.push(ev),
        )
        .await
        .unwrap();

    assert_eq!(reply, "Created hello.txt.");
    assert_eq!(workspace.read_file("hello.txt").unwrap(), "hello zeor");
    assert!(events
        .iter()
        .any(|e| matches!(e, AgentEvent::ToolFinished { success: true, changed_file: Some(f), .. } if f == "hello.txt")));
    assert!(!events
        .iter()
        .any(|e| matches!(e, AgentEvent::ApprovalRequired { .. })));
}

#[tokio::test]
async fn anti_code_dump_guard_redirects_model_to_write_files_on_disk() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    tokio::spawn(async move {
        // Turn 1: model mistakenly dumps raw HTML code block instead of calling write_file
        if let Ok((mut s1, _)) = listener.accept().await {
            let mut buf = [0u8; 8192];
            let _ = s1.read(&mut buf).await;
            let code_dump = "Here is Tic Tac Toe:\n```html\n<html>\n<body>\n<h1>Tic Tac Toe</h1>\n<script></script>\n</body>\n</html>\n```";
            let body1 = json!({
                "choices": [{
                    "message": { "content": code_dump },
                    "finish_reason": "stop"
                }]
            })
            .to_string();
            let resp1 = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body1}",
                body1.len()
            );
            let _ = s1.write_all(resp1.as_bytes()).await;
            let _ = s1.shutdown().await;
        }
        // Turn 2: after corrective redirect, model executes fallback <zeor_tool> write_file
        if let Ok((mut s2, _)) = listener.accept().await {
            let mut buf = [0u8; 8192];
            let _ = s2.read(&mut buf).await;
            let body2 = json!({
                "choices": [{
                    "message": {
                        "content": "<zeor_tool>{\"name\":\"write_file\",\"arguments\":{\"path\":\"game.html\",\"content\":\"<h1>Tic Tac Toe</h1>\"}}</zeor_tool>"
                    },
                    "finish_reason": "stop"
                }]
            })
            .to_string();
            let resp2 = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body2}",
                body2.len()
            );
            let _ = s2.write_all(resp2.as_bytes()).await;
            let _ = s2.shutdown().await;
        }
        // Turn 3: final summary
        if let Ok((mut s3, _)) = listener.accept().await {
            let mut buf = [0u8; 8192];
            let _ = s3.read(&mut buf).await;
            let body3 = json!({
                "choices": [{
                    "message": { "content": "Built game.html in your workspace." },
                    "finish_reason": "stop"
                }]
            })
            .to_string();
            let resp3 = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body3}",
                body3.len()
            );
            let _ = s3.write_all(resp3.as_bytes()).await;
            let _ = s3.shutdown().await;
        }
    });

    let cfg_dir = tempdir().unwrap();
    let proj_dir = tempdir().unwrap();
    let providers = AiProviderManager::new(cfg_dir.path()).unwrap();
    providers
        .save_provider(
            ProviderConfig {
                id: "mock-dump".to_string(),
                kind: ProviderKind::Ollama,
                display_name: "Ollama Mock".to_string(),
                base_url: format!("http://{addr}/v1"),
                api_key: None,
                model_id: "qwen2.5-coder".to_string(),
                enabled: true,
            },
            true,
        )
        .unwrap();

    let workspace = WorkspaceManager::new(cfg_dir.path());
    workspace
        .open_workspace(proj_dir.path().to_str().unwrap(), || {})
        .unwrap();
    let skills = SkillManager::new(cfg_dir.path());
    let memory = MemoryManager::new(cfg_dir.path());
    let artifacts = ArtifactManager::new(cfg_dir.path());

    let orchestrator = AgentOrchestrator::new();
    orchestrator.set_mode(AgentMode::Super);

    let reply = orchestrator
        .run_turn(
            "turn-redirect",
            None,
            vec![ChatMessage {
                role: ChatRole::User,
                content: "make tic tac toe game".to_string(),
                tool_calls: vec![],
                tool_call_id: None,
                tool_name: None,
            }],
            &providers,
            &workspace,
            &skills,
            &memory,
            &artifacts,
            |_| {},
        )
        .await
        .unwrap();

    assert_eq!(reply, "Built game.html in your workspace.");
    assert_eq!(workspace.read_file("game.html").unwrap(), "<h1>Tic Tac Toe</h1>");
}

#[tokio::test]
async fn cancel_turn_aborts_in_flight_slow_model_immediately() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    tokio::spawn(async move {
        if let Ok((mut s, _)) = listener.accept().await {
            let mut buf = [0u8; 4096];
            let _ = s.read(&mut buf).await;
            tokio::time::sleep(std::time::Duration::from_secs(5)).await;
        }
    });

    let cfg_dir = tempdir().unwrap();
    let proj_dir = tempdir().unwrap();
    let providers = AiProviderManager::new(cfg_dir.path()).unwrap();
    providers
        .save_provider(
            ProviderConfig {
                id: "slow".to_string(),
                kind: ProviderKind::CustomLocal,
                display_name: "Slow Mock".to_string(),
                base_url: format!("http://{addr}"),
                api_key: None,
                model_id: "slow-model".to_string(),
                enabled: true,
            },
            true,
        )
        .unwrap();

    let workspace = WorkspaceManager::new(cfg_dir.path());
    workspace
        .open_workspace(proj_dir.path().to_str().unwrap(), || {})
        .unwrap();
    let skills = SkillManager::new(cfg_dir.path());
    let memory = MemoryManager::new(cfg_dir.path());
    let artifacts = ArtifactManager::new(cfg_dir.path());

    let orchestrator = std::sync::Arc::new(AgentOrchestrator::new());
    let orch_cancel = std::sync::Arc::clone(&orchestrator);
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(60)).await;
        orch_cancel.cancel_turn();
    });

    let started = std::time::Instant::now();
    let res = orchestrator
        .run_turn(
            "turn-cancel",
            None,
            vec![ChatMessage {
                role: ChatRole::User,
                content: "hii".to_string(),
                tool_calls: vec![],
                tool_call_id: None,
                tool_name: None,
            }],
            &providers,
            &workspace,
            &skills,
            &memory,
            &artifacts,
            |_| {},
        )
        .await;

    assert!(res.is_err());
    assert_eq!(res.unwrap_err().code, "CANCELLED");
    assert!(started.elapsed() < std::time::Duration::from_secs(1));
}

#[tokio::test]
async fn different_models_share_memory_and_recover_from_context_overflow() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let captured_req2 = std::sync::Arc::new(parking_lot::Mutex::new(String::new()));
    let captured_clone = std::sync::Arc::clone(&captured_req2);

    tokio::spawn(async move {
        // Call 1 (Agent A): writes file
        if let Ok((mut s1, _)) = listener.accept().await {
            let mut buf = [0u8; 16384];
            let _ = s1.read(&mut buf).await;
            let body = json!({
                "choices": [{
                    "message": {
                        "content": "",
                        "tool_calls": [{
                            "id": "call_a1",
                            "type": "function",
                            "function": {
                                "name": "write_file",
                                "arguments": "{\"path\":\"score.js\",\"content\":\"export const score = 100;\"}"
                            }
                        }]
                    },
                    "finish_reason": "tool_calls"
                }]
            })
            .to_string();
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = s1.write_all(resp.as_bytes()).await;
            let _ = s1.shutdown().await;
        }
        // Call 2 (Agent A): completes turn -> recorded into shared memory
        if let Ok((mut s2, _)) = listener.accept().await {
            let mut buf = [0u8; 16384];
            let _ = s2.read(&mut buf).await;
            let body = json!({
                "choices": [{
                    "message": { "content": "Created score.js with initial score 100." },
                    "finish_reason": "stop"
                }]
            })
            .to_string();
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = s2.write_all(resp.as_bytes()).await;
            let _ = s2.shutdown().await;
        }
        // Call 3 (Agent B switched provider): simulates context limit exceeded -> forces overflow compaction & retry
        if let Ok((mut s3, _)) = listener.accept().await {
            let mut buf = [0u8; 16384];
            let _ = s3.read(&mut buf).await;
            let err_body = json!({
                "error": { "message": "This model's maximum context length is exceeded" }
            })
            .to_string();
            let resp = format!(
                "HTTP/1.1 400 Bad Request\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{err_body}",
                err_body.len()
            );
            let _ = s3.write_all(resp.as_bytes()).await;
            let _ = s3.shutdown().await;
        }
        // Call 4 (Agent B retry after compaction): captures full prompt with shared memory from Agent A
        if let Ok((mut s4, _)) = listener.accept().await {
            let mut buf = [0u8; 32768];
            let n = s4.read(&mut buf).await.unwrap_or(0);
            *captured_clone.lock() = String::from_utf8_lossy(&buf[..n]).to_string();
            let body = json!({
                "choices": [{
                    "message": { "content": "Agent A created score.js; continuing from shared memory." },
                    "finish_reason": "stop"
                }]
            })
            .to_string();
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = s4.write_all(resp.as_bytes()).await;
            let _ = s4.shutdown().await;
        }
    });

    let cfg_dir = tempdir().unwrap();
    let proj_dir = tempdir().unwrap();
    let providers = AiProviderManager::new(cfg_dir.path()).unwrap();
    providers
        .save_provider(
            ProviderConfig {
                id: "agent-a".to_string(),
                kind: ProviderKind::NvidiaNim,
                display_name: "Agent Alpha".to_string(),
                base_url: format!("http://{addr}/v1"),
                api_key: Some("k".to_string()),
                model_id: "alpha-70b".to_string(),
                enabled: true,
            },
            true,
        )
        .unwrap();
    providers
        .save_provider(
            ProviderConfig {
                id: "agent-b".to_string(),
                kind: ProviderKind::Ollama,
                display_name: "Agent Beta".to_string(),
                base_url: format!("http://{addr}/v1"),
                api_key: None,
                model_id: "beta-coder".to_string(),
                enabled: true,
            },
            false,
        )
        .unwrap();

    let workspace = WorkspaceManager::new(cfg_dir.path());
    workspace
        .open_workspace(proj_dir.path().to_str().unwrap(), || {})
        .unwrap();
    let skills = SkillManager::new(cfg_dir.path());
    let memory = MemoryManager::new(cfg_dir.path());
    let artifacts = ArtifactManager::new(cfg_dir.path());

    let orchestrator = AgentOrchestrator::new();
    orchestrator.set_mode(AgentMode::Super);

    // Turn 1 with Agent Alpha
    let r1 = orchestrator
        .run_turn(
            "turn-a",
            Some("agent-a"),
            vec![ChatMessage {
                role: ChatRole::User,
                content: "Create score.js module".to_string(),
                tool_calls: vec![],
                tool_call_id: None,
                tool_name: None,
            }],
            &providers,
            &workspace,
            &skills,
            &memory,
            &artifacts,
            |_| {},
        )
        .await
        .unwrap();
    assert!(r1.contains("score.js"));

    // Turn 2 with Agent Beta (new provider + large history triggering overflow compaction)
    let r2 = orchestrator
        .run_turn(
            "turn-b",
            Some("agent-b"),
            vec![
                ChatMessage {
                    role: ChatRole::User,
                    content: format!("Old verbose discussion {}", "a".repeat(3500)),
                    tool_calls: vec![],
                    tool_call_id: None,
                    tool_name: None,
                },
                ChatMessage {
                    role: ChatRole::Assistant,
                    content: format!("Old verbose answer {}", "b".repeat(3500)),
                    tool_calls: vec![],
                    tool_call_id: None,
                    tool_name: None,
                },
                ChatMessage {
                    role: ChatRole::User,
                    content: "What did we create earlier with score.js?".to_string(),
                    tool_calls: vec![],
                    tool_call_id: None,
                    tool_name: None,
                },
            ],
            &providers,
            &workspace,
            &skills,
            &memory,
            &artifacts,
            |_| {},
        )
        .await
        .unwrap();

    assert!(r2.contains("shared memory"));
    let req_payload = captured_req2.lock().clone();
    assert!(req_payload.contains("Shared Project Memory"));
    assert!(req_payload.contains("Agent Alpha (alpha-70b)"));
    assert!(req_payload.contains("score.js"));
}

#[tokio::test]
async fn end_of_turn_ui_craft_refinement_catches_and_fixes_slop_on_disk() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    tokio::spawn(async move {
        // Turn 1: model writes landing.tsx containing UI slop tells
        if let Ok((mut s1, _)) = listener.accept().await {
            let mut buf = [0u8; 8192];
            let _ = s1.read(&mut buf).await;
            let body1 = json!({
                "choices": [{
                    "message": {
                        "tool_calls": [{
                            "id": "call_ui_1",
                            "type": "function",
                            "function": {
                                "name": "write_file",
                                "arguments": "{\"path\":\"landing.tsx\",\"content\":\"<h1 className='bg-clip-text animate-pulse'>Supercharge ✨</h1>\"}"
                            }
                        }]
                    },
                    "finish_reason": "tool_calls"
                }]
            })
            .to_string();
            let resp1 = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body1}",
                body1.len()
            );
            let _ = s1.write_all(resp1.as_bytes()).await;
            let _ = s1.shutdown().await;
        }
        // Turn 2: model attempts premature final message
        if let Ok((mut s2, _)) = listener.accept().await {
            let mut buf = [0u8; 8192];
            let _ = s2.read(&mut buf).await;
            let body2 = json!({
                "choices": [{
                    "message": { "content": "Built landing.tsx." },
                    "finish_reason": "stop"
                }]
            })
            .to_string();
            let resp2 = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body2}",
                body2.len()
            );
            let _ = s2.write_all(resp2.as_bytes()).await;
            let _ = s2.shutdown().await;
        }
        // Turn 3: end-of-turn UI refinement pass fixes slop in landing.tsx
        if let Ok((mut s3, _)) = listener.accept().await {
            let mut buf = [0u8; 16384];
            let _ = s3.read(&mut buf).await;
            let req = String::from_utf8_lossy(&buf);
            assert!(req.contains("craft refinement pass") || req.contains("bg-clip-text"));
            let body3 = json!({
                "choices": [{
                    "message": {
                        "tool_calls": [{
                            "id": "call_ui_2",
                            "type": "function",
                            "function": {
                                "name": "write_file",
                                "arguments": "{\"path\":\"landing.tsx\",\"content\":\"<h1 className='text-neutral-100 font-medium'>Inspect telemetry locally</h1>\"}"
                            }
                        }]
                    },
                    "finish_reason": "tool_calls"
                }]
            })
            .to_string();
            let resp3 = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body3}",
                body3.len()
            );
            let _ = s3.write_all(resp3.as_bytes()).await;
            let _ = s3.shutdown().await;
        }
        // Turn 4: clean refined summary with excessive exclamation cleaned up
        if let Ok((mut s4, _)) = listener.accept().await {
            let mut buf = [0u8; 16384];
            let _ = s4.read(&mut buf).await;
            let body4 = json!({
                "choices": [{
                    "message": { "content": "Refined landing.tsx cleanly!!" },
                    "finish_reason": "stop"
                }]
            })
            .to_string();
            let resp4 = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body4}",
                body4.len()
            );
            let _ = s4.write_all(resp4.as_bytes()).await;
            let _ = s4.shutdown().await;
        }
    });

    let cfg_dir = tempdir().unwrap();
    let proj_dir = tempdir().unwrap();
    let providers = AiProviderManager::new(cfg_dir.path()).unwrap();
    providers
        .save_provider(
            ProviderConfig {
                id: "mock".to_string(),
                kind: ProviderKind::CustomLocal,
                display_name: "Mock Local".to_string(),
                base_url: format!("http://{addr}"),
                api_key: None,
                model_id: "local-test-model".to_string(),
                enabled: true,
            },
            true,
        )
        .unwrap();

    let workspace = WorkspaceManager::new(cfg_dir.path());
    workspace
        .open_workspace(proj_dir.path().to_str().unwrap(), || {})
        .unwrap();
    let skills = SkillManager::new(cfg_dir.path());
    let memory = MemoryManager::new(cfg_dir.path());
    let artifacts = ArtifactManager::new(cfg_dir.path());

    let orchestrator = AgentOrchestrator::new();
    orchestrator.set_mode(AgentMode::Super);

    let mut events = Vec::new();
    let reply = orchestrator
        .run_turn(
            "turn-ui-refine",
            None,
            vec![ChatMessage {
                role: ChatRole::User,
                content: "Build a clean React landing page in landing.tsx".to_string(),
                tool_calls: vec![],
                tool_call_id: None,
                tool_name: None,
            }],
            &providers,
            &workspace,
            &skills,
            &memory,
            &artifacts,
            |ev| events.push(ev),
        )
        .await
        .unwrap();

    assert_eq!(reply, "Refined landing.tsx cleanly.");
    let final_code = workspace.read_file("landing.tsx").unwrap();
    assert!(!final_code.contains("animate-pulse"));
    assert!(!final_code.contains("bg-clip-text"));
    assert!(final_code.contains("Inspect telemetry locally"));
    assert!(events
        .iter()
        .any(|e| matches!(e, AgentEvent::Status { phase, .. } if phase == "polishing")));
}

#[tokio::test]
async fn gravitas_gates_enforce_read_before_edit_and_block_identical_retry() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    tokio::spawn(async move {
        let mut step = 0usize;
        while step < 4 {
            let Ok((mut s, _)) = listener.accept().await else {
                break;
            };
            let mut buf = [0u8; 16384];
            let n = s.read(&mut buf).await.unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]).to_string();

            let body = match step {
                0 => {
                    // Turn 1: tries edit_file on existing app.rs WITHOUT reading first -> should hit GRAVITAS GROUNDING GATE
                    json!({
                        "choices": [{
                            "message": {
                                "tool_calls": [{
                                    "id": "call_edit_unread",
                                    "type": "function",
                                    "function": {
                                        "name": "edit_file",
                                        "arguments": "{\"path\":\"app.rs\",\"target\":\"v1\",\"replacement\":\"v2\"}"
                                    }
                                }]
                            },
                            "finish_reason": "tool_calls"
                        }]
                    })
                }
                1 => {
                    assert!(req.contains("GRAVITAS GROUNDING GATE"));
                    // Turn 2: tries identical failing call again -> should hit GRAVITAS NO-EXACT-RETRY GATE
                    json!({
                        "choices": [{
                            "message": {
                                "tool_calls": [{
                                    "id": "call_edit_identical",
                                    "type": "function",
                                    "function": {
                                        "name": "edit_file",
                                        "arguments": "{\"path\":\"app.rs\",\"target\":\"v1\",\"replacement\":\"v2\"}"
                                    }
                                }]
                            },
                            "finish_reason": "tool_calls"
                        }]
                    })
                }
                2 => {
                    assert!(req.contains("GRAVITAS NO-EXACT-RETRY GATE"));
                    // Turn 3: reads app.rs cleanly, then edits with fresh tool_call arguments/id
                    json!({
                        "choices": [{
                            "message": {
                                "tool_calls": [
                                    {
                                        "id": "call_read_first",
                                        "type": "function",
                                        "function": {
                                            "name": "read_file",
                                            "arguments": "{\"path\":\"app.rs\"}"
                                        }
                                    },
                                    {
                                        "id": "call_edit_grounded",
                                        "type": "function",
                                        "function": {
                                            "name": "edit_file",
                                            "arguments": "{\"path\":\"app.rs\",\"target\":\"const VER: &str = \\\"v1\\\";\",\"replacement\":\"const VER: &str = \\\"v2\\\";\"}"
                                        }
                                    }
                                ]
                            },
                            "finish_reason": "tool_calls"
                        }]
                    })
                }
                _ => {
                    json!({
                        "choices": [{
                            "message": { "content": "Grounded, edited app.rs to v2." },
                            "finish_reason": "stop"
                        }]
                    })
                }
            }
            .to_string();

            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = s.write_all(resp.as_bytes()).await;
            let _ = s.shutdown().await;
            step += 1;
        }
    });

    let cfg_dir = tempdir().unwrap();
    let proj_dir = tempdir().unwrap();
    std::fs::write(proj_dir.path().join("app.rs"), "const VER: &str = \"v1\";\n").unwrap();

    let providers = AiProviderManager::new(cfg_dir.path()).unwrap();
    providers
        .save_provider(
            ProviderConfig {
                id: "mock".to_string(),
                kind: ProviderKind::CustomLocal,
                display_name: "Mock Local".to_string(),
                base_url: format!("http://{addr}"),
                api_key: None,
                model_id: "local-gravitas".to_string(),
                enabled: true,
            },
            true,
        )
        .unwrap();

    let workspace = WorkspaceManager::new(cfg_dir.path());
    workspace
        .open_workspace(proj_dir.path().to_str().unwrap(), || {})
        .unwrap();
    let skills = SkillManager::new(cfg_dir.path());
    let memory = MemoryManager::new(cfg_dir.path());
    let artifacts = ArtifactManager::new(cfg_dir.path());
    let orchestrator = AgentOrchestrator::new();
    orchestrator.set_mode(AgentMode::Super);

    let reply = orchestrator
        .run_turn(
            "turn-gravitas",
            None,
            vec![ChatMessage {
                role: ChatRole::User,
                content: "Update VER in app.rs from v1 to v2".to_string(),
                tool_calls: vec![],
                tool_call_id: None,
                tool_name: None,
            }],
            &providers,
            &workspace,
            &skills,
            &memory,
            &artifacts,
            |_| {},
        )
        .await
        .unwrap();

    assert_eq!(reply, "Grounded, edited app.rs to v2.");
    assert_eq!(
        workspace.read_file("app.rs").unwrap(),
        "const VER: &str = \"v2\";\n"
    );
}

async fn drain_http_request(stream: &mut tokio::net::TcpStream) {
    let mut raw = Vec::new();
    let mut chunk = [0u8; 4096];
    let mut expected_total = None;
    loop {
        match stream.read(&mut chunk).await {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                raw.extend_from_slice(&chunk[..n]);
                if expected_total.is_none() {
                    if let Some(hdr_end) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                        let hdr_str = String::from_utf8_lossy(&raw[..hdr_end]);
                        let content_len = hdr_str
                            .lines()
                            .find_map(|line| {
                                let (k, v) = line.split_once(':')?;
                                if k.trim().eq_ignore_ascii_case("content-length") {
                                    v.trim().parse::<usize>().ok()
                                } else {
                                    None
                                }
                            })
                            .unwrap_or(0);
                        expected_total = Some(hdr_end + 4 + content_len);
                    }
                }
                if let Some(total) = expected_total {
                    if raw.len() >= total {
                        break;
                    }
                }
            }
        }
    }
}

#[tokio::test]
async fn stream_interruption_recovers_and_loops_until_completion() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    tokio::spawn(async move {
        // Attempt 1: simulate truncated chunked SSE response ("error decoding response body")
        if let Ok((mut s1, _)) = listener.accept().await {
            drain_http_request(&mut s1).await;
            let partial = concat!(
                "HTTP/1.1 200 OK\r\n",
                "Content-Type: text/event-stream\r\n",
                "Transfer-Encoding: chunked\r\n",
                "Connection: close\r\n\r\n",
                "20\r\n",
                "data: {\"choices\":[{\"delta\":{\"c"
            );
            let _ = s1.write_all(partial.as_bytes()).await;
            let _ = s1.shutdown().await;
        }

        // Attempt 2 (automatic retry): model calls write_file
        if let Ok((mut s2, _)) = listener.accept().await {
            drain_http_request(&mut s2).await;
            let body = json!({
                "choices": [{
                    "message": {
                        "role": "assistant",
                        "content": "",
                        "tool_calls": [{
                            "id": "call_rec_1",
                            "type": "function",
                            "function": {
                                "name": "write_file",
                                "arguments": "{\"path\":\"recovered.txt\",\"content\":\"done after retry\"}"
                            }
                        }]
                    }
                }]
            })
            .to_string();
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = s2.write_all(resp.as_bytes()).await;
            let _ = s2.shutdown().await;
        }

        // Attempt 3: final summary
        if let Ok((mut s3, _)) = listener.accept().await {
            drain_http_request(&mut s3).await;
            let body = json!({
                "choices": [{
                    "message": { "role": "assistant", "content": "Recovered stream and created recovered.txt." }
                }]
            })
            .to_string();
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = s3.write_all(resp.as_bytes()).await;
            let _ = s3.shutdown().await;
        }
    });

    let cfg_dir = tempdir().unwrap();
    let proj_dir = tempdir().unwrap();
    let providers = AiProviderManager::new(cfg_dir.path()).unwrap();
    providers
        .save_provider(
            ProviderConfig {
                id: "mock".to_string(),
                kind: ProviderKind::CustomLocal,
                display_name: "Mock Stream Recovery".to_string(),
                base_url: format!("http://{addr}"),
                api_key: None,
                model_id: "local-test".to_string(),
                enabled: true,
            },
            true,
        )
        .unwrap();

    let workspace = WorkspaceManager::new(cfg_dir.path());
    workspace
        .open_workspace(proj_dir.path().to_str().unwrap(), || {})
        .unwrap();
    let skills = SkillManager::new(cfg_dir.path());
    let memory = MemoryManager::new(cfg_dir.path());
    let artifacts = ArtifactManager::new(cfg_dir.path());
    let orchestrator = AgentOrchestrator::new();
    orchestrator.set_mode(AgentMode::Super);

    let reply = orchestrator
        .run_turn(
            "turn-stream-recovery",
            None,
            vec![ChatMessage {
                role: ChatRole::User,
                content: "Create recovered.txt".to_string(),
                tool_calls: vec![],
                tool_call_id: None,
                tool_name: None,
            }],
            &providers,
            &workspace,
            &skills,
            &memory,
            &artifacts,
            |_| {},
        )
        .await
        .unwrap();

    assert_eq!(reply, "Recovered stream and created recovered.txt.");
    assert_eq!(workspace.read_file("recovered.txt").unwrap(), "done after retry");
}

#[tokio::test]
async fn multi_file_turn_creates_and_edits_multiple_files() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    tokio::spawn(async move {
        // Turn 1: batch creation of 2 files + read existing file
        if let Ok((mut s1, _)) = listener.accept().await {
            drain_http_request(&mut s1).await;
            let body = json!({
                "choices": [{
                    "message": {
                        "role": "assistant",
                        "content": "",
                        "tool_calls": [
                            {
                                "id": "c1",
                                "type": "function",
                                "function": {
                                    "name": "write_file",
                                    "arguments": "{\"path\":\"src/index.html\",\"content\":\"<h1>App</h1>\"}"
                                }
                            },
                            {
                                "id": "c2",
                                "type": "function",
                                "function": {
                                    "name": "write_file",
                                    "arguments": "{\"path\":\"src/styles.css\",\"content\":\"body { margin: 0; }\"}"
                                }
                            },
                            {
                                "id": "c3",
                                "type": "function",
                                "function": {
                                    "name": "read_file",
                                    "arguments": "{\"path\":\"app.js\"}"
                                }
                            }
                        ]
                    }
                }]
            })
            .to_string();
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = s1.write_all(resp.as_bytes()).await;
            let _ = s1.shutdown().await;
        }

        // Turn 2: edit existing file + create third file
        if let Ok((mut s2, _)) = listener.accept().await {
            drain_http_request(&mut s2).await;
            let body = json!({
                "choices": [{
                    "message": {
                        "role": "assistant",
                        "content": "",
                        "tool_calls": [
                            {
                                "id": "c4",
                                "type": "function",
                                "function": {
                                    "name": "edit_file",
                                    "arguments": "{\"path\":\"app.js\",\"target\":\"console.log('v1');\",\"replacement\":\"console.log('v2');\"}"
                                }
                            },
                            {
                                "id": "c5",
                                "type": "function",
                                "function": {
                                    "name": "write_file",
                                    "arguments": "{\"path\":\"src/app.ts\",\"content\":\"export const ready = true;\"}"
                                }
                            }
                        ]
                    }
                }]
            })
            .to_string();
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = s2.write_all(resp.as_bytes()).await;
            let _ = s2.shutdown().await;
        }

        // Turn 3: final summary
        if let Ok((mut s3, _)) = listener.accept().await {
            drain_http_request(&mut s3).await;
            let body = json!({
                "choices": [{
                    "message": { "role": "assistant", "content": "Created 3 files and updated app.js." }
                }]
            })
            .to_string();
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = s3.write_all(resp.as_bytes()).await;
            let _ = s3.shutdown().await;
        }
    });

    let cfg_dir = tempdir().unwrap();
    let proj_dir = tempdir().unwrap();
    std::fs::write(proj_dir.path().join("app.js"), "console.log('v1');\n").unwrap();

    let providers = AiProviderManager::new(cfg_dir.path()).unwrap();
    providers
        .save_provider(
            ProviderConfig {
                id: "mock".to_string(),
                kind: ProviderKind::CustomLocal,
                display_name: "Mock Multi-File".to_string(),
                base_url: format!("http://{addr}"),
                api_key: None,
                model_id: "local-test".to_string(),
                enabled: true,
            },
            true,
        )
        .unwrap();

    let workspace = WorkspaceManager::new(cfg_dir.path());
    workspace
        .open_workspace(proj_dir.path().to_str().unwrap(), || {})
        .unwrap();
    let skills = SkillManager::new(cfg_dir.path());
    let memory = MemoryManager::new(cfg_dir.path());
    let artifacts = ArtifactManager::new(cfg_dir.path());
    let orchestrator = AgentOrchestrator::new();
    orchestrator.set_mode(AgentMode::Super);

    let reply = orchestrator
        .run_turn(
            "turn-multi-file",
            None,
            vec![ChatMessage {
                role: ChatRole::User,
                content: "Create src/index.html, src/styles.css, src/app.ts and update app.js".to_string(),
                tool_calls: vec![],
                tool_call_id: None,
                tool_name: None,
            }],
            &providers,
            &workspace,
            &skills,
            &memory,
            &artifacts,
            |_| {},
        )
        .await
        .unwrap();

    assert_eq!(reply, "Created 3 files and updated app.js.");
    assert_eq!(workspace.read_file("src/index.html").unwrap(), "<h1>App</h1>");
    assert_eq!(workspace.read_file("src/styles.css").unwrap(), "body { margin: 0; }");
    assert_eq!(workspace.read_file("src/app.ts").unwrap(), "export const ready = true;");
    assert_eq!(workspace.read_file("app.js").unwrap(), "console.log('v2');\n");
}

#[tokio::test]
async fn browsing_tool_turn_emits_live_browser_activity_and_exposes_cactus_needle_preset() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    let web_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let web_addr = web_listener.local_addr().unwrap();

    tokio::spawn(async move {
        if let Ok((mut s, _)) = web_listener.accept().await {
            drain_http_request(&mut s).await;
            let html = "<!doctype html><html><head><title>Needle Docs</title></head><body><h1>Needle 3</h1><p>Browser model ready.</p></body></html>";
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                html.len(),
                html
            );
            let _ = s.write_all(resp.as_bytes()).await;
            let _ = s.shutdown().await;
        }
    });

    tokio::spawn(async move {
        if let Ok((mut s1, _)) = listener.accept().await {
            drain_http_request(&mut s1).await;
            let fetch_url = format!("http://{web_addr}/");
            let body = json!({
                "choices": [{
                    "message": {
                        "role": "assistant",
                        "content": "",
                        "tool_calls": [{
                            "id": "b1",
                            "type": "function",
                            "function": {
                                "name": "fetch_webpage",
                                "arguments": json!({ "url": fetch_url }).to_string()
                            }
                        }]
                    }
                }]
            })
            .to_string();
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = s1.write_all(resp.as_bytes()).await;
            let _ = s1.shutdown().await;
        }

        if let Ok((mut s2, _)) = listener.accept().await {
            drain_http_request(&mut s2).await;
            let body = json!({
                "choices": [{
                    "message": { "role": "assistant", "content": "Fetched Needle Docs cleanly." }
                }]
            })
            .to_string();
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = s2.write_all(resp.as_bytes()).await;
            let _ = s2.shutdown().await;
        }
    });

    let cfg_dir = tempdir().unwrap();
    let proj_dir = tempdir().unwrap();
    let providers = AiProviderManager::new(cfg_dir.path()).unwrap();
    assert!(providers
        .presets()
        .iter()
        .any(|p| p.kind == ProviderKind::CactusNeedle));

    providers
        .save_provider(
            ProviderConfig {
                id: "mock".to_string(),
                kind: ProviderKind::CustomLocal,
                display_name: "Mock".to_string(),
                base_url: format!("http://{addr}"),
                api_key: None,
                model_id: "local-test".to_string(),
                enabled: true,
            },
            true,
        )
        .unwrap();

    let workspace = WorkspaceManager::new(cfg_dir.path());
    workspace
        .open_workspace(proj_dir.path().to_str().unwrap(), || {})
        .unwrap();
    let skills = SkillManager::new(cfg_dir.path());
    let memory = MemoryManager::new(cfg_dir.path());
    let artifacts = ArtifactManager::new(cfg_dir.path());
    let orchestrator = AgentOrchestrator::new();
    orchestrator.set_mode(AgentMode::Super);

    let mut events = Vec::new();
    let reply = orchestrator
        .run_turn(
            "turn-browser-ui",
            None,
            vec![ChatMessage {
                role: ChatRole::User,
                content: format!("Open http://{web_addr}/ and summarize it"),
                tool_calls: vec![],
                tool_call_id: None,
                tool_name: None,
            }],
            &providers,
            &workspace,
            &skills,
            &memory,
            &artifacts,
            |ev| events.push(ev),
        )
        .await
        .unwrap();

    assert_eq!(reply, "Fetched Needle Docs cleanly.");
    assert!(events.iter().any(|ev| matches!(
        ev,
        AgentEvent::BrowserActivity { action, status, .. }
            if action == "extract" && status == "running"
    )));
    assert!(events.iter().any(|ev| matches!(
        ev,
        AgentEvent::BrowserActivity { action, status, content_markdown: Some(md), .. }
            if action == "extract" && status == "done" && md.contains("Needle 3")
    )));
}
