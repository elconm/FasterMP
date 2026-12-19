//! Everyone the game has made, read from its own ped pool.
//!
//! The searches by place (`GET_CLOSEST_PED`, `GET_CLOSEST_VEHICLE`) leave
//! most of the traffic out: the vehicle one passes only a few population
//! types and refuses cars by who sits in them (title+0x4AAD3A0).
//!
//! The addresses are one build's. They are used only where the title's code
//! at them is the code they were read from.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use larp_mod_api::Guid;

const LOCK: (usize, [u8; 8]) = (0x4B40, [0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x55, 0x53]);
const UNLOCK: (usize, [u8; 8]) = (0x4D9_DAB0, [0x48, 0x8B, 0x01, 0xFF, 0x49, 0x10, 0x75, 0x2A]);
/// `(object, out guid, 2)`: the script guid of an entity.
const GUID_OF: (usize, [u8; 8]) = (0x1FB_BAC0, [0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x20, 0xC5]);
const NATIVE_LOCK: usize = 0xAAD_44E0;
/// Entity pools by the pool bits of a handle; 3 holds the peds.
const POOLS: usize = 0xABB_E7C0;
const PEDS: usize = 3;
const VEHICLES: usize = 2;
const MOST: usize = 4096;

#[repr(C)]
struct Region {
    base: usize,
    allocation: usize,
    allocation_protect: u32,
    partition: u16,
    size: usize,
    state: u32,
    protect: u32,
    kind: u32,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn VirtualQuery(at: *const u8, info: *mut [usize; 6], size: usize) -> usize;
    fn ReadProcessMemory(process: isize, at: *const u8, to: *mut u8, size: usize, got: *mut usize) -> i32;
    fn GetModuleHandleA(name: *const u8) -> usize;
}

/// Copies `to.len()` bytes from `at`, if all can be read. Asking about one
/// address with `VirtualQuery` walks every page of the region it is in:
/// milliseconds in the title's heaps, and a game stood still in one for 30 s
/// until its own watchdog ended it (2026-12-12).
pub(crate) fn copy(at: usize, to: &mut [u8]) -> bool {
    let mut got = 0;
    // SAFETY: into our own buffer; from ourselves (-1), where a bad address
    // fails the call.
    at > 0x1_0000 && unsafe { ReadProcessMemory(-1, at as *const u8, to.as_mut_ptr(), to.len(), &mut got) } != 0 && got == to.len()
}

fn query(at: usize) -> Option<Region> {
    // SAFETY: an all-zero Region is a value; the call only fills it.
    let mut r: Region = unsafe { std::mem::zeroed() };
    // SAFETY: VirtualQuery reads no memory at `at`.
    let n = unsafe { VirtualQuery(at as *const u8, (&raw mut r).cast(), size_of::<Region>()) };
    (n != 0).then_some(r)
}

fn holds(at: usize, code: &[u8; 8]) -> bool {
    let mut there = [0; 8];
    copy(at, &mut there) && there == *code
}

/// Where the title is: only ever set to one that was found.
static BASE: OnceLock<usize> = OnceLock::new();

/// Memory was looked through for [`title`] once. It isn't again: that takes
/// long, and a build these addresses aren't for doesn't become one.
static LOOKED: AtomicBool = AtomicBool::new(false);

/// Where the title is mapped, if it is the build these addresses are for.
/// Looks through memory the first time only; after that a title not found yet
/// is one that comes under larp's name, or that [`title_if_there`] finds.
pub(crate) fn title() -> Option<usize> {
    title_at_hand().or_else(|| if LOOKED.swap(true, Relaxed) { None } else { title_if_there() })
}

/// [`title`] for where it may not be mapped yet, as when this mod loads: looks
/// through memory each time, until it is found.
pub(crate) fn title_if_there() -> Option<usize> {
    kept(&BASE, find_title)
}

/// [`title_if_there`] that gives up between regions once `stop` is set (a search off the game's
/// threads that an unload must not wait out). Stopped: None, though the title may be there.
pub(crate) fn title_unless_stopped(stop: &AtomicBool) -> Option<usize> {
    kept(&BASE, || find_title_until(stop))
}

/// [`title`] for ticks: one found before, or under larp's name for it. Never
/// looks through memory.
pub(crate) fn title_at_hand() -> Option<usize> {
    kept(&BASE, named)
}

/// What `slot` has, or what `look` finds now, which is kept. That nothing was
/// found is not: it may be there the next time.
fn kept(slot: &OnceLock<usize>, look: impl FnOnce() -> Option<usize>) -> Option<usize> {
    slot.get().copied().or_else(|| look().map(|found| *slot.get_or_init(|| found)))
}

fn is_title(base: usize) -> bool {
    [LOCK, UNLOCK, GUID_OF].iter().all(|(rva, code)| holds(base + rva, code))
}

/// The title under the name larp and its forks give it.
fn named() -> Option<usize> {
    // SAFETY: looks a loaded module up by name.
    let base = unsafe { GetModuleHandleA(c"larp-image-b99f876b74d4a77f.dll".as_ptr().cast()) };
    (base != 0 && is_title(base)).then_some(base)
}

/// Walks all of memory where the title has another name: not for ticks.
fn find_title() -> Option<usize> {
    find_title_until(&AtomicBool::new(false))
}

fn find_title_until(stop: &AtomicBool) -> Option<usize> {
    if let Some(base) = named() { return Some(base); }
    // Under another name, or mapped by hand.
    let mut at = 0x1_0000;
    let mut last = 0;
    while let Some(r) = query(at) {
        if stop.load(Relaxed) {
            return None;
        }
        if r.state != 0x1_0000 && r.allocation != last {
            last = r.allocation;
            if is_title(last) {
                return Some(last);
            }
        }
        at = r.base.checked_add(r.size)?;
    }
    None
}

/// A ped's skeleton (its vtable+A8h).
const SKELETON: (usize, [u8; 8]) = (0x4E2_58A0, [0x56, 0x48, 0x83, 0xEC, 0x20, 0x48, 0x89, 0xCE]);

/// Runs `f` on the skeleton of `ped`, under the lock natives take.
pub fn with_skeleton<T>(ped: Guid, f: impl FnOnce(usize) -> T) -> Option<T> {
    let base = title()?;
    if !holds(base + SKELETON.0, &SKELETON.1) {
        return None;
    }
    // SAFETY: the code at the functions is this build's; the pool is walked
    // under the lock natives take, and bounded.
    unsafe {
        let lock: extern "system" fn(usize) = std::mem::transmute(base + LOCK.0);
        let unlock: extern "system" fn(usize) = std::mem::transmute(base + UNLOCK.0);
        let guid_of: extern "system" fn(usize, *mut u64, u32) = std::mem::transmute(base + GUID_OF.0);
        let skeleton: extern "system" fn(usize) -> usize = std::mem::transmute(base + SKELETON.0);
        lock(base + NATIVE_LOCK);
        let mut found = None;
        let pool = *((base + POOLS + PEDS * 8) as *const usize);
        if pool != 0 {
            let items = *(pool as *const usize);
            let size = *((pool + 8) as *const u32) as usize;
            let capacity = (*((pool + 12) as *const u32) as usize).min(MOST);
            let flags = *((pool + 40) as *const *const u32);
            let mask = *((pool + 48) as *const u32);
            for i in 0..capacity {
                if *flags.add(i) & mask != mask {
                    continue;
                }
                let mut guid = [0u64; 2];
                guid_of(items + i * size, guid.as_mut_ptr(), 2);
                if guid[0] == ped.low && guid[1] == ped.high {
                    let s = skeleton(items + i * size);
                    if s != 0 {
                        found = Some(s);
                    }
                    break;
                }
            }
        }
        let out = found.map(f);
        unlock(base + NATIVE_LOCK);
        out
    }
}

#[link(name = "kernel32")]
unsafe extern "system" {
    pub(crate) fn VirtualAlloc(at: *const std::ffi::c_void, len: usize, kind: u32, protect: u32) -> *mut u8;
    fn VirtualProtect(at: *const u8, len: usize, protect: u32, old: *mut u32) -> i32;
    fn FlushInstructionCache(process: isize, at: *const u8, len: usize) -> i32;
    fn CreateToolhelp32Snapshot(flags: u32, process: u32) -> isize;
    fn Thread32First(snap: isize, e: *mut [u32; 7]) -> i32;
    fn Thread32Next(snap: isize, e: *mut [u32; 7]) -> i32;
    fn OpenThread(access: u32, inherit: i32, id: u32) -> isize;
    fn SuspendThread(t: isize) -> u32;
    fn ResumeThread(t: isize) -> u32;
    fn CloseHandle(h: isize) -> i32;
    fn GetCurrentThreadId() -> u32;
    fn GetCurrentProcessId() -> u32;
}

/// Writes the title's code at `at` with every other thread stopped.
pub(crate) fn patch(at: usize, code: &[u8]) {
    patch_many(&[(at, code)]);
}

/// Writes several places of the title's code with every other thread
/// stopped once for all of them.
pub(crate) fn patch_many(edits: &[(usize, &[u8])]) {
    let mut held = Vec::with_capacity(512);
    // SAFETY: every thread suspended here is resumed below; nothing between
    // allocates or locks. `at` is code of the title's the caller compared.
    unsafe {
        let snap = CreateToolhelp32Snapshot(4, 0);
        let mut e = [0u32; 7];
        e[0] = size_of_val(&e) as u32;
        let mut more = Thread32First(snap, &mut e);
        while more != 0 && held.len() < 512 {
            // THREADENTRY32: the thread's id at +8, its process's at +12.
            if e[3] == GetCurrentProcessId() && e[2] != GetCurrentThreadId() {
                let t = OpenThread(2, 0, e[2]);
                if t != 0 {
                    SuspendThread(t);
                    held.push(t);
                }
            }
            more = Thread32Next(snap, &mut e);
        }
        CloseHandle(snap);
        for &(at, code) in edits {
            let mut old = 0;
            if VirtualProtect(at as *const u8, code.len(), 0x40, &mut old) != 0 {
                std::ptr::copy_nonoverlapping(code.as_ptr(), at as *mut u8, code.len());
                VirtualProtect(at as *const u8, code.len(), old, &mut old);
                FlushInstructionCache(-1, at as *const u8, code.len());
            }
        }
        for t in held {
            ResumeThread(t);
            CloseHandle(t);
        }
    }
}

/// Every ped there is; `None` on a build this does not know.
pub fn peds() -> Option<Vec<Guid>> {
    all(PEDS,false)
}

/// Every vehicle there is, likewise.
pub fn vehicles() -> Option<Vec<Guid>> {
    all(VEHICLES,false)
}

/// Unlike the best-effort traffic list, a binding snapshot must never silently
/// turn an unavailable/truncated pool or unreadable handle into a missing car.
pub fn ped_snapshot() -> Option<Vec<Guid>> { all(PEDS,true) }

pub fn vehicle_snapshot() -> Option<Vec<Guid>> { all(VEHICLES,true) }

fn all(which: usize, strict: bool) -> Option<Vec<Guid>> {
    let base = title()?;
    let mut found = Vec::new();
    let mut complete=false;
    // SAFETY: the code at the three functions is this build's; the pool's
    // layout is read under the lock natives take, and bounded.
    unsafe {
        let lock: extern "system" fn(usize) = std::mem::transmute(base + LOCK.0);
        let unlock: extern "system" fn(usize) = std::mem::transmute(base + UNLOCK.0);
        let guid_of: extern "system" fn(usize, *mut u64, u32) = std::mem::transmute(base + GUID_OF.0);
        lock(base + NATIVE_LOCK);
        let pool = *((base + POOLS + which * 8) as *const usize);
        if pool != 0 {
            let items = *(pool as *const usize);
            let size = *((pool + 8) as *const u32) as usize;
            let raw_capacity = *((pool + 12) as *const u32) as usize;
            let capacity = raw_capacity.min(MOST);
            let flags = *((pool + 40) as *const *const u32);
            let mask = *((pool + 48) as *const u32);
            complete=raw_capacity<=MOST && size>0 && items!=0 && !flags.is_null() && mask!=0;
            let scan = if strict && !complete { 0 } else { capacity };
            for i in 0..scan {
                if *flags.add(i) & mask != mask {
                    continue;
                }
                let mut guid = [0u64; 2];
                guid_of(items + i * size, guid.as_mut_ptr(), 2);
                let g = Guid { low: guid[0], high: guid[1] };
                if g.is_some() {
                    found.push(g);
                } else { complete=false; }
            }
        }
        unlock(base + NATIVE_LOCK);
    }
    (!strict || complete).then_some(found)
}

/// Runs `f` on `ped`'s pool item (its entity), under the lock natives take.
pub fn with_item<T>(ped: Guid, f: impl FnOnce(usize) -> T) -> Option<T> {
    let base = title()?;
    // SAFETY: as `with_skeleton`: this build's functions, the pool walked
    // under the lock natives take, and bounded.
    unsafe {
        let lock: extern "system" fn(usize) = std::mem::transmute(base + LOCK.0);
        let unlock: extern "system" fn(usize) = std::mem::transmute(base + UNLOCK.0);
        let guid_of: extern "system" fn(usize, *mut u64, u32) = std::mem::transmute(base + GUID_OF.0);
        lock(base + NATIVE_LOCK);
        let mut found = None;
        let pool = *((base + POOLS + PEDS * 8) as *const usize);
        if pool != 0 {
            let items = *(pool as *const usize);
            let size = *((pool + 8) as *const u32) as usize;
            let capacity = (*((pool + 12) as *const u32) as usize).min(MOST);
            let flags = *((pool + 40) as *const *const u32);
            let mask = *((pool + 48) as *const u32);
            for i in 0..capacity {
                if *flags.add(i) & mask != mask {
                    continue;
                }
                let mut guid = [0u64; 2];
                guid_of(items + i * size, guid.as_mut_ptr(), 2);
                if guid[0] == ped.low && guid[1] == ped.high {
                    found = Some(items + i * size);
                    break;
                }
            }
        }
        let out = found.map(f);
        unlock(base + NATIVE_LOCK);
        out
    }
}


/// Runs `f(title base)` with the title's native lock held (the lock natives
/// run under). `None` when the title or its lock functions do not check out.
pub(crate) fn with_native_lock<T>(f: impl FnOnce(usize) -> T) -> Option<T> {
    let base = title()?;
    // SAFETY: title() verified the lock entry points.
    unsafe {
        let lock: extern "system" fn(usize) = std::mem::transmute(base + LOCK.0);
        let unlock: extern "system" fn(usize) = std::mem::transmute(base + UNLOCK.0);
        lock(base + NATIVE_LOCK);
        let out = f(base);
        unlock(base + NATIVE_LOCK);
        Some(out)
    }
}

/// Recheck guarded entry bytes without calling the target.
pub(crate) fn matches_code(rva: usize, bytes: &[u8]) -> bool {
    let Some(at) = title().and_then(|base| base.checked_add(rva)) else { return false };
    !bytes.is_empty() && readable(at, bytes.len())
        // SAFETY: the byte range in the build-checked title is readable.
        && unsafe { std::slice::from_raw_parts(at as *const u8, bytes.len()) } == bytes
}

/// A fresh engine receipt names a pool item, not a script handle.
#[allow(dead_code)]
pub(crate) enum CreatedKind { Ped, Vehicle }

fn item_slot(items: usize, stride: usize, capacity: usize, item: usize) -> Option<usize> {
    if items == 0 || stride == 0 || capacity == 0 || capacity > MOST {
        return None;
    }
    // A malformed pool must not wrap the range back into low memory.
    items.checked_add(stride.checked_mul(capacity)?)?;
    let offset = item.checked_sub(items)?;
    if offset % stride != 0 || offset / stride >= capacity {
        return None;
    }
    Some(offset / stride)
}

/// Resolve a verified creation receipt without scanning unrelated entities.
///
/// # Safety
/// Use only on the game thread outside the native lock. The caller must hold
/// an engine lifetime proof that this exact incarnation reached the active
/// pool and cannot be freed/reused through this call. A raw callback pointer
/// carried to a later tick is not such a proof.
#[allow(dead_code)]
pub(crate) unsafe fn guid_for_created(kind: CreatedKind, item: usize) -> Option<Guid> {
    let base = title()?;
    let which = match kind { CreatedKind::Ped => PEDS, CreatedKind::Vehicle => VEHICLES };
    let entry = base.checked_add(POOLS + which * 8)?;
    if !readable(entry, size_of::<usize>()) {
        return None;
    }
    // SAFETY: title() verified the three entry points. The caller guarantees
    // thread and incarnation; the lock protects the active pool and flags.
    unsafe {
        let lock: extern "system" fn(usize) = std::mem::transmute(base + LOCK.0);
        let unlock: extern "system" fn(usize) = std::mem::transmute(base + UNLOCK.0);
        let guid_of: extern "system" fn(usize, *mut u64, u32) = std::mem::transmute(base + GUID_OF.0);
        lock(base + NATIVE_LOCK);
        let out = (|| {
            let pool = (entry as *const usize).read();
            if pool % std::mem::align_of::<usize>() != 0 || !readable(pool, 52) { return None; }
            let items = (pool as *const usize).read();
            let stride = ((pool + 8) as *const u32).read() as usize;
            let capacity = ((pool + 12) as *const u32).read() as usize;
            let flags = ((pool + 40) as *const usize).read();
            let mask = ((pool + 48) as *const u32).read();
            let slot = item_slot(items, stride, capacity, item)?;
            let flag = flags.checked_add(slot.checked_mul(size_of::<u32>())?)?;
            if mask == 0 || flags == 0 || flag % std::mem::align_of::<u32>() != 0 || !readable(flag, size_of::<u32>())
                || (flag as *const u32).read() & mask != mask
            {
                return None;
            }
            if !readable(item, size_of::<usize>()) { return None; }
            let mut words = [0u64; 2];
            guid_of(item, words.as_mut_ptr(), 2);
            let guid = Guid { low: words[0], high: words[1] };
            guid.is_some().then_some(guid)
        })();
        unlock(base + NATIVE_LOCK);
        out
    }
}

#[cfg(test)]
#[test]
fn checked_pool_slot_requires_an_exact_bounded_item_base() {
    assert_eq!(item_slot(0x20000, 0x80, 3, 0x20100), Some(2));
    assert_eq!(item_slot(0x20000, 0x80, 3, 0x20101), None);
    assert_eq!(item_slot(0x20000, 0x80, 3, 0x20180), None);
    assert_eq!(item_slot(0x20000, 0x80, 3, 0x10000), None);
    assert_eq!(item_slot(0x20000, 0, 3, 0x20000), None);
    assert_eq!(item_slot(0x20000, 0x80, MOST + 1, 0x20000), None);
    assert_eq!(item_slot(usize::MAX - 16, 0x80, 3, usize::MAX - 16), None);
}

/// Whether `n` bytes at `at` can be read: a byte of each page is.
pub fn readable(at: usize, n: usize) -> bool {
    let Some(last) = at.checked_add(n.saturating_sub(1)).filter(|&l| l < 0x7FFF_FFFF_0000) else { return false };
    let byte = |at| copy(at, &mut [0]);
    byte(at) && (at / 4096 + 1..=last / 4096).all(|page| byte(page * 4096))
}

#[cfg(test)]
#[test]
fn memory_is_asked_about_a_page_at_a_time_and_quickly() {
    // SAFETY: address space of our own: three pages, the last not committed.
    let p = unsafe {
        let p = VirtualAlloc(std::ptr::null(), 3 * 4096, 0x2000, 1) as usize;
        assert!(p != 0 && !VirtualAlloc(p as *const _, 2 * 4096, 0x1000, 4).is_null());
        p
    };
    assert!(readable(p, 1) && readable(p + 4095, 2) && readable(p + 8, 2 * 4096 - 8));
    assert!(!readable(p, 2 * 4096 + 1) && !readable(p + 2 * 4096, 1) && !readable(p + 4096, 2 * 4096));
    assert!(!readable(0, 8) && !readable(0x10, 8) && !readable(usize::MAX - 3, 8) && !readable(0x7FFF_FFFF_FFF0, 8));
    assert!(holds(p, &[0; 8]) && !holds(p, &[1; 8]) && !holds(p + 2 * 4096 - 4, &[0; 8]));
    // In the middle of 4 GB, as in the title's heaps: not a walk of it.
    // SAFETY: as above.
    let big = unsafe { VirtualAlloc(std::ptr::null(), 4 << 30, 0x3000, 4) } as usize;
    if big != 0 {
        let started = std::time::Instant::now();
        assert!((0..1000).all(|i| readable(big + (i << 21), 8)));
        assert!(started.elapsed().as_millis() < 500, "{:?}", started.elapsed());
    }
}

// Read counters only. Neither a title call nor a retained engine pointer.
// A sampled free slot isn't a reservation against another producer.
fn header<const N: usize>(global: usize, offset: usize) -> Option<[u8; N]> {
    let addr = title()?.checked_add(global)?;
    let mut ptr = [0; 8];
    let mut out = [0; N];
    let mut again = [0; 8];
    if !copy(addr, &mut ptr) { return None; }
    let at = usize::from_le_bytes(ptr).checked_add(offset)?;
    (copy(at, &mut out) && copy(addr, &mut again) && ptr == again).then_some(out)
}
fn word(buf: &[u8], i: usize) -> u32 {
    u32::from_le_bytes(buf[i..i+4].try_into().unwrap())
}
fn checked(rva: usize, bytes: &[u8]) -> bool {
    let mut buf = [0; 16];
    title().is_some_and(|b| copy(b + rva, &mut buf[..bytes.len()]) && &buf[..bytes.len()] == bytes)
}
fn counts(global: usize) -> Option<(u32,u32)> {
    let h = header::<8>(global, 12)?;
    let (cap, used) = (word(&h,0), word(&h,4));
    (cap != 0 && used <= cap).then_some((used, cap))
}
fn requests() -> Option<[u8; 112]> {
    (checked(0x115b32f, &[0x4c,0x8b,0x25,0x9a,0x89,0x97,0x09])
        && checked(0x115b425, &[0x41,0x8b,0x74,0x24,0x18,0x41,0x8b,0x6c,0x24,0x1c]))
        .then(|| header(0xaad3cd0, 24))?
}
fn records() -> Option<(u32,u32)> {
    if !checked(0xc50873, &[0x48,0x8b,0x0d,0xce,0x8e,0x64,0x08])
        || !checked(0xc50893, &[0x48,0x8b,0x41,0x20,0x3d,0xfe,0xff,1,0])
        || !checked(0xc508c7, &[0xf0,0xff,0x41,0x10])
        || !checked(0x5b5cb92, &[0x48,0x8b,5,0xaf,0xcb,0x73,3,0x8b,0x58,0x0c]) { return None; }
    let h = header::<28>(0x9299748,8)?;
    let (cap, used, head) = (word(&h,4), word(&h,8), word(&h,24));
    if word(&h,0) != 1536 || cap == 0 || cap > 0x1fffe || used > cap { return None; }
    Some((if head == 0x1fffe { cap } else { used }, cap))
}

/// The two settings the title's limit on people is made of (title+4E4BC80):
/// far fewer than the pool holds would stop every new person.
fn people_setting() -> Option<(u32,u32)> {
    if !checked(0x4e4bc84, &[0x48,0x8b,0x05,0x65,0x32,0xd7,5,0x48,0x8b,0x40,0x20,0x8b,0x50,0x58,0x8b,0x48]) { return None; }
    let table = usize::from_le_bytes(header::<8>(0xabbeef0,0x20)?);
    let mut both = [0; 8];
    copy(table.checked_add(0x58)?, &mut both).then(|| (word(&both,0), word(&both,4)))
}
/// People requests the game holds in its line now (queued and promised),
/// for the create line's log. Counters only.
pub(crate) fn people_waiting() -> Option<u32> {
    let q = requests()?;
    let promised = (checked(0x115b980, &[0x48,0x83,0xc1,0x60,0xe8,0x17,0xf4,0xc9,0])
        && checked(0x1dfae37, &[0xff,0x41,4])).then(|| word(&q,76)).unwrap_or(0);
    Some(word(&q,4).saturating_add(promised))
}
/// The same, only when both counts can be read: what `tailor` takes as the
/// requests the game still has to answer. That none is left to come when it
/// reads 0 is checked in the game by E107, not before.
pub(crate) fn people_line() -> Option<u32> {
    let q = requests()?;
    (checked(0x115b980, &[0x48,0x83,0xc1,0x60,0xe8,0x17,0xf4,0xc9,0])
        && checked(0x1dfae37, &[0xff,0x41,4])).then(|| word(&q,4).saturating_add(word(&q,76)))
}
pub(crate) fn request_room() -> Option<u32> {
    let q = requests()?;
    let (used, cap) = records()?;
    Some(room_left(cap,used,word(&q,0),word(&q,4)))
}
fn room_left(cap:u32, used:u32, size:u32, queued:u32) -> u32 {
    cap.saturating_sub(used).min(size.saturating_sub(queued))
}
#[cfg(test)]
#[test]
fn tighter_resource_wins() {
    assert_eq!(room_left(64,63,64,5),1);
    assert_eq!(room_left(64,1,64,64),0);
    assert_eq!(room_left(64,65,64,1),0);
}

pub(crate) fn people_snapshot() -> String {
    let pair = |v: Option<(u32,u32)>| v.map_or_else(|| "na".to_string(), |(a,b)| format!("{a}_{b}"));
    let mut out = format!("req={} ", pair(records()));
    if let Some(q) = requests() {
        out += &format!("q={}_{} ", word(&q,4),word(&q,0));
        if checked(0x115b980, &[0x48,0x83,0xc1,0x60,0xe8,0x17,0xf4,0xc9,0])
            && checked(0x1dfae37, &[0xff,0x41,4]) {
            out += &format!("promises={}_{} ",word(&q,76),word(&q,72));
        }
        if checked(0x3b4aa9a, &[0x8b,0x81,0x84,0,0,0])
            && checked(0x3b4aaae, &[0x8b,0xb9,0x80,0,0,0])
            && checked(0x3b4aac4, &[0xc7,0x46,0x74,0,0,0,0]) {
            out += &format!("selected={} budget={}_{} ",word(&q,92),word(&q,104),word(&q,108));
        }
    } else { out += "q=na "; }
    if checked(0x3b4aab4, &[0x48,0x8b,0x0d,0x75,2,0xe6,5])
        && checked(0x3f30890, &[0x0f,0xb7,0x81,0x52,0x39,0,0,0x66,0x83,0xf8,0x63])
        && checked(0x3f3089d, &[0x0f,0xb7,0x81,0x50,0x39,0,0,0x66,0x3d,0xcc,1])
        && let Some(h) = header::<4>(0x99aad30,0x3950) {
        out += &format!("work={}_460 burst={}_100 ",word(&h,0)&65535,word(&h,0)>>16);
    }
    let ped = checked(0x4e4bc59, &[0x48,0x8b,0x0d,0xb8,0xac,0xd6,5,0x2b,0x41,0x10])
        && checked(0x4e4bca1, &[0x48,0x8b,0x0d,0x70,0xac,0xd6,5,0x8b,0x49,0x0c]);
    let script = checked(0xcb594d, &[0x48,0x8b,0x0d,0x84,0xf6,0xf0,6])
        && checked(0xcb599a, &[0xf0,0xff,0x41,0x10]);
    out += &format!("ped={} script={} ",pair(if ped {counts(0xabb6918)} else {None}),
        pair(if script {counts(0x7bc4fd8)} else {None}));
    out += &format!("limit={} ",pair(people_setting()));
    // Free records for the conditional resource gates in title+184A330,
    // in instruction order (one entry per distinct global). No heap walks.
    let free = [
        (0x184a3cf,0x99AAD48),
        (0x184a3f0,0x99AAD50),
        (0x184a4e7,0x99AAD58),
        (0x184a50e,0x99AAD60),
        (0x184a5dc,0x99AAD68),
        (0x184a60d,0x99AAD70),
        (0x184a629,0x99AAD78),
        (0x184a669,0x99AAD80),
        (0x184a68e,0x99AAD88),
        (0x184a6bb,0x99AAD98),
        (0x184a6d2,0xA21B6A0),
        (0x184a6e9,0x99AADA0),
        (0x184a71c,0x99AADA8),
        (0x184a738,0x99AADB0),
        (0x184a754,0x99AADB8),
        (0x184a770,0xA4B9970),
        (0x184a790,0x99AADC0),
        (0x184a7af,0x99AADC8),
        (0x184a7cd,0x99AADD0),
        (0x184a7ed,0x99AB7A8),
        (0x184a80c,0x99AADD8),
        (0x184a82b,0x99AADE0),
        (0x184a84b,0x99AADE8),
        (0x184a88e,0xAAD4590),
        (0x184a8a9,0x99AADF0),
        (0x184a8c0,0x99AADF8),
        (0x184abf7,0x99AAE08),
        (0x184ac18,0x99AAE00),
        (0x184b1a6,0x99AAE10),
    ].map(|(rva, global): (usize,usize)| {
        let mut sig = [0x48,0x8b,5,0,0,0,0];
        sig[3..].copy_from_slice(&((global-rva-7) as u32).to_le_bytes());
        if checked(rva,&sig) && let Some((n,c))=counts(global) {
            return format!("{:04x}", (c-n).min(0xfffe));
        }
        "ffff".to_string()
    });
    out + "free=" + &free.join("")
}

// Aggregate pressure only. Even clear counters cannot prove request completion.
pub(crate) fn ped_drained() -> Option<bool> {
    if !checked(0x115b980, &[0x48,0x83,0xc1,0x60,0xe8,0x17,0xf4,0xc9,0])
        || !checked(0x1dfae37, &[0xff,0x41,4]) { return None; }
    let q = requests()?;
    Some(word(&q,4) == 0 && word(&q,76) == 0 && records()?.0 == 0)
}

#[cfg(test)]
mod found {
    use super::*;

    #[test]
    fn a_title_not_there_yet_is_found_later() {
        let slot = OnceLock::new();
        assert_eq!(kept(&slot, || None), None);
        assert_eq!(kept(&slot, || Some(7)), Some(7), "an early miss was kept");
        assert_eq!(kept(&slot, || panic!("looked again")), Some(7));
    }
}

#[cfg(test)]
mod search_stop {
    use std::sync::atomic::AtomicBool;

    /// A search told to stop ends before its first region: an unload never waits out a walk.
    #[test]
    fn a_stopped_search_ends_at_once() {
        let started = std::time::Instant::now();
        assert_eq!(super::find_title_until(&AtomicBool::new(true)), None);
        assert!(started.elapsed() < std::time::Duration::from_millis(50));
    }
}
