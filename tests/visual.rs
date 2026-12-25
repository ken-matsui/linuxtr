//! Compares a frame with MacTR's own, made from the same telemetry at the same
//! instant. `scripts/fetch-assets.sh --reference` downloads it.

use linuxtr::config::{Config, Panel};
use linuxtr::demo;
use linuxtr::render::{HEIGHT, Renderer, WIDTH};
use std::path::Path;

const ASSETS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/assets");

struct Picture {
    width: usize,
    height: usize,
    rgb: Vec<f32>,
}

impl Picture {
    fn new(width: usize, height: usize, rgba: &[u8]) -> Self {
        let rgb = rgba.as_chunks::<4>().0.iter().flat_map(|p| [p[0] as f32, p[1] as f32, p[2] as f32]).collect();
        Self { width, height, rgb }
    }

    /// Average blocks of `n` by `n` pixels.
    fn reduced(&self, n: usize) -> Self {
        let (width, height) = (self.width / n, self.height / n);
        let mut rgb = vec![0.0; width * height * 3];
        for y in 0..height * n {
            for x in 0..width * n {
                for c in 0..3 {
                    rgb[(y / n * width + x / n) * 3 + c] += self.rgb[(y * self.width + x) * 3 + c] / (n * n) as f32;
                }
            }
        }
        Self { width, height, rgb }
    }

    /// Largest channel difference of each pixel.
    fn differences(&self, other: &Self) -> Vec<f32> {
        assert_eq!((self.width, self.height), (other.width, other.height));
        let d: Vec<f32> = self.rgb.iter().zip(&other.rgb).map(|(a, b)| (a - b).abs()).collect();
        d.as_chunks::<3>().0.iter().map(|p| p[0].max(p[1]).max(p[2])).collect()
    }

    /// Mean structural similarity of the luminance in blocks of 8 by 8 pixels.
    fn similarity(&self, other: &Self) -> f32 {
        let luma = |p: &Self, x, y| {
            let i = (y * p.width + x) * 3;
            0.2126 * p.rgb[i] + 0.7152 * p.rgb[i + 1] + 0.0722 * p.rgb[i + 2]
        };
        let (c1, c2) = ((0.01f32 * 255.0).powi(2), (0.03f32 * 255.0).powi(2));
        let (mut sum, mut blocks) = (0.0, 0);
        for by in (0..self.height - 7).step_by(4) {
            for bx in (0..self.width - 7).step_by(4) {
                let (mut a, mut b, mut aa, mut bb, mut ab) = (0.0, 0.0, 0.0, 0.0, 0.0);
                for (x, y) in (0..64).map(|i| (bx + i % 8, by + i / 8)) {
                    let (p, q) = (luma(self, x, y), luma(other, x, y));
                    (a, b, aa, bb, ab) = (a + p, b + q, aa + p * p, bb + q * q, ab + p * q);
                }
                let (a, b) = (a / 64.0, b / 64.0);
                let (va, vb, cov) = (aa / 64.0 - a * a, bb / 64.0 - b * b, ab / 64.0 - a * b);
                sum += (2.0 * a * b + c1) * (2.0 * cov + c2) / ((a * a + b * b + c1) * (va + vb + c2));
                blocks += 1;
            }
        }
        sum / blocks as f32
    }
}

fn reference() -> Picture {
    let path = Path::new(ASSETS).join("reference/monitor.png");
    let file = std::fs::File::open(path).expect("run scripts/fetch-assets.sh --reference");
    let mut decoder = png::Decoder::new(std::io::BufReader::new(file));
    decoder.set_transformations(png::Transformations::normalize_to_color8() | png::Transformations::ALPHA);
    let mut reader = decoder.read_info().unwrap();
    let mut data = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut data).unwrap();
    Picture::new(info.width as usize, info.height as usize, &data)
}

/// Everything that is not text must agree wherever it is. The limits leave
/// room for the antialiasing of curves, which is not the same as CoreGraphics'.
fn check_shapes(differences: &[f32], areas: &[(&str, Area, f32)]) {
    for &(name, area, limit) in areas {
        let (worst, (x, y)) =
            pixels(area).map(|(x, y)| (differences[y * WIDTH + x], (x, y))).max_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
        println!("{name}: at most {worst} levels, at {x}, {y}");
        assert!(worst <= limit, "{name}");
    }
}

/// The reference image is from version 1.3.0. These areas
/// have changed since; `frames` leaves them out.
const CHANGED: &[(&str, Area)] = &[
    ("shorter core bars, for the time of saturation", (234, 40, 132, 332)),
    ("GPU memory in one line, and the network chart", (400, 226, 360, 238)),
    ("memory values aligned to the right", (1064, 86, 66, 192)),
    ("swap chart instead of a line of text", (780, 282, 360, 182)),
    ("regular instead of medium text, after a font mix-up", (1344, 90, 160, 32)),
    ("the same", (1344, 152, 160, 32)),
    ("the same, instead of bold", (1550, 140, 160, 32)),
    ("divider that was too far down", (1540, 205, 352, 3)),
    ("the same", (1540, 272, 352, 4)),
    ("system values aligned to the right", (1700, 215, 200, 127)),
    ("load of the dashboard itself", (1540, 358, 352, 106)),
];

/// What moved: from, and to.
const MOVED: &[(Area, (usize, usize))] = &[((314, 40, 32, 332), (288, 40)), ((786, 344, 346, 120), (406, 344))];

type Area = (usize, usize, usize, usize);

fn pixels((x, y, w, h): Area) -> impl Iterator<Item = (usize, usize)> {
    (y..y + h).flat_map(move |y| (x..x + w).map(move |x| (x, y)))
}

/// Our frame, and the same with every comparable area taken from the reference.
/// Also returns how many pixels are comparable.
fn frames() -> (Picture, Picture, usize) {
    let time = jiff::civil::date(2026, 4, 2).at(4, 58, 30, 0).to_zoned_datetime(jiff::tz::TimeZone::UTC).unwrap();
    let mut data = demo::monitor(&time);
    // Since version 1.3.12 a saturated core changes the color of the gauge
    data.cpu.per_core[0] = 79.0;
    let mut renderer = Renderer::new(Path::new(ASSETS), Config::default().panels).unwrap();
    let ours = Picture::new(WIDTH, HEIGHT, &renderer.render(&data, &time).data);
    let theirs = reference();
    // Where in the reference each pixel is
    let mut source: Vec<Option<(usize, usize)>> = pixels((0, 0, WIDTH, HEIGHT)).map(Some).collect();
    for &(_, area) in CHANGED {
        pixels(area).for_each(|(x, y)| source[y * WIDTH + x] = None);
    }
    for &((x0, y0, w, h), (x1, y1)) in MOVED {
        pixels((0, 0, w, h)).for_each(|(x, y)| source[(y1 + y) * WIDTH + x1 + x] = Some((x0 + x, y0 + y)));
    }
    let mut expected = Picture { rgb: ours.rgb.clone(), ..ours };
    for (i, source) in source.iter().enumerate() {
        if let Some((x, y)) = source {
            expected.rgb[i * 3..][..3].copy_from_slice(&theirs.rgb[(y * WIDTH + x) * 3..][..3]);
        }
    }
    (ours, expected, source.iter().flatten().count())
}

#[test]
fn frame_matches_the_reference() {
    let (ours, expected, comparable) = frames();
    let d = ours.differences(&expected);
    let share = |f: fn(f32) -> bool| d.iter().filter(|&&d| f(d)).count() as f32 / comparable as f32;
    let (exact, close, far) = (1.0 - share(|d| d > 0.0), 1.0 - share(|d| d > 2.0), share(|d| d > 64.0));
    // At half size, small differences between glyph edges average out
    let (similarity, reduced) = (ours.similarity(&expected), ours.reduced(2).similarity(&expected.reduced(2)));
    println!("comparable: {:.3} of the frame", comparable as f32 / d.len() as f32);
    println!("identical {exact:.4}, within 2 levels {close:.4}, beyond 64 levels {far:.4}");
    println!("similarity {similarity:.4}, at half size {reduced:.4}");
    assert!(exact > 0.87 && close > 0.945 && far < 0.007);
    assert!(similarity > 0.97 && reduced > 0.98);
}

#[test]
fn shapes_match_the_reference() {
    let (ours, expected, _) = frames();
    check_shapes(
        &ours.differences(&expected),
        &[
            ("top edge and accents", (0, 0, 1920, 27), 14.0),
            ("bottom margin", (0, 464, 1920, 16), 8.0),
            ("CPU gauge", (30, 70, 48, 140), 32.0),
            ("GPU gauge", (410, 70, 48, 140), 32.0),
            ("memory gauge", (790, 70, 48, 140), 32.0),
            ("disk gauge", (1170, 70, 48, 140), 32.0),
            ("device bar", (584, 112, 160, 14), 16.0),
            ("active bar", (964, 112, 160, 14), 16.0),
            ("used bar", (1344, 122, 160, 14), 20.0),
            ("battery bar", (1550, 342, 340, 16), 16.0),
            ("network chart", (406, 387, 346, 52), 16.0),
            ("disk chart", (1162, 387, 354, 52), 16.0),
        ],
    );
}

#[test]
fn panels_look_the_same_in_every_place() {
    let now = jiff::Timestamp::UNIX_EPOCH.to_zoned_datetime(jiff::tz::TimeZone::UTC);
    let data = demo::monitor(&now);
    let frame = |panels| {
        let mut renderer = Renderer::new(Path::new(ASSETS), panels).unwrap();
        renderer.render(&data, &now).data.clone()
    };
    use Panel::*;
    let (a, b) = (frame([Cpu, Gpu, Memory, Claude, Codex]), frame([Codex, Cpu, Gpu, Memory, Claude]));
    // Four panels of 370 pixels with gaps of 10, after a margin of 14
    let (left, step, width) = (14 * 4, 380 * 4, (4 * 380 - 10) * 4);
    let rows = |frame: &[u8]| frame.as_chunks::<{ WIDTH * 4 }>().0.to_vec();
    for (a, b) in rows(&a).iter().zip(&rows(&b)) {
        // The edges of curves are rounded differently
        assert!(a[left..][..width].iter().zip(&b[left + step..]).all(|(a, b)| a.abs_diff(*b) <= 4));
    }
}
