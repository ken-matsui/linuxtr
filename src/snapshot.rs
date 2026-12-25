//! The values the dashboard shows, independent of where they come from.

use jiff::civil::Date;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};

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

/// What Claude Code and Codex have used.
#[derive(Clone, Default, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Usage {
    pub claude: Account,
    pub codex: Account,
}

#[derive(Clone, Default, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Account {
    /// When the limits were read, in epoch seconds; 0 if never.
    pub read_at: i64,
    pub plan: Option<String>,
    pub limits: Vec<Limit>,
    /// Codex: the balance, and how often the limits can be reset early.
    pub credits: Option<String>,
    pub saved_resets: Option<u32>,
    pub days: BTreeMap<Date, Day>,
}

#[derive(Clone, Default, Debug, Serialize, Deserialize)]
pub struct Limit {
    pub name: String,
    pub used_percent: f64,
    /// Epoch seconds.
    pub resets_at: Option<i64>,
    /// Length in seconds.
    pub window: Option<i64>,
}

#[derive(Clone, Default, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Day {
    /// Input, output and cache.
    pub tokens: u64,
    /// The part that was read from the cache.
    pub cached: u64,
    /// Dollars at the prices of the API.
    pub cost: f64,
    /// Dollars that the cache saved.
    pub saved: f64,
    pub active_seconds: i64,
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
    pub usage: Usage,
    /// Claude Code sessions that work, and that wait for the user.
    pub claude_sessions: [usize; 2],
}
