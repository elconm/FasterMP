// Portions ported from GotTwoApples (https://github.com/TideOPL/GotTwoApples), crates/gottwoapples-game/src/ped/loco.rs and mp/src/sync/players/track.rs, by TideOPL, GPL-3.0-or-later.

//! On-foot movement smoothing: cubic Hermite interpolation with a chord-velocity
//! guard, analog gait (`CTravelSpeed::SpeedToMBR`), EMA heading smoothing,
//! far-horizon waypoints, bounded sprint move-rate catch-up, animating-only
//! soft position convergence, 3-step idle turns, and isolated per-frame
//! player/traffic order pools. Teleporting remains exclusively on sixm's
//! guarded snap path in `puppets.rs`.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use larp_mod_api::{Args, Guid, Mod, Vector3, natives as n};
use larp_net::PlayerState;

use crate::world;

/// Maximum segment gap (s) for cubic Hermite curving; wider gaps use linear interpolation.
pub const CURVE_MAX_GAP_S: f32 = 1.0;

/// Standing arrival tolerance (m, flat).
pub const ARRIVE_M: f32 = 0.45;
/// Hysteresis speeds (m/s) for moving vs standing transitions.
pub const MOVING_ON_MPS: f32 = 0.35;
pub const MOVING_OFF_MPS: f32 = 0.25;
/// Verified minimum MoveBlendRatio for walking gait.
pub const WALK_MIN_MBR: f32 = 0.101;
/// Standing distance above which copy runs back to stand spot.
pub const RUN_TO_STAND_M: f32 = 3.0;
/// Verified "no final heading" sentinel for `TASK_GO_STRAIGHT_TO_COORD`.
pub const GO_STRAIGHT_NO_HEADING: f32 = 40000.0;
/// Verified `GET_SCRIPT_TASK_STATUS` command ID for `TASK_GO_STRAIGHT_TO_COORD`.
pub const CMD_ID_GO_STRAIGHT: u32 = 0x4E;
/// Exponential smoothing factor for moving travel direction.
pub const DIR_EMA_ALPHA: f32 = 0.4;
/// Soft convergence bounds (m) and grounded vertical-speed ceiling (m/s).
pub const CONVERGE_MIN_M: f32 = 0.05;
/// The most the trim may carry a copy (m/s). The game's own run is often
/// slower than its owner's for a second or two (seen 2026-12-15: a copy asked
/// to sprint jogs at 4.4 m/s while it turns or right after a new go-to), so
/// the trim has to be able to make up a whole gait's difference.
pub const CONVERGE_MAX_MPS: f32 = 12.0;
/// The most the trim carries a copy whose owner stands still (m/s).
pub const STAND_TRIM_MPS: f32 = 3.0;
pub const CONVERGE_Z_DEADBAND_M: f32 = 0.25;
/// Maximum vertical gap (m) soft convergence may trim; matches sixm's 0.75 m
/// stacked-surface / ledge guard so convergence never lifts or drops across floors.
pub const CONVERGE_Z_MAX_M: f32 = 0.75;
/// Vertical speed ceiling (m/s) for soft convergence; matches `player_airborne`.
pub const CONVERGE_MAX_VZ_MPS: f32 = 0.8;
pub const CONVERGE_MIN_ORDER_AGE_FRAMES: u64 = 2;
pub const CONVERGE_MIN_ACTUAL_SPEED_MPS: f32 = 0.25;
pub const CONVERGE_MIN_MBR: f32 = 0.25;
/// Consecutive frames of `GET_SCRIPT_TASK_STATUS >= 3` confirming interruption.
pub const TASK_ENDED_CONFIRM_FRAMES: u8 = 2;
/// Re-issues allowed for one stationary target after its go-to ended short of
/// [`ARRIVE_M`] or stopped making progress; past this the copy stays where it is
/// until the target moves or the copy is handed back.
pub const STAND_RETRY_MAX: u8 = 3;
/// Wait before the first re-issue (frames); doubles with each further retry.
pub const STAND_RETRY_BACKOFF_FRAMES: u64 = 15;
/// Frames without [`STAND_PROGRESS_M`] of progress that count a live go-to as stalled.
pub const STAND_STALL_FRAMES: u64 = 45;
/// Flat progress (m) toward a stationary target that counts as movement.
pub const STAND_PROGRESS_M: f32 = 0.05;
/// Lag along track (m) above which sprint move-rate boost ramps in.
pub const SPRINT_RATE_ALONG_M: f32 = 0.8;
/// Verified engine ceiling for `PED::SET_PED_MOVE_RATE_OVERRIDE`.
pub const SPRINT_RATE_ENGINE_MAX: f32 = 1.15;
/// Upper ceiling for target catch-up speed (m/s).
pub const MAX_TARGET_SPEED_MPS: f32 = 9.5;
/// Standing 3-step heading escalation parameters.
pub const TURN_TIMEOUT_MS: i32 = 1000;
pub const TURN_AFTER_GO_FRAMES: u64 = 15;
pub const TURN_STEP1_FRAMES: u64 = 10;
pub const TURN_STEP1_DEG: f32 = 15.0;
pub const TURN_STEP2_FRAMES: u64 = 25;
pub const TURN_RETRY_FRAMES: u64 = 30;
pub const TURN_SLEW_RAD_PER_S: f32 = 4.0;
/// A running copy is turned to its owner's facing by us, this fast at most
/// (deg/s). Left to the game it turns toward its go-to at the game's pace and
/// drops out of its sprint to do it: a copy of a player sprinting in a zigzag
/// faced 23 degrees off (76 at worst) and ran at half its owner's speed.
pub const FACE_DEG_PER_S: f32 = 720.0;
pub const FACE_MIN_DEG: f32 = 2.0;
/// An owner facing further than this from where they travel is strafing or
/// backing up; the game's own facing is left alone then.
pub const FACE_OFF_COURSE_DEG: f32 = 60.0;
/// A copy's gait is the one its go-to was given with: asking for another each
/// frame is read back but not run (seen 2026-12-15, a copy given a walk kept
/// walking for 1.7 s while asked to sprint). So a change of gait is a new
/// go-to. Going down a gait needs the speed this far under the way up.
pub const GAIT_DOWN: f32 = 0.85;
/// Go-straight's slide float at `+0x1C`.
pub const SLIDE_M: f32 = 0.25;
/// Default frame delta time (60 Hz).
pub const DEFAULT_DT_S: f32 = 1.0 / 60.0;

/// Default per-frame task order cap reserved exclusively for remote friends.
pub const DEFAULT_FRIEND_ORDERS_PER_FRAME: u32 = 16;
/// Default per-frame task order cap reserved exclusively for traffic peds.
pub const DEFAULT_TRAFFIC_ORDERS_PER_FRAME: u32 = 6;

/// Verified build RVAs and offsets (guarded by `crate::pool::title()`).
/// Each function is called only while its first 16 bytes match this build
/// (`crate::pool::matches_code`), as for every other raw title call.
const RVA_PED_SPEED_TO_MBR_INNER: usize = 0x051F_7CD0;
const SPEED_TO_MBR_BYTES: [u8; 16] =
    [0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xEC, 0x68];
const RVA_GET_PED_CURRENT_MBR: usize = 0x04BE_9FE0;
const GET_CURRENT_MBR_BYTES: [u8; 16] =
    [0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x30, 0x48, 0x85, 0xC9, 0x74, 0x72];
const OFF_PED_ENTITY_ID: usize = 0x9C;
const VTABLE_SET_POSITION: usize = 0x178;
/// This build's `SetPosition` overrides: what slot 0x178 holds in every entity
/// vtable whose slot 0xA8 is the skeleton accessor `pool.rs` verifies. A ped's
/// slot must name one of them, with these entry bytes, or the trim is skipped.
const SET_POSITION_TARGETS: [(usize, [u8; 16]); 3] = [
    (0x01A5_7430, [0x56, 0x57, 0x53, 0x48, 0x81, 0xEC, 0x90, 0x00, 0x00, 0x00, 0x8A, 0x9C, 0x24, 0xD0, 0x00, 0x00]),
    (0x052A_E150, [0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x58]),
    (0x052A_E040, [0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x40, 0x66, 0x83, 0xB9, 0xC0, 0x00, 0x00, 0x00, 0x0A, 0x48]),
];

/// `fn_addr` is one of this build's `SetPosition` overrides, with its code intact.
fn is_set_position(base: usize, fn_addr: usize) -> bool {
    let Some(rva) = fn_addr.checked_sub(base) else { return false };
    SET_POSITION_TARGETS
        .iter()
        .any(|(at, bytes)| *at == rva && crate::pool::matches_code(*at, bytes))
}

#[repr(C, align(16))]
struct Vec4A([f32; 4]);

/// Tuning parameters for on-foot copy locomotion.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LocoSettings {
    pub lead_ms: u32,
    pub lead_speed_ms: u32,
    pub horizon_s: f32,
    pub horizon_min_m: f32,
    pub renew_m: f32,
    pub renew_deg: f32,
    pub min_frames: u32,
    pub turn_deg: f32,
    pub walk_mps: f32,
    pub run_mps: f32,
    pub sprint_mps: f32,
    pub catchup: f32,
    pub converge_gain: f32,
    /// The most the trim carries a copy (m/s).
    pub converge_mps: f32,
    pub sprint_rate_max: f32,
    pub game_blend: bool,
}

impl LocoSettings {
    pub const DEFAULT: Self = Self {
        lead_ms: 120,
        lead_speed_ms: 25,
        horizon_s: 6.0,
        horizon_min_m: 40.0,
        renew_m: 1.5,
        renew_deg: 10.0,
        min_frames: 8,
        turn_deg: 12.0,
        walk_mps: 1.5,
        run_mps: 4.0,
        sprint_mps: 7.0,
        catchup: 0.6,
        converge_gain: 0.14,
        converge_mps: 8.0,
        sprint_rate_max: SPRINT_RATE_ENGINE_MAX,
        game_blend: true,
    };

    /// Clamps every parameter to a safe range with `walk_mps < run_mps < sprint_mps`.
    pub fn clamped(self) -> Self {
        let d = Self::DEFAULT;
        let f = |v: f32, lo: f32, hi: f32, def: f32| {
            if v.is_finite() { v.clamp(lo, hi) } else { def }
        };
        let walk_mps = f(self.walk_mps, 0.5, 3.0, d.walk_mps);
        let run_mps = f(self.run_mps, 2.0, 8.0, d.run_mps).max(walk_mps + 0.5);
        let sprint_mps = f(self.sprint_mps, 4.0, 12.0, d.sprint_mps).max(run_mps + 0.5);
        Self {
            lead_ms: self.lead_ms.min(1000),
            lead_speed_ms: self.lead_speed_ms.min(500),
            horizon_s: f(self.horizon_s, 0.8, 10.0, d.horizon_s),
            horizon_min_m: f(self.horizon_min_m, 3.0, 60.0, d.horizon_min_m),
            renew_m: f(self.renew_m, 0.25, 10.0, d.renew_m),
            renew_deg: f(self.renew_deg, 2.0, 90.0, d.renew_deg),
            min_frames: self.min_frames.clamp(1, 60),
            turn_deg: f(self.turn_deg, 5.0, 45.0, d.turn_deg),
            walk_mps,
            run_mps,
            sprint_mps,
            catchup: f(self.catchup, 0.0, 1.5, d.catchup),
            converge_gain: f(self.converge_gain, 0.0, 0.3, d.converge_gain),
            converge_mps: f(self.converge_mps, 0.0, CONVERGE_MAX_MPS, d.converge_mps),
            sprint_rate_max: f(
                self.sprint_rate_max,
                1.0,
                SPRINT_RATE_ENGINE_MAX,
                d.sprint_rate_max,
            ),
            game_blend: self.game_blend,
        }
    }
}

impl Default for LocoSettings {
    fn default() -> Self {
        Self::DEFAULT
    }
}

// ---------------------------------------------------------------------------
// Separate per-frame order pools: players and ambient traffic cannot starve each other
// ---------------------------------------------------------------------------

/// Pool class of a ped copy requesting a movement task order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PedOrderTier {
    /// Remote player copies — dedicated per-frame order pool.
    Friend = 0,
    /// Shared ambient traffic ped copies — independent pool that cannot consume player slots.
    Traffic = 1,
}

/// Per-frame movement task order budget with two independent pools for
/// remote player copies (`friend_cap`) and ambient traffic peds (`traffic_cap`).
/// Remote players are ticked in `puppets::tick` before ambient NPCs in
/// `puppets::tick_npcs`; this budget keeps their per-frame caps separate so
/// traffic bursts cannot starve remote players.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PedOrderBudget {
    frame: u64,
    friend_cap: u32,
    traffic_cap: u32,
    friend_used: u32,
    traffic_used: u32,
    friend_deferred: u32,
    traffic_deferred: u32,
}

impl Default for PedOrderBudget {
    fn default() -> Self {
        Self::new(
            DEFAULT_FRIEND_ORDERS_PER_FRAME,
            DEFAULT_TRAFFIC_ORDERS_PER_FRAME,
        )
    }
}

impl PedOrderBudget {
    /// Creates a budget with independent per-frame friend and traffic order caps.
    pub const fn new(friend_cap: u32, traffic_cap: u32) -> Self {
        Self {
            frame: 0,
            friend_cap: if friend_cap == 0 { 1 } else { friend_cap },
            traffic_cap: if traffic_cap == 0 { 1 } else { traffic_cap },
            friend_used: 0,
            traffic_used: 0,
            friend_deferred: 0,
            traffic_deferred: 0,
        }
    }

    /// Resets per-frame counters if `frame` advanced.
    #[inline]
    pub fn begin_frame(&mut self, frame: u64) {
        if frame != self.frame {
            self.frame = frame;
            self.friend_used = 0;
            self.traffic_used = 0;
            self.friend_deferred = 0;
            self.traffic_deferred = 0;
        }
    }

    /// Requests one task order slot for `tier` on `frame`.
    pub fn take(&mut self, frame: u64, tier: PedOrderTier) -> bool {
        self.begin_frame(frame);
        match tier {
            PedOrderTier::Friend => {
                if self.friend_used < self.friend_cap {
                    self.friend_used += 1;
                    true
                } else {
                    self.friend_deferred += 1;
                    false
                }
            }
            PedOrderTier::Traffic => {
                if self.traffic_used < self.traffic_cap {
                    self.traffic_used += 1;
                    true
                } else {
                    self.traffic_deferred += 1;
                    false
                }
            }
        }
    }

    #[inline]
    pub fn take_friend(&mut self, frame: u64) -> bool {
        self.take(frame, PedOrderTier::Friend)
    }

    #[inline]
    pub fn take_traffic(&mut self, frame: u64) -> bool {
        self.take(frame, PedOrderTier::Traffic)
    }

    #[inline]
    pub const fn friend_remaining(&self) -> u32 {
        self.friend_cap.saturating_sub(self.friend_used)
    }

    #[inline]
    pub const fn traffic_remaining(&self) -> u32 {
        self.traffic_cap.saturating_sub(self.traffic_used)
    }

    #[inline]
    pub const fn friend_used(&self) -> u32 {
        self.friend_used
    }

    #[inline]
    pub const fn traffic_used(&self) -> u32 {
        self.traffic_used
    }

    #[inline]
    pub const fn friend_deferred(&self) -> u32 {
        self.friend_deferred
    }

    #[inline]
    pub const fn traffic_deferred(&self) -> u32 {
        self.traffic_deferred
    }
}

// ---------------------------------------------------------------------------
// Math & cubic Hermite interpolation
// ---------------------------------------------------------------------------

#[inline]
fn vec3_len(v: [f32; 3]) -> f32 {
    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
}

/// Flat horizontal speed in m/s.
#[inline]
pub fn speed_xy(v: [f32; 3]) -> f32 {
    v[0].hypot(v[1])
}

/// 3D Euclidean distance in metres.
#[inline]
pub fn dist_3d(a: [f32; 3], b: [f32; 3]) -> f32 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    let dz = a[2] - b[2];
    (dx * dx + dy * dy + dz * dz).sqrt()
}

/// Flat 2D distance in metres.
#[inline]
pub fn dist_xy(a: [f32; 3], b: [f32; 3]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// RAGE heading in degrees for a flat direction (`h` faces `(-sin h, cos h)`).
#[inline]
pub fn heading_of(dir: [f32; 2]) -> f32 {
    (-dir[0]).atan2(dir[1]).to_degrees()
}

/// Smallest signed angle `to - from` in degrees (`-180..=180`).
#[inline]
pub fn heading_delta_deg(from: f32, to: f32) -> f32 {
    (to - from + 540.0).rem_euclid(360.0) - 180.0
}

#[inline]
pub fn sanitize_dt(dt_s: f32) -> f32 {
    if dt_s.is_finite() && dt_s > 0.0 {
        dt_s.clamp(1.0 / 240.0, 0.1)
    } else {
        DEFAULT_DT_S
    }
}

/// Cubic Hermite interpolation of `(pos, vel)` at fraction `t` along a segment
/// of duration `dt_s` seconds.
pub fn hermite(
    p0: [f32; 3],
    v0: [f32; 3],
    p1: [f32; 3],
    v1: [f32; 3],
    dt_s: f32,
    t: f32,
) -> ([f32; 3], [f32; 3]) {
    let dt = dt_s.max(1e-4);
    let t2 = t * t;
    let t3 = t2 * t;
    let (h00, h10, h01, h11) = (
        2.0 * t3 - 3.0 * t2 + 1.0,
        t3 - 2.0 * t2 + t,
        -2.0 * t3 + 3.0 * t2,
        t3 - t2,
    );
    let (d00, d10, d01, d11) = (
        6.0 * t2 - 6.0 * t,
        3.0 * t2 - 4.0 * t + 1.0,
        -6.0 * t2 + 6.0 * t,
        3.0 * t2 - 2.0 * t,
    );
    let pos =
        core::array::from_fn(|i| h00 * p0[i] + h10 * dt * v0[i] + h01 * p1[i] + h11 * dt * v1[i]);
    let vel = core::array::from_fn(|i| {
        (d00 * p0[i] + d10 * dt * v0[i] + d01 * p1[i] + d11 * dt * v1[i]) / dt
    });
    (pos, vel)
}

/// Interpolates on-foot `(pos, vel)` between two samples spaced by `dt_s` seconds
/// at fraction `t`. Uses cubic Hermite with a chord-velocity guard inside `[0, 1]`
/// for gaps up to [`CURVE_MAX_GAP_S`], and linear fallback otherwise (including
/// bounded extrapolation when `t > 1`).
pub fn interpolate_on_foot(
    a_pos: [f32; 3],
    a_vel: [f32; 3],
    b_pos: [f32; 3],
    b_vel: [f32; 3],
    dt_s: f32,
    t: f32,
) -> ([f32; 3], [f32; 3]) {
    if (0.0..=1.0).contains(&t)
        && dt_s.is_finite()
        && dt_s >= 1e-3
        && dt_s <= CURVE_MAX_GAP_S
        && a_pos.iter().all(|v| v.is_finite())
        && b_pos.iter().all(|v| v.is_finite())
    {
        // Guard against noisy velocity tangents that disagree with chord motion.
        let chord = core::array::from_fn(|k| (b_pos[k] - a_pos[k]) / dt_s);
        let chord_len = vec3_len(chord);
        let tol = 2.0 + 0.5 * chord_len;
        let tangent = |v: [f32; 3]| {
            if v.iter().all(|x| x.is_finite()) && dist_3d(v, chord) <= tol {
                v
            } else {
                chord
            }
        };
        return hermite(a_pos, tangent(a_vel), b_pos, tangent(b_vel), dt_s, t);
    }

    let pos = core::array::from_fn(|k| a_pos[k] + (b_pos[k] - a_pos[k]) * t);
    let vel = if t > 1.0 {
        b_vel
    } else if dt_s.is_finite() && dt_s >= 1e-3 {
        core::array::from_fn(|k| (b_pos[k] - a_pos[k]) / dt_s)
    } else {
        let tc = t.clamp(0.0, 1.0);
        core::array::from_fn(|k| a_vel[k] + (b_vel[k] - a_vel[k]) * tc)
    };
    (pos, vel)
}

/// Lead time in seconds ahead of target at `speed` m/s.
#[inline]
pub fn lead_time_s(s: &LocoSettings, speed: f32) -> f32 {
    (s.lead_ms as f32 + s.lead_speed_ms as f32 * speed.max(0.0)) / 1000.0
}

/// Predicted lead position along flat velocity.
#[inline]
pub fn lead_point(s: &LocoSettings, pos: [f32; 3], vel: [f32; 3]) -> [f32; 3] {
    let t = lead_time_s(s, speed_xy(vel));
    [pos[0] + vel[0] * t, pos[1] + vel[1] * t, pos[2]]
}

/// Moving waypoint horizon distance ahead of predicted lead point.
#[inline]
pub fn horizon_m(s: &LocoSettings, speed: f32) -> f32 {
    let v = if speed.is_finite() {
        speed.max(0.0)
    } else {
        0.0
    };
    (s.horizon_s * v).max(s.horizon_min_m)
}

/// Target catch-up speed in m/s along track.
pub fn target_speed_mps(s: &LocoSettings, speed: f32, along: f32) -> f32 {
    let v = if speed.is_finite() {
        speed.max(0.0)
    } else {
        0.0
    };
    if v <= 0.0 {
        return 0.0;
    }
    let along = if along.is_finite() { along } else { 0.0 };
    let lo = 0.5 * v;
    let hi = (1.4 * v + 1.0).min(MAX_TARGET_SPEED_MPS).max(lo);
    (v + s.catchup * along).clamp(lo, hi)
}

/// Bounded sprint locomotion move-rate override (`1.0..=1.15`) when lagging at run/sprint speed.
pub fn sprint_move_rate(s: &LocoSettings, target_speed: f32, along: f32) -> Option<f32> {
    if s.sprint_rate_max <= 1.0
        || !along.is_finite()
        || !target_speed.is_finite()
        || along <= SPRINT_RATE_ALONG_M
        || target_speed < s.sprint_mps * 0.80
    {
        return None;
    }
    let t = ((along - SPRINT_RATE_ALONG_M) / 1.5).clamp(0.0, 1.0);
    let max_rate = s.sprint_rate_max.min(SPRINT_RATE_ENGINE_MAX);
    Some(1.0 + (max_rate - 1.0) * t)
}

/// True when live telemetry confirms the copy is actually moving/animating.
#[inline]
pub fn is_copy_animating(actual_speed_mps: Option<f32>, actual_mbr: Option<f32>) -> bool {
    actual_mbr.is_some_and(|m| m.is_finite() && m >= CONVERGE_MIN_MBR)
        || actual_speed_mps.is_some_and(|v| v.is_finite() && v >= CONVERGE_MIN_ACTUAL_SPEED_MPS)
}

/// Bounded soft position convergence step (applied via light `CEntity::SetPosition(..., bWarp=0)`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ConvergeStep {
    pub pos: [f32; 3],
    pub step_m: f32,
}

/// Computes a bounded per-frame soft position trim: a share of the error each
/// frame, never faster than `converge_mps`.
pub fn soft_converge(
    s: &LocoSettings,
    here: [f32; 3],
    pos: [f32; 3],
    dt_s: f32,
) -> Option<ConvergeStep> {
    if s.converge_gain <= 0.0 || s.converge_mps <= 0.0 {
        return None;
    }
    let err = [pos[0] - here[0], pos[1] - here[1], pos[2] - here[2]];
    if !err.iter().all(|v| v.is_finite()) {
        return None;
    }
    let dz = if err[2].abs() >= CONVERGE_Z_DEADBAND_M && err[2].abs() <= CONVERGE_Z_MAX_M {
        err[2]
    } else {
        0.0
    };
    let eff_err = (err[0] * err[0] + err[1] * err[1] + dz * dz).sqrt();
    if eff_err <= CONVERGE_MIN_M {
        return None;
    }
    let dt = sanitize_dt(dt_s);
    let dt_scale = (dt * 60.0).clamp(0.25, 2.0);
    let max_step = s.converge_mps.min(CONVERGE_MAX_MPS) * dt;
    let step = (eff_err * s.converge_gain * dt_scale)
        .min(max_step)
        .min(eff_err * 0.5);
    if step <= 1e-4 {
        return None;
    }
    let frac = step / eff_err;
    Some(ConvergeStep {
        pos: [
            here[0] + err[0] * frac,
            here[1] + err[1] * frac,
            here[2] + dz * frac,
        ],
        step_m: step,
    })
}

/// The heading to give a running copy this frame: a step from where it faces
/// toward where its owner faces. None when it is there, or its owner faces
/// away from where they travel.
pub fn face_step(here_deg: f32, owner_deg: f32, course_deg: f32, dt_s: f32) -> Option<f32> {
    if !(here_deg.is_finite() && owner_deg.is_finite() && course_deg.is_finite()) {
        return None;
    }
    if heading_delta_deg(course_deg, owner_deg).abs() > FACE_OFF_COURSE_DEG {
        return None;
    }
    let off = heading_delta_deg(here_deg, owner_deg);
    if off.abs() <= FACE_MIN_DEG {
        return None;
    }
    let most = FACE_DEG_PER_S * sanitize_dt(dt_s);
    Some((here_deg + off.clamp(-most, most)).rem_euclid(360.0))
}

/// The gait a go-to is given: 1 walk, 2 run, 3 sprint. The owner's own word
/// (`remote_mbr`) when there is one, else by speed; `was` is the gait of the
/// go-to in force, kept until the speed is clearly in another.
pub fn gait_for(s: &LocoSettings, speed: f32, remote_mbr: Option<f32>, was: Option<u8>) -> u8 {
    if let Some(m) = remote_mbr.filter(|m| m.is_finite() && *m >= 0.5) {
        return if m >= 2.5 { 3 } else if m >= 1.5 { 2 } else { 1 };
    }
    let at = |k: f32| {
        if speed >= s.sprint_mps * 0.8 * k {
            3
        } else if speed >= s.run_mps * 0.7 * k {
            2
        } else {
            1
        }
    };
    let (up, down) = (at(1.0), at(GAIT_DOWN));
    match was {
        Some(was) if up > was => up,
        Some(was) if down < was => down,
        Some(was) => was,
        None => up,
    }
}

/// Piecewise linear MoveBlendRatio (`0..=3`) for a given speed in m/s.
pub fn blend_for_speed(s: &LocoSettings, v: f32) -> f32 {
    if !v.is_finite() || v <= 0.0 {
        0.0
    } else if v < s.walk_mps {
        v / s.walk_mps
    } else if v < s.run_mps {
        1.0 + (v - s.walk_mps) / (s.run_mps - s.walk_mps)
    } else if v < s.sprint_mps {
        2.0 + (v - s.run_mps) / (s.sprint_mps - s.run_mps)
    } else {
        3.0
    }
}

/// Chooses the best MoveBlendRatio (`0..=3`) given target speed, optional engine
/// `SpeedToMBR` result, and optional sender-reported remote MBR.
pub fn pick_blend(
    s: &LocoSettings,
    speed: f32,
    game: Option<f32>,
    remote_mbr: Option<f32>,
) -> (f32, bool) {
    if !speed.is_finite() || speed <= 0.0 {
        return match game {
            Some(g) if g.is_finite() && (0.0..=0.05).contains(&g) => (0.0, true),
            _ => (0.0, false),
        };
    }
    let base_from_engine = {
        let slow_walk = speed <= s.walk_mps * 0.8;
        match game {
            Some(g)
                if g.is_finite()
                    && (0.0..=3.05).contains(&g)
                    && (slow_walk || g >= 0.5)
                    && (!slow_walk || g <= 1.8)
                    && !((g - 2.001).abs() < 5e-3 && speed < s.run_mps * 0.85) =>
            {
                (g.min(3.0), true)
            }
            _ => (blend_for_speed(s, speed), false),
        }
    };
    if let Some(rm) = remote_mbr
        && rm.is_finite()
        && (0.05..=3.0).contains(&rm)
    {
        return (
            rm.max(base_from_engine.0).clamp(0.0, 3.0),
            base_from_engine.1,
        );
    }
    base_from_engine
}

// ---------------------------------------------------------------------------
// Walker state machine
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LocoInput {
    pub frame: u64,
    pub dt_s: f32,
    pub pos: [f32; 3],
    pub vel: [f32; 3],
    pub heading_deg: f32,
    pub remote_mbr: Option<f32>,
    pub here: [f32; 3],
    pub here_heading_deg: f32,
    pub task_ended: bool,
    pub actual_speed_mps: Option<f32>,
    pub actual_mbr: Option<f32>,
    /// The game has this copy in a fight of its own (it was hit, and its AI
    /// answers): it is kept to its owner's place and facing at once, whatever
    /// the game's fight would have it do.
    pub hold: bool,
}

impl Default for LocoInput {
    fn default() -> Self {
        Self {
            frame: 0,
            dt_s: DEFAULT_DT_S,
            pos: [0.0; 3],
            vel: [0.0; 3],
            heading_deg: 0.0,
            remote_mbr: None,
            here: [0.0; 3],
            here_heading_deg: 0.0,
            task_ended: false,
            actual_speed_mps: None,
            actual_mbr: None,
            hold: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GoOrder {
    pub target: [f32; 3],
    pub heading_deg: Option<f32>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TurnOrder {
    Desired(f32),
    Achieve(f32),
    Slew(f32),
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LocoPlan {
    pub go: Option<GoOrder>,
    pub turn: Option<TurnOrder>,
    pub speed: Option<f32>,
    pub remote_mbr: Option<f32>,
    pub converge: Option<ConvergeStep>,
    pub move_rate: Option<f32>,
    pub deferred: bool,
    pub err_m: f32,
    pub task_restarted: bool,
    /// The heading to set on the copy this frame (degrees), while it runs.
    pub face: Option<f32>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct ActiveOrder {
    frame: u64,
    origin: [f32; 3],
    target: [f32; 3],
    dir: [f32; 2],
    dir_deg: f32,
    moving: bool,
    /// The gait it was given with: 1 walk, 2 run, 3 sprint.
    gait: u8,
}

/// Per-copy on-foot movement planner.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Walker {
    moving: bool,
    order: Option<ActiveOrder>,
    dir_ema: Option<[f32; 2]>,
    last_task: Option<u64>,
    turn_since: Option<(u64, f32)>,
    turn_achieve: Option<(u64, f32)>,
    task_ended_streak: u8,
    /// Re-issues spent on the current stationary target.
    stand_retries: u8,
    /// First frame the next re-issue may go out.
    retry_after: u64,
    /// Frame of the last progress toward a stationary target, and the best flat distance.
    stand_best: Option<(u64, f32)>,
}

impl Walker {
    /// Drops the current order (keeps `last_task` to avoid per-frame spam).
    pub fn forget(&mut self) {
        self.order = None;
        self.dir_ema = None;
        self.turn_since = None;
        self.turn_achieve = None;
        self.task_ended_streak = 0;
        self.clear_stand_retry();
    }

    fn clear_stand_retry(&mut self) {
        self.stand_retries = 0;
        self.retry_after = 0;
        self.stand_best = None;
    }

    /// Books one re-issue for the current stationary target, with a doubling
    /// backoff. False once [`STAND_RETRY_MAX`] are spent.
    fn schedule_stand_retry(&mut self, frame: u64) -> bool {
        if self.stand_retries >= STAND_RETRY_MAX {
            return false;
        }
        self.stand_retries += 1;
        self.retry_after =
            frame.saturating_add(STAND_RETRY_BACKOFF_FRAMES << (self.stand_retries - 1));
        self.stand_best = None;
        true
    }

    /// A live standing go-to that has not closed [`STAND_PROGRESS_M`] on its
    /// target for [`STAND_STALL_FRAMES`].
    fn stand_stalled(&mut self, frame: u64, off_xy: f32) -> bool {
        match self.stand_best {
            Some((_, best)) if off_xy < best - STAND_PROGRESS_M => {
                self.stand_best = Some((frame, off_xy));
                false
            }
            Some((since, _)) => frame.saturating_sub(since) >= STAND_STALL_FRAMES,
            None => {
                self.stand_best = Some((frame, off_xy));
                false
            }
        }
    }

    /// True while the current standing order is for this stationary target and
    /// every re-issue for it is spent.
    fn stand_retries_spent(&self) -> bool {
        self.stand_retries >= STAND_RETRY_MAX && self.order.is_some_and(|o| !o.moving)
    }

    /// Full reset when handing control back from ragdoll / vehicle / air / guarded snap.
    pub fn reset_handback(&mut self) {
        self.forget();
        self.last_task = None;
    }

    #[inline]
    pub fn is_moving_order(&self) -> bool {
        self.order.is_some_and(|o| o.moving)
    }

    /// Whether the current go-to's status is worth reading: a walking order, or a
    /// standing one short of the same [`ARRIVE_M`] the planner still steers for,
    /// while it has re-issues left.
    #[inline]
    pub fn needs_liveness_check(&self, frame: u64, off_xy: f32) -> bool {
        !self.stand_retries_spent()
            && self.order.is_some_and(|o| {
                frame.saturating_sub(o.frame) >= 2 && (o.moving || off_xy > ARRIVE_M)
            })
    }

    fn update_dir_ema(&mut self, raw_dir: [f32; 2]) -> [f32; 2] {
        let dir = match self.dir_ema {
            Some(prev) => {
                if prev[0] * raw_dir[0] + prev[1] * raw_dir[1] < 0.0 {
                    raw_dir
                } else {
                    let bx = prev[0] + (raw_dir[0] - prev[0]) * DIR_EMA_ALPHA;
                    let by = prev[1] + (raw_dir[1] - prev[1]) * DIR_EMA_ALPHA;
                    let len = bx.hypot(by);
                    if len > 1e-3 {
                        [bx / len, by / len]
                    } else {
                        raw_dir
                    }
                }
            }
            None => raw_dir,
        };
        self.dir_ema = Some(dir);
        dir
    }

    /// Computes this frame's movement plan using isolated [`PedOrderBudget`] pools.
    /// Never teleports on its own: hard position snaps stay on sixm's single guarded
    /// `SNAP_ON_FOOT + speed` path in `puppets.rs`.
    pub fn plan(
        &mut self,
        s: &LocoSettings,
        i: &LocoInput,
        budget: &mut PedOrderBudget,
        tier: PedOrderTier,
    ) -> LocoPlan {
        let err = [
            i.pos[0] - i.here[0],
            i.pos[1] - i.here[1],
            i.pos[2] - i.here[2],
        ];
        let err_m = (err[0] * err[0] + err[1] * err[1] + err[2] * err[2]).sqrt();
        let off_xy = err[0].hypot(err[1]);
        let v = speed_xy(i.vel);
        if !err_m.is_finite() || !v.is_finite() {
            self.forget();
            return LocoPlan::default();
        }
        let dt_s = sanitize_dt(i.dt_s);

        let mbr_moving = i
            .remote_mbr
            .is_some_and(|m| m.is_finite() && m >= WALK_MIN_MBR);
        self.moving = if self.moving {
            v >= MOVING_OFF_MPS || (v >= 0.15 && mbr_moving)
        } else {
            v >= MOVING_ON_MPS
        };

        let mut plan = LocoPlan {
            err_m,
            remote_mbr: i.remote_mbr,
            ..LocoPlan::default()
        };

        if i.task_ended && self.order.is_some() && (self.moving || off_xy > ARRIVE_M) {
            self.task_ended_streak = self.task_ended_streak.saturating_add(1);
            if self.task_ended_streak >= TASK_ENDED_CONFIRM_FRAMES {
                self.task_ended_streak = 0;
                // A standing go-to that ended short of a target that has not moved:
                // re-issue it, a bounded number of times with backoff.
                let same_target = !self.moving
                    && self
                        .order
                        .is_some_and(|o| !o.moving && dist_xy(i.pos, o.origin) <= ARRIVE_M);
                if !same_target {
                    self.clear_stand_retry();
                }
                if !same_target || self.schedule_stand_retry(i.frame) {
                    self.order = None;
                    plan.task_restarted = true;
                }
            }
        } else {
            self.task_ended_streak = 0;
        }

        let free = self
            .last_task
            .is_none_or(|f| i.frame.saturating_sub(f) >= u64::from(s.min_frames));
        let copy_animating = i.hold || is_copy_animating(i.actual_speed_mps, i.actual_mbr);
        let grounded_vz = i.vel[2].is_finite() && i.vel[2].abs() <= CONVERGE_MAX_VZ_MPS;

        if self.moving && v > 1e-3 {
            self.turn_since = None;
            self.turn_achieve = None;
            self.clear_stand_retry();
            let raw_dir = [i.vel[0] / v, i.vel[1] / v];
            let dir_xy = self.update_dir_ema(raw_dir);
            let dir_deg = heading_of(dir_xy);
            let along = err[0] * raw_dir[0] + err[1] * raw_dir[1];
            let spd = target_speed_mps(s, v, along);
            plan.speed = Some(spd);

            let trailing_slower = along > SPRINT_RATE_ALONG_M
                && v >= s.run_mps
                && i.actual_speed_mps
                    .is_some_and(|actual| actual.is_finite() && actual < v * 0.92);
            let rate_speed = if trailing_slower {
                spd.max(s.sprint_mps)
            } else {
                spd
            };
            plan.move_rate = sprint_move_rate(s, rate_speed, along);

            let gait = gait_for(
                s,
                v,
                i.remote_mbr,
                self.order.filter(|o| o.moving).map(|o| o.gait),
            );
            let lead = lead_point(s, i.pos, i.vel);
            let horiz = horizon_m(s, v);
            let renew = match self.order {
                None => true,
                Some(o) if !o.moving => true,
                Some(o) if o.gait != gait => true,
                Some(o) => {
                    let turned = heading_delta_deg(o.dir_deg, dir_deg).abs() > s.renew_deg;
                    let remaining_proj =
                        (o.target[0] - i.here[0]) * o.dir[0] + (o.target[1] - i.here[1]) * o.dir[1];
                    let half_horizon = remaining_proj < 0.5 * horiz;
                    let dx = lead[0] - o.origin[0];
                    let dy = lead[1] - o.origin[1];
                    let lateral_err = (dx * (-o.dir[1]) + dy * o.dir[0]).abs();
                    turned || half_horizon || lateral_err > s.renew_m
                }
            };
            if renew && free {
                if budget.take(i.frame, tier) {
                    let ahead =
                        (lead[0] - i.here[0]) * dir_xy[0] + (lead[1] - i.here[1]) * dir_xy[1];
                    let dist_from_lead = horiz + (-ahead).max(0.0);
                    let target = [
                        lead[0] + dir_xy[0] * dist_from_lead,
                        lead[1] + dir_xy[1] * dist_from_lead,
                        lead[2],
                    ];
                    self.order = Some(ActiveOrder {
                        frame: i.frame,
                        origin: lead,
                        target,
                        dir: dir_xy,
                        dir_deg,
                        moving: true,
                        gait,
                    });
                    self.last_task = Some(i.frame);
                    self.task_ended_streak = 0;
                    plan.go = Some(GoOrder {
                        target,
                        heading_deg: None,
                    });
                } else {
                    plan.deferred = true;
                }
            }
            if self.is_moving_order() {
                plan.face = face_step(i.here_heading_deg, i.heading_deg, heading_of(raw_dir), dt_s);
            }
            let settled_order = self
                .order
                .is_some_and(|o| i.frame.saturating_sub(o.frame) >= CONVERGE_MIN_ORDER_AGE_FRAMES);
            if copy_animating
                && grounded_vz
                && settled_order
                && plan.go.is_none()
                && !plan.task_restarted
                && !i.task_ended
            {
                plan.converge = soft_converge(s, i.here, i.pos, dt_s);
            }
            return plan;
        }

        // Standing path.
        self.dir_ema = None;
        let walking_order = self.order.is_some_and(|o| o.moving);

        if off_xy <= ARRIVE_M {
            self.clear_stand_retry();
            if walking_order {
                self.order = None;
                self.task_ended_streak = 0;
                self.turn_since = None;
                self.turn_achieve = None;
                plan.speed = Some(0.0);
            } else if i.hold && grounded_vz {
                plan.converge = soft_converge(s, i.here, i.pos, dt_s);
            }
        } else {
            let stop_speed = if off_xy > RUN_TO_STAND_M {
                s.run_mps
            } else {
                s.walk_mps
            };
            plan.speed = Some(stop_speed);
            let renew = match self.order {
                // No order: the first one, or a re-issue once its backoff is over.
                None => i.frame >= self.retry_after,
                Some(o) if o.moving => {
                    self.clear_stand_retry();
                    true
                }
                Some(o) if dist_xy(i.pos, o.origin) > ARRIVE_M => {
                    self.clear_stand_retry();
                    true
                }
                Some(_) => {
                    // A live go-to that stopped closing on a stationary target it
                    // still steers for: drop it and re-issue after the backoff.
                    if !self.stand_retries_spent()
                        && self.stand_stalled(i.frame, off_xy)
                        && self.schedule_stand_retry(i.frame)
                    {
                        self.order = None;
                        plan.task_restarted = true;
                    }
                    false
                }
            };
            if renew {
                if !free && !walking_order {
                    return plan;
                }
                if budget.take(i.frame, tier) {
                    let rad = i.heading_deg.to_radians();
                    let dir = [-rad.sin(), rad.cos()];
                    self.order = Some(ActiveOrder {
                        frame: i.frame,
                        origin: i.pos,
                        target: i.pos,
                        dir,
                        dir_deg: i.heading_deg,
                        moving: false,
                        gait: 0,
                    });
                    self.last_task = Some(i.frame);
                    self.task_ended_streak = 0;
                    self.stand_best = None;
                    self.turn_since = None;
                    self.turn_achieve = None;
                    plan.go = Some(GoOrder {
                        target: i.pos,
                        heading_deg: Some(i.heading_deg),
                    });
                } else {
                    plan.deferred = true;
                }
                return plan;
            }
            let settled_order = self
                .order
                .is_some_and(|o| i.frame.saturating_sub(o.frame) >= CONVERGE_MIN_ORDER_AGE_FRAMES);
            if copy_animating
                && grounded_vz
                && settled_order
                && !plan.task_restarted
                && !i.task_ended
            {
                // Its owner stands: a copy a step or two off (a blow moved it,
                // or it stopped late) is walked there, not whisked.
                let slow = LocoSettings {
                    converge_mps: s.converge_mps.min(STAND_TRIM_MPS),
                    ..*s
                };
                plan.converge = soft_converge(&slow, i.here, i.pos, dt_s);
            }
        }

        if i.hold {
            // The game's fight turns the copy to whoever hit it: its owner's
            // facing is put back each frame, with no turn of the game's own.
            self.turn_since = None;
            self.turn_achieve = None;
            let off = heading_delta_deg(i.here_heading_deg, i.heading_deg);
            if off.abs() > FACE_MIN_DEG {
                let most = FACE_DEG_PER_S * dt_s;
                plan.turn = Some(TurnOrder::Slew(
                    (i.here_heading_deg + off.clamp(-most, most)).rem_euclid(360.0),
                ));
            }
            return plan;
        }
        // Standing 3-step heading escalation.
        if off_xy <= ARRIVE_M + 0.4 {
            let delta_deg = heading_delta_deg(i.here_heading_deg, i.heading_deg);
            let off_deg = delta_deg.abs();
            let since_go = self
                .order
                .map_or(u64::MAX, |o| i.frame.saturating_sub(o.frame));
            if off_deg <= s.turn_deg {
                self.turn_since = None;
                self.turn_achieve = None;
                return plan;
            }
            if since_go < TURN_AFTER_GO_FRAMES {
                self.turn_since = None;
                return plan;
            }
            let started = match self.turn_since {
                Some((f, target_h))
                    if heading_delta_deg(target_h, i.heading_deg).abs() <= s.turn_deg =>
                {
                    f
                }
                _ => {
                    self.turn_since = Some((i.frame, i.heading_deg));
                    self.turn_achieve = None;
                    i.frame
                }
            };
            let elapsed = i.frame.saturating_sub(started);
            if elapsed >= TURN_STEP2_FRAMES {
                let max_step_deg = (TURN_SLEW_RAD_PER_S * dt_s).to_degrees();
                let step_deg = delta_deg.clamp(-max_step_deg, max_step_deg);
                let next_deg = (i.here_heading_deg + step_deg).rem_euclid(360.0);
                plan.turn = Some(TurnOrder::Slew(next_deg));
            } else if elapsed >= TURN_STEP1_FRAMES && off_deg > TURN_STEP1_DEG.max(s.turn_deg) {
                let again = self.turn_achieve.is_none_or(|(f, h)| {
                    i.frame.saturating_sub(f) >= TURN_RETRY_FRAMES
                        || heading_delta_deg(h, i.heading_deg).abs() > s.turn_deg
                });
                if again && free {
                    if budget.take(i.frame, tier) {
                        self.turn_achieve = Some((i.frame, i.heading_deg));
                        self.last_task = Some(i.frame);
                        plan.turn = Some(TurnOrder::Achieve(i.heading_deg));
                    } else {
                        plan.deferred = true;
                    }
                }
            } else {
                plan.turn = Some(TurnOrder::Desired(i.heading_deg));
            }
        }
        plan
    }
}

// ---------------------------------------------------------------------------
// Per-puppet state and game-thread execution helpers
// ---------------------------------------------------------------------------

/// Shared per-frame order pools (players in `puppets::tick`, ambient NPCs in `tick_npcs`).
static ORDER_BUDGET: Mutex<PedOrderBudget> = Mutex::new(PedOrderBudget::new(
    DEFAULT_FRIEND_ORDERS_PER_FRAME,
    DEFAULT_TRAFFIC_ORDERS_PER_FRAME,
));

/// One-shot probe flags so each raw engine helper logs its first live result once per run.
static SPEED_TO_MBR_LOGGED: AtomicBool = AtomicBool::new(false);
static CURRENT_MBR_FAIL_LOGGED: AtomicBool = AtomicBool::new(false);
static CURRENT_MBR_OK_LOGGED: AtomicBool = AtomicBool::new(false);
static CURRENT_MBR_LIVE_LOGGED: AtomicBool = AtomicBool::new(false);
static SET_POS_LIGHT_LOGGED: AtomicBool = AtomicBool::new(false);

fn log_probe_once(
    m: &Mod,
    seen: &AtomicBool,
    event: impl FnOnce() -> String,
    line: impl FnOnce() -> String,
) {
    if !seen.swap(true, Ordering::Relaxed) {
        crate::stats::event(event());
        m.log(&line());
    }
}

/// Per-puppet on-foot walker state stored on `Puppet`.
#[derive(Debug, Default)]
pub(crate) struct WalkState {
    walker: Walker,
    loco_boosted: bool,
    last_tick: Option<Instant>,
    last_ped: Option<Guid>,
    /// What the last steering tick decided and read, for the fight log.
    trace: WalkTrace,
}

/// One steering tick, as the fight log tells it.
#[derive(Clone, Copy, Debug, Default)]
struct WalkTrace {
    frame: u64,
    /// Go-to orders given since the copy was made.
    orders: u32,
    speed: Option<f32>,
    mbr: Option<f32>,
    game_mbr: bool,
    actual_mbr: Option<f32>,
    actual_speed: Option<f32>,
    task_ended: bool,
    restarted: bool,
    converge: f32,
    rate: Option<f32>,
    deferred: bool,
}

impl WalkState {
    pub(crate) fn forget(&mut self) {
        self.walker.forget();
    }

    /// The last steering tick for the fight log: how many frames ago, the
    /// go-to orders so far, the speed and gait asked for, the gait and speed
    /// the game reads, and what else the tick did.
    pub(crate) fn trace_text(&self, frame: u64) -> String {
        let t = &self.trace;
        let f = |v: Option<f32>| v.map_or("-".to_owned(), |v| format!("{v:.2}"));
        format!(
            "wf={} go={} ws={} mbr={}{} ambr={} av={} te={} rs={} cv={:.3} rate={} df={}",
            frame.saturating_sub(t.frame).min(999),
            t.orders,
            f(t.speed),
            f(t.mbr),
            if t.game_mbr { "g" } else { "" },
            f(t.actual_mbr),
            f(t.actual_speed),
            u8::from(t.task_ended),
            u8::from(t.restarted),
            t.converge,
            f(t.rate),
            u8::from(t.deferred),
        )
    }

    /// The place trim alone, for a copy another task moves (walking while it
    /// aims): the same pull toward its owner's place the walker gives.
    pub(crate) fn trim(&mut self, m: &Mod, ped: Guid, at: Vector3, s: &PlayerState) {
        let now = Instant::now();
        let dt_s = self.last_tick.replace(now).map_or(DEFAULT_DT_S, |prev| {
            sanitize_dt(now.saturating_duration_since(prev).as_secs_f32())
        });
        let moving = world::velocity_read(m, ped).map(|v| v.x.hypot(v.y));
        let grounded = s.velocity[2].is_finite() && s.velocity[2].abs() <= CONVERGE_MAX_VZ_MPS;
        self.trace.frame = m.tick_count();
        self.trace.converge = 0.0;
        if !grounded || !is_copy_animating(moving, read_current_mbr(ped)) {
            return;
        }
        if let Some(conv) = soft_converge(&LocoSettings::DEFAULT, [at.x, at.y, at.z], s.pos, dt_s)
            && set_position_light(ped, conv.pos)
        {
            self.trace.converge = conv.step_m;
        }
    }

    pub(crate) fn clear_boost(&mut self, m: &Mod, ped: Guid) {
        if self.loco_boosted {
            let _ = set_move_rate_override(m, ped, 1.0);
            self.loco_boosted = false;
        }
    }

    pub(crate) fn reset(&mut self, m: &Mod, ped: Option<Guid>) {
        if let Some(ped) = ped {
            self.clear_boost(m, ped);
        } else {
            self.loco_boosted = false;
        }
        self.walker.reset_handback();
        self.last_tick = None;
    }
}

/// Runs one on-foot steering tick through [`Walker`] and executes the resulting plan.
/// FasterMP's floor guards, guarded `SNAP_ON_FOOT + speed` snap, jump hold, knockdown
/// recovery and aiming paths run before this; this function never snaps on its own
/// except when `TASK_GO_STRAIGHT_TO_COORD` itself is refused for the run.
pub(crate) fn steer(
    m: &Mod,
    state: &mut WalkState,
    ped: Guid,
    at: Vector3,
    s: &PlayerState,
    player_replica: bool,
    allow_placement: bool,
    hold: bool,
) -> &'static str {
    if state.last_ped != Some(ped) {
        state.walker.reset_handback();
        state.loco_boosted = false;
        state.last_tick = None;
        state.last_ped = Some(ped);
    }

    let now = Instant::now();
    let dt_s = state.last_tick.replace(now).map_or(DEFAULT_DT_S, |prev| {
        sanitize_dt(now.saturating_duration_since(prev).as_secs_f32())
    });
    let frame = m.tick_count();
    let here = [at.x, at.y, at.z];
    let here_heading_deg = world::heading(m, ped).unwrap_or(s.heading);
    let off_xy = dist_xy(s.pos, here);
    let task_ended = state.walker.needs_liveness_check(frame, off_xy)
        && script_task_status(m, ped, CMD_ID_GO_STRAIGHT).is_some_and(|st| st >= 3);
    let actual_speed_mps = world::velocity_read(m, ped).map(|v| v.x.hypot(v.y));
    let actual_mbr = read_current_mbr(ped);
    match actual_mbr {
        Some(v) => {
            log_probe_once(
                m,
                &CURRENT_MBR_OK_LOGGED,
                || format!("ev=walk_probe fn=GetPedCurrentMbr ok=1 val={v:.3}"),
                || format!("walk: GetPedCurrentMbr -> Some({v:.3})"),
            );
            if v > 0.05 {
                log_probe_once(
                    m,
                    &CURRENT_MBR_LIVE_LOGGED,
                    || format!("ev=walk_probe fn=GetPedCurrentMbr phase=moving ok=1 val={v:.3}"),
                    || format!("walk: GetPedCurrentMbr (moving) -> Some({v:.3})"),
                );
            }
        }
        None => {
            log_probe_once(
                m,
                &CURRENT_MBR_FAIL_LOGGED,
                || "ev=walk_probe fn=GetPedCurrentMbr ok=0".to_owned(),
                || "walk: GetPedCurrentMbr -> None".to_owned(),
            );
        }
    }

    let input = LocoInput {
        frame,
        dt_s,
        pos: s.pos,
        vel: s.velocity,
        heading_deg: s.heading,
        remote_mbr: said_gait(s.flags),
        here,
        here_heading_deg,
        task_ended,
        actual_speed_mps,
        actual_mbr,
        hold,
    };

    let settings = LocoSettings::DEFAULT;
    let tier = if player_replica {
        PedOrderTier::Friend
    } else {
        PedOrderTier::Traffic
    };
    let plan = {
        let mut budget = ORDER_BUDGET.lock().unwrap_or_else(|e| e.into_inner());
        state.walker.plan(&settings, &input, &mut budget, tier)
    };

    state.trace = WalkTrace {
        frame,
        orders: state.trace.orders + u32::from(plan.go.is_some()),
        speed: plan.speed,
        mbr: None,
        game_mbr: false,
        actual_mbr,
        actual_speed: actual_speed_mps,
        task_ended,
        restarted: plan.task_restarted,
        converge: plan.converge.map_or(0.0, |c| c.step_m),
        rate: plan.move_rate,
        deferred: plan.deferred,
    };

    // 1. Go-straight order.
    if let Some(go) = plan.go {
        let initial_mbr = plan
            .speed
            .map_or(1.0, |v| {
                resolve_mbr(m, ped, &settings, v, plan.remote_mbr).0
            })
            .clamp(1.0, 3.0);
        if !go_straight(m, ped, go.target, go.heading_deg, initial_mbr) {
            // Task native refused for this run: fall back to direct placement.
            state.walker.forget();
            state.clear_boost(m, ped);
            if !allow_placement || world::set_coords(m, ped, Vector3::new(s.pos[0], s.pos[1], s.pos[2])).is_none() {
                return "waiting for placement";
            }
            world::set_heading(m, ped, s.heading);
            return "placed (no go-to native)";
        }
    }

    // 2. Clean stop halt without a new go-straight order.
    if plan.go.is_none() && plan.speed == Some(0.0) {
        world::end_tasks(m, ped);
    }

    // 3. Standing 3-step heading escalation.
    if let Some(turn) = plan.turn {
        match turn {
            TurnOrder::Desired(deg) => {
                let _ = set_desired_heading(m, ped, deg);
            }
            TurnOrder::Achieve(deg) => {
                if !achieve_heading(m, ped, deg) {
                    state.walker.forget();
                }
            }
            TurnOrder::Slew(deg) => {
                world::set_heading(m, ped, deg);
            }
        }
    }

    // 3b. A running copy faces as its owner does.
    if let Some(deg) = plan.face {
        world::set_heading(m, ped, deg);
    }

    // 4. Per-frame analog pace update via `SET_PED_DESIRED_MOVE_BLEND_RATIO`.
    if let Some(v) = plan.speed {
        let (mbr, from_game) = resolve_mbr(m, ped, &settings, v, plan.remote_mbr);
        state.trace.mbr = Some(mbr);
        state.trace.game_mbr = from_game;
        let _ = set_desired_mbr(m, ped, mbr.clamp(0.0, 3.0));
    }

    // 5. Bounded sprint catch-up move-rate override (`1.0..=1.15`).
    if let Some(r) = plan.move_rate.filter(|r| r.is_finite() && *r > 1.0) {
        let clamped = r.clamp(1.0, SPRINT_RATE_ENGINE_MAX);
        if set_move_rate_override(m, ped, clamped) {
            state.loco_boosted = true;
        }
    } else if state.loco_boosted {
        let _ = set_move_rate_override(m, ped, 1.0);
        state.loco_boosted = false;
    }

    // 6. Animating-only soft position convergence via light `CEntity::SetPosition(..., bWarp=0)`.
    if let Some(conv) = plan.converge {
        let ok = set_position_light(ped, conv.pos);
        log_probe_once(
            m,
            &SET_POS_LIGHT_LOGGED,
            || {
                format!(
                    "ev=walk_probe fn=SetPositionLight ok={} step={:.4}",
                    u8::from(ok),
                    conv.step_m
                )
            },
            || {
                format!(
                    "walk: SetPositionLight(bWarp=0) ok={ok} step={:.4}m",
                    conv.step_m
                )
            },
        );
    }

    if state.walker.is_moving_order() || speed_xy(s.velocity) >= MOVING_ON_MPS {
        let spd = plan.speed.unwrap_or_else(|| speed_xy(s.velocity));
        if spd >= settings.sprint_mps * 0.8 {
            "sprinting"
        } else if spd >= settings.run_mps * 0.7 {
            "running"
        } else {
            "walking"
        }
    } else if off_xy > ARRIVE_M {
        "closing in"
    } else {
        "standing"
    }
}

/// The gait the owner's game said it is in, as a blend ratio; None standing or
/// in no gait it names.
fn said_gait(flags: u16) -> Option<f32> {
    use larp_net::flags as f;
    if flags & f::SPRINTING != 0 {
        Some(3.0)
    } else if flags & f::RUNNING != 0 {
        Some(2.0)
    } else if flags & f::WALKING != 0 {
        Some(1.0)
    } else {
        None
    }
}

fn go_straight(m: &Mod, ped: Guid, target: [f32; 3], heading_deg: Option<f32>, mbr: f32) -> bool {
    if !target.iter().all(|v| v.is_finite()) {
        return false;
    }
    let to = Vector3::new(target[0], target[1], target[2]);
    let speed = mbr.clamp(1.0, 3.0);
    if let Some(deg) = heading_deg.filter(|h| h.is_finite()) {
        return world::go_to_facing(m, ped, to, speed, deg).is_some();
    }
    let mut s = world::Packed::new(10);
    s.vector(0, to)
        .f32(0x10, speed)
        .i32(0x14, -1)
        .f32(0x1C, SLIDE_M)
        .f32(0x20, GO_STRAIGHT_NO_HEADING);
    m.call(n::TASK_GO_STRAIGHT_TO_COORD, &s.onto(Args::new().guid(ped)))
        .is_some()
}

fn set_desired_mbr(m: &Mod, ped: Guid, mbr: f32) -> bool {
    if !mbr.is_finite() {
        return false;
    }
    m.call(
        n::SET_PED_DESIRED_MOVE_BLEND_RATIO,
        &Args::new().guid(ped).float(mbr.clamp(0.0, 3.0)),
    )
    .is_some()
}

fn set_move_rate_override(m: &Mod, ped: Guid, rate: f32) -> bool {
    if !rate.is_finite() {
        return false;
    }
    m.call(
        n::SET_PED_MOVE_RATE_OVERRIDE,
        &Args::new()
            .guid(ped)
            .float(rate.clamp(1.0, SPRINT_RATE_ENGINE_MAX)),
    )
    .is_some()
}

fn set_desired_heading(m: &Mod, ped: Guid, deg: f32) -> bool {
    if !deg.is_finite() {
        return false;
    }
    m.call(
        n::SET_PED_DESIRED_HEADING,
        &Args::new().guid(ped).float(deg.to_radians()),
    )
    .is_some()
}

fn achieve_heading(m: &Mod, ped: Guid, deg: f32) -> bool {
    if !deg.is_finite() {
        return false;
    }
    m.call(
        n::TASK_ACHIEVE_HEADING,
        &Args::new()
            .guid(ped)
            .float(deg.to_radians())
            .int(TURN_TIMEOUT_MS),
    )
    .is_some()
}

pub(crate) fn script_task_status(m: &Mod, ped: Guid, cmd_id: u32) -> Option<i32> {
    m.call(
        n::GET_SCRIPT_TASK_STATUS,
        &Args::new().guid(ped).int(cmd_id as i32).u64(0),
    )
    .map(|r| r.int())
}

fn resolve_mbr(
    m: &Mod,
    ped: Guid,
    settings: &LocoSettings,
    speed_mps: f32,
    remote_mbr: Option<f32>,
) -> (f32, bool) {
    let engine_mbr = if settings.game_blend {
        speed_to_mbr(ped, speed_mps)
    } else {
        None
    };
    let (mbr, from_game) = pick_blend(settings, speed_mps, engine_mbr, remote_mbr);
    if settings.game_blend && speed_mps.is_finite() && speed_mps > 0.1 {
        log_probe_once(
            m,
            &SPEED_TO_MBR_LOGGED,
            || {
                format!(
                    "ev=walk_probe fn=SpeedToMBR speed={speed_mps:.3} raw={engine_mbr:?} mbr={mbr:.3} used_engine={}",
                    u8::from(from_game)
                )
            },
            || {
                format!(
                    "walk: SpeedToMBR(speed={speed_mps:.3}) -> {engine_mbr:?} (using mbr={mbr:.3}, engine={from_game})"
                )
            },
        );
    }
    (mbr, from_game)
}

/// Calls `CTravelSpeed::SpeedToMBR(ent_id, speed_mps, null) -> f32` on the verified build.
fn speed_to_mbr(ped: Guid, speed_mps: f32) -> Option<f32> {
    if !speed_mps.is_finite() {
        return None;
    }
    let base = crate::pool::title()?;
    let fn_addr = base.checked_add(RVA_PED_SPEED_TO_MBR_INNER)?;
    if !crate::pool::matches_code(RVA_PED_SPEED_TO_MBR_INNER, &SPEED_TO_MBR_BYTES) {
        return None;
    }
    crate::pool::with_item(ped, |item| {
        let id_addr = item.checked_add(OFF_PED_ENTITY_ID)?;
        if !crate::pool::readable(id_addr, size_of::<u32>()) {
            return None;
        }
        // SAFETY: `pool::matches_code` verified the function's entry bytes in the build-checked
        // title, `pool::with_item` holds the native lock while `item` is a live ped pool slot, and
        // `id_addr` is readable.
        let ent_id = unsafe { *(id_addr as *const u32) };
        if ent_id == 0 {
            return None;
        }
        let f: extern "system" fn(u32, f32, *const core::ffi::c_void) -> f32 =
            unsafe { core::mem::transmute(fn_addr) };
        Some(f(ent_id, speed_mps.max(0.0), core::ptr::null()))
    })
    .flatten()
}

/// Reads the copy's live MoveBlendRatio magnitude via `PED::GET_PED_CURRENT_MOVE_BLEND_RATIO`.
fn read_current_mbr(ped: Guid) -> Option<f32> {
    let base = crate::pool::title()?;
    let fn_addr = base.checked_add(RVA_GET_PED_CURRENT_MBR)?;
    if !crate::pool::matches_code(RVA_GET_PED_CURRENT_MBR, &GET_CURRENT_MBR_BYTES) {
        return None;
    }
    crate::pool::with_item(ped, |item| {
        let mut mx = 0.0f32;
        let mut my = 0.0f32;
        // SAFETY: `pool::matches_code` verified the function's entry bytes in the build-checked
        // title, and `item` is a live `CPed*` under the native lock.
        let f: extern "system" fn(usize, *mut f32, *mut f32) -> u8 =
            unsafe { core::mem::transmute(fn_addr) };
        if f(item, &mut mx, &mut my) != 0 && mx.is_finite() && my.is_finite() {
            Some(mx.hypot(my))
        } else {
            None
        }
    })
    .flatten()
}

/// Light non-warping position trim via virtual `CEntity::SetPosition(ent, &pos, 1, 1, bWarp=0)`.
fn set_position_light(ped: Guid, pos: [f32; 3]) -> bool {
    if !pos.iter().all(|v| v.is_finite() && v.abs() < 100_000.0) {
        return false;
    }
    let Some(base) = crate::pool::title() else {
        return false;
    };
    crate::pool::with_item(ped, |item| {
        if !crate::pool::readable(item, size_of::<usize>()) {
            return false;
        }
        // SAFETY: `pool::with_item` holds the native lock on a live `CPed*` of the verified build;
        // every pointer dereference is checked with `pool::readable`, and the slot's target is
        // called only if it is one of this build's `SetPosition` overrides with intact code.
        let vtable = unsafe { *(item as *const usize) };
        let Some(slot_addr) = vtable.checked_add(VTABLE_SET_POSITION) else {
            return false;
        };
        if !crate::pool::readable(slot_addr, size_of::<usize>()) {
            return false;
        }
        let fn_addr = unsafe { *(slot_addr as *const usize) };
        if !is_set_position(base, fn_addr) {
            return false;
        }
        let world_pos = Vec4A([pos[0], pos[1], pos[2], 0.0]);
        let f: extern "system" fn(usize, *const Vec4A, u8, u8, u8) =
            unsafe { core::mem::transmute(fn_addr) };
        f(item, &world_pos, 1, 1, 0);
        true
    })
    .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hermite_hits_endpoints_and_recovers_constant_acceleration() {
        let dt = 0.5;
        let a = 2.0;
        let p0 = [1.0, -2.0, 3.0];
        let v0 = [1.5, 0.0, 0.0];
        let p1 = [p0[0] + v0[0] * dt + 0.5 * a * dt * dt, p0[1], p0[2]];
        let v1 = [v0[0] + a * dt, 0.0, 0.0];

        let (start_p, start_v) = hermite(p0, v0, p1, v1, dt, 0.0);
        let (end_p, end_v) = hermite(p0, v0, p1, v1, dt, 1.0);
        assert!(dist_3d(start_p, p0) < 1e-5);
        assert!(dist_3d(start_v, v0) < 1e-5);
        assert!(dist_3d(end_p, p1) < 1e-5);
        assert!(dist_3d(end_v, v1) < 1e-5);

        let (mid_p, mid_v) = hermite(p0, v0, p1, v1, dt, 0.5);
        let t_mid = 0.5 * dt;
        let want_x = p0[0] + v0[0] * t_mid + 0.5 * a * t_mid * t_mid;
        let want_vx = v0[0] + a * t_mid;
        assert!((mid_p[0] - want_x).abs() < 1e-4);
        assert!((mid_v[0] - want_vx).abs() < 1e-4);
    }

    #[test]
    fn hermite_curves_on_foot_arc_better_than_linear() {
        // Quarter-turn sprint along a 5 m circle over 0.2 s.
        let r = 5.0f32;
        let omega = 1.4f32; // ~7 m/s tangent speed
        let dt = 0.2f32;
        let pos = |t: f32| [r * (omega * t).cos(), r * (omega * t).sin(), 10.0];
        let vel = |t: f32| {
            [
                -r * omega * (omega * t).sin(),
                r * omega * (omega * t).cos(),
                0.0,
            ]
        };

        let (p0, v0) = (pos(0.0), vel(0.0));
        let (p1, v1) = (pos(dt), vel(dt));
        let truth = pos(dt * 0.5);

        let (hp, _) = interpolate_on_foot(p0, v0, p1, v1, dt, 0.5);
        let lp = [
            0.5 * (p0[0] + p1[0]),
            0.5 * (p0[1] + p1[1]),
            0.5 * (p0[2] + p1[2]),
        ];
        let h_err = dist_3d(hp, truth);
        let l_err = dist_3d(lp, truth);
        assert!(
            h_err < l_err * 0.1,
            "hermite err {h_err} should beat linear err {l_err}"
        );
    }

    #[test]
    fn chord_velocity_guard_rejects_noisy_or_non_finite_tangents() {
        let p0 = [0.0, 0.0, 0.0];
        let p1 = [1.0, 0.0, 0.0];
        let dt = 0.2; // chord = [5, 0, 0], tol = 2.0 + 2.5 = 4.5
        // Wild bogus velocity disagrees with chord by > 4.5 m/s -> falls back to chord (straight midpoint).
        let (p_bad, v_bad) =
            interpolate_on_foot(p0, [0.0, 50.0, 0.0], p1, [0.0, -50.0, 0.0], dt, 0.5);
        assert!(dist_3d(p_bad, [0.5, 0.0, 0.0]) < 1e-4);
        assert!(dist_3d(v_bad, [5.0, 0.0, 0.0]) < 1e-4);

        // Non-finite velocity is also guarded.
        let (p_nan, v_nan) =
            interpolate_on_foot(p0, [f32::NAN, 0.0, 0.0], p1, [5.0, 0.0, 0.0], dt, 0.5);
        assert!(p_nan.iter().all(|v| v.is_finite()) && v_nan.iter().all(|v| v.is_finite()));
        assert!(dist_3d(p_nan, [0.5, 0.0, 0.0]) < 1e-4);

        // Wide gaps (> 1 s) and extrapolation (t > 1) stay linear and bounded.
        let (p_wide, _) = interpolate_on_foot(p0, [0.0, 2.0, 0.0], p1, [0.0, 2.0, 0.0], 1.5, 0.5);
        assert!(dist_3d(p_wide, [0.5, 0.0, 0.0]) < 1e-5);
        let (p_ext, v_ext) = interpolate_on_foot(p0, [4.0, 0.0, 0.0], p1, [5.0, 0.0, 0.0], dt, 1.5);
        assert!(dist_3d(p_ext, [1.5, 0.0, 0.0]) < 1e-5);
        assert_eq!(v_ext, [5.0, 0.0, 0.0]);
    }

    #[test]
    fn pick_blend_uses_engine_mbr_and_rejects_null_loco_fallback() {
        let s = LocoSettings::DEFAULT;
        assert_eq!(pick_blend(&s, 2.5, Some(1.42), None), (1.42, true));
        // Known 2.001 null-loco fallback at slow speed is rejected in favour of piecewise map.
        let (mbr, from_game) = pick_blend(&s, 1.0, Some(2.001), None);
        assert!(!from_game);
        assert!((mbr - blend_for_speed(&s, 1.0)).abs() < 1e-5);
        // Slow walk rejects runaway engine values > 1.8.
        assert!(!pick_blend(&s, 0.8, Some(2.5), None).1);
        // Zero speed cleanly returns 0.
        assert_eq!(pick_blend(&s, 0.0, Some(0.0), None), (0.0, true));
        // Remote MBR acts as analog gait floor while letting catch-up reach sprint.
        assert_eq!(pick_blend(&s, 1.5, Some(1.0), Some(1.6)).0, 1.6);
    }

    #[test]
    fn walker_uses_far_horizon_ema_heading_and_avoids_straight_churn() {
        let s = LocoSettings::DEFAULT;
        let mut w = Walker::default();
        let mut budget = PedOrderBudget::default();

        let p0 = w.plan(
            &s,
            &LocoInput {
                frame: 1,
                pos: [0.0, 1.0, 0.0],
                vel: [0.0, 6.0, 0.0],
                here: [0.0, 0.0, 0.0],
                actual_speed_mps: Some(5.5),
                ..Default::default()
            },
            &mut budget,
            PedOrderTier::Friend,
        );
        let go = p0.go.expect("initial moving order");
        assert_eq!(
            go.heading_deg, None,
            "moving orders must not pass final_heading"
        );
        // The go-to is given far ahead (40 m at least), so a straight run is one order.
        assert!(
            go.target[1] - 1.0 >= 12.0,
            "target {:?} must be far horizon",
            go.target
        );

        // Straight motion along the same ray does not re-issue a task after min_frames.
        let p1 = w.plan(
            &s,
            &LocoInput {
                frame: 20,
                pos: [0.0, 3.0, 0.0],
                vel: [0.0, 6.0, 0.0],
                here: [0.0, 2.5, 0.0],
                actual_speed_mps: Some(6.0),
                ..Default::default()
            },
            &mut budget,
            PedOrderTier::Friend,
        );
        assert!(p1.go.is_none());

        // Gradual turn is smoothed by EMA before snapping on reversal.
        let p_turn = w.plan(
            &s,
            &LocoInput {
                frame: 40,
                pos: [1.0, 4.0, 0.0],
                vel: [6.0, 0.0, 0.0], // 90 deg right
                here: [0.0, 3.5, 0.0],
                actual_speed_mps: Some(6.0),
                ..Default::default()
            },
            &mut budget,
            PedOrderTier::Friend,
        );
        let go_turn = p_turn.go.expect("sharp turn renews order");
        // EMA blends [0, 1] toward [1, 0] with alpha 0.4 -> positive both X and Y.
        assert!(go_turn.target[0] > 2.0 && go_turn.target[1] > 5.0);
    }

    #[test]
    fn walker_sprint_catchup_and_animating_only_soft_convergence() {
        let s = LocoSettings::DEFAULT;
        let mut w = Walker::default();
        let mut budget = PedOrderBudget::default();

        // Issue initial sprint order.
        let _ = w.plan(
            &s,
            &LocoInput {
                frame: 1,
                pos: [0.0, 2.0, 0.0],
                vel: [0.0, 7.0, 0.0],
                here: [0.0, 0.0, 0.0],
                actual_speed_mps: Some(6.5),
                ..Default::default()
            },
            &mut budget,
            PedOrderTier::Friend,
        );

        // Not animating -> never soft-converge (no sliding statue).
        let idle_plan = w.plan(
            &s,
            &LocoInput {
                frame: 5,
                pos: [0.0, 2.5, 0.0],
                vel: [0.0, 7.0, 0.0],
                here: [0.0, 0.5, 0.0],
                actual_speed_mps: Some(0.0),
                actual_mbr: Some(0.0),
                ..Default::default()
            },
            &mut budget,
            PedOrderTier::Friend,
        );
        assert!(idle_plan.converge.is_none());

        // Animating and settled while lagging 2 m behind a sprinter -> bounded converge <= 5 cm and rate boost in 1..=1.15.
        let anim_plan = w.plan(
            &s,
            &LocoInput {
                frame: 6,
                pos: [0.0, 2.5, 0.1],
                vel: [0.0, 7.0, 0.0],
                here: [0.0, 0.5, 0.0],
                actual_speed_mps: Some(6.0),
                actual_mbr: Some(2.9),
                ..Default::default()
            },
            &mut budget,
            PedOrderTier::Friend,
        );
        let conv = anim_plan
            .converge
            .expect("animating settled copy converges");
        assert!(conv.step_m > 0.0 && conv.step_m <= s.converge_mps * DEFAULT_DT_S + 1e-6);
        // Z diff (0.1 m) is inside the 0.25 m deadband so Z is untouched.
        assert_eq!(conv.pos[2], 0.0);
        let rate = anim_plan
            .move_rate
            .expect("lagging sprinter gets move-rate boost");
        assert!((1.0..=SPRINT_RATE_ENGINE_MAX).contains(&rate) && rate > 1.0);
    }

    #[test]
    fn walker_escalates_idle_turns_in_three_steps() {
        let s = LocoSettings::DEFAULT;
        let mut w = Walker::default();
        let mut budget = PedOrderBudget::default();

        let make = |frame| LocoInput {
            frame,
            pos: [0.0, 0.0, 0.0],
            vel: [0.0, 0.0, 0.0],
            heading_deg: 180.0,
            here: [0.0, 0.0, 0.0],
            here_heading_deg: 0.0,
            ..Default::default()
        };

        let p0 = w.plan(&s, &make(1), &mut budget, PedOrderTier::Friend);
        assert_eq!(p0.turn, Some(TurnOrder::Desired(180.0)));

        let p1 = w.plan(
            &s,
            &make(1 + TURN_STEP1_FRAMES),
            &mut budget,
            PedOrderTier::Friend,
        );
        assert_eq!(p1.turn, Some(TurnOrder::Achieve(180.0)));

        let p2 = w.plan(
            &s,
            &make(1 + TURN_STEP2_FRAMES),
            &mut budget,
            PedOrderTier::Friend,
        );
        match p2.turn {
            Some(TurnOrder::Slew(deg)) => {
                let max_step = (TURN_SLEW_RAD_PER_S * DEFAULT_DT_S).to_degrees();
                assert!(heading_delta_deg(0.0, deg).abs() <= max_step + 0.01);
            }
            other => panic!("expected TurnOrder::Slew, got {other:?}"),
        }
    }

    #[test]
    fn walker_defers_large_sprint_lag_and_ledge_drops_to_sixm_snap() {
        let s = LocoSettings::DEFAULT;
        let mut w = Walker::default();
        let mut budget = PedOrderBudget::default();

        // Scenario 1: sprinting player (7 m/s) 5 m ahead — below sixm's SNAP_ON_FOOT + 7 = 13 m.
        // Walker must catch up via GoOrder + sprint move-rate + soft convergence, never teleport.
        let p0 = w.plan(
            &s,
            &LocoInput {
                frame: 10,
                pos: [0.0, 5.0, 0.0],
                vel: [0.0, 7.0, 0.0],
                here: [0.0, 0.0, 0.0],
                actual_speed_mps: Some(6.0),
                actual_mbr: Some(2.9),
                ..Default::default()
            },
            &mut budget,
            PedOrderTier::Friend,
        );
        assert!(
            p0.go.is_some(),
            "5 m sprint lag should issue moving GoOrder"
        );
        assert!(p0.speed.is_some_and(|v| v > 7.0));
        assert!(
            p0.move_rate
                .is_some_and(|r| r > 1.0 && r <= SPRINT_RATE_ENGINE_MAX)
        );

        // Once the order settles, animating copy applies bounded soft convergence.
        let p1 = w.plan(
            &s,
            &LocoInput {
                frame: 13,
                pos: [0.0, 5.5, 0.0],
                vel: [0.0, 7.0, 0.0],
                here: [0.0, 0.5, 0.0],
                actual_speed_mps: Some(6.2),
                actual_mbr: Some(2.9),
                ..Default::default()
            },
            &mut budget,
            PedOrderTier::Friend,
        );
        let conv = p1
            .converge
            .expect("settled animating sprinter soft-converges");
        assert!(conv.step_m <= s.converge_mps * DEFAULT_DT_S + 1e-6);

        // Scenario 2: player walks off a 5 m ledge — airborne vertical velocity suppresses
        // soft convergence, and even when grounded a > 0.75 m Z drop is never trimmed in Z.
        let mut w_fall = Walker::default();
        let _ = w_fall.plan(
            &s,
            &LocoInput {
                frame: 1,
                pos: [0.5, 0.0, 0.0],
                vel: [1.0, 0.0, -5.0],
                here: [0.0, 0.0, 5.0],
                actual_speed_mps: Some(1.0),
                ..Default::default()
            },
            &mut budget,
            PedOrderTier::Friend,
        );
        let falling = w_fall.plan(
            &s,
            &LocoInput {
                frame: 5,
                pos: [0.8, 0.0, 0.0],
                vel: [1.0, 0.0, -5.0],
                here: [0.1, 0.0, 5.0],
                actual_speed_mps: Some(1.0),
                actual_mbr: Some(1.0),
                ..Default::default()
            },
            &mut budget,
            PedOrderTier::Friend,
        );
        assert!(
            falling.converge.is_none(),
            "airborne ledge drop must not soft-converge"
        );

        // Even with vz == 0, soft_converge refuses to pull Z across a > 0.75 m ledge gap.
        let grounded_drop = soft_converge(&s, [0.0, 0.0, 5.0], [0.5, 0.0, 0.0], DEFAULT_DT_S)
            .expect("XY error still trims");
        assert_eq!(
            grounded_drop.pos[2], 5.0,
            "Z must stay untouched across > 0.75 m drop"
        );
        assert!(
            soft_converge(&s, [0.0, 0.0, 5.0], [0.0, 0.0, 0.0], DEFAULT_DT_S).is_none(),
            "pure > 0.75 m vertical separation must not soft-converge"
        );

        // Non-finite coordinates safely return an empty plan.
        let bad = w.plan(
            &s,
            &LocoInput {
                frame: 20,
                pos: [f32::NAN, 0.0, 0.0],
                vel: [0.0, 5.0, 0.0],
                here: [0.0, 0.0, 0.0],
                ..Default::default()
            },
            &mut budget,
            PedOrderTier::Friend,
        );
        assert_eq!(bad, LocoPlan::default());
    }

    #[test]
    fn walker_does_not_stuck_snap_ambient_npc_on_stairs() {
        let s = LocoSettings::DEFAULT;
        let mut w = Walker::default();
        let mut budget = PedOrderBudget::default();

        // Scenario 3: ambient NPC stuck 3 m below a stair landing for 60 frames with zero progress.
        let first = w.plan(
            &s,
            &LocoInput {
                frame: 1,
                pos: [0.5, 0.0, 3.0],
                vel: [0.5, 0.0, 0.2],
                here: [0.0, 0.0, 0.0],
                actual_speed_mps: Some(0.0),
                ..Default::default()
            },
            &mut budget,
            PedOrderTier::Traffic,
        );
        assert!(first.go.is_some());

        for frame in 2..=65 {
            let p = w.plan(
                &s,
                &LocoInput {
                    frame,
                    pos: [0.5, 0.0, 3.0],
                    vel: [0.5, 0.0, 0.2],
                    here: [0.0, 0.0, 0.0],
                    actual_speed_mps: Some(0.0),
                    actual_mbr: Some(0.0),
                    ..Default::default()
                },
                &mut budget,
                PedOrderTier::Traffic,
            );
            assert!(p.converge.is_none());
            assert!(
                p.go.is_none(),
                "frame {frame} should keep normal steering without stuck churn"
            );
        }

        // Even if the NPC is walking in place against the stairs (actual_mbr > 0), Z is never lifted across 3 m.
        let against_wall = w.plan(
            &s,
            &LocoInput {
                frame: 66,
                pos: [0.5, 0.0, 3.0],
                vel: [0.5, 0.0, 0.2],
                here: [0.0, 0.0, 0.0],
                actual_speed_mps: Some(0.0),
                actual_mbr: Some(1.0),
                ..Default::default()
            },
            &mut budget,
            PedOrderTier::Traffic,
        );
        let conv = against_wall
            .converge
            .expect("animating copy still trims its flat error");
        assert_eq!(
            conv.pos[2], 0.0,
            "soft_converge must never lift an NPC across a 3 m stair gap"
        );
        assert!(conv.step_m <= s.converge_mps * DEFAULT_DT_S + 1e-6);
    }

    #[test]
    fn walker_reset_handback_resumes_moving_immediately_after_external_snap() {
        let s = LocoSettings::DEFAULT;
        let mut w = Walker::default();
        let mut budget = PedOrderBudget::default();

        let p0 = w.plan(
            &s,
            &LocoInput {
                frame: 10,
                pos: [0.0, 1.0, 0.0],
                vel: [0.0, 6.0, 0.0],
                here: [0.0, 0.0, 0.0],
                ..Default::default()
            },
            &mut budget,
            PedOrderTier::Friend,
        );
        assert!(p0.go.is_some());

        // FasterMP's guarded snap calls WalkState::reset -> Walker::reset_handback().
        // The very next frame (within min_frames) must issue a fresh moving order immediately.
        w.reset_handback();
        let p1 = w.plan(
            &s,
            &LocoInput {
                frame: 11,
                pos: [0.0, 20.0, 0.0],
                vel: [0.0, 6.0, 0.0],
                here: [0.0, 19.8, 0.0],
                ..Default::default()
            },
            &mut budget,
            PedOrderTier::Friend,
        );
        assert!(
            p1.go.is_some(),
            "reset_handback must clear task cooldown so walking resumes on the next tick"
        );
    }

    #[test]
    fn a_jump_or_ragdoll_during_a_walk_order_gives_a_fresh_order_after_landing() {
        let s = LocoSettings::DEFAULT;
        let mut budget = PedOrderBudget::default();
        let input = |frame| LocoInput {
            frame,
            pos: [0.0, 3.0, 0.0],
            vel: [0.0, 1.5, 0.0],
            here: [0.0, 0.0, 0.0],
            ..Default::default()
        };
        let mut w = Walker::default();
        let first = w.plan(&s, &input(10), &mut budget, PedOrderTier::Friend);
        assert!(first.go.is_some(), "a walk order is issued");
        // Without a take-over, the same order is taken as still running.
        let again = w.plan(&s, &input(40), &mut budget, PedOrderTier::Friend);
        assert!(again.go.is_none(), "a running order is not re-sent");
        // A jump or a ragdoll takes the copy over: the take-off code clears
        // the order (`tasked` on main), which resets the walk on hand-back.
        w.reset_handback();
        let landed = w.plan(&s, &input(41), &mut budget, PedOrderTier::Friend);
        assert!(landed.go.is_some(), "after landing the copy gets a fresh order");
    }

    #[test]
    fn order_budget_isolates_friends_from_traffic_and_resets_per_frame() {
        let mut budget = PedOrderBudget::new(2, 1);
        // Exhaust traffic first.
        assert_eq!(budget.traffic_remaining(), 1);
        assert!(budget.take_traffic(10));
        assert_eq!(budget.traffic_remaining(), 0);
        assert!(!budget.take_traffic(10));
        assert_eq!(budget.traffic_deferred(), 1);
        // Friends still have their full dedicated cap.
        assert_eq!(budget.friend_remaining(), 2);
        assert!(budget.take_friend(10));
        assert!(budget.take_friend(10));
        assert!(!budget.take_friend(10));
        assert_eq!(budget.friend_deferred(), 1);

        // Next frame resets both pools.
        budget.begin_frame(11);
        assert_eq!(budget.friend_used(), 0);
        assert_eq!(budget.traffic_used(), 0);
        assert!(budget.take_friend(11));
        assert!(budget.take_traffic(11));
    }

    #[test]
    fn walker_order_budget_isolates_player_and_traffic_pools() {
        let s = LocoSettings::DEFAULT;
        let mut budget = PedOrderBudget::new(2, 1);
        let moving_at = |frame| LocoInput {
            frame,
            pos: [0.0, 1.0, 0.0],
            vel: [0.0, 4.0, 0.0],
            here: [0.0, 0.0, 0.0],
            ..Default::default()
        };

        // Traffic pool saturates at 1 order on frame 10 and defers further traffic copies.
        let mut t1 = Walker::default();
        let mut t2 = Walker::default();
        let pt1 = t1.plan(&s, &moving_at(10), &mut budget, PedOrderTier::Traffic);
        let pt2 = t2.plan(&s, &moving_at(10), &mut budget, PedOrderTier::Traffic);
        assert!(pt1.go.is_some() && !pt1.deferred);
        assert!(pt2.go.is_none() && pt2.deferred);

        // On the same frame, player copies still get their full independent pool (cap = 2).
        let mut f1 = Walker::default();
        let mut f2 = Walker::default();
        let mut f3 = Walker::default();
        let pf1 = f1.plan(&s, &moving_at(10), &mut budget, PedOrderTier::Friend);
        let pf2 = f2.plan(&s, &moving_at(10), &mut budget, PedOrderTier::Friend);
        let pf3 = f3.plan(&s, &moving_at(10), &mut budget, PedOrderTier::Friend);
        assert!(pf1.go.is_some() && !pf1.deferred);
        assert!(pf2.go.is_some() && !pf2.deferred);
        assert!(pf3.go.is_none() && pf3.deferred);

        // On frame 11 both pools reset, so previously deferred copies receive orders.
        let pt2_next = t2.plan(&s, &moving_at(11), &mut budget, PedOrderTier::Traffic);
        let pf3_next = f3.plan(&s, &moving_at(11), &mut budget, PedOrderTier::Friend);
        assert!(pt2_next.go.is_some() && !pt2_next.deferred);
        assert!(pf3_next.go.is_some() && !pf3_next.deferred);
    }

    #[test]
    fn settings_clamp_enforces_safe_bounds_and_gait_ordering() {
        let clamped = LocoSettings {
            walk_mps: f32::NAN,
            run_mps: 1.0,
            sprint_mps: 1.0,
            converge_mps: 500.0,
            sprint_rate_max: 2.5,
            horizon_s: -1.0,
            horizon_min_m: 0.5,
            ..LocoSettings::DEFAULT
        }
        .clamped();
        assert!(clamped.walk_mps < clamped.run_mps && clamped.run_mps < clamped.sprint_mps);
        assert!(clamped.converge_mps <= CONVERGE_MAX_MPS);
        assert!(clamped.sprint_rate_max <= SPRINT_RATE_ENGINE_MAX);
        assert!(clamped.horizon_s >= 0.8 && clamped.horizon_min_m >= 3.0);
    }

    #[test]
    fn walker_confirms_task_ended_and_halts_cleanly_on_stop() {
        let s = LocoSettings::DEFAULT;
        let mut w = Walker::default();
        let mut budget = PedOrderBudget::default();

        let p0 = w.plan(
            &s,
            &LocoInput {
                frame: 1,
                pos: [0.0, 1.0, 0.0],
                vel: [0.0, 3.0, 0.0],
                here: [0.0, 0.0, 0.0],
                actual_speed_mps: Some(3.0),
                ..Default::default()
            },
            &mut budget,
            PedOrderTier::Friend,
        );
        assert!(p0.go.is_some());

        // Single-frame task_ended does not immediately restart.
        let p1 = w.plan(
            &s,
            &LocoInput {
                frame: 12,
                pos: [0.0, 2.0, 0.0],
                vel: [0.0, 3.0, 0.0],
                here: [0.0, 1.5, 0.0],
                task_ended: true,
                actual_speed_mps: Some(3.0),
                ..Default::default()
            },
            &mut budget,
            PedOrderTier::Friend,
        );
        assert!(!p1.task_restarted && p1.go.is_none());

        // Second consecutive task_ended confirms interruption and re-issues Go.
        let p2 = w.plan(
            &s,
            &LocoInput {
                frame: 13,
                pos: [0.0, 2.1, 0.0],
                vel: [0.0, 3.0, 0.0],
                here: [0.0, 1.6, 0.0],
                task_ended: true,
                actual_speed_mps: Some(3.0),
                ..Default::default()
            },
            &mut budget,
            PedOrderTier::Friend,
        );
        assert!(p2.task_restarted && p2.go.is_some());

        // Stopping within ARRIVE_M emits speed=0 and no new Go so the ped halts cleanly.
        let stop = w.plan(
            &s,
            &LocoInput {
                frame: 25,
                pos: [0.0, 2.5, 0.0],
                vel: [0.0, 0.0, 0.0],
                here: [0.0, 2.4, 0.0],
                ..Default::default()
            },
            &mut budget,
            PedOrderTier::Friend,
        );
        assert_eq!(stop.speed, Some(0.0));
        assert!(stop.go.is_none());
    }

    /// Drives the planner against a stationary target for `frames`, with an
    /// engine stand-in: each go-to runs `ends_after` frames (never, if `None`) and
    /// then reports ended, and the copy sits at `here(frame)`.
    fn drive_standing(
        w: &mut Walker,
        frames: std::ops::Range<u64>,
        target: [f32; 3],
        here: impl Fn(u64) -> [f32; 3],
        ends_after: Option<u64>,
    ) -> (Vec<u64>, u32) {
        let s = LocoSettings::DEFAULT;
        let mut budget = PedOrderBudget::default();
        let mut issued = Vec::new();
        let mut checks_after_spent = 0;
        for frame in frames {
            let at = here(frame);
            let off_xy = dist_xy(target, at);
            let check = w.needs_liveness_check(frame, off_xy);
            if check && issued.len() > STAND_RETRY_MAX as usize {
                checks_after_spent += 1;
            }
            let dead = match (issued.last(), ends_after) {
                (Some(&from), Some(n)) => frame >= from + n,
                _ => false,
            };
            let plan = w.plan(
                &s,
                &LocoInput {
                    frame,
                    pos: target,
                    heading_deg: 90.0,
                    here: at,
                    here_heading_deg: 90.0,
                    task_ended: check && dead,
                    ..Default::default()
                },
                &mut budget,
                PedOrderTier::Friend,
            );
            if let Some(go) = plan.go {
                assert_eq!(go.target, target);
                issued.push(frame);
            }
        }
        (issued, checks_after_spent)
    }

    #[test]
    fn walker_reissues_interrupted_standing_order_a_bounded_number_of_times() {
        let target = [10.0, 10.0, 0.0];
        // The go-to gives up 0.55 m short: past ARRIVE_M, so the planner still
        // steers for it, but inside the old `ARRIVE_M + 0.2` liveness band.
        let here = [10.55, 10.0, 0.0];
        let off_xy = dist_xy(target, here);
        assert!(off_xy > ARRIVE_M && off_xy <= ARRIVE_M + 0.2);

        let mut w = Walker::default();
        let (issued, checks_after_spent) =
            drive_standing(&mut w, 100..1100, target, |_| here, Some(5));
        // The first order, then exactly STAND_RETRY_MAX re-issues.
        assert_eq!(issued.len(), 1 + STAND_RETRY_MAX as usize, "{issued:?}");
        // Seen through the task status (the liveness check now covers this
        // band), not only through the slower no-progress fallback.
        assert!(issued[1] - issued[0] < STAND_STALL_FRAMES, "{issued:?}");
        for (k, pair) in issued.windows(2).enumerate() {
            assert!(
                pair[1] - pair[0] >= STAND_RETRY_BACKOFF_FRAMES << k,
                "retry {k} came early: {issued:?}"
            );
        }
        // Once the retries are spent the task status is no longer read every frame.
        assert_eq!(checks_after_spent, 0);
        assert!(!w.needs_liveness_check(1100, off_xy));

        // The target moving re-arms it: a new order, checked again.
        let moved = [9.0, 10.0, 0.0];
        let (issued, _) = drive_standing(&mut w, 1100..1104, moved, |_| here, None);
        assert_eq!(issued, vec![1100]);
        assert!(w.needs_liveness_check(1103, dist_xy(moved, here)));
    }

    #[test]
    fn walker_reissues_stalled_standing_order_but_not_one_still_closing() {
        let target = [0.0, 0.0, 0.0];

        // The go-to stays "running" but the copy never closes on the target.
        let stuck = [0.0, 1.2, 0.0];
        let mut w = Walker::default();
        let (issued, _) = drive_standing(&mut w, 10..1010, target, |_| stuck, None);
        assert_eq!(issued.len(), 1 + STAND_RETRY_MAX as usize, "{issued:?}");
        for (k, pair) in issued.windows(2).enumerate() {
            assert!(pair[1] - pair[0] >= STAND_STALL_FRAMES + (STAND_RETRY_BACKOFF_FRAMES << k));
        }

        // A copy walking in from 3 m at 1.2 m/s keeps its one order.
        let mut w = Walker::default();
        let closing = |f: u64| [0.0, (3.0 - 0.02 * (f - 10) as f32).max(0.3), 0.0];
        let (issued, _) = drive_standing(&mut w, 10..400, target, closing, None);
        assert_eq!(issued, vec![10]);
    }

    #[test]
    fn the_trim_closes_a_lag_at_a_speed_not_a_step_a_frame() {
        let s = LocoSettings::DEFAULT;
        let at = |dt: f32| soft_converge(&s, [0.0; 3], [2.0, 0.0, 0.0], dt).expect("a trim").step_m / dt;
        // Two metres behind: the cap, whatever the frame rate.
        assert!((at(1.0 / 60.0) - s.converge_mps).abs() < 0.01);
        assert!((at(1.0 / 30.0) - s.converge_mps).abs() < 0.01);
        // Close by it is a share of what is left, so it settles without a step.
        let near = soft_converge(&s, [0.0; 3], [0.2, 0.0, 0.0], 1.0 / 60.0).expect("a trim");
        assert!((near.step_m - 0.2 * s.converge_gain).abs() < 1e-4);
    }

    #[test]
    fn a_running_copy_is_turned_to_its_owners_facing() {
        let dt = 1.0 / 60.0;
        let most = FACE_DEG_PER_S * dt;
        assert_eq!(face_step(0.0, 90.0, 90.0, dt), Some(most));
        assert_eq!(face_step(350.0, 10.0, 10.0, dt), Some((350.0 + most) % 360.0));
        assert_eq!(face_step(89.0, 90.0, 90.0, dt), None, "there already");
        assert_eq!(face_step(0.0, 180.0, 90.0, dt), None, "its owner backs up or strafes");

        let s = LocoSettings::DEFAULT;
        let mut w = Walker::default();
        let mut budget = PedOrderBudget::default();
        let run = |frame, here_heading_deg| LocoInput {
            frame,
            dt_s: dt,
            pos: [0.0, 1.0, 0.0],
            vel: [0.0, 6.0, 0.0],
            heading_deg: 0.0,
            here: [0.0, 0.8, 0.0],
            here_heading_deg,
            actual_speed_mps: Some(5.5),
            ..Default::default()
        };
        assert!(w.plan(&s, &run(1, 40.0), &mut budget, PedOrderTier::Friend).go.is_some());
        let p = w.plan(&s, &run(2, 40.0), &mut budget, PedOrderTier::Friend);
        assert_eq!(p.face, Some(40.0 - most));
        let p = w.plan(&s, &run(3, 1.0), &mut budget, PedOrderTier::Friend);
        assert_eq!(p.face, None);
    }

    #[test]
    fn a_change_of_gait_is_a_new_go_to() {
        let s = LocoSettings::DEFAULT;
        // The gait by speed holds until the speed is clearly in another.
        assert_eq!(gait_for(&s, 6.0, None, None), 3);
        assert_eq!(gait_for(&s, 5.0, None, Some(3)), 3);
        assert_eq!(gait_for(&s, 4.5, None, Some(3)), 2);
        assert_eq!(gait_for(&s, 5.0, None, Some(2)), 2);
        assert_eq!(gait_for(&s, 1.2, None, Some(2)), 1);
        // The owner's own word wins over the speed.
        assert_eq!(gait_for(&s, 2.0, Some(3.0), Some(1)), 3);
        assert_eq!(gait_for(&s, 6.5, Some(2.0), Some(3)), 2);

        let mut w = Walker::default();
        let mut budget = PedOrderBudget::default();
        let step = |frame, y: f32, v: f32, said| LocoInput {
            frame,
            pos: [0.0, y, 0.0],
            vel: [0.0, v, 0.0],
            here: [0.0, y - 0.2, 0.0],
            remote_mbr: Some(said),
            actual_speed_mps: Some(v),
            ..Default::default()
        };
        assert!(w.plan(&s, &step(1, 1.0, 1.4, 1.0), &mut budget, PedOrderTier::Friend).go.is_some());
        // Walking on along the same line: the order stands.
        assert!(w.plan(&s, &step(30, 2.0, 1.4, 1.0), &mut budget, PedOrderTier::Friend).go.is_none());
        // Its owner breaks into a sprint: the game keeps the gait a go-to was
        // given with, so it is given again.
        assert!(w.plan(&s, &step(60, 3.0, 3.5, 3.0), &mut budget, PedOrderTier::Friend).go.is_some());
        assert!(w.plan(&s, &step(90, 6.0, 7.0, 3.0), &mut budget, PedOrderTier::Friend).go.is_none());
    }

    #[test]
    fn a_copy_the_game_has_in_a_fight_keeps_its_owners_place_and_facing() {
        let s = LocoSettings::DEFAULT;
        let dt = 1.0 / 60.0;
        let stand = |frame, hold| LocoInput {
            frame,
            dt_s: dt,
            pos: [0.0, 0.0, 0.0],
            heading_deg: 90.0,
            here: [0.3, 0.0, 0.0],
            here_heading_deg: 170.0,
            hold,
            ..Default::default()
        };
        let mut budget = PedOrderBudget::default();
        let p = Walker::default().plan(&s, &stand(1, true), &mut budget, PedOrderTier::Friend);
        assert_eq!(p.turn, Some(TurnOrder::Slew(170.0 - FACE_DEG_PER_S * dt)));
        assert!(p.converge.is_some(), "pulled back the step the fight moved it");
        // Left to itself, a copy this near its place is not moved and turns
        // as the game turns it.
        let p = Walker::default().plan(&s, &stand(1, false), &mut budget, PedOrderTier::Friend);
        assert!(p.converge.is_none());
        assert!(!matches!(p.turn, Some(TurnOrder::Slew(_))));
    }
}
