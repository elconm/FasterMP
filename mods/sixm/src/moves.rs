//! Fighting and aiming as another character.
//!
//! After the player becomes another model (a police officer, say), the
//! character can't punch, and the gun stops following the camera after about
//! half a turn. The model brings its own brawling style, personality and
//! interaction personality, and the story characters' values are what the
//! player's moves need. The brawling style fixes punching (Jason's for a male
//! model, Lucia's otherwise, the same in every game), the personality fixes
//! aiming, and the interaction personality fixes the first move.
//!
//! Ideas and numbers from SixMP's research notes (sixmp.online, "other models'
//! moves", CC BY 4.0, title 1.0.2.1); no code from there. The writer below was
//! checked in our own database.
use std::sync::LazyLock;
use std::time::{Duration, Instant};

use larp_mod_api::script::ped;
use larp_mod_api::{Guid, Mod};

/// A copy whose moves didn't go on (its sex unread yet, a setter refused) is
/// tried again this often, up to [`COPY_TRIES`] times.
pub(crate) const COPY_EVERY: Duration = Duration::from_secs(1);
pub(crate) const COPY_TRIES: u8 = 30;

/// Whether another player's copy has its moves, tried until they go on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct CopyMoves {
    ped: Option<Guid>,
    done: bool,
    tries: u8,
    last: Option<Instant>,
}

impl CopyMoves {
    /// Whether to try `ped` now. A new ped (the copy was made again) starts over.
    pub(crate) fn due(&mut self, ped: Guid, now: Instant) -> bool {
        if self.ped != Some(ped) {
            *self = Self { ped: Some(ped), ..Self::default() };
        }
        !self.done && self.tries < COPY_TRIES && self.last.is_none_or(|at| now.saturating_duration_since(at) >= COPY_EVERY)
    }

    pub(crate) fn tried(&mut self, on: bool, now: Instant) {
        self.tries = self.tries.saturating_add(1);
        self.last = Some(now);
        self.done = on;
    }
}

/// One story character's moves (hashes).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Moves {
    pub personality: u32,
    pub brawl: u32,
    /// `None` where only the personality is known to matter.
    pub interaction: Option<u32>,
}

/// Lucia (player_story000_00).
pub(crate) const LUCIA: Moves = Moves { personality: 0xD058_819F, brawl: 0x1F1B_EC15, interaction: Some(0x48C5_8E62) };
/// Jason (player_story000_01).
pub(crate) const JASON: Moves = Moves { personality: 0x072B_3FF4, brawl: 0x080B_4E9B, interaction: None };

/// Jason's for a male, Lucia's for a female. Animals keep their own, and so
/// does a ped whose sex can't be read: a guess could give the player and
/// their copy different styles, and the player's own style is the fallback
/// (`skin`). The player is asked again every second.
pub(crate) fn pick(human: Option<bool>, male: Option<bool>) -> Option<Moves> {
    match (human?, male?) {
        (false, _) => None,
        (true, true) => Some(JASON),
        (true, false) => Some(LUCIA),
    }
}

fn of(m: &Mod, g: Guid) -> Option<Moves> {
    pick(ped::is_ped_human(m, g), ped::is_ped_male(m, g))
}

/// The brawling style a human ped of this model gets, on both sides: the
/// player's own (`skin`) and their copy in other games (`apply_copy`), so the
/// two never differ.
pub(crate) fn brawl(m: &Mod, g: Guid) -> Option<i32> {
    of(m, g).map(|moves| moves.brawl as i32)
}

/// Leave the player's native-guarded brawl and interaction behaviour alone
/// when an owner opts out of the build-pinned personality writer.
static PLAYER_PERSONALITY_OFF: LazyLock<bool> = LazyLock::new(|| {
    std::env::var("SIXM_NO_PLAYER_PERSONALITY").as_deref() == Ok("1")
});

fn player_personalities(
    moves: Moves,
    internal_off: bool,
    write: impl FnOnce(u32) -> bool,
    interaction: impl FnOnce(u32) -> bool,
) -> bool {
    let personality = internal_off || write(moves.personality);
    let interaction = moves.interaction.is_none_or(interaction);
    personality && interaction
}

/// The player's own ped. Finding from SixMP's research (Kane & Kai, CC BY
/// 4.0): other-models-moves.md. The player-only personality path uses the
/// byte- and slot-checked internal writer; brawl is handled by `skin`.
pub(crate) fn apply_player(m: &Mod, g: Guid) -> bool {
    let Some(moves) = of(m, g) else { return false };
    player_personalities(
        moves, *PLAYER_PERSONALITY_OFF,
        |p| crate::outfit::set_player_personality(g, p).is_some(),
        |i| ped::set_ped_interaction_personality(m, g, i as i32).is_some(),
    )
}

/// Another player's copy: an ordinary ped here, so the natives take it.
/// True only when the moves went on: its sex read, and every setter called.
pub(crate) fn apply_copy(m: &Mod, g: Guid) -> bool {
    let Some(moves) = of(m, g) else { return false };
    let personality = ped::set_ped_personality(m, g, moves.personality as i32).is_some();
    let brawl = ped::set_ped_brawling_style(m, g, moves.brawl as i32).is_some();
    let interaction = moves.interaction.is_none_or(|i| ped::set_ped_interaction_personality(m, g, i as i32).is_some());
    personality && brawl && interaction
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn player_writer_opt_out_keeps_interaction_and_normal_errors() {
        assert!(player_personalities(
            LUCIA, true,
            |_| panic!("must not enter the internal writer"),
            |i| Some(i) == LUCIA.interaction,
        ));
        assert!(!player_personalities(LUCIA, true, |_| panic!("writer called"), |_| false));
        assert!(!player_personalities(LUCIA, false, |p| {
            assert_eq!(p, LUCIA.personality);
            false
        }, |_| true));
        assert!(player_personalities(
            JASON, false,
            |p| p == JASON.personality,
            |_| panic!("no interaction override for this model"),
        ));
    }

    #[test]
    fn a_copy_is_tried_again_until_its_moves_go_on() {
        let (a, b) = (Guid { low: 1, high: 1 }, Guid { low: 2, high: 1 });
        let t = Instant::now();
        let mut c = CopyMoves::default();
        // First look: sex unread, nothing went on.
        assert!(c.due(a, t));
        c.tried(pick(Some(true), None).is_some(), t);
        assert!(!c.due(a, t + Duration::from_millis(500)), "not before a second");
        // A second later it reads: they go on, and it stops.
        assert!(c.due(a, t + COPY_EVERY));
        c.tried(pick(Some(true), Some(true)).is_some(), t + COPY_EVERY);
        assert!(!c.due(a, t + COPY_EVERY * 5));
        // The copy made again: a new ped starts over.
        assert!(c.due(b, t + COPY_EVERY * 5));
        // Never reads: it gives up after COPY_TRIES.
        let mut c = CopyMoves::default();
        let mut tries = 0;
        for s in 0..100u32 {
            let now = t + COPY_EVERY * s;
            if c.due(a, now) { c.tried(false, now); tries += 1; }
        }
        assert_eq!(tries, COPY_TRIES as u32);
    }

    #[test]
    fn men_get_jasons_women_lucias_animals_and_unread_nothing() {
        assert_eq!(pick(Some(true), Some(true)), Some(JASON));
        assert_eq!(pick(Some(true), Some(false)), Some(LUCIA));
        // An unread sex is no guess: skin falls back to our own style.
        assert_eq!(pick(Some(true), None), None);
        assert_eq!(pick(Some(false), Some(true)), None);
        assert_eq!(pick(None, Some(true)), None);
    }
}
