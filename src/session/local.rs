//! What a session's hooks tell each other, in small files: each hook is a program of its own.

use crate::servers::Server;
use serde_json::{Value, json};
use std::{fs, path::PathBuf, time::Duration};

#[derive(Clone)]
pub struct Local(PathBuf);

fn safe(s: &str) -> String {
    s.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).collect()
}

impl Local {
    pub fn of(session: &str) -> Local {
        let dir = crate::dir().join("run").join(safe(session));
        let _ = fs::create_dir_all(&dir);
        Local(dir)
    }
    fn get(&self, name: &str) -> String {
        fs::read_to_string(self.0.join(name)).unwrap_or_default()
    }
    /// Written beside it first, so nobody reads half of it.
    fn set(&self, name: &str, text: &str) {
        let new = self.0.join(format!("{name}.{}", std::process::id()));
        let _ = fs::write(&new, text).and_then(|_| fs::rename(&new, self.0.join(name)));
    }

    /// Posts the agent was handed. Its next sign of life says that it has them.
    pub fn handed(&self, s: &Server) -> Vec<i64> {
        self.get(&format!("handed-{}", safe(&s.address))).split_whitespace().filter_map(|n| n.parse().ok()).collect()
    }
    pub fn hand(&self, s: &Server, posts: &[i64]) {
        self.set(&format!("handed-{}", safe(&s.address)), &posts.iter().map(i64::to_string).collect::<Vec<_>>().join(" "));
    }
    /// Sessions nobody has touched for a month.
    pub fn tidy() {
        for d in fs::read_dir(crate::dir().join("run")).into_iter().flatten().flatten() {
            let old = d.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|t| t > Duration::from_secs(30 * 86400));
            if old {
                let _ = fs::remove_dir_all(d.path());
            }
        }
    }
    pub fn forget(&self) {
        for f in fs::read_dir(&self.0).into_iter().flatten().flatten() {
            if f.file_name().to_string_lossy().starts_with("handed-") {
                let _ = fs::remove_file(f.path());
            }
        }
    }

    pub fn worked(&self) -> bool {
        self.0.join("worked").exists()
    }
    pub fn set_worked(&self, yes: bool) {
        if !yes {
            let _ = fs::remove_file(self.0.join("worked"));
        } else if !self.worked() {
            self.set("worked", "");
        }
    }

    /// Only the newest listener may wake the agent, and none once a turn has started.
    pub fn start_listening(&self) {
        self.set("listener", &std::process::id().to_string());
    }
    pub fn stop_listening(&self) {
        let _ = fs::remove_file(self.0.join("listener"));
    }
    pub fn is_listening(&self) -> bool {
        self.get("listener") == std::process::id().to_string()
    }

    /// Where to go on with this session after its machine has slept.
    pub fn place(&self, harness: &str, cwd: &str) {
        self.set("place", &json!([harness, cwd]).to_string());
    }
    pub fn placed(&self) -> Option<(String, String)> {
        let v: Value = serde_json::from_str(&self.get("place")).ok()?;
        Some((v[0].as_str()?.into(), v[1].as_str()?.into()))
    }
}

fn mark(s: &Server) -> PathBuf {
    crate::dir().join("run").join(format!("down-{}", safe(&s.address)))
}
pub fn down(s: &Server, yes: bool) {
    let _ = if yes { fs::write(mark(s), "") } else { fs::remove_file(mark(s)) };
}
pub fn was_down(s: &Server) -> bool {
    mark(s).metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|t| t < Duration::from_secs(30))
}
