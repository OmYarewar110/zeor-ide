use crate::cli::GenerateArgs;
use crate::compliance::{scan_security_and_isolation, validate_feature_only_scope};
use crate::core_bridge::{FactoryCoreRuntime, IsolatedWorktree};
use crate::pipeline::{FeatureBlueprint, RepoProfile, SynthesizedTask};
use std::fs;
use std::path::Path;
use zeor_core::checkpoints::CheckpointRecord;

/// Stage 3: Cleanroom synthesis inside an isolated git worktree at `base_commit`.
/// Pass 3A crafts `instruction.md` + implements the reference oracle feature patch.
/// Pass 3B resets to `base_commit` and writes verifier tests seeing ONLY `instruction.md` + `RepoProfile`.
pub async fn run_stage3_synthesize(
    args: &GenerateArgs,
    profile: &RepoProfile,
    blueprint: &FeatureBlueprint,
    runtime: &FactoryCoreRuntime,
) -> Result<SynthesizedTask, String> {
    validate_feature_only_scope(&blueprint.title, &blueprint.summary)?;

    let worktree = IsolatedWorktree::new(&args.repo_path, &args.base_commit)?;
    if args.offline_blueprint_demo || !runtime.has_llm {
        return synthesize_offline_demo_bundle(&worktree, profile, blueprint, runtime);
    }

    // Pass 3A: Generate specification & implement reference solution in isolated worktree.
    let instruction_md = draft_clean_instruction(profile, blueprint, runtime).await?;
    scan_security_and_isolation(
        &instruction_md,
        &format!("instruction.md ({})", blueprint.slug),
    )?;

    let thread_id = format!("factory-{}", blueprint.slug);
    let pre_cap = runtime.checkpoints.capture_pre_turn(
        &worktree.path,
        &thread_id,
        &format!("synth-oracle-{}", blueprint.index),
        &blueprint.title,
        1,
    );

    let oracle_prompt = format!(
        "You are implementing the reference oracle solution for a new feature inside '{}'.\n\
Repository language: {}\nBase commit: {}\n\n\
Task Specification (`instruction.md`):\n{}\n\n\
MANDATORY INSTRUCTIONS:\n\
1. Implement ONLY the feature source changes required in repository source files (do NOT add new test files in this step).\n\
2. Use `read_file` / `search_code` before `edit_file`, then apply clean edits with `write_file` / `edit_file`.\n\
3. Keep all existing upstream APIs backwards-compatible and run `{}` via `run_command` to confirm zero regressions.",
        profile.spec.github_slug,
        profile.spec.language,
        profile.base_commit,
        instruction_md,
        profile.spec.baseline_smoke_command
    );

    let _oracle_summary = runtime
        .run_super_agent_turn(
            &format!("oracle-{}", blueprint.index),
            &thread_id,
            &worktree.path,
            &oracle_prompt,
        )
        .await?;

    let checkpoint_rec: Option<CheckpointRecord> = runtime
        .checkpoints
        .capture_post_turn(&worktree.path, pre_cap)
        .ok()
        .flatten();

    let oracle_patch_diff =
        worktree.diff_all_against_base(&["tests", "__tests__", ".zeor"])?;
    if oracle_patch_diff.trim().is_empty() {
        return Err(format!(
            "Stage 3A produced an empty source diff for '{}'",
            blueprint.slug
        ));
    }
    scan_security_and_isolation(
        &oracle_patch_diff,
        &format!("oracle diff ({})", blueprint.slug),
    )?;

    let touched_files = worktree.changed_files_against_base()?;

    // Pass 3B: Reset cleanly to base_commit -> cleanroom verifier tests (no visibility into oracle patch).
    worktree.reset_hard_clean(&args.base_commit)?;

    let test_prompt = format!(
        "You are an independent QA test author writing fail-before / pass-after verification tests for '{}' at clean base commit {}.\n\
You MUST ONLY inspect existing repository conventions and the specification below (assume the feature is NOT yet implemented).\n\n\
Repository profile:\n{}\n\n\
Task Specification:\n{}\n\n\
MANDATORY INSTRUCTIONS:\n\
1. Author a new standalone test file inside the repository's standard test directory that thoroughly tests every requirement and edge case above.\n\
2. Tests MUST be 100% offline (no external network requests), deterministic, and FAIL on the unmodified base commit.\n\
3. Use `write_file` to save your new test file(s) on disk. Do NOT modify production source files.",
        profile.spec.github_slug,
        profile.base_commit,
        profile.architecture_digest,
        instruction_md
    );

    let _test_summary = runtime
        .run_super_agent_turn(
            &format!("tests-{}", blueprint.index),
            &thread_id,
            &worktree.path,
            &test_prompt,
        )
        .await?;

    let created_test_paths = worktree.changed_files_against_base()?;
    if created_test_paths.is_empty() {
        return Err(format!(
            "Stage 3B cleanroom pass created zero test files for '{}'",
            blueprint.slug
        ));
    }

    let mut test_files = Vec::new();
    for rel in created_test_paths {
        let full = worktree.path.join(&rel);
        if full.is_file() {
            let content = fs::read_to_string(&full)
                .map_err(|e| format!("Failed reading generated test '{rel}': {e}"))?;
            scan_security_and_isolation(&content, &format!("test file '{rel}'"))?;
            test_files.push((rel, content));
        }
    }

    let checkpoint_summary = checkpoint_rec
        .map(|c| {
            format!(
                "id={} +{} -{} files={}",
                c.id,
                c.total_additions,
                c.total_deletions,
                c.files_changed.len()
            )
        })
        .unwrap_or_else(|| "no checkpoint".to_string());

    Ok(SynthesizedTask {
        blueprint: blueprint.clone(),
        instruction_md,
        oracle_patch_diff,
        test_files,
        touched_files,
        checkpoint_summary,
    })
}

async fn draft_clean_instruction(
    profile: &RepoProfile,
    bp: &FeatureBlueprint,
    runtime: &FactoryCoreRuntime,
) -> Result<String, String> {
    let sys = "Write a concise, crystal-clear Harbor `instruction.md` specification for a coding agent working inside `/app`. \
State exact public APIs, signatures, behavioral rules, and edge cases. Do NOT include solution code diffs or hidden internal hints.";
    let user = format!(
        "Repository: {} ({})\nBase commit: {}\nFeature Title: {}\nSubsystem: {}\nTarget files: {}\n\nSummary:\n{}\n\nRequirements:\n- {}\n\nAcceptance criteria:\n- {}\n\nNon-goals:\n- {}",
        profile.spec.github_slug,
        profile.spec.language,
        profile.base_commit,
        bp.title,
        bp.subsystem,
        bp.target_files.join(", "),
        bp.summary,
        bp.requirements.join("\n- "),
        bp.acceptance_criteria.join("\n- "),
        bp.non_goals.join("\n- "),
    );
    let raw = runtime.complete_prompt(sys, &user).await?;
    Ok(raw.trim().to_string())
}

fn synthesize_offline_demo_bundle(
    worktree: &IsolatedWorktree,
    profile: &RepoProfile,
    bp: &FeatureBlueprint,
    runtime: &FactoryCoreRuntime,
) -> Result<SynthesizedTask, String> {
    let instruction_md = format!(
        "# {}\n\n\
**Repository:** `{}` (`{}` @ `{}`)\n\
**Subsystem:** `{}`\n\n\
## Overview\n\
{}\n\n\
## Requirements\n\
{}\n\n\
## Acceptance Criteria\n\
{}\n\n\
## Non-Goals\n\
{}\n\n\
## Workspace Constraints\n\
- Working repository lives at `/app`.\n\
- All existing repository tests and your new feature behavior must pass offline using `{}`.\n",
        bp.title,
        profile.spec.github_slug,
        profile.spec.language,
        profile.base_commit,
        bp.subsystem,
        bp.summary,
        bp.requirements
            .iter()
            .map(|r| format!("- {r}"))
            .collect::<Vec<_>>()
            .join("\n"),
        bp.acceptance_criteria
            .iter()
            .map(|c| format!("- {c}"))
            .collect::<Vec<_>>()
            .join("\n"),
        bp.non_goals
            .iter()
            .map(|n| format!("- {n}"))
            .collect::<Vec<_>>()
            .join("\n"),
        profile.spec.test_command,
    );

    scan_security_and_isolation(&instruction_md, &format!("instruction ({})", bp.slug))?;

    let pre_cap = runtime.checkpoints.capture_pre_turn(
        &worktree.path,
        &format!("demo-{}", bp.slug),
        &format!("demo-turn-{}", bp.index),
        &bp.title,
        1,
    );

    let mut touched = Vec::new();
    for (rel, body) in &bp.demo_patch_files {
        write_worktree_file(&worktree.path, rel, body)?;
        touched.push(rel.clone());
    }

    let checkpoint_rec = runtime
        .checkpoints
        .capture_post_turn(&worktree.path, pre_cap)
        .ok()
        .flatten();

    let oracle_patch_diff = if bp.demo_patch_files.is_empty() {
        format!(
            "# Demo placeholder diff for {}\n# Run with an LLM provider env var for full live code synthesis.\n",
            bp.slug
        )
    } else {
        worktree.diff_all_against_base(&["tests", "__tests__"])?
    };

    for (rel, content) in &bp.demo_test_files {
        scan_security_and_isolation(content, &format!("demo test '{rel}'"))?;
    }

    let checkpoint_summary = checkpoint_rec
        .map(|c| format!("id={} files={}", c.id, c.files_changed.len()))
        .unwrap_or_else(|| "demo-checkpoint".to_string());

    Ok(SynthesizedTask {
        blueprint: bp.clone(),
        instruction_md,
        oracle_patch_diff,
        test_files: bp.demo_test_files.clone(),
        touched_files: touched,
        checkpoint_summary,
    })
}

pub fn write_worktree_file(root: &Path, rel: &str, content: &str) -> Result<(), String> {
    let target = root.join(rel);
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed creating parent dir for '{rel}': {e}"))?;
    }
    fs::write(&target, content).map_err(|e| format!("Failed writing '{rel}': {e}"))?;
    Ok(())
}
