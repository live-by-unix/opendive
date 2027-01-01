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
        match std::fs::read_to_string(&path) {
            Ok(text) => match serde_json::from_str::<AppSettings>(&text) {
                Ok(s) => Ok(s),
                Err(e) => {
                    warn!("settings parse failed ({e}); using defaults");
                    Ok(AppSettings::default())
                }
            },
            Err(_) => Ok(AppSettings::default()),
        }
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

    /// Check whether a provider has a stored key.
    pub fn provider_has_key(&self, provider_id: &str) -> bool {
        opendive_providers::secrets::get_key(provider_id).is_some()
    }
}
