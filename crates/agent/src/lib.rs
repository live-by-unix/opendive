//! Agent execution engine.
//!
//! Loop: instruction → context → model proposes typed action → validate →
//! permission check → execute → observe → repeat until finish/cancel/limits.
//!
//! Models propose actions; OpenDive validates and executes them.

pub mod prompt;

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Instant;

use futures_util::StreamExt;
use opendive_common::{
    AgentAction, AgentLimits, AgentStatus, AppError, MessageRole, OverlayShape, Result,
};
use opendive_computer_control::ComputerController;
use opendive_firecrawl::FirecrawlClient;
use opendive_history::HistoryStore;
use opendive_memory::MemoryStore;
use opendive_overlay::{self, SharedOverlay};
use opendive_permissions::{ActionContext, PermissionDecision, PermissionEngine};
use opendive_providers::manager::ProviderManager;
use opendive_providers::messages::{ChatMessage, ChatRequest, MessageContent, Role, StreamChunk};
use opendive_takeover::{TakeoverEvent, TakeoverMachine, TakeoverReason, TakeoverState};
use opendive_vision::VisionPipeline;
use parking_lot::Mutex;
use tokio::sync::{broadcast, oneshot, Notify};
use tokio_util::sync::CancellationToken;
use tracing::warn;
use uuid::Uuid;

use crate::prompt::{parse_turn, system_prompt};

/// Events emitted by the runtime for the UI.
#[derive(Debug, Clone)]
pub enum AgentEvent {
    Status(AgentStatus),
    /// A chat message to display.
    Message {
        role: MessageRole,
        content: String,
        actions: Vec<String>,
    },
    /// An action was executed (for the activity feed).
    ActionExecuted {
        label: String,
        success: bool,
        detail: String,
    },
    /// Model is thinking / streaming partial text.
    Thinking(String),
    /// Approval needed: UI must respond via `respond_approval`.
    ApprovalRequested {
        id: String,
        label: String,
        reason: String,
        consequence: String,
    },
    /// Takeover requested: UI shows handoff prompt.
    TakeoverRequested {
        reason: String,
    },
    /// Takeover state changed.
    TakeoverState(TakeoverState),
    /// Overlay shapes to display.
    Overlay(Vec<OverlayShape>),
    /// Task lifecycle.
    TaskStarted {
        task_id: String,
    },
    TaskFinished {
        task_id: String,
        status: String,
    },
    /// Latest screenshot for the preview pane (base64 JPEG, downscaled).
    PreviewFrame {
        jpeg_b64: String,
        width: u32,
        height: u32,
    },
    /// Recoverable error (task continues or stops).
    Error(String),
    /// Task needs user input (ask_user action).
    AskUser {
        question: String,
    },
}

/// Pending approvals awaiting user response.
pub struct ApprovalBroker {
    pending: Mutex<std::collections::HashMap<String, oneshot::Sender<bool>>>,
}

impl Default for ApprovalBroker {
    fn default() -> Self {
        Self {
            pending: Mutex::new(std::collections::HashMap::new()),
        }
    }
}

impl ApprovalBroker {
    pub fn new() -> Self {
        Self::default()
    }

    /// Register a pending approval; returns receiver for the decision.
    pub fn request(&self, id: String) -> oneshot::Receiver<bool> {
        let (tx, rx) = oneshot::channel();
        self.pending.lock().insert(id, tx);
        rx
    }

    /// User responded.
    pub fn respond(&self, id: &str, approved: bool) {
        if let Some(tx) = self.pending.lock().remove(id) {
            let _ = tx.send(approved);
        }
    }

    /// Cancel all pending (on stop/error).
    pub fn cancel_all(&self) {
        for (_, tx) in self.pending.lock().drain() {
            let _ = tx.send(false);
        }
    }
}

/// Shared runtime state visible to UI.
pub struct AgentRuntime {
    pub providers: Arc<ProviderManager>,
    pub vision: Arc<VisionPipeline>,
    pub controller: Arc<ComputerController>,
    pub permissions: Arc<PermissionEngine>,
    pub takeover: Arc<TakeoverMachine>,
    pub history: HistoryStore,
    pub memory: MemoryStore,
    pub overlay_state: SharedOverlay,
    pub approvals: Arc<ApprovalBroker>,
    /// Broadcast channel for UI events.
    pub events: broadcast::Sender<AgentEvent>,
    cancel: Mutex<Option<CancellationToken>>,
    /// Notifier for takeover resume.
    takeover_notify: Arc<Notify>,
    /// Current task instruction (for permission context).
    current_instruction: Mutex<String>,
    firecrawl: Mutex<Option<Arc<FirecrawlClient>>>,
    limits: AgentLimits,
    /// Recent observation hashes for loop detection.
    obs_history: Mutex<VecDeque<u64>>,
    /// Tokio runtime handle — `start_task` may be called from non-tokio
    /// threads (e.g. the iced executor), where `tokio::spawn` would panic.
    tokio_handle: tokio::runtime::Handle,
}

impl AgentRuntime {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        providers: Arc<ProviderManager>,
        vision: Arc<VisionPipeline>,
        controller: Arc<ComputerController>,
        permissions: Arc<PermissionEngine>,
        takeover: Arc<TakeoverMachine>,
        history: HistoryStore,
        memory: MemoryStore,
        overlay_state: SharedOverlay,
        limits: AgentLimits,
    ) -> Result<Self> {
        let (events, _) = broadcast::channel(256);
        Ok(Self {
            providers,
            vision,
            controller,
            permissions,
            takeover,
            history,
            memory,
            overlay_state,
            approvals: Arc::new(ApprovalBroker::new()),
            events,
            cancel: Mutex::new(None),
            takeover_notify: Arc::new(Notify::new()),
            current_instruction: Mutex::new(String::new()),
            firecrawl: Mutex::new(None),
            limits,
            obs_history: Mutex::new(VecDeque::new()),
            tokio_handle: tokio::runtime::Handle::current(),
        })
    }

    pub fn subscribe(&self) -> broadcast::Receiver<AgentEvent> {
        self.events.subscribe()
    }

    /// Configure Firecrawl client.
    pub fn set_firecrawl(&self, api_key: Option<String>, base_url: Option<String>, enabled: bool) {
        *self.firecrawl.lock() = if enabled {
            Some(Arc::new(FirecrawlClient::new(api_key, base_url)))
        } else {
            None
        };
    }

    /// Resolve a model role ("provider_id:model_id") to (provider_id, model_id).
    fn resolve_role(&self, role: &str) -> Result<(String, String)> {
        let (pid, mid) = role.split_once(':').ok_or_else(|| {
            AppError::InvalidInput(format!("role must be 'provider:model', got '{role}'"))
        })?;
        Ok((pid.to_string(), mid.to_string()))
    }

    /// Start a task. Returns immediately; events flow through the channel.
    pub fn start_task(
        self: &Arc<Self>,
        instruction: String,
        agent_role: String,
        vision_role: Option<String>,
    ) {
        let token = CancellationToken::new();
        *self.cancel.lock() = Some(token.clone());
        *self.current_instruction.lock() = instruction.clone();
        self.obs_history.lock().clear();

        let this = Arc::clone(self);
        let events = self.events.clone();
        let takeover = self.takeover.clone();
        let notify = self.takeover_notify.clone();

        self.tokio_handle.spawn(async move {
            let _ = takeover.start();
            let _ = events.send(AgentEvent::Status(AgentStatus::Running));
            let result = this
                .run_loop(instruction, agent_role, vision_role, token, notify)
                .await;
            let status = match &result {
                Ok(_) => "completed",
                Err(AppError::Cancelled) => "cancelled",
                Err(_) => "failed",
            };
            let _ = events.send(AgentEvent::Status(AgentStatus::Idle));
            let _ = events.send(AgentEvent::TaskFinished {
                task_id: String::new(),
                status: status.into(),
            });
            let _ = takeover.transition(TakeoverEvent::TaskCompleted);
        });
    }

    /// Stop the current task.
    pub fn stop(&self) {
        if let Some(token) = self.cancel.lock().take() {
            token.cancel();
        }
        self.approvals.cancel_all();
        self.controller.release_all();
        opendive_overlay::clear(&self.overlay_state);
        let _ = self.takeover.transition(TakeoverEvent::Cancel);
        let _ = self.events.send(AgentEvent::Status(AgentStatus::Idle));
    }

    /// Respond to an approval request.
    pub fn respond_approval(&self, id: &str, approved: bool) {
        self.approvals.respond(id, approved);
    }

    /// Respond to a takeover request: user accepted → UserInControl.
    pub fn takeover_accept(&self) {
        let _ = self.takeover.transition(TakeoverEvent::UserAccepted);
        self.takeover_notify.notify_waiters();
    }

    /// User finished their part → wait for explicit resume.
    pub fn takeover_user_finished(&self, note: Option<String>) {
        if let Some(n) = note {
            self.takeover.set_resume_note(n);
        }
        let _ = self.takeover.transition(TakeoverEvent::UserFinished);
    }

    /// Explicit resume → RunningAgain, notify the loop.
    pub fn takeover_resume(&self) {
        let _ = self.takeover.transition(TakeoverEvent::Resume);
        let _ = self.takeover.transition(TakeoverEvent::StartTask);
        self.takeover_notify.notify_waiters();
    }

    /// Cancel takeover.
    pub fn takeover_cancel(&self) {
        let _ = self.takeover.transition(TakeoverEvent::Cancel);
        self.takeover_notify.notify_waiters();
    }

    /// The main agent loop.
    async fn run_loop(
        self: &Arc<Self>,
        instruction: String,
        agent_role: String,
        vision_role: Option<String>,
        cancel: CancellationToken,
        takeover_notify: Arc<Notify>,
    ) -> Result<()> {
        let (agent_pid, agent_mid) = self.resolve_role(&agent_role)?;
        let agent_caps = self
            .providers
            .registry
            .get(&agent_pid, &agent_mid)
            .map(|m| m.capabilities.clone())
            .unwrap_or_default();
        if !agent_caps.vision && vision_role.is_none() {
            warn!("agent model lacks vision and no vision model configured");
        }

        let memory_ctx = self.memory.prompt_context();
        let system = system_prompt(&memory_ctx);
        let mut messages: Vec<ChatMessage> = vec![ChatMessage::system(system)];
        messages.push(ChatMessage::user(format!("Task: {instruction}")));

        // Create history task.
        let task_id = self
            .history
            .create_task(
                &instruction.chars().take(80).collect::<String>(),
                &instruction,
            )
            .unwrap_or_else(|_| Uuid::new_v4().to_string());
        let _ = self.events.send(AgentEvent::TaskStarted {
            task_id: task_id.clone(),
        });
        let _ = self
            .history
            .record_message(&task_id, "user", &instruction, false);

        let start = Instant::now();
        let mut action_count = 0u32;

        loop {
            if cancel.is_cancelled() {
                return Err(AppError::Cancelled);
            }
            if start.elapsed().as_secs() > self.limits.max_seconds {
                self.finish(&task_id, "Time limit reached").await;
                return Err(AppError::Other("time limit".into()));
            }
            if action_count >= self.limits.max_actions {
                self.finish(&task_id, "Action limit reached").await;
                return Err(AppError::Other("action limit".into()));
            }

            // Wait while user is in control.
            while !self.takeover.allows_agent_action() {
                if cancel.is_cancelled() {
                    return Err(AppError::Cancelled);
                }
                // Timeout safety: if user stays in control too long, keep waiting
                // but surface status.
                let _ = takeover_notify.notified().await;
                tokio::time::sleep(std::time::Duration::from_millis(200)).await;
            }

            // Capture frame.
            let frame = match self.vision.capture()? {
                Some(f) => f,
                None => {
                    // Paused or unchanged; wait briefly and retry.
                    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
                    continue;
                }
            };

            // Loop detection on observation hash.
            let stuck = {
                let mut hist = self.obs_history.lock();
                hist.push_back(frame.phash);
                if hist.len() > self.limits.max_repeat_observations as usize {
                    hist.pop_front();
                }
                hist.len() == self.limits.max_repeat_observations as usize
                    && hist.iter().all(|h| *h == frame.phash)
            };
            if stuck {
                self.finish(
                    &task_id,
                    "Screen unchanged after repeated observations — possibly stuck",
                )
                .await;
                return Err(AppError::Other("stuck loop detected".into()));
            }

            let _ = self.events.send(AgentEvent::PreviewFrame {
                jpeg_b64: frame.jpeg_b64.clone(),
                width: frame.width,
                height: frame.height,
            });

            // Build the user turn: screenshot + instruction context.
            let mut user_content = Vec::new();
            user_content.push(opendive_providers::messages::ContentPart::Text {
                text: format!(
                    "Screen frame ({}x{}, display {}). Continue the task.\nTask: {}",
                    frame.width, frame.height, frame.display_index, instruction
                ),
            });
            if agent_caps.vision {
                user_content.push(opendive_providers::messages::ContentPart::Image {
                    data: frame.jpeg_b64.clone(),
                    mime: "image/jpeg".into(),
                });
            } else if let Some(vrole) = &vision_role {
                // Use separate vision model to caption the frame.
                if let Ok(caption) = self.caption_frame(&frame, vrole).await {
                    user_content.push(opendive_providers::messages::ContentPart::Text {
                        text: format!("Screen description: {caption}"),
                    });
                }
            }

            let mut turn_messages = messages.clone();
            turn_messages.push(ChatMessage {
                role: Role::User,
                content: MessageContent::Parts(user_content),
            });

            // Stream model response.
            let req = ChatRequest {
                model: agent_mid.clone(),
                messages: turn_messages.clone(),
                max_tokens: Some(2048),
                temperature: Some(0.2),
                json_mode: true,
                extra_headers: Vec::new(),
            };
            let mut stream = self.providers.chat_stream(&agent_pid, req)?;
            let mut raw = String::new();
            while let Some(chunk) = stream.next().await {
                if cancel.is_cancelled() {
                    return Err(AppError::Cancelled);
                }
                match chunk? {
                    StreamChunk::Text(t) => {
                        raw.push_str(&t);
                        let _ = self.events.send(AgentEvent::Thinking(t));
                    }
                    StreamChunk::Done { .. } => break,
                }
            }

            // Parse action.
            let turn = match parse_turn(&raw) {
                Ok(t) => t,
                Err(e) => {
                    warn!("unparseable model turn: {e}; raw={:.200}", raw);
                    messages.push(ChatMessage::assistant(raw.clone()));
                    messages.push(ChatMessage::user(
                        "Your response was not valid JSON. Respond with exactly one JSON object as instructed.".to_string(),
                    ));
                    continue;
                }
            };

            if let Some(overlay) = &turn.overlay {
                let _ = self.events.send(AgentEvent::Overlay(overlay.clone()));
                opendive_overlay::set_shapes(&self.overlay_state, overlay.clone());
                opendive_overlay::show(&self.overlay_state);
            }

            // Handle Finish/AskUser/Takeover without touching controller.
            match &turn.action {
                AgentAction::Finish { message } => {
                    if let Some(say) = &turn.say {
                        let _ = self.events.send(AgentEvent::Message {
                            role: MessageRole::Assistant,
                            content: say.clone(),
                            actions: vec![],
                        });
                    }
                    self.finish(&task_id, message).await;
                    return Ok(());
                }
                AgentAction::AskUser { question } => {
                    let _ = self.events.send(AgentEvent::AskUser {
                        question: question.clone(),
                    });
                    let _ = self.events.send(AgentEvent::Message {
                        role: MessageRole::Assistant,
                        content: question.clone(),
                        actions: vec![],
                    });
                    messages.push(ChatMessage::assistant(raw.clone()));
                    messages.push(ChatMessage::user(
                        "[System] The user will answer your question in the next message. Wait for it."
                            .to_string(),
                    ));
                    // Actually ask via UI; for now push a placeholder and continue.
                    // Real impl: block on user response channel.
                    // We'll emit and continue; the user's reply becomes next instruction.
                    return Ok(());
                }
                AgentAction::RequestTakeover { reason } => {
                    let _ = self.events.send(AgentEvent::TakeoverRequested {
                        reason: reason.clone(),
                    });
                    let _ = self
                        .takeover
                        .request_takeover(TakeoverReason::ModelRequested {
                            detail: reason.clone(),
                        });
                    let _ = self
                        .events
                        .send(AgentEvent::TakeoverState(self.takeover.state()));
                    // Wait for user to accept.
                    while self.takeover.state() == TakeoverState::TakeoverRequested {
                        if cancel.is_cancelled() {
                            return Err(AppError::Cancelled);
                        }
                        takeover_notify.notified().await;
                    }
                    if self.takeover.state() == TakeoverState::UserInControl {
                        // Wait for user finished + resume.
                        while !self.takeover.allows_agent_action() {
                            if cancel.is_cancelled() {
                                return Err(AppError::Cancelled);
                            }
                            takeover_notify.notified().await;
                        }
                        messages.push(ChatMessage::assistant(raw.clone()));
                        messages.push(ChatMessage::user(
                            "[System] The user completed the takeover step and resumed you. Continue the task."
                                .to_string(),
                        ));
                        continue;
                    }
                }
                _ => {}
            }

            // Permission check.
            let mut ctx = ActionContext {
                instruction: instruction.clone(),
                secure_field_focused: false,
                contains_credentials: PermissionEngine::text_looks_sensitive(&action_text(
                    &turn.action,
                )),
            };
            let (decision, reason) = self.permissions.evaluate(&turn.action, &ctx);
            ctx.secure_field_focused = false;

            match decision {
                PermissionDecision::Deny => {
                    let _ = self
                        .events
                        .send(AgentEvent::Error(format!("Action denied: {reason}")));
                    messages.push(ChatMessage::assistant(raw.clone()));
                    messages.push(ChatMessage::user(format!(
                        "[System] That action was denied by policy ({reason}). Choose a different approach."
                    )));
                    continue;
                }
                PermissionDecision::RequireApproval => {
                    let id = Uuid::new_v4().to_string();
                    let _ = self.events.send(AgentEvent::ApprovalRequested {
                        id: id.clone(),
                        label: turn.action.label(),
                        reason: reason.clone(),
                        consequence: "This action may have real-world effects.".into(),
                    });
                    let _ = self
                        .events
                        .send(AgentEvent::Status(AgentStatus::WaitingApproval));
                    let rx = self.approvals.request(id.clone());
                    let approved = tokio::time::timeout(std::time::Duration::from_secs(120), rx)
                        .await
                        .map(|r| r.unwrap_or(false))
                        .unwrap_or(false);
                    let _ = self.events.send(AgentEvent::Status(AgentStatus::Running));
                    if !approved {
                        messages.push(ChatMessage::assistant(raw.clone()));
                        messages.push(ChatMessage::user(
                            "[System] The user rejected that action. Choose a different approach or finish.".to_string(),
                        ));
                        continue;
                    }
                }
                PermissionDecision::RequireTakeover => {
                    let _ = self.events.send(AgentEvent::TakeoverRequested {
                        reason: reason.clone(),
                    });
                    let _ = self
                        .takeover
                        .request_takeover(TakeoverReason::SensitiveAction {
                            detail: reason.clone(),
                        });
                    let _ = self
                        .events
                        .send(AgentEvent::TakeoverState(self.takeover.state()));
                    while self.takeover.state() == TakeoverState::TakeoverRequested {
                        if cancel.is_cancelled() {
                            return Err(AppError::Cancelled);
                        }
                        takeover_notify.notified().await;
                    }
                    while !self.takeover.allows_agent_action() {
                        if cancel.is_cancelled() {
                            return Err(AppError::Cancelled);
                        }
                        takeover_notify.notified().await;
                    }
                    // After takeover, re-observe before continuing.
                    messages.push(ChatMessage::assistant(raw.clone()));
                    messages.push(ChatMessage::user(
                        "[System] User completed the sensitive step. Take a fresh observation and continue.".to_string(),
                    ));
                    continue;
                }
                PermissionDecision::Allow => {}
            }

            // Execute.
            action_count += 1;
            let label = turn.action.label();
            let result = self.execute_action(&turn.action, &frame).await;
            let detail = match &result {
                Ok(d) => d.clone(),
                Err(e) => format!("error: {e}"),
            };
            let success = result.is_ok();
            let _ = self.history.record_action(
                &task_id,
                action_count,
                &label,
                &detail,
                Some(match decision {
                    PermissionDecision::Allow => "auto",
                    PermissionDecision::RequireApproval => "approved",
                    _ => "n/a",
                }),
            );
            let _ = self.events.send(AgentEvent::ActionExecuted {
                label: label.clone(),
                success,
                detail: detail.clone(),
            });

            if !success {
                let _ = self
                    .events
                    .send(AgentEvent::Error(format!("Action failed: {detail}")));
            }

            // Record turn in context.
            messages.push(ChatMessage::assistant(raw.clone()));
            let observation_note = if matches!(turn.action, AgentAction::Observe) {
                "[System] Fresh screenshot attached next turn.".to_string()
            } else {
                format!("[System] Action result: {detail}")
            };
            messages.push(ChatMessage::user(observation_note));
        }
    }

    /// Execute a non-terminal action (input/control/web/shell).
    async fn execute_action(
        &self,
        action: &AgentAction,
        frame: &opendive_vision::Frame,
    ) -> Result<String> {
        match action {
            AgentAction::Observe => Ok("observed".into()),
            AgentAction::MouseMove { .. }
            | AgentAction::Click { .. }
            | AgentAction::KeyPress { .. }
            | AgentAction::KeyDown { .. }
            | AgentAction::KeyUp { .. }
            | AgentAction::TypeText { .. }
            | AgentAction::Scroll { .. }
            | AgentAction::Drag { .. }
            | AgentAction::Wait { .. } => self
                .controller
                .execute(action, frame.display_index, frame.width, frame.height)
                .map(|_| "ok".to_string()),
            AgentAction::OpenUrl { url } => {
                opendive_platform::os::open_url(url).map(|_| "opened".to_string())
            }
            AgentAction::OpenApplication { name } => {
                opendive_platform::os::open_application(name).map(|_| "launched".to_string())
            }
            AgentAction::WebSearch { query } => {
                let fc = self.firecrawl.lock().clone();
                let Some(fc) = fc else {
                    return Err(AppError::Provider("Firecrawl not configured".into()));
                };
                if !fc.is_configured() {
                    return Err(AppError::Auth("Firecrawl API key missing".into()));
                }
                let results = fc.search(query, 5).await?;
                let summary = results
                    .iter()
                    .map(|r| format!("- {}: {}", r.title, r.url))
                    .collect::<Vec<_>>()
                    .join("\n");
                Ok(format!("found {} results:\n{}", results.len(), summary))
            }
            AgentAction::WebScrape { url } => {
                let fc = self.firecrawl.lock().clone();
                let Some(fc) = fc else {
                    return Err(AppError::Provider("Firecrawl not configured".into()));
                };
                let r = fc.scrape(url).await?;
                Ok(format!("scraped {} chars of markdown", r.markdown.len()))
            }
            AgentAction::Shell { command } => {
                // Run with a timeout; capture output (truncated).
                let output = tokio::time::timeout(
                    std::time::Duration::from_secs(30),
                    tokio::process::Command::new("sh")
                        .args(["-c", command])
                        .output(),
                )
                .await
                .map_err(|_| AppError::Other("command timed out".into()))?
                .map_err(|e| AppError::Platform(format!("shell spawn: {e}")))?;
                let stdout = String::from_utf8_lossy(&output.stdout);
                let stderr = String::from_utf8_lossy(&output.stderr);
                Ok(format!(
                    "exit={} stdout={} stderr={}",
                    output.status.code().unwrap_or(-1),
                    truncate(&stdout, 500),
                    truncate(&stderr, 300)
                ))
            }
            _ => Err(AppError::ActionRejected("not executable".into())),
        }
    }

    /// Caption a frame using the configured vision model.
    async fn caption_frame(
        &self,
        frame: &opendive_vision::Frame,
        vision_role: &str,
    ) -> Result<String> {
        let (pid, mid) = self.resolve_role(vision_role)?;
        let req = ChatRequest {
            model: mid,
            messages: vec![
                ChatMessage::system("Describe this screenshot concisely for a computer-control agent: list visible apps, windows, and interactive elements with approximate pixel positions."),
                ChatMessage {
                    role: Role::User,
                    content: MessageContent::Parts(vec![
                        opendive_providers::messages::ContentPart::Text {
                            text: "Describe the screen.".into(),
                        },
                        opendive_providers::messages::ContentPart::Image {
                            data: frame.jpeg_b64.clone(),
                            mime: "image/jpeg".into(),
                        },
                    ]),
                },
            ],
            max_tokens: Some(800),
            temperature: Some(0.3),
            json_mode: false,
            extra_headers: Vec::new(),
        };
        let mut stream = self.providers.chat_stream(&pid, req)?;
        let mut out = String::new();
        while let Some(chunk) = stream.next().await {
            if let StreamChunk::Text(t) = chunk? {
                out.push_str(&t);
            }
        }
        Ok(out)
    }

    async fn finish(&self, task_id: &str, message: &str) {
        let _ = self.events.send(AgentEvent::Message {
            role: MessageRole::Assistant,
            content: message.to_string(),
            actions: vec![],
        });
        let _ = self.history.finish_task(task_id, "completed");
        let _ = self
            .history
            .record_message(task_id, "assistant", message, false);
        opendive_overlay::clear(&self.overlay_state);
    }

    /// Audit helper.
    pub fn audit(&self, task_id: Option<&str>, label: &str, decision: &str, reason: &str) {
        let _ = self
            .history
            .record_audit(task_id, label, decision, reason, None);
    }
}

fn action_text(action: &AgentAction) -> String {
    match action {
        AgentAction::TypeText { text } => text.clone(),
        AgentAction::Shell { command } => command.clone(),
        _ => String::new(),
    }
}

fn truncate(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_string()
    } else {
        s.chars().take(n).collect::<String>() + "…"
    }
}
