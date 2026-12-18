//! Our own models in the game: a shape of ours in the place of a stock one,
//! swapped while the title loads it. Off until a player turns it on.

mod commands;
mod fit;
mod bounds;
mod format;
mod grow;
mod hook;
mod swaps;
mod watch;

use commands::Command;
use format::{Fingerprint, MAX_BYTES, MAX_PARTS, Stock, Target};
use std::{
    io::Read,
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering::*},
    },
};
use swaps::Swaps;
use watch::Watch;

#[derive(serde::Deserialize)]
struct Row {
    lod: u8,
    part: u16,
    low: [f32; 3],
    high: [f32; 3],
    points: (u32, String),
    triangles: (u32, String),
}
fn fp((len, h): (u32, String)) -> Result<Fingerprint, String> {
    if len == 0
        || len as usize > MAX_BYTES
        || h.len() != 64
        || !h.bytes().all(|x| x.is_ascii_hexdigit())
    {
        return Err("invalid fingerprint".into());
    }
    let sha256 = std::array::from_fn(|i| u8::from_str_radix(&h[2 * i..2 * i + 2], 16).unwrap());
    Ok(Fingerprint { len, sha256 })
}
fn read(path: &Path, max: usize) -> Result<Vec<u8>, String> {
    let meta = path
        .symlink_metadata()
        .map_err(|_| "missing local model file")?;
    if !meta.is_file() || meta.len() > max as u64 {
        return Err("not a regular file or too large".into());
    }
    let mut b = Vec::new();
    std::fs::File::open(path)
        .and_then(|f| f.take(max as u64 + 1).read_to_end(&mut b))
        .map_err(|_| "model read failed")?;
    if b.len() > max {
        return Err("model file too large".into());
    }
    Ok(b)
}
// Catalogue is local operator input only. Never install it from a model.
fn catalogue(dir: &Path) -> Result<(Vec<Stock>, Vec<Fingerprint>), String> {
    let path = dir.join("targets.json");
    if !path.try_exists().map_err(|_| "catalogue error")? {
        return Ok((vec![], vec![]));
    }
    let rows: Vec<Row> =
        serde_json::from_slice(&read(&path, 65536)?).map_err(|_| "invalid targets.json")?;
    if !(1..=MAX_PARTS).contains(&rows.len()) {
        return Err("invalid target count".into());
    }
    let mut keys = Vec::new();
    let mut stocks: Vec<Stock> = Vec::new();
    let mut total = 0usize;
    for r in rows {
        let target = Target {
            part: r.part,
            lod: r.lod,
            vertices: fp(r.points)?,
            indices: fp(r.triangles)?,
        };
        if r.lod > 3
            || stocks
                .iter()
                .any(|s| (s.target.lod, s.target.part) == (r.lod, r.part))
        {
            return Err("duplicate or invalid LOD".into());
        }
        for k in [target.vertices, target.indices] {
            total += k.len as usize;
            if total > MAX_BYTES || keys.contains(&k) {
                return Err("ambiguous or oversized stock set".into());
            }
            keys.push(k);
        }
        stocks.push(Stock {
            target,
            low: r.low,
            high: r.high,
        });
    }
    Ok((stocks, keys))
}
fn load(dir: &Path, mut add: impl FnMut(&format::Part, Stock) -> Result<(), String>) -> Result<(), String> {
    let (mut stock, _) = catalogue(dir)?;
    if stock.is_empty() {
        return Err("need local targets.json".into());
    }
    let mut room = MAX_BYTES;
    for (i, item) in std::fs::read_dir(dir)
        .map_err(|_| "models folder inaccessible")?
        .enumerate()
    {
        if i >= 256 {
            return Err("too many folder entries".into());
        }
        let path = item.map_err(|_| "directory read failed")?.path();
        if path.extension().and_then(|x| x.to_str()) != Some("s6mo") {
            continue;
        }
        let b = read(&path, room)?;
        room -= b.len();
        for p in format::decode(&b, &stock)? {
            let i = stock
                .iter()
                .position(|x| x.target == p.target)
                .ok_or("duplicate target")?;
            let s = stock.swap_remove(i);
            add(&p, s)?;
        }
    }
    if !stock.is_empty() {
        return Err("missing model or detail level".into());
    }
    Ok(())
}

/// What `models on` switched on: swaps from a capture, or fitted as the game loads.
trait Live: hook::Find {
    fn disable(&self);
    fn status(&self) -> String;
    /// Grown shapes whose boxes the game must hold ([`bounds`]).
    fn shapes(&self) -> Vec<bounds::Shape> {
        Vec::new()
    }
}
impl Live for Swaps {
    fn disable(&self) {
        Swaps::disable(self)
    }
    fn status(&self) -> String {
        Swaps::status(self)
    }
}
impl Live for swaps::Lazy {
    fn disable(&self) {
        swaps::Lazy::disable(self)
    }
    fn status(&self) -> String {
        swaps::Lazy::status(self)
    }
    fn shapes(&self) -> Vec<bounds::Shape> {
        swaps::Lazy::shapes(self)
    }
}

struct State {
    capture: Option<Arc<Watch>>,
    observing: bool,
    active: Option<Arc<dyn Live>>,
    /// Whether `active` holds the server's models rather than the player's own.
    from_server: bool,
    /// The models each running resource of the server sent, checked.
    served: Vec<(String, Vec<(format::Part, Stock)>)>,
    /// The player's switch for the server's models (`models server off`).
    server_off: bool,
    /// The loader wouldn't take the server's models (the hook isn't in): not tried again every
    /// tick, only once something changes (a resource starts or stops, `models server on`).
    stuck: bool,
}
static STATE: Mutex<State> = Mutex::new(State {
    capture: None,
    observing: false,
    active: None,
    from_server: false,
    served: Vec::new(),
    server_off: false,
    stuck: false,
});
static UNLOADING: AtomicBool = AtomicBool::new(false);
static BUSY: AtomicBool = AtomicBool::new(false);
fn allowed(m: &larp_mod_api::Mod) -> bool {
    !crate::modeswitch::busy() && crate::story::free(m)
}
fn off(s: &mut State) -> Result<(), String> {
    if let Some(a) = &s.active {
        a.disable();
        hook::set(None)?;
        s.active = None
    }
    if s.observing {
        hook::watch(None)?;
        s.observing = false
    }
    s.capture = None;
    s.from_server = false;
    BUSY.store(!s.served.is_empty(), Release);
    Ok(())
}
pub(super) fn command(m: &larp_mod_api::Mod, line: &str) -> Result<String, String> {
    let cmd = commands::parse(line)?;
    let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
    if UNLOADING.load(Acquire) {
        return Err("unloading".into());
    }
    match cmd {
        Command::Status => {
            return Ok(format!(
                "models {} watch={} {:?} {}{}",
                match (&s.active, s.from_server) {
                    (Some(_), true) => "on (the server's)",
                    (Some(_), false) => "on (yours)",
                    _ => "off",
                },
                s.observing,
                hook::counts(),
                s.active.as_ref().map(|x| x.status()).unwrap_or_default(),
                served(&s)
            ));
        }
        Command::Enable(false) => {
            // The server's models in use: off means the server's too, or the tick would bring them
            // straight back.
            let server = s.from_server;
            off(&mut s)?;
            if server {
                s.server_off = true;
                return Ok("off for future loads, the server's too (models server on brings those back)".into());
            }
            return Ok("off for future loads".into());
        }
        Command::Find(_) => return Err("no proven name mapping; use models watch".into()),
        Command::Grow(on) => {
            hook::GROW_ON.store(on, Release);
            return Ok(format!(
                "growing {} for future loads{}",
                if on { "on" } else { "off" },
                if on { "" } else { ": larger parts stay stock, others are fitted in place" }
            ));
        }
        Command::Server(on) => {
            s.server_off = !on;
            s.stuck = false;
            if !on && s.from_server {
                off(&mut s)?;
            }
            if !refresh(m, &mut s) {
                DIRTY.store(true, Release);
            }
            BUSY.store(true, Release);
            return Ok(format!("server models {}", if on { "on" } else { "off for future loads" }));
        }
        _ => {}
    }
    if !allowed(m) {
        return Err("free roam only".into());
    }
    if s.from_server {
        return Err("the server's models are in use: models server off first".into());
    }
    if s.active.is_some() || s.observing {
        return Err("finish watch or use models off first".into());
    }
    let dir = m.data_dir().join("models");
    std::fs::create_dir_all(&dir).map_err(|_| "cannot create models folder")?;
    let msg = match cmd {
        Command::Watch(t) => {
            let w = Arc::new(Watch::new(t.0.into(), catalogue(&dir)?.1));
            hook::watch(Some(w.clone()))?;
            s.capture = Some(w);
            s.observing = true;
            "watching; stock only"
        }
        Command::Enable(true) => {
            // A watch that caught every listed block gives checked swaps; anything less (a first
            // watch before targets.json, a part not loaded while watching) fits on first sight.
            let captured = s.capture.as_ref().and_then(|w| {
                let mut x = Swaps::default();
                load(&dir, |p, st| {
                    x.add(p, st, w.get(st.target.vertices)?, w.get(st.target.indices)?).map_err(String::from)
                })
                .ok()
                .map(|()| Arc::new(x) as Arc<dyn Live>)
            });
            let a: Arc<dyn Live> = match captured {
                Some(x) => x,
                None => {
                    let mut x = swaps::Lazy::default();
                    load(&dir, |p, st| x.add(p, st).map_err(String::from))?;
                    Arc::new(x)
                }
            };
            if !allowed(m) {
                return Err("left free roam".into());
            }
            hook::set(Some(a.clone() as Arc<dyn hook::Find>))?;
            s.active = Some(a);
            "enabled for loads from now on; keeps materials and extra streams"
        }
        _ => return Err("unknown command".into()),
    };
    BUSY.store(true, Release);
    Ok(msg.into())
}
/// The game was found, by a thread of its own ([`hook`]): the next tick tries again. Flags only:
/// the state is the game thread's.
pub(super) fn wake() {
    WOKEN.store(true, Release);
    DIRTY.store(true, Release);
    BUSY.store(true, Release);
}
static WOKEN: AtomicBool = AtomicBool::new(false);

pub(super) fn unloading() -> bool {
    UNLOADING.load(Acquire)
}
pub(super) fn tick(m: &larp_mod_api::Mod) {
    if !BUSY.load(Acquire) {
        return;
    }
    let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
    if WOKEN.swap(false, AcqRel) {
        s.stuck = false;
    }
    let dirty = DIRTY.swap(false, AcqRel);
    if (dirty || (allowed(m) && s.active.is_none() && !s.observing && !s.served.is_empty() && !s.server_off && !s.stuck))
        && !refresh(m, &mut s)
    {
        // The old models are still in: take them out on a later tick.
        DIRTY.store(true, Release);
    }
    if !allowed(m) {
        if s.active.is_some() && off(&mut s).is_err() {
            m.log("models: stop pending")
        }
    } else if s.observing && s.capture.as_ref().is_some_and(|w| w.expired()) {
        if hook::watch(None).is_err() {
            return;
        }
        s.observing = false;
        let path = m.data_dir().join("models").join(format!(
            "watch-{}.txt",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis()
        ));
        if let Some(w) = &s.capture {
            use std::io::Write;
            match std::fs::File::create_new(path).and_then(|f| {
                let mut out = std::io::BufWriter::new(f);
                w.save(&mut out)?;
                out.flush()
            }) {
                Ok(()) => m.log("models: watch saved in models folder"),
                Err(_) => m.log("models: cannot save watch"),
            }
        }
    }
    if allowed(m) && let Some(a) = s.active.clone() {
        drop(s);
        fit_bounds(m, a.as_ref());
    }
}

/// Every half second: the boxes of models placed by map files grown around their grown parts
/// ([`bounds`]), for objects the game makes itself. Map objects fit their model right before
/// they are made ([`fit_model`]): an object keeps the box it was made with.
fn fit_bounds(m: &larp_mod_api::Mod, a: &dyn Live) {
    static LAST: Mutex<Option<std::time::Instant>> = Mutex::new(None);
    {
        let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
        if last.is_some_and(|t| t.elapsed() < std::time::Duration::from_millis(500)) {
            return;
        }
        *last = Some(std::time::Instant::now());
    }
    let shapes = a.shapes();
    let Some(base) = (!shapes.is_empty()).then(crate::pool::title_at_hand).flatten() else { return };
    for key in crate::map_objects::models() {
        let f = bounds::fit(base, key, &shapes);
        if f.info_grew || f.drawable_grew || f.buffer_grew {
            m.log(&format!("models: {key:016x} loaded: {} grown part(s), its boxes grown to hold them", f.parts));
        }
    }
}

/// Grows model `key`'s boxes around its grown parts now ([`bounds`]), if it has any.
pub(crate) fn fit_model(m: &larp_mod_api::Mod, key: u64) {
    let Some(a) = STATE.lock().unwrap_or_else(|e| e.into_inner()).active.clone() else { return };
    let shapes = a.shapes();
    if let Some(base) = (!shapes.is_empty()).then(crate::pool::title_at_hand).flatten() {
        let f = bounds::fit(base, key, &shapes);
        if f.info_grew || f.drawable_grew || f.buffer_grew {
            m.log(&format!("models: {key:016x} boxes grown before its object is made ({} grown part(s))", f.parts));
        }
    }
}

pub(super) fn stop() {
    UNLOADING.store(true, Release);
    // No search thread may run in this DLL after it is gone: joined, or the DLL is pinned.
    hook::join_search();
    let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
    // Calling stop directly consumes the page even on timeout. First detach
    // using the retryable API: the only failure for an active page is a drain
    // timeout. Never return to the unloader while this DLL is still in use.
    while off(&mut s).is_err() {
        std::thread::yield_now()
    }
    // With the callback disabled, WORK empty and all previous users drained,
    // a timeout here can only concern the permanent pass-through stub.
    let _stub_idle = hook::stop();
}

/// The maker for now (no maker tool yet): `OWN_MODELS_DIR=<folder with targets.json> cargo test -p sixm
/// --lib own_models::maker -- --ignored` writes `diamond.s6mo` there, a diamond filling each listed
/// part's box, in place of every listed stock part.
#[cfg(test)]
mod maker {
    use super::format::{Corner, Part, encode};

    fn diamond(low: [f32; 3], high: [f32; 3]) -> (Vec<Corner>, Vec<[u32; 3]>) {
        let c = [(low[0] + high[0]) / 2., (low[1] + high[1]) / 2.];
        let r = 0.95 * ((high[0] - low[0]).min(high[1] - low[1])) / 2.;
        let mid = (low[2] + high[2]) / 2.;
        let ring: Vec<[f32; 3]> = (0..4)
            .map(|i| {
                let a = i as f32 * std::f32::consts::FRAC_PI_2;
                [c[0] + r * a.cos(), c[1] + r * a.sin(), mid]
            })
            .collect();
        let (top, bottom) = ([c[0], c[1], high[2]], [c[0], c[1], low[2]]);
        let mut corners = Vec::new();
        let mut triangles = Vec::new();
        for i in 0..4 {
            let (a, b) = (ring[i], ring[(i + 1) % 4]);
            for (tip, up) in [(top, true), (bottom, false)] {
                let tri = if up { [a, b, tip] } else { [b, a, tip] };
                let u = [0, 1, 2].map(|k| tri[1][k] - tri[0][k]);
                let v = [0, 1, 2].map(|k| tri[2][k] - tri[0][k]);
                let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
                let len = n.iter().map(|x| x * x).sum::<f32>().sqrt();
                let normal = n.map(|x| x / len);
                let first = corners.len() as u32;
                for position in tri {
                    corners.push(Corner { position, normal, rgba: [230, 40, 160, 255] });
                }
                triangles.push([first, first + 1, first + 2]);
            }
        }
        (corners, triangles)
    }

    #[test]
    #[ignore]
    fn make_diamond() {
        let dir = std::path::PathBuf::from(std::env::var("OWN_MODELS_DIR").expect("OWN_MODELS_DIR"));
        let (stock, _) = super::catalogue(&dir).unwrap();
        assert!(!stock.is_empty(), "no targets.json");
        let parts: Vec<Part> = stock
            .iter()
            .map(|s| {
                let (corners, triangles) = diamond(s.low, s.high);
                Part { target: s.target, corners, triangles }
            })
            .collect();
        let bytes = encode(&parts, &stock).unwrap();
        assert_eq!(super::format::decode(&bytes, &stock).unwrap(), parts);
        std::fs::write(dir.join("diamond.s6mo"), bytes).unwrap();
    }

    #[test]
    fn diamond_stays_in_its_box() {
        let (c, t) = diamond([-0.418, -0.418, 0.], [0.418, 0.418, 2.234]);
        assert_eq!((c.len(), t.len()), (24, 8));
        assert!(c.iter().all(|c| c.position.iter().zip([-0.418, -0.418, 0.]).zip([0.418, 0.418, 2.234])
            .all(|((v, lo), hi)| (lo..=hi).contains(v))));
    }
}

// The server's models: `models/*.model.json` of a running resource, checked in the server and
// again here, used while the player is in free roam unless they said `models server off`.

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Sent {
    version: u8,
    parts: Vec<SentPart>,
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct SentPart {
    part: u16,
    lod: u8,
    low: [f32; 3],
    high: [f32; 3],
    points: (u32, String),
    triangles: (u32, String),
    corners: Vec<[f32; 6]>,
    faces: Vec<[u32; 3]>,
}

/// One model file the server sent, as parts ready for the loader, every rule of `.s6mo` applied.
fn sent(text: &str) -> Result<Vec<(format::Part, Stock)>, String> {
    let m: Sent = serde_json::from_str(text).map_err(|_| "not a model file")?;
    if m.version != 1 || !(1..=MAX_PARTS).contains(&m.parts.len()) {
        return Err("expected version 1 and 1..64 parts".into());
    }
    let mut out = Vec::new();
    for p in m.parts {
        let target = Target { part: p.part, lod: p.lod, vertices: fp(p.points)?, indices: fp(p.triangles)? };
        let stock = Stock { target, low: p.low, high: p.high };
        let part = format::Part {
            target,
            corners: p
                .corners
                .iter()
                .map(|c| format::Corner { position: [c[0], c[1], c[2]], normal: [c[3], c[4], c[5]], rgba: [255; 4] })
                .collect(),
            triangles: p.faces,
        };
        out.push((part, stock));
    }
    let (parts, stocks): (Vec<_>, Vec<_>) = out.iter().cloned().unzip();
    format::encode(&parts, &stocks).map_err(String::from)?;
    Ok(out)
}

fn served(s: &State) -> String {
    if s.served.is_empty() {
        return String::new();
    }
    let parts: usize = s.served.iter().map(|(_, p)| p.len()).sum();
    let owners: Vec<_> = s.served.iter().map(|(o, _)| o.as_str()).collect();
    format!(
        "; server sent {parts} part(s) from [{}]{}",
        owners.join(", "),
        if s.server_off { ", off by you" } else { "" }
    )
}

/// Uses what the server sent, unless the player's own models are on, they switched the server's
/// off, or they're not in free roam. The first resource to list a stock part wins it.
/// `false` while the server's old models couldn't be taken out yet (retry later).
fn refresh(m: &larp_mod_api::Mod, s: &mut State) -> bool {
    if s.active.is_some() && !s.from_server {
        return true;
    }
    if s.from_server && off(s).is_err() {
        m.log("models: stop pending");
        return false;
    }
    if s.served.is_empty() || s.server_off || !allowed(m) {
        return true;
    }
    let mut lazy = swaps::Lazy::default();
    let mut taken = Vec::new();
    for (owner, parts) in &s.served {
        for (p, st) in parts {
            if taken.contains(&st.target.vertices) {
                m.log(&format!("models: [{owner}] a stock part another resource already changes, skipped"));
                continue;
            }
            taken.push(st.target.vertices);
            if let Err(e) = lazy.add(p, *st) {
                m.log(&format!("models: [{owner}] {e}"));
            }
        }
    }
    let a: Arc<dyn Live> = Arc::new(lazy);
    match hook::set(Some(a.clone() as Arc<dyn hook::Find>)) {
        Ok(()) => {
            s.active = Some(a);
            s.from_server = true;
            s.stuck = false;
            BUSY.store(true, Release);
        }
        Err(e) => {
            if !s.stuck {
                m.log(&format!("models: the server's models can't be used here ({e}); tried again when something changes"));
            }
            s.stuck = true;
        }
    }
    true
}

/// A resource started: take its declared model files (path, text), if any. At most
/// `MAX_PARTS` parts per resource; a file that would pass that is left out whole.
pub(crate) fn serve(m: &larp_mod_api::Mod, owner: &str, files: &[(&String, &String)]) {
    let mut parts = Vec::new();
    for (path, text) in files {
        match sent(text) {
            Ok(p) if parts.len() + p.len() <= MAX_PARTS => parts.extend(p),
            Ok(_) => m.log(&format!("models: [{owner}] {path}: more than {MAX_PARTS} parts in all, left out")),
            Err(e) => m.log(&format!("models: [{owner}] {path}: {e}")),
        }
    }
    if UNLOADING.load(Acquire) {
        return;
    }
    let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let had = s.served.iter().any(|(o, _)| o == owner);
    s.served.retain(|(o, _)| o != owner);
    if parts.is_empty() && !had {
        return;
    }
    if !parts.is_empty() {
        m.log(&format!("models: [{owner}] {} part(s) from the server", parts.len()));
        s.served.push((owner.to_owned(), parts));
    }
    // Even when it can't be used now (mid mode switch, say): the tick takes it up later.
    s.stuck = false;
    BUSY.store(true, Release);
    if !refresh(m, &mut s) {
        DIRTY.store(true, Release);
    }
}

/// A resource stopped (`None`: the player left the server): its models are no longer used.
pub(crate) fn release(owner: Option<&str>) {
    let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let before = s.served.len();
    s.served.retain(|(o, _)| owner.is_some_and(|w| w != o));
    if s.served.len() != before {
        // The next tick takes them out of the loader.
        s.stuck = false;
        DIRTY.store(true, Release);
        BUSY.store(true, Release);
    }
}
static DIRTY: AtomicBool = AtomicBool::new(false);

#[cfg(test)]
mod sent_tests {
    const SHA: &str = "4505b9a7a2643c1d017b13a71b1fdec6a2c374cb7f70a3795dc7a8e48cd8c9f2";
    fn data() -> String {
        format!(r#"{{"version":1,"parts":[{{"part":0,"lod":0,"low":[-1,-1,0],"high":[1,1,2],
            "points":[2400,"{SHA}"],"triangles":[672,"{SHA}"],
            "corners":[[0,0,0,0,0,1],[1,0,0,0,0,1],[0,1,2,0,0,1]],"faces":[[0,1,2]]}}]}}"#)
    }
    #[test]
    fn server_files_meet_the_loader_rules() {
        let parts = super::sent(&data()).unwrap();
        assert_eq!(parts.len(), 1);
        assert_eq!(parts[0].0.corners[2].position, [0., 1., 2.]);
        for (from, to) in [("[0,1,2,0,0,1]", "[0,1,3000,0,0,1]"), ("[[0,1,2]]", "[[0,1,5]]"), ("\"version\":1", "\"version\":2"), (SHA, "x")] {
            assert!(super::sent(&data().replacen(from, to, 1)).is_err(), "{to}");
        }
    }
}
