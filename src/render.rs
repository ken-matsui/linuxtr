//! The dashboard: CPU | AI agents (triple width) | memory.
//!
//! A direct port of `MonitorRenderer.swift`. Coordinates, sizes and the
//! truncation of fractions follow the original, so keep them as they are.

use crate::canvas::{Canvas, Rect, Sprite, arc_path, ellipse_path, polyline, rect, round_rect_path};
use crate::color::{Color, Palette, generic_to_srgb};
use crate::snapshot::{Agent, AgentKind, Cpu, Memory, Now, Snapshot, System};
use crate::text::{Style, Text, Weight::*, decode_png, font, regular};
use std::f64::consts::PI;
use std::path::Path;
use unicode_segmentation::UnicodeSegmentation;
use zeno::Cap;

pub const WIDTH: usize = 1920;
pub const HEIGHT: usize = 480;

const MARGIN: i32 = 14;
const GAP: i32 = 10;
const PANEL_W: i32 = (WIDTH as i32 - 2 * MARGIN - 4 * GAP) / 5;
const PANEL_H: i32 = HEIGHT as i32 - 2 * MARGIN;
const PANEL_Y: i32 = MARGIN;

const fn panel_x(index: i32) -> i32 {
    MARGIN + index * (PANEL_W + GAP)
}

const PIKACHU: Rect = rect((panel_x(0) + 100) as f32 - 66.0, (PANEL_Y + 210) as f32, 132.0, 132.0);
/// Top of the clock's divider line, on which the cat's keyboard stands.
const DESK_Y: f32 = (PANEL_Y + PANEL_H - 116) as f32;
const KEYBOARD_H: f32 = 15.0;
const CAT_X: f32 = (panel_x(4) + 96) as f32;
const CAT_W: f32 = 148.0;

/// A piece of an agent message, already wrapped and placed.
enum Piece {
    Text(String, i32, i32, Style, Color),
    Rule(i32, i32, i32),
}

/// Message layout is costly and changes rarely, so each column keeps its last one.
#[derive(Default)]
struct MessageCache {
    key: (String, i32),
    pieces: Vec<Piece>,
}

pub struct Renderer {
    pub canvas: Canvas,
    c: Palette,
    text: Text,
    /// Gradient and empty panels, which never change.
    background: Vec<u8>,
    /// Facing left and right.
    pikachu: Option<[Sprite; 2]>,
    cat: Option<Sprite>,
    columns: [AgentKind; 2],
    messages: [MessageCache; 2],
}

impl Renderer {
    pub fn new(assets: &Path, columns: [AgentKind; 2]) -> std::io::Result<Self> {
        let sprite = |name: &str| std::fs::read(assets.join(name)).ok().and_then(|b| decode_png(&b).ok());
        let mut r = Self {
            canvas: Canvas::new(WIDTH, HEIGHT),
            c: Palette::new(),
            text: Text::new(assets)?,
            background: Vec::new(),
            pikachu: sprite("pikachu.png").map(|img| [false, true].map(|flip| Sprite::new(&img, PIKACHU, flip))),
            cat: sprite("bongocat.png").map(|img| {
                let h = CAT_W * img.height as f32 / img.width as f32;
                Sprite::new(&img, rect(CAT_X - CAT_W / 2.0, DESK_Y - KEYBOARD_H - 4.0 - h, CAT_W, h), false)
            }),
            columns,
            messages: Default::default(),
        };
        r.canvas.gradient(generic_to_srgb([10.0, 12.0, 20.0]), generic_to_srgb([16.0, 18.0, 28.0]));
        r.panel(panel_x(0), PANEL_W, r.c.blue);
        r.panel(panel_x(1), PANEL_W * 3 + GAP * 2, r.c.purple);
        r.panel(panel_x(4), PANEL_W, r.c.green);
        r.background = r.canvas.data.clone();
        Ok(r)
    }

    /// Whether something moves, so that the caller raises the frame rate.
    pub fn animating(&self, s: &Snapshot) -> bool {
        s.cpu.total > 55.0 || self.columns.iter().any(|&k| s.agent(k).busy())
    }

    pub fn render(&mut self, s: &Snapshot, now: &Now) {
        self.canvas.data.copy_from_slice(&self.background);
        let busy = self.columns.iter().any(|&k| s.agent(k).busy());
        self.cpu(&s.cpu, &s.system, busy, now);
        self.agents(s, now);
        self.memory(&s.memory, &s.system, busy, now);
    }

    // MARK: Primitives

    fn panel(&mut self, x: i32, w: i32, accent: Color) {
        let (xf, yf, wf) = (x as f32, PANEL_Y as f32, w as f32);
        self.canvas.round_rect(rect(xf, yf, wf, PANEL_H as f32), 16.0, self.c.panel_bg);
        self.canvas.round_rect(rect(xf + 2.0, yf, wf - 4.0, 3.0), 2.0, accent);
        // Glow below the accent bar
        for i in 0..6 {
            let y = yf + 4.0 + i as f32;
            let alpha = 0.12 * (1.0 - i as f32 / 6.0);
            self.canvas.line((xf + 2.0, y), (xf + wf - 2.0, y), 1.0, accent.alpha(alpha));
        }
    }

    fn write(&mut self, text: &str, x: i32, y: i32, style: Style, color: Color) {
        self.text.draw(&mut self.canvas, text, x, y, style, color);
    }

    fn write_right(&mut self, text: &str, right: i32, y: i32, style: Style, color: Color) -> f32 {
        self.text.draw_right(&mut self.canvas, text, right, y, style, color)
    }

    fn write_centered(&mut self, text: &str, cx: i32, y: i32, style: Style, color: Color) {
        self.text.draw_centered(&mut self.canvas, text, cx, y, style, color);
    }

    fn rule(&mut self, x0: i32, x1: i32, y: i32) {
        self.canvas.line((x0 as f32, y as f32), (x1 as f32, y as f32), 1.0, self.c.border);
    }

    fn gauge(&mut self, cx: i32, cy: i32, percent: f64, (color, dark): (Color, Color)) {
        const RADIUS: f32 = 70.0;
        const THICKNESS: f32 = 13.0;
        let (cx, cy) = (cx as f32, cy as f32);
        let (start, sweep) = (135f32.to_radians(), 270f32.to_radians());
        self.canvas.stroke(&arc_path(cx, cy, RADIUS, start, start + sweep), THICKNESS, Cap::Round, dark);
        if percent > 0.0 {
            let end = start + sweep * (percent.min(100.0) / 100.0) as f32;
            self.canvas.stroke(&arc_path(cx, cy, RADIUS, start, end), THICKNESS, Cap::Round, color);
            // The original draws this dot over the round cap, which hardens its edge
            let r = THICKNESS / 2.0;
            let (ex, ey) = (cx + RADIUS * end.cos(), cy + RADIUS * end.sin());
            self.canvas.ellipse(rect(ex - r, ey - r, 2.0 * r, 2.0 * r), color);
        }
    }

    fn bar(&mut self, x: i32, y: i32, w: i32, h: i32, percent: f64, color: Color) {
        let radius = h as f32 / 2.0;
        self.canvas.round_rect(rect(x as f32, y as f32, w as f32, h as f32), radius, self.c.bar_bg);
        if percent > 0.0 {
            let fill = h.max((w as f64 * percent.min(100.0) / 100.0) as i32);
            self.canvas.round_rect(rect(x as f32, y as f32, fill as f32, h as f32), radius, color);
        }
    }

    // MARK: CPU panel

    fn cpu(&mut self, cpu: &Cpu, sys: &System, busy: bool, now: &Now) {
        let (x, pw, py, ph) = (panel_x(0), PANEL_W, PANEL_Y, PANEL_H);
        self.write("CPU", x + 20, py + 14, font(24, Bold), self.c.blue);

        let (gcx, gcy) = (x + 100, py + 138);
        self.gauge(gcx, gcy, cpu.total, self.c.percent(cpu.total));
        self.write_centered(&format!("{:.0}", cpu.total), gcx, gcy - 28, font(50, Bold), self.c.text_w);
        self.write_centered("%", gcx, gcy + 24, regular(20), self.c.text_s);

        // Per-core bars: efficiency cores first, then performance cores
        let (bar_x, bar_w) = (x + 194, pw - 218);
        let cores = cpu.per_core.len();
        let bottom = py + ph - 96;
        let size = if cores > 16 {
            12
        } else if cores > 10 {
            14
        } else {
            16
        };
        let bar_h = if cores > 16 { 8 } else { 10 };
        let spacing = 36.min((bottom - py - 18) / (cores as i32).max(1));
        let start = py + 18 + spacing / 2;
        let efficiency = cores - cpu.performance_cores;
        for row in 0..cores {
            let y = start + row as i32 * spacing;
            if y + size as i32 > bottom {
                break;
            }
            let (pct, label, label_color, bar_color);
            if row < efficiency {
                pct = cpu.per_core[cpu.performance_cores + row];
                label = format!("E{}", row + 1);
                (label_color, bar_color) = (self.c.cyan, self.c.cyan);
            } else {
                pct = cpu.per_core[row - efficiency];
                label = format!("P{}", row - efficiency + 1);
                (label_color, bar_color) = (self.c.text_d, self.c.percent(pct).0);
            }
            self.write(&label, bar_x, y, regular(size), label_color);
            self.bar(bar_x + 28, y + 4, bar_w - 78, bar_h, pct, bar_color);
            self.write(&format!("{pct:.0}%"), bar_x + bar_w - 46, y, regular(size), self.c.text_s);
        }

        self.pikachu(cpu.total, busy, now.epoch);

        let right = x + pw - 18;
        let temp_y = py + ph - 78;
        if let Some(t) = sys.cpu_temperature {
            let color = if t > 65.0 {
                self.c.red
            } else if t > 50.0 {
                self.c.orange
            } else {
                self.c.green
            };
            self.write("Temp", x + 18, temp_y + 8, font(26, Medium), self.c.text_l);
            self.write_right(&format!("{t:.0}°C"), right, temp_y, font(42, Bold), color);
        }
        let load_y = py + ph - 34;
        let [l1, l5, l15] = cpu.load;
        self.write("Load", x + 18, load_y, font(22, Medium), self.c.text_l);
        self.write_right(&format!("{l1:.1} / {l5:.1} / {l15:.1}"), right, load_y, font(26, Medium), self.c.text_s);
    }

    /// Hops and turns while an agent works; crackles harder as the CPU load rises.
    fn pikachu(&mut self, load: f64, busy: bool, t: f64) {
        let Some(sprites) = &self.pikachu else { return };
        let mut r = PIKACHU;
        let mut flip = false;
        if busy {
            r.y -= ((t * PI * 2.0).sin() * 9.0).abs() as f32;
            flip = (t * 2.0) as i64 % 4 >= 2;
        }

        let level = (load / 100.0).clamp(0.0, 1.0);
        let bolts = 2 + (level * 6.0) as i64;
        for i in 0..bolts {
            if ((t * 14.0) as i64 + i * 5) % 3 == 0 {
                continue; // Each bolt blinks on its own phase
            }
            let angle = i as f64 / bolts as f64 * 2.0 * PI + t * 0.7;
            let (dx, dy) = (angle.cos() as f32, angle.sin() as f32);
            let ax = r.x + r.w / 2.0 + dx * r.w * 0.44;
            let ay = r.y + r.h / 2.0 + dy * r.h * 0.42;
            let len = (9.0 + level * 15.0) as f32;
            let jag = (4.0 + level * 3.0) as f32;
            let at = |along: f32, side: f32| {
                (ax + dx * len * along - dy * jag * side, ay + dy * len * along + dx * jag * side)
            };
            let bolt = polyline(&[at(0.0, 0.0), at(0.4, 1.0), at(0.7, -1.0), at(1.0, 0.0)]);
            self.canvas.stroke(&bolt, (1.6 + level * 1.2) as f32, Cap::Round, self.c.lightning);
        }
        // CoreGraphics aligns an image of integral size to whole pixels
        self.canvas.sprite(&sprites[flip as usize], 0, (r.y - PIKACHU.y).round() as i32);
    }

    // MARK: Memory panel

    fn memory(&mut self, mem: &Memory, sys: &System, busy: bool, now: &Now) {
        let (x, pw, py, ph) = (panel_x(4), PANEL_W, PANEL_Y, PANEL_H);
        let gb = |bytes: u64| bytes as f64 / (1u64 << 30) as f64;
        self.write("MEMORY", x + 20, py + 14, font(24, Bold), self.c.green);
        self.write(&format!("{:.0} GB", gb(mem.installed)), x + pw - 75, py + 16, regular(18), self.c.text_d);

        // Length is the used share, color is the memory pressure
        let pct = (mem.total - mem.available) as f64 / mem.total as f64 * 100.0;
        let (gcx, gcy) = (x + 100, py + 138);
        self.gauge(gcx, gcy, pct, self.c.pressure(mem.pressure));
        self.write_centered(&format!("{pct:.0}"), gcx, gcy - 28, font(50, Bold), self.c.text_w);
        self.write_centered("%", gcx, gcy + 24, regular(20), self.c.text_s);

        let (rx, rw) = (x + 194, pw - 218);
        let mut ry = py + 48;
        self.write("Breakdown", rx, ry, regular(18), self.c.text_l);
        ry += 28;
        for (label, bytes, color) in [
            ("Active", mem.active, self.c.green),
            ("Wired", mem.wired, self.c.orange),
            ("Compressed", mem.compressed, self.c.purple),
            ("Available", mem.available, self.c.cyan),
        ] {
            self.write(label, rx, ry, regular(17), self.c.text_l);
            self.write_right(&format!("{:.1}G", gb(bytes)), rx + rw, ry, regular(17), self.c.text_s);
            self.bar(rx, ry + 24, rw, 10, bytes as f64 / mem.total as f64 * 100.0, color);
            ry += 48;
        }

        let divider = py + ph - 116;
        self.rule(x + 16, x + pw - 16, divider);
        self.bongo_cat(busy, (now.epoch * 5.0) as i64 % 2 == 0);

        let ix = x + 190;
        self.write(&now.local.strftime("%Y-%m-%d").to_string(), ix, py + ph - 196, font(22, Semibold), self.c.text_w);
        self.write(&now.local.strftime("%A").to_string(), ix, py + ph - 170, regular(16), self.c.text_s);
        let (h, m) = (sys.uptime_seconds / 3600, sys.uptime_seconds % 3600 / 60);
        let uptime = if h >= 24 { format!("{}d {}h", h / 24, h % 24) } else { format!("{h}h {m}m") };
        for (label, value, y) in
            [("Uptime", uptime, py + ph - 142), ("Procs", sys.processes.to_string(), py + ph - 120)]
        {
            self.write(label, ix, y, regular(15), self.c.text_l);
            self.write_right(&value, x + pw - 16, y, font(15, Medium), self.c.text_s);
        }

        let clock = now.local.strftime("%H:%M:%S").to_string();
        self.write_centered(&clock, x + pw / 2, divider + 30, font(66, Medium), self.c.text_w);
    }

    /// Taps the keyboard while `tapping`, otherwise dozes.
    fn bongo_cat(&mut self, tapping: bool, phase: bool) {
        let (dark, key) = (self.c.outline, self.c.keyboard);
        const KB_W: f32 = 152.0;
        let (kx, ky) = (CAT_X - KB_W / 2.0, DESK_Y - KEYBOARD_H);
        let keyboard = round_rect_path(rect(kx, ky, KB_W, KEYBOARD_H), 4.0);
        self.canvas.fill(&keyboard, key);
        self.canvas.stroke(&keyboard, 1.5, Cap::Butt, dark);
        let mut x = kx + 13.0;
        while x < kx + KB_W - 6.0 {
            self.canvas.line((x, ky + 2.0), (x, ky + KEYBOARD_H - 2.0), 1.0, dark);
            x += 13.0;
        }

        if let Some(cat) = &self.cat {
            self.canvas.sprite(cat, 0, 0);
        }

        let (down, up) = (ky + 2.0, ky - 14.0);
        let (left, right) = match (tapping, phase) {
            (false, _) => (down, down),
            (true, true) => (up, down),
            (true, false) => (down, up),
        };
        for (px, py) in [(CAT_X - 34.0, left), (CAT_X + 34.0, right)] {
            let paw = ellipse_path(rect(px - 13.0, py - 10.0, 26.0, 20.0));
            self.canvas.fill(&paw, self.c.paw);
            self.canvas.stroke(&paw, 2.0, Cap::Butt, dark);
        }

        if !tapping {
            let (x, y) = (CAT_X as i32, ky as i32);
            self.write("z", x + 60, y - 74, font(16, Bold), self.c.text_l);
            self.write("z", x + 72, y - 88, font(12, Bold), self.c.text_d);
        }
    }

    // MARK: AI agents panel

    fn agents(&mut self, s: &Snapshot, now: &Now) {
        let (x, py, ph) = (panel_x(1), PANEL_Y, PANEL_H);
        let pw = PANEL_W * 3 + GAP * 2;
        self.write("AI AGENTS", x + 20, py + 14, font(24, Bold), self.c.purple);
        let mid = x + pw / 2;
        self.canvas.line((mid as f32, (py + 52) as f32), (mid as f32, (py + ph - 14) as f32), 1.0, self.c.border);
        let w = pw / 2 - 40;
        for (i, x) in [x + 22, mid + 18].into_iter().enumerate() {
            let kind = self.columns[i];
            self.agent_column(i, x, w, kind, s.agent(kind), now);
        }
    }

    fn agent_column(&mut self, index: usize, x: i32, w: i32, kind: AgentKind, a: &Agent, now: &Now) {
        let (py, ph, right) = (PANEL_Y, PANEL_H, x + w);
        let (name, accent, base) = match kind {
            AgentKind::Claude => ("CLAUDE", self.c.claude, 0.09),
            AgentKind::Codex => ("CODEX", self.c.cyan, 0.08),
        };

        // Background: blinks for attention, breathes over 5 s while working
        let area = round_rect_path(rect((x - 12) as f32, (py + 42) as f32, (w + 24) as f32, (ph - 56) as f32), 12.0);
        let blink = (now.epoch * 2.0) as i64 % 2 == 0;
        let phase = now.epoch % 5.0 / 5.0;
        let breath = (if phase < 0.5 { phase * 2.0 } else { (1.0 - phase) * 2.0 }) as f32;
        let (fill, border) = if a.attention {
            (if blink { 0.36 } else { 0.10 }, Some((if blink { 0.9 } else { 0.25 }, 2.0)))
        } else if a.working {
            (base + 0.13 * breath, Some((0.12 + 0.28 * breath, 1.5)))
        } else {
            (base, None)
        };
        self.canvas.fill(&area, accent.alpha(fill));
        if let Some((alpha, width)) = border {
            self.canvas.stroke(&area, width, Cap::Butt, accent.alpha(alpha));
        }

        // Header: name, model, reason for waiting, and last activity on the right
        self.write(name, x, py + 50, font(24, Bold), accent);
        let active = a.seconds_since_active.is_some_and(|s| s < 90);
        let ago = match a.seconds_since_active {
            _ if !a.available => "not found".into(),
            None => "no session".into(),
            Some(_) if active => "now".into(),
            Some(s) if s < 3600 => format!("{}m ago", s / 60),
            Some(s) if s < 86400 => format!("{}h ago", s / 3600),
            Some(s) => format!("{}d ago", s / 86400),
        };
        let ago_color = if active { self.c.green } else { self.c.text_d };
        let ago_w = self.write_right(&ago, right, py + 56, font(17, Medium), ago_color);
        self.canvas.ellipse(rect(right as f32 - ago_w - 18.0, (py + 61) as f32, 10.0, 10.0), ago_color);

        let mut cursor = x as f32 + self.text.width(name, font(24, Bold)) + 14.0;
        let limit = right as f32 - ago_w - 24.0;
        if let Some(model) = &a.model {
            let label = short_model(model);
            let lw = self.text.width(&label, font(16, Medium));
            if cursor + lw < limit {
                self.write(&label, cursor as i32, py + 56, font(16, Medium), self.c.text_l);
                cursor += lw + 12.0;
            }
        }
        if let Some(reason) = &a.waiting_for {
            let label = waiting_label(reason);
            let lw = self.text.width(label, font(16, Bold));
            let (pad_x, pad_y) = (9.0, 4.0);
            let by = (py + 53) as f32;
            if cursor + lw + pad_x * 2.0 < limit {
                let pill = rect(cursor, by, lw + pad_x * 2.0, 16.0 + pad_y * 2.0);
                self.canvas.round_rect(pill, 5.0, self.c.orange);
                self.write(label, (cursor + pad_x) as i32, (by + pad_y - 1.0) as i32, font(16, Bold), self.c.bg_top);
            }
        }

        // Current session: project with step badge, plan progress, last message
        let mut y = py + 90;
        if let Some(project) = &a.project {
            let mut max_w = w as f32;
            if let Some(step) = &a.step {
                let badge = format!("步骤 {}/{}", step.current, step.total);
                let bw = self.write_right(&badge, right, y + 4, font(18, Semibold), accent);
                max_w -= bw + 16.0;
            }
            let project = truncate(&mut self.text, project, font(26, Semibold), max_w);
            self.write(&project, x, y, font(26, Semibold), self.c.text_w);
            y += 38;
        }
        if let Some(step) = &a.step {
            self.step_bar(x, y, w, step.current as i32, step.total as i32, accent);
            y += 20;
        }
        let message = a.message.as_deref().unwrap_or(if a.available { "空闲" } else { "—" });
        self.message(index, message, x, y, w, py + ph - 140, accent);

        // Token usage of the day
        let ty = py + ph - 126;
        self.rule(x, right, ty - 12);
        self.write("今日 Token", x, ty, regular(19), self.c.text_l);
        let total = tokens(a.input_tokens + a.output_tokens);
        self.write(&total, x, ty + 24, font(46, Bold), self.c.text_w);
        for (label, n, y) in [("In", a.input_tokens, ty + 6), ("Out", a.output_tokens, ty + 36)] {
            let value = tokens(n);
            let vw = self.write_right(&value, right, y, font(20, Medium), self.c.text_s);
            let lw = self.text.width(label, font(20, Medium));
            self.write(label, (right as f32 - vw - lw - 10.0) as i32, y, font(20, Medium), self.c.text_l);
        }

        if let Some(quota) = &a.quota {
            let qy = ty + 78;
            let remaining = (100.0 - quota.used_percent).max(0.0);
            let color = if remaining > 50.0 {
                self.c.green
            } else if remaining > 20.0 {
                self.c.orange
            } else {
                self.c.red
            };
            self.write(&format!("剩余额度 {remaining:.0}%"), x, qy, font(21, Medium), color);
            if let Some(resets) = quota.resets_at {
                let secs = (resets - now.epoch).max(0.0) as i64;
                let label = if secs >= 86400 {
                    format!("{}天后重置", secs / 86400)
                } else if secs >= 3600 {
                    format!("{}小时后重置", secs / 3600)
                } else {
                    format!("{}分钟后重置", (secs / 60).max(1))
                };
                self.write_right(&label, right, qy + 3, regular(17), self.c.text_d);
            }
            self.bar(x, qy + 28, w, 8, remaining, color);
        }
    }

    fn step_bar(&mut self, x: i32, y: i32, w: i32, current: i32, total: i32, accent: Color) {
        const SPACE: i32 = 4;
        let seg = (w - SPACE * (total - 1)) / total.max(1);
        if seg <= 0 {
            return;
        }
        for i in 0..total {
            let color = match i {
                _ if i < current - 1 => accent.alpha(0.5),
                _ if i == current - 1 => accent,
                _ => self.c.bar_bg,
            };
            let r = rect((x + i * (seg + SPACE)) as f32, y as f32, seg as f32, 7.0);
            self.canvas.round_rect(r, 3.0, color);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn message(&mut self, index: usize, message: &str, x: i32, y: i32, w: i32, bottom: i32, accent: Color) {
        let cache = &self.messages[index];
        if cache.key.0 != message || cache.key.1 != y {
            let pieces = self.lay_out(message, x, y, w, bottom, accent);
            self.messages[index] = MessageCache { key: (message.to_owned(), y), pieces };
        }
        let pieces = std::mem::take(&mut self.messages[index].pieces);
        for piece in &pieces {
            match piece {
                Piece::Text(text, x, y, style, color) => self.write(text, *x, *y, *style, *color),
                Piece::Rule(x0, x1, y) => self.rule(*x0, *x1, *y),
            }
        }
        self.messages[index].pieces = pieces;
    }

    /// Markdown tables become aligned grids; everything else wraps.
    fn lay_out(&mut self, text: &str, x: i32, y: i32, w: i32, bottom: i32, accent: Color) -> Vec<Piece> {
        const LINE_H: i32 = 26;
        let raw: Vec<&str> = text.split('\n').map(str::trim).collect();
        // Lines that the blocks from each index onward need at least, so that a
        // long paragraph leaves room for a table below it
        let mut reserve = vec![0; raw.len() + 1];
        for j in (0..raw.len()).rev() {
            let cost = if raw[j].is_empty() {
                0
            } else if is_table_line(raw[j]) {
                1
            } else {
                2
            };
            reserve[j] = reserve[j + 1] + cost;
        }

        let mut out = Vec::new();
        let (mut i, mut cy) = (0, y);
        while i < raw.len() && cy + 20 <= bottom {
            if raw[i].is_empty() {
                i += 1;
            } else if is_table_line(raw[i]) {
                let start = i;
                while i < raw.len() && is_table_line(raw[i]) {
                    i += 1;
                }
                cy = self.lay_out_table(&raw[start..i], x, cy, w, bottom, accent, &mut out);
            } else {
                let remaining = (bottom - cy) / LINE_H;
                if remaining <= 0 {
                    break;
                }
                let cap = (remaining - reserve[i + 1]).max(2).min(remaining);
                for line in wrap(&mut self.text, &strip_markdown(raw[i]), regular(19), w as f32, cap as usize) {
                    if cy + LINE_H > bottom {
                        break;
                    }
                    out.push(Piece::Text(line, x, cy, regular(19), self.c.text_s));
                    cy += LINE_H;
                }
                i += 1;
            }
        }
        out
    }

    #[allow(clippy::too_many_arguments)]
    fn lay_out_table(
        &mut self,
        lines: &[&str],
        x: i32,
        y: i32,
        w: i32,
        bottom: i32,
        accent: Color,
        out: &mut Vec<Piece>,
    ) -> i32 {
        let mut rows: Vec<Vec<String>> = Vec::new();
        for line in lines {
            let mut cells: Vec<String> = line.split('|').map(|c| strip_markdown(c.trim())).collect();
            if cells.first().is_some_and(String::is_empty) {
                cells.remove(0);
            }
            if cells.last().is_some_and(String::is_empty) {
                cells.pop();
            }
            if !cells.iter().all(|c| is_separator(c)) {
                rows.push(cells);
            }
        }
        const ROW_H: i32 = 24;
        const COL_GAP: i32 = 8;
        let cols = rows.iter().map(Vec::len).max().unwrap_or(0) as i32;
        if cols == 0 {
            return y;
        }
        let col_w = (w - COL_GAP * (cols - 1)) / cols;
        if col_w <= 20 {
            return y;
        }
        let mut cy = y + 2;
        for (r, row) in rows.iter().enumerate() {
            if cy + ROW_H > bottom {
                break;
            }
            let (style, color) = if r == 0 { (font(16, Semibold), accent) } else { (regular(16), self.c.text_s) };
            for (c, cell) in row.iter().enumerate().filter(|(_, cell)| !cell.is_empty()) {
                let cell = truncate(&mut self.text, cell, style, col_w as f32);
                out.push(Piece::Text(cell, x + c as i32 * (col_w + COL_GAP), cy, style, color));
            }
            cy += ROW_H;
            if r == 0 {
                out.push(Piece::Rule(x, x + w, cy - 4));
            }
        }
        cy + 4
    }
}

// MARK: Text helpers

/// `claude-haiku-4-5-20251001` becomes `Haiku 4.5`, `x/gpt-5.6` becomes `GPT-5.6`.
fn short_model(id: &str) -> String {
    let bare = id.rsplit('/').next().unwrap_or(id);
    if let Some(rest) = bare.strip_prefix("claude-") {
        let mut parts: Vec<&str> = rest.split('-').collect();
        if parts.last().is_some_and(|p| p.len() == 8 && p.bytes().all(|b| b.is_ascii_digit())) {
            parts.pop();
        }
        let Some((family, version)) = parts.split_first() else { return bare.into() };
        let mut name: String = family[..1.min(family.len())].to_uppercase();
        name.push_str(family.get(1..).unwrap_or(""));
        if !version.is_empty() {
            name = format!("{name} {}", version.join("."));
        }
        return name;
    }
    match bare.strip_prefix("gpt-") {
        Some(rest) => format!("GPT-{rest}"),
        None => bare.into(),
    }
}

fn waiting_label(reason: &str) -> &str {
    match reason {
        "permission prompt" => "待授权",
        "input needed" => "待输入",
        "dialog open" => "待确认",
        "sandbox request" => "沙箱授权",
        "worker request" => "子进程请求",
        other => other,
    }
}

/// Chinese units, as in the original: `33.99万`, `1.02亿`.
fn tokens(n: u64) -> String {
    let v = n as f64;
    if v >= 1e8 {
        let y = v / 1e8;
        return if y < 100.0 { format!("{y:.2}亿") } else { format!("{y:.1}亿") };
    }
    if v >= 1e4 {
        let w = v / 1e4;
        return match w {
            w if w < 100.0 => format!("{w:.2}万"),
            w if w < 1000.0 => format!("{w:.1}万"),
            _ => format!("{w:.0}万"),
        };
    }
    n.to_string()
}

fn is_table_line(s: &str) -> bool {
    s.starts_with('|') && s.matches('|').count() >= 2
}

fn is_separator(s: &str) -> bool {
    s.contains('-') && s.chars().all(|c| c == '-' || c == ':')
}

fn strip_markdown(s: &str) -> String {
    let t = s.replace('`', "").replace("**", "");
    if t.starts_with('#') { t.trim_start_matches(['#', ' ']).to_owned() } else { t }
}

fn truncate(text: &mut Text, s: &str, style: Style, max_w: f32) -> String {
    if text.measure(s, style) <= max_w {
        return s.to_owned();
    }
    let ends: Vec<usize> = s.grapheme_indices(true).map(|(i, _)| i).collect();
    let cut = ends.into_iter().rev().map(|end| format!("{}…", &s[..end]));
    let mut fits = cut.filter(|t| text.measure(t, style) <= max_w);
    fits.next().unwrap_or_else(|| "…".into())
}

/// Greedy wrap by character, since the text may be Chinese. The last allowed
/// line takes the whole remainder, truncated.
fn wrap(text: &mut Text, s: &str, style: Style, max_w: f32, max_lines: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut start = 0;
    for (i, g) in s.grapheme_indices(true) {
        if text.measure(&s[start..i + g.len()], style) > max_w {
            if lines.len() + 1 == max_lines {
                lines.push(truncate(text, &s[start..], style, max_w));
                return lines;
            }
            lines.push(s[start..i].to_owned());
            start = i;
        }
    }
    if start < s.len() {
        lines.push(s[start..].to_owned());
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_names() {
        assert_eq!(short_model("claude-opus-5"), "Opus 5");
        assert_eq!(short_model("claude-haiku-4-5-20251001"), "Haiku 4.5");
        assert_eq!(short_model("bapi_codex/gpt-5.6-sol"), "GPT-5.6-sol");
        assert_eq!(short_model("o9"), "o9");
    }

    #[test]
    fn token_units() {
        assert_eq!(tokens(9_999), "9999");
        assert_eq!(tokens(339_900), "33.99万");
        assert_eq!(tokens(48_812_000), "4881万");
        assert_eq!(tokens(102_000_000), "1.02亿");
        assert_eq!(tokens(12_345_000_000), "123.5亿");
    }
}
