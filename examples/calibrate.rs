//! Fit the free fonts to the text of the reference frame.
//!
//! For every text style, search the `Tuning` that minimizes the squared pixel
//! error over the strings drawn in that style. Prints the table of `tuning.rs`.
//!
//!     cargo run --release --example calibrate

use linuxtr::canvas::{Canvas, Image};
use linuxtr::color::{Color, Palette};
use linuxtr::text::{Style, Text, Weight::*, decode_png, font, regular};
use linuxtr::tuning::{self, Calibration, Tuning};
use std::path::Path;

#[derive(Clone, Copy)]
enum At {
    /// Drawn at exactly this x.
    Left(i32),
    /// Ends near this x; the start depends on the unknown reference width.
    Right(i32),
    Center(i32),
    /// Starts within a few pixels of this x, after text in another font.
    Near(i32),
}
use At::*;

struct Item {
    text: &'static str,
    at: At,
    y: i32,
    color: Color,
}

fn main() {
    let c = Palette::new();
    let assets = Path::new("assets");
    let reference = decode_png(&std::fs::read(assets.join("reference/dashboard-demo.png")).unwrap()).unwrap();
    let i = |text, at, y, color| Item { text, at, y, color };

    let latin: Vec<(Style, Vec<Item>)> = vec![
        (
            font(24, Bold),
            vec![
                i("CPU", Left(34), 28, c.blue),
                i("AI AGENTS", Left(414), 28, c.purple),
                i("MEMORY", Left(1554), 28, c.green),
                i("CLAUDE", Left(416), 64, c.claude),
                i("CODEX", Left(977), 64, c.cyan),
            ],
        ),
        (font(50, Bold), vec![i("58", Center(114), 124, c.text_w), i("44", Center(1634), 124, c.text_w)]),
        (font(46, Bold), vec![i("4881万", Left(416), 364, c.text_w), i("6048万", Left(977), 364, c.text_w)]),
        (font(42, Bold), vec![i("52°C", Right(366), 388, c.orange)]),
        (font(66, Medium), vec![i("18:04:28", Center(1719), 380, c.text_w)]),
        (font(26, Semibold), vec![i("MacTR", Left(416), 104, c.text_w), i("web-service", Left(977), 104, c.text_w)]),
        (font(26, Medium), vec![i("Temp", Left(32), 396, c.text_l), i("3.5 / 4.2 / 3.8", Right(366), 432, c.text_s)]),
        (font(22, Semibold), vec![i("2026-07-23", Left(1724), 270, c.text_w)]),
        (font(22, Medium), vec![i("Load", Left(32), 432, c.text_l)]),
        (font(21, Medium), vec![i("剩余额度 43%", Left(977), 418, c.orange)]),
        (font(18, Semibold), vec![i("步骤 3/4", Right(941), 108, c.claude), i("步骤 4/6", Right(1502), 108, c.cyan)]),
        (
            regular(19),
            vec![
                i("AI Agents", Near(477), 162, c.text_s),
                i("main", Near(1265), 162, c.text_s),
                i("今日 Token", Left(416), 340, c.text_l),
                i("今日 Token", Left(977), 340, c.text_l),
            ],
        ),
        (font(17, Medium), vec![i("now", Right(941), 70, c.green), i("now", Right(1502), 70, c.green)]),
        (font(15, Medium), vec![i("1d 3h", Right(1888), 324, c.text_s), i("612", Right(1888), 346, c.text_s)]),
        (
            font(20, Medium),
            vec![
                i("In", Left(843), 346, c.text_l),
                i("Out", Left(826), 376, c.text_l),
                i("Out", Left(1386), 376, c.text_l),
                i("4830万", Right(941), 346, c.text_s),
                i("51.20万", Right(941), 376, c.text_s),
                i("6010万", Right(1502), 346, c.text_s),
                i("37.50万", Right(1502), 376, c.text_s),
            ],
        ),
        (regular(20), vec![i("%", Center(114), 176, c.text_s), i("%", Center(1634), 176, c.text_s)]),
        (regular(18), vec![i("Breakdown", Left(1728), 62, c.text_l), i("32 GB", Left(1829), 30, c.text_d)]),
        (
            regular(17),
            vec![
                i("Active", Left(1728), 90, c.text_l),
                i("Wired", Left(1728), 138, c.text_l),
                i("Compressed", Left(1728), 186, c.text_l),
                i("Available", Left(1728), 234, c.text_l),
                i("9.0G", Right(1880), 90, c.text_s),
                i("18.0G", Right(1880), 234, c.text_s),
            ],
        ),
        (
            regular(16),
            vec![
                i("Thursday", Left(1724), 296, c.text_s),
                i("api-gateway", Left(977), 214, c.text_s),
                i("auth-service", Left(977), 238, c.text_s),
                i("a4872c56", Left(1154), 214, c.text_s),
                i("Collector", Left(416), 214, c.text_s),
                i("77%", Left(314), 48, c.text_s),
                i("36%", Left(314), 213, c.text_s),
                i("E2", Left(208), 81, c.cyan),
                i("P4", Left(208), 213, c.text_d),
            ],
        ),
        (regular(15), vec![i("Uptime", Left(1724), 324, c.text_l), i("Procs", Left(1724), 346, c.text_l)]),
    ];
    let cjk: Vec<(Style, Vec<Item>)> = vec![
        (
            font(16, Semibold),
            vec![
                i("文件", Left(416), 190, c.claude),
                i("改动", Left(682), 190, c.claude),
                i("服务", Left(977), 190, c.cyan),
                i("提交", Left(1154), 190, c.cyan),
            ],
        ),
        (regular(16), vec![i("解析消息与待办", Left(682), 214, c.text_s), i("表格化排版", Left(682), 238, c.text_s)]),
        (
            regular(19),
            vec![
                i("已完成 AI Agents 面板的三项优化，改动集中在两个文件：", Left(416), 162, c.text_s),
                i("已完成部署，四个服务全部推送到 main：", Left(977), 162, c.text_s),
                i("今日 Token", Left(416), 340, c.text_l),
                i("今日 Token", Left(977), 340, c.text_l),
            ],
        ),
        (font(18, Semibold), vec![i("步骤 3/4", Right(941), 108, c.claude), i("步骤 4/6", Right(1502), 108, c.cyan)]),
        (font(21, Medium), vec![i("剩余额度 43%", Left(977), 418, c.orange)]),
        (regular(17), vec![i("5天后重置", Right(1502), 421, c.text_d)]),
        (
            font(20, Medium),
            vec![
                i("4830万", Right(941), 346, c.text_s),
                i("51.20万", Right(941), 376, c.text_s),
                i("6010万", Right(1502), 346, c.text_s),
                i("37.50万", Right(1502), 376, c.text_s),
            ],
        ),
        (font(46, Bold), vec![i("4881万", Left(416), 364, c.text_w), i("6048万", Left(977), 364, c.text_w)]),
    ];
    let mut cal = Calibration::empty();
    for round in 0..5 {
        // Right-aligned and centered text starts where the unknown reference width
        // puts it. Find the shapes first, then make the widths agree as well.
        let penalty = [0.0, 0.05, 0.2, 1.0, 1e6][round];
        // Styles are independent given the advances
        let fits = std::thread::scope(|s| {
            let (reference, cal) = (&reference, &cal);
            let jobs: Vec<_> = latin
                .iter()
                .map(|g| (g, false))
                .chain(cjk.iter().map(|g| (g, true)))
                .map(|((style, items), is_cjk)| {
                    s.spawn(move || (*style, is_cjk, fit(reference, cal, *style, items, is_cjk, penalty)))
                })
                .collect();
            jobs.into_iter().map(|j| j.join().unwrap()).collect::<Vec<_>>()
        });
        for (style, is_cjk, (t, before, after, offsets)) in fits {
            if is_cjk { &mut cal.cjk } else { &mut cal.latin }.insert(style, t);
            if round == 4 {
                println!(
                    "    ({}, {}, {:?}, [{:.4}, {:.4}, {:.1}, {:.1}, {:.1}, {:.2}]), // rmse {before:.1} -> {after:.1} {offsets:?}",
                    if is_cjk { "Cjk" } else { "Latin" },
                    style.size,
                    style.weight,
                    t.scale,
                    t.x_scale,
                    t.tracking,
                    t.wght,
                    t.opsz,
                    t.dilate,
                );
            }
        }
        if round < 4 {
            fit_advances(&reference, &mut cal, &latin, penalty);
        }
    }
    sheet(&reference, &cal, latin.iter().chain(&cjk));
    let table: Vec<_> = (0..128u8)
        .filter(|&c| cal.advance[c as usize] != 0.0)
        .map(|c| format!("({:?}, {:.0})", c as char, cal.advance[c as usize]))
        .collect();
    println!("{}", table.join(", "));
}

/// Write `out/calibration.png`: every string, reference above ours, enlarged.
fn sheet<'a>(reference: &Image, cal: &Calibration, groups: impl Iterator<Item = &'a (Style, Vec<Item>)>) {
    const ZOOM: usize = 3;
    let mut text = Text::new(Path::new("assets")).unwrap();
    text.calibration = cal.clone();
    let mut canvas = Canvas::new(560, 90);
    let (w, h) = (1950, 3600);
    let mut out = vec![40u8; w * h * 3];
    let (mut ox, mut oy, mut row) = (0, 0, 0);
    for (style, it) in groups.flat_map(|(s, items)| items.iter().map(move |i| (*s, i))) {
        let (_, off) = item_error(reference, &mut canvas, &mut text, it, style, 1e6);
        let tw = text.width(it.text, style);
        let x = off
            + match it.at {
                Left(x) => x,
                Right(r) => (r as f32 - tw) as i32,
                Center(c) => (c as f32 - tw / 2.0) as i32,
                Near(x) => x,
            };
        crop_error(reference, &mut canvas, &mut text, it, x, tw, style);
        let (cw, ch) = ((tw as usize + 6).min(560), line_height(it.text, style) as usize);
        if ox + cw * ZOOM + 8 > w {
            (ox, oy, row) = (0, oy + row, 0);
        }
        row = row.max(ch * ZOOM * 2 + 12);
        for y in 0..ch * ZOOM {
            for px in 0..cw * ZOOM {
                let (sx, sy) = (px / ZOOM, y / ZOOM);
                let r = ((it.y as usize + sy) * reference.width + (x - 3) as usize + sx) * 4;
                let c = (sy * canvas.width + sx) * 4;
                for (dy, src) in [(0, &reference.data[r..r + 3]), (ch * ZOOM + 2, &canvas.data[c..c + 3])] {
                    let d = ((oy + y + dy) * w + ox + px) * 3;
                    out[d..d + 3].copy_from_slice(src);
                }
            }
        }
        ox += cw * ZOOM + 8;
    }
    std::fs::create_dir_all("out").unwrap();
    let mut e = png::Encoder::new(std::fs::File::create("out/calibration.png").unwrap(), w as u32, h as u32);
    e.set_color(png::ColorType::Rgb);
    e.write_header().unwrap().write_image_data(&out).unwrap();
}

/// One extra advance per character, shared by all styles.
fn fit_advances(reference: &Image, cal: &mut Calibration, groups: &[(Style, Vec<Item>)], penalty: f64) {
    let mut text = Text::new(Path::new("assets")).unwrap();
    let mut canvas = Canvas::new(560, 90);
    for step in [12.0f32, 6.0, 3.0] {
        for c in 33..127u8 {
            let users: Vec<(Style, &Item)> = groups
                .iter()
                .filter(|(s, _)| s.size != tuning::CLOCK)
                .flat_map(|(s, items)| items.iter().map(move |i| (*s, i)))
                // The advance of a final character moves nothing
                .filter(|(_, i)| i.text.is_ascii() && i.text.bytes().rev().skip(1).any(|b| b == c))
                .collect();
            if users.is_empty() {
                continue;
            }
            let mut cost = |a: f32| {
                text.calibration = cal.clone();
                text.calibration.advance[c as usize] = a;
                text.clear_caches();
                // A weak pull to zero, since some characters occur only once
                users.iter().map(|(s, i)| item_error(reference, &mut canvas, &mut text, i, *s, penalty).0).sum::<f64>()
                    + (a as f64 / 10.0).powi(2)
            };
            let now = cal.advance[c as usize];
            cal.advance[c as usize] = [now, now - step, now + step]
                .into_iter()
                .map(|a| (cost(a), a))
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .unwrap()
                .1;
        }
    }
}

fn item_error(
    reference: &Image,
    canvas: &mut Canvas,
    text: &mut Text,
    it: &Item,
    style: Style,
    penalty: f64,
) -> (f64, i32) {
    let w = text.width(it.text, style);
    let (x, penalty) = match it.at {
        Left(x) => return (crop_error(reference, canvas, text, it, x, w, style), 0),
        Right(r) => ((r as f32 - w) as i32, penalty),
        Center(c) => ((c as f32 - w / 2.0) as i32, penalty),
        Near(x) => (x, 0.0),
    };
    (-3..=3)
        .map(|o| (crop_error(reference, canvas, text, it, x + o, w, style) * (1.0 + penalty * (o * o) as f64), o))
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .unwrap()
}

fn fit(
    reference: &Image,
    cal: &Calibration,
    style: Style,
    items: &[Item],
    cjk: bool,
    penalty: f64,
) -> (Tuning, f64, f64, Vec<i32>) {
    let mut text = Text::new(Path::new("assets")).unwrap();
    text.calibration = cal.clone();
    let mut canvas = Canvas::new(560, 90);
    let start = if cjk { cal.cjk(style) } else { cal.latin(style) };
    let mut error = |t: Tuning| -> (f64, Vec<i32>) {
        let table = if cjk { &mut text.calibration.cjk } else { &mut text.calibration.latin };
        table.insert(style, t);
        text.clear_caches();
        let e: Vec<_> =
            items.iter().map(|it| item_error(reference, &mut canvas, &mut text, it, style, penalty)).collect();
        (e.iter().map(|e| e.0).sum::<f64>() / e.len() as f64, e.iter().map(|e| e.1).collect())
    };
    let before = error(start).0;
    let (mut best, mut best_err) = (start, before);
    // Evolution strategy: the parameters trade off against each other, which
    // defeats coordinate descent. A fixed generator keeps the table reproducible.
    let mut state = 0x9e37_79b9_7f4a_7c15u64;
    let mut gauss = || {
        (0..6)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                (state >> 40) as f32 / (1u64 << 24) as f32 - 0.5
            })
            .sum::<f32>()
    };
    for restart in 0..6 {
        let mut t = if restart < 3 { start } else { best };
        let mut e = error(t).0;
        let mut sigma = 1.0;
        for _ in 0..300 {
            let mut n = t;
            n.scale = (n.scale + 0.012 * sigma * gauss()).clamp(0.92, 1.08);
            n.x_scale = (n.x_scale + 0.02 * sigma * gauss()).clamp(0.92, 1.08);
            n.tracking = (n.tracking + 15.0 * sigma * gauss()).clamp(-50.0, 50.0);
            n.wght = (n.wght + 50.0 * sigma * gauss()).clamp(200.0, 900.0);
            if !cjk {
                n.opsz = (n.opsz + 4.0 * sigma * gauss()).clamp(14.0, 32.0);
            }
            n.dilate = (n.dilate + 0.08 * sigma * gauss()).clamp(0.0, 0.5);
            let ne = error(n).0;
            if ne < e {
                (t, e) = (n, ne);
                sigma = (sigma * 1.3f32).min(2.0);
            } else {
                sigma = (sigma * 0.97).max(0.03);
            }
        }
        if e < best_err {
            (best, best_err) = (t, e);
        }
    }
    (best, before.sqrt(), best_err.sqrt(), error(best).1)
}

/// Rows to compare: stop at the baseline if nothing descends, since the next
/// line of the dashboard may start right below.
fn line_height(text: &str, style: Style) -> i32 {
    let descends = !text.is_ascii() || text.contains(['g', 'j', 'p', 'q', 'y', '/']);
    if descends { style.size as i32 * 5 / 4 } else { tuning::ascent(style) + 2 }
}

/// Mean squared error of one string over its bounding box in the reference.
fn crop_error(reference: &Image, canvas: &mut Canvas, text: &mut Text, it: &Item, x: i32, w: f32, style: Style) -> f64 {
    let (cw, ch) = (w as i32 + 6, line_height(it.text, style));
    let (ox, oy) = (x - 3, it.y);
    let px = |cx: i32, cy: i32| &reference.data[((oy + cy) as usize * reference.width + (ox + cx) as usize) * 4..][..3];
    let bg: [u8; 3] = px(0, ch / 2).try_into().unwrap();
    canvas.data.as_chunks_mut::<4>().0.iter_mut().for_each(|p| p[..3].copy_from_slice(&bg));
    text.draw(canvas, it.text, 3, 0, style, it.color);
    let mut sum = 0.0;
    for cy in 2..ch {
        for cx in 0..cw.min(canvas.width as i32) {
            let a = &canvas.data[(cy as usize * canvas.width + cx as usize) * 4..][..3];
            for (a, b) in a.iter().zip(px(cx, cy)) {
                sum += (*a as f64 - *b as f64).powi(2);
            }
        }
    }
    sum / ((ch - 2) * cw * 3) as f64
}
