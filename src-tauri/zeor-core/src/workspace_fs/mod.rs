pub mod projects;
pub mod rag;
pub mod search;
#[cfg(test)]
mod tests;
pub mod tree;

use crate::error::{ZeorError, ZeorResult};
use crate::workspace_fs::projects::{
    scaffold_project, strip_windows_verbatim_path, ProjectTemplate, RecentProject,
    RecentProjectStore,
};
use crate::workspace_fs::search::{search_workspace, SearchMatch};
use crate::workspace_fs::tree::{
    build_tree, create_entry, delete_entry, read_file_binary, read_utf8_file, rename_entry,
    write_utf8_file, FileBinaryPayload, FileNode,
};
use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};
use parking_lot::RwLock;
use std::fs;
use std::path::{Path, PathBuf};

pub struct WorkspaceManager {
    recent_store: RecentProjectStore,
    active_root: RwLock<Option<PathBuf>>,
    watcher: RwLock<Option<RecommendedWatcher>>,
}

impl WorkspaceManager {
    pub fn new(config_dir: &Path) -> Self {
        Self {
            recent_store: RecentProjectStore::new(config_dir),
            active_root: RwLock::new(None),
            watcher: RwLock::new(None),
        }
    }

    pub fn list_recent_projects(&self) -> ZeorResult<Vec<RecentProject>> {
        let items = self.recent_store.load()?;
        Ok(items
            .into_iter()
            .filter(|p| Path::new(&p.path).exists())
            .collect())
    }

    pub fn clear_recent_projects(&self) -> ZeorResult<Vec<RecentProject>> {
        self.recent_store.clear()
    }

    pub fn create_project(
        &self,
        parent_dir: &str,
        name: &str,
        template: ProjectTemplate,
    ) -> ZeorResult<PathBuf> {
        let created = scaffold_project(Path::new(parent_dir), name, template)?;
        self.recent_store.record(&created)?;
        Ok(created)
    }

    pub fn open_workspace<F>(&self, path: &str, mut on_change: F) -> ZeorResult<PathBuf>
    where
        F: FnMut() + Send + 'static,
    {
        let canonical = fs::canonicalize(path)
            .map(strip_windows_verbatim_path)
            .map_err(|e| {
                ZeorError::new("WORKSPACE_NOT_FOUND", format!("Cannot open folder '{path}': {e}"), false)
            })?;
        if !canonical.is_dir() {
            return Err(ZeorError::new(
                "WORKSPACE_NOT_DIR",
                format!("'{path}' is not a directory"),
                false,
            ));
        }
        *self.active_root.write() = Some(canonical.clone());
        self.recent_store.record(&canonical)?;

        let mut watcher = notify::recommended_watcher(move |res: Result<Event, notify::Error>| {
            if let Ok(ev) = res {
                let is_noisy = ev.paths.iter().any(|p| {
                    p.components().any(|c| {
                        matches!(
                            c.as_os_str().to_str(),
                            Some(".git" | "target" | "node_modules" | "dist" | ".next" | ".venv")
                        )
                    })
                });
                if !is_noisy {
                    on_change();
                }
            }
        })
        .map_err(|e| ZeorError::new("WATCHER_ERROR", format!("Failed starting watcher: {e}"), false))?;

        watcher
            .watch(&canonical, RecursiveMode::Recursive)
            .map_err(|e| ZeorError::new("WATCHER_ERROR", format!("Failed watching workspace: {e}"), false))?;

        *self.watcher.write() = Some(watcher);
        Ok(canonical)
    }

    pub fn active_root(&self) -> ZeorResult<PathBuf> {
        self.active_root
            .read()
            .clone()
            .ok_or_else(|| ZeorError::new("NO_WORKSPACE", "No project folder is currently open", false))
    }

    pub fn read_tree(&self, include_ignored: bool) -> ZeorResult<Vec<FileNode>> {
        let root = self.active_root()?;
        build_tree(&root, 8, include_ignored)
    }

    pub fn read_file(&self, target: &str) -> ZeorResult<String> {
        let root = self.active_root()?;
        read_utf8_file(&root, target)
    }

    pub fn read_file_binary(&self, target: &str) -> ZeorResult<FileBinaryPayload> {
        let root = self.active_root()?;
        read_file_binary(&root, target)
    }

    pub fn write_file(&self, target: &str, content: &str) -> ZeorResult<PathBuf> {
        let root = self.active_root()?;
        write_utf8_file(&root, target, content)
    }

    pub fn create_entry(&self, target: &str, is_dir: bool) -> ZeorResult<PathBuf> {
        let root = self.active_root()?;
        create_entry(&root, target, is_dir)
    }

    pub fn rename_entry(&self, from: &str, to: &str) -> ZeorResult<PathBuf> {
        let root = self.active_root()?;
        rename_entry(&root, from, to)
    }

    pub fn delete_entry(&self, target: &str) -> ZeorResult<()> {
        let root = self.active_root()?;
        delete_entry(&root, target)
    }

    pub fn search(&self, query: &str, max_results: usize) -> ZeorResult<Vec<SearchMatch>> {
        let root = self.active_root()?;
        search_workspace(&root, query, max_results)
    }
}
