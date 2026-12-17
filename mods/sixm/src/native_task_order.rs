//! Serialize task natives before they acquire a ped's task-manager lock.
//! A saved watchdog dump shows an engine worker holding the registry while
//! waiting for a ped manager, and FasterMP holding that manager while waiting for
//! the registry. Keep the native lock first, then the registry, then let the
//! handler acquire entity locks. Do not disable or feed the watchdog here.

use std::sync::{OnceLock, atomic::{AtomicU64, Ordering}};
use larp_mod_api::{Api, VERSION, natives};
use windows_sys::Win32::System::{LibraryLoader::GetModuleHandleA, Threading::GetCurrentThreadId};

type Invoke = extern "C" fn(u64, *const u64, u32, *mut u64) -> bool;
type LockFn = unsafe extern "system" fn(usize);
const NATIVE: usize = 0xAAD_44E0;
const REGISTRY: usize = 0x761_2D90;
static ORIGINAL: OnceLock<Invoke> = OnceLock::new();
static GAME: OnceLock<Game> = OnceLock::new();

#[derive(Clone, Copy)]
struct Game { base: usize, enter: LockFn, leave: LockFn }

fn resolve() -> Option<Game> {
    let base = unsafe { GetModuleHandleA(c"larp-image-b99f876b74d4a77f.dll".as_ptr().cast()) } as usize;
    if base == 0 { return None; }
    let signatures: &[(usize, &[u8])] = &[
        (0x4B40, &[0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x55, 0x53]),
        (0x4D9_DAB0, &[0x48, 0x8B, 1, 0xFF, 0x49, 0x10, 0x75, 0x2A]),
        // The task-registry getter's actual RIP-relative lock address.
        (0x1F7_D1B9, &[0x48, 0x8D, 0x0D, 0xD0, 0x5B, 0x69, 5]),
    ];
    for &(offset, bytes) in signatures {
        if unsafe { std::slice::from_raw_parts((base + offset) as *const u8, bytes.len()) } != bytes { return None; }
    }
    Some(Game { base, enter: unsafe { std::mem::transmute(base + 0x4B40) },
        leave: unsafe { std::mem::transmute(base + 0x4D9_DAB0) } })
}

/// Copy the function-pointer table privately so every Mod clone, including
/// script resources, uses the same ordering. No host-owned table is changed.
pub(super) fn wrap(api: &'static Api) -> &'static Api {
    if api.version < VERSION || (api.size as usize) < size_of::<Api>() { return api; }
    let Some(game) = resolve() else { return api };
    if ORIGINAL.set(api.invoke).is_err() { return api; }
    let _ = GAME.set(game);
    // Api contains only sizes and C function pointers, with no owned fields.
    let mut own = unsafe { std::ptr::read(api) };
    own.size = size_of::<Api>() as u32;
    own.version = VERSION;
    own.invoke = invoke;
    Box::leak(Box::new(own))
}

pub(super) fn active() -> bool { GAME.get().is_some() }

fn task(hash: u64) -> bool {
    static HASHES: OnceLock<Vec<u64>> = OnceLock::new();
    HASHES.get_or_init(|| {
        let mut hashes: Vec<_> = natives::ALL.iter().filter(|(ns, _, _)| *ns == "TASK").map(|(_, _, h)| *h).collect();
        hashes.sort_unstable(); hashes.dedup(); hashes
    }).binary_search(&hash).is_ok()
}

fn ordered<N, R, T>(native: impl FnOnce() -> N, registry: impl FnOnce() -> R, call: impl FnOnce() -> T) -> T {
    let n = native();
    let r = registry();
    let result = call();
    drop(r);
    drop(n);
    result
}

fn player(original: Invoke) -> larp_mod_api::Guid {
    let mut out = [0u64; 4];
    if !original(natives::PLAYER_PED_ID, [].as_ptr(), 0, out.as_mut_ptr()) { return larp_mod_api::Guid::NONE; }
    larp_mod_api::Guid { low: out[0], high: out[1] }
}

extern "C" fn invoke(hash: u64, args: *const u64, count: u32, out: *mut u64) -> bool {
    let Some(original) = ORIGINAL.get() else { return false };
    let Some(game) = GAME.get() else { return false };
    // SAFETY: the caller's slots, as the host gets them.
    let given = if args.is_null() { &[][..] } else { unsafe { std::slice::from_raw_parts(args, count as usize) } };
    match crate::limp_guard::check(hash, given, || player(*original)) {
        crate::limp_guard::Do::Call => {}
        crate::limp_guard::Do::NotNow => return false,
        crate::limp_guard::Do::Gently => {
            // CLEAR_PED_TASKS(ped, false, 0)
            let gentle = [given[0], given[1], 0, 0];
            return invoke(natives::CLEAR_PED_TASKS, gentle.as_ptr(), 4, out);
        }
    }
    if !task(hash) { return original(hash, args, count, out); }
    ordered(
        || unsafe { Held::enter(*game, game.base + NATIVE) },
        || unsafe { Held::enter(*game, game.base + REGISTRY) },
        || original(hash, args, count, out),
    )
}

struct Held { game: Game, address: usize, thread: u32, before: u32 }
impl Held {
    unsafe fn depth(address: usize, thread: u32) -> u32 {
        // The lock header is modified with InterlockedCompareExchange64.
        let header = unsafe { &*(address as *const AtomicU64) }.load(Ordering::Acquire);
        if (header >> 32) as u32 != thread { return 0; }
        unsafe { ((address + 16) as *const u32).read_volatile() }
    }
    unsafe fn enter(game: Game, address: usize) -> Self {
        let thread = unsafe { GetCurrentThreadId() };
        let before = unsafe { Self::depth(address, thread) };
        unsafe { (game.enter)(address); }
        Self { game, address, thread, before }
    }
}
impl Drop for Held {
    fn drop(&mut self) {
        // The host can catch a native fault without unwinding its C++ frames.
        // Restore leaked recursive acquisitions too, but never a caller's
        // baseline depth or a lock another thread owns. Bound corrupted depth.
        for _ in 0..128 {
            let depth = unsafe { Self::depth(self.address, self.thread) };
            if depth <= self.before { break; }
            unsafe { (self.game.leave)(self.address); }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex, mpsc};
    use std::time::Duration;

    #[test]
    fn registry_worker_can_finish_before_task_setter_takes_the_entity() {
        let native = Arc::new(Mutex::new(()));
        let registry = Arc::new(Mutex::new(()));
        let entity = Arc::new(Mutex::new(()));
        let (ready_tx, ready_rx) = mpsc::channel();
        let (attempt_tx, attempt_rx) = mpsc::channel();
        let (done_tx, done_rx) = mpsc::channel();
        let worker_registry = registry.clone(); let worker_entity = entity.clone();
        let worker = std::thread::spawn(move || {
            let _registry = worker_registry.lock().unwrap();
            ready_tx.send(()).unwrap();
            attempt_rx.recv_timeout(Duration::from_secs(2)).unwrap();
            let _entity = worker_entity.try_lock().expect("task setter acquired entity before registry");
        });
        ready_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        let setter = std::thread::spawn(move || {
            ordered(|| native.lock().unwrap(), || {
                attempt_tx.send(()).unwrap(); registry.lock().unwrap()
            }, || { let _entity = entity.lock().unwrap(); });
            done_tx.send(()).unwrap();
        });
        done_rx.recv_timeout(Duration::from_secs(2)).expect("task lock cycle");
        worker.join().unwrap(); setter.join().unwrap();
    }

    #[repr(C, align(8))]
    struct MockLock { owner: AtomicU64, reserved: u64, depth: u32, padding: u32 }
    unsafe extern "system" fn enter(address: usize) {
        let lock = unsafe { &mut *(address as *mut MockLock) };
        lock.owner.store((u64::from(unsafe { GetCurrentThreadId() }) << 32) | 1, Ordering::Release);
        lock.depth += 1;
    }
    unsafe extern "system" fn leave(address: usize) {
        let lock = unsafe { &mut *(address as *mut MockLock) };
        lock.depth -= 1;
        if lock.depth == 0 { lock.owner.store(0xFFFF_FFFF_0000_0000, Ordering::Release); }
    }
    #[test]
    fn caught_fault_restores_leaked_recursion_without_releasing_caller_locks() {
        for baseline in [0, 1, 3] {
            let owner = if baseline == 0 { 0xFFFF_FFFF_0000_0000 } else { (u64::from(unsafe { GetCurrentThreadId() }) << 32) | 1 };
            let mut native = MockLock { owner: AtomicU64::new(owner), reserved: 0, depth: baseline, padding: 0 };
            let mut registry = MockLock { owner: AtomicU64::new(owner), reserved: 0, depth: baseline, padding: 0 };
            let n = &raw mut native as usize; let r = &raw mut registry as usize;
            let game = Game { base: 0, enter, leave };
            let result = ordered(|| unsafe { Held::enter(game, n) }, || unsafe { Held::enter(game, r) }, || {
                unsafe { enter(n); enter(r); enter(r); } // frames abandoned by the host fault guard
                false
            });
            assert!(!result);
            assert_eq!(native.depth, baseline); assert_eq!(registry.depth, baseline);
            assert_eq!(native.owner.load(Ordering::Acquire), owner);
            assert_eq!(registry.owner.load(Ordering::Acquire), owner);
        }
        assert!(task(natives::TASK_GO_STRAIGHT_TO_COORD));
        assert!(task(natives::CLEAR_PED_TASKS_IMMEDIATELY));
        assert!(!task(natives::GET_ENTITY_COORDS));
    }
}
