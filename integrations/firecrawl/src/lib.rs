//! Firecrawl integration: search, scrape, crawl, and extract.
//!
//! API reference: https://docs.firecrawl.dev/
//!
//! Supports the hosted API (https://api.firecrawl.dev) and self-hosted
//! endpoints via a custom base URL.

use opendive_common::{AppError, Result};
use serde::{Deserialize, Serialize};
use tracing::warn;

const DEFAULT_BASE: &str = "https://api.firecrawl.dev";

#[derive(Debug, Clone)]
pub struct FirecrawlClient {
    base_url: String,
    api_key: Option<String>,
    client: reqwest::Client,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchResult {
    pub url: String,
    pub title: String,
    pub description: String,
    pub markdown: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScrapeResult {
    pub url: String,
    pub title: Option<String>,
    pub markdown: String,
    pub metadata: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CrawlResult {
    pub id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CrawlStatus {
    pub status: String,
    pub data: Vec<ScrapeResult>,
    pub completed: usize,
    pub total: usize,
}

impl FirecrawlClient {
    pub fn new(api_key: Option<String>, base_url: Option<String>) -> Self {
        Self {
            base_url: base_url.unwrap_or_else(|| DEFAULT_BASE.to_string()),
            api_key,
            client: reqwest::Client::builder()
                .timeout(std::time::Duration::from_secs(60))
                .build()
                .unwrap_or_else(|_| reqwest::Client::new()),
        }
    }

    pub fn is_configured(&self) -> bool {
        self.api_key.is_some()
    }

    fn headers(&self) -> reqwest::header::HeaderMap {
        let mut h = reqwest::header::HeaderMap::new();
        h.insert(
            reqwest::header::CONTENT_TYPE,
            "application/json".parse().unwrap(),
        );
        if let Some(key) = &self.api_key {
            if let Ok(v) = reqwest::header::HeaderValue::from_str(&format!("Bearer {key}")) {
                h.insert(reqwest::header::AUTHORIZATION, v);
            }
        }
        h
    }

    /// POST helper with error normalization.
    async fn post(&self, path: &str, body: serde_json::Value) -> Result<serde_json::Value> {
        let url = format!("{}{}", self.base_url.trim_end_matches('/'), path);
        let resp = self
            .client
            .post(&url)
            .headers(self.headers())
            .json(&body)
            .send()
            .await
            .map_err(|e| {
                if e.is_timeout() {
                    AppError::Network("firecrawl request timed out".into())
                } else {
                    AppError::Network(format!("firecrawl: {}", e.without_url()))
                }
            })?;
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            warn!(%status, "firecrawl error: {}", &text[..text.len().min(300)]);
            if status.as_u16() == 401 || status.as_u16() == 403 {
                return Err(AppError::Auth(
                    "firecrawl: invalid or missing API key".into(),
                ));
            }
            if status.as_u16() == 429 {
                return Err(AppError::Provider("firecrawl: rate limit exceeded".into()));
            }
            return Err(AppError::Provider(format!(
                "firecrawl HTTP {status}: {}",
                &text[..text.len().min(200)]
            )));
        }
        serde_json::from_str(&text).map_err(|e| AppError::Other(format!("firecrawl json: {e}")))
    }

    /// Search the web. Returns results with optional markdown content.
    pub async fn search(&self, query: &str, limit: u32) -> Result<Vec<SearchResult>> {
        let body = serde_json::json!({
            "query": query,
            "limit": limit,
        });
        let resp = self.post("/v1/search", body).await?;
        let data = resp.get("data").cloned().unwrap_or(resp.clone());
        let items = data.as_array().cloned().unwrap_or_default();
        Ok(items
            .iter()
            .map(|item| SearchResult {
                url: item
                    .get("url")
                    .and_then(|u| u.as_str())
                    .unwrap_or("")
                    .to_string(),
                title: item
                    .get("title")
                    .and_then(|t| t.as_str())
                    .unwrap_or("")
                    .to_string(),
                description: item
                    .get("description")
                    .and_then(|d| d.as_str())
                    .unwrap_or("")
                    .to_string(),
                markdown: item
                    .get("markdown")
                    .and_then(|m| m.as_str())
                    .map(String::from),
            })
            .collect())
    }

    /// Scrape a single URL to markdown.
    pub async fn scrape(&self, url: &str) -> Result<ScrapeResult> {
        let body = serde_json::json!({
            "url": url,
            "formats": ["markdown"],
        });
        let resp = self.post("/v1/scrape", body).await?;
        let data = resp.get("data").cloned().unwrap_or(resp);
        Ok(ScrapeResult {
            url: data
                .get("metadata")
                .and_then(|m| m.get("sourceURL"))
                .and_then(|u| u.as_str())
                .unwrap_or(url)
                .to_string(),
            title: data
                .pointer("/metadata/title")
                .and_then(|t| t.as_str())
                .map(String::from),
            markdown: data
                .get("markdown")
                .and_then(|m| m.as_str())
                .unwrap_or("")
                .to_string(),
            metadata: data.get("metadata").cloned(),
        })
    }

    /// Start a crawl job.
    pub async fn crawl(&self, url: &str, limit: u32) -> Result<CrawlResult> {
        let body = serde_json::json!({
            "url": url,
            "limit": limit,
            "scrapeOptions": {"formats": ["markdown"]},
        });
        let resp = self.post("/v1/crawl", body).await?;
        Ok(CrawlResult {
            id: resp
                .get("id")
                .and_then(|i| i.as_str())
                .unwrap_or("")
                .to_string(),
        })
    }

    /// Poll crawl status.
    pub async fn crawl_status(&self, id: &str) -> Result<CrawlStatus> {
        let url = format!("{}/v1/crawl/{}", self.base_url.trim_end_matches('/'), id);
        let resp = self
            .client
            .get(&url)
            .headers(self.headers())
            .send()
            .await
            .map_err(AppError::from)?;
        let body: serde_json::Value = resp.json().await?;
        let data = body.get("data").cloned().unwrap_or(body.clone());
        let items = data.as_array().cloned().unwrap_or_default();
        Ok(CrawlStatus {
            status: body
                .get("status")
                .and_then(|s| s.as_str())
                .unwrap_or("unknown")
                .to_string(),
            data: items
                .iter()
                .map(|item| ScrapeResult {
                    url: item
                        .get("metadata")
                        .and_then(|m| m.get("sourceURL"))
                        .and_then(|u| u.as_str())
                        .unwrap_or("")
                        .to_string(),
                    title: item
                        .pointer("/metadata/title")
                        .and_then(|t| t.as_str())
                        .map(String::from),
                    markdown: item
                        .get("markdown")
                        .and_then(|m| m.as_str())
                        .unwrap_or("")
                        .to_string(),
                    metadata: item.get("metadata").cloned(),
                })
                .collect(),
            completed: body.get("completed").and_then(|c| c.as_u64()).unwrap_or(0) as usize,
            total: body.get("total").and_then(|t| t.as_u64()).unwrap_or(0) as usize,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_builds() {
        let c = FirecrawlClient::new(Some("key".into()), None);
        assert!(c.is_configured());
        assert!(c.base_url.contains("firecrawl"));
    }

    #[test]
    fn unconfigured_without_key() {
        let c = FirecrawlClient::new(None, None);
        assert!(!c.is_configured());
    }
}
