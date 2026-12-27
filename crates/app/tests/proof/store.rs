//! "The store" and "Baselines": what a region's unload keeps, what a load takes back, and
//! the baseline each diff is against, under `Directed` and `Anchored`.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use lactose_app::{
    CookedWorld, SavedWorld, Server, Start, StoredRegion, StreamPace, StreamRefusal, WorldConfig,
    build_server, load as app_load,
};
use lactose_asset::RegionBaseline;
use lactose_asset_api::{AssetId, Readiness};
use lactose_bundle::{ComponentData, Overlay, Record};
use lactose_core::{
    ComponentKey, EntityRef, ErrorKind, NetId, PlayerId, PredictionKey, StableKey, Tick,
};
use lactose_ecs::{Executor, OwnedBy, PredictedOrigin, RegionConfig, RegionId, RegionMode};
use lactose_persist::{Loader, Migrations, RegionRecords};
use lactose_reflect::Reflect;
use lactose_sim::{RegionExport, RegionRequest, SessionEvent, TickInput};

use crate::common::{
    Content, Counter, GAME, anchored, capture, diffed, executor, kept, load, loaded, logged,
    server, session, step, table_of, try_step,
};

/// Spawns a counter at zero into loaded `region`, an unjournaled edit.
fn spawn_counter(server: &mut Server, region: u64) -> StableKey {
    let world = server.simulation_mut().world_mut();
    let key = StableKey::Net(world.allocate_net_id().expect("a net id"));
    world.spawn(key, RegionId(region), (Counter(0),)).expect("the spawn");
    key
}

/// The counter of `key`, if it is loaded.
fn counter(server: &Server, key: StableKey) -> Option<u32> {
    server.simulation().world().get::<Counter>(key).map(|counter| counter.0)
}

/// A frame that unloads `region`.
fn unload(region: u64) -> TickInput {
    let mut frame = TickInput::default();
    frame.unloaded.insert(RegionId(region));
    frame
}

fn save(executor: &Executor, server: Server) -> (Server, SavedWorld) {
    executor.block_on(server.save_point(executor)).expect("the save point")
}

fn ids(saved: &SavedWorld) -> BTreeSet<u64> {
    saved.regions.keys().map(|region| region.0).collect()
}

/// The 25 regions of the grid.
fn grid_ids() -> BTreeSet<u64> {
    (100..125).collect()
}

/// A saved world of the 25 grid regions, from a `Directed` server, with a counter in 112.
pub(crate) fn saved_grid(executor: &Executor, content: &Arc<Content>) -> SavedWorld {
    let server = server(executor, WorldConfig::headless(), Start::Fresh, content);
    let (mut server, out) = step(executor, server, load(content, grid_ids()));
    assert!(out.failures.is_empty(), "{out:?}");
    spawn_counter(&mut server, 112);
    let (server, _) = step(executor, server, TickInput::default());
    let (server, saved) = save(executor, server);
    assert_eq!(ids(&saved), grid_ids());
    server.shutdown();
    saved
}

/// The regions a step asked to load.
pub(crate) fn loads(requests: &[RegionRequest]) -> BTreeSet<u64> {
    requests
        .iter()
        .filter_map(|request| match *request {
            RegionRequest::Load { region } => Some(region.0),
            RegionRequest::Cancel { .. } | RegionRequest::Release { .. } => None,
        })
        .collect()
}

#[test]
fn a_directed_unload_is_kept_and_a_fresh_load_takes_it_back() {
    let log = capture();
    let executor = executor(2);
    let content = Content::new();
    let server = server(&executor, WorldConfig::headless(), Start::Fresh, &content);
    let bundle = content.bundle(RegionId(1), RegionMode::Simulated);
    let loaded_with = Arc::clone(&bundle.baseline);
    let mut first = TickInput::default();
    first.loaded.insert(RegionId(1), bundle);
    let (mut server, _) = step(&executor, server, first);
    let key = spawn_counter(&mut server, 1);
    for _ in 0..3 {
        server = step(&executor, server, TickInput::default()).0;
    }
    assert_eq!(counter(&server, key), Some(3));
    // A refused bundle records nothing.
    let (server, out) = step(&executor, server, load(&content, [1]));
    assert_eq!(out.failures.loads.len(), 1);
    assert!(Arc::ptr_eq(server.baseline(RegionId(1)).expect("loaded"), &loaded_with));

    let (server, out) = step(&executor, server, unload(1));
    assert!(out.failures.is_empty(), "{out:?}");
    let server = diffed(&executor, server);
    assert_eq!((loaded(&server), kept(&server)), (BTreeSet::new(), BTreeSet::from([1])));
    assert!(server.baseline(RegionId(1)).is_none());
    assert_eq!(
        records_of(&server.kept()[&RegionId(1)]).baseline_hash,
        loaded_with.content_hash(),
        "diffed against the bundle it was loaded with"
    );
    let (server, saved) = save(&executor, server);
    assert_eq!(ids(&saved), BTreeSet::from([1]), "a save after the unload holds it");

    // A frame loading it fresh, `Frozen`, loads the stored state with the frame's mode and
    // table.
    assert_eq!(logged(&log, tracing::Level::INFO, "loads the saved state"), 0);
    let (server, out) = step(&executor, server, {
        let mut fresh = TickInput::default();
        fresh.loaded.insert(RegionId(1), content.bundle(RegionId(1), RegionMode::Frozen));
        fresh
    });
    assert!(out.failures.is_empty(), "{out:?}");
    assert_eq!((loaded(&server), kept(&server)), (BTreeSet::from([1]), BTreeSet::new()));
    let world = server.simulation().world();
    assert_eq!(world.region_mode(RegionId(1)), Some(RegionMode::Frozen));
    assert_eq!(
        world.region_assets(RegionId(1)).map(|pinned| pinned.table().clone()),
        Some(table_of(RegionId(1)))
    );
    assert_eq!(counter(&server, key), Some(4), "the saved row, not the cooked baseline");
    assert_eq!(logged(&log, tracing::Level::INFO, "loads the saved state"), 1);
    server.shutdown();
    executor.shutdown();
}

#[test]
fn an_anchored_saved_world_loads_its_pinned_region_and_answers_a_join_from_the_store() {
    let executor = executor(2);
    let content = Content::new();
    let saved = saved_grid(&executor, &content);
    let server = server(&executor, anchored([100]), Start::Loaded(saved), &content);
    assert_eq!(kept(&server), grid_ids());
    let all = |server: &Server| {
        let mut both = loaded(server);
        both.extend(kept(server));
        assert_eq!(both, grid_ids(), "every region is loaded or kept");
    };

    // The pinned region loads from the store at the first step and is never requested.
    let (server, out) = step(&executor, server, TickInput::default());
    assert!(out.failures.is_empty(), "{out:?}");
    assert_eq!(loads(&out.requests), BTreeSet::new());
    assert_eq!(loaded(&server), BTreeSet::from([100]));
    all(&server);

    // A join into a saved region: its loads are answered from the store at the next step.
    let (server, out) =
        step(&executor, server, session(1, SessionEvent::Join { region: RegionId(124) }));
    assert!(out.failures.is_empty(), "{out:?}");
    let near: BTreeSet<u64> = [112, 113, 114, 117, 118, 119, 122, 123, 124].into();
    assert_eq!(loads(&out.requests), near);
    all(&server);
    let (mut server, out) = step(&executor, server, TickInput::default());
    assert!(out.failures.is_empty(), "{out:?}");
    let mut expected = near.clone();
    expected.insert(100);
    assert_eq!(loaded(&server), expected);
    assert!(!server.kept().contains_key(&RegionId(124)));
    all(&server);
    for _ in 0..5 {
        let out;
        (server, out) = step(&executor, server, TickInput::default());
        assert!(out.failures.is_empty(), "{out:?}");
    }
    let (server, saved) = save(&executor, server);
    assert_eq!(ids(&saved), grid_ids(), "a save after K ticks holds every region");
    server.shutdown();
    executor.shutdown();
}

/// The pinned region is world-global state, simulated whenever the server runs: a server
/// resumed from a save steps it from the first tick, so it matches the server that was
/// never saved, counter and hash, at every tick (architecture section 15.5).
#[test]
fn an_anchored_resume_matches_the_original_that_was_not_reloaded() {
    let executor = executor(2);
    let content = Content::new();
    let original = server(&executor, anchored([100]), Start::Fresh, &content);
    let (original, out) = step(&executor, original, TickInput::default());
    assert_eq!(loads(&out.requests), BTreeSet::from([100]));
    let (mut original, out) = step(&executor, original, TickInput::default());
    assert!(out.failures.is_empty(), "{out:?}");
    let key = spawn_counter(&mut original, 100);
    for _ in 0..3 {
        original = step(&executor, original, TickInput::default()).0;
    }
    let (mut original, saved) = save(&executor, original);
    let at_save = counter(&original, key).expect("loaded");

    let mut resumed = server(&executor, anchored([100]), Start::Loaded(saved), &content);
    for k in 1..=6 {
        original = step(&executor, original, TickInput::default()).0;
        let out;
        (resumed, out) = step(&executor, resumed, TickInput::default());
        assert!(out.failures.is_empty(), "{out:?}");
        assert_eq!(resumed.tick(), original.tick());
        assert_eq!(counter(&original, key), Some(at_save + k));
        assert_eq!(counter(&resumed, key), counter(&original, key), "at {:?}", resumed.tick());
        assert_eq!(resumed.hash().expect("hash"), original.hash().expect("hash"));
    }
    assert_eq!(resumed.stream().tables_moved, 0, "saved with the store's own table");
    original.shutdown();
    resumed.shutdown();
    executor.shutdown();
}

/// The same world with its pinned region loaded from a caller's bundle, whose table is not
/// the store's. The region's table is hashed, so a resume differs from the world that saved
/// in its table and hash while its rows stay equal: the resumed region loads with the
/// store's table, as D175 rules for a section's table, which cannot make the store serve
/// the versions it names. Through a file the section's table is compared and counted; a
/// `SavedWorld` with no file holds records, whose table the README does not compare.
#[test]
fn an_anchored_resume_saved_with_a_callers_table_loads_with_the_stores() {
    let log = capture();
    let executor = executor(2);
    let content = Content::new();
    let original = server(&executor, anchored([100]), Start::Fresh, &content);
    let (original, _) = step(&executor, original, TickInput::default());
    let (mut original, out) = step(&executor, original, load(&content, [100]));
    assert!(out.failures.is_empty(), "{out:?}");
    let table = |server: &Server| {
        let world = server.simulation().world();
        world.region_assets(RegionId(100)).map(|pinned| pinned.table().clone())
    };
    assert_eq!(table(&original), Some(table_of(RegionId(100))), "the caller's table");
    let key = spawn_counter(&mut original, 100);
    original = step(&executor, original, TickInput::default()).0;
    let (mut original, saved) = save(&executor, original);
    let bytes = executor.block_on(original.encode_save(&executor, saved.clone()));
    let filed = app_load(&GAME, &bytes.expect("the save encodes")).expect("loads");
    original = step(&executor, original, TickInput::default()).0;
    let baseline = RegionBaseline::id(content.baseline.content_hash());

    for (saved, counted) in [(filed, true), (saved, false)] {
        let before = logged(&log, tracing::Level::INFO, "saved table is not the store's");
        let resumed = server(&executor, anchored([100]), Start::Loaded(saved), &content);
        let (resumed, out) = step(&executor, resumed, TickInput::default());
        assert!(out.failures.is_empty(), "{out:?}");
        assert_eq!(resumed.tick(), original.tick());
        assert_eq!(resumed.stream().tables_moved, u64::from(counted));
        let after = logged(&log, tracing::Level::INFO, "saved table is not the store's");
        assert_eq!(after - before, usize::from(counted));
        let stores = table(&resumed).expect("loaded with a table");
        assert_ne!(Some(stores.clone()), table(&original));
        assert!(stores.iter().any(|(id, _)| id == baseline), "the baseline's ID: {stores:?}");
        assert_eq!(counter(&resumed, key), counter(&original, key), "the saved rows");
        assert_ne!(resumed.hash().expect("hash"), original.hash().expect("hash"));
        resumed.shutdown();
    }
    original.shutdown();
    executor.shutdown();
}

/// An Anchored world saved with its pinned region 100 loaded, its counter at 1.
fn saved_pinned(executor: &Executor, content: &Arc<Content>) -> SavedWorld {
    let original = server(executor, anchored([100]), Start::Fresh, content);
    let (original, _) = step(executor, original, TickInput::default());
    let (mut original, _) = step(executor, original, TickInput::default());
    spawn_counter(&mut original, 100);
    let original = step(executor, original, TickInput::default()).0;
    let (original, saved) = save(executor, original);
    original.shutdown();
    saved
}

/// The kind the first step of a server resumed from `saved` over a store with no layout
/// fails with: every region it waits for is refused (`Load`, `NotFound`, outside the
/// layout), so none enters the step.
fn resume_error(executor: &Executor, config: WorldConfig, saved: SavedWorld) -> ErrorKind {
    let resumed = build_server(executor, &GAME, config, Start::Loaded(saved), CookedWorld::empty())
        .expect("the build does not wait for the store");
    let error = try_step(executor, resumed, TickInput::default()).err().expect("the step fails");
    error.error.kind()
}

/// A resumed pinned region is never requested, so one that cannot load would wait frozen
/// with nothing in the output to say so: the first step waits for it and fails with its
/// refusal's kind. A later resume over a store that has it loads it.
#[test]
fn an_anchored_resume_whose_pinned_region_cannot_load_fails_its_first_step() {
    let executor = executor(2);
    let content = Content::new();
    let saved = saved_pinned(&executor, &content);
    assert_eq!(resume_error(&executor, anchored([100]), saved.clone()), ErrorKind::NotFound);
    let resumed = server(&executor, anchored([100]), Start::Loaded(saved.clone()), &content);
    let (resumed, out) = step(&executor, resumed, TickInput::default());
    assert!(out.failures.is_empty() && out.refusals.is_empty(), "{out:?}");
    assert_eq!(loaded(&resumed), BTreeSet::from([100]), "a resume over the store loads it");
    resumed.shutdown();
    // A region that is not pinned is not waited for: it is requested when an anchor asks.
    let resumed =
        build_server(&executor, &GAME, anchored([]), Start::Loaded(saved), CookedWorld::empty())
            .expect("built");
    let (resumed, out) = step(&executor, resumed, TickInput::default());
    assert!(out.failures.is_empty(), "{out:?}");
    assert!(loaded(&resumed).is_empty());
    resumed.shutdown();
    executor.shutdown();
}

/// Under `Directed` a resume waits for every saved region: one that cannot load fails the
/// first step with its refusal's kind.
#[test]
fn a_directed_resume_whose_region_cannot_load_fails_its_first_step() {
    let executor = executor(2);
    let content = Content::new();
    let original = server(&executor, WorldConfig::headless(), Start::Fresh, &content);
    let (original, _) = step(&executor, original, load(&content, [1]));
    let (original, saved) = save(&executor, original);
    original.shutdown();
    assert_eq!(
        resume_error(&executor, WorldConfig::headless(), saved.clone()),
        ErrorKind::NotFound
    );
    let resumed = server(&executor, WorldConfig::headless(), Start::Loaded(saved), &content);
    let (resumed, out) = step(&executor, resumed, TickInput::default());
    assert!(out.failures.is_empty() && out.refusals.is_empty(), "{out:?}");
    assert_eq!(loaded(&resumed), BTreeSet::from([1]));
    assert!(
        resumed.simulation().world().region_assets(RegionId(1)).is_some(),
        "the region enters with its whole set's table"
    );
    resumed.shutdown();
    executor.shutdown();
}

/// An asset no pack holds, named by the baseline of [`Content::unpublished`].
const UNPUBLISHED: AssetId = AssetId::from_name("proof/unpublished");

/// A resumed pinned region is never requested, so one loaded without its table would wait
/// frozen with nothing in the output to say so. Its table need not pin at the build, only
/// before the first step ends its wait ("A start from a save"): the build succeeds, the
/// region's hold fails by the store's own answer, and the first step fails with that
/// failure's kind, the server kept and nothing stepped, as often as it is tried. A later
/// resume over a store that pins the table loads the region.
#[test]
fn an_anchored_resume_whose_pinned_table_cannot_be_pinned_fails_its_first_step() {
    let executor = executor(2);
    let content = Content::new();
    let saved = saved_pinned(&executor, &content);
    let later = Content::unpublished(RegionId(100), UNPUBLISHED);
    let mut resumed = server(&executor, anchored([100]), Start::Loaded(saved.clone()), &later);
    let tick = resumed.tick();
    for _ in 0..2 {
        let failed = try_step(&executor, resumed, TickInput::default()).err().expect("fails");
        assert_eq!(failed.error.kind(), ErrorKind::NotFound, "the hold's own: {}", failed.error);
        assert!(failed.error.to_string().contains("saved region 100"), "{}", failed.error);
        resumed = failed.server.expect("the server is kept");
        assert_eq!(resumed.tick(), tick, "nothing stepped");
        assert!(loaded(&resumed).is_empty());
        assert_eq!(kept(&resumed), BTreeSet::from([100]), "the saved state is kept");
    }
    assert!(
        matches!(later.cooked.store.newest(UNPUBLISHED), Readiness::Failed(_)),
        "the pin was tried"
    );
    resumed.shutdown();
    let resumed = server(&executor, anchored([100]), Start::Loaded(saved), &content);
    let (resumed, out) = step(&executor, resumed, TickInput::default());
    assert!(out.failures.is_empty(), "{out:?}");
    assert_eq!(loaded(&resumed), BTreeSet::from([100]), "a later build that pins loads it");
    resumed.shutdown();
    executor.shutdown();
}

/// A table whose pin fails at a store answer never reaches the world without its table.
/// Before D175 such a region loaded `Frozen` with no table and took one through
/// `TickInput::assets`; D175 replaced that rule ("A start from a save"; a region the driver
/// loads never enters a tick without the table of its whole set). Now the hold's failure
/// goes into the frame once, the region is `StreamRefusal::Load` with the failure's kind
/// and is not tried again while its request stands, its stored state is kept, and the
/// regions around it load with their tables.
#[test]
fn a_failed_pin_at_a_store_answer_refuses_the_region_and_loads_no_table() {
    let executor = executor(2);
    let content = Content::new();
    let saved = saved_grid(&executor, &content);
    let later = Content::unpublished(RegionId(112), UNPUBLISHED);
    let server = server(&executor, anchored([]), Start::Loaded(saved), &later);
    let (server, out) =
        step(&executor, server, session(1, SessionEvent::Join { region: RegionId(124) }));
    assert!(out.failures.is_empty(), "{out:?}");
    let near: BTreeSet<u64> = [112, 113, 114, 117, 118, 119, 122, 123, 124].into();
    assert_eq!(loads(&out.requests), near);
    let (mut server, out) = step(&executor, server, TickInput::default());
    let refused = StreamRefusal::Load { region: RegionId(112), kind: ErrorKind::NotFound };
    assert_eq!(out.refusals, vec![refused], "{out:?}");
    let failed: Vec<_> = out.failures.assets.iter().map(|event| event.failure.id).collect();
    assert_eq!(failed, vec![UNPUBLISHED], "{out:?}");
    let others: BTreeSet<u64> = near.iter().copied().filter(|&region| region != 112).collect();
    for _ in 0..2 {
        assert_eq!(loaded(&server), others, "112 does not enter");
        assert!(kept(&server).contains(&112), "its stored state is kept");
        let world = server.simulation().world();
        assert!(world.region_mode(RegionId(112)).is_none());
        for &region in &others {
            assert!(world.region_assets(RegionId(region)).is_some(), "{region} has its table");
        }
        let out;
        (server, out) = step(&executor, server, TickInput::default());
        assert!(out.failures.is_empty() && out.refusals.is_empty(), "once: {out:?}");
    }
    server.shutdown();
    executor.shutdown();
}

#[test]
fn join_then_leave_keeps_every_region_from_the_step_that_loads_and_unloads_one() {
    let executor = executor(2);
    let content = Content::new();
    let saved = saved_grid(&executor, &content);
    let server = server(&executor, anchored([]), Start::Loaded(saved), &content);
    // The join's anchor wants all 25 (streaming radius 2 around the centre); the store
    // answers every load.
    let (server, out) =
        step(&executor, server, session(1, SessionEvent::Join { region: RegionId(112) }));
    assert!(out.failures.is_empty(), "{out:?}");
    assert_eq!(loads(&out.requests), grid_ids());
    assert_eq!(loaded(&server), BTreeSet::new());
    // The leave in the step that loads the 25 bundles: each is accepted, and the first
    // unloads again in that step. The others follow, one a step.
    let (mut server, out) = step(&executor, server, session(1, SessionEvent::Leave));
    assert!(out.failures.is_empty(), "every bundle is accepted: {out:?}");
    let mut left = grid_ids();
    left.pop_first();
    while !left.is_empty() {
        assert_eq!(loaded(&server), left);
        server = step(&executor, server, TickInput::default()).0;
        left.pop_first();
    }
    assert_eq!(loaded(&server), BTreeSet::new());
    let server = diffed(&executor, server);
    assert_eq!(kept(&server), grid_ids(), "reconciled against the world, not the frame");
    for region in grid_ids() {
        assert!(server.baseline(RegionId(region)).is_none());
    }
    let (server, saved) = save(&executor, server);
    assert_eq!(ids(&saved), grid_ids());
    server.shutdown();
    executor.shutdown();
}

/// `region`'s bundle with a resource no registry knows, which the sync point refuses.
fn refused_bundle(content: &Content, region: u64) -> lactose_sim::RegionBundle {
    let mut bundle = content.bundle(RegionId(region), RegionMode::Simulated);
    let component = ComponentKey::from_name("proof::unknown");
    bundle.resources.push(ComponentData { component, bytes: Vec::new() });
    bundle
}

#[test]
fn a_directed_reload_refused_keeps_the_export_and_one_accepted_loads() {
    let executor = executor(2);
    let content = Content::new();
    let server = server(&executor, WorldConfig::headless(), Start::Fresh, &content);
    let (mut server, _) = step(&executor, server, load(&content, [1, 2]));
    let one = spawn_counter(&mut server, 1);
    let two = spawn_counter(&mut server, 2);
    let (server, _) = step(&executor, server, TickInput::default());
    let world = server.simulation().world();
    let rows = world.export_region(RegionId(1)).expect("the export");
    let export = RegionExport { region: RegionId(1), rows };
    let baseline = server.baseline(RegionId(1)).expect("loaded");
    let loaded_with = Arc::clone(baseline);
    let expected =
        RegionRecords::from_export(&export, baseline, server.schemas()).expect("the diff");

    // Unloaded and reloaded in one frame: region 1's reload is refused, region 2's
    // accepted.
    let mut frame = unload(1);
    frame.unloaded.insert(RegionId(2));
    frame.loaded.insert(RegionId(1), refused_bundle(&content, 1));
    let reload = content.bundle(RegionId(2), RegionMode::Simulated);
    let reloaded_with = Arc::clone(&reload.baseline);
    frame.loaded.insert(RegionId(2), reload);
    let (server, out) = step(&executor, server, frame);
    assert_eq!(out.failures.loads.len(), 1, "{out:?}");
    assert_eq!(out.failures.loads[0].region, RegionId(1));

    let server = diffed(&executor, server);
    assert_eq!(kept(&server), BTreeSet::from([1]));
    let records = records_of(&server.kept()[&RegionId(1)]);
    assert_eq!(records, expected, "the export's records");
    assert_eq!(
        records.baseline_hash,
        loaded_with.content_hash(),
        "diffed against the baseline it was loaded with, not the refused bundle's"
    );
    assert!(server.baseline(RegionId(1)).is_none());
    assert_eq!(loaded(&server), BTreeSet::from([2]));
    assert!(Arc::ptr_eq(server.baseline(RegionId(2)).expect("loaded"), &reloaded_with));
    assert_eq!(counter(&server, two), None, "the accepted reload is the cooked bundle");
    assert_eq!(counter(&server, one), None);
    server.shutdown();
    executor.shutdown();
}

#[test]
fn an_unload_whose_diff_fails_stops_the_run_without_the_server() {
    let log = capture();
    let executor = executor(2);
    let content = Content::new();
    let mut server = server(&executor, WorldConfig::headless(), Start::Fresh, &content);
    let config = RegionConfig { id: RegionId(9), seed: 9, mode: RegionMode::Simulated };
    server.simulation_mut().world_mut().create_region(config).expect("the region");
    // A save point refuses it and hands the server back.
    let error = executor.block_on(server.save_point(&executor)).err().expect("no baseline");
    assert_eq!(error.error.kind(), ErrorKind::NotFound);
    let server = error.server.expect("a save point keeps the server");
    // The diff fails on its task: the next poll, in the next step, returns its error.
    let (server, out) = step(&executor, server, unload(9));
    assert!(out.failures.is_empty(), "{out:?}");
    let error = try_step(&executor, server, TickInput::default()).err().expect("the diff fails");
    assert_eq!(error.error.kind(), ErrorKind::NotFound);
    assert!(error.server.is_none(), "a server missing a region is never handed back");
    assert_eq!(logged(&log, tracing::Level::ERROR, "an error stops the run"), 2);
    executor.shutdown();
}

/// "Streaming", *Holds*: the driver's end releases everything, on every path a driver is
/// lost by, a step whose error gives no server back among them. The region the driver
/// loaded holds the store until then.
#[test]
fn a_server_lost_to_a_failed_step_leaves_no_hold() {
    let executor = executor(2);
    let content = Content::new();
    let store = Arc::clone(&content.cooked.store);
    let before = store.stats().holds;
    let server = server(&executor, anchored([100]), Start::Fresh, &content);
    let (server, _) = step(&executor, server, TickInput::default());
    let (mut server, out) = step(&executor, server, TickInput::default());
    assert!(out.failures.is_empty(), "{out:?}");
    assert_eq!(loaded(&server), BTreeSet::from([100]));
    assert!(store.stats().holds > before, "the loaded region holds its set");
    let config = RegionConfig { id: RegionId(9), seed: 9, mode: RegionMode::Simulated };
    server.simulation_mut().world_mut().create_region(config).expect("the region");
    let (server, _) = step(&executor, server, unload(9));
    let error = try_step(&executor, server, TickInput::default()).err().expect("the diff fails");
    assert!(error.server.is_none(), "the server is lost");
    drop(error);
    for _ in 0..5_000 {
        if store.stats().holds == before {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert_eq!(store.stats().holds, before, "the lost driver's holds were released");
    executor.shutdown();
}

/// The prediction key the binds tests give their entities, by `ordinal`.
pub(crate) fn origin(ordinal: u32) -> PredictionKey {
    PredictionKey { player: PlayerId(3), input_tick: Tick(2), ordinal }
}

/// The owner of `row`, if it is loaded and has one.
pub(crate) fn owner(server: &Server, row: StableKey) -> Option<StableKey> {
    let world = server.simulation().world();
    world.get::<OwnedBy>(row).and_then(|owned| owned.owner.get())
}

/// What [`kept_owner`] made.
pub(crate) struct KeptOwner {
    pub(crate) server: Server,
    /// The row of 100 the predicted entity owns.
    pub(crate) row: StableKey,
    /// The predicted entity's `NetId`.
    pub(crate) id: NetId,
}

/// An `Anchored` server pinning 100, where a player joined at 124 and left: an entity with
/// predicted origin `origin(0)`, bound, spawned in 124 while it was loaded, owns a counter
/// row of 100, and 124 has since unloaded into the store.
pub(crate) fn kept_owner(executor: &Executor, content: &Arc<Content>) -> KeptOwner {
    let server = server(executor, anchored([100]), Start::Fresh, content);
    let (server, out) = step(executor, server, TickInput::default());
    assert_eq!(loads(&out.requests), BTreeSet::from([100]));
    let (server, _) = step(executor, server, TickInput::default());
    let (server, out) =
        step(executor, server, session(1, SessionEvent::Join { region: RegionId(124) }));
    assert!(loads(&out.requests).contains(&124), "{out:?}");
    let (mut server, out) = step(executor, server, TickInput::default());
    assert!(out.failures.is_empty(), "{out:?}");
    assert!(loaded(&server).contains(&124));

    let world = server.simulation_mut().world_mut();
    let id = world.allocate_net_id().expect("a net id");
    let predicted = StableKey::Predicted(origin(0));
    world.spawn(predicted, RegionId(124), (Counter(0),)).expect("the predicted spawn");
    world.bind(origin(0), id).expect("the bind");
    let row = StableKey::Net(world.allocate_net_id().expect("a net id"));
    let owned = OwnedBy { owner: EntityRef::new(predicted) };
    world.spawn(row, RegionId(100), (Counter(0), owned)).expect("the owned row");

    let (mut server, _) = step(executor, server, session(1, SessionEvent::Leave));
    // The nine of its ring go one a step, and 124 is the last.
    for _ in 0..9 {
        server = diffed(executor, server);
        if kept(&server).contains(&124) {
            break;
        }
        server = step(executor, server, TickInput::default()).0;
    }
    assert_eq!(loaded(&server), BTreeSet::from([100]), "every region but the pinned left");
    assert!(kept(&server).contains(&124));
    assert_eq!(owner(&server, row), Some(predicted));
    KeptOwner { server, row, id }
}

/// `saved` with the predicted origin taken out of region 124's records: the binds a
/// builder would be given are then empty.
fn without_origin(saved: &SavedWorld) -> SavedWorld {
    let mut saved = saved.clone();
    let entry = saved.regions.get_mut(&RegionId(124)).expect("124 is saved");
    let mut records = records_of(entry);
    let overlay = records.overlay.as_deref().expect("124 has records");
    let stripped = overlay.records().iter().map(|record| match record {
        Record::Spawn { id, components } => {
            let kept = components.iter().filter(|data| data.component != PredictedOrigin::KEY);
            Record::Spawn { id: *id, components: kept.cloned().collect() }
        }
        other => other.clone(),
    });
    let rebuilt = Overlay::new(overlay.baseline_hash(), overlay.schemas().to_vec(), stripped);
    records.overlay = Some(Arc::new(rebuilt.expect("the records without the origin")));
    records.check().expect("still canonical");
    *entry = StoredRegion::Records { records: Arc::new(records), assets: None };
    let records: Vec<RegionRecords> = saved.regions.values().map(records_of).collect();
    let migrations = Migrations::new();
    let schemas =
        lactose_persist::SchemaTable::from_registry(GAME.types().expect("the types").registry())
            .expect("the schemas");
    saved.binds = Loader::new(&schemas, &migrations).binds(records.iter()).expect("the binds");
    saved
}

/// A stored region's records, a section decoded.
pub(crate) fn records_of(entry: &StoredRegion) -> RegionRecords {
    match entry {
        StoredRegion::Records { records, .. } => (**records).clone(),
        StoredRegion::Section(section) => section.decode().expect("the section decodes").records,
    }
}

/// The binds `Loader::binds` reads from `saved`.
fn binds_of(server: &Server, saved: &SavedWorld) -> BTreeMap<PredictionKey, NetId> {
    let migrations = Migrations::new();
    let loader = Loader::new(server.schemas(), &migrations);
    let records: Vec<RegionRecords> = saved.regions.values().map(records_of).collect();
    loader.binds(records.iter()).expect("the binds")
}

/// D142: a server resumed from a save whose predicted owner's region stays in the store
/// holds the owner's bind before its first step, so the pinned region's row loads owned by
/// the predicted origin, as the server that was never saved holds it.
#[test]
fn a_resume_that_keeps_a_predicted_owners_region_matches_the_world_never_saved() {
    const K: u32 = 6;
    let executor = executor(2);
    let content = Content::new();
    let KeptOwner { server: original, row, id } = kept_owner(&executor, &content);
    let (original, saved) = save(&executor, original);
    assert_eq!(binds_of(&original, &saved), BTreeMap::from([(origin(0), id)]));
    let bytes = executor.block_on(original.encode_save(&executor, saved.clone()));
    let decoded = app_load(&GAME, &bytes.expect("the save encodes")).expect("loads");
    let predicted = StableKey::Predicted(origin(0));

    // Without the binds, the row of 100 loads owned by the owner's `Net` key.
    let unbound =
        server(&executor, anchored([100]), Start::Loaded(without_origin(&saved)), &content);
    assert_eq!(unbound.simulation().world().alias(origin(0)), None);
    let mut original = original;
    let mut resumed = vec![
        server(&executor, anchored([100]), Start::Loaded(decoded), &content),
        server(&executor, anchored([100]), Start::Loaded(saved), &content),
    ];
    for server in &resumed {
        assert_eq!(server.simulation().world().alias(origin(0)), Some(id), "before any step");
    }
    original = step(&executor, original, TickInput::default()).0;
    let (unbound, out) = step(&executor, unbound, TickInput::default());
    assert!(out.failures.is_empty(), "{out:?}");
    assert_eq!(owner(&unbound, row), Some(StableKey::Net(id)), "the failure the binds prevent");
    assert_ne!(unbound.hash().expect("hash"), original.hash().expect("hash"));
    unbound.shutdown();

    // A join near 124 at tick K: the store answers its loads in both at the next step.
    let frame = |k: u32| {
        if k == K {
            session(2, SessionEvent::Join { region: RegionId(124) })
        } else {
            TickInput::default()
        }
    };
    for k in 1..=K + 3 {
        if k > 1 {
            original = step(&executor, original, frame(k)).0;
        }
        resumed = resumed
            .into_iter()
            .map(|server| {
                let (server, out) = step(&executor, server, frame(k));
                assert!(out.failures.is_empty(), "{out:?}");
                server
            })
            .collect();
        for server in &resumed {
            let at = server.tick();
            assert_eq!(at, original.tick());
            assert_eq!(owner(server, row), Some(predicted), "at {at:?}");
            assert_eq!(server.hash().expect("hash"), original.hash().expect("hash"), "at {at:?}");
            let counter = |server: &Server| server.simulation().world().next_net_id();
            assert_eq!(counter(server), counter(&original), "at {at:?}");
            assert_eq!(kept(server), kept(&original), "at {at:?}");
            assert_eq!(server.simulation().world().contains(predicted), k > K, "at {at:?}");
        }
    }
    assert!(original.simulation().world().contains(predicted), "124 loaded from the store");
    original.shutdown();
    for server in resumed {
        server.shutdown();
    }
    executor.shutdown();
}

/// D142: a save point's binds are those of its loaded regions' exports and its kept
/// regions' records, and the world's; a despawned entity's bind is in neither after the
/// step that despawns it.
#[test]
fn the_binds_of_a_save_point_are_the_stores_and_the_worlds() {
    let executor = executor(2);
    let content = Content::new();
    let server = server(&executor, WorldConfig::headless(), Start::Fresh, &content);
    let (mut server, out) = step(&executor, server, load(&content, [1, 2]));
    assert!(out.failures.is_empty(), "{out:?}");
    let world = server.simulation_mut().world_mut();
    let mut ids = Vec::new();
    for (ordinal, region) in [(0, 1), (1, 2)] {
        let id = world.allocate_net_id().expect("a net id");
        let predicted = StableKey::Predicted(origin(ordinal));
        world.spawn(predicted, RegionId(region), (Counter(0),)).expect("the predicted spawn");
        world.bind(origin(ordinal), id).expect("the bind");
        ids.push(id);
    }
    spawn_counter(&mut server, 1);
    spawn_counter(&mut server, 2);
    let (server, out) = step(&executor, server, unload(2));
    assert!(out.failures.is_empty(), "{out:?}");
    let server = diffed(&executor, server);
    assert_eq!((loaded(&server), kept(&server)), (BTreeSet::from([1]), BTreeSet::from([2])));

    let (mut server, saved) = save(&executor, server);
    let both = BTreeMap::from([(origin(0), ids[0]), (origin(1), ids[1])]);
    assert_eq!(binds_of(&server, &saved), both, "the loaded region's and the kept one's");
    for (&predicted, &id) in &both {
        assert_eq!(server.simulation().world().alias(predicted), Some(id));
    }

    // Despawned between steps, as an unjournaled edit: the step's end drops the bind.
    let world = server.simulation_mut().world_mut();
    world.despawn(StableKey::Predicted(origin(0))).expect("the despawn");
    let (server, out) = step(&executor, server, TickInput::default());
    assert!(out.failures.is_empty(), "{out:?}");
    assert_eq!(server.simulation().world().alias(origin(0)), None);
    assert_eq!(server.simulation().world().alias(origin(1)), Some(ids[1]), "kept in the store");
    let (server, saved) = save(&executor, server);
    assert_eq!(binds_of(&server, &saved), BTreeMap::from([(origin(1), ids[1])]));
    server.shutdown();
    executor.shutdown();
}

/// `Loader::stage` would place one region's records over another's baseline, dropping what
/// it cannot place: stored records whose region is not the one loading are refused
/// (`StreamRefusal::Load`, `InvalidData`) and kept. Region 1's records under region 2's
/// key fail the resume's first step with that kind, the server kept and the records
/// still stored under 2.
#[test]
fn stored_records_that_name_another_region_are_refused_and_kept() {
    let executor = executor(2);
    let content = Content::new();
    let original = server(&executor, WorldConfig::headless(), Start::Fresh, &content);
    let (original, _) = step(&executor, original, load(&content, [1]));
    let (original, mut saved) = save(&executor, original);
    original.shutdown();
    let records = saved.regions.remove(&RegionId(1)).expect("region 1 is saved");
    assert_eq!(records_of(&records).region, RegionId(1));
    saved.regions.insert(RegionId(2), records);

    let resumed = server(&executor, WorldConfig::headless(), Start::Loaded(saved), &content);
    let failed = try_step(&executor, resumed, TickInput::default()).err().expect("refused");
    assert_eq!(failed.error.kind(), ErrorKind::InvalidData, "{:?}", failed.error);
    let server = failed.server.expect("a refused load keeps the server");
    assert_eq!(loaded(&server), BTreeSet::new());
    assert_eq!(kept(&server), BTreeSet::from([2]), "the stored state is kept");
    server.shutdown();
    executor.shutdown();
}

/// The same check on a caller's entry: the resume's first frame carries region 2's bundle,
/// and the records stored under 2 are region 1's. The driver does not replace the caller's
/// entry with them: the step fails with `InvalidData`, the server kept, nothing loaded and
/// the records still stored under 2.
#[test]
fn a_callers_entry_over_records_that_name_another_region_is_refused_and_kept() {
    let executor = executor(2);
    let content = Content::new();
    let original = server(&executor, WorldConfig::headless(), Start::Fresh, &content);
    let (original, _) = step(&executor, original, load(&content, [1]));
    let (original, mut saved) = save(&executor, original);
    original.shutdown();
    let records = saved.regions.remove(&RegionId(1)).expect("region 1 is saved");
    saved.regions.insert(RegionId(2), records);

    let resumed = server(&executor, WorldConfig::headless(), Start::Loaded(saved), &content);
    let failed = try_step(&executor, resumed, load(&content, [2])).err().expect("refused");
    assert_eq!(failed.error.kind(), ErrorKind::InvalidData, "{:?}", failed.error);
    let server = failed.server.expect("a refused load keeps the server");
    assert_eq!(loaded(&server), BTreeSet::new());
    assert_eq!(kept(&server), BTreeSet::from([2]), "the stored state is kept");
    server.shutdown();
    executor.shutdown();
}

/// A save through a file whose regions never loaded. A server resumed from a file of the
/// grid loads its pinned region alone, and its own save carries every other region's
/// section as the file held it. A server resumed from that second file runs the frames of
/// the session that went on, a join loading the regions near it, and equals that session,
/// rows and hash, at every tick.
#[test]
fn a_save_through_a_file_whose_regions_never_loaded_carries_them_and_resumes_equal() {
    let executor = executor(2);
    let content = Content::new();
    let encode = |server: &Server, saved: SavedWorld| {
        executor.block_on(server.encode_save(&executor, saved)).expect("the save encodes")
    };
    let first = {
        let saved = saved_grid(&executor, &content);
        let server = server(&executor, WorldConfig::headless(), Start::Fresh, &content);
        let file = encode(&server, saved);
        server.shutdown();
        file
    };
    let filed = app_load(&GAME, &first).expect("loads");
    let mut went_on = server(&executor, anchored([100]), Start::Loaded(filed.clone()), &content);
    for _ in 0..3 {
        let out;
        (went_on, out) = step(&executor, went_on, TickInput::default());
        assert!(out.failures.is_empty(), "{out:?}");
    }
    assert_eq!(loaded(&went_on), BTreeSet::from([100]));
    let (mut went_on, saved) = save(&executor, went_on);
    assert_eq!(ids(&saved), grid_ids());
    for region in grid_ids().into_iter().filter(|&region| region != 100) {
        let region = RegionId(region);
        match (&saved.regions[&region], &filed.regions[&region]) {
            (StoredRegion::Section(carried), StoredRegion::Section(read)) => {
                assert_eq!(carried, read, "region {} carried as the file held it", region.0);
            }
            other => panic!("region {}: {other:?}", region.0),
        }
    }
    let second = app_load(&GAME, &encode(&went_on, saved)).expect("loads");
    let mut resumed = server(&executor, anchored([100]), Start::Loaded(second), &content);

    let frame = |k: u32| match k {
        1 => session(1, SessionEvent::Join { region: RegionId(124) }),
        _ => TickInput::default(),
    };
    for k in 1..=6 {
        went_on = step(&executor, went_on, frame(k)).0;
        let out;
        (resumed, out) = step(&executor, resumed, frame(k));
        assert!(out.failures.is_empty(), "{out:?}");
        assert_eq!(resumed.tick(), went_on.tick());
        assert_eq!(loaded(&resumed), loaded(&went_on), "at {:?}", resumed.tick());
        assert_eq!(resumed.hash().expect("hash"), went_on.hash().expect("hash"));
    }
    assert!(loaded(&resumed).contains(&112), "a region the second file carried, loaded");
    went_on.shutdown();
    resumed.shutdown();
    executor.shutdown();
}

/// `README.md`, "Streaming", *What a step takes in*: the first step of a world started from
/// a save waits, so it takes in every region the save had loaded, whatever the number a
/// step takes in and under `Free`. The step after it takes in one.
#[test]
fn a_first_step_from_a_save_takes_in_every_saved_region_and_the_next_steps_one_each() {
    let executor = executor(2);
    let content = Content::new();
    let saved = saved_grid(&executor, &content);
    let mut config = anchored([100, 101, 102, 103]);
    config.stream.pace = StreamPace::Free;
    config.stream.budget.entering = 1;
    let server = server(&executor, config, Start::Loaded(saved), &content);
    let (mut server, out) = step(&executor, server, TickInput::default());
    assert!(out.failures.is_empty() && out.refusals.is_empty(), "{out:?}");
    assert_eq!(loaded(&server), BTreeSet::from([100, 101, 102, 103]));

    // A join wants the rest of the grid, which enters one region a step.
    let join = session(1, SessionEvent::Join { region: RegionId(112) });
    (server, _) = step(&executor, server, join);
    for _ in 0..5_000 {
        let before = loaded(&server).len();
        if before == 25 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
        (server, _) = step(&executor, server, TickInput::default());
        assert!(loaded(&server).len() <= before + 1, "more than one region in a step");
    }
    assert_eq!(loaded(&server), grid_ids());
    server.shutdown();
    executor.shutdown();
}
