//! Parts of any size: whole blocks of our own, laid out as the title lays out its own, which the
//! title copies into memory it allocates and owns (`hook::Found::Grow`). Nothing here has to fit a
//! stock part's corner or triangle counts or its clusters: the part gets clusters of its own.
//!
//! The corner block keeps the stock header (its transform, so the same box) with three planes:
//! packed positions, octahedral normals and the surface word, which each corner takes from the
//! stock corner nearest to it. The triangle block is the stock form: a header of counts, one
//! 16-byte head per cluster (at most 126 corners and 76 triangles), a word per triangle with the
//! cluster in its top bits, then an identity remap.
#![forbid(unsafe_code)]
use super::format::Part;
use super::swaps::{code, layout, oct, word};
use std::collections::HashMap;

type R<T> = Result<T, &'static str>;

const CLUSTER_CORNERS: usize = 126;
const CLUSTER_TRIANGLES: usize = 76;
const MOST_CLUSTERS: usize = 2048;
/// Corner and triangle starts are 16-bit in a cluster's head, and so is the remap.
const MOST_START: usize = 65_535;

/// A part cut into clusters: which part corner each slot is, and each cluster's triangles as
/// slots local to it. Made once from the part alone.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Plan {
    slots: Vec<u32>,
    /// Corners and triangles of each cluster, in order.
    clusters: Vec<(usize, usize)>,
    faces: Vec<[u8; 3]>,
}

impl Plan {
    /// Clusters, triangles and corners, as the title's table holds them.
    pub(super) fn counts(&self) -> [u32; 3] {
        [self.clusters.len() as u32, self.faces.len() as u32, self.slots.len() as u32]
    }

    fn close(&mut self, first_slot: usize, faces: usize) {
        if faces == 0 {
            return;
        }
        // Even, and at least four: as every stock cluster is.
        let fill = self.slots[first_slot];
        while self.slots.len() - first_slot < 4 || !(self.slots.len() - first_slot).is_multiple_of(2) {
            self.slots.push(fill);
        }
        self.clusters.push((self.slots.len() - first_slot, faces));
    }

    /// At least `corners` slots in all: clusters of copies of the first corner with one empty
    /// triangle each, so every slot is in a cluster. A grown block never has fewer corners than
    /// the stock one, which the title may still read with the stock counts.
    pub(super) fn padded(&self, corners: usize) -> R<Plan> {
        let mut p = self.clone();
        while p.slots.len() < corners {
            let first = p.slots.len();
            let take = (corners - first).clamp(4, CLUSTER_CORNERS);
            p.slots.extend(std::iter::repeat_n(p.slots[0], take));
            p.faces.push([0; 3]);
            p.close(first, 1);
        }
        p.check()?;
        Ok(p)
    }

    fn check(&self) -> R<()> {
        if self.clusters.is_empty() || self.clusters.len() > MOST_CLUSTERS {
            return Err("too many clusters for one part (at most 2048)");
        }
        let (mut vi, mut ti) = (0, 0);
        for &(nv, nt) in &self.clusters {
            if vi > MOST_START || ti > MOST_START {
                return Err("part too big: at most about 65,000 corners and triangles");
            }
            vi += nv;
            ti += nt;
        }
        if vi > MOST_START || (vi, ti) != (self.slots.len(), self.faces.len()) {
            return Err("part too big: at most about 65,000 corners and triangles");
        }
        Ok(())
    }
}

/// Cuts a part into clusters in its own triangle order: a cluster closes when the next triangle
/// would bring it past 126 corners or 76 triangles. Corners shared across clusters are repeated.
pub(super) fn plan(p: &Part) -> R<Plan> {
    if p.triangles.is_empty() || p.corners.len() < 3 {
        return Err("a part needs corners and triangles");
    }
    let mut plan = Plan::default();
    let mut local: HashMap<u32, u8> = HashMap::new();
    let (mut first, mut faces) = (0, 0);
    for t in &p.triangles {
        if t.iter().any(|&i| i as usize >= p.corners.len()) {
            return Err("triangle references a missing corner");
        }
        let mut new = 0;
        for (k, i) in t.iter().enumerate() {
            if !local.contains_key(i) && !t[..k].contains(i) {
                new += 1;
            }
        }
        // Room for the new corners and one more for an even count.
        if faces == CLUSTER_TRIANGLES || local.len() + new > CLUSTER_CORNERS - 1 {
            plan.close(first, faces);
            local.clear();
            first = plan.slots.len();
            faces = 0;
        }
        let mut face = [0u8; 3];
        for (f, &i) in face.iter_mut().zip(t) {
            let next = (plan.slots.len() - first) as u8;
            *f = *local.entry(i).or_insert_with(|| {
                plan.slots.push(i);
                next
            });
        }
        plan.faces.push(face);
        faces += 1;
    }
    plan.close(first, faces);
    plan.check()?;
    Ok(plan)
}

/// The corner block for `plan` (padded already), made over the stock corner block: its header and
/// box, three planes, at least as long as the stock block.
pub(super) fn corners(plan: &Plan, p: &Part, stock: &[u8], s: super::format::Stock) -> R<Vec<u8>> {
    let (n0, formats) = layout(stock)?;
    if formats != [0x42, 0x26, 0x21, 0, 0] {
        return Err("the stock part has more planes than corners, normals and surface");
    }
    let n = plan.slots.len();
    if n < n0 {
        return Err("fewer corners than the stock part");
    }
    let (stock_normals, stock_surface) = ((word(stock, 8)? >> 7) as usize, (word(stock, 4)? >> 7) as usize);
    let stock_word = |plane: usize, i: usize| word(stock, plane + 4 * i);
    let mut out = stock[..128].to_vec();
    let d = |at: usize, format: u32| ((at as u32) << 7) | format;
    for (k, w) in [d(128, 0x42), d(128 + 12 * n, 0x26), d(128 + 8 * n, 0x21), 0, 0, 0, 0, 0].into_iter().enumerate() {
        out[4 * k..4 * k + 4].copy_from_slice(&w.to_le_bytes());
    }
    // The stock box and transform when every corner fits them, else a transform of our own over
    // the part's own box: then the shape may be larger than the stock one.
    let used = || plan.slots.iter().map(|&i| p.corners[i as usize].position);
    let own = if used().all(|v| code(stock, v, s).is_ok()) {
        s
    } else {
        let (mut low, mut high) = ([f32::MAX; 3], [f32::MIN; 3]);
        for v in used() {
            for a in 0..3 {
                low[a] = low[a].min(v[a]);
                high[a] = high[a].max(v[a]);
            }
        }
        for a in 0..3 {
            let most = if a == 0 { 65535. } else { 16_777_215. };
            let step = ((high[a] - low[a]) / most).max(1e-7) * 1.0001;
            out[96 + 4 * (2 - a)..100 + 4 * (2 - a)].copy_from_slice(&low[a].to_bits().to_le_bytes());
            out[96 + 4 * (6 - a)..100 + 4 * (6 - a)].copy_from_slice(&step.to_bits().to_le_bytes());
            high[a] = low[a] + step * most;
        }
        super::format::Stock { low, high, ..s }
    };
    // Where the stock corners are, for the surface each of ours takes.
    let stock_at: Vec<[f32; 3]> = {
        let f = |j: usize| word(stock, 96 + 4 * j).map(f32::from_bits).unwrap_or(0.);
        (0..n0)
            .map(|i| {
                let u = u64::from_le_bytes(stock[128 + 8 * i..136 + 8 * i].try_into().unwrap_or_default());
                let q = [(u >> 48) as f32, (((u >> 32) & 0xffff) << 8 | (u & 255)) as f32, ((u >> 8) & 0xff_ffff) as f32];
                [0, 1, 2].map(|a| f(2 - a) + f(6 - a) * q[a])
            })
            .collect()
    };
    out.resize(128 + 16 * n, 0);
    // Each part corner once: its code, normal word and surface word.
    let mut done: HashMap<u32, (u64, u32, u32)> = HashMap::new();
    for (slot, &i) in plan.slots.iter().enumerate() {
        let (packed, normal, surface) = match done.get(&i) {
            Some(&v) => v,
            None => {
                let c = &p.corners[i as usize];
                let packed = code(&out, c.position, own)?;
                let o = oct(c.normal);
                let near = |f: &dyn Fn(usize) -> f32| (0..n0).min_by(|&x, &y| f(x).total_cmp(&f(y))).unwrap_or(0);
                // The top bits of a normal word go with the normal: those of the stock corner
                // facing most nearly the same way.
                let facing = near(&|j| {
                    let w = stock_word(stock_normals, j).unwrap_or(0);
                    ((w & 1023) as f32 - (o & 1023) as f32).abs() + ((w >> 10 & 1023) as f32 - (o >> 10 & 1023) as f32).abs()
                });
                let closest = near(&|j| (0..3).map(|a| (stock_at[j][a] - c.position[a]).powi(2)).sum());
                let v = (packed, stock_word(stock_normals, facing)? & !0xfffff | o, stock_word(stock_surface, closest)?);
                done.insert(i, v);
                v
            }
        };
        out[128 + 8 * slot..136 + 8 * slot].copy_from_slice(&packed.to_le_bytes());
        let (nw, sw) = (128 + 8 * n + 4 * slot, 128 + 12 * n + 4 * slot);
        out[nw..nw + 4].copy_from_slice(&normal.to_le_bytes());
        out[sw..sw + 4].copy_from_slice(&surface.to_le_bytes());
    }
    if out.len() < stock.len() {
        out.resize(stock.len(), 0);
    }
    Ok(out)
}

/// The triangle block for `plan`, with the stock part's cluster flags and bounds words.
pub(super) fn triangles(plan: &Plan, stock: &[u8]) -> R<Vec<u8>> {
    let k0 = word(stock, 0)? ^ 0x8000_0000;
    if !(1..=MOST_CLUSTERS as u32).contains(&k0) {
        return Err("unknown stock triangle header");
    }
    let (flags, b0, b1) = (word(stock, 12)? & 0xffff_0000, word(stock, 20)?, word(stock, 24)?);
    let [k, t, n] = plan.counts();
    let mut out = Vec::with_capacity(12 + 16 * k as usize + 4 * t as usize + 2 * n as usize + 2);
    for w in [0x8000_0000 | k, t, n] {
        out.extend_from_slice(&w.to_le_bytes());
    }
    let (mut vi, mut ti) = (0usize, 0usize);
    for &(nv, nt) in &plan.clusters {
        for w in [flags | ((nt as u32 - 1) << 7) | (nv as u32 - 1), (vi | ti << 16) as u32, b0, b1] {
            out.extend_from_slice(&w.to_le_bytes());
        }
        vi += nv;
        ti += nt;
    }
    let mut cluster = 0;
    let mut left = plan.clusters[0].1;
    for f in &plan.faces {
        while left == 0 {
            cluster += 1;
            left = plan.clusters[cluster].1;
        }
        left -= 1;
        let w = (cluster as u32) << 21 | u32::from(f[2]) << 14 | u32::from(f[1]) << 7 | u32::from(f[0]);
        out.extend_from_slice(&w.to_le_bytes());
    }
    for i in 0..n as u16 {
        out.extend_from_slice(&i.to_le_bytes());
    }
    out.resize(out.len().next_multiple_of(4), 0);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::super::format::{Corner, Fingerprint, Stock, Target};
    use super::super::hook::{Find, Found, Site, Table};
    use super::super::swaps::{Lazy, bounds, faces, header};
    use super::*;

    /// A stock corner block of `n` corners in the box 0..1 (code steps of 1/1000), three planes.
    fn stock_corners(n: usize) -> Vec<u8> {
        let mut b = vec![0u8; 128 + 16 * n];
        let d = |at: usize, f: u32| ((at as u32) << 7) | f;
        for (k, w) in [d(128, 0x42), d(128 + 12 * n, 0x26), d(128 + 8 * n, 0x21)].into_iter().enumerate() {
            b[4 * k..4 * k + 4].copy_from_slice(&w.to_le_bytes());
        }
        for j in 0..3 {
            b[96 + 4 * j..100 + 4 * j].copy_from_slice(&0f32.to_bits().to_le_bytes());
            b[112 + 4 * j..116 + 4 * j].copy_from_slice(&0.001f32.to_bits().to_le_bytes());
        }
        for i in 0..n {
            b[128 + 8 * n + 4 * i..132 + 8 * n + 4 * i].copy_from_slice(&0x9000_0000u32.to_le_bytes());
            b[128 + 12 * n + 4 * i..132 + 12 * n + 4 * i].copy_from_slice(&(0xff00_ffffu32 | (i as u32 % 2) << 16).to_le_bytes());
        }
        b
    }
    fn stock_triangles(n: u32) -> Vec<u8> {
        let mut b = Vec::new();
        for w in [0x8000_0001u32, 1, n, 0x1234_0000 | 3, 0, 0xAAAA, 0xBBBB, 0x0002_0100] {
            b.extend_from_slice(&w.to_le_bytes());
        }
        for i in 0..n as u16 {
            b.extend_from_slice(&i.to_le_bytes());
        }
        b
    }
    fn box_stock() -> Stock {
        let fp = Fingerprint { sha256: [0; 32], len: 1 };
        Stock { target: Target { lod: 0, part: 0, vertices: fp, indices: fp }, low: [0.; 3], high: [1.001; 3] }
    }
    /// A grid of `w` by `w` squares: many more corners and triangles than any one cluster holds.
    fn grid(w: usize) -> Part {
        let s = box_stock();
        let at = |i: usize, j: usize| (i * (w + 1) + j) as u32;
        let mut corners = Vec::new();
        for i in 0..=w {
            for j in 0..=w {
                corners.push(Corner { position: [i as f32 / w as f32, j as f32 / w as f32, 0.5], normal: [0., 0., 1.], rgba: [255; 4] });
            }
        }
        let mut triangles = Vec::new();
        for i in 0..w {
            for j in 0..w {
                triangles.push([at(i, j), at(i + 1, j), at(i + 1, j + 1)]);
                triangles.push([at(i + 1, j + 1), at(i, j + 1), at(i, j)]);
            }
        }
        Part { target: s.target, corners, triangles }
    }

    #[test]
    fn clusters_hold_their_limits_and_every_triangle() {
        let p = grid(60);
        let plan = plan(&p).unwrap();
        assert!(plan.clusters.len() > 1);
        for &(nv, nt) in &plan.clusters {
            assert!((4..=126).contains(&nv) && nv % 2 == 0 && (1..=76).contains(&nt));
        }
        // Each triangle, read back through its cluster, is the part's own.
        let (mut vi, mut ti) = (0, 0);
        for &(nv, nt) in &plan.clusters {
            for (f, t) in plan.faces[ti..ti + nt].iter().zip(&p.triangles[ti..ti + nt]) {
                assert!(f.iter().all(|&l| (l as usize) < nv));
                assert_eq!(f.map(|l| plan.slots[vi + l as usize]), *t);
            }
            vi += nv;
            ti += nt;
        }
        assert_eq!(plan.counts(), [plan.clusters.len() as u32, 7200, plan.slots.len() as u32]);
    }

    #[test]
    fn blocks_read_back_as_the_title_reads_them() {
        let p = grid(60);
        let s = box_stock();
        let (sc, st) = (stock_corners(142), stock_triangles(142));
        let plan = plan(&p).unwrap().padded(142).unwrap();
        let c = corners(&plan, &p, &sc, s).unwrap();
        let (n, _) = layout(&c).unwrap();
        assert_eq!(n, plan.slots.len());
        let (low, high) = bounds(&c, n).unwrap();
        assert!(low.iter().zip(high).all(|(l, h)| (0.0..=1.0).contains(l) && (0.0..=1.0001).contains(&h)));
        // Normals keep the stock top bits; surfaces come from stock corners.
        let w = |at: usize| word(&c, at).unwrap();
        assert_eq!(w(128 + 8 * n) >> 20, 0x900);
        assert!(w(128 + 12 * n) & 0xff00_ffff == 0xff00_ffff);

        let t = triangles(&plan, &st).unwrap();
        assert_eq!(header(&t, n).unwrap(), (plan.clusters.len(), 7200));
        assert_eq!(word(&t, 12).unwrap() & 0xffff_0000, 0x1234_0000);
        // The stock reader takes the block whole: every triangle in its cluster's range, every
        // corner in a cluster, identity remap. Written again with the same faces, it is unchanged.
        let global: Vec<[u32; 3]> = {
            let (mut out, mut vi) = (Vec::new(), 0);
            let mut ti = 0;
            for &(nv, nt) in &plan.clusters {
                out.extend(plan.faces[ti..ti + nt].iter().map(|f| f.map(|l| (vi + l as usize) as u32)));
                vi += nv;
                ti += nt;
            }
            out
        };
        let mut again = t.clone();
        faces(&mut again, n, &global).unwrap();
        assert_eq!(again, t);
    }

    #[test]
    fn small_parts_are_padded_to_the_stock_count() {
        let mut p = grid(1);
        p.triangles.truncate(1);
        let plan = plan(&p).unwrap();
        assert_eq!(plan.clusters, vec![(4, 1)]);
        let big = plan.padded(300).unwrap();
        assert!(big.slots.len() >= 300 && big.clusters.iter().all(|&(nv, nt)| nv <= 126 && nt >= 1));
        let c = corners(&big, &p, &stock_corners(300), box_stock()).unwrap();
        assert!(c.len() >= stock_corners(300).len());
    }

    /// A part's table, as the hook would read it.
    struct Fake(std::sync::Mutex<Option<Table>>);
    impl Site for Fake {
        fn corners(&self, stock: u32) -> Option<Table> {
            self.triangles().filter(|t| t.corners == stock)
        }
        fn triangles(&self) -> Option<Table> {
            *self.0.lock().unwrap()
        }
    }

    #[test]
    fn a_larger_part_goes_in_grown_through_the_finder() {
        let (sc, st) = (stock_corners(142), stock_triangles(142));
        let key = |b: &[u8]| Fingerprint { sha256: super::super::watch::digest(b), len: b.len() as u32 };
        let mut s = box_stock();
        s.target.vertices = key(&sc);
        s.target.indices = key(&st);
        let mut p = grid(60);
        p.target = s.target;
        let mut lazy = Lazy::default();
        lazy.add(&p, s).unwrap();
        let stock = Fake(Some(Table::of([1, 1, 142])).into());
        let grown = |f: Found<'_>| match f {
            Found::Grow(g) => Some(g.len()),
            _ => None,
        };
        assert_eq!(grown(lazy.find(&st, true, &stock)), None, "triangles before their corners: stock");
        let c = grown(lazy.find(&sc, true, &stock)).expect("corners grown");
        let t = grown(lazy.find(&st, true, &stock)).expect("triangles grown");
        assert!(c > sc.len() && t > st.len());
        assert!(lazy.status().contains("grown") && lazy.status().contains("7200 triangles"), "{}", lazy.status());
        // A table that is neither stock nor ours: the triangles stay stock and it is said.
        assert!(grown(lazy.find(&sc, true, &stock)).is_some());
        let other = Fake(Some(Table::of([5, 5, 142])).into());
        assert_eq!(grown(lazy.find(&st, true, &other)), None);
        assert!(lazy.status().contains("1 grown corners without their triangles"));
        // No table to put counts in: fitted in place as before (here too big: collapsed).
        assert!(matches!(lazy.find(&sc, true, &Fake(None.into())), Found::Write(_)));
    }

    #[test]
    fn what_cant_be_made_is_said() {
        let p = grid(4);
        let mut five = stock_corners(8);
        five[12..16].copy_from_slice(&(((128 + 16 * 8) << 7 | 0x28) as u32).to_le_bytes());
        assert!(corners(&plan(&p).unwrap().padded(8).unwrap(), &p, &five, box_stock()).is_err());
        // Outside the stock box: a transform of its own, and every corner reads back.
        let mut outside = p.clone();
        outside.corners[0].position = [3., -2., 7.5];
        let c = corners(&plan(&outside).unwrap().padded(8).unwrap(), &outside, &stock_corners(8), box_stock()).unwrap();
        let (n, _) = layout(&c).unwrap();
        let (low, high) = bounds(&c, n).unwrap();
        assert!((low[1] + 2.).abs() < 1e-3 && (high[0] - 3.).abs() < 1e-3 && (high[2] - 7.5).abs() < 1e-3, "{low:?} {high:?}");
        assert!(plan(&grid(250)).is_err(), "more than 65,535 corners after clustering");
    }
}
