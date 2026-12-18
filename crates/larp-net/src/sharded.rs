//! A map by `u32` id that copies cheaply: its entries sit in shards of
//! [`SHARD`] ids behind `Arc`s. A copy shares every shard; a change copies only
//! the shard it touches, and only while a copy still holds it. The game takes
//! a copy of the view every frame, and a server can share tens of thousands of
//! objects (27,000 seen on a public server, 2026-12-17): copied as a plain
//! map, that was 2.5 to 3 ms of every frame.
//!
//! Iteration is in id order, as a `BTreeMap`'s.

use std::collections::{BTreeMap, btree_map};
use std::fmt;
use std::sync::Arc;

/// Ids in one shard: a shard of a sparse map holds a few entries, one of a
/// dense map at most this many, so a change copies a few hundred at most.
const SHARD_BITS: u32 = 10;
pub const SHARD: u32 = 1 << SHARD_BITS;

#[derive(Clone)]
pub struct ShardedMap<V> {
    shards: BTreeMap<u32, Arc<BTreeMap<u32, V>>>,
    len: usize,
}

impl<V> Default for ShardedMap<V> {
    fn default() -> Self {
        Self {
            shards: BTreeMap::new(),
            len: 0,
        }
    }
}

type Shards<'a, V> = btree_map::Values<'a, u32, Arc<BTreeMap<u32, V>>>;
type Open<'a, V> = fn(&'a Arc<BTreeMap<u32, V>>) -> &'a BTreeMap<u32, V>;
/// The entries in id order.
pub type Iter<'a, V> = std::iter::Flatten<std::iter::Map<Shards<'a, V>, Open<'a, V>>>;

fn open<V>(shard: &Arc<BTreeMap<u32, V>>) -> &BTreeMap<u32, V> {
    shard
}

fn shard_of(id: u32) -> u32 {
    id >> SHARD_BITS
}

impl<V> ShardedMap<V> {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn get(&self, id: &u32) -> Option<&V> {
        self.shards.get(&shard_of(*id))?.get(id)
    }

    pub fn get_key_value(&self, id: &u32) -> Option<(&u32, &V)> {
        self.shards.get(&shard_of(*id))?.get_key_value(id)
    }

    pub fn contains_key(&self, id: &u32) -> bool {
        self.get(id).is_some()
    }

    pub fn iter(&self) -> Iter<'_, V> {
        self.shards.values().map(open as Open<'_, V>).flatten()
    }

    pub fn keys(&self) -> impl DoubleEndedIterator<Item = &u32> + '_ {
        self.iter().map(|(id, _)| id)
    }

    pub fn values(&self) -> impl DoubleEndedIterator<Item = &V> + '_ {
        self.iter().map(|(_, v)| v)
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

impl<V: Clone> ShardedMap<V> {
    /// The entry to change. Its shard is copied first if a copy of the map
    /// still holds it; an id that isn't there copies nothing.
    pub fn get_mut(&mut self, id: &u32) -> Option<&mut V> {
        let shard = self.shards.get_mut(&shard_of(*id))?;
        if !shard.contains_key(id) {
            return None;
        }
        Arc::make_mut(shard).get_mut(id)
    }

    pub fn insert(&mut self, id: u32, value: V) -> Option<V> {
        let shard = Arc::make_mut(self.shards.entry(shard_of(id)).or_default());
        let old = shard.insert(id, value);
        if old.is_none() {
            self.len += 1;
        }
        old
    }

    pub fn remove(&mut self, id: &u32) -> Option<V> {
        let key = shard_of(*id);
        let shard = self.shards.get_mut(&key)?;
        if !shard.contains_key(id) {
            return None;
        }
        let shard = Arc::make_mut(shard);
        let old = shard.remove(id);
        if shard.is_empty() {
            self.shards.remove(&key);
        }
        self.len -= 1;
        old
    }

    /// Keeps what `keep` says to. Only shards where something goes are copied.
    pub fn retain(&mut self, mut keep: impl FnMut(&u32, &V) -> bool) {
        let mut len = 0;
        self.shards.retain(|_, shard| {
            if !shard.iter().all(|(id, v)| keep(id, v)) {
                Arc::make_mut(shard).retain(|id, v| keep(id, v));
            }
            len += shard.len();
            !shard.is_empty()
        });
        self.len = len;
    }

    /// Every entry, to change: each shard a copy holds is copied.
    pub fn iter_mut(&mut self) -> impl Iterator<Item = (&u32, &mut V)> + '_ {
        self.shards
            .values_mut()
            .flat_map(|shard| Arc::make_mut(shard).iter_mut())
    }

    pub fn values_mut(&mut self) -> impl Iterator<Item = &mut V> + '_ {
        self.iter_mut().map(|(_, v)| v)
    }

    pub fn into_values(self) -> impl DoubleEndedIterator<Item = V> {
        self.shards
            .into_values()
            .flat_map(|shard| Arc::unwrap_or_clone(shard).into_values())
    }
}

impl<V: fmt::Debug> fmt::Debug for ShardedMap<V> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_map().entries(self.iter()).finish()
    }
}

impl<V: PartialEq> PartialEq for ShardedMap<V> {
    fn eq(&self, other: &Self) -> bool {
        self.len == other.len && self.iter().eq(other.iter())
    }
}

impl<V: Clone> FromIterator<(u32, V)> for ShardedMap<V> {
    fn from_iter<I: IntoIterator<Item = (u32, V)>>(items: I) -> Self {
        let mut map = Self::new();
        map.extend(items);
        map
    }
}

impl<V: Clone> Extend<(u32, V)> for ShardedMap<V> {
    fn extend<I: IntoIterator<Item = (u32, V)>>(&mut self, items: I) {
        for (id, v) in items {
            self.insert(id, v);
        }
    }
}

impl<V> std::ops::Index<&u32> for ShardedMap<V> {
    type Output = V;
    fn index(&self, id: &u32) -> &V {
        self.get(id).expect("no entry for this id")
    }
}

impl<'a, V> IntoIterator for &'a ShardedMap<V> {
    type Item = (&'a u32, &'a V);
    type IntoIter = Iter<'a, V>;
    fn into_iter(self) -> Iter<'a, V> {
        self.iter()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spread() -> Vec<u32> {
        // Sparse and dense ids, across shard edges.
        (0..3000)
            .map(|i| (i * 7919) % 2_000_000)
            .chain(0..2 * SHARD)
            .collect()
    }

    #[test]
    fn it_reads_and_changes_like_a_btree_map() {
        let mut ours = ShardedMap::new();
        let mut plain = BTreeMap::new();
        for (n, id) in spread().into_iter().enumerate() {
            assert_eq!(ours.insert(id, n), plain.insert(id, n));
        }
        for id in spread().into_iter().step_by(3) {
            assert_eq!(ours.remove(&id), plain.remove(&id));
            assert_eq!(ours.remove(&id), None, "gone already");
        }
        for id in spread().into_iter().step_by(5) {
            if let (Some(a), Some(b)) = (ours.get_mut(&id), plain.get_mut(&id)) {
                *a += 1;
                *b += 1;
            }
        }
        ours.retain(|id, _| id % 2 == 0);
        plain.retain(|id, _| id % 2 == 0);
        assert_eq!(ours.len(), plain.len());
        assert!(ours.iter().eq(plain.iter()), "same entries in id order");
        assert!(ours.values().rev().eq(plain.values().rev()));
        assert_eq!(ours.get(&2), plain.get(&2));
        assert!(!ours.contains_key(&1));
        let back: Vec<_> = ours.clone().into_values().collect();
        assert_eq!(back, plain.into_values().collect::<Vec<_>>());
    }

    #[test]
    fn a_copy_keeps_what_it_saw_while_the_map_changes() {
        let mut map: ShardedMap<u32> = (0..5000).map(|id| (id * 13, id)).collect();
        let copy = map.clone();
        map.insert(13, 99);
        map.remove(&26);
        map.insert(7, 7);
        *map.get_mut(&39).unwrap() = 42;
        for v in map.values_mut() {
            *v += 1;
        }
        assert_eq!(copy.get(&13), Some(&1));
        assert_eq!(copy.get(&26), Some(&2));
        assert_eq!(copy.get(&7), None);
        assert_eq!(copy.get(&39), Some(&3));
        assert_eq!(copy.len(), 5000);
        assert_eq!(copy.values().sum::<u32>(), (0..5000u32).sum::<u32>());
        assert_eq!(map.get(&13), Some(&100));
        assert_eq!(map.len(), 5000);
    }

    #[test]
    fn a_change_copies_only_its_own_shard() {
        let mut map: ShardedMap<u32> = (0..10 * SHARD).map(|id| (id, id)).collect();
        let copy = map.clone();
        map.insert(5, 0);
        let shared = |map: &ShardedMap<u32>| {
            map.shards
                .iter()
                .filter(|(k, s)| Arc::ptr_eq(s, &copy.shards[k]))
                .count()
        };
        assert_eq!(shared(&map), 9, "one shard of ten copied");
        map.retain(|id, _| *id != 3 * SHARD);
        assert_eq!(shared(&map), 8, "retain copies only a shard it takes from");
    }
}
