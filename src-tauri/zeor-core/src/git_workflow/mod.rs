#[cfg(test)]
mod tests;

use crate::error::{ZeorError, ZeorResult};
use crate::workspace_fs::projects::strip_windows_verbatim_path;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitFileChange {
    pub path: String,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitWorktreeEntry {
    pub path: String,
    pub branch: String,
    pub head: String,
    pub is_main: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitStatusSnapshot {
    pub git_available: bool,
    pub is_repo: bool,
    pub branch: String,
    pub ahead: usize,
    pub behind: usize,
    pub changed_files: Vec<GitFileChange>,
    pub branches: Vec<String>,
    pub worktrees: Vec<GitWorktreeEntry>,
    pub unified_diff: String,
}

pub fn resolve_git_executable() -> Option<PathBuf> {
    if let Ok(path_var) = std::env::var("PATH") {
        let exe_name = if cfg!(windows) { "git.exe" } else { "git" };
        for dir in std::env::split_paths(&path_var) {
            let cand = dir.join(exe_name);
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    #[cfg(windows)]
    {
        let mut candidates = vec![
            PathBuf::from(r"C:\Program Files\Git\cmd\git.exe"),
            PathBuf::from(r"C:\Program Files\Git\bin\git.exe"),
            PathBuf::from(r"C:\Program Files (x86)\Git\cmd\git.exe"),
        ];
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            candidates.push(PathBuf::from(&local).join(r"Programs\Git\cmd\git.exe"));
        }
        if let Ok(profile) = std::env::var("USERPROFILE") {
            candidates.push(PathBuf::from(&profile).join(r"scoop\apps\git\current\cmd\git.exe"));
        }
        for cand in candidates {
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    #[cfg(not(windows))]
    {
        for p in ["/usr/bin/git", "/usr/local/bin/git", "/opt/homebrew/bin/git"] {
            let pb = PathBuf::from(p);
            if pb.is_file() {
                return Some(pb);
            }
        }
    }
    None
}

fn run_git_cmd(git_exe: &Path, cwd: &Path, args: &[&str]) -> ZeorResult<String> {
    let mut cmd = Command::new(git_exe);
    cmd.current_dir(cwd).args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.output().map_err(|e| {
        ZeorError::new("GIT_EXEC_ERROR", format!("Failed invoking git: {e}"), false)
    })?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
        let detail = if !stderr.is_empty() { stderr } else { stdout };
        return Err(ZeorError::new(
            "GIT_COMMAND_FAILED",
            if detail.is_empty() {
                format!("git {} failed", args.join(" "))
            } else {
                detail
            },
            false,
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).to_string())
}

pub fn git_status_snapshot(root: &Path) -> GitStatusSnapshot {
    let Some(git_exe) = resolve_git_executable() else {
        return GitStatusSnapshot {
            git_available: false,
            is_repo: root.join(".git").exists(),
            branch: String::new(),
            ahead: 0,
            behind: 0,
            changed_files: vec![],
            branches: vec![],
            worktrees: vec![],
            unified_diff: String::new(),
        };
    };

    let is_repo = run_git_cmd(&git_exe, root, &["rev-parse", "--is-inside-work-tree"])
        .map(|s| s.trim() == "true")
        .unwrap_or(false);
    if !is_repo {
        return GitStatusSnapshot {
            git_available: true,
            is_repo: false,
            branch: String::new(),
            ahead: 0,
            behind: 0,
            changed_files: vec![],
            branches: vec![],
            worktrees: vec![],
            unified_diff: String::new(),
        };
    }

    let porcelain =
        run_git_cmd(&git_exe, root, &["status", "--porcelain=v1", "-b"]).unwrap_or_default();
    let (branch, ahead, behind, changed_files) = parse_porcelain_status(&porcelain);

    let branch_raw =
        run_git_cmd(&git_exe, root, &["branch", "--format=%(refname:short)"]).unwrap_or_default();
    let branches: Vec<String> = branch_raw
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(ToString::to_string)
        .collect();

    let wt_raw = run_git_cmd(&git_exe, root, &["worktree", "list", "--porcelain"]).unwrap_or_default();
    let worktrees = parse_worktree_list(&wt_raw);

    let unified_diff = run_git_cmd(&git_exe, root, &["diff", "HEAD"])
        .or_else(|_| run_git_cmd(&git_exe, root, &["diff"]))
        .unwrap_or_default()
        .chars()
        .take(36_000)
        .collect();

    GitStatusSnapshot {
        git_available: true,
        is_repo: true,
        branch,
        ahead,
        behind,
        changed_files,
        branches,
        worktrees,
        unified_diff,
    }
}

pub fn git_init_repo(root: &Path) -> ZeorResult<GitStatusSnapshot> {
    let git_exe = require_git_exe()?;
    run_git_cmd(&git_exe, root, &["init"])?;
    Ok(git_status_snapshot(root))
}

pub fn git_checkout_branch(root: &Path, branch: &str, create: bool) -> ZeorResult<GitStatusSnapshot> {
    let git_exe = require_git_exe()?;
    let trimmed = branch.trim();
    if trimmed.is_empty() {
        return Err(ZeorError::new("INVALID_BRANCH", "Branch name cannot be empty", false));
    }
    if create {
        run_git_cmd(&git_exe, root, &["checkout", "-b", trimmed])?;
    } else {
        run_git_cmd(&git_exe, root, &["checkout", trimmed])?;
    }
    Ok(git_status_snapshot(root))
}

pub fn git_commit_and_push(root: &Path, message: &str, push: bool) -> ZeorResult<GitStatusSnapshot> {
    let git_exe = require_git_exe()?;
    let msg = message.trim();
    if msg.is_empty() {
        return Err(ZeorError::new("INVALID_COMMIT", "Commit message is required", false));
    }
    run_git_cmd(&git_exe, root, &["add", "-A"])?;
    run_git_cmd(&git_exe, root, &["commit", "-m", msg])?;
    if push {
        run_git_cmd(&git_exe, root, &["push"])?;
    }
    Ok(git_status_snapshot(root))
}

pub fn git_create_worktree(root: &Path, branch: &str) -> ZeorResult<PathBuf> {
    let git_exe = require_git_exe()?;
    let trimmed = branch.trim();
    if trimmed.is_empty() {
        return Err(ZeorError::new("INVALID_BRANCH", "Worktree branch name is required", false));
    }
    let clean_folder: String = trimmed
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '-' })
        .collect();
    let base_name = root
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("project");
    let wt_parent = root
        .parent()
        .unwrap_or(root)
        .join(format!("{base_name}-worktrees"));
    fs::create_dir_all(&wt_parent).map_err(|e| {
        ZeorError::new("WORKTREE_IO_ERROR", format!("Failed creating worktrees dir: {e}"), false)
    })?;
    let wt_path = wt_parent.join(&clean_folder);
    let wt_str = wt_path.to_string_lossy().to_string();

    if run_git_cmd(&git_exe, root, &["worktree", "add", "-b", trimmed, &wt_str]).is_err() {
        run_git_cmd(&git_exe, root, &["worktree", "add", &wt_str, trimmed])?;
    }
    Ok(strip_windows_verbatim_path(wt_path))
}

pub fn git_remove_worktree(root: &Path, worktree_path: &str) -> ZeorResult<GitStatusSnapshot> {
    let git_exe = require_git_exe()?;
    run_git_cmd(&git_exe, root, &["worktree", "remove", "--force", worktree_path])?;
    Ok(git_status_snapshot(root))
}

fn require_git_exe() -> ZeorResult<PathBuf> {
    resolve_git_executable().ok_or_else(|| {
        ZeorError::new(
            "GIT_NOT_FOUND",
            "Git CLI was not found on PATH or standard install locations",
            false,
        )
    })
}

pub fn parse_porcelain_status(raw: &str) -> (String, usize, usize, Vec<GitFileChange>) {
    let mut branch = String::from("main");
    let mut ahead = 0usize;
    let mut behind = 0usize;
    let mut files = Vec::new();

    for line in raw.lines() {
        if let Some(rest) = line.strip_prefix("## ") {
            let head_part = rest.split("...").next().unwrap_or(rest).trim();
            if let Some(b) = head_part.strip_prefix("No commits yet on ") {
                branch = b.trim().to_string();
            } else if !head_part.is_empty() {
                branch = head_part.to_string();
            }
            if let Some(bracket_start) = rest.find('[') {
                let bracket = &rest[bracket_start..];
                for chunk in bracket.trim_matches(['[', ']']).split(',') {
                    let c = chunk.trim();
                    if let Some(n) = c.strip_prefix("ahead ") {
                        ahead = n.trim().parse().unwrap_or(0);
                    } else if let Some(n) = c.strip_prefix("behind ") {
                        behind = n.trim().parse().unwrap_or(0);
                    }
                }
            }
        } else if line.len() >= 4 {
            let status = line[..2].trim().to_string();
            let path = line[3..].trim().trim_matches('"').to_string();
            if !path.is_empty() {
                files.push(GitFileChange { path, status });
            }
        }
    }
    (branch, ahead, behind, files)
}

pub fn parse_worktree_list(raw: &str) -> Vec<GitWorktreeEntry> {
    let mut entries = Vec::new();
    let mut cur_path = String::new();
    let mut cur_head = String::new();
    let mut cur_branch = String::new();

    let flush = |entries: &mut Vec<GitWorktreeEntry>, p: &mut String, h: &mut String, b: &mut String| {
        if !p.is_empty() {
            entries.push(GitWorktreeEntry {
                path: p.clone(),
                head: h.clone(),
                branch: b.clone(),
                is_main: entries.is_empty(),
            });
            p.clear();
            h.clear();
            b.clear();
        }
    };

    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            flush(&mut entries, &mut cur_path, &mut cur_head, &mut cur_branch);
        } else if let Some(p) = trimmed.strip_prefix("worktree ") {
            flush(&mut entries, &mut cur_path, &mut cur_head, &mut cur_branch);
            cur_path = p.trim().to_string();
        } else if let Some(h) = trimmed.strip_prefix("HEAD ") {
            cur_head = h.trim().chars().take(8).collect();
        } else if let Some(b) = trimmed.strip_prefix("branch ") {
            cur_branch = b.trim().strip_prefix("refs/heads/").unwrap_or(b.trim()).to_string();
        }
    }
    flush(&mut entries, &mut cur_path, &mut cur_head, &mut cur_branch);
    entries
}
