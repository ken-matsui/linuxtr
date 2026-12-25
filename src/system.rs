//! CPU, memory and system metrics from `/proc` and `/sys`.

use crate::snapshot::{Battery, Cpu, Flow, Memory, Swap, System};
use crate::storage::Meter;
use rustix::time::{ClockId, clock_gettime};
use std::collections::HashMap;
use std::fs::{read_dir, read_to_string};
use std::path::PathBuf;
use std::time::{Duration, Instant};

pub struct SystemCollector {
    performance: Vec<usize>,
    /// Busy and total ticks of each CPU at the previous reading.
    previous: HashMap<usize, [u64; 2]>,
    saturated_since: HashMap<usize, Instant>,
    swap: Meter,
    own: OwnLoad,
    installed: u64,
    temperatures: Vec<PathBuf>,
}

impl SystemCollector {
    pub fn new() -> Self {
        Self {
            // Hybrid Intel CPUs list their performance cores here
            performance: read_to_string("/sys/devices/cpu_core/cpus").map(|s| parse_cpu_list(&s)).unwrap_or_default(),
            previous: HashMap::new(),
            saturated_since: HashMap::new(),
            swap: Meter::default(),
            own: OwnLoad::default(),
            installed: installed_memory().unwrap_or(0),
            temperatures: cpu_sensors(),
        }
    }

    pub fn cpu(&mut self) -> Cpu {
        let stat = read_to_string("/proc/stat").unwrap_or_default();
        let (mut performance, mut efficiency) = (Vec::new(), Vec::new());
        for (id, ticks) in parse_stat(&stat) {
            let [busy, total] = ticks;
            let [busy0, total0] = self.previous.insert(id, ticks).unwrap_or_default();
            // Some counters may step back a little
            let share = busy.saturating_sub(busy0) as f64 / total.saturating_sub(total0).max(1) as f64;
            let percent = share.min(1.0) * 100.0;
            // A core that hovers around the threshold stays saturated
            if percent >= Cpu::SATURATED {
                self.saturated_since.entry(id).or_insert_with(Instant::now);
            } else if percent < 70.0 {
                self.saturated_since.remove(&id);
            }
            let saturated = self.saturated_since.get(&id).map(|t| t.elapsed().as_secs_f64());
            let hybrid = !self.performance.is_empty();
            let group = if hybrid && !self.performance.contains(&id) { &mut efficiency } else { &mut performance };
            group.push((percent, saturated));
        }
        let performance_cores = performance.len();
        let (per_core, saturated): (Vec<_>, _) = [performance, efficiency].concat().into_iter().unzip();
        let mut load = [0.0; 3];
        let text = read_to_string("/proc/loadavg").unwrap_or_default();
        for (l, field) in load.iter_mut().zip(text.split(' ')) {
            *l = field.parse().unwrap_or(0.0);
        }
        Cpu {
            total: per_core.iter().sum::<f64>() / per_core.len().max(1) as f64,
            per_core,
            performance_cores,
            saturated,
            load,
        }
    }

    pub fn memory(&mut self) -> Memory {
        let mut memory = parse_meminfo(&read_to_string("/proc/meminfo").unwrap_or_default());
        memory.installed = self.installed.max(memory.total);
        let stalls = read_to_string("/proc/pressure/memory").unwrap_or_default();
        memory.pressure = pressure(&stalls, memory.available as f64 / memory.total.max(1) as f64);
        if let Some(swap) = &mut memory.swap {
            let events = read_to_string("/proc/vmstat").unwrap_or_default();
            let bytes = |name| {
                let count = events.lines().find_map(|l| l.strip_prefix(name)?.strip_prefix(' ')?.parse::<u64>().ok());
                count.unwrap_or(0) * rustix::param::page_size() as u64
            };
            swap.flow = self.swap.measure([bytes("pswpin"), bytes("pswpout")]);
        }
        memory
    }

    pub fn system(&mut self) -> System {
        let uptime = read_to_string("/proc/uptime").unwrap_or_default();
        let is_pid = |name: std::ffi::OsString| name.as_encoded_bytes()[0].is_ascii_digit();
        let own = self.own.measure();
        System {
            uptime_seconds: uptime.split('.').next().and_then(|s| s.parse().ok()).unwrap_or(0),
            processes: read_dir("/proc").map_or(0, |d| d.flatten().filter(|e| is_pid(e.file_name())).count()),
            cpu_temperature: self.temperatures.iter().filter_map(read_millidegrees).reduce(f64::max),
            battery: battery(),
            own_cpu: own.0,
            own_share: own.1,
            own_memory: own_memory(),
        }
    }
}

impl Default for SystemCollector {
    fn default() -> Self {
        Self::new()
    }
}

/// CPU use of this process, and its share of all CPU time that is in use.
#[derive(Default)]
struct OwnLoad {
    /// CPU time of this process, then busy and total ticks of all CPUs.
    previous: Option<(Instant, Duration, [u64; 2])>,
    result: (f64, Option<f64>),
}

impl OwnLoad {
    fn measure(&mut self) -> (f64, Option<f64>) {
        // A shorter window would jump with every frame
        if self.previous.as_ref().is_none_or(|p| p.0.elapsed().as_secs_f64() >= 1.9) {
            let time = clock_gettime(ClockId::ProcessCPUTime);
            let used = Duration::new(time.tv_sec as u64, time.tv_nsec as u32);
            let stat = read_to_string("/proc/stat").unwrap_or_default();
            let (mut ticks, mut cpus) = ([0; 2], 0.0);
            for (_, [busy, total]) in parse_stat(&stat) {
                ticks = [ticks[0] + busy, ticks[1] + total];
                cpus += 1.0;
            }
            let now = Instant::now();
            if let Some((then, used0, [busy0, total0])) = self.previous {
                let cores = (used - used0).as_secs_f64() / (now - then).as_secs_f64();
                let all = ticks[0].saturating_sub(busy0) as f64 / ticks[1].saturating_sub(total0).max(1) as f64 * cpus;
                self.result = (cores * 100.0, (all > 0.01).then(|| (cores / all * 100.0).min(100.0)));
            }
            self.previous = Some((now, used, ticks));
        }
        self.result
    }
}

/// Memory that only this process uses, wherever the kernel keeps it.
fn own_memory() -> u64 {
    let status = read_to_string("/proc/self/status").unwrap_or_default();
    let values = parse_fields(&status);
    ["RssAnon", "VmSwap"].iter().filter_map(|n| values.get(n)).sum()
}

fn battery() -> Option<Battery> {
    let supplies = read_dir("/sys/class/power_supply").ok()?.flatten().map(|e| e.path());
    let read = |path: &PathBuf, name| read_to_string(path.join(name)).unwrap_or_default().trim().to_owned();
    // Mice and keyboards have batteries of scope "Device"
    let battery = supplies.into_iter().find(|p| read(p, "type") == "Battery" && read(p, "scope") != "Device")?;
    // macOS calls it charging whenever mains power is connected
    Some(Battery {
        percent: read(&battery, "capacity").parse().ok()?,
        charging: read(&battery, "status") != "Discharging",
    })
}

/// `0-3,8` as individual numbers.
fn parse_cpu_list(list: &str) -> Vec<usize> {
    let range = |part: &str| {
        let (first, last) = part.split_once('-').unwrap_or((part, part));
        Some(first.parse().ok()?..=last.parse().ok()?)
    };
    list.trim().split(',').filter_map(range).flatten().collect()
}

/// Busy and total ticks per CPU. Waiting for I/O is idle time, as on macOS.
fn parse_stat(stat: &str) -> impl Iterator<Item = (usize, [u64; 2])> {
    stat.lines().filter_map(|line| {
        let mut fields = line.strip_prefix("cpu")?.split(' ');
        let id = fields.next()?.parse().ok()?;
        // user nice system idle iowait irq softirq steal; guests are part of user
        let t: Vec<u64> = fields.take(8).filter_map(|f| f.parse().ok()).collect();
        let total: u64 = t.iter().sum();
        Some((id, [total - t.get(3)? - t.get(4)?, total]))
    })
}

/// The lines `Name: 123 kB` of a file in `/proc`, in bytes.
fn parse_fields(text: &str) -> HashMap<&str, u64> {
    let field = |l| {
        let (name, value) = str::split_once(l, ':')?;
        Some((name, value.trim().strip_suffix(" kB")?.parse::<u64>().ok()? * 1024))
    };
    text.lines().filter_map(field).collect()
}

fn parse_meminfo(text: &str) -> Memory {
    let values = parse_fields(text);
    let sum = |names: &[&str]| names.iter().filter_map(|n| values.get(n)).sum::<u64>();
    Memory {
        installed: 0,
        total: sum(&["MemTotal"]),
        active: sum(&["Active"]),
        // What the kernel can neither swap nor drop, like wired memory
        wired: sum(&["Unevictable", "SUnreclaim", "KernelStack", "PageTables", "SecPageTables", "Percpu"]),
        // Size of the compressed pool, like "occupied by compressor"
        compressed: sum(&["Zswap"]),
        available: sum(&["MemAvailable"]),
        pressure: 1,
        // Pages in the compressed pool have a place on disk, but do not use it
        swap: values
            .get("SwapTotal")
            .map(|total| Swap { used: total.saturating_sub(sum(&["SwapFree", "Zswapped"])), flow: Flow::default() }),
    }
}

/// macOS reports 1 (normal), 2 (warning) or 4 (critical). The closest Linux
/// signal is the share of the last 10 s in which tasks waited for memory.
fn pressure(stalls: &str, available: f64) -> u8 {
    let avg10 = |kind: &str| -> f64 {
        let line = stalls.lines().find_map(|l| l.strip_prefix(kind)?.strip_prefix(" avg10="));
        line.and_then(|l| l.split(' ').next()?.parse().ok()).unwrap_or(0.0)
    };
    if avg10("full") >= 10.0 || available < 0.05 {
        4
    } else if avg10("some") >= 10.0 || available < 0.10 {
        2
    } else {
        1
    }
}

/// `MemTotal` lacks what firmware and kernel reserve, so add up the memory blocks.
fn installed_memory() -> Option<u64> {
    let dir = "/sys/devices/system/memory";
    let block = u64::from_str_radix(read_to_string(format!("{dir}/block_size_bytes")).ok()?.trim(), 16).ok()?;
    let online = |e: &std::fs::DirEntry| read_to_string(e.path().join("online")).is_ok_and(|s| s.trim() == "1");
    Some(read_dir(dir).ok()?.flatten().filter(online).count() as u64 * block)
}

/// The package sensor is the maximum over the die; without one, use all sensors.
fn cpu_sensors() -> Vec<PathBuf> {
    let mut inputs = Vec::new();
    for chip in read_dir("/sys/class/hwmon").into_iter().flatten().flatten() {
        let name = read_to_string(chip.path().join("name")).unwrap_or_default();
        if !["coretemp", "k10temp", "zenpower"].contains(&name.trim()) {
            continue;
        }
        for file in read_dir(chip.path()).into_iter().flatten().flatten() {
            let path = file.path();
            let Some(prefix) = path.to_str().and_then(|p| p.strip_suffix("_input")) else { continue };
            let label = read_to_string(format!("{prefix}_label")).unwrap_or_default();
            if label.starts_with("Package") {
                return vec![path];
            }
            inputs.push(path);
        }
    }
    inputs
}

fn read_millidegrees(path: &PathBuf) -> Option<f64> {
    Some(read_to_string(path).ok()?.trim().parse::<f64>().ok()? / 1000.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpu_lists() {
        assert_eq!(parse_cpu_list("0-3,8\n"), [0, 1, 2, 3, 8]);
        assert!(parse_cpu_list("\n").is_empty());
    }

    #[test]
    fn busy_excludes_idle_and_iowait() {
        let stat = "cpu  9 9 9 9 9 9 9 9 0 0\ncpu0 10 1 5 70 4 2 3 0 0 0\ncpu12 1 0 0 1 0 0 0 0 0 0\nintr 5\n";
        assert_eq!(parse_stat(stat).collect::<Vec<_>>(), [(0, [21, 95]), (12, [1, 2])]);
    }

    #[test]
    fn meminfo() {
        let m = parse_meminfo(
            "MemTotal: 100 kB\nMemAvailable: 40 kB\nActive: 30 kB\nActive(anon): 9 kB\nSUnreclaim: 5 kB\nPercpu: 1 kB\nZswap: 7 kB\nZswapped: 20 kB\nSwapTotal: 90 kB\nSwapFree: 60 kB\n",
        );
        assert_eq!([m.total, m.available, m.active, m.wired, m.compressed], [100, 40, 30, 6, 7].map(|k| k * 1024));
        assert_eq!(m.swap.unwrap().used, 10 * 1024);
    }

    #[test]
    fn pressure_levels() {
        let psi = |some, full| {
            format!(
                "some avg10={some} avg60=0.00 avg300=0.00 total=1\nfull avg10={full} avg60=0.00 avg300=0.00 total=1\n"
            )
        };
        assert_eq!(pressure(&psi("0.00", "0.00"), 0.5), 1);
        assert_eq!(pressure(&psi("12.50", "3.00"), 0.5), 2);
        assert_eq!(pressure(&psi("40.00", "20.00"), 0.5), 4);
        assert_eq!(pressure("", 0.08), 2);
    }
}
