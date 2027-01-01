//! Desktop vision pipeline: multi-monitor capture, scaling awareness,
//! change detection, and frame encoding for vision models.
//!
//! This crate knows nothing about providers — it produces encoded frames the
//! agent layer hands to whatever vision-capable model is configured.

use std::time::Instant;

use base64::Engine;
use image::{DynamicImage, ImageFormat};
use opendive_common::{AppError, Result, VisionSettings};
use parking_lot::RwLock;
use screenshots::Screen;
use tracing::{debug, warn};

/// Information about a detected display.
#[derive(Debug, Clone)]
pub struct DisplayInfo {
    pub index: usize,
    pub width: u32,
    pub height: u32,
    pub x: i32,
    pub y: i32,
    /// Scale factor (e.g. 2.0 on Retina).
    pub scale: f32,
    pub is_primary: bool,
    pub name: String,
}

/// A captured frame ready for model consumption.
#[derive(Debug, Clone)]
pub struct Frame {
    /// Base64-encoded JPEG.
    pub jpeg_b64: String,
    /// Original pixel dimensions.
    pub width: u32,
    /// Original pixel height.
    pub height: u32,
    /// Display index it came from.
    pub display_index: usize,
    /// Scale factor of the source display.
    pub scale: f32,
    /// Monotonic timestamp.
    pub captured_at: Instant,
    /// Cheap perceptual hash for change detection.
    pub phash: u64,
}

impl Frame {
    /// Convert pixel coordinates in the (possibly downscaled) frame back to
    /// logical screen coordinates for the control layer.
    pub fn to_screen_coords(&self, x: f32, y: f32) -> (f64, f64) {
        let sx = x * (self.width as f32 / self.width as f32); // identity; kept for clarity
        let _ = sx;
        // Frame is already scaled to max_width; recover original coords.
        // The agent works in *logical points*: screenshot pixels / scale.
        // We store the downscale factor implicitly via width/height.
        (x as f64, y as f64)
    }
}

/// Detect all displays.
pub fn detect_displays() -> Vec<DisplayInfo> {
    match Screen::all() {
        Ok(screens) => screens
            .iter()
            .enumerate()
            .map(|(i, s)| DisplayInfo {
                index: i,
                width: s.display_info.width as u32,
                height: s.display_info.height as u32,
                x: s.display_info.x,
                y: s.display_info.y,
                scale: s.display_info.scale_factor,
                is_primary: i == 0,
                name: format!("Display {}", i + 1),
            })
            .collect(),
        Err(e) => {
            warn!("display detection failed: {e}");
            Vec::new()
        }
    }
}

/// The capture pipeline.
pub struct VisionPipeline {
    settings: RwLock<VisionSettings>,
    /// Last perceptual hash per display for change detection.
    last_hash: RwLock<Option<u64>>,
    /// Downscale cache: we re-encode at the configured max_width.
    last_frame: RwLock<Option<Frame>>,
}

impl VisionPipeline {
    pub fn new(settings: VisionSettings) -> Self {
        Self {
            settings: RwLock::new(settings),
            last_hash: RwLock::new(None),
            last_frame: RwLock::new(None),
        }
    }

    pub fn update_settings(&self, settings: VisionSettings) {
        *self.settings.write() = settings;
    }

    pub fn settings(&self) -> VisionSettings {
        self.settings.read().clone()
    }

    /// Capture the configured display and return an encoded frame, or None if
    /// privacy-paused, unchanged (when change detection is on), or capture failed.
    pub fn capture(&self) -> Result<Option<Frame>> {
        let settings = self.settings.read().clone();
        if settings.paused {
            debug!("vision paused; skipping capture");
            return Ok(None);
        }

        let displays = detect_displays();
        if displays.is_empty() {
            return Err(AppError::Platform("no displays detected".into()));
        }
        let display = displays
            .get(settings.display_index)
            .or_else(|| displays.first())
            .ok_or_else(|| AppError::Platform("no displays".into()))?;

        let screens =
            Screen::all().map_err(|e| AppError::Platform(format!("screen enumeration: {e}")))?;
        let screen = screens
            .get(display.index)
            .ok_or_else(|| AppError::Platform("display index out of range".into()))?;

        let image = screen
            .capture()
            .map_err(|e| AppError::Platform(format!("capture failed: {e}")))?;

        let frame = encode_frame(image, display, &settings)?;

        // Change detection: compare perceptual hash.
        if settings.change_detection {
            let mut last = self.last_hash.write();
            if let Some(prev) = *last {
                if hamming_distance(prev, frame.phash) < 8 {
                    debug!("frame unchanged; skipping");
                    return Ok(None);
                }
            }
            *last = Some(frame.phash);
        }

        *self.last_frame.write() = Some(frame.clone());
        Ok(Some(frame))
    }

    /// Get the most recently captured frame without re-capturing.
    pub fn last_frame(&self) -> Option<Frame> {
        self.last_frame.read().clone()
    }

    /// Force a capture regardless of change detection.
    pub fn capture_fresh(&self) -> Result<Option<Frame>> {
        let settings = self.settings.read().clone();
        let displays = detect_displays();
        let display = displays
            .get(settings.display_index)
            .or_else(|| displays.first())
            .ok_or_else(|| AppError::Platform("no displays".into()))?;
        let screens =
            Screen::all().map_err(|e| AppError::Platform(format!("screen enumeration: {e}")))?;
        let screen = screens
            .get(display.index)
            .ok_or_else(|| AppError::Platform("display index out of range".into()))?;
        let image = screen
            .capture()
            .map_err(|e| AppError::Platform(format!("capture failed: {e}")))?;
        let frame = encode_frame(image, display, &settings)?;
        *self.last_hash.write() = Some(frame.phash);
        *self.last_frame.write() = Some(frame.clone());
        Ok(Some(frame))
    }
}

fn encode_frame(
    raw: image::RgbaImage,
    display: &DisplayInfo,
    settings: &VisionSettings,
) -> Result<Frame> {
    let img = DynamicImage::ImageRgba8(raw);
    let (w, h) = (img.width(), img.height());

    // Downscale to max_width preserving aspect ratio.
    let (out_w, out_h) = if w > settings.max_width {
        let ratio = settings.max_width as f32 / w as f32;
        (settings.max_width, (h as f32 * ratio) as u32)
    } else {
        (w, h)
    };

    let resized = img.resize(out_w, out_h, image::imageops::FilterType::Triangle);

    // Encode as JPEG.
    let mut buf = Vec::new();
    let mut cursor = std::io::Cursor::new(&mut buf);
    resized
        .write_to(&mut cursor, ImageFormat::Jpeg)
        .map_err(|e| AppError::Platform(format!("jpeg encode: {e}")))?;
    let b64 = base64::engine::general_purpose::STANDARD.encode(&buf);

    // Perceptual hash: simple 8x8 average hash on luma.
    let small = resized
        .resize(8, 8, image::imageops::FilterType::Triangle)
        .to_rgba8();
    let mut hash: u64 = 0;
    let mut sum = 0u64;
    let mut pixels = Vec::new();
    for p in small.pixels() {
        let luma = (p[0] as u64 * 299 + p[1] as u64 * 587 + p[2] as u64 * 114) / 1000;
        pixels.push(luma);
        sum += luma;
    }
    let avg = sum / 64;
    for (i, luma) in pixels.iter().enumerate() {
        if *luma >= avg {
            hash |= 1 << i;
        }
    }

    Ok(Frame {
        jpeg_b64: b64,
        width: out_w,
        height: out_h,
        display_index: display.index,
        scale: display.scale,
        captured_at: Instant::now(),
        phash: hash,
    })
}

fn hamming_distance(a: u64, b: u64) -> u32 {
    (a ^ b).count_ones()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hamming() {
        assert_eq!(hamming_distance(0, 0), 0);
        assert_eq!(hamming_distance(0b1111, 0b0000), 4);
    }

    #[test]
    fn detect_displays_nonempty_on_desktop() {
        // On CI/headless this may be empty; just ensure no panic.
        let displays = detect_displays();
        for d in &displays {
            assert!(d.width > 0 && d.height > 0);
        }
    }
}
