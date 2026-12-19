//! Free roam: the story's scripts run until the world is up, then each is
//! asked to exit, and later mission starts are refused (how and why: the
//! notes of `mods/larp-freemode`). Shared by that mod and sixm, which runs it
//! itself where the host loads no other mod than sixm (`sixm_host.dll`).

use std::sync::Mutex;
use std::time::{Duration, Instant};

use larp_mod_api::{Args, Mod};

use super::markers;

/// The opening mission's name hash (a new game's).
const OPENING_MISSION: u32 = 0x72E7_3A29;
/// The story's own script (`story000`): never ended, never refused.
const STORY: u32 = 0x5B5E_EFFE;
/// joaat("worldshops"). The game supplies the shop and event arguments.
/// Never launch it ourselves or extend this exception to missions it starts.
pub(super) const WORLD_SHOPS: u32 = 0x9866_AF61;
/// joaat("photomode"): the pause menu's Photo Mode. The menu starts it when
/// you press Photo Mode; refused, the button does nothing. It is no mission.
const PHOTO_MODE: u32 = 0xE1B6_886F;

const SCRIPT_THREAD_ITERATOR_RESET: u64 = 0x2327_97B2_C6C7_D147;
const SCRIPT_THREAD_ITERATOR_GET_NEXT_THREAD_ID: u64 = 0x817C_8283_C31C_04E9;
const GET_HASH_OF_THREAD: u64 = 0xCA4D_7C2F_8DB3_4762;
const REQUEST_THREAD_EXIT: u64 = 0xA852_9B93_821B_9BCE;
const GET_IS_LOADING_SCREEN_ACTIVE: u64 = 0x6F9A_64F3_8E2B_40A7;

/// How long after the loading screen went down the scripts are asked to
/// exit: the opening mission has set up the player and the world by then,
/// and its cutscene has only just begun.
const SETTLE: Duration = Duration::from_millis(500);
/// Ended this long after the first start whatever the loading screen
/// does. A fixed time alone was not enough: the opening mission takes the
/// loading screen down about 4.4 s in when frames run well, later when they
/// don't, and asked to exit before that, it leaves the loading screen up for
/// good (2026-12-07: asked at 5.0 s, the world never came up).
const EXIT_AT_THE_LATEST: Duration = Duration::from_secs(60);

#[derive(Default)]
struct State {
    /// When the story first started a script.
    first_at: Option<Instant>,
    /// The scripts it started while the world came up (name hashes).
    let_run: Vec<u32>,
    /// Whether the loading screen was seen up since then, and when it was
    /// seen down after that.
    loading_seen: bool,
    loading_down_at: Option<Instant>,
    /// Whether they were asked to exit (the world is ours from then on).
    ended: bool,
    /// Starts refused so far, and the last refused.
    refused: u32,
    last_refused: Option<u32>,
    /// When the mission markers were last hidden, and how many records and
    /// blips that took in all (`None`: not this build of the title).
    hidden_at: Option<Instant>,
    hidden: Option<(u32, u32)>,
    /// Part of the story's starts was missed (the mod came in late, or was
    /// loaded again): at the end every script but the story's own goes.
    late: bool,
    /// Ask for that at the next tick: what slipped in while no mod was there
    /// to refuse it.
    sweep: bool,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    let mut g = STATE.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(fresh))
}

fn fresh() -> State {
    State { hidden: Some((0, 0)), ..State::default() }
}

/// A world is about to load: nothing is known of it yet.
#[allow(dead_code)] // sixm's
pub fn begin() {
    with(|s| *s = fresh());
}

/// Free roam was chosen before this copy of the mod was loaded; `up`: and
/// this process's world came up in it.
#[allow(dead_code)] // sixm's
pub fn resume(up: bool) {
    with(|s| *s = State { ended: up, late: true, sweep: up, ..fresh() });
}

/// Whether the world is up without the story's missions.
#[allow(dead_code)] // sixm's
pub fn up() -> bool {
    with(|s| s.ended)
}

/// A fixed time to end the scripts after, if one was set.
fn exit_after() -> Option<Duration> {
    std::env::var("LARP_FREEMODE_EXIT_AFTER").ok().and_then(|v| v.parse::<u64>().ok()).map(Duration::from_secs)
}

/// Keep the game's shop handler and Photo Mode through both startup and
/// hot-reload sweeps.
fn allowed(hash: u32) -> bool {
    hash == WORLD_SHOPS || hash == PHOTO_MODE || std::env::var("LARP_FREEMODE_ALLOW")
        .unwrap_or_default()
        .split(',')
        .filter_map(|v| u32::from_str_radix(v.trim().trim_start_matches("0x"), 16).ok())
        .any(|h| h == hash)
}

/// Whether the world is up and the scripts are due to end: the loading
/// screen was seen up and has been down for [`SETTLE`], or the fixed time is
/// up.
fn due(m: &Mod, s: &mut State) -> bool {
    if s.ended {
        return false;
    }
    let Some(up) = m.call(GET_IS_LOADING_SCREEN_ACTIVE, &Args::new()).map(|r| r.bool()) else { return false };
    if up {
        s.loading_seen = true;
        s.loading_down_at = None;
    }
    let Some(at) = s.first_at else {
        // Nothing started yet: nothing to end. A world that came up
        // without any (the loading screen gone) is free roam already.
        return s.loading_seen && !up && s.loading_down_at.get_or_insert_with(Instant::now).elapsed() >= SETTLE * 4;
    };
    if let Some(after) = exit_after() {
        return at.elapsed() >= after;
    }
    if at.elapsed() >= EXIT_AT_THE_LATEST {
        return true;
    }
    if up || !s.loading_seen {
        return false;
    }
    s.loading_down_at.get_or_insert_with(Instant::now).elapsed() >= SETTLE
}

/// Whether the script `hash` may start.
pub fn may_start(m: &Mod, hash: u32) -> bool {
    if hash == STORY || allowed(hash) {
        return true;
    }
    let refused = with(|s| {
        if s.ended {
            s.refused += 1;
            let first = s.last_refused != Some(hash);
            s.last_refused = Some(hash);
            return Some(first);
        }
        s.first_at.get_or_insert_with(Instant::now);
        if !s.let_run.contains(&hash) {
            s.let_run.push(hash);
        }
        None
    });
    match refused {
        Some(first) => {
            if first {
                m.log(&format!("refused the story's start of script {hash:08x}"));
            }
            false
        }
        None => {
            m.log(&format!("script {hash:08x} let run while the world comes up"));
            true
        }
    }
}

/// Every tick: ends the scripts when the world is up, and keeps the mission
/// markers off the map from then on.
pub fn tick(m: &Mod) {
    if with(|s| std::mem::take(&mut s.sweep)) {
        let gone = end_scripts(m, None);
        if !gone.is_empty() {
            m.log(&format!("free roam again: threads {gone:?} asked to exit"));
        }
    }
    let (due, hide) = with(|s| (due(m, s), s.ended && s.hidden.is_some() && s.hidden_at.is_none_or(|at| at.elapsed() >= Duration::from_secs(1))));
    if hide {
        let now = markers::hide();
        with(|s| {
            s.hidden_at = Some(Instant::now());
            match (now, s.hidden) {
                (Some((r, b)), Some((tr, tb))) => {
                    if (r, b) != (0, 0) && (tr, tb) == (0, 0) {
                        m.log(&format!("mission markers off the map ({r} records, {b} blips)"));
                    }
                    s.hidden = Some((tr + r, tb + b));
                }
                _ => {
                    s.hidden = None;
                    m.log("mission markers left on: not the build of the game this mod knows");
                }
            }
        });
    }
    if !due {
        return;
    }
    let (names, late, ran) = with(|s| {
        s.ended = true;
        (s.let_run.clone(), s.late, s.first_at.map_or(0.0, |at| at.elapsed().as_secs_f32()))
    });
    let threads = end_scripts(m, (!late).then_some(&names[..]));
    let what = if names.contains(&OPENING_MISSION) { "a new game" } else { "a save" };
    let list: Vec<String> = names.iter().map(|h| format!("{h:08x}")).collect();
    m.log(&format!("the world is up ({what}): the story's scripts [{}] asked to exit {ran:.1} s in (threads {threads:?}); free roam", list.join(", ")));
    m.notify("Free mode: the story's missions are off", 4000);
}

/// What was done, in a line.
pub fn said() -> String {
    with(|s| {
        let list: Vec<String> = s.let_run.iter().map(|h| format!("{h:08x}")).collect();
        let now = match (s.first_at, s.ended) {
            (_, true) => format!("free roam: the story's scripts [{}] ended", list.join(", ")),
            (None, false) => "waiting for the world to come up (no script started yet)".to_owned(),
            (Some(at), false) => format!(
                "the world comes up ({:.0} s; scripts [{}] running); they end once the loading screen is down ({})",
                at.elapsed().as_secs_f32(),
                list.join(", "),
                if s.loading_seen { "seen up" } else { "not seen up yet" }
            ),
        };
        let markers = match s.hidden {
            Some((r, b)) => format!("mission markers hidden ({r} records, {b} blips so far)"),
            None => "mission markers left on (unknown build)".to_owned(),
        };
        format!("{now}; {} starts refused; {markers}; bare content on", s.refused)
    })
}

/// Ask active stock shop controllers to exit when an empty-world session starts.
#[allow(dead_code)] // FasterMP uses this alongside the shared Free Roam sweep.
pub(super) fn end_world_shops(m: &Mod) -> Vec<u32> {
    end_scripts(m, Some(&[WORLD_SHOPS]))
}

/// Asks every running script whose name hash is in `names` to exit (without
/// any: every one but the story's own); their thread ids.
fn end_scripts(m: &Mod, names: Option<&[u32]>) -> Vec<u32> {
    let mut ended = Vec::new();
    if m.call(SCRIPT_THREAD_ITERATOR_RESET, &Args::new()).is_none() {
        return ended;
    }
    for _ in 0..1024 {
        let Some(id) = m.call(SCRIPT_THREAD_ITERATOR_GET_NEXT_THREAD_ID, &Args::new()).map(|r| r.uint()) else { break };
        if id == 0 {
            break;
        }
        let hash = m.call(GET_HASH_OF_THREAD, &Args::new().uint(id)).map_or(0, |r| r.uint());
        let ends = names.map_or(hash != 0 && hash != STORY && !allowed(hash), |n| n.contains(&hash));
        if ends && m.call(REQUEST_THREAD_EXIT, &Args::new().uint(id)).is_some() {
            ended.push(id);
        }
    }
    ended
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The game's own hash of a script's name.
    fn joaat(name: &str) -> u32 {
        let mut h: u32 = 0;
        for c in name.to_ascii_lowercase().bytes() {
            h = h.wrapping_add(c as u32);
            h = h.wrapping_add(h << 10);
            h ^= h >> 6;
        }
        h = h.wrapping_add(h << 3);
        h ^= h >> 11;
        h.wrapping_add(h << 15)
    }

    #[test]
    fn photo_mode_and_the_shops_may_start_in_free_roam() {
        assert_eq!(joaat("photomode"), PHOTO_MODE);
        assert_eq!(joaat("worldshops"), WORLD_SHOPS);
        assert!(allowed(PHOTO_MODE));
        assert!(allowed(WORLD_SHOPS));
        assert!(!allowed(STORY ^ 1), "any other script stays refused");
    }
}
