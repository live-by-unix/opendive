//! OpenDive desktop UI built with iced.
//!
//! OpenAI-style layout: left sidebar navigation, centered conversation,
//! rounded composer with Lucide SVG icons, live preview pane, settings.

use std::sync::Arc;

use base64::Engine;
use iced::widget::{
    button, column, container, image, row, scrollable, svg, text, text_input, Space,
};
use iced::{Alignment, Element, Fill, Length, Task, Theme};
use opendive_agent::AgentEvent;
use opendive_common::{AgentStatus, AppSettings, ChatMessage, MessageRole, TaskSummary};
use opendive_core::AppCore;
use opendive_platform::PlatformEvent;

// ---- Palette (dark, minimal) ----
const BG: iced::Color = iced::Color::from_rgb(0.055, 0.055, 0.065); // #0e0e10
const SIDEBAR: iced::Color = iced::Color::from_rgb(0.075, 0.075, 0.085); // #131316
const CARD: iced::Color = iced::Color::from_rgb(0.10, 0.10, 0.115); // #1a1a1d
const INPUT_BG: iced::Color = iced::Color::from_rgb(0.13, 0.13, 0.145); // #212124
const BORDER: iced::Color = iced::Color::from_rgb(0.17, 0.17, 0.19); // #2b2b31
const HOVER: iced::Color = iced::Color::from_rgb(0.16, 0.16, 0.18);
const TEXT: iced::Color = iced::Color::from_rgb(0.93, 0.93, 0.95);
const DIM: iced::Color = iced::Color::from_rgb(0.55, 0.55, 0.60);
const FAINT: iced::Color = iced::Color::from_rgb(0.38, 0.38, 0.43);
const ACCENT: iced::Color = iced::Color::from_rgb(0.063, 0.639, 0.498); // #10a37f
const DANGER: iced::Color = iced::Color::from_rgb(0.85, 0.25, 0.25);
const WARN: iced::Color = iced::Color::from_rgb(0.95, 0.65, 0.15);

/// Top-level tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Chat,
    History,
    Settings,
}

/// Boolean settings toggles exposed in the UI.
#[derive(Debug, Clone, Copy)]
enum Toggle {
    VoiceEnabled,
    ContinuousListening,
    SpeakResponses,
    PrivacyPaused,
    VisionPaused,
    ChangeDetection,
    FirecrawlEnabled,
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
    NewChat,
    TogglePreviewPane,
    // History
    RefreshHistory,
    DeleteTask(String),
    ClearHistory,
    SelectTask(String),
    BackToChat,
    // Settings — providers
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
    SaveProviderKey {
        provider_id: String,
    },
    ProviderKeyInput {
        provider_id: String,
        key: String,
    },
    // Settings — roles
    RoleInputChanged {
        role: String,
        value: String,
    },
    SetRole {
        role: String,
        value: String,
    },
    PickModel {
        role: String,
        value: String,
    },
    // Settings — generic text fields applied live
    SettingInput {
        key: String,
        value: String,
    },
    Toggle(Toggle),
    // Firecrawl
    FirecrawlKeyInput(String),
    SaveFirecrawlKey,
    // Voice
    ToggleVoice,
    VoiceTranscript(Result<String, String>),
    // Preview
    RefreshPreview,
    ClearOverlay,
    // Platform events
    PlatformEvent(PlatformEvent),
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
    /// Draft text for provider API keys (never persisted to settings.json).
    key_drafts: std::collections::HashMap<String, String>,
    /// Draft text for free-form settings fields (synced from settings).
    setting_drafts: std::collections::HashMap<String, String>,
    /// Draft text for role assignments.
    role_inputs: std::collections::HashMap<String, String>,
    test_results: std::collections::HashMap<String, String>,
    memories: Vec<opendive_memory::MemoryEntry>,
    voice_listening: bool,
    thinking: String,
    window_id: Option<iced::window::Id>,
    settings_cache: AppSettings,
}

// ---------- icons ----------

fn icon_svg(name: &str) -> &'static str {
    match name {
        "sparkles" => include_str!("../../../assets/icons/lucide/sparkles.svg"),
        "message-square" => include_str!("../../../assets/icons/lucide/message-square.svg"),
        "history" => include_str!("../../../assets/icons/lucide/history.svg"),
        "settings" => include_str!("../../../assets/icons/lucide/settings.svg"),
        "mic" => include_str!("../../../assets/icons/lucide/mic.svg"),
        "send" => include_str!("../../../assets/icons/lucide/send-horizontal.svg"),
        "arrow-up" => include_str!("../../../assets/icons/lucide/arrow-up.svg"),
        "square" => include_str!("../../../assets/icons/lucide/square.svg"),
        "plus" => include_str!("../../../assets/icons/lucide/plus.svg"),
        "trash" => include_str!("../../../assets/icons/lucide/trash-2.svg"),
        "check" => include_str!("../../../assets/icons/lucide/check.svg"),
        "x" => include_str!("../../../assets/icons/lucide/x.svg"),
        "chevron-right" => include_str!("../../../assets/icons/lucide/chevron-right.svg"),
        "panel-right" => include_str!("../../../assets/icons/lucide/panel-right.svg"),
        "eye" => include_str!("../../../assets/icons/lucide/eye.svg"),
        "cpu" => include_str!("../../../assets/icons/lucide/cpu.svg"),
        "globe" => include_str!("../../../assets/icons/lucide/globe.svg"),
        "shield" => include_str!("../../../assets/icons/lucide/shield.svg"),
        "keyboard" => include_str!("../../../assets/icons/lucide/keyboard.svg"),
        "image" => include_str!("../../../assets/icons/lucide/image.svg"),
        "download" => include_str!("../../../assets/icons/lucide/download.svg"),
        "zap" => include_str!("../../../assets/icons/lucide/zap.svg"),
        "search" => include_str!("../../../assets/icons/lucide/search.svg"),
        "circle-alert" => include_str!("../../../assets/icons/lucide/circle-alert.svg"),
        "hand" => include_str!("../../../assets/icons/lucide/hand.svg"),
        "circle-check" => include_str!("../../../assets/icons/lucide/circle-check.svg"),
        "play" => include_str!("../../../assets/icons/lucide/play.svg"),
        _ => include_str!("../../../assets/icons/lucide/circle-alert.svg"),
    }
}

fn hex_color(c: iced::Color) -> String {
    format!(
        "#{:02x}{:02x}{:02x}",
        (c.r * 255.0) as u8,
        (c.g * 255.0) as u8,
        (c.b * 255.0) as u8
    )
}

/// Render a Lucide icon tinted to `color`.
fn icon(name: &'static str, px: f32, color: iced::Color) -> Element<'static, Message> {
    let tinted = icon_svg(name).replace("currentColor", &hex_color(color));
    svg::Svg::new(svg::Handle::from_memory(tinted.into_bytes()))
        .width(Length::Fixed(px))
        .height(Length::Fixed(px))
        .into()
}

// ---------- small building blocks ----------

fn ghost_btn<'a, C>(content: C, on_press: Message, pad_x: f32, pad_y: f32) -> Element<'a, Message>
where
    C: Into<Element<'a, Message>>,
{
    button(content)
        .on_press(on_press)
        .padding([pad_y, pad_x])
        .style(move |_, status| {
            let bg = match status {
                button::Status::Hovered | button::Status::Pressed => HOVER,
                _ => iced::Color::TRANSPARENT,
            };
            button::Style {
                background: Some(iced::Background::Color(bg)),
                text_color: TEXT,
                border: iced::Border {
                    radius: 8.0.into(),
                    ..Default::default()
                },
                shadow: iced::Shadow::default(),
            }
        })
        .into()
}

fn primary_btn<'a, C>(content: C, on_press: Message) -> Element<'a, Message>
where
    C: Into<Element<'a, Message>>,
{
    button(content)
        .on_press(on_press)
        .padding([8.0, 16.0])
        .style(move |_, status| {
            let bg = match status {
                button::Status::Hovered | button::Status::Pressed => {
                    iced::Color::from_rgb(0.08, 0.70, 0.55)
                }
                _ => ACCENT,
            };
            button::Style {
                background: Some(iced::Background::Color(bg)),
                text_color: iced::Color::BLACK,
                border: iced::Border {
                    radius: 8.0.into(),
                    ..Default::default()
                },
                shadow: iced::Shadow::default(),
            }
        })
        .into()
}

fn danger_btn<'a, C>(content: C, on_press: Message) -> Element<'a, Message>
where
    C: Into<Element<'a, Message>>,
{
    button(content)
        .on_press(on_press)
        .padding([8.0, 16.0])
        .style(move |_, status| {
            let bg = match status {
                button::Status::Hovered | button::Status::Pressed => {
                    iced::Color::from_rgb(0.95, 0.35, 0.35)
                }
                _ => DANGER,
            };
            button::Style {
                background: Some(iced::Background::Color(bg)),
                text_color: iced::Color::WHITE,
                border: iced::Border {
                    radius: 8.0.into(),
                    ..Default::default()
                },
                shadow: iced::Shadow::default(),
            }
        })
        .into()
}

fn card_style() -> container::Style {
    container::Style {
        background: Some(iced::Background::Color(CARD)),
        border: iced::Border {
            width: 1.0,
            color: BORDER,
            radius: 12.0.into(),
        },
        ..Default::default()
    }
}

fn input_style(_theme: &Theme, _status: text_input::Status) -> text_input::Style {
    text_input::Style {
        background: iced::Background::Color(INPUT_BG),
        border: iced::Border {
            color: BORDER,
            width: 1.0,
            radius: 10.0.into(),
        },
        icon: DIM,
        placeholder: FAINT,
        value: TEXT,
        selection: ACCENT,
    }
}

fn bare_input_style(_theme: &Theme, _status: text_input::Status) -> text_input::Style {
    text_input::Style {
        background: iced::Background::Color(iced::Color::TRANSPARENT),
        border: iced::Border {
            color: iced::Color::TRANSPARENT,
            width: 0.0,
            radius: 0.0.into(),
        },
        icon: DIM,
        placeholder: FAINT,
        value: TEXT,
        selection: ACCENT,
    }
}

fn section_title(t: &str) -> Element<'static, Message> {
    text(t.to_string()).size(15).color(TEXT).into()
}

fn hint(t: impl Into<String>) -> Element<'static, Message> {
    text(t.into()).size(12).color(DIM).into()
}

impl OpenDiveApp {
    pub fn new(core: Arc<AppCore>) -> Self {
        let settings_cache = core.settings.read().clone();
        let mut app = Self {
            settings_cache,
            core,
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
            key_drafts: Default::default(),
            setting_drafts: Default::default(),
            role_inputs: Default::default(),
            test_results: Default::default(),
            memories: Vec::new(),
            voice_listening: false,
            thinking: String::new(),
            window_id: None,
        };
        app.sync_setting_drafts();
        app
    }

    /// Copy current setting values into the editable draft map.
    fn sync_setting_drafts(&mut self) {
        let s = &self.settings_cache;
        let pairs: [(&str, String); 10] = [
            ("stt_url", s.audio.stt_url.clone().unwrap_or_default()),
            ("tts_url", s.audio.tts_url.clone().unwrap_or_default()),
            ("tts_voice", s.audio.tts_voice.clone().unwrap_or_default()),
            ("microphone", s.audio.microphone.clone().unwrap_or_default()),
            ("capture_hz", s.vision.capture_hz.to_string()),
            ("image_quality", s.vision.image_quality.to_string()),
            ("max_width", s.vision.max_width.to_string()),
            ("max_actions", s.agent.max_actions.to_string()),
            ("max_seconds", s.agent.max_seconds.to_string()),
            (
                "firecrawl_url",
                s.firecrawl.base_url.clone().unwrap_or_default(),
            ),
        ];
        for (k, v) in pairs {
            self.setting_drafts.insert(k.to_string(), v);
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
                let mark = if success { "done" } else { "failed" };
                self.push_message(MessageRole::Action, format!("{mark}: {label} — {detail}"));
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
            }
            AgentEvent::PreviewFrame { jpeg_b64, .. } => {
                if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(&jpeg_b64) {
                    self.preview = Some((image::Handle::from_bytes(bytes), 0, 0));
                }
            }
            AgentEvent::Error(e) => {
                self.push_message(MessageRole::System, format!("Error: {e}"));
            }
            AgentEvent::AskUser { question } => {
                self.push_message(MessageRole::Assistant, question);
            }
        }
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

    /// Push-to-talk: first press starts recording, second press stops,
    /// transcribes and sends the result as an instruction.
    fn toggle_voice(&mut self) -> Task<Message> {
        if self.voice_listening {
            self.voice_listening = false;
            let core = self.core.clone();
            return Task::perform(
                async move {
                    match core.voice_stop() {
                        Ok(clip) if !clip.samples.is_empty() => {
                            match core.voice_transcribe(&clip).await {
                                Ok(t) => Message::VoiceTranscript(Ok(t)),
                                Err(e) => Message::VoiceTranscript(Err(e.to_string())),
                            }
                        }
                        Ok(_) => Message::VoiceTranscript(Err("no audio captured".into())),
                        Err(e) => Message::VoiceTranscript(Err(e.to_string())),
                    }
                },
                |m| m,
            );
        }
        match self.core.voice_start() {
            Ok(()) => {
                self.voice_listening = true;
                self.push_message(
                    MessageRole::System,
                    "Listening… press the mic again to send.".into(),
                );
            }
            Err(e) => {
                self.push_message(MessageRole::System, format!("Voice unavailable: {e}"));
            }
        }
        Task::none()
    }

    fn apply_setting(&mut self, key: &str, value: &str) {
        let non_empty = |v: &str| {
            let t = v.trim();
            if t.is_empty() {
                None
            } else {
                Some(t.to_string())
            }
        };
        let key = key.to_string();
        let value = value.to_string();
        self.core.update_settings(move |s| match key.as_str() {
            "stt_url" => s.audio.stt_url = non_empty(&value),
            "tts_url" => s.audio.tts_url = non_empty(&value),
            "tts_voice" => s.audio.tts_voice = non_empty(&value),
            "microphone" => s.audio.microphone = non_empty(&value),
            "capture_hz" => {
                if let Ok(v) = value.parse::<f32>() {
                    s.vision.capture_hz = v.clamp(0.1, 10.0);
                }
            }
            "image_quality" => {
                if let Ok(v) = value.parse::<u8>() {
                    s.vision.image_quality = v.clamp(1, 100);
                }
            }
            "max_width" => {
                if let Ok(v) = value.parse::<u32>() {
                    s.vision.max_width = v.clamp(320, 7680);
                }
            }
            "max_actions" => {
                if let Ok(v) = value.parse::<u32>() {
                    s.agent.max_actions = v.clamp(1, 10_000);
                }
            }
            "max_seconds" => {
                if let Ok(v) = value.parse::<u64>() {
                    s.agent.max_seconds = v.clamp(10, 86_400);
                }
            }
            "firecrawl_url" => s.firecrawl.base_url = non_empty(&value),
            _ => {}
        });
    }

    fn status_color(&self) -> iced::Color {
        match self.status {
            AgentStatus::Idle => DIM,
            AgentStatus::Running => iced::Color::from_rgb(0.2, 0.8, 0.5),
            AgentStatus::WaitingApproval => WARN,
            AgentStatus::UserInControl => iced::Color::from_rgb(0.4, 0.6, 1.0),
            AgentStatus::ResumePending | AgentStatus::Paused => WARN,
            AgentStatus::Error => DANGER,
        }
    }

    // ================= views =================

    fn status_dot(&self, size: f32) -> Element<'_, Message> {
        let c = self.status_color();
        container(Space::new(Length::Fixed(size), Length::Fixed(size)))
            .style(move |_| container::Style {
                background: Some(iced::Background::Color(c)),
                border: iced::Border {
                    radius: (size / 2.0).into(),
                    ..Default::default()
                },
                ..Default::default()
            })
            .into()
    }

    fn sidebar_view(&self) -> Element<'_, Message> {
        let nav_item = |tab: Tab, ic: &'static str, label: &'static str| -> Element<'_, Message> {
            let active = self.tab == tab;
            let fg = if active { TEXT } else { DIM };
            let bg = if active {
                HOVER
            } else {
                iced::Color::TRANSPARENT
            };
            button(
                row![
                    icon(ic, 16.0, fg),
                    Space::new(Length::Fixed(10.0), Length::Shrink),
                    text(label.to_string()).size(13).color(fg),
                ]
                .align_y(Alignment::Center),
            )
            .on_press(Message::Navigate(tab))
            .padding([8.0, 10.0])
            .width(Fill)
            .style(move |_, status| {
                let bg = match status {
                    button::Status::Hovered | button::Status::Pressed => HOVER,
                    _ => bg,
                };
                button::Style {
                    background: Some(iced::Background::Color(bg)),
                    text_color: TEXT,
                    border: iced::Border {
                        radius: 8.0.into(),
                        ..Default::default()
                    },
                    shadow: iced::Shadow::default(),
                }
            })
            .into()
        };

        let side = column![
            row![
                icon("sparkles", 18.0, ACCENT),
                Space::new(Length::Fixed(8.0), Length::Shrink),
                text("OpenDive".to_string()).size(15).color(TEXT),
            ]
            .align_y(Alignment::Center)
            .padding([4.0, 8.0]),
            Space::new(Length::Shrink, Length::Fixed(10.0)),
            button(
                row![
                    icon("plus", 15.0, DIM),
                    Space::new(Length::Fixed(10.0), Length::Shrink),
                    text("New chat".to_string()).size(13).color(TEXT),
                ]
                .align_y(Alignment::Center),
            )
            .on_press(Message::NewChat)
            .padding([8.0, 10.0])
            .width(Fill)
            .style(move |_, status| {
                let bg = match status {
                    button::Status::Hovered | button::Status::Pressed => HOVER,
                    _ => CARD,
                };
                button::Style {
                    background: Some(iced::Background::Color(bg)),
                    text_color: TEXT,
                    border: iced::Border {
                        radius: 8.0.into(),
                        ..Default::default()
                    },
                    shadow: iced::Shadow::default(),
                }
            }),
            Space::new(Length::Shrink, Length::Fixed(14.0)),
            nav_item(Tab::Chat, "message-square", "Chat"),
            nav_item(Tab::History, "history", "History"),
            nav_item(Tab::Settings, "settings", "Settings"),
            Space::new(Fill, Length::Shrink),
            container(
                column![
                    row![
                        self.status_dot(8.0),
                        Space::new(Length::Fixed(8.0), Length::Shrink),
                        text(self.status.label().to_string()).size(12).color(DIM),
                    ]
                    .align_y(Alignment::Center),
                    Space::new(Length::Shrink, Length::Fixed(4.0)),
                    text(self.agent_model_label()).size(11).color(FAINT),
                ]
                .spacing(0),
            )
            .padding([10.0, 12.0]),
        ]
        .spacing(2)
        .width(Fill)
        .height(Fill);

        container(side)
            .width(Length::Fixed(230.0))
            .height(Fill)
            .padding([14.0, 10.0])
            .style(|_| container::Style {
                background: Some(iced::Background::Color(SIDEBAR)),
                ..Default::default()
            })
            .into()
    }

    fn agent_model_label(&self) -> String {
        self.settings_cache
            .roles
            .agent
            .clone()
            .or_else(|| {
                self.settings_cache
                    .providers
                    .iter()
                    .find(|p| p.enabled)
                    .map(|p| format!("{} (auto)", p.name))
            })
            .unwrap_or_else(|| "No model configured".into())
    }

    fn chat_view(&self) -> Element<'_, Message> {
        let mut list = column![].spacing(14).width(Fill).padding([8.0, 4.0]);
        for msg in &self.messages {
            list = list.push(self.message_row(msg));
        }
        if !self.thinking.is_empty() && self.status == AgentStatus::Running {
            list = list.push(
                row![
                    icon("sparkles", 14.0, DIM),
                    Space::new(Length::Fixed(8.0), Length::Shrink),
                    text(format!(
                        "Thinking… {}",
                        &self.thinking[self.thinking.len().saturating_sub(120)..]
                    ))
                    .size(12)
                    .color(DIM),
                ]
                .align_y(Alignment::Center),
            );
        }

        let running = matches!(
            self.status,
            AgentStatus::Running | AgentStatus::WaitingApproval | AgentStatus::UserInControl
        );
        let action_btn = if running {
            button(icon("square", 15.0, iced::Color::WHITE))
                .on_press(Message::StopTask)
                .padding(10.0)
                .style(move |_, status| {
                    let bg = match status {
                        button::Status::Hovered | button::Status::Pressed => {
                            iced::Color::from_rgb(0.95, 0.35, 0.35)
                        }
                        _ => DANGER,
                    };
                    button::Style {
                        background: Some(iced::Background::Color(bg)),
                        text_color: iced::Color::WHITE,
                        border: iced::Border {
                            radius: 999.0.into(),
                            ..Default::default()
                        },
                        shadow: iced::Shadow::default(),
                    }
                })
        } else {
            button(icon("arrow-up", 17.0, iced::Color::BLACK))
                .on_press(Message::SendInstruction)
                .padding(9.0)
                .style(move |_, status| {
                    let bg = match status {
                        button::Status::Hovered | button::Status::Pressed => {
                            iced::Color::from_rgb(0.85, 0.85, 0.87)
                        }
                        _ => iced::Color::from_rgb(0.90, 0.90, 0.92),
                    };
                    button::Style {
                        background: Some(iced::Background::Color(bg)),
                        text_color: iced::Color::BLACK,
                        border: iced::Border {
                            radius: 999.0.into(),
                            ..Default::default()
                        },
                        shadow: iced::Shadow::default(),
                    }
                })
        };

        let listening = self.voice_listening;
        let mic_btn = button(icon(
            "mic",
            16.0,
            if listening { iced::Color::WHITE } else { DIM },
        ))
        .on_press(Message::ToggleVoice)
        .padding(10.0)
        .style(move |_, status| {
            let (bg, fg) = if listening {
                (
                    match status {
                        button::Status::Hovered | button::Status::Pressed => {
                            iced::Color::from_rgb(0.55, 0.15, 0.15)
                        }
                        _ => iced::Color::from_rgb(0.30, 0.08, 0.08),
                    },
                    iced::Color::WHITE,
                )
            } else {
                (
                    match status {
                        button::Status::Hovered | button::Status::Pressed => HOVER,
                        _ => iced::Color::TRANSPARENT,
                    },
                    DIM,
                )
            };
            button::Style {
                background: Some(iced::Background::Color(bg)),
                text_color: fg,
                border: iced::Border {
                    radius: 999.0.into(),
                    color: if listening {
                        DANGER
                    } else {
                        iced::Color::TRANSPARENT
                    },
                    width: if listening { 1.0 } else { 0.0 },
                },
                shadow: iced::Shadow::default(),
            }
        });

        let composer = container(
            row![
                text_input("Message OpenDive…", &self.input)
                    .on_input(Message::InputChanged)
                    .on_submit(Message::SendInstruction)
                    .padding([12.0, 6.0])
                    .size(14.0)
                    .width(Fill)
                    .style(bare_input_style),
                mic_btn,
                action_btn,
            ]
            .spacing(4)
            .align_y(Alignment::Center),
        )
        .padding([6.0, 8.0])
        .style(|_| container::Style {
            background: Some(iced::Background::Color(INPUT_BG)),
            border: iced::Border {
                color: BORDER,
                width: 1.0,
                radius: 18.0.into(),
            },
            ..Default::default()
        })
        .width(Fill);

        column![
            self.approval_banner(),
            self.takeover_banner(),
            container(scrollable(list).height(Fill))
                .padding([8.0, 16.0])
                .width(Fill),
            container(composer).padding(iced::Padding {
                top: 8.0,
                right: 16.0,
                bottom: 14.0,
                left: 16.0
            }),
        ]
        .height(Fill)
        .into()
    }

    fn message_row(&self, msg: &ChatMessage) -> Element<'_, Message> {
        match msg.role {
            MessageRole::User => {
                let bubble = container(text(msg.content.clone()).size(14.0).color(TEXT))
                    .padding([10.0, 14.0])
                    .style(|_| container::Style {
                        background: Some(iced::Background::Color(iced::Color::from_rgb(
                            0.16, 0.16, 0.19,
                        ))),
                        border: iced::Border {
                            radius: 16.0.into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    })
                    .width(Length::Fixed(560.0));
                row![Space::new(Fill, Length::Shrink), bubble]
                    .width(Fill)
                    .into()
            }
            MessageRole::Assistant => column![
                row![
                    icon("sparkles", 14.0, DIM),
                    Space::new(Length::Fixed(8.0), Length::Shrink),
                    text("OpenDive".to_string()).size(12.0).color(DIM),
                ]
                .align_y(Alignment::Center),
                text(msg.content.clone()).size(14.0).color(TEXT).width(Fill),
            ]
            .spacing(4)
            .into(),
            MessageRole::System | MessageRole::Action => {
                let (ic, c) = if msg.content.starts_with("Error") {
                    ("circle-alert", DANGER)
                } else if msg.content.starts_with("failed") {
                    ("circle-alert", WARN)
                } else {
                    ("circle-check", DIM)
                };
                row![
                    icon(ic, 13.0, c),
                    Space::new(Length::Fixed(8.0), Length::Shrink),
                    text(msg.content.clone()).size(12.0).color(DIM),
                ]
                .align_y(Alignment::Center)
                .into()
            }
        }
    }

    fn approval_banner(&self) -> Element<'_, Message> {
        if let Some((id, label, reason, consequence)) = &self.pending_approval {
            let id = id.clone();
            container(
                column![
                    row![
                        icon("shield", 16.0, WARN),
                        Space::new(Length::Fixed(8.0), Length::Shrink),
                        text("Approval required".to_string()).size(14.0).color(TEXT),
                    ]
                    .align_y(Alignment::Center),
                    hint(format!("Action: {label}")),
                    hint(format!("Reason: {reason}")),
                    hint(format!("Consequence: {consequence}")),
                    row![
                        primary_btn(
                            text("Approve".to_string()).size(13.0),
                            Message::ApprovalRespond {
                                id: id.clone(),
                                approved: true
                            },
                        ),
                        danger_btn(
                            text("Reject".to_string()).size(13.0),
                            Message::ApprovalRespond {
                                id,
                                approved: false
                            },
                        ),
                    ]
                    .spacing(8),
                ]
                .spacing(6),
            )
            .padding(14.0)
            .style(|_| container::Style {
                background: Some(iced::Background::Color(iced::Color::from_rgb(
                    0.20, 0.14, 0.04,
                ))),
                border: iced::Border {
                    color: WARN,
                    width: 1.0,
                    radius: 12.0.into(),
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
                    row![
                        icon("hand", 16.0, iced::Color::from_rgb(0.4, 0.6, 1.0)),
                        Space::new(Length::Fixed(8.0), Length::Shrink),
                        text("Takeover requested".to_string())
                            .size(14.0)
                            .color(TEXT),
                    ]
                    .align_y(Alignment::Center),
                    hint(format!("Reason: {reason}")),
                    hint("OpenDive is paused. Complete the step, then Resume."),
                    row![
                        primary_btn(
                            text("I've taken over".to_string()).size(13.0),
                            Message::TakeoverAccept,
                        ),
                        ghost_btn(
                            text("Resume agent".to_string()).size(13.0),
                            Message::TakeoverFinished,
                            14.0,
                            8.0,
                        ),
                        ghost_btn(
                            text("Resume".to_string()).size(13.0),
                            Message::TakeoverResume,
                            14.0,
                            8.0,
                        ),
                        danger_btn(
                            text("Cancel".to_string()).size(13.0),
                            Message::TakeoverCancel
                        ),
                    ]
                    .spacing(8),
                ]
                .spacing(6),
            )
            .padding(14.0)
            .style(|_| container::Style {
                background: Some(iced::Background::Color(iced::Color::from_rgb(
                    0.07, 0.12, 0.22,
                ))),
                border: iced::Border {
                    color: iced::Color::from_rgb(0.3, 0.45, 0.8),
                    width: 1.0,
                    radius: 12.0.into(),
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
        let mut col = column![row![
            icon("eye", 14.0, DIM),
            Space::new(Length::Fixed(8.0), Length::Shrink),
            text("Live preview".to_string()).size(13.0).color(TEXT),
            Space::new(Fill, Length::Shrink),
            ghost_btn(
                row![
                    icon("image", 13.0, DIM),
                    Space::new(Length::Fixed(6.0), Length::Shrink),
                    text("Refresh".to_string()).size(12.0).color(DIM),
                ]
                .align_y(Alignment::Center),
                Message::RefreshPreview,
                8.0,
                4.0,
            ),
            ghost_btn(
                row![
                    icon("x", 13.0, DIM),
                    Space::new(Length::Fixed(6.0), Length::Shrink),
                    text("Clear overlay".to_string()).size(12.0).color(DIM),
                ]
                .align_y(Alignment::Center),
                Message::ClearOverlay,
                8.0,
                4.0,
            ),
        ]
        .align_y(Alignment::Center),]
        .spacing(10);
        if let Some((handle, _, _)) = &self.preview {
            col = col.push(
                container(image::Image::new(handle.clone()).width(Fill)).style(|_| {
                    container::Style {
                        border: iced::Border {
                            width: 1.0,
                            color: BORDER,
                            radius: 10.0.into(),
                        },
                        ..Default::default()
                    }
                }),
            );
        } else {
            col = col.push(
                container(
                    column![
                        icon("image", 28.0, FAINT),
                        Space::new(Length::Shrink, Length::Fixed(8.0)),
                        text("No preview yet".to_string()).size(13.0).color(DIM),
                        text("Start a task or press Refresh to capture the screen.".to_string())
                            .size(11.0)
                            .color(FAINT),
                    ]
                    .align_x(Alignment::Center),
                )
                .padding(30.0),
            );
        }
        col.into()
    }

    fn header_view(&self) -> Element<'_, Message> {
        let show_preview = self.settings_cache.ui.show_preview;
        let running = matches!(
            self.status,
            AgentStatus::Running | AgentStatus::WaitingApproval | AgentStatus::UserInControl
        );
        row![
            text(if running {
                "Working…".to_string()
            } else {
                "Ready".to_string()
            })
            .size(13.0)
            .color(if running { TEXT } else { DIM }),
            Space::new(Fill, Length::Shrink),
            ghost_btn(
                icon("panel-right", 15.0, if show_preview { TEXT } else { FAINT }),
                Message::TogglePreviewPane,
                8.0,
                6.0,
            ),
        ]
        .align_y(Alignment::Center)
        .padding([10.0, 16.0])
        .into()
    }

    fn history_view(&self) -> Element<'_, Message> {
        let mut list = column![].spacing(4).width(Fill);
        if self.history_tasks.is_empty() {
            list = list.push(
                container(
                    column![
                        icon("history", 26.0, FAINT),
                        Space::new(Length::Shrink, Length::Fixed(8.0)),
                        text("No tasks yet".to_string()).size(14.0).color(DIM),
                        text("Tasks you run will appear here.".to_string())
                            .size(12.0)
                            .color(FAINT),
                    ]
                    .align_x(Alignment::Center),
                )
                .padding(40.0),
            );
        }
        for t in &self.history_tasks {
            let id = t.id.clone();
            let item = container(
                row![
                    column![
                        text(t.title.clone()).size(13.0).color(TEXT),
                        text(format!(
                            "{} • {} actions • {}",
                            t.status, t.action_count, t.created_at
                        ))
                        .size(11.0)
                        .color(FAINT),
                    ]
                    .width(Fill),
                    ghost_btn(
                        icon("chevron-right", 15.0, DIM),
                        Message::SelectTask(id.clone()),
                        8.0,
                        6.0,
                    ),
                    ghost_btn(icon("trash", 14.0, DIM), Message::DeleteTask(id), 8.0, 6.0),
                ]
                .align_y(Alignment::Center)
                .padding([8.0, 10.0]),
            )
            .style(|_| container::Style {
                background: Some(iced::Background::Color(iced::Color::TRANSPARENT)),
                border: iced::Border {
                    radius: 8.0.into(),
                    ..Default::default()
                },
                ..Default::default()
            });
            list = list.push(item);
        }
        column![
            row![
                section_title("Task history"),
                Space::new(Fill, Length::Shrink),
                ghost_btn(
                    row![
                        icon("image", 13.0, DIM),
                        Space::new(Length::Fixed(6.0), Length::Shrink),
                        text("Refresh".to_string()).size(12.0).color(DIM),
                    ]
                    .align_y(Alignment::Center),
                    Message::RefreshHistory,
                    10.0,
                    6.0,
                ),
                ghost_btn(
                    row![
                        icon("trash", 13.0, DANGER),
                        Space::new(Length::Fixed(6.0), Length::Shrink),
                        text("Clear all".to_string()).size(12.0).color(DANGER),
                    ]
                    .align_y(Alignment::Center),
                    Message::ClearHistory,
                    10.0,
                    6.0,
                ),
            ]
            .align_y(Alignment::Center),
            scrollable(list).height(Fill),
        ]
        .spacing(12)
        .height(Fill)
        .into()
    }

    fn task_detail_view(&self) -> Element<'_, Message> {
        let mut list = column![].spacing(6);
        for a in &self.selected_task_actions {
            list = list.push(
                row![
                    text(format!("{}.", a.seq)).size(12.0).color(FAINT),
                    text(format!("{} → {}", a.action_label, a.result))
                        .size(12.0)
                        .color(TEXT),
                ]
                .spacing(6),
            );
        }
        column![
            ghost_btn(
                row![
                    icon("chevron-right", 14.0, DIM),
                    Space::new(Length::Fixed(4.0), Length::Shrink),
                    text("Back".to_string()).size(13.0).color(TEXT),
                ]
                .align_y(Alignment::Center),
                Message::BackToChat,
                10.0,
                6.0,
            ),
            scrollable(list).height(Fill),
        ]
        .spacing(12)
        .height(Fill)
        .into()
    }

    // ---------- settings ----------

    fn settings_view(&self) -> Element<'_, Message> {
        let mut page = column![].spacing(18).width(Fill);

        page = page.push(section_title("Providers"));
        page = page.push(hint(
            "Local inference servers. Ollama and LM Studio are enabled by default.",
        ));
        for p in &self.settings_cache.providers {
            page = page.push(self.provider_card(p));
        }
        page = page.push(row![ghost_btn(
            row![
                icon("search", 13.0, DIM),
                Space::new(Length::Fixed(6.0), Length::Shrink),
                text("Discover models".to_string()).size(12.0).color(TEXT),
            ]
            .align_y(Alignment::Center),
            Message::DiscoverModels,
            10.0,
            7.0,
        )]);

        page = page.push(section_title("Models"));
        page = page.push(self.roles_view());
        page = page.push(self.models_view());

        page = page.push(section_title("Voice"));
        page = page.push(self.voice_settings_view());

        page = page.push(section_title("Vision"));
        page = page.push(self.vision_settings_view());

        page = page.push(section_title("Privacy & limits"));
        page = page.push(self.privacy_view());

        page = page.push(section_title("Shortcuts"));
        let sc = &self.settings_cache.shortcuts;
        page = page.push(
            container(
                column![
                    shortcut_row("Quick input", &sc.quick_input),
                    shortcut_row("Voice toggle", &sc.voice_toggle),
                    shortcut_row("Stop task", &sc.stop_task),
                    shortcut_row("Open window", &sc.open_window),
                ]
                .spacing(6),
            )
            .padding(12.0)
            .style(|_| card_style()),
        );

        page = page.push(section_title("Web research (Firecrawl)"));
        page = page.push(self.firecrawl_view());

        page = page.push(
            row![
                container(section_title("Pending memories")).width(Fill),
                ghost_btn(
                    row![
                        icon("search", 13.0, DIM),
                        Space::new(Length::Fixed(6.0), Length::Shrink),
                        text("Refresh".to_string()).size(12.0).color(DIM),
                    ]
                    .align_y(Alignment::Center),
                    Message::RefreshMemories,
                    8.0,
                    5.0,
                ),
            ]
            .align_y(Alignment::Center),
        );
        if self.memories.is_empty() {
            page = page.push(hint("No memories awaiting approval."));
        }
        for m in &self.memories {
            let mid = m.id.clone();
            page = page.push(
                row![
                    column![
                        text(m.content.clone()).size(13.0).color(TEXT).width(Fill),
                        text(format!("category: {}", m.category))
                            .size(11.0)
                            .color(FAINT),
                    ]
                    .width(Fill),
                    primary_btn(
                        text("Approve".to_string()).size(12.0),
                        Message::ApproveMemory(mid.clone())
                    ),
                    danger_btn(
                        text("Reject".to_string()).size(12.0),
                        Message::RejectMemory(mid)
                    ),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            );
        }

        scrollable(page).height(Fill).into()
    }

    fn provider_card<'a>(&'a self, p: &'a opendive_common::ProviderConfig) -> Element<'a, Message> {
        let pid = p.id.clone();
        let enabled = p.enabled;
        let mut inner = column![
            row![
                icon("cpu", 15.0, if enabled { ACCENT } else { FAINT }),
                Space::new(Length::Fixed(8.0), Length::Shrink),
                text(p.name.clone()).size(14.0).color(TEXT).width(Fill),
                text(if enabled { "enabled" } else { "disabled" })
                    .size(11.0)
                    .color(if enabled { ACCENT } else { FAINT }),
                ghost_btn(
                    text((if enabled { "Disable" } else { "Enable" }).to_string())
                        .size(12.0)
                        .color(DIM),
                    Message::ProviderToggle {
                        provider_id: pid.clone(),
                        enabled: !enabled
                    },
                    10.0,
                    5.0,
                ),
            ]
            .align_y(Alignment::Center),
            hint(format!("{} • {}", p.kind_label(), p.base_url)),
        ]
        .spacing(6);

        let test_btn = ghost_btn(
            row![
                icon("zap", 13.0, DIM),
                Space::new(Length::Fixed(6.0), Length::Shrink),
                text("Test connection".to_string()).size(12.0).color(DIM),
            ]
            .align_y(Alignment::Center),
            Message::TestProvider(pid.clone()),
            10.0,
            6.0,
        );

        if p.requires_key {
            let draft = self
                .key_drafts
                .get(&pid)
                .map(String::as_str)
                .unwrap_or("")
                .to_string();
            let pid_in = pid.clone();
            inner = inner.push(
                row![
                    text_input("API key", &draft)
                        .on_input(move |v| Message::ProviderKeyInput {
                            provider_id: pid_in.clone(),
                            key: v,
                        })
                        .secure(true)
                        .size(12.0)
                        .padding(8.0)
                        .width(Fill)
                        .style(input_style),
                    ghost_btn(
                        text("Save".to_string()).size(12.0).color(TEXT),
                        Message::SaveProviderKey {
                            provider_id: pid.clone()
                        },
                        12.0,
                        6.0,
                    ),
                    test_btn,
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            );
        } else {
            inner = inner.push(row![test_btn].spacing(8));
        }

        if let Some(res) = self.test_results.get(&pid) {
            let ok = res.starts_with('✓');
            inner = inner.push(
                row![
                    icon(
                        if ok { "circle-check" } else { "circle-alert" },
                        13.0,
                        if ok { ACCENT } else { DANGER },
                    ),
                    Space::new(Length::Fixed(6.0), Length::Shrink),
                    text(res.trim_start_matches(['✓', '✗', ' ']).to_string())
                        .size(11.0)
                        .color(if ok { ACCENT } else { DANGER }),
                ]
                .align_y(Alignment::Center),
            );
        }
        container(inner)
            .padding(14.0)
            .style(|_| card_style())
            .into()
    }

    fn roles_view(&self) -> Element<'_, Message> {
        let mut col = column![].spacing(8);
        for (role, label) in [
            ("agent", "Agent (planning + actions)"),
            ("vision", "Vision (screenshots)"),
            ("voice", "Voice"),
            ("fast", "Fast (classification)"),
        ] {
            let saved: &str = match role {
                "agent" => self.settings_cache.roles.agent.as_deref().unwrap_or(""),
                "vision" => self.settings_cache.roles.vision.as_deref().unwrap_or(""),
                "voice" => self.settings_cache.roles.voice.as_deref().unwrap_or(""),
                "fast" => self.settings_cache.roles.fast.as_deref().unwrap_or(""),
                _ => "",
            };
            let role_owned = role.to_string();
            let display: &str = self
                .role_inputs
                .get(&role_owned)
                .map(String::as_str)
                .unwrap_or(saved);
            let ro = role_owned.clone();
            let set_value = display.to_string();
            col = col.push(
                row![
                    text(label.to_string())
                        .size(13.0)
                        .color(TEXT)
                        .width(Length::Fixed(210.0)),
                    text_input("provider:model (empty = auto)", display)
                        .on_input(move |v| Message::RoleInputChanged {
                            role: ro.clone(),
                            value: v
                        })
                        .size(12.0)
                        .padding(8.0)
                        .width(Fill)
                        .style(input_style),
                    ghost_btn(
                        text("Set".to_string()).size(12.0).color(TEXT),
                        Message::SetRole {
                            role: role_owned.clone(),
                            value: set_value
                        },
                        12.0,
                        6.0,
                    ),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            );
        }
        col.into()
    }

    fn models_view(&self) -> Element<'_, Message> {
        let models = self.core.providers.registry.all();
        if models.is_empty() {
            return hint(
                "No models discovered yet — make sure Ollama or LM Studio is running, then press Discover models.",
            )
            .into();
        }
        let mut col = column![].spacing(4);
        for m in models.iter().take(30) {
            let value = format!("{}:{}", m.provider_id, m.id);
            let caps = [
                m.capabilities.vision.then_some("vision"),
                m.capabilities.tool_calling.then_some("tools"),
                m.capabilities.reasoning.then_some("reasoning"),
            ]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" • ");
            col = col.push(
                row![
                    icon("cpu", 13.0, DIM),
                    Space::new(Length::Fixed(8.0), Length::Shrink),
                    text(m.id.clone()).size(12.0).color(TEXT).width(Fill),
                    if caps.is_empty() {
                        hint("")
                    } else {
                        text(caps).size(10.0).color(FAINT).into()
                    },
                    ghost_btn(
                        text("Agent".to_string()).size(10.0).color(DIM),
                        Message::PickModel {
                            role: "agent".into(),
                            value: value.clone()
                        },
                        8.0,
                        3.0,
                    ),
                    ghost_btn(
                        text("Vision".to_string()).size(10.0).color(DIM),
                        Message::PickModel {
                            role: "vision".into(),
                            value: value.clone()
                        },
                        8.0,
                        3.0,
                    ),
                    ghost_btn(
                        text("Fast".to_string()).size(10.0).color(DIM),
                        Message::PickModel {
                            role: "fast".into(),
                            value
                        },
                        8.0,
                        3.0,
                    ),
                ]
                .spacing(6)
                .align_y(Alignment::Center)
                .padding([5.0, 8.0]),
            );
        }
        col.into()
    }

    fn voice_settings_view(&self) -> Element<'_, Message> {
        let s = &self.settings_cache;
        column![
            self.toggle_row(
                "Enable voice input",
                "Push-to-talk with the mic button or voice hotkey",
                s.audio.voice_enabled,
                Message::Toggle(Toggle::VoiceEnabled),
            ),
            self.toggle_row(
                "Continuous listening",
                "Keep listening without push-to-talk (experimental)",
                s.audio.continuous_listening,
                Message::Toggle(Toggle::ContinuousListening),
            ),
            self.toggle_row(
                "Speak responses",
                "Read assistant replies aloud via TTS",
                s.audio.speak_responses,
                Message::Toggle(Toggle::SpeakResponses),
            ),
            self.setting_input("STT endpoint", "OpenAI-compatible /v1 base URL (e.g. http://localhost:8080/v1 or http://localhost:11434/v1)", "stt_url"),
            self.setting_input("TTS endpoint", "OpenAI-compatible /v1 base URL for speech synthesis", "tts_url"),
            self.setting_input("TTS voice", "Voice name (e.g. alloy, or a Kokoro voice)", "tts_voice"),
            self.setting_input("Microphone", "Input device name substring (empty = system default)", "microphone"),
        ]
        .spacing(10)
        .into()
    }

    fn vision_settings_view(&self) -> Element<'_, Message> {
        let s = &self.settings_cache;
        column![
            self.toggle_row(
                "Change detection",
                "Only send frames that differ from the previous capture",
                s.vision.change_detection,
                Message::Toggle(Toggle::ChangeDetection),
            ),
            self.toggle_row(
                "Privacy pause (vision)",
                "Stop capturing the screen entirely",
                s.vision.paused,
                Message::Toggle(Toggle::VisionPaused),
            ),
            self.setting_input(
                "Capture rate (Hz)",
                "0.1 – 10 frames per second sent to the model",
                "capture_hz"
            ),
            self.setting_input(
                "Image quality",
                "JPEG quality 1–100 for frames sent to the model",
                "image_quality"
            ),
            self.setting_input(
                "Max frame width",
                "Downscale frames wider than this many pixels",
                "max_width"
            ),
        ]
        .spacing(10)
        .into()
    }

    fn privacy_view(&self) -> Element<'_, Message> {
        let s = &self.settings_cache;
        column![
            self.toggle_row(
                "Privacy pause (agent)",
                "Agent may not capture the screen or control the computer",
                s.privacy_paused,
                Message::Toggle(Toggle::PrivacyPaused),
            ),
            self.setting_input(
                "Max actions per task",
                "Hard limit on actions before the task is stopped",
                "max_actions"
            ),
            self.setting_input(
                "Max task duration (s)",
                "Wall-clock limit per task",
                "max_seconds"
            ),
        ]
        .spacing(10)
        .into()
    }

    fn firecrawl_view(&self) -> Element<'_, Message> {
        let s = &self.settings_cache;
        let draft = self
            .key_drafts
            .get("firecrawl")
            .map(String::as_str)
            .unwrap_or("")
            .to_string();
        column![
            self.toggle_row(
                "Enable Firecrawl",
                "Let the agent search and scrape the web",
                s.firecrawl.enabled,
                Message::Toggle(Toggle::FirecrawlEnabled),
            ),
            self.setting_input(
                "Firecrawl endpoint",
                "Leave empty for https://api.firecrawl.dev",
                "firecrawl_url"
            ),
            row![
                text_input("Firecrawl API key", &draft)
                    .on_input(Message::FirecrawlKeyInput)
                    .secure(true)
                    .size(12.0)
                    .padding(8.0)
                    .width(Fill)
                    .style(input_style),
                ghost_btn(
                    text("Save".to_string()).size(12.0).color(TEXT),
                    Message::SaveFirecrawlKey,
                    12.0,
                    6.0,
                ),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        ]
        .spacing(10)
        .into()
    }

    /// A labelled text field backed by `setting_drafts` (live-applied).
    fn setting_input<'a>(
        &'a self,
        label: &'static str,
        desc: &'static str,
        key: &'static str,
    ) -> Element<'a, Message> {
        let value = self
            .setting_drafts
            .get(key)
            .map(String::as_str)
            .unwrap_or("");
        let key_in = key;
        column![
            row![
                text(label.to_string())
                    .size(13.0)
                    .color(TEXT)
                    .width(Length::Fixed(170.0)),
                text_input("", value)
                    .on_input(move |v| Message::SettingInput {
                        key: key_in.to_string(),
                        value: v,
                    })
                    .size(12.0)
                    .padding(8.0)
                    .width(Fill)
                    .style(input_style),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
            hint(desc.to_string()),
        ]
        .spacing(4)
        .into()
    }

    fn toggle_row(
        &self,
        label: &'static str,
        desc: &'static str,
        on: bool,
        msg: Message,
    ) -> Element<'_, Message> {
        let track = if on { ACCENT } else { HOVER };
        button(
            row![
                column![
                    text(label.to_string()).size(13.0).color(TEXT),
                    text(desc.to_string()).size(11.0).color(FAINT),
                ]
                .width(Fill),
                // switch visual
                container(Space::new(Length::Fixed(34.0), Length::Fixed(20.0))).style(move |_| {
                    container::Style {
                        background: Some(iced::Background::Color(track)),
                        border: iced::Border {
                            radius: 999.0.into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    }
                }),
            ]
            .spacing(12)
            .align_y(Alignment::Center),
        )
        .on_press(msg)
        .padding([8.0, 12.0])
        .width(Fill)
        .style(move |_, status| button::Style {
            background: Some(iced::Background::Color(match status {
                button::Status::Hovered | button::Status::Pressed => HOVER,
                _ => CARD,
            })),
            text_color: TEXT,
            border: iced::Border {
                color: BORDER,
                width: 1.0,
                radius: 10.0.into(),
            },
            shadow: iced::Shadow::default(),
        })
        .into()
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

fn shortcut_row<'a>(label: &'a str, value: &'a str) -> Element<'a, Message> {
    row![
        text(label.to_string())
            .size(12.0)
            .color(DIM)
            .width(Length::Fixed(120.0)),
        text(value.to_string()).size(12.0).color(TEXT),
    ]
    .into()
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
                    self.sync_setting_drafts();
                }
            }
            Message::NewChat => {
                self.messages.clear();
                self.thinking.clear();
                self.tab = Tab::Chat;
            }
            Message::TogglePreviewPane => {
                let cur = self.settings_cache.ui.show_preview;
                self.core.update_settings(|s| s.ui.show_preview = !cur);
            }
            Message::RefreshPreview => {
                if let Ok(Some(frame)) = self.core.vision.capture_fresh() {
                    if let Ok(bytes) =
                        base64::engine::general_purpose::STANDARD.decode(&frame.jpeg_b64)
                    {
                        self.preview =
                            Some((image::Handle::from_bytes(bytes), frame.width, frame.height));
                    }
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
            }
            Message::BackToChat => {
                self.selected_task_actions.clear();
                self.tab = Tab::Chat;
            }
            Message::ProviderKeyInput { provider_id, key } => {
                self.key_drafts.insert(provider_id, key);
            }
            Message::SaveProviderKey { provider_id } => {
                if let Some(key) = self.key_drafts.get(&provider_id).cloned() {
                    if !key.trim().is_empty() {
                        match self.core.set_provider_key(&provider_id, &key) {
                            Ok(()) => {
                                self.test_results
                                    .insert(provider_id.clone(), "key saved".into());
                                self.key_drafts.remove(&provider_id);
                            }
                            Err(e) => {
                                self.test_results
                                    .insert(provider_id.clone(), format!("save failed: {e}"));
                            }
                        }
                    }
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
                let providers = self.core.providers.clone();
                let handle = self.core.tokio_handle.clone();
                return Task::perform(
                    async move {
                        let (tx, rx) = tokio::sync::oneshot::channel();
                        handle.spawn(async move {
                            let _ = providers.discover_models().await;
                            let _ = tx.send(());
                        });
                        let _ = rx.await;
                        Message::Tick
                    },
                    |m| m,
                );
            }
            Message::TestProvider(pid) => {
                let providers = self.core.providers.clone();
                let handle = self.core.tokio_handle.clone();
                let pid2 = pid.clone();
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
                let providers = self.core.providers.clone();
                let handle = self.core.tokio_handle.clone();
                return Task::perform(
                    async move {
                        let (tx, rx) = tokio::sync::oneshot::channel();
                        handle.spawn(async move {
                            let _ = providers.discover_models().await;
                            let _ = tx.send(());
                        });
                        let _ = rx.await;
                        Message::Tick
                    },
                    |m| m,
                );
            }
            Message::SetRole { role, value } => {
                let v = value.trim().to_string();
                self.role_inputs.insert(role.clone(), v.clone());
                self.core.update_settings(|s| {
                    let slot = match role.as_str() {
                        "agent" => &mut s.roles.agent,
                        "vision" => &mut s.roles.vision,
                        "voice" => &mut s.roles.voice,
                        "fast" => &mut s.roles.fast,
                        _ => return,
                    };
                    *slot = if v.is_empty() { None } else { Some(v.clone()) };
                });
            }
            Message::PickModel { role, value } => {
                self.role_inputs.insert(role.clone(), value.clone());
                self.core.update_settings(|s| {
                    let slot = match role.as_str() {
                        "agent" => &mut s.roles.agent,
                        "vision" => &mut s.roles.vision,
                        "voice" => &mut s.roles.voice,
                        "fast" => &mut s.roles.fast,
                        _ => return,
                    };
                    *slot = Some(value.clone());
                });
            }
            Message::RoleInputChanged { role, value } => {
                self.role_inputs.insert(role, value);
            }
            Message::SettingInput { key, value } => {
                self.setting_drafts.insert(key.clone(), value.clone());
                self.apply_setting(&key, &value);
            }
            Message::Toggle(t) => {
                self.core.update_settings(|s| match t {
                    Toggle::VoiceEnabled => s.audio.voice_enabled = !s.audio.voice_enabled,
                    Toggle::ContinuousListening => {
                        s.audio.continuous_listening = !s.audio.continuous_listening
                    }
                    Toggle::SpeakResponses => s.audio.speak_responses = !s.audio.speak_responses,
                    Toggle::PrivacyPaused => s.privacy_paused = !s.privacy_paused,
                    Toggle::VisionPaused => s.vision.paused = !s.vision.paused,
                    Toggle::ChangeDetection => {
                        s.vision.change_detection = !s.vision.change_detection
                    }
                    Toggle::FirecrawlEnabled => s.firecrawl.enabled = !s.firecrawl.enabled,
                });
            }
            Message::FirecrawlKeyInput(key) => {
                self.key_drafts.insert("firecrawl".into(), key);
            }
            Message::SaveFirecrawlKey => {
                if let Some(key) = self.key_drafts.get("firecrawl").cloned() {
                    if !key.trim().is_empty() {
                        let _ = self.core.set_provider_key("firecrawl", &key);
                        self.key_drafts.remove("firecrawl");
                        self.push_message(MessageRole::System, "Firecrawl key saved.".into());
                    }
                }
            }
            Message::ToggleVoice => return self.toggle_voice(),
            Message::VoiceTranscript(Ok(text)) => {
                let text = text.trim().to_string();
                if !text.is_empty() {
                    self.push_message(MessageRole::User, text.clone());
                    self.input = text;
                    self.send_instruction();
                }
            }
            Message::VoiceTranscript(Err(e)) => {
                self.push_message(MessageRole::System, format!("Voice: {e}"));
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
            Message::PlatformEvent(ev) => match ev {
                PlatformEvent::Hotkey(id) => match id.as_str() {
                    opendive_platform::HK_QUICK_INPUT => self.tab = Tab::Chat,
                    opendive_platform::HK_VOICE => return self.toggle_voice(),
                    opendive_platform::HK_STOP => self.core.stop_task(),
                    opendive_platform::HK_OPEN_WINDOW => self.tab = Tab::Chat,
                    _ => {}
                },
                PlatformEvent::TrayAction(a) => match a {
                    opendive_platform::TrayAction::OpenMain
                    | opendive_platform::TrayAction::QuickInput => self.tab = Tab::Chat,
                    opendive_platform::TrayAction::ToggleVoice => return self.toggle_voice(),
                    opendive_platform::TrayAction::StopTask => self.core.stop_task(),
                    opendive_platform::TrayAction::Settings => self.tab = Tab::Settings,
                    opendive_platform::TrayAction::Quit => {
                        if let Some(id) = self.window_id {
                            return iced::window::close::<()>(id).map(|_| Message::Tick);
                        }
                    }
                },
                PlatformEvent::TrayClicked => self.tab = Tab::Chat,
            },
            Message::Tick => {
                // apply_settings() is invoked by update_settings() on every
                // change; here we only refresh cached views.
                self.settings_cache = self.core.settings.read().clone();
                self.load_history();
                self.load_memories();
            }
            Message::WindowIdReady(id) => self.window_id = id,
        }
        Task::none()
    }

    fn view(&self) -> Element<'_, Message> {
        let mut main = column![self.header_view()].height(Fill);
        let content: Element<'_, Message> = match self.tab {
            Tab::Chat => {
                if !self.selected_task_actions.is_empty() {
                    container(self.task_detail_view())
                        .padding([0.0, 16.0])
                        .width(Fill)
                        .into()
                } else {
                    let chat = self.chat_view();
                    if self.settings_cache.ui.show_preview {
                        row![
                            container(chat).width(Fill),
                            container(
                                column![container(self.preview_view())
                                    .padding(12.0)
                                    .width(Length::Fixed(340.0))
                                    .style(|_| card_style())]
                                .width(Fill)
                                .height(Fill)
                                .padding([8.0, 12.0]),
                            )
                            .width(Length::Fixed(364.0)),
                        ]
                        .spacing(0)
                        .into()
                    } else {
                        chat
                    }
                }
            }
            Tab::History => container(self.history_view())
                .padding([12.0, 16.0])
                .width(Fill)
                .into(),
            Tab::Settings => container(self.settings_view())
                .padding([12.0, 16.0])
                .width(Fill)
                .into(),
        };
        main = main.push(content);

        row![
            self.sidebar_view(),
            container(main)
                .width(Fill)
                .height(Fill)
                .style(|_| container::Style {
                    background: Some(iced::Background::Color(BG)),
                    ..Default::default()
                }),
        ]
        .width(Fill)
        .height(Fill)
        .into()
    }
}

/// Build the subscription: agent events + platform events + periodic tick.
fn subscription(app: &OpenDiveApp) -> iced::Subscription<Message> {
    let mut subs = Vec::new();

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

    subs.push(iced::time::every(std::time::Duration::from_secs(2)).map(|_| Message::Tick));

    iced::Subscription::batch(subs)
}

/// Run the UI. Blocks until window closes.
pub fn run(core: Arc<AppCore>) -> iced::Result {
    iced::application("OpenDive", OpenDiveApp::update, OpenDiveApp::view)
        .subscription(subscription)
        .theme(|_| Theme::Dark)
        .window(iced::window::Settings {
            size: iced::Size::new(1180.0, 780.0),
            min_size: Some(iced::Size::new(860.0, 560.0)),
            ..Default::default()
        })
        .run_with(move || {
            let init = iced::window::get_latest().map(Message::WindowIdReady);
            (OpenDiveApp::new(core), init)
        })
}
