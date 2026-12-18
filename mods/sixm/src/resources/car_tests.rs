//! `car.repair`, `car.flip`, `car.health` and `car.handling` for any resource, on a host that
//! answers only the natives a car's health and its driver's rules are read with.

use std::cell::RefCell;
use std::ffi::{CString, c_char, c_void};
use std::path::PathBuf;
use std::sync::MutexGuard;
use std::time::Instant;

use larp_mod_api::{
    Api, CommandFn, Guid, Mod, RawPad, RawRow, ScriptStartFn, TickFn, VERSION, natives as n,
};
use larp_net::{NetObject, ObjectKind, PlayerInfo, PlayerState};

use super::*;

/// The player's ped and the driver's seat of the car, as the host answers.
const ME: [u64; 2] = [10, 1];
const MODEL: u64 = 0x1234;

struct Game {
    in_car: bool,
    /// The car is dead, and the player's ped is dead: each answers on its own.
    dead: bool,
    ped_dead: bool,
    body: f32,
    broken_windows: Vec<u64>,
    broken_doors: Vec<u64>,
    /// The natives that change the car.
    changes: Vec<u64>,
    /// The car the player is in, and who sits in its driver's seat.
    car: [u64; 2],
    driver: [u64; 2],
    speed: f32,
    at: [f32; 3],
    /// Degrees, rolled onto its side or roof when past 60.
    roll: f32,
    /// The ammo type of any weapon (0: it takes none), how much the player
    /// has, and the most they may carry (0: the game doesn't say).
    ammo: (u32, i32, i32),
}
impl Default for Game {
    fn default() -> Self {
        Game {
            in_car: false,
            dead: false,
            ped_dead: false,
            body: 0.0,
            broken_windows: vec![],
            broken_doors: vec![],
            changes: vec![],
            car: [20, 2],
            driver: ME,
            speed: 0.0,
            at: [100.0, 200.0, 30.0],
            roll: 0.0,
            ammo: (0, 0, 0),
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
            n::GET_ENTITY_MODEL => out[0] = MODEL,
            n::GET_PED_IN_VEHICLE_SEAT => {
                if args[2] as u32 as i32 == -1 {
                    out[..2].copy_from_slice(&g.driver);
                }
            }
            // A car that is not a mission entity.
            n::IS_ENTITY_A_MISSION_ENTITY => {}
            n::GET_ENTITY_SPEED => out[0] = g.speed.to_bits().into(),
            n::GET_ENTITY_COORDS => {
                let [x, y, z] = g.at.map(f32::to_bits);
                (out[0], out[1]) = (u64::from(x) | u64::from(y) << 32, z.into());
            }
            n::GET_ENTITY_ROTATION => out[0] = u64::from(g.roll.to_radians().to_bits()) << 32,
            n::DOES_ENTITY_EXIST => out[0] = 1,
            n::IS_ENTITY_DEAD => out[0] = if args[..2] == ME { g.ped_dead } else { g.dead }.into(),
            n::GET_VEHICLE_BODY_HEALTH => out[0] = g.body.to_bits().into(),
            n::IS_VEHICLE_WINDOW_INTACT => out[0] = (!g.broken_windows.contains(&args[2])).into(),
            n::_IS_VEHICLE_DOOR_BROKEN => out[0] = g.broken_doors.contains(&args[2]).into(),
            n::GET_PED_AMMO_TYPE_FROM_WEAPON => out[0] = g.ammo.0.into(),
            n::GET_PED_AMMO_BY_TYPE if args[2] as u32 == g.ammo.0 => out[0] = g.ammo.1 as u32 as u64,
            // SAFETY: the caller passes a place for one whole number.
            n::GET_MAX_AMMO => unsafe { *(args[2] as *mut i32) = g.ammo.2 },
            n::SET_PED_AMMO_BY_TYPE => g.ammo.1 = g.ammo.1.max((args[3] as u32 as i32).min(g.ammo.2)),
            n::SET_VEHICLE_FIXED => g.changes.push(hash),
            n::SET_VEHICLE_ON_GROUND_PROPERLY => {
                g.changes.push(hash);
                out[0] = 1;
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

fn script(name: &str) -> (Vm, Rc<RefCell<Shared>>, Mod) {
    GAME.with_borrow_mut(|g| *g = Game::default());
    let m = Mod::new(&API, "car-script-test").unwrap();
    let vm = Vm::new(name, Limits::CLIENT, |_| {}).unwrap();
    let shared = Rc::new(RefCell::new(Shared::default()));
    car_functions(&vm, &shared, &m).unwrap();
    (vm, shared, m)
}

#[test]
fn any_resource_reads_the_health_of_the_car_it_is_in() {
    // Not car-tools: the reading is open to every resource.
    let (vm, _shared, _m) = script("garage");
    GAME.with_borrow_mut(|g| {
        (g.in_car, g.body) = (true, 0.75);
        // Windows from bit 0, doors from bit 8: windows 1 and 3, door 2.
        (g.broken_windows, g.broken_doors) = (vec![1, 3], vec![2]);
    });
    vm.load(
        "read",
        "local h = car.health(); assert(h.body == 0.75 and h.parts == 2 + 8 + 1024)",
    )
    .unwrap();
    // A whole car reads no broken part.
    GAME.with_borrow_mut(|g| (g.body, g.broken_windows, g.broken_doors) = (1.0, vec![], vec![]));
    vm.load(
        "whole",
        "local h = car.health(); assert(h.body == 1.0 and h.parts == 0)",
    )
    .unwrap();
}

#[test]
fn health_reads_nothing_on_foot_or_in_a_wreck() {
    let (vm, _shared, _m) = script("garage");
    GAME.with_borrow_mut(|g| g.body = 0.5);
    vm.load("on foot", "assert(car.health() == nil)").unwrap();
    GAME.with_borrow_mut(|g| (g.in_car, g.dead) = (true, true));
    vm.load("wreck", "assert(car.health() == nil)").unwrap();
    // The body health the game gives back must be a number, not a NaN.
    GAME.with_borrow_mut(|g| (g.dead, g.body) = (false, f32::NAN));
    vm.load("unreadable", "assert(car.health() == nil)")
        .unwrap();
}

#[test]
fn handling_answers_false_and_why_on_foot_and_on_an_unchecked_build() {
    let (vm, _shared, _m) = script("garage");
    vm.load(
        "on foot",
        "local r, why = car.handling(); assert(r == false and why == 'You are not in a car.')",
    )
    .unwrap();
    // In a car, but this is not the one game build whose code was read (a test
    // never looks into its own process): nothing is read, and it says why.
    GAME.with_borrow_mut(|g| g.in_car = true);
    vm.load(
        "unchecked",
        "local r, why = car.handling(); assert(r == false and why == 'Handling is not read on this game build.')",
    )
    .unwrap();
}

#[test]
fn handling_gives_plain_numbers_by_section_and_names_what_is_missing() {
    use crate::car_handling_read::{Reading, Val};
    let lua = mlua::Lua::new();
    // Made-up numbers, not a car's.
    let reading = Reading {
        sections: vec![
            ("chassis", vec![("mass", Val::Num(0.25)), ("inertia", Val::Vec3([1.0, 2.0, 3.0]))]),
            ("drivetrain", vec![("gear_count", Val::Whole(7))]),
        ],
        missing: vec!["wheels", "engine"],
        ..Reading::default()
    };
    let t = handling_table(&lua, &reading, Some(0x1234)).unwrap();
    lua.globals().set("h", t).unwrap();
    lua.load(
        "assert(h.chassis.mass == 0.25 and h.chassis.inertia.y == 2.0 and h.drivetrain.gear_count == 7)
         assert(h.missing[1] == 'wheels' and h.missing[2] == 'engine' and #h.missing == 2)
         assert(h.wheels == nil and h.probe == nil)",
    )
    .exec()
    .unwrap();
    // A read with every section leaves no `missing`.
    let t = handling_table(&lua, &Reading::default(), None).unwrap();
    assert!(!t.contains_key("missing").unwrap());
}

/// Free roam as the free-roam mod notes it (`<process> free` in `active.txt`,
/// beside the mod's data folder), in a folder of its own that goes with it.
/// `story::mode` keeps what it read in statics every such test shares, so
/// this holds their lock and makes the mode be read again on the way in and
/// out; the folder, not `LARP_MODS`, is what the game's mode is read from.
struct Roam {
    dir: PathBuf,
    _alone: MutexGuard<'static, ()>,
}

impl Roam {
    fn new(name: &str, note: Option<&str>) -> Roam {
        let alone = crate::story::MODE_TEST
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("sixm-car-test-{}-{name}", std::process::id()));
        let data = dir.join("mods-data/sixm");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::create_dir_all(dir.join("mods-data/larp_freemode")).unwrap();
        DATA.with_borrow_mut(|d| *d = CString::new(data.to_str().unwrap()).unwrap());
        let roam = Roam { dir, _alone: alone };
        roam.note(note);
        roam
    }

    /// What the free-roam mod says this game is in; nothing: it says nothing.
    fn note(&self, mode: Option<&str>) {
        let file = self.dir.join("mods-data/larp_freemode/active.txt");
        match mode {
            Some(mode) => std::fs::write(file, format!("{} {mode}", std::process::id())).unwrap(),
            None => drop(std::fs::remove_file(file)),
        }
        crate::story::read_again();
    }
}

impl Drop for Roam {
    fn drop(&mut self) {
        crate::story::read_again();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn connected(shared: &Rc<RefCell<Shared>>) {
    shared.borrow_mut().view = Some(std::sync::Arc::new(View {
        id: Some(1),
        ..View::default()
    }));
}

/// What a call answers: `true`, or `false` and the reason.
const REPAIR: &str = "car.repair()";
const FLIP: &str = "car.flip()";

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

fn changes() -> Vec<u64> {
    GAME.with_borrow_mut(|g| std::mem::take(&mut g.changes))
}

#[test]
fn the_driver_of_a_car_in_free_roam_repairs_it_and_turns_it_upright() {
    let _roam = Roam::new("success", Some("free"));
    let (vm, shared, _m) = script("garage");
    connected(&shared);
    GAME.with_borrow_mut(|g| (g.in_car, g.body) = (true, 0.5));
    assert_eq!(call(&vm, REPAIR), (true, None));
    assert_eq!(changes(), [n::SET_VEHICLE_FIXED]);
    // Once whole, asking again changes nothing in the game (each repair
    // leaves a record in the game for good).
    GAME.with_borrow_mut(|g| g.body = 1.0);
    for _ in 0..3 {
        assert_eq!(call(&vm, REPAIR), (false, Some("The car is not damaged.".into())));
    }
    assert!(changes().is_empty(), "an undamaged car was repaired");
    GAME.with_borrow_mut(|g| g.body = 0.5);
    // Not while it moves.
    GAME.with_borrow_mut(|g| g.speed = 3.0);
    for code in [REPAIR, FLIP] {
        assert_eq!(call(&vm, code), (false, Some("Stop the car first.".into())));
    }
    assert!(changes().is_empty(), "a car that moves was changed");
    GAME.with_borrow_mut(|g| g.speed = 0.0);
    // On its wheels there is nothing to turn.
    assert_eq!(
        call(&vm, FLIP),
        (
            false,
            Some("The car needs to be on its side or roof.".into())
        )
    );
    assert!(changes().is_empty());
    // On its roof it is stood up, in place.
    GAME.with_borrow_mut(|g| g.roll = 180.0);
    assert_eq!(call(&vm, FLIP), (true, None));
    assert_eq!(changes(), [n::SET_VEHICLE_ON_GROUND_PROPERLY]);
}

#[test]
fn a_car_is_not_turned_with_another_player_beside_it() {
    let _roam = Roam::new("beside", Some("free"));
    let (vm, shared, _m) = script("garage");
    connected(&shared);
    GAME.with_borrow_mut(|g| (g.in_car, g.body, g.roll) = (true, 0.5, 180.0));
    let beside = |metres: f32| {
        let mut s = shared.borrow_mut();
        let view = std::sync::Arc::make_mut(s.view.as_mut().unwrap());
        let state = PlayerState {
            pos: [100.0 + metres, 200.0, 30.0],
            ..PlayerState::default()
        };
        view.players.insert(
            2,
            PlayerInfo {
                id: 2,
                name: "Sam".into(),
                key: "ab".into(),
                fluxer: None,
            },
        );
        view.states.insert(2, (state, Instant::now()));
    };
    beside(2.0);
    assert_eq!(
        call(&vm, FLIP),
        (
            false,
            Some("Another player is too close. Give them room first.".into())
        )
    );
    assert!(changes().is_empty(), "a car was turned onto a player");
    // Room is all it asks: the repair does not mind, and further off it turns.
    assert_eq!(call(&vm, REPAIR), (true, None));
    beside(10.0);
    assert_eq!(call(&vm, FLIP), (true, None));
}

#[test]
fn only_the_driver_in_free_roam_of_a_car_that_is_theirs_can_repair_or_flip() {
    let (vm, shared, _m) = script("garage");
    GAME.with_borrow_mut(|g| (g.in_car, g.body, g.roll) = (true, 0.5, 180.0));
    // Without a connection there is no shared car to be the driver of.
    let roam = Roam::new("refused", Some("free"));
    for code in [REPAIR, FLIP] {
        assert_eq!(
            call(&vm, code),
            (false, Some("Not connected to a server.".into()))
        );
    }
    connected(&shared);
    // Every call below is refused with the same words, and changes nothing.
    let refused = |what: &str| {
        for code in [REPAIR, FLIP] {
            assert_eq!(
                call(&vm, code),
                (
                    false,
                    Some("Stop in the driver's seat of your own car in free roam.".into())
                ),
                "{what}"
            );
        }
        assert!(changes().is_empty(), "{what}: the car was changed");
    };
    // The same car, set up as the cases above need it: it can be done.
    assert_eq!(call(&vm, REPAIR), (true, None));
    changes();
    // Not the game's free roam: the story, or a mode nobody says.
    roam.note(Some("story"));
    refused("story mode");
    roam.note(None);
    refused("a mode that is not known");
    roam.note(Some("free"));
    // In the car, but another ped holds the driver's seat.
    GAME.with_borrow_mut(|g| g.driver = [30, 1]);
    refused("a passenger's seat");
    // In the car with nobody at the wheel: not the driver either.
    GAME.with_borrow_mut(|g| g.driver = [0, 0]);
    refused("a passenger's seat, the driver's empty");
    GAME.with_borrow_mut(|g| g.driver = ME);
    // On foot.
    GAME.with_borrow_mut(|g| g.in_car = false);
    refused("on foot");
    GAME.with_borrow_mut(|g| g.in_car = true);
    // A wreck, with the player alive.
    GAME.with_borrow_mut(|g| g.dead = true);
    refused("a wreck");
    GAME.with_borrow_mut(|g| g.dead = false);
    // A dead player in a car that is whole.
    GAME.with_borrow_mut(|g| g.ped_dead = true);
    refused("a dead player");
    GAME.with_borrow_mut(|g| g.ped_dead = false);
    assert_eq!(call(&vm, REPAIR), (true, None), "the set-up lost its car");
    let s = shared.borrow();
    assert!(
        s.car_tool.is_none() && s.repair.is_none(),
        "a script call must not queue what car-tools holds"
    );
}

#[test]
fn a_shared_car_is_the_drivers_only_while_it_is_theirs() {
    let _roam = Roam::new("owner", Some("free"));
    let (vm, shared, _m) = script("garage");
    // A shared car this game has bound, which the server says is `owner`'s.
    let car = [9020, 2];
    let object = |owner: u32| NetObject { auto_place: false,
        id: 9020,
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
    let own = |owner: u32| {
        let mut s = shared.borrow_mut();
        let view = std::sync::Arc::make_mut(s.view.get_or_insert_with(Default::default));
        view.id = Some(1);
        view.objects.insert(9020, object(owner));
        crate::objects::bind_for_test(
            &object(owner),
            Guid {
                low: car[0],
                high: car[1],
            },
        );
    };
    GAME.with_borrow_mut(|g| (g.in_car, g.body, g.roll, g.car) = (true, 0.5, 180.0, car));
    // Another player's: it is theirs to repair, not ours, though we sit in it.
    own(2);
    for code in [REPAIR, FLIP] {
        assert_eq!(
            call(&vm, code),
            (
                false,
                Some("Stop in the driver's seat of your own car in free roam.".into())
            )
        );
    }
    assert!(changes().is_empty(), "another player's car was changed");
    // Ours: the same car, the same seat.
    own(1);
    assert_eq!(call(&vm, REPAIR), (true, None));
    assert_eq!(call(&vm, FLIP), (true, None));
    assert_eq!(
        changes(),
        [n::SET_VEHICLE_FIXED, n::SET_VEHICLE_ON_GROUND_PROPERLY]
    );
    crate::objects::unbind_for_test(9020);
}

#[test]
fn the_street_is_cleared_only_in_free_roam_and_within_a_sane_circle() {
    let roam = Roam::new("street", Some("story"));
    let (vm, _shared, _m) = script("admin");
    vm.load("story", "local n, why = car.clear_street(10) assert(n == false and why == 'not in free roam', why)").unwrap();
    roam.note(Some("free"));
    // Nothing of the game is there to look through in a test.
    vm.load("free", "local n, why = car.clear_street(10, {x = 1, y = 2, z = 3}) assert(n == false and why == 'no native', why)").unwrap();
    for bad in ["0", "101", "0/0", "-5", "10, {x = 1, y = 2}", "10, {x = 1, y = 0/0, z = 3}", ""] {
        assert!(vm.load("bad", &format!("car.clear_street({bad})")).is_err(), "{bad}");
    }
    assert!(changes().is_empty());
}

#[test]
fn ammo_is_counted_for_a_weapon_that_takes_some() {
    use crate::world::{ammo_of, fill_ammo};
    let (_vm, _shared, m) = script("armoury");
    let me = Guid { low: ME[0], high: ME[1] };
    let has = |ammo| GAME.with_borrow_mut(|g| g.ammo = ammo);
    assert_eq!(ammo_of(&m, me, 7), None, "a knife, or a weapon they don't carry");
    has((9, 0, 80));
    assert_eq!(ammo_of(&m, me, 7), Some((0, Some(80))), "an empty gun is not a knife");
    has((9, 76, 80));
    assert_eq!(ammo_of(&m, me, 7), Some((76, Some(80))));
    has((9, 76, 0));
    assert_eq!(ammo_of(&m, me, 7), Some((76, None)));
    // Filling goes by the same numbers: up, never down.
    has((9, 76, 80));
    assert!(!fill_ammo(&m, me, 7, Some(30)));
    assert!(fill_ammo(&m, me, 7, None));
    assert_eq!(ammo_of(&m, me, 7), Some((80, Some(80))));
}
