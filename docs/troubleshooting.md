# Troubleshooting

## App won't launch / crashes on start

- **macOS**: ensure the `.app` bundle wasn't partially copied; re-drag from
  the DMG. Check Console.app for crash logs.
- Missing permissions cause silent feature loss, not crashes — grant
  Screen Recording + Accessibility (macOS) or the Windows equivalents.

## "Screen capture returns black/empty frames"

- macOS: System Settings → Privacy & Security → **Screen Recording** →
  enable OpenDive, then **restart the app** (permission changes require a
  relaunch).
- The displays crate caches permissions; a restart is mandatory.

## Mouse/keyboard does nothing

- macOS: **Accessibility** permission for OpenDive (separate from Screen
  Recording). Toggle it off/on and relaunch.
- Windows: don't run elevated targets from a non-elevated OpenDive.
- Linux/Wayland: enigo's Wayland support varies by compositor; X11 is the
  most reliable. KDE/GNOME on Wayland may need the wlr virtual pointer
  protocol.

## Global shortcuts don't fire

- Another app may own the combo — pick a different accelerator in
  Settings → Shortcuts (format: `CmdOrCtrl+Shift+K`).
- Linux: some WMs need `global-hotkey`'s X11 fallback; check logs.

## Provider errors

- `401/403`: bad or missing API key — re-enter it in Settings → Providers.
- `404 model`: wrong model id — use Discover or check the provider's model
  list; local servers need the exact tag (e.g. `qwen2.5vl:7b`).
- Local provider unreachable: confirm the server is running
  (`ollama serve`, `lms server start`) and the base URL matches.
- Timeouts on vision models: reduce screenshot quality / capture rate, or
  pick a faster model for the `fast` role.

## Voice not working

- Microphone permission (macOS prompts on first use).
- STT/TTS endpoints must implement the OpenAI audio API shape; test with
  `curl` against your endpoint's `/models` first.
- No audio device: check Settings → Voice device selection.

## Tray icon missing

- Linux: install an AppIndicator extension (e.g. `libappindicator` /
  GNOME AppIndicator extension). Without it the tray is hidden but the app
  still runs.
- macOS menu bar icon always shows; state is reflected by tooltip/color.

## Logs

Logs are written via `tracing` to stderr and the app log directory. Run
from a terminal (`cargo run -p opendive-desktop` or the installed binary)
with `RUST_LOG=debug` for detail.
