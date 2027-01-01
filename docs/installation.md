# Installation

## Prebuilt packages

Download the artifact matching your platform from
[GitHub Releases](https://github.com/live-by-unix/opendive/releases):

| Platform | Formats |
|---|---|
| macOS | `.dmg` disk image (universal or per-arch), `.app` bundle inside |
| Windows | `.msi` installer and portable `.zip` |
| Linux | `.AppImage`, `.deb`, `.rpm` where available |

All release artifacts ship with SHA-256 checksums.

## macOS

1. Open the `.dmg` and drag **OpenDive.app** to `/Applications`.
2. On first launch, macOS asks for permissions — grant:
   - **Screen Recording** (System Settings → Privacy & Security) for vision.
   - **Accessibility** for mouse/keyboard control.
   - **Microphone** if you use voice.
   - **Notifications** for takeover and approval alerts.
3. OpenDive runs as a menu bar app (no Dock icon by default). Click the
   menu bar icon or use a global shortcut to open the quick input.

If the app is quarantined: `xattr -dr com.apple.quarantine /Applications/OpenDive.app`

## Windows

Run the `.msi` installer (or unzip the portable build). OpenDive appears in
the system tray. Grant screen capture and input permissions when prompted —
on Windows 11, enable "Let apps access your screen" and, if needed, run once
as administrator for global shortcuts over elevated windows.

## Linux

- **AppImage**: `chmod +x OpenDive-*.AppImage && ./OpenDive-*.AppImage`
- **deb/rpm**: install with your package manager.

A `.desktop` file is included for AppImage/deb installs. Tray support depends
on your desktop environment (works on GNOME with AppIndicator extension,
KDE Plasma, XFCE).

## Building from source

```sh
git clone https://github.com/live-by-unix/opendive.git
cd opendive
cargo build --release -p opendive-desktop
# binary: target/release/opendive
```

Cross-compilation for release artifacts is handled by CI; see
`development.md` for details.
