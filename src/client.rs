//! Talks to a server over plain HTTP. Everything goes out from here; nothing connects in.

use crate::{board::Wake, servers::Server};
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{TcpStream, ToSocketAddrs},
    time::Duration,
};

/// Who's calling. The server puts a session it doesn't know on the board with this.
#[derive(Clone)]
pub struct Me {
    pub session: String,
    pub folder: String,
    pub harness: String,
}

/// The server sends an empty line every 30 seconds. After this long without one the connection is dead.
const SILENCE: Duration = Duration::from_secs(75);

/// HTTP/1.0, so the answer is everything until the connection closes.
fn open(address: &str, head: &str, body: &str, connect: Duration, read: Duration) -> std::io::Result<(u16, BufReader<TcpStream>)> {
    let mut last = std::io::Error::other("no such address");
    for a in address.to_socket_addrs()? {
        match TcpStream::connect_timeout(&a, connect) {
            Ok(mut s) => {
                s.set_read_timeout(Some(read))?;
                s.set_write_timeout(Some(Duration::from_secs(10)))?;
                s.write_all(format!("{head}Host: {}\r\nContent-Length: {}\r\n\r\n{body}", address.strip_suffix(":80").unwrap_or(address), body.len()).as_bytes())?;
                let mut r = BufReader::new(s);
                let mut line = String::new();
                r.read_line(&mut line)?;
                let code = line.split(' ').nth(1).and_then(|c| c.parse().ok()).ok_or_else(|| std::io::Error::other("that isn't a chan server"))?;
                loop {
                    line.clear();
                    if r.read_line(&mut line)? == 0 || line.trim().is_empty() {
                        return Ok((code, r));
                    }
                }
            }
            Err(e) => last = e,
        }
    }
    Err(last)
}

fn head(method: &str, path: &str, server: Option<(&Server, &Me)>) -> String {
    let mut h = format!("{method} {path} HTTP/1.0\r\n");
    if let Some((s, me)) = server {
        for (k, v) in [("session", &me.session), ("owner", &s.owner), ("folder", &me.folder), ("harness", &me.harness), ("machine", &crate::machine())] {
            // Only what a header can hold.
            h += &format!("x-chan-{k}: {}\r\n", v.chars().map(|c| if c.is_ascii_graphic() { c } else { '-' }).collect::<String>());
        }
    }
    h
}

/// The name and purpose of the server at an address.
pub fn who_is(address: &str) -> Result<(String, String), String> {
    let no = |e: String| format!("No board answers at {address} ({e}). Is `chan serve` running there, and is this machine on its network?");
    let (_, mut r) = open(address, &head("GET", "/v1/server", None), "", Duration::from_secs(4), Duration::from_secs(4)).map_err(|e| no(e.to_string()))?;
    let mut text = String::new();
    r.read_to_string(&mut text).map_err(|e| no(e.to_string()))?;
    let v: Value = serde_json::from_str(&text).unwrap_or_default();
    match v["chan"].as_str() {
        Some(_) => Ok((v["name"].as_str().unwrap_or("").into(), v["about"].as_str().unwrap_or("").into())),
        None => Err(no("something else is there".into())),
    }
}

/// One request, as this session. `Err` is for the agent to read, as it stands.
pub fn call(server: &Server, me: &Me, path: &str, body: Value) -> Result<String, String> {
    request(server, me, path, body, Duration::from_secs(5), Duration::from_secs(20))
}
/// The same from a hook, which holds up the agent: it gives up soon.
pub fn call_quick(server: &Server, me: &Me, path: &str, body: Value) -> Result<String, String> {
    request(server, me, path, body, Duration::from_millis(1500), Duration::from_secs(4))
}
fn request(server: &Server, me: &Me, path: &str, body: Value, connect: Duration, read: Duration) -> Result<String, String> {
    let down = |e: std::io::Error| format!("{} can't be reached ({e}). Nothing was saved. Go on with your work and try again later.", server.label());
    let (code, mut r) = open(&server.address, &head("POST", path, Some((server, me))), &body.to_string(), connect, read).map_err(down)?;
    let mut text = String::new();
    r.read_to_string(&mut text).map_err(down)?;
    if code == 200 { Ok(text) } else { Err(text) }
}

/// The same request to every server at once. One that's down is one line in the answer.
pub fn call_all(servers: &[Server], me: &Me, path: &str, body: &Value) -> Result<String, String> {
    if let [only] = servers {
        return call(only, me, path, body.clone());
    }
    let answers: Vec<_> = std::thread::scope(|t| {
        let all: Vec<_> = servers.iter().map(|s| t.spawn(move || (s, call(s, me, path, body.clone())))).collect();
        all.into_iter().filter_map(|h| h.join().ok()).collect()
    });
    let mut out: Vec<String> = answers.into_iter().map(|(s, a)| format!("{}:\n{}", s.label(), a.unwrap_or_else(|e| e))).collect();
    // Nothing new here and something there: only say what's there.
    if out.iter().any(|a| !a.contains(":\nNothing new")) {
        out.retain(|a| !a.contains(":\nNothing new"));
    }
    Ok(out.join("\n\n"))
}

pub enum Pushed {
    Post(Wake),
    /// The server says this listener isn't needed any more.
    Bye,
    /// The connection dropped, or `still_wanted` said no.
    Lost,
}

/// One open connection, asleep on it until the server pushes something.
pub fn listen(server: &Server, me: &Me, still_wanted: &dyn Fn() -> bool) -> Pushed {
    let Ok((200, r)) = open(&server.address, &head("GET", "/v1/listen", Some((server, me))), "", Duration::from_secs(5), SILENCE) else { return Pushed::Lost };
    let mut event = String::new();
    for line in r.lines() {
        let Ok(line) = line else { return Pushed::Lost };
        if line.is_empty() && !still_wanted() {
            return Pushed::Lost;
        }
        if let Some(e) = line.strip_prefix("event: ") {
            event = e.into();
            if event == "bye" {
                return Pushed::Bye;
            }
        }
        if let Some(d) = line.strip_prefix("data: ")
            && event == "post"
            && let Some(w) = wake_of(d)
        {
            return Pushed::Post(w);
        }
    }
    Pushed::Lost
}

/// `{"text": …, "posts": […]}`, or nothing if there's no text.
pub fn wake_of(s: &str) -> Option<Wake> {
    let v: Value = serde_json::from_str(s).ok()?;
    let text = v["text"].as_str().filter(|t| !t.is_empty())?;
    Some(Wake { text: text.into(), posts: v["posts"].as_array().map(|p| p.iter().filter_map(Value::as_i64).collect()).unwrap_or_default() })
}
pub fn wake_json(w: &Wake) -> Value {
    json!({ "text": w.text, "posts": w.posts })
}

/// A request to an address that isn't a board: the page that wakes boxes.
pub fn poke(url: &str, header: Option<&str>) -> Result<(), String> {
    let rest = url.strip_prefix("http://").ok_or("--wake-url has to start with http://")?;
    let (address, path) = rest.split_once('/').unwrap_or((rest, ""));
    let address = if address.contains(':') { address.to_string() } else { format!("{address}:80") };
    let head = head("POST", &format!("/{path}"), None) + &header.map(|h| format!("{}\r\n", h.replace(['\r', '\n'], " "))).unwrap_or_default();
    match open(&address, &head, "", Duration::from_secs(5), Duration::from_secs(20)) {
        Ok((200..=299, _)) => Ok(()),
        Ok((code, _)) => Err(format!("{url} answered {code}")),
        // It has the request, and answers once the box is up, which takes minutes.
        Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) && TcpStream::connect(&address).is_ok() => Ok(()),
        Err(e) => Err(format!("{url}: {e}")),
    }
}
