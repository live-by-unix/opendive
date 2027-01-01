# Security & Privacy

## Credentials

- Provider API keys are stored in the **OS credential store** (macOS
  Keychain, Windows Credential Manager, Linux Secret Service) via the
  `keyring` crate. They are never written to settings files, the database,
  logs, or crash reports.
- Firecrawl and STT/TTS endpoint keys follow the same path.

## Data at rest

- `opendive.db` (history) and `memory.db` (memory) live under the platform
  data dir. All writes pass through `redact_secrets`, which strips
  credential-looking assignments and long tokens.
- Passwords typed during takeover are never captured: the vision pipeline
  is gated while the user is in control, and secure fields force takeover.

## Data in transit

- Model traffic goes only to the providers you configure.
- Screenshots are sent only to vision-capable providers you assigned;
  local models keep everything on-device.
- Web research goes through Firecrawl only when you provide a key.
- STT/TTS audio goes only to the endpoints you configure.

## Execution safety

- The model cannot run arbitrary OS commands — output is parsed into the
  typed `AgentAction` enum; unparseable output is rejected.
- The permission engine gates every action; dangerous shell patterns
  always require approval.
- Task cancellation is checked between every action.
- Loop detection and step limits prevent runaway agents.

## Privacy controls

- **Privacy pause** — one toggle disables all screen capture and input.
- **Takeover Mode** — guarantees zero agent observation while you act.
- **Ephemeral messages** — sensitive conversation entries can be marked
  ephemeral and excluded from redacted persistence.

## Reporting

See [SECURITY.md](../SECURITY.md) for how to report vulnerabilities.
