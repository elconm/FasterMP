//! The build a server asks for. A server that lets in only its own build
//! turns a game on another away with a line that names it
//! (`larp_net::same_build`). The game then gets that build's signed
//! `sixm.dll`, newer or older, puts it in place of this one, and joins the
//! server again once it is loaded, saying what it does at each step.
//!
//! A note beside `sixm.dll` names the build while the player's server runs
//! it: the updater here, and the launcher, leave FasterMP on it instead of going
//! back to the latest release. Joining a server that takes any build, or
//! `update now`, ends that.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::Ordering;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use larp_mod_api::{Mod, Tone};
use larp_net::same_build;
use larp_net::update::{Extras, Failure, Progress, exact};

use super::{BUILD, InstallError, KEY};

/// A change of build under way.
struct Change {
    build: u32,
    /// `addr [pin]`: the server to join again.
    server: Option<String>,
    fetch: Option<JoinHandle<Result<Vec<u8>, Failure>>>,
    dll: Option<Vec<u8>>,
    told: Instant,
}

static CHANGE: Mutex<Option<Change>> = Mutex::new(None);
static PROGRESS: Progress = Progress::new();
/// The build the note beside `sixm.dll` names: read at load, kept in step.
static PIN: Mutex<Option<u32>> = Mutex::new(None);
/// How many changes in a row led to this load, and when it loaded.
static ARRIVED: Mutex<Option<(u32, Instant)>> = Mutex::new(None);
/// What to tell the player once the game shows messages again.
static ANNOUNCE: Mutex<Option<String>> = Mutex::new(None);

/// In the mod's data folder, across the reload: `<from> <to> <changes in a row>`.
const CHANGED_FILE: &str = "server-build-change.txt";
/// Changes less than this apart are one after another: a server (or two)
/// sending a game back and forth.
const IN_A_ROW: Duration = Duration::from_secs(10 * 60);
/// So many in a row are done without asking; the next one waits.
const MOST_IN_A_ROW: u32 = 2;

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn mods_dir() -> Option<PathBuf> {
    super::file()?.parent().map(PathBuf::from)
}

/// Where a server's build is fetched to, apart from the updater's own
/// download of the latest.
fn fetched(keep: &Path) -> PathBuf {
    keep.join("server")
}

/// Removes what was fetched for a server. Once that build is in place, or
/// the game plays somewhere that takes the build it has, those megabytes are
/// of no more use; a later change fetches again.
fn clear_fetched_in(keep: &Path) {
    let _ = std::fs::remove_dir_all(fetched(keep));
}

/// Not while a fetch still writes there.
fn clear_fetched() {
    if lock(&CHANGE).as_ref().is_some_and(|c| c.fetch.is_some()) {
        return;
    }
    if let Some(keep) = super::KEEP.get() {
        clear_fetched_in(keep);
    }
}

fn tell(m: &Mod, text: &str, ms: u32, tone: Tone) {
    m.log(&format!("update: {text}"));
    crate::console::line_from(m, "update", text, tone);
    crate::ui::notify(m, text, ms);
}

/// What is done about a server that asks for a build.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Plan {
    /// It asks for none, or for the one that runs.
    Nothing,
    /// That build is in place already: only a restart loads it here.
    Restart,
    /// That build was put in place a moment ago: the host loads it next.
    Reloading,
    /// A change is under way (to that build, or still fetching another).
    Busy(u32),
    /// The player turned updates off.
    Off,
    /// No `sixm.dll` to replace.
    NoFile,
    /// Older than FasterMP goes back to.
    TooOld,
    TooOften,
    /// The updater already has that build.
    Have,
    Get,
}

/// What the choice depends on, beside the build asked for.
#[derive(Clone, Copy, Default)]
struct Given {
    off: bool,
    file: bool,
    /// Put in place in this run, not loaded, and whether that was only a
    /// moment ago (the host has not had its time to load it).
    written: Option<(u32, bool)>,
    /// A change under way, and whether it is still fetching.
    changing: Option<(u32, bool)>,
    /// Downloaded by the updater, not installed.
    waiting: Option<u32>,
    /// Changes in a row that led here.
    in_a_row: u32,
}

fn plan(want: Option<u32>, running: u32, g: Given) -> Plan {
    let Some(want) = want.filter(|w| *w != running) else {
        return Plan::Nothing;
    };
    match g.written {
        Some((build, true)) if build == want => return Plan::Reloading,
        Some((build, false)) if build == want => return Plan::Restart,
        _ => {}
    }
    match g.changing {
        Some((build, _)) if build == want => return Plan::Busy(build),
        // Its thread is joined before another starts.
        Some((build, true)) => return Plan::Busy(build),
        _ => {}
    }
    if g.off {
        Plan::Off
    } else if !g.file {
        Plan::NoFile
    } else if want < same_build::OLDEST {
        Plan::TooOld
    } else if g.in_a_row >= MOST_IN_A_ROW {
        Plan::TooOften
    } else if g.waiting == Some(want) {
        Plan::Have
    } else {
        Plan::Get
    }
}

/// For the server list's join line, which shows 50 characters.
fn hint(plan: Plan) -> Option<&'static str> {
    Some(match plan {
        Plan::Nothing => return None,
        Plan::Restart => "Server's FasterMP build installed. Restart game.",
        Plan::Reloading | Plan::Busy(_) | Plan::Have | Plan::Get => {
            "Getting the server's FasterMP build; rejoins."
        }
        Plan::Off if super::TEST_BUILD.is_some() => "Server needs another build; this is a test build.",
        Plan::Off => "Server needs another FasterMP build; updates off.",
        Plan::NoFile => "Server needs another FasterMP build. See console.",
        Plan::TooOld => "Server's FasterMP build is too old. Ask the host.",
        Plan::TooOften => "Build changed twice already. Try again later.",
    })
}

/// What the player is told, in full.
fn words(plan: Plan, want: u32, running: u32) -> String {
    let asks = format!("This server runs SixM build {want}, yours is build {running}.");
    match plan {
        Plan::Nothing => String::new(),
        Plan::Restart => format!(
            "FasterMP build {want} is installed for this server. Restart the game to use it, then join again."
        ),
        Plan::Reloading => format!(
            "{asks} Build {want} is in place already: FasterMP reloads now and joins the server again by itself."
        ),
        Plan::Busy(build) if build == want => format!(
            "FasterMP is getting build {want} for this server already. It joins the server again by itself when the build is in."
        ),
        Plan::Busy(build) => format!(
            "{asks} FasterMP is still getting build {build} for another server: join again in a moment."
        ),
        Plan::Off if super::TEST_BUILD.is_some() => format!(
            "{asks} This test build can't change to build {want} by itself: join a server that takes any build, or run test-install.bat undo to go back to the release."
        ),
        Plan::Off => format!(
            "{asks} FasterMP would change to the server's build by itself, but its updates are turned off: turn them on in FasterMP's settings and join again, or pick another server."
        ),
        Plan::NoFile => format!(
            "{asks} This FasterMP can't change its build by itself (its file wasn't found): install build {want}, or pick another server."
        ),
        Plan::TooOld => format!(
            "This server runs SixM build {want}, which SixM no longer goes back to (the oldest is build {}). Ask the host to update the server, or pick another.",
            same_build::OLDEST
        ),
        Plan::TooOften => format!(
            "{asks} FasterMP changed its build {MOST_IN_A_ROW} times in a row already and won't again by itself for a few minutes: join again later, or pick another server."
        ),
        Plan::Have | Plan::Get => {
            let how = if want < running {
                "goes back"
            } else {
                "updates"
            };
            format!(
                "{asks} Getting build {want} now: FasterMP {how} to it and joins the server again by itself."
            )
        }
    }
}

/// A server refused the join with `reason`. If it asked for its own build,
/// sees to it, tells the player, and gives the short line for the server
/// list. `server` is `addr [pin]`, to join again.
pub fn refused(m: &Mod, reason: &str, server: Option<String>) -> Option<&'static str> {
    let want = same_build::wanted(reason)?;
    let mut change = lock(&CHANGE);
    let given = {
        let s = super::state();
        Given {
            off: super::off(m),
            file: super::file().is_some(),
            written: s
                .written
                .map(|(build, at)| (build, at.elapsed() < super::RESTART_AFTER)),
            changing: change.as_ref().map(|c| (c.build, c.fetch.is_some())),
            waiting: s.waiting.as_ref().map(|(build, _)| *build),
            in_a_row: lock(&ARRIVED)
                .filter(|(_, at)| at.elapsed() < IN_A_ROW)
                .map_or(0, |(n, _)| n),
        }
    };
    let mut plan = plan(Some(want), BUILD, given);
    if plan == Plan::Nothing {
        return None;
    }
    match plan {
        Plan::Have => {
            let dll = super::state().waiting.take().map(|(_, dll)| dll);
            *change = Some(Change {
                build: want,
                server,
                fetch: None,
                dll,
                told: Instant::now(),
            });
        }
        Plan::Get => {
            let (from, keep) = (super::from(), super::KEEP.get().map(|dir| fetched(dir)));
            PROGRESS.got.store(0, Ordering::Relaxed);
            PROGRESS.total.store(0, Ordering::Relaxed);
            let fetch = std::thread::Builder::new()
                .name("sixm-server-build".into())
                .spawn(move || {
                    let mods = mods_dir();
                    exact(
                        &from,
                        KEY,
                        want,
                        Extras {
                            keep: keep.as_deref(),
                            host_receipts: mods.as_deref(),
                            progress: Some(&PROGRESS),
                        },
                    )
                });
            match fetch {
                Ok(fetch) => {
                    *change = Some(Change {
                        build: want,
                        server,
                        fetch: Some(fetch),
                        dll: None,
                        told: Instant::now(),
                    })
                }
                Err(_) => plan = Plan::NoFile,
            }
        }
        // The updater put that build in a moment ago: joined again once
        // the host has loaded it.
        Plan::Reloading => {
            if let Some(server) = &server {
                crate::net::rejoin_after_reload(m, server);
            }
        }
        // The same change, asked for again: join the server it is for now.
        Plan::Busy(build) if build == want => {
            if let Some(c) = change.as_mut() {
                c.server = server;
            }
        }
        _ => {}
    }
    drop(change);
    let (tone, ms) = if matches!(
        plan,
        Plan::Reloading | Plan::Have | Plan::Get | Plan::Busy(_)
    ) {
        (Tone::Value, 10_000)
    } else {
        (Tone::Warn, 14_000)
    };
    tell(m, &words(plan, want, BUILD), ms, tone);
    hint(plan)
}

/// "12 of 24 MB", or nothing before the size is known.
fn megabytes() -> Option<String> {
    let (got, total) = (
        PROGRESS.got.load(Ordering::Relaxed),
        PROGRESS.total.load(Ordering::Relaxed),
    );
    (total > 0).then(|| format!("{} of {} MB", got >> 20, total.div_ceil(1 << 20)))
}

/// Every tick: carries a change of build on, and says how far it is.
pub(super) fn tick(m: &Mod, playing: bool) {
    if super::LOADED.elapsed() > Duration::from_secs(3)
        && let Some(text) = lock(&ANNOUNCE).take()
    {
        tell(m, &text, 10_000, Tone::Good);
    }
    let mut guard = lock(&CHANGE);
    let Some(change) = guard.as_mut() else { return };
    if change.fetch.as_ref().is_some_and(JoinHandle::is_finished) {
        let got = change.fetch.take().map(|t| t.join());
        match got {
            Some(Ok(Ok(dll))) => change.dll = Some(dll),
            other => {
                let why = match other {
                    Some(Ok(Err(e))) => e.message,
                    _ => "the download stopped".to_owned(),
                };
                let build = change.build;
                *guard = None;
                drop(guard);
                return tell(
                    m,
                    &format!(
                        "FasterMP couldn't get build {build} for this server: {why}. Join the server again to try once more."
                    ),
                    14_000,
                    Tone::Warn,
                );
            }
        }
    }
    let build = change.build;
    if change.fetch.is_some() {
        if !playing
            && change.told.elapsed() >= Duration::from_secs(4)
            && let Some(far) = megabytes()
        {
            change.told = Instant::now();
            crate::ui::notify(
                m,
                &format!("Getting FasterMP build {build} for this server: {far}"),
                4000,
            );
        }
        return;
    }
    // Joined another server meanwhile: its build is the one that counts now.
    if playing {
        *guard = None;
        drop(guard);
        clear_fetched();
        return m.log(&format!(
            "update: build {build} was for a server no longer wanted: left as it is"
        ));
    }
    // As any install: the game settled, and no check of the updater's running.
    if !super::quiet(m) || super::state().check.is_some() {
        if change.told.elapsed() >= Duration::from_secs(6) {
            change.told = Instant::now();
            crate::ui::notify(
                m,
                &format!(
                    "FasterMP build {build} is ready. It goes in once the game has settled, within a minute."
                ),
                6000,
            );
        }
        return;
    }
    let Some(change) = guard.take() else { return };
    drop(guard);
    put_in(m, change);
}

fn put_in(m: &Mod, change: Change) {
    let build = change.build;
    let Some(dll) = change.dll else { return };
    match super::install(&dll) {
        Ok(()) => {
            // For the load that follows: stay on this build, say what
            // happened, and join the server again.
            let in_a_row = lock(&ARRIVED)
                .filter(|(_, at)| at.elapsed() < IN_A_ROW)
                .map_or(0, |(n, _)| n)
                + 1;
            let dir = m.data_dir();
            let _ = std::fs::create_dir_all(&dir);
            let _ = std::fs::write(
                dir.join(CHANGED_FILE),
                format!("{BUILD} {build} {in_a_row}"),
            );
            if let Some(mods) = mods_dir() {
                if let Err(e) = same_build::pin(&mods, build) {
                    m.log(&format!(
                        "update: the note that keeps build {build} was not written: {e}"
                    ));
                }
                *lock(&PIN) = Some(build);
            }
            if let Some(server) = &change.server {
                crate::net::rejoin_after_reload(m, server);
            }
            {
                let mut s = super::state();
                s.install_failed = None;
                s.written = Some((build, Instant::now()));
                s.restart_said = false;
            }
            // In place now: the copy it came from is not needed again.
            clear_fetched();
            super::say(
                m,
                format!(
                    "build {build} written to disk for the server; waiting for the game to reload it"
                ),
            );
            tell(
                m,
                &format!(
                    "FasterMP build {build} is in place. FasterMP reloads now and joins the server again."
                ),
                8000,
                Tone::Good,
            );
        }
        Err(e) => {
            // With the old file gone and not put back, nothing more is tried.
            if e == InstallError::Recovery {
                super::state().install_failed = Some(e);
            }
            let note = e.notice_with(
                build,
                "for this server is not installed",
                "join the server again",
            );
            tell(m, &note, 14_000, Tone::Warn);
        }
    }
}

/// `<from> <to> <changes in a row>`.
fn changed_note(text: &str) -> Option<(u32, u32, u32)> {
    let mut parts = text.split_whitespace().map(str::parse::<u32>);
    let note = (
        parts.next()?.ok()?,
        parts.next()?.ok()?,
        parts.next()?.ok()?,
    );
    parts.next().is_none().then_some(note)
}

/// At load: the note beside `sixm.dll`, and what a change of build left to say.
pub(super) fn start(m: &Mod) {
    *lock(&PIN) = mods_dir().as_deref().and_then(same_build::pinned);
    let path = m.data_dir().join(CHANGED_FILE);
    let fresh = std::fs::metadata(&path)
        .and_then(|md| md.modified())
        .ok()
        .and_then(|t| t.elapsed().ok())
        .is_some_and(|age| age < IN_A_ROW);
    let note = std::fs::read_to_string(&path).ok();
    let _ = std::fs::remove_file(&path);
    if let (true, Some((from, to, in_a_row))) = (fresh, note.as_deref().and_then(changed_note))
        && to == BUILD
    {
        *lock(&ARRIVED) = Some((in_a_row, Instant::now()));
        *lock(&ANNOUNCE) = Some(format!(
            "FasterMP is now build {BUILD}, the build your server runs (it was build {from}). It stays on it while you play there."
        ));
    }
}

/// Joined a server. One that lets in only the build that runs keeps FasterMP on
/// it; any other lets it follow the releases again.
pub fn joined(m: &Mod, same: Option<u32>) {
    // In with the build that runs: nothing fetched for a server is wanted.
    clear_fetched();
    let Some(mods) = mods_dir() else { return };
    let mut pin = lock(&PIN);
    if same == Some(BUILD) {
        if let Err(e) = same_build::pin(&mods, BUILD) {
            m.log(&format!(
                "update: the note that keeps build {BUILD} was not written: {e}"
            ));
        }
        if pin.replace(BUILD) != Some(BUILD) {
            m.log(&format!(
                "update: this server lets in only build {BUILD}: staying on it while you play here"
            ));
        }
    } else if pin.take().is_some() {
        same_build::unpin(&mods);
        m.log("update: this server takes other builds too: following the releases again");
    }
}

/// The build FasterMP stays on rather than the latest: the one the note names,
/// if it is the one that runs, or was put in place (`written`) and loads next.
pub(super) fn held(written: Option<u32>) -> Option<u32> {
    lock(&PIN).filter(|pin| *pin == BUILD || written == Some(*pin))
}

/// Whether a change of build is under way: the updater installs nothing then.
pub(super) fn active() -> bool {
    lock(&CHANGE).is_some()
}

/// `update now`: the player's word counts for more than the note.
pub(super) fn release(m: &Mod) {
    if lock(&PIN).take().is_some() {
        if let Some(mods) = mods_dir() {
            same_build::unpin(&mods);
        }
        m.log("update: asked to update now: no longer staying on the server's build");
    }
}

/// Waits for a download still running, before the DLL goes.
pub(super) fn stop() {
    let fetch = lock(&CHANGE).as_mut().and_then(|c| c.fetch.take());
    if let Some(t) = fetch {
        let _ = t.join();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OLDEST: u32 = same_build::OLDEST;

    #[test]
    fn what_was_fetched_for_a_server_goes_once_it_is_used() {
        let keep = tempfile::tempdir().unwrap();
        let fetched = fetched(keep.path());
        std::fs::create_dir_all(&fetched).unwrap();
        for name in ["sixm.dll", "update.json", "update.sig", "sixm-190-abc.part"] {
            std::fs::write(fetched.join(name), b"for a server").unwrap();
        }
        // The updater's own download of the latest, beside it, stays.
        let latest = keep.path().join("sixm.dll");
        std::fs::write(&latest, b"the latest").unwrap();
        clear_fetched_in(keep.path());
        assert!(!fetched.exists());
        assert_eq!(std::fs::read(&latest).unwrap(), b"the latest");
        // Nothing there: nothing to do.
        clear_fetched_in(keep.path());
    }

    #[test]
    fn a_game_changes_to_the_build_its_server_asks_for() {
        let here = Given {
            file: true,
            ..Given::default()
        };
        let running = OLDEST + 5;
        // Newer or older: fetched. Its own build, or no build asked: nothing.
        assert_eq!(plan(Some(running + 1), running, here), Plan::Get);
        assert_eq!(plan(Some(running - 1), running, here), Plan::Get);
        assert_eq!(plan(Some(OLDEST), running, here), Plan::Get);
        assert_eq!(plan(Some(running), running, here), Plan::Nothing);
        assert_eq!(plan(None, running, here), Plan::Nothing);
        // What the updater downloaded already is used as it is.
        assert_eq!(
            plan(
                Some(running + 1),
                running,
                Given {
                    waiting: Some(running + 1),
                    ..here
                }
            ),
            Plan::Have
        );
        assert_eq!(
            plan(
                Some(running - 1),
                running,
                Given {
                    waiting: Some(running + 1),
                    ..here
                }
            ),
            Plan::Get
        );
    }

    #[test]
    fn a_game_does_not_change_build_where_it_must_not() {
        let here = Given {
            file: true,
            ..Given::default()
        };
        let running = OLDEST + 5;
        assert_eq!(
            plan(Some(running - 1), running, Given { off: true, ..here }),
            Plan::Off,
            "the player turned updates off"
        );
        assert_eq!(
            plan(
                Some(running - 1),
                running,
                Given {
                    file: false,
                    ..here
                }
            ),
            Plan::NoFile
        );
        assert_eq!(
            plan(Some(OLDEST - 1), running, here),
            Plan::TooOld,
            "no server sends a game further back"
        );
        assert_eq!(plan(Some(1), running, here), Plan::TooOld);
        // Sent back and forth: twice by itself, then not.
        assert_eq!(
            plan(
                Some(running - 1),
                running,
                Given {
                    in_a_row: MOST_IN_A_ROW - 1,
                    ..here
                }
            ),
            Plan::Get
        );
        assert_eq!(
            plan(
                Some(running - 1),
                running,
                Given {
                    in_a_row: MOST_IN_A_ROW,
                    ..here
                }
            ),
            Plan::TooOften
        );
        // In place but not loaded (a runner that loads mods only at start):
        // not fetched and written again at every try.
        assert_eq!(
            plan(
                Some(running - 1),
                running,
                Given {
                    written: Some((running - 1, false)),
                    ..here
                }
            ),
            Plan::Restart
        );
        // Put in place a moment ago by the updater, as the join went out:
        // the host loads it next, and the server is joined again after.
        assert_eq!(
            plan(
                Some(running - 1),
                running,
                Given {
                    written: Some((running - 1, true)),
                    ..here
                }
            ),
            Plan::Reloading
        );
        assert_eq!(
            plan(
                Some(running - 2),
                running,
                Given {
                    written: Some((running - 1, true)),
                    ..here
                }
            ),
            Plan::Get
        );
        // One change at a time.
        assert_eq!(
            plan(
                Some(running - 1),
                running,
                Given {
                    changing: Some((running - 1, true)),
                    ..here
                }
            ),
            Plan::Busy(running - 1)
        );
        assert_eq!(
            plan(
                Some(running - 1),
                running,
                Given {
                    changing: Some((running - 1, false)),
                    ..here
                }
            ),
            Plan::Busy(running - 1)
        );
        assert_eq!(
            plan(
                Some(running - 2),
                running,
                Given {
                    changing: Some((running - 1, true)),
                    ..here
                }
            ),
            Plan::Busy(running - 1)
        );
        assert_eq!(
            plan(
                Some(running - 2),
                running,
                Given {
                    changing: Some((running - 1, false)),
                    ..here
                }
            ),
            Plan::Get,
            "one fetched and not yet in makes way"
        );
    }

    #[test]
    fn the_player_is_told_what_happens() {
        let (want, running) = (OLDEST, OLDEST + 2);
        for plan in [
            Plan::Restart,
            Plan::Reloading,
            Plan::Busy(want),
            Plan::Busy(want + 1),
            Plan::Off,
            Plan::NoFile,
            Plan::TooOld,
            Plan::TooOften,
            Plan::Have,
            Plan::Get,
        ] {
            let short = hint(plan).unwrap();
            assert!(short.len() <= 50, "{short}");
            let said = words(plan, want, running);
            assert!(said.contains(&format!("build {want}")), "{said}");
            assert!(said.ends_with('.'), "{said}");
        }
        assert_eq!(hint(Plan::Nothing), None);
        let back = words(Plan::Get, want, running);
        assert!(
            back.contains(&format!("yours is build {running}"))
                && back.contains("goes back")
                && back.contains("joins the server again by itself"),
            "{back}"
        );
        assert!(words(Plan::Get, running, want).contains("updates to it"));
        // A test build says what it is instead (SIXM_TEST_BUILD at build time).
        let off = if super::super::TEST_BUILD.is_some() { "test-install.bat undo" } else { "turned off" };
        assert!(words(Plan::Off, want, running).contains(off));
        assert!(words(Plan::Restart, want, running).contains("Restart the game"));
    }

    #[test]
    fn the_note_across_the_reload_reads_back() {
        assert_eq!(changed_note("195 193 1"), Some((195, 193, 1)));
        assert_eq!(changed_note(" 193 195 2\n"), Some((193, 195, 2)));
        for junk in ["", "195", "195 193", "195 193 x", "195 193 1 4", "a b c"] {
            assert_eq!(changed_note(junk), None, "{junk}");
        }
    }
}
