// SPDX-License-Identifier: GPL-3.0-or-later
//! The server's client scripts, run on the laptop for the PS5 player.
//!
//! A FasterMP server sends every player its resources' client scripts (the chat
//! box, the player list, menus...). The PS5 can't run Luau, so the bridge
//! runs them here, in FasterMP's own sandbox (`sixm-script`: one VM per
//! resource, no files, no network, memory and time limits), with the same
//! rules as FasterMP's game client (`mods/sixm/src/resources.rs`):
//! - at the welcome the server names its resources with their hashes; one
//!   cached here (`resources-cache/<hash>.json`, checked against its hash)
//!   runs from the cache, else it is fetched;
//! - what the scripts ask for goes where the PS5 can show it: `ui.show` and
//!   `ui.notify` become SXB1 PANEL / NOTIFY messages the PS5 draws;
//!   `skin`/`teleport` become CMD messages;
//! - their keys come from the PS5's controller (PAD) and from typed text
//!   (TEXT: the companion page or the bridge's terminal).
//!
//! HTML pages (NUI) can't be drawn on the PS5: `SendNUIMessage` says no, and
//! FasterMP's resources then use their native panels (the chat box does). The
//! companion page (`companion.rs`) shows them on a phone or the laptop.
//! FiveM-style resources are not run yet (their natives need the game).

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::PathBuf;
use std::rc::Rc;

use larp_net::{Bundle, Client, Event, ResourceRef, View};
use mlua::{Table, Value, Variadic};
use sixm_script::{Json, Limits, Vm, to_json, to_lua};

/// A row of a panel: its band (0 plain, 1 title, 2 selected, 3 rule, 4 head)
/// and its spans (column, text, tone).
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub band: u8,
    pub spans: Vec<(u16, String, Tone)>,
}

/// A colour: a named one, or RGB.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tone {
    Named(u8), // 0 text, 1 heading, 2 dim, 3 value, 4 good, 5 warn, 6 accent, 7 red
    Rgb(u8, u8, u8),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Panel {
    pub columns: u16,
    pub rows: Vec<Row>,
}

/// What the scripts asked of the PS5 this tick.
#[derive(Clone, Debug, PartialEq)]
pub enum ToPs5 {
    /// Surface 0 (left) or 1 (hud): the panel, or None to hide it.
    Panel(u8, Option<Panel>),
    Notify(String, u32),
    /// Play as another ped (model hash), or None: be yourself again.
    Skin(Option<u64>),
    Teleport([f32; 3]),
}

enum Out {
    Emit(String, Vec<Json>),
    Command(String),
    Execute(String),
}

#[derive(Default)]
struct Shared {
    me: Option<(u32, String)>,
    view: Option<View>,
    out: Vec<Out>,
    to_ps5: Vec<ToPs5>,
    /// Who shows on each surface.
    surfaces: [Option<String>; 2],
    /// Resources holding the keys (the game gets none while any does).
    capture: BTreeSet<String>,
    /// Resources asking for typed text, newest last: the newest gets it.
    text: Vec<String>,
    /// This tick's typed text (for the resource that has the typing).
    typed: String,
    /// Keys pressed this tick (names as `input.pressed` takes them), and held.
    pressed: BTreeSet<String>,
    down: BTreeSet<String>,
    /// PS5 pad buttons pressed this tick, and held (bits, PS layout).
    pad_pressed: u32,
    pad_down: u32,
    /// L1 / R1 tapped this tick (pressed and let go with nothing else pressed meanwhile), and the
    /// ones held so far with nothing else pressed (M15c).
    taps: u32,
    clean: u32,
    /// Pages the resources put in FasterMP's menu (`ui.page`), for the peds resource's F3 menu (M15c).
    menu: MenuPages,
    /// M15c: resources whose page (NUI) holds the controller, and the player list being received.
    nui_focus: BTreeSet<String>,
    /// M15c: each resource's latest panel per surface (with when it came); what the PS5 shows is
    /// picked from these once a tick (`arbitrate`), and what it last got.
    panels: [BTreeMap<String, (u64, Panel)>; 2],
    panel_clock: u64,
    sent: [Option<Panel>; 2],
    /// M15c: the PS5 player's last state (the server never echoes our own), for `player(me)`.
    own: Option<([f32; 3], f32)>,
    roster: Vec<Json>,
    roster_head: Json,
    skin: Option<u64>,
}

/// M15c: the HTML pages the PS5 can't show, drawn as panels instead. Only FasterMP's own player list
/// (roster: left box) and voice range map (voice: the hud) are known; any other page says no.
const NUI_PANELS: &[&str] = &["roster", "voice"];

fn roster_panel(head: &Json, rows: &[Json]) -> Panel {
    let cut = |t: &str, n: usize| -> String { t.chars().filter(|c| !c.is_control()).take(n).collect() };
    let mut title = vec![(0, format!("Players ({})", rows.len()), Tone::Named(1))];
    if let Some(ms) = head["latency"].as_u64() { title.push((22, format!("ping {ms} ms"), Tone::Named(2))); }
    let mut out = vec![Row { band: 1, spans: title }];
    for r in rows.iter().take(17) {
        let me = r["self"].as_bool() == Some(true);
        let mut spans = vec![(0, format!("#{}", r["id"].as_u64().unwrap_or(0)), Tone::Named(3)), (7, cut(r["name"].as_str().unwrap_or("?"), 26), Tone::Named(if me { 6 } else { 0 }))];
        if me { spans.push((34, "you".into(), Tone::Named(2))); }
        if r["muted"].as_bool() == Some(true) { spans.push((34, "muted".into(), Tone::Named(5))); }
        out.push(Row { band: 0, spans });
    }
    if rows.len() > 17 { out.push(Row { band: 0, spans: vec![(0, format!("and {} more", rows.len() - 17), Tone::Named(2))] }); }
    let close = head["closeKey"].as_str().map(|k| format!("{k} or Circle closes")).unwrap_or_else(|| "Circle closes".into());
    out.push(Row { band: 0, spans: vec![(0, close, Tone::Named(2))] });
    Panel { columns: 40, rows: out }
}

fn voicemap_panel(map: &Json) -> Panel {
    let metres = map["metres"].as_f64().unwrap_or(0.0);
    let mut out = vec![Row { band: 1, spans: vec![(0, format!("Voice range {metres:.0} m"), Tone::Named(1))] }];
    let mut rows: Vec<&Json> = map["rows"].as_array().map(|a| a.iter().collect()).unwrap_or_default();
    rows.sort_by(|a, b| a["d"].as_f64().unwrap_or(1e9).total_cmp(&b["d"].as_f64().unwrap_or(1e9)));
    if rows.is_empty() { out.push(Row { band: 0, spans: vec![(0, "no one near".into(), Tone::Named(2))] }); }
    for r in rows.iter().take(10) {
        let inside = r["inside"].as_bool() == Some(true);
        let name: String = r["name"].as_str().unwrap_or("?").chars().filter(|c| !c.is_control()).take(20).collect();
        out.push(Row { band: 0, spans: vec![(0, name, Tone::Named(if inside { 4 } else { 2 })), (22, format!("{:.0} m", r["d"].as_f64().unwrap_or(0.0)), Tone::Named(3)),
            (29, if inside { "in range" } else { "out" }.into(), Tone::Named(if inside { 4 } else { 2 }))] });
    }
    Panel { columns: 38, rows: out }
}

/// FasterMP's menu pages (mods/sixm/src/resources.rs `MenuPages`, p11.197): each resource may publish
/// one page; the stock F3 menu (the peds resource) lists them and picks a row, which goes back to
/// its resource as the `menu_select` event.
#[derive(Default)]
struct MenuPages {
    removed: u64,
    epoch: u64,
    pages: BTreeMap<String, (u64, Json)>,
    pending: Option<(String, u64, String)>,
}

fn valid_page(page: &Json) -> bool {
    fn text(v: &Json, max: usize) -> bool {
        v.as_str().is_some_and(|s| s.len() <= max && !s.trim().is_empty() && !s.contains(char::is_control))
    }
    let Some(rows) = page["rows"].as_array() else { return false };
    let mut ids = BTreeSet::new();
    text(&page["title"], 48) && page.as_object().is_some_and(|m| m.len() == 2)
        && (1..=100).contains(&rows.len()) && rows.iter().all(|row| {
            let Some(id) = row["id"].as_str() else { return false };
            !id.is_empty() && id.len() <= 48 && ids.insert(id)
                && id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
                && text(&row["label"], 80)
                && row.as_object().is_some_and(|m| m.iter().all(|(k, v)| match k.as_str() {
                    "id" | "label" => true,
                    "admin" | "state" => v.is_boolean(),
                    "number" => v.as_f64().is_some_and(|n| n.abs() <= 1e6 && n.fract() == 0.0),
                    _ => false,
                }))
        })
}

impl MenuPages {
    fn withdraw(&mut self, owner: &str) {
        if self.pages.remove(owner).is_some() { self.removed += 1; }
        if owner == "peds" || self.pending.as_ref().is_some_and(|p| p.0 == owner) { self.pending = None; }
    }
    fn publish(&mut self, owner: &str, page: Json) -> bool {
        if !valid_page(&page) { return false; }
        if let Some((_, old)) = self.pages.get_mut(owner) {
            let a = old["rows"].as_array().unwrap();
            let b = page["rows"].as_array().unwrap();
            // display-only changes keep the page's revision (a pick made on it stays good)
            if old["title"] == page["title"] && a.len() == b.len()
                && a.iter().zip(b).all(|(x, y)| ["id", "label", "admin"].iter().all(|k| x[*k] == y[*k])) {
                *old = page;
                return true;
            }
        }
        if self.pages.len() >= 64 && !self.pages.contains_key(owner) { return false; }
        self.epoch += 1;
        self.pages.insert(owner.to_owned(), (self.epoch, page));
        true
    }
    fn pick(&mut self, owner: String, rev: u64, id: String) -> bool {
        let Some((version, page)) = self.pages.get(&owner) else { return false };
        if self.pending.is_some() || *version != rev || !page["rows"].as_array().unwrap().iter().any(|row| row["id"] == id) {
            return false;
        }
        self.pending = Some((owner, rev, id));
        true
    }
    fn take(&mut self) -> Option<(String, String)> {
        let (owner, rev, id) = self.pending.take()?;
        (self.pages.get(&owner)?.0 == rev).then_some((owner, id))
    }
}

/// FasterMP's actions (mods/sixm/src/keys.rs, p11.197): id, the key name scripts use for it, and its
/// controller combo on the PS5 (PS layout). FasterMP's own pad defaults, Xbox names turned into PS
/// buttons; the actions FasterMP leaves without a pad button get one here, marked "PS5".
pub const ACTIONS: &[(&str, &str, u32)] = {
    use pad::*;
    &[
        ("menu", "f8", R1 | UP),           // the server browser
        ("console", "f9", 0),              // FasterMP's console: on the PS5, commands go through chat ("/")
        ("ride", "h", R1 | RIGHT),
        ("spawn", "f3", L1 | LEFT),        // the F3 menu (peds): peds, cars, and every resource's page
        ("chat", "t", L1 | RIGHT),
        ("command_chat", "slash", L1 | UP),// PS5: chat opened with "/" typed
        ("roster", "grave", R1 | DOWN),    // the player list
        ("talk", "n", TOUCHPAD),           // PS5: hold the touchpad to talk
        ("up", "up", UP),
        ("down", "down", DOWN),
        ("left", "left", LEFT),
        ("right", "right", RIGHT),
        ("accept", "enter", CROSS),
        ("back", "escape", CIRCLE),
        ("secondary", "r", SQUARE),
        ("tertiary", "m", TRIANGLE),
        ("page_up", "pageup", L1),         // a tap of L1
        ("page_down", "pagedown", R1),     // a tap of R1
        ("hotmic", "", R1 | LEFT),         // PS5: hot mic on / off
        ("voicemap", "f11", L1 | DOWN),    // PS5: the voice range map
    ]
};

pub fn action(id: &str) -> Option<(&'static str, u32)> {
    ACTIONS.iter().find(|a| a.0 == id).map(|a| (a.1, a.2))
}

const MODS: u32 = pad::L1 | pad::R1;
fn primary(b: u32) -> u32 {
    if b & !MODS == 0 { b } else { b & !MODS }
}
/// keys.rs `pad_matches`: the combo is held, and L1/R1 are held exactly as the combo says
/// (so R1 + Up is not also Up).
fn pad_matches(held: u32, b: u32) -> bool {
    if b == 0 || held & b != b { return false; }
    let p = primary(b);
    p == b && b & MODS != 0 || held & MODS == b & MODS
}
/// Whether the action with combo `b` was pressed this tick: L1 or R1 alone is a tap; anything else
/// is its button going down with the right modifiers held (keys.rs `pad_edge_matches`).
pub fn pad_action(pressed: u32, held: u32, taps: u32, b: u32) -> bool {
    if b == 0 { return false; }
    if b & !MODS == 0 { return taps & b != 0; }
    let p = primary(b);
    pressed & p != 0 && pad_matches(held | p, b)
}
/// How a combo is shown (scripts put it in hints: "Open L1 + Left again").
pub fn pad_label(b: u32) -> String {
    use pad::*;
    if b == 0 { return "unbound".into(); }
    let name = |x: u32| match x {
        UP => "Up", DOWN => "Down", LEFT => "Left", RIGHT => "Right", CROSS => "Cross", CIRCLE => "Circle",
        SQUARE => "Square", TRIANGLE => "Triangle", L1 => "L1", R1 => "R1", TOUCHPAD => "Touchpad", OPTIONS => "Options",
        _ => "?",
    };
    let p = primary(b);
    let m = b & !p;
    if m == 0 { name(p).into() } else { format!("{} + {}", name(m), name(p)) }
}

impl Shared {
    fn put(&mut self, k: u8, owner: &str, p: Option<Panel>) {
        let k = (k as usize).min(1);
        match p {
            Some(p) => { self.panel_clock += 1; let c = self.panel_clock; self.panels[k].insert(owner.to_owned(), (c, p)); }
            None => { self.panels[k].remove(owner); }
        }
    }
    /// What each surface shows: the panel of a resource that holds the controller (a menu, the open
    /// chat box) wins, else the newest; only changes go to the PS5.
    fn arbitrate(&mut self) {
        for k in 0..2 {
            let pick = self.panels[k].iter().filter(|(o, _)| self.capture.contains(*o)).max_by_key(|(_, (c, _))| *c)
                .or_else(|| self.panels[k].iter().max_by_key(|(_, (c, _))| *c))
                .map(|(o, (_, p))| (o.clone(), p.clone()));
            self.surfaces[k] = pick.as_ref().map(|x| x.0.clone());
            let p = pick.map(|x| x.1);
            if p != self.sent[k] {
                self.sent[k] = p.clone();
                self.to_ps5.push(ToPs5::Panel(k as u8, p));
            }
        }
    }
    fn typing(&self, who: &str) -> bool {
        self.text.last().is_some_and(|w| w == who)
    }
    fn others_typing(&self, who: &str) -> bool {
        !self.text.is_empty() && !self.typing(who)
    }
}

/// PS5 pad bits (the PS layout of the LDP1 packet / scePad): what the
/// FasterMP names mean. Xbox A = cross, B = circle, X = square, Y = triangle.
pub mod pad {
    pub const UP: u32 = 0x0010;
    pub const RIGHT: u32 = 0x0020;
    pub const DOWN: u32 = 0x0040;
    pub const LEFT: u32 = 0x0080;
    pub const L1: u32 = 0x0400;
    pub const R1: u32 = 0x0800;
    pub const TRIANGLE: u32 = 0x1000;
    pub const CIRCLE: u32 = 0x2000;
    pub const CROSS: u32 = 0x4000;
    pub const SQUARE: u32 = 0x8000;
    pub const OPTIONS: u32 = 0x0008;
    pub const TOUCHPAD: u32 = 0x100000;
}

fn pad_bits(name: &str) -> Option<(u32, u32)> {
    use pad::*;
    Some(match name {
        "a" => (CROSS, 0),
        "b" => (CIRCLE, 0),
        "x" => (SQUARE, 0),
        "y" => (TRIANGLE, 0),
        "up" => (UP, 0),
        "down" => (DOWN, 0),
        "left" => (LEFT, 0),
        "right" => (RIGHT, 0),
        "rb+up" => (UP, R1),
        "rb+down" => (DOWN, R1),
        "lb+left" => (LEFT, L1),
        "lb+right" => (RIGHT, L1),
        "lb" => (L1, 0),
        "rb" => (R1, 0),
        _ => return None,
    })
}

struct Running {
    vm: Vm,
    hash: String,
}

pub struct Host {
    running: BTreeMap<String, Running>,
    wanted: BTreeMap<String, String>,
    shared: Rc<RefCell<Shared>>,
    cache: PathBuf,
    /// Lines for the log / the companion page's console.
    pub lines: VecDeque<String>,
}

fn tone(v: &Value) -> Tone {
    match v {
        Value::String(s) => Tone::Named(match s.to_str().map(|s| s.to_owned()).unwrap_or_default().as_str() {
            "heading" => 1,
            "dim" => 2,
            "value" => 3,
            "good" => 4,
            "warn" => 5,
            "accent" => 6,
            "red" => 7,
            _ => 0,
        }),
        Value::Table(t) => {
            let c = |i: usize| t.raw_get::<f64>(i).unwrap_or(255.0).clamp(0.0, 255.0) as u8;
            Tone::Rgb(c(1), c(2), c(3))
        }
        _ => Tone::Named(0),
    }
}

fn surface(name: &str) -> mlua::Result<u8> {
    match name {
        "left" | "menu" => Ok(0),
        "hud" | "right" => Ok(1),
        _ => Err(mlua::Error::runtime(format!("no surface `{name}` (left or hud)"))),
    }
}

/// M15c: the bundled scripts' keyboard hints, as the PS5 player presses them (exact phrases only:
/// a chat line that happens to say "Enter" stays as it is). Longest first.
const PS5_HINTS: &[(&str, &str)] = &[
    ("Enter: send | Esc: close | Tab: complete | Up/Down: what you sent | PgUp/PgDn: scroll",
     "Send: send | Cancel: close | Up/Down: what you sent | L1/R1: scroll"),
    ("  Enter pick  Bksp back  F3 close", "  Cross pick  Circle back  L1+Left close"),
    ("F3, Map marker, or /meet go", "L1+Left, Map marker, or /meet go"),
    ("Up/Down to choose, Esc to leave", "Up/Down to choose, Circle to leave"),
    ("Open F3 again.", "Open L1+Left again."),
    ("E: set the start line", "Left: set the start line"),
    ("/help Enter Esc", "/help Send Cancel"),
    ("Esc to leave", "Circle to leave"),
];
pub fn ps5_words(t: &str) -> String {
    for (a, b) in PS5_HINTS {
        if t.contains(a) { return t.replace(a, b); }
    }
    t.to_string()
}

/// A script's rows as a panel (FasterMP's limits: 40 rows, 32 spans, 200 chars).
fn panel(columns: u16, rows: Table) -> mlua::Result<Panel> {
    let mut p = Panel { columns: columns.clamp(4, 120), rows: Vec::new() };
    for row in rows.sequence_values::<Table>().take(40) {
        let row = row?;
        let band = match row.raw_get::<Option<String>>("band")?.as_deref() {
            Some("title") => 1,
            Some("selected") => 2,
            Some("rule") => 3,
            Some("head") => 4,
            _ => 0,
        };
        let mut spans = Vec::new();
        if let Some(list) = row.raw_get::<Option<Table>>("spans")? {
            for span in list.sequence_values::<Table>().take(32) {
                let span = span?;
                let col = span.raw_get::<Option<f64>>(1)?.unwrap_or(0.0).clamp(0.0, 200.0) as u16;
                let text: String = ps5_words(&span.raw_get::<Option<String>>(2)?.unwrap_or_default()).chars().take(200).collect();
                spans.push((col, text, tone(&span.raw_get::<Value>(3)?)));
            }
        }
        p.rows.push(Row { band, spans });
    }
    Ok(p)
}

impl Host {
    pub fn new(cache: PathBuf) -> Host {
        Host { running: BTreeMap::new(), wanted: BTreeMap::new(), shared: Rc::default(), cache, lines: VecDeque::new() }
    }

    fn say(&mut self, text: String) {
        log!("resources: {text}");
        self.lines.push_back(text);
        while self.lines.len() > 200 {
            self.lines.pop_front();
        }
    }

    fn cache_path(&self, hash: &str) -> PathBuf {
        self.cache.join(format!("{hash}.json"))
    }

    fn cached(&self, r: &ResourceRef) -> Option<Bundle> {
        if r.hash.len() != 64 || !r.hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let b: Bundle = serde_json::from_str(&std::fs::read_to_string(self.cache_path(&r.hash)).ok()?).ok()?;
        (b.name == r.name && b.hash == r.hash && b.is_whole()).then_some(b)
    }

    fn keep(&self, b: &Bundle) {
        let _ = std::fs::create_dir_all(&self.cache);
        if let Ok(text) = serde_json::to_string(b) {
            let _ = std::fs::write(self.cache_path(&b.hash), text);
        }
    }

    /// Which resource shows on surface `k` now.
    /// The PS5 player's own state as it was sent (M15c).
    pub fn set_own(&mut self, pos: [f32; 3], heading: f32) {
        self.shared.borrow_mut().own = Some((pos, heading));
    }
    /// A resource's own latest panel on a surface, shown or not (M15c: the chat feed reads the chat box).
    pub fn panel_of(&self, k: u8, owner: &str) -> Option<Panel> {
        self.shared.borrow().panels[(k as usize).min(1)].get(owner).map(|(_, p)| p.clone())
    }

    pub fn running(&self) -> Vec<String> {
        self.running.keys().cloned().collect()
    }

    /// A network event (those for resources; the rest are ignored).
    pub fn event(&mut self, client: &Client, e: &Event) {
        match e {
            Event::Disconnected(_) | Event::Refused(_) => self.stop_all(),
            Event::Resources(list) => {
                let gone: Vec<String> = self.running.keys().filter(|n| !list.iter().any(|r| &r.name == *n)).cloned().collect();
                for n in gone {
                    self.stop(&n);
                }
                self.wanted.clear();
                for r in list {
                    self.want(client, r.clone());
                }
            }
            Event::Started(r) => self.want(client, r.clone()),
            Event::Stopped(name) => {
                self.wanted.remove(name);
                self.stop(name);
            }
            Event::Bundle(b) => {
                if self.wanted.get(&b.name) != Some(&b.hash) {
                    self.say(format!("{} came unasked (or changed since); dropped", b.name));
                    return;
                }
                if !b.is_whole() {
                    self.say(format!("resource {}: its files don't match their hash; not run", b.name));
                    return;
                }
                self.wanted.remove(&b.name);
                self.keep(b);
                self.start(b.clone());
            }
            Event::Script { name, args } => {
                let mut errs = Vec::new();
                for (rname, r) in &self.running {
                    if r.vm.listens(name) {
                        errs.extend(r.vm.fire_net(name, None, args).into_iter().map(|e| format!("[{rname}] {e}")));
                    }
                }
                for e in errs {
                    self.say(e);
                }
            }
            Event::Notice(text) => self.fire_all("server_notice", &[Json::from(text.clone())]),
            Event::Joined(p) => self.fire_all("player_joined", &[serde_json::json!({"id": p.id, "name": p.name})]),
            Event::Left(id) => {
                let name = self.shared.borrow().view.as_ref().and_then(|v| v.players.get(id).map(|p| p.name.clone()));
                self.fire_all("player_left", &[serde_json::json!({"id": id, "name": name})]);
            }
            _ => {}
        }
    }

    fn fire_all(&mut self, event: &str, args: &[Json]) {
        let mut errs = Vec::new();
        for (name, r) in &self.running {
            errs.extend(r.vm.fire(event, args).into_iter().map(|e| format!("[{name}] {e}")));
        }
        for e in errs {
            self.say(e);
        }
    }

    fn want(&mut self, client: &Client, r: ResourceRef) {
        if self.running.get(&r.name).is_some_and(|x| x.hash == r.hash) {
            return;
        }
        match self.cached(&r) {
            Some(b) => self.start(b),
            None => {
                self.wanted.insert(r.name.clone(), r.hash.clone());
                client.fetch(&r.name);
            }
        }
    }

    pub fn stop_all(&mut self) {
        for n in self.running() {
            self.stop(&n);
        }
        self.wanted.clear();
    }

    fn stop(&mut self, name: &str) {
        let Some(r) = self.running.remove(name) else { return };
        if name == "voice" {
            crate::voice::WIDEBAND.store(false, std::sync::atomic::Ordering::Release);
        }
        let errs = r.vm.fire("resource_stopping", &[]);
        for e in errs {
            self.say(format!("[{name}] {e}"));
        }
        {
            let mut s = self.shared.borrow_mut();
            s.capture.remove(name);
            s.text.retain(|w| w != name);
            s.menu.withdraw(name);
            s.nui_focus.remove(name);
            for k in 0..2u8 { s.put(k, name, None); }
            s.arbitrate();
        }
        self.say(format!("resource {name} stopped"));
    }

    fn start(&mut self, b: Bundle) {
        let name = b.name.clone();
        self.stop(&name);
        if b.files.contains_key(sixm_script::fivem::INDEX) {
            self.say(format!("resource {name}: a FiveM resource; not run on the PS5 yet (its natives need the game)"));
            return;
        }
        let made = (|| -> Result<Vm, String> {
            let channel = name.clone();
            let vm = Vm::new(&name, Limits::CLIENT, move |l| log!("[{channel}] {l}"))?;
            self.api(&vm, &b)?;
            for path in &b.scripts {
                let source = b.files.get(path).ok_or_else(|| format!("{path}: not sent"))?;
                vm.load(path, source).map_err(|e| format!("{path}: {e}"))?;
            }
            Ok(vm)
        })();
        match made {
            Ok(vm) => {
                let errs = vm.fire("resource_started", &[Json::from(name.clone())]);
                self.running.insert(name.clone(), Running { vm, hash: b.hash.clone() });
                for e in errs {
                    self.say(format!("[{name}] {e}"));
                }
                self.say(format!("resource {name} running ({})", &b.hash[..8.min(b.hash.len())]));
            }
            Err(e) => self.say(format!("resource {name} not run: {e}")),
        }
    }

    /// The functions FasterMP gives client scripts, aimed at the PS5.
    fn api(&self, vm: &Vm, b: &Bundle) -> Result<(), String> {
        let name = b.name.clone();
        vm.function("", "IsTitleOverlayOpen", |_, ()| Ok(false))?;
        if name == "voice" {
            vm.function("voice", "wideband", |_, ()| {
                crate::voice::WIDEBAND.store(true, std::sync::atomic::Ordering::Release);
                Ok(())
            })?;
        }
        // No HTML on the PS5: resources fall back to their native panels.
        // M15c: FasterMP's player list and voice range map, drawn as panels (NUI_PANELS); other pages: no page
        if NUI_PANELS.contains(&name.as_str()) {
            vm.enable_nui_callbacks()?;
            vm.function("", "IsNuiReady", |_, ()| Ok(true))?;
            let (shared, owner) = (self.shared.clone(), name.clone());
            vm.function("", "IsNuiFocused", move |_, ()| Ok(shared.borrow().nui_focus.contains(&owner)))?;
            vm.function("", "SetNuiFocusKeepInput", |_, _: Variadic<Value>| Ok(()))?;
            let (shared, owner) = (self.shared.clone(), name.clone());
            vm.function("", "SetNuiFocus", move |_, (focus, _cursor): (bool, Option<bool>)| {
                let mut s = shared.borrow_mut();
                if focus { s.nui_focus.insert(owner.clone()); s.capture.insert(owner.clone()); }
                else { s.nui_focus.remove(&owner); s.capture.remove(&owner); }
                Ok(true)
            })?;
            let (shared, owner) = (self.shared.clone(), name.clone());
            vm.function("", "SendNUIMessage", move |_, msg: Value| {
                let Ok(m) = sixm_script::nui::message(msg) else { return Ok((false, Some("bad message".to_string()))) };
                let mut s = shared.borrow_mut();
                let shown = |s: &mut Shared, k: u8, p: Option<Panel>| s.put(k, &owner, p);
                match (owner.as_str(), m["type"].as_str().unwrap_or("")) {
                    ("roster", "sixm-roster-start") => { s.roster_head = m.clone(); s.roster.clear(); }
                    ("roster", "sixm-roster-part") => { let rows = m["rows"].as_array().cloned().unwrap_or_default(); s.roster.extend(rows); }
                    ("roster", "sixm-roster-commit") => { let p = roster_panel(&s.roster_head, &s.roster); shown(&mut s, 0, Some(p)); }
                    ("roster", "sixm-roster-close") => shown(&mut s, 0, None),
                    ("voice", "sixm-voicemap") => { let p = voicemap_panel(&m["map"]); shown(&mut s, 1, Some(p)); }
                    ("voice", "sixm-voicemap-hide") => shown(&mut s, 1, None),
                    _ => return Ok((false, Some("no page on the PS5".to_string()))),
                }
                Ok((true, None))
            })?;
        } else {
            vm.function("", "IsNuiReady", |_, ()| Ok(false))?;
            vm.function("", "IsNuiFocused", |_, ()| Ok(false))?;
            vm.function("", "SendNUIMessage", |_, _: Value| Ok((false, Some("no page on the PS5".to_string()))))?;
        }
        let shared = self.shared.clone();
        vm.function("net", "emit", move |lua, (event, args): (String, Variadic<Value>)| {
            shared.borrow_mut().out.push(Out::Emit(event, to_json(lua, args)?));
            Ok(())
        })?;
        let shared = self.shared.clone();
        vm.function("", "execute", move |_, line: String| {
            shared.borrow_mut().out.push(Out::Execute(line));
            Ok(())
        })?;

        let (shared, owner) = (self.shared.clone(), name.clone());
        vm.function("ui", "show", move |_, (surf, columns, rows): (String, u16, Table)| {
            let k = surface(&surf)?;
            let p = panel(columns, rows)?;
            shared.borrow_mut().put(k, &owner, Some(p));
            Ok(true)
        })?;
        let (shared, owner) = (self.shared.clone(), name.clone());
        vm.function("ui", "hide", move |_, surf: String| {
            let k = surface(&surf)?;
            shared.borrow_mut().put(k, &owner, None);
            Ok(())
        })?;
        let shared = self.shared.clone();
        vm.function("ui", "notify", move |_, (text, ms): (String, Option<u32>)| {
            shared.borrow_mut().to_ps5.push(ToPs5::Notify(ps5_words(&text).chars().take(300).collect(), ms.unwrap_or(4000).clamp(500, 15_000)));
            Ok(())
        })?;

        let (shared, owner) = (self.shared.clone(), name.clone());
        vm.function("input", "capture", move |_, on: bool| {
            let mut s = shared.borrow_mut();
            if on { s.capture.insert(owner.clone()); } else { s.capture.remove(&owner); }
            Ok(())
        })?;
        let (shared, owner) = (self.shared.clone(), name.clone());
        vm.function("input", "text", move |_, on: bool| {
            let mut s = shared.borrow_mut();
            s.text.retain(|w| w != &owner);
            if on {
                s.text.push(owner.clone());
                s.capture.insert(owner.clone());
            }
            Ok(())
        })?;
        let (shared, owner) = (self.shared.clone(), name.clone());
        vm.function("input", "typed", move |_, ()| {
            let mut s = shared.borrow_mut();
            Ok(if s.typing(&owner) { std::mem::take(&mut s.typed) } else { String::new() })
        })?;
        let (shared, owner) = (self.shared.clone(), name.clone());
        vm.function("input", "pressed", move |_, k: String| {
            let s = shared.borrow();
            Ok(!s.others_typing(&owner) && s.pressed.contains(&k.to_ascii_lowercase()))
        })?;
        let (shared, owner) = (self.shared.clone(), name.clone());
        vm.function("input", "down", move |_, k: String| {
            let s = shared.borrow();
            Ok(!s.others_typing(&owner) && s.down.contains(&k.to_ascii_lowercase()))
        })?;
        let (shared, owner) = (self.shared.clone(), name.clone());
        vm.function("input", "pad_pressed", move |_, b: String| {
            let s = shared.borrow();
            Ok(!s.others_typing(&owner)
                && pad_bits(&b).is_some_and(|(bit, held)| s.pad_pressed & bit != 0 && s.pad_down & held == held))
        })?;
        vm.function("input", "has_key", |_, _: String| Ok(true))?;
        // M15c: FasterMP's actions, on the PS5's controller (ACTIONS). A key press that came as typed text
        // (Enter / Escape from the PS5 keyboard) counts too. While another resource's box has the
        // typing, only presses that type nothing get through: on the PS5 that is every pad press.
        let (shared, owner) = (self.shared.clone(), name.clone());
        vm.function("input", "action_pressed", move |_, id: String| {
            let s = shared.borrow();
            let Some((key, b)) = action(&id) else { return Ok(false) };
            let pad = pad_action(s.pad_pressed, s.pad_down, s.taps, b);
            let key = !key.is_empty() && s.pressed.contains(key);
            Ok(if s.others_typing(&owner) { pad } else { pad || key })
        })?;
        let shared = self.shared.clone();
        vm.function("input", "action_pad_pressed", move |_, id: String| {
            let s = shared.borrow();
            Ok(action(&id).is_some_and(|(_, b)| pad_action(s.pad_pressed, s.pad_down, s.taps, b)))
        })?;
        vm.function("input", "action_types_nothing", |_, (id, pad): (String, Option<bool>)| {
            Ok(pad.unwrap_or(false) || action(&id).is_some_and(|(k, _)| k.len() > 1 && k.starts_with('f') && k[1..].bytes().all(|c| c.is_ascii_digit())))
        })?;
        vm.function("input", "action_key", |_, id: String| Ok(action(&id).map(|(_, b)| pad_label(b))))?;
        // M15c: FasterMP's menu pages (resources.rs): only the peds resource (the F3 menu) lists and picks
        let (shared, owner) = (self.shared.clone(), name.clone());
        vm.function("ui", "page", move |lua, (arg, rev, id): (Value, Option<u64>, Option<String>)| {
            if owner == "peds" {
                let Value::String(op) = arg else { return Ok(Value::Boolean(false)) };
                let op = op.to_str()?.to_string();
                if let (Some(rev), Some(id)) = (rev, id) {
                    return Ok(Value::Boolean(shared.borrow_mut().menu.pick(op, rev, id)));
                }
                if op == "epoch" { return Ok(Value::Number(shared.borrow().menu.removed as f64)); }
                if op != "list" { return Ok(Value::Nil); }
                let list = Json::Array(shared.borrow().menu.pages.iter().map(|(name, (rev, page))| {
                    serde_json::json!({"owner": name, "rev": rev, "title": page["title"], "rows": page["rows"]})
                }).collect());
                return to_lua(lua, &list);
            }
            if matches!(arg, Value::Nil) {
                shared.borrow_mut().menu.withdraw(&owner);
                return Ok(Value::Boolean(true));
            }
            let Ok(page) = sixm_script::nui::message(arg) else { return Ok(Value::Boolean(false)) };
            Ok(Value::Boolean(shared.borrow_mut().menu.publish(&owner, page)))
        })?;
        let shared = self.shared.clone();
        vm.function("input", "overlay_busy", move |_, ()| Ok(!shared.borrow().capture.is_empty()))?;

        let shared = self.shared.clone();
        vm.function("", "roster_session", move |lua, ()| {
            let s = shared.borrow();
            let latency = s.view.as_ref().and_then(|v| v.server_rtt).map(|r| r.as_millis().min(99_999) as u32);
            to_lua(lua, &serde_json::json!({ "mode": "free", "latency": latency }))
        })?;
        let shared = self.shared.clone();
        vm.function("", "me", move |lua, ()| match &shared.borrow().me {
            Some((id, name)) => to_lua(lua, &serde_json::json!({"id": id, "name": name})),
            None => Ok(Value::Nil),
        })?;
        let shared = self.shared.clone();
        vm.function("", "players", move |lua, ()| {
            let s = shared.borrow();
            let mut list: Vec<Json> = Vec::new();
            if let Some((id, name)) = &s.me {
                list.push(serde_json::json!({"id": id, "name": name}));
            }
            if let Some(v) = &s.view {
                list.extend(v.players.values().map(|p| serde_json::json!({"id": p.id, "name": p.name})));
            }
            to_lua(lua, &Json::Array(list))
        })?;
        let shared = self.shared.clone();
        vm.function("", "player", move |lua, id: u32| {
            let s = shared.borrow();
            let pos = |p: [f32; 3]| serde_json::json!({"x": p[0], "y": p[1], "z": p[2]});
            let v = s.view.as_ref();
            let j = match &s.me {
                // our own place: the state the PS5 sent last
                Some((me, name)) if *me == id => Some(serde_json::json!({"id": id, "name": name,
                    "pos": s.own.map(|o| pos(o.0)), "heading": s.own.map(|o| o.1)})),
                _ => v.and_then(|v| v.players.get(&id).map(|p| serde_json::json!({"id": id, "name": p.name,
                    "pos": v.states.get(&id).map(|(st, _)| pos(st.pos)), "heading": v.states.get(&id).map(|(st, _)| st.heading)}))),
            };
            match j { Some(j) => to_lua(lua, &j), None => Ok(Value::Nil) }
        })?;
        let shared = self.shared.clone();
        vm.function("skin", "set", move |_, model: String| {
            let model = u64::from_str_radix(model.trim_start_matches("0x"), 16).map_err(|_| mlua::Error::runtime("not a model hash"))?;
            let mut s = shared.borrow_mut();
            s.skin = Some(model);
            s.to_ps5.push(ToPs5::Skin(Some(model)));
            Ok(())
        })?;
        let shared = self.shared.clone();
        vm.function("skin", "reset", move |_, ()| {
            let mut s = shared.borrow_mut();
            s.skin = None;
            s.to_ps5.push(ToPs5::Skin(None));
            Ok(())
        })?;
        let shared = self.shared.clone();
        vm.function("skin", "current", move |_, ()| Ok(shared.borrow().skin.map(|m| format!("{m:016x}"))))?;
        let shared = self.shared.clone();
        vm.function("teleport", "to", move |_, (x, y, z): (f32, f32, f32)| {
            if ![x, y, z].iter().all(|v| v.is_finite() && v.abs() < 100_000.0) {
                return Err(mlua::Error::runtime("not a place"));
            }
            shared.borrow_mut().to_ps5.push(ToPs5::Teleport([x, y, z]));
            Ok(())
        })?;
        vm.function("teleport", "busy", |_, ()| Ok(false))?;
        let files = b.files.clone();
        vm.function("files", "read", move |_, path: String| Ok(files.get(&path).cloned()))?;
        vm.set("CLIENT", true)?;
        Ok(())
    }

    /// Typed text for the resource with the typing ("\r" Enter, "\u{8}"
    /// Backspace, "\u{1b}" Escape), and named key presses.
    pub fn type_text(&mut self, text: &str) {
        self.shared.borrow_mut().typed.push_str(text);
    }
    pub fn press_key(&mut self, key: &str) {
        self.shared.borrow_mut().pressed.insert(key.to_ascii_lowercase());
    }
    /// Whether a resource holds the keys / wants typing (the PS5 then keeps its
    /// controller out of the game while a box is open).
    pub fn capturing(&self) -> bool {
        !self.shared.borrow().capture.is_empty()
    }
    pub fn texting(&self) -> bool {
        !self.shared.borrow().text.is_empty()
    }

    /// Once a tick: the scripts run with this tick's pad and view, then what
    /// they asked goes to the server; returns what goes to the PS5.
    pub fn tick(&mut self, client: &Client, view: &View, name: &str, pad_pressed: u32, pad_down: u32) -> Vec<ToPs5> {
        {
            let mut s = self.shared.borrow_mut();
            s.me = view.id.map(|id| (id, name.to_owned()));
            s.view = Some(view.clone());
            // L1 / R1 taps (M15c): let go with nothing else pressed while held; a press and release
            // between two ticks counts too
            let was = s.pad_down;
            let mut taps = 0;
            for m in [pad::L1, pad::R1] {
                let others = pad_pressed & !m != 0;
                if pad_pressed & m != 0 { s.clean |= m; }
                if others && (was | pad_down) & m != 0 { s.clean &= !m; }
                if pad_down & m == 0 && (was & m != 0 || pad_pressed & m != 0) {
                    if s.clean & m != 0 && !others { taps |= m; }
                    s.clean &= !m;
                }
            }
            s.taps = taps;
            // a page's own close key (the player list: its action again), as its HTML page does on PC
            let roster_key = action("roster").map_or(0, |a| a.1);
            let close_roster = s.nui_focus.contains("roster") && pad_action(pad_pressed, pad_down, 0, roster_key);
            if close_roster { s.nui_focus.remove("roster"); s.capture.remove("roster"); }
            if pad_pressed & pad::CIRCLE != 0 && !s.nui_focus.is_empty() {
                let gone = std::mem::take(&mut s.nui_focus);
                for g in gone { s.capture.remove(&g); }
            }
            s.pad_pressed = pad_pressed;
            s.pad_down = pad_down;
        }
        let mut errs = Vec::new();
        for (rname, r) in &self.running {
            let mut e = r.vm.fire("tick", &[]);
            e.extend(r.vm.tick());
            errs.extend(e.into_iter().map(|e| format!("[{rname}] {e}")));
        }
        // a row picked in the F3 menu goes to the resource whose page it is (FasterMP: `menu_select`)
        let picked = self.shared.borrow_mut().menu.take();
        if let Some((owner, id)) = picked {
            if let Some(r) = self.running.get(&owner) {
                errs.extend(r.vm.fire("menu_select", &[Json::from(id)]).into_iter().map(|e| format!("[{owner}] {e}")));
            }
        }
        for e in errs {
            self.say(e);
        }
        self.flush(client);
        let mut s = self.shared.borrow_mut();
        s.arbitrate();
        s.pressed.clear();
        // Text no resource took this tick is dropped, as in FasterMP.
        s.typed.clear();
        std::mem::take(&mut s.to_ps5)
    }

    fn flush(&mut self, client: &Client) {
        for _ in 0..4 {
            let out = std::mem::take(&mut self.shared.borrow_mut().out);
            if out.is_empty() {
                break;
            }
            for o in out {
                match o {
                    Out::Emit(name, args) => client.emit(&name, args),
                    Out::Command(line) => client.command(&line),
                    Out::Execute(line) => self.execute(&line),
                }
            }
        }
    }

    /// A command line: a client resource's command, else the server's.
    pub fn execute(&mut self, line: &str) {
        let line = line.trim().trim_start_matches('/');
        let mut words = line.split_whitespace();
        let Some(cmd) = words.next() else { return };
        let args: Vec<String> = words.map(str::to_owned).collect();
        let me = self.shared.borrow().me.as_ref().map_or(0, |(id, _)| *id);
        let mut err = None;
        for (rname, r) in &self.running {
            match r.vm.command(cmd, me, &args, line) {
                None => continue,
                Some(Err(e)) => err = Some(format!("[{rname}] /{cmd}: {e}")),
                Some(Ok(())) => {}
            }
            if let Some(e) = err {
                self.say(e);
            }
            return;
        }
        self.shared.borrow_mut().out.push(Out::Command(line.to_owned()));
    }
}
