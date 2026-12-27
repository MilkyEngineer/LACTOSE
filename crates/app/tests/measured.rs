//! What `cargo xtask measure` and the measurements of this package agree on: a short run's
//! mark, a figure's line and the frame workers a measurement runs; and the pack and the store of
//! one that streams. A module of each test target that holds a measurement.

use std::path::PathBuf;
use std::sync::Arc;

use lactose_app::CookedWorld;
use lactose_asset::{PackBuilder, Storage, Store};
use lactose_asset_api::{
    AssetCatalog, AssetId, AssetResidency, Budgets, CookedAsset, ErasedLoader, LoadPriority,
    Readiness,
};
use lactose_bundle::RegionLayout;
use lactose_io::{Io, IoConfig};
use lactose_task::{Executor, Platform, StdPlatform};

/// Whether `cargo xtask measure --short` runs the test: fewer repetitions, the same figures.
pub(crate) fn short() -> bool {
    std::env::var_os("LACTOSE_MEASURE_SHORT").is_some()
}

/// One figure for `cargo xtask measure`, which reads the lines that start `measure: `.
pub(crate) fn figure(name: &str, value: impl std::fmt::Display) {
    println!("measure: {name} {value}");
}

/// The variable that sets N in place of the topology's, as `cargo xtask measure` passes it.
const WORKERS_VAR: &str = "LACTOSE_MEASURE_WORKERS";

/// N of plan decision 5.1, by the rule of the plan's section 4: the performance cores the
/// platform reports or, on a part that reports no core types (efficiency zero), its
/// physical cores, which `CoreTopology::homogeneous` stores as one more than its
/// `performance`; at most eight. [`WORKERS_VAR`] overrides it, a whole number above zero;
/// empty, it is unset, as `cargo xtask measure` reads it. `lactose-sim`'s cost test has a copy
/// of this rule, and the two must match.
pub(crate) fn measured_workers() -> u32 {
    if let Some(value) = std::env::var_os(WORKERS_VAR).filter(|value| !value.is_empty()) {
        let value = value.to_string_lossy();
        return value
            .parse::<u32>()
            .ok()
            .filter(|&n| n > 0)
            .unwrap_or_else(|| panic!("{WORKERS_VAR} is `{value}`, not a count above zero"));
    }
    let topology = StdPlatform.topology();
    let cores =
        if topology.efficiency == 0 { topology.performance + 1 } else { topology.performance };
    cores.min(8)
}

/// The directory of one test's pack, removed when dropped, so by a test that panics as well.
struct PackDir(PathBuf);

impl Drop for PackDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A store over one pack, with its layout loaded.
pub(crate) struct Mounted {
    pub(crate) store: Arc<Store>,
    pub(crate) cooked: CookedWorld,
    _io: Io,
    /// Last, so that what reads the pack is dropped before it is removed.
    _dir: PackDir,
}

/// Mounts a pack of `assets`, a [`RegionLayout`] among them, in a store built with `loaders`
/// on `executor`. The pack's directory is `name` with this process's number, under the target
/// directory's own for tests.
pub(crate) fn mounted(
    executor: &Executor,
    name: &str,
    assets: &[(AssetId, CookedAsset)],
    loaders: Vec<ErasedLoader>,
) -> Mounted {
    let mut pack = PackBuilder::new();
    for (id, cooked) in assets {
        pack.add(*id, cooked, Storage::Raw).unwrap();
    }
    let pack = pack.finish().unwrap();
    let platform = executor.platform().as_ref();
    let io = Io::start(platform, IoConfig::for_platform(platform)).unwrap();
    let dir = PackDir(
        PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}-{}", std::process::id())),
    );
    executor.block_on(io.create_dir_all(dir.0.clone())).unwrap();
    let path = dir.0.join("content.pack");
    executor.block_on(io.replace(path.clone(), pack)).unwrap();
    let store = Arc::new(Store::new(executor.clone(), io.clone(), loaders).unwrap());
    store.set_budgets(Budgets::STREAMED);
    executor.block_on(store.mount(path)).unwrap();
    store.request_newest(RegionLayout::ID, LoadPriority(255));
    executor.block_on(store.settled());
    let Readiness::Ready(layout) = store.newest(RegionLayout::ID) else {
        panic!("the layout is published");
    };
    let layout = layout.downcast::<RegionLayout>().unwrap();
    let cooked = CookedWorld { store: Arc::clone(&store) as Arc<dyn AssetResidency>, layout };
    Mounted { store, cooked, _io: io, _dir: dir }
}
