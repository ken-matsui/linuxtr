//! How Inter is adjusted to sit where San Francisco sits in MacTR's frames.
//!
//! The numbers were fitted to the reference images of both MacTR and m1ng-li's
//! version of it, by `examples/calibrate.rs` in commit 1492e81.

use crate::text::{Style, Weight};
use Weight::{Bold, Medium, Regular, Semibold};

#[derive(Clone, Copy)]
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

/// The entry of `STYLES` for `style`, or a similar one adjusted to its size and weight.
pub fn tuning(style: Style) -> Tuning {
    let distance =
        |size: u32, weight| size.abs_diff(style.size) as f32 + (wght(weight) - wght(style.weight)).abs() / 60.0;
    let &(size, weight, [scale, x_scale, spacing, weight_axis, opsz, dilate]) =
        STYLES.iter().min_by(|a, b| distance(a.0, a.1).total_cmp(&distance(b.0, b.1))).unwrap();
    Tuning {
        scale,
        x_scale,
        tracking: spacing + tracking(style.size) - tracking(size),
        wght: weight_axis + wght(style.weight) - wght(weight),
        opsz,
        dilate,
    }
}

/// Extra advance and horizontal shift of a character, in 1/1000 em.
pub fn spacing(c: u8, style: Style) -> (f32, f32) {
    match c {
        b'0'..=b':' if style.size >= CLOCK => CLOCK_DIGITS[(c - b'0') as usize],
        _ => (ADVANCES.iter().find(|a| a.0 == c as char).map_or(0.0, |a| a.1), 0.0),
    }
}

/// Distance from the top of the line box to the baseline: San Francisco's
/// ascender, rounded.
pub fn ascent(style: Style) -> i32 {
    (style.size as f32 * 0.9668).round() as i32
}

/// San Francisco's tracking at 10 to 24 points, in 1/1000 em, from Apple's
/// Human Interface Guidelines.
const TRACKING: [f32; 15] =
    [12.0, 6.0, 0.0, -6.0, -11.0, -16.0, -20.0, -26.0, -25.0, -24.0, -23.0, -18.0, -12.0, -4.0, 3.0];

fn tracking(size: u32) -> f32 {
    TRACKING[size.clamp(10, 24) as usize - 10]
}

fn wght(weight: Weight) -> f32 {
    match weight {
        Weight::Regular => 400.0,
        Weight::Medium => 500.0,
        Weight::Semibold => 600.0,
        Weight::Bold => 700.0,
    }
}

/// Size, weight, then the fields of `Tuning` in order. The comment is the
/// remaining error against the reference, in 8-bit levels over the bounding box
/// of the text.
#[rustfmt::skip]
const STYLES: &[(u32, Weight, [f32; 6])] = &[
    (56, Medium, [0.9818, 1.0196, -27.4, 541.1, 20.9, 0.15]), // rmse 18.1
    (50, Bold, [0.9873, 1.0026, -4.0, 759.4, 21.9, 0.06]), // rmse 21.5
    (30, Bold, [0.9888, 1.0139, -13.0, 775.6, 15.9, 0.13]), // rmse 13.0
    (24, Bold, [0.9736, 0.9830, 6.0, 651.3, 15.0, 0.37]), // rmse 21.2
    (22, Medium, [0.9974, 0.9860, -6.9, 565.5, 27.7, 0.15]), // rmse 13.3
    (20, Medium, [0.9900, 1.0021, -20.9, 536.3, 17.4, 0.17]), // rmse 12.7
    (20, Regular, [0.9823, 1.0077, -50.0, 535.7, 14.0, 0.12]), // rmse 15.8
    (19, Regular, [0.9961, 0.9994, -26.7, 476.7, 18.5, 0.09]), // rmse 16.2
    (18, Regular, [1.0047, 0.9694, -9.7, 501.3, 21.5, 0.02]), // rmse 9.0
    (18, Semibold, [0.9899, 0.9581, 3.5, 625.1, 26.8, 0.20]), // rmse 21.5
    (17, Medium, [0.9631, 1.0183, -28.8, 615.3, 16.3, 0.02]), // rmse 9.7
    (17, Regular, [0.9637, 1.0119, -25.4, 469.4, 14.2, 0.08]), // rmse 10.4
    (16, Regular, [1.0187, 0.9726, -9.2, 468.8, 20.5, 0.10]), // rmse 12.0
    (15, Medium, [0.9766, 1.0342, -8.0, 603.5, 14.6, 0.07]), // rmse 12.5
    (15, Regular, [0.9719, 0.9944, 2.2, 399.2, 18.6, 0.20]), // rmse 17.8
    (14, Regular, [0.9886, 1.0097, -22.8, 550.6, 18.1, 0.01]), // rmse 12.5
];

/// The font size from which text is a clock, spaced by `CLOCK_DIGITS`.
const CLOCK: u32 = 56;

/// Extra advance and horizontal shift of `0` to `9` and `:` in a clock, in
/// 1/1000 em. They include San Francisco's kerning around the colons. Solved by
/// least squares from the positions of the digits in the reference images.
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
