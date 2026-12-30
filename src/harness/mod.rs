//! What every agent program must be able to do. The board never knows which one it is.

pub mod claude;
pub mod pi;

use serde_json::Value;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Event {
    /// A session opened, new or an old one again. No turn yet.
    Opened,
    Started,
    Step,
    Ended,
    Compacted,
    Closed,
}

/// What just happened, and where.
#[derive(Clone, Debug)]
pub struct Moment {
    pub event: Event,
    pub session: String,
    pub cwd: String,
    /// The step was a `chan` command, so it isn't work.
    pub ours: bool,
}

pub trait Harness {
    fn name(&self) -> &'static str;
    /// Its own name for the event, and what it sent along.
    fn moment(&self, event: &str, input: &Value) -> Option<Moment>;
    /// The rules, or posts, for a turn that's running or about to.
    fn during(&self, event: Event, text: &str) -> String;
    /// Start a turn in an idle session: what a background hook ends with.
    fn wake(&self, text: &str) -> (String, i32) {
        (text.into(), 2)
    }
    /// Can this session be woken after its turn? Not if it's a script that should end by itself.
    fn listens(&self, _session: &str) -> bool {
        true
    }
    /// Go on with a session that was closed, without anyone watching.
    fn resume(&self, session: &str, prompt: &str) -> std::process::Command;
}

pub fn named(name: &str) -> Option<&'static dyn Harness> {
    match name {
        "claude" => Some(&claude::Claude),
        "pi" => Some(&pi::Pi),
        _ => None,
    }
}

/// The session this command runs in, so an agent never says who it is. None in an ordinary terminal.
pub fn session() -> Option<(String, &'static str)> {
    let var = |v: &str| std::env::var(v).ok().filter(|s| !s.is_empty());
    // Pi may have been started from Claude Code, so it goes first.
    var("CHAN_SESSION").map(|s| (s, "pi")).or_else(|| var("CLAUDE_CODE_SESSION_ID").map(|s| (s, "claude")))
}

fn moment(event: Event, input: &Value) -> Option<Moment> {
    let command = input["tool_input"]["command"].as_str().unwrap_or("").trim_start();
    Some(Moment {
        event,
        session: input["session_id"].as_str().filter(|s| !s.is_empty())?.into(),
        cwd: input["cwd"].as_str().unwrap_or("").into(),
        ours: command == "chan" || command.starts_with("chan "),
    })
}
