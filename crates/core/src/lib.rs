//! Application core: owns all subsystems, persists settings, exposes a
//! unified API consumed by the UI and platform services.

use std::path::PathBuf;
use std::sync::Arc;

use opendive_agent::{AgentEvent, AgentRuntime};
use opendive_common::{AppError, AppSettings, Result};
use opendive_computer_control::ComputerController;
use opendive_history::HistoryStore;
use opendive_memory::MemoryStore;
use opendive_overlay;
use opendive_permissions::PermissionEngine;
use opendive_platform::PlatformServices;
use opendive_providers::ProviderManager;
use opendive_takeover::TakeoverMachine;
use opendive_vision::VisionPipeline;
use parking_lot::RwLock;
use tracing::{info, warn};

/// The fully-wired application.
pub struct AppCore {
    pub settings: RwLock<AppSettings>,
    pub providers: Arc<ProviderManager>,
    pub vision: Arc<VisionPipeline>,
    pub controller: Arc<ComputerController>,
    pub permissions: Arc<PermissionEngine>,
    pub takeover: Arc<TakeoverMachine>,
    pub history: HistoryStore,
    pub memory: MemoryStore,
    pub overlay_state: opendive_overlay::SharedOverlay,
    pub platform: Arc<PlatformServices>,
    pub runtime: Arc<AgentRuntime>,
    /// Handle to the app's tokio runtime, for spawning async work from
    /// non-tokio threads (e.g. iced's executor).
    pub tokio_handle: tokio::runtime::Handle,
    /// Active microphone recorder while push-to-talk is engaged.
    mic: parking_lot::Mutex<Option<opendive_audio::MicRecorder>>,
    settings_path: PathBuf,
}

impl AppCore {
    /// Initialize everything. Falls back to in-memory stores if the data dir
    /// is unavailable.
    pub async fn new() -> Result<Arc<Self>> {
        let settings = Self::load_settings()?;
        let settings_path = Self::settings_path();

        let providers = Arc::new(ProviderManager::new());
        providers.load_providers(settings.providers.clone());

        let vision = Arc::new(VisionPipeline::new(settings.vision.clone()));
        let controller = Arc::new(ComputerController::new()?);
        let permissions = Arc::new(PermissionEngine::with_defaults());
        permissions.set_privacy_paused(settings.privacy_paused);
        let takeover = Arc::new(TakeoverMachine::new());
        let history = HistoryStore::open_default().unwrap_or_else(|e| {
            warn!("history db unavailable ({e}); using in-memory");
            HistoryStore::open_in_memory().expect("in-memory history")
        });
        let memory = MemoryStore::open_default().unwrap_or_else(|e| {
            warn!("memory db unavailable ({e}); using in-memory");
            MemoryStore::open_in_memory().expect("in-memory memory")
        });
        let overlay_state = opendive_overlay::shared_state();
        let platform = Arc::new(PlatformServices::new()?);

        let runtime = Arc::new(AgentRuntime::new(
            providers.clone(),
            vision.clone(),
            controller.clone(),
            permissions.clone(),
            takeover.clone(),
            history.clone(),
            memory.clone(),
            overlay_state.clone(),
            settings.agent.clone(),
        )?);

        // Configure Firecrawl from settings.
        let fc_key = opendive_providers::secrets::get_key("firecrawl");
        runtime.set_firecrawl(
            fc_key,
            settings.firecrawl.base_url.clone(),
            settings.firecrawl.enabled,
        );

        // Discover models from local providers in the background so the
        // registry is populated before the user sends their first instruction.
        {
            let providers_bg = providers.clone();
            tokio::spawn(async move {
                let _ = providers_bg.discover_models().await;
            });
        }

        Ok(Arc::new(Self {
            settings: RwLock::new(settings),
            providers,
            vision,
            controller,
            permissions,
            takeover,
            history,
            memory,
            overlay_state,
            platform,
            runtime,
            tokio_handle: tokio::runtime::Handle::current(),
            mic: parking_lot::Mutex::new(None),
            settings_path,
        }))
    }

    fn settings_path() -> PathBuf {
        dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("opendive")
            .join("settings.json")
    }

    fn load_settings() -> Result<AppSettings> {
        let path = Self::settings_path();
        let mut s = match std::fs::read_to_string(&path) {
            Ok(text) => match serde_json::from_str::<AppSettings>(&text) {
                Ok(s) => s,
                Err(e) => {
                    warn!("settings parse failed ({e}); using defaults");
                    AppSettings::default()
                }
            },
            Err(_) => AppSettings::default(),
        };
        // OpenDive ships with local providers only: keep Ollama / LM Studio
        // entries and ensure both presets exist.
        s.providers.retain(|p| p.local);
        for preset in opendive_common::ProviderConfig::presets() {
            if !s.providers.iter().any(|p| p.id == preset.id) {
                s.providers.push(preset);
            }
        }
        Ok(s)
    }

    /// Persist current settings (secrets are never in this struct).
    pub fn save_settings(&self) -> Result<()> {
        let settings = self.settings.read().clone();
        if let Some(parent) = self.settings_path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| AppError::Storage(format!("create config dir: {e}")))?;
        }
        let text = serde_json::to_string_pretty(&settings)?;
        std::fs::write(&self.settings_path, text)
            .map_err(|e| AppError::Storage(format!("write settings: {e}")))?;
        info!("settings saved");
        Ok(())
    }

    /// Apply settings to live subsystems (call after edits).
    pub fn apply_settings(&self) {
        let s = self.settings.read().clone();
        self.vision.update_settings(s.vision.clone());
        self.permissions.set_privacy_paused(s.privacy_paused);
        self.providers.reload(s.providers.clone());
        let fc_key = opendive_providers::secrets::get_key("firecrawl");
        self.runtime
            .set_firecrawl(fc_key, s.firecrawl.base_url.clone(), s.firecrawl.enabled);
        let _ = self.platform.register_hotkeys(&s.shortcuts);
        self.save_settings().ok();
    }

    /// Update settings and apply.
    pub fn update_settings<F: FnOnce(&mut AppSettings)>(&self, f: F) {
        f(&mut self.settings.write());
        self.apply_settings();
    }

    /// Subscribe to agent events.
    pub fn subscribe(&self) -> tokio::sync::broadcast::Receiver<AgentEvent> {
        self.runtime.subscribe()
    }

    /// Start a task with the configured agent model role.
    pub fn run_instruction(&self, instruction: String) {
        let roles = self.settings.read().roles.clone();
        let agent_role = roles.agent.clone().unwrap_or_else(|| {
            // Fallback: first model with tool calling.
            self.providers
                .registry
                .with_capability(opendive_providers::registry::CapabilityFilter::ToolCalling)
                .first()
                .map(|m| format!("{}:{}", m.provider_id, m.id))
                .unwrap_or_default()
        });
        if agent_role.is_empty() {
            let _ = self.runtime.events.send(AgentEvent::Error(
                "No agent model configured. Add a provider and model in Settings.".into(),
            ));
            return;
        }
        let vision_role = roles.vision.clone();
        self.runtime
            .start_task(instruction, agent_role, vision_role);
    }

    /// Stop the current task.
    pub fn stop_task(&self) {
        self.runtime.stop();
    }

    /// Approve/reject a pending action.
    pub fn respond_approval(&self, id: &str, approved: bool) {
        self.runtime.respond_approval(id, approved);
    }

    /// Takeover controls.
    pub fn takeover_accept(&self) {
        self.runtime.takeover_accept();
    }
    pub fn takeover_user_finished(&self, note: Option<String>) {
        self.runtime.takeover_user_finished(note);
    }
    pub fn takeover_resume(&self) {
        self.runtime.takeover_resume();
    }
    pub fn takeover_cancel(&self) {
        self.runtime.takeover_cancel();
    }

    /// Store an API key in the OS credential store.
    pub fn set_provider_key(&self, provider_id: &str, key: &str) -> Result<()> {
        opendive_providers::secrets::store_key(provider_id, key)
    }

    // ---- Voice ----

    /// Start push-to-talk capture. Returns Err if already recording.
    pub fn voice_start(&self) -> Result<()> {
        let mut mic = self.mic.lock();
        if mic.is_some() {
            return Err(AppError::Other("already recording".into()));
        }
        let device = self.settings.read().audio.microphone.clone();
        let rec = opendive_audio::MicRecorder::new(device);
        rec.start()?;
        *mic = Some(rec);
        Ok(())
    }

    /// Stop capture and return the recorded clip.
    pub fn voice_stop(&self) -> Result<opendive_audio::AudioClip> {
        let rec = self
            .mic
            .lock()
            .take()
            .ok_or_else(|| AppError::Other("not recording".into()))?;
        rec.stop()
    }

    /// Whether a recording is in progress.
    pub fn voice_recording(&self) -> bool {
        self.mic.lock().is_some()
    }

    /// Transcribe an audio clip via the configured STT endpoint.
    pub async fn voice_transcribe(&self, clip: &opendive_audio::AudioClip) -> Result<String> {
        let audio = self.settings.read().audio.clone();
        let base = audio.stt_url.clone().ok_or_else(|| {
            AppError::InvalidInput("No STT endpoint configured (Settings → Voice → STT URL)".into())
        })?;
        let key = opendive_providers::secrets::get_key("stt");
        let t = opendive_audio::Transcriber::new(base, key);
        t.transcribe(clip).await
    }

    /// Speak text via TTS (OpenAI-compatible endpoint or OS speech fallback).
    pub async fn speak(&self, text: &str) -> Result<()> {
        let audio = self.settings.read().audio.clone();
        let key = opendive_providers::secrets::get_key("tts");
        let sp = opendive_audio::Speaker::new(audio.tts_url, key, audio.tts_voice.clone());
        sp.speak(text).await
    }

    /// Check whether a provider has a stored key.
    pub fn provider_has_key(&self, provider_id: &str) -> bool {
        opendive_providers::secrets::get_key(provider_id).is_some()
    }
}
