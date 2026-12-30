//! After a box has slept, its chats are closed. This goes on with the ones that have a post waiting.

use super::local::Local;
use crate::{
    client::{self, Me},
    harness,
    servers::Server,
};
use serde_json::json;
use std::{collections::BTreeSet, fs, process::Stdio};

/// Its hooks hand it the posts. A Claude Code chat then stays and listens, until its person opens it again,
/// so this only ends when they all have: run it in the background.
pub fn resume(servers: &[Server], me: &Me) -> Result<String, String> {
    let mut sessions = BTreeSet::new();
    for s in servers {
        match client::call(s, me, "/v1/asleep", json!({ "machine": crate::machine() })) {
            Ok(a) => sessions.extend(serde_json::from_str::<Vec<String>>(&a).unwrap_or_default()),
            Err(e) => super::log(&format!("resume: {e}")),
        }
    }
    let mut running = vec![];
    for id in &sessions {
        let Some((name, cwd)) = Local::of(id).placed() else { continue };
        let Some(h) = harness::named(&name) else { continue };
        let log = fs::OpenOptions::new().create(true).append(true).open(crate::dir().join("resume.log")).map_err(|e| e.to_string())?;
        let started = h
            .resume(id, "Posts came in on chan while this machine was asleep. They're with this message.")
            .current_dir(&cwd)
            .stdin(Stdio::null())
            .stdout(log.try_clone().map_err(|e| e.to_string())?)
            .stderr(log)
            .spawn();
        match started {
            Ok(c) => running.push((id, c)),
            Err(e) => super::log(&format!("resume {id}: {e}")),
        }
    }
    let n = running.len();
    let mut failed = 0;
    for (id, mut c) in running {
        if !c.wait().is_ok_and(|s| s.success()) {
            failed += 1;
            super::log(&format!("resume {id}: it didn't finish, see resume.log. Is this machine signed in to {id}'s program?"));
        }
    }
    Ok(match (n, failed) {
        (0, _) => "No chat here has a post waiting.".into(),
        (n, 0) => format!("Went on with {n} of this machine's chats."),
        (n, f) => format!("Went on with {n} of this machine's chats, and {f} didn't finish. Why is in {}.", crate::dir().join("resume.log").display()),
    })
}
