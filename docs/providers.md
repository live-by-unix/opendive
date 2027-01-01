# AI Providers

OpenDive ships with **local providers only**: Ollama and LM Studio. Your
data never leaves your machine — screen frames, instructions, and task
history stay on-device unless you explicitly configure a voice endpoint.

## Supported providers

**Ollama** — `http://localhost:11434` (preconfigured, enabled by default).

**LM Studio** — `http://localhost:1234/v1` (preconfigured, OpenAI-compatible
API, no API key required unless you set one in LM Studio).

Both providers are local. If a server isn't running, model discovery simply
reports no models for it — nothing breaks.

## Setup

1. Install and run a local server:
   - Ollama: `ollama serve`, then `ollama pull <model>` (see
     [local-models.md](local-models.md) for recommendations).
   - LM Studio: start the local server (Developer → Start Server).
2. Open OpenDive → Settings → Providers. Both presets are listed; use
   **Enable/Disable** to control them and **Test connection** to verify.
3. Press **Discover models** to populate the registry from the running
   server(s). You can also type a model id manually in a role field.

## Model roles

Different roles can use different models:

| Role | Purpose |
|---|---|
| `agent` | Main planning + action loop (needs vision + tools ideally) |
| `vision` | Screenshot understanding / captioning |
| `voice` | STT/TTS-adjacent text generation |
| `fast` | Cheap classification and small decisions |

Set each as `provider:model-id`, e.g. `ollama:qwen3.5:4b` or
`lmstudio:my-model`. Leaving a role empty makes the agent pick the first
model with tool-calling capability.

In the discovered-models list, the **Agent**, **Vision**, and **Fast**
buttons assign a model to that role in one click.

## Capability profiles

Every discovered model gets a capability profile: vision, reasoning, tool
calling, audio input/output, streaming, structured output, and context
window. Ollama reports these authoritatively per model; LM Studio models
are inferred conservatively from the model id. A model without vision is
never sent screenshots as image parts — OpenDive falls back to a dedicated
vision model or a text description instead.

## Streaming

Chat completions stream token-by-token; partial responses render live in
the conversation view as "Thinking…".

## Errors

Provider errors surface in the UI with the HTTP status and message. Common
causes: the local server isn't running, the model id is wrong, or the model
is still loading (first inference after `ollama pull` can take a while).
