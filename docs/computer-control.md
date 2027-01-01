# Computer Control

`crates/computer-control` wraps [enigo](https://github.com/enigo-rs/enigo)
for real OS-level input on macOS, Windows, and Linux.

## Mouse

- Move (absolute coordinates)
- Left/right/middle click, double-click, click-at-position
- Drag between two points
- Scroll (vertical + horizontal)

## Keyboard

- Type literal text (UTF-8 aware)
- Press key combos (`enter`, `cmd+c`, `ctrl+alt+delete`-style chords)
- Hold/release individual keys (`keydown`/`keyup`) for games and drag-mods

## Multi-monitor & scaling

Coordinates are in the same logical space the vision pipeline reports, so
"click at (x, y)" lines up with what you see in the Preview pane regardless
of display scaling. Display detection is available for agents that need to
target a specific screen.

## Permissions

- **macOS**: Accessibility permission (System Settings → Privacy &
  Security → Accessibility). Without it, input events are dropped.
- **Windows**: standard user input works; some protected (elevated) windows
  require running OpenDive elevated too.
- **Linux**: X11 works out of the box; Wayland support depends on the
  compositor's virtual-keyboard/pointer protocols — see troubleshooting.

## Verification

Actions are real: there are no simulated successes. After each action the
agent loop re-observes the screen, so failed clicks (e.g. a moved button)
are detected on the next step and the model can retry or adapt.
