//! HTTP clients for each provider API family.
//!
//! All clients share the same surface: list models, stream chat completions,
//! and a connectivity test. They never see agent internals.

use std::pin::Pin;

use async_trait::async_trait;
use futures_util::{Stream, StreamExt};
use opendive_common::{AppError, ModelInfo, ProviderKind, Result};
use reqwest::header::{HeaderMap, HeaderValue, AUTHORIZATION, CONTENT_TYPE};
use serde_json::{json, Value};
use tracing::{debug, warn};

use crate::messages::{ChatMessage, ChatRequest, ContentPart, MessageContent, Role, StreamChunk};
use crate::registry::infer_capabilities;

pub type ChunkStream = Pin<Box<dyn Stream<Item = Result<StreamChunk>> + Send>>;

#[async_trait]
pub trait ProviderClient: Send + Sync {
    fn provider_id(&self) -> &str;
    fn kind(&self) -> ProviderKind;

    /// List models the provider reports. May return an empty vec if the
    /// endpoint doesn't support listing (caller falls back to manual entry).
    async fn list_models(&self) -> Result<Vec<ModelInfo>>;

    /// Stream a chat completion.
    fn chat_stream(&self, req: ChatRequest) -> ChunkStream;

    /// Cheap connectivity/auth check.
    async fn test_connection(&self) -> Result<()>;
}

fn http_client(timeout_secs: u64) -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(timeout_secs))
        .build()
        .unwrap_or_else(|_| reqwest::Client::new())
}

// ---------------------------------------------------------------------------
// OpenAI-compatible (OpenAI, Groq, OpenRouter, Together, Fireworks, Mistral,
// DeepSeek, xAI, Cerebras, LM Studio, custom endpoints)
// ---------------------------------------------------------------------------

pub struct OpenAiCompatibleClient {
    provider_id: String,
    base_url: String,
    api_key: Option<String>,
    extra_headers: Vec<(String, String)>,
}

impl OpenAiCompatibleClient {
    pub fn new(
        provider_id: impl Into<String>,
        base_url: impl Into<String>,
        api_key: Option<String>,
    ) -> Self {
        Self {
            provider_id: provider_id.into(),
            base_url: base_url.into(),
            api_key,
            extra_headers: Vec::new(),
        }
    }

    fn headers(&self) -> HeaderMap {
        let mut h = HeaderMap::new();
        h.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        if let Some(key) = &self.api_key {
            if let Ok(v) = HeaderValue::from_str(&format!("Bearer {key}")) {
                h.insert(AUTHORIZATION, v);
            }
        }
        for (k, v) in &self.extra_headers {
            if let (Ok(name), Ok(val)) = (
                k.parse::<reqwest::header::HeaderName>(),
                HeaderValue::from_str(v),
            ) {
                h.insert(name, val);
            }
        }
        h
    }

    fn to_openai_messages(messages: &[ChatMessage]) -> Vec<Value> {
        messages
            .iter()
            .map(|m| {
                let role = match m.role {
                    Role::System => "system",
                    Role::User => "user",
                    Role::Assistant => "assistant",
                };
                match &m.content {
                    MessageContent::Text(t) => json!({"role": role, "content": t}),
                    MessageContent::Parts(parts) => {
                        let content: Vec<Value> = parts
                            .iter()
                            .map(|p| match p {
                                ContentPart::Text { text } => {
                                    json!({"type": "text", "text": text})
                                }
                                ContentPart::Image { data, mime } => json!({
                                    "type": "image_url",
                                    "image_url": {"url": format!("data:{mime};base64,{data}")}
                                }),
                            })
                            .collect();
                        json!({"role": role, "content": content})
                    }
                }
            })
            .collect()
    }
}

#[async_trait]
impl ProviderClient for OpenAiCompatibleClient {
    fn provider_id(&self) -> &str {
        &self.provider_id
    }
    fn kind(&self) -> ProviderKind {
        ProviderKind::OpenAiCompatible
    }

    async fn list_models(&self) -> Result<Vec<ModelInfo>> {
        let client = http_client(15);
        let url = format!("{}/models", self.base_url.trim_end_matches('/'));
        let resp = client.get(&url).headers(self.headers()).send().await?;
        if !resp.status().is_success() {
            return Err(AppError::Provider(format!(
                "list models failed: HTTP {}",
                resp.status()
            )));
        }
        let body: Value = resp.json().await?;
        let models = body
            .get("data")
            .and_then(|d| d.as_array())
            .cloned()
            .unwrap_or_default();
        Ok(models
            .iter()
            .filter_map(|m| {
                let id = m.get("id")?.as_str()?.to_string();
                Some(ModelInfo {
                    id: id.clone(),
                    display_name: m
                        .get("name")
                        .and_then(|n| n.as_str())
                        .map(|s| s.to_string()),
                    provider_id: self.provider_id.clone(),
                    capabilities: infer_capabilities(&id, self.provider_id()),
                })
            })
            .collect())
    }

    fn chat_stream(&self, req: ChatRequest) -> ChunkStream {
        let client = http_client(120);
        let url = format!("{}/chat/completions", self.base_url.trim_end_matches('/'));
        let provider_id = self.provider_id.clone();
        let headers = self.headers();

        let mut body = json!({
            "model": req.model,
            "messages": Self::to_openai_messages(&req.messages),
            "stream": true,
        });
        if let Some(mt) = req.max_tokens {
            body["max_tokens"] = json!(mt);
        }
        if let Some(t) = req.temperature {
            body["temperature"] = json!(t);
        }
        if req.json_mode {
            body["response_format"] = json!({"type": "json_object"});
        }

        let stream = async_stream::stream! {
            let resp = match client.post(&url).headers(headers.clone()).json(&body).send().await {
                Ok(r) => r,
                Err(e) => {
                    yield Err(AppError::from(e));
                    return;
                }
            };
            if !resp.status().is_success() {
                let status = resp.status();
                let text = resp.text().await.unwrap_or_default();
                // Never echo request bodies (they may contain screenshot data).
                warn!(provider = %provider_id, %status, "provider HTTP error");
                yield Err(AppError::Provider(format!("HTTP {status}: {}", truncate(&text, 300))));
                return;
            }
            let mut sse = resp.bytes_stream();
            let mut buf = String::new();
            while let Some(chunk) = sse.next().await {
                let bytes = match chunk {
                    Ok(b) => b,
                    Err(e) => {
                        yield Err(AppError::from(e));
                        return;
                    }
                };
                buf.push_str(&String::from_utf8_lossy(&bytes));
                // SSE events separated by blank lines.
                while let Some(pos) = buf.find("\n\n") {
                    let event = buf[..pos].to_string();
                    buf = buf[pos + 2..].to_string();
                    for line in event.lines() {
                        let line = line.trim();
                        if let Some(data) = line.strip_prefix("data:") {
                            let data = data.trim();
                            if data == "[DONE]" {
                                yield Ok(StreamChunk::Done { finish_reason: None });
                                continue;
                            }
                            if let Ok(v) = serde_json::from_str::<Value>(data) {
                                if let Some(delta) = v
                                    .pointer("/choices/0/delta/content")
                                    .and_then(|c| c.as_str())
                                {
                                    if !delta.is_empty() {
                                        yield Ok(StreamChunk::Text(delta.to_string()));
                                    }
                                }
                                if let Some(fr) = v
                                    .pointer("/choices/0/finish_reason")
                                    .and_then(|f| f.as_str())
                                {
                                    yield Ok(StreamChunk::Done {
                                        finish_reason: Some(fr.to_string()),
                                    });
                                }
                            } else {
                                debug!("unparseable SSE chunk");
                            }
                        }
                    }
                }
            }
            yield Ok(StreamChunk::Done { finish_reason: None });
        };
        Box::pin(stream)
    }

    async fn test_connection(&self) -> Result<()> {
        let client = http_client(10);
        let url = format!("{}/models", self.base_url.trim_end_matches('/'));
        let resp = client.get(&url).headers(self.headers()).send().await?;
        if resp.status().is_success() || resp.status().as_u16() == 404 {
            // 404 on /models is fine for endpoints that don't list models.
            return Ok(());
        }
        Err(AppError::Provider(format!("HTTP {}", resp.status())))
    }
}

fn truncate(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_string()
    } else {
        s.chars().take(n).collect::<String>() + "…"
    }
}

// ---------------------------------------------------------------------------
// Anthropic Messages API
// ---------------------------------------------------------------------------

pub struct AnthropicClient {
    provider_id: String,
    base_url: String,
    api_key: String,
}

impl AnthropicClient {
    pub fn new(
        provider_id: impl Into<String>,
        base_url: impl Into<String>,
        api_key: String,
    ) -> Self {
        Self {
            provider_id: provider_id.into(),
            base_url: base_url.into(),
            api_key,
        }
    }

    fn headers(&self) -> HeaderMap {
        let mut h = HeaderMap::new();
        h.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        h.insert(
            "x-api-key",
            HeaderValue::from_str(&self.api_key).unwrap_or_else(|_| HeaderValue::from_static("")),
        );
        h.insert("anthropic-version", HeaderValue::from_static("2023-06-01"));
        h
    }

    fn to_anthropic_messages(messages: &[ChatMessage]) -> (String, Vec<Value>) {
        let mut system = String::new();
        let mut out = Vec::new();
        for m in messages {
            match m.role {
                Role::System => {
                    if !system.is_empty() {
                        system.push('\n');
                    }
                    system.push_str(&m.text());
                }
                Role::User => {
                    let content = match &m.content {
                        MessageContent::Text(t) => vec![json!({"type":"text","text":t})],
                        MessageContent::Parts(parts) => parts
                            .iter()
                            .map(|p| match p {
                                ContentPart::Text { text } => json!({"type":"text","text":text}),
                                ContentPart::Image { data, mime } => json!({
                                    "type":"image",
                                    "source":{"type":"base64","media_type":mime,"data":data}
                                }),
                            })
                            .collect(),
                    };
                    out.push(json!({"role":"user","content":content}));
                }
                Role::Assistant => {
                    out.push(json!({"role":"assistant","content":m.text()}));
                }
            }
        }
        (system, out)
    }
}

#[async_trait]
impl ProviderClient for AnthropicClient {
    fn provider_id(&self) -> &str {
        &self.provider_id
    }
    fn kind(&self) -> ProviderKind {
        ProviderKind::Anthropic
    }

    async fn list_models(&self) -> Result<Vec<ModelInfo>> {
        // Anthropic doesn't have a public model-list endpoint; return curated list.
        Ok(
            vec!["claude-opus-4-5", "claude-sonnet-4-5", "claude-haiku-4-5"]
                .into_iter()
                .map(|id| ModelInfo {
                    id: id.to_string(),
                    display_name: None,
                    provider_id: self.provider_id.clone(),
                    capabilities: infer_capabilities(id, self.provider_id()),
                })
                .collect(),
        )
    }

    fn chat_stream(&self, req: ChatRequest) -> ChunkStream {
        let client = http_client(120);
        let url = format!("{}/v1/messages", self.base_url.trim_end_matches('/'));
        let (system, messages) = Self::to_anthropic_messages(&req.messages);
        let provider_id = self.provider_id.clone();
        let headers = self.headers();

        let mut body = json!({
            "model": req.model,
            "max_tokens": req.max_tokens.unwrap_or(4096),
            "stream": true,
            "messages": messages,
        });
        if !system.is_empty() {
            body["system"] = json!(system);
        }
        if let Some(t) = req.temperature {
            body["temperature"] = json!(t);
        }

        let stream = async_stream::stream! {
            let resp = match client.post(&url).headers(headers).json(&body).send().await {
                Ok(r) => r,
                Err(e) => { yield Err(AppError::from(e)); return; }
            };
            if !resp.status().is_success() {
                let status = resp.status();
                let text = resp.text().await.unwrap_or_default();
                warn!(provider = %provider_id, %status, "anthropic HTTP error");
                yield Err(AppError::Provider(format!("HTTP {status}: {}", truncate(&text, 300))));
                return;
            }
            let mut sse = resp.bytes_stream();
            let mut buf = String::new();
            while let Some(chunk) = sse.next().await {
                let bytes = match chunk { Ok(b) => b, Err(e) => { yield Err(AppError::from(e)); return; } };
                buf.push_str(&String::from_utf8_lossy(&bytes));
                while let Some(pos) = buf.find("\n\n") {
                    let event = buf[..pos].to_string();
                    buf = buf[pos + 2..].to_string();
                    for line in event.lines() {
                        let line = line.trim();
                        if let Some(data) = line.strip_prefix("data:") {
                            let data = data.trim();
                            if let Ok(v) = serde_json::from_str::<Value>(data) {
                                let t = v.pointer("/delta/text").and_then(|x| x.as_str());
                                if let Some(t) = t {
                                    if !t.is_empty() { yield Ok(StreamChunk::Text(t.to_string())); }
                                }
                                if v.get("type").and_then(|x| x.as_str()) == Some("message_stop") {
                                    yield Ok(StreamChunk::Done { finish_reason: None });
                                }
                            }
                        }
                    }
                }
            }
            yield Ok(StreamChunk::Done { finish_reason: None });
        };
        Box::pin(stream)
    }

    async fn test_connection(&self) -> Result<()> {
        let client = http_client(10);
        let resp = client
            .post(format!("{}/v1/messages", self.base_url.trim_end_matches('/')))
            .headers(self.headers())
            .json(&json!({"model":"claude-haiku-4-5","max_tokens":1,"messages":[{"role":"user","content":"hi"}]}))
            .send()
            .await?;
        if resp.status().is_success() {
            Ok(())
        } else if resp.status().as_u16() == 400 {
            // 400 may mean bad request shape; still reachable+authed?
            let text = resp.text().await.unwrap_or_default();
            if text.contains("authentication") || text.contains("api_key") {
                Err(AppError::Auth("invalid API key".into()))
            } else {
                Ok(())
            }
        } else {
            Err(AppError::Provider(format!("HTTP {}", resp.status())))
        }
    }
}

// ---------------------------------------------------------------------------
// Google Gemini generateContent API
// ---------------------------------------------------------------------------

pub struct GeminiClient {
    provider_id: String,
    base_url: String,
    api_key: String,
}

impl GeminiClient {
    pub fn new(
        provider_id: impl Into<String>,
        base_url: impl Into<String>,
        api_key: String,
    ) -> Self {
        Self {
            provider_id: provider_id.into(),
            base_url: base_url.into(),
            api_key,
        }
    }

    fn to_gemini_contents(messages: &[ChatMessage]) -> (Option<String>, Vec<Value>) {
        let mut system = None;
        let mut contents = Vec::new();
        for m in messages {
            match m.role {
                Role::System => {
                    system = Some(m.text());
                }
                Role::User | Role::Assistant => {
                    let role = if m.role == Role::User {
                        "user"
                    } else {
                        "model"
                    };
                    let parts: Vec<Value> = match &m.content {
                        MessageContent::Text(t) => vec![json!({"text": t})],
                        MessageContent::Parts(parts) => parts
                            .iter()
                            .map(|p| match p {
                                ContentPart::Text { text } => json!({"text": text}),
                                ContentPart::Image { data, mime } => json!({
                                    "inline_data": {"mime_type": mime, "data": data}
                                }),
                            })
                            .collect(),
                    };
                    contents.push(json!({"role": role, "parts": parts}));
                }
            }
        }
        (system, contents)
    }
}

#[async_trait]
impl ProviderClient for GeminiClient {
    fn provider_id(&self) -> &str {
        &self.provider_id
    }
    fn kind(&self) -> ProviderKind {
        ProviderKind::Gemini
    }

    async fn list_models(&self) -> Result<Vec<ModelInfo>> {
        let client = http_client(15);
        let url = format!(
            "{}/models?key={}",
            self.base_url.trim_end_matches('/'),
            self.api_key
        );
        let resp = client.get(&url).send().await?;
        if !resp.status().is_success() {
            return Err(AppError::Provider(format!("HTTP {}", resp.status())));
        }
        let body: Value = resp.json().await?;
        Ok(body
            .get("models")
            .and_then(|m| m.as_array())
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter_map(|m| {
                let name = m.get("name")?.as_str()?;
                let id = name.strip_prefix("models/").unwrap_or(name).to_string();
                Some(ModelInfo {
                    id: id.clone(),
                    display_name: m
                        .get("displayName")
                        .and_then(|d| d.as_str())
                        .map(String::from),
                    provider_id: self.provider_id.clone(),
                    capabilities: infer_capabilities(&id, self.provider_id()),
                })
            })
            .collect())
    }

    fn chat_stream(&self, req: ChatRequest) -> ChunkStream {
        let client = http_client(120);
        let url = format!(
            "{}/models/{}:streamGenerateContent?alt=sse&key={}",
            self.base_url.trim_end_matches('/'),
            req.model,
            self.api_key
        );
        let (system, contents) = Self::to_gemini_contents(&req.messages);
        let provider_id = self.provider_id.clone();

        let mut generation_config = json!({});
        if let Some(mt) = req.max_tokens {
            generation_config["maxOutputTokens"] = json!(mt);
        }
        if let Some(t) = req.temperature {
            generation_config["temperature"] = json!(t);
        }
        let mut body = json!({
            "contents": contents,
            "generationConfig": generation_config,
        });
        if let Some(sys) = system {
            body["systemInstruction"] = json!({"parts":[{"text":sys}]});
        }

        let stream = async_stream::stream! {
            let resp = match client.post(&url).json(&body).send().await {
                Ok(r) => r,
                Err(e) => { yield Err(AppError::from(e)); return; }
            };
            if !resp.status().is_success() {
                let status = resp.status();
                let text = resp.text().await.unwrap_or_default();
                warn!(provider = %provider_id, %status, "gemini HTTP error");
                yield Err(AppError::Provider(format!("HTTP {status}: {}", truncate(&text, 300))));
                return;
            }
            let mut sse = resp.bytes_stream();
            let mut buf = String::new();
            while let Some(chunk) = sse.next().await {
                let bytes = match chunk { Ok(b) => b, Err(e) => { yield Err(AppError::from(e)); return; } };
                buf.push_str(&String::from_utf8_lossy(&bytes));
                while let Some(pos) = buf.find("\n\n") {
                    let event = buf[..pos].to_string();
                    buf = buf[pos + 2..].to_string();
                    for line in event.lines() {
                        if let Some(data) = line.trim().strip_prefix("data:") {
                            if let Ok(v) = serde_json::from_str::<Value>(data.trim()) {
                                if let Some(parts) = v.pointer("/candidates/0/content/parts").and_then(|p| p.as_array()) {
                                    for p in parts {
                                        if let Some(t) = p.get("text").and_then(|x| x.as_str()) {
                                            if !t.is_empty() { yield Ok(StreamChunk::Text(t.to_string())); }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            yield Ok(StreamChunk::Done { finish_reason: None });
        };
        Box::pin(stream)
    }

    async fn test_connection(&self) -> Result<()> {
        let client = http_client(10);
        let resp = client
            .get(format!(
                "{}/models?key={}",
                self.base_url.trim_end_matches('/'),
                self.api_key
            ))
            .send()
            .await?;
        if resp.status().is_success() {
            Ok(())
        } else {
            Err(AppError::Provider(format!("HTTP {}", resp.status())))
        }
    }
}

// ---------------------------------------------------------------------------
// Ollama (local)
// ---------------------------------------------------------------------------

pub struct OllamaClient {
    provider_id: String,
    base_url: String,
}

impl OllamaClient {
    pub fn new(provider_id: impl Into<String>, base_url: impl Into<String>) -> Self {
        Self {
            provider_id: provider_id.into(),
            base_url: base_url.into(),
        }
    }
}

#[async_trait]
impl ProviderClient for OllamaClient {
    fn provider_id(&self) -> &str {
        &self.provider_id
    }
    fn kind(&self) -> ProviderKind {
        ProviderKind::Ollama
    }

    async fn list_models(&self) -> Result<Vec<ModelInfo>> {
        let client = http_client(10);
        let resp = client
            .get(format!("{}/api/tags", self.base_url.trim_end_matches('/')))
            .send()
            .await?;
        if !resp.status().is_success() {
            return Err(AppError::Provider(format!("HTTP {}", resp.status())));
        }
        let body: Value = resp.json().await?;
        Ok(body
            .get("models")
            .and_then(|m| m.as_array())
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter_map(|m| {
                let id = m.get("name")?.as_str()?.to_string();
                // Ollama reports authoritative capabilities per model
                // (e.g. ["completion","vision","thinking","tools"]).
                let caps = m
                    .get("capabilities")
                    .and_then(|c| c.as_array())
                    .map(|arr| arr.iter().filter_map(|c| c.as_str()).collect::<Vec<_>>());
                let capabilities = match caps {
                    Some(list) if !list.is_empty() => {
                        let has = |needle: &str| list.iter().any(|c| c.contains(needle));
                        opendive_common::ModelCapabilities {
                            vision: has("vision"),
                            reasoning: has("thinking") || has("reasoning"),
                            tool_calling: has("tool") || has("function"),
                            audio_input: has("audio"),
                            audio_output: has("audio"),
                            realtime_audio: has("realtime"),
                            streaming: true,
                            structured_output: has("completion") || has("insert"),
                            context_window: None,
                        }
                    }
                    _ => infer_capabilities(&id, self.provider_id()),
                };
                Some(ModelInfo {
                    id: id.clone(),
                    display_name: None,
                    provider_id: self.provider_id.clone(),
                    capabilities,
                })
            })
            .collect())
    }

    fn chat_stream(&self, req: ChatRequest) -> ChunkStream {
        let client = http_client(300);
        let url = format!("{}/api/chat", self.base_url.trim_end_matches('/'));
        let provider_id = self.provider_id.clone();

        let messages: Vec<Value> = req
            .messages
            .iter()
            .map(|m| {
                let role = match m.role {
                    Role::System => "system",
                    Role::User => "user",
                    Role::Assistant => "assistant",
                };
                // Ollama /api/chat accepts `images: [base64,...]` per message.
                let mut images: Vec<String> = Vec::new();
                let mut text = String::new();
                match &m.content {
                    MessageContent::Text(t) => text = t.clone(),
                    MessageContent::Parts(parts) => {
                        for p in parts {
                            match p {
                                ContentPart::Text { text: t } => {
                                    if !text.is_empty() {
                                        text.push('\n');
                                    }
                                    text.push_str(t);
                                }
                                ContentPart::Image { data, .. } => images.push(data.clone()),
                            }
                        }
                    }
                }
                let mut msg = json!({"role": role, "content": text});
                if !images.is_empty() {
                    msg["images"] = json!(images);
                }
                msg
            })
            .collect();
        let mut options = json!({"temperature": req.temperature.unwrap_or(0.2)});
        if let Some(max) = req.max_tokens {
            options["num_predict"] = json!(max);
        }
        let mut body = json!({
            "model": req.model,
            "messages": messages,
            "stream": true,
            "options": options,
        });
        if req.json_mode {
            body["format"] = json!("json");
        }

        let stream = async_stream::stream! {
            let resp = match client.post(&url).json(&body).send().await {
                Ok(r) => r,
                Err(e) => { yield Err(AppError::from(e)); return; }
            };
            if !resp.status().is_success() {
                let status = resp.status();
                let text = resp.text().await.unwrap_or_default();
                warn!(provider = %provider_id, %status, "ollama HTTP error");
                yield Err(AppError::Provider(format!("HTTP {status}: {}", truncate(&text, 300))));
                return;
            }
            // Ollama streams NDJSON, one object per line.
            let mut stream = resp.bytes_stream();
            let mut buf = String::new();
            while let Some(chunk) = stream.next().await {
                let bytes = match chunk { Ok(b) => b, Err(e) => { yield Err(AppError::from(e)); return; } };
                buf.push_str(&String::from_utf8_lossy(&bytes));
                while let Some(pos) = buf.find('\n') {
                    let line = buf[..pos].trim().to_string();
                    buf = buf[pos + 1..].to_string();
                    if line.is_empty() { continue; }
                    if let Ok(v) = serde_json::from_str::<Value>(&line) {
                        if let Some(content) = v.pointer("/message/content").and_then(|c| c.as_str()) {
                            if !content.is_empty() { yield Ok(StreamChunk::Text(content.to_string())); }
                        }
                        if v.get("done").and_then(|d| d.as_bool()) == Some(true) {
                            yield Ok(StreamChunk::Done { finish_reason: None });
                        }
                    }
                }
            }
            yield Ok(StreamChunk::Done { finish_reason: None });
        };
        Box::pin(stream)
    }

    async fn test_connection(&self) -> Result<()> {
        let client = http_client(10);
        let resp = client
            .get(format!(
                "{}/api/version",
                self.base_url.trim_end_matches('/')
            ))
            .send()
            .await?;
        if resp.status().is_success() {
            Ok(())
        } else {
            Err(AppError::Provider(format!("HTTP {}", resp.status())))
        }
    }
}
