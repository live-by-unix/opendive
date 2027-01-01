//! Live guidance overlay: transparent, click-through, always-on-top window
//! that renders circles, arrows, highlights, bounding boxes, labels and text
//! instructions on top of the user's desktop.
//!
//! The overlay is rendered by OpenDive — it is never baked into screenshots.

#![allow(deprecated, unexpected_cfgs)] // cocoa FFI bindings are deprecated upstream; objc2 migration tracked
use std::sync::Arc;

use opendive_common::OverlayShape;
use parking_lot::RwLock;
use softbuffer::{Context, Surface};
use tracing::warn;
use winit::dpi::LogicalSize;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::{Window, WindowAttributes};

/// Shared overlay state between the agent and the render thread.
#[derive(Default)]
pub struct OverlayState {
    pub shapes: Vec<OverlayShape>,
    pub visible: bool,
    /// Instruction banner text shown at top of screen.
    pub banner: Option<String>,
}

pub type SharedOverlay = Arc<RwLock<OverlayState>>;

pub fn shared_state() -> SharedOverlay {
    Arc::new(RwLock::new(OverlayState::default()))
}

/// Show/hide/update the overlay. Safe to call from any thread.
pub fn set_shapes(state: &SharedOverlay, shapes: Vec<OverlayShape>) {
    state.write().shapes = shapes;
}

pub fn set_banner(state: &SharedOverlay, text: Option<String>) {
    state.write().banner = text;
}

pub fn clear(state: &SharedOverlay) {
    let mut s = state.write();
    s.shapes.clear();
    s.banner = None;
    s.visible = false;
}

pub fn show(state: &SharedOverlay) {
    state.write().visible = true;
}

pub fn hide(state: &SharedOverlay) {
    state.write().visible = false;
}

// ---------------------------------------------------------------------------
// Renderer
// ---------------------------------------------------------------------------

struct OverlayApp {
    window: Option<Arc<Window>>,
    surface: Option<Surface<Arc<Window>, Arc<Window>>>,
    context: Option<Context<Arc<Window>>>,
    state: SharedOverlay,
    size: (u32, u32),
}

impl OverlayApp {
    fn draw(&mut self) {
        let (Some(_window), Some(surface), Some(_context)) =
            (&self.window, &mut self.surface, &self.context)
        else {
            return;
        };
        let state = self.state.read().clone_state();
        let Ok(mut buf) = surface.buffer_mut() else {
            return;
        };
        if !state.visible {
            buf.fill(0);
            let _ = buf.present();
            return;
        }

        let (w, h) = self.size;
        let mut pixels = vec![0u32; (w * h) as usize];
        render_shapes(&mut pixels, w, h, &state.shapes, state.banner.as_deref());
        let n = buf.len().min(pixels.len());
        buf[..n].copy_from_slice(&pixels[..n]);
        let _ = buf.present();
    }
}

trait CloneState {
    fn clone_state(&self) -> OverlayState;
}

impl CloneState for parking_lot::RwLockReadGuard<'_, OverlayState> {
    fn clone_state(&self) -> OverlayState {
        OverlayState {
            shapes: self.shapes.clone(),
            visible: self.visible,
            banner: self.banner.clone(),
        }
    }
}

// Simple 2D rasterizer: draws filled shapes into an RGBA buffer.
fn render_shapes(
    pixels: &mut [u32],
    w: u32,
    h: u32,
    shapes: &[OverlayShape],
    banner: Option<&str>,
) {
    let set = |pixels: &mut [u32], x: i32, y: i32, color: u32| {
        if x >= 0 && y >= 0 && (x as u32) < w && (y as u32) < h {
            let idx = (y as u32 * w + x as u32) as usize;
            // Alpha-blend over existing.
            let src_a = (color >> 24) & 0xff;
            let dst = pixels[idx];
            let dst_a = (dst >> 24) & 0xff;
            let out_a = src_a + dst_a * (255 - src_a) / 255;
            if out_a == 0 {
                pixels[idx] = 0;
                return;
            }
            let blend = |s: u32, d: u32| -> u32 {
                (s * src_a + d * dst_a * (255 - src_a) / 255) / out_a.max(1)
            };
            let r = blend((color >> 16) & 0xff, (dst >> 16) & 0xff);
            let g = blend((color >> 8) & 0xff, (dst >> 8) & 0xff);
            let b = blend(color & 0xff, dst & 0xff);
            pixels[idx] = (out_a << 24) | (r << 16) | (g << 8) | b;
        }
    };

    const ACCENT: u32 = 0xCC_33_66_FF; // pinkish, semi-transparent
    const ACCENT_SOLID: u32 = 0xFF_33_66_FF;
    const TEXT_BG: u32 = 0xCC_1A_1A_2E;

    for shape in shapes {
        match shape {
            OverlayShape::Circle { x, y, r } => {
                let (cx, cy, rad) = (*x as i32, *y as i32, *r as i32);
                for dy in -rad..=rad {
                    for dx in -rad..=rad {
                        if dx * dx + dy * dy <= rad * rad {
                            // ring: only edge pixels
                            let d = (dx * dx + dy * dy) as f32;
                            let inner = (rad - 3).max(0) as f32;
                            if d >= inner * inner {
                                set(pixels, cx + dx, cy + dy, ACCENT_SOLID);
                            }
                        }
                    }
                }
            }
            OverlayShape::Highlight { x, y, w: bw, h: bh }
            | OverlayShape::BoundingBox { x, y, w: bw, h: bh } => {
                let (x0, y0) = (*x as i32, *y as i32);
                let (x1, y1) = (x0 + *bw as i32, y0 + *bh as i32);
                let t = 3;
                for yy in y0..=y1 {
                    for xx in x0..=x1 {
                        let on_border = xx < x0 + t || xx > x1 - t || yy < y0 + t || yy > y1 - t;
                        if on_border {
                            set(pixels, xx, yy, ACCENT_SOLID);
                        } else {
                            set(pixels, xx, yy, ACCENT);
                        }
                    }
                }
            }
            OverlayShape::Arrow { x1, y1, x2, y2 } => {
                draw_line(
                    pixels,
                    w,
                    h,
                    *x1 as i32,
                    *y1 as i32,
                    *x2 as i32,
                    *y2 as i32,
                    ACCENT_SOLID,
                );
                // arrowhead
                let dx = *x2 as i32 - *x1 as i32;
                let dy = *y2 as i32 - *y1 as i32;
                let len = ((dx * dx + dy * dy) as f32).sqrt().max(1.0);
                let ux = dx as f32 / len;
                let uy = dy as f32 / len;
                for s in [-1.0f32, 1.0] {
                    let ex = *x2 as i32 + (ux * 14.0 + uy * 10.0 * s) as i32;
                    let ey = *y2 as i32 + (uy * 14.0 - ux * 10.0 * s) as i32;
                    draw_line(pixels, w, h, *x2 as i32, *y2 as i32, ex, ey, ACCENT_SOLID);
                }
            }
            OverlayShape::Label { x, y, text } | OverlayShape::Text { x, y, text } => {
                draw_text(pixels, w, h, *x as i32, *y as i32, text, ACCENT_SOLID);
            }
            OverlayShape::Pointer { x, y } => {
                // Draw a small pointer triangle.
                let (cx, cy) = (*x as i32, *y as i32);
                for dy in 0..12 {
                    for dx in 0..8 {
                        if dy > dx * 2 / 3 + 2 {
                            set(pixels, cx + dx, cy + dy, ACCENT_SOLID);
                        }
                    }
                }
            }
        }
    }

    if let Some(text) = banner {
        // Top banner.
        let banner_h = 40u32;
        for yy in 0..banner_h.min(h) {
            for xx in 0..w {
                set(pixels, xx as i32, yy as i32, TEXT_BG);
            }
        }
        draw_text(pixels, w, h, 12, 12, text, 0xFF_FF_FF_FF);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_line(pixels: &mut [u32], w: u32, h: u32, x0: i32, y0: i32, x1: i32, y1: i32, color: u32) {
    let dx = (x1 - x0).abs();
    let dy = -(y1 - y0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;
    let (mut x, mut y) = (x0, y0);
    loop {
        if x >= 0 && y >= 0 && (x as u32) < w && (y as u32) < h {
            let idx = (y as u32 * w + x as u32) as usize;
            pixels[idx] = color;
        }
        if x == x1 && y == y1 {
            break;
        }
        let e2 = 2 * err;
        if e2 >= dy {
            err += dy;
            x += sx;
        }
        if e2 <= dx {
            err += dx;
            y += sy;
        }
    }
}

// Minimal bitmap font for overlay text (5x7 for ASCII subset).
fn draw_text(pixels: &mut [u32], w: u32, h: u32, x: i32, y: i32, text: &str, color: u32) {
    // Use a tiny built-in 5x7 font for common chars; fallback to block.
    let mut cx = x;
    for ch in text.chars().take(80) {
        let glyph = glyph_for(ch);
        for (row, bits) in glyph.iter().enumerate() {
            for col in 0..5 {
                if bits & (1 << (4 - col)) != 0 {
                    let px = cx + col;
                    let py = y + row as i32;
                    if px >= 0 && py >= 0 && (px as u32) < w && (py as u32) < h {
                        let idx = (py as u32 * w + px as u32) as usize;
                        pixels[idx] = color;
                    }
                }
            }
        }
        cx += 6;
    }
}

fn glyph_for(ch: char) -> [u8; 7] {
    match ch.to_ascii_lowercase() {
        'a' => [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'b' => [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
        'c' => [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
        'd' => [0x1E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x1E],
        'e' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
        'f' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10],
        'g' => [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0F],
        'h' => [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'i' => [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
        'j' => [0x07, 0x02, 0x02, 0x02, 0x02, 0x12, 0x0C],
        'k' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
        'l' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
        'm' => [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11],
        'n' => [0x11, 0x19, 0x15, 0x13, 0x11, 0x11, 0x11],
        'o' => [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'p' => [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10],
        'q' => [0x0E, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0D],
        'r' => [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
        's' => [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E],
        't' => [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        'u' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'v' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04],
        'w' => [0x11, 0x11, 0x11, 0x15, 0x15, 0x1B, 0x11],
        'x' => [0x11, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x11],
        'y' => [0x11, 0x11, 0x0A, 0x04, 0x04, 0x04, 0x04],
        'z' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1F],
        '0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
        '1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        '2' => [0x0E, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1F],
        '3' => [0x1F, 0x02, 0x04, 0x02, 0x01, 0x11, 0x0E],
        '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        '5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
        '6' => [0x06, 0x08, 0x10, 0x1E, 0x11, 0x11, 0x0E],
        '7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        '9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C],
        ' ' => [0; 7],
        '.' => [0; 7],                                   // simplified
        _ => [0x1F, 0x11, 0x04, 0x04, 0x04, 0x00, 0x04], // fallback '?'
    }
}

// ---------------------------------------------------------------------------
// Event loop — run in a dedicated thread
// ---------------------------------------------------------------------------

pub fn run_overlay(state: SharedOverlay) {
    let event_loop = EventLoop::new().expect("event loop");
    let state2 = state.clone();
    event_loop
        .run_app(&mut OverlayApp {
            window: None,
            surface: None,
            context: None,
            state: state2,
            size: (0, 0),
        })
        .unwrap_or_else(|e| {
            warn!("overlay event loop exited: {e}");
        });
}

impl winit::application::ApplicationHandler for OverlayApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attrs = WindowAttributes::default()
            .with_title("OpenDive Overlay")
            .with_inner_size(LogicalSize::new(1920.0, 1080.0))
            .with_transparent(true)
            .with_decorations(false)
            .with_window_level(winit::window::WindowLevel::AlwaysOnTop)
            .with_visible(false);
        let window = Arc::new(event_loop.create_window(attrs).expect("overlay window"));
        #[cfg(target_os = "macos")]
        {
            // Make the overlay click-through and non-activating.
            use raw_window_handle::HasWindowHandle;
            if let Ok(handle) = window.window_handle() {
                let raw = handle.as_raw();
                if let raw_window_handle::RawWindowHandle::AppKit(appkit) = raw {
                    unsafe {
                        overlay_macos::configure(appkit.ns_view.as_ptr());
                    }
                }
            }
        }
        let context = Context::new(window.clone()).expect("softbuffer context");
        let surface = Surface::new(&context, window.clone()).expect("softbuffer surface");
        self.size = window.inner_size().into();
        self.window = Some(window);
        self.surface = Some(surface);
        self.context = Some(context);
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _id: winit::window::WindowId,
        event: WindowEvent,
    ) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::RedrawRequested => self.draw(),
            WindowEvent::Resized(size) => {
                self.size = (size.width, size.height);
                if let (Some(s), Some(_)) = (&mut self.surface, &self.context) {
                    let _ = s.resize(
                        std::num::NonZeroU32::new(size.width.max(1)).unwrap(),
                        std::num::NonZeroU32::new(size.height.max(1)).unwrap(),
                    );
                }
                self.draw();
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, _event_loop: &ActiveEventLoop) {
        // Continuous redraw while visible for smooth updates.
        if self.state.read().visible {
            if let Some(w) = &self.window {
                w.request_redraw();
            }
        }
        _event_loop.set_control_flow(ControlFlow::Wait);
    }
}

#[cfg(target_os = "macos")]
mod overlay_macos {
    use cocoa::base::{id, nil, YES};
    use objc::{msg_send, sel, sel_impl};

    /// Configure the NSWindow to ignore mouse events, float above everything,
    /// and not steal focus.
    pub unsafe fn configure(ns_view: *mut std::ffi::c_void) {
        let view: id = ns_view as id;
        let window: id = msg_send![view, window];
        if window == nil {
            return;
        }
        let _: () = msg_send![window, setIgnoresMouseEvents: YES];
        // NSFloatingWindowLevel
        let _: () = msg_send![window, setLevel: 3i64];
        // Non-activating panel behavior is approximated by keeping the app
        // accessory; also hide from dock via activation policy set by app.
        let _: () =
            msg_send![window, setCollectionBehavior: (1usize << 1) | (1usize << 4) | (1usize << 6)];
    }
}
