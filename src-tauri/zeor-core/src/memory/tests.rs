use super::MemoryManager;
use crate::ai_providers::adapters::{ChatMessage, ChatRole};
use tempfile::tempdir;

#[test]
fn compacts_long_conversation_into_shared_persistent_memory_and_retrieves_past_context() {
    let cfg = tempdir().unwrap();
    let ws = tempdir().unwrap();
    let mgr = MemoryManager::new(cfg.path());

    // Simulate a large multi-turn conversation exceeding context budget.
    let mut history = Vec::new();
    history.push(ChatMessage {
        role: ChatRole::User,
        content: "Set up PostgreSQL database migrations using sqlx for users table".to_string(),
        tool_calls: vec![],
        tool_call_id: None,
        tool_name: None,
    });
    history.push(ChatMessage {
        role: ChatRole::Assistant,
        content: format!("Created migrations/001_users.sql {}", "x".repeat(4000)),
        tool_calls: vec![],
        tool_call_id: None,
        tool_name: None,
    });
    history.push(ChatMessage {
        role: ChatRole::User,
        content: "Now build the dark theme CSS grid layout".to_string(),
        tool_calls: vec![],
        tool_call_id: None,
        tool_name: None,
    });
    history.push(ChatMessage {
        role: ChatRole::Assistant,
        content: format!("Updated src/styles/grid.css {}", "y".repeat(4000)),
        tool_calls: vec![],
        tool_call_id: None,
        tool_name: None,
    });
    history.push(ChatMessage {
        role: ChatRole::User,
        content: "What database migration tool did we pick earlier?".to_string(),
        tool_calls: vec![],
        tool_call_id: None,
        tool_name: None,
    });

    let compacted = mgr.compact_history_if_needed(ws.path(), "NVIDIA NIM (llama-3.3)", history, 5000);
    assert!(compacted.compacted);
    assert!(compacted.archived_messages >= 2);
    assert!(compacted.kept_messages.len() < 5);

    // Reload MemoryManager in a fresh instance (simulating restarting or switching to another model)
    let mgr_reloaded = MemoryManager::new(cfg.path());
    mgr_reloaded.record_turn(
        ws.path(),
        "Ollama (qwen2.5-coder)",
        "Add header button",
        "Added header button in App.tsx",
        &["src/App.tsx".to_string()],
        &[],
    );

    let ctx = mgr_reloaded.format_memory_context(
        ws.path(),
        "What PostgreSQL sqlx migrations did we set up?",
        3,
    );
    assert!(ctx.contains("Shared Project Memory"));
    assert!(ctx.contains("sqlx"));
    assert!(ctx.contains("NVIDIA NIM (llama-3.3)"));
    assert!(ctx.contains("Ollama (qwen2.5-coder)"));
    assert!(ctx.contains("src/App.tsx"));
}

#[test]
fn persists_switches_and_deletes_workspace_chat_sessions() {
    let cfg = tempdir().unwrap();
    let ws = tempdir().unwrap();
    let mgr = MemoryManager::new(cfg.path());

    let s1 = mgr
        .save_session(
            ws.path(),
            super::ChatSessionRecord {
                id: "sess-1".to_string(),
                title: "Build 3D game".to_string(),
                updated_at: String::new(),
                messages: vec![serde_json::json!({"id": "m1", "role": "user", "content": "make 3d game", "tools": []})],
            },
        )
        .unwrap();
    assert_eq!(s1.len(), 1);

    let s2 = mgr
        .save_session(
            ws.path(),
            super::ChatSessionRecord {
                id: "sess-2".to_string(),
                title: "Fix Rust tests".to_string(),
                updated_at: String::new(),
                messages: vec![],
            },
        )
        .unwrap();
    assert_eq!(s2.len(), 2);

    let reloaded = MemoryManager::new(cfg.path());
    let listed = reloaded.list_sessions(ws.path());
    assert_eq!(listed.len(), 2);

    let after_del = reloaded.delete_session(ws.path(), "sess-1").unwrap();
    assert_eq!(after_del.len(), 1);
    assert_eq!(after_del[0].id, "sess-2");
}
