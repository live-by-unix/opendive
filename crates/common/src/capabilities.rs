//! Capability profiles for models. OpenDive never advertises a capability a
//! model does not declare.

use serde::{Deserialize, Serialize};

/// What a model can do. All fields default to conservative values.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelCapabilities {
    pub vision: bool,
    pub reasoning: bool,
    pub tool_calling: bool,
    pub audio_input: bool,
    pub audio_output: bool,
    pub realtime_audio: bool,
    pub streaming: bool,
    pub structured_output: bool,
    /// Context window size in tokens, if known.
    pub context_window: Option<u64>,
}

impl Default for ModelCapabilities {
    fn default() -> Self {
        Self {
            vision: false,
            reasoning: false,
            tool_calling: false,
            audio_input: false,
            audio_output: false,
            realtime_audio: false,
            streaming: true,
            structured_output: true,
            context_window: None,
        }
    }
}

impl ModelCapabilities {
    pub fn full_agent() -> Self {
        Self {
            vision: true,
            reasoning: true,
            tool_calling: true,
            structured_output: true,
            context_window: Some(128_000),
            ..Default::default()
        }
    }
}

/// One entry in the dynamic model registry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelInfo {
    pub id: String,
    pub display_name: Option<String>,
    pub provider_id: String,
    pub capabilities: ModelCapabilities,
}
