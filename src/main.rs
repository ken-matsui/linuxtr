use mactr_linux::render::{HEIGHT, Renderer, WIDTH};
use mactr_linux::snapshot::{AgentKind, Now, Snapshot};
use std::path::Path;

fn main() {
    let mut r = Renderer::new(Path::new("assets"), [AgentKind::Claude, AgentKind::Codex]).unwrap();
    let epoch: f64 = std::env::args().nth(2).map_or(1784801068.2215, |a| a.parse().unwrap());
    let now = Now::at(epoch, jiff::tz::TimeZone::get("Asia/Shanghai").unwrap());
    let t = std::time::Instant::now();
    r.render(&Snapshot::demo(&now), &now);
    let first = t.elapsed();
    let t = std::time::Instant::now();
    for _ in 0..100 { r.render(&Snapshot::demo(&now), &now); }
    eprintln!("first {first:?}, then {:?}", t.elapsed() / 100);
    let f = std::fs::File::create(std::env::args().nth(1).unwrap()).unwrap();
    let mut e = png::Encoder::new(f, WIDTH as u32, HEIGHT as u32);
    e.set_color(png::ColorType::Rgba);
    e.write_header().unwrap().write_image_data(&r.canvas.data).unwrap();
}
