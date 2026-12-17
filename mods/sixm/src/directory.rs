//! First-party server directory. It loads hidden, then takes focus only on open.
use serde_json::Value;
use std::{
    collections::{HashMap, VecDeque},
    sync::{
        LazyLock, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

pub const OWNER: &str = "sixm-system-browser";
#[path = "directory/assets.rs"]
mod menu_assets;
const PAGE: &str = menu_assets::PAGE;
const WARM_IDLE: Duration = Duration::from_secs(25);
/// How long a closed page stays shown, fading out (`sixm-directory-closing`),
/// before it is hidden. The game has the input back at once.
const FADE: Duration = Duration::from_millis(170);
#[derive(Default)]
struct Screen {
    mounted: bool,
    activated: bool,
    keep_warm: bool,
    parked: Option<Instant>,
    /// Closed, still shown while it fades out: hidden from then.
    fading: Option<Instant>,
    /// Made visible and not hidden since: a close hides it whatever came between.
    shown: bool,
    last: Option<Value>,
    /// The Fluxer picture the page has: sent apart from the model, which
    /// it would push past a message's 32 KiB.
    picture: Option<Option<String>>,
    /// Server icons the page has, by row id: the icon's hash, or None for
    /// told it has none. Each goes in a message of its own (at most 16 KiB
    /// of PNG, about 22 KiB as a `data:` URL); until then the page shows
    /// the initials.
    icons: HashMap<String, Option<String>>,
    /// Icons asked for in the background, and when.
    asked: HashMap<String, Instant>,
    calls: VecDeque<(String, u64, Value)>,
}

/// The icons fetched from the list: each once ([`larp_net::list::icon::Icons`]).
static ICONS: LazyLock<larp_net::list::icon::Icons> = LazyLock::new(Default::default);
/// Icon messages sent to the page in one frame at most.
const ICONS_A_FRAME: usize = 4;
/// Icons one background fetch takes at most, before the next frame hands it more.
const ICONS_A_BATCH: usize = 32;
/// The background icon fetch, one at a time. Joined when the mod unloads
/// ([`stop_icons`]): the host frees the DLL after that, and a thread still
/// in it would come back into freed code.
static WORKER: Mutex<Option<std::thread::JoinHandle<()>>> = Mutex::new(None);
/// Set on unload: the fetch stops after the icon under way, and no other starts.
static STOP: AtomicBool = AtomicBool::new(false);
static STATE: LazyLock<Mutex<Screen>> = LazyLock::new(|| Mutex::new(Screen::default()));
fn state() -> std::sync::MutexGuard<'static, Screen> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

pub enum Visible {
    Waiting,
    Active,
    Released,
    Failed(String),
}

fn mount(s: &mut Screen) -> Result<(), String> {
    if s.mounted {
        return Ok(());
    }
    let mut assets = menu_assets::bundle();
    dev::overlay(&mut assets);
    // The reserved system browser is mounted hidden at the IPC boundary.
    crate::nui::mount(OWNER, PAGE, assets)?;
    s.mounted = true;
    Ok(())
}

pub fn prewarm() -> Result<(), String> {
    let mut s = state();
    s.keep_warm = true;
    if !s.mounted {
        mount(&mut s)?;
        s.parked = Some(Instant::now());
    }
    Ok(())
}

pub fn ready() -> bool {
    let s = state();
    s.activated && crate::nui::page_ready(OWNER)
}

/// What one message to the page may hold, under the helper's 32 KiB with room.
const MESSAGE_ROOM: usize = 30 * 1024;

fn size(v: &Value) -> usize {
    serde_json::to_vec(v).map_or(usize::MAX, |b| b.len())
}

fn send_model(payload: &Value) -> Result<(), String> {
    for message in model_messages(payload) {
        crate::nui::send(OWNER, message)?;
    }
    Ok(())
}

/// The model as messages that each fit: whole when it does, else the rest of
/// it first (`sixm-directory-start`), then the servers in parts by their size.
fn model_messages(payload: &Value) -> Vec<Value> {
    if size(payload) <= MESSAGE_ROOM {
        return vec![payload.clone()];
    }
    let rows = payload["servers"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let mut meta = payload.clone();
    meta["servers"] = serde_json::json!([]);
    meta["type"] = "sixm-directory-start".into();
    let mut out = vec![meta];
    // What a part holds besides its rows, with room to spare.
    const PART: usize = 64;
    let mut batch: Vec<Value> = Vec::new();
    let mut used = PART;
    for row in rows {
        let more = size(row) + 1;
        if !batch.is_empty() && used + more > MESSAGE_ROOM {
            out.push(serde_json::json!({"type":"sixm-directory-part","servers":std::mem::take(&mut batch),"done":false}));
            used = PART;
        }
        used += more;
        batch.push(row.clone());
    }
    out.push(serde_json::json!({"type":"sixm-directory-part","servers":batch,"done":true}));
    out
}

pub fn present(payload: Value) -> Visible {
    let mut s = state();
    // Opened again while it faded out: it starts over as a parked page would,
    // on the server list, with nothing of Settings or the Guide kept.
    if s.fading.take().is_some()
        && crate::nui::send(OWNER, serde_json::json!({"type":"sixm-directory-park"})).is_err()
    {
        retire(&mut s);
    }
    if s.parked.take().is_some() && !crate::nui::has_page(OWNER) {
        retire(&mut s);
    }
    if let Err(error) = mount(&mut s) {
        return Visible::Failed(error);
    }
    if !crate::nui::has_page(OWNER) {
        return Visible::Failed(
            crate::nui::last_error().unwrap_or_else(|| "Browser helper is unavailable.".into()),
        );
    }
    if s.activated && !crate::nui::owns_focus(OWNER) {
        return Visible::Released;
    }
    if !crate::nui::page_ready(OWNER) {
        return Visible::Waiting;
    }
    if s.last.as_ref() != Some(&payload) {
        if let Err(error) = send_model(&payload) {
            return Visible::Failed(error);
        }
        s.last = Some(payload);
    }
    if !s.activated {
        if let Err(error) =
            crate::nui::visibility(OWNER, true).and_then(|_| crate::nui::focus(OWNER, true, true))
        {
            return Visible::Failed(error);
        }
        s.activated = true;
        s.shown = true;
    }
    Visible::Active
}

fn retire(s: &mut Screen) {
    if s.mounted {
        crate::nui::unmount(OWNER);
    }
    s.mounted = false;
    s.activated = false;
    s.shown = false;
    s.parked = None;
    s.fading = None;
    s.last = None;
    s.picture = None;
    s.icons.clear();
    s.calls.clear();
}

/// The servers' icons for the open page: `rows` are the shown servers' row
/// ids and their listings' icon hashes. An icon not fetched yet is fetched
/// in the background from `site()` (the list), once; the page keeps the
/// initials until it arrives, and for good when there is no PNG.
pub fn icons(rows: &[(String, Option<String>)], site: impl Fn() -> String) {
    let mut s = state();
    if !s.activated || !crate::nui::page_ready(OWNER) {
        return;
    }
    keep_live(&mut s.icons, rows);
    let busy = worker().as_ref().is_some_and(|t| !t.is_finished());
    let (changes, fetch) = plan_icons(rows, &s.icons, &s.asked, |h| ICONS.cached(h), !busy);
    for change in changes {
        if let Some(tell) = change.tell
            && crate::nui::send(OWNER, tell).is_err()
        {
            return;
        }
        s.icons.insert(change.id, change.now);
    }
    if fetch.is_empty() {
        return;
    }
    if s.asked.len() > 4 * ICONS_A_BATCH {
        s.asked
            .retain(|_, at| at.elapsed() < larp_net::list::icon::RETRY_AFTER);
    }
    let now = Instant::now();
    for h in &fetch {
        s.asked.insert(h.clone(), now);
    }
    drop(s);
    let site = site();
    let mut worker = worker();
    if STOP.load(Ordering::Acquire) || worker.as_ref().is_some_and(|t| !t.is_finished()) {
        return;
    }
    if let Some(done) = worker.take() {
        let _ = done.join();
    }
    // One thread, one icon after another: a list of 240 servers must not
    // start 240 downloads at once, and the list's agent keeps the connection.
    *worker = std::thread::Builder::new()
        .name("sixm-icons".into())
        .spawn(move || {
            for h in fetch {
                if STOP.load(Ordering::Acquire) {
                    return;
                }
                let _ = ICONS.get(&site, &h);
            }
        })
        .ok();
}

fn worker() -> std::sync::MutexGuard<'static, Option<std::thread::JoinHandle<()>>> {
    WORKER.lock().unwrap_or_else(|e| e.into_inner())
}

/// On unload: the icon fetch ends (after the one under way, at most the
/// fetch's 8 s timeout) before the DLL goes.
pub fn stop_icons() {
    STOP.store(true, Ordering::Release);
    if let Some(t) = worker().take() {
        let _ = t.join();
    }
}

/// Rows no longer listed are forgotten (the page forgets them too, from the
/// model): what is kept is no more than the list shows.
fn keep_live(shown: &mut HashMap<String, Option<String>>, rows: &[(String, Option<String>)]) {
    let live: std::collections::HashSet<&str> = rows.iter().map(|(id, _)| id.as_str()).collect();
    shown.retain(|id, _| live.contains(id.as_str()));
}

/// One row's icon on the page: what it has once `tell` (if any) is sent.
struct IconChange {
    id: String,
    now: Option<String>,
    tell: Option<Value>,
}

/// What to tell the page this frame (at most [`ICONS_A_FRAME`] messages),
/// and which icons to fetch (when `may_fetch`). `shown` is what the page
/// has; `cached` the icons already fetched. A row whose icon changed goes
/// back to the initials until the new one is here, so a picture that never
/// comes doesn't leave the old one up.
fn plan_icons(
    rows: &[(String, Option<String>)],
    shown: &HashMap<String, Option<String>>,
    asked: &HashMap<String, Instant>,
    cached: impl Fn(&str) -> Option<std::sync::Arc<[u8]>>,
    may_fetch: bool,
) -> (Vec<IconChange>, Vec<String>) {
    let mut changes = Vec::new();
    let mut fetch: Vec<String> = Vec::new();
    let mut told = 0;
    for (id, hash) in rows {
        if told == ICONS_A_FRAME {
            break;
        }
        let want = hash.clone().filter(|h| larp_net::list::icon::valid_hash(h));
        let has = shown.get(id);
        if has == Some(&want) {
            continue;
        }
        if let Some(png) = want.as_deref().and_then(&cached) {
            changes.push(IconChange {
                id: id.clone(),
                now: want,
                tell: Some(icon_message(id, &png)),
            });
            told += 1;
            continue;
        }
        // No icon, or not here yet: the initials meanwhile. The page is
        // told only if it shows a picture now.
        let tell = has.is_some_and(Option::is_some).then(|| {
            told += 1;
            serde_json::json!({"type":"sixm-icon","id":id,"icon":null})
        });
        if tell.is_some() || has.is_none() {
            changes.push(IconChange {
                id: id.clone(),
                now: None,
                tell,
            });
        }
        // Fetched in the background, asked again only after the cache
        // would try again (a list without the PNG: 404).
        if let Some(h) = want
            && may_fetch
            && fetch.len() < ICONS_A_BATCH
            && !fetch.contains(&h)
            && asked
                .get(&h)
                .is_none_or(|at| at.elapsed() >= larp_net::list::icon::RETRY_AFTER)
        {
            fetch.push(h);
        }
    }
    (changes, fetch)
}

/// A server's icon for the page, as a `data:` URL in a message of its own.
fn icon_message(id: &str, png: &[u8]) -> Value {
    use base64::Engine;
    let url = format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(png)
    );
    serde_json::json!({"type":"sixm-icon","id":id,"icon":url})
}

/// The signed-in Fluxer account's picture (a `data:` URL), or none: sent to
/// the open page only when it changed.
pub fn picture(shown: Option<String>) {
    let mut s = state();
    if !s.activated || s.picture.as_ref() == Some(&shown) || !crate::nui::page_ready(OWNER) {
        return;
    }
    if crate::nui::send(
        OWNER,
        serde_json::json!({"type":"sixm-picture","picture":shown}),
    )
    .is_ok()
    {
        s.picture = Some(shown);
    }
}
pub fn hide() {
    retire(&mut state());
}

pub fn close() {
    let mut s = state();
    if !s.mounted {
        return;
    }
    if !s.activated {
        // Shown, then opened again and not yet back (Waiting): still on screen.
        if std::mem::take(&mut s.shown) && crate::nui::visibility(OWNER, false).is_err() {
            retire(&mut s);
            return;
        }
        if s.keep_warm {
            s.parked = Some(Instant::now());
        } else {
            retire(&mut s);
        }
        return;
    }
    // The input goes back to the game now; the page fades, and is hidden
    // and parked once the fade is over (`finish_fade`).
    if crate::nui::page_ready(OWNER)
        && crate::nui::owns_focus(OWNER)
        && crate::nui::focus(OWNER, false, false).is_ok()
        && crate::nui::send(OWNER, serde_json::json!({"type":"sixm-directory-closing"})).is_ok()
    {
        s.activated = false;
        s.fading = Some(Instant::now());
        s.parked = Some(Instant::now());
        s.last = None;
        s.picture = None;
        s.icons.clear();
        s.calls.clear();
    } else {
        retire(&mut s);
    }
}
fn retire_parked(keep_warm: bool, age: Duration, has_page: bool) -> bool {
    !has_page || (!keep_warm && age >= WARM_IDLE)
}

/// Returns true only for a live, warmed page that is still hidden.
/// Hides and parks a page whose fade is over; one that can't be is retired.
fn finish_fade(s: &mut Screen) {
    if s.fading.is_none_or(|at| at.elapsed() < FADE) {
        return;
    }
    s.fading = None;
    let hidden = crate::nui::visibility(OWNER, false).is_ok()
        && crate::nui::send(OWNER, serde_json::json!({"type":"sixm-directory-park"})).is_ok();
    s.shown = false;
    if !hidden {
        retire(s);
    }
}

/// Each tick, whatever else the menu does: ends a fade that is over.
pub fn fade_tick() {
    finish_fade(&mut state());
}

pub fn idle() -> bool {
    let mut s = state();
    if let Some(at) = s.parked {
        if retire_parked(s.keep_warm, at.elapsed(), crate::nui::has_page(OWNER)) {
            retire(&mut s);
        } else {
            return crate::nui::page_ready(OWNER);
        }
    }
    false
}
pub fn enqueue(route: String, token: u64, payload: Value) {
    let mut s = state();
    if s.activated && s.calls.len() < 12 {
        s.calls.push_back((route, token, payload));
    } else {
        crate::nui::reply(
            OWNER,
            token,
            Err("The server browser is closed or busy.".into()),
        );
    }
}
pub fn calls() -> VecDeque<(String, u64, Value)> {
    std::mem::take(&mut state().calls)
}

/// For working on the page without a build: `directory-dev.txt` in the mod's
/// data folder holds the absolute path of a folder to read the page from.
/// Only the page's own file names are read there; a missing one stays built
/// in. A change to any of them loads the page again, open or not.
mod dev {
    use std::{
        path::{Path, PathBuf},
        sync::Mutex,
        time::{Duration, Instant, SystemTime},
    };
    pub const FILE: &str = "directory-dev.txt";
    const EVERY: Duration = Duration::from_millis(500);
    struct Watch {
        folder: Option<PathBuf>,
        seen: Vec<Option<(SystemTime, u64)>>,
        at: Option<Instant>,
    }
    static WATCH: Mutex<Watch> = Mutex::new(Watch {
        folder: None,
        seen: Vec::new(),
        at: None,
    });

    /// The most `FILE` or a page file may hold: one larger is not read.
    const FILE_MOST: u64 = 4 * 1024;
    const PAGE_FILE_MOST: u64 = 4 * 1024 * 1024;

    fn folder_in(data: &Path) -> Option<PathBuf> {
        let file = data.join(FILE);
        if std::fs::metadata(&file).ok()?.len() > FILE_MOST {
            return None;
        }
        let folder = PathBuf::from(std::fs::read_to_string(file).ok()?.trim());
        (on_this_pc(&folder) && folder.is_dir()).then_some(folder)
    }

    /// A full path on one of this PC's drives: not a share on the network
    /// (`\\host\share`), a device, or a path that only means something
    /// from where the game happens to run.
    pub(super) fn on_this_pc(folder: &Path) -> bool {
        #[cfg(windows)]
        {
            use std::path::{Component, Prefix};
            folder.is_absolute()
                && matches!(
                    folder.components().next(),
                    Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))
                )
        }
        #[cfg(not(windows))]
        folder.is_absolute()
    }
    fn stamps(folder: &Path) -> Vec<Option<(SystemTime, u64)>> {
        super::menu_assets::FILES
            .iter()
            .map(|(name, _, _)| {
                let meta = std::fs::metadata(folder.join(name)).ok()?;
                Some((meta.modified().ok()?, meta.len()))
            })
            .collect()
    }
    /// True when the page should load again: the folder or a file in it changed.
    pub fn changed(data: &Path) -> bool {
        let mut w = WATCH.lock().unwrap_or_else(|e| e.into_inner());
        if w.at.is_some_and(|at| at.elapsed() < EVERY) {
            return false;
        }
        w.at = Some(Instant::now());
        let folder = folder_in(data);
        let seen = folder.as_deref().map(stamps).unwrap_or_default();
        if folder == w.folder && seen == w.seen {
            return false;
        }
        w.folder = folder;
        w.seen = seen;
        true
    }
    #[cfg(test)]
    pub fn reset_clock() {
        WATCH.lock().unwrap_or_else(|e| e.into_inner()).at = None;
    }
    pub fn live() -> bool {
        WATCH
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .folder
            .is_some()
    }
    /// The built-in files, with those found in the folder in their place.
    pub fn overlay(assets: &mut std::collections::BTreeMap<String, Vec<u8>>) {
        let Some(folder) = WATCH
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .folder
            .clone()
        else {
            return;
        };
        for (name, bytes) in assets.iter_mut() {
            let path = folder.join(name);
            if std::fs::metadata(&path).is_ok_and(|meta| meta.len() <= PAGE_FILE_MOST)
                && let Ok(found) = std::fs::read(path)
            {
                *bytes = found;
            }
        }
    }
}

/// Every tick: with a page folder named (see [`dev`]), a changed file loads
/// the page again. Without one this only looks for the file twice a second.
#[cfg(test)]
fn dev_reset_clock() {
    dev::reset_clock();
}

pub fn watch(data: &std::path::Path) -> Option<&'static str> {
    if dev::changed(data) {
        let note = if dev::live() {
            "menu: F8 page loaded from the folder in directory-dev.txt"
        } else {
            "menu: F8 page back to the built-in files"
        };
        let mut s = state();
        if s.mounted {
            let warm = s.keep_warm;
            retire(&mut s);
            // A preloaded page is loaded again at once; an open one by the menu.
            if warm && mount(&mut s).is_ok() {
                s.parked = Some(Instant::now());
            }
        }
        return Some(note);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn the_page_folder_is_on_this_pc_only() {
        let ok = |p: &str| dev::on_this_pc(std::path::Path::new(p));
        assert!(ok(r"C:\dev\directory"));
        assert!(ok(r"\\?\C:\dev\directory"));
        assert!(!ok(r"\\host\share\directory"), "a network share");
        assert!(!ok(r"\\?\UNC\host\share\directory"));
        assert!(!ok(r"\\.\pipe\directory"), "a device");
        assert!(!ok(r"directory"), "relative");
        assert!(!ok(r"\directory"), "no drive");
    }

    fn row(id: &str, hash: Option<char>) -> (String, Option<String>) {
        (id.into(), hash.map(|c| c.to_string().repeat(64)))
    }
    fn png() -> std::sync::Arc<[u8]> {
        std::sync::Arc::from(&b"png"[..])
    }

    #[test]
    fn an_icon_here_is_sent_and_one_not_here_is_fetched() {
        let rows = [row("a", Some('a')), row("b", Some('b')), row("c", None)];
        let cached = |h: &str| h.starts_with('a').then(png);
        let (changes, fetch) = plan_icons(&rows, &HashMap::new(), &HashMap::new(), cached, true);
        assert_eq!(changes.len(), 3);
        assert_eq!(changes[0].now.as_deref(), Some(&*"a".repeat(64)));
        assert!(changes[0].tell.as_ref().unwrap()["icon"].is_string());
        assert!(
            changes[1].now.is_none() && changes[1].tell.is_none(),
            "initials, nothing to undo"
        );
        assert!(changes[2].now.is_none() && changes[2].tell.is_none());
        assert_eq!(fetch, ["b".repeat(64)]);
        let (_, fetch) = plan_icons(&rows, &HashMap::new(), &HashMap::new(), cached, false);
        assert!(fetch.is_empty(), "a fetch is under way");
    }

    #[test]
    fn a_changed_icon_shows_the_initials_until_the_new_one_is_here() {
        let shown = HashMap::from([("a".to_string(), Some("a".repeat(64)))]);
        let rows = [row("a", Some('b'))];
        let (changes, fetch) = plan_icons(&rows, &shown, &HashMap::new(), |_| None, true);
        assert_eq!(changes.len(), 1);
        assert!(changes[0].now.is_none());
        assert!(
            changes[0].tell.as_ref().unwrap()["icon"].is_null(),
            "the old picture is taken down"
        );
        assert_eq!(fetch, ["b".repeat(64)]);
        // Once here, it goes up; until then nothing more is said.
        let shown = HashMap::from([("a".to_string(), None)]);
        let (changes, _) = plan_icons(&rows, &shown, &HashMap::new(), |_| None, true);
        assert!(changes.is_empty());
        let (changes, _) = plan_icons(&rows, &shown, &HashMap::new(), |_| Some(png()), true);
        assert!(changes[0].tell.as_ref().unwrap()["icon"].is_string());
        // An icon taken away (hidden by the list) goes back to the initials.
        let shown = HashMap::from([("a".to_string(), Some("a".repeat(64)))]);
        let (changes, fetch) =
            plan_icons(&[row("a", None)], &shown, &HashMap::new(), |_| None, true);
        assert!(changes[0].tell.as_ref().unwrap()["icon"].is_null());
        assert!(fetch.is_empty());
    }

    #[test]
    fn a_frame_says_a_few_and_asks_once_in_a_while() {
        let rows: Vec<_> = (0..10)
            .map(|i| (format!("r{i}"), Some(format!("{i:064}"))))
            .collect();
        let (changes, _) = plan_icons(
            &rows,
            &HashMap::new(),
            &HashMap::new(),
            |_| Some(png()),
            true,
        );
        assert_eq!(changes.len(), ICONS_A_FRAME);
        let asked = HashMap::from([(format!("{:064}", 0), Instant::now())]);
        let (_, fetch) = plan_icons(&rows[..2], &HashMap::new(), &asked, |_| None, true);
        assert_eq!(
            fetch,
            [format!("{:064}", 1)],
            "asked a moment ago: not again"
        );
    }

    #[test]
    fn rows_no_longer_listed_are_forgotten() {
        let mut shown = HashMap::from([
            ("a".to_string(), Some("a".repeat(64))),
            ("gone".to_string(), Some("g".repeat(64))),
        ]);
        keep_live(&mut shown, &[row("a", Some('a')), row("new", None)]);
        assert_eq!(shown.keys().collect::<Vec<_>>(), ["a"]);
    }

    #[test]
    fn the_biggest_icon_fits_one_message() {
        let png = vec![0xffu8; larp_net::list::icon::MOST];
        let message = icon_message(&"f".repeat(24), &png);
        assert!(size(&message) <= 32 * 1024, "{} bytes", size(&message));
        assert!(
            message["icon"]
                .as_str()
                .unwrap()
                .starts_with("data:image/png;base64,")
        );
    }

    #[test]
    fn a_big_model_goes_in_parts_that_each_fit() {
        let small =
            serde_json::json!({"type":"sixm-directory","servers":[{"name":"a"}],"history":[]});
        assert_eq!(model_messages(&small), vec![small.clone()]);
        let row = |i: usize| serde_json::json!({"id":format!("{i:024}"),"name":"😎\"".repeat(30),"description":"x".repeat(500),"favourite":true,"ping":20});
        let big = serde_json::json!({"type":"sixm-directory","servers":(0..48).map(row).collect::<Vec<_>>(),"history":vec!["h".repeat(200); 20]});
        assert!(
            size(&big) > 32 * 1024,
            "48 servers and the rest no longer fit in one"
        );
        let parts = model_messages(&big);
        assert_eq!(parts[0]["type"], "sixm-directory-start");
        assert!(parts.iter().all(|p| size(p) <= 32 * 1024));
        let sent: usize = parts[1..]
            .iter()
            .map(|p| p["servers"].as_array().unwrap().len())
            .sum();
        assert_eq!(sent, 48);
        assert!(parts[1..].iter().rev().skip(1).all(|p| p["done"] == false));
        assert_eq!(parts.last().unwrap()["done"], true);
    }
    #[test]
    fn a_named_folder_replaces_only_the_page_files_it_has_and_a_change_is_seen() {
        let data = tempfile::tempdir().unwrap();
        let page = tempfile::tempdir().unwrap();
        let wait = || dev_reset_clock();
        assert!(!dev::changed(data.path()), "nothing named, nothing changes");
        std::fs::write(page.path().join("night.css"), "body{}").unwrap();
        std::fs::write(page.path().join("other.js"), "not ours").unwrap();
        std::fs::write(
            data.path().join(dev::FILE),
            format!("{}\n", page.path().display()),
        )
        .unwrap();
        wait();
        assert!(dev::changed(data.path()), "the folder is picked up");
        let mut files = menu_assets::bundle();
        dev::overlay(&mut files);
        assert_eq!(files["night.css"], b"body{}");
        assert_eq!(
            files["index.html"],
            menu_assets::file("index.html").unwrap().0
        );
        assert!(
            !files.contains_key("other.js"),
            "only the page's own names are read"
        );
        wait();
        assert!(!dev::changed(data.path()));
        std::fs::write(page.path().join("night.css"), "body{color:red}").unwrap();
        wait();
        assert!(dev::changed(data.path()), "an edit is seen");
        std::fs::remove_file(data.path().join(dev::FILE)).unwrap();
        wait();
        assert!(
            dev::changed(data.path()),
            "and so is going back to the built-in page"
        );
        let mut files = menu_assets::bundle();
        dev::overlay(&mut files);
        assert_eq!(
            files["night.css"],
            menu_assets::file("night.css").unwrap().0
        );
    }
    #[test]
    fn healthy_preload_survives_quiet_play_but_dead_page_never_lingers() {
        let elapsed = Duration::from_secs(90);
        assert!(!retire_parked(true, elapsed, true));
        assert!(retire_parked(true, elapsed, false));
        assert!(retire_parked(false, elapsed, true));
        assert!(!retire_parked(false, Duration::from_secs(10), true));
    }
}
