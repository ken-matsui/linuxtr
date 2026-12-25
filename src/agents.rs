//! Claude Code and Codex activity from their local session files.
//!
//! A port of `AgentUsageCollector.swift`. Everything is opened read-only, and
//! only transcripts and Claude's `sessions/<pid>.json` are opened at all.
//! MacTR's later versions also ask chatgpt.com for the Codex quota, using the
//! token in `~/.codex/auth.json`. That would leave the machine and touch
//! credentials, so the quota comes from the transcripts, as in MacTR 2.0.1.

use crate::snapshot::{Agent, Now, Quota, Step};
use memchr::{memmem, memrchr};
use serde::Deserialize;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::fs::{File, read_dir};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{BufRead, BufReader, Seek, SeekFrom};
use std::ops::ControlFlow::{self, Break, Continue};
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

/// A finished turn flashes this long; a stale one not at all.
const FLASH_SECONDS: f64 = 10.0;
const STALE_SECONDS: f64 = 900.0;
/// Without better information, a file written this recently means "working".
const WORKING_SECONDS: f64 = 90.0;
/// How far back from the end of a transcript to look for the current state.
const TAIL_BYTES: u64 = 4 << 20;

pub struct AgentCollector {
    claude_dir: PathBuf,
    codex_dir: PathBuf,
    day: Option<jiff::civil::Date>,
    /// Local midnight as epoch seconds and as the transcripts write it.
    midnight: (f64, String),
    claude: Source,
    codex: Source,
    /// Claude message ids counted today. Resumed sessions copy old entries.
    seen: HashSet<u64>,
}

#[derive(Default)]
struct Source {
    input: u64,
    output: u64,
    offsets: HashMap<PathBuf, u64>,
    /// State read from the newest transcript, valid until the file changes.
    tail: Option<(Transcript, Tail)>,
    attention_since: Option<f64>,
}

#[derive(Clone, PartialEq)]
struct Transcript {
    path: PathBuf,
    modified: f64,
    len: u64,
}

/// The current state of a session, read backwards from the end of its transcript.
#[derive(Clone, Default, Debug, PartialEq)]
struct Tail {
    project: Option<String>,
    message: Option<String>,
    model: Option<String>,
    step: Option<Step>,
    quota: Option<(f64, Option<f64>)>,
    /// The agent's turn is over.
    waiting: bool,
}

/// `~/.claude/sessions/<pid>.json`, which Claude Code keeps for each running session.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ClaudeSession {
    session_id: String,
    pid: u32,
    status: String,
    waiting_for: Option<String>,
    /// Epoch milliseconds.
    status_updated_at: Option<f64>,
}

impl ClaudeSession {
    /// Waiting for the user, and not for so long that they must have left.
    fn blocked(&self, now: f64) -> bool {
        self.status == "waiting" && self.status_updated_at.is_none_or(|t| now - t / 1000.0 < STALE_SECONDS)
    }
}

impl AgentCollector {
    pub fn new(home: &Path) -> Self {
        Self {
            claude_dir: home.join(".claude"),
            codex_dir: home.join(".codex/sessions"),
            day: None,
            midnight: Default::default(),
            claude: Source::default(),
            codex: Source::default(),
            seen: HashSet::new(),
        }
    }

    /// Claude's and Codex's columns.
    pub fn collect(&mut self, now: &Now) -> [Agent; 2] {
        if self.day != Some(now.local.date()) {
            self.day = Some(now.local.date());
            let start = now.local.start_of_day().map_or(now.local.timestamp(), |z| z.timestamp());
            self.midnight = (start.as_second() as f64, start.strftime("%Y-%m-%dT%H:%M:%S.000Z").to_string());
            self.seen.clear();
            for source in [&mut self.claude, &mut self.codex] {
                (source.input, source.output) = (0, 0);
                source.offsets.clear();
            }
        }
        [self.collect_claude(now), self.collect_codex(now)]
    }

    fn collect_claude(&mut self, now: &Now) -> Agent {
        let Ok(projects) = read_dir(self.claude_dir.join("projects")) else { return Agent::default() };
        let live = claude_sessions(&self.claude_dir.join("sessions"));
        let session = |t: &Transcript| live.get(t.path.file_stem()?.to_str()?);
        let (mut latest, mut blocked): (Option<Transcript>, Option<Transcript>) = (None, None);
        for t in projects.flatten().flat_map(|p| transcripts(&p.path())) {
            // A session that waits for the user outranks one that is merely busier
            if session(&t).is_some_and(|s| s.blocked(now.epoch)) {
                newer(&mut blocked, &t);
            }
            newer(&mut latest, &t);
            if t.modified >= self.midnight.0 {
                let (seen, midnight) = (&mut self.seen, self.midnight.1.as_str());
                self.claude.count(&t, br#""type":"assistant""#, |line| claude_tokens(line, midnight, seen));
            }
        }
        let Some(t) = blocked.or(latest) else { return Agent { available: true, ..Agent::default() } };
        let ago = (now.epoch - t.modified).max(0.0);
        let tail = self.claude.tail(&t, claude_tail);
        let live = session(&t);
        let recent = ago < STALE_SECONDS;

        // A permission prompt and a running tool look the same in a transcript,
        // so prefer the state that Claude Code publishes
        let (working, done) = match live.map(|s| s.status.as_str()) {
            Some("waiting") => (false, false),
            Some("busy" | "shell") => (true, false),
            Some("idle") => (false, recent),
            _ => (!tail.waiting && ago < WORKING_SECONDS, tail.waiting && recent),
        };
        let blocked = live.is_some_and(|s| s.blocked(now.epoch));
        let mut agent = self.claude.agent(now, ago, tail, working, done);
        agent.attention |= blocked;
        agent.waiting_for = live.filter(|s| s.status == "waiting").and_then(|s| s.waiting_for.clone());
        agent
    }

    fn collect_codex(&mut self, now: &Now) -> Agent {
        if !self.codex_dir.is_dir() {
            return Agent::default();
        }
        // Directories are named after the day a session started
        let mut latest = None;
        for date in now.local.date().series(-jiff::Span::new().days(1)).take(14) {
            for t in transcripts(&self.codex_dir.join(date.strftime("%Y/%m/%d").to_string())) {
                newer(&mut latest, &t);
                if t.modified >= self.midnight.0 {
                    let midnight = self.midnight.1.as_str();
                    self.codex.count(&t, br#""token_count""#, |line| codex_tokens(line, midnight));
                }
            }
        }
        let Some(t) = latest else { return Agent { available: true, ..Agent::default() } };
        let ago = (now.epoch - t.modified).max(0.0);
        let tail = self.codex.tail(&t, codex_tail);
        let (working, done) = (!tail.waiting && ago < WORKING_SECONDS, tail.waiting && ago < STALE_SECONDS);
        self.codex.agent(now, ago, tail, working, done)
    }
}

impl Source {
    /// Add the tokens of the lines written since the last call.
    fn count(&mut self, t: &Transcript, needle: &[u8], mut tokens: impl FnMut(&[u8]) -> Option<[u64; 2]>) {
        let offset = self.offsets.entry(t.path.clone()).or_default();
        if t.len < *offset {
            *offset = 0;
        }
        if t.len == *offset {
            return;
        }
        let Ok(mut file) = File::open(&t.path) else { return };
        if file.seek(SeekFrom::Start(*offset)).is_err() {
            return;
        }
        let finder = memmem::Finder::new(needle);
        let mut reader = BufReader::with_capacity(64 << 10, file);
        let mut line = Vec::new();
        // An unfinished last line is left for the next call
        while reader.read_until(b'\n', &mut line).is_ok() && line.ends_with(b"\n") {
            *offset += line.len() as u64;
            if finder.find(&line).is_some()
                && let Some([input, output]) = tokens(&line)
            {
                self.input += input;
                self.output += output;
            }
            line.clear();
        }
    }

    fn tail(&mut self, t: &Transcript, read: impl FnOnce(&Path) -> std::io::Result<Tail>) -> Tail {
        match &self.tail {
            Some((known, tail)) if known == t => tail.clone(),
            _ => {
                let tail = read(&t.path).unwrap_or_default();
                self.tail = Some((t.clone(), tail.clone()));
                tail
            }
        }
    }

    fn agent(&mut self, now: &Now, ago: f64, tail: Tail, working: bool, done: bool) -> Agent {
        self.attention_since = if done { self.attention_since.or(Some(now.epoch)) } else { None };
        Agent {
            available: true,
            input_tokens: self.input,
            output_tokens: self.output,
            seconds_since_active: Some(ago as u64),
            project: tail.project,
            message: tail.message,
            model: tail.model,
            step: tail.step,
            // Once the window has reset, the recorded usage says nothing
            quota: tail
                .quota
                .filter(|q| q.1.is_none_or(|t| t > now.epoch))
                .map(|(used_percent, resets_at)| Quota { used_percent, resets_at }),
            working,
            attention: self.attention_since.is_some_and(|t| now.epoch - t < FLASH_SECONDS),
            waiting_for: None,
        }
    }
}

// MARK: Files

fn transcripts(dir: &Path) -> impl Iterator<Item = Transcript> + use<> {
    read_dir(dir).into_iter().flatten().flatten().filter_map(|entry| {
        let path = entry.path();
        if path.extension()? != "jsonl" {
            return None;
        }
        let meta = entry.metadata().ok()?;
        let modified = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_secs_f64();
        Some(Transcript { path, modified, len: meta.len() })
    })
}

fn newer(best: &mut Option<Transcript>, t: &Transcript) {
    if best.as_ref().is_none_or(|b| t.modified > b.modified) {
        *best = Some(t.clone());
    }
}

/// Call `visit` with each line, last first, until it breaks or `limit` bytes are read.
fn lines_backwards(path: &Path, limit: u64, mut visit: impl FnMut(&[u8]) -> ControlFlow<()>) -> std::io::Result<()> {
    const CHUNK: u64 = 64 << 10;
    let file = File::open(path)?;
    let mut start = file.metadata()?.len();
    let stop = start.saturating_sub(limit);
    let mut buffer = Vec::new();
    while start > stop {
        let size = CHUNK.min(start);
        start -= size;
        let mut chunk = vec![0; size as usize];
        file.read_exact_at(&mut chunk, start)?;
        chunk.append(&mut buffer);
        buffer = chunk;
        while let Some(newline) = memrchr(b'\n', &buffer) {
            if visit(&buffer[newline + 1..]).is_break() {
                return Ok(());
            }
            buffer.truncate(newline);
        }
    }
    if start == 0 {
        let _ = visit(&buffer);
    }
    Ok(())
}

// MARK: Claude

/// Session states by session id, without those whose process is gone.
fn claude_sessions(dir: &Path) -> HashMap<String, ClaudeSession> {
    let files = read_dir(dir).into_iter().flatten().flatten().map(|e| e.path());
    files
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .filter_map(|p| serde_json::from_slice::<ClaudeSession>(&std::fs::read(p).ok()?).ok())
        .filter(|s| Path::new(&format!("/proc/{}", s.pid)).exists())
        .map(|s| (s.session_id.clone(), s))
        .collect()
}

fn claude_tokens(line: &[u8], midnight: &str, seen: &mut HashSet<u64>) -> Option<[u64; 2]> {
    #[derive(Deserialize)]
    struct Line {
        r#type: String,
        timestamp: String,
        message: Message,
    }
    #[derive(Deserialize)]
    struct Message {
        id: Option<String>,
        usage: Usage,
    }
    #[derive(Deserialize)]
    struct Usage {
        input_tokens: Option<u64>,
        cache_creation_input_tokens: Option<u64>,
        cache_read_input_tokens: Option<u64>,
        output_tokens: Option<u64>,
    }
    let line: Line = serde_json::from_slice(line).ok()?;
    if line.r#type != "assistant" || line.timestamp.as_str() < midnight {
        return None;
    }
    if let Some(id) = &line.message.id {
        let mut hasher = DefaultHasher::new();
        id.hash(&mut hasher);
        if !seen.insert(hasher.finish()) {
            return None;
        }
    }
    let u = line.message.usage;
    let input = [u.input_tokens, u.cache_creation_input_tokens, u.cache_read_input_tokens];
    Some([input.into_iter().flatten().sum(), u.output_tokens.unwrap_or(0)])
}

fn claude_tail(path: &Path) -> std::io::Result<Tail> {
    let mut tail = Tail::default();
    let mut state_known = false;
    // Plans older than the last request belong to finished work
    let mut request_passed = false;
    lines_backwards(path, TAIL_BYTES, |line| {
        let has = |needle: &str| memmem::find(line, needle.as_bytes()).is_some();
        if !has(r#""type":"assistant""#) && !has(r#""type":"user""#) {
            return Continue(());
        }
        let Ok(entry) = serde_json::from_slice::<Value>(line) else { return Continue(()) };
        if entry["isSidechain"] == true {
            return Continue(());
        }
        let content = &entry["message"]["content"];
        let blocks = content.as_array().map_or(&[][..], Vec::as_slice);
        if entry["type"] == "user" {
            request_passed |= content.is_string() || blocks.iter().any(|b| b["type"] != "tool_result");
            state_known = true;
        } else if entry["type"] == "assistant" {
            tail.project = tail.project.take().or_else(|| base_name(entry["cwd"].as_str()?));
            tail.model = tail.model.take().or_else(|| Some(entry["message"]["model"].as_str()?.into()));
            for block in blocks {
                if block["type"] == "text" && tail.message.is_none() {
                    tail.message = clean(block["text"].as_str());
                }
                if block["name"] == "TodoWrite" && tail.step.is_none() && !request_passed {
                    let todos = block["input"]["todos"].as_array().map_or(&[][..], Vec::as_slice);
                    tail.step = step(todos.iter().filter_map(|t| t["status"].as_str()));
                }
            }
            if !state_known {
                tail.waiting = blocks.iter().all(|b| b["type"] != "tool_use");
                state_known = true;
            }
        }
        let done = tail.message.is_some() && state_known && (tail.step.is_some() || request_passed);
        if done { Break(()) } else { Continue(()) }
    })?;
    Ok(tail)
}

// MARK: Codex

/// Sums the usage of each request. Its input includes the cached context.
fn codex_tokens(line: &[u8], midnight: &str) -> Option<[u64; 2]> {
    let line: Value = serde_json::from_slice(line).ok()?;
    if line["timestamp"].as_str()? < midnight || line["payload"]["type"] != "token_count" {
        return None;
    }
    let last = line["payload"]["info"]["last_token_usage"].as_object()?;
    let get = |key: &str| last.get(key).and_then(Value::as_u64).unwrap_or(0);
    Some([get("input_tokens") + get("cache_write_input_tokens"), get("output_tokens")])
}

fn codex_tail(path: &Path) -> std::io::Result<Tail> {
    let mut tail = Tail::default();
    let mut reasoning = None;
    let (mut state_known, mut plan_known) = (false, false);
    lines_backwards(path, TAIL_BYTES, |line| {
        let settled = state_known && tail.message.is_some();
        let has = |needle: &str| memmem::find(line, needle.as_bytes()).is_some();
        // Once message and state are known, only a few kinds of lines matter
        if settled && !["turn_context", "update_plan", "task_complete", "rate_limits"].iter().any(|n| has(n)) {
            return Continue(());
        }
        let Ok(entry) = serde_json::from_slice::<Value>(line) else { return Continue(()) };
        let payload = &entry["payload"];
        if entry["type"] == "turn_context" && tail.model.is_none() {
            tail.model = payload["model"].as_str().map(Into::into);
        }
        let kind = payload["type"].as_str().unwrap_or("");
        // Newer versions of Codex wrap most events
        let item = &payload["item"];

        if !state_known {
            let approval = kind.contains("approval_request");
            let working = match kind {
                "custom_tool_call" | "custom_tool_call_output" | "function_call" | "function_call_output" => true,
                "agent_reasoning" | "reasoning" | "task_started" | "user_message" => true,
                "message" => payload["role"] == "user",
                "item_completed" => item["type"] != "AgentMessage",
                _ => false,
            };
            tail.waiting = approval || kind == "task_complete";
            state_known = tail.waiting || working;
        }
        if tail.message.is_none() {
            let text = match kind {
                "agent_message" => payload["message"].as_str(),
                "task_complete" => payload["last_agent_message"].as_str(),
                "item_completed" if item["type"] == "AgentMessage" => item["content"][0]["text"].as_str(),
                _ => None,
            };
            tail.message = clean(text);
        }
        if kind == "agent_reasoning" && reasoning.is_none() {
            reasoning = clean(payload["text"].as_str().map(|t| t.replace("**", "")).as_deref());
        }
        if kind == "token_count" && tail.quota.is_none() {
            let primary = &payload["rate_limits"]["primary"];
            tail.quota = primary["used_percent"].as_f64().map(|used| (used, primary["resets_at"].as_f64()));
        }
        if !plan_known {
            // The plan is JavaScript or JSON, depending on the version of Codex
            let source = payload["input"].as_str().filter(|s| s.contains("update_plan"));
            let source = source.or_else(|| payload["arguments"].as_str().filter(|_| payload["name"] == "update_plan"));
            if let Some(source) = source {
                tail.step = step(plan_statuses(source).iter().map(String::as_str));
            }
            // A plan from before the last completed task is finished
            plan_known = source.is_some() || kind == "task_complete";
        }
        let done = settled && plan_known && tail.model.is_some() && tail.quota.is_some();
        if done { Break(()) } else { Continue(()) }
    })?;
    tail.message = tail.message.or(reasoning);
    tail.project = codex_project(path);
    Ok(tail)
}

/// The first line describes the session.
fn codex_project(path: &Path) -> Option<String> {
    #[derive(Deserialize)]
    struct Line {
        payload: Meta,
    }
    #[derive(Deserialize)]
    struct Meta {
        cwd: String,
    }
    let mut line = Vec::new();
    BufReader::new(File::open(path).ok()?).read_until(b'\n', &mut line).ok()?;
    base_name(&serde_json::from_slice::<Line>(&line).ok()?.payload.cwd)
}

/// The values of all `status` keys, whether or not the keys are quoted.
fn plan_statuses(source: &str) -> Vec<String> {
    let mut tokens: Vec<String> = Vec::new();
    let mut chars = source.chars().peekable();
    while let Some(c) = chars.next() {
        let mut token = String::from(c);
        if matches!(c, '"' | '\'' | '`') {
            token.clear();
            while let Some(s) = chars.next().filter(|&s| s != c) {
                token.push(s);
                if s == '\\' {
                    token.extend(chars.next());
                }
            }
        } else if c.is_whitespace() {
            continue;
        } else if c.is_alphanumeric() {
            while let Some(n) = chars.next_if(|n| n.is_alphanumeric() || *n == '_') {
                token.push(n);
            }
        }
        tokens.push(token);
    }
    let pairs = tokens.windows(3).filter(|t| t[0] == "status" && t[1] == ":");
    pairs.map(|t| t[2].clone()).collect()
}

// MARK: Shared

/// The step in progress, else the first open one, else the last.
fn step<'a>(statuses: impl Iterator<Item = &'a str>) -> Option<Step> {
    let statuses: Vec<&str> = statuses.collect();
    let find = |f: fn(&str) -> bool| statuses.iter().position(|s| f(s));
    let current = find(|s| s == "in_progress").or_else(|| find(|s| s != "completed"));
    let total = statuses.len();
    (total > 0).then(|| Step { current: current.map_or(total, |i| i + 1), total })
}

fn base_name(path: &str) -> Option<String> {
    Some(Path::new(path).file_name()?.to_str()?.to_owned())
}

/// Trimmed, and cut to a length that more than fills the panel.
fn clean(text: Option<&str>) -> Option<String> {
    let text = text?.trim();
    let cut = text.char_indices().nth(800);
    (!text.is_empty()).then(|| cut.map_or_else(|| text.to_owned(), |(end, _)| format!("{}…", &text[..end])))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plans_in_javascript_and_json() {
        let js = r#"await tools.update_plan({plan:[{step:"say \"status: x\"",status:"completed"},{step:"b","status":"in_progress"},{step:"c",status:"pending"}]})"#;
        assert_eq!(plan_statuses(js), ["completed", "in_progress", "pending"]);
        let json = r#"{"plan":[{"status":"completed","step":"a"},{"step":"b","status":"completed"}]}"#;
        assert_eq!(plan_statuses(json), ["completed", "completed"]);
    }

    #[test]
    fn steps() {
        let at = |s: &[&str]| step(s.iter().copied()).map(|s| (s.current, s.total));
        assert_eq!(at(&["completed", "in_progress", "pending"]), Some((2, 3)));
        assert_eq!(at(&["completed", "pending"]), Some((2, 2)));
        assert_eq!(at(&["completed", "completed"]), Some((2, 2)));
        assert_eq!(at(&[]), None);
    }
}
