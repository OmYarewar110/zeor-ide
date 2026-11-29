use crate::cli::GenerateArgs;
use crate::compliance::{verify_repo_compliance, RepoType};
use crate::core_bridge::{FactoryCoreRuntime, IsolatedWorktree};
use crate::pipeline::RepoProfile;
use std::fs;
use std::path::Path;
use zeor_core::workspace_fs::rag::{format_workspace_rag_block, retrieve_workspace_context};
use zeor_core::workspace_fs::tree::FileNode;

/// Stage 1: Compliance preflight + workspace/evolve repository profiling + clean base test sanity.
pub fn run_stage1_profile(
    args: &GenerateArgs,
    runtime: &FactoryCoreRuntime,
) -> Result<RepoProfile, String> {
    let spec = verify_repo_compliance(&args.repo_path, args.repo_type, &args.base_commit)?;

    let wt = IsolatedWorktree::new(&args.repo_path, &args.base_commit)?;
    let ws_str = wt.path.to_string_lossy().to_string();
    runtime
        .workspace
        .open_workspace(&ws_str, || {})
        .map_err(|e| format!("Failed indexing workspace tree: {e}"))?;

    let top_nodes = runtime
        .workspace
        .read_tree(false)
        .map_err(|e| format!("Failed reading repo tree: {e}"))?;

    let top_level_entries: Vec<String> = top_nodes
        .iter()
        .map(|n| {
            if n.is_dir {
                format!("{}/", n.name)
            } else {
                n.name.clone()
            }
        })
        .collect();

    let mut all_files = Vec::new();
    flatten_file_paths(&top_nodes, &mut all_files);

    let (source_files, test_files) = classify_repo_files(args.repo_type, &all_files);
    let digest = build_architecture_digest(&wt.path, args.repo_type, &source_files, &test_files);

    // Persist repo conventions in zeor-core's separated Harness Vector.
    runtime.evolve.upsert_harness_pattern(
        "target_repo",
        &format!(
            "{} ({}) base_commit={} test_cmd={}",
            spec.github_slug, spec.language, args.base_commit, spec.test_command
        ),
    );

    let (baseline_tests_checked, baseline_tests_passed) =
        if args.skip_runtime_verify || args.offline_blueprint_demo {
            (false, false)
        } else {
            let (code, output) = wt.run_shell_cmd(&spec.baseline_smoke_command)?;
            if code != 0 {
                return Err(format!(
                    "Baseline tests failed on base_commit {} (exit {code}):\n{}",
                    args.base_commit,
                    output.chars().take(1500).collect::<String>()
                ));
            }
            (true, true)
        };

    Ok(RepoProfile {
        spec,
        base_commit: args.base_commit.clone(),
        top_level_entries,
        source_files,
        test_files,
        architecture_digest: digest,
        baseline_tests_checked,
        baseline_tests_passed,
    })
}

fn flatten_file_paths(nodes: &[FileNode], out: &mut Vec<String>) {
    for node in nodes {
        if node.is_dir {
            flatten_file_paths(&node.children, out);
        } else {
            out.push(node.relative_path.replace('\\', "/"));
        }
    }
}

fn classify_repo_files(repo_type: RepoType, files: &[String]) -> (Vec<String>, Vec<String>) {
    let mut src = Vec::new();
    let mut tests = Vec::new();
    for f in files {
        let lower = f.to_ascii_lowercase();
        let is_test = lower.starts_with("tests/")
            || lower.contains("/test/")
            || lower.contains("/tests/")
            || lower.ends_with(".test.ts")
            || lower.starts_with("test_");
        if is_test {
            tests.push(f.clone());
            continue;
        }
        let matches_lang = match repo_type {
            RepoType::Click => lower.starts_with("src/click/") && lower.ends_with(".py"),
            RepoType::Zod => {
                (lower.starts_with("src/") || lower.starts_with("packages/"))
                    && (lower.ends_with(".ts") || lower.ends_with(".mts"))
            }
            RepoType::JsonCpp => {
                (lower.starts_with("src/") || lower.starts_with("include/"))
                    && (lower.ends_with(".h")
                        || lower.ends_with(".hpp")
                        || lower.ends_with(".cpp"))
            }
        };
        if matches_lang {
            src.push(f.clone());
        }
    }
    src.sort();
    tests.sort();
    (src, tests)
}

fn build_architecture_digest(
    root: &Path,
    repo_type: RepoType,
    source_files: &[String],
    test_files: &[String],
) -> String {
    let mut parts = Vec::new();
    let sample_query = match repo_type {
        RepoType::Click => "command option parameter group context formatting",
        RepoType::Zod => "schema parse safeParse refine error union object",
        RepoType::JsonCpp => "Value Reader CharReader Writer StreamWriter parse",
    };
    let rag_chunks = retrieve_workspace_context(root, sample_query, None, 4);
    let rag_block = format_workspace_rag_block(&rag_chunks);
    if !rag_block.trim().is_empty() {
        parts.push(rag_block);
    }

    parts.push(format!(
        "Source modules ({}): {}",
        source_files.len(),
        source_files
            .iter()
            .take(24)
            .cloned()
            .collect::<Vec<_>>()
            .join(", ")
    ));
    parts.push(format!(
        "Existing test files ({}): {}",
        test_files.len(),
        test_files
            .iter()
            .take(20)
            .cloned()
            .collect::<Vec<_>>()
            .join(", ")
    ));

    if let Some(first_test) = test_files.first() {
        if let Ok(raw) = fs::read_to_string(root.join(first_test)) {
            let excerpt: String = raw.lines().take(24).collect::<Vec<_>>().join("\n");
            parts.push(format!("Sample test ({first_test}):\n{excerpt}"));
        }
    }

    parts.join("\n\n")
}
