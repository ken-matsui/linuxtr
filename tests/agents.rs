//! Transcripts in, columns out.

use linuxtr::agents::AgentCollector;
use linuxtr::snapshot::{Agent, Now, Step};
use serde_json::{Value, json};
use std::fs::{File, OpenOptions, create_dir_all};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

/// 2026-12-25 12:00:00 UTC
const NOON: f64 = 1798200000.0;

struct Home(PathBuf);

impl Home {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("linuxtr-test-{}-{name}", std::process::id()));
        create_dir_all(&dir).unwrap();
        Self(dir)
    }

    /// Append lines to a file that was last written `ago` seconds before noon.
    fn write(&self, path: &str, ago: f64, lines: &[Value]) {
        let path = self.0.join(path);
        create_dir_all(path.parent().unwrap()).unwrap();
        let mut file = OpenOptions::new().append(true).create(true).open(path).unwrap();
        for line in lines {
            writeln!(file, "{line}").unwrap();
        }
        touch(&file, NOON - ago);
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).unwrap();
    }
}

fn touch(file: &File, time: f64) {
    file.set_modified(UNIX_EPOCH + Duration::from_secs_f64(time)).unwrap();
}

fn at(seconds: f64) -> Now {
    Now::at(NOON + seconds, jiff::tz::TimeZone::UTC)
}

fn collect(home: &Path) -> [Agent; 2] {
    AgentCollector::new(home).collect(&at(0.0))
}

fn assistant(id: &str, time: &str, content: Value) -> Value {
    json!({
        "type": "assistant", "timestamp": time, "cwd": "/home/me/project", "isSidechain": false,
        "message": {"id": id, "model": "claude-opus-5-6", "content": content, "usage": {
            "input_tokens": 1, "cache_creation_input_tokens": 20, "cache_read_input_tokens": 300, "output_tokens": 4000
        }},
    })
}

fn user(content: Value) -> Value {
    json!({"type": "user", "message": {"content": content}})
}

fn text(s: &str) -> Value {
    json!({"type": "text", "text": s})
}

const TODAY: &str = "2026-12-25T11:59:00.000Z";
const YESTERDAY: &str = "2026-12-24T23:59:59.000Z";

#[test]
fn nothing_installed() {
    let home = Home::new("nothing");
    let [claude, codex] = collect(&home.0);
    assert!(!claude.available && !codex.available);
}

#[test]
fn claude_counts_each_message_of_today_once() {
    let home = Home::new("claude-tokens");
    let entries = [
        assistant("old", YESTERDAY, json!([text("before midnight")])),
        assistant("a", TODAY, json!([text("one")])),
        // One entry per content block, all with the same usage
        assistant("a", TODAY, json!([{"type": "tool_use", "name": "Bash", "input": {}}])),
        assistant("b", TODAY, json!([text("two")])),
    ];
    home.write(".claude/projects/p/1.jsonl", 5.0, &entries);
    // A resumed session starts with a copy of the original
    home.write(".claude/projects/p/2.jsonl", 9.0, &entries);
    let mut collector = AgentCollector::new(&home.0);
    let [claude, _] = collector.collect(&at(0.0));
    assert_eq!((claude.input_tokens, claude.output_tokens), (642, 8000));

    // Later calls add only what is new
    home.write(".claude/projects/p/1.jsonl", 0.0, &[assistant("c", TODAY, json!([text("three")]))]);
    let [claude, _] = collector.collect(&at(1.0));
    assert_eq!((claude.input_tokens, claude.output_tokens), (963, 12000));
    assert_eq!(claude.message.as_deref(), Some("three"));

    // and midnight starts over
    let [claude, _] = collector.collect(&at(13.0 * 3600.0));
    assert_eq!((claude.input_tokens, claude.output_tokens), (0, 0));
}

#[test]
fn claude_plan_and_message() {
    let home = Home::new("claude-plan");
    let todo = |status: [&str; 3]| {
        let todos: Vec<Value> = status.iter().map(|s| json!({"content": "x", "status": s})).collect();
        json!([{"type": "tool_use", "name": "TodoWrite", "input": {"todos": todos}}])
    };
    let done = todo(["completed", "completed", "completed"]);
    let half = todo(["completed", "in_progress", "pending"]);
    let result = user(json!([{"type": "tool_result", "content": "ok"}]));
    home.write(
        ".claude/projects/p/1.jsonl",
        5.0,
        &[
            user(json!("first request")),
            assistant("a", TODAY, done),
            user(json!("second request")),
            assistant("b", TODAY, json!([text("Working on **it**.")])),
            assistant("c", TODAY, half),
            result,
        ],
    );
    let [claude, _] = collect(&home.0);
    assert_eq!(claude.project.as_deref(), Some("project"));
    assert_eq!(claude.model.as_deref(), Some("claude-opus-5-6"));
    assert_eq!(claude.message.as_deref(), Some("Working on **it**."));
    assert_eq!(claude.step, Some(Step { current: 2, total: 3 }));
    assert!(claude.working && !claude.attention);
    assert_eq!(claude.seconds_since_active, Some(5));

    home.write(".claude/projects/p/1.jsonl", 0.0, &[user(json!("third request"))]);
    let [claude, _] = collect(&home.0);
    assert_eq!(claude.step, None, "the plan belongs to the previous request");
}

#[test]
fn claude_flashes_ten_seconds_after_a_turn() {
    let home = Home::new("claude-flash");
    home.write(".claude/projects/p/1.jsonl", 1.0, &[assistant("a", TODAY, json!([text("Done.")]))]);
    let mut collector = AgentCollector::new(&home.0);
    let mut attention = |t| collector.collect(&at(t))[0].attention;
    assert!(attention(0.0) && attention(9.0));
    assert!(!attention(11.0));
}

#[test]
fn claude_session_that_waits_outranks_a_busy_one() {
    let home = Home::new("claude-waiting");
    home.write(".claude/projects/p/busy.jsonl", 1.0, &[assistant("a", TODAY, json!([text("busy")]))]);
    home.write(".claude/projects/p/asks.jsonl", 60.0, &[assistant("b", TODAY, json!([text("asks")]))]);
    let pid = std::process::id();
    let session = |id, status, pid, ago: f64| {
        json!({"sessionId": id, "status": status, "pid": pid, "waitingFor": "permission prompt",
               "statusUpdatedAt": (NOON - ago) * 1000.0})
    };
    home.write(".claude/sessions/1.json", 0.0, &[session("asks", "waiting", pid, 60.0)]);
    let mut collector = AgentCollector::new(&home.0);
    for t in [0.0, 60.0] {
        let [claude, _] = collector.collect(&at(t));
        assert_eq!(claude.message.as_deref(), Some("asks"));
        assert_eq!(claude.waiting_for.as_deref(), Some("permission prompt"));
        assert!(claude.attention && !claude.working, "flashes until answered");
    }
    // Nobody came for 15 minutes
    let [claude, _] = collector.collect(&at(900.0));
    assert_eq!(claude.message.as_deref(), Some("busy"));

    // A record left behind by a crash does not count
    let home = Home::new("claude-crashed");
    home.write(".claude/projects/p/busy.jsonl", 1.0, &[assistant("a", TODAY, json!([text("busy")]))]);
    home.write(".claude/projects/p/asks.jsonl", 60.0, &[assistant("b", TODAY, json!([text("asks")]))]);
    home.write(".claude/sessions/1.json", 0.0, &[session("asks", "waiting", u32::MAX, 60.0)]);
    assert_eq!(collect(&home.0)[0].message.as_deref(), Some("busy"));
}

fn codex(time: &str, payload: Value) -> Value {
    json!({"type": "event_msg", "timestamp": time, "payload": payload})
}

fn codex_usage(time: &str, resets_at: f64) -> Value {
    codex(
        time,
        json!({"type": "token_count",
            "info": {"last_token_usage": {"input_tokens": 100, "cached_input_tokens": 90, "output_tokens": 7}},
            "rate_limits": {"primary": {"used_percent": 57.0, "resets_at": resets_at}}}),
    )
}

#[test]
fn codex_session() {
    let home = Home::new("codex");
    let message = json!({"type": "AgentMessage", "content": [{"type": "Text", "text": "Deploying."}]});
    let plan = "tools.update_plan({plan:[{step:\"a\",status:\"completed\"},{step:\"b\",status:\"pending\"}]})";
    let file = ".codex/sessions/2026/12/24/rollout-1.jsonl";
    home.write(
        file,
        5.0,
        &[
            json!({"type": "session_meta", "payload": {"cwd": "/srv/web-service", "base_instructions": "x".repeat(50_000)}}),
            json!({"type": "turn_context", "payload": {"model": "gpt-5.6"}}),
            codex_usage(YESTERDAY, NOON + 60.0),
            codex_usage(TODAY, NOON + 60.0),
            codex_usage(TODAY, NOON + 60.0),
            codex(TODAY, json!({"type": "item_completed", "item": message})),
            json!({"type": "response_item", "payload": {"type": "custom_tool_call", "input": plan}}),
        ],
    );
    let [_, agent] = collect(&home.0);
    assert_eq!((agent.input_tokens, agent.output_tokens), (200, 14));
    assert_eq!(agent.project.as_deref(), Some("web-service"));
    assert_eq!(agent.model.as_deref(), Some("gpt-5.6"));
    assert_eq!(agent.message.as_deref(), Some("Deploying."));
    assert_eq!(agent.step, Some(Step { current: 2, total: 2 }));
    assert_eq!(agent.quota.map(|q| q.used_percent), Some(57.0));
    assert!(agent.working && !agent.attention);

    let end = json!({"type": "task_complete", "last_agent_message": "Deployed."});
    home.write(file, 1.0, &[codex_usage(TODAY, NOON - 1.0), codex(TODAY, end)]);
    let [_, agent] = collect(&home.0);
    assert_eq!(agent.message.as_deref(), Some("Deployed."));
    assert_eq!(agent.step, None);
    assert!(agent.quota.is_none(), "the window has reset since");
    assert!(agent.attention && !agent.working);
}
