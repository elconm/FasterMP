//! The game making contact sees both bodies. Keep the two skeletons on
//! the same pose sequence, even when the network delivers them separately.

use super::*;
use crate::world;
use larp_mod_api::game;
use larp_net::{PlayerState, flags, grapple::Frame, world::GRAPPLE};

mod placement;
pub(crate) use placement::{Contact, Facing, Placement};

// On the negotiated paired-pose stream, a plain SXR2 pose is a grab.
// Older clients reject prefixed samples instead of aligning separated
// bodies. The server already checks the swing, both players and proximity.
const HIT: &[u8; 4] = b"HIT1";
const EXIT: &[u8; 4] = b"OUT1";
pub(crate) const GRIP_GAP: Duration = Duration::from_millis(140);
const RENEW_EVERY: Duration = Duration::from_millis(180);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Grip,
    Exit(u16), // milliseconds since the confirmed hold ended
    Hit,
}

impl Phase {
    fn prefix(self) -> Vec<u8> {
        match self {
            Self::Grip => Vec::new(),
            Self::Exit(ms) => [EXIT.as_slice(), &ms.to_le_bytes()].concat(),
            Self::Hit => HIT.to_vec(),
        }
    }

    fn placement(self, held: impl FnOnce() -> Option<([f32; 2], f32)>) -> Option<([f32; 2], f32)> {
        if self == Self::Grip {
            held()
        } else {
            Some(([0.; 2], 0.))
        }
    }
}

fn phase(age: Option<Duration>, distance: f32) -> Phase {
    // Brief gaps in the native grip flags still belong to the same hold.
    // A separating pair can already be outside Frame's 1.5 m offset bound.
    match age {
        Some(age) if age >= GRIP_GAP || distance > 1.5 => {
            Phase::Exit(age.as_millis().min(u16::MAX as u128) as u16)
        }
        _ => Phase::Grip,
    }
}

fn payload(bytes: &[u8]) -> Option<(Phase, &[u8])> {
    if let Some(body) = bytes.strip_prefix(EXIT) {
        let (ms, body) = body.split_first_chunk::<2>()?;
        Some((Phase::Exit(u16::from_le_bytes(*ms)), body))
    } else if let Some(body) = bytes.strip_prefix(HIT) {
        Some((Phase::Hit, body))
    } else {
        Some((Phase::Grip, bytes))
    }
}

fn rotate([x, y]: [f32; 2], heading: f32) -> [f32; 2] {
    let (sin, cos) = heading.to_radians().sin_cos();
    [x * cos - y * sin, x * sin + y * cos]
}

#[derive(Default)]
pub(super) struct Sending {
    last: Option<(u32, u32)>,
    last_renewal: Option<Instant>,
    exiting: bool,
    rig: Option<(Guid, u32)>,
    motion: Motion,
}

impl Sending {
    // A brief gap still looks like a grip, but only the native pair can
    // renew the relay. Keep one clock across targets to bound retries.
    fn renew_grip(&mut self, breakaway: Option<Duration>, now: Instant) -> bool {
        if breakaway.is_some()
            || self
                .last_renewal
                .is_some_and(|at| now.saturating_duration_since(at) < RENEW_EVERY)
        {
            return false;
        }
        self.last_renewal = Some(now);
        true
    }

    fn release(&self, actor: u32, next: Option<u32>) -> Option<u32> {
        let (old, target) = self.last?;
        (old == actor && next != Some(target)).then_some(target)
    }

    fn capture(
        &mut self,
        m: &Mod,
        me: Guid,
        pair: (u32, u32, Guid),
        seq: u32,
        kind: impl FnOnce(f32) -> Phase,
    ) -> Option<Frame> {
        let (actor, target, ped) = pair;
        if !world::exists(m, ped) || game::in_any_vehicle(m, ped) != Some(false) {
            return None;
        }
        let a = game::coords(m, me)?;
        let b = game::coords(m, ped)?;
        let distance = a.distance(b);
        let kind = kind(distance);
        if !(distance <= 3.)
            || (kind == Phase::Hit && (world::is_ragdoll(m, ped) || world::getting_up(m, ped)))
        {
            return None;
        }
        let (offset, turn) = kind.placement(|| {
            let heading = world::heading(m, ped)?;
            let offset = rotate([a.x - b.x, a.y - b.y], -heading);
            let turn = (world::heading(m, me)? - heading + 180.).rem_euclid(360.) - 180.;
            Some((offset, turn))
        })?;
        let model = world::model_of(m, ped)?;
        let (print, locals, _, reach) = sample(ped)?;
        let bones = bones_of(print, locals.len());
        if !bones.known() {
            return None;
        }
        // A new Motion every frame never saw any joint change position.
        if self.rig != Some((ped, print)) {
            self.rig = Some((ped, print));
            self.motion = Motion::default();
        }
        self.motion.observe(locals, &reach);
        let mut pose = kind.prefix();
        pose.extend(encode(
            model,
            print,
            &self.motion,
            &bones.worth_sending(),
            larp_net::MAX_POSE - pose.len(),
        ));
        Some(Frame {
            actor,
            target,
            seq,
            offset,
            turn,
            pose: pose.into(),
        })
    }

    pub(super) fn send(&mut self, m: &Mod, me: Guid, client: &Client, view: &View, seq: u32) {
        let Some(actor) = view.id.filter(|_| view.mod_bits & GRAPPLE != 0) else {
            self.last = None;
            return;
        };
        // A missed skeleton sample isn't a release. Ending the relay here
        // would discard the rest of the hold, even when poses recover.
        let pair = puppets::grabbed_by(me);
        let next = pair.map(|(target, _, _)| (actor, target));
        let hit = if pair.is_none() {
            puppets::hit_by(me)
        } else {
            None
        };
        // A release closes the relay, including any newly announced hit
        // on this same player. Let its first HIT1 replace the grip instead.
        let recipient = next.map(|p| p.1).or_else(|| hit.map(|p| p.0));
        if let Some(target) = self.release(actor, recipient) {
            crate::combat::released_grab(target);
            m.log("fight: grab released");
            client.send_grapple(Frame {
                actor,
                target,
                seq,
                offset: [0.; 2],
                turn: 0.,
                pose: Arc::from([]),
            });
        }
        if let Some((target, ped, age)) = pair {
            if self.last != next || (self.exiting && age.is_none()) {
                // A new native grip during the push can keep the same two
                // players. Confirm it once, even without an empty release.
                self.exiting = false;
                crate::combat::confirm_grab(client, me, target);
            }
            if let Some(f) = self.capture(m, me, (actor, target, ped), seq, |d| phase(age, d)) {
                if self.last != next {
                    m.log("fight: sending paired grab");
                }
                let exiting = f.pose.starts_with(EXIT);
                if exiting && !self.exiting {
                    m.log("fight: sending paired push away");
                }
                self.exiting = exiting;
                if crate::pvplog::on() {
                    crate::pvplog::line(
                        if exiting { "exit_tx" } else { "grab_tx" },
                        &format!("target={target} pose={seq}"),
                    );
                }
                if self.renew_grip(age, Instant::now()) {
                    client.renew_grapple(f);
                } else {
                    client.send_grapple(f);
                }
            }
        } else if let Some((target, ped)) = hit
            && let Some(f) = self.capture(m, me, (actor, target, ped), seq, |_| Phase::Hit)
        {
            if crate::pvplog::on() {
                crate::pvplog::line("flinch_tx", &format!("target={target} pose={seq}"));
            }
            // End short reactions by age. An explicit release would close
            // the relay for the remaining hits of this same combo.
            client.send_grapple(f);
        } else {
            self.rig = None;
        }
        self.last = next;
    }
}

// Only the other player's copy moves into place. The player being held
// keeps control of their position, facing and actions.
fn align(f: &Frame, here: [f32; 3], heading: f32, s: &mut PlayerState) {
    let [x, y] = rotate(f.offset, heading);
    s.pos[0] = here[0] + x;
    s.pos[1] = here[1] + y;
    s.heading = (heading + f.turn).rem_euclid(360.);
}

// These are local joints in a matching skeleton, not entity coordinates.
// The first two places are part of every pose. Removing them while applying
// the knees and arms leaves the receiver standing through a kneeling grab.
fn body_pose(pose: &mut Pose, bones: &Bones) {
    for (i, q) in pose.q.iter_mut().enumerate() {
        if !bones.animated(i) {
            *q = None;
        }
    }
    pose.t.retain(|&(i, [x, y, z])| {
        // Bone learning only observes turns. The codec always includes
        // the two base positions, even if a turn slot was never set.
        let length = x.hypot(y).hypot(z);
        if i < 2 {
            !bones.driven(i) && length <= 1.6
        } else {
            bones.animated(i) && length <= 0.65
        }
    });
}

fn hit_weight(age: Duration) -> f32 {
    // Let the last visible sample return to the game's pose smoothly.
    ((0.24 - age.as_secs_f32()) / 0.10).clamp(0., 1.)
}

fn hit_frame<'a>(
    now: Instant,
    latest: (&'a Frame, Instant),
    previous: Option<(u32, Instant)>,
    earlier: impl Fn(u32) -> Option<(&'a Frame, Instant)>,
    verified: impl Fn(Instant) -> f32,
) -> Option<(&'a Frame, Instant, f32)> {
    // Damage can arrive several samples into a hit. Recover up to two
    // intervals from the queue already here, without waiting for a packet.
    let lookback = Duration::from_millis(2 * EVERY_MS as u64);
    let mut sample = latest;
    let mut weight = verified(sample.1);
    if weight <= 0. {
        // A new swing cut off this hit. Only the exact pose we were
        // showing may finish its fade, never a sample from the new swing.
        let (seq, at) = previous?;
        sample = earlier(seq)?;
        if sample.0.seq != seq || sample.1 != at || !same_hit(latest.0, sample.0) {
            return None;
        }
        weight = verified(at);
    } else {
        while let Some((f, at)) = earlier(sample.0.seq.wrapping_sub(1)) {
            if !same_hit(sample.0, f)
                || previous.is_some_and(|(seq, _)| !forward(f.seq, seq))
                || now.saturating_duration_since(at) > lookback
            {
                break;
            }
            let w = verified(at);
            if w <= 0. {
                break;
            }
            sample = (f, at);
            weight = w;
        }
    }
    let (f, at) = sample;
    let weight = weight.min(hit_weight(now.saturating_duration_since(at)));
    (weight > 0.).then_some((f, at, weight))
}

fn same_hit(newer: &Frame, older: &Frame) -> bool {
    newer.actor == older.actor
        && newer.target == older.target
        && !forward(older.seq, newer.seq)
        && older.pose.starts_with(HIT)
}

fn paired_weight(desired: f32, previous: Option<(f32, Instant)>, now: Instant) -> f32 {
    // The first sample has identical endpoints. Interpolating between
    // them alone would apply the whole reaction in one frame. Also limit
    // the rise when a new grip replaces a nearly faded push.
    let (weight, elapsed) = previous.map_or((0., 0.008), |(w, at)| {
        (w, now.saturating_duration_since(at).as_secs_f32())
    });
    desired.min(weight + elapsed / 0.05)
}

fn exit_weight(ms: u16, since_packet: Duration) -> f32 {
    let age = Duration::from_millis(u64::from(ms)) + since_packet;
    (1. - puppets::grab_owner_weight(age)).min(hit_weight(since_packet))
}

// On a slow actor stream the local, validated reaction can be the first
// pose actually drawn. Require a bone write from this exact HIT1 packet.
pub(crate) fn played_hit(view: &View, me: Guid, id: u32, loss: Instant) -> bool {
    let now = Instant::now();
    let Some((frame, _)) = view.held.active(now) else {
        return false;
    };
    if frame.actor != id || view.id != Some(frame.target) || !frame.pose.starts_with(HIT) {
        return false;
    }
    let Ok(targets) = TARGETS.try_read() else {
        return false;
    };
    let Some(target) = targets.as_ref().and_then(|all| {
        all.values()
            .find(|t| !t.npc && t.ped == me && t.player == id && t.at > loss)
    }) else {
        return false;
    };
    // The displayed frame can trail the newest packet. A gap in at_pose
    // returns a predecessor, which cannot prove this exact bone assignment.
    let Some((shown, at)) = view.held.at_pose(now, target.seq) else {
        return false;
    };
    if shown.seq != target.seq
        || at != target.at
        || shown.actor != id
        || shown.target != frame.target
        || !shown.pose.starts_with(HIT)
    {
        return false;
    }
    target
        .applied
        .try_lock()
        .is_ok_and(|stamp| assigned_hit(now, loss, at, *stamp))
}

fn assigned_hit(
    now: Instant,
    loss: Instant,
    at: Instant,
    stamp: Option<(Instant, Instant)>,
) -> bool {
    stamp.is_some_and(|(_, source)| source == at) && fresh_assignment(now, stamp, Some(loss))
}

// The same checks guard the copy's alignment and our visual pose. Leave
// immediately when either player walks away or changes body or activity.
fn eligible<'a>(
    m: &Mod,
    me: Guid,
    view: &'a View,
    now: Instant,
) -> Option<(&'a Frame, Instant, Guid)> {
    let (f, at) = view.held.active(now)?;
    let (kind, packet) = payload(&f.pose)?;
    if view.id != Some(f.target)
        || view.mod_bits & GRAPPLE == 0
        || OFF.load(Ordering::Acquire)
        || !HOOKED.load(Ordering::Acquire)
        || !crate::story::free(m)
        || crate::scene::alone()
        || crate::tp::busy()
        || crate::resources::race_grid_busy()
        || crate::god::on()
        || game::in_any_vehicle(m, me) != Some(false)
        || !world::can_take_task(m, me)
        || world::speed(m, me)
            > match kind {
                Phase::Grip => 1.5,
                Phase::Exit(_) => 3.5,
                // A confirmed step back can briefly exceed the exit speed.
                Phase::Hit => crate::combat::fall::RECOIL_LIMIT,
            }
        || puppets::grabbed_by(me).is_some()
        || (kind != Phase::Hit && puppets::hit_by(me).is_some_and(|(id, _)| id == f.actor))
    {
        return None;
    }
    let actor = puppets::pose_body(f.actor, at)?;
    let (state, seen) = view.states.get(&f.actor)?;
    if actor == me
        || state.flags & (flags::DEAD | flags::IN_VEHICLE | flags::RAGDOLL) != 0
        || state.health <= 0
        || now.saturating_duration_since(*seen) > Duration::from_millis(500)
        || !world::exists(m, actor)
        || !view.players.contains_key(&f.actor)
        || (kind == Phase::Grip
            && !crate::pose::sends(f.actor, actor)
            && !crate::pose::fitting(m, view, f.actor, actor))
    {
        return None;
    }
    let here = game::coords(m, me)?;
    let [x, y, z] = state.pos;
    let reach = if kind == Phase::Grip { 2.5 } else { 3. };
    if !(here.distance(game::coords(m, actor)?) <= reach
        && here.distance(larp_mod_api::Vector3::new(x, y, z)) <= reach)
    {
        return None;
    }
    let (model, n, print, body) = unwire(packet)?;
    unpack(body, n)?;
    same_rig(m, me, model, n, print).then_some((f, at, actor))
}

fn source_seq(view: &View, actor: u32, at: Instant) -> Option<u32> {
    view.pose_windows
        .get(&(false, actor))?
        .iter()
        .find(|p| p.2 == at)
        .map(|p| p.0)
}

// A late cursor can catch up after we have already shown a newer frame.
// Neither the knees nor the copy's placement may run backwards.
fn forward(seq: u32, last: u32) -> bool {
    seq.wrapping_sub(last) as i32 >= 0
}

fn remaining(now: Instant, started: Instant, gap: f32) -> f32 {
    // The blend starts from the pose displayed *now*. Reusing the earlier
    // start time would count the elapsed part of this interval twice.
    (gap - now.saturating_duration_since(started).as_secs_f32()).clamp(0.02, 0.08)
}

// Match the displayed frame when possible. A late ordinary pose must
// not interrupt an otherwise fresh, validated grip.
fn grip_frame<'a>(
    view: &'a View,
    now: Instant,
    latest: (&'a Frame, Instant),
    seq: Option<u32>,
) -> (&'a Frame, Instant) {
    current_grip(latest, seq, |s| view.held.at_pose(now, s))
}

fn current_grip<'a>(
    latest: (&'a Frame, Instant),
    seq: Option<u32>,
    earlier: impl Fn(u32) -> Option<(&'a Frame, Instant)>,
) -> (&'a Frame, Instant) {
    let Some(seq) = seq else { return latest };
    let mut sample = latest;
    // Walk the short receive queue backwards only to the beginning of
    // this hold. A matching sequence on the far side of OUT1 is the
    // previous grab, even if it involved the same two players.
    while !forward(seq, sample.0.seq) {
        let Some(prev) = earlier(sample.0.seq.wrapping_sub(1)) else {
            break;
        };
        if forward(prev.0.seq, sample.0.seq)
            || !matches!(payload(&prev.0.pose), Some((Phase::Grip, _)))
        {
            break;
        }
        sample = prev;
    }
    sample
}

pub(crate) fn position<'a>(
    m: &Mod,
    me: Option<Guid>,
    view: &'a View,
    id: u32,
) -> Option<Contact<'a>> {
    let now = Instant::now();
    let active = view.held.active(now)?.0;
    if active.actor != id || active.pose.starts_with(HIT) {
        return None;
    }
    let me = me?;
    let (latest, at, actor) = eligible(m, me, view, now)?;
    let grip = match payload(&latest.pose)?.0 {
        Phase::Hit => return None,
        Phase::Exit(ms) if exit_weight(ms, now.saturating_duration_since(at)) <= 0. => return None,
        Phase::Exit(_) => None,
        Phase::Grip => {
            let seq = pool::with_skeleton(actor, target_of)
                .flatten()
                .filter(|s| s.ped == actor && !s.npc && s.player == id && s.weight > 0.)
                .and_then(|s| source_seq(view, id, s.at));
            Some(grip_frame(view, now, (latest, at), seq).0)
        }
    };
    Some(Contact { me, actor, grip })
}

pub(super) fn show(
    m: &Mod,
    me: Guid,
    view: &View,
    old: &HashMap<usize, Target>,
    new: &mut HashMap<usize, Target>,
) -> Option<()> {
    let now = Instant::now();
    let (latest, received, actor) = eligible(m, me, view, now)?;
    let (kind, body) = payload(&latest.pose)?;
    let key = pool::with_skeleton(me, |s| s)?;
    let previous = old.get(&key).filter(|p| {
        p.ped == me
            && p.player == latest.actor
            && p.paired_at.is_some_and(|shown| {
                now.saturating_duration_since(shown) < larp_net::grapple::FRESH
            })
    });
    // Once the hands separate, the push has its own clock. Waiting for
    // the other body's delayed pose can skip the end or lose it entirely
    // when the release arrives and clears the paired queue.
    let age = now.saturating_duration_since(received);
    let (f, at, packet, weight, timing) = match kind {
        // The impact already had to wait for a local health loss. Waiting
        // again for the attacker's pose cursor can discard the entire hit.
        Phase::Hit => {
            let (f, at, weight) = hit_frame(
                now,
                (latest, received),
                previous.map(|p| (p.seq, p.at)),
                |s| view.held.at_pose(now, s),
                |at| crate::combat::fall::visual_weight(me, latest.actor, actor, at, now),
            )?;
            (f, at, f.pose.strip_prefix(HIT)?, weight, None)
        }
        Phase::Exit(ms) => (latest, received, body, exit_weight(ms, age), None),
        Phase::Grip => {
            let source = pool::with_skeleton(actor, |s| s)
                .and_then(|key| new.get(&key))
                .filter(|p| !p.npc && p.ped == actor && p.player == latest.actor && p.weight > 0.);
            let seq = source.and_then(|s| source_seq(view, latest.actor, s.at));
            let (mut f, mut at) = grip_frame(view, now, (latest, received), seq);
            if let Some(p) = previous
                && !forward(f.seq, p.seq)
            {
                (f, at) = view
                    .held
                    .at_pose(now, p.seq)
                    .filter(|(old, stamp)| {
                        old.seq == p.seq
                            && *stamp == p.at
                            && matches!(payload(&old.pose), Some((Phase::Grip, _)))
                    })
                    .unwrap_or((latest, received));
            }
            let (_, packet) = payload(&f.pose)?;
            let timing = source
                .zip(seq)
                .filter(|(_, seq)| *seq == f.seq)
                .map(|(s, _)| remaining(now, s.started, s.gap));
            (f, at, packet, hit_weight(age), timing)
        }
    };
    if weight <= 0. {
        return None;
    }
    let (model, n, print, body) = unwire(packet)?;
    if !same_rig(m, me, model, n, print) {
        return None;
    }
    let rig = (model, n, print);
    let prev = previous.filter(|p| p.rig == rig);
    let weight = paired_weight(
        weight,
        prev.and_then(|p| Some((p.weight, p.paired_at?))),
        now,
    );
    let cached = prev.filter(|p| p.seq == f.seq && p.at == at);
    if let Some(p) = cached {
        new.insert(
            key,
            Target {
                weight,
                paired_at: Some(now),
                ..p.clone()
            },
        );
        return Some(());
    }
    let bones = bones_of(print, n);
    if !bones.known() {
        return None;
    }
    let mut pose = unpack(body, n)?;
    body_pose(&mut pose, &bones);
    if prev.is_none() {
        m.log(match kind {
            Phase::Hit => "fight: playing paired hit",
            Phase::Grip => "fight: playing paired grab",
            Phase::Exit(_) => "fight: playing paired push away",
        });
    }
    let gap = timing.unwrap_or_else(|| {
        prev.map_or(0.045, |p| {
            remaining(now, now, at.saturating_duration_since(p.at).as_secs_f32())
        })
    });
    if crate::pvplog::on() {
        let event = match kind {
            Phase::Hit => "flinch_rx",
            Phase::Grip => "grab_rx",
            Phase::Exit(_) => "exit_rx",
        };
        crate::pvplog::line(
            event,
            &format!(
                "actor={} pose={} latest={} blend_ms={:.0}",
                f.actor,
                f.seq,
                latest.seq,
                gap * 1000.
            ),
        );
    }
    let to = Arc::new(pose);
    let from = prev.map_or_else(|| to.clone(), |p| p.displayed(now));
    let target = Target {
        ped: me,
        paired_at: Some(now),
        player: f.actor,
        npc: false,
        rig,
        seq: f.seq,
        at,
        from,
        to,
        bones,
        weight,
        started: now,
        gap,
        applied: Default::default(),
    };
    new.insert(key, target);
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(seq: u32) -> Frame {
        Frame {
            actor: 1,
            target: 2,
            seq,
            offset: [0.; 2],
            turn: 0.,
            pose: HIT.as_slice().into(),
        }
    }

    #[test]
    fn delayed_damage_keeps_the_lead_in_and_the_last_hit_frame() {
        let t = Instant::now();
        let at = |ms| t + Duration::from_millis(ms);
        let frames = [
            (hit(1), at(50)),
            (hit(3), at(150)),
            (hit(4), at(200)),
            (hit(5), at(250)),
        ];
        let pick = |ms, prev| {
            let (f, time) = frames
                .iter()
                .rev()
                .find(|(_, time)| *time <= at(ms))
                .unwrap();
            hit_frame(
                at(ms),
                (f, *time),
                prev,
                |seq| {
                    frames
                        .iter()
                        .rev()
                        .find(|(f, _)| f.seq <= seq)
                        .map(|(f, time)| (f, *time))
                },
                |_| 1.,
            )
            .map(|(f, _, _)| f.seq)
        };
        assert_eq!(pick(225, None), Some(3));
        assert_eq!(pick(250, Some((3, at(150)))), Some(4));
        assert_eq!(pick(260, Some((5, at(250)))), Some(5));
        assert_eq!(pick(315, Some((4, at(200)))), Some(5));
        assert_eq!(pick(490, Some((5, at(250)))), None);
    }

    #[test]
    fn a_new_windup_only_fades_the_last_verified_hit() {
        let t = Instant::now();
        let at = |ms| t + Duration::from_millis(ms);
        let old = hit(u32::MAX);
        let new = hit(1);
        let pick = |prev| {
            hit_frame(
                at(140),
                (&new, at(100)),
                prev,
                |_| Some((&old, at(40))),
                |time| if time < at(80) { 0.5 } else { 0. },
            )
            .map(|(f, _, weight)| (f.seq, weight))
        };
        assert_eq!(pick(Some((old.seq, at(40)))), Some((old.seq, 0.5)));
        assert_eq!(pick(None), None);
        assert_eq!(pick(Some((old.seq, at(35)))), None);
        assert_eq!(pick(Some((12, at(40)))), None);
    }

    #[test]
    fn returning_samples_cannot_flash_the_old_pose_at_full_weight() {
        let t = Instant::now();
        let after = |ms| t + Duration::from_millis(ms);
        let first = paired_weight(1., None, t);
        assert!(first > 0. && first < 0.3);
        let next = paired_weight(1., Some((first, t)), after(12));
        assert!(next > first && next < 0.6);
        assert_eq!(paired_weight(1., Some((next, after(12))), after(64)), 1.);
        let again = paired_weight(1., Some((0.1, t)), after(10));
        assert!(again > 0.1 && again < 0.4);
        assert_eq!(paired_weight(0.07, Some((1., t)), after(10)), 0.07);
    }

    #[test]
    fn receiving_a_reaction_is_not_proof_the_game_applied_it() {
        let loss = Instant::now();
        let at = loss + Duration::from_millis(45);
        let now = at + Duration::from_millis(25);
        assert!(!assigned_hit(now, loss, at, None));
        assert!(!assigned_hit(now, loss, at, Some((now, loss))));
        assert!(!assigned_hit(
            now,
            loss,
            at,
            Some((now, at - Duration::from_millis(1)))
        ));
        assert!(!assigned_hit(now, loss, loss, Some((now, loss))));
        assert!(assigned_hit(now, loss, at, Some((now, at))));
        assert!(!assigned_hit(
            now + Duration::from_millis(155),
            loss,
            at,
            Some((now, at))
        ));
    }

    #[test]
    fn renewal_is_paced_across_target_changes_and_stalls() {
        let mut sending = Sending::default();
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        assert!(sending.renew_grip(None, start));
        sending.last = Some((1, 2));
        assert!(!sending.renew_grip(None, at(45)));
        sending.last = Some((1, 3));
        assert!(!sending.renew_grip(None, at(179)));
        assert!(sending.renew_grip(None, at(180)));
        assert!(sending.renew_grip(None, at(9000)));
        assert!(!sending.renew_grip(None, at(9001)));
    }

    #[test]
    fn a_gap_or_push_cannot_renew_even_when_the_pose_still_shows_a_grip() {
        let mut sending = Sending::default();
        let now = Instant::now();
        let gap = Some(Duration::from_millis(45));
        assert_eq!(phase(gap, 0.6), Phase::Grip);
        assert!(!sending.renew_grip(gap, now));
        assert!(!sending.renew_grip(Some(GRIP_GAP), now));
        assert!(sending.renew_grip(None, now));
    }

    #[test]
    fn a_hit_on_release_keeps_the_same_relay_open() {
        let mut sending = Sending::default();
        sending.last = Some((1, 2));
        assert_eq!(sending.release(1, Some(2)), None);
        assert_eq!(sending.release(1, None), Some(2));
        assert_eq!(sending.release(1, Some(3)), Some(2));
        assert_eq!(sending.release(4, Some(3)), None);
    }

    #[test]
    fn a_pair_keeps_its_spacing_when_the_local_player_faces_another_way() {
        let frame = Frame {
            actor: 1,
            target: 2,
            seq: 4,
            offset: [0.5, 0.],
            turn: 140.,
            pose: Arc::from([]),
        };
        let mut s = PlayerState::default();
        align(&frame, [1., 2., 3.], 90., &mut s);
        assert!((s.pos[0] - 1.).abs() < 0.0001);
        assert!((s.pos[1] - 2.5).abs() < 0.0001);
        assert_eq!(s.pos[2], 0.);
        assert_eq!(s.heading, 230.);
    }

    #[test]
    fn a_kneeling_partner_needs_the_base_turn_and_local_height() {
        let bones = Bones::new(5);
        for i in [0, 1, 2, 4] {
            bones.animated[i].store(true, Ordering::Relaxed);
        }
        bones.driven[2].store(true, Ordering::Relaxed);
        let bent = [0.6, 0., 0., 0.8];
        let mut p = Pose {
            q: vec![Some(bent); 5],
            t: vec![
                (0, [0.1, 0., -0.4]),
                (1, [0., 0.1, 0.6]),
                (2, [0.; 3]),
                (4, [6.; 3]),
            ],
            age: vec![],
        };
        body_pose(&mut p, &bones);
        assert_eq!(p.q[0], Some(bent));
        assert_eq!(p.t, [(0, [0.1, 0., -0.4]), (1, [0., 0.1, 0.6])]);
        assert_eq!(p.q[2], None);
        assert_eq!(p.q[3], None);
    }

    #[test]
    fn a_base_position_survives_even_when_its_turn_was_never_sampled() {
        let bones = Bones::new(8);
        bones.seen.store(STEPS_TO_KNOW, Ordering::Relaxed);
        bones.driven[1].store(true, Ordering::Relaxed);
        let mut motion = Motion::default();
        let mut joints = vec![([0., 0., 0., 1.], [0.; 4]); 8];
        joints[0].1[2] = -0.375;
        motion.observe(joints, &[0.; 8]);
        let bytes = encode(99, 123, &motion, &bones.worth_sending(), larp_net::MAX_POSE);
        let (_, n, _, packet) = unwire(&bytes).unwrap();
        let mut pose = unpack(packet, n).unwrap();
        body_pose(&mut pose, &bones);
        assert_eq!(pose.t.len(), 1);
        assert_eq!(pose.t[0].0, 0);
        let [x, y, z] = pose.t[0].1;
        // The wire format stores millimetres.
        assert!(x.abs() < 0.0005 && y.abs() < 0.0005 && (z + 0.375).abs() < 0.0005);
        assert!(pose.q[1].is_none());
    }

    #[test]
    fn a_visual_grab_rejects_excessive_translation_and_unknown_bones() {
        let bones = Bones::new(4);
        bones.animated[1].store(true, Ordering::Relaxed);
        bones.animated[2].store(true, Ordering::Relaxed);
        bones.driven[2].store(true, Ordering::Relaxed);
        let mut p = Pose {
            q: vec![Some([0., 0., 0., 1.]); 4],
            t: vec![(0, [3.; 3])],
            age: vec![],
        };
        body_pose(&mut p, &bones);
        assert!(p.t.is_empty());
        assert_eq!(
            p.q.iter().map(Option::is_some).collect::<Vec<_>>(),
            [false, true, false, false]
        );
    }

    #[test]
    fn a_hit_cannot_be_read_as_a_grab_and_does_not_freeze_at_the_end() {
        let mut motion = Motion::default();
        motion.observe(vec![([0., 0., 0., 1.], [0.; 4]); 8], &[0.; 8]);
        let grab = encode(99, 123, &motion, &[], larp_net::MAX_POSE - HIT.len());
        let hit = [HIT.as_slice(), grab.as_slice()].concat();
        assert!(unwire(&hit).is_none());
        assert_eq!(payload(&hit), Some((Phase::Hit, grab.as_slice())));
        assert_eq!(payload(&grab), Some((Phase::Grip, grab.as_slice())));
        assert_eq!(hit_weight(Duration::from_millis(100)), 1.);
        assert!(hit_weight(Duration::from_millis(190)) < 0.6);
        assert_eq!(hit_weight(Duration::from_millis(245)), 0.);
    }

    #[test]
    fn a_push_keeps_the_pose_without_pulling_the_pair_together() {
        let ms = Duration::from_millis;
        assert_eq!(phase(Some(ms(119)), 0.6), Phase::Grip);
        assert_eq!(phase(Some(ms(140)), 0.6), Phase::Exit(140));
        assert_eq!(phase(Some(ms(50)), 1.8), Phase::Exit(50));
        let exit = phase(Some(ms(700)), 2.4);
        assert_eq!(exit, Phase::Exit(700));
        assert_eq!(
            exit.placement(|| panic!("must not read heading")),
            Some(([0.; 2], 0.))
        );
        let mut motion = Motion::default();
        motion.observe(vec![([0., 0., 0., 1.], [0.; 4]); 560], &[0.; 560]);
        let mut packet = exit.prefix();
        packet.extend(encode(
            99,
            123,
            &motion,
            &[],
            larp_net::MAX_POSE - packet.len(),
        ));
        assert!(packet.len() <= larp_net::MAX_POSE);
        assert!(unwire(&packet).is_none());
        for n in 4..6 {
            assert!(payload(&packet[..n]).is_none());
        }
        let (kind, body) = payload(&packet).unwrap();
        assert_eq!(kind, exit);
        let (_, n, _, raw) = unwire(body).unwrap();
        assert!(unpack(raw, n).is_some());
    }

    #[test]
    fn the_defender_finishes_the_push_even_if_the_attackers_pose_is_missing() {
        let ms = Duration::from_millis;
        assert_eq!(exit_weight(810, ms(50)), 1.);
        assert!(exit_weight(1000, ms(40)) > 0.75);
        assert!(exit_weight(1120, ms(40)) < 0.4);
        assert_eq!(exit_weight(1240, ms(40)), 0.);
        assert_eq!(exit_weight(700, larp_net::grapple::FRESH), 0.);
    }

    #[test]
    fn a_repeat_grab_never_uses_the_previous_kneeling_pose() {
        let t = Instant::now();
        let frame = |seq, pose: &[u8]| Frame {
            actor: 1,
            target: 2,
            seq,
            offset: [0.; 2],
            turn: 0.,
            pose: pose.into(),
        };
        let frames = [
            frame(25, b"SXR2"),
            frame(26, b"OUT1\xba\x00SXR2"),
            frame(27, b"SXR2"),
            frame(29, b"SXR2"),
        ];
        let pick = |cursor| {
            current_grip((&frames[3], t), cursor, |s| {
                frames.iter().rev().find(|f| f.seq <= s).map(|f| (f, t))
            })
            .0
            .seq
        };
        assert_eq!(pick(Some(25)), 27);
        assert_eq!(pick(Some(26)), 27);
        assert_eq!(pick(Some(28)), 27);
        assert_eq!(pick(Some(29)), 29);
        assert_eq!(pick(None), 29);
    }

    #[test]
    fn late_grip_frames_continue_from_the_displayed_pose() {
        let t = Instant::now();
        let after = |ms| t + Duration::from_millis(ms);
        assert!(forward(4, 4));
        assert!(forward(1, u32::MAX));
        assert!(!forward(4, 6));
        assert!(!forward(u32::MAX, 1));
        assert!((remaining(after(15), t, 0.05) - 0.035).abs() < 0.0001);
        assert_eq!(remaining(after(55), t, 0.05), 0.02);
        assert_eq!(remaining(t, t, 0.20), 0.08);
    }
}
