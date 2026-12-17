//! The game's own parts near the player, by model key: what a map file's
//! `hide` entry can take out (`mod sixm parts`).
//!
//! The parts come from the spatial query the game's model hide runs over its
//! sphere (title+0x637630, called as title+0x2761C20 calls it), with a callback
//! of ours that reads each part's model key the way the hide's own callback
//! does (`[part+20h]+60h`) and its type (`[part+B4h] >> 1 & 31`). Where a part
//! stands is read from its transform (`[part+38h]+90h`, else `[part+F0h]`),
//! found by scanning the parts of a pier against the query's sphere
//! (2026-12-17); a place that does not read as one is left out.

use crate::game_notice::{Code, holds};
use crate::pool;
use larp_mod_api::natives as n;
use larp_mod_api::{Args, Mod, Vector3, game};
use std::sync::Mutex;

const QUERY: Code = Code { rva: 0x63_7630, bytes: "E9 0B 00 00 00 CC" };
const QUERY_BODY: Code = Code { rva: 0x63_7640, bytes: "56 57 53 48 83 EC 50" };
/// The hide's own callback: the part layout we read is the one it reads.
const HIDE_CALLBACK: Code = Code { rva: 0x276_1CE0, bytes: "41 57 41 56 41 55 41 54 56 57 55 53 48 83 EC 28 48 85 C9" };
/// A table the hide passes to the query.
const QUERY_TABLE: usize = 0xAAD_4060;
/// The most parts one query keeps.
const MOST: usize = 4096;
/// The largest sphere asked about (m).
pub const MOST_RADIUS: f32 = 50.0;

/// One part of the game's own.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Part {
    pub model: u64,
    /// 12: the map's own parts (posts, signs, piers); others the game's own
    /// types (the player's own body among them).
    pub kind: u32,
    pub pos: Option<[f32; 3]>,
}

#[repr(C, align(16))]
struct Shape {
    min: [f32; 4],
    max: [f32; 4],
    sphere: [f32; 4],
    rest: [u64; 8],
}

struct Seen {
    parts: Vec<usize>,
}

extern "system" fn seen(part: usize, ctx: *mut Seen) -> u8 {
    if part != 0 && !ctx.is_null() {
        // SAFETY: ctx is the Seen that `near` passed to the query, alive for its call.
        let s = unsafe { &mut *ctx };
        if s.parts.len() < MOST {
            s.parts.push(part);
        }
    }
    1
}

/// Whether this build's query is where it is expected.
pub fn supported() -> bool {
    static OK: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *OK.get_or_init(|| pool::title().is_some() && [&QUERY, &QUERY_BODY, &HIDE_CALLBACK].into_iter().all(holds))
}

fn read<T: Copy>(at: usize) -> Option<T> {
    // SAFETY: checked readable first.
    pool::readable(at, std::mem::size_of::<T>()).then(|| unsafe { (at as *const T).read_unaligned() })
}

fn place_of(part: usize, center: [f32; 3], r: f32) -> Option<[f32; 3]> {
    let plausible = |v: [f32; 3]| v.iter().all(|x| x.is_finite() && x.abs() > 0.01) && dist(v, center) <= r + 300.0;
    [(0x38, 0x90), (0xF0, 0x0)].into_iter().find_map(|(ptr_at, off)| {
        let t: usize = read(part + ptr_at)?;
        (t > 0x1_0000).then_some(())?;
        let v: [f32; 3] = read(t + off)?;
        plausible(v).then_some(v)
    })
}

pub(crate) fn dist(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

/// The game's own parts that reach into the sphere. `None` on a build whose
/// query is not where it is expected.
pub fn near(center: [f32; 3], r: f32) -> Option<Vec<Part>> {
    if !supported() || !center.iter().all(|x| x.is_finite()) || !(0.1..=MOST_RADIUS).contains(&r) {
        return None;
    }
    let mut seen_parts = Seen { parts: Vec::new() };
    let mut shape = Shape {
        min: [center[0] - r, center[1] - r, center[2] - r, 0.0],
        max: [center[0] + r, center[1] + r, center[2] + r, 0.0],
        sphere: [center[0], center[1], center[2], r],
        rest: [0, 0, 0, 0, 0, 0, 0, 0x1_0000_0000],
    };
    type Query = extern "system" fn(*mut Shape, extern "system" fn(usize, *mut Seen) -> u8, *mut Seen, u32, usize, u32, u32, u32, u32) -> usize;
    pool::with_native_lock(|base| {
        // SAFETY: the build-checked query, called with the arguments the model hide
        // passes it (title+0x2761C20), under the lock natives run under.
        unsafe {
            let query: Query = std::mem::transmute(base + QUERY.rva);
            query(&raw mut shape, seen, &raw mut seen_parts, 0x1012, base + QUERY_TABLE, 3, 3, 2, 0x20);
        }
        seen_parts
            .parts
            .iter()
            .filter_map(|&part| {
                let info: usize = read(part + 0x20)?;
                let model: u64 = if info == 0 { 0 } else { read(info + 0x60)? };
                let kind = (read::<u32>(part + 0xB4)? >> 1) & 31;
                (model != 0).then(|| Part { model, kind, pos: place_of(part, center, r) })
            })
            .collect()
    })
}

/// One line per model, nearest first: how many, its kind, the nearest place.
pub(crate) fn summary(parts: &[Part], center: [f32; 3]) -> Vec<(u64, u32, usize, Option<([f32; 3], f32)>)> {
    let mut by: Vec<(u64, u32, usize, Option<([f32; 3], f32)>)> = Vec::new();
    for p in parts {
        let at = p.pos.map(|v| (v, dist(v, center)));
        match by.iter_mut().find(|b| b.0 == p.model) {
            Some(b) => {
                b.2 += 1;
                if at.is_some_and(|(_, d)| b.3.is_none_or(|(_, bd)| d < bd)) {
                    b.3 = at;
                }
            }
            None => by.push((p.model, p.kind, 1, at)),
        }
    }
    by.sort_by(|a, b| a.3.map_or(f32::MAX, |x| x.1).total_cmp(&b.3.map_or(f32::MAX, |x| x.1)).then(a.0.cmp(&b.0)));
    by
}

fn kind_name(kind: u32) -> String {
    match kind {
        12 => "map part".into(),
        k => format!("type {k}"),
    }
}

/// The hide `parts hide` put up, to take back.
static TRIED: Mutex<Option<(u64, [f32; 3], f32)>> = Mutex::new(None);

fn hide(m: &Mod, model: u64, pos: [f32; 3], r: f32, on: bool) {
    let args = Args::new().vector(Vector3::new(pos[0], pos[1], pos[2])).float(r).u64(model).int(0);
    m.call(if on { n::CREATE_MODEL_HIDE_EXCLUDING_SCRIPT_OBJECTS } else { n::REMOVE_MODEL_HIDE }, &args);
}

/// `mod sixm parts [radius]` | `parts hide <key> [radius]` | `parts show`.
pub fn command(m: &Mod, words: &[&str]) -> String {
    let me = || game::player_ped(m).and_then(|p| game::coords(m, p)).map(|v| [v.x, v.y, v.z]);
    let radius = |w: Option<&&str>, default: f32| w.map_or(Some(default), |w| w.parse::<f32>().ok().filter(|r| (0.1..=MOST_RADIUS).contains(r)));
    match words {
        ["show", ..] => match TRIED.lock().unwrap_or_else(|e| e.into_inner()).take() {
            Some((model, pos, r)) => {
                hide(m, model, pos, r, false);
                format!("parts: {model:016x} back")
            }
            None => "parts: nothing hidden".into(),
        },
        ["hide", key, rest @ ..] => {
            let Some(model) = key.strip_prefix("0x").or(Some(key)).and_then(|k| u64::from_str_radix(k, 16).ok()).filter(|&k| k != 0) else {
                return "parts hide <16-hex key> [radius 0.1-50, default 5]".into();
            };
            let (Some(r), Some(pos)) = (radius(rest.first(), 5.0), me()) else { return "parts hide <16-hex key> [radius 0.1-50, default 5]".into() };
            let mut tried = TRIED.lock().unwrap_or_else(|e| e.into_inner());
            if let Some((old, at, or)) = tried.take() {
                hide(m, old, at, or, false);
            }
            hide(m, model, pos, r, true);
            *tried = Some((model, pos, r));
            format!("parts: {model:016x} hidden within {r} m of you until `parts show` (or it streams out and in)")
        }
        rest => {
            let Some(r) = radius(rest.first(), 5.0) else { return "parts [radius 0.1-50, default 5] | parts hide <key> [radius] | parts show".into() };
            let Some(pos) = me() else { return "parts: no player".into() };
            let Some(parts) = near(pos, r) else { return "parts: not on this game build".into() };
            let lines = summary(&parts, pos);
            let mut out = vec![format!("parts: {} within {r} m, {} models", parts.len(), lines.len())];
            for (model, kind, count, at) in lines.iter().take(40) {
                let place = at.map_or("place unknown".into(), |(v, d)| format!("{d:.1} m away at [{:.2}, {:.2}, {:.2}]", v[0], v[1], v[2]));
                out.push(format!("  0x{model:016x} {} x{count}, {place}", kind_name(*kind)));
            }
            if let Some((model, _, _, Some((v, _)))) = lines.iter().find(|l| l.1 == 12 && l.3.is_some()) {
                out.push(format!(
                    "a hide entry for the nearest map part: {{\"model\":\"0x{model:016x}\",\"pos\":[{:.2},{:.2},{:.2}],\"radius\":1}}",
                    v[0], v[1], v[2]
                ));
            }
            out.join("\n")
        }
    }
}

/// Leaving or unloading: a part `parts hide` took out comes back.
pub fn clear(m: &Mod) {
    if let Some((model, pos, r)) = TRIED.lock().unwrap_or_else(|e| e.into_inner()).take() {
        hide(m, model, pos, r, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_are_summed_by_model_nearest_first() {
        let c = [0.0, 0.0, 0.0];
        let parts = [
            Part { model: 2, kind: 12, pos: Some([10.0, 0.0, 0.0]) },
            Part { model: 1, kind: 12, pos: Some([3.0, 0.0, 0.0]) },
            Part { model: 2, kind: 12, pos: Some([2.0, 0.0, 0.0]) },
            Part { model: 3, kind: 4, pos: None },
        ];
        let s = summary(&parts, c);
        assert_eq!(s.iter().map(|l| (l.0, l.2)).collect::<Vec<_>>(), vec![(2, 2), (1, 1), (3, 1)]);
        assert_eq!(s[0].3.map(|x| x.1), Some(2.0));
        assert_eq!(s[2].3, None);
    }
}
