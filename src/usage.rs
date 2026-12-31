//! What Claude Code and Codex have used: limits, tokens and cost.
//!
//! `linuxtr usage` runs every 15 minutes in a process of its own, because the
//! dashboard may not use the network. It asks the official command line tools
//! for the limits. They sign in by themselves, so no credentials are read here.

use crate::config::{Config, Panel};
use crate::snapshot::{Account, Day, Limit, Usage};
use jiff::civil::Date;
use jiff::fmt::strtime::BrokenDownTime;
use jiff::{Timestamp, ToSpan, ZonedDateTime};
use serde::Deserialize;
use std::collections::{BTreeMap, HashSet};
use std::fs::File;
use std::io::{BufRead, BufReader, Error, Result, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// How many days the charts show.
pub const DAYS: usize = 30;

const HOUR: i64 = 3600;
const WEEK: i64 = 7 * 24 * HOUR;

/// A longer break ends a stretch of working time, as in ClaudeBar.
const BREAK: i64 = HOUR / 2;

fn state_file(home: &Path) -> PathBuf {
    home.join(".local/state/linuxtr/usage.json")
}

/// The last collected usage; empty before the first time.
pub fn load(home: &Path) -> Usage {
    std::fs::read(state_file(home)).ok().and_then(|json| serde_json::from_slice(&json).ok()).unwrap_or_default()
}

fn save(home: &Path, usage: &Usage) -> Result<()> {
    let path = state_file(home);
    std::fs::create_dir_all(path.parent().unwrap())?;
    let new = path.with_extension("new");
    std::fs::write(&new, serde_json::to_vec(usage)?)?;
    std::fs::rename(new, path)
}

/// Update the file for the panels that are shown. What fails keeps its last value.
pub fn collect(home: &Path, config: &Config) -> Result<()> {
    let now = ZonedDateTime::now();
    let mut usage = load(home);
    let report = |result: Result<()>, what: &str| {
        if let Err(e) = result {
            eprintln!("{what}: {e}");
        }
    };
    if config.panels.contains(&Panel::Claude) {
        let account = &mut usage.claude;
        add_days(&mut account.days, &home.join(".claude/projects"), &now);
        account.plan = claude_plan(home).or(account.plan.take());
        report(claude_limits(account, &now), "claude");
        save(home, &usage)?;
    }
    if config.panels.contains(&Panel::Codex) {
        report(codex(&mut usage.codex, &now), "codex");
        save(home, &usage)?;
    }
    Ok(())
}

// MARK: Claude

fn claude_plan(home: &Path) -> Option<String> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Settings {
        oauth_account: OauthAccount,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct OauthAccount {
        plan_display_name: Option<String>,
    }
    let settings: Settings = serde_json::from_slice(&std::fs::read(home.join(".claude.json")).ok()?).ok()?;
    settings.oauth_account.plan_display_name
}

fn claude_limits(account: &mut Account, now: &ZonedDateTime) -> Result<()> {
    // Without settings there are no hooks, plugins and servers to start
    let output = Command::new("claude")
        .args(["-p", "/usage", "--setting-sources", "", "--strict-mcp-config", "--no-session-persistence"])
        .stdin(Stdio::null())
        .stderr(Stdio::inherit())
        .output()?;
    let text = String::from_utf8_lossy(&output.stdout);
    let limits: Vec<Limit> = text.lines().filter_map(|line| claude_limit(line, now)).collect();
    if limits.is_empty() {
        let reason = text.lines().next().unwrap_or("no answer");
        return Err(Error::other(format!("no limits: {reason}")));
    }
    account.limits = limits;
    account.read_at = now.timestamp().as_second();
    Ok(())
}

/// `Current week (Fable): 12% used · day 3 of 7 · resets Dec 29, 9pm (America/New_York)`
fn claude_limit(line: &str, now: &ZonedDateTime) -> Option<Limit> {
    let (title, rest) = line.split_once(": ")?;
    let used_percent = rest.split_once("% used")?.0.parse().ok()?;
    let (name, window) = match title {
        "Current session" => ("Session", Some(5 * HOUR)),
        "Current week (all models)" => ("Weekly", Some(WEEK)),
        _ => match title.strip_prefix("Current week (").and_then(|t| t.strip_suffix(')')) {
            Some(model) => (model, Some(WEEK)),
            None => (title, None),
        },
    };
    let resets_at = rest.split(" · ").find_map(|part| part.strip_prefix("resets ")).and_then(|t| reset_time(t, now));
    Some(Limit { name: name.into(), used_percent, resets_at, window })
}

/// The next time that is meant by `Dec 29, 9pm (America/New_York)` or `4:59pm`.
fn reset_time(text: &str, now: &ZonedDateTime) -> Option<i64> {
    let (text, now) = match text.split_once(" (") {
        Some((text, zone)) => (text, now.in_tz(zone.trim_end_matches(')')).ok()?),
        None => (text, now.clone()),
    };
    let text = text.replace(" at ", ", ");
    // The year is there only if it is not this one
    let formats =
        ["%b %d, %I:%M%p", "%b %d, %I%p", "%b %d, %Y, %I:%M%p", "%b %d, %Y, %I%p", "%b %d, %Y", "%I:%M%p", "%I%p"];
    let parsed = formats.iter().find_map(|f| BrokenDownTime::parse(f, &text).ok())?;
    let time = parsed.to_time().unwrap_or(jiff::civil::Time::midnight());
    let at = |date: Date| Some(date.to_datetime(time).to_zoned_datetime(now.time_zone().clone()).ok()?.timestamp());
    let next = match (parsed.month(), parsed.day()) {
        (Some(month), Some(day)) => {
            let year = parsed.year().unwrap_or(now.year());
            let this = at(Date::new(year, month, day).ok()?)?;
            // A date long gone belongs to the next year
            let gone = parsed.year().is_none() && this.as_second() < now.timestamp().as_second() - WEEK;
            if gone { at(Date::new(year + 1, month, day).ok()?)? } else { this }
        }
        _ => match at(now.date())? {
            today if today < now.timestamp() => at(now.date().tomorrow().ok()?)?,
            today => today,
        },
    };
    Some(next.as_second())
}

/// Dollars per million tokens: input, output and cache reads. Cache writes cost
/// 1.25 times the input for five minutes, and twice for an hour. The newest
/// model of a family comes first and stands for those that are not listed.
/// From https://platform.claude.com/docs/en/about-claude/pricing on 2026-12-25.
#[rustfmt::skip]
const PRICES: &[(&str, [f64; 3])] = &[
    ("fable-5-2", [8.0, 40.0, 0.2]),
    ("fable-5-1", [10.0, 50.0, 0.25]),
    ("fable-5", [10.0, 50.0, 1.0]),
    ("mythos-5-2", [8.0, 40.0, 0.2]),
    ("mythos-5-1", [10.0, 50.0, 0.25]),
    ("mythos-5", [10.0, 50.0, 1.0]),
    ("opus-5-6", [4.0, 20.0, 0.2]),
    ("opus-5-5", [4.0, 20.0, 0.2]),
    ("opus-5", [5.0, 25.0, 0.5]),
    ("opus-4-1", [15.0, 75.0, 1.5]),
    ("opus-4-2", [15.0, 75.0, 1.5]), // claude-opus-4-20250514
    ("opus-4", [5.0, 25.0, 0.5]),
    ("sonnet-5-6", [2.0, 10.0, 0.1]),
    ("sonnet-5-5", [2.0, 10.0, 0.1]),
    ("sonnet-5", [2.0, 10.0, 0.2]),
    ("sonnet-4", [3.0, 15.0, 0.3]),
    ("haiku-5-5", [0.1, 0.5, 0.01]),
    ("haiku-4-5", [1.0, 5.0, 0.1]),
];

fn price(model: &str) -> Option<[f64; 3]> {
    // An unknown version, such as `opus-6`, must not match `opus-5`
    let listed = |(id, _): &&(&str, _)| {
        model
            .split_once(id)
            .is_some_and(|(_, rest)| !rest.starts_with(|c: char| c.is_ascii_digit()) || id.ends_with("-2"))
    };
    let family = |(id, _): &&(&str, _)| model.contains(id.split('-').next().unwrap());
    PRICES.iter().find(listed).or_else(|| PRICES.iter().find(family)).map(|p| p.1)
}

#[derive(Deserialize)]
struct Line {
    r#type: String,
    timestamp: Timestamp,
    message: Message,
}

#[derive(Deserialize)]
struct Message {
    id: Option<String>,
    model: String,
    usage: Tokens,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Tokens {
    input_tokens: u64,
    output_tokens: u64,
    cache_creation_input_tokens: u64,
    cache_read_input_tokens: u64,
    cache_creation: CacheCreation,
    speed: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct CacheCreation {
    ephemeral_1h_input_tokens: u64,
}

impl Tokens {
    /// What the same request would have cost on the API, and what the cache saved.
    fn cost(&self, model: &str) -> (f64, f64) {
        let Some([input, output, cache_read]) = price(model) else { return (0.0, 0.0) };
        let hour = self.cache_creation.ephemeral_1h_input_tokens;
        let five_minutes = self.cache_creation_input_tokens.saturating_sub(hour);
        let inputs = self.input_tokens as f64 + 1.25 * five_minutes as f64 + 2.0 * hour as f64;
        let cost =
            inputs * input + self.output_tokens as f64 * output + self.cache_read_input_tokens as f64 * cache_read;
        let prompt = self.input_tokens + self.cache_creation_input_tokens + self.cache_read_input_tokens;
        let long = if model.contains("haiku-5-5") && prompt > 100_000 { 5.0 } else { 1.0 };
        let fast = if self.speed.as_deref() == Some("fast") { 2.0 } else { 1.0 };
        let saved = self.cache_read_input_tokens as f64 * (input - cache_read);
        (cost / 1e6 * long * fast, saved / 1e6 * long * fast)
    }
}

/// The first day of the charts.
fn oldest(now: &ZonedDateTime) -> Date {
    now.date() - (DAYS as i64 - 1).days()
}

/// Sum the logs of the last known day and of those since then. Earlier days are
/// complete, and Claude Code deletes their logs after a while.
fn add_days(days: &mut BTreeMap<Date, Day>, projects: &Path, now: &ZonedDateTime) {
    let oldest = oldest(now);
    let first = days.last_key_value().map_or(oldest, |(&day, _)| day.max(oldest));
    let Ok(since) = first.to_zoned_datetime(now.time_zone().clone()).map(|t| t.timestamp()) else { return };
    let Ok(changed_since) = since.try_into() else { return };
    days.retain(|&day, _| day >= oldest && day < first);

    let mut files = Vec::new();
    log_files(projects, changed_since, &mut files);
    // Sessions that were resumed repeat old messages, and one message can span several lines
    let mut seen = HashSet::new();
    let mut times: BTreeMap<Date, Vec<i64>> = BTreeMap::new();
    let assistant = memchr::memmem::Finder::new(br#""type":"assistant""#);
    for file in files.iter().filter_map(|path| File::open(path).ok()) {
        let mut reader = BufReader::with_capacity(256 << 10, file);
        let mut line = Vec::new();
        while reader.read_until(b'\n', &mut line).is_ok_and(|n| n > 0) {
            if assistant.find(&line).is_some()
                && let Ok(Line { r#type, timestamp, message }) = serde_json::from_slice::<Line>(&line)
                && r#type == "assistant"
                && timestamp >= since
                && message.id.is_none_or(|id| seen.insert(id))
            {
                let date = timestamp.to_zoned_datetime(now.time_zone().clone()).date();
                let (day, t) = (days.entry(date).or_default(), &message.usage);
                day.tokens +=
                    t.input_tokens + t.output_tokens + t.cache_creation_input_tokens + t.cache_read_input_tokens;
                day.cached += t.cache_read_input_tokens;
                let (cost, saved) = t.cost(&message.model);
                day.cost += cost;
                day.saved += saved;
                times.entry(date).or_default().push(timestamp.as_second());
            }
            line.clear();
        }
    }
    for (date, mut times) in times {
        times.sort_unstable();
        let pauses = times.windows(2).map(|w| w[1] - w[0]);
        days.entry(date).or_default().active_seconds = pauses.filter(|&p| p <= BREAK).sum();
    }
}

/// All `.jsonl` files below `dir` that changed since then; subagents have their own.
fn log_files(dir: &Path, since: std::time::SystemTime, files: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        let Ok(meta) = entry.metadata() else { continue };
        if meta.is_dir() {
            log_files(&path, since, files);
        } else if path.extension().is_some_and(|e| e == "jsonl") && meta.modified().is_ok_and(|m| m >= since) {
            files.push(path);
        }
    }
}

// MARK: Codex

#[derive(Deserialize)]
struct Reply {
    id: Option<u32>,
    result: Option<serde_json::Value>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RateLimits {
    rate_limits: CodexLimits,
    rate_limits_by_limit_id: Option<BTreeMap<String, CodexLimits>>,
    rate_limit_reset_credits: Option<ResetCredits>,
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
struct CodexLimits {
    limit_id: Option<String>,
    limit_name: Option<String>,
    primary: Option<Window>,
    secondary: Option<Window>,
    credits: Option<Credits>,
    plan_type: Option<String>,
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Window {
    used_percent: f64,
    window_duration_mins: Option<i64>,
    resets_at: Option<i64>,
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Credits {
    unlimited: bool,
    balance: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ResetCredits {
    available_count: u32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CodexUsage {
    daily_usage_buckets: Vec<Bucket>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Bucket {
    start_date: Date,
    tokens: u64,
}

/// Ask Codex's own server, which its editor extensions use as well.
fn codex(account: &mut Account, now: &ZonedDateTime) -> Result<()> {
    let mut server = Command::new("codex")
        .arg("app-server")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut input = server.stdin.take().unwrap();
    writeln!(
        input,
        r#"{{"id":0,"method":"initialize","params":{{"clientInfo":{{"name":"linuxtr","version":"{}"}}}}}}
{{"method":"initialized"}}
{{"id":1,"method":"account/rateLimits/read"}}
{{"id":2,"method":"account/usage/read"}}"#,
        env!("CARGO_PKG_VERSION")
    )?;
    let (mut limits, mut usage) = (None, None);
    for line in BufReader::new(server.stdout.take().unwrap()).lines() {
        match serde_json::from_str(&line?) {
            Ok(Reply { id: Some(1), result }) => limits = Some(result),
            Ok(Reply { id: Some(2), result }) => usage = Some(result),
            _ => {}
        }
        if limits.is_some() && usage.is_some() {
            break;
        }
    }
    server.kill()?;
    server.wait()?;

    let limits = limits.flatten().ok_or_else(|| Error::other("no limits; is Codex signed in?"))?;
    codex_limits(account, serde_json::from_value(limits)?);
    account.read_at = now.timestamp().as_second();
    if let Some(usage) = usage.flatten() {
        let usage: CodexUsage = serde_json::from_value(usage)?;
        let day = |b: Bucket| (b.start_date, Day { tokens: b.tokens, ..Day::default() });
        account.days = usage.daily_usage_buckets.into_iter().map(day).collect();
        account.days.retain(|&day, _| day >= oldest(now));
    }
    Ok(())
}

fn codex_limits(account: &mut Account, reply: RateLimits) {
    let main = reply.rate_limits;
    // Some models have limits of their own
    let others = reply
        .rate_limits_by_limit_id
        .into_iter()
        .flat_map(BTreeMap::into_values)
        .filter(|l| l.limit_id != main.limit_id);
    let limit = |name: Option<&str>, w: Window| {
        let window = w.window_duration_mins.map(|m| m * 60);
        let length = match window {
            Some(s) if s <= 24 * HOUR => "Session",
            Some(s) if s > WEEK => "Monthly",
            _ => "Weekly",
        };
        Limit { name: name.unwrap_or(length).into(), used_percent: w.used_percent, resets_at: w.resets_at, window }
    };
    let windows =
        |l: CodexLimits| [l.primary, l.secondary].into_iter().flatten().map(move |w| (l.limit_name.clone(), w));
    account.limits = windows(CodexLimits { limit_name: None, ..main.clone() })
        .chain(others.flat_map(windows))
        .map(|(name, w)| limit(name.as_deref(), w))
        .collect();
    account.plan = main.plan_type.map(|plan| match plan.as_str() {
        "promax" => "Pro Max".into(),
        plan => plan[..1].to_uppercase() + &plan[1..],
    });
    account.credits = main.credits.map(|c| match c.balance.and_then(|b| b.parse::<f64>().ok()) {
        _ if c.unlimited => "Unlimited".into(),
        balance => format!("{:.0}", balance.unwrap_or(0.0)),
    });
    account.saved_resets = reply.rate_limit_reset_credits.map(|r| r.available_count);
}

// MARK: Sessions

/// How many Claude Code sessions work, and how many wait for the user.
pub fn claude_sessions(home: &Path) -> [usize; 2] {
    /// `~/.claude/sessions/<pid>.json`
    #[derive(Deserialize)]
    struct Session {
        pid: u32,
        status: String,
    }
    let mut counts = [0; 2];
    for entry in std::fs::read_dir(home.join(".claude/sessions")).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|e| e == "json")
            && let Ok(json) = std::fs::read(&path)
            && let Ok(Session { pid, status }) = serde_json::from_slice(&json)
            && Path::new(&format!("/proc/{pid}")).exists()
        {
            match status.as_str() {
                "busy" | "shell" => counts[0] += 1,
                "waiting" => counts[1] += 1,
                _ => {}
            }
        }
    }
    counts
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now() -> ZonedDateTime {
        "2026-12-25T05:30:00-05:00[America/New_York]".parse().unwrap()
    }

    #[test]
    fn reset_times() {
        let at = |text| Timestamp::from_second(reset_time(text, &now()).unwrap()).unwrap().to_string();
        assert_eq!(at("Dec 29, 9pm (America/New_York)"), "2026-12-30T02:00:00Z");
        assert_eq!(at("Dec 29 at 8:59pm (America/New_York)"), "2026-12-30T01:59:00Z");
        assert_eq!(at("4:59pm (America/New_York)"), "2026-12-25T21:59:00Z");
        // Already past today
        assert_eq!(at("3am (America/New_York)"), "2026-12-26T08:00:00Z");
        assert_eq!(at("Jan 1, 2027 (Asia/Tokyo)"), "2026-12-31T15:00:00Z");
        assert_eq!(at("Jan 2, 9pm (America/New_York)"), "2027-01-03T02:00:00Z");
        assert_eq!(at("Jan 5, 2027, 9pm (America/New_York)"), "2027-01-06T02:00:00Z");
        assert_eq!(at("Jan 5, 2027 at 8:59pm (America/New_York)"), "2027-01-06T01:59:00Z");
        assert_eq!(reset_time("soon", &now()), None);
    }

    #[test]
    fn limits_of_claude() {
        let limit =
            |line| claude_limit(line, &now()).map(|l| (l.name, l.used_percent, l.window, l.resets_at.is_some()));
        assert_eq!(
            limit("Current session: 7% used · resets 4:59pm (America/New_York)"),
            Some(("Session".into(), 7.0, Some(5 * HOUR), true))
        );
        assert_eq!(
            limit("Current week (all models): 58% used · day 3 of 7 · resets Dec 29, 9pm (America/New_York)"),
            Some(("Weekly".into(), 58.0, Some(WEEK), true))
        );
        assert_eq!(limit("Current week (Fable): 0% used"), Some(("Fable".into(), 0.0, Some(WEEK), false)));
        assert_eq!(limit("Last 24h · 6085 requests · 26 sessions"), None);
        assert_eq!(limit("  85%  Review sessions active over many hours"), None);
    }

    #[test]
    fn limits_of_codex() {
        let reply = r#"{"rateLimits": {"limitId": "codex", "limitName": null,
            "primary": {"usedPercent": 12, "windowDurationMins": 300, "resetsAt": 1798325011},
            "secondary": {"usedPercent": 100, "windowDurationMins": 10080, "resetsAt": 1798325011},
            "credits": {"hasCredits": false, "unlimited": false, "balance": "0E-10"}, "planType": "promax"},
            "rateLimitsByLimitId": {
                "codex": {"limitId": "codex", "primary": {"usedPercent": 12}},
                "spark": {"limitId": "spark", "limitName": "Spark", "primary": {"usedPercent": 3}}},
            "rateLimitResetCredits": {"availableCount": 1, "credits": []}}"#;
        let mut account = Account::default();
        codex_limits(&mut account, serde_json::from_str(reply).unwrap());
        let limits: Vec<_> = account.limits.iter().map(|l| (l.name.as_str(), l.used_percent)).collect();
        assert_eq!(limits, [("Session", 12.0), ("Weekly", 100.0), ("Spark", 3.0)]);
        assert_eq!((account.plan.as_deref(), account.credits.as_deref()), (Some("Pro Max"), Some("0")));
        assert_eq!(account.saved_resets, Some(1));
    }

    #[test]
    fn prices_of_models() {
        let input = |model| price(model).map(|p| p[0]);
        assert_eq!(input("claude-opus-5-6"), Some(4.0));
        assert_eq!(input("claude-opus-5"), Some(5.0));
        assert_eq!(input("claude-opus-4-8"), Some(5.0));
        assert_eq!(input("claude-opus-4-1-20250805"), Some(15.0));
        assert_eq!(input("claude-opus-4-20250514"), Some(15.0));
        assert_eq!(input("claude-haiku-4-5-20251001"), Some(1.0));
        // The newest of the family
        assert_eq!(input("claude-opus-7"), Some(4.0));
        assert_eq!(input("<synthetic>"), None);
    }

    #[test]
    fn cost_of_a_request() {
        let tokens = |json: &str| serde_json::from_str::<Tokens>(json).unwrap();
        let t = tokens(
            r#"{"input_tokens": 1000000, "output_tokens": 100000, "cache_read_input_tokens": 10000000,
                "cache_creation_input_tokens": 300000, "cache_creation": {"ephemeral_1h_input_tokens": 200000}}"#,
        );
        // 4 + 2 + 2 + (0.1 * 1.25 + 0.2 * 2) * 4
        let near = |(cost, saved): (f64, f64), expected: (f64, f64)| {
            assert!((cost - expected.0).abs() < 1e-9 && (saved - expected.1).abs() < 1e-9, "{cost} {saved}")
        };
        near(t.cost("claude-opus-5-6"), (10.1, 38.0));
        // A long prompt costs five times as much
        near(tokens(r#"{"input_tokens": 100000}"#).cost("claude-haiku-5-5"), (0.01, 0.0));
        near(tokens(r#"{"input_tokens": 200000}"#).cost("claude-haiku-5-5"), (0.1, 0.0));
        near(tokens(r#"{"input_tokens": 1000000, "speed": "fast"}"#).cost("claude-opus-5-6"), (8.0, 0.0));
    }
}
