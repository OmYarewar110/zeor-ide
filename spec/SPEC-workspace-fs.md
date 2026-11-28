# Spec: workspace-fs — V1

## Objective
Manage Zeor IDE's project lifecycle (recent projects, open folder, create new project) and provide safe, fast workspace filesystem operations for the explorer tree, Monaco editor, and AI agent tools.

### Assumptions
1. V1 supports local filesystem directories on Windows (including project creation templates: Empty, Rust Cargo, Node/TypeScript, Web HTML/CSS/JS).
2. All file reads/writes are UTF-8 text files; binary files are detected and flagged cleanly rather than corrupted in the editor.

## Tech Stack
- **Language:** Rust
- **Crates:** `ignore` (respects `.gitignore` for search/tree), `notify` (filesystem change watcher -> Tauri events), `serde`, `walkdir`
- **Tauri IPC:** `list_recent_projects`, `create_project`, `open_workspace`, `read_tree`, `read_file`, `write_file`, `create_entry`, `rename_entry`, `delete_entry`, `search_workspace`

## Commands
```powershell
cargo test --manifest-path src-tauri/Cargo.toml workspace_fs
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
```

## Project Structure
```text
src-tauri/src/workspace_fs/
├── mod.rs         # WorkspaceState, canonical path resolution & confinement guard
├── projects.rs    # Recent projects persistence & starter project scaffolding
├── tree.rs        # Directory listing, file CRUD, binary detection
├── search.rs      # Text/regex workspace search respecting .gitignore
└── watcher.rs     # File watcher emitting workspace:fs_changed events
```

## Code Style
- Canonicalize every requested path (`std::fs::canonicalize` or parent canonicalization for new files) and assert `.starts_with(&workspace_root)` before any workspace-scoped operation.

## Testing Strategy
- **Tempdir Integration Tests (`cargo test`):** Create temporary project folders and verify scaffold creation, path-traversal rejection (`../outside`), `.gitignore`-aware search, file CRUD, and binary file rejection.

## Boundaries
- **Always:** Canonicalize paths and enforce workspace containment whenever sandboxed or workspace-scoped. Exclude `.git`, `node_modules`, and `target` by default in tree/search unless toggled.
- **Ask first:** Adding heavyweight dependencies (e.g., embedded SQLite) when JSON persistence suffices.
- **Never:** Follow symlinks outside workspace root during AI file tools, or delete files silently without returning structured errors.

## Success Criteria
1. Startup Project Hub lists recent projects, opens any local folder, and creates a new project folder with starter files on disk.
2. Explorer tree reflects creates, renames, deletes, and external edits via live watcher events.
3. Path traversal attempts (`..\\..\\Windows`) are deterministically rejected with `PATH_OUT_OF_SCOPE`.

## Out of Scope (Deferred)
- Git diff gutter / Git commit UI panel (V2 — users can run `git` via integrated terminal or agent in V1).
- Remote SSH / DevContainer workspaces (V2).
