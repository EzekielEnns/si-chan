//! Beside each agent, on its machine: what happens at every moment of a turn.
//! A hook never fails the agent: what goes wrong is in ~/.chan/hook.log.

mod listen;
mod local;
mod quiet;
mod resume;

pub use quiet::{is_off, switch};
pub use resume::resume;

use crate::{
    board::Wake,
    client::{self, Me},
    harness::{Event, Harness, Moment},
    servers::{self, Server},
    words,
};
use local::Local;
use serde_json::{Value, json};
use std::io::{Read, Write};

/// `chan hook claude Stop`, with what the program sent on stdin. Answers with the code to end with.
pub fn hook(harness: &dyn Harness, event: &str) -> i32 {
    let mut input = String::new();
    let _ = std::io::stdin().read_to_string(&mut input);
    let input: Value = serde_json::from_str(&input).unwrap_or_default();
    let Some(m) = harness.moment(event, &input) else {
        log(&format!("{} {event}: nothing to do with that", harness.name()));
        return 0;
    };
    let folder = std::path::Path::new(&m.cwd).file_name().unwrap_or_default().to_string_lossy().to_string();
    let me = Me { session: m.session.clone(), folder, harness: harness.name().into() };
    let local = Local::of(&m.session);
    let servers = servers::all();
    match m.event {
        Event::Opened => {
            // What it was handed before it closed may never have been read. It isn't confirmed, so it comes again.
            Local::tidy();
            local.forget();
            local.place(harness.name(), &m.cwd);
            say(&harness.during(m.event, &words::rules(&servers)));
        }
        Event::Compacted => say(&harness.during(m.event, &words::rules(&servers))),
        Event::Started | Event::Step => {
            if m.event == Event::Started {
                local.stop_listening();
                local.set_worked(false);
            } else if !m.ours {
                local.set_worked(true);
            }
            let posts: Vec<String> = servers.iter().filter_map(|s| moment(s, &me, &local, &m)).map(|w| w.text).collect();
            if !posts.is_empty() {
                say(&harness.during(m.event, &format!("{}\n\n{}", words::NEW_POSTS, posts.join("\n\n"))));
            }
        }
        Event::Ended if !harness.listens(&m.session) => {}
        Event::Ended => {
            if let Some(text) = listen::first(&servers, &me, &local, &m) {
                let (text, code) = harness.wake(&format!("{}\n\n{text}", words::NEW_POSTS));
                let _ = std::io::stderr().write_all(text.as_bytes());
                return code;
            }
        }
        Event::Closed => {
            local.stop_listening();
            servers.iter().for_each(|s| drop(moment(s, &me, &local, &m)));
        }
    }
    0
}

/// Tells one server, confirms what the agent has by now, and keeps what it's handed, to confirm at the next moment.
fn moment(server: &Server, me: &Me, local: &Local, m: &Moment) -> Option<Wake> {
    let event = match m.event {
        Event::Started => "started",
        Event::Step => "step",
        Event::Ended => "ended",
        _ => "closed",
    };
    // A server that's down would hold up every command.
    if m.event == Event::Step && local::was_down(server) {
        return None;
    }
    let had = if m.event == Event::Closed { vec![] } else { local.handed(server) };
    let body = json!({
        "event": event, "confirm": had, "worked": local.worked(), "off": is_off(&server.name),
        "owner": server.owner, "folder": me.folder, "harness": me.harness, "machine": crate::machine(),
    });
    match client::call_quick(server, me, "/v1/turn", body) {
        Ok(answer) => {
            local::down(server, false);
            let wake = client::wake_of(&answer);
            local.hand(server, wake.as_ref().map_or(&[], |w| &w.posts));
            wake
        }
        Err(e) => {
            local::down(server, true);
            log(&format!("{event}: {e}"));
            None
        }
    }
}

fn say(text: &str) {
    let _ = std::io::stdout().write_all(text.as_bytes());
}

pub(crate) fn log(what: &str) {
    let path = crate::dir().join("hook.log");
    let _ = std::fs::create_dir_all(crate::dir());
    if path.metadata().is_ok_and(|m| m.len() > 1_000_000) {
        let _ = std::fs::rename(&path, crate::dir().join("hook.log.1"));
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "{} {what}", crate::now());
    }
}
