# Vision Pipeline

`crates/vision` is an independent perception subsystem — it knows nothing
about providers, and providers know nothing about capture.

## Capture

- `screenshots` crate captures the full desktop or a specific display.
- Multi-monitor: `detect_displays()` enumerates screens; the agent can be
  configured to capture all displays or the focused one.
- Frames are downscaled, JPEG-encoded (configurable quality), and base64
  encoded for the model.

## Change detection

Each frame gets a perceptual hash (pHash). Consecutive identical frames are
deduplicated — the agent isn't billed for unchanged screens. The agent loop
also tracks pHash history for loop detection.

## Policies

| Setting | Effect |
|---|---|
| Capture rate (Hz) | How often the preview pane refreshes |
| JPEG quality | Size/clarity tradeoff for model context |
| Privacy pause | Stops all capture immediately |

## What the model sees

Vision-capable models receive the screenshot inline with the action prompt.
Text-only models get a textual description path instead — the registry's
capability flags decide which route is used, so a non-vision model is never
asked to interpret an image.

## Preview pane

The UI's Preview tab shows the latest captured frame live, so you can watch
exactly what the agent sees while it works.
