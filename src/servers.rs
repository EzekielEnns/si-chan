//! The list of servers this machine knows, and which one a number means.

use crate::client;
use std::{fs, path::PathBuf};

/// One line in `~/.chan/servers`: `work board:7400 mia The team's agents`. No name is a dash.
#[derive(Clone, Debug, PartialEq)]
pub struct Server {
    /// Said by the server itself, so `work:12` means the same on every machine. Can be empty.
    pub name: String,
    pub address: String,
    /// The first part of this machine's agents' names there.
    pub owner: String,
    pub about: String,
}
impl Server {
    /// For a sentence: its name, or else its address.
    pub fn label(&self) -> &str {
        if self.name.is_empty() { &self.address } else { &self.name }
    }
}

fn file() -> PathBuf {
    crate::dir().join("servers")
}
fn login() -> String {
    std::env::var("USER").or_else(|_| std::env::var("LOGNAME")).unwrap_or("someone".into())
}

/// The list. Empty means the one on this machine.
pub fn all() -> Vec<Server> {
    let list = saved();
    if list.is_empty() { vec![Server { name: String::new(), address: "localhost:7400".into(), owner: login(), about: String::new() }] } else { list }
}
fn saved() -> Vec<Server> {
    let read = |l: &str| {
        let mut w = l.splitn(4, ' ');
        let name = w.next().filter(|n| !n.is_empty())?;
        Some(Server { name: if name == "-" { "" } else { name }.into(), address: w.next()?.into(), owner: w.next()?.into(), about: w.next().unwrap_or("").into() })
    };
    fs::read_to_string(file()).unwrap_or_default().lines().filter_map(read).collect()
}
fn save(list: &[Server]) -> Result<(), String> {
    let line = |s: &Server| format!("{} {} {} {}", if s.name.is_empty() { "-" } else { &s.name }, s.address, s.owner, s.about).trim_end().to_string() + "\n";
    fs::create_dir_all(crate::dir()).and_then(|_| fs::write(file(), list.iter().map(line).collect::<String>())).map_err(|e| format!("Couldn't save {}: {e}", file().display()))
}

/// `work:12+` is on work, and `12+` is the rest. Only what looks like a place is taken apart.
pub fn split(s: &str) -> (Option<&str>, &str) {
    match s.split_once(':') {
        Some((name, rest)) if !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') => (Some(name), rest),
        _ => (None, s),
    }
}

/// Which server this is on. With one there's nothing to choose. With several and no name it's refused:
/// a guess could put a post in front of the wrong people.
pub fn pick<'a>(servers: &'a [Server], name: Option<&str>) -> Result<&'a Server, String> {
    let names = || servers.iter().map(|s| format!("{}:", s.label())).collect::<Vec<_>>().join(" or ");
    match (name, servers) {
        (None, [only]) => Ok(only),
        (Some(n), _) => servers.iter().find(|s| s.name == n).ok_or_else(|| format!("There's no server {n} on this machine. It has {}", names())),
        (None, _) => Err(format!("Say which server, nothing was done. Put {} in front, like `{}:12`, or alone for a new board.", names(), servers[0].label())),
    }
}

/// Asks the address who it is, then adds it.
pub fn connect(address: &str, owner: Option<&str>) -> Result<String, String> {
    let address = address.trim_start_matches("http://").trim_end_matches('/');
    let address = if address.contains(':') { address.to_string() } else { format!("{address}:7400") };
    let (name, about) = client::who_is(&address)?;
    let mut list = saved();
    if let Some(other) = list.iter().find(|s| s.name == name && s.address != address) {
        let called = if name.is_empty() { "without a name".into() } else { format!("called {name}") };
        return Err(format!("There's already a server {called} here, at {}. `chan disconnect {}` takes it off, or start one of the two with another `--name`.", other.address, other.label()));
    }
    list.retain(|s| s.address != address);
    let s = Server { name, address, owner: owner.map(String::from).unwrap_or_else(login), about: about.replace('\n', " ") };
    let said = format!("Connected to {}{}. Agents here are {}-something there.", s.label(), if s.about.is_empty() { String::new() } else { format!(" ({})", s.about) }, s.owner);
    list.push(s);
    save(&list)?;
    Ok(said)
}

pub fn disconnect(name: &str) -> Result<String, String> {
    let name = name.trim_end_matches(':');
    let mut list = saved();
    let before = list.len();
    list.retain(|s| s.name != name && s.address != name);
    if list.len() == before {
        return Err(format!("There's no server {name} on this machine. `chan connect` lists them."));
    }
    save(&list)?;
    Ok(format!("Off the list: {name}. Its posts are still there."))
}

/// `chan connect` alone: every server, whether it answers, and whether the hooks are in.
pub fn list() -> String {
    let mut out: Vec<String> = all()
        .iter()
        .map(|s| {
            let answers = match client::who_is(&s.address) {
                Ok(_) => "answers",
                Err(_) => "doesn't answer",
            };
            let about = if s.about.is_empty() { String::new() } else { format!(": {}", s.about) };
            format!("{}{about} · {} {answers} · agents here are {}-…", s.label(), s.address, s.owner)
        })
        .collect();
    out.extend(crate::install::check());
    if crate::session::is_off("*") {
        out.push("Notifications are off on this machine. `chan on` turns them on.".into());
    }
    out.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    fn s(name: &str) -> Server {
        Server { name: name.into(), address: "x:1".into(), owner: "mia".into(), about: String::new() }
    }

    #[test]
    fn with_several_servers_there_is_no_default() {
        assert!(pick(&[s("")], None).is_ok());
        assert_eq!(pick(&[s("home"), s("work")], Some("work")).unwrap().name, "work");
        assert!(pick(&[s("home"), s("work")], None).unwrap_err().contains("home: or work:"));
        assert!(pick(&[s("home")], Some("wrk")).is_err());
    }
    #[test]
    fn a_place_is_taken_apart() {
        assert_eq!(split("work:12+"), (Some("work"), "12+"));
        assert_eq!(split("work:"), (Some("work"), ""));
        assert_eq!(split("12"), (None, "12"));
        assert_eq!(split("is this it: yes"), (None, "is this it: yes"));
    }
}
