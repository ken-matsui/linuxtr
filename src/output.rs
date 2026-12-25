//! Turns a rendered frame into the JPEG the panel shows.

use crate::canvas::Canvas;
use crate::color::{srgb_decode, srgb_encode};
use jpeg_encoder::{ColorType, Encoder, SamplingFactor};

/// The firmware silently drops larger frames.
const MAX_BYTES: usize = 450_000;

pub struct Output {
    brightness: [u8; 256],
    upside_down: bool,
    rgb: Vec<u8>,
    jpeg: Vec<u8>,
}

impl Output {
    /// `brightness` is MacTR's level, 1 (unchanged) to 10.
    pub fn new(brightness: u8, upside_down: bool) -> Self {
        // MacTR brightens with a CIColorMatrix, which works on linear light
        let factor = 1.0 + (brightness as f64 - 1.0) * 0.3;
        let level = |i| srgb_encode((srgb_decode(i as f64 / 255.0) * factor).min(1.0)) * 255.0;
        Self {
            brightness: std::array::from_fn(|i| level(i).round() as u8),
            upside_down,
            rgb: Vec::new(),
            jpeg: Vec::new(),
        }
    }

    pub fn encode(&mut self, canvas: &Canvas) -> &[u8] {
        self.rgb.clear();
        let pixels = canvas.data.as_chunks::<4>().0.iter();
        let convert = |p: &[u8; 4]| [p[0], p[1], p[2]].map(|v| self.brightness[v as usize]);
        // The panel is mounted upside down, so an upright image is a rotated one
        if self.upside_down {
            self.rgb.extend(pixels.flat_map(convert));
        } else {
            self.rgb.extend(pixels.rev().flat_map(convert));
        }
        for quality in (30..=90).rev().step_by(5) {
            self.jpeg.clear();
            let mut encoder = Encoder::new(&mut self.jpeg, quality);
            // Reduced chroma fringes saturated edges on the panel
            encoder.set_sampling_factor(SamplingFactor::R_4_4_4);
            encoder
                .encode(&self.rgb, canvas.width as u16, canvas.height as u16, ColorType::Rgb)
                .expect("encoding into memory");
            if self.jpeg.len() <= MAX_BYTES {
                break;
            }
        }
        &self.jpeg
    }

    /// The frame that was encoded last.
    pub fn jpeg(&self) -> &[u8] {
        &self.jpeg
    }
}
