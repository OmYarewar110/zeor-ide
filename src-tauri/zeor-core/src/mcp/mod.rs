#[cfg(test)]
mod tests;

use crate::ai_providers::adapters::ToolDefinition;
use crate::error::{ZeorError, ZeorResult};
use parking_lot::Mutex;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum McpTransport {
    Stdio,
    Http,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpToolInfo {
    pub name: String,
    pub description: String,
    #[serde(default = "default_schema")]
    pub input_schema: Value,
}

fn default_schema() -> Value {
    json!({ "type": "object", "properties": {} })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpServerRecord {
    pub id: String,
    pub name: String,
    pub description: String,
    pub transport: McpTransport,
    #[serde(default)]
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: HashMap<String, String>,
    #[serde(default)]
    pub url: String,
    pub enabled: bool,
    #[serde(default)]
    pub tools: Vec<McpToolInfo>,
    #[serde(default)]
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentPluginRecord {
    pub id: String,
    pub name: String,
    pub category: String,
    pub description: String,
    pub author: String,
    pub enabled: bool,
    pub instructions: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoreCatalogItem {
    pub id: String,
    pub kind: String, // "mcp" | "plugin"
    pub name: String,
    pub category: String,
    pub description: String,
    pub author: String,
    pub transport: McpTransport,
    pub command: String,
    pub args: Vec<String>,
    pub env_keys: Vec<String>,
    pub url: String,
    pub instructions: String,
    pub installed: bool,
    #[serde(default)]
    pub stars: u64,
    #[serde(default)]
    pub repo_url: String,
    #[serde(default)]
    pub default_branch: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpRegistrySnapshot {
    pub servers: Vec<McpServerRecord>,
    pub plugins: Vec<AgentPluginRecord>,
    pub catalog: Vec<StoreCatalogItem>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PersistedRegistry {
    servers: Vec<McpServerRecord>,
    plugins: Vec<AgentPluginRecord>,
    #[serde(default)]
    remote_catalog: Vec<StoreCatalogItem>,
}

pub struct McpManager {
    file_path: Option<PathBuf>,
    state: Mutex<PersistedRegistry>,
    http: Client,
}

impl Default for McpManager {
    fn default() -> Self {
        Self::empty()
    }
}

impl McpManager {
    pub fn empty() -> Self {
        Self {
            file_path: None,
            state: Mutex::new(PersistedRegistry::default()),
            http: Client::builder()
                .timeout(Duration::from_secs(15))
                .build()
                .unwrap_or_else(|_| Client::new()),
        }
    }

    pub fn new(config_dir: &Path) -> ZeorResult<Self> {
        let file_path = config_dir.join("mcp_registry.json");
        let mut loaded = if file_path.exists() {
            let raw = fs::read_to_string(&file_path).map_err(|e| {
                ZeorError::new("MCP_LOAD_ERROR", format!("Failed reading MCP registry: {e}"), false)
            })?;
            serde_json::from_str::<PersistedRegistry>(&raw).unwrap_or_default()
        } else {
            PersistedRegistry::default()
        };
        // Repair legacy entries & clear stale Windows/uvx launch errors from older builds
        let mut migrated = false;
        for srv in &mut loaded.servers {
            if srv.id == "context7"
                && srv.command.eq_ignore_ascii_case("npx")
                && srv.args.iter().any(|a| a == "@upstash/context7")
            {
                for arg in &mut srv.args {
                    if arg == "@upstash/context7" {
                        *arg = "@upstash/context7-mcp".to_string();
                    }
                }
                srv.last_error = None;
                migrated = true;
            }
            if srv.command.eq_ignore_ascii_case("uvx")
                && srv.args.len() == 1
                && srv.args[0].eq_ignore_ascii_case("scrapling")
            {
                srv.args = vec![
                    "--from".to_string(),
                    "scrapling[ai]".to_string(),
                    "scrapling-mcp".to_string(),
                ];
                srv.last_error = None;
                migrated = true;
            }
            if let Some(err) = &srv.last_error {
                if err.contains("Failed launching MCP command 'npx': program not found")
                    || err.contains("'C:\\Program' is not recognized")
                    || err.contains("No module named 'click'")
                {
                    srv.last_error = None;
                    migrated = true;
                }
            }
        }
        let before_remote = loaded.remote_catalog.len();
        loaded.remote_catalog.retain(|item| {
            let broken_repo_npx = item.command == "npx"
                && item.args.len() == 2
                && item.args[1].contains('/')
                && !item.args[1].starts_with('@');
            let broken_scrapling = item.command == "uvx"
                && item.args.len() == 1
                && item.args[0].eq_ignore_ascii_case("scrapling");
            !(broken_repo_npx || broken_scrapling)
        });
        if loaded.remote_catalog.len() != before_remote {
            migrated = true;
        }
        let mgr = Self {
            file_path: Some(file_path),
            state: Mutex::new(loaded),
            http: Client::builder()
                .timeout(Duration::from_secs(15))
                .build()
                .unwrap_or_else(|_| Client::new()),
        };
        if migrated {
            let guard = mgr.state.lock();
            let _ = mgr.persist_locked(&guard);
        }
        Ok(mgr)
    }

    fn persist_locked(&self, reg: &PersistedRegistry) -> ZeorResult<()> {
        let Some(path) = &self.file_path else {
            return Ok(());
        };
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| {
                ZeorError::new("MCP_SAVE_ERROR", format!("Failed creating config dir: {e}"), false)
            })?;
        }
        let raw = serde_json::to_string_pretty(reg).map_err(|e| {
            ZeorError::new("MCP_SAVE_ERROR", format!("Failed serializing MCP registry: {e}"), false)
        })?;
        fs::write(path, raw).map_err(|e| {
            ZeorError::new("MCP_SAVE_ERROR", format!("Failed saving MCP registry: {e}"), false)
        })
    }

    pub fn snapshot(&self) -> McpRegistrySnapshot {
        let guard = self.state.lock();
        let server_ids: Vec<&str> = guard.servers.iter().map(|s| s.id.as_str()).collect();
        let plugin_ids: Vec<&str> = guard.plugins.iter().map(|p| p.id.as_str()).collect();

        let mut merged = builtin_store_catalog();
        for remote in &guard.remote_catalog {
            if !merged.iter().any(|b| b.id == remote.id) {
                merged.push(remote.clone());
            }
        }

        let catalog = merged
            .into_iter()
            .map(|mut item| {
                item.installed = if item.kind == "mcp" {
                    server_ids.contains(&item.id.as_str())
                } else {
                    plugin_ids.contains(&item.id.as_str())
                };
                item
            })
            .collect();

        McpRegistrySnapshot {
            servers: guard.servers.clone(),
            plugins: guard.plugins.clone(),
            catalog,
        }
    }

    pub async fn refresh_catalog_from_github(&self) -> ZeorResult<McpRegistrySnapshot> {
        self.refresh_marketplace(None).await
    }

    pub async fn refresh_marketplace(&self, query: Option<&str>) -> ZeorResult<McpRegistrySnapshot> {
        let q_trim = query.unwrap_or("").trim();
        let search_opt = (!q_trim.is_empty()).then_some(q_trim);
        let now = chrono::Utc::now();
        let cutoff = (now - chrono::Duration::days(120)).format("%Y-%m-%d").to_string();

        let (q_mcp, q_plugins) = if let Some(q) = search_opt {
            (
                format!("{q} topic:mcp-server"),
                format!("{q} (topic:agent-skills OR topic:claude-skills OR \"SKILL.md\")"),
            )
        } else {
            (
                format!("topic:mcp-server pushed:>{cutoff}"),
                format!("(topic:agent-skills OR topic:claude-skills OR \"SKILL.md\" agent) pushed:>{cutoff}"),
            )
        };

        let (official_res, skills_res, gh_mcp_res, gh_plugin_res) = tokio::join!(
            fetch_official_mcp_registry(&self.http, search_opt),
            fetch_anthropic_skills_catalog(&self.http, search_opt),
            search_github_repos(&self.http, &q_mcp, "mcp", 10),
            search_github_repos(&self.http, &q_plugins, "plugin", 8),
        );

        let mut fetched: Vec<StoreCatalogItem> = Vec::new();
        let mut errors: Vec<String> = Vec::new();

        for (label, res) in [
            ("Official MCP Registry", official_res),
            ("Agent Skills Registry", skills_res),
            ("GitHub MCP Search", gh_mcp_res),
            ("GitHub Agent Search", gh_plugin_res),
        ] {
            match res {
                Ok(items) => {
                    for item in items {
                        if !fetched.iter().any(|x| x.id == item.id) {
                            fetched.push(item);
                        }
                    }
                }
                Err(e) => errors.push(format!("{label}: {}", e.message)),
            }
        }

        if fetched.is_empty() && !errors.is_empty() {
            return Err(ZeorError::new(
                "MARKETPLACE_FETCH_ERROR",
                errors.join(" | "),
                true,
            ));
        }

        fetched.sort_by(|a, b| b.stars.cmp(&a.stars));

        {
            let mut guard = self.state.lock();
            if search_opt.is_some() {
                for existing in &guard.remote_catalog {
                    if !fetched.iter().any(|x| x.id == existing.id) && fetched.len() < 80 {
                        fetched.push(existing.clone());
                    }
                }
            }
            guard.remote_catalog = fetched;
            self.persist_locked(&guard)?;
        }

        Ok(self.snapshot())
    }

    pub async fn install_from_catalog(&self, catalog_id: &str) -> ZeorResult<McpRegistrySnapshot> {
        let mut item = {
            let guard = self.state.lock();
            builtin_store_catalog()
                .into_iter()
                .chain(guard.remote_catalog.iter().cloned())
                .find(|c| c.id == catalog_id)
                .ok_or_else(|| {
                    ZeorError::new("NOT_FOUND", format!("Store item '{catalog_id}' not found"), false)
                })?
        };

        // Enrich remote GitHub catalog item dynamically from package.json / SKILL.md / README.md on install
        if !item.repo_url.is_empty() {
            hydrate_github_catalog_item(&self.http, &mut item).await;
        }

        {
            let mut guard = self.state.lock();
            if item.kind == "mcp" {
                if !guard.servers.iter().any(|s| s.id == item.id) {
                    let mut env = HashMap::new();
                    for k in item.env_keys {
                        env.insert(k, String::new());
                    }
                    guard.servers.push(McpServerRecord {
                        id: item.id,
                        name: item.name,
                        description: item.description,
                        transport: item.transport,
                        command: item.command,
                        args: item.args,
                        env,
                        url: item.url,
                        enabled: true,
                        tools: Vec::new(),
                        last_error: None,
                    });
                }
            } else if !guard.plugins.iter().any(|p| p.id == item.id) {
                guard.plugins.push(AgentPluginRecord {
                    id: item.id,
                    name: item.name,
                    category: item.category,
                    description: item.description,
                    author: item.author,
                    enabled: true,
                    instructions: item.instructions,
                });
            }
            self.persist_locked(&guard)?;
        }

        Ok(self.snapshot())
    }

    pub fn save_server(&self, mut server: McpServerRecord) -> ZeorResult<McpRegistrySnapshot> {
        if server.name.trim().is_empty() {
            return Err(ZeorError::new("INVALID_INPUT", "MCP server name is required", false));
        }
        if server.id.trim().is_empty() {
            server.id = sanitize_id(&server.name);
        } else {
            server.id = sanitize_id(&server.id);
        }
        {
            let mut guard = self.state.lock();
            if let Some(existing) = guard.servers.iter_mut().find(|s| s.id == server.id) {
                if server.tools.is_empty() && !existing.tools.is_empty() {
                    server.tools = existing.tools.clone();
                }
                *existing = server;
            } else {
                guard.servers.push(server);
            }
            self.persist_locked(&guard)?;
        }
        Ok(self.snapshot())
    }

    pub fn toggle_server(&self, id: &str, enabled: bool) -> ZeorResult<McpRegistrySnapshot> {
        {
            let mut guard = self.state.lock();
            let srv = guard
                .servers
                .iter_mut()
                .find(|s| s.id == id)
                .ok_or_else(|| ZeorError::new("NOT_FOUND", format!("MCP server '{id}' not found"), false))?;
            srv.enabled = enabled;
            self.persist_locked(&guard)?;
        }
        Ok(self.snapshot())
    }

    pub fn delete_server(&self, id: &str) -> ZeorResult<McpRegistrySnapshot> {
        {
            let mut guard = self.state.lock();
            guard.servers.retain(|s| s.id != id);
            self.persist_locked(&guard)?;
        }
        Ok(self.snapshot())
    }

    pub fn save_plugin(&self, mut plugin: AgentPluginRecord) -> ZeorResult<McpRegistrySnapshot> {
        if plugin.name.trim().is_empty() || plugin.instructions.trim().is_empty() {
            return Err(ZeorError::new(
                "INVALID_INPUT",
                "Plugin name and instructions are required",
                false,
            ));
        }
        if plugin.id.trim().is_empty() {
            plugin.id = sanitize_id(&plugin.name);
        } else {
            plugin.id = sanitize_id(&plugin.id);
        }
        {
            let mut guard = self.state.lock();
            if let Some(existing) = guard.plugins.iter_mut().find(|p| p.id == plugin.id) {
                *existing = plugin;
            } else {
                guard.plugins.push(plugin);
            }
            self.persist_locked(&guard)?;
        }
        Ok(self.snapshot())
    }

    pub fn toggle_plugin(&self, id: &str, enabled: bool) -> ZeorResult<McpRegistrySnapshot> {
        {
            let mut guard = self.state.lock();
            let p = guard
                .plugins
                .iter_mut()
                .find(|p| p.id == id)
                .ok_or_else(|| ZeorError::new("NOT_FOUND", format!("Plugin '{id}' not found"), false))?;
            p.enabled = enabled;
            self.persist_locked(&guard)?;
        }
        Ok(self.snapshot())
    }

    pub fn delete_plugin(&self, id: &str) -> ZeorResult<McpRegistrySnapshot> {
        {
            let mut guard = self.state.lock();
            guard.plugins.retain(|p| p.id != id);
            self.persist_locked(&guard)?;
        }
        Ok(self.snapshot())
    }

    pub async fn connect_and_list_tools(&self, id: &str) -> ZeorResult<McpRegistrySnapshot> {
        let server = {
            let guard = self.state.lock();
            guard
                .servers
                .iter()
                .find(|s| s.id == id)
                .cloned()
                .ok_or_else(|| ZeorError::new("NOT_FOUND", format!("MCP server '{id}' not found"), false))?
        };

        let discovery = match server.transport {
            McpTransport::Stdio => discover_stdio_tools(&server).await,
            McpTransport::Http => discover_http_tools(&self.http, &server).await,
        };

        {
            let mut guard = self.state.lock();
            if let Some(entry) = guard.servers.iter_mut().find(|s| s.id == id) {
                match &discovery {
                    Ok(tools) => {
                        entry.tools = tools.clone();
                        entry.last_error = None;
                    }
                    Err(err) => {
                        entry.last_error = Some(err.message.clone());
                    }
                }
            }
            let _ = self.persist_locked(&guard);
        }

        discovery?;
        Ok(self.snapshot())
    }

    pub fn active_tool_definitions(&self) -> Vec<ToolDefinition> {
        let guard = self.state.lock();
        let mut defs = Vec::new();
        for srv in &guard.servers {
            if !srv.enabled {
                continue;
            }
            for t in &srv.tools {
                let prefixed = format!("mcp__{}__{}", srv.id, sanitize_tool_part(&t.name));
                defs.push(ToolDefinition {
                    name: prefixed,
                    description: format!("[MCP: {}] {}", srv.name, t.description),
                    parameters: t.input_schema.clone(),
                });
            }
        }
        defs
    }

    pub fn active_tool_names(&self) -> Vec<String> {
        self.active_tool_definitions()
            .into_iter()
            .map(|d| d.name)
            .collect()
    }

    pub fn format_active_plugins_block(&self) -> String {
        let guard = self.state.lock();
        let enabled: Vec<&AgentPluginRecord> = guard.plugins.iter().filter(|p| p.enabled).collect();
        if enabled.is_empty() {
            return String::new();
        }
        let mut out = String::from("Active Agent Plugins & Workspace Rules:\n");
        for p in enabled {
            out.push_str(&format!("- [{}]: {}\n", p.name, p.instructions.trim()));
        }
        out
    }

    pub async fn call_prefixed_tool(&self, prefixed_name: &str, args: &Value) -> ZeorResult<String> {
        let rest = prefixed_name.strip_prefix("mcp__").ok_or_else(|| {
            ZeorError::new("INVALID_TOOL", "Expected mcp__<server>__<tool> format", false)
        })?;
        let (server_id, tool_slug) = rest.split_once("__").ok_or_else(|| {
            ZeorError::new("INVALID_TOOL", "Malformed MCP tool name", false)
        })?;

        let server = {
            let guard = self.state.lock();
            guard
                .servers
                .iter()
                .find(|s| s.id == server_id && s.enabled)
                .cloned()
                .ok_or_else(|| {
                    ZeorError::new(
                        "MCP_UNAVAILABLE",
                        format!("MCP server '{server_id}' is disabled or missing"),
                        false,
                    )
                })?
        };

        let real_tool_name = server
            .tools
            .iter()
            .find(|t| sanitize_tool_part(&t.name) == tool_slug || t.name == tool_slug)
            .map(|t| t.name.clone())
            .unwrap_or_else(|| tool_slug.to_string());

        match server.transport {
            McpTransport::Stdio => call_stdio_tool(&server, &real_tool_name, args).await,
            McpTransport::Http => call_http_tool(&self.http, &server, &real_tool_name, args).await,
        }
    }
}

fn sanitize_id(raw: &str) -> String {
    let s: String = raw
        .trim()
        .to_ascii_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    let trimmed = s.trim_matches('_');
    if trimmed.is_empty() {
        "custom_ext".to_string()
    } else {
        trimmed.to_string()
    }
}

fn sanitize_tool_part(raw: &str) -> String {
    raw.trim()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' })
        .collect()
}

async fn discover_stdio_tools(server: &McpServerRecord) -> ZeorResult<Vec<McpToolInfo>> {
    let val = run_stdio_mcp_exchange(
        server,
        vec![
            json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "initialize",
                "params": {
                    "protocolVersion": "2024-11-05",
                    "capabilities": {},
                    "clientInfo": { "name": "zeor-ide", "version": "0.1.0" }
                }
            }),
            json!({
                "jsonrpc": "2.0",
                "method": "notifications/initialized"
            }),
            json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/list",
                "params": {}
            }),
        ],
        2,
    )
    .await?;

    parse_tools_list_result(&val)
}

async fn call_stdio_tool(
    server: &McpServerRecord,
    tool_name: &str,
    args: &Value,
) -> ZeorResult<String> {
    let val = run_stdio_mcp_exchange(
        server,
        vec![
            json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "initialize",
                "params": {
                    "protocolVersion": "2024-11-05",
                    "capabilities": {},
                    "clientInfo": { "name": "zeor-ide", "version": "0.1.0" }
                }
            }),
            json!({
                "jsonrpc": "2.0",
                "method": "notifications/initialized"
            }),
            json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/call",
                "params": {
                    "name": tool_name,
                    "arguments": args
                }
            }),
        ],
        2,
    )
    .await?;

    format_tool_call_result(&val)
}

fn augmented_tool_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Ok(path_var) = std::env::var("PATH") {
        dirs.extend(std::env::split_paths(&path_var));
    }
    #[cfg(windows)]
    {
        dirs.push(PathBuf::from(r"C:\Program Files\nodejs"));
        dirs.push(PathBuf::from(r"C:\Program Files (x86)\nodejs"));
        if let Ok(appdata) = std::env::var("APPDATA") {
            dirs.push(PathBuf::from(&appdata).join("npm"));
        }
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            let local_p = PathBuf::from(&local);
            dirs.push(local_p.join("Microsoft").join("WinGet").join("Links"));
            dirs.push(local_p.join("ZeorIde").join("scrapling-venv").join("Scripts"));
            let winget_pkgs = local_p.join("Microsoft").join("WinGet").join("Packages");
            if let Ok(rd) = fs::read_dir(&winget_pkgs) {
                for entry in rd.flatten() {
                    let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
                    if name.starts_with("astral-sh.uv") {
                        dirs.push(entry.path());
                    }
                }
            }
        }
        if let Ok(profile) = std::env::var("USERPROFILE") {
            dirs.push(PathBuf::from(&profile).join(".cargo").join("bin"));
        }
    }
    #[cfg(not(windows))]
    {
        if let Ok(home) = std::env::var("HOME") {
            dirs.push(PathBuf::from(&home).join(".local").join("bin"));
            dirs.push(PathBuf::from(&home).join(".cargo").join("bin"));
            dirs.push(PathBuf::from(&home).join(".nvm").join("versions"));
        }
        dirs.push(PathBuf::from("/usr/local/bin"));
        dirs.push(PathBuf::from("/opt/homebrew/bin"));
    }
    dirs
}

pub fn resolve_stdio_executable(raw_cmd: &str) -> PathBuf {
    let trimmed = raw_cmd.trim();
    let direct = PathBuf::from(trimmed);
    if direct.is_absolute() || trimmed.contains(['/', '\\']) {
        return direct;
    }

    let search_dirs = augmented_tool_dirs();
    #[cfg(windows)]
    let candidates: Vec<String> = {
        let lower = trimmed.to_ascii_lowercase();
        if lower.ends_with(".exe") || lower.ends_with(".cmd") || lower.ends_with(".bat") {
            vec![trimmed.to_string()]
        } else {
            vec![
                format!("{trimmed}.exe"),
                format!("{trimmed}.cmd"),
                format!("{trimmed}.bat"),
                trimmed.to_string(),
            ]
        }
    };
    #[cfg(not(windows))]
    let candidates: Vec<String> = vec![trimmed.to_string()];

    for dir in search_dirs {
        for cand in &candidates {
            let full = dir.join(cand);
            if full.is_file() {
                return full;
            }
        }
    }
    direct
}

#[cfg(windows)]
fn quote_cmd_token(tok: &str) -> String {
    if tok.is_empty()
        || tok.chars().any(|c| {
            matches!(
                c,
                ' ' | '\t' | '&' | '|' | '<' | '>' | '^' | '(' | ')' | '%' | '!' | '"'
            )
        })
    {
        format!("\"{}\"", tok.replace('"', "\\\""))
    } else {
        tok.to_string()
    }
}

#[cfg(windows)]
pub fn format_cmd_exe_inner(resolved: &Path, args: &[String]) -> String {
    let mut parts = Vec::with_capacity(args.len() + 1);
    parts.push(quote_cmd_token(&resolved.to_string_lossy()));
    for a in args {
        parts.push(quote_cmd_token(a));
    }
    format!("\"{}\"", parts.join(" "))
}

async fn run_stdio_mcp_exchange(
    server: &McpServerRecord,
    messages: Vec<Value>,
    target_id: u64,
) -> ZeorResult<Value> {
    let cmd_str = server.command.trim();
    if cmd_str.is_empty() {
        return Err(ZeorError::new("MCP_CONFIG_ERROR", "MCP command is empty", false));
    }

    let resolved = resolve_stdio_executable(cmd_str);
    let path_joined = std::env::join_paths(augmented_tool_dirs())
        .unwrap_or_default();

    #[cfg(windows)]
    let mut cmd = {
        use std::os::windows::process::CommandExt;
        let lower = resolved.to_string_lossy().to_ascii_lowercase();
        if lower.ends_with(".cmd") || lower.ends_with(".bat") {
            let comspec = std::env::var("ComSpec")
                .unwrap_or_else(|_| r"C:\Windows\System32\cmd.exe".to_string());
            let mut c = Command::new(comspec);
            // cmd.exe /S strips the outermost quotes, keeping inner quotes around
            // paths with spaces like "C:\Program Files\nodejs\npx.cmd" intact.
            c.arg("/D").arg("/S").arg("/C");
            c.as_std_mut().raw_arg(format_cmd_exe_inner(&resolved, &server.args));
            c
        } else {
            let mut c = Command::new(&resolved);
            c.args(&server.args);
            c
        }
    };
    #[cfg(not(windows))]
    let mut cmd = {
        let mut c = Command::new(&resolved);
        c.args(&server.args);
        c
    };

    cmd.env("PATH", path_joined)
        .env("npm_config_yes", "true")
        .env("PYTHONUNBUFFERED", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    for (k, v) in &server.env {
        if !k.trim().is_empty() && !v.trim().is_empty() {
            cmd.env(k, v);
        }
    }

    #[cfg(windows)]
    {
        cmd.creation_flags(0x0800_0000);
    }

    let mut child = cmd.spawn().map_err(|e| {
        ZeorError::new(
            "MCP_SPAWN_ERROR",
            format!("Failed launching MCP command '{}' ({}): {e}", server.command, resolved.display()),
            false,
        )
    })?;

    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| ZeorError::new("MCP_IO_ERROR", "Failed opening MCP stdin", false))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| ZeorError::new("MCP_IO_ERROR", "Failed opening MCP stdout", false))?;
    let stderr = child.stderr.take();

    for msg in messages {
        let mut line = serde_json::to_string(&msg).unwrap_or_default();
        line.push('\n');
        let _ = stdin.write_all(line.as_bytes()).await;
    }
    let _ = stdin.flush().await;

    let stderr_handle = tokio::spawn(async move {
        let mut buf = String::new();
        if let Some(err_stream) = stderr {
            let mut lines = BufReader::new(err_stream).lines();
            while let Ok(Some(l)) = lines.next_line().await {
                if buf.len() < 2400 {
                    buf.push_str(&l);
                    buf.push('\n');
                }
            }
        }
        buf
    });

    let read_fut = async {
        let mut reader = BufReader::new(stdout).lines();
        while let Ok(Some(line)) = reader.next_line().await {
            let trimmed = line.trim();
            if !trimmed.starts_with('{') {
                continue;
            }
            if let Ok(val) = serde_json::from_str::<Value>(trimmed) {
                if val.get("id").and_then(|v| v.as_u64()) == Some(target_id) {
                    return Ok(val);
                }
            }
        }
        Err(ZeorError::new(
            "MCP_NO_RESPONSE",
            format!("MCP server '{}' closed without answering request", server.name),
            true,
        ))
    };

    let result = tokio::time::timeout(Duration::from_secs(25), read_fut).await;
    let _ = child.kill().await;
    let stderr_text = stderr_handle.await.unwrap_or_default();
    let stderr_summary = summarize_mcp_stderr(&stderr_text);

    match result {
        Ok(Ok(val)) => Ok(val),
        Ok(Err(mut err)) => {
            if !stderr_summary.is_empty() {
                err.message = format!("{}: {}", err.message, stderr_summary);
            }
            Err(err)
        }
        Err(_) => {
            let detail = if stderr_summary.is_empty() {
                String::new()
            } else {
                format!(" ({})", stderr_summary)
            };
            Err(ZeorError::new(
                "MCP_TIMEOUT",
                format!("Timed out waiting for MCP server '{}'{}", server.name, detail),
                true,
            ))
        }
    }
}

pub fn summarize_mcp_stderr(raw: &str) -> String {
    let lines: Vec<&str> = raw
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    if lines.is_empty() {
        return String::new();
    }
    if lines.iter().any(|l| l.starts_with("Traceback (")) {
        if let Some(exc) = lines.iter().rev().find(|l| {
            l.contains("Error:")
                || l.contains("Exception:")
                || l.starts_with("ModuleNotFoundError")
                || l.starts_with("ImportError")
        }) {
            return (*exc).chars().take(260).collect();
        }
    }
    if let Some(err_line) = lines.iter().rev().find(|l| {
        l.starts_with("Error:")
            || l.starts_with("npm error")
            || l.starts_with("npm ERR!")
            || l.contains("is not recognized")
    }) {
        return (*err_line).chars().take(260).collect();
    }
    lines.join(" | ").chars().take(260).collect()
}

fn parse_mcp_http_payload(raw_text: &str) -> ZeorResult<Value> {
    let trimmed = raw_text.trim();
    if trimmed.starts_with('{') || trimmed.starts_with('[') {
        return serde_json::from_str::<Value>(trimmed).map_err(|e| {
            ZeorError::new("MCP_PARSE_ERROR", format!("Invalid MCP JSON: {e}"), false)
        });
    }
    // Parse SSE (`data: {...}`) responses used by Streamable-HTTP MCP servers
    for line in trimmed.lines().rev() {
        let l = line.trim();
        if let Some(json_part) = l.strip_prefix("data:") {
            let candidate = json_part.trim();
            if candidate.starts_with('{') {
                if let Ok(val) = serde_json::from_str::<Value>(candidate) {
                    return Ok(val);
                }
            }
        }
    }
    Err(ZeorError::new(
        "MCP_PARSE_ERROR",
        format!(
            "Unrecognized MCP HTTP response: {}",
            trimmed.chars().take(180).collect::<String>()
        ),
        false,
    ))
}

async fn send_http_rpc(
    client: &Client,
    url: &str,
    payload: &Value,
    session_id: Option<&str>,
) -> ZeorResult<(reqwest::StatusCode, Option<String>, String)> {
    let mut req = client
        .post(url)
        .header("Accept", "application/json, text/event-stream")
        .header("Content-Type", "application/json")
        .json(payload);
    if let Some(sid) = session_id {
        req = req.header("Mcp-Session-Id", sid);
    }
    let resp = req
        .send()
        .await
        .map_err(|e| ZeorError::new("MCP_HTTP_ERROR", format!("MCP HTTP error: {e}"), true))?;
    let status = resp.status();
    let new_sid = resp
        .headers()
        .get("mcp-session-id")
        .and_then(|v| v.to_str().ok())
        .map(ToString::to_string);
    let body = resp
        .text()
        .await
        .map_err(|e| ZeorError::new("MCP_HTTP_ERROR", format!("MCP HTTP read error: {e}"), true))?;
    Ok((status, new_sid, body))
}

async fn post_http_mcp(
    client: &Client,
    server: &McpServerRecord,
    payload: Value,
) -> ZeorResult<Value> {
    let url = server.url.trim();
    if url.is_empty() {
        return Err(ZeorError::new("MCP_CONFIG_ERROR", "MCP HTTP URL is empty", false));
    }

    let (status, _, body) = send_http_rpc(client, url, &payload, None).await?;
    if status.is_success() {
        return parse_mcp_http_payload(&body);
    }

    // Streamable-HTTP servers that require initialize + Mcp-Session-Id
    if status.as_u16() == 400 || status.as_u16() == 404 {
        let init_payload = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": { "name": "zeor-ide", "version": "0.1.0" }
            }
        });
        let (init_status, sid, _) = send_http_rpc(client, url, &init_payload, None).await?;
        if init_status.is_success() {
            let notif = json!({
                "jsonrpc": "2.0",
                "method": "notifications/initialized"
            });
            let _ = send_http_rpc(client, url, &notif, sid.as_deref()).await;
            let (retry_status, _, retry_body) =
                send_http_rpc(client, url, &payload, sid.as_deref()).await?;
            if retry_status.is_success() {
                return parse_mcp_http_payload(&retry_body);
            }
            return Err(ZeorError::new(
                "MCP_HTTP_ERROR",
                format!(
                    "MCP HTTP {} error: {}",
                    retry_status.as_u16(),
                    retry_body.chars().take(200).collect::<String>()
                ),
                retry_status.as_u16() >= 500,
            ));
        }
    }

    Err(ZeorError::new(
        "MCP_HTTP_ERROR",
        format!(
            "MCP HTTP {} error: {}",
            status.as_u16(),
            body.chars().take(200).collect::<String>()
        ),
        status.as_u16() >= 500,
    ))
}

async fn discover_http_tools(client: &Client, server: &McpServerRecord) -> ZeorResult<Vec<McpToolInfo>> {
    let val = post_http_mcp(
        client,
        server,
        json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/list",
            "params": {}
        }),
    )
    .await?;
    parse_tools_list_result(&val)
}

async fn call_http_tool(
    client: &Client,
    server: &McpServerRecord,
    tool_name: &str,
    args: &Value,
) -> ZeorResult<String> {
    let val = post_http_mcp(
        client,
        server,
        json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {
                "name": tool_name,
                "arguments": args
            }
        }),
    )
    .await?;
    format_tool_call_result(&val)
}

fn parse_tools_list_result(val: &Value) -> ZeorResult<Vec<McpToolInfo>> {
    if let Some(err) = val.get("error") {
        let msg = err.get("message").and_then(|m| m.as_str()).unwrap_or("MCP returned error");
        return Err(ZeorError::new("MCP_RPC_ERROR", msg, false));
    }
    let arr = val
        .get("result")
        .and_then(|r| r.get("tools"))
        .and_then(|t| t.as_array())
        .cloned()
        .unwrap_or_default();

    Ok(arr
        .into_iter()
        .filter_map(|item| {
            let name = item.get("name")?.as_str()?.to_string();
            let description = item
                .get("description")
                .and_then(|d| d.as_str())
                .unwrap_or("MCP tool")
                .to_string();
            let input_schema = item
                .get("inputSchema")
                .cloned()
                .unwrap_or_else(default_schema);
            Some(McpToolInfo {
                name,
                description,
                input_schema,
            })
        })
        .collect())
}

fn format_tool_call_result(val: &Value) -> ZeorResult<String> {
    if let Some(err) = val.get("error") {
        let msg = err.get("message").and_then(|m| m.as_str()).unwrap_or("MCP tool failed");
        return Err(ZeorError::new("MCP_TOOL_ERROR", msg, false));
    }
    let result = val.get("result").cloned().unwrap_or(Value::Null);
    if let Some(arr) = result.get("content").and_then(|c| c.as_array()) {
        let parts: Vec<String> = arr
            .iter()
            .filter_map(|c| c.get("text").and_then(|t| t.as_str()).map(ToString::to_string))
            .collect();
        if !parts.is_empty() {
            return Ok(parts.join("\n"));
        }
    }
    Ok(serde_json::to_string_pretty(&result).unwrap_or_default())
}

async fn fetch_official_mcp_registry(
    client: &Client,
    query: Option<&str>,
) -> ZeorResult<Vec<StoreCatalogItem>> {
    let mut url =
        "https://registry.modelcontextprotocol.io/v0.1/servers?version=latest&limit=24".to_string();
    if let Some(q) = query {
        if !q.trim().is_empty() {
            url.push_str("&search=");
            url.push_str(&crate::web_research::url_encode(q.trim()));
        }
    }
    let resp = client
        .get(&url)
        .header("Accept", "application/json")
        .header("User-Agent", "Zeor-IDE/0.1")
        .send()
        .await
        .map_err(|e| {
            ZeorError::new(
                "REGISTRY_FETCH_ERROR",
                format!("Official MCP registry failed: {e}"),
                true,
            )
        })?;
    if !resp.status().is_success() {
        return Err(ZeorError::new(
            "REGISTRY_HTTP_ERROR",
            format!("Official MCP registry returned HTTP {}", resp.status().as_u16()),
            resp.status().as_u16() >= 500,
        ));
    }
    let val: Value = resp
        .json()
        .await
        .map_err(|e| ZeorError::new("PARSE_ERROR", format!("Invalid MCP registry JSON: {e}"), false))?;
    Ok(parse_official_registry_servers(&val))
}

pub fn parse_official_registry_servers(val: &Value) -> Vec<StoreCatalogItem> {
    let arr = val
        .get("servers")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();

    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();

    for entry in arr {
        let is_latest = entry
            .get("_meta")
            .and_then(|m| m.get("io.modelcontextprotocol.registry/official"))
            .and_then(|o| o.get("isLatest"))
            .and_then(|b| b.as_bool())
            .unwrap_or(true);
        if !is_latest {
            continue;
        }
        let Some(srv) = entry.get("server") else {
            continue;
        };
        let Some(full_name) = srv.get("name").and_then(|n| n.as_str()) else {
            continue;
        };
        let id = sanitize_id(&format!("mcp_reg_{full_name}"));
        if !seen.insert(id.clone()) {
            continue;
        }

        let display = srv
            .get("title")
            .and_then(|t| t.as_str())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| full_name.rsplit('/').next().unwrap_or(full_name))
            .trim()
            .to_string();
        let desc = srv
            .get("description")
            .and_then(|d| d.as_str())
            .unwrap_or("Official MCP Registry server")
            .trim()
            .chars()
            .take(180)
            .collect::<String>();
        let author = full_name
            .split('/')
            .next()
            .unwrap_or("MCP Registry")
            .rsplit('.')
            .next()
            .unwrap_or("MCP Registry")
            .to_string();
        let repo_url = srv
            .get("repository")
            .and_then(|r| r.get("url"))
            .and_then(|u| u.as_str())
            .unwrap_or("")
            .trim()
            .to_string();

        // Prefer local npm / pypi stdio package when available; otherwise streamable-http/sse remote
        let mut transport = McpTransport::Stdio;
        let mut command = String::new();
        let mut args: Vec<String> = Vec::new();
        let mut url = String::new();
        let mut env_keys: Vec<String> = Vec::new();
        let mut category = "MCP Registry".to_string();

        if let Some(pkgs) = srv.get("packages").and_then(|p| p.as_array()) {
            if let Some(pkg) = pkgs.iter().find(|p| {
                matches!(
                    p.get("registryType").and_then(|r| r.as_str()),
                    Some("npm" | "pypi")
                )
            }) {
                let rtype = pkg.get("registryType").and_then(|r| r.as_str()).unwrap_or("npm");
                if let Some(ident) = pkg.get("identifier").and_then(|i| i.as_str()) {
                    if rtype == "pypi" {
                        command = "uvx".to_string();
                        args = vec![ident.to_string()];
                        category = "PyPI MCP".to_string();
                    } else {
                        command = "npx".to_string();
                        args = vec!["-y".to_string(), ident.to_string()];
                        category = "npm MCP".to_string();
                    }
                    if let Some(envs) = pkg.get("environmentVariables").and_then(|e| e.as_array()) {
                        for e in envs {
                            if let Some(k) = e.get("name").and_then(|n| n.as_str()) {
                                if !k.trim().is_empty() {
                                    env_keys.push(k.trim().to_string());
                                }
                            }
                        }
                    }
                }
            }
        }

        if command.is_empty() {
            if let Some(remotes) = srv.get("remotes").and_then(|r| r.as_array()) {
                if let Some(rem) = remotes.iter().find(|r| {
                    matches!(
                        r.get("type").and_then(|t| t.as_str()),
                        Some("streamable-http" | "sse" | "http")
                    )
                }) {
                    if let Some(u) = rem.get("url").and_then(|u| u.as_str()) {
                        transport = McpTransport::Http;
                        url = u.trim().to_string();
                        category = "Remote MCP".to_string();
                    }
                }
            }
        }

        if command.is_empty() && url.is_empty() {
            continue;
        }

        out.push(StoreCatalogItem {
            id,
            kind: "mcp".to_string(),
            name: display,
            category,
            description: desc,
            author,
            transport,
            command,
            args,
            env_keys,
            url,
            instructions: String::new(),
            installed: false,
            stars: 0,
            repo_url,
            default_branch: "main".to_string(),
        });
    }
    out
}

async fn fetch_anthropic_skills_catalog(
    client: &Client,
    query: Option<&str>,
) -> ZeorResult<Vec<StoreCatalogItem>> {
    let url = "https://api.github.com/repos/anthropics/skills/contents/skills";
    let resp = client
        .get(url)
        .header("Accept", "application/vnd.github+json")
        .header("User-Agent", "Zeor-IDE/0.1")
        .send()
        .await
        .map_err(|e| {
            ZeorError::new("SKILLS_FETCH_ERROR", format!("Skills registry failed: {e}"), true)
        })?;
    if !resp.status().is_success() {
        return Err(ZeorError::new(
            "SKILLS_HTTP_ERROR",
            format!("Skills registry returned HTTP {}", resp.status().as_u16()),
            resp.status().as_u16() >= 500,
        ));
    }
    let val: Value = resp
        .json()
        .await
        .map_err(|e| ZeorError::new("PARSE_ERROR", format!("Invalid skills directory JSON: {e}"), false))?;
    Ok(parse_github_skills_dir(&val, query))
}

pub fn parse_github_skills_dir(val: &Value, query: Option<&str>) -> Vec<StoreCatalogItem> {
    let arr = val.as_array().cloned().unwrap_or_default();
    let q_low = query.unwrap_or("").trim().to_ascii_lowercase();
    let mut out = Vec::new();
    for entry in arr {
        if entry.get("type").and_then(|t| t.as_str()) != Some("dir") {
            continue;
        }
        let Some(slug) = entry.get("name").and_then(|n| n.as_str()) else {
            continue;
        };
        let title = slug
            .split(['-', '_'])
            .filter(|p| !p.is_empty())
            .map(|w| {
                let mut ch = w.chars();
                match ch.next() {
                    Some(first) => first.to_uppercase().collect::<String>() + ch.as_str(),
                    None => String::new(),
                }
            })
            .collect::<Vec<_>>()
            .join(" ");
        if !q_low.is_empty()
            && !slug.to_ascii_lowercase().contains(&q_low)
            && !title.to_ascii_lowercase().contains(&q_low)
        {
            continue;
        }
        let repo_url = format!("https://github.com/anthropics/skills/tree/main/skills/{slug}");
        out.push(StoreCatalogItem {
            id: sanitize_id(&format!("skill_anthropic_{slug}")),
            kind: "plugin".to_string(),
            name: title.clone(),
            category: "Open Skills".to_string(),
            description: format!("Modular agent workflow package ({slug}) from anthropics/skills repository."),
            author: "Anthropic".to_string(),
            transport: McpTransport::Stdio,
            command: String::new(),
            args: vec![],
            env_keys: vec![],
            url: String::new(),
            instructions: format!("Follow the {title} workflow ({repo_url}). Install hydrates full SKILL.md rules."),
            installed: false,
            stars: 0,
            repo_url,
            default_branch: "main".to_string(),
        });
        if out.len() >= 20 {
            break;
        }
    }
    out
}

async fn search_github_repos(
    client: &Client,
    query: &str,
    default_kind: &str,
    per_page: usize,
) -> ZeorResult<Vec<StoreCatalogItem>> {
    let encoded = crate::web_research::url_encode(query);
    let url = format!(
        "https://api.github.com/search/repositories?q={encoded}&sort=stars&order=desc&per_page={per_page}"
    );
    let resp = client
        .get(&url)
        .header("Accept", "application/vnd.github+json")
        .header("User-Agent", "Zeor-IDE/0.1")
        .send()
        .await
        .map_err(|e| ZeorError::new("GITHUB_FETCH_ERROR", format!("GitHub search failed: {e}"), true))?;

    if !resp.status().is_success() {
        return Err(ZeorError::new(
            "GITHUB_HTTP_ERROR",
            format!("GitHub API returned HTTP {}", resp.status().as_u16()),
            resp.status().as_u16() >= 500,
        ));
    }

    let val: Value = resp
        .json()
        .await
        .map_err(|e| ZeorError::new("PARSE_ERROR", format!("Invalid GitHub JSON: {e}"), false))?;
    Ok(parse_github_search_items(&val, default_kind))
}

pub fn parse_github_search_items(val: &Value, default_kind: &str) -> Vec<StoreCatalogItem> {
    let arr = val
        .get("items")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();

    arr.into_iter()
        .filter_map(|item| {
            let full_name = item.get("full_name")?.as_str()?.trim().to_string();
            let repo_name = item.get("name")?.as_str()?.trim().to_string();
            let owner = item
                .get("owner")
                .and_then(|o| o.get("login"))
                .and_then(|l| l.as_str())
                .unwrap_or("github")
                .to_string();
            let desc = item
                .get("description")
                .and_then(|d| d.as_str())
                .unwrap_or("Trending GitHub repository")
                .trim()
                .to_string();
            let stars = item
                .get("stargazers_count")
                .and_then(|s| s.as_u64())
                .unwrap_or(0);
            let repo_url = item
                .get("html_url")
                .and_then(|u| u.as_str())
                .unwrap_or("")
                .to_string();
            let branch = item
                .get("default_branch")
                .and_then(|b| b.as_str())
                .unwrap_or("main")
                .to_string();
            let lang = item
                .get("language")
                .and_then(|l| l.as_str())
                .unwrap_or("Tool")
                .to_string();

            let is_mcp = default_kind == "mcp";

            let (kind, command, args) = if is_mcp {
                if lang.eq_ignore_ascii_case("Python") {
                    (
                        "mcp".to_string(),
                        "uvx".to_string(),
                        vec![repo_name.to_ascii_lowercase()],
                    )
                } else {
                    let npm_guess = if repo_name.starts_with('@') {
                        repo_name.clone()
                    } else {
                        repo_name.to_ascii_lowercase()
                    };
                    (
                        "mcp".to_string(),
                        "npx".to_string(),
                        vec!["-y".to_string(), npm_guess],
                    )
                }
            } else {
                ("plugin".to_string(), String::new(), vec![])
            };

            Some(StoreCatalogItem {
                id: sanitize_id(&full_name),
                kind,
                name: repo_name,
                category: lang,
                description: desc.chars().take(180).collect(),
                author: owner,
                transport: McpTransport::Stdio,
                command,
                args,
                env_keys: vec![],
                url: String::new(),
                instructions: if is_mcp {
                    String::new()
                } else {
                    format!("Apply patterns and workflows from {full_name} ({repo_url}): {desc}")
                },
                installed: false,
                stars,
                repo_url,
                default_branch: branch,
            })
        })
        .collect()
}

async fn hydrate_github_catalog_item(client: &Client, item: &mut StoreCatalogItem) {
    let Some(path_part) = item.repo_url.strip_prefix("https://github.com/") else {
        return;
    };
    let branch = if item.default_branch.trim().is_empty() {
        "main"
    } else {
        item.default_branch.trim()
    };

    // Handle subdirectory URLs such as `owner/repo/tree/main/skills/mcp-builder`
    let (repo_slug, raw_prefix) = if let Some((repo_part, rest)) = path_part.split_once("/tree/") {
        if let Some((tree_branch, sub)) = rest.split_once('/') {
            (
                repo_part,
                format!("https://raw.githubusercontent.com/{repo_part}/{tree_branch}/{sub}"),
            )
        } else {
            (
                repo_part,
                format!("https://raw.githubusercontent.com/{repo_part}/{rest}"),
            )
        }
    } else {
        (
            path_part,
            format!("https://raw.githubusercontent.com/{path_part}/{branch}"),
        )
    };

    if item.kind == "mcp" {
        let pkg_url = format!("{raw_prefix}/package.json");
        if let Ok(resp) = client.get(&pkg_url).send().await {
            if resp.status().is_success() {
                if let Ok(pkg) = resp.json::<Value>().await {
                    if let Some(pkg_name) = pkg.get("name").and_then(|v| v.as_str()) {
                        if !pkg_name.trim().is_empty() {
                            item.command = "npx".to_string();
                            item.args = vec!["-y".to_string(), pkg_name.trim().to_string()];
                            return;
                        }
                    }
                }
            }
        }
        let py_url = format!("{raw_prefix}/pyproject.toml");
        if let Ok(resp) = client.get(&py_url).send().await {
            if resp.status().is_success() {
                if let Ok(txt) = resp.text().await {
                    if let Some(uvx_args) = parse_pyproject_mcp_args(&txt) {
                        item.command = "uvx".to_string();
                        item.args = uvx_args;
                        return;
                    }
                }
            }
        }
        let _ = repo_slug;
    } else {
        for rel in ["SKILL.md", "README.md"] {
            let raw_url = format!("{raw_prefix}/{rel}");
            if let Ok(resp) = client.get(&raw_url).send().await {
                if resp.status().is_success() {
                    if let Ok(txt) = resp.text().await {
                        let distilled: String = txt
                            .lines()
                            .filter(|l| !l.trim().is_empty())
                            .take(36)
                            .collect::<Vec<_>>()
                            .join("\n")
                            .chars()
                            .take(2600)
                            .collect();
                        if !distilled.trim().is_empty() {
                            item.instructions = distilled;
                            return;
                        }
                    }
                }
            }
        }
    }
}

pub fn parse_pyproject_mcp_args(toml_txt: &str) -> Option<Vec<String>> {
    let mut section = String::new();
    let mut pkg_name = String::new();
    let mut mcp_script = String::new();
    let mut first_script = String::new();
    let mut has_mcp_extra = false;
    let mut has_ai_extra = false;

    for raw_line in toml_txt.lines() {
        let line = raw_line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            section = line.trim_matches(['[', ']']).trim().to_string();
            continue;
        }
        let Some((k_raw, v_raw)) = line.split_once('=') else {
            continue;
        };
        let key = k_raw.trim().trim_matches(['"', '\'']);
        let val = v_raw.trim().trim_matches(['"', '\'']);
        match section.as_str() {
            "project" if key == "name" && pkg_name.is_empty() => {
                pkg_name = val.to_string();
            }
            "project.optional-dependencies" => {
                if key == "mcp" {
                    has_mcp_extra = true;
                } else if key == "ai" {
                    has_ai_extra = true;
                }
            }
            "project.scripts" => {
                if first_script.is_empty() {
                    first_script = key.to_string();
                }
                if mcp_script.is_empty() && key.to_ascii_lowercase().contains("mcp") {
                    mcp_script = key.to_string();
                }
            }
            _ => {}
        }
    }

    if pkg_name.is_empty() {
        return None;
    }

    let chosen_extra = if has_mcp_extra {
        Some("mcp")
    } else if has_ai_extra {
        Some("ai")
    } else {
        None
    };
    let chosen_script = if !mcp_script.is_empty() {
        Some(mcp_script)
    } else if !first_script.is_empty() && first_script != pkg_name {
        Some(first_script)
    } else {
        None
    };

    match (chosen_extra, chosen_script) {
        (Some(extra), Some(script)) => {
            Some(vec!["--from".into(), format!("{pkg_name}[{extra}]"), script])
        }
        (Some(extra), None) => {
            Some(vec!["--from".into(), format!("{pkg_name}[{extra}]"), pkg_name])
        }
        (None, Some(script)) => Some(vec!["--from".into(), pkg_name, script]),
        (None, None) => Some(vec![pkg_name]),
    }
}

pub fn builtin_store_catalog() -> Vec<StoreCatalogItem> {
    vec![
        StoreCatalogItem {
            id: "context7".to_string(),
            kind: "mcp".to_string(),
            name: "Context7 Docs MCP".to_string(),
            category: "Documentation".to_string(),
            description: "Fetches live, version-accurate library and framework API documentation on demand.".to_string(),
            author: "Upstash".to_string(),
            transport: McpTransport::Stdio,
            command: "npx".to_string(),
            args: vec!["-y".to_string(), "@upstash/context7-mcp".to_string()],
            env_keys: vec![],
            url: String::new(),
            instructions: String::new(),
            installed: false,
            stars: 0,
            repo_url: "https://github.com/upstash/context7".to_string(),
            default_branch: "master".to_string(),
        },
        StoreCatalogItem {
            id: "github".to_string(),
            kind: "mcp".to_string(),
            name: "GitHub MCP Server".to_string(),
            category: "Source Control".to_string(),
            description: "Inspect repositories, issues, pull requests, and file history through GitHub API.".to_string(),
            author: "ModelContextProtocol".to_string(),
            transport: McpTransport::Stdio,
            command: "npx".to_string(),
            args: vec!["-y".to_string(), "@modelcontextprotocol/server-github".to_string()],
            env_keys: vec!["GITHUB_PERSONAL_ACCESS_TOKEN".to_string()],
            url: String::new(),
            instructions: String::new(),
            installed: false,
            stars: 0,
            repo_url: String::new(),
            default_branch: String::new(),
        },
        StoreCatalogItem {
            id: "playwright".to_string(),
            kind: "mcp".to_string(),
            name: "Playwright Browser MCP".to_string(),
            category: "Browser & QA".to_string(),
            description: "Drives a real browser to inspect DOM layout, capture console errors, and verify web apps.".to_string(),
            author: "Microsoft".to_string(),
            transport: McpTransport::Stdio,
            command: "npx".to_string(),
            args: vec!["-y".to_string(), "@playwright/mcp@latest".to_string()],
            env_keys: vec![],
            url: String::new(),
            instructions: String::new(),
            installed: false,
            stars: 0,
            repo_url: "https://github.com/microsoft/playwright-mcp".to_string(),
            default_branch: "main".to_string(),
        },
        StoreCatalogItem {
            id: "d4vinci_scrapling".to_string(),
            kind: "mcp".to_string(),
            name: "Scrapling Web MCP".to_string(),
            category: "Web Scraping".to_string(),
            description: "Anti-bot web fetcher and DOM/Markdown extractor MCP server via scrapling-mcp.".to_string(),
            author: "D4Vinci".to_string(),
            transport: McpTransport::Stdio,
            command: "uvx".to_string(),
            args: vec!["--from".to_string(), "scrapling[ai]".to_string(), "scrapling-mcp".to_string()],
            env_keys: vec![],
            url: String::new(),
            instructions: String::new(),
            installed: false,
            stars: 0,
            repo_url: "https://github.com/D4Vinci/Scrapling".to_string(),
            default_branch: "main".to_string(),
        },
        StoreCatalogItem {
            id: "memory_graph".to_string(),
            kind: "mcp".to_string(),
            name: "Memory Knowledge Graph".to_string(),
            category: "Memory".to_string(),
            description: "Structured entity-relation persistence MCP server for long-horizon architecture notes.".to_string(),
            author: "ModelContextProtocol".to_string(),
            transport: McpTransport::Stdio,
            command: "npx".to_string(),
            args: vec!["-y".to_string(), "@modelcontextprotocol/server-memory".to_string()],
            env_keys: vec![],
            url: String::new(),
            instructions: String::new(),
            installed: false,
            stars: 0,
            repo_url: String::new(),
            default_branch: String::new(),
        },
        StoreCatalogItem {
            id: "sequential_thinking".to_string(),
            kind: "mcp".to_string(),
            name: "Sequential Thinking MCP".to_string(),
            category: "Reasoning".to_string(),
            description: "Dynamic multi-step problem decomposition and branch verification server.".to_string(),
            author: "ModelContextProtocol".to_string(),
            transport: McpTransport::Stdio,
            command: "npx".to_string(),
            args: vec!["-y".to_string(), "@modelcontextprotocol/server-sequential-thinking".to_string()],
            env_keys: vec![],
            url: String::new(),
            instructions: String::new(),
            installed: false,
            stars: 0,
            repo_url: String::new(),
            default_branch: String::new(),
        },
        StoreCatalogItem {
            id: "gravitas".to_string(),
            kind: "plugin".to_string(),
            name: "Gravitas Reliability Runtime".to_string(),
            category: "Reliability".to_string(),
            description: "Enforces read-before-edit grounding, post-edit verification proof, no byte-identical retries, and honest evidence reporting.".to_string(),
            author: "udaysharmadev".to_string(),
            transport: McpTransport::Stdio,
            command: String::new(),
            args: vec![],
            env_keys: vec![],
            url: String::new(),
            instructions: "Gravitas 6 Invariants: (1) Read target, tests, and callers before mutating. (2) Stay in declared scope. (3) Run build/test validators after the final mutation before declaring done. (4) Never byte-identical retry a failed tool call without changing strategy. (5) Satisfy explicit acceptance criteria. (6) Report observed outputs only and state any unverified gaps.".to_string(),
            installed: false,
            stars: 0,
            repo_url: "https://github.com/udaysharmadev/Gravitas".to_string(),
            default_branch: "main".to_string(),
        },
        StoreCatalogItem {
            id: "plugin_security_guard".to_string(),
            kind: "plugin".to_string(),
            name: "Security & OWASP Auditor".to_string(),
            category: "Security".to_string(),
            description: "Enforces input validation, path confinement, secret hygiene, and safe SQL/HTML checks on every edit.".to_string(),
            author: "Zeor Registry".to_string(),
            transport: McpTransport::Stdio,
            command: String::new(),
            args: vec![],
            env_keys: vec![],
            url: String::new(),
            instructions: "Audit all untrusted inputs, avoid eval/innerHTML/SQL string concatenation, verify path confinement, and never hardcode secrets.".to_string(),
            installed: false,
            stars: 0,
            repo_url: String::new(),
            default_branch: String::new(),
        },
        StoreCatalogItem {
            id: "plugin_tdd_enforcer".to_string(),
            kind: "plugin".to_string(),
            name: "Test-First Builder".to_string(),
            category: "Testing".to_string(),
            description: "Guides the agent to add unit tests alongside every new feature or bug fix and run the suite before finishing.".to_string(),
            author: "Zeor Registry".to_string(),
            transport: McpTransport::Stdio,
            command: String::new(),
            args: vec![],
            env_keys: vec![],
            url: String::new(),
            instructions: "Write focused unit tests covering happy path and edge cases for every behavior change, run tests with run_command, and confirm all pass.".to_string(),
            installed: false,
            stars: 0,
            repo_url: String::new(),
            default_branch: String::new(),
        },
        StoreCatalogItem {
            id: "plugin_rust_architect".to_string(),
            kind: "plugin".to_string(),
            name: "Rust Systems Architect".to_string(),
            category: "Backend".to_string(),
            description: "Enforces explicit Result propagation, zero unwrap() in production code, and clean modular Rust boundaries.".to_string(),
            author: "Zeor Registry".to_string(),
            transport: McpTransport::Stdio,
            command: String::new(),
            args: vec![],
            env_keys: vec![],
            url: String::new(),
            instructions: "Prefer explicit ZeorResult error propagation over unwrap()/expect() in production Rust paths, keep functions cohesive, and avoid unnecessary allocations.".to_string(),
            installed: false,
            stars: 0,
            repo_url: String::new(),
            default_branch: String::new(),
        },
    ]
}
