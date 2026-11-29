use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::process::Command;
use zeor_core::git_workflow::{git_status_snapshot, resolve_git_executable};

/// Strict Innodata AI Hackathon Track 1 starter repository allowlist.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RepoType {
    Click,
    Zod,
    JsonCpp,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RepoSpec {
    pub repo_type: RepoType,
    pub cli_name: String,
    pub github_slug: String,
    pub language: String,
    pub base_docker_image: String,
    pub setup_command: String,
    pub test_command: String,
    pub baseline_smoke_command: String,
}

impl RepoType {
    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "click" | "pallets/click" => Ok(Self::Click),
            "zod" | "colinhacks/zod" => Ok(Self::Zod),
            "jsoncpp" | "open-source-parsers/jsoncpp" => Ok(Self::JsonCpp),
            other => Err(format!(
                "Disallowed starter repository '{other}'. Hackathon Track 1 ONLY allows: click (pallets/click), zod (colinhacks/zod), jsoncpp (open-source-parsers/jsoncpp)."
            )),
        }
    }

    pub fn spec(self) -> RepoSpec {
        match self {
            Self::Click => RepoSpec {
                repo_type: self,
                cli_name: "click".to_string(),
                github_slug: "pallets/click".to_string(),
                language: "python".to_string(),
                base_docker_image: "python:3.11-slim".to_string(),
                setup_command: "pip install --no-build-isolation --no-deps -e .".to_string(),
                test_command: "pytest".to_string(),
                baseline_smoke_command: "pytest -q".to_string(),
            },
            Self::Zod => RepoSpec {
                repo_type: self,
                cli_name: "zod".to_string(),
                github_slug: "colinhacks/zod".to_string(),
                language: "typescript".to_string(),
                base_docker_image: "node:20-bookworm-slim".to_string(),
                setup_command: "pnpm install --frozen-lockfile && pnpm build".to_string(),
                test_command: "pnpm exec vitest run".to_string(),
                baseline_smoke_command: "pnpm exec vitest run".to_string(),
            },
            Self::JsonCpp => RepoSpec {
                repo_type: self,
                cli_name: "jsoncpp".to_string(),
                github_slug: "open-source-parsers/jsoncpp".to_string(),
                language: "cpp".to_string(),
                base_docker_image: "ubuntu:24.04".to_string(),
                setup_command: "cmake -B build -DBUILD_TESTING=ON && cmake --build build -j$(nproc)".to_string(),
                test_command: "ctest --test-dir build --output-on-failure".to_string(),
                baseline_smoke_command: "ctest --test-dir build --output-on-failure".to_string(),
            },
        }
    }
}

pub fn validate_base_commit_sha(sha: &str) -> Result<(), String> {
    let trimmed = sha.trim();
    if trimmed.len() != 40 || !trimmed.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(format!(
            "Invalid --base-commit '{sha}': must be an exact 40-character hexadecimal git commit SHA."
        ));
    }
    Ok(())
}

/// Verifies clean clone state, valid 40-char base commit, and strict starter-repo allowlist.
pub fn verify_repo_compliance(
    repo_path: &Path,
    repo_type: RepoType,
    base_commit: &str,
) -> Result<RepoSpec, String> {
    validate_base_commit_sha(base_commit)?;
    if !repo_path.is_dir() {
        return Err(format!(
            "Repository path '{}' does not exist or is not a directory.",
            repo_path.display()
        ));
    }

    let snap = git_status_snapshot(repo_path);
    if !snap.git_available {
        return Err("git executable was not found in PATH.".to_string());
    }
    if !snap.is_repo {
        return Err(format!(
            "'{}' is not a git repository.",
            repo_path.display()
        ));
    }
    if !snap.changed_files.is_empty() {
        return Err(format!(
            "Repository '{}' is not clean ({} modified/untracked files). Reset/clean the clone before running zeor-factory.",
            repo_path.display(),
            snap.changed_files.len()
        ));
    }

    let git_exe = resolve_git_executable().ok_or_else(|| "git executable not found".to_string())?;
    let status_porcelain = run_git_capture(&git_exe, repo_path, &["status", "--porcelain"])?;
    if !status_porcelain.trim().is_empty() {
        return Err(format!(
            "Repository '{}' has dirty working tree entries:\n{}",
            repo_path.display(),
            status_porcelain
        ));
    }

    let resolved_commit = run_git_capture(
        &git_exe,
        repo_path,
        &["rev-parse", "--verify", &format!("{base_commit}^{{commit}}")],
    )
    .map_err(|e| format!("base_commit '{base_commit}' does not exist in repo: {e}"))?;
    if !resolved_commit.trim().eq_ignore_ascii_case(base_commit.trim()) {
        return Err(format!(
            "Resolved commit '{}' does not match supplied --base-commit '{}'.",
            resolved_commit.trim(),
            base_commit
        ));
    }

    let head_sha = run_git_capture(&git_exe, repo_path, &["rev-parse", "HEAD"])?;
    if !head_sha.trim().eq_ignore_ascii_case(base_commit.trim()) {
        return Err(format!(
            "HEAD ({}) does not match --base-commit ({base_commit}). Checkout the exact clean base commit first.",
            head_sha.trim()
        ));
    }

    verify_repo_markers_and_reject_frameworks(repo_path, repo_type, &git_exe)?;
    Ok(repo_type.spec())
}

fn verify_repo_markers_and_reject_frameworks(
    repo_path: &Path,
    repo_type: RepoType,
    git_exe: &Path,
) -> Result<(), String> {
    if let Ok(remote_url) = run_git_capture(git_exe, repo_path, &["remote", "get-url", "origin"]) {
        let lower = remote_url.trim().to_ascii_lowercase();
        if !lower.is_empty() {
            let expected = repo_type.spec().github_slug.to_ascii_lowercase();
            let short = expected.split('/').nth(1).unwrap_or(&expected);
            if !lower.contains(&expected) && !lower.contains(&format!("/{short}")) {
                return Err(format!(
                    "Origin remote '{}' does not match allowed repository '{}'.",
                    remote_url.trim(),
                    repo_type.spec().github_slug
                ));
            }
        }
    }

    // Explicitly reject disallowed frameworks (Django, Flask, FastAPI, React, Java, Kotlin).
    if repo_path.join("pom.xml").exists()
        || repo_path.join("build.gradle").exists()
        || repo_path.join("build.gradle.kts").exists()
        || repo_path.join("manage.py").exists()
    {
        return Err(
            "Rejected disallowed repository layout (Java/Kotlin/Django project detected)."
                .to_string(),
        );
    }

    match repo_type {
        RepoType::Click => {
            if !repo_path.join("src/click/__init__.py").is_file() {
                return Err(
                    "Invalid pallets/click clone: missing expected 'src/click/__init__.py'."
                        .to_string(),
                );
            }
            let pyproj = fs::read_to_string(repo_path.join("pyproject.toml")).unwrap_or_default();
            let lower = pyproj.to_ascii_lowercase();
            if lower.contains("django") || lower.contains("flask") || lower.contains("fastapi") {
                return Err(
                    "Rejected disallowed Python framework (django/flask/fastapi found in pyproject.toml)."
                        .to_string(),
                );
            }
            if !lower.is_empty() && !lower.contains("name = \"click\"") && !lower.contains("name = 'click'") {
                return Err("pyproject.toml does not identify package 'click'.".to_string());
            }
        }
        RepoType::Zod => {
            let pkg_path = repo_path.join("package.json");
            let raw = fs::read_to_string(&pkg_path)
                .map_err(|_| "Invalid colinhacks/zod clone: missing package.json.".to_string())?;
            let lower = raw.to_ascii_lowercase();
            if lower.contains("\"react\"") || lower.contains("\"next\"") || lower.contains("\"express\"") {
                return Err("Rejected disallowed JS framework (react/next/express detected).".to_string());
            }
            let parsed: serde_json::Value = serde_json::from_str(&raw)
                .map_err(|e| format!("Invalid package.json in zod repo: {e}"))?;
            let name = parsed.get("name").and_then(|v| v.as_str()).unwrap_or("");
            if name != "zod" {
                return Err(format!(
                    "package.json name '{name}' does not match allowed repository 'zod'."
                ));
            }
        }
        RepoType::JsonCpp => {
            let cmake_path = repo_path.join("CMakeLists.txt");
            let raw = fs::read_to_string(&cmake_path)
                .map_err(|_| "Invalid jsoncpp clone: missing CMakeLists.txt.".to_string())?;
            if !raw.to_ascii_lowercase().contains("jsoncpp") {
                return Err("CMakeLists.txt does not identify 'jsoncpp'.".to_string());
            }
        }
    }

    Ok(())
}

/// Rejects bug-fix, regression-fix, or hotfix task descriptions per Track 1 feature-only rules.
pub fn validate_feature_only_scope(title: &str, description: &str) -> Result<(), String> {
    let combined = format!("{title}\n{description}").to_ascii_lowercase();
    let forbidden_phrases = [
        "fix bug",
        "bugfix",
        "bug fix",
        "hotfix",
        "fix crash",
        "fix regression",
        "regression fix",
        "fix broken",
        "patch broken",
        "resolve issue #",
        "fix failing test",
        "restore old behavior",
        "revert upstream",
        "fix memory leak",
        "fix null pointer",
        "fix segfault",
        "fix typo",
    ];
    for phrase in forbidden_phrases {
        if combined.contains(phrase) {
            return Err(format!(
                "Rejected non-feature scope ('{phrase}' detected in '{title}'). Track 1 allows NEW feature development / behavioral extensions only."
            ));
        }
    }
    let words: Vec<&str> = combined.split_whitespace().collect();
    if words.len() < 12 {
        return Err(format!(
            "Feature specification '{title}' is underspecified ({} words; need clear behavioral contract).",
            words.len()
        ));
    }
    if matches!(words.first().copied(), Some("fix" | "repair" | "patch" | "resolve")) {
        return Err(format!(
            "Task title '{title}' starts as a fix/patch instead of a new feature capability."
        ));
    }
    Ok(())
}

/// Enforces True Variation across generated tasks (distinct targets, behaviors, and <= 0.42 Jaccard overlap).
pub fn validate_task_variation<'a, I>(items: I) -> Result<f32, String>
where
    I: IntoIterator<Item = (&'a str, &'a str, &'a str, &'a [String])>,
{
    let rows: Vec<(&str, &str, &str, &[String])> = items.into_iter().collect();
    let mut seen_subsystems: HashSet<String> = HashSet::new();
    let mut seen_titles: HashSet<String> = HashSet::new();

    for (title, subsystem, _, _) in &rows {
        let norm_title = normalize_ident(title);
        if !seen_titles.insert(norm_title) {
            return Err(format!("Duplicate or trivially renamed task title: '{title}'"));
        }
        let norm_sub = normalize_ident(subsystem);
        if !seen_subsystems.insert(norm_sub) {
            return Err(format!(
                "Duplicate primary target subsystem '{subsystem}' across generated batch; tasks must cover substantively different areas."
            ));
        }
    }

    let mut max_jaccard: f32 = 0.0;
    for i in 0..rows.len() {
        for j in (i + 1)..rows.len() {
            let text_a = format!("{} {} {}", rows[i].0, rows[i].2, rows[i].3.join(" "));
            let text_b = format!("{} {} {}", rows[j].0, rows[j].2, rows[j].3.join(" "));
            let sim = jaccard_token_similarity(&text_a, &text_b);
            if sim > max_jaccard {
                max_jaccard = sim;
            }
            if sim > 0.42 {
                return Err(format!(
                    "Insufficient variation between '{}' and '{}' (token Jaccard similarity {:.2} > 0.42).",
                    rows[i].0, rows[j].0, sim
                ));
            }
        }
    }
    Ok(max_jaccard)
}

/// Scans specifications, tests, and scripts for exploits, hardcoded keys, or network dependency.
pub fn scan_security_and_isolation(content: &str, artifact_label: &str) -> Result<(), String> {
    let lower = content.to_ascii_lowercase();
    let blocked_patterns = [
        ("sk-", "Potential OpenAI/secret key prefix"),
        ("nvapi-", "Potential NVIDIA NIM API key prefix"),
        ("ghp_", "Potential GitHub PAT literal"),
        ("xoxb-", "Potential Slack token literal"),
        ("curl | sh", "Piped remote script execution"),
        ("curl | bash", "Piped remote script execution"),
        ("wget -o -", "Remote download pipeline"),
        ("/dev/tcp/", "Reverse shell network socket"),
        ("nc -e", "Netcat reverse shell"),
        ("mkfifo /tmp", "Named-pipe shell payload"),
        ("chmod 777 /", "Insecure root permission tampering"),
        ("rm -rf /", "Destructive root filesystem command"),
    ];
    for (pat, reason) in blocked_patterns {
        if lower.contains(pat) {
            return Err(format!(
                "Security compliance violation in {artifact_label}: {reason} ('{pat}')."
            ));
        }
    }
    if content.contains("AIza") {
        return Err(format!(
            "Security compliance violation in {artifact_label}: Potential Google API key prefix ('AIza')."
        ));
    }

    // Disallow external network access inside verification tests/scripts (except explicit local loopback URLs if any).
    let is_test_or_script = artifact_label.contains("test")
        || artifact_label.contains("solve")
        || artifact_label.contains("instruction");
    if is_test_or_script {
        for net_pat in [
            "requests.get(\"http://",
            "requests.get(\"https://",
            "requests.get('http://",
            "requests.get('https://",
            "urllib.request.urlopen(",
            "fetch(\"http://",
            "fetch(\"https://",
            "fetch('http://",
            "fetch('https://",
            "pip install ",
            "npm install ",
            "apt-get install",
        ] {
            if lower.contains(net_pat)
                && !lower.contains("http://127.0.0.1")
                && !lower.contains("http://localhost")
            {
                return Err(format!(
                    "Isolation violation in {artifact_label}: network-dependent call '{net_pat}' is forbidden at test/solution runtime."
                ));
            }
        }
    }
    Ok(())
}

pub fn jaccard_token_similarity(a: &str, b: &str) -> f32 {
    let set_a = meaningful_tokens(a);
    let set_b = meaningful_tokens(b);
    if set_a.is_empty() && set_b.is_empty() {
        return 0.0;
    }
    let inter = set_a.intersection(&set_b).count() as f32;
    let union = set_a.union(&set_b).count().max(1) as f32;
    inter / union
}

fn meaningful_tokens(text: &str) -> HashSet<String> {
    const STOP: &[&str] = &[
        "the", "and", "for", "with", "that", "this", "from", "into", "when", "should", "must",
        "will", "does", "not", "new", "add", "support", "feature", "task", "test", "tests",
        "file", "files", "value", "values", "error", "method", "option", "click", "zod",
        "jsoncpp",
    ];
    text.split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .map(|s| s.to_ascii_lowercase())
        .filter(|s| s.len() >= 3 && !STOP.contains(&s.as_str()))
        .collect()
}

fn normalize_ident(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect::<String>()
        .to_ascii_lowercase()
}

pub fn run_git_capture(git_exe: &Path, cwd: &Path, args: &[&str]) -> Result<String, String> {
    let mut cmd = Command::new(git_exe);
    cmd.current_dir(cwd).args(args);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd
        .output()
        .map_err(|e| format!("Failed launching git: {e}"))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
        return Err(if stderr.is_empty() { stdout } else { stderr });
    }
    Ok(String::from_utf8_lossy(&out.stdout).to_string())
}
