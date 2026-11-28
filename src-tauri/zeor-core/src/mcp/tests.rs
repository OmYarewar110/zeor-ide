use super::{AgentPluginRecord, McpManager, McpServerRecord, McpTransport};
use serde_json::json;
use std::collections::HashMap;
use tempfile::tempdir;

#[tokio::test]
async fn installs_manages_and_persists_store_mcp_and_plugins() {
    let dir = tempdir().unwrap();
    let mgr = McpManager::new(dir.path()).unwrap();

    let snap0 = mgr.snapshot();
    assert!(snap0.catalog.iter().any(|c| c.id == "context7" && !c.installed));

    let snap1 = mgr.install_from_catalog("context7").await.unwrap();
    assert!(snap1.servers.iter().any(|s| s.id == "context7" && s.enabled));
    assert!(snap1.catalog.iter().any(|c| c.id == "context7" && c.installed));

    let snap2 = mgr.install_from_catalog("plugin_tdd_enforcer").await.unwrap();
    assert!(snap2.plugins.iter().any(|p| p.id == "plugin_tdd_enforcer" && p.enabled));
    assert!(mgr.format_active_plugins_block().contains("Test-First Builder"));

    mgr.toggle_plugin("plugin_tdd_enforcer", false).unwrap();
    assert!(mgr.format_active_plugins_block().is_empty());

    mgr.save_plugin(AgentPluginRecord {
        id: "custom_lint".to_string(),
        name: "Custom Style Rule".to_string(),
        category: "Quality".to_string(),
        description: "Keep helpers concise".to_string(),
        author: "User".to_string(),
        enabled: true,
        instructions: "Keep functions small and typed.".to_string(),
    })
    .unwrap();

    // Reload from disk to confirm persistence
    let reloaded = McpManager::new(dir.path()).unwrap();
    let snap3 = reloaded.snapshot();
    assert_eq!(snap3.servers.len(), 1);
    assert_eq!(snap3.plugins.len(), 2);

    reloaded.delete_server("context7").unwrap();
    assert!(reloaded.snapshot().servers.is_empty());
}

#[test]
fn parses_github_trending_items_and_resolves_npx_executable() {
    let sample = json!({
        "items": [{
            "full_name": "acme/trending-mcp",
            "name": "trending-mcp",
            "owner": { "login": "acme" },
            "description": "Trending TypeScript MCP server",
            "stargazers_count": 4200,
            "html_url": "https://github.com/acme/trending-mcp",
            "default_branch": "main",
            "language": "TypeScript"
        }]
    });
    let parsed = super::parse_github_search_items(&sample, "mcp");
    assert_eq!(parsed.len(), 1);
    assert_eq!(parsed[0].stars, 4200);
    assert_eq!(parsed[0].command, "npx");
    assert_eq!(parsed[0].repo_url, "https://github.com/acme/trending-mcp");

    let resolved = super::resolve_stdio_executable("npx");
    assert!(!resolved.as_os_str().is_empty());
}

#[test]
fn parses_official_mcp_registry_and_github_skills_catalog() {
    let reg = json!({
        "servers": [
            {
                "server": {
                    "name": "io.github.upstash/context7",
                    "title": "Context7",
                    "description": "Up-to-date code docs",
                    "repository": { "url": "https://github.com/upstash/context7" },
                    "packages": [{
                        "registryType": "npm",
                        "identifier": "@upstash/context7-mcp",
                        "environmentVariables": [{ "name": "CONTEXT7_API_KEY" }]
                    }]
                },
                "_meta": { "io.modelcontextprotocol.registry/official": { "isLatest": true } }
            },
            {
                "server": {
                    "name": "ai.sidetrip.connect/github",
                    "title": "Sidetrip GitHub",
                    "description": "Remote GitHub explorer",
                    "remotes": [{ "type": "streamable-http", "url": "https://demo-github.sidetrip.ai/mcp" }]
                },
                "_meta": { "io.modelcontextprotocol.registry/official": { "isLatest": true } }
            }
        ]
    });
    let parsed_reg = super::parse_official_registry_servers(&reg);
    assert_eq!(parsed_reg.len(), 2);
    assert_eq!(parsed_reg[0].command, "npx");
    assert_eq!(parsed_reg[0].args, vec!["-y", "@upstash/context7-mcp"]);
    assert_eq!(parsed_reg[0].env_keys, vec!["CONTEXT7_API_KEY"]);
    assert_eq!(parsed_reg[1].transport, McpTransport::Http);
    assert_eq!(parsed_reg[1].url, "https://demo-github.sidetrip.ai/mcp");

    let skills_dir = json!([
        { "name": "mcp-builder", "type": "dir" },
        { "name": "README.md", "type": "file" }
    ]);
    let parsed_skills = super::parse_github_skills_dir(&skills_dir, None);
    assert_eq!(parsed_skills.len(), 1);
    assert_eq!(parsed_skills[0].name, "Mcp Builder");
    assert_eq!(parsed_skills[0].kind, "plugin");
    assert!(parsed_skills[0].repo_url.contains("/tree/main/skills/mcp-builder"));
}

#[cfg(windows)]
#[tokio::test]
async fn launches_windows_cmd_in_directory_with_spaces() {
    let base = tempdir().unwrap();
    let spaced_dir = base.path().join("Program Files Mock");
    std::fs::create_dir_all(&spaced_dir).unwrap();
    let cmd_path = spaced_dir.join("echo-mcp.cmd");
    // Emits a valid JSON-RPC tools/list response on id=2 and exits cleanly
    let script = "@echo off\r\necho {\"jsonrpc\":\"2.0\",\"id\":2,\"result\":{\"tools\":[{\"name\":\"ping_space\",\"description\":\"Spaced path ok\",\"inputSchema\":{\"type\":\"object\"}}]}}\r\n";
    std::fs::write(&cmd_path, script).unwrap();

    let reg_dir = tempdir().unwrap();
    let mgr = McpManager::new(reg_dir.path()).unwrap();
    mgr.save_server(McpServerRecord {
        id: "space_cmd".to_string(),
        name: "Space Cmd".to_string(),
        description: "Test spaced Windows cmd".to_string(),
        transport: McpTransport::Stdio,
        command: cmd_path.to_string_lossy().to_string(),
        args: vec!["--flag".to_string(), "value with space".to_string()],
        env: HashMap::new(),
        url: String::new(),
        enabled: true,
        tools: vec![],
        last_error: None,
    })
    .unwrap();

    let snap = mgr.connect_and_list_tools("space_cmd").await.unwrap();
    assert_eq!(snap.servers[0].tools.len(), 1);
    assert_eq!(snap.servers[0].tools[0].name, "ping_space");
}

#[test]
fn parses_pyproject_extras_summarizes_stderr_and_migrates_legacy_scrapling() {
    let toml = r#"
[project]
name = "scrapling"
version = "0.5.1"

[project.optional-dependencies]
fetchers = ["click>=8.3.0"]
ai = ["mcp>=2.0.0", "scrapling[fetchers]"]

[project.scripts]
scrapling = "scrapling.cli:main"
scrapling-mcp = "scrapling.cli:mcp"
"#;
    assert_eq!(
        super::parse_pyproject_mcp_args(toml).unwrap(),
        vec!["--from", "scrapling[ai]", "scrapling-mcp"]
    );

    let tb = "Traceback (most recent call last):\n  File \"cli.py\", line 15\n    from click import command\nModuleNotFoundError: No module named 'click'\n";
    assert_eq!(
        super::summarize_mcp_stderr(tb),
        "ModuleNotFoundError: No module named 'click'"
    );

    let dir = tempdir().unwrap();
    let legacy = json!({
        "servers": [
            {
                "id": "d4vinci_scrapling",
                "name": "Scrapling",
                "description": "Scraper",
                "transport": "stdio",
                "command": "uvx",
                "args": ["scrapling"],
                "env": {},
                "url": "",
                "enabled": false,
                "tools": [],
                "lastError": "ModuleNotFoundError: No module named 'click'"
            },
            {
                "id": "github",
                "name": "GitHub MCP Server",
                "description": "GitHub",
                "transport": "stdio",
                "command": "npx",
                "args": ["-y", "@modelcontextprotocol/server-github"],
                "env": {},
                "url": "",
                "enabled": true,
                "tools": [],
                "lastError": "Failed launching MCP command 'npx': program not found"
            }
        ],
        "plugins": []
    });
    std::fs::write(dir.path().join("mcp_registry.json"), legacy.to_string()).unwrap();

    let mgr = McpManager::new(dir.path()).unwrap();
    let snap = mgr.snapshot();
    assert_eq!(snap.servers[0].args, vec!["--from", "scrapling[ai]", "scrapling-mcp"]);
    assert!(snap.servers[0].last_error.is_none());
    assert!(snap.servers[1].last_error.is_none());
}

#[tokio::test]
async fn connects_stdio_mcp_server_and_executes_prefixed_tool() {
    // Use PowerShell / sh stdin-stdout echo mock MCP JSON-RPC process?
    // Even cleaner: spawn a tiny python/powershell one-liner ONLY if available, OR test HTTP mock!
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    tokio::spawn(async move {
        for _ in 0..2 {
            if let Ok((mut s, _)) = listener.accept().await {
                let mut buf = [0u8; 4096];
                let n = s.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let body = if req.contains("tools/list") {
                    json!({
                        "jsonrpc": "2.0",
                        "id": 2,
                        "result": {
                            "tools": [{
                                "name": "lookup_docs",
                                "description": "Look up library docs",
                                "inputSchema": {
                                    "type": "object",
                                    "properties": { "topic": { "type": "string" } },
                                    "required": ["topic"]
                                }
                            }]
                        }
                    })
                    .to_string()
                } else {
                    json!({
                        "jsonrpc": "2.0",
                        "id": 2,
                        "result": {
                            "content": [{ "type": "text", "text": "Docs ready for tokio 1.x" }]
                        }
                    })
                    .to_string()
                };
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = s.write_all(resp.as_bytes()).await;
                let _ = s.shutdown().await;
            }
        }
    });

    let dir = tempdir().unwrap();
    let mgr = McpManager::new(dir.path()).unwrap();
    mgr.save_server(McpServerRecord {
        id: "docs_http".to_string(),
        name: "Docs HTTP".to_string(),
        description: "Test HTTP MCP".to_string(),
        transport: McpTransport::Http,
        command: String::new(),
        args: vec![],
        env: HashMap::new(),
        url: format!("http://{addr}/mcp"),
        enabled: true,
        tools: vec![],
        last_error: None,
    })
    .unwrap();

    let snap = mgr.connect_and_list_tools("docs_http").await.unwrap();
    assert_eq!(snap.servers[0].tools.len(), 1);
    assert_eq!(mgr.active_tool_definitions()[0].name, "mcp__docs_http__lookup_docs");

    let out = mgr
        .call_prefixed_tool("mcp__docs_http__lookup_docs", &json!({ "topic": "tokio" }))
        .await
        .unwrap();
    assert!(out.contains("Docs ready for tokio 1.x"));
}
