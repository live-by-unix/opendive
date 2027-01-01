//! Provider manager: builds clients from config, manages the registry,
//! resolves model roles, and stores credentials in the OS keychain.

use std::collections::HashMap;
use std::sync::Arc;

use opendive_common::{AppError, ModelInfo, ProviderConfig, ProviderKind, Result};
use parking_lot::RwLock;
use tracing::warn;

use crate::client::{
    AnthropicClient, GeminiClient, OllamaClient, OpenAiCompatibleClient, ProviderClient,
};
use crate::messages::{ChatRequest, StreamChunk};
use crate::registry::ModelRegistry;
use crate::secrets;

/// Manages configured providers and their clients.
pub struct ProviderManager {
    providers: RwLock<HashMap<String, ProviderConfig>>,
    clients: RwLock<HashMap<String, Arc<dyn ProviderClient>>>,
    pub registry: Arc<ModelRegistry>,
}

impl Default for ProviderManager {
    fn default() -> Self {
        Self::new()
    }
}

impl ProviderManager {
    pub fn new() -> Self {
        Self {
            providers: RwLock::new(HashMap::new()),
            clients: RwLock::new(HashMap::new()),
            registry: Arc::new(ModelRegistry::new()),
        }
    }

    /// Load providers from settings (no keys — keys come from keyring).
    pub fn load_providers(&self, configs: Vec<ProviderConfig>) {
        let mut providers = self.providers.write();
        let mut clients = self.clients.write();
        providers.clear();
        clients.clear();
        for cfg in configs {
            let id = cfg.id.clone();
            if let Some(client) = Self::build_client(&cfg) {
                providers.insert(id.clone(), cfg);
                clients.insert(id, client);
            } else {
                warn!(provider = %cfg.id, "provider config incomplete; skipped");
            }
        }
    }

    fn build_client(cfg: &ProviderConfig) -> Option<Arc<dyn ProviderClient>> {
        if !cfg.enabled {
            return None;
        }
        match cfg.kind {
            ProviderKind::OpenAiCompatible | ProviderKind::LmStudio => {
                let key = secrets::get_key(&cfg.id);
                Some(Arc::new(OpenAiCompatibleClient::new(
                    cfg.id.clone(),
                    cfg.base_url.clone(),
                    key,
                )))
            }
            ProviderKind::Anthropic => {
                let key = secrets::get_key(&cfg.id)?;
                Some(Arc::new(AnthropicClient::new(
                    cfg.id.clone(),
                    cfg.base_url.clone(),
                    key,
                )))
            }
            ProviderKind::Gemini => {
                let key = secrets::get_key(&cfg.id)?;
                Some(Arc::new(GeminiClient::new(
                    cfg.id.clone(),
                    cfg.base_url.clone(),
                    key,
                )))
            }
            ProviderKind::Ollama => Some(Arc::new(OllamaClient::new(
                cfg.id.clone(),
                cfg.base_url.clone(),
            ))),
        }
    }

    /// Rebuild clients (call after enabling/disabling providers or changing keys).
    pub fn reload(&self, configs: Vec<ProviderConfig>) {
        self.load_providers(configs);
    }

    pub fn configs(&self) -> Vec<ProviderConfig> {
        self.providers.read().values().cloned().collect()
    }

    pub fn config(&self, id: &str) -> Option<ProviderConfig> {
        self.providers.read().get(id).cloned()
    }

    pub fn client(&self, provider_id: &str) -> Option<Arc<dyn ProviderClient>> {
        self.clients.read().get(provider_id).cloned()
    }

    /// Upsert a provider config at runtime.
    pub fn upsert_provider(&self, cfg: ProviderConfig) {
        let id = cfg.id.clone();
        let client = Self::build_client(&cfg);
        let mut providers = self.providers.write();
        let mut clients = self.clients.write();
        providers.insert(id.clone(), cfg);
        if let Some(c) = client {
            clients.insert(c.provider_id().to_string(), c);
        } else {
            clients.remove(&id);
        }
    }

    pub fn remove_provider(&self, id: &str) {
        self.providers.write().remove(id);
        self.clients.write().remove(id);
        self.registry.remove_provider(id);
        let _ = secrets::delete_key(id);
    }

    /// Discover models from all enabled providers, populating the registry.
    /// Returns per-provider errors without failing the whole discovery.
    pub async fn discover_models(&self) -> Vec<(String, Result<Vec<ModelInfo>>)> {
        let clients: Vec<Arc<dyn ProviderClient>> = self.clients.read().values().cloned().collect();
        let mut results = Vec::new();
        for client in clients {
            let pid = client.provider_id().to_string();
            match client.list_models().await {
                Ok(models) => {
                    self.registry.upsert_many(models.clone());
                    results.push((pid, Ok(models)));
                }
                Err(e) => {
                    warn!(provider = %pid, error = %e, "model discovery failed");
                    results.push((pid, Err(e)));
                }
            }
        }
        results
    }

    /// Stream a chat completion through a provider.
    pub fn chat_stream(
        &self,
        provider_id: &str,
        req: ChatRequest,
    ) -> Result<crate::client::ChunkStream> {
        let client = self
            .client(provider_id)
            .ok_or_else(|| AppError::Provider(format!("provider {provider_id} not configured")))?;
        Ok(client.chat_stream(req))
    }

    /// Test connectivity for one provider.
    pub async fn test_provider(&self, provider_id: &str) -> Result<()> {
        let client = self
            .client(provider_id)
            .ok_or_else(|| AppError::Provider(format!("provider {provider_id} not enabled")))?;
        client.test_connection().await
    }

    /// Models available for a given role filter.
    pub fn models_for_role(&self, require_vision: bool) -> Vec<ModelInfo> {
        if require_vision {
            self.registry
                .with_capability(crate::registry::CapabilityFilter::Vision)
        } else {
            self.registry.all()
        }
    }
}

/// Collect a full streamed response into a String (for non-streaming uses).
pub async fn collect_stream(mut stream: crate::client::ChunkStream) -> Result<String> {
    use futures_util::StreamExt;
    let mut out = String::new();
    while let Some(chunk) = stream.next().await {
        match chunk? {
            StreamChunk::Text(t) => out.push_str(&t),
            StreamChunk::Done { .. } => break,
        }
    }
    Ok(out)
}
