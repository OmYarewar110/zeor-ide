#[cfg(test)]
mod tests;

use crate::artifacts::decode_base64;
use crate::error::{ZeorError, ZeorResult};
use chrono::{Datelike, Local};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebSearchResult {
    pub title: String,
    pub url: String,
    pub snippet: String,
    pub engine: String,
    pub score: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebPageContent {
    pub url: String,
    pub title: String,
    pub markdown: String,
    pub links: Vec<String>,
}

const DEFAULT_USER_AGENT: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

pub fn build_web_client() -> ZeorResult<Client> {
    Client::builder()
        .user_agent(DEFAULT_USER_AGENT)
        .connect_timeout(Duration::from_secs(8))
        .timeout(Duration::from_secs(14))
        .redirect(reqwest::redirect::Policy::limited(5))
        .build()
        .map_err(|e| ZeorError::new("HTTP_INIT_ERROR", format!("Failed creating web client: {e}"), false))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchTimeRange {
    Day,
    Week,
    Month,
    Year,
    All,
}

impl SearchTimeRange {
    pub fn from_arg(raw: Option<&str>) -> Option<Self> {
        match raw.map(str::trim).map(str::to_ascii_lowercase).as_deref() {
            Some("day" | "d" | "today" | "24h") => Some(Self::Day),
            Some("week" | "w" | "7d") => Some(Self::Week),
            Some("month" | "m" | "30d") => Some(Self::Month),
            Some("year" | "y" | "1y") => Some(Self::Year),
            Some("all" | "any") => Some(Self::All),
            _ => None,
        }
    }

    fn ddg_param(self) -> Option<&'static str> {
        match self {
            Self::Day => Some("d"),
            Self::Week => Some("w"),
            Self::Month => Some("m"),
            Self::Year => Some("y"),
            Self::All => None,
        }
    }

    fn bing_filter_param(self) -> Option<&'static str> {
        match self {
            Self::Day => Some("ex1%3a%22ez1%22"),
            Self::Week => Some("ex1%3a%22ez2%22"),
            Self::Month | Self::Year => Some("ex1%3a%22ez3%22"),
            Self::All => None,
        }
    }

    fn searx_param(self) -> Option<&'static str> {
        match self {
            Self::Day => Some("day"),
            Self::Week => Some("week"),
            Self::Month => Some("month"),
            Self::Year => Some("year"),
            Self::All => None,
        }
    }
}

fn extract_years(text: &str) -> HashSet<i32> {
    let mut years = HashSet::new();
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_digit() {
            let start = i;
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
            if i - start == 4 {
                if let Ok(y) = text[start..i].parse::<i32>() {
                    if (2000..=2099).contains(&y) {
                        years.insert(y);
                    }
                }
            }
        } else {
            i += 1;
        }
    }
    years
}

/// Normalize search query against `current_year` so stale training-cutoff years (e.g. 2024/2025)
/// hallucinated by an agent are replaced with `current_year` unless explicitly demanded by `user_prompt`.
pub fn normalize_current_search_query(
    raw_query: &str,
    user_prompt: Option<&str>,
    explicit_range: Option<&str>,
    current_year: i32,
) -> (String, SearchTimeRange) {
    let demanded_years = user_prompt.map(extract_years).unwrap_or_default();
    let user_demanded_old_year = demanded_years.iter().any(|&y| y < current_year);

    let mut out_tokens: Vec<String> = Vec::new();
    let mut has_current_year = raw_query.contains(&current_year.to_string());
    let mut replaced_stale_year = false;

    for token in raw_query.split_whitespace() {
        let token_years = extract_years(token);
        let stale_in_tok: Option<i32> = token_years
            .iter()
            .copied()
            .find(|&y| (2018..current_year).contains(&y) && !demanded_years.contains(&y));

        if let Some(old_y) = stale_in_tok {
            let old_s = old_y.to_string();
            let cur_s = current_year.to_string();
            replaced_stale_year = true;
            if has_current_year {
                let stripped = token.replace(&old_s, "").trim_matches(|c: char| c == '-' || c == '/' || c == ',').to_string();
                if !stripped.is_empty() && stripped != "(" && stripped != ")" {
                    out_tokens.push(stripped);
                }
            } else {
                has_current_year = true;
                out_tokens.push(token.replace(&old_s, &cur_s));
            }
        } else {
            out_tokens.push(token.to_string());
        }
    }

    let cleaned = if out_tokens.is_empty() {
        raw_query.trim().to_string()
    } else {
        out_tokens.join(" ")
    };

    let inferred_range = if let Some(explicit) = SearchTimeRange::from_arg(explicit_range) {
        explicit
    } else if user_demanded_old_year {
        SearchTimeRange::All
    } else {
        let lower = format!(
            "{} {}",
            cleaned.to_ascii_lowercase(),
            user_prompt.unwrap_or("").to_ascii_lowercase()
        );
        if lower.contains("today") || lower.contains("24h") || lower.contains("breaking") {
            SearchTimeRange::Day
        } else if lower.contains("this week") || lower.contains("past week") {
            SearchTimeRange::Week
        } else if lower.contains("recent")
            || lower.contains("latest")
            || lower.contains("news")
            || lower.contains("current")
            || lower.contains("this month")
            || lower.contains("incidents")
            || lower.contains("attacks")
            || replaced_stale_year
        {
            SearchTimeRange::Month
        } else if has_current_year || lower.contains("this year") {
            SearchTimeRange::Year
        } else {
            SearchTimeRange::All
        }
    };

    (cleaned, inferred_range)
}

/// Real-time multi-engine web search (Bing + DuckDuckGo Lite + Wikipedia + optional SearXNG)
/// fused via Reciprocal Rank Fusion (RRF, k=60) modeled on Wigolo's search pipeline.
pub async fn search_web_realtime(
    client: &Client,
    query: &str,
    max_results: usize,
) -> ZeorResult<Vec<WebSearchResult>> {
    search_web_realtime_with_options(client, query, max_results, None, Some(query)).await
}

pub async fn search_web_realtime_with_options(
    client: &Client,
    query: &str,
    max_results: usize,
    time_range: Option<&str>,
    user_prompt: Option<&str>,
) -> ZeorResult<Vec<WebSearchResult>> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Err(ZeorError::new("INVALID_INPUT", "Search query cannot be empty", false));
    }

    let current_year = Local::now().year();
    let (effective_query, range) =
        normalize_current_search_query(trimmed, user_prompt, time_range, current_year);

    let encoded = url_encode(&effective_query);
    let mut ddg_url = format!("https://lite.duckduckgo.com/lite/?q={encoded}");
    if let Some(df) = range.ddg_param() {
        ddg_url.push_str(&format!("&df={df}"));
    }

    let mut bing_url = format!("https://www.bing.com/search?q={encoded}&mkt=en-US&setlang=en");
    if let Some(bf) = range.bing_filter_param() {
        bing_url.push_str(&format!("&filters={bf}"));
    }

    let wiki_url = format!(
        "https://en.wikipedia.org/w/api.php?action=query&list=search&format=json&utf8=1&srlimit=6&srsearch={encoded}"
    );

    let (ddg_res, bing_res, wiki_res) = tokio::join!(
        fetch_ddg_results(client, &ddg_url),
        fetch_bing_results(client, &bing_url),
        fetch_wikipedia_results(client, &wiki_url),
    );

    let mut engine_lists: Vec<Vec<WebSearchResult>> = Vec::new();
    if let Ok(list) = bing_res {
        if !list.is_empty() {
            engine_lists.push(list);
        }
    }
    if let Ok(list) = ddg_res {
        if !list.is_empty() {
            engine_lists.push(list);
        }
    }
    if let Ok(list) = wiki_res {
        if !list.is_empty() {
            engine_lists.push(list);
        }
    }

    if let Ok(searx_base) = std::env::var("ZEOR_SEARXNG_URL") {
        let base = searx_base.trim().trim_end_matches('/');
        if !base.is_empty() {
            let mut sx_url = format!("{base}/search?q={encoded}&format=json&pageno=1");
            if let Some(tr) = range.searx_param() {
                sx_url.push_str(&format!("&time_range={tr}"));
            }
            if let Ok(list) = fetch_searxng_results(client, &sx_url).await {
                if !list.is_empty() {
                    engine_lists.push(list);
                }
            }
        }
    }

    let fresh_year = if range != SearchTimeRange::All {
        Some(current_year)
    } else {
        None
    };

    Ok(fuse_rrf_with_freshness(
        engine_lists,
        max_results.clamp(1, 20),
        fresh_year,
    ))
}

/// Fetch a live webpage using D4Vinci/Scrapling (TLS-impersonating `Fetcher` + automatic
/// `StealthyFetcher` escalation for Cloudflare/JS pages) with clean Markdown extraction
/// and seamless `reqwest` fallback for local URLs or offline runtimes.
pub async fn fetch_webpage_markdown(
    client: &Client,
    url: &str,
    max_chars: usize,
) -> ZeorResult<WebPageContent> {
    let trimmed = url.trim();
    if !trimmed.starts_with("http://") && !trimmed.starts_with("https://") {
        return Err(ZeorError::new(
            "INVALID_URL",
            "URL must start with http:// or https://",
            false,
        ));
    }

    let safe_max = max_chars.clamp(400, 40_000);

    if !is_loopback_url(trimmed) {
        if let Some(python_exe) = find_scrapling_python() {
            match fetch_via_scrapling(&python_exe, trimmed, safe_max).await {
                Ok(page) if !page.markdown.trim().is_empty() => return Ok(page),
                Ok(_) => {}
                Err(scrapling_err) => {
                    // Try reqwest fallback before failing; preserve Scrapling error if reqwest also gets blocked.
                    if let Ok(fallback) = fetch_via_reqwest(client, trimmed, safe_max).await {
                        if !fallback.markdown.trim().is_empty() {
                            return Ok(fallback);
                        }
                    }
                    return Err(scrapling_err);
                }
            }
        }
    }

    fetch_via_reqwest(client, trimmed, safe_max).await
}

fn is_loopback_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    lower.starts_with("http://127.0.0.1")
        || lower.starts_with("http://localhost")
        || lower.starts_with("http://[::1]")
        || lower.starts_with("https://127.0.0.1")
        || lower.starts_with("https://localhost")
}

pub fn find_scrapling_python() -> Option<PathBuf> {
    if let Ok(custom) = std::env::var("ZEOR_SCRAPLING_PYTHON") {
        let trimmed = custom.trim();
        if trimmed.eq_ignore_ascii_case("off") || trimmed.is_empty() {
            return None;
        }
        let p = PathBuf::from(trimmed);
        if p.exists() {
            return Some(p);
        }
    }

    #[cfg(windows)]
    {
        if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
            let venv_py = PathBuf::from(local_app_data)
                .join("ZeorIde")
                .join("scrapling-venv")
                .join("Scripts")
                .join("python.exe");
            if venv_py.exists() {
                return Some(venv_py);
            }
        }
    }

    #[cfg(not(windows))]
    {
        if let Ok(home) = std::env::var("HOME") {
            let venv_py = PathBuf::from(home)
                .join(".local")
                .join("share")
                .join("zeor-ide")
                .join("scrapling-venv")
                .join("bin")
                .join("python");
            if venv_py.exists() {
                return Some(venv_py);
            }
        }
    }

    None
}

const SCRAPLING_FETCH_PY: &str = r#"
import json
import logging
import re
import sys
from urllib.parse import urljoin

logging.disable(logging.CRITICAL)

from scrapling.fetchers import Fetcher, StealthyFetcher
from scrapling.core.shell import Convertor

MARKER = "__ZEOR_SCRAPLING_RESULT__"

def extract_markdown_and_meta(resp):
    title = ""
    try:
        t = resp.css("title::text").get()
        if t:
            title = " ".join(str(t).split()).strip()
    except Exception:
        pass

    ctype = ""
    try:
        for k, v in (getattr(resp, "headers", None) or {}).items():
            if str(k).lower() == "content-type":
                ctype = str(v).lower()
                break
    except Exception:
        pass

    raw_text = ""
    try:
        raw_text = resp.body.decode("utf-8", errors="replace") if isinstance(resp.body, (bytes, bytearray)) else str(getattr(resp, "html_content", "") or "")
    except Exception:
        raw_text = str(getattr(resp, "html_content", "") or "")

    if "json" in ctype or "text/plain" in ctype or "markdown" in ctype:
        return title or resp.url, raw_text, []

    md = ""
    try:
        chunks = [c for c in Convertor._extract_content(resp, extraction_type="markdown", main_content_only=True) if c]
        md = "\n\n".join(chunks).strip()
    except Exception:
        md = ""

    if not md:
        try:
            md = " ".join(resp.get_all_text(strip=True, ignore_tags=("script", "style", "noscript", "svg")).split())
        except Exception:
            md = ""

    md = re.sub(r"\n{3,}", "\n\n", md).strip()

    links = []
    seen = set()
    try:
        for href in resp.css("a::attr(href)").getall():
            abs_u = urljoin(resp.url, str(href).strip())
            if abs_u.startswith(("http://", "https://")) and abs_u not in seen:
                seen.add(abs_u)
                links.append(abs_u)
                if len(links) >= 25:
                    break
    except Exception:
        pass

    return title or resp.url, md, links

def needs_stealth(status, raw_html, md):
    if status in (401, 403, 429, 503):
        return True
    low = (raw_html or "")[:12000].lower()
    markers = (
        "just a moment",
        "attention required",
        "cf-browser-verification",
        "enable javascript and cookies",
        "please verify you are human",
        "checking your browser",
        "_cf_chl_opt",
    )
    if any(m in low for m in markers):
        return True
    if "<html" in low and "<body" in low and len(md.strip()) < 140:
        return True
    return False

def run(url, max_chars):
    resp = None
    last_err = None
    try:
        resp = Fetcher.get(
            url,
            impersonate="chrome",
            stealthy_headers=True,
            timeout=12,
            retries=1,
            follow_redirects="safe",
        )
    except Exception as exc:
        last_err = str(exc)

    title = url
    md = ""
    links = []
    raw_html = ""
    status = 0

    if resp is not None:
        status = int(getattr(resp, "status", 200) or 200)
        raw_html = str(getattr(resp, "html_content", "") or "")
        title, md, links = extract_markdown_and_meta(resp)

    if resp is None or needs_stealth(status, raw_html, md):
        stealth_resp = None
        for use_real_chrome in (True, False):
            try:
                stealth_resp = StealthyFetcher.fetch(
                    url,
                    headless=True,
                    real_chrome=use_real_chrome,
                    solve_cloudflare=True,
                    network_idle=True,
                    block_ads=True,
                    disable_resources=True,
                    timeout=20000,
                )
                break
            except Exception as exc:
                last_err = str(exc)
        if stealth_resp is not None:
            resp = stealth_resp
            status = int(getattr(resp, "status", 200) or 200)
            title, md, links = extract_markdown_and_meta(resp)

    if resp is None:
        print(MARKER + json.dumps({"ok": False, "error": last_err or "Scrapling fetch failed"}))
        return

    if status >= 400 and len(md.strip()) < 80:
        print(MARKER + json.dumps({"ok": False, "error": f"HTTP {status} fetching {resp.url}"}))
        return

    payload = {
        "ok": True,
        "url": str(getattr(resp, "url", url)),
        "title": title,
        "markdown": md[:max_chars],
        "links": links,
    }
    print(MARKER + json.dumps(payload, ensure_ascii=False))

if __name__ == "__main__":
    target_url = sys.argv[1]
    limit = int(sys.argv[2]) if len(sys.argv) > 2 else 12000
    run(target_url, limit)
"#;

async fn fetch_via_scrapling(
    python_exe: &PathBuf,
    url: &str,
    max_chars: usize,
) -> ZeorResult<WebPageContent> {
    let mut cmd = Command::new(python_exe);
    cmd.args(["-c", SCRAPLING_FETCH_PY, url, &max_chars.to_string()])
        .env("PYTHONIOENCODING", "utf-8")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    #[cfg(windows)]
    {
        cmd.creation_flags(0x0800_0000);
    }

    let output = tokio::time::timeout(Duration::from_secs(30), cmd.output())
        .await
        .map_err(|_| {
            ZeorError::new(
                "WEB_FETCH_TIMEOUT",
                format!("Scrapling timed out fetching '{url}'"),
                true,
            )
        })?
        .map_err(|e| {
            ZeorError::new(
                "SCRAPLING_EXEC_ERROR",
                format!("Failed running Scrapling: {e}"),
                false,
            )
        })?;

    let stdout = String::from_utf8_lossy(&output.stdout);
    let marker = "__ZEOR_SCRAPLING_RESULT__";
    let json_line = stdout
        .lines()
        .rev()
        .find_map(|line| line.split_once(marker).map(|(_, rest)| rest))
        .ok_or_else(|| {
            let err_tail: String = String::from_utf8_lossy(&output.stderr)
                .chars()
                .take(240)
                .collect();
            ZeorError::new(
                "WEB_FETCH_ERROR",
                format!("Scrapling produced no output for '{url}': {err_tail}"),
                true,
            )
        })?;

    let val: Value = serde_json::from_str(json_line).map_err(|e| {
        ZeorError::new(
            "PARSE_ERROR",
            format!("Invalid Scrapling JSON response: {e}"),
            false,
        )
    })?;

    if !val.get("ok").and_then(|v| v.as_bool()).unwrap_or(false) {
        let msg = val
            .get("error")
            .and_then(|v| v.as_str())
            .unwrap_or("Scrapling fetch failed");
        return Err(ZeorError::new("WEB_FETCH_ERROR", msg, true));
    }

    let final_url = val
        .get("url")
        .and_then(|v| v.as_str())
        .unwrap_or(url)
        .to_string();
    let title = val
        .get("title")
        .and_then(|v| v.as_str())
        .unwrap_or(&final_url)
        .to_string();
    let markdown = val
        .get("markdown")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let links = val
        .get("links")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_str().map(ToString::to_string))
                .collect()
        })
        .unwrap_or_default();

    Ok(WebPageContent {
        url: final_url,
        title,
        markdown,
        links,
    })
}

async fn fetch_via_reqwest(
    client: &Client,
    trimmed: &str,
    max_chars: usize,
) -> ZeorResult<WebPageContent> {
    let resp = client
        .get(trimmed)
        .header("Accept", "text/html,application/xhtml+xml,text/plain,application/json;q=0.9,*/*;q=0.8")
        .header("Accept-Language", "en-US,en;q=0.9")
        .header("Sec-Fetch-Dest", "document")
        .header("Sec-Fetch-Mode", "navigate")
        .header("Sec-Fetch-Site", "none")
        .header("Upgrade-Insecure-Requests", "1")
        .send()
        .await
        .map_err(|e| ZeorError::new("NETWORK_ERROR", format!("Failed fetching '{trimmed}': {e}"), true))?;

    let final_url = resp.url().to_string();
    let status = resp.status();
    if !status.is_success() {
        return Err(ZeorError::new(
            "WEB_FETCH_ERROR",
            format!("HTTP {} fetching '{final_url}'", status.as_u16()),
            status.as_u16() >= 500 || status.as_u16() == 403 || status.as_u16() == 429,
        ));
    }

    let content_type = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();

    let raw_body = resp.text().await.map_err(|e| {
        ZeorError::new("STREAM_ERROR", format!("Failed reading webpage body: {e}"), true)
    })?;
    let bounded: String = raw_body.chars().take(400_000).collect();

    if content_type.contains("json") || content_type.contains("text/plain") || content_type.contains("markdown") {
        let md: String = bounded.chars().take(max_chars).collect();
        return Ok(WebPageContent {
            url: final_url.clone(),
            title: final_url,
            markdown: md,
            links: Vec::new(),
        });
    }

    let title = extract_html_title(&bounded).unwrap_or_else(|| final_url.clone());
    let links = extract_links(&bounded, &final_url);
    let markdown = html_to_clean_markdown(&bounded, max_chars);

    Ok(WebPageContent {
        url: final_url,
        title,
        markdown,
        links,
    })
}

async fn fetch_ddg_results(client: &Client, url: &str) -> ZeorResult<Vec<WebSearchResult>> {
    let resp = client
        .get(url)
        .header("Accept-Language", "en-US,en;q=0.9")
        .send()
        .await
        .map_err(|e| ZeorError::new("NETWORK_ERROR", format!("DDG error: {e}"), true))?;
    if !resp.status().is_success() || resp.status().as_u16() == 202 {
        return Err(ZeorError::new("SEARCH_BLOCKED", "DDG unavailable", true));
    }
    let html = resp.text().await.unwrap_or_default();
    Ok(parse_ddg_lite_html(&html, 10))
}

async fn fetch_bing_results(client: &Client, url: &str) -> ZeorResult<Vec<WebSearchResult>> {
    let resp = client
        .get(url)
        .header("Accept-Language", "en-US,en;q=0.9")
        .send()
        .await
        .map_err(|e| ZeorError::new("NETWORK_ERROR", format!("Bing error: {e}"), true))?;
    if !resp.status().is_success() {
        return Err(ZeorError::new("SEARCH_BLOCKED", "Bing unavailable", true));
    }
    let html = resp.text().await.unwrap_or_default();
    Ok(parse_bing_html(&html, 10))
}

async fn fetch_wikipedia_results(client: &Client, url: &str) -> ZeorResult<Vec<WebSearchResult>> {
    let resp = client
        .get(url)
        .header("Accept", "application/json")
        .send()
        .await
        .map_err(|e| ZeorError::new("NETWORK_ERROR", format!("Wiki error: {e}"), true))?;
    if !resp.status().is_success() {
        return Err(ZeorError::new("SEARCH_ERROR", "Wikipedia unavailable", true));
    }
    let val: Value = resp
        .json()
        .await
        .map_err(|e| ZeorError::new("PARSE_ERROR", format!("Invalid Wiki JSON: {e}"), false))?;

    let hits = val
        .get("query")
        .and_then(|q| q.get("search"))
        .and_then(|s| s.as_array())
        .cloned()
        .unwrap_or_default();

    let total = hits.len().max(1);
    Ok(hits
        .into_iter()
        .enumerate()
        .filter_map(|(idx, item)| {
            let title = item.get("title")?.as_str()?.trim().to_string();
            let raw_snip = item.get("snippet").and_then(|s| s.as_str()).unwrap_or("");
            let snippet = decode_html_entities(&strip_all_tags(raw_snip));
            let slug = title.replace(' ', "_");
            Some(WebSearchResult {
                title,
                url: format!("https://en.wikipedia.org/wiki/{}", url_encode(&slug)),
                snippet,
                engine: "wikipedia".to_string(),
                score: 1.0 - (idx as f32 / total as f32),
            })
        })
        .collect())
}

async fn fetch_searxng_results(client: &Client, url: &str) -> ZeorResult<Vec<WebSearchResult>> {
    let resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| ZeorError::new("NETWORK_ERROR", format!("SearXNG error: {e}"), true))?;
    if !resp.status().is_success() {
        return Err(ZeorError::new("SEARCH_ERROR", "SearXNG returned HTTP error", true));
    }
    let val: Value = resp
        .json()
        .await
        .map_err(|e| ZeorError::new("PARSE_ERROR", format!("Invalid SearXNG JSON: {e}"), false))?;
    let arr = val
        .get("results")
        .and_then(|r| r.as_array())
        .cloned()
        .unwrap_or_default();
    let total = arr.len().max(1);
    Ok(arr
        .into_iter()
        .enumerate()
        .filter_map(|(i, r)| {
            let title = r.get("title")?.as_str()?.trim().to_string();
            let url = r.get("url")?.as_str()?.trim().to_string();
            let snippet = r.get("content").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
            Some(WebSearchResult {
                title,
                url,
                snippet,
                engine: "searxng".to_string(),
                score: 1.0 - (i as f32 / total as f32),
            })
        })
        .collect())
}

pub fn parse_ddg_lite_html(html: &str, max_results: usize) -> Vec<WebSearchResult> {
    let mut urls_titles: Vec<(String, String)> = Vec::new();
    let mut rest = html;
    while let Some(a_idx) = rest.find("class=\"result-link\"") {
        let segment_start = rest[..a_idx].rfind('<').unwrap_or(a_idx);
        let tag_slice = &rest[segment_start..];
        let Some(tag_end) = tag_slice.find("</a>") else {
            break;
        };
        let full_anchor = &tag_slice[..tag_end + 4];
        if let Some(href) = extract_attr(full_anchor, "href") {
            let inner = full_anchor
                .find('>')
                .map(|gt| &full_anchor[gt + 1..full_anchor.len() - 4])
                .unwrap_or("");
            let title = decode_html_entities(&strip_all_tags(inner));
            let clean_url = unwrap_ddg_redirect(&href);
            if !title.is_empty() && clean_url.starts_with("http") {
                urls_titles.push((clean_url, title));
            }
        }
        rest = &tag_slice[tag_end + 4..];
        if urls_titles.len() >= max_results {
            break;
        }
    }

    let mut snippets: Vec<String> = Vec::new();
    let mut s_rest = html;
    while let Some(sn_idx) = s_rest.find("class='result-snippet'")
        .or_else(|| s_rest.find("class=\"result-snippet\""))
    {
        let after = &s_rest[sn_idx..];
        let Some(gt) = after.find('>') else {
            break;
        };
        let body = &after[gt + 1..];
        let end = body.find("</td>").or_else(|| body.find("</div")).unwrap_or(body.len());
        snippets.push(decode_html_entities(&strip_all_tags(&body[..end])));
        s_rest = &body[end..];
        if snippets.len() >= max_results {
            break;
        }
    }

    let total = urls_titles.len().max(1);
    urls_titles
        .into_iter()
        .enumerate()
        .map(|(i, (url, title))| WebSearchResult {
            title,
            url,
            snippet: snippets.get(i).cloned().unwrap_or_default(),
            engine: "duckduckgo".to_string(),
            score: 1.0 - (i as f32 / total as f32),
        })
        .collect()
}

pub fn parse_bing_html(html: &str, max_results: usize) -> Vec<WebSearchResult> {
    let mut out = Vec::new();
    let mut rest = html;
    while let Some(li_idx) = rest.find("<li class=\"b_algo\"") {
        let block = &rest[li_idx..];
        let end = block.find("</li>").unwrap_or_else(|| block.len().min(6_000));
        let card = &block[..end];

        if let Some(h2_start) = card.find("<h2") {
            let h2_slice = &card[h2_start..];
            if let Some(h2_end) = h2_slice.find("</h2>") {
                let h2_html = &h2_slice[..h2_end];
                if let Some(raw_href) = extract_attr(h2_html, "href") {
                    let href = decode_bing_tracker_url(&decode_html_entities(&raw_href));
                    let title = decode_html_entities(&strip_all_tags(h2_html));
                    let snippet = extract_bing_snippet(card);
                    if href.starts_with("http") && !title.is_empty() {
                        out.push(WebSearchResult {
                            title,
                            url: href,
                            snippet,
                            engine: "bing".to_string(),
                            score: 1.0,
                        });
                    }
                }
            }
        }

        rest = &block[end..];
        if out.len() >= max_results {
            break;
        }
    }

    let total = out.len().max(1);
    for (i, r) in out.iter_mut().enumerate() {
        r.score = 1.0 - (i as f32 / total as f32);
    }
    out
}

fn extract_bing_snippet(card: &str) -> String {
    if let Some(p_start) = card.find("<p") {
        let after = &card[p_start..];
        if let Some(gt) = after.find('>') {
            let body = &after[gt + 1..];
            let end = body.find("</p>").unwrap_or_else(|| body.len().min(600));
            return decode_html_entities(&strip_all_tags(&body[..end]));
        }
    }
    String::new()
}

/// RRF merge (k=60) + URL normalization & deduplication modeled on Wigolo's search/rrf.ts.
pub fn fuse_rrf(lists: Vec<Vec<WebSearchResult>>, max_results: usize) -> Vec<WebSearchResult> {
    fuse_rrf_with_freshness(lists, max_results, None)
}

pub fn fuse_rrf_with_freshness(
    lists: Vec<Vec<WebSearchResult>>,
    max_results: usize,
    fresh_year: Option<i32>,
) -> Vec<WebSearchResult> {
    let k = 60.0f32;
    let mut scores: HashMap<String, f32> = HashMap::new();
    let mut best_entry: HashMap<String, WebSearchResult> = HashMap::new();

    for list in lists {
        let mut seen_in_list = HashSet::new();
        for (rank_zero, item) in list.into_iter().enumerate() {
            let canonical = item.url.trim_end_matches('/').to_string();
            if !seen_in_list.insert(canonical.clone()) {
                continue;
            }
            let rrf = 1.0 / (k + (rank_zero as f32 + 1.0));
            *scores.entry(canonical.clone()).or_insert(0.0) += rrf;

            best_entry
                .entry(canonical)
                .and_modify(|existing| {
                    if existing.snippet.len() < item.snippet.len() {
                        existing.snippet = item.snippet.clone();
                    }
                    if !existing.engine.contains(&item.engine) {
                        existing.engine = format!("{},{}", existing.engine, item.engine);
                    }
                })
                .or_insert(item);
        }
    }

    let mut merged: Vec<WebSearchResult> = best_entry
        .into_iter()
        .map(|(canon, mut item)| {
            let mut score = *scores.get(&canon).unwrap_or(&0.0);
            if let Some(cur_year) = fresh_year {
                let cur_str = cur_year.to_string();
                let combined = format!("{} {} {}", item.title, item.snippet, item.url);
                let title_url = format!("{} {}", item.title, item.url);
                if combined.contains(&cur_str) {
                    score += 0.008;
                } else if extract_years(&title_url)
                    .into_iter()
                    .any(|y| (2018..cur_year).contains(&y))
                {
                    score -= 0.006;
                }
            }
            item.score = score;
            item
        })
        .collect();

    merged.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(b.snippet.len().cmp(&a.snippet.len()))
    });
    merged.truncate(max_results);
    merged
}

pub fn unwrap_ddg_redirect(input: &str) -> String {
    let candidate = if input.starts_with("//") {
        format!("https:{input}")
    } else {
        input.to_string()
    };
    if let Some(pos) = candidate.find("uddg=") {
        let rest = &candidate[pos + 5..];
        let raw_val = rest.split('&').next().unwrap_or(rest);
        let decoded = url_decode(raw_val);
        if decoded.starts_with("http://") || decoded.starts_with("https://") {
            return decoded;
        }
    }
    candidate
}

pub fn decode_bing_tracker_url(href: &str) -> String {
    if !href.contains("bing.com/ck/a") {
        return href.to_string();
    }
    let Some(u_pos) = href.find("&u=").or_else(|| href.find("?u=")) else {
        return href.to_string();
    };
    let rest = &href[u_pos + 3..];
    let encoded = rest.split('&').next().unwrap_or("");
    if encoded.len() <= 2 {
        return href.to_string();
    }
    // Skip Bing's 2-char prefix (typically "a1") and convert URL-safe base64 to standard base64
    let std_b64 = encoded[2..].replace('-', "+").replace('_', "/");
    if let Some(bytes) = decode_base64(&std_b64) {
        if let Ok(decoded) = String::from_utf8(bytes) {
            if decoded.starts_with("http://") || decoded.starts_with("https://") {
                return decoded;
            }
        }
    }
    href.to_string()
}

pub fn html_to_clean_markdown(html: &str, max_chars: usize) -> String {
    let cleaned = strip_blocks(html, &["script", "style", "noscript", "svg", "nav", "footer"]);
    let mut with_breaks = cleaned;
    for tag in ["</p>", "</div>", "</h1>", "</h2>", "</h3>", "</h4>", "</li>", "<br>", "<br/>", "<br />", "</pre>", "</tr>"] {
        with_breaks = replace_ci(&with_breaks, tag, "\n");
    }
    for tag in ["<h1", "<h2", "<h3", "<h4"] {
        let prefix = match tag {
            "<h1" => "\n# ",
            "<h2" => "\n## ",
            "<h3" => "\n### ",
            _ => "\n#### ",
        };
        with_breaks = replace_ci(&with_breaks, tag, prefix);
    }
    with_breaks = replace_ci(&with_breaks, "<li", "\n- <li");

    let text = decode_html_entities(&strip_all_tags(&with_breaks));
    let mut out = String::new();
    let mut blank_run = 0usize;
    for line in text.lines() {
        let compact = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if compact.is_empty() {
            blank_run += 1;
            if blank_run <= 1 && !out.is_empty() {
                out.push('\n');
            }
        } else {
            blank_run = 0;
            out.push_str(&compact);
            out.push('\n');
        }
        if out.len() >= max_chars {
            break;
        }
    }
    out.chars().take(max_chars).collect::<String>().trim().to_string()
}

fn extract_html_title(html: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let start = lower.find("<title")?;
    let after = &html[start..];
    let gt = after.find('>')?;
    let end = lower[start + gt + 1..].find("</title>")?;
    let title = decode_html_entities(after[gt + 1..gt + 1 + end].trim());
    if title.is_empty() {
        None
    } else {
        Some(title)
    }
}

fn extract_links(html: &str, base_url: &str) -> Vec<String> {
    let mut links = Vec::new();
    let mut seen = HashSet::new();
    let mut rest = html;
    let origin = base_url
        .split("://")
        .nth(1)
        .and_then(|s| s.split('/').next())
        .map(|host| {
            let scheme = base_url.split("://").next().unwrap_or("https");
            format!("{scheme}://{host}")
        });

    while let Some(idx) = rest.find("<a ") {
        let slice = &rest[idx..];
        let tag_end = slice.find('>').unwrap_or_else(|| slice.len().min(300));
        let tag = &slice[..tag_end];
        if let Some(href) = extract_attr(tag, "href") {
            let resolved = if href.starts_with("http://") || href.starts_with("https://") {
                Some(href)
            } else if href.starts_with('/') && !href.starts_with("//") {
                origin.as_ref().map(|o| format!("{o}{href}"))
            } else {
                None
            };
            if let Some(full) = resolved {
                if seen.insert(full.clone()) {
                    links.push(full);
                }
            }
        }
        rest = &slice[tag_end..];
        if links.len() >= 25 {
            break;
        }
    }
    links
}

fn extract_attr(tag: &str, attr_name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    for quote in ['"', '\''] {
        let needle = format!("{attr_name}={quote}");
        if let Some(pos) = lower.find(&needle) {
            let start = pos + needle.len();
            if let Some(end) = tag[start..].find(quote) {
                return Some(tag[start..start + end].to_string());
            }
        }
    }
    None
}

fn strip_blocks(html: &str, tags: &[&str]) -> String {
    let mut cur = html.to_string();
    for tag in tags {
        let open_pat = format!("<{tag}");
        let close_pat = format!("</{tag}>");
        loop {
            let lower = cur.to_ascii_lowercase();
            let Some(start) = lower.find(&open_pat) else {
                break;
            };
            let end = lower[start..]
                .find(&close_pat)
                .map(|rel| start + rel + close_pat.len())
                .unwrap_or(cur.len());
            cur.replace_range(start..end, " ");
        }
    }
    cur
}

fn strip_all_tags(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut in_tag = false;
    for ch in html.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out
}

fn replace_ci(haystack: &str, needle: &str, replacement: &str) -> String {
    let lower = haystack.to_ascii_lowercase();
    let needle_l = needle.to_ascii_lowercase();
    let mut out = String::with_capacity(haystack.len());
    let mut cursor = 0usize;
    while let Some(rel) = lower[cursor..].find(&needle_l) {
        out.push_str(&haystack[cursor..cursor + rel]);
        out.push_str(replacement);
        cursor += rel + needle_l.len();
    }
    out.push_str(&haystack[cursor..]);
    out
}

fn decode_html_entities(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&#x27;", "'")
        .replace("&nbsp;", " ")
        .replace("&mdash;", "—")
        .replace("&ndash;", "–")
}

pub fn url_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for b in input.as_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*b as char);
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn url_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex_str) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex_str, 16) {
                    out.push(val);
                    i += 3;
                    continue;
                }
            }
        } else if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}
