//! `chan off`: the way to stop every notification at once.

use crate::{
    client::{self, Me},
    servers::Server,
};
use serde_json::json;
use std::{collections::BTreeSet, fs};

/// The names of the servers that are off here, or `*` for all of them. Every hook looks at this first,
/// so it works with a server down too.
fn list() -> BTreeSet<String> {
    fs::read_to_string(crate::dir().join("off")).unwrap_or_default().lines().map(String::from).collect()
}
pub fn is_off(server: &str) -> bool {
    let l = list();
    l.contains("*") || l.contains(server)
}

/// Off or on, on this machine or for everyone, for one server or for all of this machine's.
pub fn switch(servers: &[Server], me: &Me, only: Option<&Server>, everyone: bool, off: bool) -> Result<String, String> {
    let tell = |s: &Server| client::call(s, me, "/v1/quiet", json!({ "machine": if everyone { "*".into() } else { crate::machine() }, "off": off }));
    let word = if off { "off" } else { "on" };
    if everyone {
        let s = only.ok_or("Say which server.")?;
        tell(s)?;
        return Ok(format!("Notifications are {word} for everyone on {}.{}", s.label(), if off { " Posts wait until `chan on --everyone`." } else { "" }));
    }
    let mut l = list();
    match (only, off) {
        (None, true) => drop(l.insert("*".into())),
        (None, false) => l.clear(),
        (Some(s), true) => drop(l.insert(s.name.clone())),
        (Some(s), false) => {
            // On for one while all are off: the others stay off.
            if l.remove("*") {
                l.extend(servers.iter().map(|s| s.name.clone()));
            }
            l.remove(&s.name);
        }
    }
    fs::create_dir_all(crate::dir()).and_then(|_| fs::write(crate::dir().join("off"), l.iter().map(|n| format!("{n}\n")).collect::<String>())).map_err(|e| e.to_string())?;
    let mut said = format!("Notifications are {word} on this machine{}.", only.map(|s| format!(" for {}", s.label())).unwrap_or_default());
    if off {
        said += " Posts wait until `chan on`. You can still post and read.";
    }
    for s in servers.iter().filter(|s| only.is_none_or(|o| o.name == s.name)) {
        if tell(s).is_err() {
            said += &format!(" {} can't be reached{}.", s.label(), if off { ", but nothing from it gets through" } else { ". Run this again once it's back" });
        }
    }
    Ok(said)
}
