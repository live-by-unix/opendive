# Integration tests

Workspace-level integration tests live beside the crates they exercise:

- `crates/agent` — prompt parsing (JSON action protocol).
- `crates/permissions` — policy decisions, privacy pause, audit log.
- `crates/takeover` — state machine transitions.
- `crates/history` — SQLite persistence, checkpoints, redaction.
- `crates/memory` — pending approvals, redaction.
- `crates/providers` — capability inference, registry, Firecrawl client.
- `crates/platform` — accelerator parsing.

Run everything with `cargo test --workspace`. Tests are deterministic and
require no API keys or real desktop hardware.
