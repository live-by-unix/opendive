# Permissions & Security Engine

`crates/permissions` is a real policy engine, not a UI checkbox.

## Default policy

| Action class | Default |
|---|---|
| Read visible desktop | Allow |
| Navigate websites | Allow |
| Ordinary clicks | Allow |
| Ordinary typing | Allow |
| Enter credentials / MFA | **Takeover** |
| Send messages | **Approval** |
| Make purchases | **Approval** |
| Delete files | **Approval** |
| Install software | **Approval** |
| Shell commands | **Approval** (dangerous patterns always) |

Every decision returns a human-readable reason that is shown in the UI and
written to the audit log.

## Customization

Policies are a `PermissionPolicy` struct — each class can be set to
`Allow`, `RequireApproval`, `RequireTakeover`, or `Deny`, and per-action
**overrides** match on action-label substrings. Persisted via settings.

## Enforcement points

- Every proposed `AgentAction` passes `PermissionEngine::evaluate` before
  execution.
- `privacy_paused` denies everything instantly.
- Secure-field detection (vision) and credential-looking text force
  takeover regardless of policy.
- Dangerous shell patterns (`rm -`, `sudo`, `curl|sh`, device writes…)
  always require approval even if shell is otherwise allowed.

## Audit log

Every evaluation — action, decision, reason, resolution — is recorded to
the in-memory `AuditLog` and mirrored into SQLite (`audit` table), so you
can review exactly what the agent wanted to do and what you decided.
