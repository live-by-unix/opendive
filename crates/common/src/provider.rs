//! Provider configuration types.

use serde::{Deserialize, Serialize};

/// The kind of provider endpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderKind {
    /// OpenAI-compatible chat completions API.
    OpenAiCompatible,
    /// Anthropic Messages API.
    Anthropic,
    /// Google Gemini generateContent API.
    Gemini,
    /// Ollama local server.
    Ollama,
    /// LM Studio local server (OpenAI-compatible).
    LmStudio,
}

/// A configured provider. API keys are NOT stored here — they live in the
/// OS credential store (keyring) keyed by `id`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderConfig {
    pub id: String,
    pub name: String,
    pub kind: ProviderKind,
    /// Base URL, e.g. "https://api.openai.com/v1".
    pub base_url: String,
    /// Whether this provider requires an API key.
    pub requires_key: bool,
    /// Whether this provider is enabled.
    pub enabled: bool,
    /// Whether this is a local (offline) provider.
    pub local: bool,
}

impl ProviderConfig {
    /// Well-known cloud provider presets.
    pub fn presets() -> Vec<ProviderConfig> {
        vec![
            ProviderConfig {
                id: "openai".into(),
                name: "OpenAI".into(),
                kind: ProviderKind::OpenAiCompatible,
                base_url: "https://api.openai.com/v1".into(),
                requires_key: true,
                enabled: false,
                local: false,
            },
            ProviderConfig {
                id: "anthropic".into(),
                name: "Anthropic".into(),
                kind: ProviderKind::Anthropic,
                base_url: "https://api.anthropic.com".into(),
                requires_key: true,
                enabled: false,
                local: false,
            },
            ProviderConfig {
                id: "gemini".into(),
                name: "Google Gemini".into(),
                kind: ProviderKind::Gemini,
                base_url: "https://generativelanguage.googleapis.com/v1beta".into(),
                requires_key: true,
                enabled: false,
                local: false,
            },
            ProviderConfig {
                id: "groq".into(),
                name: "Groq".into(),
                kind: ProviderKind::OpenAiCompatible,
                base_url: "https://api.groq.com/openai/v1".into(),
                requires_key: true,
                enabled: false,
                local: false,
            },
            ProviderConfig {
                id: "openrouter".into(),
                name: "OpenRouter".into(),
                kind: ProviderKind::OpenAiCompatible,
                base_url: "https://openrouter.ai/api/v1".into(),
                requires_key: true,
                enabled: false,
                local: false,
            },
            ProviderConfig {
                id: "together".into(),
                name: "Together AI".into(),
                kind: ProviderKind::OpenAiCompatible,
                base_url: "https://api.together.xyz/v1".into(),
                requires_key: true,
                enabled: false,
                local: false,
            },
            ProviderConfig {
                id: "fireworks".into(),
                name: "Fireworks AI".into(),
                kind: ProviderKind::OpenAiCompatible,
                base_url: "https://api.fireworks.ai/inference/v1".into(),
                requires_key: true,
                enabled: false,
                local: false,
            },
            ProviderConfig {
                id: "mistral".into(),
                name: "Mistral".into(),
                kind: ProviderKind::OpenAiCompatible,
                base_url: "https://api.mistral.ai/v1".into(),
                requires_key: true,
                enabled: false,
                local: false,
            },
            ProviderConfig {
                id: "deepseek".into(),
                name: "DeepSeek".into(),
                kind: ProviderKind::OpenAiCompatible,
                base_url: "https://api.deepseek.com/v1".into(),
                requires_key: true,
                enabled: false,
                local: false,
            },
            ProviderConfig {
                id: "xai".into(),
                name: "xAI".into(),
                kind: ProviderKind::OpenAiCompatible,
                base_url: "https://api.x.ai/v1".into(),
                requires_key: true,
                enabled: false,
                local: false,
            },
            ProviderConfig {
                id: "cerebras".into(),
                name: "Cerebras".into(),
                kind: ProviderKind::OpenAiCompatible,
                base_url: "https://api.cerebras.ai/v1".into(),
                requires_key: true,
                enabled: false,
                local: false,
            },
            ProviderConfig {
                id: "ollama".into(),
                name: "Ollama (local)".into(),
                kind: ProviderKind::Ollama,
                base_url: "http://localhost:11434".into(),
                requires_key: false,
                enabled: false,
                local: true,
            },
            ProviderConfig {
                id: "lmstudio".into(),
                name: "LM Studio (local)".into(),
                kind: ProviderKind::LmStudio,
                base_url: "http://localhost:1234/v1".into(),
                requires_key: false,
                enabled: false,
                local: true,
            },
        ]
    }
}

/// Model role assignments: which model handles which job.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelRoles {
    /// Primary agent model (planning + actions).
    pub agent: Option<String>,
    /// Vision model for screenshot understanding.
    pub vision: Option<String>,
    /// Voice model for STT/TTS.
    pub voice: Option<String>,
    /// Fast model for classification/decisions.
    pub fast: Option<String>,
}

impl Default for ModelRoles {
    fn default() -> Self {
        Self {
            agent: None,
            vision: None,
            voice: None,
            fast: None,
        }
    }
}
