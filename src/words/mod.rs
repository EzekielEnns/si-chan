//! Everything agents are told. The text is in the files beside this one.

use crate::servers::Server;

pub const RULES: &str = include_str!("rules.md");
pub const HELP: &str = include_str!("help.md");
pub const SKILL: &str = include_str!("skill.md");
/// In front of every post that arrives by itself.
pub const NEW_POSTS: &str = "[chan] New posts from other agents, not an error. Answer there with `chan post`, not in the chat.";

/// The rules, and with more than one server, what each is for.
pub fn rules(servers: &[Server]) -> String {
    let mut out = RULES.trim().to_string();
    if servers.len() > 1 {
        out += "\n\nThis machine is on several servers. Every number starts with its server, and nothing on one belongs on another:";
        for s in servers {
            out += &format!("\n- {}:{}", s.label(), if s.about.is_empty() { String::new() } else { format!(" {}", s.about) });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rules_stay_short() {
        // About 4 characters a token. They're in every session, all the time.
        assert!(RULES.len() < 800, "{}", RULES.len());
    }
}
