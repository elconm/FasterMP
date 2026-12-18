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
}

impl Shape {
    /// The shape of a grown corner block, if it reads as one.
    pub(super) fn of(block: &[u8]) -> Option<Shape> {
        let (n, _) = layout(block).ok()?;
        let (low, high) = bounds(block, n)?;
        Some(Shape { len: block.len(), head: block.get(..128)?.to_vec(), low, high })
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
}

/// Grows the boxes of model `key` around the grown parts in its drawable.
pub(super) fn fit(base: usize, key: u64, shapes: &[Shape]) -> Fitted {
    let mut out = Fitted::default();
    let Some(info) = index_of(base, key).and_then(|i| info(base, i)) else { return out };
    let Some(d) = drawable(base, info) else { return out };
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
        let shape = Shape { len: 200, head: block[..128].to_vec(), low: [0.; 3], high: [1.; 3] };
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
        let second = Shape { len: 200, head: other[..128].to_vec(), low: [2.; 3], high: [3.; 3] };
        let both = [shapes[0].clone(), second];
        assert_eq!(shape_at(buffer.as_ptr() as usize, &both).map(|s| s.low), Some([2.; 3]));
        buffer[0x18..0x20].copy_from_slice(&(block.as_ptr() as usize).to_le_bytes());
        assert_eq!(shape_at(buffer.as_ptr() as usize, &both).map(|s| s.low), Some([0.; 3]));
    }
}
