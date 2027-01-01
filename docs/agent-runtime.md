# Agent Runtime

The runtime (`crates/agent`) is a bounded observe→plan→act loop.

## Loop

1. **Context** — a fresh screenshot (JPEG, perceptual-hash deduplicated) plus
   the recent action/message history is assembled into the model request.
2. **Propose** — the model returns a `ModelTurn`: optional `say` text, a list
   of `AgentAction`s, or a `done` flag with a final message.
3. **Validate** — every action is parsed into the typed enum and checked by
   `PermissionEngine::evaluate`. Denied actions are reported back to the
   model as errors so it can recover.
4. **Execute** — actions run through `computer-control` (enigo), the vision
   pipeline, Firecrawl, or the shell runner (30 s timeout, output captured).
5. **Observe** — the next iteration captures the result; unchanged screens
   (same pHash) skip re-sending identical frames.
6. **Finish** — on `done`, the task closes and a summary is persisted.

## Safety mechanisms

- **Step limit** — `AgentLimits.max_steps` bounds total actions per task.
- **Loop detection** — repeated identical screen hashes + identical actions
  trigger a nudge to the model, then abort.
- **Cancellation** — `stop_task()` sets a flag checked between actions;
  in-flight blocking calls are bounded by timeouts.
- **Checkpoints** — task state is serialized to SQLite so interrupted tasks
  can be listed under History → Recoverable.
- **Takeover gating** — during `USER_IN_CONTROL` no capture or input occurs.

## Model protocol

The system prompt instructs the model to reply with JSON:

```json
{
  "say": "Clicking the search box",
  "actions": [{ "type": "click", "x": 640, "y": 420 }],
  "done": false
}
```

`parse_turn` tolerates prose around the JSON and fenced code blocks. Unknown
action types are rejected rather than executed.

## Vision context

Screenshots are downscaled, JPEG-encoded, and base64-inlined for
vision-capable models. Capture frequency, quality, and multi-monitor policy
are user-configurable; privacy pause stops capture entirely.
