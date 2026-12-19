//! Own models' collision: a grown model's shape made solid, as the model's own collision.
//!
//! The models map files place carry no collision of their own: their drawables have no bound
//! (+C8), so the game makes no physics for their objects and everything walks through them. Their
//! collision in the stock world comes from the area's static collision, which a placed object
//! never has (measured live 2026-12-18: every map object, stock or grown, let the player fall
//! through). Here a grown model gets one before its first object is made ([`super::fit_model`]):
//!
//! - [`pieces`]: the model's lod-0 triangles, sampled into a grid and merged into boxes. The game
//!   collides with a mesh bound as one convex hull, so a shape with holes (a knot, an arch, a U)
//!   is made of convex pieces: boxes, as many as it takes up to [`MOST_PIECES`].
//! - [`install`]: those boxes as a composite bound, written in this DLL's memory as the game
//!   writes its own (a box bound per piece, the composite's child list and its two matrix
//!   lists), put on the drawable at +C8. Then the game's own archetype maker runs for the model
//!   and its archetype gets the type and include flags stock map collision has: with the maker's
//!   defaults the player passes through (measured live). Objects made after that collide with the
//!   shape; the ones made before keep none.
//!
//! The boxes are made with the part's plan, off the game's thread, within a budget of points
//! sampled per shape and per run (past it a shape is one box). A model's collision is kept per
//! shape: the same shape is not put on twice, and a new shape of the model (a new generation)
//! replaces the bound on its drawable and archetype for the objects made from then on. All of it
//! is written with the game's native lock held, after the lock, its release and the archetype
//! maker were checked against this build's bytes; it counts as done only once the archetype holds
//! our flags.
//!
//! One composite is made per model and shape and used again each time the model streams back
//! in, within a budget for the run ([`MOST_PUBLISHED`]). An install counts as done only while its
//! archetype holds our flags; flags that didn't hold are put back without running the maker again.
//!
//! The bound's memory is never given back: its reference count is held far above anything the
//! game takes, so the game never frees it. A model with a bound of its own, or whose archetype
//! already exists, is left as it is. `models collision off` stops it for models not yet done.
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use crate::game_notice::{Code, holds};

/// Whether grown models get collision (`models collision on|off`).
pub(super) static ON: AtomicBool = AtomicBool::new(true);

/// A model's collision is at most this many boxes; finer grids that need more are coarsened.
pub(super) const MOST_PIECES: usize = 384;
/// Grid cells along the model's longest side, at the finest.
const CELLS: f32 = 24.0;
/// No cell is smaller than this (metres).
const SMALLEST_CELL: f32 = 0.08;
/// No box's half side is thinner than this: the game's margin is 0.04.
const THINNEST: f32 = 0.06;
/// Points sampled for one shape, all grids tried together: past it, the shape is one box.
const MOST_SAMPLES: u64 = 20_000_000;
/// Points sampled for every shape this run together: past it, each new shape is one box.
const MOST_SAMPLES_RUN: u64 = 400_000_000;
static SAMPLED: AtomicU64 = AtomicU64::new(0);

/// One convex piece: a box in the model's own space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Piece {
    pub low: [f32; 3],
    pub high: [f32; 3],
}

/// The boxes that make `triangles` (corner positions, three per triangle) solid.
pub(super) fn pieces(triangles: &[[[f32; 3]; 3]]) -> Vec<Piece> {
    let finite = |t: &&[[f32; 3]; 3]| t.iter().flatten().all(|v| v.is_finite() && v.abs() <= super::format::MOST_REACH);
    let tris: Vec<[[f32; 3]; 3]> = triangles.iter().filter(finite).copied().collect();
    if tris.is_empty() {
        return Vec::new();
    }
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for v in tris.iter().flatten() {
        for a in 0..3 {
            lo[a] = lo[a].min(v[a]);
            hi[a] = hi[a].max(v[a]);
        }
    }
    let longest = (0..3).map(|a| hi[a] - lo[a]).fold(0f32, f32::max);
    let mut cell = (longest / CELLS).max(SMALLEST_CELL);
    let mut budget = MOST_SAMPLES.min(MOST_SAMPLES_RUN.saturating_sub(SAMPLED.load(Ordering::Relaxed)));
    let start = budget;
    let mut out = None;
    for _ in 0..12 {
        match grid(&tris, lo, hi, cell, &mut budget) {
            Some(p) if p.len() <= MOST_PIECES => {
                out = Some(p);
                break;
            }
            Some(_) => cell *= 1.4,
            None => break,
        }
    }
    SAMPLED.fetch_add(start - budget, Ordering::Relaxed);
    out.unwrap_or_else(|| vec![thick(Piece { low: lo, high: hi })])
}

pub(super) fn thick(mut p: Piece) -> Piece {
    for a in 0..3 {
        let (c, h) = ((p.low[a] + p.high[a]) / 2., ((p.high[a] - p.low[a]) / 2.).max(THINNEST));
        p.low[a] = c - h;
        p.high[a] = c + h;
    }
    p
}

/// Cells the triangles touch, merged greedily into boxes (along x, then y, then z).
/// The boxes of `tris` on a grid of `cell`, or `None` once `budget` (points sampled) runs out.
fn grid(tris: &[[[f32; 3]; 3]], lo: [f32; 3], hi: [f32; 3], cell: f32, budget: &mut u64) -> Option<Vec<Piece>> {
    let n = [0, 1, 2].map(|a| (((hi[a] - lo[a]) / cell).ceil() as usize).clamp(1, 512));
    let at = |x: usize, y: usize, z: usize| (z * n[1] + y) * n[0] + x;
    let mut full = vec![false; n[0] * n[1] * n[2]];
    let index = |v: f32, a: usize| (((v - lo[a]) / cell) as usize).min(n[a] - 1);
    for [a, b, c] in tris {
        let edge = |p: &[f32; 3], q: &[f32; 3]| ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2) + (p[2] - q[2]).powi(2)).sqrt();
        let longest = edge(a, b).max(edge(b, c)).max(edge(c, a));
        let steps = ((longest / (cell * 0.5)).ceil() as usize).clamp(1, 1024);
        *budget = budget.checked_sub(((steps + 1) * (steps + 2) / 2) as u64)?;
        for i in 0..=steps {
            for j in 0..=steps - i {
                let (u, w) = (i as f32 / steps as f32, j as f32 / steps as f32);
                let p = [0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * u + (c[k] - a[k]) * w);
                full[at(index(p[0], 0), index(p[1], 1), index(p[2], 2))] = true;
            }
        }
    }
    let mut used = vec![false; full.len()];
    let free = |used: &[bool], i: usize| full[i] && !used[i];
    let mut out = Vec::new();
    for z in 0..n[2] {
        for y in 0..n[1] {
            for x in 0..n[0] {
                if !free(&used, at(x, y, z)) {
                    continue;
                }
                let mut dx = 1;
                while x + dx < n[0] && free(&used, at(x + dx, y, z)) {
                    dx += 1;
                }
                let mut dy = 1;
                while y + dy < n[1] && (x..x + dx).all(|i| free(&used, at(i, y + dy, z))) {
                    dy += 1;
                }
                let mut dz = 1;
                while z + dz < n[2] && (y..y + dy).all(|j| (x..x + dx).all(|i| free(&used, at(i, j, z + dz)))) {
                    dz += 1;
                }
                for k in z..z + dz {
                    for j in y..y + dy {
                        for i in x..x + dx {
                            used[at(i, j, k)] = true;
                        }
                    }
                }
                let low = [x, y, z].iter().enumerate().map(|(a, &v)| lo[a] + v as f32 * cell).collect::<Vec<_>>();
                let size = [dx, dy, dz];
                out.push(thick(Piece {
                    low: [low[0], low[1], low[2]],
                    high: [0, 1, 2].map(|a| low[a] + size[a] as f32 * cell),
                }));
            }
        }
    }
    Some(out)
}

/// Title RVAs (this build): the bound vtables, the archetype maker and the native lock.
const BOX_VTABLE: usize = 0x667_B090;
const COMPOSITE_VTABLE: usize = 0x667_B360;
const ARCHETYPE_VTABLE: usize = 0x662_2850;
/// The archetype maker, `(model info, 1)`: push r14/rsi/rdi/rbp/rbx, sub rsp,20h.
const MAKE_ARCHETYPE: Code = Code { rva: 0xB_7520, bytes: "41 56 56 57 55 53 48 83 EC 20" };
/// The game's recursive lock, `(lock)`, and its release, `(lock)`: the same pair, checked the
/// same way, that `list_menu` and `native_task_order` take; `NATIVE_LOCK` is the lock the game's
/// script natives run under, which its own object setup holds while it makes archetypes.
const LOCK: Code = Code { rva: 0x4B40, bytes: "41 57 41 56 56 57 55 53 48 83 EC 28 8B 69 1C 48" };
const UNLOCK: Code = Code { rva: 0x4D9_DAB0, bytes: "48 8B 01 FF 49 10 75 ?? 49 B8 00 00 00 00 FF FF" };
const NATIVE_LOCK: usize = 0xAAD_44E0;
/// Type and include flags of stock map collision's archetypes (read live from one).
const TYPE_FLAGS: u32 = 0x3E;
const INCLUDE_FLAGS: u32 = 0x1000;
/// Held on our bounds: the game takes and gives back one per user, never this many.
const HELD: i32 = 1 << 24;

/// The bytes of a box bound holding `p`, centred on its own origin (placed by its matrix).
fn box_bytes(base: usize, p: &Piece) -> [u8; 0x70] {
    let mut b = [0u8; 0x70];
    let h = [0, 1, 2].map(|a| (p.high[a] - p.low[a]) / 2.);
    let put = |b: &mut [u8; 0x70], at: usize, v: &[u8]| b[at..at + v.len()].copy_from_slice(v);
    put(&mut b, 0, &((base + BOX_VTABLE) as u64).to_le_bytes());
    b[0x10] = 3;
    b[0x11] = 0x89;
    put(&mut b, 0x14, &(h[0] * h[0] + h[1] * h[1] + h[2] * h[2]).sqrt().to_le_bytes());
    put(&mut b, 0x18, &0xC21C_1AECu32.to_le_bytes());
    put(&mut b, 0x1C, &2u32.to_le_bytes());
    for a in 0..3 {
        put(&mut b, 0x20 + 4 * a, &h[a].to_le_bytes());
        put(&mut b, 0x30 + 4 * a, &(-h[a]).to_le_bytes());
    }
    put(&mut b, 0x2C, &0.04f32.to_le_bytes());
    put(&mut b, 0x3C, &HELD.to_le_bytes());
    for (i, v) in [0.226f32, 0.0417, 0.226, 0.392].iter().enumerate() {
        put(&mut b, 0x60 + 4 * i, &v.to_le_bytes());
    }
    b
}

/// A composite bound of `pieces`, as one block: header, child list, the two matrix lists, boxes.
/// The block's address is the composite's.
fn composite(base: usize, pieces: &[Piece]) -> Option<Block> {
    let n = pieces.len();
    if n == 0 || n > MOST_PIECES {
        return None;
    }
    let (list, now, before, boxes) = (0xB0, 0xB0 + (8 * n).next_multiple_of(16), 0, 0);
    let before = before + now + 0x40 * n;
    let boxes = boxes + before + 0x40 * n;
    let size = boxes + 0x70 * n;
    let mut owned = Block::new(size)?;
    let start = owned.as_ptr() as usize;
    let block: &mut [u8] = &mut owned;
    let put = |b: &mut [u8], at: usize, v: &[u8]| b[at..at + v.len()].copy_from_slice(v);
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for (i, p) in pieces.iter().enumerate() {
        put(block, boxes + 0x70 * i, &box_bytes(base, p));
        put(block, list + 8 * i, &((start + boxes + 0x70 * i) as u64).to_le_bytes());
        let c = [0, 1, 2].map(|a| (p.low[a] + p.high[a]) / 2.);
        let m: [f32; 16] = [1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., c[0], c[1], c[2], 1.];
        let m: Vec<u8> = m.iter().flat_map(|v| v.to_le_bytes()).collect();
        put(block, now + 0x40 * i, &m);
        put(block, before + 0x40 * i, &m);
        for a in 0..3 {
            lo[a] = lo[a].min(p.low[a]);
            hi[a] = hi[a].max(p.high[a]);
        }
    }
    let centre = [0, 1, 2].map(|a| (lo[a] + hi[a]) / 2.);
    let radius = (0..3).map(|a| ((hi[a] - lo[a]) / 2.).powi(2)).sum::<f32>().sqrt();
    put(block, 0, &((base + COMPOSITE_VTABLE) as u64).to_le_bytes());
    block[0x10] = 6;
    block[0x11] = 1;
    put(block, 0x14, &radius.to_le_bytes());
    for a in 0..3 {
        put(block, 0x20 + 4 * a, &hi[a].to_le_bytes());
        put(block, 0x30 + 4 * a, &lo[a].to_le_bytes());
        put(block, 0x40 + 4 * a, &centre[a].to_le_bytes());
        put(block, 0x50 + 4 * a, &centre[a].to_le_bytes());
    }
    put(block, 0x2C, &0.04f32.to_le_bytes());
    put(block, 0x3C, &HELD.to_le_bytes());
    for (off, v) in [(0x70, list), (0x78, now), (0x80, before)] {
        put(block, off, &((start + v) as u64).to_le_bytes());
    }
    put(block, 0x98, &(n as u16).to_le_bytes());
    put(block, 0x9A, &(n as u16).to_le_bytes());
    block[0x9C] = 4;
    Some(owned)
}

/// A composite's memory: ours until [`Block::publish`] hands it to the game for good; dropped
/// before that (an install refused), it is given back.
pub(super) struct Block {
    at: std::ptr::NonNull<u8>,
    layout: std::alloc::Layout,
}

/// Blocks made and neither published nor given back yet (for tests).
static UNPUBLISHED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

impl Block {
    fn new(size: usize) -> Option<Block> {
        if size == 0 {
            return None;
        }
        let layout = std::alloc::Layout::from_size_align(size, 16).ok()?;
        // SAFETY: a non-zero size.
        let at = std::ptr::NonNull::new(unsafe { std::alloc::alloc_zeroed(layout) })?;
        UNPUBLISHED.fetch_add(1, Ordering::Relaxed);
        Some(Block { at, layout })
    }
    /// The block given to the game: never given back (its bound is held far above what the
    /// game takes), so objects made with it keep it after a newer shape replaces it.
    fn publish(self) -> usize {
        let at = self.at.as_ptr() as usize;
        UNPUBLISHED.fetch_sub(1, Ordering::Relaxed);
        std::mem::forget(self);
        at
    }
}

impl std::ops::Deref for Block {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        // SAFETY: `layout.size()` bytes, allocated in `new`, ours alone until published.
        unsafe { std::slice::from_raw_parts(self.at.as_ptr(), self.layout.size()) }
    }
}

impl std::ops::DerefMut for Block {
    fn deref_mut(&mut self) -> &mut [u8] {
        // SAFETY: as `deref`.
        unsafe { std::slice::from_raw_parts_mut(self.at.as_ptr(), self.layout.size()) }
    }
}

impl Drop for Block {
    fn drop(&mut self) {
        UNPUBLISHED.fetch_sub(1, Ordering::Relaxed);
        // SAFETY: allocated in `new` with this layout, never published (publish forgets it).
        unsafe { std::alloc::dealloc(self.at.as_ptr(), self.layout) };
    }
}

// SAFETY: plain bytes, owned alone.
unsafe impl Send for Block {}

fn read<T: Copy>(at: usize) -> Option<T> {
    // SAFETY: readable just now; read only.
    crate::pool::readable(at, size_of::<T>()).then(|| unsafe { (at as *const T).read_unaligned() })
}

/// A composite we put on a model's drawable: which model, which shape, and the archetype the
/// game made with it (0: none yet). Every one is kept, the replaced ones too: what is on a
/// drawable is ours only if it is one of these, by address.
struct Published {
    key: u64,
    /// Which shape it is ([`generation`]).
    generation: u64,
    comp: usize,
    arch: usize,
    /// Times the game's maker ran for it and made no archetype, or our flags didn't hold.
    failed: u32,
    /// Its size.
    bytes: usize,
}

/// Everything we put on the game this run.
static PUBLISHED: Mutex<Vec<Published>> = Mutex::new(Vec::new());

/// Times the maker may run for one composite and make no archetype before it is left alone.
const MOST_TRIES: u32 = 3;
/// All the composites published this run together: past it, a new shape gets no collision. One
/// composite is made per model and shape, and used again each time the model streams back in.
const MOST_PUBLISHED: usize = 64 << 20;

/// Which shape `pieces` are: equal pieces, equal generation.
pub(super) fn generation(pieces: &[Piece]) -> u64 {
    // FNV-1a over the boxes' bits.
    pieces.iter().flat_map(|p| p.low.iter().chain(&p.high)).fold(0xCBF2_9CE4_8422_2325, |h, v| (h ^ u64::from(v.to_bits())).wrapping_mul(0x100_0000_01B3))
}

/// What to do with a model, from what is on it now (`on`: its drawable's bound, `arch`: its
/// archetype, `bound`: the bound that archetype holds) and what we put on the game before.
#[derive(Debug, PartialEq)]
enum Step {
    /// Nothing on it: put this shape's composite on (the one made before for this model and
    /// shape, else a new one) and make its archetype. A model the game streamed out and in again
    /// comes back like this, and gets the same composite again.
    Fresh,
    /// Ours, this shape, with its archetype and our flags on it: nothing to do.
    Done,
    /// Ours, this shape, with its archetype, but our flags aren't on it (they didn't hold, or
    /// something changed them): our flags again, never the maker.
    Flags,
    /// Ours, an older shape, with its archetype: this shape's composite on both.
    Swap,
    /// Ours, with no archetype (the maker made none, or the install stopped half way): the
    /// maker again, with this composite (`Some`) or this shape's for a new shape (`None`).
    Retry(Option<usize>),
    /// Not ours, or ours and given up on: left as it is.
    Keep(&'static str),
}

fn step(published: &[Published], key: u64, generation: u64, on: usize, arch: usize, bound: usize, flagged: bool) -> Step {
    let ours = published.iter().find(|p| p.key == key && p.comp == on && on != 0);
    match (on, arch, ours) {
        (0, 0, _) => Step::Fresh,
        (0, _, _) => Step::Keep("the model's physics is made already: no collision for it this run"),
        (_, _, None) => Step::Keep("the model has collision of its own: kept"),
        (_, 0, Some(p)) if p.failed >= MOST_TRIES => Step::Keep("the game made no archetype for it: left alone"),
        (_, 0, Some(p)) => Step::Retry((p.generation == generation).then_some(p.comp)),
        (_, _, Some(_)) if bound != on => Step::Keep("its archetype holds a bound not ours: kept"),
        (_, _, Some(p)) if p.generation == generation && flagged => Step::Done,
        (_, _, Some(p)) if p.generation == generation && p.failed >= MOST_TRIES => Step::Keep("our flags don't hold on its archetype: left alone"),
        (_, _, Some(p)) if p.generation == generation => Step::Flags,
        (_, _, Some(_)) => Step::Swap,
    }
}

/// Gives the model (`info`, its `drawable`) the collision `pieces`, if it has none of its own:
/// once per shape on what the model has now, again on a model streamed back in, a new shape for
/// objects made from then on (the old stays held for the objects that have it). What happened.
pub(super) fn install(base: usize, key: u64, info: usize, drawable: usize, pieces: &[Piece]) -> Result<String, &'static str> {
    if !ON.load(Ordering::Relaxed) || pieces.is_empty() {
        return Err("off");
    }
    if !(crate::pool::title() == Some(base) && [&MAKE_ARCHETYPE, &LOCK, &UNLOCK].into_iter().all(holds)) {
        return Err("not this game build: no collision");
    }
    let slot = drawable + 0xC8;
    if !(super::hook::writable(slot, 8) && super::hook::writable(info + 8, 8)) {
        return Err("model not writable: no collision");
    }
    // The lock is the image's own data (not heap memory): there to be read.
    if !crate::pool::readable(base + NATIVE_LOCK, 0x20) {
        return Err("not this game build: no collision");
    }
    let generation = generation(pieces);
    let mut published = PUBLISHED.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: every function was checked against its bytes for this build; the drawable, the
    // model info and the archetype are the title's writable memory (checked), read and written
    // only with the native lock held, as the game's own object setup does.
    unsafe {
        let lock: extern "system" fn(usize) = std::mem::transmute(base + LOCK.rva);
        let unlock: extern "system" fn(usize) = std::mem::transmute(base + UNLOCK.rva);
        let make: extern "system" fn(usize, u32) -> u8 = std::mem::transmute(base + MAKE_ARCHETYPE.rva);
        lock(base + NATIVE_LOCK);
        let r = locked(base, &mut published, key, generation, info, slot, pieces, make);
        unlock(base + NATIVE_LOCK);
        r
    }
}

/// [`install`], with the native lock held.
///
/// # Safety
/// The native lock held; `slot` (the drawable's +C8) and `info` + 8 writable; `make` the checked
/// archetype maker.
#[allow(clippy::too_many_arguments)]
unsafe fn locked(
    base: usize,
    published: &mut Vec<Published>,
    key: u64,
    generation: u64,
    info: usize,
    slot: usize,
    pieces: &[Piece],
    make: extern "system" fn(usize, u32) -> u8,
) -> Result<String, &'static str> {
    let on = read::<usize>(slot).unwrap_or(usize::MAX);
    let arch = read::<usize>(info + 8).unwrap_or(usize::MAX);
    let archetype = |a: usize| a != 0 && read::<usize>(a) == Some(base + ARCHETYPE_VTABLE) && super::hook::writable(a + 0x20, 0x10);
    let bound = if archetype(arch) { read::<usize>(arch + 0x20).unwrap_or(0) } else { 0 };
    let flagged = archetype(arch) && read::<[u32; 2]>(arch + 0x28) == Some([TYPE_FLAGS, INCLUDE_FLAGS]);
    // This model's composite for this shape: the one made before, else a new one in budget.
    let shape = |published: &mut Vec<Published>| -> Result<usize, &'static str> {
        if let Some(p) = published.iter().find(|p| p.key == key && p.generation == generation) {
            return Ok(p.comp);
        }
        let block = composite(base, pieces).ok_or("no memory for its collision")?;
        let bytes = block.len();
        if published.iter().map(|p| p.bytes).sum::<usize>() + bytes > MOST_PUBLISHED {
            return Err("this run's collision memory is used up: no collision for this shape");
        }
        let comp = block.publish();
        published.push(Published { key, generation, comp, arch: 0, failed: 0, bytes });
        Ok(comp)
    };
    // Records how it went for `comp`: on `a` with our flags, or one more failure.
    let note = |published: &mut Vec<Published>, comp: usize, a: Option<usize>| {
        if let Some(p) = published.iter_mut().find(|p| p.comp == comp) {
            p.arch = a.unwrap_or(0);
            if a.is_none() {
                p.failed += 1;
            }
        }
    };
    let made = |published: &mut Vec<Published>, comp: usize| -> Result<String, &'static str> {
        // SAFETY: the caller's: under the native lock, writable, the checked maker.
        unsafe { (slot as *mut usize).write_volatile(comp) };
        make(info, 1);
        let a = read::<usize>(info + 8).unwrap_or(0);
        let held = archetype(a) && read::<usize>(a + 0x20) == Some(comp) && flags(a);
        note(published, comp, held.then_some(a));
        if held { Ok(format!("{} box(es)", pieces.len())) } else { Err("the game made no archetype for it, or our flags didn't hold: collision may not hold the player") }
    };
    match step(published, key, generation, on, arch, bound, flagged) {
        Step::Done => Err("done"),
        Step::Keep(why) => Err(why),
        Step::Fresh | Step::Retry(None) => {
            let comp = shape(published)?;
            made(published, comp)
        }
        Step::Retry(Some(comp)) => made(published, comp),
        Step::Flags => {
            let held = flags(arch);
            note(published, on, held.then_some(arch));
            if held { Ok("our flags put back on its archetype".into()) } else { Err("our flags don't hold on its archetype") }
        }
        Step::Swap => {
            let comp = shape(published)?;
            // SAFETY: the caller's; the archetype checked writable just above.
            unsafe {
                (slot as *mut usize).write_volatile(comp);
                ((arch + 0x20) as *mut usize).write_volatile(comp);
            }
            let held = flags(arch);
            note(published, comp, held.then_some(arch));
            if held { Ok(format!("{} box(es), a new shape: objects made from now on have it", pieces.len())) } else { Err("its flags didn't hold") }
        }
    }
}

/// Our type and include flags on the archetype, read back: without them the player passes through.
fn flags(arch: usize) -> bool {
    if !super::hook::writable(arch + 0x28, 8) {
        return false;
    }
    // SAFETY: the archetype's, writable (checked), under the caller's native lock.
    unsafe {
        ((arch + 0x28) as *mut u32).write_volatile(TYPE_FLAGS);
        ((arch + 0x2C) as *mut u32).write_volatile(INCLUDE_FLAGS);
    }
    read::<[u32; 2]>(arch + 0x28) == Some([TYPE_FLAGS, INCLUDE_FLAGS])
}

/// Models with collision on now, by their newest composite.
pub(super) fn count() -> usize {
    let published = PUBLISHED.lock().unwrap_or_else(|e| e.into_inner());
    let mut keys: Vec<u64> = published.iter().filter(|p| p.arch != 0).map(|p| p.key).collect();
    keys.sort_unstable();
    keys.dedup();
    keys.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quad(lo: [f32; 2], hi: [f32; 2], z: f32) -> [[[f32; 3]; 3]; 2] {
        let [a, b, c, d] = [[lo[0], lo[1], z], [hi[0], lo[1], z], [hi[0], hi[1], z], [lo[0], hi[1], z]];
        [[a, b, c], [a, c, d]]
    }

    fn inside(ps: &[Piece], p: [f32; 3]) -> bool {
        ps.iter().any(|b| (0..3).all(|a| b.low[a] - 1e-4 <= p[a] && p[a] <= b.high[a] + 1e-4))
    }

    #[test]
    fn a_u_keeps_its_gap() {
        // A U of three 1 x 3 m floor strips, as two triangles each: the middle stays open.
        let mut t = Vec::new();
        for (lo, hi) in [([0., 0.], [1., 3.]), ([1., 0.], [2., 1.]), ([2., 0.], [3., 3.])] {
            t.extend(quad(lo, hi, 0.));
        }
        let p = pieces(&t);
        assert!(!p.is_empty() && p.len() <= MOST_PIECES);
        assert!(inside(&p, [0.5, 2.5, 0.]) && inside(&p, [2.5, 2.5, 0.]) && inside(&p, [1.5, 0.5, 0.]));
        assert!(!inside(&p, [1.5, 2.2, 0.]), "the U's gap is open");
    }

    #[test]
    fn a_flat_floor_is_one_thin_box() {
        let p = pieces(&quad([0., 0.], [4., 4.], 1.));
        assert_eq!(p.len(), 1, "a full grid merges into one box");
        assert!((p[0].high[2] - p[0].low[2]) >= 2. * THINNEST - 1e-6);
        assert!(inside(&p, [2., 2., 1.]));
    }

    #[test]
    fn nothing_odd_makes_pieces() {
        assert!(pieces(&[]).is_empty());
        assert!(pieces(&[[[f32::NAN, 0., 0.], [1., 0., 0.], [0., 1., 0.]]]).is_empty());
    }

    #[test]
    fn a_busy_shape_stays_under_the_most_pieces() {
        // A scatter of small triangles all over a 10 m cube: coarsened until it fits.
        let mut t = Vec::new();
        let mut s = 12345u32;
        let mut r = || {
            s = s.wrapping_mul(1_103_515_245).wrapping_add(12345);
            (s >> 8) as f32 / (1 << 24) as f32 * 10.
        };
        for _ in 0..4000 {
            let a = [r(), r(), r()];
            t.push([a, [a[0] + 0.05, a[1], a[2]], [a[0], a[1] + 0.05, a[2]]]);
        }
        let p = pieces(&t);
        assert!(!p.is_empty() && p.len() <= MOST_PIECES, "{} pieces", p.len());
        assert!(t.iter().all(|tri| inside(&p, tri[0])), "every triangle is held");
    }

    #[test]
    fn the_composite_block_is_laid_out_as_the_game_reads_it() {
        let ps = [Piece { low: [0., 0., 0.], high: [1., 1., 1.] }, Piece { low: [2., 0., 0.], high: [3., 1., 2.] }];
        let b = composite(0x1000, &ps).unwrap();
        let at = b.as_ptr() as usize;
        let q = |o: usize| u64::from_le_bytes(b[o..o + 8].try_into().unwrap()) as usize;
        let f = |o: usize| f32::from_le_bytes(b[o..o + 4].try_into().unwrap());
        assert_eq!(q(0), 0x1000 + COMPOSITE_VTABLE);
        assert_eq!((b[0x10], u16::from_le_bytes([b[0x9A], b[0x9B]])), (6, 2));
        assert_eq!([f(0x20), f(0x24), f(0x28)], [3., 1., 2.]);
        assert_eq!([f(0x30), f(0x34), f(0x38)], [0., 0., 0.]);
        let (list, now, before) = (q(0x70), q(0x78), q(0x80));
        assert!(list % 8 == 0 && now % 16 == 0 && before % 16 == 0);
        let child = q(list - at + 8);
        assert_eq!(q(child - at), 0x1000 + BOX_VTABLE);
        assert_eq!(f(child - at + 0x28), 1., "the second box is 2 m tall: half 1");
        assert_eq!([f(now - at + 0x70), f(now - at + 0x74), f(now - at + 0x78)], [2.5, 0.5, 1.], "its matrix puts it at its centre");
        assert_eq!(i32::from_le_bytes(b[0x3C..0x40].try_into().unwrap()), HELD);
    }

    #[test]
    fn a_shape_past_its_budget_is_one_box() {
        // One huge triangle on a fine grid would sample far more than the budget: one box.
        let t = [[[0., 0., 0.], [400., 0., 0.], [0., 400., 0.]]];
        let mut tiny = 10;
        assert!(grid(&t, [0.; 3], [400., 400., 0.], 0.08, &mut tiny).is_none(), "the budget runs out");
        let p = pieces(&t);
        assert!(!p.is_empty() && p.len() <= MOST_PIECES);
    }

    #[test]
    fn the_same_shape_is_the_same_generation() {
        let a = pieces(&quad([0., 0.], [1., 3.], 0.));
        let b = pieces(&quad([0., 0.], [1., 3.], 0.));
        let c = pieces(&quad([0., 0.], [2., 3.], 0.));
        assert_eq!(generation(&a), generation(&b));
        assert_ne!(generation(&a), generation(&c), "a new shape: a new generation");
    }

    #[test]
    fn install_refuses_off_another_build_and_writes_nothing() {
        // No title in tests: not this game build, nothing written to the made-up model.
        let mut model = [0usize; 0x40];
        let (info, drawable) = (model.as_mut_ptr() as usize, model.as_mut_ptr() as usize + 0x100);
        let p = pieces(&quad([0., 0.], [1., 1.], 0.));
        assert!(install(0x1_4000_0000, 1, info, drawable, &p).is_err());
        assert!(model.iter().all(|&v| v == 0));
        assert_eq!(count(), 0);
    }

    fn record(key: u64, generation: u64, comp: usize, arch: usize, failed: u32) -> Published {
        Published { key, generation, comp, arch, failed, bytes: 0x100 }
    }

    #[test]
    fn each_model_state_gets_its_step() {
        let p = [record(7, 1, 0x100, 0x200, 0), record(7, 2, 0x300, 0, 1), record(7, 3, 0x500, 0, MOST_TRIES)];
        // Streamed out and back in: nothing on it, whatever we put on the old one.
        assert_eq!(step(&p, 7, 1, 0, 0, 0, true), Step::Fresh, "the same shape on a fresh model goes on again");
        assert_eq!(step(&p, 7, 9, 0, 0, 0, true), Step::Fresh, "a new shape on a fresh model goes on");
        assert_eq!(step(&p, 7, 1, 0x100, 0x200, 0x100, true), Step::Done);
        assert_eq!(step(&p, 7, 9, 0x100, 0x200, 0x100, true), Step::Swap);
        assert_eq!(step(&p, 7, 1, 0x100, 0x200, 0x100, false), Step::Flags, "ours without our flags: the flags again, not Done");
        let tried = [record(7, 1, 0x100, 0, MOST_TRIES)];
        assert!(matches!(step(&tried, 7, 1, 0x100, 0x200, 0x100, false), Step::Keep(_)), "flags tried enough");
        assert_eq!(step(&p, 7, 2, 0x300, 0, 0, true), Step::Retry(Some(0x300)), "half made: the maker again, same composite");
        assert_eq!(step(&p, 7, 9, 0x300, 0, 0, true), Step::Retry(None), "half made, a new shape: a new composite");
        assert!(matches!(step(&p, 7, 3, 0x500, 0, 0, true), Step::Keep(_)), "tried enough");
        assert!(matches!(step(&p, 7, 1, 0x900, 0, 0, true), Step::Keep(_)), "a bound not ours");
        assert!(matches!(step(&p, 8, 1, 0x100, 0x200, 0x100, true), Step::Keep(_)), "ours, but another model's");
        assert!(matches!(step(&p, 7, 1, 0x100, 0x200, 0x999, true), Step::Keep(_)), "its archetype holds another bound");
        assert!(matches!(step(&p, 7, 1, 0, 0x200, 0, true), Step::Keep(_)), "physics made without us");
    }

    extern "system" fn makes_nothing(_info: usize, _x: u32) -> u8 {
        0
    }

    #[test]
    fn refusals_give_their_memory_back_and_retries_stop() {
        // Blocks made and dropped unpublished are given back.
        for _ in 0..1000 {
            drop(composite(0x1000, &[Piece { low: [0.; 3], high: [1.; 3] }]).unwrap());
        }
        assert!(UNPUBLISHED.load(Ordering::Relaxed) <= 1, "dropped blocks are given back");
        // A model whose maker makes nothing: one composite on it, tried MOST_TRIES times, then
        // left alone; a refusal with a bound not ours makes no block at all.
        let mut model = vec![0usize; 0x40];
        let (info, slot) = (model.as_mut_ptr() as usize, model.as_mut_ptr() as usize + 0x100);
        let ps = [Piece { low: [0.; 3], high: [1.; 3] }];
        let mut published = Vec::new();
        for _ in 0..MOST_TRIES + 2 {
            // SAFETY: `model` is ours and writable; no game lock in tests.
            let r = unsafe { locked(0x1000, &mut published, 5, generation(&ps), info, slot, &ps, makes_nothing) };
            assert!(r.is_err());
        }
        assert_eq!(published.len(), 1, "one composite, retried, never a second");
        assert_eq!(published[0].failed, MOST_TRIES);
        // The same model and shape streamed back in (a fresh model): the same composite again.
        let mut fresh = vec![0usize; 0x40];
        let (info2, slot2) = (fresh.as_mut_ptr() as usize, fresh.as_mut_ptr() as usize + 0x100);
        published[0].failed = 0;
        // SAFETY: as above.
        let _ = unsafe { locked(0x1000, &mut published, 5, generation(&ps), info2, slot2, &ps, makes_nothing) };
        assert_eq!(published.len(), 1, "streamed back in: no new composite");
        assert_eq!(fresh[0x20], published[0].comp, "the same composite on the fresh model");
        let mut other = vec![0usize; 0x40];
        other[0x20] = 0xDEAD_0000;
        let (info, slot) = (other.as_mut_ptr() as usize, other.as_mut_ptr() as usize + 0x100);
        let before = UNPUBLISHED.load(Ordering::Relaxed);
        // SAFETY: as above.
        let r = unsafe { locked(0x1000, &mut published, 6, generation(&ps), info, slot, &ps, makes_nothing) };
        assert!(r.is_err() && published.len() == 1 && UNPUBLISHED.load(Ordering::Relaxed) <= before.max(1));
    }
}
