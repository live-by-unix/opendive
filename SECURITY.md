# Security Policy

## Reporting a vulnerability

Please do **not** open a public issue for security vulnerabilities. Report
them privately via GitHub's "Report a vulnerability" feature on the
repository's Security tab, or by contacting the maintainer through the
profile linked on the repository.

Include:

- A description of the issue and its impact.
- Steps to reproduce.
- Affected version/commit.

We aim to acknowledge reports within 7 days.

## Security model notes

- API keys are stored in the OS credential store (macOS Keychain,
  Windows Credential Manager, Linux Secret Service) — never in settings
  files or the database.
- Task history and memory pass through secret redaction before persistence.
- The agent cannot execute arbitrary OS commands: model output is parsed
  into a typed `AgentAction` enum and validated by the permission engine.
- Takeover Mode guarantees the agent performs no screen capture or input
  while the user is in control.
- The privacy pause disables observation and control entirely.
