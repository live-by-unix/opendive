# Getting Started

## What is OpenDive?

OpenDive is a desktop AI agent that can see your screen, understand what is
happening, and control your computer — clicking, typing, browsing, and
researching — while you watch and stay in control. It runs on local
AI providers (Ollama, LM Studio), with voice interaction, a live guidance overlay, and a formal
Takeover Mode for sensitive steps like logins and payments.

## Install

Prebuilt binaries are published on the
[Releases](https://github.com/live-by-unix/opendive/releases) page for macOS,
Windows, and Linux (x86_64 and ARM64 where available). See
[installation.md](installation.md) for details.

To build from source:

```sh
git clone https://github.com/live-by-unix/opendive.git
cd opendive
cargo build --release -p opendive-desktop
```

## First run

1. Launch `opendive`.
2. Install Ollama or LM Studio and pull a vision-capable model
   (see [local-models.md](local-models.md)).
3. Open **Settings → Providers** — both presets are preconfigured. Press
   **Discover models** and set a model for the **agent** role
   (format `provider:model-id`, e.g. `ollama:qwen2.5vl:7b`).
4. Grant the requested OS permissions: screen recording, accessibility
   control, microphone (for voice), and notifications.
5. Type an instruction in the chat, or press your configured global shortcut
   and use the quick input.

## Your first task

Try something safe, e.g. *"Open Safari and search for the weather in Berlin"*.
Watch the **Preview** pane for live screenshots, and the activity log for
each action the agent takes. Press **Stop** at any time — it cancels the
current action immediately.

## Safety first

- Sensitive actions (sending messages, purchases, deletions, dangerous shell
  commands) require your approval.
- Credential entry, MFA, and CAPTCHAs trigger **Takeover Mode**: the agent
  pauses completely and hands you the keyboard and mouse.
- Enable **Privacy pause** in Settings to disable all observation and
  control instantly.
