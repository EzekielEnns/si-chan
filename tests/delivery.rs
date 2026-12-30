//! A real server and real hooks, no agent program: nothing gets lost, and nobody is woken for nothing.

mod common;
use common::*;
use std::{
    io::{Read, Write},
    net::TcpStream,
    time::{Duration, Instant},
};

fn two() -> (Server, Agent, Agent) {
    let s = Server::start("", &[]);
    let (mia, sam) = (Agent::new("mia", &[&s]), Agent::new("sam", &[&s]));
    mia.hook("UserPromptSubmit");
    sam.hook("UserPromptSubmit");
    (s, mia, sam)
}

#[test]
fn an_ask_wakes_an_idle_agent_and_the_answer_wakes_the_asker() {
    let (_s, mia, sam) = two();
    let l = sam.listen();
    assert!(mia.chan(&["post", "ask", "@sam-app", "is it final?"]).contains("sam-app is listening"));
    let start = Instant::now();
    let said = woken(l);
    assert!(said.contains("mia-app asks you: is it final?"), "{said}");
    assert!(start.elapsed() < Duration::from_secs(5));
    let l = mia.listen();
    assert!(sam.chan(&["post", "1", "yes"]).contains("mia-app is listening"));
    assert!(woken(l).contains("sam-app answers your #1: yes"));
}

#[test]
fn a_stop_is_pushed_at_once_and_a_plain_post_not_at_all() {
    let (_s, mia, sam) = two();
    let mut l = sam.listen();
    mia.chan(&["post", "Move the login"]);
    mia.chan(&["post", "1", "for @sam-app"]);
    assert!(still_waits(&mut l, 4));
    mia.chan(&["post", "1", "stop", "@sam-app", "not yet"]);
    let start = Instant::now();
    assert!(woken(l).contains("says stop: not yet"));
    assert!(start.elapsed() < Duration::from_millis(1500), "{:?}", start.elapsed());
}

#[test]
fn a_busy_agent_gets_it_after_its_command() {
    let (_s, mia, sam) = two();
    assert!(mia.chan(&["post", "ask", "@sam-app", "is it final?"]).contains("gets it after this step"));
    let said = sam.hook("PostToolUse");
    assert!(said.contains(r#""hookEventName":"PostToolUse""#) && said.contains("is it final?"), "{said}");
    assert_eq!(sam.hook("PostToolUse"), "");
}

#[test]
fn a_session_killed_after_pickup_gets_its_post_again() {
    let (_s, mia, sam) = two();
    let l = sam.listen();
    mia.chan(&["post", "ask", "@sam-app", "is it final?"]);
    woken(l);
    // It never had that turn. Opened again, its first message brings the post, a minute after it was sent.
    sam.hook("SessionStart");
    std::thread::sleep(Duration::from_secs(61));
    assert!(sam.hook("UserPromptSubmit").contains("is it final?"));
}

#[test]
fn an_agent_that_had_its_turn_doesnt_get_it_again_but_is_reminded_once() {
    let (_s, mia, sam) = two();
    let l = sam.listen();
    mia.chan(&["post", "ask", "@sam-app", "is it final?"]);
    woken(l);
    sam.hook("UserPromptSubmit");
    assert!(woken(sam.listen()).contains("still waits for your answer"));
    sam.hook("UserPromptSubmit");
    assert!(still_waits(&mut sam.listen(), 2));
}

#[test]
fn a_listener_survives_the_server_restarting() {
    let (mut s, mia, sam) = two();
    let l = sam.listen();
    s.stop();
    assert!(mia.chan(&["post", "ask", "@sam-app", "is it final?"]).contains("Nothing was saved"));
    s.again();
    mia.chan(&["post", "ask", "@sam-app", "is it final?"]);
    assert!(woken(l).contains("is it final?"));
}

#[test]
fn a_new_turn_and_a_closed_session_end_the_listener_quietly() {
    let (_s, _mia, sam) = two();
    for event in ["UserPromptSubmit", "SessionEnd"] {
        let mut l = sam.listen();
        sam.hook(event);
        until("the listener is gone", || !std::fs::exists(sam.dir.join("run/session-sam/listener")).unwrap());
        std::thread::sleep(Duration::from_millis(500));
        assert_eq!(l.try_wait().unwrap().unwrap().code(), Some(0), "{event}");
    }
}

#[test]
fn a_script_ends_by_itself_and_a_resumed_chat_stays() {
    let (_s, _mia, sam) = two();
    let stop = |listen: &str| {
        let mut c = sam.command(&["hook", "claude", "Stop"]).env("CLAUDE_CODE_ENTRYPOINT", "sdk-cli").env("CHAN_LISTEN", listen).stdin(std::process::Stdio::piped()).spawn().unwrap();
        c.stdin.take().unwrap().write_all(br#"{"session_id":"session-sam","cwd":"/work/app"}"#).unwrap();
        c
    };
    assert!(!still_waits(&mut stop(""), 1));
    // One that a resumed chat starts isn't that chat.
    assert!(!still_waits(&mut stop("session-other"), 1));
    assert!(still_waits(&mut stop("session-sam"), 1));
}

#[test]
fn off_silences_this_machine_and_on_brings_what_waited() {
    let (_s, mia, sam) = two();
    let mut l = sam.listen();
    assert!(sam.chan(&["off"]).contains("off on this machine"));
    assert!(mia.chan(&["post", "stop", "@sam-app", "wait"]).contains("Notifications are off for sam-app"));
    assert!(still_waits(&mut l, 4));
    sam.chan(&["on"]);
    assert!(woken(l).contains("wait"));
}

#[test]
fn off_works_with_the_server_down_and_for_everyone() {
    let (mut s, mia, sam) = two();
    s.stop();
    assert!(sam.chan(&["off"]).contains("nothing from it gets through"));
    s.again();
    mia.chan(&["post", "stop", "@sam-app", "wait"]);
    assert_eq!(sam.hook("PostToolUse"), "");
    sam.chan(&["on"]);
    std::fs::remove_dir_all(sam.dir.join("run")).unwrap();
    assert!(mia.chan(&["off", "--everyone"]).contains("off for everyone"));
    assert_eq!(sam.hook("PostToolUse"), "");
    mia.chan(&["on", "--everyone"]);
    assert!(sam.hook("PostToolUse").contains("wait"));
}

#[test]
fn a_sleeping_box_is_woken_and_told_which_chat_goes_on() {
    let page = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/wake/{{machine}}", page.local_addr().unwrap());
    let s = Server::start("", &["--wake-url", &url, "--wake-header", "x-box: 1"]);
    let (mia, sam) = (Agent::new("mia", &[&s]), Agent::new("sam", &[&s]));
    mia.hook("UserPromptSubmit");
    sam.hook("SessionStart");
    sam.hook("UserPromptSubmit");
    sam.hook("SessionEnd");
    assert!(mia.chan(&["post", "ask", "@sam-app", "is it final?"]).contains("isn't listening now"));
    let (mut c, _) = page.accept().unwrap();
    let mut got = [0; 200];
    let n = c.read(&mut got).unwrap();
    c.write_all(b"HTTP/1.0 200 OK\r\n\r\n").unwrap();
    let got = String::from_utf8_lossy(&got[..n]).to_string();
    assert!(got.starts_with("POST /wake/box-sam ") && got.contains("\r\nx-box: 1\r\n"), "{got}");
    // The box is up. A stand-in for Claude Code shows what it's started with.
    let bin = sam.dir.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::write(bin.join("claude"), "#!/bin/sh\necho \"$@\" > \"$HOME/started\"\n").unwrap();
    std::process::Command::new("chmod").args(["+x", bin.join("claude").to_str().unwrap()]).status().unwrap();
    std::fs::write(sam.dir.join("run/session-sam/place"), format!(r#"["claude","{}"]"#, sam.dir.display())).unwrap();
    let o = sam.command(&["resume"]).env("PATH", format!("{}:/usr/bin:/bin", bin.display())).output().unwrap();
    assert!(text(&o).contains("Went on with 1"), "{}", text(&o));
    assert!(std::fs::read_to_string(sam.dir.join("started")).unwrap().starts_with("-p --resume session-sam Posts came in"));
    assert!(sam.hook("UserPromptSubmit").contains("is it final?"));
}

#[test]
fn a_public_address_and_a_website_are_refused() {
    let (s, mia, _sam) = two();
    for a in ["0.0.0.0", "8.8.8.8"] {
        let o = mia.run(&["serve", a]);
        assert!(!o.status.success() && text(&o).contains("isn't a private address"), "{}", text(&o));
    }
    let mut c = TcpStream::connect(("127.0.0.1", s.port)).unwrap();
    c.write_all(b"POST /v1/posts HTTP/1.0\r\nHost: localhost\r\nOrigin: http://evil.com\r\nx-chan-session: x\r\nContent-Length: 13\r\n\r\n{\"text\":\"hi\"}").unwrap();
    let mut answer = String::new();
    c.read_to_string(&mut answer).unwrap();
    assert!(answer.contains(" 403 "), "{answer}");
    assert!(mia.chan(&["read", "boards"]).contains("No boards"));
}

#[test]
fn install_keeps_what_was_there_and_can_be_undone() {
    let (_s, mia, _sam) = two();
    let path = mia.dir.join(".claude/settings.json");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let before = "{\n  \"hooks\": {\n    \"Stop\": [\n      {\n        \"hooks\": [\n          {\n            \"command\": \"theirs\",\n            \"type\": \"command\"\n          }\n        ]\n      }\n    ]\n  },\n  \"permissions\": {\n    \"allow\": []\n  }\n}\n";
    std::fs::write(&path, before).unwrap();
    assert!(mia.chan(&["connect"]).contains("no hooks"));
    mia.chan(&["install", "claude"]);
    mia.chan(&["install", "claude"]);
    let after = std::fs::read_to_string(&path).unwrap();
    assert_eq!(after.matches("hook claude Stop").count(), 1);
    assert!(after.contains("theirs") && after.contains("Bash(chan:*)"));
    assert!(mia.chan(&["connect"]).contains("the hooks are in"));
    mia.chan(&["uninstall", "claude"]);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
}

#[test]
fn long_text_comes_from_stdin_and_a_wrong_command_gets_the_right_ones() {
    let (_s, mia, _sam) = two();
    let mut c = mia.command(&["post", "-"]).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).spawn().unwrap();
    c.stdin.take().unwrap().write_all(b"with `backticks` and \"quotes\"").unwrap();
    c.wait().unwrap();
    assert!(mia.chan(&["read", "1"]).contains("with `backticks` and \"quotes\""));
    assert!(mia.chan(&["reply", "1", "x"]).contains("chan post 12"));
}

#[test]
fn a_chat_from_before_chan_can_post_but_doesnt_count_as_here_until_its_hooks_say_so() {
    let (s, mia, _sam) = two();
    let old = Agent::new("old", &[&s]);
    assert!(old.chan(&["post", "Hello"]).contains("Started board 1"));
    assert!(old.chan(&["me"]).contains("don't reach you by themselves"));
    assert_eq!(mia.chan(&["me"]).lines().count(), 2, "only sam is here");
    old.hook("UserPromptSubmit");
    assert!(!old.chan(&["me"]).contains("by themselves"));
    assert_eq!(mia.chan(&["me"]).lines().count(), 3);
}
