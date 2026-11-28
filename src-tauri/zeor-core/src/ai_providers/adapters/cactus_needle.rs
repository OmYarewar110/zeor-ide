use crate::ai_providers::adapters::{
    ChatMessage, ChatRole, CompletionResponse, ConnectionCheckResult, StreamChunk, ToolCallSpec,
    ToolDefinition,
};
use crate::ai_providers::config::ProviderConfig;
use crate::error::{ZeorError, ZeorResult};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Instant;

const CACTUS_RUNNER_SCRIPT: &str = r#"
import json
import sys
import cactus

TOOLS = [
    {
        "name": "open_url",
        "description": "Open a URL",
        "parameters": {
            "type": "object",
            "properties": {"url": {"type": "string"}},
            "required": ["url"],
        },
    },
    {
        "name": "click_element",
        "description": "Click selector on page",
        "parameters": {
            "type": "object",
            "properties": {"selector": {"type": "string"}},
            "required": ["selector"],
        },
    },
    {
        "name": "type_text",
        "description": "Type text into selector",
        "parameters": {
            "type": "object",
            "properties": {
                "selector": {"type": "string"},
                "text": {"type": "string"},
            },
            "required": ["selector", "text"],
        },
    },
    {
        "name": "inspect_page",
        "description": "Inspect DOM, screenshot, extract text, or eval JS",
        "parameters": {
            "type": "object",
            "properties": {
                "mode": {"type": "string", "enum": ["dom", "screenshot", "extract", "eval"]},
                "expression": {"type": "string"},
            },
            "required": ["mode"],
        },
    },
    {
        "name": "web_search",
        "description": "Search the web",
        "parameters": {
            "type": "object",
            "properties": {
                "query": {"type": "string"},
                "time_range": {"type": "string", "enum": ["day", "week", "month", "year", "all"]},
            },
            "required": ["query"],
        },
    },
]

def main():
    payload = json.load(sys.stdin)
    weights = payload["weights"]
    steps = payload.get("steps", [])
    probe_only = bool(payload.get("probe_only", False))

    agent = cactus.Needle(tools=TOOLS, weights=weights)
    if probe_only:
        print(json.dumps({"ok": True, "weights": weights}))
        return

    res = None
    for idx, step in enumerate(steps):
        txt = step if isinstance(step, str) else json.dumps(step, ensure_ascii=False)
        res = agent.complete(txt[:3500], max_new_tokens=256)
        if idx < len(steps) - 1 and res.get("type") == "respond":
            agent.reset()

    if res is None:
        res = {"type": "respond", "function_calls": [], "reasoning": "", "confidence": None, "decode_tps": 0.0}

    print(json.dumps({
        "type": res.get("type"),
        "function_calls": res.get("function_calls") or [],
        "suppressed_calls": res.get("suppressed_calls") or [],
        "reasoning": res.get("reasoning") or "",
        "confidence": res.get("confidence"),
        "decode_tps": res.get("decode_tps"),
        "error": res.get("error"),
    }, ensure_ascii=False))

if __name__ == "__main__":
    main()
"#;

pub fn find_cactus_python() -> Option<String> {
    let mut candidates: Vec<String> = Vec::new();
    if let Ok(env_py) = std::env::var("ZEOR_CACTUS_PYTHON") {
        if !env_py.trim().is_empty() {
            candidates.push(env_py.trim().to_string());
        }
    }
    if let Some(home) = dirs::home_dir() {
        for rel in [
            ".zeor/cactus-venv/Scripts/python.exe",
            ".zeor/cactus-venv/bin/python",
            ".zeor/vision-venv/Scripts/python.exe",
            ".zeor/vision-venv/bin/python",
        ] {
            let p = home.join(rel);
            if p.is_file() {
                candidates.push(p.to_string_lossy().to_string());
            }
        }
    }
    candidates.push("python3".to_string());
    candidates.push("python".to_string());

    for cand in candidates {
        if cand.contains("WindowsApps") {
            continue;
        }
        let mut cmd = Command::new(&cand);
        cmd.args(["-c", "import cactus; print('OK')"]);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000);
        }
        if let Ok(out) = cmd.output() {
            if out.status.success() && String::from_utf8_lossy(&out.stdout).trim() == "OK" {
                return Some(cand);
            }
        }
    }
    None
}

pub fn detect_cactus_needle_models() -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let Some(home) = dirs::home_dir() else {
        return out;
    };
    let search_dirs = [home.join(".zeor/models"), home.join("Music")];
    let preferred_names = ["needle3-browser.cact", "needle3.cact"];

    for name in preferred_names {
        for dir in &search_dirs {
            let p = dir.join(name);
            if p.is_file() && seen.insert(name.to_string()) {
                out.push(name.to_string());
            }
        }
    }

    for dir in &search_dirs {
        if let Ok(rd) = std::fs::read_dir(dir) {
            for entry in rd.flatten() {
                let path = entry.path();
                if path.extension().and_then(|e| e.to_str()).map(|s| s.eq_ignore_ascii_case("cact")).unwrap_or(false) {
                    if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                        if seen.insert(name.to_string()) {
                            out.push(name.to_string());
                        }
                    }
                }
            }
        }
    }
    out
}

pub fn resolve_needle_weights_path(model_hint: &str) -> ZeorResult<PathBuf> {
    let trimmed = model_hint.trim();
    if !trimmed.is_empty() {
        let direct = PathBuf::from(trimmed);
        if direct.is_file() {
            return Ok(direct);
        }
    }
    if let Some(home) = dirs::home_dir() {
        let search_dirs = [home.join(".zeor/models"), home.join("Music")];
        if !trimmed.is_empty() {
            for dir in &search_dirs {
                let p = dir.join(trimmed);
                if p.is_file() {
                    return Ok(p);
                }
            }
        }
        for name in ["needle3-browser.cact", "needle3.cact"] {
            for dir in &search_dirs {
                let p = dir.join(name);
                if p.is_file() {
                    return Ok(p);
                }
            }
        }
    }
    Err(ZeorError::new(
        "CACTUS_WEIGHTS_NOT_FOUND",
        "No Needle .cact weights found in ~/Music or ~/.zeor/models (expected needle3-browser.cact or needle3.cact).",
        false,
    ))
}

fn invoke_needle_worker(py: &str, payload: &Value) -> ZeorResult<Value> {
    let mut cmd = Command::new(py);
    cmd.args(["-c", CACTUS_RUNNER_SCRIPT])
        .env("CACTUS_TELEMETRY", "0")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let mut child = cmd.spawn().map_err(|e| {
        ZeorError::new("CACTUS_SPAWN_ERR", format!("Failed launching Cactus runtime: {e}"), false)
    })?;
    if let Some(mut stdin) = child.stdin.take() {
        let body = serde_json::to_vec(payload).unwrap_or_default();
        let _ = stdin.write_all(&body);
    }
    let output = child.wait_with_output().map_err(|e| {
        ZeorError::new("CACTUS_WAIT_ERR", format!("Cactus process failed: {e}"), false)
    })?;
    if !output.status.success() {
        let err_txt = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(ZeorError::new(
            "CACTUS_RUNTIME_ERR",
            if err_txt.is_empty() {
                "Cactus runtime exited with non-zero status".to_string()
            } else {
                err_txt.chars().take(500).collect()
            },
            false,
        ));
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let last_json = stdout
        .lines()
        .rev()
        .find(|line| line.trim().starts_with('{'))
        .unwrap_or(stdout.trim());
    serde_json::from_str::<Value>(last_json).map_err(|e| {
        ZeorError::new(
            "CACTUS_PARSE_ERR",
            format!("Invalid JSON returned by Cactus worker: {e} ({stdout})"),
            false,
        )
    })
}

pub async fn check_connection(cfg: &ProviderConfig) -> ZeorResult<ConnectionCheckResult> {
    let model_hint = cfg.model_id.clone();
    tokio::task::spawn_blocking(move || {
        let started = Instant::now();
        let Some(py) = find_cactus_python() else {
            return Ok(ConnectionCheckResult {
                ok: false,
                latency_ms: started.elapsed().as_millis() as u64,
                available_models: detect_cactus_needle_models(),
                message: "Cactus Python runtime not found. Install with `uv pip install cactus-compute` into `~/.zeor/cactus-venv`.".to_string(),
            });
        };
        let weights = match resolve_needle_weights_path(&model_hint) {
            Ok(w) => w,
            Err(err) => {
                return Ok(ConnectionCheckResult {
                    ok: false,
                    latency_ms: started.elapsed().as_millis() as u64,
                    available_models: detect_cactus_needle_models(),
                    message: err.message,
                });
            }
        };
        let payload = json!({
            "weights": weights.to_string_lossy().to_string(),
            "probe_only": true
        });
        match invoke_needle_worker(&py, &payload) {
            Ok(_) => Ok(ConnectionCheckResult {
                ok: true,
                latency_ms: started.elapsed().as_millis() as u64,
                available_models: detect_cactus_needle_models(),
                message: format!("Ready with local Cactus weights: {}", weights.display()),
            }),
            Err(err) => Ok(ConnectionCheckResult {
                ok: false,
                latency_ms: started.elapsed().as_millis() as u64,
                available_models: detect_cactus_needle_models(),
                message: err.message,
            }),
        }
    })
    .await
    .map_err(|e| ZeorError::new("CACTUS_JOIN_ERR", format!("Worker join failed: {e}"), false))?
}

fn translate_needle_call(
    idx: usize,
    raw: &Value,
    active_url: Option<&str>,
) -> Option<ToolCallSpec> {
    let name = raw.get("name").and_then(|v| v.as_str())?;
    let args = raw.get("arguments").cloned().unwrap_or_else(|| json!({}));
    let call_id = format!("needle_call_{idx}");

    match name {
        "open_url" => {
            let url = args.get("url").and_then(|v| v.as_str())?.trim();
            Some(ToolCallSpec {
                id: call_id,
                name: "browser_control".to_string(),
                arguments: json!({ "action": "navigate", "url": url }),
            })
        }
        "click_element" => {
            let selector = args.get("selector").and_then(|v| v.as_str())?.trim();
            // Reject spurious multi-word prose phrases with no CSS selector tokens
            let has_css_sigil = selector.contains('#')
                || selector.contains('.')
                || selector.contains('[')
                || selector.contains('>')
                || selector.contains(':');
            if selector.contains(' ') && !has_css_sigil {
                return None;
            }
            Some(ToolCallSpec {
                id: call_id,
                name: "browser_control".to_string(),
                arguments: json!({ "action": "click", "selector": selector }),
            })
        }
        "type_text" => {
            let selector = args.get("selector").and_then(|v| v.as_str())?.trim();
            let text = args.get("text").and_then(|v| v.as_str()).unwrap_or("");
            Some(ToolCallSpec {
                id: call_id,
                name: "browser_control".to_string(),
                arguments: json!({ "action": "type", "selector": selector, "text": text }),
            })
        }
        "inspect_page" => {
            let mode = args.get("mode").and_then(|v| v.as_str()).unwrap_or("dom");
            if mode == "extract" {
                if let Some(url) = active_url.filter(|u| u.starts_with("http")) {
                    return Some(ToolCallSpec {
                        id: call_id,
                        name: "fetch_webpage".to_string(),
                        arguments: json!({ "url": url, "max_chars": 8000 }),
                    });
                }
                return Some(ToolCallSpec {
                    id: call_id,
                    name: "browser_control".to_string(),
                    arguments: json!({ "action": "dom" }),
                });
            }
            if mode == "eval" {
                let expr = args.get("expression").and_then(|v| v.as_str()).unwrap_or("document.title");
                return Some(ToolCallSpec {
                    id: call_id,
                    name: "browser_control".to_string(),
                    arguments: json!({ "action": "eval", "expression": expr }),
                });
            }
            Some(ToolCallSpec {
                id: call_id,
                name: "browser_control".to_string(),
                arguments: json!({ "action": if mode == "screenshot" { "screenshot" } else { "dom" } }),
            })
        }
        "web_search" => {
            let query = args.get("query").and_then(|v| v.as_str())?.trim();
            let mut out_args = json!({ "query": query });
            if let Some(tr) = args.get("time_range").and_then(|v| v.as_str()) {
                out_args["time_range"] = json!(tr);
            }
            Some(ToolCallSpec {
                id: call_id,
                name: "web_search".to_string(),
                arguments: out_args,
            })
        }
        _ => None,
    }
}

fn find_last_browsed_url(messages: &[ChatMessage]) -> Option<String> {
    for msg in messages.iter().rev() {
        for tc in &msg.tool_calls {
            if let Some(u) = tc.arguments.get("url").and_then(|v| v.as_str()) {
                if u.starts_with("http://") || u.starts_with("https://") {
                    return Some(u.to_string());
                }
            }
        }
    }
    None
}

fn summarize_recent_browser_results(messages: &[ChatMessage]) -> String {
    let mut tool_outputs = Vec::new();
    for msg in messages.iter().rev() {
        if msg.role == ChatRole::User {
            break;
        }
        if msg.role == ChatRole::Tool {
            let label = msg.tool_name.as_deref().unwrap_or("browser");
            let body: String = msg.content.trim().chars().take(1800).collect();
            tool_outputs.push(format!("### `{label}`\n{body}"));
        }
    }
    tool_outputs.reverse();
    if tool_outputs.is_empty() {
        "Needle 3 Web Browser (`needle3-browser.cact`) did not match a website browsing tool call for that message. Ask it to open a URL, click a selector, fill an input, inspect the DOM/screenshot, or search the web — and watch the **AI Browser** tab inside the Code Editor window.".to_string()
    } else {
        format!(
            "Completed web browsing actions via **Needle 3 Web Browser**:\n\n{}",
            tool_outputs.join("\n\n")
        )
    }
}

pub async fn complete_with_tools<F>(
    cfg: &ProviderConfig,
    messages: &[ChatMessage],
    _tools: &[ToolDefinition],
    mut on_chunk: F,
) -> ZeorResult<CompletionResponse>
where
    F: FnMut(StreamChunk<'_>) + Send,
{
    let model_hint = cfg.model_id.clone();
    let msgs = messages.to_vec();

    // Collect the current user request + any tool results after it
    let last_user_idx = msgs
        .iter()
        .rposition(|m| m.role == ChatRole::User)
        .unwrap_or(0);
    let active_url = find_last_browsed_url(&msgs);

    let mut steps: Vec<String> = Vec::new();
    for msg in &msgs[last_user_idx..] {
        match msg.role {
            ChatRole::User => {
                let clean = msg
                    .content
                    .split("\n\n[Open editor file:")
                    .next()
                    .unwrap_or(&msg.content)
                    .trim()
                    .to_string();
                if !clean.is_empty() {
                    steps.push(clean);
                }
            }
            ChatRole::Tool => {
                steps.push(msg.content.chars().take(2500).collect());
            }
            _ => {}
        }
    }

    let has_tool_results_after_user = msgs[last_user_idx..]
        .iter()
        .any(|m| m.role == ChatRole::Tool);

    let result = tokio::task::spawn_blocking(move || -> ZeorResult<Value> {
        let py = find_cactus_python().ok_or_else(|| {
            ZeorError::new(
                "CACTUS_PYTHON_NOT_FOUND",
                "Cactus Python runtime (`cactus-compute`) not found in `~/.zeor/cactus-venv`.",
                false,
            )
        })?;
        let weights = resolve_needle_weights_path(&model_hint)?;
        let payload = json!({
            "weights": weights.to_string_lossy().to_string(),
            "steps": steps,
            "probe_only": false
        });
        invoke_needle_worker(&py, &payload)
    })
    .await
    .map_err(|e| ZeorError::new("CACTUS_JOIN_ERR", format!("Worker join failed: {e}"), false))??;

    if let Some(err) = result.get("error").and_then(|v| v.as_str()) {
        if !err.is_empty() {
            return Err(ZeorError::new("CACTUS_ENGINE_ERR", err.to_string(), true));
        }
    }

    let raw_calls = result
        .get("function_calls")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();

    let mut translated = Vec::new();
    if !has_tool_results_after_user || result.get("type").and_then(|v| v.as_str()) == Some("call") {
        for (idx, raw) in raw_calls.iter().enumerate() {
            if let Some(tc) = translate_needle_call(idx, raw, active_url.as_deref()) {
                translated.push(tc);
            }
        }
    }

    if !translated.is_empty() && !has_tool_results_after_user {
        return Ok(CompletionResponse {
            text: String::new(),
            tool_calls: translated,
            finish_reason: "tool_calls".to_string(),
        });
    }

    let summary = summarize_recent_browser_results(&msgs);
    on_chunk(StreamChunk::Text(&summary));
    Ok(CompletionResponse {
        text: summary,
        tool_calls: Vec::new(),
        finish_reason: "stop".to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translates_needle_browser_calls_to_zeor_browser_tools() {
        let open = translate_needle_call(
            0,
            &json!({"name": "open_url", "arguments": {"url": "https://cactuscompute.com/needle"}}),
            None,
        )
        .expect("open_url translates");
        assert_eq!(open.name, "browser_control");
        assert_eq!(open.arguments["action"], "navigate");
        assert_eq!(open.arguments["url"], "https://cactuscompute.com/needle");

        let click_bad = translate_needle_call(
            1,
            &json!({"name": "click_element", "arguments": {"selector": "clean markdown text"}}),
            None,
        );
        assert!(click_bad.is_none());

        let click_ok = translate_needle_call(
            2,
            &json!({"name": "click_element", "arguments": {"selector": "button.submit"}}),
            None,
        )
        .expect("css selector translates");
        assert_eq!(click_ok.arguments["action"], "click");
        assert_eq!(click_ok.arguments["selector"], "button.submit");

        let extract = translate_needle_call(
            3,
            &json!({"name": "inspect_page", "arguments": {"mode": "extract"}}),
            Some("https://cactuscompute.com/needle"),
        )
        .expect("extract translates");
        assert_eq!(extract.name, "fetch_webpage");
        assert_eq!(extract.arguments["url"], "https://cactuscompute.com/needle");
    }
}
