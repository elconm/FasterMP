//! Guarded read of the shared script-entity tracker's counts. Never writes to it.

use crate::map_objects::TrackerCount;
use crate::pool::{copy, title_at_hand};

const TRACKER: usize = 0x7BC_4FD8;
const REGISTER: usize = 0xCB_5900;
const REGISTER_BYTES: [u8; 12] = [0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xec, 0x38];
const INIT: usize = 0x16C_BE00;
const INIT_BYTES: [u8; 12] = [0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xec, 0xa8];
const EMPTY: usize = 0x1_FFFE;
const HEAD: usize = 40;

fn parse(b: &[u8; HEAD]) -> Option<TrackerCount> {
    let word = |at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap()) as usize;
    // Constructor stores the backing pointer, stride and capacity; the
    // register/return paths update used. Offset 32 is the lower free-list head.
    let (backing, stride, size, used, free) = (
        u64::from_le_bytes(b[..8].try_into().unwrap()), word(8), word(12), word(16), word(32),
    );
    if backing <= 0x1_0000 || stride != 120 || !(1..=EMPTY).contains(&size)
        || used > size || (free != EMPTY && free >= size)
    {
        return None;
    }
    Some(TrackerCount { used, size, free_empty: free == EMPTY })
}

pub(crate) fn count() -> Option<TrackerCount> {
    let base = title_at_hand()?;
    let mut bytes = [0; 12];
    if !copy(base.checked_add(REGISTER)?, &mut bytes) || bytes != REGISTER_BYTES
        || !copy(base.checked_add(INIT)?, &mut bytes) || bytes != INIT_BYTES {
        return None;
    }
    let global = base.checked_add(TRACKER)?;
    let mut pointer = [0; 8];
    let mut after = [0; 8];
    let mut head = [0; HEAD];
    if !copy(global, &mut pointer) || !copy(u64::from_le_bytes(pointer).try_into().ok()?, &mut head)
        || !copy(global, &mut after) || pointer != after {
        return None;
    }
    parse(&head)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(stride: u32, size: u32, used: u32, free: u32) -> [u8; HEAD] {
        let mut b = [0; HEAD];
        b[..8].copy_from_slice(&0x10_0000u64.to_le_bytes());
        for (at, v) in [(8, stride), (12, size), (16, used), (32, free)] {
            b[at..at + 4].copy_from_slice(&v.to_le_bytes());
        }
        b
    }

    #[test]
    fn reads_runtime_size_and_honors_empty_free_list() {
        assert_eq!(parse(&sample(120, 768, 31, 32)), Some(TrackerCount { used: 31, size: 768, free_empty: false }));
        assert!(parse(&sample(120, 400, 400, EMPTY as u32)).unwrap().free_empty);
    }

    #[test]
    fn rejects_unbacked_or_inconsistent_tracker() {
        for bad in [sample(119, 400, 31, 32), sample(120, 0, 0, 0),
            sample(120, 400, 401, EMPTY as u32), sample(120, 400, 31, 400)]
        {
            assert!(parse(&bad).is_none());
        }
        let mut empty = sample(120, 400, 31, 32);
        empty[..8].fill(0);
        assert!(parse(&empty).is_none());
    }
}
