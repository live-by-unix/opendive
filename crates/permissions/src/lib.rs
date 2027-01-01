//! Permission engine: decides whether a proposed action may run, needs
//! approval, or requires interactive takeover.

use std::collections::HashMap;

use opendive_common::AgentAction;
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};

/// How an action should be handled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PermissionDecision {
    /// Execute immediately.
    Allow,
    /// Show an approval prompt; execute only if the user approves.
    RequireApproval,
    /// Pause the agent and hand control to the user.
    RequireTakeover,
    /// Never allow.
    Deny,
}

/// Default policy table per spec §14.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PermissionPolicy {
    /// Read visible desktop (observe/screenshot).
    pub observe: PermissionDecision,
    /// Navigate websites (open URL, web search/scrape).
    pub web: PermissionDecision,
    /// Ordinary clicks / mouse movement.
    pub mouse: PermissionDecision,
    /// Ordinary typing.
    pub typing: PermissionDecision,
    /// Enter credentials / passwords / MFA.
    pub credentials: PermissionDecision,
    /// Send messages (email/chat submits).
    pub send_messages: PermissionDecision,
    /// Make purchases.
    pub purchases: PermissionDecision,
    /// Delete files.
    pub delete_files: PermissionDecision,
    /// Install software.
    pub install_software: PermissionDecision,
    /// Dangerous shell commands.
    pub shell: PermissionDecision,
    /// Any custom override: action label substring → decision.
    pub overrides: HashMap<String, PermissionDecision>,
}

impl Default for PermissionPolicy {
    fn default() -> Self {
        Self {
            observe: PermissionDecision::Allow,
            web: PermissionDecision::Allow,
            mouse: PermissionDecision::Allow,
            typing: PermissionDecision::Allow,
            credentials: PermissionDecision::RequireTakeover,
            send_messages: PermissionDecision::RequireApproval,
            purchases: PermissionDecision::RequireApproval,
            delete_files: PermissionDecision::RequireApproval,
            install_software: PermissionDecision::RequireApproval,
            shell: PermissionDecision::RequireApproval,
            overrides: HashMap::new(),
        }
    }
}

/// Context that helps classify an action.
#[derive(Debug, Clone, Default)]
pub struct ActionContext {
    /// The user's original instruction.
    pub instruction: String,
    /// Whether the focused window looks like a password/credential field.
    /// Set by the vision pipeline when it detects a secure input.
    pub secure_field_focused: bool,
    /// Whether the action text contains obvious credential patterns.
    pub contains_credentials: bool,
}

/// The engine. Thread-safe; policies can be updated at runtime.
pub struct PermissionEngine {
    policy: RwLock<PermissionPolicy>,
    /// Privacy pause disables observe + control entirely.
    privacy_paused: RwLock<bool>,
}

impl PermissionEngine {
    pub fn new(policy: PermissionPolicy) -> Self {
        Self {
            policy: RwLock::new(policy),
            privacy_paused: RwLock::new(false),
        }
    }

    pub fn with_defaults() -> Self {
        Self::new(PermissionPolicy::default())
    }

    pub fn set_policy(&self, policy: PermissionPolicy) {
        *self.policy.write() = policy;
    }

    pub fn policy(&self) -> PermissionPolicy {
        self.policy.read().clone()
    }

    pub fn set_privacy_paused(&self, paused: bool) {
        *self.privacy_paused.write() = paused;
    }

    pub fn privacy_paused(&self) -> bool {
        *self.privacy_paused.read()
    }

    /// Evaluate an action. Returns the decision and a human-readable reason.
    pub fn evaluate(
        &self,
        action: &AgentAction,
        ctx: &ActionContext,
    ) -> (PermissionDecision, String) {
        if *self.privacy_paused.read() {
            return (
                PermissionDecision::Deny,
                "Privacy pause is active — screen capture and control are disabled".into(),
            );
        }

        // User overrides take precedence, matched on the action label.
        let label = action.label().to_lowercase();
        {
            let policy = self.policy.read();
            for (needle, decision) in &policy.overrides {
                if label.contains(&needle.to_lowercase()) {
                    return (*decision, format!("matched user override \"{needle}\""));
                }
            }
        }

        let policy = self.policy.read().clone();

        match action {
            AgentAction::Observe => (policy.observe, "screen observation".into()),
            AgentAction::OpenUrl { .. }
            | AgentAction::WebSearch { .. }
            | AgentAction::WebScrape { .. } => (policy.web, "web access".into()),
            AgentAction::MouseMove { .. }
            | AgentAction::Click { .. }
            | AgentAction::Scroll { .. }
            | AgentAction::Drag { .. } => {
                if ctx.secure_field_focused {
                    (
                        PermissionDecision::RequireTakeover,
                        "pointer action while a secure/credential field is focused".into(),
                    )
                } else {
                    (policy.mouse, "pointer control".into())
                }
            }
            AgentAction::KeyPress { .. }
            | AgentAction::KeyDown { .. }
            | AgentAction::KeyUp { .. } => {
                // Key combos that look like credential submission (Return on a
                // login form) still fall under typing policy unless the model
                // explicitly requests takeover.
                (policy.typing, "keyboard input".into())
            }
            AgentAction::TypeText { text: _ } => {
                if ctx.secure_field_focused || ctx.contains_credentials {
                    (
                        PermissionDecision::RequireTakeover,
                        "typing while a credential field is focused — passwords must be entered by the user".into(),
                    )
                } else {
                    (policy.typing, "text input".into())
                }
            }
            AgentAction::Wait { .. } => (PermissionDecision::Allow, "wait".into()),
            AgentAction::Finish { .. } => (PermissionDecision::Allow, "finish".into()),
            AgentAction::AskUser { .. } => (PermissionDecision::Allow, "ask user".into()),
            AgentAction::RequestTakeover { .. } => (
                PermissionDecision::Allow,
                "explicit takeover request".into(),
            ),
            AgentAction::OpenApplication { .. } => (policy.web, "launch application".into()),
            AgentAction::Shell { command } => {
                let cmd = command.to_lowercase();
                let dangerous = [
                    "rm ",
                    "rm -",
                    "dd ",
                    "mkfs",
                    "shutdown",
                    "reboot",
                    ":(){",
                    "sudo ",
                    "chmod 777",
                    "> /dev/",
                    "curl ",
                    "wget ",
                    "nc ",
                    "chmod +x",
                ]
                .iter()
                .any(|d| cmd.contains(d));
                if dangerous {
                    (
                        PermissionDecision::RequireApproval,
                        format!("potentially dangerous command: {command}"),
                    )
                } else {
                    (policy.shell, format!("shell command: {command}"))
                }
            }
        }
    }

    /// Check whether typed text looks like it contains a credential.
    /// Used to set `contains_credentials` on the context.
    pub fn text_looks_sensitive(text: &str) -> bool {
        let lower = text.to_lowercase();
        let markers = ["password", "passwd", "api_key", "apikey", "secret", "token"];
        markers.iter().any(|m| lower.contains(m))
    }
}

/// Audit log entry for the permission engine.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditEntry {
    pub id: String,
    pub timestamp: String,
    pub action_label: String,
    pub decision: PermissionDecision,
    pub reason: String,
    pub resolution: Option<String>,
}

/// In-memory audit trail (also mirrored to SQLite by the history crate).
pub struct AuditLog {
    entries: RwLock<Vec<AuditEntry>>,
    max_entries: usize,
}

impl AuditLog {
    pub fn new(max_entries: usize) -> Self {
        Self {
            entries: RwLock::new(Vec::new()),
            max_entries,
        }
    }

    pub fn record(&self, entry: AuditEntry) {
        let mut entries = self.entries.write();
        entries.push(entry);
        if entries.len() > self.max_entries {
            let excess = entries.len() - self.max_entries;
            entries.drain(0..excess);
        }
    }

    pub fn entries(&self) -> Vec<AuditEntry> {
        self.entries.read().clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use opendive_common::MouseButton;

    fn ctx() -> ActionContext {
        ActionContext::default()
    }

    #[test]
    fn defaults_match_spec() {
        let p = PermissionPolicy::default();
        assert_eq!(p.observe, PermissionDecision::Allow);
        assert_eq!(p.credentials, PermissionDecision::RequireTakeover);
        assert_eq!(p.send_messages, PermissionDecision::RequireApproval);
        assert_eq!(p.delete_files, PermissionDecision::RequireApproval);
        assert_eq!(p.shell, PermissionDecision::RequireApproval);
    }

    #[test]
    fn observe_and_click_allowed() {
        let e = PermissionEngine::with_defaults();
        let (d, _) = e.evaluate(&AgentAction::Observe, &ctx());
        assert_eq!(d, PermissionDecision::Allow);
        let (d, _) = e.evaluate(
            &AgentAction::Click {
                button: MouseButton::Left,
                x: Some(10.0),
                y: Some(10.0),
                double: false,
                modifiers: None,
            },
            &ctx(),
        );
        assert_eq!(d, PermissionDecision::Allow);
    }

    #[test]
    fn typing_in_secure_field_requires_takeover() {
        let e = PermissionEngine::with_defaults();
        let mut c = ctx();
        c.secure_field_focused = true;
        let (d, reason) = e.evaluate(
            &AgentAction::TypeText {
                text: "hello".into(),
            },
            &c,
        );
        assert_eq!(d, PermissionDecision::RequireTakeover);
        assert!(reason.contains("credential"));
    }

    #[test]
    fn credential_markers_detected() {
        assert!(PermissionEngine::text_looks_sensitive(
            "my password is hunter2"
        ));
        assert!(PermissionEngine::text_looks_sensitive("api_key=abc"));
        assert!(!PermissionEngine::text_looks_sensitive(
            "open the settings page"
        ));
    }

    #[test]
    fn dangerous_shell_requires_approval() {
        let e = PermissionEngine::with_defaults();
        let (d, _) = e.evaluate(
            &AgentAction::Shell {
                command: "rm -rf /tmp/x".into(),
            },
            &ctx(),
        );
        assert_eq!(d, PermissionDecision::RequireApproval);
        let (d, _) = e.evaluate(
            &AgentAction::Shell {
                command: "ls -la".into(),
            },
            &ctx(),
        );
        assert_eq!(d, PermissionDecision::RequireApproval); // default shell policy is approval
    }

    #[test]
    fn privacy_pause_denies_everything() {
        let e = PermissionEngine::with_defaults();
        e.set_privacy_paused(true);
        let (d, _) = e.evaluate(&AgentAction::Observe, &ctx());
        assert_eq!(d, PermissionDecision::Deny);
        e.set_privacy_paused(false);
        let (d, _) = e.evaluate(&AgentAction::Observe, &ctx());
        assert_eq!(d, PermissionDecision::Allow);
    }

    #[test]
    fn override_wins() {
        let mut p = PermissionPolicy::default();
        p.overrides
            .insert("delete".into(), PermissionDecision::Deny);
        let e = PermissionEngine::new(p);
        let (d, reason) = e.evaluate(
            &AgentAction::Shell {
                command: "rm file".into(),
            },
            &ctx(),
        );
        // "rm file" label doesn't contain "delete" — check via a label that does.
        let _ = (d, reason);
        let act = AgentAction::OpenApplication {
            name: "delete-me-app".into(),
        };
        let (d, _) = e.evaluate(&act, &ctx());
        assert_eq!(d, PermissionDecision::Deny);
    }

    #[test]
    fn audit_log_bounded() {
        let log = AuditLog::new(3);
        for i in 0..5 {
            log.record(AuditEntry {
                id: i.to_string(),
                timestamp: "t".into(),
                action_label: format!("a{i}"),
                decision: PermissionDecision::Allow,
                reason: "r".into(),
                resolution: None,
            });
        }
        let entries = log.entries();
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].id, "2");
    }
}
