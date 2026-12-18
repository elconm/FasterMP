//! A capture can show what a swing did on the attacker's machine. The
//! server can check the pair and reach, but cannot verify their animation.
use super::{Hub, MapViewer, Outbox, dist};
use crate::{
    grapple::Frame,
    world::{GRAPPLE, GRAPPLE_RENEW},
};
use std::time::{Duration, Instant};

// Allow the first on-foot updates to catch up with the reliable swing.
const FIRST_STATES: Duration = Duration::from_secs(1);
const LIFETIME: Duration = Duration::from_secs(8);
// After expiry keep only the identity for one state freshness window.
// An ordinary pose cannot renew it.
const RECOVERY: Duration = Duration::from_secs(2);
const MIN_RENEWAL: Duration = Duration::from_millis(120);

#[derive(Default)]
pub(super) struct Relay {
    aim: Option<Aim>,
    renewed: Option<Instant>,
}

#[derive(PartialEq)]
enum State {
    Pending,
    Active,
    Suspended,
}

struct Aim {
    actor: MapViewer,
    target: MapViewer,
    at: Instant,
    state: State,
    last_grip: Option<Instant>,
    last: Option<u32>,
}

fn pair(a: MapViewer, b: MapViewer) -> bool {
    a.id != b.id
        && a.zone == b.zone
        && a.bits & b.bits & GRAPPLE != 0
        && a.walking
        && b.walking
        && a.pos.zip(b.pos).is_some_and(|(x, y)| dist(x, y) <= 3.0)
}

#[test]
fn both_ends_must_be_present_in_reach_on_foot_and_opted_in() {
    let a = MapViewer {
        id: 2,
        session: 8,
        view: 1,
        zone: 0,
        bits: GRAPPLE,
        pos: Some([0.; 3]),
        walking: true,
        driving: false,
    };
    let b = MapViewer {
        id: 3,
        pos: Some([0.75, 0., 0.]),
        ..a
    };
    assert!(pair(a, b));
    for bad in [
        MapViewer { bits: 0, ..b },
        MapViewer {
            walking: false,
            ..b
        },
        MapViewer { pos: None, ..b },
        MapViewer {
            pos: Some([4., 0., 0.]),
            ..b
        },
        MapViewer {
            pos: Some([0., f32::NAN, 0.]),
            ..b
        },
        MapViewer { zone: 1, ..b },
        a,
    ] {
        assert!(!pair(a, bad) && !pair(bad, a));
    }
}

impl Aim {
    fn new(actor: MapViewer, target: MapViewer, now: Instant) -> Option<Self> {
        // A reliable cue can beat both players' state datagrams. Pin the
        // sessions now, but give no forwarding rights until they are in reach.
        if actor.id == target.id
            || actor.zone != target.zone
            || actor.bits & target.bits & GRAPPLE == 0
        {
            return None;
        }
        let active = pair(actor, target);
        (active || actor.bits & GRAPPLE_RENEW != 0).then_some(Self {
            actor,
            target,
            at: now,
            state: if active {
                State::Active
            } else {
                State::Pending
            },
            last_grip: None,
            last: None,
        })
    }

    fn suspend(&mut self) {
        if self.state == State::Active {
            self.state = State::Suspended;
        }
    }
}

impl Relay {
    pub(super) fn aim(&mut self, hub: &Hub, id: u32, session: u64, target: Option<u32>) {
        // A swing without a target cannot extend a hold or its recovery window.
        if target.is_none() {
            if let Some(aim) = &mut self.aim {
                aim.suspend();
            }
            return;
        }
        self.aim = target.and_then(|to| {
            let actor = hub.peers.get(&id)?;
            let target = hub.peers.get(&to)?;
            if actor.session != session || !actor.announced || !target.announced {
                return None;
            }
            Aim::new(MapViewer::of(actor), MapViewer::of(target), Instant::now())
        });
    }

    fn forward(
        &mut self,
        a: MapViewer,
        b: MapViewer,
        f: &Frame,
        renew: bool,
        now: Instant,
    ) -> bool {
        let Some(aim) = &mut self.aim else {
            return false;
        };
        if f.actor != a.id
            || f.target != b.id
            || a.id != aim.actor.id
            || b.id != aim.target.id
            || aim
                .last
                .is_some_and(|last| f.seq.wrapping_sub(last) as i32 <= 0)
        {
            return false;
        }
        let age = now.saturating_duration_since(aim.at);
        let limit = if aim.state == State::Pending {
            FIRST_STATES
        } else {
            LIFETIME + RECOVERY
        };
        if a.session != aim.actor.session
            || b.session != aim.target.session
            || a.view != aim.actor.view
            || b.view != aim.target.view
            || age > limit
        {
            self.aim = None;
            return false;
        }
        // Keep the high-water mark even while blocked. An older sample
        // must never re-open the pair or overwrite a later release.
        aim.last = Some(f.seq);
        let valid = pair(a, b);
        if !valid || age > LIFETIME {
            aim.suspend();
            aim.last_grip = None;
        }
        // A targetless swing can interrupt the push, when no more grip
        // renewals are sent. Only the recent grip's exit and release may
        // finish. Neither extends the window or reopens playback.
        let finishing = aim
            .last_grip
            .is_some_and(|at| now.saturating_duration_since(at) <= RECOVERY);
        if f.pose.is_empty() {
            let send = aim.state == State::Active || finishing;
            self.aim = None;
            return send;
        }
        if renew
            && valid
            && a.bits & GRAPPLE_RENEW != 0
            && self
                .renewed
                .is_none_or(|at| now.saturating_duration_since(at) >= MIN_RENEWAL)
        {
            self.renewed = Some(now);
            aim.state = State::Active;
            aim.at = now;
        }
        let push =
            f.pose.starts_with(b"OUT1") && f.pose.get(6..).is_some_and(|p| p.starts_with(b"SXR2"));
        if aim.state != State::Active {
            return finishing && push;
        }
        if !push {
            aim.last_grip = f.pose.starts_with(b"SXR2").then_some(now);
        }
        true
    }

    pub(super) fn recipient(
        &mut self,
        hub: &Hub,
        id: u32,
        session: u64,
        f: &Frame,
        renew: bool,
    ) -> Option<(quinn::Connection, Outbox)> {
        if f.actor != id {
            return None;
        }
        let a = hub.peers.get(&id)?;
        let b = hub.peers.get(&f.target)?;
        if a.session != session || !a.announced || !b.announced {
            return None;
        }
        self.forward(MapViewer::of(a), MapViewer::of(b), f, renew, Instant::now())
            .then(|| (b.conn.clone(), b.out.clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn players() -> (MapViewer, MapViewer) {
        let actor = MapViewer {
            id: 2,
            session: 8,
            view: 1,
            zone: 0,
            bits: GRAPPLE | GRAPPLE_RENEW,
            pos: Some([0.; 3]),
            walking: true,
            driving: false,
        };
        (
            actor,
            MapViewer {
                id: 3,
                pos: Some([0.75, 0., 0.]),
                ..actor
            },
        )
    }

    fn grip(seq: u32) -> Frame {
        Frame {
            actor: 2,
            target: 3,
            seq,
            offset: [0., 0.6],
            turn: 0.,
            pose: b"SXR2grip"[..].into(),
        }
    }

    #[test]
    fn a_never_verified_grab_has_only_one_second_to_get_in_reach() {
        let (a, b) = players();
        let now = Instant::now();
        let at = |ms| now + Duration::from_millis(ms);
        for absent in [
            MapViewer { pos: None, ..b },
            MapViewer {
                walking: false,
                ..b
            },
            MapViewer {
                pos: Some([50., 0., 0.]),
                ..b
            },
        ] {
            let mut relay = Relay::default();
            relay.aim = Aim::new(a, absent, now);
            assert!(!relay.forward(a, absent, &grip(1), true, at(900)));
            relay.aim.as_mut().unwrap().suspend();
            assert!(!relay.forward(a, b, &grip(2), true, at(1001)));
            relay.aim = Aim::new(a, absent, at(1100));
            assert!(relay.forward(a, b, &grip(3), true, at(2099)));
            assert!(relay.forward(a, b, &grip(4), false, at(3200)));
        }
    }

    #[test]
    fn an_interrupted_grip_can_only_finish_while_recent_and_in_reach() {
        let (a, b) = players();
        let now = Instant::now();
        let at = |ms| now + Duration::from_millis(ms);
        let push = |seq| Frame {
            pose: b"OUT1\0\0SXR2push"[..].into(),
            ..grip(seq)
        };
        let release = Frame {
            pose: [].into(),
            ..grip(9)
        };
        let interrupted = || {
            let mut relay = Relay::default();
            relay.aim = Aim::new(a, b, now);
            assert!(relay.forward(a, b, &grip(1), false, now));
            relay.aim.as_mut().unwrap().suspend();
            relay
        };
        let mut relay = interrupted();
        assert!(!relay.forward(a, b, &grip(2), false, at(50)));
        let hit = Frame {
            pose: b"HIT1SXR2hit"[..].into(),
            ..grip(3)
        };
        assert!(!relay.forward(a, b, &hit, false, at(100)));
        assert!(relay.forward(a, b, &push(4), false, at(150)));
        assert!(!relay.forward(a, b, &push(4), false, at(200)));
        assert!(relay.forward(a, b, &release, false, at(250)));
        assert!(!relay.forward(a, b, &grip(10), true, at(300)));

        let mut relay = interrupted();
        assert!(relay.forward(a, b, &push(2), false, at(1500)));
        assert!(!relay.forward(a, b, &push(3), false, at(2001)));
        assert!(!relay.forward(a, b, &release, false, at(2010)));
        let mut relay = interrupted();
        assert!(!relay.forward(a, MapViewer { pos: None, ..b }, &push(2), false, at(80)));
        assert!(!relay.forward(a, b, &push(3), false, at(90)));
        assert!(!relay.forward(a, b, &release, false, at(100)));
    }

    #[test]
    fn only_a_fresh_renewal_can_recover_the_original_grip() {
        let (a, b) = players();
        let far = MapViewer {
            pos: Some([5., 0., 0.]),
            ..b
        };
        let seated = MapViewer {
            walking: false,
            ..b
        };
        let now = Instant::now();
        let at = |ms| now + Duration::from_millis(ms);
        let mut relay = Relay::default();
        assert!(!relay.forward(a, b, &grip(1), true, now));
        relay.aim = Aim::new(a, far, now);
        assert!(!relay.forward(a, far, &grip(1), true, now));
        assert!(!relay.forward(a, b, &grip(2), false, at(45)));
        assert!(relay.forward(a, b, &grip(3), true, at(180)));
        assert!(!relay.forward(a, seated, &grip(4), false, at(225)));
        assert!(!relay.forward(a, b, &grip(5), true, at(230)), "too soon");
        assert!(!relay.forward(a, b, &grip(4), true, at(360)), "reordered");
        assert!(relay.forward(a, b, &grip(6), true, at(360)));
        assert!(relay.forward(a, b, &grip(7), false, at(405)));
        let released = Frame {
            pose: std::sync::Arc::from([]),
            ..grip(8)
        };
        assert!(relay.forward(a, b, &released, false, at(450)));
        assert!(!relay.forward(a, b, &grip(9), true, at(540)));
    }

    #[test]
    fn a_hold_can_outlast_the_cue_but_a_stale_or_replaced_pair_cannot_return() {
        let (a, b) = players();
        let now = Instant::now();
        let at = |s| now + Duration::from_secs(s);
        let mut relay = Relay::default();
        relay.aim = Aim::new(a, b, now);
        assert!(!relay.forward(a, b, &grip(1), false, at(9)));
        assert!(relay.forward(a, b, &grip(2), true, at(9)));
        assert!(relay.forward(a, b, &grip(3), true, at(16)));
        assert!(relay.forward(a, b, &grip(4), false, at(18)));
        assert!(!relay.forward(a, b, &grip(5), true, at(27)));
        for other in [MapViewer { session: 9, ..b }, MapViewer { view: 2, ..b }] {
            relay.aim = Aim::new(a, b, at(28));
            assert!(!relay.forward(a, other, &grip(6), true, at(29)));
            assert!(!relay.forward(a, b, &grip(7), true, at(30)));
        }
        relay.aim = Aim::new(a, b, at(31));
        assert!(!relay.forward(
            a,
            b,
            &Frame {
                target: 4,
                ..grip(8)
            },
            true,
            at(32)
        ));
        assert!(relay.forward(a, b, &grip(8), true, at(32)));
    }
}
