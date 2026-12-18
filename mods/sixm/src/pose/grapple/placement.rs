//! Receiver-side placement. The local player always owns their own movement.
use super::{Frame, Guid, Instant, Mod, PlayerState, align, game, world};
use larp_mod_api::Vector3;
use std::time::Duration;

pub(crate) struct Contact<'a> {
    pub(super) me: Guid,
    pub(super) actor: Guid,
    // The push no longer has a grip offset.
    pub(super) grip: Option<&'a Frame>,
}

#[derive(Clone, Copy, Debug)]
enum Stage {
    Held {
        origin: [f32; 3],
        heading: f32,
        grip: Grip,
    },
    Returning {
        start: Instant,
        offset: [f32; 2],
        heading: f32,
    },
}

// Only the relative transform changes during the hold. Interpolate from
// the last displayed position even when the next sample arrives early.
#[derive(Clone, Copy, Debug)]
struct Grip {
    seq: u32,
    at: Instant,
    left: Duration,
    offset: [f32; 2],
    turn: f32,
}

impl Grip {
    fn new(frame: &Frame, now: Instant) -> Self {
        Self {
            seq: frame.seq,
            at: now,
            left: Duration::ZERO,
            offset: frame.offset,
            turn: frame.turn,
        }
    }

    fn advance(&mut self, frame: &Frame, now: Instant, dt: Duration) {
        let delta = frame.seq.wrapping_sub(self.seq) as i32;
        if delta < 0 {
            return;
        }
        if delta > 0 {
            // Count this tick toward the blend. A missing packet must not
            // delay the next step by more than one normal pose interval.
            self.left = self.left.max(
                now.saturating_duration_since(self.at)
                    .min(Duration::from_millis(super::super::EVERY_MS as u64)),
            );
            self.at = now;
            self.seq = frame.seq;
        }
        if dt >= self.left {
            self.offset = frame.offset;
            self.turn = frame.turn;
            self.left = Duration::ZERO;
            return;
        }
        let t = dt.as_secs_f32() / self.left.as_secs_f32();
        for (x, goal) in self.offset.iter_mut().zip(frame.offset) {
            *x += (goal - *x) * t;
        }
        self.turn += angle(frame.turn, self.turn) * t;
        self.left -= dt;
    }
}

#[derive(Default, Debug)]
pub(crate) struct Placement {
    last: Option<(Guid, Guid, Instant, Stage)>,
}

fn angle(a: f32, b: f32) -> f32 {
    (a - b + 180.).rem_euclid(360.) - 180.
}

fn approach(yaw: f32, target: f32, limit: f32) -> f32 {
    (yaw + angle(target, yaw).clamp(-limit, limit)).rem_euclid(360.)
}

// Keep the end of a real hold separate from isolated exit samples.
#[derive(Default, Debug)]
pub(crate) struct Facing {
    last: Option<(Guid, Guid, Instant, Instant)>,
}

impl Facing {
    fn step(&mut self, me: Guid, ped: Guid, held: Option<bool>, now: Instant) -> Option<f32> {
        let last = self.last.take();
        if held? {
            self.last = Some((me, ped, now, now));
            return None;
        }
        let (a, b, grip, at) = last?;
        let dt = now.saturating_duration_since(at);
        let age = now.saturating_duration_since(grip);
        if (me, ped) != (a, b)
            || dt >= larp_net::grapple::FRESH
            || age >= Duration::from_millis(1250)
        {
            return None;
        }
        self.last = Some((me, ped, grip, now));
        (age >= Duration::from_millis(800)).then_some(360. * dt.as_secs_f32().min(0.05))
    }

    // Both clients turn their own idle character towards the other player.
    // The owner's ordinary movement stream carries the result. Never steer
    // during the grip, the initial push, or through player input.
    pub(crate) fn finish(
        &mut self,
        m: &Mod,
        me: Guid,
        ped: Guid,
        owner: &PlayerState,
        local_hold: Option<bool>,
        incoming: Option<&Contact<'_>>,
    ) -> Option<()> {
        let held = local_hold.or_else(|| {
            incoming
                .filter(|p| (p.me, p.actor) == (me, ped))
                .map(|p| p.grip.is_some())
        });
        let limit = self.step(me, ped, held, Instant::now())?;
        if crate::anim::moving_input(m) {
            self.last = None;
            return None;
        }
        if owner.speed > 0.4
            || owner.velocity[0].hypot(owner.velocity[1]) > 0.5
            || !crate::story::free(m)
            || crate::scene::alone()
            || crate::tp::busy()
            || crate::resources::race_grid_busy()
            || game::player_ped(m) != Some(me)
            || game::in_any_vehicle(m, me) != Some(false)
            || !world::can_take_task(m, me)
            || world::is_in_air(m, me)
            || world::speed(m, me) > 0.35
            || world::in_melee_action(m, me)
            || world::aim_state(m, me, false).0 != 0
        {
            return None;
        }
        let a = game::coords(m, me)?;
        let b = game::coords(m, ped)?;
        let dir = [b.x - a.x, b.y - a.y];
        if !(0.4..=3.).contains(&dir[0].hypot(dir[1])) || a.distance(b) > 3. {
            return None;
        }
        let yaw = world::heading(m, me)?;
        let target = crate::walk::heading_of(dir);
        if angle(target, yaw).abs() > 1.5 {
            world::set_heading(m, me, approach(yaw, target, limit))?;
        }
        Some(())
    }
}

impl Placement {
    // On a re-grab the copy is already under our control. Re-express
    // its actual placement in the new grip's frame so the hands close
    // from where the push left them, without another task clear.
    fn resume(
        &mut self,
        pair: &Contact<'_>,
        now: Instant,
        origin: [f32; 3],
        heading: f32,
        current: [f32; 2],
        yaw: f32,
    ) {
        let Some(frame) = pair.grip else { return };
        if !matches!(self.stage(pair, now), Some(Stage::Returning { .. })) {
            return;
        }
        let grip = Grip {
            seq: frame.seq,
            at: now,
            left: Duration::from_millis(2 * super::super::EVERY_MS as u64),
            offset: super::rotate([current[0] - origin[0], current[1] - origin[1]], -heading),
            turn: angle(yaw, heading),
        };
        self.last = Some((
            pair.me,
            pair.actor,
            now,
            Stage::Held {
                origin,
                heading,
                grip,
            },
        ));
    }

    fn stage(&self, pair: &Contact<'_>, now: Instant) -> Option<Stage> {
        let (me, actor, at, stage) = self.last?;
        (me == pair.me
            && actor == pair.actor
            && now.saturating_duration_since(at) < larp_net::grapple::FRESH)
            .then_some(stage)
    }

    fn hold(
        &mut self,
        pair: &Contact<'_>,
        now: Instant,
        here: [f32; 3],
        facing: f32,
    ) -> Option<(PlayerState, bool)> {
        let frame = pair.grip?;
        // Re-anchoring to the body we touch each tick feeds a contact nudge
        // right back into the next placement. Keep the start of this grip.
        let (origin, heading, grip, first) = match self.stage(pair, now) {
            Some(Stage::Held {
                origin,
                heading,
                mut grip,
            }) => {
                grip.advance(frame, now, now.saturating_duration_since(self.last?.2));
                (origin, heading, grip, false)
            }
            _ => (here, facing, Grip::new(frame, now), true),
        };
        let mut target = PlayerState::default();
        let sample = Frame {
            offset: grip.offset,
            turn: grip.turn,
            ..frame.clone()
        };
        align(&sample, origin, heading, &mut target);
        self.last = Some((
            pair.me,
            pair.actor,
            now,
            Stage::Held {
                origin,
                heading,
                grip,
            },
        ));
        Some((target, first))
    }

    fn release(
        &mut self,
        pair: &Contact<'_>,
        now: Instant,
        current: [f32; 2],
        yaw: f32,
        owner: &PlayerState,
    ) -> Option<([f32; 2], f32)> {
        use larp_net::flags;
        // A step backwards during the push can carry the walking flag.
        // Let deliberate locomotion reclaim the copy, but keep the owner's
        // facing through the backstep even after the placement error fades.
        let [fx, fy, _] = world::forward(0., owner.heading.to_radians());
        let forward = fx * owner.velocity[0] + fy * owner.velocity[1];
        if owner.flags & (flags::RUNNING | flags::SPRINTING) != 0
            || (owner.flags & flags::WALKING != 0 && owner.speed > 0.35 && forward >= 0.)
        {
            self.last = None;
            return None;
        }
        let (start, offset, heading) = match self.stage(pair, now)? {
            Stage::Held { .. } => (
                now,
                [current[0] - owner.pos[0], current[1] - owner.pos[1]],
                yaw,
            ),
            Stage::Returning {
                start,
                offset,
                heading,
            } => (start, offset, heading),
        };
        // Keep the owner's live step back, but fade *towards* the current
        // heading so an intermediate turn cannot instantly flip the body.
        let t = (now.saturating_duration_since(start).as_secs_f32() / 0.32).min(1.);
        let residual = 1. - t * t * (3. - 2. * t);
        let dt = now.saturating_duration_since(self.last?.2).as_secs_f32();
        let goal = heading + angle(owner.heading, heading) * (1. - residual);
        self.last = Some((
            pair.me,
            pair.actor,
            now,
            Stage::Returning {
                start,
                offset,
                heading,
            },
        ));
        let xy = std::array::from_fn(|i| owner.pos[i] + offset[i] * residual);
        Some((xy, approach(yaw, goal, 720. * dt)))
    }

    pub(crate) fn drive(
        &mut self,
        m: &Mod,
        ped: Guid,
        owner: &PlayerState,
        pair: Contact<'_>,
    ) -> Option<()> {
        if ped != pair.actor
            || ped == pair.me
            || game::in_any_vehicle(m, ped) != Some(false)
            || !world::can_take_task(m, ped)
        {
            return None;
        }
        let now = Instant::now();
        let current = game::coords(m, ped)?;
        let yaw = world::heading(m, ped)?;
        let ([x, y], heading, first) = if pair.grip.is_some() {
            let here = game::coords(m, pair.me)?;
            let facing = world::heading(m, pair.me)?;
            self.resume(
                &pair,
                now,
                [here.x, here.y, here.z],
                facing,
                [current.x, current.y],
                yaw,
            );
            let (goal, first) = self.hold(&pair, now, [here.x, here.y, here.z], facing)?;
            ([goal.pos[0], goal.pos[1]], goal.heading, first)
        } else {
            let (xy, heading) = self.release(&pair, now, [current.x, current.y], yaw, owner)?;
            (xy, heading, false)
        };
        let d = (x - current.x).hypot(y - current.y);
        let turn = angle(heading, yaw);
        if !(d <= 2.5 && turn.is_finite()) {
            return None;
        }
        if first {
            // End an outstanding walk order once. Never clear the local
            // player's tasks or the native pair on the initiating machine.
            world::end_tasks(m, ped);
        }
        if d > 0.015 || turn.abs() > 1.5 {
            world::set_coords_heading_no_offset(m, ped, Vector3::new(x, y, current.z), heading)?;
        }
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair(grip: Option<&Frame>) -> Contact<'_> {
        Contact {
            me: Guid { low: 1, high: 1 },
            actor: Guid { low: 2, high: 1 },
            grip,
        }
    }

    fn frame() -> Frame {
        Frame {
            actor: 2,
            target: 1,
            seq: 4,
            offset: [0., 0.45],
            turn: 180.,
            pose: b"SXR2".as_slice().into(),
        }
    }

    #[test]
    fn a_long_hold_does_not_follow_the_drift_of_the_body_it_is_touching() {
        let frame = frame();
        let pair = pair(Some(&frame));
        let mut track = Placement::default();
        let start = Instant::now();
        for i in 0..360 {
            let here = [0., i as f32 * 0.001, 2.];
            let now = start + Duration::from_secs_f64(i as f64 / 60.);
            let (goal, first) = track.hold(&pair, now, here, i as f32 * 0.1).unwrap();
            assert_eq!(first, i == 0);
            assert_eq!(
                goal.pos,
                [0., 0.45, 0.],
                "chased the held player at tick {i}"
            );
            assert_eq!(goal.heading, 180.);
        }
    }

    #[test]
    fn regrabbing_during_the_push_starts_at_the_visible_position() {
        let mut track = Placement::default();
        let f = frame();
        let p = pair(Some(&f));
        let t = Instant::now();
        let at = |ms| t + Duration::from_millis(ms);
        track.hold(&p, t, [0.; 3], 90.).unwrap();
        track
            .release(
                &pair(None),
                at(20),
                [-0.45, 0.],
                270.,
                &PlayerState::default(),
            )
            .unwrap();
        track.resume(&p, at(120), [0.; 3], 90., [-1., 0.], 250.);
        let (start, first) = track.hold(&p, at(120), [0.; 3], 90.).unwrap();
        assert!(!first);
        assert!((start.pos[0] + 1.).abs() < 0.001);
        assert_eq!(start.heading, 250.);
        let (mid, _) = track.hold(&p, at(165), [0.; 3], 90.).unwrap();
        assert!((-1.0..-0.45).contains(&mid.pos[0]));
        assert_eq!(mid.heading, 260.);
        let (end, _) = track.hold(&p, at(210), [0.; 3], 90.).unwrap();
        assert_eq!(end.heading, 270.);
    }

    #[test]
    fn a_rising_grip_moves_between_samples_without_chasing_the_player() {
        let mut track = Placement::default();
        let start = Instant::now();
        let mut kneeling = frame();
        kneeling.turn = 175.;
        let standing = Frame {
            seq: kneeling.seq + 1,
            offset: [0.18, 0.63],
            turn: -175.,
            ..kneeling.clone()
        };
        let mut step = |ms, sample: &Frame| {
            let now = start + Duration::from_millis(ms);
            let here = if ms == 0 { [0.; 3] } else { [0.25, 0.3, 0.] };
            let (goal, first) = track
                .hold(&pair(Some(sample)), now, here, ms as f32)
                .unwrap();
            assert_eq!(first, ms == 0);
            [goal.pos[0], goal.pos[1], goal.heading]
        };
        assert_eq!(step(0, &kneeling), [0., 0.45, 175.]);
        step(30, &kneeling);
        let a = step(45, &standing);
        let b = step(60, &standing);
        let c = step(75, &standing);
        assert!(0. < a[0] && a[0] < b[0] && b[0] < c[0]);
        assert!(0.45 < a[1] && a[1] < b[1] && b[1] < c[1]);
        assert!(175. < a[2] && a[2] < b[2] && b[2] < c[2]);
        assert_eq!(c, [0.18, 0.63, 185.]);
        assert_eq!(step(120, &standing), c);
    }

    #[test]
    fn late_or_early_offsets_do_not_restart_the_blend_or_rewind_it() {
        let start = Instant::now();
        let ms = Duration::from_millis;
        let first = Frame {
            seq: u32::MAX,
            ..frame()
        };
        let next = Frame {
            seq: 1,
            offset: [0.45, 0.45],
            ..frame()
        };
        let last = Frame {
            seq: 2,
            offset: [0.60, 0.45],
            ..frame()
        };
        let mut grip = Grip::new(&first, start);
        grip.advance(&next, start + ms(150), ms(15));
        assert!((grip.offset[0] - 0.15).abs() < 0.001);
        grip.advance(&last, start + ms(180), ms(10));
        assert!((grip.offset[0] - 0.30).abs() < 0.001);
        grip.advance(&last, start + ms(200), ms(20));
        assert_eq!(grip.offset, last.offset);
        grip.advance(&next, start + ms(210), ms(10));
        assert_eq!(grip.offset, last.offset);
    }

    #[test]
    fn the_landing_follows_the_real_step_back_and_takes_the_short_turn() {
        let frame = frame();
        let mut track = Placement::default();
        let start = Instant::now();
        track.hold(&pair(Some(&frame)), start, [0.; 3], 0.).unwrap();
        let mut owner = PlayerState {
            pos: [1., 2., 3.],
            heading: 10.,
            ..Default::default()
        };
        let out = pair(None);
        let mut step = |ms, owner: &PlayerState| {
            track.release(
                &out,
                start + Duration::from_millis(ms),
                [0., 2.],
                350.,
                owner,
            )
        };
        assert_eq!(step(0, &owner), Some(([0., 2.], 350.)));
        owner.pos[1] += 0.5;
        assert_eq!(step(160, &owner), Some(([0.5, 2.5], 0.)));
        owner.pos[1] += 0.5;
        assert_eq!(step(320, &owner), Some(([1., 3.], 10.)));
        // The push is still playing. Travel is backwards, facing stays forward.
        owner.flags = larp_net::flags::WALKING;
        owner.velocity = [0., -1., 0.];
        owner.speed = 1.;
        for ms in [360, 400, 440, 480, 520, 560] {
            owner.pos[1] -= 0.04;
            assert_eq!(step(ms, &owner), Some(([1., owner.pos[1]], 10.)));
        }
        owner.velocity[1] = 1.;
        assert!(step(600, &owner).is_none());
        owner.flags = 0;
        assert!(step(620, &owner).is_none());
    }

    #[test]
    fn a_run_or_a_missing_exit_gives_steering_back() {
        let frame = frame();
        let start = Instant::now();
        for flags in [larp_net::flags::RUNNING, larp_net::flags::SPRINTING, 0] {
            let mut track = Placement::default();
            track.hold(&pair(Some(&frame)), start, [0.; 3], 0.).unwrap();
            let owner = PlayerState {
                flags,
                velocity: [0., -2., 0.],
                speed: 2.,
                ..Default::default()
            };
            let at = if flags == 0 {
                start + larp_net::grapple::FRESH
            } else {
                start
            };
            assert!(
                track
                    .release(&pair(None), at, [0.; 2], 0., &owner)
                    .is_none()
            );
        }
    }

    #[test]
    fn a_single_reversed_heading_does_not_flip_the_pair_on_release() {
        let frame = frame();
        let mut track = Placement::default();
        let t = Instant::now();
        track.hold(&pair(Some(&frame)), t, [0.; 3], 0.).unwrap();
        let out = pair(None);
        let mut owner = PlayerState {
            heading: 180.,
            ..Default::default()
        };
        track.release(&out, t, [0.; 2], 180., &owner).unwrap();
        owner.heading = 0.;
        let (_, yaw) = track
            .release(&out, t + Duration::from_millis(16), [0.; 2], 180., &owner)
            .unwrap();
        assert!(angle(yaw, 180.).abs() < 5.);
    }

    #[test]
    fn turn_only_at_the_end_of_a_continuous_pair() {
        let t = Instant::now();
        let mut face = Facing::default();
        let Contact { me, actor, .. } = pair(None);
        assert_eq!(face.step(me, actor, Some(false), t), None);
        assert_eq!(face.step(me, actor, Some(true), t), None);
        let at = |ms| t + Duration::from_millis(ms);
        for i in 1..8 {
            assert_eq!(face.step(me, actor, Some(false), at(i * 100)), None);
        }
        let limit = face.step(me, actor, Some(false), at(800)).unwrap();
        assert_eq!(limit, 18.);
        assert_eq!(approach(350., 30., limit), 8.);
        assert_eq!(approach(10., 350., limit), 352.);
        assert_eq!(face.step(me, actor, None, at(801)), None);
        assert_eq!(face.step(me, actor, Some(false), at(810)), None);
        assert_eq!(face.step(me, actor, Some(true), at(820)), None);
        assert_eq!(face.step(actor, me, Some(false), at(840)), None);
        assert!(face.last.is_none());
    }

    #[test]
    fn changing_body_or_losing_the_pair_forgets_the_anchor() {
        let frame = frame();
        let mut pair = pair(Some(&frame));
        let mut track = Placement::default();
        let start = Instant::now();
        track.hold(&pair, start, [0.; 3], 0.).unwrap();
        assert!(
            track
                .stage(&pair, start + larp_net::grapple::FRESH)
                .is_none()
        );
        pair.actor.high += 1;
        assert!(track.stage(&pair, start).is_none());
        let (goal, first) = track.hold(&pair, start, [2., 3., 1.], 0.).unwrap();
        assert!(first);
        assert_eq!(goal.pos, [2., 3.45, 0.]);
    }
}
