//! Application settings, persisted to a JSON file (never contains secrets).

use serde::{Deserialize, Serialize};

use crate::provider::{ModelRoles, ProviderConfig};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VisionSettings {
    /// Capture frequency in Hz (0.5–10).
    pub capture_hz: f32,
    /// JPEG/WebP quality 1–100 used when encoding frames for the model.
    pub image_quality: u8,
    /// Max width of captured frame in pixels (downscaled preserving aspect).
    pub max_width: u32,
    /// Only send a frame to the model when it differs from the previous one.
    pub change_detection: bool,
    /// Privacy pause: no capture while true.
    pub paused: bool,
    /// Which display to capture: 0 = primary, or index into displays.
    pub display_index: usize,
}

impl Default for VisionSettings {
    fn default() -> Self {
        Self {
            capture_hz: 1.0,
            image_quality: 70,
            max_width: 1280,
            change_detection: true,
            paused: false,
            display_index: 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudioSettings {
    /// Enable push-to-talk / voice input.
    pub voice_enabled: bool,
    /// Continuous listening mode.
    pub continuous_listening: bool,
    /// TTS voice name (platform dependent).
    pub tts_voice: Option<String>,
    /// TTS speech rate 0.5–2.0.
    pub tts_rate: f32,
    /// Selected microphone device name (None = system default).
    pub microphone: Option<String>,
    /// OpenAI-compatible STT endpoint base URL (e.g. http://localhost:8080/v1
    /// for whisper.cpp server, or https://api.openai.com/v1).
    #[serde(default)]
    pub stt_url: Option<String>,
    /// OpenAI-compatible TTS endpoint base URL.
    #[serde(default)]
    pub tts_url: Option<String>,
    /// Speak agent responses aloud via TTS.
    #[serde(default)]
    pub speak_responses: bool,
}

impl Default for AudioSettings {
    fn default() -> Self {
        Self {
            voice_enabled: true,
            continuous_listening: false,
            tts_voice: None,
            tts_rate: 1.0,
            microphone: None,
            stt_url: None,
            tts_url: None,
            speak_responses: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    Dark,
    Light,
    System,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiSettings {
    pub theme: ThemeMode,
    /// Show the live desktop preview pane.
    pub show_preview: bool,
    /// Show the floating overlay when guiding.
    pub show_overlay: bool,
}

impl Default for UiSettings {
    fn default() -> Self {
        Self {
            theme: ThemeMode::System,
            show_preview: true,
            show_overlay: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShortcutConfig {
    /// e.g. "CmdOrCtrl+Shift+D" — opens quick input.
    pub quick_input: String,
    /// e.g. "CmdOrCtrl+Shift+V" — toggles voice.
    pub voice_toggle: String,
    /// e.g. "CmdOrCtrl+Shift+Esc"-style stop; default "CmdOrCtrl+Alt+Escape" is
    /// awkward; use "CmdOrCtrl+Shift+X".
    pub stop_task: String,
    /// e.g. "CmdOrCtrl+Shift+O" — open main window.
    pub open_window: String,
}

impl Default for ShortcutConfig {
    fn default() -> Self {
        Self {
            quick_input: "CmdOrCtrl+Shift+D".into(),
            voice_toggle: "CmdOrCtrl+Shift+V".into(),
            stop_task: "CmdOrCtrl+Shift+X".into(),
            open_window: "CmdOrCtrl+Shift+O".into(),
        }
    }
}

/// Firecrawl configuration. Key stored in keyring, not here.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct FirecrawlSettings {
    pub enabled: bool,
    /// Custom/self-hosted endpoint; None = https://api.firecrawl.dev
    pub base_url: Option<String>,
}

/// Agent execution limits.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentLimits {
    /// Max actions per task before forced stop.
    pub max_actions: u32,
    /// Max wall-clock seconds per task.
    pub max_seconds: u64,
    /// Max consecutive identical observations before declaring a loop.
    pub max_repeat_observations: u32,
}

impl Default for AgentLimits {
    fn default() -> Self {
        Self {
            max_actions: 100,
            max_seconds: 600,
            max_repeat_observations: 4,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppSettings {
    pub providers: Vec<ProviderConfig>,
    pub roles: ModelRoles,
    pub vision: VisionSettings,
    pub audio: AudioSettings,
    pub ui: UiSettings,
    pub shortcuts: ShortcutConfig,
    pub firecrawl: FirecrawlSettings,
    pub agent: AgentLimits,
    /// Privacy pause: agent may not capture screen or act.
    pub privacy_paused: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            providers: ProviderConfig::presets(),
            roles: ModelRoles::default(),
            vision: VisionSettings::default(),
            audio: AudioSettings::default(),
            ui: UiSettings::default(),
            shortcuts: ShortcutConfig::default(),
            firecrawl: FirecrawlSettings::default(),
            agent: AgentLimits::default(),
            privacy_paused: false,
        }
    }
}
