use super::*;
use std::sync::{LazyLock, Mutex};

// 191 reads two index bits and 3 x 15 bits. Its encoder leaves the
// high bit of byte five zero. No clip slots, mask or length changes.
fn slots_start(packet: &[u8]) -> Option<usize> {
    let (_, n, _, body) = unwire(packet)?;
    let size = n.div_ceil(8);
    let count: u32 = body.get(..size)?.iter().map(|b| b.count_ones()).sum();
    (count >= 40 && body.len() >= size + 40 * 6).then_some(HEADER + size)
}
fn tag(t: u32) -> u64 {
    let check = t
        .to_le_bytes()
        .into_iter()
        .fold(0u8, |a, b| a.rotate_left(1) ^ b);
    u64::from(t) | (u64::from(check ^ 0xd1) << 32)
}
pub(super) fn stamp(packet: &mut [u8], time: u32) {
    if let Some(start) = slots_start(packet) {
        let bits = tag(time);
        for i in 0..40 {
            packet[start + i * 6 + 5] |= ((bits >> i) as u8 & 1) << 7;
        }
    }
}
pub(crate) fn read(packet: &[u8]) -> Option<u32> {
    let start = slots_start(packet)?;
    let bits = (0..40).fold(0u64, |b, i| {
        b | (u64::from(packet[start + i * 6 + 5] >> 7) << i)
    });
    (bits == tag(bits as u32)).then_some(bits as u32)
}
fn diff(a: u32, b: u32) -> f64 {
    f64::from(a.wrapping_sub(b) as i32)
}

#[derive(Default)]
struct Lane {
    cursor: Option<(Instant, f64)>,
    cut: Option<Instant>,
    last: Option<(Instant, Option<u32>)>,
    reserve: f64,
    /// The reserve before gaps between poses that showed nothing new grew
    /// it (a server sends a still player's 4-5 times a second): taken
    /// back when they move again, not let go of over ten seconds.
    before_still: Option<f64>,
    mix: Option<(Instant, f32)>,
    faded: Option<Instant>,
    flow: Flow,
}
#[derive(Default)]
struct Flow {
    frames: u64,
    dry: u64,
    run: f64,
    worst: f64,
    count: u64,
    gaps: Vec<f64>,
    last: Option<Instant>,
}
type Key = (bool, u32);
// Taken through a poisoned lock too, as the rest of the mod does: a panic in one
// thread must not leave every body without poses until the game restarts.
static LANES: LazyLock<Mutex<HashMap<Key, Lane>>> = LazyLock::new(Default::default);
pub(crate) fn reset(npc: bool, id: u32) {
    LANES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(&(npc, id));
}
pub(super) fn allowed(npc: bool, id: u32, at: Instant) -> bool {
    LANES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&(npc, id))
        .is_none_or(|l| l.cut.is_none_or(|cut| at >= cut) && l.faded.is_none_or(|old| at > old))
}
pub(super) fn usable(id: u32, at: Instant) -> bool {
    allowed(false, id, at)
}
#[test]
fn stale_pose_cannot_own_a_swing() {
    let at = Instant::now();
    let id = 16413;
    LANES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .entry((false, id))
        .or_default()
        .faded = Some(at);
    assert!(!usable(id, at));
    // The fallback path can redisplay the cached frame at full weight.
    // It must honor the same fade as the swing and pose owner checks.
    assert!(!allowed(false, id, at));
    assert!(allowed(false, id, at + Duration::from_millis(1)));
    assert!(usable(id, at + Duration::from_millis(1)));
    reset(false, id);
}
#[test]
fn a_panic_elsewhere_does_not_take_the_poses_away() {
    // A lock stays poisoned once a thread panicked under it. This poisons the
    // real one on purpose, so every later use (the other tests' too) goes the
    // recovering way.
    let _ = std::thread::spawn(|| {
        let _under = LANES.lock().unwrap();
        panic!("under the lanes, on purpose");
    })
    .join();
    assert!(LANES.is_poisoned());
    let at = Instant::now();
    reset(false, 77);
    LANES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .entry((false, 77))
        .or_default()
        .faded = Some(at);
    assert!(!usable(77, at));
    assert!(usable(77, at + Duration::from_millis(1)));
    // Recover both the fade boundary and the first usable frame after it.
    assert!(!allowed(false, 77, at));
    assert!(allowed(false, 77, at + Duration::from_millis(1)));
    assert_eq!(
        flow(false).lines().filter(|l| l.contains("#77:")).count(),
        1
    );
    reset(false, 77);
}
pub(crate) fn flow(clear: bool) -> String {
    let mut lanes = LANES.lock().unwrap_or_else(|e| e.into_inner());
    let mut out = Vec::new();
    for (&(npc, id), l) in lanes.iter_mut() {
        let f = &mut l.flow;
        let mut gaps = f.gaps.clone();
        gaps.sort_by(f64::total_cmp);
        let q = |p: usize| gaps.get(gaps.len() * p / 100).copied().unwrap_or_default();
        out.push(format!("{} #{id}: {} poses, gaps {:.0}/{:.0}/{:.0} ms p50/90/99, reserve {:.0} ms, {}/{} dry ({:.1}%), longest {:.0} ms",if npc{"npc"}else{"player"},f.count,q(50),q(90),q(99),l.reserve,f.dry,f.frames,100.*f.dry as f64/f.frames.max(1) as f64,f.worst));
        if clear {
            *f = Flow::default();
        }
    }
    if out.is_empty() {
        "no bodies".into()
    } else {
        out.join("\n")
    }
}
// Keep the old good-line curve. A long arrival gap needs room for the
// next frame as well, and should not age out after just a few samples.
fn reserve(last: f64, gap: f64) -> f64 {
    let pad = if gap > 100. { 36. } else { 22. };
    (last - if last > 125. { 0.45 } else { 2. })
        .max(gap + pad)
        .clamp(100., 245.)
}
#[test]
fn reserve_after_burst() {
    assert_eq!(reserve(103., 79.), 101.);
    let mut v = reserve(116., 126.);
    for _ in 0..30 {
        v = reserve(v, 61.);
    }
    assert!(v > 145. && v <= 162.);
    assert_eq!(reserve(100., 400.), 245.);
}
// Whether pose `b` shows what `a` did: the same rig, mask, placed bones and
// clips, each rotation within two steps of the server's compact codec, each
// placement within 2 mm, the playback stamp left out.
fn unchanged(a: &[u8], b: &[u8]) -> bool {
    let (Some(start), Some((_, n, _, body))) = (slots_start(b), unwire(b)) else { return false };
    if a.len() != b.len() || a.get(..start) != b.get(..start) {
        return false;
    }
    let count = body[..n.div_ceil(8)].iter().map(|m| m.count_ones() as usize).sum::<usize>();
    let end = start + 6 * count;
    let (Some(x), Some(y)) = (a.get(start..end), b.get(start..end)) else { return false };
    // As turns, not bytes: where two parts of a rotation are about as large,
    // which one the codec leaves out flips between poses of one rotation.
    let turns = x.chunks_exact(6).zip(y.chunks_exact(6)).all(|(p, q)| near_turns(p, q));
    let (x, y) = (&a[end..], &b[end..]);
    let Some(&places) = y.first() else { return false };
    let size = 1 + 8 * usize::from(places);
    turns
        && x.first() == y.first()
        && y.len() >= size
        && x[1..size].chunks_exact(8).zip(y[1..size].chunks_exact(8)).all(|(p, q)| {
            let v = |e: &[u8], k: usize| i32::from(i16::from_le_bytes([e[2 + 2 * k], e[3 + 2 * k]]));
            p[..2] == q[..2] && (0..3).all(|k| (v(p, k) - v(q, k)).abs() <= 2)
        })
        && x[size..] == y[size..]
}
/// A coded rotation (pose.rs `pack_quat`) as a turn, in f64: its bit 47,
/// the playback stamp's, is not read.
fn as_turn(q: &[u8]) -> [f64; 4] {
    let mut w = [0; 8];
    w[..6].copy_from_slice(&q[..6]);
    let bits = u64::from_le_bytes(w);
    let big = (bits & 3) as usize;
    let mut r = [0.0; 4];
    let mut sum = 0.0;
    for (k, i) in (0..4).filter(|&i| i != big).enumerate() {
        let v = (((bits >> (2 + 15 * k)) & 32767) as f64 / 16383.0 - 1.0) / std::f64::consts::SQRT_2;
        r[i] = v;
        sum += v * v;
    }
    r[big] = (1.0 - sum).max(0.0).sqrt();
    r
}
/// Within two steps of the compact codec (64 of a part's 15 bits), as turns.
fn near_turns(x: &[u8], y: &[u8]) -> bool {
    let (p, q) = (as_turn(x), as_turn(y));
    let dot = (0..4).map(|k| p[k] * q[k]).sum::<f64>().abs().min(1.0);
    let step = 64.0 / 16383.0 / std::f64::consts::SQRT_2;
    1.0 - dot * dot <= step * step
}
#[test]
fn a_rotation_is_the_same_whichever_part_the_codec_left_out() {
    // One turn, its two largest parts as large: coded leaving out either.
    let half = std::f32::consts::FRAC_1_SQRT_2;
    let (a, b) = (super::pack_quat([half, half + 1e-5, 0.0, 0.0]), super::pack_quat([half + 1e-5, half, 0.0, 0.0]));
    assert_ne!(a[0] & 3, b[0] & 3, "the codec named different parts");
    assert!(near_turns(&a, &b));
    // A turn a degree off is not the same.
    let c = super::pack_quat([0.0, 0.0, (0.5f32).to_radians().sin(), (0.5f32).to_radians().cos()]);
    let d = super::pack_quat([0.0, 0.0, 0.0, 1.0]);
    assert!(!near_turns(&c, &d));
}
fn advance(prev: f64, dt: f64, goal: f64) -> f64 {
    if dt > 350. || (goal - prev - dt).abs() > 500. {
        goal
    } else {
        prev + (goal - prev).clamp(dt * 0.85, dt * 1.15)
    }
}
pub(crate) fn cursor(
    view: &View,
    npc: bool,
    id: u32,
    now: Instant,
    source: f64,
    driving: bool,
    cut: Option<Instant>,
) -> Option<f64> {
    let key = (npc, id);
    let q = view.pose_windows.get(&key)?;
    let latest = q.back()?;
    if read(&latest.1).is_none() || driving {
        reset(npc, id);
        return None;
    }
    let mut lanes = LANES.lock().unwrap_or_else(|e| e.into_inner());
    if lanes.len() > 256 {
        lanes.retain(|_, l| {
            l.cursor
                .is_some_and(|(t, _)| now.saturating_duration_since(t) < Duration::from_secs(2))
        });
    }
    if lanes.len() >= 512 && !lanes.contains_key(&key) {
        return None;
    }
    let l = lanes.entry(key).or_default();
    if l.last
        .is_some_and(|(t, _)| t > latest.2 || !q.iter().any(|p| p.2 == t))
    {
        *l = Lane::default();
    }
    if let Some(c) = cut {
        l.cut = Some(l.cut.map_or(c, |v| v.max(c)));
    }
    let mut previous: Option<&[u8]> = None;
    for (_, packet, at) in q.iter() {
        let earlier = previous.replace(packet);
        if l.last.is_some_and(|(p, _)| p >= *at) {
            continue;
        }
        let stamp = read(packet);
        let f = &mut l.flow;
        f.count += 1;
        if let Some((p, old)) = l.last {
            let gap = at.duration_since(p).as_secs_f64() * 1000.;
            if f.gaps.len() < 1024 {
                f.gaps.push(gap)
            } else {
                f.gaps[f.count as usize % 1024] = gap;
            }
            if stamp
                .zip(old)
                .is_some_and(|(a, b)| !(1.0..=300.).contains(&diff(a, b)))
                || gap > 350.
            {
                l.cut = Some(l.cut.map_or(*at, |v| v.max(*at)));
            }
            // Peak arrival gap with slow release includes thinning and lost packets.
            let was = l.reserve;
            l.reserve = if npc {
                (l.reserve - 2.).max(gap + 22.).clamp(100., 245.)
            } else {
                reserve(l.reserve, gap)
            };
            // A still body needs the room while still; moving again, the
            // reserve it had before (crate::idle on the server).
            if !npc {
                if earlier.is_some_and(|e| unchanged(e, packet)) {
                    if l.reserve > was {
                        l.before_still.get_or_insert(was);
                    }
                } else if let Some(r) = l.before_still.take() {
                    l.reserve = l.reserve.min(reserve(r, gap));
                }
            }
        } else {
            l.reserve = if npc { 145. } else { 110. };
        }
        l.last = Some((*at, stamp));
    }
    if now.saturating_duration_since(latest.2).as_millis() > STALE_MS {
        l.mix = Some((now, 0.));
        // Position states may still be arriving throughout a pose outage.
        // Keep their cursor alive. Jumping to lead and back rewinds the body.
    }
    let goal = source - l.reserve;
    let ms = if cut.is_some_and(|c| l.cursor.is_some_and(|(t, _)| c > t)) {
        goal
    } else {
        l.cursor.map_or(goal, |(at, prev)| {
            advance(
                prev,
                now.saturating_duration_since(at).as_secs_f64() * 1000.,
                goal,
            )
        })
    };
    l.cursor = Some((now, ms));
    Some(ms)
}

pub(super) fn pair(
    view: &View,
    npc: bool,
    id: u32,
    now: Instant,
    rig: (u64, usize, u32),
) -> Option<(Arc<Pose>, Arc<Pose>, Instant, f32, Instant, f32)> {
    let key = (npc, id);
    let q = view.pose_windows.get(&key)?;
    let (cursor, cut) = {
        let lanes = LANES.lock().unwrap_or_else(|e| e.into_inner());
        let l = lanes.get(&key)?;
        let (at, cursor) = l.cursor?;
        if now.saturating_duration_since(at) > Duration::from_millis(100) {
            return None;
        }
        (cursor, l.cut)
    };

    let mut right = None;
    let mut left = None;
    for (_, bytes, at) in q.iter().rev() {
        if cut.is_some_and(|t| *at < t) {
            break;
        }
        let (model, n, print, body) = unwire(bytes)?;
        if rig != (model, n, print) {
            break;
        }
        if !npc && puppets::pose_body(id, *at).is_none() {
            break;
        }
        let Some(stamp) = read(bytes) else { break };
        let delta = diff(stamp, cursor as u32) - cursor.fract();
        if delta.abs() > 1500. {
            return None;
        }
        let frame = (body, *at, delta);
        if delta > 0. {
            right = Some(frame);
        } else {
            if right.is_none() {
                right = Some(frame);
            } else {
                left = Some(frame);
                break;
            }
        }
    }
    let (body, at, end) = right?;
    let decode = |b: &[u8]| {
        clip_pose(b, rig.1)
            .map(|p| p.0)
            .or_else(|| unpack(b, rig.1))
    };
    let to = decode(body)?;
    let (from, to, start, gap) = if let Some((b, t, begin)) = left {
        let from = Arc::new(decode(b)?);
        let span = (end - begin).clamp(1., 300.);
        let to = Arc::new(to.held_over(&from, t, at));
        (
            from,
            to,
            now.checked_sub(Duration::from_secs_f64((-begin / 1000.).max(0.)))?,
            (span / 1000.) as f32,
        )
    } else {
        let a = Arc::new(to);
        (a.clone(), a, now - Duration::from_millis(2), 0.001)
    };
    let dry = end <= 0. || left.is_none();
    let mut lanes = LANES.lock().unwrap_or_else(|e| e.into_inner());
    let l = lanes.get_mut(&key)?;
    let f = &mut l.flow;
    f.frames += 1;
    let dt = f.last.replace(now).map_or(0., |t| {
        now.saturating_duration_since(t).as_secs_f64() * 1000.
    });
    if dry {
        f.dry += 1;
        f.run += dt;
        f.worst = f.worst.max(f.run);
    } else {
        f.run = 0.;
    }
    let weight = ((end + 100.) / 100.).clamp(0., 1.) as f32;
    let enter = cut.unwrap_or(q.front()?.2);
    let desired = weight.min((now.saturating_duration_since(enter).as_secs_f32() / 0.08).min(1.));
    let weight = l.mix.map_or(desired, |(at, w)| {
        desired.min(w + now.saturating_duration_since(at).as_secs_f32() / 0.08)
    });
    l.faded = (end <= -100.).then_some(q.back()?.2);
    l.mix = Some((now, weight));

    Some((from, to, start, gap, at, weight))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn body(turn: f32) -> Vec<u8> {
        let mut body = vec![255; 6];
        for _ in 0..48 {
            body.extend(pack_quat([turn, 0., 0., 1.]));
        }
        body.push(2);
        for n in 0..2u16 {
            body.extend(n.to_le_bytes());
            body.extend([0; 6]);
        }
        body
    }
    #[test]
    fn the_reserve_a_still_body_grew_goes_when_it_moves() {
        let mut view = View::default();
        let start = Instant::now();
        let mut q = std::collections::VecDeque::new();
        let mut reserves = Vec::new();
        // Moving 45 ms apart, still 225 ms apart (a server's heartbeat), then moving.
        let mut ms = 0u32;
        for (n, still) in (0..60).map(|n| (n, (20..40).contains(&n))) {
            ms += if still { 225 } else { 45 };
            // Still: as the last moving one showed (what the server holds back).
            let turn = 0.1 + if still { 19 } else { n } as f32 * 0.01;
            let mut p = wire(1, 48, 1, &body(turn));
            stamp(&mut p, ms);
            let at = start + Duration::from_millis(ms.into());
            q.push_back((n, Arc::<[u8]>::from(p), at));
            if q.len() > 12 {
                q.pop_front();
            }
            view.pose_windows.insert((false, 9413), Arc::new(q.clone()));
            cursor(&view, false, 9413, at, f64::from(ms), false, None).unwrap();
            reserves.push(LANES.lock().unwrap_or_else(|e| e.into_inner()).get(&(false, 9413)).unwrap().reserve);
        }
        reset(false, 9413);
        assert!(reserves[19] < 125., "{}", reserves[19]);
        // Room for the heartbeat while still ...
        assert!(reserves[39] >= 245., "{}", reserves[39]);
        // ... and back as it was at the first movement, not ten seconds on.
        assert!(reserves[40] < 125., "{}", reserves[40]);
        assert!(reserves[59] < 125., "{}", reserves[59]);
        // Only the stamp left out.
        assert!(!unchanged(&wire(1, 48, 1, &body(0.1)), &wire(1, 48, 1, &body(0.2))));
        let mut a = wire(1, 48, 1, &body(0.1));
        let b = a.clone();
        stamp(&mut a, 777);
        assert!(unchanged(&a, &b));
    }
    #[test]
    fn bunched_samples_use_sender_time() {
        let mut view = View::default();
        let now = Instant::now();
        let mut q = std::collections::VecDeque::new();
        for i in 0..4u32 {
            let mut body = vec![255; 6];
            for _ in 0..48 {
                body.extend(pack_quat([0., 0., 0., 1.]));
            }
            body.push(2);
            for n in 0..2u16 {
                body.extend(n.to_le_bytes());
                body.extend((i as i16 * 100).to_le_bytes());
                body.extend([0; 4]);
            }
            let mut p = wire(1, 48, 1, &body);
            stamp(&mut p, 1000 + i * 60);
            q.push_back((
                i,
                Arc::<[u8]>::from(p),
                now - Duration::from_millis((3 - i) as u64),
            ));
        }
        view.pose_windows.insert((true, 9412), Arc::new(q));
        let ms = cursor(&view, true, 9412, now, 1229., false, None).unwrap();
        assert_eq!(ms, 1090.);
        let (a, b, _, _, _, _) = pair(&view, true, 9412, now, (1, 48, 1)).unwrap();
        assert!((a.t[0].1[0] - 0.1).abs() < 0.001 && (b.t[0].1[0] - 0.2).abs() < 0.001);
        // State time progresses normally during a pose-only outage.
        let mut prev = ms;
        for i in 1..=80 {
            let dt = Duration::from_millis(i * 16);
            if i == 50 {
                let q = Arc::make_mut(view.pose_windows.get_mut(&(true, 9412)).unwrap());
                let mut packet = q.back().unwrap().1.to_vec();
                for j in 0..40 {
                    packet[HEADER + 6 + 6 * j + 5] &= 127;
                }
                stamp(&mut packet, 1980);
                q.push_back((4, packet.into(), now + dt));
            }
            let next = cursor(
                &view,
                true,
                9412,
                now + dt,
                1229. + (i * 16) as f64,
                false,
                None,
            )
            .unwrap();
            assert!((13.59..=18.41).contains(&(next - prev)));
            prev = next;
        }
        reset(true, 9412);
    }
    #[test]
    fn clock_is_invisible_to_legacy_rotations() {
        let mut body = vec![255; 6];
        for _ in 0..48 {
            body.extend(pack_quat([0., 0., 0., 1.]));
        }
        let mut p = wire(1, 48, 1, &body);
        assert_eq!(read(&p), None);
        let old = p.clone();
        stamp(&mut p, 0xfedcba98);
        assert_eq!(read(&p), Some(0xfedcba98));
        for i in (HEADER + 6..p.len()).step_by(6) {
            assert_eq!(unpack_quat(&p[i..]), unpack_quat(&old[i..]));
        }
        p[HEADER + 11] ^= 128;
        assert_eq!(read(&p), None);
        assert_eq!(diff(19, u32::MAX - 10), 30.);
        assert_eq!(advance(100., 10., 50.), 108.5);
    }
}
