use crate::compliance::run_git_capture;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use tempfile::TempDir;
use zeor_core::agent_runtime::{AgentEvent, AgentOrchestrator, TurnExtras};
use zeor_core::agent_runtime::modes::AgentMode;
use zeor_core::ai_providers::adapters::{ChatMessage, ChatRole};
use zeor_core::ai_providers::config::{builtin_presets, ProviderConfig, ProviderKind};
use zeor_core::ai_providers::AiProviderManager;
use zeor_core::artifacts::ArtifactManager;
use zeor_core::checkpoints::CheckpointManager;
use zeor_core::evolve::EvolveEngine;
use zeor_core::git_workflow::resolve_git_executable;
use zeor_core::memory::MemoryManager;
use zeor_core::skills::SkillManager;
use zeor_core::terminal_pty::TerminalManager;
use zeor_core::workspace_fs::WorkspaceManager;

/// Headless runtime binding `zeor-core`'s modular engines for Coding Task Factory turns.
pub struct FactoryCoreRuntime {
    pub _temp_cfg: TempDir,
    pub providers: AiProviderManager,
    pub workspace: WorkspaceManager,
    pub skills: SkillManager,
    pub memory: MemoryManager,
    pub artifacts: ArtifactManager,
    pub checkpoints: CheckpointManager,
    pub evolve: EvolveEngine,
    pub terminals: TerminalManager,
    pub has_llm: bool,
    pub provider_label: String,
}

impl FactoryCoreRuntime {
    /// Initializes all `zeor-core` modules cleanly in a fresh temporary state dir.
    /// Reads LLM API keys strictly from process environment variables.
    pub fn from_env(
        provider_override: Option<&str>,
        model_override: Option<&str>,
        base_url_override: Option<&str>,
        allow_no_llm: bool,
    ) -> Result<Self, String> {
        let temp_cfg =
            TempDir::new().map_err(|e| format!("Failed creating temp config dir: {e}"))?;
        let cfg_dir = temp_cfg.path();

        let providers = AiProviderManager::new(cfg_dir).map_err(|e| e.to_string())?;
        let workspace = WorkspaceManager::new(cfg_dir);
        let skills = SkillManager::new(cfg_dir);
        let memory = MemoryManager::new(cfg_dir);
        let artifacts = ArtifactManager::new(cfg_dir);
        let checkpoints = CheckpointManager::new(cfg_dir);
        let evolve = EvolveEngine::new(cfg_dir);
        let terminals = TerminalManager::new();

        let (has_llm, provider_label) = match resolve_env_provider_config(
            provider_override,
            model_override,
            base_url_override,
        ) {
            Ok(cfg) => {
                let lbl = format!("{} ({})", cfg.display_name, cfg.model_id);
                providers
                    .save_provider(cfg, true)
                    .map_err(|e| format!("Failed registering env provider: {e}"))?;
                (true, lbl)
            }
            Err(err) => {
                if allow_no_llm {
                    (false, "offline-demo (no LLM env key)".to_string())
                } else {
                    return Err(err);
                }
            }
        };

        Ok(Self {
            _temp_cfg: temp_cfg,
            providers,
            workspace,
            skills,
            memory,
            artifacts,
            checkpoints,
            evolve,
            terminals,
            has_llm,
            provider_label,
        })
    }

    pub async fn complete_prompt(&self, system: &str, user: &str) -> Result<String, String> {
        let messages = vec![
            ChatMessage {
                role: ChatRole::System,
                content: system.to_string(),
                tool_calls: vec![],
                tool_call_id: None,
                tool_name: None,
            },
            ChatMessage {
                role: ChatRole::User,
                content: user.to_string(),
                tool_calls: vec![],
                tool_call_id: None,
                tool_name: None,
            },
        ];
        let resp = self
            .providers
            .complete_with_tools(None, &messages, &[], |_| {})
            .await
            .map_err(|e| e.to_string())?;
        Ok(resp.text)
    }

    /// Runs a full headless `AgentOrchestrator` turn (`AgentMode::Super`) inside `worktree_path`.
    pub async fn run_super_agent_turn(
        &self,
        turn_id: &str,
        thread_id: &str,
        worktree_path: &Path,
        prompt: &str,
    ) -> Result<String, String> {
        let ws_str = worktree_path.to_string_lossy().to_string();
        self.workspace
            .open_workspace(&ws_str, || {})
            .map_err(|e| format!("Failed opening worktree workspace: {e}"))?;

        let empty_mcp = zeor_core::mcp::McpManager::empty();
        let orchestrator = AgentOrchestrator::new();
        orchestrator.set_mode(AgentMode::Super);

        let history = vec![ChatMessage {
            role: ChatRole::User,
            content: prompt.to_string(),
            tool_calls: vec![],
            tool_call_id: None,
            tool_name: None,
        }];

        let extras = TurnExtras {
            thread_id: Some(thread_id),
            checkpoints: Some(&self.checkpoints),
            usage: None,
            evolve: Some(&self.evolve),
            vision: None,
            terminals: Some(&self.terminals),
        };

        let result = orchestrator
            .run_turn_full(
                turn_id,
                None,
                history,
                &self.providers,
                &self.workspace,
                &self.skills,
                &self.memory,
                &self.artifacts,
                &empty_mcp,
                extras,
                |ev| match ev {
                    AgentEvent::ToolStart { tool_name, .. } => {
                        eprintln!("    [agent:{turn_id}] -> {tool_name}");
                    }
                    AgentEvent::ToolFinished {
                        tool_name,
                        success,
                        changed_file,
                        ..
                    } => {
                        if let Some(f) = changed_file {
                            eprintln!("    [agent:{turn_id}] <- {tool_name} ({success}) [{f}]");
                        }
                    }
                    _ => {}
                },
            )
            .await
            .map_err(|e| format!("AgentOrchestrator failed: {e}"))?;

        Ok(result)
    }
}

/// Strictly resolves AI provider settings from process environment variables.
pub fn resolve_env_provider_config(
    provider_override: Option<&str>,
    model_override: Option<&str>,
    base_url_override: Option<&str>,
) -> Result<ProviderConfig, String> {
    let provider_hint = provider_override
        .map(str::to_string)
        .or_else(|| non_empty_env("ZEOR_PROVIDER"))
        .or_else(auto_detect_provider_from_env)
        .ok_or_else(|| {
            "No AI provider env var configured. Set ZEOR_PROVIDER + API key env (OPENAI_API_KEY, ANTHROPIC_API_KEY, GEMINI_API_KEY, NVIDIA_API_KEY, OPENROUTER_API_KEY, GROQ_API_KEY, DEEPSEEK_API_KEY, or ZEOR_API_KEY), or pass --offline-demo."
                .to_string()
        })?;

    let kind = parse_provider_kind(&provider_hint)?;
    let preset = builtin_presets()
        .into_iter()
        .find(|p| p.kind == kind)
        .ok_or_else(|| format!("No builtin preset for provider '{provider_hint}'"))?;

    let model_id = model_override
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| non_empty_env("ZEOR_MODEL"))
        .unwrap_or_else(|| preset.default_model_id.clone());

    let base_url = base_url_override
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| non_empty_env("ZEOR_BASE_URL"))
        .unwrap_or_else(|| preset.default_base_url.clone());

    let api_key = env_api_key_for_kind(kind).or_else(|| non_empty_env("ZEOR_API_KEY"));
    if preset.requires_api_key && api_key.as_deref().unwrap_or("").is_empty() {
        return Err(format!(
            "Provider '{}' requires an API key via environment variable ({}).",
            preset.display_name,
            expected_env_key_names(kind)
        ));
    }

    Ok(ProviderConfig {
        id: "factory-env".to_string(),
        kind,
        display_name: preset.display_name,
        base_url,
        api_key,
        model_id,
        enabled: true,
    })
}

fn parse_provider_kind(raw: &str) -> Result<ProviderKind, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "openai" => Ok(ProviderKind::Openai),
        "anthropic" | "claude" => Ok(ProviderKind::Anthropic),
        "nvidia" | "nvidia_nim" | "nim" => Ok(ProviderKind::NvidiaNim),
        "gemini" | "google" => Ok(ProviderKind::Gemini),
        "openrouter" => Ok(ProviderKind::Openrouter),
        "groq" => Ok(ProviderKind::Groq),
        "deepseek" => Ok(ProviderKind::Deepseek),
        "mistral" => Ok(ProviderKind::Mistral),
        "xai" | "grok" => Ok(ProviderKind::Xai),
        "ollama" => Ok(ProviderKind::Ollama),
        "lm_studio" | "lmstudio" => Ok(ProviderKind::LmStudio),
        "custom_local" | "local" => Ok(ProviderKind::CustomLocal),
        other => Err(format!("Unsupported ZEOR_PROVIDER '{other}'")),
    }
}

fn auto_detect_provider_from_env() -> Option<String> {
    for (env_name, provider) in [
        ("OPENAI_API_KEY", "openai"),
        ("ANTHROPIC_API_KEY", "anthropic"),
        ("GEMINI_API_KEY", "gemini"),
        ("NVIDIA_API_KEY", "nvidia_nim"),
        ("OPENROUTER_API_KEY", "openrouter"),
        ("GROQ_API_KEY", "groq"),
        ("DEEPSEEK_API_KEY", "deepseek"),
        ("MISTRAL_API_KEY", "mistral"),
        ("XAI_API_KEY", "xai"),
    ] {
        if non_empty_env(env_name).is_some() {
            return Some(provider.to_string());
        }
    }
    None
}

fn env_api_key_for_kind(kind: ProviderKind) -> Option<String> {
    match kind {
        ProviderKind::Openai => non_empty_env("OPENAI_API_KEY"),
        ProviderKind::Anthropic => non_empty_env("ANTHROPIC_API_KEY"),
        ProviderKind::NvidiaNim => {
            non_empty_env("NVIDIA_API_KEY").or_else(|| non_empty_env("NVIDIA_NIM_API_KEY"))
        }
        ProviderKind::Gemini => {
            non_empty_env("GEMINI_API_KEY").or_else(|| non_empty_env("GOOGLE_API_KEY"))
        }
        ProviderKind::Openrouter => non_empty_env("OPENROUTER_API_KEY"),
        ProviderKind::Groq => non_empty_env("GROQ_API_KEY"),
        ProviderKind::Deepseek => non_empty_env("DEEPSEEK_API_KEY"),
        ProviderKind::Mistral => non_empty_env("MISTRAL_API_KEY"),
        ProviderKind::Xai => non_empty_env("XAI_API_KEY"),
        _ => None,
    }
}

fn expected_env_key_names(kind: ProviderKind) -> &'static str {
    match kind {
        ProviderKind::Openai => "OPENAI_API_KEY or ZEOR_API_KEY",
        ProviderKind::Anthropic => "ANTHROPIC_API_KEY or ZEOR_API_KEY",
        ProviderKind::NvidiaNim => "NVIDIA_API_KEY or ZEOR_API_KEY",
        ProviderKind::Gemini => "GEMINI_API_KEY or ZEOR_API_KEY",
        ProviderKind::Openrouter => "OPENROUTER_API_KEY or ZEOR_API_KEY",
        ProviderKind::Groq => "GROQ_API_KEY or ZEOR_API_KEY",
        ProviderKind::Deepseek => "DEEPSEEK_API_KEY or ZEOR_API_KEY",
        ProviderKind::Mistral => "MISTRAL_API_KEY or ZEOR_API_KEY",
        ProviderKind::Xai => "XAI_API_KEY or ZEOR_API_KEY",
        _ => "optional",
    }
}

fn non_empty_env(name: &str) -> Option<String> {
    env::var(name)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// RAII temporary detached git worktree anchored cleanly at `base_commit`.
pub struct IsolatedWorktree {
    repo_root: PathBuf,
    git_exe: PathBuf,
    _holder: TempDir,
    pub path: PathBuf,
}

impl IsolatedWorktree {
    pub fn new(repo_root: &Path, base_commit: &str) -> Result<Self, String> {
        let git_exe =
            resolve_git_executable().ok_or_else(|| "git executable not found".to_string())?;
        let holder =
            TempDir::new().map_err(|e| format!("Failed creating worktree temp parent: {e}"))?;
        let wt_path = holder.path().join("app");
        let wt_str = wt_path.to_string_lossy().to_string();

        run_git_capture(
            &git_exe,
            repo_root,
            &["worktree", "add", "--detach", &wt_str, base_commit],
        )?;

        Ok(Self {
            repo_root: repo_root.to_path_buf(),
            git_exe,
            _holder: holder,
            path: wt_path,
        })
    }

    pub fn diff_all_against_base(&self, exclude_paths: &[&str]) -> Result<String, String> {
        run_git_capture(&self.git_exe, &self.path, &["add", "-N", "."])?;
        let mut args: Vec<&str> = vec!["diff", "--binary", "HEAD", "--", "."];
        let excludes: Vec<String> = exclude_paths
            .iter()
            .map(|p| format!(":(exclude){p}"))
            .collect();
        for ex in &excludes {
            args.push(ex.as_str());
        }
        run_git_capture(&self.git_exe, &self.path, &args)
    }

    pub fn changed_files_against_base(&self) -> Result<Vec<String>, String> {
        let raw = run_git_capture(&self.git_exe, &self.path, &["status", "--porcelain"])?;
        let files = raw
            .lines()
            .filter_map(|line| line.get(3..).map(|p| p.trim().replace('\\', "/")))
            .filter(|s| !s.is_empty())
            .collect();
        Ok(files)
    }

    pub fn reset_hard_clean(&self, base_commit: &str) -> Result<(), String> {
        let _ = run_git_capture(&self.git_exe, &self.path, &["reset", "--hard", base_commit])?;
        let _ = run_git_capture(&self.git_exe, &self.path, &["clean", "-fdx"])?;
        Ok(())
    }

    pub fn run_shell_cmd(&self, command: &str) -> Result<(i32, String), String> {
        let py_src = self.path.join("src");
        let existing_pp = env::var("PYTHONPATH").unwrap_or_default();
        let combined_pp = if py_src.is_dir() {
            if existing_pp.is_empty() {
                py_src.to_string_lossy().to_string()
            } else {
                let sep = if cfg!(target_os = "windows") { ";" } else { ":" };
                format!("{}{sep}{existing_pp}", py_src.display())
            }
        } else {
            existing_pp
        };

        let out = if cfg!(target_os = "windows") {
            let mut c = Command::new("powershell.exe");
            c.args(["-NoProfile", "-NonInteractive", "-Command", command]);
            #[cfg(target_os = "windows")]
            {
                use std::os::windows::process::CommandExt;
                c.creation_flags(0x0800_0000);
            }
            if !combined_pp.is_empty() {
                c.env("PYTHONPATH", &combined_pp);
            }
            c.current_dir(&self.path).output()
        } else {
            let mut c = Command::new("sh");
            c.args(["-lc", command]);
            if !combined_pp.is_empty() {
                c.env("PYTHONPATH", &combined_pp);
            }
            c.current_dir(&self.path).output()
        }
        .map_err(|e| format!("Failed executing '{command}': {e}"))?;

        let combined = format!(
            "{}\n{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        Ok((out.status.code().unwrap_or(-1), combined))
    }
}

impl Drop for IsolatedWorktree {
    fn drop(&mut self) {
        let wt_str = self.path.to_string_lossy().to_string();
        let _ = run_git_capture(
            &self.git_exe,
            &self.repo_root,
            &["worktree", "remove", "--force", &wt_str],
        );
        let _ = run_git_capture(&self.git_exe, &self.repo_root, &["worktree", "prune"]);
        let _ = fs::remove_dir_all(&self.path);
    }
}
