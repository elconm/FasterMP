//! Share stars only between peers with recent, server-admitted seats.
//! A peer can report its own level, never name who else should receive it.
use super::{Hub, Peer, ServerMsg};
use crate::world::SHARED_WANTED;
use std::time::{Duration, Instant};

const FRESH: Duration = Duration::from_secs(2);

#[derive(Clone, Copy)]
pub(super) struct Report {
    level: u8,
    at: Instant,
    // Remember the peak for this ride so escape doesn't bounce stars back.
    seen: u8,
}

fn seated(p: &Peer, object: u32) -> bool {
    p.mod_bits & SHARED_WANTED != 0
        && p.alive
        && p.seat_parent == Some(object)
        && p.car
            .is_some_and(|(_, _, seat, at)| seat >= -1 && at.elapsed() < FRESH)
        && p.driver_at
            .or(p.passenger_at)
            .is_some_and(|at| at.elapsed() < FRESH)
}

fn update(old: Option<Report>, level: u8, highest: u8, now: Instant) -> (Report, bool) {
    let seen = old
        .filter(|r| now.saturating_duration_since(r.at) < FRESH)
        .map_or(0, |r| r.seen);
    let raise = highest > level && highest > seen;
    let peak = level.max(highest);
    let seen = if peak == 0 { 0 } else { seen.max(peak) };
    (
        Report {
            level,
            at: now,
            seen,
        },
        raise,
    )
}

impl Hub {
    pub(super) fn report_wanted(&mut self, id: u32, session: u64, object: u32, level: u8) {
        let Some(me) = self.peers.get(&id) else {
            return;
        };
        if session != me.session
            || level > 6
            || !seated(me, object)
            || !self.objects.contains_key(&object)
            || !self.wanted_enabled_in(me.zone)
        {
            return;
        }
        let cap = self
            .world_for_zone(me.zone, self.world_now())
            .effective_max_wanted();
        let level = level.min(cap);
        let now = Instant::now();
        let best = self
            .peers
            .iter()
            .filter_map(|(&other, p)| {
                let report = p.wanted?;
                (other != id
                    && p.zone == me.zone
                    && p.seat != me.seat
                    && now.saturating_duration_since(report.at) < FRESH
                    && seated(p, object))
                .then_some((other, report.level.min(cap)))
            })
            .max_by_key(|&(_, stars)| stars);
        let (report, raise) = update(me.wanted, level, best.map_or(0, |(_, n)| n), now);
        if let Some((from, level)) = best.filter(|_| raise) {
            let _ = me.tx.send(ServerMsg::Wanted {
                object,
                from,
                level,
            });
        }
        self.peers.get_mut(&id).unwrap().wanted = Some(report);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grant_once_allow_escape_then_a_new_pursuit() {
        let now = Instant::now();
        let (one, send) = update(None, 0, 3, now);
        assert!(send);
        assert!(!update(Some(one), 0, 3, now).1);
        assert!(!update(Some(one), 4, 3, now).1);
        assert!(update(Some(one), 0, 4, now).1);
        assert!(!update(Some(one), 0, 2, now).1);
        let (clear, send) = update(Some(one), 0, 0, now);
        assert!(!send);
        assert!(update(Some(clear), 0, 2, now).1);
        assert!(update(Some(one), 0, 3, now + FRESH).1);
    }
}
