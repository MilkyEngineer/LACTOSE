//! A persistent map from `u64` to values: a clone costs one reference count, and a change
//! copies the path to its key and shares the rest with every earlier clone.
//!
//! It is what the published state is made of (`README.md`, "Lookups off the store's
//! lock"): a step changes the store's own copy, and the copy it publishes shares with the
//! one before it everything the step left alone, so a step's cost follows what it changes
//! and not what the store holds. The keys are asset IDs and hold names, whose bits are
//! spread by a hash already; a key's bits pick its path four at a time, so no path is
//! longer than sixteen nodes and two keys never share a leaf.

use std::sync::Arc;

const BITS: u32 = 4;
const WIDTH: usize = 1 << BITS;

enum Slot<V> {
    Empty,
    Leaf(u64, V),
    Node(Arc<Node<V>>),
}

impl<V: Clone> Clone for Slot<V> {
    fn clone(&self) -> Self {
        match self {
            Self::Empty => Self::Empty,
            Self::Leaf(key, value) => Self::Leaf(*key, value.clone()),
            Self::Node(node) => Self::Node(Arc::clone(node)),
        }
    }
}

struct Node<V> {
    slots: [Slot<V>; WIDTH],
}

impl<V: Clone> Clone for Node<V> {
    fn clone(&self) -> Self {
        Self { slots: self.slots.clone() }
    }
}

impl<V> Node<V> {
    fn empty() -> Self {
        Self { slots: std::array::from_fn(|_| Slot::Empty) }
    }
}

/// The slot `key` takes in a node `depth` levels down.
fn index(key: u64, depth: u32) -> usize {
    ((key >> (depth * BITS)) & (WIDTH as u64 - 1)) as usize
}

pub(crate) struct SharedMap<V> {
    root: Arc<Node<V>>,
}

impl<V> Clone for SharedMap<V> {
    fn clone(&self) -> Self {
        Self { root: Arc::clone(&self.root) }
    }
}

impl<V> Default for SharedMap<V> {
    fn default() -> Self {
        Self { root: Arc::new(Node::empty()) }
    }
}

impl<V: Clone> SharedMap<V> {
    pub(crate) fn get(&self, key: u64) -> Option<&V> {
        let mut node = &*self.root;
        let mut depth = 0;
        loop {
            match &node.slots[index(key, depth)] {
                Slot::Empty => return None,
                Slot::Leaf(at, value) => return (*at == key).then_some(value),
                Slot::Node(next) => node = next,
            }
            depth += 1;
        }
    }

    /// The value at `key`, to change in place: the path to it is copied where an earlier
    /// clone shares it.
    pub(crate) fn get_mut(&mut self, key: u64) -> Option<&mut V> {
        let mut node = Arc::make_mut(&mut self.root);
        let mut depth = 0;
        loop {
            match &mut node.slots[index(key, depth)] {
                Slot::Empty => return None,
                Slot::Leaf(at, value) => return (*at == key).then_some(value),
                Slot::Node(next) => node = Arc::make_mut(next),
            }
            depth += 1;
        }
    }

    /// Puts `value` at `key` and hands back the value it replaces, for the caller to drop
    /// where it may.
    pub(crate) fn insert(&mut self, key: u64, value: V) -> Option<V> {
        let mut node = Arc::make_mut(&mut self.root);
        let mut depth = 0;
        loop {
            let slot = &mut node.slots[index(key, depth)];
            match slot {
                Slot::Empty => {
                    *slot = Slot::Leaf(key, value);
                    return None;
                }
                Slot::Leaf(at, old) if *at == key => return Some(std::mem::replace(old, value)),
                Slot::Leaf(..) => {
                    // Two keys meet: the leaf moves one level down, beside the new key's
                    // path, which the next turn of the loop follows.
                    let Slot::Leaf(at, old) = std::mem::replace(slot, Slot::Empty) else {
                        unreachable!("matched a leaf")
                    };
                    let mut split = Node::empty();
                    split.slots[index(at, depth + 1)] = Slot::Leaf(at, old);
                    *slot = Slot::Node(Arc::new(split));
                }
                Slot::Node(_) => {}
            }
            let Slot::Node(next) = &mut node.slots[index(key, depth)] else {
                unreachable!("a node is in the slot")
            };
            node = Arc::make_mut(next);
            depth += 1;
        }
    }

    /// Takes the value at `key` out and hands it back, for the caller to drop where it may.
    pub(crate) fn remove(&mut self, key: u64) -> Option<V> {
        self.get(key)?;
        let mut node = Arc::make_mut(&mut self.root);
        let mut depth = 0;
        loop {
            let slot = &mut node.slots[index(key, depth)];
            match slot {
                Slot::Leaf(..) => {
                    let Slot::Leaf(_, value) = std::mem::replace(slot, Slot::Empty) else {
                        unreachable!("matched a leaf")
                    };
                    return Some(value);
                }
                Slot::Node(next) => node = Arc::make_mut(next),
                Slot::Empty => unreachable!("the key is present"),
            }
            depth += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::SharedMap;

    /// Keys that share long prefixes of their low bits, so that paths split deep.
    fn keys() -> Vec<u64> {
        let mut keys = Vec::new();
        for high in 0..40u64 {
            keys.push(high << 60 | 0x0123_4567);
            keys.push(high.wrapping_mul(0x9e37_79b9_7f4a_7c15));
            keys.push(high);
        }
        keys.push(u64::MAX);
        keys
    }

    #[test]
    fn the_map_agrees_with_a_btree_map_and_clones_keep_what_they_saw() {
        let mut map = SharedMap::default();
        let mut model = BTreeMap::new();
        let mut snapshots = Vec::new();
        for (turn, key) in keys().into_iter().enumerate() {
            assert_eq!(map.insert(key, turn), model.insert(key, turn));
            if turn % 7 == 0 {
                snapshots.push((map.clone(), model.clone()));
            }
        }
        for (turn, key) in keys().into_iter().enumerate().filter(|(turn, _)| turn % 3 == 0) {
            assert_eq!(map.remove(key), model.remove(&key));
            assert_eq!(map.remove(key), None);
            let Some(&next) = keys().get(turn + 1) else { continue };
            if let Some(value) = map.get_mut(next) {
                *value += 1000;
            }
            if let Some(value) = model.get_mut(&next) {
                *value += 1000;
            }
        }
        for key in keys() {
            assert_eq!(map.get(key), model.get(&key));
        }
        for (snapshot, model) in snapshots {
            for key in keys() {
                assert_eq!(snapshot.get(key), model.get(&key), "a clone is unchanged");
            }
        }
    }
}
