//! GPU load and memory of Intel graphics, as far as an ordinary user may see it.

use crate::snapshot::Gpu;
use std::collections::HashMap;
use std::fs::{read_dir, read_link, read_to_string};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Finding the programs that use the GPU means looking at all open files.
const RESCAN: Duration = Duration::from_secs(60);

#[derive(Default)]
pub struct GpuCollector {
    /// Milliseconds the GPU has spent powered down.
    sleep_counter: Option<PathBuf>,
    /// Statistics of each GPU client, by its id. Only the user's own programs
    /// are visible.
    clients: HashMap<u64, PathBuf>,
    scanned: Option<Instant>,
    /// Time of the previous reading, the sleep counter and the clients' render time.
    previous: Option<(Instant, u64, HashMap<u64, u64>)>,
}

impl GpuCollector {
    pub fn new() -> Self {
        let cards = read_dir("/sys/class/drm").into_iter().flatten().flatten();
        let mut counters = cards.map(|c| c.path().join("gt/gt0/rc6_residency_ms"));
        Self { sleep_counter: counters.find(|c| c.exists()), ..Self::default() }
    }

    pub fn collect(&mut self) -> Gpu {
        let now = Instant::now();
        let Some(counter) = &self.sleep_counter else { return Gpu::default() };
        let asleep: u64 = read_to_string(counter).ok().and_then(|s| s.trim().parse().ok()).unwrap_or(0);
        if self.scanned.is_none_or(|t| now - t >= RESCAN) {
            self.clients = find_clients();
            self.scanned = Some(now);
        }
        let mut gpu = Gpu::default();
        let mut render_times = HashMap::new();
        for (&id, path) in &self.clients {
            let Some(client) = read_to_string(path).ok().and_then(|s| Client::parse(&s)) else { continue };
            gpu.memory_used += client.resident;
            gpu.memory_allocated += client.total;
            render_times.insert(id, client.render);
        }
        if let Some((then, asleep0, times0)) = &self.previous {
            let elapsed = (now - *then).as_secs_f64();
            let percent = |seconds: f64| (seconds / elapsed * 100.0).clamp(0.0, 100.0).round() as u32;
            gpu.device = percent(elapsed - asleep.saturating_sub(*asleep0) as f64 / 1e3);
            let busy = render_times.iter().map(|(id, t)| t.saturating_sub(*times0.get(id).unwrap_or(t)));
            gpu.renderer = percent(busy.sum::<u64>() as f64 / 1e9);
        }
        self.previous = Some((now, asleep, render_times));
        gpu
    }
}

/// The fields of `/proc/PID/fdinfo/FD` that describe a GPU client.
#[derive(Debug, PartialEq)]
struct Client {
    id: u64,
    /// Nanoseconds on the render engine.
    render: u64,
    total: u64,
    resident: u64,
}

impl Client {
    fn parse(text: &str) -> Option<Self> {
        let field = |name: &str| {
            let value = text.lines().find_map(|l| l.strip_prefix(name)?.strip_prefix(':'))?;
            value.split_whitespace().next()?.parse::<u64>().ok()
        };
        Some(Self {
            id: field("drm-client-id")?,
            render: field("drm-engine-render")?,
            total: field("drm-total-system0")? * 1024,
            resident: field("drm-resident-system0")? * 1024,
        })
    }
}

fn find_clients() -> HashMap<u64, PathBuf> {
    let mut clients = HashMap::new();
    for process in read_dir("/proc").into_iter().flatten().flatten() {
        // Other users' processes cannot be read
        for fd in read_dir(process.path().join("fd")).into_iter().flatten().flatten() {
            if read_link(fd.path()).is_ok_and(|target| target.starts_with(Path::new("/dev/dri"))) {
                let info = process.path().join("fdinfo").join(fd.file_name());
                if let Some(client) = read_to_string(&info).ok().and_then(|s| Client::parse(&s)) {
                    clients.insert(client.id, info);
                }
            }
        }
    }
    clients
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_statistics() {
        let text = "pos:\t0\ndrm-driver:\ti915\ndrm-client-id:\t86\ndrm-total-system0:\t661372 KiB\n\
            drm-shared-system0:\t272400 KiB\ndrm-resident-system0:\t384492 KiB\n\
            drm-engine-render:\t101213662576 ns\n";
        let expected = Client { id: 86, render: 101213662576, total: 661372 << 10, resident: 384492 << 10 };
        assert_eq!(Client::parse(text), Some(expected));
        assert_eq!(Client::parse("pos:\t0\nflags:\t02\n"), None);
    }
}
