//! Nude characters dressed on this player's screen (the settings): off unless
//! `hide-nudity.txt` is kept. Nothing is sent: other players see what each
//! player chose.
//!
//! Twice a second, the people the game has made (other players, shared and
//! script characters, the crowd), but this player, is looked over, and the
//! nude get a t-shirt and bottoms (see `outfit::cover`). They keep their own
//! model, skin, face and hair. Turned off, what was put on comes off again;
//! a nude man's genitals, taken off under the bottoms, come back only when he
//! is made again.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use larp_mod_api::{Mod, game};

const ON_FILE: &str = "hide-nudity.txt";
static ON: AtomicBool = AtomicBool::new(false);

/// Reads whether nudity is hidden; once, at load.
pub fn load(m: &Mod) {
    ON.store(m.data_dir().join(ON_FILE).exists(), Ordering::Relaxed);
}

/// Whether nude characters are dressed on this player's screen.
pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// Hides nudity or stops, and keeps the choice.
pub fn set_on(m: &Mod, on: bool) -> Result<String, String> {
    keep(&m.data_dir(), on).map_err(|e| format!("couldn't save that: {e}"))?;
    ON.store(on, Ordering::Relaxed);
    Ok(if on {
        "Nude characters wear clothes on your screen."
    } else {
        "Characters show as their players chose."
    }
    .into())
}

fn keep(dir: &std::path::Path, on: bool) -> std::io::Result<()> {
    let file = dir.join(ON_FILE);
    if on {
        std::fs::create_dir_all(dir)?;
        std::fs::write(file, "Nudity hidden in FasterMP's settings.\n")
    } else {
        match std::fs::remove_file(file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }
}

const LOOK_AGAIN: Duration = Duration::from_millis(500);

/// When everyone was last looked over, and whether it was on then.
static LOOKED: Mutex<(Option<Instant>, bool)> = Mutex::new((None, false));

/// Twice a second while on: the nude dressed. When turned off: what was put
/// on taken off again, until it's read back gone.
pub(crate) fn tick(m: &Mod) {
    let now = Instant::now();
    let on = on();
    {
        let mut looked = LOOKED.lock().unwrap_or_else(|e| e.into_inner());
        let (at, was) = *looked;
        if !on && !was {
            return;
        }
        if at.is_some_and(|at| now.saturating_duration_since(at) < LOOK_AGAIN) {
            return;
        }
        *looked = (Some(now), on);
    }
    if !on {
        // Kept going while anything of ours is still read back on them.
        let left = crate::outfit::cover_undo(m);
        LOOKED.lock().unwrap_or_else(|e| e.into_inner()).1 = left;
        return;
    }
    let Some(peds) = crate::pool::peds() else { return };
    // This player, and their own body while they play another: theirs to see.
    let skip: Vec<_> = peds
        .iter()
        .copied()
        .filter(|&g| Some(g) == game::player_ped(m) || crate::skin::is_own(g))
        .collect();
    crate::outfit::cover_tick(m, &peds, &skip);
}

/// FasterMP unloading: everyone as they were. Queued applies are cancelled
/// and the filter's session ended before the last pass, so nothing lent can
/// go on after it.
pub(crate) fn unload(m: &Mod) {
    crate::outfit::clear_queue();
    crate::outfit::cover_unload(m);
}

/// For the `nudity` command.
pub(crate) fn report() -> String {
    format!(
        "hide nudity {}: {}",
        if on() { "on" } else { "off" },
        crate::outfit::cover_report()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hiding_is_kept_in_a_file() {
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
