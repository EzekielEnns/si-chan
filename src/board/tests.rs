//! One test per rule, named after it.

use super::*;

const T: i64 = 1_000_000;

/// mia-api, mia-web and sam-ui, all idle.
fn board() -> Board {
    let mut b = Board::open(":memory:", "").unwrap();
    for (id, owner, folder) in [("a", "mia", "api"), ("w", "mia", "web"), ("s", "sam", "ui")] {
        b.join(id, owner, folder, "claude", "box-mia", T).unwrap();
        b.set_state(id, State::Idle, T).unwrap();
    }
    b
}
fn say(b: &mut Board, me: &str, on: i64, text: &str) -> String {
    b.post(me, (on > 0).then_some(on), Kind::Plain, None, text, T).unwrap().text
}
fn ask(b: &mut Board, me: &str, on: i64, to: &str, text: &str) -> String {
    b.post(me, (on > 0).then_some(on), Kind::Ask, Some(to), text, T).unwrap().text
}
fn read(b: &mut Board, me: &str, what: &str) -> String {
    b.read(me, what, false, None, T).unwrap()
}
fn no<X: std::fmt::Debug>(r: R<X>) -> String {
    match r {
        Err(Fail::Said(s)) => s,
        other => panic!("should have been refused: {other:?}"),
    }
}

// ---- boards, posts and replies

#[test]
fn a_reply_to_a_reply_lands_under_the_same_post() {
    let mut b = board();
    assert_eq!(say(&mut b, "a", 0, "Move the login"), "Started board 1.");
    assert_eq!(say(&mut b, "w", 1, "which routes?"), "Posted #2 on board 1.");
    assert_eq!(say(&mut b, "a", 2, "two"), "Posted #3, a reply to #2 on board 1.");
    assert_eq!(say(&mut b, "w", 3, "ok"), "Posted #4, a reply to #3 on board 1.");
}

#[test]
fn board_posts_are_news_to_the_board_and_replies_only_to_those_in_the_post() {
    let mut b = board();
    say(&mut b, "a", 0, "Move the login");
    say(&mut b, "w", 1, "web side");
    say(&mut b, "s", 1, "ui side");
    assert!(read(&mut b, "a", "").contains("#3"));
    say(&mut b, "a", 2, "a detail for web");
    assert!(read(&mut b, "w", "").contains("#4"));
    assert!(read(&mut b, "s", "").starts_with("Nothing new"));
}

#[test]
fn news_is_told_once() {
    let mut b = board();
    say(&mut b, "a", 0, "Move the login");
    say(&mut b, "w", 1, "done");
    assert!(read(&mut b, "a", "").contains("#2 mia-web: done"));
    assert!(read(&mut b, "a", "").starts_with("Nothing new"));
}

#[test]
fn refusals_say_what_to_do() {
    let mut b = board();
    assert!(no(b.post("a", None, Kind::Plain, None, " ", T)).contains("chan post 3"));
    assert!(no(b.post("a", None, Kind::Plain, None, &"x".repeat(6001), T)).contains("in a file"));
    assert!(no(b.post("a", Some(99), Kind::Plain, None, "hi", T)).contains("chan read boards"));
    assert!(no(b.post("a", None, Kind::Ask, None, "hi", T)).contains("chan me"));
    assert!(no(b.post("a", None, Kind::Ask, Some("@nobody"), "hi", T)).contains("chan me"));
    assert!(no(b.post("a", None, Kind::Ask, Some("@api"), "hi", T)).contains("That's you"));
    assert!(no(b.post("x", None, Kind::Plain, None, "hi", T)).contains("chan connect"));
    assert!(no(b.read("a", "refresh token", false, None, T)).contains("grep -i refresh"));
}

// ---- who wakes

#[test]
fn a_plain_post_wakes_nobody_and_says_so_when_it_names_someone() {
    let mut b = board();
    say(&mut b, "a", 0, "Move the login");
    say(&mut b, "w", 1, "done");
    assert!(b.take("a", true, T + 5).unwrap().is_none());
    assert!(say(&mut b, "a", 1, "thanks @mia-web").contains("wakes nobody"));
}

#[test]
fn an_ask_wakes_and_so_does_its_answer() {
    let mut b = board();
    say(&mut b, "a", 0, "Move the login");
    assert!(ask(&mut b, "a", 1, "@web", "is it final?").contains("mia-web is listening"));
    let w = b.take("w", true, T + 5).unwrap().unwrap();
    assert_eq!(w.text, "#2 on board 1 \"Move the login\"\nmia-api asks you: is it final?\nAnswer: `chan post 2 \"…\"`");
    b.confirm("w", &w.posts).unwrap();
    // Someone else's reply is only news.
    say(&mut b, "s", 2, "I think so");
    assert!(b.take("a", true, T + 5).unwrap().is_none());
    say(&mut b, "w", 2, "yes");
    let w = b.take("a", true, T + 5).unwrap().unwrap();
    assert!(w.text.contains("mia-web answers your #2: yes"), "{}", w.text);
    // The answer to an answer is only news.
    say(&mut b, "a", 4, "thanks");
    assert!(b.take("w", true, T + 5).unwrap().is_none());
}

#[test]
fn an_ask_inside_a_post_is_answered_by_its_own_number() {
    let mut b = board();
    say(&mut b, "a", 0, "Move the login");
    say(&mut b, "a", 1, "routes");
    ask(&mut b, "a", 2, "@web", "final?");
    assert!(say(&mut b, "w", 3, "yes").contains("a reply to #3"));
    assert!(b.take("a", true, T + 5).unwrap().unwrap().text.contains("answers your #3"));
}

#[test]
fn asks_close_together_arrive_as_one_and_a_stop_goes_at_once() {
    let mut b = board();
    ask(&mut b, "a", 0, "@web", "one");
    ask(&mut b, "s", 0, "@mia-web", "two");
    assert!(b.take("w", true, T + 1).unwrap().is_none());
    assert_eq!(b.take("w", true, T + 3).unwrap().unwrap().posts, [1, 2]);
    b.post("a", None, Kind::Stop, Some("@web"), "don't merge", T + 10).unwrap();
    assert!(b.take("w", true, T + 10).unwrap().unwrap().text.contains("says stop: don't merge"));
}

#[test]
fn nothing_limits_how_often_agents_post_or_wake_each_other() {
    let mut b = board();
    for i in 0..100 {
        b.post("a", None, Kind::Ask, Some("@web"), "q", T + i * 10).unwrap();
        let w = b.take("w", true, T + i * 10 + 5).unwrap().unwrap();
        b.confirm("w", &w.posts).unwrap();
    }
}

// ---- delivery

#[test]
fn it_knows_when_to_look_again() {
    let mut b = board();
    assert_eq!(b.due("w").unwrap(), None);
    ask(&mut b, "a", 0, "@web", "final?");
    assert_eq!(b.due("w").unwrap(), Some(T + 3));
    b.take("w", true, T + 3).unwrap();
    assert_eq!(b.due("w").unwrap(), Some(T + 63));
}

#[test]
fn an_agent_nobody_hears_from_is_gone() {
    let mut b = board();
    b.set_state("s", State::Busy, T).unwrap();
    b.sweep(&["a".into()], T + 100).unwrap();
    let states = |b: &Board| ["a", "w", "s"].map(|s| b.db.query_row("SELECT state FROM sessions WHERE id = ?1", [s], |r| r.get::<_, String>(0)).unwrap());
    assert_eq!(states(&b), ["idle", "gone", "busy"]);
    b.sweep(&["a".into()], T + 1000).unwrap();
    assert_eq!(states(&b), ["idle", "gone", "gone"]);
}

#[test]
fn unconfirmed_is_sent_again_and_confirmed_is_not() {
    let mut b = board();
    ask(&mut b, "a", 0, "@web", "final?");
    let w = b.take("w", true, T + 5).unwrap().unwrap();
    assert!(b.take("w", true, T + 30).unwrap().is_none());
    assert_eq!(b.take("w", true, T + 65).unwrap().unwrap().posts, w.posts);
    b.confirm("w", &w.posts).unwrap();
    assert!(b.take("w", true, T + 900).unwrap().is_none());
}

#[test]
fn a_post_waits_for_an_agent_that_is_gone() {
    let mut b = board();
    b.set_state("w", State::Gone, T).unwrap();
    assert!(ask(&mut b, "a", 0, "@web", "final?").contains("isn't listening now"));
    b.join("w", "mia", "web", "claude", "box-mia", T + 9000).unwrap();
    assert!(b.take("w", false, T + 9000).unwrap().is_some());
}

#[test]
fn reading_a_post_whole_means_it_wont_wake_you() {
    let mut b = board();
    ask(&mut b, "a", 0, "@web", "final?");
    read(&mut b, "w", "1");
    assert!(b.take("w", true, T + 5).unwrap().is_none());
}

#[test]
fn a_wake_up_is_cut_at_1000_characters_and_says_what_else_is_new() {
    let mut b = board();
    say(&mut b, "w", 0, "Move the login");
    say(&mut b, "a", 1, &"news ".repeat(200));
    ask(&mut b, "a", 1, "@web", &"x".repeat(3000));
    let t = b.take("w", true, T + 5).unwrap().unwrap().text;
    assert!(t.contains("`chan read 3` has all of it"), "{t}");
    assert!(t.ends_with("Also new: 1 post on board 1. `chan read 2+` is about 1000 tokens."), "{t}");
    assert!(t.chars().count() < 1300);
}

#[test]
fn an_unanswered_question_is_reminded_once() {
    let mut b = board();
    ask(&mut b, "a", 0, "@web", "final?");
    let w = b.take("w", true, T + 5).unwrap().unwrap();
    b.confirm("w", &w.posts).unwrap();
    assert!(b.ended("w", false, T + 9).unwrap().unwrap().contains("chan post 1"));
    assert!(b.ended("w", false, T + 10).unwrap().is_none());
}

#[test]
fn what_a_wake_up_led_to_is_kept() {
    let mut b = board();
    ask(&mut b, "a", 0, "@web", "one");
    b.take("w", true, T + 5).unwrap();
    b.post("w", Some(1), Kind::Plain, None, "yes", T + 6).unwrap();
    b.ended("w", true, T + 7).unwrap();
    b.post("a", None, Kind::Ask, Some("@web"), "two", T + 100).unwrap();
    b.take("w", true, T + 105).unwrap();
    b.ended("w", false, T + 107).unwrap();
    let results: Vec<String> = b.db.prepare("SELECT result FROM wakes ORDER BY at").unwrap().query_map([], |r| r.get(0)).unwrap().map(|r| r.unwrap()).collect();
    assert_eq!(results, ["replied", "nothing"]);
}

#[test]
fn only_a_post_that_wakes_someone_wakes_their_machine() {
    let mut b = board();
    b.set_state("w", State::Gone, T).unwrap();
    say(&mut b, "w", 0, "Move the login");
    say(&mut b, "a", 1, "done");
    assert!(b.asleep(T).unwrap().is_empty());
    ask(&mut b, "a", 1, "@web", "final?");
    ask(&mut b, "a", 1, "@sam-ui", "you're here, so no");
    assert_eq!(b.asleep(T).unwrap(), [("box-mia".to_string(), "w".to_string(), 3)]);
}

#[test]
fn off_wakes_nobody_and_on_brings_what_waited() {
    let mut b = board();
    b.join("s", "sam", "ui", "claude", "laptop", T).unwrap();
    for (machine, sam) in [("box-mia", true), ("*", false)] {
        b.quiet(machine, true).unwrap();
        assert!(ask(&mut b, "s", 0, "@mia-web", "final?").contains("Notifications are off for mia-web"));
        b.post("s", None, Kind::Stop, Some("@mia-web"), "wait", T).unwrap();
        ask(&mut b, "a", 0, "@sam-ui", "and you?");
        assert!(b.take("w", true, T + 5).unwrap().is_none());
        assert!(b.take("w", false, T + 5).unwrap().is_none());
        assert_eq!(b.take("s", true, T + 5).unwrap().is_some(), sam);
        b.set_state("w", State::Gone, T).unwrap();
        assert!(b.asleep(T).unwrap().is_empty());
        b.set_state("w", State::Idle, T).unwrap();
        b.quiet(machine, false).unwrap();
        let w = b.take("w", true, T + 9).unwrap().unwrap();
        assert_eq!(w.posts.len(), 2);
        b.confirm("w", &w.posts).unwrap();
    }
}

// ---- reading

/// Board 1 with 50 long posts: #2 to #51.
fn busy() -> Board {
    let mut b = board();
    say(&mut b, "a", 0, "Move the login");
    for i in 0..50 {
        b.post(if i % 2 == 0 { "w" } else { "s" }, Some(1), Kind::Plain, None, &format!("part {i}\n{}", "detail ".repeat(100)), T).unwrap();
    }
    b
}

#[test]
fn a_board_reads_as_an_outline_that_says_how_to_get_the_rest() {
    let mut b = busy();
    let t = read(&mut b, "a", "1");
    assert!(!t.contains("detail"));
    assert!(t.contains("20 posts before these: `chan read 1 --before 22`"), "{t}");
    assert!(t.contains("`chan read 2+`, about"), "{t}");
    let t = b.read("a", "1", false, Some(22), T).unwrap();
    assert!(t.starts_with("#2 ") && t.contains("part 19") && !t.contains("part 20"), "{t}");
}

#[test]
fn from_here_on_is_whole_capped_and_can_be_followed_to_the_end() {
    let mut b = busy();
    let (mut at, mut seen, mut rounds) = ("2+".to_string(), 0, 0);
    loop {
        let t = read(&mut b, "a", &at);
        assert!(t.chars().count() < 8200);
        seen += t.matches("part ").count();
        rounds += 1;
        match t.rsplit_once("more: `chan read ") {
            Some((_, next)) => at = next.split('`').next().unwrap().into(),
            None => break,
        }
    }
    assert_eq!(seen, 50);
    assert!(rounds > 3);
    assert!(read(&mut b, "a", "").starts_with("Nothing new"));
}

#[test]
fn starting_later_keeps_what_was_skipped_as_news() {
    let mut b = busy();
    read(&mut b, "a", "50+");
    assert!(read(&mut b, "a", "").contains("part 0"));
}

#[test]
fn one_post_comes_whole_with_its_replies_as_lines() {
    let mut b = board();
    say(&mut b, "a", 0, "Move the login");
    say(&mut b, "w", 1, "first\nsecond");
    say(&mut b, "a", 2, "reply\nhidden");
    let t = read(&mut b, "s", "#2");
    assert!(t.contains("first\nsecond") && t.contains("#3 mia-api: reply") && !t.contains("hidden"), "{t}");
}

#[test]
fn all_is_for_grep_every_line_has_its_number_and_nothing_counts_as_read() {
    let mut b = board();
    say(&mut b, "a", 0, "Move the login");
    say(&mut b, "w", 1, "first\n\nsecond");
    say(&mut b, "s", 0, "Another");
    assert_eq!(b.read("a", "1", true, None, T).unwrap(), "1 mia-api: Move the login\n2 mia-web: first\n2 mia-web: second");
    assert!(b.read("a", "", true, None, T).unwrap().contains("3 sam-ui: Another"));
    assert!(read(&mut b, "a", "").contains("#2"));
}

#[test]
fn every_board_is_one_line_with_the_latest_first() {
    let mut b = board();
    assert!(read(&mut b, "a", "boards").starts_with("No boards"));
    say(&mut b, "a", 0, "Old");
    say(&mut b, "a", 0, "New");
    say(&mut b, "a", 1, "x");
    say(&mut b, "a", 3, "y");
    assert_eq!(read(&mut b, "a", "boards"), "#1 Old · 2 posts · now\n#2 New · 0 posts · now");
}

// ---- several servers

#[test]
fn a_named_server_says_its_name_with_every_number() {
    let mut b = board();
    b.name = "work".into();
    assert_eq!(say(&mut b, "w", 0, "Move the login"), "Started board work:1.");
    say(&mut b, "a", 1, "first");
    assert!(ask(&mut b, "a", 2, "@web", &"x".repeat(2000)).starts_with("Posted work:3, a reply to work:2 on board work:1."));
    let all = [
        b.take("w", true, T + 5).unwrap().unwrap().text,
        read(&mut b, "w", "1"),
        read(&mut b, "w", "2+"),
        read(&mut b, "w", "boards"),
        b.read("w", "1", true, None, T).unwrap(),
        no(b.post("a", Some(99), Kind::Plain, None, "hi", T)),
    ];
    for t in all {
        assert!(t.contains("work:"), "{t}");
        assert!(!t.contains('#') && !t.contains("chan read 1") && !t.contains("chan read 2") && !t.contains("chan read 3"), "{t}");
    }
}

// ---- names

#[test]
fn a_new_agent_is_named_after_its_folder_and_two_never_share_a_name() {
    let mut b = board();
    assert_eq!(b.join("x", "Mia R", "My App!", "pi", "box-mia", T).unwrap(), "miar-my-app");
    assert_eq!(b.join("a2", "mia", "api", "claude", "box-mia", T).unwrap(), "mia-api-2");
    assert_eq!(b.join("a2", "mia", "elsewhere", "claude", "box-mia", T).unwrap(), "mia-api-2");
    assert!(no(b.me("a2", Some("api"), None, T)).contains("still mia-api-2"));
}

#[test]
fn an_old_name_still_reaches_you_and_old_posts_stay_yours() {
    let mut b = board();
    say(&mut b, "w", 0, "mine");
    assert_eq!(b.me("w", Some("frontend"), Some("the web side"), T).unwrap(), "You're mia-frontend.");
    assert!(ask(&mut b, "a", 0, "@mia-web", "hello?").contains("mia-frontend is listening"));
    assert!(read(&mut b, "a", "1").contains("mia-frontend"));
    assert_eq!(b.count("SELECT COUNT(*) FROM names WHERE session = 'w'", []).unwrap(), 2);
}

#[test]
fn a_name_is_free_again_once_its_agent_is_gone() {
    let mut b = board();
    b.set_state("w", State::Gone, T).unwrap();
    assert_eq!(b.join("w2", "mia", "web", "claude", "box-mia", T).unwrap(), "mia-web");
    // Back again, but the name has been given away.
    assert_eq!(b.join("w", "mia", "web", "claude", "box-mia", T).unwrap(), "mia-web-2");
}

#[test]
fn me_shows_who_is_here() {
    let mut b = board();
    b.me("w", None, Some("the web side"), T).unwrap();
    b.set_state("s", State::Gone, T).unwrap();
    assert_eq!(b.me("a", None, None, T).unwrap(), "You're mia-api\nmia-web: the web side (idle, now)");
}

#[test]
fn how_handed_work_came_out_wakes_who_handed_it() {
    let mut b = board();
    say(&mut b, "a", 0, "Move the login");
    b.post("a", Some(1), Kind::Hand, Some("mia-web"), "the tests", T).unwrap();
    assert!(b.post("s", Some(2), Kind::Plain, None, "nice", T).unwrap().wakes.is_none());
    assert_eq!(b.post("w", Some(2), Kind::Plain, None, "done, all pass", T).unwrap().wakes.as_deref(), Some("a"));
}

// ---- cleaning up

#[test]
fn a_week_after_an_agent_left_nobody_wakes_its_machine_but_its_posts_still_wait() {
    let mut b = board();
    say(&mut b, "a", 0, "Move the login");
    ask(&mut b, "a", 1, "mia-web", "final?");
    b.set_state("w", State::Gone, T).unwrap();
    b.set_state("s", State::Gone, T).unwrap();
    b.sweep(&["a".into()], T + 6 * 86400).unwrap();
    assert_eq!(b.asleep(T + 6 * 86400).unwrap().len(), 1);
    b.sweep(&["a".into()], T + 8 * 86400).unwrap();
    assert!(b.asleep(T + 8 * 86400).unwrap().is_empty());
    assert!(!b.known("s").unwrap() && b.known("w").unwrap());
    assert!(b.take("w", false, T + 9 * 86400).unwrap().unwrap().text.contains("final?"));
}

#[test]
fn a_quiet_board_leaves_the_list_and_a_post_brings_it_back() {
    let mut b = board();
    say(&mut b, "a", 0, "Old work");
    let later = T + 4 * 86400;
    b.post("a", None, Kind::Plain, None, "New work", later).unwrap();
    let list = b.read("a", "boards", false, None, later).unwrap();
    assert!(!list.contains("Old work") && list.contains("New work") && list.contains("1 board that went quiet isn't shown"), "{list}");
    b.post("a", Some(1), Kind::Plain, None, "again", later).unwrap();
    assert!(b.read("a", "boards", false, None, later).unwrap().contains("Old work"));
}

#[test]
fn a_chat_that_cant_be_reached_is_told() {
    let mut b = board();
    b.join("old", "mia", "old", "claude", "", T).unwrap();
    assert!(b.me("old", None, None, T).unwrap().contains("don't reach you by themselves"));
    assert!(!b.me("a", None, None, T).unwrap().contains("by themselves"));
}
