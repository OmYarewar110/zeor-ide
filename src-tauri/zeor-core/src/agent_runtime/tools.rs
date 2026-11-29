use crate::ai_providers::adapters::ToolDefinition;
use crate::artifacts::{ArtifactKind, ArtifactManager, SaveArtifactInput};
use crate::error::{ZeorError, ZeorResult};
use crate::evolve::EvolveEngine;
use crate::memory::MemoryManager;
use crate::skills::SkillManager;
use crate::terminal_pty::TerminalManager;
use crate::vision::VisionManager;
use crate::web_research::{
    fetch_webpage_markdown, normalize_current_search_query, search_web_realtime_with_options,
};
use crate::workspace_fs::tree::resolve_confined_path;
use crate::workspace_fs::WorkspaceManager;
use chrono::{Datelike, Local};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use similar::TextDiff;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolExecutionOutput {
    pub output: String,
    pub changed_file: Option<String>,
    pub diff_preview: Option<String>,
}

pub fn agent_tool_definitions() -> Vec<ToolDefinition> {
    vec![
        ToolDefinition {
            name: "read_file".to_string(),
            description: "Read a UTF-8 project file.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": { "path": { "type": "string" } },
                "required": ["path"]
            }),
        },
        ToolDefinition {
            name: "write_file".to_string(),
            description: "Create or overwrite a project file on disk.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "content": { "type": "string" }
                },
                "required": ["path", "content"]
            }),
        },
        ToolDefinition {
            name: "edit_file".to_string(),
            description: "Replace exact target text in an existing file.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "target": { "type": "string" },
                    "replacement": { "type": "string" }
                },
                "required": ["path", "target", "replacement"]
            }),
        },
        ToolDefinition {
            name: "create_dir".to_string(),
            description: "Create a folder inside the project workspace.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": { "path": { "type": "string" } },
                "required": ["path"]
            }),
        },
        ToolDefinition {
            name: "rename_file".to_string(),
            description: "Rename or move a file or folder inside the project workspace.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "from": { "type": "string" },
                    "to": { "type": "string" }
                },
                "required": ["from", "to"]
            }),
        },
        ToolDefinition {
            name: "delete_file".to_string(),
            description: "Delete a file or directory inside the project workspace.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": { "path": { "type": "string" } },
                "required": ["path"]
            }),
        },
        ToolDefinition {
            name: "list_dir".to_string(),
            description: "List files and folders in a project directory.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": { "path": { "type": "string" } }
            }),
        },
        ToolDefinition {
            name: "search_code".to_string(),
            description: "Search text across project files.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": { "query": { "type": "string" } },
                "required": ["query"]
            }),
        },
        ToolDefinition {
            name: "run_command".to_string(),
            description: "Execute a PowerShell or shell command in the workspace root (or optional relative cwd).".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "command": { "type": "string" },
                    "shell": { "type": "string", "enum": ["powershell", "cmd"] },
                    "cwd": { "type": "string" }
                },
                "required": ["command"]
            }),
        },
        ToolDefinition {
            name: "web_search".to_string(),
            description: "Perform real-time multi-engine web search (Bing, DuckDuckGo, Wikipedia, SearXNG) with RRF ranking. Always grounds searches in the current date/year unless the user explicitly asks for an older historical year.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string" },
                    "max_results": { "type": "integer" },
                    "fetch_top_pages": { "type": "boolean" },
                    "time_range": { "type": "string", "enum": ["day", "week", "month", "year", "all"] }
                },
                "required": ["query"]
            }),
        },
        ToolDefinition {
            name: "fetch_webpage".to_string(),
            description: "Fetch a live web URL using Scrapling stealth & Markdown extraction (handles Cloudflare/JS pages) and return clean Markdown content and links.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "url": { "type": "string" },
                    "max_chars": { "type": "integer" }
                },
                "required": ["url"]
            }),
        },
        ToolDefinition {
            name: "save_artifact".to_string(),
            description: "Save a Markdown report, spec, HTML preview, SVG/image, or code note to the workspace Artifacts panel.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "title": { "type": "string" },
                    "filename": { "type": "string" },
                    "kind": { "type": "string", "enum": ["markdown", "image", "html", "code", "file"] },
                    "content": { "type": "string" }
                },
                "required": ["title", "filename", "content"]
            }),
        },
        ToolDefinition {
            name: "list_artifacts".to_string(),
            description: "List artifacts currently saved in the workspace Artifacts panel.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {}
            }),
        },
        ToolDefinition {
            name: "recall_memory".to_string(),
            description: "Query one of the separated vector stores on demand without flooding prompt context. Stores: 'skills' (installed + AI-evolved skills), 'tools' (custom forged scripts + tool latency/hints), 'harness' (learned user & workflow habits), 'workspace' (episodic session memories), or 'screenshots' (separated Old/New/Combined/User Screenshot Vision RAG).".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "store": { "type": "string", "enum": ["skills", "tools", "harness", "workspace", "screenshots"] },
                    "query": { "type": "string" },
                    "role_filter": { "type": "string", "enum": ["all", "new", "old", "combined", "user_ss"] },
                    "active_file": { "type": "string" },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 15 }
                },
                "required": ["store", "query"]
            }),
        },
        ToolDefinition {
            name: "manage_skills".to_string(),
            description: "Manage AI skills in the separated Skill Memory Vector and workspace `.agents/skills` folder: list, semantic search, create/update/evolve reusable workflow skills, toggle enabled state, or delete skills.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["list", "search", "create", "update", "evolve", "toggle", "delete"] },
                    "query": { "type": "string" },
                    "name": { "type": "string" },
                    "description": { "type": "string" },
                    "instructions": { "type": "string" },
                    "path_globs": { "type": "array", "items": { "type": "string" } },
                    "enabled": { "type": "boolean" },
                    "persist_to_disk": { "type": "boolean" }
                },
                "required": ["action"]
            }),
        },
        ToolDefinition {
            name: "manage_custom_tools".to_string(),
            description: "Create, update, search, list, or delete your own reusable executable custom tools (`custom__<slug>`) persisted in the separated Tool Memory Vector (`powershell` or `python` scripts receiving JSON args via `$env:ZEOR_TOOL_ARGS`).".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["list", "search", "create", "update", "delete"] },
                    "query": { "type": "string" },
                    "name": { "type": "string" },
                    "description": { "type": "string" },
                    "runner_lang": { "type": "string", "enum": ["powershell", "python"] },
                    "parameters": { "type": "object" },
                    "script_body": { "type": "string" }
                },
                "required": ["action"]
            }),
        },
        ToolDefinition {
            name: "take_screenshot".to_string(),
            description: "Capture a screenshot strictly inside your workspace harness (`harness_window`, `harness_browser`, `active_window`, `window`, or `region`), store Old/New snapshots in the separated Screenshot RAG, and inspect it with your built-in Local Vision Engine.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "target": { "type": "string", "enum": ["harness_window", "harness_browser", "active_window", "window", "region"], "default": "harness_window" },
                    "window_title": { "type": "string" },
                    "x": { "type": "integer" },
                    "y": { "type": "integer" },
                    "width": { "type": "integer" },
                    "height": { "type": "integer" },
                    "role": { "type": "string", "enum": ["new", "old", "user_ss"], "default": "new" },
                    "note": { "type": "string" },
                    "analyze": { "type": "boolean", "default": true },
                    "mode": { "type": "string", "enum": ["markdown", "vqa", "errors", "kie_json"], "default": "vqa" },
                    "prompt": { "type": "string" }
                }
            }),
        },
        ToolDefinition {
            name: "capture_website_ss".to_string(),
            description: "Open a URL (`http://localhost:...`, `https://...`, or workspace `.html` file) inside Zeor's workspace-confined browser harness, capture a rendered PNG into Screenshot RAG, and inspect it with Local Vision Engine.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "url": { "type": "string" },
                    "width": { "type": "integer", "default": 1440 },
                    "height": { "type": "integer", "default": 900 },
                    "wait_ms": { "type": "integer", "default": 2500 },
                    "role": { "type": "string", "enum": ["new", "old"], "default": "new" },
                    "note": { "type": "string" },
                    "analyze": { "type": "boolean", "default": true },
                    "mode": { "type": "string", "enum": ["markdown", "vqa", "errors", "kie_json"], "default": "vqa" },
                    "prompt": { "type": "string" }
                },
                "required": ["url"]
            }),
        },
        ToolDefinition {
            name: "browser_control".to_string(),
            description: "Control Zeor's native workspace-confined headless browser directly inside your harness: navigate pages, click selectors, type into inputs, run JS (`eval`), inspect live DOM/overflow/broken images (`dom`), capture screenshots, or close.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["open", "navigate", "click", "type", "eval", "dom", "screenshot", "close"] },
                    "url": { "type": "string" },
                    "selector": { "type": "string" },
                    "text": { "type": "string" },
                    "expression": { "type": "string" },
                    "width": { "type": "integer", "default": 1440 },
                    "height": { "type": "integer", "default": 900 }
                },
                "required": ["action"]
            }),
        },
        ToolDefinition {
            name: "analyze_screenshot".to_string(),
            description: "Inspect any captured or user-uploaded screenshot using your built-in hardware-adaptive Local Vision Engine to extract structured Markdown, JSON fields, visible UI errors, or visual verification answers.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "ss_id_or_path": { "type": "string", "description": "Screenshot RAG id (e.g. ss_...), 'latest', or workspace image path." },
                    "mode": { "type": "string", "enum": ["markdown", "vqa", "errors", "kie_json"], "default": "vqa" },
                    "prompt": { "type": "string" }
                },
                "required": ["ss_id_or_path"]
            }),
        },
        ToolDefinition {
            name: "compare_screenshots".to_string(),
            description: "Compare an Old/Before screenshot against a New/After screenshot (pixel diff %, perceptual dHash distance, and OCR line delta) and save a 'combined' verification entry in Screenshot RAG.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "old_id_or_path": { "type": "string" },
                    "new_id_or_path": { "type": "string" },
                    "note": { "type": "string" }
                }
            }),
        },
    ]
}

pub fn list_dir_summary(root: &Path, subpath: &str, max_entries: usize) -> ZeorResult<Vec<String>> {
    let target_dir = resolve_confined_path(root, subpath)?;
    let mut entries = Vec::new();
    let rd = std::fs::read_dir(&target_dir).map_err(|e| {
        ZeorError::new("FS_READ_ERROR", format!("Failed reading '{subpath}': {e}"), false)
    })?;
    for entry in rd.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if matches!(
            name.as_str(),
            ".git" | "node_modules" | "target" | "dist" | "build" | ".next" | ".venv" | "venv"
        ) {
            continue;
        }
        let kind = if entry.path().is_dir() { "dir" } else { "file" };
        entries.push(format!("[{kind}] {name}"));
    }
    entries.sort();
    if entries.len() > max_entries {
        entries.truncate(max_entries);
    }
    Ok(entries)
}

pub async fn execute_tool(
    workspace: &WorkspaceManager,
    artifacts: &ArtifactManager,
    web_client: &Client,
    tool_name: &str,
    args: &Value,
) -> ZeorResult<ToolExecutionOutput> {
    execute_tool_with_context(workspace, artifacts, web_client, tool_name, args, None).await
}

pub async fn execute_tool_with_runtime(
    workspace: &WorkspaceManager,
    artifacts: &ArtifactManager,
    skills: &SkillManager,
    memory: &MemoryManager,
    evolve: Option<&EvolveEngine>,
    vision: Option<&VisionManager>,
    terminals: Option<&TerminalManager>,
    web_client: &Client,
    tool_name: &str,
    args: &Value,
    user_prompt: Option<&str>,
) -> ZeorResult<ToolExecutionOutput> {
    match tool_name {
        "recall_memory" => {
            let store = required_str(args, "store")?;
            let query = required_str(args, "query")?;
            let active_file = args.get("active_file").and_then(|v| v.as_str());
            let role_filter = args.get("role_filter").and_then(|v| v.as_str());
            let limit = args
                .get("limit")
                .and_then(|v| v.as_u64())
                .map(|n| n as usize)
                .unwrap_or(5);
            if matches!(store.to_ascii_lowercase().as_str(), "screenshots" | "screenshot" | "vision") {
                let vm = vision.ok_or_else(|| {
                    ZeorError::new("VISION_UNAVAILABLE", "VisionManager not attached", false)
                })?;
                return Ok(ToolExecutionOutput {
                    output: vm.recall_rag_formatted(query, role_filter, limit),
                    changed_file: None,
                    diff_preview: None,
                });
            }
            if store.eq_ignore_ascii_case("workspace") {
                let root = workspace.active_root()?;
                let text = memory.format_memory_context(&root, query, limit.clamp(1, 12));
                return Ok(ToolExecutionOutput {
                    output: if text.is_empty() {
                        "(no matching entries in Workspace Episodic Memory)".to_string()
                    } else {
                        text
                    },
                    changed_file: None,
                    diff_preview: None,
                });
            }
            let engine = evolve.ok_or_else(|| {
                ZeorError::new("EVOLVE_UNAVAILABLE", "EvolveEngine not attached", false)
            })?;
            let text = engine.recall_store(store, query, active_file, limit)?;
            Ok(ToolExecutionOutput {
                output: text,
                changed_file: None,
                diff_preview: None,
            })
        }
        "take_screenshot" => {
            let vm = vision.ok_or_else(|| {
                ZeorError::new("VISION_UNAVAILABLE", "VisionManager not attached", false)
            })?;
            let target = args.get("target").and_then(|v| v.as_str()).unwrap_or("harness_window");
            let window_title = args.get("window_title").and_then(|v| v.as_str());
            let region = match (
                args.get("x").and_then(|v| v.as_i64()),
                args.get("y").and_then(|v| v.as_i64()),
                args.get("width").and_then(|v| v.as_u64()),
                args.get("height").and_then(|v| v.as_u64()),
            ) {
                (Some(x), Some(y), Some(w), Some(h)) => Some((x as i32, y as i32, w as u32, h as u32)),
                _ => None,
            };
            let role = args.get("role").and_then(|v| v.as_str());
            let note = args.get("note").and_then(|v| v.as_str()).unwrap_or("");
            let analyze = args.get("analyze").and_then(|v| v.as_bool()).unwrap_or(true);
            let mode = args.get("mode").and_then(|v| v.as_str()).unwrap_or("vqa");
            let prompt = args.get("prompt").and_then(|v| v.as_str());

            let entry = tokio::task::block_in_place(|| {
                vm.take_screen_capture(target, window_title, region, role, note)
            })?;
            let out = if analyze {
                let (updated, res) = tokio::task::block_in_place(|| {
                    vm.analyze_image(&entry.id, prompt, mode, workspace.active_root().ok().as_deref())
                })?;
                serde_json::to_string_pretty(&json!({ "screenshot": updated, "visionAnalysis": res }))
                    .unwrap_or_default()
            } else {
                serde_json::to_string_pretty(&entry).unwrap_or_default()
            };
            Ok(ToolExecutionOutput {
                output: out.chars().take(12_000).collect(),
                changed_file: None,
                diff_preview: None,
            })
        }
        "capture_website_ss" => {
            let vm = vision.ok_or_else(|| {
                ZeorError::new("VISION_UNAVAILABLE", "VisionManager not attached", false)
            })?;
            let url = required_str(args, "url")?;
            let width = args.get("width").and_then(|v| v.as_u64()).unwrap_or(1440) as u32;
            let height = args.get("height").and_then(|v| v.as_u64()).unwrap_or(900) as u32;
            let wait_ms = args.get("wait_ms").and_then(|v| v.as_u64()).unwrap_or(2500) as u32;
            let role = args.get("role").and_then(|v| v.as_str());
            let note = args.get("note").and_then(|v| v.as_str()).unwrap_or("");
            let analyze = args.get("analyze").and_then(|v| v.as_bool()).unwrap_or(true);
            let mode = args.get("mode").and_then(|v| v.as_str()).unwrap_or("vqa");
            let prompt = args.get("prompt").and_then(|v| v.as_str());

            let entry = tokio::task::block_in_place(|| {
                vm.capture_website(url, width, height, wait_ms, role, note)
            })?;
            let out = if analyze {
                let (updated, res) = tokio::task::block_in_place(|| {
                    vm.analyze_image(&entry.id, prompt, mode, workspace.active_root().ok().as_deref())
                })?;
                serde_json::to_string_pretty(&json!({ "screenshot": updated, "visionAnalysis": res }))
                    .unwrap_or_default()
            } else {
                serde_json::to_string_pretty(&entry).unwrap_or_default()
            };
            Ok(ToolExecutionOutput {
                output: out.chars().take(12_000).collect(),
                changed_file: None,
                diff_preview: None,
            })
        }
        "analyze_screenshot" => {
            let vm = vision.ok_or_else(|| {
                ZeorError::new("VISION_UNAVAILABLE", "VisionManager not attached", false)
            })?;
            let target = required_str(args, "ss_id_or_path")?;
            let mode = args.get("mode").and_then(|v| v.as_str()).unwrap_or("vqa");
            let prompt = args.get("prompt").and_then(|v| v.as_str());
            let (entry, res) = tokio::task::block_in_place(|| {
                vm.analyze_image(target, prompt, mode, workspace.active_root().ok().as_deref())
            })?;
            let out = serde_json::to_string_pretty(&json!({ "screenshot": entry, "visionAnalysis": res }))
                .unwrap_or_default();
            Ok(ToolExecutionOutput {
                output: out.chars().take(12_000).collect(),
                changed_file: None,
                diff_preview: None,
            })
        }
        "compare_screenshots" => {
            let vm = vision.ok_or_else(|| {
                ZeorError::new("VISION_UNAVAILABLE", "VisionManager not attached", false)
            })?;
            let old_id = args.get("old_id_or_path").and_then(|v| v.as_str());
            let new_id = args.get("new_id_or_path").and_then(|v| v.as_str());
            let note = args.get("note").and_then(|v| v.as_str()).unwrap_or("");
            let cmp = tokio::task::block_in_place(|| {
                vm.compare_screenshots(old_id, new_id, note, workspace.active_root().ok().as_deref())
            })?;
            let out = serde_json::to_string_pretty(&cmp).unwrap_or_default();
            Ok(ToolExecutionOutput {
                output: out.chars().take(12_000).collect(),
                changed_file: None,
                diff_preview: None,
            })
        }
        "browser_control" => {
            let vm = vision.ok_or_else(|| {
                ZeorError::new("VISION_UNAVAILABLE", "VisionManager not attached", false)
            })?;
            let action = required_str(args, "action")?;
            let url = args.get("url").and_then(|v| v.as_str());
            let selector = args.get("selector").and_then(|v| v.as_str());
            let text = args.get("text").and_then(|v| v.as_str());
            let expression = args.get("expression").and_then(|v| v.as_str());
            let width = args.get("width").and_then(|v| v.as_u64()).unwrap_or(1440) as u32;
            let height = args.get("height").and_then(|v| v.as_u64()).unwrap_or(900) as u32;
            let root = workspace.active_root().ok();
            let val = tokio::task::block_in_place(|| {
                vm.browser_control(root.as_deref(), action, url, selector, text, expression, width, height)
            })?;
            Ok(ToolExecutionOutput {
                output: serde_json::to_string_pretty(&val)
                    .unwrap_or_default()
                    .chars()
                    .take(12_000)
                    .collect(),
                changed_file: None,
                diff_preview: None,
            })
        }
        "run_command" => {
            let cmd_str = required_str(args, "command")?.to_string();
            let shell = args
                .get("shell")
                .and_then(|v| v.as_str())
                .unwrap_or("powershell")
                .to_string();
            let root = workspace.active_root()?;
            let work_dir = match args.get("cwd").and_then(|v| v.as_str()) {
                Some(sub) if !sub.trim().is_empty() => resolve_confined_path(&root, sub)?,
                _ => root.clone(),
            };

            if let Some(tm) = terminals {
                let (code, pty_out) = tokio::task::block_in_place(|| {
                    tm.run_harness_command(&root, &work_dir, &cmd_str, &shell, Duration::from_secs(30))
                })?;
                let combined = format!("exit_code: {code}\noutput:\n{pty_out}");
                return Ok(ToolExecutionOutput {
                    output: combined.chars().take(12_000).collect(),
                    changed_file: None,
                    diff_preview: None,
                });
            }

            let cmd_future = tokio::task::spawn_blocking(move || {
                #[cfg(target_os = "windows")]
                let mut cmd = if shell == "linux" {
                    let mut c = Command::new("wsl.exe");
                    c.args(["bash", "-lc", &cmd_str]);
                    c
                } else {
                    let mut c = Command::new("powershell.exe");
                    c.args(["-NoProfile", "-Command", &cmd_str]);
                    c
                };
                #[cfg(not(target_os = "windows"))]
                let mut cmd = {
                    let _ = shell;
                    let mut c = Command::new("sh");
                    c.args(["-lc", &cmd_str]);
                    c
                };
                #[cfg(target_os = "windows")]
                {
                    use std::os::windows::process::CommandExt;
                    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
                    cmd.creation_flags(CREATE_NO_WINDOW);
                }
                cmd.current_dir(&work_dir).output()
            });

            let output_res = tokio::time::timeout(Duration::from_secs(30), cmd_future)
                .await
                .map_err(|_| {
                    ZeorError::new(
                        "CMD_TIMEOUT",
                        "Command timed out after 30 seconds (use the bottom terminal for long-running servers)",
                        true,
                    )
                })?
                .map_err(|e| ZeorError::new("CMD_JOIN_ERROR", format!("Command task failed: {e}"), false))?
                .map_err(|e| ZeorError::new("CMD_SPAWN_ERROR", format!("Failed running command: {e}"), false))?;

            let stdout = String::from_utf8_lossy(&output_res.stdout);
            let stderr = String::from_utf8_lossy(&output_res.stderr);
            let code = output_res.status.code().unwrap_or(-1);
            let combined = format!("exit_code: {code}\nstdout:\n{stdout}\nstderr:\n{stderr}");
            Ok(ToolExecutionOutput {
                output: combined.chars().take(12_000).collect(),
                changed_file: None,
                diff_preview: None,
            })
        }
        "manage_skills" => {
            let engine = evolve.ok_or_else(|| {
                ZeorError::new("EVOLVE_UNAVAILABLE", "EvolveEngine not attached", false)
            })?;
            let action = required_str(args, "action")?.to_ascii_lowercase();
            let root_opt = workspace.active_root().ok();
            match action.as_str() {
                "list" => {
                    let snap = engine.snapshot();
                    let out = if snap.skills.is_empty() {
                        "(no skills indexed yet)".to_string()
                    } else {
                        snap.skills
                            .iter()
                            .map(|s| {
                                format!(
                                    "- **{}** [origin={}, enabled={}, uses={}, ok={}] — {}",
                                    s.name, s.origin, s.enabled, s.usage_count, s.success_count, s.description
                                )
                            })
                            .collect::<Vec<_>>()
                            .join("\n")
                    };
                    Ok(ToolExecutionOutput {
                        output: out,
                        changed_file: None,
                        diff_preview: None,
                    })
                }
                "search" => {
                    let query = args.get("query").and_then(|v| v.as_str()).unwrap_or("");
                    let out = engine.recall_store("skills", query, None, 6)?;
                    Ok(ToolExecutionOutput {
                        output: out,
                        changed_file: None,
                        diff_preview: None,
                    })
                }
                "create" | "update" | "evolve" => {
                    let name = required_str(args, "name")?;
                    let description = args.get("description").and_then(|v| v.as_str()).unwrap_or("");
                    let instructions = required_str(args, "instructions")?;
                    let path_globs = args
                        .get("path_globs")
                        .and_then(|v| v.as_array())
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|v| v.as_str().map(|s| s.to_string()))
                                .collect()
                        })
                        .unwrap_or_default();
                    let persist = args
                        .get("persist_to_disk")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(true);
                    let origin = if action == "evolve" { "ai_evolved" } else { "user" };
                    let saved = engine.upsert_skill(
                        root_opt.as_deref(),
                        Some(skills),
                        name,
                        description,
                        instructions,
                        path_globs,
                        origin,
                        persist,
                    )?;
                    Ok(ToolExecutionOutput {
                        output: format!(
                            "Saved skill '{}' (id={}, origin={}, disk_path={:?}) in Skill Memory Vector.",
                            saved.name, saved.id, saved.origin, saved.disk_path
                        ),
                        changed_file: None,
                        diff_preview: None,
                    })
                }
                "toggle" => {
                    let name = required_str(args, "name")?;
                    let enabled = args
                        .get("enabled")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(true);
                    let _ = engine.toggle_skill(name, enabled, root_opt.as_deref(), Some(skills))?;
                    Ok(ToolExecutionOutput {
                        output: format!("Set skill '{name}' enabled={enabled}"),
                        changed_file: None,
                        diff_preview: None,
                    })
                }
                "delete" => {
                    let name = required_str(args, "name")?;
                    let _ = engine.delete_skill(name, root_opt.as_deref(), Some(skills))?;
                    Ok(ToolExecutionOutput {
                        output: format!("Deleted skill '{name}' from Skill Memory Vector and workspace disk."),
                        changed_file: None,
                        diff_preview: None,
                    })
                }
                other => Err(ZeorError::new(
                    "INVALID_SKILL_ACTION",
                    format!("Unknown manage_skills action '{other}'"),
                    false,
                )),
            }
        }
        "manage_custom_tools" => {
            let engine = evolve.ok_or_else(|| {
                ZeorError::new("EVOLVE_UNAVAILABLE", "EvolveEngine not attached", false)
            })?;
            let action = required_str(args, "action")?.to_ascii_lowercase();
            match action.as_str() {
                "list" => {
                    let snap = engine.snapshot();
                    let out = if snap.custom_tools.is_empty() {
                        "(no custom AI tools forged yet)".to_string()
                    } else {
                        snap.custom_tools
                            .iter()
                            .map(|t| {
                                format!(
                                    "- `{}` [{} | uses={}, ok={}, {}ms]: {}",
                                    t.name, t.runner_lang, t.usage_count, t.success_count, t.avg_latency_ms, t.description
                                )
                            })
                            .collect::<Vec<_>>()
                            .join("\n")
                    };
                    Ok(ToolExecutionOutput {
                        output: out,
                        changed_file: None,
                        diff_preview: None,
                    })
                }
                "search" => {
                    let query = args.get("query").and_then(|v| v.as_str()).unwrap_or("");
                    let out = engine.recall_store("tools", query, None, 8)?;
                    Ok(ToolExecutionOutput {
                        output: out,
                        changed_file: None,
                        diff_preview: None,
                    })
                }
                "create" | "update" => {
                    let name = required_str(args, "name")?;
                    let description = args.get("description").and_then(|v| v.as_str()).unwrap_or("");
                    let runner_lang = args
                        .get("runner_lang")
                        .and_then(|v| v.as_str())
                        .unwrap_or("powershell");
                    let parameters = args.get("parameters").cloned().unwrap_or_else(|| json!({}));
                    let script_body = required_str(args, "script_body")?;
                    let saved = engine.upsert_custom_tool(
                        name,
                        description,
                        parameters,
                        runner_lang,
                        script_body,
                    )?;
                    Ok(ToolExecutionOutput {
                        output: format!(
                            "Forged custom tool `{}` ({}) in Tool Memory Vector. You can call `{}` in future turns.",
                            saved.name, saved.runner_lang, saved.name
                        ),
                        changed_file: None,
                        diff_preview: None,
                    })
                }
                "delete" => {
                    let name = required_str(args, "name")?;
                    let _ = engine.delete_custom_tool(name)?;
                    Ok(ToolExecutionOutput {
                        output: format!("Deleted custom tool '{name}' from Tool Memory Vector."),
                        changed_file: None,
                        diff_preview: None,
                    })
                }
                other => Err(ZeorError::new(
                    "INVALID_TOOL_ACTION",
                    format!("Unknown manage_custom_tools action '{other}'"),
                    false,
                )),
            }
        }
        name if name.starts_with("custom__") => {
            let engine = evolve.ok_or_else(|| {
                ZeorError::new("EVOLVE_UNAVAILABLE", "EvolveEngine not attached", false)
            })?;
            let tool = engine.get_custom_tool(name).ok_or_else(|| {
                ZeorError::new("CUSTOM_TOOL_NOT_FOUND", format!("Custom tool '{name}' not found"), false)
            })?;
            let root = workspace.active_root()?;
            let args_json = serde_json::to_string(args).unwrap_or_else(|_| "{}".to_string());
            let lang = tool.runner_lang.clone();
            let script = tool.script_body.clone();

            let cmd_future = tokio::task::spawn_blocking(move || {
                #[cfg(windows)]
                use std::os::windows::process::CommandExt;

                let mut cmd = if lang == "python" {
                    let mut c = Command::new("python");
                    c.args(["-c", &script]);
                    c
                } else {
                    #[cfg(windows)]
                    let c = {
                        let mut p = Command::new("powershell");
                        p.args(["-NoProfile", "-NonInteractive", "-Command", &script]);
                        p
                    };
                    #[cfg(not(windows))]
                    let c = {
                        let mut p = Command::new("sh");
                        p.args(["-lc", &script]);
                        p
                    };
                    c
                };
                cmd.current_dir(&root);
                cmd.env("ZEOR_TOOL_ARGS", &args_json);
                #[cfg(windows)]
                cmd.creation_flags(0x08000000);
                cmd.output()
            });

            let output_res = tokio::time::timeout(Duration::from_secs(30), cmd_future)
                .await
                .map_err(|_| {
                    ZeorError::new("CUSTOM_TOOL_TIMEOUT", "Custom tool timed out after 30s", true)
                })?
                .map_err(|e| ZeorError::new("CUSTOM_TOOL_JOIN", format!("Custom tool join failed: {e}"), false))?
                .map_err(|e| ZeorError::new("CUSTOM_TOOL_SPAWN", format!("Custom tool spawn failed: {e}"), false))?;

            let stdout = String::from_utf8_lossy(&output_res.stdout);
            let stderr = String::from_utf8_lossy(&output_res.stderr);
            let code = output_res.status.code().unwrap_or(-1);
            let combined = format!("exit_code: {code}\nstdout:\n{stdout}\nstderr:\n{stderr}");
            if code != 0 {
                return Err(ZeorError::new(
                    "CUSTOM_TOOL_FAILED",
                    combined.chars().take(6_000).collect::<String>(),
                    true,
                ));
            }
            Ok(ToolExecutionOutput {
                output: combined.chars().take(12_000).collect(),
                changed_file: None,
                diff_preview: None,
            })
        }
        _ => {
            execute_tool_with_context(workspace, artifacts, web_client, tool_name, args, user_prompt)
                .await
        }
    }
}

pub async fn execute_tool_with_context(
    workspace: &WorkspaceManager,
    artifacts: &ArtifactManager,
    web_client: &Client,
    tool_name: &str,
    args: &Value,
    user_prompt: Option<&str>,
) -> ZeorResult<ToolExecutionOutput> {
    match tool_name {
        "read_file" => {
            let path = required_str(args, "path")?;
            let content = workspace.read_file(path)?;
            Ok(ToolExecutionOutput {
                output: content,
                changed_file: None,
                diff_preview: None,
            })
        }
        "write_file" => {
            let path = required_str(args, "path")?;
            let content = required_str(args, "content")?;
            let before = workspace.read_file(path).unwrap_or_default();
            let written = workspace.write_file(path, content)?;
            let root = workspace.active_root()?;
            let rel = to_rel_slash(&root, &written);
            let diff = build_unified_diff(&rel, &before, content);
            Ok(ToolExecutionOutput {
                output: format!("Wrote {rel} ({} bytes)", content.len()),
                changed_file: Some(rel),
                diff_preview: Some(diff),
            })
        }
        "edit_file" => {
            let path = required_str(args, "path")?;
            let target = required_str(args, "target")?;
            let replacement = required_str(args, "replacement")?;
            let before = workspace.read_file(path)?;
            if !before.contains(target) {
                return Err(ZeorError::new(
                    "EDIT_TARGET_NOT_FOUND",
                    format!("Target snippet not found in '{path}'"),
                    false,
                ));
            }
            let after = before.replacen(target, replacement, 1);
            let written = workspace.write_file(path, &after)?;
            let root = workspace.active_root()?;
            let rel = to_rel_slash(&root, &written);
            let diff = build_unified_diff(&rel, &before, &after);
            Ok(ToolExecutionOutput {
                output: format!("Edited {rel}"),
                changed_file: Some(rel),
                diff_preview: Some(diff),
            })
        }
        "create_dir" => {
            let path = required_str(args, "path")?;
            let created = workspace.create_entry(path, true)?;
            let root = workspace.active_root()?;
            let rel = to_rel_slash(&root, &created);
            Ok(ToolExecutionOutput {
                output: format!("Created directory {rel}"),
                changed_file: Some(rel),
                diff_preview: None,
            })
        }
        "rename_file" => {
            let from = required_str(args, "from")?;
            let to = required_str(args, "to")?;
            let renamed = workspace.rename_entry(from, to)?;
            let root = workspace.active_root()?;
            let rel = to_rel_slash(&root, &renamed);
            Ok(ToolExecutionOutput {
                output: format!("Renamed '{from}' -> '{rel}'"),
                changed_file: Some(rel),
                diff_preview: None,
            })
        }
        "delete_file" => {
            let path = required_str(args, "path")?;
            workspace.delete_entry(path)?;
            Ok(ToolExecutionOutput {
                output: format!("Deleted '{path}'"),
                changed_file: Some(path.replace('\\', "/")),
                diff_preview: None,
            })
        }
        "list_dir" => {
            let root = workspace.active_root()?;
            let subpath = args.get("path").and_then(|v| v.as_str()).unwrap_or(".");
            let entries = list_dir_summary(&root, subpath, 250)?;
            Ok(ToolExecutionOutput {
                output: if entries.is_empty() {
                    "(empty directory)".to_string()
                } else {
                    entries.join("\n")
                },
                changed_file: None,
                diff_preview: None,
            })
        }
        "search_code" => {
            let query = required_str(args, "query")?;
            let hits = workspace.search(query, 40)?;
            let text = if hits.is_empty() {
                format!("No matches for '{query}'")
            } else {
                hits.iter()
                    .map(|h| format!("{}:{}: {}", h.path, h.line, h.text))
                    .collect::<Vec<_>>()
                    .join("\n")
            };
            Ok(ToolExecutionOutput {
                output: text,
                changed_file: None,
                diff_preview: None,
            })
        }
        "web_search" => {
            let query = required_str(args, "query")?;
            let max_results = args
                .get("max_results")
                .and_then(|v| v.as_u64())
                .map(|n| n as usize)
                .unwrap_or(8);
            let fetch_top = args
                .get("fetch_top_pages")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let time_range = args.get("time_range").and_then(|v| v.as_str());

            let now_local = Local::now();
            let current_date = now_local.format("%Y-%m-%d").to_string();
            let (effective_query, _) =
                normalize_current_search_query(query, user_prompt, time_range, now_local.year());

            let results = search_web_realtime_with_options(
                web_client,
                query,
                max_results,
                time_range,
                user_prompt,
            )
            .await?;
            if results.is_empty() {
                return Ok(ToolExecutionOutput {
                    output: format!(
                        "[Current date: {current_date} | Query: \"{effective_query}\"]\nNo real-time web results returned."
                    ),
                    changed_file: None,
                    diff_preview: None,
                });
            }

            let mut out = format!("[Current date: {current_date} | Search query: \"{effective_query}\"]\n\n");
            for (idx, r) in results.iter().enumerate() {
                out.push_str(&format!(
                    "{}. **{}**\n   URL: {}\n   Source: {} (score {:.3})\n   Snippet: {}\n\n",
                    idx + 1,
                    r.title,
                    r.url,
                    r.engine,
                    r.score,
                    r.snippet
                ));
            }

            if fetch_top {
                out.push_str("--- Top Page Excerpts ---\n");
                for r in results.iter().take(2) {
                    if let Ok(page) = fetch_webpage_markdown(web_client, &r.url, 2_500).await {
                        out.push_str(&format!(
                            "\n### {} ({})\n{}\n",
                            page.title, page.url, page.markdown
                        ));
                    }
                }
            }

            Ok(ToolExecutionOutput {
                output: out.chars().take(14_000).collect(),
                changed_file: None,
                diff_preview: None,
            })
        }
        "fetch_webpage" => {
            let url = required_str(args, "url")?;
            let max_chars = args
                .get("max_chars")
                .and_then(|v| v.as_u64())
                .map(|n| (n as usize).clamp(500, 14_000))
                .unwrap_or(8_000);
            let page = fetch_webpage_markdown(web_client, url, max_chars).await?;
            let links_block = if page.links.is_empty() {
                String::new()
            } else {
                format!(
                    "\n\nDiscovered Links:\n{}",
                    page.links
                        .iter()
                        .take(12)
                        .map(|l| format!("- {l}"))
                        .collect::<Vec<_>>()
                        .join("\n")
                )
            };
            Ok(ToolExecutionOutput {
                output: format!("# {}\nURL: {}\n\n{}{}", page.title, page.url, page.markdown, links_block),
                changed_file: None,
                diff_preview: None,
            })
        }
        "save_artifact" => {
            let title = required_str(args, "title")?.to_string();
            let filename = required_str(args, "filename")?.to_string();
            let content = required_str(args, "content")?.to_string();
            let kind = match args.get("kind").and_then(|v| v.as_str()) {
                Some("markdown") => Some(ArtifactKind::Markdown),
                Some("image") => Some(ArtifactKind::Image),
                Some("html") => Some(ArtifactKind::Html),
                Some("code") => Some(ArtifactKind::Code),
                Some("file") => Some(ArtifactKind::File),
                _ => None,
            };
            let root = workspace.active_root()?;
            let saved = artifacts.save(
                &root,
                SaveArtifactInput {
                    id: String::new(),
                    title,
                    filename,
                    kind,
                    mime_type: None,
                    content,
                    created_by: Some("agent".to_string()),
                },
            )?;
            Ok(ToolExecutionOutput {
                output: format!("Saved artifact '{}' ({}) id={}", saved.title, saved.filename, saved.id),
                changed_file: None,
                diff_preview: None,
            })
        }
        "list_artifacts" => {
            let root = workspace.active_root()?;
            let items = artifacts.list(&root);
            let text = if items.is_empty() {
                "(no artifacts saved yet)".to_string()
            } else {
                items
                    .iter()
                    .map(|a| format!("- [{}] {} ({}, {} bytes, by {})", a.id, a.title, a.filename, a.size_bytes, a.created_by))
                    .collect::<Vec<_>>()
                    .join("\n")
            };
            Ok(ToolExecutionOutput {
                output: text,
                changed_file: None,
                diff_preview: None,
            })
        }
        other => Err(ZeorError::new(
            "UNKNOWN_TOOL",
            format!("Unknown agent tool '{other}'"),
            false,
        )),
    }
}

fn to_rel_slash(root: &Path, full: &Path) -> String {
    let clean_root = crate::workspace_fs::projects::strip_windows_verbatim_path(root.to_path_buf());
    let clean_full = crate::workspace_fs::projects::strip_windows_verbatim_path(full.to_path_buf());
    clean_full
        .strip_prefix(&clean_root)
        .or_else(|_| full.strip_prefix(root))
        .unwrap_or(&clean_full)
        .to_string_lossy()
        .replace('\\', "/")
}

fn required_str<'a>(args: &'a Value, field: &str) -> ZeorResult<&'a str> {
    args.get(field)
        .and_then(|v| v.as_str())
        .ok_or_else(|| ZeorError::new("INVALID_TOOL_ARGS", format!("Missing string field '{field}'"), false))
}

fn build_unified_diff(path: &str, before: &str, after: &str) -> String {
    TextDiff::from_lines(before, after)
        .unified_diff()
        .context_radius(3)
        .header(&format!("a/{path}"), &format!("b/{path}"))
        .to_string()
}
