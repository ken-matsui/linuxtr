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
            b'0'..=b':' if style.size >= CLOCK => CLOCK_DIGITS[(c - b'0') as usize],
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

/// San Francisco's tracking at 10 to 24 points, in 1/1000 em, from Apple's
/// Human Interface Guidelines.
const TRACKING: [f32; 15] =
    [12.0, 6.0, 0.0, -6.0, -11.0, -16.0, -20.0, -26.0, -25.0, -24.0, -23.0, -18.0, -12.0, -4.0, 3.0];

fn tracking(size: u32) -> f32 {
    TRACKING[size.clamp(10, 24) as usize - 10]
}

/// The entry for `style`, or a similar one adjusted to its size and weight.
fn lookup(table: &HashMap<Style, Tuning>, style: Style) -> Option<Tuning> {
    let distance =
        |s: &Style| (s.size.abs_diff(style.size) as f32 + (wght(s.weight) - wght(style.weight)).abs() / 60.0, s.size);
    let (found, t) = table.iter().min_by(|a, b| distance(a.0).partial_cmp(&distance(b.0)).unwrap())?;
    Some(Tuning {
        wght: t.wght + wght(style.weight) - wght(found.weight),
        tracking: t.tracking + tracking(style.size) - tracking(found.size),
        ..*t
    })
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
    (Latin, 66, Medium, [0.9802, 1.0300, -33.5, 518.0, 19.1, 0.24]), // rmse 18.8
    (Latin, 56, Medium, [0.9818, 1.0196, -27.4, 541.1, 20.9, 0.15]), // rmse 18.1
    (Latin, 50, Bold, [0.9873, 1.0026, -4.0, 759.4, 21.9, 0.06]), // rmse 21.5
    (Latin, 46, Bold, [0.9904, 0.9949, -10.5, 780.9, 18.5, 0.06]), // rmse 20.8
    (Latin, 42, Bold, [0.9817, 0.9833, 19.1, 740.1, 28.6, 0.23]), // rmse 21.9
    (Latin, 30, Bold, [0.9888, 1.0139, -13.0, 775.6, 15.9, 0.13]), // rmse 13.0
    (Latin, 26, Medium, [0.9916, 0.9324, 10.2, 585.4, 24.8, 0.21]), // rmse 18.2
    (Latin, 26, Semibold, [0.9918, 0.9630, 4.6, 583.7, 21.6, 0.33]), // rmse 18.7
    (Latin, 24, Bold, [0.9736, 0.9830, 6.0, 651.3, 15.0, 0.37]), // rmse 21.2
    (Latin, 22, Medium, [0.9974, 0.9860, -6.9, 565.5, 27.7, 0.15]), // rmse 13.3
    (Latin, 22, Semibold, [1.0004, 0.9491, 13.0, 701.4, 24.1, 0.18]), // rmse 28.2
    (Latin, 21, Medium, [0.9965, 1.0118, -39.6, 699.9, 22.0, 0.07]), // rmse 20.6
    (Latin, 20, Medium, [0.9900, 1.0021, -20.9, 536.3, 17.4, 0.17]), // rmse 12.7
    (Latin, 20, Regular, [0.9823, 1.0077, -50.0, 535.7, 14.0, 0.12]), // rmse 15.8
    (Latin, 19, Regular, [0.9961, 0.9994, -26.7, 476.7, 18.5, 0.09]), // rmse 16.2
    (Latin, 18, Regular, [1.0047, 0.9694, -9.7, 501.3, 21.5, 0.02]), // rmse 9.0
    (Latin, 18, Semibold, [0.9899, 0.9581, 3.5, 625.1, 26.8, 0.20]), // rmse 21.5
    (Latin, 17, Medium, [0.9631, 1.0183, -28.8, 615.3, 16.3, 0.02]), // rmse 9.7
    (Latin, 17, Regular, [0.9637, 1.0119, -25.4, 469.4, 14.2, 0.08]), // rmse 10.4
    (Latin, 16, Regular, [1.0187, 0.9726, -9.2, 468.8, 20.5, 0.10]), // rmse 12.0
    (Latin, 15, Medium, [0.9766, 1.0342, -8.0, 603.5, 14.6, 0.07]), // rmse 12.5
    (Latin, 15, Regular, [0.9719, 0.9944, 2.2, 399.2, 18.6, 0.20]), // rmse 17.8
    (Latin, 14, Regular, [0.9886, 1.0097, -22.8, 550.6, 18.1, 0.01]), // rmse 12.5
    (Cjk, 46, Bold, [0.9385, 0.9836, 49.9, 585.5, 14.0, 0.50]), // rmse 22.0
    (Cjk, 21, Medium, [0.9606, 0.9832, 5.9, 566.0, 14.0, 0.26]), // rmse 19.9
    (Cjk, 20, Medium, [0.9345, 0.9596, 28.6, 418.7, 14.0, 0.39]), // rmse 17.2
    (Cjk, 19, Regular, [0.9776, 0.9878, 27.7, 408.0, 14.0, 0.19]), // rmse 15.6
    (Cjk, 18, Semibold, [0.9299, 1.0642, -15.6, 599.3, 14.0, 0.17]), // rmse 20.1
    (Cjk, 17, Regular, [0.9564, 0.9792, 47.0, 353.7, 14.0, 0.16]), // rmse 6.5
    (Cjk, 16, Regular, [1.0060, 0.9445, 41.4, 411.7, 14.0, 0.20]), // rmse 18.0
    (Cjk, 16, Semibold, [0.9989, 0.9638, 15.5, 454.0, 14.0, 0.26]), // rmse 16.9
];

/// The font size from which text is a clock, spaced by `CLOCK_DIGITS`.
pub const CLOCK: u32 = 56;

/// Extra advance and horizontal shift of `0` to `9` and `:` in a clock, in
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
    ('-', 6.0), ('/', -3.0), ('0', 9.0), ('1', 39.0), ('2', 6.0), ('4', -3.0), ('5', 9.0), ('6', 9.0),
    ('7', -3.0), ('8', 21.0), ('9', -3.0), ('A', -18.0), ('B', 6.0), ('C', 12.0), ('D', 21.0), ('E', -15.0),
    ('F', -15.0), ('G', 18.0), ('L', 3.0), ('M', -9.0), ('N', 6.0), ('O', 6.0), ('R', 21.0), ('S', -27.0),
    ('T', -12.0), ('U', 15.0), ('Y', -33.0), ('b', 9.0), ('c', 9.0), ('d', -9.0), ('e', -3.0), ('g', -3.0),
    ('h', 3.0), ('i', -6.0), ('m', 6.0), ('n', -6.0), ('o', -9.0), ('p', 12.0), ('t', 24.0), ('u', -6.0),
    ('v', -18.0), ('w', -15.0), ('z', 15.0),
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
