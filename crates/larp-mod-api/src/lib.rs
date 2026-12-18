//! The ABI between larp and mods, and a toolkit for writing them in Rust.
//!
//! A mod is a DLL in the folder `LARP_MODS` names. larp loads each one
//! before the title starts and calls its export
//!
//! ```c
//! void larp_mod_main(const LarpModApi* api);
//! ```
//!
//! once, with a table of functions ([`Api`]) that lives for the whole run.
//! The mod registers its tick callbacks and commands there; larp runs them
//! on the title's game thread right after the title's scripts ran for the
//! frame, and only there may a mod call natives ([`Api::invoke`] fails
//! anywhere else). `include/larp_mod.h` is the same table for C and C++.
//!
//! Natives are the title's script functions, called by their 64-bit hash.
//! Arguments go in 64-bit slots: an int, float, bool, string or pointer
//! takes one, an entity (a 16-byte [`Guid`]) or a [`Vector3`] takes two.
//! Up to four slots come back. A wrong hash fails cleanly; wrong arguments
//! for a native are undefined: they can crash the title.
//!
//! What a mod gets, besides natives:
//!
//! - panels of text on the screen ([`Mod::show_panel`], [`panel`]): a menu
//!   on the left, readouts in the top right corner, and notices
//!   ([`Mod::notify`]) at the bottom; [`menu::Menu`] is a ready menu,
//!   driven by keyboard or pad;
//! - the host's keyboard and first pad ([`Mod::key_pressed`], [`Mod::pad`]),
//!   and a hold on the input that keeps it from the title
//!   ([`Mod::capture_input`]) while a menu is open;
//! - commands from larp's control file (`mod <name> <args>`, the MCP's
//!   `larp_command`), answered in its log ([`Mod::on_command`]);
//! - a folder of its own for saved data ([`Mod::data_dir`], [`store::Store`]);
//! - hot reload: larp watches the mods' folder, and a rebuilt DLL is
//!   unloaded ([`Mod::on_unload`] first) and loaded again while the title
//!   runs.
//!
//! [`natives`] has every native's hash for this build and [`script`] a
//! typed call for each (1,829 in 53 namespaces), generated from the
//! community's GTAVI-Native-Database (MIT, RAGEngineer and contributors;
//! `natives/gen.py`); [`game`] has friendlier calls for the common ones.
//! larp checks that each hash called has a stub in the running image.

use std::ffi::{CStr, CString, c_char, c_void};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};

pub mod game;
pub mod menu;
pub mod catalog;
pub mod decor;
pub mod natives;
pub mod panel;
pub mod script;
pub mod store;

pub use panel::{Band, Panel, Row, Span, Surface, Tone};

/// The version of [`Api`] this crate describes. A table with a lower
/// version lacks fields this crate reads; [`Mod::new`] refuses it. Version
/// 1 had the fields up to `tick_count`; each later version only adds at the
/// end, so a mod built for an older table runs on a newer larp.
pub const VERSION: u32 = 4;

/// Called once a frame on the game thread (or once at unload), with the
/// pointer given when it was registered.
pub type TickFn = extern "C" fn(user: *mut c_void);

/// A command's callback: its arguments (UTF-8, NUL-ended, maybe empty) and
/// the pointer given to [`Api::on_command`].
pub type CommandFn = extern "C" fn(args: *const c_char, user: *mut c_void);

/// Asked before the title starts a script (`START_NEW_SCRIPT_WITH_NAME_HASH`,
/// how every script starts another): the script's name hash (joaat of its
/// lowercased name) and the pointer given to [`Api::on_script_start`].
/// False refuses the start (the starter gets no thread, id 0). Runs on the
/// game thread inside the title's script update: do not call natives here.
pub type ScriptStartFn = extern "C" fn(name_hash: u32, user: *mut c_void) -> bool;

/// A span of text in a row ([`RawRow`]): its text, its column on the
/// panel's grid, and its colour, a [`Tone`] by number (`tone`) or, for tone
/// 7, `rgb`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct RawSpan {
    pub text: *const c_char,
    pub column: u16,
    pub tone: u8,
    pub rgb: [u8; 3],
}

/// A row of a panel: its spans, and its band (0 plain, 1 title, 2
/// selected, 3 a rule, 4 head (twice the size), 5 a meter: a bar `thick`
/// pixels high filled `value` / 65,535 of the way in `rgb`).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct RawRow {
    pub spans: *const RawSpan,
    pub span_count: u32,
    pub band: u8,
    pub rgb: [u8; 3],
    pub value: u16,
    pub thick: u8,
    pub reserved: u8,
}

/// The host's first pad: XInput-style buttons ([`pad`]), triggers 0 to
/// 1, sticks -1 to 1 (up positive).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RawPad {
    pub connected: u32,
    pub buttons: u32,
    pub left_trigger: f32,
    pub right_trigger: f32,
    pub left_x: f32,
    pub left_y: f32,
    pub right_x: f32,
    pub right_y: f32,
}

/// Pad button bits ([`RawPad::buttons`], [`Mod::pad_pressed`]).
pub mod pad {
    pub const MENU: u32 = 0x1;
    pub const VIEW: u32 = 0x2;
    pub const A: u32 = 0x4;
    pub const B: u32 = 0x8;
    pub const X: u32 = 0x10;
    pub const Y: u32 = 0x20;
    pub const UP: u32 = 0x40;
    pub const DOWN: u32 = 0x80;
    pub const LEFT: u32 = 0x100;
    pub const RIGHT: u32 = 0x200;
    pub const LEFT_SHOULDER: u32 = 0x400;
    pub const RIGHT_SHOULDER: u32 = 0x800;
    pub const LEFT_STICK: u32 = 0x1000;
    pub const RIGHT_STICK: u32 = 0x2000;
}

/// Windows virtual-key codes a mod is likely to want ([`Mod::key_pressed`]).
pub mod vk {
    pub const BACK: u32 = 0x08;
    pub const TAB: u32 = 0x09;
    pub const ENTER: u32 = 0x0D;
    pub const SHIFT: u32 = 0xA0;
    pub const CTRL: u32 = 0xA2;
    pub const ESCAPE: u32 = 0x1B;
    pub const SPACE: u32 = 0x20;
    pub const PAGE_UP: u32 = 0x21;
    pub const PAGE_DOWN: u32 = 0x22;
    pub const END: u32 = 0x23;
    pub const HOME: u32 = 0x24;
    pub const LEFT: u32 = 0x25;
    pub const UP: u32 = 0x26;
    pub const RIGHT: u32 = 0x27;
    pub const DOWN: u32 = 0x28;
    pub const INSERT: u32 = 0x2D;
    pub const DELETE: u32 = 0x2E;
    pub const F1: u32 = 0x70;
    pub const F2: u32 = 0x71;
    pub const F3: u32 = 0x72;
    pub const F4: u32 = 0x73;
    pub const F5: u32 = 0x74;
    pub const F6: u32 = 0x75;
    pub const F7: u32 = 0x76;
    pub const F8: u32 = 0x77;
    pub const F9: u32 = 0x78;
    pub const F10: u32 = 0x79;
    pub const F11: u32 = 0x7A;
    pub const F12: u32 = 0x7B;
    /// A letter or digit: its uppercase ASCII code.
    pub const fn key(c: char) -> u32 {
        c.to_ascii_uppercase() as u32
    }
}

/// What larp gives a mod. Every function may be called from the thread
/// `larp_mod_main` runs on and from callbacks; `invoke` only from a tick or
/// command callback. Functions that act for "the mod" know it by the
/// callback running: call them from `larp_mod_main` or a callback, not from
/// a thread of the mod's own.
#[repr(C)]
pub struct Api {
    /// The size of this table in bytes, and [`VERSION`] when it was made.
    pub size: u32,
    pub version: u32,
    /// A line to larp's log, as `[mod] text` (both UTF-8, NUL-ended).
    pub log: extern "C" fn(module: *const c_char, text: *const c_char),
    /// Adds a tick callback (any number, run in the order added).
    pub on_tick: extern "C" fn(tick: TickFn, user: *mut c_void),
    /// Runs the native `hash` with `count` argument slots from `args` and
    /// copies its four result slots to `result` (if not null). False when
    /// called outside a tick or command, for a hash the image has no stub
    /// of, more than 32 slots, or with no script thread to run it for.
    pub invoke: extern "C" fn(hash: u64, args: *const u64, count: u32, result: *mut u64) -> bool,
    /// Whether a host key (a Windows virtual-key code) went down since the
    /// last tick, and whether it is down now: both false while the title's
    /// window is not in front or larp's own menu (F10) is open.
    pub key_pressed: extern "C" fn(virtual_key: u32) -> bool,
    pub key_down: extern "C" fn(virtual_key: u32) -> bool,
    /// Whether the image has a stub for this native.
    pub native_exists: extern "C" fn(hash: u64) -> bool,
    /// Ticks run so far (frames the title's scripts ran).
    pub tick_count: extern "C" fn() -> u64,

    // Version 2.
    /// Adds a command `name` for larp's control file (`mod <name> <args>`):
    /// run on the game thread at the next tick, where natives may be
    /// called; what it gives [`Api::reply`] is the answer.
    pub on_command: extern "C" fn(name: *const c_char, command: CommandFn, user: *mut c_void),
    /// A line of the answer to the command running.
    pub reply: extern "C" fn(text: *const c_char),
    /// Shows a panel on `surface` (0 the menu, on the left; 1 the readouts,
    /// top right) from the next present on: `rows` on a grid `columns`
    /// wide. Showing the panel shown already costs nothing. False if the
    /// panel is malformed.
    pub show_panel: extern "C" fn(surface: u32, columns: u16, rows: *const RawRow, row_count: u32) -> bool,
    pub hide_panel: extern "C" fn(surface: u32),
    /// A notice at the bottom of the screen for `ms` milliseconds.
    pub notify: extern "C" fn(text: *const c_char, ms: u32),
    /// While on, the title gets no keys and pads at rest (the mod still
    /// reads them): for a menu. Dropped when the mod unloads.
    pub capture_input: extern "C" fn(on: bool),
    /// The host's first pad now; false (and zeros) when none is connected.
    pub pad: extern "C" fn(out: *mut RawPad) -> bool,
    /// Whether any of the pad's `buttons` went down since the last tick.
    pub pad_pressed: extern "C" fn(buttons: u32) -> bool,
    /// The mod's own folder for saved data (UTF-8, NUL-ended), made if not
    /// there: `%LOCALAPPDATA%\larp\mods-data\<mod>`.
    pub data_dir: extern "C" fn() -> *const c_char,
    /// Adds a callback run once before the mod is unloaded (hot reload, or
    /// larp leaving): stop the mod's threads there.
    pub on_unload: extern "C" fn(unload: TickFn, user: *mut c_void),
    /// Seconds since larp loaded the mods.
    pub seconds: extern "C" fn() -> f64,

    // Version 3.
    /// Adds a filter asked before each script start ([`ScriptStartFn`]);
    /// a start goes ahead only if every mod's filters allow it. Dropped
    /// when the mod unloads.
    pub on_script_start: extern "C" fn(filter: ScriptStartFn, user: *mut c_void),
    /// While on (for any loaded mod), the story's game mode runs with the
    /// title's bare content (its three base items, not the story's sixteen
    /// more): lighter. Takes effect when the title next applies its
    /// content, so set it in `larp_mod_main`. Dropped when the mod unloads.
    pub bare_content: extern "C" fn(on: bool),

    // Version 4.
    /// While on, the keys' characters are kept for the mod (a text box):
    /// typed with the host's keyboard layout, shift and repeat. Pair it
    /// with `capture_input` so the title doesn't act on the same keys.
    /// Dropped when the mod unloads.
    pub want_text: extern "C" fn(on: bool),
    /// Writes up to `max` characters (Unicode scalar values) typed since
    /// the last call into `out` and returns how many. Enter is `'\r'`,
    /// Backspace `'\u{8}'`, Escape `'\u{1b}'`, Tab `'\t'`. Only for a mod
    /// that wants text.
    pub typed: extern "C" fn(out: *mut u32, max: u32) -> u32,
}

/// A script entity (ped, vehicle, object): 128 bits, all zero for none.
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Guid {
    pub low: u64,
    pub high: u64,
}

impl Guid {
    pub const NONE: Guid = Guid { low: 0, high: 0 };
    pub fn is_some(self) -> bool {
        self != Self::NONE
    }
}

impl std::fmt::Display for Guid {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:016x}:{:016x}", self.high, self.low)
    }
}

/// A script vector: three floats and a pad.
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vector3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pad: f32,
}

impl Vector3 {
    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Vector3 { x, y, z, pad: 0.0 }
    }
    pub fn distance(self, to: Vector3) -> f32 {
        ((self.x - to.x).powi(2) + (self.y - to.y).powi(2) + (self.z - to.z).powi(2)).sqrt()
    }
}

impl std::fmt::Display for Vector3 {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "({:.1}, {:.1}, {:.1})", self.x, self.y, self.z)
    }
}

/// A native's argument slots, built in order. Strings given to
/// [`Args::str`] live as long as the `Args`.
#[derive(Clone, Default)]
pub struct Args {
    slots: [u64; 32],
    count: u32,
    strings: Vec<CString>,
}

impl Args {
    pub fn new() -> Self {
        Self::default()
    }
    fn push(mut self, slot: u64) -> Self {
        if (self.count as usize) < self.slots.len() {
            self.slots[self.count as usize] = slot;
            self.count += 1;
        }
        self
    }
    pub fn int(self, v: i32) -> Self {
        self.push(v as u32 as u64)
    }
    pub fn uint(self, v: u32) -> Self {
        self.push(u64::from(v))
    }
    pub fn u64(self, v: u64) -> Self {
        self.push(v)
    }
    /// A script hash (`GET_HASH_KEY`'s, a model's): 32 bits.
    pub fn hash(self, v: u32) -> Self {
        self.push(u64::from(v))
    }
    pub fn float(self, v: f32) -> Self {
        self.push(u64::from(v.to_bits()))
    }
    pub fn bool(self, v: bool) -> Self {
        self.push(u64::from(v))
    }
    pub fn guid(self, v: Guid) -> Self {
        self.push(v.low).push(v.high)
    }
    pub fn vector(self, v: Vector3) -> Self {
        self.push(u64::from(v.x.to_bits()) | (u64::from(v.y.to_bits()) << 32))
            .push(u64::from(v.z.to_bits()))
    }
    /// A string, as a pointer to its NUL-ended UTF-8.
    pub fn str(mut self, v: &str) -> Self {
        let s = CString::new(v.replace('\0', "")).unwrap_or_default();
        let at = s.as_ptr() as u64;
        self.strings.push(s);
        self.push(at)
    }
    /// A pointer the native writes through (an out parameter): the caller
    /// keeps what it points at alive across the call.
    pub fn ptr<T>(self, v: *mut T) -> Self {
        self.push(v as u64)
    }
    pub fn slots(&self) -> &[u64] {
        &self.slots[..self.count as usize]
    }
}

/// A native's four result slots.
#[derive(Clone, Copy, Debug, Default)]
pub struct Result4(pub [u64; 4]);

impl Result4 {
    pub fn int(self) -> i32 {
        self.0[0] as u32 as i32
    }
    pub fn uint(self) -> u32 {
        self.0[0] as u32
    }
    pub fn float(self) -> f32 {
        f32::from_bits(self.0[0] as u32)
    }
    pub fn bool(self) -> bool {
        self.0[0] as u8 != 0
    }
    pub fn guid(self) -> Guid {
        Guid { low: self.0[0], high: self.0[1] }
    }
    pub fn vector(self) -> Vector3 {
        Vector3::new(f32::from_bits(self.0[0] as u32), f32::from_bits((self.0[0] >> 32) as u32), f32::from_bits(self.0[1] as u32))
    }
    /// A string the native returned, if the slot points at one.
    ///
    /// # Safety
    /// The native must return a pointer to a NUL-ended string (or null).
    pub unsafe fn str(self) -> Option<String> {
        let p = self.0[0] as *const c_char;
        // SAFETY: by the caller's contract.
        (!p.is_null()).then(|| unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned())
    }
}

/// Key and pad presses of ticks a mod let pass, kept for its next tick
/// ([`Mod::carry_presses`]); one set per mod, as each has its own copy of
/// this crate.
struct Carried {
    keys: [AtomicU64; 4],
    pad: AtomicU32,
}

static CARRIED: Carried = Carried::new();

impl Carried {
    const fn new() -> Self {
        Self {
            keys: [const { AtomicU64::new(0) }; 4],
            pad: AtomicU32::new(0),
        }
    }
    fn add_key(&self, vk: u32) {
        if vk < 256 {
            self.keys[vk as usize / 64].fetch_or(1 << (vk % 64), Ordering::Relaxed);
        }
    }
    fn key(&self, vk: u32) -> bool {
        vk < 256 && self.keys[vk as usize / 64].load(Ordering::Relaxed) & (1 << (vk % 64)) != 0
    }
    fn add_pad(&self, buttons: u32) {
        self.pad.fetch_or(buttons, Ordering::Relaxed);
    }
    fn pad(&self, buttons: u32) -> bool {
        self.pad.load(Ordering::Relaxed) & buttons != 0
    }
    fn clear(&self) {
        for k in &self.keys {
            k.store(0, Ordering::Relaxed);
        }
        self.pad.store(0, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod carried_tests {
    use super::Carried;

    #[test]
    fn a_press_is_kept_until_cleared() {
        let c = Carried::new();
        assert!(!c.key(0x77) && !c.pad(1));
        c.add_key(0x77);
        c.add_key(0xC0);
        c.add_pad(0x40);
        assert!(
            c.key(0x77) && c.key(0xC0) && !c.key(0x72),
            "only the keys pressed"
        );
        assert!(c.pad(0x40 | 1) && !c.pad(1), "any of the buttons asked for");
        c.clear();
        assert!(!c.key(0x77) && !c.key(0xC0) && !c.pad(0x40));
    }

    #[test]
    fn keys_out_of_range_are_never_pressed() {
        let c = Carried::new();
        c.add_key(256);
        c.add_key(u32::MAX);
        assert!(!c.key(256) && !c.key(0) && !c.key(u32::MAX));
    }
}

/// A mod's handle on the table, with its name for the log.
#[derive(Clone)]
pub struct Mod {
    api: &'static Api,
    name: std::sync::Arc<CString>,
}

fn cstring(text: &str) -> CString {
    CString::new(text.replace('\0', "")).unwrap_or_default()
}

impl Mod {
    /// `None` if the table is older than this crate.
    pub fn new(api: &'static Api, name: &str) -> Option<Self> {
        if api.version < VERSION || (api.size as usize) < std::mem::size_of::<Api>() {
            return None;
        }
        Some(Mod { api, name: std::sync::Arc::new(cstring(name)) })
    }

    pub fn name(&self) -> &str {
        self.name.to_str().unwrap_or("")
    }

    pub fn log(&self, text: &str) {
        let text = cstring(text);
        (self.api.log)(self.name.as_ptr(), text.as_ptr());
    }

    /// Runs `tick` once a frame on the game thread, until the mod unloads.
    pub fn on_tick<F: FnMut() + Send + 'static>(&self, tick: F) {
        let (f, user) = boxed_callback(tick);
        (self.api.on_tick)(f, user);
    }

    /// Runs `unload` once before the mod is unloaded (a hot reload, or
    /// larp leaving).
    pub fn on_unload<F: FnMut() + Send + 'static>(&self, unload: F) {
        let (f, user) = boxed_callback(unload);
        (self.api.on_unload)(f, user);
    }

    /// Adds the control-file command `name` (`mod <name> <args>`): `command`
    /// gets the arguments and runs on the game thread; its replies
    /// ([`Mod::reply`]) are the answer.
    pub fn on_command<F: FnMut(&str) + Send + 'static>(&self, name: &str, command: F) {
        extern "C" fn trampoline(args: *const c_char, user: *mut c_void) {
            // SAFETY: `user` is the box leaked below, used on the game
            // thread one call at a time; `args` is NUL-ended by the ABI.
            let command = unsafe { &mut *(user as *mut Box<dyn FnMut(&str) + Send>) };
            let args = if args.is_null() { String::new() } else { unsafe { CStr::from_ptr(args) }.to_string_lossy().into_owned() };
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| command(&args)));
        }
        let boxed: Box<Box<dyn FnMut(&str) + Send>> = Box::new(Box::new(command));
        let name = cstring(name);
        (self.api.on_command)(name.as_ptr(), trampoline, Box::into_raw(boxed) as *mut c_void);
    }

    /// Asks `filter` before each script start: false refuses it. Runs on
    /// the game thread inside the title's script update, so it must not
    /// call natives (do that from a tick).
    pub fn on_script_start<F: FnMut(u32) -> bool + Send + 'static>(&self, filter: F) {
        extern "C" fn trampoline(name_hash: u32, user: *mut c_void) -> bool {
            // SAFETY: `user` is the box leaked below, used on the game
            // thread one call at a time.
            let filter = unsafe { &mut *(user as *mut Box<dyn FnMut(u32) -> bool + Send>) };
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| filter(name_hash))).unwrap_or(true)
        }
        let boxed: Box<Box<dyn FnMut(u32) -> bool + Send>> = Box::new(Box::new(filter));
        (self.api.on_script_start)(trampoline, Box::into_raw(boxed) as *mut c_void);
    }

    /// Runs the story's game mode with the title's bare content (lighter),
    /// from the title's next content apply; call in `larp_mod_main`.
    pub fn bare_content(&self, on: bool) {
        (self.api.bare_content)(on);
    }

    /// A line of the answer to the command running.
    pub fn reply(&self, text: &str) {
        let text = cstring(text);
        (self.api.reply)(text.as_ptr());
    }

    /// Calls a native; `None` outside a tick or command, or for an unknown
    /// hash.
    pub fn call(&self, hash: u64, args: &Args) -> Option<Result4> {
        let mut out = [0u64; 4];
        let slots = args.slots();
        (self.api.invoke)(hash, slots.as_ptr(), slots.len() as u32, out.as_mut_ptr()).then_some(Result4(out))
    }

    /// Whether the key went down since the last tick, or on a tick the mod
    /// let pass ([`carry_presses`](Self::carry_presses)).
    pub fn key_pressed(&self, virtual_key: u32) -> bool {
        (self.api.key_pressed)(virtual_key) || CARRIED.key(virtual_key)
    }
    pub fn key_down(&self, virtual_key: u32) -> bool {
        (self.api.key_down)(virtual_key)
    }
    pub fn native_exists(&self, hash: u64) -> bool {
        (self.api.native_exists)(hash)
    }
    pub fn tick_count(&self) -> u64 {
        (self.api.tick_count)()
    }
    pub fn seconds(&self) -> f64 {
        (self.api.seconds)()
    }

    /// The host's first pad, if one is connected.
    pub fn pad(&self) -> Option<RawPad> {
        let mut out = RawPad::default();
        (self.api.pad)(&mut out).then_some(out)
    }
    /// Whether any of `buttons` ([`pad`]) went down since the last tick.
    pub fn pad_pressed(&self, buttons: u32) -> bool {
        (self.api.pad_pressed)(buttons) || CARRIED.pad(buttons)
    }

    /// For a tick the mod lets pass (one that does nothing, as when it runs
    /// once a frame and the host ticks more often): keeps that tick's key
    /// and pad presses, so [`key_pressed`](Self::key_pressed) and
    /// [`pad_pressed`](Self::pad_pressed) still say so on the next tick that
    /// runs. The host forgets presses every tick, so without this a press
    /// that came on a tick let pass is lost.
    pub fn carry_presses(&self) {
        for vk in 1..=254 {
            if (self.api.key_pressed)(vk) {
                CARRIED.add_key(vk);
            }
        }
        let pad = (0..32)
            .map(|bit| 1u32 << bit)
            .filter(|&b| (self.api.pad_pressed)(b))
            .fold(0, |all, b| all | b);
        CARRIED.add_pad(pad);
    }
    /// Forgets the carried presses ([`carry_presses`](Self::carry_presses)):
    /// call at the end of a tick that ran, which has read them.
    pub fn drop_carried(&self) {
        CARRIED.clear();
    }
    /// Whether all of `buttons` are held now.
    pub fn pad_down(&self, buttons: u32) -> bool {
        self.pad().is_some_and(|p| p.buttons & buttons == buttons)
    }

    /// Keeps the title from the keyboard and pads (the mod still reads
    /// them), or no longer.
    pub fn capture_input(&self, on: bool) {
        (self.api.capture_input)(on)
    }

    /// Keeps typed characters for this mod ([`Mod::typed`]), or no longer.
    pub fn want_text(&self, on: bool) {
        (self.api.want_text)(on)
    }

    /// What was typed since the last call (with [`Mod::want_text`] on):
    /// text, and `'\r'` for Enter, `'\u{8}'` Backspace, `'\u{1b}'` Escape,
    /// `'\t'` Tab.
    pub fn typed(&self) -> Vec<char> {
        let mut buf = [0u32; 512];
        let n = (self.api.typed)(buf.as_mut_ptr(), buf.len() as u32) as usize;
        buf[..n.min(buf.len())].iter().filter_map(|&c| char::from_u32(c)).collect()
    }

    /// A notice at the bottom of the screen for `ms` milliseconds.
    pub fn notify(&self, text: &str, ms: u32) {
        let text = cstring(text);
        (self.api.notify)(text.as_ptr(), ms);
    }

    /// Shows `panel` on `surface`; showing the same panel again costs
    /// nothing, so a mod may show its panel every tick.
    pub fn show_panel(&self, surface: Surface, panel: &Panel) -> bool {
        panel.with_raw(|columns, rows| (self.api.show_panel)(surface as u32, columns, rows.as_ptr(), rows.len() as u32))
    }
    pub fn hide_panel(&self, surface: Surface) {
        (self.api.hide_panel)(surface as u32)
    }

    /// The mod's own folder for saved data.
    ///
    /// The host only knows whose folder is meant inside `larp_mod_main` and
    /// its callbacks, and says nothing on another thread (a hook the title
    /// runs, a worker): there it is the folder it said last.
    pub fn data_dir(&self) -> PathBuf {
        static SAID: Mutex<Option<PathBuf>> = Mutex::new(None);
        let p = (self.api.data_dir)();
        // SAFETY: by the ABI, a NUL-ended string that lives with the mod.
        let now = (!p.is_null()).then(|| unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned());
        let mut said = SAID.lock().unwrap_or_else(PoisonError::into_inner);
        match now {
            Some(dir) if !dir.is_empty() => said.insert(dir.into()).clone(),
            _ => said.clone().unwrap_or_else(|| ".".into()),
        }
    }
}

/// A closure as a C callback and its user pointer (leaked: callbacks live
/// as long as the mod).
fn boxed_callback<F: FnMut() + Send + 'static>(f: F) -> (TickFn, *mut c_void) {
    extern "C" fn trampoline(user: *mut c_void) {
        // SAFETY: `user` is the box leaked below, used only from the game
        // thread, one call at a time.
        let f = unsafe { &mut *(user as *mut Box<dyn FnMut() + Send>) };
        // A panic must not unwind into the title's code.
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
    }
    let boxed: Box<Box<dyn FnMut() + Send>> = Box::new(Box::new(f));
    (trampoline, Box::into_raw(boxed) as *mut c_void)
}

/// Declares the mod's entry point: `larp_mod!("name", |m| { ... });` runs
/// the closure with the mod's [`Mod`] from `larp_mod_main`, and logs (and
/// stays off) when larp's table is too old.
#[macro_export]
macro_rules! larp_mod {
    ($name:expr, $main:expr) => {
        #[unsafe(no_mangle)]
        pub extern "C" fn larp_mod_main(api: &'static $crate::Api) {
            match $crate::Mod::new(api, $name) {
                Some(m) => {
                    let main: fn($crate::Mod) = $main;
                    main(m)
                }
                None => {
                    let name = ::std::ffi::CString::new($name).unwrap_or_default();
                    (api.log)(name.as_ptr(), c"larp is older than this mod's larp-mod-api; not started".as_ptr());
                }
            }
        }
    };
}
