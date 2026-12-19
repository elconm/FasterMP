//! Grown parts that leave their stock part's box: the boxes the game culls by, made to hold them.
//!
//! The game keeps a box and a sphere in a model's info (copied into each object when it is
//! placed) and in its drawable (looked at each frame), and a box per part in the model. With only
//! the stock ones, a larger shape vanishes as soon as its stock box leaves the view (seen live
//! 2026-12-18). Here, on the game's thread, the drawables of the models placed by map files are
//! walked; a part whose corner buffer holds one of our grown blocks has every box around it grown
//! to hold the shape, never shrunk: the model info's, the drawable's, the model's per-part pairs
//! and the part's corner buffer's (+50/+60). An object keeps the boxes it was made with, so map
//! objects fit their model right before they are made ([`super::fit_model`]).
//!
//! Every address is read only if readable, written only if writable, and the walk stops at the
//! first hop that isn't as expected.
use super::swaps::{bounds, layout};

/// The game's model keys, model infos and drawables (title RVAs, measured with the probe).
const MODELS: usize = 0x76D_5CD0;
const MODEL_TABLE: usize = 0x76D_5C98;
const DRAWABLES: usize = 0xA92_E7D0;

/// One grown corner block: its length, its first bytes (header and transform, the same in the
/// game's copy) and the shape's box in the part's own space.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Shape {
    pub len: usize,
    pub head: Vec<u8>,
    pub low: [f32; 3],
    pub high: [f32; 3],
    /// Its collision: convex boxes from the part's lod-0 triangles (none for other lods).
    pub pieces: std::sync::Arc<Vec<super::collision::Piece>>,
}

impl Shape {
    /// The shape of a grown corner block, if it reads as one.
    pub(super) fn of(block: &[u8]) -> Option<Shape> {
        let (n, _) = layout(block).ok()?;
        let (low, high) = bounds(block, n)?;
        Some(Shape { len: block.len(), head: block.get(..128)?.to_vec(), low, high, pieces: Default::default() })
    }
}

fn get<T: Copy>(at: usize) -> Option<T> {
    // SAFETY: readable just now; the game's memory, read only.
    crate::pool::readable(at, size_of::<T>()).then(|| unsafe { (at as *const T).read_unaligned() })
}
fn ptr(at: usize) -> Option<usize> {
    get::<usize>(at).filter(|p| *p > 0x1_0000 && *p < 0x7FFF_FFFF_FFFF)
}
fn slot(data: usize, stride: usize, bitmap: usize, index: u32) -> Option<usize> {
    let i = (index & 0x3F_FFFF) as usize;
    if i == 0x3F_FFFF || get::<u8>(bitmap + (i >> 3))? & (1 << (i & 7)) == 0 {
        return None;
    }
    Some(data + stride * i)
}
fn index_of(base: usize, key: u64) -> Option<u32> {
    let s = base + MODELS;
    let n = u64::from(get::<u32>(s + 4)?);
    let bucket = s + 8 + 0x58 * (key % n.max(1)) as usize;
    let (count, keys, indices) = (get::<u32>(bucket + 4)? as usize, ptr(bucket + 8)?, ptr(bucket + 0x18)?);
    (0..count.min(4096)).find(|i| get::<u64>(keys + i * 8) == Some(key)).and_then(|i| get::<u32>(indices + i * 4))
}
fn info(base: usize, index: u32) -> Option<usize> {
    let t = base + MODEL_TABLE;
    let (data, stride, bits) = (ptr(t)?, get::<u32>(t + 8)?, ptr(t + 0x28)?);
    ptr(slot(data, stride as usize, bits, index)?)
}
fn drawable(base: usize, info: usize) -> Option<usize> {
    if get::<u8>(info + 0x84)? & 0xF != 0xA {
        return None;
    }
    let t = base + DRAWABLES;
    let (data, stride, bits) = (ptr(t + 0x38)?, get::<u32>(t + 0x40)?, ptr(t + 0x60)?);
    ptr(slot(data, stride as usize, bits, get::<u32>(info + 0x58)?)?)
}

/// Grows the box (min at `at`, max at `at + 0x10`) to hold `low..high`. Whether it changed.
pub(super) fn grow_box(at: usize, low: [f32; 3], high: [f32; 3]) -> Option<bool> {
    if !super::hook::writable(at, 0x1C) {
        return None;
    }
    let mut changed = false;
    for a in 0..3 {
        let (lo, hi) = (get::<f32>(at + 4 * a)?, get::<f32>(at + 0x10 + 4 * a)?);
        if !lo.is_finite() || !hi.is_finite() || lo > hi {
            return None;
        }
        // SAFETY: writable, checked above.
        unsafe {
            if low[a] < lo {
                ((at + 4 * a) as *mut f32).write_unaligned(low[a]);
                changed = true;
            }
            if high[a] > hi {
                ((at + 0x10 + 4 * a) as *mut f32).write_unaligned(high[a]);
                changed = true;
            }
        }
    }
    Some(changed)
}

/// Whether `at` holds a box with some size (min at +0, max at +0x10): a title's buffer, not
/// bytes that only look like one.
pub(super) fn holds_box(at: usize) -> bool {
    let lane = |o: usize| get::<f32>(at + o).filter(|v| v.is_finite());
    let pairs: Option<Vec<(f32, f32)>> = (0..3).map(|a| Some((lane(4 * a)?, lane(0x10 + 4 * a)?))).collect();
    pairs.is_some_and(|p| p.iter().all(|(lo, hi)| lo <= hi) && p.iter().any(|(lo, hi)| lo < hi))
}

/// The sphere at `at` (centre, radius) made to hold the box after it (min at +0x10, max at +0x20),
/// as the game keeps them together. A sphere that holds the whole box from its own centre stays;
/// else it becomes the box's own.
fn fit_sphere(at: usize) -> Option<()> {
    if !super::hook::writable(at, 0x10) {
        return None;
    }
    let lo: [f32; 3] = [0, 1, 2].map(|a| get::<f32>(at + 0x10 + 4 * a).unwrap_or(f32::NAN));
    let hi: [f32; 3] = [0, 1, 2].map(|a| get::<f32>(at + 0x20 + 4 * a).unwrap_or(f32::NAN));
    let centre = [0, 1, 2].map(|a| (lo[a] + hi[a]) / 2.);
    let radius = (0..3).map(|a| (hi[a] - lo[a]).powi(2)).sum::<f32>().sqrt() / 2.;
    if !radius.is_finite() {
        return Some(());
    }
    // The box's farthest corner from the old sphere's own centre: a box off to one side can leave
    // it even when the old radius is the larger.
    let old: [f32; 3] = [0, 1, 2].map(|a| get::<f32>(at + 4 * a).unwrap_or(f32::NAN));
    let far = (0..3).map(|a| (lo[a] - old[a]).abs().max((hi[a] - old[a]).abs()).powi(2)).sum::<f32>().sqrt();
    if far <= get::<f32>(at + 12)? {
        return Some(());
    }
    // SAFETY: writable, checked above.
    unsafe {
        for (a, c) in centre.iter().enumerate() {
            ((at + 4 * a) as *mut f32).write_unaligned(*c);
        }
        ((at + 12) as *mut f32).write_unaligned(radius);
    }
    Some(())
}

/// The grown shape in the part whose corner buffer is `v`, if any.
/// Every shape of the buffer's length is tried: two parts may grow to the same length.
fn shape_at(v: usize, shapes: &[Shape]) -> Option<&Shape> {
    let len = get::<u32>(v + 8)? as usize * usize::from(get::<u16>(v + 12)? & 0xFFF);
    let memory = ptr(v + 0x18)?;
    let mut read: Option<Vec<u8>> = None;
    shapes.iter().filter(|s| s.len == len).find(|s| {
        let head = read.get_or_insert_with(|| {
            let mut b = vec![0; shapes.iter().filter(|s| s.len == len).map(|s| s.head.len()).max().unwrap_or(0)];
            if !crate::pool::copy(memory, &mut b) {
                b.clear();
            }
            b
        });
        head.len() >= s.head.len() && head[..s.head.len()] == s.head[..]
    })
}

/// A stock model's info and loaded drawable (0, 0 when it isn't found or loaded): a few reads.
pub(super) fn stock_drawable(base: usize, key: u64) -> (usize, usize) {
    let Some(info) = index_of(base, key).and_then(|i| info(base, i)) else { return (0, 0) };
    (info, drawable(base, info).unwrap_or(0))
}

/// What a part's box at `at` (min at +0, max at +0x10) reads as.
#[derive(Debug, PartialEq)]
enum PartBox {
    /// A box with some size, as a collision piece (thickened where flat).
    Solid(super::collision::Piece),
    /// Read whole, with no size: a part with nothing to collide with.
    Empty,
    /// Not readable, not finite or out of reach: not known yet.
    Unread,
}

/// The box at `at`, without an allocation.
fn part_box(at: usize) -> PartBox {
    let Some(raw) = get::<[f32; 8]>(at) else { return PartBox::Unread };
    let (low, high) = ([raw[0], raw[1], raw[2]], [raw[4], raw[5], raw[6]]);
    if low.iter().chain(&high).any(|v| !v.is_finite() || v.abs() > super::format::MOST_REACH) {
        return PartBox::Unread;
    }
    if !(0..3).all(|a| low[a] <= high[a]) {
        return PartBox::Unread;
    }
    if (0..3).all(|a| low[a] == high[a]) {
        return PartBox::Empty;
    }
    PartBox::Solid(super::collision::thick(super::collision::Piece { low, high }))
}

fn piece_at(at: usize) -> Option<super::collision::Piece> {
    match part_box(at) {
        PartBox::Solid(p) => Some(p),
        _ => None,
    }
}

/// At most this many part slots are looked at in one model's walk.
const MOST_PROBES: usize = 4096;

/// How far a walk over a model's parts got.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Walk {
    /// Every part seen: the pieces are the model's.
    Complete,
    /// Past a fixed limit (64 models, 256 parts in one, [`MOST_PROBES`] slots): the model is built
    /// that way, so every walk ends the same; its whole box stands for it for good.
    Capped,
    /// Something not read yet (a list, a model, a part, a box): its whole box for now, walked
    /// again later.
    NotYet,
}

/// A stock model placed solid by a map file: collision pieces from drawable `d`'s own boxes, and
/// how far the walk got ([`Walk`]). Its drawable carries no bound (see
/// [`super::collision`]) and its triangles are gone once it has loaded, but each finest-level
/// part's corner buffer keeps its box (+50/+60, in the model's own space): one piece per part, the
/// same box once. More boxes than [`MOST_PIECES`] are merged (neighbours into one box around them)
/// until they fit, so every part stays covered.
///
/// A walk that can't see every part takes the drawable's own box (+30/+40), one box around all of
/// it, so no part is left open: for good when the model is past a fixed limit ([`Walk::Capped`]),
/// for now when something isn't read yet ([`Walk::NotYet`]). So does a model with no part box. The
/// same box is found once each, through a set: no search over the ones found.
///
/// [`MOST_PIECES`]: super::collision::MOST_PIECES
pub(super) fn stock_pieces(d: usize) -> (Vec<super::collision::Piece>, Walk) {
    use super::collision::MOST_PIECES;
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut probes = 0;
    let walk = 'walk: {
        let Some(list) = ptr(d + 0x50) else { break 'walk Walk::NotYet };
        let (Some(models), Some(count)) = (ptr(list), get::<u16>(list + 8)) else { break 'walk Walk::NotYet };
        if count > 64 {
            break 'walk Walk::Capped;
        }
        // The limits first, from the counts alone: a capped model costs no part reads.
        let mut lists = [(0usize, 0usize); 64];
        for i in 0..usize::from(count) {
            let Some(model) = ptr(models + 8 * i) else { break 'walk Walk::NotYet };
            let (Some(n), Some(parts)) = (get::<u16>(model + 0x36), ptr(model + 8)) else { break 'walk Walk::NotYet };
            if n > 256 {
                break 'walk Walk::Capped;
            }
            probes += usize::from(n);
            if probes > MOST_PROBES {
                break 'walk Walk::Capped;
            }
            lists[i] = (parts, usize::from(n));
        }
        for &(parts, n) in &lists[..usize::from(count)] {
            for j in 0..n {
                let Some(v) = ptr(parts + 8 * j).and_then(|p| ptr(p + 8)) else { break 'walk Walk::NotYet };
                match part_box(v + 0x50) {
                    PartBox::Solid(p) => {
                        if seen.insert([p.low, p.high].map(|c| c.map(f32::to_bits))) {
                            out.push(p);
                        }
                    }
                    PartBox::Empty => {}
                    PartBox::Unread => break 'walk Walk::NotYet,
                }
            }
        }
        Walk::Complete
    };
    if out.is_empty() || walk != Walk::Complete {
        let whole: Vec<_> = piece_at(d + 0x30).into_iter().collect();
        // No box of its own to stand for it: nothing found yet.
        let walk = if whole.is_empty() { Walk::NotYet } else { walk };
        return (whole, walk);
    }
    if out.len() > MOST_PIECES {
        out = merged(out, MOST_PIECES);
    }
    (out, Walk::Complete)
}

/// `pieces` in at most `most` boxes, each around the pieces whose centres share a cell of a grid
/// made coarser until they fit: every piece stays inside one.
fn merged(pieces: Vec<super::collision::Piece>, most: usize) -> Vec<super::collision::Piece> {
    use super::collision::Piece;
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for p in &pieces {
        for a in 0..3 {
            lo[a] = lo[a].min(p.low[a]);
            hi[a] = hi[a].max(p.high[a]);
        }
    }
    let longest = (0..3).map(|a| hi[a] - lo[a]).fold(0f32, f32::max).max(1e-3);
    let mut cell = longest / (most as f32).cbrt();
    loop {
        let mut cells: std::collections::BTreeMap<[i64; 3], Piece> = Default::default();
        for p in &pieces {
            let at = [0, 1, 2].map(|a| (((p.low[a] + p.high[a]) / 2. - lo[a]) / cell).floor() as i64);
            cells.entry(at)
                .and_modify(|c| {
                    for a in 0..3 {
                        c.low[a] = c.low[a].min(p.low[a]);
                        c.high[a] = c.high[a].max(p.high[a]);
                    }
                })
                .or_insert(*p);
        }
        if cells.len() <= most || cell > longest * 2. {
            return cells.into_values().take(most.max(1)).collect();
        }
        cell *= 1.25;
    }
}

/// What [`fit`] did for one model.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Fitted {
    /// Grown parts found in its drawable.
    pub parts: usize,
    /// Its model info's box grew: objects placed before carry the old one.
    pub info_grew: bool,
    /// Its drawable's box grew (each time it loads).
    pub drawable_grew: bool,
    /// A grown part's corner buffer box grew (each time it loads).
    pub buffer_grew: bool,
    /// The model info and drawable walked (0 if not found).
    pub info: usize,
    pub drawable: usize,
    /// The collision pieces of its grown parts, each part once.
    pub pieces: Vec<super::collision::Piece>,
}

/// Grows the boxes of model `key` around the grown parts in its drawable.
pub(super) fn fit(base: usize, key: u64, shapes: &[Shape]) -> Fitted {
    let mut out = Fitted::default();
    let Some(info) = index_of(base, key).and_then(|i| info(base, i)) else { return out };
    let Some(d) = drawable(base, info) else { return out };
    (out.info, out.drawable) = (info, d);
    let mut solid: Vec<&std::sync::Arc<Vec<super::collision::Piece>>> = Vec::new();
    let (mut low, mut high) = ([f32::MAX; 3], [f32::MIN; 3]);
    for level in 0..4 {
        let Some(list) = ptr(d + 0x50 + 8 * level) else { continue };
        let (Some(models), Some(count)) = (ptr(list), get::<u16>(list + 8)) else { continue };
        for i in 0..usize::from(count).min(64) {
            let Some(model) = ptr(models + 8 * i) else { continue };
            let (Some(n), Some(parts)) = (get::<u16>(model + 0x36), ptr(model + 8)) else { continue };
            let n = usize::from(n).min(256);
            for j in 0..n {
                let Some(v) = ptr(parts + 8 * j).and_then(|p| ptr(p + 8)) else { continue };
                let Some(s) = shape_at(v, shapes) else { continue };
                out.parts += 1;
                if !s.pieces.is_empty() && !solid.iter().any(|p| std::sync::Arc::ptr_eq(p, &s.pieces)) {
                    solid.push(&s.pieces);
                    out.pieces.extend(s.pieces.iter().copied());
                }
                // The corner buffer's own box, min at +50 and max at +60.
                if grow_box(v + 0x50, s.low, s.high) == Some(true) {
                    out.buffer_grew = true;
                }
                if let Some(pairs) = ptr(model + 0x18) {
                    grow_box(pairs + 0x20 * (j + usize::from(n >= 2)), s.low, s.high);
                    if n >= 2 {
                        grow_box(pairs, s.low, s.high);
                    }
                }
                for a in 0..3 {
                    low[a] = low[a].min(s.low[a]);
                    high[a] = high[a].max(s.high[a]);
                }
            }
        }
    }
    if out.parts == 0 {
        return out;
    }
    if let Some(grew) = grow_box(d + 0x30, low, high) {
        fit_sphere(d + 0x20);
        out.drawable_grew = grew;
    }
    if let Some(grew) = grow_box(info + 0x30, low, high) {
        fit_sphere(info + 0x20);
        out.info_grew = grew;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Memory laid out as a loaded drawable: +30 its box, +50 its finest level's model list;
    /// each model's parts, each part's corner buffer with its box at +50.
    struct Fake(Vec<Vec<u8>>);
    impl Fake {
        fn block(&mut self, n: usize) -> usize {
            self.0.push(vec![0u8; n]);
            self.0.last().unwrap().as_ptr() as usize
        }
        fn put<T: Copy>(at: usize, v: T) {
            // SAFETY: inside a block this test made.
            unsafe { (at as *mut T).write_unaligned(v) }
        }
        fn boxed(at: usize, low: [f32; 3], high: [f32; 3]) {
            for a in 0..3 {
                Self::put(at + 4 * a, low[a]);
                Self::put(at + 0x10 + 4 * a, high[a]);
            }
        }
        /// A drawable with these models, each a list of part boxes.
        fn drawable(&mut self, own: Option<([f32; 3], [f32; 3])>, models: &[Vec<([f32; 3], [f32; 3])>]) -> usize {
            let d = self.block(0x60);
            if let Some((lo, hi)) = own {
                Self::boxed(d + 0x30, lo, hi);
            }
            let list = self.block(0x10);
            let array = self.block(8 * models.len().max(1));
            Self::put(d + 0x50, list);
            Self::put(list, array);
            Self::put(list + 8, models.len() as u16);
            for (i, parts) in models.iter().enumerate() {
                let model = self.block(0x40);
                let slots = self.block(8 * parts.len().max(1));
                Self::put(array + 8 * i, model);
                Self::put(model + 8, slots);
                Self::put(model + 0x36, parts.len() as u16);
                for (j, (lo, hi)) in parts.iter().enumerate() {
                    let (part, buffer) = (self.block(0x10), self.block(0x70));
                    Self::put(slots + 8 * j, part);
                    Self::put(part + 8, buffer);
                    Self::boxed(buffer + 0x50, *lo, *hi);
                }
            }
            d
        }
    }

    fn boxes(p: &[super::super::collision::Piece]) -> Vec<([f32; 3], [f32; 3])> {
        p.iter().map(|p| (p.low, p.high)).collect()
    }

    /// The corner buffer of `model`'s part `j`, as the walk finds it.
    fn buffer(d: usize, model: usize, j: usize) -> usize {
        let list = ptr(d + 0x50).unwrap();
        let m = ptr(ptr(list).unwrap() + 8 * model).unwrap();
        ptr(ptr(ptr(m + 8).unwrap() + 8 * j).unwrap() + 8).unwrap()
    }

    #[test]
    fn stock_pieces_from_part_boxes() {
        let mut f = Fake(Vec::new());
        let a = ([-0.5, -0.5, 0.], [0.5, 0.5, 2.]);
        let b = ([-1., -0.2, 0.], [1., 0.2, 0.]);
        let own = ([-9.; 3], [9.; 3]);
        // The same box in two models counts once; a flat one is thickened; an empty part is fine.
        let d = f.drawable(Some(own), &[vec![a, b], vec![a, ([0.; 3], [0.; 3])]]);
        let (p, walk) = stock_pieces(d);
        assert_eq!(walk, Walk::Complete);
        assert_eq!(p.len(), 2);
        assert_eq!((p[0].low, p[0].high), a);
        assert!(p[1].high[2] > p[1].low[2]);
        // No part with a box: the drawable's own, and that is the whole model.
        let d = f.drawable(Some(([-1., -2., 0.], [1., 2., 3.])), &[vec![([0.; 3], [0.; 3])]]);
        assert_eq!(stock_pieces(d), (vec![super::super::collision::Piece { low: [-1., -2., 0.], high: [1., 2., 3.] }], Walk::Complete));
        // Nothing at all: no pieces.
        assert!(stock_pieces(f.drawable(None, &[])).0.is_empty());
    }

    #[test]
    fn a_part_not_read_yet_takes_the_whole_box_until_it_is() {
        let mut f = Fake(Vec::new());
        let (a, own) = (([-0.5, -0.5, 0.], [0.5, 0.5, 2.]), ([-9.; 3], [9.; 3]));
        let d = f.drawable(Some(own), &[vec![a, ([f32::NAN; 3], [1.; 3])]]);
        // One part unread: never the other part's box alone, and not yet (walked again).
        assert_eq!((boxes(&stock_pieces(d).0), stock_pieces(d).1), (vec![own], Walk::NotYet));
        // Readable now: both parts, complete.
        Fake::boxed(buffer(d, 0, 1) + 0x50, [1., 1., 0.], [2., 2., 1.]);
        let (p, walk) = stock_pieces(d);
        assert_eq!(walk, Walk::Complete);
        assert_eq!(boxes(&p).len(), 2);
        // A part slot with no part in it is not read either.
        let d = f.drawable(Some(own), &[vec![a, a]]);
        let slots = ptr(ptr(ptr(ptr(d + 0x50).unwrap()).unwrap()).unwrap() + 8).unwrap();
        Fake::put(slots + 8, 0usize);
        assert_eq!((boxes(&stock_pieces(d).0), stock_pieces(d).1), (vec![own], Walk::NotYet));
        // No part list yet: the whole box, not yet.
        let d = f.drawable(Some(own), &[]);
        Fake::put(d + 0x50, 0usize);
        assert_eq!((boxes(&stock_pieces(d).0), stock_pieces(d).1), (vec![own], Walk::NotYet));
        // A part unread and no box of the model's own: nothing yet.
        let d = f.drawable(None, &[vec![([f32::NAN; 3], [1.; 3])]]);
        assert_eq!(stock_pieces(d), (vec![], Walk::NotYet));
    }

    #[test]
    fn past_any_list_limit_takes_the_whole_box_for_good() {
        let mut f = Fake(Vec::new());
        let own = ([-1., -1., 0.], [9., 300., 2.]);
        let parts = |n: usize| (0..n).map(|j| ([0., j as f32, 0.], [0.5, j as f32 + 0.5, 1.])).collect::<Vec<_>>();
        // 257 parts in one model, well under the slot budget: capped, the whole box for good.
        let d = f.drawable(Some(own), &[parts(257)]);
        assert_eq!((boxes(&stock_pieces(d).0), stock_pieces(d).1), (vec![own], Walk::Capped));
        // 65 models.
        let d = f.drawable(Some(own), &vec![parts(1); 65]);
        assert_eq!((boxes(&stock_pieces(d).0), stock_pieces(d).1), (vec![own], Walk::Capped));
        // 17 models of 256 slots: past MOST_PROBES.
        let d = f.drawable(Some(own), &vec![parts(256); 17]);
        assert_eq!((boxes(&stock_pieces(d).0), stock_pieces(d).1), (vec![own], Walk::Capped));
        // 256 parts: all walked.
        assert_eq!(stock_pieces(f.drawable(Some(own), &[parts(256)])).1, Walk::Complete);
    }

    #[test]
    fn a_capped_model_is_told_from_its_counts_without_reading_parts() {
        let mut f = Fake(Vec::new());
        let own = ([-1.; 3], [1.; 3]);
        let parts = |n: usize| (0..n).map(|j| ([0., j as f32, 0.], [0.5, j as f32 + 0.5, 1.])).collect::<Vec<_>>();
        // Every part box of the first models unreadable, and the last model past the slot budget:
        // capped all the same, so none of the unread parts was looked at.
        let d = f.drawable(Some(own), &vec![parts(256); 17]);
        for m in 0..16 {
            for j in 0..256 {
                Fake::boxed(buffer(d, m, j) + 0x50, [f32::NAN; 3], [1.; 3]);
            }
        }
        assert_eq!((boxes(&stock_pieces(d).0), stock_pieces(d).1), (vec![own], Walk::Capped));
        // The same two boxes many times over: each kept once.
        let d = f.drawable(Some(own), &vec![vec![([0.; 3], [1.; 3]), ([2.; 3], [3.; 3])]; 64]);
        assert_eq!(stock_pieces(d).0.len(), 2);
    }

    #[test]
    fn stock_pieces_over_the_cap_are_merged_and_cover_every_part() {
        use super::super::collision::MOST_PIECES;
        let mut f = Fake(Vec::new());
        let parts = |m: usize| (0..256).map(|j| ([m as f32, j as f32 * 0.1, 0.], [m as f32 + 0.5, j as f32 * 0.1 + 0.05, 1.])).collect::<Vec<_>>();
        // Three models of 256 distinct boxes: 768, merged to fit, none left open.
        let all: Vec<_> = (0..3).flat_map(parts).collect();
        let d = f.drawable(None, &[parts(0), parts(1), parts(2)]);
        let (p, walk) = stock_pieces(d);
        assert_eq!(walk, Walk::Complete);
        assert!(!p.is_empty() && p.len() <= MOST_PIECES, "{}", p.len());
        for (lo, hi) in all {
            assert!(p.iter().any(|q| (0..3).all(|a| q.low[a] <= lo[a] && q.high[a] >= hi[a])), "{lo:?} not covered");
        }
    }

    #[test]
    fn boxes_only_grow_and_spheres_follow() {
        // A sphere, then a box: as the game keeps them at +20/+30/+40.
        let mut rec = vec![0f32; 16];
        rec[..4].copy_from_slice(&[0., 0., 1., 1.2]);
        rec[4..7].copy_from_slice(&[-0.4, -0.4, 0.]);
        rec[8..11].copy_from_slice(&[0.4, 0.4, 2.2]);
        let at = rec.as_mut_ptr() as usize;
        assert_eq!(grow_box(at + 0x10, [-1., -0.2, 0.], [1., 0.2, 4.5]), Some(true));
        fit_sphere(at);
        assert_eq!(&rec[4..7], &[-1., -0.4, 0.]);
        assert_eq!(&rec[8..11], &[1., 0.4, 4.5]);
        assert!((rec[2] - 2.25).abs() < 1e-6 && rec[3] > 2.3);
        // Inside already: nothing changes, the sphere never shrinks.
        let before = rec.clone();
        assert_eq!(grow_box(at + 0x10, [0.; 3], [0.1; 3]), Some(false));
        fit_sphere(at);
        assert_eq!(rec, before);
        // Grown to one side only: the old sphere is larger than the new box's but no longer holds
        // it from where it is, so it follows the box.
        let mut one = vec![0f32; 16];
        one[..4].copy_from_slice(&[0., 0., 0., 3.]);
        one[4..7].copy_from_slice(&[-0.5, -0.5, -0.5]);
        one[8..11].copy_from_slice(&[0.5, 0.5, 0.5]);
        let o = one.as_mut_ptr() as usize;
        assert_eq!(grow_box(o + 0x10, [0., 0., 0.], [4., 0.5, 0.5]), Some(true));
        fit_sphere(o);
        let (c, r) = ([one[0], one[1], one[2]], one[3]);
        assert!(r < 3. || c != [0., 0., 0.], "the old sphere would leave x = 4 out");
        for corner in [[-0.5, -0.5, -0.5], [4., 0.5, 0.5], [4., -0.5, -0.5]] {
            let d = (0..3).map(|a| (corner[a] - c[a]).powi(2)).sum::<f32>().sqrt();
            assert!(d <= r + 1e-5, "{corner:?} outside the sphere ({c:?}, {r})");
        }
        // Not a box: left alone.
        rec[4] = f32::NAN;
        assert_eq!(grow_box(at + 0x10, [-9.; 3], [9.; 3]), None);
    }

    #[test]
    fn a_grown_part_is_known_by_its_block() {
        let block: Vec<u8> = (0..200u8).collect();
        let shape = Shape { len: 200, head: block[..128].to_vec(), low: [0.; 3], high: [1.; 3], pieces: Default::default() };
        // A buffer of the game's: count, stride, then where its bytes are.
        let mut buffer = [0u8; 0x20];
        buffer[8..12].copy_from_slice(&50u32.to_le_bytes());
        buffer[12..14].copy_from_slice(&0xF004u16.to_le_bytes());
        buffer[0x18..0x20].copy_from_slice(&(block.as_ptr() as usize).to_le_bytes());
        let shapes = [shape];
        assert!(shape_at(buffer.as_ptr() as usize, &shapes).is_some());
        let other: Vec<u8> = (1..201u8).collect();
        buffer[0x18..0x20].copy_from_slice(&(other.as_ptr() as usize).to_le_bytes());
        assert!(shape_at(buffer.as_ptr() as usize, &shapes).is_none());
        // Two parts grown to the same length: each buffer is known as its own, whichever is first.
        let second = Shape { len: 200, head: other[..128].to_vec(), low: [2.; 3], high: [3.; 3], pieces: Default::default() };
        let both = [shapes[0].clone(), second];
        assert_eq!(shape_at(buffer.as_ptr() as usize, &both).map(|s| s.low), Some([2.; 3]));
        buffer[0x18..0x20].copy_from_slice(&(block.as_ptr() as usize).to_le_bytes());
        assert_eq!(shape_at(buffer.as_ptr() as usize, &both).map(|s| s.low), Some([0.; 3]));
    }
}
