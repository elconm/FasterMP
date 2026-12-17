//! One build for everyone on a server: what a server that wants its own
//! build says to a game on another, and how a game reads it.
//!
//! A build number is what the game claims, as everywhere else: this keeps
//! honest games on one build, it is no proof of what runs.

use std::path::Path;
use std::time::Duration;

/// The oldest build a game goes back to because a server asks: the first
/// one that knows to stay on a server's build (an older one would update
/// itself straight back). A server is not trusted to choose a game's build
/// freely either: every release is signed, but an old one has the bugs that
/// were fixed since. Raise this when a build must never be gone back to.
pub const OLDEST: u32 = 193;

/// Beside `sixm.dll`: the build of the server the player plays on, while
/// that server lets in only its own. The game's updater and the launcher
/// leave FasterMP on that build while this says so.
pub const PIN_FILE: &str = "sixm-server-build.txt";
/// A note not renewed for this long is of a server no longer played on.
pub const PIN_LASTS: Duration = Duration::from_secs(3 * 24 * 60 * 60);

/// The build FasterMP stays on, by the note in `mods`.
pub fn pinned(mods: &Path) -> Option<u32> {
    let file = mods.join(PIN_FILE);
    // A clock set back makes the note look new: it then lasts a while longer.
    let age = std::fs::metadata(&file)
        .ok()?
        .modified()
        .ok()?
        .elapsed()
        .unwrap_or_default();
    if age > PIN_LASTS {
        return None;
    }
    std::fs::read_to_string(file)
        .ok()?
        .trim()
        .parse()
        .ok()
        .filter(|build| *build > 0)
}

/// Writes or renews the note: FasterMP stays on `build`.
pub fn pin(mods: &Path, build: u32) -> std::io::Result<()> {
    std::fs::write(mods.join(PIN_FILE), format!("{build}\n"))
}

/// Takes the note away: FasterMP follows the releases again.
pub fn unpin(mods: &Path) {
    let _ = std::fs::remove_file(mods.join(PIN_FILE));
}

const BEGINS: &str = "This server runs SixM build ";

/// What a server on build `server` says to a game on another build (or one
/// that names none). Games from before this check show it as it is, so it
/// must read well alone; later ones find the build in it ([`wanted`]).
pub fn refusal(server: u32, yours: Option<u32>) -> String {
    let yours = yours.map_or_else(|| "an older one".to_owned(), |b| format!("build {b}"));
    format!(
        "{BEGINS}{server}, yours is {yours}. Everyone here plays on the server's build: a current FasterMP changes to it by itself and joins again. If yours doesn't, press F9, type `update now`, then restart the game."
    )
}

/// The build a refusal asks for, if it is one of [`refusal`]'s.
pub fn wanted(reason: &str) -> Option<u32> {
    let rest = reason.strip_prefix(BEGINS)?;
    let digits = rest.split(|c: char| !c.is_ascii_digit()).next()?;
    digits.parse().ok().filter(|b| *b > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_oldest_build_gone_back_to_is_no_further_than_the_next() {
        // `OLDEST` is the build this change ships in. Before that release it
        // is one ahead of `BUILD`; once the release raises `BUILD` it is that
        // build or an older one. Set further ahead, no released build could
        // be changed to at all. Shipping under another number means setting
        // `OLDEST` to that number: this test can't see a release that went
        // out in between without the change.
        assert!(
            OLDEST <= crate::BUILD + 1,
            "OLDEST ({OLDEST}) is past the next build ({})",
            crate::BUILD + 1
        );
    }

    #[test]
    fn a_game_reads_the_build_a_server_asks_for() {
        assert_eq!(wanted(&refusal(193, Some(195))), Some(193));
        assert_eq!(wanted(&refusal(4_000_000, None)), Some(4_000_000));
        assert!(refusal(193, Some(195)).contains("yours is build 195"));
        assert!(refusal(193, None).contains("yours is an older one"));
        for other in [
            "",
            "This server runs SixM build ",
            "This server runs SixM build x",
            "This server runs SixM build 0.",
            "the server is full",
            "Your SixM (build 1) is older than build 2.",
        ] {
            assert_eq!(wanted(other), None, "{other}");
        }
    }

    #[test]
    fn the_note_holds_a_build_until_it_is_taken_away_or_grows_old() {
        let dir = std::env::temp_dir().join(format!("sixm-pin-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(pinned(&dir), None);
        pin(&dir, 193).unwrap();
        assert_eq!(pinned(&dir), Some(193));
        pin(&dir, 195).unwrap();
        assert_eq!(pinned(&dir), Some(195));
        let file = std::fs::File::options()
            .write(true)
            .open(dir.join(PIN_FILE))
            .unwrap();
        file.set_modified(std::time::SystemTime::now() - PIN_LASTS - Duration::from_secs(60))
            .unwrap();
        drop(file);
        assert_eq!(pinned(&dir), None, "not renewed for days");
        pin(&dir, 195).unwrap();
        unpin(&dir);
        assert_eq!(pinned(&dir), None);
        for junk in ["", "0", "build 5", "-3"] {
            std::fs::write(dir.join(PIN_FILE), junk).unwrap();
            assert_eq!(pinned(&dir), None, "{junk}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
