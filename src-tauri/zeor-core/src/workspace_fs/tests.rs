use super::projects::{strip_windows_verbatim_str, ProjectTemplate};
use super::tree::resolve_confined_path;
use super::WorkspaceManager;
use std::fs;
use tempfile::tempdir;

#[test]
fn scaffold_and_open_project_records_recent_and_builds_tree() {
    let cfg_dir = tempdir().unwrap();
    let projects_parent = tempdir().unwrap();
    let mgr = WorkspaceManager::new(cfg_dir.path());

    let project_path = mgr
        .create_project(
            projects_parent.path().to_str().unwrap(),
            "demo-rust",
            ProjectTemplate::RustCargo,
        )
        .unwrap();
    assert!(project_path.join("Cargo.toml").exists());
    assert!(project_path.join("src/main.rs").exists());

    mgr.open_workspace(project_path.to_str().unwrap(), || {}).unwrap();

    let recent = mgr.list_recent_projects().unwrap();
    assert_eq!(recent.len(), 1);
    assert_eq!(recent[0].name, "demo-rust");
    assert!(!recent[0].path.starts_with(r"\\?\"));
    assert_eq!(
        strip_windows_verbatim_str(r"\\?\C:\Users\lenovo\Documents\L1\2"),
        r"C:\Users\lenovo\Documents\L1\2"
    );

    let tree = mgr.read_tree(false).unwrap();
    assert!(tree.iter().any(|n| n.name == "src" && n.is_dir));
    assert!(tree.iter().any(|n| n.name == "Cargo.toml" && !n.is_dir));
}

#[test]
fn workspace_blocks_path_traversal_and_binary_reads() {
    let cfg_dir = tempdir().unwrap();
    let proj_dir = tempdir().unwrap();
    let mgr = WorkspaceManager::new(cfg_dir.path());
    mgr.open_workspace(proj_dir.path().to_str().unwrap(), || {}).unwrap();

    let escape = resolve_confined_path(proj_dir.path(), "../../outside.txt");
    assert!(escape.is_err());
    assert_eq!(escape.unwrap_err().code, "PATH_OUT_OF_SCOPE");

    #[cfg(target_os = "windows")]
    let abs_outside = resolve_confined_path(proj_dir.path(), "C:\\Windows\\System32\\drivers\\etc\\hosts");
    #[cfg(not(target_os = "windows"))]
    let abs_outside = resolve_confined_path(proj_dir.path(), "/etc/hosts");
    assert!(abs_outside.is_err());

    fs::write(proj_dir.path().join("bin.dat"), [0u8, 159, 146, 150]).unwrap();
    let bin_read = mgr.read_file("bin.dat");
    assert!(bin_read.is_err());
    assert_eq!(bin_read.unwrap_err().code, "BINARY_FILE");

    fs::write(proj_dir.path().join("doc.pdf"), b"%PDF-1.4 sample").unwrap();
    let pdf = mgr.read_file_binary("doc.pdf").unwrap();
    assert_eq!(pdf.mime_type, "application/pdf");
    assert!(!pdf.base64.is_empty());
}

#[test]
fn crud_and_gitignore_search_work_in_workspace() {
    let cfg_dir = tempdir().unwrap();
    let proj_dir = tempdir().unwrap();
    let mgr = WorkspaceManager::new(cfg_dir.path());
    mgr.open_workspace(proj_dir.path().to_str().unwrap(), || {}).unwrap();

    mgr.write_file(".gitignore", "ignored.log\n").unwrap();
    mgr.write_file("ignored.log", "ZEOR_FIND_ME\n").unwrap();
    mgr.write_file("src/app.ts", "export const token = 'ZEOR_FIND_ME';\n").unwrap();

    let hits = mgr.search("ZEOR_FIND_ME", 50).unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].path, "src/app.ts");
    assert_eq!(hits[0].line, 1);

    mgr.rename_entry("src/app.ts", "src/main.ts").unwrap();
    assert!(mgr.read_file("src/main.ts").unwrap().contains("ZEOR_FIND_ME"));

    mgr.delete_entry("src/main.ts").unwrap();
    assert!(mgr.read_file("src/main.ts").is_err());
}
