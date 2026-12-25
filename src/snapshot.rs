//! The values the dashboard shows, independent of where they come from.

use jiff::ZonedDateTime;
use jiff::tz::TimeZone;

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
    pub total: f64,
    pub load: [f64; 3],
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
}

#[derive(Clone, Default, Debug)]
pub struct System {
    pub uptime_seconds: u64,
    pub processes: usize,
    pub cpu_temperature: Option<f64>,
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
    pub memory: Memory,
    pub system: System,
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

    /// The fixed showcase data of MacTR's `--demo` and `--snapshot`, whose
    /// cores wave with time. The reference images were made from it.
    pub fn demo(now: &Now) -> Self {
        const GB: u64 = 1 << 30;
        let per_core: Vec<f64> =
            (0..10).map(|i| 25.0 + 55.0 * (0.5 + 0.5 * (now.epoch * 1.3 + i as f64 * 0.9).sin())).collect();
        let agent = |input, output, ago, project: &str, message: &str, current, total| Agent {
            available: true,
            input_tokens: input,
            output_tokens: output,
            seconds_since_active: Some(ago),
            project: Some(project.into()),
            message: Some(message.into()),
            step: Some(Step { current, total }),
            working: true,
            ..Agent::default()
        };
        let claude = "已完成 AI Agents 面板的三项优化，改动集中在两个文件：\n\n\
            | 文件 | 改动 |\n|---|---|\n\
            | Collector | 解析消息与待办 |\n| Renderer | 表格化排版 |";
        let codex = "已完成部署，四个服务全部推送到 `main`：\n\n\
            | 服务 | 提交 | 文件 |\n|---|---|---:|\n\
            | `api-gateway` | `a4872c56` | 24 |\n| `auth-service` | `4d6934de` | 10 |\n\
            | `web-client` | `9b0e17aa` | 32 |\n| `job-worker` | `ac02bea6` | 88 |";
        Self {
            cpu: Cpu {
                total: per_core.iter().sum::<f64>() / 10.0,
                per_core,
                performance_cores: 8,
                load: [3.5, 4.2, 3.8],
            },
            memory: Memory {
                installed: 32 * GB,
                total: 32 * GB,
                active: 9 * GB,
                wired: 3 * GB,
                compressed: 2 * GB,
                available: 18 * GB,
                pressure: 1,
            },
            system: System { uptime_seconds: 27 * 3600 + 3 * 60, processes: 612, cpu_temperature: Some(52.0) },
            claude: agent(48_300_000, 512_000, 3, "MacTR", claude, 3, 4),
            codex: Agent {
                // MacTR computes the reset a moment before it draws the frame
                quota: Some(Quota { used_percent: 57.0, resets_at: Some(now.epoch + 6.0 * 86400.0 - 0.001) }),
                ..agent(60_100_000, 375_000, 6, "web-service", codex, 4, 6)
            },
        }
    }
}
