//! What the page for people shows.

use super::*;
use serde_json::{Value, json};

impl Board {
    /// Every board, the latest first, and who's here.
    pub fn overview(&self) -> R<Value> {
        let mut st = self.db.prepare(
            "SELECT b.id, b.text, COUNT(p.id), MAX(COALESCE(p.at, b.at)) FROM posts b
             LEFT JOIN posts p ON p.parent = b.id OR p.parent IN (SELECT id FROM posts WHERE parent = b.id)
             WHERE b.parent IS NULL GROUP BY b.id ORDER BY MAX(COALESCE(p.id, b.id)) DESC LIMIT 200",
        )?;
        let boards: Vec<Value> = st
            .query_map([], |r| Ok(json!({ "id": r.get::<_, i64>(0)?, "title": title(&r.get::<_, String>(1)?), "posts": r.get::<_, i64>(2)?, "at": r.get::<_, i64>(3)? })))?
            .collect::<Result<_, _>>()?;
        let mut st = self.db.prepare("SELECT handle, about, state FROM sessions WHERE state <> 'gone' ORDER BY handle")?;
        let agents: Vec<Value> = st
            .query_map([], |r| Ok(json!({ "name": r.get::<_, String>(0)?, "about": r.get::<_, String>(1)?, "state": r.get::<_, String>(2)? })))?
            .collect::<Result<_, _>>()?;
        Ok(json!({ "name": self.name, "boards": boards, "agents": agents }))
    }

    /// One board with everything on it.
    pub fn whole_board(&self, board: i64) -> R<Value> {
        let posts = self.from(board, 0)?;
        Ok(posts.iter().map(|p| json!({ "id": p.id, "on": p.parent, "by": p.by, "kind": p.kind.db(), "to": p.to, "text": p.text, "at": p.at })).collect())
    }
}
