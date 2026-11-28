//! A deterministic hash table for no-std ArceOS applications.

use alloc::vec::Vec;
use core::borrow::Borrow;
use core::hash::{Hash, Hasher};

enum Slot<K, V> {
    Empty,
    Deleted,
    Full(u64, K, V),
}

/// FNV-1a is deterministic and does not require an entropy source.
struct FnvHasher(u64);

impl Default for FnvHasher {
    fn default() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }
}

impl Hasher for FnvHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.0 ^= u64::from(byte);
            self.0 = self.0.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
}

/// An open-addressing hash table with linear probing.
pub struct HashMap<K, V> {
    slots: Vec<Slot<K, V>>,
    len: usize,
    deleted: usize,
}

impl<K, V> HashMap<K, V> {
    /// Creates an empty map without allocating.
    pub const fn new() -> Self {
        Self {
            slots: Vec::new(),
            len: 0,
            deleted: 0,
        }
    }

    /// Creates an empty map with space for at least `capacity` entries.
    pub fn with_capacity(capacity: usize) -> Self {
        let mut map = Self::new();
        map.reserve_for(capacity);
        map
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn capacity(&self) -> usize {
        self.slots.len() / 4 * 3
    }

    pub fn clear(&mut self) {
        for slot in &mut self.slots {
            *slot = Slot::Empty;
        }
        self.len = 0;
        self.deleted = 0;
    }

    pub fn iter(&self) -> Iter<'_, K, V> {
        Iter {
            inner: self.slots.iter(),
        }
    }

    fn slots_for(entries: usize) -> usize {
        let minimum = entries
            .checked_mul(4)
            .and_then(|n| n.checked_add(2))
            .map(|n| n / 3)
            .unwrap_or(usize::MAX);
        minimum.max(8).next_power_of_two()
    }

    fn reserve_for(&mut self, additional: usize) {
        let required = self
            .len
            .checked_add(additional)
            .expect("HashMap capacity overflow");
        if required <= self.capacity() && self.deleted <= self.slots.len() / 4 {
            return;
        }
        let size = Self::slots_for(required);
        self.resize(size);
    }

    fn resize(&mut self, size: usize) {
        let mut slots = Vec::with_capacity(size);
        slots.resize_with(size, || Slot::Empty);
        let old = core::mem::replace(&mut self.slots, slots);
        for slot in old {
            if let Slot::Full(hash, key, value) = slot {
                let mut index = hash as usize & (size - 1);
                while !matches!(self.slots[index], Slot::Empty) {
                    index = (index + 1) & (size - 1);
                }
                self.slots[index] = Slot::Full(hash, key, value);
            }
        }
        self.deleted = 0;
    }
}

impl<K: Hash + Eq, V> HashMap<K, V> {
    fn hash<Q: Hash + ?Sized>(key: &Q) -> u64 {
        let mut hasher = FnvHasher::default();
        key.hash(&mut hasher);
        hasher.finish()
    }

    fn find<Q>(&self, hash: u64, key: &Q) -> Option<usize>
    where
        K: Borrow<Q>,
        Q: Eq + ?Sized,
    {
        if self.slots.is_empty() {
            return None;
        }
        let mask = self.slots.len() - 1;
        let mut index = hash as usize & mask;
        for _ in 0..self.slots.len() {
            match &self.slots[index] {
                Slot::Empty => return None,
                Slot::Full(stored_hash, stored_key, _)
                    if *stored_hash == hash && stored_key.borrow() == key =>
                {
                    return Some(index);
                }
                _ => index = (index + 1) & mask,
            }
        }
        None
    }

    pub fn insert(&mut self, key: K, value: V) -> Option<V> {
        let hash = Self::hash(&key);
        if let Some(index) = self.find(hash, &key) {
            if let Slot::Full(_, _, old_value) = &mut self.slots[index] {
                return Some(core::mem::replace(old_value, value));
            }
        }
        self.reserve_for(1);
        let mask = self.slots.len() - 1;
        let mut index = hash as usize & mask;
        while matches!(self.slots[index], Slot::Full(..)) {
            index = (index + 1) & mask;
        }
        if matches!(self.slots[index], Slot::Deleted) {
            self.deleted -= 1;
        }
        self.slots[index] = Slot::Full(hash, key, value);
        self.len += 1;
        None
    }

    pub fn get<Q>(&self, key: &Q) -> Option<&V>
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        let index = self.find(Self::hash(key), key)?;
        match &self.slots[index] {
            Slot::Full(_, _, value) => Some(value),
            _ => None,
        }
    }

    pub fn contains_key<Q>(&self, key: &Q) -> bool
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        self.get(key).is_some()
    }

    pub fn remove<Q>(&mut self, key: &Q) -> Option<V>
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        let index = self.find(Self::hash(key), key)?;
        let old = core::mem::replace(&mut self.slots[index], Slot::Deleted);
        self.len -= 1;
        self.deleted += 1;
        match old {
            Slot::Full(_, _, value) => Some(value),
            _ => None,
        }
    }
}

impl<K, V> Default for HashMap<K, V> {
    fn default() -> Self {
        Self::new()
    }
}

impl<'a, K, V> IntoIterator for &'a HashMap<K, V> {
    type Item = (&'a K, &'a V);
    type IntoIter = Iter<'a, K, V>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

/// Iterator over immutable key-value pairs.
pub struct Iter<'a, K, V> {
    inner: core::slice::Iter<'a, Slot<K, V>>,
}

impl<'a, K, V> Iterator for Iter<'a, K, V> {
    type Item = (&'a K, &'a V);

    fn next(&mut self) -> Option<Self::Item> {
        for slot in self.inner.by_ref() {
            if let Slot::Full(_, key, value) = slot {
                return Some((key, value));
            }
        }
        None
    }
}
