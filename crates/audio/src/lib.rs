//! Voice interaction: microphone capture, speech-to-text, text-to-speech.
//!
//! STT: records via cpal → WAV → POSTs to an OpenAI-compatible
//! `/audio/transcriptions` endpoint (works with OpenAI, Groq, etc.).
//! Local fallback: whisper.cpp via whisper-rs when configured.
//!
//! TTS: POSTs to `/audio/speech` when available; otherwise uses the OS
//! speech engine (`say` on macOS, `espeak`/`spd-say` on Linux, SAPI on
//! Windows via PowerShell).

use std::io::Cursor;
use std::sync::{Arc, Mutex};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use opendive_common::{AppError, Result};
use tracing::{debug, warn};

/// A recorded audio clip ready for transcription.
#[derive(Debug, Clone)]
pub struct AudioClip {
    /// 16-bit PCM samples, mono, 16kHz.
    pub samples: Vec<i16>,
    pub sample_rate: u32,
    pub duration_ms: u64,
}

impl AudioClip {
    /// Encode as 16-bit PCM WAV.
    pub fn to_wav(&self) -> Vec<u8> {
        let data_len = (self.samples.len() * 2) as u32;
        let mut buf = Vec::with_capacity(44 + data_len as usize);
        buf.extend_from_slice(b"RIFF");
        buf.extend_from_slice(&(36 + data_len).to_le_bytes());
        buf.extend_from_slice(b"WAVE");
        buf.extend_from_slice(b"fmt ");
        buf.extend_from_slice(&16u32.to_le_bytes()); // PCM chunk size
        buf.extend_from_slice(&1u16.to_le_bytes()); // PCM format
        buf.extend_from_slice(&1u16.to_le_bytes()); // mono
        buf.extend_from_slice(&self.sample_rate.to_le_bytes());
        buf.extend_from_slice(&(self.sample_rate * 2).to_le_bytes()); // byte rate
        buf.extend_from_slice(&2u16.to_le_bytes()); // block align
        buf.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
        buf.extend_from_slice(b"data");
        buf.extend_from_slice(&data_len.to_le_bytes());
        for s in &self.samples {
            buf.extend_from_slice(&s.to_le_bytes());
        }
        buf
    }
}

/// Records audio from the default (or named) input device.
///
/// `cpal::Stream` is `!Send`, so the stream lives on a dedicated thread that
/// owns it for its whole lifetime. This keeps `MicRecorder` (and therefore
/// `AppCore`) `Send + Sync`.
pub struct MicRecorder {
    device_name: Option<String>,
    samples: Arc<Mutex<Vec<i16>>>,
    control: Mutex<Option<RecorderHandle>>,
}

struct RecorderHandle {
    stop_tx: std::sync::mpsc::Sender<()>,
    join: std::thread::JoinHandle<()>,
}

impl MicRecorder {
    pub fn new(device_name: Option<String>) -> Self {
        Self {
            device_name,
            samples: Arc::new(Mutex::new(Vec::new())),
            control: Mutex::new(None),
        }
    }

    /// Start recording. Returns once the stream is live; call `stop()` to get
    /// the clip.
    pub fn start(&self) -> Result<()> {
        {
            let guard = self.control.lock().unwrap();
            if guard.is_some() {
                return Err(AppError::Platform("already recording".into()));
            }
        }

        let samples = self.samples.clone();
        samples.lock().unwrap().clear();
        let device_name = self.device_name.clone();

        let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<()>>();
        let (stop_tx, stop_rx) = std::sync::mpsc::channel::<()>();

        let join = std::thread::spawn(move || {
            let stream = (|| -> Result<cpal::Stream> {
                let host = cpal::default_host();
                let device = match &device_name {
                    Some(name) => host
                        .input_devices()
                        .map_err(|e| AppError::Platform(format!("input devices: {e}")))?
                        .find(|d| d.name().map(|n| n.contains(name)).unwrap_or(false))
                        .ok_or_else(|| {
                            AppError::Platform(format!("microphone \"{name}\" not found"))
                        })?,
                    None => host
                        .default_input_device()
                        .ok_or_else(|| AppError::Platform("no input device".into()))?,
                };

                let config = device
                    .default_input_config()
                    .map_err(|e| AppError::Platform(format!("input config: {e}")))?;
                let channels = config.channels() as usize;

                let stream = device
                    .build_input_stream(
                        &config.into(),
                        move |data: &[f32], _| {
                            let mut buf = samples.lock().unwrap();
                            for frame in data.chunks(channels) {
                                let sum: f32 = frame.iter().sum();
                                let mono = sum / channels as f32;
                                buf.push((mono.clamp(-1.0, 1.0) * i16::MAX as f32) as i16);
                            }
                        },
                        |err| warn!("audio stream error: {err}"),
                        None,
                    )
                    .map_err(|e| AppError::Platform(format!("stream build: {e}")))?;

                stream
                    .play()
                    .map_err(|e| AppError::Platform(format!("stream play: {e}")))?;
                Ok(stream)
            })();

            match stream {
                Ok(stream) => {
                    let _ = ready_tx.send(Ok(()));
                    // Keep the stream alive until told to stop; it is dropped
                    // here, on the thread that created it.
                    let _ = stop_rx.recv();
                    drop(stream);
                }
                Err(e) => {
                    let _ = ready_tx.send(Err(e));
                }
            }
        });

        // Wait for the stream to come up (or fail) before returning.
        match ready_rx.recv() {
            Ok(Ok(())) => {}
            Ok(Err(e)) => {
                let _ = join.join();
                return Err(e);
            }
            Err(_) => return Err(AppError::Platform("recorder thread died".into())),
        }

        *self.control.lock().unwrap() = Some(RecorderHandle { stop_tx, join });
        Ok(())
    }

    /// Stop recording and return the captured clip.
    pub fn stop(&self) -> Result<AudioClip> {
        let handle = self.control.lock().unwrap().take();
        if let Some(h) = handle {
            let _ = h.stop_tx.send(());
            let _ = h.join.join();
        }
        let samples = std::mem::take(&mut *self.samples.lock().unwrap());
        let duration_ms = if samples.is_empty() {
            0
        } else {
            (samples.len() as u64 * 1000) / 16000
        };
        Ok(AudioClip {
            samples,
            sample_rate: 16000,
            duration_ms,
        })
    }
}

/// Speech-to-text via an OpenAI-compatible transcription endpoint.
pub struct Transcriber {
    base_url: String,
    api_key: Option<String>,
}

impl Transcriber {
    pub fn new(base_url: impl Into<String>, api_key: Option<String>) -> Self {
        Self {
            base_url: base_url.into(),
            api_key,
        }
    }

    /// Transcribe a WAV clip. Returns the transcript text.
    pub async fn transcribe(&self, clip: &AudioClip) -> Result<String> {
        let wav = clip.to_wav();
        let client = reqwest::Client::new();
        let url = format!(
            "{}/audio/transcriptions",
            self.base_url.trim_end_matches('/')
        );

        let part = reqwest::multipart::Part::bytes(wav)
            .file_name("audio.wav")
            .mime_str("audio/wav")
            .map_err(|e| AppError::Other(format!("mime: {e}")))?;
        let form = reqwest::multipart::Form::new()
            .part("file", part)
            .text("model", "whisper-1")
            .text("response_format", "json");

        let mut req = client.post(&url).multipart(form);
        if let Some(key) = &self.api_key {
            req = req.bearer_auth(key);
        }
        let resp = req.send().await?;
        if !resp.status().is_success() {
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            return Err(AppError::Provider(format!(
                "transcription HTTP {status}: {}",
                &text[..text.len().min(200)]
            )));
        }
        let body: serde_json::Value = resp.json().await?;
        Ok(body
            .get("text")
            .and_then(|t| t.as_str())
            .unwrap_or("")
            .to_string())
    }
}

/// Text-to-speech. Tries cloud TTS endpoint first, falls back to OS `say`.
pub struct Speaker {
    base_url: Option<String>,
    api_key: Option<String>,
    voice: Option<String>,
}

impl Speaker {
    pub fn new(base_url: Option<String>, api_key: Option<String>, voice: Option<String>) -> Self {
        Self {
            base_url,
            api_key,
            voice,
        }
    }

    /// Speak text. Blocks until playback finishes (or returns after starting
    /// for async platforms).
    pub async fn speak(&self, text: &str) -> Result<()> {
        if text.trim().is_empty() {
            return Ok(());
        }

        // Try OpenAI-compatible TTS endpoint.
        if let Some(base) = &self.base_url {
            let client = reqwest::Client::new();
            let url = format!("{}/audio/speech", base.trim_end_matches('/'));
            let body = serde_json::json!({
                "model": "tts-1",
                "input": text,
                "voice": self.voice.clone().unwrap_or_else(|| "alloy".into()),
                "response_format": "mp3",
            });
            let mut req = client.post(&url).json(&body);
            if let Some(key) = &self.api_key {
                req = req.bearer_auth(key);
            }
            match req.send().await {
                Ok(resp) if resp.status().is_success() => {
                    let bytes = resp.bytes().await?;
                    self.play_mp3(&bytes).await?;
                    return Ok(());
                }
                Ok(resp) => {
                    debug!(status = %resp.status(), "cloud TTS unavailable; using OS speech");
                }
                Err(e) => {
                    debug!("cloud TTS error: {e}; using OS speech");
                }
            }
        }

        self.speak_os(text).await
    }

    async fn play_mp3(&self, bytes: &[u8]) -> Result<()> {
        // Decode mp3 via rodio and play.
        let cursor = Cursor::new(bytes.to_vec());
        let decoder = rodio::Decoder::new(cursor)
            .map_err(|e| AppError::Platform(format!("audio decode: {e}")))?;
        let (_stream, stream_handle) = rodio::OutputStream::try_default()
            .map_err(|e| AppError::Platform(format!("audio output: {e}")))?;
        let sink = rodio::Sink::try_new(&stream_handle)
            .map_err(|e| AppError::Platform(format!("audio sink: {e}")))?;
        sink.append(decoder);
        sink.sleep_until_end();
        Ok(())
    }

    /// OS-native TTS fallback.
    async fn speak_os(&self, text: &str) -> Result<()> {
        #[cfg(target_os = "macos")]
        {
            let output = tokio::process::Command::new("say")
                .arg(text)
                .output()
                .await
                .map_err(|e| AppError::Platform(format!("say: {e}")))?;
            if !output.status.success() {
                return Err(AppError::Platform(format!(
                    "say failed: {}",
                    String::from_utf8_lossy(&output.stderr)
                )));
            }
            Ok(())
        }
        #[cfg(target_os = "linux")]
        {
            // Try spd-say then espeak.
            for cmd in ["spd-say", "espeak"] {
                let mut c = tokio::process::Command::new(cmd);
                c.arg(text);
                if let Ok(out) = c.output().await {
                    if out.status.success() {
                        return Ok(());
                    }
                }
            }
            Err(AppError::Platform(
                "no TTS engine found (install spd-say or espeak)".into(),
            ))
        }
        #[cfg(target_os = "windows")]
        {
            // PowerShell System.Speech
            let script = format!(
                "Add-Type -AssemblyName System.Speech; (New-Object System.Speech.Synthesis.SpeechSynthesizer).Speak('{}')",
                text.replace('\'', "''")
            );
            let out = tokio::process::Command::new("powershell")
                .args(["-NoProfile", "-Command", &script])
                .output()
                .await
                .map_err(|e| AppError::Platform(format!("powershell TTS: {e}")))?;
            if out.status.success() {
                Ok(())
            } else {
                Err(AppError::Platform("Windows TTS failed".into()))
            }
        }
        #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
        {
            Err(AppError::Platform(
                "TTS unsupported on this platform".into(),
            ))
        }
    }

    /// Stop any ongoing speech (best effort; cloud TTS stops when sink dropped).
    pub fn stop(&self) {
        // For OS `say`, we'd need to track the child; for now best-effort.
    }
}

/// Simple energy-based voice activity detection on a sample buffer.
pub fn detect_voice_activity(samples: &[i16], threshold: i32) -> bool {
    if samples.is_empty() {
        return false;
    }
    let mut above = 0usize;
    for &s in samples {
        if (s as i32).abs() > threshold {
            above += 1;
        }
    }
    // Require >2% of samples above threshold to avoid noise triggers.
    above as f32 / samples.len() as f32 > 0.02
}
