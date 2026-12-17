//! The driver's own inputs, so a copy of their car turns its wheels as they
//! do (even standing still) instead of as guessed from its path.
//!
//! Portions ported from GotTwoApples (https://github.com/TideOPL/GotTwoApples),
//! crates/gottwoapples-game/src/vehicle/{read,apply}.rs & docs/research/carinput/NOTES.md,
//! by TideOPL, GPL-3.0-or-later.
//!
//! Newer builds read the four resolved controls (`steering`, `throttle`,
//! `brake`, `handbrake`) from a Road/Bike vehicle's control-input component
//! ([`crate::carinput`]) and send them in [`PlayerState::driver_inputs`],
//! writing all four back on remote Road/Bike copies every frame with
//! `CI_FORCED` (`0x20000`) instead of `SET_VEHICLE_STEER_BIAS`.
//!
//! Legacy steering + handbrake are still packed into `PlayerState::aim[1]`
//! alongside damage (`crate::damage` has the other two) so old and new builds
//! still drive together, and as the fallback for aircraft, boats, and builds
//! where the control-input offsets are unavailable.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use larp_mod_api::{Args, Guid, Mod, natives as n, pad, vk};
use larp_net::{DriverInputs, PlayerState, flags};

const SENT: u32 = 1;
const HANDBRAKE: u32 = 1 << 9;
/// The front wheels' most (radians) standing still.
const LOCK: f32 = 0.6;
/// What the wheels really turn at the component's 1.0 (radians, read from a
/// car on 2026-12-14).
const FULL_LOCK: f32 = 0.758;
/// A stick this near the middle is let go.
const DEAD: f32 = 0.12;

fn pack(steer: f32, handbrake: bool) -> f32 {
    let steer = (steer.clamp(-1.0, 1.0) * 127.0).round() as i32 + 128;
    (SENT | (steer as u32) << 1 | if handbrake { HANDBRAKE } else { 0 }) as f32
}

/// (steering, -1 left to 1 right, handbrake) from a state that has them.
/// Prefers real [`PlayerState::driver_inputs`] when present (unaffected by
/// drive-by aiming), falling back to legacy `aim[1]`.
pub fn unpack(s: &PlayerState) -> Option<(f32, bool)> {
    if let Some(d) = s.driver_inputs {
        let steer = if d.steer.is_finite() { (-d.steer).clamp(-1.0, 1.0) } else { 0.0 };
        return Some((steer, d.handbrake));
    }
    let v = s.aim[1];
    let aiming = s.flags & (flags::AIMING | flags::SHOOTING) != 0;
    if aiming || v.fract() != 0.0 || !(1.0..1024.0).contains(&v) || v as u32 & SENT == 0 {
        return None;
    }
    let v = v as u32;
    let steer = ((v >> 1 & 0xFF) as i32 - 128) as f32 / 127.0;
    Some((steer.clamp(-1.0, 1.0), v & HANDBRAKE != 0))
}

/// The wire brake byte (`0..=255`) from which the service brake counts as
/// braking. Compared in wire units so the sender and every receiver agree.
const BRAKING_BYTE: u8 = 128;

/// Whether the driver is actively braking (handbrake, or service brake at
/// [`BRAKING_BYTE`] or more when [`PlayerState::driver_inputs`] is present).
/// Returns `None` when the state carries no driver input.
pub fn braking(s: &PlayerState) -> Option<bool> {
    if let Some(d) = s.driver_inputs {
        return Some(d.handbrake || d.brake_byte() >= BRAKING_BYTE);
    }
    unpack(s).map(|(_, handbrake)| handbrake)
}

/// Reads real driver controls from our Road/Bike vehicle's control component;
/// returns `None` for aircraft, boats, non-road classes, or unsupported builds.
pub fn read_inputs(m: &Mod, veh: Guid, model: u64) -> Option<DriverInputs> {
    if crate::flight::flies(m, model) || crate::flight::floats(m, model) {
        return None;
    }
    crate::carinput::read_inputs(veh)
}

/// Interpolates continuous `steer`, `throttle`, and `brake` between two
/// sampled states; `handbrake` comes from the nearer sample.
pub fn blend(a: Option<DriverInputs>, b: Option<DriverInputs>, k: f32) -> Option<DriverInputs> {
    match (a, b) {
        (Some(a), Some(b)) => {
            let t = if k.is_finite() { k.clamp(0.0, 1.0) } else { 0.0 };
            let lerp = |x: f32, y: f32| x + (y - x) * t;
            Some(DriverInputs {
                steer: lerp(a.steer, b.steer).clamp(-1.0, 1.0),
                throttle: lerp(a.throttle, b.throttle).clamp(-1.0, 1.0),
                brake: lerp(a.brake, b.brake).clamp(0.0, 1.0),
                handbrake: if t < 0.5 { a.handbrake } else { b.handbrake },
            })
        }
        (Some(a), None) if k < 0.5 => Some(a),
        (None, Some(b)) if k >= 0.5 => Some(b),
        _ => None,
    }
}

/// What we are pressing, for our car's state while we drive it.
pub fn read(m: &Mod) -> f32 {
    // Host pad/key snapshots retain physical keys during UI capture so the menus
    // can use them; those inputs are not delivered to the driving game.
    if !crate::controller::foreground() || crate::resources::holding_input() || crate::console::is_open()
        || crate::menu::is_open() || crate::nui::captures_game_input() { return 0.0; }
    let frame=crate::pad_source::sample(m);
    let stick = frame.map_or(0.0, |p| p.left_x);
    let keys = f32::from(u8::from(m.key_down(vk::key('D')))) - f32::from(u8::from(m.key_down(vk::key('A'))));
    let steer = if keys != 0.0 { keys } else if stick.abs() > DEAD { stick } else { 0.0 };
    pack(steer, m.key_down(vk::SPACE) || frame.is_some_and(|p|p.buttons & pad::RIGHT_SHOULDER != 0))
}

/// The front wheels' angle (radians, left positive) for `steer` at `speed`:
/// the game turns them less the faster the car goes.
pub fn angle(steer: f32, speed: f32) -> f32 {
    -steer * LOCK / (1.0 + speed.abs() / 20.0)
}

/// The component's steering (1.0: all the way left) for `angle`. One from a
/// stick ([`angle`]) is a share of [`LOCK`], a guessed one is what the wheels
/// really have.
fn lock_fraction(angle: f32, from_stick: bool) -> f32 {
    (angle / if from_stick { LOCK } else { FULL_LOCK }).clamp(-1.0, 1.0)
}

/// The same for a copy: its owner's own value where there is one, which the
/// game has already made less for the speed.
fn component_steering(s: &PlayerState, angle: f32) -> f32 {
    match s.driver_inputs {
        Some(d) if d.steer.is_finite() => d.steer,
        _ => lock_fraction(angle, unpack(s).is_some()),
    }
}

/// Most game-thread ticks a failed legacy handbrake release is retried.
const BRAKE_RELEASE_TRIES: u32 = 30;

/// Last *successfully dispatched* command per replica (`last`), and cars whose
/// legacy handbrake release failed (`retries`: attempts so far). None input can
/// only undo a SixM-applied hold: it is not a new drive command and must not
/// affect an unknown car.
#[derive(Default)]
struct Brakes {
    last: HashMap<Guid, bool>,
    retries: HashMap<Guid, u32>,
}
static BRAKES: Mutex<Option<Brakes>> = Mutex::new(None);

fn brake_change(last:Option<bool>, desired:Option<bool>) -> Option<bool> {
    match desired {
        Some(next) if last!=Some(next)=>Some(next),
        None if last==Some(true)=>Some(false),
        _=>None
    }
}
fn sync_brake(last:&mut HashMap<Guid,bool>, car:Guid, desired:Option<bool>, write:impl FnOnce(bool)->bool) {
    if let Some(next)=brake_change(last.get(&car).copied(),desired) {
        if write(next) {last.insert(car,next);}
    }
}
fn handbrake(m: &Mod, car: Guid, on: bool) -> bool {
    m.call(n::SET_VEHICLE_HANDBRAKE, &Args::new().guid(car).bool(on)).is_some()
}
/// Drives `car`'s legacy handbrake edge. A new command (`Some`) takes the car
/// back from a queued release; a queued release that has now gone through is
/// finished by forgetting the car.
fn drive_brake(b: &mut Brakes, car: Guid, requested: Option<bool>, write: impl FnOnce(bool) -> bool) {
    if requested.is_some() {
        b.retries.remove(&car);
    }
    sync_brake(&mut b.last, car, requested, write);
    if b.retries.contains_key(&car) && b.last.get(&car) != Some(&true) {
        b.retries.remove(&car);
        b.last.remove(&car);
    }
}
pub fn apply_brake(m:&Mod, car:Guid, requested:Option<bool>) {
    let mut guard=BRAKES.lock().unwrap_or_else(PoisonError::into_inner);
    drive_brake(guard.get_or_insert_with(Brakes::default),car,requested,|on| handbrake(m,car,on));
}
/// Releases a handbrake FasterMP engaged on `car`, then forgets the car. If the
/// native call fails the hold stays tracked and [`tick`] retries it, up to
/// [`BRAKE_RELEASE_TRIES`] attempts in all.
fn release_brake(b: &mut Brakes, car: Guid, write: impl FnOnce(bool) -> bool) {
    sync_brake(&mut b.last, car, None, write);
    if b.last.get(&car) != Some(&true) {
        b.last.remove(&car);
        b.retries.remove(&car);
        return;
    }
    let tries = b.retries.entry(car).or_insert(0);
    *tries += 1;
    if *tries >= BRAKE_RELEASE_TRIES {
        b.retries.remove(&car);
        b.last.remove(&car);
    }
}
/// One retry of every queued handbrake release.
fn retry_releases(b: &mut Brakes, mut write: impl FnMut(Guid, bool) -> bool) {
    let cars: Vec<Guid> = b.retries.keys().copied().collect();
    for car in cars {
        release_brake(b, car, |on| write(car, on));
    }
}
/// Retries failed handbrake releases, once a game-thread tick.
pub fn tick(m: &Mod) {
    let mut guard = BRAKES.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(b) = guard.as_mut() {
        retry_releases(b, |car, on| handbrake(m, car, on));
    }
}
/// Drops the cached handbrake edge without writing to the engine.
pub fn forget_brake(car:Guid) {
    if let Some(b)=BRAKES.lock().unwrap_or_else(PoisonError::into_inner).as_mut(){b.last.remove(&car);b.retries.remove(&car);}
}

/// Whether the local player drives `veh`: `None` when that is unknown (our
/// seat or the car's driver seat could not be read). `occupied` is the car
/// we sit in (`Some(None)` on foot, `None` unread); `driver_is_me` reads the
/// driver seat and is only asked when we sit in `veh`.
/// Whether the local player drives `veh` right now; `None` when that cannot be read.
pub fn local_driver_now(m: &Mod, veh: Guid) -> Option<bool> {
    let me = larp_mod_api::game::player_ped(m)?;
    crate::world::seat_occupant(m, veh, -1).map(|d| d == Some(me))
}

pub fn local_driver(occupied: Option<Option<Guid>>, veh: Guid, driver_is_me: impl FnOnce() -> Option<bool>) -> Option<bool> {
    match occupied? {
        Some(car) if car == veh => driver_is_me(),
        _ => Some(false),
    }
}

/// Whether a remote copy may be forced to its owner's inputs this frame: only
/// while the owner's updates are fresh (so old inputs are never replayed) and
/// we know the local player is not driving it (unknown counts as maybe).
pub fn may_force(fresh_owner: bool, local_driver: Option<bool>) -> bool {
    fresh_owner && local_driver == Some(false)
}

fn dispatch_controls(
    road_model: bool,
    force: bool,
    s: &PlayerState,
    guessed: f32,
    apply_component: impl FnOnce(DriverInputs) -> bool,
    release_component: impl FnOnce(bool),
    apply_legacy_brake: impl FnOnce(Option<bool>),
) -> Option<f32> {
    dispatch_controls_with(road_model, force, true, s, guessed, apply_component, release_component, apply_legacy_brake)
}

/// Whether a release may leave a stopped, engine-off car parked (handbrake on):
/// only once we know the local player is not driving it. While that is unknown
/// the release is neutral, so a local takeover is never left holding a brake.
pub fn may_leave_parked(local_driver: Option<bool>) -> bool {
    local_driver == Some(false)
}

#[allow(clippy::too_many_arguments)]
fn dispatch_controls_with(
    road_model: bool,
    force: bool,
    park_ok: bool,
    s: &PlayerState,
    guessed: f32,
    apply_component: impl FnOnce(DriverInputs) -> bool,
    release_component: impl FnOnce(bool),
    apply_legacy_brake: impl FnOnce(Option<bool>),
) -> Option<f32> {
    let leave_parked = park_ok && s.flags & flags::ENGINE == 0 && s.speed <= 1.0;
    if !force {
        // Stale owner or a local driver we cannot rule out: write no inputs,
        // and let go of any FasterMP still holds on the car.
        release_component(leave_parked);
        apply_legacy_brake(None);
        return None;
    }
    if road_model && let Some(inputs) = s.driver_inputs && apply_component(inputs) {
        // Release any legacy native handbrake FasterMP previously engaged on this car
        // before handing full control to the control component.
        apply_legacy_brake(None);
        return None;
    }
    release_component(leave_parked);

    // Fallback: steer bias + edge-tracked handbrake (real handbrake bit only).
    Some(match unpack(s) {
        Some((steer, handbrake)) => {
            apply_legacy_brake(Some(handbrake));
            angle(steer, s.speed)
        }
        None => {
            apply_legacy_brake(None);
            guessed
        }
    })
}

/// Applies driver controls to a remote vehicle copy.
///
/// Uses the vehicle's control-input component (`CI_FORCED`) on Road/Bike
/// copies when the sender sent [`PlayerState::driver_inputs`]; falls back to
/// FasterMP's `SET_VEHICLE_STEER_BIAS` + `SET_VEHICLE_HANDBRAKE` path otherwise
/// (and always for aircraft and boats), releasing any stale `carinput` hold.
/// Writes nothing, and releases what FasterMP holds, unless [`may_force`].
pub fn apply_controls(m: &Mod, veh: Guid, s: &PlayerState, guessed: f32, heading_dead_band: f32, fresh_owner: bool, local_driver: Option<bool>) {
    let road_model = !crate::flight::flies(m, s.vehicle) && !crate::flight::floats(m, s.vehicle);
    let force = may_force(fresh_owner, local_driver);
    let Some(angle) = dispatch_controls_with(
        road_model,
        force,
        may_leave_parked(local_driver),
        s,
        guessed,
        |inputs| crate::carinput::apply(m, veh, inputs),
        // Wheels that are about to be set again are not straightened first.
        |leave_parked| if force { crate::carinput::release_inputs(veh, leave_parked, false) } else { crate::carinput::release(veh, leave_parked, false) },
        |requested| apply_brake(m, veh, requested),
    ) else {
        return;
    };
    // A small heading error is left to the wheels: a car that is moving is
    // turned by its steering, and only a larger one by writing its rotation.
    let moving_fast = s.speed > 3.0;
    let off = crate::world::heading(m, veh).map_or(0.0, |h| ((s.heading - h + 540.0) % 360.0) - 180.0);
    let angle = if moving_fast && off.abs() <= heading_dead_band {
        (angle + off.to_radians() * 0.5).clamp(-0.6, 0.6)
    } else {
        angle
    };
    if !(road_model && crate::carinput::steer(veh, component_steering(s, angle))) {
        crate::world::steer(m, veh, angle);
    }
}

/// Stops driving `car` as a remote copy: releases any legacy native handbrake
/// FasterMP previously engaged before forgetting its cache entry, and if `carinput`
/// was active on `car`, writes neutral inputs once. Both retry a failed release
/// a bounded number of times from the game-thread tick ([`tick`],
/// [`crate::carinput::tick`]) so stale controls do not remain latched.
pub fn release(m: &Mod, car: Guid, leave_parked: bool) {
    {
        let mut guard = BRAKES.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(b) = guard.as_mut() {
            release_brake(b, car, |on| handbrake(m, car, on));
        }
    }
    crate::carinput::release(car, leave_parked, true);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steering_for_the_component_is_a_share_of_full_lock() {
        assert_eq!(lock_fraction(angle(-1.0, 0.0), true), 1.0);
        assert_eq!(lock_fraction(angle(1.0, 0.0), true), -1.0);
        assert!((lock_fraction(angle(-1.0, 20.0), true) - 0.5).abs() < 1e-6);
        assert!((lock_fraction(0.379, false) - 0.5).abs() < 1e-6);
        assert_eq!(lock_fraction(-2.0, false), -1.0);
        let mut s = PlayerState { speed: 20.0, ..PlayerState::default() };
        assert!((component_steering(&s, 0.379) - 0.5).abs() < 1e-6);
        s.driver_inputs = Some(DriverInputs { steer: 0.3, ..DriverInputs::default() });
        assert_eq!(component_steering(&s, 0.1), 0.3);
    }

    #[test]
    fn unknown_is_not_a_command_and_failed_edges_retry() {
        let car=Guid{low:2,high:5};let mut cache=HashMap::new();
        sync_brake(&mut cache,car,None,|_|panic!("unknown must not affect untracked cars"));
        sync_brake(&mut cache,car,Some(false),|on|{assert!(!on);true});
        sync_brake(&mut cache,car,Some(false),|_|panic!("duplicate successful off"));
        sync_brake(&mut cache,car,Some(true),|on|{assert!(on);false});
        assert_eq!(cache.get(&car),Some(&false));
        sync_brake(&mut cache,car,Some(true),|on|{assert!(on);true});
        sync_brake(&mut cache,car,None,|on|{assert!(!on);false});
        assert_eq!(cache.get(&car),Some(&true));
        sync_brake(&mut cache,car,None,|on|{assert!(!on);true});
        sync_brake(&mut cache,car,None,|_|panic!("unknown must not keep overriding local controls"));
    }
    #[test]
    fn inputs_ride_in_a_cars_state() {
        for (steer, hand) in [(0.0, false), (1.0, true), (-1.0, false)] {
            let s = PlayerState { aim: [1.0, pack(steer, hand), 65536.0], ..PlayerState::default() };
            assert_eq!(unpack(&s), Some((steer, hand)));
        }
        // A game that sends none, or a place aimed at.
        assert_eq!(unpack(&PlayerState::default()), None);
        let s = PlayerState { aim: [1.0, pack(0.5, false), 3.0], flags: flags::AIMING, ..PlayerState::default() };
        assert_eq!(unpack(&s), None);
    }

    #[test]
    fn real_driver_inputs_do_not_collide_with_aiming_and_blend_cleanly() {
        // Real inputs survive AIMING/SHOOTING and convert native left-positive steer.
        let s = PlayerState {
            aim: [10.0, 20.0, 30.0],
            flags: flags::AIMING | flags::SHOOTING | flags::IN_VEHICLE | flags::DRIVER,
            driver_inputs: Some(DriverInputs { steer: 0.5, throttle: 0.8, brake: 0.0, handbrake: true }),
            ..PlayerState::default()
        };
        assert_eq!(unpack(&s), Some((-0.5, true)));

        // A hard service brake reports braking() without setting the handbrake bit.
        let service_braking = PlayerState {
            driver_inputs: Some(DriverInputs { steer: 0.0, throttle: 0.0, brake: 0.8, handbrake: false }),
            ..PlayerState::default()
        };
        assert_eq!(unpack(&service_braking), Some((0.0, false)));
        assert_eq!(braking(&service_braking), Some(true));
        assert_eq!(braking(&PlayerState::default()), None);
        let legacy_hb = PlayerState { aim: [0.0, pack(0.0, true), 0.0], ..PlayerState::default() };
        assert_eq!(braking(&legacy_hb), Some(true));

        // Blend interpolates continuous channels and takes handbrake from nearer sample.
        let a = DriverInputs { steer: -1.0, throttle: 0.0, brake: 0.25, handbrake: false };
        let b = DriverInputs { steer: 1.0, throttle: 1.0, brake: 0.75, handbrake: true };
        assert_eq!(
            blend(Some(a), Some(b), 0.25),
            Some(DriverInputs { steer: -0.5, throttle: 0.25, brake: 0.375, handbrake: false }),
        );
        assert_eq!(
            blend(Some(a), Some(b), 0.75),
            Some(DriverInputs { steer: 0.5, throttle: 0.75, brake: 0.625, handbrake: true }),
        );
        // Extrapolation past 1.0 clamps instead of overshooting.
        assert_eq!(blend(Some(a), Some(b), 2.0), Some(b));
        assert_eq!(blend(Some(a), None, 0.2), Some(a));
        assert_eq!(blend(Some(a), None, 0.8), None);
        assert_eq!(blend(None, Some(b), 0.8), Some(b));
    }

    #[test]
    fn service_brake_only_fallback_does_not_engage_handbrake() {
        let car = Guid { low: 7, high: 11 };
        let mut cache = HashMap::new();
        let s = PlayerState {
            speed: 10.0,
            flags: flags::ENGINE,
            driver_inputs: Some(DriverInputs { steer: 0.5, throttle: 0.0, brake: 0.9, handbrake: false }),
            ..PlayerState::default()
        };
        assert_eq!(braking(&s), Some(true));

        // Fallback on an ordinary stop must pass handbrake=false, never true.
        let mut writes = Vec::new();
        let mut released = None;
        let out = dispatch_controls(
            true,
            true,
            &s,
            0.0,
            |_| false,
            |parked| released = Some(parked),
            |req| sync_brake(&mut cache, car, req, |on| { writes.push(on); true }),
        );
        assert_eq!(out, Some(angle(-0.5, 10.0)));
        assert_eq!(released, Some(false));
        assert_eq!(writes, vec![false]);
        assert_eq!(cache.get(&car), Some(&false));

        // If a prior frame engaged the handbrake, service-brake-only fallback releases it.
        cache.insert(car, true);
        writes.clear();
        let out = dispatch_controls(
            false,
            true,
            &s,
            0.0,
            |_| panic!("non-road fallback must not invoke component writer"),
            |_| {},
            |req| sync_brake(&mut cache, car, req, |on| { writes.push(on); true }),
        );
        assert_eq!(out, Some(angle(-0.5, 10.0)));
        assert_eq!(writes, vec![false]);
        assert_eq!(cache.get(&car), Some(&false));
    }

    #[test]
    fn legacy_to_component_handoff_releases_applied_handbrake() {
        let car = Guid { low: 9, high: 13 };
        let mut cache = HashMap::new();

        // 1. Legacy path engages the native handbrake on `car`.
        let legacy = PlayerState {
            speed: 4.0,
            flags: flags::ENGINE,
            aim: [0.0, pack(0.25, true), 0.0],
            ..PlayerState::default()
        };
        let mut writes = Vec::new();
        let out = dispatch_controls(
            true,
            true,
            &legacy,
            0.0,
            |_| panic!("legacy state has no driver_inputs"),
            |_| {},
            |req| sync_brake(&mut cache, car, req, |on| { writes.push(on); true }),
        );
        assert!(out.is_some());
        assert_eq!(writes, vec![true]);
        assert_eq!(cache.get(&car), Some(&true));

        // 2. First component write attempts to release the legacy handbrake; a failed
        //    native write retains the record so the next tick retries.
        let modern = PlayerState {
            speed: 6.0,
            flags: flags::ENGINE,
            driver_inputs: Some(DriverInputs { steer: 0.2, throttle: 0.7, brake: 0.0, handbrake: false }),
            ..PlayerState::default()
        };
        writes.clear();
        let out = dispatch_controls(
            true,
            true,
            &modern,
            0.0,
            |_| true,
            |_| panic!("component handled frame"),
            |req| sync_brake(&mut cache, car, req, |on| { writes.push(on); false }),
        );
        assert_eq!(out, None);
        assert_eq!(writes, vec![false]);
        assert_eq!(cache.get(&car), Some(&true));

        // 3. Next component write retries and clears the legacy native handbrake.
        writes.clear();
        let out = dispatch_controls(
            true,
            true,
            &modern,
            0.0,
            |_| true,
            |_| panic!("component handled frame"),
            |req| sync_brake(&mut cache, car, req, |on| { writes.push(on); true }),
        );
        assert_eq!(out, None);
        assert_eq!(writes, vec![false]);
        assert_eq!(cache.get(&car), Some(&false));

        // 4. Subsequent component frames issue no further legacy handbrake calls.
        let out = dispatch_controls(
            true,
            true,
            &modern,
            0.0,
            |_| true,
            |_| panic!("component handled frame"),
            |req| sync_brake(&mut cache, car, req, |_| panic!("already released")),
        );
        assert_eq!(out, None);

        // An untracked car going straight to component never touches the legacy native.
        let fresh = Guid { low: 10, high: 14 };
        let out = dispatch_controls(
            true,
            true,
            &modern,
            0.0,
            |_| true,
            |_| panic!("component handled frame"),
            |req| sync_brake(&mut cache, fresh, req, |_| panic!("untracked car must not write")),
        );
        assert_eq!(out, None);
        assert!(!cache.contains_key(&fresh));
    }

    #[test]
    fn release_clears_engaged_legacy_handbrake_before_forgetting() {
        let car = Guid { low: 21, high: 34 };
        let mut cache = Brakes::default();
        let mut writes = Vec::new();

        // Untracked car: release does not call SET_VEHICLE_HANDBRAKE.
        release_brake(&mut cache, car, |_| panic!("untracked car must not write"));
        assert!(!cache.last.contains_key(&car));

        // Engaged via legacy path -> release writes false before removing the cache entry.
        let legacy = PlayerState {
            speed: 5.0,
            flags: flags::ENGINE,
            aim: [0.0, pack(0.0, true), 0.0],
            ..PlayerState::default()
        };
        let out = dispatch_controls(
            false,
            true,
            &legacy,
            0.0,
            |_| panic!("non-road fallback"),
            |_| {},
            |req| sync_brake(&mut cache.last, car, req, |on| { writes.push(on); true }),
        );
        assert!(out.is_some());
        assert_eq!(writes, vec![true]);
        assert_eq!(cache.last.get(&car), Some(&true));

        writes.clear();
        release_brake(&mut cache, car, |on| { writes.push(on); true });
        assert_eq!(writes, vec![false]);
        assert!(!cache.last.contains_key(&car));

        // Subsequent release or unknown input is a no-op once forgotten.
        release_brake(&mut cache, car, |_| panic!("already released and forgotten"));
        sync_brake(&mut cache.last, car, None, |_| panic!("must not touch forgotten car"));

        // Already-released entry (`Some(false)`) is forgotten without a redundant write.
        cache.last.insert(car, false);
        release_brake(&mut cache, car, |_| panic!("already off must not write"));
        assert!(!cache.last.contains_key(&car));
    }

    #[test]
    fn failed_carinput_recovery_falls_back_to_legacy_steer_and_handbrake() {
        use crate::carinput::{
            CI_ENABLE_FALLBACK_FRAMES, CI_RECOVERY_FAIL_FRAMES, CarInputState, VehicleClass,
            should_fallback_to_legacy, should_run_ci_readback_enable,
        };

        struct Sim {
            car: Guid,
            cache: HashMap<Guid, bool>,
            ci: CarInputState,
            enable_runs: u32,
            releases: Vec<bool>,
            legacy_brakes: Vec<bool>,
        }
        impl Sim {
            fn tick(&mut self, s: &PlayerState) -> Option<f32> {
                let ci = &mut self.ci;
                let enable_runs = &mut self.enable_runs;
                let releases = &mut self.releases;
                let cache = &mut self.cache;
                let legacy_brakes = &mut self.legacy_brakes;
                let car = self.car;
                let applied = s.driver_inputs.is_some_and(|inputs| {
                    if ci.fallback {
                        return false;
                    }
                    if ci.last_written.is_some() {
                        // Broken writer: readback always returns neutral zeros.
                        ci.record_readback(Some([0.0, 0.0, 0.0, 0.0]));
                    }
                    if should_run_ci_readback_enable(
                        VehicleClass::Road,
                        ci.consecutive_misses,
                        ci.enable_tried,
                    ) {
                        ci.enable_tried = true;
                        ci.consecutive_misses = 0;
                        *enable_runs += 1;
                    }
                    if should_fallback_to_legacy(
                        ci.consecutive_misses,
                        ci.unavailable_reads,
                        ci.enable_tried,
                    ) {
                        ci.fallback = true;
                        ci.last_written = None;
                        return false;
                    }
                    ci.active = true;
                    ci.last_written = Some([
                        inputs.steer,
                        inputs.throttle,
                        inputs.brake,
                        if inputs.handbrake { 1.0 } else { 0.0 },
                    ]);
                    true
                });
                dispatch_controls(
                    true,
                    true,
                    s,
                    0.0,
                    |_| applied,
                    |leave_parked| {
                        if ci.active {
                            releases.push(leave_parked);
                            ci.active = false;
                            ci.last_written = None;
                        }
                    },
                    |req| sync_brake(cache, car, req, |on| { legacy_brakes.push(on); true }),
                )
            }
        }

        let car = Guid { low: 55, high: 89 };
        let mut sim = Sim {
            car,
            cache: HashMap::new(),
            ci: CarInputState::default(),
            enable_runs: 0,
            releases: Vec::new(),
            legacy_brakes: Vec::new(),
        };

        // Neutral frames first do not switch off recovery.
        let neutral = PlayerState {
            speed: 0.0,
            flags: flags::ENGINE,
            driver_inputs: Some(DriverInputs::default()),
            ..PlayerState::default()
        };
        for _ in 0..3 {
            assert_eq!(sim.tick(&neutral), None);
        }
        assert_eq!(sim.enable_runs, 0);

        // 60 missed turns trigger enable recovery once; component still owns the frame until recovery fails.
        let turn = PlayerState {
            speed: 8.0,
            flags: flags::ENGINE,
            driver_inputs: Some(DriverInputs {
                steer: 0.5,
                throttle: 0.4,
                brake: 0.0,
                handbrake: true,
            }),
            ..PlayerState::default()
        };
        // First turn writes `[0.5, ...]`; next 60 frames observe 60 missed readbacks -> enable fires.
        for _ in 0..=CI_ENABLE_FALLBACK_FRAMES {
            assert_eq!(sim.tick(&turn), None);
        }
        assert_eq!(sim.enable_runs, 1);
        assert!(sim.legacy_brakes.is_empty());

        // Post-enable sustained misses fail recovery -> fallback to legacy steer bias + handbrake.
        for _ in 0..(CI_RECOVERY_FAIL_FRAMES - 1) {
            assert_eq!(sim.tick(&turn), None);
        }
        let fallback_angle = sim.tick(&turn);
        assert_eq!(fallback_angle, Some(angle(-0.5, 8.0)));
        assert_eq!(sim.releases, vec![false]);
        assert_eq!(sim.legacy_brakes, vec![true]);
        assert_eq!(sim.cache.get(&car), Some(&true));

        // Subsequent frames stay on legacy fallback without re-releasing carinput.
        assert_eq!(sim.tick(&turn), Some(angle(-0.5, 8.0)));
        assert_eq!(sim.releases, vec![false]);
    }

    #[test]
    fn failed_handbrake_release_is_kept_and_retried_until_it_goes_through() {
        let car = Guid { low: 31, high: 41 };
        let mut brakes = Brakes::default();
        drive_brake(&mut brakes, car, Some(true), |on| { assert!(on); true });

        // The release write fails: the hold stays tracked and is queued, not forgotten.
        release_brake(&mut brakes, car, |on| { assert!(!on); false });
        assert_eq!(brakes.last.get(&car), Some(&true));
        assert_eq!(brakes.retries.get(&car), Some(&1));

        // The tick retries it; another failure keeps it queued.
        retry_releases(&mut brakes, |c, on| { assert_eq!((c, on), (car, false)); false });
        assert_eq!(brakes.retries.get(&car), Some(&2));
        // Once the write goes through the car is forgotten and the tick goes quiet.
        retry_releases(&mut brakes, |_, on| { assert!(!on); true });
        assert!(!brakes.last.contains_key(&car) && !brakes.retries.contains_key(&car));
        retry_releases(&mut brakes, |_, _| panic!("nothing left to retry"));

        // New input on the car takes it back from the queue: the tick stops writing
        // and the ordinary edge path owns it again.
        drive_brake(&mut brakes, car, Some(true), |_| true);
        release_brake(&mut brakes, car, |_| false);
        drive_brake(&mut brakes, car, Some(true), |_| panic!("already on"));
        assert!(brakes.retries.is_empty());
        assert_eq!(brakes.last.get(&car), Some(&true));
        retry_releases(&mut brakes, |_, _| panic!("new input cancels the retry"));

        // A release that goes through on the per-frame path finishes the queued one.
        release_brake(&mut brakes, car, |_| false);
        drive_brake(&mut brakes, car, None, |on| { assert!(!on); true });
        assert!(brakes.last.is_empty() && brakes.retries.is_empty());

        // Retries are bounded: BRAKE_RELEASE_TRIES attempts in all, then given up.
        drive_brake(&mut brakes, car, Some(true), |_| true);
        let mut attempts = 0;
        release_brake(&mut brakes, car, |_| { attempts += 1; false });
        for _ in 0..BRAKE_RELEASE_TRIES + 5 {
            retry_releases(&mut brakes, |_, _| { attempts += 1; false });
        }
        assert_eq!(attempts, BRAKE_RELEASE_TRIES);
        assert!(brakes.last.is_empty() && brakes.retries.is_empty());
    }

    #[test]
    fn a_handoff_with_unknown_local_authority_releases_a_parked_car_neutrally() {
        // A stopped, engine-off car while ownership changes hands.
        let s = PlayerState { speed: 0.0, flags: 0, ..PlayerState::default() };
        let release = |local_driver: Option<bool>, fresh: bool| {
            let mut parked = None;
            let out = dispatch_controls_with(
                true,
                may_force(fresh, local_driver),
                may_leave_parked(local_driver),
                &s,
                0.0,
                |_| panic!("nothing is forced"),
                |leave_parked| parked = Some(leave_parked),
                |requested| assert_eq!(requested, None),
            );
            assert_eq!(out, None);
            parked.expect("released")
        };
        // Unknown who drives here, or we are taking over: neutral, no handbrake left on.
        assert!(!release(None, true));
        assert!(!release(None, false));
        assert!(!release(Some(true), true));
        // Known not to be ours and the owner has gone quiet: it may stay parked.
        assert!(release(Some(false), false));
    }

    #[test]
    fn stale_owner_or_unknown_local_driver_forces_nothing_and_releases() {
        let car = Guid { low: 3, high: 8 };
        let other = Guid { low: 4, high: 8 };
        // Who drives `car`: only a car we sit in asks the driver seat.
        assert_eq!(local_driver(None, car, || panic!("unread seat")), None);
        assert_eq!(local_driver(Some(None), car, || panic!("on foot")), Some(false));
        assert_eq!(local_driver(Some(Some(other)), car, || panic!("another car")), Some(false));
        assert_eq!(local_driver(Some(Some(car)), car, || Some(true)), Some(true));
        assert_eq!(local_driver(Some(Some(car)), car, || Some(false)), Some(false));
        assert_eq!(local_driver(Some(Some(car)), car, || None), None);
        // Forced only while fresh and with no local driver known.
        assert!(may_force(true, Some(false)));
        for (fresh, driver) in [(false, Some(false)), (true, None), (false, None), (true, Some(true))] {
            assert!(!may_force(fresh, driver));
        }

        let s = PlayerState {
            speed: 12.0,
            flags: flags::ENGINE,
            aim: [0.0, pack(0.75, true), 0.0],
            driver_inputs: Some(DriverInputs { steer: 0.5, throttle: 1.0, brake: 0.0, handbrake: true }),
            ..PlayerState::default()
        };
        // Fresh with no local driver: the component drives the copy.
        let out = dispatch_controls(true, may_force(true, Some(false)), &s, 0.3, |_| true, |_| panic!("component drives"), |_| {});
        assert_eq!(out, None);

        // Stale owner, or a local driver that cannot be ruled out: no inputs, no
        // steering, and whatever FasterMP holds is let go.
        for (fresh, driver) in [(false, Some(false)), (true, None)] {
            let mut cache = HashMap::from([(car, true)]);
            let (mut released, mut writes) = (Vec::new(), Vec::new());
            let out = dispatch_controls(
                true,
                may_force(fresh, driver),
                &s,
                0.3,
                |_| panic!("stale or contested inputs must not be forced"),
                |parked| released.push(parked),
                |req| {
                    assert_eq!(req, None, "no legacy handbrake command");
                    sync_brake(&mut cache, car, req, |on| { writes.push(on); true });
                },
            );
            assert_eq!(out, None, "no steer bias either");
            assert_eq!(released, vec![false]);
            assert_eq!(writes, vec![false]);
        }
    }

    #[test]
    fn brake_threshold_is_compared_in_wire_units_on_both_ends() {
        let at = |byte: u8| PlayerState {
            driver_inputs: Some(DriverInputs::from_bytes([0, 0, byte, 0])),
            ..PlayerState::default()
        };
        assert_eq!(braking(&at(127)), Some(false));
        assert_eq!(braking(&at(128)), Some(true));
        // The sender's float and what receivers decode from the wire always agree.
        for brake in (0..=1000).map(|i| i as f32 / 1000.0).chain([0.5, 127.5 / 255.0, f32::NAN]) {
            let sent = DriverInputs { brake, ..DriverInputs::default() };
            let sender = PlayerState { driver_inputs: Some(sent), ..PlayerState::default() };
            let receiver = PlayerState { driver_inputs: Some(DriverInputs::from_bytes(sent.to_bytes())), ..PlayerState::default() };
            assert_eq!(braking(&sender), braking(&receiver), "brake {brake}");
        }
        assert_eq!(braking(&PlayerState { driver_inputs: Some(DriverInputs { brake: 0.5, ..DriverInputs::default() }), ..PlayerState::default() }), Some(true));
    }
}
