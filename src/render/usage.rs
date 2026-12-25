//! The Claude Code and Codex panels. MacTR has none; these follow its style.

use super::{Draw, PANEL_H, PANEL_W, PANEL_Y};
use crate::canvas::{arc_path, rect};
use crate::color::Color;
use crate::snapshot::{Account, Day, Limit};
use crate::text::{Weight::*, font, regular};
use crate::usage::DAYS;
use jiff::civil::Date;
use jiff::{Timestamp, ToSpan, ZonedDateTime};
use zeno::Cap;

/// Limits that are this old get a mark; they should be 15 minutes old at most.
const STALE: i64 = 3600;

/// A number with a name above and a note below.
struct Figure<'a> {
    name: &'a str,
    value: String,
    note: String,
}

impl Draw {
    pub fn claude(&mut self, x: i32, account: &Account, [working, waiting]: [usize; 2], now: &ZonedDateTime) {
        let sessions = match (working, waiting) {
            (0, 0) => "idle".into(),
            (w, 0) => format!("{w} working"),
            (0, w) => format!("{w} waiting"),
            (a, b) => format!("{a} working, {b} waiting"),
        };
        self.limits(x, "CLAUDE", self.c.claude, account, &[("Sessions", sessions)], now);

        let (today, yesterday) = (day(account, now.date()), day(account, now.date() - 1.day()));
        self.figures(
            x,
            [
                Figure {
                    name: "Cost today",
                    value: dollars(today.cost),
                    note: format!("saved {}", dollars(today.saved)),
                },
                Figure {
                    name: "Tokens",
                    value: count(today.tokens),
                    note: format!("{:.0}% cached", today.cached as f64 / today.tokens.max(1) as f64 * 100.0),
                },
                Figure {
                    name: "Working time",
                    value: duration(today.active_seconds),
                    note: format!("yest. {}", duration(yesterday.active_seconds)),
                },
            ],
        );
        let note = format!("yest. {}", dollars(yesterday.cost));
        self.days(x, ("Cost per day", &note), &history(account, now, |day| day.cost), self.c.claude, dollars);
    }

    pub fn codex(&mut self, x: i32, account: &Account, now: &ZonedDateTime) {
        let mut notes = Vec::new();
        if let Some(credits) = &account.credits {
            notes.push(("Credits", credits.clone()));
        }
        if let Some(resets) = account.saved_resets {
            notes.push(("Saved limit resets", resets.to_string()));
        }
        self.limits(x, "CODEX", self.c.purple, account, &notes, now);

        let tokens = |days_ago: i64| day(account, now.date() - days_ago.days()).tokens;
        let week = |start| (start..start + 7).map(tokens).sum::<u64>();
        let date = |days_ago: i64| (now.date() - days_ago.days()).strftime("%a %-d %b").to_string();
        self.figures(
            x,
            [
                Figure { name: "Tokens today", value: count(tokens(0)), note: date(0) },
                Figure { name: "Yesterday", value: count(tokens(1)), note: date(1) },
                Figure { name: "Last 7 days", value: count(week(0)), note: format!("before {}", count(week(7))) },
            ],
        );
        let tokens = history(account, now, |day| day.tokens as f64);
        self.days(x, ("Tokens per day", ""), &tokens, self.c.purple, |v| count(v as u64));
    }

    /// The first limit in full, and two rows for other limits or notes.
    fn limits(
        &mut self,
        x: i32,
        title: &str,
        accent: Color,
        account: &Account,
        notes: &[(&str, String)],
        now: &ZonedDateTime,
    ) {
        let (py, right) = (PANEL_Y, x + PANEL_W - 20);
        self.write(title, x + 20, py + 14, font(24, Bold), accent);
        let seconds = now.timestamp().as_second();
        let age = seconds - account.read_at;
        if account.read_at > 0 && age > STALE {
            self.write_right(&format!("{} old", duration(age)), right, py + 16, regular(18), self.c.orange);
        } else if let Some(plan) = &account.plan {
            self.write_right(plan, right, py + 16, regular(18), self.c.text_d);
        }

        let Some((main, others)) = account.limits.split_first() else {
            self.gauge((x + 100, py + 138), 70.0, 13.0, 0.0, (self.c.bar_bg, self.c.bar_bg));
            self.write("No limits yet", x + 194, py + 126, regular(18), self.c.text_l);
            return;
        };
        self.main_gauge(x, remaining(main), "% left", self.c.percent(main.used_percent));
        let pace = Pace::new(main, seconds);
        if let Some(Pace { elapsed, .. }) = pace {
            // Where the gauge would end if the limit was used evenly
            let at = (135.0 + 270.0 * (1.0 - elapsed) as f32).to_radians();
            let mark = arc_path((x + 100) as f32, (py + 138) as f32, 70.0, at - 0.02, at + 0.02);
            self.canvas.stroke(&mark, 21.0, Cap::Butt, self.c.text_w);
        }

        let rx = x + 194;
        self.write(&format!("{} limit", main.name), rx, py + 48, regular(18), self.c.text_l);
        if let Some(resets_at) = main.resets_at {
            self.write(&until(resets_at - seconds), rx, py + 70, font(32, Semibold), self.c.text_w);
            self.write("until reset", rx, py + 110, regular(17), self.c.text_l);
        }
        let reset_day = main
            .resets_at
            .and_then(|t| Timestamp::from_second(t).ok())
            .map(|t| t.to_zoned_datetime(now.time_zone().clone()).strftime("%a %H:%M").to_string());
        let (state, color, forecast) = match pace {
            _ if main.used_percent >= 100.0 => {
                ("Limit reached", self.c.red, reset_day.map(|day| format!("Back {day}")).unwrap_or_default())
            }
            None => return self.rows(x, others, notes, seconds),
            Some(pace) => {
                let (state, color) = match main.used_percent - 100.0 * pace.elapsed {
                    d if d > 5.0 => ("Running hot", self.c.orange),
                    d if d < -5.0 => ("Room to spare", self.c.green),
                    _ => ("On track", self.c.green),
                };
                let forecast = match pace.runs_out_in {
                    Some(seconds) => format!("Runs out in {}", until(seconds)),
                    None => "Lasts until reset".into(),
                };
                (state, color, forecast)
            }
        };
        let style = font(16, Medium);
        let w = self.width(state, style) + 22;
        self.canvas.round_rect(rect(rx as f32, (py + 140) as f32, w as f32, 26.0), 13.0, color.alpha(0.16));
        self.write(state, rx + 11, py + 143, style, color);
        self.write(&forecast, rx, py + 174, regular(17), self.c.text_s);
        self.rows(x, others, notes, seconds);
    }

    fn rows(&mut self, x: i32, limits: &[Limit], notes: &[(&str, String)], seconds: i64) {
        let (left, w) = (x + 16, PANEL_W - 32);
        let mut y = PANEL_Y + 212;
        for limit in limits.iter().take(2) {
            self.write(&limit.name, left, y, regular(19), self.c.text_l);
            if let Some(resets_at) = limit.resets_at {
                let name = self.width(&limit.name, regular(19));
                let text = format!("resets in {}", until(resets_at - seconds));
                self.write(&text, left + name + 10, y + 3, regular(15), self.c.text_d);
            }
            self.write_right(&format!("{:.0}% left", remaining(limit)), left + w, y, regular(19), self.c.text_s);
            self.bar(left, y + 25, w, 8, remaining(limit), self.c.percent(limit.used_percent).0);
            y += 40;
        }
        for (name, value) in notes.iter().take(2_usize.saturating_sub(limits.len())) {
            self.write(name, left, y + 6, regular(19), self.c.text_l);
            self.write_right(value, left + w, y + 6, regular(19), self.c.text_s);
            y += 40;
        }
    }

    fn figures(&mut self, x: i32, figures: [Figure; 3]) {
        let (left, w, y) = (x + 16, PANEL_W - 32, PANEL_Y + 296);
        self.rule(left, left + w, y);
        for (i, figure) in figures.into_iter().enumerate() {
            let x = left + i as i32 * (w + 12) / 3;
            self.write(figure.name, x, y + 8, regular(15), self.c.text_l);
            self.write(&figure.value, x, y + 25, font(26, Semibold), self.c.text_w);
            self.write(&figure.note, x, y + 57, regular(15), self.c.text_d);
        }
    }

    /// One bar for each day, with today in the full color.
    fn days(
        &mut self,
        x: i32,
        (title, note): (&str, &str),
        values: &[f64],
        color: Color,
        text: impl Fn(f64) -> String,
    ) {
        let (left, w) = (x + 16, PANEL_W - 32);
        let (y, bottom) = (PANEL_Y + 376, PANEL_Y + PANEL_H - 8);
        self.write(title, left, y, font(17, Medium), self.c.text_l);
        let title_w = self.width(title, font(17, Medium));
        self.write(note, left + title_w + 10, y + 2, regular(15), self.c.text_d);
        let total = format!("{DAYS} days: {}", text(values.iter().sum()));
        self.write_right(&total, left + w, y, font(17, Medium), self.c.text_s);

        let (top, h) = (y + 25, (bottom - y - 25) as f32);
        let max = values.iter().copied().fold(0.0, f64::max);
        let step = w / DAYS as i32;
        let first = left + w - DAYS as i32 * step;
        self.canvas.line((left as f32, bottom as f32), ((left + w) as f32, bottom as f32), 1.0, self.c.border);
        for (i, v) in values.iter().enumerate().filter(|(_, v)| **v > 0.0) {
            let bar = (h * (v / max) as f32).max(2.0);
            let area = rect((first + i as i32 * step + 1) as f32, top as f32 + h - bar, (step - 2) as f32, bar);
            self.canvas.round_rect(area, 2.0, if i + 1 == DAYS { color } else { color.alpha(0.55) });
        }
    }
}

/// Percent, as in ClaudeBar. The programs report what is used.
fn remaining(limit: &Limit) -> f64 {
    (100.0 - limit.used_percent).max(0.0)
}

/// A value of each of the last days, today last.
fn history(account: &Account, now: &ZonedDateTime, value: impl Fn(&Day) -> f64) -> Vec<f64> {
    (0..DAYS as i64).rev().map(|days_ago| value(&day(account, now.date() - days_ago.days()))).collect()
}

fn day(account: &Account, date: Date) -> Day {
    account.days.get(&date).cloned().unwrap_or_default()
}

/// How the use of a limit compares with the time, as in ClaudeBar.
struct Pace {
    /// Share of the window that has passed.
    elapsed: f64,
    /// Seconds, if that is before the reset.
    runs_out_in: Option<i64>,
}

impl Pace {
    fn new(limit: &Limit, now: i64) -> Option<Self> {
        let (resets_at, window) = (limit.resets_at?, limit.window?);
        let (left, passed) = (resets_at - now, window - (resets_at - now));
        let elapsed = passed as f64 / window as f64;
        // Too early to tell, or already reset
        if !(0.03..1.0).contains(&elapsed) {
            return None;
        }
        let runs_out_in = ((100.0 / limit.used_percent - 1.0) * passed as f64) as i64;
        Some(Self { elapsed, runs_out_in: (runs_out_in < left).then_some(runs_out_in) })
    }
}

/// 4d 15h, 3h 24m, 12m.
fn until(seconds: i64) -> String {
    match seconds / 60 {
        ..1 => "a moment".into(),
        m @ ..60 => format!("{m}m"),
        m @ ..1440 => format!("{}h {}m", m / 60, m % 60),
        m => format!("{}d {}h", m / 1440, m / 60 % 24),
    }
}

fn duration(seconds: i64) -> String {
    if seconds < 60 { "0m".into() } else { until(seconds) }
}

/// $4.95, $950, $1,084, $21.4K.
fn dollars(v: f64) -> String {
    match v {
        ..100.0 => format!("${v:.2}"),
        ..999.5 => format!("${v:.0}"),
        ..9999.5 => format!("${},{:03}", v.round() as u32 / 1000, v.round() as u32 % 1000),
        _ => format!("${:.1}K", v / 1e3),
    }
}

/// 950, 12.3K, 6.8M, 2.1B.
fn count(n: u64) -> String {
    match n as f64 {
        v @ ..1e3 => format!("{v:.0}"),
        v @ ..999.95e3 => format!("{:.1}K", v / 1e3),
        v @ ..999.95e6 => format!("{:.1}M", v / 1e6),
        v => format!("{:.1}B", v / 1e9),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pace_of_a_limit() {
        let pace = |used_percent, passed| {
            let limit = Limit { name: String::new(), used_percent, resets_at: Some(1000), window: Some(1000) };
            Pace::new(&limit, passed).map(|p| p.runs_out_in)
        };
        assert_eq!(pace(50.0, 500), Some(None));
        assert_eq!(pace(0.0, 500), Some(None));
        assert_eq!(pace(80.0, 500), Some(Some(125)));
        assert_eq!(pace(1.0, 10), None);
        assert_eq!(pace(50.0, 1200), None);
    }

    #[test]
    fn units() {
        assert_eq!([30, 750, 12240, 399600].map(until), ["a moment", "12m", "3h 24m", "4d 15h"]);
        assert_eq!([4.951, 949.61, 1083.6, 21400.0].map(dollars), ["$4.95", "$950", "$1,084", "$21.4K"]);
        assert_eq!([950, 12_300, 6_800_000, 999_960_000].map(count), ["950", "12.3K", "6.8M", "1.0B"]);
    }
}
