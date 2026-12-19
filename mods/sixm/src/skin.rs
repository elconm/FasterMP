//! Playing as another ped (`skin.set` in a server's client script; the `peds`
//! resource is the menu for it).
//!
//! The game's own model change does nothing here (checked live), so as mod
//! menus do: a ped of the model is made where we stand and the player is moved
//! into it. Our own character is hidden where it was, to come back to. The
//! others see the new model: a player's state carries it.

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use larp_mod_api::{Args, Guid, Mod, Vector3, game, natives as n};

use larp_mod_api::script::{entity, ped};

use crate::{npcs, objects, puppets, world};

/// `CHANGE_PLAYER_PED(player, ped, p2, p3, p4)`; checked live.
const CHANGE_PLAYER_PED: u64 = 0x0AB7_68C9_0340_657C;
/// A model not in, or a ped not made, after this long is given up on.
const WAIT: Duration = Duration::from_secs(10);
const FIND_RADIUS: f32 = 3.0;

#[derive(Clone, Copy)]
enum Ask {
    /// A model, and the preset key of its look (the game picks one at random without).
    Become(u64, Option<u32>),
    Back,
}

struct Pending {
    model: u64,
    preset: Option<u32>,
    since: Instant,
    /// Where the ped was asked for, and who stood nearest before.
    made: Option<(Vector3, Option<Guid>)>,
}

struct State {
    asked: Option<Ask>,
    pending: Option<Pending>,
    active: Option<Skin>,
    /// When the last change was done: a run of quick ones froze the game for 20 s
    /// and then crashed it (2026-12-09, four changes in 14 s).
    last: Option<Instant>,
}

#[derive(Clone, Copy)]
struct Skin {
    own: Guid,
    borrowed: Guid,
    model: u64,
    style: Option<i32>,
    checked: Instant,
    /// The last check saw us in our own character, in ordinary play.
    home: bool,
}

impl Skin {
    fn matches(&self, player: Guid, model: Option<u64>) -> bool {
        player != self.own && model == Some(self.model)
    }

    /// Whether we are home for good: in our own character at two checks one
    /// after the other, both in ordinary play. Around a death, a loading
    /// screen or a scene the game may put us there for a moment only.
    fn settled(&mut self, at_home: bool, calm: bool) -> bool {
        let before = self.home;
        self.home = at_home && calm;
        before && self.home
    }

    /// Whether `now` is the character we left our own for. The very ped we
    /// made is, even when its model cannot be read: our own must not stay
    /// hidden for that.
    fn may_leave(&self, now: Guid, model: impl FnOnce() -> Option<u64>) -> bool {
        now == self.borrowed || self.matches(now, model())
    }
}

/// The least time between two changes.
const BETWEEN: Duration = Duration::from_secs(8);

static STATE: Mutex<State> = Mutex::new(State { asked: None, pending: None, active: None, last: None });

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Done at the next [`tick`] (a script asks while the connection is locked).
pub fn become_model(model: u64, preset: Option<u32>) {
    state().asked = Some(Ask::Become(model, preset));
}

pub fn back() {
    state().asked = Some(Ask::Back);
}

/// Whether a change of the model we play as is asked for or under way.
pub(crate) fn changing() -> bool {
    let s = state();
    s.asked.is_some() || s.pending.is_some()
}

/// The model we play as; `None` as ourselves.
pub fn current() -> Option<u64> {
    state().active.map(|s| s.model)
}

/// The preset key of the look we play in: `Some(None)` when the ped has
/// none (our own character), `None` when it can't be read on this build.
pub fn preset(m: &Mod) -> Option<Option<u32>> {
    crate::outfit::preset_of(game::player_ped(m)?)
}

/// Our hidden character is not one of the crowd, nor a puppet's; nor are the
/// hidden peds looks are made with.
pub fn is_own(g: Guid) -> bool {
    state().active.is_some_and(|s| s.own == g) || crate::tailor::is_helper(g)
}

/// Whether `g` is our own character, hidden here (unseen, no collision,
/// held still) while we play another. Not once we are in it again, even
/// before the skin is tidied up: then it is shown and moves as ever.
pub fn hides(m: &Mod, g: Guid) -> bool {
    is_own(g) && game::player_ped(m) != Some(g)
}

fn living(m: &Mod, g: Guid) -> bool {
    world::exists(m, g) && entity::is_entity_a_ped(m, g) == Some(true)
        && ped::is_ped_dead_or_dying(m, g, 1) == Some(false)
}

// Style is a hash, not a positive rank. Keep the sign bit.
fn style(m: &Mod, g: Guid) -> Option<i32> {
    ped::get_ped_brawling_style(m, g).filter(|&v| v != 0)
}

// A failed source read is not a failed swap. Only retry against the
// original GUID, never a borrowed ped (even on human -> animal -> human).
fn source(previous: Option<Skin>, player: Guid, read: impl FnOnce(Guid) -> Option<i32>) -> (Guid, Option<i32>) {
    let own = previous.map_or(player, |s| s.own);
    let wanted = previous.and_then(|s| s.style).or_else(|| read(own).filter(|&v| v != 0));
    (own, wanted)
}

// Retire exactly the displaced skin, independently of any style result.
// A same-model replacement from elsewhere is not ours to delete.
fn retire(previous: Option<Skin>, player: Guid, hide: impl FnOnce(Guid), delete: impl FnOnce(Guid)) {
    if previous.is_none() {
        hide(player);
    } else if previous.is_some_and(|s| s.borrowed == player) {
        hide(player);
        delete(player);
    }
}

/// `health` out of `was` as the same share of `most`, at least 1 (the
/// player is alive); `health` as it is when `was` is unknown.
fn carried(health: i32, was: Option<i32>, most: i32) -> i32 {
    let share = was.filter(|&w| w > 0).map_or(i64::from(health), |w| {
        i64::from(health) * i64::from(most) / i64::from(w)
    });
    share.clamp(1, i64::from(most)) as i32
}

fn own_style(m: &Mod, g: Guid) -> Option<i32> {
    if living(m, g) && ped::is_ped_human(m, g) == Some(true) { style(m, g) } else { None }
}

// The story character's style for this model's sex (`moves`), the one the
// copy in other games gets too; our own character's when that's unknown (sex
// unread, or not human).
fn style_for(human: Option<bool>, model: Option<i32>, own: Option<i32>) -> Option<i32> {
    if human == Some(true) { model.or(own) } else { own }
}

// None: no event (animal, or ordinary successful maintenance).
fn verify(human: Option<bool>, wanted: Option<i32>, initial: bool,
    mut read: impl FnMut() -> Option<i32>, write: impl FnOnce(i32) -> bool) -> Option<bool>
{
    if human == Some(false) { return None; }
    let (Some(true), Some(wanted)) = (human, wanted) else { return initial.then_some(false) };
    let Some(current) = read() else { return initial.then_some(false) };
    if current == wanted { return initial.then_some(true); }
    Some(write(wanted) && read() == Some(wanted))
}

fn apply_style(m: &Mod, g: Guid, wanted: Option<i32>, initial: bool) {
    let human = if game::player_ped(m) == Some(g) && living(m, g) { ped::is_ped_human(m, g) } else { None };
    // Aiming and the first move need the personalities too: once a second,
    // as a respawn can put the model's back. The writers skip a value already set.
    if human == Some(true) && !crate::moves::apply_player(m, g) && initial {
        crate::stats::event("ev=skin_moves failed".into());
    }
    let wanted = style_for(human, crate::moves::brawl(m, g), wanted);
    if let Some(ok) = verify(human, wanted, initial, || style(m, g), |v| ped::set_ped_brawling_style(m, g, v).is_some()) {
        crate::stats::event(if ok { "ev=skin_style ok" } else { "ev=skin_style failed" }.into());
    }
}

// Respawn can reset the style without changing the handle. A replacement
// with the same model can receive style but is never ours to delete.
fn maintain(m: &Mod) {
    let skin = {
        let mut s = state();
        let Some(active) = &mut s.active else { return };
        if active.checked.elapsed() < Duration::from_secs(1) { return; }
        active.checked = Instant::now();
        *active
    };
    let Some(g) = game::player_ped(m) else {
        // Nobody to ask about (a loading screen): not two checks in a row.
        if let Some(active) = &mut state().active { active.settled(false, false); }
        return;
    };
    let calm = g == skin.own && in_play(m, g);
    if state().active.as_mut().is_some_and(|s| s.settled(g == skin.own, calm)) {
        came_home(m, skin);
    } else if g != skin.own && living(m, g) && skin.matches(g, world::model_of(m, g)) {
        let (_, wanted) = source(Some(skin), g, |own| own_style(m, own));
        if wanted != skin.style {
            let mut s = state();
            if let Some(active) = &mut s.active && active.checked == skin.checked {
                active.style = wanted;
            }
        }
        apply_style(m, g, wanted, false);
    }
}

fn shown(m: &Mod, ped: Guid, on: bool) {
    m.call(n::SET_ENTITY_VISIBLE, &Args::new().guid(ped).bool(on).bool(false));
    m.call(n::SET_ENTITY_COLLISION, &Args::new().guid(ped).bool(on).bool(on));
    m.call(n::FREEZE_ENTITY_POSITION, &Args::new().guid(ped).bool(!on));
}

fn take(m: &Mod, ped: Guid) -> bool {
    m.call(CHANGE_PLAYER_PED, &Args::new().int(0).guid(ped).bool(true).bool(false).bool(false));
    game::player_ped(m) == Some(ped)
}

/// Moves the player into `ped` where `from` stands.
fn move_into(m: &Mod, from: Guid, ped: Guid) -> bool {
    let at = game::coords(m, from);
    let heading = world::heading(m, from);
    shown(m, ped, true);
    if !take(m, ped) {
        return false;
    }
    if let (Some(at), Some(h)) = (at, heading) {
        world::set_coords(m, ped, at);
        world::set_heading(m, ped, h);
    }
    true
}

/// Alive, the picture there and the game's own camera on: no death, loading
/// screen or scene that still has its own plans for the character.
fn in_play(m: &Mod, player: Guid) -> bool {
    ped::is_ped_dead_or_dying(m, player, 1) == Some(false)
        && world::screen_faded_in(m)
        && m.call(n::IS_GAMEPLAY_CAM_RENDERING, &Args::new()).is_some_and(|r| r.bool())
}

/// The game put us back into our own character by itself: it is shown and
/// moves again, and the ped we played goes.
fn came_home(m: &Mod, skin: Skin) {
    shown(m, skin.own, true);
    // Keep the old skin for maintain to retry after protection::tick.
    if crate::protection::pending_for(skin.borrowed) { return; }
    state().active = None;
    if world::exists(m, skin.borrowed) {
        shown(m, skin.borrowed, false);
        world::delete(m, skin.borrowed, false);
    }
}

/// Back into our own character; the ped we played goes.
fn restore(m: &Mod, unloading: bool) {
    let Some(skin) = state().active else { return };
    let own = skin.own;
    let Some(now) = game::player_ped(m) else { return };
    if now == own {
        // Otherwise `maintain` does it once play goes on.
        if in_play(m, own) { came_home(m, skin); }
        return;
    }
    if world::existence(m, own) == Some(false) {
        state().active = None;
        return;
    }
    if !world::exists(m, own) { return; }
    if !skin.may_leave(now, || world::model_of(m, now)) { return; }
    if !crate::protection::drain(m) && !unloading {
        state().asked = Some(Ask::Back);
        return;
    }
    if move_into(m, now, own) {
        state().active = None;
        if skin.borrowed != now { return; }
        shown(m, now, false);
        world::delete(m, now, false);
    } else {
        shown(m, own, false);
        crate::ui::notify(&m, "could not switch back", 4000);
    }
}

/// Back to ourselves at once (the mod is going).
pub fn stop(m: &Mod) {
    state().asked = None;
    state().pending = None;
    let skin = state().active;
    if let Some(skin) = skin && game::player_ped(m) == Some(skin.own) {
        // No later check comes: the mod is going.
        came_home(m, skin);
        return;
    }
    restore(m, true);
}

/// Moves an asked change on.
pub fn tick(m: &Mod) {
    maintain(m);
    let asked = state().asked.take();
    match asked {
        Some(Ask::Back) => {
            state().pending = None;
            restore(m, false);
        }
        Some(Ask::Become(model, preset)) => {
            if state().last.is_some_and(|at| at.elapsed() < BETWEEN) {
                crate::ui::notify(&m, "wait a few seconds between ped changes", 3000);
                crate::stats::event("ev=skin_too_fast".into());
            } else if world::model_valid(m, model) {
                state().pending = Some(Pending { model, preset, since: Instant::now(), made: None });
            } else {
                crate::ui::notify(&m, "the game has no such ped", 4000);
            }
        }
        None => {}
    }
    let Some(mut p) = state().pending.take() else { return };
    let Some(player) = game::player_ped(m) else { return };
    if p.since.elapsed() > WAIT {
        crate::ui::notify(&m, "that ped did not appear", 4000);
        return;
    }
    // Not in a car: the new ped would be left outside it.
    if game::in_any_vehicle(m, player).unwrap_or(true) || world::is_dead(m, player) {
        crate::ui::notify(&m, "get on your feet first", 4000);
        return;
    }
    match p.made {
        None => {
            if world::load_model(m, p.model)
                && let Some((mut at, heading)) = world::ahead_of(m, player, 1.0)
            {
                at.z += 0.5;
                let before = world::closest_ped(m, at, FIND_RADIUS);
                // A preset that isn't one of this model's is left out: a look at random, as before.
                if world::request_ped_with_preset(m, p.model, at, heading, p.preset).0 {
                    p.made = Some((at, before));
                }
            }
        }
        Some((at, before)) => {
            let new = world::closest_ped(m, at, FIND_RADIUS).filter(|&g| {
                Some(g) != before && g != player && !is_own(g)
                    && !puppets::is_puppet(g) && !objects::is_object(g) && !npcs::is_shared(g)
                    && world::model_of(m, g) == Some(p.model)
            });
            if let Some(ped) = new {
                if !crate::protection::drain(m) {
                    state().pending = Some(p);
                    return;
                }
                // Home again a moment ago and not yet tidied up: the old
                // borrowed ped must not stay behind.
                let home = state().active.filter(|s| s.own == player);
                if let Some(old) = home { came_home(m, old); }
                let previous = state().active;
                let (own, wanted) = source(previous, player, |g| own_style(m, g));
                m.call(n::SET_ENTITY_AS_MISSION_ENTITY, &Args::new().guid(ped).bool(true).bool(true));
                let health = world::health(m, player);
                let was = world::max_health(m, player);
                // Our own character's: a borrowed ped made before may hold less.
                let most = world::max_health(m, own).filter(|&h| h > 0);
                if !move_into(m, player, ped) {
                    if game::player_ped(m) == Some(player) { world::delete(m, ped, false); }
                    crate::ui::notify(&m, "the game did not switch", 4000);
                    return;
                }
                // A made ped holds very little (10): ours first, or the health
                // is capped at its own. The same natives as health.set's cap
                // (with GET/SET_PED_MAX_HEALTH it stayed at about 10 in the game).
                if let Some(most) = most {
                    world::set_max_health(m, ped, most);
                }
                if let Some(h) = health {
                    world::set_health(m, ped, most.map_or(h, |most| carried(h, was, most)));
                }
                {
                    let mut s = state();
                    let checked = Instant::now();
                    s.active = Some(Skin {
                        own,
                        borrowed: ped, model: p.model, style: wanted, checked, home: false,
                    });
                    s.last = Some(checked);
                }
                retire(previous, player, |g| shown(m, g, false), |g| { world::delete(m, g, false); });
                crate::stats::event("ev=skin_changed".into());
                // Finish the swap even on native failure. A second rapid
                // CHANGE_PLAYER_PED is unsafe; maintain retries in place.
                apply_style(m, ped, wanted, true);
                m.log(&format!(
                    "skin: now {:x} ({ped}), health {:?} of {:?}",
                    p.model,
                    world::health(m, ped),
                    world::max_health(m, ped)
                ));
                return;
            }
        }
    }
    state().pending = Some(p);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn carried_health_keeps_its_share_of_the_new_maximum() {
        assert_eq!(carried(170, Some(170), 170), 170);
        assert_eq!(carried(7, Some(10), 170), 119);
        assert_eq!(carried(85, None, 170), 85);
        assert_eq!(carried(500, None, 170), 170);
        assert_eq!(carried(1, Some(1000), 170), 1);
        assert_eq!(carried(50, Some(0), 170), 50);
    }

    #[test]
    fn same_model_respawn_can_receive_style_but_is_not_our_borrowed_ped() {
        let own = Guid { low: 1, high: 0 };
        let borrowed = Guid { low: 2, high: 0 };
        let new = Guid { low: 2, high: 1 };
        let skin = Skin { own, borrowed, model: 3, style: Some(4), checked: Instant::now(), home: false };
        assert!(skin.matches(new, Some(3)));
        assert_ne!(skin.borrowed, new);
        assert!(!skin.matches(own, Some(3)));
        assert!(!skin.matches(borrowed, None));
        assert!(!skin.matches(new, Some(5)));
        // The way back: our own ped always, another only with its model.
        assert!(skin.may_leave(borrowed, || None));
        assert!(skin.may_leave(new, || Some(3)));
        assert!(!skin.may_leave(new, || None) && !skin.may_leave(new, || Some(5)));
    }

    #[test]
    fn home_only_after_two_calm_checks_in_a_row() {
        let g = |low| Guid { low, high: 0 };
        let mut s = Skin { own: g(1), borrowed: g(2), model: 3, style: None, checked: Instant::now(), home: false };
        // A moment at home, then back in the borrowed one.
        assert!(!s.settled(true, true) && !s.settled(false, false));
        // Dead or loading between.
        assert!(!s.settled(true, true) && !s.settled(true, false) && !s.settled(true, true));
        assert!(s.settled(true, true));
        // No player at all for a check, as on a loading screen.
        assert!(!s.settled(false, false) && !s.settled(true, true) && s.settled(true, true));
    }

    #[test]
    fn missing_style_keeps_the_swap_and_retries_only_the_original() {
        let own = Guid { low: 1, high: 0 };
        let borrowed = Guid { low: 2, high: 0 };
        let (original, style) = source(None, own, |_| Some(0));
        assert_eq!((original, style), (own, None));
        let mut skin = Skin { own, borrowed, model: 3, style, checked: Instant::now(), home: false };
        assert_eq!(verify(Some(true), style, true, || panic!(), |_| panic!()), Some(false));
        let wanted = 0x802c604du32 as i32;
        skin.style = source(Some(skin), borrowed, |g| { assert_eq!(g, own); Some(wanted) }).1;
        assert_eq!(source(Some(skin), borrowed, |_| panic!()), (own, Some(wanted)));
    }

    #[test]
    fn exactly_one_retirement_with_or_without_style() {
        let own = Guid { low: 1, high: 0 };
        let borrowed = Guid { low: 2, high: 0 };
        let fresh = Guid { low: 2, high: 1 };
        for style in [None, Some(9)] {
            let skin = Skin { own, borrowed, model: 3, style, checked: Instant::now(), home: false };
            let mut hidden = Vec::new();
            let mut deleted = Vec::new();
            retire(None, own, |g| hidden.push(g), |_| panic!());
            retire(Some(skin), borrowed, |g| hidden.push(g), |g| deleted.push(g));
            retire(Some(skin), fresh, |_| panic!(), |_| panic!());
            assert_eq!(hidden, [own, borrowed]);
            assert_eq!(deleted, [borrowed]);
        }
    }

    #[test]
    fn an_unread_sex_keeps_our_own_style() {
        use crate::moves::{JASON, LUCIA, pick};
        let own = Some(0x1234);
        let model = |male| pick(Some(true), male).map(|m| m.brawl as i32);
        assert_eq!(style_for(Some(true), model(Some(true)), own), Some(JASON.brawl as i32));
        assert_eq!(style_for(Some(true), model(Some(false)), own), Some(LUCIA.brawl as i32));
        // Sex unread: no story style, so our own, never a guess.
        assert_eq!(style_for(Some(true), model(None), own), own);
        assert_eq!(style_for(None, Some(JASON.brawl as i32), own), own);
    }

    #[test]
    fn verify_once_and_never_write_to_animals_or_unknown_types() {
        let mut reads = [Some(9), Some(4)].into_iter();
        assert_eq!(verify(Some(true), Some(4), true, || reads.next().unwrap(), |v| v == 4), Some(true));
        assert_eq!(verify(Some(true), Some(4), false, || Some(4), |_| panic!()), None);
        assert_eq!(verify(Some(true), Some(4), true, || Some(9), |_| true), Some(false));
        assert_eq!(verify(Some(true), Some(4), true, || None, |_| panic!()), Some(false));
        assert_eq!(verify(None, Some(4), true, || panic!(), |_| panic!()), Some(false));
        assert_eq!(verify(Some(false), Some(4), true, || panic!(), |_| panic!()), None);
    }
}
