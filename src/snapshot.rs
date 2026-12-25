//! The values the dashboard shows, independent of where they come from.

use jiff::ZonedDateTime;
use jiff::tz::TimeZone;
use std::collections::VecDeque;

/// The instant a frame depicts. All animation derives from it.
#[derive(Clone)]
pub struct Now {
    pub epoch: f64,
    pub local: ZonedDateTime,
}

impl Now {
    pub fn at(epoch: f64, tz: TimeZone) -> Self {
        let ts = jiff::Timestamp::from_nanosecond((epoch * 1e9) as i128).expect("time out of range");
        Self { epoch, local: ts.to_zoned_datetime(tz) }
    }

    pub fn current() -> Self {
        let local = ZonedDateTime::now();
        Self { epoch: local.timestamp().as_nanosecond() as f64 / 1e9, local }
    }
}

#[derive(Clone, Default, Debug)]
pub struct Cpu {
    /// Percentages; performance cores first, then efficiency cores.
    pub per_core: Vec<f64>,
    pub performance_cores: usize,
    /// How many seconds each core has been saturated.
    pub saturated: Vec<Option<f64>>,
    pub total: f64,
    pub load: [f64; 3],
}

impl Cpu {
    /// The percentage from which a core counts as saturated.
    pub const SATURATED: f64 = 80.0;
}

#[derive(Clone, Default, Debug)]
pub struct Memory {
    /// Installed RAM, for the label.
    pub installed: u64,
    /// RAM the kernel manages; percentages refer to it.
    pub total: u64,
    pub active: u64,
    pub wired: u64,
    pub compressed: u64,
    pub available: u64,
    /// 1 normal, 2 warning, 4 critical.
    pub pressure: u8,
    /// `None` if the kernel does not report it.
    pub swap: Option<Swap>,
}

impl Memory {
    pub fn percent(&self) -> f64 {
        (self.total - self.available) as f64 / self.total as f64 * 100.0
    }
}

#[derive(Clone, Default, Debug)]
pub struct Swap {
    /// Bytes on disk, without the compressed pool in RAM.
    pub used: u64,
    pub flow: Flow,
}

/// Bytes per second: received or read, and sent or written.
#[derive(Clone, Copy, Default, Debug)]
pub struct Flow {
    pub input: f64,
    pub output: f64,
}

#[derive(Clone, Default, Debug)]
pub struct Gpu {
    /// 0 if unknown.
    pub cores: u32,
    /// Percentages.
    pub device: u32,
    pub renderer: u32,
    pub tiler: u32,
    pub memory_used: u64,
    pub memory_allocated: u64,
}

#[derive(Clone, Default, Debug)]
pub struct Volume {
    pub name: String,
    pub mounted: bool,
    pub total: u64,
    pub free: u64,
}

impl Volume {
    pub fn used(&self) -> u64 {
        self.total - self.free
    }

    pub fn percent(&self, bytes: u64) -> f64 {
        bytes as f64 / self.total.max(1) as f64 * 100.0
    }
}

#[derive(Clone, Default, Debug)]
pub struct Disk {
    pub root: Volume,
    /// The optional second drive, and the flows of both drives while it is mounted.
    pub external: Option<(Volume, Option<[Flow; 2]>)>,
    /// All drives together.
    pub flow: Flow,
}

#[derive(Clone, Default, Debug)]
pub struct System {
    pub uptime_seconds: u64,
    pub processes: usize,
    pub cpu_temperature: Option<f64>,
    pub battery: Option<Battery>,
    /// CPU use of this program in percent of one core.
    pub own_cpu: f64,
    /// Its share of all CPU time that is in use, in percent.
    pub own_share: Option<f64>,
    pub own_memory: u64,
}

#[derive(Clone, Copy, Debug)]
pub struct Battery {
    pub percent: u32,
    pub charging: bool,
}

/// What the charts show: the flows at the last 60 frames.
#[derive(Clone, Default, Debug)]
pub struct History {
    pub network: VecDeque<Flow>,
    pub swap: VecDeque<Flow>,
    pub disk: VecDeque<Flow>,
}

impl History {
    pub fn push(&mut self, s: &Snapshot) {
        let swap = s.memory.swap.as_ref().map_or(Flow::default(), |s| s.flow);
        for (list, flow) in [(&mut self.network, s.network), (&mut self.swap, swap), (&mut self.disk, s.disk.flow)] {
            if list.len() == 60 {
                list.pop_front();
            }
            list.push_back(flow);
        }
    }
}

#[derive(Clone, Default, Debug, PartialEq)]
pub struct Step {
    pub current: usize,
    pub total: usize,
}

#[derive(Clone, Default, Debug)]
pub struct Quota {
    pub used_percent: f64,
    pub resets_at: Option<f64>,
}

/// What one column of the agents panel shows.
#[derive(Clone, Default, Debug)]
pub struct Agent {
    /// The agent's data directory exists.
    pub available: bool,
    /// Tokens of the local day; input includes cache reads and writes.
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub seconds_since_active: Option<u64>,
    pub project: Option<String>,
    /// The last thing the agent said, as Markdown.
    pub message: Option<String>,
    pub model: Option<String>,
    pub step: Option<Step>,
    pub quota: Option<Quota>,
    /// Running a turn: the column breathes.
    pub working: bool,
    /// Finished a turn or needs the user: the column flashes.
    pub attention: bool,
    /// Why it waits, e.g. "permission prompt".
    pub waiting_for: Option<String>,
}

impl Agent {
    pub fn busy(&self) -> bool {
        self.working || self.attention
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AgentKind {
    Claude,
    Codex,
}

#[derive(Clone, Default, Debug)]
pub struct Snapshot {
    pub cpu: Cpu,
    pub gpu: Gpu,
    pub memory: Memory,
    pub disk: Disk,
    pub network: Flow,
    pub system: System,
    pub history: History,
    pub claude: Agent,
    pub codex: Agent,
}

impl Snapshot {
    pub fn agent(&self, kind: AgentKind) -> &Agent {
        match kind {
            AgentKind::Claude => &self.claude,
            AgentKind::Codex => &self.codex,
        }
    }
}
