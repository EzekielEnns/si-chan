//! Claude Code, in a terminal or opened from the Claude app over SSH.

use super::{Event, Harness, Moment, moment};
use serde_json::{Value, json};
use std::process::Command;

pub struct Claude;

impl Harness for Claude {
    fn name(&self) -> &'static str {
        "claude"
    }
    fn moment(&self, event: &str, input: &Value) -> Option<Moment> {
        let event = match (event, input["source"].as_str()) {
            ("SessionStart", Some("compact")) => Event::Compacted,
            ("SessionStart", _) => Event::Opened,
            ("UserPromptSubmit", _) => Event::Started,
            ("PostToolUse", _) => Event::Step,
            ("Stop", _) => Event::Ended,
            ("SessionEnd", _) => Event::Closed,
            _ => return None,
        };
        moment(event, input)
    }
    fn during(&self, event: Event, text: &str) -> String {
        let name = match event {
            Event::Started => "UserPromptSubmit",
            Event::Step => "PostToolUse",
            _ => "SessionStart",
        };
        json!({ "hookSpecificOutput": { "hookEventName": name, "additionalContext": text } }).to_string()
    }
    /// `claude -p` waits for its background hooks, so a listener would keep every script running for good.
    /// A chat that `chan resume` went on with is the exception: it stays, and can be asked again.
    fn listens(&self, session: &str) -> bool {
        let var = |v: &str| std::env::var(v).unwrap_or_default();
        !var("CLAUDE_CODE_ENTRYPOINT").starts_with("sdk") || var("CHAN_LISTEN") == session
    }
    fn resume(&self, session: &str, prompt: &str) -> Command {
        let mut c = Command::new(program());
        c.args(["-p", "--resume", session, prompt]).env("CHAN_LISTEN", session);
        c
    }
}

/// `claude`, or on a box that only the Claude app has been on, the newest one the app put there.
fn program() -> std::path::PathBuf {
    let home = std::path::PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    let on_path = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()).any(|d| d.join("claude").is_file());
    let mut apps: Vec<_> = std::fs::read_dir(home.join(".claude/remote/ccd-cli")).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_file()).collect();
    apps.sort_by_key(|p| p.metadata().and_then(|m| m.modified()).ok());
    if on_path { "claude".into() } else { apps.pop().unwrap_or("claude".into()) }
}

/// The hooks for its settings. Listening starts after a turn, never at the start of a session: that froze the app.
pub fn hooks(chan: &str) -> Value {
    let run = |event: &str| format!("{} hook claude {event}", quoted(chan));
    let short = |event: &str| json!([{ "hooks": [{ "type": "command", "command": run(event), "timeout": 15 }] }]);
    json!({
        "SessionStart": short("SessionStart"),
        "UserPromptSubmit": short("UserPromptSubmit"),
        "PostToolUse": short("PostToolUse"),
        // In the background for as long as the session is idle, up to a week. Ending with 2 starts a turn.
        "Stop": [{ "hooks": [{ "type": "command", "command": run("Stop"), "asyncRewake": true, "timeout": 604800 }] }],
        "SessionEnd": short("SessionEnd"),
    })
}
fn quoted(s: &str) -> String {
    if s.contains([' ', '\'', '"', '$']) { format!("'{}'", s.replace('\'', "'\\''")) } else { s.into() }
}
