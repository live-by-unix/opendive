# Local Models

Run OpenDive fully offline with a local inference server. OpenDive ships
with presets for the two most common:

## Ollama

```sh
# Install: https://ollama.com
ollama pull qwen2.5vl:7b      # vision-capable, good agent choice
ollama pull llama3.1:8b       # strong general model
ollama serve                  # listens on http://localhost:11434
```

In OpenDive: Settings → Providers → **Ollama** is preconfigured. Test it,
then Discover models and assign roles, e.g. `ollama:qwen2.5vl:7b` for agent
and vision, `ollama:llama3.1:8b` for fast.

## LM Studio

```sh
# Install: https://lmstudio.ai — download a model, then:
lms server start               # OpenAI-compatible API on :1234
```

In OpenDive: the **LM Studio** preset is preconfigured at
`http://localhost:1234/v1` — enable it in Settings → Providers (no API key
needed unless you set one in LM Studio). Discover models lists everything
the server exposes.

## Choosing models

- **Agent loop** benefits most from vision + long context + instruction
  following. 7B+ quantized VLMs (Qwen2.5-VL, LLaVA, MiniCPM-V) are a good
  starting point on Apple Silicon.
- **Vision role** can reuse the agent model; a dedicated smaller VLM saves
  memory if you run both.
- **Fast role** suits small text models (e.g. `llama3.2:3b`, `phi4-mini`).

## Hardware notes

Apple Silicon (M1+) runs 7–8B Q4 models comfortably. For 32B+ models expect
slower step times — the agent loop tolerates it, but interactive takeover
flows feel snappier on smaller models. Context window is reported per model;
keep screenshots small (Settings → Vision → quality) to stay in budget.
