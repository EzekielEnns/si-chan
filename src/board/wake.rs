//! Does this wake anyone, and was it worth it?

use super::*;

/// Asks this close together arrive as one.
pub(super) const BATCH_SECS: i64 = 3;

/// Who a post wakes: the one it's for, or the one who asked or handed over what it answers.
pub(super) fn who<'a>(kind: Kind, target: Option<&'a str>, re: Option<&'a Post>, me: &str) -> Option<&'a str> {
    match (kind, re) {
        (Kind::Plain, Some(q)) if [Kind::Ask, Kind::Hand].contains(&q.kind) && q.target.as_deref() == Some(me) => Some(&q.author),
        (Kind::Plain, _) => None,
        _ => target,
    }
}

impl Board {
    /// `chan off` and `chan on`: for one machine, or `*` for everyone here. Nothing is lost, it waits.
    pub fn quiet(&mut self, machine: &str, off: bool) -> R<()> {
        let sql = if off { "INSERT INTO quiet(machine) VALUES(?1) ON CONFLICT DO NOTHING" } else { "DELETE FROM quiet WHERE machine = ?1" };
        self.db.execute(sql, [machine])?;
        Ok(())
    }
    pub(super) fn is_quiet(&self, session: &str) -> R<bool> {
        Ok(self.count("SELECT COUNT(*) FROM quiet WHERE machine = '*' OR machine = (SELECT machine FROM sessions WHERE id = ?1)", [session])? > 0)
    }

    /// The turn ended. Notes what the wake-up led to, and answers with a reminder, once,
    /// if a question this agent has seen is still open.
    pub fn ended(&mut self, me: &str, worked: bool, now: i64) -> R<Option<String>> {
        self.db.execute(
            "UPDATE wakes SET result = CASE WHEN EXISTS(SELECT 1 FROM posts p WHERE p.author = ?1 AND p.at >= wakes.at) THEN 'replied' ELSE ?2 END
             WHERE session = ?1 AND result IS NULL",
            [me, if worked { "worked" } else { "nothing" }],
        )?;
        self.set_state(me, State::Idle, now)?;
        if self.is_quiet(me)? {
            return Ok(None);
        }
        let open = self.posts(
            "p.kind = 'ask' AND p.target = ?1
             AND EXISTS(SELECT 1 FROM deliveries d WHERE d.post = p.id AND d.session = ?1 AND d.state = 'delivered' AND d.reminded = 0)
             AND NOT EXISTS(SELECT 1 FROM posts a WHERE a.author = ?1 AND a.re = p.id) ORDER BY p.id LIMIT 5",
            [me],
        )?;
        for p in &open {
            self.db.execute("UPDATE deliveries SET reminded = 1 WHERE post = ?1 AND session = ?2", params![p.id, me])?;
        }
        let lines: Vec<_> = open.iter().map(|p| format!("{} still waits for your answer to {}: {}\n`chan post {} \"…\"` answers it.", p.by, self.tag(p.id), title(&p.text), self.at(p.id))).collect();
        Ok(if lines.is_empty() { None } else { Some(lines.join("\n")) })
    }
}
