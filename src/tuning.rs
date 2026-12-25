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
    /// Extra advance per ASCII character, in 1/1000 em.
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

    pub fn cjk(&self, style: Style) -> Tuning {
        lookup(&self.cjk, style).unwrap_or(Tuning { wght: wght(style.weight).min(600.0), dilate: 0.15, ..Tuning::PLAIN })
    }
}

/// The entry for `style`, or that of the nearest size at an adjusted weight.
fn lookup(table: &HashMap<Style, Tuning>, style: Style) -> Option<Tuning> {
    let distance = |s: &Style| (s.size.abs_diff(style.size) as f32 + (wght(s.weight) - wght(style.weight)).abs() / 50.0, s.size);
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
    (Latin, 24, Bold, [0.9821, 0.9843, 7.2, 656.8, 24.0, 0.29]), // rmse 13.7
    (Latin, 50, Bold, [0.9858, 0.9831, -1.4, 765.8, 29.5, 0.05]), // rmse 23.6
    (Latin, 46, Bold, [0.9886, 1.0048, -6.8, 735.1, 15.6, 0.18]), // rmse 23.4
    (Latin, 42, Bold, [0.9822, 0.9949, 6.6, 740.2, 26.1, 0.20]), // rmse 22.8
    (Latin, 66, Medium, [0.9859, 1.0291, -39.7, 563.3, 19.9, 0.01]), // rmse 34.3
    (Latin, 26, Semibold, [0.9944, 0.9567, -0.1, 602.3, 20.5, 0.28]), // rmse 17.2
    (Latin, 26, Medium, [0.9914, 0.9395, 20.9, 589.2, 31.5, 0.25]), // rmse 20.0
    (Latin, 22, Semibold, [0.9961, 0.9705, 4.7, 652.1, 19.3, 0.24]), // rmse 26.1
    (Latin, 22, Medium, [1.0013, 0.9718, -33.3, 591.1, 20.4, 0.08]), // rmse 3.9
    (Latin, 21, Medium, [0.9986, 0.9876, -25.2, 731.0, 24.2, 0.04]), // rmse 20.8
    (Latin, 18, Semibold, [0.9895, 0.9438, 13.4, 667.0, 28.3, 0.18]), // rmse 20.7
    (Latin, 19, Regular, [1.0045, 0.9459, -8.7, 503.1, 18.3, 0.06]), // rmse 9.6
    (Latin, 17, Medium, [0.9548, 1.0322, -40.7, 611.5, 14.0, 0.03]), // rmse 3.9
    (Latin, 15, Medium, [0.9736, 1.0514, -6.5, 582.8, 14.0, 0.08]), // rmse 10.9
    (Latin, 20, Medium, [0.9957, 0.9778, -18.3, 604.3, 15.6, 0.07]), // rmse 10.7
    (Latin, 20, Regular, [0.9891, 0.9967, 7.5, 792.2, 21.7, 0.00]), // rmse 14.2
    (Latin, 18, Regular, [0.9957, 0.9967, -21.9, 409.3, 18.1, 0.12]), // rmse 6.0
    (Latin, 17, Regular, [0.9660, 1.0034, -1.0, 448.5, 22.3, 0.13]), // rmse 11.2
    (Latin, 16, Regular, [1.0192, 0.9705, -3.2, 452.4, 21.8, 0.15]), // rmse 13.5
    (Latin, 15, Regular, [0.9711, 1.0189, 7.8, 408.3, 21.5, 0.13]), // rmse 6.8
    (Cjk, 16, Semibold, [0.9987, 0.9650, 15.3, 454.0, 14.0, 0.27]), // rmse 17.0
    (Cjk, 16, Regular, [1.0055, 0.9456, 41.4, 395.6, 14.0, 0.22]), // rmse 18.0
    (Cjk, 19, Regular, [0.9780, 0.9845, 29.7, 466.0, 14.0, 0.11]), // rmse 14.2
    (Cjk, 18, Semibold, [0.9352, 1.0505, -8.0, 539.8, 14.0, 0.24]), // rmse 19.8
    (Cjk, 21, Medium, [0.9566, 0.9889, 6.7, 460.6, 14.0, 0.37]), // rmse 18.7
    (Cjk, 17, Regular, [0.9570, 0.9756, 44.6, 381.8, 14.0, 0.16]), // rmse 7.0
    (Cjk, 20, Medium, [0.9416, 0.9672, 31.4, 540.7, 14.0, 0.19]), // rmse 12.9
    (Cjk, 46, Bold, [0.9384, 1.0271, 50.0, 585.0, 14.0, 0.43]), // rmse 24.4
];

/// Differences between the letter widths of San Francisco and Inter.
#[rustfmt::skip]
const ADVANCES: &[(char, f32)] = &[
    ('-', 3.0), ('/', -3.0), ('1', 12.0), ('4', -6.0), ('5', 12.0), ('6', -6.0), ('7', 12.0), ('8', 9.0),
    ('9', 3.0), ('B', -3.0), ('C', 6.0), ('D', 30.0), ('E', -21.0), ('G', 9.0), ('L', 15.0), ('M', -3.0),
    ('N', 3.0), ('O', 15.0), ('P', -3.0), ('R', 9.0), ('U', 12.0), ('b', 6.0), ('c', 12.0), ('d', -12.0),
    ('g', 6.0), ('k', 9.0), ('l', -3.0), ('m', -3.0), ('o', -6.0), ('s', 6.0), ('t', 6.0), ('u', -6.0),
    ('v', -18.0),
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
