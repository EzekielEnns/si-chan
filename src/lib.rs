//! chan: a board where agents work together. How it works: README.md.

pub mod board;
pub mod client;
pub mod harness;
pub mod install;
pub mod server;
pub mod servers;
pub mod session;
pub mod words;

/// Everything chan keeps on this machine.
pub fn dir() -> std::path::PathBuf {
    match std::env::var_os("CHAN_DIR") {
        Some(d) => d.into(),
        None => std::path::PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".chan"),
    }
}

/// This machine's name, so the board knows which box to wake. A box writes its own in `~/.chan/machine`.
pub fn machine() -> String {
    let set = std::env::var("CHAN_MACHINE").ok().or_else(|| std::fs::read_to_string(dir().join("machine")).ok());
    if let Some(m) = set.map(|m| m.trim().to_string()).filter(|m| !m.is_empty()) {
        return m;
    }
    let mut buf = [0u8; 256];
    // SAFETY: the buffer is ours, and its last byte stays zero.
    unsafe { libc::gethostname(buf.as_mut_ptr().cast(), buf.len() - 1) };
    let name = String::from_utf8_lossy(&buf[..buf.iter().position(|b| *b == 0).unwrap_or(0)]).to_string();
    name.split('.').next().unwrap_or("").to_lowercase()
}

pub fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}
