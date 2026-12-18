//! Short, grounded recoil for a confirmed melee hit that didn't knock us down.

use super::{Duration, Guid, Instant, Mod, Vector3, game, world};

const DURATION: Duration = Duration::from_millis(400);
const SPEED: f32 = 2.0;
const STEP: f32 = 0.4;

#[derive(Clone, Copy)]
pub(super) struct Recoil {
    ped: Guid,
    start: Instant,
    away: [f32; 2],
    origin: Vector3,
}

impl Recoil {
    pub(super) fn new(ped: Guid, actor: Vector3, player: Vector3, start: Instant) -> Option<Self> {
        let x = player.x - actor.x;
        let y = player.y - actor.y;
        let length = x.hypot(y);
        if !(0.05..=4.0).contains(&length) {
            return None;
        }
        Some(Self {
            ped,
            start,
            away: [x / length, y / length],
            origin: player,
        })
    }

    fn following(&self, at: Vector3, v: Vector3) -> bool {
        let dx = at.x - self.origin.x;
        let dy = at.y - self.origin.y;
        dx * self.away[0] + dy * self.away[1] < STEP
            && at.distance(self.origin) < 0.6
            && v.x.hypot(v.y) <= super::RECOIL_LIMIT
            && v.z.is_finite()
    }

    fn velocity(&self, now: Instant, v: Vector3) -> Option<Vector3> {
        let age = now.saturating_duration_since(self.start);
        if age >= DURATION || !v.z.is_finite() || !(v.x.hypot(v.y) <= super::RECOIL_LIMIT) {
            return None;
        }
        let [x, y] = self.away;
        // Top up only the missing speed away from the contact. No extra
        // impulse if the game's own reaction is already carrying us back.
        let speed = SPEED * (1.0 - age.as_secs_f32() / DURATION.as_secs_f32());
        let extra = speed - (v.x * x + v.y * y).max(0.0);
        (extra > 0.0).then(|| Vector3::new(v.x + x * extra, v.y + y * extra, v.z))
    }

    pub(super) fn tick(self, m: &Mod, now: Instant) -> bool {
        let ped = self.ped;
        if now.saturating_duration_since(self.start) >= DURATION
            || !crate::story::free(m)
            || crate::resources::race_grid_busy()
            || crate::tp::busy()
            || crate::god::on()
            || super::local(m, ped).is_err()
            || !world::can_take_task(m, ped)
            || super::life_sample(m, ped, game::health(m, ped)) != Some(false)
        {
            return false;
        }
        let (Some(at), Some(v)) = (game::coords(m, ped), world::velocity_read(m, ped)) else {
            return false;
        };
        if !self.following(at, v) {
            return false;
        }
        // A single fast frame doesn't mean the step finished. The game
        // can take over again on the very next tick.
        self.velocity(now, v)
            .is_none_or(|next| world::set_velocity(m, ped, next))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_interrupted_step_still_has_time_to_move_after_two_tenths() {
        let t = Instant::now();
        let at = Vector3::new(1.0, 0., 0.);
        let recoil = Recoil::new(Guid::NONE, Vector3::default(), at, t).unwrap();
        let stopped = Vector3::default();
        assert!(recoil.following(at, Vector3::new(2., 0., 0.)));
        assert!(!recoil.following(Vector3::new(1.41, 0., 0.), stopped));
        assert!(!recoil.following(Vector3::new(1., 0., 3.), stopped));
        assert!(
            recoil
                .velocity(t + Duration::from_millis(200), stopped)
                .is_some()
        );
        assert!(
            recoil
                .velocity(t + Duration::from_millis(350), stopped)
                .is_some()
        );
        assert!(
            recoil
                .velocity(t + Duration::from_millis(400), stopped)
                .is_none()
        );
    }

    #[test]
    fn a_standing_hit_moves_away_without_stacking_or_lifting() {
        let t = Instant::now();
        let at = Vector3::new(1.0, 0.0, 0.0);
        let recoil = Recoil::new(Guid::NONE, Vector3::default(), at, t).unwrap();
        let v = Vector3::new(0.0, 0.4, -0.1);
        let start = recoil.velocity(t, v).unwrap();
        assert!(start.x > 0.0 && start.x <= 2.0);
        assert_eq!((start.y, start.z), (v.y, v.z));
        assert_eq!(recoil.velocity(t, start), None);
        let half = recoil.velocity(t + DURATION / 2, v).unwrap();
        assert!(half.x > 0.0 && half.x < start.x);
        assert_eq!(recoil.velocity(t + DURATION, v), None);
        assert_eq!(recoil.velocity(t, Vector3::new(3.0, 0.0, 0.0)), None);
    }

    #[test]
    fn a_hit_needs_a_local_direction_and_bounded_speed() {
        let t = Instant::now();
        let at = Vector3::default();
        for x in [0.0, 4.1, f32::NAN, f32::INFINITY] {
            assert!(Recoil::new(Guid::NONE, Vector3::new(x, 0.0, 0.0), at, t).is_none());
        }
        let recoil = Recoil::new(Guid::NONE, Vector3::new(1.0, 0.0, 0.0), at, t).unwrap();
        assert!(recoil.velocity(t, at).unwrap().x < 0.0);
        assert!(recoil.velocity(t, Vector3::new(-8.0, 0.0, 0.0)).is_none());
        assert!(
            recoil
                .velocity(t, Vector3::new(1.0, 0.0, f32::NAN))
                .is_none()
        );
    }
}
