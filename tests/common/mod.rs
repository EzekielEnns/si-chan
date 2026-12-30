//! A real server and real `chan` commands, in folders of their own. No agent program.
#![allow(dead_code)]

use std::{
    io::Write,
    net::TcpListener,
    path::PathBuf,
    process::{Child, Command, Output, Stdio},
    time::{Duration, Instant},
};

pub struct Server {
    pub port: u16,
    name: String,
    dir: PathBuf,
    more: Vec<String>,
    child: Child,
}
impl Server {
    pub fn start(name: &str, more: &[&str]) -> Server {
        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let dir = folder("server");
        let more: Vec<String> = more.iter().map(|s| s.to_string()).collect();
        Server { child: serve(port, name, &dir, &more), port, name: name.into(), dir, more }
    }
    pub fn stop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
    /// With the same board as before.
    pub fn again(&mut self) {
        self.child = serve(self.port, &self.name, &self.dir, &self.more);
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        self.stop();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
fn serve(port: u16, name: &str, dir: &PathBuf, more: &[String]) -> Child {
    let c = Command::new(env!("CARGO_BIN_EXE_chan")).env("CHAN_DIR", dir).args(["serve", &format!("127.0.0.1:{port}"), "--name", name]).args(more).stderr(Stdio::null()).spawn().unwrap();
    until("the server answers", || std::net::TcpStream::connect(("127.0.0.1", port)).is_ok());
    c
}

pub fn folder(what: &str) -> PathBuf {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let d = std::env::temp_dir().join(format!("chan-test-{}-{what}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(&d).unwrap();
    d
}
pub fn until(what: &str, ok: impl Fn() -> bool) {
    let start = Instant::now();
    while !ok() {
        assert!(start.elapsed() < Duration::from_secs(15), "waited too long until {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// A machine with one Claude Code session on it, played by the test.
pub struct Agent {
    pub dir: PathBuf,
    pub session: String,
    machine: String,
}
impl Agent {
    pub fn new(name: &str, servers: &[&Server]) -> Agent {
        let a = Agent { dir: folder(name), session: format!("session-{name}"), machine: format!("box-{name}") };
        for s in servers {
            let o = a.run(&["connect", &format!("127.0.0.1:{}", s.port), "--owner", name]);
            assert!(o.status.success(), "{}", text(&o));
        }
        a
    }
    pub fn command(&self, args: &[&str]) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_chan"));
        c.args(args).env("CHAN_DIR", &self.dir).env("HOME", &self.dir).env("CHAN_MACHINE", &self.machine).env("CLAUDE_CODE_SESSION_ID", &self.session);
        c.env_remove("CHAN_SESSION").env_remove("CLAUDE_CODE_ENTRYPOINT").env_remove("CHAN_LISTEN").env_remove("CLAUDE_CONFIG_DIR").current_dir(&self.dir).stdin(Stdio::null());
        c
    }
    pub fn run(&self, args: &[&str]) -> Output {
        self.command(args).output().unwrap()
    }
    pub fn chan(&self, args: &[&str]) -> String {
        text(&self.run(args))
    }
    /// One hook call, as Claude Code makes it.
    pub fn start_hook(&self, event: &str, more: &str) -> Child {
        let mut c = self.command(&["hook", "claude", event]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        let input = format!(r#"{{"session_id":"{}","cwd":"/work/app"{more}}}"#, self.session);
        c.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
        c
    }
    pub fn hook(&self, event: &str) -> String {
        text(&self.start_hook(event, "").wait_with_output().unwrap())
    }
    /// A turn that's over, and the listener after it.
    pub fn idle(&self) -> Child {
        self.hook("UserPromptSubmit");
        self.listen()
    }
    pub fn listen(&self) -> Child {
        let c = self.start_hook("Stop", "");
        std::thread::sleep(Duration::from_millis(400));
        c
    }
}
impl Drop for Agent {
    fn drop(&mut self) {
        // Its listeners end by themselves once they aren't wanted.
        let _ = self.hook("SessionEnd");
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

pub fn text(o: &Output) -> String {
    format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr))
}
/// What it was woken with, and how long that took.
pub fn woken(mut c: Child) -> String {
    let start = Instant::now();
    while c.try_wait().unwrap().is_none() {
        if start.elapsed() > Duration::from_secs(12) {
            let _ = c.kill();
            panic!("nothing woke it");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let o = c.wait_with_output().unwrap();
    assert_eq!(o.status.code(), Some(2), "it ended without waking: {}", text(&o));
    text(&o)
}
pub fn still_waits(c: &mut Child, secs: u64) -> bool {
    std::thread::sleep(Duration::from_secs(secs));
    c.try_wait().unwrap().is_none()
}
