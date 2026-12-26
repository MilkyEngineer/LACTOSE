//! What lookups read, off the store's lock (`README.md`, "Lookups off the store's lock"):
//! the published versions with their handles, each asset's current version, the recorded
//! failures, the live holds' sets and tables, the generation and the residency reading, as
//! one value.
//!
//! A step builds the next value under the store's lock and puts it into the first slot and
//! then the second before it releases that lock; a lookup tries a read of the first slot,
//! then the second, and again, and reads the value through the read guard it got. A writer
//! marks the slot it wants before it waits for the slot's write lock, and a lookup passes a
//! marked slot as it passes one whose lock it cannot take. So a lookup never waits for a
//! step, and a writer waits at a slot only for the reads under way there when it marked
//! it and for a read that loaded the mark just before it was set: at most one answer on
//! each thread that reads, however the lock orders readers and writers. The values a step
//! takes out of the slots are dropped in its effects.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, PoisonError, RwLock, TryLockError};
use std::time::Duration;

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

/// What a hold is on, for as long as it is live. The step that takes the hold and the
/// published value share the one copy.
#[derive(Clone)]
pub(crate) enum Held {
    Set(Arc<AssetSet>),
    Table(Arc<VersionTable>),
}

/// A live hold as `pinned` reads it. A step changes it in place where no published value
/// shares it, and otherwise copies the two pointers and the count.
#[derive(Clone)]
pub(crate) struct LiveHold {
    pub(crate) on: Held,
    /// The loads in flight that are the hold's own (`lactose-asset-api`'s `README.md`,
    /// "Residency", *A hold's own loads* and *A hold on a table*): each version's bits by
    /// its asset's, there being at most one own load of an asset, the load of the version
    /// the index names for a hold on a set and of the version the table names for one on a
    /// table.
    pub(crate) own: SharedMap<u64>,
    /// How many loads `own` holds.
    pub(crate) owns: usize,
}

/// The value lookups read. A clone shares everything with the original; the store changes
/// its own copy, which copies only the paths a step changes.
#[derive(Clone, Default)]
pub(crate) struct Published {
    pub(crate) assets: SharedMap<Arc<AssetEntry>>,
    /// Each live hold, by the hold's bits.
    pub(crate) holds: SharedMap<Arc<LiveHold>>,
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

    /// `resolve`: the members first, then what the set reaches (`lactose-asset-api`'s
    /// `README.md`, "Residency", *What a set reaches*).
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
        let (table, lacked) = self.reach(set);
        if lacked.is_empty() {
            return Readiness::Ready(table);
        }
        // A version made current again after a dependency of it was unloaded is current
        // without it: the lowest lacked dependency that has failed is the answer.
        for id in lacked {
            if let Readiness::Failed(failure) = self.newest(id) {
                return Readiness::Failed(failure);
            }
        }
        Readiness::Pending
    }

    /// What `set` reaches through current versions: the current version of each asset it
    /// reaches that has one, and the assets it lacks.
    pub(crate) fn reach(&self, set: &AssetSet) -> (VersionTable, BTreeSet<AssetId>) {
        let mut table = VersionTable::new();
        let mut lacked = BTreeSet::new();
        let mut walk: Vec<AssetId> = set.iter().collect();
        while let Some(id) = walk.pop() {
            if table.get(id).is_some() || lacked.contains(&id) {
                continue;
            }
            let Some(current) = self.current(id) else {
                lacked.insert(id);
                continue;
            };
            table.set(id, current);
            match self.answer((id, current.to_bits())) {
                Some(Answer::Published { dependencies, .. }) => walk.extend(dependencies.iter()),
                _ => unreachable!("a current version is resident"),
            }
        }
        (table, lacked)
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

    /// `pinned`: of a hold on a set `resolve` then `pin`, and `Pending` in place of `Failed`
    /// while a load of the hold's own is in flight for an asset the set lacks; of a hold on
    /// a table `pin`, and `Pending` in place of `Failed` while any load of its own is in
    /// flight.
    pub(crate) fn pinned(&self, hold: HoldId) -> Option<Readiness<PinnedTable>> {
        let held = self.holds.get(hold.to_bits())?;
        let set = match &held.on {
            Held::Set(set) => set,
            Held::Table(table) => {
                return Some(match self.pin(table) {
                    Readiness::Failed(_) if held.owns > 0 => Readiness::Pending,
                    answer => answer,
                });
            }
        };
        let answer = match self.resolve(set) {
            Readiness::Ready(table) => self.pin(&table),
            Readiness::Pending => Readiness::Pending,
            Readiness::Failed(failure) => Readiness::Failed(failure),
        };
        if matches!(answer, Readiness::Failed(_)) && held.owns > 0 {
            let (_, lacked) = self.reach(set);
            if lacked.iter().any(|id| held.own.get(id.to_bits()).is_some()) {
                return Some(Readiness::Pending);
            }
        }
        Some(answer)
    }
}

/// One slot: the value, and whether a writer wants it.
struct Slot {
    value: RwLock<Arc<Published>>,
    /// Set by a writer before it waits for the write lock and cleared once it holds it;
    /// a lookup that sees it set reads the other slot. `Relaxed` both ways: it carries no
    /// data, and what a lookup reads is ordered by the lock alone. Seen late, it costs the
    /// writer one more read to wait for; seen set after it was cleared, it sends a lookup
    /// to the other slot, which holds a whole value no older than one the thread read
    /// before (the clear comes before the write lock is let go, and so before any read of
    /// the new value).
    wanted: AtomicBool,
}

impl Slot {
    fn new(value: Arc<Published>) -> Self {
        Self { value: RwLock::new(value), wanted: AtomicBool::new(false) }
    }
}

/// The two slots lookups read from.
pub(crate) struct Slots {
    slots: [Slot; 2],
    #[cfg(feature = "test-hooks")]
    pub(crate) hooks: crate::hooks::Hooks,
}

impl Default for Slots {
    fn default() -> Self {
        let empty = Arc::new(Published::default());
        Self {
            slots: [Slot::new(Arc::clone(&empty)), Slot::new(empty)],
            #[cfg(feature = "test-hooks")]
            hooks: crate::hooks::Hooks::default(),
        }
    }
}

impl Slots {
    /// A lookup: `read` of the value in the first slot no writer wants and whose read lock
    /// is free, trying the two in turn. Only a slot a writer wants, holds or waits for is
    /// passed over; a poisoned one is read, since a step's value is whole before it is put
    /// into a slot.
    pub(crate) fn read<R>(&self, read: impl FnOnce(&Published) -> R) -> R {
        loop {
            for slot in &self.slots {
                if slot.wanted.load(Ordering::Relaxed) {
                    continue;
                }
                let guard = match slot.value.try_read() {
                    Ok(guard) => guard,
                    Err(TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
                    Err(TryLockError::WouldBlock) => continue,
                };
                #[cfg(feature = "test-hooks")]
                self.hooks.lookup(&slot.value);
                return read(&guard);
            }
            // Both slots were taken: a writer is between them. Let it run.
            std::thread::yield_now();
        }
    }

    /// Under the store's lock: puts `next` into the first slot and then the second, and
    /// hands back the two values it took out, to be dropped after every lock is let go.
    pub(crate) fn publish(&self, next: Arc<Published>) -> [Arc<Published>; 2] {
        let replaced = [0, 1].map(|number| self.replace(number, &next));
        #[cfg(feature = "test-hooks")]
        if self.hooks.timing() {
            self.hooks.waited(replaced.each_ref().map(|(_, waited)| *waited));
        }
        replaced.map(|(old, _)| old)
    }

    /// Puts `next` into slot `number` and hands back what it held, with how long its write
    /// lock took to take when a test times the writer.
    fn replace(&self, number: usize, next: &Arc<Published>) -> (Arc<Published>, Duration) {
        let slot = &self.slots[number];
        #[cfg(feature = "test-hooks")]
        let arrived = self.hooks.timing().then(std::time::Instant::now);
        slot.wanted.store(true, Ordering::Relaxed);
        let mut value = slot.value.write().unwrap_or_else(PoisonError::into_inner);
        slot.wanted.store(false, Ordering::Relaxed);
        #[cfg(feature = "test-hooks")]
        let waited = arrived.map_or(Duration::ZERO, |arrived| arrived.elapsed());
        #[cfg(not(feature = "test-hooks"))]
        let waited = Duration::ZERO;
        #[cfg(feature = "test-hooks")]
        self.hooks.step(if number == 0 {
            crate::hooks::StepPoint::FirstSlot
        } else {
            crate::hooks::StepPoint::SecondSlot
        });
        (std::mem::replace(&mut *value, Arc::clone(next)), waited)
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
            let mut first = slots.slots[0].value.write().unwrap();
            *first = value(2);
            assert_eq!(slots.read(|published| published.generation), 1, "the second slot's");
        }
        assert_eq!(slots.read(|published| published.generation), 2, "the first slot's");
        let poisoned = std::thread::scope(|scope| {
            scope
                .spawn(|| {
                    let _first = slots.slots[0].value.write().unwrap();
                    panic!("a writer that panics holding the first slot");
                })
                .join()
        });
        assert!(poisoned.is_err() && slots.slots[0].value.is_poisoned());
        assert_eq!(slots.read(|published| published.generation), 2, "read through the poison");
    }

    /// A lookup passes a slot a writer wants, though its lock is free. A writer that waits
    /// for a slot's write lock behind a read marks the slot, and a lookup that comes
    /// meanwhile reads the other at once, whether or not the lock would let it in beside
    /// the read under way; the writer waits for that one read, and clears the mark once it
    /// holds the lock. Under Miri with `-Zmiri-many-seeds=0..4`.
    #[test]
    fn a_lookup_passes_a_slot_a_writer_wants() {
        const TRIES: u32 = 100_000;
        let slots = Slots::default();
        slots.publish(value(1));
        *slots.slots[0].value.write().unwrap() = value(3);
        slots.slots[0].wanted.store(true, Ordering::Relaxed);
        assert_eq!(slots.read(|published| published.generation), 1, "the marked slot is passed");
        slots.slots[0].wanted.store(false, Ordering::Relaxed);
        assert_eq!(slots.read(|published| published.generation), 3, "and read once unmarked");

        let read = slots.slots[0].value.read().unwrap();
        std::thread::scope(|scope| {
            let writer = scope.spawn(|| slots.publish(value(2)));
            let mut tries = 0;
            while !slots.slots[0].wanted.load(Ordering::Relaxed) {
                tries += 1;
                assert!(tries < TRIES, "the writer marks the slot it waits for");
                std::thread::yield_now();
            }
            for _ in 0..3 {
                let generation = slots.read(|published| published.generation);
                assert_eq!(generation, 1, "the second slot's, while the writer waits at the first");
            }
            assert!(!writer.is_finished(), "the writer waits for the read under way");
            drop(read);
            let [first, second] = writer.join().unwrap();
            assert_eq!((first.generation, second.generation), (3, 1));
        });
        assert!(!slots.slots.iter().any(|slot| slot.wanted.load(Ordering::Relaxed)));
        assert_eq!(slots.read(|published| published.generation), 2);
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
