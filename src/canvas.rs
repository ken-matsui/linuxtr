//! An opaque RGBA framebuffer with the few CoreGraphics operations MacTR uses.
//!
//! Coverage is exact area coverage and blending happens on the encoded values,
//! as in a CoreGraphics device RGB bitmap. The origin is the top left corner.

use crate::color::Color;
use zeno::{Cap, Command, Fill, Join, Mask, PathBuilder, Placement, Stroke, Style, Vector};

pub struct Canvas {
    pub width: usize,
    pub height: usize,
    /// RGBA, always opaque.
    pub data: Vec<u8>,
    mask: Vec<u8>,
}

/// Straight-alpha RGBA image.
pub struct Image {
    pub width: usize,
    pub height: usize,
    pub data: Vec<u8>,
}

#[derive(Clone, Copy)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

pub const fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect { x, y, w, h }
}

/// `v / 255`, rounded, for `v` up to 65535.
#[inline]
fn div255(v: u32) -> u32 {
    (v + 128 + ((v + 128) >> 8)) >> 8
}

/// Porter-Duff "over" on 8-bit premultiplied values, rounding where CoreGraphics does.
#[inline]
fn over(dst: u8, premultiplied: u32, alpha: u32) -> u8 {
    (premultiplied + div255(dst as u32 * (255 - alpha))).min(255) as u8
}

/// Thresholds of an ordered dither, as CoreGraphics applies to gradients.
const BAYER: [[u8; 4]; 4] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];

impl Canvas {
    pub fn new(width: usize, height: usize) -> Self {
        Self { width, height, data: vec![255; width * height * 4], mask: Vec::new() }
    }

    /// Vertical gradient between two colors given in unrounded sRGB levels.
    pub fn gradient(&mut self, top: [f64; 3], bottom: [f64; 3]) {
        let h = self.height as f64;
        for (y, row) in self.data.chunks_exact_mut(self.width * 4).enumerate() {
            let t = (y as f64 + 0.5) / h;
            let px: [f64; 3] = std::array::from_fn(|i| top[i] + (bottom[i] - top[i]) * t);
            for (x, p) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let threshold = (BAYER[y % 4][x % 4] as f64 + 0.5) / 16.0;
                for i in 0..3 {
                    p[i] = (px[i] + threshold) as u8;
                }
            }
        }
    }

    /// Blend `color` through a coverage mask.
    pub fn blend_mask(&mut self, mask: &[u8], at: Placement, color: Color) {
        let (w, h) = (self.width as i32, self.height as i32);
        let (x0, x1) = (at.left.max(0), (at.left + at.width as i32).min(w));
        if x0 >= x1 {
            return;
        }
        let alpha = (color.alpha * 255.0).round() as u32;
        let premultiplied = color.rgb.map(|c| (c as f32 * color.alpha).round() as u32);
        for y in at.top.max(0)..(at.top + at.height as i32).min(h) {
            let m = (y - at.top) as usize * at.width as usize;
            let cov = &mask[m + (x0 - at.left) as usize..m + (x1 - at.left) as usize];
            let d = (y * w) as usize * 4;
            let row = &mut self.data[d + x0 as usize * 4..d + x1 as usize * 4];
            for (p, &c) in row.as_chunks_mut::<4>().0.iter_mut().zip(cov) {
                if c == 0 {
                    continue;
                }
                let c = c as u32;
                let a = div255(alpha * c);
                for i in 0..3 {
                    p[i] = over(p[i], div255(premultiplied[i] * c), a);
                }
            }
        }
    }

    fn draw<'a>(&mut self, path: &[Command], style: impl Into<Style<'a>>, color: Color) {
        let mut mask = std::mem::take(&mut self.mask);
        mask.clear();
        let mut m = Mask::new(path);
        m.style(style);
        m.inspect(|format, w, h| mask.resize(format.buffer_size(w, h), 0));
        let at = m.render_into(&mut mask, None);
        self.blend_mask(&mask, at, color);
        self.mask = mask;
    }

    pub fn fill(&mut self, path: &[Command], color: Color) {
        self.draw(path, Fill::NonZero, color);
    }

    pub fn stroke(&mut self, path: &[Command], width: f32, cap: Cap, color: Color) {
        let join = if cap == Cap::Round { Join::Round } else { Join::Miter };
        self.draw(path, Stroke::new(width).cap(cap).join(join), color);
    }

    pub fn round_rect(&mut self, r: Rect, radius: f32, color: Color) {
        self.fill(&round_rect_path(r, radius), color);
    }

    pub fn ellipse(&mut self, r: Rect, color: Color) {
        self.fill(&ellipse_path(r), color);
    }

    pub fn line(&mut self, from: (f32, f32), to: (f32, f32), width: f32, color: Color) {
        self.stroke(&polyline(&[from, to]), width, Cap::Butt, color);
    }

    /// Draw a scaled image, moved by whole pixels.
    pub fn sprite(&mut self, sprite: &Sprite, dx: i32, dy: i32) {
        let (left, top) = (sprite.left + dx, sprite.top + dy);
        for (y, line) in (top..).zip(sprite.data.chunks_exact(sprite.width)) {
            for (x, s) in (left..).zip(line) {
                if !(0..self.width as i32).contains(&x) || !(0..self.height as i32).contains(&y) {
                    continue;
                }
                let p = &mut self.data[(y as usize * self.width + x as usize) * 4..][..3];
                for i in 0..3 {
                    p[i] = over(p[i], s[i] as u32, s[3] as u32);
                }
            }
        }
    }
}

/// An image scaled for one place, premultiplied.
pub struct Sprite {
    left: i32,
    top: i32,
    width: usize,
    data: Vec<[u8; 4]>,
}

impl Sprite {
    /// Scale `img` into `r`, optionally mirrored horizontally.
    pub fn new(img: &Image, r: Rect, flip: bool) -> Self {
        let xs = resample_weights(img.width, r.x, r.w, flip);
        let ys = resample_weights(img.height, r.y, r.h, false);
        let mut data = Vec::with_capacity(xs.len() * ys.len());
        for wy in &ys {
            for wx in &xs {
                // Premultiplied accumulation keeps transparent pixels from bleeding in
                let mut acc = [0f32; 4];
                for &(sy, fy) in wy {
                    for &(sx, fx) in wx {
                        let s = &img.data[(sy * img.width + sx) * 4..][..4];
                        let a = s[3] as f32 / 255.0 * fx * fy;
                        for i in 0..3 {
                            acc[i] += s[i] as f32 * a;
                        }
                        acc[3] += 255.0 * a;
                    }
                }
                data.push(acc.map(|v| v.min(acc[3]).round() as u8));
            }
        }
        Self { left: r.x.floor() as i32, top: r.y.floor() as i32, width: xs.len(), data }
    }
}

/// Cubic convolution. Of the usual kernels, this one is closest to the
/// `interpolationQuality = .high` of CoreGraphics.
fn kernel(x: f32) -> f32 {
    const A: f32 = -0.4;
    let x = x.abs();
    if x < 1.0 {
        ((A + 2.0) * x - (A + 3.0)) * x * x + 1.0
    } else if x < 2.0 {
        ((A * x - 5.0 * A) * x + 8.0 * A) * x - 4.0 * A
    } else {
        0.0
    }
}

/// For each covered destination pixel, the source samples and their weights.
/// The kernel is widened to the source footprint of a pixel when shrinking.
fn resample_weights(src: usize, start: f32, len: f32, flip: bool) -> Vec<Vec<(usize, f32)>> {
    let scale = src as f32 / len;
    let stretch = scale.max(1.0);
    let first = start.floor() as i32;
    let last = (start + len).ceil() as i32;
    (first..last)
        .map(|d| {
            let mut c = (d as f32 + 0.5 - start) * scale;
            if flip {
                c = src as f32 - c;
            }
            // Fraction of this destination pixel inside the image
            let edge = ((d as f32 + 1.0).min(start + len) - (d as f32).max(start)).clamp(0.0, 1.0);
            let lo = (c - 2.0 * stretch - 0.5).floor() as i32;
            let hi = (c + 2.0 * stretch + 0.5).ceil() as i32;
            let mut w: Vec<(usize, f32)> = (lo..=hi)
                .filter_map(|s| {
                    let f = kernel((s as f32 + 0.5 - c) / stretch);
                    (f != 0.0).then(|| (s.clamp(0, src as i32 - 1) as usize, f))
                })
                .collect();
            let sum: f32 = w.iter().map(|w| w.1).sum();
            w.iter_mut().for_each(|w| w.1 *= edge / sum);
            w
        })
        .collect()
}

pub fn round_rect_path(r: Rect, radius: f32) -> Vec<Command> {
    let radius = radius.min(r.w / 2.0).min(r.h / 2.0);
    // Cubic quarter circles, as CGPath uses
    let k = radius * 0.552_284_8;
    let (l, t, rt, b) = (r.x, r.y, r.x + r.w, r.y + r.h);
    let mut p = Vec::with_capacity(10);
    p.move_to((l + radius, t));
    p.line_to((rt - radius, t));
    p.curve_to((rt - radius + k, t), (rt, t + radius - k), (rt, t + radius));
    p.line_to((rt, b - radius));
    p.curve_to((rt, b - radius + k), (rt - radius + k, b), (rt - radius, b));
    p.line_to((l + radius, b));
    p.curve_to((l + radius - k, b), (l, b - radius + k), (l, b - radius));
    p.line_to((l, t + radius));
    p.curve_to((l, t + radius - k), (l + radius - k, t), (l + radius, t));
    p.close();
    p
}

pub fn ellipse_path(r: Rect) -> Vec<Command> {
    let mut p = Vec::new();
    p.add_ellipse((r.x + r.w / 2.0, r.y + r.h / 2.0), r.w / 2.0, r.h / 2.0);
    p
}

pub fn polyline(points: &[(f32, f32)]) -> Vec<Command> {
    let mut p = Vec::with_capacity(points.len());
    p.move_to(points[0]);
    for &q in &points[1..] {
        p.line_to(q);
    }
    p
}

/// Circular arc from `a0` to `a1` radians, growing clockwise on screen.
pub fn arc_path(cx: f32, cy: f32, r: f32, a0: f32, a1: f32) -> Vec<Command> {
    let n = ((a1 - a0).abs() / std::f32::consts::FRAC_PI_8).ceil().max(1.0);
    let step = (a1 - a0) / n;
    let k = 4.0 / 3.0 * (step / 4.0).tan() * r;
    let at = |a: f32| (Vector::new(cx + r * a.cos(), cy + r * a.sin()), Vector::new(-a.sin() * k, a.cos() * k));
    let mut p = Vec::new();
    p.move_to(at(a0).0);
    for i in 0..n as i32 {
        let (p0, t0) = at(a0 + step * i as f32);
        let (p1, t1) = at(a0 + step * (i + 1) as f32);
        p.curve_to(p0 + t0, p1 - t1, p1);
    }
    p
}
