//! OpenDive desktop application entry point.


use opendive_core::AppCore;
use opendive_platform::PlatformServices;
use tracing_subscriber::EnvFilter;

fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .with_target(false)
        .init();

    // On macOS, become a menu-bar accessory app (no Dock icon) before the
    // run loop starts.
    PlatformServices::set_accessory_policy();

    // Tokio runtime for all async subsystems. The `enter` guard puts the
    // main thread inside the runtime context so tokio::spawn works from UI
    // callbacks and iced's executor threads can reach the reactor via the
    // stored Handle.
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let _guard = rt.enter();

    let core = rt.block_on(AppCore::new())?;

    // Install tray icon (best-effort; requires app bundle on macOS for full
    // StatusItem behavior, works in dev too).
    if let Some(icon_path) = find_icon() {
        if let Ok(png) = std::fs::read(&icon_path) {
            if let Err(e) = core.platform.install_tray(&png) {
                tracing::warn!("tray install failed: {e}");
            }
        }
    }

    // Register global hotkeys.
    {
        let s = core.settings.read().clone();
        if let Err(e) = core.platform.register_hotkeys(&s.shortcuts) {
            tracing::warn!("hotkey registration failed: {e}");
        }
    }

    opendive_ui::run(core)?;
    Ok(())
}

fn find_icon() -> Option<std::path::PathBuf> {
    // Look for a bundled or repo icon.
    let candidates = [
        "assets/icons/icon.png",
        "assets/icons/icon_512.png",
        "/Applications/OpenDive.app/Contents/Resources/icon.png",
    ];
    for c in candidates {
        let p = std::path::PathBuf::from(c);
        if p.exists() {
            return Some(p);
        }
    }
    // Embed a default if present in the binary dir.
    None
}
