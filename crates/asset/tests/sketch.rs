//! Compile-only consumer sketches against the surface: what `app` writes to build the store
//! and hand it on, the bridge a milestone 1 binary puts behind `app`'s `Cooked` stand-in,
//! the driver that answers the region lifecycle at milestone 3 through the store's
//! residency (D173), what a boundary world reads, what a client or a replay asks for, what
//! the cooker writes, how a cooked pack reaches a running store and leaves it, and what
//! `persist` calls for a baseline. Type-checked and never run: the store's behaviour is
//! proved by the other tests of this directory, two tests pin the log target, the format
//! version and the baseline kind's key, three run the driver's poll against a store
//! reduced to what the poll relies on, and three run the driver's hold and release tasks
//! against it: a region's release while its hold is still being taken, a second hold
//! asked for while one is in flight, and a hold task that ended in a failure. A change
//! that breaks a sketch is a signature change to list.
//!
//! The driver sketched here is D173's, and D175 supersedes it: `lactose_app::Streamer`
//! gives a region to its world when the store has pinned its set, whether or not a
//! renderer has admitted it, keeps each loaded region's `PinnedTable`, and looks at a
//! hold again neither after a refused admission nor after a device loss
//! (`crates/app/README.md`, "Streaming"). The sketch stands as the proof that D173's
//! surface can be driven, not as the driver.

#![forbid(unsafe_code)]
#![allow(dead_code, unused_variables, missing_docs)]

use std::collections::BTreeMap;
use std::future::{Future, poll_fn};
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::task::{Context, Poll, Wake, Waker};
use std::time::{Duration, Instant};

use lactose_asset::{
    LOG_TARGET, Mount, PACK_FORMAT_VERSION, PackBuilder, RegionBaseline, RegionBaselineLoader,
    Storage, Store, pack_set,
};
use lactose_asset_api::{
    Asset, AssetCatalog, AssetFailure, AssetId, AssetKind, AssetRef, AssetResidency, AssetSet,
    AssetVersion, Budgets, CookedAsset, ErasedLoader, HoldId, IoBudget, LoadPriority, Loader,
    MemoryBudget, PinnedTable, Processor, PublishedAssets, Readiness, ResidencyStats,
    SimulationAsset, UntypedHandle, VersionTable,
};
use lactose_bundle::Baseline;
use lactose_core::{Error, ErrorKind, Result};
use lactose_ecs::{RegionId, RegionMode, World};
use lactose_io::Io;
use lactose_sim::{RegionBundle, TickInput};
use lactose_task::{Executor, Task, WorkerClass};
use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Level, Metadata, Subscriber};

// ---- 0. Two asset kinds, as the crates that own them define them ----

/// A kind the simulation reads: its loader is a pure decoder of its bytes.
struct SpawnTable {
    rolls: u32,
}

impl Asset for SpawnTable {
    const KIND: AssetKind = AssetKind::from_name("sketch.spawn_table");
    const FORMAT_VERSION: u32 = 1;
}

impl SimulationAsset for SpawnTable {}

struct SpawnTableLoader;

impl Loader for SpawnTableLoader {
    type Asset = SpawnTable;

    fn load(&self, bytes: &[u8], _dependencies: &[AssetId]) -> Result<SpawnTable> {
        let rolls: [u8; 4] = bytes
            .try_into()
            .map_err(|_| Error::new(ErrorKind::InvalidData, "a spawn table is four bytes"))?;
        Ok(SpawnTable { rolls: u32::from_le_bytes(rolls) })
    }
}

/// A presentation kind, which only code outside the boundary reads.
struct Mesh(Vec<u8>);

impl Asset for Mesh {
    const KIND: AssetKind = AssetKind::from_name("sketch.mesh");
    const FORMAT_VERSION: u32 = 1;
}

struct MeshLoader;

impl Loader for MeshLoader {
    type Asset = Mesh;

    fn load(&self, bytes: &[u8], _dependencies: &[AssetId]) -> Result<Mesh> {
        Ok(Mesh(bytes.to_vec()))
    }
}

struct MeshProcessor;

impl Processor for MeshProcessor {
    type Asset = Mesh;

    fn process(&self, source: &[u8]) -> Result<CookedAsset> {
        Ok(CookedAsset::new::<Mesh>(source.to_vec(), []))
    }
}

// ---- 1. app: the store, built once and handed on ----

/// One loader per asset kind, collected from the crates that define the kinds. The store
/// adds the region baseline's itself; a second loader for one kind is `InvalidData`.
fn app_start(executor: &Executor, io: &Io) -> Result<Store> {
    let loaders = [ErasedLoader::new(SpawnTableLoader), ErasedLoader::new(MeshLoader)];
    Store::new(executor.clone(), io.clone(), loaders)
}

/// The packs of a fresh process, oldest first: a later pack's version of an asset is the
/// newest. Awaited one after another, each from the calling thread.
fn app_mount(executor: &Executor, store: &Store, packs: &[PathBuf]) -> Result<()> {
    for pack in packs {
        executor.block_on(store.mount(pack))?;
    }
    Ok(())
}

/// The cooked pack set of a cooked directory, every member mounted or none run on: a
/// failure is the start-up's, naming the directory whose listing failed or the pack whose
/// mount failed, which the pool's and the store's errors do not.
fn app_mount_cooked(executor: &Executor, io: &Io, store: &Store, cooked: PathBuf) -> Result<()> {
    for pack in executor.block_on(pack_set(io, &cooked)).map_err(at(&cooked))? {
        executor.block_on(store.mount(&pack)).map_err(at(&pack))?;
    }
    Ok(())
}

/// `error` with `path` before its message, and kept as its source.
fn at(path: &Path) -> impl FnOnce(Error) -> Error + '_ {
    move |error| {
        Error::new(error.kind(), format!("{}: {}", path.display(), error.message()))
            .with_source(error)
    }
}

/// The same packs with every mount in flight at once: the place in the mount order is
/// taken by the call, so the packs name the same versions as when mounted in turn.
fn app_mount_at_once(
    executor: &Executor,
    store: &Store,
    packs: &[PathBuf],
) -> Vec<Task<Result<()>>> {
    packs.iter().map(|pack| executor.spawn(WorkerClass::Background, store.mount(pack))).collect()
}

/// The two `dyn` resources of `lactose-asset-api`: the catalogue for everything outside
/// the boundary, and from it the exact-version view a boundary world receives.
fn app_views(store: &Store) -> (Arc<dyn AssetCatalog>, Arc<dyn PublishedAssets>) {
    let catalog: Arc<dyn AssetCatalog> = Arc::new(store.clone());
    let published: Arc<dyn PublishedAssets> = catalog.clone();
    (catalog, published)
}

/// The third view, for the streaming driver alone: the same store as the code that decides
/// what stays loaded. It is the catalogue too, so the driver is handed nothing else.
fn app_residency(store: &Store) -> Arc<dyn AssetResidency> {
    Arc::new(store.clone())
}

/// The budgets, once at start-up and again when a setting changes: bytes of cooked
/// content the store may keep, and bytes it may have in flight at once. Both start
/// unbounded.
fn app_budgets(residency: &dyn AssetResidency, resident: u64, in_flight: u64) {
    residency.set_budgets(Budgets {
        memory: MemoryBudget { resident_bytes: resident },
        io: IoBudget { in_flight_bytes: in_flight },
    });
}

/// The store owns no thread: it is dropped, then the pool stops, then the executor.
fn app_shutdown(store: Store, io: Io, executor: Executor) {
    drop(store);
    io.shutdown();
    executor.shutdown();
}

// ---- 2. Milestone 1: a binary's bridge behind `app`'s `Cooked` stand-in ----

/// `lactose_app::Cooked`'s three calls, restated: a backend crate's tests cannot name the
/// assembly. They are synchronous and called between and during steps, so the bridge
/// answers only from what was loaded before the first step.
trait Cooked: Send + Sync + 'static {
    fn baseline(&self, content_hash: u64) -> Result<Arc<Baseline>>;
    fn table(&self, region: RegionId) -> Option<VersionTable>;
    fn pin(&self, table: &VersionTable) -> Result<PinnedTable>;
}

struct Preloaded {
    store: Store,
    sets: BTreeMap<RegionId, AssetSet>,
}

/// Before the first step, from the thread that owns the app: mount, ask for every
/// baseline and every region's set, and wait until all of it is published or failed.
fn preload(
    executor: &Executor,
    store: &Store,
    packs: &[PathBuf],
    baselines: &[u64],
    sets: &BTreeMap<RegionId, AssetSet>,
) -> Result<()> {
    app_mount(executor, store, packs)?;
    for &content_hash in baselines {
        store.request_newest(RegionBaseline::id(content_hash), LoadPriority::default());
    }
    for id in sets.values().flat_map(AssetSet::iter) {
        store.request_newest(id, LoadPriority::default());
    }
    executor.block_on(store.settled());
    Ok(())
}

fn loaded<T>(readiness: Readiness<T>) -> Result<T> {
    match readiness {
        Readiness::Ready(value) => Ok(value),
        Readiness::Pending => {
            Err(Error::new(ErrorKind::NotFound, "not loaded before the first step"))
        }
        Readiness::Failed(failure) => Err(failure.into()),
    }
}

impl Cooked for Preloaded {
    fn baseline(&self, content_hash: u64) -> Result<Arc<Baseline>> {
        loaded(RegionBaseline::lookup(&self.store, content_hash))
    }

    fn table(&self, region: RegionId) -> Option<VersionTable> {
        self.store.resolve(self.sets.get(&region)?).ready()
    }

    fn pin(&self, table: &VersionTable) -> Result<PinnedTable> {
        loaded(PinnedTable::pin(&self.store, table))
    }
}

// ---- 3. Milestone 3: the driver that answers the region lifecycle ----

/// What the driver keeps for one region the lifecycle asked for. Its map is keyed by
/// `RegionId`: a `HoldId` is a value in it, never a key, and never saved.
struct Wanted {
    seed: u64,
    /// The hold on the baseline alone, taken when the region was asked for.
    baseline: HoldId,
    /// Once the baseline is in: the hold on its set, with the set for a retry.
    set: Option<Held>,
    /// The table the region last entered the tick with.
    table: Option<VersionTable>,
    /// The failure last reported for it, so one failure is one event.
    reported: Option<AssetFailure>,
    /// The region entered the world with its bundle.
    loaded: bool,
    /// The renderer admitted the region's arrival.
    admitted: bool,
    /// Look at the hold in the next poll whatever the generation says.
    look: bool,
    /// A hold on its way from a background worker, kept until its name is taken.
    taking: Option<Taking>,
    /// The renderer's refusal of the region's arrival was logged, and is not logged again
    /// until the region is admitted or released.
    refusal_logged: bool,
}

/// A hold taken on a background worker: the task, which the driver keeps until it has
/// taken the name, and what the driver records with the name.
struct Taking {
    task: Task<Result<HoldId>>,
    baseline: Arc<Baseline>,
    set: AssetSet,
}

struct Held {
    baseline: Arc<Baseline>,
    /// The baseline's set plus the assets of migrated residents.
    set: AssetSet,
    hold: HoldId,
}

/// A `RegionRequest::Load`: the baseline first, by the content hash the atlas or the
/// region's saved records name. A hold, where milestone 1 made a request: what it loads
/// leaves the store when the region does.
fn driver_holds_baseline(
    residency: &dyn AssetResidency,
    baseline_hash: u64,
    priority: LoadPriority,
) -> HoldId {
    residency.hold(&AssetSet::from_iter([RegionBaseline::id(baseline_hash)]), priority)
}

/// Once the baseline is in: one hold on its declared set with the assets of the migrated
/// residents `persist` read from the region's records, only for a region with no set hold
/// and no hold task. Dependencies need no naming: the store follows them, and the hold's
/// table reaches them.
fn driver_holds_set(
    residency: &dyn AssetResidency,
    baseline_hash: u64,
    residents: &AssetSet,
    priority: LoadPriority,
) -> Readiness<Held> {
    RegionBaseline::lookup(residency, baseline_hash).map(|baseline| {
        let mut set = baseline.assets().clone();
        set.extend(residents.iter());
        let hold = residency.hold(&set, priority);
        Held { baseline, set, hold }
    })
}

/// `hold` and `release` are steps: each may wait behind another step of the store, and
/// costs what it accepts or ends. A driver with a frame's deadline takes them on a
/// background worker, and looks once a frame for the name, without waiting. The driver
/// keeps the task, in the region's `Wanted::taking`, until it has taken its result: a
/// dropped task is cancelled, and one dropped after its hold was taken loses the name,
/// and the hold with it, for the store's life.
///
/// It does nothing, and answers `false`, while the region has a hold task in flight or a
/// set hold recorded: `driver_holds_again` is the call for a region that has one.
fn driver_holds_off_the_frame(
    executor: &Executor,
    residency: Arc<dyn AssetResidency>,
    wanted: &mut Wanted,
    baseline: Arc<Baseline>,
    set: AssetSet,
    priority: LoadPriority,
) -> bool {
    if wanted.taking.is_some() || wanted.set.is_some() {
        return false;
    }
    let holding = set.clone();
    let task = executor
        .spawn(WorkerClass::Background, async move { Ok(residency.hold(&holding, priority)) });
    wanted.taking = Some(Taking { task, baseline, set });
    true
}

fn driver_takes_the_name(taking: &mut Task<Result<HoldId>>) -> Option<Result<HoldId>> {
    match Pin::new(taking).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(taken) => Some(taken.and_then(|named| named)),
        Poll::Pending => None,
    }
}

/// Once a frame, before the poll: each hold task that has ended gives its name, which is
/// recorded as the region's set hold, or its failure, which is returned with the region.
/// The task is dropped only once it has ended.
fn driver_takes_names(regions: &mut BTreeMap<RegionId, Wanted>) -> Vec<(RegionId, Error)> {
    let mut failed = Vec::new();
    for (&region, wanted) in regions.iter_mut() {
        let Some(taking) = &mut wanted.taking else { continue };
        let Some(taken) = driver_takes_the_name(&mut taking.task) else { continue };
        let Some(Taking { baseline, set, .. }) = wanted.taking.take() else { continue };
        match taken {
            Ok(hold) => driver_records(wanted, Held { baseline, set, hold }),
            Err(error) => failed.push((region, error)),
        }
    }
    failed
}

/// The driver records a hold's name when it has it, from `driver_holds_set` or from a
/// task, and its next poll looks at the hold whatever the generation says. Every load the
/// hold made may have ended, moving the generation, before the name was recorded, or the
/// set may have been resident already and nothing moved: either way no later move is owed
/// to the hold, and a poll that looked only on a move would never see it ready.
fn driver_records(wanted: &mut Wanted, held: Held) {
    wanted.set = Some(held);
    wanted.look = true;
}

/// `lactose-renderer`'s arrival and departure, restated: a backend crate's tests cannot
/// name the renderer, and neither it nor the store names the other. What crosses is a
/// slice of handles the driver borrows from the hold's pinned table.
struct RegionArrival<'a> {
    region: RegionId,
    assets: &'a [UntypedHandle],
}

trait Scene {
    fn admit(&mut self, arrival: &RegionArrival<'_>) -> Result<()>;
    fn release(&mut self, region: RegionId) -> Result<()>;
}

/// Once per frame, between runs, on the frame's own thread: `generation` and `pinned` are
/// lookups, which wait behind no step. A region's hold is looked at when the generation
/// moved, and when the region is marked: its hold was just recorded, or its admission was
/// refused or is owed again. A first table reaches the renderer as the region's arrival
/// and, once admitted, enters the world with the region's bundle; a later one, after a
/// pack was mounted and its reloads published, enters through `TickInput::assets`,
/// tick-stamped by the frame that carries it; a failure, a budget's refusal among them,
/// enters as the event of architecture section 14.
///
/// An admission the renderer refuses ends nothing but that region's look: the region is
/// marked, its table is not recorded, the poll goes on to the next region, and the refusal
/// is returned with the region. A renderer refuses a region that names a shared asset at
/// another version than an admitted region holds (`VersionMismatch`) until that region is
/// released, so the mark retries it each frame, and the poll returns the refusal each
/// frame; it logs it once for the region, and not again until the region is admitted or
/// released.
fn driver_poll(
    residency: &dyn AssetResidency,
    seen: &mut u64,
    regions: &mut BTreeMap<RegionId, Wanted>,
    input: &mut TickInput,
    scene: &mut dyn Scene,
) -> Vec<(RegionId, Error)> {
    let generation = residency.generation();
    let moved = generation != *seen;
    *seen = generation;
    let mut refused = Vec::new();
    for (&region, wanted) in regions.iter_mut() {
        let Some(held) = &wanted.set else { continue };
        if !moved && !wanted.look {
            continue;
        }
        wanted.look = false;
        // One answer: the table and a handle to every version in it, with no step between.
        match residency.pinned(held.hold) {
            Some(Readiness::Ready(pinned)) => {
                if !wanted.admitted {
                    // The set, closed under its dependencies, in ascending id order.
                    let arrival = RegionArrival { region, assets: pinned.handles() };
                    if let Err(error) = scene.admit(&arrival) {
                        if !wanted.refusal_logged {
                            tracing::warn!(?region, %error, "the renderer refused an arrival");
                            wanted.refusal_logged = true;
                        }
                        wanted.look = true;
                        refused.push((region, error));
                        continue;
                    }
                    wanted.admitted = true;
                    wanted.refusal_logged = false;
                }
                if wanted.table.as_ref() == Some(pinned.table()) {
                    continue;
                }
                wanted.table = Some(pinned.table().clone());
                if wanted.loaded {
                    input.assets.insert(region, pinned);
                } else {
                    input.loaded.insert(
                        region,
                        RegionBundle {
                            seed: wanted.seed,
                            mode: RegionMode::Frozen,
                            baseline: Arc::clone(&held.baseline),
                            overlay: None,
                            resources: Vec::new(),
                            transient_resources: Vec::new(),
                            assets: Some(pinned),
                        },
                    );
                    wanted.loaded = true;
                }
            }
            Some(Readiness::Pending) | None => {}
            Some(Readiness::Failed(failure)) => {
                if wanted.reported != Some(failure) {
                    input.failures.push(failure);
                    wanted.reported = Some(failure);
                }
            }
        }
    }
    refused
}

/// A `RegionRequest::Unload`, or a load no longer wanted before it was in: the renderer
/// lets the region go, on the frame, and the store lets its set go, in one task on a
/// background worker, since a release is a step and costs what it ends. What no other
/// region and no standing request keeps is unloaded in that step, and what only this
/// region was waiting for is cancelled. The renderer's release and the store's know
/// nothing of each other and may end in either order, in different frames: the store's
/// release waits for nobody and assumes nothing of who still has handles. A renderer that
/// is still carrying an asset another region shares keeps that asset's handles until its
/// last byte is carried, and they read as they did; the world's own pinned table outlives
/// both calls the same way.
///
/// The release task is detached: the driver keeps nothing of the region, and a release
/// fails only for a name that is not live, which the map rules out. A region has at most
/// one hold task in flight, and one from `driver_holds_off_the_frame` only while it has no
/// set hold; a retry or a change of priority that comes meanwhile waits until
/// `driver_takes_names` has taken the name. A region that leaves while a hold task is in
/// flight hands that task to the release task, which waits for it and releases the name
/// it yields in place of the set hold the region recorded: a hold task that holds again
/// releases the recorded name itself. A hold task that ended in a failure yields no name,
/// and the release task releases the recorded one instead: a hold task cancelled at the
/// executor's shutdown made no hold and released nothing, and a `NotFound` there says the
/// recorded name was not live, which is ignored.
fn driver_releases(
    executor: &Executor,
    residency: Arc<dyn AssetResidency>,
    scene: &mut dyn Scene,
    region: RegionId,
    wanted: Wanted,
) -> Result<()> {
    let Wanted { set, baseline, taking, admitted, .. } = wanted;
    let recorded = set.map(|held| held.hold);
    let taking = taking.map(|taking| taking.task);
    executor
        .spawn(WorkerClass::Background, async move {
            let set = match taking {
                Some(mut taking) => {
                    let first = poll_fn(|cx| Poll::Ready(Pin::new(&mut taking).poll(cx))).await;
                    count_first_look(region, first.is_ready());
                    let taken = match first {
                        Poll::Ready(taken) => taken,
                        Poll::Pending => taking.await,
                    };
                    match taken.and_then(|named| named) {
                        Ok(hold) => residency.release(hold),
                        Err(_) => recorded.map_or(Ok(()), |hold| match residency.release(hold) {
                            Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
                            released => released,
                        }),
                    }
                }
                None => recorded.map_or(Ok(()), |hold| residency.release(hold)),
            };
            let baseline = residency.release(baseline);
            set.and(baseline)
        })
        .detach();
    if admitted { scene.release(region) } else { Ok(()) }
}

/// Test instrumentation, not the driver's: for each region, how many release tasks found
/// at their first poll the hold task they took over ended (`[0]`) and still running
/// (`[1]`). Keyed by region so that tests sharing a process count apart.
static FIRST_LOOKS: Mutex<BTreeMap<RegionId, [usize; 2]>> = Mutex::new(BTreeMap::new());

fn count_first_look(region: RegionId, ended: bool) {
    let mut looks = FIRST_LOOKS.lock().expect("nothing panics with the lock held");
    looks.entry(region).or_default()[usize::from(!ended)] += 1;
}

fn first_looks(region: RegionId) -> [usize; 2] {
    let looks = FIRST_LOOKS.lock().expect("nothing panics with the lock held");
    looks.get(&region).copied().unwrap_or_default()
}

/// Policy decided a failed set is worth another try (room was made under the budget, a
/// new pack was mounted by hand, a player asked), or the region's priority changed: a
/// second hold on the same set asks again at the new priority, and the first is released
/// with nothing unloaded or cancelled that the second keeps or wants. Both steps run in
/// one task on a background worker, the hold first. The driver keeps the task in the
/// region's `Wanted::taking` until it has taken its result, which `driver_takes_names`
/// takes and records with `driver_records`, in a `Held` with the same baseline and set: a
/// task dropped after its hold was taken loses the name, and the hold with it. The first
/// name answers nothing from the release on, which a poll in between passes over. A
/// release fails only for a name that is not live, which the driver's map rules out. The
/// retry ends in a publication or a recorded failure, and either moves the generation;
/// the look `driver_records` marks covers a retry that ended before the name was
/// recorded.
///
/// It does nothing, and answers `false`, while the region has a hold task in flight, whose
/// name the policy waits for before it asks again, or has no set hold to hold again.
fn driver_holds_again(
    executor: &Executor,
    residency: Arc<dyn AssetResidency>,
    wanted: &mut Wanted,
    priority: LoadPriority,
) -> bool {
    let Some(held) = &wanted.set else { return false };
    if wanted.taking.is_some() {
        return false;
    }
    let (set, first) = (held.set.clone(), held.hold);
    let task = executor.spawn(WorkerClass::Background, async move {
        let again = residency.hold(&set, priority);
        residency.release(first).map(|()| again)
    });
    let baseline = Arc::clone(&held.baseline);
    wanted.taking = Some(Taking { task, baseline, set: held.set.clone() });
    true
}

/// A renderer made anew for a new device is told of every region again: each region the
/// old renderer had admitted is owed an admission, and marked. The next poll asks the
/// store for each such hold's table once more and admits it as a first arrival is
/// admitted, a refusal included, one region at a time; the store reloads nothing.
fn driver_recovers(regions: &mut BTreeMap<RegionId, Wanted>) {
    for wanted in regions.values_mut().filter(|wanted| wanted.admitted) {
        wanted.admitted = false;
        wanted.look = true;
    }
}

/// What a budget readout shows, and what `budgets` asserts on: the charge against each
/// limit, its peak, and what the store refused, cancelled and unloaded.
fn budget_readout(residency: &dyn AssetResidency) -> (u64, u64, u64) {
    let ResidencyStats { charged_peak, in_flight_peak, refused_resident, .. } = residency.stats();
    (charged_peak, in_flight_peak, refused_resident)
}

// ---- 4. A boundary world: exact versions, read through the pinned table ----

/// The table reaches the world at the input sync point (`sim` does this from
/// `TickInput::assets`); the one it replaces is handed back.
fn world_takes_table(
    world: &mut World,
    region: RegionId,
    pinned: PinnedTable,
) -> Result<Option<PinnedTable>> {
    world.set_region_assets(region, pinned)
}

/// What a kernel does with `Ctx::assets()`: a borrow from the region's table, no store,
/// no version, no atomic. Only a `SimulationAsset` can be read this way.
fn kernel_reads(
    assets: Option<&PinnedTable>,
    table: AssetRef<SpawnTable>,
) -> Result<u32, AssetFailure> {
    let Some(assets) = assets else { return Ok(0) };
    Ok(assets.get(table)?.rolls)
}

/// Outside the boundary a reader asks the catalogue and holds a handle; it asks again,
/// after the generation moved, to see a reload.
fn renderer_reads(catalog: &dyn AssetCatalog, mesh: AssetRef<Mesh>) -> Option<usize> {
    catalog.newest_typed(mesh).ready().map(|handle| handle.0.len())
}

// ---- 5. A client or a replay: the table it was given, by exact version ----

fn client_requests(published: &dyn PublishedAssets, table: &VersionTable) {
    for (id, version) in table.iter() {
        published.request(id, version, LoadPriority(2));
    }
}

fn client_pins(published: &dyn PublishedAssets, table: &VersionTable) -> Readiness<PinnedTable> {
    PinnedTable::pin(published, table)
}

// ---- 6. The cooker: cooked assets into one pack, written whole ----

/// One cook's output: every processed source and the region's baseline in one pack. An
/// ID added again with other content is `InvalidData` from `add`, which is where two
/// names that hash to one ID surface. The builder compresses; the cooker names no frame
/// rule.
fn cook_pack(
    executor: &Executor,
    io: &Io,
    sources: &[(&str, Vec<u8>)],
    baseline: &Baseline,
    out: PathBuf,
) -> Result<()> {
    let mut pack = PackBuilder::new();
    for (name, source) in sources {
        let cooked = MeshProcessor.process(source)?;
        pack.add(AssetId::from_name(name), &cooked, Storage::Zstd { level: 3 })?;
    }
    let (id, cooked) = RegionBaseline::cook(baseline);
    pack.add(id, &cooked, Storage::Zstd { level: 3 })?;
    executor.block_on(io.replace(out, pack.finish()?))?;
    Ok(())
}

/// The cooker's collision check runs over every name it publishes, the baseline's among
/// them: two names that hash to one ID, or a name that hashes to zero, are reported by
/// name. The baseline's name comes from the kind, not from a format string of the
/// cooker's.
fn cook_names(sources: &[(&str, Vec<u8>)], baseline: &Baseline) -> Vec<(AssetId, String)> {
    let baseline_name = RegionBaseline::name(baseline.content_hash());
    let mut names: Vec<(AssetId, String)> =
        sources.iter().map(|(name, _)| (AssetId::from_name(name), (*name).to_owned())).collect();
    names.push((RegionBaseline::id(baseline.content_hash()), baseline_name));
    names.sort();
    names
}

// ---- 7. Publication: the cooker's output reaching a running store ----

/// Whoever knows the cooker ran mounts its pack. The mount asks again for every followed
/// asset the pack renamed, and each of those loads moves the generation when it ends: a
/// frame loop sees the move in `driver_poll`; a tool waits for the loads and reads it.
async fn dev_reload(store: &Store, pack: PathBuf) -> Result<bool> {
    let before = store.generation();
    store.mount(pack).await?;
    store.settled().await;
    Ok(store.generation() != before)
}

/// The watch loop, when a cook replaced a pack it had mounted: the new file is mounted
/// under its own path, and then the pack it stands in for is retired by the path it was
/// mounted from. What the old pack alone held stays resident while something keeps it,
/// and can no longer be asked for once it is unloaded; its descriptor closes when its last
/// read has ended.
async fn dev_replace(store: &Store, new: PathBuf, old: &Path) -> Result<()> {
    store.mount(new).await?;
    store.retire(old)?;
    store.settled().await;
    Ok(())
}

/// A mount no longer wanted is dropped: nothing is mounted. The last handle dropped
/// cancels every load in flight; handles and pinned tables already taken stay valid.
fn cancel(mount: Mount, store: Store, kept: PinnedTable) -> PinnedTable {
    drop(mount);
    drop(store);
    kept
}

// ---- 8. persist, milestone 3: the baseline a region's records were made against ----

fn persist_baseline(
    catalog: &dyn AssetCatalog,
    records_baseline_hash: u64,
) -> Readiness<Arc<Baseline>> {
    RegionBaseline::lookup(catalog, records_baseline_hash)
}

/// A test of another crate that needs baselines from the reference store registers the
/// loader itself.
fn reference_store_loaders() -> Vec<ErasedLoader> {
    vec![ErasedLoader::new(RegionBaselineLoader)]
}

// ---- What is real now ----

#[test]
fn the_log_target_is_the_codename() {
    assert_eq!(LOG_TARGET, "silo");
}

#[test]
fn the_format_version_and_the_baseline_kind_are_pinned() {
    assert_eq!(PACK_FORMAT_VERSION, 1);
    assert_eq!(RegionBaseline::KIND, AssetKind::from_name("region_baseline"));
    assert_eq!(RegionBaseline::FORMAT_VERSION, 3);
    // The kind's format is the document's, and the two move in one change (D175).
    assert_eq!(RegionBaseline::FORMAT_VERSION, u32::from(lactose_bundle::BASELINE_FORMAT_VERSION));
    assert_ne!(RegionBaseline::KIND, SpawnTable::KIND);
}

// ---- The driver's poll, run ----

/// A store reduced to what `driver_poll` relies on: every asset has one version, the one
/// the index names; a hold or a request accepts a load for what has no current version;
/// `publish_all` is the store's background ending every accepted load, each a
/// publication that moves the generation. A hold that finds its set current records
/// nothing and moves nothing, as `AssetCatalog::generation` states.
#[derive(Default)]
struct Contract {
    state: Mutex<ContractState>,
    /// Test instrumentation: the next hold waits here, before it takes the state, until
    /// the test sends.
    held_back: Mutex<Option<mpsc::Receiver<()>>>,
}

#[derive(Default)]
struct ContractState {
    current: BTreeMap<AssetId, UntypedHandle>,
    loading: Vec<AssetId>,
    holds: BTreeMap<u64, AssetSet>,
    named: u64,
    generation: u64,
}

struct Blob;

impl Asset for Blob {
    const KIND: AssetKind = AssetKind::from_name("sketch.blob");
    const FORMAT_VERSION: u32 = 1;
}

const ONLY: AssetVersion = AssetVersion::from_bits(7).expect("not zero");
const SHARED: AssetId = AssetId::from_name("sketch/shared");
const OTHER: AssetId = AssetId::from_name("sketch/other");
const FIRST: RegionId = RegionId(1);
const SECOND: RegionId = RegionId(2);

impl Contract {
    fn state(&self) -> std::sync::MutexGuard<'_, ContractState> {
        self.state.lock().expect("nothing panics with the lock held")
    }

    fn accept(state: &mut ContractState, id: AssetId) {
        if !state.current.contains_key(&id) && !state.loading.contains(&id) {
            state.loading.push(id);
        }
    }

    /// Holds the next `hold` back until the returned sender sends.
    fn hold_back(&self) -> mpsc::Sender<()> {
        let (open, gate) = mpsc::channel();
        *self.held_back.lock().expect("nothing panics with the lock held") = Some(gate);
        open
    }

    fn publish_all(&self) {
        let mut state = self.state();
        for id in std::mem::take(&mut state.loading) {
            state.current.insert(id, UntypedHandle::new(id, ONLY, Blob));
            state.generation += 1;
        }
    }
}

impl PublishedAssets for Contract {
    fn request(&self, id: AssetId, _version: AssetVersion, _priority: LoadPriority) {
        Self::accept(&mut self.state(), id);
    }

    fn get(&self, id: AssetId, version: AssetVersion) -> Readiness<UntypedHandle> {
        match self.state().current.get(&id) {
            Some(handle) if handle.version() == version => Readiness::Ready(handle.clone()),
            _ => Readiness::Pending,
        }
    }
}

impl AssetCatalog for Contract {
    fn request_newest(&self, id: AssetId, _priority: LoadPriority) {
        Self::accept(&mut self.state(), id);
    }

    fn newest(&self, id: AssetId) -> Readiness<UntypedHandle> {
        self.state().current.get(&id).cloned().map_or(Readiness::Pending, Readiness::Ready)
    }

    fn resolve(&self, set: &AssetSet) -> Readiness<VersionTable> {
        let state = self.state();
        let mut table = VersionTable::new();
        for id in set.iter() {
            let Some(handle) = state.current.get(&id) else { return Readiness::Pending };
            table.set(id, handle.version());
        }
        Readiness::Ready(table)
    }

    fn generation(&self) -> u64 {
        self.state().generation
    }
}

impl AssetResidency for Contract {
    fn hold(&self, set: &AssetSet, _priority: LoadPriority) -> HoldId {
        let gate = self.held_back.lock().expect("nothing panics with the lock held").take();
        if let Some(gate) = gate {
            gate.recv_timeout(2 * LIMIT).expect("the test lets the hold go");
        }
        let mut state = self.state();
        for id in set.iter() {
            Self::accept(&mut state, id);
        }
        state.named += 1;
        let name = state.named;
        state.holds.insert(name, set.clone());
        HoldId::from_bits(name).expect("counted from one")
    }

    fn hold_table(&self, _table: &VersionTable, _priority: LoadPriority) -> HoldId {
        unimplemented!("the sketch's consumers hold sets alone")
    }

    fn pinned(&self, hold: HoldId) -> Option<Readiness<PinnedTable>> {
        let set = self.state().holds.get(&hold.to_bits())?.clone();
        Some(match self.resolve(&set) {
            Readiness::Ready(table) => PinnedTable::pin(self, &table),
            Readiness::Pending => Readiness::Pending,
            Readiness::Failed(failure) => Readiness::Failed(failure),
        })
    }

    fn release(&self, hold: HoldId) -> Result<()> {
        let released = self.state().holds.remove(&hold.to_bits());
        released.map(drop).ok_or_else(|| Error::new(ErrorKind::NotFound, "no such hold"))
    }

    fn unload(&self, _id: AssetId, _version: AssetVersion) {}

    fn set_budgets(&self, _budgets: Budgets) {}

    fn stats(&self) -> ResidencyStats {
        ResidencyStats::default()
    }
}

/// A renderer that refuses a region once for each time `refuse_once` names it, as one
/// refuses a region that names a shared asset at another version than an admitted region
/// holds.
#[derive(Default)]
struct Renderer {
    admitted: Vec<RegionId>,
    refuse_once: Vec<RegionId>,
}

impl Scene for Renderer {
    fn admit(&mut self, arrival: &RegionArrival<'_>) -> Result<()> {
        if let Some(at) = self.refuse_once.iter().position(|&region| region == arrival.region) {
            self.refuse_once.remove(at);
            return Err(Error::new(ErrorKind::VersionMismatch, "held at another version"));
        }
        self.admitted.push(arrival.region);
        Ok(())
    }

    fn release(&mut self, _region: RegionId) -> Result<()> {
        Ok(())
    }
}

/// The driver's state across frames, and the frame's input.
struct Frames {
    seen: u64,
    regions: BTreeMap<RegionId, Wanted>,
    input: TickInput,
    scene: Renderer,
}

impl Frames {
    fn new(store: &Contract, refuse_once: Vec<RegionId>) -> Self {
        let scene = Renderer { refuse_once, ..Renderer::default() };
        let input = TickInput::default();
        Self { seen: store.generation(), regions: BTreeMap::new(), input, scene }
    }

    /// The region asked for, with its baseline in and no hold on its set yet.
    fn ask(&mut self, store: &Contract, region: RegionId) {
        let baseline = store.hold(&AssetSet::new(), LoadPriority(0));
        let wanted = Wanted {
            seed: region.0,
            baseline,
            set: None,
            table: None,
            reported: None,
            loaded: false,
            admitted: false,
            look: false,
            taking: None,
            refusal_logged: false,
        };
        self.regions.insert(region, wanted);
    }

    fn record(&mut self, region: RegionId, set: AssetSet, hold: HoldId) {
        let empty = Baseline::from_rows(AssetSet::new(), [], []).expect("an empty baseline");
        let held = Held { baseline: Arc::new(empty), set, hold };
        driver_records(self.regions.get_mut(&region).expect("asked for"), held);
    }

    /// `frames` polls; the refusals of each, in order.
    fn poll(&mut self, store: &Contract, frames: usize) -> Vec<(RegionId, ErrorKind)> {
        let mut refused = Vec::new();
        for _ in 0..frames {
            let polled = driver_poll(
                store,
                &mut self.seen,
                &mut self.regions,
                &mut self.input,
                &mut self.scene,
            );
            refused.extend(polled.into_iter().map(|(region, error)| (region, error.kind())));
        }
        refused
    }

    fn entered(&self) -> Vec<RegionId> {
        self.input.loaded.keys().copied().collect()
    }
}

/// A region whose whole set is current already, kept by a request, takes its hold: the
/// store records nothing and the generation stands still, and the hold is ready at once.
#[test]
fn a_hold_on_a_resident_set_is_looked_at_once_recorded() {
    let store = Contract::default();
    store.request_newest(SHARED, LoadPriority(0));
    store.publish_all();
    let mut frames = Frames::new(&store, Vec::new());
    frames.ask(&store, FIRST);

    let set = AssetSet::from_iter([SHARED]);
    let before = store.generation();
    let hold = store.hold(&set, LoadPriority(0));
    assert_eq!(store.generation(), before, "nothing was loaded or recorded");
    frames.record(FIRST, set, hold);
    assert!(frames.poll(&store, 3).is_empty());
    assert_eq!(frames.scene.admitted, [FIRST], "admitted in the first poll after the record");
    assert_eq!(frames.entered(), [FIRST]);
}

/// The hold is taken off the frame, and its loads end, moving the generation, in the
/// frame before the one that takes its name: the poll that saw the move had no hold to
/// look at, and no later move comes.
#[test]
fn a_hold_whose_loads_ended_before_its_name_was_taken_is_looked_at() {
    let store = Contract::default();
    let mut frames = Frames::new(&store, Vec::new());
    frames.ask(&store, SECOND);

    let set = AssetSet::from_iter([OTHER]);
    let hold = store.hold(&set, LoadPriority(0));
    store.publish_all();
    assert!(frames.poll(&store, 1).is_empty());
    assert!(frames.scene.admitted.is_empty(), "no name yet");
    frames.record(SECOND, set, hold);
    assert!(frames.poll(&store, 3).is_empty());
    assert_eq!(frames.scene.admitted, [SECOND]);
    assert_eq!(frames.entered(), [SECOND]);
}

/// Counts the `WARN` events of the thread it is the default subscriber of.
struct Warnings(Arc<AtomicUsize>);

impl Subscriber for Warnings {
    fn enabled(&self, _metadata: &Metadata<'_>) -> bool {
        true
    }

    fn new_span(&self, _span: &Attributes<'_>) -> Id {
        Id::from_u64(1)
    }

    fn record(&self, _span: &Id, _values: &Record<'_>) {}

    fn record_follows_from(&self, _span: &Id, _follows: &Id) {}

    fn event(&self, event: &Event<'_>) {
        if *event.metadata().level() == Level::WARN {
            self.0.fetch_add(1, Ordering::Relaxed);
        }
    }

    fn enter(&self, _span: &Id) {}

    fn exit(&self, _span: &Id) {}
}

/// One region's refused admission is that region's alone: the regions after it are
/// looked at in the same poll, and it is looked at again in the next, with the generation
/// standing still, and admitted once the renderer takes it. Two refused frames log one
/// warning.
#[test]
fn a_refused_admission_is_looked_at_again() {
    let store = Contract::default();
    let mut frames = Frames::new(&store, vec![FIRST, FIRST]);
    frames.ask(&store, FIRST);
    frames.ask(&store, SECOND);
    for (region, id) in [(FIRST, SHARED), (SECOND, OTHER)] {
        let set = AssetSet::from_iter([id]);
        let hold = store.hold(&set, LoadPriority(0));
        frames.record(region, set, hold);
    }
    store.publish_all();

    let warnings = Arc::new(AtomicUsize::new(0));
    let counted = Warnings(Arc::clone(&warnings));
    let refused_twice = tracing::subscriber::with_default(counted, || {
        let first = frames.poll(&store, 1);
        let second = frames.poll(&store, 1);
        (first, second)
    });
    let refused = vec![(FIRST, ErrorKind::VersionMismatch)];
    assert_eq!(refused_twice, (refused.clone(), refused), "returned in each refused frame");
    assert_eq!(warnings.load(Ordering::Relaxed), 1, "two refused frames log one warning");
    assert_eq!(frames.scene.admitted, [SECOND], "the next region is looked at all the same");
    assert_eq!(frames.entered(), [SECOND], "a refused region does not enter the world");
    assert!(frames.regions[&FIRST].refusal_logged);
    let standing = store.generation();
    assert!(frames.poll(&store, 3).is_empty());
    assert_eq!(store.generation(), standing);
    assert_eq!(frames.scene.admitted, [SECOND, FIRST], "and the refused one once it is let in");
    assert_eq!(frames.entered(), [FIRST, SECOND]);
    assert!(!frames.regions[&FIRST].refusal_logged, "a later refusal is logged again");
}

// ---- The driver's hold and release tasks, run ----

/// The longest a test waits for a task of the executor. A correct sketch never takes it.
const LIMIT: Duration = Duration::from_secs(30);

/// The region only the test of both orders uses, so that its count of first looks is its
/// own when tests share a process.
const LEAVING: RegionId = RegionId(3);

fn empty_baseline() -> Arc<Baseline> {
    Arc::new(Baseline::from_rows(AssetSet::new(), [], []).expect("an empty baseline"))
}

/// Yields until `done`, failing with `what` after `LIMIT`.
fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + LIMIT;
    while !done() {
        assert!(Instant::now() < deadline, "{what}");
        std::thread::yield_now();
    }
}

/// The holds the store has live, by name.
fn live_holds(store: &Contract) -> Vec<u64> {
    store.state().holds.keys().copied().collect()
}

/// Wakes a flag, so that the test knows a task it polled has ended without taking its result.
struct Woken(AtomicBool);

impl Wake for Woken {
    fn wake(self: Arc<Self>) {
        self.0.store(true, Ordering::SeqCst);
    }
}

/// One run of a region that leaves while its hold is taken on a `Background` worker, its
/// hold held back in the store until the order under test is fixed: with `ended`, the hold
/// task has ended before the region leaves; otherwise the hold is let go only once the
/// release task has looked at the task, still running, at its first poll. Answers the
/// release task's first look.
fn leave_while_holding(executor: &Executor, ended: bool) -> [usize; 2] {
    let before = first_looks(LEAVING);
    let store = Arc::new(Contract::default());
    let mut frames = Frames::new(&store, Vec::new());
    frames.ask(&store, LEAVING);
    let residency: Arc<dyn AssetResidency> = store.clone();
    let mut wanted = frames.regions.remove(&LEAVING).expect("asked for");
    let baseline = wanted.baseline.to_bits();
    let set = AssetSet::from_iter([SHARED]);
    let open = store.hold_back();
    let holds = [LoadPriority(0), LoadPriority(1)].map(|priority| {
        let residency = Arc::clone(&residency);
        let set = set.clone();
        driver_holds_off_the_frame(
            executor,
            residency,
            &mut wanted,
            empty_baseline(),
            set,
            priority,
        )
    });
    assert_eq!(holds, [true, false], "one hold task for a region, until its name is taken");
    if ended {
        // The test's poll finds the task held back, so it takes no result; its waker says
        // when the task has ended.
        let woken = Arc::new(Woken(AtomicBool::new(false)));
        let waker = Waker::from(Arc::clone(&woken));
        let task = &mut wanted.taking.as_mut().expect("in flight").task;
        let polled = Pin::new(task).poll(&mut Context::from_waker(&waker));
        assert!(polled.is_pending(), "the hold is held back");
        open.send(()).unwrap();
        wait_until("the hold task ended", || woken.0.load(Ordering::SeqCst));
    }
    driver_releases(executor, residency, &mut frames.scene, LEAVING, wanted).expect("not admitted");
    if !ended {
        wait_until("the release task looked", || first_looks(LEAVING) != before);
        open.send(()).unwrap();
    }

    // The release task lets the baseline's hold go last.
    wait_until("the detached release ran", || !store.state().holds.contains_key(&baseline));
    let (live, named) = {
        let state = store.state();
        (state.holds.keys().copied().collect::<Vec<_>>(), state.named)
    };
    assert_eq!(live, [0_u64; 0], "no hold of the region is left");
    assert_eq!(named, 2, "the baseline's hold and the set's, both taken");
    let after = first_looks(LEAVING);
    [after[0] - before[0], after[1] - before[1]]
}

/// A region that leaves while its hold is taken on a background worker: the release task
/// waits for the hold task and releases the name it yields, with the baseline's, so the
/// store is left holding nothing of the region whichever task ran first. Each order is
/// made, not waited for: the hold task ended at the release task's first poll, on one
/// `Background` worker; and still running then, which takes two, one held in the hold
/// while the other runs the release task.
#[test]
fn a_region_that_leaves_while_its_hold_is_taken_releases_the_name() {
    let one = Executor::builder().background_workers(1).build().expect("an executor");
    assert_eq!(leave_while_holding(&one, true), [1, 0], "the release found the hold ended");
    one.shutdown();
    let two = Executor::builder().background_workers(2).build().expect("an executor");
    assert_eq!(leave_while_holding(&two, false), [0, 1], "the release found the hold running");
    two.shutdown();
}

/// A change of priority while a hold task is in flight waits for its name: the second
/// call starts nothing, the first task's name is recorded, and the store holds nothing of
/// the region once it has left. A region with a set hold takes no second one off the
/// frame either.
#[test]
fn a_second_hold_waits_until_the_first_task_is_taken() {
    let executor = Executor::builder().background_workers(1).build().expect("an executor");
    let store = Arc::new(Contract::default());
    let mut frames = Frames::new(&store, Vec::new());
    frames.ask(&store, FIRST);
    let set = AssetSet::from_iter([SHARED]);
    let first = store.hold(&set, LoadPriority(0));
    frames.record(FIRST, set.clone(), first);
    let residency: Arc<dyn AssetResidency> = store.clone();

    let wanted = frames.regions.get_mut(&FIRST).expect("asked for");
    assert!(driver_holds_again(&executor, Arc::clone(&residency), wanted, LoadPriority(1)));
    // The task has held again and released the first name, and its name is not taken yet.
    wait_until("the hold task ran", || !store.state().holds.contains_key(&first.to_bits()));
    let wanted = frames.regions.get_mut(&FIRST).expect("asked for");
    let again = driver_holds_again(&executor, Arc::clone(&residency), wanted, LoadPriority(2));
    let in_flight = driver_holds_off_the_frame(
        &executor,
        Arc::clone(&residency),
        wanted,
        empty_baseline(),
        set.clone(),
        LoadPriority(2),
    );
    let mut failed = Vec::new();
    wait_until("the name was taken", || {
        failed.extend(driver_takes_names(&mut frames.regions));
        frames.regions[&FIRST].taking.is_none()
    });
    let wanted = frames.regions.get_mut(&FIRST).expect("asked for");
    let held = driver_holds_off_the_frame(
        &executor,
        Arc::clone(&residency),
        wanted,
        empty_baseline(),
        set,
        LoadPriority(2),
    );
    let wanted = frames.regions.remove(&FIRST).expect("asked for");
    let baseline = wanted.baseline.to_bits();
    driver_releases(&executor, residency, &mut frames.scene, FIRST, wanted).expect("not admitted");
    wait_until("the detached release ran", || !store.state().holds.contains_key(&baseline));
    let (live, named) = (live_holds(&store), store.state().named);
    executor.shutdown();

    assert_eq!(live, [0_u64; 0], "no hold of the region is left after it left");
    assert_eq!(named, 3, "the baseline's, the set's, and one hold again");
    assert!(!again, "the second change of priority waits for the first task's name");
    assert!(!in_flight, "a region with a hold task takes no other");
    assert!(!held, "a region with a set hold takes no other off the frame");
    let failed: Vec<_> = failed.iter().map(|(region, error)| (*region, error.kind())).collect();
    assert!(failed.is_empty(), "the first task's name was taken: {failed:?}");
}

/// A hold task that ends in a failure yields no name: one spawned on an executor that has
/// shut down is cancelled before it holds or releases anything. The region leaves, and
/// its release task releases the set hold the region recorded.
#[test]
fn a_failed_hold_task_leaves_the_recorded_hold_to_the_release() {
    let executor = Executor::builder().background_workers(1).build().expect("an executor");
    let stopped = Executor::builder().background_workers(1).build().expect("an executor");
    let spawner = stopped.clone();
    stopped.shutdown();
    let store = Arc::new(Contract::default());
    let mut frames = Frames::new(&store, Vec::new());
    frames.ask(&store, FIRST);
    let set = AssetSet::from_iter([SHARED]);
    let first = store.hold(&set, LoadPriority(0));
    frames.record(FIRST, set, first);
    let residency: Arc<dyn AssetResidency> = store.clone();

    let mut wanted = frames.regions.remove(&FIRST).expect("asked for");
    assert!(driver_holds_again(&spawner, Arc::clone(&residency), &mut wanted, LoadPriority(1)));
    let baseline = wanted.baseline.to_bits();
    driver_releases(&executor, residency, &mut frames.scene, FIRST, wanted).expect("not admitted");
    wait_until("the detached release ran", || !store.state().holds.contains_key(&baseline));
    let (live, named) = (live_holds(&store), store.state().named);
    executor.shutdown();

    assert_eq!(live, [0_u64; 0], "the recorded set hold is released");
    assert_eq!(named, 2, "the cancelled task held nothing");
}
