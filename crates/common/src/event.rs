//! Events flowing from background services to the UI.

use serde::{Deserialize, Serialize};

/// What the agent is currently doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentStatus {
    Idle,
    Running,
    WaitingApproval,
    UserInControl,
    ResumePending,
    Paused,
    Error,
}

impl AgentStatus {
    pub fn label(self) -> &'static str {
        match self {
            AgentStatus::Idle => "Idle",
            AgentStatus::Running => "Working",
            AgentStatus::WaitingApproval => "Waiting for approval",
            AgentStatus::UserInControl => "You have control",
            AgentStatus::ResumePending => "Resume pending",
            AgentStatus::Paused => "Paused",
            AgentStatus::Error => "Error",
        }
    }
}

/// A chat message in the conversation view.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChatMessage {
    pub id: String,
    pub role: MessageRole,
    pub content: String,
    /// Optional action trace attached to an assistant turn.
    pub actions: Vec<String>,
    pub timestamp: String,
    /// Set when this message must not be persisted (e.g. contains secrets).
    #[serde(default)]
    pub ephemeral: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MessageRole {
    User,
    Assistant,
    System,
    Action,
}

impl MessageRole {
    pub fn label(self) -> &'static str {
        match self {
            MessageRole::User => "You",
            MessageRole::Assistant => "OpenDive",
            MessageRole::System => "System",
            MessageRole::Action => "Action",
        }
    }
}

/// Guidance overlay primitive rendered on top of the desktop.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum OverlayShape {
    Circle { x: f64, y: f64, r: f64 },
    Arrow { x1: f64, y1: f64, x2: f64, y2: f64 },
    Highlight { x: f64, y: f64, w: f64, h: f64 },
    BoundingBox { x: f64, y: f64, w: f64, h: f64 },
    Label { x: f64, y: f64, text: String },
    Text { x: f64, y: f64, text: String },
    Pointer { x: f64, y: f64 },
}

/// One recorded action in task history.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub id: i64,
    pub task_id: String,
    pub seq: u32,
    pub action_label: String,
    pub result: String,
    pub timestamp: String,
    /// Whether the action required approval and how it was resolved.
    pub approval: Option<String>,
}

/// Summary of a past task for the history view.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TaskSummary {
    pub id: String,
    pub title: String,
    pub status: String,
    pub created_at: String,
    pub finished_at: Option<String>,
    pub action_count: u32,
}
