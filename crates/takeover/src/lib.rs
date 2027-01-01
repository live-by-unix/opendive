//! Takeover Mode: explicit state machine per spec §13.
//!
//! ```text
//! IDLE → RUNNING → TAKEOVER_REQUESTED → USER_IN_CONTROL → USER_FINISHED
//!      → RESUME_PENDING → RUNNING → COMPLETED
//! ```
//!
//! Cancellation, rejection, timeout and error transitions are all explicit.
//! The agent must never act while `UserInControl` — enforcement lives in the
//! agent runtime which checks `TakeoverMachine::allows_agent_action()`.

use std::time::{Duration, Instant};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

/// High-level takeover lifecycle states.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TakeoverState {
    Idle,
    Running,
    /// Agent asked for takeover; waiting for the user to accept the handoff.
    TakeoverRequested,
    /// User has control; agent must not capture or act.
    UserInControl,
    /// User signalled they are done; agent is validating the result.
    UserFinished,
    /// Takeover complete; waiting for explicit resume.
    ResumePending,
    /// Agent resumed execution.
    RunningAgain,
    Completed,
    /// Terminal error state.
    Failed,
}

impl TakeoverState {
    pub fn allows_agent_action(self) -> bool {
        matches!(self, TakeoverState::Running | TakeoverState::RunningAgain)
    }
    pub fn is_terminal(self) -> bool {
        matches!(
            self,
            TakeoverState::Completed | TakeoverState::Failed | TakeoverState::Idle
        )
    }
    pub fn label(self) -> &'static str {
        match self {
            TakeoverState::Idle => "idle",
            TakeoverState::Running => "running",
            TakeoverState::TakeoverRequested => "takeover requested",
            TakeoverState::UserInControl => "user in control",
            TakeoverState::UserFinished => "user finished",
            TakeoverState::ResumePending => "resume pending",
            TakeoverState::RunningAgain => "running",
            TakeoverState::Completed => "completed",
            TakeoverState::Failed => "failed",
        }
    }
}

/// Why takeover was requested.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TakeoverReason {
    /// Sensitive action needs human hands (login, MFA, CAPTCHA).
    SensitiveAction { detail: String },
    /// Model explicitly requested help.
    ModelRequested { detail: String },
    /// OS permission prompt appeared.
    OsPermissionPrompt,
    /// User manually invoked takeover.
    Manual,
}

/// A pending approval request (sensitive action confirmation).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApprovalRequest {
    pub id: String,
    pub action_label: String,
    pub reason: String,
    pub expected_consequence: String,
    pub requested_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TakeoverError {
    #[error("invalid transition: {from:?} → {event}")]
    InvalidTransition { from: TakeoverState, event: String },
    #[error("takeover timeout after {0:?}")]
    Timeout(Duration),
}

/// Events that drive the state machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TakeoverEvent {
    StartTask,
    RequestTakeover(TakeoverReason),
    /// User accepted the handoff.
    UserAccepted,
    /// User pressed "I'm done".
    UserFinished,
    /// User pressed explicit Resume.
    Resume,
    /// User rejected/cancelled the takeover.
    Cancel,
    /// Underlying task finished.
    TaskCompleted,
    /// Underlying task errored.
    TaskFailed,
}

struct Inner {
    state: TakeoverState,
    reason: Option<TakeoverReason>,
    since: Instant,
    /// Sanitized completion note the agent receives on resume (never secrets).
    resume_note: Option<String>,
}

impl Default for Inner {
    fn default() -> Self {
        Self {
            state: TakeoverState::Idle,
            reason: None,
            since: Instant::now(),
            resume_note: None,
        }
    }
}

/// Thread-safe takeover state machine.
#[derive(Default)]
pub struct TakeoverMachine {
    inner: Mutex<Inner>,
    /// Max time the user may stay in control before we surface a warning.
    pub user_control_timeout: Duration,
}

impl TakeoverMachine {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(Inner {
                state: TakeoverState::Idle,
                reason: None,
                since: Instant::now(),
                resume_note: None,
            }),
            user_control_timeout: Duration::from_secs(15 * 60),
        }
    }

    pub fn state(&self) -> TakeoverState {
        self.inner.lock().state
    }

    pub fn reason(&self) -> Option<TakeoverReason> {
        self.inner.lock().reason.clone()
    }

    /// Whether the agent is permitted to capture/act right now.
    pub fn allows_agent_action(&self) -> bool {
        self.state().allows_agent_action()
    }

    /// Time spent in the current state.
    pub fn time_in_state(&self) -> Duration {
        self.inner.lock().since.elapsed()
    }

    /// Whether the user has exceeded the control timeout.
    pub fn control_timed_out(&self) -> bool {
        matches!(self.state(), TakeoverState::UserInControl)
            && self.time_in_state() > self.user_control_timeout
    }

    /// Transition the machine. Returns the new state.
    pub fn transition(&self, event: TakeoverEvent) -> Result<TakeoverState, TakeoverError> {
        let mut inner = self.inner.lock();
        let from = inner.state;
        let next = match (from, &event) {
            (TakeoverState::Idle, TakeoverEvent::StartTask) => TakeoverState::Running,
            (TakeoverState::Running, TakeoverEvent::RequestTakeover(r)) => {
                inner.reason = Some(r.clone());
                TakeoverState::TakeoverRequested
            }
            (TakeoverState::TakeoverRequested, TakeoverEvent::UserAccepted) => {
                TakeoverState::UserInControl
            }
            // Model-initiated takeover may skip the accept prompt when the
            // user configured auto-accept? No — keep explicit. But a manual
            // takeover request goes straight to user control.
            (TakeoverState::TakeoverRequested, TakeoverEvent::Cancel) => TakeoverState::Running,
            (TakeoverState::UserInControl, TakeoverEvent::UserFinished) => {
                TakeoverState::UserFinished
            }
            (TakeoverState::UserFinished, TakeoverEvent::Resume) => TakeoverState::ResumePending,
            (TakeoverState::ResumePending, TakeoverEvent::StartTask)
            | (TakeoverState::ResumePending, TakeoverEvent::UserAccepted) => {
                TakeoverState::RunningAgain
            }
            (TakeoverState::RunningAgain, TakeoverEvent::RequestTakeover(r)) => {
                inner.reason = Some(r.clone());
                TakeoverState::TakeoverRequested
            }
            (
                TakeoverState::Running | TakeoverState::RunningAgain,
                TakeoverEvent::TaskCompleted,
            ) => TakeoverState::Completed,
            (TakeoverState::Running | TakeoverState::RunningAgain, TakeoverEvent::Cancel) => {
                TakeoverState::Idle
            }
            (TakeoverState::Running | TakeoverState::RunningAgain, TakeoverEvent::TaskFailed) => {
                TakeoverState::Failed
            }
            (TakeoverState::UserInControl, TakeoverEvent::Cancel) => TakeoverState::Running,
            (TakeoverState::UserFinished, TakeoverEvent::Cancel) => TakeoverState::Running,
            (TakeoverState::ResumePending, TakeoverEvent::Cancel) => TakeoverState::Running,
            (TakeoverState::TakeoverRequested, TakeoverEvent::TaskFailed) => TakeoverState::Failed,
            _ => {
                return Err(TakeoverError::InvalidTransition {
                    from,
                    event: format!("{event:?}"),
                })
            }
        };
        inner.state = next;
        inner.since = Instant::now();
        if next == TakeoverState::RunningAgain {
            inner.resume_note = None;
        }
        Ok(next)
    }

    /// Convenience: begin a task.
    pub fn start(&self) -> Result<TakeoverState, TakeoverError> {
        self.transition(TakeoverEvent::StartTask)
    }

    /// Convenience: request takeover with a reason.
    pub fn request_takeover(&self, reason: TakeoverReason) -> Result<TakeoverState, TakeoverError> {
        match self.state() {
            TakeoverState::Running | TakeoverState::RunningAgain => {
                self.transition(TakeoverEvent::RequestTakeover(reason))
            }
            // If a task hasn't formally started, allow direct request.
            TakeoverState::Idle => {
                self.start()?;
                self.transition(TakeoverEvent::RequestTakeover(reason))
            }
            s => Err(TakeoverError::InvalidTransition {
                from: s,
                event: "request_takeover".into(),
            }),
        }
    }

    /// Store a sanitized note describing what the user did, to be included in
    /// the agent's resume context. Callers MUST NOT include secrets here.
    pub fn set_resume_note(&self, note: impl Into<String>) {
        self.inner.lock().resume_note = Some(note.into());
    }

    pub fn take_resume_note(&self) -> Option<String> {
        self.inner.lock().resume_note.take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_takeover_cycle() {
        let m = TakeoverMachine::new();
        assert_eq!(m.state(), TakeoverState::Idle);
        assert!(m.transition(TakeoverEvent::StartTask).is_ok());
        assert_eq!(m.state(), TakeoverState::Running);
        assert!(!m.allows_agent_action() == false); // running allows action
        assert!(m.allows_agent_action());

        m.request_takeover(TakeoverReason::SensitiveAction {
            detail: "login".into(),
        })
        .unwrap();
        assert_eq!(m.state(), TakeoverState::TakeoverRequested);
        assert!(!m.allows_agent_action());

        m.transition(TakeoverEvent::UserAccepted).unwrap();
        assert_eq!(m.state(), TakeoverState::UserInControl);

        m.transition(TakeoverEvent::UserFinished).unwrap();
        m.transition(TakeoverEvent::Resume).unwrap();
        assert_eq!(m.state(), TakeoverState::ResumePending);

        m.transition(TakeoverEvent::StartTask).unwrap();
        assert_eq!(m.state(), TakeoverState::RunningAgain);
        assert!(m.allows_agent_action());

        m.transition(TakeoverEvent::TaskCompleted).unwrap();
        assert_eq!(m.state(), TakeoverState::Completed);
    }

    #[test]
    fn cancel_returns_to_running() {
        let m = TakeoverMachine::new();
        m.start().unwrap();
        m.request_takeover(TakeoverReason::Manual).unwrap();
        m.transition(TakeoverEvent::UserAccepted).unwrap();
        m.transition(TakeoverEvent::Cancel).unwrap();
        assert_eq!(m.state(), TakeoverState::Running);
    }

    #[test]
    fn invalid_transition_errors() {
        let m = TakeoverMachine::new();
        let err = m.transition(TakeoverEvent::UserFinished).unwrap_err();
        assert!(matches!(err, TakeoverError::InvalidTransition { .. }));
    }
}
