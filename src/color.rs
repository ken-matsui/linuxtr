//! MacTR's palette, converted the way CoreGraphics converts it.
//!
//! MacTR builds its colors with `CGColor(red:green:blue:alpha:)`, which means
//! Apple's *Generic RGB* space (gamma 1.8, its own primaries), not sRGB.
//! Drawing into the RGB bitmap converts them, so `(20, 23, 34)` in the Swift
//! source is `(26, 31, 45)` on screen. The conversion below reproduces the
//! reference frame to within rounding.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Color {
    /// sRGB levels, 0 to 255. Rounded only after `alpha` is applied.
    pub rgb: [f32; 3],
    pub alpha: f32,
}

impl Color {
    pub fn alpha(self, alpha: f32) -> Self {
        Self { alpha, ..self }
    }
}

/// Linear Generic RGB to linear sRGB, from the colorants of the two ICC profiles.
const GENERIC_TO_SRGB: [[f64; 3]; 3] =
    [[1.0252, -0.0263, 0.0012], [0.0194, 0.9479, 0.0327], [-0.0018, -0.0015, 1.0030]];

pub fn srgb_encode(v: f64) -> f64 {
    if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }
}

pub fn srgb_decode(v: f64) -> f64 {
    if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}

/// Generic RGB (0-255) to unrounded sRGB (0-255).
pub fn generic_to_srgb(c: [f64; 3]) -> [f64; 3] {
    let lin = c.map(|v| (v / 255.0).powf(1.8));
    GENERIC_TO_SRGB.map(|row| {
        let v: f64 = row.iter().zip(lin).map(|(m, l)| m * l).sum();
        srgb_encode(v.clamp(0.0, 1.0)) * 255.0
    })
}

fn generic(r: f64, g: f64, b: f64) -> Color {
    Color { rgb: generic_to_srgb([r, g, b]).map(|v| v as f32), alpha: 1.0 }
}

macro_rules! palette {
    ($($name:ident: $r:expr, $g:expr, $b:expr;)*) => {
        /// The colors of `DesignTokens.swift`, plus the few defined inline in the renderer.
        pub struct Palette { $(pub $name: Color,)* }
        impl Palette {
            pub fn new() -> Self {
                Self { $($name: generic($r as f64, $g as f64, $b as f64),)* }
            }
        }
    };
}

palette! {
    bg_top: 10, 12, 20;
    panel_bg: 20, 23, 34;
    border: 38, 42, 58;
    text_w: 230, 235, 245;
    text_s: 140, 148, 168;
    text_l: 100, 108, 130;
    text_d: 70, 76, 95;
    blue: 66, 133, 244;
    green: 52, 211, 153;
    green_d: 24, 95, 70;
    orange: 251, 191, 36;
    orange_d: 110, 84, 16;
    red: 239, 68, 68;
    red_d: 110, 30, 30;
    purple: 167, 139, 250;
    cyan: 34, 211, 238;
    magenta: 217, 70, 239;
    magenta_d: 80, 28, 90;
    claude: 217, 119, 87;
    bar_bg: 30, 34, 48;
    // Inline colors of MonitorRenderer.swift
    lightning: 255.0, 0.9 * 255.0, 0.15 * 255.0;
    paw: 244, 150, 174;
    keyboard: 210, 216, 230;
    outline: 30, 34, 48;
}

impl Default for Palette {
    fn default() -> Self {
        Self::new()
    }
}

impl Palette {
    pub fn percent(&self, pct: f64) -> (Color, Color) {
        match pct {
            p if p < 50.0 => (self.green, self.green_d),
            p if p < 75.0 => (self.orange, self.orange_d),
            _ => (self.red, self.red_d),
        }
    }

    /// CPU severity: 0 normal, 1 warning, 2 critical.
    pub fn severity(&self, level: u8) -> (Color, Color) {
        self.pressure(2 * level)
    }

    /// Memory severity: 1 normal, 2 warning, 4 critical, as on macOS.
    pub fn pressure(&self, level: u8) -> (Color, Color) {
        match level {
            4.. => (self.red, self.red_d),
            2.. => (self.orange, self.orange_d),
            _ => (self.green, self.green_d),
        }
    }
}
