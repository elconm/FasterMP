//! Where the title takes over each buffer of a loaded model: our bytes over
//! the stock ones, before anything is made from them.
//!
//! Every placed buffer of a file passes title+4EC54F0, a plain jump to the
//! function that makes its resource (title+6DC20, `(buffer, init)`). Its
//! memory is the file's own, which the buffer keeps. The hook looks at that
//! memory first and then goes where the jump went. A block is only ever
//! replaced by one of the same length, in place: the title owns what it owned
//! before, and no count or pointer changes.
//!
//! The hook is put in when something is first asked of it, never before. Then
//! it stays for the process, as the wheel's does: without [`look`] it only
//! passes on. Unloading clears that and waits until nobody is in it, and a new
//! copy of sixm finds the hook again.

use std::sync::atomic::{AtomicPtr, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// What goes in place of what. Asked on the title's loading threads: no lock,
/// no allocation, no log.
pub(super) trait Find: Send + Sync {
    /// Whether any block of `len` bytes is replaced: asked for every buffer.
    fn wants(&self, len: usize) -> bool;
    /// Ours for this stock block, of the same length. `writable`: the hook can write the block's
    /// memory. Not writable, a block of ours is [`Found::Refused`] and nothing is kept for it: a
    /// corner half refused leaves its triangle half stock too.
    fn find(&self, stock: &[u8], writable: bool) -> Found<'_>;
}

pub(super) enum Found<'a> {
    No,
    Refused,
    Write(&'a [u8]),
}

/// Is shown every buffer, on the same terms.
pub(super) trait See: Send + Sync {
    fn saw(&self, bytes: &[u8]);
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Counts {
    pub seen: u64,
    pub matched: u64,
    pub replaced: u64,
    pub refused: u64,
    /// Blocks whose memory wasn't there yet.
    pub absent: u64,
}

const IMAGE: &[u8] = b"larp-image-b99f876b74d4a77f.dll\0";
const SITE_AT: usize = 0x4EC_54F0;
const MAKE_AT: usize = 0x6_DC20;
/// No stock buffer comes near this; a larger one is not read.
const MOST: usize = 256 << 20;

/// In the hook's page: how many are in [`look`] now, and its address.
const INSIDE: usize = 0;
const LOOK: usize = 0x40;
/// Written into the hook's page once it went in whole (table registered, guard in): a hook found
/// in without it (after a reload, say) is never used.
const COMPLETE: usize = 0x80;
const COMPLETE_MARK: u64 = 0x636F_6D70_6C65_7465;

static PAGE: AtomicUsize = AtomicUsize::new(0);
/// What [`look`] works with. Only changed while nobody is in it.
static WORK: AtomicPtr<Work> = AtomicPtr::new(std::ptr::null_mut());
static CHANGE: Mutex<()> = Mutex::new(());

static SEEN: AtomicU64 = AtomicU64::new(0);
static MATCHED: AtomicU64 = AtomicU64::new(0);
static REPLACED: AtomicU64 = AtomicU64::new(0);
static REFUSED: AtomicU64 = AtomicU64::new(0);
static ABSENT: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Default)]
struct Work {
    find: Option<Arc<dyn Find>>,
    see: Option<Arc<dyn See>>,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetModuleHandleA(name: *const u8) -> usize;
    fn VirtualAlloc(at: *const core::ffi::c_void, len: usize, kind: u32, protect: u32) -> *mut u8;
    fn RtlAddFunctionTable(table: usize, count: u32, base: usize) -> u8;
    fn RtlDeleteFunctionTable(table: usize) -> u8;
    fn VirtualFree(at: *mut u8, len: usize, kind: u32) -> i32;
    fn VirtualQuery(at: *const u8, info: *mut Region, len: usize) -> usize;
}

/// The jump at `at` to `to`, and the eleven bytes between functions behind it.
fn site(at: usize, to: usize) -> [u8; 16] {
    let mut s = [0xCC; 16];
    s[0] = 0xE9;
    s[1..5].copy_from_slice(&(to.wrapping_sub(at + 5) as u32).to_le_bytes());
    s
}

/// How Windows gets out of the hook's code: version 1, a start of 4 bytes,
/// one slot: `sub rsp, 48h`.
const FRAME: [u8; 8] = [1, 4, 1, 0, 4, 0x82, 0, 0];
/// Where `stub` has the page's address.
const PAGE_IN_STUB: usize = 26;

/// `look(buffer, init)`, then on to `to` with everything as it was.
fn stub(page: usize, to: usize) -> Vec<u8> {
    let mut s = vec![
        0x48, 0x83, 0xEC, 0x48, // sub rsp, 48h
        0x48, 0x89, 0x4C, 0x24, 0x20, // mov [rsp+20h], rcx
        0x48, 0x89, 0x54, 0x24, 0x28, // mov [rsp+28h], rdx
        0x4C, 0x89, 0x44, 0x24, 0x30, // mov [rsp+30h], r8
        0x4C, 0x89, 0x4C, 0x24, 0x38, // mov [rsp+38h], r9
        0x49, 0xBB, // mov r11, page
    ];
    s.extend_from_slice(&(page as u64).to_le_bytes());
    s.extend_from_slice(&[0xF0, 0x41, 0xFF, 0x03]); // lock inc dword [r11]: inside
    s.extend_from_slice(&[0x4D, 0x8B, 0x53, LOOK as u8]); // mov r10, [r11+LOOK]
    s.extend_from_slice(&[0x4D, 0x85, 0xD2]); // test r10, r10
    s.extend_from_slice(&[0x74, 0x03]); // je none
    s.extend_from_slice(&[0x41, 0xFF, 0xD2]); // call r10
    s.extend_from_slice(&[0x49, 0xBB]); // none: mov r11, page
    s.extend_from_slice(&(page as u64).to_le_bytes());
    s.extend_from_slice(&[0xF0, 0x41, 0xFF, 0x0B]); // lock dec dword [r11]: out again
    s.extend_from_slice(&[0x48, 0x8B, 0x4C, 0x24, 0x20]); // mov rcx, [rsp+20h]
    s.extend_from_slice(&[0x48, 0x8B, 0x54, 0x24, 0x28]); // mov rdx, [rsp+28h]
    s.extend_from_slice(&[0x4C, 0x8B, 0x44, 0x24, 0x30]); // mov r8, [rsp+30h]
    s.extend_from_slice(&[0x4C, 0x8B, 0x4C, 0x24, 0x38]); // mov r9, [rsp+38h]
    s.extend_from_slice(&[0x48, 0x83, 0xC4, 0x48]); // add rsp, 48h
    s.extend_from_slice(&crate::crashfix::jump(to));
    let end = s.len();
    let entry = end.next_multiple_of(4);
    s.resize(entry, 0xCC);
    for at in [0, end, entry + 12] {
        s.extend_from_slice(&(at as u32).to_le_bytes());
    }
    s.extend_from_slice(&FRAME);
    s
}

/// What `VirtualQuery` says of a region.
#[repr(C)]
#[derive(Default)]
struct Region {
    base: usize,
    allocation_base: usize,
    allocation_protect: u32,
    partition: u16,
    region_size: usize,
    state: u32,
    protect: u32,
    kind: u32,
}

/// Whether all `len` bytes at `at` are the title's own heap memory that may be written: committed,
/// private, writable, no guard page. Never code, an image or a mapping.
fn writable(at: usize, len: usize) -> bool {
    const COMMIT: u32 = 0x1000;
    const PRIVATE: u32 = 0x20000;
    const WRITE: u32 = 0x04 | 0x08 | 0x40 | 0x80;
    const GUARD_OR_NONE: u32 = 0x100 | 0x01;
    let Some(end) = at.checked_add(len) else { return false };
    let mut here = at;
    while here < end {
        let mut r = Region::default();
        // SAFETY: VirtualQuery reads no memory at `here`.
        if unsafe { VirtualQuery(here as *const u8, &mut r, size_of::<Region>()) } == 0 {
            return false;
        }
        if r.state != COMMIT || r.kind != PRIVATE || r.protect & WRITE == 0 || r.protect & GUARD_OR_NONE != 0 {
            return false;
        }
        let Some(next) = r.base.checked_add(r.region_size).filter(|&n| n > here) else { return false };
        here = next;
    }
    true
}

/// Where the jump at `at` leads, if it is one of ours.
fn leads(at: usize) -> Option<usize> {
    let mut head = [0; 14];
    let there = crate::pool::copy(at, &mut head) && head[..6] == crate::crashfix::jump(0)[..6];
    there.then(|| usize::from_le_bytes(head[6..].try_into().unwrap_or_default()))
}

/// The page of the hook at `at`, if it is this one (after a reload it is the
/// copy before's).
fn ours(at: usize, to: usize) -> Option<usize> {
    let code = leads(at)?;
    let mut there = vec![0; stub(0, to).len()];
    if !crate::pool::copy(code, &mut there) {
        return None;
    }
    let page = usize::from_le_bytes(there[PAGE_IN_STUB..PAGE_IN_STUB + 8].try_into().ok()?);
    (page != 0 && there == stub(page, to) && crate::pool::readable(page, 4096)).then_some(page)
}

/// Puts the hook in at `at`, or finds the one that is in: its page.
fn hook(at: usize, to: usize) -> Result<usize, String> {
    if let Some(page) = ours(at, to) {
        return if complete(page) { Ok(page) } else { Err("the hook is in but not complete (an earlier try)".into()) };
    }
    let stock = site(at, to);
    let mut now = [0; 16];
    if !crate::pool::copy(at, &mut now) || now != stock {
        return Err("the code is not as expected".into());
    }
    // SAFETY: a new page of our own.
    let page = unsafe { VirtualAlloc(std::ptr::null(), 4096, 0x3000, 0x04) } as usize;
    if page == 0 {
        return Err("no memory".into());
    }
    let code = stub(page, to);
    let table = code.len() - FRAME.len() - 12;
    // The unwind table is registered before the jump to the stub is written: the first call that
    // goes through always has it. Refused while another thread is just ending or stands there:
    // then a little later, each try with fresh memory that is freed if nothing was published.
    let mut registered = false;
    let mut ready = |start: usize, publish: bool| -> bool {
        // SAFETY: the entry inside the stub's own memory, made by `stub`, which stays while the
        // table is registered.
        unsafe {
            if publish {
                registered = RtlAddFunctionTable(start + table, 1, start) != 0;
                registered
            } else {
                RtlDeleteFunctionTable(start + table);
                registered = false;
                true
            }
        }
    };
    let mut put = String::new();
    for _ in 0..10 {
        put = crate::crashfix::install_with("own models", at, &stock, stock.len(), &code, &mut ready);
        if !put.starts_with("peer ") && !put.ends_with("nothing published") {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let published = ours(at, to) == Some(page);
    if !published {
        if leads(at).is_none() {
            // Nothing reaches the page: it goes.
            // SAFETY: our page, never published.
            unsafe { VirtualFree(page as *mut u8, 0, 0x8000) };
        }
        return Err(format!("the hook is not in ({put})"));
    }
    if !registered || put != "the guard is in" {
        // In, but not as it must be: it stays passive (`give` is never called), fail closed.
        return Err(format!("the hook is in but not complete ({put})"));
    }
    // SAFETY: the hook's page, ours and writable, which stays for the process.
    unsafe { &*((page + COMPLETE) as *const AtomicU64) }.store(COMPLETE_MARK, Ordering::SeqCst);
    Ok(page)
}

fn complete(page: usize) -> bool {
    // SAFETY: the hook's page, readable by `ours`.
    unsafe { &*((page + COMPLETE) as *const AtomicU64) }.load(Ordering::SeqCst) == COMPLETE_MARK
}

fn give(page: usize, on: bool) {
    let f: extern "system" fn(usize, usize) = look;
    // SAFETY: the hook's page, which stays for the process.
    unsafe { &*((page + LOOK) as *const AtomicUsize) }.store(if on { f as usize } else { 0 }, Ordering::SeqCst);
}

fn drained(page: usize, within: Duration) -> bool {
    // SAFETY: as in `give`.
    let inside = unsafe { &*((page + INSIDE) as *const AtomicU32) };
    let from = Instant::now();
    while inside.load(Ordering::SeqCst) != 0 {
        if from.elapsed() >= within {
            return false;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    true
}

/// Changes what [`look`] works with: it is taken out, everybody in it comes
/// out, and it goes back in. Buffers in between pass as they are.
fn change(how: impl FnOnce(&mut Work)) -> Result<(), String> {
    let _one = CHANGE.lock().unwrap_or_else(|e| e.into_inner());
    let mut page = PAGE.load(Ordering::Acquire);
    if page != 0 {
        give(page, false);
        if !drained(page, Duration::from_secs(1)) {
            give(page, true);
            return Err("the game is still loading with the old ones; try again".into());
        }
    }
    let old = WORK.load(Ordering::Acquire);
    // SAFETY: made by `Box::into_raw` below, and nobody is in `look`.
    let mut work = unsafe { old.as_ref() }.cloned().unwrap_or_default();
    how(&mut work);
    let any = work.find.is_some() || work.see.is_some();
    if any && page == 0 {
        // SAFETY: a lookup of a loaded module by a NUL-terminated name.
        let base = unsafe { GetModuleHandleA(IMAGE.as_ptr()) };
        if base == 0 {
            return Err("another build of the game".into());
        }
        page = hook(base + SITE_AT, base + MAKE_AT)?;
        // A copy before this one cleared its own on unload.
        give(page, false);
        PAGE.store(page, Ordering::Release);
    }
    WORK.store(if any { Box::into_raw(Box::new(work)) } else { std::ptr::null_mut() }, Ordering::Release);
    if !old.is_null() {
        // SAFETY: as above, and it is no longer in `WORK`.
        drop(unsafe { Box::from_raw(old) });
    }
    if any {
        give(page, true);
    }
    Ok(())
}

/// What is replaced from now on; `None`: nothing. A model that is loaded
/// already stays as it is until it loads again.
pub(super) fn set(find: Option<Arc<dyn Find>>) -> Result<(), String> {
    change(|w| w.find = find)
}

/// Who is shown the buffers from now on.
pub(super) fn watch(see: Option<Arc<dyn See>>) -> Result<(), String> {
    change(|w| w.see = see)
}

pub(super) fn counts() -> Counts {
    let of = |c: &AtomicU64| c.load(Ordering::Relaxed);
    Counts { seen: of(&SEEN), matched: of(&MATCHED), replaced: of(&REPLACED), refused: of(&REFUSED), absent: of(&ABSENT) }
}

/// On unload, before the DLL goes: nothing is called any more, and nobody is
/// in there. False if somebody still was after a second.
pub(super) fn stop() -> bool {
    let _one = CHANGE.lock().unwrap_or_else(|e| e.into_inner());
    let page = PAGE.swap(0, Ordering::AcqRel);
    if page != 0 {
        give(page, false);
        if !drained(page, Duration::from_secs(1)) {
            return false;
        }
    }
    let old = WORK.swap(std::ptr::null_mut(), Ordering::AcqRel);
    if !old.is_null() {
        // SAFETY: made by `change`, and nobody is in `look`.
        drop(unsafe { Box::from_raw(old) });
    }
    true
}

/// On the title's loading threads, before each buffer's resource is made.
extern "system" fn look(buffer: usize, init: usize) {
    // A panic must not reach the title's frames.
    if std::panic::catch_unwind(|| one(buffer, init)).is_err() {
        REFUSED.fetch_add(1, Ordering::Relaxed);
    }
}

fn one(buffer: usize, init: usize) {
    SEEN.fetch_add(1, Ordering::Relaxed);
    // SAFETY: `change` and `stop` take it away only when nobody is in here.
    let Some(work) = (unsafe { WORK.load(Ordering::Acquire).as_ref() }) else { return };
    if buffer == 0 || init == 0 {
        return;
    }
    // SAFETY: the title's own arguments, which the function after this reads
    // in the same way: `init` is source, its size, and the buffer's memory.
    let (source, memory, count, stride) = unsafe {
        (
            (init as *const usize).read_unaligned(),
            ((init + 0x10) as *const usize).read_unaligned(),
            ((buffer + 8) as *const u32).read_unaligned() as usize,
            usize::from(((buffer + 12) as *const u16).read_unaligned() & 0xFFF),
        )
    };
    // With a source the title fills the memory itself, later, and the
    // source's own length (at 8) may be less. No corner block has come so.
    let len = count * stride;
    if memory == 0 || source != 0 || len == 0 || len > MOST {
        return;
    }
    let find = work.find.as_ref().filter(|f| f.wants(len));
    if find.is_none() && work.see.is_none() {
        return;
    }
    // About one in 38,000 is room kept for a block that comes later (seen
    // 2026-12-14): reading it ends the game.
    if !crate::pool::readable(memory, len) {
        ABSENT.fetch_add(1, Ordering::Relaxed);
        return;
    }
    // Readable is not writable: a read-only or foreign destination would fault where nothing
    // catches it. Asked before the finder, so what it keeps is only for blocks written.
    let can_write = find.is_some() && writable(memory, len);
    let to = {
        // SAFETY: the buffer's memory, all of it there by the look above.
        let stock = unsafe { std::slice::from_raw_parts(memory as *const u8, len) };
        if let Some(see) = &work.see {
            see.saw(stock);
        }
        find.map_or(Found::No, |f| f.find(stock, can_write))
    };
    let to = match to {
        Found::No => return,
        Found::Refused => {
            MATCHED.fetch_add(1, Ordering::Relaxed);
            REFUSED.fetch_add(1, Ordering::Relaxed);
            return;
        }
        Found::Write(to) => to,
    };
    MATCHED.fetch_add(1, Ordering::Relaxed);
    if to.len() != len || !can_write {
        REFUSED.fetch_add(1, Ordering::Relaxed);
        return;
    }
    // SAFETY: committed, private, writable memory of the title (checked just above), and no
    // other thread has the buffer yet: its resource is made after this, from here.
    unsafe { std::ptr::copy_nonoverlapping(to.as_ptr(), memory as *mut u8, len) };
    REPLACED.fetch_add(1, Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_writable_private_memory_is_written() {
        let mut heap = vec![0u8; 3 * 4096];
        assert!(writable(heap.as_mut_ptr() as usize, heap.len()));
        // SAFETY: a page of our own, read-only.
        let ro = unsafe { VirtualAlloc(std::ptr::null(), 4096, 0x3000, 0x02) } as usize;
        assert!(ro != 0 && !writable(ro, 16));
        // SAFETY: reserved, not committed.
        let reserved = unsafe { VirtualAlloc(std::ptr::null(), 4096, 0x2000, 0x04) } as usize;
        assert!(reserved != 0 && !writable(reserved, 16));
        // Code of the image: never.
        assert!(!writable(writable as usize, 16));
        assert!(!writable(usize::MAX - 4, 16));
        // SAFETY: both ours, from above.
        unsafe {
            VirtualFree(ro as *mut u8, 0, 0x8000);
            VirtualFree(reserved as *mut u8, 0, 0x8000);
        }
    }

    /// The title's buffer and what comes with it, as far as they are read.
    #[repr(C)]
    struct Buffer {
        table: u64,
        count: u32,
        stride: u16,
        bind: u16,
    }
    const _: () = assert!(std::mem::offset_of!(Buffer, stride) == 12);

    struct One {
        from: Vec<u8>,
        to: Vec<u8>,
    }
    impl Find for One {
        fn wants(&self, len: usize) -> bool {
            len == self.from.len()
        }
        fn find(&self, stock: &[u8], writable: bool) -> Found<'_> {
            match (stock == self.from, writable) {
                (false, _) => Found::No,
                (true, false) => Found::Refused,
                (true, true) => Found::Write(&self.to[..]),
            }
        }
    }
    struct Sizes(AtomicUsize);
    impl See for Sizes {
        fn saw(&self, bytes: &[u8]) {
            self.0.fetch_add(bytes.len(), Ordering::SeqCst);
        }
    }

    /// Stands for title+6DC20: the first byte of the memory, plus the third
    /// and fourth argument, which the hook must bring through.
    extern "system" fn make(buffer: usize, init: usize, third: usize, fourth: usize) -> usize {
        assert_eq!(buffer % 8, 0);
        // SAFETY: the test's own `init`.
        let memory = unsafe { *((init + 0x10) as *const *const u8) };
        // SAFETY: the test's own block.
        usize::from(unsafe { *memory }) + third + fourth
    }

    type Make = extern "system" fn(usize, usize, usize, usize) -> usize;

    /// A page with the title's jump at its start and, behind it, the jump's
    /// target: `make` by its address.
    fn stand_in() -> (usize, usize) {
        // SAFETY: a page of the test's own.
        let at = unsafe { VirtualAlloc(std::ptr::null(), 4096, 0x3000, 0x40) } as usize;
        assert_ne!(at, 0);
        let to = at + 0x100;
        let f: Make = make;
        let (first, second) = (site(at, to), crate::crashfix::jump(f as usize));
        // SAFETY: inside that page.
        unsafe {
            std::ptr::copy_nonoverlapping(first.as_ptr(), at as *mut u8, first.len());
            std::ptr::copy_nonoverlapping(second.as_ptr(), to as *mut u8, second.len());
        }
        (at, to)
    }

    fn load(at: usize, block: &mut [u8], source: usize) -> usize {
        let b = Buffer { table: 0, count: (block.len() / 4) as u32, stride: 0xF004, bind: 0 };
        let init = [source, 0, block.as_mut_ptr() as usize];
        // SAFETY: the stand-in's code, or the hook over it.
        let f: Make = unsafe { std::mem::transmute(at) };
        f(&raw const b as usize, init.as_ptr() as usize, 1000, 2000)
    }

    #[test]
    fn the_jump_is_the_titles() {
        assert_eq!(site(SITE_AT, MAKE_AT)[..8], [0xE9, 0x2B, 0x87, 0x1A, 0xFB, 0xCC, 0xCC, 0xCC]);
        assert_eq!(stub(0x1122_3344_5566_7788, 0)[PAGE_IN_STUB..PAGE_IN_STUB + 8], 0x1122_3344_5566_7788u64.to_le_bytes());
    }

    /// One test for all of it: the hook's state is the process's.
    #[test]
    fn a_block_is_replaced_in_place_and_nothing_else() {
        let (at, to) = stand_in();
        let stock = || vec![7u8; 64];
        assert_eq!(load(at, &mut stock(), 0), 3007);

        let page = hook(at, to).unwrap();
        PAGE.store(page, Ordering::Release);
        assert_eq!(load(at, &mut stock(), 0), 3007, "a hook with nothing to do passes on");
        assert_eq!(hook(at, to), Ok(page), "found again after a reload");

        set(Some(Arc::new(One { from: stock(), to: vec![9; 64] }))).unwrap();
        let before = counts();
        let mut block = stock();
        assert_eq!(load(at, &mut block, 0), 3009, "ours is there before the resource is made");
        assert_eq!(block, vec![9; 64]);
        // Other bytes, another length, a source of its own: as they are.
        for (mut other, source) in [(vec![8u8; 64], 0), (vec![7; 68], 0), (stock(), 0x1000)] {
            let was = other.clone();
            load(at, &mut other, source);
            assert_eq!(other, was);
        }
        let now = counts();
        assert_eq!((now.seen - before.seen, now.matched - before.matched, now.replaced - before.replaced), (4, 1, 1));

        // The same block again, as often as it loads: ours each time.
        for _ in 0..3 {
            let mut block = stock();
            load(at, &mut block, 0);
            assert_eq!(block, vec![9; 64]);
        }
        // One whose memory isn't there yet is not read.
        // SAFETY: address space of the test's own, kept but not given memory.
        let later = unsafe { VirtualAlloc(std::ptr::null(), 4096, 0x2000, 1) } as usize;
        let buffer = Buffer { table: 0, count: 16, stride: 4, bind: 0 };
        one(&raw const buffer as usize, [0, 0, later].as_ptr() as usize);
        assert_eq!(counts().absent, now.absent + 1);

        // Never one of another length.
        set(Some(Arc::new(One { from: stock(), to: vec![9; 68] }))).unwrap();
        let mut block = stock();
        load(at, &mut block, 0);
        assert_eq!((block, counts().refused - now.refused), (stock(), 1));

        // Shown to who watches, with and without a swap.
        let sizes = Arc::new(Sizes(AtomicUsize::new(0)));
        watch(Some(sizes.clone())).unwrap();
        load(at, &mut stock(), 0);
        set(None).unwrap();
        load(at, &mut [1; 12], 0);
        watch(None).unwrap();
        load(at, &mut [1; 12], 0);
        assert_eq!((sizes.0.load(Ordering::SeqCst), Arc::strong_count(&sizes)), (76, 1));

        // Changed and stopped while four threads load: every block comes out
        // whole, stock or ours.
        let go = std::sync::atomic::AtomicBool::new(true);
        std::thread::scope(|s| {
            for _ in 0..4 {
                s.spawn(|| {
                    while go.load(Ordering::Relaxed) {
                        let mut block = stock();
                        let first = load(at, &mut block, 0);
                        assert!(block == stock() || block == vec![9; 64]);
                        assert_eq!(first, 3000 + usize::from(block[0]));
                    }
                });
            }
            for i in 0..200 {
                set((i % 2 == 0).then(|| Arc::new(One { from: stock(), to: vec![9; 64] }) as Arc<dyn Find>)).unwrap();
            }
            set(Some(Arc::new(One { from: stock(), to: vec![9; 64] }))).unwrap();
            assert!(stop());
            go.store(false, Ordering::Relaxed);
        });
        assert_eq!(load(at, &mut stock(), 0), 3007, "after the unload it only passes on");
        assert!(WORK.load(Ordering::Acquire).is_null());

        // Other code there: left alone.
        let (at, to) = stand_in();
        // SAFETY: the stand-in's page.
        unsafe { *((at + 9) as *mut u8) = 0x90 };
        assert!(hook(at, to).is_err());
        assert_eq!(load(at, &mut stock(), 0), 3007);
    }
}
