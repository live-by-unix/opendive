# Takeover Mode

Takeover Mode is how OpenDive hands the keyboard and mouse to you when a
task needs human hands — and how it safely resumes afterward.

## State machine

```
IDLE → RUNNING → TAKEOVER_REQUESTED → USER_IN_CONTROL → USER_FINISHED
     → RESUME_PENDING → RUNNING_AGAIN → COMPLETED
```

with `Cancel` returning to `RUNNING`/`IDLE` and `TaskFailed` → `FAILED`.

## Two flavors

**Approval takeover** — before sensitive actions (sending messages,
purchases, deletions, dangerous commands), OpenDive shows the action,
reason, and expected consequence with Approve / Reject buttons. Rejecting
returns control of the decision to you; the agent adapts.

**Interactive takeover** — for logins, MFA, CAPTCHAs, OS permission
prompts. The agent explains what it needs, pauses completely, and waits.
You do the step yourself, then press **I'm done** and **Resume**. Only an
explicit Resume restarts the agent — it never auto-resumes while you're
interacting.

## Guarantees during takeover

- **No hidden AI actions** — the execution loop is suspended; no capture,
  no input, no model calls that observe the screen.
- **No credential leakage** — password fields are never screenshotted into
  model context; the permission engine forces `RequireTakeover` when a
  secure field is focused or typed text looks credential-like.
- **Sanitized resume** — what you did is summarized (never secrets) into
  the agent's resume context so it can continue the task.
- **State preserved** — task checkpoints survive takeover, cancellation,
  and app restarts.

## Scope

Takeover can be browser-only (agent keeps watching other apps) or
full-desktop; the scope is chosen per request based on what the agent is
doing.
