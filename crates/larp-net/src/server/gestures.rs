//! A private, single-use offer. Only the invited session may accept it.
//! The players' existing pose streams carry the resulting animation.
use super::{Hub, Peer, ServerMsg};
use crate::proto::{GESTURE_WAIT, Gesture, GestureAction, GestureNotice};
use crate::world::{GESTURE_READY, GESTURES};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Offered,
    Preparing { first: Option<u32> },
    Playing,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Link {
    asker: u32,
    guest: u32,
    token: u64,
    kind: Gesture,
    since: Instant,
    phase: Phase,
}

impl Link {
    fn other(self, id: u32) -> u32 {
        if id == self.asker {
            self.guest
        } else {
            self.asker
        }
    }

    fn accepts(self, id: u32, other: u32, token: u64, now: Instant) -> bool {
        self.phase == Phase::Offered
            && id == self.guest
            && other == self.asker
            && token == self.token
            && now.saturating_duration_since(self.since) < GESTURE_WAIT
    }
}

fn close(a: [f32; 3], b: [f32; 3]) -> bool {
    (a[0] - b[0]).hypot(a[1] - b[1]) <= 2. && (a[2] - b[2]).abs() <= 0.75
}

fn nearby(a: &Peer, b: &Peer) -> bool {
    let present = |p: &Peer| {
        let (pos, at) = p.raw_pose?;
        (p.mod_bits & GESTURES != 0
            && p.announced
            && p.on_foot
            && p.alive
            && at.elapsed() < Duration::from_secs(2))
        .then_some(pos)
    };
    a.zone == b.zone && present(a).zip(present(b)).is_some_and(|(x, y)| close(x, y))
}

impl Hub {
    fn save_pair(&mut self, pair: Link) {
        for id in [pair.asker, pair.guest] {
            self.peers.get_mut(&id).unwrap().gesture = Some(pair);
        }
    }

    fn notify_pair(&self, pair: Link, notice: GestureNotice) {
        for id in [pair.asker, pair.guest] {
            if let Some(p) = self.peers.get(&id) {
                let _ = p.tx.send(ServerMsg::Gesture {
                    from: pair.other(id),
                    token: pair.token,
                    notice,
                });
            }
        }
    }

    pub(super) fn end_gesture(&mut self, id: u32) {
        let Some(pair) = self.peers.get_mut(&id).and_then(|p| p.gesture.take()) else {
            return;
        };
        if let Some(p) = self.peers.get_mut(&pair.other(id))
            && p.gesture == Some(pair)
        {
            p.gesture = None;
            self.notify_pair(pair, GestureNotice::Ended);
        }
    }

    pub(super) fn check_gesture(&mut self, id: u32) {
        let Some(me) = self.peers.get(&id) else {
            return;
        };
        let Some(pair) = me.gesture else { return };
        if (pair.phase != Phase::Playing && pair.since.elapsed() >= GESTURE_WAIT)
            || (pair.phase == Phase::Playing
                && pair.kind == Gesture::Kiss
                && pair.since.elapsed() >= Duration::from_secs(4))
            || self
                .peers
                .get(&pair.other(id))
                .is_none_or(|p| p.gesture != Some(pair) || !nearby(me, p))
        {
            self.end_gesture(id);
        }
    }

    pub(super) fn gesture(
        &mut self,
        id: u32,
        session: u64,
        other: u32,
        token: u64,
        action: GestureAction,
        allowed: bool,
    ) {
        if id == other
            || token == 0
            || self
                .peers
                .get(&id)
                .is_none_or(|p| p.session != session || p.mod_bits & GESTURES == 0)
        {
            return;
        }
        let now = Instant::now();
        match action {
            GestureAction::Invite(kind) => {
                if !allowed {
                    return;
                }
                self.check_gesture(id);
                self.check_gesture(other);
                let me = &self.peers[&id];
                let Some(them) = self
                    .peers
                    .get(&other)
                    .filter(|p| p.gesture.is_none() && me.gesture.is_none() && nearby(me, p))
                else {
                    let _ = me.tx.send(ServerMsg::Gesture {
                        from: other,
                        token,
                        notice: GestureNotice::Ended,
                    });
                    return;
                };
                let pair = Link {
                    asker: id,
                    guest: other,
                    token,
                    kind,
                    since: now,
                    phase: Phase::Offered,
                };
                let _ = them.tx.send(ServerMsg::Gesture {
                    from: id,
                    token,
                    notice: GestureNotice::Offered(kind),
                });
                self.save_pair(pair);
            }
            GestureAction::Accept => {
                self.check_gesture(id);
                let Some(mut pair) = self.peers[&id]
                    .gesture
                    .filter(|l| l.accepts(id, other, token, now))
                else {
                    return;
                };
                let both = self.peers[&id].mod_bits & self.peers[&other].mod_bits;
                let notice = if both & GESTURE_READY != 0 {
                    pair.phase = Phase::Preparing { first: None };
                    GestureNotice::Prepare(pair.kind)
                } else {
                    pair.phase = Phase::Playing;
                    GestureNotice::Started(pair.kind)
                };
                pair.since = now;
                self.save_pair(pair);
                self.notify_pair(pair, notice);
            }
            GestureAction::Ready => {
                self.check_gesture(id);
                let Some(mut pair) = self.peers[&id]
                    .gesture
                    .filter(|l| l.other(id) == other && l.token == token)
                else {
                    return;
                };
                match pair.phase {
                    Phase::Preparing { first: None } => {
                        pair.phase = Phase::Preparing { first: Some(id) };
                        self.save_pair(pair);
                    }
                    Phase::Preparing { first: Some(first) } if first == other => {
                        // Line-up time belongs to preparation. Give the kiss its
                        // full duration from the shared start.
                        pair.phase = Phase::Playing;
                        pair.since = now;
                        self.save_pair(pair);
                        self.notify_pair(pair, GestureNotice::Started(pair.kind));
                    }
                    _ => {}
                }
            }
            GestureAction::Stop => {
                if self.peers[&id]
                    .gesture
                    .is_some_and(|l| l.other(id) == other && l.token == token)
                {
                    self.end_gesture(id);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gesture_acceptance_is_specific_and_expires() {
        let now = Instant::now();
        let offer = Link {
            asker: 1,
            guest: 2,
            token: 3,
            kind: Gesture::HoldHands,
            since: now,
            phase: Phase::Offered,
        };
        assert!(offer.accepts(2, 1, 3, now));
        assert!(!offer.accepts(1, 2, 3, now));
        assert!(!offer.accepts(2, 1, 4, now));
        assert!(!offer.accepts(2, 1, 3, now + GESTURE_WAIT));
        assert!(
            !Link {
                phase: Phase::Playing,
                ..offer
            }
            .accepts(2, 1, 3, now)
        );
    }
    #[test]
    fn gesture_rejects_other_floors_and_nonfinite_positions() {
        assert!(close([0.; 3], [0.8, 0., 0.]));
        for p in [[2.1, 0., 0.], [0., 0., 1.], [f32::NAN, 0., 0.]] {
            assert!(!close([0.; 3], p));
        }
    }
}
