use crate::error::{ZeorError, ZeorResult};
use crate::workspace_fs::projects::{strip_windows_verbatim_path, strip_windows_verbatim_str};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Component, Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileNode {
    pub name: String,
    pub path: String,
    pub relative_path: String,
    pub is_dir: bool,
    pub size: u64,
    #[serde(default)]
    pub children: Vec<FileNode>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileBinaryPayload {
    pub relative_path: String,
    pub mime_type: String,
    pub size_bytes: u64,
    pub base64: String,
}

const MAX_BINARY_READ_BYTES: u64 = 48 * 1024 * 1024;

const DEFAULT_SKIPPED_DIRS: &[&str] = &[
    ".git",
    "node_modules",
    "target",
    "dist",
    "build",
    ".next",
    ".venv",
    "venv",
    "__pycache__",
];

/// Resolve `target` inside `workspace_root` and prevent escaping outside the workspace.
pub fn resolve_confined_path(workspace_root: &Path, target: &str) -> ZeorResult<PathBuf> {
    let canonical_root = fs::canonicalize(workspace_root)
        .map(strip_windows_verbatim_path)
        .map_err(|e| {
            ZeorError::new("WORKSPACE_INVALID", format!("Invalid workspace root: {e}"), false)
        })?;
    let trimmed = target.trim();
    if trimmed.is_empty() || trimmed == "." {
        return Ok(canonical_root);
    }

    let clean_trimmed = strip_windows_verbatim_str(trimmed);
    let raw_path = Path::new(&clean_trimmed);
    let candidate = if raw_path.is_absolute() {
        raw_path.to_path_buf()
    } else {
        canonical_root.join(raw_path)
    };

    // Normalize lexical components before checking disk so non-existent create paths are checked too.
    let normalized = normalize_lexical(&candidate);
    if !normalized.starts_with(&canonical_root) {
        return Err(ZeorError::new(
            "PATH_OUT_OF_SCOPE",
            format!("Path '{trimmed}' escapes active workspace root"),
            false,
        ));
    }

    if normalized.exists() {
        let canonical = fs::canonicalize(&normalized)
            .map(strip_windows_verbatim_path)
            .map_err(|e| {
                ZeorError::new("FS_ERROR", format!("Failed resolving path '{trimmed}': {e}"), false)
            })?;
        if !canonical.starts_with(&canonical_root) {
            return Err(ZeorError::new(
                "PATH_OUT_OF_SCOPE",
                format!("Resolved symlink '{trimmed}' escapes workspace root"),
                false,
            ));
        }
        return Ok(canonical);
    }

    // Verify nearest existing ancestor is also inside canonical_root (guards symlink parent escape).
    let mut ancestor = normalized.parent();
    while let Some(dir) = ancestor {
        if dir.exists() {
            let canonical_parent = fs::canonicalize(dir)
                .map(strip_windows_verbatim_path)
                .map_err(|e| {
                    ZeorError::new("FS_ERROR", format!("Failed resolving ancestor: {e}"), false)
                })?;
            if !canonical_parent.starts_with(&canonical_root) {
                return Err(ZeorError::new(
                    "PATH_OUT_OF_SCOPE",
                    format!("Parent directory of '{trimmed}' escapes workspace root"),
                    false,
                ));
            }
            break;
        }
        ancestor = dir.parent();
    }

    Ok(normalized)
}

fn normalize_lexical(path: &Path) -> PathBuf {
    let mut stack: Vec<Component<'_>> = Vec::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                if let Some(last) = stack.last() {
                    if !matches!(last, Component::Prefix(_) | Component::RootDir) {
                        stack.pop();
                    }
                }
            }
            other => stack.push(other),
        }
    }
    stack.iter().collect()
}

pub fn build_tree(
    workspace_root: &Path,
    max_depth: usize,
    include_ignored: bool,
) -> ZeorResult<Vec<FileNode>> {
    let root = fs::canonicalize(workspace_root)
        .map(strip_windows_verbatim_path)
        .map_err(|e| {
            ZeorError::new("WORKSPACE_INVALID", format!("Invalid workspace root: {e}"), false)
        })?;
    read_dir_recursive(&root, &root, 0, max_depth, include_ignored)
}

fn read_dir_recursive(
    root: &Path,
    dir: &Path,
    depth: usize,
    max_depth: usize,
    include_ignored: bool,
) -> ZeorResult<Vec<FileNode>> {
    if depth >= max_depth {
        return Ok(Vec::new());
    }
    let entries = fs::read_dir(dir).map_err(|e| {
        ZeorError::new("FS_READ_ERROR", format!("Failed reading directory {}: {e}", dir.display()), false)
    })?;

    let mut nodes = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        let meta = match entry.metadata() {
            Ok(m) => m,
            Err(_) => continue,
        };
        let is_dir = meta.is_dir();
        if !include_ignored && is_dir && DEFAULT_SKIPPED_DIRS.contains(&name.as_str()) {
            continue;
        }
        let rel = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        let children = if is_dir {
            read_dir_recursive(root, &path, depth + 1, max_depth, include_ignored)?
        } else {
            Vec::new()
        };
        nodes.push(FileNode {
            name,
            path: path.to_string_lossy().to_string(),
            relative_path: rel,
            is_dir,
            size: if is_dir { 0 } else { meta.len() },
            children,
        });
    }

    nodes.sort_by(|a, b| match (a.is_dir, b.is_dir) {
        (true, false) => std::cmp::Ordering::Less,
        (false, true) => std::cmp::Ordering::Greater,
        _ => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
    });

    Ok(nodes)
}

pub fn read_utf8_file(workspace_root: &Path, target: &str) -> ZeorResult<String> {
    let resolved = resolve_confined_path(workspace_root, target)?;
    if !resolved.is_file() {
        return Err(ZeorError::new("NOT_A_FILE", format!("Path is not a file: {target}"), false));
    }
    let bytes = fs::read(&resolved).map_err(|e| {
        ZeorError::new("FS_READ_ERROR", format!("Failed reading '{target}': {e}"), false)
    })?;
    if bytes.iter().take(8192).any(|&b| b == 0) {
        return Err(ZeorError::new("BINARY_FILE", format!("Cannot open binary file '{target}'"), false));
    }
    String::from_utf8(bytes).map_err(|_| {
        ZeorError::new("ENCODING_ERROR", format!("File '{target}' is not valid UTF-8"), false)
    })
}

pub fn read_file_binary(workspace_root: &Path, target: &str) -> ZeorResult<FileBinaryPayload> {
    let resolved = resolve_confined_path(workspace_root, target)?;
    if !resolved.is_file() {
        return Err(ZeorError::new("NOT_A_FILE", format!("Path is not a file: {target}"), false));
    }
    let meta = fs::metadata(&resolved).map_err(|e| {
        ZeorError::new("FS_READ_ERROR", format!("Failed reading metadata for '{target}': {e}"), false)
    })?;
    if meta.len() > MAX_BINARY_READ_BYTES {
        return Err(ZeorError::new(
            "FILE_TOO_LARGE",
            format!("File '{target}' exceeds 48 MB preview limit"),
            false,
        ));
    }
    let bytes = fs::read(&resolved).map_err(|e| {
        ZeorError::new("FS_READ_ERROR", format!("Failed reading '{target}': {e}"), false)
    })?;
    let canonical_root = fs::canonicalize(workspace_root)
        .map(strip_windows_verbatim_path)
        .unwrap_or_else(|_| workspace_root.to_path_buf());
    let relative_path = resolved
        .strip_prefix(&canonical_root)
        .unwrap_or(&resolved)
        .to_string_lossy()
        .replace('\\', "/");
    Ok(FileBinaryPayload {
        relative_path,
        mime_type: infer_mime_type(&resolved).to_string(),
        size_bytes: bytes.len() as u64,
        base64: encode_base64(&bytes),
    })
}

pub fn infer_mime_type(path: &Path) -> &'static str {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "ico" => "image/x-icon",
        "bmp" => "image/bmp",
        "avif" => "image/avif",
        "pdf" => "application/pdf",
        "mp4" | "m4v" => "video/mp4",
        "webm" => "video/webm",
        "mov" => "video/quicktime",
        "ogg" => "video/ogg",
        "mkv" => "video/x-matroska",
        "avi" => "video/x-msvideo",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "html" | "htm" => "text/html",
        "md" | "markdown" => "text/markdown",
        _ => "application/octet-stream",
    }
}

pub fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as usize;
        let b1 = chunk.get(1).copied().unwrap_or(0) as usize;
        let b2 = chunk.get(2).copied().unwrap_or(0) as usize;
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[(triple >> 18) & 0x3f] as char);
        out.push(TABLE[(triple >> 12) & 0x3f] as char);
        out.push(if chunk.len() > 1 { TABLE[(triple >> 6) & 0x3f] as char } else { '=' });
        out.push(if chunk.len() > 2 { TABLE[triple & 0x3f] as char } else { '=' });
    }
    out
}

pub fn write_utf8_file(workspace_root: &Path, target: &str, content: &str) -> ZeorResult<PathBuf> {
    let resolved = resolve_confined_path(workspace_root, target)?;
    if let Some(parent) = resolved.parent() {
        fs::create_dir_all(parent).map_err(|e| {
            ZeorError::new("FS_WRITE_ERROR", format!("Failed creating parent dir: {e}"), false)
        })?;
    }
    fs::write(&resolved, content).map_err(|e| {
        ZeorError::new("FS_WRITE_ERROR", format!("Failed writing '{target}': {e}"), false)
    })?;
    Ok(resolved)
}

pub fn create_entry(workspace_root: &Path, target: &str, is_dir: bool) -> ZeorResult<PathBuf> {
    let resolved = resolve_confined_path(workspace_root, target)?;
    if resolved.exists() {
        return Err(ZeorError::new("ALREADY_EXISTS", format!("Entry already exists: {target}"), false));
    }
    if is_dir {
        fs::create_dir_all(&resolved).map_err(|e| {
            ZeorError::new("FS_WRITE_ERROR", format!("Failed creating directory: {e}"), false)
        })?;
    } else {
        if let Some(parent) = resolved.parent() {
            fs::create_dir_all(parent).map_err(|e| {
                ZeorError::new("FS_WRITE_ERROR", format!("Failed creating parent dir: {e}"), false)
            })?;
        }
        fs::write(&resolved, "").map_err(|e| {
            ZeorError::new("FS_WRITE_ERROR", format!("Failed creating file: {e}"), false)
        })?;
    }
    Ok(resolved)
}

pub fn rename_entry(workspace_root: &Path, from: &str, to: &str) -> ZeorResult<PathBuf> {
    let src = resolve_confined_path(workspace_root, from)?;
    let dst = resolve_confined_path(workspace_root, to)?;
    if !src.exists() {
        return Err(ZeorError::new("NOT_FOUND", format!("Source path not found: {from}"), false));
    }
    if dst.exists() {
        return Err(ZeorError::new("ALREADY_EXISTS", format!("Destination already exists: {to}"), false));
    }
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent).map_err(|e| {
            ZeorError::new("FS_WRITE_ERROR", format!("Failed creating parent dir: {e}"), false)
        })?;
    }
    fs::rename(&src, &dst).map_err(|e| {
        ZeorError::new("FS_WRITE_ERROR", format!("Failed renaming entry: {e}"), false)
    })?;
    Ok(dst)
}

pub fn delete_entry(workspace_root: &Path, target: &str) -> ZeorResult<()> {
    let resolved = resolve_confined_path(workspace_root, target)?;
    let root = fs::canonicalize(workspace_root).map_err(|e| {
        ZeorError::new("WORKSPACE_INVALID", format!("Invalid workspace root: {e}"), false)
    })?;
    if resolved == root {
        return Err(ZeorError::new("FORBIDDEN", "Cannot delete workspace root itself", false));
    }
    if !resolved.exists() {
        return Err(ZeorError::new("NOT_FOUND", format!("Path not found: {target}"), false));
    }
    if resolved.is_dir() {
        fs::remove_dir_all(&resolved).map_err(|e| {
            ZeorError::new("FS_WRITE_ERROR", format!("Failed deleting directory: {e}"), false)
        })?;
    } else {
        fs::remove_file(&resolved).map_err(|e| {
            ZeorError::new("FS_WRITE_ERROR", format!("Failed deleting file: {e}"), false)
        })?;
    }
    Ok(())
}
