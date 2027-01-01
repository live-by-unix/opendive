# OpenDive

**See. Understand. Act.** OpenDive is an open-source desktop AI agent that
watches your screen, understands what is happening, and controls your
computer — clicking, typing, browsing, and researching — while you watch,
approve, or take over.

[![CI](https://github.com/live-by-unix/opendive/actions/workflows/ci.yml/badge.svg)](https://github.com/live-by-unix/opendive/actions/workflows/ci.yml)
[![License: BSD-3-Clause](https://img.shields.io/badge/License-BSD--3--Clause-blue.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/Rust-stable-orange.svg)](https://www.rust-lang.org)

🌐 **Website & interactive demo:** [opendive.live-by-unix.dev](https://opendive.live-by-unix.dev) *(or see `website/`)*

---

## Features

- **Live desktop vision** — continuous screen capture, multi-monitor support,
  perceptual-hash change detection, configurable quality/rate, live preview.
- **Real computer control** — mouse move/click/drag/scroll, keyboard
  press/hold/type via native OS APIs (enigo), with post-action observation.
- **Any AI provider** — OpenAI, Anthropic, Gemini, Groq, OpenRouter, Together,
  Fireworks, Mistral, DeepSeek, xAI, Cerebras, custom OpenAI-compatible
  endpoints, plus **Ollama** and **LM Studio** for fully local operation.
  Dynamic model registry with honest capability profiles.
- **Model roles** — separate models for agent, vision, voice, and fast
  decisions.
- **Voice** — STT via any OpenAI-compatible transcription endpoint, TTS via
  speech endpoints, VAD, push-to-talk, interruptible playback.
- **Takeover Mode** — formal state machine for approvals and interactive
  handoff (logins, MFA, CAPTCHAs). Zero agent observation while you act.
- **Permission engine** — typed `AgentAction` protocol; models propose,
  OpenDive validates and executes. Dangerous commands, messages, purchases,
  deletions, and installs require approval by default.
- **Firecrawl** — web search, scraping, and markdown extraction as agent
  tools, with self-hosted endpoint support.
- **Guidance overlay** — transparent always-on-top overlay for highlights,
  arrows, bounding boxes, and labels.
- **macOS menu bar app** — tray icon with live status, quick input, voice,
  approvals, and configurable global shortcuts. System tray on
  Windows/Linux.
- **History & memory** — SQLite persistence for tasks, actions, messages,
  checkpoints, audit trail, and user-approved memories. Secret redaction on
  all writes.
- **Safety** — step limits, loop detection, 30s shell timeouts, instant Stop,
  one-toggle privacy pause.

## Screenshots

*(UI preview — the interactive demo on the website shows the real flows.)*

The app has five tabs: **Chat** (conversation + input + voice), **Preview**
(live screen the agent sees), **Tasks** (running task detail), **History**
(past tasks, actions, recovery), and **Settings** (providers, roles, vision,
voice, permissions, shortcuts, overlay).

## Installation

Download from [Releases](https://github.com/live-by-unix/opendive/releases):

| OS | Architectures | Formats |
|---|---|---|
| macOS | x86_64, ARM64 | `.dmg` / portable binary |
| Windows | x86_64, ARM64 | `.zip` portable / `.exe` |
| Linux | x86_64, ARM64 | portable binary / `.AppImage` |

```sh
# macOS — open the DMG, drag to Applications, grant Screen Recording +
# Accessibility + Microphone when prompted.

# Linux — chmod +x opendive && ./opendive
```

OpenDive lives in the menu bar / tray. Use the configured global shortcut
(default `CmdOrCtrl+Shift+Space`) for quick input.

## Quick start

1. **Settings → Providers**: add a provider + API key (stored in your OS
   keychain) or use Ollama/LM Studio with no key.
2. **Test** the connection, then set the **agent** role model
   (`provider:model-id`, e.g. `openai:gpt-4o`, `ollama:qwen2.5vl:7b`).
3. Grant OS permissions (screen recording, accessibility, mic).
4. Type an instruction — e.g. *"Open Safari and look up the weather in
   Berlin"* — and watch it work in the Preview pane.

For local models see [docs/local-models.md](docs/local-models.md). For
provider details see [docs/providers.md](docs/providers.md).

## Usage tips

- **Stop** (button or `CmdOrCtrl+Shift+.`) cancels instantly.
- Sensitive actions pop an **approval card**; credentials trigger
  **Takeover Mode** — you take the keyboard, agent waits, then resumes.
- **Privacy pause** in Settings halts all capture and control.
- Voice: enable in Settings → Voice, pick STT/TTS endpoints, use the mic
  button or push-to-talk shortcut.
- Menu bar icon reflects agent state (idle / working / approval / takeover /
  error).

## Building from source

```sh
git clone https://github.com/live-by-unix/opendive.git
cd opendive
cargo build --release -p opendive-desktop
# → target/release/opendive
```

Requires Rust stable. Platform notes in [docs/development.md](docs/development.md).

## Testing

```sh
cargo test --workspace     # unit + integration tests
cargo clippy --workspace
cargo fmt --check
```

## Documentation

Full docs in [`docs/`](docs/): getting started, installation, architecture,
agent runtime, providers, local models, vision, computer control, voice,
takeover mode, permissions, security, troubleshooting, development,
contributing.

## Repository layout

```
apps/desktop          Iced app entry point
crates/              core, ui, agent, providers, vision, computer-control,
                     audio, overlay, platform, permissions, takeover,
                     history, memory, common, core
integrations/firecrawl   Firecrawl client
website/             public site + interactive demo
docs/                documentation
assets/icons/        app icons
```

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md). Everything desktop-side is Rust;
models propose actions and OpenDive validates/executes them — keep it that
way. `cargo fmt`, `clippy`, and `cargo test --workspace` must pass.

## Security

API keys live in the OS keychain. History/memory writes are secret-redacted.
The permission engine gates every action; Takeover Mode guarantees zero
agent observation while you act. See [SECURITY.md](SECURITY.md) and
[docs/security.md](docs/security.md). Report vulnerabilities privately via
GitHub Security Advisories.

## License

[BSD-3-Clause](LICENSE) © live-by-unix.

## Known limitations

- Wayland input control depends on compositor support (X11 is most
  reliable); see [docs/troubleshooting.md](docs/troubleshooting.md).
- Installer packaging (.pkg/.msi/.deb) is produced by CI where runners
  support it; portable binaries are always attached to releases.
- Voice quality depends on the STT/TTS endpoints you configure.
