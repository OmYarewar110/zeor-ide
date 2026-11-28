use crate::error::{ZeorError, ZeorResult};
use ignore::WalkBuilder;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchMatch {
    pub path: String,
    pub line: usize,
    pub text: String,
}

pub fn search_workspace(
    workspace_root: &Path,
    query: &str,
    max_results: usize,
) -> ZeorResult<Vec<SearchMatch>> {
    let needle = query.trim();
    if needle.is_empty() {
        return Err(ZeorError::new("VALIDATION_ERROR", "Search query cannot be empty", false));
    }
    let root = fs::canonicalize(workspace_root).map_err(|e| {
        ZeorError::new("WORKSPACE_INVALID", format!("Invalid workspace root: {e}"), false)
    })?;
    let needle_lower = needle.to_lowercase();
    let mut matches = Vec::new();

    for entry in WalkBuilder::new(&root).hidden(false).require_git(false).build().flatten() {
        if matches.len() >= max_results {
            break;
        }
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        if path
            .components()
            .any(|c| c.as_os_str() == ".git" || c.as_os_str() == "node_modules" || c.as_os_str() == "target")
        {
            continue;
        }
        let Ok(bytes) = fs::read(path) else { continue };
        if bytes.len() > 1_048_576 || bytes.iter().take(4096).any(|&b| b == 0) {
            continue;
        }
        let Ok(content) = std::str::from_utf8(&bytes) else { continue };
        let rel = path
            .strip_prefix(&root)
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/");

        for (idx, line) in content.lines().enumerate() {
            if line.to_lowercase().contains(&needle_lower) {
                matches.push(SearchMatch {
                    path: rel.clone(),
                    line: idx + 1,
                    text: line.chars().take(220).collect(),
                });
                if matches.len() >= max_results {
                    break;
                }
            }
        }
    }

    Ok(matches)
}
