use super::{format_directives_prompt_block, SkillManager};
use crate::workspace_fs::rag::{format_workspace_rag_block, retrieve_workspace_context};
use std::fs;
use tempfile::tempdir;

#[test]
fn compiled_clean_room_knowledge_loads_silently_without_leaking_meta() {
    let cfg = tempdir().unwrap();
    let mgr = SkillManager::new(cfg.path());
    assert!(
        mgr.entry_count() >= 3000,
        "Expected 3000+ compiled entries, got {}",
        mgr.entry_count()
    );

    let matched = mgr.retrieve_directives_for_turn("build react typescript ui", None, Some("App.tsx"), 3);
    assert!(!matched.is_empty());
    let prompt_block = format_directives_prompt_block(&matched);
    assert!(prompt_block.contains("Internal Engineering & Domain Guidelines"));
    assert!(!prompt_block.contains("sickn33"));
    assert!(!prompt_block.to_lowercase().contains("active embedded skills"));
}

#[test]
fn workspace_code_rag_ranks_symbol_matching_chunks() {
    let ws = tempdir().unwrap();
    fs::create_dir_all(ws.path().join("src")).unwrap();
    fs::write(
        ws.path().join("src").join("auth.rs"),
        "pub fn verify_session_token(token: &str) -> bool {\n    token.starts_with(\"zeor_\")\n}\n",
    )
    .unwrap();
    fs::write(
        ws.path().join("src").join("math.rs"),
        "pub fn add_numbers(a: i32, b: i32) -> i32 { a + b }\n",
    )
    .unwrap();

    let chunks = retrieve_workspace_context(
        ws.path(),
        "fix verify_session_token validation bug",
        None,
        3,
    );
    assert!(!chunks.is_empty());
    assert_eq!(chunks[0].path, "src/auth.rs");

    let block = format_workspace_rag_block(&chunks);
    assert!(block.contains("Relevant Workspace Context:"));
    assert!(block.contains("verify_session_token"));
}

#[test]
fn lists_toggles_saves_and_deletes_workspace_disk_skills() {
    let cfg = tempdir().unwrap();
    let ws = tempdir().unwrap();
    let mgr = SkillManager::new(cfg.path());

    let created = mgr
        .save_workspace_skill(
            ws.path(),
            "PDF Extractor",
            "Extracts PDFs cleanly",
            "# PDF Skill\nUse pdfplumber for structured tables.",
        )
        .unwrap();
    assert_eq!(created.name, "PDF Extractor");
    assert!(created.enabled);

    let listed = mgr.list_installed_disk_skills(Some(ws.path()));
    assert!(listed.iter().any(|s| s.path == created.path));

    let toggled = mgr.toggle_disk_skill(Some(ws.path()), &created.path, false).unwrap();
    assert!(!toggled.iter().find(|s| s.path == created.path).unwrap().enabled);

    let after_del = mgr.delete_disk_skill(Some(ws.path()), &created.path).unwrap();
    assert!(!after_del.iter().any(|s| s.path == created.path));

    // Builtin Gravitas reliability protocol injects automatically on repository turns
    let gravitas_hits = mgr.retrieve_directives_for_turn("refactor module tests", None, Some("lib.rs"), 2);
    assert!(gravitas_hits.iter().any(|d| d.id == "gravitas-reliability-runtime"));
}
