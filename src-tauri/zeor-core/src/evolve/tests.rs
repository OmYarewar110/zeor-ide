use super::*;
use serde_json::json;

fn temp_test_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "zeor-evolve-{tag}-{}",
        Utc::now().timestamp_nanos_opt().unwrap_or(1)
    ));
    let _ = fs::create_dir_all(&dir);
    dir
}

#[test]
fn separated_vectors_stay_isolated_and_budgeted() {
    let cfg = temp_test_dir("isolated");
    let ws = temp_test_dir("ws");
    let engine = EvolveEngine::new(&cfg);
    let skills_mgr = SkillManager::new(&cfg);

    engine
        .upsert_skill(
            Some(&ws),
            Some(&skills_mgr),
            "rust-async-tuning",
            "Optimize tokio spawn and lock contention in Rust backends",
            "Always avoid holding parking_lot Mutex across .await points.",
            vec!["**/*.rs".to_string()],
            "user",
            true,
        )
        .expect("skill upsert succeeds");

    engine
        .upsert_custom_tool(
            "cargo_timings",
            "Measure slow Rust crates in workspace",
            json!({ "type": "object", "properties": { "crate": { "type": "string" } } }),
            "powershell",
            "Write-Output 'ok'",
        )
        .expect("custom tool upsert succeeds");

    engine.upsert_harness_pattern("verification", "Always run cargo test --offline after Rust edits");

    assert!(engine.evolve_dir().join("skills_vector.json").exists());
    assert!(engine.evolve_dir().join("tools_vector.json").exists());
    assert!(engine.evolve_dir().join("harness_vector.json").exists());
    assert!(engine.evolve_dir().join("custom_tools/cargo_timings.ps1").exists());

    let skill_recall = engine.recall_store("skills", "tokio lock", Some("src/lib.rs"), 3).unwrap();
    let tool_recall = engine.recall_store("tools", "rust crates", None, 3).unwrap();
    let harness_recall = engine.recall_store("harness", "cargo test", None, 3).unwrap();

    assert!(skill_recall.contains("rust-async-tuning"));
    assert!(!skill_recall.contains("custom__cargo_timings"));
    assert!(tool_recall.contains("custom__cargo_timings"));
    assert!(!tool_recall.contains("rust-async-tuning"));
    assert!(harness_recall.contains("cargo test --offline"));

    let prompt_ctx = engine.format_prompt_context("optimize rust tokio crates", Some("src/lib.rs"));
    assert!(prompt_ctx.contains("[1/3] Skill Memory Vector"));
    assert!(prompt_ctx.contains("[2/3] Tool Memory Vector"));
    assert!(prompt_ctx.contains("[3/3] Harness Evolution Vector"));
    assert!(prompt_ctx.len() < 2_300);

    let _ = fs::remove_dir_all(&cfg);
    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn hard_task_evolves_skill_into_vector_and_workspace_disk() {
    let cfg = temp_test_dir("hard-task");
    let ws = temp_test_dir("hard-ws");
    let engine = EvolveEngine::new(&cfg);
    let skills_mgr = SkillManager::new(&cfg);

    let report = engine.record_turn_evolution(
        &ws,
        "Fix Windows verbatim path stripping and update frontend test assertions",
        "Normalized Windows \\\\?\\ prefix and updated App.test.tsx.",
        &["src-tauri/zeor-core/src/lib.rs".to_string(), "src/App.test.tsx".to_string()],
        &["cargo test --offline".to_string()],
        &["read_file".to_string(), "edit_file".to_string(), "run_command".to_string()],
        true,
        &skills_mgr,
    );

    let evolved_name = report.evolved_skill_name.expect("hard task should evolve skill");
    assert!(evolved_name.starts_with("evolved-"));
    assert!(report.learned_patterns >= 2);

    let disk_skills = skills_mgr.list_installed_disk_skills(Some(&ws));
    assert!(disk_skills.iter().any(|s| s.name == evolved_name));

    let snap = engine.snapshot();
    assert!(snap.skills.iter().any(|s| s.name == evolved_name && s.origin == "ai_evolved"));

    let _ = fs::remove_dir_all(&cfg);
    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn reset_store_clears_individual_or_all_vectors_cleanly() {
    let cfg = temp_test_dir("reset");
    let engine = EvolveEngine::new(&cfg);

    engine
        .upsert_skill(None, None, "s1", "d1", "inst1", vec![], "user", false)
        .unwrap();
    engine
        .upsert_custom_tool("my_tool", "desc", json!({}), "powershell", "Write-Output 1")
        .unwrap();
    engine.upsert_harness_pattern("stack", "Rust + React");

    let after_skills = engine.reset_store("skills").unwrap();
    assert!(after_skills.skills.is_empty());
    assert_eq!(after_skills.custom_tools.len(), 1);
    assert_eq!(after_skills.harness_patterns.len(), 1);

    let after_all = engine.reset_store("all").unwrap();
    assert!(after_all.skills.is_empty());
    assert!(after_all.custom_tools.is_empty());
    assert!(after_all.harness_patterns.is_empty());
    assert!(!cfg.join("evolve/custom_tools/my_tool.ps1").exists());

    let _ = fs::remove_dir_all(&cfg);
}
