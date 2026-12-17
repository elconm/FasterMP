//! Streamed door policy and on-demand lookup for the supported title. Never retain engine pointers.
use crate::pool;
use larp_mod_api::{Mod, Vector3, game, script::object};

fn read<const N: usize>(address: usize) -> Option<[u8; N]> {
    let mut bytes = [0; N];
    pool::copy(address, &mut bytes).then_some(bytes)
}

fn pointer(address: usize) -> Option<usize> {
    let value = usize::from_le_bytes(read(address)?);
    (0x10000..0x8000_0000_0000)
        .contains(&value)
        .then_some(value)
}

fn word(address: usize) -> Option<u32> {
    Some(u32::from_le_bytes(read(address)?))
}

fn valid_handle(handle: u32, tag: u32, capacity: u32) -> bool {
    let index = handle & 0x1ffff;
    index != 0x1ffff
        && index < capacity
        && tag & 0x1ffff == 0x1ffff
        && tag & 0x7fe0000 == handle & 0xfffe0000
}

// The physics lookup at title+0x3ce3b40 uses the handle at door+0x2c.
// Resolve its generation before reading the attached object's world transform.
fn position(base: usize, pool: usize, door: usize, id: u64) -> Option<Vector3> {
    if pointer(door)? != base + 0x633f2b0 || u64::from_le_bytes(read(door + 16)?) != id {
        return None;
    }
    let handle = word(door + 0x2c)?;
    let index = (handle & 0x1ffff) as usize;
    let capacity = word(pool + 12)?;
    if index >= capacity as usize || index == 0x1ffff {
        return None;
    }
    let tag = pointer(pool + 40)? + index * 4;
    if !valid_handle(handle, word(tag)?, capacity) {
        return None;
    }
    let record = pointer(pool)? + index * 0x110;
    if pointer(record)? != base + 0x633e180 {
        return None;
    }
    let entity = pointer(record + 0x38)?;
    if pointer(entity)? != base + 0x6535930 {
        return None;
    }
    let [x, y, z] = [0x90, 0x94, 0x98].map(|offset| word(entity + offset).map(f32::from_bits));
    let at = Vector3::new(x?, y?, z?);
    (word(door + 0x2c)? == handle
        && valid_handle(handle, word(tag)?, capacity)
        && pointer(record + 0x38)? == entity)
        .then_some(at)
}

// Mirror the predicate at title+0x3ce1100. Bit zero distinguished the locked apartment
// from the passable door even while both were closed.
fn state_bit(flags: u32) -> bool {
    flags & 1 != 0 && flags & 0x280000 != 0x80000
}

#[test]
fn door_state_predicate() {
    assert!(state_bit(0x01000001));
    assert!(!state_bit(0));
    assert!(!state_bit(0x80001));
    assert!(state_bit(0x280001));
}

fn registry() -> Result<(usize, usize, usize, Vec<u8>), String> {
    let base = pool::title().ok_or("unsupported title")?;
    if !pool::matches_code(0x6867f6, &[0x8b, 0x15, 0x84, 0xc0, 0x59, 0x07])
        || !pool::matches_code(0x686807, &[0x48, 0x8b, 5, 0x7a, 0xc0, 0x59, 7])
        || !pool::matches_code(0x3ce3b52, &[0x8b, 0x4e, 0x2c, 0xe8, 0x86, 0x68, 0x7c, 1])
    {
        return Err("door lookup code mismatch".into());
    }
    let registry = base + 0x7c22880;
    let count = word(registry)
        .filter(|n| n.is_power_of_two() && *n <= 4096)
        .ok_or("door registry unavailable")?;
    let table = pointer(registry + 8).ok_or("door table unavailable")?;
    let physics = pointer(base + 0xabbe2e8).ok_or("door physics unavailable")?;
    if word(physics + 8) != Some(0x110) || word(physics + 48) != Some(0x1ffff) {
        return Err("door physics layout mismatch".into());
    }
    // Each bucket has sixteen control bytes followed by sixteen key/value pairs.
    let mut bytes = vec![0; count as usize * 0x110];
    if !pool::copy(table, &mut bytes) {
        return Err("door snapshot unavailable".into());
    }
    Ok((base, physics, table, bytes))
}

fn radius(arg: Option<&str>) -> Result<u16, String> {
    match arg {
        None => Ok(50),
        Some(value) => value
            .parse::<u16>()
            .ok()
            .filter(|n| (1..=250).contains(n))
            .ok_or_else(|| "usage: doorprobe [metres 1..250]".into()),
    }
}

#[test]
fn doorprobe_range() {
    assert_eq!(radius(None), Ok(50));
    for value in [1, 12, 50, 100, 250] {
        assert_eq!(radius(Some(&value.to_string())), Ok(value));
    }
    for bad in ["0", "251", "-1", "NaN", "1.5"] {
        assert!(radius(Some(bad)).is_err());
    }
}

pub fn report(m: &Mod, arg: Option<&str>) -> Result<String, String> {
    let range = radius(arg)?;
    let player = game::player_ped(m).ok_or("player unavailable")?;
    let here = game::coords(m, player).ok_or("position unavailable")?;
    let (base, physics, table, bytes) = registry()?;
    let registry = base + 0x7c22880;
    let count = (bytes.len() / 0x110) as u32;
    let mut candidates = Vec::new();
    let mut resolved = 0;
    for (id, door) in entries(&bytes) {
        let Some(at) = position(base, physics, door, id) else {
            continue;
        };
        resolved += 1;
        let distance = here.distance(at);
        if distance <= f32::from(range)
            && let (Some(flags), Some(profile)) = (word(door + 0x34), read::<3>(door + 0x105))
            && read(door + 0x10) == Some(id.to_le_bytes())
        {
            candidates.push((distance, id, at, flags, profile));
        }
    }
    if pointer(registry + 8) != Some(table)
        || word(registry) != Some(count)
        || pointer(base + 0xabbe2e8) != Some(physics)
    {
        return Err("door snapshot changed, retry doorprobe".into());
    }
    candidates.sort_by(|a, b| a.0.total_cmp(&b.0));
    const PREVIEW: usize = 20;
    let total = candidates.len();
    let locked = candidates.iter().filter(|row| state_bit(row.3)).count();
    let mut lines = vec![format!(
        "{resolved} positioned doors, {total} within {range}m. Lock bit set: {locked}, clear: {}. Closed and locked are separate.",
        total - locked
    )];
    m.log(&format!("doorprobe: {}", lines[0]));
    // Log every matching lock bit, bounding console output and extra native calls.
    for (index, (distance, id, at, flags, profile)) in candidates.into_iter().enumerate() {
        let bit = state_bit(flags);
        let label = if bit { "set" } else { "clear" };
        let movement = if flags & OPEN_BLOCK != 0 {
            "set"
        } else {
            "clear"
        };
        let summary =
            format!("{distance:.2}m id={id:016x} lock_bit={label} movement_block={movement}");
        let details = if index < PREVIEW {
            let loaded = object::door_system_get_is_physics_loaded(m, id);
            let closed = object::is_door_closed(m, id);
            lines.push(format!("{summary} closed={closed:?}"));
            format!(" physics={loaded:?} closed={closed:?}")
        } else {
            String::new()
        };
        m.log(&format!("doorprobe: {summary} at=({:.2},{:.2},{:.2}){details} state_bit={bit} flags={flags:08x} profile={profile:?}",at.x,at.y,at.z));
    }
    if total > PREVIEW {
        lines.push(format!(
            "Nearest {PREVIEW} shown. All {total} logged to sixm-host.log."
        ));
    }
    Ok(lines.join("\n"))
}

const SET_DOOR_RATIO: u64 = 0x63a4c87d28a78abd;
const OPEN_BLOCK: u32 = 0x00200000;
const DOOR_OPEN_TEST_DURATION: Duration = Duration::from_secs(30);

struct OpenTrial {
    started: Instant,
    reported: bool,
    doors: Vec<OpenDoor>,
}

struct OpenDoor {
    id: u64,
    handle: u32,
    cleared_block: bool,
}

fn open_block_override(m: &Mod, id: u64, clear: bool) -> bool {
    let select = if clear { OPEN_BLOCK } else { 0 };
    let release = if clear { 0 } else { OPEN_BLOCK };
    let args = larp_mod_api::Args::new()
        .u64(id)
        .int(0)
        .int(select as i32)
        .int(0)
        .int(release as i32);
    m.call(OVERRIDE, &args).is_some()
}

fn owns_open_block_override(door: usize, handle: u32) -> bool {
    word(door + 0x2c) == Some(handle)
        && word(door + 0x78).is_some_and(|mask| mask & OPEN_BLOCK != 0)
        && word(door + 0x7c).is_some_and(|bits| bits & OPEN_BLOCK == 0)
}

fn open_block_unclaimed(door: usize) -> bool {
    // The setter can replace other script overrides for the selected bit.
    (7..=12).all(|layer| word(door + 0x40 + layer * 8).is_some_and(|mask| mask & OPEN_BLOCK == 0))
}

fn release_open_trial(m: &Mod, trial: &OpenTrial) {
    if !trial.doors.iter().any(|door| door.cleared_block) {
        return;
    }
    let Ok((base, _, _, bytes)) = registry() else {
        m.log("dooropen: registry unavailable when releasing the temporary flag override");
        return;
    };
    for (id, door) in entries(&bytes) {
        if let Some(opened) = trial
            .doors
            .iter()
            .find(|target| target.id == id && target.cleared_block)
            && pointer(door) == Some(base + 0x633f2b0)
            && read(door + 0x10) == Some(id.to_le_bytes())
            && owns_open_block_override(door, opened.handle)
        {
            let released = open_block_override(m, id, false);
            m.log(&format!(
                "dooropen: {id:016X} temporary override release sent={released}"
            ));
        }
    }
}

fn open_natives_supported(m: &Mod) -> bool {
    m.native_exists(SET_DOOR_RATIO)
        && pool::matches_code(0x3cd6fa1, &[0xc5, 0xfa, 0x10, 0x48, 8, 0x83, 0x78, 0x10, 0])
        && pool::matches_code(0x2c17f30, &[0x89, 0xca, 0x81, 0xe2, 0, 0, 0x28, 0])
}

fn set_door_ratio(m: &Mod, id: u64, ratio: f32) -> bool {
    let args = larp_mod_api::Args::new()
        .u64(id)
        .float(ratio)
        .bool(true)
        .bool(false);
    m.call(SET_DOOR_RATIO, &args).is_some()
}

pub fn open_command(m: &Mod, mut words: impl Iterator<Item = String>) -> Result<String, String> {
    if !crate::story::free(m)
        || !crate::net::view().is_some_and(|view| {
            crate::net::empty_world(&view)
        })
    {
        return Err("dooropen requires an empty-world Free Roam session".into());
    }

    let ratio = words.next().map_or(Ok(1.0_f32), |text| {
        text.parse::<f32>()
            .map_err(|_| "open ratio must be a number".to_string())
    })?;
    if !ratio.is_finite() || !(-1.0..=1.0).contains(&ratio) || words.next().is_some() {
        return Err("usage: dooropen [ratio -1..1]".into());
    }
    let mut state = STATE.lock().unwrap();
    if let Some(previous) = state.open_trial.take() {
        release_open_trial(m, &previous);
    }

    let (base, physics, _, bytes) = registry()?;
    if !open_natives_supported(m) || !m.native_exists(OVERRIDE) {
        return Err("door movement natives unavailable for this game build".into());
    }
    let player = game::player_ped(m).ok_or("player unavailable")?;
    let here = game::coords(m, player).ok_or("position unavailable")?;
    let mut nearby: Vec<_> = entries(&bytes)
        .filter_map(|(id, door)| {
            let at = position(base, physics, door, id)?;
            let distance = here.distance(at);
            (distance <= 5.0 && object::door_system_get_is_physics_loaded(m, id) == Some(true))
                .then_some((distance, id, door, at))
        })
        .collect();
    nearby.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    let Some(&(_, _, _, target_at)) = nearby.first() else {
        return Err("no loaded registered door within 5m".into());
    };

    let mut trial = OpenTrial {
        started: Instant::now(),
        reported: false,
        doors: Vec::new(),
    };
    let mut lines = Vec::new();
    for (_, id, door, _) in nearby
        .into_iter()
        .filter(|row| row.3.distance(target_at) <= 1.5)
        .take(2)
    {
        let info = request_open(m, &state.rules, &mut trial, id, door, ratio);
        let line = format!("{id:016X} {info}");
        m.log(&format!("dooropen: {line}"));
        lines.push(line);
    }
    if !trial.doors.is_empty() {
        state.open_trial = Some(trial);
    }
    Ok(lines.join("\n"))
}

fn request_open(
    m: &Mod,
    rules: &BTreeMap<u64, bool>,
    trial: &mut OpenTrial,
    id: u64,
    door: usize,
    ratio: f32,
) -> String {
    if rules.get(&id) == Some(&true) {
        return "locked by server resource".into();
    }
    let Some(handle) = word(door + 0x2c) else {
        return "door handle unavailable".into();
    };
    let Some(before) = word(door + 0x34) else {
        return "door flags unavailable".into();
    };
    if state_bit(before) {
        return format!("door still locked (flags={before:08x})");
    }
    let blocked = before & OPEN_BLOCK != 0;
    if blocked {
        if !open_block_unclaimed(door) {
            return format!("opening flag controlled by another script (flags={before:08x})");
        }
        if !open_block_override(m, id, true) {
            return "opening flag override call failed".into();
        }
    }
    trial.doors.push(OpenDoor {
        id,
        handle,
        cleared_block: blocked,
    });
    let Some(after) = word(door + 0x34) else {
        return "door flags unavailable after override".into();
    };
    if after & 0x00300000 != 0 || after & 0x00280000 == 0x00080000 {
        return format!("game still blocks angle changes (flags {before:08x} -> {after:08x})");
    }
    if !set_door_ratio(m, id, ratio) {
        return "door movement native call failed".into();
    }
    format!(
        "open ratio {ratio:.2} requested (flags {before:08x} -> {after:08x}). Check sixm-host.log for the resulting closed state."
    )
}

#[test]
fn rejects_stale_or_unallocated_door_handles() {
    assert!(valid_handle(0x181395, 0x19ffff, 0x6b6c));
    assert!(!valid_handle(0x181395, 0x1bffff, 0x6b6c));
    assert!(!valid_handle(0x181395, 0x190000, 0x6b6c));
    assert!(!valid_handle(0x181395, 0x19ffff, 0x1395));
    assert!(!valid_handle(0x1ffff, 0x1ffff, 0x20000));
}

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};
const OVERRIDE: u64 = 0x395269f19e3f424e;
#[derive(Default)]
struct Session {
    open_trial: Option<OpenTrial>,
    open_block_held: BTreeMap<u64, u32>,
    rules: BTreeMap<u64, bool>,
    open_rules: BTreeMap<u64, f32>,
    open_applied: BTreeMap<u64, (u32, f32)>,
    open_unsupported_logged: bool,
    held: BTreeMap<u64, bool>,
    /// Doors without a resource's rule default to unlocked
    /// (`unlock_doors`); without it they stay as the game has them.
    unlock: bool,
    scan_cursor: usize,
    last: Option<Instant>,
    error: Option<String>,
}
static STATE: Mutex<Session> = Mutex::new(Session {
    open_trial: None,
    open_block_held: BTreeMap::new(),
    rules: BTreeMap::new(),
    open_rules: BTreeMap::new(),
    open_applied: BTreeMap::new(),
    open_unsupported_logged: false,
    held: BTreeMap::new(),
    unlock: true,
    scan_cursor: 0,
    last: None,
    error: None,
});

fn decode(args: &[serde_json::Value]) -> Option<BTreeMap<u64, bool>> {
    let [serde_json::Value::Object(map)] = args else {
        return None;
    };
    if map.len() > 256 {
        return None;
    }
    let mut out = BTreeMap::new();
    for (id, lock) in map {
        if id.len() != 16 || !id.bytes().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        let id = u64::from_str_radix(id, 16).ok()?;
        if id == 0 || out.insert(id, lock.as_bool()?).is_some() {
            return None;
        }
    }
    Some(out)
}

pub fn snapshot(m: &Mod, args: &[serde_json::Value]) {
    let Some(rules) = decode(args) else {
        m.log("doors: invalid policy snapshot");
        return;
    };
    STATE.lock().unwrap().rules = rules;
}

fn decode_open(args: &[serde_json::Value]) -> Option<BTreeMap<u64, f32>> {
    let [serde_json::Value::Object(map)] = args else {
        return None;
    };
    if map.len() > 256 {
        return None;
    }
    let mut out = BTreeMap::new();
    for (id, value) in map {
        if id.len() != 16 || !id.bytes().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        let id = u64::from_str_radix(id, 16).ok()?;
        let ratio = value.as_f64()?;
        if id == 0 || !ratio.is_finite() || !(-1.0..=1.0).contains(&ratio) {
            return None;
        }
        let ratio = if ratio == 0.0 { 0.0 } else { ratio as f32 };
        if out.insert(id, ratio).is_some() {
            return None;
        }
    }
    Some(out)
}

pub fn open_snapshot(m: &Mod, args: &[serde_json::Value]) {
    let Some(rules) = decode_open(args) else {
        m.log("doors: invalid open policy snapshot");
        return;
    };
    let mut state = STATE.lock().unwrap();
    // Forget applied records for cleared or changed ratios so a later
    // re-apply runs cleanly even when the same handle stays loaded.
    state.open_applied.retain(|id, (_, applied)| {
        rules
            .get(id)
            .is_some_and(|want| (*want - *applied).abs() < 1e-4)
    });
    state.open_rules = rules;
}

#[derive(Debug, PartialEq)]
enum OpenAction {
    Forget,
    Keep,
    Apply(f32),
}

fn open_ratio_plan(
    rule: Option<bool>,
    open_rule: Option<f32>,
    applied: Option<(u32, f32)>,
    handle: u32,
    flags: u32,
) -> OpenAction {
    if rule == Some(true) {
        return OpenAction::Forget;
    }
    let Some(want) = open_rule else {
        return OpenAction::Forget;
    };
    if state_bit(flags) || flags & 0x00300000 != 0 || flags & 0x00280000 == 0x00080000 {
        return OpenAction::Forget;
    }
    if applied.is_some_and(|(h, r)| h == handle && (r - want).abs() < 1e-4) {
        return OpenAction::Keep;
    }
    OpenAction::Apply(want)
}

// Script layer 0 maps to engine layer 7. Select, value and release masks
// only address bit zero. Never replace a higher layer or copy back saved flags.
fn change(m: &Mod, id: u64, lock: Option<bool>) -> bool {
    let args = larp_mod_api::Args::new()
        .u64(id)
        .int(0)
        .int(lock.is_some() as i32)
        .int(lock.unwrap_or(false) as i32)
        .int(lock.is_none() as i32);
    m.call(OVERRIDE, &args).is_some()
}

#[derive(Debug, PartialEq)]
enum Action {
    Keep,
    Forget,
    Set(bool),
    Release,
}
fn desired_lock(unlock_doors: bool, rule: Option<bool>, open_rule: Option<f32>) -> Option<bool> {
    if let Some(lock) = rule {
        Some(lock)
    } else if unlock_doors || open_rule.is_some() {
        Some(false)
    } else {
        None
    }
}

fn plan(
    held: Option<bool>,
    layer: Option<bool>,
    higher: bool,
    current: bool,
    desired: Option<bool>,
) -> Action {
    if layer.is_some() && held != layer {
        return Action::Forget;
    }
    if higher {
        return if held.is_some() && held == layer {
            Action::Release
        } else {
            Action::Forget
        };
    }
    let Some(desired) = desired else {
        return if held.is_some() && held == layer {
            Action::Release
        } else {
            Action::Forget
        };
    };
    if layer == Some(desired) {
        return Action::Keep;
    }
    if layer.is_none() && current == desired {
        return Action::Forget;
    }
    Action::Set(desired)
}

fn entries(bytes: &[u8]) -> impl Iterator<Item = (u64, usize)> + '_ {
    bytes
        .chunks_exact(0x110)
        .flat_map(|bucket| bucket[..16].iter().zip(bucket[16..].chunks_exact(16)))
        .filter_map(|(&control, pair)| {
            if control >= 128 {
                return None;
            }
            let id = u64::from_le_bytes(pair[..8].try_into().ok()?);
            let door = usize::from_le_bytes(pair[8..].try_into().ok()?);
            (id != 0 && id as u8 & 127 == control && (0x10000..0x8000_0000_0000).contains(&door))
                .then_some((id, door))
        })
}

#[derive(Debug, PartialEq)]
enum MovementOverride {
    Clear,
    Release,
}

fn movement_override(
    owns_override: bool,
    desired: Option<bool>,
    flags: u32,
    script_mask: u32,
) -> Option<MovementOverride> {
    if owns_override {
        return (desired != Some(false)).then_some(MovementOverride::Release);
    }
    (desired == Some(false) && flags & OPEN_BLOCK != 0 && script_mask & OPEN_BLOCK == 0)
        .then_some(MovementOverride::Clear)
}

fn update_open_block(
    m: &Mod,
    held: &mut BTreeMap<u64, u32>,
    id: u64,
    door: usize,
    desired: Option<bool>,
    data: &[u8; 0xa8],
    mut loaded: impl FnMut() -> bool,
) -> bool {
    let field = |offset: usize| u32::from_le_bytes(data[offset..offset + 4].try_into().unwrap());
    let handle = field(0x2c);
    let owns_override = held.get(&id) == Some(&handle)
        && field(0x78) & OPEN_BLOCK != 0
        && field(0x7c) & OPEN_BLOCK == 0;
    if !owns_override {
        held.remove(&id);
    }
    let script_mask = (7..=12).fold(0, |mask, layer| mask | field(0x40 + layer * 8));
    match movement_override(owns_override, desired, field(0x34), script_mask) {
        Some(MovementOverride::Release) => {
            if open_block_override(m, id, false) {
                held.remove(&id);
            }
            true
        }
        Some(MovementOverride::Clear) if loaded() => {
            if open_block_override(m, id, true) && owns_open_block_override(door, handle) {
                held.insert(id, handle);
            }
            true
        }
        _ => false,
    }
}

#[test]
fn door_policy_clears_movement_flags_without_overriding_resource_locks() {
    use MovementOverride::*;
    assert_eq!(
        movement_override(false, Some(false), 0x01270000, 0),
        Some(Clear)
    );
    assert_eq!(
        movement_override(false, Some(false), 0x01200000, 1),
        Some(Clear)
    );
    assert_eq!(movement_override(false, Some(false), 0x01000000, 0), None);
    assert_eq!(movement_override(false, Some(true), OPEN_BLOCK, 0), None);
    assert_eq!(movement_override(false, None, OPEN_BLOCK, 0), None);
    assert_eq!(
        movement_override(false, Some(false), OPEN_BLOCK, OPEN_BLOCK),
        None
    );
    assert_eq!(movement_override(true, Some(false), 0, OPEN_BLOCK), None);
    assert_eq!(
        movement_override(true, Some(true), 0, OPEN_BLOCK),
        Some(Release)
    );
    assert_eq!(movement_override(true, None, 0, OPEN_BLOCK), Some(Release));
}

fn scan(m: &Mod, state: &mut Session) -> Result<(), String> {
    let (base, physics, table, bytes) = registry()?;
    if !m.native_exists(OVERRIDE)
        || !pool::matches_code(
            0x3cd5ff0,
            &[0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0],
        )
    {
        return Err("unsupported override native".into());
    }
    if pointer(base + 0x7c22888) != Some(table)
        || word(base + 0x7c22880) != Some((bytes.len() / 0x110) as u32)
        || pointer(base + 0xabbe2e8) != Some(physics)
    {
        return Err("registry changed".into());
    }
    let can_open = if state.open_rules.is_empty() {
        false
    } else if open_natives_supported(m) {
        true
    } else {
        if !state.open_unsupported_logged {
            state.open_unsupported_logged = true;
            m.log("doors: door movement natives unavailable for this game build");
        }
        false
    };
    let mut changes = 0;
    let mut seen = std::collections::BTreeSet::new();
    let mut doors: Vec<_> = entries(&bytes).collect();
    if !doors.is_empty() {
        let start = state.scan_cursor % doors.len();
        doors.rotate_left(start);
        state.scan_cursor = start;
    }
    for (offset, (id, door)) in doors.into_iter().enumerate() {
        if state.held.contains_key(&id)
            || state.open_block_held.contains_key(&id)
            || state.open_applied.contains_key(&id)
        {
            seen.insert(id);
        }
        // Read flags and override masks together. Resolve physics only for changes.
        let Some(data) = read::<0xa8>(door) else {
            continue;
        };
        if data[..8] != (base + 0x633f2b0).to_le_bytes() || data[16..24] != id.to_le_bytes() {
            continue;
        }
        let flags = u32::from_le_bytes(data[52..56].try_into().unwrap());
        let layer = (data[0x78] & 1 != 0).then_some(data[0x7c] & 1 != 0);
        let higher = (8..=12).any(|i| data[0x40 + i * 8] & 1 != 0);
        let rule = state.rules.get(&id).copied();
        let open_rule = state.open_rules.get(&id).copied();
        let desired = desired_lock(state.unlock, rule, open_rule);
        // Without `unlock_doors` only doors with an active rule — or an
        // override we still hold that now needs releasing — are visited.
        if desired.is_none()
            && !state.held.contains_key(&id)
            && !state.open_block_held.contains_key(&id)
            && !state.open_applied.contains_key(&id)
        {
            continue;
        }
        let mut loaded_cache = None;
        let mut loaded = || {
            *loaded_cache.get_or_insert_with(|| {
                position(base, physics, door, id).is_some()
                    && object::door_system_get_is_physics_loaded(m, id) == Some(true)
            })
        };
        // Work from the same door snapshot and charge all writes against the scan limit.
        // A lock rule yields the movement flag override as well as setting the lock bit.
        if update_open_block(
            m,
            &mut state.open_block_held,
            id,
            door,
            desired,
            &data,
            &mut loaded,
        ) {
            if state.open_block_held.contains_key(&id) {
                seen.insert(id);
            }
            changes += 1;
            if changes >= 16 {
                state.scan_cursor += offset + 1;
                return Ok(());
            }
        }
        let action = plan(
            state.held.get(&id).copied(),
            layer,
            higher,
            state_bit(flags),
            desired,
        );
        match action {
            Action::Forget => {
                state.held.remove(&id);
            }
            Action::Keep => {}
            Action::Set(lock) => {
                if !loaded() {
                    continue;
                }
                if !change(m, id, Some(lock)) {
                    return Err("override call failed".into());
                }
                state.held.insert(id, lock);
                seen.insert(id);
                changes += 1;
                if changes >= 16 {
                    state.scan_cursor += offset + 1;
                    return Ok(());
                }
            }
            Action::Release => {
                if !loaded() {
                    continue;
                }
                if !change(m, id, None) {
                    return Err("override call failed".into());
                }
                state.held.remove(&id);
                changes += 1;
                if changes >= 16 {
                    state.scan_cursor += offset + 1;
                    return Ok(());
                }
            }
        }
        if rule == Some(true) || open_rule.is_none() {
            state.open_applied.remove(&id);
            continue;
        }
        if !can_open {
            continue;
        }
        if pointer(door) != Some(base + 0x633f2b0) || read(door + 16) != Some(id.to_le_bytes()) {
            continue;
        }
        let (Some(handle), Some(after_flags)) = (word(door + 0x2c), word(door + 0x34)) else {
            continue;
        };
        match open_ratio_plan(
            rule,
            open_rule,
            state.open_applied.get(&id).copied(),
            handle,
            after_flags,
        ) {
            OpenAction::Forget => {
                state.open_applied.remove(&id);
            }
            OpenAction::Keep => {
                seen.insert(id);
            }
            OpenAction::Apply(want) => {
                if !loaded() {
                    continue;
                }
                if set_door_ratio(m, id, want) {
                    state.open_applied.insert(id, (handle, want));
                    seen.insert(id);
                }
                changes += 1;
                if changes >= 16 {
                    state.scan_cursor += offset + 1;
                    return Ok(());
                }
            }
        }
    }
    state.held.retain(|id, _| seen.contains(id));
    state.open_block_held.retain(|id, _| seen.contains(id));
    state.open_applied.retain(|id, _| seen.contains(id));
    Ok(())
}

fn release(m: &Mod, state: &mut Session) {
    if let Some(trial) = state.open_trial.take() {
        release_open_trial(m, &trial);
    }
    state.open_applied.clear();
    state.open_unsupported_logged = false;
    let held = std::mem::take(&mut state.held);
    let open_block_held = std::mem::take(&mut state.open_block_held);
    if !held.is_empty() || !open_block_held.is_empty() {
        if let Ok((base, _, _, bytes)) = registry() {
            for (id, door) in entries(&bytes) {
                if let Some(&handle) = open_block_held.get(&id)
                    && pointer(door) == Some(base + 0x633f2b0)
                    && read(door + 0x10) == Some(id.to_le_bytes())
                    && owns_open_block_override(door, handle)
                    && !open_block_override(m, id, false)
                {
                    m.log(&format!(
                        "doors: movement flag override release failed for {id:016X}"
                    ));
                }
                let Some(&lock) = held.get(&id) else { continue };
                if pointer(door) != Some(base + 0x633f2b0)
                    || read(door + 16) != Some(id.to_le_bytes())
                    || word(door + 0x78).map(|v| v & 1) != Some(1)
                    || word(door + 0x7c).map(|v| v & 1) != Some(lock as u32)
                {
                    continue;
                }
                if !change(m, id, None) {
                    m.log(&format!(
                        "doors: release failed for {id:016x} (locked={lock})"
                    ))
                }
            }
        } else {
            m.log("doors: registry unavailable on release")
        }
    }
    state.last = None;
    state.error = None;
    state.scan_cursor = 0;
}

pub fn disconnected(m: &Mod) {
    let mut state = STATE.lock().unwrap();
    release(m, &mut state);
    state.rules.clear();
    state.open_rules.clear();
}

pub fn tick(m: &Mod, empty: bool, unlock: bool) {
    let mut state = STATE.lock().unwrap();
    state.unlock = unlock;
    if !empty {
        if state.last.is_some() || state.open_trial.is_some() {
            release(m, &mut state)
        }
        return;
    }
    if state
        .last
        .is_some_and(|last| last.elapsed() < Duration::from_millis(500))
    {
        return;
    }
    if state.last.is_none() {
        m.log("doors: empty-world door policy active")
    }
    if let Some(trial) = state.open_trial.as_mut()
        && !trial.reported
        && trial.started.elapsed() >= Duration::from_millis(700)
    {
        trial.reported = true;
        for door in &trial.doors {
            let closed = object::is_door_closed(m, door.id);
            m.log(&format!(
                "dooropen: {} after movement request closed={closed:?}",
                format_args!("{:016X}", door.id)
            ));
        }
    }
    if state
        .open_trial
        .as_ref()
        .is_some_and(|trial| trial.started.elapsed() >= DOOR_OPEN_TEST_DURATION)
        && let Some(trial) = state.open_trial.take()
    {
        release_open_trial(m, &trial);
    }

    state.last = Some(Instant::now());
    let error = scan(m, &mut state).err();
    if error != state.error {
        if let Some(e) = &error {
            m.log(&format!("doors: {e}"))
        }
        state.error = error;
    }
}

#[test]
fn door_policy_transitions() {
    use Action::*;
    assert_eq!(plan(None, None, false, true, Some(false)), Set(false));
    assert_eq!(plan(None, None, false, false, Some(false)), Forget);
    assert_eq!(
        plan(Some(false), Some(false), false, false, Some(true)),
        Set(true)
    );
    assert_eq!(
        plan(Some(true), Some(true), false, true, Some(false)),
        Set(false)
    );
    assert_eq!(
        plan(Some(false), Some(false), false, false, Some(false)),
        Keep
    );
    assert_eq!(plan(None, Some(true), false, true, Some(false)), Forget);
    assert_eq!(
        plan(Some(false), Some(false), true, true, Some(false)),
        Release
    );
    assert_eq!(plan(Some(false), None, false, true, Some(false)), Set(false));
    // Releasing the last rule when `unlock_doors = false` restores the game's lock state.
    assert_eq!(plan(Some(false), Some(false), false, false, None), Release);
    assert_eq!(plan(Some(true), Some(true), false, true, None), Release);
    assert_eq!(plan(Some(false), None, false, true, None), Forget);
    assert_eq!(plan(None, Some(false), false, false, None), Forget);
}

#[test]
fn desired_lock_releases_unmanaged_doors_when_unlock_doors_is_off() {
    assert_eq!(desired_lock(false, None, None), None);
    assert_eq!(desired_lock(false, None, Some(0.0)), Some(false));
    assert_eq!(desired_lock(false, Some(true), Some(1.0)), Some(true));
    assert_eq!(desired_lock(false, Some(false), None), Some(false));
    assert_eq!(desired_lock(true, None, None), Some(false));
    assert_eq!(desired_lock(true, Some(true), None), Some(true));
}

#[test]
fn door_snapshot_requires_exact_ids_and_booleans() {
    use serde_json::json;
    assert_eq!(
        decode(&[json!({"ffffffffffffffff":true})]).unwrap()[&u64::MAX],
        true
    );
    assert!(decode(&[json!({"6812ab5a722ab8ad":1})]).is_none());
    assert!(decode(&[json!({"invalid":true})]).is_none());
    assert!(decode(&[json!({})]).unwrap().is_empty());
}

#[test]
fn door_open_snapshot_requires_exact_ids_and_bounded_ratios() {
    use serde_json::json;
    let parsed = decode_open(&[json!({
        "ffffffffffffffff": 1,
        "6812ab5a722ab8ad": -0.5,
        "0000000000000001": -0.0,
    })])
    .unwrap();
    assert_eq!(parsed[&u64::MAX], 1.0);
    assert_eq!(parsed[&0x6812ab5a722ab8ad], -0.5);
    assert_eq!(parsed[&1], 0.0);
    assert!(!parsed[&1].is_sign_negative());
    assert!(decode_open(&[json!({})]).unwrap().is_empty());

    assert!(decode_open(&[json!({"6812ab5a722ab8ad": true})]).is_none());
    assert!(decode_open(&[json!({"6812ab5a722ab8ad": "1"})]).is_none());
    assert!(decode_open(&[json!({"6812ab5a722ab8ad": 1.5})]).is_none());
    assert!(decode_open(&[json!({"6812ab5a722ab8ad": -1.01})]).is_none());
    assert!(decode_open(&[json!({"0000000000000000": 1.0})]).is_none());
    assert!(decode_open(&[json!({"invalid": 1.0})]).is_none());
    assert!(decode_open(&[json!(1.0)]).is_none());

    let mut too_many = serde_json::Map::new();
    for i in 1..=257_u64 {
        too_many.insert(format!("{i:016x}"), json!(1.0));
    }
    assert!(decode_open(&[serde_json::Value::Object(too_many)]).is_none());
}

#[test]
fn door_open_plan_respects_lock_dedupes_and_reapplies_on_new_handle() {
    use OpenAction::*;
    // Explicit lock always takes precedence over an open ratio.
    assert_eq!(open_ratio_plan(Some(true), Some(1.0), None, 7, 0), Forget);
    // Cleared open rule forgets applied state.
    assert_eq!(
        open_ratio_plan(Some(false), None, Some((7, 1.0)), 7, 0),
        Forget
    );
    // Still locked or movement-blocked: wait/forget until clear.
    assert_eq!(
        open_ratio_plan(None, Some(1.0), Some((7, 1.0)), 7, 0x01000001),
        Forget
    );
    assert_eq!(
        open_ratio_plan(None, Some(1.0), None, 7, OPEN_BLOCK),
        Forget
    );
    assert_eq!(
        open_ratio_plan(None, Some(1.0), None, 7, 0x00100000),
        Forget
    );
    assert_eq!(
        open_ratio_plan(None, Some(1.0), None, 7, 0x00080000),
        Forget
    );
    // Unlocked and unblocked: applies once, then keeps for same handle + ratio.
    assert_eq!(open_ratio_plan(None, Some(1.0), None, 7, 0), Apply(1.0));
    assert_eq!(
        open_ratio_plan(None, Some(1.0), Some((7, 1.0)), 7, 0),
        Keep
    );
    // Ratio change re-applies.
    assert_eq!(
        open_ratio_plan(None, Some(0.0), Some((7, 1.0)), 7, 0),
        Apply(0.0)
    );
    // New physics handle (re-streamed door) re-applies the same ratio.
    assert_eq!(
        open_ratio_plan(None, Some(1.0), Some((7, 1.0)), 8, 0),
        Apply(1.0)
    );
}
