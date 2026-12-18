//! Heat: the police search that stays once the wanted stars are gone (the
//! red heat stars, and the icons for what police know of you). No native
//! ends it, and the title calls none when it ends by itself: it lives in
//! police records in memory, each with its heat tier's hash at +0xD0 and
//! the tag 0x6B1418B5 after it. A tier of 0 in every record ends it, and the
//! title says "Heat cleared".
//!
//! Records, tiers and the clear: Kerosene's research on 1.0.2.1,
//! https://kerosene.gg/research/player/heat/ (facts only; no code taken).
//! What else a record holds was read in our own game (2026-12-17, VODKA,
//! tier 2 after a two-star chase; the record is in the tests): two small
//! counts at its head and another two just before the tier, where the crime
//! was at tier + 0x30 (x, y, z) and the search's radius at tier + 0x40
//! (180.0 there; Kerosene saw 400.0 elsewhere). Each record was there twice.
//! Records are found by walking the title's private read-write memory,
//! which takes seconds, so it runs on a thread of its own. Every read and
//! write goes through ReadProcessMemory and WriteProcessMemory on ourselves,
//! so memory freed under the walk fails a call rather than the game.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// The tiers' hashes, 1 to 6.
const TIERS: [u32; 6] = [
    0xDCE6_E966,
    0xB846_A9F9,
    0x7989_9614,
    0x622E_EB4E,
    0x5D81_EFFB,
    0x9326_A70C,
];
/// What follows a record's tier.
const TAG: u32 = 0x6B14_18B5;
const TIER_AT: usize = 0xD0;
const WHERE_AT: usize = TIER_AT + 0x30;
const RADIUS_AT: usize = TIER_AT + 0x40;
const RECORD: usize = TIER_AT + 0x50;
/// Records sit below this.
const LIMIT: usize = 8 << 30;
/// More would be something else.
const MOST: usize = 32;
const CHUNK: usize = 1 << 20;
/// The stars are held at 0 this long first, so a chase still running
/// doesn't start a new search after the clear.
const AFTER: Duration = Duration::from_millis(1500);

const MEM_COMMIT: u32 = 0x1000;
const MEM_PRIVATE: u32 = 0x2_0000;
const PAGE_READWRITE: u32 = 0x04;

#[repr(C)]
struct Region {
    base: usize,
    allocation: usize,
    allocation_protect: u32,
    partition: u16,
    size: usize,
    state: u32,
    protect: u32,
    kind: u32,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn VirtualQuery(at: *const u8, info: *mut Region, size: usize) -> usize;
    fn WriteProcessMemory(
        process: isize,
        at: *mut u8,
        from: *const u8,
        size: usize,
        put: *mut usize,
    ) -> i32;
}

static STOP: AtomicBool = AtomicBool::new(false);
static WORKER: Mutex<Option<JoinHandle<()>>> = Mutex::new(None);
/// What the last clear did, for the game thread's log.
static SAID: Mutex<Option<String>> = Mutex::new(None);

/// Starts a clear, unless one is still running.
/// Off until the writes can prove the record's lifetime and end with their session.
const ENABLED: bool = false;

pub(crate) fn clear() {
    // Unavailable for now: the walk writes the title's memory from another
    // thread, which can't yet prove a record wasn't freed and reused meanwhile,
    // nor end with the resource or connection that asked.
    if !ENABLED {
        return;
    }
    let mut worker = WORKER.lock().unwrap_or_else(|e| e.into_inner());
    if worker.as_ref().is_some_and(|w| !w.is_finished()) {
        return;
    }
    if let Some(done) = worker.take() {
        let _ = done.join();
    }
    STOP.store(false, Ordering::Release);
    *worker = std::thread::Builder::new()
        .name("sixm-heat".into())
        .spawn(|| {
            let from = Instant::now();
            while from.elapsed() < AFTER {
                if STOP.load(Ordering::Acquire) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            let walk = Instant::now();
            let (found, cleared) = clear_records();
            let said = format!(
                "heat: {found} police record(s) with heat, {cleared} set to 0, in {} ms",
                walk.elapsed().as_millis()
            );
            *SAID.lock().unwrap_or_else(|e| e.into_inner()) = Some(said);
        })
        .ok();
}

/// Logs what the last clear did, once; on the game thread.
pub(crate) fn report(m: &larp_mod_api::Mod) {
    if let Some(said) = SAID.lock().unwrap_or_else(|e| e.into_inner()).take() {
        m.log(&said);
    }
}

/// Ends a clear under way, before the DLL goes.
pub fn stop() {
    STOP.store(true, Ordering::Release);
    if let Some(w) = WORKER.lock().unwrap_or_else(|e| e.into_inner()).take() {
        let _ = w.join();
    }
}

fn query(at: usize) -> Option<Region> {
    // SAFETY: an all-zero Region is a value; the call only fills it.
    let mut r: Region = unsafe { std::mem::zeroed() };
    // SAFETY: VirtualQuery reads no memory at `at`.
    let n = unsafe { VirtualQuery(at as *const u8, &raw mut r, size_of::<Region>()) };
    (n != 0).then_some(r)
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

fn f32_at(b: &[u8], at: usize) -> f32 {
    f32::from_bits(u32_at(b, at))
}

/// Whether `record` (its bytes from the start) is a police record with heat.
fn is_record(record: &[u8]) -> bool {
    if record.len() < RECORD
        || !TIERS.contains(&u32_at(record, TIER_AT))
        || u32_at(record, TIER_AT + 4) != TAG
    {
        return false;
    }
    let small = |at: usize, most: u32| u32_at(record, at) <= most;
    let (x, y, z) = (
        f32_at(record, WHERE_AT),
        f32_at(record, WHERE_AT + 4),
        f32_at(record, WHERE_AT + 8),
    );
    let radius = f32_at(record, RADIUS_AT);
    (1..=16).contains(&u32_at(record, 0))
        && small(4, 16)
        && small(TIER_AT - 0x10, 64)
        && small(TIER_AT - 0xC, 64)
        && [x, y, z].iter().all(|v| v.is_finite())
        && x.abs() <= 50_000.0
        && y.abs() <= 50_000.0
        && z.abs() <= 10_000.0
        && radius.is_finite()
        && radius > 0.0
        && radius <= 10_000.0
}

/// Where in `chunk` a record's tier may be: a tier hash with the tag after it.
fn tiers_in(chunk: &[u8]) -> impl Iterator<Item = usize> + '_ {
    (0..chunk.len().saturating_sub(7))
        .step_by(4)
        .filter(|&o| u32_at(chunk, o + 4) == TAG && TIERS.contains(&u32_at(chunk, o)))
}

/// Sets the tier of every record with heat to 0: (found, cleared).
fn clear_records() -> (usize, usize) {
    let (mut found, mut cleared) = (0, 0);
    let mut chunk = vec![0u8; CHUNK + 4];
    let mut record = [0u8; RECORD];
    let mut at = 0x1_0000;
    while at < LIMIT && found < MOST {
        if STOP.load(Ordering::Acquire) {
            break;
        }
        let Some(r) = query(at) else { break };
        let Some(next) = r.base.checked_add(r.size) else {
            break;
        };
        if r.state == MEM_COMMIT && r.kind == MEM_PRIVATE && r.protect == PAGE_READWRITE {
            let mut from = r.base;
            while from < next && found < MOST {
                // 4 bytes back, so a tier just before the chunk is seen with its tag.
                let start = from.saturating_sub(4).max(r.base);
                let len = (next - start).min(chunk.len());
                if crate::pool::copy(start, &mut chunk[..len]) {
                    for o in tiers_in(&chunk[..len]) {
                        let Some(base) = (start + o).checked_sub(TIER_AT) else {
                            continue;
                        };
                        if !crate::pool::copy(base, &mut record) || !is_record(&record) {
                            continue;
                        }
                        found += 1;
                        if set_tier(base + TIER_AT, u32_at(&record, TIER_AT)) {
                            cleared += 1;
                        }
                        if found >= MOST {
                            break;
                        }
                    }
                }
                from = start + len;
                if len < 8 {
                    break;
                }
            }
        }
        at = next;
    }
    (found, cleared)
}

/// Writes 0 over `was` at `at`, if it is still there.
fn set_tier(at: usize, was: u32) -> bool {
    let mut now = [0u8; 4];
    if !crate::pool::copy(at, &mut now) || u32::from_le_bytes(now) != was {
        return false;
    }
    let zero = 0u32.to_le_bytes();
    let mut put = 0;
    // SAFETY: to ourselves (-1), where an address no longer there fails the call.
    unsafe { WriteProcessMemory(-1, at as *mut u8, zero.as_ptr(), 4, &mut put) != 0 && put == 4 }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A record as it was in the game: from its head to past the radius.
    fn seen() -> Vec<u8> {
        const ROWS: &[&str] = &[
            "02000000 01000000 10f9f135 01000000",
            "a381b0e5 00000000 09ce1364 901ce244",
            "f7e595a6 901ce244 00000000 00000000",
            "9f2db949 00000000 02bc5dae 97fad518",
            "01000101 3b083d53 c9015a87 00000000",
            "00000000 4cea9039 f2b40343 ecd5a2da",
            "8cbf6e45 00000000 694f0300 01000100",
            "00000000 00000000 17000000 00000000",
            "00000000 00000000 00000000 ffff0100",
            "10000000 664cf5db 24080000 664cf5db",
            "00000000 00000000 06000000 f87f0000",
            "2008ab9d 03000000 01000000 00000000",
            "09000000 08000000 60c0cd3c 01000000",
            "f9a946b8 b518146b ac375389 f2ff9238",
            "01000000 03000000 8a69bb5d 00000000",
            "1557bb5d 75120000 b6030000 00000000",
            "4b75adc3 69759344 1cb76940 00000000",
            "00003443 05000000 ab15bdf3 dabaa0a2",
        ];
        let hex: String = ROWS.concat().split_whitespace().collect();
        (0..hex.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
            .collect()
    }

    fn put(r: &mut [u8], at: usize, v: u32) {
        r[at..at + 4].copy_from_slice(&v.to_le_bytes());
    }

    #[test]
    fn the_record_seen_in_the_game_is_one() {
        let r = seen();
        assert_eq!(r.len(), RECORD);
        assert_eq!(u32_at(&r, TIER_AT), TIERS[1], "tier 2");
        assert_eq!(f32_at(&r, RADIUS_AT), 180.0);
        assert!(is_record(&r));
    }

    #[test]
    fn anything_else_is_not() {
        let changed = |at: usize, v: u32| {
            let mut r = seen();
            put(&mut r, at, v);
            is_record(&r)
        };
        assert!(!changed(TIER_AT, 0), "no heat: nothing to clear");
        assert!(!changed(TIER_AT, 0x1234_5678));
        assert!(!changed(TIER_AT + 4, 0));
        assert!(!changed(0, 0), "head");
        assert!(!changed(0, 1000));
        assert!(!changed(TIER_AT - 0x10, 1 << 20));
        assert!(!changed(WHERE_AT, f32::NAN.to_bits()));
        assert!(!changed(WHERE_AT + 4, 1.0e9f32.to_bits()));
        assert!(!changed(RADIUS_AT, 0));
        assert!(!changed(RADIUS_AT, (-5.0f32).to_bits()));
        assert!(!is_record(&seen()[..RECORD - 1]));
    }

    #[test]
    fn tiers_are_found_on_four_byte_steps_only() {
        let mut chunk = vec![0u8; 0x100];
        chunk.extend_from_slice(&seen());
        assert_eq!(tiers_in(&chunk).collect::<Vec<_>>(), [0x100 + TIER_AT]);
        let mut odd = vec![0u8; 2];
        odd.extend_from_slice(&chunk);
        assert_eq!(tiers_in(&odd).count(), 0);
    }

    #[test]
    fn a_tier_is_set_to_0_only_if_still_there() {
        let mut r = seen();
        let at = r.as_mut_ptr() as usize;
        assert!(set_tier(at + TIER_AT, TIERS[1]));
        assert_eq!(u32_at(std::hint::black_box(&r), TIER_AT), 0);
        assert!(
            !set_tier(at + TIER_AT, TIERS[1]),
            "changed meanwhile: left alone"
        );
    }
}
