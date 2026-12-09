//! What lookups read, off the store's lock (`README.md`, "Lookups off the store's lock"):
//! the published versions with their handles, each asset's current version, the recorded
//! failures, the live holds' sets, the generation and the residency reading, as one value.
//!
//! A step builds the next value under the store's lock and puts it into the first slot and
//! then the second before it releases that lock; a lookup tries a read of the first slot,
//! then the second, and again, and reads the value through the read guard it got. So a
//! lookup never waits for a step, and a writer waits at a slot only for the reads under way
//! there. The values a step takes out of the slots are dropped in its effects.

use std::collections::BTreeMap;
use std::sync::{Arc, PoisonError, RwLock, TryLockError};

use lactose_asset_api::{
    AssetFailure, AssetId, AssetSet, AssetVersion, HoldId, PinnedTable, Readiness, ResidencyStats,
    UntypedHandle, VersionTable,
};
use lactose_core::ErrorKind;

use crate::map::SharedMap;
use crate::state::{Cause, Key};

/// What `get` answers for one version that has an answer.
#[derive(Clone)]
pub(crate) enum Answer {
    /// Resident: published, and kept.
    Published { handle: UntypedHandle, dependencies: Arc<[AssetId]>, size: u64 },
    /// The failure of its last load, with why, for the rules of a mount.
    Failed { failure: AssetFailure, cause: Cause },
}

/// Everything published of one asset.
#[derive(Clone, Default)]
pub(crate) struct AssetEntry {
    pub(crate) current: Option<AssetVersion>,
    /// What `newest` answers while the asset has no current version.
    pub(crate) newest_failure: Option<AssetFailure>,
    pub(crate) versions: BTreeMap<u64, Answer>,
}

/// The value lookups read. A clone shares everything with the original; the store changes
/// its own copy, which copies only the paths a step changes.
#[derive(Clone, Default)]
pub(crate) struct Published {
    pub(crate) assets: SharedMap<Arc<AssetEntry>>,
    /// The set of each live hold, by the hold's bits.
    pub(crate) holds: SharedMap<Arc<AssetSet>>,
    pub(crate) generation: u64,
    pub(crate) stats: ResidencyStats,
}

/// The failure of `AssetId::NONE`, which names no asset.
pub(crate) fn no_asset() -> AssetFailure {
    AssetFailure { id: AssetId::NONE, version: None, kind: ErrorKind::NotFound }
}

impl Published {
    pub(crate) fn entry(&self, id: AssetId) -> Option<&AssetEntry> {
        self.assets.get(id.to_bits()).map(|entry| &**entry)
    }

    pub(crate) fn answer(&self, key: Key) -> Option<&Answer> {
        self.entry(key.0)?.versions.get(&key.1)
    }

    pub(crate) fn current(&self, id: AssetId) -> Option<AssetVersion> {
        self.entry(id)?.current
    }

    /// The dependencies and size of a resident version.
    pub(crate) fn resident(&self, key: Key) -> Option<(&Arc<[AssetId]>, u64)> {
        match self.answer(key)? {
            Answer::Published { dependencies, size, .. } => Some((dependencies, *size)),
            Answer::Failed { .. } => None,
        }
    }

    pub(crate) fn get(&self, id: AssetId, version: AssetVersion) -> Readiness<UntypedHandle> {
        if id.is_none() {
            return Readiness::Failed(no_asset());
        }
        match self.answer((id, version.to_bits())) {
            Some(Answer::Published { handle, .. }) => Readiness::Ready(handle.clone()),
            Some(Answer::Failed { failure, .. }) => Readiness::Failed(*failure),
            None => Readiness::Pending,
        }
    }

    pub(crate) fn newest(&self, id: AssetId) -> Readiness<UntypedHandle> {
        if id.is_none() {
            return Readiness::Failed(no_asset());
        }
        let Some(entry) = self.entry(id) else { return Readiness::Pending };
        if let Some(current) = entry.current {
            match entry.versions.get(&current.to_bits()) {
                Some(Answer::Published { handle, .. }) => return Readiness::Ready(handle.clone()),
                _ => unreachable!("a current version is resident"),
            }
        }
        match entry.newest_failure {
            Some(failure) => Readiness::Failed(failure),
            None => Readiness::Pending,
        }
    }

    pub(crate) fn resolve(&self, set: &AssetSet) -> Readiness<VersionTable> {
        let mut pending = false;
        for id in set.iter() {
            match self.newest(id) {
                Readiness::Ready(_) => {}
                Readiness::Pending => pending = true,
                Readiness::Failed(failure) => return Readiness::Failed(failure),
            }
        }
        if pending {
            return Readiness::Pending;
        }
        let mut table = VersionTable::new();
        let mut walk: Vec<AssetId> = set.iter().collect();
        while let Some(id) = walk.pop() {
            if table.get(id).is_some() {
                continue;
            }
            // A current version's dependencies are current, but for a version made current
            // again after one of them was unloaded: until they load again the table waits.
            let Some(current) = self.current(id) else { return Readiness::Pending };
            table.set(id, current);
            match self.answer((id, current.to_bits())) {
                Some(Answer::Published { dependencies, .. }) => walk.extend(dependencies.iter()),
                _ => unreachable!("a current version is resident"),
            }
        }
        Readiness::Ready(table)
    }

    /// `PinnedTable::pin`'s answer, from this one value.
    pub(crate) fn pin(&self, table: &VersionTable) -> Readiness<PinnedTable> {
        let mut handles = Vec::with_capacity(table.len());
        let mut pending = false;
        for (id, version) in table.iter() {
            match self.get(id, version) {
                Readiness::Ready(handle) => handles.push(handle),
                Readiness::Pending => pending = true,
                Readiness::Failed(failure) => return Readiness::Failed(failure),
            }
        }
        if pending {
            return Readiness::Pending;
        }
        let pinned = PinnedTable::from_handles(table.clone(), handles);
        Readiness::Ready(pinned.expect("one handle per entry, in the table's order"))
    }

    pub(crate) fn pinned(&self, hold: HoldId) -> Option<Readiness<PinnedTable>> {
        let set = self.holds.get(hold.to_bits())?;
        Some(match self.resolve(set) {
            Readiness::Ready(table) => self.pin(&table),
            Readiness::Pending => Readiness::Pending,
            Readiness::Failed(failure) => Readiness::Failed(failure),
        })
    }
}

/// The two slots lookups read from.
pub(crate) struct Slots {
    slots: [RwLock<Arc<Published>>; 2],
    #[cfg(feature = "lookup-pause")]
    pub(crate) pauses: crate::pause::Pauses,
}

impl Default for Slots {
    fn default() -> Self {
        let empty = Arc::new(Published::default());
        Self {
            slots: [RwLock::new(Arc::clone(&empty)), RwLock::new(empty)],
            #[cfg(feature = "lookup-pause")]
            pauses: crate::pause::Pauses::default(),
        }
    }
}

impl Slots {
    /// A lookup: `read` of the value in the first slot whose read lock is free, trying the
    /// two in turn. Only a slot a writer holds or waits for is passed over; a poisoned one
    /// is read, since a step's value is whole before it is put into a slot.
    pub(crate) fn read<R>(&self, read: impl FnOnce(&Published) -> R) -> R {
        loop {
            for slot in &self.slots {
                let guard = match slot.try_read() {
                    Ok(guard) => guard,
                    Err(TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
                    Err(TryLockError::WouldBlock) => continue,
                };
                #[cfg(feature = "lookup-pause")]
                self.pauses.lookup(slot);
                return read(&guard);
            }
            // Both slots were taken: a writer is between them. Let it run.
            std::thread::yield_now();
        }
    }

    /// Under the store's lock: puts `next` into the first slot and then the second, and
    /// hands back the two values it took out, to be dropped after every lock is let go.
    pub(crate) fn publish(&self, next: Arc<Published>) -> [Arc<Published>; 2] {
        let replace = |number: usize| {
            let mut slot = self.slots[number].write().unwrap_or_else(PoisonError::into_inner);
            #[cfg(feature = "lookup-pause")]
            self.pauses.step(if number == 0 {
                crate::pause::StepPoint::FirstSlot
            } else {
                crate::pause::StepPoint::SecondSlot
            });
            std::mem::replace(&mut *slot, Arc::clone(&next))
        };
        [replace(0), replace(1)]
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use super::{Published, Slots};

    fn value(generation: u64) -> Arc<Published> {
        Arc::new(Published { generation, ..Published::default() })
    }

    /// A lookup passes over a slot whose write lock is held, and reads a poisoned one.
    #[test]
    fn a_read_passes_a_held_slot_and_reads_a_poisoned_one() {
        let slots = Slots::default();
        slots.publish(value(1));
        {
            let mut first = slots.slots[0].write().unwrap();
            *first = value(2);
            assert_eq!(slots.read(|published| published.generation), 1, "the second slot's");
        }
        assert_eq!(slots.read(|published| published.generation), 2, "the first slot's");
        let poisoned = std::thread::scope(|scope| {
            scope
                .spawn(|| {
                    let _first = slots.slots[0].write().unwrap();
                    panic!("a writer that panics holding the first slot");
                })
                .join()
        });
        assert!(poisoned.is_err() && slots.slots[0].is_poisoned());
        assert_eq!(slots.read(|published| published.generation), 2, "read through the poison");
    }

    /// Readers on other threads never see the values out of the order they were
    /// published in, and `publish` hands back what each slot held.
    #[test]
    fn readers_see_the_values_in_the_order_published() {
        const VALUES: u64 = if cfg!(miri) { 40 } else { 2_000 };
        let slots = Slots::default();
        let stop = AtomicBool::new(false);
        std::thread::scope(|scope| {
            let readers: Vec<_> = (0..2)
                .map(|_| {
                    scope.spawn(|| {
                        let mut last = 0;
                        while !stop.load(Ordering::Relaxed) {
                            let now = slots.read(|published| published.generation);
                            assert!(now >= last, "{now} read after {last}");
                            last = now;
                        }
                        last
                    })
                })
                .collect();
            for generation in 1..=VALUES {
                let [first, second] = slots.publish(value(generation));
                assert_eq!([first.generation, second.generation], [generation - 1; 2]);
            }
            stop.store(true, Ordering::Relaxed);
            for reader in readers {
                assert!(reader.join().unwrap() <= VALUES);
            }
        });
        assert_eq!(slots.read(|published| published.generation), VALUES);
    }
}
