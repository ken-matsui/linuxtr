//! Text layout and drawing with the metrics of `NSString.draw(at:)`.
//!
//! MacTR draws with San Francisco. Apple does not license it for use outside its
//! platforms, so this uses Inter (OFL), adjusted per size to the measured size,
//! weight and spacing of the reference frames. See `docs/visual-parity.md`.

use crate::canvas::Canvas;
use crate::color::Color;
use crate::tuning::{self, tuning};
use harfrust::{Buffer, Font, GlyphId, ShapeOptions, ShaperFont, Tag};
use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::{FontRef, MetadataProvider};
use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;
use zeno::{Command, Mask, PathBuilder, Placement};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Weight {
    Regular,
    Medium,
    Semibold,
    Bold,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Style {
    /// Point size; one point is one pixel.
    pub size: u32,
    pub weight: Weight,
}

pub const fn font(size: u32, weight: Weight) -> Style {
    Style { size, weight }
}

pub const fn regular(size: u32) -> Style {
    font(size, Weight::Regular)
}

struct Glyph {
    id: GlyphId,
    x: f32,
}

struct Line {
    glyphs: Vec<Glyph>,
    width: f32,
}

/// Coverage of a glyph, and where it is relative to the origin.
type Bitmap = (Vec<u8>, Placement);

pub struct Text {
    font: Font,
    outlines: FontRef<'static>,
    instances: HashMap<Style, Font>,
    lines: HashMap<(String, Style), Rc<Line>>,
    glyphs: HashMap<(GlyphId, Style, u8), Rc<Bitmap>>,
}

/// Sub-pixel positions per pixel, horizontally.
const SUBPIXELS: f32 = 4.0;
/// Clear the cache of lines when it grows past this many; new values keep coming.
const CACHE_LIMIT: usize = 4096;

impl Text {
    pub fn new(assets: &Path) -> std::io::Result<Self> {
        let path = assets.join("InterVariable.ttf");
        let err = |e: &dyn std::fmt::Display| std::io::Error::other(format!("{}: {e}", path.display()));
        let file = std::fs::File::open(&path).map_err(|e| err(&e))?;
        // The font is used until exit; mapping it keeps unused glyphs out of RAM
        let map: &'static memmap2::Mmap = Box::leak(Box::new(unsafe { memmap2::Mmap::map(&file)? }));
        Ok(Self {
            font: Font::new(&map[..], 0).ok_or_else(|| err(&"not a font"))?,
            outlines: FontRef::from_index(map, 0).map_err(|e| err(&e))?,
            instances: HashMap::new(),
            lines: HashMap::new(),
            glyphs: HashMap::new(),
        })
    }

    fn instance(&mut self, style: Style) -> Font {
        let font = self.instances.entry(style).or_insert_with(|| {
            let t = tuning(style);
            let axes = [(Tag::new(b"wght"), t.wght), (Tag::new(b"opsz"), t.opsz)];
            self.font.instance_builder().variations(axes).build()
        });
        font.clone()
    }

    fn shape(&mut self, text: &str, style: Style) -> Line {
        let mut line = Line { glyphs: Vec::new(), width: 0.0 };
        let t = tuning(style);
        let font = self.instance(style);
        let mut buffer = Buffer::new();
        buffer.push_str(text);
        buffer.guess_segment_properties();
        if harfrust::shape(&ShaperFont::new(&font), &mut buffer, ShapeOptions::new()).is_err() {
            return line;
        }
        let px = style.size as f32 * t.scale / font.units_per_em() as f32;
        let per_mille = style.size as f32 / 1000.0;
        for (info, pos) in buffer.glyph_infos().iter().zip(buffer.glyph_positions()) {
            let (advance, shift) = tuning::spacing(text.as_bytes()[info.cluster as usize], style);
            let x = line.width + pos.x_offset as f32 * px * t.x_scale + shift * per_mille;
            line.glyphs.push(Glyph { id: info.glyph_id.into(), x });
            line.width += pos.x_advance as f32 * px * t.x_scale + (t.tracking + advance) * per_mille;
        }
        line
    }

    fn line(&mut self, text: &str, style: Style) -> Rc<Line> {
        let key = (text.to_owned(), style);
        if let Some(line) = self.lines.get(&key) {
            return line.clone();
        }
        if self.lines.len() > CACHE_LIMIT {
            self.lines.clear();
        }
        let line = Rc::new(self.shape(text, style));
        self.lines.insert(key, line.clone());
        line
    }

    pub fn width(&mut self, text: &str, style: Style) -> f32 {
        self.line(text, style).width
    }

    /// Draw with the top of the line box at `y`, like `NSString.draw(at:)`.
    pub fn draw(&mut self, canvas: &mut Canvas, text: &str, x: i32, y: i32, style: Style, color: Color) {
        let line = self.line(text, style);
        let baseline = y + tuning::ascent(style);
        for g in &line.glyphs {
            let pos = ((x as f32 + g.x) * SUBPIXELS).round() as i32;
            let (px, sub) = (pos.div_euclid(SUBPIXELS as i32), pos.rem_euclid(SUBPIXELS as i32));
            let key = (g.id, style, sub as u8);
            let bitmap = match self.glyphs.get(&key) {
                Some(b) => b.clone(),
                None => {
                    let b = Rc::new(self.rasterize(g.id, style, sub as f32 / SUBPIXELS));
                    self.glyphs.insert(key, b.clone());
                    b
                }
            };
            let (mask, at) = &*bitmap;
            canvas.blend_mask(mask, Placement { left: at.left + px, top: at.top + baseline, ..*at }, color);
        }
    }

    pub fn draw_centered(&mut self, canvas: &mut Canvas, text: &str, cx: i32, y: i32, style: Style, color: Color) {
        let x = cx as f32 - self.width(text, style) / 2.0;
        self.draw(canvas, text, x as i32, y, style, color);
    }

    /// Draw so that the text ends at `right`. Returns the text width.
    pub fn draw_right(
        &mut self,
        canvas: &mut Canvas,
        text: &str,
        right: i32,
        y: i32,
        style: Style,
        color: Color,
    ) -> f32 {
        let w = self.width(text, style);
        self.draw(canvas, text, (right as f32 - w) as i32, y, style, color);
        w
    }

    fn rasterize(&mut self, id: GlyphId, style: Style, sub_x: f32) -> Bitmap {
        let t = tuning(style);
        let font = self.instance(style);
        let mut pen = Pen { path: Vec::new(), x_scale: t.x_scale, dx: sub_x };
        if let Some(outline) = self.outlines.outline_glyphs().get(id) {
            let at = LocationRef::new(font.normalized_coords());
            let size = Size::new(style.size as f32 * t.scale);
            // A broken glyph stays empty
            let _ = outline.draw(DrawSettings::unhinted(size, at), &mut pen);
        }
        dilate(&mut pen.path, t.dilate);
        Mask::new(&pen.path[..]).render()
    }
}

/// Collects an outline as a path with y growing downwards.
struct Pen {
    path: Vec<Command>,
    x_scale: f32,
    dx: f32,
}

impl Pen {
    fn at(&self, x: f32, y: f32) -> (f32, f32) {
        (x * self.x_scale + self.dx, -y)
    }
}

impl OutlinePen for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        let p = self.at(x, y);
        self.path.move_to(p);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        let p = self.at(x, y);
        self.path.line_to(p);
    }
    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        let (c, p) = (self.at(cx, cy), self.at(x, y));
        self.path.quad_to(c, p);
    }
    fn curve_to(&mut self, ax: f32, ay: f32, bx: f32, by: f32, x: f32, y: f32) {
        let (a, b, p) = (self.at(ax, ay), self.at(bx, by), self.at(x, y));
        self.path.curve_to(a, b, p);
    }
    fn close(&mut self) {
        self.path.close();
    }
}

/// Grow a filled outline by moving every point `by` pixels along its outward
/// normal, the way FreeType emboldens outlines.
fn dilate(path: &mut [Command], by: f32) {
    let mut contours: Vec<Vec<&mut zeno::Point>> = Vec::new();
    for command in path {
        match command {
            Command::MoveTo(p) => contours.push(vec![p]),
            Command::LineTo(p) => contours.last_mut().unwrap().push(p),
            Command::QuadTo(a, p) => contours.last_mut().unwrap().extend([a, p]),
            Command::CurveTo(a, b, p) => contours.last_mut().unwrap().extend([a, b, p]),
            Command::Close => {}
        }
    }
    // TrueType and PostScript outlines wind in opposite directions
    let area: f32 = contours
        .iter()
        .flat_map(|c| (0..c.len()).map(move |i| (*c[i], *c[(i + 1) % c.len()])))
        .map(|(a, b)| a.x * b.y - b.x * a.y)
        .sum();
    for contour in &mut contours {
        dilate_contour(contour, by.copysign(area));
    }
}

fn dilate_contour(points: &mut [&mut zeno::Point], by: f32) {
    let old: Vec<zeno::Point> = points.iter().map(|p| **p).collect();
    let n = old.len();
    let direction = |from: usize, step: usize| {
        // Skip coincident points; the closing point often repeats the first
        (1..n).map(|k| old[(from + k * step) % n] - old[from]).find(|d| d.length() > 1e-3)
    };
    for (i, p) in points.iter_mut().enumerate() {
        let (Some(next), Some(prev)) = (direction(i, 1), direction(i, n - 1)) else { return };
        let (out, into) = (next.normalize(), prev.normalize() * -1.0);
        let d = 1.0 + into.dot(out);
        if d < 0.25 {
            continue; // A hairpin: its normal is undefined
        }
        p.x += (into.y + out.y) / d * by;
        p.y -= (into.x + out.x) / d * by;
    }
}
