use linuxtr::agents::AgentCollector;
use linuxtr::canvas::Canvas;
use linuxtr::config::{Config, Layout};
use linuxtr::demo;
use linuxtr::gpu::GpuCollector;
use linuxtr::output::Output;
use linuxtr::render::{HEIGHT, Renderer, WIDTH};
use linuxtr::snapshot::{History, Now, Snapshot};
use linuxtr::storage::StorageCollector;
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
       linuxtr test-pattern        show borders, corners and fine lines
       linuxtr telemetry           print one reading of all metrics
       linuxtr snapshot FILE       write a frame to FILE: .png as rendered,
                                   .jpg as sent to the panel
           --demo [EPOCH]          with MacTR's demo data
       linuxtr bench [FRAMES]      time rendering and encoding";

/// How often the metrics are read.
const TICK: Duration = Duration::from_millis(500);

/// The panel turns black a few seconds after the last frame, so the current one
/// is sent again if the next one is not due.
const KEEP_ALIVE: Duration = Duration::from_millis(500);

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
    Renderer::new(&assets, config.layout, [config.left_agent, config.right_agent])
}

/// Reads what the chosen layout shows; CPU and memory on every call, the slower
/// metrics on every fourth.
struct Collector {
    layout: Layout,
    system: SystemCollector,
    gpu: GpuCollector,
    storage: StorageCollector,
    agents: AgentCollector,
    ticks: u32,
}

impl Collector {
    fn new(config: &Config) -> Self {
        Self {
            layout: config.layout,
            system: SystemCollector::new(),
            gpu: GpuCollector::new(),
            storage: StorageCollector::new(config.external_disk.clone()),
            agents: AgentCollector::new(&home()),
            ticks: 0,
        }
    }

    fn collect(&mut self, s: &mut Snapshot) {
        s.cpu = self.system.cpu();
        s.memory = self.system.memory();
        if self.ticks % 4 == 0 {
            s.system = self.system.system();
            match self.layout {
                Layout::Monitor => {
                    s.gpu = self.gpu.collect();
                    s.network = self.storage.network();
                    s.disk = self.storage.disk();
                }
                Layout::Agents => [s.claude, s.codex] = self.agents.collect(&Now::current()),
            }
        }
        self.ticks += 1;
    }
}

/// Collect in the background, so that slow storage never stalls the picture.
fn collect_in_background(config: &Config) -> Arc<Mutex<Snapshot>> {
    let mut collector = Collector::new(config);
    let mut snapshot = Snapshot::default();
    collector.collect(&mut snapshot);
    let shared = Arc::new(Mutex::new(snapshot.clone()));
    let target = shared.clone();
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(TICK);
            collector.collect(&mut snapshot);
            target.lock().unwrap().clone_from(&snapshot);
        }
    });
    shared
}

/// One complete reading. Rates need two samples.
fn read_once(config: &Config) -> Snapshot {
    let mut collector = Collector::new(config);
    let mut snapshot = Snapshot::default();
    for i in 0..5 {
        collector.collect(&mut snapshot);
        if i < 4 {
            std::thread::sleep(TICK);
        }
    }
    snapshot.history.push(&snapshot.clone());
    snapshot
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
    let snapshots = collect_in_background(&config);
    let mut history = History::default();
    let mut panel: Option<Panel> = None;
    // Report each problem once, not at every attempt
    let mut problem = String::new();
    // When the next frame is due
    let mut due = Instant::now();
    loop {
        let sent = match &mut panel {
            None => connect().map(|p| {
                eprintln!("connected: {:?}", p.model);
                problem.clear();
                panel = Some(p);
                due = Instant::now();
            }),
            Some(panel) => {
                if Instant::now() >= due {
                    let now = Now::current();
                    let period = if config.night.as_ref().is_some_and(|n| n.contains(now.local.time())) {
                        output.encode(&black());
                        3.0
                    } else {
                        let mut snapshot = snapshots.lock().unwrap().clone();
                        history.push(&snapshot);
                        snapshot.history = history.clone();
                        output.encode(renderer.render(&snapshot, &now));
                        if renderer.animating(&snapshot) { 1.0 / config.animation_fps } else { config.interval }
                    };
                    due = Instant::now().max(due + Duration::from_secs_f64(period));
                }
                panel.send(output.jpeg())
            }
        };
        let rest = match sent {
            Err(e) => {
                if e.to_string() != problem {
                    problem = e.to_string();
                    eprintln!("no picture: {problem}");
                }
                panel = None;
                Duration::from_secs(2)
            }
            Ok(()) => due.saturating_duration_since(Instant::now()).min(KEEP_ALIVE),
        };
        if stop.recv_timeout(rest).is_ok() {
            return Ok(());
        }
    }
}

fn black() -> Canvas {
    let mut canvas = Canvas::new(WIDTH, HEIGHT);
    canvas.data.fill(0);
    canvas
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

/// Shows whether the panel crops, scales, mirrors or turns the picture.
fn test_pattern() -> Result<()> {
    use linuxtr::canvas::rect;
    use linuxtr::color::Color;
    let config = config()?;
    let mut canvas = black();
    let color = |r, g, b| Color { rgb: [r, g, b], alpha: 1.0 };
    let white = color(255.0, 255.0, 255.0);
    let (w, h) = (WIDTH as f32, HEIGHT as f32);
    // One-pixel frame around the outermost pixels
    for r in [rect(0.0, 0.0, w, 1.0), rect(0.0, h - 1.0, w, 1.0), rect(0.0, 0.0, 1.0, h), rect(w - 1.0, 0.0, 1.0, h)] {
        canvas.round_rect(r, 0.0, white);
    }
    // Red, green, blue and yellow, clockwise from the top left
    for (x, y, c) in [
        (10.0, 10.0, color(255.0, 0.0, 0.0)),
        (w - 70.0, 10.0, color(0.0, 255.0, 0.0)),
        (w - 70.0, h - 70.0, color(0.0, 0.0, 255.0)),
        (10.0, h - 70.0, color(255.0, 255.0, 0.0)),
    ] {
        canvas.round_rect(rect(x, y, 60.0, 60.0), 0.0, c);
    }
    // Rows and columns of single pixels: an even gray, unless the panel scales
    for i in 0..100 {
        let offset = 140.0 + 2.0 * i as f32;
        canvas.round_rect(rect(400.0, offset, 200.0, 1.0), 0.0, white);
        canvas.round_rect(rect(1180.0 + offset, 140.0, 1.0, 200.0), 0.0, white);
    }
    canvas.ellipse(rect(w / 2.0 - 150.0, h / 2.0 - 150.0, 300.0, 300.0), color(120.0, 120.0, 120.0));
    let mut output = Output::new(1, config.upside_down);
    let mut panel = connect()?;
    let stop = termination()?;
    println!("The pattern stays until you press Ctrl+C.");
    while stop.recv_timeout(KEEP_ALIVE).is_err() {
        panel.send(output.encode(&canvas))?;
    }
    Ok(())
}

fn telemetry() -> Result<()> {
    println!("{:#?}", read_once(&config()?));
    Ok(())
}

fn snapshot(file: &str, demo: Option<Now>) -> Result<()> {
    let config = config()?;
    let mut renderer = renderer(&config)?;
    let canvas = match demo {
        Some(now) => renderer.render(&demo_data(&config, &now), &now),
        None => renderer.render(&read_once(&config), &Now::current()),
    };
    if Path::new(file).extension().is_some_and(|e| e == "jpg") {
        return std::fs::write(file, Output::new(config.brightness, true).encode(canvas));
    }
    let mut encoder = png::Encoder::new(std::fs::File::create(file)?, WIDTH as u32, HEIGHT as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.write_header()?.write_image_data(&canvas.data)?;
    Ok(())
}

fn demo_data(config: &Config, now: &Now) -> Snapshot {
    match config.layout {
        Layout::Monitor => demo::monitor(),
        Layout::Agents => demo::agents(now),
    }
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
        let canvas = renderer.render(&demo_data(&config, &now), &now);
        render += t.elapsed();
        let t = Instant::now();
        bytes += output.encode(canvas).len();
        encode += t.elapsed();
    }
    println!("render {:?}, encode {:?}, {} bytes per frame", render / frames, encode / frames, bytes / frames as usize);
    Ok(())
}
