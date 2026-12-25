//! How Inter and Noto Sans CJK are adjusted to sit where San Francisco and
//! PingFang sit in the reference frames. The numbers come from
//! `examples/calibrate.rs`.

use crate::text::{Style, Weight};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tuning {
    /// Font size multiplier.
    pub scale: f32,
    /// Additional horizontal scale of outlines and advances.
    pub x_scale: f32,
    /// Extra space after each glyph, in 1/1000 em.
    pub tracking: f32,
    pub wght: f32,
    pub opsz: f32,
    /// How far outlines grow on each side, in pixels: macOS thickens glyphs.
    pub dilate: f32,
}

impl Tuning {
    pub const PLAIN: Self = Self { scale: 1.0, x_scale: 1.0, tracking: 0.0, wght: 400.0, opsz: 14.0, dilate: 0.0 };
}

/// Space between ideographs and adjacent Latin text, in em.
pub const CJK_GAP: f32 = 1.0 / 6.0;

#[derive(Clone)]
pub struct Calibration {
    pub latin: HashMap<Style, Tuning>,
    pub cjk: HashMap<Style, Tuning>,
    /// Extra advance per ASCII character outside the clock, in 1/1000 em.
    pub advance: [f32; 128],
}

impl Calibration {
    pub fn empty() -> Self {
        Self { latin: HashMap::new(), cjk: HashMap::new(), advance: [0.0; 128] }
    }

    pub fn latin(&self, style: Style) -> Tuning {
        // Inter's capitals are 0.7275 em tall, San Francisco's 0.7046
        lookup(&self.latin, style).unwrap_or(Tuning {
            scale: 0.9685,
            wght: wght(style.weight),
            opsz: (style.size as f32).clamp(14.0, 32.0),
            dilate: 0.15,
            ..Tuning::PLAIN
        })
    }

    /// Extra advance and horizontal shift of a character, in 1/1000 em.
    pub fn spacing(&self, c: u8, style: Style) -> (f32, f32) {
        match c {
            b'0'..=b':' if style.size == CLOCK => CLOCK_DIGITS[(c - b'0') as usize],
            _ => (self.advance.get(c as usize).copied().unwrap_or(0.0), 0.0),
        }
    }

    pub fn cjk(&self, style: Style) -> Tuning {
        lookup(&self.cjk, style).unwrap_or(Tuning {
            wght: wght(style.weight).min(600.0),
            dilate: 0.15,
            ..Tuning::PLAIN
        })
    }
}

/// The entry for `style`, or that of the nearest size at an adjusted weight.
fn lookup(table: &HashMap<Style, Tuning>, style: Style) -> Option<Tuning> {
    let distance =
        |s: &Style| (s.size.abs_diff(style.size) as f32 + (wght(s.weight) - wght(style.weight)).abs() / 50.0, s.size);
    let (found, t) = table.iter().min_by(|a, b| distance(a.0).partial_cmp(&distance(b.0)).unwrap())?;
    Some(Tuning { wght: t.wght + wght(style.weight) - wght(found.weight), ..*t })
}

fn wght(weight: Weight) -> f32 {
    match weight {
        Weight::Regular => 400.0,
        Weight::Medium => 500.0,
        Weight::Semibold => 600.0,
        Weight::Bold => 700.0,
    }
}

/// Distance from the top of the line box to the baseline: San Francisco's
/// ascender, rounded. Lines that fall back to PingFang use the same baseline.
pub fn ascent(style: Style) -> i32 {
    (style.size as f32 * 0.9668).round() as i32
}

#[derive(PartialEq)]
enum Script {
    Latin,
    Cjk,
}
use Script::{Cjk, Latin};
use Weight::{Bold, Medium, Regular, Semibold};

/// Output of `examples/calibrate.rs`: size, weight, then the fields of
/// `Tuning` in order. The comment is the remaining error against the
/// reference, in 8-bit levels over the bounding box of the text.
#[rustfmt::skip]
const STYLES: &[(Script, u32, Weight, [f32; 6])] = &[
    (Latin, 24, Bold, [0.9801, 0.9833, 12.2, 653.7, 25.4, 0.31]), // rmse 14.7
    (Latin, 50, Bold, [0.9892, 0.9982, -3.5, 766.1, 23.9, 0.05]), // rmse 22.4
    (Latin, 46, Bold, [0.9892, 0.9851, -4.9, 777.0, 15.1, 0.14]), // rmse 25.0
    (Latin, 42, Bold, [0.9822, 0.9949, 6.6, 740.2, 26.1, 0.20]), // rmse 22.8
    (Latin, 66, Medium, [0.9800, 1.0306, -33.2, 516.4, 19.2, 0.25]), // rmse 18.9
    (Latin, 26, Semibold, [0.9929, 0.9542, 1.7, 601.0, 19.8, 0.29]), // rmse 18.0
    (Latin, 26, Medium, [0.9878, 0.9443, 18.4, 595.0, 31.0, 0.16]), // rmse 18.6
    (Latin, 22, Semibold, [0.9956, 0.9658, 8.3, 632.8, 18.3, 0.28]), // rmse 26.1
    (Latin, 22, Medium, [1.0045, 0.9621, -30.0, 589.7, 20.7, 0.08]), // rmse 5.0
    (Latin, 21, Medium, [0.9959, 0.9934, -24.0, 701.8, 23.7, 0.07]), // rmse 19.4
    (Latin, 18, Semibold, [0.9942, 0.9546, 0.7, 651.1, 25.1, 0.14]), // rmse 20.3
    (Latin, 19, Regular, [1.0050, 0.9422, -9.1, 497.6, 17.7, 0.06]), // rmse 9.5
    (Latin, 17, Medium, [0.9542, 1.0356, -43.1, 597.3, 14.7, 0.04]), // rmse 3.9
    (Latin, 15, Medium, [0.9737, 1.0405, 6.7, 579.9, 15.5, 0.09]), // rmse 11.5
    (Latin, 20, Medium, [0.9938, 0.9739, -14.6, 605.9, 14.6, 0.07]), // rmse 10.7
    (Latin, 20, Regular, [0.9891, 0.9967, 7.5, 792.2, 21.7, 0.00]), // rmse 14.2
    (Latin, 18, Regular, [0.9960, 0.9960, -18.4, 405.1, 19.4, 0.13]), // rmse 6.7
    (Latin, 17, Regular, [0.9682, 1.0057, -7.8, 441.4, 20.7, 0.12]), // rmse 11.1
    (Latin, 16, Regular, [1.0129, 0.9745, -3.2, 437.4, 20.6, 0.16]), // rmse 13.1
    (Latin, 15, Regular, [0.9757, 1.0277, -14.7, 470.9, 19.0, 0.03]), // rmse 6.0
    (Cjk, 16, Semibold, [0.9987, 0.9650, 15.3, 454.0, 14.0, 0.27]), // rmse 17.0
    (Cjk, 16, Regular, [1.0055, 0.9456, 41.4, 395.6, 14.0, 0.22]), // rmse 18.0
    (Cjk, 19, Regular, [0.9739, 0.9892, 29.5, 427.0, 14.0, 0.18]), // rmse 14.3
    (Cjk, 18, Semibold, [0.9364, 1.0599, -19.1, 635.3, 14.0, 0.15]), // rmse 19.6
    (Cjk, 21, Medium, [0.9602, 0.9852, 4.4, 479.2, 14.0, 0.36]), // rmse 19.2
    (Cjk, 17, Regular, [0.9568, 0.9741, 47.3, 363.6, 14.0, 0.16]), // rmse 6.9
    (Cjk, 20, Medium, [0.9386, 0.9599, 43.7, 472.9, 14.0, 0.28]), // rmse 12.8
    (Cjk, 46, Bold, [0.9377, 1.0104, 46.9, 585.1, 14.0, 0.49]), // rmse 25.0
];

/// The clock's font size. It takes its digit spacing from `CLOCK_DIGITS`.
pub const CLOCK: u32 = 66;

/// Extra advance and horizontal shift of `0` to `9` and `:` in the clock, in
/// 1/1000 em. They include San Francisco's kerning around the colons. Solved by
/// least squares from the positions of the digits in the reference frame and in
/// the six seconds of the reference animation.
const CLOCK_DIGITS: [(f32, f32); 11] = [
    (5.0, -4.0),
    (26.0, -39.0),
    (6.0, -4.0),
    (12.0, -13.0),
    (-24.0, -16.0),
    (24.0, 9.0),
    (35.0, -2.0),
    (-6.0, -3.0),
    (1.0, 3.0),
    (14.0, 15.0),
    (2.0, 3.0),
];

/// Differences between the letter widths of San Francisco and Inter.
#[rustfmt::skip]
const ADVANCES: &[(char, f32)] = &[
    ('-', 3.0), ('/', -3.0), ('4', -3.0), ('5', 12.0), ('6', -3.0), ('7', 6.0), ('8', 21.0), ('9', 6.0),
    ('C', 6.0), ('D', 21.0), ('E', -15.0), ('G', 6.0), ('L', 15.0), ('O', 12.0), ('P', -3.0), ('U', 6.0),
    ('b', 12.0), ('c', 6.0), ('h', -3.0), ('l', -6.0), ('n', 6.0), ('p', 6.0), ('s', 3.0), ('t', 12.0),
    ('v', -18.0), ('w', -9.0),
];

impl Default for Calibration {
    fn default() -> Self {
        let table = |script: Script| {
            let rows = STYLES.iter().filter(|r| r.0 == script);
            rows.map(|&(_, size, weight, [scale, x_scale, tracking, wght, opsz, dilate])| {
                (Style { size, weight }, Tuning { scale, x_scale, tracking, wght, opsz, dilate })
            })
            .collect()
        };
        let mut advance = [0.0; 128];
        for &(c, a) in ADVANCES {
            advance[c as usize] = a;
        }
        Self { latin: table(Latin), cjk: table(Cjk), advance }
    }
}
