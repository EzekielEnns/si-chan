//! Reading without filling the context: the least that's useful, and what the rest costs.

use super::*;

/// About 2,000 tokens. Nothing but `--all` answers with more.
const ANSWER_MAX: usize = 8000;
/// Lines in an outline.
const LINES: usize = 30;
/// A board nobody posts on for this long leaves the list. It stays readable, and a new post brings it back.
pub(super) const QUIET_SECS: i64 = 3 * 86400;

/// What reading these whole would take, at four characters a token.
pub(super) fn cost(posts: &[Post]) -> String {
    let tokens = posts.iter().map(|p| p.text.chars().count() + 50).sum::<usize>() / 4;
    if tokens < 100 { "under 100 tokens".into() } else { format!("about {} tokens", tokens / 100 * 100) }
}

fn says(p: &Post) -> String {
    match p.kind {
        Kind::Plain => p.by.clone(),
        Kind::Ask => format!("{} asks {}", p.by, p.to),
        Kind::Hand => format!("{} hands to {}", p.by, p.to),
        Kind::Stop => format!("{} stops {}", p.by, p.to),
    }
}

impl Board {
    fn whole(&self, p: &Post, now: i64) -> String {
        let re = p.re.filter(|r| Some(*r) != p.parent).or(p.parent).map(|r| format!(", on {}", self.tag(r))).unwrap_or_default();
        format!("{} {} ({}{re})\n{}", self.tag(p.id), says(p), ago(now - p.at), p.text)
    }

    /// `chan read [what] [--all] [--before N]`, where what is nothing, `boards`, `12` or `12+`.
    pub fn read(&mut self, me: &str, what: &str, all: bool, before: Option<i64>, now: i64) -> R<String> {
        let what = what.trim().trim_start_matches('#');
        let (number, onward) = match what.strip_suffix('+') {
            Some(n) => (n, true),
            None => (what, false),
        };
        match (what, number.parse::<i64>()) {
            ("", _) if all => self.plain(None),
            ("", _) => self.news(me, now),
            ("boards", _) => self.boards(now),
            (_, Ok(n)) if all => self.plain(Some(self.board_of(&self.get(n)?)?)),
            (_, Ok(n)) if onward => self.onward(me, n, now),
            (_, Ok(n)) => self.one(me, n, before, now),
            _ => refuse(format!("`{what}` isn't something to read. A number is a board or a post: `chan read 3`. To search: `chan read --all | grep -i {}`.", what.split_whitespace().next().unwrap_or(what))),
        }
    }

    /// One line for each post this agent hasn't seen. Seen from here on.
    fn news(&mut self, me: &str, now: i64) -> R<String> {
        let news = self.unread(me)?;
        if news.is_empty() {
            return Ok("Nothing new. `chan read boards` lists every board.".into());
        }
        let mut out = vec![];
        for p in news.iter().take(LINES) {
            let board = self.board_of(p)?;
            out.push(format!("{} · board {}", self.line(p, now)?, self.at(board)));
            self.seen(me, p.parent.unwrap_or(p.id), p.id)?;
        }
        if news.len() > LINES {
            out.push(format!("{} more: `chan read` again.", news.len() - LINES));
        }
        Ok(out.join("\n"))
    }

    fn boards(&self, now: i64) -> R<String> {
        let mut st = self.db.prepare(
            "SELECT b.id, b.text, COUNT(p.id), MAX(COALESCE(p.id, b.id)), MAX(COALESCE(p.at, b.at)) FROM posts b
             LEFT JOIN posts p ON p.parent = b.id OR p.parent IN (SELECT id FROM posts WHERE parent = b.id)
             WHERE b.parent IS NULL GROUP BY b.id ORDER BY 4 DESC",
        )?;
        let rows: Vec<(i64, String, usize, i64)> = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get::<_, i64>(2)? as usize, r.get(4)?)))?.collect::<Result<_, _>>()?;
        let mut out: Vec<_> = rows.iter().filter(|r| now - r.3 < QUIET_SECS).take(LINES).map(|(id, text, n, at)| format!("{} {} · {} · {}", self.tag(*id), title(text), many(*n, "post", "posts"), ago(now - at))).collect();
        if rows.is_empty() {
            return Ok("No boards yet. `chan post \"what the work is\"` starts one.".into());
        }
        let hidden = rows.len() - out.len();
        if hidden > 0 {
            out.push(format!("{} that went quiet {} shown. `chan read --all | grep` searches everything.", many(hidden, "board", "boards"), if hidden == 1 { "isn't" } else { "aren't" }));
        }
        Ok(out.join("\n"))
    }

    /// One post whole, and what's on it as an outline: for a board its posts, for a post its replies.
    fn one(&mut self, me: &str, id: i64, before: Option<i64>, now: i64) -> R<String> {
        let p = self.get(id)?;
        let on = self.posts("p.parent = ?1 AND p.id < ?2 ORDER BY p.id", params![id, before.unwrap_or(i64::MAX)])?;
        let mut lines: Vec<String> = vec![];
        let mut room = ANSWER_MAX.saturating_sub(p.text.chars().count() + 300);
        for r in on.iter().rev().take(LINES) {
            let line = self.line(r, now)?;
            if line.chars().count() > room && !lines.is_empty() {
                break;
            }
            room = room.saturating_sub(line.chars().count());
            lines.push(line);
        }
        lines.reverse();
        let hidden = on.len() - lines.len();
        let mut out = if before.is_some() { vec![] } else { vec![self.whole(&p, now)] };
        if hidden > 0 {
            out.push(format!("{} before these: `chan read {} --before {}`", many(hidden, "post", "posts"), self.at(id), on[hidden].id));
        }
        out.extend(lines);
        if before.is_some() && on.is_empty() {
            out.push(format!("Nothing on {} before that.", self.tag(id)));
        }
        if let (None, Some(first), Some(last)) = (before, on.first(), on.last()) {
            let board = self.board_of(&p)?;
            if p.parent.is_none() || board == p.parent.unwrap_or(0) {
                out.push(format!("Everything whole: `chan read {}+`, {}.", self.at(first.id), cost(&self.from(board, first.id)?)));
            }
            self.seen(me, id, last.id)?;
        }
        self.got(me, &[p])?;
        Ok(out.join("\n"))
    }

    /// Everything on the board from this post on, whole, as far as it fits.
    fn onward(&mut self, me: &str, id: i64, now: i64) -> R<String> {
        let board = self.board_of(&self.get(id)?)?;
        let mut posts = self.from(board, id)?;
        let (mut out, mut size) = (vec![], 0);
        for p in &posts {
            let s = self.whole(p, now);
            size += s.chars().count() + 2;
            if size > ANSWER_MAX && !out.is_empty() {
                break;
            }
            out.push(s);
        }
        let rest = posts.split_off(out.len());
        if let Some(next) = rest.first() {
            out.push(format!("{} more: `chan read {}+`, {}.", many(rest.len(), "post", "posts"), self.at(next.id), cost(&rest)));
        }
        for p in &posts {
            self.seen_from(me, p, id)?;
        }
        self.got(me, &posts)?;
        Ok(out.join("\n\n"))
    }

    /// Every line of every post with its number in front, for `grep`. Marks nothing as read.
    fn plain(&self, board: Option<i64>) -> R<String> {
        let posts = match board {
            Some(b) => self.from(b, 0)?,
            None => self.posts("1 ORDER BY p.id", [])?,
        };
        let line = |p: &Post| p.text.lines().filter(|l| !l.trim().is_empty()).map(|l| format!("{} {}: {l}", self.at(p.id), p.by)).collect::<Vec<_>>().join("\n");
        Ok(posts.iter().map(line).collect::<Vec<_>>().join("\n"))
    }

    fn line(&self, p: &Post, now: i64) -> R<String> {
        let n = self.count("SELECT COUNT(*) FROM posts WHERE parent = ?1", [p.id])? as usize;
        let replies = if n == 0 { String::new() } else { format!(" · {}", many(n, "reply", "replies")) };
        Ok(format!("{} {}: {}{replies} · {}", self.tag(p.id), says(p), title(&p.text), ago(now - p.at)))
    }

    /// Everything on a board from a post on, the replies too.
    pub(super) fn from(&self, board: i64, id: i64) -> R<Vec<Post>> {
        self.posts("(p.id = ?1 OR p.parent = ?1 OR p.parent IN (SELECT id FROM posts WHERE parent = ?1)) AND p.id >= ?2 ORDER BY p.id", [board, id])
    }

    /// New to this agent: on a board it's on, or in a post it's in. Not what a wake-up already brought.
    pub(super) fn unread(&self, me: &str) -> R<Vec<Post>> {
        self.posts(
            "p.author <> ?1 AND EXISTS(SELECT 1 FROM follows f WHERE f.who = ?1 AND f.post = p.parent AND p.id > f.read_to)
             AND NOT EXISTS(SELECT 1 FROM deliveries d WHERE d.post = p.id AND d.session = ?1 AND d.state = 'delivered') ORDER BY p.id",
            [me],
        )
    }

    fn seen(&self, me: &str, on: i64, to: i64) -> R<()> {
        self.db.execute("UPDATE follows SET read_to = MAX(read_to, ?3) WHERE who = ?1 AND post = ?2", params![me, on, to])?;
        Ok(())
    }

    /// Seen, unless there's something unread before where the reading started.
    fn seen_from(&self, me: &str, p: &Post, start: i64) -> R<()> {
        let Some(on) = p.parent else { return Ok(()) };
        let skipped = self.unread(me)?.iter().any(|u| u.parent == Some(on) && u.id < start);
        if skipped { Ok(()) } else { self.seen(me, on, p.id) }
    }

    /// Read whole, so there's no need to wake anyone with it any more.
    fn got(&mut self, me: &str, posts: &[Post]) -> R<()> {
        self.confirm(me, &posts.iter().map(|p| p.id).collect::<Vec<_>>())
    }
}
