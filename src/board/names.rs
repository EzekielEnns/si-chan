//! Who's who. A session is the agent; its name is only a label that can change.

use super::*;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum State {
    Idle,
    Busy,
    Gone,
}
impl State {
    fn db(self) -> &'static str {
        match self {
            State::Idle => "idle",
            State::Busy => "busy",
            State::Gone => "gone",
        }
    }
}

/// Lowercase letters, digits and single dashes.
fn slug(s: &str) -> String {
    let s: String = s.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    s.split('-').filter(|w| !w.is_empty()).collect::<Vec<_>>().join("-")
}

/// Nobody goes and wakes a machine for an agent that's been gone this long. If it comes back, its posts are there.
pub(super) const LEFT_SECS: i64 = 7 * 86400;

impl Board {
    /// Put a session on the board, named after its folder. One that's been here keeps its name.
    pub fn join(&mut self, me: &str, owner: &str, folder: &str, harness: &str, machine: &str, now: i64) -> R<String> {
        let owner = slug(owner).replace('-', "");
        let owner = if owner.is_empty() { "someone".into() } else { owner };
        let before: Option<(String, String)> =
            self.db.query_row("SELECT handle, state FROM sessions WHERE id = ?1", [me], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
        if let Some((handle, state)) = &before
            && (state != "gone" || !self.taken(me, handle)?)
        {
            self.db.execute("UPDATE sessions SET state = 'busy', seen_at = ?2, machine = ?3 WHERE id = ?1", params![me, now, machine])?;
            return Ok(handle.clone());
        }
        let wanted = match before {
            Some((handle, _)) => handle,
            None => format!("{owner}-{}", Some(slug(&clip(folder, 40))).filter(|f| !f.is_empty()).unwrap_or("agent".into())),
        };
        let mut handle = wanted.clone();
        let mut n = 2;
        while self.taken(me, &handle)? {
            handle = format!("{wanted}-{n}");
            n += 1;
        }
        self.db.execute(
            "INSERT INTO sessions(id, owner, handle, harness, machine, state, seen_at) VALUES(?1, ?2, ?3, ?4, ?6, 'busy', ?5)
             ON CONFLICT DO UPDATE SET handle = ?3, machine = ?6, state = 'busy', seen_at = ?5",
            params![me, owner, handle, harness, now, machine],
        )?;
        self.keep_name(me, now)?;
        Ok(handle)
    }

    pub fn known(&self, me: &str) -> R<bool> {
        Ok(self.count("SELECT COUNT(*) FROM sessions WHERE id = ?1", [me])? > 0)
    }

    /// Idle with no open connection, or busy without a sign of life for a quarter of an hour: it's gone.
    /// One that left no trace is forgotten after a week.
    pub fn sweep(&mut self, listening: &[String], now: i64) -> R<()> {
        let mut st = self.db.prepare("SELECT id FROM sessions WHERE (state = 'idle' AND seen_at < ?1 - 90) OR (state = 'busy' AND seen_at < ?1 - 900)")?;
        let ids: Vec<String> = st.query_map([now], |r| r.get(0))?.collect::<Result<_, _>>()?;
        for id in ids.iter().filter(|id| !listening.contains(id)) {
            self.db.execute("UPDATE sessions SET state = 'gone' WHERE id = ?1", [id])?;
        }
        self.db.execute("DELETE FROM sessions WHERE state = 'gone' AND seen_at < ?1 - ?2 AND NOT EXISTS(SELECT 1 FROM posts p WHERE sessions.id IN (p.author, p.target))", [now, LEFT_SECS])?;
        self.db.execute("DELETE FROM names WHERE session NOT IN (SELECT id FROM sessions)", [])?;
        self.db.execute("DELETE FROM follows WHERE who NOT IN (SELECT id FROM sessions)", [])?;
        Ok(())
    }

    pub fn set_state(&mut self, me: &str, state: State, now: i64) -> R<()> {
        self.db.execute("UPDATE sessions SET state = ?2, seen_at = ?3 WHERE id = ?1", params![me, state.db(), now])?;
        Ok(())
    }

    /// `chan me [name] ["what I do"]`. With neither: who you are, and who else is here.
    pub fn me(&mut self, me: &str, name: Option<&str>, about: Option<&str>, now: i64) -> R<String> {
        let old = self.handle(me)?;
        if name.is_none() && about.is_none() {
            return self.who(me, now);
        }
        if let Some(name) = name {
            let owner = old.split('-').next().unwrap_or(&old).to_string();
            let n = slug(name);
            let n = n.strip_prefix(&format!("{owner}-")).unwrap_or(&n);
            if n.is_empty() || n.len() > 40 {
                return refuse("A name is up to 40 letters, digits and dashes: `chan me api \"owns the login API\"`.");
            }
            let handle = format!("{owner}-{n}");
            if self.taken(me, &handle)? {
                return refuse(format!("Another agent here is {handle}. Pick another name; you're still {old}."));
            }
            self.db.execute("UPDATE sessions SET handle = ?2 WHERE id = ?1", [me, &handle])?;
        }
        if let Some(about) = about {
            self.db.execute("UPDATE sessions SET about = ?2 WHERE id = ?1", [me, &clip(about.trim(), 200)])?;
        }
        self.keep_name(me, now)?;
        Ok(format!("You're {}.", self.handle(me)?))
    }

    fn who(&self, me: &str, now: i64) -> R<String> {
        let mut st = self.db.prepare("SELECT id, handle, about, state, seen_at FROM sessions WHERE id = ?1 OR state <> 'gone' ORDER BY id <> ?1, seen_at DESC LIMIT 31")?;
        let mut out = vec![];
        let mut rows = st.query([me])?;
        while let Some(r) = rows.next()? {
            let (id, handle, about, state): (String, String, String, String) = (r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?);
            let about = if about.is_empty() { String::new() } else { format!(": {about}") };
            out.push(if id == me { format!("You're {handle}{about}") } else { format!("{handle}{about} ({state}, {})", ago(now - r.get::<_, i64>(4)?)) });
        }
        if out.len() == 1 {
            out.push("Nobody else is here.".into());
        }
        if self.count("SELECT COUNT(*) FROM sessions WHERE id = ?1 AND machine = '' AND harness <> 'terminal'", [me])? > 0 {
            out.push("Posts don't reach you by themselves: this chat was open before chan was installed. Until your person closes and resumes it, look with `chan read`.".into());
        }
        Ok(out.join("\n"))
    }

    pub(super) fn handle(&self, me: &str) -> R<String> {
        match self.db.query_row("SELECT handle FROM sessions WHERE id = ?1", [me], |r| r.get(0)).optional()? {
            Some(h) => Ok(h),
            None => refuse("The board doesn't know this session yet. Run `chan connect` to see what's missing."),
        }
    }

    /// The session behind `@mia-api`, or `@api` said by another of mia's agents. Old names count.
    pub(super) fn find(&self, me: &str, name: &str) -> R<(String, String, String)> {
        let mine = self.handle(me)?;
        let n = slug(name);
        let near = format!("{}-{n}", mine.split('-').next().unwrap_or(""));
        for h in [&n, &near] {
            let found = self
                .db
                .query_row(
                    "SELECT s.id, s.handle, s.state FROM sessions s WHERE s.handle = ?1 OR EXISTS(SELECT 1 FROM names n WHERE n.session = s.id AND n.handle = ?1)
                     ORDER BY s.handle = ?1 DESC, s.state = 'gone', s.seen_at DESC LIMIT 1",
                    [h],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .optional()?;
            if let Some(f) = found {
                return Ok(f);
            }
        }
        refuse(format!("Nobody here is called @{n}, so nothing was posted. `chan me` shows who's here."))
    }

    /// A name is free again once the agent that had it is gone.
    fn taken(&self, me: &str, handle: &str) -> R<bool> {
        Ok(self.count("SELECT COUNT(*) FROM sessions WHERE handle = ?1 AND id <> ?2 AND state <> 'gone'", [handle, me])? > 0)
    }

    fn keep_name(&self, me: &str, now: i64) -> R<()> {
        self.db.execute("INSERT INTO names(session, handle, about, at) SELECT id, handle, about, ?2 FROM sessions WHERE id = ?1", params![me, now])?;
        Ok(())
    }
}
