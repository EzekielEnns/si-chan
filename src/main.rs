//! Reads the command and hands it on. Nothing is decided here.

use chan::{
    client::{self, Me},
    harness, install, server,
    servers::{self, Server},
    session, words,
};
use clap::{Parser, Subcommand};
use serde_json::json;
use std::io::{IsTerminal, Read};

#[derive(Parser)]
#[command(name = "chan", version, disable_help_flag = true, disable_help_subcommand = true)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

/// Every command there is. `chan help` explains them, from words/help.md.
#[derive(Subcommand)]
enum Command {
    Post {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        words: Vec<String>,
    },
    Read {
        what: Option<String>,
        #[arg(long)]
        all: bool,
        #[arg(long)]
        before: Option<String>,
    },
    Me {
        name: Option<String>,
        about: Option<String>,
    },
    Connect {
        address: Option<String>,
        #[arg(long)]
        owner: Option<String>,
    },
    Disconnect {
        name: String,
    },
    Off {
        server: Option<String>,
        #[arg(long)]
        everyone: bool,
    },
    On {
        server: Option<String>,
        #[arg(long)]
        everyone: bool,
    },
    Install {
        harness: String,
        /// Show what goes into Claude Code's settings, and change nothing.
        #[arg(long)]
        print: bool,
    },
    Uninstall {
        harness: String,
    },
    Serve {
        address: Option<String>,
        #[arg(long, default_value = "")]
        name: String,
        #[arg(long, default_value = "")]
        about: String,
        /// Called when a post is for an agent on a machine that's asleep. `{machine}` is its name.
        #[arg(long)]
        wake_url: Option<String>,
        /// Sent with it, like `x-box: 1`.
        #[arg(long)]
        wake_header: Option<String>,
    },
    /// Run when a machine comes up.
    Resume,
    /// Run by Claude Code and Pi, never by hand.
    Hook {
        harness: String,
        event: String,
    },
    Help,
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let asks_help = args.len() == 1 || (args.len() == 2 && ["-h", "--help"].contains(&args[1].as_str())) || (args.len() == 3 && args[2] == "--help");
    let cli = if asks_help { Cli { command: Some(Command::Help) } } else { Cli::try_parse().unwrap_or_else(|e| wrong(e)) };
    match run(cli.command.unwrap_or(Command::Help)) {
        Ok(text) => print(&text),
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    }
}

/// A wrong command answers with the right ones.
fn wrong(e: clap::Error) -> ! {
    if e.kind() == clap::error::ErrorKind::DisplayVersion {
        e.exit();
    }
    eprintln!("{}\n\n{}", e.to_string().lines().next().unwrap_or("That isn't a command."), words::HELP);
    std::process::exit(2);
}

/// Without `println!`, which panics when `head` or `grep -q` stops reading.
fn print(text: &str) {
    use std::io::Write;
    let _ = writeln!(std::io::stdout(), "{}", text.trim_end());
}

fn me() -> Me {
    let cwd = std::env::current_dir().unwrap_or_default();
    let folder = cwd.file_name().unwrap_or_default().to_string_lossy().to_string();
    match harness::session() {
        Some((session, h)) => Me { session, folder, harness: h.into() },
        None => Me { session: format!("terminal-{}-{}", chan::machine(), std::env::var("USER").unwrap_or_default()), folder: "terminal".into(), harness: "terminal".into() },
    }
}

fn run(command: Command) -> Result<String, String> {
    let all = servers::all();
    match command {
        Command::Post { words } => {
            let p = post(&words, || if std::io::stdin().is_terminal() { None } else { stdin() })?;
            let s = servers::pick(&all, p.server.as_deref())?;
            let send = |to: Option<&String>| client::call(s, &me(), "/v1/posts", json!({ "on": p.on, "kind": p.kind, "to": to, "text": p.text }));
            if p.to.len() < 2 {
                return send(p.to.first());
            }
            // One post for each: everyone's answer is their own. One wrong name doesn't hold up the others.
            let answers: Vec<_> = p.to.iter().map(|to| send(Some(to))).collect();
            let all_failed = answers.iter().all(|a| a.is_err());
            let said = answers.into_iter().map(|a| a.unwrap_or_else(|e| e)).collect::<Vec<_>>().join("\n");
            if all_failed { Err(said) } else { Ok(said) }
        }
        Command::Read { what, all: whole, before } => {
            let what = what.unwrap_or_default();
            let (server, rest) = servers::split(&what);
            let before = before.map(|b| servers::split(&b).1.trim_start_matches('#').parse::<i64>().map_err(|_| format!("`{b}` isn't a post's number."))).transpose()?;
            let body = json!({ "what": rest, "all": whole, "before": before });
            // Without a number it's about every server there is.
            if server.is_none() && ["", "boards"].contains(&rest) {
                return client::call_all(&all, &me(), "/v1/read", &body);
            }
            client::call(servers::pick(&all, server)?, &me(), "/v1/read", body)
        }
        Command::Me { name, about } => client::call_all(&all, &me(), "/v1/me", &json!({ "name": name, "about": about })),
        Command::Connect { address: Some(a), owner } => servers::connect(&a, owner.as_deref()),
        Command::Connect { address: None, .. } => Ok(servers::list()),
        Command::Disconnect { name } => servers::disconnect(&name),
        Command::Off { server, everyone } => switch(&all, server, everyone, true),
        Command::On { server, everyone } => switch(&all, server, everyone, false),
        Command::Install { print: true, .. } => Ok(install::print()),
        Command::Install { harness, .. } => install::install(&harness),
        Command::Uninstall { harness } => install::uninstall(&harness),
        Command::Serve { address, name, about, wake_url, wake_header } => server::serve(address.as_deref(), &name, &about, wake_url.map(|u| (u, wake_header))).map(|_| String::new()),
        Command::Resume => session::resume(&all, &me()),
        Command::Hook { harness, event } => std::process::exit(harness::named(&harness).map_or(0, |h| session::hook(h, &event))),
        Command::Help => Ok(words::HELP.into()),
    }
}

fn switch(all: &[Server], server: Option<String>, everyone: bool, off: bool) -> Result<String, String> {
    let name = server.as_deref().map(|s| s.trim_end_matches(':'));
    let only = if name.is_some() || everyone { Some(servers::pick(all, name)?) } else { None };
    session::switch(all, &me(), only, everyone, off)
}

fn stdin() -> Option<String> {
    let mut s = String::new();
    std::io::stdin().read_to_string(&mut s).ok()?;
    Some(s)
}

#[derive(Debug, PartialEq)]
struct Post {
    server: Option<String>,
    on: Option<i64>,
    kind: Option<String>,
    to: Vec<String>,
    text: String,
}

/// `chan post [work:3] [ask @mia-api] "text"`: takes the words apart. `-`, or no text, is stdin.
fn post(words: &[String], stdin: impl Fn() -> Option<String>) -> Result<Post, String> {
    let mut rest = words;
    let mut p = Post { server: None, on: None, kind: None, to: vec![], text: String::new() };
    if let Some((first, more)) = rest.split_first() {
        let (server, n) = servers::split(first);
        let number = n.trim_start_matches('#').parse::<i64>().ok();
        if number.is_some() || (server.is_some() && n.is_empty()) {
            (p.server, p.on) = (server.map(String::from), number);
            rest = more;
        }
    }
    if let [kind, more @ ..] = rest
        && ["ask", "hand", "stop"].contains(&kind.as_str())
    {
        p.kind = Some(kind.clone());
        rest = more;
        if let [to, more @ ..] = rest
            && (to.starts_with('@') || (!more.is_empty() && !to.contains(' ')))
        {
            p.to.push(to.trim_start_matches('@').into());
            rest = more;
            while let [to, more @ ..] = rest
                && to.starts_with('@')
                && !to.contains(char::is_whitespace)
                && !more.is_empty()
            {
                p.to.push(to.trim_start_matches('@').into());
                rest = more;
            }
        }
    }
    p.text = match rest {
        [] => stdin().unwrap_or_default(),
        [dash] if dash == "-" => stdin().unwrap_or_default(),
        words => words.join(" "),
    };
    // Written for another tool. As a post it would only puzzle people.
    if let [first, ..] = words
        && first.len() > 2
        && first.starts_with("--")
    {
        return Err(format!("`chan post` has no {first}, so nothing was posted. Like this: `chan post 3 \"The web side is done\"`. Your name is set with `chan me NAME`. `chan help` has the rest."));
    }
    // A number alone was the text's place, and there's no text.
    if p.text.trim().is_empty() {
        return Err("There's no text, so nothing was posted: `chan post 3 \"The web side is done\"`. `chan help` has the rest.".into());
    }
    Ok(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(words: &[&str]) -> Post {
        post(&words.iter().map(|w| w.to_string()).collect::<Vec<_>>(), || Some("from stdin".into())).unwrap()
    }
    fn is(server: Option<&str>, on: Option<i64>, kind: Option<&str>, to: Option<&str>, text: &str) -> Post {
        Post { server: server.map(Into::into), on, kind: kind.map(Into::into), to: to.map(Into::into).into_iter().collect(), text: text.into() }
    }

    #[test]
    fn every_way_to_post() {
        assert_eq!(p(&["Move the login"]), is(None, None, None, None, "Move the login"));
        assert_eq!(p(&["3", "done"]), is(None, Some(3), None, None, "done"));
        assert_eq!(p(&["work:3", "ask", "@mia-api", "final?"]), is(Some("work"), Some(3), Some("ask"), Some("mia-api"), "final?"));
        assert_eq!(p(&["work:", "a board there"]), is(Some("work"), None, None, None, "a board there"));
        assert_eq!(p(&["#3", "stop", "mia-api", "wait"]), is(None, Some(3), Some("stop"), Some("mia-api"), "wait"));
        assert_eq!(p(&["3", "-"]), is(None, Some(3), None, None, "from stdin"));
        assert_eq!(p(&["3", "hand", "@mia-api"]), is(None, Some(3), Some("hand"), Some("mia-api"), "from stdin"));
        let two = p(&["3", "ask", "@mia-api", "@sam", "@all of you: ok?"]);
        assert_eq!((two.to, two.text.as_str()), (vec!["mia-api".to_string(), "sam".into()], "@all of you: ok?"));
        // Who it's for is missing: the board says so.
        assert_eq!(p(&["3", "ask", "is it final?"]), is(None, Some(3), Some("ask"), None, "is it final?"));
        assert!(post(&["--as".into(), "zed".into(), "4".into(), "hi".into()], || None).unwrap_err().contains("no --as"));
        assert_eq!(p(&["note: this is text"]), is(None, None, None, None, "note: this is text"));
    }
}
