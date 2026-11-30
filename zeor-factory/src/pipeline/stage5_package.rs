use crate::cli::GenerateArgs;
use crate::compliance::{
    scan_security_and_isolation, validate_base_commit_sha, validate_feature_only_scope,
    validate_task_variation, RepoType,
};
use crate::core_bridge::FactoryCoreRuntime;
use crate::pipeline::{
    FactoryReport, PackagedTaskSummary, RepoProfile, SynthesizedTask, VerificationOutcome,
};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct ValidationSummary {
    pub task_count: usize,
    pub max_pairwise_similarity: f32,
}

/// Stage 5: Packages verified tasks into Harbor 0.25.x directories with strict LF line endings
/// and runs the compliance audit before completing.
pub fn run_stage5_package(
    args: &GenerateArgs,
    profile: &RepoProfile,
    items: Vec<(SynthesizedTask, VerificationOutcome)>,
    runtime: &FactoryCoreRuntime,
) -> Result<FactoryReport, String> {
    let mut packaged = Vec::with_capacity(items.len());

    for (bundle, verification) in items {
        let task_dir = args.out_dir.join(&bundle.blueprint.slug);
        let env_dir = task_dir.join("environment");
        let sol_dir = task_dir.join("solution");
        let tests_dir = task_dir.join("tests");

        fs::create_dir_all(&env_dir)
            .map_err(|e| format!("Failed creating '{}': {e}", env_dir.display()))?;
        fs::create_dir_all(&sol_dir)
            .map_err(|e| format!("Failed creating '{}': {e}", sol_dir.display()))?;
        fs::create_dir_all(&tests_dir)
            .map_err(|e| format!("Failed creating '{}': {e}", tests_dir.display()))?;

        let task_toml = render_task_toml(profile, &bundle);
        let dockerfile = render_task_dockerfile(profile);
        let solve_sh = render_solve_sh(&bundle.oracle_patch_diff);
        let (test_sh, copied_tests) = render_test_sh_and_payloads(profile, &bundle);

        write_lf_file(&task_dir.join("task.toml"), &task_toml)?;
        write_lf_file(&task_dir.join("instruction.md"), &bundle.instruction_md)?;
        write_lf_file(&env_dir.join("Dockerfile"), &dockerfile)?;
        write_lf_executable(&sol_dir.join("solve.sh"), &solve_sh)?;
        write_lf_executable(&tests_dir.join("test.sh"), &test_sh)?;

        let fail_to_pass_paths: Vec<&str> =
            bundle.test_files.iter().map(|(p, _)| p.as_str()).collect();
        let fail_to_pass_json = serde_json::to_string_pretty(&serde_json::json!({
            "task_slug": bundle.blueprint.slug,
            "base_commit": profile.base_commit,
            "test_files": fail_to_pass_paths,
        }))
        .map_err(|e| format!("Failed serializing fail_to_pass.json: {e}"))?;
        let pass_to_pass_json = serde_json::to_string_pretty(&serde_json::json!({
            "task_slug": bundle.blueprint.slug,
            "base_commit": profile.base_commit,
            "baseline_test_command": profile.spec.baseline_smoke_command,
            "test_files": profile.test_files,
        }))
        .map_err(|e| format!("Failed serializing pass_to_pass.json: {e}"))?;
        write_lf_file(&tests_dir.join("fail_to_pass.json"), &fail_to_pass_json)?;
        write_lf_file(&tests_dir.join("pass_to_pass.json"), &pass_to_pass_json)?;

        for (rel_payload, content) in copied_tests {
            write_lf_file(&tests_dir.join(rel_payload), &content)?;
        }

        packaged.push(PackagedTaskSummary {
            slug: bundle.blueprint.slug.clone(),
            title: bundle.blueprint.title.clone(),
            subsystem: bundle.blueprint.subsystem.clone(),
            difficulty: bundle.blueprint.difficulty.clone(),
            repo_type: profile.spec.repo_type,
            base_commit: profile.base_commit.clone(),
            task_dir: task_dir.to_string_lossy().to_string(),
            verification,
        });
    }

    // Strict post-packaging Harbor 0.25.x + Hackathon compliance audit.
    let summary = validate_tasks_directory(
        &args.out_dir,
        Some(args.repo_type),
        Some(&args.base_commit),
    )?;

    let report = FactoryReport {
        repo_type: args.repo_type,
        repo_slug: profile.spec.github_slug.to_string(),
        base_commit: args.base_commit.clone(),
        out_dir: args.out_dir.to_string_lossy().to_string(),
        provider_label: runtime.provider_label.clone(),
        max_pairwise_similarity: summary.max_pairwise_similarity,
        tasks: packaged,
    };

    let report_json = serde_json::to_string_pretty(&report)
        .map_err(|e| format!("Failed serializing factory_report.json: {e}"))?;
    write_lf_file(&args.out_dir.join("factory_report.json"), &report_json)?;

    Ok(report)
}

fn render_task_toml(profile: &RepoProfile, bundle: &SynthesizedTask) -> String {
    let bp = &bundle.blueprint;
    format!(
        "version = \"1.0\"\n\n\
[metadata]\n\
author_name = \"Zeor Task Factory\"\n\
author_email = \"factory@zeor.dev\"\n\
difficulty = \"{}\"\n\
category = \"software-engineering\"\n\
tags = [\"feature\", \"{}\", \"{}\"]\n\
repo_type = \"{}\"\n\
repo_slug = \"{}\"\n\
task_type = \"feature\"\n\
subsystem = \"{}\"\n\
base_commit = \"{}\"\n\n\
[verifier]\n\
timeout_sec = 300.0\n\n\
[agent]\n\
timeout_sec = 600.0\n\n\
[environment]\n\
build_timeout_sec = 600.0\n\
cpus = 2\n\
memory_mb = 4096\n\
storage_mb = 10240\n\
gpus = 0\n\
allow_internet = false\n",
        bp.difficulty,
        profile.spec.cli_name,
        bp.subsystem,
        profile.spec.cli_name,
        profile.spec.github_slug,
        bp.subsystem,
        profile.base_commit
    )
}

fn render_task_dockerfile(profile: &RepoProfile) -> String {
    match profile.spec.repo_type {
        RepoType::Click => format!(
            "FROM {}\n\
ENV PYTHONDONTWRITEBYTECODE=1 PYTHONUNBUFFERED=1\n\
RUN apt-get update && apt-get install -y --no-install-recommends git && rm -rf /var/lib/apt/lists/*\n\
WORKDIR /app\n\
RUN git clone https://github.com/pallets/click.git /app && \\\n\
    git checkout {} && \\\n\
    pip install --no-cache-dir pytest && \\\n\
    pip install --no-cache-dir --no-build-isolation --no-deps -e .\n",
            profile.spec.base_docker_image, profile.base_commit
        ),
        RepoType::Zod => format!(
            "FROM {}\n\
RUN apt-get update && apt-get install -y --no-install-recommends git && rm -rf /var/lib/apt/lists/*\n\
RUN corepack enable && corepack prepare pnpm@9 --activate\n\
WORKDIR /app\n\
RUN git clone https://github.com/colinhacks/zod.git /app && \\\n\
    git checkout {} && \\\n\
    pnpm install --frozen-lockfile && \\\n\
    pnpm build\n",
            profile.spec.base_docker_image, profile.base_commit
        ),
        RepoType::JsonCpp => format!(
            "FROM {}\n\
ENV DEBIAN_FRONTEND=noninteractive\n\
RUN apt-get update && apt-get install -y --no-install-recommends git cmake g++ make ninja-build ca-certificates && rm -rf /var/lib/apt/lists/*\n\
WORKDIR /app\n\
RUN git clone https://github.com/open-source-parsers/jsoncpp.git /app && \\\n\
    git checkout {} && \\\n\
    cmake -B build -DBUILD_TESTING=ON && \\\n\
    cmake --build build -j\"$(nproc)\"\n",
            profile.spec.base_docker_image, profile.base_commit
        ),
    }
}

fn render_solve_sh(oracle_patch_diff: &str) -> String {
    let lf_patch = oracle_patch_diff.replace("\r\n", "\n");
    format!(
        "#!/bin/bash\n\
set -euo pipefail\n\n\
cd /app\n\
cat << 'ZEOR_ORACLE_PATCH_EOF' > /tmp/zeor_oracle.patch\n\
{}\n\
ZEOR_ORACLE_PATCH_EOF\n\n\
if grep -q '^diff --git ' /tmp/zeor_oracle.patch; then\n\
  git apply --whitespace=nowarn /tmp/zeor_oracle.patch\n\
fi\n\
rm -f /tmp/zeor_oracle.patch\n",
        lf_patch.trim_end()
    )
}

fn render_test_sh_and_payloads(
    profile: &RepoProfile,
    bundle: &SynthesizedTask,
) -> (String, Vec<(String, String)>) {
    let mut copy_cmds = Vec::new();
    let mut payloads = Vec::new();

    for (idx, (dest_rel, content)) in bundle.test_files.iter().enumerate() {
        let file_name = Path::new(dest_rel)
            .file_name()
            .and_then(|s| s.to_str())
            .map(|s| format!("payload_{idx}_{s}"))
            .unwrap_or_else(|| format!("payload_{idx}.txt"));
        let dest_clean = dest_rel.trim_start_matches('/');
        copy_cmds.push(format!(
            "mkdir -p \"/app/$(dirname '{dest_clean}')\" && cp \"/tests/{file_name}\" \"/app/{dest_clean}\""
        ));
        payloads.push((file_name, content.clone()));
    }

    let copy_block = if copy_cmds.is_empty() {
        String::new()
    } else {
        format!("{}\n", copy_cmds.join("\n"))
    };

    let run_block = match profile.spec.repo_type {
        RepoType::Click => "pytest".to_string(),
        RepoType::Zod => "pnpm exec vitest run".to_string(),
        RepoType::JsonCpp => {
            "cmake -B build -DBUILD_TESTING=ON && cmake --build build -j\"$(nproc)\" && ctest --test-dir build --output-on-failure".to_string()
        }
    };

    let script = format!(
        "#!/bin/bash\n\
set -uo pipefail\n\n\
mkdir -p /logs/verifier\n\
cd /app\n\n\
{}\
if {}; then\n\
  echo 1 > /logs/verifier/reward.txt\n\
  exit 0\n\
else\n\
  echo 0 > /logs/verifier/reward.txt\n\
  exit 1\n\
fi\n",
        copy_block, run_block
    );
    (script, payloads)
}

/// Validates a generated Harbor 0.25.x tasks folder for schema, allowlist, base_commit,
/// feature-only scope, security/offline isolation, and cross-task uniqueness.
pub fn validate_tasks_directory(
    tasks_dir: &Path,
    expected_repo_type: Option<RepoType>,
    expected_base_commit: Option<&str>,
) -> Result<ValidationSummary, String> {
    if !tasks_dir.is_dir() {
        return Err(format!(
            "Tasks directory '{}' does not exist.",
            tasks_dir.display()
        ));
    }

    let mut task_dirs: Vec<PathBuf> = fs::read_dir(tasks_dir)
        .map_err(|e| format!("Failed reading '{}': {e}", tasks_dir.display()))?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    task_dirs.sort();

    if task_dirs.is_empty() {
        return Err(format!(
            "No Harbor task subdirectories found under '{}'.",
            tasks_dir.display()
        ));
    }

    let mut variation_rows: Vec<(String, String, String, Vec<String>)> = Vec::new();

    for dir in &task_dirs {
        let slug = dir
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("task")
            .to_string();

        for req in [
            dir.join("task.toml"),
            dir.join("instruction.md"),
            dir.join("environment/Dockerfile"),
            dir.join("solution/solve.sh"),
            dir.join("tests/test.sh"),
            dir.join("tests/fail_to_pass.json"),
            dir.join("tests/pass_to_pass.json"),
        ] {
            if !req.is_file() {
                return Err(format!(
                    "Harbor 0.25.x bundle '{}' missing required file '{}'.",
                    slug,
                    req.display()
                ));
            }
        }

        let toml_raw = fs::read_to_string(dir.join("task.toml"))
            .map_err(|e| format!("Failed reading {slug}/task.toml: {e}"))?;
        let instruction_raw = fs::read_to_string(dir.join("instruction.md"))
            .map_err(|e| format!("Failed reading {slug}/instruction.md: {e}"))?;
        let solve_raw = fs::read_to_string(dir.join("solution/solve.sh"))
            .map_err(|e| format!("Failed reading {slug}/solution/solve.sh: {e}"))?;
        let test_sh_raw = fs::read_to_string(dir.join("tests/test.sh"))
            .map_err(|e| format!("Failed reading {slug}/tests/test.sh: {e}"))?;

        if solve_raw.contains("\r\n") || test_sh_raw.contains("\r\n") {
            return Err(format!(
                "Task '{slug}' shell scripts contain CRLF line endings; Harbor requires POSIX LF."
            ));
        }
        if !test_sh_raw.contains("/logs/verifier/reward.txt") {
            return Err(format!(
                "Task '{slug}/tests/test.sh' must write pass/fail score to /logs/verifier/reward.txt."
            ));
        }

        for section in ["[metadata]", "[verifier]", "[agent]", "[environment]"] {
            if !toml_raw.contains(section) {
                return Err(format!("{slug}/task.toml missing section {section}."));
            }
        }
        if !toml_raw.contains("allow_internet = false") {
            return Err(format!(
                "{slug}/task.toml must set `allow_internet = false` under [environment]."
            ));
        }

        let repo_type_val = extract_toml_str(&toml_raw, "repo_type")
            .ok_or_else(|| format!("{slug}/task.toml missing `repo_type`."))?;
        let parsed_repo = RepoType::parse(&repo_type_val)?;
        if let Some(exp) = expected_repo_type {
            if parsed_repo != exp {
                return Err(format!(
                    "{slug}/task.toml repo_type '{repo_type_val}' does not match expected '{}'.",
                    exp.spec().cli_name
                ));
            }
        }

        let commit_val = extract_toml_str(&toml_raw, "base_commit")
            .ok_or_else(|| format!("{slug}/task.toml missing `base_commit`."))?;
        validate_base_commit_sha(&commit_val)?;
        if let Some(exp_sha) = expected_base_commit {
            if !commit_val.eq_ignore_ascii_case(exp_sha) {
                return Err(format!(
                    "{slug}/task.toml base_commit '{commit_val}' != expected '{exp_sha}'."
                ));
            }
        }

        let task_type_val = extract_toml_str(&toml_raw, "task_type").unwrap_or_default();
        if task_type_val != "feature" {
            return Err(format!(
                "{slug}/task.toml task_type must be \"feature\", found '{task_type_val}'."
            ));
        }

        let subsystem_val = extract_toml_str(&toml_raw, "subsystem")
            .unwrap_or_else(|| slug.clone());
        let title_line = instruction_raw
            .lines()
            .next()
            .unwrap_or(&slug)
            .trim_start_matches('#')
            .trim()
            .to_string();

        validate_feature_only_scope(&title_line, &instruction_raw)?;
        scan_security_and_isolation(&instruction_raw, &format!("{slug}/instruction.md"))?;
        scan_security_and_isolation(&solve_raw, &format!("{slug}/solution/solve.sh"))?;
        scan_security_and_isolation(&test_sh_raw, &format!("{slug}/tests/test.sh"))?;

        variation_rows.push((title_line, subsystem_val, instruction_raw, vec![slug]));
    }

    let max_sim = validate_task_variation(variation_rows.iter().map(|(t, s, d, f)| {
        (t.as_str(), s.as_str(), d.as_str(), f.as_slice())
    }))?;

    Ok(ValidationSummary {
        task_count: variation_rows.len(),
        max_pairwise_similarity: max_sim,
    })
}

fn extract_toml_str(toml_text: &str, key: &str) -> Option<String> {
    for line in toml_text.lines() {
        let trimmed = line.trim();
        if let Some((k, v)) = trimmed.split_once('=') {
            if k.trim() == key {
                let cleaned = v.trim().trim_matches('"').trim_matches('\'').to_string();
                return Some(cleaned);
            }
        }
    }
    None
}

fn write_lf_file(path: &Path, content: &str) -> Result<(), String> {
    let lf = content.replace("\r\n", "\n");
    fs::write(path, lf.as_bytes())
        .map_err(|e| format!("Failed writing '{}': {e}", path.display()))
}

fn write_lf_executable(path: &Path, content: &str) -> Result<(), String> {
    write_lf_file(path, content)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = fs::metadata(path) {
            let mut perms = meta.permissions();
            perms.set_mode(0o755);
            let _ = fs::set_permissions(path, perms);
        }
    }
    Ok(())
}
