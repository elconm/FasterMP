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

#[derive(Default)]
struct IgnoreHold {
    holders: u8,
    /// The body police-ignore is confirmed on now.
    set_on: Option<Guid>,
    /// The body the holders want it on, while that isn't confirmed yet (the
    /// call failed): never let go of meanwhile, and kept in `old` if it was
    /// there, until the set is confirmed.
    want: Option<Guid>,
    /// Bodies it was set on before (a respawn moved it on) and still to let
    /// go of. A body leaves only once let go of or gone, or once police-ignore
    /// is confirmed on it again; there is no limit, so none is ever dropped.
    old: Vec<Guid>,
}

thread_local! {
    // The game thread's: the net tick runs both wanted and npcs.
    static IGNORE: std::cell::RefCell<IgnoreHold> =
        const { std::cell::RefCell::new(IgnoreHold { holders: 0, set_on: None, want: None, old: Vec::new() }) };
}

/// Lets go of police-ignore on `ped`: done once the call ran or `ped` is gone.
fn let_go(m: &Mod, ped: Guid) -> bool {
    script::law::set_police_ignore_player(m, ped, false).is_some() || world::existence(m, ped) == Some(false)
}

/// `player` is wanted to hold police-ignore: the body it was confirmed on
/// before, if another, joins the pending let-gos.
fn take_over(s: &mut IgnoreHold, player: Guid) {
    s.want = Some(player);
    if let Some(before) = s.set_on.filter(|o| *o != player) {
        if !s.old.contains(&before) { s.old.push(before); }
        s.set_on = None;
    }
}

/// The set on `player` was confirmed: it is current, and a let-go still
/// pending for it (from before a switch away) is cancelled.
fn confirmed(s: &mut IgnoreHold, player: Guid) {
    s.set_on = Some(player);
    s.old.retain(|o| *o != player);
}

/// Every holder let go: nobody wants it on any body any more.
fn release_holder(s: &mut IgnoreHold, by: u8) {
    s.holders &= !by;
    if s.holders == 0 { s.want = None; }
}

/// Whether the current body is to be let go of now: nobody holds it.
fn current_to_let_go(s: &IgnoreHold) -> Option<Guid> {
    (s.holders == 0).then_some(s.set_on).flatten()
}

// The game is never called with `IGNORE` borrowed: each step reads what to
// do, calls the game, then writes the result back.

/// The pending bodies to try letting go of: not the current body, nor the
/// one being taken back.
fn settle_plan(s: &IgnoreHold) -> Vec<Guid> {
    s.old.iter().copied().filter(|&o| Some(o) != s.set_on && Some(o) != s.want).collect()
}

/// Drops the bodies let go of, and a current body still queued (untouched).
fn settle_apply(s: &mut IgnoreHold, done: &[Guid]) {
    let current = s.set_on;
    s.old.retain(|o| Some(*o) != current && !done.contains(o));
}

/// Tries each pending body once (see [`settle_plan`] and [`settle_apply`]).
fn settle_old(s: &mut IgnoreHold, mut let_go: impl FnMut(Guid) -> bool) {
    let done: Vec<Guid> = settle_plan(s).into_iter().filter(|&o| let_go(o)).collect();
    settle_apply(s, &done);
}

/// Holds police-ignore on `player` for `by`.
pub(crate) fn police_ignore(m: &Mod, player: Guid, by: u8) {
    IGNORE.with_borrow_mut(|s| {
        s.holders |= by;
        take_over(s, player);
    });
    if script::law::set_police_ignore_player(m, player, true).is_some() {
        IGNORE.with_borrow_mut(|s| {
            if s.want == Some(player) { confirmed(s, player); }
        });
    }
    police_ignore_settle(m);
}

/// `by` no longer holds it: let go of once nobody does.
pub(crate) fn police_ignore_release(m: &Mod, by: u8) {
    IGNORE.with_borrow_mut(|s| release_holder(s, by));
    police_ignore_settle(m);
}

/// Lets go of police-ignore on old bodies still holding it, and on the
/// current one once nobody holds it any more.
pub(crate) fn police_ignore_settle(m: &Mod) {
    let (plan, current) = IGNORE.with_borrow(|s| (settle_plan(s), current_to_let_go(s)));
    let done: Vec<Guid> = plan.into_iter().filter(|&o| let_go(m, o)).collect();
    let current_done = current.filter(|&on| let_go(m, on));
    IGNORE.with_borrow_mut(|s| {
        settle_apply(s, &done);
        if current_done.is_some() && current_to_let_go(s) == current_done {
            s.set_on = None;
        }
    });
}

/// Whether a let-go is still to be done (for the retries while offline).
pub(crate) fn police_ignore_pending() -> bool {
    IGNORE.with_borrow(|s| !s.old.is_empty() || current_to_let_go(s).is_some())
}

/// Whether `by` holds police-ignore and it is set on someone.
pub(crate) fn police_ignored_by(by: u8) -> bool {
    IGNORE.with_borrow(|s| s.holders & by != 0 && s.set_on.is_some())
}

#[cfg(test)]
mod ignore_tests {
    use super::{
        IGNORE_BY_CLEAR, IGNORE_BY_NO_COPS, IGNORE_BY_RESET, IgnoreHold, confirmed, current_to_let_go,
        release_holder, settle_old, take_over,
    };
    use larp_mod_api::Guid;

    const A: Guid = Guid { low: 1, high: 0 };
    const B: Guid = Guid { low: 2, high: 0 };

    /// What `police_ignore` does, with the game's answer to the set given.
    fn hold(s: &mut IgnoreHold, player: Guid, by: u8, set_works: bool, let_go_works: bool) {
        s.holders |= by;
        take_over(s, player);
        if set_works { confirmed(s, player); }
        settle_old(s, |_| let_go_works);
    }

    #[test]
    fn a_failed_switchback_keeps_the_old_bodys_record_until_it_is_taken_back() {
        let mut s = IgnoreHold::default();
        hold(&mut s, A, IGNORE_BY_RESET, true, true);
        // To B; letting go of A fails, so A stays pending.
        hold(&mut s, B, IGNORE_BY_RESET, true, false);
        assert_eq!((s.set_on, s.old.as_slice()), (Some(B), &[A][..]));
        // Back to A, but the set on A fails: A's record stays, and it is not
        // let go of while being taken back. B joins the pending ones.
        let mut tried = Vec::new();
        s.holders |= IGNORE_BY_RESET;
        take_over(&mut s, A);
        settle_old(&mut s, |g| { tried.push(g); false });
        assert_eq!(tried, [B], "A is being taken back: never let go of meanwhile");
        assert_eq!(s.set_on, None);
        assert!(s.old.contains(&A) && s.old.contains(&B));
        // The set on A works next time: A is current, its record goes, B is let go of.
        hold(&mut s, A, IGNORE_BY_RESET, true, true);
        assert_eq!((s.set_on, s.old.as_slice()), (Some(A), &[][..]));
    }

    #[test]
    fn a_body_taken_back_while_nobody_wants_it_any_more_is_let_go_of() {
        let mut s = IgnoreHold::default();
        hold(&mut s, A, IGNORE_BY_NO_COPS, true, true);
        hold(&mut s, B, IGNORE_BY_NO_COPS, true, false);
        s.holders |= IGNORE_BY_NO_COPS;
        take_over(&mut s, A); // the set on A fails
        release_holder(&mut s, IGNORE_BY_NO_COPS);
        let mut tried = Vec::new();
        settle_old(&mut s, |g| { tried.push(g); true });
        tried.sort_by_key(|g| g.low);
        assert_eq!(tried, [A, B], "nobody holds it: both are let go of");
        assert!(s.old.is_empty());
    }

    #[test]
    fn the_reset_and_the_clear_overlap_until_both_let_go() {
        let mut s = IgnoreHold::default();
        hold(&mut s, A, IGNORE_BY_CLEAR, true, true);
        hold(&mut s, A, IGNORE_BY_RESET, true, true);
        // The reset takes over and the clear gives up its holder only.
        release_holder(&mut s, IGNORE_BY_CLEAR);
        assert_eq!(current_to_let_go(&s), None, "the reset still holds it");
        release_holder(&mut s, IGNORE_BY_RESET);
        assert_eq!(current_to_let_go(&s), Some(A), "nobody holds it: let go of");
    }

    #[test]
    fn a_body_stays_pending_until_let_go_of_however_many_there_are() {
        let mut s = IgnoreHold::default();
        for n in 1..=20 {
            hold(&mut s, Guid { low: n, high: 0 }, IGNORE_BY_RESET, true, false);
        }
        assert_eq!(s.old.len(), 19, "none dropped while their let-go keeps failing");
        settle_old(&mut s, |g| g.low % 2 == 0);
        assert!(s.old.iter().all(|g| g.low % 2 == 1), "only the ones let go of leave");
    }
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
