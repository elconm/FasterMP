//! The game's own list menu (the column of rows with the A button by the one
//! chosen, as the game uses to pick between things), filled with a mod's own
//! words.
//!
//! A row is the text of a game label. While the menu is open each row lends
//! one of a few labels the game rarely shows (`INTERACT_*`): the label's entry
//! in the game's loaded text table is pointed at our words, and pointed back
//! at the game's own when the menu closes. The lookup runs under the lock the
//! game takes for it.
//!
//! The method, the natives' arguments and the borrowed labels come from VISE
//! (github.com/letilav0/VISE, Copyright (c) 2026 letilav0, MIT:
//! `mods/sixm/VISE-LICENSE`) and the vise-skate mod (github.com/xdyujx/vise-skate,
//! Copyright (c) 2026 xdyujx, MIT: `mods/sixm/VISE-SKATE-LICENSE`), which use
//! it for 1.0.2.1. No code of either is copied: only what the natives take.
//! Every function is compared with its bytes before the first call; a build
//! whose bytes differ shows no menu.

use std::collections::HashMap;
use std::ffi::CString;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

use larp_mod_api::{Args, Mod, Vector3};

use crate::game_notice::{holds, Code};

/// `bool DOES_TEXT_LABEL_EXIST(label)`'s body: its first `lea` names the
/// text lock.
const LABEL_EXISTS: Code = Code { rva: 0x1CD_5270, bytes: "56 57 53 48 83 EC 30 48 8D 3D ?? ?? ?? ?? 89 CE 48 89 F9 E8" };
/// `entry* find(selector*, label, by_hash, 0)`: a label's entry, `{vtable, words}`.
const FIND_ENTRY: Code = Code { rva: 0x375_80D0, bytes: "41 57 41 56 41 55 41 54 56 57 55 53 48 83 EC 78 C5 F9 7F 74 24 60" };
/// A plain text entry's words getter (its vtable's second slot).
const GET_WORDS: Code = Code {
    rva: 0x375_6770,
    bytes: "48 8B 41 08 C5 F8 57 C0 49 89 40 18 C4 C1 78 11 00 66 41 C7 40 10 00 00 48 83 79 08 00 0F 95 C0 C3",
};
const LOCK: Code = Code { rva: 0x4B40, bytes: "41 57 41 56 56 57 55 53 48 83 EC 28 8B 69 1C 48" };
const UNLOCK: Code = Code { rva: 0x4D9_DAB0, bytes: "48 8B 01 FF 49 10 75 ?? 49 B8 00 00 00 00 FF FF" };
/// Any loaded text table.
const ANY_TABLE: u64 = 0xFFFF_FFFF_0000_0000;

const CLEAR_ITEMS: u64 = 0x868B_9264_EC2C_9BAA;
const CREATE_TEXT: u64 = 0x2383_CE86_E9D5_2467;
const INSERT_ITEM: u64 = 0x3D12_B03B_73A1_1760;
const SET_HIGHLIGHT: u64 = 0x2C6E_0E18_3E98_C78F;
const OPEN_AT: u64 = 0x99E3_B31A_96BB_CDB7;
const CLOSE: u64 = 0x147B_AA06_E059_2E15;

/// Labels lent to rows: ones the game rarely shows.
const POOL: [&str; 12] = [
    "INTERACT_DEFUSE", "INTERACT_THREATEN", "INTERACT_INTIMIDATE", "INTERACT_LOOT", "INTERACT_ROB", "INTERACT_INSPECT",
    "INTERACT_SEARCH", "INTERACT_SELL", "INTERACT_GIVE", "INTERACT_HELP", "INTERACT_BUY", "INTERACT_DRINK",
];
/// The most rows a menu has.
pub(crate) const MOST_ROWS: usize = POOL.len();
/// Bytes of words a row takes.
const MOST_WORDS: usize = 120;

#[derive(Default)]
struct State {
    open: bool,
    generation: u64,
    /// Labels lent now.
    lent: Vec<u32>,
    /// The game's own words of every label ever lent.
    originals: HashMap<u32, usize>,
    /// Every distinct set of words given, never freed: the game may still
    /// hold one a moment after its label is given back.
    kept: HashMap<String, usize>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

/// Whether this build's text table functions are where they are expected.
pub(crate) fn supported() -> bool {
    static OK: OnceLock<bool> = OnceLock::new();
    *OK.get_or_init(|| crate::pool::title().is_some() && [&LABEL_EXISTS, &FIND_ENTRY, &GET_WORDS, &LOCK, &UNLOCK].into_iter().all(holds))
}

/// The text lock, read from `DOES_TEXT_LABEL_EXIST`'s `lea rdi, [lock]`.
fn text_lock(base: usize) -> usize {
    let at = base + LABEL_EXISTS.rva + 7;
    // SAFETY: inside the checked function's bytes.
    let disp = unsafe { (at as *const u8).add(3).cast::<i32>().read_unaligned() };
    (at as isize + 7 + disp as isize) as usize
}

/// Runs `f(entry)` on a label's plain text entry, under the text lock.
fn with_entry<T>(label: u32, f: impl FnOnce(&AtomicUsize) -> T) -> Option<T> {
    let base = crate::pool::title()?;
    // SAFETY: every function was checked against its bytes for this build;
    // the entry is the game's, read and written under its own lock.
    unsafe {
        let lock: extern "system" fn(usize) = std::mem::transmute(base + LOCK.rva);
        let unlock: extern "system" fn(usize) = std::mem::transmute(base + UNLOCK.rva);
        let find: extern "system" fn(*mut u64, u32, bool, usize) -> usize = std::mem::transmute(base + FIND_ENTRY.rva);
        let tl = text_lock(base);
        lock(tl);
        let mut selector = ANY_TABLE;
        let entry = find(&mut selector, label, true, 0);
        let out = if entry != 0 && entry % 8 == 0 {
            let vtable = *(entry as *const usize);
            let plain = vtable != 0 && *((vtable + 8) as *const usize) == base + GET_WORDS.rva;
            plain.then(|| f(&*((entry + 8) as *const AtomicUsize)))
        } else {
            None
        };
        unlock(tl);
        out
    }
}

/// Words the game can show: no NULs or control characters, at most
/// [`MOST_WORDS`] bytes.
fn clean(text: &str) -> String {
    let mut s: String = text.chars().filter(|c| !c.is_control()).collect();
    if s.len() > MOST_WORDS {
        let mut end = MOST_WORDS;
        while !s.is_char_boundary(end) {
            end -= 1;
        }
        s.truncate(end);
    }
    s
}

fn give_back(state: &mut State) {
    let ours: Vec<usize> = state.kept.values().copied().collect();
    for label in std::mem::take(&mut state.lent) {
        let Some(&original) = state.originals.get(&label) else { continue };
        with_entry(label, |words| {
            let now = words.load(Ordering::SeqCst);
            if ours.contains(&now) {
                words.store(original, Ordering::SeqCst);
            }
        });
    }
}

/// Opens the menu with these rows (`highlight` from 0), at a point of the
/// world, or mid-screen. Replaces one open. Call on the game's thread.
pub(crate) fn open(m: &Mod, rows: &[String], highlight: usize, at: Option<Vector3>) -> Result<(), String> {
    if !supported() {
        return Err("this build's text table is not where it is expected".into());
    }
    if rows.is_empty() || rows.len() > MOST_ROWS {
        return Err(format!("1 to {MOST_ROWS} rows"));
    }
    let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let state = guard.get_or_insert_with(State::default);
    if state.open {
        m.call(CLOSE, &Args::new());
        state.open = false;
    }
    give_back(state);
    let mut labels = Vec::new();
    for (row, name) in rows.iter().zip(POOL) {
        let words = clean(row);
        let ptr = match state.kept.get(&words) {
            Some(&p) => p,
            None => {
                let c = CString::new(words.clone()).unwrap_or_default();
                let p = Box::leak(c.into_boxed_c_str()).as_ptr() as usize;
                state.kept.insert(words, p);
                p
            }
        };
        let label = crate::script_markers::joaat(name);
        let Some(original) = with_entry(label, |w| w.swap(ptr, Ordering::SeqCst)) else {
            give_back(state);
            return Err(format!("the label {name} is not loaded"));
        };
        if !state.kept.values().any(|&p| p == original) {
            state.originals.insert(label, original);
        }
        state.lent.push(label);
        labels.push(label);
    }
    m.call(CLEAR_ITEMS, &Args::new());
    for (i, &label) in labels.iter().enumerate() {
        let text = m.call(CREATE_TEXT, &Args::new().int(0).u64(u64::from(label)).u64(0)).map_or(0, |r| r.0[0]);
        if text == 0 {
            m.call(CLEAR_ITEMS, &Args::new());
            give_back(state);
            return Err(format!("row {}: the game made no text", i + 1));
        }
        m.call(INSERT_ITEM, &Args::new().u64(text).bool(true).bool(true).bool(true).int(-1));
    }
    m.call(SET_HIGHLIGHT, &Args::new().int(highlight.min(rows.len() - 1) as i32));
    let at = at.unwrap_or(Vector3::new(0.0, 0.0, 0.0));
    if m.call(OPEN_AT, &Args::new().vector(at).u64(0).int(0)).is_none() {
        m.call(CLEAR_ITEMS, &Args::new());
        give_back(state);
        return Err("the menu did not open".into());
    }
    state.generation = state.generation.wrapping_add(1);
    state.open = true;
    Ok(())
}

const MENU_UP: u32 = 0x911C_B09E;
const MENU_DOWN: u32 = 0x4403_F97F;
const MENU_ACCEPT: u32 = 0x43DB_F61F;
pub(crate) const MENU_CANCEL: u32 = 0x3085_88E6;

/// The game's menu button pressed this frame while the menu is open: "up",
/// "down", "accept" or "back".
pub(crate) fn pressed(m: &Mod) -> Option<&'static str> {
    if !is_open() {
        return None;
    }
    let just = |a: u32| m.call(larp_mod_api::natives::IS_CONTROL_JUST_PRESSED, &Args::new().int(0).u64(u64::from(a))).is_some_and(|r| r.bool());
    [(MENU_UP, "up"), (MENU_DOWN, "down"), (MENU_ACCEPT, "accept"), (MENU_CANCEL, "back")]
        .into_iter()
        .find(|&(a, _)| just(a))
        .map(|(_, name)| name)
}

/// Moves the highlight to a row (from 0).
pub(crate) fn highlight(m: &Mod, row: usize) {
    if is_open() {
        m.call(SET_HIGHLIGHT, &Args::new().int(row as i32));
    }
}

/// A replacement list belongs to its opener, even if ours was open last tick.
pub(crate) fn generation() -> Option<u64> {
    STATE.lock().unwrap_or_else(|e| e.into_inner()).as_ref().filter(|s| s.open).map(|s| s.generation)
}

pub(crate) fn is_open() -> bool {
    STATE.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|s| s.open)
}

/// Closes the menu and gives its labels back.
pub(crate) fn close(m: &Mod) {
    let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(state) = guard.as_mut() else { return };
    if state.open {
        m.call(CLOSE, &Args::new());
        m.call(CLEAR_ITEMS, &Args::new());
        state.open = false;
    }
    give_back(state);
}

/// The console's `listmenu <row> | <row> ...`, `listmenu hl <n>`, `listmenu close`.
pub(crate) fn command<'a>(m: &Mod, w: impl Iterator<Item = &'a str>) -> Result<String, String> {
    let words: Vec<&str> = w.collect();
    match words.as_slice() {
        ["close"] => {
            close(m);
            Ok("list menu closed".into())
        }
        ["hl", n] => {
            highlight(m, n.parse().map_err(|_| "listmenu hl <row from 0>")?);
            Ok("highlight moved".into())
        }
        [] => Err("listmenu <row> | <row> ... | listmenu hl <n> | listmenu close".into()),
        _ => {
            let rows: Vec<String> = words.join(" ").split('|').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
            open(m, &rows, 0, None)?;
            Ok(format!("list menu open: {} rows", rows.len()))
        }
    }
}
