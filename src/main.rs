use linuxtr::agents::AgentCollector;
use linuxtr::config::Config;
use linuxtr::output::Output;
use linuxtr::render::{HEIGHT, Renderer, WIDTH};
use linuxtr::snapshot::{Now, Snapshot};
use linuxtr::system::SystemCollector;
use linuxtr::usb::{self, Panel};
use signal_hook::consts::{SIGINT, SIGTERM};
use std::io::{Error, Result};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const USAGE: &str = "\
usage: linuxtr run                 drive the panel until stopped
       linuxtr probe               identify the panel
       linuxtr test-pattern        show the panel's borders and corners
       linuxtr telemetry           print one reading of all metrics
       linuxtr snapshot FILE       write a frame to FILE: .png as rendered,
                                   .jpg as sent to the panel
           --demo [EPOCH]          with MacTR's demo data
       linuxtr bench [FRAMES]      time rendering and encoding";

const TICK: Duration = Duration::from_millis(500);

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args[..] {
        ["run"] => run(),
        ["probe"] => probe(),
        ["test-pattern"] => test_pattern(),
        ["telemetry"] => telemetry(),
        ["snapshot", file] => snapshot(file, None),
        ["snapshot", file, "--demo"] => snapshot(file, Some(Now::current())),
        ["snapshot", file, "--demo", epoch] => match epoch.parse() {
            Ok(epoch) => snapshot(file, Some(Now::at(epoch, jiff::tz::TimeZone::system()))),
            Err(_) => Err(Error::other("EPOCH must be a number")),
        },
        ["bench"] => bench(200),
        ["bench", n] => bench(n.parse().unwrap_or(200)),
        _ => {
            eprintln!("{USAGE}");
            std::process::exit(2);
        }
    };
    if let Err(e) = result {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

fn home() -> PathBuf {
    std::env::home_dir().expect("no home directory")
}

fn config() -> Result<Config> {
    Config::load(&home().join(".config/linuxtr/config.toml"))
}

fn renderer(config: &Config) -> Result<Renderer> {
    let assets = std::env::var_os("LINUXTR_ASSETS").map_or_else(|| home().join(".local/share/linuxtr"), PathBuf::from);
    Renderer::new(&assets, [config.left_agent, config.right_agent])
}

/// Reads all metrics; CPU and memory on every call, the slower ones on every fourth.
struct Collector {
    system: SystemCollector,
    agents: AgentCollector,
    ticks: u32,
}

impl Collector {
    fn new() -> Self {
        Self { system: SystemCollector::new(), agents: AgentCollector::new(&home()), ticks: 0 }
    }

    fn collect(&mut self, previous: &Snapshot) -> Snapshot {
        let mut s = Snapshot { cpu: self.system.cpu(), memory: self.system.memory(), ..previous.clone() };
        if self.ticks % 4 == 0 {
            s.system = self.system.system();
            [s.claude, s.codex] = self.agents.collect(&Now::current());
        }
        self.ticks += 1;
        s
    }

    /// One complete reading. The CPU load needs two samples.
    fn once() -> Snapshot {
        let mut collector = Self::new();
        let first = collector.collect(&Snapshot::default());
        std::thread::sleep(TICK);
        collector.collect(&first)
    }
}

/// Collect in the background, so that slow storage never stalls the animation.
fn collect_in_background() -> Arc<Mutex<Snapshot>> {
    let shared = Arc::new(Mutex::new(Snapshot::default()));
    let target = shared.clone();
    std::thread::spawn(move || {
        let mut collector = Collector::new();
        let mut last = Snapshot::default();
        loop {
            last = collector.collect(&last);
            *target.lock().unwrap() = last.clone();
            std::thread::sleep(TICK);
        }
    });
    shared
}

/// Yields when the process is asked to end.
fn termination() -> Result<Receiver<()>> {
    let mut signals = signal_hook::iterator::Signals::new([SIGTERM, SIGINT])?;
    let (sender, receiver) = channel();
    std::thread::spawn(move || {
        signals.forever().next();
        sender.send(())
    });
    Ok(receiver)
}

fn run() -> Result<()> {
    let config = config()?;
    let mut renderer = renderer(&config)?;
    let mut output = Output::new(config.brightness, config.upside_down);
    let stop = termination()?;
    let snapshots = collect_in_background();
    let mut panel: Option<Panel> = None;
    // Report each problem once, not at every attempt
    let mut problem = String::new();
    loop {
        let started = Instant::now();
        let night;
        let sent = match &mut panel {
            None => {
                night = false;
                connect().map(|p| {
                    eprintln!("connected: {:?}", p.model);
                    problem.clear();
                    panel = Some(p);
                })
            }
            Some(panel) => {
                let now = Now::current();
                night = config.night.as_ref().is_some_and(|n| n.contains(now.local.time()));
                let snapshot = snapshots.lock().unwrap().clone();
                if night {
                    renderer.canvas.data.fill(0);
                } else {
                    renderer.render(&snapshot, &now);
                }
                panel.send(output.encode(&renderer.canvas))
            }
        };
        let period = match sent {
            Err(e) => {
                if e.to_string() != problem {
                    problem = e.to_string();
                    eprintln!("no picture: {problem}");
                }
                panel = None;
                2.0
            }
            Ok(()) if night => 3.0,
            Ok(()) if renderer.animating(&snapshots.lock().unwrap()) => 1.0 / config.animation_fps,
            Ok(()) => config.interval,
        };
        let rest = Duration::from_secs_f64(period).saturating_sub(started.elapsed());
        if stop.recv_timeout(rest).is_ok() {
            return Ok(());
        }
    }
}

fn connect() -> Result<Panel> {
    let device = usb::find()?.ok_or_else(|| Error::other("the panel is not connected"))?;
    Panel::open(&device)
}

fn probe() -> Result<()> {
    let device = usb::find()?.ok_or_else(|| Error::other("the panel is not connected"))?;
    println!("{device:#?}");
    let panel = Panel::open(&device)?;
    println!("{:#?}", panel.model);
    Ok(())
}

/// Hollow squares in the corners and rulers along the edges show whether the
/// panel crops, scales or mirrors the picture.
fn test_pattern() -> Result<()> {
    use linuxtr::canvas::rect;
    use linuxtr::color::Color;
    let config = config()?;
    let mut canvas = linuxtr::canvas::Canvas::new(WIDTH, HEIGHT);
    canvas.data.fill(0);
    let color = |r, g, b| Color { rgb: [r, g, b], alpha: 1.0 };
    let white = color(255, 255, 255);
    let (w, h) = (WIDTH as f32, HEIGHT as f32);
    // One-pixel frame around the outermost pixels
    for r in [rect(0.0, 0.0, w, 1.0), rect(0.0, h - 1.0, w, 1.0), rect(0.0, 0.0, 1.0, h), rect(w - 1.0, 0.0, 1.0, h)] {
        canvas.round_rect(r, 0.0, white);
    }
    // Red, green, blue and yellow, clockwise from the top left
    for (x, y, c) in [
        (10.0, 10.0, color(255, 0, 0)),
        (w - 70.0, 10.0, color(0, 255, 0)),
        (w - 70.0, h - 70.0, color(0, 0, 255)),
        (10.0, h - 70.0, color(255, 255, 0)),
    ] {
        canvas.round_rect(rect(x, y, 60.0, 60.0), 0.0, c);
    }
    // Steps of 2 pixels from the bottom edge: count the bars that are visible
    for i in 0..15 {
        let y = h - 2.0 * (i as f32 + 1.0);
        canvas.round_rect(rect(200.0 + 40.0 * i as f32, y, 36.0, 1.0), 0.0, white);
    }
    canvas.ellipse(rect(w / 2.0 - 150.0, h / 2.0 - 150.0, 300.0, 300.0), color(120, 120, 120));
    connect()?.send(Output::new(1, config.upside_down).encode(&canvas))
}

fn telemetry() -> Result<()> {
    println!("{:#?}", Collector::once());
    Ok(())
}

fn snapshot(file: &str, demo: Option<Now>) -> Result<()> {
    let config = config()?;
    let mut renderer = renderer(&config)?;
    match demo {
        Some(now) => renderer.render(&Snapshot::demo(&now), &now),
        None => renderer.render(&Collector::once(), &Now::current()),
    }
    if Path::new(file).extension().is_some_and(|e| e == "jpg") {
        return std::fs::write(file, Output::new(config.brightness, true).encode(&renderer.canvas));
    }
    let mut encoder = png::Encoder::new(std::fs::File::create(file)?, WIDTH as u32, HEIGHT as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.write_header()?.write_image_data(&renderer.canvas.data)?;
    Ok(())
}

fn bench(frames: u32) -> Result<()> {
    let config = config()?;
    let mut renderer = renderer(&config)?;
    let mut output = Output::new(config.brightness, config.upside_down);
    let start = Now::current();
    let (mut render, mut encode, mut bytes) = (Duration::ZERO, Duration::ZERO, 0);
    for i in 0..frames {
        let now = Now::at(start.epoch + i as f64 / config.animation_fps, jiff::tz::TimeZone::system());
        let t = Instant::now();
        renderer.render(&Snapshot::demo(&now), &now);
        render += t.elapsed();
        let t = Instant::now();
        bytes += output.encode(&renderer.canvas).len();
        encode += t.elapsed();
    }
    println!("render {:?}, encode {:?}, {} bytes per frame", render / frames, encode / frames, bytes / frames as usize);
    Ok(())
}
