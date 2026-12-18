//! Local gesture poses. Use the existing pose driver and let the usual
//! sampler carry the result to observers. No new game addresses or clips.
use super::{
    Bone, Bones, blend_rotation, bones_of, conj, mul, parent, rig_print, shape, slots, turn,
};
use crate::{pool, world};
use larp_mod_api::{Guid, Mod, Vector3, game, script};
use larp_net::proto::Gesture;
use std::sync::{
    Arc, Mutex, RwLock,
    atomic::{AtomicU8, AtomicUsize, Ordering},
};
use std::time::{Duration, Instant};

type V = [f32; 3];
type Q = [f32; 4];
pub(crate) const KISS_SECONDS: f32 = 2.6;
fn xyz(v: Vector3) -> V {
    [v.x, v.y, v.z]
}
fn add(a: V, b: V) -> V {
    std::array::from_fn(|i| a[i] + b[i])
}
fn sub(a: V, b: V) -> V {
    std::array::from_fn(|i| a[i] - b[i])
}
fn scale(a: V, k: f32) -> V {
    a.map(|v| v * k)
}
fn dot(a: V, b: V) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V, b: V) -> V {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn len(v: V) -> f32 {
    dot(v, v).sqrt()
}
fn unit(v: V) -> Option<V> {
    let n = len(v);
    (n.is_finite() && n > 0.0001).then(|| scale(v, 1. / n))
}
fn rotate(q: Q, v: V) -> V {
    let [x, y, z, _] = turn(q, [v[0], v[1], v[2], 0.]);
    [x, y, z]
}
fn axis(v: V, a: f32) -> Q {
    let (s, c) = (a * 0.5).sin_cos();
    [v[0] * s, v[1] * s, v[2] * s, c]
}
fn arc(a: V, b: V) -> Option<Q> {
    let (a, b) = (unit(a)?, unit(b)?);
    let d = dot(a, b).clamp(-1., 1.);
    if d > 0.99999 {
        return Some([0., 0., 0., 1.]);
    }
    Some(axis(unit(cross(a, b))?, d.acos()))
}
fn valid(q: Q) -> bool {
    (0.95..1.05).contains(&q.iter().map(|x| x * x).sum::<f32>())
}

// Elbow bends behind the wrist in the character's own frame. Keep a little
// bend at full extension. The player can always walk out of reach.
fn solve(upper: f32, lower: f32, target: V, pole: V) -> Option<(V, V)> {
    let dir = unit(target)?;
    let d = len(target).clamp((upper - lower).abs() + 0.005, upper + lower - 0.005);
    let along = (upper * upper - lower * lower + d * d) / (2. * d);
    let bend = (upper * upper - along * along).max(0.).sqrt();
    let across = unit(sub(pole, scale(dir, dot(pole, dir))))?;
    Some((add(scale(dir, along), scale(across, bend)), scale(dir, d)))
}
struct Kiss {
    lean: f32,
    pitch: f32,
    side: f32,
}

// Split the gap asymmetrically. Bending lowers the head as well as
// bringing it forward, so the taller player takes more of the reach.
fn kiss(distance: f32, higher: f32, length: f32) -> Kiss {
    let half = ((distance - 0.21) * 0.5).clamp(0., length * 0.5);
    // Even with a large height difference, each person takes part of the reach.
    let offset = (higher * 0.52).clamp(-half * 0.6, half * 0.6);
    let reach = (half + offset).clamp(0., length * 0.5);
    Kiss {
        lean: (reach / length).asin(),
        pitch: (-higher * 1.95).clamp(-0.37, 0.37),
        side: 0.,
    }
}

// Target the outside of the facing partner's upper arm or waist. Root
// distance alone overestimates this gap once both players lean forward.
fn kiss_target(shoulder: V, other: V, toward: V, side: f32) -> Option<V> {
    let d = sub(other, shoulder);
    if !d.into_iter().all(f32::is_finite) || len(d) > 1.2 {
        return None;
    }
    let right = [toward[1], -toward[0], 0.];
    let (clearance, drop) = if side < 0. {
        (0.125, 0.10)
    } else {
        (0.09, 0.30)
    };
    Some([
        side * (side * dot(d, right) + clearance).clamp(0.055, 0.25),
        (dot(d, toward) - 0.08).clamp(0.08, 0.40),
        (d[2] - drop).clamp(-0.4, 0.12),
    ])
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}
fn weight(kind: Gesture, t: f32) -> f32 {
    match kind {
        Gesture::Kiss => smooth(t / 0.85) * smooth((KISS_SECONDS - t) / 0.85),
        Gesture::HoldHands => smooth(t / 0.55),
    }
}
// Start between the two shoulders, in proportion to arm length. Lower the
// joined hands only as far as both wrists can reach, including on slopes.
fn meeting(a: V, b: V, right: bool, reach: [f32; 2]) -> Option<V> {
    let d = if right { sub(b, a) } else { sub(a, b) };
    let front = unit([-d[1], d[0], 0.])?;
    let mid = add(a, scale(sub(b, a), reach[0] / (reach[0] + reach[1])));
    let down = add(scale(front, 0.13), [0., 0., -0.55]);
    let mut t = 1f32;
    for (shoulder, r) in [(a, reach[0]), (b, reach[1])] {
        let v = sub(mid, shoulder);
        let spare = r * r - dot(v, v);
        if spare <= 0. {
            return Some(mid);
        }
        let along = dot(v, down);
        let dd = dot(down, down);
        t = t.min(((along * along + dd * spare).sqrt() - along) / dd);
    }
    Some(add(mid, scale(down, t)))
}

// Keep the wrists apart by about the thickness of a palm. Move the
// shared point forward so the shorter arm has room to bend at the elbow.
fn wrists(a: V, b: V, right: bool, reach: [f32; 2]) -> Option<[V; 2]> {
    let [x, y, z] = sub(b, a);
    let toward = unit([0.96 * x - 0.28 * y, 0.28 * x + 0.96 * y, 0.])?;
    let offset = add(
        scale(toward, 0.024),
        [0., 0., (z * 0.035).clamp(-0.012, 0.012)],
    );
    let center = meeting(add(a, offset), sub(b, offset), right, reach)?;
    Some([sub(center, offset), add(center, offset)])
}

#[derive(Clone, Copy)]
struct Grip {
    // World directions from this character's shoulder.
    elbow: V,
    wrist: V,
    fingers: V,
}

// Solve both arms in the same frame. Keep the elbows over their own
// hips, and split the wrist bend between the two forearms.
fn grips(
    shoulders: [V; 2],
    targets: [V; 2],
    right: bool,
    lengths: [[f32; 2]; 2],
) -> Option<[Grip; 2]> {
    let [x, y, _] = sub(shoulders[1], shoulders[0]);
    let across = unit([x, y, 0.])?;
    let front = scale([-across[1], across[0], 0.], if right { 1. } else { -1. });
    let arm = |i: usize, side| {
        let [upper, lower] = lengths[i];
        let pole = sub(scale(across, side), front);
        let (elbow, wrist) = solve(upper, lower, sub(targets[i], shoulders[i]), pole)?;
        Some(Grip {
            elbow,
            wrist,
            fingers: unit(sub(wrist, elbow))?,
        })
    };
    let mut pair = [arm(0, -0.23)?, arm(1, 0.23)?];
    let along = unit(add(pair[0].fingers, pair[1].fingers))?;
    let inward = scale(
        [
            0.96 * across[0] - 0.28 * across[1],
            0.28 * across[0] + 0.96 * across[1],
            0.,
        ],
        0.06,
    );
    pair[0].fingers = unit(add(along, inward))?;
    pair[1].fingers = unit(sub(along, inward))?;
    Some(pair)
}

const PALM: f32 = 0.08;

// Use a measured knuckle even on a game-driven wrist. Bound the extra
// correction so one curled finger cannot pull a wrist through its partner.
fn contact_error(wrist: V, target: V, actual: Option<V>, wanted: V) -> V {
    let error = sub(target, wrist);
    let Some(actual) = actual else { return error };
    let offset = scale(sub(wanted, actual), PALM);
    add(error, scale(offset, 0.018 / len(offset).max(0.018)))
}

// Keep the couple's shared hand position. When both palms are visible,
// split their remaining separation equally instead of having each wrist
// independently aim at a point that can leave daylight between hands.
fn pair_errors(errors: [V; 2], targets: [V; 2], palms: [Option<V>; 2]) -> [V; 2] {
    let [Some(a), Some(b)] = palms else {
        return errors;
    };
    let Some(axis) = unit(sub(targets[1], targets[0])) else {
        return errors;
    };
    let gap = sub(b, a);
    if !(0.0..=0.16).contains(&len(gap)) || errors.iter().any(|e| len(*e) > 0.32) {
        return errors;
    }
    let drift = scale(add(errors[0], errors[1]), 0.5);
    let miss = sub(gap, scale(axis, 0.028));
    let half = scale(miss, 0.5 * (0.08 / len(miss).max(0.08)));
    [add(drift, half), sub(drift, half)]
}

#[derive(Clone, Copy)]
struct Joint {
    index: usize,
    base: Q,
    target: Q,
}
impl Joint {
    fn blend(self, game: Q, weight: f32, composing: bool) -> Option<Q> {
        // A local animation may leave this slot unset. Only fill it after
        // the driver has had its chance to identify driven bones.
        let from = if composing && !super::is_set(game.map(f32::to_bits)) {
            self.base
        } else {
            game
        };
        (valid(from) && valid(self.target)).then(|| blend_rotation(from, self.target, weight))
    }
}

enum Pose {
    Kiss {
        spine: Joint,
        head: Option<Joint>,
        arms: [Option<[Joint; 2]>; 2],
        wrists: [Option<Joint>; 2],
    },
    Hold {
        arm: [Joint; 2],
        wrist: Option<Joint>,
    },
}
impl Pose {
    // A missing look or idle track mustn't cancel the rest of the pose.
    // Always apply the shoulder and elbow together.
    fn apply(&self, mut write: impl FnMut(Joint, Option<Joint>) -> bool) -> bool {
        match *self {
            Self::Kiss {
                spine,
                head,
                arms,
                wrists,
            } => {
                let leaning = write(spine, None);
                if leaning && let Some(head) = head {
                    write(head, None);
                }
                for (arm, wrist) in arms.into_iter().zip(wrists) {
                    if let Some([shoulder, elbow]) = arm
                        && write(shoulder, Some(elbow))
                        && let Some(wrist) = wrist
                    {
                        write(wrist, None);
                    }
                }
                leaning
            }
            Self::Hold {
                arm: [shoulder, elbow],
                wrist,
            } => {
                let holding = write(shoulder, Some(elbow));
                if holding && let Some(wrist) = wrist {
                    write(wrist, None);
                }
                holding
            }
        }
    }
}

type HipSample = Arc<Mutex<Option<[Q; 2]>>>;

struct Overlay {
    bones: Arc<Bones>,
    skeleton: usize,
    print: u32,
    at: Instant,
    pose: Pose,
    hips: Option<([usize; 2], HipSample)>,
    walk: Option<WalkPose>,
    weight: f32,
}
static LOCAL: AtomicUsize = AtomicUsize::new(0);
static OTHER: AtomicUsize = AtomicUsize::new(0);
static FRAME: RwLock<Option<[Overlay; 2]>> = RwLock::new(None);
static APPLIED: AtomicU8 = AtomicU8::new(0);

pub(crate) fn applied() -> bool {
    APPLIED.load(Ordering::Acquire) == 3
}
pub(crate) fn clear() {
    LOCAL.store(0, Ordering::Release);
    OTHER.store(0, Ordering::Release);
    if let Ok(mut f) = FRAME.write() {
        *f = None;
        APPLIED.store(0, Ordering::Release);
    }
}

// The normal pose stream can replace a shoulder or head later in the frame.
// Reapply only the two participants' joints immediately before composition.
// SAFETY: the live job and its map, as in super::write.
pub(super) unsafe fn apply(skeleton: usize, frame: usize, map: usize, composing: bool) {
    if skeleton == 0 || frame == 0 || map == 0 {
        return;
    }
    let side = if LOCAL.load(Ordering::Acquire) == skeleton {
        0
    } else if OTHER.load(Ordering::Acquire) == skeleton {
        1
    } else {
        return;
    };
    let Ok(current) = FRAME.try_read() else {
        return;
    };
    let Some(pair) = current.as_ref() else { return };
    let o = &pair[side];
    let bones = &o.bones;
    if o.skeleton != skeleton
        || o.at.elapsed() > Duration::from_millis(150)
        || (o.weight <= 0. && o.walk.is_none())
    {
        return;
    }
    // SAFETY: live skeleton supplied by drivers, same guards as pose playback.
    unsafe {
        let Some((_, shared, _)) = shape(skeleton) else {
            return;
        };
        if shared != bones.driven.len() || !bones.known() || rig_print(skeleton, shared) != o.print
        {
            return;
        }
        // Only the driver pass sees the underlying walk before our own
        // steps. Measuring it again at composition would feed them back.
        if !composing && let Some((indices, sample)) = &o.hips {
            let read = |i| {
                if i >= shared || !bones.animated(i) {
                    return None;
                }
                let q = slots(frame, map, i).0?.read_unaligned();
                valid(q).then_some(q)
            };
            if let [Some(left), Some(right)] = indices.map(read)
                && let Ok(mut slot) = sample.try_lock()
            {
                *slot = Some([left, right]);
            }
        }
        let prepare = |joint: Joint, weight: f32| {
            let i = joint.index;
            if i >= shared || !bones.animated(i) {
                return None;
            }
            let slot = slots(frame, map, i).0?;
            let value = joint.blend(slot.read_unaligned(), weight, composing)?;
            Some((slot, value))
        };
        let applied = o.weight > 0.
            && o.pose.apply(|first, second| {
                let Some((a, q)) = prepare(first, o.weight) else {
                    return false;
                };
                if let Some(second) = second {
                    let Some((b, r)) = prepare(second, o.weight) else {
                        return false;
                    };
                    b.write_unaligned(r);
                }
                a.write_unaligned(q);
                true
            });
        if let Some(walk) = &o.walk {
            // Validate both legs before writing either one. A missing foot
            // rotation can stay with the game, just like a missing wrist.
            let [left, right] = &walk.legs;
            let steps = [left.hip, left.knee, right.hip, right.knee]
                .map(|joint| prepare(joint, walk.weight));
            if let [Some(a), Some(b), Some(c), Some(d)] = steps {
                for (slot, value) in [a, b, c, d] {
                    slot.write_unaligned(value);
                }
                for foot in [left.ankle, right.ankle].into_iter().flatten() {
                    if let Some((slot, value)) = prepare(foot, walk.weight) {
                        slot.write_unaligned(value);
                    }
                }
            }
        }
        if composing && applied {
            APPLIED.fetch_or(1 << side, Ordering::Release);
        }
    }
}

fn pos(b: &Bone) -> V {
    [b.t[0], b.t[1], b.t[2]]
}
fn world_bone(m: &Mod, ped: Guid, i: usize) -> Option<V> {
    let p = xyz(script::entity::get_world_position_of_entity_bone(
        m,
        ped,
        i.try_into().ok()?,
    )?);
    p.into_iter().all(f32::is_finite).then_some(p)
}

#[derive(Clone, Copy)]
struct Pivot {
    index: usize,
    parent: Q,
    rotation: Q,
}
impl Pivot {
    fn new(index: usize, bones: &[Bone], parents: &[Option<usize>]) -> Option<Self> {
        let parent = bones[parents[index]?].q;
        let rotation = bones[index].q;
        (valid(parent) && valid(rotation)).then_some(Self {
            index,
            parent,
            rotation,
        })
    }
    fn turned(self, change: Q) -> Joint {
        Joint {
            index: self.index,
            base: mul(conj(self.parent), self.rotation),
            target: mul(conj(self.parent), mul(change, self.rotation)),
        }
    }
}

struct Palm {
    knuckle: usize,
    hand: Option<Hand>,
}

struct Hand {
    pivot: Pivot,
    direction: V,
    lower: V,
}
impl Hand {
    fn aim(&self, forearm: Q, fingers: V) -> Option<Joint> {
        // Limit the final angle between the hand and forearm. An idle
        // animation can already have bent the wrist before we take over.
        let wanted = rotate(conj(forearm), fingers);
        let turn = arc(self.lower, wanted)?;
        let angle = 2. * turn[3].clamp(0., 1.).acos();
        let target = if angle > 0.69 {
            let hinge = unit([turn[0], turn[1], turn[2]])?;
            rotate(axis(hinge, 0.69), self.lower)
        } else {
            wanted
        };
        Some(self.pivot.turned(arc(self.direction, target)?))
    }
}

struct Arm {
    shoulder: Pivot,
    elbow: Pivot,
    wrist: usize,
    upper: V,
    lower: V,
}
impl Arm {
    // Read the first knuckles even when the game drives the fingers.
    // Without a clear palm direction leave the wrist at its natural angle.
    fn palm(&self, bones: &[Bone], parents: &[Option<usize>], known: &Bones) -> Option<Palm> {
        // Some rigs put a palm joint between the wrist and the fingers.
        // Pick one point per branch, never three joints of the same finger.
        let mut candidates = Vec::new();
        let below = |i: usize, root| {
            std::iter::successors(parents[i], |&j| parents[j])
                .take(12)
                .any(|j| j == root)
        };
        for i in self.wrist + 1..bones.len() {
            let d = sub(pos(&bones[i]), pos(&bones[self.wrist]));
            if (0.045..0.14).contains(&len(d)) && below(i, self.wrist) {
                candidates.push((i, d));
            }
        }
        // Work from the tips back to the wrist. At a shared parent keep
        // the distinct branches. On a single chain keep the nearest knuckle.
        let mut points: Vec<(usize, V)> = Vec::new();
        for (i, d) in candidates.into_iter().rev() {
            let mut children = points.iter_mut().filter(|(j, _)| below(*j, i));
            if let Some(point) = children.next() {
                if children.next().is_none() && (len(d) - PALM).abs() < (len(point.1) - PALM).abs()
                {
                    *point = (i, d);
                }
            } else {
                points.push((i, d));
            }
        }
        let sum = points.iter().fold([0.; 3], |v, (_, d)| add(v, *d));
        if points.len() < 3 || len(sum) < 0.045 * points.len() as f32 {
            return None;
        }
        let direction = unit(sum)?;
        let center = scale(sum, 1. / points.len() as f32);
        let (knuckle, _) = points
            .into_iter()
            .min_by(|(_, a), (_, b)| len(sub(*a, center)).total_cmp(&len(sub(*b, center))))?;
        let hand = Pivot::new(self.wrist, bones, parents)
            .filter(|_| known.animated(self.wrist))
            .map(|pivot| Hand {
                pivot,
                direction,
                lower: self.lower,
            });
        Some(Palm { knuckle, hand })
    }

    fn aim(&self, axes: &Axes, target: V, pole: V, parent_turn: Q) -> Option<([Joint; 2], Q)> {
        let (elbow, wrist) = solve(len(self.upper), len(self.lower), target, pole)?;
        self.bend(axes, elbow, wrist, parent_turn)
    }

    fn bend(&self, axes: &Axes, elbow: V, wrist: V, parent_turn: Q) -> Option<([Joint; 2], Q)> {
        // The shoulders inherit the lean. Undo it before working out the
        // joint turns so both wrists stay where we aimed in the world.
        let relative = |v| rotate(conj(parent_turn), axes.map(v));
        let bend = arc(self.upper, relative(elbow))?;
        let lower = arc(rotate(bend, self.lower), relative(sub(wrist, elbow)))?;
        let elbow_change = mul(mul(conj(bend), lower), bend);
        Some((
            [self.shoulder.turned(bend), self.elbow.turned(elbow_change)],
            mul(lower, bend),
        ))
    }
}

struct Axes {
    right: V,
    forward: V,
    up: V,
}
impl Axes {
    // The head can already be looking aside when we capture the idle.
    // Estimate a horizontal direction only for a dense, coherent group
    // of nearby descendants. Never assume a face joint number or axis.
    fn face_direction(&self, offsets: impl Iterator<Item = V>) -> Option<V> {
        let mut sum = [0.; 3];
        let mut count = 0;
        for offset in offsets {
            let flat = sub(offset, scale(self.up, dot(offset, self.up)));
            if len(offset) <= 0.20 && (0.04..0.17).contains(&len(flat)) {
                sum = add(sum, flat);
                count += 1;
            }
        }
        let face = unit(sum)?;
        (count >= 8 && len(sum) / count as f32 > 0.045 && dot(face, self.forward) > 0.2)
            .then_some(face)
    }

    fn look_at(&self, face: V) -> Q {
        let angle = dot(face, self.right).atan2(dot(face, self.forward));
        axis(self.up, angle.clamp(-0.7, 0.7))
    }

    // A held prop can hide one arm. The remaining shoulder and spine still
    // define the body axes without borrowing bone indices from another rig.
    fn from_shoulders(head: V, spine: V, shoulders: [Option<V>; 2]) -> Option<Self> {
        let up = unit(sub(head, spine))?;
        let across = match shoulders {
            [Some(left), Some(right)] => sub(right, left),
            [None, Some(right)] => sub(right, spine),
            [Some(left), None] => sub(spine, left),
            [None, None] => return None,
        };
        let forward = unit(cross(up, across))?;
        Some(Self {
            up,
            forward,
            right: cross(forward, up),
        })
    }

    // Use the same off-axis point in the rig and in the world
    // to express the player's facing in the rig's coordinates.
    fn from_reference(local: [V; 3], world: [V; 3], right: V) -> Option<Self> {
        let basis =
            |[head, spine, point]: [V; 3]| Self::from_shoulders(head, spine, [None, Some(point)]);
        let a = basis(local)?;
        let b = basis(world)?;
        let right = unit(a.map([dot(right, b.right), dot(right, b.forward), 0.]))?;
        Some(Self {
            right,
            forward: cross(a.up, right),
            up: a.up,
        })
    }

    // The upper body can turn independently of the feet. Express the
    // direction to the visible partner in the character's current frame.
    fn facing(&self, yaw: f32, toward: V) -> Self {
        let (s, c) = yaw.sin_cos();
        let forward = self.map([
            c * toward[0] + s * toward[1],
            -s * toward[0] + c * toward[1],
            0.,
        ]);
        Self {
            right: cross(forward, self.up),
            forward,
            up: self.up,
        }
    }

    fn map(&self, v: V) -> V {
        add(
            add(scale(self.right, v[0]), scale(self.forward, v[1])),
            scale(self.up, v[2]),
        )
    }
}

// The player can be carried by a position correction even if their game
// never started a walking task. Move just the follower's legs in that
// case. Each client uses measured travel on its own screen.
#[derive(Default)]
struct Stride {
    previous: Option<(V, f32)>,
    distance: f32,
    weight: f32,
    speed: f32,
    hips: HipMotion,
}

#[derive(Default)]
struct HipMotion {
    anchor: Option<([Q; 2], f32)>,
    moved: Option<bool>,
    last: f32,
}

impl HipMotion {
    // The network flag describes the sender. A copy can still be frozen,
    // or the pose stream may already be animating a step ahead of the flag.
    fn observed(&mut self, hips: Option<[Q; 2]>, distance: f32, t: f32) -> Option<bool> {
        if t - self.last > 0.15 {
            *self = Self::default();
        }
        let Some(now) = hips.filter(|q| q.iter().copied().all(valid)) else {
            return self.moved;
        };
        self.last = t;
        let (before, start) = *self.anchor.get_or_insert((now, distance));
        let changed = before.into_iter().zip(now).any(|(a, b)| {
            // About five degrees, treating q and -q as the same rotation.
            let dot = |x: Q, y: Q| x.into_iter().zip(y).map(|(i, j)| i * j).sum::<f32>();
            dot(a, b).powi(2) < 0.998 * dot(a, a) * dot(b, b)
        });
        if changed {
            self.anchor = Some((now, distance));
            self.moved = Some(true);
        } else if distance - start >= if self.moved == Some(true) { 0.48 } else { 0.30 } {
            // Once walking, allow a little more distance at the end of
            // the swing where the hips pause before reversing.
            self.moved = Some(false);
        }
        self.moved
    }
}

impl Stride {
    fn update(&mut self, here: V, t: f32, native_walk: bool, hips: Option<[Q; 2]>) {
        let Some((before, stamp)) = self.previous.replace((here, t)) else {
            return;
        };
        let dt = t - stamp;
        let step = (here[0] - before[0]).hypot(here[1] - before[1]);
        if !(0.001..=0.15).contains(&dt) || !step.is_finite() || step > 0.35 {
            self.speed = 0.;
            self.weight = 0.;
            self.hips = HipMotion::default();
            return;
        }
        let travel = step.min(3.8 * dt);
        self.speed += (travel / dt - self.speed) * (dt * 10.).min(1.);
        self.distance += travel;
        let target = if self
            .hips
            .observed(hips, self.distance, t)
            .unwrap_or(native_walk)
        {
            0.
        } else {
            smooth((self.speed - 0.1) / 0.85)
        };
        self.weight += (target - self.weight).clamp(-dt * 7., dt * 6.);
    }
}

// One cycle covers two steps. While a foot is on the ground, move it
// backwards against the body at walking speed. Lift it on the return.
fn step_angles(phase: f32) -> (f32, f32, f32) {
    let t = phase.rem_euclid(1.) * 2.;
    let swing = (t - 1.).max(0.);
    let forward = if t < 1. {
        1. - 2. * t
    } else {
        2. * smooth(swing) - 1.
    };
    let lift = (swing * std::f32::consts::PI).sin().powi(2);
    let knee = 0.14 + 0.76 * lift;
    let hip = (forward * 0.38).asin() + knee * 0.5;
    (hip, hip - knee, -0.23 * lift)
}

struct Leg {
    hip: Pivot,
    knee: Pivot,
    ankle: Option<Pivot>,
    upper: V,
    lower: V,
}
struct StepPose {
    hip: Joint,
    knee: Joint,
    ankle: Option<Joint>,
}
struct WalkPose {
    legs: [StepPose; 2],
    weight: f32,
}

impl Leg {
    fn step(&self, axes: &Axes, phase: f32) -> Option<StepPose> {
        let (hip, knee, foot) = step_angles(phase);
        let direction = |a: f32| axes.map([0., a.sin(), -a.cos()]);
        let thigh = arc(self.upper, direction(hip))?;
        let shin = arc(self.lower, direction(knee))?;
        Some(StepPose {
            hip: self.hip.turned(thigh),
            knee: self.knee.turned(mul(conj(thigh), shin)),
            ankle: self
                .ankle
                .map(|p| p.turned(mul(conj(shin), axis(axes.right, foot)))),
        })
    }
}

// Find two downward chains below the torso. Do not use joint indices
// from another player or take over game-driven thigh or knee joints.
fn find_legs(
    bones: &[Bone],
    parents: &[Option<usize>],
    known: &Bones,
    axes: &Axes,
    head: usize,
    spine: usize,
) -> Option<[Leg; 2]> {
    let p = |i: usize| pos(&bones[i]);
    let joint = |i: usize| {
        std::iter::successors(parents[i], |&j| parents[j])
            .take(20)
            .find(|&j| known.animated(j) && len(sub(p(i), p(j))) > 0.20)
    };
    let mut sides: [Option<(f32, Leg)>; 2] = [None, None];
    for ankle in 0..bones.len() {
        let Some(knee) = joint(ankle) else { continue };
        let Some(hip) = joint(knee) else { continue };
        let upper = sub(p(knee), p(hip));
        let lower = sub(p(ankle), p(knee));
        let x = dot(sub(p(hip), p(spine)), axes.right);
        if !(0.035..0.24).contains(&x.abs())
            || !(0.56..1.1).contains(&dot(sub(p(head), p(hip)), axes.up))
            || ![upper, lower]
                .into_iter()
                .all(|v| (0.28..0.58).contains(&len(v)) && dot(v, axes.up) < -0.22)
        {
            continue;
        }
        let score = (len(upper) - len(lower)).abs()
            + (len(lower) - 0.43).abs()
            + if known.animated(ankle) { 0. } else { 0.12 };
        let which = &mut sides[usize::from(x > 0.)];
        if which.as_ref().is_some_and(|(best, _)| *best <= score) {
            continue;
        }
        let Some(hip) = Pivot::new(hip, bones, parents) else {
            continue;
        };
        let Some(knee) = Pivot::new(knee, bones, parents) else {
            continue;
        };
        *which = Some((
            score,
            Leg {
                hip,
                knee,
                ankle: Pivot::new(ankle, bones, parents),
                upper,
                lower,
            },
        ));
    }
    let [Some((_, left)), Some((_, right))] = sides else {
        return None;
    };
    Some([left, right])
}

struct Body {
    bones: Arc<Bones>,
    skeleton: usize,
    print: u32,
    axes: Axes,
    head: usize,
    chin: Option<Pivot>,
    face: Option<V>,
    spine: Option<Pivot>,
    length: f32,
    higher: f32,
    arms: [Option<Arm>; 2],
    palms: [Option<Palm>; 2],
    legs: Option<[Leg; 2]>,
}

// The elbow can position a wrist even when the game drives its rotation.
// Include read-only branch points (the roots of the fingers) as endpoints.
// The shoulder and elbow themselves still have to be animated.
fn wrist_candidates(parents: &[Option<usize>], known: &Bones) -> Vec<bool> {
    let mut children = vec![0_usize; parents.len()];
    for &parent in parents.iter().flatten() {
        children[parent] += 1;
    }
    children
        .into_iter()
        .enumerate()
        .map(|(i, n)| known.animated(i) || n >= 2)
        .collect()
}

// Identify arm chains by their two long segments and shoulder height. Never
// reuse a bone number from another model. The head tag is also used by nameplates.
impl Body {
    fn capture(m: &Mod, me: Guid, hand: Option<bool>) -> Result<Self, &'static str> {
        if super::OFF.load(Ordering::Acquire) || !super::HOOKED.load(Ordering::Acquire) {
            return Err("pose driver");
        }
        let head = script::ped::get_ped_bone_index(m, me, 21030)
            .and_then(|i| usize::try_from(i).ok())
            .ok_or("head index")?;
        let (skeleton, print, bones, parents) = pool::with_skeleton(me, |s| {
            // SAFETY: same shared prefix and composed transform buffer as sample,
            // copied while the skeleton is live under the native lock.
            unsafe {
                let (buffer, count, n) = shape(s)?;
                if head >= count {
                    return None;
                }
                let data =
                    std::slice::from_raw_parts((buffer + 48 * (n + 1)) as *const Bone, count);
                let parents: Vec<_> = (0..count).map(|i| parent(s, count, i)).collect();
                Some((s, rig_print(s, count), data.to_vec(), parents))
            }
        })
        .flatten()
        .ok_or("skeleton")?;
        let known = bones_of(print, bones.len());
        if !known.known() {
            return Err("learning rig");
        }
        let p = |i: usize| pos(&bones[i]);
        let ancestors = |i: usize| std::iter::successors(parents[i], |&j| parents[j]).take(32);
        let spine = ancestors(head)
            .filter(|&j| (hand.is_some() || known.animated(j)) && parents[j].is_some())
            .filter(|&j| (0.38..0.82).contains(&len(sub(p(head), p(j)))))
            .min_by(|&a, &b| {
                let score = |j| (len(sub(p(head), p(j))) - 0.58).abs();
                score(a).total_cmp(&score(b))
            })
            .ok_or("torso")?;
        let length = len(sub(p(head), p(spine)));
        let head_at = world_bone(m, me, head).ok_or("head position")?;
        let yaw = world::heading(m, me).ok_or("facing")?.to_radians();
        let right = [yaw.cos(), yaw.sin(), 0.];
        let mut sides: [Option<(f32, Arm, Option<Palm>)>; 2] = [None, None];
        let joint = |i| ancestors(i).find(|&j| known.animated(j) && len(sub(p(i), p(j))) > 0.15);
        let tips = wrist_candidates(&parents, &known);
        for wrist in (0..bones.len()).filter(|&i| tips[i]) {
            let Some(elbow) = joint(wrist) else { continue };
            let Some(shoulder) = joint(elbow) else {
                continue;
            };
            if !ancestors(shoulder).any(|j| j == spine) || ancestors(head).any(|j| j == shoulder) {
                continue;
            }
            let upper = sub(p(elbow), p(shoulder));
            let lower = sub(p(wrist), p(elbow));
            if !(0.18..0.43).contains(&len(upper))
                || !(0.16..0.39).contains(&len(lower))
                || !(0.15..0.52).contains(&len(sub(p(shoulder), p(head))))
            {
                continue;
            }
            let Some(at) = world_bone(m, me, shoulder) else {
                continue;
            };
            let x = dot(sub(at, head_at), right);
            if !(0.08..0.4).contains(&x.abs()) || !(-0.4..0.03).contains(&(at[2] - head_at[2])) {
                continue;
            }
            let side = &mut sides[usize::from(x > 0.)];
            let mut score =
                (len(upper) - 0.3).abs() + (len(lower) - 0.26).abs() + (x.abs() - 0.19).abs();
            if side.as_ref().is_none_or(|(best, ..)| score < *best) {
                let Some(shoulder) = Pivot::new(shoulder, &bones, &parents) else {
                    continue;
                };
                let Some(elbow) = Pivot::new(elbow, &bones, &parents) else {
                    continue;
                };
                let arm = Arm {
                    shoulder,
                    elbow,
                    wrist,
                    upper,
                    lower,
                };
                let palm = arm.palm(&bones, &parents, &known);
                // Forearm helpers can be a better length match than the wrist.
                // Prefer a chain ending at actual fingers.
                if palm.is_none() {
                    score += 0.10;
                }
                if side.as_ref().is_none_or(|(best, ..)| score < *best) {
                    *side = Some((score, arm, palm));
                }
            }
        }
        let mut palms = [None, None];
        let arms: [Option<Arm>; 2] = std::array::from_fn(|i| {
            sides[i].take().map(|(_, arm, palm)| {
                palms[i] = palm;
                arm
            })
        });
        if let Some(right) = hand
            && arms[usize::from(right)].is_none()
        {
            return Err(if right { "right arm" } else { "left arm" });
        }
        let shoulders = arms
            .each_ref()
            .map(|arm| arm.as_ref().map(|a| p(a.shoulder.index)));
        let reference = || {
            let up = unit(sub(p(head), p(spine)))?;
            let reach = |i| len(cross(up, sub(p(i), p(spine))));
            let guide = (0..bones.len())
                .filter(|&i| known.animated(i) && (0.1..1.2).contains(&reach(i)))
                .max_by(|&a, &b| reach(a).total_cmp(&reach(b)))?;
            Axes::from_reference(
                [p(head), p(spine), p(guide)],
                [
                    head_at,
                    world_bone(m, me, spine)?,
                    world_bone(m, me, guide)?,
                ],
                right,
            )
        };
        let shoulders = || Axes::from_shoulders(p(head), p(spine), shoulders);
        let axes = if hand.is_none() {
            reference().or_else(shoulders)
        } else {
            shoulders().or_else(reference)
        }
        .ok_or("body direction")?;
        let legs = if hand == Some(false) {
            find_legs(&bones, &parents, &known, &axes, head, spine)
        } else {
            None
        };
        let face = hand
            .is_none()
            .then(|| {
                axes.face_direction(
                    (head + 1..bones.len())
                        .filter(|&i| ancestors(i).any(|j| j == head))
                        .map(|i| sub(p(i), p(head))),
                )
            })
            .flatten();
        let chin = std::iter::once(head)
            .chain(ancestors(head))
            .take_while(|&j| j != spine && len(sub(p(j), p(head))) < 0.16)
            .filter(|&j| known.animated(j))
            .find_map(|j| Pivot::new(j, &bones, &parents));
        Ok(Self {
            legs,
            bones: known,
            skeleton,
            print,
            axes,
            head,
            chin,
            face,
            spine: if hand.is_none() {
                Some(Pivot::new(spine, &bones, &parents).ok_or("torso rotation")?)
            } else {
                None
            },
            length,
            higher: 0.,
            arms,
            palms,
        })
    }

    fn pose(&self, m: &Mod, ped: Guid, goal: Goal, weight: f32) -> Option<Overlay> {
        if pool::with_skeleton(ped, |s| s) != Some(self.skeleton) {
            return None;
        }
        let pose = match goal {
            Goal::Kiss {
                targets,
                toward,
                pose,
            } => {
                let yaw = world::heading(m, ped)?.to_radians();
                if !yaw.is_finite() {
                    return None;
                }
                let facing = self.axes.facing(yaw, toward);
                let mut arms = [None; 2];
                let mut wrists = [None; 2];
                let lean = mul(
                    axis(facing.forward, pose.side),
                    axis(facing.right, -pose.lean),
                );
                let tilt = axis(facing.forward, 0.13);
                let chin = axis(facing.right, pose.pitch);
                let look = facing.look_at(self.face.unwrap_or(self.axes.forward));

                // Each right arm goes lower than the facing left arm.
                for (i, arm) in self.arms.iter().enumerate() {
                    let Some(arm) = arm else { continue };
                    let side = if i == 0 { -1. } else { 1. };
                    let Some(target) = targets[i] else { continue };
                    if let Some((joints, forearm)) =
                        arm.aim(&facing, target, [side * 0.95, -0.45, -1.], lean)
                    {
                        arms[i] = Some(joints);
                        let along = facing.map([0., 1., if i == 0 { 0.15 } else { -0.20 }]);
                        wrists[i] = self.palms[i]
                            .as_ref()
                            .and_then(|p| p.hand.as_ref())
                            .and_then(|h| h.aim(mul(lean, forearm), along));
                    }
                }
                Pose::Kiss {
                    spine: self.spine?.turned(lean),
                    head: self
                        .chin
                        .map(|head| head.turned(mul(conj(lean), mul(mul(chin, tilt), look)))),
                    arms,
                    wrists,
                }
            }
            Goal::Hold { right, grip } => {
                let arm = self.arms[usize::from(right)].as_ref()?;
                let (s, c) = world::heading(m, ped)?.to_radians().sin_cos();
                let local = |d: V| [c * d[0] + s * d[1], -s * d[0] + c * d[1], d[2]];
                let (arm, forearm) = arm.bend(
                    &self.axes,
                    local(grip.elbow),
                    local(grip.wrist),
                    [0., 0., 0., 1.],
                )?;
                let wrist = self.palms[usize::from(right)]
                    .as_ref()
                    .and_then(|p| p.hand.as_ref())
                    .and_then(|hand| hand.aim(forearm, self.axes.map(local(grip.fingers))));
                Pose::Hold { arm, wrist }
            }
        };
        Some(Overlay {
            skeleton: self.skeleton,
            print: self.print,
            bones: self.bones.clone(),
            at: Instant::now(),
            pose,
            hips: None,
            walk: None,
            weight,
        })
    }
}

enum Goal {
    Kiss {
        targets: [Option<V>; 2],
        toward: V,
        pose: Kiss,
    },
    Hold {
        right: bool,
        grip: Grip,
    },
}

#[derive(Default)]
struct Contact {
    offset: Option<f32>,
    side: f32,
}

impl Contact {
    fn measure(&mut self, heads: [V; 2], toward: V, distance: f32, weight: f32) {
        let d = sub(heads[1], heads[0]);
        let forward = dot(d, toward);
        let across = dot(d, [toward[1], -toward[0], 0.]);
        if !(0.0..=1.2).contains(&forward) || !(0.0..=0.25).contains(&across.abs()) {
            return;
        }
        // Measure the starting offset once, before the lean moves the
        // heads. Otherwise the lean itself shortens the next frame's goal.
        if weight < 0.10 {
            self.offset
                .get_or_insert((forward - distance).clamp(-0.10, 0.10));
        }
        if weight >= 0.95 {
            // Each person takes half of the lateral adjustment in their
            // own frame. Keep a single bad sample from tilting the torso.
            self.side = (self.side * 0.96 + across * 0.18).clamp(-0.05, 0.05);
        }
    }
}

#[derive(Default)]
struct Lean {
    start: Option<f32>,
    extra: f32,
}

impl Lean {
    // Compare head travel with the intended reach in the direction of
    // the other player. Ignore root motion and let the pose ease out.
    fn adjust(
        &mut self,
        forward: f32,
        pose: &mut Kiss,
        length: f32,
        weight: f32,
    ) -> Option<(i32, i32)> {
        if !forward.is_finite() || forward.abs() > 0.65 {
            return None;
        }
        let start = *self.start.get_or_insert(forward);
        let travel = forward - start;
        let reach = length * pose.lean.sin();
        if weight >= 0.99 {
            let error = reach - travel;
            self.extra = (self.extra * 0.95 + error * 0.18 / length).clamp(-0.14, 0.14);
        }
        pose.lean = (pose.lean + self.extra).clamp(pose.lean * 0.4, 0.60);
        Some((
            (travel * 100.).round() as i32,
            (reach * 100.).round() as i32,
        ))
    }
}

// Both bodies on this screen use one phase and shared contact targets. The
// partner is a visual replica. Only the local player's own pose goes out.
pub(crate) struct Motion {
    bodies: [Body; 2],
    correction: [V; 2],
    lean: [Lean; 2],
    contact: Contact,
    stride: Stride,
    hip_sample: HipSample,
    logged: bool,
    grip_logged: bool,
}

// One character can finish an idle transition while the other starts
// one. Keep each successful capture for this offer, on the same skeleton.
#[derive(Default)]
pub(crate) struct Preparation {
    bodies: [Option<Body>; 2],
    waiting: [Option<&'static str>; 2],
}

impl Preparation {
    pub(crate) fn capture(
        &mut self,
        m: &Mod,
        me: Guid,
        partner: Guid,
        hand: Option<bool>,
    ) -> Result<Motion, &'static str> {
        let hands = [hand, hand.map(|right| !right)];
        for (i, ped) in [me, partner].into_iter().enumerate() {
            let body = &mut self.bodies[i];
            if body
                .as_ref()
                .is_none_or(|b| pool::with_skeleton(ped, |s| s) != Some(b.skeleton))
            {
                let capture = Body::capture(m, ped, hands[i]);
                let reason = capture.as_ref().err().copied();
                if let Some(reason) = reason
                    && self.waiting[i] != Some(reason)
                {
                    let who = if i == 0 { "local" } else { "partner" };
                    m.log(&format!("gestures: waiting for {who} {reason}"));
                }
                self.waiting[i] = reason;
                *body = capture.ok();
            }
        }
        let [own, other] = &self.bodies;
        let (Some(a), Some(b)) = (own.as_ref(), other.as_ref()) else {
            return Err(match (own.is_some(), other.is_some()) {
                (false, true) => "Your character's pose isn't ready. Try again.",
                (true, false) => "The other character's pose isn't ready. Try again.",
                _ => "Both characters' poses need to settle. Try again.",
            });
        };
        if a.skeleton == b.skeleton {
            return Err("The two characters couldn't be matched. Try again.");
        }
        // Only the kiss needs the difference in head heights. Measure
        // both at the same time and with the same bone lookup.
        let higher = if hand.is_none() {
            let height = |ped, index| {
                world_bone(m, ped, index)
                    .map(|p| p[2])
                    .ok_or("Could not line up the kiss. Try again.")
            };
            let higher = height(me, a.head)? - height(partner, b.head)?;
            if !higher.is_finite() || higher.abs() > 0.6 {
                return Err("Stand on level ground for a kiss.");
            }
            higher
        } else {
            0.
        };
        let [Some(mut own), Some(mut other)] = std::mem::take(&mut self.bodies) else {
            return Err("Could not line up the pose. Try again.");
        };
        own.higher = higher;
        other.higher = -higher;
        Ok(Motion {
            bodies: [own, other],
            correction: [[0.; 3]; 2],
            lean: Default::default(),
            contact: Contact::default(),
            stride: Stride::default(),
            hip_sample: HipSample::default(),
            logged: false,
            grip_logged: false,
        })
    }
}

impl Motion {
    pub(crate) fn show(
        &mut self,
        m: &Mod,
        me: Guid,
        partner: Guid,
        kind: Gesture,
        right: bool,
        t: f32,
        native_walk: bool,
    ) -> Option<()> {
        if super::OFF.load(Ordering::Acquire) {
            return None;
        }
        let here = xyz(game::coords(m, me)?);
        let there = xyz(game::coords(m, partner)?);
        let d = sub(there, here);
        let distance = d[0].hypot(d[1]);
        if !distance.is_finite() || distance > 2.5 {
            return None;
        }
        let [a, b] = &self.bodies;
        let mut w = weight(kind, t);
        let goals =
            if kind == Gesture::HoldHands {
                let arms = [
                    a.arms[usize::from(right)].as_ref()?,
                    b.arms[usize::from(!right)].as_ref()?,
                ];
                let shoulders = [
                    world_bone(m, me, arms[0].shoulder.index)?,
                    world_bone(m, partner, arms[1].shoulder.index)?,
                ];
                let reach = arms.map(|arm| len(arm.upper) + len(arm.lower) - 0.012);
                // Relax both arms when the follower falls beyond reach instead
                // of pointing at an unreachable midpoint across the gap.
                let spare = reach[0] + reach[1] - len(sub(shoulders[0], shoulders[1]));
                w *= smooth((spare - 0.04) / 0.31);
                if w < 0.5 {
                    self.correction = [[0.; 3]; 2];
                }
                let targets = wrists(shoulders[0], shoulders[1], right, reach)?;
                let adjusted = std::array::from_fn(|i| add(targets[i], self.correction[i]));
                let lengths = arms.map(|arm| [len(arm.upper), len(arm.lower)]);
                let grips = grips(shoulders, adjusted, right, lengths)?;
                let mut palms = [None; 2];
                let mut errors = [None; 2];
                for i in 0..2 {
                    if len(sub(shoulders[i], [here, there][i])) > 2. {
                        return None;
                    }
                    let ped = [me, partner][i];
                    if w >= 0.99
                        && let Some(wrist) = world_bone(m, ped, arms[i].wrist)
                    {
                        let actual = self.bodies[i].palms
                            [usize::from(if i == 0 { right } else { !right })]
                        .as_ref()
                        .and_then(|p| world_bone(m, ped, p.knuckle))
                        .map(|p| sub(p, wrist))
                        .filter(|v| (0.04..0.15).contains(&len(*v)))
                        .and_then(unit);
                        palms[i] = actual.map(|v| add(wrist, scale(v, PALM)));
                        errors[i] =
                            Some(contact_error(wrist, targets[i], actual, grips[i].fingers));
                    }
                }
                if let [Some(a), Some(b)] = errors {
                    errors = pair_errors([a, b], targets, palms).map(Some);
                }
                for (correction, error) in self.correction.iter_mut().zip(errors) {
                    if let Some(error) = error {
                        *correction = feedback(*correction, error);
                    }
                }
                if !self.grip_logged && w >= 0.99 && t >= 1.2 {
                    let separation = palms[0]
                        .zip(palms[1])
                        .map(|(a, b)| (len(sub(a, b)) * 1000.).round() as i32);
                    m.log(&format!(
                        "gestures: palm separation mm {separation:?}, adjustable wrists {:?}",
                        [right, !right]
                            .into_iter()
                            .enumerate()
                            .map(|(i, r)| self.bodies[i].palms[usize::from(r)]
                                .as_ref()
                                .is_some_and(|p| p.hand.is_some()))
                            .collect::<Vec<_>>()
                    ));
                    self.grip_logged = true;
                }
                [
                    Goal::Hold {
                        right,
                        grip: grips[0],
                    },
                    Goal::Hold {
                        right: !right,
                        grip: grips[1],
                    },
                ]
            } else {
                let toward = unit([d[0], d[1], 0.])?;
                let mut travel = [None; 2];
                let heads = [world_bone(m, me, a.head), world_bone(m, partner, b.head)];
                if let [Some(first), Some(second)] = heads {
                    self.contact.measure([first, second], toward, distance, w);
                }
                let reach = distance + self.contact.offset.unwrap_or_default();
                let goals = std::array::from_fn(|i| {
                    let body = &self.bodies[i];
                    let mut pose = kiss(reach, body.higher, body.length);
                    pose.side = (self.contact.side / body.length).clamp(-0.12, 0.12);
                    if let Some(head) = heads[i] {
                        let forward = dot(sub(head, [here, there][i]), toward) * [1., -1.][i];
                        travel[i] = self.lean[i].adjust(forward, &mut pose, body.length, w);
                    }
                    let facing = scale(toward, [1., -1.][i]);
                    let targets = std::array::from_fn(|side| {
                        let shoulder = |person: usize, arm: usize| {
                            let joint = self.bodies[person].arms[arm].as_ref()?.shoulder;
                            world_bone(m, [me, partner][person], joint.index)
                        };
                        let own = shoulder(i, side)?;
                        // A missing arm track on the partner must not leave
                        // our own arm hanging. Estimate from the two roots.
                        let partner_shoulder = shoulder(1 - i, 1 - side)
                            .unwrap_or_else(|| add(own, scale(d, [1., -1.][i])));
                        kiss_target(own, partner_shoulder, facing, [-1., 1.][side])
                    });
                    Goal::Kiss {
                        targets,
                        toward: facing,
                        pose,
                    }
                });
                if !self.logged && t >= KISS_SECONDS * 0.5 {
                    m.log(&format!(
                        "gestures: kiss head travel cm (actual, goal) local {:?}, partner {:?}",
                        travel[0], travel[1]
                    ));
                    let gap = heads[0]
                        .zip(heads[1])
                        .map(|(x, y)| (len(sub(x, y)) * 100.).round() as i32);
                    m.log(&format!(
                    "gestures: kiss gap cm roots {} heads {gap:?}, face directions {:?}, arms {:?}",
                    (distance * 100.).round() as i32,
                    self.bodies.each_ref().map(|b| b.face.is_some() && b.chin.is_some()),
                    self.bodies.each_ref().map(|b| b.arms.iter().flatten().count())
                ));
                    self.logged = true;
                }
                goals
            };
        let [own, other] = goals;
        let mut pair = [a.pose(m, me, own, w)?, b.pose(m, partner, other, w)?];
        if kind == Gesture::HoldHands {
            let follower = usize::from(right);
            let body = &self.bodies[follower];
            let sample = self.hip_sample.try_lock().ok().and_then(|mut s| s.take());
            self.stride
                .update([here, there][follower], t, native_walk, sample);
            if let Some(legs) = &body.legs {
                pair[follower].hips = Some((
                    legs.each_ref().map(|leg| leg.hip.index),
                    self.hip_sample.clone(),
                ));
            }
            if self.stride.weight > 0.01
                && let Some([left, right]) = &body.legs
            {
                let cycle = 1.52 * (len(left.upper) + len(left.lower));
                let phase = self.stride.distance / cycle;
                if let (Some(a), Some(b)) = (
                    left.step(&body.axes, phase),
                    right.step(&body.axes, phase + 0.5),
                ) {
                    pair[follower].walk = Some(WalkPose {
                        legs: [a, b],
                        weight: self.stride.weight,
                    });
                }
            }
            if !self.logged && self.stride.distance > 0.6 {
                m.log(&format!(
                    "gestures: follow native walk {native_walk}, leg tracks {}, assisted steps {}, hips moving {:?}",
                    body.legs.is_some(),
                    pair[follower].walk.is_some(),
                    self.stride.hips.moved
                ));
                self.logged = true;
            }
        }
        *FRAME.write().ok()? = Some(pair);
        OTHER.store(b.skeleton, Ordering::Release);
        LOCAL.store(a.skeleton, Ordering::Release);
        Some(())
    }
}

fn feedback(previous: V, error: V) -> V {
    if len(error) > 0.32 {
        return scale(previous, 0.8);
    }
    let next = add(scale(previous, 0.92), scale(error, 0.28));
    scale(next, 0.09 / len(next).max(0.09))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn one_free_shoulder_keeps_the_same_left_and_right() {
        let left = Some([-0.19, 0., 0.39]);
        let right = Some([0.19, 0., 0.39]);
        let axes = |arms| Axes::from_shoulders([0., 0., 0.58], [0.; 3], arms);
        for pair in [[left, right], [None, right], [left, None]] {
            let frame = axes(pair).unwrap();
            assert!(len(sub(frame.right, [1., 0., 0.])) < 0.001);
            assert!(len(sub(frame.forward, [0., 1., 0.])) < 0.001);
        }
        assert!(axes([None, None]).is_none());
    }

    #[test]
    fn kiss_can_face_forward_without_an_arm_track() {
        let spine = [0., 0., 0.9];
        let head = [0., 0., 1.5];
        let guide = [0.2, 0.3, 0.8];
        for yaw in [0_f32, 0.4, 1.7, -2.6] {
            let q = axis([0., 0., 1.], yaw);
            let world = |v| add([2., 4., -1.], rotate(q, v));
            let right = rotate(q, [1., 0., 0.]);
            let frame = Axes::from_reference(
                [head, spine, guide],
                [world(head), world(spine), world(guide)],
                right,
            )
            .unwrap();
            assert!(len(sub(frame.right, [1., 0., 0.])) < 0.0001);
            assert!(len(sub(frame.forward, [0., 1., 0.])) < 0.0001);
        }
        let line = [head, spine, [0., 0., 1.2]];
        assert!(Axes::from_reference(line, line, [1., 0., 0.]).is_none());
    }

    #[test]
    fn gesture_finds_a_palm_when_fingers_share_a_metacarpal_parent() {
        let bone = |x, z| Bone {
            q: [0., 0., 0., 1.],
            t: [x, 0., z, 0.],
            s: [1.; 4],
        };
        let bones = [
            bone(0., 0.55),
            bone(0., 0.25),
            bone(0., 0.),
            bone(0., -0.058),
            bone(-0.02, -0.086),
            bone(0., -0.087),
            bone(0.02, -0.086),
            bone(0., -0.116),
            bone(0., -0.141),
        ];
        let parents = [
            None,
            Some(0),
            Some(1),
            Some(2),
            Some(3),
            Some(3),
            Some(3),
            Some(5),
            Some(7),
        ];
        let known = Bones::new(bones.len());
        known.animated[2].store(true, Ordering::Relaxed);
        let elbow = Pivot::new(1, &bones, &parents).unwrap();
        let arm = Arm {
            shoulder: elbow,
            elbow,
            wrist: 2,
            upper: [0., 0., -0.30],
            lower: [0., 0., -0.25],
        };
        let palm = arm
            .palm(&bones, &parents, &known)
            .expect("three finger roots");
        assert_eq!(palm.knuckle, 5);
        assert!(palm.hand.unwrap().direction[2] < -0.99);
        let single = [
            None,
            Some(0),
            Some(1),
            Some(2),
            Some(3),
            Some(4),
            Some(5),
            Some(6),
            Some(7),
        ];
        assert!(arm.palm(&bones, &single, &known).is_none());
    }

    #[test]
    fn a_read_only_wrist_can_end_an_arm_but_cannot_be_turned() {
        let parents = [None, Some(0), Some(1), Some(2), Some(2), Some(2)];
        let known = Bones::new(parents.len());
        known.animated[1].store(true, Ordering::Relaxed);
        known.driven[2].store(true, Ordering::Relaxed);
        let tips = wrist_candidates(&parents, &known);
        assert!(tips[1] && tips[2]);
        assert!(!tips[3]);
        assert!(!known.animated(2));
    }

    #[test]
    fn reach_preserves_both_arm_lengths_and_cannot_stretch() {
        for target in [[0.28, 0.1, -0.42], [2., 0., 0.], [0.01, 0., 0.]] {
            let (elbow, wrist) = solve(0.31, 0.25, target, [0., -1., 0.]).unwrap();
            assert!((len(elbow) - 0.31).abs() < 0.0001);
            assert!((len(sub(wrist, elbow)) - 0.25).abs() < 0.0001);
            if len(target) < 0.54 && len(target) > 0.1 {
                assert!(len(sub(target, wrist)) < 0.0001)
            }
        }
        assert!(solve(0.3, 0.25, [f32::NAN; 3], [0., -1., 0.]).is_none());
        assert!(solve(0.3, 0.25, [0.; 3], [0., -1., 0.]).is_none());
    }
    #[test]
    fn kiss_leans_in_then_returns_to_the_game() {
        assert_eq!(weight(Gesture::Kiss, 0.), 0.);
        assert_eq!(weight(Gesture::Kiss, 1.3), 1.);
        assert_eq!(weight(Gesture::Kiss, KISS_SECONDS), 0.);
        assert_eq!(weight(Gesture::HoldHands, 20.), 1.);
        let q = arc([0., 0., 1.], [0., 0.5, 0.8660254]).unwrap();
        assert!(len(sub(rotate(q, [0., 0., 1.]), [0., 0.5, 0.8660254])) < 0.0001);
    }
    #[test]
    fn gesture_kiss_faces_the_partner_even_after_an_idle_look_to_one_side() {
        let frame = Axes {
            right: [1., 0., 0.],
            forward: [0., 1., 0.],
            up: [0., 0., 1.],
        };
        let side_look = [0.06, 0.08, 0.02];
        let face = frame
            .face_direction(std::iter::repeat_n(side_look, 12))
            .unwrap();
        let aligned = rotate(frame.look_at(face), face);
        assert!(dot(aligned, frame.forward) > 0.999);
        assert!(
            frame
                .face_direction(std::iter::repeat_n(side_look, 2))
                .is_none()
        );
        assert!(
            frame
                .face_direction(std::iter::repeat_n([0., -0.10, 0.], 16))
                .is_none()
        );
        assert!(
            frame
                .face_direction(
                    [[0.10, 0., 0.], [-0.10, 0., 0.]]
                        .into_iter()
                        .cycle()
                        .take(20)
                )
                .is_none()
        );
    }

    #[test]
    fn gesture_kiss_corrects_both_the_initial_head_offset_and_a_sideways_miss() {
        let mut aim = Contact::default();
        let toward = [0., 1., 0.];
        let first = [[0., 0.03, 1.52], [0.06, 0.45, 1.55]];
        aim.measure(first, toward, 0.5, 0.);
        assert!((aim.offset.unwrap() + 0.08).abs() < 0.001);
        assert_eq!(aim.side, 0.);
        for _ in 0..45 {
            aim.measure(
                [[aim.side, 0., 1.52], [0.06 - aim.side, 0.21, 1.55]],
                toward,
                0.5,
                1.,
            );
        }
        assert!((aim.side - 0.03).abs() < 0.005);
        let mut reverse = Contact::default();
        reverse.measure([first[1], first[0]], scale(toward, -1.), 0.5, 0.);
        assert_eq!(reverse.offset, aim.offset);
        for _ in 0..90 {
            reverse.measure([[0., 0., 0.], [0.19, 0.21, 0.]], toward, 0.5, 1.);
        }
        assert!(reverse.side.abs() <= 0.05);
    }

    #[test]
    fn gesture_kiss_arms_clear_the_partners_shoulders_even_at_unequal_widths() {
        for toward in [[0., 1., 0.], [1., 0., 0.], [-0.6, 0.8, 0.]] {
            for side in [-1., 1.] {
                let right = [toward[1], -toward[0], 0.];
                let shoulder = add(scale(right, side * 0.15), [0., 0., 1.4]);
                let partner = add(
                    add(scale(right, side * 0.23), scale(toward, 0.31)),
                    [0., 0., 1.5],
                );
                let wrist = kiss_target(shoulder, partner, toward, side).unwrap();
                let outside = side * wrist[0] + 0.15 - 0.23;
                assert!(outside >= 0.08 && outside < 0.16);
                assert!(wrist[1] < 0.31 && wrist[1] > 0.15);
                assert!(len(wrist) < 0.55);
            }
        }
    }

    #[test]
    fn kiss_opens_a_folded_arm_and_compensates_for_lean() {
        let q = [0., 0., 0., 1.];
        let pivot = |index| Pivot {
            index,
            rotation: q,
            parent: q,
        };
        let axes = Axes {
            right: [1., 0., 0.],
            forward: [0., 1., 0.],
            up: [0., 0., 1.],
        };
        let lean = axis(axes.right, -0.44);
        for side in [-1., 1.] {
            let arm = Arm {
                shoulder: pivot(1),
                elbow: pivot(2),
                wrist: 3,
                upper: [-side * 0.05, 0.15, -0.25],
                lower: [-side * 0.24, 0.01, 0.12],
            };
            let target = [side * 0.055, 0.33, -0.20];
            let ([shoulder, elbow], _) = arm
                .aim(&axes, target, [side * 0.75, -0.45, -1.], lean)
                .unwrap();
            let joint = rotate(mul(lean, shoulder.target), arm.upper);
            let wrist = add(
                joint,
                rotate(mul(lean, mul(shoulder.target, elbow.target)), arm.lower),
            );
            assert!(joint[0] * side > 0.);
            assert!(len(sub(wrist, target)) < 0.0001);
        }
    }

    #[test]
    fn both_players_lean_even_when_one_is_much_taller() {
        for gap in [0.4, 0.48, 0.54] {
            let tall = kiss(gap, 0.27, 0.61);
            let short = kiss(gap, -0.27, 0.53);
            assert!(short.lean > 0.06 && tall.lean > short.lean);
            let reach = tall.lean.sin() * 0.61 + short.lean.sin() * 0.53;
            assert!((gap - reach - 0.21).abs() < 0.01);
        }
    }

    #[test]
    fn kiss_shares_the_reach_by_height_and_limits_the_waist_bend() {
        let tall = kiss(0.61, 0.18, 0.58);
        let short = kiss(0.61, -0.18, 0.58);
        assert!(tall.lean > short.lean && tall.pitch < 0. && short.pitch > 0.);
        assert!(tall.lean <= 0.53 && short.lean <= 0.23);
        assert!(((tall.lean.sin() + short.lean.sin()) * 0.58 - 0.40).abs() < 0.02);
        let same = kiss(0.61, 0., 0.58);
        assert_eq!(same.pitch, 0.);
        assert!(same.lean > short.lean && same.lean < tall.lean);
    }

    #[test]
    fn hands_leave_space_at_the_fingertips_and_limit_wrist_bend() {
        let a = [0., 0., 1.5];
        let b = [0.3, 0., 1.4];
        let targets = wrists(a, b, true, [0.55, 0.52]).unwrap();
        let [left, right] = grips([a, b], targets, true, [[0.30, 0.262], [0.28, 0.252]]).unwrap();
        let tip = |g: Grip| add(g.wrist, scale(g.fingers, 0.18));
        assert!(len(sub(add(a, tip(left)), add(b, tip(right)))) > 0.025);
        let identity = [0., 0., 0., 1.];
        let hand = Hand {
            pivot: Pivot {
                index: 1,
                parent: identity,
                rotation: identity,
            },
            direction: [0., 0., -1.],
            lower: [0., 0., -0.26],
        };
        let turn = hand.aim(identity, [1., 0., 0.]).unwrap();
        assert!(2. * turn.target[3].acos() < 0.70);
    }

    #[test]
    fn a_bent_idle_wrist_does_not_change_the_grip() {
        let down = [0., 0., -1.];
        let forearm = axis([1., 0., 0.], 0.45);
        for bend in [-0.9, 0., 0.9] {
            let idle = axis([0., 1., 0.], bend);
            let hand = Hand {
                pivot: Pivot {
                    index: 1,
                    parent: [0., 0., 0., 1.],
                    rotation: idle,
                },
                direction: rotate(idle, down),
                lower: scale(down, 0.26),
            };
            for angle in [-1.1_f32, -0.3, 0., 0.3, 1.1] {
                let target = |a| rotate(forearm, rotate(axis([0., 1., 0.], a), down));
                let joint = hand.aim(forearm, target(angle)).unwrap();
                let actual = rotate(mul(forearm, joint.target), down);
                assert!(len(sub(actual, target(angle.clamp(-0.69, 0.69)))) < 0.001);
            }
        }
    }

    #[test]
    fn assisted_steps_alternate_and_require_two_free_knees() {
        let axes = Axes {
            right: [1., 0., 0.],
            forward: [0., 1., 0.],
            up: [0., 0., 1.],
        };
        let bone = |x, z| Bone {
            q: [0., 0., 0., 1.],
            t: [x, 0., z, 0.],
            s: [1.; 4],
        };
        let bones = [
            bone(0., 0.92),
            bone(0., 1.08),
            bone(0., 1.65),
            bone(-0.12, 0.92),
            bone(-0.12, 0.49),
            bone(-0.12, 0.06),
            bone(0.12, 0.92),
            bone(0.12, 0.49),
            bone(0.12, 0.06),
        ];
        let parents = [
            None,
            Some(0),
            Some(1),
            Some(0),
            Some(3),
            Some(4),
            Some(0),
            Some(6),
            Some(7),
        ];
        let known = Bones::new(bones.len());
        for track in &known.animated {
            track.store(true, Ordering::Relaxed);
        }
        let legs = find_legs(&bones, &parents, &known, &axes, 2, 1).unwrap();
        let stride = |leg: &Leg, phase| {
            let pose = leg.step(&axes, phase).unwrap();
            let thigh = rotate(pose.hip.target, leg.upper);
            let shin = rotate(mul(pose.hip.target, pose.knee.target), leg.lower);
            add(thigh, shin)
        };
        let left = stride(&legs[0], 0.);
        let right = stride(&legs[1], 0.5);
        assert!(left[1] > 0.3 && right[1] < -0.3);
        assert!(stride(&legs[0], 0.75)[2] > stride(&legs[1], 0.25)[2] + 0.05);
        known.driven[4].store(true, Ordering::Relaxed);
        assert!(find_legs(&bones, &parents, &known, &axes, 2, 1).is_none());
    }

    #[test]
    fn gesture_walk_checks_visible_leg_motion_when_a_walking_flag_sticks() {
        let still = [[0., 0., 0., 1.]; 2];
        for fps in [20, 30, 60, 120] {
            let mut stride = Stride::default();
            for frame in 0..=fps {
                let t = frame as f32 / fps as f32;
                let mut hips = still;
                // A change of quaternion sign isn't a step.
                if frame % 2 == 0 {
                    hips[0][3] = -1.;
                }
                stride.update([0., t * 1.5, 0.], t, true, Some(hips));
            }
            assert!(stride.weight > 0.95);
            for frame in fps + 1..=fps * 2 {
                let t = frame as f32 / fps as f32;
                let swing = 0.35 * (t * 7.).sin();
                let hips = [swing, -swing].map(|a| [(a * 0.5).sin(), 0., 0., (a * 0.5).cos()]);
                stride.update([0., t * 1.5, 0.], t, true, Some(hips));
            }
            assert!(stride.weight < 0.01);
        }
    }

    #[test]
    fn gesture_walk_leaves_moving_legs_alone_even_if_the_network_flag_is_late() {
        let mut stride = Stride::default();
        for frame in 0..=120 {
            let t = frame as f32 / 60.;
            let swing = 0.35 * (t * 7.).sin();
            let hips = [swing, -swing].map(|a| [(a * 0.5).sin(), 0., 0., (a * 0.5).cos()]);
            stride.update([0., t * 1.5, 0.], t, false, Some(hips));
            if t > 0.4 {
                assert!(stride.weight < 0.01);
            }
        }
    }

    #[test]
    fn steps_track_distance_when_an_idle_follower_is_carried() {
        for fps in [20, 30, 60, 120] {
            let mut stride = Stride::default();
            let mut peak = 0f32;
            for k in 0..=fps * 2 {
                let t = k as f32 / fps as f32;
                stride.update([0., t * 1.35, 0.], t, false, None);
                peak = peak.max(stride.weight);
            }
            assert!(peak > 0.95);
            assert!((stride.distance - 2.7).abs() < 0.01);
            for k in 1..=fps {
                stride.update([0., 2.7, 0.], 2. + k as f32 / fps as f32, false, None);
            }
            assert!(stride.weight < 0.01);
            for k in 1..=fps {
                let t = k as f32 / fps as f32;
                stride.update([0., 2.7 + t, 0.], 3. + t, true, None);
            }
            assert!(stride.weight < 0.01);
        }
    }

    #[test]
    fn shorter_arm_bends_forward_and_keeps_its_elbow_clear() {
        let a = [0., 0., 1.5];
        let b = [0.30, 0., 1.33];
        let targets = wrists(a, b, true, [0.558, 0.508]).unwrap();
        let [left, right] = grips([a, b], targets, true, [[0.31, 0.26], [0.28, 0.24]]).unwrap();
        let separation = |point: fn(Grip) -> V| sub(add(b, point(right)), add(a, point(left)))[0];
        assert!(separation(|g| g.elbow) > 0.16);
        assert!(right.wrist[1] > 0.09 && right.wrist[0] < right.elbow[0]);
        assert!((0.025..0.045).contains(&separation(|g| add(g.wrist, scale(g.fingers, PALM)))));
        assert!(separation(|g| add(g.wrist, scale(g.fingers, 0.18))) > 0.018);
        for grip in [left, right] {
            let forearm = unit(sub(grip.wrist, grip.elbow)).unwrap();
            assert!(dot(forearm, grip.fingers) > 0.69_f32.cos());
        }
    }

    #[test]
    fn gesture_both_palms_correct_a_visible_gap_without_crossing_or_moving_the_midpoint() {
        let wrist = [[-0.024, 0., 0.], [0.024, 0., 0.]];
        let mut correction = [[0.; 3]; 2];
        let initial = [[-0.0285, 0., 0.], [0.0285, 0., 0.]];
        for _ in 0..20 {
            let palms = std::array::from_fn(|i| Some(add(initial[i], correction[i])));
            let [a, b] = pair_errors([[0.; 3]; 2], wrist, palms);
            assert_eq!(add(a, b), [0.; 3]);
            assert_eq!(
                pair_errors([[0.; 3]; 2], [wrist[1], wrist[0]], [palms[1], palms[0]]),
                [b, a]
            );
            correction = [feedback(correction[0], a), feedback(correction[1], b)];
            assert!(0.057 + correction[1][0] - correction[0][0] > 0.025);
        }
        assert!(0.057 + correction[1][0] - correction[0][0] < 0.035);
        assert_eq!(
            pair_errors(initial, wrist, [None, Some(initial[1])]),
            initial
        );
        assert_eq!(
            pair_errors(initial, wrist, [Some(initial[0]), Some([1., 0., 0.])]),
            initial
        );
    }

    #[test]
    fn palm_feedback_corrects_a_miss_even_when_the_wrist_is_in_place() {
        let wrist = [0., 0., 1.];
        let down = [0., 0., -1.];
        assert_eq!(contact_error(wrist, wrist, None, down), [0.; 3]);
        assert_eq!(contact_error(wrist, wrist, Some(down), down), [0.; 3]);
        let error = contact_error(wrist, wrist, Some([-0.6, 0., -0.8]), down);
        assert!(error[0] > 0.01 && len(error) <= 0.0181);
    }

    #[test]
    fn holding_hands_leaves_room_for_both_wrists() {
        let a = [0., 0., 1.5];
        let b = [0.34, 0., 1.4];
        let [x, y] = wrists(a, b, true, [0.57, 0.50]).unwrap();
        let [other_y, other_x] = wrists(b, a, false, [0.50, 0.57]).unwrap();
        assert!(len(sub(x, other_x)) < 0.0001);
        assert!(len(sub(y, other_y)) < 0.0001);
        assert!((0.045..0.055).contains(&len(sub(y, x))));
        assert!(x[0] < y[0]);
        let lengths = [[0.31, 0.272], [0.28, 0.232]];
        let [left, right] = grips([a, b], [x, y], true, lengths).unwrap();
        let [other_right, other_left] =
            grips([b, a], [y, x], false, [lengths[1], lengths[0]]).unwrap();
        for (one, other) in [(left, other_left), (right, other_right)] {
            assert!(len(sub(one.elbow, other.elbow)) < 0.0001);
            assert!(len(sub(one.wrist, other.wrist)) < 0.0001);
            assert!(len(sub(one.fingers, other.fingers)) < 0.0001);
        }
        let palm = |g: Grip| add(g.wrist, scale(g.fingers, PALM));
        assert!((0.032..0.044).contains(&len(sub(add(a, palm(left)), add(b, palm(right))))));
        assert!(len(left.wrist) <= 0.5701);
        assert!(len(right.wrist) <= 0.5001);
    }

    #[test]
    fn missing_head_does_not_block_the_spine_or_arms() {
        let joint = |index| Joint {
            index,
            base: [0., 0., 0., 1.],
            target: axis([1., 0., 0.], 0.3),
        };
        let pose = Pose::Kiss {
            spine: joint(1),
            head: Some(joint(2)),
            arms: [Some([joint(3), joint(4)]), None],
            wrists: [None, None],
        };
        let mut writes = Vec::new();
        assert!(pose.apply(|a, b| {
            if a.index == 2 {
                return false;
            }
            writes.push((a.index, b.map(|joint| joint.index)));
            true
        }));
        assert_eq!(writes, vec![(1, None), (3, Some(4))]);
        let unset = [f32::from_bits(u32::MAX); 4];
        let spine = joint(1);
        assert!(spine.blend(unset, 0.5, false).is_none());
        assert_eq!(
            spine.blend(unset, 0.5, true),
            Some(blend_rotation(spine.base, spine.target, 0.5))
        );
        assert!(spine.blend([f32::NAN; 4], 1., true).is_none());
        assert!(spine.blend([0.; 4], 1., true).is_none());
    }

    #[test]
    fn kiss_tracks_the_partner_during_a_turn() {
        let v = Axes {
            right: [1., 0., 0.],
            forward: [0., 1., 0.],
            up: [0., 0., 1.],
        };
        for yaw in [0_f32, 0.4, 1.75, -2.9] {
            let q = axis([0., 0., 1.], yaw);
            for target in [[0., 1., 0.], [1., 0., 0.], [-0.8, 0.6, 0.], [0., -1., 0.]] {
                let frame = v.facing(yaw, target);
                let lean = axis(frame.right, -0.4);
                let head = rotate(q, rotate(lean, v.up));
                assert!(dot(head, target) > 0.38);
                assert!(len(sub(rotate(q, frame.forward), target)) < 0.0001);
            }
        }
    }

    #[test]
    fn kiss_eases_back_after_overshoot_and_never_reverses() {
        let mut lean = Lean::default();
        let mut plan = kiss(0.55, -0.17, 0.55);
        let start = plan.lean;
        lean.adjust(0., &mut plan, 0.55, 0.);
        for _ in 0..60 {
            plan = kiss(0.55, -0.17, 0.55);
            lean.adjust(0.20, &mut plan, 0.55, 1.);
        }
        assert!(plan.lean < start && plan.lean >= start * 0.4);
        let mut tall = kiss(0.57, 0.17, 0.60);
        let before = tall.lean;
        let mut lean = Lean::default();
        lean.adjust(0., &mut tall, 0.6, 0.);
        lean.adjust(-0.08, &mut tall, 0.6, 1.);
        assert!(tall.lean > before && tall.lean <= 0.60);
    }

    #[test]
    fn kiss_corrects_missing_travel_within_limits() {
        let mut lean = Lean::default();
        let mut plan = kiss(0.51, 0., 0.55);
        let start = plan.lean;
        lean.adjust(0.03, &mut plan, 0.55, 0.);
        lean.adjust(0.18, &mut plan, 0.55, 1.);
        assert!((plan.lean - start).abs() < 0.0001);
        for _ in 0..60 {
            plan = kiss(0.51, 0., 0.55);
            lean.adjust(0.03, &mut plan, 0.55, 1.);
        }
        assert!(plan.lean > start && plan.lean <= start + 0.14);
    }

    #[test]
    fn both_hands_can_reach_one_point_even_on_uneven_shoulders() {
        let a = [0., 0., 1.56];
        let b = [0.46, 0.13, 1.28];
        let first = meeting(a, b, true, [0.57, 0.50]).unwrap();
        let other = meeting(b, a, false, [0.50, 0.57]).unwrap();
        assert!(len(sub(first, other)) < 0.0001);
        assert!(len(sub(first, a)) <= 0.5701);
        assert!(len(sub(first, b)) <= 0.5001);
        assert!(first[2] < b[2]);
        let step = [0., 1., 0.];
        let next = meeting(add(a, step), add(b, step), true, [0.57, 0.50]).unwrap();
        assert!(len(sub(next, add(first, step))) < 0.0001);
        assert!(meeting(a, a, true, [0.5, 0.5]).is_none());
    }

    #[test]
    fn wrist_correction_closes_a_gap_and_cannot_accumulate_without_limit() {
        let miss = [0., 0.07, 0.];
        let mut correction = [0.; 3];
        for _ in 0..15 {
            correction = feedback(correction, sub(miss, correction));
        }
        assert!(len(sub(correction, miss)) < 0.02);
        for _ in 0..100 {
            correction = feedback(correction, [0., 0.2, 0.]);
        }
        assert!(len(correction) <= 0.091);
        assert!(len(feedback(correction, [0.; 3])) < len(correction));
    }
}
