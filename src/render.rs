//! Draws the dashboards into a 1920 by 480 frame.

mod agents;
mod monitor;

use crate::canvas::{Canvas, arc_path, rect};
use crate::color::{Color, Palette, generic_to_srgb};
use crate::config::Layout;
use crate::snapshot::{AgentKind, Now, Snapshot};
use crate::text::{Style, Text};
use agents::AgentBoard;
use std::path::Path;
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

pub struct Renderer {
    draw: Draw,
    /// Gradient and empty panels, which never change.
    background: Vec<u8>,
    /// Without it, the layout is `monitor`.
    agents: Option<AgentBoard>,
}

impl Renderer {
    pub fn new(assets: &Path, layout: Layout, agents: [AgentKind; 2]) -> std::io::Result<Self> {
        let mut draw = Draw { canvas: Canvas::new(WIDTH, HEIGHT), c: Palette::new(), text: Text::new(assets)? };
        draw.canvas.gradient(generic_to_srgb([10.0, 12.0, 20.0]), generic_to_srgb([16.0, 18.0, 28.0]));
        let agents = match layout {
            Layout::Monitor => {
                monitor::background(&mut draw);
                None
            }
            Layout::Agents => {
                AgentBoard::background(&mut draw);
                Some(AgentBoard::new(assets, agents))
            }
        };
        Ok(Self { background: draw.canvas.data.clone(), draw, agents })
    }

    /// Whether something moves, so that the caller raises the frame rate.
    pub fn animating(&self, s: &Snapshot) -> bool {
        self.agents.as_ref().is_some_and(|a| a.animating(s))
    }

    pub fn render(&mut self, s: &Snapshot, now: &Now) -> &Canvas {
        self.draw.canvas.data.copy_from_slice(&self.background);
        match &mut self.agents {
            None => monitor::render(&mut self.draw, s, now),
            Some(board) => board.render(&mut self.draw, s, now),
        }
        &self.draw.canvas
    }
}

/// The primitives of `DrawingPrimitives.swift`.
struct Draw {
    canvas: Canvas,
    c: Palette,
    text: Text,
}

impl Draw {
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

    /// Returns the width of the text.
    fn write_right(&mut self, text: &str, right: i32, y: i32, style: Style, color: Color) -> f32 {
        self.text.draw_right(&mut self.canvas, text, right, y, style, color)
    }

    fn write_centered(&mut self, text: &str, cx: i32, y: i32, style: Style, color: Color) {
        self.text.draw_centered(&mut self.canvas, text, cx, y, style, color);
    }

    fn rule(&mut self, x0: i32, x1: i32, y: i32) {
        self.canvas.line((x0 as f32, y as f32), (x1 as f32, y as f32), 1.0, self.c.border);
    }

    fn gauge(
        &mut self,
        (cx, cy): (i32, i32),
        radius: f32,
        thickness: f32,
        percent: f64,
        (color, dark): (Color, Color),
    ) {
        let (cx, cy) = (cx as f32, cy as f32);
        let (start, sweep) = (135f32.to_radians(), 270f32.to_radians());
        self.canvas.stroke(&arc_path(cx, cy, radius, start, start + sweep), thickness, Cap::Round, dark);
        if percent > 0.0 {
            let end = start + sweep * (percent.min(100.0) / 100.0) as f32;
            self.canvas.stroke(&arc_path(cx, cy, radius, start, end), thickness, Cap::Round, color);
            // The original draws this dot over the round cap, which hardens its edge
            let r = thickness / 2.0;
            let (ex, ey) = (cx + radius * end.cos(), cy + radius * end.sin());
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
}
