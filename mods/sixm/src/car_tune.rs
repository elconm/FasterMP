//! `car.tune` and `car.tuned`: the power, the top speed and the grip of the
//! car the player drives.
//!
//! **`grip` is not tyre grip.** No game function changes a car's grip in this
//! build (the grip switch and the friction number store values no game code
//! reads). So `grip` corrects the car's path every frame: the game that runs the
//! car reads its velocity, takes the sideways change the tyres made since the
//! last frame, multiplies that change by the grip number and writes the
//! velocity back. Above 1 the car holds a tighter line than its tyres would;
//! below 1 it runs wide. The tyres, their sound and smoke, braking and launch
//! traction do not change, and the front cannot grip differently from the
//! rear. See [`slide_step`] for the twelve rules it follows.
//!
//! A script sets a tune once; this module keeps it on while the player drives
//! and takes it off when they stop. The game's own functions write one number
//! per car (`SET_VEHICLE_CHEAT_POWER_INCREASE`, `MODIFY_VEHICLE_TOP_SPEED`), and the
//! car's physics run in the game of the player driving it, so nothing goes on
//! the wire: everyone else sees the stronger car through the normal updates.
//!
//! Power and top speed go only on road cars (quads too) and motorbikes
//! ([`powered`]): those two were tried in the game. The power function writes
//! the vehicle's control part, and what it does to a boat, an aircraft, a
//! bicycle or a train was never tried, so they are left alone. Grip goes only
//! on road cars ([`road_only`]).
//!
//! [`step`] is the whole decision, without the game: given the car driven now
//! (if any) and the tune wanted, it says which calls to make. With no tune set
//! it makes none at all, so a game with no script using this never has a car's
//! own values touched.

use std::cell::RefCell;
use std::time::{Duration, Instant};

use larp_mod_api::{Args, Guid, Mod, game, natives as n};
use larp_net::View;
use mlua::Value;

use crate::carinput::VehicleClass;
use crate::{carinput, damage, objects, ride, world};

/// What a script may ask for, as a multiple of the car's own power.
pub const POWER_MIN: f32 = 0.5;
pub const POWER_MAX: f32 = 3.0;
/// And for the top speed, as the relative percent the game takes.
pub const TOP_MIN: f32 = -50.0;
pub const TOP_MAX: f32 = 100.0;

/// And for the grip: a multiple of the car's own, 1.0 normal (and 1.0 makes no
/// game call at all). 0.4 is the lowest measured (0.48 g against 1.00 g normal,
/// about a wet road); the trim at 2.0 gave 1.81 g, more than any road tyre, and
/// the car's body started to lag its path, so the top is 1.5.
pub const GRIP_MIN: f32 = 0.4;
pub const GRIP_MAX: f32 = 1.5;
pub const GRIP_NORMAL: f32 = 1.0;

/// What the game stores for power on a car nobody called it for: it drives
/// with `1 + stored`, so 0.0 is the car's own power and a multiple `x` is
/// called as `x - 1`. 1.0 is double power. Checked in the game on one car,
/// 0 to 100 km/h: no call 5.04 s, 0.0 5.03 s, 1.0 2.97 s. Not checked on
/// another model, or by reading the stored value back.
pub const NORMAL_POWER_STORED: f32 = 0.0;
/// The same for the top speed: 0 percent is the car's own.
pub const NORMAL_TOP: f32 = 0.0;

/// A call is repeated this often while the car is driven, in case the game
/// drops what it was given (a car re-created, a value reset on a mod change).
pub const REAPPLY: Duration = Duration::from_secs(1);

/// A class that is not one a tune goes on is read again this often: it may
/// have been read while the player was still getting in, or not been readable
/// for a moment.
pub const CLASS_AGAIN: Duration = Duration::from_secs(1);

const HELP: &str = "car.tune: use car.tune({power = 0.5 to 3.0, top = -50 to 100, grip = 0.4 to 1.5}), or car.tune(nil) to clear";

/// Why a grip is dropped for a car that is not a road car.
pub const ROAD_ONLY: &str = "grip: road cars only";

/// Why power and top speed are not put on the vehicle driven now.
pub const POWER_ROAD_ONLY: &str = "power and top: road cars and motorbikes only";

/// Both of the above, for a vehicle neither goes on.
pub const BOTH_ROAD_ONLY: &str = "power and top: road cars and motorbikes only; grip: road cars only";

/// A tune, each field optional. `power` is a multiple (1.0 normal), `top` a
/// relative percent (0 normal), `grip` a multiple (1.0 normal) of how far the
/// car's path is corrected each frame, not tyre grip. Always inside the ranges
/// above.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Tune {
    pub power: Option<f32>,
    pub top: Option<f32>,
    pub grip: Option<f32>,
}

impl Tune {
    pub fn is_empty(&self) -> bool {
        self.power.is_none() && self.top.is_none() && self.grip.is_none()
    }
}

fn number(v: &Value) -> Option<f32> {
    let f = match v {
        Value::Integer(i) => *i as f64,
        Value::Number(f) => *f,
        _ => return None,
    };
    f.is_finite().then_some(f as f32)
}

/// A tune from what the script gave: nil or an empty table clears it. A
/// number inside the ranges is kept as it is, one outside is pulled in to the
/// nearest end; something that is not a number (or is NaN or infinite) is a
/// mistake, since guessing what was meant could change a car by far too much.
pub fn parse(v: &Value) -> Result<Tune, String> {
    let t = match v {
        Value::Nil => return Ok(Tune::default()),
        Value::Table(t) => t,
        _ => return Err(HELP.into()),
    };
    let field = |name: &str, lo: f32, hi: f32| -> Result<Option<f32>, String> {
        match t.get::<Value>(name).map_err(|e| e.to_string())? {
            Value::Nil => Ok(None),
            v => number(&v)
                .map(|f| Some(f.clamp(lo, hi)))
                .ok_or_else(|| HELP.into()),
        }
    };
    Ok(Tune {
        power: field("power", POWER_MIN, POWER_MAX)?,
        top: field("top", TOP_MIN, TOP_MAX)?,
        grip: field("grip", GRIP_MIN, GRIP_MAX)?,
    })
}

/// The number the power native is called with for the multiple `x`.
pub fn power_stored(x: f32) -> f32 {
    x.clamp(POWER_MIN, POWER_MAX) - 1.0
}

/// One call for the game.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Call {
    /// `SET_VEHICLE_CHEAT_POWER_INCREASE(car, stored)`.
    Power(Guid, f32),
    /// `MODIFY_VEHICLE_TOP_SPEED(car, percent)`.
    Top(Guid, f32),
}

/// What was last given to one car, and when.
#[derive(Clone, Copy, Debug, Default)]
struct Given {
    car: Option<Guid>,
    power: Option<(f32, Instant)>,
    top: Option<(f32, Instant)>,
}

/// What the game has been given for the car driven.
#[derive(Debug, Default)]
pub struct State(Given);

/// A field is due when it was not given this value for this car, or was given
/// it [`REAPPLY`] ago.
fn due(given: Option<(f32, Instant)>, want: f32, now: Instant) -> bool {
    given.is_none_or(|(v, at)| v != want || now.saturating_duration_since(at) >= REAPPLY)
}

/// The calls to make now. `car` is the car the player drives (none on foot, in
/// another seat, or when the car is another player's to run), `want` the
/// tune. A field no longer wanted, or on a car no longer driven, is put back
/// to the car's own value once; a field never given is never put back.
pub fn step(state: &mut State, car: Option<Guid>, want: Tune, now: Instant) -> Vec<Call> {
    let mut calls = Vec::new();
    let g = &mut state.0;
    if let Some(old) = g.car {
        let same = car == Some(old);
        if g.power.is_some() && (!same || want.power.is_none()) {
            calls.push(Call::Power(old, NORMAL_POWER_STORED));
            g.power = None;
        }
        if g.top.is_some() && (!same || want.top.is_none()) {
            calls.push(Call::Top(old, NORMAL_TOP));
            g.top = None;
        }
    }
    let Some(car) = car else {
        g.car = None;
        return calls;
    };
    if g.car != Some(car) {
        *g = Given {
            car: Some(car),
            ..Given::default()
        };
    }
    if let Some(x) = want.power.filter(|x| due(g.power, *x, now)) {
        calls.push(Call::Power(car, power_stored(x)));
        g.power = Some((x, now));
    }
    if let Some(p) = want.top.filter(|p| due(g.top, *p, now)) {
        calls.push(Call::Top(car, p));
        g.top = Some((p, now));
    }
    calls
}

/// Whether power and top speed go on a vehicle of `class`: a road car (quads
/// too) or a motorbike, the two tried in the game. A class not known (yet) is
/// left alone like a boat: nothing is called until it is known.
pub fn powered(class: Option<VehicleClass>) -> bool {
    class.is_some_and(VehicleClass::is_road_or_bike)
}

/// Why a tune's power and top speed do not go on a vehicle of `class`, or none
/// when they do or the class is not known yet.
pub fn power_refusal(class: Option<VehicleClass>) -> Option<&'static str> {
    class.filter(|c| !c.is_road_or_bike()).map(|_| POWER_ROAD_ONLY)
}

/// The class of the car driven, as last read, and when.
#[derive(Clone, Copy, Debug, Default)]
pub struct Kind {
    car: Option<Guid>,
    class: Option<VehicleClass>,
    read: Option<Instant>,
}

/// The class of `car`, with `read` asking the game. A road car or a motorbike
/// is read once (a car does not change class); anything else, or a class that
/// could not be read, is read again each [`CLASS_AGAIN`], so a car read as
/// gone while the player got in is not left untuned for good.
pub fn kind(k: &mut Kind, car: Guid, now: Instant, read: impl FnOnce(Guid) -> Option<VehicleClass>) -> Option<VehicleClass> {
    if k.car != Some(car) {
        *k = Kind {
            car: Some(car),
            ..Kind::default()
        };
    }
    let fresh = k.read.is_some_and(|at| now.saturating_duration_since(at) < CLASS_AGAIN);
    if !powered(k.class) && !fresh {
        k.class = read(car);
        k.read = Some(now);
    }
    k.class
}

/// What `car.tune` keeps of `tune` for a vehicle of `class` (none when no
/// vehicle is driven), and why part of it does not go on. A `grip` other than
/// 1.0 out of a road car is dropped and the rest kept ([`road_only`]); power
/// and top speed out of a road car or motorbike are kept, for the next one,
/// with the reason ([`power_refusal`]). On foot nothing is dropped.
pub fn checked(tune: Tune, class: Option<Option<VehicleClass>>) -> (Tune, Option<&'static str>) {
    let Some(class) = class else {
        return (tune, None);
    };
    let mut kept = tune;
    let grip = tune.grip.filter(|g| *g != GRIP_NORMAL).and_then(|_| road_only(class).err());
    if grip.is_some() {
        kept.grip = None;
    }
    let power = (tune.power.is_some() || tune.top.is_some()).then(|| power_refusal(class)).flatten();
    let why = match (power, grip) {
        (Some(_), Some(_)) => Some(BOTH_ROAD_ONLY),
        (p, g) => p.or(g),
    };
    (kept, why)
}

// ---- grip: the slide trim --------------------------------------------------
//
// Not tyre grip: it corrects the car's path every frame. Each rule is one pure
// function below with its own test; [`slide_step`] puts them in order.

/// Gravity, for the limits that are written in g.
const G: f32 = 9.81;
/// Rule 3: one frame's correction never passes this many g times the frame time.
pub const CAP_G: f32 = 1.0;
/// Rule 9: a sideways change above this many g times the frame time in one
/// frame is a hit, not the tyres.
pub const HIT_G: f32 = 2.5;
/// Rule 6: no trim below this speed (m/s), full at [`FULL_SPEED`], in between a
/// straight fade in.
pub const SLOW_SPEED: f32 = 3.0;
pub const FULL_SPEED: f32 = 6.0;
/// Rule 8: a grip above 1 counts as 1 while the handbrake is held and this long
/// after.
pub const HANDBRAKE_AFTER: Duration = Duration::from_millis(500);
/// A gap between two frames longer than this (a pause, a hitch) is no frame to
/// measure a change over: the reading is dropped.
pub const LONGEST_FRAME: Duration = Duration::from_millis(250);
/// A correction smaller than this (m/s) is not written.
const TINY: f32 = 0.001;

/// Rule 1: the trim is for the car this game's player drives and this game
/// runs: they sit in the driver's seat, it is alive, and no other game runs it.
/// A copy of someone else's car, a parked or an empty car is never trimmed.
pub fn ours(driver_is_me: bool, alive: bool, run_remotely: bool) -> bool {
    driver_is_me && alive && !run_remotely
}

/// Rule 2: the car's side axis in the world, from its heading (radians, 0 north,
/// counter-clockwise: the car faces `(-sin h, cos h)`, so its side is
/// `(cos h, sin h)`).
pub fn side_axis(heading: f32) -> (f32, f32) {
    (heading.cos(), heading.sin())
}

/// How fast `v` (world x, y) goes along `axis`.
pub fn along(v: (f32, f32), axis: (f32, f32)) -> f32 {
    v.0 * axis.0 + v.1 * axis.1
}

/// Rule 2: the change in sideways speed from last frame's velocity to this
/// frame's, both measured on the same (this frame's) side axis, so the car
/// turning under its own velocity is not counted.
pub fn side_change(prev: (f32, f32), now: (f32, f32), axis: (f32, f32)) -> f32 {
    along(now, axis) - along(prev, axis)
}

/// Rule 3: the seconds between two readings, or none when they are not
/// ordered or too far apart to measure a frame.
pub fn frame_seconds(prev: Instant, now: Instant) -> Option<f32> {
    let gap = now.checked_duration_since(prev)?;
    (!gap.is_zero() && gap <= LONGEST_FRAME).then_some(gap.as_secs_f32())
}

/// Rule 3: the correction to the sideways speed: `(grip - 1) x change` (the
/// change already grows with the frame time, so it is the same at 30 and
/// 144 fps), held to 1 g times the frame time. `fade` is rule 6's, 0 to 1.
pub fn correction(grip: f32, fade: f32, change: f32, dt: f32) -> f32 {
    let cap = CAP_G * G * dt;
    ((grip - GRIP_NORMAL) * fade * change).clamp(-cap, cap)
}

/// Rule 4: above 1 the correction never pushes the slide past straight. `side`
/// is the sideways speed now, `corr` the correction.
pub fn never_past_straight(grip: f32, side: f32, corr: f32) -> f32 {
    if grip > GRIP_NORMAL && (side + corr) * side < 0.0 {
        -side
    } else {
        corr
    }
}

/// Rule 5: a reading is kept only on the ground. In the air it is dropped, so
/// the first frame back on the ground only takes a reading and a landing is
/// never scaled.
pub fn keep_reading<T>(reading: Option<T>, in_air: bool) -> Option<T> {
    if in_air { None } else { reading }
}

/// Rule 6: how much of the trim there is at `speed` (m/s, along the ground): 0
/// below [`SLOW_SPEED`], 1 from [`FULL_SPEED`], a straight line between. Parking,
/// a car pushed on foot and a car stopped across a slope are never nudged.
pub fn speed_fade(speed: f32) -> f32 {
    ((speed - SLOW_SPEED) / (FULL_SPEED - SLOW_SPEED)).clamp(0.0, 1.0)
}

/// Rule 8: the grip to use. While the handbrake is held, and for
/// [`HANDBRAKE_AFTER`] after, a grip above 1 counts as 1 (a handbrake turn still
/// slides the way the game makes it); a grip below 1 stays (a loose car stays
/// loose).
pub fn handbrake_grip(grip: f32, handbrake_lately: bool) -> f32 {
    if handbrake_lately {
        grip.min(GRIP_NORMAL)
    } else {
        grip
    }
}

/// Rule 8: until when the handbrake counts as lately held, given it is held
/// now or was.
pub fn handbrake_until(until: Option<Instant>, held: bool, now: Instant) -> Option<Instant> {
    if held {
        Some(now + HANDBRAKE_AFTER)
    } else {
        until
    }
}

/// Rule 9: whether a sideways `change` over `dt` seconds is a hit (a wall,
/// another car) and not the tyres: that frame is skipped and the reading
/// dropped, so a crash is never scaled.
pub fn is_hit(change: f32, dt: f32) -> bool {
    change.abs() > HIT_G * G * dt
}

/// Rule 10: only road cars. A bike leans and balances through its sideways
/// motion, and a trim could tip it; boats, aircraft and bicycles have no road
/// grip. A class not known yet is not refused (the trim itself waits for it).
pub fn road_only(class: Option<VehicleClass>) -> Result<(), &'static str> {
    match class {
        None | Some(VehicleClass::Road) => Ok(()),
        Some(_) => Err(ROAD_ONLY),
    }
}

/// Rule 11: whether SixM set this car's velocity or moved it since `seen` (a
/// spawn, a teleport, a race reset): then the velocity jumped by SixM's hand and
/// the reading is dropped. Both are [`world::write_stamp`]s of the car the trim
/// follows, the one thing [`world::watch`] counts writes for.
pub fn we_moved_it(seen: u64, now: u64) -> bool {
    seen != now
}

/// What the last frame saw: the car's ground velocity after our own write (so
/// our correction is not counted as the tyres' next frame), and when.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Reading {
    v: (f32, f32),
    at: Instant,
}

/// What the trim keeps for the car driven. Nothing here is stored on the car.
#[derive(Clone, Copy, Debug, Default)]
pub struct Slide {
    car: Option<Guid>,
    last: Option<Reading>,
    handbrake_until: Option<Instant>,
    stamp: u64,
}

/// What the game said about the car this frame.
#[derive(Clone, Copy, Debug)]
pub struct Frame {
    /// The velocity in the world, x, y and z.
    pub velocity: (f32, f32, f32),
    /// The car's heading in radians.
    pub heading: f32,
    pub in_air: bool,
    pub handbrake: bool,
    /// [`world::write_stamp`] of the car now.
    pub stamp: u64,
}

impl Slide {
    /// Rule 12: the trim stops. Nothing was put on the car, so nothing is put
    /// back; it only forgets what it saw, and SixM's writes are no longer
    /// counted for it.
    pub fn release(&mut self) {
        if self.car.is_some() {
            world::watch(None);
        }
        *self = Slide::default();
    }

    /// The car trimmed now, if any.
    pub fn car(&self) -> Option<Guid> {
        self.car
    }

    /// Takes up `car`; a different one starts clean, and from now on SixM's
    /// writes to it (and to nothing else) are counted for rule 11.
    fn follow(&mut self, car: Guid) {
        if self.car != Some(car) {
            *self = Slide {
                car: Some(car),
                ..Slide::default()
            };
            world::watch(Some(car));
        }
    }
}

/// One frame of the trim for the car `s` follows, with `grip` (not 1.0): the
/// velocity to write, or `None` for no write. The rules, in order:
///
/// 1. only the car this game's player drives and this game runs ([`ours`]; the
///    caller);
/// 2. the sideways change is measured on the car's side axis ([`side_change`]);
/// 3. the correction is `(grip - 1) x change`, capped at 1 g times the frame
///    time ([`correction`]);
/// 4. above 1 it never pushes past straight ([`never_past_straight`]);
/// 5. in the air nothing is done and the reading is dropped ([`keep_reading`]);
/// 6. below 3 m/s off, full from 6 ([`speed_fade`]);
/// 7. reverse is the same (the side axis works either way round);
/// 8. while the handbrake is held, and 0.5 s after, a grip above 1 counts as 1
///    ([`handbrake_grip`]);
/// 9. a hit is skipped and the reading dropped ([`is_hit`]);
/// 10. road cars only ([`road_only`]; the caller);
/// 11. a frame where SixM set the car's velocity drops the reading
///     ([`we_moved_it`]);
/// 12. release ([`Slide::release`]).
pub fn slide_step(s: &mut Slide, grip: f32, f: &Frame, now: Instant) -> Option<(f32, f32, f32)> {
    s.handbrake_until = handbrake_until(s.handbrake_until, f.handbrake, now);
    let here = (f.velocity.0, f.velocity.1);
    // 5 and 11: no reading across the air, or across a write of SixM's.
    let moved = we_moved_it(s.stamp, f.stamp);
    s.stamp = f.stamp;
    let prev = if moved {
        None
    } else {
        keep_reading(s.last, f.in_air)
    };
    // After SixM's own write the velocity it left is the new baseline.
    s.last = if f.in_air {
        None
    } else {
        Some(Reading { v: here, at: now })
    };
    let prev = prev?;
    let dt = frame_seconds(prev.at, now)?;
    // 6: the speed along the ground.
    let fade = speed_fade(here.0.hypot(here.1));
    if fade <= 0.0 {
        return None;
    }
    // 2 and 7: the same side axis for both velocities, whichever way the car goes.
    let axis = side_axis(f.heading);
    let change = side_change(prev.v, here, axis);
    // 9: a hit is not the tyres.
    if is_hit(change, dt) {
        s.last = None;
        return None;
    }
    // 8, 3, 4.
    let lately = s.handbrake_until.is_some_and(|t| now <= t);
    let grip = handbrake_grip(grip, lately);
    let side = along(here, axis);
    let corr = never_past_straight(grip, side, correction(grip, fade, change, dt));
    if corr.abs() <= TINY {
        return None;
    }
    let out = (
        f.velocity.0 + corr * axis.0,
        f.velocity.1 + corr * axis.1,
        f.velocity.2,
    );
    // What is read next frame is compared with what was written now.
    s.last = Some(Reading {
        v: (out.0, out.1),
        at: now,
    });
    Some(out)
}

#[cfg(test)]
thread_local! {
    /// What the game would say of the car driven, when a test sets it: its
    /// class, and whether the handbrake is held.
    static FAKE: std::cell::Cell<Option<Option<VehicleClass>>> = const { std::cell::Cell::new(None) };
    static FAKE_HANDBRAKE: std::cell::Cell<Option<Option<bool>>> = const { std::cell::Cell::new(None) };
}

/// A test says what class the game would give the car driven.
#[cfg(test)]
pub fn fake_class(class: Option<VehicleClass>) {
    FAKE.set(Some(class));
}

/// A test says what the game would: the class of the car, read afresh at once
/// as for another car, and its handbrake.
#[cfg(test)]
pub fn fake_game(class: Option<VehicleClass>, handbrake: Option<bool>) {
    FAKE.set(Some(class));
    FAKE_HANDBRAKE.set(Some(handbrake));
    KIND.with_borrow_mut(|k| *k = Kind::default());
}

/// The class of `car`, from the game.
fn class_of(car: Guid) -> Option<VehicleClass> {
    #[cfg(test)]
    if let Some(class) = FAKE.get() {
        return class;
    }
    carinput::vehicle_class(car)
}

/// The class of `car` now, read again only as [`kind`] says.
fn class_now(car: Guid, now: Instant) -> Option<VehicleClass> {
    KIND.with_borrow_mut(|k| kind(k, car, now, class_of))
}

/// Whether the handbrake of `car` is held now (none when it cannot be read).
fn handbrake_of(car: Guid) -> Option<bool> {
    #[cfg(test)]
    if let Some(hb) = FAKE_HANDBRAKE.get() {
        return hb;
    }
    carinput::read_inputs(car).map(|i| i.handbrake)
}

/// What `car.tune` keeps of `tune` for the vehicle the player drives now, and
/// why part of it does not go on ([`checked`]).
pub fn check(m: &Mod, view: Option<&View>, tune: Tune) -> (Tune, Option<&'static str>) {
    let class = driven(m, view).map(|car| class_now(car, Instant::now()));
    checked(tune, class)
}

/// The car to trim and its grip, or none (no read, no write, nothing held).
/// `car` is only ever a car this game runs ([`driven`], rule 1), so a car
/// another game runs, a copy of someone else's car, never gets here: its grip
/// is whatever the game that runs it made, and it is not corrected twice.
fn trim_target(car: Option<Guid>, grip: Option<f32>) -> Option<(Guid, f32)> {
    Some((car?, grip.filter(|g| *g != GRIP_NORMAL)?))
}

/// Once a tick: the trim for the car driven, with `grip` (none or 1.0 means
/// no trim, no read and no write).
fn trim(m: &Mod, car: Option<Guid>, grip: Option<f32>, now: Instant) {
    let Some((car, grip)) = trim_target(car, grip) else {
        SLIDE.with_borrow_mut(Slide::release);
        return;
    };
    let mut slide = SLIDE.with_borrow(|s| *s);
    slide.follow(car);
    let wrote = (|| {
        // Rule 10: a car of a class we cannot tell yet, or not a road car, is
        // left alone; a class read as anything else is read again each second.
        if class_now(car, now) != Some(VehicleClass::Road) {
            slide.last = None;
            return None;
        }
        let (Some(handbrake), Some(v), Some(heading)) = (
            handbrake_of(car),
            world::velocity_read(m, car),
            game::heading(m, car),
        ) else {
            slide.last = None;
            return None;
        };
        let frame = Frame {
            velocity: (v.x, v.y, v.z),
            heading,
            in_air: world::is_in_air(m, car),
            handbrake,
            stamp: world::write_stamp(car),
        };
        let out = slide_step(&mut slide, grip, &frame, now)?;
        world::set_velocity(m, car, larp_mod_api::Vector3::new(out.0, out.1, out.2)).then_some(out)
    })();
    if wrote.is_some() {
        // Our own write is not SixM moving the car, for rule 11.
        slide.stamp = world::write_stamp(car);
    }
    SLIDE.with_borrow_mut(|s| *s = slide);
}

/// Each resource's tune, oldest first: for each field the newest one that
/// sets it wins. One for the whole game, not per thread: a script's call can
/// come on another thread than the tick that puts the tune on the car (the
/// console's `eval` does; found in the game check of PR 424).
#[cfg(not(test))]
static HELD: std::sync::Mutex<Vec<(String, Tune)>> = std::sync::Mutex::new(Vec::new());

#[cfg(not(test))]
fn with_held<R>(f: impl FnOnce(&mut Vec<(String, Tune)>) -> R) -> R {
    f(&mut HELD.lock().unwrap_or_else(|e| e.into_inner()))
}

// Tests run side by side on their own threads: each keeps its own.
#[cfg(test)]
thread_local! {
    static HELD: RefCell<Vec<(String, Tune)>> = const { RefCell::new(Vec::new()) };
}

#[cfg(test)]
fn with_held<R>(f: impl FnOnce(&mut Vec<(String, Tune)>) -> R) -> R {
    HELD.with_borrow_mut(f)
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
    static SLIDE: RefCell<Slide> = RefCell::new(Slide::default());
    static KIND: RefCell<Kind> = RefCell::new(Kind::default());
}

/// `owner`'s tune is `tune`; an empty one gives it up.
pub fn set(owner: &str, tune: Tune) {
    with_held(|h| {
        h.retain(|(o, _)| o != owner);
        if !tune.is_empty() {
            h.push((owner.to_owned(), tune));
        }
    });
}

/// A resource stops or fails to start: its tune goes, and the next
/// [`tick`] takes it off the car.
pub fn release(owner: &str) {
    set(owner, Tune::default());
}

/// The tune now: each field from the newest tune that has it.
pub fn wanted() -> Tune {
    with_held(|h| Tune {
        power: h.iter().rev().find_map(|(_, t)| t.power),
        top: h.iter().rev().find_map(|(_, t)| t.top),
        grip: h.iter().rev().find_map(|(_, t)| t.grip),
    })
}

/// The car the player drives and our game runs: the driver's seat of a car
/// that is alive, and not one another player is driving.
fn driven(m: &Mod, view: Option<&View>) -> Option<Guid> {
    let view = view?;
    view.id?;
    let me = game::player_ped(m)?;
    let car = world::vehicle_of(m, me)?;
    let driver = world::seat_occupant(m, car, -1) == Some(Some(me));
    // The cheap reads first: `ours` is the rule, the order only saves calls.
    if !driver {
        return None;
    }
    let remote = ride::is_remotely_driven(m, view, car, objects::object_id_for_vehicle(car));
    ours(driver, damage::alive(m, car), remote).then_some(car)
}

fn make(m: &Mod, call: Call) {
    let (native, car, value) = match call {
        Call::Power(c, v) => (n::SET_VEHICLE_CHEAT_POWER_INCREASE, c, v),
        Call::Top(c, v) => (n::MODIFY_VEHICLE_TOP_SPEED, c, v),
    };
    // A car that is gone has nothing to put back, and a game without the
    // function is left alone.
    if m.native_exists(native) && world::exists(m, car) {
        m.call(native, &Args::new().guid(car).float(value));
    }
}

/// Once a tick: puts the tune on the car driven and takes it off the one left.
pub fn tick(m: &Mod, view: Option<&View>, now: Instant) {
    let want = wanted();
    let idle = STATE.with_borrow(|s| s.0.car.is_none()) && SLIDE.with_borrow(|s| s.car().is_none());
    if want.is_empty() && idle {
        return;
    }
    let car = driven(m, view);
    // A boat, an aircraft, a bicycle, a train or a class not known yet gets
    // no power or top speed: for them it counts as no car.
    let powered_car = car.filter(|car| powered(class_now(*car, now)));
    for call in STATE.with_borrow_mut(|s| step(s, powered_car, want, now)) {
        make(m, call);
    }
    trim(m, car, want.grip, now);
}

/// Everything goes, now (leaving a server, sixm unloading).
pub fn clear(m: &Mod) {
    with_held(|h| h.clear());
    let calls = STATE.with_borrow_mut(|s| step(s, None, Tune::default(), Instant::now()));
    for call in calls {
        make(m, call);
    }
    SLIDE.with_borrow_mut(Slide::release);
    KIND.with_borrow_mut(|k| *k = Kind::default());
}

#[cfg(test)]
pub fn forget() {
    with_held(|h| h.clear());
    STATE.with_borrow_mut(|s| *s = State::default());
    SLIDE.with_borrow_mut(Slide::release);
    KIND.with_borrow_mut(|k| *k = Kind::default());
    FAKE.set(None);
    FAKE_HANDBRAKE.set(None);
    world::watch(None);
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: Guid = Guid { low: 1, high: 1 };
    const B: Guid = Guid { low: 2, high: 1 };

    fn both(power: f32, top: f32) -> Tune {
        Tune {
            power: Some(power),
            top: Some(top),
            grip: None,
        }
    }

    fn ms(t0: Instant, ms: u64) -> Instant {
        t0 + Duration::from_millis(ms)
    }

    #[test]
    fn power_is_called_as_the_multiple_minus_one() {
        assert_eq!(power_stored(1.0), 0.0);
        assert_eq!(power_stored(2.0), 1.0);
        assert_eq!(power_stored(0.5), -0.5);
        assert_eq!(power_stored(3.0), 2.0);
        assert_eq!(power_stored(99.0), 2.0, "pulled in");
        assert_eq!(power_stored(-4.0), -0.5, "pulled in");
    }

    #[test]
    fn nothing_set_means_nothing_called() {
        let (mut s, t0) = (State::default(), Instant::now());
        for i in 0..5 {
            assert!(step(&mut s, Some(A), Tune::default(), ms(t0, i * 700)).is_empty());
        }
        assert!(step(&mut s, None, Tune::default(), t0).is_empty());
    }

    #[test]
    fn a_tune_goes_on_at_once_and_again_each_second() {
        let (mut s, t0) = (State::default(), Instant::now());
        assert_eq!(
            step(&mut s, Some(A), both(2.0, -20.0), t0),
            vec![Call::Power(A, 1.0), Call::Top(A, -20.0)]
        );
        assert!(step(&mut s, Some(A), both(2.0, -20.0), ms(t0, 16)).is_empty());
        assert!(step(&mut s, Some(A), both(2.0, -20.0), ms(t0, 999)).is_empty());
        assert_eq!(
            step(&mut s, Some(A), both(2.0, -20.0), ms(t0, 1000)),
            vec![Call::Power(A, 1.0), Call::Top(A, -20.0)]
        );
        assert!(step(&mut s, Some(A), both(2.0, -20.0), ms(t0, 1500)).is_empty());
    }

    #[test]
    fn a_changed_value_is_given_at_once_and_only_the_field_that_changed() {
        let (mut s, t0) = (State::default(), Instant::now());
        step(&mut s, Some(A), both(2.0, 10.0), t0);
        assert_eq!(
            step(&mut s, Some(A), both(2.5, 10.0), ms(t0, 16)),
            vec![Call::Power(A, 1.5)]
        );
        assert_eq!(
            step(&mut s, Some(A), both(2.5, 30.0), ms(t0, 32)),
            vec![Call::Top(A, 30.0)]
        );
    }

    #[test]
    fn a_field_never_set_is_never_called() {
        let (mut s, t0) = (State::default(), Instant::now());
        let power_only = Tune {
            power: Some(2.0),
            top: None,
            grip: None,
        };
        assert_eq!(
            step(&mut s, Some(A), power_only, t0),
            vec![Call::Power(A, 1.0)]
        );
        // Taking the tune off puts back power and does not touch the top speed.
        assert_eq!(
            step(&mut s, Some(A), Tune::default(), ms(t0, 16)),
            vec![Call::Power(A, NORMAL_POWER_STORED)]
        );
        assert!(step(&mut s, Some(A), Tune::default(), ms(t0, 32)).is_empty());
    }

    #[test]
    fn leaving_the_car_puts_back_the_cars_own_values_once() {
        let (mut s, t0) = (State::default(), Instant::now());
        step(&mut s, Some(A), both(2.0, 40.0), t0);
        assert_eq!(
            step(&mut s, None, both(2.0, 40.0), ms(t0, 16)),
            vec![Call::Power(A, 0.0), Call::Top(A, 0.0)]
        );
        // Nothing more while on foot, however long.
        assert!(step(&mut s, None, both(2.0, 40.0), ms(t0, 5000)).is_empty());
        assert!(step(&mut s, None, both(2.0, 40.0), ms(t0, 10_000)).is_empty());
    }

    #[test]
    fn getting_back_in_applies_it_again_and_another_car_gets_it_too() {
        let (mut s, t0) = (State::default(), Instant::now());
        step(&mut s, Some(A), both(2.0, 40.0), t0);
        step(&mut s, None, both(2.0, 40.0), ms(t0, 16));
        assert_eq!(
            step(&mut s, Some(A), both(2.0, 40.0), ms(t0, 32)),
            vec![Call::Power(A, 1.0), Call::Top(A, 40.0)]
        );
        // Straight into another car: the first is let go, the second tuned.
        assert_eq!(
            step(&mut s, Some(B), both(2.0, 40.0), ms(t0, 48)),
            vec![
                Call::Power(A, 0.0),
                Call::Top(A, 0.0),
                Call::Power(B, 1.0),
                Call::Top(B, 40.0)
            ]
        );
    }

    #[test]
    fn clearing_while_driving_puts_back_at_once() {
        let (mut s, t0) = (State::default(), Instant::now());
        step(&mut s, Some(A), both(2.0, 40.0), t0);
        assert_eq!(
            step(&mut s, Some(A), Tune::default(), ms(t0, 16)),
            vec![Call::Power(A, 0.0), Call::Top(A, 0.0)]
        );
        assert!(step(&mut s, Some(A), Tune::default(), ms(t0, 2000)).is_empty());
    }

    #[test]
    fn only_road_cars_and_motorbikes_are_powered() {
        use VehicleClass::*;
        for class in [Road, Bike] {
            assert!(powered(Some(class)), "{class:?}");
            assert_eq!(power_refusal(Some(class)), None);
        }
        for class in [Boat, Heli, Plane, Other] {
            assert!(!powered(Some(class)), "{class:?}");
            assert_eq!(power_refusal(Some(class)), Some(POWER_ROAD_ONLY));
        }
        // Not known yet: nothing goes on, and no reason is given for it.
        assert!(!powered(None));
        assert_eq!(power_refusal(None), None);
    }

    #[test]
    fn a_class_is_read_once_for_a_road_car_and_each_second_otherwise() {
        let (mut k, t0) = (Kind::default(), Instant::now());
        let reads = std::cell::Cell::new(0);
        let read = |class: Option<VehicleClass>| {
            let reads = &reads;
            move |_: Guid| {
                reads.set(reads.get() + 1);
                class
            }
        };
        // Read as gone (Other) while getting in: read again a second later.
        let other = Some(VehicleClass::Other);
        assert_eq!(kind(&mut k, A, t0, read(other)), other);
        assert_eq!(kind(&mut k, A, ms(t0, 500), read(other)), other);
        assert_eq!(reads.get(), 1, "not again within the second");
        let road = Some(VehicleClass::Road);
        assert_eq!(kind(&mut k, A, ms(t0, 1000), read(road)), road);
        assert_eq!(reads.get(), 2);
        // A road car is not read again, however long.
        assert_eq!(kind(&mut k, A, ms(t0, 60_000), read(None)), road);
        assert_eq!(reads.get(), 2);
        // Another car is read at once; one that could not be read is tried again.
        assert_eq!(kind(&mut k, B, ms(t0, 60_016), read(None)), None);
        assert_eq!(kind(&mut k, B, ms(t0, 60_032), read(road)), None);
        assert_eq!(kind(&mut k, B, ms(t0, 61_016), read(Some(VehicleClass::Bike))), Some(VehicleClass::Bike));
        assert_eq!(reads.get(), 4);
    }

    #[test]
    fn out_of_a_road_car_only_a_grip_other_than_one_is_dropped() {
        use VehicleClass::*;
        let t = |power: Option<f32>, grip: Option<f32>| Tune { power, top: None, grip };
        let all = t(Some(2.0), Some(1.3));
        // On foot, in a road car, or a class not known yet: kept whole.
        for class in [None, Some(None), Some(Some(Road))] {
            assert_eq!(checked(all, class), (all, None), "{class:?}");
        }
        // A bike: the grip goes, the power stays.
        assert_eq!(checked(all, Some(Some(Bike))), (t(Some(2.0), None), Some(ROAD_ONLY)));
        // A boat: the grip goes, the power is kept for the next road car.
        assert_eq!(checked(all, Some(Some(Boat))), (t(Some(2.0), None), Some(BOTH_ROAD_ONLY)));
        assert_eq!(checked(t(None, Some(1.3)), Some(Some(Boat))), (Tune::default(), Some(ROAD_ONLY)));
        assert_eq!(checked(t(Some(2.0), None), Some(Some(Boat))), (t(Some(2.0), None), Some(POWER_ROAD_ONLY)));
        // A grip of 1.0 changes nothing, so it is never dropped.
        let one = t(None, Some(1.0));
        assert_eq!(checked(one, Some(Some(Bike))), (one, None));
        assert_eq!(checked(one, Some(Some(Plane))), (one, None));
    }

    #[test]
    fn the_numbers_are_clamped_and_a_mistake_is_refused() {
        let l = mlua::Lua::new();
        let p = |code: &str| parse(&l.load(code).eval::<Value>().unwrap());
        assert_eq!(p("nil"), Ok(Tune::default()));
        assert_eq!(p("{}"), Ok(Tune::default()));
        assert_eq!(p("{power = 2, top = 25}"), Ok(both(2.0, 25.0)));
        assert_eq!(p("{power = 99, top = 1e9}"), Ok(both(POWER_MAX, TOP_MAX)));
        assert_eq!(p("{power = -3, top = -1e9}"), Ok(both(POWER_MIN, TOP_MIN)));
        assert_eq!(
            p("{power = 0}"),
            Ok(Tune {
                power: Some(POWER_MIN),
                top: None,
                grip: None
            })
        );
        assert_eq!(
            p("{top = 7}"),
            Ok(Tune {
                power: None,
                top: Some(7.0),
                grip: None
            })
        );
        for bad in [
            "true",
            "5",
            "\"fast\"",
            "{power = \"2\"}",
            "{power = true}",
            "{power = 0/0}",
            "{top = math.huge}",
            "{top = -math.huge}",
            "{power = {}}",
        ] {
            assert_eq!(p(bad), Err(HELP.into()), "{bad}");
        }
    }

    #[test]
    fn each_resource_keeps_its_own_tune_and_the_newest_field_wins() {
        forget();
        assert!(wanted().is_empty());
        set("garage", both(2.0, 10.0));
        set(
            "race",
            Tune {
                power: Some(1.5),
                top: None,
                grip: None,
            },
        );
        assert_eq!(wanted(), both(1.5, 10.0), "the field it leaves out stays");
        // Both set by both: the newest one's, for power and for top speed.
        set("race", both(1.5, 30.0));
        assert_eq!(wanted(), both(1.5, 30.0));
        release("race");
        assert_eq!(wanted(), both(2.0, 10.0));
        set("garage", Tune::default());
        assert!(wanted().is_empty());
        release("nobody");
        forget();
    }

    // ---- grip: one test per rule ----

    /// A car heading north (side axis +x) at 60 km/h and what one 60 fps frame
    /// of a 1 g turn does to it.
    const DT: f32 = 1.0 / 60.0;
    const ONE_G: f32 = G * DT;

    fn frame_at(vx: f32, vy: f32) -> Frame {
        Frame {
            velocity: (vx, vy, 0.0),
            heading: 0.0,
            in_air: false,
            handbrake: false,
            stamp: 0,
        }
    }

    /// Runs `grip` over a first frame (a reading) and a second with the
    /// sideways speed `change` higher: what the second writes.
    fn two_frames(grip: f32, speed: f32, change: f32) -> Option<(f32, f32, f32)> {
        let (mut s, t0) = (Slide::default(), Instant::now());
        assert_eq!(slide_step(&mut s, grip, &frame_at(0.0, speed), t0), None);
        let at = t0 + Duration::from_secs_f32(DT);
        slide_step(&mut s, grip, &frame_at(change, speed), at)
    }

    #[test]
    fn rule_1_only_the_car_we_drive_and_run_is_trimmed() {
        assert!(ours(true, true, false));
        assert!(!ours(false, true, false), "not the driver's seat");
        assert!(!ours(true, false, false), "a wreck");
        assert!(!ours(true, true, true), "another game runs it");
    }

    /// A car this game does not run (another game runs it, or it is a copy of
    /// someone else's car) is never given the grip correction, whatever grip
    /// is set: no car is chosen for the trim, so the trim reads and writes
    /// nothing and gives up what it held.
    #[test]
    fn a_car_this_game_does_not_run_never_gets_the_grip_correction() {
        // Rule 1 over every way a car can be someone else's to run.
        let driven = |driver, alive, remote| ours(driver, alive, remote).then_some(A);
        for (driver, alive, remote) in [
            (true, true, true),
            (true, false, true),
            (false, true, true),
            (false, true, false),
            (true, false, false),
        ] {
            assert_eq!(driven(driver, alive, remote), None);
            for g in [GRIP_MIN, 0.9, 1.2, GRIP_MAX] {
                assert_eq!(trim_target(driven(driver, alive, remote), Some(g)), None);
            }
        }
        // The same grip on the car this game runs is applied.
        assert_eq!(
            trim_target(driven(true, true, false), Some(1.2)),
            Some((A, 1.2))
        );
        // A trim that was on a car which a copy now replaces lets go of it.
        let mut s = Slide::default();
        s.follow(A);
        assert_eq!(s.car(), Some(A));
        assert_eq!(trim_target(driven(true, true, true), Some(1.2)), None);
        s.release();
        assert_eq!(s.car(), None);
    }

    #[test]
    fn a_grip_of_one_or_none_picks_no_car_to_trim() {
        assert_eq!(trim_target(Some(A), None), None);
        assert_eq!(trim_target(Some(A), Some(GRIP_NORMAL)), None);
        assert_eq!(trim_target(None, Some(1.2)), None);
    }

    #[test]
    fn rule_2_the_sideways_change_is_on_the_cars_side_axis() {
        let (x, y) = side_axis(0.0);
        assert!(
            (x - 1.0).abs() < 1e-6 && y.abs() < 1e-6,
            "north: the side is +x"
        );
        let (x, y) = side_axis(std::f32::consts::FRAC_PI_2);
        assert!(
            x.abs() < 1e-6 && (y - 1.0).abs() < 1e-6,
            "facing west: the side is +y"
        );
        let axis = side_axis(0.0);
        assert!((side_change((0.2, 16.0), (0.5, 16.0), axis) - 0.3).abs() < 1e-6);
        // Going faster along the car is no sideways change.
        assert!(side_change((0.0, 16.0), (0.0, 17.0), axis).abs() < 1e-6);
        // The car turned a quarter between frames: its velocity is the same, the
        // axis is the new one for both readings, so nothing is counted.
        let axis = side_axis(0.3);
        assert!(side_change((1.0, 15.0), (1.0, 15.0), axis).abs() < 1e-6);
    }

    #[test]
    fn rule_3_the_correction_scales_the_change_and_is_capped_at_one_g_a_frame() {
        let small = 0.4 * ONE_G;
        assert!((correction(1.5, 1.0, small, DT) - 0.5 * small).abs() < 1e-6);
        assert!((correction(0.4, 1.0, small, DT) + 0.6 * small).abs() < 1e-6);
        assert_eq!(correction(1.0, 1.0, small, DT), 0.0);
        // Capped, both ways.
        assert!((correction(1.5, 1.0, 10.0, DT) - ONE_G).abs() < 1e-6);
        assert!((correction(0.4, 1.0, 10.0, DT) + ONE_G).abs() < 1e-6);
        // The same trim at 30 and 144 fps, since the change grows with the frame.
        for fps in [30.0_f32, 60.0, 144.0] {
            let dt = 1.0 / fps;
            let change = 1.0 * G * dt;
            let per_second = correction(1.5, 1.0, change, dt) * fps;
            assert!((per_second - 0.5 * G).abs() < 0.01, "{fps}: {per_second}");
        }
        // A frame is a gap of 1 ms to a quarter second, in order.
        let t0 = Instant::now();
        assert!(frame_seconds(t0, t0).is_none());
        assert!(frame_seconds(t0 + Duration::from_secs(1), t0).is_none());
        assert!(frame_seconds(t0, t0 + Duration::from_millis(300)).is_none());
        assert!((frame_seconds(t0, t0 + Duration::from_millis(16)).unwrap() - 0.016).abs() < 1e-6);
    }

    #[test]
    fn rule_4_above_one_it_never_pushes_the_slide_past_straight() {
        // 0.05 m/s sideways, a correction that would take it to -0.05.
        assert_eq!(
            never_past_straight(1.5, 0.05, -0.1),
            -0.05,
            "stops at straight"
        );
        assert_eq!(
            never_past_straight(1.5, 0.05, 0.1),
            0.1,
            "away from straight is fine"
        );
        assert_eq!(
            never_past_straight(1.5, 0.05, -0.02),
            -0.02,
            "short of straight is fine"
        );
        // Below one the correction may take it either way: it is a loosening.
        assert_eq!(never_past_straight(0.4, 0.05, -0.1), -0.1);
        // End to end: a slide of 0.01 whose change is back toward straight is not overshot.
        let (mut s, t0) = (Slide::default(), Instant::now());
        slide_step(&mut s, 1.5, &frame_at(0.05, 16.0), t0);
        let out = slide_step(
            &mut s,
            1.5,
            &frame_at(0.01, 16.0),
            t0 + Duration::from_millis(16),
        );
        assert!(out.is_none_or(|v| v.0 >= -1e-6), "{out:?}");
    }

    #[test]
    fn rule_5_in_the_air_the_reading_is_dropped_and_the_landing_is_never_scaled() {
        assert_eq!(keep_reading(Some(3), false), Some(3));
        assert_eq!(keep_reading(Some(3), true), None);
        let (mut s, t0) = (Slide::default(), Instant::now());
        let ms = |n| t0 + Duration::from_millis(n);
        slide_step(&mut s, 1.5, &frame_at(0.0, 16.0), ms(0));
        let air = Frame {
            in_air: true,
            ..frame_at(0.3, 16.0)
        };
        assert_eq!(slide_step(&mut s, 1.5, &air, ms(16)), None);
        // The landing: a big sideways change, only taken as a reading.
        assert_eq!(slide_step(&mut s, 1.5, &frame_at(1.0, 16.0), ms(32)), None);
        // And the next frame is trimmed as usual.
        assert!(slide_step(&mut s, 1.5, &frame_at(1.0 + 0.1, 16.0), ms(48)).is_some());
    }

    #[test]
    fn rule_6_below_3_m_s_nothing_and_a_fade_in_to_6() {
        assert_eq!(speed_fade(0.0), 0.0);
        assert_eq!(speed_fade(2.99), 0.0);
        assert_eq!(speed_fade(3.0), 0.0);
        assert!((speed_fade(4.5) - 0.5).abs() < 1e-6);
        assert_eq!(speed_fade(6.0), 1.0);
        assert_eq!(speed_fade(40.0), 1.0);
        assert_eq!(two_frames(1.5, 2.5, 0.1), None, "parking pace");
        let half = two_frames(1.5, 4.5, 0.1).unwrap().0 - 0.1;
        let full = two_frames(1.5, 8.0, 0.1).unwrap().0 - 0.1;
        assert!((half - 0.5 * full).abs() < 1e-3, "half way: half the trim");
    }

    #[test]
    fn rule_7_reverse_is_trimmed_the_same_way() {
        // The same sideways change, the car going backwards and the axis the
        // other way round (it faces the other way): the same correction.
        let fwd = two_frames(1.5, 16.0, 0.1).unwrap();
        let (mut s, t0) = (Slide::default(), Instant::now());
        let back = |vx: f32| Frame {
            heading: std::f32::consts::PI,
            ..frame_at(vx, -16.0)
        };
        slide_step(&mut s, 1.5, &back(0.0), t0);
        let out = slide_step(&mut s, 1.5, &back(-0.1), t0 + Duration::from_secs_f32(DT)).unwrap();
        assert!((out.0 + fwd.0).abs() < 1e-5, "{out:?} against {fwd:?}");
        assert_eq!(out.1, -16.0);
    }

    #[test]
    fn rule_8_the_handbrake_makes_a_grip_above_one_count_as_one() {
        assert_eq!(handbrake_grip(1.5, true), 1.0);
        assert_eq!(handbrake_grip(1.5, false), 1.5);
        assert_eq!(handbrake_grip(0.4, true), 0.4, "a loose car stays loose");
        let t0 = Instant::now();
        assert_eq!(handbrake_until(None, false, t0), None);
        assert_eq!(handbrake_until(None, true, t0), Some(t0 + HANDBRAKE_AFTER));
        let held = Some(t0 + Duration::from_secs(1));
        assert_eq!(
            handbrake_until(held, false, t0 + Duration::from_secs(5)),
            held,
            "not shortened"
        );
        // End to end, with the half second after.
        let (mut s, ms) = (Slide::default(), |n| t0 + Duration::from_millis(n));
        let hb = Frame {
            handbrake: true,
            ..frame_at(0.0, 16.0)
        };
        slide_step(&mut s, 1.5, &hb, ms(0));
        let hb = Frame {
            handbrake: true,
            ..frame_at(0.1, 16.0)
        };
        assert_eq!(slide_step(&mut s, 1.5, &hb, ms(16)), None, "held");
        // Frames 16 ms apart through the half second after the handbrake went off.
        let hb_off = Frame {
            handbrake: false,
            ..frame_at(0.2, 16.0)
        };
        assert_eq!(slide_step(&mut s, 1.5, &hb_off, ms(32)), None, "just after");
        for n in 3..=31 {
            let f = frame_at(0.1 * n as f32, 16.0);
            assert_eq!(
                slide_step(&mut s, 1.5, &f, ms(n * 16)),
                None,
                "within it: {n}"
            );
        }
        assert!(
            slide_step(&mut s, 1.5, &frame_at(3.3, 16.0), ms(33 * 16)).is_some(),
            "then it trims"
        );
    }

    #[test]
    fn rule_9_a_sideways_change_too_big_for_tyres_is_a_hit_and_skipped() {
        assert!(!is_hit(2.4 * ONE_G, DT));
        assert!(is_hit(2.6 * ONE_G, DT));
        assert!(is_hit(-2.6 * ONE_G, DT), "either side");
        assert_eq!(two_frames(1.5, 16.0, 3.0 * ONE_G), None);
        assert!(two_frames(1.5, 16.0, 1.0 * ONE_G).is_some());
        // The reading starts again after the hit.
        let (mut s, t0) = (Slide::default(), Instant::now());
        slide_step(&mut s, 1.5, &frame_at(0.0, 16.0), t0);
        let t1 = t0 + Duration::from_millis(16);
        assert_eq!(slide_step(&mut s, 1.5, &frame_at(2.0, 16.0), t1), None);
        let t2 = t1 + Duration::from_millis(16);
        assert_eq!(
            slide_step(&mut s, 1.5, &frame_at(2.1, 16.0), t2),
            None,
            "only a reading"
        );
    }

    #[test]
    fn rule_10_road_cars_only() {
        assert_eq!(road_only(Some(VehicleClass::Road)), Ok(()));
        assert_eq!(
            road_only(None),
            Ok(()),
            "not known yet: the trim waits for it"
        );
        for other in [
            VehicleClass::Bike,
            VehicleClass::Boat,
            VehicleClass::Heli,
            VehicleClass::Plane,
            VehicleClass::Other,
        ] {
            assert_eq!(
                road_only(Some(other)),
                Err("grip: road cars only"),
                "{other:?}"
            );
        }
    }

    #[test]
    fn rule_11_a_frame_where_sixm_moved_the_car_drops_the_reading() {
        assert!(!we_moved_it(0, 0));
        assert!(!we_moved_it(7, 7));
        assert!(we_moved_it(7, 8));
        assert!(we_moved_it(0, 1), "the first write ever");
        let (mut s, t0) = (Slide::default(), Instant::now());
        slide_step(&mut s, 1.5, &frame_at(0.0, 16.0), t0);
        let t1 = t0 + Duration::from_millis(16);
        // SixM wrote to the car since (stamp 1): this frame only reads.
        let moved = Frame {
            stamp: 1,
            ..frame_at(0.1, 16.0)
        };
        assert_eq!(slide_step(&mut s, 1.5, &moved, t1), None);
        let next = Frame {
            stamp: 1,
            ..frame_at(0.2, 16.0)
        };
        assert!(slide_step(&mut s, 1.5, &next, t1 + Duration::from_millis(16)).is_some());
    }

    #[test]
    fn rule_12_release_forgets_everything_and_puts_nothing_back() {
        let (mut s, t0) = (Slide::default(), Instant::now());
        s.follow(A);
        slide_step(&mut s, 1.5, &frame_at(0.0, 16.0), t0);
        assert_eq!(s.car(), Some(A));
        s.release();
        assert_eq!(s.car(), None);
        // The next frame is a first frame again.
        let out = slide_step(
            &mut s,
            1.5,
            &frame_at(0.1, 16.0),
            t0 + Duration::from_millis(16),
        );
        assert_eq!(out, None);
        // Another car starts clean.
        s.follow(A);
        s.follow(B);
        assert_eq!(s.car(), Some(B));
        // And the trim has no call to put a value back: `Call` is still only power and top.
        let none: Vec<Call> = step(&mut State::default(), None, Tune::default(), t0);
        assert!(none.is_empty());
    }

    #[test]
    fn a_grip_of_one_or_none_is_not_a_tune_that_calls_the_game() {
        assert!(Tune::default().is_empty());
        let t = Tune {
            grip: Some(1.0),
            ..Tune::default()
        };
        assert!(!t.is_empty(), "it is a tune, and reads back");
        // The power and top speed step is unaffected by a grip.
        let (mut s, t0) = (State::default(), Instant::now());
        assert!(step(&mut s, Some(A), t, t0).is_empty());
    }

    #[test]
    fn the_grip_range_is_point_four_to_one_and_a_half() {
        let l = mlua::Lua::new();
        let p = |code: &str| parse(&l.load(code).eval::<Value>().unwrap());
        assert_eq!(p("{grip = 1}").unwrap().grip, Some(1.0));
        assert_eq!(p("{grip = 9}").unwrap().grip, Some(GRIP_MAX));
        assert_eq!(p("{grip = 0}").unwrap().grip, Some(GRIP_MIN));
        assert_eq!(p("{grip = -3}").unwrap().grip, Some(GRIP_MIN));
        assert_eq!(p("{power = 2}").unwrap().grip, None);
        assert_eq!(p("{grip = 'x'}"), Err(HELP.into()));
        assert_eq!(p("{grip = 0/0}"), Err(HELP.into()));
    }
}
