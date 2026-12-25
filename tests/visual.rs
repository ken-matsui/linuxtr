//! Compares frames with MacTR's own, made from the same telemetry at the same
//! instant. `scripts/fetch-assets.sh` downloads the references.

use linuxtr::render::{HEIGHT, Renderer, WIDTH};
use linuxtr::snapshot::{AgentKind, Now, Snapshot};
use linuxtr::text::decode_png;
use std::path::Path;

const ASSETS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/assets");

/// When MacTR drew the reference image, from its clock, core loads and breathing.
const REFERENCE_TIME: f64 = 1784801068.2215;

/// When it drew the first frame of the reference animation, and how long each
/// of the 48 frames took. Found by matching frames against a sweep over time.
const ANIMATION_START: f64 = 1784801363.735;
#[rustfmt::skip]
const ANIMATION_OFFSETS: [f64; 48] = [
    0.000, 0.125, 0.225, 0.330, 0.425, 0.540, 0.640, 0.740, 0.845, 0.940, 1.060, 1.155,
    1.260, 1.365, 1.465, 1.565, 1.680, 1.780, 1.885, 1.995, 2.105, 2.205, 2.310, 2.410,
    2.510, 2.610, 2.710, 2.815, 2.915, 3.020, 3.125, 3.230, 3.340, 3.435, 3.535, 3.630,
    3.735, 3.830, 3.935, 4.040, 4.140, 4.245, 4.350, 4.450, 4.555, 4.665, 4.755, 4.865,
];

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

    fn rms(&self, other: &Self) -> f32 {
        let sum: f32 = self.rgb.iter().zip(&other.rgb).map(|(a, b)| (a - b) * (a - b)).sum();
        (sum / self.rgb.len() as f32).sqrt()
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

fn renderer() -> Renderer {
    Renderer::new(Path::new(ASSETS), [AgentKind::Claude, AgentKind::Codex]).unwrap()
}

fn frame(renderer: &mut Renderer, epoch: f64) -> Picture {
    let now = Now::at(epoch, jiff::tz::TimeZone::get("Asia/Shanghai").unwrap());
    renderer.render(&Snapshot::demo(&now), &now);
    Picture::new(WIDTH, HEIGHT, &renderer.canvas.data)
}

fn reference() -> Picture {
    let file = std::fs::read(format!("{ASSETS}/reference/dashboard-demo.png")).expect("run scripts/fetch-assets.sh");
    let image = decode_png(&file).unwrap();
    Picture::new(image.width, image.height, &image.data)
}

#[test]
fn matches_the_reference_frame() {
    let (ours, theirs) = (frame(&mut renderer(), REFERENCE_TIME), reference());
    let d = ours.differences(&theirs);
    let share = |f: fn(f32) -> bool| d.iter().filter(|&&d| f(d)).count() as f32 / d.len() as f32;
    let (exact, close, far) = (share(|d| d == 0.0), share(|d| d <= 2.0), share(|d| d > 64.0));
    // At half size, small differences between glyph edges average out
    let (similarity, reduced) = (ours.similarity(&theirs), ours.reduced(2).similarity(&theirs.reduced(2)));
    println!("identical {exact:.4}, within 2 levels {close:.4}, beyond 64 levels {far:.4}");
    println!("similarity {similarity:.4}, at half size {reduced:.4}");
    assert!(exact > 0.87 && close > 0.945 && far < 0.007);
    assert!(similarity > 0.97 && reduced > 0.98);
}

/// Everything that is not text must agree wherever it is. The limits leave
/// room for the antialiasing of curves, which is not the same as CoreGraphics'.
#[test]
fn matches_the_reference_shapes() {
    let (ours, theirs) = (frame(&mut renderer(), REFERENCE_TIME), reference());
    let d = ours.differences(&theirs);
    for (name, x, y, w, h, limit) in [
        ("top edge and accents", 0, 0, 1920, 27, 14.0),
        ("left margin", 0, 0, 30, 480, 8.0),
        ("gauge arc", 30, 70, 48, 140, 32.0),
        ("core bars", 234, 40, 78, 330, 16.0),
        ("plan of Claude", 404, 138, 550, 14, 8.0),
        ("quota bar", 966, 446, 548, 20, 16.0),
        ("cat", 1550, 255, 160, 100, 48.0),
        ("memory bars", 1726, 112, 156, 14, 16.0),
        ("bottom margin", 0, 464, 1920, 16, 8.0),
    ] {
        let rows = (y..y + h).flat_map(|y| (x..x + w).map(move |x| (x, y)));
        let (worst, (wx, wy)) =
            rows.map(|(x, y)| (d[y * WIDTH + x], (x, y))).max_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
        println!("{name}: at most {worst} levels, at {wx}, {wy}");
        assert!(worst <= limit, "{name}");
    }
}

/// Hops, turns, bolts, taps, breathing and the clock, over five seconds.
#[test]
fn matches_the_reference_animation() {
    let file = std::fs::File::open(format!("{ASSETS}/reference/dashboard.gif")).expect("run scripts/fetch-assets.sh");
    let mut options = gif::DecodeOptions::new();
    options.set_color_output(gif::ColorOutput::RGBA);
    let mut decoder = options.read_info(file).unwrap();
    let (width, height) = (decoder.width() as usize, decoder.height() as usize);
    let mut screen = vec![0; width * height * 4];
    let mut renderer = renderer();
    for (i, offset) in ANIMATION_OFFSETS.iter().enumerate() {
        // Frames cover only the area that changed
        let f = decoder.read_next_frame().unwrap().expect("48 frames");
        for (y, row) in f.buffer.chunks_exact(f.width as usize * 4).enumerate() {
            for (x, p) in row.as_chunks::<4>().0.iter().enumerate().filter(|(_, p)| p[3] != 0) {
                screen[((y + f.top as usize) * width + x + f.left as usize) * 4..][..4].copy_from_slice(p);
            }
        }
        let theirs = Picture::new(width, height, &screen);
        let error = |r: &mut Renderer, shift| frame(r, ANIMATION_START + offset + shift).reduced(2).rms(&theirs);
        let now = error(&mut renderer, 0.0);
        println!("frame {i}: rms {now:.2}");
        // The palette and scaling of the GIF alone cause about 9 levels. Frame 12
        // was drawn across a full second, so its clock is one ahead of its Pikachu
        assert!(now < if i == 12 { 13.0 } else { 11.0 });
        for shift in [-0.2, 0.2] {
            assert!(error(&mut renderer, shift) > now + 0.5, "frame {i} would fit better {shift} s later");
        }
    }
}
