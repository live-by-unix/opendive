//! Platform integration: system tray / menu bar, global shortcuts,
//! activation policy, and OS-level helpers.
//!
//! On macOS this provides a real `NSStatusItem` menu-bar icon (not a fake
//! window) via `tray-icon`, configurable global hotkeys via
//! `global-hotkey`, and `LSUIElement` accessory activation policy.

#![allow(deprecated, unexpected_cfgs)]  // cocoa FFI bindings are deprecated upstream; objc2 migration tracked
use opendive_common::{AgentStatus, AppError, Result, ShortcutConfig};
use parking_lot::RwLock;
use tokio::sync::broadcast;
use tracing::{info, warn};

/// Events emitted by platform services to the app.
#[derive(Debug, Clone, PartialEq)]
pub enum PlatformEvent {
    /// Global hotkey triggered: which shortcut id.
    Hotkey(String),
    /// Tray menu item clicked.
    TrayAction(TrayAction),
    /// Tray icon left-click (open quick input).
    TrayClicked,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    OpenMain,
    QuickInput,
    ToggleVoice,
    StopTask,
    Quit,
    Settings,
}

/// Global shortcut identifiers.
pub const HK_QUICK_INPUT: &str = "quick_input";
pub const HK_VOICE: &str = "voice_toggle";
pub const HK_STOP: &str = "stop_task";
pub const HK_OPEN_WINDOW: &str = "open_window";

/// Owns tray icon + hotkeys. Must be created on the main thread on macOS.
pub struct PlatformServices {
    event_tx: broadcast::Sender<PlatformEvent>,
    tray: RwLock<Option<tray_icon::TrayIcon>>,
    hotkeys: RwLock<Vec<(global_hotkey::hotkey::HotKey, String)>>,
    hotkey_manager: RwLock<Option<global_hotkey::GlobalHotKeyManager>>,
    status: RwLock<AgentStatus>,
}

// tray_icon::TrayIcon is !Send/!Sync on macOS (it wraps an Rc). All methods
// we call on it (set_tooltip, set_status path) run on the main/UI thread;
// events are forwarded through channels, so confining it here is sound.
unsafe impl Send for PlatformServices {}
unsafe impl Sync for PlatformServices {}

impl PlatformServices {
    pub fn new() -> Result<Self> {
        let (tx, _) = broadcast::channel(64);
        Ok(Self {
            event_tx: tx,
            tray: RwLock::new(None),
            hotkeys: RwLock::new(Vec::new()),
            hotkey_manager: RwLock::new(None),
            status: RwLock::new(AgentStatus::Idle),
        })
    }

    /// Subscribe to platform events (tray clicks, hotkeys).
    pub fn subscribe(&self) -> broadcast::Receiver<PlatformEvent> {
        self.event_tx.subscribe()
    }

    /// Set macOS activation policy to accessory (menu-bar app, no dock icon).
    /// Call early in main() before NSApp finishes launching.
    pub fn set_accessory_policy() {
        #[cfg(target_os = "macos")]
        macos::set_activation_policy_accessory();
        #[cfg(not(target_os = "macos"))]
        let _ = ();
    }

    /// Install the tray/menu-bar icon with menu.
    pub fn install_tray(&self, icon_png: &[u8]) -> Result<()> {
        use tray_icon::menu::{Menu, MenuId, MenuItem, PredefinedMenuItem};

        let menu = Menu::new();
        let id = |s: &str| MenuId::new(s);
        let status_item = MenuItem::with_id(id("status"), "Status: Idle", false, None);
        let open_main = MenuItem::with_id(id("open_main"), "Open OpenDive", true, None);
        let quick = MenuItem::with_id(id("quick"), "Quick Instruction…", true, None);
        let voice = MenuItem::with_id(id("voice"), "Toggle Voice", true, None);
        let stop = MenuItem::with_id(id("stop"), "Stop Task", true, None);
        let settings = MenuItem::with_id(id("settings"), "Settings…", true, None);
        let sep = PredefinedMenuItem::separator();
        let quit = MenuItem::with_id(id("quit"), "Quit OpenDive", true, None);
        menu.append_items(&[
            &status_item,
            &sep,
            &open_main,
            &quick,
            &voice,
            &stop,
            &sep,
            &settings,
            &quit,
        ])
        .map_err(|e| AppError::Platform(format!("tray menu: {e}")))?;

        // Decode icon.
        let img = image::load_from_memory(icon_png)
            .map_err(|e| AppError::Platform(format!("tray icon decode: {e}")))?
            .to_rgba8();
        let (w, h) = img.dimensions();
        let rgba = img.into_raw();
        let icon = tray_icon::Icon::from_rgba(rgba, w, h)
            .map_err(|e| AppError::Platform(format!("tray icon: {e}")))?;

        let tray = tray_icon::TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip("OpenDive")
            .with_icon(icon)
            .with_menu_on_left_click(false)
            .build()
            .map_err(|e| AppError::Platform(format!("tray icon: {e}")))?;

        // Forward menu events and tray clicks through the broadcast channel.
        let tx = self.event_tx.clone();
        std::thread::spawn(move || {
            let rx = tray_icon::menu::MenuEvent::receiver();
            while let Ok(event) = rx.recv() {
                let action = match event.id.0.as_str() {
                    "open_main" => TrayAction::OpenMain,
                    "quick" => TrayAction::QuickInput,
                    "voice" => TrayAction::ToggleVoice,
                    "stop" => TrayAction::StopTask,
                    "settings" => TrayAction::Settings,
                    "quit" => TrayAction::Quit,
                    _ => continue,
                };
                let _ = tx.send(PlatformEvent::TrayAction(action));
            }
        });
        let tx2 = self.event_tx.clone();
        std::thread::spawn(move || {
            let rx = tray_icon::TrayIconEvent::receiver();
            while let Ok(event) = rx.recv() {
                if let tray_icon::TrayIconEvent::Click {
                    button: tray_icon::MouseButton::Left,
                    button_state: tray_icon::MouseButtonState::Up,
                    ..
                } = event
                {
                    let _ = tx2.send(PlatformEvent::TrayClicked);
                }
            }
        });

        *self.tray.write() = Some(tray);
        info!("tray icon installed");
        Ok(())
    }

    /// Update the tray icon to reflect agent state (template image tint where
    /// supported; otherwise swap tooltip + status menu label).
    pub fn set_status(&self, status: AgentStatus) {
        *self.status.write() = status;
        if let Some(tray) = self.tray.read().as_ref() {
            let _ = tray.set_tooltip(Some(format!("OpenDive — {}", status.label())));
        }
    }

    pub fn status(&self) -> AgentStatus {
        *self.status.read()
    }

    /// (Re)register global hotkeys from settings.
    pub fn register_hotkeys(&self, shortcuts: &ShortcutConfig) -> Result<()> {
        use global_hotkey::hotkey::HotKey;
        use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager};

        // Drain old hotkeys.
        if let Some(mgr) = self.hotkey_manager.write().take() {
            for (hk, _) in self.hotkeys.write().drain(..) {
                let _ = mgr.unregister(hk);
            }
        }

        let manager = GlobalHotKeyManager::new()
            .map_err(|e| AppError::Platform(format!("hotkey manager: {e}")))?;
        let mut registered = Vec::new();

        let bindings: [(&str, &str); 4] = [
            (HK_QUICK_INPUT, &shortcuts.quick_input),
            (HK_VOICE, &shortcuts.voice_toggle),
            (HK_STOP, &shortcuts.stop_task),
            (HK_OPEN_WINDOW, &shortcuts.open_window),
        ];

        for (id, accel) in bindings {
            match parse_accelerator(accel) {
                Some((mods, code)) => {
                    let hk = HotKey::new(Some(mods), code);
                    match manager.register(hk) {
                        Ok(()) => registered.push((hk, id.to_string())),
                        Err(e) => warn!(hotkey = accel, "register failed: {e}"),
                    }
                }
                None => warn!(hotkey = accel, "unparseable accelerator"),
            }
        }

        // Spawn listener thread forwarding events.
        let tx = self.event_tx.clone();
        let hotkeys = registered.clone();
        std::thread::spawn(move || {
            while let Ok(event) = GlobalHotKeyEvent::receiver().recv() {
                if let Some((_, id)) = hotkeys.iter().find(|(hk, _)| hk.id() == event.id()) {
                    let _ = tx.send(PlatformEvent::Hotkey(id.clone()));
                }
            }
        });

        *self.hotkey_manager.write() = Some(manager);
        *self.hotkeys.write() = registered;
        info!("global hotkeys registered");
        Ok(())
    }
}

/// Parse "CmdOrCtrl+Shift+D" style accelerator into (Modifiers, Code).
pub fn parse_accelerator(
    accel: &str,
) -> Option<(
    global_hotkey::hotkey::Modifiers,
    global_hotkey::hotkey::Code,
)> {
    use global_hotkey::hotkey::{Modifiers, CMD_OR_CTRL};
    let mut mods = Modifiers::empty();
    let mut key_part = String::new();
    for part in accel.split('+') {
        match part.trim().to_lowercase().as_str() {
            "cmdorctrl" | "commandorcontrol" => mods |= CMD_OR_CTRL,
            "ctrl" | "control" => mods |= Modifiers::CONTROL,
            "alt" | "option" => mods |= Modifiers::ALT,
            "shift" => mods |= Modifiers::SHIFT,
            "meta" | "cmd" | "command" | "super" | "win" => mods |= Modifiers::SUPER,
            other => key_part = other.to_string(),
        }
    }
    let code = parse_key_code(&key_part)?;
    Some((mods, code))
}

fn parse_key_code(key: &str) -> Option<global_hotkey::hotkey::Code> {
    use global_hotkey::hotkey::Code;
    Some(match key {
        "a" => Code::KeyA,
        "b" => Code::KeyB,
        "c" => Code::KeyC,
        "d" => Code::KeyD,
        "e" => Code::KeyE,
        "f" => Code::KeyF,
        "g" => Code::KeyG,
        "h" => Code::KeyH,
        "i" => Code::KeyI,
        "j" => Code::KeyJ,
        "k" => Code::KeyK,
        "l" => Code::KeyL,
        "m" => Code::KeyM,
        "n" => Code::KeyN,
        "o" => Code::KeyO,
        "p" => Code::KeyP,
        "q" => Code::KeyQ,
        "r" => Code::KeyR,
        "s" => Code::KeyS,
        "t" => Code::KeyT,
        "u" => Code::KeyU,
        "v" => Code::KeyV,
        "w" => Code::KeyW,
        "x" => Code::KeyX,
        "y" => Code::KeyY,
        "z" => Code::KeyZ,
        "0" => Code::Digit0,
        "1" => Code::Digit1,
        "2" => Code::Digit2,
        "3" => Code::Digit3,
        "4" => Code::Digit4,
        "5" => Code::Digit5,
        "6" => Code::Digit6,
        "7" => Code::Digit7,
        "8" => Code::Digit8,
        "9" => Code::Digit9,
        "f1" => Code::F1,
        "f2" => Code::F2,
        "f3" => Code::F3,
        "f4" => Code::F4,
        "f5" => Code::F5,
        "f6" => Code::F6,
        "f7" => Code::F7,
        "f8" => Code::F8,
        "f9" => Code::F9,
        "f10" => Code::F10,
        "f11" => Code::F11,
        "f12" => Code::F12,
        "space" => Code::Space,
        "enter" | "return" => Code::Enter,
        "escape" | "esc" => Code::Escape,
        "tab" => Code::Tab,
        "backspace" => Code::Backspace,
        "delete" => Code::Delete,
        "insert" => Code::Insert,
        "home" => Code::Home,
        "end" => Code::End,
        "pageup" => Code::PageUp,
        "pagedown" => Code::PageDown,
        "left" => Code::ArrowLeft,
        "right" => Code::ArrowRight,
        "up" => Code::ArrowUp,
        "down" => Code::ArrowDown,
        _ => return None,
    })
}

/// OS helpers.
pub mod os {
    use super::*;

    /// Open a URL in the default browser.
    pub fn open_url(url: &str) -> Result<()> {
        #[cfg(target_os = "macos")]
        let status = std::process::Command::new("open").arg(url).status();
        #[cfg(target_os = "windows")]
        let status = std::process::Command::new("cmd")
            .args(["/c", "start", "", url])
            .status();
        #[cfg(target_os = "linux")]
        let status = std::process::Command::new("xdg-open").arg(url).status();
        #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
        let status: std::io::Result<std::process::ExitStatus> = Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "unsupported OS",
        ));

        match status {
            Ok(s) if s.success() => Ok(()),
            Ok(s) => Err(AppError::Platform(format!("open url exit {s}"))),
            Err(e) => Err(AppError::Platform(format!("open url: {e}"))),
        }
    }

    /// Open / focus an application by name.
    pub fn open_application(name: &str) -> Result<()> {
        #[cfg(target_os = "macos")]
        let status = std::process::Command::new("open")
            .arg("-a")
            .arg(name)
            .status();
        #[cfg(target_os = "windows")]
        let status = std::process::Command::new("cmd")
            .args(["/c", "start", "", name])
            .status();
        #[cfg(target_os = "linux")]
        let status = std::process::Command::new("gtk-launch")
            .arg(name.to_lowercase().replace(' ', "-"))
            .status()
            .or_else(|_| std::process::Command::new("xdg-open").arg(name).status());
        #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
        let status: std::io::Result<std::process::ExitStatus> = Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "unsupported OS",
        ));

        match status {
            Ok(s) if s.success() => Ok(()),
            Ok(s) => Err(AppError::Platform(format!("open app exit {s}"))),
            Err(e) => Err(AppError::Platform(format!("open app: {e}"))),
        }
    }
}

#[cfg(target_os = "macos")]
mod macos {
    use cocoa::appkit::{NSApp, NSApplicationActivationPolicyAccessory};
    use objc::{msg_send, sel, sel_impl};

    /// Set LSUIElement-style accessory activation policy: no Dock icon.
    pub fn set_activation_policy_accessory() {
        unsafe {
            let app = NSApp();
            let _: () = msg_send![app, setActivationPolicy: NSApplicationActivationPolicyAccessory];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_accelerator_basic() {
        let (mods, code) = parse_accelerator("CmdOrCtrl+Shift+D").unwrap();
        assert!(code == global_hotkey::hotkey::Code::KeyD);
        #[cfg(target_os = "macos")]
        {
            // CMD_OR_CTRL resolves to SUPER (Command) on macOS.
            assert!(mods.contains(global_hotkey::hotkey::Modifiers::SUPER));
            assert!(mods.contains(global_hotkey::hotkey::Modifiers::SHIFT));
        }
        #[cfg(not(target_os = "macos"))]
        {
            assert!(mods.contains(global_hotkey::hotkey::Modifiers::CONTROL));
        }
    }

    #[test]
    fn parse_accelerator_bad() {
        assert!(parse_accelerator("CmdOrCtrl+NotAKey").is_none());
    }
}
