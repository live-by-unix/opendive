# Contributing to OpenDive

Thanks for your interest! OpenDive is BSD-3-Clause licensed and welcomes
contributions of all kinds.

## Development setup

```sh
git clone https://github.com/live-by-unix/opendive.git
cd opendive
cargo build
cargo run -p opendive-desktop
```

Requirements: Rust stable (see `rust-toolchain.toml`), and on macOS the usual
Xcode command line tools. Screen capture, accessibility control, and the
menu bar require the standard macOS permissions — grant them when prompted.

## Project layout

| Path | Purpose |
|---|---|
| `apps/desktop` | Iced desktop application entry point |
| `crates/common` | Shared types (actions, events, settings, errors) |
| `crates/core` | `AppCore` orchestrator wiring all subsystems |
| `crates/ui` | Iced UI: chat, preview, history, settings, memories |
| `crates/agent` | Agent execution loop, prompt, action protocol |
| `crates/providers` | Provider abstraction, cloud + local providers, keyring |
| `crates/vision` | Screen capture, change detection, JPEG frames |
| `crates/computer-control` | Mouse/keyboard via enigo |
| `crates/audio` | STT (whisper-compatible) and TTS |
| `crates/overlay` | Transparent always-on-top guidance overlay |
| `crates/platform` | Tray icon, global shortcuts, OS helpers |
| `crates/permissions` | Permission engine + audit log |
| `crates/takeover` | Takeover state machine |
| `crates/history` | SQLite task/action history |
| `crates/memory` | Persistent memory + pending approvals |
| `integrations/firecrawl` | Firecrawl web research client |
| `website/` | Public demo website (HTML/CSS/JS) |

## Guidelines

- **Everything desktop-side is Rust.** No Electron, Tauri, JS frontends, or
  Python in the application. The website is the only exception.
- Models **propose** actions; OpenDive **validates and executes** them. Never
  let model output reach the OS unvalidated — route new action types through
  `AgentAction` and the permission engine.
- Never log or persist secrets. API keys live in the OS keychain via the
  `keyring` crate; history writes go through `redact_secrets`.
- Add tests for new behavior. `cargo test --workspace` must stay green.
- Run `cargo fmt` and `cargo clippy` before opening a PR.

## Pull requests

1. Fork, branch, and keep commits focused.
2. Ensure `cargo fmt --check`, `cargo clippy --workspace`, and
   `cargo test --workspace` pass.
3. Describe what changed and why in the PR body.
