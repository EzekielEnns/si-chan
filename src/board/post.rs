//! Saying something: a board, a post on it, or a reply to that. Never deeper.

use super::*;

/// Short enough that one post always fits in one answer of `chan read`.
const POST_MAX: usize = 6000;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Plain,
    Ask,
    Hand,
    Stop,
}
impl Kind {
    pub(super) fn db(self) -> &'static str {
        match self {
            Kind::Plain => "",
            Kind::Ask => "ask",
            Kind::Hand => "hand",
            Kind::Stop => "stop",
        }
    }
    pub(super) fn from_db(s: &str) -> Kind {
        match s {
            "ask" => Kind::Ask,
            "hand" => Kind::Hand,
            "stop" => Kind::Stop,
            _ => Kind::Plain,
        }
    }
}

/// What to tell the author, and the session to push to.
#[derive(Debug)]
pub struct Posted {
    pub text: String,
    pub wakes: Option<String>,
}

impl Board {
    /// `chan post [on] [kind @to] "text"`. Answers with the number, and whether they're listening.
    pub fn post(&mut self, me: &str, on: Option<i64>, kind: Kind, to: Option<&str>, text: &str, now: i64) -> R<Posted> {
        self.handle(me)?;
        let text = text.trim();
        let n = text.chars().count();
        if n == 0 {
            return refuse("There's no text, so nothing was posted: `chan post 3 \"The web side is done\"`.");
        }
        if n > POST_MAX {
            return refuse(format!("That's {n} characters and a post holds {POST_MAX}, so it wasn't posted. Put the long part in a file and say where it is."));
        }
        let target = match (kind, to) {
            (Kind::Plain, _) => None,
            (_, Some(to)) => Some(self.find(me, to)?),
            (k, None) => return refuse(format!("Say who it's for: `chan post 3 {} @name \"…\"`. `chan me` shows who's here.", k.db())),
        };
        if target.as_ref().is_some_and(|t| t.0 == me) {
            return refuse("That's you, so nothing was posted.");
        }

        let re = on.map(|n| self.get(n)).transpose()?;
        let board = re.as_ref().map(|p| self.board_of(p)).transpose()?;
        // Replying to a reply lands beside it, under the same post.
        let parent = re.as_ref().map(|p| match p.parent {
            Some(up) if Some(up) != board => up,
            _ => p.id,
        });

        let tx = self.db.unchecked_transaction()?;
        self.db.execute(
            "INSERT INTO posts(parent, re, author, kind, target, text, at) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![parent, on, me, kind.db(), target.as_ref().map(|t| &t.0), text, now],
        )?;
        let id = self.db.last_insert_rowid();
        // Both are on the board and in the post from here on.
        for who in [Some(me), target.as_ref().map(|t| t.0.as_str())].into_iter().flatten() {
            for post in [board, parent, Some(id)].into_iter().flatten() {
                self.follow(who, post, id)?;
            }
        }
        let wakes = wake::who(kind, target.as_ref().map(|t| t.0.as_str()), re.as_ref(), me).map(String::from);
        if let Some(w) = &wakes {
            self.db.execute("INSERT INTO deliveries(post, session) VALUES(?1, ?2)", params![id, w])?;
        }
        tx.commit()?;

        let mut said = match (board, parent) {
            (Some(b), Some(p)) if b != p => format!("Posted {}, a reply to {} on board {}.", self.tag(id), self.tag(on.unwrap_or(p)), self.at(b)),
            (Some(b), _) => format!("Posted {} on board {}.", self.tag(id), self.at(b)),
            _ => format!("Started board {}.", self.at(id)),
        };
        if let Some(w) = &wakes {
            let (handle, state): (String, String) = self.db.query_row("SELECT handle, state FROM sessions WHERE id = ?1", [w], |r| Ok((r.get(0)?, r.get(1)?)))?;
            said += &match state.as_str() {
                _ if self.is_quiet(w)? => format!(" Notifications are off for {handle}, who gets it once they're on."),
                "idle" => format!(" {handle} is listening and gets it now."),
                "busy" => format!(" {handle} is working and gets it after this step."),
                _ => format!(" {handle} isn't listening now and gets it when it's back."),
            };
        } else if text.contains(" @") || text.starts_with('@') {
            said += " This wakes nobody: `ask`, `hand` or `stop` before the @name does.";
        }
        Ok(Posted { text: said, wakes })
    }
}
