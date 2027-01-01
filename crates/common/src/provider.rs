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
    /// Built-in provider presets: local inference servers only.
    pub fn presets() -> Vec<ProviderConfig> {
        vec![
            ProviderConfig {
                id: "ollama".into(),
                name: "Ollama".into(),
                kind: ProviderKind::Ollama,
                base_url: "http://localhost:11434".into(),
                requires_key: false,
                enabled: true,
                local: true,
            },
            ProviderConfig {
                id: "lmstudio".into(),
                name: "LM Studio".into(),
                kind: ProviderKind::LmStudio,
                base_url: "http://localhost:1234/v1".into(),
                requires_key: false,
                enabled: true,
                local: true,
            },
        ]
    }
}

/// Model role assignments: which model handles which job.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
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
