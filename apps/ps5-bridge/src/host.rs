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
use std::time::{Duration, Instant};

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
    /// M15b49m: server effect capabilities (CAP_* bits) allowed for this server, the last use of each, the ones
    /// already reported as off (one notice each).
    caps: u8,
    cap_last: [Option<std::time::Instant>; CAPS.len()],
    cap_said: u8,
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
    /// Robust (b194r): NUI calls from resources with no page on the PS5, already noted once ("resource:function"),
    /// and the notes waiting for the host's log.
    noted: BTreeSet<String>,
    notes: Vec<String>,
    /// M15b50m: NUI fallback menus (nui_menu.rs) by resource, the picks waiting for their resource, and the
    /// resources using their own adapter (`ps5menu`).
    nui_menus: BTreeMap<String, crate::nui_menu::Menu>,
    nui_q: Vec<(String, crate::nui_menu::Pick)>,
    adapters: BTreeSet<String>,
}

/// M15c: the HTML pages the PS5 can't show, drawn as panels instead. Only FasterMP's own player list
/// (roster: left box) and voice range map (voice: the hud) are known; any other page says no.
const NUI_PANELS: &[&str] = &["roster", "voice"];
/// M15b49m: named server-effect capabilities, with the least time between two uses (ms). Default on: the first 5.
const CAPS: [(&str, u64); 8] = [("fx.teleport", 1000), ("fx.skin", 1000), ("fx.map", 100), ("fx.marker", 50), ("fx.notice", 250), ("fx.car", 1000), ("fx.weapon", 1000), ("ui.menu", 0)];
const CAP_TELEPORT: usize = 0;
const CAP_SKIN: usize = 1;
const CAP_NOTICE: usize = 4;
const CAP_MENU: usize = 7; // M15b50m: NUI pages as pad menus (nui_menu.rs)
const CAPS_DEFAULT: u8 = 0b1001_1111;

/// M15b49m: caps.txt (in the bridge's folder; never sent anywhere): `<server|*> cap cap -cap ...`, `#` comments.
/// Lines are read in order from the defaults; a line counts when its first word is `*` or this server's address.
/// `all` and `-all` stand for every capability.
pub fn caps_for(text: &str, server: &str) -> u8 {
    let mut c = CAPS_DEFAULT;
    for l in text.lines() {
        let l = l.split('#').next().unwrap_or("");
        let mut w = l.split_whitespace();
        match w.next() { Some(k) if k == "*" || k == server => {}, _ => continue }
        for x in w {
            let (off, n) = match x.strip_prefix('-') { Some(n) => (true, n), None => (false, x) };
            let bits = if n == "all" { 0xff } else { match CAPS.iter().position(|(c, _)| *c == n) { Some(i) => 1u8 << i, None => continue } };
            if off { c &= !bits } else { c |= bits }
        }
    }
    c
}

/// M15b49m: the gate every server effect passes first (Duo checks again): allowed here, and not too soon.
fn cap(s: &mut Shared, k: usize) -> mlua::Result<()> {
    let (name, gap) = CAPS[k];
    if s.caps & (1 << k) == 0 {
        if s.cap_said & (1 << k) == 0 {
            s.cap_said |= 1 << k;
            log!("capability off: {name}");
            s.to_ps5.push(ToPs5::Notify(format!("This server asked for {name} (off in caps.txt)"), 5000));
        }
        return Err(mlua::Error::runtime(format!("capability off: {name}")));
    }
    let now = std::time::Instant::now();
    if s.cap_last[k].is_some_and(|t| now.duration_since(t) < std::time::Duration::from_millis(gap)) {
        return Err(mlua::Error::runtime(format!("{name}: too fast (one each {gap} ms)")));
    }
    s.cap_last[k] = Some(now);
    Ok(())
}

/// Robust (b194r): NUI functions other resources may call; harmless no-ops here (SendNUIMessage, IsNuiReady
/// and IsNuiFocused have their own answers).
const NUI_STUBS: &[&str] = &[
    "RegisterNUICallback", "RegisterNuiCallbackType", "RegisterNuiCallback", "SetNuiFocus", "SetNuiFocusKeepInput",
    "SetNuiCursorLocation", "SetCursorLocation", "SendNuiMessage", "DoesNuiExist", "CloseNui",
    "SetNuiPersistent", "SetNuiVisible", "SetNuiRect", // M15b43m: xel_character, xel_core call these unguarded
];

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
    /// Script errors lately: (window start, count). Too many too fast and the resource is switched off.
    errors: (Instant, u32),
}

/// A resource that throws this many errors within ERROR_WINDOW is stopped and not started again (until
/// the server sends a different version): one bad resource must not cost the PS5 player the others.
const MAX_ERRORS: u32 = 25;
const ERROR_WINDOW: Duration = Duration::from_secs(60);

pub struct Host {
    running: BTreeMap<String, Running>,
    wanted: BTreeMap<String, String>,
    /// Resources switched off after too many errors, or that failed to start: name -> hash. Not retried
    /// at the same hash (a server's resource list arrives again at every join).
    disabled: BTreeMap<String, String>,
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

/// M15b50m: a resource's fallback menu taken down (its page lost the controller).
fn menu_off(s: &mut Shared, owner: &str) {
    s.nui_focus.remove(owner);
    s.capture.remove(owner);
    s.nui_menus.remove(owner);
    s.put(0, owner, None);
}
fn is_close(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    ["close", "exit", "hide", "escape", "cancel"].iter().any(|w| n.contains(w))
}
/// The NUI callbacks a resource registered (vm.enable_nui_callbacks' table), sorted.
fn nui_callbacks(lua: &mlua::Lua) -> Vec<String> {
    let Ok(t) = lua.named_registry_value::<Table>("sixm:nui:handlers") else { return Vec::new() };
    let mut v: Vec<String> = t.pairs::<String, Value>().filter_map(|p| p.ok().map(|p| p.0)).take(128).collect();
    v.sort();
    v
}

impl Host {
    pub fn new(cache: PathBuf) -> Host {
        Host { running: BTreeMap::new(), wanted: BTreeMap::new(), disabled: BTreeMap::new(), shared: Rc::new(std::cell::RefCell::new(Shared { caps: CAPS_DEFAULT, ..Default::default() })), cache, lines: VecDeque::new() }
    }

    /// M15b49m: the capabilities for this server, from caps.txt (no file: the defaults). Logs the names only.
    pub fn set_server(&mut self, caps_file: &std::path::Path, server: &str) {
        let text = std::fs::read_to_string(caps_file).unwrap_or_default();
        let mut s = self.shared.borrow_mut();
        s.caps = caps_for(&text, server);
        s.cap_said = 0;
        let on: Vec<&str> = CAPS.iter().enumerate().filter(|(i, _)| s.caps & (1 << i) != 0).map(|(_, c)| c.0).collect();
        log!("capabilities: {}", if on.is_empty() { "none".to_string() } else { on.join(" ") });
    }

    /// M15b50m: a page the PS5 can't draw, as a pad menu. A resource that draws its own panels when there is
    /// no page (its scripts call `ui.show`) keeps them: IsNuiReady stays false for it.
    fn nui_fallback(&self, vm: &Vm, b: &Bundle) -> Result<(), String> {
        let name = b.name.clone();
        let native = b.scripts.iter().any(|p| b.files.get(p).is_some_and(|t| t.contains("ui.show(")));
        if !b.scripts.iter().any(|p| b.files.get(p).is_some_and(|t| t.contains("NUI") || t.contains("Nui"))) { return Ok(()); }
        vm.enable_nui_callbacks()?;
        let (shared, owner) = (self.shared.clone(), name.clone());
        vm.function("", "IsNuiReady", move |_, ()| Ok(!native && !shared.borrow().adapters.contains(&owner)))?;
        let (shared, owner) = (self.shared.clone(), name.clone());
        vm.function("", "IsNuiFocused", move |_, ()| Ok(shared.borrow().nui_focus.contains(&owner)))?;
        vm.function("", "SetNuiFocusKeepInput", |_, _: Variadic<Value>| Ok(()))?;
        let (shared, owner) = (self.shared.clone(), name.clone());
        vm.function("", "SetNuiFocus", move |_, (focus, _cursor): (bool, Option<bool>)| {
            let mut s = shared.borrow_mut();
            if s.adapters.contains(&owner) { return Ok(false); }
            if focus {
                s.nui_focus.insert(owner.clone());
                s.capture.insert(owner.clone());
                if let Some(m) = s.nui_menus.get(&owner) { let p = crate::nui_menu::draw(m); s.put(0, &owner, Some(p)); }
            } else { menu_off(&mut s, &owner); }
            Ok(true)
        })?;
        let (shared, owner) = (self.shared.clone(), name.clone());
        vm.function("", "SendNUIMessage", move |lua, msg: Value| {
            use crate::nui_menu as nm;
            let Ok(m) = sixm_script::nui::message(msg) else { return Ok((false, Some("bad message".to_string()))) };
            if shared.borrow().adapters.contains(&owner) { return Ok((false, Some("no page on the PS5 (adapter)".to_string()))); }
            let kind = m["action"].as_str().or(m["type"].as_str()).unwrap_or("").to_owned();
            let mut s = shared.borrow_mut();
            let menu = match kind.as_str() {
                nm::SHOW => Some(nm::from_mod(&m, s.nui_menus.get(&owner))),
                nm::HIDE => { s.nui_menus.remove(&owner); s.put(0, &owner, None); return Ok((true, None)); }
                _ => {
                    // the page's one callback that isn't a close (names as registered)
                    let cbs = nui_callbacks(lua);
                    let picks: Vec<&String> = cbs.iter().filter(|c| !is_close(c)).collect();
                    nm::from_generic(&owner, &m, (picks.len() == 1).then(|| picks[0].clone()))
                }
            };
            if let Some(menu) = menu {
                if s.nui_focus.contains(&owner) { let p = nm::draw(&menu); s.put(0, &owner, Some(p)); }
                s.nui_menus.insert(owner.clone(), menu);
            }
            Ok((true, None))
        })?;
        Ok(())
    }

    /// M15b50m: the adapter API: `ps5menu.show(title, rows, onpick)` (rows `{id, label, detail?, disabled?, kind?="section"}`,
    /// `onpick(id)`), `ps5menu.hide()`, `ps5menu.open()` (is one showing). Using it turns this resource's automatic fallback off.
    fn ps5menu_api(&self, vm: &Vm, name: &str) -> Result<(), String> {
        let (shared, owner) = (self.shared.clone(), name.to_owned());
        vm.function("ps5menu", "show", move |lua, (title, rows, pick): (String, Table, mlua::Function)| {
            let rows = to_json(lua, Variadic::from_iter([Value::Table(rows)]))?.pop().unwrap_or_default();
            lua.set_named_registry_value("ps5menu:pick", pick)?;
            let mut s = shared.borrow_mut();
            s.adapters.insert(owner.clone());
            let m = crate::nui_menu::from_adapter(&title, &rows);
            s.nui_focus.insert(owner.clone());
            s.capture.insert(owner.clone());
            let p = crate::nui_menu::draw(&m);
            s.put(0, &owner, Some(p));
            s.nui_menus.insert(owner.clone(), m);
            Ok(true)
        })?;
        let (shared, owner) = (self.shared.clone(), name.to_owned());
        vm.function("ps5menu", "hide", move |_, ()| { menu_off(&mut shared.borrow_mut(), &owner); Ok(()) })?;
        let (shared, owner) = (self.shared.clone(), name.to_owned());
        vm.function("ps5menu", "open", move |_, ()| Ok(shared.borrow().nui_menus.contains_key(&owner) && shared.borrow().adapters.contains(&owner)))?;
        Ok(())
    }

    fn say(&mut self, text: String) {
        log!("resources: {text}");
        self.lines.push_back(text);
        while self.lines.len() > 200 {
            self.lines.pop_front();
        }
    }

    /// Script errors, as (resource, message): logged, counted per resource; a resource that keeps failing
    /// is switched off (the bridge and the other resources go on).
    fn report(&mut self, errs: Vec<(String, String)>) {
        let notes = std::mem::take(&mut self.shared.borrow_mut().notes);
        for n in notes {
            self.say(n);
        }
        let now = Instant::now();
        let mut off = Vec::new();
        for (name, e) in errs {
            self.say(format!("[{name}] {e}"));
            let Some(r) = self.running.get_mut(&name) else { continue };
            if now.duration_since(r.errors.0) > ERROR_WINDOW { r.errors = (now, 0); }
            r.errors.1 += 1;
            // a script that ran out of time or memory is not given another go
            let fatal = e.contains("took longer than") || e.contains("out of memory");
            if (fatal || r.errors.1 >= MAX_ERRORS) && !off.contains(&name) { off.push(name); }
        }
        for name in off {
            if let Some(r) = self.running.get(&name) { self.disabled.insert(name.clone(), r.hash.clone()); }
            self.say(format!("resource {name} switched off after script errors (it stays off until the server changes it)"));
            self.stop(&name);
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
            Event::Disconnected(_) | Event::Refused(_) => { self.stop_all(); self.disabled.clear(); }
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
                        errs.extend(r.vm.fire_net(name, None, args).into_iter().map(|e| (rname.clone(), e)));
                    }
                }
                self.report(errs);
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
            errs.extend(r.vm.fire(event, args).into_iter().map(|e| (name.clone(), e)));
        }
        self.report(errs);
    }

    fn want(&mut self, client: &Client, r: ResourceRef) {
        if self.running.get(&r.name).is_some_and(|x| x.hash == r.hash) {
            return;
        }
        if self.disabled.get(&r.name) == Some(&r.hash) {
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
            s.nui_menus.remove(name); // M15b50m
            s.adapters.remove(name);
            s.nui_q.retain(|(o, _)| o != name);
            for k in 0..2u8 { s.put(k, name, None); }
            s.arbitrate();
        }
        self.say(format!("resource {name} stopped"));
    }

    fn start(&mut self, b: Bundle) {
        let name = b.name.clone();
        self.stop(&name);
        if self.disabled.get(&name) == Some(&b.hash) { return; }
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
            // M15b50m: a shipped PS5 adapter (in `files`, not a client script), run last
            if self.shared.borrow().caps & (1 << CAP_MENU) != 0 && !b.scripts.iter().any(|p| p == "ps5_menu.luau") {
                if let Some(src) = b.files.get("ps5_menu.luau") { vm.load("ps5_menu.luau", src).map_err(|e| format!("ps5_menu.luau: {e}"))?; }
            }
            Ok(vm)
        })();
        match made {
            Ok(vm) => {
                let errs = vm.fire("resource_started", &[Json::from(name.clone())]);
                self.running.insert(name.clone(), Running { vm, hash: b.hash.clone(), errors: (Instant::now(), 0) });
                self.report(errs.into_iter().map(|e| (name.clone(), e)).collect());
                if self.running.contains_key(&name) {
                    self.say(format!("resource {name} running ({})", &b.hash[..8.min(b.hash.len())]));
                }
            }
            Err(e) => {
                // its scripts failed to load: off, and not tried again at this version
                self.disabled.insert(name.clone(), b.hash.clone());
                self.say(format!("resource {name} not run: {e}"));
                self.report(Vec::new());
            }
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
            // Robust (b194r): FiveM-style resources (KiwiRP...) call these at load; with no page they are
            // no-ops, noted once per resource and function, so the script goes on instead of failing.
            for f in NUI_STUBS {
                let (shared, owner) = (self.shared.clone(), name.clone());
                vm.function("", f, move |_, _: Variadic<Value>| {
                    let mut s = shared.borrow_mut();
                    if s.noted.insert(format!("{owner}:{f}")) {
                        s.notes.push(format!("[{owner}] {f}: no page on the PS5, ignored"));
                    }
                    Ok(())
                })?;
            }
            if self.shared.borrow().caps & (1 << CAP_MENU) != 0 { self.nui_fallback(vm, b)?; }
        }
        if self.shared.borrow().caps & (1 << CAP_MENU) != 0 { self.ps5menu_api(vm, &name)?; }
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
        // M15b49m: the game's own notices are not on the PS5 yet: shown with Duo's ticker, title and line in one.
        vm.function("ui", "game_notice", move |_, (kind, title, line, secs): (String, String, Option<String>, Option<f64>)| {
            if !matches!(kind.as_str(), "big" | "toast" | "tip" | "card" | "banner") {
                return Err(mlua::Error::runtime(format!("ui.game_notice: unknown kind {kind}")));
            }
            let mut s = shared.borrow_mut();
            cap(&mut s, CAP_NOTICE)?;
            let cut = |t: &str| -> String { t.chars().filter(|c| !c.is_control()).take(200).collect() };
            let mut text = cut(&title);
            if let Some(l) = line.as_deref().filter(|l| !l.is_empty()) { text.push_str(": "); text.push_str(&cut(l)); }
            let ms = (secs.filter(|v| v.is_finite()).unwrap_or(4.0).clamp(0.5, 30.0) * 1000.0) as u32;
            s.to_ps5.push(ToPs5::Notify(ps5_words(&text).chars().take(300).collect(), ms.min(15_000)));
            Ok(true)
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
            cap(&mut s, CAP_SKIN)?;
            s.skin = Some(model);
            s.to_ps5.push(ToPs5::Skin(Some(model)));
            Ok(())
        })?;
        let shared = self.shared.clone();
        vm.function("skin", "reset", move |_, ()| {
            let mut s = shared.borrow_mut();
            cap(&mut s, CAP_SKIN)?;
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
            let mut s = shared.borrow_mut();
            cap(&mut s, CAP_TELEPORT)?;
            s.to_ps5.push(ToPs5::Teleport([x, y, z]));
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
            // M15b50m: the fallback menu shown on the left panel takes the pad (its O goes to it, not the close-all below)
            let mut pad_pressed = pad_pressed;
            let shown = s.surfaces[0].clone().filter(|o| s.nui_menus.contains_key(o) && s.nui_focus.contains(o));
            if let Some(o) = shown {
                if let Some(m) = s.nui_menus.get_mut(&o) {
                    let pick = crate::nui_menu::press(m, pad_pressed);
                    let p = crate::nui_menu::draw(m);
                    s.put(0, &o, Some(p));
                    if let Some(k) = pick { s.nui_q.push((o.clone(), k)); }
                }
                pad_pressed &= !pad::CIRCLE;
            }
            if pad_pressed & pad::CIRCLE != 0 && !s.nui_focus.is_empty() {
                let gone = std::mem::take(&mut s.nui_focus);
                for g in gone { s.capture.remove(&g); }
            }
            s.pad_pressed = pad_pressed;
            s.pad_down = pad_down;
        }
        self.run_scripts();
        self.flush(client);
        let mut s = self.shared.borrow_mut();
        s.arbitrate();
        s.pressed.clear();
        // Text no resource took this tick is dropped, as in FasterMP.
        s.typed.clear();
        std::mem::take(&mut s.to_ps5)
    }

    /// One tick of every resource's scripts; their errors are reported per resource.
    fn run_scripts(&mut self) {
        let mut errs = Vec::new();
        for (rname, r) in &self.running {
            let mut e = r.vm.fire("tick", &[]);
            e.extend(r.vm.tick());
            errs.extend(e.into_iter().map(|e| (rname.clone(), e)));
        }
        // M15b50m: fallback menu picks, to the resource's page callback or adapter (no borrow held: they call back in)
        let picks = std::mem::take(&mut self.shared.borrow_mut().nui_q);
        for (owner, pick) in picks {
            let Some(r) = self.running.get(&owner) else { continue };
            use crate::nui_menu::Pick;
            let res = match pick {
                Pick::Callback(cb, data) => {
                    let sh = self.shared.clone();
                    r.vm.dispatch_nui(&cb, &data, move |reply| {
                        // the page shows a refusal as a note; here it goes to the ticker
                        if let Ok(j) = reply { if j["ok"] == Json::Bool(false) {
                            let e = j["error"].as_str().unwrap_or("refused").chars().take(160).collect::<String>();
                            sh.borrow_mut().to_ps5.push(ToPs5::Notify(ps5_words(&e), 3000));
                        } }
                    })
                }
                Pick::Adapter(id) => r.vm.guarded(|| {
                    let f: mlua::Function = r.vm.lua().named_registry_value("ps5menu:pick")?;
                    f.call::<()>(to_lua(r.vm.lua(), &id)?)
                }),
                Pick::Close => {
                    let close = nui_callbacks(r.vm.lua()).into_iter().find(|c| is_close(c));
                    let res = match close { Some(c) => r.vm.dispatch_nui(&c, &Json::Object(Default::default()), |_| {}), None => Ok(()) };
                    menu_off(&mut self.shared.borrow_mut(), &owner);
                    res
                }
            };
            if let Err(e) = res { errs.push((owner.clone(), format!("menu pick: {e}"))); }
        }
        // a row picked in the F3 menu goes to the resource whose page it is (FasterMP: `menu_select`)
        let picked = self.shared.borrow_mut().menu.take();
        if let Some((owner, id)) = picked {
            if let Some(r) = self.running.get(&owner) {
                errs.extend(r.vm.fire("menu_select", &[Json::from(id)]).into_iter().map(|e| (owner.clone(), e)));
            }
        }
        self.report(errs);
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
                Some(Err(e)) => err = Some((rname.clone(), format!("/{cmd}: {e}"))),
                Some(Ok(())) => {}
            }
            if let Some(e) = err {
                self.report(vec![e]);
            }
            return;
        }
        self.shared.borrow_mut().out.push(Out::Command(line.to_owned()));
    }
}

/// Tests only (feature sim-ps5-unwind): the PS5 payload's unwinder finds no frames (its `dl_iterate_phdr` stub
/// reports no loaded objects), so a C++ throw has no handler and the process aborts ("phase 1 unwinding").
/// This makes the same true on Linux: a Luau build that reports errors by C++ throw dies in the tests below;
/// one built with `-DLUA_USE_LONGJMP=1` (what `ps5/build-bridge-ps5.sh` does) does not.
#[cfg(all(test, feature = "sim-ps5-unwind"))]
#[unsafe(no_mangle)]
pub extern "C" fn _Unwind_Find_FDE(_pc: *const std::ffi::c_void, _bases: *mut std::ffi::c_void) -> *const std::ffi::c_void {
    std::ptr::null()
}

#[cfg(test)]
mod robust_tests {
    use super::*;

    fn bundle(name: &str, script: &str) -> Bundle {
        let mut files = BTreeMap::new();
        files.insert("client.luau".to_string(), script.to_string());
        Bundle::new(name, vec!["client.luau".to_string()], files)
    }

    fn lines(h: &Host) -> String {
        h.lines.iter().cloned().collect::<Vec<_>>().join("\n")
    }

    /// KiwiRP's kiwi_rideau/client.luau:109: RegisterNUICallback at load, in a resource with no page.
    #[test]
    fn no_page_nui_calls_are_noted_once_and_ignored() {
        let mut h = Host::new(std::env::temp_dir().join("sixm-robust-cache"));
        h.shared.borrow_mut().caps &= !(1 << CAP_MENU); // M15b50m: as before the fallback menus (ui.menu off)
        h.start(bundle("kiwi_rideau", "RegisterNUICallback('a', function() end)\nRegisterNUICallback('b', function() end)\nSetNuiFocus(true, true)\nSendNUIMessage({type='x'})\non('tick', function() SetNuiFocus(false, false) end)"));
        assert_eq!(h.running(), vec!["kiwi_rideau".to_string()], "{}", lines(&h));
        h.run_scripts();
        h.run_scripts();
        let l = lines(&h);
        assert_eq!(l.matches("RegisterNUICallback: no page").count(), 1, "{l}");
        assert_eq!(l.matches("SetNuiFocus: no page").count(), 1, "{l}");
    }

    /// The same calls, but the function is one nobody defined: the load fails, the resource is off, the rest run.
    #[test]
    fn a_script_that_fails_at_load_is_not_run_and_the_others_are() {
        let mut h = Host::new(std::env::temp_dir().join("sixm-robust-cache"));
        h.start(bundle("good", "n = 0\non('tick', function() n = n + 1; if n == 2 then execute('') end end)"));
        h.start(bundle("nil_call", "NoSuchFunction('x')"));
        h.start(bundle("syntax", "local = = ("));
        h.start(bundle("thrower", "error('boom at load')"));
        h.start(bundle("table_error", "error({code = 7})"));
        assert_eq!(h.running(), vec!["good".to_string()], "{}", lines(&h));
        h.run_scripts();
        let l = lines(&h);
        for n in ["nil_call", "syntax", "thrower", "table_error"] {
            assert!(l.contains(&format!("resource {n} not run")), "{n}: {l}");
        }
        // a failed one is not tried again at the same version
        let b = bundle("nil_call", "NoSuchFunction('x')");
        h.start(b.clone());
        assert!(!h.running().contains(&"nil_call".to_string()));
    }

    /// An error in every tick: reported, counted, and the resource switched off after MAX_ERRORS; the good one keeps going.
    #[test]
    fn a_resource_that_keeps_throwing_is_switched_off() {
        let mut h = Host::new(std::env::temp_dir().join("sixm-robust-cache"));
        h.start(bundle("good", "ticks = 0\non('tick', function() ticks = ticks + 1 end)"));
        h.start(bundle("bad", "RegisterNUICallback('x', function() end)\non('tick', function() error('tick failed') end)"));
        assert_eq!(h.running().len(), 2, "{}", lines(&h));
        for _ in 0..(MAX_ERRORS + 5) {
            h.run_scripts();
        }
        assert_eq!(h.running(), vec!["good".to_string()], "{}", lines(&h));
        let l = lines(&h);
        assert!(l.contains("resource bad switched off"), "{l}");
        assert_eq!(l.matches("tick failed").count() as u32, MAX_ERRORS, "{l}");
        // and the good one's scripts still run
        let good = h.running.get("good").unwrap();
        assert_eq!(good.vm.eval("ticks").unwrap(), serde_json::json!(MAX_ERRORS + 5));
    }

    /// An error inside a network event handler, and inside a stopping handler.
    #[test]
    fn event_and_stop_handler_errors_are_contained() {
        let mut h = Host::new(std::env::temp_dir().join("sixm-robust-cache"));
        h.start(bundle("evil", "on('player_joined', function() error('joined') end)\non('resource_stopping', function() error('stopping') end)"));
        for _ in 0..3 { h.fire_all("player_joined", &[serde_json::json!({"id": 1, "name": "x"})]); }
        h.stop_all();
        let l = lines(&h);
        assert_eq!(l.matches("client.luau:1: joined").count(), 3, "{l}");
        assert!(l.contains("stopping"), "{l}");
        assert!(h.running().is_empty());
    }

    /// A script that never ends is stopped by the VM's time limit and the resource switched off.
    #[test]
    fn a_script_stuck_in_a_loop_is_switched_off() {
        let mut h = Host::new(std::env::temp_dir().join("sixm-robust-cache"));
        h.start(bundle("good", "on('tick', function() end)"));
        h.start(bundle("loop", "on('tick', function() while true do end end)"));
        assert_eq!(h.running().len(), 2, "{}", lines(&h));
        h.run_scripts();
        assert_eq!(h.running(), vec!["good".to_string()], "{}", lines(&h));
    }

    #[test]
    fn caps_file() {
        assert_eq!(caps_for("", "a:1"), CAPS_DEFAULT);
        assert_eq!(caps_for("* -fx.skin\nb:2 fx.car", "a:1"), CAPS_DEFAULT & !2);
        assert_eq!(caps_for("* -all  # nothing\na:1 fx.notice fx.car", "a:1"), (1 << CAP_NOTICE) | (1 << 5));
    }

    // ---- M15b50m: NUI fallback menus ----
    fn eval(h: &Host, name: &str, e: &str) -> Json { h.running.get(name).unwrap().vm.eval(e).unwrap() }
    fn press(h: &mut Host, name: &str, bits: u32) {
        let mut s = h.shared.borrow_mut();
        let pick = crate::nui_menu::press(s.nui_menus.get_mut(name).expect("menu shown"), bits);
        if let Some(p) = pick { s.nui_q.push((name.to_string(), p)); }
        drop(s);
        h.run_scripts();
    }

    /// SixM's own menu library (peds/menu.luau, verbatim) behind its HTML page: drawn and worked with the pad.
    #[test]
    fn sixm_mod_menu_on_the_pad() {
        let mut h = Host::new(std::env::temp_dir().join("sixm-robust-cache"));
        let mut files = BTreeMap::new();
        files.insert("menu.luau".to_string(), include_str!("../tests-data/sixm_mod_menu.luau").to_string());
        files.insert("client.luau".to_string(), r#"
            hits, tog = 0, false
            local m = SixMModMenu.new({ title = "Test", pages = {
                main = { title = "Main", items = {
                    { id = "hi", label = "Say hi", kind = "button", onSelect = function() hits += 1 end },
                    { id = "t", label = "Toggle", kind = "toggle", value = false, onSelect = function(v) tog = v end },
                    { id = "sub", label = "More", kind = "submenu", page = "more" } } },
                more = { title = "More", items = { { id = "no", label = "Nope", kind = "button", onSelect = function() return false, "not today" end } } } } })
            opened = m.open()
        "#.to_string());
        files.insert("ui/index.html".to_string(), "<html></html>".to_string());
        h.start(Bundle::new("zz_menu", vec!["menu.luau".to_string(), "client.luau".to_string()], files));
        assert_eq!(h.running(), vec!["zz_menu".to_string()], "{}", lines(&h));
        assert_eq!(eval(&h, "zz_menu", "opened"), Json::Bool(true));
        assert!(h.shared.borrow().capture.contains("zz_menu"));
        assert_eq!(h.shared.borrow().nui_menus["zz_menu"].items.len(), 3);
        press(&mut h, "zz_menu", pad::CROSS);
        assert_eq!(eval(&h, "zz_menu", "hits"), Json::from(1));
        press(&mut h, "zz_menu", pad::DOWN);
        press(&mut h, "zz_menu", pad::CROSS);
        assert_eq!(eval(&h, "zz_menu", "tog"), Json::Bool(true));
        assert_eq!(h.shared.borrow().nui_menus["zz_menu"].items[1].value, Json::Bool(true), "redrawn from the page's new message");
        press(&mut h, "zz_menu", pad::DOWN);
        press(&mut h, "zz_menu", pad::CROSS); // submenu
        assert_eq!(h.shared.borrow().nui_menus["zz_menu"].page, "More");
        press(&mut h, "zz_menu", pad::CROSS); // declined: a ticker note
        assert!(h.shared.borrow().to_ps5.iter().any(|t| matches!(t, ToPs5::Notify(n, _) if n.contains("not today"))));
        press(&mut h, "zz_menu", pad::CIRCLE); // back to Main
        assert_eq!(h.shared.borrow().nui_menus["zz_menu"].page, "Main");
        press(&mut h, "zz_menu", pad::CIRCLE); // closes
        let s = h.shared.borrow();
        assert!(s.nui_menus.is_empty() && s.nui_focus.is_empty() && !s.capture.contains("zz_menu"), "{}", lines(&h));
    }

    /// A resource with its own panels (ui.show) keeps them; one with a plain page gets a list from its messages.
    #[test]
    fn native_panels_kept_and_generic_pages_listed() {
        let mut h = Host::new(std::env::temp_dir().join("sixm-robust-cache"));
        h.start(bundle("own", "ready = IsNuiReady()\nif not ready then ui.show('left', 20, {}) end"));
        assert_eq!(eval(&h, "own", "ready"), Json::Bool(false));
        h.start(bundle("shop", r#"
            bought = nil
            RegisterNUICallback('buy', function(d, cb) bought = d.name; cb({ok = true}) end)
            RegisterNUICallback('close', function(d, cb) closed = true; cb({}) end)
            ready = IsNuiReady()
            SetNuiFocus(true, true)
            SendNUIMessage({type = 'open', items = {{name = 'Bread'}, {name = 'Milk'}}})
        "#));
        assert_eq!(eval(&h, "shop", "ready"), Json::Bool(true));
        press(&mut h, "shop", pad::DOWN);
        press(&mut h, "shop", pad::CROSS);
        assert_eq!(eval(&h, "shop", "bought"), Json::from("Milk"));
        press(&mut h, "shop", pad::CIRCLE);
        assert_eq!(eval(&h, "shop", "closed"), Json::Bool(true));
        assert!(h.shared.borrow().nui_menus.is_empty());
    }

    /// A shipped ps5_menu.luau adapter; and ui.menu off in caps.txt: no fallback at all.
    #[test]
    fn adapter_and_cap_off() {
        let mut h = Host::new(std::env::temp_dir().join("sixm-robust-cache"));
        let mut files = BTreeMap::new();
        files.insert("client.luau".to_string(), "SendNUIMessage({type='x'})".to_string());
        files.insert("ps5_menu.luau".to_string(), "ps5menu.show('Garage', {{id = 1, label = 'Car A'}, {id = 2, label = 'Car B'}}, function(id) got = id end)".to_string());
        h.start(Bundle::new("garage", vec!["client.luau".to_string()], files));
        press(&mut h, "garage", pad::DOWN);
        press(&mut h, "garage", pad::CROSS);
        assert_eq!(eval(&h, "garage", "got"), Json::from(2));
        let mut h = Host::new(std::env::temp_dir().join("sixm-robust-cache"));
        h.shared.borrow_mut().caps = caps_for("* -ui.menu", "x");
        h.start(bundle("shop", "RegisterNUICallback('buy', function() end)\nready = IsNuiReady()\nSetNuiFocus(true, true)\nSendNUIMessage({items = {{name = 'A'}}})\nhas = ps5menu ~= nil"));
        assert_eq!(eval(&h, "shop", "ready"), Json::Bool(false));
        assert_eq!(eval(&h, "shop", "has"), Json::Bool(false));
        assert!(h.shared.borrow().nui_menus.is_empty());
    }
}
