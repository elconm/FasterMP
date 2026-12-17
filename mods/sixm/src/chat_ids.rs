//! Player IDs by names in text chat (the settings), as `Ann #5: hello`:
//! off unless `chat-ids.txt` is kept. The chat resource asks for it each
//! time it draws (`chat.show_ids`), so a change shows at once.
use larp_mod_api::Mod;
use std::sync::atomic::{AtomicBool, Ordering};

/// The bundled chat resource, the only one that can ask.
pub const RESOURCE: &str = "chat";

const ON_FILE: &str = "chat-ids.txt";
static ON: AtomicBool = AtomicBool::new(false);

/// Reads whether IDs are shown; once, at load.
pub fn load(m: &Mod) {
    ON.store(m.data_dir().join(ON_FILE).exists(), Ordering::Relaxed);
}

/// Whether chat shows each player's ID by their name.
pub fn shown() -> bool {
    ON.load(Ordering::Relaxed)
}

/// Shows or hides IDs in chat, and keeps the choice.
pub fn set_shown(m: &Mod, on: bool) -> Result<String, String> {
    keep(&m.data_dir(), on).map_err(|e| format!("couldn't save that: {e}"))?;
    ON.store(on, Ordering::Relaxed);
    Ok(if on {
        "Chat shows each player's ID by their name."
    } else {
        "Chat shows names only."
    }
    .into())
}

fn keep(dir: &std::path::Path, on: bool) -> std::io::Result<()> {
    let file = dir.join(ON_FILE);
    if on {
        std::fs::create_dir_all(dir)?;
        std::fs::write(file, "Player IDs in chat turned on in FasterMP's settings.\n")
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
    fn showing_ids_is_kept_in_a_file() {
        let dir = std::env::temp_dir().join(format!("sixm-chat-ids-{}", std::process::id()));
        // Off twice over is no error, even before the folder is made.
        keep(&dir, false).unwrap();
        keep(&dir, true).unwrap();
        assert!(dir.join(ON_FILE).exists());
        keep(&dir, false).unwrap();
        assert!(!dir.join(ON_FILE).exists());
        let _ = std::fs::remove_dir_all(dir);
    }
}
