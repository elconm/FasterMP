//! Whether other players may ask this one for a paired gesture (hold hands,
//! kiss): on unless `gesture-asks-off.txt` is kept. With it off, an ask is
//! declined on this client without a prompt, the same way an ask that can't
//! be taken is: the asker sees it end as if it was turned down.
use larp_mod_api::Mod;
use std::sync::atomic::{AtomicBool, Ordering};

const OFF_FILE: &str = "gesture-asks-off.txt";
static ON: AtomicBool = AtomicBool::new(true);

/// Reads whether asks are let through; once, at load.
pub fn load(m: &Mod) {
    ON.store(!m.data_dir().join(OFF_FILE).exists(), Ordering::Relaxed);
}

/// Whether other players may ask this one for gestures.
pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// Whether an incoming ask is shown (`true`) or declined at once.
pub(crate) fn shows_asks(allowed: bool) -> bool {
    allowed
}

/// Lets asks through or stops them, and keeps the choice.
pub fn set_on(m: &Mod, on: bool) -> Result<String, String> {
    keep(&m.data_dir(), on).map_err(|e| format!("couldn't save that: {e}"))?;
    ON.store(on, Ordering::Relaxed);
    Ok(if on {
        "Players nearby can ask you to hold hands or kiss."
    } else {
        "Asks to hold hands or kiss are declined without asking you."
    }
    .into())
}

fn keep(dir: &std::path::Path, on: bool) -> std::io::Result<()> {
    let file = dir.join(OFF_FILE);
    if on {
        match std::fs::remove_file(file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    } else {
        std::fs::create_dir_all(dir)?;
        std::fs::write(
            file,
            "Gesture asks from other players turned off in FasterMP's settings.\n",
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asks_are_shown_only_while_allowed() {
        assert!(shows_asks(true));
        assert!(!shows_asks(false));
    }

    #[test]
    fn turning_asks_off_is_kept_in_a_file() {
        let own = tempfile::tempdir().unwrap();
        let dir = own.path().to_path_buf();
        keep(&dir, true).unwrap();
        assert!(!dir.join(OFF_FILE).exists());
        keep(&dir, false).unwrap();
        assert!(dir.join(OFF_FILE).exists());
        keep(&dir, true).unwrap();
        assert!(!dir.join(OFF_FILE).exists());
    }
}
