# Voice Interaction

Voice is a first-class channel alongside text (`crates/audio`).

## Speech-to-text

- Records from your default (or configured) microphone via `cpal`.
- Voice activity detection (energy-based) segments speech automatically.
- Audio is POSTed as multipart to any OpenAI-compatible
  `/audio/transcriptions` endpoint — works with OpenAI Whisper, Groq's
  Whisper-large-v3, local whisper.cpp servers, and compatible endpoints.
- Configure the endpoint + model in Settings → Voice.

## Text-to-speech

- Agent `say` text is sent to an OpenAI-compatible `/audio/speech`
  endpoint and played through `rodio`.
- Interruptible: starting a new utterance or pressing Stop cuts playback.
- Works with OpenAI TTS voices, ElevenLabs-compatible endpoints, and local
  servers that expose the OpenAI speech API.

## Push-to-talk & continuous mode

- **Push-to-talk**: hold your configured shortcut (or click the mic button)
  to record; release to transcribe.
- **Continuous listening**: optional VAD-driven mode that transcribes each
  utterance automatically. Off by default for privacy.

## Interrupting the agent

Speaking (or typing "stop") while the agent works cancels the current task
through the same path as the Stop button. During TTS playback, new input
interrupts speech immediately.

## Privacy

Audio is only sent to the STT/TTS endpoint you configure. Nothing is
recorded to disk. Privacy pause disables the microphone path.
