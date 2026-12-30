//! The open connections: one per listening agent. Posts are pushed down them, nobody asks.

use crate::{
    board::{Board, State},
    client::wake_json,
};
use std::{
    collections::HashMap,
    io::Write,
    sync::{Arc, Condvar, Mutex, MutexGuard},
    time::Duration,
};

/// An empty line this often, so both sides notice when the connection is dead.
const STILL_HERE: i64 = 30;
/// Then it's opened anew. A machine that vanished without a word would look like it's listening for a quarter of an hour.
const RENEW: i64 = 300;

#[derive(Default)]
struct Line {
    /// Something may have come in, and: this line isn't needed any more.
    state: Mutex<(bool, bool)>,
    bell: Condvar,
}
impl Line {
    fn tell(&self, close: bool) {
        let mut s = lock(&self.state);
        *s = (true, s.1 || close);
        self.bell.notify_all();
    }
}
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Every open connection, by session. A new one from the same session replaces the old.
#[derive(Default)]
pub struct Live(Mutex<HashMap<String, Arc<Line>>>);

impl Live {
    /// Keeps the connection open and sleeps until `ring`, or until something is due: the seconds in which asks are
    /// put together, a post nobody confirmed, or `STILL_HERE`. Ends once it has pushed something.
    pub fn hold(&self, board: &Mutex<Board>, me: &str, mut out: Box<dyn Write + Send>) {
        let line = Arc::new(Line::default());
        if let Some(old) = lock(&self.0).insert(me.into(), line.clone()) {
            old.tell(true);
        }
        let _ = self.push(board, me, &line, &mut out);
        let mut all = lock(&self.0);
        if all.get(me).is_some_and(|l| Arc::ptr_eq(l, &line)) {
            all.remove(me);
        }
    }

    fn push(&self, board: &Mutex<Board>, me: &str, line: &Line, out: &mut dyn Write) -> std::io::Result<()> {
        out.write_all(b"HTTP/1.0 200 OK\r\nContent-Type: text/event-stream\r\n\r\n:\n\n")?;
        out.flush()?;
        let opened = crate::now();
        loop {
            let now = crate::now();
            // The other side opens it again right away, if there still is one. What comes in between waits.
            if now - opened >= RENEW {
                return Ok(());
            }
            let (wake, due) = {
                let mut b = lock(board);
                // A turn may have started while this waited for the board.
                if lock(&line.state).1 {
                    out.write_all(b"event: bye\n\n")?;
                    return out.flush();
                }
                // Still open, so still there.
                let _ = b.set_state(me, State::Idle, now);
                (b.take(me, true, now).unwrap_or_default(), b.due(me).unwrap_or_default())
            };
            if let Some(w) = wake {
                write!(out, "event: post\ndata: {}\n\n", wake_json(&w))?;
                return out.flush();
            }
            // Due already but held back by `chan off`: the next look is soon enough.
            let nap = due.map(|d| d - now).filter(|d| *d > 0).unwrap_or(STILL_HERE).min(STILL_HERE);
            let state = lock(&line.state);
            let (mut state, slept) = line.bell.wait_timeout_while(state, Duration::from_secs(nap as u64), |s| !s.0).unwrap_or_else(|e| e.into_inner());
            if state.1 {
                out.write_all(b"event: bye\n\n")?;
                return out.flush();
            }
            state.0 = false;
            drop(state);
            if slept.timed_out() {
                out.write_all(b":\n\n")?;
                out.flush()?;
            }
        }
    }

    /// A post for this agent was just saved: its connection wakes up now.
    pub fn ring(&self, me: &str) {
        if let Some(l) = lock(&self.0).get(me) {
            l.tell(false);
        }
    }
    pub fn ring_all(&self) {
        lock(&self.0).values().for_each(|l| l.tell(false));
    }
    pub fn close(&self, me: &str) {
        if let Some(l) = lock(&self.0).get(me) {
            l.tell(true);
        }
    }
    pub fn sessions(&self) -> Vec<String> {
        lock(&self.0).keys().cloned().collect()
    }
}
