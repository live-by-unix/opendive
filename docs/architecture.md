# Architecture

OpenDive is a Cargo workspace of focused crates. The guiding principle:
**models propose, OpenDive validates and executes.**

```
apps/desktop ──► crates/ui (iced) ──► crates/core (AppCore)
                                          │
   ┌──────────────┬───────────┬───────────┼────────────┬─────────────┐
   ▼              ▼           ▼           ▼            ▼             ▼
 agent        providers    vision    computer-     audio        overlay
 (loop)       (local) (capture) control     (STT/TTS)    (winit)
   │              │           │           │            │             │
   └──────► permissions ◄─────┴───────────┴────────────┘             │
              (engine)        takeover (state machine)               │
                  │                                                    │
              history (SQLite)   memory (SQLite)   platform (tray/hotkeys)
```

## Key design decisions

### Typed action protocol
The model never emits shell commands or OS calls. It emits JSON parsed into
`AgentAction` (`crates/common/src/action.rs`): `Click`, `TypeText`,
`KeyPress`, `Observe`, `Shell`, `WebSearch`, `RequestTakeover`, `Finish`,
etc. The agent validates every action against the permission engine before
execution.

### Agent loop (`crates/agent`)
Each step: capture context (screenshot + history) → ask the model for the
next `ModelTurn` (say / actions / done) → permission-check each action →
execute → observe → repeat. Loop detection via perceptual hashes prevents
infinite action cycles; hard step limits come from `AgentLimits`.

### Provider abstraction (`crates/providers`)
One `ProviderClient` trait covers OpenAI-compatible chat and the Ollama API (used by
Groq, OpenRouter, Together, Fireworks, Mistral, DeepSeek, xAI, Cerebras,
LM Studio, Ollama, and custom endpoints) plus Anthropic- and
Gemini-shaped adapters. A dynamic `ModelRegistry` tracks capability profiles
(vision, reasoning, tools, audio, streaming, context window) so the UI never
offers a model for a role it can't serve. API keys live in the OS keychain.

### Takeover state machine (`crates/takeover`)
`IDLE → RUNNING → TAKEOVER_REQUESTED → USER_IN_CONTROL → USER_FINISHED →
RESUME_PENDING → RUNNING_AGAIN → COMPLETED` with explicit cancel/timeout
handling. While the user is in control the vision pipeline is gated off —
no screenshots are captured or sent anywhere.

### Persistence
- `history`: SQLite (`opendive.db`) — tasks, actions, messages, checkpoints,
  audit trail. Secrets are redacted before writes.
- `memory`: SQLite (`memory.db`) — user-approved persistent memories and
  pending approval requests.

### Platform layer (`crates/platform`)
Tray icon (macOS menu bar / Windows tray / Linux StatusNotifier), global
hotkeys via `global-hotkey`, accessory activation policy on macOS (no Dock
icon), and OS helpers for opening URLs/apps.

## Data flow for a task

1. User submits text (chat, quick input, voice transcript, or tray).
2. `AppCore` creates a task in history and starts `AgentRuntime`.
3. Runtime loops: screenshot → model → validated actions → execution →
   events broadcast to UI (`AgentEvent`) and platform layer (tray state).
4. Approval/takeover requests surface in UI, tray notification, and overlay.
5. On finish, the task is closed in SQLite; checkpoints allow resume after
   crash or interruption.
