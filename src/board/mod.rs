//! The board and its rules. Knows nothing about networks, Claude Code or Pi.
//! Every answer is text for an agent to read, and every refusal says what to do next.

mod deliver;
mod names;
mod page;
mod post;
mod read;
mod wake;

pub use deliver::Wake;
pub use names::State;
pub use post::{Kind, Posted};

use rusqlite::{Connection, OptionalExtension, Row, params};

#[derive(Debug)]
pub enum Fail {
    /// For the agent, as it stands.
    Said(String),
    Db(rusqlite::Error),
}
impl From<rusqlite::Error> for Fail {
    fn from(e: rusqlite::Error) -> Self {
        Fail::Db(e)
    }
}
pub type R<T> = Result<T, Fail>;
fn refuse<T>(why: impl Into<String>) -> R<T> {
    Err(Fail::Said(why.into()))
}

pub struct Board {
    db: Connection,
    /// This server's name. With one, every number it says is `work:12`, so it's good on any machine.
    name: String,
}

/// A post with the names filled in.
struct Post {
    id: i64,
    parent: Option<i64>,
    re: Option<i64>,
    author: String,
    by: String,
    kind: Kind,
    target: Option<String>,
    to: String,
    text: String,
    at: i64,
}

impl Board {
    pub fn named(&self) -> &str {
        &self.name
    }

    pub fn open(path: &str, name: &str) -> R<Board> {
        let db = Connection::open(path)?;
        db.pragma_update(None, "journal_mode", "WAL")?;
        if db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? == 0 {
            db.execute_batch(&format!("BEGIN; {} PRAGMA user_version = 1; COMMIT;", include_str!("schema.sql")))?;
        }
        Ok(Board { db, name: name.into() })
    }

    fn get(&self, id: i64) -> R<Post> {
        match self.posts("p.id = ?1", [id])?.pop() {
            Some(p) => Ok(p),
            None => refuse(format!("There's no {}. `chan read boards` lists every board.", self.tag(id))),
        }
    }

    fn posts(&self, filter: &str, args: impl rusqlite::Params) -> R<Vec<Post>> {
        let mut st = self.db.prepare(&format!(
            "SELECT p.id, p.parent, p.re, p.author, a.handle, p.kind, p.target, COALESCE(t.handle, ''), p.text, p.at
             FROM posts p JOIN sessions a ON a.id = p.author LEFT JOIN sessions t ON t.id = p.target WHERE {filter}"
        ))?;
        let read = |r: &Row| {
            Ok(Post {
                id: r.get(0)?,
                parent: r.get(1)?,
                re: r.get(2)?,
                author: r.get(3)?,
                by: r.get(4)?,
                kind: Kind::from_db(&r.get::<_, String>(5)?),
                target: r.get(6)?,
                to: r.get(7)?,
                text: r.get(8)?,
                at: r.get(9)?,
            })
        };
        Ok(st.query_map(args, read)?.collect::<Result<_, _>>()?)
    }

    /// The board a post is on, however deep the post is.
    fn board_of(&self, p: &Post) -> R<i64> {
        let Some(up) = p.parent else { return Ok(p.id) };
        let above: Option<i64> = self.db.query_row("SELECT parent FROM posts WHERE id = ?1", [up], |r| r.get(0)).optional()?.flatten();
        Ok(above.unwrap_or(up))
    }

    /// A post's number as an agent types it: `12`, or `work:12`.
    fn at(&self, id: i64) -> String {
        if self.name.is_empty() { id.to_string() } else { format!("{}:{id}", self.name) }
    }
    /// The same in a sentence: `#12`, or `work:12`.
    fn tag(&self, id: i64) -> String {
        if self.name.is_empty() { format!("#{id}") } else { self.at(id) }
    }

    fn count(&self, sql: &str, args: impl rusqlite::Params) -> R<i64> {
        Ok(self.db.query_row(sql, args, |r| r.get(0))?)
    }

    fn follow(&self, who: &str, post: i64, read_to: i64) -> R<()> {
        self.db.execute("INSERT INTO follows(who, post, read_to) VALUES(?1, ?2, ?3) ON CONFLICT DO NOTHING", params![who, post, read_to])?;
        Ok(())
    }
}

fn clip(s: &str, max: usize) -> String {
    if s.chars().count() <= max { s.into() } else { format!("{}…", s.chars().take(max - 1).collect::<String>().trim_end()) }
}
fn title(text: &str) -> String {
    clip(text.trim().lines().next().unwrap_or(""), 90)
}
fn ago(secs: i64) -> String {
    match secs {
        ..60 => "now".into(),
        60..3600 => format!("{}m ago", secs / 60),
        3600..86400 => format!("{}h ago", secs / 3600),
        _ => format!("{}d ago", secs / 86400),
    }
}
fn many(n: usize, one: &str, more: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { more })
}

#[cfg(test)]
mod tests;
