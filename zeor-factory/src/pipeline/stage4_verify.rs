use crate::cli::GenerateArgs;
use crate::core_bridge::{FactoryCoreRuntime, IsolatedWorktree};
use crate::pipeline::stage3_synthesize::write_worktree_file;
use crate::pipeline::{RepoProfile, SynthesizedTask, VerificationOutcome};
use std::fs;
use zeor_core::git_workflow::resolve_git_executable;

/// Stage 4: Runs Harbor 0.25.x dual-baseline verification (`nop == 0`, `oracle == 1`, mutation check)
/// inside clean detached git worktrees anchored at `base_commit`.
pub async fn run_stage4_verify(
    args: &GenerateArgs,
    profile: &RepoProfile,
    mut bundle: SynthesizedTask,
    runtime: &FactoryCoreRuntime,
) -> Result<(SynthesizedTask, VerificationOutcome), String> {
    if args.skip_runtime_verify {
        let _ = runtime.evolve.record_turn_evolution(
            &args.repo_path,
            &bundle.blueprint.title,
            "Synthesized Harbor 0.25.x feature task (runtime verification skipped by CLI flag).",
            &bundle.touched_files,
            &[profile.spec.test_command.to_string()],
            &["write_file".to_string(), "edit_file".to_string()],
            true,
            &runtime.skills,
        );
        return Ok((
            bundle,
            VerificationOutcome {
                runtime_executed: false,
                nop_failed_as_expected: true,
                oracle_passed: true,
                mutation_killed: true,
                attempts: 0,
                nop_excerpt: "skipped via --skip-runtime-verify".to_string(),
                oracle_excerpt: "skipped via --skip-runtime-verify".to_string(),
            },
        ));
    }

    let max_attempts = if runtime.has_llm && !args.offline_blueprint_demo {
        3
    } else {
        1
    };

    for attempt in 1..=max_attempts {
        let wt = IsolatedWorktree::new(&args.repo_path, &args.base_commit)?;

        // 1. NOP check: apply ONLY tests at base_commit -> MUST FAIL.
        for (rel, body) in &bundle.test_files {
            write_worktree_file(&wt.path, rel, body)?;
        }
        let test_cmd = targeted_or_full_test_command(profile, &bundle);
        let (nop_code, nop_out) = wt.run_shell_cmd(&test_cmd)?;
        let nop_failed = nop_code != 0;

        if !nop_failed {
            if attempt == max_attempts {
                return Err(format!(
                    "Stage 4 NOP check failed for '{}': feature tests passed on clean base_commit without oracle patch (feature may already exist or test is vacuous).",
                    bundle.blueprint.slug
                ));
            }
            if runtime.has_llm {
                let repair_prompt = format!(
                    "The verifier tests for '{}' PASSED on unmodified base_commit ({}), violating Harbor nop=0.\n\
Strengthen the tests in place so they test the new behavioral requirements strictly and FAIL before the feature exists.\n\nSpecification:\n{}",
                    bundle.blueprint.title, args.base_commit, bundle.instruction_md
                );
                let _ = runtime
                    .run_super_agent_turn(
                        &format!("repair-nop-{}-{}", bundle.blueprint.index, attempt),
                        &format!("factory-{}", bundle.blueprint.slug),
                        &wt.path,
                        &repair_prompt,
                    )
                    .await?;
                let mut refreshed = Vec::new();
                for (rel, _) in &bundle.test_files {
                    if let Ok(c) = fs::read_to_string(wt.path.join(rel)) {
                        refreshed.push((rel.clone(), c));
                    }
                }
                if !refreshed.is_empty() {
                    bundle.test_files = refreshed;
                }
                continue;
            }
        }

        // 2. ORACLE check: apply oracle patch alongside tests -> MUST PASS.
        apply_patch_in_worktree(&wt.path, &bundle.oracle_patch_diff)?;
        let (oracle_code, oracle_out) = wt.run_shell_cmd(&profile.spec.test_command)?;
        if oracle_code != 0 {
            if attempt == max_attempts {
                return Err(format!(
                    "Stage 4 ORACLE check failed for '{}' (exit {oracle_code}):\n{}",
                    bundle.blueprint.slug,
                    truncate_tail(&oracle_out, 1500)
                ));
            }
            if runtime.has_llm {
                let fix_prompt = format!(
                    "Oracle verification FAILED (exit {oracle_code}) for '{}'. Fix the source implementation (not weakening tests) so all tests pass:\n\n{}",
                    bundle.blueprint.title,
                    truncate_tail(&oracle_out, 1500)
                );
                let _ = runtime
                    .run_super_agent_turn(
                        &format!("repair-oracle-{}-{}", bundle.blueprint.index, attempt),
                        &format!("factory-{}", bundle.blueprint.slug),
                        &wt.path,
                        &fix_prompt,
                    )
                    .await?;
                bundle.oracle_patch_diff =
                    wt.diff_all_against_base(&["tests", "__tests__", ".zeor"])?;
                continue;
            }
        }

        // 3. Reverse-patch mutation check: reverting oracle diff must fail feature tests again.
        revert_patch_in_worktree(&wt.path, &bundle.oracle_patch_diff)?;
        let (mut_code, _) = wt.run_shell_cmd(&test_cmd)?;
        let mutation_killed = mut_code != 0;
        if !mutation_killed {
            return Err(format!(
                "Stage 4 mutation sanity check failed for '{}': reverting oracle patch still left tests passing.",
                bundle.blueprint.slug
            ));
        }

        let _ = runtime.evolve.record_turn_evolution(
            &args.repo_path,
            &bundle.blueprint.title,
            "Synthesized & verified Harbor 0.25.x task (nop=0, oracle=1, reverse-patch killed).",
            &bundle.touched_files,
            &[profile.spec.test_command.to_string()],
            &[
                "read_file".to_string(),
                "edit_file".to_string(),
                "run_command".to_string(),
            ],
            true,
            &runtime.skills,
        );

        return Ok((
            bundle,
            VerificationOutcome {
                runtime_executed: true,
                nop_failed_as_expected: true,
                oracle_passed: true,
                mutation_killed,
                attempts: attempt,
                nop_excerpt: truncate_tail(&nop_out, 400),
                oracle_excerpt: truncate_tail(&oracle_out, 400),
            },
        ));
    }

    Err(format!(
        "Stage 4 exhausted retries for '{}'",
        bundle.blueprint.slug
    ))
}

fn targeted_or_full_test_command(profile: &RepoProfile, bundle: &SynthesizedTask) -> String {
    match profile.spec.repo_type {
        crate::compliance::RepoType::Click => {
            let paths: Vec<&str> = bundle.test_files.iter().map(|(p, _)| p.as_str()).collect();
            if paths.is_empty() {
                profile.spec.test_command.to_string()
            } else {
                format!("pytest -q {}", paths.join(" "))
            }
        }
        crate::compliance::RepoType::Zod => {
            let paths: Vec<&str> = bundle.test_files.iter().map(|(p, _)| p.as_str()).collect();
            if paths.is_empty() {
                profile.spec.test_command.to_string()
            } else {
                format!("pnpm exec vitest run {}", paths.join(" "))
            }
        }
        crate::compliance::RepoType::JsonCpp => format!(
            "{} && {}",
            profile.spec.setup_command, profile.spec.test_command
        ),
    }
}

fn apply_patch_in_worktree(wt: &std::path::Path, patch: &str) -> Result<(), String> {
    let git_exe = resolve_git_executable().ok_or_else(|| "git not found".to_string())?;
    let patch_file = wt.join(".zeor_oracle_tmp.patch");
    fs::write(&patch_file, patch).map_err(|e| format!("Failed writing temp patch: {e}"))?;
    let out = crate::compliance::run_git_capture(
        &git_exe,
        wt,
        &["apply", "--whitespace=nowarn", ".zeor_oracle_tmp.patch"],
    );
    let _ = fs::remove_file(&patch_file);
    out.map(|_| ())
}

fn revert_patch_in_worktree(wt: &std::path::Path, patch: &str) -> Result<(), String> {
    let git_exe = resolve_git_executable().ok_or_else(|| "git not found".to_string())?;
    let patch_file = wt.join(".zeor_revert_tmp.patch");
    fs::write(&patch_file, patch).map_err(|e| format!("Failed writing temp revert patch: {e}"))?;
    let out = crate::compliance::run_git_capture(
        &git_exe,
        wt,
        &["apply", "-R", "--whitespace=nowarn", ".zeor_revert_tmp.patch"],
    );
    let _ = fs::remove_file(&patch_file);
    out.map(|_| ())
}

fn truncate_tail(s: &str, max_chars: usize) -> String {
    let total = s.chars().count();
    if total <= max_chars {
        return s.to_string();
    }
    s.chars().skip(total - max_chars).collect()
}
