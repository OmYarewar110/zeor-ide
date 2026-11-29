pub mod stage1_profile;
pub mod stage2_ideate;
pub mod stage3_synthesize;
pub mod stage4_verify;
pub mod stage5_package;

use crate::cli::GenerateArgs;
use crate::compliance::{RepoSpec, RepoType};
use crate::core_bridge::FactoryCoreRuntime;
use serde::{Deserialize, Serialize};
use std::fs;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RepoProfile {
    pub spec: RepoSpec,
    pub base_commit: String,
    pub top_level_entries: Vec<String>,
    pub source_files: Vec<String>,
    pub test_files: Vec<String>,
    pub architecture_digest: String,
    pub baseline_tests_checked: bool,
    pub baseline_tests_passed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FeatureBlueprint {
    pub index: usize,
    pub slug: String,
    pub title: String,
    pub difficulty: String, // "medium" | "hard"
    pub subsystem: String,
    pub target_files: Vec<String>,
    pub summary: String,
    pub requirements: Vec<String>,
    pub acceptance_criteria: Vec<String>,
    pub non_goals: Vec<String>,
    #[serde(default)]
    pub demo_patch_files: Vec<(String, String)>,
    #[serde(default)]
    pub demo_test_files: Vec<(String, String)>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SynthesizedTask {
    pub blueprint: FeatureBlueprint,
    pub instruction_md: String,
    pub oracle_patch_diff: String,
    pub test_files: Vec<(String, String)>,
    pub touched_files: Vec<String>,
    pub checkpoint_summary: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VerificationOutcome {
    pub runtime_executed: bool,
    pub nop_failed_as_expected: bool,
    pub oracle_passed: bool,
    pub mutation_killed: bool,
    pub attempts: usize,
    pub nop_excerpt: String,
    pub oracle_excerpt: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PackagedTaskSummary {
    pub slug: String,
    pub title: String,
    pub subsystem: String,
    pub difficulty: String,
    pub repo_type: RepoType,
    pub base_commit: String,
    pub task_dir: String,
    pub verification: VerificationOutcome,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FactoryReport {
    pub repo_type: RepoType,
    pub repo_slug: String,
    pub base_commit: String,
    pub out_dir: String,
    pub provider_label: String,
    pub max_pairwise_similarity: f32,
    pub tasks: Vec<PackagedTaskSummary>,
}

/// Executes the complete 5-stage Coding Task Factory pipeline.
pub async fn run_factory_pipeline(args: &GenerateArgs) -> Result<FactoryReport, String> {
    fs::create_dir_all(&args.out_dir)
        .map_err(|e| format!("Failed creating output dir '{}': {e}", args.out_dir.display()))?;

    let runtime = FactoryCoreRuntime::from_env(
        args.provider.as_deref(),
        args.model.as_deref(),
        args.base_url.as_deref(),
        args.offline_blueprint_demo,
    )?;

    eprintln!("[Stage 1/5] Profiling starter repo & checking compliance...");
    let profile = stage1_profile::run_stage1_profile(args, &runtime)?;

    eprintln!(
        "[Stage 2/5] Ideating {} distinct feature tasks ({})...",
        args.count, runtime.provider_label
    );
    let blueprints = stage2_ideate::run_stage2_ideate(args, &profile, &runtime).await?;

    eprintln!("[Stage 3/5] Synthesizing instructions, oracle patches & cleanroom tests...");
    let mut synthesized = Vec::with_capacity(blueprints.len());
    for bp in &blueprints {
        let bundle = stage3_synthesize::run_stage3_synthesize(args, &profile, bp, &runtime).await?;
        synthesized.push(bundle);
    }

    eprintln!("[Stage 4/5] Running Harbor two-baseline verification (nop=0 / oracle=1)...");
    let mut verified_pairs = Vec::with_capacity(synthesized.len());
    for bundle in synthesized {
        let (final_bundle, outcome) =
            stage4_verify::run_stage4_verify(args, &profile, bundle, &runtime).await?;
        verified_pairs.push((final_bundle, outcome));
    }

    eprintln!("[Stage 5/5] Packaging Harbor 0.25.x tasks & auditing compliance...");
    let report = stage5_package::run_stage5_package(args, &profile, verified_pairs, &runtime)?;
    Ok(report)
}
