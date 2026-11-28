use crate::workspace_fs::tree::resolve_confined_path;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentMode {
    Normal,
    Sandbox,
    Super,
    Plan,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PolicyDecision {
    Allow,
    RequireApproval { summary: String },
    Deny { reason: String },
}

pub fn is_mutating_tool(tool_name: &str) -> bool {
    tool_name.starts_with("mcp__")
        || tool_name.starts_with("custom__")
        || matches!(
            tool_name,
            "write_file"
                | "edit_file"
                | "create_dir"
                | "rename_file"
                | "delete_file"
                | "run_command"
                | "manage_skills"
                | "manage_custom_tools"
        )
}

pub fn evaluate_policy(
    mode: AgentMode,
    tool_name: &str,
    args: &Value,
    workspace_root: &Path,
) -> PolicyDecision {
    match mode {
        AgentMode::Super => PolicyDecision::Allow,
        AgentMode::Normal => {
            if !is_mutating_tool(tool_name) {
                return PolicyDecision::Allow;
            }
            let summary = match tool_name {
                "write_file" => format!(
                    "Write file '{}'",
                    args.get("path").and_then(|v| v.as_str()).unwrap_or("")
                ),
                "edit_file" => format!(
                    "Edit file '{}'",
                    args.get("path").and_then(|v| v.as_str()).unwrap_or("")
                ),
                "create_dir" => format!(
                    "Create directory '{}'",
                    args.get("path").and_then(|v| v.as_str()).unwrap_or("")
                ),
                "rename_file" => format!(
                    "Rename '{}' -> '{}'",
                    args.get("from").and_then(|v| v.as_str()).unwrap_or(""),
                    args.get("to").and_then(|v| v.as_str()).unwrap_or("")
                ),
                "delete_file" => format!(
                    "Delete '{}'",
                    args.get("path").and_then(|v| v.as_str()).unwrap_or("")
                ),
                "run_command" => format!(
                    "Run command: {}",
                    args.get("command").and_then(|v| v.as_str()).unwrap_or("")
                ),
                _ => format!("Execute tool {tool_name}"),
            };
            PolicyDecision::RequireApproval { summary }
        }
        AgentMode::Sandbox => evaluate_sandbox(tool_name, args, workspace_root),
        AgentMode::Plan => {
            if is_mutating_tool(tool_name) {
                PolicyDecision::Deny {
                    reason: "Plan mode is read-only — switch to Normal, Sandbox, or Super-mode to apply edits or run commands".to_string(),
                }
            } else {
                evaluate_sandbox(tool_name, args, workspace_root)
            }
        }
    }
}

fn evaluate_sandbox(tool_name: &str, args: &Value, workspace_root: &Path) -> PolicyDecision {
    if matches!(tool_name, "read_file" | "write_file" | "edit_file" | "list_dir" | "create_dir") {
        let path_arg = args.get("path").and_then(|v| v.as_str()).unwrap_or(".");
        if let Err(err) = resolve_confined_path(workspace_root, path_arg) {
            return PolicyDecision::Deny {
                reason: format!("Sandbox blocked path '{path_arg}': {}", err.message),
            };
        }
        return PolicyDecision::Allow;
    }

    if tool_name == "rename_file" {
        let from = args.get("from").and_then(|v| v.as_str()).unwrap_or("");
        let to = args.get("to").and_then(|v| v.as_str()).unwrap_or("");
        for p in [from, to] {
            if p.trim().is_empty() {
                return PolicyDecision::Deny {
                    reason: "Sandbox rejected empty rename path".to_string(),
                };
            }
            if let Err(err) = resolve_confined_path(workspace_root, p) {
                return PolicyDecision::Deny {
                    reason: format!("Sandbox blocked path '{p}': {}", err.message),
                };
            }
        }
        return PolicyDecision::Allow;
    }

    if tool_name == "delete_file" {
        let path_arg = args.get("path").and_then(|v| v.as_str()).unwrap_or("");
        let trimmed = path_arg.trim().trim_end_matches(['/', '\\']);
        if trimmed.is_empty() || trimmed == "." {
            return PolicyDecision::Deny {
                reason: "Sandbox blocks deleting the workspace root".to_string(),
            };
        }
        if let Err(err) = resolve_confined_path(workspace_root, path_arg) {
            return PolicyDecision::Deny {
                reason: format!("Sandbox blocked path '{path_arg}': {}", err.message),
            };
        }
        return PolicyDecision::Allow;
    }

    if matches!(
        tool_name,
        "search_code"
            | "web_search"
            | "fetch_webpage"
            | "save_artifact"
            | "list_artifacts"
            | "recall_memory"
            | "manage_skills"
            | "manage_custom_tools"
            | "take_screenshot"
            | "capture_website_ss"
            | "analyze_screenshot"
            | "compare_screenshots"
            | "browser_control"
    ) || tool_name.starts_with("mcp__")
        || tool_name.starts_with("custom__")
    {
        return PolicyDecision::Allow;
    }

    if tool_name == "run_command" {
        let cmd = args.get("command").and_then(|v| v.as_str()).unwrap_or("").trim();
        if cmd.is_empty() {
            return PolicyDecision::Deny {
                reason: "Sandbox rejected empty command".to_string(),
            };
        }
        if let Some(sub) = args.get("cwd").and_then(|v| v.as_str()) {
            if let Err(err) = resolve_confined_path(workspace_root, sub) {
                return PolicyDecision::Deny {
                    reason: format!("Sandbox blocked cwd '{sub}': {}", err.message),
                };
            }
        }
        if let Some(reason) = detect_unsafe_sandbox_command(cmd) {
            return PolicyDecision::Deny { reason };
        }
        return PolicyDecision::Allow;
    }

    PolicyDecision::Deny {
        reason: format!("Sandbox does not permit unknown tool '{tool_name}'"),
    }
}

fn detect_unsafe_sandbox_command(cmd: &str) -> Option<String> {
    let lower = cmd.to_lowercase();
    let blocked_patterns = [
        ("rm -rf /", "Blocked root recursive delete in Sandbox mode"),
        ("rm -rf ~", "Blocked home recursive delete in Sandbox mode"),
        ("format ", "Blocked disk formatting command in Sandbox mode"),
        ("diskpart", "Blocked diskpart in Sandbox mode"),
        ("reg delete", "Blocked registry modification in Sandbox mode"),
        ("reg add", "Blocked registry modification in Sandbox mode"),
        ("bcdedit", "Blocked boot configuration edit in Sandbox mode"),
        ("shutdown", "Blocked shutdown command in Sandbox mode"),
        ("stop-computer", "Blocked computer shutdown in Sandbox mode"),
        ("set-executionpolicy", "Blocked execution policy change in Sandbox mode"),
        ("..\\..", "Blocked parent directory traversal in Sandbox mode"),
        ("../..", "Blocked parent directory traversal in Sandbox mode"),
        ("| sh", "Blocked piped remote shell execution in Sandbox mode"),
        ("| bash", "Blocked piped remote shell execution in Sandbox mode"),
        ("| iex", "Blocked Invoke-Expression pipeline in Sandbox mode"),
        ("invoke-expression", "Blocked Invoke-Expression in Sandbox mode"),
    ];
    for (pat, reason) in blocked_patterns {
        if lower.contains(pat) {
            return Some(reason.to_string());
        }
    }
    if (lower.contains("remove-item") || lower.contains("del ") || lower.contains("rmdir"))
        && (lower.contains("c:\\") || lower.contains("c:/"))
    {
        return Some("Blocked absolute drive deletion in Sandbox mode".to_string());
    }
    None
}
