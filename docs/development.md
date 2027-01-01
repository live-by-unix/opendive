# Development

## Setup

```sh
git clone https://github.com/live-by-unix/opendive.git
cd opendive
cargo build                 # debug build
cargo run -p opendive-desktop
```

Toolchain: stable Rust (pinned by `rust-toolchain.toml` with rustfmt +
clippy). No other system deps are required on macOS beyond Xcode CLT; on
Linux install `libxdo`/`xtst` dev packages if enigo fails to link; Windows
builds need the MSVC toolchain (CI uses `windows-latest`).

## Workspace layout

See the table in [CONTRIBUTING.md](../CONTRIBUTING.md). The dependency
graph flows one way: `common` ← everything; `core` orchestrates; `ui` and
`apps/desktop` sit on top.

## Testing

```sh
cargo test --workspace          # all unit + integration tests
cargo clippy --workspace        # lints
cargo fmt --check               # formatting
```

Tests use in-memory SQLite, mocked HTTP (wiremock-style local servers where
added), and deterministic state machines — no real API keys are needed.

## Building installers

Release artifacts are produced by `.github/workflows/release.yml` on version
tags: macOS `.dmg` (per-arch + universal), Windows `.msi` + portable zip,
Linux AppImage/deb/rpm, plus SHA-256 checksums and a GitHub Release.

To reproduce locally:

```sh
# macOS bundle + dmg (example)
cargo build --release -p opendive-desktop
# then package target/release/opendive into an .app bundle (Info.plist,
# icon) — see packaging notes in the release workflow.
```

## Cross-platform notes

- `platform` and `overlay` crates carry `cfg(target_os)` modules; keep
  platform code behind those boundaries.
- `unsafe impl Send/Sync` exists only in `computer-control` (enigo handle)
  and `platform` (tray icon confined to the UI thread) — both documented.
- New OS integrations belong in `crates/platform`, not scattered `cfg`s.
