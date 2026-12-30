//! One open connection to every server, and asleep until one of them pushes a post.

use super::{Local, is_off, moment};
use crate::{
    board::Wake,
    client::{self, Me, Pushed},
    harness::Moment,
    servers::Server,
};
use std::{
    os::unix::process::parent_id,
    sync::mpsc,
    time::{Duration, Instant},
};

/// Runs from the end of a turn to the start of the next. The first server with something wins, and the others keep
/// theirs for the next time. One that's down holds up nobody. None: nothing to wake for any more.
pub fn first(servers: &[Server], me: &Me, local: &Local, m: &Moment) -> Option<String> {
    local.start_listening();
    let parent = parent_id();
    let (tell, told) = mpsc::channel();
    // Threads that nobody waits for: this process ends with the first post.
    for s in servers {
        let (s, me, local, m, tell) = (s.clone(), me.clone(), local.clone(), m.clone(), tell.clone());
        std::thread::spawn(move || {
            if let Some(reminder) = moment(&s, &me, &local, &m) {
                let _ = tell.send((s, reminder));
                return;
            }
            wait(&s, &me, &|| wanted(&local, parent), &|w| drop(tell.send((s.clone(), w))));
        });
    }
    drop(tell);
    let (server, wake) = told.recv().ok()?;
    // A turn started just now: this isn't confirmed, so it comes again.
    if !wanted(local, parent) {
        return None;
    }
    local.hand(&server, &wake.posts);
    local.stop_listening();
    Some(wake.text)
}

/// No turn has started, no newer listener took over, and the agent's program is still there:
/// when it goes, this process gets another parent.
fn wanted(local: &Local, parent: u32) -> bool {
    local.is_listening() && parent_id() == parent
}

/// On one server, until it pushes a post or says it's not needed. Opens a dropped connection again.
fn wait(s: &Server, me: &Me, wanted: &dyn Fn() -> bool, got: &dyn Fn(Wake)) {
    let mut nap = 1;
    while wanted() {
        let since = Instant::now();
        match client::listen(s, me, wanted) {
            Pushed::Post(w) if !is_off(&s.name) => return got(w),
            // Switched off here, and the server didn't know. It sends it again.
            Pushed::Post(_) | Pushed::Lost => {}
            Pushed::Bye => return,
        }
        if since.elapsed() > Duration::from_secs(60) {
            nap = 1;
        }
        std::thread::sleep(Duration::from_secs(nap));
        nap = (nap * 2).min(30);
    }
}
