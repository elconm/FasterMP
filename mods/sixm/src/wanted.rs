//! Vehicle occupants share stars when both sides negotiate SHARED_WANTED.
//! The title handles escape. A Free Roam respawn starts a new life without stars.
//! Wanted and police native signatures: Kerosene, https://kerosene.gg/research/player/wanted-level/
use crate::{objects, puppets, world};
use larp_mod_api::{Guid, Mod, script};
use larp_net::{Client, PlayerState, View, flags, world::SHARED_WANTED};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// `/clearwanted` (the god resource, for admins): taken on the next tick.
static CLEAR: AtomicBool = AtomicBool::new(false);
/// How long police leave us after `/clearwanted`: longer than a respawn's,
/// as the chase is still around us rather than left behind.
const CLEAR_FOR: Duration = Duration::from_secs(3);

/// `/neverwanted` (the god resource, for admins): held while set.
static NEVER: AtomicBool = AtomicBool::new(false);
/// Heat is cleared at most this often while never wanted: each clear walks
/// the title's memory for seconds.
const HEAT_EVERY: Duration = Duration::from_secs(10);

/// Never wanted on or off: stars held at 0 in free roam until it is off.
pub(crate) fn set_never(on: bool) {
    NEVER.store(on, Ordering::Release);
}

/// The god resource stopped or the connection ended: nothing it asked for
/// carries over, not a clear still to come nor a hold.
pub(crate) fn cancel() {
    CLEAR.store(false, Ordering::Release);
    NEVER.store(false, Ordering::Release);
}

fn heat_due(last: Option<Instant>, now: Instant) -> bool {
    last.is_none_or(|at| now.duration_since(at) >= HEAT_EVERY)
}

/// Asks for our stars and the chase to be cleared, if we are in free roam
/// with a character; false when there is nothing to clear them on.
pub(crate) fn ask_clear(m: &Mod) -> bool {
    let ok = crate::story::free(m) && larp_mod_api::game::player_ped(m).is_some();
    if ok {
        CLEAR.store(true, Ordering::Release);
    }
    ok
}

struct Ride {
    object: u32,
    level: i32,
    car: Guid,
    player: Guid,
}

fn ride(m: &Mod) -> Option<Ride> {
    if !crate::story::free(m) || crate::race::current_lock().is_some() || crate::combat::dead() {
        return None;
    }
    let player = crate::things::player(m)?;
    let car = world::vehicle_of(m, player)?;
    let object = objects::object_id_for_vehicle(car)?;
    world::seat_of(m, player, car)?;
    let level = script::player::get_player_wanted_level(m, player)?;
    (object != 0 && object != u32::MAX && (0..=6).contains(&level)).then_some(Ride {
        object,
        level,
        car,
        player,
    })
}

fn same_ride(state: &PlayerState, age: Duration, object: u32) -> bool {
    age < Duration::from_secs(2)
        && state.seat_parent == object
        && state.seat >= -1
        && state.vehicle != 0
        && state.health > 0
        && state.flags & (flags::IN_VEHICLE | flags::DEAD) == flags::IN_VEHICLE
}

fn raise_to(current: i32, requested: i32, cap: i32) -> Option<i32> {
    let target = requested.min(cap);
    ((1..=6).contains(&requested) && (0..=6).contains(&cap) && target > current).then_some(target)
}

/// Who holds `SET_POLICE_IGNORE_PLAYER` on: a pursuit reset (a revive, a
/// clear, never wanted), a script's wanted clear, and `cops = false` (npcs). It is let go of only when
/// nobody holds it, and counts as let go of only once the call ran or the ped
/// it was set on is gone; until then it is tried again every tick
/// ([`police_ignore_settle`]).
pub(crate) const IGNORE_BY_RESET: u8 = 1;
pub(crate) const IGNORE_BY_NO_COPS: u8 = 2;
/// A script's `wanted.set(0)` (combat.rs's clear hold).
pub(crate) const IGNORE_BY_CLEAR: u8 = 4;

/// Old bodies still to let go of, after a handoff whose let-go didn't work.
const IGNORE_OLD_MOST: usize = 4;

#[derive(Clone, Copy, Default)]
struct IgnoreHold {
    holders: u8,
    set_on: Option<Guid>,
    old: [Option<Guid>; IGNORE_OLD_MOST],
}

thread_local! {
    // The game thread's: the net tick runs both wanted and npcs.
    static IGNORE: std::cell::Cell<IgnoreHold> =
        const { std::cell::Cell::new(IgnoreHold { holders: 0, set_on: None, old: [None; IGNORE_OLD_MOST] }) };
}

/// Lets go of police-ignore on `ped`: done once the call ran or `ped` is gone.
fn let_go(m: &Mod, ped: Guid) -> bool {
    script::law::set_police_ignore_player(m, ped, false).is_some() || world::existence(m, ped) == Some(false)
}

/// Keeps `ped` to let go of later, after a handoff whose let-go didn't work.
/// Full, the oldest is tried once more and dropped (it is likely long gone).
fn keep_old(m: &Mod, s: &mut IgnoreHold, ped: Guid) {
    if s.old.contains(&Some(ped)) { return; }
    if let Some(slot) = s.old.iter_mut().find(|o| o.is_none()) {
        *slot = Some(ped);
        return;
    }
    if let Some(oldest) = s.old[0] { let_go(m, oldest); }
    s.old.rotate_left(1);
    s.old[IGNORE_OLD_MOST - 1] = Some(ped);
}

/// Holds police-ignore on `player` for `by`.
pub(crate) fn police_ignore(m: &Mod, player: Guid, by: u8) {
    let mut s = IGNORE.get();
    s.holders |= by;
    // A new body (a respawn) takes it over; the old one is let go of, now or later.
    if let Some(old) = s.set_on.filter(|o| *o != player) {
        if !let_go(m, old) { keep_old(m, &mut s, old); }
        s.set_on = None;
    }
    if script::law::set_police_ignore_player(m, player, true).is_some() {
        s.set_on = Some(player);
    }
    IGNORE.set(s);
}

/// `by` no longer holds it: let go of once nobody does.
pub(crate) fn police_ignore_release(m: &Mod, by: u8) {
    let mut s = IGNORE.get();
    s.holders &= !by;
    IGNORE.set(s);
    police_ignore_settle(m);
}

/// Lets go of police-ignore on old bodies still holding it, and on the
/// current one once nobody holds it any more.
pub(crate) fn police_ignore_settle(m: &Mod) {
    let mut s = IGNORE.get();
    for slot in &mut s.old {
        if let Some(ped) = *slot && let_go(m, ped) { *slot = None; }
    }
    if s.holders == 0 && let Some(on) = s.set_on && let_go(m, on) {
        s.set_on = None;
    }
    IGNORE.set(s);
}

/// Whether a let-go is still to be done (for the retries while offline).
pub(crate) fn police_ignore_pending() -> bool {
    let s = IGNORE.get();
    s.old.iter().any(Option::is_some) || (s.holders == 0 && s.set_on.is_some())
}

/// Whether `by` holds police-ignore and it is set on someone.
pub(crate) fn police_ignored_by(by: u8) -> bool {
    let s = IGNORE.get();
    s.holders & by != 0 && s.set_on.is_some()
}

// A single clear can leave an active pursuit targeting the revived player.
// Keep the reset local and bounded, even if the server doesn't share stars.
struct PursuitReset {
    player: Guid,
    cap: Option<i32>,
    until: Instant,
}

impl PursuitReset {
    fn apply(&self, m: &Mod) {
        if self.cap.is_some() {
            script::player::set_max_wanted_level(m, 0);
        }
        police_ignore(m, self.player, IGNORE_BY_RESET);
        script::player::set_disable_player_wanted_level(m, self.player, 1);
        script::player::clear_player_wanted_level(m, self.player);
    }

    fn restore(self, m: &Mod) {
        script::player::set_disable_player_wanted_level(m, self.player, 0);
        police_ignore_release(m, IGNORE_BY_RESET);
        if let Some(cap) = self.cap
            && script::player::get_max_wanted_level(m).is_none_or(|current| current == 0)
        {
            script::player::set_max_wanted_level(m, cap);
        }
    }
}

/// Never wanted, held on one character: the cap it had, and when heat was
/// last cleared.
struct Never {
    hold: PursuitReset,
    heat: Option<Instant>,
}

pub(crate) struct Sharing {
    chased: bool,
    reset: Option<PursuitReset>,
    never: Option<Never>,
    checked: Option<Instant>,
    sent: Option<(u32, i32, Instant)>,
    handled: Option<Instant>,
}

impl Sharing {
    pub(crate) const fn new() -> Self {
        Self {
            chased: false,
            reset: None,
            never: None,
            checked: None,
            sent: None,
            handled: None,
        }
    }

    pub(crate) fn died(&mut self, m: &Mod, player: Guid) {
        self.stop(m);
        if crate::story::free(m) {
            self.chased = script::player::get_player_wanted_level(m, player).is_some_and(|n| n > 0);
            if self.chased {
                script::player::clear_player_wanted_level(m, player);
            }
        }
    }

    pub(crate) fn respawned(&mut self, m: &Mod, player: Guid, view: &View) {
        // Never carry an unconsumed offer from the previous life into this one.
        self.sent = None;
        self.handled = view.shared_wanted.map(|(_, _, _, at)| at);
        let chased = std::mem::take(&mut self.chased);
        if !crate::story::free(m) {
            return;
        }
        if !chased && script::player::get_player_wanted_level(m, player).unwrap_or(0) <= 0 {
            script::player::clear_player_wanted_level(m, player);
            return;
        }
        let reset = PursuitReset {
            player,
            cap: script::player::get_max_wanted_level(m).filter(|n| (1..=6).contains(n)),
            until: Instant::now() + Duration::from_secs(1),
        };
        reset.apply(m);
        self.reset = Some(reset);
    }

    fn finish(&mut self, m: &Mod) {
        if let Some(reset) = self.reset.take() {
            reset.restore(m);
        }
    }

    pub(crate) fn is_resetting(&self) -> bool {
        self.reset.is_some() || self.never.is_some()
    }

    pub(crate) fn stop(&mut self, m: &Mod) {
        self.finish(m);
        self.release_never(m);
        *self = Self::new();
    }

    /// Clears our stars, as a respawn does: police leave us for a moment so
    /// a pursuit under way doesn't raise them again at once.
    fn clear(&mut self, m: &Mod, now: Instant) {
        let Some(player) = larp_mod_api::game::player_ped(m) else {
            return;
        };
        if !crate::story::free(m) {
            return;
        }
        // An earlier reset gives its cap back first, so it is read right.
        self.finish(m);
        self.sent = None;
        let stars = script::player::get_player_wanted_level(m, player);
        let score = script::law::get_wanted_score(m, player);
        m.log(&format!("clearwanted: stars {stars:?}, score {score:?}"));
        let reset = PursuitReset {
            player,
            cap: script::player::get_max_wanted_level(m).filter(|n| (1..=6).contains(n)),
            until: now + CLEAR_FOR,
        };
        reset.apply(m);
        self.reset = Some(reset);
        // The search police keep up once the stars are gone.
        crate::heat::clear();
    }

    // Run before teleports and other early returns can skip the sharing tick.
    pub(crate) fn maintain(&mut self, m: &Mod, now: Instant) {
        if CLEAR.swap(false, Ordering::AcqRel) {
            self.clear(m, now);
        }
        crate::heat::report(m);
        if let Some(reset) = &self.reset {
            if now >= reset.until
                || !crate::story::free(m)
                || larp_mod_api::game::player_ped(m) != Some(reset.player)
            {
                self.finish(m);
            } else {
                reset.apply(m);
            }
        }
        // After a reset's end, which gives the stars back to the title.
        self.hold_never(m, now);
    }

    fn release_never(&mut self, m: &Mod) {
        if let Some(never) = self.never.take() {
            never.hold.restore(m);
        }
    }

    /// Never wanted: in free roam, with a character, police ignore us and
    /// the stars stay at 0. A crime that still shows clears heat too.
    fn hold_never(&mut self, m: &Mod, now: Instant) {
        let player = (NEVER.load(Ordering::Acquire) && crate::story::free(m))
            .then(|| larp_mod_api::game::player_ped(m))
            .flatten();
        let Some(player) = player else {
            self.release_never(m);
            return;
        };
        if self.never.as_ref().is_none_or(|n| n.hold.player != player) {
            self.release_never(m);
            // A reset under way gives the cap back first, so it is read right.
            self.finish(m);
            self.sent = None;
            let cap = script::player::get_max_wanted_level(m).filter(|n| (1..=6).contains(n));
            self.never = Some(Never {
                hold: PursuitReset {
                    player,
                    cap,
                    until: now,
                },
                heat: None,
            });
        }
        let Some(never) = self.never.as_mut() else {
            return;
        };
        let stars = script::player::get_player_wanted_level(m, player).unwrap_or(0);
        let score = script::law::get_wanted_score(m, player).unwrap_or(0);
        never.hold.apply(m);
        if (stars > 0 || score > 0) && heat_due(never.heat, now) {
            never.heat = Some(now);
            m.log(&format!(
                "neverwanted: stars {stars}, score {score} cleared"
            ));
            crate::heat::clear();
        }
    }

    pub(crate) fn tick(&mut self, m: &Mod, client: &Client, view: &View) {
        if self.reset.is_some() {
            self.handled = view.shared_wanted.map(|(_, _, _, at)| at);
            return;
        }
        if view.mod_bits & SHARED_WANTED == 0
            || !crate::combat::police_allowed_for(view, crate::race::current_lock().is_some())
        {
            self.sent = None;
            self.handled = view.shared_wanted.map(|(_, _, _, at)| at);
            return;
        }
        let now = Instant::now();
        if self
            .checked
            .is_some_and(|at| now.duration_since(at) < Duration::from_millis(250))
        {
            return;
        }
        self.checked = Some(now);
        let Some(local) = ride(m) else {
            self.sent = None;
            self.handled = view.shared_wanted.map(|(_, _, _, at)| at);
            return;
        };
        // No reports on foot or while driving alone. Repeat in case the
        // initial seat datagram arrived after the reliable report.
        if !view
            .states
            .values()
            .any(|(s, at)| same_ride(s, at.elapsed(), local.object))
        {
            self.sent = None;
            return;
        }
        if self.sent.is_none_or(|(object, level, time)| {
            object != local.object
                || level != local.level
                || now.duration_since(time) >= Duration::from_secs(1)
        }) {
            client.report_wanted(local.object, local.level as u8);
            self.sent = Some((local.object, local.level, now));
        }
        let Some((object, source, level, at)) = view.shared_wanted else {
            return;
        };
        if self.handled == Some(at) {
            return;
        }
        // State and seat replication can lag behind a reliable message.
        // Retry only until a matching passenger is visible or the offer expires.
        if object != local.object
            || at.elapsed() >= Duration::from_secs(2)
            || local.level >= i32::from(level)
            || inherit(m, view, &local, source, i32::from(level))
        {
            self.handled = Some(at);
        }
    }
}

fn inherit(m: &Mod, view: &View, local: &Ride, source: u32, level: i32) -> bool {
    let Some(me) = view.id else { return false };
    let Some((state, at)) = view.states.get(&source) else {
        return false;
    };
    if me == source || !same_ride(state, at.elapsed(), local.object) {
        return false;
    }
    // A delayed message must not follow someone into another car, even one
    // of the same model. Wait for the other player's actual seat to resolve.
    let Some(other) = puppets::ped_of(source) else {
        return false;
    };
    if other == local.player
        || i32::from(state.seat) >= world::passenger_seats(m, local.car)
        || world::ped_in_seat(m, local.car, i32::from(state.seat)) != Some(other)
    {
        return false;
    }
    let Some(cap) = script::player::get_max_wanted_level(m) else {
        return false;
    };
    let Some(target) = raise_to(local.level, level, cap) else {
        return false;
    };
    script::law::raise_player_wanted_level(m, local.player, target).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_live_recent_occupant_of_this_vehicle_counts() {
        let mut s = PlayerState {
            vehicle: 123,
            seat_parent: 9,
            health: 100,
            seat: -1,
            flags: flags::IN_VEHICLE,
            ..Default::default()
        };
        assert!(same_ride(&s, Duration::ZERO, 9));
        s.seat = 1;
        assert!(same_ride(&s, Duration::ZERO, 9));
        assert!(!same_ride(&s, Duration::ZERO, 8));
        assert!(!same_ride(&s, Duration::from_secs(2), 9));
        s.flags |= flags::DEAD;
        assert!(!same_ride(&s, Duration::ZERO, 9));
        s.flags = 0;
        assert!(!same_ride(&s, Duration::ZERO, 9));
    }

    #[test]
    fn heat_is_cleared_at_most_every_ten_seconds() {
        let now = Instant::now();
        assert!(heat_due(None, now));
        assert!(!heat_due(Some(now), now + Duration::from_secs(9)));
        assert!(heat_due(Some(now), now + HEAT_EVERY));
    }

    #[test]
    fn inherit_never_lowers_reapplies_or_overrides_the_titles_limit() {
        assert_eq!(raise_to(0, 3, 5), Some(3));
        assert_eq!(raise_to(2, 6, 5), Some(5));
        assert_eq!(raise_to(2, 6, 6), Some(6));
        for (now, requested, cap) in [(4, 3, 5), (3, 3, 5), (0, 7, 5), (0, 5, 0), (1, -1, 5)] {
            assert_eq!(raise_to(now, requested, cap), None);
        }
    }

    #[test]
    fn is_resetting_covers_both_pursuit_reset_and_neverwanted_hold() {
        let now = Instant::now();
        let mut s = Sharing::new();
        assert!(!s.is_resetting());
        s.reset = Some(PursuitReset {
            player: Guid { low: 1, high: 0 },
            cap: Some(6),
            until: now + CLEAR_FOR,
        });
        assert!(s.is_resetting());
        s.reset = None;
        assert!(!s.is_resetting());
        s.never = Some(Never {
            hold: PursuitReset {
                player: Guid { low: 1, high: 0 },
                cap: Some(6),
                until: now,
            },
            heat: None,
        });
        assert!(s.is_resetting());
        s.never = None;
        assert!(!s.is_resetting());
    }
}
