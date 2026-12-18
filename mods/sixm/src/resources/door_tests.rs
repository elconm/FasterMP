//! `car.door` and `car.doors` for a script, on a host that answers only the
//! natives a car's doors and its driver are read and set with.

use std::cell::RefCell;
use std::ffi::{CString, c_char, c_void};
use std::time::{Duration, Instant};

use larp_mod_api::{
    Api, CommandFn, Guid, Mod, RawPad, RawRow, ScriptStartFn, TickFn, VERSION, natives as n,
};
use larp_net::{NetObject, ObjectKind};

use super::*;

/// The player's ped, and the car it is in.
const ME: [u64; 2] = [10, 1];
const CAR: [u64; 2] = [30, 2];
const MODEL: u64 = 0x1234;

struct Game {
    in_car: bool,
    car: [u64; 2],
    /// Who sits in the driver's seat; nobody when zero.
    driver: [u64; 2],
    /// How open each door reads.
    open: [f32; 6],
    /// This game has no door functions.
    no_native: bool,
    /// The natives that move a door, and which door.
    moved: Vec<(u64, u64)>,
}
impl Default for Game {
    fn default() -> Self {
        Game {
            in_car: true,
            car: CAR,
            driver: ME,
            open: [0.0; 6],
            no_native: false,
            moved: vec![],
        }
    }
}
thread_local! {
    static GAME: RefCell<Game> = RefCell::new(Game::default());
    static DATA: RefCell<CString> = RefCell::new(CString::default());
}

extern "C" fn invoke(hash: u64, args: *const u64, count: u32, out: *mut u64) -> bool {
    // SAFETY: by the ABI, `count` slots and room for four results.
    let (args, out) = unsafe {
        (
            std::slice::from_raw_parts(args, count as usize),
            std::slice::from_raw_parts_mut(out, 4),
        )
    };
    out.fill(0);
    GAME.with_borrow_mut(|g| {
        match hash {
            n::PLAYER_PED_ID => out[..2].copy_from_slice(&ME),
            n::IS_PED_IN_ANY_VEHICLE => out[0] = g.in_car.into(),
            n::GET_VEHICLE_PED_IS_USING => out[..2].copy_from_slice(&g.car),
            n::GET_PED_IN_VEHICLE_SEAT => {
                if args[2] as u32 as i32 == -1 {
                    out[..2].copy_from_slice(&g.driver);
                }
            }
            n::_GET_VEHICLE_DOOR_ANGLE_RATIO if !g.no_native => {
                out[0] = g.open[args[2] as usize].to_bits().into();
            }
            n::SET_VEHICLE_DOOR_OPEN | n::SET_VEHICLE_DOOR_SHUT if !g.no_native => {
                g.moved.push((hash, args[2]));
            }
            _ => return false,
        }
        true
    })
}

extern "C" fn log(_: *const c_char, _: *const c_char) {}
extern "C" fn register(_: TickFn, _: *mut c_void) {}
extern "C" fn key(_: u32) -> bool {
    false
}
extern "C" fn exists(_: u64) -> bool {
    GAME.with_borrow(|g| !g.no_native)
}
extern "C" fn ticks() -> u64 {
    0
}
extern "C" fn command(_: *const c_char, _: CommandFn, _: *mut c_void) {}
extern "C" fn reply(_: *const c_char) {}
extern "C" fn panel(_: u32, _: u16, _: *const RawRow, _: u32) -> bool {
    true
}
extern "C" fn hide(_: u32) {}
extern "C" fn notify(_: *const c_char, _: u32) {}
extern "C" fn toggle(_: bool) {}
extern "C" fn pad(_: *mut RawPad) -> bool {
    false
}
extern "C" fn data_dir() -> *const c_char {
    DATA.with_borrow(|d| d.as_ptr())
}
extern "C" fn seconds() -> f64 {
    0.0
}
extern "C" fn on_script_start(_: ScriptStartFn, _: *mut c_void) {}
extern "C" fn typed(_: *mut u32, _: u32) -> u32 {
    0
}
static API: Api = Api {
    size: std::mem::size_of::<Api>() as u32,
    version: VERSION,
    log,
    on_tick: register,
    invoke,
    key_pressed: key,
    key_down: key,
    native_exists: exists,
    tick_count: ticks,
    on_command: command,
    reply,
    show_panel: panel,
    hide_panel: hide,
    notify,
    capture_input: toggle,
    pad,
    pad_pressed: key,
    data_dir,
    on_unload: register,
    seconds,
    on_script_start,
    bare_content: toggle,
    want_text: toggle,
    typed,
};

fn script(game: impl FnOnce(&mut Game)) -> (Vm, Rc<RefCell<Shared>>, Mod) {
    GAME.with_borrow_mut(|g| {
        *g = Game::default();
        game(g);
    });
    let m = Mod::new(&API, "car-door-test").unwrap();
    let vm = Vm::new("garage", Limits::CLIENT, |_| {}).unwrap();
    let shared = Rc::new(RefCell::new(Shared::default()));
    car_functions(&vm, &shared, &m).unwrap();
    (vm, shared, m)
}

fn connected(shared: &Rc<RefCell<Shared>>) {
    shared.borrow_mut().view = Some(std::sync::Arc::new(View {
        id: Some(1),
        ..View::default()
    }));
}

/// What a call answers: `true`, or `false` and the reason.
fn call(vm: &Vm, code: &str) -> (bool, Option<String>) {
    let said = vm
        .eval(&format!(
            "local ok, why = {code}; return {{ ok = ok, why = why }}"
        ))
        .unwrap();
    (
        said["ok"].as_bool().unwrap(),
        said["why"].as_str().map(String::from),
    )
}

fn moved() -> Vec<(u64, u64)> {
    GAME.with_borrow_mut(|g| std::mem::take(&mut g.moved))
}

fn shared_car(id: u32, owner: u32, kind: ObjectKind, car: [u64; 2]) -> NetObject {
    let net = NetObject {
        auto_place: false,
        id,
        owner,
        kind,
        model: MODEL,
        pos: [0.0; 3],
        heading: 0.0,
        tag: 0,
        parked_source: None,
        street: None,
        paint_epoch: None,
        paint: None,
        owner_epoch: 0,
        looks: None,
    };
    crate::objects::bind_for_test(
        &net,
        Guid {
            low: car[0],
            high: car[1],
        },
    );
    net
}

fn share(shared: &Rc<RefCell<Shared>>, net: &NetObject) {
    shared
        .borrow_mut()
        .view
        .as_mut()
        .map(std::sync::Arc::make_mut)
        .unwrap()
        .objects
        .insert(net.id, net.clone());
}

const OPEN: u64 = n::SET_VEHICLE_DOOR_OPEN;
const SHUT: u64 = n::SET_VEHICLE_DOOR_SHUT;

#[test]
fn the_driver_of_a_car_nobody_shares_opens_and_shuts_its_doors() {
    let (vm, shared, _m) = script(|_| {});
    connected(&shared);
    assert_eq!(call(&vm, "car.door(5, true)"), (true, None));
    assert_eq!(moved(), [(OPEN, 5)]);
    // By name, and every one of the six.
    for (name, i) in [
        ("front_left", 0),
        ("rear_left", 1),
        ("front_right", 2),
        ("rear_right", 3),
        ("hood", 4),
        ("boot", 5),
    ] {
        GAME.with_borrow_mut(|g| g.open = [0.0; 6]);
        crate::car_doors::forget_asked();
        assert_eq!(
            call(&vm, &format!("car.door(\"{name}\", true)")),
            (true, None)
        );
        assert_eq!(moved(), [(OPEN, i)], "{name}");
        GAME.with_borrow_mut(|g| g.open[i as usize] = 1.0);
        crate::car_doors::forget_asked();
        assert_eq!(call(&vm, &format!("car.door({i}, false)")), (true, None));
        assert_eq!(moved(), [(SHUT, i)], "{name}");
    }
    // A nil car is the car we drive.
    GAME.with_borrow_mut(|g| g.open = [0.0; 6]);
    crate::car_doors::forget_asked();
    assert_eq!(call(&vm, "car.door(nil, \"hood\", true)"), (true, None));
    assert_eq!(moved(), [(OPEN, 4)]);
}

#[test]
fn a_door_already_as_asked_costs_the_game_nothing() {
    let (vm, shared, _m) = script(|g| g.open[5] = 1.0);
    connected(&shared);
    // A script that asks every frame: the boot is open, and stays so.
    for _ in 0..1000 {
        assert_eq!(call(&vm, "car.door(5, true)"), (true, None));
        assert_eq!(call(&vm, "car.door(\"hood\", false)"), (true, None));
    }
    assert!(moved().is_empty(), "a door that was as asked was moved");
}

#[test]
fn a_door_asked_again_at_once_is_asked_of_the_game_once() {
    let (_vm, shared, m) = script(|_| {});
    connected(&shared);
    let view = shared.borrow().view.clone();
    let t = Instant::now();
    let ask = |ms: u64| {
        crate::car_doors::set(
            &m,
            view.as_deref(),
            None,
            5,
            true,
            t + Duration::from_millis(ms),
        )
    };
    // The door swings for a moment and still reads shut: a script asking
    // every frame for half a second moves it once.
    for frame in 0..31 {
        assert_eq!(ask(frame * 16), Ok(()));
    }
    assert_eq!(moved(), [(OPEN, 5)]);
    // Still shut after the wait: asked again, once.
    assert_eq!(ask(600), Ok(()));
    assert_eq!(ask(610), Ok(()));
    assert_eq!(moved(), [(OPEN, 5)]);
    // The other way is its own ask.
    GAME.with_borrow_mut(|g| g.open[5] = 1.0);
    assert_eq!(
        crate::car_doors::set(
            &m,
            view.as_deref(),
            None,
            5,
            false,
            t + Duration::from_millis(620)
        ),
        Ok(())
    );
    assert_eq!(moved(), [(SHUT, 5)]);
}

#[test]
fn only_our_own_cars_doors_are_ours_to_set() {
    let (vm, shared, _m) = script(|_| {});
    connected(&shared);
    // Not connected to a server: nothing is sent, so nothing reaches anyone.
    shared.borrow_mut().view = None;
    assert_eq!(
        call(&vm, "car.door(5, true)"),
        (false, Some("not yours".into()))
    );
    connected(&shared);
    // A passenger of someone else's car (someone else drives).
    GAME.with_borrow_mut(|g| g.driver = [11, 1]);
    assert_eq!(
        call(&vm, "car.door(5, true)"),
        (false, Some("not yours".into()))
    );
    // A passenger of a car nobody drives: it is not ours to send either.
    GAME.with_borrow_mut(|g| g.driver = [0, 0]);
    assert_eq!(
        call(&vm, "car.door(5, true)"),
        (false, Some("not yours".into()))
    );
    assert!(
        moved().is_empty(),
        "a car that is not ours had a door moved"
    );
    // On foot.
    GAME.with_borrow_mut(|g| g.in_car = false);
    assert_eq!(
        call(&vm, "car.door(5, true)"),
        (false, Some("no car".into()))
    );
    assert!(moved().is_empty());
}

#[test]
fn a_shared_car_is_ours_while_we_own_it() {
    let (vm, shared, _m) = script(|g| (g.car, g.driver) = ([9031, 2], ME));
    connected(&shared);
    // Another player's: theirs, though we sit in the driver's seat of it.
    let theirs = shared_car(9031, 2, ObjectKind::Vehicle, [9031, 2]);
    share(&shared, &theirs);
    assert_eq!(
        call(&vm, "car.door(5, true)"),
        (false, Some("not yours".into()))
    );
    assert_eq!(
        call(&vm, "car.door(9031, 5, true)"),
        (false, Some("not yours".into()))
    );
    assert!(moved().is_empty(), "another player's car had a door moved");
    // Ours: from the driver's seat, and from outside it by its id.
    let ours = shared_car(9031, 1, ObjectKind::Vehicle, [9031, 2]);
    share(&shared, &ours);
    assert_eq!(call(&vm, "car.door(5, true)"), (true, None));
    assert_eq!(moved(), [(OPEN, 5)]);
    GAME.with_borrow_mut(|g| (g.in_car, g.car, g.driver) = (false, [0, 0], [0, 0]));
    crate::car_doors::forget_asked();
    assert_eq!(call(&vm, "car.door(9031, \"boot\", true)"), (true, None));
    assert_eq!(moved(), [(OPEN, 5)]);
    // Ours, but another player has taken its driver's seat: theirs now.
    GAME.with_borrow_mut(|g| g.driver = [11, 1]);
    assert_eq!(
        call(&vm, "car.door(9031, \"boot\", true)"),
        (false, Some("not yours".into()))
    );
    GAME.with_borrow_mut(|g| g.driver = [0, 0]);
    // An id that is no car of ours here, or no car at all.
    assert_eq!(
        call(&vm, "car.door(1, 5, true)"),
        (false, Some("no car".into()))
    );
    share(&shared, &shared_car(9032, 1, ObjectKind::Ped, [9032, 2]));
    assert_eq!(
        call(&vm, "car.door(9032, 5, true)"),
        (false, Some("no car".into()))
    );
    assert!(moved().is_empty());
    crate::objects::unbind_for_test(9031);
    crate::objects::unbind_for_test(9032);
}

#[test]
fn a_game_without_the_door_functions_says_so() {
    let (vm, shared, _m) = script(|g| g.no_native = true);
    connected(&shared);
    assert_eq!(
        call(&vm, "car.door(5, true)"),
        (false, Some("no native".into()))
    );
    assert!(moved().is_empty());
}

#[test]
fn a_mistyped_call_raises_and_moves_nothing() {
    let (vm, shared, _m) = script(|_| {});
    connected(&shared);
    for code in [
        "car.door()",
        "car.door(5)",
        "car.door(5, nil)",
        "car.door(5, 1)",
        "car.door(5, \"off\")",
        "car.door(5, 0)",
        "car.door(6, true)",
        "car.door(-1, true)",
        "car.door(0.5, true)",
        "car.door(\"trunk\", true)",
        "car.door(nil, nil, true)",
        "car.door(-3, 5, true)",
        "car.door(1.5, 5, true)",
        "car.door({}, 5, true)",
        "car.doors(-1)",
        "car.doors(\"x\")",
    ] {
        assert!(vm.eval(code).is_err(), "{code} did not raise");
    }
    assert!(moved().is_empty());
}

#[test]
fn doors_reads_the_open_ones_by_name() {
    let (vm, shared, _m) = script(|g| (g.open[0], g.open[4], g.open[5]) = (1.0, 1.0, 1.0));
    vm.load(
        "read",
        "local d = car.doors(); assert(#d == 3 and d[1] == 'front_left' and d[2] == 'hood' and d[3] == 'boot')",
    )
    .unwrap();
    // Reading works before the game says we are connected, and changes nothing.
    connected(&shared);
    vm.load("again", "assert(#car.doors() == 3)").unwrap();
    GAME.with_borrow_mut(|g| g.open = [0.0; 6]);
    vm.load(
        "shut",
        "local d = car.doors(); assert(d ~= nil and #d == 0)",
    )
    .unwrap();
    // Any car bound here, whoever owns it; on foot with no car, nil.
    let theirs = shared_car(9033, 2, ObjectKind::Vehicle, [9033, 2]);
    share(&shared, &theirs);
    GAME.with_borrow_mut(|g| (g.in_car, g.open[2]) = (false, 1.0));
    vm.load(
        "other",
        "local d = car.doors(9033); assert(#d == 1 and d[1] == 'front_right'); assert(car.doors() == nil); assert(car.doors(5) == nil)",
    )
    .unwrap();
    assert!(moved().is_empty(), "a read moved a door");
    crate::objects::unbind_for_test(9033);
    // No door functions: nothing to read.
    GAME.with_borrow_mut(|g| (g.in_car, g.no_native) = (true, true));
    vm.load("none", "assert(car.doors() == nil)").unwrap();
}

#[test]
fn a_script_asking_every_frame_moves_a_door_once_through_the_real_call() {
    let (vm, shared, _m) = script(|_| {});
    connected(&shared);
    crate::car_doors::forget_asked();
    // The real call reads `Instant::now()`, so the loop stays far inside the
    // 500 ms wait: the door still reads shut (the stand-in never opens it), as
    // one that is still swinging does, and the game is asked once.
    vm.load("frames", "for _ = 1, 40 do assert(car.door(5, true)) end")
        .unwrap();
    assert_eq!(moved(), [(OPEN, 5)], "the wait on a door was not kept");
    // Another door is its own ask.
    vm.load("hood", "assert(car.door(4, true))").unwrap();
    assert_eq!(moved(), [(OPEN, 4)]);
}

#[test]
fn a_shared_car_whose_grant_has_not_landed_is_not_ours_yet() {
    let (vm, shared, _m) = script(|g| (g.car, g.driver) = ([9034, 2], ME));
    connected(&shared);
    // The car here is bound to the owner and epoch it had before; the server
    // now says we own it (a newer epoch), and the grant has not landed.
    let before = shared_car(9034, 1, ObjectKind::Vehicle, [9034, 2]);
    let mut now = before.clone();
    now.owner_epoch = 1;
    share(&shared, &now);
    assert_eq!(
        call(&vm, "car.door(5, true)"),
        (false, Some("not yours".into()))
    );
    assert_eq!(
        call(&vm, "car.door(9034, 5, true)"),
        (false, Some("not yours".into()))
    );
    assert!(moved().is_empty(), "a car whose grant had not landed moved");
    // The grant lands: the car is bound to the owner and epoch the server says.
    crate::objects::unbind_for_test(9034);
    let landed = shared_car(9034, 1, ObjectKind::Vehicle, [9034, 2]);
    share(&shared, &landed);
    assert_eq!(call(&vm, "car.door(5, true)"), (true, None));
    assert_eq!(moved(), [(OPEN, 5)]);
    crate::objects::unbind_for_test(9034);
}

#[test]
fn a_car_that_is_a_copy_here_is_not_a_car_nobody_shares() {
    let (vm, shared, _m) = script(|g| (g.car, g.driver) = ([9035, 2], ME));
    connected(&shared);
    // The car is bound to a shared object that this player's view does not
    // list: a copy, or one waiting to be shared. We sit in its driver's seat,
    // but it is not a car nobody shares.
    let copy = shared_car(9035, 2, ObjectKind::Vehicle, [9035, 2]);
    assert_eq!(
        call(&vm, "car.door(5, true)"),
        (false, Some("not yours".into()))
    );
    assert!(moved().is_empty(), "a copy of a shared car had a door moved");
    // Once it is bound to nothing, it is a car nobody shares and ours to drive.
    crate::objects::unbind_for_test(copy.id);
    assert_eq!(call(&vm, "car.door(5, true)"), (true, None));
    assert_eq!(moved(), [(OPEN, 5)]);
}
