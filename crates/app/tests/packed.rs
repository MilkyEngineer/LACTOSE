//! A cooked world for the tests that step a world over content rather than over frames
//! that carry their own bundles: the regions' baselines and a layout, cooked into a pack, mounted
//! in a `lactose-asset` store whose index is fixed before anything is asked of it. The
//! store also answers a test's own version 1 of any asset, so a table a frame or a message
//! names, written as before the store, pins from it as from the frames' stand-in store.
//! Included by the `integration` and the `proof` binaries.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use lactose_app::{CookedWorld, Workers, simulation_loaders, start_executor};
use lactose_asset::{PackBuilder, RegionBaseline, Storage, Store};
use lactose_asset_api::{
    AssetCatalog, AssetId, AssetResidency, AssetSet, AssetVersion, Budgets, HoldId, LoadPriority,
    PinnedTable, PublishedAssets, Readiness, ResidencyStats, UntypedHandle, VersionTable,
};
use lactose_bundle::{Baseline, LayoutEntry, RegionLayout};
use lactose_core::Result;
use lactose_io::{Io, IoConfig};
use lactose_task::Executor;

/// The cooked world, and the store's executor and IO pool, which outlive it.
pub struct Packed {
    pub cooked: CookedWorld,
    _store: (Executor, Io),
}

/// The packs built in this process, to name each one.
static PACKS: AtomicU32 = AtomicU32::new(0);

/// A cooked world whose layout places each `(region, x, y, baseline)` at its cell, seeded
/// with the region's ID, over its baseline; `ready` answers a lookup of version 1.
pub fn packed<'a>(
    cells: impl IntoIterator<Item = (u64, i32, i32, &'a Baseline)>,
    ready: fn(AssetId, AssetVersion) -> UntypedHandle,
) -> Packed {
    let mut pack = PackBuilder::new();
    let mut entries = Vec::new();
    let mut baselines = Vec::new();
    for (region, x, y, baseline) in cells {
        // Regions with one baseline name one asset, added again at the same version.
        let (id, cooked) = RegionBaseline::cook(baseline);
        pack.add(id, &cooked, Storage::Raw).expect("added");
        baselines.push(id);
        let baseline = baseline.content_hash();
        entries.push(LayoutEntry { region, x, y, seed: region, baseline });
    }
    let layout = RegionLayout::from_entries(entries).expect("a layout");
    let (id, cooked) = layout.cook();
    pack.add(id, &cooked, Storage::Raw).expect("added");
    let pack = pack.finish().expect("the pack");

    let executor =
        start_executor(Workers { frame_workers: Some(1), ..Workers::default() }).expect("executor");
    let platform = executor.platform().as_ref();
    let io = Io::start(platform, IoConfig::for_platform(platform)).expect("the IO pool");
    // A test is a process of its own under nextest, and two processes never replace into
    // one directory (`Io::replace`).
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("packed")
        .join(std::process::id().to_string());
    executor.block_on(io.create_dir_all(dir.clone())).expect("the directory");
    let path = dir.join(format!("{}.pack", PACKS.fetch_add(1, Ordering::Relaxed)));
    executor.block_on(io.replace(path.clone(), pack)).expect("the pack is written");
    let store = Store::new(executor.clone(), io.clone(), simulation_loaders()).expect("the store");
    executor.block_on(store.mount(path)).expect("the mount");
    // The baselines too, so that a client's fold finds each one at its first lookup, as
    // the frames' stand-in content answered it before the store.
    for id in baselines.into_iter().chain([RegionLayout::ID]) {
        store.request_newest(id, LoadPriority(u8::MAX));
    }
    executor.block_on(store.settled());
    let Readiness::Ready(layout) = store.newest(RegionLayout::ID) else {
        panic!("the layout is published");
    };
    let layout = layout.downcast::<RegionLayout>().expect("a layout");
    let store = Arc::new(Published { inner: store, ready });
    Packed { cooked: CookedWorld { store, layout }, _store: (executor, io) }
}

/// The pack's store, which also answers version 1 of any asset through `ready`.
struct Published {
    inner: Store,
    ready: fn(AssetId, AssetVersion) -> UntypedHandle,
}

fn one() -> AssetVersion {
    AssetVersion::from_bits(1).expect("non-zero")
}

impl PublishedAssets for Published {
    fn request(&self, id: AssetId, version: AssetVersion, priority: LoadPriority) {
        if version != one() {
            self.inner.request(id, version, priority);
        }
    }

    fn get(&self, id: AssetId, version: AssetVersion) -> Readiness<UntypedHandle> {
        if version == one() {
            Readiness::Ready((self.ready)(id, version))
        } else {
            self.inner.get(id, version)
        }
    }
}

impl AssetCatalog for Published {
    fn request_newest(&self, id: AssetId, priority: LoadPriority) {
        self.inner.request_newest(id, priority);
    }

    fn newest(&self, id: AssetId) -> Readiness<UntypedHandle> {
        self.inner.newest(id)
    }

    fn resolve(&self, set: &AssetSet) -> Readiness<VersionTable> {
        self.inner.resolve(set)
    }

    fn generation(&self) -> u64 {
        self.inner.generation()
    }
}

impl AssetResidency for Published {
    fn hold(&self, set: &AssetSet, priority: LoadPriority) -> HoldId {
        self.inner.hold(set, priority)
    }

    fn hold_table(&self, table: &VersionTable, priority: LoadPriority) -> HoldId {
        self.inner.hold_table(table, priority)
    }

    fn pinned(&self, hold: HoldId) -> Option<Readiness<PinnedTable>> {
        self.inner.pinned(hold)
    }

    fn release(&self, hold: HoldId) -> Result<()> {
        self.inner.release(hold)
    }

    fn unload(&self, id: AssetId, version: AssetVersion) {
        self.inner.unload(id, version);
    }

    fn set_budgets(&self, budgets: Budgets) {
        self.inner.set_budgets(budgets);
    }

    fn stats(&self) -> ResidencyStats {
        self.inner.stats()
    }
}
