#[cfg(test)]
mod tests;

use crate::error::{ZeorError, ZeorResult};
use crate::git_workflow::resolve_git_executable;
use chrono::Utc;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use similar::TextDiff;
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const MAX_CHECKPOINTS_PER_WORKSPACE: usize = 40;
const MAX_SNAPSHOT_FILE_BYTES: u64 = 1_500_000;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckpointFileDiff {
    pub path: String,
    pub status: String, // "added" | "modified" | "deleted"
    pub additions: usize,
    pub deletions: usize,
    pub patch: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckpointRecord {
    pub id: String,
    pub thread_id: String,
    pub turn_id: String,
    pub label: String,
    pub created_at: String,
    pub message_count: usize,
    pub files_changed: Vec<String>,
    pub total_additions: usize,
    pub total_deletions: usize,
    #[serde(default)]
    pub pre_git_ref: Option<String>,
    #[serde(default)]
    pub post_git_ref: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckpointDiffDetail {
    pub checkpoint: CheckpointRecord,
    pub files: Vec<CheckpointFileDiff>,
    pub unified_diff: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RollbackOutcome {
    pub checkpoint_id: String,
    pub restored_files: usize,
    pub removed_files: usize,
    pub trimmed_message_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredCheckpointEntry {
    record: CheckpointRecord,
    pre_blobs: BTreeMap<String, String>,
    post_blobs: BTreeMap<String, String>,
}

#[derive(Debug, Clone)]
pub struct PreTurnCapture {
    pub thread_id: String,
    pub turn_id: String,
    pub label: String,
    pub message_count: usize,
    pub pre_blobs: BTreeMap<String, String>,
    pub pre_git_ref: Option<String>,
}

pub struct CheckpointManager {
    base_dir: PathBuf,
    lock: Mutex<()>,
}

impl CheckpointManager {
    pub fn new(config_dir: &Path) -> Self {
        let base_dir = config_dir.join("checkpoints");
        let _ = fs::create_dir_all(&base_dir);
        Self {
            base_dir,
            lock: Mutex::new(()),
        }
    }

    pub fn count_workspaces(&self) -> usize {
        fs::read_dir(&self.base_dir)
            .map(|rd| rd.flatten().filter(|e| e.path().is_dir()).count())
            .unwrap_or(0)
    }

    pub fn clear_all(&self) -> ZeorResult<usize> {
        let _guard = self.lock.lock();
        let mut removed = 0usize;
        if let Ok(rd) = fs::read_dir(&self.base_dir) {
            for entry in rd.flatten() {
                let p = entry.path();
                if p.is_dir() && fs::remove_dir_all(&p).is_ok() {
                    removed += 1;
                }
            }
        }
        let _ = fs::create_dir_all(&self.base_dir);
        Ok(removed)
    }

    fn ws_dir(&self, workspace_root: &Path) -> PathBuf {
        let norm = workspace_root.to_string_lossy().replace('\\', "/").to_lowercase();
        let hash = fnv1a_hex(norm.as_bytes());
        self.base_dir.join(hash)
    }

    fn index_path(&self, workspace_root: &Path) -> PathBuf {
        self.ws_dir(workspace_root).join("index.json")
    }

    fn blobs_dir(&self, workspace_root: &Path) -> PathBuf {
        self.ws_dir(workspace_root).join("objects")
    }

    fn load_entries(&self, workspace_root: &Path) -> Vec<StoredCheckpointEntry> {
        let path = self.index_path(workspace_root);
        fs::read_to_string(path)
            .ok()
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default()
    }

    fn save_entries(
        &self,
        workspace_root: &Path,
        entries: &[StoredCheckpointEntry],
    ) -> ZeorResult<()> {
        let ws = self.ws_dir(workspace_root);
        fs::create_dir_all(&ws).map_err(|e| {
            ZeorError::new("CHECKPOINT_IO_ERROR", format!("Failed creating checkpoint dir: {e}"), false)
        })?;
        let raw = serde_json::to_string_pretty(entries).map_err(|e| {
            ZeorError::new("CHECKPOINT_SERDE_ERROR", format!("Failed serializing checkpoints: {e}"), false)
        })?;
        fs::write(self.index_path(workspace_root), raw).map_err(|e| {
            ZeorError::new("CHECKPOINT_IO_ERROR", format!("Failed saving checkpoint index: {e}"), false)
        })
    }

    fn store_workspace_blobs(&self, workspace_root: &Path) -> BTreeMap<String, String> {
        let blobs_dir = self.blobs_dir(workspace_root);
        let _ = fs::create_dir_all(&blobs_dir);
        let mut map = BTreeMap::new();
        collect_workspace_blobs(workspace_root, workspace_root, &blobs_dir, &mut map);
        map
    }

    fn read_blob(&self, workspace_root: &Path, digest: &str) -> Option<Vec<u8>> {
        fs::read(self.blobs_dir(workspace_root).join(digest)).ok()
    }

    pub fn capture_pre_turn(
        &self,
        workspace_root: &Path,
        thread_id: &str,
        turn_id: &str,
        label: &str,
        message_count: usize,
    ) -> PreTurnCapture {
        let _guard = self.lock.lock();
        let pre_blobs = self.store_workspace_blobs(workspace_root);
        let pre_git_ref = maybe_capture_git_ref(workspace_root, thread_id, turn_id, "pre");
        PreTurnCapture {
            thread_id: thread_id.to_string(),
            turn_id: turn_id.to_string(),
            label: compact_label(label),
            message_count,
            pre_blobs,
            pre_git_ref,
        }
    }

    pub fn capture_post_turn(
        &self,
        workspace_root: &Path,
        pre: PreTurnCapture,
    ) -> ZeorResult<Option<CheckpointRecord>> {
        let _guard = self.lock.lock();
        let post_blobs = self.store_workspace_blobs(workspace_root);
        let diffs = compute_snapshot_diffs(
            |digest| self.read_blob(workspace_root, digest),
            &pre.pre_blobs,
            &post_blobs,
        );
        if diffs.is_empty() {
            return Ok(None);
        }

        let files_changed: Vec<String> = diffs.iter().map(|d| d.path.clone()).collect();
        let total_additions: usize = diffs.iter().map(|d| d.additions).sum();
        let total_deletions: usize = diffs.iter().map(|d| d.deletions).sum();
        let post_git_ref =
            maybe_capture_git_ref(workspace_root, &pre.thread_id, &pre.turn_id, "post");

        let record = CheckpointRecord {
            id: format!("chk_{}", uuid::Uuid::new_v4().simple()),
            thread_id: pre.thread_id,
            turn_id: pre.turn_id,
            label: pre.label,
            created_at: Utc::now().to_rfc3339(),
            message_count: pre.message_count,
            files_changed,
            total_additions,
            total_deletions,
            pre_git_ref: pre.pre_git_ref,
            post_git_ref,
        };

        let mut entries = self.load_entries(workspace_root);
        entries.insert(
            0,
            StoredCheckpointEntry {
                record: record.clone(),
                pre_blobs: pre.pre_blobs,
                post_blobs,
            },
        );
        if entries.len() > MAX_CHECKPOINTS_PER_WORKSPACE {
            entries.truncate(MAX_CHECKPOINTS_PER_WORKSPACE);
        }
        self.save_entries(workspace_root, &entries)?;
        Ok(Some(record))
    }

    pub fn list_checkpoints(
        &self,
        workspace_root: &Path,
        thread_id: Option<&str>,
    ) -> Vec<CheckpointRecord> {
        let _guard = self.lock.lock();
        self.load_entries(workspace_root)
            .into_iter()
            .filter(|e| match thread_id {
                Some(tid) if !tid.trim().is_empty() => e.record.thread_id == tid,
                _ => true,
            })
            .map(|e| e.record)
            .collect()
    }

    pub fn diff_checkpoint(
        &self,
        workspace_root: &Path,
        checkpoint_id: &str,
    ) -> ZeorResult<CheckpointDiffDetail> {
        let _guard = self.lock.lock();
        let entries = self.load_entries(workspace_root);
        let entry = entries
            .into_iter()
            .find(|e| e.record.id == checkpoint_id)
            .ok_or_else(|| {
                ZeorError::new(
                    "CHECKPOINT_NOT_FOUND",
                    format!("Checkpoint '{checkpoint_id}' not found"),
                    false,
                )
            })?;

        let files = compute_snapshot_diffs(
            |digest| self.read_blob(workspace_root, digest),
            &entry.pre_blobs,
            &entry.post_blobs,
        );
        let unified_diff = files
            .iter()
            .map(|f| f.patch.as_str())
            .filter(|p| !p.is_empty())
            .collect::<Vec<_>>()
            .join("\n");

        Ok(CheckpointDiffDetail {
            checkpoint: entry.record,
            files,
            unified_diff,
        })
    }

    pub fn rollback_checkpoint(
        &self,
        workspace_root: &Path,
        checkpoint_id: &str,
    ) -> ZeorResult<RollbackOutcome> {
        let _guard = self.lock.lock();
        let mut entries = self.load_entries(workspace_root);
        let pos = entries
            .iter()
            .position(|e| e.record.id == checkpoint_id)
            .ok_or_else(|| {
                ZeorError::new(
                    "CHECKPOINT_NOT_FOUND",
                    format!("Checkpoint '{checkpoint_id}' not found"),
                    false,
                )
            })?;
        let target = entries[pos].clone();

        // Capture current live paths to delete files introduced at or after this checkpoint.
        let mut current_paths = Vec::new();
        collect_relative_paths(workspace_root, workspace_root, &mut current_paths);

        let mut removed_files = 0usize;
        for rel in current_paths {
            if !target.pre_blobs.contains_key(&rel) {
                let abs = workspace_root.join(&rel);
                if abs.is_file() && fs::remove_file(&abs).is_ok() {
                    removed_files += 1;
                }
            }
        }

        let mut restored_files = 0usize;
        for (rel, digest) in &target.pre_blobs {
            let Some(bytes) = self.read_blob(workspace_root, digest) else {
                continue;
            };
            let abs = workspace_root.join(rel);
            let same_existing = fs::read(&abs).ok().as_deref() == Some(bytes.as_slice());
            if same_existing {
                continue;
            }
            if let Some(parent) = abs.parent() {
                let _ = fs::create_dir_all(parent);
            }
            fs::write(&abs, &bytes).map_err(|e| {
                ZeorError::new(
                    "ROLLBACK_IO_ERROR",
                    format!("Failed restoring '{rel}': {e}"),
                    false,
                )
            })?;
            restored_files += 1;
        }

        // Discard checkpoints belonging to this turn and any newer turns on the same thread.
        let thread_id = target.record.thread_id.clone();
        let mut idx = 0usize;
        entries.retain(|e| {
            let keep = if e.record.thread_id == thread_id {
                idx > pos
            } else {
                true
            };
            idx += 1;
            keep
        });
        let _ = self.save_entries(workspace_root, &entries);

        Ok(RollbackOutcome {
            checkpoint_id: checkpoint_id.to_string(),
            restored_files,
            removed_files,
            trimmed_message_count: target.record.message_count,
        })
    }
}

fn should_skip_dir(name: &str) -> bool {
    matches!(
        name,
        ".git" | "node_modules" | "target" | ".venv" | "dist" | ".next" | ".turbo" | "__pycache__"
    )
}

fn collect_relative_paths(root: &Path, dir: &Path, out: &mut Vec<String>) {
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if path.is_dir() {
            if !should_skip_dir(&name) {
                collect_relative_paths(root, &path, out);
            }
        } else if path.is_file() {
            if let Ok(rel) = path.strip_prefix(root) {
                out.push(rel.to_string_lossy().replace('\\', "/"));
            }
        }
    }
}

fn collect_workspace_blobs(
    root: &Path,
    dir: &Path,
    blobs_dir: &Path,
    out: &mut BTreeMap<String, String>,
) {
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if path.is_dir() {
            if !should_skip_dir(&name) {
                collect_workspace_blobs(root, &path, blobs_dir, out);
            }
            continue;
        }
        if !path.is_file() {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if meta.len() > MAX_SNAPSHOT_FILE_BYTES {
            continue;
        }
        let Ok(bytes) = fs::read(&path) else {
            continue;
        };
        let digest = format!("{:016x}_{}", fnv1a_u64(&bytes), bytes.len());
        let blob_path = blobs_dir.join(&digest);
        if !blob_path.exists() {
            let _ = fs::write(&blob_path, &bytes);
        }
        if let Ok(rel) = path.strip_prefix(root) {
            out.insert(rel.to_string_lossy().replace('\\', "/"), digest);
        }
    }
}

fn compute_snapshot_diffs<F>(
    read_blob: F,
    pre: &BTreeMap<String, String>,
    post: &BTreeMap<String, String>,
) -> Vec<CheckpointFileDiff>
where
    F: Fn(&str) -> Option<Vec<u8>>,
{
    let mut all_paths: HashSet<&String> = pre.keys().collect();
    all_paths.extend(post.keys());
    let mut sorted: Vec<&String> = all_paths.into_iter().collect();
    sorted.sort();

    let mut out = Vec::new();
    for rel in sorted {
        let a_digest = pre.get(rel);
        let b_digest = post.get(rel);
        if a_digest == b_digest {
            continue;
        }
        let (status, old_bytes, new_bytes) = match (a_digest, b_digest) {
            (None, Some(b)) => ("added", Vec::new(), read_blob(b).unwrap_or_default()),
            (Some(a), None) => ("deleted", read_blob(a).unwrap_or_default(), Vec::new()),
            (Some(a), Some(b)) => (
                "modified",
                read_blob(a).unwrap_or_default(),
                read_blob(b).unwrap_or_default(),
            ),
            (None, None) => continue,
        };

        let old_text = String::from_utf8_lossy(&old_bytes).to_string();
        let new_text = String::from_utf8_lossy(&new_bytes).to_string();
        let diff = TextDiff::from_lines(&old_text, &new_text);

        let mut additions = 0usize;
        let mut deletions = 0usize;
        for change in diff.iter_all_changes() {
            match change.tag() {
                similar::ChangeTag::Insert => additions += 1,
                similar::ChangeTag::Delete => deletions += 1,
                similar::ChangeTag::Equal => {}
            }
        }
        let patch = diff
            .unified_diff()
            .context_radius(3)
            .header(&format!("a/{rel}"), &format!("b/{rel}"))
            .to_string();

        out.push(CheckpointFileDiff {
            path: rel.clone(),
            status: status.to_string(),
            additions,
            deletions,
            patch,
        });
    }
    out
}

fn maybe_capture_git_ref(
    workspace_root: &Path,
    thread_id: &str,
    turn_id: &str,
    phase: &str,
) -> Option<String> {
    if !workspace_root.join(".git").exists() {
        return None;
    }
    let git_exe = resolve_git_executable()?;
    let tmp_idx = std::env::temp_dir().join(format!(
        "zeor_idx_{}_{}.idx",
        std::process::id(),
        uuid::Uuid::new_v4().simple()
    ));

    let run_git = |args: &[&str]| -> Option<String> {
        let mut cmd = Command::new(&git_exe);
        cmd.current_dir(workspace_root)
            .env("GIT_INDEX_FILE", &tmp_idx)
            .args(args);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        let out = cmd.output().ok()?;
        if out.status.success() {
            Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
        } else {
            None
        }
    };

    let res = (|| -> Option<String> {
        run_git(&["read-tree", "HEAD"]);
        run_git(&["add", "-A"])?;
        let tree_sha = run_git(&["write-tree"])?;
        let msg = format!("zeor checkpoint {thread_id}/{turn_id} ({phase})");
        let commit_sha = run_git(&["commit-tree", &tree_sha, "-m", &msg])?;
        let clean_thread: String = thread_id
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect();
        let clean_turn: String = turn_id
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect();
        let ref_name = format!("refs/zeor/checkpoints/{clean_thread}/{clean_turn}_{phase}");
        run_git(&["update-ref", &ref_name, &commit_sha])?;
        Some(ref_name)
    })();

    let _ = fs::remove_file(tmp_idx);
    res
}

fn compact_label(raw: &str) -> String {
    let trimmed = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut s: String = trimmed.chars().take(72).collect();
    if trimmed.chars().count() > 72 {
        s.push_str("...");
    }
    if s.is_empty() {
        "Agent Turn".to_string()
    } else {
        s
    }
}

fn fnv1a_u64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for b in bytes {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

fn fnv1a_hex(bytes: &[u8]) -> String {
    format!("{:016x}", fnv1a_u64(bytes))
}
