//! `car.key_locked`, `car.unlock_keys` and `car.lock_keys` for a script, on a
//! host that answers only the natives a car's key lock and its driver are
//! read and set with, and whose car it is (`car.repair`'s rules).

use std::cell::RefCell;
use std::ffi::{CString, c_char, c_void};
use std::time::{Duration, Instant};

use larp_mod_api::{
    Api, CommandFn, Guid, Mod, RawPad, RawRow, ScriptStartFn, TickFn, VERSION, natives as n,
};
use larp_net::{NetObject, ObjectKind, PlayerInfo, PlayerState, flags};

use super::*;

/// The player's ped, and the car it is in.
const ME: [u64; 2] = [10, 1];
const CAR: [u64; 2] = [30, 2];
const MODEL: u64 = 0x1234;

struct Game {
    in_car: bool,
    car: [u64; 2],
    /// A mission's car, and whether that mission is this script.
    mission: bool,
    this_script: bool,
    /// Who sits in the driver's seat; nobody when zero.
    driver: [u64; 2],
    /// The two bits of the key lock.
    needs_keys: bool,
    never_unlocks: bool,
    /// How the doors were last set, and their lock as the game reads it.
    doors: Option<i32>,
    door_status: i32,
    /// Every native asked of this game, by hash.
    calls: Vec<u64>,
}
impl Default for Game {
    fn default() -> Self {
        Game {
            in_car: true,
            car: CAR,
            mission: false,
            this_script: false,
            driver: ME,
            needs_keys: true,
            never_unlocks: false,
            doors: None,
            // Locked.
            door_status: 2,
            calls: vec![],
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
        g.calls.push(hash);
        match hash {
            n::PLAYER_PED_ID => out[..2].copy_from_slice(&ME),
            n::IS_PED_IN_ANY_VEHICLE => out[0] = g.in_car.into(),
            n::GET_VEHICLE_PED_IS_USING => out[..2].copy_from_slice(&g.car),
            n::GET_ENTITY_MODEL => out[0] = MODEL,
            n::DOES_ENTITY_EXIST => out[0] = 1,
            n::IS_ENTITY_DEAD => {}
            n::IS_ENTITY_A_MISSION_ENTITY => out[0] = g.mission.into(),
            n::DOES_ENTITY_BELONG_TO_THIS_SCRIPT => out[0] = g.this_script.into(),
            n::GET_ENTITY_COORDS => {
                let [x, y, z] = [100.0f32, 200.0, 30.0].map(f32::to_bits);
                (out[0], out[1]) = (u64::from(x) | u64::from(y) << 32, z.into());
            }
            n::GET_PED_IN_VEHICLE_SEAT => {
                if args[2] as u32 as i32 == -1 {
                    out[..2].copy_from_slice(&g.driver);
                }
            }
            n::_VEHICLE_IS_KEY_LOCKED => out[0] = (g.needs_keys || g.never_unlocks).into(),
            n::_SET_VEHICLE_NEEDS_KEYS => g.needs_keys = args[2] & 1 == 1,
            n::_SET_VEHICLE_NEVER_UNLOCKS => g.never_unlocks = args[2] & 1 == 1,
            n::GET_VEHICLE_DOOR_LOCK_STATUS => out[0] = g.door_status as u32 as u64,
            n::SET_VEHICLE_DOORS_LOCKED => {
                g.doors = Some(args[2] as u32 as i32);
                g.door_status = args[2] as u32 as i32;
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
    true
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

/// A script of the resource `name`, in a game set up by `game`, connected
/// as player 1. The queue of clears is one for the whole client, so the
/// caller holds the serial lock; a call that changes the lock asks for free
/// roam, so it holds a `story::TestMode` too.
fn script(name: &str, game: impl FnOnce(&mut Game)) -> (Vm, Mod) {
    let (vm, m, _shared) = connected(name, game);
    (vm, m)
}

fn connected(name: &str, game: impl FnOnce(&mut Game)) -> (Vm, Mod, Rc<RefCell<Shared>>) {
    GAME.with_borrow_mut(|g| {
        *g = Game::default();
        game(g);
    });
    let m = Mod::new(&API, "car-keys-test").unwrap();
    let vm = Vm::new(name, Limits::CLIENT, |_| {}).unwrap();
    let shared = Rc::new(RefCell::new(Shared::default()));
    shared.borrow_mut().view = Some(std::sync::Arc::new(View {
        id: Some(1),
        ..View::default()
    }));
    super::car_api(&vm, &m).unwrap();
    super::car_functions(&vm, &shared, &m).unwrap();
    (vm, m, shared)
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

fn bits() -> (bool, bool) {
    GAME.with_borrow(|g| (g.needs_keys, g.never_unlocks))
}

fn locked_by_the_game() {
    GAME.with_borrow_mut(|g| g.needs_keys = true);
}

fn clear(m: &Mod, after: Duration, at: Instant) {
    crate::car_keys::tick_for_test(m, at + after);
}

#[test]
fn key_locked_reads_for_any_seat_and_is_nil_on_foot() {
    let _serial = crate::car_keys::serial_for_test();
    let _free = crate::story::TestMode::new(false);
    let (vm, _m) = script("keys-read", |_| {});
    assert_eq!(vm.eval("return car.key_locked()").unwrap(), true);
    GAME.with_borrow_mut(|g| g.driver = [0, 0]);
    assert_eq!(
        vm.eval("return car.key_locked()").unwrap(),
        true,
        "a passenger reads it too"
    );
    GAME.with_borrow_mut(|g| {
        g.needs_keys = false;
        g.never_unlocks = true;
    });
    assert_eq!(
        vm.eval("return car.key_locked()").unwrap(),
        true,
        "either bit is a lock"
    );
    GAME.with_borrow_mut(|g| g.never_unlocks = false);
    assert_eq!(vm.eval("return car.key_locked()").unwrap(), false);
    GAME.with_borrow_mut(|g| g.in_car = false);
    assert!(
        vm.eval("return car.key_locked()").unwrap().is_null(),
        "on foot"
    );
}

#[test]
fn unlock_keys_clears_both_bits_and_the_doors_and_refuses_what_it_should() {
    let _serial = crate::car_keys::serial_for_test();
    let _free = crate::story::TestMode::new(false);
    let (vm, _m) = script("keys-unlock", |g| {
        g.never_unlocks = true;
        g.driver = [0, 0];
    });
    assert_eq!(
        call(&vm, "car.unlock_keys()"),
        (false, Some("Not in the driver's seat.".into())),
        "a passenger"
    );
    assert_eq!(bits(), (true, true), "nothing written");
    GAME.with_borrow_mut(|g| g.driver = ME);
    GAME.with_borrow_mut(|g| g.in_car = false);
    assert_eq!(
        call(&vm, "car.unlock_keys()"),
        (false, Some("Not in the driver's seat.".into())),
        "on foot"
    );
    GAME.with_borrow_mut(|g| g.in_car = true);
    assert_eq!(call(&vm, "car.unlock_keys()"), (true, None));
    assert_eq!(bits(), (false, false), "both bits");
    assert_eq!(GAME.with_borrow(|g| g.doors), Some(1), "doors unlocked");
    assert!(
        !vm.eval("return car.key_locked()")
            .unwrap()
            .as_bool()
            .unwrap()
    );
    // Not locked now: a second call is refused and writes nothing.
    GAME.with_borrow_mut(|g| g.calls.clear());
    assert_eq!(
        call(&vm, "car.unlock_keys()"),
        (false, Some("The car is not key-locked.".into()))
    );
    assert!(
        GAME.with_borrow(|g| !g.calls.contains(&n::_SET_VEHICLE_NEEDS_KEYS)),
        "a car that is not locked is not touched"
    );
    crate::car_keys::release("keys-unlock");
}

#[test]
fn lock_keys_sets_both_bits_from_the_driver_seat_only() {
    let _serial = crate::car_keys::serial_for_test();
    let _free = crate::story::TestMode::new(false);
    let (vm, _m) = script("keys-lock", |g| {
        g.needs_keys = false;
        g.driver = [0, 0];
    });
    assert_eq!(
        call(&vm, "car.lock_keys()"),
        (false, Some("Not in the driver's seat.".into()))
    );
    assert_eq!(bits(), (false, false));
    GAME.with_borrow_mut(|g| g.in_car = false);
    assert_eq!(
        call(&vm, "car.lock_keys()"),
        (false, Some("Not in the driver's seat.".into())),
        "never nil"
    );
    GAME.with_borrow_mut(|g| {
        g.in_car = true;
        g.driver = ME;
    });
    assert_eq!(call(&vm, "car.lock_keys()"), (true, None));
    assert_eq!(bits(), (true, true));
    // Locked already: still written, so the second bit is there too.
    GAME.with_borrow_mut(|g| g.never_unlocks = false);
    assert_eq!(call(&vm, "car.lock_keys()"), (true, None));
    assert_eq!(bits(), (true, true));
}

#[test]
fn the_game_locking_a_new_car_again_is_cleared_at_one_and_four_seconds() {
    let _serial = crate::car_keys::serial_for_test();
    let _free = crate::story::TestMode::new(false);
    let (vm, m) = script("keys-reclear", |_| {});
    let t0 = Instant::now();
    assert_eq!(call(&vm, "car.unlock_keys()"), (true, None));
    assert_eq!(crate::car_keys::pending("keys-reclear"), 2);
    locked_by_the_game();
    clear(&m, Duration::from_millis(500), t0);
    assert_eq!(bits(), (true, false), "too soon");
    clear(&m, Duration::from_millis(1500), t0);
    assert_eq!(bits(), (false, false), "cleared at 1 s");
    locked_by_the_game();
    clear(&m, Duration::from_millis(3500), t0);
    assert_eq!(bits(), (true, false), "the 4 s one is not due");
    clear(&m, Duration::from_millis(4500), t0);
    assert_eq!(bits(), (false, false), "cleared at 4 s");
    assert_eq!(crate::car_keys::pending("keys-reclear"), 0);
}

#[test]
fn a_lock_after_an_unlock_is_not_undone_by_the_clears() {
    let _serial = crate::car_keys::serial_for_test();
    let _free = crate::story::TestMode::new(false);
    let (vm, m) = script("keys-relock", |_| {});
    let t0 = Instant::now();
    assert_eq!(call(&vm, "car.unlock_keys()"), (true, None));
    assert_eq!(call(&vm, "car.lock_keys()"), (true, None));
    assert_eq!(crate::car_keys::pending("keys-relock"), 0, "dropped");
    for after in [1500, 4500, 9000] {
        clear(&m, Duration::from_millis(after), t0);
        assert_eq!(bits(), (true, true), "still locked at {after} ms");
    }
}

#[test]
fn the_clears_end_when_the_player_leaves_the_driver_seat() {
    let _serial = crate::car_keys::serial_for_test();
    let _free = crate::story::TestMode::new(false);
    let (vm, m) = script("keys-leave", |_| {});
    let t0 = Instant::now();
    assert_eq!(call(&vm, "car.unlock_keys()"), (true, None));
    locked_by_the_game();
    GAME.with_borrow_mut(|g| g.in_car = false);
    clear(&m, Duration::from_millis(1500), t0);
    assert_eq!(bits(), (true, false), "left alone: we are out");
    assert_eq!(crate::car_keys::pending("keys-leave"), 0);
}

#[test]
fn a_resource_stopping_or_failing_to_start_drops_its_clears_and_not_another_ones() {
    let _serial = crate::car_keys::serial_for_test();
    let _free = crate::story::TestMode::new(false);
    let vm = Vm::new("keys-stopping", Limits::CLIENT, |_| {}).unwrap();
    crate::car_keys::queue_for_test("keys-stopping");
    assert_eq!(crate::car_keys::pending("keys-stopping"), 2);
    assert!(super::end_scripts(&vm, "keys-stopping").is_empty());
    assert_eq!(crate::car_keys::pending("keys-stopping"), 0, "stopped");
    crate::car_keys::queue_for_test("keys-failing");
    super::drop_claims(&Rc::new(RefCell::new(Shared::default())), "keys-failing");
    assert_eq!(
        crate::car_keys::pending("keys-failing"),
        0,
        "failed to start"
    );
}

#[test]
fn a_frame_with_nothing_pending_asks_the_game_nothing() {
    let _serial = crate::car_keys::serial_for_test();
    let _free = crate::story::TestMode::new(false);
    let (_vm, m) = script("keys-idle", |_| {});
    crate::car_keys::tick(&m);
    assert!(GAME.with_borrow(|g| g.calls.is_empty()));
}

#[test]
fn a_script_asking_every_frame_writes_once() {
    let _serial = crate::car_keys::serial_for_test();
    let _free = crate::story::TestMode::new(false);
    let (vm, _m) = script("keys-frames", |_| {});
    assert_eq!(call(&vm, "car.unlock_keys()"), (true, None));
    GAME.with_borrow_mut(|g| g.calls.clear());
    for _ in 0..300 {
        assert!(!call(&vm, "car.unlock_keys()").0);
    }
    assert!(GAME.with_borrow(|g| !g.calls.contains(&n::_SET_VEHICLE_NEEDS_KEYS)));
    assert_eq!(
        crate::car_keys::pending("keys-frames"),
        2,
        "two, however often it is asked"
    );
    crate::car_keys::release("keys-frames");
}

/// Both calls refused with `why`, and the car's lock and doors as they were.
fn refused(vm: &Vm, why: &str, what: &str) {
    let before = bits();
    for code in ["car.unlock_keys()", "car.lock_keys()"] {
        assert_eq!(call(vm, code), (false, Some(why.into())), "{what}: {code}");
    }
    assert_eq!(bits(), before, "{what}: the lock was changed");
    assert_eq!(GAME.with_borrow(|g| g.doors), None, "{what}: the doors were changed");
}

/// Both calls done: the same set-up with the refusal taken away. It ends locked.
fn allowed(vm: &Vm, what: &str) {
    assert_eq!(call(vm, "car.unlock_keys()"), (true, None), "{what}");
    assert_eq!(call(vm, "car.lock_keys()"), (true, None), "{what}");
    GAME.with_borrow_mut(|g| g.doors = None);
}

const NOT_OURS: &str = "Sit in the driver's seat of your own car in free roam.";

/// A shared car the server says is `owner`'s, as this game has bound it.
fn shared_car(shared: &Rc<RefCell<Shared>>, id: u32, car: [u64; 2], owner: u32) {
    let object = NetObject {
        auto_place: false,
        id,
        owner,
        kind: ObjectKind::Vehicle,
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
    shared
        .borrow_mut()
        .view
        .as_mut()
        .map(std::sync::Arc::make_mut)
        .unwrap()
        .objects
        .insert(id, object.clone());
    crate::objects::bind_for_test(&object, Guid { low: car[0], high: car[1] });
}

#[test]
fn the_story_refuses_both() {
    let _serial = crate::car_keys::serial_for_test();
    let mode = crate::story::TestMode::new(true);
    let (vm, _m) = script("keys-story", |_| {});
    refused(&vm, NOT_OURS, "the story");
    drop(mode);
    let _free = crate::story::TestMode::new(false);
    allowed(&vm, "free roam");
    crate::car_keys::release("keys-story");
}

#[test]
fn a_mission_car_is_refused_unless_the_mission_is_this_script() {
    let _serial = crate::car_keys::serial_for_test();
    let _free = crate::story::TestMode::new(false);
    let (vm, _m) = script("keys-mission", |g| g.mission = true);
    refused(&vm, NOT_OURS, "another script's mission car");
    GAME.with_borrow_mut(|g| g.this_script = true);
    allowed(&vm, "this script's own");
    crate::car_keys::release("keys-mission");
}

#[test]
fn a_copy_of_another_players_car_is_refused() {
    let _serial = crate::car_keys::serial_for_test();
    let _free = crate::story::TestMode::new(false);
    let car = [9431, 2];
    let (vm, _m) = script("keys-copy", |g| g.car = car);
    let guid = Guid { low: car[0], high: car[1] };
    crate::puppets::copy_for_test(guid, true);
    refused(&vm, NOT_OURS, "a copy");
    crate::puppets::copy_for_test(guid, false);
    allowed(&vm, "not a copy");
    crate::car_keys::release("keys-copy");
}

#[test]
fn a_shared_car_the_server_gives_another_player_is_refused() {
    let _serial = crate::car_keys::serial_for_test();
    let _free = crate::story::TestMode::new(false);
    let car = [9432, 2];
    let (vm, _m, shared) = connected("keys-owner", |g| g.car = car);
    shared_car(&shared, 9432, car, 2);
    refused(&vm, NOT_OURS, "player 2's car");
    shared_car(&shared, 9432, car, 1);
    allowed(&vm, "ours");
    crate::objects::unbind_for_test(9432);
    crate::car_keys::release("keys-owner");
}

#[test]
fn a_car_another_player_drives_is_refused() {
    let _serial = crate::car_keys::serial_for_test();
    let _free = crate::story::TestMode::new(false);
    let car = [9433, 2];
    let (vm, _m, shared) = connected("keys-remote", |g| g.car = car);
    shared_car(&shared, 9433, car, 1);
    // Player 2 says they are at the wheel of the same shared car.
    {
        let mut s = shared.borrow_mut();
        let view = std::sync::Arc::make_mut(s.view.as_mut().unwrap());
        view.players.insert(
            2,
            PlayerInfo {
                id: 2,
                name: "Sam".into(),
                key: "ab".into(),
                fluxer: None,
            },
        );
        let state = PlayerState {
            flags: flags::IN_VEHICLE | flags::DRIVER,
            seat: -1,
            seat_parent: 9433,
            ..PlayerState::default()
        };
        view.states.insert(2, (state, Instant::now()));
    }
    refused(&vm, NOT_OURS, "driven by player 2");
    shared
        .borrow_mut()
        .view
        .as_mut()
        .map(std::sync::Arc::make_mut)
        .unwrap()
        .states
        .remove(&2);
    allowed(&vm, "player 2 got out");
    crate::objects::unbind_for_test(9433);
    crate::car_keys::release("keys-remote");
}

#[test]
fn a_race_or_no_server_refuses_both() {
    let _serial = crate::car_keys::serial_for_test();
    let _lights = crate::car_lights::serial_for_test();
    let _free = crate::story::TestMode::new(false);
    // Put the race lock back, even if an assert fails.
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            crate::race::set_lock(None);
        }
    }
    let _reset = Reset;
    let (vm, _m, shared) = connected("keys-race", |_| {});
    crate::race::set_lock(Some(crate::race::Lock {
        hour: 12,
        minute: 0,
        weather: 0,
        traffic: true,
    }));
    refused(&vm, "A race has the car.", "a race");
    crate::race::set_lock(None);
    let view = shared.borrow_mut().view.take();
    refused(&vm, "Not connected to a server.", "no server");
    shared.borrow_mut().view = view;
    allowed(&vm, "connected, no race");
    crate::car_keys::release("keys-race");
}

#[test]
fn doors_the_game_reads_as_unlocked_are_left_alone() {
    let _serial = crate::car_keys::serial_for_test();
    let _free = crate::story::TestMode::new(false);
    let (vm, _m) = script("keys-doors", |g| g.door_status = 1);
    assert_eq!(call(&vm, "car.unlock_keys()"), (true, None));
    assert_eq!(bits(), (false, false));
    assert!(
        GAME.with_borrow(|g| g.doors.is_none() && !g.calls.contains(&n::SET_VEHICLE_DOORS_LOCKED)),
        "unlocked doors are not set again"
    );
    crate::car_keys::release("keys-doors");
}
