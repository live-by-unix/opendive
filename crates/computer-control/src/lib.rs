//! Computer control: real mouse and keyboard input via platform APIs.
//!
//! Coordinates: the vision pipeline produces frames in *pixel* space. This
//! layer converts to the OS cursor's logical coordinate space using the
//! display scale factor, then drives `enigo` (CGEvent on macOS, SendInput on
//! Windows, X11/Wayland on Linux).

use std::collections::HashMap;
use std::time::Duration;

use enigo::{
    Axis, Button, Coordinate, Direction, Enigo, Key, Keyboard, Mouse, Settings as EnigoSettings,
};
use opendive_common::{AgentAction, AppError, Modifiers, MouseButton, Result};
use opendive_vision::DisplayInfo;
use parking_lot::Mutex;

/// Maps screenshot pixel coordinates to OS cursor coordinates.
pub struct CoordinateMapper {
    /// display_index → (origin_x, origin_y, scale)
    displays: Vec<DisplayInfo>,
}

impl CoordinateMapper {
    pub fn new(displays: Vec<DisplayInfo>) -> Self {
        Self { displays }
    }

    pub fn refresh(&mut self) {
        self.displays = opendive_vision::detect_displays();
    }

    /// Convert a point in screenshot pixels (as the model sees it) to OS
    /// logical coordinates. `frame_width`/`frame_height` are the dimensions of
    /// the frame the model was shown (may be downscaled from native).
    pub fn pixel_to_os(
        &self,
        display_index: usize,
        px: f64,
        py: f64,
        frame_w: u32,
        frame_h: u32,
    ) -> (i32, i32) {
        let display = self
            .displays
            .get(display_index)
            .or_else(|| self.displays.first());
        let Some(d) = display else {
            return (px as i32, py as i32);
        };

        // Frame pixels → native screenshot pixels → logical points.
        // Native screenshot pixels = frame pixels * (native_w / frame_w).
        // Logical points = native pixels / scale.
        let native_x = px * (d.width as f64 / frame_w.max(1) as f64);
        let native_y = py * (d.height as f64 / frame_h.max(1) as f64);
        let logical_x = native_x / d.scale as f64 + d.x as f64;
        let logical_y = native_y / d.scale as f64 + d.y as f64;
        (logical_x.round() as i32, logical_y.round() as i32)
    }
}

/// The desktop controller. One instance per app; enzo is not Sync so we wrap
/// in a Mutex and run calls on a blocking thread via tokio::task::spawn_blocking
/// where needed. For simplicity the executor calls methods directly.
pub struct ComputerController {
    enigo: Mutex<Enigo>,
    mapper: Mutex<CoordinateMapper>,
    /// Currently held keys for KeyDown/KeyUp pairing.
    held_keys: Mutex<HashMap<String, Key>>,
    /// Last known pointer position (logical coords).
    last_pos: Mutex<(i32, i32)>,
}

// enigo's macOS backend holds a raw CGEventSource pointer and is therefore
// !Send/!Sync by default. All access here is serialized through `enigo:
// Mutex<Enigo>` and CGEvent posting is thread-safe on macOS, so we assert
// Send+Sync to allow the controller to live on the async runtime.
unsafe impl Send for ComputerController {}
unsafe impl Sync for ComputerController {}

impl ComputerController {
    pub fn new() -> Result<Self> {
        let enigo = Enigo::new(&EnigoSettings::default())
            .map_err(|e| AppError::Platform(format!("input init failed: {e}")))?;
        let displays = opendive_vision::detect_displays();
        Ok(Self {
            enigo: Mutex::new(enigo),
            mapper: Mutex::new(CoordinateMapper::new(displays)),
            held_keys: Mutex::new(HashMap::new()),
            last_pos: Mutex::new((0, 0)),
        })
    }

    pub fn refresh_displays(&self) {
        self.mapper.lock().refresh();
    }

    /// Execute one validated action. `frame_w/h` describe the coordinate space
    /// the model used (screenshot frame dimensions).
    pub fn execute(
        &self,
        action: &AgentAction,
        display_index: usize,
        frame_w: u32,
        frame_h: u32,
    ) -> Result<()> {
        match action {
            AgentAction::MouseMove { x, y } => {
                let (ox, oy) = self.map(display_index, *x, *y, frame_w, frame_h);
                self.enigo
                    .lock()
                    .move_mouse(ox, oy, Coordinate::Abs)
                    .map_err(|e| AppError::Platform(format!("mouse move: {e}")))?;
                *self.last_pos.lock() = (ox, oy);
            }
            AgentAction::Click {
                button,
                x,
                y,
                double,
                modifiers,
            } => {
                let btn = to_enigo_button(*button);
                if let (Some(x), Some(y)) = (x, y) {
                    self.execute(
                        &AgentAction::MouseMove { x: *x, y: *y },
                        display_index,
                        frame_w,
                        frame_h,
                    )?;
                }
                if let Some(m) = modifiers {
                    self.apply_modifiers(m, Direction::Press)?;
                }
                let mut enigo = self.enigo.lock();
                enigo
                    .button(btn, Direction::Click)
                    .map_err(|e| AppError::Platform(format!("click: {e}")))?;
                if *double {
                    enigo
                        .button(btn, Direction::Click)
                        .map_err(|e| AppError::Platform(format!("double click: {e}")))?;
                }
                if let Some(m) = modifiers {
                    self.apply_modifiers(m, Direction::Release)?;
                }
            }
            AgentAction::KeyPress { key, modifiers } => {
                let k = parse_key(key)?;
                if let Some(m) = modifiers {
                    self.apply_modifiers(m, Direction::Press)?;
                }
                let mut enigo = self.enigo.lock();
                enigo
                    .key(k, Direction::Click)
                    .map_err(|e| AppError::Platform(format!("key: {e}")))?;
                if let Some(m) = modifiers {
                    self.apply_modifiers(m, Direction::Release)?;
                }
            }
            AgentAction::KeyDown { key } => {
                let k = parse_key(key)?;
                self.enigo
                    .lock()
                    .key(k, Direction::Press)
                    .map_err(|e| AppError::Platform(format!("key down: {e}")))?;
                self.held_keys.lock().insert(key.clone(), k);
            }
            AgentAction::KeyUp { key } => {
                let k = self
                    .held_keys
                    .lock()
                    .remove(key)
                    .unwrap_or_else(|| parse_key(key).unwrap_or(Key::Escape));
                self.enigo
                    .lock()
                    .key(k, Direction::Release)
                    .map_err(|e| AppError::Platform(format!("key up: {e}")))?;
            }
            AgentAction::TypeText { text } => {
                // enigo.text() types unicode text.
                self.enigo
                    .lock()
                    .text(text)
                    .map_err(|e| AppError::Platform(format!("type: {e}")))?;
            }
            AgentAction::Scroll { dx, dy, x, y } => {
                if let (Some(x), Some(y)) = (x, y) {
                    self.execute(
                        &AgentAction::MouseMove { x: *x, y: *y },
                        display_index,
                        frame_w,
                        frame_h,
                    )?;
                }
                let mut enigo = self.enigo.lock();
                // enigo scroll: positive length scrolls up/left? We map dy>0 → up.
                if *dy != 0.0 {
                    let len = (*dy as i32).clamp(-50, 50);
                    enigo
                        .scroll(len, Axis::Vertical)
                        .map_err(|e| AppError::Platform(format!("scroll: {e}")))?;
                }
                if *dx != 0.0 {
                    let len = (*dx as i32).clamp(-50, 50);
                    enigo
                        .scroll(len, Axis::Horizontal)
                        .map_err(|e| AppError::Platform(format!("scroll: {e}")))?;
                }
            }
            AgentAction::Drag {
                x1,
                y1,
                x2,
                y2,
                button,
            } => {
                let btn = to_enigo_button(*button);
                self.execute(
                    &AgentAction::MouseMove { x: *x1, y: *y1 },
                    display_index,
                    frame_w,
                    frame_h,
                )?;
                self.enigo
                    .lock()
                    .button(btn, Direction::Press)
                    .map_err(|e| AppError::Platform(format!("drag press: {e}")))?;
                // Move in steps for reliability.
                let steps = 20;
                for i in 1..=steps {
                    let t = i as f64 / steps as f64;
                    let x = x1 + (x2 - x1) * t;
                    let y = y1 + (y2 - y1) * t;
                    self.execute(
                        &AgentAction::MouseMove { x, y },
                        display_index,
                        frame_w,
                        frame_h,
                    )?;
                    std::thread::sleep(Duration::from_millis(10));
                }
                self.enigo
                    .lock()
                    .button(btn, Direction::Release)
                    .map_err(|e| AppError::Platform(format!("drag release: {e}")))?;
            }
            AgentAction::Wait { ms } => {
                let bounded = (*ms).min(10_000);
                std::thread::sleep(Duration::from_millis(bounded));
            }
            AgentAction::Observe
            | AgentAction::Finish { .. }
            | AgentAction::AskUser { .. }
            | AgentAction::RequestTakeover { .. }
            | AgentAction::OpenUrl { .. }
            | AgentAction::OpenApplication { .. }
            | AgentAction::WebSearch { .. }
            | AgentAction::WebScrape { .. }
            | AgentAction::Shell { .. } => {
                // Handled by the agent runtime, not the controller.
                return Err(AppError::ActionRejected(format!(
                    "action {:?} is not executable by ComputerController",
                    std::mem::discriminant(action)
                )));
            }
        }
        Ok(())
    }

    fn map(&self, display_index: usize, x: f64, y: f64, frame_w: u32, frame_h: u32) -> (i32, i32) {
        self.mapper
            .lock()
            .pixel_to_os(display_index, x, y, frame_w, frame_h)
    }

    fn apply_modifiers(&self, m: &Modifiers, dir: Direction) -> Result<()> {
        let mut enigo = self.enigo.lock();
        if m.ctrl {
            enigo.key(Key::Control, dir).ok();
        }
        if m.alt {
            enigo.key(Key::Alt, dir).ok();
        }
        if m.shift {
            enigo.key(Key::Shift, dir).ok();
        }
        if m.cmd {
            enigo.key(Key::Meta, dir).ok();
        }
        Ok(())
    }

    /// Current pointer position in logical coords.
    pub fn pointer_position(&self) -> (i32, i32) {
        *self.last_pos.lock()
    }

    /// Release all held keys (safety on cancel/error).
    pub fn release_all(&self) {
        let keys: Vec<Key> = self.held_keys.lock().drain().map(|(_, k)| k).collect();
        let mut enigo = self.enigo.lock();
        for k in keys {
            let _ = enigo.key(k, Direction::Release);
        }
    }
}

fn to_enigo_button(b: MouseButton) -> Button {
    match b {
        MouseButton::Left => Button::Left,
        MouseButton::Right => Button::Right,
        MouseButton::Middle => Button::Middle,
    }
}

/// Parse a key name like "enter", "cmd+c" handled elsewhere; single keys here.
pub fn parse_key(name: &str) -> Result<Key> {
    let k = match name.to_lowercase().as_str() {
        "enter" | "return" => Key::Return,
        "tab" => Key::Tab,
        "escape" | "esc" => Key::Escape,
        "backspace" => Key::Backspace,
        "delete" | "del" => Key::Delete,
        "space" => Key::Space,
        "up" => Key::UpArrow,
        "down" => Key::DownArrow,
        "left" => Key::LeftArrow,
        "right" => Key::RightArrow,
        "home" => Key::Home,
        "end" => Key::End,
        "pageup" => Key::PageUp,
        "pagedown" => Key::PageDown,
        "f1" => Key::F1,
        "f2" => Key::F2,
        "f3" => Key::F3,
        "f4" => Key::F4,
        "f5" => Key::F5,
        "f6" => Key::F6,
        "f7" => Key::F7,
        "f8" => Key::F8,
        "f9" => Key::F9,
        "f10" => Key::F10,
        "f11" => Key::F11,
        "f12" => Key::F12,
        "shift" => Key::Shift,
        "ctrl" | "control" => Key::Control,
        "alt" | "option" => Key::Alt,
        "cmd" | "command" | "meta" | "super" | "win" => Key::Meta,
        s if s.len() == 1 => {
            let c = s.chars().next().unwrap();
            match c {
                'a'..='z' => return Ok(Key::Unicode(c)),
                '0'..='9' => return Ok(Key::Unicode(c)),
                _ => return Err(AppError::InvalidInput(format!("unsupported key char: {c}"))),
            }
        }
        _ => return Err(AppError::InvalidInput(format!("unknown key: {name}"))),
    };
    Ok(k)
}

/// Handle a key combination string like "cmd+c", "ctrl+shift+t".
pub fn parse_combo(combo: &str) -> Result<(Vec<Key>, Key)> {
    let parts: Vec<&str> = combo.split('+').collect();
    if parts.is_empty() {
        return Err(AppError::InvalidInput("empty key combo".into()));
    }
    let main = parse_key(parts.last().unwrap())?;
    let mut mods = Vec::new();
    for p in &parts[..parts.len() - 1] {
        mods.push(parse_key(p)?);
    }
    Ok((mods, main))
}
