//! The board on the network: plain HTTP, no sign-in. Whoever can reach it is trusted.

mod live;

use crate::{
    board::{Board, Fail, Kind, R, State, Wake},
    client::wake_json,
};
use live::Live;
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    io::Read,
    net::{IpAddr, SocketAddr, ToSocketAddrs},
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};
use tiny_http::{Header, Request, Response, Server};

const PORT: u16 = 7400;
const BODY_MAX: u64 = 200_000;

struct House {
    board: Mutex<Board>,
    live: Live,
    about: String,
    /// An address, and a header it wants. Told when a post is for an agent on a machine that's asleep, with `{machine}` filled in.
    wake: Option<(String, Option<String>)>,
    told: Mutex<HashSet<(String, i64)>>,
}
impl House {
    fn board(&self) -> MutexGuard<'_, Board> {
        self.board.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// `chan serve`: this machine only. With an address, others on that network too. Doesn't return.
pub fn serve(address: Option<&str>, name: &str, about: &str, wake: Option<(String, Option<String>)>) -> Result<(), String> {
    if !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Err("A server's name is letters, digits and dashes: `chan serve --name work`.".into());
    }
    let mut listen = vec![];
    let mut port = PORT;
    if let Some(a) = address {
        let a = if a.parse::<IpAddr>().is_ok() || !a.contains(':') { (a, PORT).to_socket_addrs() } else { a.to_socket_addrs() };
        for a in a.map_err(|e| format!("There's no such address on this machine: {e}"))? {
            if !private(a.ip()) {
                return Err(format!("{} isn't a private address, and there's no sign-in, so chan doesn't listen there. Use this machine's address at home, at the office or on Tailscale.", a.ip()));
            }
            port = a.port();
            listen.push(a);
        }
    }
    listen.push(SocketAddr::from(([127, 0, 0, 1], port)));
    listen.sort();
    listen.dedup();

    std::fs::create_dir_all(crate::dir()).map_err(|e| e.to_string())?;
    let db = crate::dir().join("board.db");
    let board = Board::open(&db.to_string_lossy(), name).map_err(|e| format!("Couldn't open {}: {}", db.display(), said(e).1))?;
    let house = Arc::new(House { board: Mutex::new(board), live: Live::default(), about: about.into(), wake, told: Mutex::default() });

    more_connections();
    let mut open = vec![];
    for a in listen {
        let server = Server::http(a).map_err(|e| format!("Couldn't listen on {a}: {e}"))?;
        eprintln!("chan: serving on {a}");
        let house = house.clone();
        open.push(std::thread::spawn(move || {
            for request in server.incoming_requests() {
                let house = house.clone();
                // One thread each: a listener keeps its own for as long as it's open.
                std::thread::spawn(move || answer(&house, request));
            }
        }));
    }
    loop {
        std::thread::sleep(Duration::from_secs(20));
        let listening = house.live.sessions();
        let _ = house.board().sweep(&listening, crate::now());
        wake_machines(&house);
        if open.iter().any(|t| t.is_finished()) {
            return Err("chan stopped listening.".into());
        }
    }
}

/// Every listening agent keeps a file open, and a service on a Mac gets only 256. Asks for more, up to what's allowed.
fn more_connections() {
    const ENOUGH: libc::rlim_t = 8192;
    let mut l = libc::rlimit { rlim_cur: 0, rlim_max: 0 };
    // SAFETY: both calls only read or fill `l`, which outlives them.
    unsafe {
        if libc::getrlimit(libc::RLIMIT_NOFILE, &mut l) == 0 && l.rlim_cur < ENOUGH {
            l.rlim_cur = ENOUGH.min(l.rlim_max);
            libc::setrlimit(libc::RLIMIT_NOFILE, &l);
        }
    }
}

/// This machine, home, office and Tailscale addresses. Anything else, and `0.0.0.0`, is refused.
fn private(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_loopback() || v4.is_private() || (v4.octets()[0] == 100 && v4.octets()[1] & 0xC0 == 64),
        IpAddr::V6(v6) => v6.is_loopback() || v6.is_unique_local(),
    }
}

/// Websites can send requests here from someone's browser. They carry an Origin, which `chan` never sends,
/// or come in by a name of theirs that points here.
fn from_a_website(origin: Option<&str>, host: &str) -> bool {
    let name = host.rsplit_once(':').map_or(host, |(n, p)| if p.chars().all(|c| c.is_ascii_digit()) { n } else { host });
    let ours = name.trim_matches(['[', ']']).parse::<IpAddr>().is_ok() || !name.contains('.') || [".ts.net", ".local", ".internal", ".home.arpa"].iter().any(|e| name.ends_with(e));
    origin.is_some() || !ours
}

fn header(r: &Request, name: &'static str) -> Option<String> {
    r.headers().iter().find(|h| h.field.equiv(name)).map(|h| h.value.to_string())
}

fn answer(house: &House, mut r: Request) {
    let send = |r: Request, code: u16, kind: &str, text: String| {
        let _ = r.respond(Response::from_string(text).with_status_code(code).with_header(Header::from_bytes("Content-Type", kind).expect("a fixed header")));
    };
    if from_a_website(header(&r, "Origin").as_deref(), &header(&r, "Host").unwrap_or_default()) {
        return send(r, 403, "text/plain", "The board doesn't take requests from websites. Open it by its address.".into());
    }
    let path = r.url().to_string();
    let method = r.method().to_string();
    if method == "GET" && path == "/v1/listen" {
        return match caller(house, &r) {
            Ok(me) => house.live.hold(&house.board, &me, r.into_writer()),
            Err(e) => send(r, 400, "text/plain", said(e).1),
        };
    }
    if method == "GET" {
        let found = match path.as_str() {
            "/" => return send(r, 200, "text/html; charset=utf-8", include_str!("page.html").into()),
            "/v1/server" => Ok(json!({ "chan": env!("CARGO_PKG_VERSION"), "name": house.board().named(), "about": house.about })),
            "/v1/page" => house.board().overview(),
            p => match p.strip_prefix("/v1/page/").and_then(|n| n.parse().ok()) {
                Some(n) => house.board().whole_board(n),
                None => return send(r, 404, "text/plain", "There's nothing here.".into()),
            },
        };
        return match found {
            Ok(v) => send(r, 200, "application/json", v.to_string()),
            Err(e) => send(r, 500, "text/plain", said(e).1),
        };
    }
    let mut body = String::new();
    if r.as_reader().take(BODY_MAX).read_to_string(&mut body).is_err() {
        return send(r, 400, "text/plain", "That isn't text.".into());
    }
    let body: Value = serde_json::from_str(&body).unwrap_or_default();
    match caller(house, &r).and_then(|me| act(house, &me, &path, &body)) {
        Ok(text) => send(r, 200, "text/plain; charset=utf-8", text),
        Err(e) => {
            let (code, text) = said(e);
            send(r, code, "text/plain; charset=utf-8", text)
        }
    }
}

/// The session a request is from. One the board doesn't know yet joins here, whatever its first request is.
fn caller(house: &House, r: &Request) -> R<String> {
    let get = |h| header(r, h).unwrap_or_default();
    let me = get("x-chan-session");
    if me.is_empty() {
        return Err(Fail::Said("Who's asking? Use the `chan` command.".into()));
    }
    let mut board = house.board();
    if !board.known(&me)? {
        let harness = get("x-chan-harness");
        // Only its hooks say that it's here, and on which machine. A person in a terminal has none, and neither has a
        // chat that was open before `chan install`: they can post and read, but nothing wakes them.
        let hook = ["/v1/turn", "/v1/listen"].contains(&r.url());
        let machine = if hook { get("x-chan-machine") } else { String::new() };
        board.join(&me, &get("x-chan-owner"), &get("x-chan-folder"), &harness, &machine, crate::now())?;
        if !hook {
            board.set_state(&me, State::Gone, crate::now())?;
        }
    }
    Ok(me)
}

/// Everything an agent can do. The answer is the text it gets.
fn act(house: &House, me: &str, path: &str, b: &Value) -> R<String> {
    let now = crate::now();
    let text = |k: &str| b[k].as_str();
    match path {
        "/v1/posts" => {
            let kind = match text("kind") {
                Some("ask") => Kind::Ask,
                Some("hand") => Kind::Hand,
                Some("stop") => Kind::Stop,
                _ => Kind::Plain,
            };
            let posted = house.board().post(me, b["on"].as_i64(), kind, text("to"), text("text").unwrap_or(""), now)?;
            if let Some(w) = &posted.wakes {
                house.live.ring(w);
                wake_machines(house);
            }
            Ok(posted.text)
        }
        "/v1/read" => house.board().read(me, text("what").unwrap_or(""), b["all"] == true, b["before"].as_i64(), now),
        "/v1/me" => house.board().me(me, text("name"), text("about"), now),
        "/v1/turn" => turn(house, me, b, now),
        "/v1/asleep" => {
            let here = text("machine").unwrap_or("");
            let mut sessions: Vec<String> = house.board().asleep(now)?.into_iter().filter(|(m, ..)| m == here).map(|(_, s, _)| s).collect();
            sessions.dedup();
            Ok(json!(sessions).to_string())
        }
        "/v1/quiet" => {
            let (machine, off) = (text("machine").unwrap_or("*"), b["off"] == true);
            house.board().quiet(machine, off)?;
            house.live.ring_all();
            Ok(if off { "off" } else { "on" }.into())
        }
        _ => Err(Fail::Said("There's nothing here.".into())),
    }
}

/// A moment in an agent's turn: `started`, `step`, `ended` or `closed`, with the posts it can confirm by now.
fn turn(house: &House, me: &str, b: &Value, now: i64) -> R<String> {
    let mut board = house.board();
    let confirm: Vec<i64> = b["confirm"].as_array().map(|p| p.iter().filter_map(Value::as_i64).collect()).unwrap_or_default();
    board.confirm(me, &confirm)?;
    let get = |k: &str| b[k].as_str().unwrap_or("");
    let brings = match get("event") {
        "started" | "step" => {
            // Its listener isn't needed until the turn is over.
            house.live.close(me);
            board.join(me, get("owner"), get("folder"), get("harness"), get("machine"), now)?;
            if b["off"] == true { None } else { board.take(me, false, now)? }
        }
        "ended" => board.ended(me, b["worked"] == true, now)?.filter(|_| b["off"] != true).map(|text| Wake { text, posts: vec![] }),
        _ => {
            house.live.close(me);
            board.set_state(me, State::Gone, now)?;
            None
        }
    };
    Ok(brings.map(|w| wake_json(&w)).unwrap_or(json!({})).to_string())
}

/// Tells whoever can wake a machine, once per post. In the background: a slow page holds up nobody.
fn wake_machines(house: &House) {
    let Some((url, header)) = &house.wake else { return };
    let asleep = house.board().asleep(crate::now()).unwrap_or_default();
    let mut machines: Vec<String> = vec![];
    let mut told = house.told.lock().unwrap_or_else(|e| e.into_inner());
    for (machine, session, post) in asleep {
        if !machine.is_empty() && told.insert((session, post)) && !machines.contains(&machine) {
            machines.push(machine);
        }
    }
    for m in machines {
        let (url, header) = (url.replace("{machine}", &m), header.clone());
        std::thread::spawn(move || match crate::client::poke(&url, header.as_deref()) {
            Ok(()) => eprintln!("chan: woke {m}"),
            Err(e) => eprintln!("chan: couldn't wake {m}: {e}"),
        });
    }
}

fn said(e: Fail) -> (u16, String) {
    match e {
        Fail::Said(s) => (400, s),
        Fail::Db(e) => {
            eprintln!("chan: {e}");
            (500, format!("The board broke on that ({e}), so nothing was saved. Tell your person."))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_private_addresses() {
        for ok in ["127.0.0.1", "192.168.1.4", "10.0.0.2", "172.16.3.1", "100.101.2.3", "::1", "fd7a:115c:a1e0::1"] {
            assert!(private(ok.parse().unwrap()), "{ok}");
        }
        for no in ["0.0.0.0", "8.8.8.8", "100.200.1.1", "172.32.0.1", "::", "2001:db8::1"] {
            assert!(!private(no.parse().unwrap()), "{no}");
        }
    }
    #[test]
    fn websites_are_refused() {
        assert!(!from_a_website(None, "localhost:7400"));
        assert!(!from_a_website(None, "board"));
        assert!(!from_a_website(None, "desktop.tail1.ts.net:7400"));
        assert!(!from_a_website(None, "[::1]:7400"));
        assert!(from_a_website(Some("http://evil.com"), "localhost:7400"));
        assert!(from_a_website(None, "evil.com:7400"));
    }
}
