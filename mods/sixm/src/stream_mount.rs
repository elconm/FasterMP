//! Textures a server sends take the place of the game's own while you are on it.
//!
//! The files come from [`larp_net::streams`]: whole, matched to their hash and checked by their
//! header, kept in a cache outside the game's folder. This gives the game the ones it has not
//! drawn yet. A texture dictionary is a game file of the same name as one the game holds; the
//! game's streaming slot for that name is pointed at the loose file, which the game then reads
//! when it first asks for the asset. A slot of an asset the game already holds in memory is left
//! alone: it shows the game's own until the game is restarted.
//!
//! The method, the game's calls and where they are come from VISE's `vise-vfs`
//! (github.com/letilav0/VISE, Copyright (c) 2026 letilav0, MIT: `mods/sixm/VISE-LICENSE`), which
//! binds loose files to the game's streaming for 1.0.2.1: `plugins/vise-vfs/src/stream_hook.cpp`'s
//! late replacement. No code of it is copied: only which functions the game has and what they take.
//! Unlike VISE this patches no code of the game, since a file is only ever given after the game
//! has started: it calls five of the game's own functions and its raw streamer, every one compared
//! with its bytes for this build before the first call, and does nothing on a build whose bytes
//! differ. It stands down if VISE's own loader (`vise-vfs.asi`) is in the game.
//!
//! **A file given to the game is never taken away while the game runs, unless the game's own entry
//! is first put back in its slot.** The game may ask for the asset again at any moment (a model it
//! let go of is asked for again), and a slot that names a file that is gone crashes it. Until the
//! entry can be put back and that is checked in the game, a file that was given stays given: it is
//! pinned in the cache (which never removes it) and stays until the game is restarted.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use larp_net::streams::{self, Staged};

/// What the game's raw streamer made of a loose file: its index there, and what the file is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Raw {
    pub(crate) index: u16,
    pub(crate) type_id: u32,
    pub(crate) hash32: u32,
    pub(crate) hash64: u64,
    pub(crate) resource: bool,
}

/// The game's own streaming index of an asset.
pub(crate) type Slot = u32;

/// The game, as the mount needs it. [`live`] is the game's; the tests use their own.
pub(crate) trait Game {
    /// Makes the game's raw streamer know the loose file at `path`.
    fn bind(&mut self, path: &Path) -> Result<Raw, &'static str>;
    /// The slot of the game's own asset of that name and type, if it has one.
    fn slot(&mut self, raw: &Raw) -> Result<Option<Slot>, &'static str>;
    /// Whether the game holds the asset in memory now (true when it cannot tell).
    fn loaded(&mut self, slot: Slot) -> bool;
    /// Points the slot at the loose file.
    fn replace(&mut self, slot: Slot, raw: &Raw) -> Result<(), &'static str>;
    /// Puts the game's own entry back in the slot.
    fn restore(&mut self, slot: Slot) -> Result<(), &'static str>;
}

/// A file ready to give: its name as the game knows it, and where it is.
#[derive(Clone, Debug)]
pub(crate) struct File {
    pub(crate) name: String,
    pub(crate) hash: String,
    pub(crate) path: PathBuf,
}

/// What became of one file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    /// The game's slot now names the file.
    Mounted,
    /// The same file was given before and still is.
    Already,
    /// The game holds that asset in memory: it shows the game's own until the game is restarted.
    Loaded,
    /// A different file of that name was given before: it stays until the game is restarted.
    Differs,
    /// The game has no asset of that name. Only the game's own are replaced.
    NoStock,
    /// The game or the file would not do it.
    Refused(&'static str),
}

impl Outcome {
    /// Words for the log (a line for each file) and, where a player must know, for the console.
    pub(crate) fn words(&self) -> String {
        match self {
            Outcome::Mounted => "in use in place of the game's own".into(),
            Outcome::Already => "already in use".into(),
            Outcome::Loaded => {
                "not used: the game already holds its own, which shows until the game is restarted"
                    .into()
            }
            Outcome::Differs => {
                "not used: another file of that name is in use until the game is restarted".into()
            }
            Outcome::NoStock => "not used: the game has no texture of that name to replace".into(),
            Outcome::Refused(why) => format!("not used: {why}"),
        }
    }

    /// Whether the player should hear of it: something of the server's is not what they see.
    pub(crate) fn says(&self) -> bool {
        !matches!(self, Outcome::Mounted | Outcome::Already)
    }
}

struct Given {
    hash: String,
    slot: Slot,
    server: String,
}

/// What of the servers' files the game has been given, by the name of each.
#[derive(Default)]
pub(crate) struct Mount {
    given: BTreeMap<String, Given>,
}

/// What a leave left in place.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Left {
    /// Slots whose own entry was put back, files let go.
    pub(crate) restored: usize,
    /// Files that stay given until the game is restarted.
    pub(crate) kept: usize,
}

impl Mount {
    /// Gives the game one file of `server`: its slot is pointed at it if the game has an asset of
    /// that name, and does not hold it in memory.
    pub(crate) fn add(&mut self, game: &mut dyn Game, server: &str, file: &File) -> Outcome {
        let key = file.name.to_ascii_lowercase();
        if let Some(g) = self.given.get(&key) {
            return if g.hash == file.hash {
                Outcome::Already
            } else {
                Outcome::Differs
            };
        }
        let raw = match game.bind(&file.path) {
            Ok(raw) => raw,
            Err(why) => return Outcome::Refused(why),
        };
        let slot = match game.slot(&raw) {
            Ok(Some(slot)) => slot,
            Ok(None) => return Outcome::NoStock,
            Err(why) => return Outcome::Refused(why),
        };
        if game.loaded(slot) {
            return Outcome::Loaded;
        }
        // Kept from now in the cache whatever happens to the connection: the game may ask for it.
        streams::pin(&file.hash);
        if let Err(why) = game.replace(slot, &raw) {
            streams::unpin(&file.hash);
            return Outcome::Refused(why);
        }
        self.given.insert(
            key,
            Given {
                hash: file.hash.clone(),
                slot,
                server: server.to_owned(),
            },
        );
        Outcome::Mounted
    }

    /// At the end of a server: each slot is given its own entry back, and only then is its file let
    /// go of (the cache may remove it). A slot the game's entry cannot be put back in keeps its
    /// file, given and kept, until the game is restarted.
    pub(crate) fn leave(&mut self, game: &mut dyn Game) -> Left {
        let mut left = Left {
            restored: 0,
            kept: 0,
        };
        self.given.retain(|_, g| match game.restore(g.slot) {
            Ok(()) => {
                streams::unpin(&g.hash);
                left.restored += 1;
                false
            }
            Err(_) => {
                left.kept += 1;
                true
            }
        });
        left
    }

    /// The servers whose files are in use now, for a notice.
    pub(crate) fn servers(&self) -> Vec<&str> {
        let mut s: Vec<&str> = self.given.values().map(|g| g.server.as_str()).collect();
        s.sort_unstable();
        s.dedup();
        s
    }

    pub(crate) fn len(&self) -> usize {
        self.given.len()
    }
}

/// Makes a file known to the game under its own name, as the game reads a file's name: a link in
/// `dir` to the cached file (a copy where the cache is on another drive).
pub(crate) fn place(dir: &Path, staged: &Staged) -> std::io::Result<File> {
    let name = staged
        .path
        .rsplit('/')
        .next()
        .unwrap_or(&staged.path)
        .to_owned();
    // Only a texture dictionary goes to the game. FasterMP's own sounds are read by FasterMP,
    // never by the game's parsers.
    if larp_net::streams::kind(&staged.path) != Some(larp_net::streams::Kind::Ztd) {
        return Err(std::io::Error::other("only a texture dictionary is given to the game"));
    }
    // The server checked the file, but a server can be modified: the game parses
    // what it is given, so its header is checked again here, on the bytes it will read.
    larp_net::streams::check_file(&staged.path, &staged.file)?;
    let folder = dir.join(&staged.hash);
    let link = folder.join(&name);
    // The path goes to the game as bytes: no longer than the game takes.
    if link.as_os_str().len() > MOST_PATH {
        return Err(std::io::Error::other("the path is too long for the game"));
    }
    if !std::fs::metadata(&link).is_ok_and(|m| m.is_file()) {
        std::fs::create_dir_all(&folder)?;
        if std::fs::hard_link(&staged.file, &link).is_err() {
            std::fs::copy(&staged.file, &link)?;
        }
    }
    Ok(File {
        name,
        hash: staged.hash.clone(),
        path: link,
    })
}

/// The longest path (bytes) given to the game.
const MOST_PATH: usize = 250;

/// Whether a file of this name is among the modules of the game: VISE's loader, which binds the
/// same slots, when it is in the game.
pub(crate) fn stands_down(loaded: impl Fn(&str) -> bool) -> bool {
    loaded("vise-vfs.asi")
}

#[cfg(windows)]
mod live {
    //! The game's own side: its raw streamer and its streaming modules for 1.0.2.1.

    use super::{Game, Raw, Slot};
    use crate::game_notice::{Code, holds};
    use std::ffi::{CString, c_char, c_void};
    use std::path::Path;

    /// `RawStreamer*` (the game's loose-file streamer) lives here, and its vtable.
    const RAW_STREAMER: usize = 0x07BC_7FC0;
    const RAW_VTABLE: usize = 0x0631_CDD0;
    /// The streamer's vtable slots used: byte offset, and where each points.
    const SLOT_ENTRY: (usize, Code) = (
        0x2A8,
        Code {
            rva: 0x13D_EF20,
            bytes: "45 31 C0 41 B9 FF 00 00 00 E9 02 00 00 00",
        },
    );
    const SLOT_HASH32: (usize, Code) = (
        0x2B0,
        Code {
            rva: 0x9E_D480,
            bytes: "56 48 81 EC 30 01 00 00 48 8D 74 24 30 41 B9 00 01 00 00 C7 44 24 20 00",
        },
    );
    const SLOT_HASH64: (usize, Code) = (
        0x2B8,
        Code {
            rva: 0x1FB_F160,
            bytes: "56 48 81 EC 30 01 00 00 48 8D 74 24 30 41 B9 00 01 00 00 C7 44 24 20 00",
        },
    );
    const SLOT_TYPE: (usize, Code) = (
        0x2C0,
        Code {
            rva: 0x2A8_9930,
            bytes: "56 48 81 EC 30 01 00 00 B8 0A 06 00 00 41 89 D0 C4 E2 78 F7 C2 41 81 E0",
        },
    );
    const SLOT_RESOURCE: (usize, Code) = (
        0x308,
        Code {
            rva: 0xF_63B0,
            bytes: "B8 0A 06 00 00 C4 E2 78 F7 C2 81 E2 FF 03 00 00 48 8B 84 C1 A8 25 00 00",
        },
    );
    /// `void* module(type_id)`: the game's streaming module of a file type.
    const MODULE: Code = Code {
        rva: 0x55A_EC90,
        bytes: "81 F9 FF 00 00 00 74 0F 48 63 C1 48 8D 15 ?? ?? ?? ?? 48 8B 04 C2 C3 31 C0 C3",
    };
    /// `str_index* make(base_index, out, local)`.
    const MAKE_INDEX: Code = Code {
        rva: 0x4D9_EDB0,
        bytes: "41 81 E0 FF FF 3F 00 41 81 F8 FF FF 3F 00 74 0E 41 01 C8 48 89 D1 44 89 C2 E9",
    };
    /// `bool loaded(str_index)`.
    const IS_LOADED: Code = Code {
        rva: 0x4E5_1F40,
        bytes: "56 48 83 EC 20 89 CE E8 ?? ?? ?? ?? 81 E6 FF FF FF 0F 81 FE FF FF FF 0F 74 45",
    };
    /// `void set_handle(str_index*, raw_handle)`.
    const SET_HANDLE: Code = Code {
        rva: 0x556_1790,
        bytes: "56 57 48 83 EC 28 48 89 CF 8B 09 89 D6 E8 ?? ?? ?? ?? 84 C0 75 25 B8 FF FF FF 0F",
    };
    /// `void set_resource(str_index, is_resource)`.
    const SET_RESOURCE: Code = Code {
        rva: 0x55A_EC40,
        bytes: "81 E1 FF FF FF 0F B8 FF FF FF FF 81 F9 FF FF FF 0F 0F 45 C1 B9 01 00 00 00",
    };

    /// A streaming module's base index, and its vtable's "name by hash64?" and "find slot".
    const MODULE_BASE: usize = 0x08;
    const MODULE_FIND: usize = 0x10;
    const MODULE_HASH64: usize = 0xC8;
    const NO_ENTRY: u16 = 0xFFFF;
    const NO_TYPE: u32 = 0xFF;
    const NO_SLOT: u32 = 0x3F_FFFF;
    const NO_INDEX: u32 = 0xFFFF_FFFF;
    /// The title's code is in this part of its image: nothing the game's tables point at outside it is called.
    const TEXT: std::ops::Range<usize> = 0x1000..0x1000 + 0x5F3_F966;

    #[repr(C)]
    struct Key {
        kind: u32,
        pad: u32,
        hash: u64,
    }

    pub(super) struct Live {
        base: usize,
        raw: usize,
    }

    fn read<T: Copy>(at: usize) -> Option<T> {
        // SAFETY: only after `readable`.
        crate::pool::readable(at, std::mem::size_of::<T>())
            .then(|| unsafe { (at as *const T).read_unaligned() })
    }

    /// The game's raw streamer, if this is the build the addresses are for.
    pub(super) fn open() -> Result<Live, &'static str> {
        let base = crate::pool::title().ok_or("the game's image was not found")?;
        let all = [
            &SLOT_ENTRY.1,
            &SLOT_HASH32.1,
            &SLOT_HASH64.1,
            &SLOT_TYPE.1,
            &SLOT_RESOURCE.1,
            &MODULE,
            &MAKE_INDEX,
            &IS_LOADED,
            &SET_HANDLE,
            &SET_RESOURCE,
        ];
        if !all.into_iter().all(holds) {
            return Err("this build of the game is not the one the addresses are for");
        }
        let raw: usize = read(base + RAW_STREAMER)
            .filter(|&r| r != 0)
            .ok_or("the game's raw streamer is not up yet")?;
        if read::<usize>(raw) != Some(base + RAW_VTABLE) {
            return Err("the game's raw streamer is not the one expected");
        }
        for (offset, code) in [
            &SLOT_ENTRY,
            &SLOT_HASH32,
            &SLOT_HASH64,
            &SLOT_TYPE,
            &SLOT_RESOURCE,
        ] {
            if read::<usize>(base + RAW_VTABLE + offset) != Some(base + code.rva) {
                return Err("the game's raw streamer calls are not where they are expected");
            }
        }
        Ok(Live { base, raw })
    }

    impl Live {
        fn code(&self, rva: usize) -> usize {
            self.base + rva
        }
    }

    impl Game for Live {
        fn bind(&mut self, path: &Path) -> Result<Raw, &'static str> {
            let text = path.to_str().ok_or("the path is not text")?;
            let name = CString::new(text).map_err(|_| "the path has a NUL")?;
            // SAFETY: each function was compared with its bytes for this build, and the streamer's
            // vtable was checked to name them; the streamer is the game's own, used on its thread.
            unsafe {
                let entry: extern "system" fn(*mut c_void, *const c_char) -> u16 =
                    std::mem::transmute(self.code(SLOT_ENTRY.1.rva));
                let hash32: extern "system" fn(*mut c_void, u32) -> u32 =
                    std::mem::transmute(self.code(SLOT_HASH32.1.rva));
                let hash64: extern "system" fn(*mut c_void, u32) -> u64 =
                    std::mem::transmute(self.code(SLOT_HASH64.1.rva));
                let kind: extern "system" fn(*mut c_void, u32) -> u32 =
                    std::mem::transmute(self.code(SLOT_TYPE.1.rva));
                let resource: extern "system" fn(*mut c_void, u32) -> u8 =
                    std::mem::transmute(self.code(SLOT_RESOURCE.1.rva));
                let raw = self.raw as *mut c_void;
                let index = entry(raw, name.as_ptr());
                if index == NO_ENTRY {
                    return Err("the game would not take the file");
                }
                let type_id = kind(raw, u32::from(index));
                if type_id >= NO_TYPE {
                    return Err("the game does not know its type");
                }
                let (h32, h64) = (hash32(raw, u32::from(index)), hash64(raw, u32::from(index)));
                if h32 == 0 && h64 == 0 {
                    return Err("the game found no name in it");
                }
                Ok(Raw {
                    index,
                    type_id,
                    hash32: h32,
                    hash64: h64,
                    resource: resource(raw, u32::from(index)) != 0,
                })
            }
        }

        fn slot(&mut self, raw: &Raw) -> Result<Option<Slot>, &'static str> {
            // SAFETY: as above; the module object and its vtable are the game's, and the two
            // functions read from the vtable are inside the title's code.
            unsafe {
                let module: extern "system" fn(u32) -> *mut c_void =
                    std::mem::transmute(self.code(MODULE.rva));
                let make: extern "system" fn(u32, *mut u32, u32) -> *mut u32 =
                    std::mem::transmute(self.code(MAKE_INDEX.rva));
                let module = module(raw.type_id) as usize;
                if module == 0 {
                    return Err("the game has no streaming module for its type");
                }
                let vtable: usize = read(module)
                    .filter(|&v| v != 0)
                    .ok_or("the game's streaming module is not readable")?;
                let base_index: u32 = read(module + MODULE_BASE)
                    .ok_or("the game's streaming module is not readable")?;
                let inside = |p: usize| {
                    p.checked_sub(self.base)
                        .is_some_and(|rva| TEXT.contains(&rva))
                };
                let hash64_fn: usize = read(vtable + MODULE_HASH64)
                    .filter(|&p| inside(p))
                    .ok_or("the game's streaming module is not as expected")?;
                let find_fn: usize = read(vtable + MODULE_FIND)
                    .filter(|&p| inside(p))
                    .ok_or("the game's streaming module is not as expected")?;
                let uses64: extern "system" fn(*mut c_void) -> u8 = std::mem::transmute(hash64_fn);
                let find: extern "system" fn(*mut c_void, *mut u32, *const Key) -> () =
                    std::mem::transmute(find_fn);
                let key = if uses64(module as *mut c_void) != 0 {
                    Key {
                        kind: 4,
                        pad: 0,
                        hash: raw.hash64,
                    }
                } else {
                    Key {
                        kind: 3,
                        pad: 0,
                        hash: u64::from(raw.hash32),
                    }
                };
                let mut local = NO_SLOT;
                find(module as *mut c_void, &mut local, &key);
                if local == NO_SLOT {
                    return Ok(None);
                }
                let mut index = NO_INDEX;
                make(base_index, &mut index, local);
                if index == NO_INDEX {
                    return Err("the game gave no index for the asset");
                }
                Ok(Some(index))
            }
        }

        fn loaded(&mut self, slot: Slot) -> bool {
            // SAFETY: as above. Anything but a plain no is a yes.
            unsafe {
                let is_loaded: extern "system" fn(u32) -> u8 =
                    std::mem::transmute(self.code(IS_LOADED.rva));
                is_loaded(slot) != 0
            }
        }

        fn replace(&mut self, slot: Slot, raw: &Raw) -> Result<(), &'static str> {
            // SAFETY: as above.
            unsafe {
                let set: extern "system" fn(*mut u32, u32) =
                    std::mem::transmute(self.code(SET_HANDLE.rva));
                let flag: extern "system" fn(u32, u8) =
                    std::mem::transmute(self.code(SET_RESOURCE.rva));
                let mut index = slot;
                set(&mut index, u32::from(raw.index));
                flag(slot, u8::from(raw.resource));
            }
            Ok(())
        }

        fn restore(&mut self, _slot: Slot) -> Result<(), &'static str> {
            // The game's own entry of a slot is not read before it is replaced, so it cannot be put
            // back. A file given stays given until the game is restarted (the rule above) until this
            // is built and shown in the game.
            Err("the game's own entry cannot be put back yet")
        }
    }

    /// Whether a module of this name is in the game.
    pub(super) fn module_loaded(name: &str) -> bool {
        use windows_sys::Win32::System::LibraryLoader::GetModuleHandleA;
        let Ok(name) = CString::new(name) else {
            return false;
        };
        // SAFETY: looks a loaded module up by name.
        unsafe { GetModuleHandleA(name.as_ptr().cast()) != std::ptr::null_mut() }
    }
}

/// What the mount knows between ticks.
#[derive(Default)]
struct State {
    mount: Mount,
    #[cfg(windows)]
    game: Option<Result<live::Live, String>>,
    /// Said once: why files are not given to the game on this machine.
    said_unsupported: bool,
    /// The files are linked here; cleared at the first use, when no game of ours holds any.
    cleaned: bool,
}

static STATE: std::sync::Mutex<Option<State>> = std::sync::Mutex::new(None);

fn state() -> std::sync::MutexGuard<'static, Option<State>> {
    let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
    s.get_or_insert_with(State::default);
    s
}

/// Where files are linked for the game: beside the cache, never in the game's folder.
fn mount_dir(m: &larp_mod_api::Mod) -> PathBuf {
    m.data_dir().join("stream-mount")
}

/// Each tick of the game while connected: the files that finished downloading are given to the game.
pub(crate) fn tick(m: &larp_mod_api::Mod, downloads: &larp_net::streams::Downloads, server: &str) {
    let staged = downloads.take_staged();
    if staged.is_empty() {
        return;
    }
    // Sounds go to the resources' scripts, never to the game.
    let (sounds, staged) = crate::stream_sounds::split(staged);
    crate::stream_sounds::take(m, sounds);
    if staged.is_empty() {
        return;
    }
    give(m, server, staged);
}

#[cfg(windows)]
fn give(m: &larp_mod_api::Mod, server: &str, staged: Vec<Staged>) {
    let mut guard = state();
    let st = guard.as_mut().expect("state");
    if st.mount.len() == 0 && !st.cleaned {
        // Nothing of ours is in this game yet: what an earlier game left is of no use.
        let _ = std::fs::remove_dir_all(mount_dir(m));
        st.cleaned = true;
    }
    let game = st.game.get_or_insert_with(|| {
        if stands_down(live::module_loaded) {
            Err("VISE's own loader (vise-vfs.asi) is in the game and binds the same files: this stands down".to_owned())
        } else {
            live::open().map_err(str::to_owned)
        }
    });
    let game = match game {
        Ok(game) => game,
        Err(why) => {
            if !st.said_unsupported {
                st.said_unsupported = true;
                m.log(&format!(
                    "stream: files of {server} are kept, not given to the game: {why}"
                ));
                crate::console::line_from(
                    m,
                    "streams",
                    "These files are not used on this game",
                    larp_mod_api::Tone::Value,
                );
            }
            return;
        }
    };
    let dir = mount_dir(m);
    for s in &staged {
        let outcome = match place(&dir, s) {
            Ok(file) => st.mount.add(game, server, &file),
            Err(_) => Outcome::Refused("the file could not be made known to the game"),
        };
        // A line for each file and its server, so a crash can be traced to what was given.
        m.log(&format!(
            "stream: {server} {}/{} {}",
            s.resource,
            s.path,
            outcome.words()
        ));
        if outcome.says() {
            let text = format!("{}/{}: {}", s.resource, s.path, outcome.words());
            crate::console::line_from(m, "streams", &text, larp_mod_api::Tone::Value);
        }
    }
}

#[cfg(not(windows))]
fn give(m: &larp_mod_api::Mod, server: &str, staged: Vec<Staged>) {
    m.log(&format!(
        "stream: {} files of {server} are kept, not given to the game: not Windows",
        staged.len()
    ));
}

/// The end of a server: what can be put back is, and the player is told what stays.
pub(crate) fn left(m: &larp_mod_api::Mod) {
    crate::stream_sounds::left();
    #[cfg(windows)]
    {
        let mut guard = state();
        let st = guard.as_mut().expect("state");
        if st.mount.len() == 0 {
            return;
        }
        let Some(Ok(game)) = st.game.as_mut() else {
            return;
        };
        let left = st.mount.leave(game);
        let stay = st.mount.servers().join(", ");
        m.log(&format!("stream: left a server: {} slots given back their own, {} files stay in use until the game is restarted ({stay})", left.restored, left.kept));
        if left.kept > 0 {
            let text = "Textures that server sent stay in place until you restart the game";
            crate::console::line_from(m, "streams", text, larp_mod_api::Tone::Value);
            crate::ui::notify(m, text, 6000);
        }
    }
    #[cfg(not(windows))]
    let _ = m;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{BTreeMap, BTreeSet};

    /// A game of a few textures, written down: what it was asked and what it holds.
    #[derive(Default)]
    struct Fake {
        /// Texture names the game has, and the slot of each.
        stock: BTreeMap<String, Slot>,
        held: BTreeSet<Slot>,
        /// Which file each slot names now.
        names: BTreeMap<Slot, String>,
        /// Slots whose own entry can be put back.
        restores: bool,
        bound: Vec<PathBuf>,
        pinned_when_restored: Vec<(Slot, bool)>,
        hashes: BTreeMap<Slot, String>,
        refuse_binding: bool,
    }
    impl Fake {
        fn with(names: &[(&str, Slot)]) -> Fake {
            Fake {
                stock: names.iter().map(|(n, s)| (n.to_string(), *s)).collect(),
                restores: true,
                ..Default::default()
            }
        }
    }
    impl Game for Fake {
        fn bind(&mut self, path: &Path) -> Result<Raw, &'static str> {
            if self.refuse_binding {
                return Err("the game would not take the file");
            }
            self.bound.push(path.to_owned());
            let stem = path.file_stem().unwrap().to_str().unwrap().to_owned();
            Ok(Raw {
                index: self.bound.len() as u16,
                type_id: 7,
                hash32: stem.len() as u32 + 1,
                hash64: 0,
                resource: true,
            })
        }
        fn slot(&mut self, raw: &Raw) -> Result<Option<Slot>, &'static str> {
            let path = self.bound[raw.index as usize - 1].clone();
            let stem = path.file_stem().unwrap().to_str().unwrap().to_owned();
            Ok(self.stock.get(&stem).copied())
        }
        fn loaded(&mut self, slot: Slot) -> bool {
            self.held.contains(&slot)
        }
        fn replace(&mut self, slot: Slot, raw: &Raw) -> Result<(), &'static str> {
            self.names.insert(slot, format!("loose {}", raw.index));
            Ok(())
        }
        fn restore(&mut self, slot: Slot) -> Result<(), &'static str> {
            if !self.restores {
                return Err("cannot");
            }
            // The file is still in the cache's keeping at this moment: let go of after.
            let hash = self.hashes.get(&slot).cloned().unwrap_or_default();
            self.pinned_when_restored
                .push((slot, streams::pinned(&hash)));
            self.names.remove(&slot);
            Ok(())
        }
    }

    fn file(name: &str, byte: char) -> File {
        File {
            name: name.into(),
            hash: byte.to_string().repeat(64),
            path: PathBuf::from(format!("mount/{byte}/{name}")),
        }
    }

    #[test]
    fn a_file_replaces_the_games_own_texture_of_that_name() {
        let mut game = Fake::with(&[("blips", 10), ("liveries", 11)]);
        let mut mount = Mount::default();
        assert_eq!(
            mount.add(&mut game, "A", &file("blips.ztd", 'a')),
            Outcome::Mounted
        );
        assert_eq!(game.names.get(&10).map(String::as_str), Some("loose 1"));
        assert_eq!(game.names.get(&11), None, "only the slot of that name");
        assert_eq!(mount.len(), 1);
        streams::unpin(&"a".repeat(64));
    }

    #[test]
    fn only_a_name_the_game_has_is_replaced() {
        let mut game = Fake::with(&[("blips", 10)]);
        let mut mount = Mount::default();
        assert_eq!(
            mount.add(&mut game, "A", &file("mine.ztd", 'b')),
            Outcome::NoStock,
            "a new name is not made here"
        );
        assert!(game.names.is_empty());
        assert!(!streams::pinned(&"b".repeat(64)));
        assert_eq!(mount.len(), 0);
    }

    #[test]
    fn a_texture_the_game_already_holds_is_left_alone() {
        let mut game = Fake::with(&[("blips", 10)]);
        game.held.insert(10);
        let mut mount = Mount::default();
        assert_eq!(
            mount.add(&mut game, "A", &file("blips.ztd", 'c')),
            Outcome::Loaded
        );
        assert!(game.names.is_empty(), "never swapped once it is loaded");
        assert!(!streams::pinned(&"c".repeat(64)));
        // Said to the player, who sees the game's own until a restart.
        assert!(Outcome::Loaded.says() && Outcome::Differs.says() && Outcome::NoStock.says());
        assert!(!Outcome::Mounted.says() && !Outcome::Already.says());
    }

    #[test]
    fn a_refusal_by_the_game_leaves_nothing_given() {
        let mut game = Fake::with(&[("blips", 10)]);
        game.refuse_binding = true;
        let mut mount = Mount::default();
        assert_eq!(
            mount.add(&mut game, "A", &file("blips.ztd", 'd')),
            Outcome::Refused("the game would not take the file")
        );
        assert!(game.names.is_empty() && mount.len() == 0 && !streams::pinned(&"d".repeat(64)));
    }

    #[test]
    fn a_name_in_use_is_not_swapped_for_another_file() {
        let mut game = Fake::with(&[("blips", 10)]);
        let mut mount = Mount::default();
        assert_eq!(
            mount.add(&mut game, "A", &file("blips.ztd", 'e')),
            Outcome::Mounted
        );
        assert_eq!(
            mount.add(&mut game, "A", &file("BLIPS.ztd", 'e')),
            Outcome::Already,
            "the same file, whatever the case"
        );
        assert_eq!(
            mount.add(&mut game, "B", &file("blips.ztd", 'f')),
            Outcome::Differs,
            "another server's file of that name waits for a restart"
        );
        assert_eq!(game.names.len(), 1);
        assert_eq!(
            game.bound.len(),
            1,
            "the second was not even shown to the game"
        );
        assert!(streams::pinned(&"e".repeat(64)) && !streams::pinned(&"f".repeat(64)));
        streams::unpin(&"e".repeat(64));
    }

    #[test]
    fn a_leave_puts_the_games_own_back_before_the_file_is_let_go() {
        let mut game = Fake::with(&[("blips", 10), ("liveries", 11)]);
        let mut mount = Mount::default();
        let (a, b) = (file("blips.ztd", 'g'), file("liveries.ztd", 'h'));
        game.hashes.insert(10, a.hash.clone());
        game.hashes.insert(11, b.hash.clone());
        assert_eq!(mount.add(&mut game, "A", &a), Outcome::Mounted);
        assert_eq!(mount.add(&mut game, "A", &b), Outcome::Mounted);
        assert_eq!(mount.servers(), ["A"]);
        let left = mount.leave(&mut game);
        assert_eq!(
            left,
            Left {
                restored: 2,
                kept: 0
            }
        );
        // At the moment each slot was given its own entry back, its file was still held.
        assert_eq!(game.pinned_when_restored, [(10, true), (11, true)]);
        assert!(game.names.is_empty(), "no slot names a loose file any more");
        assert!(
            !streams::pinned(&a.hash) && !streams::pinned(&b.hash),
            "now the cache may remove them"
        );
        assert_eq!(mount.len(), 0);
    }

    #[test]
    fn when_the_games_own_cannot_be_put_back_the_file_stays_given_and_kept() {
        let mut game = Fake::with(&[("blips", 10)]);
        game.restores = false;
        let mut mount = Mount::default();
        let a = file("blips.ztd", 'i');
        assert_eq!(mount.add(&mut game, "A", &a), Outcome::Mounted);
        let left = mount.leave(&mut game);
        assert_eq!(
            left,
            Left {
                restored: 0,
                kept: 1
            }
        );
        assert!(
            streams::pinned(&a.hash),
            "the cache never removes a file the game may ask for"
        );
        assert_eq!(
            game.names.get(&10).map(String::as_str),
            Some("loose 1"),
            "the slot is not left naming a file that is gone"
        );
        // Another server with the same name waits for a restart; its own are given.
        game.stock.insert("signs".into(), 12);
        assert_eq!(
            mount.add(&mut game, "B", &file("blips.ztd", 'j')),
            Outcome::Differs
        );
        assert_eq!(
            mount.add(&mut game, "B", &file("signs.ztd", 'k')),
            Outcome::Mounted
        );
        assert_eq!(mount.servers(), ["A", "B"]);
        streams::unpin(&a.hash);
        streams::unpin(&"k".repeat(64));
    }

    #[test]
    fn what_one_server_gave_is_never_seen_as_the_next_servers() {
        let mut game = Fake::with(&[("blips", 10), ("signs", 12)]);
        let mut mount = Mount::default();
        let a = file("blips.ztd", 'l');
        game.hashes.insert(10, a.hash.clone());
        assert_eq!(mount.add(&mut game, "A", &a), Outcome::Mounted);
        assert_eq!(mount.leave(&mut game).restored, 1);
        // B gives a different blips: nothing of A's is in the way.
        let b = file("blips.ztd", 'm');
        assert_eq!(mount.add(&mut game, "B", &b), Outcome::Mounted);
        assert_eq!(mount.servers(), ["B"]);
        game.hashes.insert(10, b.hash.clone());
        assert_eq!(mount.leave(&mut game).restored, 1);
        assert_eq!(
            mount.leave(&mut game),
            Left {
                restored: 0,
                kept: 0
            },
            "a second leave has nothing to do"
        );
    }

    #[test]
    fn a_game_with_vises_own_loader_is_left_to_it() {
        assert!(stands_down(|name| name == "vise-vfs.asi"));
        assert!(!stands_down(|name| name == "vise-luau.asi"));
        assert!(!stands_down(|_| false));
    }

    #[test]
    fn a_file_is_linked_under_the_name_the_game_reads() {
        let dir = std::env::temp_dir().join(format!("sixm-stream-mount-{}", std::process::id()));
        let cache = dir.join("cache");
        std::fs::create_dir_all(&cache).unwrap();
        let hash = "9".repeat(64);
        // A texture dictionary header whose sections add up to the file.
        let mut texture = b"RSC8".to_vec();
        for word in [0x1F03u32, 0x1_0000, 0x1_0003] {
            texture.extend(word.to_le_bytes());
        }
        texture.resize(16 + 0x2_0000, 0);
        std::fs::write(cache.join(&hash), &texture).unwrap();
        let staged = Staged {
            resource: "paint".into(),
            path: "liveries/Police.ztd".into(),
            hash: hash.clone(),
            file: cache.join(&hash),
        };
        let file = place(&dir.join("mount"), &staged).unwrap();
        assert_eq!(file.name, "Police.ztd");
        assert_eq!(file.path, dir.join("mount").join(&hash).join("Police.ztd"));
        assert_eq!(std::fs::read(&file.path).unwrap(), texture);
        // Again: the same, with nothing made twice.
        assert_eq!(place(&dir.join("mount"), &staged).unwrap().path, file.path);
        // A path the game cannot take is refused before it reaches it.
        let long = dir.join("x".repeat(260));
        assert!(place(&long, &staged).is_err());
        // Bytes that are not what the name says are never handed to the game,
        // whatever the server said of them.
        let bad = "8".repeat(64);
        std::fs::write(cache.join(&bad), b"not a texture").unwrap();
        let wrong = Staged { hash: bad.clone(), file: cache.join(&bad), ..staged.clone() };
        assert!(place(&dir.join("mount"), &wrong).is_err());
        assert!(!dir.join("mount").join(&bad).exists());
        // Nothing but a texture dictionary reaches the game's parsers: not a sound, nor a model file.
        for path in ["kiosk.s6mo", "music/intro.opus"] {
            let ours = Staged { path: path.into(), ..staged.clone() };
            assert!(place(&dir.join("mount"), &ours).is_err(), "{path}");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_words_for_each_outcome_say_what_the_player_sees() {
        assert!(
            Outcome::Loaded
                .words()
                .contains("until the game is restarted")
        );
        assert!(
            Outcome::Differs
                .words()
                .contains("until the game is restarted")
        );
        assert!(Outcome::NoStock.words().contains("no texture of that name"));
        assert!(Outcome::Refused("because").words().ends_with("because"));
    }
}
