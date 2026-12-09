//! Region streaming over the store (README, "Streaming"; D175): the driver's rules, each
//! on the driver itself over a store whose answers the test gates.
//!
//! **Status: facade.** Every test here is written against the final signatures and
//! `#[ignore]`d with the lane `stream-impl`, which owes the bodies; `content`, which
//! cooks a world into a store, is `todo!()` until that lane gives this crate
//! `lactose-asset` (the region baseline's kind and its loader), and every test begins
//! with it. So no test that runs today reaches a `todo!()`. The tests that record under
//! SOUR, criterion 4's with its control among them, are `stream-impl`'s to add beside
//! these (README, "Proof for D175").

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use lactose_app::{
    CookedWorld, RegionScene, StoredRegion, StreamBudget, StreamConfig, StreamFrame, StreamPace,
    StreamRefusal, Streamer, Workers, simulation_loaders, start_executor,
};
use lactose_asset_api::{
    Asset, AssetCatalog, AssetId, AssetKind, AssetResidency, AssetSet, AssetVersion, Budgets,
    ErasedLoader, HoldId, LoadPriority, PinnedTable, PublishedAssets, Readiness, ResidencyStats,
    UntypedHandle, VersionTable,
};
use lactose_bundle::Baseline;
use lactose_core::{AllocTag, Error, ErrorKind, Result};
use lactose_ecs::{RegionConfig, RegionId, RegionMode, WorldBuilder, WorldKind};
use lactose_persist::{Migrations, SchemaTable};
use lactose_reflect::Registry;
use lactose_sim::{RegionExport, RegionUrgency, ResidentAssets, TickInput};
use lactose_task::Executor;

const A: RegionId = RegionId(1);
const B: RegionId = RegionId(2);
const C: RegionId = RegionId(3);

/// A store in front of another, whose holds answer `Pending` while an asset of their set
/// is closed here: how a test delays one asset, and ends two regions' loads in either
/// order. Opening moves the generation, as a store's own publish does.
struct Gate {
    inner: Arc<dyn AssetResidency>,
    state: Mutex<Gated>,
}

#[derive(Default)]
struct Gated {
    closed: BTreeSet<AssetId>,
    sets: BTreeMap<u64, AssetSet>,
    moves: u64,
    refuse: Option<lactose_asset_api::AssetFailure>,
}

impl Gate {
    fn state(&self) -> std::sync::MutexGuard<'_, Gated> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn close(&self, asset: AssetId) {
        self.state().closed.insert(asset);
    }

    fn open(&self, asset: AssetId) {
        let mut state = self.state();
        state.closed.remove(&asset);
        state.moves += 1;
    }

    /// Makes every hold taken from now on fail as the store's memory budget refuses.
    fn refuse(&self, failure: Option<lactose_asset_api::AssetFailure>) {
        let mut state = self.state();
        state.refuse = failure;
        state.moves += 1;
    }
}

impl PublishedAssets for Gate {
    fn request(&self, id: AssetId, version: AssetVersion, priority: LoadPriority) {
        self.inner.request(id, version, priority);
    }

    fn get(&self, id: AssetId, version: AssetVersion) -> Readiness<UntypedHandle> {
        self.inner.get(id, version)
    }
}

impl AssetCatalog for Gate {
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
        self.inner.generation() + self.state().moves
    }
}

impl AssetResidency for Gate {
    fn hold(&self, set: &AssetSet, priority: LoadPriority) -> HoldId {
        let hold = self.inner.hold(set, priority);
        self.state().sets.insert(hold.to_bits(), set.clone());
        hold
    }

    fn pinned(&self, hold: HoldId) -> Option<Readiness<PinnedTable>> {
        let state = self.state();
        let set = state.sets.get(&hold.to_bits())?;
        if let Some(failure) = state.refuse {
            return Some(Readiness::Failed(failure));
        }
        if set.iter().any(|asset| state.closed.contains(&asset)) {
            return Some(Readiness::Pending);
        }
        drop(state);
        self.inner.pinned(hold)
    }

    fn release(&self, hold: HoldId) -> Result<()> {
        self.state().sets.remove(&hold.to_bits());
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

/// A cooked world in a gated store, and what a driver over it is built with.
struct Content {
    cooked: CookedWorld,
    gate: Arc<Gate>,
    schemas: Arc<SchemaTable>,
    migrations: Arc<Migrations>,
    /// Each region's baseline, as cooked.
    baselines: BTreeMap<RegionId, Arc<Baseline>>,
}

/// The one asset region `region`'s baseline names beyond the baseline itself.
fn asset_of(region: RegionId) -> AssetId {
    AssetId::from_name(&format!("stream_test/{}", region.0))
}

/// An asset no baseline names, published: what a migrated resident brings.
fn stray() -> AssetId {
    AssetId::from_name("stream_test/stray")
}

/// A kind `lactose_app::simulation_loaders` names, published from the index with no
/// loader registered, under this ID, which region `C`'s set names when `unloadable`.
fn unloadable() -> AssetId {
    AssetId::from_name("stream_test/unloadable")
}

/// Cooks `regions` into a pack, region `i` at cell `(i, 0)`, each an empty baseline
/// whose set is `asset_of` it, with `stray` and `unloadable` published beside them; the
/// layout names every region; the store over the pack is behind a [`Gate`]. Schemas of
/// an empty registry.
fn content(regions: &[RegionId]) -> Content {
    todo!(
        "stream-impl: cook {regions:?} into a `lactose-asset` store, which this crate \
           does not name until that lane adds the dependency (D175)"
    )
}

fn executor() -> Executor {
    start_executor(Workers { frame_workers: Some(2), ..Workers::default() }).unwrap()
}

fn driver(content: &Content, budget: StreamBudget, probe: Option<fn(AllocTag) -> u64>) -> Streamer {
    let config = StreamConfig { budget, probe, pace: StreamPace::Lockstep };
    let (schemas, migrations) = (Arc::clone(&content.schemas), Arc::clone(&content.migrations));
    Streamer::new(content.cooked.clone(), schemas, migrations, config, BTreeMap::new())
}

/// `Lockstep`'s wait, as `Server::step` makes it: polls into the one frame until the
/// driver is settled.
fn settle(executor: &Executor, driver: &mut Streamer, input: &mut TickInput) -> StreamFrame {
    let mut all = StreamFrame::default();
    for _ in 0..5_000 {
        let mut frame = driver.poll(executor, input).unwrap();
        all.entered.append(&mut frame.entered);
        all.refusals.append(&mut frame.refusals);
        if driver.settled() {
            return all;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    panic!("the driver did not settle");
}

/// Polls `frames` times, a millisecond apart, into `input`: a driver that is waiting.
fn wait(executor: &Executor, driver: &mut Streamer, input: &mut TickInput, frames: u32) {
    for _ in 0..frames {
        let frame = driver.poll(executor, input).unwrap();
        assert!(frame.refusals.is_empty(), "{:?}", frame.refusals);
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn near(distance: u32) -> RegionUrgency {
    RegionUrgency { priority: 0, distance }
}

/// Decision 5.11 and the plan's proof for `stream-impl`: a region never enters before its
/// set is published, shown by delaying one asset.
#[test]
#[ignore = "facade: `Streamer` is `todo!()` until `stream-impl` (D175)"]
fn a_region_does_not_enter_before_its_set_is_pinned() {
    let content = content(&[A]);
    let executor = executor();
    let mut driver = driver(&content, StreamBudget::UNBOUNDED, None);
    content.gate.close(asset_of(A));
    driver.request(&executor, A, near(1));

    let mut input = TickInput::default();
    wait(&executor, &mut driver, &mut input, 50);
    assert!(input.loaded.is_empty() && !driver.settled(), "the baseline alone is not the set");

    content.gate.open(asset_of(A));
    let frame = settle(&executor, &mut driver, &mut input);
    assert_eq!(frame.entered, [A]);
    let bundle = &input.loaded[&A];
    let table = bundle.assets.as_ref().expect("a region enters with its table").table();
    assert!(table.get(asset_of(A)).is_some());
    assert_eq!(bundle.baseline.content_hash(), content.baselines[&A].content_hash());
    assert_eq!(driver.stats().entered, 1);
    driver.shutdown(&executor);
}

/// The frame a lockstep step runs with is the same whichever region's loads end first.
fn frame_with_last(last: RegionId) -> (Vec<RegionId>, Vec<VersionTable>) {
    let content = content(&[A, B]);
    let executor = executor();
    let mut driver = driver(&content, StreamBudget::UNBOUNDED, None);
    content.gate.close(asset_of(last));
    driver.request(&executor, B, near(2));
    driver.request(&executor, A, near(1));
    let mut input = TickInput::default();
    wait(&executor, &mut driver, &mut input, 50);
    content.gate.open(asset_of(last));
    settle(&executor, &mut driver, &mut input);
    let tables = input.loaded.values().map(|b| b.assets.as_ref().unwrap().table().clone());
    let result = (input.loaded.keys().copied().collect(), tables.collect());
    driver.shutdown(&executor);
    result
}

#[test]
#[ignore = "facade: `Streamer` is `todo!()` until `stream-impl` (D175)"]
fn the_order_loads_end_in_does_not_reach_a_lockstep_frame() {
    let (first, second) = (frame_with_last(A), frame_with_last(B));
    assert_eq!(first.0, [A, B]);
    assert_eq!(first, second);
}

/// Decision 5.14: the regions budget refuses with a value and a counter, the less urgent
/// request waits, and it is tried again when a region goes.
#[test]
#[ignore = "facade: `Streamer` is `todo!()` until `stream-impl` (D175)"]
fn the_regions_budget_refuses_the_least_urgent_and_tries_again() {
    let content = content(&[A, B]);
    let executor = executor();
    let budget = StreamBudget { regions: 1, ..StreamBudget::UNBOUNDED };
    let mut driver = driver(&content, budget, None);
    driver.request(&executor, B, near(3));
    driver.request(&executor, A, near(1));
    let mut input = TickInput::default();
    let frame = settle(&executor, &mut driver, &mut input);
    assert_eq!(frame.entered, [A], "the nearer region is the one that loads");
    assert_eq!(frame.refusals, [StreamRefusal::Regions { region: B, budget: 1 }]);
    assert_eq!((driver.stats().refused_regions, driver.stats().resident), (1, 1));

    // A unloads: an empty world's export of it is enough for the diff.
    driver.unloaded(&executor, export_of(A, &content.baselines[&A]));
    let mut input = TickInput::default();
    let frame = settle(&executor, &mut driver, &mut input);
    assert_eq!(frame.entered, [B]);
    assert!(frame.refusals.is_empty(), "a refusal is reported once");
    assert!(matches!(driver.stored().get(&A), Some(StoredRegion::Records { .. })));
    assert_eq!(driver.stats().resident_peak, 1);
    driver.shutdown(&executor);
}

/// An empty world's export of `region` over `baseline`.
fn export_of(region: RegionId, baseline: &Baseline) -> RegionExport {
    let mut world =
        WorldBuilder::new(WorldKind::Server, Arc::new(Registry::new())).build().unwrap();
    world.create_region(RegionConfig { id: region, seed: 1, mode: RegionMode::Frozen }).unwrap();
    world.load_region(region, baseline, None).unwrap();
    RegionExport { region, rows: world.export_region(region).unwrap() }
}

/// What the probe below reads under `AllocTag::Ecs`. A test is a process of its own under
/// nextest, so nothing else moves it.
static LIVE: AtomicU64 = AtomicU64::new(0);

fn probe(tag: AllocTag) -> u64 {
    if tag == AllocTag::Ecs { LIVE.load(Ordering::Relaxed) } else { 0 }
}

/// Decision 5.14: a region's budget in host bytes by tag, measured from the floor the
/// driver sampled when it was built.
#[test]
#[ignore = "facade: `Streamer` is `todo!()` until `stream-impl` (D175)"]
fn the_region_budget_refuses_by_tag() {
    let content = content(&[A]);
    let executor = executor();
    let mut region_bytes = [u64::MAX; AllocTag::COUNT];
    region_bytes[AllocTag::Ecs as usize] = 999;
    let budget = StreamBudget { regions: u32::MAX, region_bytes };
    LIVE.store(4096, Ordering::Relaxed);
    let mut driver = driver(&content, budget, Some(probe));
    // The process has grown by 1000 bytes of `Ecs` with no region resident: one region's
    // share is 999.
    LIVE.store(5096, Ordering::Relaxed);
    driver.request(&executor, A, near(1));
    let mut input = TickInput::default();
    let frame = settle(&executor, &mut driver, &mut input);
    let over = StreamRefusal::HostBytes { region: A, tag: AllocTag::Ecs, live: 1000, limit: 999 };
    assert_eq!(frame.refusals, [over]);
    assert!(input.loaded.is_empty());
    assert_eq!(driver.stats().refused_host_bytes, 1);
    driver.shutdown(&executor);
}

/// A store's own budget refusal is a hold's failure: reported to the world once, as
/// architecture section 14's event, and a refusal the driver tries again.
#[test]
#[ignore = "facade: `Streamer` is `todo!()` until `stream-impl` (D175)"]
fn a_stores_refusal_is_reported_once_and_tried_again() {
    let content = content(&[A, B]);
    let executor = executor();
    let mut driver = driver(&content, StreamBudget::UNBOUNDED, None);
    driver.request(&executor, B, near(1));
    let mut input = TickInput::default();
    settle(&executor, &mut driver, &mut input);

    let failure = lactose_asset_api::AssetFailure {
        id: asset_of(A),
        version: None,
        kind: ErrorKind::ResourceExhausted,
    };
    content.gate.refuse(Some(failure));
    driver.request(&executor, A, near(1));
    let mut input = TickInput::default();
    let frame = settle(&executor, &mut driver, &mut input);
    assert_eq!(frame.refusals, [StreamRefusal::Store { region: A, failure }]);
    assert_eq!(input.failures, [failure]);
    assert_eq!(driver.stats().refused_store, 1);

    // B goes; the store has room; A is held again and enters.
    content.gate.refuse(None);
    driver.unloaded(&executor, export_of(B, &content.baselines[&B]));
    let mut input = TickInput::default();
    let frame = settle(&executor, &mut driver, &mut input);
    assert_eq!(frame.entered, [A]);
    assert!(input.failures.is_empty(), "a failure enters once");
    driver.shutdown(&executor);
}

/// Verification, the row on loaders: a table with an index-only handle of a simulation
/// kind is refused, and a region outside the layout is.
#[test]
#[ignore = "facade: `Streamer` is `todo!()` until `stream-impl` (D175)"]
fn a_region_with_no_loader_or_no_layout_entry_is_refused() {
    let content = content(&[A, C]);
    let executor = executor();
    let mut driver = driver(&content, StreamBudget::UNBOUNDED, None);
    driver.request(&executor, C, near(1));
    driver.request(&executor, RegionId(99), near(1));
    let mut input = TickInput::default();
    let frame = settle(&executor, &mut driver, &mut input);
    assert!(input.loaded.is_empty());
    let [StreamRefusal::Loader { region, asset, kind }, outside] = frame.refusals[..] else {
        panic!("{:?}", frame.refusals);
    };
    assert_eq!((region, asset), (C, unloadable()));
    assert_ne!(kind, AssetKind::from_name("stream_test/blob"));
    assert_eq!(outside, StreamRefusal::Load { region: RegionId(99), kind: ErrorKind::NotFound });
    assert_eq!((driver.stats().refused_loader, driver.stats().refused_load), (1, 1));
    driver.shutdown(&executor);
}

/// Verification, the row on loaders: one list for every binary whose worlds step, with a
/// loader for each kind of the engine's that a system reads through a region's table, and
/// the layout's. A kind added to an engine crate with no line here is a region refused in
/// one binary and stepped in another.
#[test]
#[ignore = "facade: `simulation_loaders` is `todo!()` until `stream-impl`, and its collision \
            loader waits for `collision-impl` (D174, D175)"]
fn the_loader_list_names_every_simulation_kind_of_the_engine() {
    let kinds: Vec<AssetKind> = simulation_loaders().iter().map(ErasedLoader::kind).collect();
    let owed = [
        <lactose_anim::Clip as Asset>::KIND,
        <lactose_anim::StateMachine as Asset>::KIND,
        <lactose_anim::Skeleton as Asset>::KIND,
        <lactose_physics_api::CollisionMesh as Asset>::KIND,
        <lactose_bundle::RegionLayout as Asset>::KIND,
    ];
    for kind in owed {
        assert_eq!(kinds.iter().filter(|&&listed| listed == kind).count(), 1, "{kind:?}");
    }
    assert_eq!(kinds.len(), owed.len(), "a loader the list's test does not name");
}

/// A scene that records what it is given, refuses the regions it is told to and can be
/// made anew.
#[derive(Default)]
struct Scene {
    held: BTreeMap<RegionId, Vec<AssetId>>,
    refuse: BTreeSet<RegionId>,
    epoch: u64,
    calls: Vec<(char, RegionId)>,
}

impl RegionScene for Scene {
    fn admit(&mut self, region: RegionId, assets: &[UntypedHandle]) -> Result<()> {
        self.calls.push(('a', region));
        if self.refuse.contains(&region) {
            return Err(Error::new(ErrorKind::ResourceExhausted, "the scene's pool is full"));
        }
        if self.held.contains_key(&region) {
            return Err(Error::new(ErrorKind::InvalidData, "the region is held"));
        }
        self.held.insert(region, assets.iter().map(UntypedHandle::id).collect());
        Ok(())
    }

    fn release(&mut self, region: RegionId) -> Result<()> {
        self.calls.push(('r', region));
        self.held.remove(&region).map(drop).ok_or_else(|| Error::new(ErrorKind::NotFound, "none"))
    }

    fn epoch(&self) -> u64 {
        self.epoch
    }
}

/// How a region's arrival reaches the scene and leaves it: after the world has it, whole,
/// a refusal that region's alone, a widened set as a release and an admit in one turn,
/// and every region again after the scene is made anew.
#[test]
#[ignore = "facade: `Streamer` is `todo!()` until `stream-impl` (D175)"]
fn a_scene_follows_the_loaded_regions() {
    let content = content(&[A, B]);
    let executor = executor();
    let mut driver = driver(&content, StreamBudget::UNBOUNDED, None);
    let mut scene = Scene::default();
    scene.refuse.insert(B);
    driver.request(&executor, A, near(1));
    driver.request(&executor, B, near(2));
    assert!(driver.sync_scene(&mut scene).is_empty() && scene.calls.is_empty());

    // The world's entry does not wait for the scene, and the scene's refusal of B does
    // not hold A back.
    let mut input = TickInput::default();
    assert_eq!(settle(&executor, &mut driver, &mut input).entered, [A, B]);
    let refusals = driver.sync_scene(&mut scene);
    assert_eq!(refusals, [StreamRefusal::Scene { region: B, kind: ErrorKind::ResourceExhausted }]);
    assert_eq!(scene.calls, [('a', A), ('a', B)], "the most urgent first");
    assert!(scene.held[&A].contains(&asset_of(A)));

    // Offered again in the next turn, and reported once.
    scene.refuse.clear();
    assert!(driver.sync_scene(&mut scene).is_empty());
    assert_eq!(scene.held.len(), 2);
    assert!(driver.sync_scene(&mut scene).is_empty());
    assert_eq!(scene.calls.len(), 3, "a region shown is not offered again");

    // A resident brings an asset A's table lacks: the world gets the wider table, then
    // the scene gets A again, released and admitted in one turn.
    let assets = AssetSet::from_iter([stray()]);
    driver.widen(&executor, ResidentAssets { tick: lactose_core::Tick(4), region: A, assets });
    let mut input = TickInput::default();
    settle(&executor, &mut driver, &mut input);
    assert!(input.assets[&A].table().get(stray()).is_some());
    scene.calls.clear();
    assert!(driver.sync_scene(&mut scene).is_empty());
    assert_eq!(scene.calls, [('r', A), ('a', A)]);
    assert!(scene.held[&A].contains(&stray()));
    assert_eq!((driver.stats().widened, driver.stats().readmitted), (1, 1));

    // The scene is made anew: nothing is loaded twice, every region is admitted again.
    let looks = driver.stats().looks;
    scene.held.clear();
    scene.epoch += 1;
    scene.calls.clear();
    assert!(driver.sync_scene(&mut scene).is_empty());
    assert_eq!(scene.calls, [('a', A), ('a', B)]);
    assert_eq!(driver.stats().looks, looks, "the driver kept each region's pinned table");

    // B unloads: the scene lets it go in the next turn, whatever the diff is doing.
    driver.unloaded(&executor, export_of(B, &content.baselines[&B]));
    scene.calls.clear();
    assert!(driver.sync_scene(&mut scene).is_empty());
    assert_eq!(scene.calls, [('r', B)]);
    driver.shutdown(&executor);
}

/// Section 15.2: an unload is the save's diff, the records are kept before the holds are
/// released, and the region loads again from them.
#[test]
#[ignore = "facade: `Streamer` is `todo!()` until `stream-impl` (D175)"]
fn an_unload_keeps_its_records_and_the_region_loads_from_them() {
    let content = content(&[A]);
    let executor = executor();
    let mut driver = driver(&content, StreamBudget::UNBOUNDED, None);
    driver.request(&executor, A, near(1));
    let mut input = TickInput::default();
    settle(&executor, &mut driver, &mut input);
    assert!(driver.baseline(A).is_some() && driver.stored().is_empty());
    let held = content.cooked.store.stats().holds;
    assert!(held >= 1);

    driver.unloaded(&executor, export_of(A, &content.baselines[&A]));
    assert!(!driver.settled(), "the diff is owed");
    driver.request(&executor, A, near(1));
    let mut input = TickInput::default();
    let frame = settle(&executor, &mut driver, &mut input);
    assert_eq!(frame.entered, [A], "the request waited for the records and loaded from them");
    assert!(driver.stored().is_empty(), "a loaded region is never stored");
    assert_eq!(driver.stats().unloaded, 1);
    assert_eq!(input.loaded[&A].seed, 1, "the export's seed, not the layout's");

    driver.shutdown(&executor);
    for _ in 0..5_000 {
        if content.cooked.store.stats().holds == 0 {
            return;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    panic!("the driver's holds outlived it");
}
