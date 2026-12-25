//! Text layout and drawing with the metrics of `NSString.draw(at:)`.
//!
//! MacTR draws with San Francisco and, for Chinese, PingFang. Apple licenses
//! neither for use outside its platforms, so this uses Inter and Noto Sans CJK
//! (both OFL), adjusted per size to the measured size, weight and spacing of
//! the reference frames. See `docs/visual-parity.md`.

use crate::canvas::{Canvas, Image, Sprite, rect};
use crate::color::Color;
use crate::tuning::{self, Calibration, Tuning};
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

struct Face {
    outlines: FontRef<'static>,
    base: Font,
}

/// Index of the primary face; the others are fallbacks, in order of preference.
const LATIN: usize = 0;
const CJK: usize = 1;

struct Glyph {
    face: usize,
    id: GlyphId,
    x: f32,
}

pub struct Line {
    glyphs: Vec<Glyph>,
    pub width: f32,
}

enum Bitmap {
    Coverage(Vec<u8>, Placement),
    Color(Sprite),
    Empty,
}

pub struct Text {
    faces: Vec<Face>,
    instances: HashMap<(usize, Style), Font>,
    lines: HashMap<(String, Style), Rc<Line>>,
    glyphs: HashMap<(usize, GlyphId, Style, u8), Rc<Bitmap>>,
    pub calibration: Calibration,
}

/// Sub-pixel positions per pixel, horizontally.
const SUBPIXELS: f32 = 4.0;
/// Clear a cache that grows past this many entries; message text changes forever.
const CACHE_LIMIT: usize = 4096;

impl Text {
    pub fn new(assets: &Path) -> std::io::Result<Self> {
        let mut faces = vec![
            load(&assets.join("InterVariable.ttf"))?,
            load(&assets.join("NotoSansCJKsc-VF.otf"))?,
        ];
        // Optional system fonts for emoji and symbols that agents like to print
        let system = Path::new("/usr/share/fonts/truetype/noto");
        for name in ["NotoColorEmoji", "NotoSansSymbols-Regular", "NotoSansSymbols2-Regular", "NotoSansMath-Regular"] {
            faces.extend(load(&system.join(format!("{name}.ttf"))));
        }
        Ok(Self {
            faces,
            instances: HashMap::new(),
            lines: HashMap::new(),
            glyphs: HashMap::new(),
            calibration: Calibration::default(),
        })
    }

    pub fn clear_caches(&mut self) {
        self.instances.clear();
        self.lines.clear();
        self.glyphs.clear();
    }

    fn tuning(&self, face: usize, style: Style) -> Tuning {
        match face {
            LATIN => self.calibration.latin(style),
            CJK => self.calibration.cjk(style),
            _ => Tuning::PLAIN,
        }
    }

    fn instance(&mut self, face: usize, style: Style) -> Font {
        let t = self.tuning(face, style);
        let base = &self.faces[face].base;
        self.instances
            .entry((face, style))
            .or_insert_with(|| {
                base.instance_builder()
                    .variations([(Tag::new(b"wght"), t.wght), (Tag::new(b"opsz"), t.opsz)])
                    .build()
            })
            .clone()
    }

    fn face_for(&self, c: char) -> usize {
        self.faces
            .iter()
            .position(|f| f.base.charmap().map_unicode(c).is_some())
            .unwrap_or(LATIN)
    }

    /// Lay out one line, without caching the result.
    fn shape(&mut self, text: &str, style: Style) -> Line {
        let mut line = Line { glyphs: Vec::new(), width: 0.0 };
        // Split into runs of one face; variation selectors and joiners stay with their base
        let mut runs: Vec<(usize, usize)> = Vec::new();
        for (i, c) in text.char_indices() {
            let joined = matches!(c, '\u{200d}' | '\u{fe00}'..='\u{fe0f}') && !runs.is_empty();
            let face = if joined { continue } else { self.face_for(c) };
            if runs.last().map(|r| r.1) != Some(face) {
                runs.push((i, face));
            }
        }
        for (n, &(start, face)) in runs.iter().enumerate() {
            let end = runs.get(n + 1).map_or(text.len(), |r| r.0);
            if n > 0 && needs_gap(&text[..start], &text[start..]) {
                line.width += style.size as f32 * tuning::CJK_GAP;
            }
            let t = self.tuning(face, style);
            let font = self.instance(face, style);
            let mut buffer = Buffer::new();
            buffer.push_str(&text[start..end]);
            buffer.guess_segment_properties();
            if harfrust::shape(&ShaperFont::new(&font), &mut buffer, ShapeOptions::new()).is_err() {
                continue;
            }
            let px = style.size as f32 * t.scale / font.units_per_em() as f32;
            let per_mille = style.size as f32 / 1000.0;
            for (info, pos) in buffer.glyph_infos().iter().zip(buffer.glyph_positions()) {
                let (advance, shift) = match face {
                    LATIN => self.calibration.spacing(text.as_bytes()[start + info.cluster as usize], style),
                    _ => (0.0, 0.0),
                };
                line.glyphs.push(Glyph {
                    face,
                    id: info.glyph_id.into(),
                    x: line.width + pos.x_offset as f32 * px * t.x_scale + shift * per_mille,
                });
                line.width += pos.x_advance as f32 * px * t.x_scale + (t.tracking + advance) * per_mille;
            }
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

    /// Width without touching the cache, for the many candidates of line wrapping.
    pub fn measure(&mut self, text: &str, style: Style) -> f32 {
        self.shape(text, style).width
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
            let key = (g.face, g.id, style, sub as u8);
            let bitmap = match self.glyphs.get(&key) {
                Some(b) => b.clone(),
                None => {
                    if self.glyphs.len() > CACHE_LIMIT {
                        self.glyphs.clear();
                    }
                    let b = Rc::new(self.rasterize(g, style, sub as f32 / SUBPIXELS));
                    self.glyphs.insert(key, b.clone());
                    b
                }
            };
            match &*bitmap {
                Bitmap::Coverage(mask, at) => {
                    let at = Placement { left: at.left + px, top: at.top + baseline, ..*at };
                    canvas.blend_mask(mask, at, color);
                }
                Bitmap::Color(sprite) => canvas.sprite(sprite, px, baseline),
                Bitmap::Empty => {}
            }
        }
    }

    pub fn draw_centered(&mut self, canvas: &mut Canvas, text: &str, cx: i32, y: i32, style: Style, color: Color) {
        let x = cx as f32 - self.width(text, style) / 2.0;
        self.draw(canvas, text, x as i32, y, style, color);
    }

    /// Draw so that the text ends at `right`. Returns the text width.
    pub fn draw_right(&mut self, canvas: &mut Canvas, text: &str, right: i32, y: i32, style: Style, color: Color) -> f32 {
        let w = self.width(text, style);
        self.draw(canvas, text, (right as f32 - w) as i32, y, style, color);
        w
    }

    fn rasterize(&mut self, g: &Glyph, style: Style, sub_x: f32) -> Bitmap {
        let t = self.tuning(g.face, style);
        let font = self.instance(g.face, style);
        let size = style.size as f32 * t.scale;
        let mut pen = Pen { path: Vec::new(), x_scale: t.x_scale, dx: sub_x };
        if let Some(outline) = self.faces[g.face].outlines.outline_glyphs().get(g.id) {
            let at = LocationRef::new(font.normalized_coords());
            let drawn = outline.draw(DrawSettings::unhinted(Size::new(size), at), &mut pen);
            if drawn.is_ok() && !pen.path.is_empty() {
                dilate(&mut pen.path, t.dilate);
                let (mask, at) = Mask::new(&pen.path[..]).render();
                return Bitmap::Coverage(mask, at);
            }
        }
        self.color_glyph(&font, g.id, size, sub_x).unwrap_or(Bitmap::Empty)
    }

    fn color_glyph(&self, font: &Font, id: GlyphId, size: f32, sub_x: f32) -> Option<Bitmap> {
        let glyph = font.bitmap_strikes().select_bitmap(id, Some(size))?;
        let harfrust::font::glyph::bitmap::Pixels::Png(png) = glyph.pixels() else { return None };
        let img = decode_png(png).ok()?;
        let k = size / glyph.ppem() as f32;
        let (dx, dy) = (glyph.x_bearing() as f32 * k + sub_x, -(glyph.y_bearing() as f32) * k);
        let (w, h) = (img.width as f32 * k, img.height as f32 * k);
        Some(Bitmap::Color(Sprite::new(&img, rect(dx, dy, w, h), false)))
    }
}

/// macOS separates ideographs from adjacent letters and digits.
fn needs_gap(before: &str, after: &str) -> bool {
    let ideograph = |c: char| matches!(c, '\u{3040}'..='\u{30ff}' | '\u{3400}'..='\u{9fff}' | '\u{ac00}'..='\u{d7a3}');
    let latin = |c: char| c.is_alphanumeric() && !ideograph(c) && c < '\u{2000}';
    match (before.chars().next_back(), after.chars().next()) {
        (Some(a), Some(b)) => latin(a) && ideograph(b) || ideograph(a) && latin(b),
        _ => false,
    }
}

fn load(path: &Path) -> std::io::Result<Face> {
    let err = |e: &dyn std::fmt::Display| std::io::Error::other(format!("{}: {e}", path.display()));
    let file = std::fs::File::open(path).map_err(|e| err(&e))?;
    // Fonts are used until exit; mapping them keeps unused glyphs out of RAM
    let map: &'static memmap2::Mmap = Box::leak(Box::new(unsafe { memmap2::Mmap::map(&file)? }));
    let bytes: &'static [u8] = map;
    Ok(Face {
        outlines: FontRef::from_index(bytes, 0).map_err(|e| err(&e))?,
        base: Font::new(bytes, 0).ok_or_else(|| err(&"not a font"))?,
    })
}

pub fn decode_png(bytes: &[u8]) -> Result<Image, png::DecodingError> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::normalize_to_color8() | png::Transformations::ALPHA);
    let mut reader = decoder.read_info()?;
    let mut data = vec![0; reader.output_buffer_size().unwrap_or(0)];
    let info = reader.next_frame(&mut data)?;
    data.truncate(info.buffer_size());
    if info.color_type == png::ColorType::GrayscaleAlpha {
        data = data.chunks_exact(2).flat_map(|p| [p[0], p[0], p[0], p[1]]).collect();
    }
    Ok(Image { width: info.width as usize, height: info.height as usize, data })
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
