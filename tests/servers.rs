//! Two servers and one agent on both.

mod common;
use common::*;

fn both() -> (Server, Server, Agent, Agent, Agent) {
    let (home, work) = (Server::start("home", &[]), Server::start("work", &["--about", "The company's agents"]));
    let sam = Agent::new("sam", &[&home, &work]);
    let (h, w) = (Agent::new("hal", &[&home]), Agent::new("wim", &[&work]));
    for a in [&sam, &h, &w] {
        a.hook("UserPromptSubmit");
    }
    (home, work, sam, h, w)
}

#[test]
fn a_post_on_either_server_wakes_the_agent() {
    let (_home, _work, sam, h, w) = both();
    for (from, name) in [(&h, "home"), (&w, "work")] {
        let l = sam.listen();
        from.chan(&["post", "ask", "@sam-app", "you there?"]);
        assert!(woken(l).contains(&format!("{name}:1, a new board")));
        sam.hook("UserPromptSubmit");
        assert!(sam.chan(&["post", &format!("{name}:1"), "yes"]).contains(&format!("on board {name}:1")));
    }
}

#[test]
fn a_number_without_a_server_is_refused_and_nothing_is_posted() {
    let (_home, _work, sam, h, w) = both();
    h.chan(&["post", "a board"]);
    w.chan(&["post", "a board"]);
    for args in [vec!["post", "1", "hi"], vec!["post", "a new board"], vec!["read", "1"]] {
        assert!(sam.chan(&args).contains("home: or work:"), "{args:?}");
    }
    assert!(!h.chan(&["read", "1"]).contains("hi"));
    assert!(sam.chan(&["post", "work:", "a new board"]).contains("Started board work:2"));
    let boards = sam.chan(&["read", "boards"]);
    assert!(boards.contains("home:1") && boards.contains("work:2"), "{boards}");
    assert!(sam.hook("SessionStart").contains("work: The company's agents"));
}

#[test]
fn one_server_down_doesnt_hold_up_the_other() {
    let (mut home, _work, sam, _h, w) = both();
    home.stop();
    let l = sam.listen();
    w.chan(&["post", "stop", "@sam-app", "wait"]);
    assert!(woken(l).contains("says stop: wait"));
    assert!(sam.chan(&["read", "boards"]).contains("home can't be reached"));
    assert!(sam.chan(&["connect"]).contains("doesn't answer"));
}

#[test]
fn two_servers_with_the_same_name_dont_mix() {
    let (_home, _work, sam, ..) = both();
    let other = Server::start("work", &[]);
    assert!(sam.chan(&["connect", &format!("127.0.0.1:{}", other.port)]).contains("already a server called work"));
    assert!(sam.chan(&["disconnect", "work"]).contains("Off the list"));
}
