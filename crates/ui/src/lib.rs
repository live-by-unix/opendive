//! OpenDive desktop UI built with iced.
//!
//! Views: Conversation, Live Preview, Task History, Settings (providers,
//! models, vision, audio, shortcuts, permissions, takeover).

use std::sync::Arc;

use base64::Engine;
use iced::widget::{button, column, container, image, row, scrollable, text, text_input, Space};
use iced::{Alignment, Element, Fill, Length, Task, Theme};
use opendive_agent::AgentEvent;
use opendive_common::{AgentStatus, AppSettings, ChatMessage, MessageRole, TaskSummary};
use opendive_core::AppCore;
use opendive_platform::PlatformEvent;

/// Top-level tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Chat,
    History,
    Settings,
}

/// UI messages.
#[derive(Debug, Clone)]
enum Message {
    // Chat
    InputChanged(String),
    SendInstruction,
    // Agent events forwarded from runtime
    AgentEvent(AgentEvent),
    // Controls
    StopTask,
    ApprovalRespond {
        id: String,
        approved: bool,
    },
    TakeoverAccept,
    TakeoverFinished,
    TakeoverResume,
    TakeoverCancel,
    // Navigation
    Navigate(Tab),
    // History
    RefreshHistory,
    DeleteTask(String),
    ClearHistory,
    SelectTask(String),
    BackToChat,
    // Settings
    ProviderKeyInput {
        provider_id: String,
        key: String,
    },
    ProviderToggle {
        provider_id: String,
        enabled: bool,
    },
    TestProvider(String),
    TestResult {
        provider_id: String,
        ok: bool,
        msg: String,
    },
    DiscoverModels,
    SetRole {
        role: String,
        value: String,
    },
    RoleInputChanged {
        role: String,
        value: String,
    },
    FirecrawlKeyInput(String),
    // Voice
    ToggleVoice,
    // Platform events
    PlatformEvent(PlatformEvent),
    // Overlay
    ClearOverlay,
    // Memory
    RefreshMemories,
    ApproveMemory(String),
    RejectMemory(String),
    // Misc
    Tick,
    WindowIdReady(Option<iced::window::Id>),
}

/// The application state.
pub struct OpenDiveApp {
    core: Arc<AppCore>,
    tab: Tab,
    input: String,
    messages: Vec<ChatMessage>,
    status: AgentStatus,
    current_task: Option<String>,
    pending_approval: Option<(String, String, String, String)>, // id,label,reason,consequence
    takeover_reason: Option<String>,
    preview: Option<(image::Handle, u32, u32)>,
    history_tasks: Vec<TaskSummary>,
    selected_task_actions: Vec<opendive_common::HistoryEntry>,
    settings_draft_keys: std::collections::HashMap<String, String>,
    role_inputs: std::collections::HashMap<String, String>,
    test_results: std::collections::HashMap<String, String>,
    memories: Vec<opendive_memory::MemoryEntry>,
    voice_listening: bool,
    thinking: String,
    last_error: Option<String>,
    window_id: Option<iced::window::Id>,
    settings_cache: AppSettings,
}

impl OpenDiveApp {
    pub fn new(core: Arc<AppCore>) -> Self {
        Self {
            core: core.clone(),
            tab: Tab::Chat,
            input: String::new(),
            messages: Vec::new(),
            status: AgentStatus::Idle,
            current_task: None,
            pending_approval: None,
            takeover_reason: None,
            preview: None,
            history_tasks: Vec::new(),
            selected_task_actions: Vec::new(),
            settings_draft_keys: Default::default(),
            role_inputs: Default::default(),
            test_results: Default::default(),
            memories: Vec::new(),
            voice_listening: false,
            thinking: String::new(),
            last_error: None,
            window_id: None,
            settings_cache: core.settings.read().clone(),
        }
    }

    fn push_message(&mut self, role: MessageRole, content: String) {
        self.messages.push(ChatMessage {
            id: uuid::Uuid::new_v4().to_string(),
            role,
            content,
            actions: vec![],
            timestamp: chrono::Utc::now().to_rfc3339(),
            ephemeral: false,
        });
    }

    fn handle_agent_event(&mut self, event: AgentEvent) {
        match event {
            AgentEvent::Status(s) => {
                self.status = s;
                self.core.platform.set_status(s);
            }
            AgentEvent::Message { role, content, .. } => {
                self.push_message(role, content);
            }
            AgentEvent::ActionExecuted {
                label,
                success,
                detail,
            } => {
                let mark = if success { "✓" } else { "✗" };
                self.push_message(MessageRole::Action, format!("{mark} {label} — {detail}"));
            }
            AgentEvent::Thinking(t) => {
                self.thinking.push_str(&t);
                if self.thinking.len() > 500 {
                    let keep = self.thinking.len() - 500;
                    self.thinking = self.thinking.chars().skip(keep).collect();
                }
            }
            AgentEvent::ApprovalRequested {
                id,
                label,
                reason,
                consequence,
            } => {
                self.pending_approval = Some((id, label, reason, consequence));
            }
            AgentEvent::TakeoverRequested { reason } => {
                self.takeover_reason = Some(reason);
            }
            AgentEvent::TakeoverState(s) => {
                use opendive_takeover::TakeoverState;
                match s {
                    TakeoverState::UserInControl => {
                        self.push_message(
                            MessageRole::System,
                            "You have control. Complete the sensitive step, then click Resume."
                                .into(),
                        );
                    }
                    TakeoverState::Completed | TakeoverState::Failed | TakeoverState::Idle => {
                        self.takeover_reason = None;
                    }
                    _ => {}
                }
            }
            AgentEvent::Overlay(_) => {}
            AgentEvent::TaskStarted { task_id } => {
                self.current_task = Some(task_id);
            }
            AgentEvent::TaskFinished { status, .. } => {
                self.push_message(MessageRole::System, format!("Task {status}."));
                self.current_task = None;
                self.thinking.clear();
                self.refresh_history();
            }
            AgentEvent::PreviewFrame { jpeg_b64, .. } => {
                if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(&jpeg_b64) {
                    self.preview = Some((image::Handle::from_bytes(bytes), 0, 0));
                }
            }
            AgentEvent::Error(e) => {
                self.last_error = Some(e.clone());
                self.push_message(MessageRole::System, format!("⚠ {e}"));
            }
            AgentEvent::AskUser { question } => {
                self.push_message(MessageRole::Assistant, question);
            }
        }
    }

    fn refresh_history(&self) {
        // Called from update via core; store handles its own locking.
    }

    fn load_history(&mut self) {
        self.history_tasks = self.core.history.list_tasks(None, 100).unwrap_or_default();
    }

    fn load_memories(&mut self) {
        self.memories = self.core.memory.pending();
    }

    fn send_instruction(&mut self) {
        let text = self.input.trim().to_string();
        if text.is_empty() {
            return;
        }
        self.push_message(MessageRole::User, text.clone());
        self.input.clear();
        self.thinking.clear();
        self.core.run_instruction(text);
    }

    // ---- view helpers ----

    fn status_color(&self) -> iced::Color {
        match self.status {
            AgentStatus::Idle => iced::Color::from_rgb(0.4, 0.4, 0.45),
            AgentStatus::Running => iced::Color::from_rgb(0.2, 0.7, 0.4),
            AgentStatus::WaitingApproval => iced::Color::from_rgb(0.9, 0.6, 0.1),
            AgentStatus::UserInControl => iced::Color::from_rgb(0.3, 0.5, 0.9),
            AgentStatus::ResumePending | AgentStatus::Paused => {
                iced::Color::from_rgb(0.6, 0.5, 0.2)
            }
            AgentStatus::Error => iced::Color::from_rgb(0.9, 0.2, 0.2),
        }
    }

    fn chat_view(&self) -> Element<'_, Message> {
        let mut list = column![].spacing(8).width(Fill);
        for msg in &self.messages {
            let (align, bg) = match msg.role {
                MessageRole::User => (Alignment::End, iced::Color::from_rgb(0.15, 0.3, 0.5)),
                MessageRole::Assistant => {
                    (Alignment::Start, iced::Color::from_rgb(0.18, 0.18, 0.22))
                }
                MessageRole::System | MessageRole::Action => {
                    (Alignment::Start, iced::Color::from_rgb(0.12, 0.12, 0.14))
                }
            };
            let bubble = container(
                column![
                    text(msg.role.label())
                        .size(11)
                        .color(iced::Color::from_rgb(0.6, 0.6, 0.65)),
                    text(&msg.content).size(14),
                ]
                .spacing(2),
            )
            .padding(10)
            .style(move |_: &iced::Theme| container::Style {
                background: Some(iced::Background::Color(bg)),
                border: iced::Border {
                    radius: 8.0.into(),
                    ..Default::default()
                },
                ..Default::default()
            })
            .width(Length::Fixed(520.0));
            list = list.push(
                row![
                    Space::new(Fill, Length::Shrink),
                    bubble,
                    Space::new(Fill, Length::Shrink)
                ]
                .align_y(match align {
                    Alignment::End => iced::Alignment::End,
                    _ => iced::Alignment::Start,
                }),
            );
        }
        if !self.thinking.is_empty() && self.status == AgentStatus::Running {
            list = list.push(
                text(format!(
                    "… {}",
                    &self.thinking[self.thinking.len().saturating_sub(120)..]
                ))
                .size(12)
                .color(iced::Color::from_rgb(0.5, 0.5, 0.55)),
            );
        }

        let input_row = row![
            text_input("Ask OpenDive to do something…", &self.input)
                .on_input(Message::InputChanged)
                .on_submit(Message::SendInstruction)
                .padding(10)
                .size(14)
                .width(Fill),
            button(text(if self.voice_listening { "🎙" } else { "🎤" }).size(14))
                .on_press(Message::ToggleVoice)
                .padding([10, 12]),
            button(text("Send").size(14))
                .on_press(Message::SendInstruction)
                .padding([10, 20]),
            button(text("■").size(14))
                .on_press(Message::StopTask)
                .padding([10, 14])
                .style(button::danger),
        ]
        .spacing(8);

        column![
            // approval banner
            self.approval_banner(),
            // takeover banner
            self.takeover_banner(),
            scrollable(list).height(Fill),
            container(input_row).padding([8, 12]),
        ]
        .height(Fill)
        .into()
    }

    fn approval_banner(&self) -> Element<'_, Message> {
        if let Some((id, label, reason, consequence)) = &self.pending_approval {
            let id = id.clone();
            container(
                column![
                    text("⚠ Approval required")
                        .size(15)
                        .color(iced::Color::WHITE),
                    text(format!("Action: {label}")).size(13),
                    text(format!("Reason: {reason}")).size(12),
                    text(format!("Consequence: {consequence}")).size(12),
                    row![
                        button(text("Approve").size(13))
                            .on_press(Message::ApprovalRespond {
                                id: id.clone(),
                                approved: true,
                            })
                            .padding([6, 16]),
                        button(text("Reject").size(13))
                            .on_press(Message::ApprovalRespond {
                                id,
                                approved: false,
                            })
                            .padding([6, 16])
                            .style(button::danger),
                    ]
                    .spacing(8),
                ]
                .spacing(6),
            )
            .padding(12)
            .style(|_| container::Style {
                background: Some(iced::Background::Color(iced::Color::from_rgb(
                    0.35, 0.25, 0.05,
                ))),
                border: iced::Border {
                    radius: 8.0.into(),
                    ..Default::default()
                },
                ..Default::default()
            })
            .width(Fill)
            .into()
        } else {
            Space::new(Length::Shrink, Length::Fixed(0.0)).into()
        }
    }

    fn takeover_banner(&self) -> Element<'_, Message> {
        if let Some(reason) = &self.takeover_reason {
            container(
                column![
                    text("🙋 Takeover requested")
                        .size(15)
                        .color(iced::Color::WHITE),
                    text(format!("Reason: {reason}")).size(12),
                    text("OpenDive is paused. Complete the step, then Resume.").size(12),
                    row![
                        button(text("I've taken over").size(13))
                            .on_press(Message::TakeoverAccept)
                            .padding([6, 14]),
                        button(text("Resume agent").size(13))
                            .on_press(Message::TakeoverFinished)
                            .padding([6, 14]),
                        button(text("Resume").size(13))
                            .on_press(Message::TakeoverResume)
                            .padding([6, 14]),
                        button(text("Cancel").size(13))
                            .on_press(Message::TakeoverCancel)
                            .padding([6, 14])
                            .style(button::danger),
                    ]
                    .spacing(8),
                ]
                .spacing(6),
            )
            .padding(12)
            .style(|_| container::Style {
                background: Some(iced::Background::Color(iced::Color::from_rgb(
                    0.1, 0.2, 0.4,
                ))),
                border: iced::Border {
                    radius: 8.0.into(),
                    ..Default::default()
                },
                ..Default::default()
            })
            .width(Fill)
            .into()
        } else {
            Space::new(Length::Shrink, Length::Fixed(0.0)).into()
        }
    }

    fn preview_view(&self) -> Element<'_, Message> {
        let mut col = column![].spacing(8);
        if let Some((handle, _, _)) = &self.preview {
            col = col.push(
                container(image::Image::new(handle.clone()).width(Fill)).style(|_| {
                    container::Style {
                        border: iced::Border {
                            width: 1.0,
                            color: iced::Color::from_rgb(0.3, 0.3, 0.35),
                            radius: 8.0.into(),
                        },
                        ..Default::default()
                    }
                }),
            );
        } else {
            col = col.push(
                container(text("No preview yet — start a task to see the live desktop.").size(13))
                    .padding(20),
            );
        }
        col = col.push(
            row![
                button(text("Clear overlay").size(12))
                    .on_press(Message::ClearOverlay)
                    .padding([4, 12]),
            ]
            .spacing(8),
        );
        col.into()
    }

    fn history_view(&self) -> Element<'_, Message> {
        let mut list = column![].spacing(6).width(Fill);
        for t in &self.history_tasks {
            let id = t.id.clone();
            list = list.push(
                row![
                    column![
                        text(&t.title).size(14),
                        text(format!(
                            "{} • {} actions • {}",
                            t.status, t.action_count, t.created_at
                        ))
                        .size(11)
                        .color(iced::Color::from_rgb(0.55, 0.55, 0.6)),
                    ]
                    .width(Fill),
                    button(text("View").size(12))
                        .on_press(Message::SelectTask(id.clone()))
                        .padding([4, 10]),
                    button(text("✕").size(12))
                        .on_press(Message::DeleteTask(id))
                        .padding([4, 8])
                        .style(button::danger),
                ]
                .align_y(Alignment::Center),
            );
        }
        column![
            row![
                button(text("Refresh").size(13))
                    .on_press(Message::RefreshHistory)
                    .padding([6, 14]),
                button(text("Clear all").size(13))
                    .on_press(Message::ClearHistory)
                    .padding([6, 14])
                    .style(button::danger),
            ]
            .spacing(8),
            scrollable(list).height(Fill),
        ]
        .height(Fill)
        .into()
    }

    fn task_detail_view(&self) -> Element<'_, Message> {
        let mut list = column![].spacing(4);
        for a in &self.selected_task_actions {
            list =
                list.push(text(format!("{}. {} → {}", a.seq, a.action_label, a.result)).size(12));
        }
        column![
            button(text("← Back").size(13))
                .on_press(Message::BackToChat)
                .padding([6, 14]),
            scrollable(list).height(Fill),
        ]
        .height(Fill)
        .into()
    }

    fn settings_view(&self) -> Element<'_, Message> {
        let s = &self.settings_cache;
        let mut page = column![].spacing(16).width(Fill);

        // Providers section
        page = page.push(text("Providers").size(18));
        for p in &s.providers {
            let pid = p.id.clone();
            let enabled = p.enabled;
            let has_key = self.core.provider_has_key(&p.id);
            let key_input = self
                .settings_draft_keys
                .get(&p.id)
                .map(String::as_str)
                .unwrap_or("");
            let test_msg = self.test_results.get(&p.id).cloned();

            let provider_card = column![
                row![
                    text(&p.name).size(15).width(Fill),
                    text(if enabled { "enabled" } else { "disabled" })
                        .size(11)
                        .color(iced::Color::from_rgb(0.55, 0.55, 0.6)),
                    button(text(if enabled { "Disable" } else { "Enable" }).size(12))
                        .on_press(Message::ProviderToggle {
                            provider_id: pid.clone(),
                            enabled: !enabled
                        })
                        .padding([4, 12]),
                ],
                text(format!("{} • {}", p.kind_label(), p.base_url))
                    .size(11)
                    .color(iced::Color::from_rgb(0.5, 0.5, 0.55)),
                row![
                    {
                        let pid_input = pid.clone();
                        text_input("API key (stored in OS keychain)", key_input)
                            .on_input(move |v| Message::ProviderKeyInput {
                                provider_id: pid_input.clone(),
                                key: v,
                            })
                            .secure(true)
                            .size(12)
                            .padding(6)
                            .width(Fill)
                    },
                    button(text("Save key").size(12))
                        .on_press(Message::ProviderKeyInput {
                            provider_id: pid.clone(),
                            key: key_input.to_string()
                        })
                        .padding([4, 12]),
                    button(text("Test").size(12))
                        .on_press(Message::TestProvider(pid.clone()))
                        .padding([4, 12]),
                ]
                .spacing(8),
                if has_key {
                    let el: Element<'_, Message> = text("✓ key stored")
                        .size(11)
                        .color(iced::Color::from_rgb(0.3, 0.8, 0.4))
                        .into();
                    el
                } else {
                    Space::new(Length::Shrink, Length::Fixed(0.0)).into()
                },
                if let Some(m) = test_msg {
                    let el: Element<'_, Message> = text(m).size(11).into();
                    el
                } else {
                    Space::new(Length::Shrink, Length::Fixed(0.0)).into()
                },
            ]
            .spacing(6);

            page = page.push(
                container(provider_card)
                    .padding(12)
                    .style(|_| container::Style {
                        background: Some(iced::Background::Color(iced::Color::from_rgb(
                            0.14, 0.14, 0.17,
                        ))),
                        border: iced::Border {
                            radius: 8.0.into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    }),
            );
        }

        page = page.push(
            row![
                button(text("Discover models").size(13))
                    .on_press(Message::DiscoverModels)
                    .padding([8, 16]),
                button(text("Reload providers").size(13))
                    .on_press(Message::Tick)
                    .padding([8, 16]),
            ]
            .spacing(8),
        );

        // Model roles
        page = page.push(text("Model roles").size(18));
        let models = self.core.providers.registry.all();
        let model_choices: Vec<String> = models
            .iter()
            .map(|m| format!("{}:{}", m.provider_id, m.id))
            .collect();
        for role in ["agent", "vision", "voice", "fast"] {
            let saved: &str = match role {
                "agent" => s.roles.agent.as_deref().unwrap_or(""),
                "vision" => s.roles.vision.as_deref().unwrap_or(""),
                "voice" => s.roles.voice.as_deref().unwrap_or(""),
                "fast" => s.roles.fast.as_deref().unwrap_or(""),
                _ => "",
            };
            let role_owned = role.to_string();
            let display_value: &str = self
                .role_inputs
                .get(&role_owned)
                .map(String::as_str)
                .unwrap_or(saved);
            page = page.push(
                row![
                    text(format!("{role}:")).size(13).width(Length::Fixed(80.0)),
                    {
                        let ro = role_owned.clone();
                        text_input("provider:model", display_value)
                            .on_input(move |v| Message::RoleInputChanged {
                                role: ro.clone(),
                                value: v,
                            })
                            .size(12)
                            .padding(6)
                            .width(Fill)
                    },
                    button(text("Set").size(12))
                        .on_press(Message::SetRole {
                            role: role_owned.clone(),
                            value: self
                                .role_inputs
                                .get(&role_owned)
                                .cloned()
                                .unwrap_or_else(|| saved.to_string()),
                        })
                        .padding([4, 12]),
                ]
                .spacing(8),
            );
        }
        let _ = model_choices;

        // Vision settings
        page = page.push(text("Vision").size(18));
        page = page.push(
            column![
                row![
                    text("Capture rate (Hz):").size(13).width(Fill),
                    text(format!("{:.1}", s.vision.capture_hz)).size(13)
                ],
                // Use +/- via buttons for simplicity
                row![
                    button(text("−").size(14))
                        .on_press(Message::Tick)
                        .padding([2, 10]),
                    button(text("+").size(14))
                        .on_press(Message::Tick)
                        .padding([2, 10]),
                ]
                .spacing(4),
                row![
                    text("Image quality:").size(13).width(Fill),
                    text(s.vision.image_quality.to_string()).size(13),
                ],
            ]
            .spacing(8),
        );

        // Audio
        page = page.push(text("Voice").size(18));
        page = page.push(
            column![
                row![
                    text("Voice input enabled:").size(13).width(Fill),
                    text(if s.audio.voice_enabled { "on" } else { "off" }).size(13),
                ],
                row![
                    text("Continuous listening:").size(13).width(Fill),
                    text(if s.audio.continuous_listening {
                        "on"
                    } else {
                        "off"
                    })
                    .size(13),
                ],
            ]
            .spacing(6),
        );

        // Shortcuts
        page = page.push(text("Shortcuts").size(18));
        page = page.push(
            column![
                text(format!("Quick input: {}", s.shortcuts.quick_input)).size(12),
                text(format!("Voice toggle: {}", s.shortcuts.voice_toggle)).size(12),
                text(format!("Stop task: {}", s.shortcuts.stop_task)).size(12),
                text(format!("Open window: {}", s.shortcuts.open_window)).size(12),
            ]
            .spacing(4),
        );

        // Privacy
        page = page.push(text("Privacy & safety").size(18));
        page = page.push(
            column![
                row![
                    text("Privacy pause (no capture/control):")
                        .size(13)
                        .width(Fill),
                    text(if s.privacy_paused { "PAUSED" } else { "active" })
                        .size(13)
                        .color(if s.privacy_paused {
                            iced::Color::from_rgb(0.9, 0.3, 0.3)
                        } else {
                            iced::Color::from_rgb(0.3, 0.8, 0.4)
                        }),
                ],
                text("Max actions per task: ".to_string() + &s.agent.max_actions.to_string())
                    .size(12),
                text("Max task duration: ".to_string() + &s.agent.max_seconds.to_string() + "s")
                    .size(12),
            ]
            .spacing(6),
        );

        // Firecrawl
        page = page.push(text("Web research (Firecrawl)").size(18));
        page = page.push(
            column![
                row![
                    text("Enabled:").size(13).width(Fill),
                    text(if s.firecrawl.enabled { "on" } else { "off" }).size(13),
                ],
                row![
                    text_input(
                        "Firecrawl API key",
                        &self
                            .settings_draft_keys
                            .get("firecrawl")
                            .cloned()
                            .unwrap_or_default()
                    )
                    .on_input(Message::FirecrawlKeyInput)
                    .secure(true)
                    .size(12)
                    .padding(6)
                    .width(Fill),
                    button(text("Save").size(12))
                        .on_press(Message::Tick)
                        .padding([4, 12]),
                ]
                .spacing(8),
            ]
            .spacing(6),
        );

        // Memories pending approval
        page = page.push(
            row![
                text("Pending memories").size(18).width(Fill),
                button(text("Refresh").size(12))
                    .on_press(Message::RefreshMemories)
                    .padding([4, 12]),
            ]
            .spacing(8)
            .align_y(iced::Alignment::Center),
        );
        for m in &self.memories {
            let mid = m.id.clone();
            page = page.push(
                row![
                    column![
                        text(&m.content).size(13).width(Fill),
                        text(format!("category: {}", m.category))
                            .size(11)
                            .color(iced::Color::from_rgb(0.55, 0.55, 0.6)),
                    ]
                    .width(Fill),
                    button(text("Approve").size(12))
                        .on_press(Message::ApproveMemory(mid.clone()))
                        .padding([4, 12]),
                    button(text("Reject").size(12))
                        .on_press(Message::RejectMemory(mid))
                        .padding([4, 12])
                        .style(button::danger),
                ]
                .spacing(8),
            );
        }

        scrollable(page).height(Fill).into()
    }
}

// Helper trait for ProviderKind label
trait KindLabel {
    fn kind_label(&self) -> &'static str;
}
impl KindLabel for opendive_common::ProviderConfig {
    fn kind_label(&self) -> &'static str {
        use opendive_common::ProviderKind::*;
        match self.kind {
            OpenAiCompatible => "OpenAI-compatible",
            Anthropic => "Anthropic",
            Gemini => "Gemini",
            Ollama => "Ollama",
            LmStudio => "LM Studio",
        }
    }
}

impl OpenDiveApp {
    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::InputChanged(v) => self.input = v,
            Message::SendInstruction => self.send_instruction(),
            Message::AgentEvent(e) => self.handle_agent_event(e),
            Message::StopTask => self.core.stop_task(),
            Message::ApprovalRespond { id, approved } => {
                self.pending_approval = None;
                self.core.respond_approval(&id, approved);
            }
            Message::TakeoverAccept => {
                self.takeover_reason = None;
                self.core.takeover_accept();
            }
            Message::TakeoverFinished => {
                self.takeover_reason = None;
                self.core.takeover_user_finished(None);
            }
            Message::TakeoverResume => {
                self.takeover_reason = None;
                self.core.takeover_resume();
            }
            Message::TakeoverCancel => {
                self.takeover_reason = None;
                self.core.takeover_cancel();
            }
            Message::Navigate(tab) => {
                self.tab = tab;
                if tab == Tab::History {
                    self.load_history();
                }
                if tab == Tab::Settings {
                    self.load_memories();
                }
            }
            Message::RefreshHistory => self.load_history(),
            Message::DeleteTask(id) => {
                let _ = self.core.history.delete_task(&id);
                self.load_history();
            }
            Message::ClearHistory => {
                let _ = self.core.history.clear_history();
                self.load_history();
            }
            Message::SelectTask(id) => {
                self.selected_task_actions =
                    self.core.history.task_actions(&id).unwrap_or_default();
                self.tab = Tab::History; // stays; detail shown when non-empty
            }
            Message::BackToChat => {
                self.selected_task_actions.clear();
                self.tab = Tab::Chat;
            }
            Message::ProviderKeyInput { provider_id, key } => {
                self.settings_draft_keys
                    .insert(provider_id.clone(), key.clone());
                if !key.is_empty() {
                    let _ = self.core.set_provider_key(&provider_id, &key);
                }
            }
            Message::ProviderToggle {
                provider_id,
                enabled,
            } => {
                self.core.update_settings(|s| {
                    if let Some(p) = s.providers.iter_mut().find(|p| p.id == provider_id) {
                        p.enabled = enabled;
                    }
                });
            }
            Message::TestProvider(pid) => {
                let core = self.core.clone();
                let pid2 = pid.clone();
                let handle = core.tokio_handle.clone();
                let providers = core.providers.clone();
                return Task::perform(
                    async move {
                        let (tx, rx) = tokio::sync::oneshot::channel();
                        let pid3 = pid2.clone();
                        handle.spawn(async move {
                            let res = providers.test_provider(&pid3).await;
                            let _ = tx.send(res);
                        });
                        let res = rx.await.unwrap_or_else(|_| {
                            Err(opendive_common::AppError::Other("spawn failed".into()))
                        });
                        Message::TestResult {
                            provider_id: pid2,
                            ok: res.is_ok(),
                            msg: res
                                .map(|_| "connected".to_string())
                                .unwrap_or_else(|e| e.to_string()),
                        }
                    },
                    |m| m,
                );
            }
            Message::TestResult {
                provider_id,
                ok,
                msg,
            } => {
                self.test_results.insert(
                    provider_id,
                    if ok {
                        format!("✓ {msg}")
                    } else {
                        format!("✗ {msg}")
                    },
                );
            }
            Message::DiscoverModels => {
                let core = self.core.clone();
                let handle = core.tokio_handle.clone();
                return Task::perform(
                    async move {
                        let (tx, rx) = tokio::sync::oneshot::channel();
                        handle.spawn(async move {
                            let _ = core.providers.discover_models().await;
                            let _ = tx.send(());
                        });
                        let _ = rx.await;
                        Message::Tick
                    },
                    |m| m,
                );
            }
            Message::SetRole { role, value } => {
                self.core.update_settings(|s| match role.as_str() {
                    "agent" => s.roles.agent = Some(value),
                    "vision" => s.roles.vision = Some(value),
                    "voice" => s.roles.voice = Some(value),
                    "fast" => s.roles.fast = Some(value),
                    _ => {}
                });
            }
            Message::RoleInputChanged { role, value } => {
                self.role_inputs.insert(role, value);
            }
            Message::FirecrawlKeyInput(key) => {
                self.settings_draft_keys
                    .insert("firecrawl".into(), key.clone());
                if !key.is_empty() {
                    let _ = self.core.set_provider_key("firecrawl", &key);
                }
            }
            Message::ToggleVoice => {
                self.voice_listening = !self.voice_listening;
            }
            Message::PlatformEvent(ev) => {
                match ev {
                    PlatformEvent::Hotkey(id) => match id.as_str() {
                        opendive_platform::HK_QUICK_INPUT => {
                            // Focus handled by window; just ensure chat tab.
                            self.tab = Tab::Chat;
                        }
                        opendive_platform::HK_VOICE => self.voice_listening = !self.voice_listening,
                        opendive_platform::HK_STOP => self.core.stop_task(),
                        opendive_platform::HK_OPEN_WINDOW => {}
                        _ => {}
                    },
                    PlatformEvent::TrayAction(a) => match a {
                        opendive_platform::TrayAction::OpenMain
                        | opendive_platform::TrayAction::QuickInput => {
                            self.tab = Tab::Chat;
                        }
                        opendive_platform::TrayAction::ToggleVoice => {
                            self.voice_listening = !self.voice_listening
                        }
                        opendive_platform::TrayAction::StopTask => self.core.stop_task(),
                        opendive_platform::TrayAction::Settings => self.tab = Tab::Settings,
                        opendive_platform::TrayAction::Quit => {
                            if let Some(id) = self.window_id {
                                return iced::window::close::<()>(id).map(|_| Message::Tick);
                            }
                        }
                    },
                    PlatformEvent::TrayClicked => self.tab = Tab::Chat,
                }
            }
            Message::ClearOverlay => {
                opendive_overlay::clear(&self.core.overlay_state);
            }
            Message::RefreshMemories => self.load_memories(),
            Message::ApproveMemory(id) => {
                let _ = self.core.memory.approve(&id);
                self.load_memories();
            }
            Message::RejectMemory(id) => {
                self.core.memory.reject(&id);
                self.load_memories();
            }
            Message::Tick => {
                self.core.apply_settings();
                self.settings_cache = self.core.settings.read().clone();
                self.load_history();
                self.load_memories();
            }
            Message::WindowIdReady(id) => {
                self.window_id = id;
            }
        }
        Task::none()
    }

    fn view(&self) -> Element<'_, Message> {
        let status_dot =
            container(Space::new(Length::Fixed(10.0), Length::Fixed(10.0))).style(move |_| {
                container::Style {
                    background: Some(iced::Background::Color(self.status_color())),
                    border: iced::Border {
                        radius: 5.0.into(),
                        ..Default::default()
                    },
                    ..Default::default()
                }
            });

        let nav = row![
            button(text("Chat").size(14))
                .on_press(Message::Navigate(Tab::Chat))
                .padding([8, 16]),
            button(text("History").size(14))
                .on_press(Message::Navigate(Tab::History))
                .padding([8, 16]),
            button(text("Settings").size(14))
                .on_press(Message::Navigate(Tab::Settings))
                .padding([8, 16]),
            Space::new(Fill, Length::Shrink),
            status_dot,
            text(format!(" {}", self.status.label()))
                .size(12)
                .color(iced::Color::from_rgb(0.6, 0.6, 0.65)),
        ]
        .spacing(4);

        let content: Element<Message> = match self.tab {
            Tab::Chat => {
                if !self.selected_task_actions.is_empty() {
                    self.task_detail_view()
                } else {
                    row![
                        container(self.chat_view()).width(Fill),
                        if self.core.settings.read().ui.show_preview {
                            let el: Element<'_, Message> = container(self.preview_view())
                                .width(Length::Fixed(420.0))
                                .into();
                            el
                        } else {
                            Space::new(Length::Fixed(0.0), Length::Shrink).into()
                        },
                    ]
                    .spacing(0)
                    .into()
                }
            }
            Tab::History => self.history_view(),
            Tab::Settings => self.settings_view(),
        };

        container(
            column![
                container(nav).padding([10, 16]),
                container(content).padding(iced::Padding {
                    top: 0.0,
                    right: 12.0,
                    bottom: 12.0,
                    left: 12.0
                }),
            ]
            .height(Fill),
        )
        .width(Fill)
        .height(Fill)
        .style(|_| container::Style {
            background: Some(iced::Background::Color(iced::Color::from_rgb(
                0.09, 0.09, 0.11,
            ))),
            ..Default::default()
        })
        .into()
    }
}

/// Build the subscription: agent events + platform events + periodic tick.
fn subscription(app: &OpenDiveApp) -> iced::Subscription<Message> {
    let mut subs = Vec::new();

    // Agent events broadcast → Message::AgentEvent
    let mut rx = app.core.subscribe();
    subs.push(iced::Subscription::run_with_id(
        "agent-events",
        async_stream::stream! {
            loop {
                match rx.recv().await {
                    Ok(ev) => yield Message::AgentEvent(ev),
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                }
            }
        },
    ));

    // Platform events (tray clicks, hotkeys).
    let mut prx = app.core.platform.subscribe();
    subs.push(iced::Subscription::run_with_id(
        "platform-events",
        async_stream::stream! {
            loop {
                match prx.recv().await {
                    Ok(ev) => yield Message::PlatformEvent(ev),
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                }
            }
        },
    ));

    // Periodic tick for settings/history refresh.
    subs.push(iced::time::every(std::time::Duration::from_secs(2)).map(|_| Message::Tick));

    iced::Subscription::batch(subs)
}

/// Run the UI. Blocks until window closes.
pub fn run(core: Arc<AppCore>) -> iced::Result {
    iced::application("OpenDive", OpenDiveApp::update, OpenDiveApp::view)
        .subscription(subscription)
        .theme(|_| Theme::Dark)
        .window(iced::window::Settings {
            size: iced::Size::new(1100.0, 750.0),
            min_size: Some(iced::Size::new(800.0, 500.0)),
            ..Default::default()
        })
        .run_with(move || {
            let init = iced::window::get_latest().map(Message::WindowIdReady);
            (OpenDiveApp::new(core), init)
        })
}
