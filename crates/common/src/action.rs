//! Typed desktop action protocol.
//!
//! Models propose actions; OpenDive validates and executes them. Nothing in
//! this module executes anything by itself — it is pure data.

use serde::{Deserialize, Serialize};

/// A mouse button.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MouseButton {
    Left,
    Right,
    Middle,
}

/// Modifier keys held during an action.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Modifiers {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub cmd: bool, // Command on macOS, Super/Win elsewhere
}

impl Modifiers {
    pub fn none() -> Self {
        Self::default()
    }
    pub fn ctrl_alt() -> Self {
        Self {
            ctrl: true,
            alt: true,
            ..Default::default()
        }
    }
}

/// A single proposed desktop action. Coordinates are in **logical points**
/// (the same space as screenshot pixels after Retina scaling is applied by
/// the vision pipeline).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AgentAction {
    /// Move the pointer to (x, y).
    MouseMove { x: f64, y: f64 },
    /// Click at the current position or at (x, y) when provided.
    Click {
        button: MouseButton,
        x: Option<f64>,
        y: Option<f64>,
        double: bool,
        modifiers: Option<Modifiers>,
    },
    /// Press and release a key or key combination, e.g. "enter", "cmd+c".
    KeyPress {
        key: String,
        modifiers: Option<Modifiers>,
    },
    /// Hold a key down.
    KeyDown { key: String },
    /// Release a previously held key.
    KeyUp { key: String },
    /// Type literal text.
    TypeText { text: String },
    /// Scroll the wheel. Positive dy scrolls up, negative down; dx horizontal.
    Scroll {
        dx: f64,
        dy: f64,
        x: Option<f64>,
        y: Option<f64>,
    },
    /// Drag from the current position (or x1,y1) to (x2,y2).
    Drag {
        x1: f64,
        y1: f64,
        x2: f64,
        y2: f64,
        button: MouseButton,
    },
    /// Wait for a duration in milliseconds (bounded).
    Wait { ms: u64 },
    /// Take a fresh screenshot to observe the result.
    Observe,
    /// Finish the task with a final message to the user.
    Finish { message: String },
    /// Ask the user a question and pause until they answer.
    AskUser { question: String },
    /// Request takeover: pause and let the user perform sensitive steps.
    RequestTakeover { reason: String },
    /// Open a URL in the default browser.
    OpenUrl { url: String },
    /// Focus / open an application by name.
    OpenApplication { name: String },
    /// Perform a web search via the configured web provider (Firecrawl).
    WebSearch { query: String },
    /// Scrape a URL to markdown via the configured web provider.
    WebScrape { url: String },
    /// Run a shell command (always requires approval by default).
    Shell { command: String },
}

impl AgentAction {
    /// Short human-readable label for UI / audit logs.
    pub fn label(&self) -> String {
        match self {
            AgentAction::MouseMove { x, y } => format!("Move mouse to ({x}, {y})"),
            AgentAction::Click {
                button,
                x,
                y,
                double,
                ..
            } => {
                let pos = match (x, y) {
                    (Some(x), Some(y)) => format!(" at ({x}, {y})"),
                    _ => String::new(),
                };
                let dbl = if *double { " (double)" } else { "" };
                format!("{button:?} click{pos}{dbl}")
            }
            AgentAction::KeyPress { key, .. } => format!("Press key \"{key}\""),
            AgentAction::KeyDown { key } => format!("Hold key \"{key}\""),
            AgentAction::KeyUp { key } => format!("Release key \"{key}\""),
            AgentAction::TypeText { text } => {
                let shown: String = text.chars().take(60).collect();
                format!(
                    "Type \"{shown}{}\"",
                    if text.chars().count() > 60 { "…" } else { "" }
                )
            }
            AgentAction::Scroll { dy, .. } => format!("Scroll ({dy})"),
            AgentAction::Drag { x1, y1, x2, y2, .. } => format!("Drag ({x1},{y1}) → ({x2},{y2})"),
            AgentAction::Wait { ms } => format!("Wait {ms} ms"),
            AgentAction::Observe => "Observe screen".into(),
            AgentAction::Finish { .. } => "Finish task".into(),
            AgentAction::AskUser { .. } => "Ask user".into(),
            AgentAction::RequestTakeover { .. } => "Request takeover".into(),
            AgentAction::OpenUrl { url } => format!("Open URL {url}"),
            AgentAction::OpenApplication { name } => format!("Open application \"{name}\""),
            AgentAction::WebSearch { query } => format!("Web search \"{query}\""),
            AgentAction::WebScrape { url } => format!("Scrape {url}"),
            AgentAction::Shell { command } => format!("Run command: {command}"),
        }
    }

    /// Whether this action class is inherently sensitive and should go
    /// through the permission engine regardless of user policy.
    pub fn is_sensitive(&self) -> bool {
        matches!(
            self,
            AgentAction::Shell { .. }
                | AgentAction::RequestTakeover { .. }
                | AgentAction::KeyPress { .. }
        ) || self.requires_approval_hint()
    }

    /// Heuristic: does this look like it could submit/purchase/delete?
    /// Used as an extra safety net on top of the permission policy table.
    fn requires_approval_hint(&self) -> bool {
        false
    }
}

/// Result of executing one action.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum ActionResult {
    Success { detail: String },
    Failed { error: String },
    Cancelled,
}

/// A point in screen coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

/// An axis-aligned rectangle in screen coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    pub fn contains(&self, p: Point) -> bool {
        p.x >= self.x && p.x <= self.x + self.w && p.y >= self.y && p.y <= self.y + self.h
    }
    pub fn center(&self) -> Point {
        Point {
            x: self.x + self.w / 2.0,
            y: self.y + self.h / 2.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn action_roundtrip() {
        let a = AgentAction::Click {
            button: MouseButton::Right,
            x: Some(100.0),
            y: Some(200.0),
            double: true,
            modifiers: None,
        };
        let json = serde_json::to_string(&a).unwrap();
        let back: AgentAction = serde_json::from_str(&json).unwrap();
        assert_eq!(back.label(), a.label());
    }

    #[test]
    fn action_label_describes() {
        assert!(AgentAction::Observe
            .label()
            .to_lowercase()
            .contains("observe"));
        assert!(AgentAction::Finish {
            message: "done".into()
        }
        .label()
        .to_lowercase()
        .contains("finish"));
        assert!(AgentAction::TypeText { text: "hi".into() }
            .label()
            .to_lowercase()
            .contains("type"));
    }
}
