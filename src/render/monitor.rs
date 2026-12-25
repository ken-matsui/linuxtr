//! The dashboard of the original MacTR: CPU | GPU | memory | disk | system.
//!
//! A direct port of `MonitorRenderer.swift` in version 1.3.24. Coordinates,
//! sizes and the truncation of fractions follow the original, so keep them as
//! they are.

use super::{Draw, PANEL_H, PANEL_W, PANEL_Y, panel_x};
use crate::canvas::rect;
use crate::color::Color;
use crate::snapshot::{Battery, Cpu, Disk, Flow, Gpu, Memory, Snapshot, System, Volume};
use crate::text::{Weight::*, font, regular};
use jiff::ZonedDateTime;
use std::collections::VecDeque;

/// Seconds after which a saturated core counts as chronic load.
const CHRONIC: f64 = 3600.0;

pub fn background(d: &mut Draw) {
    for (i, accent) in [d.c.blue, d.c.magenta, d.c.green, d.c.orange, d.c.cyan].into_iter().enumerate() {
        d.panel(panel_x(i as i32), PANEL_W, accent);
    }
}

pub fn render(d: &mut Draw, s: &Snapshot, now: &ZonedDateTime) {
    d.cpu(&s.cpu, s.system.cpu_temperature);
    d.gpu(&s.gpu, s.network, &s.history.network);
    d.memory(&s.memory, &s.history.swap);
    d.disk(&s.disk, &s.history.disk);
    d.system(&s.system, s.cpu.load, now);
}

/// One half of a mirrored bar chart.
struct Series<'a> {
    values: &'a dyn Fn(&Flow) -> f64,
    color: Color,
    label: String,
}

impl Draw {
    /// The part that the CPU, GPU, memory and disk panels have in common.
    fn main_gauge(&mut self, x: i32, percent: f64, colors: (Color, Color)) {
        let (cx, cy) = (x + 100, PANEL_Y + 138);
        self.gauge((cx, cy), 70.0, 13.0, percent, colors);
        self.write_centered(&format!("{percent:.0}"), cx, cy - 28, font(50, Bold), self.c.text_w);
        self.write_centered("%", cx, cy + 24, regular(20), self.c.text_s);
    }

    fn cpu(&mut self, cpu: &Cpu, temperature: Option<f64>) {
        let (x, pw, py, ph) = (panel_x(0), PANEL_W, PANEL_Y, PANEL_H);
        self.write("CPU", x + 20, py + 14, font(24, Bold), self.c.blue);
        // Length is the mean load. The color tells of saturated cores, which hardly move the mean
        self.main_gauge(x, cpu.total, self.c.severity(severity(cpu)));

        // Per-core bars: efficiency cores first, then performance cores
        let (bar_x, bar_w) = (x + 194, pw - 218);
        let cores = cpu.per_core.len();
        let bottom = py + ph - 96;
        let size = match cores {
            17.. => 12,
            11.. => 14,
            _ => 16,
        };
        let bar_h = if cores > 16 { 8 } else { 10 };
        let spacing = 36.min((bottom - py - 18) / (cores as i32).max(1));
        let start = py + 18 + spacing / 2;
        let performance = (0..cpu.performance_cores).map(|i| (i, format!("P{}", i + 1), self.c.text_d));
        let efficiency = (cpu.performance_cores..cores).zip(1..).map(|(i, n)| (i, format!("E{n}"), self.c.cyan));
        let rows: Vec<_> = efficiency.chain(performance).collect();
        for (row, (core, label, label_color)) in rows.into_iter().enumerate() {
            let y = start + row as i32 * spacing;
            if y + size as i32 > bottom {
                break;
            }
            let pct = cpu.per_core[core];
            self.write(&label, bar_x, y, regular(size), label_color);
            self.bar(bar_x + 28, y + 4, bar_w - 104, bar_h, pct, self.c.percent(pct).0);
            self.write(&format!("{pct:.0}%"), bar_x + bar_w - 72, y, regular(size), self.c.text_s);
            if let Some(seconds) = cpu.saturated.get(core).copied().flatten() {
                let (weight, color) = if seconds >= CHRONIC { (Bold, self.c.red) } else { (Regular, self.c.orange) };
                self.write(&duration(seconds), bar_x + bar_w - 30, y, font(size - 1, weight), color);
            }
        }

        let y = py + ph - 92;
        if let Some(t) = temperature {
            let color = if t > 65.0 {
                self.c.red
            } else if t > 50.0 {
                self.c.orange
            } else {
                self.c.green
            };
            self.write("Temp", x + 16, y, font(22, Medium), self.c.text_l);
            self.write(&format!("{t:.0}°C"), x + 76, y - 2, font(30, Bold), color);
        }
        let [l1, l5, l15] = cpu.load;
        self.write(&format!("Load  {l1:.1} / {l5:.1} / {l15:.1}"), x + 16, y + 38, regular(18), self.c.text_d);
    }

    fn gpu(&mut self, gpu: &Gpu, network: Flow, history: &VecDeque<Flow>) {
        let (x, pw, py) = (panel_x(1), PANEL_W, PANEL_Y);
        self.write("GPU", x + 20, py + 14, font(24, Bold), self.c.magenta);
        if gpu.cores > 0 {
            self.write(&format!("{} cores", gpu.cores), x + pw - 95, py + 16, regular(18), self.c.text_d);
        }
        self.main_gauge(x, gpu.device as f64, (self.c.magenta, self.c.magenta_d));

        let (rx, rw) = (x + 194, pw - 218);
        self.write("Utilization", rx, py + 48, regular(18), self.c.text_l);
        let mut ry = py + 76;
        for (label, value, color) in [
            ("Device", gpu.device, self.c.magenta),
            ("Renderer", gpu.renderer, self.c.purple),
            ("Tiler", gpu.tiler, self.c.cyan),
        ] {
            self.write(label, rx, ry, regular(19), self.c.text_l);
            self.write(&format!("{value}%"), rx + rw - 46, ry, regular(19), self.c.text_s);
            self.bar(rx, ry + 24, rw, 10, value as f64, color);
            ry += 48;
        }

        let (mx, mw, my) = (x + 16, pw - 32, py + 244);
        let (used, allocated) = (gpu.memory_used >> 20, gpu.memory_allocated >> 20);
        self.write("GPU Memory", mx, my, regular(20), self.c.text_l);
        let (used_text, allocated_text) = (used.to_string(), format!(" / {allocated} MB"));
        let right = (mx + mw) as f32 - self.text.width(&allocated_text, regular(19));
        let left = right - self.text.width(&used_text, font(19, Semibold));
        self.write(&used_text, left as i32, my, font(19, Semibold), self.c.text_w);
        self.write(&allocated_text, right as i32, my, regular(19), self.c.text_d);
        if allocated > 0 {
            self.bar(mx, my + 30, mw, 11, used as f64 / allocated as f64 * 100.0, self.c.magenta);
        }

        self.trend("Network", x + 16, pw - 32);
        let received =
            Series { values: &|f| f.input, color: self.c.cyan, label: format!("↓ {}", rate(network.input)) };
        let sent =
            Series { values: &|f| f.output, color: self.c.orange, label: format!("↑ {}", rate(network.output)) };
        self.mirror_chart(x + 16, pw - 32, history, [received, sent]);
    }

    fn memory(&mut self, mem: &Memory, history: &VecDeque<Flow>) {
        let (x, pw, py) = (panel_x(2), PANEL_W, PANEL_Y);
        let gb = |bytes: u64| bytes as f64 / (1u64 << 30) as f64;
        self.write("MEMORY", x + 20, py + 14, font(24, Bold), self.c.green);
        self.write(&format!("{:.0} GB", gb(mem.installed)), x + pw - 75, py + 16, regular(18), self.c.text_d);
        // Length is the used share, color is the memory pressure
        self.main_gauge(x, mem.percent(), self.c.pressure(mem.pressure));

        let (rx, rw) = (x + 194, pw - 218);
        self.write("Breakdown", rx, py + 48, regular(18), self.c.text_l);
        let mut ry = py + 76;
        for (label, bytes, color) in [
            ("Active", mem.active, self.c.green),
            ("Wired", mem.wired, self.c.orange),
            ("Compressed", mem.compressed, self.c.purple),
            ("Available", mem.available, self.c.cyan),
        ] {
            let value = gb(bytes);
            let value = if value >= 100.0 { format!("{value:.0}G") } else { format!("{value:.1}G") };
            // A label shrinks if it would touch its value
            let room = rw - self.width(&value, regular(19)) - 8;
            let size = (14..=19).rev().find(|&s| s == 14 || self.width(label, regular(s)) <= room).unwrap();
            self.write(label, rx, ry + 19 - size as i32, regular(size), self.c.text_l);
            self.write_right(&value, rx + rw, ry, regular(19), self.c.text_s);
            self.bar(rx, ry + 24, rw, 10, bytes as f64 / mem.total as f64 * 100.0, color);
            ry += 48;
        }

        let (sx, sw) = (x + 16, pw - 32);
        let divider = self.trend("Swap", sx, sw);
        let Some(swap) = &mem.swap else {
            self.write_right("N/A", sx + sw, divider + 4, font(17, Semibold), self.c.text_d);
            self.write("monitoring unavailable", sx, divider + 40, regular(15), self.c.text_d);
            return;
        };
        let used = format!("{:.1} GB", gb(swap.used));
        self.write_right(&used, sx + sw, divider + 4, font(17, Semibold), self.c.text_w);
        // The color follows the activity, not the size
        let color = match swap.flow.input + swap.flow.output {
            t if t < 256e3 => self.c.green,
            t if t < 10e6 => self.c.orange,
            _ => self.c.red,
        };
        let out = Series { values: &|f| f.output, color, label: format!("out {}", rate(swap.flow.output)) };
        let back = Series { values: &|f| f.input, color, label: format!("in {}", rate(swap.flow.input)) };
        self.mirror_chart(sx, sw, history, [out, back]);
    }

    fn disk(&mut self, disk: &Disk, history: &VecDeque<Flow>) {
        let (x, pw, py) = (panel_x(3), PANEL_W, PANEL_Y);
        self.write("DISK", x + 20, py + 14, font(24, Bold), self.c.orange);
        let root = &disk.root;
        if let Some((external, _)) = &disk.external {
            self.volume_row(x, py + 52, root);
            self.rule(x + 12, x + pw - 12, py + 190);
            self.volume_row(x, py + 200, external);
        } else {
            let gb = |bytes: u64| bytes as f64 / 1e9;
            self.write(&format!("{:.0} GB", gb(root.total)), x + pw - 85, py + 16, regular(18), self.c.text_d);
            self.main_gauge(x, root.percent(root.used()), self.c.percent(root.percent(root.used())));
            let (rx, rw) = (x + 194, pw - 218);
            self.write("Storage", rx, py + 48, regular(18), self.c.text_l);
            for (label, bytes, color, ry) in
                [("Used", root.used(), self.c.orange, py + 78), ("Free", root.free, self.c.green, py + 140)]
            {
                self.write(label, rx, ry, regular(22), self.c.text_l);
                self.write(&format!("{:.0} GB", gb(bytes)), rx + rw - 80, ry, regular(22), self.c.text_s);
                self.bar(rx, ry + 30, rw, 12, root.percent(bytes), color);
            }
        }

        let (ix, iw) = (x + 12, pw - 24);
        let chart = self.trend("I/O", ix, iw) + 22;
        let read = Series { values: &|f| f.input, color: self.c.green, label: format!("R {}", rate(disk.flow.input)) };
        let write =
            Series { values: &|f| f.output, color: self.c.orange, label: format!("W {}", rate(disk.flow.output)) };
        self.mirror_chart(ix, iw, history, [read, write]);

        // The shares of the two drives, in slots wide enough for any value
        if let Some((_, Some([internal, external]))) = &disk.external {
            let style = regular(15);
            let slot = self.width("999.9M", style);
            let external_x = ix + iw - slot - 6 - self.width("Ext", style);
            let internal_right = external_x - 16;
            let internal_x = internal_right - slot - 6 - self.width("Int", style);
            for (y, a, b) in [(chart, internal.input, external.input), (chart + 76, internal.output, external.output)] {
                self.write("Int", internal_x, y, style, self.c.text_d);
                self.write_right(&compact_rate(a), internal_right, y, style, self.c.text_s);
                self.write("Ext", external_x, y, style, self.c.text_d);
                self.write_right(&compact_rate(b), ix + iw, y, style, self.c.text_s);
            }
        }
    }

    /// One of two drives, 130 pixels tall.
    fn volume_row(&mut self, x: i32, y: i32, volume: &Volume) {
        let size_text = |bytes: u64| match bytes as f64 / 1e9 {
            gb if gb >= 1000.0 => format!("{:.1} TB", gb / 1000.0),
            gb => format!("{gb:.0} GB"),
        };
        let percent = volume.percent(volume.used());
        let (cx, cy) = (x + 72, y + 66);
        self.gauge((cx, cy), 50.0, 10.0, percent, self.c.percent(percent));
        let label = if volume.mounted { format!("{percent:.0}%") } else { "—".into() };
        self.write_centered(&label, cx, cy - 18, font(30, Bold), self.c.text_w);

        // The name shrinks, then loses its end, to leave room for the total
        let (rx, rw) = (x + 140, PANEL_W - 160);
        let total = if volume.mounted { size_text(volume.total) } else { String::new() };
        let room = rw - if volume.mounted { self.width(&total, regular(17)) + 8 } else { 0 };
        let mut name = volume.name.clone();
        let fits = (14..=19).rev().find(|&s| self.width(&name, font(s, Medium)) <= room);
        let size = fits.unwrap_or(14);
        while name.chars().count() > 1 && self.width(&name, font(size, Medium)) > room {
            name.pop();
            name.pop();
            name.push('…');
        }
        let name_color = if volume.mounted { self.c.text_l } else { self.c.orange };
        self.write(&name, rx, y + 6 + 19 - size as i32, font(size, Medium), name_color);
        if !volume.mounted {
            self.write("Not connected", rx, y + 46, regular(19), self.c.text_d);
            return;
        }
        self.write_right(&total, rx + rw, y + 8, regular(17), self.c.text_d);
        for (label, bytes, color, ry) in
            [("Used", volume.used(), self.c.orange, y + 38), ("Free", volume.free, self.c.green, y + 84)]
        {
            self.write(label, rx, ry, regular(19), self.c.text_l);
            self.write_right(&size_text(bytes), rx + rw, ry, regular(19), self.c.text_s);
            self.bar(rx, ry + 26, rw, 8, volume.percent(bytes), color);
        }
    }

    fn system(&mut self, sys: &System, load: [f64; 3], now: &ZonedDateTime) {
        let (x, pw, py, ph) = (panel_x(4), PANEL_W, PANEL_Y, PANEL_H);
        let (rx, right) = (x + 20, x + pw - 20);
        self.write("SYSTEM", rx, py + 14, font(24, Bold), self.c.cyan);
        let time = |format: &str| now.strftime(format).to_string();
        self.write(&time("%H:%M:%S"), x + 16, py + 48, font(56, Medium), self.c.text_w);
        self.write(&time("%Y-%m-%d"), rx, py + 130, regular(24), self.c.text_s);
        self.write(&time("%A"), rx, py + 160, regular(20), self.c.text_l);
        self.rule(x + 16, x + pw - 16, py + 192);

        let (minutes, [l1, l5, l15]) = (sys.uptime_seconds / 60, load);
        let uptime = format!("{}d {}h {}m", minutes / 1440, minutes / 60 % 24, minutes % 60);
        for (label, value, ry) in [
            ("Uptime", uptime, py + 208),
            ("Processes", sys.processes.to_string(), py + 240),
            ("Load Avg", format!("{l1:.1} / {l5:.1} / {l15:.1}"), py + 272),
        ] {
            self.write(label, rx, ry, regular(19), self.c.text_l);
            self.write_right(&value, right, ry, regular(19), self.c.text_s);
        }
        if let Some(Battery { percent, charging }) = sys.battery {
            let (color, state) = match (charging, percent) {
                (true, _) => (self.c.green, "Charging"),
                (_, 21..) => (self.c.orange, "Battery"),
                _ => (self.c.red, "Battery"),
            };
            self.write("Battery", rx, py + 304, regular(19), self.c.text_l);
            self.write_right(&format!("{percent}% {state}"), right, py + 304, regular(19), color);
            self.bar(rx, py + 330, pw - 40, 10, percent as f64, color);
        }

        // What the dashboard itself costs
        let memory_y = py + ph - 38;
        let (cpu_y, title_y) = (memory_y - 28, memory_y - 56);
        self.rule(x + 16, x + pw - 16, title_y - 8);
        self.write("MacTR Process Load", rx, title_y, font(17, Medium), self.c.text_l);
        let mut own = format!("{:.1}% (Core)", sys.own_cpu);
        if let Some(share) = sys.own_share {
            own += &format!(" · {share:.1}% (System)");
        }
        let color = if sys.own_cpu >= 10.0 { self.c.orange } else { self.c.text_s };
        self.write("CPU", rx, cpu_y, regular(17), self.c.text_d);
        self.write_right(&own, right, cpu_y, regular(17), color);
        self.write("Mem", rx, memory_y, regular(17), self.c.text_d);
        let own_memory = format!("{:.0} MB", sys.own_memory as f64 / (1 << 20) as f64);
        self.write_right(&own_memory, right, memory_y, regular(17), self.c.text_s);
    }

    /// Divider and title of the chart at the bottom of a panel. Returns the divider's y.
    fn trend(&mut self, title: &str, x: i32, w: i32) -> i32 {
        let y = PANEL_Y + PANEL_H - 120;
        self.rule(x, x + w, y);
        self.write(title, x, y + 4, font(17, Medium), self.c.text_l);
        y
    }

    /// Bars that grow up and down from a common axis, with a label above and below.
    fn mirror_chart(&mut self, x: i32, w: i32, history: &VecDeque<Flow>, series: [Series; 2]) {
        const LABEL_H: i32 = 16;
        let y = PANEL_Y + PANEL_H - 98;
        let h = PANEL_Y + PANEL_H - y - 6;
        let half = (h - 2 * (LABEL_H + 2)) / 2;
        let middle = (y + LABEL_H + 2 + half) as f32;
        if history.is_empty() {
            return;
        }
        let max = history.iter().flat_map(|f| series.each_ref().map(|s| (s.values)(f))).fold(1.0, f64::max);
        let step = (w as f32 / history.len() as f32).max(1.0);
        self.write(&series[0].label, x, y, regular(15), series[0].color);
        self.canvas.line((x as f32, middle), ((x + w) as f32, middle), 0.5, self.c.border);
        for (side, s) in series.iter().enumerate() {
            for (i, flow) in history.iter().enumerate() {
                let bar = ((s.values)(flow) / max) as f32 * (half - 1) as f32;
                if bar >= 0.5 {
                    let top = if side == 0 { middle - bar } else { middle };
                    let area = rect(x as f32 + i as f32 * step, top, (step - 1.0).max(1.0), bar);
                    self.canvas.round_rect(area, 0.0, s.color.alpha(0.8));
                }
            }
        }
        self.write(&series[1].label, x, y + h - LABEL_H, regular(15), series[1].color);
    }

    /// Text width in whole pixels.
    fn width(&mut self, text: &str, style: crate::text::Style) -> i32 {
        self.text.width(text, style).ceil() as i32
    }
}

/// 0 normal, 1 a core is saturated, 2 half of them are, or one has been for an hour.
fn severity(cpu: &Cpu) -> u8 {
    let saturated = cpu.per_core.iter().filter(|&&p| p >= Cpu::SATURATED).count();
    if saturated == 0 {
        0
    } else if saturated >= cpu.per_core.len() / 2 || cpu.saturated.iter().flatten().any(|&s| s >= CHRONIC) {
        2
    } else {
        1
    }
}

/// 8d, 3h, 45m, 30s.
fn duration(seconds: f64) -> String {
    match seconds {
        s if s >= 86400.0 => format!("{:.0}d", s / 86400.0),
        s if s >= 3600.0 => format!("{:.0}h", s / 3600.0),
        s if s >= 60.0 => format!("{:.0}m", s / 60.0),
        s => format!("{s:.0}s"),
    }
}

fn rate(bytes_per_second: f64) -> String {
    match bytes_per_second {
        b if b >= 1e9 => format!("{:.1} GB/s", b / 1e9),
        b if b >= 1e6 => format!("{:.1} MB/s", b / 1e6),
        b if b >= 1e3 => format!("{:.1} KB/s", b / 1e3),
        b => format!("{b:.0} B/s"),
    }
}

fn compact_rate(bytes_per_second: f64) -> String {
    match bytes_per_second {
        b if b >= 1e9 => format!("{:.1}G", b / 1e9),
        b if b >= 1e6 => format!("{:.1}M", b / 1e6),
        b if b >= 1e3 => format!("{:.0}K", b / 1e3),
        _ => "0".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn severity_follows_saturated_cores_not_the_mean() {
        let cpu = |loads: &[f64], seconds| Cpu {
            per_core: loads.to_vec(),
            saturated: vec![seconds; loads.len()],
            ..Cpu::default()
        };
        assert_eq!(severity(&cpu(&[70.0; 10], None)), 0);
        assert_eq!(severity(&cpu(&[90.0, 0.0, 0.0, 0.0], Some(5.0))), 1);
        assert_eq!(severity(&cpu(&[90.0, 0.0, 0.0, 0.0], Some(3600.0))), 2);
        assert_eq!(severity(&cpu(&[90.0, 90.0, 0.0, 0.0], Some(5.0))), 2);
    }

    #[test]
    fn units() {
        assert_eq!([5.0, 45.0 * 60.0, 3.0 * 3600.0, 8.0 * 86400.0].map(duration), ["5s", "45m", "3h", "8d"]);
        assert_eq!([0.0, 350e3, 2.5e6, 1.2e9].map(rate), ["0 B/s", "350.0 KB/s", "2.5 MB/s", "1.2 GB/s"]);
        assert_eq!([900.0, 512e3, 20.1e6].map(compact_rate), ["0", "512K", "20.1M"]);
    }
}
