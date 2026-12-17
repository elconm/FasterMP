//! Free roam's own save. The title keeps its saves as containers named
//! `SARC0000` to `SARC0015` (the last is the autosave) and continues from the
//! newest. In free roam it sees a single one of those, which is really
//! [`OURS`]: each time free roam loads, it is made again from the save FasterMP
//! brings, so every player starts in the same world. What a player has that
//! lasts (money, clothes, cars, rank) is the server's to keep, not the game's.
//! Story mode sees the player's own saves, as they are, and never ours.
//!
//! Nothing free roam saves is kept, and none of it reaches the player's own
//! saves, whatever goes wrong. Where a save is written is decided when it
//! begins, by whose world is up ([`written_to`]), and not by which one was
//! read. Without a save of ours free roam starts from the player's, and keeps
//! nothing all the same.
//!
//! The title asks the console's runtime for its save interface through a
//! pointer it keeps ([`QUERY`]) and calls methods of its table. Seven of them
//! name or list containers: those are ours while this mod is loaded, and all
//! they change is the name. Reading, writing and where it is all kept stay the
//! runtime's work, so this is the same on every host.
//!
//! Only a host whose interface can't be taken is left as it was up to 188.

use std::collections::HashMap;
use std::ffi::{CStr, CString, c_char, c_void};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use larp_mod_api::Mod;

use crate::{pool, story};

/// Where the title keeps the runtime's `QueryApiImpl`.
const QUERY: usize = 0x6E0_4EB0;
/// The ids it asks with, one after the other: the provider's and the
/// interface's. They also say that this is the build we know.
const IDS: usize = 0x5F4_10A0;
const IDS_ARE: [u8; 32] = [
    0x58, 0x3f, 0x4c, 0x70, 0x29, 0xe6, 0xc2, 0x4c, 0xb1, 0x97, 0x30, 0x51, 0x1b, 0x99, 0x6f, 0xe2, //
    0xaf, 0xf3, 0xff, 0x1b, 0x4a, 0xf1, 0xa3, 0x40, 0x8e, 0x35, 0x9a, 0xda, 0x90, 0x65, 0x93, 0xf9,
];

/// Free roam's save as it is really kept, and as the title sees it.
const OURS: &CStr = c"SIXM0015";
const SEEN: &CStr = c"SARC0015";
/// Where saves made in free roam and between two modes go: nobody reads it.
const NOWHERE: &CStr = c"SIXM0000";
const HEADER: &CStr = c"Save Game Header";
const DATA: &CStr = c"Save Game Data";
const HEADER_LEN: usize = 296;

/// The save to start from: the title's header, then its data. Beside our
/// settings, `free-roam.save` is taken instead.
static BUILT_IN: &[u8] = include_bytes!("../assets/free-roam.save");
const FILE: &str = "free-roam.save";
/// What free roam starts from, if not the save FasterMP brings: `own` (the
/// player's story, as a copy, each time).
const NEXT_FILE: &str = "free-roam-next.txt";

type This = *const c_void;
type Handle = *mut c_void;
type Hr = i32;
const FAIL: Hr = 0x8000_4005_u32 as i32;
const E_PENDING: Hr = 0x8000_000A_u32 as i32;

/// What the runtime says about a container.
#[repr(C)]
#[derive(Clone, Copy)]
struct Info {
    name: *const c_char,
    display: *const c_char,
    blobs: u32,
    size: u64,
    modified: i64,
    needs_sync: bool,
}
type Told = extern "system" fn(*const Info, *mut c_void) -> u8;

type Create = extern "system" fn(This, Handle, *const c_char, *mut Handle) -> Hr;
type Delete = extern "system" fn(This, Handle, *const c_char, *mut c_void) -> Hr;
type About = extern "system" fn(This, Handle, *const c_char, *mut c_void, Option<Told>) -> Hr;
type List = extern "system" fn(This, Handle, *mut c_void, Option<Told>) -> Hr;
type Update = extern "system" fn(This, Handle, *const c_char, *mut Handle) -> Hr;
type Close = extern "system" fn(This, Handle);
type Write = extern "system" fn(This, Handle, *const c_char, *const u8, usize) -> Hr;
type SubmitAsync = extern "system" fn(This, Handle, *mut Block) -> Hr;
type SubmitResult = extern "system" fn(This, *mut Block) -> Hr;
type Query = extern "system" fn(*const u8, *const u8, *mut *const *mut usize) -> Hr;

/// The runtime's async block: no queue of its own and no callback.
#[repr(C)]
struct Block([usize; 7]);

/// Slots of the interface's table.
const DELETE: usize = 0x58 / 8;
const ABOUT: usize = 0x68 / 8;
const LIST: usize = 0x70 / 8;
const CREATE: usize = 0x80 / 8;
const CLOSE: usize = 0x88 / 8;
const UPDATE: usize = 0xB8 / 8;
const CLOSE_UPDATE: usize = 0xC0 / 8;
const WRITE: usize = 0xC8 / 8;
const SUBMIT_ASYNC: usize = 0xE0 / 8;
const SUBMIT_RESULT: usize = 0xE8 / 8;

/// The slots we take, and what was in them.
const TAKEN: [usize; 7] = [DELETE, ABOUT, LIST, CREATE, UPDATE, CLOSE, CLOSE_UPDATE];
/// Those we call besides.
const USED: [usize; 3] = [WRITE, SUBMIT_ASYNC, SUBMIT_RESULT];
static WAS: [AtomicUsize; 7] = [const { AtomicUsize::new(0) }; 7];
static TABLE: AtomicUsize = AtomicUsize::new(0);
/// Title threads inside one of our functions.
static INSIDE: AtomicU32 = AtomicU32::new(0);
static STOP: AtomicBool = AtomicBool::new(false);
static WORKER: Mutex<Option<JoinHandle<()>>> = Mutex::new(None);
static MOD: Mutex<Option<Mod>> = Mutex::new(None);
/// The save interface itself.
static THIS: AtomicUsize = AtomicUsize::new(0);

/// Whose world is up and which one comes, in one word: no thread sees half of
/// a change. See [`Who`].
static WHO: AtomicU8 = AtomicU8::new(0);
const FREE: u8 = 1;
const STORY: u8 = 2;

/// `world`: whose world is up, once a switch said so (0: the mode says it).
/// `coming`: between two modes, the one that comes ([`FREE`] or [`STORY`]),
/// else 0.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Who {
    world: u8,
    coming: u8,
}

impl Who {
    fn of(word: u8) -> Who {
        Who { world: word & 3, coming: word >> 2 & 3 }
    }
    fn word(self) -> u8 {
        self.world | self.coming << 2
    }
    fn now() -> Who {
        Who::of(WHO.load(Ordering::SeqCst))
    }
    /// Kept for this process as well: a sixm loaded anew goes on from it, and
    /// not from what the mode was set to.
    fn keep(self) {
        WHO.store(self.word(), Ordering::SeqCst);
        // SAFETY: Windows keeps its own lock on the environment.
        unsafe { std::env::set_var(KEPT, self.word().to_string()) };
    }
    /// Whether the world that is up is free roam's.
    fn world_free(self, m: &Mod) -> bool {
        if self.world == 0 { story::online_now(m) } else { self.world == FREE }
    }
    /// Whether a world that is loaded now is free roam's.
    fn loads_free(self, m: &Mod) -> bool {
        if self.coming == 0 { self.world_free(m) } else { self.coming == FREE }
    }
}
/// Set once this mod was loaded in this process.
const KEPT: &str = "SIXM_SAVE_WORLD";

/// Whether free roam reads our save: 0 not looked, 1 yes, 2 no.
static READY: AtomicU8 = AtomicU8::new(0);
/// A world is about to be loaded: the time to make our save, or a new one.
static LOADS: AtomicBool = AtomicBool::new(false);
/// Said once that free roam's saves aren't kept.
static TOLD: AtomicBool = AtomicBool::new(false);
/// The save interface's provider as last seen.
static PROVIDER: AtomicUsize = AtomicUsize::new(0);
/// The title's open containers, from [`create`] to [`close`].
static OPEN: Mutex<Option<HashMap<usize, Opened>>> = Mutex::new(None);
/// Updates led to another container than the title's: that one, open until the
/// update is closed.
static LED: Mutex<Option<HashMap<usize, usize>>> = Mutex::new(None);

#[derive(Clone)]
struct Opened {
    provider: usize,
    /// Of a save: the name the title asked for, and the one it got.
    save: Option<(CString, CString)>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn log(text: &str) {
    if let Some(m) = &*lock(&MOD) {
        m.log(&format!("save: {text}"));
    }
}

/// Counts a title thread in and out: the mod isn't unloaded under it.
struct Inside;
impl Inside {
    fn now() -> Inside {
        INSIDE.fetch_add(1, Ordering::SeqCst);
        Inside
    }
}
impl Drop for Inside {
    fn drop(&mut self) {
        INSIDE.fetch_sub(1, Ordering::SeqCst);
    }
}

/// What was in the slot `slot` before us, or is in it if we don't take it.
///
/// # Safety
/// `F` is the method's type; the table was found ([`TABLE`]).
unsafe fn real<F: Copy>(slot: usize) -> F {
    let at = match TAKEN.iter().position(|s| *s == slot) {
        Some(i) => WAS[i].load(Ordering::Acquire),
        // SAFETY: a slot of the runtime's table, which never goes.
        None => unsafe { *(TABLE.load(Ordering::Acquire) as *const usize).add(slot) },
    };
    assert_eq!(size_of::<F>(), size_of::<usize>());
    // SAFETY: a function pointer, as the caller says.
    unsafe { std::mem::transmute_copy(&at) }
}

/// One of the title's own saves.
fn title_save(name: &CStr) -> bool {
    name.to_bytes().starts_with(b"SARC")
}

/// Where a save the title asked to write as `asked` goes: only the story's
/// own are kept. Free roam's, those between two modes, and those of a story
/// whose mode is already free roam's (a switch that failed half way) are
/// nobody's.
fn written_to(asked: &CStr, moving: bool, world_free: bool, mode_free: bool) -> &CStr {
    if moving || world_free || mode_free { NOWHERE } else { asked }
}

fn goes_to(m: &Mod, asked: &CStr) -> CString {
    let who = Who::now();
    written_to(asked, who.coming != 0, who.world_free(m), story::online_now(m)).into()
}

/// What the title is told of the container `name` in a list: by which name,
/// or nothing.
fn listed(name: &CStr, online: bool) -> Option<&CStr> {
    match (name == OURS, name.to_bytes().starts_with(b"SIXM")) {
        (true, _) => online.then_some(SEEN),
        (false, true) => None,
        _ => (!online || !title_save(name)).then_some(name),
    }
}

/// The mod, the name asked for if it is a save's, and whether free roam's own
/// is read for it.
fn asked(this: This, provider: Handle, name: *const c_char) -> Option<(Mod, CString, bool)> {
    THIS.store(this as usize, Ordering::Release);
    PROVIDER.store(provider as usize, Ordering::Release);
    if name.is_null() {
        return None;
    }
    // SAFETY: the title passes a string.
    let name = unsafe { CStr::from_ptr(name) };
    if !title_save(name) {
        return None;
    }
    let m = lock(&MOD).clone()?;
    // A switch opens the save it loads; else only a list says it is a load.
    let who = Who::now();
    let ours = who.loads_free(&m) && ready(&m, who.coming != 0);
    Some((m, name.into(), ours))
}

extern "system" fn create(this: This, provider: Handle, name: *const c_char, out: *mut Handle) -> Hr {
    let _inside = Inside::now();
    // SAFETY: the slot's own type.
    let real: Create = unsafe { real(CREATE) };
    let asked = asked(this, provider, name);
    let ours = asked.as_ref().is_some_and(|a| a.2);
    let hr = real(this, provider, if ours { OURS.as_ptr() } else { name }, out);
    if hr >= 0 && !out.is_null() {
        // SAFETY: the runtime filled it in.
        let handle = unsafe { *out } as usize;
        let save = asked.map(|(_, name, _)| {
            let got = if ours { CString::from(OURS) } else { name.clone() };
            (name, got)
        });
        lock(&OPEN).get_or_insert_default().insert(handle, Opened { provider: provider as usize, save });
    }
    hr
}

extern "system" fn close(this: This, container: Handle) {
    let _inside = Inside::now();
    // Before it is free for another.
    if let Some(open) = &mut *lock(&OPEN) {
        open.remove(&(container as usize));
    }
    // SAFETY: as in `create`.
    let real: Close = unsafe { real(CLOSE) };
    real(this, container);
}

extern "system" fn close_update(this: This, update: Handle) {
    let _inside = Inside::now();
    let led = lock(&LED).as_mut().and_then(|l| l.remove(&(update as usize)));
    // SAFETY: as in `create`.
    let (real, close): (Close, Close) = unsafe { (real(CLOSE_UPDATE), real(CLOSE)) };
    real(this, update);
    if let Some(container) = led {
        close(this, container as Handle);
    }
}

extern "system" fn delete(this: This, provider: Handle, name: *const c_char, block: *mut c_void) -> Hr {
    let _inside = Inside::now();
    // SAFETY: as in `create`.
    let real: Delete = unsafe { real(DELETE) };
    let Some((m, asked, _)) = asked(this, provider, name) else { return real(this, provider, name, block) };
    real(this, provider, goes_to(&m, &asked).as_ptr(), block)
}

/// A title callback, and the name it asked about (none: a list).
struct Asked {
    told: Told,
    context: *mut c_void,
    name: *const c_char,
    online: bool,
}

extern "system" fn tell(info: *const Info, asked: *mut c_void) -> u8 {
    // SAFETY: the runtime passes what it knows and our own context.
    let (mut info, asked) = unsafe { (*info, &*asked.cast::<Asked>()) };
    if !asked.name.is_null() {
        info.name = asked.name;
    } else if !info.name.is_null() {
        // SAFETY: the runtime's string.
        match listed(unsafe { CStr::from_ptr(info.name) }, asked.online) {
            Some(name) => info.name = name.as_ptr(),
            None => return 1,
        }
    }
    (asked.told)(&info, asked.context)
}

extern "system" fn about(this: This, provider: Handle, name: *const c_char, context: *mut c_void, told: Option<Told>) -> Hr {
    let _inside = Inside::now();
    // SAFETY: as in `create`.
    let real: About = unsafe { real(ABOUT) };
    match (told, asked(this, provider, name)) {
        (Some(told), Some((_, _, true))) => {
            let mut asked = Asked { told, context, name, online: true };
            real(this, provider, OURS.as_ptr(), (&raw mut asked).cast(), Some(tell))
        }
        _ => real(this, provider, name, context, told),
    }
}

extern "system" fn list(this: This, provider: Handle, context: *mut c_void, told: Option<Told>) -> Hr {
    let _inside = Inside::now();
    THIS.store(this as usize, Ordering::Release);
    PROVIDER.store(provider as usize, Ordering::Release);
    // SAFETY: as in `create`.
    let real: List = unsafe { real(LIST) };
    let Some(told) = told else { return real(this, provider, context, told) };
    let m = lock(&MOD).clone();
    let online = m.is_some_and(|m| Who::now().loads_free(&m) && ready(&m, true));
    let mut asked = Asked { told, context, name: std::ptr::null(), online };
    real(this, provider, (&raw mut asked).cast(), Some(tell))
}

/// A save begins: it is led to whose it is.
extern "system" fn update(this: This, container: Handle, display: *const c_char, out: *mut Handle) -> Hr {
    let _inside = Inside::now();
    // SAFETY: as in `create`.
    let (real, create, close): (Update, Create, Close) = unsafe { (real(UPDATE), real(CREATE), real(CLOSE)) };
    let Some(m) = lock(&MOD).clone() else { return FAIL };
    let opened = lock(&OPEN).as_ref().and_then(|o| o.get(&(container as usize)).cloned());
    let Some(Opened { provider, save }) = opened else {
        // Opened before this mod came. In the story that is the story's own;
        // else it may be too, and rather no save than one in the wrong place.
        if goes_to(&m, SEEN).as_c_str() == SEEN {
            return real(this, container, display, out);
        }
        log("a save of which nobody knows whose it is: not kept");
        return FAIL;
    };
    // Something else than a save.
    let Some((asked, got)) = save else { return real(this, container, display, out) };
    let to = goes_to(&m, &asked);
    let hr = if to == got {
        real(this, container, display, out)
    } else {
        let mut other = std::ptr::null_mut();
        if create(this, provider as Handle, to.as_ptr(), &mut other) < 0 {
            log("a save had nowhere to go: not kept");
            return FAIL;
        }
        let hr = real(this, other, display, out);
        if hr >= 0 && !out.is_null() {
            // SAFETY: the runtime filled it in.
            let update = unsafe { *out } as usize;
            lock(&LED).get_or_insert_default().insert(update, other as usize);
        } else {
            close(this, other);
        }
        hr
    };
    if to.as_c_str() == NOWHERE && !TOLD.swap(true, Ordering::AcqRel) {
        log("free roam's saves aren't kept: it starts afresh each time");
    }
    hr
}

extern "system" fn count(info: *const Info, blobs: *mut c_void) -> u8 {
    // SAFETY: the runtime's answer and our own number.
    unsafe {
        if !(*info).name.is_null() && CStr::from_ptr((*info).name) == OURS {
            *blobs.cast::<u32>() = (*info).blobs;
        }
    }
    1
}

/// Whether our save is there, with both its parts; nothing if the runtime
/// doesn't say.
fn there(this: This, provider: Handle) -> Option<bool> {
    let mut blobs = 0_u32;
    // SAFETY: the slot's own type.
    let real: List = unsafe { real(LIST) };
    (real(this, provider, (&raw mut blobs).cast(), Some(count)) >= 0).then_some(blobs >= 2)
}

/// What to do about our save before free roam looks for it.
#[derive(Debug, PartialEq)]
enum Plan {
    /// Read it.
    Ours,
    /// Make it, then read it.
    Make,
    /// Read the player's own.
    Own,
}

fn plan(there: Option<bool>, loads: bool, next: &str, brought: bool) -> Plan {
    match (there, next) {
        // The runtime doesn't answer: nothing to make it with.
        (None, _) => Plan::Own,
        (_, "own") if loads => Plan::Own,
        // Every load starts afresh.
        _ if loads && brought => Plan::Make,
        (Some(true), _) => Plan::Ours,
        (Some(false), _) => Plan::Own,
    }
}

/// Whether free roam reads our save; made now if this is a load (`load`) that
/// is to start from it.
fn ready(m: &Mod, load: bool) -> bool {
    static MAKING: Mutex<()> = Mutex::new(());
    let _making = lock(&MAKING);
    match READY.load(Ordering::Acquire) {
        0 => {}
        ready => return ready == 1,
    }
    let this = THIS.load(Ordering::Acquire) as This;
    let provider = PROVIDER.load(Ordering::Acquire) as Handle;
    let next_file = m.data_dir().join(NEXT_FILE);
    let next = std::fs::read_to_string(&next_file).unwrap_or_default();
    let waits = LOADS.load(Ordering::Acquire);
    let loads = load && waits;
    if loads {
        LOADS.store(false, Ordering::Release);
    }
    let save = start_from(m);
    let there_now = there(this, provider);
    let plan = plan(there_now, loads, next.trim(), save.is_some());
    if waits && !loads {
        // Settled when the load comes.
        return plan == Plan::Ours;
    }
    let good = match plan {
        Plan::Ours => true,
        Plan::Own => {
            log("free roam starts from your own save, and keeps nothing");
            false
        }
        Plan::Make => match make(this, provider, &save.unwrap_or_default()) {
            Ok(()) => {
                log("free roam starts afresh, from the save FasterMP brings");
                there(this, provider) == Some(true)
            }
            Err(why) => {
                log(&format!("the save FasterMP brings was not made: {why}"));
                there_now == Some(true)
            }
        },
    };
    READY.store(if good { 1 } else { 2 }, Ordering::Release);
    good
}

/// The save free roam starts from, if there is a whole one.
fn start_from(m: &Mod) -> Option<Vec<u8>> {
    let save = std::fs::read(m.data_dir().join(FILE)).unwrap_or_else(|_| BUILT_IN.to_vec());
    whole(&save).then_some(save)
}

/// Whether `save` is a header of the title's and as much data as it says.
fn whole(save: &[u8]) -> bool {
    let word = |at: usize| save.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize);
    save.len() > HEADER_LEN && word(0) == Some(6) && word(4) == Some(save.len() - HEADER_LEN)
}

/// Writes `save` as [`OURS`], through the runtime.
fn make(this: This, provider: Handle, save: &[u8]) -> Result<(), String> {
    let (header, data) = save.split_at(HEADER_LEN);
    // SAFETY: the slots' own types.
    let (create, close, update, close_update, write): (Create, Close, Update, Close, Write) =
        unsafe { (real(CREATE), real(CLOSE), real(UPDATE), real(CLOSE_UPDATE), real(WRITE)) };
    let good = |what: &str, hr: Hr| if hr >= 0 { Ok(()) } else { Err(format!("{what}: {hr:#010x}")) };
    let mut container = std::ptr::null_mut();
    good("container", create(this, provider, OURS.as_ptr(), &mut container))?;
    let mut changes = std::ptr::null_mut();
    let mut done = good("update", update(this, container, SEEN.as_ptr(), &mut changes));
    if done.is_ok() {
        done = good("header", write(this, changes, HEADER.as_ptr(), header.as_ptr(), header.len()))
            .and_then(|()| good("data", write(this, changes, DATA.as_ptr(), data.as_ptr(), data.len())));
        if done.is_ok() {
            let hr = submit(this, changes);
            done = good("submit", hr);
            if hr == E_PENDING {
                // The runtime still works on it: nothing is closed under it.
                return done;
            }
        }
        close_update(this, changes);
    }
    close(this, container);
    done
}

/// Hands the changes over, and waits for them to be kept.
fn submit(this: This, changes: Handle) -> Hr {
    // SAFETY: the slots' own types.
    let (submit, result): (SubmitAsync, SubmitResult) = unsafe { (real(SUBMIT_ASYNC), real(SUBMIT_RESULT)) };
    // Never freed: a host that is late still writes into it.
    let block: *mut Block = Box::leak(Box::new(Block([0; 7])));
    let hr = submit(this, changes, block);
    if hr < 0 {
        return hr;
    }
    for _ in 0..500 {
        let hr = result(this, block);
        if hr != E_PENDING {
            return hr;
        }
        thread::sleep(Duration::from_millis(10));
    }
    E_PENDING
}

/// Writes `value` into a slot of the runtime's table, which is read-only.
#[cfg(windows)]
fn put(slot: *const AtomicUsize, value: usize) -> bool {
    use windows_sys::Win32::System::Memory::{PAGE_READWRITE, VirtualProtect};
    let mut old = 0;
    // SAFETY: one aligned word of a mapped page, made writable for the store
    // and put back as it was.
    unsafe {
        if VirtualProtect(slot.cast(), 8, PAGE_READWRITE, &mut old) == 0 {
            return false;
        }
        (*slot).store(value, Ordering::SeqCst);
        VirtualProtect(slot.cast(), 8, old, &mut old);
    }
    true
}
#[cfg(not(windows))]
fn put(_: *const AtomicUsize, _: usize) -> bool {
    false
}

/// Our functions, for the slots in [`TAKEN`].
fn ours_for() -> [usize; 7] {
    [
        delete as Delete as usize,
        about as About as usize,
        list as List as usize,
        create as Create as usize,
        update as Update as usize,
        close as Close as usize,
        close_update as Close as usize,
    ]
}

/// Takes the slots once the title has the runtime; whether it is done.
fn install() -> Option<Result<(), String>> {
    let base = pool::title_if_there()?;
    // SAFETY: inside the title, which is mapped.
    if unsafe { std::slice::from_raw_parts((base + IDS) as *const u8, 32) } != IDS_ARE {
        return Some(Err("another build of the game".into()));
    }
    // SAFETY: as above; the title writes it once.
    let query = unsafe { (*((base + QUERY) as *const AtomicUsize)).load(Ordering::Acquire) };
    if query == 0 {
        return None;
    }
    // SAFETY: the title's own pointer, of this type.
    let query: Query = unsafe { std::mem::transmute(query) };
    let mut object: *const *mut usize = std::ptr::null();
    // Before the runtime is up it has no such interface.
    if query((base + IDS) as *const u8, (base + IDS + 16) as *const u8, &mut object) < 0 || object.is_null() {
        return None;
    }
    // SAFETY: an interface begins with its table.
    let table = unsafe { *object } as usize;
    // SAFETY: slots of the table.
    if TAKEN.iter().chain(&USED).any(|s| unsafe { *(table as *const usize).add(*s) } == 0) {
        return Some(Err("the runtime can't do all that saving takes".into()));
    }
    TABLE.store(table, Ordering::Release);
    let taken = ours_for();
    let slot = |i: usize| (table + TAKEN[i] * 8) as *const AtomicUsize;
    for (i, was) in WAS.iter().enumerate() {
        // SAFETY: a slot of the table.
        was.store(unsafe { (*slot(i)).load(Ordering::Acquire) }, Ordering::Release);
    }
    // Listing last: none ever sees a list it can't open.
    for i in [6, 5, 3, 4, 0, 1, 2] {
        if !put(slot(i), taken[i]) {
            restore();
            return Some(Err("the runtime's table can't be changed".into()));
        }
    }
    Some(Ok(()))
}

/// Gives back the slots that are still ours. Whether there were any.
fn restore() -> bool {
    let table = TABLE.load(Ordering::Acquire);
    if table == 0 {
        return false;
    }
    let ours = ours_for();
    for i in [2, 1, 0, 4, 3, 5, 6] {
        let slot = (table + TAKEN[i] * 8) as *const AtomicUsize;
        // SAFETY: a slot of the table.
        if unsafe { (*slot).load(Ordering::Acquire) } == ours[i] {
            put(slot, WAS[i].load(Ordering::Acquire));
        }
    }
    true
}

/// Waits for the title's runtime on a thread of its own: the title looks for
/// its saves long before the first tick.
pub fn start(m: &Mod) {
    *lock(&MOD) = Some(m.clone());
    // Nothing kept: loaded with the game, and not again while it runs.
    let before = std::env::var(KEPT).ok().and_then(|w| w.parse().ok()).map(Who::of);
    LOADS.store(before.is_none() && !story::was_up(m), Ordering::Release);
    let who = before.unwrap_or(Who { world: 0, coming: 0 });
    who.keep();
    if who.coming != 0 {
        // Nobody finishes that switch now, or says which world came of it.
        m.log("save: sixm was loaded again in the middle of a switch of modes; nothing is saved until the next one, or a restart");
    }
    let worker = thread::Builder::new().name("sixm-save".into()).spawn(|| {
        let since = Instant::now();
        while !STOP.load(Ordering::Acquire) {
            match install() {
                Some(Ok(())) => return log("free roam and story mode keep separate saves"),
                Some(Err(why)) => return log(&format!("free roam uses the player's own save: {why}")),
                // Looking for the title may walk all of memory: less often.
                None if pool::title_if_there().is_none() => thread::sleep(Duration::from_millis(100)),
                None => thread::sleep(Duration::from_millis(if since.elapsed() < Duration::from_secs(120) { 2 } else { 250 })),
            }
        }
    });
    *lock(&WORKER) = worker.ok();
}

/// Gives the title its runtime back, before this code goes.
pub fn stop() {
    STOP.store(true, Ordering::Release);
    let worker = lock(&WORKER).take();
    if let Some(w) = worker {
        let _ = w.join();
    }
    if restore() {
        // Anyone who read a slot before may still come here, however late.
        stay();
    }
    let until = Instant::now() + Duration::from_secs(3);
    while INSIDE.load(Ordering::SeqCst) > 0 && Instant::now() < until {
        thread::sleep(Duration::from_millis(1));
    }
    lock(&MOD).take();
}

/// Keeps this code in the process for good: something may still come back to
/// it.
#[cfg(windows)]
fn stay() {
    use windows_sys::Win32::System::LibraryLoader as ll;
    let mut module = std::ptr::null_mut();
    // SAFETY: our own address; asks only that its module is kept.
    unsafe { ll::GetModuleHandleExW(ll::GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | ll::GET_MODULE_HANDLE_EX_FLAG_PIN, stay as fn() as *const u16, &mut module) };
}
#[cfg(not(windows))]
fn stay() {}

/// A switch of modes begins, to story mode or to free roam: until
/// [`arrived`] the title reads the saves of the one that comes, and what it
/// saves is not kept.
pub fn leaving(m: &Mod, story: bool) {
    let world = if Who::now().world_free(m) { FREE } else { STORY };
    Who { world, coming: if story { STORY } else { FREE } }.keep();
    LOADS.store(!story, Ordering::Release);
    READY.store(0, Ordering::Release);
}

/// The switch is over: the new world is up (`done`), or the old one still.
pub fn arrived(done: bool) {
    let Who { world, coming } = Who::now();
    if coming != 0 {
        Who { world: if done { coming } else { world }, coming: 0 }.keep();
    }
}

/// `save`: which one free roam starts from; `save new|own`.
pub fn command(m: &Mod, arg: Option<&str>) -> Result<String, String> {
    let file = m.data_dir().join(NEXT_FILE);
    match arg {
        None => Ok(match READY.load(Ordering::Acquire) {
            1 => "free roam started afresh; nothing it saves is kept, and your story's saves are left alone",
            2 => "free roam started from your own save; nothing it saves is kept",
            _ => "free roam hasn't loaded yet",
        }
        .into()),
        // `keep` was "go on with the save it has", before free roam kept none.
        Some("new" | "keep") => {
            if start_from(m).is_none() {
                return Err("this build brings no save to start from".into());
            }
            if file.exists() {
                std::fs::remove_file(&file).map_err(|e| format!("not changed: {e}"))?;
            }
            Ok("free roam starts afresh each time it loads, from the save FasterMP brings".into())
        }
        Some("own") => {
            std::fs::create_dir_all(m.data_dir()).and_then(|()| std::fs::write(&file, "own")).map_err(|e| format!("not changed: {e}"))?;
            Ok("from the next time free roam loads, it starts from a copy of your story; the story itself is left alone".into())
        }
        _ => Err("save [new|own]".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_save_we_bring_is_whole() {
        assert!(whole(BUILT_IN));
        assert!(!whole(&BUILT_IN[..BUILT_IN.len() - 1]), "cut short");
    }

    #[test]
    fn each_mode_sees_only_its_own_saves() {
        let online = [(c"SARC0000", None), (c"SARC0015", None), (OURS, Some(SEEN)), (NOWHERE, None), (c"Player", Some(c"Player"))];
        for (name, seen) in online {
            assert_eq!(listed(name, true), seen, "{name:?} online");
        }
        let story = [(c"SARC0000", Some(c"SARC0000")), (c"SARC0015", Some(SEEN)), (OURS, None), (NOWHERE, None), (c"Player", Some(c"Player"))];
        for (name, seen) in story {
            assert_eq!(listed(name, false), seen, "{name:?} in the story");
        }
        assert!(title_save(c"SARC0003") && !title_save(c"Player") && !title_save(OURS));
    }

    #[test]
    fn free_roam_never_writes_into_the_story() {
        let own = c"SARC0015";
        assert_eq!(written_to(own, false, false, false), own);
        // Free roam's own saves, a switch under way, and a switch to the story
        // that failed (still free roam's world): none is kept.
        for (moving, world, mode) in [(true, true, true), (true, true, false), (true, false, true), (true, false, false), (false, false, true), (false, true, true), (false, true, false)] {
            assert_eq!(written_to(own, moving, world, mode), NOWHERE, "{moving} {world} {mode}");
        }
    }

    #[test]
    fn who_is_up_and_who_comes_fit_one_word() {
        for world in 0..3 {
            for coming in 0..3 {
                let who = Who { world, coming };
                assert_eq!(Who::of(who.word()), who);
            }
        }
    }

    #[test]
    fn every_load_starts_afresh_and_nothing_is_made_on_a_guess() {
        assert_eq!(plan(Some(false), true, "", true), Plan::Make);
        assert_eq!(plan(Some(false), false, "", true), Plan::Own);
        assert_eq!(plan(Some(false), true, "", false), Plan::Own);
        // Made again on every load, whatever is there.
        assert_eq!(plan(Some(true), true, "", true), Plan::Make);
        assert_eq!(plan(Some(true), true, "new", true), Plan::Make);
        assert_eq!(plan(Some(true), false, "", true), Plan::Ours);
        assert_eq!(plan(Some(true), false, "new", true), Plan::Ours);
        assert_eq!(plan(Some(true), true, "new", false), Plan::Ours);
        assert_eq!(plan(Some(true), true, "own", true), Plan::Own);
        assert_eq!(plan(Some(true), false, "own", true), Plan::Ours);
        for next in ["", "new", "own"] {
            assert_eq!(plan(None, true, next, true), Plan::Own);
        }
    }

    #[test]
    fn only_a_whole_save_is_started_from() {
        let mut save = vec![0_u8; HEADER_LEN + 100];
        save[0] = 6;
        save[4] = 100;
        assert!(whole(&save));
        assert!(!whole(&save[..HEADER_LEN + 99]));
        save[0] = 5;
        assert!(!whole(&save));
        assert!(!whole(&[]) && !whole(&save[..3]));
    }

    #[test]
    fn a_list_is_passed_on_under_the_names_the_title_knows() {
        extern "system" fn note(info: *const Info, context: *mut c_void) -> u8 {
            // SAFETY: the test's own list and strings.
            unsafe { (*context.cast::<Vec<String>>()).push(CStr::from_ptr((*info).name).to_str().unwrap().into()) };
            1
        }
        let mut seen: Vec<String> = Vec::new();
        let mut asked = Asked { told: note, context: (&raw mut seen).cast(), name: std::ptr::null(), online: true };
        for name in [c"Player", c"SARC0002", OURS, c"SARC0015"] {
            let info = Info { name: name.as_ptr(), display: name.as_ptr(), blobs: 2, size: 1, modified: 0, needs_sync: false };
            assert_eq!(tell(&info, (&raw mut asked).cast()), 1);
        }
        assert_eq!(seen, ["Player", "SARC0015"]);
    }
}
