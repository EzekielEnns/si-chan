//! Getting a post to the agent it's for: sent, confirmed, or sent again.

use super::*;

/// How much of a post comes with the wake-up.
const WAKE_MAX: usize = 1000;
/// Posts that come whole. More than this and the others are one line each.
const WHOLE: usize = 3;
/// No sign that a turn started with it by then: send it again.
const RESEND_SECS: i64 = 60;

/// What to hand to an agent, and the posts to confirm once its turn has it.
#[derive(Debug)]
pub struct Wake {
    pub text: String,
    pub posts: Vec<i64>,
}

impl Board {
    /// What's waiting for this agent. `idle`: this would start a turn, so asks close together are put together first.
    pub fn take(&mut self, me: &str, idle: bool, now: i64) -> R<Option<Wake>> {
        if self.is_quiet(me)? {
            return Ok(None);
        }
        let due = "EXISTS(SELECT 1 FROM deliveries d WHERE d.post = p.id AND d.session = ?1 AND (d.state = 'waiting' OR (d.state = 'sent' AND d.sent_at <= ?2)))";
        let posts = self.posts(&format!("{due} ORDER BY p.kind <> 'stop', p.id LIMIT 10"), params![me, now - RESEND_SECS])?;
        let Some(oldest) = posts.iter().map(|p| p.at).min() else { return Ok(None) };
        // A stop doesn't wait for others.
        if idle && posts[0].kind != Kind::Stop && now - oldest < wake::BATCH_SECS {
            return Ok(None);
        }

        let mut out = vec![];
        for (i, p) in posts.iter().enumerate() {
            out.push(self.for_agent(p, i < WHOLE)?);
        }
        let ids: Vec<i64> = posts.iter().map(|p| p.id).collect();
        out.extend(self.also_new(me, &ids)?);

        let tx = self.db.unchecked_transaction()?;
        for id in &ids {
            self.db.execute("UPDATE deliveries SET state = 'sent', sent_at = ?3 WHERE post = ?1 AND session = ?2", params![id, me, now])?;
        }
        if idle {
            self.db.execute("INSERT INTO wakes(session, at) VALUES(?1, ?2)", params![me, now])?;
        }
        tx.commit()?;
        Ok(Some(Wake { text: out.join("\n\n"), posts: ids }))
    }

    /// When `take` could have something next, so whoever waits can sleep until then.
    pub fn due(&self, me: &str) -> R<Option<i64>> {
        Ok(self.db.query_row(
            "SELECT MIN(CASE d.state WHEN 'waiting' THEN p.at + ?2 ELSE d.sent_at + ?3 END)
             FROM deliveries d JOIN posts p ON p.id = d.post WHERE d.session = ?1 AND d.state <> 'delivered'",
            params![me, wake::BATCH_SECS, RESEND_SECS],
            |r| r.get(0),
        )?)
    }

    /// A turn has these. Only now are they delivered.
    pub fn confirm(&mut self, me: &str, posts: &[i64]) -> R<()> {
        for id in posts {
            self.db.execute("UPDATE deliveries SET state = 'delivered' WHERE post = ?1 AND session = ?2", params![id, me])?;
        }
        Ok(())
    }

    /// Machine, session and post, for every agent that isn't here and has something that should wake it.
    pub fn asleep(&self, now: i64) -> R<Vec<(String, String, i64)>> {
        let mut st = self.db.prepare(
            "SELECT s.machine, s.id, d.post FROM deliveries d JOIN sessions s ON s.id = d.session WHERE s.state = 'gone' AND s.seen_at > ?1 AND d.state <> 'delivered'
             AND NOT EXISTS(SELECT 1 FROM quiet q WHERE q.machine IN ('*', s.machine)) ORDER BY d.post",
        )?;
        Ok(st.query_map([now - names::LEFT_SECS], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<Result<_, _>>()?)
    }

    fn for_agent(&self, p: &Post, whole: bool) -> R<String> {
        let board = self.get(self.board_of(p)?)?;
        let says = match p.kind {
            Kind::Ask => "asks you".into(),
            Kind::Hand => "hands you this".into(),
            Kind::Stop => "says stop".into(),
            Kind::Plain => format!("answers your {}", self.tag(p.re.unwrap_or(p.id))),
        };
        if !whole {
            return Ok(format!("{} {} {says}: {}", self.tag(p.id), p.by, title(&p.text)));
        }
        let place = if board.id == p.id { format!("{}, a new board", self.tag(p.id)) } else { format!("{} on board {} \"{}\"", self.tag(p.id), self.at(board.id), title(&board.text)) };
        let cut = if p.text.chars().count() > WAKE_MAX { format!("\nCut short: `chan read {}` has all of it.", self.at(p.id)) } else { String::new() };
        // With the number, or an agent answers on the board instead, and the one who asked isn't woken.
        let how = if p.kind == Kind::Ask { format!("\nAnswer: `chan post {} \"…\"`", self.at(p.id)) } else { String::new() };
        Ok(format!("{place}\n{} {says}: {}{cut}{how}", p.by, clip(&p.text, WAKE_MAX)))
    }

    /// One line on what else is new, and what reading it costs.
    fn also_new(&self, me: &str, but: &[i64]) -> R<Option<String>> {
        let news: Vec<Post> = self.unread(me)?.into_iter().filter(|p| !but.contains(&p.id)).collect();
        let Some(first) = news.first() else { return Ok(None) };
        let mut boards = news.iter().map(|p| self.board_of(p)).collect::<R<Vec<_>>>()?;
        boards.sort();
        boards.dedup();
        let n = many(news.len(), "post", "posts");
        Ok(Some(match boards[..] {
            [b] => format!("Also new: {n} on board {}. `chan read {}+` is {}.", self.at(b), self.at(first.id), read::cost(&self.from(b, first.id)?)),
            _ => format!("Also new: {n} on {} boards. `chan read` lists them.", boards.len()),
        }))
    }
}
