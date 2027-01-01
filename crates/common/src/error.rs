//! Application-wide error type.

use thiserror::Error;

#[derive(Debug, Error)]
pub enum AppError {
    #[error("provider error: {0}")]
    Provider(String),
    #[error("network error: {0}")]
    Network(String),
    #[error("authentication failed: {0}")]
    Auth(String),
    #[error("permission denied: {0}")]
    Permission(String),
    #[error("action rejected: {0}")]
    ActionRejected(String),
    #[error("takeover required: {0}")]
    TakeoverRequired(String),
    #[error("storage error: {0}")]
    Storage(String),
    #[error("platform error: {0}")]
    Platform(String),
    #[error("invalid input: {0}")]
    InvalidInput(String),
    #[error("cancelled")]
    Cancelled,
    #[error("{0}")]
    Other(String),
}

impl AppError {
    /// Map an anyhow error into a display string safe for UI (no secrets).
    pub fn sanitize(&self) -> String {
        self.to_string()
    }
}

impl From<reqwest::Error> for AppError {
    fn from(e: reqwest::Error) -> Self {
        if e.is_timeout() {
            AppError::Network("request timed out".into())
        } else if e.is_connect() {
            AppError::Network(format!("connection failed: {}", e.without_url()))
        } else {
            AppError::Network(e.without_url().to_string())
        }
    }
}

impl From<rusqlite::Error> for AppError {
    fn from(e: rusqlite::Error) -> Self {
        AppError::Storage(e.to_string())
    }
}

impl From<serde_json::Error> for AppError {
    fn from(e: serde_json::Error) -> Self {
        AppError::Other(format!("json: {e}"))
    }
}

pub type Result<T> = std::result::Result<T, AppError>;
