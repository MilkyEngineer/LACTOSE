//! What it costs to let a region go and take it back (the milestone 3 plan's `region-cycle`):
//! a region of [`ROWS`] cooked rows, holding every record an unload writes, unloaded and
//! reloaded through the store sixty times by an anchor that moves out past the release radius
//! and back. `cargo xtask measure region-cycle` runs it, in release, and writes the result file
//! from the lines that start `measure: `; it asserts on counts and contents and prints its
//! timings, never asserting one.
//!
//! The world is a headless `Anchored` server of `game-sim`'s sketch on the frame workers
//! [`measured_workers`] gives, stepped a tick's period apart as a server is, its driver under
//! `StreamPace::Free` so that no step waits for a load, and store and world under milestone
//! 3's budgets (D194) but the share of a tag, since this binary's allocator counts none. The
//! atlas is the subject at cell (0, 0) and fifteen pinned neighbours at x 2 to 6 and
//! z -1 to 1. The player's row goes between the neighbour two cells off, from which the subject is
//! loaded `Frozen`, and the one six cells off, from which it is let go. No system writes a row
//! of a `Frozen` region, so the subject is reloaded with the columns it was unloaded with.
//!
//! A call "alone" is made once a cycle over that cycle's own export and baseline, on a
//! background worker, where the driver makes it ([`on_background`]). What the driver kept of
//! the unload is asserted equal to what the timed call made.

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use game_sim::Counter;
use lactose_anim::{ClipLoader, Skeleton, SkeletonLoader, StateMachineLoader};
use lactose_app::{
    CookedWorld, Server, Start, StoredRegion, StreamStats, TICK_PERIOD, Workers, WorldConfig,
    build_server, simulation_loaders, start_executor,
};
use lactose_asset::{PackBuilder, RegionBaseline, RegionBaselineLoader, Storage, Store};
use lactose_asset_api::{
    Asset, AssetCatalog, AssetId, AssetKind, AssetRef, AssetResidency, AssetSet, AssetVersion,
    Budgets, CookedAsset, ErasedLoader, HoldId, LoadPriority, Loader, PublishedAssets, Readiness,
};
use lactose_bundle::{
    Baseline, BaselineRow, ComponentData, LayoutEntry, Overlay, Record, RegionLayout,
    RegionLayoutLoader,
};
use lactose_core::{EntityRef, NetId, PlayerId, Result, StableKey};
use lactose_ecs::{OwnedBy, RegionId, RegionMode, RegionRows, World, document_schema};
use lactose_input::player_entity;
use lactose_io::{Io, IoConfig};
use lactose_math::{Scalar, Vec3};
use lactose_persist::{Migrations, RegionRecords};
use lactose_physics_api::{CollisionMeshLoader, Physics, Transform, collision_asset};
use lactose_present_api::{MeshAsset, MeshInstance};
use lactose_reflect::Reflect;
use lactose_scene_gen::{Field, MESHES, Placement, Walkers};
use lactose_sim::{
    RegionAtlas, RegionControl, RegionExport, RegionPolicy, SessionEvent, TickInput,
};
use lactose_task::{Executor, WorkerClass};

use crate::cost::{figure, measured_workers, short};
use crate::headless::GAME;

// ---- The scene ----

/// The region let go and taken back.
const SUBJECT: RegionId = RegionId(1);
/// The neighbours, from [`RegionId`] 2: pinned, so none is ever let go.
const NEIGHBOURS: u64 = 15;
/// The neighbour the migrants are cooked in.
const SOURCE: RegionId = RegionId(9);
/// The neighbour two cells off, inside the streaming radius and outside the activation radius.
const NEAR: RegionId = RegionId(3);
/// The neighbour six cells off, past the release radius.
const AWAY: RegionId = RegionId(15);

/// The subject's cooked rows: the first this many placements of `field-500k`.
const ROWS: u64 = 100_000;
/// Each neighbour's cooked rows, the placements after the subject's; the source has the
/// migrants beside them.
const NEIGHBOUR_ROWS: u64 = 1_000;
/// The rows with each [`Change`], one in a hundred of the cooked rows. A row has one change.
const CHANGED: u64 = 1_000;

/// What happened to a row since the cook. An unload writes a whole `AddComponent` both for a
/// component that changed and for one added (D129), so the two are told apart by whether the
/// baseline's row has the component.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Change {
    Spawned,
    MigratedIn,
    Destroyed,
    ComponentChanged,
    ComponentAdded,
    ComponentRemoved,
    OwnerChanged,
}

/// Every change, with the name of the record an unload writes for it.
const CHANGES: [(Change, &str); 7] = [
    (Change::Spawned, "spawn"),
    (Change::MigratedIn, "spawn_from_baseline"),
    (Change::Destroyed, "destroy"),
    (Change::ComponentChanged, "add_component_changed"),
    (Change::ComponentAdded, "add_component_added"),
    (Change::ComponentRemoved, "remove_component"),
    (Change::OwnerChanged, "ownership_change"),
];

/// The `n`th cooked row of `region`.
fn cooked(region: RegionId, n: u64) -> NetId {
    NetId::cooked(region.0 * 1_000_000 + n)
}

/// The `n`th cooked row of the subject that `change` falls on.
fn changed(change: Change, n: u64) -> NetId {
    let block = match change {
        Change::Destroyed => 0,
        Change::ComponentChanged => 1,
        Change::ComponentAdded => 2,
        Change::ComponentRemoved => 3,
        Change::OwnerChanged => 4,
        Change::Spawned | Change::MigratedIn => unreachable!("not a cooked row of the subject"),
    };
    cooked(SUBJECT, block * CHANGED + n)
}

fn data<T: Reflect>(value: T) -> ComponentData {
    ComponentData { component: T::KEY, bytes: lactose_reflect::bytemuck::bytes_of(&value).to_vec() }
}

/// The ID of the field's mesh `index`.
fn mesh_id(index: u32) -> AssetId {
    AssetId::from_name(&format!("field/mesh-{index:02}.mesh"))
}

fn mesh(index: u32) -> MeshInstance {
    MeshInstance::new(AssetRef::<MeshAsset>::new(mesh_id(index)))
}

/// A cooked row of `placement`, with what a field scene's cooked rows have: a `Transform` and
/// a `MeshInstance`.
fn row(id: NetId, placement: &Placement) -> BaselineRow {
    BaselineRow { id, components: vec![data(placement.transform), data(mesh(placement.mesh))] }
}

/// The directory of one test's pack, removed when dropped, so by a test that panics as well.
struct PackDir(PathBuf);

impl Drop for PackDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A store over one pack, with its layout loaded.
struct Mounted {
    store: Arc<Store>,
    cooked: CookedWorld,
    _io: Io,
    /// Last, so that what reads the pack is dropped before it is removed.
    _dir: PackDir,
}

/// Mounts a pack of `assets`, a [`RegionLayout`] among them, in a store built with `loaders`
/// on `executor`. The pack's directory is named after `name` and this process.
fn mounted(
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
        PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join("cycle")
            .join(format!("{name}-{}", std::process::id())),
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

/// What the scene cooks to, and the subject's baseline among it.
struct Scene {
    assets: Vec<(AssetId, CookedAsset)>,
    baseline: AssetId,
    baseline_bytes: Arc<Vec<u8>>,
}

/// The subject, its neighbours and what their sets name: the field's meshes and materials in
/// every region's, and in the subject's the walker's simulation assets and a terrain region's
/// cooked collision as well, so that a cycle loads an asset of every kind a headless world
/// loads.
fn scene() -> Scene {
    let types = GAME.types().unwrap();
    let schemas: Vec<_> =
        types.registry().iter().map(|info| document_schema(info).unwrap()).collect();
    // The two fields' meshes have the same names, and `field-5k`'s are the smaller to cook.
    let field = Field::field_5k().cook().unwrap();
    let mut assets: Vec<(AssetId, CookedAsset)> =
        field.assets().iter().map(|(published, cooked)| (published.id, cooked.clone())).collect();
    let shared: Vec<AssetId> = assets.iter().map(|(id, _)| *id).collect();
    let mut own = shared.clone();
    for (published, cooked) in Walkers::sim_assets().unwrap() {
        own.push(published.id);
        assets.push((published.id, cooked));
    }
    // The skeleton, which the clips depend on, is cooked with the walker's mesh.
    let terrain = collision_asset(RegionId(Walkers::region())).id();
    for (published, cooked) in Walkers::cook().unwrap() {
        let id = match published.id {
            id if id == terrain => collision_asset(SUBJECT).id(),
            id if cooked.header.kind() == Skeleton::KIND => id,
            _ => continue,
        };
        own.push(id);
        assets.push((id, cooked));
    }

    let placements = Field::field_500k().placements().unwrap();
    let mut placements = placements.iter();
    let mut rows = |region: RegionId, count: u64| -> Vec<BaselineRow> {
        let placed: Vec<_> = placements.by_ref().take(count as usize).collect();
        placed.into_iter().zip(0..).map(|(at, n)| row(cooked(region, n), at)).collect()
    };
    let mut cells = vec![(SUBJECT, 0, 0, own, rows(SUBJECT, ROWS))];
    for n in 0..NEIGHBOURS {
        let region = RegionId(2 + n);
        let count = if region == SOURCE { NEIGHBOUR_ROWS + CHANGED } else { NEIGHBOUR_ROWS };
        let (x, y) = ((n / 3) as i32 + 2, (n % 3) as i32 - 1);
        cells.push((region, x, y, shared.clone(), rows(region, count)));
    }
    let mut entries = Vec::new();
    let mut baselines = Vec::new();
    for (region, x, y, set, rows) in cells {
        let set = AssetSet::from_iter(set);
        let baseline = Baseline::from_rows(set, schemas.iter().cloned(), rows).unwrap();
        baselines.push(RegionBaseline::cook(&baseline));
        let baseline = baseline.content_hash();
        entries.push(LayoutEntry { region: region.0, x, y, seed: region.0, baseline });
    }
    let (baseline, bytes) = (baselines[0].0, Arc::new(baselines[0].1.bytes.clone()));
    assets.extend(baselines);
    assets.push(RegionLayout::from_entries(entries).unwrap().cook());
    Scene { assets, baseline, baseline_bytes: bytes }
}

/// Makes [`CHANGED`] of each change in the loaded subject. A row whose component changes
/// moves: one field of its `Transform` differs from the cooked one.
fn edit(world: &mut World) {
    let owner = EntityRef::new(StableKey::Net(cooked(SUBJECT, ROWS - 1)));
    let key = |change, n| StableKey::Net(changed(change, n));
    for n in 0..CHANGED {
        let spawned = StableKey::Net(world.allocate_net_id().unwrap());
        let at = Transform::at(Vec3::new(Scalar::from_i32(n as i32), Scalar::ZERO, Scalar::ZERO));
        world.spawn(spawned, SUBJECT, (at, mesh(n as u32 % MESHES))).unwrap();
        world.move_to_region(StableKey::Net(cooked(SOURCE, n)), SUBJECT).unwrap();
        world.despawn(key(Change::Destroyed, n)).unwrap();
        let moved = key(Change::ComponentChanged, n);
        let mut at = *world.get::<Transform>(moved).expect("a cooked row");
        at.translation.y += Scalar::from_i32(1);
        world.insert(moved, at).unwrap();
        world.insert(key(Change::ComponentAdded, n), Counter(n as u32)).unwrap();
        world.remove::<MeshInstance>(key(Change::ComponentRemoved, n)).unwrap();
        world.insert(key(Change::OwnerChanged, n), OwnedBy { owner }).unwrap();
    }
}

/// The bytes `baseline` cooked for row `id`'s component of `data`'s type.
fn before<'a>(baseline: &'a Baseline, id: NetId, data: &ComponentData) -> Option<&'a [u8]> {
    baseline.archetypes().iter().find_map(|archetype| {
        let row = archetype.ids().binary_search(&id).ok()?;
        let column = archetype.columns().find(|column| column.component == data.component)?;
        let size = column.element_size as usize;
        Some(&column.bytes[row * size..(row + 1) * size])
    })
}

/// The records of `overlay`, counted by the change each is of.
fn by_change(overlay: &Overlay, baseline: &Baseline) -> BTreeMap<Change, u64> {
    let mut counts = BTreeMap::new();
    for record in overlay.records() {
        let change = match record {
            Record::Spawn { .. } => Change::Spawned,
            Record::SpawnFromBaseline { .. } => Change::MigratedIn,
            Record::Destroy { .. } => Change::Destroyed,
            Record::AddComponent { id, data } if before(baseline, *id, data).is_some() => {
                Change::ComponentChanged
            }
            Record::AddComponent { .. } => Change::ComponentAdded,
            Record::RemoveComponent { .. } => Change::ComponentRemoved,
            Record::OwnershipChange { .. } => Change::OwnerChanged,
            Record::SetField { .. } => panic!("an unload writes no field alone (D129): {record:?}"),
        };
        *counts.entry(change).or_default() += 1;
    }
    counts
}

// ---- The clocks ----

/// What `call` returns and how long it ran.
fn timed<T>(call: impl FnOnce() -> T) -> (T, Duration) {
    let start = Instant::now();
    let value = call();
    (value, start.elapsed())
}

/// [`timed`] on a background worker, where the driver makes the calls this file times: the
/// time is the call's, and never the wait for a worker.
fn on_background<T: Send + 'static>(
    executor: &Executor,
    call: impl FnOnce() -> T + Send + 'static,
) -> (T, Duration) {
    executor.block_on(executor.spawn(WorkerClass::Background, async move { timed(call) })).unwrap()
}

/// The calls of each kind's loader, by the kind's name: the cooked bytes and the time.
type Loads = Arc<Mutex<BTreeMap<&'static str, Vec<(u64, Duration)>>>>;

/// A kind's loader that records each call the store makes, on the worker the store makes it
/// on: the time inside `load`, and nothing before it.
struct Clocked<L> {
    kind: &'static str,
    inner: L,
    loads: Loads,
}

impl<L: Loader> Loader for Clocked<L> {
    type Asset = L::Asset;

    fn load(&self, bytes: &[u8], dependencies: &[AssetId]) -> Result<L::Asset> {
        let (asset, took) = timed(|| self.inner.load(bytes, dependencies));
        let mut loads = self.loads.lock().unwrap();
        loads.entry(self.kind).or_default().push((bytes.len() as u64, took));
        asset
    }
}

fn clocked<L: Loader>(loads: &Loads, kind: &'static str, inner: L) -> ErasedLoader {
    assert_eq!(L::Asset::KIND, AssetKind::from_name(kind), "{kind}");
    ErasedLoader::new(Clocked { kind, inner, loads: Arc::clone(loads) })
}

/// `lactose_app::simulation_loaders`, each one [`Clocked`].
fn clocked_loaders(loads: &Loads) -> Vec<ErasedLoader> {
    let collision = CollisionMeshLoader::new(lactose_physics_rapier::mesh_builder());
    let clocked = vec![
        clocked(loads, "anim::clip", ClipLoader),
        clocked(loads, "anim::state_machine", StateMachineLoader),
        clocked(loads, "anim::skeleton", SkeletonLoader),
        clocked(loads, "physics::collision_mesh", collision),
        clocked(loads, "region_layout", RegionLayoutLoader),
    ];
    let kinds =
        |loaders: &[ErasedLoader]| loaders.iter().map(ErasedLoader::kind).collect::<BTreeSet<_>>();
    assert_eq!(kinds(&clocked), kinds(&simulation_loaders()), "the loaders a binary registers");
    clocked
}

// ---- The figures ----

fn micros(span: Duration) -> String {
    format!("{:.2}", span.as_secs_f64() * 1e6)
}

/// Prints the median, the P99 and the worst of `spans`, in microseconds, and the first, which
/// is the first cycle's. Each rank is the nearest, so the P99 of fewer than a hundred is the
/// worst.
fn spread(name: &str, spans: &[Duration]) {
    let mut sorted = spans.to_vec();
    sorted.sort_unstable();
    let at = |per_cent: usize| micros(sorted[(sorted.len() * per_cent).div_ceil(100) - 1]);
    figure(&format!("{name}_median_us"), at(50));
    figure(&format!("{name}_p99_us"), at(99));
    figure(&format!("{name}_worst_us"), at(100));
    figure(&format!("{name}_first_us"), micros(spans[0]));
}

/// The times of more calls than are worth keeping one by one: a bin for each nanosecond below
/// 65,536, and the longer ones as they are.
struct Latencies {
    bins: Vec<u64>,
    longer: Vec<u64>,
    calls: u64,
}

impl Latencies {
    fn new() -> Self {
        Self { bins: vec![0; 1 << 16], longer: Vec::new(), calls: 0 }
    }

    fn record(&mut self, took: Duration) {
        let nanos = took.as_nanos() as u64;
        match self.bins.get_mut(nanos as usize) {
            Some(bin) => *bin += 1,
            None => self.longer.push(nanos),
        }
        self.calls += 1;
    }

    fn merge(&mut self, other: Self) {
        for (bin, more) in self.bins.iter_mut().zip(other.bins) {
            *bin += more;
        }
        self.longer.extend(other.longer);
        self.calls += other.calls;
    }

    /// Prints the calls and their median, P99 and worst, in nanoseconds, by nearest rank.
    fn print(mut self, name: &str) {
        self.longer.sort_unstable();
        let at = |per_cent: u64| -> u64 {
            let rank = (self.calls * per_cent).div_ceil(100);
            let mut below = 0;
            for (nanos, count) in (0..).zip(&self.bins) {
                below += count;
                if below >= rank {
                    return nanos;
                }
            }
            self.longer[(rank - below) as usize - 1]
        };
        figure(&format!("{name}_calls"), self.calls);
        figure(&format!("{name}_median_ns"), at(50));
        figure(&format!("{name}_p99_ns"), at(99));
        figure(&format!("{name}_worst_ns"), at(100));
    }
}

/// A section's sizes: its content's bytes, and the bytes they compress to.
#[derive(Clone, Copy, Debug)]
struct Sizes {
    bytes: u64,
    compressed: u64,
}

fn sizes(records: &RegionRecords) -> Sizes {
    let section = records.encode_section_with(None).unwrap();
    Sizes { bytes: section.entry().bytes, compressed: section.entry().compressed_bytes }
}

/// `records` with each changed component's whole record replaced by a `SetField` for each
/// field whose bytes differ from the baseline's, everything else as the unload wrote it: what
/// a field-level diff would write. Returns the fields it wrote beside it.
fn field_level(records: &RegionRecords, baseline: &Baseline) -> (RegionRecords, u64) {
    let whole = records.overlay.as_ref().expect("the subject was changed");
    let mut fields = 0;
    let mut written = Vec::new();
    for record in whole.records() {
        let changed = match record {
            Record::AddComponent { id, data } => {
                before(baseline, *id, data).map(|before| (*id, data, before))
            }
            _ => None,
        };
        let Some((id, data, before)) = changed else {
            written.push(record.clone());
            continue;
        };
        let schema = whole.schemas().iter().find(|schema| schema.component() == data.component);
        for field in schema.expect("each component's schema is in the overlay").fields() {
            let at = field.offset as usize..(field.offset + field.size) as usize;
            if data.bytes[at.clone()] != before[at.clone()] {
                let bytes = data.bytes[at].to_vec();
                let component = data.component;
                written.push(Record::SetField { id, component, field: field.id, bytes });
                fields += 1;
            }
        }
    }
    let schemas = whole.schemas().iter().cloned();
    let overlay = Overlay::new(whole.baseline_hash(), schemas, written).unwrap();
    (RegionRecords { overlay: Some(Arc::new(overlay)), ..records.clone() }, fields)
}

/// `rows` with both fields of each changed row's `Transform` changed: moved as they are, and
/// turned as a row that has no change is.
fn every_field_changed(rows: &RegionRows) -> RegionRows {
    let mut rows = rows.clone();
    let index: BTreeMap<NetId, usize> =
        rows.rows.iter().enumerate().map(|(index, row)| (row.id, index)).collect();
    let place = |rows: &RegionRows, id: NetId| -> (usize, usize) {
        let row = index[&id];
        let mut held = rows.rows[row].components.iter();
        (row, held.position(|data| data.component == Transform::KEY).expect("its transform"))
    };
    for n in 0..CHANGED {
        let (row, at) = place(&rows, changed(Change::ComponentChanged, n));
        let (other, other_at) = place(&rows, cooked(SUBJECT, ROWS / 2 + n));
        let decoded = |row: usize, at: usize| -> Transform {
            lactose_reflect::decode(&rows.rows[row].components[at].bytes).unwrap()
        };
        let mut turned = decoded(row, at);
        turned.rotation = decoded(other, other_at).rotation;
        rows.rows[row].components[at] = data(turned);
    }
    rows
}

/// The bytes a loaded baseline keeps of its rows, from the lengths its accessors give: each
/// row's ID and columns, and the entry of an ID and an archetype a lookup of the row reads.
fn resident_bytes(baseline: &Baseline) -> usize {
    let row = size_of::<NetId>() + size_of::<(NetId, u32)>();
    baseline
        .archetypes()
        .iter()
        .map(|archetype| {
            let columns: usize = archetype.columns().map(|column| column.bytes.len()).sum();
            archetype.ids().len() * row + columns
        })
        .sum()
}

// ---- The readers ----

/// The threads that look up in the store while the subject cycles, each in a loop with no
/// pause.
const READERS: usize = 2;
/// The three lookups a reader makes in turn.
const LOOKUPS: [&str; 3] = ["newest", "get", "pinned"];

/// Runs `body` with [`READERS`] threads looking up in `store`: `newest` and `get` of `asset`,
/// which stays resident, and `pinned` of `hold`. Returns the times of each of [`LOOKUPS`].
fn read_while(
    store: &Store,
    hold: HoldId,
    asset: (AssetId, AssetVersion),
    body: impl FnOnce(),
) -> [Latencies; 3] {
    /// Ends the readers however `body` ends, since a scope waits for its threads.
    struct Stop<'a>(&'a AtomicBool);
    impl Drop for Stop<'_> {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Relaxed);
        }
    }

    let none = || [Latencies::new(), Latencies::new(), Latencies::new()];
    let stop = AtomicBool::new(false);
    let read = || {
        let mut spans = none();
        while !stop.load(Ordering::Relaxed) {
            let (newest, took) = timed(|| store.newest(asset.0));
            spans[0].record(took);
            let (got, took) = timed(|| store.get(asset.0, asset.1));
            spans[1].record(took);
            let (pinned, took) = timed(|| store.pinned(hold));
            spans[2].record(took);
            let ready = matches!(newest, Readiness::Ready(_))
                && matches!(got, Readiness::Ready(_))
                && matches!(pinned, Some(Readiness::Ready(_)));
            assert!(ready, "what the readers look up stays resident");
        }
        spans
    };
    std::thread::scope(|scope| {
        let readers: Vec<_> = (0..READERS).map(|_| scope.spawn(read)).collect();
        let stopping = Stop(&stop);
        body();
        drop(stopping);
        let mut merged = none();
        for reader in readers {
            for (all, spans) in merged.iter_mut().zip(reader.join().unwrap()) {
                all.merge(spans);
            }
        }
        merged
    })
}

// ---- The session ----

/// The steps a load or an unload may take before the test fails: ten seconds of ticks.
const LIMIT: u32 = 600;

/// The server, stepped a tick's period apart, and the store behind it.
struct Session<'a> {
    executor: &'a Executor,
    store: &'a Store,
    /// `None` only while a step has it.
    server: Option<Server>,
    next: Instant,
    steps: u32,
}

/// The step that let the subject go or took it back, and the time from the anchor's move to
/// the end of the last step awaited, whole ticks.
struct Moved {
    step: Duration,
    whole: Duration,
}

impl Session<'_> {
    fn server(&self) -> &Server {
        self.server.as_ref().expect("no step is running")
    }

    fn world(&self) -> &World {
        self.server().simulation().world()
    }

    fn world_mut(&mut self) -> &mut World {
        let server = self.server.as_mut().expect("no step is running");
        server.simulation_mut().world_mut()
    }

    /// One step at the next tick's time, which refuses nothing. Returns how long it took.
    fn step(&mut self, input: TickInput) -> Duration {
        std::thread::sleep(self.next.saturating_duration_since(Instant::now()));
        self.next = (self.next + TICK_PERIOD).max(Instant::now());
        self.steps += 1;
        let server = self.server.take().expect("no step is running");
        let (stepped, took) =
            timed(|| self.executor.block_on(server.step(self.executor, input)).map_err(Box::new));
        let (server, output) = stepped.expect("the step");
        let clean = output.failures.is_empty() && output.refusals.is_empty();
        assert!(clean, "at {}: {:?} {:?}", server.tick().0, output.failures, output.refusals);
        self.server = Some(server);
        took
    }

    /// Steps until `turned` holds and then until `done` does.
    fn until(
        &mut self,
        what: &str,
        turned: impl Fn(&Self) -> bool,
        done: impl Fn(&Self) -> bool,
    ) -> Moved {
        let start = Instant::now();
        let mut turning = None;
        for _ in 0..LIMIT {
            let took = self.step(TickInput::default());
            if turning.is_none() && turned(self) {
                turning = Some(took);
            }
            if let Some(step) = turning
                && done(self)
            {
                return Moved { step, whole: start.elapsed() };
            }
        }
        panic!("{what}: not done in {LIMIT} steps");
    }

    fn move_player(&mut self, region: RegionId) {
        let world = self.world_mut();
        let player = player_entity(world, PlayerId(1)).expect("the player's row");
        world.move_to_region(player, region).unwrap();
    }

    /// Takes the anchor past the release radius and steps until the subject's records are kept
    /// and `baseline`, which nothing holds then, has left the store.
    fn unload(&mut self, baseline: AssetId) -> Moved {
        self.move_player(AWAY);
        self.until(
            "the unload",
            |session| session.world().region_mode(SUBJECT).is_none(),
            |session| {
                let left = matches!(session.store.newest(baseline), Readiness::Pending);
                left && session.server().kept().contains_key(&SUBJECT)
            },
        )
    }

    /// Brings the anchor back and steps until the subject is loaded.
    fn reload(&mut self) -> Moved {
        self.move_player(NEAR);
        let frozen = |session: &Self| session.world().region_mode(SUBJECT);
        let moved = self.until("the reload", |s| frozen(s).is_some(), |_| true);
        assert_eq!(frozen(self), Some(RegionMode::Frozen));
        moved
    }

    fn rows(&self) -> RegionRows {
        self.world().export_region(SUBJECT).unwrap()
    }
}

/// What the cycles record, a sample a cycle.
#[derive(Default)]
struct Samples {
    from_export: Vec<Duration>,
    encode: Vec<Duration>,
    decode: Vec<Duration>,
    stage: Vec<Duration>,
    bundle: Vec<Duration>,
    baseline: Vec<Duration>,
    unload_step: Vec<Duration>,
    unload_whole: Vec<Duration>,
    reload_step: Vec<Duration>,
    reload_whole: Vec<Duration>,
    quiet_step: Vec<Duration>,
    hash_every: Vec<Duration>,
    hash_one: Vec<Duration>,
}

/// The milestone 3 plan's `region-cycle` (module documentation): sixty cycles, two in a short
/// run; then a third as many, one in a short run, with two threads looking up in the store;
/// then as many steps with the same threads and no cycle.
#[test]
#[ignore = "a measurement, run by `cargo xtask measure`: timings are reported, not asserted"]
fn cost_of_a_region_cycle() {
    let (cycles, read_cycles) = if short() { (2, 1) } else { (60, 20) };
    let scene = scene();
    let workers = Workers { frame_workers: Some(measured_workers()), ..Workers::default() };
    let executor = start_executor(workers).unwrap();
    let loads = Loads::default();
    let mounted = mounted(&executor, "region-cycle", &scene.assets, clocked_loaders(&loads));
    let store = &*mounted.store;
    let atlas = RegionAtlas::from_layout(&mounted.cooked.layout).unwrap();
    let pinned: BTreeSet<_> = (0..NEIGHBOURS).map(|n| RegionId(2 + n)).collect();
    let regions = RegionControl::Anchored { atlas, pinned };
    let config = WorldConfig { regions, ..WorldConfig::headless() }.budgeted(None);
    let (budget, collision) = (config.stream.budget, config.physics.region_collision_bytes);
    let radii = RegionPolicy { activation_radius: 1, streaming_radius: 2, release_radius: 3 };
    assert_eq!(config.policy, radii, "what the cells were chosen for");
    let server =
        build_server(&executor, &GAME, config, Start::Fresh, mounted.cooked.clone()).unwrap();
    let mut session = Session {
        executor: &executor,
        store,
        server: Some(server),
        next: Instant::now(),
        steps: 0,
    };

    // The first load is of the cooked rows alone, beside the neighbours'.
    let mut join = TickInput::default();
    join.sessions.insert(PlayerId(1), SessionEvent::Join { region: NEAR });
    session.step(join);
    let first_load = session.until(
        "the first load",
        |session| session.world().region_mode(SUBJECT).is_some(),
        |session| session.world().regions().count() as u64 == NEIGHBOURS + 1,
    );
    assert_eq!(session.rows().rows.len() as u64, ROWS);
    // The longest is over the session, so the first holds' is read before any cycle's.
    let first_holds = session.server().stream();
    // The player's row is in the region its anchor is in once the join is applied.
    session.until(
        "the join",
        |session| player_entity(session.world(), PlayerId(1)).is_some(),
        |_| true,
    );
    edit(session.world_mut());
    session.step(TickInput::default());

    let unloaded_with = session.rows();
    let rows = unloaded_with.rows.len() as u64;
    assert_eq!(rows, ROWS + CHANGED, "a row in a hundred destroyed, two arrived");
    let baseline = Arc::clone(session.server().baseline(SUBJECT).expect("loaded"));
    let world = session.world();
    let rows_loaded: usize = world.regions().map(|region| world.entities_in(region).count()).sum();
    let table = world.region_assets(SUBJECT).expect("pinned").clone();

    let mut samples = Samples::default();
    let mut kept = None;
    let mut resident = (0, 0);
    for cycle in 0..cycles {
        // Each call alone, over what this cycle's unload is about to be given.
        let export = RegionExport { region: SUBJECT, rows: session.rows() };
        assert_eq!(export.rows, unloaded_with, "cycle {cycle}: the persistent columns");
        let schemas = Arc::clone(session.server().schemas());
        let migrations = Arc::new(Migrations::new());
        let given = (Arc::clone(&baseline), Arc::clone(&schemas));
        let (records, took) = on_background(&executor, move || {
            RegionRecords::from_export(&export, &given.0, &given.1).unwrap()
        });
        samples.from_export.push(took);
        let records = Arc::new(records);
        let given = (Arc::clone(&records), table.table().clone());
        let (section, took) =
            on_background(&executor, move || given.0.encode_section_with(Some(&given.1)).unwrap());
        samples.encode.push(took);
        let (content, took) = on_background(&executor, move || section.decode().unwrap());
        samples.decode.push(took);
        assert_eq!(content.records, *records, "cycle {cycle}: the section's records");
        let given = (Arc::clone(&baseline), Arc::clone(&schemas), Arc::clone(&migrations));
        let (staged, took) = on_background(&executor, move || {
            let loader = lactose_persist::Loader::new(&given.1, &given.2);
            loader.stage(&content.records, &given.0).unwrap()
        });
        samples.stage.push(took);
        let given = (Arc::clone(&baseline), table.clone());
        let (_, took) = on_background(&executor, move || {
            let loader = lactose_persist::Loader::new(&schemas, &migrations);
            loader.bundle(&staged.records, given.0, RegionMode::Frozen, Some(given.1)).unwrap()
        });
        samples.bundle.push(took);
        // The store adds this kind's loader itself, so none can be handed to it clocked.
        let bytes = Arc::clone(&scene.baseline_bytes);
        let (_, took) =
            on_background(&executor, move || RegionBaselineLoader.load(&bytes, &[]).unwrap());
        samples.baseline.push(took);

        let simulation = session.server().simulation();
        let (every, took) = timed(|| simulation.hash().unwrap());
        samples.hash_every.push(took);
        let (one, took) = timed(|| simulation.world_hash(SUBJECT).unwrap());
        samples.hash_one.push(took);
        assert_ne!(every, one);
        samples.quiet_step.push(session.step(TickInput::default()));

        // The cycle itself.
        resident.0 = store.stats().resident_bytes;
        let unloaded = session.unload(scene.baseline);
        samples.unload_step.push(unloaded.step);
        samples.unload_whole.push(unloaded.whole);
        resident.1 = store.stats().resident_bytes;
        let Some(StoredRegion::Records { records: by_driver, .. }) =
            session.server().kept().get(&SUBJECT)
        else {
            panic!("the subject is kept as records");
        };
        assert_eq!(**by_driver, *records, "cycle {cycle}: what the driver kept");
        let reloaded = session.reload();
        samples.reload_step.push(reloaded.step);
        samples.reload_whole.push(reloaded.whole);
        kept = Some(records);
    }
    assert_eq!(session.rows(), unloaded_with, "the last cycle: the persistent columns");
    let alone = session.server().stream();
    let alone_steps = session.steps;

    // The records by change, and their size against a field-level diff's.
    let kept = kept.expect("a cycle at least");
    let records = by_change(kept.overlay.as_ref().expect("the subject was changed"), &baseline);
    let expected = CHANGES.iter().map(|&(change, _)| (change, CHANGED)).collect();
    assert_eq!(records, expected, "a record of each change an unload writes");
    let turned = RegionExport { region: SUBJECT, rows: every_field_changed(&unloaded_with) };
    let turned = RegionRecords::from_export(&turned, &baseline, session.server().schemas());
    let turned = turned.unwrap();
    let (one_field, one_written) = field_level(&kept, &baseline);
    let (every_field, every_written) = field_level(&turned, &baseline);
    assert_eq!((one_written, every_written), (CHANGED, 2 * CHANGED), "the fields written");
    let whole = [sizes(&kept), sizes(&turned)];
    let fields = [sizes(&one_field), sizes(&every_field)];
    assert_eq!(whole[0].bytes, whole[1].bytes, "a component is written whole whatever changed");
    assert!(fields[0].bytes < whole[0].bytes, "a field is shorter: {fields:?} {whole:?}");
    assert!(fields[0].bytes < fields[1].bytes, "and two are longer: {fields:?}");

    // The cycle under two threads' lookups, then the same threads and as many steps without it.
    let meshes: AssetSet = (0..MESHES).map(mesh_id).collect();
    let hold = store.hold(&meshes, LoadPriority(255));
    executor.block_on(store.settled());
    let Readiness::Ready(handle) = store.newest(mesh_id(0)) else {
        panic!("a mesh of the neighbours' sets is resident");
    };
    let asset = (handle.id(), handle.version());
    let cycling = read_while(store, hold, asset, || {
        for _ in 0..read_cycles {
            session.unload(scene.baseline);
            session.reload();
        }
    });
    let read_steps = session.steps - alone_steps;
    let read = session.server().stream();
    let still = read_while(store, hold, asset, || {
        for _ in 0..read_steps {
            session.step(TickInput::default());
        }
    });
    store.release(hold).unwrap();

    // `pinned` by itself, of a hold of the subject's own set.
    let own = baseline.assets();
    let hold = store.hold(own, LoadPriority(255));
    executor.block_on(store.settled());
    let mut looks = Latencies::new();
    for _ in 0..if short() { 1_000 } else { 100_000 } {
        let (table, took) = timed(|| store.pinned(hold));
        assert!(matches!(table, Some(Readiness::Ready(_))));
        looks.record(took);
    }
    store.release(hold).unwrap();

    let physics = session.world().service::<Physics>().expect("the world's solver");
    let bound = physics.collision_stats();
    assert_eq!((bound.bound, bound.refusals), (1, 0), "the subject's collision, and no refusal");
    let largest = bound.largest;
    let stats = session.server().stream();
    let refused = [
        stats.refused_regions,
        stats.refused_host_bytes,
        stats.refused_store,
        stats.refused_scene,
        stats.refused_loader,
        stats.refused_load,
    ];
    assert_eq!(refused, [0; 6], "no refusal");
    let turns = cycles + read_cycles;
    assert_eq!((stats.unloaded, stats.entered), (turns, turns + NEIGHBOURS + 1));

    figure("frame_workers", executor.frame_worker_count());
    figure("cycles", cycles);
    figure("steps", alone_steps);
    figure("cooked_rows", ROWS);
    figure("rows", rows);
    figure("regions_loaded", NEIGHBOURS + 1);
    figure("rows_loaded", rows_loaded);
    for (change, name) in CHANGES {
        figure(&format!("records.{name}"), records[&change]);
    }
    figure("component_bytes.physics::transform", size_of::<Transform>());
    figure("component_bytes.present::mesh", size_of::<MeshInstance>());
    figure("component_bytes.added", size_of::<Counter>());
    figure("set_assets", own.iter().count());

    figure("first_load.apply_step_us", micros(first_load.step));
    spread("unload.from_export", &samples.from_export);
    spread("unload.encode_section", &samples.encode);
    spread("unload.step", &samples.unload_step);
    spread("unload.whole", &samples.unload_whole);
    spread("reload.section_decode", &samples.decode);
    spread("reload.stage", &samples.stage);
    spread("reload.bundle", &samples.bundle);
    spread("reload.apply_step", &samples.reload_step);
    spread("reload.whole", &samples.reload_whole);
    spread("quiet_step", &samples.quiet_step);
    spread("hash.every_region", &samples.hash_every);
    spread("hash.subject", &samples.hash_one);

    figure("baseline.cooked_bytes", scene.baseline_bytes.len());
    figure("baseline.resident_bytes", resident_bytes(&baseline));
    figure("store.resident_bytes_loaded", resident.0);
    figure("store.resident_bytes_unloaded", resident.1);
    // Each budget beside the figure it is read against. Nothing was refused under them.
    let held = store.stats();
    assert_eq!((held.refused_resident, held.refused_in_flight), (0, 0), "no load refused");
    figure("store.charged_peak", held.charged_peak);
    figure("store.charged_peak.budget", Budgets::STREAMED.memory.resident_bytes);
    figure("store.in_flight_peak", held.in_flight_peak);
    figure("store.in_flight_peak.budget", Budgets::STREAMED.io.in_flight_bytes);
    figure("driver.resident_peak", stats.resident_peak);
    figure("driver.resident_peak.budget", budget.regions);
    figure("driver.entered_a_step.budget", budget.entering);
    figure("collision.largest_cooked_bytes", largest);
    figure("collision.largest_cooked_bytes.budget", collision);

    for (name, sizes) in [
        ("whole_component.one_field_changed", whole[0]),
        ("whole_component.every_field_changed", whole[1]),
        ("field_level.one_field_changed", fields[0]),
        ("field_level.every_field_changed", fields[1]),
    ] {
        figure(&format!("overlay.{name}_bytes"), sizes.bytes);
        figure(&format!("overlay.{name}_compressed_bytes"), sizes.compressed);
    }
    // The session keeps the records decoded (`StoredRegion::Records`) for as long as the
    // region is not loaded, which takes more than their section and is not read here: this
    // binary's allocator counts nothing by tag.
    figure("kept_of_an_unloaded_region.encoded_section_bytes", whole[0].bytes);
    figure("kept_of_an_unloaded_region.budget_that_counts_it", "none");

    let longest = |name: &str, stats: StreamStats| {
        figure(&format!("store.hold_longest_{name}_us"), micros(stats.hold_longest));
        figure(&format!("store.release_longest_{name}_us"), micros(stats.release_longest));
    };
    longest("first_load", first_holds);
    longest("alone", alone);
    longest("with_readers", read);
    figure("driver.looks", alone.looks);
    looks.print("pinned.subjects_set");

    figure("readers.threads", READERS);
    figure("readers.cycles", read_cycles);
    figure("readers.steps", read_steps);
    figure("readers.pinned_assets", meshes.iter().count());
    for (when, spans) in [("cycling", cycling), ("still", still)] {
        for (name, spans) in LOOKUPS.iter().zip(spans) {
            spans.print(&format!("lookup.{when}.{name}"));
        }
    }

    let mut loads = std::mem::take(&mut *loads.lock().unwrap());
    let bytes = scene.baseline_bytes.len() as u64;
    let baselines = samples.baseline.iter().map(|&took| (bytes, took)).collect();
    loads.insert("region_baseline", baselines);
    assert_eq!(loads.len(), 6, "each kind a headless world loads: {:?}", loads.keys());
    for (kind, calls) in &loads {
        let (bytes, longest) = calls.iter().max_by_key(|(_, took)| *took).expect("a call");
        figure(&format!("loader.{kind}.calls"), calls.len());
        figure(&format!("loader.{kind}.longest_us"), micros(*longest));
        figure(&format!("loader.{kind}.longest_cooked_bytes"), bytes);
    }

    session.server.take().expect("no step is running").shutdown();
    executor.shutdown();
}

/// What [`on_background`] and [`Clocked`] report is the call's own time: with the one
/// background worker kept busy, a call that waited for it is reported shorter than its wait,
/// and so is a load the store makes.
#[test]
fn a_call_is_timed_where_it_runs_and_not_while_it_waits() {
    const BUSY: Duration = Duration::from_millis(200);
    let workers = Workers { background_workers: Some(1), ..Workers::default() };
    let executor = start_executor(workers).unwrap();
    let busy = || {
        let (started, running) = std::sync::mpsc::channel();
        let task = executor.spawn(WorkerClass::Background, async move {
            started.send(()).unwrap();
            std::thread::sleep(BUSY);
        });
        running.recv().unwrap();
        task
    };

    let task = busy();
    let asked = Instant::now();
    let (waited, took) = on_background(&executor, move || asked.elapsed());
    executor.block_on(task).unwrap();
    assert!(waited >= BUSY / 2, "the call waited for the worker: {waited:?}");
    assert!(took < waited / 2, "the call took {took:?} and waited {waited:?}");

    let layout = RegionLayout::from_entries([]).unwrap().cook();
    let loads = Loads::default();
    let mounted = mounted(&executor, "clock", &[layout], clocked_loaders(&loads));
    let version = mounted.cooked.layout.version();
    mounted.store.unload(RegionLayout::ID, version);
    let task = busy();
    let asked = Instant::now();
    mounted.store.request(RegionLayout::ID, version, LoadPriority(255));
    executor.block_on(mounted.store.settled());
    let waited = asked.elapsed();
    executor.block_on(task).unwrap();
    let calls = std::mem::take(&mut *loads.lock().unwrap());
    let [_, (_, took)] = calls["region_layout"][..] else {
        panic!("the mount's load and this one: {calls:?}");
    };
    assert!(waited >= BUSY / 2, "the load waited for the worker: {waited:?}");
    assert!(took < waited / 2, "the load took {took:?} and waited {waited:?}");
    drop(mounted);
    executor.shutdown();
}
