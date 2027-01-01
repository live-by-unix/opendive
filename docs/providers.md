# AI Providers

OpenDive uses a modular provider system. You bring your own credentials;
nothing is hardcoded to a specific vendor or model version.

## Supported providers

**Cloud** — OpenAI, Anthropic, Google Gemini, Groq, OpenRouter, Together AI,
Fireworks AI, Mistral, DeepSeek, xAI, Cerebras, and any custom
OpenAI-compatible endpoint (set a custom `base_url`).

**Local** — Ollama (`http://localhost:11434/v1`), LM Studio
(`http://localhost:1234/v1`), llama.cpp server, and other
OpenAI-compatible local servers.

## Adding a provider

Settings → Providers → enter your API key (stored in the OS keychain) and,
if needed, a custom base URL. Press **Test** to verify connectivity. Press
**Discover models** where the provider exposes a `/models` endpoint; you can
always type a model id manually.

## Model roles

Different roles can use different models:

| Role | Purpose |
|---|---|
| `agent` | Main planning + action loop (needs vision + tools ideally) |
| `vision` | Screenshot understanding / captioning |
| `voice` | STT/TTS-adjacent text generation |
| `fast` | Cheap classification and small decisions |

Set each as `provider:model-id`, e.g. `openai:gpt-4o` or `ollama:qwen2.5vl:7b`.

## Capability profiles

Every discovered or manually added model gets a capability profile:
vision, reasoning, tool calling, audio input/output, real-time audio,
streaming, structured output, and context window. The registry only offers
a model for a role if its capabilities fit — a text-only model is never
advertised as vision-capable.

## Streaming

Chat completions stream token-by-token where supported; partial responses
render live in the conversation view. Streaming is a declared capability —
providers without it fall back to single-shot responses.

## Errors

Provider errors surface in the UI with the HTTP status and message. Common
causes: invalid key, exhausted quota, model id typo, or an unreachable
local server. Test connectivity before assigning a role.
