//! Capacity of the drives, and disk and network traffic.

use crate::snapshot::{Disk, Flow, Volume};
use rustix::fs::{major, minor, statvfs};
use std::fs::{canonicalize, metadata, read_dir, read_to_string};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::Instant;

/// Turns two growing byte counters into rates.
#[derive(Default)]
pub struct Meter(Option<(Instant, [u64; 2])>);

impl Meter {
    pub fn measure(&mut self, counters: [u64; 2]) -> Flow {
        let now = Instant::now();
        let Some((then, previous)) = self.0.replace((now, counters)) else { return Flow::default() };
        let elapsed = (now - then).as_secs_f64();
        // Counters shrink when a device disappears
        let rate = |i: usize| counters[i].saturating_sub(previous[i]) as f64 / elapsed;
        Flow { input: rate(0), output: rate(1) }
    }
}

pub struct StorageCollector {
    external: Option<PathBuf>,
    all: Meter,
    /// Of the root drive and the external one.
    drives: [Meter; 2],
    network: Meter,
}

impl StorageCollector {
    pub fn new(external: Option<PathBuf>) -> Self {
        Self { external, all: Meter::default(), drives: Default::default(), network: Meter::default() }
    }

    pub fn disk(&mut self) -> Disk {
        let all = read_dir("/sys/block").into_iter().flatten().flatten().map(|d| d.path());
        // Only hardware has a device; loop and mapped devices would count twice
        let all = all.filter(|d| d.join("device").exists()).map(|d| drive_bytes(&d));
        let flow = self.all.measure(sum(all));
        let external = self.external.clone().map(|path| {
            let name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned();
            let is_mount = metadata(&path).is_ok_and(|m| {
                path.parent().and_then(|p| metadata(p).ok()).is_some_and(|parent| parent.dev() != m.dev())
            });
            if !is_mount {
                return (Volume { name, ..Volume::default() }, None);
            }
            let drives = [drive_of(Path::new("/")), drive_of(&path)];
            let flows = match drives {
                [Some(a), Some(b)] => {
                    Some([self.drives[0].measure(drive_bytes(&a)), self.drives[1].measure(drive_bytes(&b))])
                }
                _ => None,
            };
            (volume(&path, name), flows)
        });
        Disk { root: volume(Path::new("/"), "Storage".into()), external, flow }
    }

    pub fn network(&mut self) -> Flow {
        let interfaces = read_dir("/sys/class/net").into_iter().flatten().flatten().map(|i| i.path());
        // Traffic of bridges and tunnels also passes through the hardware
        let interfaces = interfaces.filter(|i| i.join("device").exists());
        let counter = |i: &Path, name| {
            read_to_string(i.join("statistics").join(name)).ok().and_then(|s| s.trim().parse().ok()).unwrap_or(0)
        };
        self.network.measure(sum(interfaces.map(|i| [counter(&i, "rx_bytes"), counter(&i, "tx_bytes")])))
    }
}

fn sum(counters: impl Iterator<Item = [u64; 2]>) -> [u64; 2] {
    counters.fold([0, 0], |[a, b], [c, d]| [a + c, b + d])
}

/// Like `df`, but the space reserved for root counts as used.
fn volume(path: &Path, name: String) -> Volume {
    let Ok(s) = statvfs(path) else { return Volume { name, ..Volume::default() } };
    Volume { name, mounted: true, total: s.f_blocks * s.f_frsize, free: s.f_bavail * s.f_frsize }
}

/// The directory in `/sys` of the hardware below a mounted file system.
fn drive_of(path: &Path) -> Option<PathBuf> {
    let dev = metadata(path).ok()?.dev();
    let mut device = canonicalize(format!("/sys/dev/block/{}:{}", major(dev), minor(dev))).ok()?;
    // Encrypted and logical volumes lead to what they are made of
    while let Some(slave) = read_dir(device.join("slaves")).into_iter().flatten().flatten().next() {
        device = canonicalize(slave.path()).ok()?;
    }
    if device.join("partition").exists() {
        device.pop();
    }
    Some(device)
}

/// Bytes read from and written to a drive since boot.
fn drive_bytes(drive: &Path) -> [u64; 2] {
    parse_stat(&read_to_string(drive.join("stat")).unwrap_or_default()).unwrap_or_default()
}

fn parse_stat(stat: &str) -> Option<[u64; 2]> {
    // reads, merged reads, sectors read, ms, writes, merged writes, sectors written, …
    let sectors = |i| stat.split_whitespace().nth(i)?.parse::<u64>().ok();
    Some([sectors(2)? * 512, sectors(6)? * 512])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sectors_are_512_bytes() {
        let stat = " 1105407   223034 98765432  1234   555 66 1000 7 0 8 9 0 0 0 0 0 0\n";
        assert_eq!(parse_stat(stat), Some([98765432 * 512, 512000]));
        assert_eq!(parse_stat(""), None);
    }

    #[test]
    fn meters_need_two_readings_and_ignore_resets() {
        let mut m = Meter::default();
        assert_eq!(m.measure([1000, 1000]).input, 0.0);
        std::thread::sleep(std::time::Duration::from_millis(10));
        let flow = m.measure([2000, 10]);
        assert!(flow.input > 0.0 && flow.input <= 100e3);
        assert_eq!(flow.output, 0.0);
    }
}
