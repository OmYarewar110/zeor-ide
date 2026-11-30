use std::fs;
use std::path::Path;
use std::process::Command;
use tempfile::TempDir;
use zeor_factory::cli::{parse_args, CliCommand};
use zeor_factory::compliance::{
    scan_security_and_isolation, validate_feature_only_scope, validate_task_variation,
    verify_repo_compliance, RepoType,
};
use zeor_factory::pipeline::run_factory_pipeline;
use zeor_factory::pipeline::stage5_package::validate_tasks_directory;

fn init_clean_click_repo() -> (TempDir, String) {
    let dir = TempDir::new().unwrap();
    let root = dir.path();
    fs::create_dir_all(root.join("src/click")).unwrap();
    fs::create_dir_all(root.join("tests")).unwrap();
    fs::write(root.join("src/click/__init__.py"), "__version__ = \"8.1.8\"\n").unwrap();
    fs::write(root.join("src/click/core.py"), "class Option:\n    pass\n").unwrap();
    fs::write(root.join("src/click/formatting.py"), "class HelpFormatter:\n    pass\n").unwrap();
    fs::write(root.join("src/click/shell_completion.py"), "class CompletionItem:\n    pass\n").unwrap();
    fs::write(
        root.join("pyproject.toml"),
        "[project]\nname = \"click\"\nversion = \"8.1.8\"\n",
    )
    .unwrap();
    fs::write(root.join("tests/test_basic.py"), "def test_smoke():\n    assert True\n").unwrap();

    run_git(root, &["init"]);
    run_git(root, &["config", "user.name", "Zeor Test"]);
    run_git(root, &["config", "user.email", "test@zeor.dev"]);
    run_git(root, &["add", "."]);
    run_git(root, &["commit", "-m", "clean base commit"]);
    let sha = run_git(root, &["rev-parse", "HEAD"]);
    (dir, sha.trim().to_string())
}

fn run_git(cwd: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .current_dir(cwd)
        .args(args)
        .output()
        .expect("git command should run");
    assert!(
        out.status.success(),
        "git {:?} failed: {}",
        args,
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).to_string()
}

#[test]
fn cli_enforces_starter_repo_allowlist_default_click_and_40_char_sha() {
    let sha = "a".repeat(40);
    let parsed = parse_args([
        "zeor-factory",
        "generate",
        "--repo-path",
        ".",
        "--base-commit",
        &sha,
    ])
    .expect("default click + valid sha succeeds");
    match parsed {
        CliCommand::Generate(g) => {
            assert_eq!(g.repo_type, RepoType::Click);
            assert_eq!(g.count, 5);
        }
        _ => panic!("expected Generate command"),
    }

    for disallowed in ["django", "flask", "fastapi", "react", "java", "kotlin"] {
        let res = parse_args([
            "zeor-factory",
            "generate",
            "--repo-path",
            ".",
            "--repo-type",
            disallowed,
            "--base-commit",
            &sha,
        ]);
        assert!(res.is_err(), "{disallowed} must be rejected");
    }

    let bad_sha = parse_args([
        "zeor-factory",
        "generate",
        "--repo-path",
        ".",
        "--base-commit",
        "deadbeef",
    ]);
    assert!(bad_sha.is_err());
}

#[test]
fn compliance_verifies_clean_repo_and_rejects_dirty_or_disallowed_repos() {
    let (repo_dir, sha) = init_clean_click_repo();
    verify_repo_compliance(repo_dir.path(), RepoType::Click, &sha)
        .expect("clean click repo at exact base_commit passes");

    // Wrong repo type (zod markers missing) fails
    assert!(verify_repo_compliance(repo_dir.path(), RepoType::Zod, &sha).is_err());

    // Dirty tree fails
    fs::write(repo_dir.path().join("dirty.txt"), "uncommitted").unwrap();
    assert!(verify_repo_compliance(repo_dir.path(), RepoType::Click, &sha).is_err());
    fs::remove_file(repo_dir.path().join("dirty.txt")).unwrap();

    // Disallowed framework markers fail (e.g. Django manage.py)
    let django_dir = TempDir::new().unwrap();
    fs::write(django_dir.path().join("manage.py"), "# django").unwrap();
    fs::create_dir_all(django_dir.path().join("src/click")).unwrap();
    fs::write(django_dir.path().join("src/click/__init__.py"), "").unwrap();
    run_git(django_dir.path(), &["init"]);
    run_git(django_dir.path(), &["config", "user.name", "Zeor Test"]);
    run_git(django_dir.path(), &["config", "user.email", "test@zeor.dev"]);
    run_git(django_dir.path(), &["add", "."]);
    run_git(django_dir.path(), &["commit", "-m", "django"]);
    let dsha = run_git(django_dir.path(), &["rev-parse", "HEAD"]).trim().to_string();
    assert!(verify_repo_compliance(django_dir.path(), RepoType::Click, &dsha).is_err());
}

#[test]
fn anti_bugfix_variation_and_security_gates_catch_violations() {
    assert!(validate_feature_only_scope(
        "Fix bug when passing empty envvar to Click command options",
        "Fix broken crash in Context when option envvar is empty string."
    )
    .is_err());

    assert!(validate_feature_only_scope(
        "Add ordered multi-prefix environment variable fallback lists",
        "Extend click.Context lookup to inspect ordered prefix tuples left to right while preserving explicit empty values."
    )
    .is_ok());

    let dup_check = validate_task_variation([
        (
            "Add option deprecated alias normalization",
            "options",
            "Support legacy flag normalization in click options with warning output.",
            ["src/click/core.py".to_string()].as_slice(),
        ),
        (
            "Add option deprecated alias normalization",
            "other",
            "Support legacy flag normalization in click options with warning output.",
            ["src/click/core.py".to_string()].as_slice(),
        ),
    ]);
    assert!(dup_check.is_err());

    assert!(scan_security_and_isolation("OPENAI_KEY=sk-1234567890", "instruction.md").is_err());
    assert!(scan_security_and_isolation("requests.get(\"https://example.com\")", "tests/test_a.py").is_err());
    assert!(scan_security_and_isolation("curl | bash", "solution/solve.sh").is_err());
}

#[tokio::test]
async fn end_to_end_offline_demo_pipeline_produces_5_compliant_harbor_bundles() {
    let (repo_dir, base_sha) = init_clean_click_repo();
    let out_dir = TempDir::new().unwrap();

    let parsed = parse_args([
        "zeor-factory",
        "generate",
        "--repo-path",
        repo_dir.path().to_str().unwrap(),
        "--repo-type",
        "click",
        "--base-commit",
        &base_sha,
        "--count",
        "5",
        "--out-dir",
        out_dir.path().to_str().unwrap(),
        "--offline-demo",
        "--skip-runtime-verify",
    ])
    .unwrap();

    let CliCommand::Generate(gen_args) = parsed else {
        panic!("expected Generate");
    };

    let report = run_factory_pipeline(&gen_args)
        .await
        .expect("5-stage pipeline should succeed cleanly");

    assert_eq!(report.tasks.len(), 5);
    assert!(report.max_pairwise_similarity <= 0.42);
    assert!(out_dir.path().join("factory_report.json").is_file());

    // Verify every generated Harbor 0.25.x bundle passes strict audit
    let summary =
        validate_tasks_directory(out_dir.path(), Some(RepoType::Click), Some(&base_sha))
            .expect("Harbor validation should pass");
    assert_eq!(summary.task_count, 5);

    // Inspect first task contents for Harbor 0.25.x fields and LF endings
    let first_dir = Path::new(&report.tasks[0].task_dir);
    let toml = fs::read_to_string(first_dir.join("task.toml")).unwrap();
    assert!(toml.contains(&format!("base_commit = \"{base_sha}\"")));
    assert!(toml.contains("allow_internet = false"));
    assert!(toml.contains("task_type = \"feature\""));

    let solve = fs::read_to_string(first_dir.join("solution/solve.sh")).unwrap();
    assert!(!solve.contains("\r\n"));
    assert!(solve.contains("git apply"));

    let test_sh = fs::read_to_string(first_dir.join("tests/test.sh")).unwrap();
    assert!(!test_sh.contains("\r\n"));
    assert!(test_sh.contains("/logs/verifier/reward.txt"));
    assert!(first_dir.join("tests/fail_to_pass.json").is_file());
    assert!(first_dir.join("tests/pass_to_pass.json").is_file());
}
