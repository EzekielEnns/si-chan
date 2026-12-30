//! Puts chan into Claude Code or Pi, and takes it out again. Leaves everything else in their settings alone.

use crate::{harness::claude, words};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
};

const PI: &str = include_str!("../harness/pi/chan.ts");
const ALLOW: &str = "Bash(chan:*)";

fn home() -> PathBuf {
    std::env::var_os("HOME").unwrap_or_default().into()
}
fn claude_dir() -> PathBuf {
    std::env::var_os("CLAUDE_CONFIG_DIR").map(PathBuf::from).unwrap_or_else(|| home().join(".claude"))
}
fn pi_dir() -> PathBuf {
    std::env::var_os("PI_CODING_AGENT_DIR").map(PathBuf::from).unwrap_or_else(|| home().join(".pi/agent"))
}

/// This program, by the path that stays the same after an update.
fn myself() -> String {
    let me = std::env::current_exe().unwrap_or("chan".into());
    let same = |p: &PathBuf| p.canonicalize().ok().is_some_and(|c| Some(c) == me.canonicalize().ok());
    std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()).map(|d| d.join("chan")).find(same).unwrap_or(me).to_string_lossy().into()
}

fn write(path: &Path, text: &str) -> Result<(), String> {
    let no = |e: std::io::Error| format!("Couldn't write {}: {e}", path.display());
    fs::create_dir_all(path.parent().unwrap_or(Path::new("/"))).map_err(no)?;
    fs::write(path, text).map_err(no)
}

fn settings() -> Result<(PathBuf, Value), String> {
    let path = claude_dir().join("settings.json");
    let text = fs::read_to_string(&path).unwrap_or_default();
    let v = if text.trim().is_empty() { json!({}) } else { serde_json::from_str(&text).map_err(|e| format!("{} isn't valid JSON ({e}), so it was left alone.", path.display()))? };
    Ok((path, v))
}
fn save(path: &Path, v: &Value) -> Result<(), String> {
    write(path, &(serde_json::to_string_pretty(v).unwrap_or_default() + "\n"))
        .map_err(|e| format!("{e}. If another tool writes that file, like Nix, add there what `chan install claude --print` shows."))
}

fn ours(hook: &Value) -> bool {
    hook["command"].as_str().is_some_and(|c| c.contains("hook claude ") && c.contains("chan"))
}
/// Takes our hooks out, wherever they are, and what's empty after that.
fn without_ours(v: &mut Value) {
    let Some(hooks) = v["hooks"].as_object_mut() else { return };
    for groups in hooks.values_mut().filter_map(Value::as_array_mut) {
        for g in groups.iter_mut() {
            if let Some(h) = g["hooks"].as_array_mut() {
                h.retain(|h| !ours(h));
            }
        }
        groups.retain(|g| g["hooks"].as_array().is_none_or(|h| !h.is_empty()));
    }
    hooks.retain(|_, g| g.as_array().is_none_or(|g| !g.is_empty()));
}

/// What goes into Claude Code's settings, for those who write them another way.
pub fn print() -> String {
    serde_json::to_string_pretty(&json!({ "hooks": claude::hooks(&myself()), "permissions": { "allow": [ALLOW] } })).unwrap_or_default()
}

/// Safe to run again: it replaces what it added before.
pub fn install(harness: &str) -> Result<String, String> {
    match harness {
        "claude" => {
            let (path, mut v) = settings()?;
            let old = v.clone();
            without_ours(&mut v);
            if !v.is_object() || !v["hooks"].is_object() && !v["hooks"].is_null() {
                return Err(format!("{} doesn't look like Claude Code's settings, so it was left alone.", path.display()));
            }
            for (event, groups) in claude::hooks(&myself()).as_object().into_iter().flatten() {
                let list = &mut v["hooks"][event];
                if list.is_null() {
                    *list = json!([]);
                }
                if let (Some(l), Some(g)) = (list.as_array_mut(), groups.as_array()) {
                    l.extend(g.iter().cloned());
                }
            }
            if v["permissions"].is_null() {
                v["permissions"] = json!({});
            }
            if v["permissions"]["allow"].is_null() {
                v["permissions"]["allow"] = json!([]);
            }
            if let Some(a) = v["permissions"]["allow"].as_array_mut()
                && !a.iter().any(|x| x == ALLOW)
            {
                a.push(json!(ALLOW));
            }
            if v != old {
                save(&path, &v)?;
            }
            write(&claude_dir().join("skills/chan/SKILL.md"), words::SKILL)?;
            Ok("chan is in Claude Code: the hooks, the skill, and leave to run `chan` without asking. Chats you open from now on have it.".into())
        }
        "pi" => {
            write(&pi_dir().join("extensions/chan.ts"), &PI.replace("\"chan\"; // the program", &format!("{:?}; // the program", myself())))?;
            write(&pi_dir().join("skills/chan/SKILL.md"), words::SKILL)?;
            Ok("chan is in Pi: the extension and the skill. Sessions you open from now on have it.".into())
        }
        _ => Err("chan works with Claude Code and Pi: `chan install claude` or `chan install pi`.".into()),
    }
}

/// Only what `install` added.
pub fn uninstall(harness: &str) -> Result<String, String> {
    match harness {
        "claude" => {
            let (path, mut v) = settings()?;
            let old = v.clone();
            without_ours(&mut v);
            if v["hooks"].as_object().is_some_and(|h| h.is_empty()) {
                v.as_object_mut().map(|v| v.remove("hooks"));
            }
            if let Some(a) = v["permissions"]["allow"].as_array_mut() {
                a.retain(|x| x != ALLOW);
            }
            if v != old {
                save(&path, &v)?;
            }
            let _ = fs::remove_file(claude_dir().join("skills/chan/SKILL.md"));
        }
        "pi" => {
            let _ = fs::remove_file(pi_dir().join("extensions/chan.ts"));
            let _ = fs::remove_file(pi_dir().join("skills/chan/SKILL.md"));
        }
        _ => return Err("`chan uninstall claude` or `chan uninstall pi`.".into()),
    }
    Ok(format!("chan is out of {harness}. Open chats keep it until you close them."))
}

/// For `chan connect`: is it in there, and is the program it runs still where it was?
pub fn check() -> Vec<String> {
    let claude = match settings() {
        Ok((_, v)) => {
            let command = v["hooks"]["Stop"].as_array().into_iter().flatten().flat_map(|g| g["hooks"].as_array().into_iter().flatten()).find(|h| ours(h)).and_then(|h| h["command"].as_str());
            match command.map(|c| c.trim_start_matches('\'').split(" hook claude").next().unwrap_or("").trim_end_matches('\'').to_string()) {
                Some(p) if Path::new(&p).is_file() => "Claude Code: the hooks are in.".into(),
                Some(p) => format!("Claude Code: the hooks run {p}, which isn't there. `chan install claude` fixes that."),
                None => "Claude Code: no hooks, so nothing arrives by itself. `chan install claude` adds them.".into(),
            }
        }
        Err(e) => format!("Claude Code: {e}"),
    };
    let mut out = vec![claude];
    if pi_dir().join("extensions/chan.ts").is_file() {
        out.push("Pi: the extension is in.".into());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_takes_out_only_its_own() {
        let theirs = json!({ "type": "command", "command": "board hook stop" });
        let mut v = json!({ "model": "opus", "hooks": { "Stop": [{ "hooks": [theirs, { "type": "command", "command": "/x/chan hook claude Stop" }] }], "SessionEnd": [{ "hooks": [{ "type": "command", "command": "'/a b/chan' hook claude SessionEnd" }] }] } });
        without_ours(&mut v);
        assert_eq!(v, json!({ "model": "opus", "hooks": { "Stop": [{ "hooks": [theirs] }] } }));
    }
}
