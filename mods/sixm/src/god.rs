//! God mode, as the server's `god` resource asks (only for admins, which the
//! server checks): the player's own character can't be hurt.
//!
//! Only protection this set is undone: a character the game had made
//! invincible already is left as the game had it. One whose undoing failed
//! is tried again until it works or the character is gone. Other players'
//! hits, which sixm relays itself, are not applied while it is on. What the
//! resource is told (`state`) is only what the game has done: an off whose
//! undoing still fails is not off yet.
//!
//! Switching it on also heals the player to full health, once: the
//! character in hand then, or the first one there is. A heal that fails is
//! tried again while it stays on; turning it off first calls it off.
//!
//! A resource's `ped.set` (see [`crate::ped_flags`]) is the other way to ask
//! for it: one protection for both, on while either asks.

use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::time::{Duration, Instant};

use larp_mod_api::{Args, Guid, Mod, game, natives as n};

/// The resource that may ask for it.
pub const RESOURCE: &str = "god";
/// How often it is set again on the same character, in case the game
/// cleared it (a cutscene, a mission's own setup).
const REFRESH: Duration = Duration::from_secs(1);

/// Whether the player's character is kept from harm now.
static ON: AtomicBool = AtomicBool::new(false);

/// Whether god mode is on: relayed hits on the player are not applied.
pub fn on() -> bool {
    ON.load(Ordering::Acquire)
}

/// What the game has done: 0 a change is still pending, 1 off, 2 on.
static DONE: AtomicU8 = AtomicU8::new(1);

/// Whether god mode is on as the game has done it: None while a change
/// asked for hasn't been done yet.
pub fn state() -> Option<bool> {
    match DONE.load(Ordering::Acquire) {
        1 => Some(false),
        2 => Some(true),
        _ => None,
    }
}

/// A change was asked for: pending until a tick has done it, so the state
/// of the frame before is never taken for its answer.
pub fn asked() {
    DONE.store(0, Ordering::Release);
}

fn done(state: Option<bool>) {
    DONE.store(state.map_or(0, |on| 1 + on as u8), Ordering::Release);
}

/// What god mode needs of the game.
trait Game {
    /// Whether `ped` can be hurt: None if it could not be read.
    fn hurtable(&mut self, ped: Guid) -> Option<bool>;
    /// Sets it invincible or not: None if the call failed.
    fn set(&mut self, ped: Guid, on: bool) -> Option<()>;
    /// Whether it is still there: None if it could not be read.
    fn exists(&mut self, ped: Guid) -> Option<bool>;
    /// Heals it to full health (nothing for a dead one): None if it failed.
    fn heal(&mut self, ped: Guid) -> Option<()>;
}

/// The character god mode is on.
struct Held {
    ped: Guid,
    /// When it was last set or looked at; None: set it now.
    at: Option<Instant>,
    /// Whether this set it: false while the game kept it from harm itself.
    ours: bool,
}

#[derive(Default)]
pub struct God {
    want: bool,
    /// Whether a resource's `ped.set` asks for it, apart from the `god`
    /// resource: neither undoes what the other still wants.
    also: bool,
    held: Option<Held>,
    /// Characters it was set on whose undoing hasn't worked yet.
    undo: Vec<Guid>,
    /// The `god` resource switched it on: a heal to full health is owed.
    /// Not for `ped.set`, which only keeps a character from harm.
    heal: bool,
}

impl God {
    pub fn want(&mut self, on: bool) {
        // Owed on a switch from off to on, not when on is asked again.
        self.heal = on && (self.heal || !self.want);
        self.want = on;
    }

    pub fn also(&mut self, on: bool) {
        self.also = on;
    }

    /// Whether anything asks for it.
    fn asked(&self) -> bool {
        self.want || self.also
    }

    fn step(&mut self, g: &mut impl Game, ped: Option<Guid>, now: Instant) {
        // The last character is someone else's now, or it is off.
        let want = self.asked();
        if let Some(h) = self
            .held
            .take_if(|h| !want || ped.is_some_and(|p| p != h.ped))
            && h.ours
        {
            self.undo.push(h.ped);
        }
        // A character back before its undo worked: still ours, not undone.
        if want
            && self.held.is_none()
            && let Some(p) = ped
            && let Some(i) = self.undo.iter().position(|&u| u == p)
        {
            self.undo.remove(i);
            self.held = Some(Held {
                ped: p,
                at: None,
                ours: true,
            });
        }
        self.undo
            .retain(|&p| g.exists(p) != Some(false) && g.set(p, false).is_none());
        let (true, Some(ped)) = (want, ped) else {
            return;
        };
        match &mut self.held {
            Some(Held { at: Some(at), .. }) if now.saturating_duration_since(*at) < REFRESH => {}
            Some(h) if h.ours => {
                if g.set(ped, true).is_some() {
                    h.at = Some(now);
                }
            }
            // New, or the game's own protection: whether it can be hurt
            // decides. Unreadable for now: it waits, so it never takes what
            // the game set for its own.
            held => match g.hurtable(ped) {
                Some(false) => {
                    *held = Some(Held {
                        ped,
                        at: Some(now),
                        ours: false,
                    })
                }
                Some(true) => {
                    if g.set(ped, true).is_some() {
                        *held = Some(Held {
                            ped,
                            at: Some(now),
                            ours: true,
                        });
                    }
                }
                None => {}
            },
        }
        if self.heal && g.heal(ped).is_some() {
            self.heal = false;
        }
    }

    /// Whether what is wanted is done: on once the character is set (or
    /// the game protects it), off once every undo has worked or its
    /// character is gone. None until then.
    fn done(&self) -> Option<bool> {
        if self.want {
            self.held
                .as_ref()
                .is_some_and(|h| h.at.is_some())
                .then_some(true)
        } else if self.also {
            // Off for the `god` resource, whatever `ped.set` keeps on: only
            // a character whose undoing is still waiting is not done.
            self.undo.is_empty().then_some(false)
        } else {
            (self.held.is_none() && self.undo.is_empty()).then_some(false)
        }
    }

    pub fn tick(&mut self, m: &Mod) {
        if self.asked() || self.held.is_some() || !self.undo.is_empty() {
            let ped = game::player_ped(m);
            self.step(&mut Live(m), ped, Instant::now());
        }
        let on = self.asked() && self.held.is_some();
        if ON.swap(on, Ordering::AcqRel) != on {
            m.log(&format!("god: {}", if on { "on" } else { "off" }));
        }
        done(self.done());
    }

    /// The resource stopped (or the server is left): off now, and tried
    /// again on later ticks if that failed. What `ped.set` asks stays.
    pub fn clear(&mut self, m: &Mod) {
        self.want = false;
        self.step(&mut Live(m), None, Instant::now());
        ON.store(self.also && self.held.is_some(), Ordering::Release);
        done(self.done());
    }

    /// Every resource is stopped (or the game is unloading): off now,
    /// whoever asked.
    pub fn clear_all(&mut self, m: &Mod) {
        self.also = false;
        self.clear(m);
    }
}

struct Live<'a>(&'a Mod);

impl Game for Live<'_> {
    fn hurtable(&mut self, ped: Guid) -> Option<bool> {
        self.0
            .call(n::_GET_ENTITY_CAN_BE_DAMAGED, &Args::new().guid(ped))
            .map(|r| r.bool())
    }
    fn set(&mut self, ped: Guid, on: bool) -> Option<()> {
        game::set_invincible(self.0, ped, on)
    }
    fn exists(&mut self, ped: Guid) -> Option<bool> {
        crate::world::existence(self.0, ped)
    }
    fn heal(&mut self, ped: Guid) -> Option<()> {
        crate::combat::heal_full(self.0, ped)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{BTreeMap, BTreeSet};

    const A: Guid = Guid { low: 1, high: 2 };
    const B: Guid = Guid { low: 3, high: 4 };

    /// A game of characters: who is invincible, who the game protects
    /// itself, who is gone, and calls that fail for now.
    #[derive(Default)]
    struct Fake {
        invincible: BTreeMap<u64, bool>,
        protected: BTreeSet<u64>,
        gone: BTreeSet<u64>,
        failing: bool,
        unreadable: bool,
        sets: usize,
        /// Characters healed, in order.
        healed: Vec<u64>,
    }

    impl Game for Fake {
        fn hurtable(&mut self, ped: Guid) -> Option<bool> {
            (!self.unreadable).then(|| !self.protected.contains(&ped.low))
        }
        fn set(&mut self, ped: Guid, on: bool) -> Option<()> {
            if self.failing {
                return None;
            }
            self.sets += 1;
            self.invincible.insert(ped.low, on);
            Some(())
        }
        fn exists(&mut self, ped: Guid) -> Option<bool> {
            (!self.failing).then(|| !self.gone.contains(&ped.low))
        }
        fn heal(&mut self, ped: Guid) -> Option<()> {
            (!self.failing).then(|| self.healed.push(ped.low))
        }
    }

    impl Fake {
        fn on(&self, ped: Guid) -> bool {
            self.invincible.get(&ped.low) == Some(&true)
        }
    }

    #[test]
    fn switching_it_on_heals_once() {
        let (mut g, mut game, t) = (God::default(), Fake::default(), Instant::now());
        g.want(true);
        g.step(&mut game, Some(A), t);
        assert_eq!(game.healed, [A.low]);
        // Asked again while on, and the refresh: no more heals.
        g.want(true);
        g.step(&mut game, Some(A), t + REFRESH);
        g.step(&mut game, Some(B), t + REFRESH);
        assert_eq!(game.healed, [A.low]);
        // Off and on again: healed again.
        g.want(false);
        g.step(&mut game, Some(B), t + REFRESH);
        g.want(true);
        g.step(&mut game, Some(B), t + REFRESH);
        assert_eq!(game.healed, [A.low, B.low]);
    }

    #[test]
    fn the_heal_waits_for_a_character_and_retries_a_failure() {
        let (mut g, mut game, t) = (God::default(), Fake::default(), Instant::now());
        g.want(true);
        g.step(&mut game, None, t);
        assert!(game.healed.is_empty(), "no character yet");
        game.failing = true;
        g.step(&mut game, Some(A), t);
        assert!(game.healed.is_empty());
        game.failing = false;
        g.step(&mut game, Some(A), t);
        assert_eq!(game.healed, [A.low], "tried again once it can be");
        // Off before a heal worked: it is not owed any more.
        g.want(false);
        g.step(&mut game, Some(A), t);
        game.failing = true;
        g.want(true);
        g.step(&mut game, Some(A), t);
        g.want(false);
        game.failing = false;
        g.step(&mut game, Some(A), t);
        assert_eq!(game.healed, [A.low]);
    }

    #[test]
    fn ped_set_alone_heals_nothing() {
        let (mut g, mut game, t) = (God::default(), Fake::default(), Instant::now());
        g.also(true);
        g.step(&mut game, Some(A), t);
        assert!(game.on(A));
        assert!(game.healed.is_empty());
    }

    #[test]
    fn it_is_set_on_the_players_character_and_undone_when_off() {
        let (mut g, mut game, t) = (God::default(), Fake::default(), Instant::now());
        g.step(&mut game, Some(A), t);
        assert_eq!(game.sets, 0, "nothing until asked");
        g.want(true);
        g.step(&mut game, Some(A), t);
        assert!(game.on(A));
        g.step(&mut game, Some(A), t + Duration::from_millis(500));
        assert_eq!(game.sets, 1);
        game.invincible.insert(A.low, false);
        g.step(&mut game, Some(A), t + REFRESH);
        assert!(game.on(A), "set again in case the game cleared it");
        g.want(false);
        g.step(&mut game, Some(A), t + REFRESH);
        assert!(!game.on(A));
        let sets = game.sets;
        g.step(&mut game, Some(A), t + REFRESH * 2);
        assert_eq!(game.sets, sets, "undone once");
    }

    #[test]
    fn a_new_character_gets_it_and_the_last_one_loses_it() {
        let (mut g, mut game, t) = (God::default(), Fake::default(), Instant::now());
        g.want(true);
        g.step(&mut game, Some(A), t);
        g.step(&mut game, None, t);
        assert!(game.on(A), "no character for now: it stays");
        g.step(&mut game, Some(B), t);
        assert!(!game.on(A) && game.on(B));
        g.want(false);
        g.step(&mut game, None, t);
        assert!(!game.on(B), "off even with no character in view");
    }

    #[test]
    fn a_failed_undo_is_tried_again_until_it_works_or_the_character_is_gone() {
        let (mut g, mut game, t) = (God::default(), Fake::default(), Instant::now());
        g.want(true);
        g.step(&mut game, Some(A), t);
        // A switch while the game's calls fail: A is not forgotten.
        game.failing = true;
        g.step(&mut game, Some(B), t);
        assert!(game.on(A) && !game.on(B));
        game.failing = false;
        g.step(&mut game, Some(B), t);
        assert!(!game.on(A) && game.on(B));
        // Off while failing, then B is gone: nothing more is asked of it.
        game.failing = true;
        g.want(false);
        g.step(&mut game, Some(B), t);
        assert!(game.on(B));
        assert_eq!(g.done(), None, "not off while its undo fails");
        game.failing = false;
        game.gone.insert(B.low);
        let sets = game.sets;
        g.step(&mut game, None, t);
        assert_eq!(game.sets, sets);
        assert!(g.undo.is_empty());
        assert_eq!(g.done(), Some(false), "gone: off");
    }

    #[test]
    fn it_says_done_only_once_the_game_did_it() {
        let (mut g, mut game, t) = (God::default(), Fake::default(), Instant::now());
        assert_eq!(g.done(), Some(false));
        // On while the game's calls fail: not on until a retry works.
        game.failing = true;
        g.want(true);
        for _ in 0..3 {
            g.step(&mut game, Some(A), t);
            assert_eq!(g.done(), None);
        }
        game.failing = false;
        g.step(&mut game, Some(A), t);
        assert_eq!(g.done(), Some(true));
        // Off while failing: still on in the game, so not off.
        game.failing = true;
        g.want(false);
        for later in [t, t + REFRESH, t + REFRESH * 2] {
            g.step(&mut game, Some(A), later);
            assert!(game.on(A));
            assert_eq!(g.done(), None);
        }
        game.failing = false;
        g.step(&mut game, Some(A), t + REFRESH * 2);
        assert!(!game.on(A));
        assert_eq!(g.done(), Some(false));
        // Back on, a switch while failing, then back to A: its undo is
        // called off, but it isn't on until it is set again.
        g.want(true);
        g.step(&mut game, Some(A), t);
        game.failing = true;
        g.step(&mut game, Some(B), t);
        g.step(&mut game, Some(A), t);
        game.invincible.insert(A.low, false);
        assert_eq!(g.done(), None);
        game.failing = false;
        g.step(&mut game, Some(A), t);
        assert!(game.on(A));
        assert_eq!(g.done(), Some(true));
    }

    #[test]
    fn protection_the_game_gave_is_left_as_it_was() {
        let (mut g, mut game, t) = (God::default(), Fake::default(), Instant::now());
        game.protected.insert(A.low);
        g.want(true);
        g.step(&mut game, Some(A), t);
        assert_eq!(game.sets, 0, "already kept from harm by the game");
        g.want(false);
        g.step(&mut game, Some(A), t);
        assert_eq!(game.sets, 0, "and not undone");
        // The game's protection ends while god mode is on: it takes over.
        g.want(true);
        g.step(&mut game, Some(A), t);
        game.protected.clear();
        g.step(&mut game, Some(A), t + REFRESH);
        assert!(game.on(A));
        g.want(false);
        g.step(&mut game, Some(A), t + REFRESH);
        assert!(!game.on(A));
    }

    #[test]
    fn an_unreadable_character_waits_until_the_game_can_say() {
        let mut game = Fake {
            unreadable: true,
            ..Fake::default()
        };
        let (mut g, t) = (God::default(), Instant::now());
        g.want(true);
        g.step(&mut game, Some(A), t);
        assert_eq!(game.sets, 0, "not taken while it can't be read");
        game.unreadable = false;
        g.step(&mut game, Some(A), t);
        assert!(game.on(A));
        // Protected by the game but unreadable at first: never taken.
        let mut game = Fake {
            unreadable: true,
            ..Fake::default()
        };
        game.protected.insert(B.low);
        let mut g = God::default();
        g.want(true);
        g.step(&mut game, Some(B), t);
        game.unreadable = false;
        g.step(&mut game, Some(B), t);
        g.want(false);
        g.step(&mut game, Some(B), t);
        assert_eq!(game.sets, 0);
    }

    #[test]
    fn it_is_on_while_either_the_god_resource_or_a_ped_set_asks() {
        let (mut g, mut game, t) = (God::default(), Fake::default(), Instant::now());
        g.also(true);
        g.step(&mut game, Some(A), t);
        assert!(game.on(A), "ped.set alone asks for it");
        assert_eq!(g.done(), Some(false), "the god resource's own is off");
        // The god resource asks and then gives it back: ped.set keeps it.
        g.want(true);
        g.step(&mut game, Some(A), t);
        assert_eq!(g.done(), Some(true));
        g.want(false);
        g.step(&mut game, Some(A), t + REFRESH);
        assert!(game.on(A), "not undone while ped.set still asks");
        assert_eq!(g.done(), Some(false));
        // ped.set gives it back while the god resource asks: still on.
        g.want(true);
        g.also(false);
        g.step(&mut game, Some(A), t + REFRESH * 2);
        assert!(game.on(A));
        g.want(false);
        g.step(&mut game, Some(A), t + REFRESH * 2);
        assert!(!game.on(A), "undone once nothing asks");
        assert_eq!(g.done(), Some(false));
    }

    #[test]
    fn a_ped_set_that_stops_is_undone_but_the_games_own_protection_is_not() {
        let (mut g, mut game, t) = (God::default(), Fake::default(), Instant::now());
        g.also(true);
        g.step(&mut game, Some(A), t);
        g.also(false);
        g.step(&mut game, Some(A), t);
        assert!(!game.on(A), "nobody stays unkillable");
        game.protected.insert(B.low);
        g.also(true);
        g.step(&mut game, Some(B), t);
        g.also(false);
        let sets = game.sets;
        g.step(&mut game, Some(B), t);
        assert_eq!(game.sets, sets, "the game's own protection is left");
    }

    #[test]
    fn a_character_back_before_its_undo_worked_keeps_it() {
        let (mut g, mut game, t) = (God::default(), Fake::default(), Instant::now());
        g.want(true);
        g.step(&mut game, Some(A), t);
        game.failing = true;
        g.step(&mut game, Some(B), t);
        // Back to A while its undo is still waiting: the undo is called off.
        g.step(&mut game, Some(A), t);
        game.failing = false;
        // Read as protected now (ours): still taken as ours, not the game's.
        game.protected.insert(A.low);
        for later in [t, t + REFRESH, t + REFRESH * 2] {
            g.step(&mut game, Some(A), later);
            assert!(game.on(A));
        }
        assert!(!game.on(B), "B's undo went ahead");
        g.want(false);
        g.step(&mut game, Some(A), t + REFRESH * 2);
        assert!(!game.on(A), "and A is undone when off");
    }
}
