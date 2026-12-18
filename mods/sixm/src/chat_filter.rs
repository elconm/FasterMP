//! Swearing starred out of text chat (the settings), as `what the f***`:
//! off unless `chat-filter.txt` is kept. Only on this player's screen: the
//! chat resource asks for it each time it draws (`chat.filter_swearing`)
//! and stars lines out with `chat.masked`, so a change shows at once, on
//! lines already there too.
use larp_mod_api::Mod;
use std::sync::atomic::{AtomicBool, Ordering};

const ON_FILE: &str = "chat-filter.txt";
static ON: AtomicBool = AtomicBool::new(false);

/// Reads whether chat is filtered; once, at load.
pub fn load(m: &Mod) {
    ON.store(m.data_dir().join(ON_FILE).exists(), Ordering::Relaxed);
}

/// Whether swearing is starred out of chat.
pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// Filters chat or stops, and keeps the choice.
pub fn set_on(m: &Mod, on: bool) -> Result<String, String> {
    keep(&m.data_dir(), on).map_err(|e| format!("couldn't save that: {e}"))?;
    ON.store(on, Ordering::Relaxed);
    Ok(if on {
        "Swearing in chat is starred out."
    } else {
        "Chat shows every word as typed."
    }
    .into())
}

fn keep(dir: &std::path::Path, on: bool) -> std::io::Result<()> {
    let file = dir.join(ON_FILE);
    if on {
        std::fs::create_dir_all(dir)?;
        std::fs::write(
            file,
            "Swear filter for text chat turned on in FasterMP's settings.\n",
        )
    } else {
        match std::fs::remove_file(file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filtering_is_kept_in_a_file() {
        // A folder of the test's own, removed with it: never a shared path.
        let own = tempfile::tempdir().unwrap();
        let dir = own.path().to_path_buf();
        keep(&dir, false).unwrap();
        keep(&dir, true).unwrap();
        assert!(dir.join(ON_FILE).exists());
        keep(&dir, false).unwrap();
        assert!(!dir.join(ON_FILE).exists());
    }
}
