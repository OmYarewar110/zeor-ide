use crate::compliance::RepoType;
use std::path::PathBuf;

#[derive(Debug, Clone)]
pub enum CliCommand {
    Generate(GenerateArgs),
    Validate(ValidateArgs),
    Help,
    Version,
}

#[derive(Debug, Clone)]
pub struct GenerateArgs {
    pub repo_path: PathBuf,
    pub repo_type: RepoType,
    pub base_commit: String,
    pub count: usize,
    pub out_dir: PathBuf,
    pub provider: Option<String>,
    pub model: Option<String>,
    pub base_url: Option<String>,
    pub skip_runtime_verify: bool,
    pub offline_blueprint_demo: bool,
}

#[derive(Debug, Clone)]
pub struct ValidateArgs {
    pub tasks_dir: PathBuf,
    pub expected_repo_type: Option<RepoType>,
    pub expected_base_commit: Option<String>,
}

pub fn help_text() -> &'static str {
    "\
zeor-factory — Track 1 Coding Task Factory (Innodata AI Hackathon / Harbor 0.25.x)

USAGE:
  zeor-factory generate [OPTIONS]
  zeor-factory validate --tasks-dir <DIR> [OPTIONS]

GENERATE OPTIONS:
  --repo-path <PATH>       Local clean git clone of starter repository (required)
  --repo-type <TYPE>       Starter repo: click | zod | jsoncpp (default: click)
  --base-commit <SHA>      Clean 40-char git commit SHA recorded as base_commit (required)
  --count <N>              Number of distinct feature tasks to generate (default: 5)
  --out-dir <DIR>          Output directory for Harbor 0.25.x bundles (default: ./generated_tasks)
  --provider <NAME>        LLM provider override (reads ZEOR_PROVIDER or auto-detects from env)
  --model <MODEL_ID>       LLM model override (reads ZEOR_MODEL)
  --base-url <URL>         API base URL override (reads ZEOR_BASE_URL)
  --skip-runtime-verify    Skip host pytest/vitest/ctest verification during packaging
  --offline-demo           Use deterministic architectural demo blueprints without LLM API calls

VALIDATE OPTIONS:
  --tasks-dir <DIR>        Directory containing generated Harbor task folders (required)
  --repo-type <TYPE>       Optional expected repo type (click | zod | jsoncpp)
  --base-commit <SHA>      Optional expected 40-char base_commit SHA

ENVIRONMENT VARIABLES (no hardcoded keys):
  OPENAI_API_KEY / ANTHROPIC_API_KEY / GEMINI_API_KEY / NVIDIA_API_KEY /
  OPENROUTER_API_KEY / GROQ_API_KEY / DEEPSEEK_API_KEY / ZEOR_API_KEY
  ZEOR_PROVIDER / ZEOR_MODEL / ZEOR_BASE_URL
"
}

pub fn parse_args<I, S>(args: I) -> Result<CliCommand, String>
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    let raw: Vec<String> = args.into_iter().map(Into::into).collect();
    let tail = if raw.len() > 1 { &raw[1..] } else { &[][..] };

    if tail.is_empty() || matches!(tail[0].as_str(), "-h" | "--help" | "help") {
        return Ok(CliCommand::Help);
    }
    if matches!(tail[0].as_str(), "-V" | "--version" | "version") {
        return Ok(CliCommand::Version);
    }

    match tail[0].as_str() {
        "generate" => parse_generate(&tail[1..]),
        "validate" => parse_validate(&tail[1..]),
        other => Err(format!(
            "Unknown subcommand '{other}'. Run `zeor-factory --help` for usage."
        )),
    }
}

fn next_flag_value(args: &[String], idx: &mut usize, flag: &str) -> Result<String, String> {
    if *idx + 1 >= args.len() {
        return Err(format!("Missing value after '{flag}'"));
    }
    *idx += 1;
    Ok(args[*idx].clone())
}

fn parse_generate(args: &[String]) -> Result<CliCommand, String> {
    let mut repo_path: Option<PathBuf> = None;
    let mut repo_type = RepoType::Click; // Default starter repository: pallets/click
    let mut base_commit: Option<String> = None;
    let mut count: usize = 5;
    let mut out_dir = PathBuf::from("./generated_tasks");
    let mut provider: Option<String> = None;
    let mut model: Option<String> = None;
    let mut base_url: Option<String> = None;
    let mut skip_runtime_verify = false;
    let mut offline_blueprint_demo = false;

    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        match arg {
            "-h" | "--help" => return Ok(CliCommand::Help),
            "--repo-path" => {
                repo_path = Some(PathBuf::from(next_flag_value(args, &mut i, arg)?));
            }
            "--repo-type" => {
                let raw = next_flag_value(args, &mut i, arg)?;
                repo_type = RepoType::parse(&raw)?;
            }
            "--base-commit" => {
                base_commit = Some(next_flag_value(args, &mut i, arg)?);
            }
            "--count" => {
                let raw = next_flag_value(args, &mut i, arg)?;
                count = raw
                    .parse::<usize>()
                    .map_err(|_| format!("Invalid integer for --count: '{raw}'"))?;
                if count == 0 || count > 25 {
                    return Err("--count must be between 1 and 25".to_string());
                }
            }
            "--out-dir" => {
                out_dir = PathBuf::from(next_flag_value(args, &mut i, arg)?);
            }
            "--provider" => {
                provider = Some(next_flag_value(args, &mut i, arg)?);
            }
            "--model" => {
                model = Some(next_flag_value(args, &mut i, arg)?);
            }
            "--base-url" => {
                base_url = Some(next_flag_value(args, &mut i, arg)?);
            }
            "--skip-runtime-verify" => skip_runtime_verify = true,
            "--offline-demo" => offline_blueprint_demo = true,
            unknown => return Err(format!("Unknown flag for generate: '{unknown}'")),
        }
        i += 1;
    }

    let repo_path = repo_path.ok_or_else(|| "Missing required flag: --repo-path <PATH>".to_string())?;
    let base_commit =
        base_commit.ok_or_else(|| "Missing required flag: --base-commit <40_CHAR_SHA>".to_string())?;
    crate::compliance::validate_base_commit_sha(&base_commit)?;

    Ok(CliCommand::Generate(GenerateArgs {
        repo_path,
        repo_type,
        base_commit: base_commit.to_ascii_lowercase(),
        count,
        out_dir,
        provider,
        model,
        base_url,
        skip_runtime_verify,
        offline_blueprint_demo,
    }))
}

fn parse_validate(args: &[String]) -> Result<CliCommand, String> {
    let mut tasks_dir: Option<PathBuf> = None;
    let mut expected_repo_type: Option<RepoType> = None;
    let mut expected_base_commit: Option<String> = None;

    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        match arg {
            "-h" | "--help" => return Ok(CliCommand::Help),
            "--tasks-dir" => {
                tasks_dir = Some(PathBuf::from(next_flag_value(args, &mut i, arg)?));
            }
            "--repo-type" => {
                expected_repo_type = Some(RepoType::parse(&next_flag_value(args, &mut i, arg)?)?);
            }
            "--base-commit" => {
                let sha = next_flag_value(args, &mut i, arg)?;
                crate::compliance::validate_base_commit_sha(&sha)?;
                expected_base_commit = Some(sha.to_ascii_lowercase());
            }
            unknown => return Err(format!("Unknown flag for validate: '{unknown}'")),
        }
        i += 1;
    }

    let tasks_dir =
        tasks_dir.ok_or_else(|| "Missing required flag: --tasks-dir <DIR>".to_string())?;

    Ok(CliCommand::Validate(ValidateArgs {
        tasks_dir,
        expected_repo_type,
        expected_base_commit,
    }))
}
