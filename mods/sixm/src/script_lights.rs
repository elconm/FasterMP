//! `light.set` and `light.clear`: a light a resource keeps at a point on a
//! car or at a place, drawn by this player's game only.
//!
//! A script asks as often as it likes, even every frame. What it asked for is
//! kept here, per resource ([`Lights`]); once a frame [`draw`] works out where
//! each one is now and draws it with the game's own `DRAW_LIGHT_WITH_RANGE`
//! (a light lasts one frame in the game). Nothing goes over the network, so it
//! works with any server: a server script reaches players with `net.emit`.
//!
//! The cost is bounded by the limits below, not by how often a script calls:
//! asking again for what is kept changes and allocates nothing, a resource
//! keeps at most [`PER_RESOURCE`] lights and all resources [`IN_ALL`], so a
//! frame makes at most [`IN_ALL`] lights' worth of game calls.

use std::collections::BTreeMap;

use larp_mod_api::{Args, Mod, Vector3, natives as n};
use larp_net::View;

use crate::labels::{Id, IdRef};

/// Lights one resource keeps. A car's light bar has up to about twenty
/// points, so this is room for a handful of such cars.
pub(crate) const PER_RESOURCE: usize = 128;
/// Lights all resources keep together.
pub(crate) const IN_ALL: usize = 256;
/// The farthest a light reaches, in metres, and the default.
pub(crate) const MAX_RANGE: f32 = 50.0;
pub(crate) const DEFAULT_RANGE: f32 = 10.0;
/// The strongest a light is, and the default.
pub(crate) const MAX_INTENSITY: f32 = 20.0;
pub(crate) const DEFAULT_INTENSITY: f32 = 5.0;
/// The farthest from the origin on any axis a place can be.
const REACH: f32 = 100_000.0;
/// The farthest from a car's middle, on any axis, an offset can be.
pub(crate) const MAX_OFFSET: f32 = 100.0;

/// Where a light is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Anchor {
    /// A place in the world.
    Place([f32; 3]),
    /// A point in a shared car's own frame (x to its right, y ahead, z up),
    /// so the light follows the car.
    Offset { car: u32, at: [f32; 3] },
    /// A bone of a shared car, by the hash of its name.
    Bone { car: u32, bone: i32 },
}

/// One light.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Spot {
    pub anchor: Anchor,
    pub colour: [u8; 3],
    pub range: f32,
    pub intensity: f32,
}

impl Spot {
    pub(crate) fn new(
        anchor: Anchor,
        colour: [u8; 3],
        range: f32,
        intensity: f32,
    ) -> Result<Self, String> {
        let (coords, reach, what) = match &anchor {
            Anchor::Place(at) => (
                Some(at),
                REACH,
                "x, y and z are finite numbers below 100000",
            ),
            Anchor::Offset { at, .. } => (
                Some(at),
                MAX_OFFSET,
                "the offset's x, y and z are finite numbers below 100",
            ),
            Anchor::Bone { .. } => (None, 0.0, ""),
        };
        if coords.is_some_and(|at| !at.iter().all(|c| c.is_finite() && c.abs() < reach)) {
            return Err(format!("light.set: {what}"));
        }
        if !range.is_finite() || range <= 0.0 || range > MAX_RANGE {
            return Err(format!(
                "light.set: range is a number of metres above 0 and at most {MAX_RANGE}"
            ));
        }
        if !intensity.is_finite() || intensity <= 0.0 || intensity > MAX_INTENSITY {
            return Err(format!(
                "light.set: intensity is a number above 0 and at most {MAX_INTENSITY}"
            ));
        }
        Ok(Self {
            anchor,
            colour,
            range,
            intensity,
        })
    }
}

/// What every resource asked for, by resource name, in the order each gave it.
#[derive(Default)]
pub(crate) struct Lights {
    by_owner: BTreeMap<String, Vec<(Id, Spot)>>,
    total: usize,
}

impl Lights {
    /// Keeps `spot` for `owner`'s `id`. The same values again change and make
    /// nothing; a new id past a limit is refused.
    pub(crate) fn set(&mut self, owner: &str, id: IdRef, spot: Spot) -> Result<(), String> {
        if let Some(list) = self.by_owner.get_mut(owner) {
            if let Some((_, have)) = list.iter_mut().find(|(i, _)| id.is(i)) {
                if *have != spot {
                    *have = spot;
                }
                return Ok(());
            }
            if list.len() >= PER_RESOURCE {
                return Err(format!(
                    "light.set: at most {PER_RESOURCE} lights per resource"
                ));
            }
        }
        if self.total >= IN_ALL {
            return Err(format!("light.set: at most {IN_ALL} lights in all"));
        }
        self.by_owner
            .entry(owner.to_owned())
            .or_default()
            .push((id.own(), spot));
        self.total += 1;
        Ok(())
    }

    /// Takes `owner`'s `id` off. True if it was there.
    pub(crate) fn clear(&mut self, owner: &str, id: IdRef) -> bool {
        let Some(list) = self.by_owner.get_mut(owner) else {
            return false;
        };
        let Some(at) = list.iter().position(|(i, _)| id.is(i)) else {
            return false;
        };
        list.remove(at);
        self.total -= 1;
        if list.is_empty() {
            self.by_owner.remove(owner);
        }
        true
    }

    /// Takes all of `owner`'s off (it stopped or failed to start).
    pub(crate) fn release(&mut self, owner: &str) {
        if let Some(list) = self.by_owner.remove(owner) {
            self.total -= list.len();
        }
    }

    /// Takes everything off (leaving a server, sixm unloading).
    pub(crate) fn release_all(&mut self) {
        self.by_owner.clear();
        self.total = 0;
    }

    pub(crate) fn len(&self) -> usize {
        self.total
    }

    #[cfg(test)]
    pub(crate) fn count(&self, owner: &str) -> usize {
        self.by_owner.get(owner).map_or(0, Vec::len)
    }

    #[cfg(test)]
    fn spot(&self, owner: &str, id: IdRef) -> Option<&Spot> {
        self.by_owner
            .get(owner)?
            .iter()
            .find(|(i, _)| id.is(i))
            .map(|(_, s)| s)
    }

    fn spots(&self) -> impl Iterator<Item = &Spot> {
        self.by_owner
            .values()
            .flat_map(|l| l.iter().map(|(_, s)| s))
    }
}

/// The game's side: where a light is now, and drawing one.
pub(crate) trait Scene {
    /// Where the anchor is now. None when it cannot be told: a car that is not
    /// here, a bone it has no such name for, or a game that does not answer.
    fn place(&mut self, anchor: &Anchor) -> Option<[f32; 3]>;
    fn draw(&mut self, at: [f32; 3], spot: &Spot);
}

/// Once a frame: every kept light that can be placed is drawn. A light that
/// cannot be placed is skipped, not an error, and tried again next frame.
/// Returns how many were drawn.
pub(crate) fn draw(lights: &Lights, scene: &mut impl Scene) -> usize {
    let mut drawn = 0;
    for spot in lights.spots() {
        let Some(at) = scene
            .place(&spot.anchor)
            .filter(|at| at.iter().all(|c| c.is_finite()))
        else {
            continue;
        };
        scene.draw(at, spot);
        drawn += 1;
    }
    drawn
}

/// The real game.
struct Native<'a> {
    m: &'a Mod,
    view: Option<&'a View>,
}

impl Scene for Native<'_> {
    fn place(&mut self, anchor: &Anchor) -> Option<[f32; 3]> {
        let car = |id: u32| crate::car_doors::find(self.m, self.view?, Some(id)).ok();
        let at = match *anchor {
            Anchor::Place(at) => return Some(at),
            Anchor::Offset { car: id, at } => {
                let args = Args::new()
                    .guid(car(id)?)
                    .vector(Vector3::new(at[0], at[1], at[2]));
                self.m
                    .call(n::GET_OFFSET_FROM_ENTITY_IN_WORLD_COORDS, &args)?
                    .vector()
            }
            Anchor::Bone { car: id, bone } => {
                let car = car(id)?;
                let index = self
                    .m
                    .call(
                        n::GET_ENTITY_BONE_INDEX_BY_NAME,
                        &Args::new().guid(car).int(bone),
                    )?
                    .int();
                // The game answers -1 for a bone the car has not: never ask for one.
                if index < 0 {
                    return None;
                }
                self.m
                    .call(
                        n::GET_WORLD_POSITION_OF_ENTITY_BONE,
                        &Args::new().guid(car).int(index),
                    )?
                    .vector()
            }
        };
        Some([at.x, at.y, at.z])
    }

    fn draw(&mut self, at: [f32; 3], spot: &Spot) {
        let [r, g, b] = spot.colour.map(i32::from);
        let args = Args::new()
            .vector(Vector3::new(at[0], at[1], at[2]))
            .int(r)
            .int(g)
            .int(b)
            .float(spot.range)
            .float(spot.intensity);
        self.m.call(n::DRAW_LIGHT_WITH_RANGE, &args);
    }
}

/// Whether this game has the call that draws a light.
pub(crate) fn supported(m: &Mod) -> bool {
    m.native_exists(n::DRAW_LIGHT_WITH_RANGE)
}

/// Frame step on the real game. `view` is what is known of the shared cars.
pub(crate) fn step(m: &Mod, view: Option<&View>, lights: &Lights) {
    if lights.len() > 0 {
        draw(lights, &mut Native { m, view });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world_markers::tests::allocations;

    fn at(x: f32) -> Anchor {
        Anchor::Place([x, 0.0, 0.0])
    }

    fn spot(anchor: Anchor) -> Spot {
        Spot::new(anchor, [0, 0, 255], 10.0, 5.0).unwrap()
    }

    fn num(i: i64) -> IdRef<'static> {
        IdRef::Number(i)
    }

    #[test]
    fn the_limits_the_reference_row_states() {
        assert_eq!((PER_RESOURCE, IN_ALL), (128, 256));
        assert_eq!((MAX_RANGE, MAX_INTENSITY, MAX_OFFSET), (50.0, 20.0, 100.0));
    }

    #[test]
    fn the_same_values_again_change_and_allocate_nothing() {
        let mut l = Lights::default();
        l.set("bar", IdRef::Text("front"), spot(at(1.0))).unwrap();
        let n = allocations(|| {
            for _ in 0..1000 {
                l.set("bar", IdRef::Text("front"), spot(at(1.0))).unwrap();
            }
        });
        assert_eq!(n, 0);
        assert_eq!((l.len(), l.count("bar")), (1, 1));
    }

    #[test]
    fn new_values_for_an_id_replace_it() {
        let mut l = Lights::default();
        l.set("bar", num(1), spot(at(1.0))).unwrap();
        l.set("bar", num(1), spot(at(2.0))).unwrap();
        assert_eq!(l.len(), 1);
        assert_eq!(l.spot("bar", num(1)), Some(&spot(at(2.0))));
    }

    #[test]
    fn two_resources_can_both_use_one_id() {
        let mut l = Lights::default();
        l.set("a", IdRef::Text("x"), spot(at(1.0))).unwrap();
        l.set("b", IdRef::Text("x"), spot(at(2.0))).unwrap();
        // A string and a number are different ids.
        l.set("b", num(1), spot(at(3.0))).unwrap();
        l.set("b", IdRef::Text("1"), spot(at(4.0))).unwrap();
        assert_eq!((l.len(), l.count("a"), l.count("b")), (4, 1, 3));
        assert!(l.clear("a", IdRef::Text("x")));
        assert!(!l.clear("a", IdRef::Text("x")));
        assert_eq!(l.count("b"), 3);
    }

    #[test]
    fn a_resource_keeps_128_and_all_keep_256() {
        let mut l = Lights::default();
        for i in 0..PER_RESOURCE as i64 {
            l.set("a", num(i), spot(at(0.0))).unwrap();
        }
        let e = l.set("a", num(999), spot(at(0.0))).unwrap_err();
        assert!(e.contains("at most 128 lights per resource"), "{e}");
        // The same id still changes, and room opens when one goes.
        l.set("a", num(0), spot(at(5.0))).unwrap();
        assert!(l.clear("a", num(0)));
        l.set("a", num(999), spot(at(0.0))).unwrap();
        for i in 0..PER_RESOURCE as i64 {
            l.set("b", num(i), spot(at(0.0))).unwrap();
        }
        assert_eq!(l.len(), IN_ALL);
        let e = l.set("c", num(0), spot(at(0.0))).unwrap_err();
        assert!(e.contains("at most 256 lights in all"), "{e}");
        assert_eq!(l.count("c"), 0);
        // Changing one that is kept is no new light.
        l.set("b", num(3), spot(at(9.0))).unwrap();
        assert_eq!(l.len(), IN_ALL);
    }

    #[test]
    fn what_cannot_be_drawn_is_refused() {
        let place = |c: [f32; 3]| Spot::new(Anchor::Place(c), [1, 2, 3], 10.0, 5.0);
        for c in [
            [f32::NAN, 0.0, 0.0],
            [0.0, f32::INFINITY, 0.0],
            [0.0, 0.0, 100_000.0],
            [-100_000.0, 0.0, 0.0],
        ] {
            assert!(place(c).unwrap_err().contains("x, y and z"), "{c:?}");
        }
        let offset =
            |c: [f32; 3]| Spot::new(Anchor::Offset { car: 1, at: c }, [1, 2, 3], 10.0, 5.0);
        assert!(offset([0.5, 2.0, 1.0]).is_ok());
        for c in [[100.0, 0.0, 0.0], [0.0, f32::NAN, 0.0], [0.0, 0.0, -100.5]] {
            assert!(offset(c).unwrap_err().contains("the offset's"), "{c:?}");
        }
        let with = |range: f32, intensity: f32| Spot::new(at(0.0), [1, 2, 3], range, intensity);
        assert!(with(MAX_RANGE, MAX_INTENSITY).is_ok());
        for range in [0.0, -1.0, 50.5, f32::NAN, f32::INFINITY] {
            assert!(with(range, 5.0).unwrap_err().contains("range"), "{range}");
        }
        for intensity in [0.0, -1.0, 20.5, f32::NAN, f32::INFINITY] {
            assert!(
                with(10.0, intensity).unwrap_err().contains("intensity"),
                "{intensity}"
            );
        }
    }

    #[test]
    fn a_refused_light_changes_nothing() {
        let mut l = Lights::default();
        l.set("a", num(1), spot(at(1.0))).unwrap();
        assert!(Spot::new(at(1.0), [0; 3], 0.0, 5.0).is_err());
        assert_eq!((l.len(), l.spot("a", num(1))), (1, Some(&spot(at(1.0)))));
    }

    #[test]
    fn clear_and_release_give_the_lights_up() {
        let mut l = Lights::default();
        for r in ["a", "b"] {
            for i in 0..3 {
                l.set(r, num(i), spot(at(0.0))).unwrap();
            }
        }
        assert!(!l.clear("nobody", num(0)));
        assert!(!l.clear("a", num(9)));
        assert!(l.clear("a", num(1)));
        assert_eq!((l.len(), l.count("a")), (5, 2));
        l.release("a");
        l.release("a");
        assert_eq!((l.len(), l.count("a"), l.count("b")), (3, 0, 3));
        assert_eq!(draw(&l, &mut Flat::default()), 3);
        l.release_all();
        assert_eq!(l.len(), 0);
        assert_eq!(draw(&l, &mut Flat::default()), 0);
        // Room is back.
        l.set("a", num(1), spot(at(0.0))).unwrap();
    }

    /// A place with the cars it knows: where each is, and which way it faces
    /// (degrees anticlockwise from north), and which bones it has.
    #[derive(Default)]
    struct Flat {
        cars: Vec<(u32, [f32; 3], f32, Vec<(i32, [f32; 3])>)>,
        drawn: Vec<([f32; 3], Spot)>,
        asked: usize,
    }

    impl Scene for Flat {
        fn place(&mut self, anchor: &Anchor) -> Option<[f32; 3]> {
            self.asked += 1;
            match *anchor {
                Anchor::Place(at) => Some(at),
                Anchor::Offset { car, at } => {
                    let (_, here, heading, _) = self.cars.iter().find(|c| c.0 == car)?;
                    // The game's own answer: the offset turned by the car's heading.
                    let (s, c) = heading.to_radians().sin_cos();
                    Some([
                        here[0] + at[0] * c - at[1] * s,
                        here[1] + at[0] * s + at[1] * c,
                        here[2] + at[2],
                    ])
                }
                Anchor::Bone { car, bone } => {
                    let (_, _, _, bones) = self.cars.iter().find(|c| c.0 == car)?;
                    bones.iter().find(|b| b.0 == bone).map(|b| b.1)
                }
            }
        }
        fn draw(&mut self, at: [f32; 3], spot: &Spot) {
            self.drawn.push((at, *spot));
        }
    }

    fn near(a: [f32; 3], b: [f32; 3]) -> bool {
        a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-4)
    }

    #[test]
    fn an_offset_is_in_the_cars_own_frame_and_follows_it() {
        let mut l = Lights::default();
        // Front left: 0.8 m to the left (x -0.8), 2 m ahead, 0.5 m up.
        l.set(
            "bar",
            num(1),
            spot(Anchor::Offset {
                car: 7,
                at: [-0.8, 2.0, 0.5],
            }),
        )
        .unwrap();
        let mut game = Flat {
            cars: vec![(7, [100.0, 200.0, 10.0], 0.0, vec![])],
            ..Flat::default()
        };
        assert_eq!(draw(&l, &mut game), 1);
        assert!(
            near(game.drawn[0].0, [99.2, 202.0, 10.5]),
            "{:?}",
            game.drawn[0].0
        );
        // The car turned a quarter turn anticlockwise: its front is now west, its left south.
        game.cars[0].2 = 90.0;
        game.drawn.clear();
        draw(&l, &mut game);
        assert!(
            near(game.drawn[0].0, [98.0, 199.2, 10.5]),
            "{:?}",
            game.drawn[0].0
        );
        // Turned right round: front is south, left is east.
        game.cars[0].2 = 180.0;
        game.drawn.clear();
        draw(&l, &mut game);
        assert!(
            near(game.drawn[0].0, [100.8, 198.0, 10.5]),
            "{:?}",
            game.drawn[0].0
        );
        // And it moved: the light went with it.
        game.cars[0].1 = [0.0, 0.0, 0.0];
        game.drawn.clear();
        draw(&l, &mut game);
        assert!(
            near(game.drawn[0].0, [0.8, -2.0, 0.5]),
            "{:?}",
            game.drawn[0].0
        );
    }

    #[test]
    fn a_bone_light_is_where_the_bone_is() {
        let mut l = Lights::default();
        l.set("bar", num(1), spot(Anchor::Bone { car: 7, bone: 42 }))
            .unwrap();
        let mut game = Flat {
            cars: vec![(7, [0.0; 3], 0.0, vec![(42, [1.0, 2.0, 3.0])])],
            ..Flat::default()
        };
        draw(&l, &mut game);
        assert_eq!(game.drawn.len(), 1);
        assert!(near(game.drawn[0].0, [1.0, 2.0, 3.0]));
        assert_eq!(game.drawn[0].1.colour, [0, 0, 255]);
    }

    #[test]
    fn a_light_that_cannot_be_placed_is_skipped_not_an_error() {
        let mut l = Lights::default();
        l.set(
            "bar",
            num(1),
            spot(Anchor::Offset {
                car: 8,
                at: [0.0; 3],
            }),
        )
        .unwrap();
        l.set("bar", num(2), spot(Anchor::Bone { car: 7, bone: 99 }))
            .unwrap();
        l.set("bar", num(3), spot(Anchor::Bone { car: 8, bone: 42 }))
            .unwrap();
        l.set("bar", num(4), spot(at(4.0))).unwrap();
        // Car 7 is here but has no bone 99; car 8 is not here.
        let mut game = Flat {
            cars: vec![(7, [0.0; 3], 0.0, vec![(42, [1.0, 2.0, 3.0])])],
            ..Flat::default()
        };
        assert_eq!(draw(&l, &mut game), 1);
        assert_eq!(game.drawn[0].0, [4.0, 0.0, 0.0]);
        // All of them are kept: the car comes back, and its lights with it.
        assert_eq!(l.count("bar"), 4);
        game.cars
            .push((8, [10.0, 0.0, 0.0], 0.0, vec![(42, [5.0, 5.0, 5.0])]));
        game.drawn.clear();
        assert_eq!(draw(&l, &mut game), 3);
    }

    #[test]
    fn a_position_that_is_not_a_number_is_not_drawn() {
        let mut l = Lights::default();
        l.set("bar", num(1), spot(Anchor::Bone { car: 7, bone: 42 }))
            .unwrap();
        let mut game = Flat {
            cars: vec![(7, [0.0; 3], 0.0, vec![(42, [f32::NAN, 0.0, 0.0])])],
            ..Flat::default()
        };
        assert_eq!(draw(&l, &mut game), 0);
    }

    #[test]
    fn a_frame_costs_what_is_kept_however_often_a_script_asks() {
        let mut l = Lights::default();
        for i in 0..PER_RESOURCE as i64 {
            l.set(
                "bar",
                num(i),
                spot(Anchor::Offset {
                    car: 7,
                    at: [0.0; 3],
                }),
            )
            .unwrap();
        }
        let mut game = Flat {
            cars: vec![(7, [0.0; 3], 0.0, vec![])],
            ..Flat::default()
        };
        // A script that sets every light every frame, for a long time.
        for _ in 0..50 {
            for i in 0..PER_RESOURCE as i64 {
                l.set(
                    "bar",
                    num(i),
                    spot(Anchor::Offset {
                        car: 7,
                        at: [0.0; 3],
                    }),
                )
                .unwrap();
            }
            game.asked = 0;
            game.drawn.clear();
            draw(&l, &mut game);
            assert_eq!((l.len(), game.asked, game.drawn.len()), (128, 128, 128));
        }
    }
}
