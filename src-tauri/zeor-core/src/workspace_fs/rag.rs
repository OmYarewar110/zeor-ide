use ignore::WalkBuilder;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

#[derive(Debug, Clone)]
pub struct WorkspaceChunk {
    pub path: String,
    pub start_line: usize,
    pub end_line: usize,
    pub snippet: String,
    pub score: f32,
}

pub fn retrieve_workspace_context(
    root: &Path,
    query: &str,
    active_file: Option<&str>,
    max_chunks: usize,
) -> Vec<WorkspaceChunk> {
    let q_tokens = tokenize_code_terms(query);
    if q_tokens.is_empty() && active_file.is_none() {
        return Vec::new();
    }

    let mut q_set: HashSet<String> = q_tokens.into_iter().collect();
    if let Some(af) = active_file {
        for tok in tokenize_code_terms(af) {
            q_set.insert(tok);
        }
    }
    if q_set.is_empty() {
        return Vec::new();
    }

    let walker = WalkBuilder::new(root)
        .hidden(false)
        .git_ignore(true)
        .git_global(true)
        .git_exclude(true)
        .require_git(false)
        .filter_entry(|entry| {
            let name = entry.file_name().to_string_lossy();
            !matches!(
                name.as_ref(),
                ".git" | "node_modules" | "target" | "dist" | "build" | ".next" | ".venv" | "venv"
            )
        })
        .build();

    let mut raw_chunks: Vec<(String, usize, usize, String, Vec<String>)> = Vec::new();
    let mut df: HashMap<String, usize> = HashMap::new();
    let mut files_visited = 0usize;

    for result in walker.flatten() {
        if files_visited >= 300 || raw_chunks.len() >= 2_500 {
            break;
        }
        let path = result.path();
        if !path.is_file() {
            continue;
        }
        let rel = path
            .strip_prefix(root)
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/");

        if is_skipped_rag_file(&rel) {
            continue;
        }
        let Ok(meta) = fs::metadata(path) else {
            continue;
        };
        if meta.len() == 0 || meta.len() > 128 * 1024 {
            continue;
        }
        let Ok(bytes) = fs::read(path) else {
            continue;
        };
        if bytes.iter().take(512).any(|&b| b == 0) {
            continue;
        }
        let Ok(text) = String::from_utf8(bytes) else {
            continue;
        };

        files_visited += 1;
        let lines: Vec<&str> = text.lines().collect();
        if lines.is_empty() {
            continue;
        }

        const CHUNK_LINES: usize = 32;
        const STRIDE: usize = 24;
        let mut start = 0usize;
        while start < lines.len() {
            let end = (start + CHUNK_LINES).min(lines.len());
            let body = lines[start..end].join("\n");
            let trimmed = body.trim();
            if !trimmed.is_empty() {
                let mut tokens = tokenize_code_terms(&rel);
                tokens.extend(tokenize_code_terms(trimmed));
                let unique: HashSet<&String> = tokens.iter().collect();
                for u in unique {
                    *df.entry(u.clone()).or_insert(0) += 1;
                }
                raw_chunks.push((rel.clone(), start + 1, end, trimmed.to_string(), tokens));
            }
            if end == lines.len() {
                break;
            }
            start += STRIDE;
        }
    }

    if raw_chunks.is_empty() {
        return Vec::new();
    }

    let n_docs = raw_chunks.len() as f32;
    let avg_dl = (raw_chunks.iter().map(|c| c.4.len()).sum::<usize>() as f32 / n_docs).max(1.0);
    let active_norm = active_file.map(|s| s.replace('\\', "/"));

    let mut scored = Vec::new();
    for (rel, start_line, end_line, snippet, tokens) in raw_chunks {
        let mut tf: HashMap<&str, usize> = HashMap::new();
        for tok in &tokens {
            *tf.entry(tok.as_str()).or_insert(0) += 1;
        }

        let dl = tokens.len() as f32;
        let k1 = 1.5f32;
        let b = 0.75f32;
        let mut score = 0.0f32;
        let mut hits = 0usize;

        for q in &q_set {
            let Some(&freq) = tf.get(q.as_str()) else {
                continue;
            };
            hits += 1;
            let doc_freq = *df.get(q).unwrap_or(&0) as f32;
            let idf = ((n_docs - doc_freq + 0.5) / (doc_freq + 0.5) + 1.0).ln().max(0.2);
            let f = freq as f32;
            let bm25_tf = (f * (k1 + 1.0)) / (f + k1 * (1.0 - b + b * (dl / avg_dl)));
            score += idf * bm25_tf;
        }

        if hits == 0 {
            continue;
        }
        if active_norm.as_deref() == Some(rel.as_str()) {
            score += 2.2;
        }

        let capped_snippet: String = snippet.chars().take(950).collect();
        scored.push(WorkspaceChunk {
            path: rel,
            start_line,
            end_line,
            snippet: capped_snippet,
            score,
        });
    }

    scored.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(a.path.cmp(&b.path))
    });
    scored.truncate(max_chunks);
    scored
}

pub fn format_workspace_rag_block(chunks: &[WorkspaceChunk]) -> String {
    if chunks.is_empty() {
        return String::new();
    }
    let mut out = String::from("Relevant Workspace Context:\n");
    for chunk in chunks {
        out.push_str(&format!(
            "--- {}:L{}-L{} ---\n{}\n",
            chunk.path, chunk.start_line, chunk.end_line, chunk.snippet
        ));
    }
    out
}

fn is_skipped_rag_file(rel: &str) -> bool {
    let lower = rel.to_ascii_lowercase();
    lower.ends_with(".lock")
        || lower.ends_with("-lock.json")
        || lower.ends_with(".gz")
        || lower.ends_with(".png")
        || lower.ends_with(".jpg")
        || lower.ends_with(".ico")
        || lower.ends_with(".ttf")
        || lower.ends_with(".woff2")
        || lower.ends_with(".min.js")
        || lower.ends_with(".min.css")
}

/// Tokenize identifiers cleanly so camelCase and snake_case symbols match natural queries.
fn tokenize_code_terms(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut buf = String::new();
    let mut prev_lower = false;

    for ch in text.chars() {
        if ch.is_ascii_alphanumeric() {
            if ch.is_ascii_uppercase() && prev_lower && buf.len() >= 2 {
                out.push(std::mem::take(&mut buf));
            }
            prev_lower = ch.is_ascii_lowercase();
            buf.push(ch.to_ascii_lowercase());
        } else {
            prev_lower = false;
            if buf.len() >= 2 {
                out.push(std::mem::take(&mut buf));
            } else {
                buf.clear();
            }
        }
    }
    if buf.len() >= 2 {
        out.push(buf);
    }
    out
}
