pub mod adapters;
pub mod config;
#[cfg(test)]
mod tests;

use crate::ai_providers::adapters::{
    anthropic, gemini, openai_compat, ChatMessage, CompletionResponse, ConnectionCheckResult,
    StreamChunk, ToolDefinition,
};
use crate::ai_providers::config::{
    builtin_presets, validate_provider_input, AdapterProtocol, ProviderConfig, ProviderPreset,
    ProviderStore, ProviderSummary,
};
use crate::error::{ZeorError, ZeorResult};
use parking_lot::RwLock;
use reqwest::Client;
use std::path::Path;
use std::time::Duration;

pub struct AiProviderManager {
    store: ProviderStore,
    providers: RwLock<Vec<ProviderConfig>>,
    active_id: RwLock<Option<String>>,
    client: Client,
}

impl AiProviderManager {
    pub fn new(config_dir: &Path) -> ZeorResult<Self> {
        let store = ProviderStore::new(config_dir);
        let (providers, active_id) = store.load_all()?;
        let client = Client::builder()
            .no_proxy()
            .http1_only()
            .tcp_nodelay(true)
            .tcp_keepalive(Some(Duration::from_secs(20)))
            .connect_timeout(Duration::from_secs(15))
            .read_timeout(Duration::from_secs(120))
            .pool_max_idle_per_host(8)
            .pool_idle_timeout(Duration::from_secs(90))
            .build()
            .map_err(|e| ZeorError::new("HTTP_INIT_ERROR", format!("Failed creating HTTP client: {e}"), false))?;

        Ok(Self {
            store,
            providers: RwLock::new(providers),
            active_id: RwLock::new(active_id),
            client,
        })
    }

    pub fn presets(&self) -> Vec<ProviderPreset> {
        builtin_presets()
    }

    pub fn list_summaries(&self) -> (Vec<ProviderSummary>, Option<String>) {
        let guard = self.providers.read();
        let active = self.active_id.read().clone();
        let list = guard.iter().map(ProviderSummary::from).collect();
        (list, active)
    }

    pub fn save_provider(&self, mut cfg: ProviderConfig, set_active: bool) -> ZeorResult<ProviderSummary> {
        if cfg.id.trim().is_empty() {
            cfg.id = uuid::Uuid::new_v4().to_string();
        }
        validate_provider_input(&cfg)?;

        let mut list = self.providers.write();
        if let Some(existing) = list.iter_mut().find(|p| p.id == cfg.id) {
            // Preserve stored API key if UI submitted empty key on edit when key already exists
            if cfg.api_key.as_deref().map(str::trim).unwrap_or("").is_empty() {
                cfg.api_key = existing.api_key.clone();
            }
            *existing = cfg.clone();
        } else {
            list.push(cfg.clone());
        }

        let mut active = self.active_id.write();
        if set_active || active.is_none() {
            *active = Some(cfg.id.clone());
        }

        self.store.save_all(&list, active.as_deref())?;
        Ok(ProviderSummary::from(&cfg))
    }

    pub fn set_active_provider(&self, id: &str) -> ZeorResult<()> {
        let list = self.providers.read();
        if !list.iter().any(|p| p.id == id) {
            return Err(ZeorError::new("NOT_FOUND", format!("Provider '{id}' not found"), false));
        }
        let mut active = self.active_id.write();
        *active = Some(id.to_string());
        self.store.save_all(&list, active.as_deref())?;
        Ok(())
    }

    pub fn delete_provider(&self, id: &str) -> ZeorResult<()> {
        let mut list = self.providers.write();
        let before = list.len();
        list.retain(|p| p.id != id);
        if list.len() == before {
            return Err(ZeorError::new("NOT_FOUND", format!("Provider '{id}' not found"), false));
        }
        let mut active = self.active_id.write();
        if active.as_deref() == Some(id) {
            *active = list.first().map(|p| p.id.clone());
        }
        self.store.save_all(&list, active.as_deref())?;
        Ok(())
    }

    pub fn get_provider(&self, id: Option<&str>) -> ZeorResult<ProviderConfig> {
        let list = self.providers.read();
        let target_id = id
            .map(ToOwned::to_owned)
            .or_else(|| self.active_id.read().clone())
            .ok_or_else(|| ZeorError::new("NO_PROVIDER", "No AI provider configured", false))?;
        list.iter()
            .find(|p| p.id == target_id)
            .cloned()
            .ok_or_else(|| ZeorError::new("NOT_FOUND", format!("Provider '{target_id}' not found"), false))
    }

    pub async fn test_connection(&self, cfg: &ProviderConfig) -> ZeorResult<ConnectionCheckResult> {
        let mut effective = cfg.clone();
        if effective
            .api_key
            .as_deref()
            .map(str::trim)
            .unwrap_or("")
            .is_empty()
            && !effective.id.trim().is_empty()
        {
            if let Some(existing) = self.providers.read().iter().find(|p| p.id == effective.id) {
                effective.api_key = existing.api_key.clone();
            }
        }
        validate_provider_input(&effective)?;
        match effective.kind.protocol() {
            AdapterProtocol::OpenAiCompatible => {
                openai_compat::list_models(&self.client, &effective).await
            }
            AdapterProtocol::Anthropic => anthropic::check_connection(&self.client, &effective).await,
            AdapterProtocol::Gemini => gemini::check_connection(&self.client, &effective).await,
            AdapterProtocol::CactusNeedle => adapters::cactus_needle::check_connection(&effective).await,
        }
    }

    pub async fn complete_with_tools<F>(
        &self,
        provider_id: Option<&str>,
        messages: &[ChatMessage],
        tools: &[ToolDefinition],
        mut on_chunk: F,
    ) -> ZeorResult<CompletionResponse>
    where
        F: FnMut(StreamChunk<'_>) + Send,
    {
        let cfg = self.get_provider(provider_id)?;
        match cfg.kind.protocol() {
            AdapterProtocol::OpenAiCompatible => {
                openai_compat::stream_chat(&self.client, &cfg, messages, tools, on_chunk).await
            }
            AdapterProtocol::Anthropic => {
                anthropic::send_messages(&self.client, &cfg, messages, tools, |delta| {
                    on_chunk(StreamChunk::Text(delta));
                })
                .await
            }
            AdapterProtocol::Gemini => {
                gemini::generate_content(&self.client, &cfg, messages, tools, |delta| {
                    on_chunk(StreamChunk::Text(delta));
                })
                .await
            }
            AdapterProtocol::CactusNeedle => {
                adapters::cactus_needle::complete_with_tools(&cfg, messages, tools, on_chunk).await
            }
        }
    }
}
