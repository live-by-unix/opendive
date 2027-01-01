//! Dynamic model registry with capability inference.
//!
//! Capabilities are never claimed unless known. We use curated knowledge for
//! major model families plus conservative name heuristics.

use opendive_common::{ModelCapabilities, ModelInfo};
use serde::{Deserialize, Serialize};

/// Infer capabilities for a model id. Conservative: only sets flags we're
/// confident about.
pub fn infer_capabilities(model_id: &str, provider_id: &str) -> ModelCapabilities {
    let id = model_id.to_lowercase();
    let mut caps = ModelCapabilities::default();

    // Streaming is universally supported by our clients.
    caps.streaming = true;
    caps.structured_output = true;

    // Vision heuristics — model families known to accept images.
    let vision_markers = [
        "gpt-4o",
        "gpt-4.1",
        "gpt-5",
        "o1",
        "o3",
        "o4",
        "claude-3",
        "claude-sonnet-4",
        "claude-opus-4",
        "claude-haiku-4",
        "gemini-1.5",
        "gemini-2",
        "gemini-pro-vision",
        "llava",
        "bakllava",
        "minicpm-v",
        "qwen2-vl",
        "qwen2.5-vl",
        "internvl",
        "pixtral",
        "moondream",
        "cogvlm",
        "vision",
    ];
    caps.vision = vision_markers.iter().any(|m| id.contains(m));

    // Reasoning models.
    let reasoning_markers = [
        "o1",
        "o3",
        "o4",
        "reasoning",
        "r1",
        "qwq",
        "deepseek-r1",
        "claude-opus-4",
        "gemini-2.0-pro",
        "gpt-5",
    ];
    caps.reasoning = reasoning_markers.iter().any(|m| id.contains(m));

    // Tool calling.
    let tool_markers = [
        "gpt-4o",
        "gpt-4.1",
        "gpt-5",
        "o1",
        "o3",
        "o4",
        "claude-3",
        "claude-sonnet-4",
        "claude-opus-4",
        "claude-haiku-4",
        "gemini-1.5",
        "gemini-2",
        "mistral",
        "mixtral",
        "qwen",
        "llama-3",
        "deepseek",
        "function",
    ];
    caps.tool_calling = tool_markers.iter().any(|m| id.contains(m));

    // Audio.
    caps.audio_input =
        id.contains("audio") || id.contains("whisper") || id.contains("gpt-4o-audio");
    caps.audio_output = id.contains("tts") || id.contains("audio");
    caps.realtime_audio = id.contains("realtime");

    // Context window heuristics.
    caps.context_window = if id.contains("gpt-4o") || id.contains("gpt-4.1") {
        Some(128_000)
    } else if id.contains("claude") {
        Some(200_000)
    } else if id.contains("gemini") {
        Some(1_000_000)
    } else if id.contains("deepseek") {
        Some(64_000)
    } else {
        None
    };

    // Local providers: be more conservative about vision unless the name says so.
    if provider_id == "ollama" || provider_id == "lmstudio" {
        caps.vision = id.contains("vision")
            || id.contains("vl")
            || id.contains("llava")
            || id.contains("minicpm")
            || id.contains("qwen2-vl")
            || id.contains("qwen2.5-vl")
            || id.contains("internvl")
            || id.contains("pixtral")
            || id.contains("moondream");
        caps.tool_calling = id.contains("function")
            || id.contains("tools")
            || id.contains("qwen")
            || id.contains("llama-3")
            || id.contains("mistral")
            || id.contains("deepseek");
    }

    caps
}

/// User overrides / manual capability corrections persisted by the UI.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CapabilityOverrides {
    pub entries: Vec<CapabilityOverride>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CapabilityOverride {
    pub model_id: String,
    pub provider_id: String,
    pub capabilities: ModelCapabilities,
}

/// The dynamic registry: discovered + manually-entered models.
#[derive(Debug, Default)]
pub struct ModelRegistry {
    models: parking_lot::RwLock<Vec<ModelInfo>>,
    overrides: parking_lot::RwLock<CapabilityOverrides>,
}

impl ModelRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn upsert(&self, info: ModelInfo) {
        let mut models = self.models.write();
        if let Some(existing) = models
            .iter_mut()
            .find(|m| m.id == info.id && m.provider_id == info.provider_id)
        {
            *existing = info;
        } else {
            models.push(info);
        }
    }

    pub fn upsert_many(&self, infos: Vec<ModelInfo>) {
        for info in infos {
            self.upsert(info);
        }
    }

    /// Remove all models for a provider (e.g. provider deleted/disabled).
    pub fn remove_provider(&self, provider_id: &str) {
        self.models.write().retain(|m| m.provider_id != provider_id);
    }

    pub fn all(&self) -> Vec<ModelInfo> {
        self.models.read().clone()
    }

    /// Models filtered by required capability.
    pub fn with_capability(&self, cap: CapabilityFilter) -> Vec<ModelInfo> {
        self.models
            .read()
            .iter()
            .filter(|m| match cap {
                CapabilityFilter::Vision => m.capabilities.vision,
                CapabilityFilter::ToolCalling => m.capabilities.tool_calling,
                CapabilityFilter::Streaming => m.capabilities.streaming,
                CapabilityFilter::AudioInput => m.capabilities.audio_input,
                CapabilityFilter::Reasoning => m.capabilities.reasoning,
            })
            .cloned()
            .collect()
    }

    /// Find a specific model. Applies user capability overrides.
    pub fn get(&self, provider_id: &str, model_id: &str) -> Option<ModelInfo> {
        let mut info = self
            .models
            .read()
            .iter()
            .find(|m| m.provider_id == provider_id && m.id == model_id)
            .cloned()?;

        // Apply overrides.
        if let Some(ov) = self
            .overrides
            .read()
            .entries
            .iter()
            .find(|o| o.provider_id == provider_id && o.model_id == model_id)
        {
            info.capabilities = ov.capabilities.clone();
        }
        Some(info)
    }

    pub fn set_override(&self, ov: CapabilityOverride) {
        let mut overrides = self.overrides.write();
        if let Some(existing) = overrides
            .entries
            .iter_mut()
            .find(|o| o.provider_id == ov.provider_id && o.model_id == ov.model_id)
        {
            *existing = ov;
        } else {
            overrides.entries.push(ov);
        }
    }

    pub fn overrides(&self) -> CapabilityOverrides {
        self.overrides.read().clone()
    }

    pub fn set_overrides(&self, overrides: CapabilityOverrides) {
        *self.overrides.write() = overrides;
    }
}

#[derive(Debug, Clone, Copy)]
pub enum CapabilityFilter {
    Vision,
    ToolCalling,
    Streaming,
    AudioInput,
    Reasoning,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(id: &str) -> ModelInfo {
        ModelInfo {
            id: id.into(),
            display_name: None,
            provider_id: "test".into(),
            capabilities: ModelCapabilities::default(),
        }
    }

    #[test]
    fn capability_inference() {
        let v = infer_capabilities("qwen2.5vl:7b", "ollama");
        assert!(v.vision, "vl model should infer vision");
        let t = infer_capabilities("llama3.1:8b", "ollama");
        assert!(!t.vision);
        assert!(t.streaming);
    }

    #[test]
    fn registry_filter_and_get() {
        let r = ModelRegistry::new();
        r.upsert(info("a"));
        r.upsert(info("b"));
        assert_eq!(r.all().len(), 2);
        assert!(r.get("test", "a").is_some());
        assert!(r.get("test", "zzz").is_none());
        r.remove_provider("test");
        assert!(r.all().is_empty());
    }

    #[test]
    fn overrides_apply() {
        let r = ModelRegistry::new();
        r.upsert(info("m"));
        r.set_override(CapabilityOverride {
            model_id: "m".into(),
            provider_id: "test".into(),
            capabilities: ModelCapabilities {
                vision: true,
                ..Default::default()
            },
        });
        let m = r.get("test", "m").unwrap();
        assert!(m.capabilities.vision);
    }
}
