#[cfg(test)]
mod tests;

use chrono::Utc;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

const MAX_USAGE_RECORDS: usize = 500;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageTurnRecord {
    pub id: String,
    pub timestamp: String,
    pub thread_id: String,
    pub provider_name: String,
    pub model_id: String,
    pub mode: String,
    pub duration_ms: u64,
    pub prompt_chars: usize,
    pub output_chars: usize,
    pub estimated_input_tokens: u64,
    pub estimated_output_tokens: u64,
    pub tool_calls: usize,
    pub files_changed: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageModelSummary {
    pub provider_name: String,
    pub model_id: String,
    pub turns: usize,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub avg_duration_ms: u64,
    pub tool_calls: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageDashboardSnapshot {
    pub total_turns: usize,
    pub total_input_tokens: u64,
    pub total_output_tokens: u64,
    pub total_tool_calls: usize,
    pub total_files_changed: usize,
    pub avg_duration_ms: u64,
    pub by_model: Vec<UsageModelSummary>,
    pub recent_turns: Vec<UsageTurnRecord>,
}

pub struct UsageManager {
    file_path: PathBuf,
    records: Mutex<Vec<UsageTurnRecord>>,
}

impl UsageManager {
    pub fn new(config_dir: &Path) -> Self {
        let file_path = config_dir.join("usage_metrics.json");
        let loaded: Vec<UsageTurnRecord> = fs::read_to_string(&file_path)
            .ok()
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default();
        Self {
            file_path,
            records: Mutex::new(loaded),
        }
    }

    pub fn record_turn(
        &self,
        thread_id: &str,
        provider_name: &str,
        model_id: &str,
        mode: &str,
        duration_ms: u64,
        prompt_chars: usize,
        output_chars: usize,
        tool_calls: usize,
        files_changed: usize,
    ) {
        let estimated_input_tokens = ((prompt_chars as u64).saturating_add(3)) / 4;
        let estimated_output_tokens = ((output_chars as u64).saturating_add(3)) / 4;
        let rec = UsageTurnRecord {
            id: uuid::Uuid::new_v4().to_string(),
            timestamp: Utc::now().to_rfc3339(),
            thread_id: thread_id.to_string(),
            provider_name: provider_name.to_string(),
            model_id: model_id.to_string(),
            mode: mode.to_string(),
            duration_ms,
            prompt_chars,
            output_chars,
            estimated_input_tokens,
            estimated_output_tokens,
            tool_calls,
            files_changed,
        };
        let mut guard = self.records.lock();
        guard.insert(0, rec);
        if guard.len() > MAX_USAGE_RECORDS {
            guard.truncate(MAX_USAGE_RECORDS);
        }
        if let Some(parent) = self.file_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(raw) = serde_json::to_string_pretty(&*guard) {
            let _ = fs::write(&self.file_path, raw);
        }
    }

    pub fn snapshot(&self) -> UsageDashboardSnapshot {
        let guard = self.records.lock();
        let total_turns = guard.len();
        let mut total_input_tokens = 0u64;
        let mut total_output_tokens = 0u64;
        let mut total_tool_calls = 0usize;
        let mut total_files_changed = 0usize;
        let mut total_duration_ms = 0u64;

        let mut model_map: HashMap<String, (String, String, usize, u64, u64, u64, usize)> =
            HashMap::new();

        for r in guard.iter() {
            total_input_tokens += r.estimated_input_tokens;
            total_output_tokens += r.estimated_output_tokens;
            total_tool_calls += r.tool_calls;
            total_files_changed += r.files_changed;
            total_duration_ms += r.duration_ms;

            let key = format!("{}::{}", r.provider_name, r.model_id);
            let entry = model_map.entry(key).or_insert_with(|| {
                (
                    r.provider_name.clone(),
                    r.model_id.clone(),
                    0,
                    0,
                    0,
                    0,
                    0,
                )
            });
            entry.2 += 1;
            entry.3 += r.estimated_input_tokens;
            entry.4 += r.estimated_output_tokens;
            entry.5 += r.duration_ms;
            entry.6 += r.tool_calls;
        }

        let mut by_model: Vec<UsageModelSummary> = model_map
            .into_values()
            .map(
                |(provider_name, model_id, turns, input_tokens, output_tokens, dur_sum, tool_calls)| {
                    UsageModelSummary {
                        provider_name,
                        model_id,
                        turns,
                        input_tokens,
                        output_tokens,
                        avg_duration_ms: dur_sum.checked_div(turns as u64).unwrap_or(0),
                        tool_calls,
                    }
                },
            )
            .collect();
        by_model.sort_by(|a, b| (b.input_tokens + b.output_tokens).cmp(&(a.input_tokens + a.output_tokens)));

        UsageDashboardSnapshot {
            total_turns,
            total_input_tokens,
            total_output_tokens,
            total_tool_calls,
            total_files_changed,
            avg_duration_ms: total_duration_ms.checked_div(total_turns as u64).unwrap_or(0),
            by_model,
            recent_turns: guard.iter().take(30).cloned().collect(),
        }
    }

    pub fn clear(&self) {
        let mut guard = self.records.lock();
        guard.clear();
        let _ = fs::write(&self.file_path, "[]");
    }
}
