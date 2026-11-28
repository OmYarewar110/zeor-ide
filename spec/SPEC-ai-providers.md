# Spec: ai-providers — V1

## Objective
Provide a unified Rust AI gateway inside **Zeor IDE** that lets users connect multiple cloud AI providers and local AI models (by custom base URL and local **model ID**) during startup and switch or combine them at any time.

### Assumptions
1. API keys and local provider configurations are stored locally on the user's machine (`%APPDATA%/zeor-ide/providers.json` with restrictive file permissions) rather than a remote sync service.
2. OpenAI, NVIDIA NIM, OpenRouter, Groq, DeepSeek, Mistral, xAI, Ollama, LM Studio, and custom local endpoints can all share an OpenAI-compatible `/v1/chat/completions` + `/v1/models` adapter, while Anthropic uses `/v1/messages` and Google Gemini uses `generateContent` / `streamGenerateContent`.

## Tech Stack
- **Language:** Rust (`stable-x86_64-pc-windows-msvc`)
- **Crates:** `reqwest` (rustls-tls, streaming), `tokio`, `serde`, `serde_json`, `futures-util`, `thiserror`
- **Tauri IPC:** Commands `list_providers`, `save_provider`, `delete_provider`, `test_provider_connection`, `fetch_provider_models`

## Commands
```powershell
# Run Rust unit & integration tests (mock HTTP server) for ai-providers
cargo test --manifest-path src-tauri/Cargo.toml ai_providers

# Type-check & lint Rust code
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
```

## Project Structure
```text
src-tauri/src/ai_providers/
├── mod.rs            # Public gateway trait, ProviderRegistry, unified error enum
├── config.rs         # ProviderConfig, PresetCatalog (OpenAI, Anthropic, NVIDIA NIM, Gemini, OpenRouter, Groq, DeepSeek, Mistral, xAI, Ollama, LM Studio, Custom Local), persistence
├── adapters/
│   ├── mod.rs
│   ├── openai_compat.rs  # Streaming + tool-calls for OpenAI, NVIDIA NIM, Ollama, LM Studio, etc.
│   ├── anthropic.rs      # /v1/messages streaming + tool_use blocks
│   └── gemini.rs         # Gemini streaming + functionCall parts
└── tests.rs          # Mock-server tests for SSE parsing, tool-calls, model-ID routing, error mapping
```

## Code Style
```rust
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderConfig {
    pub id: String,
    pub kind: ProviderKind,
    pub display_name: String,
    pub base_url: String,
    pub api_key: Option<String>,
    pub model_id: String,
    pub enabled: bool,
}
```
- Validate external HTTP responses at the adapter boundary; never unwrap untrusted JSON fields.
- Return structured `ZeorError { code, message, retryable }` across IPC.

## Testing Strategy
- **Unit & Wire-Mock Tests (`cargo test`):** Verify OpenAI-compatible SSE chunk parsing, NVIDIA NIM / Ollama custom `model_id` selection, Anthropic tool-use parsing, Gemini function-call parsing, and structured error mapping (401/404/429/network timeout) without requiring live API keys.

## Boundaries
- **Always:** Redact `api_key` from all logs, error messages, and diagnostics. Allow empty/optional API key for local endpoints (`localhost` / `127.0.0.1`).
- **Ask first:** Changing the persisted config schema in a non-backward-compatible way.
- **Never:** Hardcode API keys, send telemetry, or silently fall back to another paid provider when a selected provider fails.

## Success Criteria
1. User can configure and enable multiple providers simultaneously (e.g., OpenAI + Anthropic + NVIDIA NIM + local Ollama/LM Studio model ID) during startup and edit them in settings.
2. `test_provider_connection` verifies reachability and returns available model IDs (or validates a manually entered local model ID) within a 10s timeout.
3. Streaming text deltas and structured tool calls work uniformly across OpenAI-compatible, Anthropic, and Gemini adapters.

## Out of Scope (Deferred)
- OAuth browser login flows for provider accounts (V2 — V1 uses API keys and local URLs/model IDs).
- OS keychain encryption wrapper beyond local app-data config (V2).
