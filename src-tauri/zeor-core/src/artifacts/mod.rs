#[cfg(test)]
mod tests;

use crate::error::{ZeorError, ZeorResult};
use crate::workspace_fs::tree::resolve_confined_path;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

const MAX_ARTIFACTS_PER_WORKSPACE: usize = 200;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ArtifactKind {
    Markdown,
    Image,
    Html,
    Code,
    File,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtifactRecord {
    pub id: String,
    pub title: String,
    pub filename: String,
    pub kind: ArtifactKind,
    pub mime_type: String,
    pub content: String,
    pub size_bytes: usize,
    pub created_by: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveArtifactInput {
    #[serde(default)]
    pub id: String,
    pub title: String,
    pub filename: String,
    #[serde(default)]
    pub kind: Option<ArtifactKind>,
    #[serde(default)]
    pub mime_type: Option<String>,
    pub content: String,
    #[serde(default)]
    pub created_by: Option<String>,
}

pub struct ArtifactManager {
    root_dir: PathBuf,
}

impl ArtifactManager {
    pub fn new(config_dir: &Path) -> Self {
        let root_dir = config_dir.join("artifacts");
        let _ = fs::create_dir_all(&root_dir);
        Self { root_dir }
    }

    pub fn list(&self, workspace_root: &Path) -> Vec<ArtifactRecord> {
        let path = self.manifest_file(workspace_root);
        let mut items: Vec<ArtifactRecord> = fs::read_to_string(path)
            .ok()
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default();
        items.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
        items
    }

    pub fn save(
        &self,
        workspace_root: &Path,
        input: SaveArtifactInput,
    ) -> ZeorResult<ArtifactRecord> {
        let filename = sanitize_filename(&input.filename, &input.title);
        let kind = input.kind.unwrap_or_else(|| infer_kind(&filename, &input.mime_type));
        let mime_type = input
            .mime_type
            .filter(|m| !m.trim().is_empty())
            .unwrap_or_else(|| infer_mime(&filename, &kind));

        let id = if input.id.trim().is_empty() {
            uuid::Uuid::new_v4().to_string()
        } else {
            input.id.trim().to_string()
        };

        let title = if input.title.trim().is_empty() {
            filename.clone()
        } else {
            input.title.trim().to_string()
        };

        let record = ArtifactRecord {
            id: id.clone(),
            title,
            filename,
            kind,
            mime_type,
            size_bytes: input.content.len(),
            content: input.content,
            created_by: input.created_by.unwrap_or_else(|| "user".to_string()),
            updated_at: Utc::now().to_rfc3339(),
        };

        let mut items = self.list(workspace_root);
        if let Some(existing) = items.iter_mut().find(|a| a.id == id) {
            *existing = record.clone();
        } else {
            items.insert(0, record.clone());
        }
        items.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
        if items.len() > MAX_ARTIFACTS_PER_WORKSPACE {
            items.truncate(MAX_ARTIFACTS_PER_WORKSPACE);
        }

        self.write_manifest(workspace_root, &items)?;
        Ok(record)
    }

    pub fn delete(&self, workspace_root: &Path, id: &str) -> ZeorResult<Vec<ArtifactRecord>> {
        let mut items = self.list(workspace_root);
        items.retain(|a| a.id != id);
        self.write_manifest(workspace_root, &items)?;
        Ok(items)
    }

    pub fn export_to_workspace(
        &self,
        workspace_root: &Path,
        id: &str,
        relative_target: Option<&str>,
    ) -> ZeorResult<String> {
        let items = self.list(workspace_root);
        let artifact = items.into_iter().find(|a| a.id == id).ok_or_else(|| {
            ZeorError::new("ARTIFACT_NOT_FOUND", format!("Artifact '{id}' not found"), false)
        })?;

        let target_rel = relative_target
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&artifact.filename);
        let dest = resolve_confined_path(workspace_root, target_rel)?;
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent).map_err(|e| {
                ZeorError::new("FS_WRITE_ERROR", format!("Failed creating parent dir: {e}"), false)
            })?;
        }

        if let Some(bytes) = decode_data_uri_base64(&artifact.content) {
            fs::write(&dest, bytes).map_err(|e| {
                ZeorError::new("FS_WRITE_ERROR", format!("Failed exporting artifact bytes: {e}"), false)
            })?;
        } else {
            fs::write(&dest, artifact.content.as_bytes()).map_err(|e| {
                ZeorError::new("FS_WRITE_ERROR", format!("Failed exporting artifact text: {e}"), false)
            })?;
        }

        let root_canon = fs::canonicalize(workspace_root).unwrap_or_else(|_| workspace_root.to_path_buf());
        let dest_canon = fs::canonicalize(&dest).unwrap_or_else(|_| dest.clone());
        Ok(dest_canon
            .strip_prefix(&root_canon)
            .or_else(|_| dest.strip_prefix(workspace_root))
            .unwrap_or(&dest)
            .to_string_lossy()
            .replace('\\', "/"))
    }

    fn write_manifest(&self, workspace_root: &Path, items: &[ArtifactRecord]) -> ZeorResult<()> {
        let dir = self.workspace_dir(workspace_root);
        fs::create_dir_all(&dir).map_err(|e| {
            ZeorError::new("ARTIFACT_IO_ERROR", format!("Failed creating artifact dir: {e}"), false)
        })?;
        let raw = serde_json::to_string_pretty(items).map_err(|e| {
            ZeorError::new("ARTIFACT_SERIALIZE_ERROR", format!("Failed serializing artifacts: {e}"), false)
        })?;
        fs::write(self.manifest_file(workspace_root), raw).map_err(|e| {
            ZeorError::new("ARTIFACT_IO_ERROR", format!("Failed writing artifacts: {e}"), false)
        })
    }

    fn workspace_dir(&self, workspace_root: &Path) -> PathBuf {
        let norm = fs::canonicalize(workspace_root).unwrap_or_else(|_| workspace_root.to_path_buf());
        let hash = fnv1a_64(norm.to_string_lossy().to_lowercase().as_bytes());
        self.root_dir.join(format!("ws-{hash:016x}"))
    }

    fn manifest_file(&self, workspace_root: &Path) -> PathBuf {
        self.workspace_dir(workspace_root).join("manifest.json")
    }
}

pub fn infer_kind(filename: &str, mime_type: &Option<String>) -> ArtifactKind {
    let lower = filename.to_ascii_lowercase();
    if let Some(m) = mime_type {
        let ml = m.to_ascii_lowercase();
        if ml.starts_with("image/") {
            return ArtifactKind::Image;
        }
        if ml == "text/markdown" {
            return ArtifactKind::Markdown;
        }
        if ml == "text/html" {
            return ArtifactKind::Html;
        }
    }
    if lower.ends_with(".md") || lower.ends_with(".markdown") {
        ArtifactKind::Markdown
    } else if matches_ext(&lower, &[".png", ".jpg", ".jpeg", ".gif", ".webp", ".svg", ".bmp"]) {
        ArtifactKind::Image
    } else if lower.ends_with(".html") || lower.ends_with(".htm") {
        ArtifactKind::Html
    } else if matches_ext(
        &lower,
        &[
            ".rs", ".ts", ".tsx", ".js", ".jsx", ".py", ".css", ".json", ".toml", ".yaml", ".yml",
            ".sql", ".sh", ".ps1",
        ],
    ) {
        ArtifactKind::Code
    } else {
        ArtifactKind::File
    }
}

fn infer_mime(filename: &str, kind: &ArtifactKind) -> String {
    let lower = filename.to_ascii_lowercase();
    if lower.ends_with(".svg") {
        return "image/svg+xml".to_string();
    }
    if lower.ends_with(".png") {
        return "image/png".to_string();
    }
    if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
        return "image/jpeg".to_string();
    }
    if lower.ends_with(".webp") {
        return "image/webp".to_string();
    }
    match kind {
        ArtifactKind::Markdown => "text/markdown".to_string(),
        ArtifactKind::Image => "image/png".to_string(),
        ArtifactKind::Html => "text/html".to_string(),
        ArtifactKind::Code => "text/plain".to_string(),
        ArtifactKind::File => "application/octet-stream".to_string(),
    }
}

fn matches_ext(lower: &str, exts: &[&str]) -> bool {
    exts.iter().any(|ext| lower.ends_with(ext))
}

fn sanitize_filename(filename: &str, fallback_title: &str) -> String {
    let candidate = if filename.trim().is_empty() {
        fallback_title
    } else {
        filename
    };
    let clean: String = candidate
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = clean.trim_matches('.').to_string();
    if trimmed.is_empty() {
        "artifact.md".to_string()
    } else {
        trimmed
    }
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

fn decode_data_uri_base64(input: &str) -> Option<Vec<u8>> {
    let (_, b64_part) = input.strip_prefix("data:")?.split_once(";base64,")?;
    decode_base64(b64_part)
}

pub fn decode_base64(input: &str) -> Option<Vec<u8>> {
    let mut table = [255u8; 256];
    for (i, b) in b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/"
        .iter()
        .enumerate()
    {
        table[usize::from(*b)] = i as u8;
    }

    let cleaned: Vec<u8> = input
        .bytes()
        .filter(|b| !b.is_ascii_whitespace())
        .collect();
    if cleaned.is_empty() {
        return Some(Vec::new());
    }

    let mut out = Vec::with_capacity((cleaned.len() / 4) * 3);
    let mut buf = 0u32;
    let mut bits = 0u8;

    for b in cleaned {
        if b == b'=' {
            break;
        }
        let val = table[usize::from(b)];
        if val == 255 {
            return None;
        }
        buf = (buf << 6) | u32::from(val);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
            buf &= (1 << bits) - 1;
        }
    }
    Some(out)
}
