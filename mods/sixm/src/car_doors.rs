//! `car.door` and `car.doors`: open or shut a door, the hood or the boot of a
//! car whose state our game sends, and read which are open.
//!
//! A door is the car's state, as when a player opens one by hand: the game
//! that sends the car's state (`PlayerState.doors`, or the shared car's
//! switches) reads it back with the rest, so everyone else's copy follows on
//! the next send. Nothing goes on the wire here, and nothing is held: a door
//! stays as set when the resource stops.
//!
//! A script may call this every frame for hours. A door that already is as
//! asked is not touched, and a door asked for again within [`REASK`] is not
//! asked of the game again (it may still be swinging), so the game gets at
//! most one call per door per [`REASK`]. The memory is six small entries.

use std::cell::RefCell;
use std::time::{Duration, Instant};

use larp_mod_api::{Args, Guid, Mod, game, natives as n};
use larp_net::{ObjectKind, View};
use mlua::Value;

use crate::{objects, world};

/// The doors by index, as this game numbers them (checked on one car): the
/// front door on the driver's side is 0, the rear one on that side 1, then
/// the front passenger's 2 and the rear one 3. A name is its index.
pub const NAMES: [&str; world::DOORS as usize] = [
    "front_left",
    "rear_left",
    "front_right",
    "rear_right",
    "hood",
    "boot",
];

/// How long a door asked to move is left alone before it is asked again.
const REASK: Duration = Duration::from_millis(500);

/// A door counts as open above this, as `world::open_doors` reads it for the
/// sync.
const OPEN_ABOVE: f32 = 0.1;

pub const DOOR_HELP: &str =
    "car.door: door is 0 to 5 or front_left, rear_left, front_right, rear_right, hood or boot";
const OBJ_HELP: &str = "car.door: car is a shared car's id, or nil for the car you drive";
const OPEN_HELP: &str = "car.door: open is true or false";

/// Why a call is refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// No car: none we are in, or no such car here.
    NoCar,
    /// A car our game does not send the state of, so a door set here would
    /// reach nobody.
    NotYours,
    /// This game has no function for it.
    NoNative,
}

impl Refused {
    pub fn why(self) -> &'static str {
        match self {
            Refused::NoCar => "no car",
            Refused::NotYours => "not yours",
            Refused::NoNative => "no native",
        }
    }
}

fn whole(v: &Value) -> Option<i64> {
    match v {
        Value::Integer(i) => Some(i64::from(*i)),
        Value::Number(f) if f.fract() == 0. && f.abs() < 1e15 => Some(*f as i64),
        _ => None,
    }
}

/// A door's index from a number or a name. Anything else is a mistake.
pub fn door_index(v: &Value) -> Result<u8, String> {
    match v {
        Value::String(s) => {
            let s = s.to_str().map_err(|e| e.to_string())?;
            NAMES.iter().position(|n| *n == &*s).map(|i| i as u8)
        }
        v => whole(v)
            .filter(|i| (0..NAMES.len() as i64).contains(i))
            .map(|i| i as u8),
    }
    .ok_or_else(|| DOOR_HELP.into())
}

/// The car's shared id, or nil for the car we drive.
pub fn obj_id(v: &Value) -> Result<Option<u32>, String> {
    match v {
        Value::Nil => Ok(None),
        v => whole(v)
            .and_then(|i| u32::try_from(i).ok())
            .map(Some)
            .ok_or_else(|| OBJ_HELP.into()),
    }
}

/// `car.door([car,] door, open)`: the arguments as given. With two, they are
/// the door and `open`; with three, the car first. `open` is a real boolean:
/// Lua counts "off", 0 and nothing at all as an answer too, and a mistyped
/// call must not move a door.
pub fn parse_door(a: &Value, b: &Value, c: &Value) -> Result<(Option<u32>, u8, bool), String> {
    let (obj, door, open) = if matches!(c, Value::Nil) {
        (&Value::Nil, a, b)
    } else {
        (a, b, c)
    };
    let Value::Boolean(open) = open else {
        return Err(OPEN_HELP.into());
    };
    Ok((obj_id(obj)?, door_index(door)?, *open))
}

/// What we know of a car, for the rule on who may set its doors.
#[derive(Clone, Copy, Debug)]
pub enum Car {
    /// A shared car: its owner's game sends its state, whoever sits in it.
    Shared {
        owner: u32,
        vehicle: bool,
        ready: bool,
    },
    /// A car nobody shares: only its driver's game sends its state.
    Private { we_drive: bool, ours_alone: bool },
}

/// Whether the game of player `me` sends this car's state, so that a door set
/// here reaches the others. Another player in the driver's seat of a shared
/// car sends it too, so that car is theirs while they sit there.
pub fn may_act(me: Option<u32>, car: Car, other_driver: bool) -> Result<(), Refused> {
    let me = me.ok_or(Refused::NotYours)?;
    match car {
        Car::Shared {
            owner,
            vehicle,
            ready,
        } if owner == me && vehicle && ready && !other_driver => Ok(()),
        Car::Private {
            we_drive: true,
            ours_alone: true,
        } => Ok(()),
        _ => Err(Refused::NotYours),
    }
}

/// The last request for each door, so a door asked for again at once is left
/// to finish moving.
#[derive(Default)]
pub struct Asked([Option<(Guid, bool, Instant)>; NAMES.len()]);

impl Asked {
    /// Whether the game should be asked now: not when the same car's door was
    /// asked the same way less than [`REASK`] ago.
    pub fn ask(&mut self, car: Guid, door: u8, open: bool, now: Instant) -> bool {
        let slot = &mut self.0[door as usize];
        if let Some((c, o, at)) = *slot
            && c == car
            && o == open
            && now.saturating_duration_since(at) < REASK
        {
            return false;
        }
        *slot = Some((car, open, now));
        true
    }
}

thread_local! {
    static ASKED: RefCell<Asked> = RefCell::new(Asked::default());
}

/// Forgets what was asked, so a test can ask the same door again.
#[cfg(test)]
pub fn forget_asked() {
    ASKED.with_borrow_mut(|a| *a = Asked::default());
}

/// The car a call names: the shared car `obj`, bound here, or the one our
/// player is in.
pub(crate) fn find(m: &Mod, view: &View, obj: Option<u32>) -> Result<Guid, Refused> {
    match obj {
        Some(id) => {
            if view
                .objects
                .get(&id)
                .is_none_or(|o| o.kind != ObjectKind::Vehicle)
            {
                return Err(Refused::NoCar);
            }
            objects::paint_vehicle(view, id)
                .map(|(car, _)| car)
                .ok_or(Refused::NoCar)
        }
        None => game::player_ped(m)
            .and_then(|me| world::vehicle_of(m, me))
            .ok_or(Refused::NoCar),
    }
}

/// How open `door` of `car` reads; `None` when this game cannot say.
fn ratio(m: &Mod, car: Guid, door: u8) -> Option<f32> {
    let r = m
        .call(
            n::_GET_VEHICLE_DOOR_ANGLE_RATIO,
            &Args::new().guid(car).int(door.into()),
        )?
        .float();
    Some(if r.is_finite() { r } else { 0.0 })
}

/// Opens or shuts one door. The game is asked only if the door is not as
/// asked already and was not asked the same a moment ago (see [`Asked`]);
/// either way `Ok` says the door is, or is now being made, as asked.
pub fn set(
    m: &Mod,
    view: Option<&View>,
    obj: Option<u32>,
    door: u8,
    open: bool,
    now: Instant,
) -> Result<(), Refused> {
    if !m.native_exists(n::SET_VEHICLE_DOOR_OPEN) || !m.native_exists(n::SET_VEHICLE_DOOR_SHUT) {
        return Err(Refused::NoNative);
    }
    let view = view.ok_or(Refused::NotYours)?;
    let car = find(m, view, obj)?;
    let me = game::player_ped(m);
    let driver = world::seat_occupant(m, car, -1).flatten();
    let facts = match objects::object_id_for_vehicle(car).and_then(|id| view.objects.get(&id)) {
        Some(o) => Car::Shared {
            owner: o.owner,
            vehicle: o.kind == ObjectKind::Vehicle,
            ready: objects::grant_ready(o, car),
        },
        None => Car::Private {
            we_drive: me.is_some() && driver == me,
            ours_alone: objects::private_car(view, car),
        },
    };
    may_act(view.id, facts, driver.is_some() && driver != me)?;
    let now_open = ratio(m, car, door).ok_or(Refused::NoNative)? > OPEN_ABOVE;
    if now_open != open && ASKED.with_borrow_mut(|a| a.ask(car, door, open, now)) {
        world::set_door(m, car, door, open);
    }
    Ok(())
}

/// The doors of the car, one bit each, for `car.doors`: read live. Nil when
/// there is no car. Reading is open to every resource and changes nothing.
pub fn read(m: &Mod, view: Option<&View>, obj: Option<u32>) -> Option<u8> {
    let car = match (view, obj) {
        (Some(v), obj) => find(m, v, obj).ok()?,
        (None, None) => game::player_ped(m).and_then(|me| world::vehicle_of(m, me))?,
        (None, Some(_)) => return None,
    };
    m.native_exists(n::_GET_VEHICLE_DOOR_ANGLE_RATIO)
        .then(|| world::open_doors(m, car))
}

/// The names of the doors in `mask`, in index order.
pub fn names(mask: u8) -> Vec<&'static str> {
    (0..NAMES.len())
        .filter(|i| mask >> i & 1 != 0)
        .map(|i| NAMES[i])
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lua() -> mlua::Lua {
        mlua::Lua::new()
    }

    fn arg(lua: &mlua::Lua, code: &str) -> Value {
        lua.load(code).eval().unwrap()
    }

    #[test]
    fn a_door_is_its_index_or_its_name() {
        let l = lua();
        for (i, name) in NAMES.iter().enumerate() {
            assert_eq!(door_index(&arg(&l, &format!("{i}"))), Ok(i as u8));
            assert_eq!(door_index(&arg(&l, &format!("{i}.0"))), Ok(i as u8));
            assert_eq!(door_index(&arg(&l, &format!("\"{name}\""))), Ok(i as u8));
        }
        // The numbers as this game has them: 1 is the rear door on the
        // driver's side, 2 the front passenger's.
        assert_eq!(door_index(&arg(&l, "\"rear_left\"")), Ok(1));
        assert_eq!(door_index(&arg(&l, "\"front_right\"")), Ok(2));
        assert_eq!(door_index(&arg(&l, "\"hood\"")), Ok(4));
        assert_eq!(door_index(&arg(&l, "\"boot\"")), Ok(5));
        for bad in [
            "6",
            "-1",
            "1.5",
            "0/0",
            "math.huge",
            "\"trunk\"",
            "\"Boot\"",
            "\"\"",
            "nil",
            "true",
            "{}",
            "\"1\"",
        ] {
            assert_eq!(door_index(&arg(&l, bad)), Err(DOOR_HELP.into()), "{bad}");
        }
    }

    #[test]
    fn two_arguments_are_the_door_and_three_start_with_the_car() {
        let l = lua();
        let p = |a: &str, b: &str, c: &str| parse_door(&arg(&l, a), &arg(&l, b), &arg(&l, c));
        assert_eq!(p("5", "true", "nil"), Ok((None, 5, true)));
        assert_eq!(p("\"boot\"", "false", "nil"), Ok((None, 5, false)));
        assert_eq!(p("nil", "5", "true"), Ok((None, 5, true)));
        assert_eq!(p("77", "\"hood\"", "false"), Ok((Some(77), 4, false)));
        assert_eq!(p("0", "0", "false"), Ok((Some(0), 0, false)));
        // `open` is a real boolean: nothing, 0, 1 and text do not count.
        for open in ["nil", "0", "1", "\"off\"", "{}"] {
            assert_eq!(p("5", open, "nil"), Err(OPEN_HELP.into()), "{open}");
            assert_eq!(p("77", "5", open).is_err(), true, "{open}");
        }
        assert_eq!(p("5", "nil", "nil"), Err(OPEN_HELP.into()));
        // A car is a whole, non-negative id.
        for car in ["-1", "1.5", "4294967296", "\"a\"", "true", "{}"] {
            assert_eq!(p(car, "5", "true"), Err(OBJ_HELP.into()), "{car}");
        }
        assert_eq!(p("77", "9", "true"), Err(DOOR_HELP.into()));
    }

    #[test]
    fn names_follow_the_bits() {
        assert!(names(0).is_empty());
        assert_eq!(names(0b100001), ["front_left", "boot"]);
        assert_eq!(names(0b111111), NAMES);
        // Bits past the six doors are not doors.
        assert_eq!(names(0b1100_0000), Vec::<&str>::new());
    }

    #[test]
    fn only_the_game_that_sends_a_cars_state_may_set_its_doors() {
        let shared = |owner, vehicle, ready| Car::Shared {
            owner,
            vehicle,
            ready,
        };
        let private = |we_drive, ours_alone| Car::Private {
            we_drive,
            ours_alone,
        };
        // Our shared car, whoever of us sits in it, and no one else drives.
        assert_eq!(may_act(Some(1), shared(1, true, true), false), Ok(()));
        // Someone else's shared car, though we sit in it.
        assert_eq!(
            may_act(Some(1), shared(2, true, true), false),
            Err(Refused::NotYours)
        );
        // Ours, but another player has the driver's seat.
        assert_eq!(
            may_act(Some(1), shared(1, true, true), true),
            Err(Refused::NotYours)
        );
        // Ours, but the grant has not landed here yet, or it is no car.
        assert_eq!(
            may_act(Some(1), shared(1, true, false), false),
            Err(Refused::NotYours)
        );
        assert_eq!(
            may_act(Some(1), shared(1, false, true), false),
            Err(Refused::NotYours)
        );
        // A car nobody shares: only from its driver's seat.
        assert_eq!(may_act(Some(1), private(true, true), false), Ok(()));
        assert_eq!(
            may_act(Some(1), private(false, true), false),
            Err(Refused::NotYours)
        );
        // One we cannot tell is not shared, or may be someone's copy.
        assert_eq!(
            may_act(Some(1), private(true, false), false),
            Err(Refused::NotYours)
        );
        // Not connected: nothing is sent.
        assert_eq!(
            may_act(None, shared(1, true, true), false),
            Err(Refused::NotYours)
        );
        assert_eq!(
            may_act(None, private(true, true), false),
            Err(Refused::NotYours)
        );
    }

    #[test]
    fn the_game_is_asked_once_for_a_door_asked_again_at_once() {
        let car = Guid { low: 7, high: 1 };
        let other = Guid { low: 8, high: 1 };
        let t = Instant::now();
        let at = |ms| t + Duration::from_millis(ms);
        let mut a = Asked::default();
        assert!(a.ask(car, 5, true, at(0)));
        // A script asking every frame for a second: one more ask in it, once
        // the wait is over (500 ms), not one per frame.
        let asks = (1..=60u64)
            .filter(|frame| a.ask(car, 5, true, at(frame * 16)))
            .count();
        assert_eq!(asks, 1, "an every-frame call is let through once per wait");
        assert!(!a.ask(car, 5, true, at(1_011)));
        assert!(a.ask(car, 5, true, at(1_012)));
        // Another door, the other way, another car: each its own ask.
        assert!(a.ask(car, 4, true, at(1_001)));
        assert!(a.ask(car, 5, false, at(1_002)));
        assert!(a.ask(other, 5, false, at(1_003)));
        // Six doors, six entries: the memory does not grow.
        assert_eq!(
            std::mem::size_of::<Asked>(),
            std::mem::size_of::<[Option<(Guid, bool, Instant)>; 6]>()
        );
        // A clock that did not move is not a wait that ended.
        assert!(!a.ask(other, 5, false, at(1_003)));
        assert!(!a.ask(other, 5, false, t));
    }
}
