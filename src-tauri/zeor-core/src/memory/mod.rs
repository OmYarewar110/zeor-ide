#[cfg(test)]
mod tests;

use crate::ai_providers::adapters::{ChatMessage, ChatRole};
use crate::error::{ZeorError, ZeorResult};
use chrono::Utc;
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

const EMBED_DIM: usize = 256;
const MAX_STORED_RECORDS: usize = 400;
const MAX_STORED_SESSIONS: usize = 100;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatSessionRecord {
    pub id: String,
    pub title: String,
    pub updated_at: String,
    #[serde(default)]
    pub messages: Vec<Value>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemoryKind {
    Episode,
    CompactedContext,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryRecord {
    pub id: String,
    pub created_at: String,
    pub agent_model: String,
    pub kind: MemoryKind,
    pub user_goal: String,
    pub outcome_summary: String,
    #[serde(default)]
    pub files_touched: Vec<String>,
    #[serde(default)]
    pub commands_run: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct MemoryCompactionOutcome {
    pub compacted: bool,
    pub archived_messages: usize,
    pub kept_messages: Vec<ChatMessage>,
}

pub struct MemoryManager {
    memory_dir: PathBuf,
    sessions_dir: PathBuf,
    cache: RwLock<HashMap<PathBuf, Vec<MemoryRecord>>>,
}

impl MemoryManager {
    pub fn new(config_dir: &Path) -> Self {
        let memory_dir = config_dir.join("memory");
        let sessions_dir = config_dir.join("sessions");
        let _ = fs::create_dir_all(&memory_dir);
        let _ = fs::create_dir_all(&sessions_dir);
        Self {
            memory_dir,
            sessions_dir,
            cache: RwLock::new(HashMap::new()),
        }
    }

    pub fn sessions_dir(&self) -> &Path {
        &self.sessions_dir
    }

    pub fn memory_dir(&self) -> &Path {
        &self.memory_dir
    }

    pub fn count_stored_files(&self) -> (usize, usize) {
        let mem_count = fs::read_dir(&self.memory_dir)
            .map(|rd| rd.flatten().filter(|e| e.path().is_file()).count())
            .unwrap_or(0);
        let sess_count = fs::read_dir(&self.sessions_dir)
            .map(|rd| rd.flatten().filter(|e| e.path().is_file()).count())
            .unwrap_or(0);
        (mem_count, sess_count)
    }

    /// Clears all episodic workspace memories and persistent chat session files cleanly.
    pub fn clear_all(&self) -> ZeorResult<usize> {
        self.cache.write().clear();
        let mut removed = 0usize;
        for dir in [&self.memory_dir, &self.sessions_dir] {
            if let Ok(rd) = fs::read_dir(dir) {
                for entry in rd.flatten() {
                    let p = entry.path();
                    if p.is_file() && fs::remove_file(&p).is_ok() {
                        removed += 1;
                    }
                }
            }
            let _ = fs::create_dir_all(dir);
        }
        Ok(removed)
    }

    pub fn record_turn(
        &self,
        workspace_root: &Path,
        agent_model: &str,
        user_goal: &str,
        assistant_reply: &str,
        files_touched: &[String],
        commands_run: &[String],
    ) {
        let clean_goal = compact_whitespace(user_goal, 320);
        let clean_outcome = compact_whitespace(assistant_reply, 650);
        if clean_goal.is_empty() && clean_outcome.is_empty() && files_touched.is_empty() {
            return;
        }

        let record = MemoryRecord {
            id: uuid::Uuid::new_v4().to_string(),
            created_at: Utc::now().to_rfc3339(),
            agent_model: agent_model.to_string(),
            kind: MemoryKind::Episode,
            user_goal: clean_goal,
            outcome_summary: clean_outcome,
            files_touched: dedupe_vec(files_touched),
            commands_run: dedupe_vec(commands_run),
        };
        self.append_records(workspace_root, vec![record]);
    }

    /// If incoming chat history exceeds `budget_chars`, convert older conversation turns
    /// into semantic memory records stored in the shared workspace memory space, and return
    /// a compact sliding window ready for any model's context window.
    pub fn compact_history_if_needed(
        &self,
        workspace_root: &Path,
        agent_model: &str,
        history: Vec<ChatMessage>,
        budget_chars: usize,
    ) -> MemoryCompactionOutcome {
        let total_chars: usize = history.iter().map(message_char_len).sum();
        if total_chars <= budget_chars || history.len() <= 4 {
            return MemoryCompactionOutcome {
                compacted: false,
                archived_messages: 0,
                kept_messages: history,
            };
        }

        // Preserve at least the final 2 messages (e.g., latest user message) and keep up to 60% of budget.
        let keep_target = (budget_chars * 6) / 10;
        let mut kept_rev = Vec::new();
        let mut kept_chars = 0usize;
        let min_keep = 2usize.min(history.len());

        for msg in history.iter().rev() {
            let len = message_char_len(msg);
            if kept_rev.len() >= min_keep && kept_chars + len > keep_target {
                break;
            }
            kept_chars += len;
            kept_rev.push(compress_retained_message(msg));
        }

        let kept_count = kept_rev.len();
        let split_at = history.len().saturating_sub(kept_count);
        if split_at == 0 {
            return MemoryCompactionOutcome {
                compacted: false,
                archived_messages: 0,
                kept_messages: kept_rev.into_iter().rev().collect(),
            };
        }

        let archived = &history[..split_at];
        let records = convert_messages_to_memory_records(archived, agent_model);
        let archived_count = archived.len();
        if !records.is_empty() {
            self.append_records(workspace_root, records);
        }

        kept_rev.reverse();
        let mut kept_messages = Vec::with_capacity(kept_rev.len() + 1);
        kept_messages.push(ChatMessage {
            role: ChatRole::User,
            content: format!(
                "[Earlier {archived_count} conversation turns were distilled into Shared Memory RAG — rely on the Shared Project Memory context in your instructions to stay aligned with past work.]"
            ),
            tool_calls: vec![],
            tool_call_id: None,
            tool_name: None,
        });
        kept_messages.extend(kept_rev);

        MemoryCompactionOutcome {
            compacted: true,
            archived_messages: archived_count,
            kept_messages,
        }
    }

    /// Retrieve shared cross-agent timeline + BM25/vector matched historical episodes
    /// so every model/agent knows what was done and replies accurately with full past context.
    pub fn format_memory_context(
        &self,
        workspace_root: &Path,
        query: &str,
        max_semantic: usize,
    ) -> String {
        let records = self.load_records(workspace_root);
        if records.is_empty() {
            return String::new();
        }

        let recent_count = 3usize.min(records.len());
        let recent_start = records.len() - recent_count;
        let recent_slice = &records[recent_start..];
        let mut included_ids: HashSet<String> =
            recent_slice.iter().map(|r| r.id.clone()).collect();

        let older_slice = &records[..recent_start];
        let semantic_hits = rank_semantic_memories(older_slice, query, max_semantic, &mut included_ids);

        let mut out = String::from(
            "Shared Project Memory (across all models & past sessions — continue seamlessly and avoid redoing completed work unless asked):\n",
        );

        if !semantic_hits.is_empty() {
            out.push_str("Relevant Past Context:\n");
            for rec in semantic_hits {
                out.push_str(&format_memory_line(rec));
            }
        }

        out.push_str("Recent Workspace Activity:\n");
        for rec in recent_slice {
            out.push_str(&format_memory_line(rec));
        }

        out.chars().take(2_600).collect()
    }

    pub fn list_records(&self, workspace_root: &Path) -> Vec<MemoryRecord> {
        self.load_records(workspace_root)
    }

    pub fn list_sessions(&self, workspace_root: &Path) -> Vec<ChatSessionRecord> {
        let key = normalize_ws_key(workspace_root);
        let path = self.sessions_file(&key);
        let mut sessions: Vec<ChatSessionRecord> = fs::read_to_string(path)
            .ok()
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default();
        sessions.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
        sessions
    }

    pub fn save_session(
        &self,
        workspace_root: &Path,
        mut session: ChatSessionRecord,
    ) -> ZeorResult<Vec<ChatSessionRecord>> {
        if session.id.trim().is_empty() {
            session.id = uuid::Uuid::new_v4().to_string();
        }
        if session.title.trim().is_empty() {
            session.title = "New Chat".to_string();
        }
        session.updated_at = Utc::now().to_rfc3339();

        let key = normalize_ws_key(workspace_root);
        let mut sessions = self.list_sessions(&key);
        if let Some(existing) = sessions.iter_mut().find(|s| s.id == session.id) {
            *existing = session;
        } else {
            sessions.insert(0, session);
        }
        sessions.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
        if sessions.len() > MAX_STORED_SESSIONS {
            sessions.truncate(MAX_STORED_SESSIONS);
        }

        let path = self.sessions_file(&key);
        let raw = serde_json::to_string_pretty(&sessions).map_err(|e| {
            ZeorError::new("SESSION_SAVE_ERROR", format!("Failed serializing sessions: {e}"), false)
        })?;
        fs::write(path, raw).map_err(|e| {
            ZeorError::new("SESSION_SAVE_ERROR", format!("Failed writing sessions: {e}"), false)
        })?;
        Ok(sessions)
    }

    pub fn delete_session(
        &self,
        workspace_root: &Path,
        session_id: &str,
    ) -> ZeorResult<Vec<ChatSessionRecord>> {
        let key = normalize_ws_key(workspace_root);
        let mut sessions = self.list_sessions(&key);
        sessions.retain(|s| s.id != session_id);
        let path = self.sessions_file(&key);
        let raw = serde_json::to_string_pretty(&sessions).map_err(|e| {
            ZeorError::new("SESSION_SAVE_ERROR", format!("Failed serializing sessions: {e}"), false)
        })?;
        fs::write(path, raw).map_err(|e| {
            ZeorError::new("SESSION_SAVE_ERROR", format!("Failed writing sessions: {e}"), false)
        })?;
        Ok(sessions)
    }

    pub fn fork_session(
        &self,
        workspace_root: &Path,
        source_session_id: &str,
        up_to_message_count: Option<usize>,
        custom_title: Option<&str>,
    ) -> ZeorResult<ChatSessionRecord> {
        let key = normalize_ws_key(workspace_root);
        let sessions = self.list_sessions(&key);
        let source = sessions
            .into_iter()
            .find(|s| s.id == source_session_id)
            .ok_or_else(|| {
                ZeorError::new(
                    "SESSION_NOT_FOUND",
                    format!("Session '{source_session_id}' not found"),
                    false,
                )
            })?;
        let slice_len = up_to_message_count
            .map(|n| n.min(source.messages.len()))
            .unwrap_or(source.messages.len());
        let title = custom_title
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(ToString::to_string)
            .unwrap_or_else(|| format!("{} (Fork)", source.title));
        let forked = ChatSessionRecord {
            id: format!("sess-{}", uuid::Uuid::new_v4().simple()),
            title,
            updated_at: Utc::now().to_rfc3339(),
            messages: source.messages[..slice_len].to_vec(),
        };
        let _ = self.save_session(&key, forked.clone())?;
        Ok(forked)
    }

    fn sessions_file(&self, key: &Path) -> PathBuf {
        let s = key.to_string_lossy().to_lowercase();
        let hash = fnv1a_64(s.as_bytes());
        self.sessions_dir.join(format!("ws-{hash:016x}.json"))
    }

    fn load_records(&self, workspace_root: &Path) -> Vec<MemoryRecord> {
        let key = normalize_ws_key(workspace_root);
        if let Some(cached) = self.cache.read().get(&key) {
            return cached.clone();
        }
        let path = self.storage_file(&key);
        let records: Vec<MemoryRecord> = fs::read_to_string(path)
            .ok()
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default();
        self.cache.write().insert(key, records.clone());
        records
    }

    fn append_records(&self, workspace_root: &Path, incoming: Vec<MemoryRecord>) {
        let key = normalize_ws_key(workspace_root);
        let mut records = self.load_records(&key);
        records.extend(incoming);
        if records.len() > MAX_STORED_RECORDS {
            let trim = records.len() - MAX_STORED_RECORDS;
            records.drain(..trim);
        }
        let path = self.storage_file(&key);
        if let Ok(raw) = serde_json::to_string_pretty(&records) {
            let _ = fs::write(path, raw);
        }
        self.cache.write().insert(key, records);
    }

    fn storage_file(&self, key: &Path) -> PathBuf {
        let s = key.to_string_lossy().to_lowercase();
        let hash = fnv1a_64(s.as_bytes());
        self.memory_dir.join(format!("ws-{hash:016x}.json"))
    }
}

fn convert_messages_to_memory_records(
    messages: &[ChatMessage],
    agent_model: &str,
) -> Vec<MemoryRecord> {
    let mut records = Vec::new();
    let mut cur_goal = String::new();
    let mut cur_outcome = Vec::new();
    let mut cur_files = Vec::new();
    let mut cur_cmds = Vec::new();

    for msg in messages {
        match msg.role {
            ChatRole::System => {}
            ChatRole::User => {
                if !cur_goal.is_empty() || !cur_outcome.is_empty() || !cur_files.is_empty() {
                    records.push(MemoryRecord {
                        id: uuid::Uuid::new_v4().to_string(),
                        created_at: Utc::now().to_rfc3339(),
                        agent_model: agent_model.to_string(),
                        kind: MemoryKind::CompactedContext,
                        user_goal: compact_whitespace(&cur_goal, 280),
                        outcome_summary: compact_whitespace(&cur_outcome.join(" "), 520),
                        files_touched: dedupe_vec(&cur_files),
                        commands_run: dedupe_vec(&cur_cmds),
                    });
                    cur_outcome.clear();
                    cur_files.clear();
                    cur_cmds.clear();
                }
                cur_goal = msg.content.clone();
            }
            ChatRole::Assistant => {
                if !msg.content.trim().is_empty() {
                    cur_outcome.push(compact_whitespace(&msg.content, 400));
                }
                for tc in &msg.tool_calls {
                    if let Some(p) = tc.arguments.get("path").and_then(|v| v.as_str()) {
                        cur_files.push(p.to_string());
                    }
                    if let Some(to) = tc.arguments.get("to").and_then(|v| v.as_str()) {
                        cur_files.push(to.to_string());
                    }
                    if let Some(cmd) = tc.arguments.get("command").and_then(|v| v.as_str()) {
                        cur_cmds.push(compact_whitespace(cmd, 120));
                    }
                }
            }
            ChatRole::Tool => {
                if !msg.content.trim().is_empty() {
                    cur_outcome.push(compact_whitespace(&msg.content, 160));
                }
            }
        }
    }

    if !cur_goal.is_empty() || !cur_outcome.is_empty() || !cur_files.is_empty() {
        records.push(MemoryRecord {
            id: uuid::Uuid::new_v4().to_string(),
            created_at: Utc::now().to_rfc3339(),
            agent_model: agent_model.to_string(),
            kind: MemoryKind::CompactedContext,
            user_goal: compact_whitespace(&cur_goal, 280),
            outcome_summary: compact_whitespace(&cur_outcome.join(" "), 520),
            files_touched: dedupe_vec(&cur_files),
            commands_run: dedupe_vec(&cur_cmds),
        });
    }

    records
}

fn rank_semantic_memories<'a>(
    records: &'a [MemoryRecord],
    query: &str,
    limit: usize,
    included_ids: &mut HashSet<String>,
) -> Vec<&'a MemoryRecord> {
    if records.is_empty() || limit == 0 {
        return Vec::new();
    }
    let q_tokens = tokenize(query);
    if q_tokens.is_empty() {
        return Vec::new();
    }

    let docs: Vec<(&MemoryRecord, Vec<String>)> = records
        .iter()
        .map(|r| {
            let combined = format!(
                "{} {} {} {}",
                r.user_goal,
                r.outcome_summary,
                r.files_touched.join(" "),
                r.commands_run.join(" ")
            );
            (r, tokenize(&combined))
        })
        .collect();

    let n_docs = docs.len() as f32;
    let avg_dl = (docs.iter().map(|(_, t)| t.len()).sum::<usize>() as f32 / n_docs).max(1.0);
    let mut df: HashMap<String, usize> = HashMap::new();
    for (_, toks) in &docs {
        let uniq: HashSet<&String> = toks.iter().collect();
        for u in uniq {
            *df.entry(u.clone()).or_insert(0) += 1;
        }
    }

    let idf: HashMap<String, f32> = df
        .into_iter()
        .map(|(tok, count)| {
            let df_f = count as f32;
            let weight = ((n_docs - df_f + 0.5) / (df_f + 0.5) + 1.0)
                .ln()
                .max(0.15);
            (tok, weight)
        })
        .collect();

    let q_vec = embed_tokens(&q_tokens, &idf);
    let q_set: HashSet<&String> = q_tokens.iter().collect();

    let mut scored: Vec<(&MemoryRecord, f32)> = docs
        .into_iter()
        .enumerate()
        .filter_map(|(pos, (rec, toks))| {
            if included_ids.contains(&rec.id) || toks.is_empty() {
                return None;
            }
            let doc_vec = embed_tokens(&toks, &idf);
            let cos = dot(&q_vec, &doc_vec).max(0.0);

            let mut tf: HashMap<&str, usize> = HashMap::new();
            for t in &toks {
                *tf.entry(t.as_str()).or_insert(0) += 1;
            }
            let dl = toks.len() as f32;
            let k1 = 1.5f32;
            let b = 0.75f32;
            let mut bm25 = 0.0f32;
            for q in &q_set {
                if let Some(&freq) = tf.get(q.as_str()) {
                    let w = *idf.get(*q).unwrap_or(&1.0);
                    let f = freq as f32;
                    bm25 += w * ((f * (k1 + 1.0)) / (f + k1 * (1.0 - b + b * (dl / avg_dl))));
                }
            }

            let recency = ((pos + 1) as f32 / n_docs) * 0.25;
            let total = 0.55 * cos + 0.35 * (bm25 / (bm25 + 2.5)) + recency;
            if cos > 0.14 || bm25 > 0.4 {
                Some((rec, total))
            } else {
                None
            }
        })
        .collect();

    scored.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    scored
        .into_iter()
        .take(limit)
        .map(|(rec, _)| {
            included_ids.insert(rec.id.clone());
            rec
        })
        .collect()
}

fn format_memory_line(rec: &MemoryRecord) -> String {
    let mut line = format!("- [{}] User: \"{}\"", rec.agent_model, rec.user_goal);
    if !rec.outcome_summary.is_empty() {
        line.push_str(&format!(" -> {}", rec.outcome_summary));
    }
    if !rec.files_touched.is_empty() {
        line.push_str(&format!(" | files: {}", rec.files_touched.join(", ")));
    }
    if !rec.commands_run.is_empty() {
        line.push_str(&format!(" | cmds: {}", rec.commands_run.join("; ")));
    }
    line.push('\n');
    line
}

fn compress_retained_message(msg: &ChatMessage) -> ChatMessage {
    if msg.role == ChatRole::Tool && msg.content.len() > 2_000 {
        let mut cloned = msg.clone();
        let trimmed: String = msg.content.chars().take(1_900).collect();
        cloned.content = format!("{trimmed}\n...[truncated]");
        return cloned;
    }
    msg.clone()
}

fn message_char_len(msg: &ChatMessage) -> usize {
    let tool_len: usize = msg
        .tool_calls
        .iter()
        .map(|tc| tc.name.len() + tc.arguments.to_string().len())
        .sum();
    msg.content.len() + tool_len + 32
}

fn normalize_ws_key(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

fn compact_whitespace(text: &str, max_chars: usize) -> String {
    let single = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if single.chars().count() <= max_chars {
        return single;
    }
    let prefix: String = single.chars().take(max_chars).collect();
    format!("{prefix}...")
}

fn dedupe_vec(items: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for item in items {
        let trimmed = item.trim().to_string();
        if !trimmed.is_empty() && seen.insert(trimmed.clone()) {
            out.push(trimmed);
        }
    }
    out
}

fn embed_tokens(tokens: &[String], idf: &HashMap<String, f32>) -> [f32; EMBED_DIM] {
    let mut vec = [0.0f32; EMBED_DIM];
    for tok in tokens {
        let w = *idf.get(tok).unwrap_or(&1.2);
        let h = fnv1a_64(tok.as_bytes());
        let idx = (h as usize) & (EMBED_DIM - 1);
        let sign = if (h >> 63) == 1 { 1.0 } else { -1.0 };
        vec[idx] += sign * w * 2.0;
        if tok.len() >= 3 {
            for win in tok.as_bytes().windows(3) {
                let hw = fnv1a_64(win);
                let wi = (hw as usize) & (EMBED_DIM - 1);
                let ws = if (hw >> 63) == 1 { 1.0 } else { -1.0 };
                vec[wi] += ws * w * 0.5;
            }
        }
    }
    let norm_sq: f32 = vec.iter().map(|v| v * v).sum();
    if norm_sq > 1e-9 {
        let inv = norm_sq.sqrt().recip();
        for v in vec.iter_mut() {
            *v *= inv;
        }
    }
    vec
}

fn dot(a: &[f32; EMBED_DIM], b: &[f32; EMBED_DIM]) -> f32 {
    a.iter().zip(b.iter()).map(|(x, y)| x * y).sum()
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

fn tokenize(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut cur = String::new();
    for ch in text.chars() {
        if ch.is_ascii_alphanumeric() {
            cur.push(ch.to_ascii_lowercase());
        } else if !cur.is_empty() {
            if cur.len() >= 2 {
                tokens.push(std::mem::take(&mut cur));
            } else {
                cur.clear();
            }
        }
    }
    if cur.len() >= 2 {
        tokens.push(cur);
    }
    tokens
}
