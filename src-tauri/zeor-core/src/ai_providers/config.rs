use crate::error::{ZeorError, ZeorResult};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderKind {
    Openai,
    Anthropic,
    NvidiaNim,
    Gemini,
    Openrouter,
    Groq,
    Deepseek,
    Mistral,
    Xai,
    Ollama,
    LmStudio,
    CustomLocal,
    CactusNeedle,
}

impl ProviderKind {
    pub fn protocol(&self) -> AdapterProtocol {
        match self {
            ProviderKind::Anthropic => AdapterProtocol::Anthropic,
            ProviderKind::Gemini => AdapterProtocol::Gemini,
            ProviderKind::CactusNeedle => AdapterProtocol::CactusNeedle,
            _ => AdapterProtocol::OpenAiCompatible,
        }
    }

    pub fn is_local(&self) -> bool {
        matches!(
            self,
            ProviderKind::Ollama
                | ProviderKind::LmStudio
                | ProviderKind::CustomLocal
                | ProviderKind::CactusNeedle
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AdapterProtocol {
    OpenAiCompatible,
    Anthropic,
    Gemini,
    CactusNeedle,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderPreset {
    pub kind: ProviderKind,
    pub display_name: String,
    pub default_base_url: String,
    pub default_model_id: String,
    pub requires_api_key: bool,
    pub is_local: bool,
    pub placeholder_model_ids: Vec<String>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderConfig {
    pub id: String,
    pub kind: ProviderKind,
    pub display_name: String,
    pub base_url: String,
    #[serde(default)]
    pub api_key: Option<String>,
    pub model_id: String,
    pub enabled: bool,
}

/// Redact secrets whenever `ProviderConfig` is formatted for debug logs.
impl std::fmt::Debug for ProviderConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProviderConfig")
            .field("id", &self.id)
            .field("kind", &self.kind)
            .field("display_name", &self.display_name)
            .field("base_url", &self.base_url)
            .field("api_key", &self.api_key.as_ref().map(|_| "[REDACTED]"))
            .field("model_id", &self.model_id)
            .field("enabled", &self.enabled)
            .finish()
    }
}

/// Safe DTO returned to UI without exposing raw API keys unnecessarily in logs.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderSummary {
    pub id: String,
    pub kind: ProviderKind,
    pub display_name: String,
    pub base_url: String,
    pub has_api_key: bool,
    pub masked_key: Option<String>,
    pub model_id: String,
    pub enabled: bool,
    pub is_local: bool,
}

impl From<&ProviderConfig> for ProviderSummary {
    fn from(cfg: &ProviderConfig) -> Self {
        let trimmed = cfg
            .api_key
            .as_deref()
            .map(str::trim)
            .filter(|k| !k.is_empty());
        let masked_key = trimmed.map(mask_secret);
        Self {
            id: cfg.id.clone(),
            kind: cfg.kind,
            display_name: cfg.display_name.clone(),
            base_url: cfg.base_url.clone(),
            has_api_key: trimmed.is_some(),
            masked_key,
            model_id: cfg.model_id.clone(),
            enabled: cfg.enabled,
            is_local: cfg.kind.is_local(),
        }
    }
}

pub fn mask_secret(secret: &str) -> String {
    let chars: Vec<char> = secret.chars().collect();
    if chars.len() <= 8 {
        return "••••••••".to_string();
    }
    let prefix: String = chars.iter().take(4).collect();
    let suffix: String = chars.iter().skip(chars.len() - 4).collect();
    format!("{prefix}••••{suffix}")
}

pub fn builtin_presets() -> Vec<ProviderPreset> {
    vec![
        ProviderPreset {
            kind: ProviderKind::Openai,
            display_name: "OpenAI".to_string(),
            default_base_url: "https://api.openai.com/v1".to_string(),
            default_model_id: "gpt-4.1".to_string(),
            requires_api_key: true,
            is_local: false,
            placeholder_model_ids: vec![
                "gpt-4.1".to_string(),
                "gpt-4o".to_string(),
                "o4-mini".to_string(),
            ],
        },
        ProviderPreset {
            kind: ProviderKind::Anthropic,
            display_name: "Anthropic".to_string(),
            default_base_url: "https://api.anthropic.com".to_string(),
            default_model_id: "claude-sonnet-4-5-20250929".to_string(),
            requires_api_key: true,
            is_local: false,
            placeholder_model_ids: vec![
                "claude-sonnet-4-5-20250929".to_string(),
                "claude-opus-4-1-20250805".to_string(),
                "claude-3-5-haiku-latest".to_string(),
            ],
        },
        ProviderPreset {
            kind: ProviderKind::NvidiaNim,
            display_name: "NVIDIA NIM".to_string(),
            default_base_url: "https://integrate.api.nvidia.com/v1".to_string(),
            default_model_id: "meta/llama-3.3-70b-instruct".to_string(),
            requires_api_key: true,
            is_local: false,
            placeholder_model_ids: vec![
                "meta/llama-3.3-70b-instruct".to_string(),
                "deepseek-ai/deepseek-r1".to_string(),
                "qwen/qwen2.5-coder-32b-instruct".to_string(),
            ],
        },
        ProviderPreset {
            kind: ProviderKind::Gemini,
            display_name: "Google Gemini".to_string(),
            default_base_url: "https://generativelanguage.googleapis.com/v1beta".to_string(),
            default_model_id: "gemini-2.5-flash".to_string(),
            requires_api_key: true,
            is_local: false,
            placeholder_model_ids: vec![
                "gemini-2.5-flash".to_string(),
                "gemini-2.5-pro".to_string(),
            ],
        },
        ProviderPreset {
            kind: ProviderKind::Openrouter,
            display_name: "OpenRouter".to_string(),
            default_base_url: "https://openrouter.ai/api/v1".to_string(),
            default_model_id: "anthropic/claude-sonnet-4".to_string(),
            requires_api_key: true,
            is_local: false,
            placeholder_model_ids: vec![
                "anthropic/claude-sonnet-4".to_string(),
                "openai/gpt-4.1".to_string(),
            ],
        },
        ProviderPreset {
            kind: ProviderKind::Groq,
            display_name: "Groq".to_string(),
            default_base_url: "https://api.groq.com/openai/v1".to_string(),
            default_model_id: "llama-3.3-70b-versatile".to_string(),
            requires_api_key: true,
            is_local: false,
            placeholder_model_ids: vec!["llama-3.3-70b-versatile".to_string()],
        },
        ProviderPreset {
            kind: ProviderKind::Deepseek,
            display_name: "DeepSeek".to_string(),
            default_base_url: "https://api.deepseek.com/v1".to_string(),
            default_model_id: "deepseek-chat".to_string(),
            requires_api_key: true,
            is_local: false,
            placeholder_model_ids: vec![
                "deepseek-chat".to_string(),
                "deepseek-reasoner".to_string(),
            ],
        },
        ProviderPreset {
            kind: ProviderKind::Mistral,
            display_name: "Mistral".to_string(),
            default_base_url: "https://api.mistral.ai/v1".to_string(),
            default_model_id: "codestral-latest".to_string(),
            requires_api_key: true,
            is_local: false,
            placeholder_model_ids: vec![
                "codestral-latest".to_string(),
                "mistral-large-latest".to_string(),
            ],
        },
        ProviderPreset {
            kind: ProviderKind::Xai,
            display_name: "xAI (Grok)".to_string(),
            default_base_url: "https://api.x.ai/v1".to_string(),
            default_model_id: "grok-3".to_string(),
            requires_api_key: true,
            is_local: false,
            placeholder_model_ids: vec!["grok-3".to_string()],
        },
        ProviderPreset {
            kind: ProviderKind::Ollama,
            display_name: "Ollama (Local)".to_string(),
            default_base_url: "http://127.0.0.1:11434/v1".to_string(),
            default_model_id: "qwen2.5-coder:latest".to_string(),
            requires_api_key: false,
            is_local: true,
            placeholder_model_ids: vec![
                "qwen2.5-coder:latest".to_string(),
                "llama3.2:latest".to_string(),
                "deepseek-r1:8b".to_string(),
            ],
        },
        ProviderPreset {
            kind: ProviderKind::LmStudio,
            display_name: "LM Studio (Local)".to_string(),
            default_base_url: "http://127.0.0.1:1234/v1".to_string(),
            default_model_id: "local-model".to_string(),
            requires_api_key: false,
            is_local: true,
            placeholder_model_ids: vec!["local-model".to_string()],
        },
        ProviderPreset {
            kind: ProviderKind::CustomLocal,
            display_name: "Custom Local / Self-Hosted".to_string(),
            default_base_url: "http://127.0.0.1:8000/v1".to_string(),
            default_model_id: "".to_string(),
            requires_api_key: false,
            is_local: true,
            placeholder_model_ids: vec![],
        },
        ProviderPreset {
            kind: ProviderKind::CactusNeedle,
            display_name: "Needle 3 Web Browser (Cactus Local)".to_string(),
            default_base_url: "local://cactus-needle".to_string(),
            default_model_id: "needle3-browser.cact".to_string(),
            requires_api_key: false,
            is_local: true,
            placeholder_model_ids: vec![
                "needle3-browser.cact".to_string(),
                "needle3.cact".to_string(),
            ],
        },
    ]
}

pub fn default_config_dir() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("zeor-ide")
}

#[derive(Debug, Clone)]
pub struct ProviderStore {
    path: PathBuf,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PersistedProviders {
    providers: Vec<ProviderConfig>,
    active_provider_id: Option<String>,
}

impl ProviderStore {
    pub fn new(config_dir: &Path) -> Self {
        Self {
            path: config_dir.join("providers.json"),
        }
    }

    pub fn load_all(&self) -> ZeorResult<(Vec<ProviderConfig>, Option<String>)> {
        if !self.path.exists() {
            return Ok((Vec::new(), None));
        }
        let raw = fs::read_to_string(&self.path).map_err(|e| {
            ZeorError::new("CONFIG_READ_ERROR", format!("Failed reading provider config: {e}"), false)
        })?;
        let parsed: PersistedProviders = serde_json::from_str(&raw).map_err(|e| {
            ZeorError::new("CONFIG_PARSE_ERROR", format!("Invalid provider config JSON: {e}"), false)
        })?;
        Ok((parsed.providers, parsed.active_provider_id))
    }

    pub fn save_all(&self, providers: &[ProviderConfig], active_id: Option<&str>) -> ZeorResult<()> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent).map_err(|e| {
                ZeorError::new("CONFIG_WRITE_ERROR", format!("Failed creating config dir: {e}"), false)
            })?;
        }
        let payload = PersistedProviders {
            providers: providers.to_vec(),
            active_provider_id: active_id.map(ToOwned::to_owned),
        };
        let json = serde_json::to_string_pretty(&payload).map_err(|e| {
            ZeorError::new("CONFIG_SERIALIZE_ERROR", format!("Failed serializing providers: {e}"), false)
        })?;
        fs::write(&self.path, json).map_err(|e| {
            ZeorError::new("CONFIG_WRITE_ERROR", format!("Failed writing provider config: {e}"), false)
        })?;
        Ok(())
    }
}

pub fn validate_provider_input(cfg: &ProviderConfig) -> ZeorResult<()> {
    if cfg.display_name.trim().is_empty() {
        return Err(ZeorError::new("VALIDATION_ERROR", "Provider display name is required", false));
    }
    let url = cfg.base_url.trim();
    if cfg.kind != ProviderKind::CactusNeedle
        && !(url.starts_with("http://") || url.starts_with("https://"))
    {
        return Err(ZeorError::new(
            "VALIDATION_ERROR",
            "Base URL must start with http:// or https://",
            false,
        ));
    }
    if cfg.model_id.trim().is_empty() {
        return Err(ZeorError::new(
            "VALIDATION_ERROR",
            "Model ID is required (enter a cloud or local model ID)",
            false,
        ));
    }
    if !cfg.kind.is_local() {
        let has_key = cfg
            .api_key
            .as_deref()
            .map(|k| !k.trim().is_empty())
            .unwrap_or(false);
        if !has_key {
            return Err(ZeorError::new(
                "VALIDATION_ERROR",
                format!("API key is required for {}", cfg.display_name),
                false,
            ));
        }
    }
    Ok(())
}
